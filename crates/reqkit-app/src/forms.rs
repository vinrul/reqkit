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
use std::collections::{HashMap, HashSet};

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
            .ok_or("Kolom file sudah ditutup.")?;
        if self.size() - self.data.get(id).map_or(0, Vec::len) + bytes.len() > 10 * 1024 * 1024 {
            return Err("Total file per tab maksimal 10 MiB.".into());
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
                    return Err("Isi secret JWT dan periksa variabel yang digunakan.".into());
                }
                if duplicate("Authorization") {
                    return Err("Hapus header Authorization manual saat menggunakan JWT.".into());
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
                    return Err("Periksa Cookie. Gunakan nama=nilai; nama2=nilai2.".into());
                }
                if duplicate("Cookie") {
                    return Err("Hapus header Cookie manual saat menggunakan Auth Cookie.".into());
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
            return Err("Tambahkan minimal satu kolom form aktif.".into());
        }
        // Let reqwest specify the matching type and multipart boundary.
        r.headers
            .retain(|h| !h.key.eq_ignore_ascii_case("content-type"));
        for f in &mut r.form_data_fields {
            if f.key.trim().is_empty() {
                return Err("Isi nama setiap kolom form aktif.".into());
            }
            if f.field_type == FormFieldType::File {
                let bytes = self
                    .data
                    .get(&f.id)
                    .ok_or_else(|| format!("Pilih ulang file untuk kolom {}.", f.key))?;
                f.file_data = Some(STANDARD.encode(bytes));
            }
        }
        Ok(())
    }
}
