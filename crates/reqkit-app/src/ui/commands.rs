use super::*;
use rustman_core::secrets::redact_url;
#[derive(Clone, Copy)]
enum Action {
    Tab(usize),
    Collection(usize),
    Request(usize),
    History(usize),
    New,
    Settings,
    Theme,
    Import,
    Env,
    Create,
    Undo,
    Redo,
}
struct Hit {
    group: &'static str,
    label: String,
    action: Action,
}
pub(crate) fn matches(query: &str, label: &str) -> bool {
    let label = label.to_lowercase();
    query
        .split_whitespace()
        .all(|part| label.contains(&part.to_lowercase()))
}
impl App {
    pub(super) fn launch_commands(&mut self) {
        self.command_query.clear();
        self.ws.history = self.lib.history().unwrap_or_else(|e| {
            self.msg = e;
            vec![]
        });
        self.dialog = 31;
    }
    fn results(&self) -> Vec<Hit> {
        let mut hits = vec![];
        let mut add = |group: &'static str, label: String, action: Action| {
            if matches(&self.command_query, &format!("{group} {label}")) {
                hits.push(Hit {
                    group,
                    label,
                    action,
                })
            }
        };
        for (name, action) in [
            ("Request baru", Action::New),
            ("Koleksi baru", Action::Create),
            ("Pengaturan", Action::Settings),
            ("Ganti tema", Action::Theme),
            ("Environment", Action::Env),
            ("Impor / Ekspor", Action::Import),
            ("Undo", Action::Undo),
            ("Redo", Action::Redo),
        ] {
            if matches!(action, Action::Undo | Action::Redo)
                && !self.tabs[self.active].can_step(matches!(action, Action::Redo))
            {
                continue;
            }
            add("Perintah", name.into(), action);
        }
        for (i, d) in self.tabs.iter().enumerate() {
            let r = &d.req;
            add(
                "Tab",
                format!("{}  {}  {}", method_label(r), r.name, redact_url(&r.url)),
                Action::Tab(i),
            )
        }
        for (i, c) in self.lib.collections.iter().enumerate() {
            add("Koleksi", c.name.clone(), Action::Collection(i))
        }
        let names: std::collections::HashMap<_, _> = self
            .lib
            .collections
            .iter()
            .map(|c| (&c.id, c.name.as_str()))
            .collect();
        for (i, r) in self.lib.requests.iter().enumerate() {
            let c = names.get(&r.collection_id).copied().unwrap_or("");
            add(
                "Request",
                format!(
                    "{}  {}  ·  {}  ·  {}",
                    method_label(r),
                    r.name,
                    c,
                    redact_url(&r.url)
                ),
                Action::Request(i),
            )
        }
        for (i, h) in self.ws.history.iter().enumerate() {
            add(
                "Riwayat",
                format!("{}  ·  {}  {}", h.status, h.method, redact_url(&h.url)),
                Action::History(i),
            )
        }
        hits
    }
    fn run_action(&mut self, action: Action, wide: bool) {
        self.dialog = 0;
        match action {
            Action::New => self.add(self.blank()),
            Action::Settings => self.open_settings(),
            Action::Theme => {
                self.open_settings();
                self.preferences.page = 3
            }
            Action::Import => {
                self.dialog = 2;
                self.transfer.clear()
            }
            Action::Create => self.new_collection(),
            Action::Env => {
                self.dialog = 11;
                self.name_error.clear()
            }
            Action::Undo | Action::Redo => {
                self.tabs[self.active].step(matches!(action, Action::Redo))
            }
            Action::Tab(i) => self.active = i,
            Action::Collection(i) => {
                self.lib.collection = self.lib.collections[i].clone();
                self.search.clear();
                self.side = true;
                if !wide {
                    self.dialog = 3
                }
            }
            Action::Request(i) => self.open(self.lib.requests[i].clone()),
            Action::History(i) => match self.lib.replay(&self.ws.history[i].id) {
                Ok(d) => self.add(d),
                Err(e) => self.msg = e,
            },
        }
    }
    pub(super) fn commands_dialog(&mut self, ctx: &Context) {
        let size = ctx.screen_rect().size();
        let mut selected = None;
        let mut close = false;
        let modal = Modal::new(Id::new("commands")).show(ctx, |ui| {
            ui.set_width((size.x - 52.).min(680.));
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Cari cepat").strong());
                ui.colored_label(colors().dim, "Ctrl+K");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            Button::new(RichText::new("✕").size(15.).color(colors().dim))
                                .frame(false)
                                .min_size(vec2(36., 36.)),
                        )
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                let hint = "Cari perintah, tab, koleksi, request, atau riwayat";
                let r = ui.add_sized(
                    [ui.available_width() - 75., 42.],
                    TextEdit::singleline(&mut self.command_query)
                        .hint_text(hint)
                        .margin(10),
                );
                field(&r, &mut self.command_query, hint, false, false);
                if ui.button("Reset").clicked() {
                    self.command_query.clear()
                }
            });
            let hits = self.results();
            ui.colored_label(colors().dim, format!("{} hasil", hits.len()));
            let height = (size.y - 220.).clamp(100., 460.);
            ScrollArea::vertical()
                .id_salt(&self.command_query)
                .max_height(height)
                .auto_shrink([false, false])
                .show_rows(ui, 42., hits.len(), |ui, range| {
                    for i in range {
                        let h = &hits[i];
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [92., 42.],
                                Label::new(RichText::new(h.group).color(colors().accent)),
                            );
                            if ui
                                .add_sized(
                                    [ui.available_width(), 42.],
                                    Button::new(&h.label).truncate(),
                                )
                                .clicked()
                            {
                                selected = Some(h.action)
                            }
                        });
                    }
                });
        });
        if close || modal.backdrop_response.clicked() {
            self.dialog = 0;
        }
        if let Some(a) = selected {
            self.run_action(a, size.x >= 1100.);
            ctx.request_repaint()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn find_across_sources_without_sending() {
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&path).unwrap();
        let mut app = App::new(&path).unwrap();
        app.lib.create("Katalog Mobile").unwrap();
        let mut req = SavedRequest::new_in(app.lib.collection.id.clone(), "Daftar".into());
        req.url = "https://example.org/items".into();
        app.lib.save(req.clone()).unwrap();
        app.lib.record(req.clone(), 200, 23).unwrap();
        app.open(req);
        app.launch_commands();
        app.command_query = "GET items".into();
        let hits = app.results();
        assert_eq!(
            hits.iter().map(|h| h.group).collect::<Vec<_>>(),
            vec!["Tab", "Request", "Riwayat"]
        );
        app.command_query = "mobile DAFTAR".into();
        assert_eq!(app.results().len(), 1);
        app.command_query = "koleksi katalog".into();
        let action = app.results()[0].action;
        app.run_action(action, true);
        assert_eq!(app.lib.collection.name, "Katalog Mobile");
        assert!(app.tabs.iter().all(|t| t.pending.is_none()));
        drop(app);
        std::fs::remove_dir_all(path).unwrap();
    }
}
