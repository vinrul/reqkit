use super::*;

impl App {
    pub(super) fn methods(&mut self, ctx: &Context) {
        let modal = Modal::new(Id::new("methods")).show(ctx, |ui| {
            ui.set_width(432.);
            ui.heading("Metode HTTP");
            ui.separator();
            let current = &mut self.tabs[self.active].req.method;
            for row in HttpMethod::all().chunks(3) {
                ui.horizontal(|ui| {
                    for m in row {
                        let button =
                            Button::new(RichText::new(m.as_str()).strong().color(method_color(m)))
                                .selected(current == m);
                        if ui.add_sized([138., 48.], button).clicked() {
                            *current = m.clone();
                            self.dialog = 0;
                        }
                    }
                });
            }
            if ui.button("Tutup").clicked() {
                self.dialog = 0;
            }
        });
        if modal.backdrop_response.clicked() {
            self.dialog = 0;
        }
    }

    pub(super) fn manage(&mut self, ctx: &Context) {
        let collection = matches!(self.dialog, 6 | 8);
        let rename = self.dialog >= 8;
        let kind = if collection { "koleksi" } else { "permintaan" };
        let modal = Modal::new(Id::new(("manage", self.dialog))).show(ctx, |ui| {
            ui.set_width(420.);
            if rename {
                ui.heading(format!("Ubah nama {kind}"));
                edit(ui, &mut self.new_name, "Nama baru");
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
            } else {
                ui.heading(format!("Kelola {kind}"));
                ui.add(Label::new(&self.new_name).truncate());
                ui.separator();
                ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 190.).max(150.))
                    .show(ui, |ui| {
                        if collection {
                            if ui
                                .add_sized([420., 44.], primary("+ Permintaan baru"))
                                .clicked()
                            {
                                self.start_placement(Mode::New);
                            }
                            if ui
                                .add_sized([420., 44.], Button::new("Collection Runner"))
                                .clicked()
                            {
                                self.open_runner();
                            }
                        } else {
                            if let Some((pos, total)) = self.lib.request_position(&self.item_id)
                                && total > 1
                            {
                                let id = self.item_id.clone();
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            pos > 0,
                                            Button::new("↑ Naikkan").min_size(vec2(206., 44.)),
                                        )
                                        .clicked()
                                    {
                                        self.reorder_request(&id, true);
                                    }
                                    if ui
                                        .add_enabled(
                                            pos + 1 < total,
                                            Button::new("↓ Turunkan").min_size(vec2(206., 44.)),
                                        )
                                        .clicked()
                                    {
                                        self.reorder_request(&id, false);
                                    }
                                });
                            }
                            if ui
                                .add_sized([420., 44.], Button::new("Pindahkan ke…"))
                                .clicked()
                            {
                                self.start_placement(Mode::Move);
                            }
                            if ui
                                .add_sized([420., 44.], Button::new("Salin ke…"))
                                .clicked()
                            {
                                self.start_placement(Mode::Copy);
                            }
                        }
                        if ui
                            .add_sized([420., 44.], Button::new("Ubah nama"))
                            .clicked()
                        {
                            self.dialog += 2;
                        }
                        let label = if collection {
                            "Duplikat beserta semua permintaan"
                        } else {
                            "Duplikat permintaan"
                        };
                        if ui.add_sized([420., 44.], Button::new(label)).clicked() {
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
                            if ui.add_sized([420., 44.], Button::new("+ Folder")).clicked() {
                                self.ws.parent = self.item_id.clone();
                                self.new_name.clear();
                                self.dialog = 17;
                                if let Some(c) =
                                    self.lib.collections.iter().find(|c| c.id == self.item_id)
                                {
                                    self.lib.collection = c.clone();
                                }
                            }
                            if ui
                                .add_sized(
                                    [420., 44.],
                                    Button::new(
                                        RichText::new("Hapus koleksi").color(colors().fail),
                                    ),
                                )
                                .clicked()
                            {
                                self.dialog = 16;
                            }
                        }
                        if !collection
                            && ui
                                .add_sized(
                                    [420., 44.],
                                    Button::new(
                                        RichText::new("Hapus permintaan").color(colors().fail),
                                    ),
                                )
                                .clicked()
                        {
                            self.dialog = 4;
                        }
                    });
            }
            if !self.name_error.is_empty() {
                ui.colored_label(colors().fail, &self.name_error);
            }
            if ui.button("Batal").clicked() {
                self.dialog = self.previous;
            }
        });
        if modal.backdrop_response.clicked() {
            self.dialog = self.previous;
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &Context) {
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
        let w = (ctx.screen_rect().width() - 42.).min(580.);
        let title = match self.dialog {
            1 => "Simpan permintaan",
            3 => "Koleksi",
            5 => "Buat koleksi",
            _ => "Hapus dari koleksi?",
        };
        Window::new(title)
            .id(Id::new("modal"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(w)
            .show(ctx, |ui| {
                ui.set_width(w);
                match self.dialog {
                    1 => {
                        ui.label("Koleksi tujuan");
                        ui.horizontal(|ui| {
                            let name = self
                                .lib
                                .collections
                                .iter()
                                .find(|c| c.id == self.target)
                                .map(|c| c.name.as_str())
                                .unwrap_or_default();
                            ComboBox::from_id_salt("save_to")
                                .width(w - 130.)
                                .selected_text(name)
                                .show_ui(ui, |ui| {
                                    for c in &self.lib.collections {
                                        ui.selectable_value(
                                            &mut self.target,
                                            c.id.clone(),
                                            &c.name,
                                        );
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
                            let label = folders
                                .iter()
                                .find(|(id, _)| Some(id) == self.ws.group.as_ref())
                                .map(|(_, s)| s.as_str())
                                .unwrap_or("Tanpa folder");
                            ComboBox::from_id_salt("save_folder")
                                .width(w - 10.)
                                .selected_text(label)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.ws.group, None, "Tanpa folder");
                                    for (id, path) in folders {
                                        ui.selectable_value(&mut self.ws.group, Some(id), path);
                                    }
                                });
                        }
                        let d = &mut self.tabs[self.active];
                        edit(ui, &mut d.req.name, "Nama permintaan");
                        ui.label("SQLite lokal tanpa enkripsi. Periksa URL, parameter, header dan body. Kredensial umum disaring.");
                        if ui.add(primary("Simpan")).clicked() {
                            match d.prepare().and_then(|mut r| {
                                r.collection_id = self.target.clone();
                                r.group_id = self.ws.group.clone();
                                self.lib.save(r)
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
                    }
                    3 => self.library(ui),
                    5 => {
                        edit(ui, &mut self.new_name, "Nama koleksi");
                        if !self.name_error.is_empty() {
                            ui.colored_label(colors().fail, &self.name_error);
                        }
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
                    }
                    _ => {
                        if ui
                            .button(RichText::new("Hapus").color(colors().fail))
                            .clicked()
                        {
                            self.msg = self.lib.remove(&self.item_id).err().unwrap_or_default();
                            self.dialog = 0;
                        }
                    }
                }
                if ui.button("Tutup").clicked() {
                    self.dialog = if self.dialog == 5 { self.previous } else { 0 };
                    self.transfer.clear();
                }
            });
    }
}
