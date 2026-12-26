#[cfg(test)]
mod tests;
pub mod transport;

use crate::{
    engine::Reply,
    settings::{Network, Settings},
};
use bytes::{BufMut, Bytes, BytesMut};
use flate2::read::GzDecoder;
use prost::Message as _;
use prost_reflect::{
    DescriptorPool, DynamicMessage, FieldDescriptor, Kind, MessageDescriptor, MethodDescriptor,
    SerializeOptions,
};
use prost_types::{FileDescriptorProto, FileDescriptorSet};
use protox::file::{ChainFileResolver, File as ProtoFile, FileResolver, GoogleFileResolver};
use rustman_core::domain::{
    collection::SavedRequest, environment::AppEnvironment, model::Auth, resolved::ResolvedBody,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Read,
    sync::mpsc::{self, Receiver},
};
use tokio::sync::mpsc as async_mpsc;

pub const MAX_FRAME_BYTES: usize = 10 * 1024 * 1024;
const MAX_STREAM_LOGS: usize = 300;

pub fn is_grpc(url: &str) -> bool {
    url.trim()
        .split_once("://")
        .is_some_and(|(s, _)| s.eq_ignore_ascii_case("grpc") || s.eq_ignore_ascii_case("grpcs"))
}

#[derive(Debug, Clone)]
pub struct CallMeta {
    pub headers: Vec<(String, String)>,
    pub auth: Auth<String>,
}

impl CallMeta {
    pub fn from_request(
        req: &SavedRequest,
        env: Option<&AppEnvironment>,
    ) -> (String, String, Self) {
        let resolved = req.resolve(env);
        let url = rustman_core::template::substitute(&req.url, env);
        let body = match resolved.body {
            ResolvedBody::Json(s) | ResolvedBody::Text(s) => s,
            _ => rustman_core::template::substitute(&req.body, env),
        };
        let headers = resolved
            .headers
            .iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        (
            url,
            body,
            Self {
                headers,
                auth: resolved.auth,
            },
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    pub authority: String,
    /// Optional `/package.Service/Method` parsed from the URL path.
    pub method_path: Option<String>,
}

impl Endpoint {
    pub fn base_url(&self) -> String {
        let scheme = if self.tls { "grpcs" } else { "grpc" };
        format!("{scheme}://{}", self.authority)
    }

    pub fn url_with_method(&self, full_path: &str) -> String {
        let path = if full_path.starts_with('/') {
            full_path.to_owned()
        } else {
            format!("/{full_path}")
        };
        format!("{}{path}", self.base_url())
    }
}

pub fn parse_endpoint(raw: &str) -> Result<Endpoint, String> {
    let trimmed = raw.trim();
    let (scheme, rest) = trimmed
        .split_once("://")
        .ok_or("Gunakan awalan grpc:// atau grpcs://")?;
    let tls = if scheme.eq_ignore_ascii_case("grpcs") {
        true
    } else if scheme.eq_ignore_ascii_case("grpc") {
        false
    } else {
        return Err("Skema URL gRPC harus grpc:// atau grpcs://".into());
    };

    let (authority_raw, path_raw) = match rest.split_once('/') {
        Some((a, p)) => (a, Some(p)),
        None => (rest, None),
    };
    let authority_raw = authority_raw.trim();
    if authority_raw.is_empty() {
        return Err("Isi host dan port server gRPC.".into());
    }

    let default_port = if tls { 443 } else { 80 };
    let (host, port) = if let Some(inner) = authority_raw.strip_prefix('[') {
        let (h, after) = inner
            .split_once(']')
            .ok_or("Format alamat IPv6 tidak valid.")?;
        let port = if let Some(p) = after.strip_prefix(':') {
            p.parse::<u16>().map_err(|_| "Port gRPC tidak valid.")?
        } else if after.is_empty() {
            default_port
        } else {
            return Err("Format host:port gRPC tidak valid.".into());
        };
        (h.to_owned(), port)
    } else if let Some((h, p)) = authority_raw.rsplit_once(':') {
        if h.is_empty() {
            return Err("Host gRPC tidak boleh kosong.".into());
        }
        let port = p.parse::<u16>().map_err(|_| "Port gRPC tidak valid.")?;
        (h.to_owned(), port)
    } else {
        (authority_raw.to_owned(), default_port)
    };

    let method_path = path_raw.and_then(|p| {
        let clean = p.split('?').next().unwrap_or("").trim().trim_matches('/');
        if clean.contains('/') {
            Some(format!("/{clean}"))
        } else {
            None
        }
    });

    Ok(Endpoint {
        tls,
        host,
        port,
        authority: authority_raw.to_owned(),
        method_path,
    })
}

pub fn status_name(code: i32) -> &'static str {
    match code {
        0 => "OK",
        1 => "CANCELLED",
        2 => "UNKNOWN",
        3 => "INVALID_ARGUMENT",
        4 => "DEADLINE_EXCEEDED",
        5 => "NOT_FOUND",
        6 => "ALREADY_EXISTS",
        7 => "PERMISSION_DENIED",
        8 => "RESOURCE_EXHAUSTED",
        9 => "FAILED_PRECONDITION",
        10 => "ABORTED",
        11 => "OUT_OF_RANGE",
        12 => "UNIMPLEMENTED",
        13 => "INTERNAL",
        14 => "UNAVAILABLE",
        15 => "DATA_LOSS",
        16 => "UNAUTHENTICATED",
        _ => "UNKNOWN",
    }
}

pub fn frame_message(payload: &[u8]) -> Bytes {
    let mut buf = BytesMut::with_capacity(5 + payload.len());
    buf.put_u8(0); // uncompressed
    buf.put_u32(payload.len() as u32);
    buf.put_slice(payload);
    buf.freeze()
}

#[derive(Default)]
pub struct FrameDecoder {
    buf: BytesMut,
    gzip: bool,
}

impl FrameDecoder {
    pub fn new(gzip: bool) -> Self {
        Self {
            buf: BytesMut::new(),
            gzip,
        }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Vec<u8>>, String> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while self.buf.len() >= 5 {
            let compressed = self.buf[0];
            let len =
                u32::from_be_bytes([self.buf[1], self.buf[2], self.buf[3], self.buf[4]]) as usize;
            if len > MAX_FRAME_BYTES {
                return Err("Pesan gRPC melebihi batas 10 MiB.".into());
            }
            if self.buf.len() < 5 + len {
                break;
            }
            let _ = self.buf.split_to(5);
            let raw = self.buf.split_to(len);
            let msg = match compressed {
                0 => raw.to_vec(),
                1 => {
                    if !self.gzip {
                        return Err(
                            "Kompresi pesan gRPC tidak didukung oleh header respons.".into()
                        );
                    }
                    let mut dec = GzDecoder::new(&raw[..]).take((MAX_FRAME_BYTES + 1) as u64);
                    let mut plain = Vec::new();
                    dec.read_to_end(&mut plain)
                        .map_err(|e| format!("Gagal mendekompresi pesan gzip gRPC: {e}"))?;
                    if plain.len() > MAX_FRAME_BYTES {
                        return Err("Pesan gRPC terdekompresi melebihi batas 10 MiB.".into());
                    }
                    plain
                }
                flag => return Err(format!("Flag kompresi gRPC tidak dikenal: {flag}")),
            };
            out.push(msg);
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpcKind {
    Unary,
    ServerStreaming,
    ClientStreaming,
    BidiStreaming,
}

impl RpcKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unary => "Unary",
            Self::ServerStreaming => "Server Stream",
            Self::ClientStreaming => "Client Stream",
            Self::BidiStreaming => "Bidi Stream",
        }
    }

    pub fn is_streaming(self) -> bool {
        self != Self::Unary
    }

    pub fn client_streaming(self) -> bool {
        matches!(self, Self::ClientStreaming | Self::BidiStreaming)
    }
}

#[derive(Debug, Clone)]
pub struct MethodInfo {
    pub full_path: String,
    pub kind: RpcKind,
}

#[derive(Clone)]
pub struct Schema {
    pub pool: DescriptorPool,
    pub methods: Vec<MethodInfo>,
    pub source_label: String,
}

struct MemoryResolver {
    files: HashMap<String, String>,
}

impl FileResolver for MemoryResolver {
    fn open_file(&self, name: &str) -> Result<ProtoFile, protox::Error> {
        let Some(source) = self.files.get(name) else {
            return Err(protox::Error::file_not_found(name));
        };
        ProtoFile::from_source(name, source)
    }
}

impl Schema {
    pub fn from_pool(pool: DescriptorPool, source_label: String) -> Result<Self, String> {
        let mut methods = Vec::new();
        for svc in pool.services() {
            let svc_name = svc.full_name();
            if svc_name.starts_with("grpc.reflection.") {
                continue;
            }
            for m in svc.methods() {
                let kind = match (m.is_client_streaming(), m.is_server_streaming()) {
                    (false, false) => RpcKind::Unary,
                    (false, true) => RpcKind::ServerStreaming,
                    (true, false) => RpcKind::ClientStreaming,
                    (true, true) => RpcKind::BidiStreaming,
                };
                methods.push(MethodInfo {
                    full_path: format!("/{svc_name}/{}", m.name()),
                    kind,
                });
            }
        }
        methods.sort_by(|a, b| a.full_path.cmp(&b.full_path));
        if methods.is_empty() {
            return Err("Skema tidak memiliki service/method gRPC.".into());
        }
        Ok(Self {
            pool,
            methods,
            source_label,
        })
    }

    pub fn from_proto_source(name: &str, content: &str) -> Result<Self, String> {
        let clean_name = if name.trim().is_empty() {
            "service.proto".to_owned()
        } else {
            name.trim().to_owned()
        };
        let mut files = HashMap::new();
        files.insert(clean_name.clone(), content.to_owned());

        let mut chain = ChainFileResolver::new();
        chain.add(MemoryResolver { files });
        chain.add(GoogleFileResolver::new());

        let mut compiler = protox::Compiler::with_file_resolver(chain);
        compiler.include_imports(true);
        compiler.include_source_info(false);
        compiler
            .open_file(&clean_name)
            .map_err(|e| format!("Gagal mengompilasi .proto: {e}"))?;
        let fds = compiler.file_descriptor_set();
        let pool = DescriptorPool::from_file_descriptor_set(fds)
            .map_err(|e| format!("Skema protobuf tidak valid: {e}"))?;
        Self::from_pool(pool, format!("Proto · {clean_name}"))
    }

    pub fn from_descriptor_or_proto(name: &str, bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_FRAME_BYTES {
            return Err("Ukuran file skema melebihi 10 MiB.".into());
        }
        let lower = name.to_lowercase();
        if !lower.ends_with(".proto")
            && let Ok(fds) = FileDescriptorSet::decode(bytes)
            && !fds.file.is_empty()
            && let Ok(pool) = DescriptorPool::from_file_descriptor_set(fds)
        {
            return Self::from_pool(pool, format!("Descriptor · {name}"));
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "File bukan .proto UTF-8 atau FileDescriptorSet biner yang valid.")?;
        Self::from_proto_source(name, text)
    }

    pub fn from_reflection_protos(raw_protos: Vec<Vec<u8>>, host: &str) -> Result<Self, String> {
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        for raw in raw_protos {
            let fdp = FileDescriptorProto::decode(raw.as_slice())
                .map_err(|e| format!("Descriptor reflection tidak valid: {e}"))?;
            let key = fdp.name.clone().unwrap_or_default();
            if seen.insert(key) {
                files.push(fdp);
            }
        }
        let pool = DescriptorPool::from_file_descriptor_set(FileDescriptorSet { file: files })
            .map_err(|e| format!("Gagal menyusun DescriptorPool: {e}"))?;
        Self::from_pool(pool, format!("Reflection · {host}"))
    }

    pub fn find_method(&self, path: &str) -> Option<MethodDescriptor> {
        let clean = path.trim().trim_start_matches('/');
        let (svc_name, method_name) = clean.split_once('/')?;
        let svc = self.pool.get_service_by_name(svc_name)?;
        svc.methods().find(|m| m.name() == method_name)
    }

    pub fn method_info(&self, path: &str) -> Option<&MethodInfo> {
        let normalized = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        self.methods.iter().find(|m| m.full_path == normalized)
    }
}

fn schema_cache_path(base_dir: &std::path::Path, req_id: &str) -> Option<std::path::PathBuf> {
    crate::forms::is_safe_id(req_id).then(|| {
        base_dir
            .join("grpc_schemas")
            .join(format!("{req_id}.binpb"))
    })
}

pub fn save_cached_schema(
    base_dir: &std::path::Path,
    req_id: &str,
    schema: &Schema,
) -> Result<(), String> {
    let Some(path) = schema_cache_path(base_dir, req_id) else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Gagal membuat folder skema gRPC: {e}"))?;
    }
    let bytes = schema.pool.encode_to_vec();
    let tmp = path.with_extension("binpb.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("Gagal menyimpan skema gRPC: {e}"))?;
    if path.exists() {
        let _ = std::fs::remove_file(&path);
    }
    std::fs::rename(&tmp, &path).map_err(|e| format!("Gagal menyimpan skema gRPC: {e}"))?;
    Ok(())
}

pub fn load_cached_schema(base_dir: &std::path::Path, req_id: &str) -> Option<Schema> {
    let path = schema_cache_path(base_dir, req_id)?;
    let bytes = std::fs::read(&path).ok()?;
    Schema::from_descriptor_or_proto("cached.binpb", &bytes).ok()
}

pub fn delete_cached_schema(base_dir: &std::path::Path, req_id: &str) {
    if let Some(path) = schema_cache_path(base_dir, req_id) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn copy_cached_schema(base_dir: &std::path::Path, from_req_id: &str, to_req_id: &str) {
    let (Some(src), Some(dst)) = (
        schema_cache_path(base_dir, from_req_id),
        schema_cache_path(base_dir, to_req_id),
    ) else {
        return;
    };
    if src.is_file()
        && let Some(parent) = dst.parent()
        && std::fs::create_dir_all(parent).is_ok()
    {
        let _ = std::fs::copy(src, dst);
    }
}

pub fn encode_json(desc: &MessageDescriptor, json_text: &str) -> Result<Vec<u8>, String> {
    let input = if json_text.trim().is_empty() {
        "{}"
    } else {
        json_text
    };
    let mut de = serde_json::Deserializer::from_str(input);
    let msg = DynamicMessage::deserialize(desc.clone(), &mut de)
        .map_err(|e| format!("Payload JSON tidak sesuai skema {}: {e}", desc.full_name()))?;
    de.end()
        .map_err(|e| format!("Format JSON tidak valid: {e}"))?;
    Ok(msg.encode_to_vec())
}

pub fn decode_json(desc: &MessageDescriptor, bytes: &[u8]) -> Result<String, String> {
    let msg = DynamicMessage::decode(desc.clone(), bytes)
        .map_err(|e| format!("Gagal mendekode protobuf {}: {e}", desc.full_name()))?;
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::pretty(&mut out);
    let opts = SerializeOptions::new()
        .stringify_64_bit_integers(false)
        .skip_default_fields(false);
    msg.serialize_with_options(&mut ser, &opts)
        .map_err(|e| format!("Gagal memformat JSON respons: {e}"))?;
    String::from_utf8(out).map_err(|e| e.to_string())
}

pub fn sample_json(desc: &MessageDescriptor) -> String {
    let value = sample_message_value(desc, 0);
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
}

fn sample_message_value(desc: &MessageDescriptor, depth: usize) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    if depth >= 3 {
        return serde_json::Value::Object(map);
    }
    for field in desc.fields() {
        let key = field.json_name().to_owned();
        let val = sample_field_value(&field, depth + 1);
        map.insert(key, val);
    }
    serde_json::Value::Object(map)
}

fn sample_field_value(field: &FieldDescriptor, depth: usize) -> serde_json::Value {
    if field.is_map() {
        return serde_json::Value::Object(serde_json::Map::new());
    }
    let single = match field.kind() {
        Kind::Double | Kind::Float => serde_json::json!(0.0),
        Kind::Int32
        | Kind::Int64
        | Kind::Uint32
        | Kind::Uint64
        | Kind::Sint32
        | Kind::Sint64
        | Kind::Fixed32
        | Kind::Fixed64
        | Kind::Sfixed32
        | Kind::Sfixed64 => serde_json::json!(0),
        Kind::Bool => serde_json::json!(false),
        Kind::String => serde_json::json!(""),
        Kind::Bytes => serde_json::json!(""),
        Kind::Enum(e) => e
            .values()
            .next()
            .map(|v| serde_json::json!(v.name()))
            .unwrap_or_else(|| serde_json::json!(0)),
        Kind::Message(m) => sample_message_value(&m, depth),
    };
    if field.is_list() {
        serde_json::Value::Array(vec![single])
    } else {
        single
    }
}

pub enum StreamCommand {
    Send(Vec<u8>),
    HalfClose,
}

pub enum StreamEvent {
    Connected(String),
    Incoming(String),
    Headers(String),
    Closed {
        code: i32,
        message: String,
        trailers: String,
    },
    Error(String),
}

struct ActiveStream {
    kind: RpcKind,
    input_desc: MessageDescriptor,
    tx: Option<async_mpsc::Sender<StreamCommand>>,
    rx: async_mpsc::Receiver<StreamEvent>,
    connected: bool,
    half_closed: bool,
}

#[derive(Default)]
pub struct GrpcState {
    pub schema: Option<Schema>,
    pub selected_method: String,
    pub reflecting: Option<Receiver<Result<Schema, String>>>,
    pub status_note: String,
    pub stream_logs: VecDeque<(StreamLogKind, String)>,
    pub stream_headers: String,
    pub stream_trailers: String,
    pub stream_input: String,
    pub show_proto_modal: bool,
    pub show_method_modal: bool,
    pub method_search: String,
    pub proto_name: String,
    pub proto_text: String,
    pub proto_error: String,
    stream: Option<ActiveStream>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StreamLogKind {
    Info,
    Sent,
    Received,
    Error,
}

impl GrpcState {
    pub fn active(&self) -> bool {
        self.reflecting.is_some() || self.stream.is_some()
    }

    pub fn streaming(&self) -> bool {
        self.stream.is_some()
    }

    pub fn stream_connected(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.connected)
    }

    pub fn can_send_stream_message(&self) -> bool {
        self.stream
            .as_ref()
            .is_some_and(|s| s.kind.client_streaming() && !s.half_closed && s.tx.is_some())
    }

    pub fn active_kind(&self) -> RpcKind {
        self.schema
            .as_ref()
            .and_then(|s| s.method_info(&self.selected_method))
            .map_or(RpcKind::Unary, |m| m.kind)
    }

    pub fn apply_schema(&mut self, schema: Schema, current_url: &mut String) {
        let from_url = parse_endpoint(current_url)
            .ok()
            .and_then(|ep| ep.method_path);
        let chosen = from_url
            .filter(|p| schema.method_info(p).is_some())
            .or_else(|| {
                schema
                    .method_info(&self.selected_method)
                    .map(|m| m.full_path.clone())
            })
            .or_else(|| schema.methods.first().map(|m| m.full_path.clone()))
            .unwrap_or_default();

        if !chosen.is_empty() {
            self.selected_method = chosen.clone();
            if let Ok(ep) = parse_endpoint(current_url) {
                *current_url = ep.url_with_method(&chosen);
            }
        }
        self.status_note = format!(
            "{} · {} method siap",
            schema.source_label,
            schema.methods.len()
        );
        self.schema = Some(schema);
    }

    pub fn select_method(&mut self, full_path: String, current_url: &mut String) {
        self.selected_method = full_path.clone();
        if let Ok(ep) = parse_endpoint(current_url) {
            *current_url = ep.url_with_method(&full_path);
        }
    }

    pub fn sample_for_selected(&self) -> Option<String> {
        let schema = self.schema.as_ref()?;
        let method = schema.find_method(&self.selected_method)?;
        Some(sample_json(&method.input()))
    }

    pub fn start_reflect(
        &mut self,
        request: SavedRequest,
        env: Option<AppEnvironment>,
        network: Network,
    ) -> Result<(), String> {
        let (url, _, meta) = CallMeta::from_request(&request, env.as_ref());
        let endpoint = parse_endpoint(&url)?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("reqkit-grpc-reflect".into())
            .spawn(move || {
                let res = transport::reflect_blocking(endpoint, meta, network);
                let _ = tx.send(res);
            })
            .map_err(|e| e.to_string())?;
        self.reflecting = Some(rx);
        self.status_note = "Memuat skema via Server Reflection…".into();
        Ok(())
    }

    pub fn start_unary(
        &self,
        request: SavedRequest,
        env: Option<AppEnvironment>,
        settings: &Settings,
    ) -> Result<Receiver<Result<Reply, String>>, String> {
        let schema = self
            .schema
            .as_ref()
            .ok_or("Muat skema dulu lewat tombol Reflection atau Muat .proto.")?;
        let (url, body, meta) = CallMeta::from_request(&request, env.as_ref());
        let endpoint = parse_endpoint(&url)?;
        let method_path = endpoint
            .method_path
            .clone()
            .or_else(|| (!self.selected_method.is_empty()).then(|| self.selected_method.clone()))
            .ok_or("Pilih service dan method gRPC terlebih dahulu.")?;
        let method = schema
            .find_method(&method_path)
            .ok_or_else(|| format!("Method {method_path} tidak ditemukan di skema."))?;
        let payload = encode_json(&method.input(), &body)?;
        let network = settings.network;
        let output_desc = method.output();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("reqkit-grpc-unary".into())
            .spawn(move || {
                let res = transport::unary_blocking(
                    endpoint,
                    method_path,
                    payload,
                    output_desc,
                    meta,
                    network,
                );
                let _ = tx.send(res);
            })
            .map_err(|e| e.to_string())?;
        Ok(rx)
    }

    pub fn toggle_stream(
        &mut self,
        request: SavedRequest,
        env: Option<AppEnvironment>,
        network: Network,
    ) -> Result<(), String> {
        if self.stream.take().is_some() {
            self.push_log(StreamLogKind::Info, "Stream ditutup oleh klien.".into());
            return Ok(());
        }
        let schema = self
            .schema
            .as_ref()
            .ok_or("Muat skema dulu lewat tombol Reflection atau Muat .proto.")?;
        let (url, body, meta) = CallMeta::from_request(&request, env.as_ref());
        let endpoint = parse_endpoint(&url)?;
        let method_path = endpoint
            .method_path
            .clone()
            .or_else(|| (!self.selected_method.is_empty()).then(|| self.selected_method.clone()))
            .ok_or("Pilih service dan method gRPC terlebih dahulu.")?;
        let method = schema
            .find_method(&method_path)
            .ok_or_else(|| format!("Method {method_path} tidak ditemukan di skema."))?;
        let kind = match (method.is_client_streaming(), method.is_server_streaming()) {
            (false, false) => RpcKind::Unary,
            (false, true) => RpcKind::ServerStreaming,
            (true, false) => RpcKind::ClientStreaming,
            (true, true) => RpcKind::BidiStreaming,
        };
        let input_desc = method.input();
        let output_desc = method.output();

        // For Server Streaming, immediately encode & send the single request payload.
        let initial_payload = if !kind.client_streaming() {
            let text = if self.stream_input.trim().is_empty() {
                body
            } else {
                rustman_core::template::substitute(&self.stream_input, env.as_ref())
            };
            Some(encode_json(&input_desc, &text)?)
        } else {
            None
        };

        let (cmd_tx, cmd_rx) = async_mpsc::channel(32);
        let (ev_tx, ev_rx) = async_mpsc::channel(64);
        let initial_for_log = initial_payload.is_some();

        std::thread::Builder::new()
            .name("reqkit-grpc-stream".into())
            .spawn(move || {
                transport::run_stream_thread(
                    endpoint,
                    method_path,
                    initial_payload,
                    output_desc,
                    meta,
                    network,
                    cmd_rx,
                    ev_tx,
                );
            })
            .map_err(|e| e.to_string())?;

        self.stream_headers.clear();
        self.stream_trailers.clear();
        self.push_log(StreamLogKind::Info, format!("Membuka {}…", kind.label()));
        if initial_for_log {
            let sent_preview = if self.stream_input.trim().is_empty() {
                if request.body.trim().is_empty() {
                    "{}".to_owned()
                } else {
                    request.body
                }
            } else {
                self.stream_input.clone()
            };
            self.push_log(StreamLogKind::Sent, sent_preview);
        }

        self.stream = Some(ActiveStream {
            kind,
            input_desc,
            tx: Some(cmd_tx),
            rx: ev_rx,
            connected: false,
            half_closed: !kind.client_streaming(),
        });
        Ok(())
    }

    pub fn send_stream_message(&mut self) -> Result<(), String> {
        let Some(stream) = &mut self.stream else {
            return Err("Stream belum dibuka.".into());
        };
        if !stream.kind.client_streaming() {
            return Err("Method ini tidak menerima pesan lanjutan dari klien.".into());
        }
        if stream.half_closed {
            return Err("Sisi kirim klien sudah ditutup.".into());
        }
        let text = if self.stream_input.trim().is_empty() {
            "{}".to_owned()
        } else {
            self.stream_input.clone()
        };
        let encoded = encode_json(&stream.input_desc, &text)?;
        let Some(tx) = &stream.tx else {
            return Err("Saluran kirim sudah ditutup.".into());
        };
        tx.try_send(StreamCommand::Send(encoded))
            .map_err(|_| "Antrean kirim penuh atau stream sudah berakhir.")?;
        self.push_log(StreamLogKind::Sent, text);
        Ok(())
    }

    pub fn half_close_stream(&mut self) {
        if let Some(stream) = &mut self.stream
            && !stream.half_closed
        {
            if let Some(tx) = stream.tx.take() {
                let _ = tx.try_send(StreamCommand::HalfClose);
            }
            stream.half_closed = true;
            self.push_log(
                StreamLogKind::Info,
                "Sisi kirim ditutup (half-close). Menunggu respons akhir server…".into(),
            );
        }
    }

    pub fn poll(&mut self, current_url: &mut String) -> Option<String> {
        let mut error_msg = None;
        if let Some(rx) = &self.reflecting {
            match rx.try_recv() {
                Ok(Ok(schema)) => {
                    self.reflecting = None;
                    self.apply_schema(schema, current_url);
                }
                Ok(Err(e)) => {
                    self.reflecting = None;
                    self.status_note = format!("Reflection gagal · {e}");
                    error_msg = Some(e);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.reflecting = None;
                    self.status_note = "Tugas Reflection berhenti.".into();
                }
            }
        }

        let mut drained = Vec::new();
        let mut ended = false;
        if let Some(stream) = &mut self.stream {
            while let Ok(ev) = stream.rx.try_recv() {
                match ev {
                    StreamEvent::Connected(msg) => {
                        stream.connected = true;
                        drained.push((StreamLogKind::Info, msg));
                    }
                    StreamEvent::Headers(h) => {
                        self.stream_headers = h;
                    }
                    StreamEvent::Incoming(json) => {
                        drained.push((StreamLogKind::Received, json));
                    }
                    StreamEvent::Closed {
                        code,
                        message,
                        trailers,
                    } => {
                        self.stream_trailers = trailers;
                        let label = if message.is_empty() {
                            format!("Selesai · {code} {}", status_name(code))
                        } else {
                            format!("Selesai · {code} {} · {message}", status_name(code))
                        };
                        drained.push((
                            if code == 0 {
                                StreamLogKind::Info
                            } else {
                                StreamLogKind::Error
                            },
                            label,
                        ));
                        ended = true;
                    }
                    StreamEvent::Error(e) => {
                        drained.push((StreamLogKind::Error, format!("Gagal · {e}")));
                        ended = true;
                    }
                }
            }
        }
        for (kind, text) in drained {
            self.push_log(kind, text);
        }
        if ended {
            self.stream = None;
        }
        error_msg
    }

    fn push_log(&mut self, kind: StreamLogKind, line: String) {
        if self.stream_logs.len() >= MAX_STREAM_LOGS {
            self.stream_logs.pop_front();
        }
        self.stream_logs.push_back((kind, line));
    }
}
