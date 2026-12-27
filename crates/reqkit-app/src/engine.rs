use crate::settings::{Network, Settings};
use rustman_core::{
    domain::{
        collection::{Collection, SavedRequest},
        environment::AppEnvironment,
        request::{AuthType, BodyType, KeyValue, sync_params_from_url},
    },
    run::{Runner, SendOptions},
};
use rustman_store as store;
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
    time::Instant,
};

fn copy_name(base: &str, exists: impl Fn(&str) -> bool) -> String {
    let mut name = format!("{base} (Salinan)");
    let mut n = 2;
    while exists(&name) {
        name = format!("{base} (Salinan {n})");
        n += 1;
    }
    name
}
pub enum Placement<'a> {
    New(&'a str, rustman_core::domain::request::HttpMethod),
    Move(&'a str),
    Copy(&'a str),
}
pub struct Library {
    pub(crate) dir: std::path::PathBuf,
    pub(crate) db: store::Connection,
    pub groups: Vec<rustman_core::domain::group::Group>,
    pub envs: Vec<AppEnvironment>,
    pub collection: Collection,
    pub collections: Vec<Collection>,
    pub requests: Vec<SavedRequest>,
}
impl Library {
    pub fn open(path: &Path) -> Result<Self, String> {
        let db = store::open(path).map_err(|e| e.to_string())?;

        let mut collections = store::get_collections(&db)?;
        if collections.is_empty() {
            let c = Collection::new("Koleksi lokal".into());
            store::create_collection(&db, &c)?;
            collections.push(c);
        }
        let mut lib = Self {
            dir: path.to_path_buf(),
            envs: store::get_environments(&db)?,
            groups: vec![],
            db,
            collection: collections[0].clone(),
            collections,
            requests: vec![],
        };
        lib.refresh()?;
        Ok(lib)
    }
    pub(crate) fn refresh(&mut self) -> Result<(), String> {
        let mut all = vec![];
        for c in &self.collections {
            all.extend(store::get_requests(&self.db, &c.id)?);
        }
        self.groups = store::get_groups(&self.db)?;
        self.requests = all;
        Ok(())
    }
    fn validate_name(&self, name: &str, except: Option<&str>) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Isi nama koleksi.".into());
        }
        if self
            .collections
            .iter()
            .any(|c| Some(c.id.as_str()) != except && c.name.to_lowercase() == name.to_lowercase())
        {
            return Err("Nama koleksi sudah digunakan.".into());
        }
        Ok(())
    }
    pub fn create(&mut self, name: &str) -> Result<(), String> {
        self.validate_name(name, None)?;
        let c = Collection::new(name.trim().into());
        store::create_collection(&self.db, &c)?;
        self.collections.push(c.clone());
        self.collection = c;
        Ok(())
    }
    pub fn rename_collection(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        self.validate_name(name, Some(id))?;
        let c = self
            .collections
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or("Koleksi tidak ditemukan")?;
        store::update_collection(&self.db, id, name)?;
        c.name = name.into();
        if self.collection.id == id {
            self.collection = c.clone();
        }
        Ok(())
    }
    pub fn rename_request(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Isi nama permintaan.".into());
        }
        let mut r = self
            .requests
            .iter()
            .find(|r| r.id == id)
            .cloned()
            .ok_or("Permintaan tidak ditemukan")?;
        r.name = name.into();
        self.save(r)
    }
    pub fn duplicate_request(&mut self, id: &str) -> Result<String, String> {
        let r = self
            .requests
            .iter()
            .find(|r| r.id == id)
            .ok_or("Permintaan tidak ditemukan")?;
        let target = r.collection_id.clone();
        let folder = r.group_id.clone();
        self.place_request(Placement::Copy(id), &target, folder)
            .map(|r| r.name)
    }

    pub fn place_request(
        &mut self,
        action: Placement<'_>,
        target: &str,
        folder: Option<String>,
    ) -> Result<SavedRequest, String> {
        if !self.collections.iter().any(|c| c.id == target) {
            return Err("Koleksi tujuan tidak ditemukan.".into());
        }
        if let Some(id) = &folder
            && !self.folders(target).iter().any(|(f, _)| f == id)
        {
            return Err("Folder bukan milik koleksi tujuan.".into());
        }
        let siblings = || {
            self.requests
                .iter()
                .filter(|r| r.collection_id == target && r.group_id == folder)
        };
        let next = siblings()
            .map(|r| r.sort_order)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let moving = matches!(action, Placement::Move(_));
        let copy_src = match action {
            Placement::Copy(id) => Some(id.to_owned()),
            _ => None,
        };
        let mut req = match action {
            Placement::New(name, method) => {
                let name = name.trim();
                if name.is_empty() {
                    return Err("Isi nama permintaan.".into());
                }
                let mut r = SavedRequest::new_in(target.into(), name.into());
                r.method = method;
                r
            }
            Placement::Move(id) | Placement::Copy(id) => {
                let source = self
                    .requests
                    .iter()
                    .find(|r| r.id == id)
                    .ok_or("Permintaan tidak ditemukan.")?;
                if moving {
                    if source.collection_id == target && source.group_id == folder {
                        return Err("Pilih koleksi atau folder lain.".into());
                    }
                    source.clone()
                } else {
                    let exists = |name: &str| {
                        self.requests
                            .iter()
                            .any(|r| r.collection_id == target && r.name.eq_ignore_ascii_case(name))
                    };
                    let name = if source.collection_id == target || exists(&source.name) {
                        copy_name(&source.name, exists)
                    } else {
                        source.name.clone()
                    };
                    source.duplicate_in(target.into(), name)
                }
            }
        };
        req.collection_id = target.into();
        req.group_id = folder;
        req.sort_order = next;
        // A single SQLite upsert moves the saved row. The live draft stays separate.
        if !moving {
            crate::forms::strip_private(&mut req);
        }
        store::create_request(&self.db, &req)?;
        if let Some(src_id) = copy_src {
            crate::forms::copy_attachments(&self.dir, &src_id, &req.id);
            crate::grpc::copy_cached_schema(&self.dir, &src_id, &req.id);
        }
        self.requests.retain(|r| r.id != req.id);
        self.requests.push(req.clone());
        Ok(req)
    }
    pub fn duplicate_collection(&mut self, id: &str) -> Result<String, String> {
        let source = self
            .collections
            .iter()
            .find(|c| c.id == id)
            .ok_or("Koleksi tidak ditemukan")?;
        let name = copy_name(&source.name, |name| self.validate_name(name, None).is_err());
        let c = Collection::new(name.clone());
        let tree = self.tree(source);
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        store::create_collection(&tx, &c)?;
        let copied_ids = crate::workspace::copy_tree_pairs(&tx, &tree, &c.id)?;
        tx.commit().map_err(|e| e.to_string())?;
        for (src_id, dst_id) in copied_ids {
            crate::forms::copy_attachments(&self.dir, &src_id, &dst_id);
            crate::grpc::copy_cached_schema(&self.dir, &src_id, &dst_id);
        }
        self.collections.push(c.clone());
        self.collection = c;
        self.refresh()?;
        Ok(name)
    }
    #[cfg(test)]
    pub fn remember(&self, ids: &[String]) -> Result<(), String> {
        store::save_session(&self.db, ids)
    }
    pub fn save(&mut self, r: SavedRequest) -> Result<(), String> {
        self.save_draft(r, None, None)
    }
    pub fn save_draft(
        &mut self,
        mut r: SavedRequest,
        files: Option<&crate::forms::Files>,
        grpc_schema: Option<&crate::grpc::Schema>,
    ) -> Result<(), String> {
        crate::forms::strip_private(&mut r);
        if r.name.trim().is_empty() {
            r.name = r.url.split('?').next().unwrap_or("").to_string()
        }
        if let Some(existing) = self.requests.iter().find(|x| x.id == r.id)
            && existing.collection_id == r.collection_id
            && existing.group_id == r.group_id
        {
            r.sort_order = existing.sort_order;
        } else {
            let next = self
                .requests
                .iter()
                .filter(|x| x.collection_id == r.collection_id && x.group_id == r.group_id)
                .map(|x| x.sort_order)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            r.sort_order = next;
        }
        store::create_request(&self.db, &r)?;
        if let Some(files) = files {
            crate::forms::save_attachments(&self.dir, &r, files)?;
        }
        if let Some(schema) = grpc_schema {
            let _ = crate::grpc::save_cached_schema(&self.dir, &r.id, schema);
        } else if !crate::grpc::is_grpc(&r.url) {
            crate::grpc::delete_cached_schema(&self.dir, &r.id);
        }
        self.refresh()?;
        Ok(())
    }
    pub fn open_draft(&self, r: SavedRequest) -> Draft {
        let mut draft = Draft::from(r);
        draft.files = crate::forms::load_attachments(&self.dir, &draft.req);
        if crate::grpc::is_grpc(&draft.req.url)
            && let Some(schema) = crate::grpc::load_cached_schema(&self.dir, &draft.req.id)
        {
            draft.grpc.schema = Some(schema);
        }
        draft
    }
    pub fn request_position(&self, id: &str) -> Option<(usize, usize)> {
        let target = self.requests.iter().find(|r| r.id == id)?;
        let siblings: Vec<&SavedRequest> = self
            .requests
            .iter()
            .filter(|r| r.collection_id == target.collection_id && r.group_id == target.group_id)
            .collect();
        let pos = siblings.iter().position(|r| r.id == id)?;
        Some((pos, siblings.len()))
    }
    pub fn move_request_order(&mut self, id: &str, up: bool) -> Result<bool, String> {
        let target = self
            .requests
            .iter()
            .find(|r| r.id == id)
            .ok_or("Permintaan tidak ditemukan")?;
        let collection_id = target.collection_id.clone();
        let group_id = target.group_id.clone();
        let mut siblings: Vec<SavedRequest> = self
            .requests
            .iter()
            .filter(|r| r.collection_id == collection_id && r.group_id == group_id)
            .cloned()
            .collect();
        let Some(pos) = siblings.iter().position(|r| r.id == id) else {
            return Ok(false);
        };
        let swap_with = if up {
            if pos == 0 {
                return Ok(false);
            }
            pos - 1
        } else {
            if pos + 1 >= siblings.len() {
                return Ok(false);
            }
            pos + 1
        };
        siblings.swap(pos, swap_with);
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        for (idx, req) in siblings.iter_mut().enumerate() {
            req.sort_order = (idx + 1) as i64;
            store::create_request(&tx, req)?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        self.refresh()?;
        Ok(true)
    }
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        store::delete_request(&self.db, id)?;
        crate::forms::delete_attachments(&self.dir, id);
        crate::grpc::delete_cached_schema(&self.dir, id);
        self.requests.retain(|r| r.id != id);
        Ok(())
    }
    #[cfg(test)]
    pub fn import(&mut self, text: &str) -> Result<usize, String> {
        let (_, out) = crate::transfer::parse(text)?;
        self.apply_import(&out, true, true)
    }
    pub fn tree(&self, c: &Collection) -> rustman_core::domain::group::ImportedCollection {
        rustman_core::domain::group::ImportedCollection::from_parts(
            c.clone(),
            &self.groups,
            &self
                .requests
                .iter()
                .filter(|r| r.collection_id == c.id)
                .cloned()
                .collect::<Vec<_>>(),
        )
    }
    pub fn export(&self) -> String {
        let tree = self.tree(&self.collection);
        rustman_formats::import::postman::export(&tree, Default::default())
    }
}

pub struct Draft {
    pub edits: crate::edits::Edits,
    pub socket: crate::socket::Socket,
    pub grpc: crate::grpc::GrpcState,
    pub testing: bool,
    pub trusted: bool,
    pub console: bool,
    pub req: SavedRequest,
    pub files: crate::forms::Files,
    pub headers: String,
    pub params: String,
    pub vars: String,
    pub page: usize,
    pub show_headers: bool,
    pub raw: bool,
    pub phone_response: bool,
    pub viewer: crate::viewer::Viewer,
    pub result: Option<Reply>,
    pub sent: Option<(SavedRequest, Instant)>,
    pub pending: Option<Receiver<Result<Reply, String>>>,
}
fn pairs(input: &str, sep: char) -> Result<Vec<KeyValue>, String> {
    input
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            let (k, v) = s
                .split_once(sep)
                .ok_or_else(|| format!("Pisahkan nama dan nilai dengan {sep}"))?;
            if k.trim().is_empty() {
                return Err("Nama tidak boleh kosong".into());
            }
            Ok(KeyValue {
                key: k.trim().into(),
                value: v.trim().into(),
                ..KeyValue::new_empty()
            })
        })
        .collect()
}
impl Draft {
    pub fn from(mut req: SavedRequest) -> Self {
        crate::forms::normalize(&mut req);
        let lines = |rows: &[KeyValue], sep: &str| {
            rows.iter()
                .filter(|p| p.enabled)
                .map(|p| format!("{}{sep}{}", p.key, p.value))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let in_url = sync_params_from_url(&req.url, &[]);
        let mut params = req.params.clone();
        for p in in_url {
            if let Some(i) = params
                .iter()
                .position(|x| x.key == p.key && x.value == p.value)
            {
                params.remove(i);
            }
        }
        Self {
            edits: Default::default(),
            socket: Default::default(),
            grpc: Default::default(),
            testing: false,
            console: false,
            trusted: req.pre_request_script.trim().is_empty() && req.test_script.trim().is_empty(),
            files: Default::default(),
            headers: lines(&req.headers, ": "),
            params: lines(&params, "="),
            req,
            vars: String::new(),
            page: 0,
            show_headers: false,
            raw: false,
            phone_response: false,
            viewer: Default::default(),
            result: None,
            pending: None,
            sent: None,
        }
    }
    pub fn prepare(&self) -> Result<SavedRequest, String> {
        let mut r = self.req.clone();
        if r.url.trim().is_empty() {
            return Err("Isi URL permintaan.".into());
        }
        r.headers = pairs(&self.headers, ':')?;
        r.params = sync_params_from_url(&r.url, &[]);
        r.params.extend(pairs(&self.params, '=')?);
        if r.body_type == BodyType::None && !crate::grpc::is_grpc(&r.url) {
            r.body.clear()
        }
        if r.body_type != BodyType::GraphQL {
            r.graphql_variables.clear()
        }
        if r.body_type != BodyType::FormData {
            r.form_data_fields.clear()
        }
        Ok(r)
    }
    pub fn is_unsaved(&self, saved: Option<&SavedRequest>) -> bool {
        let Some(stored) = saved else {
            return true;
        };
        let Ok(mut current) = self.prepare() else {
            return true;
        };
        crate::forms::strip_private(&mut current);
        if current.name.trim().is_empty() {
            current.name = current.url.split('?').next().unwrap_or("").to_string();
        }
        let mut reference = stored.clone();
        crate::forms::normalize(&mut reference);
        crate::forms::strip_private(&mut reference);
        if reference.body_type == BodyType::None && !crate::grpc::is_grpc(&reference.url) {
            reference.body.clear();
        }
        if reference.body_type != BodyType::GraphQL {
            reference.graphql_variables.clear();
        }
        if reference.body_type != BodyType::FormData {
            reference.form_data_fields.clear();
        }

        fn kv_tuples(rows: &[KeyValue]) -> Vec<(&str, &str)> {
            rows.iter()
                .filter(|r| r.enabled)
                .map(|r| (r.key.as_str(), r.value.as_str()))
                .collect()
        }
        #[derive(PartialEq)]
        struct FormRow<'a> {
            enabled: bool,
            field_type: rustman_core::domain::request::FormFieldType,
            key: &'a str,
            value: &'a str,
            file_name: Option<&'a str>,
            mime_type: Option<&'a str>,
        }
        fn form_tuples(r: &SavedRequest) -> Vec<FormRow<'_>> {
            r.form_data_fields
                .iter()
                .map(|f| FormRow {
                    enabled: f.enabled,
                    field_type: f.field_type.clone(),
                    key: f.key.as_str(),
                    value: f.value.as_str(),
                    file_name: f.file_name.as_deref(),
                    mime_type: f.mime_type.as_deref(),
                })
                .collect()
        }

        current.name.trim() != reference.name.trim()
            || current.method != reference.method
            || current.url != reference.url
            || current.body_type != reference.body_type
            || current.body != reference.body
            || current.graphql_variables != reference.graphql_variables
            || current.auth_type != reference.auth_type
            || current.bearer_token != reference.bearer_token
            || current.basic_user != reference.basic_user
            || current.basic_pass != reference.basic_pass
            || current.api_key_name != reference.api_key_name
            || current.api_key_value != reference.api_key_value
            || current.api_key_location != reference.api_key_location
            || current.cookie_string != reference.cookie_string
            || current.jwt_subject != reference.jwt_subject
            || current.jwt_secret != reference.jwt_secret
            || current.pre_request_script != reference.pre_request_script
            || current.test_script != reference.test_script
            || kv_tuples(&current.headers) != kv_tuples(&reference.headers)
            || kv_tuples(&current.params) != kv_tuples(&reference.params)
            || form_tuples(&current) != form_tuples(&reference)
    }
    pub fn environment(&self) -> Result<AppEnvironment, String> {
        Ok(AppEnvironment {
            id: "tab".into(),
            name: "Tab".into(),
            is_active: true,
            variables: serde_json::from_str(if self.vars.trim().is_empty() {
                "{}"
            } else {
                &self.vars
            })
            .map_err(|_| "Variabel harus berupa objek JSON dengan nilai string.")?,
        })
    }
    #[cfg(test)]
    pub fn send(&mut self) -> Result<(), String> {
        self.send_with(None)
    }
    pub fn merged(&self, active: Option<&AppEnvironment>) -> Result<AppEnvironment, String> {
        let mut env = self.environment()?;
        if let Some(active) = active {
            let mut merged = active.variables.clone();
            merged.extend(env.variables);
            env.variables = merged;
        }
        Ok(env)
    }
    pub fn has_scripts(&self) -> bool {
        !self.req.pre_request_script.trim().is_empty() || !self.req.test_script.trim().is_empty()
    }
    #[cfg(test)]
    pub fn send_with(&mut self, active: Option<&AppEnvironment>) -> Result<(), String> {
        self.send_configured(active, &Settings::default())
    }
    pub fn send_configured(
        &mut self,
        active: Option<&AppEnvironment>,
        settings: &Settings,
    ) -> Result<(), String> {
        let network = settings.network;
        let scripts = settings.scripts();
        if self.has_scripts() && !self.trusted {
            self.page = 5;
            return Err("Periksa dan aktifkan skrip dahulu.".into());
        }
        let mut request = self.prepare()?;
        let env = self.merged(active)?;
        self.console = false;
        let sent = (crate::workspace::sanitized(&request), Instant::now());
        self.files.prepare_send(&mut request, &env)?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("reqkit-http".into())
            .spawn(move || {
                let _ = tx.send(exchange(request, env, network, scripts));
            })
            .map_err(|e| e.to_string())?;
        self.result = None;
        self.viewer = Default::default();
        self.raw = false;
        self.show_headers = false;
        self.sent = Some(sent);
        self.pending = Some(rx);
        Ok(())
    }
    pub fn send_grpc_unary(
        &mut self,
        active: Option<&AppEnvironment>,
        settings: &Settings,
    ) -> Result<(), String> {
        let mut request = self.prepare()?;
        request.body_type = BodyType::Json;
        let env = self.merged(active)?;
        let sent = (crate::workspace::sanitized(&request), Instant::now());
        let rx = self.grpc.start_unary(request, Some(env), settings)?;
        self.console = false;
        self.result = None;
        self.viewer = Default::default();
        self.raw = false;
        self.show_headers = false;
        self.sent = Some(sent);
        self.pending = Some(rx);
        Ok(())
    }
    pub fn curl(text: &str, collection: String) -> Result<Self, String> {
        let p = if rustman_formats::import::httpie::is_httpie_command(text) {
            rustman_formats::import::httpie::parse(text)
        } else {
            rustman_formats::curl::parse(text)
        };

        let mut r = SavedRequest::new_in(collection, String::new());
        r.url = p.url.ok_or("URL cURL tidak ditemukan.")?;
        r.method = p.method.as_deref().unwrap_or("GET").parse()?;
        for (k, v) in p.header.iter() {
            r.headers.push(KeyValue {
                key: k.into(),
                value: v.into(),
                ..KeyValue::new_empty()
            });
        }
        if let Some(body) = p.body {
            r.body = body;
            r.body_type = BodyType::Text
        }
        if !p.form.is_empty() {
            r.body_type = BodyType::FormData;
            for input in p.form {
                let mut field = crate::forms::new_field(input.is_file);
                field.key = input.key;
                if input.is_file {
                    field.file_name = input
                        .value
                        .rsplit(['/', char::from(92)])
                        .next()
                        .map(str::to_owned);
                    field.mime_type = input.content_type;
                } else {
                    field.value = input.value;
                }
                r.form_data_fields.push(field);
            }
        }
        if !p.cookies.is_empty() {
            r.auth_type = AuthType::Cookie;
            r.cookies = p
                .cookies
                .into_iter()
                .map(|(key, value)| KeyValue {
                    key,
                    value,
                    ..KeyValue::new_empty()
                })
                .collect()
        }
        Ok(Self::from(r))
    }
}

#[derive(Default)]
pub struct Reply {
    pub log: Vec<(bool, String)>,
    pub blocked: bool,
    pub changes: Vec<(String, String)>,
    pub status: i32,
    pub duration_ms: i64,
    pub pretty: Option<String>,
    pub summary: String,
    pub headers: String,
    pub text: String,
    pub ok: bool,
}
pub(crate) fn transport(network: Network) -> Result<rustman_http::ReqwestTransport, String> {
    Ok(rustman_http::ReqwestTransport::new(mobile_client(
        false, network,
    )?))
}
pub fn mobile_client(ws: bool, network: Network) -> Result<reqwest::Client, String> {
    // Mobile TLS uses bundled public roots; the desktop platform verifier needs a JVM on Android.
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut tls = rustls::ClientConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_protocol_versions(network.versions())
    .map_err(|e| e.to_string())?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let http1 = ws || network.http1;
    tls.alpn_protocols = if http1 {
        vec![b"http/1.1".to_vec()]
    } else {
        vec![b"h2".to_vec(), b"http/1.1".to_vec()]
    };
    let client = reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .user_agent(concat!("ReqKit/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none());
    (if http1 { client.http1_only() } else { client })
        .build()
        .map_err(|e| e.to_string())
}
fn exchange(
    req: SavedRequest,
    mut env: AppEnvironment,
    network: Network,
    scripts: rustman_core::domain::model::Scripts,
) -> Result<Reply, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let before = env.variables.clone();
        let run = Runner::new(
            transport(network)?,
            SendOptions {
                body_limit: crate::viewer::LIMIT,
                timeout: network.timeout(),
            },
        )
        .run(
            &rustman_script::Engine,
            &scripts,
            req.into(),
            Some(&mut env),
        )
        .await;
        let mut reply = Reply::default();
        for (stage, outcome) in [("Pra", run.pre_request), ("Tes", run.tests)] {
            for line in outcome.logs {
                use rustman_core::script::ScriptSource::*;
                let prefix = match line.source {
                    GlobalPreRequest => "Global · Pra",
                    GlobalTest => "Global · Tes",
                    _ => stage,
                };
                reply.log.push((true, format!("[{prefix}] {}", line.text)))
            }
            for test in outcome.tests {
                reply.log.push((
                    test.passed,
                    format!(
                        "{} · {}",
                        if test.passed { "LULUS" } else { "GAGAL" },
                        test.name
                    ),
                ))
            }
            if let Some(error) = outcome.error {
                reply.log.push((false, format!("[{stage}] {error}")))
            }
        }
        let Some(response) = run.response else {
            reply.blocked = true;
            reply.summary = "Skrip gagal · permintaan dibatalkan".into();
            return Ok(reply);
        };
        reply.changes = env
            .variables
            .into_iter()
            .filter(|(k, v)| before.get(k) != Some(v))
            .collect();
        let duration_ms = response.duration_ms as i64;
        if let Some(e) = response.error {
            return Ok(Reply {
                duration_ms,
                summary: "Gagal".into(),
                text: e,
                ..reply
            });
        }
        let mut summary = format!(
            "{} {}   ·   {} ms   ·   {} B",
            response.status, response.status_text, duration_ms, response.body_size
        );
        if !response.redirects.is_empty() {
            summary.push_str(&format!("   ·   {} redirect", response.redirects.len()));
        }
        let headers = response
            .headers
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join("\n");
        let text = if response.is_binary {
            let preview = response.binary_data.as_deref().unwrap_or_default();
            format!(
                "Respons biner · {} B\n{:02x?}",
                response.body_size,
                &preview[..preview.len().min(64)]
            )
        } else {
            response.body
        };
        let pretty = if !response.body_stored && text.trim_start().starts_with(['{', '[']) {
            crate::viewer::prettify(&text).ok().filter(|p| p != &text)
        } else {
            None
        };
        if response.body_stored {
            summary.push_str("   ·   Dipotong pada 10 MiB");
        }
        Ok(Reply {
            status: response.status as i32,
            duration_ms,
            pretty,
            summary,
            headers,
            text,
            ok: response.status < 400,
            ..reply
        })
    })
}
