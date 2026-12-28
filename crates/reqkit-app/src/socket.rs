use rustman_http::websocket::{WsEvent, connect_with_client};
use std::{collections::VecDeque, time::Duration};
use tokio::sync::mpsc;

type WsLink = (
    mpsc::Sender<String>,
    mpsc::Receiver<Result<WsEvent, String>>,
);

#[derive(Default)]
pub struct Socket {
    pub input: String,
    pub lines: VecDeque<String>,
    pub connected: bool,
    pub variables: bool,
    pub json_mode: bool,
    pub pretty_log: bool,
    link: Option<WsLink>,
}
impl Socket {
    pub fn active(&self) -> bool {
        self.link.is_some()
    }
    fn record(&mut self, line: String) {
        if self.lines.len() >= 300 {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }
    pub fn toggle(&mut self, url: String, network: crate::settings::Network) -> Result<(), String> {
        if self.link.take().is_some() {
            self.connected = false;
            self.record("Disconnected".into());
            return Ok(());
        }
        let (tx, mut commands) = mpsc::channel::<String>(16);
        let (events, rx) = mpsc::channel(64);
        std::thread::Builder::new().name("reqkit-ws".into()).spawn(move||{
            let runtime=match tokio::runtime::Builder::new_current_thread().enable_all().build(){
                Ok(rt)=>rt,Err(e)=>{let _=events.blocking_send(Err(e.to_string()));return}
            };
            runtime.block_on(async{
                let connect=async{connect_with_client(url,crate::engine::mobile_client(true,network)?,network.timeout()).await};
                let (handle,mut incoming)=tokio::select!{
                    _=events.closed()=>return,
                    result=connect=>match result{
                        Ok(v)=>v,Err(e)=>{let _=events.send(Err(e)).await;return}
                    }
                };
                loop{
                    tokio::select!{
                        msg=commands.recv()=>match msg{
                            Some(text)=>tokio::select!{_=events.closed()=>break,_=handle.send_text(text)=>{}},
                            None=>break,
                        },
                        event=incoming.recv()=>match event{
                            Some(WsEvent::Disconnected)|None=>break,
                            Some(e)=>if events.send(Ok(e)).await.is_err(){break}
                        }
                    }
                }
                drop(handle);
                tokio::time::sleep(Duration::from_millis(100)).await;
            })
        }).map_err(|e|e.to_string())?;
        self.link = Some((tx, rx));
        self.record("Connecting…".into());
        Ok(())
    }
    #[cfg(test)]
    pub fn send(&mut self) {
        let payload = self.input.clone();
        self.send_text(payload);
    }
    pub fn send_text(&mut self, payload: String) {
        if !self.connected {
            return;
        }
        if let Some((tx, _)) = &self.link {
            if tx.try_send(payload.clone()).is_err() {
                self.record("Failed to queue message".into());
                return;
            }
            let mut preview = payload.chars().take(4096).collect::<String>();
            if preview.len() < payload.len() {
                preview.push('…')
            }
            self.record(format!("SENT    {preview}"));
        }
    }
    pub fn poll(&mut self) {
        for _ in 0..64 {
            let Some((_, rx)) = &mut self.link else {
                return;
            };
            match rx.try_recv() {
                Ok(Ok(WsEvent::Connected)) => {
                    self.connected = true;
                    self.record("Connected".into())
                }
                Ok(Ok(WsEvent::Text { text, truncated })) => self.record(format!(
                    "RECV    {text}{}",
                    if truncated { "…" } else { "" }
                )),
                Ok(Ok(WsEvent::Binary { len, head })) => {
                    self.record(format!("BINARY  {len} B   {head:02x?}"))
                }
                Ok(Err(e)) => self.record(format!("Failed · {e}")),
                Err(mpsc::error::TryRecvError::Empty) => return,
                _ => {
                    self.connected = false;
                    self.link = None;
                    self.record("Disconnected".into());
                    return;
                }
            }
        }
    }
}
