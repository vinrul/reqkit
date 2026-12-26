use super::*;

pub(super) fn scripts(ui: &mut Ui, d: &mut Draft, h: f32) {
    ui.horizontal_wrapped(|ui| {
        if tab(ui, "Pra-request", !d.testing) {
            d.testing = false
        }
        if tab(ui, "Tes", d.testing) {
            d.testing = true
        }
        ui.checkbox(&mut d.trusted, "Aktifkan");
        let script = if d.testing {
            &mut d.req.test_script
        } else {
            &mut d.req.pre_request_script
        };
        if ui
            .add_enabled(script.is_empty(), Button::new("Contoh"))
            .clicked()
        {
            *script = if d.testing {
                "test(\"Status OK\", response.status == 200)\nprint(\"Tes selesai\")"
            } else {
                "set_header(\"X-ReqKit\", \"Android\")\nprint(\"Header siap\")"
            }
            .into()
        }
    });
    ui.colored_label(
        colors().dim,
        if d.trusted {
            "set_env menyimpan variabel di tab ini."
        } else {
            "Periksa kedua skrip sebelum mengaktifkan."
        },
    );
    if d.testing {
        area(
            ui,
            &mut d.req.test_script,
            "test(\"OK\", response.status == 200)",
            (h - 84.).max(72.),
        )
    } else {
        area(
            ui,
            &mut d.req.pre_request_script,
            "set_header(\"X-App\", \"ReqKit\")",
            (h - 84.).max(72.),
        )
    }
}

pub(super) fn socket(ui: &mut Ui, d: &mut Draft, h: f32) {
    let s = &mut d.socket;
    panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            if tab(ui, "Pesan", !s.variables) {
                s.variables = false
            }
            if tab(ui, "Variabel", s.variables) {
                s.variables = true
            }
            if !s.variables && ui.add_enabled(s.connected, primary("Kirim teks")).clicked() {
                s.send()
            }
            ui.colored_label(
                if s.connected {
                    colors().green
                } else {
                    colors().dim
                },
                if s.connected {
                    "Tersambung"
                } else if s.active() {
                    "Menyambungkan…"
                } else {
                    "Terputus"
                },
            );
        });
        let height = (h * 0.23).clamp(65., 160.);
        if s.variables {
            area(ui, &mut d.vars, "Variabel tab · JSON", height)
        } else {
            area(ui, &mut s.input, "Pesan WebSocket", height)
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong("WebSocket");
            if ui.button("Bersihkan").clicked() {
                s.lines.clear()
            }
            if ui.button("Salin").clicked() {
                ui.ctx()
                    .copy_text(s.lines.iter().cloned().collect::<Vec<_>>().join("\n"))
            }
        });
        ScrollArea::vertical()
            .stick_to_bottom(true)
            .max_height((h - height - 150.).max(72.))
            .show(ui, |ui| {
                for line in &s.lines {
                    ui.add(
                        Label::new(RichText::new(line).monospace().color(
                            if line.starts_with("MASUK") {
                                colors().green
                            } else if line.starts_with("Gagal") {
                                colors().fail
                            } else {
                                colors().accent
                            },
                        ))
                        .wrap(),
                    );
                }
            });
    });
}
