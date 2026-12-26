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
unsafe extern "C" fn reqkit_free(p: *mut c_char) {
    if !p.is_null() {
        drop(unsafe { CString::from_raw(p) });
    }
}
