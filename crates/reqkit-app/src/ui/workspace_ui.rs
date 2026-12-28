use super::*;
use rustman_core::domain::history::HistorySummary;

#[derive(Default)]
pub(super) struct Workspace {
    pub group: Option<String>,
    pub parent: String,
    pub env_json: String,
    pub history: Vec<HistorySummary>,
    pub folded: std::collections::HashSet<String>,
}

impl App {
    pub(super) fn tools(&mut self, ui: &mut Ui) {
        let name = self
            .lib
            .active_env()
            .map(|e| e.name.as_str())
            .unwrap_or("Select");
        if ui
            .add_sized(
                [162., 40.],
                Button::new(RichText::new(format!("Env · {name}")).color(colors().accent))
                    .truncate(),
            )
            .clicked()
        {
            self.dialog = 11;
            self.name_error.clear();
        }
        if ui.button("History").clicked() {
            match self.lib.history() {
                Ok(rows) => {
                    self.ws.history = rows;
                    self.dialog = 14;
                    self.name_error.clear();
                }
                Err(e) => self.msg = e,
            }
        }
    }

    fn env_list(&mut self, ui: &mut Ui) {
        ui.colored_label(
            colors().dim,
            "Use {{base}} in URLs. Tab variables with the same name take precedence.",
        );
        ui.horizontal_wrapped(|ui| {
            if ui.add(primary("+ Environment")).clicked() {
                self.item_id.clear();
                self.new_name.clear();
                self.ws.env_json = "{}".into();
                self.dialog = 12;
            }
            if ui.add(secondary("Deactivate")).clicked() {
                let result = self.lib.activate(None);
                self.finish(result, 0);
            }
        });
        let mut activate = None;
        ScrollArea::vertical().max_height(265.).show(ui, |ui| {
            if self.lib.envs.is_empty() {
                ui.colored_label(colors().dim, "No environments yet.");
            }
            for e in &self.lib.envs {
                ui.horizontal(|ui| {
                    let label = if e.is_active {
                        format!("● Active · {}", e.name)
                    } else {
                        e.name.clone()
                    };
                    let compact_row = ui.available_width() < 340.;
                    let action_w = if compact_row { 64. } else { 76. };
                    let name_w = (ui.available_width() - action_w * 2. - 16.).max(90.);
                    if ui
                        .add_sized(
                            [name_w, 42.],
                            Button::new(label).selected(e.is_active).truncate(),
                        )
                        .clicked()
                    {
                        activate = Some(e.id.clone());
                    }
                    if ui
                        .add_sized([action_w, 40.], Button::new("Edit"))
                        .clicked()
                    {
                        self.item_id = e.id.clone();
                        self.new_name = e.name.clone();
                        self.ws.env_json =
                            serde_json::to_string_pretty(&e.variables).unwrap_or_default();
                        self.dialog = 12;
                    }
                    if ui
                        .add_sized([action_w, 40.], danger("Delete").min_size(vec2(action_w, 40.)))
                        .clicked()
                    {
                        self.item_id = e.id.clone();
                        self.new_name = e.name.clone();
                        self.dialog = 13;
                    }
                });
            }
        });
        if let Some(id) = activate {
            let result = self.lib.activate(Some(&id));
            self.finish(result, 0);
        }
    }

    fn finish(&mut self, result: Result<(), String>, next: usize) {
        match result {
            Ok(()) => {
                self.dialog = next;
                self.name_error.clear();
            }
            Err(e) => self.name_error = e,
        }
    }

    fn history_list(&mut self, ui: &mut Ui) {
        ui.colored_label(
            colors().dim,
            "Last 100 requests · Tap to open a new draft with the active environment.",
        );
        if self.ws.history.is_empty() {
            ui.add_space(12.);
            ui.colored_label(colors().dim, "No history yet.");
            return;
        }
        let mut open = None;
        ScrollArea::vertical()
            .max_height((ui.ctx().screen_rect().height() - 250.).clamp(100., 440.))
            .show(ui, |ui| {
                for h in &self.ws.history {
                    let status = if h.status == 0 {
                        "Failed".into()
                    } else {
                        h.status.to_string()
                    };
                    let color = h
                        .method
                        .parse()
                        .map(|m| method_color(&m))
                        .unwrap_or(colors().dim);
                    let minutes = (rustman_core::time::now_millis() - h.timestamp).max(0) / 60000;
                    let age = match minutes {
                        0 => "Just now".into(),
                        1..60 => format!("{minutes}m ago"),
                        60..1440 => format!("{}h ago", minutes / 60),
                        _ => format!("{}d ago", minutes / 1440),
                    };
                    let label = format!(
                        "{age}   ·   {status}   ·   {} ms   ·   {}  {}",
                        h.duration_ms, h.method, h.url
                    );
                    if ui
                        .add_sized(
                            [ui.available_width(), 44.],
                            Button::new(RichText::new(label).color(color)).truncate(),
                        )
                        .clicked()
                    {
                        open = Some(h.id.clone());
                    }
                }
            });
        if let Some(id) = open {
            if self.tabs.len() >= 8 {
                self.name_error = "Close a tab first.".into();
                return;
            }
            match self.lib.replay(&id) {
                Ok(d) => {
                    self.add(d);
                    self.dialog = 0;
                }
                Err(e) => self.name_error = e,
            }
        }
    }

    pub(super) fn workspace_dialog(&mut self, ctx: &Context) {
        let which = self.dialog;
        let title = match which {
            11 => "Environments",
            12 => {
                if self.item_id.is_empty() {
                    "Create environment"
                } else {
                    "Edit environment"
                }
            }
            13 => "Delete environment?",
            14 => "History",
            15 => "Clear all history?",
            16 => "Delete collection?",
            17 => "Create folder",
            18 => "Rename folder",
            19 => "Manage folder",
            _ => "",
        };
        let mut cancel = false;

        let modal = Modal::new(Id::new(("workspace", which))).show(ctx, |ui| {
            let w = modal_width(ctx.screen_rect().size(), 560.);
            ui.set_width(w);
            ui.set_max_width(w);
            if modal_header(ui, title, true) {
                cancel = true;
            }

            match which {
                11 => {
                    self.env_list(ui);
                    if !self.name_error.is_empty() {
                        ui.colored_label(colors().fail, &self.name_error);
                    }
                    modal_footer(ui, |ui| {
                        if ui.add(secondary("Close")).clicked() {
                            cancel = true;
                        }
                    });
                }
                12 => {
                    ui.strong("Environment name");
                    edit(ui, &mut self.new_name, "Environment name");
                    ui.label(r#"JSON variables, e.g. {"base":"https://example.org"}"#);
                    area(
                        ui,
                        &mut self.ws.env_json,
                        "JSON object",
                        (ctx.screen_rect().height() - 350.).clamp(80., 220.),
                    );
                    ui.colored_label(
                        colors().dim,
                        "Variables are stored locally without encryption. Avoid saving secrets.",
                    );
                    if !self.name_error.is_empty() {
                        ui.colored_label(colors().fail, &self.name_error);
                    }
                    modal_footer(ui, |ui| {
                        if ui.add(primary("Save and activate")).clicked() {
                            let id = (!self.item_id.is_empty()).then_some(self.item_id.as_str());
                            let result = self.lib.save_env(id, &self.new_name, &self.ws.env_json);
                            self.finish(result, 0);
                        }
                        if ui.add(secondary("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                }
                13 => {
                    ui.label(format!("Environment “{}” will be permanently deleted.", self.new_name));
                    if !self.name_error.is_empty() {
                        ui.colored_label(colors().fail, &self.name_error);
                    }
                    modal_footer(ui, |ui| {
                        if ui.add(danger("Delete")).clicked() {
                            let result = self.lib.delete_env(&self.item_id);
                            self.finish(result, 11);
                        }
                        if ui.add(secondary("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                }
                14 => {
                    self.history_list(ui);
                    if !self.name_error.is_empty() {
                        ui.colored_label(colors().fail, &self.name_error);
                    }
                    ui.add_space(6.);
                    ui.separator();
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        if !self.ws.history.is_empty()
                            && ui.add(danger("Clear history")).clicked()
                        {
                            self.dialog = 15;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(secondary("Close")).clicked() {
                                cancel = true;
                            }
                        });
                    });
                }
                15 => {
                    ui.label("All request history will be cleared. Collections and open tabs will remain.");
                    if !self.name_error.is_empty() {
                        ui.colored_label(colors().fail, &self.name_error);
                    }
                    modal_footer(ui, |ui| {
                        if ui.add(danger("Clear history")).clicked() {
                            let result = rustman_store::clear_history(&self.lib.db);
                            if result.is_ok() {
                                self.ws.history.clear();
                            }
                            self.finish(result, 14);
                        }
                        if ui.add(secondary("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                }
                16 => {
                    let count = self
                        .lib
                        .requests
                        .iter()
                        .filter(|r| r.collection_id == self.item_id)
                        .count();
                    ui.label(format!(
                        "Collection “{}”, all folders, and {count} requests will be permanently deleted. Related tabs will be closed, including unsaved changes. History will remain.",
                        self.new_name
                    ));
                    if !self.name_error.is_empty() {
                        ui.colored_label(colors().fail, &self.name_error);
                    }
                    modal_footer(ui, |ui| {
                        if ui.add(danger("Delete permanently")).clicked() {
                            if self
                                .tabs
                                .iter()
                                .any(|d| d.req.collection_id == self.item_id && d.pending.is_some())
                            {
                                self.name_error = "Wait for pending requests to finish.".into();
                            } else {
                                let result = self.lib.delete_collection(&self.item_id);
                                if result.is_ok() {
                                    let current = self.tabs[self.active].req.id.clone();
                                    self.tabs.retain(|t| t.req.collection_id != self.item_id);
                                    if self.tabs.is_empty() {
                                        self.tabs.push(self.blank());
                                    }
                                    self.active = self
                                        .tabs
                                        .iter()
                                        .position(|d| d.req.id == current)
                                        .unwrap_or(0);
                                    self.search.clear();
                                    self.msg = "Collection deleted".into();
                                }
                                self.finish(result, self.previous);
                            }
                        }
                        if ui.add(secondary("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                }
                17 | 18 => {
                    ui.strong("Folder name");
                    edit(ui, &mut self.new_name, "Folder name");
                    if !self.name_error.is_empty() {
                        ui.colored_label(colors().fail, &self.name_error);
                    }
                    modal_footer(ui, |ui| {
                        let action_label = if which == 17 { "Create folder" } else { "Save" };
                        if ui.add(primary(action_label)).clicked() {
                            let result = self.lib.folder(
                                &self.ws.parent,
                                &self.new_name,
                                (which == 18).then_some(self.item_id.as_str()),
                            );
                            if result.is_ok() {
                                self.ws.folded.remove(&self.ws.parent);
                                self.search.clear();
                            }
                            self.finish(result, self.previous);
                        }
                        if ui.add(secondary("Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                }
                19 => {
                    ui.add(Label::new(RichText::new(&self.new_name).color(colors().dim)).truncate());
                    ui.add_space(4.);
                    let full = ui.available_width();
                    if ui
                        .add_sized([full, 44.], primary("+ New request"))
                        .clicked()
                    {
                        self.start_placement(Mode::New);
                    }
                    if ui
                        .add_sized([full, 44.], Button::new("+ Subfolder"))
                        .clicked()
                    {
                        self.ws.parent = self.item_id.clone();
                        self.new_name.clear();
                        self.dialog = 17;
                    }
                    if ui
                        .add_sized([full, 44.], Button::new("Rename"))
                        .clicked()
                    {
                        self.dialog = 18;
                    }
                    if !self.name_error.is_empty() {
                        ui.colored_label(colors().fail, &self.name_error);
                    }
                    modal_footer(ui, |ui| {
                        if ui.add(secondary("Close")).clicked() {
                            cancel = true;
                        }
                    });
                }
                _ => {}
            }
        });

        if cancel || modal.backdrop_response.clicked() {
            self.dialog = match which {
                12 | 13 => 11,
                15 => 14,
                16..=19 => self.previous,
                _ => 0,
            };
            self.name_error.clear();
        }
        if self.dialog != 12 {
            self.ws.env_json.clear();
        }
    }
}
