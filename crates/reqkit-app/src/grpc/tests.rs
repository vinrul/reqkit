use super::*;
use crate::{engine::Draft, settings::Settings};
use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Request, Response, StatusCode};
use http_body::{Body, Frame};
use http_body_util::BodyExt;
use hyper::{body::Incoming, server::conn::http2, service::service_fn};
use hyper_util::rt::{TokioExecutor, TokioIo};
use prost::Message as _;
use prost_types::FileDescriptorProto;
use rustman_core::domain::{collection::SavedRequest, request::AuthType};
use std::{
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tokio::{net::TcpListener, sync::mpsc as async_mpsc};

const SAMPLE_PROTO: &str = r#"
syntax = "proto3";
package demo;

import "google/protobuf/empty.proto";

service Echo {
  rpc Unary (Ping) returns (Pong);
  rpc ServerStream (Ping) returns (stream Pong);
  rpc ClientStream (stream Ping) returns (Pong);
  rpc BidiStream (stream Ping) returns (stream Pong);
  rpc EmptyCheck (google.protobuf.Empty) returns (Pong);
}

message Ping {
  string text = 1;
  int32 count = 2;
}

message Pong {
  string reply = 1;
  int32 total = 2;
}
"#;

#[derive(Clone, PartialEq, prost::Message)]
struct WirePing {
    #[prost(string, tag = "1")]
    text: String,
    #[prost(int32, tag = "2")]
    count: i32,
}

#[derive(Clone, PartialEq, prost::Message)]
struct WirePong {
    #[prost(string, tag = "1")]
    reply: String,
    #[prost(int32, tag = "2")]
    total: i32,
}

// Reflection wire structs matching grpc.reflection.v1 / v1alpha.
#[derive(Clone, PartialEq, prost::Message)]
struct ReflReq {
    #[prost(string, tag = "1")]
    host: String,
    #[prost(oneof = "ReflReqKind", tags = "3, 4, 7")]
    kind: Option<ReflReqKind>,
}

#[derive(Clone, PartialEq, prost::Oneof)]
enum ReflReqKind {
    #[prost(string, tag = "3")]
    FileByFilename(String),
    #[prost(string, tag = "4")]
    FileContainingSymbol(String),
    #[prost(string, tag = "7")]
    ListServices(String),
}

#[derive(Clone, PartialEq, prost::Message)]
struct ReflResp {
    #[prost(oneof = "ReflRespKind", tags = "4, 6")]
    kind: Option<ReflRespKind>,
}

#[derive(Clone, PartialEq, prost::Oneof)]
enum ReflRespKind {
    #[prost(message, tag = "4")]
    Files(ReflFiles),
    #[prost(message, tag = "6")]
    Services(ReflServices),
}

#[derive(Clone, PartialEq, prost::Message)]
struct ReflFiles {
    #[prost(bytes = "vec", repeated, tag = "1")]
    protos: Vec<Vec<u8>>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct ReflServices {
    #[prost(message, repeated, tag = "1")]
    service: Vec<ReflService>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct ReflService {
    #[prost(string, tag = "1")]
    name: String,
}

struct ServerStreamBody {
    rx: async_mpsc::Receiver<Frame<Bytes>>,
}

impl Body for ServerStreamBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(frame)) => Poll::Ready(Some(Ok(frame))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

fn trailers_frame(status: i32, msg: &str) -> Frame<Bytes> {
    let mut map = HeaderMap::new();
    map.insert(
        "grpc-status",
        HeaderValue::from_str(&status.to_string()).unwrap(),
    );
    if !msg.is_empty() {
        map.insert("grpc-message", HeaderValue::from_str(msg).unwrap());
    }
    map.insert("x-server-trailer", HeaderValue::from_static("reqkit-ok"));
    Frame::trailers(map)
}

fn start_test_grpc_server(fds_protos: Vec<Vec<u8>>) -> SocketAddr {
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    std_listener.set_nonblocking(true).unwrap();
    let addr = std_listener.local_addr().unwrap();
    let protos = Arc::new(fds_protos);

    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let listener = TcpListener::from_std(std_listener).unwrap();
            while let Ok((stream, _)) = listener.accept().await {
                let protos = Arc::clone(&protos);
                tokio::spawn(async move {
                    let svc = service_fn(move |req: Request<Incoming>| {
                        let protos = Arc::clone(&protos);
                        async move { Ok::<_, std::convert::Infallible>(handle_rpc(req, protos).await) }
                    });
                    let _ = http2::Builder::new(TokioExecutor::new())
                        .serve_connection(TokioIo::new(stream), svc)
                        .await;
                });
            }
        });
    });
    addr
}

async fn handle_rpc(
    req: Request<Incoming>,
    protos: Arc<Vec<Vec<u8>>>,
) -> Response<ServerStreamBody> {
    let path = req.uri().path().to_owned();
    let headers = req.headers().clone();
    let (tx, rx) = async_mpsc::channel::<Frame<Bytes>>(32);

    tokio::spawn(async move {
        let mut body = req.into_body();
        let mut dec = FrameDecoder::new(false);

        match path.as_str() {
            // Simulate a server supporting only v1alpha so v1->v1alpha fallback is verified.
            "/grpc.reflection.v1.ServerReflection/ServerReflectionInfo" => {
                let _ = tx.send(trailers_frame(12, "Use%20v1alpha")).await;
            }
            "/grpc.reflection.v1alpha.ServerReflection/ServerReflectionInfo" => {
                while let Some(Ok(frame)) = body.frame().await {
                    if let Some(data) = frame.data_ref() {
                        for raw in dec.push(data).unwrap_or_default() {
                            let r = ReflReq::decode(raw.as_slice()).unwrap();
                            let resp = match r.kind {
                                Some(ReflReqKind::ListServices(_)) => ReflResp {
                                    kind: Some(ReflRespKind::Services(ReflServices {
                                        service: vec![ReflService {
                                            name: "demo.Echo".into(),
                                        }],
                                    })),
                                },
                                Some(ReflReqKind::FileContainingSymbol(_)) => ReflResp {
                                    kind: Some(ReflRespKind::Files(ReflFiles {
                                        protos: (*protos).clone(),
                                    })),
                                },
                                Some(ReflReqKind::FileByFilename(name)) => {
                                    let matched: Vec<Vec<u8>> = protos
                                        .iter()
                                        .filter(|p| {
                                            FileDescriptorProto::decode(p.as_slice())
                                                .ok()
                                                .and_then(|f| f.name)
                                                .as_deref()
                                                == Some(name.as_str())
                                        })
                                        .cloned()
                                        .collect();
                                    ReflResp {
                                        kind: Some(ReflRespKind::Files(ReflFiles {
                                            protos: matched,
                                        })),
                                    }
                                }
                                None => continue,
                            };
                            let _ = tx
                                .send(Frame::data(frame_message(&resp.encode_to_vec())))
                                .await;
                        }
                    }
                }
                let _ = tx.send(trailers_frame(0, "")).await;
            }
            "/demo.Echo/Unary" => {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth == "Bearer expired" {
                    let _ = tx.send(trailers_frame(16, "Token%20kedaluwarsa")).await;
                    return;
                }
                let tenant = headers
                    .get("x-tenant")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("none");
                let mut ping = WirePing::default();
                while let Some(Ok(frame)) = body.frame().await {
                    if let Some(data) = frame.data_ref() {
                        for raw in dec.push(data).unwrap_or_default() {
                            ping = WirePing::decode(raw.as_slice()).unwrap();
                        }
                    }
                }
                let pong = WirePong {
                    reply: format!("halo {}:{} [{}]", ping.text, tenant, auth),
                    total: ping.count + 1,
                };
                let _ = tx
                    .send(Frame::data(frame_message(&pong.encode_to_vec())))
                    .await;
                let _ = tx.send(trailers_frame(0, "")).await;
            }
            "/demo.Echo/ServerStream" => {
                let mut ping = WirePing::default();
                while let Some(Ok(frame)) = body.frame().await {
                    if let Some(data) = frame.data_ref() {
                        for raw in dec.push(data).unwrap_or_default() {
                            ping = WirePing::decode(raw.as_slice()).unwrap();
                        }
                    }
                }
                for i in 1..=ping.count.max(1) {
                    let pong = WirePong {
                        reply: format!("{}-{i}", ping.text),
                        total: i,
                    };
                    let _ = tx
                        .send(Frame::data(frame_message(&pong.encode_to_vec())))
                        .await;
                }
                let _ = tx.send(trailers_frame(0, "")).await;
            }
            "/demo.Echo/ClientStream" => {
                let mut parts = Vec::new();
                let mut total = 0;
                while let Some(Ok(frame)) = body.frame().await {
                    if let Some(data) = frame.data_ref() {
                        for raw in dec.push(data).unwrap_or_default() {
                            let p = WirePing::decode(raw.as_slice()).unwrap();
                            parts.push(p.text);
                            total += p.count;
                        }
                    }
                }
                let pong = WirePong {
                    reply: parts.join("+"),
                    total,
                };
                let _ = tx
                    .send(Frame::data(frame_message(&pong.encode_to_vec())))
                    .await;
                let _ = tx.send(trailers_frame(0, "")).await;
            }
            "/demo.Echo/BidiStream" => {
                let mut n = 0;
                while let Some(Ok(frame)) = body.frame().await {
                    if let Some(data) = frame.data_ref() {
                        for raw in dec.push(data).unwrap_or_default() {
                            let p = WirePing::decode(raw.as_slice()).unwrap();
                            n += 1;
                            let pong = WirePong {
                                reply: format!("echo:{}:{}", p.text, n),
                                total: p.count * 2,
                            };
                            let _ = tx
                                .send(Frame::data(frame_message(&pong.encode_to_vec())))
                                .await;
                        }
                    }
                }
                let _ = tx.send(trailers_frame(0, "")).await;
            }
            _ => {
                let _ = tx.send(trailers_frame(12, "Not%20found")).await;
            }
        }
    });

    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/grpc")
        .body(ServerStreamBody { rx })
        .unwrap()
}

fn compiled_raw_protos() -> Vec<Vec<u8>> {
    let schema = Schema::from_proto_source("echo.proto", SAMPLE_PROTO).unwrap();
    schema.pool.files().map(|f| f.encode_to_vec()).collect()
}

#[test]
fn proto_compile_and_dynamic_json_codec() {
    let schema = Schema::from_proto_source("echo.proto", SAMPLE_PROTO).unwrap();
    assert_eq!(schema.methods.len(), 5);
    assert_eq!(
        schema.method_info("/demo.Echo/Unary").unwrap().kind,
        RpcKind::Unary
    );
    assert_eq!(
        schema.method_info("/demo.Echo/ServerStream").unwrap().kind,
        RpcKind::ServerStreaming
    );
    assert_eq!(
        schema.method_info("/demo.Echo/ClientStream").unwrap().kind,
        RpcKind::ClientStreaming
    );
    assert_eq!(
        schema.method_info("/demo.Echo/BidiStream").unwrap().kind,
        RpcKind::BidiStreaming
    );

    let unary = schema.find_method("/demo.Echo/Unary").unwrap();
    let sample = sample_json(&unary.input());
    assert!(sample.contains("\"text\""));
    assert!(sample.contains("\"count\""));

    let wire = encode_json(&unary.input(), r#"{"text":"kopi","count":7}"#).unwrap();
    let decoded = decode_json(&unary.input(), &wire).unwrap();
    assert!(decoded.contains("\"text\": \"kopi\""));
    assert!(decoded.contains("\"count\": 7"));

    // Binary FileDescriptorSet loading works too.
    let fds_bytes = schema.pool.encode_to_vec();
    let from_bin = Schema::from_descriptor_or_proto("echo.binpb", &fds_bytes).unwrap();
    assert_eq!(from_bin.methods.len(), 5);
}

#[test]
fn grpc_unary_reflection_and_error_status() {
    let addr = start_test_grpc_server(compiled_raw_protos());
    let mut d = Draft::from(SavedRequest::new_in("c".into(), "gRPC test".into()));
    d.req.url = format!("grpc://{addr}");
    d.headers = "x-tenant: bali".into();
    d.req.auth_type = AuthType::Bearer;
    d.req.bearer_token = "ok-token".into();

    // 1. Server Reflection (tests automatic v1 -> v1alpha fallback!)
    let req = d.prepare().unwrap();
    d.grpc
        .start_reflect(req, None, Settings::default().network)
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while d.grpc.reflecting.is_some() {
        assert!(Instant::now() < deadline, "Reflection timed out");
        d.grpc.poll(&mut d.req.url);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(d.grpc.schema.is_some(), "{}", d.grpc.status_note);
    d.grpc
        .select_method("/demo.Echo/Unary".into(), &mut d.req.url);
    assert_eq!(d.req.url, format!("grpc://{addr}/demo.Echo/Unary"));

    // 2. Unary RPC success with metadata + Bearer token + trailers
    d.req.body = r#"{"text":"reqkit","count":41}"#.into();
    d.send_grpc_unary(None, &Settings::default()).unwrap();
    let reply = d
        .pending
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    assert!(reply.ok, "{}", reply.summary);
    assert!(reply.summary.contains("gRPC 0 OK"));
    assert!(reply.text.contains("halo reqkit:bali [Bearer ok-token]"));
    assert!(reply.text.contains("\"total\": 42"));
    assert!(reply.headers.contains("x-server-trailer: reqkit-ok"));

    // 3. Unary RPC error status (16 UNAUTHENTICATED + percent-decoded message)
    d.req.bearer_token = "expired".into();
    d.send_grpc_unary(None, &Settings::default()).unwrap();
    let err_reply = d
        .pending
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    assert!(!err_reply.ok);
    assert!(err_reply.summary.contains("gRPC 16 UNAUTHENTICATED"));
    assert!(err_reply.summary.contains("Token kedaluwarsa"));
}

#[test]
fn grpc_server_client_and_bidi_streaming() {
    let addr = start_test_grpc_server(compiled_raw_protos());
    let schema = Schema::from_proto_source("echo.proto", SAMPLE_PROTO).unwrap();
    let net = Settings::default().network;

    let wait_until = |d: &mut Draft, cond: &dyn Fn(&Draft) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !cond(d) {
            assert!(
                Instant::now() < deadline,
                "Timed out waiting for stream event"
            );
            d.grpc.poll(&mut d.req.url);
            std::thread::sleep(Duration::from_millis(15));
        }
    };

    // 1. Server Streaming
    let mut d = Draft::from(SavedRequest::new_in("c".into(), "ServerStream".into()));
    d.req.url = format!("grpc://{addr}/demo.Echo/ServerStream");
    d.grpc.apply_schema(schema.clone(), &mut d.req.url);
    d.grpc.stream_input = r#"{"text":"item","count":3}"#.into();
    let req = d.prepare().unwrap();
    d.grpc.toggle_stream(req, None, net).unwrap();
    wait_until(&mut d, &|d| !d.grpc.streaming());
    let received: Vec<&String> = d
        .grpc
        .stream_logs
        .iter()
        .filter(|(k, _)| *k == StreamLogKind::Received)
        .map(|(_, s)| s)
        .collect();
    assert_eq!(received.len(), 3);
    assert!(received[0].contains("item-1"));
    assert!(received[2].contains("item-3"));

    // 2. Client Streaming
    let mut d = Draft::from(SavedRequest::new_in("c".into(), "ClientStream".into()));
    d.req.url = format!("grpc://{addr}/demo.Echo/ClientStream");
    d.grpc.apply_schema(schema.clone(), &mut d.req.url);
    let req = d.prepare().unwrap();
    d.grpc.toggle_stream(req, None, net).unwrap();
    wait_until(&mut d, &|d| d.grpc.stream_connected());
    d.grpc.stream_input = r#"{"text":"satu","count":10}"#.into();
    d.grpc.send_stream_message().unwrap();
    d.grpc.stream_input = r#"{"text":"dua","count":25}"#.into();
    d.grpc.send_stream_message().unwrap();
    d.grpc.half_close_stream();
    wait_until(&mut d, &|d| !d.grpc.streaming());
    let joined = d
        .grpc
        .stream_logs
        .iter()
        .filter(|(k, _)| *k == StreamLogKind::Received)
        .map(|(_, s)| s.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("satu+dua"), "{joined}");
    assert!(joined.contains("35"), "{joined}");

    // 3. Bidirectional Streaming
    let mut d = Draft::from(SavedRequest::new_in("c".into(), "BidiStream".into()));
    d.req.url = format!("grpc://{addr}/demo.Echo/BidiStream");
    d.grpc.apply_schema(schema, &mut d.req.url);
    let req = d.prepare().unwrap();
    d.grpc.toggle_stream(req, None, net).unwrap();
    wait_until(&mut d, &|d| d.grpc.stream_connected());

    d.grpc.stream_input = r#"{"text":"halo","count":4}"#.into();
    d.grpc.send_stream_message().unwrap();
    wait_until(&mut d, &|d| {
        d.grpc
            .stream_logs
            .iter()
            .any(|(k, s)| *k == StreamLogKind::Received && s.contains("echo:halo:1"))
    });
    assert!(d.grpc.streaming(), "Bidi stream should stay open");

    d.grpc.stream_input = r#"{"text":"lagi","count":9}"#.into();
    d.grpc.send_stream_message().unwrap();
    wait_until(&mut d, &|d| {
        d.grpc
            .stream_logs
            .iter()
            .any(|(k, s)| *k == StreamLogKind::Received && s.contains("echo:lagi:2"))
    });

    d.grpc.half_close_stream();
    wait_until(&mut d, &|d| !d.grpc.streaming());
    assert!(
        d.grpc
            .stream_logs
            .iter()
            .any(|(k, s)| *k == StreamLogKind::Info && s.contains("0 OK"))
    );
}
