use super::*;
use rustman_core::domain::environment::AppEnvironment;

pub(super) fn scripts(ui: &mut Ui, d: &mut Draft, h: f32) {
    ui.horizontal_wrapped(|ui| {
        if tab(ui, "Pre-request", !d.testing) {
            d.testing = false;
        }
        if tab(ui, "Tests", d.testing) {
            d.testing = true;
        }
        ui.checkbox(&mut d.trusted, "Enable");
        let script = if d.testing {
            &mut d.req.test_script
        } else {
            &mut d.req.pre_request_script
        };
        if ui
            .add_enabled(script.is_empty(), Button::new("Example"))
            .clicked()
        {
            *script = if d.testing {
                "test(\"Status OK\", response.status == 200)\nprint(\"Tests done\")"
            } else {
                "set_header(\"X-ReqKit\", \"Mobile\")\nprint(\"Header ready\")"
            }
            .into();
        }
    });
    ui.colored_label(
        colors().dim,
        if d.trusted {
            "set_env saves variables on this tab."
        } else {
            "Review both scripts before enabling."
        },
    );
    if d.testing {
        area(
            ui,
            &mut d.req.test_script,
            "test(\"OK\", response.status == 200)",
            (h - 84.).max(72.),
        );
    } else {
        area(
            ui,
            &mut d.req.pre_request_script,
            "set_header(\"X-App\", \"ReqKit\")",
            (h - 84.).max(72.),
        );
    }
}

fn format_ws_log_line(line: &str, pretty_json: bool) -> String {
    if !pretty_json {
        return line.to_owned();
    }
    for prefix in ["RECV    ", "SENT    "] {
        if let Some(body) = line.strip_prefix(prefix)
            && let Ok(pretty) = crate::viewer::prettify(body)
        {
            return format!("{}\n{pretty}", prefix.trim());
        }
    }
    line.to_owned()
}

pub(super) fn socket(ui: &mut Ui, d: &mut Draft, active_env: Option<&AppEnvironment>, h: f32) {
    let merged_env = d.merged(active_env).ok();
    let s = &mut d.socket;
    panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            if tab(ui, "Message", !s.variables) {
                s.variables = false;
            }
            if tab(ui, "Variables", s.variables) {
                s.variables = true;
            }
            if !s.variables {
                ui.separator();
                ui.selectable_value(&mut s.json_mode, false, "Text");
                ui.selectable_value(&mut s.json_mode, true, "JSON");

                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                if s.json_mode
                    && ui.button("Format").clicked()
                    && let Ok(pretty) = crate::viewer::prettify(&s.input)
                {
                    s.input = pretty;
                }

                let send_label = if s.json_mode {
                    "Send JSON"
                } else {
                    "Send text"
                };
                if ui.add_enabled(s.connected, primary(send_label)).clicked() {
                    let payload = rustman_core::template::substitute(&s.input, merged_env.as_ref());
                    s.send_text(payload);
                }
            }
            ui.colored_label(
                if s.connected {
                    colors().green
                } else {
                    colors().dim
                },
                if s.connected {
                    "● Connected"
                } else if s.active() {
                    "Connecting…"
                } else {
                    "Disconnected"
                },
            );
        });

        let height = if h < 340. {
            (h * 0.30).clamp(64., 116.)
        } else {
            (h * 0.27).clamp(80., 190.)
        };
        if s.variables {
            area(ui, &mut d.vars, "Tab variables · JSON", height);
        } else if s.json_mode {
            #[cfg(any(target_os = "android", target_os = "ios"))]
            code::json_body(ui, &mut s.input, height);
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            area(ui, &mut s.input, "WebSocket message · JSON\n{}", height);
        } else {
            area(ui, &mut s.input, "WebSocket message", height);
        }

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong("WebSocket");
            if ui.button("Clear").clicked() {
                s.lines.clear();
            }
            if ui.button("Copy").clicked() {
                ui.ctx()
                    .copy_text(s.lines.iter().cloned().collect::<Vec<_>>().join("\n"));
            }
            if ui
                .add(Button::new("Pretty JSON").selected(s.pretty_log))
                .clicked()
            {
                s.pretty_log = !s.pretty_log;
            }
        });

        ScrollArea::vertical()
            .stick_to_bottom(true)
            .max_height((h - height - 154.).max(72.))
            .show(ui, |ui| {
                for line in &s.lines {
                    let display = format_ws_log_line(line, s.pretty_log);
                    ui.add(
                        Label::new(RichText::new(display).monospace().color(
                            if line.starts_with("RECV") {
                                colors().green
                            } else if line.starts_with("Failed") {
                                colors().fail
                            } else {
                                colors().accent
                            },
                        ))
                        .wrap(),
                    );
                }
            });
    });
}
