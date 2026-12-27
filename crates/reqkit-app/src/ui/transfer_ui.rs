use super::*;
use crate::transfer;
use rustman_formats::import::{PastedCommand, classify_pasted_command};

impl App {
    fn target_collection(&mut self, ui: &mut Ui) {
        ui.strong("Koleksi");
        ComboBox::from_id_salt("transfer_target")
            .width(ui.available_width() - 10.)
            .selected_text(&self.lib.collection.name)
            .show_ui(ui, |ui| {
                for c in &self.lib.collections {
                    if ui
                        .selectable_label(c.id == self.lib.collection.id, &c.name)
                        .clicked()
                    {
                        self.lib.collection = c.clone();
                    }
                }
            });
    }

    fn close_transfer(&mut self) {
        self.dialog = 0;
        self.transfer.clear();
        self.io = Default::default();
    }

    fn preview_import(&mut self, ui: &mut Ui) {
        let (label, out) = self.io.preview.as_ref().unwrap();
        let format = out
            .collections
            .first()
            .and_then(|c| c.collection.source.as_ref())
            .filter(|_| *label == "URL")
            .map(|s| s.format.as_str())
            .unwrap_or(label);
        ui.strong(format!("Pratinjau · {format}"));
        ScrollArea::vertical()
            .id_salt("preview")
            .max_height(152.)
            .show(ui, |ui| {
                for tree in &out.collections {
                    ui.label(format!(
                        "{}   ·   {} folder   ·   {} permintaan",
                        tree.collection.name,
                        tree.all_groups().len(),
                        tree.all_requests().len()
                    ));
                }
                for note in &out.warnings {
                    ui.colored_label(colors().orange, note);
                }
            });
        if !out.environments.is_empty() {
            ui.checkbox(
                &mut self.io.envs,
                format!(
                    "Impor {} environment sebagai nonaktif",
                    out.environments.len()
                ),
            );
            ui.colored_label(
                colors().dim,
                "Nilai environment disimpan tanpa enkripsi. Periksa sumbernya.",
            );
        }
        ui.separator();
        ui.radio_value(
            &mut self.io.merge,
            false,
            "Koleksi baru · nama yang sama diberi nomor",
        );
        ui.radio_value(&mut self.io.merge, true, "Tambahkan ke koleksi yang ada");
        if self.io.merge {
            self.target_collection(ui);
        }
        ui.colored_label(
            colors().dim,
            "Data lama tidak ditimpa. Kredensial umum disaring dan file perlu dipilih ulang.",
        );
        modal_footer(ui, |ui| {
            if ui.add(primary("Impor sekarang")).clicked() {
                let out = &self.io.preview.as_ref().unwrap().1;
                match self.lib.apply_import(out, self.io.merge, self.io.envs) {
                    Ok(n) => {
                        self.search.clear();
                        self.msg = format!("{n} permintaan diimpor · {}", self.lib.collection.name);
                        self.close_transfer();
                    }
                    Err(e) => self.io.error = e,
                }
            }
            if ui.add(secondary("Kembali")).clicked() {
                self.io.preview = None;
                self.io.error.clear();
            }
        });
    }

    fn import_text(&mut self, ui: &mut Ui) {
        ui.colored_label(
            colors().dim,
            "Postman v2, Rustman JSON, OpenAPI 3, Swagger 2, Bruno dan HTTPie",
        );
        ui.horizontal_wrapped(|ui| {
            if ui.add(primary("Pilih file")).clicked() {
                self.io.launch(64);
            }
            if ui.add(secondary("Folder Bruno")).clicked() {
                self.io.launch(128);
            }
        });
        ui.separator();
        ui.label("Atau tempel koleksi, cURL atau perintah HTTPie");
        area(
            ui,
            &mut self.transfer,
            "Teks koleksi atau perintah",
            (ui.ctx().screen_rect().height() - 400.).clamp(80., 175.),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.add(secondary("Tempel")).clicked() {
                self.read_clipboard = true;
            }
            if ui.add(secondary("Buka cURL / HTTPie")).clicked() {
                let text = self.transfer.trim();
                if matches!(classify_pasted_command(text), PastedCommand::Other) {
                    self.io.error = "Masukkan perintah cURL atau HTTPie.".into();
                } else if self.tabs.len() >= 8 {
                    self.io.error = "Tutup satu tab dulu.".into();
                } else {
                    match Draft::curl(text, self.lib.collection.id.clone()) {
                        Ok(d) => {
                            self.add(d);
                            self.close_transfer();
                        }
                        Err(e) => self.io.error = e,
                    }
                }
            }
            if ui.add(primary("Baca koleksi")).clicked() {
                let text = self.transfer.clone();
                self.io.start(move || transfer::parse(&text));
            }
        });
    }

    fn import_url(&mut self, ui: &mut Ui) {
        ui.strong("URL dokumen JSON, YAML atau .bru");
        edit(ui, &mut self.io.url, "https://example.org/openapi.json");
        ui.colored_label(
            colors().dim,
            format!(
                "Environment aktif · {}",
                self.lib
                    .active_env()
                    .map_or("Tidak ada", |e| e.name.as_str())
            ),
        );
        let response = ui.add(
            TextEdit::singleline(&mut self.io.header)
                .password(true)
                .hint_text("Header opsional · Authorization: Bearer {{token}}")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(12, 10)),
        );
        field(
            &response,
            &mut self.io.header,
            "Header opsional",
            false,
            true,
        );
        ui.colored_label(
            colors().dim,
            "Periksa alamat tujuan sebelum mengirim header. Batas dokumen 10 MiB.",
        );
        ui.horizontal(|ui| {
            if ui.add(secondary("Tempel URL")).clicked() {
                self.read_clipboard = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(primary("Ambil dokumen")).clicked() {
                    let url = self.io.url.trim().to_owned();
                    let header = self.io.header.clone();
                    let env = self.lib.active_env().cloned();
                    let network = self.settings.network;
                    self.io
                        .start(move || transfer::fetch_with(url, header, env, network));
                }
            });
        });
    }

    fn generate(&self) -> Result<(String, String), String> {
        let base: String = self
            .lib
            .collection
            .name
            .chars()
            .take(70)
            .map(|c| {
                if c.is_alphanumeric() || " -_".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let data = match self.io.format {
            0 => (format!("{base}.postman_collection.json"), self.lib.export()),
            1 => (format!("{base}.rustman.json"), self.lib.native_file(false)),
            2 => ("ReqKit-collections.json".into(), self.lib.native_file(true)),
            _ => {
                let r = crate::workspace::sanitized(&self.tabs[self.active].prepare()?);
                (
                    "ReqKit-curl.txt".into(),
                    rustman_formats::curl::export(&r.resolve(None))?,
                )
            }
        };
        Ok(data)
    }

    fn export_ui(&mut self, ui: &mut Ui) {
        ui.strong("Format ekspor");
        for (i, label) in [
            "Postman v2.1 · satu koleksi",
            "Rustman JSON · satu koleksi",
            "Rustman JSON · semua koleksi",
            "cURL · tab aktif",
        ]
        .iter()
        .enumerate()
        {
            ui.radio_value(&mut self.io.format, i, *label);
        }
        if self.io.format < 2 {
            self.target_collection(ui);
        }
        ui.colored_label(
            colors().dim,
            "Kredensial umum disaring. Periksa URL, parameter dan body sebelum berbagi. File lampiran dan environment tidak disertakan.",
        );
        ui.horizontal(|ui| {
            let copy = ui.add(secondary("Salin")).clicked();
            let mut save = false;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save = ui.add(primary("Simpan file")).clicked();
            });
            if save || copy {
                match self.generate() {
                    Ok((name, text)) if save => {
                        self.io.output = Some((name, text.into_bytes()));
                        self.io.launch(256);
                    }
                    Ok((_, text)) if text.len() <= 128 * 1024 => {
                        ui.ctx().copy_text(text);
                        self.msg = "Ekspor disalin".into();
                        self.close_transfer();
                    }
                    Ok(_) => {
                        self.io.error = "Terlalu besar untuk clipboard. Gunakan Simpan file.".into()
                    }
                    Err(e) => self.io.error = e,
                }
            }
        });
    }

    pub(super) fn transfer_dialog(&mut self, ctx: &Context) {
        self.io.poll();
        let body_h = (ctx.screen_rect().height() - 175.).clamp(135., 445.);
        let can_close = !self.io.busy;
        let mut close = false;

        let modal = Modal::new(Id::new("transfer_dialog")).show(ctx, |ui| {
            let w = modal_width(ctx.screen_rect().size(), 610.);
            ui.set_width(w);
            ui.set_max_width(w);
            if modal_header(ui, "Impor / Ekspor", can_close) {
                close = true;
            }
            ScrollArea::vertical()
                .id_salt(("transfer_body", self.io.page, self.io.preview.is_some()))
                .auto_shrink([false, false])
                .max_height(body_h)
                .show(ui, |ui| {
                    if self.io.pending.is_some() || self.io.busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Memproses dokumen…");
                        });
                    } else if self.io.preview.is_some() {
                        self.preview_import(ui);
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            for (i, label) in
                                ["File / Teks", "Dari URL", "Ekspor"].iter().enumerate()
                            {
                                if tab(ui, label, self.io.page == i) {
                                    self.io.page = i;
                                    ctx.request_repaint();
                                    self.io.error.clear();
                                }
                            }
                        });
                        ui.separator();
                        match self.io.page {
                            0 => self.import_text(ui),
                            1 => self.import_url(ui),
                            _ => self.export_ui(ui),
                        }
                    }
                    if !self.io.error.is_empty() {
                        ui.colored_label(colors().fail, &self.io.error);
                    }
                });
            if self.io.preview.is_none() {
                modal_footer(ui, |ui| {
                    if ui.add_enabled(can_close, secondary("Tutup")).clicked() {
                        close = true;
                    }
                });
            }
        });

        if can_close && (close || modal.backdrop_response.clicked()) {
            self.close_transfer();
        }
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub fn document_status(&mut self, code: i32, text: String) {
        self.io.busy = false;
        self.io.output = None;
        if self.dialog == 33 {
            self.report_status(code, text);
            return;
        }
        if code == 22 {
            self.io.error = text;
        } else if code == 23 {
            self.msg = "File ekspor disimpan".into();
            self.close_transfer();
        }
    }
}
