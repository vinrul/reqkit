use super::*;
use crate::grpc::{RpcKind, Schema, StreamLogKind};

pub(super) const PROTO_PICK_MARKER: &str = "__grpc_proto__";

impl App {
    pub(super) fn show_grpc_workspace(&mut self, ui: &mut Ui, h: f32) {
        let mut trigger_reflect = false;
        let mut trigger_proto_modal = false;
        let mut fill_sample = false;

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
                            "Pilih service / method".into()
                        } else {
                            "Belum ada skema (Reflection / .proto)".into()
                        },
                        colors().dim,
                    )
                });

            let picker_w = (ui.available_width() - 360.).clamp(200., 460.);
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
                        "Memuat…"
                    } else {
                        "Reflection"
                    }),
                )
                .clicked()
            {
                trigger_reflect = true;
            }
            if ui
                .add_enabled(!d.grpc.streaming(), Button::new("Muat .proto"))
                .clicked()
            {
                trigger_proto_modal = true;
            }
            if ui
                .add_enabled(
                    d.grpc.sample_for_selected().is_some(),
                    Button::new("Contoh JSON"),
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
        let body_h = (h - 56.).max(180.);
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
        #[cfg(target_os = "android")]
        let mut pick_file = false;

        let modal = Modal::new(Id::new("grpc_proto")).show(ctx, |ui| {
            ui.set_width((size.x - 52.).min(620.));
            if modal_header(ui, "Muat skema .proto / descriptor", true) {
                close = true;
            }
            ui.colored_label(
                colors().dim,
                "Impor file .proto / .binpb (FileDescriptorSet) atau tempel definisi .proto langsung. Import standar google/protobuf/* didukung otomatis.",
            );
            ui.horizontal_wrapped(|ui| {
                #[cfg(target_os = "android")]
                if ui
                    .add_enabled(
                        d.files.pick.is_none(),
                        primary("Pilih file .proto / .binpb"),
                    )
                    .clicked()
                {
                    pick_file = true;
                }
                if ui.add(secondary("Tempel teks")).clicked() {
                    paste_req = true;
                }
            });
            ui.strong("Nama file");
            edit(ui, &mut d.grpc.proto_name, "service.proto");
            ui.strong("Isi file .proto");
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
                if ui.add(primary("Muat skema")).clicked() {
                    match Schema::from_proto_source(&d.grpc.proto_name, &d.grpc.proto_text) {
                        Ok(schema) => {
                            d.grpc.apply_schema(schema, &mut d.req.url);
                            d.grpc.proto_error.clear();
                            close = true;
                        }
                        Err(e) => d.grpc.proto_error = e,
                    }
                }
                if ui.add(secondary("Batal")).clicked() {
                    close = true;
                }
            });
        });

        #[cfg(target_os = "android")]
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
            ui.set_width((size.x - 52.).min(600.));
            if modal_header(ui, "Pilih Method gRPC", true) {
                close = true;
            }
            if !d.grpc.status_note.is_empty() {
                ui.colored_label(colors().dim, &d.grpc.status_note);
            }

            let Some(schema) = d.grpc.schema.clone() else {
                ui.add_space(6.);
                ui.label("Skema gRPC belum dimuat. Ambil otomatis lewat Server Reflection atau impor file .proto.");
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(primary("Reflection")).clicked() {
                        run_reflect = true;
                        close = true;
                    }
                    if ui.add(secondary("Muat .proto")).clicked() {
                        open_proto = true;
                        close = true;
                    }
                });
                modal_footer(ui, |ui| {
                    if ui.add(secondary("Tutup")).clicked() {
                        close = true;
                    }
                });
                return;
            };

            edit(ui, &mut d.grpc.method_search, "Cari service atau method");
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
                format!("{} dari {} method", filtered.len(), schema.methods.len()),
            );

            let list_h = (size.y - 290.).clamp(160., 460.);
            ScrollArea::vertical()
                .id_salt("grpc_method_list")
                .auto_shrink([false, false])
                .max_height(list_h)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if filtered.is_empty() {
                        ui.colored_label(colors().dim, "Tidak ada method yang cocok.");
                    }
                    for m in filtered {
                        let selected = d.grpc.selected_method == m.full_path;
                        let badge_color = rpc_kind_color(m.kind);
                        let name = m.full_path.trim_start_matches('/');
                        ui.horizontal(|ui| {
                            let badge = Frame::new()
                                .fill(colors().panel.lerp_to_gamma(
                                    badge_color,
                                    if colors().light { 0.14 } else { 0.20 },
                                ))
                                .stroke(Stroke::new(1_f32, badge_color.gamma_multiply(0.55)))
                                .corner_radius(6)
                                .inner_margin(Margin::symmetric(8, 6));
                            badge.show(ui, |ui| {
                                ui.set_min_width(96.);
                                ui.with_layout(
                                    Layout::centered_and_justified(Direction::LeftToRight),
                                    |ui| {
                                        ui.label(
                                            RichText::new(m.kind.label())
                                                .strong()
                                                .size(12.)
                                                .color(badge_color),
                                        );
                                    },
                                );
                            });
                            let btn = Button::new(RichText::new(name).color(if selected {
                                colors().accent
                            } else {
                                colors().text
                            }))
                            .selected(selected)
                            .truncate();
                            if ui
                                .add_sized([ui.available_width(), 44.], btn)
                                .clicked()
                            {
                                chosen = Some(m.full_path.clone());
                            }
                        });
                    }
                });

            modal_footer(ui, |ui| {
                if ui.add(secondary("Tutup")).clicked() {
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
            for (i, name) in ["Pesan (JSON)", "Metadata", "Auth", "Variabel"]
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
                                    "● Stream aktif"
                                } else {
                                    "Menyambungkan…"
                                },
                            );
                        }
                        if kind.client_streaming() && d.grpc.streaming() {
                            if ui
                                .add_enabled(
                                    d.grpc.can_send_stream_message(),
                                    primary("Kirim pesan"),
                                )
                                .clicked()
                                && let Err(e) = d.grpc.send_stream_message()
                            {
                                *msg = e;
                            }
                            if ui
                                .add_enabled(
                                    d.grpc.can_send_stream_message(),
                                    secondary("Selesai kirim"),
                                )
                                .clicked()
                            {
                                d.grpc.half_close_stream();
                            }
                        }
                    });
                    let editor_h = (height - 46.).max(70.);
                    #[cfg(target_os = "android")]
                    code::json_body(ui, &mut d.grpc.stream_input, editor_h);
                    #[cfg(not(target_os = "android"))]
                    area(
                        ui,
                        &mut d.grpc.stream_input,
                        "Pesan JSON untuk stream gRPC\n{}",
                        editor_h,
                    );
                } else {
                    #[cfg(target_os = "android")]
                    code::json_body(ui, &mut d.req.body, height);
                    #[cfg(not(target_os = "android"))]
                    area(ui, &mut d.req.body, "Pesan JSON untuk gRPC\n{}", height);
                }
            }
            1 => area(
                ui,
                &mut d.headers,
                "Metadata gRPC (satu per baris)\nx-request-id: 123\nx-trace: {{trace}}",
                height,
            ),
            2 => request::auth_panel(ui, d),
            _ => area(
                ui,
                &mut d.vars,
                "Variabel tab · JSON\n{\"token\":\"abc\"}",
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
                if ui.button("Bersihkan").clicked() {
                    d.grpc.stream_logs.clear();
                }
                if ui.button("Salin").clicked() {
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
                ui.colored_label(colors().dim, "Belum ada header atau trailer stream.");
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
                        "Isi pesan JSON lalu ketuk Mulai stream untuk menerima pesan dari server."
                    }
                    RpcKind::ClientStreaming => {
                        "Ketuk Buka stream, kirim satu atau lebih pesan JSON, lalu ketuk Selesai kirim."
                    }
                    RpcKind::BidiStreaming => {
                        "Ketuk Buka stream untuk mulai mengirim dan menerima pesan dua arah."
                    }
                    RpcKind::Unary => "Pilih method streaming atau ketuk Kirim.",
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
                        StreamLogKind::Sent => ("KIRIM", colors().accent),
                        StreamLogKind::Received => ("MASUK", colors().green),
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
        StreamLogKind::Sent => "KIRIM",
        StreamLogKind::Received => "MASUK",
        StreamLogKind::Info => "INFO",
        StreamLogKind::Error => "ERROR",
    }
}
