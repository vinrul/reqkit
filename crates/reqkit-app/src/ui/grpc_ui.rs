use super::*;
use crate::grpc::{RpcKind, Schema, StreamLogKind};

pub(super) const PROTO_PICK_MARKER: &str = "__grpc_proto__";

impl App {
    pub(super) fn show_grpc_workspace(&mut self, ui: &mut Ui) {
        let mut trigger_reflect = false;
        let mut trigger_proto_modal = false;
        let mut fill_sample = false;

        let compact = is_phone(ui.ctx().screen_rect().size());
        let d = &mut self.tabs[self.active];
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            let (selected_text, selected_color) = d
                .grpc
                .schema
                .as_ref()
                .and_then(|s| s.method_info(&d.grpc.selected_method))
                .map(|m| {
                    (
                        format!(
                            "{}  ·  {}",
                            m.full_path.trim_start_matches('/'),
                            m.kind.label()
                        ),
                        rpc_kind_color(m.kind),
                    )
                })
                .unwrap_or_else(|| {
                    (
                        if d.grpc.schema.is_some() {
                            "Select service / method".into()
                        } else {
                            "No schema loaded (Reflection / .proto)".into()
                        },
                        colors().dim,
                    )
                });

            let picker_w = if compact {
                ui.available_width().max(180.)
            } else {
                (ui.available_width() - 360.).clamp(200., 460.)
            };
            let picker_btn = ui.add_enabled(
                !d.grpc.streaming(),
                Button::new(RichText::new(format!("{selected_text}    ")).color(selected_color))
                    .truncate()
                    .min_size(vec2(picker_w, 40.)),
            );
            let point = picker_btn.rect.right_center() - vec2(14., 0.);
            ui.painter().add(Shape::convex_polygon(
                vec![
                    point + vec2(-5., -3.),
                    point + vec2(5., -3.),
                    point + vec2(0., 3.),
                ],
                selected_color,
                Stroke::NONE,
            ));
            if picker_btn.clicked() {
                d.grpc.method_search.clear();
                d.grpc.show_method_modal = true;
            }

            let reflecting = d.grpc.reflecting.is_some();
            if reflecting {
                ui.spinner();
            }
            if ui
                .add_enabled(
                    !reflecting && !d.grpc.streaming(),
                    Button::new(if reflecting {
                        "Loading…"
                    } else {
                        "Reflection"
                    }),
                )
                .clicked()
            {
                trigger_reflect = true;
            }
            if ui
                .add_enabled(!d.grpc.streaming(), Button::new("Load .proto"))
                .clicked()
            {
                trigger_proto_modal = true;
            }
            if ui
                .add_enabled(
                    d.grpc.sample_for_selected().is_some(),
                    Button::new("Sample JSON"),
                )
                .clicked()
            {
                fill_sample = true;
            }
        });

        if trigger_proto_modal {
            d.grpc.proto_error.clear();
            if d.grpc.proto_name.is_empty() {
                d.grpc.proto_name = "service.proto".into();
            }
            d.grpc.show_proto_modal = true;
        }
        if fill_sample && let Some(sample) = d.grpc.sample_for_selected() {
            if d.grpc.active_kind().is_streaming() {
                d.grpc.stream_input = sample;
            } else {
                d.req.body = sample;
            }
        }
        if trigger_reflect {
            let env = d.merged(self.lib.active_env());
            let req = d.prepare();
            match (req, env) {
                (Ok(r), Ok(e)) => {
                    if let Err(err) = d.grpc.start_reflect(r, Some(e), self.settings.network) {
                        self.msg = err;
                    }
                }
                (Err(err), _) | (_, Err(err)) => self.msg = err,
            }
        }

        ui.add_space(4.);
        let body_h = ui.available_height().max(160.);
        let kind = d.grpc.active_kind();
        let streaming_ui = d.grpc.streaming() || kind.is_streaming();
        let across = self.settings.columns(ui.available_width());

        if across {
            if split_grpc_panels(
                ui,
                d,
                body_h,
                &mut self.settings.split,
                streaming_ui,
                &mut self.msg,
            ) && let Err(e) = self.settings.save(&self.lib.db)
            {
                self.msg = e;
            }
        } else if compact {
            let badge = if d.grpc.streaming() {
                Some(("Live".to_owned(), colors().green))
            } else if d.pending.is_some() {
                Some(("…".to_owned(), colors().accent))
            } else if streaming_ui && !d.grpc.stream_logs.is_empty() {
                Some((d.grpc.stream_logs.len().to_string(), colors().blue))
            } else {
                d.result.as_ref().map(|r| {
                    (
                        if r.ok { "OK".into() } else { "Err".into() },
                        if r.ok { colors().green } else { colors().fail },
                    )
                })
            };
            pane_switcher(
                ui,
                &mut d.phone_response,
                "Message",
                if streaming_ui { "Stream" } else { "Response" },
                badge.as_ref().map(|(s, c)| (s.as_str(), *c)),
            );
            ui.add_space(4.);
            let pane_h = ui.available_height().max(160.);
            ScrollArea::vertical()
                .id_salt(("grpc_phone_pane", d.phone_response, d.page))
                .auto_shrink([false, false])
                .max_height(pane_h)
                .show(ui, |ui| {
                    if d.phone_response {
                        if streaming_ui {
                            grpc_stream_pane(ui, d, pane_h);
                        } else {
                            response::show(ui, d, pane_h);
                        }
                    } else {
                        grpc_request_pane(ui, d, pane_h, streaming_ui, &mut self.msg);
                    }
                });
        } else {
            ScrollArea::vertical().id_salt("grpc_stack").show(ui, |ui| {
                let each = ((body_h - 10.) / 2.).max(240.);
                grpc_request_pane(ui, d, each, streaming_ui, &mut self.msg);
                if streaming_ui {
                    grpc_stream_pane(ui, d, each);
                } else {
                    response::show(ui, d, each);
                }
            });
        }
    }

    pub(super) fn grpc_proto_dialog(&mut self, ctx: &Context) {
        let d = &mut self.tabs[self.active];
        if !d.grpc.show_proto_modal {
            return;
        }
        let size = ctx.screen_rect().size();
        let mut close = false;
        let mut paste_req = false;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let mut pick_file = false;

        let modal = Modal::new(Id::new("grpc_proto")).show(ctx, |ui| {
            let modal_w = modal_width(size, 620.);
            ui.set_width(modal_w);
            ui.set_max_width(modal_w);
            if modal_header(ui, "Load .proto / descriptor schema", true) {
                close = true;
            }
            ui.colored_label(
                colors().dim,
                "Import a .proto / .binpb (FileDescriptorSet) file or paste a .proto definition directly. Standard google/protobuf/* imports are supported automatically.",
            );
            ui.horizontal_wrapped(|ui| {
                #[cfg(any(target_os = "android", target_os = "ios"))]
                if ui
                    .add_enabled(
                        d.files.pick.is_none(),
                        primary("Choose .proto / .binpb file"),
                    )
                    .clicked()
                {
                    pick_file = true;
                }
                if ui.add(secondary("Paste text")).clicked() {
                    paste_req = true;
                }
            });
            ui.strong("File name");
            edit(ui, &mut d.grpc.proto_name, "service.proto");
            ui.strong(".proto content");
            area(
                ui,
                &mut d.grpc.proto_text,
                "syntax = \"proto3\";\npackage hello;\n\nservice Greeter {\n  rpc SayHello (HelloRequest) returns (HelloReply);\n}\n\nmessage HelloRequest { string name = 1; }\nmessage HelloReply { string message = 1; }",
                (size.y - 360.).clamp(120., 280.),
            );
            if !d.grpc.proto_error.is_empty() {
                ui.colored_label(colors().fail, &d.grpc.proto_error);
            }
            modal_footer(ui, |ui| {
                if ui.add(primary("Load schema")).clicked() {
                    match Schema::from_proto_source(&d.grpc.proto_name, &d.grpc.proto_text) {
                        Ok(schema) => {
                            d.grpc.apply_schema(schema, &mut d.req.url);
                            d.grpc.proto_error.clear();
                            close = true;
                        }
                        Err(e) => d.grpc.proto_error = e,
                    }
                }
                if ui.add(secondary("Cancel")).clicked() {
                    close = true;
                }
            });
        });

        #[cfg(any(target_os = "android", target_os = "ios"))]
        if pick_file {
            d.files.pick = Some(PROTO_PICK_MARKER.into());
        }
        if paste_req {
            self.read_clipboard = true;
        }
        if close || modal.backdrop_response.clicked() {
            self.tabs[self.active].grpc.show_proto_modal = false;
        }
    }

    pub(super) fn grpc_method_dialog(&mut self, ctx: &Context) {
        if !self.tabs[self.active].grpc.show_method_modal {
            return;
        }
        let size = ctx.screen_rect().size();
        let mut close = false;
        let mut chosen: Option<String> = None;
        let mut open_proto = false;
        let mut run_reflect = false;

        let modal = Modal::new(Id::new("grpc_method_modal")).show(ctx, |ui| {
            let d = &mut self.tabs[self.active];
            let modal_w = modal_width(size, 580.);
            ui.set_width(modal_w);
            ui.set_max_width(modal_w);
            if modal_header(ui, "Select gRPC Method", true) {
                close = true;
            }
            if !d.grpc.status_note.is_empty() {
                ui.add(Label::new(RichText::new(&d.grpc.status_note).color(colors().dim)).wrap());
            }

            let Some(schema) = d.grpc.schema.clone() else {
                ui.add_space(6.);
                ui.label("No gRPC schema loaded yet. Fetch via Server Reflection or import a .proto file.");
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(primary("Reflection")).clicked() {
                        run_reflect = true;
                        close = true;
                    }
                    if ui.add(secondary("Load .proto")).clicked() {
                        open_proto = true;
                        close = true;
                    }
                });
                modal_footer(ui, |ui| {
                    if ui.add(secondary("Close")).clicked() {
                        close = true;
                    }
                });
                return;
            };

            edit(ui, &mut d.grpc.method_search, "Search service or method");
            let needle = d.grpc.method_search.trim().to_lowercase();
            let filtered: Vec<_> = schema
                .methods
                .iter()
                .filter(|m| {
                    needle.is_empty()
                        || m.full_path.to_lowercase().contains(&needle)
                        || m.kind.label().to_lowercase().contains(&needle)
                })
                .collect();

            ui.colored_label(
                colors().dim,
                format!("{} of {} methods", filtered.len(), schema.methods.len()),
            );

            let max_list_h = (size.y - 300.).clamp(160., 440.);
            let item_pitch = 54. + ui.spacing().item_spacing.y;
            let list_h = ((schema.methods.len().max(1) as f32) * item_pitch + 4.)
                .clamp(120., max_list_h);
            ScrollArea::vertical()
                .id_salt("grpc_method_list")
                .auto_shrink([false, false])
                .max_height(list_h)
                .show(ui, |ui| {
                    ui.set_max_width(modal_w);
                    let row_w = ui.available_width().min(modal_w).max(180.);
                    if filtered.is_empty() {
                        ui.colored_label(colors().dim, "No matching methods found.");
                    }
                    for m in filtered {
                        let selected = d.grpc.selected_method == m.full_path;
                        if grpc_method_row(ui, row_w, &m.full_path, m.kind, selected) {
                            chosen = Some(m.full_path.clone());
                        }
                    }
                });

            modal_footer(ui, |ui| {
                if ui.add(secondary("Close")).clicked() {
                    close = true;
                }
            });
        });

        if let Some(path) = chosen {
            let d = &mut self.tabs[self.active];
            d.grpc.select_method(path, &mut d.req.url);
            d.grpc.show_method_modal = false;
            return;
        }
        if open_proto {
            let d = &mut self.tabs[self.active];
            d.grpc.proto_error.clear();
            if d.grpc.proto_name.is_empty() {
                d.grpc.proto_name = "service.proto".into();
            }
            d.grpc.show_proto_modal = true;
        }
        if run_reflect {
            let d = &mut self.tabs[self.active];
            let env = d.merged(self.lib.active_env());
            let req = d.prepare();
            match (req, env) {
                (Ok(r), Ok(e)) => {
                    if let Err(err) = d.grpc.start_reflect(r, Some(e), self.settings.network) {
                        self.msg = err;
                    }
                }
                (Err(err), _) | (_, Err(err)) => self.msg = err,
            }
        }
        if close || modal.backdrop_response.clicked() {
            self.tabs[self.active].grpc.show_method_modal = false;
        }
    }
}

fn grpc_method_row(
    ui: &mut Ui,
    width: f32,
    full_path: &str,
    kind: RpcKind,
    selected: bool,
) -> bool {
    let row_h = 54.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, row_h), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);

    if ui.is_rect_visible(rect) {
        let c = colors();
        let badge_color = rpc_kind_color(kind);
        let painter = ui.painter_at(rect);

        let bg = if selected {
            c.panel
                .lerp_to_gamma(c.accent, if c.light { 0.10 } else { 0.18 })
        } else if response.hovered() {
            c.panel
                .lerp_to_gamma(c.accent, if c.light { 0.06 } else { 0.10 })
        } else {
            c.bg.lerp_to_gamma(c.panel, 0.35)
        };
        let border = if selected {
            Stroke::new(1.5_f32, c.accent)
        } else if response.hovered() {
            Stroke::new(1_f32, c.accent.gamma_multiply(0.55))
        } else {
            Stroke::new(1_f32, c.edge)
        };

        painter.rect_filled(rect, 8., bg);
        painter.rect_stroke(rect, 8., border, StrokeKind::Inside);

        let badge_w = if width < 340. { 94. } else { 104. };
        let badge_h = 28.;
        let badge_rect = Rect::from_min_size(
            pos2(rect.left() + 10., rect.center().y - badge_h / 2.),
            vec2(badge_w, badge_h),
        );
        let badge_bg = c
            .panel
            .lerp_to_gamma(badge_color, if c.light { 0.14 } else { 0.22 });
        painter.rect_filled(badge_rect, 6., badge_bg);
        painter.rect_stroke(
            badge_rect,
            6.,
            Stroke::new(1_f32, badge_color.gamma_multiply(0.55)),
            StrokeKind::Inside,
        );
        painter.text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            kind.label(),
            FontId::proportional(12.),
            badge_color,
        );

        let text_left = badge_rect.right() + 12.;
        let text_w = (rect.right() - 12. - text_left).max(40.);
        let trimmed = full_path.trim_start_matches('/');
        let primary_color = if selected { c.accent } else { c.text };

        let layout_line = |text: &str, size: f32, color: Color32| {
            let mut job = text::LayoutJob::single_section(
                text.to_owned(),
                TextFormat::simple(FontId::proportional(size), color),
            );
            job.wrap = text::TextWrapping {
                max_width: text_w,
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            ui.fonts(|f| f.layout_job(job))
        };

        if let Some((service, method)) = trimmed.rsplit_once('/') {
            let method_galley = layout_line(method, 14.5, primary_color);
            let service_galley = layout_line(service, 12., c.dim);
            let method_h = method_galley.size().y;
            let total_h = method_h + 2. + service_galley.size().y;
            let top = rect.center().y - total_h / 2.;
            painter.galley(pos2(text_left, top), method_galley, primary_color);
            painter.galley(
                pos2(text_left, top + method_h + 2.),
                service_galley,
                c.dim,
            );
        } else {
            let galley = layout_line(trimmed, 14.5, primary_color);
            let top = rect.center().y - galley.size().y / 2.;
            painter.galley(pos2(text_left, top), galley, primary_color);
        }
    }

    response.clicked()
}

fn rpc_kind_color(kind: RpcKind) -> Color32 {
    match kind {
        RpcKind::Unary => colors().green,
        RpcKind::ServerStreaming => colors().blue,
        RpcKind::ClientStreaming => colors().orange,
        RpcKind::BidiStreaming => colors().accent,
    }
}

fn split_grpc_panels(
    ui: &mut Ui,
    d: &mut Draft,
    h: f32,
    split: &mut u8,
    streaming_ui: bool,
    msg: &mut String,
) -> bool {
    let area = ui.available_rect_before_wrap();
    let total = area.width() - 24.;
    let left = (total * (*split as f32 / 100.)).clamp(355., total - 355.);
    let x = area.left() + left;
    let grip = Rect::from_min_size(pos2(x, area.top()), vec2(24., h));
    let r = ui
        .interact(grip, ui.id().with("grpc_split"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    if r.dragged()
        && let Some(pos) = r.interact_pointer_pos()
    {
        *split = (((pos.x - area.left() - 12.).clamp(355., total - 355.) / total * 100.).round()
            as u8)
            .clamp(30, 70);
        ui.ctx().request_repaint();
    }
    if r.double_clicked() {
        *split = 50;
        ui.ctx().request_repaint();
    }
    ui.painter().rect_filled(
        Rect::from_center_size(grip.center(), vec2(5., 62.)),
        3.,
        if r.dragged() || r.hovered() {
            colors().accent
        } else {
            colors().dim
        },
    );

    let mut a = area;
    a.max.x = x;
    let mut b = area;
    b.min.x = x + 24.;
    for (id, rect) in [("grpc_req", a), ("grpc_res", b)] {
        let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .id_salt(("grpc_pane", id, d.page))
            .auto_shrink([false, false])
            .max_height(h)
            .show(&mut child, |pane| {
                if id == "grpc_req" {
                    grpc_request_pane(pane, d, h, streaming_ui, msg);
                } else if streaming_ui {
                    grpc_stream_pane(pane, d, h);
                } else {
                    response::show(pane, d, h);
                }
            });
    }
    r.drag_stopped() || r.double_clicked()
}

fn grpc_request_pane(ui: &mut Ui, d: &mut Draft, h: f32, streaming_ui: bool, msg: &mut String) {
    panel().show(ui, |ui| {
        ui.set_min_size(vec2(ui.available_width(), (h - 27.).max(120.)));
        let page = if d.page > 3 { 0 } else { d.page };
        let tabbar_top = ui.cursor().top();
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["Message (JSON)", "Metadata", "Auth", "Variables"]
                .iter()
                .enumerate()
            {
                if tab(ui, name, i == page) {
                    d.page = i;
                }
            }
        });
        ui.separator();
        let height = (h - 104. - (ui.cursor().top() - tabbar_top - 64.).max(0.)).max(75.);
        match page {
            0 => {
                if streaming_ui {
                    let kind = d.grpc.active_kind();
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(colors().blue, kind.label());
                        if d.grpc.streaming() {
                            ui.colored_label(
                                if d.grpc.stream_connected() {
                                    colors().green
                                } else {
                                    colors().dim
                                },
                                if d.grpc.stream_connected() {
                                    "● Stream active"
                                } else {
                                    "Connecting…"
                                },
                            );
                        }
                        if kind.client_streaming() && d.grpc.streaming() {
                            if ui
                                .add_enabled(
                                    d.grpc.can_send_stream_message(),
                                    primary("Send message"),
                                )
                                .clicked()
                                && let Err(e) = d.grpc.send_stream_message()
                            {
                                *msg = e;
                            }
                            if ui
                                .add_enabled(
                                    d.grpc.can_send_stream_message(),
                                    secondary("Finish send"),
                                )
                                .clicked()
                            {
                                d.grpc.half_close_stream();
                            }
                        }
                    });
                    let editor_h = (height - 46.).max(70.);
                    #[cfg(any(target_os = "android", target_os = "ios"))]
                    code::json_body(ui, &mut d.grpc.stream_input, editor_h);
                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                    area(
                        ui,
                        &mut d.grpc.stream_input,
                        "JSON message for gRPC stream\n{}",
                        editor_h,
                    );
                } else {
                    #[cfg(any(target_os = "android", target_os = "ios"))]
                    code::json_body(ui, &mut d.req.body, height);
                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                    area(ui, &mut d.req.body, "JSON message for gRPC\n{}", height);
                }
            }
            1 => area(
                ui,
                &mut d.headers,
                "gRPC metadata (one per line)\nx-request-id: 123\nx-trace: {{trace}}",
                height,
            ),
            2 => request::auth_panel(ui, d),
            _ => area(
                ui,
                &mut d.vars,
                "Tab variables · JSON\n{\"token\":\"abc\"}",
                height,
            ),
        }
    });
}

fn grpc_stream_pane(ui: &mut Ui, d: &mut Draft, h: f32) {
    panel().show(ui, |ui| {
        ui.set_min_size(vec2(ui.available_width(), (h - 27.).max(120.)));
        ui.horizontal_wrapped(|ui| {
            if tab(ui, "Stream Log", !d.show_headers) {
                d.show_headers = false;
            }
            if tab(ui, "Headers / Trailers", d.show_headers) {
                d.show_headers = true;
            }
            if !d.show_headers {
                if ui.button("Clear").clicked() {
                    d.grpc.stream_logs.clear();
                }
                if ui.button("Copy").clicked() {
                    let all = d
                        .grpc
                        .stream_logs
                        .iter()
                        .map(|(k, t)| format!("[{}] {t}", log_tag(*k)))
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    ui.ctx().copy_text(all);
                }
            }
        });
        ui.separator();

        if d.show_headers {
            let mut combined = String::new();
            if !d.grpc.stream_headers.is_empty() {
                combined.push_str(&d.grpc.stream_headers);
            }
            if !d.grpc.stream_trailers.is_empty() {
                if !combined.is_empty() {
                    combined.push_str("\n\n");
                }
                combined.push_str(&d.grpc.stream_trailers);
            }
            if combined.is_empty() {
                ui.colored_label(colors().dim, "No stream headers or trailers yet.");
            } else {
                ScrollArea::vertical()
                    .id_salt("grpc_stream_headers")
                    .max_height((h - 104.).max(80.))
                    .show(ui, |ui| {
                        ui.add(Label::new(RichText::new(combined).monospace()).wrap());
                    });
            }
            return;
        }

        if d.grpc.stream_logs.is_empty() {
            ui.add_space(((h - 188.) * 0.4).max(0.));
            ui.vertical_centered(|ui| {
                let hint = match d.grpc.active_kind() {
                    RpcKind::ServerStreaming => {
                        "Enter a JSON message and tap Start stream to receive messages from the server."
                    }
                    RpcKind::ClientStreaming => {
                        "Tap Open stream, send one or more JSON messages, then tap Finish send."
                    }
                    RpcKind::BidiStreaming => {
                        "Tap Open stream to start sending and receiving bidirectional messages."
                    }
                    RpcKind::Unary => "Select a streaming method or tap Send.",
                };
                ui.label(RichText::new(hint).color(colors().dim));
            });
            return;
        }

        ScrollArea::vertical()
            .id_salt("grpc_stream_log")
            .stick_to_bottom(true)
            .max_height((h - 104.).max(80.))
            .show(ui, |ui| {
                for (kind, entry) in &d.grpc.stream_logs {
                    let (tag, tint) = match kind {
                        StreamLogKind::Sent => ("SENT", colors().accent),
                        StreamLogKind::Received => ("RECV", colors().green),
                        StreamLogKind::Info => ("INFO", colors().blue),
                        StreamLogKind::Error => ("ERROR", colors().fail),
                    };
                    Frame::new()
                        .fill(colors().bg)
                        .stroke(Stroke::new(1_f32, colors().edge))
                        .corner_radius(8)
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 4.).max(120.));
                            ui.label(RichText::new(tag).strong().size(12.).color(tint));
                            ui.add(
                                Label::new(
                                    RichText::new(entry)
                                        .monospace()
                                        .color(if *kind == StreamLogKind::Error {
                                            colors().fail
                                        } else {
                                            colors().text
                                        }),
                                )
                                .wrap(),
                            );
                        });
                    ui.add_space(4.);
                }
            });
    });
}

fn log_tag(kind: StreamLogKind) -> &'static str {
    match kind {
        StreamLogKind::Sent => "SENT",
        StreamLogKind::Received => "RECV",
        StreamLogKind::Info => "INFO",
        StreamLogKind::Error => "ERROR",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_schema() -> Schema {
        let proto = r#"
syntax = "proto3";
package demo;
service ReqKitTestService {
  rpc BidiStream (stream Msg) returns (stream Msg);
  rpc ClientStream (stream Msg) returns (Msg);
  rpc UnaryCall (Msg) returns (Msg);
  rpc ServerStream (Msg) returns (stream Msg);
  rpc VeryLongMethodNameForTruncationVerification (Msg) returns (Msg);
}
message Msg { string text = 1; }
"#;
        Schema::from_proto_source("demo.proto", proto).expect("valid sample proto")
    }

    #[test]
    fn grpc_method_modal_fits_portrait_and_landscape_without_overflow() {
        let dir = std::env::temp_dir().join(format!("reqkit-grpc-ui-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::new(&dir).unwrap();
        let schema = sample_schema();
        {
            let d = &mut app.tabs[app.active];
            d.grpc.apply_schema(schema, &mut d.req.url);
            d.grpc.status_note = "Reflection · 47.84.137.49:50051 · 5 method siap".into();
            d.grpc.show_method_modal = true;
        }

        let ctx = Context::default();
        widgets::configure(&ctx);

        for screen_size in [
            vec2(360., 780.),
            vec2(412., 915.),
            vec2(600., 960.),
            vec2(1280., 800.),
        ] {
            let expected_inner_w = modal_width(screen_size, 580.);
            let mut modal_rect = Rect::NOTHING;

            for _ in 0..3 {
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen_size)),
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    app.grpc_method_dialog(ctx);
                    if let Some(rect) = ctx.memory(|m| m.area_rect(Id::new("grpc_method_modal"))) {
                        modal_rect = rect;
                    }
                });
            }

            assert!(
                modal_rect.width() > 0.0,
                "modal should render for {screen_size:?}"
            );
            // Modal must stay strictly inside screen bounds with visible margin on both sides
            assert!(
                modal_rect.left() >= 12.0 && modal_rect.right() <= screen_size.x - 12.0,
                "modal overflowed screen {screen_size:?}: {modal_rect:?}"
            );
            // Outer width = inner width + 2 * window_margin (18) + small stroke tolerance
            assert!(
                modal_rect.width() <= expected_inner_w + 42.0,
                "modal inflated past expected width for {screen_size:?}: actual={}, expected_inner={}",
                modal_rect.width(),
                expected_inner_w
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
