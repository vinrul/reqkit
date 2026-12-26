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
thread_local! {static CURRENT:Cell<Colors>=Cell::new(palette(Theme::default()));}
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
    v.panel_fill = c.bg;
    v.window_fill = c.panel;
    v.extreme_bg_color = c.bg;
    v.faint_bg_color = c.panel;
    v.selection.bg_fill = c.panel.lerp_to_gamma(c.accent, 0.27);
    v.selection.stroke = Stroke::new(1_f32, c.accent);
    v.widgets.noninteractive.fg_stroke.color = c.text;
    v.widgets.inactive.fg_stroke.color = c.text;
    v.widgets.inactive.weak_bg_fill = c.panel.lerp_to_gamma(c.edge, 0.55);
    v.widgets.inactive.bg_stroke = Stroke::new(1_f32, c.edge);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, c.edge);
    v.hyperlink_color = c.accent;
    ctx.set_visuals(v)
}
#[cfg(target_os = "android")]
pub(crate) fn editor_colors() -> [i32; 7] {
    let c = colors();
    [c.bg, c.text, c.dim, c.accent, c.green, c.orange, c.blue]
        .map(|x| i32::from_be_bytes([255, x.r(), x.g(), x.b()]))
}
