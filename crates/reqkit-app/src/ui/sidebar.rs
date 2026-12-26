use super::*;

impl App {
    pub(super) fn new_collection(&mut self) {
        self.previous = self.dialog;
        self.new_name.clear();
        self.name_error.clear();
        self.dialog = 5;
    }

    pub(super) fn library(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("+ Koleksi").clicked() {
                self.new_collection();
            }
            let reorder_label = if self.reordering {
                "✓ Selesai"
            } else {
                "↕ Urutkan"
            };
            if ui
                .add(Button::new(reorder_label).selected(self.reordering))
                .clicked()
            {
                self.reordering = !self.reordering;
            }
        });
        if self.reordering {
            ui.label(
                RichText::new("Gunakan ↑ / ↓ untuk mengatur urutan koleksi & Runner.")
                    .color(colors().dim)
                    .size(12.),
            );
        }
        edit(ui, &mut self.search, "Cari permintaan");
        let needle = self.search.to_lowercase();
        let mut open = None;
        let mut menu = None;
        let mut folder_menu = None;
        let mut reorder = None;
        ScrollArea::vertical()
            .id_salt("rows")
            .max_height((ui.available_height() - 56.).max(90.))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());

                for c in &self.lib.collections {
                    let selected = self.lib.collection.id == c.id;
                    let rows = self.lib.requests.iter().filter(|r| r.collection_id == c.id);
                    let count = rows.clone().count();
                    let title = format!(
                        "{}  {}  ({count})",
                        if selected { "−" } else { "+" },
                        c.name
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [ui.available_width() - 49., 42.],
                                Button::new(title).selected(selected).truncate(),
                            )
                            .clicked()
                        {
                            self.lib.collection = c.clone();
                        }
                        if ui.add_sized([42., 42.], Button::new("…")).clicked() {
                            menu = Some((true, c.id.clone(), c.name.clone()));
                        }
                    });
                    if !selected && needle.is_empty() {
                        continue;
                    }
                    if count == 0 && needle.is_empty() {
                        ui.colored_label(colors().dim, "Belum ada permintaan");
                    }

                    let folders = self.lib.folders(&c.id);
                    let mut sections = vec![(None, String::new())];
                    sections.extend(folders.into_iter().map(|(id, name)| (Some(id), name)));
                    for (group, path) in sections {
                        if let Some(id) = &group {
                            let folded = self.ws.folded.contains(id);
                            ui.horizontal(|ui| {
                                ui.add_space(6.);
                                let label = format!("{}  {}", if folded { "+" } else { "−" }, path);
                                if ui
                                    .add_sized(
                                        [ui.available_width() - 49., 40.],
                                        Button::new(RichText::new(label).color(colors().accent))
                                            .truncate(),
                                    )
                                    .clicked()
                                {
                                    if folded {
                                        self.ws.folded.remove(id);
                                    } else {
                                        self.ws.folded.insert(id.clone());
                                    }
                                }
                                if ui.add_sized([42., 40.], Button::new("…")).clicked() {
                                    folder_menu = Some(id.clone());
                                }
                            });
                            if folded && needle.is_empty() {
                                continue;
                            }
                        }
                        let group_rows: Vec<_> =
                            rows.clone().filter(|r| r.group_id == group).collect();
                        let group_len = group_rows.len();
                        let show_arrows = self.reordering && needle.is_empty();
                        ui.indent((&c.id, &group), |ui| {
                            for (idx, r) in group_rows.into_iter().enumerate() {
                                if !format!("{} {} {}", method_label(r), r.name, r.url)
                                    .to_lowercase()
                                    .contains(&needle)
                                {
                                    continue;
                                }
                                ui.horizontal(|ui| {
                                    let name = if r.name.is_empty() { &r.url } else { &r.name };
                                    let button = Button::new(
                                        RichText::new(format!("{}  {}", method_label(r), name))
                                            .size(13.)
                                            .color(method_color(&r.method)),
                                    )
                                    .truncate()
                                    .frame(false);
                                    let reserve = if show_arrows { 89. } else { 49. };
                                    if ui
                                        .add_sized(
                                            [(ui.available_width() - reserve).max(60.), 42.],
                                            button,
                                        )
                                        .clicked()
                                    {
                                        open = Some(r.clone());
                                    }
                                    if show_arrows {
                                        if ui
                                            .add_enabled(
                                                idx > 0,
                                                Button::new("↑").min_size(vec2(38., 42.)),
                                            )
                                            .clicked()
                                        {
                                            reorder = Some((r.id.clone(), true));
                                        }
                                        if ui
                                            .add_enabled(
                                                idx + 1 < group_len,
                                                Button::new("↓").min_size(vec2(38., 42.)),
                                            )
                                            .clicked()
                                        {
                                            reorder = Some((r.id.clone(), false));
                                        }
                                    } else if ui.add_sized([42., 42.], Button::new("…")).clicked()
                                    {
                                        menu = Some((false, r.id.clone(), name.clone()));
                                    }
                                });
                            }
                        });
                    }
                }
            });
        ui.add_space(6.);
        if ui.button("Impor / Ekspor").clicked() {
            self.dialog = 2;
            self.transfer.clear();
        }
        if let Some((id, up)) = reorder {
            self.reorder_request(&id, up);
        }
        if let Some(id) = folder_menu
            && let Some(g) = self.lib.groups.iter().find(|g| g.id == id)
        {
            self.previous = self.dialog;
            self.item_id = id;
            self.ws.parent = g.parent_id.clone();
            self.new_name = g.name.clone();
            self.name_error.clear();
            self.dialog = 19;
        }
        if let Some((collection, id, name)) = menu {
            self.previous = self.dialog;
            self.dialog = if collection { 6 } else { 7 };
            self.item_id = id;
            self.new_name = name;
            self.name_error.clear();
        }
        if let Some(r) = open {
            self.open(r);
            if self.dialog == 3 {
                self.dialog = 0;
            }
        }
    }
}
