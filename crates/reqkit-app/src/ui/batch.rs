use super::*;
use crate::runner::{self, Batch, Plan};

struct Entry {
    req: SavedRequest,
    title: String,
    subtitle: String,
    selected: bool,
    valid: bool,
}

#[derive(Default)]
pub(super) struct RunnerUi {
    pub batch: Batch,
    entries: Vec<Entry>,
    collection: String,
    iterations: u32,
    delay: u32,
    approved: bool,
    report: bool,
    notice: String,
    failed_only: bool,
}

impl App {
    pub(super) fn open_runner(&mut self) {
        let Some(c) = self.lib.collections.iter().find(|c| c.id == self.item_id) else {
            return;
        };
        let folders = self.lib.folders(&c.id);
        let tree = self.lib.tree(c);
        let entries = tree
            .all_requests()
            .into_iter()
            .map(|r| {
                let folder = folders
                    .iter()
                    .find(|(id, _)| Some(id) == r.group_id.as_ref())
                    .map(|(_, n)| format!("{n} / "))
                    .unwrap_or_default();
                let supported = runner::supported(r);
                let has_files = crate::forms::has_file_fields(r);
                let missing_files = supported && runner::missing_attachments(&self.lib.dir, r);
                let valid = supported && !missing_files;
                let mut tags = String::new();
                if !supported {
                    tags.push_str(" · Needs HTTP(S) / gRPC Unary");
                } else if missing_files {
                    tags.push_str(" · Unsaved attachment");
                } else {
                    if has_files {
                        tags.push_str(" · Attachment");
                    }
                    if runner::has_scripts(r) {
                        tags.push_str(" · Script");
                    }
                }
                let name = if r.name.is_empty() { "Untitled" } else { &r.name };
                let title = format!("{folder}{name}{tags}");
                let subtitle = rustman_core::secrets::redact_url(&r.url);
                Entry {
                    req: r.clone(),
                    title,
                    subtitle,
                    selected: valid,
                    valid,
                }
            })
            .collect();
        self.runner.entries = entries;
        self.runner.collection = c.name.clone();
        self.runner.iterations = 1;
        self.runner.delay = 0;
        self.runner.approved = false;
        self.runner.report = false;
        self.runner.notice.clear();
        self.dialog = 33;
    }

    pub(super) fn runner_dialog(&mut self, ctx: &Context) {
        let size = ctx.screen_rect().size();
        self.runner.batch.poll();
        let can_close = !self.runner.batch.running() && !self.io.busy;
        let mut close = false;

        let modal = Modal::new(Id::new("runner")).show(ctx, |ui| {
            let w = modal_width(size, 870.);
            ui.set_width(w);
            ui.set_max_width(w);
            if modal_header(ui, "Collection Runner", can_close) {
                close = true;
            }
            if self.runner.report {
                self.runner_report_view(ui, size, w);
            } else {
                self.runner_setup_view(ui, ctx, size, w);
            }
            if !self.runner.notice.is_empty() {
                ui.add(Label::new(RichText::new(&self.runner.notice).color(colors().dim)).wrap());
            }
        });

        if can_close && (close || modal.backdrop_response.clicked()) {
            self.dialog = 0;
            self.runner.entries.clear();
        }
    }

    fn runner_report_view(&mut self, ui: &mut Ui, size: Vec2, modal_w: f32) {
        let state = &mut self.runner;
        let batch = &mut state.batch;
        let report = &batch.report;
        let running = batch.running();
        let done = report.results.len();
        let mut stop = false;

        ui.horizontal_wrapped(|ui| {
            ui.strong(&report.collection);
            ui.label("·");
            ui.colored_label(colors().dim, &report.environment);
            ui.label(format!(
                "{} iterations  ·  {} ms",
                report.iterations, report.delay_ms
            ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(colors().green, format!("Passed  {}", report.passed));
            ui.colored_label(colors().fail, format!("Failed  {}", report.failed));
            ui.checkbox(&mut state.failed_only, "Failed only");
            if running && ui.add(danger("Stop")).clicked() {
                stop = true;
            }
        });
        if stop {
            batch.stop();
        }
        let report = &batch.report;
        let status = if running {
            &batch.current
        } else if report.stopped {
            "Stopped"
        } else {
            "Done"
        };
        modern_progress(
            ui,
            done as f32 / report.planned.max(1) as f32,
            &format!("{done} / {}   ·   {status}", report.planned),
        );
        ui.separator();

        let rows: Vec<_> = report
            .results
            .iter()
            .filter(|r| !state.failed_only || !r.passed)
            .collect();
        let height = (size.y - 430.).clamp(74., 380.);
        let widths = [
            68.,
            64.,
            (modal_w - 544.).max(140.),
            72.,
            80.,
            76.,
            130.,
        ];
        let paint = |ui: &mut Ui, values: [&str; 7], tint: Color32| {
            ui.horizontal(|ui| {
                for (i, v) in values.iter().enumerate() {
                    let color = if i == 0 || i == 3 {
                        tint
                    } else if i == 6 {
                        colors().dim
                    } else {
                        colors().text
                    };
                    ui.add_sized(
                        [widths[i], 40.],
                        Label::new(RichText::new(*v).color(color).size(14.)).truncate(),
                    );
                }
            });
        };

        ScrollArea::horizontal()
            .id_salt("table")
            .max_width(modal_w)
            .show(ui, |ui| {
                ui.set_min_width(widths.iter().sum::<f32>() + 42.);
                paint(
                    ui,
                    [
                        "Result",
                        "Iter.",
                        "Request",
                        "Status",
                        "Duration",
                        "Tests",
                        "Note",
                    ],
                    colors().accent,
                );
                ScrollArea::vertical()
                    .id_salt(("report", state.failed_only))
                    .auto_shrink([false, false])
                    .stick_to_bottom(running)
                    .max_height(height)
                    .show_rows(ui, 40., rows.len(), |ui, range| {
                        for i in range {
                            let r = rows[i];
                            let n = r.tests_passed + r.tests_failed;
                            let tests = if n == 0 {
                                "–".to_string()
                            } else {
                                format!("{}/{}", r.tests_passed, n)
                            };
                            let status_text = r
                                .status
                                .map(|s| {
                                    if r.method == "GRPC" {
                                        format!("gRPC {s}")
                                    } else {
                                        s.to_string()
                                    }
                                })
                                .unwrap_or_else(|| "–".into());
                            paint(
                                ui,
                                [
                                    if r.passed { "Passed" } else { "Failed" },
                                    &r.iteration.to_string(),
                                    &format!("{}  {}", r.method, r.name),
                                    &status_text,
                                    &format!("{} ms", r.duration_ms),
                                    &tests,
                                    &r.note,
                                ],
                                if r.passed {
                                    colors().green
                                } else {
                                    colors().fail
                                },
                            );
                        }
                    });
            });

        if !batch.error.is_empty() {
            ui.add(Label::new(RichText::new(&batch.error).color(colors().fail)).wrap());
        }
        if !running {
            ui.add_space(4.);
            ui.separator();
            ui.add_space(4.);
            ui.add_enabled_ui(!self.io.busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.add(secondary("Configure")).clicked() {
                        state.report = false;
                        state.notice.clear();
                    }
                    for (csv, label, ext) in
                        [(true, "Export CSV", "csv"), (false, "Export JSON", "json")]
                    {
                        if ui.add_enabled(done > 0, primary(label)).clicked() {
                            match report.export(csv) {
                                Ok(bytes) => {
                                    let name = format!(
                                        "ReqKit-Runner-{}.{ext}",
                                        rustman_core::time::now_millis()
                                    );
                                    self.io.output = Some((name, bytes));
                                    self.io.launch(256);
                                    state.notice = "Choose save location…".into();
                                }
                                Err(e) => state.notice = e,
                            }
                        }
                    }
                });
            });
        }
    }

    fn runner_setup_view(&mut self, ui: &mut Ui, ctx: &Context, size: Vec2, modal_w: f32) {
        let compact = is_phone(size) || modal_w < 480.;
        let state = &mut self.runner;
        let env = self.lib.active_env();
        let env_name = env.map(|e| e.name.as_str()).unwrap_or("No environment");

        ui.horizontal_wrapped(|ui| {
            ui.strong(&state.collection);
            ui.label("·");
            ui.colored_label(colors().dim, env_name);
            if state.batch.report.planned > 0 && ui.button("Last report").clicked() {
                state.report = true;
                state.failed_only = false;
                state.notice.clear();
            }
        });
        ui.add(
            Label::new(
                RichText::new(
                    "Saved versions run in list order. Review targets and methods before starting.",
                )
                .color(colors().dim),
            )
            .wrap(),
        );

        if compact {
            ui.horizontal(|ui| {
                ui.strong("Iterations");
                if ui
                    .add_sized([34., 32.], Button::new("−").corner_radius(7))
                    .clicked()
                {
                    state.iterations = state.iterations.saturating_sub(1).max(1);
                }
                if ui
                    .add_sized([34., 32.], Button::new("+").corner_radius(7))
                    .clicked()
                {
                    state.iterations = (state.iterations + 1).min(100);
                }
            });
            modern_slider(ui, &mut state.iterations, 1..=100, "×", true);

            ui.strong("Delay between requests");
            modern_slider(ui, &mut state.delay, 0..=60000, " ms", true);
        } else {
            ui.columns(2, |cols| {
                cols[0].horizontal(|ui| {
                    ui.strong("Iterations");
                    if ui
                        .add_sized([34., 32.], Button::new("−").corner_radius(7))
                        .clicked()
                    {
                        state.iterations = state.iterations.saturating_sub(1).max(1);
                    }
                    if ui
                        .add_sized([34., 32.], Button::new("+").corner_radius(7))
                        .clicked()
                    {
                        state.iterations = (state.iterations + 1).min(100);
                    }
                });
                modern_slider(&mut cols[0], &mut state.iterations, 1..=100, "×", true);

                cols[1].strong("Delay between requests");
                modern_slider(&mut cols[1], &mut state.delay, 0..=60000, " ms", true);
            });
        }

        ui.horizontal_wrapped(|ui| {
            for (title, value) in [("Select all", true), ("Clear", false)] {
                if ui.button(title).clicked() {
                    for entry in &mut state.entries {
                        entry.selected = value && entry.valid;
                    }
                    state.approved = false;
                }
            }
            ui.colored_label(colors().dim, "HTTP / HTTPS / gRPC Unary");
        });

        let selected = state.entries.iter().filter(|r| r.selected).count();
        let scripted = state
            .entries
            .iter()
            .any(|r| r.selected && runner::has_scripts(&r.req));
        let extra = if scripted { 48. } else { 0. }
            + if self.settings.enabled { 30. } else { 0. }
            + if compact { 66. } else { 0. };
        let height = (size.y - 455. - extra).clamp(110., 340.);

        ScrollArea::vertical()
            .id_salt("plan")
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, 50., state.entries.len(), |ui, range| {
                ui.set_max_width(modal_w);
                let row_w = ui.available_width().min(modal_w).max(180.);
                for i in range {
                    let e = &mut state.entries[i];
                    if runner_entry_row(
                        ui,
                        row_w,
                        e.selected,
                        e.valid,
                        method_label(&e.req),
                        request_badge_color(&e.req),
                        &e.title,
                        &e.subtitle,
                    ) {
                        e.selected = !e.selected;
                        state.approved = false;
                    }
                }
            });

        if state.entries.is_empty() {
            ui.colored_label(colors().dim, "This collection has no requests yet.");
        }
        if scripted {
            ui.checkbox(
                &mut state.approved,
                "I have reviewed and allow scripts for the selected requests",
            );
        }
        if self.settings.enabled {
            ui.colored_label(colors().accent, "Global scripts enabled");
        }
        let total = selected * state.iterations as usize;
        ui.add_space(4.);
        ui.separator();
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let summary = format!("{selected} req × {} = {total} runs", state.iterations);
            let label_w = (modal_w - 104.).max(90.);
            ui.add_sized(
                [label_w, 40.],
                Label::new(
                    RichText::new(if total > 10000 {
                        format!("{summary} · Max 10,000")
                    } else {
                        summary
                    })
                    .color(if total > 10000 {
                        colors().fail
                    } else {
                        colors().text
                    }),
                )
                .truncate(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        total > 0 && total <= 10000 && (!scripted || state.approved),
                        primary("Start"),
                    )
                    .clicked()
                {
                    let plan = Plan {
                        workspace_dir: self.lib.dir.clone(),
                        collection: state.collection.clone(),
                        requests: state
                            .entries
                            .iter()
                            .filter(|e| e.selected)
                            .map(|e| e.req.clone())
                            .collect(),
                        iterations: state.iterations,
                        delay_ms: state.delay,
                        approved: state.approved,
                    };
                    match state.batch.start(plan, env, &self.settings) {
                        Ok(()) => {
                            state.report = true;
                            state.failed_only = false;
                            state.notice.clear();
                            ctx.request_repaint();
                        }
                        Err(e) => state.notice = e,
                    }
                }
            });
        });
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub(super) fn report_status(&mut self, code: i32, text: String) {
        self.runner.notice = match code {
            23 => "Report saved.".into(),
            24 => "Export cancelled.".into(),
            _ => text,
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn runner_entry_row(
    ui: &mut Ui,
    width: f32,
    selected: bool,
    valid: bool,
    method: &str,
    badge_color: Color32,
    title: &str,
    subtitle: &str,
) -> bool {
    let row_h = 50.;
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, row_h),
        if valid { Sense::click() } else { Sense::hover() },
    );
    let response = if valid {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };

    if ui.is_rect_visible(rect) {
        let c = colors();
        let painter = ui.painter_at(rect);

        if valid && response.hovered() {
            let fill = c
                .panel
                .lerp_to_gamma(c.accent, if c.light { 0.06 } else { 0.10 });
            painter.rect_filled(rect, 7., fill);
        }

        let box_size = 20.;
        let box_rect = Rect::from_min_size(
            pos2(rect.left() + 4., rect.center().y - box_size / 2.),
            vec2(box_size, box_size),
        );
        let box_fill = if !valid {
            c.bg.gamma_multiply(0.5)
        } else if selected {
            c.accent
        } else {
            c.bg
        };
        let box_stroke = if !valid {
            Stroke::new(1_f32, c.edge.gamma_multiply(0.5))
        } else if selected {
            Stroke::new(1_f32, c.accent)
        } else {
            Stroke::new(1.5_f32, c.edge)
        };
        painter.rect_filled(box_rect, 5., box_fill);
        painter.rect_stroke(box_rect, 5., box_stroke, StrokeKind::Inside);

        if selected && valid {
            let check = Stroke::new(2.2_f32, c.ink);
            let p1 = pos2(box_rect.left() + 4.5, box_rect.center().y + 0.5);
            let p2 = pos2(box_rect.center().x - 1.0, box_rect.bottom() - 5.0);
            let p3 = pos2(box_rect.right() - 4.5, box_rect.top() + 5.5);
            painter.line_segment([p1, p2], check);
            painter.line_segment([p2, p3], check);
        }

        let method_color = if valid {
            badge_color
        } else {
            badge_color.gamma_multiply(0.5)
        };
        let method_left = box_rect.right() + 10.;
        let method_g = ui.fonts(|f| {
            f.layout_no_wrap(method.to_owned(), FontId::proportional(11.5), method_color)
        });
        let method_col_w = method_g.size().x.max(38.);
        painter.galley(
            pos2(method_left, rect.center().y - method_g.size().y / 2.),
            method_g,
            method_color,
        );

        let text_left = method_left + method_col_w + 8.;
        let text_w = (rect.right() - 6. - text_left).max(40.);
        let title_color = if valid { c.text } else { c.dim };
        let sub_color = c.dim;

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

        let title_g = layout_line(title, 13.5, title_color);
        let sub_g = layout_line(subtitle, 11.5, sub_color);
        let title_h = title_g.size().y;
        let total_h = title_h + 2. + sub_g.size().y;
        let top = rect.center().y - total_h / 2.;
        painter.galley(pos2(text_left, top), title_g, title_color);
        painter.galley(pos2(text_left, top + title_h + 2.), sub_g, sub_color);
    }

    valid && response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runner_modal_fits_phone_with_long_urls() {
        let dir = std::env::temp_dir().join(format!("reqkit-runner-ui-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::new(&dir).unwrap();
        let col_id = app.lib.collection.id.clone();
        for (name, url) in [
            (
                "grpc bidirectional stream",
                "grpc://47.84.137.49:50051/demo.ReqKitTestService/VeryLongBidirectionalStreamMethodName",
            ),
            (
                "Set Fake Time",
                "https://absensi-staging.vinrul.my.id/api/v1/admin/testing/very-long-endpoint-path?token=abcdef123456",
            ),
            ("ws test", "wss://echo.example.org/socket/live/stream"),
        ] {
            let mut r = SavedRequest::new_in(col_id.clone(), name.into());
            r.url = url.into();
            app.lib.save(r).unwrap();
        }
        app.item_id = col_id;
        app.open_runner();

        let ctx = Context::default();
        widgets::configure(&ctx);

        for screen_size in [vec2(360., 780.), vec2(390., 844.), vec2(412., 915.), vec2(1280., 800.)]
        {
            let expected_inner_w = modal_width(screen_size, 870.);
            let mut modal_rect = Rect::NOTHING;

            for _ in 0..3 {
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen_size)),
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    app.runner_dialog(ctx);
                    if let Some(rect) = ctx.memory(|m| m.area_rect(Id::new("runner"))) {
                        modal_rect = rect;
                    }
                });
            }

            assert!(
                modal_rect.left() >= 8.0 && modal_rect.right() <= screen_size.x - 8.0,
                "runner modal overflowed {screen_size:?}: {modal_rect:?}"
            );
            assert!(
                modal_rect.width() <= expected_inner_w + 42.0,
                "runner modal inflated on {screen_size:?}: actual={}, expected_inner={expected_inner_w}",
                modal_rect.width()
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
