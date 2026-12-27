use crate::{engine::*, ui};
use rustman_core::domain::{
    collection::SavedRequest,
    request::{AuthType, BodyType, HttpMethod},
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};

#[test]
fn request_via_upstream() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let thread = std::thread::spawn(move || {
        let (mut s, _) = server.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut buf = vec![];
        while !buf.ends_with(b"hello") {
            let mut tmp = [0; 512];
            let n = s.read(&mut tmp).unwrap();
            assert!(n > 0);
            buf.extend_from_slice(&tmp[..n]);
        }
        let request = String::from_utf8(buf).unwrap().to_lowercase();
        assert!(
            request.starts_with("post /items?id=1&q=kopi%20susu http/1.1"),
            "{request}"
        );
        assert!(request.contains("authorization: bearer test"));
        assert!(request.contains("x-item: hello"));
        s.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 11\r\n\r\n{\"ok\":true}")
            .unwrap();
    });
    let mut d = Draft::from(SavedRequest::new_in("local".into(), "Test".into()));
    d.req.url = "http://{{base}}/items?id=1".into();
    d.req.method = HttpMethod::Post;
    d.req.body_type = BodyType::Text;
    d.req.body = "{{msg}}".into();
    d.req.auth_type = AuthType::Bearer;
    d.req.bearer_token = "test".into();
    d.vars = serde_json::json!({"msg":"hello"}).to_string();
    let active = rustman_core::domain::environment::AppEnvironment {
        id: "dev".into(),
        name: "Dev".into(),
        is_active: true,
        variables: [
            ("base".into(), addr.to_string()),
            ("msg".into(), "old".into()),
        ]
        .into(),
    };
    d.headers = "X-Item: {{msg}}".into();
    d.params = "q=kopi susu".into();
    d.send_with(Some(&active)).unwrap();
    let result = d
        .pending
        .unwrap()
        .recv_timeout(Duration::from_secs(8))
        .unwrap()
        .unwrap();
    assert!(result.summary.starts_with("201"));
    assert!(result.pretty.unwrap().contains("\"ok\": true"));
    thread.join().unwrap();
}
fn test_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "reqkit-test-{}",
        rustman_core::domain::collection::Collection::new("test".into()).id
    ))
}
#[test]
fn sqlite_saved_tabs_and_formats() {
    let path = test_dir();
    let mut lib = Library::open(&path).unwrap();
    let d = Draft::curl(
        "curl https://example.org -H 'Authorization: Bearer secret'",
        lib.collection.id.clone(),
    )
    .unwrap();
    let r = d.prepare().unwrap();
    let id = r.id.clone();
    lib.save(r).unwrap();
    lib.remember(std::slice::from_ref(&id)).unwrap();
    drop(lib);
    let mut lib = Library::open(&path).unwrap();
    assert_eq!(lib.resume().unwrap().0.len(), 1);
    assert!(!lib.requests[0].headers[0].value.contains("secret"));
    assert!(!lib.export().contains("secret"));
    lib.remove(&id).unwrap();
    assert!(lib.resume().unwrap().0.is_empty());
    assert_eq!(
        lib.import(include_str!(
            "../tests/fixtures/katalog.postman_collection.json"
        ))
        .unwrap(),
        2
    );
    let json = lib.export();
    assert!(json.contains("Daftar produk"));
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}
#[test]
fn egui_tablet_layouts() {
    let path = test_dir();
    let mut app = ui::App::new(&path).unwrap();
    assert!(!app.loading());
    let ctx = egui::Context::default();
    ui::configure(&ctx);
    for (w, h) in [
        (1280., 750.),
        (800., 1194.),
        (1180., 820.),
        (820., 1180.),
        (960., 420.),
    ] {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            ..Default::default()
        };
        let output = ctx.run(raw, |c| app.show(c));
        assert!(output.shapes.len() > 15);
    }
    drop(app);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn egui_phone_layouts() {
    let path = test_dir();
    let mut app = ui::App::new(&path).unwrap();
    let ctx = egui::Context::default();
    ui::configure(&ctx);
    for (w, h) in [
        (360., 780.),
        (390., 844.),
        (412., 915.),
        (360., 420.),
        (800., 360.),
    ] {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            ..Default::default()
        };
        let output = ctx.run(raw, |c| app.show(c));
        assert!(output.shapes.len() > 15, "phone {w}x{h} should render");
    }
    drop(app);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn named_collections() {
    let path = test_dir();
    let mut lib = Library::open(&path).unwrap();
    let mut old = SavedRequest::new_in(lib.collection.id.clone(), "Lama".into());
    lib.save(old.clone()).unwrap();
    assert!(lib.create(" ").is_err());
    lib.create("  Produk  ").unwrap();
    assert!(lib.create("produk").is_err());
    assert_eq!(lib.collection.name, "Produk");
    let new = SavedRequest::new_in(lib.collection.id.clone(), "Baru".into());
    lib.save(new.clone()).unwrap();
    assert!(!lib.export().contains("Lama"));
    assert!(lib.export().contains("Baru"));
    lib.remember(&[old.id.clone(), new.id]).unwrap();
    drop(lib);
    let mut lib = Library::open(&path).unwrap();
    assert_eq!(lib.resume().unwrap().0.len(), 2);
    assert_eq!(lib.collections.len(), 2);
    old.collection_id = lib
        .collections
        .iter()
        .find(|c| c.name == "Produk")
        .unwrap()
        .id
        .clone();
    lib.save(old.clone()).unwrap();
    assert_eq!(lib.requests.len(), 2);
    assert!(
        lib.requests
            .iter()
            .all(|r| r.collection_id == old.collection_id)
    );
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn duplicate_and_rename_independently() {
    let path = test_dir();
    let mut lib = Library::open(&path).unwrap();
    let id = lib.collection.id.clone();
    lib.rename_collection(&id, "Toko").unwrap();
    assert_eq!(lib.collection.name, "Toko");
    let mut r = SavedRequest::new_in(id.clone(), "Barang".into());
    r.method = HttpMethod::Patch;
    r.url = "https://example.org/1".into();
    r.body_type = BodyType::Json;
    r.body = "{}".into();
    lib.save(r.clone()).unwrap();
    assert_eq!(lib.duplicate_request(&r.id).unwrap(), "Barang (Salinan)");
    assert_eq!(lib.duplicate_request(&r.id).unwrap(), "Barang (Salinan 2)");
    assert!(lib.rename_request(&r.id, " ").is_err());
    lib.rename_request(&r.id, "Produk").unwrap();
    assert_eq!(lib.duplicate_collection(&id).unwrap(), "Toko (Salinan)");
    let other = lib.collection.id.clone();
    assert!(lib.rename_collection(&other, "toko").is_err());
    lib.rename_collection(&other, "Uji").unwrap();
    lib.remove(&r.id).unwrap();
    drop(lib);
    let lib = Library::open(&path).unwrap();
    assert!(
        lib.collections
            .iter()
            .any(|c| c.id == other && c.name == "Uji")
    );
    assert_eq!(lib.requests.len(), 5);
    let copies: Vec<_> = lib
        .requests
        .iter()
        .filter(|r| r.collection_id == other)
        .collect();
    assert_eq!(copies.len(), 3);
    assert!(copies.iter().any(|c| c.name == "Produk"));
    assert!(
        copies
            .iter()
            .all(|c| c.id != r.id && c.method == r.method && c.body == r.body && c.url == r.url)
    );
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn all_methods_on_wire() {
    assert_eq!(HttpMethod::all().len(), 7);
    for method in HttpMethod::all() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut data = Vec::new();
            while !data.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                data.push(byte[0]);
            }
            stream
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .unwrap();
            String::from_utf8(data).unwrap()
        });
        let mut d = Draft::from(SavedRequest::new_in("a".into(), "b".into()));
        d.req.method = method.clone();
        d.req.url = format!("http://{addr}/check");
        d.send().unwrap();
        let result = d
            .pending
            .unwrap()
            .recv_timeout(Duration::from_secs(8))
            .unwrap()
            .unwrap();
        assert!(result.summary.starts_with("204"));
        assert!(
            handle
                .join()
                .unwrap()
                .starts_with(&format!("{method} /check HTTP/1.1"))
        );
    }
}

#[test]
fn workspace_folders_and_deletion() {
    let path = test_dir();
    let mut lib = Library::open(&path).unwrap();
    let root = lib.collection.id.clone();
    lib.import(include_str!(
        "../tests/fixtures/katalog.postman_collection.json"
    ))
    .unwrap();
    let folder = lib
        .folders(&root)
        .into_iter()
        .find(|(_, s)| s == "Produk")
        .unwrap()
        .0;
    lib.folder(&folder, "Detail", None).unwrap();
    assert!(lib.folder(&folder, "detail", None).is_err());
    let child = lib
        .folders(&root)
        .into_iter()
        .find(|(_, s)| s == "Produk / Detail")
        .unwrap()
        .0;
    lib.folder(&folder, "Baru", Some(&child)).unwrap();
    let mut r = SavedRequest::new_in(root.clone(), "Contoh".into());
    r.group_id = Some(child.clone());
    lib.save(r).unwrap();
    lib.duplicate_collection(&root).unwrap();
    let dest = lib.collection.id.clone();
    lib.delete_collection(&root).unwrap();
    drop(lib);
    let mut lib = Library::open(&path).unwrap();
    let copy = lib
        .folders(&dest)
        .into_iter()
        .find(|(_, s)| s == "Produk / Baru")
        .unwrap()
        .0;
    assert_ne!(copy, child);
    assert_eq!(lib.requests.len(), 3);
    assert!(
        lib.requests
            .iter()
            .any(|r| r.group_id == Some(copy.clone()))
    );
    assert!(lib.export().contains("Contoh"));
    lib.delete_collection(&dest).unwrap();
    assert!(lib.groups.is_empty() && lib.requests.is_empty());
    assert_eq!(lib.collections.len(), 1);
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}
#[test]
fn recover_drafts_and_history() {
    let path = test_dir();
    let lib = Library::open(&path).unwrap();
    let mut d = Draft::from(SavedRequest::new_in(
        lib.collection.id.clone(),
        "draft".into(),
    ));
    d.req.url = "https://{{base}}/list?token=private".into();
    d.req.body_type = BodyType::Json;
    d.req.body = "{unfinished".into();
    d.req.bearer_token = "private".into();
    d.headers = "Authorization: private\nAccept: application/json".into();
    d.params = "key=private\nincomplete".into();
    d.vars = r#"{"token":"private","base":"example.org"}"#.into();
    d.page = 2;
    let mut snapshot = vec![];
    lib.record(d.req.clone(), 202, 45).unwrap();
    lib.autosave(
        &[
            Draft::from(
                d.req
                    .duplicate_in(lib.collection.id.clone(), "other".into()),
            ),
            d,
        ],
        1,
        &mut snapshot,
    )
    .unwrap();
    assert!(!String::from_utf8(snapshot).unwrap().contains("private"));
    drop(lib);
    let mut lib = Library::open(&path).unwrap();
    let (tabs, index) = lib.resume().unwrap();
    assert_eq!(index, 1);
    let d = &tabs[index];
    assert_eq!(d.req.body, "{unfinished");
    assert_eq!(d.page, 2);
    assert!(d.params.contains("incomplete"));
    assert_eq!(d.environment().unwrap().variables["base"], "example.org");
    let rows = lib.history().unwrap();
    assert_eq!(rows[0].status, 202);
    let replay = lib.replay(&rows[0].id).unwrap();
    assert_ne!(replay.req.id, d.req.id);
    assert!(!replay.req.url.contains("private"));
    assert!(replay.req.bearer_token.is_empty());
    rustman_store::clear_history(&lib.db).unwrap();
    assert!(lib.history().unwrap().is_empty());
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}
#[test]
fn environments_persist() {
    let path = test_dir();
    let mut lib = Library::open(&path).unwrap();
    lib.save_env(None, "Dev", r#"{"base":"test"}"#).unwrap();
    let id = lib.active_env().unwrap().id.clone();
    assert!(lib.save_env(None, "Dev", "{}").is_err());
    assert!(lib.save_env(None, "Prod", "not json").is_err());
    lib.save_env(None, "Prod", "{}").unwrap();
    assert_eq!(lib.active_env().unwrap().name, "Prod");
    lib.activate(Some(&id)).unwrap();
    drop(lib);
    let mut lib = Library::open(&path).unwrap();
    assert_eq!(lib.active_env().unwrap().variables["base"], "test");
    lib.save_env(Some(&id), "QA", "{}").unwrap();
    assert_eq!(lib.envs.len(), 2);
    lib.delete_env(&id).unwrap();
    assert!(lib.active_env().is_none());
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}

fn capture(d: &mut Draft) -> (String, Vec<u8>) {
    capture_reply(d).0
}
fn capture_reply(d: &mut Draft) -> ((String, Vec<u8>), Reply) {
    capture_configured(d, &Default::default())
}
fn capture_configured(
    d: &mut Draft,
    settings: &crate::settings::Settings,
) -> ((String, Vec<u8>), Reply) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    d.req.url = format!("http://{}/form", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut head = vec![];
        while !head.ends_with(b"\r\n\r\n") {
            let mut b = [0];
            s.read_exact(&mut b).unwrap();
            head.push(b[0]);
        }
        let head = String::from_utf8(head).unwrap();
        let size = head
            .lines()
            .find_map(|line| {
                line.to_lowercase()
                    .strip_prefix("content-length: ")
                    .and_then(|v| v.parse().ok())
            })
            .unwrap_or(0);
        let mut data = vec![0; size];
        s.read_exact(&mut data).unwrap();
        s.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .unwrap();
        (head, data)
    });
    d.send_configured(None, settings).unwrap();
    let response = d
        .pending
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(8))
        .unwrap()
        .unwrap();
    assert_eq!(response.status, 204);
    (handle.join().unwrap(), response)
}
#[test]
fn encoded_form_and_cookie() {
    let mut d = Draft::curl(
        "curl https://example.org -F 'nama={{product}}' -F 'extra=+&=' -b 'sid=abc+1; lang=id'",
        "a".into(),
    )
    .unwrap();
    d.vars = r#"{"product":"teh susu"}"#.into();
    d.headers = "Content-Type: application/json".into();
    let mut unused = crate::forms::new_field(true);
    unused.enabled = false;
    d.req.form_data_fields.push(unused);
    let (headers, body) = capture(&mut d);
    assert!(headers.starts_with("POST "));
    assert!(headers.contains("cookie: sid=abc+1; lang=id"));
    assert!(headers.contains("application/x-www-form-urlencoded"));
    assert_eq!(body, b"nama=teh+susu&extra=%2B%26%3D");
    assert!(d.sent.take().unwrap().0.cookie_string.is_empty());
    d.req.cookie_string = "sid={{missing}}".into();
    assert!(d.send().is_err());
}
#[test]
fn multipart_bytes_and_reselect() {
    let mut d = Draft::curl(
        "curl https://example.org -F 'foto=@/tmp/x.png' -F 'item=ABC'",
        "a".into(),
    )
    .unwrap();
    let id = d.req.form_data_fields[0].id.clone();
    assert!(d.send().unwrap_err().contains("Pilih ulang"));
    let bytes = vec![0, 255, 17, 13, 10, 29];
    d.files
        .attach(
            &mut d.req,
            &id,
            "contoh.bin".into(),
            "application/octet-stream".into(),
            bytes.clone(),
        )
        .unwrap();
    let (headers, body) = capture(&mut d);
    assert!(headers.contains("multipart/form-data; boundary="));
    assert!(body.windows(bytes.len()).any(|v| v == bytes));
    let text = String::from_utf8_lossy(&body);
    assert!(text.contains("name=\"foto\"; filename=\"contoh.bin\""));
    assert!(text.contains("application/octet-stream"));
    assert!(text.contains("name=\"item\"\r\n\r\nABC"));
    assert!(
        d.sent.take().unwrap().0.form_data_fields[0]
            .file_data
            .is_none()
    );
    let mut reopened = Draft::from(d.prepare().unwrap());
    assert!(reopened.send().unwrap_err().contains("Pilih ulang"));
    assert!(
        d.files
            .attach(
                &mut d.req,
                &id,
                "bad".into(),
                "".into(),
                vec![0; 10 * 1024 * 1024 + 1]
            )
            .is_err()
    );
    assert_eq!(d.files.size(), bytes.len());
}
#[test]
fn jwt_and_form_secrets() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let mut d = Draft::curl(
        "curl https://example.org -F 'password=demo-only'",
        "a".into(),
    )
    .unwrap();
    d.req.auth_type = AuthType::JwtUser;
    d.req.jwt_subject = "{{user}}".into();
    d.vars = r#"{"user":"tester"}"#.into();
    assert!(d.send().is_err());
    d.req.jwt_secret = "example-test-value".into();
    let (headers, body) = capture(&mut d);
    assert_eq!(body, b"password=demo-only");
    let token = headers
        .lines()
        .find_map(|s| s.strip_prefix("authorization: Bearer "))
        .unwrap();
    let parts = token.split('.').collect::<Vec<_>>();
    assert_eq!(parts.len(), 3);
    let decode = |s: &str| {
        serde_json::from_slice::<serde_json::Value>(&URL_SAFE_NO_PAD.decode(s).unwrap()).unwrap()
    };
    assert_eq!(decode(parts[0])["alg"], "HS256");
    assert_eq!(decode(parts[1])["sub"], "tester");
    let saved = d.sent.take().unwrap().0;
    assert!(saved.jwt_secret.is_empty() && saved.form_data_fields[0].value.is_empty());
}

#[test]
fn pretty_preserves_literals_and_reports_invalid_json() {
    use crate::viewer::prettify;
    let source = r#"{"z":"v\"\\é","a":[1.2300e+04,true,null,{},[]],"z":1234567890123456789012345}"#;
    let formatted = prettify(source).unwrap();
    assert_eq!(
        formatted,
        r#"{
  "z": "v\"\\é",
  "a": [
    1.2300e+04,
    true,
    null,
    {},
    []
  ],
  "z": 1234567890123456789012345
}"#
    );
    assert_eq!(prettify(&formatted).unwrap(), formatted);
    assert!(prettify("{\n\"a\":}").unwrap_err().contains("baris 2"));
    assert!(prettify("[1,]").is_err());
}
#[test]
fn search_page_boundaries_and_dense_matches() {
    use crate::viewer::{PAGE, Viewer};
    let mut view = Viewer::default();
    let text = format!(
        "{}💚café\n{}💚café",
        "a".repeat(PAGE - 5),
        "b\n".repeat(216)
    );
    view.query = "💚café".into();
    view.sync(&text, 0);
    assert_eq!(view.count, 2);
    assert!(text[view.range(&text)].contains("💚café"));
    view.select(&text, 1);
    assert!(view.page > 1);
    assert!(text[view.range(&text)].ends_with("💚café"));
    view.select(&text, 2);
    assert_eq!(view.page, 0);
    let other = "aa".repeat(9000);
    view.query = "aa".into();
    view.sync(&other, 2);
    assert_eq!(view.count, 9000);
    view.select(&other, 8999);
    assert_eq!(view.hit, Some(17998..18000));
    view.query.clear();
    view.sync(&other, 2);
    assert!(view.hit.is_none());
}
#[test]
fn ten_mib_response_and_truncation() {
    use crate::viewer::{LIMIT, Viewer};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut tmp = [0; 1500];
        let _ = sock.read(&mut tmp).unwrap();
        write!(
            sock,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            LIMIT + 8
        )
        .unwrap();
        sock.write_all(&vec![b'x'; LIMIT - 5]).unwrap();
        sock.write_all(b"END99OVERFLOW").unwrap();
    });
    let mut d = Draft::from(SavedRequest::new_in("a".into(), "b".into()));
    d.req.url = format!("http://{addr}");
    d.send().unwrap();
    let reply = d
        .pending
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(15))
        .unwrap()
        .unwrap();
    server.join().unwrap();
    assert_eq!(reply.text.len(), LIMIT);
    assert!(reply.summary.contains("10 MiB"));
    let mut v = Viewer::default();
    v.query = "END99".into();
    v.sync(&reply.text, 0);
    assert_eq!(v.count, 1);
    assert_eq!(v.page, v.pages.len() - 1);
    assert!(reply.text[v.range(&reply.text)].ends_with("END99"));
}

#[test]
fn collection_transfer_formats_and_conflicts() {
    use crate::transfer::{parse, project};
    let path = test_dir();
    let mut lib = Library::open(&path).unwrap();
    lib.save_env(None, "Dev", r#"{"base":"local"}"#).unwrap();
    let spec = "openapi: 3.0.0\ninfo: {title: Toko, version: '1'}\nservers:\n  - url: https://example.org\npaths:\n  /produk:\n    get:\n      tags: [Produk]\n      operationId: getProducts\n      responses: {}\n";
    let (_, out) = parse(spec).unwrap();
    assert_eq!(out.collections[0].all_requests().len(), 1);
    assert!(!out.environments.is_empty());
    lib.apply_import(&out, false, false).unwrap();
    assert_eq!(lib.envs.len(), 1);
    lib.apply_import(&out, false, true).unwrap();
    assert_eq!(lib.collection.name, "Toko (2)");
    assert!(lib.envs.len() > 1);
    assert_eq!(lib.active_env().unwrap().name, "Dev");
    let backup = lib.native_file(true);
    let (_, all) = parse(&backup).unwrap();
    assert_eq!(all.collections.len(), 3);
    assert_eq!(all.collections[1].all_groups().len(), 1);
    assert_eq!(lib.apply_import(&all, false, false).unwrap(), 2);
    assert_eq!(lib.collections.len(), 6);
    assert_eq!(lib.requests.len(), 4);
    let (_,swagger)=parse(r#"{"swagger":"2.0","info":{"title":"V2","version":"1"},"paths":{"/users":{"get":{"responses":{}}}}}"#).unwrap();
    assert_eq!(swagger.collections[0].all_requests().len(), 1);
    let bru = "meta {\n  name: Detail\n  type: http\n  seq: 1\n}\nget {\n  url: https://example.org\n  body: none\n  auth: none\n}\n";
    let files = serde_json::json!({"bruno.json":r#"{"version":"1","name":"API","type":"collection"}"#,"Produk/detail.bru":bru});
    let (_, tree) = project(files.to_string().as_bytes()).unwrap();
    assert_eq!(tree.collections[0].all_requests().len(), 1);
    assert_eq!(parse(bru).unwrap().1.collections[0].all_requests().len(), 1);
    assert!(parse("not a collection").is_err());
    assert!(parse(&"a".repeat(crate::transfer::LIMIT + 1)).is_err());
    let d = Draft::curl("http GET example.org/search q==rust", "id".into()).unwrap();
    assert!(d.req.url.contains("q=rust"));
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn fetch_collection_with_environment_header() {
    use crate::transfer::fetch;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            s.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
        }
        let body = include_str!("../tests/fixtures/katalog.postman_collection.json");
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        String::from_utf8(head).unwrap().to_lowercase()
    });
    let env = rustman_core::domain::environment::AppEnvironment {
        id: "1".into(),
        is_active: true,
        name: "Dev".into(),
        variables: [
            ("base".into(), format!("http://{addr}")),
            ("token".into(), "sample-test".into()),
        ]
        .into(),
    };
    let (_, out) = fetch(
        "{{base}}/spec".into(),
        "Authorization: Bearer {{token}}".into(),
        Some(env),
    )
    .unwrap();
    let head = server.join().unwrap();
    assert!(head.starts_with("get /spec "));
    assert!(head.contains("authorization: bearer sample-test"));
    assert_eq!(out.collections[0].all_requests().len(), 2);
    assert!(fetch("file:///test".into(), String::new(), None).is_err());
    assert!(fetch("https://{{missing}}/test".into(), String::new(), None).is_err());
}

#[test]
fn scripts_on_wire() {
    let mut d = Draft::from(SavedRequest::new_in("abc".into(), "script".into()));
    d.req.method = HttpMethod::Post;
    d.req.body_type = BodyType::Text;
    d.req.pre_request_script =
        "set_header(\"X-ReqKit\", \"Android\")\nset_env(\"answer\", \"42\")\nset_body(\"changed\")\nprint(\"ok\")"
            .into();
    d.req.test_script =
        "test(\"success\", response.status == 204)\ntest(\"failure\", response.status == 200)"
            .into();
    let ((headers, body), r) = capture_reply(&mut d);
    assert!(headers.to_lowercase().contains("x-reqkit: android"));
    assert_eq!(body, b"changed");
    assert_eq!(r.changes, vec![("answer".into(), "42".into())]);
    assert_eq!(r.log.len(), 3);
    assert!(r.log[1].0 && !r.log[2].0);
    assert!(d.req.body.is_empty());
}
#[test]
fn scripts_require_review_and_abort() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let mut req = SavedRequest::new_in("a".into(), "invalid".into());
    req.url = format!("http://{}", server.local_addr().unwrap());
    req.pre_request_script = "set_env(".into();
    let mut d = Draft::from(req);
    assert!(d.send().is_err());
    d.trusted = true;
    d.send().unwrap();
    let r = d
        .pending
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(3))
        .unwrap()
        .unwrap();
    assert!(r.blocked && !r.log[0].0);
    assert_eq!(
        server.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn socket_round_trip_and_remote_close() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{accept_async, tungstenite::Message};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}/echo", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(8), async {
                    let (stream, _) = tokio::net::TcpListener::from_std(listener)
                        .unwrap()
                        .accept()
                        .await
                        .unwrap();
                    let mut ws = accept_async(stream).await.unwrap();
                    let msg = ws.next().await.unwrap().unwrap();
                    assert_eq!(msg.to_text().unwrap(), "halo");
                    ws.send(msg).await.unwrap();
                    ws.send(Message::binary(vec![0, 1, 2])).await.unwrap();
                    ws.close(None).await.unwrap();
                })
                .await
                .unwrap()
            })
    });
    let mut s = crate::socket::Socket::default();
    s.toggle(url, Default::default()).unwrap();
    let mut sent = false;
    for _ in 0..800 {
        s.poll();
        if !s.active() {
            break;
        }
        if s.connected && !sent {
            s.input = "halo".into();
            s.send();
            sent = true
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(sent && !s.active(), "{:?}", s.lines);
    assert!(
        s.lines
            .iter()
            .any(|l| l.starts_with("MASUK") && l.contains("halo"))
    );
    assert!(s.lines.iter().any(|l| l.contains("00, 01, 02")));
    server.join().unwrap();
}

#[test]
fn preferences_roundtrip() {
    use crate::settings::*;
    let path = test_dir();
    let lib = Library::open(&path).unwrap();
    let mut s = Settings::load(&lib.db).unwrap();
    assert_eq!(s, Settings::default());
    s.layout = LayoutMode::Columns;
    assert!(s.columns(810.) && !s.columns(540.));
    s.network.seconds = 15;
    s.network.http1 = true;
    s.network.tls = Tls::V13;
    s.font = 18;
    s.test = "print(\"stored\")".into();
    s.save(&lib.db).unwrap();
    drop(lib);
    let lib = Library::open(&path).unwrap();
    assert_eq!(Settings::load(&lib.db).unwrap(), s);
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}
#[test]
fn global_scripts_are_opt_in() {
    let mut d = Draft::from(SavedRequest::new_in("group".into(), "item".into()));
    d.req.pre_request_script = "print(\"local\")".into();
    d.req.test_script = "print(\"after\")".into();
    let mut s = crate::settings::Settings {
        pre: "set_header(\"X-Global\", \"yes\")\nprint(\"before\")".into(),
        test: "print(\"check\")\ntest(\"valid\", response.status == 204)".into(),
        ..Default::default()
    };
    let ((head, _), result) = capture_configured(&mut d, &s);
    assert!(!head.to_lowercase().contains("x-global"));
    assert_eq!(result.log.len(), 2);
    s.enabled = true;
    let ((head, _), result) = capture_configured(&mut d, &s);
    assert!(head.to_lowercase().contains("x-global: yes"));
    assert_eq!(
        result.log.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(),
        [
            "[Global · Pra] before",
            "[Pra] local",
            "[Global · Tes] check",
            "[Tes] after",
            "LULUS · valid"
        ]
    );
}
#[test]
fn configured_deadline_stops_request() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut d = Draft::from(SavedRequest::new_in("g".into(), "slow".into()));
    d.req.url = format!("http://{}/", listener.local_addr().unwrap());
    let mut s = crate::settings::Settings::default();
    s.network.seconds = 1;
    let start = std::time::Instant::now();
    d.send_configured(None, &s).unwrap();
    let r = d
        .pending
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(4))
        .unwrap()
        .unwrap();
    assert!(!r.ok && r.status == 0 && start.elapsed() >= Duration::from_millis(900));
}

#[test]
fn undo_redo_is_local_and_does_not_restore_secrets() {
    use crate::edits::Edit;
    let mut d = Draft::from(SavedRequest::new_in("test".into(), "first".into()));
    d.req.basic_pass = "old".into();
    let first = Edit::capture(&d);
    d.req.url = "https://example.org".into();
    d.req.method = HttpMethod::Post;
    d.req.body = "hello".into();
    d.remember_change(first);
    d.req.basic_pass.clear();
    d.step(false);
    assert!(d.req.url.is_empty() && d.req.body.is_empty() && d.req.basic_pass.is_empty());
    assert_eq!(d.req.method, HttpMethod::Get);
    d.step(true);
    assert_eq!(d.req.body, "hello");
    assert_eq!(d.req.method, HttpMethod::Post);
    d.step(false);
    let before = Edit::capture(&d);
    d.headers = "Accept: application/json".into();
    d.remember_change(before);
    assert!(!d.can_step(true));
    let second = Draft::from(d.req.clone());
    assert!(!second.can_step(false));
    for i in 0..40 {
        let before = Edit::capture(&d);
        d.req.body = i.to_string();
        d.remember_change(before);
    }
    for _ in 0..30 {
        d.step(false)
    }
    assert_eq!(d.req.body, "9");
    assert!(!d.can_step(false));
}
#[test]
fn old_settings_gain_theme_and_split() {
    use crate::settings::{Settings, Theme};
    let s: Settings =
        serde_json::from_str(r#"{"font":18,"enabled":true,"network":{"seconds":15}}"#).unwrap();
    assert_eq!(
        (s.theme, s.split, s.font, s.network.seconds),
        (Theme::Violet, 50, 18, 15)
    );
    let path = test_dir();
    let lib = Library::open(&path).unwrap();
    assert_eq!(Settings::load(&lib.db).unwrap(), Settings::default());
    let mut s = s;
    for theme in [
        Theme::Violet,
        Theme::Light,
        Theme::Amber,
        Theme::Nord,
        Theme::Midnight,
        Theme::Dracula,
    ] {
        s.theme = theme;
        s.split = 65;
        s.save(&lib.db).unwrap();
        assert_eq!(Settings::load(&lib.db).unwrap(), s);
    }
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn placement_rejects_invalid_folders_and_preserves_source() {
    let path = test_dir();
    let mut lib = Library::open(&path).unwrap();
    let source = lib.collection.id.clone();
    lib.folder(&source, "A", None).unwrap();
    let folder = lib.folders(&source)[0].0.clone();
    let r = lib
        .place_request(
            Placement::New("Item", HttpMethod::Get),
            &source,
            Some(folder.clone()),
        )
        .unwrap();
    lib.create("Other").unwrap();
    let target = lib.collection.id.clone();
    assert!(
        lib.place_request(Placement::Move(&r.id), &target, Some(folder))
            .is_err()
    );
    assert!(
        lib.place_request(Placement::Copy(&r.id), "missing", None)
            .is_err()
    );
    assert!(
        lib.place_request(Placement::New("  ", HttpMethod::Get), &target, None)
            .is_err()
    );
    assert_eq!(lib.requests.len(), 1);
    assert_eq!(lib.requests[0].collection_id, source);
    let moved = lib
        .place_request(Placement::Move(&r.id), &target, None)
        .unwrap();
    assert_eq!(moved.id, r.id);
    assert!(moved.group_id.is_none());
    drop(lib);
    let lib = Library::open(&path).unwrap();
    assert_eq!(lib.requests.len(), 1);
    assert!(lib.requests[0].group_id.is_none());
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn reorder_requests_persists_and_drives_runner_order() {
    let path = test_dir();
    let mut lib = Library::open(&path).unwrap();
    let col = lib.collection.id.clone();

    let mk = |l: &mut Library, name: &str, group: Option<String>| {
        let mut r = SavedRequest::new_in(col.clone(), name.into());
        r.url = format!("https://example.org/{name}");
        r.group_id = group;
        l.save(r.clone()).unwrap();
        r.id
    };

    let r1 = mk(&mut lib, "Pertama", None);
    let r2 = mk(&mut lib, "Kedua", None);
    let r3 = mk(&mut lib, "Ketiga", None);

    lib.folder(&col, "Auth", None).unwrap();
    let folder = lib.folders(&col)[0].0.clone();
    let f1 = mk(&mut lib, "Login", Some(folder.clone()));
    let f2 = mk(&mut lib, "Profil", Some(folder.clone()));

    let runner_names = |l: &Library| -> Vec<String> {
        l.tree(&l.collection)
            .all_requests()
            .into_iter()
            .map(|r| r.name.clone())
            .collect()
    };
    assert_eq!(
        runner_names(&lib),
        vec!["Pertama", "Kedua", "Ketiga", "Login", "Profil"]
    );

    // Move "Ketiga" up twice to top of root requests
    assert!(lib.move_request_order(&r3, true).unwrap());
    assert!(lib.move_request_order(&r3, true).unwrap());
    assert!(!lib.move_request_order(&r3, true).unwrap());
    assert_eq!(lib.request_position(&r3), Some((0, 3)));
    assert_eq!(lib.request_position(&r2), Some((2, 3)));

    // Move "Login" down inside folder
    assert!(lib.move_request_order(&f1, false).unwrap());
    assert!(!lib.move_request_order(&f1, false).unwrap());
    assert_eq!(lib.request_position(&f2), Some((0, 2)));
    assert_eq!(lib.request_position(&f1), Some((1, 2)));

    assert_eq!(
        runner_names(&lib),
        vec!["Ketiga", "Pertama", "Kedua", "Profil", "Login"]
    );

    // Re-saving an edited request preserves its manual order
    let mut edited = lib.requests.iter().find(|r| r.id == r1).unwrap().clone();
    edited.url = "https://example.org/pertama-v2".into();
    lib.save(edited).unwrap();
    assert_eq!(
        runner_names(&lib),
        vec!["Ketiga", "Pertama", "Kedua", "Profil", "Login"]
    );

    // Order survives reopening SQLite
    drop(lib);
    let lib = Library::open(&path).unwrap();
    assert_eq!(
        runner_names(&lib),
        vec!["Ketiga", "Pertama", "Kedua", "Profil", "Login"]
    );
    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn unsaved_indicator_tracks_new_edited_and_saved_drafts() {
    let path = test_dir();
    let mut lib = Library::open(&path).unwrap();
    let col = lib.collection.id.clone();

    let mut d = Draft::from(SavedRequest::new_in(col, "Produk".into()));
    d.req.url = "https://example.org/products".into();
    d.req.auth_type = AuthType::Bearer;
    d.req.bearer_token = "rahasia-sesi".into();

    // Brand-new unsaved draft
    assert!(d.is_unsaved(None));

    // After saving (even though secret is stripped in SQLite), draft is clean
    let prepared = d.prepare().unwrap();
    lib.save(prepared).unwrap();
    let saved = lib.requests.iter().find(|r| r.id == d.req.id);
    assert!(!d.is_unsaved(saved));

    // Editing URL marks unsaved
    d.req.url = "https://example.org/products?v=2".into();
    assert!(d.is_unsaved(saved));

    // Reverting URL clears unsaved
    d.req.url = "https://example.org/products".into();
    assert!(!d.is_unsaved(saved));

    // Editing header or script marks unsaved
    d.headers = "X-Test: 1".into();
    assert!(d.is_unsaved(saved));

    // Saving updated header clears unsaved
    lib.save(d.prepare().unwrap()).unwrap();
    let saved = lib.requests.iter().find(|r| r.id == d.req.id);
    assert!(!d.is_unsaved(saved));

    // Malformed in-progress header marks unsaved
    d.headers = "X-Broken-Header".into();
    assert!(d.is_unsaved(saved));

    drop(lib);
    std::fs::remove_dir_all(path).unwrap();
}
