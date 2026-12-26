use crate::{engine, forms, settings::Settings};
use rustman_core::{
    domain::{collection::SavedRequest, environment::AppEnvironment},
    run::{Runner, SendOptions},
};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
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
    if url.starts_with("{{") {
        return true;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        return true;
    }
    if scheme.eq_ignore_ascii_case("grpc") || scheme.eq_ignore_ascii_case("grpcs") {
        return rest.contains("{{")
            || crate::grpc::parse_endpoint(url)
                .ok()
                .and_then(|e| e.method_path)
                .is_some();
    }
    false
}
pub fn missing_attachments(workspace_dir: &Path, req: &SavedRequest) -> bool {
    !forms::has_all_attachments(workspace_dir, req)
}
pub struct Plan {
    pub workspace_dir: PathBuf,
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
    let mut grpc_host_schemas: HashMap<String, crate::grpc::Schema> = HashMap::new();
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
            let display_method = if crate::grpc::is_grpc(&req.url) {
                "GRPC"
            } else {
                req.method.as_str()
            };
            if tx
                .send(Event::Current(format!(
                    "Iterasi {iteration} · {display_method} {}",
                    req.name
                )))
                .is_err()
            {
                return Ok(true);
            }
            let start = Instant::now();
            let mut r = req.clone();
            forms::normalize(&mut r);
            let expanded_url = rustman_core::template::substitute(&r.url, Some(&env));
            let is_grpc_call = crate::grpc::is_grpc(&expanded_url);
            let mut row = Row {
                iteration,
                name: rustman_core::secrets::redact_url(&r.name)
                    .chars()
                    .take(256)
                    .collect(),
                method: if is_grpc_call {
                    "GRPC".into()
                } else {
                    r.method.as_str().into()
                },
                status: None,
                duration_ms: 0,
                passed: false,
                tests_passed: 0,
                tests_failed: 0,
                note: String::new(),
            };
            if is_grpc_call {
                let (url, body, meta) = crate::grpc::CallMeta::from_request(&r, Some(&env));
                match crate::grpc::parse_endpoint(&url) {
                    Err(e) => row.note = e,
                    Ok(endpoint) => {
                        let Some(method_path) = endpoint.method_path.clone() else {
                            row.note = "URL gRPC harus menyertakan /Service/Method".into();
                            row.duration_ms = start.elapsed().as_millis() as u64;
                            if tx.send(Event::Result(row)).is_err() {
                                return Ok(true);
                            }
                            continue;
                        };
                        let base_key = endpoint.base_url();
                        let mut resolved_schema: Option<crate::grpc::Schema> = grpc_host_schemas
                            .get(&base_key)
                            .filter(|s| s.find_method(&method_path).is_some())
                            .cloned();
                        if resolved_schema.is_none() && !plan.workspace_dir.as_os_str().is_empty() {
                            resolved_schema =
                                crate::grpc::load_cached_schema(&plan.workspace_dir, &r.id)
                                    .filter(|s| s.find_method(&method_path).is_some());
                        }
                        if resolved_schema.is_none() {
                            let reflected = tokio::select! {
                                biased;
                                _ = &mut stop => return Ok(true),
                                res = crate::grpc::transport::reflect_schema(
                                    endpoint.clone(),
                                    meta.clone(),
                                    settings.network,
                                ) => res,
                            };
                            match reflected {
                                Ok(schema) => {
                                    grpc_host_schemas.insert(base_key, schema.clone());
                                    resolved_schema = Some(schema);
                                }
                                Err(e) => {
                                    row.note = format!("Skema gRPC tidak tersedia: {e}");
                                }
                            }
                        }
                        if let Some(schema) = resolved_schema {
                            match schema.find_method(&method_path) {
                                None => {
                                    row.note = format!("Method gRPC {method_path} tidak ditemukan");
                                }
                                Some(method)
                                    if method.is_client_streaming()
                                        || method.is_server_streaming() =>
                                {
                                    row.note = "Runner hanya mendukung gRPC Unary".into();
                                }
                                Some(method) => {
                                    match crate::grpc::encode_json(&method.input(), &body) {
                                        Err(e) => row.note = e,
                                        Ok(payload) => {
                                            let call = tokio::select! {
                                                biased;
                                                _ = &mut stop => return Ok(true),
                                                res = crate::grpc::transport::call_unary_with_code(
                                                    endpoint,
                                                    method_path,
                                                    payload,
                                                    method.output(),
                                                    meta,
                                                    settings.network,
                                                ) => res,
                                            };
                                            match call {
                                                Ok((reply, code)) => {
                                                    row.status = u16::try_from(code).ok();
                                                    row.passed = reply.ok;
                                                    if !reply.ok {
                                                        row.note = format!(
                                                            "gRPC {code} {}",
                                                            crate::grpc::status_name(code)
                                                        );
                                                    }
                                                }
                                                Err(e) => row.note = e,
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else if !supported(&r)
                || !expanded_url.trim().split_once("://").is_some_and(|(s, _)| {
                    s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https")
                })
            {
                row.note = "URL HTTP(S) atau gRPC Unary diperlukan".into()
            } else {
                let files = if plan.workspace_dir.as_os_str().is_empty() {
                    forms::Files::default()
                } else {
                    forms::load_attachments(&plan.workspace_dir, &r)
                };
                if let Err(err) = files.prepare_send(&mut r, &env) {
                    row.note = if err.is_empty() {
                        "Periksa auth, form atau lampiran".into()
                    } else {
                        err
                    };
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
            workspace_dir: PathBuf::new(),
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
    #[test]
    fn multipart_attachment_persists_and_runs_in_runner() {
        use std::io::Read;
        let dir = std::env::temp_dir().join(format!("reqkit-attach-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let mut content_len = None;
            let mut header_end = None;
            loop {
                let n = s.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none()
                    && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let headers = String::from_utf8_lossy(&raw[..pos]);
                    for line in headers.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.eq_ignore_ascii_case("content-length")
                        {
                            content_len = v.trim().parse::<usize>().ok();
                        }
                    }
                }
                if let (Some(he), Some(cl)) = (header_end, content_len)
                    && raw.len() >= he + cl
                {
                    break;
                }
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK")
                .unwrap();
            String::from_utf8_lossy(&raw).into_owned()
        });

        let mut lib = engine::Library::open(&dir).unwrap();
        let mut req = SavedRequest::new_in(lib.collection.id.clone(), "Upload foto".into());
        req.method = rustman_core::domain::request::HttpMethod::Post;
        req.url = format!("http://{addr}/upload");
        req.body_type = rustman_core::domain::request::BodyType::FormData;

        let mut text_field = forms::new_field(false);
        text_field.key = "note".into();
        text_field.value = "halo-multipart".into();
        let mut file_field = forms::new_field(true);
        file_field.key = "avatar".into();
        let file_id = file_field.id.clone();
        req.form_data_fields = vec![text_field, file_field];

        let payload = b"PNG-BINARY-PAYLOAD-12345".to_vec();
        let mut draft = engine::Draft::from(req);
        draft
            .files
            .attach(
                &mut draft.req,
                &file_id,
                "foto.bin".into(),
                "application/octet-stream".into(),
                payload.clone(),
            )
            .unwrap();

        let prepared = draft.prepare().unwrap();
        let saved_id = prepared.id.clone();
        lib.save_draft(prepared, Some(&draft.files), None).unwrap();

        // Export must never embed private file bytes.
        let exported = lib.export();
        assert!(!exported.contains("PNG-BINARY-PAYLOAD"));
        assert!(!exported.contains("UE5HLUJJTkFSWS1QQVlMT0FELTEyMzQ1"));

        // Reopen Library from disk & hydrate Draft -> attachment bytes survive restart.
        let mut lib2 = engine::Library::open(&dir).unwrap();
        let saved = lib2
            .requests
            .iter()
            .find(|r| r.id == saved_id)
            .cloned()
            .unwrap();
        assert!(!missing_attachments(&dir, &saved));
        let reopened = lib2.open_draft(saved.clone());
        assert_eq!(reopened.files.data.get(&file_id), Some(&payload));

        // Duplicating the request copies local attachments too.
        let dup_name = lib2.duplicate_request(&saved_id).unwrap();
        let dup = lib2
            .requests
            .iter()
            .find(|r| r.name == dup_name)
            .cloned()
            .unwrap();
        assert!(!missing_attachments(&dir, &dup));

        // Run in Collection Runner and verify wire payload.
        let mut batch = Batch::default();
        batch
            .start(
                Plan {
                    workspace_dir: dir.clone(),
                    collection: "demo".into(),
                    requests: vec![saved],
                    iterations: 1,
                    delay_ms: 0,
                    approved: true,
                },
                None,
                &Settings::default(),
            )
            .unwrap();
        wait(&mut batch);
        let received = server.join().unwrap();
        assert_eq!((batch.report.passed, batch.report.failed), (1, 0));
        assert_eq!(batch.report.results[0].status, Some(200));
        assert!(
            received
                .to_ascii_lowercase()
                .contains("multipart/form-data")
        );
        assert!(received.contains("filename=\"foto.bin\""), "{received}");
        assert!(received.contains("PNG-BINARY-PAYLOAD-12345"), "{received}");
        assert!(received.contains("halo-multipart"), "{received}");

        // Deleting request cleans up its attachment directory.
        lib2.remove(&saved_id).unwrap();
        assert!(!dir.join("attachments").join(&saved_id).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
