use super::*;
use crate::settings::{LayoutMode, Settings, Tls};

#[derive(Default)]
pub(super) struct Editor {
    pub draft: Settings,
    pub page: usize,
    test: bool,
    error: String,
}

impl App {
    pub(super) fn open_settings(&mut self) {
        self.preferences = Editor {
            draft: self.settings.clone(),
            ..Default::default()
        };
        self.dialog = 30;
    }

    pub(super) fn preferences_dialog(&mut self, ctx: &Context) {
        let size = ctx.screen_rect().size();
        let mut cancel = false;

        let modal = Modal::new(Id::new("preferences")).show(ctx, |ui| {
            let w = modal_width(size, 580.);
            ui.set_width(w);
            ui.set_max_width(w);
            if modal_header(ui, "Pengaturan", true) {
                cancel = true;
            }
            let editor = &mut self.preferences;
            let s = &mut editor.draft;
            ui.horizontal_wrapped(|ui| {
                for (i, title) in ["Jaringan", "Tampilan", "Skrip global", "Tema"]
                    .iter()
                    .enumerate()
                {
                    if tab(ui, title, editor.page == i) {
                        editor.page = i;
                    }
                }
            });
            ui.separator();
            ScrollArea::vertical()
                .id_salt(editor.page)
                .max_height((size.y - 250.).max(130.))
                .show(ui, |ui| {
                    ui.set_min_height((size.y - 270.).clamp(116., 260.));
                    match editor.page {
                        3 => {
                            use crate::settings::Theme::*;
                            ui.strong("Tema aplikasi");
                            ui.add_space(4.);
                            let all_themes = [Violet, Amber, Midnight, Nord, Dracula, Light];
                            let cols_n = if ui.available_width() < 360. { 2 } else { 3 };
                            for row in all_themes.chunks(cols_n) {
                                ui.columns(cols_n, |cols| {
                                    for (ui, &t) in cols.iter_mut().zip(row) {
                                        let c = theme::palette(t);
                                        let (rect, r) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 93.),
                                            Sense::click(),
                                        );
                                        let paint = ui.painter();
                                        paint.rect_filled(rect, 10., c.bg);
                                        paint.rect_filled(rect.shrink(7.), 7., c.panel);
                                        let at = rect.min + vec2(16., 17.);
                                        for (i, tint) in [c.accent, c.green, c.orange, c.blue]
                                            .into_iter()
                                            .enumerate()
                                        {
                                            paint.circle_filled(
                                                at + vec2(6. + i as f32 * 19., 7.),
                                                6.,
                                                tint,
                                            );
                                        }
                                        paint.text(
                                            at + vec2(0., 31.),
                                            Align2::LEFT_TOP,
                                            format!("{t:?}"),
                                            FontId::proportional(16.),
                                            c.text,
                                        );
                                        if s.theme == t {
                                            paint.rect_stroke(
                                                rect,
                                                10.,
                                                Stroke::new(2.5_f32, colors().accent),
                                                StrokeKind::Inside,
                                            );
                                        }
                                        if r.clicked() {
                                            s.theme = t;
                                        }
                                    }
                                });
                            }
                            ui.add_space(4.);
                            ui.colored_label(
                                colors().dim,
                                "Pilih tema lalu ketuk Terapkan. Tema juga digunakan di editor Android.",
                            );
                        }
                        0 => {
                            ui.strong("Batas waktu");
                            ui.horizontal_wrapped(|ui| {
                                for t in [5, 15, 30, 60, 120, 300] {
                                    ui.selectable_value(
                                        &mut s.network.seconds,
                                        t,
                                        format!("{t} dtk"),
                                    );
                                }
                            });
                            let mut secs = u32::from(s.network.seconds);
                            if modern_slider(ui, &mut secs, 1..=300, " dtk", false) {
                                s.network.seconds = secs as u16;
                            }
                            ui.add_space(4.);
                            ui.strong("Versi HTTP");
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut s.network.http1, false, "Otomatis");
                                ui.selectable_value(&mut s.network.http1, true, "HTTP/1.1 saja");
                            });
                            ui.add_space(4.);
                            ui.strong("Versi TLS");
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut s.network.tls, Tls::Auto, "Otomatis");
                                ui.selectable_value(&mut s.network.tls, Tls::V12, "TLS 1.2");
                                ui.selectable_value(&mut s.network.tls, Tls::V13, "TLS 1.3");
                            });
                            ui.add_space(4.);
                            ui.colored_label(
                                colors().dim,
                                "HTTPS otomatis memakai HTTP/2 jika tersedia. WebSocket memakai HTTP/1.1 dan batas waktu hanya saat menyambung. Sertifikat selalu diverifikasi.",
                            );
                        }
                        1 => {
                            ui.strong("Posisi request dan respons");
                            ui.horizontal_wrapped(|ui| {
                                for (mode, name) in [
                                    (LayoutMode::Auto, "Otomatis"),
                                    (LayoutMode::Columns, "Berdampingan"),
                                    (LayoutMode::Rows, "Atas & bawah"),
                                ] {
                                    ui.selectable_value(&mut s.layout, mode, name);
                                }
                            });
                            ui.colored_label(
                                colors().dim,
                                "Saat ruang terlalu sempit, respons muncul di bawah request.",
                            );
                            ui.add_space(4.);
                            ui.strong("Lebar panel request");
                            let mut split = u32::from(s.split);
                            if modern_slider(ui, &mut split, 30..=70, "%", false) {
                                s.split = split as u8;
                            }
                            ui.separator();
                            ui.strong("Ukuran teks kode");
                            ui.horizontal_wrapped(|ui| {
                                for n in [12, 14, 16, 18, 20] {
                                    ui.selectable_value(&mut s.font, n, n.to_string());
                                }
                            });
                            Frame::new()
                                .fill(colors().bg)
                                .stroke(Stroke::new(1_f32, colors().edge))
                                .corner_radius(8)
                                .inner_margin(12)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("{\n  \"status\": \"OK\"\n}")
                                            .monospace()
                                            .size(s.font as f32)
                                            .color(colors().green),
                                    );
                                });
                        }
                        _ => {
                            ui.checkbox(
                                &mut s.enabled,
                                "Aktifkan untuk request HTTP dari editor dan Runner",
                            );
                            ui.colored_label(
                                colors().dim,
                                "Skrip global berjalan sebelum skrip request pada setiap tahap. Tersimpan tanpa enkripsi. Hindari kredensial di dalam skrip.",
                            );
                            ui.horizontal_wrapped(|ui| {
                                if tab(ui, "Pra-request", !editor.test) {
                                    editor.test = false;
                                }
                                if tab(ui, "Tes", editor.test) {
                                    editor.test = true;
                                }
                                let code = if editor.test {
                                    &mut s.test
                                } else {
                                    &mut s.pre
                                };
                                if ui.add_enabled(code.is_empty(), Button::new("Contoh")).clicked()
                                {
                                    *code = if editor.test {
                                        "test(\"Status 200\", response.status == 200)"
                                    } else {
                                        "print(\"Mulai request\")"
                                    }
                                    .into();
                                }
                            });
                            let h = (size.y - 400.).clamp(96., 205.);
                            if editor.test {
                                area(ui, &mut s.test, "Tes global", h);
                            } else {
                                area(ui, &mut s.pre, "Pra-request global", h);
                            }
                        }
                    }
                });
            if !editor.error.is_empty() {
                ui.colored_label(colors().fail, &editor.error);
            }
            ui.add_space(6.);
            ui.separator();
            ui.add_space(4.);
            ui.horizontal(|ui| {
                if editor.page != 2 && ui.add(secondary("Setelan awal")).clicked() {
                    if editor.page == 0 {
                        s.network = Default::default();
                    } else if editor.page == 3 {
                        s.theme = Default::default();
                    } else {
                        s.layout = LayoutMode::Auto;
                        s.font = 14;
                        s.split = 50;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Terapkan")).clicked() {
                        match s.save(&self.lib.db) {
                            Ok(()) => {
                                self.settings = s.clone();
                                self.dialog = 0;
                                self.msg.clear();
                                ctx.request_repaint();
                            }
                            Err(e) => editor.error = e,
                        }
                    }
                    if ui.add(secondary("Batal")).clicked() {
                        cancel = true;
                    }
                });
            });
        });

        if cancel || modal.backdrop_response.clicked() {
            self.dialog = 0;
        }
    }
}
