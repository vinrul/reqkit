use super::theme::colors;
use egui::*;
use rustman_core::domain::{collection::SavedRequest, request::HttpMethod};
use std::ops::RangeInclusive;

pub fn configure(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Noto".into(),
        FontData::from_static(
            include_bytes!("../../../../assets/fonts/NotoSans-Regular.ttf").as_slice(),
        )
        .into(),
    );
    fonts.font_data.insert(
        "JetBrains".into(),
        FontData::from_static(
            include_bytes!("../../../../assets/fonts/JetBrainsMono-Regular.ttf").as_slice(),
        )
        .into(),
    );
    let proportional = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
    proportional.insert(0, "Noto".into());
    // JetBrains Mono covers arrows, checkmarks, and bullets absent from Noto Sans.
    proportional.insert(1, "JetBrains".into());
    fonts
        .families
        .get_mut(&FontFamily::Monospace)
        .unwrap()
        .insert(0, "JetBrains".into());
    ctx.set_fonts(fonts);

    let logo = ctx.load_texture(
        "ReqKit",
        ColorImage::from_rgb(
            [128, 128],
            include_bytes!("../../../../assets/icons/reqkit.rgb"),
        ),
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|data| data.insert_temp(Id::new("reqkit_logo"), logo));

    let mut style = Style::default();
    style.spacing.interact_size = vec2(40., 40.);
    style.spacing.item_spacing = vec2(8., 10.);
    style.spacing.button_padding = vec2(14., 8.);
    style.spacing.window_margin = Margin::same(18);
    style.spacing.combo_width = 110.;
    style.spacing.scroll.bar_width = 7.;
    for text_style in [TextStyle::Button, TextStyle::Body] {
        style
            .text_styles
            .insert(text_style, FontId::proportional(15.));
    }
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(20.));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(14.));
    ctx.set_style(style);
}

pub(super) fn panel() -> Frame {
    Frame::new()
        .fill(colors().panel)
        .stroke(Stroke::new(1_f32, colors().edge))
        .inner_margin(12)
        .corner_radius(12)
}

pub(super) fn primary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).strong().color(colors().ink))
        .fill(colors().accent)
        .stroke(Stroke::NONE)
        .corner_radius(8)
        .min_size(vec2(88., 40.))
}

pub(super) fn danger(label: &str) -> Button<'_> {
    let fill = colors()
        .panel
        .lerp_to_gamma(colors().fail, if colors().light { 0.12 } else { 0.18 });
    Button::new(RichText::new(label).strong().color(colors().fail))
        .fill(fill)
        .stroke(Stroke::new(1_f32, colors().fail.gamma_multiply(0.65)))
        .corner_radius(8)
        .min_size(vec2(88., 40.))
}

pub(super) fn secondary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(colors().text))
        .corner_radius(8)
        .min_size(vec2(82., 40.))
}

/// Crisp vector close button (`X`) independent of font glyph coverage.
pub(super) fn close_icon_button(ui: &mut Ui, enabled: bool) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(36., 36.), Sense::click());
        let painter = ui.painter();
        if response.hovered() && enabled {
            painter.rect_filled(
                rect,
                8.,
                colors()
                    .panel
                    .lerp_to_gamma(colors().edge, if colors().light { 0.35 } else { 0.55 }),
            );
        }
        let color = if !enabled {
            colors().dim.gamma_multiply(0.45)
        } else if response.hovered() {
            colors().text
        } else {
            colors().dim
        };
        let c = rect.center();
        let d = 5.5;
        let stroke = Stroke::new(2_f32, color);
        painter.line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], stroke);
        painter.line_segment([pos2(c.x + d, c.y - d), pos2(c.x - d, c.y + d)], stroke);
        response.clicked()
    })
    .inner
}

/// Crisp vector up/down arrow button for touch reordering.
pub(super) fn arrow_icon_button(ui: &mut Ui, up: bool, enabled: bool) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(38., 42.), Sense::click());
        let painter = ui.painter();
        let bg = if !enabled {
            colors().bg.gamma_multiply(0.6)
        } else if response.hovered() {
            colors().panel.lerp_to_gamma(colors().accent, 0.16)
        } else {
            colors()
                .panel
                .lerp_to_gamma(colors().edge, if colors().light { 0.22 } else { 0.42 })
        };
        let border = if enabled && response.hovered() {
            colors().accent.gamma_multiply(0.8)
        } else {
            colors().edge
        };
        painter.rect_filled(rect, 8., bg);
        painter.rect_stroke(rect, 8., Stroke::new(1_f32, border), StrokeKind::Inside);

        let color = if enabled {
            colors().text
        } else {
            colors().dim.gamma_multiply(0.4)
        };
        let c = rect.center();
        let stroke = Stroke::new(2_f32, color);
        let dir = if up { -1.0_f32 } else { 1.0_f32 };
        // Vertical stem + crisp chevron head
        painter.line_segment([pos2(c.x, c.y - 6.0), pos2(c.x, c.y + 6.0)], stroke);
        let tip = pos2(c.x, c.y + 6.0 * dir);
        painter.line_segment([tip, pos2(c.x - 4.8, c.y + 1.2 * dir)], stroke);
        painter.line_segment([tip, pos2(c.x + 4.8, c.y + 1.2 * dir)], stroke);
        response.clicked()
    })
    .inner
}

/// Consistent modal header with title and optional right-side close button.
pub(super) fn modal_header(ui: &mut Ui, title: &str, close_enabled: bool) -> bool {
    let mut closed = false;
    ui.horizontal(|ui| {
        ui.heading(RichText::new(title).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if close_icon_button(ui, close_enabled) {
                closed = true;
            }
        });
    });
    ui.add_space(2.);
    ui.separator();
    ui.add_space(4.);
    closed
}

/// Consistent horizontal action footer (secondary on left, primary/destructive on right).
pub(super) fn modal_footer(ui: &mut Ui, add_actions: impl FnOnce(&mut Ui)) {
    ui.add_space(6.);
    ui.separator();
    ui.add_space(4.);
    ui.with_layout(Layout::right_to_left(Align::Center), add_actions);
}

/// Modern touch-friendly slider with rounded accent track, halo thumb, and value pill.
pub(super) fn modern_slider(
    ui: &mut Ui,
    value: &mut u32,
    range: RangeInclusive<u32>,
    suffix: &str,
    logarithmic: bool,
) -> bool {
    let min = *range.start();
    let max = *range.end();
    if min >= max {
        return false;
    }
    let old = *value;
    let clamped = old.clamp(min, max);

    let to_t = |v: u32| -> f32 {
        if logarithmic {
            let lo = f64::from(min).ln_1p();
            let hi = f64::from(max).ln_1p();
            if (hi - lo).abs() < f64::EPSILON {
                0.0
            } else {
                ((f64::from(v).ln_1p() - lo) / (hi - lo)).clamp(0.0, 1.0) as f32
            }
        } else {
            ((v - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
        }
    };
    let from_t = |t: f32| -> u32 {
        let t = f64::from(t.clamp(0.0, 1.0));
        let raw = if logarithmic {
            let lo = f64::from(min).ln_1p();
            let hi = f64::from(max).ln_1p();
            (lo + (hi - lo) * t).exp_m1().round()
        } else {
            f64::from(min) + f64::from(max - min) * t
        };
        (raw.round() as i64).clamp(i64::from(min), i64::from(max)) as u32
    };

    let pill_w = if suffix.is_empty() { 58. } else { 96. };
    ui.horizontal(|ui| {
        let track_w = (ui.available_width() - pill_w - 10.).max(110.);
        let (rect, response) = ui.allocate_exact_size(vec2(track_w, 38.), Sense::click_and_drag());
        let pad = 12.;
        let left = rect.left() + pad;
        let right = (rect.right() - pad).max(left + 1.);

        if (response.dragged() || response.clicked())
            && let Some(pos) = response.interact_pointer_pos()
        {
            let t = ((pos.x - left) / (right - left)).clamp(0.0, 1.0);
            *value = from_t(t);
            ui.ctx().request_repaint();
        }

        let t = to_t((*value).clamp(min, max));
        let center_y = rect.center().y;
        let thumb_x = left + (right - left) * t;
        let painter = ui.painter();

        let track_bg = colors()
            .panel
            .lerp_to_gamma(colors().edge, if colors().light { 0.65 } else { 0.9 });
        let full_track =
            Rect::from_min_max(pos2(left, center_y - 3.5), pos2(right, center_y + 3.5));
        painter.rect_filled(full_track, 3.5, track_bg);

        if thumb_x > left + 1. {
            let active_track =
                Rect::from_min_max(pos2(left, center_y - 3.5), pos2(thumb_x, center_y + 3.5));
            painter.rect_filled(active_track, 3.5, colors().accent);
        }

        let thumb = pos2(thumb_x, center_y);
        if response.hovered() || response.dragged() {
            painter.circle_filled(thumb, 15.5, colors().accent.gamma_multiply(0.22));
        }
        let thumb_fill = if colors().light {
            Color32::WHITE
        } else {
            colors().text
        };
        painter.circle_filled(thumb, 9.5, thumb_fill);
        painter.circle_stroke(thumb, 9.5, Stroke::new(2.5_f32, colors().accent));

        let text = if suffix.is_empty() {
            value.to_string()
        } else {
            format!("{value}{suffix}")
        };
        Frame::new()
            .fill(colors().bg)
            .stroke(Stroke::new(1_f32, colors().edge))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_min_width((pill_w - 22.).max(32.));
                ui.with_layout(
                    Layout::centered_and_justified(Direction::LeftToRight),
                    |ui| {
                        ui.label(
                            RichText::new(text)
                                .monospace()
                                .strong()
                                .size(13.)
                                .color(colors().text),
                        );
                    },
                );
            });
    });

    *value != clamped
}

/// Modern progress bar with rounded pill track and accent fill.
pub(super) fn modern_progress(ui: &mut Ui, fraction: f32, label: &str) {
    let frac = fraction.clamp(0.0, 1.0);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 28.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8., colors().bg);
    painter.rect_stroke(
        rect,
        8.,
        Stroke::new(1_f32, colors().edge),
        StrokeKind::Inside,
    );
    if frac > 0.0 {
        let fill = Rect::from_min_max(
            rect.min,
            pos2(rect.left() + rect.width() * frac, rect.max.y),
        );
        painter.rect_filled(fill, 8., colors().accent.gamma_multiply(0.32));
        let bar = Rect::from_min_max(
            pos2(rect.left(), rect.max.y - 3.),
            pos2(rect.left() + rect.width() * frac, rect.max.y),
        );
        painter.rect_filled(bar, 2., colors().accent);
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.),
        colors().text,
    );
}

pub(super) fn is_socket(url: &str) -> bool {
    url.trim()
        .split_once("://")
        .is_some_and(|(x, _)| x.eq_ignore_ascii_case("ws") || x.eq_ignore_ascii_case("wss"))
}

pub(super) fn is_grpc(url: &str) -> bool {
    crate::grpc::is_grpc(url)
}

pub(super) fn method_label(r: &SavedRequest) -> &str {
    if is_grpc(&r.url) {
        "GRPC"
    } else if is_socket(&r.url) {
        "WS"
    } else {
        r.method.as_str()
    }
}

pub(super) fn request_badge_color(r: &SavedRequest) -> Color32 {
    if is_grpc(&r.url) {
        colors().blue
    } else if is_socket(&r.url) {
        colors().accent
    } else {
        method_color(&r.method)
    }
}

pub(super) fn method_color(m: &HttpMethod) -> Color32 {
    match m {
        HttpMethod::Get => colors().green,
        HttpMethod::Post => colors().orange,
        HttpMethod::Put => colors().blue,
        HttpMethod::Patch => {
            if colors().light {
                Color32::from_rgb(122, 54, 174)
            } else {
                Color32::from_rgb(198, 148, 255)
            }
        }
        HttpMethod::Delete => colors().fail,
        HttpMethod::Head => {
            if colors().light {
                Color32::from_rgb(136, 95, 0)
            } else {
                Color32::from_rgb(255, 220, 105)
            }
        }
        HttpMethod::Options => {
            if colors().light {
                Color32::from_rgb(167, 39, 110)
            } else {
                Color32::from_rgb(255, 152, 206)
            }
        }
    }
}

pub(super) fn tab(ui: &mut Ui, text: &str, selected: bool) -> bool {
    colored_tab(
        ui,
        text,
        selected,
        if selected {
            colors().accent
        } else {
            colors().dim
        },
    )
}

pub(super) fn colored_tab(ui: &mut Ui, text: &str, selected: bool, color: Color32) -> bool {
    let r =
        ui.add(Button::new(RichText::new(format!(" {text} ")).size(14.).color(color)).frame(false));
    if selected {
        ui.painter().hline(
            r.rect.x_range(),
            r.rect.bottom(),
            Stroke::new(2.5_f32, color),
        );
    }
    r.clicked()
}

pub(super) fn request_tab(
    ui: &mut Ui,
    text: &str,
    selected: bool,
    unsaved: bool,
    color: Color32,
) -> bool {
    let label = if unsaved {
        format!(" {text}     ")
    } else {
        format!(" {text} ")
    };
    let r = ui.add(Button::new(RichText::new(label).size(14.).color(color)).frame(false));
    if unsaved {
        let dot = pos2(r.rect.right() - 8., r.rect.center().y);
        ui.painter().circle_filled(dot, 3.8, colors().orange);
    }
    if selected {
        ui.painter().hline(
            r.rect.x_range(),
            r.rect.bottom(),
            Stroke::new(2.5_f32, color),
        );
    }
    r.clicked()
}

#[allow(unused_variables, clippy::ptr_arg)]
pub(super) fn field(
    response: &Response,
    text: &mut String,
    hint: &str,
    multiline: bool,
    password: bool,
) {
    #[cfg(target_os = "android")]
    crate::android::field(response, text, hint, multiline, password);
}

pub(super) fn edit(ui: &mut Ui, text: &mut String, hint: &str) {
    let response = ui.add(
        TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(12, 10)),
    );
    field(&response, text, hint, false, false);
}

pub(super) fn area(ui: &mut Ui, text: &mut String, hint: &str, height: f32) {
    ScrollArea::vertical()
        .id_salt(hint)
        .max_height(height.max(70.))
        .show(ui, |ui| {
            let response = ui.add_sized(
                [ui.available_width(), height.max(70.)],
                TextEdit::multiline(text)
                    .id_salt(hint)
                    .font(TextStyle::Monospace)
                    .margin(12)
                    .hint_text(hint),
            );
            field(&response, text, hint, true, false);
        });
}
