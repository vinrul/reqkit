use super::*;
use crate::settings::Theme;
use std::cell::Cell;

#[derive(Clone, Copy)]
pub(super) struct Colors {
    pub bg: Color32,
    pub panel: Color32,
    pub edge: Color32,
    pub accent: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub green: Color32,
    pub fail: Color32,
    pub ink: Color32,
    pub blue: Color32,
    pub orange: Color32,
    pub light: bool,
}

fn rgb(n: u32) -> Color32 {
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

pub(super) fn palette(t: Theme) -> Colors {
    use Theme::*;
    let [bg, panel, edge, accent, text, dim, green] = match t {
        Violet => [
            0x101017, 0x191923, 0x343345, 0xb9a2ff, 0xe3e1f4, 0xa3a1bb, 0x64e3be,
        ],
        Amber => [
            0x17130f, 0x241e18, 0x4c3e30, 0xffc45e, 0xffeed9, 0xc6b19b, 0x87dfa9,
        ],
        Midnight => [
            0x060d19, 0x0d1b30, 0x263e61, 0x68caff, 0xe2efff, 0x93adce, 0x53e0b9,
        ],
        Nord => [
            0x242933, 0x2e3440, 0x4c566a, 0x88c0d0, 0xeceff4, 0xb8c5db, 0xa3d9a0,
        ],
        Dracula => [
            0x20212b, 0x282a36, 0x494c63, 0xff79c6, 0xf8f8f2, 0xbab9dd, 0x50fa7b,
        ],
        Light => [
            0xf2f4fa, 0xffffff, 0xc9cfde, 0x6041bc, 0x202237, 0x58617a, 0x047356,
        ],
    }
    .map(rgb);
    let light = t == Light;
    Colors {
        bg,
        panel,
        edge,
        accent,
        text,
        dim,
        green,
        light,
        ink: if light { Color32::WHITE } else { bg },
        fail: rgb(if light { 0xb42239 } else { 0xff7785 }),
        orange: rgb(if light { 0xac4b06 } else { 0xffaa56 }),
        blue: rgb(if light { 0x08679c } else { 0x70caff }),
    }
}

// UI and native editor requests are drawn on the same render thread.
thread_local! {
    static CURRENT: Cell<Colors> = Cell::new(palette(Theme::default()));
}

pub(super) fn colors() -> Colors {
    CURRENT.get()
}

pub(super) fn apply(ctx: &Context, t: Theme) {
    let c = palette(t);
    CURRENT.set(c);
    let key = Id::new("reqkit_theme");
    if ctx.data(|d| d.get_temp::<Theme>(key)) == Some(t) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(key, t));

    let mut v = if c.light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    let radius = CornerRadius::same(8);
    let surface_hover = c
        .panel
        .lerp_to_gamma(c.accent, if c.light { 0.10 } else { 0.14 });
    let surface_active = c
        .panel
        .lerp_to_gamma(c.accent, if c.light { 0.18 } else { 0.24 });

    v.panel_fill = c.bg;
    v.window_fill = c.panel;
    v.window_corner_radius = CornerRadius::same(14);
    v.window_stroke = Stroke::new(1_f32, c.edge);
    v.window_shadow = epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if c.light { 36 } else { 110 }),
    };
    v.popup_shadow = epaint::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(if c.light { 28 } else { 90 }),
    };

    v.extreme_bg_color = c.bg;
    v.faint_bg_color = c.panel;
    v.selection.bg_fill = c.panel.lerp_to_gamma(c.accent, 0.24);
    v.selection.stroke = Stroke::new(1.5_f32, c.accent);

    v.widgets.noninteractive.corner_radius = radius;
    v.widgets.noninteractive.fg_stroke.color = c.text;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, c.edge);

    v.widgets.inactive.corner_radius = radius;
    v.widgets.inactive.fg_stroke.color = c.text;
    v.widgets.inactive.weak_bg_fill = c
        .panel
        .lerp_to_gamma(c.edge, if c.light { 0.22 } else { 0.42 });
    v.widgets.inactive.bg_fill = c
        .panel
        .lerp_to_gamma(c.edge, if c.light { 0.22 } else { 0.42 });
    v.widgets.inactive.bg_stroke = Stroke::new(1_f32, c.edge);

    v.widgets.hovered.corner_radius = radius;
    v.widgets.hovered.fg_stroke.color = c.text;
    v.widgets.hovered.weak_bg_fill = surface_hover;
    v.widgets.hovered.bg_fill = surface_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, c.accent.gamma_multiply(0.7));
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.corner_radius = radius;
    v.widgets.active.fg_stroke.color = c.text;
    v.widgets.active.weak_bg_fill = surface_active;
    v.widgets.active.bg_fill = surface_active;
    v.widgets.active.bg_stroke = Stroke::new(1.5_f32, c.accent);
    v.widgets.active.expansion = 0.0;

    v.widgets.open.corner_radius = radius;
    v.widgets.open.fg_stroke.color = c.text;
    v.widgets.open.weak_bg_fill = surface_hover;
    v.widgets.open.bg_fill = surface_hover;
    v.widgets.open.bg_stroke = Stroke::new(1_f32, c.accent);

    v.hyperlink_color = c.accent;
    ctx.set_visuals(v);
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub(crate) fn editor_colors() -> [i32; 7] {
    let c = colors();
    [c.bg, c.text, c.dim, c.accent, c.green, c.orange, c.blue]
        .map(|x| i32::from_be_bytes([255, x.r(), x.g(), x.b()]))
}
