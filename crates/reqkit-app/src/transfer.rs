use crate::engine::{Library, transport};
use rustman_core::{
    domain::{collection::Collection, environment::AppEnvironment, request::KeyValue},
    run::SendOptions,
};
use rustman_formats::import::{self, BrunoFile, FormatRegistry, ImportOutcome};
use rustman_store as store;
use std::{
    collections::HashSet,
    sync::mpsc::{self, Receiver},
};

use crate::source;

pub type Preview = (&'static str, ImportOutcome);
pub const LIMIT: usize = 10 * 1024 * 1024;
pub fn parse(text: &str) -> Result<Preview, String> {
    if text.len() > LIMIT {
        return Err("Document exceeds 10 MiB.".into());
    }
    let result = FormatRegistry::standard().import_with_format(text)?;
    if result.1.collections.is_empty() {
        return Err("Document does not contain a collection.".into());
    }
    Ok(result)
}
pub fn project(bytes: &[u8]) -> Result<Preview, String> {
    let files: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let files: Vec<_> = files
        .into_iter()
        .map(|(relative_path, content)| BrunoFile {
            relative_path,
            content,
        })
        .collect();
    Ok(("Bruno", import::import_bruno_files(&files)?))
}
#[cfg(test)]
pub fn fetch(url: String, header: String, env: Option<AppEnvironment>) -> Result<Preview, String> {
    fetch_with(url, header, env, Default::default())
}
pub fn fetch_with(
    url: String,
    header: String,
    env: Option<AppEnvironment>,
    network: crate::settings::Network,
) -> Result<Preview, String> {
    let expanded = rustman_core::template::substitute(&url, env.as_ref());
    let parsed =
        reqwest::Url::parse(expanded.trim()).map_err(|_| "Check URL and active environment.")?;
    if !matches!(parsed.scheme(), "https" | "http")
        || rustman_core::template::has_placeholder(&expanded)
    {
        return Err("Gunakan URL HTTP atau HTTPS dengan variabel yang sudah diisi.".into());
    }
    let mut what = source::Fetch {
        url,
        ..Default::default()
    };
    if !header.trim().is_empty() {
        let (name, value) = header
            .split_once(':')
            .ok_or("Use Header-Name: value format")?;
        if name.trim().is_empty()
            || value.trim().is_empty()
            || header.contains(['\r', '\n'])
            || rustman_core::template::has_placeholder(&rustman_core::template::substitute(
                value,
                env.as_ref(),
            ))
        {
            return Err("Check header and environment variables.".into());
        }
        what.headers.push(KeyValue {
            key: name.trim().into(),
            value: value.trim().into(),
            enabled: true,
            ..KeyValue::new_empty()
        });
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let options = SendOptions {
            body_limit: LIMIT,
            timeout: network.timeout(),
        };
        match source::fetch(&transport(network)?, what, env.as_ref(), &options).await? {
            source::Fetched::Unchanged => Err("Server did not return a new document.".into()),
            source::Fetched::Read(out) => Ok(("URL", out)),
        }
    })
}

fn unique(names: &mut HashSet<String>, name: &str, default: &str) -> String {
    let base = if name.trim().is_empty() {
        default
    } else {
        name.trim()
    };
    let mut candidate = base.to_string();
    let mut n = 2;
    while !names.insert(candidate.to_lowercase()) {
        candidate = format!("{base} ({n})");
        n += 1;
    }
    candidate
}
impl Library {
    pub fn apply_import(
        &mut self,
        out: &ImportOutcome,
        merge: bool,
        envs: bool,
    ) -> Result<usize, String> {
        if out.collections.is_empty() {
            return Err("Collection not found.".into());
        }
        let mut names = self
            .collections
            .iter()
            .map(|c| c.name.to_lowercase())
            .collect();
        let mut env_names = self.envs.iter().map(|e| e.name.to_lowercase()).collect();
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        let mut first = None;
        let mut count = 0;
        for tree in &out.collections {
            let id = if merge {
                self.collection.id.clone()
            } else {
                let c = Collection::new(unique(&mut names, &tree.collection.name, "Imported collection"));
                store::create_collection(&tx, &c)?;
                first.get_or_insert(c.clone());
                c.id
            };
            count += crate::workspace::copy_tree(&tx, tree, &id)?;
        }
        if envs {
            for e in &out.environments {
                let mut copy = e.clone();
                copy.id = uuid::Uuid::new_v4().to_string();
                copy.is_active = false;
                copy.name = unique(&mut env_names, &e.name, "Environment");
                store::save_environment(&tx, &copy)?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        if let Some(c) = first {
            self.collection = c;
        }
        self.collections = store::get_collections(&self.db)?;
        self.envs = store::get_environments(&self.db)?;
        self.refresh()?;
        Ok(count)
    }
    pub fn native_file(&self, all: bool) -> String {
        if all {
            let trees = self
                .collections
                .iter()
                .map(|c| self.tree(c))
                .collect::<Vec<_>>();
            import::native_export_all(&trees, Default::default())
        } else {
            import::native_export(&self.tree(&self.collection), Default::default())
        }
    }
}

#[derive(Default)]
pub struct Transfer {
    pub page: usize,
    pub url: String,
    pub header: String,
    pub error: String,
    pub preview: Option<Preview>,
    pub merge: bool,
    pub envs: bool,
    pub format: usize,
    pub pending: Option<Receiver<Result<Preview, String>>>,
    pub action: i32,
    pub busy: bool,
    pub output: Option<(String, Vec<u8>)>,
}
impl Transfer {
    pub fn start(&mut self, f: impl FnOnce() -> Result<Preview, String> + Send + 'static) {
        self.error.clear();
        self.preview = None;
        self.merge = false;
        self.envs = false;
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("collection-import".into())
            .stack_size(4 * 1024 * 1024)
            .spawn(move || {
                let _ = tx.send(f());
            }) {
            Ok(_) => self.pending = Some(rx),
            Err(e) => self.error = e.to_string(),
        }
    }
    pub fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(Ok(result)) => self.preview = Some(result),
            Ok(Err(e)) => self.error = e,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.error = "Import interrupted.".into(),
        }
        self.pending = None;
    }
    pub fn launch(&mut self, action: i32) {
        self.busy = true;
        self.action = action;
        self.error.clear();
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub fn receive(&mut self, folder: bool, bytes: Vec<u8>) {
        self.busy = false;
        self.start(move || {
            if folder {
                project(&bytes)
            } else {
                parse(std::str::from_utf8(&bytes).map_err(|_| "Select a UTF-8 text file.")?)
            }
        });
    }
}
