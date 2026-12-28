use super::*;
use crate::transfer;
use rustman_formats::import::{PastedCommand, classify_pasted_command};

impl App {
    fn target_collection(&mut self, ui: &mut Ui) {
        ui.strong("Collection");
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
        ui.strong(format!("Preview · {format}"));
        ScrollArea::vertical()
            .id_salt("preview")
            .max_height(152.)
            .show(ui, |ui| {
                for tree in &out.collections {
                    ui.label(format!(
                        "{}   ·   {} folders   ·   {} requests",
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
                    "Import {} environments as inactive",
                    out.environments.len()
                ),
            );
            ui.colored_label(
                colors().dim,
                "Environment values are stored without encryption. Verify the source.",
            );
        }
        ui.separator();
        ui.radio_value(
            &mut self.io.merge,
            false,
            "New collection · duplicate names get numbered",
        );
        ui.radio_value(&mut self.io.merge, true, "Add to existing collection");
        if self.io.merge {
            self.target_collection(ui);
        }
        ui.colored_label(
            colors().dim,
            "Existing data is not overwritten. Common credentials are stripped and files must be reselected.",
        );
        modal_footer(ui, |ui| {
            if ui.add(primary("Import now")).clicked() {
                let out = &self.io.preview.as_ref().unwrap().1;
                match self.lib.apply_import(out, self.io.merge, self.io.envs) {
                    Ok(n) => {
                        self.search.clear();
                        self.msg = format!("Imported {n} requests · {}", self.lib.collection.name);
                        self.close_transfer();
                    }
                    Err(e) => self.io.error = e,
                }
            }
            if ui.add(secondary("Back")).clicked() {
                self.io.preview = None;
                self.io.error.clear();
            }
        });
    }

    fn import_text(&mut self, ui: &mut Ui) {
        ui.colored_label(
            colors().dim,
            "Postman v2, Rustman JSON, OpenAPI 3, Swagger 2, Bruno, and HTTPie",
        );
        ui.horizontal_wrapped(|ui| {
            if ui.add(primary("Choose file")).clicked() {
                self.io.launch(64);
            }
            if ui.add(secondary("Bruno folder")).clicked() {
                self.io.launch(128);
            }
        });
        ui.separator();
        ui.label("Or paste a collection, cURL, or HTTPie command");
        area(
            ui,
            &mut self.transfer,
            "Collection text or command",
            (ui.ctx().screen_rect().height() - 400.).clamp(80., 175.),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.add(secondary("Paste")).clicked() {
                self.read_clipboard = true;
            }
            if ui.add(secondary("Open cURL / HTTPie")).clicked() {
                let text = self.transfer.trim();
                if matches!(classify_pasted_command(text), PastedCommand::Other) {
                    self.io.error = "Enter a valid cURL or HTTPie command.".into();
                } else if self.tabs.len() >= 8 {
                    self.io.error = "Close a tab first.".into();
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
            if ui.add(primary("Parse collection")).clicked() {
                let text = self.transfer.clone();
                self.io.start(move || transfer::parse(&text));
            }
        });
    }

    fn import_url(&mut self, ui: &mut Ui) {
        ui.strong("Document URL (JSON, YAML, or .bru)");
        edit(ui, &mut self.io.url, "https://example.org/openapi.json");
        ui.colored_label(
            colors().dim,
            format!(
                "Active environment · {}",
                self.lib
                    .active_env()
                    .map_or("None", |e| e.name.as_str())
            ),
        );
        let response = ui.add(
            TextEdit::singleline(&mut self.io.header)
                .password(true)
                .hint_text("Optional header · Authorization: Bearer {{token}}")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(12, 10)),
        );
        field(
            &response,
            &mut self.io.header,
            "Optional header",
            false,
            true,
        );
        ui.colored_label(
            colors().dim,
            "Verify the destination URL before sending headers. Document limit is 10 MiB.",
        );
        ui.horizontal(|ui| {
            if ui.add(secondary("Paste URL")).clicked() {
                self.read_clipboard = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(primary("Fetch document")).clicked() {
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
        ui.strong("Export format");
        for (i, label) in [
            "Postman v2.1 · single collection",
            "Rustman JSON · single collection",
            "Rustman JSON · all collections",
            "cURL · active tab",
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
            "Common credentials are stripped. Review URLs, params, and body before sharing. File attachments and environments are excluded.",
        );
        ui.horizontal(|ui| {
            let copy = ui.add(secondary("Copy")).clicked();
            let mut save = false;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save = ui.add(primary("Save file")).clicked();
            });
            if save || copy {
                match self.generate() {
                    Ok((name, text)) if save => {
                        self.io.output = Some((name, text.into_bytes()));
                        self.io.launch(256);
                    }
                    Ok((_, text)) if text.len() <= 128 * 1024 => {
                        ui.ctx().copy_text(text);
                        self.msg = "Export copied".into();
                        self.close_transfer();
                    }
                    Ok(_) => {
                        self.io.error = "Too large for clipboard. Use Save file instead.".into()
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
            if modal_header(ui, "Import / Export", can_close) {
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
                            ui.label("Processing document…");
                        });
                    } else if self.io.preview.is_some() {
                        self.preview_import(ui);
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            for (i, label) in
                                ["File / Text", "From URL", "Export"].iter().enumerate()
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
                    if ui.add_enabled(can_close, secondary("Close")).clicked() {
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
            self.msg = "Export file saved".into();
            self.close_transfer();
        }
    }
}
