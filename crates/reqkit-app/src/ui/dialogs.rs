use super::*;

impl App {
    pub(super) fn methods(&mut self, ctx: &Context) {
        let mut close = false;
        let modal = Modal::new(Id::new("methods")).show(ctx, |ui| {
            let w = modal_width(ctx.screen_rect().size(), 440.);
            ui.set_width(w);
            ui.set_max_width(w);
            if modal_header(ui, "Metode HTTP", true) {
                close = true;
            }
            let current = &mut self.tabs[self.active].req.method;
            let cell_w = ((ui.available_width() - 16.) / 3.).max(72.);
            for row in HttpMethod::all().chunks(3) {
                ui.horizontal(|ui| {
                    for m in row {
                        let button =
                            Button::new(RichText::new(m.as_str()).strong().color(method_color(m)))
                                .selected(current == m)
                                .corner_radius(8);
                        if ui.add_sized([cell_w, 48.], button).clicked() {
                            *current = m.clone();
                            close = true;
                        }
                    }
                });
            }
            modal_footer(ui, |ui| {
                if ui.add(secondary("Tutup")).clicked() {
                    close = true;
                }
            });
        });
        if close || modal.backdrop_response.clicked() {
            self.dialog = 0;
        }
    }

    pub(super) fn manage(&mut self, ctx: &Context) {
        let collection = matches!(self.dialog, 6 | 8);
        let rename = self.dialog >= 8;
        let kind = if collection { "koleksi" } else { "permintaan" };
        let mut cancel = false;

        let modal = Modal::new(Id::new(("manage", self.dialog))).show(ctx, |ui| {
            let width = modal_width(ctx.screen_rect().size(), 440.);
            ui.set_width(width);
            ui.set_max_width(width);
            if rename {
                if modal_header(ui, &format!("Ubah nama {kind}"), true) {
                    cancel = true;
                }
                edit(ui, &mut self.new_name, "Nama baru");
                if !self.name_error.is_empty() {
                    ui.colored_label(colors().fail, &self.name_error);
                }
                modal_footer(ui, |ui| {
                    if ui.add(primary("Simpan")).clicked() {
                        let name = self.new_name.trim();
                        let result = if collection {
                            self.lib.rename_collection(&self.item_id, name)
                        } else {
                            self.lib.rename_request(&self.item_id, name)
                        };
                        match result {
                            Ok(()) => {
                                if !collection {
                                    for d in &mut self.tabs {
                                        if d.req.id == self.item_id {
                                            d.req.name = name.into();
                                        }
                                    }
                                }
                                self.search.clear();
                                self.msg = format!("Nama {kind} diubah menjadi {name}");
                                self.dialog = self.previous;
                            }
                            Err(e) => self.name_error = e,
                        }
                    }
                    if ui.add(secondary("Batal")).clicked() {
                        cancel = true;
                    }
                });
            } else {
                if modal_header(ui, &format!("Kelola {kind}"), true) {
                    cancel = true;
                }
                ui.add(Label::new(RichText::new(&self.new_name).color(colors().dim)).truncate());
                ui.add_space(4.);
                ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 220.).max(150.))
                    .show(ui, |ui| {
                        let full = ui.available_width();
                        if collection {
                            if ui
                                .add_sized([full, 44.], primary("+ Permintaan baru"))
                                .clicked()
                            {
                                self.start_placement(Mode::New);
                            }
                            if ui
                                .add_sized([full, 44.], Button::new("Collection Runner"))
                                .clicked()
                            {
                                self.open_runner();
                            }
                        } else {
                            if let Some((pos, total)) = self.lib.request_position(&self.item_id)
                                && total > 1
                            {
                                let id = self.item_id.clone();
                                let half = ((full - 8.) / 2.).max(120.);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            pos > 0,
                                            Button::new("↑ Naikkan").min_size(vec2(half, 44.)),
                                        )
                                        .clicked()
                                    {
                                        self.reorder_request(&id, true);
                                    }
                                    if ui
                                        .add_enabled(
                                            pos + 1 < total,
                                            Button::new("↓ Turunkan").min_size(vec2(half, 44.)),
                                        )
                                        .clicked()
                                    {
                                        self.reorder_request(&id, false);
                                    }
                                });
                            }
                            if ui
                                .add_sized([full, 44.], Button::new("Pindahkan ke…"))
                                .clicked()
                            {
                                self.start_placement(Mode::Move);
                            }
                            if ui
                                .add_sized([full, 44.], Button::new("Salin ke…"))
                                .clicked()
                            {
                                self.start_placement(Mode::Copy);
                            }
                        }
                        if ui
                            .add_sized([full, 44.], Button::new("Ubah nama"))
                            .clicked()
                        {
                            self.dialog += 2;
                        }
                        let label = if collection {
                            "Duplikat beserta semua permintaan"
                        } else {
                            "Duplikat permintaan"
                        };
                        if ui.add_sized([full, 44.], Button::new(label)).clicked() {
                            let result = if collection {
                                self.lib.duplicate_collection(&self.item_id)
                            } else {
                                self.lib.duplicate_request(&self.item_id)
                            };
                            match result {
                                Ok(name) => {
                                    self.search.clear();
                                    self.msg = format!("{name} dibuat");
                                    self.dialog = self.previous;
                                }
                                Err(e) => self.name_error = e,
                            }
                        }
                        if collection {
                            if ui.add_sized([full, 44.], Button::new("+ Folder")).clicked() {
                                self.ws.parent = self.item_id.clone();
                                self.new_name.clear();
                                self.dialog = 17;
                                if let Some(c) =
                                    self.lib.collections.iter().find(|c| c.id == self.item_id)
                                {
                                    self.lib.collection = c.clone();
                                }
                            }
                            ui.add_space(4.);
                            if ui.add_sized([full, 44.], danger("Hapus koleksi")).clicked() {
                                self.dialog = 16;
                            }
                        } else {
                            ui.add_space(4.);
                            if ui
                                .add_sized([full, 44.], danger("Hapus permintaan"))
                                .clicked()
                            {
                                self.dialog = 4;
                            }
                        }
                    });
                if !self.name_error.is_empty() {
                    ui.colored_label(colors().fail, &self.name_error);
                }
                modal_footer(ui, |ui| {
                    if ui.add(secondary("Tutup")).clicked() {
                        cancel = true;
                    }
                });
            }
        });
        if cancel || modal.backdrop_response.clicked() {
            self.dialog = self.previous;
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &Context) {
        if self.dialog == 34 {
            return;
        }
        if self.dialog == 33 {
            return self.runner_dialog(ctx);
        }
        if self.dialog == 32 {
            return self.placement_dialog(ctx);
        }
        if self.dialog == 31 {
            return self.commands_dialog(ctx);
        }
        if self.dialog == 30 {
            return self.preferences_dialog(ctx);
        }
        if self.dialog == 2 {
            return self.transfer_dialog(ctx);
        }
        if self.dialog >= 11 {
            return self.workspace_dialog(ctx);
        }
        if self.dialog == 10 {
            return self.methods(ctx);
        }
        if (6..=9).contains(&self.dialog) {
            return self.manage(ctx);
        }
        if self.dialog == 0 {
            return;
        }

        let which = self.dialog;
        let w = modal_width(ctx.screen_rect().size(), 540.);
        let title = match which {
            1 => "Simpan permintaan",
            3 => "Koleksi",
            5 => "Buat koleksi",
            _ => "Hapus permintaan?",
        };
        let mut cancel = false;

        let modal = Modal::new(Id::new(("modal", which))).show(ctx, |ui| {
            ui.set_width(w);
            ui.set_max_width(w);
            if modal_header(ui, title, true) {
                cancel = true;
            }
            match which {
                1 => {
                    ui.strong("Koleksi tujuan");
                    ui.horizontal(|ui| {
                        let name = self
                            .lib
                            .collections
                            .iter()
                            .find(|c| c.id == self.target)
                            .map(|c| c.name.as_str())
                            .unwrap_or_default();
                        ComboBox::from_id_salt("save_to")
                            .width((ui.available_width() - 122.).max(140.))
                            .selected_text(name)
                            .show_ui(ui, |ui| {
                                for c in &self.lib.collections {
                                    ui.selectable_value(&mut self.target, c.id.clone(), &c.name);
                                }
                            });
                        if ui.button("+ Koleksi").clicked() {
                            self.new_collection();
                        }
                    });
                    let folders = self.lib.folders(&self.target);
                    if !folders
                        .iter()
                        .any(|(id, _)| Some(id) == self.ws.group.as_ref())
                    {
                        self.ws.group = None;
                    }
                    if !folders.is_empty() {
                        ui.strong("Folder tujuan");
                        let label = folders
                            .iter()
                            .find(|(id, _)| Some(id) == self.ws.group.as_ref())
                            .map(|(_, s)| s.as_str())
                            .unwrap_or("Tanpa folder");
                        ComboBox::from_id_salt("save_folder")
                            .width(ui.available_width() - 8.)
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.ws.group, None, "Tanpa folder");
                                for (id, path) in folders {
                                    ui.selectable_value(&mut self.ws.group, Some(id), path);
                                }
                            });
                    }
                    ui.strong("Nama permintaan");
                    let d = &mut self.tabs[self.active];
                    edit(ui, &mut d.req.name, "Nama permintaan");
                    ui.colored_label(
                        colors().dim,
                        "SQLite lokal tanpa enkripsi. Periksa URL, parameter, header dan body. Kredensial umum disaring.",
                    );
                    modal_footer(ui, |ui| {
                        if ui.add(primary("Simpan")).clicked() {
                            match d.prepare().and_then(|mut r| {
                                r.collection_id = self.target.clone();
                                r.group_id = self.ws.group.clone();
                                self.lib
                                    .save_draft(r, Some(&d.files), d.grpc.schema.as_ref())
                            }) {
                                Ok(()) => {
                                    d.req.collection_id = self.target.clone();
                                    d.req.group_id = self.ws.group.clone();
                                    if let Some(saved) =
                                        self.lib.requests.iter().find(|r| r.id == d.req.id)
                                    {
                                        d.req.name = saved.name.clone();
                                        d.req.sort_order = saved.sort_order;
                                    }
                                    if let Some(id) = &self.ws.group {
                                        self.ws.folded.remove(id);
                                    }
                                    if let Some(c) =
                                        self.lib.collections.iter().find(|c| c.id == self.target)
                                    {
                                        self.lib.collection = c.clone();
                                    }
                                    self.search.clear();
                                    self.msg = format!("Tersimpan di {}", self.lib.collection.name);
                                    self.dialog = 0;
                                }
                                Err(e) => {
                                    self.msg = e;
                                    self.dialog = 0;
                                }
                            }
                        }
                        if ui.add(secondary("Batal")).clicked() {
                            cancel = true;
                        }
                    });
                }
                3 => {
                    self.library(ui);
                    modal_footer(ui, |ui| {
                        if ui.add(secondary("Tutup")).clicked() {
                            cancel = true;
                        }
                    });
                }
                5 => {
                    ui.strong("Nama koleksi");
                    edit(ui, &mut self.new_name, "Masukkan nama koleksi");
                    if !self.name_error.is_empty() {
                        ui.colored_label(colors().fail, &self.name_error);
                    }
                    modal_footer(ui, |ui| {
                        if ui.add(primary("Buat koleksi")).clicked() {
                            match self.lib.create(&self.new_name) {
                                Ok(()) => {
                                    self.target = self.lib.collection.id.clone();
                                    self.search.clear();
                                    self.dialog = self.previous;
                                    self.msg =
                                        format!("Koleksi {} dibuat", self.lib.collection.name);
                                }
                                Err(e) => self.name_error = e,
                            }
                        }
                        if ui.add(secondary("Batal")).clicked() {
                            cancel = true;
                        }
                    });
                }
                _ => {
                    ui.label(format!(
                        "Permintaan “{}” akan dihapus dari koleksi. Tab terbuka tetap bisa disimpan ulang jika diperlukan.",
                        self.new_name
                    ));
                    modal_footer(ui, |ui| {
                        if ui.add(danger("Hapus")).clicked() {
                            self.msg = self.lib.remove(&self.item_id).err().unwrap_or_default();
                            self.dialog = 0;
                        }
                        if ui.add(secondary("Batal")).clicked() {
                            cancel = true;
                        }
                    });
                }
            }
        });

        if cancel || modal.backdrop_response.clicked() {
            self.dialog = if which == 5 { self.previous } else { 0 };
            self.transfer.clear();
        }
    }
}
