use crate::display;
use std::ffi::{CStr, CString, c_char};

fn owned(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).unwrap().into_raw()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reqkit_start(path: *const c_char) -> *mut c_char {
    let dir = unsafe { CStr::from_ptr(path) }.to_string_lossy();
    display::start(&dir)
        .err()
        .map_or(std::ptr::null_mut(), owned)
}

#[unsafe(no_mangle)]
extern "C" fn reqkit_stop() {
    display::stop();
}

#[unsafe(no_mangle)]
extern "C" fn reqkit_draw(w: i32, h: i32, d: f32) -> i32 {
    display::draw(w, h, d)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reqkit_input(kind: i32, x: f32, y: f32, s: *const c_char) {
    let text = if s.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
    };
    display::input(kind, x, y, text);
}

#[unsafe(no_mangle)]
extern "C" fn reqkit_clipboard() -> *mut c_char {
    display::take_copy().map_or(std::ptr::null_mut(), owned)
}

#[unsafe(no_mangle)]
extern "C" fn reqkit_editor() -> *mut c_char {
    display::take_editor().map_or(std::ptr::null_mut(), owned)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reqkit_format_json(raw: *const c_char) -> *mut c_char {
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let input = unsafe { CStr::from_ptr(raw) }.to_string_lossy();
    let pretty = crate::viewer::prettify(&input).unwrap_or_else(|e| format!("!{e}"));
    owned(pretty)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reqkit_picked(
    name: *const c_char,
    mime: *const c_char,
    data: *const u8,
    len: usize,
) {
    let result = if name.is_null() {
        Ok(None)
    } else {
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned();
        if data.is_null() {
            Err(name)
        } else {
            let mime = if mime.is_null() {
                "application/octet-stream".to_owned()
            } else {
                unsafe { CStr::from_ptr(mime) }.to_string_lossy().into_owned()
            };
            let bytes = if len == 0 {
                Vec::new()
            } else {
                unsafe { std::slice::from_raw_parts(data, len) }.to_vec()
            };
            Ok(Some((name, mime, bytes)))
        }
    };
    display::picked(result);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reqkit_read_document(data: *const u8, len: usize, folder: bool) {
    let bytes = if data.is_null() || len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(data, len) }.to_vec()
    };
    display::imported(bytes, folder);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reqkit_take_export(
    out_name: *mut *mut c_char,
    out_data: *mut *mut u8,
    out_len: *mut usize,
) -> bool {
    if out_name.is_null() || out_data.is_null() || out_len.is_null() {
        return false;
    }
    let Some((name, data)) = display::output() else {
        return false;
    };
    unsafe {
        *out_name = owned(name);
        if data.is_empty() {
            *out_data = std::ptr::null_mut();
            *out_len = 0;
        } else {
            let boxed = data.into_boxed_slice();
            *out_len = boxed.len();
            *out_data = Box::into_raw(boxed) as *mut u8;
        }
    }
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reqkit_free(p: *mut c_char) {
    if !p.is_null() {
        drop(unsafe { CString::from_raw(p) });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reqkit_free_bytes(p: *mut u8, len: usize) {
    if !p.is_null() && len > 0 {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, len)) });
    }
}
