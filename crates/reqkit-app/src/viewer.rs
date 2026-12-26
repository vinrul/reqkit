use std::ops::Range;
pub const LIMIT: usize = 10 * 1024 * 1024;
pub const PAGE: usize = 4096;

// Validate without building an object tree. Only whitespace outside strings
// changes, so duplicate names, key order, escapes and number literals survive.
pub fn prettify(input: &str) -> Result<String, String> {
    serde_json::from_str::<serde::de::IgnoredAny>(input).map_err(|e| {
        format!(
            "JSON tidak valid · baris {}, kolom {} · {}",
            e.line(),
            e.column().max(1),
            e.to_string().split(" at line").next().unwrap_or_default()
        )
    })?;
    let mut out = String::with_capacity(input.len().min(LIMIT));
    let mut depth = 0;
    let mut state = Lex::default();
    let mut prev = ' ';
    for c in input.chars() {
        if out.len() > 16 * 1024 * 1024 {
            return Err("Hasil format melebihi 16 MiB.".into());
        }
        if state.quoted {
            out.push(c);
            state.step(c);
            continue;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        let closing = matches!(c, ']' | '}');
        let opening = matches!(prev, '[' | '{');
        if closing {
            depth -= 1;
        }
        if (closing && !opening) || (!closing && (opening || prev == ',')) {
            out.push('\n');
            for _ in 0..depth {
                out.push_str("  ")
            }
        }
        out.push(c);
        match c {
            ':' => out.push(' '),
            '[' | '{' => depth += 1,
            '"' => state.step(c),
            _ => {}
        }
        prev = c;
    }
    Ok(out)
}

#[derive(Clone, Copy, Default)]
pub struct Lex {
    pub quoted: bool,
    pub escape: bool,
}
impl Lex {
    pub fn step(&mut self, c: char) {
        if self.escape {
            self.escape = false
        } else if c == '\\' && self.quoted {
            self.escape = true
        } else if c == '"' {
            self.quoted = !self.quoted
        }
    }
}
#[derive(Clone, Copy, Default)]
pub struct Start {
    pub offset: usize,
    pub line: usize,
    pub lex: Lex,
}
#[derive(Default)]
pub struct Viewer {
    mode: Option<u8>,
    pub pages: Vec<Start>,
    pub page: usize,
    pub searching: bool,
    pub query: String,
    previous: String,
    checkpoints: Vec<usize>,
    pub count: usize,
    pub index: usize,
    pub hit: Option<Range<usize>>,
    pub jump: bool,
}
impl Viewer {
    pub fn sync(&mut self, text: &str, mode: u8) {
        let changed = self.mode != Some(mode);
        if changed {
            self.mode = Some(mode);
            self.pages.clear();
            self.page = 0;
            self.jump = true;
            let mut pos = Start {
                line: 1,
                ..Default::default()
            };
            self.pages.push(pos);
            let mut start = pos;
            for (i, c) in text.char_indices() {
                if i + c.len_utf8() - start.offset > PAGE || pos.line - start.line >= 96 {
                    pos.offset = i;
                    self.pages.push(pos);
                    start = pos;
                }
                if c == '\n' {
                    pos.line += 1;
                }
                pos.lex.step(c);
            }
        }
        if changed || self.query != self.previous {
            self.previous.clone_from(&self.query);
            self.count = 0;
            self.index = 0;
            self.hit = None;
            self.checkpoints.clear();
            if !self.query.is_empty() {
                for (i, _) in text.match_indices(&self.query) {
                    if self.count.is_multiple_of(256) {
                        self.checkpoints.push(i);
                    }
                    self.count += 1;
                }
                if self.count != 0 {
                    self.select(text, 0);
                }
            }
        }
    }
    pub fn select(&mut self, text: &str, index: usize) {
        if self.count == 0 {
            return;
        }
        self.index = index % self.count;
        let base = self.checkpoints[self.index / 256];
        if let Some((delta, _)) = text[base..]
            .match_indices(&self.query)
            .nth(self.index % 256)
        {
            let offset = base + delta;
            self.hit = Some(offset..offset + self.query.len());
            self.page = self.pages.partition_point(|p| p.offset <= offset) - 1;
            self.jump = true;
        }
    }
    pub fn range(&self, text: &str) -> Range<usize> {
        let start = self.pages[self.page].offset;
        let mut end = self
            .pages
            .get(self.page + 1)
            .map_or(text.len(), |p| p.offset);
        if let Some(h) = &self.hit
            && (start..end).contains(&h.start)
            && h.end > end
        {
            end += rustman_core::text::head_capped(&text[end..h.end], PAGE).len();
        }
        start..end
    }
}
