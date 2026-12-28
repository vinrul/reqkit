use crate::display;
use jni::{
    JNIEnv,
    objects::{JByteArray, JClass, JObject, JString},
    sys::{jboolean, jstring},
};

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_init(
    mut env: JNIEnv,
    _: JClass,
    path: JString,
) -> jstring {
    let dir = String::from(env.get_string(&path).unwrap());
    match display::start(&dir) {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => env.new_string(e).unwrap().into_raw(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_draw(
    _: JNIEnv,
    _: JClass,
    w: i32,
    h: i32,
    d: f32,
) -> i32 {
    display::draw(w, h, d)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_input(
    mut env: JNIEnv,
    _: JClass,
    k: i32,
    x: f32,
    y: f32,
    s: JString,
) {
    let text = if s.is_null() {
        String::new()
    } else {
        String::from(env.get_string(&s).unwrap())
    };
    display::input(k, x, y, text);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_clipboard(
    env: JNIEnv,
    _: JClass,
) -> jstring {
    display::take_copy()
        .and_then(|s| env.new_string(s).ok())
        .map_or(std::ptr::null_mut(), JString::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_destroy(_: JNIEnv, _: JClass) {
    display::stop();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_editor(
    env: JNIEnv,
    _: JClass,
) -> jstring {
    display::take_editor()
        .and_then(|s| env.new_string(s).ok())
        .map_or(std::ptr::null_mut(), JString::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_picked(
    mut env: JNIEnv,
    _: JClass,
    name: JString,
    mime: JString,
    data: JByteArray,
) {
    let result = (|| {
        if name.is_null() {
            return Ok(None);
        }
        let name = String::from(
            env.get_string(&name)
                .map_err(|_| "Unable to read file name")?,
        );
        if data.is_null() {
            return Err(name);
        }
        let mime = String::from(
            env.get_string(&mime)
                .map_err(|_| "Unable to read file type")?,
        );
        let bytes = env
            .convert_byte_array(data)
            .map_err(|_| "Unable to read file data")?;
        Ok(Some((name, mime, bytes)))
    })();
    display::picked(result);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_formatJson(
    mut env: JNIEnv,
    _: JClass,
    raw: JString,
) -> jstring {
    let Ok(input) = env.get_string(&raw) else {
        return std::ptr::null_mut();
    };
    let pretty = crate::viewer::prettify(&String::from(input)).unwrap_or_else(|e| format!("!{e}"));
    env.new_string(pretty)
        .map_or(std::ptr::null_mut(), JString::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_writeDocument(
    mut env: JNIEnv,
    activity: JObject,
) {
    let Some((name, data)) = display::output() else {
        display::input(22, 0., 0., "No export data available.".into());
        return;
    };
    let send = || -> jni::errors::Result<()> {
        let name = env.new_string(name)?;
        let bytes = env.byte_array_from_slice(&data)?;
        env.call_method(
            activity,
            "chooseDestination",
            "(Ljava/lang/String;[B)V",
            &[(&name).into(), (&bytes).into()],
        )?;
        Ok(())
    };
    if send().is_err() {
        display::input(22, 0., 0., "Unable to open export destination.".into());
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_vinrul_reqkit_MainActivity_readDocument(
    env: JNIEnv,
    _: JClass,
    bytes: JByteArray,
    folder: jboolean,
) {
    match env.convert_byte_array(bytes) {
        Ok(data) => display::imported(data, folder != 0),
        Err(_) => display::input(22, 0., 0., "Unable to read document.".into()),
    }
}
