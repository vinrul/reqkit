use super::{
    CallMeta, Endpoint, FrameDecoder, Schema, StreamCommand, StreamEvent, decode_json,
    frame_message, status_name,
};
use crate::{
    engine::Reply,
    settings::{Network, Tls},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::Bytes;
use hmac::{Hmac, KeyInit, Mac};
use http::{HeaderMap, HeaderName, HeaderValue, Method, Request, Uri};
use http_body::{Body, Frame, SizeHint};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http2;
use hyper_util::rt::{TokioExecutor, TokioIo};
use prost::Message as _;
use prost_reflect::MessageDescriptor;
use rustls::{ClientConfig, RootCertStore, pki_types::ServerName};
use rustman_core::domain::{model::Auth, request::ApiKeyLocation};
use sha2::Sha256;
use std::{
    collections::{HashSet, VecDeque},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Instant,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    sync::mpsc as async_mpsc,
};
use tokio_rustls::TlsConnector;

const REFLECTION_V1: &str = "/grpc.reflection.v1.ServerReflection/ServerReflectionInfo";
const REFLECTION_V1ALPHA: &str = "/grpc.reflection.v1alpha.ServerReflection/ServerReflectionInfo";

// Wire-compatible between grpc.reflection.v1 and grpc.reflection.v1alpha.
#[derive(Clone, PartialEq, prost::Message)]
struct ReflectionRequest {
    #[prost(string, tag = "1")]
    host: String,
    #[prost(oneof = "ReflectionReqKind", tags = "3, 4, 7")]
    message_request: Option<ReflectionReqKind>,
}

#[derive(Clone, PartialEq, prost::Oneof)]
enum ReflectionReqKind {
    #[prost(string, tag = "3")]
    FileByFilename(String),
    #[prost(string, tag = "4")]
    FileContainingSymbol(String),
    #[prost(string, tag = "7")]
    ListServices(String),
}

#[derive(Clone, PartialEq, prost::Message)]
struct ReflectionResponse {
    #[prost(oneof = "ReflectionRespKind", tags = "4, 6, 7")]
    message_response: Option<ReflectionRespKind>,
}

#[derive(Clone, PartialEq, prost::Oneof)]
enum ReflectionRespKind {
    #[prost(message, tag = "4")]
    FileDescriptors(FileDescriptorResponse),
    #[prost(message, tag = "6")]
    ListServices(ListServicesResponse),
    #[prost(message, tag = "7")]
    Error(ReflectionError),
}

#[derive(Clone, PartialEq, prost::Message)]
struct FileDescriptorResponse {
    #[prost(bytes = "vec", repeated, tag = "1")]
    file_descriptor_proto: Vec<Vec<u8>>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct ListServicesResponse {
    #[prost(message, repeated, tag = "1")]
    service: Vec<ServiceResponse>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct ServiceResponse {
    #[prost(string, tag = "1")]
    name: String,
}

#[derive(Clone, PartialEq, prost::Message)]
struct ReflectionError {
    #[prost(int32, tag = "1")]
    error_code: i32,
    #[prost(string, tag = "2")]
    error_message: String,
}

trait AsyncIo: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncIo for T {}

struct ChannelBody {
    rx: async_mpsc::Receiver<Bytes>,
}

impl Body for ChannelBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(bytes)) => Poll::Ready(Some(Ok(Frame::data(bytes)))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::default()
    }
}

fn tls_config(tls: Tls) -> Result<Arc<ClientConfig>, String> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let versions: &[&rustls::SupportedProtocolVersion] = match tls {
        Tls::Auto => &[&rustls::version::TLS13, &rustls::version::TLS12],
        Tls::V12 => &[&rustls::version::TLS12],
        Tls::V13 => &[&rustls::version::TLS13],
    };
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let mut cfg = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"h2".to_vec()];
    Ok(Arc::new(cfg))
}

async fn connect_h2<B>(
    endpoint: &Endpoint,
    network: Network,
) -> Result<http2::SendRequest<B>, String>
where
    B: Body + Send + Unpin + 'static,
    B::Data: Send,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let addr = format!("{}:{}", endpoint.host, endpoint.port);
    let tcp = tokio::time::timeout(network.timeout(), TcpStream::connect(&addr))
        .await
        .map_err(|_| "Koneksi gRPC melebihi batas waktu.")?
        .map_err(|e| format!("Gagal menyambung ke {addr}: {e}"))?;
    let _ = tcp.set_nodelay(true);

    let io: Box<dyn AsyncIo> = if endpoint.tls {
        let cfg = tls_config(network.tls)?;
        let connector = TlsConnector::from(cfg);
        let server_name = ServerName::try_from(endpoint.host.clone())
            .map_err(|_| format!("Nama host TLS tidak valid: {}", endpoint.host))?;
        let tls_stream =
            tokio::time::timeout(network.timeout(), connector.connect(server_name, tcp))
                .await
                .map_err(|_| "Handshake TLS gRPC melebihi batas waktu.")?
                .map_err(|e| format!("Handshake TLS gRPC gagal: {e}"))?;
        Box::new(tls_stream)
    } else {
        Box::new(tcp)
    };

    let (send_req, conn) = http2::Builder::new(TokioExecutor::new())
        .handshake::<_, B>(TokioIo::new(io))
        .await
        .map_err(|e| format!("Handshake HTTP/2 gRPC gagal: {e}"))?;

    tokio::spawn(async move {
        let _ = conn.await;
    });

    Ok(send_req)
}

fn sign_hs256(subject: &str, secret: &str) -> Result<String, String> {
    let header = STANDARD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let header = to_base64url(&header);
    let now = rustman_core::time::now_millis() / 1000;
    let payload_json = serde_json::json!({
        "sub": subject,
        "iat": now,
        "exp": now + 3600,
    })
    .to_string();
    let payload = to_base64url(&STANDARD.encode(payload_json.as_bytes()));
    let signing_input = format!("{header}.{payload}");
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|_| "Secret JWT tidak valid.")?;
    mac.update(signing_input.as_bytes());
    let sig = to_base64url(&STANDARD.encode(mac.finalize().into_bytes()));
    Ok(format!("{signing_input}.{sig}"))
}

fn to_base64url(std_b64: &str) -> String {
    std_b64
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

fn build_request<B>(
    endpoint: &Endpoint,
    method_path: &str,
    meta: &CallMeta,
    network: Network,
    include_timeout: bool,
    body: B,
) -> Result<Request<B>, String> {
    let scheme = if endpoint.tls { "https" } else { "http" };
    let path = if method_path.starts_with('/') {
        method_path.to_owned()
    } else {
        format!("/{method_path}")
    };
    let uri = Uri::builder()
        .scheme(scheme)
        .authority(endpoint.authority.as_str())
        .path_and_query(path.as_str())
        .build()
        .map_err(|e| format!("URI gRPC tidak valid: {e}"))?;

    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header("content-type", "application/grpc")
        .header("te", "trailers")
        .header("grpc-accept-encoding", "gzip, identity")
        .header("user-agent", concat!("ReqKit/", env!("CARGO_PKG_VERSION")));

    if include_timeout {
        builder = builder.header("grpc-timeout", format!("{}S", network.seconds));
    }

    for (k, v) in &meta.headers {
        let lower = k.trim().to_ascii_lowercase();
        if lower.is_empty()
            || matches!(
                lower.as_str(),
                "content-type"
                    | "te"
                    | "host"
                    | "content-length"
                    | ":authority"
                    | ":method"
                    | ":path"
                    | ":scheme"
            )
        {
            continue;
        }
        let name = HeaderName::from_bytes(lower.as_bytes())
            .map_err(|_| format!("Nama metadata gRPC tidak valid: {k}"))?;
        let val = HeaderValue::from_str(v)
            .map_err(|_| format!("Nilai metadata gRPC tidak valid untuk {k}"))?;
        builder = builder.header(name, val);
    }

    match &meta.auth {
        Auth::None => {}
        Auth::Bearer { token } if !token.is_empty() => {
            let val = HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|_| "Bearer token tidak valid untuk metadata.")?;
            builder = builder.header("authorization", val);
        }
        Auth::Basic { user, pass } => {
            let encoded = STANDARD.encode(format!("{user}:{pass}"));
            let val = HeaderValue::from_str(&format!("Basic {encoded}"))
                .map_err(|_| "Basic auth tidak valid untuk metadata.")?;
            builder = builder.header("authorization", val);
        }
        Auth::ApiKey {
            name,
            value,
            location: ApiKeyLocation::Header,
        } if !name.trim().is_empty() && !value.is_empty() => {
            let hname = HeaderName::from_bytes(name.trim().to_ascii_lowercase().as_bytes())
                .map_err(|_| format!("Nama API key tidak valid untuk metadata: {name}"))?;
            let hval = HeaderValue::from_str(value)
                .map_err(|_| "Nilai API key tidak valid untuk metadata.")?;
            builder = builder.header(hname, hval);
        }
        Auth::Cookie { cookies } if !cookies.trim().is_empty() => {
            let val = HeaderValue::from_str(cookies.trim())
                .map_err(|_| "Nilai Cookie tidak valid untuk metadata.")?;
            builder = builder.header("cookie", val);
        }
        Auth::Jwt { secret, subject } if !secret.is_empty() => {
            let token = sign_hs256(subject, secret)?;
            let val = HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|_| "Token JWT tidak valid untuk metadata.")?;
            builder = builder.header("authorization", val);
        }
        _ => {}
    }

    builder
        .body(body)
        .map_err(|e| format!("Gagal menyusun request gRPC: {e}"))
}

fn format_headers(title: &str, headers: &HeaderMap) -> String {
    if headers.is_empty() {
        return String::new();
    }
    let mut lines = vec![format!("# {title}")];
    for (k, v) in headers {
        let text = v.to_str().unwrap_or("<biner>");
        lines.push(format!("{}: {text}", k.as_str()));
    }
    lines.join("\n")
}

fn parse_grpc_status(headers: &HeaderMap, trailers: Option<&HeaderMap>) -> (Option<i32>, String) {
    let pick = |key: &str| {
        trailers
            .and_then(|t| t.get(key))
            .or_else(|| headers.get(key))
            .and_then(|v| v.to_str().ok())
    };
    let code = pick("grpc-status").and_then(|s| s.trim().parse::<i32>().ok());
    let message = pick("grpc-message")
        .map(percent_decode_grpc_message)
        .unwrap_or_default();
    (code, message)
}

fn percent_decode_grpc_message(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn unary_blocking(
    endpoint: Endpoint,
    method_path: String,
    payload: Vec<u8>,
    output_desc: MessageDescriptor,
    meta: CallMeta,
    network: Network,
) -> Result<Reply, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(call_unary(
        endpoint,
        method_path,
        payload,
        output_desc,
        meta,
        network,
    ))
}

pub async fn call_unary(
    endpoint: Endpoint,
    method_path: String,
    payload: Vec<u8>,
    output_desc: MessageDescriptor,
    meta: CallMeta,
    network: Network,
) -> Result<Reply, String> {
    call_unary_with_code(endpoint, method_path, payload, output_desc, meta, network)
        .await
        .map(|(reply, _)| reply)
}

pub async fn call_unary_with_code(
    endpoint: Endpoint,
    method_path: String,
    payload: Vec<u8>,
    output_desc: MessageDescriptor,
    meta: CallMeta,
    network: Network,
) -> Result<(Reply, i32), String> {
    let start = Instant::now();
    let mut sender = connect_h2::<Full<Bytes>>(&endpoint, network).await?;
    let framed = frame_message(&payload);
    let req = build_request(
        &endpoint,
        &method_path,
        &meta,
        network,
        true,
        Full::new(framed),
    )?;

    let response = tokio::time::timeout(network.timeout(), sender.send_request(req))
        .await
        .map_err(|_| "Permintaan gRPC melebihi batas waktu.")?
        .map_err(|e| format!("Gagal mengirim request gRPC: {e}"))?;

    let http_status = response.status().as_u16();
    let resp_headers = response.headers().clone();
    let gzip = resp_headers
        .get("grpc-encoding")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("gzip"));

    let mut decoder = FrameDecoder::new(gzip);
    let mut messages = Vec::new();
    let mut trailers: Option<HeaderMap> = None;
    let mut body = response.into_body();
    let deadline = tokio::time::Instant::now() + network.timeout();

    loop {
        let next = tokio::time::timeout_at(deadline, body.frame())
            .await
            .map_err(|_| "Membaca respons gRPC melebihi batas waktu.")?;
        match next {
            Some(Ok(frame)) => {
                if let Some(data) = frame.data_ref() {
                    messages.extend(decoder.push(data)?);
                }
                if let Some(t) = frame.trailers_ref() {
                    trailers = Some(t.clone());
                }
            }
            Some(Err(e)) => return Err(format!("Stream respons gRPC terputus: {e}")),
            None => break,
        }
    }

    let elapsed = start.elapsed().as_millis() as i64;
    let (grpc_code, grpc_msg) = parse_grpc_status(&resp_headers, trailers.as_ref());
    let code = grpc_code.unwrap_or(if http_status == 200 { 0 } else { 2 });
    let ok = http_status == 200 && code == 0;

    let mut header_blocks = Vec::new();
    let h_str = format_headers("Response Headers", &resp_headers);
    if !h_str.is_empty() {
        header_blocks.push(h_str);
    }
    if let Some(t) = &trailers {
        let t_str = format_headers("Trailers", t);
        if !t_str.is_empty() {
            header_blocks.push(t_str);
        }
    }

    let (body_text, pretty, raw_len) = if let Some(first) = messages.first() {
        let json = decode_json(&output_desc, first)?;
        (json.clone(), Some(json), first.len())
    } else if !ok {
        let err_json = serde_json::json!({
            "grpc_status": code,
            "status_name": status_name(code),
            "message": grpc_msg,
            "http_status": http_status,
        });
        let pretty = serde_json::to_string_pretty(&err_json).unwrap_or_default();
        (pretty.clone(), Some(pretty), 0)
    } else {
        ("{}".into(), Some("{}".into()), 0)
    };

    let summary = if grpc_msg.is_empty() {
        format!(
            "gRPC {code} {}   ·   {elapsed} ms   ·   {raw_len} B",
            status_name(code)
        )
    } else {
        format!(
            "gRPC {code} {}   ·   {grpc_msg}   ·   {elapsed} ms",
            status_name(code)
        )
    };

    Ok((
        Reply {
            status: if ok { 200 } else { i32::from(http_status) },
            duration_ms: elapsed,
            summary,
            ok,
            text: body_text,
            pretty,
            headers: header_blocks.join("\n\n"),
            log: vec![],
            changes: vec![],
            blocked: false,
        },
        code,
    ))
}

pub fn reflect_blocking(
    endpoint: Endpoint,
    meta: CallMeta,
    network: Network,
) -> Result<Schema, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(reflect_schema(endpoint, meta, network))
}

pub async fn reflect_schema(
    endpoint: Endpoint,
    meta: CallMeta,
    network: Network,
) -> Result<Schema, String> {
    match reflect_with_path(&endpoint, REFLECTION_V1, &meta, network).await {
        Ok(schema) => Ok(schema),
        Err(v1_err) => reflect_with_path(&endpoint, REFLECTION_V1ALPHA, &meta, network)
            .await
            .map_err(|v1a_err| format!("Reflection v1: {v1_err} | v1alpha: {v1a_err}")),
    }
}

async fn recv_reflection_msg(
    body: &mut hyper::body::Incoming,
    decoder: &mut FrameDecoder,
    pending: &mut VecDeque<Vec<u8>>,
    resp_headers: &HeaderMap,
    trailers: &mut Option<HeaderMap>,
    network: Network,
) -> Result<ReflectionResponse, String> {
    loop {
        if let Some(msg) = pending.pop_front() {
            return ReflectionResponse::decode(msg.as_slice())
                .map_err(|e| format!("Respons Reflection rusak: {e}"));
        }
        let frame = tokio::time::timeout(network.timeout(), body.frame())
            .await
            .map_err(|_| "Menunggu respons Reflection melebihi batas waktu.")?;
        match frame {
            Some(Ok(f)) => {
                if let Some(data) = f.data_ref() {
                    for m in decoder.push(data)? {
                        pending.push_back(m);
                    }
                }
                if let Some(t) = f.trailers_ref() {
                    *trailers = Some(t.clone());
                }
            }
            Some(Err(e)) => return Err(format!("Stream Reflection terputus: {e}")),
            None => {
                let (code, msg) = parse_grpc_status(resp_headers, trailers.as_ref());
                let code = code.unwrap_or(2);
                return Err(format!(
                    "gRPC {code} {}{}",
                    status_name(code),
                    if msg.is_empty() {
                        String::new()
                    } else {
                        format!(": {msg}")
                    }
                ));
            }
        }
    }
}

async fn reflect_with_path(
    endpoint: &Endpoint,
    reflection_path: &str,
    meta: &CallMeta,
    network: Network,
) -> Result<Schema, String> {
    let mut sender = connect_h2::<ChannelBody>(endpoint, network).await?;
    let (tx, rx) = async_mpsc::channel::<Bytes>(16);
    let req = build_request(
        endpoint,
        reflection_path,
        meta,
        network,
        true,
        ChannelBody { rx },
    )?;

    let list_req = ReflectionRequest {
        host: endpoint.host.clone(),
        message_request: Some(ReflectionReqKind::ListServices(String::new())),
    };
    tx.send(frame_message(&list_req.encode_to_vec()))
        .await
        .map_err(|_| "Gagal mengirim permintaan Reflection.")?;

    let response = tokio::time::timeout(network.timeout(), sender.send_request(req))
        .await
        .map_err(|_| "Server Reflection melebihi batas waktu.")?
        .map_err(|e| format!("Gagal membuka Server Reflection: {e}"))?;

    let http_status = response.status().as_u16();
    let resp_headers = response.headers().clone();
    if http_status != 200 {
        return Err(format!("HTTP {http_status}"));
    }
    let gzip = resp_headers
        .get("grpc-encoding")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("gzip"));
    let mut decoder = FrameDecoder::new(gzip);
    let mut body = response.into_body();
    let mut pending_msgs: VecDeque<Vec<u8>> = VecDeque::new();
    let mut trailers: Option<HeaderMap> = None;

    let list_resp = recv_reflection_msg(
        &mut body,
        &mut decoder,
        &mut pending_msgs,
        &resp_headers,
        &mut trailers,
        network,
    )
    .await?;
    let services: Vec<String> = match list_resp.message_response {
        Some(ReflectionRespKind::ListServices(ls)) => ls
            .service
            .into_iter()
            .map(|s| s.name)
            .filter(|n| !n.starts_with("grpc.reflection."))
            .collect(),
        Some(ReflectionRespKind::Error(e)) => {
            return Err(format!(
                "gRPC {} {}: {}",
                e.error_code,
                status_name(e.error_code),
                e.error_message
            ));
        }
        _ => return Err("Server tidak mengembalikan daftar service.".into()),
    };

    if services.is_empty() {
        return Err("Server tidak mengumumkan service gRPC apa pun.".into());
    }

    let mut raw_protos = Vec::new();
    let mut known_files = HashSet::new();
    let mut needed_deps = VecDeque::new();

    for svc in services {
        let r = ReflectionRequest {
            host: endpoint.host.clone(),
            message_request: Some(ReflectionReqKind::FileContainingSymbol(svc)),
        };
        tx.send(frame_message(&r.encode_to_vec()))
            .await
            .map_err(|_| "Stream Reflection tertutup.")?;
        let resp = recv_reflection_msg(
            &mut body,
            &mut decoder,
            &mut pending_msgs,
            &resp_headers,
            &mut trailers,
            network,
        )
        .await?;
        if let Some(ReflectionRespKind::FileDescriptors(fdr)) = resp.message_response {
            for bytes in fdr.file_descriptor_proto {
                collect_proto_and_deps(bytes, &mut known_files, &mut needed_deps, &mut raw_protos)?;
            }
        }
    }

    while let Some(dep) = needed_deps.pop_front() {
        if known_files.contains(&dep) {
            continue;
        }
        let r = ReflectionRequest {
            host: endpoint.host.clone(),
            message_request: Some(ReflectionReqKind::FileByFilename(dep)),
        };
        if tx.send(frame_message(&r.encode_to_vec())).await.is_err() {
            break;
        }
        if let Ok(resp) = recv_reflection_msg(
            &mut body,
            &mut decoder,
            &mut pending_msgs,
            &resp_headers,
            &mut trailers,
            network,
        )
        .await
            && let Some(ReflectionRespKind::FileDescriptors(fdr)) = resp.message_response
        {
            for bytes in fdr.file_descriptor_proto {
                collect_proto_and_deps(bytes, &mut known_files, &mut needed_deps, &mut raw_protos)?;
            }
        }
    }

    drop(tx);
    Schema::from_reflection_protos(raw_protos, &endpoint.authority)
}

fn collect_proto_and_deps(
    bytes: Vec<u8>,
    known_files: &mut HashSet<String>,
    needed_deps: &mut VecDeque<String>,
    raw_protos: &mut Vec<Vec<u8>>,
) -> Result<(), String> {
    let fdp = prost_types::FileDescriptorProto::decode(bytes.as_slice())
        .map_err(|e| format!("FileDescriptorProto tidak valid: {e}"))?;
    let name = fdp.name.clone().unwrap_or_default();
    if known_files.insert(name) {
        for dep in fdp.dependency {
            if !known_files.contains(&dep) {
                needed_deps.push_back(dep);
            }
        }
        raw_protos.push(bytes);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn run_stream_thread(
    endpoint: Endpoint,
    method_path: String,
    initial_payload: Option<Vec<u8>>,
    output_desc: MessageDescriptor,
    meta: CallMeta,
    network: Network,
    mut cmd_rx: async_mpsc::Receiver<StreamCommand>,
    ev_tx: async_mpsc::Sender<StreamEvent>,
) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = ev_tx.blocking_send(StreamEvent::Error(e.to_string()));
            return;
        }
    };
    rt.block_on(async move {
        let mut sender = match connect_h2::<ChannelBody>(&endpoint, network).await {
            Ok(s) => s,
            Err(e) => {
                let _ = ev_tx.send(StreamEvent::Error(e)).await;
                return;
            }
        };

        let (body_tx, body_rx) = async_mpsc::channel::<Bytes>(32);
        let req = match build_request(
            &endpoint,
            &method_path,
            &meta,
            network,
            false,
            ChannelBody { rx: body_rx },
        ) {
            Ok(r) => r,
            Err(e) => {
                let _ = ev_tx.send(StreamEvent::Error(e)).await;
                return;
            }
        };

        // Start pumping client messages immediately (important for Client/Bidi streams
        // where servers may not send response headers until the first message arrives).
        let writer = tokio::spawn(async move {
            if let Some(first) = initial_payload {
                let _ = body_tx.send(frame_message(&first)).await;
                return;
            }
            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    StreamCommand::Send(bytes) => {
                        if body_tx.send(frame_message(&bytes)).await.is_err() {
                            break;
                        }
                    }
                    StreamCommand::HalfClose => break,
                }
            }
        });

        let _ = ev_tx
            .send(StreamEvent::Connected(format!(
                "Tersambung ke {}{}",
                endpoint.base_url(),
                method_path
            )))
            .await;

        let resp_fut = sender.send_request(req);
        let response = tokio::select! {
            _ = ev_tx.closed() => {
                writer.abort();
                return;
            }
            res = resp_fut => match res {
                Ok(r) => r,
                Err(e) => {
                    writer.abort();
                    let _ = ev_tx.send(StreamEvent::Error(format!("Gagal memulai stream gRPC: {e}"))).await;
                    return;
                }
            }
        };

        let http_status = response.status().as_u16();
        let resp_headers = response.headers().clone();
        let h_text = format_headers("Response Headers", &resp_headers);
        if !h_text.is_empty() {
            let _ = ev_tx.send(StreamEvent::Headers(h_text)).await;
        }
        let gzip = resp_headers
            .get("grpc-encoding")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("gzip"));
        let mut decoder = FrameDecoder::new(gzip);
        let mut trailers: Option<HeaderMap> = None;
        let mut body = response.into_body();

        loop {
            let next = tokio::select! {
                _ = ev_tx.closed() => {
                    writer.abort();
                    return;
                }
                frame = body.frame() => frame,
            };
            match next {
                Some(Ok(frame)) => {
                    if let Some(data) = frame.data_ref() {
                        match decoder.push(data) {
                            Ok(msgs) => {
                                for raw in msgs {
                                    let text = decode_json(&output_desc, &raw)
                                        .unwrap_or_else(|e| format!("<gagal decode: {e}>"));
                                    if ev_tx.send(StreamEvent::Incoming(text)).await.is_err() {
                                        writer.abort();
                                        return;
                                    }
                                }
                            }
                            Err(e) => {
                                writer.abort();
                                let _ = ev_tx.send(StreamEvent::Error(e)).await;
                                return;
                            }
                        }
                    }
                    if let Some(t) = frame.trailers_ref() {
                        trailers = Some(t.clone());
                    }
                }
                Some(Err(e)) => {
                    writer.abort();
                    let _ = ev_tx
                        .send(StreamEvent::Error(format!("Stream terputus: {e}")))
                        .await;
                    return;
                }
                None => break,
            }
        }

        writer.abort();
        let (code, message) = parse_grpc_status(&resp_headers, trailers.as_ref());
        let code = code.unwrap_or(if http_status == 200 { 0 } else { 2 });
        let trailers_text = trailers
            .as_ref()
            .map(|t| format_headers("Trailers", t))
            .unwrap_or_default();
        let _ = ev_tx
            .send(StreamEvent::Closed {
                code,
                message,
                trailers: trailers_text,
            })
            .await;
    });
}
