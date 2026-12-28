use base64::{Engine as _, engine::general_purpose::STANDARD};
use rustman_core::{
    domain::{
        collection::SavedRequest,
        environment::AppEnvironment,
        model::Auth,
        request::{BodyType, FormField, FormFieldType},
    },
    secrets::{is_credential_name, is_secret_value, strip_secrets},
    template::has_placeholder,
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
const MAX_WORKSPACE_ATTACHMENTS: u64 = 100 * 1024 * 1024;

pub(crate) fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn attachments_root(base_dir: &Path) -> PathBuf {
    base_dir.join("attachments")
}

fn request_attachments_dir(base_dir: &Path, req_id: &str) -> Option<PathBuf> {
    is_safe_id(req_id).then(|| attachments_root(base_dir).join(req_id))
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let p = entry.path();
            if p.is_dir() {
                dir_size(&p)
            } else {
                entry.metadata().map_or(0, |m| m.len())
            }
        })
        .sum()
}

pub fn has_file_fields(req: &SavedRequest) -> bool {
    req.body_type == BodyType::FormData
        && req
            .form_data_fields
            .iter()
            .any(|f| f.enabled && f.field_type == FormFieldType::File)
}

pub fn has_all_attachments(base_dir: &Path, req: &SavedRequest) -> bool {
    if !has_file_fields(req) {
        return true;
    }
    let Some(dir) = request_attachments_dir(base_dir, &req.id) else {
        return false;
    };
    req.form_data_fields
        .iter()
        .filter(|f| f.enabled && f.field_type == FormFieldType::File)
        .all(|f| {
            is_safe_id(&f.id)
                && fs::metadata(dir.join(&f.id))
                    .is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE_BYTES as u64)
        })
}

pub fn save_attachments(base_dir: &Path, req: &SavedRequest, files: &Files) -> Result<(), String> {
    let Some(req_dir) = request_attachments_dir(base_dir, &req.id) else {
        return Ok(());
    };
    let active_ids: HashSet<&str> = if req.body_type == BodyType::FormData {
        req.form_data_fields
            .iter()
            .filter(|f| f.field_type == FormFieldType::File && is_safe_id(&f.id))
            .map(|f| f.id.as_str())
            .collect()
    } else {
        HashSet::new()
    };

    if active_ids.is_empty() {
        let _ = fs::remove_dir_all(&req_dir);
        return Ok(());
    }

    if let Ok(entries) = fs::read_dir(&req_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if !name.to_str().is_some_and(|s| active_ids.contains(s)) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    let mut to_write: Vec<(&str, &[u8])> = Vec::new();
    for id in &active_ids {
        if let Some(bytes) = files.data.get(*id) {
            if bytes.len() > MAX_FILE_BYTES {
                return Err("Ukuran lampiran melebihi 10 MiB.".into());
            }
            to_write.push((*id, bytes.as_slice()));
        }
    }
    if to_write.is_empty() {
        return Ok(());
    }

    let root = attachments_root(base_dir);
    let existing_req = dir_size(&req_dir);
    let existing_total = dir_size(&root).saturating_sub(existing_req);
    let new_req: u64 = to_write.iter().map(|(_, b)| b.len() as u64).sum();
    if existing_total.saturating_add(new_req) > MAX_WORKSPACE_ATTACHMENTS {
        return Err("Total local attachments exceed the 100 MiB limit.".into());
    }

    fs::create_dir_all(&req_dir).map_err(|e| format!("Failed to create attachments folder: {e}"))?;
    for (id, bytes) in to_write {
        let dest = req_dir.join(id);
        let tmp = req_dir.join(format!(".{id}.tmp"));
        fs::write(&tmp, bytes).map_err(|e| format!("Failed to save attachment: {e}"))?;
        if dest.exists() {
            let _ = fs::remove_file(&dest);
        }
        fs::rename(&tmp, &dest).map_err(|e| format!("Failed to save attachment: {e}"))?;
    }
    Ok(())
}

pub fn load_attachments(base_dir: &Path, req: &SavedRequest) -> Files {
    let mut files = Files::default();
    if req.body_type != BodyType::FormData {
        return files;
    }
    let Some(req_dir) = request_attachments_dir(base_dir, &req.id) else {
        return files;
    };
    for f in &req.form_data_fields {
        if f.field_type != FormFieldType::File || !is_safe_id(&f.id) {
            continue;
        }
        let path = req_dir.join(&f.id);
        if let Ok(meta) = fs::metadata(&path)
            && meta.is_file()
            && meta.len() <= MAX_FILE_BYTES as u64
            && let Ok(bytes) = fs::read(&path)
        {
            files.data.insert(f.id.clone(), bytes);
        }
    }
    files
}

pub fn delete_attachments(base_dir: &Path, req_id: &str) {
    if let Some(dir) = request_attachments_dir(base_dir, req_id) {
        let _ = fs::remove_dir_all(dir);
    }
}

pub fn copy_attachments(base_dir: &Path, from_req_id: &str, to_req_id: &str) {
    let (Some(src), Some(dst)) = (
        request_attachments_dir(base_dir, from_req_id),
        request_attachments_dir(base_dir, to_req_id),
    ) else {
        return;
    };
    let Ok(entries) = fs::read_dir(&src) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && let Some(name) = entry.file_name().to_str()
            && is_safe_id(name)
            && fs::create_dir_all(&dst).is_ok()
        {
            let _ = fs::copy(&path, dst.join(name));
        }
    }
}

pub fn new_field(file: bool) -> FormField {
    FormField {
        id: uuid::Uuid::new_v4().to_string(),
        key: if file { "file".into() } else { String::new() },
        value: String::new(),
        field_type: if file {
            FormFieldType::File
        } else {
            FormFieldType::Text
        },
        enabled: true,
        file_name: None,
        file_data: None,
        mime_type: None,
    }
}

pub fn normalize(r: &mut SavedRequest) {
    if r.cookie_string.is_empty() {
        r.cookie_string = r
            .cookies
            .iter()
            .filter(|p| p.enabled && !p.key.is_empty() && !p.value.is_empty())
            .map(|p| format!("{}={}", p.key, p.value))
            .collect::<Vec<_>>()
            .join("; ");
    }
    r.cookies.clear();
    let mut ids = HashSet::new();
    for f in &mut r.form_data_fields {
        if f.id.is_empty() || !ids.insert(f.id.clone()) {
            f.id = uuid::Uuid::new_v4().to_string();
        }
        f.file_data = None;
    }
}

// Keep references to variables, never the selected file bytes or literal cookies.
pub fn strip_private(r: &mut SavedRequest) {
    let references = r.cookie_string.split(';').all(|part| {
        part.split_once('=')
            .is_some_and(|(_, v)| !is_secret_value(v.trim()))
    });
    let template = references.then(|| r.cookie_string.clone());
    strip_secrets(r);
    if let Some(value) = template {
        r.cookie_string = value;
    }
    for f in &mut r.form_data_fields {
        f.file_data = None;
        if f.field_type == FormFieldType::File
            || (is_credential_name(&f.key) && is_secret_value(&f.value))
        {
            f.value.clear();
        }
    }
}

#[derive(Default)]
pub struct Files {
    pub data: HashMap<String, Vec<u8>>,
    pub pick: Option<String>,
}
impl Files {
    pub fn size(&self) -> usize {
        self.data.values().map(Vec::len).sum()
    }
    pub fn attach(
        &mut self,
        r: &mut SavedRequest,
        id: &str,
        name: String,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        let f = r
            .form_data_fields
            .iter_mut()
            .find(|f| f.id == id && f.field_type == FormFieldType::File)
            .ok_or("File field was closed.")?;
        if self.size() - self.data.get(id).map_or(0, Vec::len) + bytes.len() > 10 * 1024 * 1024 {
            return Err("Total files per tab cannot exceed 10 MiB.".into());
        }
        let name = name
            .rsplit(['/', char::from(92)])
            .next()
            .unwrap_or("file")
            .replace(['\r', '\n', '"', '\0'], "_");
        f.file_name = Some(if name.is_empty() { "file".into() } else { name });
        f.mime_type = Some(if mime.is_empty() || mime.contains(['\r', '\n']) {
            "application/octet-stream".into()
        } else {
            mime
        });
        self.data.insert(id.to_string(), bytes);
        Ok(())
    }
    pub fn prepare_send(&self, r: &mut SavedRequest, env: &AppEnvironment) -> Result<(), String> {
        let duplicate = |name: &str| {
            r.headers
                .iter()
                .any(|h| h.enabled && h.key.eq_ignore_ascii_case(name))
        };
        match r.resolve(Some(env)).auth {
            Auth::Jwt { secret, subject } => {
                if secret.is_empty() || has_placeholder(&secret) || has_placeholder(&subject) {
                    return Err("Enter the JWT secret and check the variables used.".into());
                }
                if duplicate("Authorization") {
                    return Err("Remove the manual Authorization header when using JWT.".into());
                }
            }
            Auth::Cookie { cookies } => {
                if cookies.trim().is_empty()
                    || has_placeholder(&cookies)
                    || cookies
                        .split(';')
                        .filter(|s| !s.trim().is_empty())
                        .any(|p| !p.split_once('=').is_some_and(|(k, _)| !k.trim().is_empty()))
                {
                    return Err("Check Cookie format. Use name=value; name2=value2.".into());
                }
                if duplicate("Cookie") {
                    return Err("Remove the manual Cookie header when using Cookie Auth.".into());
                }
            }
            _ => {}
        }
        if r.body_type != BodyType::FormData {
            return Ok(());
        }
        r.form_data_fields.retain(|f| {
            f.enabled
                && !(f.field_type == FormFieldType::Text
                    && f.key.trim().is_empty()
                    && f.value.is_empty())
        });
        if r.form_data_fields.is_empty() {
            return Err("Add at least one active form field.".into());
        }
        // Let reqwest specify the matching type and multipart boundary.
        r.headers
            .retain(|h| !h.key.eq_ignore_ascii_case("content-type"));
        for f in &mut r.form_data_fields {
            if f.key.trim().is_empty() {
                return Err("Enter a name for every active form field.".into());
            }
            if f.field_type == FormFieldType::File {
                let bytes = self
                    .data
                    .get(&f.id)
                    .ok_or_else(|| format!("Reselect file for field {}.", f.key))?;
                f.file_data = Some(STANDARD.encode(bytes));
            }
        }
        Ok(())
    }
}
