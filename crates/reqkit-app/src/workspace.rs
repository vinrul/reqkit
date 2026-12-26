use crate::engine::{Draft, Library};
use rustman_core::{
    domain::{
        collection::{Collection, SavedRequest},
        environment::AppEnvironment,
        group::{Group, ImportedCollection},
        history::{HistoryEntry, HistorySummary},
    },
    secrets::{is_credential_name, is_secret_value, redact_url},
};
use rustman_store as store;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub fn copy_tree(
    db: &store::Connection,
    tree: &ImportedCollection,
    target: &str,
) -> Result<usize, String> {
    copy_tree_pairs(db, tree, target).map(|pairs| pairs.len())
}

pub fn copy_tree_pairs(
    db: &store::Connection,
    tree: &ImportedCollection,
    target: &str,
) -> Result<Vec<(String, String)>, String> {
    let mut ids = HashMap::new();
    for g in tree.all_groups() {
        let parent = if g.parent_is_collection {
            target.to_owned()
        } else {
            ids.get(&g.parent_id)
                .cloned()
                .ok_or("Folder induk tidak ditemukan")?
        };
        let copy = Group::new(parent, g.parent_is_collection, g.name.clone(), g.sort_order);
        store::create_group(db, &copy)?;
        ids.insert(g.id.clone(), copy.id);
    }
    let rows = tree.all_requests();
    let mut copied = Vec::with_capacity(rows.len());
    for r in &rows {
        let mut copy = r.duplicate_in(target.into(), r.name.clone());
        copy.group_id = r.group_id.as_ref().and_then(|id| ids.get(id).cloned());
        crate::forms::strip_private(&mut copy);
        store::create_request(db, &copy)?;
        copied.push((r.id.clone(), copy.id));
    }
    Ok(copied)
}

pub fn sanitized(req: &SavedRequest) -> SavedRequest {
    let mut r = req.clone();
    crate::forms::strip_private(&mut r);
    r.url = redact_url(&r.url);
    for p in &mut r.params {
        if is_credential_name(&p.key) && is_secret_value(&p.value) {
            p.value.clear();
        }
    }
    r
}
fn clean_lines(text: &str, sep: char) -> String {
    text.split('\n')
        .map(|line| {
            if let Some((k, v)) = line.split_once(sep)
                && is_credential_name(k)
                && is_secret_value(v.trim())
            {
                return format!("{k}{sep}");
            }
            line.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Serialize, Deserialize)]
struct Tab {
    req: SavedRequest,
    headers: String,
    params: String,
    vars: String,
    page: usize,
}
#[derive(Serialize, Deserialize)]
pub struct Session {
    tabs: Vec<Tab>,
    active: usize,
    collection: String,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Current(Session),
    Legacy(Vec<String>),
}
impl Session {
    pub fn capture(tabs: &[Draft], active: usize, collection: String) -> Self {
        let tabs = tabs
            .iter()
            .map(|d| {
                let vars = if d.vars.trim().is_empty() {
                    String::new()
                } else {
                    d.environment()
                        .ok()
                        .map(|env| {
                            let safe: std::collections::BTreeMap<_, _> = env
                                .variables
                                .into_iter()
                                .filter(|(k, v)| !is_credential_name(k) || !is_secret_value(v))
                                .collect();
                            serde_json::to_string_pretty(&safe).unwrap_or_default()
                        })
                        .unwrap_or_default()
                };
                Tab {
                    req: sanitized(&d.req),
                    headers: clean_lines(&d.headers, ':'),
                    params: clean_lines(&d.params, '='),
                    vars,
                    page: d.page,
                }
            })
            .collect();
        Self {
            tabs,
            active,
            collection,
        }
    }
}
impl Library {
    pub fn resume(&mut self) -> Result<(Vec<Draft>, usize), String> {
        let data = match store::load_session::<Stored>(&self.db) {
            Ok(s) => s,
            Err(_) => {
                store::back_up_session(&self.db)?;
                None
            }
        };
        match data {
            Some(Stored::Current(s)) => {
                if let Some(c) = self.collections.iter().find(|c| c.id == s.collection) {
                    self.collection = c.clone();
                }
                let tabs: Vec<_> = s
                    .tabs
                    .into_iter()
                    .filter(|t| self.collections.iter().any(|c| c.id == t.req.collection_id))
                    .take(8)
                    .map(|t| {
                        let mut d = self.open_draft(t.req);
                        d.headers = t.headers;
                        d.params = t.params;
                        d.vars = t.vars;
                        d.page = t.page.min(5);
                        d
                    })
                    .collect();
                let active = s.active.min(tabs.len().saturating_sub(1));
                Ok((tabs, active))
            }
            Some(Stored::Legacy(ids)) => Ok((
                ids.iter()
                    .take(8)
                    .filter_map(|id| {
                        self.requests
                            .iter()
                            .find(|r| &r.id == id)
                            .cloned()
                            .map(|r| self.open_draft(r))
                    })
                    .collect(),
                0,
            )),
            None => Ok((vec![], 0)),
        }
    }
    pub fn autosave(
        &self,
        tabs: &[Draft],
        active: usize,
        last: &mut Vec<u8>,
    ) -> Result<(), String> {
        let session = Session::capture(tabs, active, self.collection.id.clone());
        let data = serde_json::to_vec(&session).map_err(|e| e.to_string())?;
        if data != *last {
            store::save_session(&self.db, &session)?;
            *last = data;
        }
        Ok(())
    }
    pub fn folders(&self, cid: &str) -> Vec<(String, String)> {
        let mut out = vec![];
        let mut stack = vec![(cid, String::new())];
        while let Some((parent, path)) = stack.pop() {
            for g in self.groups.iter().filter(|g| g.parent_id == parent) {
                if out.iter().any(|(id, _)| id == &g.id) {
                    continue;
                }
                let label = if path.is_empty() {
                    g.name.clone()
                } else {
                    format!("{path} / {}", g.name)
                };
                out.push((g.id.clone(), label.clone()));
                stack.push((&g.id, label));
            }
        }
        out
    }
    pub fn folder(&mut self, parent: &str, name: &str, rename: Option<&str>) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Masukkan nama folder.".into());
        }
        if self.groups.iter().any(|g| {
            g.parent_id == parent
                && Some(g.id.as_str()) != rename
                && g.name.to_lowercase() == name.to_lowercase()
        }) {
            return Err("Folder sudah ada.".into());
        }
        let root = self.collections.iter().any(|c| c.id == parent);
        if !root && !self.groups.iter().any(|g| g.id == parent) {
            return Err("Induk tidak ditemukan.".into());
        }
        if let Some(id) = rename {
            store::update_group(&self.db, id, name)?;
        } else {
            store::create_group(&self.db, &Group::new(parent.into(), root, name.into(), 0))?;
        }
        self.groups = store::get_groups(&self.db)?;
        Ok(())
    }
    pub fn delete_collection(&mut self, id: &str) -> Result<(), String> {
        if !self.collections.iter().any(|c| c.id == id) {
            return Err("Koleksi tidak ditemukan".into());
        }
        let doomed_ids: Vec<String> = self
            .requests
            .iter()
            .filter(|r| r.collection_id == id)
            .map(|r| r.id.clone())
            .collect();
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        if self.collections.len() == 1 {
            store::create_collection(&tx, &Collection::new("Koleksi lokal".into()))?;
        }
        store::delete_collection(&tx, id)?;
        tx.commit().map_err(|e| e.to_string())?;
        for req_id in doomed_ids {
            crate::forms::delete_attachments(&self.dir, &req_id);
            crate::grpc::delete_cached_schema(&self.dir, &req_id);
        }
        self.collections = store::get_collections(&self.db)?;
        if self.collection.id == id {
            self.collection = self.collections.first().ok_or("Koleksi kosong")?.clone();
        }
        self.refresh()
    }
    pub fn active_env(&self) -> Option<&AppEnvironment> {
        self.envs.iter().find(|e| e.is_active)
    }
    pub fn save_env(&mut self, id: Option<&str>, name: &str, json: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty()
            || self
                .envs
                .iter()
                .any(|e| Some(e.id.as_str()) != id && e.name.to_lowercase() == name.to_lowercase())
        {
            return Err("Isi nama environment yang belum digunakan.".into());
        }
        let variables = serde_json::from_str(json)
            .map_err(|e| format!("Gunakan objek JSON dengan nilai teks. {e}"))?;
        let env = AppEnvironment {
            id: id
                .map(String::from)
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            name: name.into(),
            is_active: true,
            variables,
        };
        store::save_environment(&self.db, &env)?;
        self.envs = store::get_environments(&self.db)?;
        Ok(())
    }
    pub fn activate(&mut self, id: Option<&str>) -> Result<(), String> {
        store::set_active_environment(&self.db, id)?;
        self.envs = store::get_environments(&self.db)?;
        Ok(())
    }
    pub fn delete_env(&mut self, id: &str) -> Result<(), String> {
        store::delete_environment(&self.db, id)?;
        self.envs = store::get_environments(&self.db)?;
        Ok(())
    }
    pub fn record(&self, r: SavedRequest, status: i32, ms: i64) -> Result<(), String> {
        store::add_history(&self.db, HistoryEntry::new(sanitized(&r), status, ms))
    }
    pub fn history(&self) -> Result<Vec<HistorySummary>, String> {
        store::history_summaries(&self.db, 100)
    }
    pub fn replay(&self, id: &str) -> Result<Draft, String> {
        let h = store::history_entry(&self.db, id)?.ok_or("Riwayat tidak ditemukan")?;
        let mut r = h
            .request
            .duplicate_in(self.collection.id.clone(), h.request.name.clone());
        r.group_id = None;
        Ok(Draft::from(r))
    }
}
