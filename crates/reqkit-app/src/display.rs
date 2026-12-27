use crate::ui::App;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use egui_glow::{Painter, ShaderVersion, glow};
use libloading::Library;
use std::{cell::RefCell, path::Path, sync::Arc, time::Instant};

// Every call is made on the platform's single graphics thread with GLES current.
thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    static EDIT: RefCell<Editor> = RefCell::default();
}

#[derive(Default)]
struct Editor {
    field: Option<egui::Id>,
    launch: Option<String>,
    reply: Option<String>,
}

pub fn has_reply() -> bool {
    EDIT.with_borrow(|e| e.reply.is_some())
}

pub fn take_editor() -> Option<String> {
    EDIT.with_borrow_mut(|e| e.launch.take())
}

pub fn field(r: &egui::Response, text: &mut String, hint: &str, multiline: bool, password: bool) {
    EDIT.with_borrow_mut(|e| {
        if e.field == Some(r.id)
            && let Some(value) = e.reply.take()
        {
            *text = value;
            r.ctx
                .data_mut(|data| data.insert_temp(egui::Id::new("native_edit"), true));
            e.field = None;
            r.ctx.request_repaint();
        }
        if r.has_focus() {
            r.surrender_focus();
        }
        if r.clicked() {
            e.field = Some(r.id);
            e.launch = Some(
                serde_json::json!({
                    "colors": crate::ui::theme::editor_colors(),
                    "value": text,
                    "hint": hint,
                    "multiline": multiline,
                    "password": password,
                })
                .to_string(),
            );
        }
    });
}
struct View {
    ctx: egui::Context,
    app: App,
    painter: Painter,
    _lib: Library,
    events: Vec<Event>,
    clock: Instant,
    clipboard: Option<String>,
}
pub fn start(dir: &str) -> Result<(), String> {
    let path = if cfg!(target_os = "android") {
        "libGLESv3.so"
    } else {
        "/System/Library/Frameworks/OpenGLES.framework/OpenGLES"
    };
    let lib = unsafe { Library::new(path) }.map_err(|e| e.to_string())?;
    let gl = unsafe {
        glow::Context::from_loader_function(|name| {
            lib.get::<*const std::ffi::c_void>(name.as_bytes())
                .map(|s| *s)
                .unwrap_or(std::ptr::null())
        })
    };
    let painter = Painter::new(Arc::new(gl), "", Some(ShaderVersion::Es300), false)
        .map_err(|e| e.to_string())?;
    let ctx = egui::Context::default();
    crate::ui::configure(&ctx);
    let app = VIEW
        .with_borrow_mut(|v| v.take().map(|v| v.app))
        .map(Ok)
        .unwrap_or_else(|| App::new(Path::new(dir)))?;
    VIEW.set(Some(View {
        ctx,
        app,
        painter,
        _lib: lib,
        events: vec![],
        clock: Instant::now(),
        clipboard: None,
    }));
    Ok(())
}
pub fn stop() {
    VIEW.with_borrow_mut(|v| {
        if let Some(mut view) = v.take() {
            view.painter.destroy()
        }
    });
}
pub fn input(kind: i32, x: f32, y: f32, text: String) {
    if kind == 20 {
        EDIT.with_borrow_mut(|e| e.reply = Some(text));
        return;
    }
    VIEW.with_borrow_mut(|v| {
        let Some(v) = v else { return };
        let pos = pos2(x, y);
        let events = &mut v.events;
        match kind {
            0 | 1 | 2 => {
                events.push(Event::PointerMoved(pos));
                if kind != 1 {
                    events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: kind == 0,
                        modifiers: Modifiers::NONE,
                    });
                }
                if kind == 2 {
                    events.push(Event::PointerGone);
                }
            }
            3 => events.push(Event::Text(text)),
            4 => events.push(Event::Paste(text)),
            5 => events.push(Event::Copy),
            6 => events.push(Event::Cut),
            7 => v.app.pasted = Some(text),
            25..=27 => v.app.shortcut = kind,
            22..=24 => v.app.document_status(kind, text),
            8 => events.push(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(x, y),
                modifiers: Modifiers::NONE,
            }),
            _ => {
                let key = match kind {
                    10 => Key::Backspace,
                    11 => Key::Enter,
                    12 => Key::ArrowLeft,
                    13 => Key::ArrowRight,
                    14 => Key::ArrowUp,
                    15 => Key::ArrowDown,
                    16 => Key::Escape,
                    17 => Key::A,
                    18 => Key::Delete,
                    19 => Key::Tab,
                    _ => return,
                };
                let modifiers = Modifiers {
                    ctrl: kind == 17,
                    command: kind == 17,
                    ..Default::default()
                };
                for pressed in [true, false] {
                    events.push(Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    });
                }
            }
        }
    })
}
pub fn take_copy() -> Option<String> {
    VIEW.with_borrow_mut(|v| v.as_mut()?.clipboard.take())
}
pub fn draw(w: i32, h: i32, d: f32) -> i32 {
    if w < 1 || h < 1 || d <= 0.0 {
        return 0;
    }
    VIEW.with_borrow_mut(|v| {
        let Some(v) = v else { return 0 };
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(w as f32 / d, h as f32 / d),
            )),
            time: Some(v.clock.elapsed().as_secs_f64()),
            events: std::mem::take(&mut v.events),
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(d);
        let out = v.ctx.run(raw, |ctx| v.app.show(ctx));
        let shapes = v.ctx.tessellate(out.shapes, out.pixels_per_point);
        let size = [w as u32, h as u32];
        v.painter.clear(size, [0.06, 0.06, 0.09, 1.0]);
        v.painter.paint_and_update_textures(
            size,
            out.pixels_per_point,
            &shapes,
            &out.textures_delta,
        );
        for cmd in out.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = cmd {
                v.clipboard = Some(text)
            }
        }
        let mut flags = i32::from(out.platform_output.ime.is_some());
        if v.clipboard.is_some() {
            flags |= 2;
        }
        if std::mem::take(&mut v.app.read_clipboard) {
            flags |= 4;
        }
        if EDIT.with_borrow(|e| e.launch.is_some()) {
            flags |= 16;
        }
        if v.app.waiting.is_none()
            && let Some((req, id)) = v.app.tabs_for_picker()
        {
            v.app.waiting = Some((req, id));
            flags |= 32;
        }
        flags |= std::mem::take(&mut v.app.io.action);
        if v.app.loading()
            || out
                .viewport_output
                .values()
                .any(|p| p.repaint_delay.is_zero())
        {
            flags |= 8;
        }
        flags
    })
}

pub fn picked(value: Result<Option<(String, String, Vec<u8>)>, String>) {
    VIEW.with_borrow_mut(|v| {
        if let Some(v) = v {
            v.app.file_result(value);
        }
    });
}

pub fn output() -> Option<(String, Vec<u8>)> {
    VIEW.with_borrow_mut(|v| v.as_mut()?.app.io.output.take())
}

pub fn imported(data: Vec<u8>, folder: bool) {
    VIEW.with_borrow_mut(|v| {
        if let Some(v) = v {
            v.app.io.receive(folder, data);
        }
    });
}
