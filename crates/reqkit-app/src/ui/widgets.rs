use super::theme::colors;
use egui::*;
use rustman_core::domain::{collection::SavedRequest, request::HttpMethod};

pub fn configure(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (family, name, data) in [
        (
            FontFamily::Proportional,
            "Noto",
            include_bytes!("../../../../assets/fonts/NotoSans-Regular.ttf").as_slice(),
        ),
        (
            FontFamily::Monospace,
            "JetBrains",
            include_bytes!("../../../../assets/fonts/JetBrainsMono-Regular.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(data).into());
        fonts
            .families
            .get_mut(&family)
            .unwrap()
            .insert(0, name.into());
    }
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
    style.spacing.item_spacing = vec2(7., 8.);
    style.spacing.button_padding = vec2(11., 6.);
    style.spacing.combo_width = 105.;
    style.spacing.scroll.bar_width = 7.;
    for text_style in [TextStyle::Button, TextStyle::Body] {
        style
            .text_styles
            .insert(text_style, FontId::proportional(15.));
    }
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
        .corner_radius(10)
}

pub(super) fn primary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).strong().color(colors().ink))
        .fill(colors().accent)
        .corner_radius(7)
}

pub(super) fn is_socket(url: &str) -> bool {
    url.trim()
        .split_once("://")
        .is_some_and(|(x, _)| x.eq_ignore_ascii_case("ws") || x.eq_ignore_ascii_case("wss"))
}

pub(super) fn method_label(r: &SavedRequest) -> &str {
    if is_socket(&r.url) {
        "WS"
    } else {
        r.method.as_str()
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
        ui.painter()
            .hline(r.rect.x_range(), r.rect.bottom(), Stroke::new(2_f32, color));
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
        format!(" {text}   ")
    } else {
        format!(" {text} ")
    };
    let r = ui.add(Button::new(RichText::new(label).size(14.).color(color)).frame(false));
    if unsaved {
        let dot = pos2(r.rect.right() - 7., r.rect.center().y);
        ui.painter().circle_filled(dot, 3.8, colors().orange);
    }
    if selected {
        ui.painter()
            .hline(r.rect.x_range(), r.rect.bottom(), Stroke::new(2_f32, color));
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
            .margin(Margin::symmetric(10, 10)),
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
