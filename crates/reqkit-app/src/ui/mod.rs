mod batch;
mod code;
mod commands;
mod dialogs;
mod grpc_ui;
mod live;
mod placement;
mod preferences;
mod request;
mod response;
mod sidebar;
pub(crate) mod theme;
mod transfer_ui;
mod widgets;
mod workspace_ui;

use crate::engine::{Draft, Library, Reply};
use crate::settings::Settings;
use egui::*;
use placement::Mode;
use rustman_core::domain::{
    collection::SavedRequest,
    request::{ApiKeyLocation, AuthType, BodyType, HttpMethod},
};
use std::path::Path;
use theme::colors;

#[cfg_attr(
    not(any(target_os = "android", target_os = "ios")),
    allow(unused_imports)
)]
pub use widgets::configure;
use widgets::{
    area, arrow_icon_button, close_icon_button, danger, drawer_menu_button, edit, field, is_grpc,
    is_phone, is_socket, method_color, method_label, modal_footer, modal_header, modal_width,
    modern_progress, modern_slider, pane_switcher, panel, primary, request_badge_color,
    request_tab, secondary, tab,
};

pub struct App {
    runner: batch::RunnerUi,
    destination: Option<placement::Destination>,
    pub shortcut: i32,
    command_query: String,
    settings: Settings,
    preferences: preferences::Editor,
    lib: Library,
    tabs: Vec<Draft>,
    active: usize,
    side: bool,
    reordering: bool,
    search: String,
    new_name: String,
    name_error: String,
    previous: usize,
    target: String,
    msg: String,
    dialog: usize,
    transfer: String,
    pub io: crate::transfer::Transfer,
    item_id: String,
    remembered: Vec<u8>,
    ws: workspace_ui::Workspace,
    pub read_clipboard: bool,
    pub pasted: Option<String>,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub waiting: Option<(String, String)>,
}

impl App {
    pub fn new(path: &Path) -> Result<Self, String> {
        let mut lib = Library::open(path)?;
        let (mut tabs, active) = lib.resume()?;
        let draft = Draft::from(SavedRequest::new_in(
            lib.collection.id.clone(),
            String::new(),
        ));

        if tabs.is_empty() {
            tabs.push(draft);
        }
        let (settings, msg) = match Settings::load(&lib.db) {
            Ok(s) => (s, String::new()),
            Err(e) => (
                Settings::default(),
                format!("Gagal membaca pengaturan · {e}"),
            ),
        };
        Ok(Self {
            runner: Default::default(),
            destination: None,
            shortcut: 0,
            command_query: String::new(),
            settings,
            preferences: Default::default(),
            lib,
            tabs,
            remembered: vec![],
            active,
            ws: Default::default(),
            side: true,
            reordering: false,
            search: String::new(),
            new_name: String::new(),
            name_error: String::new(),
            previous: 0,
            target: String::new(),
            msg,
            dialog: 0,
            transfer: String::new(),
            io: Default::default(),
            item_id: String::new(),
            read_clipboard: false,
            pasted: None,
            #[cfg(any(target_os = "android", target_os = "ios"))]
            waiting: None,
        })
    }

    pub fn loading(&self) -> bool {
        self.runner.batch.running()
            || self.io.pending.is_some()
            || self
                .tabs
                .iter()
                .any(|d| d.pending.is_some() || d.socket.active() || d.grpc.active())
    }

    fn add(&mut self, d: Draft) {
        if self.tabs.len() >= 8 {
            self.msg = "Maksimum 8 tab. Tutup satu tab dulu.".into();
            return;
        }
        self.tabs.push(d);
        self.active = self.tabs.len() - 1;
        self.msg.clear();
    }

    fn blank(&self) -> Draft {
        Draft::from(SavedRequest::new_in(
            self.lib.collection.id.clone(),
            String::new(),
        ))
    }

    fn open(&mut self, r: SavedRequest) {
        if let Some(i) = self.tabs.iter().position(|t| t.req.id == r.id) {
            self.active = i;
        } else {
            let draft = self.lib.open_draft(r);
            self.add(draft);
        }
    }

    pub(super) fn draft_unsaved(&self, d: &Draft) -> bool {
        let saved = self.lib.requests.iter().find(|r| r.id == d.req.id);
        d.is_unsaved(saved)
    }

    pub(super) fn reorder_request(&mut self, id: &str, up: bool) {
        match self.lib.move_request_order(id, up) {
            Ok(true) => {
                for tab in &mut self.tabs {
                    if let Some(saved) = self.lib.requests.iter().find(|r| r.id == tab.req.id) {
                        tab.req.sort_order = saved.sort_order;
                    }
                }
                self.msg = "Urutan permintaan diperbarui.".into();
            }
            Ok(false) => {}
            Err(e) => self.msg = e,
        }
    }

    fn poll_tabs(&mut self) {
        for d in &mut self.tabs {
            d.socket.poll();
            if let Some(err) = d.grpc.poll(&mut d.req.url) {
                self.msg = err;
            }
            let Some(rx) = &d.pending else {
                continue;
            };
            let mut out = match rx.try_recv() {
                Ok(v) => v,
                Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                Err(_) => Err("Tugas HTTP berhenti.".into()),
            };
            if let Ok(r) = &mut out {
                if r.blocked {
                    d.sent = None;
                }
                if !r.changes.is_empty() {
                    match d.environment() {
                        Ok(mut tab) => {
                            let before = crate::edits::Edit::capture(d);
                            tab.variables.extend(r.changes.drain(..));
                            d.vars = serde_json::to_string_pretty(&tab.variables).unwrap();
                            d.remember_change(before);
                            self.remembered.clear();
                        }
                        Err(e) => r.log.push((false, format!("set_env gagal · {e}"))),
                    }
                }
                d.console = !r.log.is_empty();
            }
            if let Some((req, start)) = d.sent.take() {
                if let Err(e) = self.lib.record(
                    req,
                    out.as_ref().map(|r| r.status).unwrap_or(0),
                    out.as_ref()
                        .map(|r| r.duration_ms)
                        .unwrap_or_else(|_| start.elapsed().as_millis() as i64),
                ) {
                    self.msg = e;
                }
                if self.dialog == 14 {
                    self.ws.history = self.lib.history().unwrap_or_default();
                }
            }
            d.result = Some(out.unwrap_or_else(|e| Reply {
                status: 0,
                duration_ms: 0,
                pretty: None,
                summary: "Gagal".into(),
                ok: false,
                text: e,
                headers: String::new(),
                ..Default::default()
            }));
            d.pending = None;
        }
    }

    pub fn show(&mut self, ctx: &Context) {
        theme::apply(ctx, self.settings.theme);
        let font = self.settings.font as f32;
        if TextStyle::Monospace.resolve(&ctx.style()).size != font {
            ctx.style_mut(|style| {
                style
                    .text_styles
                    .insert(TextStyle::Monospace, FontId::monospace(font));
            });
        }
        if let Some(text) = self.pasted.take() {
            if self.tabs[self.active].grpc.show_proto_modal {
                self.tabs[self.active].grpc.proto_text = text;
            } else if self.dialog == 2 {
                if self.io.page == 1 {
                    self.io.url = text.trim().into();
                } else {
                    self.transfer = text;
                }
            }
        }
        self.poll_tabs();

        let shortcut = std::mem::take(&mut self.shortcut);
        let mut step = None;
        if self.dialog == 0 {
            match shortcut {
                25 => self.launch_commands(),
                26 => step = Some(false),
                27 => step = Some(true),
                _ => {}
            }
        }
        let track = ctx.input(|i| {
            i.pointer.any_released()
                || !i.events.is_empty()
                    && i.events.iter().any(|ev| {
                        matches!(ev, Event::Text(_) | Event::Paste(_) | Event::Key { .. })
                    })
        });
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let track = track || crate::display::has_reply();
        let before = if track && matches!(self.dialog, 0 | 10) {
            let d = &self.tabs[self.active];
            Some((d.req.id.clone(), crate::edits::Edit::capture(d)))
        } else {
            None
        };

        let size = ctx.screen_rect().size();
        let wide = size.x >= 1100.;
        self.show_top_bar(ctx, size, wide);
        self.show_status_bar(ctx, size, &mut step);

        if wide && self.side {
            SidePanel::left("sidebar")
                .exact_width(264.)
                .resizable(false)
                .frame(Frame::new().fill(colors().panel).inner_margin(14))
                .show(ctx, |ui| self.library(ui));
        }

        self.show_workspace(ctx);
        self.dialogs(ctx);
        self.phone_menu_dialog(ctx, &mut step);
        self.grpc_proto_dialog(ctx);
        self.grpc_method_dialog(ctx);

        if let Some((id, before)) = before {
            let d = &mut self.tabs[self.active];
            if d.req.id == id {
                d.remember_change(before);
            }
        }
        if let Some(redo) = step {
            self.tabs[self.active].step(redo);
            self.remembered.clear();
            ctx.request_repaint();
        }

        let edited = ctx
            .data_mut(|data| data.remove_temp::<bool>(Id::new("native_edit")))
            .unwrap_or_default();
        let should_save = edited
            || self.remembered.is_empty()
            || ctx.input(|i| {
                i.pointer.any_released()
                    || i.events
                        .iter()
                        .any(|e| matches!(e, Event::Text(_) | Event::Key { .. } | Event::Paste(_)))
            });
        if should_save
            && let Err(e) = self
                .lib
                .autosave(&self.tabs, self.active, &mut self.remembered)
        {
            self.msg = format!("Gagal menyimpan draft · {e}");
        }
    }

    fn show_top_bar(&mut self, ctx: &Context, size: Vec2, wide: bool) {
        let compact = is_phone(size);
        let active_unsaved = self.draft_unsaved(&self.tabs[self.active]);
        if compact {
            TopBottomPanel::top("top")
                .frame(
                    Frame::new()
                        .fill(colors().panel)
                        .inner_margin(Margin::symmetric(8, 6)),
                )
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    ui.spacing_mut().button_padding = vec2(9., 8.);
                    ui.horizontal(|ui| {
                        if drawer_menu_button(ui, None, self.dialog == 3)
                            .on_hover_text("Koleksi")
                            .clicked()
                        {
                            self.dialog = 3;
                        }
                        let env_label = self
                            .lib
                            .active_env()
                            .map(|e| e.name.as_str())
                            .unwrap_or("Env");
                        let env_w = (size.x - 242.).clamp(60., 140.);
                        if ui
                            .add_sized(
                                [env_w, 38.],
                                Button::new(RichText::new(env_label).color(colors().accent))
                                    .truncate(),
                            )
                            .clicked()
                        {
                            self.dialog = 11;
                            self.name_error.clear();
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add_sized([38., 38.], Button::new("⋯")).clicked() {
                                self.dialog = 34;
                            }
                            if ui
                                .add(
                                    Button::new(RichText::new("+").strong().color(colors().ink))
                                        .fill(colors().accent)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(8)
                                        .min_size(vec2(38., 38.)),
                                )
                                .clicked()
                            {
                                self.add(self.blank());
                            }
                            let save_btn = if active_unsaved {
                                Button::new(
                                    RichText::new("● Simpan").strong().color(colors().orange),
                                )
                                .stroke(Stroke::new(1.5_f32, colors().orange))
                                .min_size(vec2(66., 38.))
                            } else {
                                Button::new("Simpan").min_size(vec2(64., 38.))
                            };
                            if ui.add(save_btn).clicked() {
                                self.open_save_dialog();
                            }
                        });
                    });
                });
            return;
        }

        TopBottomPanel::top("top")
            .frame(
                Frame::new()
                    .fill(colors().panel)
                    .inner_margin(Margin::symmetric(14, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let drawer_open = (wide && self.side) || self.dialog == 3;
                    if drawer_menu_button(ui, Some("Koleksi"), drawer_open).clicked() {
                        if wide {
                            self.side = !self.side;
                        } else {
                            self.dialog = 3;
                        }
                    }
                    if size.x > 930. || (510. ..710.).contains(&size.x) {
                        ui.add_space(9.);
                        if let Some(logo) =
                            ctx.data(|data| data.get_temp::<TextureHandle>(Id::new("reqkit_logo")))
                        {
                            ui.add(Image::new((logo.id(), vec2(40., 40.))).corner_radius(9));
                        }
                        ui.label(RichText::new("ReqKit").strong().size(21.));
                    }
                    if size.x >= 710. {
                        self.tools(ui);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(primary("+ Baru")).clicked() {
                            self.add(self.blank());
                        }
                        let save_btn = if active_unsaved {
                            Button::new(RichText::new("● Simpan").strong().color(colors().orange))
                                .stroke(Stroke::new(1.5_f32, colors().orange))
                        } else {
                            Button::new("Simpan")
                        };
                        if ui.add(save_btn).clicked() {
                            self.open_save_dialog();
                        }
                        if ui.button("Impor / Ekspor").clicked() {
                            self.dialog = 2;
                            self.transfer.clear();
                        }
                    });
                });
            });
        if size.x < 710. {
            TopBottomPanel::top("tools").show(ctx, |ui| {
                ui.horizontal(|ui| self.tools(ui));
            });
        }
    }

    fn open_save_dialog(&mut self) {
        let id = &self.tabs[self.active].req.id;
        self.target = self
            .lib
            .requests
            .iter()
            .find(|r| &r.id == id)
            .map(|r| r.collection_id.clone())
            .unwrap_or_else(|| self.lib.collection.id.clone());
        self.ws.group = self.tabs[self.active].req.group_id.clone();
        self.dialog = 1;
    }

    fn phone_menu_dialog(&mut self, ctx: &Context, step: &mut Option<bool>) {
        if self.dialog != 34 {
            return;
        }
        let size = ctx.screen_rect().size();
        let mut close = false;
        let d = &self.tabs[self.active];
        let can_undo = d.can_step(false);
        let can_redo = d.can_step(true);
        let net = self.settings.network;

        let modal = Modal::new(Id::new("phone_menu")).show(ctx, |ui| {
            let w = modal_width(size, 360.);
            ui.set_width(w);
            ui.set_max_width(w);
            if modal_header(ui, "Menu", true) {
                close = true;
            }
            let full = ui.available_width();
            if ui
                .add_sized([full, 44.], Button::new("Riwayat"))
                .clicked()
            {
                match self.lib.history() {
                    Ok(rows) => {
                        self.ws.history = rows;
                        self.dialog = 14;
                        self.name_error.clear();
                    }
                    Err(e) => {
                        self.msg = e;
                        close = true;
                    }
                }
            }
            if ui
                .add_sized([full, 44.], Button::new("Cari cepat"))
                .clicked()
            {
                self.launch_commands();
            }
            if ui
                .add_sized([full, 44.], Button::new("Impor / Ekspor"))
                .clicked()
            {
                self.dialog = 2;
                self.transfer.clear();
            }
            let half = ((full - 8.) / 2.).max(100.);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(can_undo, Button::new("Undo").min_size(vec2(half, 44.)))
                    .clicked()
                {
                    *step = Some(false);
                    close = true;
                }
                if ui
                    .add_enabled(can_redo, Button::new("Redo").min_size(vec2(half, 44.)))
                    .clicked()
                {
                    *step = Some(true);
                    close = true;
                }
            });
            if ui
                .add_sized([full, 44.], Button::new("Pengaturan"))
                .clicked()
            {
                self.open_settings();
            }
            ui.add_space(4.);
            ui.colored_label(
                colors().dim,
                format!(
                    "ReqKit {} · Timeout {} dtk",
                    env!("CARGO_PKG_VERSION"),
                    net.seconds
                ),
            );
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

    fn show_status_bar(&mut self, ctx: &Context, size: Vec2, step: &mut Option<bool>) {
        if is_phone(size) {
            let unsaved = self.draft_unsaved(&self.tabs[self.active]);
            TopBottomPanel::bottom("status")
                .frame(
                    Frame::new()
                        .fill(colors().panel)
                        .inner_margin(Margin::symmetric(10, 4)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if !self.msg.is_empty() {
                            ui.add(
                                Label::new(
                                    RichText::new(&self.msg)
                                        .color(colors().text)
                                        .size(12.),
                                )
                                .truncate(),
                            );
                        } else {
                            if unsaved {
                                ui.label(
                                    RichText::new("● Belum disimpan")
                                        .strong()
                                        .color(colors().orange)
                                        .size(12.),
                                );
                            }
                            ui.label(
                                RichText::new(format!("{} dtk", self.settings.network.seconds))
                                    .color(colors().green)
                                    .size(12.),
                            );
                            ui.add(
                                Label::new(
                                    RichText::new(concat!("ReqKit ", env!("CARGO_PKG_VERSION")))
                                        .color(colors().dim)
                                        .size(12.),
                                )
                                .truncate(),
                            );
                        }
                    });
                });
            return;
        }

        TopBottomPanel::bottom("status")
            .frame(
                Frame::new()
                    .fill(colors().panel)
                    .inner_margin(Margin::symmetric(14, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Cari cepat").clicked() {
                        self.launch_commands();
                    }
                    if ui.button("Pengaturan").clicked() {
                        self.open_settings();
                    }
                    let d = &self.tabs[self.active];
                    for (redo, label) in [(false, "Undo"), (true, "Redo")] {
                        if ui
                            .add_enabled(d.can_step(redo), Button::new(label))
                            .clicked()
                        {
                            *step = Some(redo);
                        }
                    }
                    if size.x > 770. {
                        let net = self.settings.network;
                        ui.label(
                            RichText::new(format!("{} dtk", net.seconds))
                                .color(colors().green)
                                .size(12.),
                        );
                        if net.http1 {
                            ui.colored_label(colors().accent, "HTTP/1.1");
                        }
                        match net.tls {
                            crate::settings::Tls::V12 => {
                                ui.colored_label(colors().accent, "TLS 1.2");
                            }
                            crate::settings::Tls::V13 => {
                                ui.colored_label(colors().accent, "TLS 1.3");
                            }
                            _ => {}
                        }
                        if self.settings.enabled {
                            ui.colored_label(colors().accent, "Skrip global");
                        }
                    }
                    if self.draft_unsaved(&self.tabs[self.active]) {
                        ui.label(
                            RichText::new("● Belum disimpan")
                                .strong()
                                .color(colors().orange)
                                .size(12.),
                        );
                    }
                    ui.add(
                        Label::new(
                            RichText::new(if self.msg.is_empty() {
                                concat!(
                                    "ReqKit ",
                                    env!("CARGO_PKG_VERSION"),
                                    "   ·   Draft dan riwayat disimpan lokal tanpa enkripsi"
                                )
                            } else {
                                &self.msg
                            })
                            .color(colors().dim)
                            .size(12.),
                        )
                        .truncate(),
                    );
                });
            });
    }

    fn show_workspace(&mut self, ctx: &Context) {
        let compact = is_phone(ctx.screen_rect().size());
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(colors().bg)
                    .inner_margin(Margin::symmetric(if compact { 8 } else { 14 }, 6)),
            )
            .show(ctx, |ui| {
                let mut close = None;
                ScrollArea::horizontal().id_salt("tabs").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (i, d) in self.tabs.iter().enumerate() {
                            let name = if d.req.name.is_empty() {
                                "Baru"
                            } else {
                                &d.req.name
                            };
                            let unsaved = self.draft_unsaved(d);
                            if request_tab(
                                ui,
                                &format!(
                                    "{}  {}",
                                    if d.grpc.streaming() {
                                        "GRPC"
                                    } else if d.socket.active() {
                                        "WS"
                                    } else {
                                        method_label(&d.req)
                                    },
                                    name.chars().take(17).collect::<String>()
                                ),
                                self.active == i,
                                unsaved,
                                if d.grpc.streaming() {
                                    colors().blue
                                } else {
                                    request_badge_color(&d.req)
                                },
                            ) {
                                self.active = i;
                            }
                            if ui
                                .add_enabled(d.pending.is_none(), Button::new("×").small())
                                .clicked()
                            {
                                close = Some(i);
                            }
                            ui.separator();
                        }
                    });
                });
                if let Some(i) = close {
                    self.tabs.remove(i);
                    if self.tabs.is_empty() {
                        self.tabs.push(self.blank());
                    }
                    if i < self.active {
                        self.active -= 1;
                    }
                    self.active = self.active.min(self.tabs.len() - 1);
                }

                let (tab_id, ws, grpc, grpc_kind, locked_url) = {
                    let d = &self.tabs[self.active];
                    let address = if d.req.url.trim().starts_with("{{") {
                        rustman_core::template::substitute(
                            &d.req.url,
                            d.merged(self.lib.active_env()).ok().as_ref(),
                        )
                    } else {
                        d.req.url.clone()
                    };
                    let ws = d.socket.active() || is_socket(&address);
                    let grpc = !ws && (d.grpc.streaming() || is_grpc(&address));
                    let grpc_kind = d.grpc.active_kind();
                    let locked_url = d.socket.active() || d.grpc.streaming();
                    (d.req.id.clone(), ws, grpc, grpc_kind, locked_url)
                };
                ui.push_id(tab_id, |ui| {
                    {
                        let d = &mut self.tabs[self.active];
                        ui.horizontal(|ui| {
                            if compact {
                                ui.spacing_mut().item_spacing.x = 6.;
                            }
                            let method = &d.req.method;
                            let (badge_text, badge_color) = if ws {
                                ("WS", colors().accent)
                            } else if grpc {
                                ("GRPC", colors().blue)
                            } else {
                                (method.as_str(), method_color(method))
                            };
                            let method_w = if compact { 80. } else { 128. };
                            let choice = ui.add_sized(
                                [method_w, 44.],
                                Button::new(RichText::new(badge_text).strong().color(badge_color))
                                    .truncate(),
                            );
                            if !ws && !grpc {
                                let point =
                                    choice.rect.right_center() - vec2(if compact { 9. } else { 12. }, 0.);
                                ui.painter().add(Shape::convex_polygon(
                                    vec![
                                        point + vec2(-4.5, -2.5),
                                        point + vec2(4.5, -2.5),
                                        point + vec2(0., 2.5),
                                    ],
                                    method_color(method),
                                    Stroke::NONE,
                                ));
                            }
                            if !ws && !grpc && choice.clicked() {
                                self.dialog = 10;
                            }
                            let streaming_action =
                                ws || (grpc && (grpc_kind.is_streaming() || d.grpc.streaming()));
                            let btn_w = if compact {
                                if streaming_action { 84. } else { 52. }
                            } else if grpc && (grpc_kind.is_streaming() || d.grpc.streaming()) {
                                126.
                            } else {
                                107.
                            };
                            let spacing_x = ui.spacing().item_spacing.x;
                            let width = (ui.available_width() - btn_w - spacing_x).max(72.);
                            let url = ui.add_sized(
                                [width, 44.],
                                TextEdit::singleline(&mut d.req.url)
                                    .interactive(!locked_url)
                                    .hint_text("https://, wss://, grpc:// atau grpcs://")
                                    .margin(Margin::symmetric(10, 10)),
                            );
                            if !locked_url {
                                field(&url, &mut d.req.url, "URL", false, false);
                            }
                            let action_label = if d.socket.active() || d.grpc.streaming() {
                                "Putus"
                            } else if ws {
                                "Sambung"
                            } else if grpc && grpc_kind.is_streaming() {
                                if compact {
                                    if grpc_kind.client_streaming() {
                                        "Buka"
                                    } else {
                                        "Stream"
                                    }
                                } else if grpc_kind.client_streaming() {
                                    "Buka stream"
                                } else {
                                    "Mulai stream"
                                }
                            } else if d.pending.is_some() {
                                if compact { "…" } else { "Proses…" }
                            } else if compact {
                                "↗"
                            } else {
                                "Kirim  ↗"
                            };
                            let send_btn = if d.socket.active() || d.grpc.streaming() {
                                danger(action_label).min_size(vec2(btn_w, 44.))
                            } else {
                                primary(action_label).min_size(vec2(btn_w, 44.))
                            };
                            let send = ui.add_enabled(
                                d.pending.is_none() && d.files.pick.is_none(),
                                send_btn,
                            );
                            if d.pending.is_none()
                                && (send.clicked()
                                    || url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                            {
                                let res = if d.socket.active() {
                                    d.socket.toggle(String::new(), self.settings.network)
                                } else if ws {
                                    d.merged(self.lib.active_env()).and_then(|env| {
                                        let url = rustman_core::template::substitute(
                                            d.req.url.trim(),
                                            Some(&env),
                                        );
                                        d.socket.toggle(url, self.settings.network)
                                    })
                                } else if grpc && (d.grpc.streaming() || grpc_kind.is_streaming()) {
                                    let req = d.prepare();
                                    let env = d.merged(self.lib.active_env());
                                    match (req, env) {
                                        (Ok(r), Ok(e)) => {
                                            d.grpc.toggle_stream(r, Some(e), self.settings.network)
                                        }
                                        (Err(e), _) | (_, Err(e)) => Err(e),
                                    }
                                } else if grpc {
                                    d.send_grpc_unary(self.lib.active_env(), &self.settings)
                                } else {
                                    d.send_configured(self.lib.active_env(), &self.settings)
                                };
                                if res.is_ok()
                                    && compact
                                    && !ws
                                    && (!grpc || !grpc_kind.client_streaming())
                                {
                                    d.phone_response = true;
                                }
                                self.msg = res.err().unwrap_or_default();
                            }
                        });
                    }
                    let h = ui.available_height();
                    let across = self.settings.columns(ui.available_width());
                    if ws {
                        let active_env = self.lib.active_env();
                        live::socket(ui, &mut self.tabs[self.active], active_env, h);
                    } else if grpc {
                        self.show_grpc_workspace(ui);
                    } else if across {
                        if request::split_panels(
                            ui,
                            &mut self.tabs[self.active],
                            h,
                            &mut self.settings.split,
                        ) && let Err(e) = self.settings.save(&self.lib.db)
                        {
                            self.msg = e;
                        }
                    } else if compact {
                        let d = &mut self.tabs[self.active];
                        let badge = if d.pending.is_some() {
                            Some(("…".to_owned(), colors().accent))
                        } else if let Some(r) = &d.result {
                            let tag = if r.status > 0 {
                                r.status.to_string()
                            } else {
                                "Err".into()
                            };
                            Some((tag, if r.ok { colors().green } else { colors().fail }))
                        } else {
                            None
                        };
                        ui.add_space(2.);
                        pane_switcher(
                            ui,
                            &mut d.phone_response,
                            "Permintaan",
                            "Respons",
                            badge.as_ref().map(|(s, c)| (s.as_str(), *c)),
                        );
                        ui.add_space(4.);
                        let pane_h = ui.available_height().max(160.);
                        ScrollArea::vertical()
                            .id_salt(("phone_pane", d.phone_response, d.page))
                            .auto_shrink([false, false])
                            .max_height(pane_h)
                            .show(ui, |ui| {
                                if d.phone_response {
                                    response::show(ui, d, pane_h);
                                } else {
                                    request::request(ui, d, pane_h);
                                }
                            });
                    } else {
                        ScrollArea::vertical().id_salt("stack").show(ui, |ui| {
                            let each = ((h - 10.) / 2.).max(240.);
                            let d = &mut self.tabs[self.active];
                            request::request(ui, d, each);
                            response::show(ui, d, each);
                        });
                    }
                });
            });
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl App {
    pub fn tabs_for_picker(&self) -> Option<(String, String)> {
        self.tabs
            .iter()
            .find_map(|d| Some((d.req.id.clone(), d.files.pick.clone()?)))
    }

    pub fn file_result(&mut self, value: Result<Option<(String, String, Vec<u8>)>, String>) {
        let Some((req, id)) = self.waiting.take() else {
            return;
        };
        let total: usize = self.tabs.iter().map(|d| d.files.size()).sum();
        let Some(d) = self
            .tabs
            .iter_mut()
            .find(|d| d.req.id == req && d.files.pick.as_ref() == Some(&id))
        else {
            return;
        };
        d.files.pick = None;
        if id == grpc_ui::PROTO_PICK_MARKER {
            match value {
                Err(e) => d.grpc.proto_error = e,
                Ok(None) => {}
                Ok(Some((name, _, data))) => {
                    match crate::grpc::Schema::from_descriptor_or_proto(&name, &data) {
                        Ok(schema) => {
                            d.grpc.proto_name = name;
                            if let Ok(text) = String::from_utf8(data) {
                                d.grpc.proto_text = text;
                            }
                            d.grpc.apply_schema(schema, &mut d.req.url);
                            d.grpc.proto_error.clear();
                            d.grpc.show_proto_modal = false;
                            self.msg = "Skema gRPC berhasil dimuat.".into();
                        }
                        Err(e) => d.grpc.proto_error = e,
                    }
                }
            }
            return;
        }
        self.msg = match value {
            Err(e) => e,
            Ok(None) => "Pemilihan file dibatalkan.".into(),
            Ok(Some((name, mime, data))) => {
                if total - d.files.data.get(&id).map_or(0, Vec::len) + data.len() > 32 * 1024 * 1024
                {
                    "Total file semua tab maksimal 32 MiB.".into()
                } else {
                    match d.files.attach(&mut d.req, &id, name, mime, data) {
                        Ok(()) => "File siap dikirim.".into(),
                        Err(e) => e,
                    }
                }
            }
        };
        self.remembered.clear();
    }
}
