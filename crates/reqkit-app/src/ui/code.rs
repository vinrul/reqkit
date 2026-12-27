use super::*;
use crate::viewer::{Start, Viewer};
use egui::text::{CCursor, LayoutJob, TextFormat};
use std::ops::Range;

fn numbered(
    font: FontId,
    text: &str,
    start: Start,
    json: bool,
    hit: Option<Range<usize>>,
) -> (LayoutJob, Option<usize>) {
    let mut job = LayoutJob::default();

    let normal = colors().text;
    let mut state = start.lex;
    let mut cursor = None;
    let mut line = start.line;
    let width = (line + text.bytes().filter(|c| *c == b'\n').count())
        .to_string()
        .len()
        .max(2);
    let mut offset = 0;
    for row in text.split_inclusive('\n') {
        job.append(
            &format!("{line:>width$}  "),
            0.,
            TextFormat::simple(font.clone(), colors().dim),
        );
        let mut chars = row.char_indices().peekable();
        while let Some((begin, c)) = chars.next() {
            let color = if !json {
                while chars.next().is_some() {}
                normal
            } else if state.quoted || c == '"' {
                state.step(c);
                while state.quoted {
                    let Some((_, next)) = chars.next() else { break };
                    state.step(next);
                }
                let end = chars.peek().map_or(row.len(), |(i, _)| *i);
                if row[end..].trim_start().starts_with(':') {
                    colors().accent
                } else {
                    colors().green
                }
            } else if c.is_ascii_digit() || c == '-' {
                while chars
                    .next_if(|(_, v)| v.is_ascii_digit() || ".eE+-".contains(*v))
                    .is_some()
                {}
                colors().orange
            } else if c.is_ascii_alphabetic() {
                while chars.next_if(|(_, v)| v.is_ascii_alphabetic()).is_some() {}
                colors().blue
            } else {
                while chars
                    .next_if(|(_, v)| !v.is_ascii_alphanumeric() && *v != '"' && *v != '-')
                    .is_some()
                {}
                normal
            };
            let end = chars.peek().map_or(row.len(), |(i, _)| *i);
            let fmt = TextFormat::simple(font.clone(), color);
            let base = start.offset + offset;
            if let Some(h) = &hit {
                let a = begin.max(h.start.saturating_sub(base));
                let b = end.min(h.end.saturating_sub(base));
                if a < b {
                    job.append(&row[begin..a], 0., fmt.clone());
                    cursor.get_or_insert_with(|| job.text.chars().count());
                    let mut mark = TextFormat::simple(font.clone(), Color32::BLACK);
                    mark.background = Color32::from_rgb(255, 214, 100);
                    job.append(&row[a..b], 0., mark);
                    job.append(&row[b..end], 0., fmt);
                    continue;
                }
            }
            job.append(&row[begin..end], 0., fmt);
        }
        line += 1;
        offset += row.len();
    }
    (job, cursor)
}

fn navigate(ui: &mut Ui, enabled: bool, down: bool) -> bool {
    let response = ui.add_enabled(enabled, Button::new("").min_size(vec2(42., 40.)));
    let center = response.rect.center();
    let direction = if down { 1. } else { -1. };
    ui.painter().add(Shape::line(
        vec![
            center + vec2(-7., -3. * direction),
            center + vec2(0., 4. * direction),
            center + vec2(7., -3. * direction),
        ],
        Stroke::new(
            2_f32,
            if enabled {
                colors().accent
            } else {
                colors().dim
            },
        ),
    ));
    response.clicked()
}

fn layout_code(ui: &mut Ui, mut job: LayoutJob) -> (Pos2, std::sync::Arc<Galley>) {
    let width = ui.available_width().max(20.);
    job.wrap.max_width = width;
    job.wrap.break_anywhere = true;
    job.justify = false;
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    let (_, rect) = ui.allocate_space(vec2(width, galley.size().y));
    (rect.min, galley)
}

pub fn show(ui: &mut Ui, v: &mut Viewer, text: &str, mode: u8, h: f32, page_copy: bool) {
    let top = ui.cursor().top();
    if v.searching {
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 211.).max(90.);
            let r = ui.add_sized(
                [w, 40.],
                TextEdit::singleline(&mut v.query)
                    .hint_text("Cari teks")
                    .margin(8),
            );
            field(&r, &mut v.query, "Cari teks", false, false);
            v.sync(text, mode);
            ui.label(if v.count == 0 {
                "0/0".into()
            } else {
                format!("{}/{}", v.index + 1, v.count)
            });
            if navigate(ui, v.count > 0, false) {
                v.select(text, v.index + v.count - 1);
            }
            if navigate(ui, v.count > 0, true) {
                v.select(text, v.index + 1);
            }
        });
    } else {
        v.sync(text, mode);
    }
    if v.pages.len() > 1 || page_copy {
        ui.horizontal_wrapped(|ui| {
            if v.pages.len() > 3 && ui.add_enabled(v.page > 0, Button::new("«")).clicked() {
                v.page = 0;
                v.jump = true;
            }
            if ui.add_enabled(v.page > 0, Button::new("‹")).clicked() {
                v.page -= 1;
                v.jump = true;
            }
            ui.label(format!("Hal. {} / {}", v.page + 1, v.pages.len()));
            if ui
                .add_enabled(v.page + 1 < v.pages.len(), Button::new("›"))
                .clicked()
            {
                v.page += 1;
                v.jump = true;
            }
            if v.pages.len() > 3
                && ui
                    .add_enabled(v.page + 1 < v.pages.len(), Button::new("»"))
                    .clicked()
            {
                v.page = v.pages.len() - 1;
                v.jump = true;
            }
            if page_copy && ui.button("Salin halaman").clicked() {
                let end = v.pages.get(v.page + 1).map_or(text.len(), |p| p.offset);
                ui.ctx()
                    .copy_text(text[v.pages[v.page].offset..end].to_owned());
            }
        });
    }
    let height = (h - 126. - (ui.cursor().top() - top)).max(64.);
    let range = v.range(text);
    let json = mode != 2 && text.trim_start().starts_with(['{', '[']);
    let (job, cursor) = numbered(
        TextStyle::Monospace.resolve(ui.style()),
        &text[range],
        v.pages[v.page],
        json,
        v.hit.clone(),
    );
    let mut area = ScrollArea::vertical()
        .id_salt(("response", mode))
        .max_height(height);
    if v.jump {
        area = area.vertical_scroll_offset(0.);
    }
    area.show(ui, |ui| {
        let (pos, galley) = layout_code(ui, job);
        if v.jump {
            if let Some(index) = cursor {
                let rect = galley
                    .pos_from_ccursor(CCursor::new(index))
                    .translate(pos.to_vec2());
                ui.scroll_to_rect(rect, Some(Align::Center));
            }
            v.jump = false;
        }
        ui.painter().galley(pos, galley, Color32::WHITE);
    });
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn json_body(ui: &mut Ui, text: &mut String, h: f32) {
    let inner = Frame::new()
        .fill(colors().bg)
        .stroke(Stroke::new(1_f32, colors().edge))
        .inner_margin(10)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height((h - 28.).max(60.));
            if text.is_empty() {
                ui.colored_label(colors().dim, "Ketuk untuk menulis JSON");
            } else {
                let preview = rustman_core::text::head_capped(text, crate::viewer::PAGE);
                let (job, _) = numbered(
                    TextStyle::Monospace.resolve(ui.style()),
                    preview,
                    Start {
                        line: 1,
                        ..Default::default()
                    },
                    true,
                    None,
                );
                ScrollArea::vertical()
                    .id_salt("json_preview")
                    .max_height((h - 28.).max(60.))
                    .show(ui, |ui| {
                        let (pos, galley) = layout_code(ui, job);
                        ui.painter().galley(pos, galley, Color32::WHITE);
                        if preview.len() != text.len() {
                            ui.colored_label(colors().dim, "Ketuk untuk membuka seluruh JSON");
                        }
                    });
            }
        });
    let r = ui.interact(
        inner.response.rect,
        ui.id().with("body_json"),
        Sense::click(),
    );
    field(&r, text, "Body JSON", true, false);
}
