use crate::{engine, forms, settings::Settings};
use rustman_core::{
    domain::{collection::SavedRequest, environment::AppEnvironment},
    run::{Runner, SendOptions},
};
use serde::Serialize;
use std::{
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

#[derive(Default, Serialize)]
pub struct Report {
    pub collection: String,
    pub environment: String,
    pub iterations: u32,
    pub delay_ms: u32,
    pub planned: usize,
    pub stopped: bool,
    pub passed: usize,
    pub failed: usize,
    pub results: Vec<Row>,
}
#[derive(Serialize, Debug)]
pub struct Row {
    pub iteration: u32,
    pub name: String,
    pub method: String,
    pub status: Option<u16>,
    pub duration_ms: u64,
    pub passed: bool,
    pub tests_passed: usize,
    pub tests_failed: usize,
    pub note: String,
}
fn csv_field(text: &str) -> String {
    let prefix = if text.trim_start().starts_with(['=', '+', '-', '@'])
        || text.starts_with(['\n', '\r', '\t'])
    {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", text.replace('"', "\"\""))
}
impl Report {
    fn record(&mut self, row: Row) {
        if row.passed {
            self.passed += 1
        } else {
            self.failed += 1
        }
        self.results.push(row);
    }
    pub fn export(&self, csv: bool) -> Result<Vec<u8>, String> {
        if !csv {
            return serde_json::to_vec_pretty(self).map_err(|e| e.to_string());
        }
        let mut body = String::from(
            "collection,environment,iteration,method,name,status,duration_ms,result,tests_passed,tests_failed,note,stopped\r\n",
        );
        for r in &self.results {
            body.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{},{}\r\n",
                csv_field(&self.collection),
                csv_field(&self.environment),
                r.iteration,
                r.method,
                csv_field(&r.name),
                r.status.map(|s| s.to_string()).unwrap_or_default(),
                r.duration_ms,
                if r.passed { "Passed" } else { "Failed" },
                r.tests_passed,
                r.tests_failed,
                csv_field(&r.note),
                self.stopped
            ));
        }
        Ok(body.into_bytes())
    }
}

enum Event {
    Current(String),
    Result(Row),
    End(Result<bool, String>),
}
#[derive(Default)]
pub struct Batch {
    pub report: Report,
    pub current: String,
    pub error: String,
    rx: Option<Receiver<Event>>,
    stop: Option<oneshot::Sender<()>>,
}
pub fn has_scripts(req: &SavedRequest) -> bool {
    !req.pre_request_script.trim().is_empty() || !req.test_script.trim().is_empty()
}
pub fn supported(req: &SavedRequest) -> bool {
    let url = req.url.trim();
    url.starts_with("{{")
        || url.split_once("://").is_some_and(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        })
}
pub struct Plan {
    pub collection: String,
    pub requests: Vec<SavedRequest>,
    pub iterations: u32,
    pub delay_ms: u32,
    pub approved: bool,
}
impl Batch {
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }
    pub fn stop(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
            self.current = "Menghentikan…".into();
        }
    }
    pub fn start(
        &mut self,
        plan: Plan,
        env: Option<&AppEnvironment>,
        settings: &Settings,
    ) -> Result<(), String> {
        if self.running() {
            return Err("Runner masih aktif.".into());
        }
        let planned = plan.requests.len().saturating_mul(plan.iterations as usize);
        if planned == 0 || planned > 10000 || plan.iterations > 100 || plan.delay_ms > 60000 {
            return Err("Pilih 1–10.000 eksekusi, maksimal 100 iterasi dan jeda 60 detik.".into());
        }
        if !plan.approved && plan.requests.iter().any(has_scripts) {
            return Err("Tinjau dan izinkan skrip request terlebih dahulu.".into());
        }
        let env = env.cloned().unwrap_or_else(|| AppEnvironment {
            id: "runner".into(),
            name: "Tanpa environment".into(),
            variables: Default::default(),
            is_active: true,
        });
        let report = Report {
            planned,
            collection: plan.collection.clone(),
            environment: env.name.clone(),
            delay_ms: plan.delay_ms,
            iterations: plan.iterations,
            ..Default::default()
        };
        let (tx, rx) = mpsc::channel();
        let (cancel, stop) = oneshot::channel();
        let settings = settings.clone();
        std::thread::Builder::new()
            .name("reqkit-runner".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())
                    .and_then(|rt| rt.block_on(execute(plan, env, settings, &tx, stop)));
                let _ = tx.send(Event::End(result));
            })
            .map_err(|e| e.to_string())?;
        *self = Self {
            report,
            rx: Some(rx),
            stop: Some(cancel),
            current: "Memulai…".into(),
            ..Default::default()
        };
        Ok(())
    }
    pub fn poll(&mut self) {
        for _ in 0..128 {
            let Some(rx) = &self.rx else { return };
            match rx.try_recv() {
                Ok(Event::Current(s)) => self.current = s,
                Ok(Event::Result(r)) => self.report.record(r),
                Err(mpsc::TryRecvError::Empty) => return,
                last => {
                    self.report.stopped = match last {
                        Ok(Event::End(Ok(stopped))) => stopped,
                        Ok(Event::End(Err(e))) => {
                            self.error = e;
                            true
                        }
                        _ => {
                            self.error = "Runner berhenti di luar dugaan.".into();
                            true
                        }
                    };
                    self.current.clear();
                    self.rx = None;
                    self.stop = None;
                    return;
                }
            }
        }
    }
}

async fn execute(
    plan: Plan,
    mut env: AppEnvironment,
    settings: Settings,
    tx: &Sender<Event>,
    mut stop: oneshot::Receiver<()>,
) -> Result<bool, String> {
    let runner = Runner::new(
        engine::transport(settings.network)?,
        SendOptions {
            body_limit: crate::viewer::LIMIT,
            timeout: settings.network.timeout(),
        },
    );
    let global = settings.scripts();
    for iteration in 1..=plan.iterations {
        for (idx, req) in plan.requests.iter().enumerate() {
            if (iteration > 1 || idx > 0) && plan.delay_ms > 0 {
                if tx
                    .send(Event::Current(format!("Jeda {} ms", plan.delay_ms)))
                    .is_err()
                {
                    return Ok(true);
                }
                tokio::select! {biased; _=&mut stop=>return Ok(true),_=tokio::time::sleep(Duration::from_millis(plan.delay_ms.into()))=>{}}
            }
            if !matches!(stop.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
                return Ok(true);
            }
            if tx
                .send(Event::Current(format!(
                    "Iterasi {iteration} · {} {}",
                    req.method, req.name
                )))
                .is_err()
            {
                return Ok(true);
            }
            let start = Instant::now();
            let mut r = req.clone();
            forms::normalize(&mut r);
            let mut row = Row {
                iteration,
                name: rustman_core::secrets::redact_url(&r.name)
                    .chars()
                    .take(256)
                    .collect(),
                method: r.method.as_str().into(),
                status: None,
                duration_ms: 0,
                passed: false,
                tests_passed: 0,
                tests_failed: 0,
                note: String::new(),
            };
            if !supported(&r) {
                row.note = "URL HTTP(S) diperlukan".into()
            } else if forms::Files::default().prepare_send(&mut r, &env).is_err() {
                row.note = "Periksa auth, form atau lampiran".into()
            } else {
                let run = tokio::select! {biased; _=&mut stop=>return Ok(true),run=runner.run(&rustman_script::Engine,&global,r.into(),Some(&mut env))=>run};
                for test in run.pre_request.tests.iter().chain(&run.tests.tests) {
                    if test.passed {
                        row.tests_passed += 1
                    } else {
                        row.tests_failed += 1
                    }
                }
                if let Some(resp) = &run.response
                    && resp.error.is_none()
                {
                    row.status = Some(resp.status);
                }
                row.note = if run.pre_request.error.is_some() {
                    "Skrip pra-request gagal"
                } else if row.status.is_none() {
                    "Koneksi gagal atau waktu habis"
                } else if run.tests.error.is_some() {
                    "Skrip tes gagal"
                } else if row.tests_failed > 0 {
                    "Tes gagal"
                } else if !matches!(row.status, Some(200..=399)) {
                    "Status HTTP gagal"
                } else {
                    ""
                }
                .into();
                row.passed = row.note.is_empty();
            }
            row.duration_ms = start.elapsed().as_millis() as u64;
            if tx.send(Event::Result(row)).is_err() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };
    fn request(url: String, name: &str) -> SavedRequest {
        let mut req = SavedRequest::new_in("c".into(), name.into());
        req.url = url;
        req
    }
    fn plan(requests: Vec<SavedRequest>) -> Plan {
        Plan {
            requests,
            iterations: 1,
            collection: "demo".into(),
            delay_ms: 0,
            approved: true,
        }
    }
    fn wait(batch: &mut Batch) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while batch.running() {
            batch.poll();
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(batch.error.is_empty(), "{}", batch.error);
    }
    #[test]
    fn order_environment_and_exports() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            for expected in ["/one", "/two", "/one", "/two"] {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut reader = BufReader::new(&s);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.starts_with(&format!("GET {expected} ")), "{line}");
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                }
                s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nSECRET",
                )
                .unwrap();
            }
        });
        let mut first = request(format!("{base}/one"), "=SUM(1,2)");
        first.test_script =
            "set_env(\"next\", \"two\")\ntest(\"OK\", response.status == 200)".into();
        let mut second = request(format!("{base}/{{{{next}}}}"), "a,\"b\"");
        second.test_script = "test(\"wrong\", response.status == 404)".into();
        let mut p = plan(vec![first, second]);
        p.iterations = 2;
        p.delay_ms = 45;
        let mut b = Batch::default();
        let start = Instant::now();
        b.start(p, None, &Settings::default()).unwrap();
        wait(&mut b);
        handle.join().unwrap();
        assert!(start.elapsed() >= Duration::from_millis(130));
        assert_eq!((b.report.passed, b.report.failed), (2, 2));
        assert_eq!(b.report.results[1].tests_failed, 1);
        assert_eq!(b.report.results[2].iteration, 2);
        let json = b.report.export(false).unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(doc["results"][0]["tests_passed"], 1);
        assert!(!doc.to_string().contains("SECRET"));
        let csv = String::from_utf8(b.report.export(true).unwrap()).unwrap();
        assert_eq!(csv.lines().count(), 5);
        assert!(csv.contains("\"'=SUM(1,2)\"") && csv.contains("\"a,\"\"b\"\"\""));
    }
    #[test]
    fn stop_during_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let req = request(format!("http://{}", listener.local_addr().unwrap()), "wait");
        let mut b = Batch::default();
        b.start(plan(vec![req.clone(), req]), None, &Default::default())
            .unwrap();
        let start = Instant::now();
        let _socket = loop {
            if let Ok((s, _)) = listener.accept() {
                break s;
            }
            assert!(start.elapsed() < Duration::from_secs(4));
            thread::sleep(Duration::from_millis(10));
        };
        b.stop();
        wait(&mut b);
        assert!(b.report.stopped && b.report.results.is_empty());
        assert!(listener.accept().is_err());
    }
    #[test]
    fn review_scripts_and_stop_in_delay() {
        let mut req = request("http://127.0.0.1:1".into(), "blocked");
        req.pre_request_script = "set_env(".into();
        let mut p = plan(vec![req.clone(), req]);
        p.approved = false;
        let mut b = Batch::default();
        assert!(b.start(p, None, &Default::default()).is_err());
        let mut p = plan(vec![request("ws://localhost".into(), "skip")]);
        p.iterations = 2;
        p.delay_ms = 60000;
        b.start(p, None, &Default::default()).unwrap();
        let start = Instant::now();
        while b.report.results.is_empty() {
            b.poll();
            assert!(start.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(5));
        }
        b.stop();
        wait(&mut b);
        assert!(b.report.stopped && b.report.failed == 1);
    }
}
