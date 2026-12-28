use super::*;
use crate::settings::{LayoutMode, Settings, Tls};

#[derive(Default)]
pub(super) struct Editor {
    pub draft: Settings,
    pub page: usize,
    test: bool,
    error: String,
}

impl App {
    pub(super) fn open_settings(&mut self) {
        self.preferences = Editor {
            draft: self.settings.clone(),
            ..Default::default()
        };
        self.dialog = 30;
    }

    pub(super) fn preferences_dialog(&mut self, ctx: &Context) {
        let size = ctx.screen_rect().size();
        let mut cancel = false;

        let modal = Modal::new(Id::new("preferences")).show(ctx, |ui| {
            let w = modal_width(size, 580.);
            ui.set_width(w);
            ui.set_max_width(w);
            if modal_header(ui, "Settings", true) {
                cancel = true;
            }
            let editor = &mut self.preferences;
            let s = &mut editor.draft;
            ui.horizontal_wrapped(|ui| {
                for (i, title) in ["Network", "Appearance", "Global scripts", "Theme", "About"]
                    .iter()
                    .enumerate()
                {
                    if tab(ui, title, editor.page == i) {
                        editor.page = i;
                    }
                }
            });
            ui.separator();
            ScrollArea::vertical()
                .id_salt(editor.page)
                .max_height((size.y - 250.).max(130.))
                .show(ui, |ui| {
                    ui.set_min_height((size.y - 270.).clamp(116., 260.));
                    match editor.page {
                        3 => {
                            use crate::settings::Theme::*;
                            ui.strong("App theme");
                            ui.add_space(4.);
                            let all_themes = [Violet, Amber, Midnight, Nord, Dracula, Light];
                            let cols_n = if ui.available_width() < 360. { 2 } else { 3 };
                            for row in all_themes.chunks(cols_n) {
                                ui.columns(cols_n, |cols| {
                                    for (ui, &t) in cols.iter_mut().zip(row) {
                                        let c = theme::palette(t);
                                        let (rect, r) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 93.),
                                            Sense::click(),
                                        );
                                        let paint = ui.painter();
                                        paint.rect_filled(rect, 10., c.bg);
                                        paint.rect_filled(rect.shrink(7.), 7., c.panel);
                                        let at = rect.min + vec2(16., 17.);
                                        for (i, tint) in [c.accent, c.green, c.orange, c.blue]
                                            .into_iter()
                                            .enumerate()
                                        {
                                            paint.circle_filled(
                                                at + vec2(6. + i as f32 * 19., 7.),
                                                6.,
                                                tint,
                                            );
                                        }
                                        paint.text(
                                            at + vec2(0., 31.),
                                            Align2::LEFT_TOP,
                                            format!("{t:?}"),
                                            FontId::proportional(16.),
                                            c.text,
                                        );
                                        if s.theme == t {
                                            paint.rect_stroke(
                                                rect,
                                                10.,
                                                Stroke::new(2.5_f32, colors().accent),
                                                StrokeKind::Inside,
                                            );
                                        }
                                        if r.clicked() {
                                            s.theme = t;
                                        }
                                    }
                                });
                            }
                            ui.add_space(4.);
                            ui.colored_label(
                                colors().dim,
                                "Choose a theme and tap Apply. The theme is also used in the native editor.",
                            );
                        }
                        4 => {
                            ui.strong("ReqKit");
                            ui.add_space(4.);
                            Frame::new()
                                .fill(colors().bg)
                                .stroke(Stroke::new(1_f32, colors().edge))
                                .corner_radius(10)
                                .inner_margin(14)
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.colored_label(colors().dim, "Version");
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(concat!(
                                                        "v",
                                                        env!("CARGO_PKG_VERSION")
                                                    ))
                                                    .strong()
                                                    .monospace()
                                                    .color(colors().accent),
                                                );
                                            },
                                        );
                                    });
                                    ui.add_space(4.);
                                    ui.colored_label(
                                        colors().dim,
                                        "Native HTTP, WebSocket, and gRPC API testing client. Drafts and history are stored locally without encryption.",
                                    );
                                });
                        }
                        0 => {
                            ui.strong("Timeout");
                            ui.horizontal_wrapped(|ui| {
                                for t in [5, 15, 30, 60, 120, 300] {
                                    ui.selectable_value(
                                        &mut s.network.seconds,
                                        t,
                                        format!("{t}s"),
                                    );
                                }
                            });
                            let mut secs = u32::from(s.network.seconds);
                            if modern_slider(ui, &mut secs, 1..=300, "s", false) {
                                s.network.seconds = secs as u16;
                            }
                            ui.add_space(4.);
                            ui.strong("HTTP version");
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut s.network.http1, false, "Automatic");
                                ui.selectable_value(&mut s.network.http1, true, "HTTP/1.1 only");
                            });
                            ui.add_space(4.);
                            ui.strong("TLS version");
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut s.network.tls, Tls::Auto, "Automatic");
                                ui.selectable_value(&mut s.network.tls, Tls::V12, "TLS 1.2");
                                ui.selectable_value(&mut s.network.tls, Tls::V13, "TLS 1.3");
                            });
                            ui.add_space(4.);
                            ui.colored_label(
                                colors().dim,
                                "HTTPS automatically uses HTTP/2 when available. WebSocket uses HTTP/1.1 and applies the timeout during handshake. Certificates are always verified.",
                            );
                        }
                        1 => {
                            ui.strong("Request & response layout");
                            ui.horizontal_wrapped(|ui| {
                                for (mode, name) in [
                                    (LayoutMode::Auto, "Automatic"),
                                    (LayoutMode::Columns, "Side by side"),
                                    (LayoutMode::Rows, "Stacked"),
                                ] {
                                    ui.selectable_value(&mut s.layout, mode, name);
                                }
                            });
                            ui.colored_label(
                                colors().dim,
                                "On narrow screens, response appears below the request or in its own tab.",
                            );
                            ui.add_space(4.);
                            ui.strong("Request panel width");
                            let mut split = u32::from(s.split);
                            if modern_slider(ui, &mut split, 30..=70, "%", false) {
                                s.split = split as u8;
                            }
                            ui.separator();
                            ui.strong("Code font size");
                            ui.horizontal_wrapped(|ui| {
                                for n in [12, 14, 16, 18, 20] {
                                    ui.selectable_value(&mut s.font, n, n.to_string());
                                }
                            });
                            Frame::new()
                                .fill(colors().bg)
                                .stroke(Stroke::new(1_f32, colors().edge))
                                .corner_radius(8)
                                .inner_margin(12)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("{\n  \"status\": \"OK\"\n}")
                                            .monospace()
                                            .size(s.font as f32)
                                            .color(colors().green),
                                    );
                                });
                        }
                        _ => {
                            ui.checkbox(
                                &mut s.enabled,
                                "Enable for HTTP requests from the editor and Runner",
                            );
                            ui.colored_label(
                                colors().dim,
                                "Global scripts run before request scripts at each stage. Stored without encryption. Avoid putting credentials inside scripts.",
                            );
                            ui.horizontal_wrapped(|ui| {
                                if tab(ui, "Pre-request", !editor.test) {
                                    editor.test = false;
                                }
                                if tab(ui, "Tests", editor.test) {
                                    editor.test = true;
                                }
                                let code = if editor.test {
                                    &mut s.test
                                } else {
                                    &mut s.pre
                                };
                                if ui.add_enabled(code.is_empty(), Button::new("Example")).clicked()
                                {
                                    *code = if editor.test {
                                        "test(\"Status 200\", response.status == 200)"
                                    } else {
                                        "print(\"Starting request\")"
                                    }
                                    .into();
                                }
                            });
                            let h = (size.y - 400.).clamp(96., 205.);
                            if editor.test {
                                area(ui, &mut s.test, "Global tests", h);
                            } else {
                                area(ui, &mut s.pre, "Global pre-request", h);
                            }
                        }
                    }
                });
            if !editor.error.is_empty() {
                ui.colored_label(colors().fail, &editor.error);
            }
            ui.add_space(6.);
            ui.separator();
            ui.add_space(4.);
            ui.horizontal(|ui| {
                if matches!(editor.page, 0 | 1 | 3) && ui.add(secondary("Reset")).clicked() {
                    if editor.page == 0 {
                        s.network = Default::default();
                    } else if editor.page == 3 {
                        s.theme = Default::default();
                    } else {
                        s.layout = LayoutMode::Auto;
                        s.font = 14;
                        s.split = 50;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Apply")).clicked() {
                        match s.save(&self.lib.db) {
                            Ok(()) => {
                                self.settings = s.clone();
                                self.dialog = 0;
                                self.msg.clear();
                                ctx.request_repaint();
                            }
                            Err(e) => editor.error = e,
                        }
                    }
                    if ui.add(secondary("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        });

        if cancel || modal.backdrop_response.clicked() {
            self.dialog = 0;
        }
    }
}
