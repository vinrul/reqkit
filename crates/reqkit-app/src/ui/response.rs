use super::*;

pub(super) fn show(ui: &mut Ui, d: &mut Draft, h: f32) {
    panel().show(ui, |ui| {
        ui.set_min_size(vec2(ui.available_width(), (h - 27.).max(120.)));
        ui.horizontal_wrapped(|ui| {
            if tab(ui, "Response", !d.show_headers && !d.console) {
                d.console = false;
                d.show_headers = false;
            }
            if tab(ui, "Headers", d.show_headers && !d.console) {
                d.console = false;
                d.show_headers = true;
            }
            if let Some(r) = &d.result {
                if !r.log.is_empty() && tab(ui, "Console", d.console) {
                    d.console = true;
                }
                if d.console {
                    if ui.button("Copy").clicked() {
                        ui.ctx().copy_text(
                            r.log
                                .iter()
                                .map(|(_, l)| l.as_str())
                                .collect::<Vec<_>>()
                                .join("\n"),
                        );
                    }
                    return;
                }
                if !d.show_headers
                    && r.pretty.is_some()
                    && ui.button(if d.raw { "JSON" } else { "Raw" }).clicked()
                {
                    d.raw = !d.raw;
                }
                if ui
                    .button(if d.viewer.searching {
                        "Close search"
                    } else {
                        "Search"
                    })
                    .clicked()
                {
                    d.viewer.searching = !d.viewer.searching;
                    if !d.viewer.searching {
                        d.viewer.query.clear();
                    }
                }
                let active = if d.show_headers { &r.headers } else { &r.text };
                if active.len() <= 128 * 1024 && ui.button("Copy").clicked() {
                    ui.ctx().copy_text(active.clone());
                }
            }
        });
        ui.separator();
        if let Some(r) = &d.result {
            ui.label(RichText::new(&r.summary).size(14.).color(if r.ok {
                colors().green
            } else {
                colors().fail
            }));
            if d.console {
                ScrollArea::vertical()
                    .id_salt("console")
                    .max_height((h - 110.).max(70.))
                    .show(ui, |ui| {
                        for (ok, line) in &r.log {
                            ui.colored_label(
                                if *ok { colors().green } else { colors().fail },
                                line,
                            );
                        }
                    });
                return;
            }
            let text = if d.show_headers {
                &r.headers
            } else if d.raw {
                &r.text
            } else {
                r.pretty.as_ref().unwrap_or(&r.text)
            };
            let mode = if d.show_headers {
                2
            } else if d.raw {
                1
            } else {
                0
            };
            code::show(
                ui,
                &mut d.viewer,
                text,
                mode,
                h,
                if d.show_headers {
                    r.headers.len()
                } else {
                    r.text.len()
                } > 128 * 1024,
            );
        } else {
            ui.add_space(((h - 188.) * 0.45).max(0.));
            ui.vertical_centered(|ui| {
                if d.pending.is_some() {
                    ui.spinner();
                    ui.label("Waiting for response…");
                } else {
                    ui.label(RichText::new("↗").size(34.).color(colors().accent));
                    ui.label(RichText::new("Enter a URL and tap Send").color(colors().dim));
                }
            });
        }
    });
}
