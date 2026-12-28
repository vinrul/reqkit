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
            if ui.button("+ Collection").clicked() {
                self.new_collection();
            }
            let reorder_label = if self.reordering {
                "✓ Done"
            } else {
                "↕ Reorder"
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
                RichText::new("Use ↑ / ↓ to reorder collection & Runner.")
                    .color(colors().dim)
                    .size(12.),
            );
        }
        edit(ui, &mut self.search, "Search requests");
        let needle = self.search.to_lowercase();
        let active_id = self
            .tabs
            .get(self.active)
            .map(|d| d.req.id.clone())
            .unwrap_or_default();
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
                        let w = (ui.available_width() - 50.).max(60.);
                        if left_aligned_row_button(ui, w, 42., &title, colors().text, selected) {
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
                        ui.indent((&c.id, "empty"), |ui| {
                            ui.colored_label(colors().dim, "No requests yet");
                        });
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
                                let w = (ui.available_width() - 50.).max(60.);
                                if left_aligned_row_button(ui, w, 40., &label, colors().accent, false)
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
                                    let reserve = if show_arrows { 92. } else { 50. };
                                    let row_w = (ui.available_width() - reserve).max(60.);
                                    if sidebar_request_row(
                                        ui,
                                        row_w,
                                        method_label(r),
                                        name,
                                        request_badge_color(r),
                                        r.id == active_id,
                                    ) {
                                        open = Some(r.clone());
                                    }
                                    if show_arrows {
                                        if arrow_icon_button(ui, true, idx > 0) {
                                            reorder = Some((r.id.clone(), true));
                                        }
                                        if arrow_icon_button(ui, false, idx + 1 < group_len) {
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
        if ui.button("Import / Export").clicked() {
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

fn left_aligned_row_button(
    ui: &mut Ui,
    width: f32,
    height: f32,
    text: &str,
    text_color: Color32,
    selected: bool,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);

    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, selected);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, visuals.corner_radius, visuals.bg_fill);
        painter.rect_stroke(
            rect,
            visuals.corner_radius,
            visuals.bg_stroke,
            StrokeKind::Inside,
        );

        let pad_x = 12.;
        let max_w = (rect.width() - pad_x * 2.).max(20.);
        let mut job = text::LayoutJob::single_section(
            text.to_owned(),
            TextFormat::simple(TextStyle::Button.resolve(ui.style()), text_color),
        );
        job.wrap = text::TextWrapping {
            max_width: max_w,
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let galley = ui.fonts(|f| f.layout_job(job));
        let y = rect.center().y - galley.size().y / 2.;
        painter.galley(pos2(rect.left() + pad_x, y), galley, text_color);
    }

    response.clicked()
}

fn sidebar_request_row(
    ui: &mut Ui,
    width: f32,
    method: &str,
    name: &str,
    badge_color: Color32,
    active: bool,
) -> bool {
    let height = 42.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);

    if ui.is_rect_visible(rect) {
        let c = colors();
        let painter = ui.painter_at(rect);

        if active {
            let fill = c
                .panel
                .lerp_to_gamma(c.accent, if c.light { 0.12 } else { 0.18 });
            painter.rect_filled(rect, 7., fill);
            painter.rect_stroke(
                rect,
                7.,
                Stroke::new(1_f32, c.accent.gamma_multiply(0.55)),
                StrokeKind::Inside,
            );
        } else if response.hovered() {
            let fill = c
                .panel
                .lerp_to_gamma(c.accent, if c.light { 0.07 } else { 0.11 });
            painter.rect_filled(rect, 7., fill);
        }

        let pad_x = 6.;
        let method_galley = ui.fonts(|f| {
            f.layout_no_wrap(
                method.to_owned(),
                FontId::proportional(11.5),
                badge_color,
            )
        });
        let method_y = rect.center().y - method_galley.size().y / 2.;
        let method_col_w = method_galley.size().x.max(38.);
        painter.galley(
            pos2(rect.left() + pad_x, method_y),
            method_galley,
            badge_color,
        );

        let name_left = rect.left() + pad_x + method_col_w + 6.;
        let name_w = (rect.right() - 6. - name_left).max(20.);
        let name_color = if active { c.accent } else { c.text };
        let mut job = text::LayoutJob::single_section(
            name.to_owned(),
            TextFormat::simple(FontId::proportional(13.), name_color),
        );
        job.wrap = text::TextWrapping {
            max_width: name_w,
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let name_galley = ui.fonts(|f| f.layout_job(job));
        let name_y = rect.center().y - name_galley.size().y / 2.;
        painter.galley(pos2(name_left, name_y), name_galley, name_color);
    }

    response.clicked()
}
