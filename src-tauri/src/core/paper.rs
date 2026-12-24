// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Lays letters and reports out on pages and writes them as PDF. Text stays text, so the
//! result can be searched and copied, and every page can carry a running number.
use super::flow::{Align, Block, Style, Text};
use krilla::Document;
use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect, Size};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use parley::layout::Alignment;
use parley::style::{FontFamily, FontFamilyName, FontStyle, FontWeight, GenericFamily, LineHeight, OverflowWrap, StyleProperty};
use parley::{FontContext, Layout, LayoutContext};
use std::borrow::Cow;
use std::collections::HashMap;

const MARGIN: f32 = 54.0;
const FOOT: f32 = 36.0;
const BODY: f32 = 10.5;
pub const INK: [u8; 3] = [32, 34, 38];
pub const SOFT: [u8; 3] = [96, 100, 108];
pub const BLUE: [u8; 3] = [31, 78, 158];
pub const RED: [u8; 3] = [200, 53, 46];

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Sheet {
    #[default]
    A4,
    Letter,
}
impl Sheet {
    fn size(self) -> (f32, f32) {
        match self {
            Self::A4 => (595.28, 841.89),
            Self::Letter => (612.0, 792.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Serif,
    Sans,
    Mono,
}

/// The look of one run: colour, and an index into the page's links plus one.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Ink {
    color: [u8; 3],
    under: bool,
    strike: bool,
    link: usize,
}

enum Op {
    Glyphs { at: Point, glyphs: Vec<KrillaGlyph>, font: Font, text: std::rc::Rc<str>, size: f32, color: [u8; 3] },
    Fill { rect: Rect, color: [u8; 3] },
    Picture { at: Point, image: Image, size: Size },
    Link { rect: Rect, url: String },
}

/// Finding the system's fonts takes a moment, so one set serves many documents.
pub struct Fonts {
    context: FontContext,
    layout: LayoutContext<Ink>,
    known: HashMap<(u64, u32), Font>,
}
impl Default for Fonts {
    fn default() -> Self {
        Self { context: FontContext::default(), layout: LayoutContext::new(), known: HashMap::new() }
    }
}

pub struct Paper<'f> {
    fonts: &'f mut Fonts,
    doc: Document,
    size: (f32, f32),
    ops: Vec<Op>,
    y: f32,
    pages: usize,
    title: String,
    /// The number of the first page, and what stands before it.
    first: u32,
    prefix: Option<String>,
    foot: String,
    marks: Vec<(String, usize, f32)>,
    pictures: HashMap<u64, Option<Image>>,
}

pub struct Look {
    pub face: Face,
    pub size: f32,
    pub color: [u8; 3],
    pub bold: bool,
    pub align: Align,
}
impl Look {
    pub fn letter() -> Self {
        Self { face: Face::Serif, size: BODY, color: INK, bold: false, align: Align::Start }
    }
    pub fn small() -> Self {
        Self { face: Face::Sans, size: 8.5, color: SOFT, bold: false, align: Align::Start }
    }
    pub fn plain() -> Self {
        Self { face: Face::Sans, size: 9.5, color: INK, bold: false, align: Align::Start }
    }
    pub fn mono() -> Self {
        Self { face: Face::Mono, size: 7.6, color: INK, bold: false, align: Align::Start }
    }
    pub fn heading(size: f32) -> Self {
        Self { face: Face::Serif, size, color: INK, bold: true, align: Align::Start }
    }
}

fn family(f: Face) -> FontFamily<'static> {
    let names: &'static [FontFamilyName<'static>] = match f {
        Face::Serif => &[
            FontFamilyName::Named(Cow::Borrowed("Georgia")),
            FontFamilyName::Named(Cow::Borrowed("Cambria")),
            FontFamilyName::Generic(GenericFamily::Serif),
        ],
        Face::Sans => &[
            FontFamilyName::Named(Cow::Borrowed("Segoe UI")),
            FontFamilyName::Named(Cow::Borrowed("Arial")),
            FontFamilyName::Generic(GenericFamily::SansSerif),
        ],
        Face::Mono => &[
            FontFamilyName::Named(Cow::Borrowed("Consolas")),
            FontFamilyName::Named(Cow::Borrowed("Courier New")),
            FontFamilyName::Generic(GenericFamily::Monospace),
        ],
    };
    FontFamily::List(Cow::Borrowed(names))
}

/// Control characters have no shape and would show as boxes.
fn printable(t: &Text) -> Text {
    if !t.text.contains(|c: char| c.is_control() && c != '\n') {
        return t.clone();
    }
    let mut out = Text::default();
    for (i, (from, s)) in t.styles.iter().enumerate() {
        let to = t.styles.get(i + 1).map_or(t.text.len(), |n| n.0);
        let part: String = t.text[*from..to]
            .chars()
            .flat_map(|c| match c {
                '\t' => "    ".chars().collect::<Vec<_>>(),
                '\n' => vec![c],
                c if c.is_control() => vec![],
                c => vec![c],
            })
            .collect();
        out.push(&part, s);
    }
    out
}

impl<'f> Paper<'f> {
    pub fn new(fonts: &'f mut Fonts, sheet: Sheet, title: &str, foot: &str) -> Self {
        Self {
            fonts,
            doc: Document::new(),
            size: sheet.size(),
            ops: vec![],
            y: MARGIN,
            pages: 0,
            title: title.to_owned(),
            first: 1,
            prefix: None,
            foot: foot.to_owned(),
            marks: vec![],
            pictures: HashMap::new(),
        }
    }

    /// Numbers pages like `ABC-000123`, starting anywhere.
    pub fn number(&mut self, prefix: &str, first: u32) {
        self.prefix = Some(prefix.to_owned());
        self.first = first;
    }

    pub fn label(&self, page: usize) -> String {
        let n = self.first as usize + page;
        match &self.prefix {
            Some(p) => format!("{p}{n:06}"),
            None => n.to_string(),
        }
    }

    /// The page being filled, from zero.
    pub fn page(&self) -> usize {
        self.pages
    }
    pub fn is_fresh(&self) -> bool {
        self.ops.is_empty()
    }
    fn width(&self) -> f32 {
        self.size.0 - 2.0 * MARGIN
    }
    fn bottom(&self) -> f32 {
        self.size.1 - MARGIN - FOOT / 2.0
    }

    pub fn gap(&mut self, h: f32) {
        if !self.ops.is_empty() {
            self.y += h;
        }
    }
    /// Starts a new page unless this much still fits.
    pub fn need(&mut self, h: f32) {
        if self.y + h > self.bottom() {
            self.turn();
        }
    }

    pub fn turn(&mut self) {
        let ops = std::mem::take(&mut self.ops);
        let number = self.label(self.pages);
        let small = Look::small();
        let w = self.width();
        let foot = self.shape(&Text::plain(self.foot.clone()), &small, w * 0.75);
        let y = self.size.1 - MARGIN + 4.0;
        let mut lines = self.ops_of(&foot, &Text::plain(self.foot.clone()), MARGIN, y, &[], 0..1);
        let right = Look { align: Align::End, color: INK, ..Look::small() };
        let t = Text::plain(number);
        let n = self.shape(&t, &right, w);
        lines.extend(self.ops_of(&n, &t, MARGIN, y, &[], 0..1));
        let Some(settings) = PageSettings::from_wh(self.size.0, self.size.1) else { return };
        let mut page = self.doc.start_page_with(settings);
        let mut links = vec![];
        let mut s = page.surface();
        for op in ops.into_iter().chain(lines) {
            match op {
                Op::Fill { rect, color } => {
                    let mut b = PathBuilder::new();
                    b.push_rect(rect);
                    if let Some(p) = b.finish() {
                        s.set_fill(Some(fill(color)));
                        s.draw_path(&p);
                    }
                }
                Op::Glyphs { at, glyphs, font, text, size, color } => {
                    s.set_fill(Some(fill(color)));
                    s.draw_glyphs(at, &glyphs, font, &text, size, false);
                }
                Op::Picture { at, image, size } => {
                    s.push_transform(&krilla::geom::Transform::from_translate(at.x, at.y));
                    s.draw_image(image, size);
                    s.pop();
                }
                Op::Link { rect, url } => links.push((rect, url)),
            }
        }
        s.finish();
        for (rect, url) in links {
            let target = Target::Action(Action::Link(LinkAction::new(url)));
            page.add_annotation(Annotation::new_link(LinkAnnotation::new(rect, target), None));
        }
        page.finish();
        self.pages += 1;
        self.y = MARGIN;
    }

    /// Adds a line to the contents list that PDF readers show at the side.
    pub fn mark(&mut self, name: &str) {
        self.marks.push((name.to_owned(), self.pages, self.y));
    }

    fn shape(&mut self, t: &Text, look: &Look, width: f32) -> Layout<Ink> {
        let f = &mut *self.fonts;
        let mut b = f.layout.ranged_builder(&mut f.context, &t.text, 1.0, false);
        b.push_default(StyleProperty::FontFamily(family(look.face)));
        b.push_default(StyleProperty::FontSize(look.size));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(1.42)));
        b.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
        b.push_default(StyleProperty::Brush(Ink { color: look.color, ..Ink::default() }));
        if look.bold {
            b.push_default(StyleProperty::FontWeight(FontWeight::new(700.0)));
        }
        let mut link = 0;
        for (i, (from, s)) in t.styles.iter().enumerate() {
            let to = t.styles.get(i + 1).map_or(t.text.len(), |n| n.0);
            if s.link.is_some() {
                link += 1;
            }
            if to <= *from || *s == (Style { scale: 1.0, ..Style::default() }) {
                continue;
            }
            let r = *from..to;
            b.push(
                StyleProperty::Brush(Ink {
                    color: s.color.unwrap_or(look.color),
                    under: s.under,
                    strike: s.strike,
                    link: if s.link.is_some() { link } else { 0 },
                }),
                r.clone(),
            );
            if s.bold {
                b.push(StyleProperty::FontWeight(FontWeight::new(700.0)), r.clone());
            }
            if s.italic {
                b.push(StyleProperty::FontStyle(FontStyle::Italic), r.clone());
            }
            if s.mono {
                b.push(StyleProperty::FontFamily(family(Face::Mono)), r.clone());
            }
            if (s.scale - 1.0).abs() > 0.01 {
                b.push(StyleProperty::FontSize(look.size * s.scale.clamp(0.6, 2.2)), r);
            }
        }
        let mut l = b.build(&t.text);
        let how = match look.align {
            Align::Start => Alignment::Start,
            Align::Center => Alignment::Center,
            Align::End => Alignment::End,
        };
        // Only lines that are broken afterwards follow it.
        l.set_alignment(how, parley::AlignmentOptions::default());
        l.break_all_lines(Some(width.max(20.0)));
        l
    }

    /// The drawing steps for some lines of a shaped text, with its first line's top at `y`.
    fn ops_of(&mut self, l: &Layout<Ink>, t: &Text, x0: f32, y: f32, links: &[String], lines: std::ops::Range<usize>) -> Vec<Op> {
        let mut out = vec![];
        let text: std::rc::Rc<str> = t.text.as_str().into();
        let top = l.get(lines.start).map_or(0.0, |x| x.metrics().block_min_coord);
        for line in l.lines().skip(lines.start).take(lines.len()) {
            let m = line.metrics();
            let base = y + m.baseline - top;
            let mut x = x0 + m.offset;
            for run in line.runs() {
                let font = run.font().clone();
                let (data, id) = font.data.into_raw_parts();
                let known = match self.fonts.known.get(&(id, font.index)) {
                    Some(f) => f.clone(),
                    None => {
                        let Some(f) = Font::new(data.into(), font.index) else {
                            x += run.advance();
                            continue;
                        };
                        self.fonts.known.insert((id, font.index), f.clone());
                        f
                    }
                };
                let size = run.font_size();
                let mut now: Option<(u16, f32)> = None;
                let mut glyphs: Vec<KrillaGlyph> = vec![];
                let mut flush = |now: Option<(u16, f32)>, glyphs: &mut Vec<KrillaGlyph>, x: f32| {
                    let Some((style, from)) = now.filter(|_| !glyphs.is_empty()) else { return };
                    let Some(ink) = l.styles().get(style as usize).map(|s| s.brush) else { return };
                    let glyphs = std::mem::take(glyphs);
                    out.push(Op::Glyphs {
                        at: Point::from_xy(from, base),
                        glyphs,
                        font: known.clone(),
                        text: text.clone(),
                        size,
                        color: ink.color,
                    });
                    let mut line = |dy: f32| {
                        if let Some(rect) = Rect::from_ltrb(from, base + dy, x, base + dy + size * 0.055) {
                            out.push(Op::Fill { rect, color: ink.color });
                        }
                    };
                    if ink.under {
                        line(size * 0.13);
                    }
                    if ink.strike {
                        line(-size * 0.27);
                    }
                    if ink.link > 0
                        && let Some(url) = links.get(ink.link - 1)
                        && let Some(rect) = Rect::from_ltrb(from, base - size, x, base + size * 0.3)
                    {
                        out.push(Op::Link { rect, url: url.clone() });
                    }
                };
                for c in run.visual_clusters() {
                    if c.is_ligature_continuation() {
                        if let Some(g) = glyphs.last_mut() {
                            g.text_range.end = g.text_range.end.max(c.text_range().end);
                            g.text_range.start = g.text_range.start.min(c.text_range().start);
                        }
                        continue;
                    }
                    let style = c.style_index();
                    for g in c.glyphs() {
                        if now.is_none_or(|n| n.0 != style) {
                            flush(now, &mut glyphs, x);
                            now = Some((style, x));
                        }
                        glyphs.push(KrillaGlyph::new(
                            GlyphId::new(g.id),
                            g.advance / size,
                            g.x / size,
                            g.y / size,
                            0.0,
                            c.text_range(),
                            None,
                        ));
                        x += g.advance;
                    }
                }
                flush(now, &mut glyphs, x);
            }
        }
        out
    }

    /// Writes text in a column, going on over as many pages as it takes.
    pub fn text(&mut self, t: &Text, look: &Look, left: f32, right: f32, side: Option<([u8; 3], u8)>) {
        // One endless paragraph would be laid out as a whole; pieces keep memory in bounds.
        if t.text.len() > 40_000 {
            let mut at = 0;
            while at < t.text.len() {
                let mut to = (at + 30_000).min(t.text.len());
                while !t.text.is_char_boundary(to) {
                    to += 1;
                }
                to = t.text[at..to].rfind('\n').map_or(to, |n| at + n + 1);
                self.text(&Text::plain(t.text[at..to].trim_end_matches('\n')), look, left, right, side);
                at = to;
            }
            return;
        }
        let t = printable(t);
        if t.text.is_empty() {
            return;
        }
        let links: Vec<String> = t.styles.iter().filter_map(|s| s.1.link.clone()).collect();
        let (x, w) = (MARGIN + left, self.width() - left - right);
        let l = self.shape(&t, look, w);
        let heights: Vec<f32> = l.lines().map(|x| x.metrics().line_height).collect();
        let mut from = 0;
        while from < heights.len() {
            let mut room = self.bottom() - self.y;
            let mut to = from;
            while to < heights.len() && heights[to] <= room {
                room -= heights[to];
                to += 1;
            }
            // A single line at the foot of a page looks lost.
            if to == from || (from == 0 && to == 1 && heights.len() > 2 && !self.ops.is_empty()) {
                if self.ops.is_empty() {
                    to = from + 1;
                } else {
                    self.turn();
                    continue;
                }
            }
            let h: f32 = heights[from..to].iter().sum();
            if let Some((color, deep)) = side {
                for d in 0..deep.min(6) {
                    let bx = x - 10.0 - 9.0 * f32::from(d);
                    if let Some(rect) = Rect::from_xywh(bx, self.y, 1.2, h) {
                        self.ops.push(Op::Fill { rect, color });
                    }
                }
            }
            let ops = self.ops_of(&l, &t, x, self.y, &links, from..to);
            self.ops.extend(ops);
            self.y += h;
            from = to;
            if from < heights.len() {
                self.turn();
            }
        }
    }

    pub fn line(&mut self, s: &str, look: &Look) {
        self.text(&Text::plain(s), look, 0.0, 0.0, None);
    }

    pub fn rule(&mut self, color: [u8; 3], thick: f32) {
        self.need(thick + 4.0);
        if let Some(rect) = Rect::from_xywh(MARGIN, self.y, self.width(), thick) {
            self.ops.push(Op::Fill { rect, color });
        }
        self.y += thick;
    }

    /// The striped edge of an airmail envelope.
    pub fn airmail(&mut self) {
        // An odd number of steps, so that it begins and ends with a stripe.
        let steps = (self.width() / 28.0) as u16 * 2 + 1;
        let step = self.width() / f32::from(steps);
        for n in (0..steps).step_by(2) {
            if let Some(rect) = Rect::from_xywh(MARGIN + f32::from(n) * step, self.y, step, 2.6) {
                self.ops.push(Op::Fill { rect, color: if n % 4 == 0 { RED } else { BLUE } });
            }
        }
        self.y += 2.6;
    }

    /// A name and its value side by side, as in the head of a letter.
    pub fn fact(&mut self, name: &str, value: &Text, look: &Look) {
        if value.text.trim().is_empty() {
            return;
        }
        self.need(16.0);
        let (y, page) = (self.y, self.pages);
        let t = Text::plain(name);
        let label = Look { size: look.size - 0.7, ..Look::small() };
        let l = self.shape(&t, &label, 82.0);
        let drop = (look.size - label.size) * 1.1;
        let ops = self.ops_of(&l, &t, MARGIN, y + drop, &[], 0..1);
        self.ops.extend(ops);
        self.text(value, look, 88.0, 0.0, None);
        if self.pages == page {
            self.y = self.y.max(y + l.height());
        }
    }

    /// `parts` are the relative widths of the columns.
    pub fn table(&mut self, rows: &[Vec<Text>], parts: &[f32], look: &Look, head: bool) {
        let sum: f32 = parts.iter().sum::<f32>().max(0.001);
        let widths: Vec<f32> = parts.iter().map(|p| p / sum * self.width()).collect();
        for (i, row) in rows.iter().enumerate() {
            let bold = head && i == 0;
            let style = Look { face: look.face, size: look.size, color: look.color, bold: bold || look.bold, align: look.align };
            let cells: Vec<(Text, Layout<Ink>)> = row
                .iter()
                .zip(&widths)
                .map(|(t, w)| {
                    let t = printable(t);
                    let l = self.shape(&t, &style, w - 8.0);
                    (t, l)
                })
                .collect();
            let page = self.bottom() - MARGIN;
            let h = cells.iter().map(|c| c.1.height()).fold(0.0, f32::max).min(page - 8.0) + 6.0;
            self.need(h);
            let mut x = MARGIN;
            for ((t, l), w) in cells.iter().zip(&widths) {
                let links: Vec<String> = t.styles.iter().filter_map(|s| s.1.link.clone()).collect();
                let mut room = h;
                let n = l
                    .lines()
                    .take_while(|x| {
                        room -= x.metrics().line_height;
                        room >= 0.0
                    })
                    .count();
                let ops = self.ops_of(l, t, x + 4.0, self.y + 3.0, &links, 0..n);
                self.ops.extend(ops);
                x += w;
            }
            self.y += h;
            let (color, thick) = if bold { (SOFT, 0.9) } else { ([214, 217, 222], 0.5) };
            if let Some(rect) = Rect::from_xywh(MARGIN, self.y, self.width(), thick) {
                self.ops.push(Op::Fill { rect, color });
            }
            self.y += thick;
        }
    }

    /// Draws a picture no wider than the page, or says that it could not.
    pub fn picture(&mut self, data: &[u8], width: Option<f32>, left: f32) -> bool {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        data.hash(&mut h);
        let key = h.finish();
        let image = match self.pictures.get(&key) {
            Some(i) => i.clone(),
            None => {
                let i = decode(data);
                self.pictures.insert(key, i.clone());
                i
            }
        };
        let Some(image) = image else { return false };
        let (pw, ph) = image.size();
        if pw == 0 || ph == 0 {
            return false;
        }
        // Tiny pictures only ever count that a letter was opened.
        if pw < 3 || ph < 3 {
            return true;
        }
        let room = self.width() - left;
        let mut w = width.filter(|w| *w > 0.0).unwrap_or(pw as f32) * 0.75;
        w = w.min(room).max(4.0);
        let mut h = w * ph as f32 / pw as f32;
        let most = (self.bottom() - MARGIN) * 0.8;
        if h > most {
            w *= most / h;
            h = most;
        }
        self.need(h + 6.0);
        if let Some(size) = Size::from_wh(w, h) {
            self.ops.push(Op::Picture { at: Point::from_xy(MARGIN + left, self.y + 3.0), image, size });
        }
        self.y += h + 6.0;
        true
    }

    pub fn blocks(&mut self, blocks: &[Block], picture: &mut dyn FnMut(&str) -> Option<Vec<u8>>) {
        let mut before_tight = false;
        for b in blocks {
            match b {
                Block::Text { text, align, quote, indent, mark, tight } => {
                    if !(*tight && before_tight) {
                        self.gap(5.0);
                    }
                    before_tight = *tight;
                    let left = 16.0 * f32::from((*quote).min(6)) + 18.0 * f32::from((*indent).min(6));
                    let look = Look { align: *align, ..Look::letter() };
                    let side = (*quote > 0).then_some(([150, 172, 208], *quote));
                    if let Some(m) = mark {
                        self.need(16.0);
                        let t = Text::plain(m.clone());
                        let l = self.shape(&t, &Look::letter(), 40.0);
                        let ops = self.ops_of(&l, &t, MARGIN + left - 15.0, self.y, &[], 0..1);
                        self.ops.extend(ops);
                    }
                    self.text(text, &look, left, 0.0, side);
                }
                Block::Picture { src, width, quote } => {
                    let left = 16.0 * f32::from((*quote).min(6));
                    if let Some(d) = picture(src)
                        && !self.picture(&d, *width, left)
                    {
                        self.line("[A picture here could not be shown.]", &Look::small());
                    }
                }
                Block::Rule => {
                    self.gap(6.0);
                    self.rule([200, 203, 208], 0.6);
                    self.gap(4.0);
                }
                Block::Table { rows } => {
                    self.gap(6.0);
                    let wide = rows.first().map_or(0, Vec::len);
                    let parts: Vec<f32> = (0..wide)
                        .map(|c| rows.iter().filter_map(|r| r.get(c)).map(|t| t.text.chars().count()).max().unwrap_or(0))
                        .map(|n| (n as f32).clamp(6.0, 48.0))
                        .collect();
                    self.table(rows, &parts, &Look { size: 9.5, ..Look::letter() }, false);
                    self.gap(6.0);
                }
            }
        }
    }

    /// The finished file and its number of pages.
    pub fn finish(mut self) -> Result<(Vec<u8>, usize), String> {
        if !self.ops.is_empty() || self.pages == 0 {
            self.turn();
        }
        if self.marks.len() > 1 {
            let mut o = Outline::new();
            for (name, page, y) in &self.marks {
                let to = XyzDestination::new(*page, Point::from_xy(0.0, (*y - 8.0).max(0.0)));
                o.push_child(OutlineNode::new(super::mail::one_line(name, 90), to));
            }
            self.doc.set_outline(o);
        }
        self.doc.set_metadata(Metadata::new().title(self.title.clone()).creator("Letterloft".into()));
        let pages = self.pages;
        self.doc.finish().map(|b| (b, pages)).map_err(|e| format!("{e:?}"))
    }
}

fn fill(c: [u8; 3]) -> Fill {
    Fill {
        paint: rgb::Color::new(c[0], c[1], c[2]).into(),
        opacity: NormalizedF32::ONE,
        rule: krilla::paint::FillRule::default(),
    }
}

/// Unpacks a picture within limits, so a tiny file cannot fill the memory.
pub fn unpack(data: &[u8], side: u32) -> Option<image::DynamicImage> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(400 << 20);
    r.limits(limits);
    let i = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.decode().ok())).ok()??;
    Some(if i.width() > side || i.height() > side { i.thumbnail(side, side) } else { i })
}

fn decode(data: &[u8]) -> Option<Image> {
    super::danger::picture(data)?;
    // Photographs keep their own compression; everything else is made plain.
    if data.starts_with(&[0xFF, 0xD8, 0xFF])
        && data.len() < 4 << 20
        && unpack(data, 64).is_some()
        && let Ok(i) = Image::from_jpeg(data.to_vec().into(), true)
    {
        return Some(i);
    }
    let i = unpack(data, 1800)?.to_rgba8();
    let (w, h) = i.dimensions();
    Some(Image::from_rgba8(i.into_raw(), w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_stand_at_the_right_edge() {
        let mut fonts = Fonts::default();
        let mut p = Paper::new(&mut fonts, Sheet::A4, "t", "A long name of a case");
        let look = Look { align: Align::End, ..Look::small() };
        let l = p.shape(&Text::plain("SMITH-000001"), &look, 480.0);
        let m = *l.lines().next().unwrap().metrics();
        assert!(m.offset > 380.0 && m.offset + m.advance <= 480.5, "{} {}", m.offset, m.advance);
    }
    use crate::core::{flow, html};

    #[test]
    fn a_letter_becomes_pages_with_numbers_that_can_be_searched() {
        let mut f = Fonts::default();
        let mut p = Paper::new(&mut f, Sheet::A4, "Test", "Letterloft test");
        p.number("ABC-", 41);
        p.airmail();
        p.mark("One");
        p.line("Subject of the letter", &Look::heading(17.0));
        p.fact("From", &Text::plain("Ada Lovelace <ada@example.com>"), &Look::plain());
        let s = html::clean(
            "<p>Grüße, <b>こんにちは</b> مرحبا <a href='https://example.com/x'>link</a></p><ul><li>one<li>two</ul><table><tr><td>a<td>b<tr><td>c<td>d</table>",
            &|_| None,
        );
        p.blocks(&flow::from_html(&s.html, &s.links), &mut |_| None);
        for n in 0..90 {
            p.line(&format!("Line number {n} \u{1}\tof a long letter"), &Look::letter());
        }
        p.mark("Two");
        let png = {
            let mut b = std::io::Cursor::new(vec![]);
            image::RgbaImage::from_pixel(300, 200, image::Rgba([200, 30, 30, 255]))
                .write_to(&mut b, image::ImageFormat::Png)
                .unwrap();
            b.into_inner()
        };
        assert!(p.picture(&png, Some(100.0), 0.0));
        assert!(!p.picture(b"not a picture", None, 0.0));
        let (b, pages) = p.finish().unwrap();
        assert!(pages >= 2, "{pages}");
        let text = pdf_extract::extract_text_from_mem(&b).unwrap();
        for w in ["Subject of the letter", "ABC-000041", "ABC-000042", "Ada Lovelace", "Grüße", "Line number 89"] {
            assert!(text.contains(w), "{w} is missing in {text}");
        }
        let _ = std::fs::create_dir_all("../.fixtures/out");
        std::fs::write("../.fixtures/out/paper.pdf", b).unwrap();
    }

    #[test]
    fn hostile_letters_print() {
        let mut f = Fonts::default();
        for h in html::tests::HOSTILE {
            let mut p = Paper::new(&mut f, Sheet::Letter, "x", "");
            let s = html::clean(h, &|_| None);
            p.blocks(&flow::from_html(&s.html, &s.links), &mut |_| Some(vec![0x89, b'P', b'N', b'G']));
            assert!(p.finish().is_ok(), "{h}");
        }
    }
}
