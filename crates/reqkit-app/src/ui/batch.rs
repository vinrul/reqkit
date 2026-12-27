use super::*;
use crate::runner::{self, Batch, Plan};

struct Entry {
    req: SavedRequest,
    label: String,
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
                    tags.push_str(" · Perlu URL HTTP(S) / gRPC Unary");
                } else if missing_files {
                    tags.push_str(" · Lampiran belum tersimpan");
                } else {
                    if has_files {
                        tags.push_str(" · Lampiran");
                    }
                    if runner::has_scripts(r) {
                        tags.push_str(" · Skrip");
                    }
                }
                let label = format!(
                    "{folder}{}{}  ·  {}",
                    r.name,
                    tags,
                    rustman_core::secrets::redact_url(&r.url)
                );
                Entry {
                    req: r.clone(),
                    label,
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
                self.runner_report_view(ui, size);
            } else {
                self.runner_setup_view(ui, ctx, size);
            }
            if !self.runner.notice.is_empty() {
                ui.colored_label(colors().dim, &self.runner.notice);
            }
        });

        if can_close && (close || modal.backdrop_response.clicked()) {
            self.dialog = 0;
            self.runner.entries.clear();
        }
    }

    fn runner_report_view(&mut self, ui: &mut Ui, size: Vec2) {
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
                "{} iterasi  ·  {} ms",
                report.iterations, report.delay_ms
            ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(colors().green, format!("Passed  {}", report.passed));
            ui.colored_label(colors().fail, format!("Failed  {}", report.failed));
            ui.checkbox(&mut state.failed_only, "Hanya gagal");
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
            "Dihentikan"
        } else {
            "Selesai"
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
            (ui.available_width() - 544.).max(120.),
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

        ScrollArea::horizontal().id_salt("table").show(ui, |ui| {
            ui.set_min_width(widths.iter().sum::<f32>() + 42.);
            paint(
                ui,
                [
                    "Hasil",
                    "Iterasi",
                    "Request",
                    "Status",
                    "Durasi",
                    "Tes lulus",
                    "Catatan",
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
            ui.colored_label(colors().fail, &batch.error);
        }
        if !running {
            ui.add_space(4.);
            ui.separator();
            ui.add_space(4.);
            ui.add_enabled_ui(!self.io.busy, |ui| {
                ui.horizontal(|ui| {
                    if ui.add(secondary("Atur ulang")).clicked() {
                        state.report = false;
                        state.notice.clear();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for (csv, label, ext) in
                            [(true, "Ekspor CSV", "csv"), (false, "Ekspor JSON", "json")]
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
                                        state.notice = "Pilih lokasi penyimpanan…".into();
                                    }
                                    Err(e) => state.notice = e,
                                }
                            }
                        }
                    });
                });
            });
        }
    }

    fn runner_setup_view(&mut self, ui: &mut Ui, ctx: &Context, size: Vec2) {
        let state = &mut self.runner;
        let env = self.lib.active_env();
        let env_name = env.map(|e| e.name.as_str()).unwrap_or("Tanpa environment");

        ui.horizontal_wrapped(|ui| {
            ui.strong(&state.collection);
            ui.label("·");
            ui.colored_label(colors().dim, env_name);
            if state.batch.report.planned > 0 && ui.button("Laporan terakhir").clicked() {
                state.report = true;
                state.failed_only = false;
                state.notice.clear();
            }
        });
        ui.colored_label(
            colors().dim,
            "Versi tersimpan dijalankan sesuai urutan daftar. Periksa tujuan dan metode sebelum mulai.",
        );

        ui.columns(2, |cols| {
            cols[0].horizontal(|ui| {
                ui.strong("Iterasi");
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

            cols[1].strong("Jeda antar-request");
            modern_slider(&mut cols[1], &mut state.delay, 0..=60000, " ms", true);
        });

        ui.horizontal_wrapped(|ui| {
            for (title, value) in [("Pilih semua", true), ("Kosongkan", false)] {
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
        let extra = if scripted { 48. } else { 0. } + if self.settings.enabled { 30. } else { 0. };
        let height = (size.y - 455. - extra).clamp(82., 340.);

        ScrollArea::vertical()
            .id_salt("plan")
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, 42., state.entries.len(), |ui, range| {
                for i in range {
                    let e = &mut state.entries[i];
                    ui.horizontal(|ui| {
                        let r = ui.add_enabled(
                            e.valid,
                            Checkbox::new(
                                &mut e.selected,
                                RichText::new(method_label(&e.req))
                                    .color(request_badge_color(&e.req)),
                            ),
                        );
                        if r.changed() {
                            state.approved = false;
                        }
                        let clicked = ui
                            .add_sized(
                                [ui.available_width(), 42.],
                                Button::new(&e.label)
                                    .truncate()
                                    .frame(false)
                                    .wrap_mode(TextWrapMode::Truncate),
                            )
                            .clicked();
                        if clicked && e.valid {
                            e.selected = !e.selected;
                            state.approved = false;
                        }
                    });
                }
            });

        if state.entries.is_empty() {
            ui.colored_label(colors().dim, "Koleksi belum berisi permintaan.");
        }
        if scripted {
            ui.checkbox(
                &mut state.approved,
                "Saya sudah meninjau dan mengizinkan skrip request terpilih",
            );
        }
        if self.settings.enabled {
            ui.colored_label(colors().accent, "Skrip global aktif");
        }
        let total = selected * state.iterations as usize;
        ui.add_space(4.);
        ui.separator();
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.label(format!(
                "{selected} request × {} = {total} eksekusi",
                state.iterations
            ));
            if total > 10000 {
                ui.colored_label(colors().fail, "Maksimal 10.000 eksekusi");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        total > 0 && total <= 10000 && (!scripted || state.approved),
                        primary("Mulai"),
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
            23 => "Laporan tersimpan.".into(),
            24 => "Ekspor dibatalkan.".into(),
            _ => text,
        };
    }
}
