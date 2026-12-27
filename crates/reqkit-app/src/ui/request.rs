use super::*;
use rustman_core::domain::request::FormFieldType;

pub(super) fn split_panels(ui: &mut Ui, d: &mut Draft, h: f32, split: &mut u8) -> bool {
    let area = ui.available_rect_before_wrap();
    let total = area.width() - 24.;
    let left = (total * (*split as f32 / 100.)).clamp(355., total - 355.);
    let x = area.left() + left;
    let grip = Rect::from_min_size(pos2(x, area.top()), vec2(24., h));
    let r = ui
        .interact(grip, ui.id().with("split"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    if r.dragged()
        && let Some(pos) = r.interact_pointer_pos()
    {
        *split = (((pos.x - area.left() - 12.).clamp(355., total - 355.) / total * 100.).round()
            as u8)
            .clamp(30, 70);
        ui.ctx().request_repaint();
    }
    if r.double_clicked() {
        *split = 50;
        ui.ctx().request_repaint();
    }
    ui.painter().rect_filled(
        Rect::from_center_size(grip.center(), vec2(5., 62.)),
        3.,
        if r.dragged() || r.hovered() {
            colors().accent
        } else {
            colors().dim
        },
    );
    let mut a = area;
    a.max.x = x;
    let mut b = area;
    b.min.x = x + 24.;
    for (id, rect) in [("request", a), ("response", b)] {
        let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .id_salt(("pane", id, d.page))
            .auto_shrink([false, false])
            .max_height(h)
            .show(&mut child, |pane| {
                if id == "request" {
                    request(pane, d, h);
                } else {
                    response::show(pane, d, h);
                }
            });
    }
    r.drag_stopped() || r.double_clicked()
}

pub(super) fn request(ui: &mut Ui, d: &mut Draft, h: f32) {
    panel().show(ui, |ui| {
        ui.set_min_size(vec2(ui.available_width(), (h - 27.).max(120.)));
        let tabbar_top = ui.cursor().top();
        ui.horizontal_wrapped(|ui| {
            let tabs = [
                "Headers",
                "Params",
                "Body",
                "Auth",
                "Variabel",
                if d.has_scripts() { "Skrip *" } else { "Skrip" },
            ];
            for (i, name) in tabs.iter().enumerate() {
                if tab(ui, name, i == d.page) {
                    d.page = i;
                }
            }
        });
        ui.separator();
        let height = (h - 100. - (ui.cursor().top() - tabbar_top - 64.).max(0.)).max(75.);
        match d.page {
            5 => live::scripts(ui, d, height),
            0 => area(
                ui,
                &mut d.headers,
                "Accept: application/json\nX-Project: {{project}}",
                height,
            ),
            1 => area(
                ui,
                &mut d.params,
                "Satu parameter per baris\nq=kopi susu\nlimit=10",
                height,
            ),
            2 => body_panel(ui, d, height),
            3 => auth_panel(ui, d),
            _ => area(
                ui,
                &mut d.vars,
                "Variabel tab · JSON\n{\"base\":\"https://example.org\"}",
                height,
            ),
        }
    });
}

fn body_panel(ui: &mut Ui, d: &mut Draft, height: f32) {
    ui.horizontal_wrapped(|ui| {
        for (ty, label) in [
            (BodyType::None, "Kosong"),
            (BodyType::Json, "JSON"),
            (BodyType::Text, "Teks"),
            (BodyType::GraphQL, "GraphQL"),
            (BodyType::FormData, "Form"),
        ] {
            if ui
                .selectable_value(&mut d.req.body_type, ty.clone(), label)
                .clicked()
                && (ty == BodyType::GraphQL
                    || (ty == BodyType::FormData && d.req.method == HttpMethod::Get))
            {
                d.req.method = HttpMethod::Post;
            }
        }
    });
    let h = height - 52.;
    match d.req.body_type {
        BodyType::GraphQL => {
            area(ui, &mut d.req.body, "query { products { id } }", h * 0.58);
            area(
                ui,
                &mut d.req.graphql_variables,
                "Variabel GraphQL · JSON",
                h * 0.38,
            );
        }
        BodyType::None => {
            ui.label("Pilih format untuk menambahkan body.");
        }
        BodyType::FormData => form_panel(ui, d, h),
        #[cfg(any(target_os = "android", target_os = "ios"))]
        BodyType::Json => code::json_body(ui, &mut d.req.body, h),
        _ => area(ui, &mut d.req.body, "Masukkan body permintaan", h),
    }
}

pub(super) fn auth_panel(ui: &mut Ui, d: &mut Draft) {
    let r = &mut d.req;
    ui.horizontal_wrapped(|ui| {
        for (ty, label) in [
            (AuthType::None, "Tanpa auth"),
            (AuthType::Bearer, "Bearer"),
            (AuthType::Basic, "Basic"),
            (AuthType::ApiKey, "API key"),
            (AuthType::Cookie, "Cookie"),
            (AuthType::JwtUser, "JWT"),
        ] {
            ui.selectable_value(&mut r.auth_type, ty, label);
        }
    });
    let password = |ui: &mut Ui, s: &mut String, label: &str| {
        let response = ui.add(
            TextEdit::singleline(s)
                .password(true)
                .desired_width(f32::INFINITY)
                .hint_text(label)
                .margin(10),
        );
        field(&response, s, label, false, true);
    };
    match r.auth_type {
        AuthType::Cookie => {
            ui.label("Cookie · nama=nilai; nama2=nilai2");
            password(ui, &mut r.cookie_string, "sid={{session}}; lang=id");
            ui.colored_label(
                colors().dim,
                "Nilai langsung hanya untuk sesi ini. Gunakan variabel untuk menyimpan referensi.",
            );
        }
        AuthType::JwtUser => {
            ui.label("JWT · HS256 · Authorization Bearer");
            edit(ui, &mut r.jwt_subject, "Subject (sub)");
            password(ui, &mut r.jwt_secret, "Secret HS256");
            ui.colored_label(
                colors().dim,
                "Token dibuat saat dikirim. Secret langsung tidak disimpan.",
            );
        }
        AuthType::Bearer => password(ui, &mut r.bearer_token, "Bearer token"),
        AuthType::Basic => {
            edit(ui, &mut r.basic_user, "Nama pengguna");
            password(ui, &mut r.basic_pass, "Kata sandi");
        }
        AuthType::ApiKey => {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut r.api_key_location, ApiKeyLocation::Header, "Header");
                ui.selectable_value(&mut r.api_key_location, ApiKeyLocation::Query, "Query");
            });
            edit(ui, &mut r.api_key_name, "Nama kunci");
            password(ui, &mut r.api_key_value, "Nilai kunci");
        }
        _ => {
            ui.label("Pilih metode autentikasi untuk permintaan ini.");
        }
    }
}

fn form_panel(ui: &mut Ui, d: &mut Draft, h: f32) {
    let fields = &mut d.req.form_data_fields;
    let multi = fields
        .iter()
        .any(|f| f.enabled && f.field_type == FormFieldType::File);
    ui.horizontal_wrapped(|ui| {
        if ui.button("+ Teks").clicked() {
            fields.push(crate::forms::new_field(false));
        }
        if ui
            .add_enabled(d.files.pick.is_none(), Button::new("+ File"))
            .clicked()
        {
            let f = crate::forms::new_field(true);
            d.files.pick = Some(f.id.clone());
            fields.push(f);
        }
        ui.colored_label(
            colors().green,
            if multi {
                "multipart/form-data"
            } else {
                "x-www-form-urlencoded"
            },
        );
    });
    ui.label(
        RichText::new(
            "Content-Type otomatis · Maks. 10 MiB/file · Simpan request untuk menyimpan lampiran lokal (tidak ikut ekspor).",
        )
        .color(colors().dim)
        .size(12.),
    );
    let mut remove = None;
    ScrollArea::vertical()
        .id_salt("form_rows")
        .max_height((h - 92.).max(85.))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if fields.is_empty() {
                ui.label("Tambah teks untuk URL-encoded atau file untuk multipart.");
            }
            for (i, f) in fields.iter_mut().enumerate() {
                ui.push_id(&f.id, |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut f.enabled, "");
                        let w = ui.available_width() - 62.;
                        let width = (w * 0.35).max(76.);
                        let key = ui.add_sized(
                            [width, 42.],
                            TextEdit::singleline(&mut f.key).hint_text("Nama").margin(8),
                        );
                        field(&key, &mut f.key, "Nama kolom", false, false);
                        let value_w = (w - width).max(100.);
                        if f.field_type == FormFieldType::File {
                            let label = match (&f.file_name, d.files.data.get(&f.id)) {
                                (Some(name), Some(data)) => format!("{name} · {} B", data.len()),
                                (Some(name), None) => format!("Pilih ulang · {name}"),
                                _ => "Pilih file".into(),
                            };
                            if ui
                                .add_enabled_ui(d.files.pick.is_none(), |ui| {
                                    ui.add_sized([value_w, 42.], Button::new(label).truncate())
                                })
                                .inner
                                .clicked()
                            {
                                d.files.pick = Some(f.id.clone());
                            }
                        } else {
                            let secret = rustman_core::secrets::is_credential_name(&f.key);
                            let value = ui.add_sized(
                                [value_w, 42.],
                                TextEdit::singleline(&mut f.value)
                                    .password(secret)
                                    .hint_text("Nilai")
                                    .margin(8),
                            );
                            field(&value, &mut f.value, "Nilai kolom", false, secret);
                        }
                        if ui.add_sized([40., 42.], Button::new("×")).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
        });
    if let Some(i) = remove {
        let f = fields.remove(i);
        d.files.data.remove(&f.id);
    }
}
