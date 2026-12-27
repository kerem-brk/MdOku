//! Markdown metnini, çizime hazır düz bir blok listesine çevirir.
use crate::{dil, renk};
use pulldown_cmark::{Alignment, BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const CODE: u8 = 4;
pub const STRIKE: u8 = 8;

/// Uzun kod blokları bu kadar satırlık parçalara bölünür; böylece yalnızca ekrandaki parça işlenir.
const CODE_CHUNK: usize = 40;
const LIST_STEP: f32 = 28.0;
const QUOTE_STEP: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: u32,
    pub len: u32,
    pub style: u8,
    /// 0: bağlantı yok, aksi halde `links[link - 1]`
    pub link: u32,
}

#[derive(Default, Debug)]
pub struct Cell {
    pub text: Vec<u16>,
    pub spans: Vec<Span>,
}

#[derive(Debug, PartialEq, Clone)]
pub enum Kind {
    Para,
    Heading(u8),
    /// `state`: parçanın başında açık kalmış yorum ya da metin (bkz. `renk::scan`)
    Code { first: bool, last: bool, lang: u8, state: u8 },
    Rule,
    Row { table: usize, header: bool },
    Image(PathBuf),
}

#[derive(Debug)]
pub struct Block {
    pub kind: Kind,
    pub cells: Vec<Cell>,
    pub x: f32,
    pub bars: Vec<f32>,
    pub marker: Option<String>,
    pub after: f32,
}

#[derive(Default)]
pub struct Table {
    pub align: Vec<Alignment>,
    pub first: usize,
    pub rows: usize,
}

#[derive(Default)]
pub struct Doc {
    pub blocks: Vec<Block>,
    pub links: Vec<String>,
    pub tables: Vec<Table>,
    pub anchors: HashMap<String, usize>,
}

enum Container {
    Quote,
    List(Option<u64>),
    Item,
}

struct Builder<'a> {
    doc: Doc,
    base: Option<&'a Path>,
    cur: Cell,
    row: Vec<Cell>,
    containers: Vec<Container>,
    marker: Option<String>,
    bold: u32,
    italic: u32,
    strike: u32,
    links: Vec<u32>,
    html_style: u8,
    html_link: u32,
    html_skip: Option<&'static str>,
    image: Option<(String, String)>,
    in_table: bool,
    repeats: HashMap<String, usize>,
}

pub fn parse(src: &str, base: Option<&Path>) -> Doc {
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut b = Builder {
        doc: Doc::default(),
        base,
        cur: Cell::default(),
        row: vec![],
        containers: vec![],
        marker: None,
        bold: 0,
        italic: 0,
        strike: 0,
        links: vec![],
        html_style: 0,
        html_link: 0,
        html_skip: None,
        image: None,
        in_table: false,
        repeats: HashMap::new(),
    };
    b.run(Parser::new_ext(src, opts));
    b.doc
}

impl Builder<'_> {
    fn run<'e>(&mut self, events: impl Iterator<Item = Event<'e>>) {
        let mut code: Option<String> = None;
        let mut lang = 0;
        let mut html: Option<String> = None;
        let mut meta = false;
        for ev in events {
            match ev {
                Event::Start(Tag::MetadataBlock(_)) => meta = true,
                Event::End(TagEnd::MetadataBlock(_)) => meta = false,
                _ if meta => {}
                Event::Start(tag) => match tag {
                    Tag::Paragraph | Tag::Heading { .. } => self.flush(Kind::Para, 6.0),
                    Tag::BlockQuote(kind) => {
                        self.flush(Kind::Para, 6.0);
                        self.containers.push(Container::Quote);
                        if let Some(k) = kind {
                            let (icon, label) = match k {
                                BlockQuoteKind::Note => ("ℹ️", dil::t().note),
                                BlockQuoteKind::Tip => ("💡", dil::t().tip),
                                BlockQuoteKind::Important => ("❗", dil::t().important),
                                BlockQuoteKind::Warning => ("⚠️", dil::t().warning),
                                BlockQuoteKind::Caution => ("🛑", dil::t().caution),
                            };
                            self.bold += 1;
                            self.text(&format!("{icon} {label}"), 0);
                            self.bold -= 1;
                            self.flush(Kind::Para, 6.0);
                        }
                    }
                    Tag::CodeBlock(k) => {
                        self.flush(Kind::Para, 6.0);
                        lang = match &k {
                            CodeBlockKind::Fenced(info) => renk::find(info),
                            _ => 0,
                        };
                        code = Some(String::new());
                    }
                    Tag::HtmlBlock => {
                        self.flush(Kind::Para, 6.0);
                        html = Some(String::new());
                    }
                    Tag::List(start) => {
                        self.flush(Kind::Para, 5.0);
                        self.containers.push(Container::List(start));
                    }
                    Tag::Item => {
                        self.marker = Some(match self.containers.last_mut() {
                            Some(Container::List(Some(n))) => {
                                *n += 1;
                                format!("{}.", *n - 1)
                            }
                            _ => "•".into(),
                        });
                        self.containers.push(Container::Item);
                    }
                    Tag::FootnoteDefinition(name) => {
                        self.flush(Kind::Para, 6.0);
                        self.marker = Some(format!("[{name}]"));
                        self.containers.push(Container::Item);
                    }
                    Tag::Table(align) => {
                        self.flush(Kind::Para, 6.0);
                        self.in_table = true;
                        let first = self.doc.blocks.len();
                        self.doc.tables.push(Table { align, first, rows: 0 });
                    }
                    Tag::TableCell => self.cur = Cell::default(),
                    Tag::Emphasis => self.italic += 1,
                    Tag::Strong => self.bold += 1,
                    Tag::Strikethrough => self.strike += 1,
                    Tag::Link { dest_url, .. } => {
                        let id = self.link(&dest_url);
                        self.links.push(id);
                    }
                    Tag::Image { dest_url, .. } => {
                        self.image = Some((dest_url.to_string(), String::new()));
                    }
                    _ => {}
                },
                Event::End(tag) => match tag {
                    TagEnd::Paragraph => {
                        let gap = if self.list_depth() > 0 { 9.0 } else { 14.0 };
                        self.flush(Kind::Para, gap);
                    }
                    TagEnd::Heading(level) => self.heading(level as u8),
                    TagEnd::BlockQuote(_) => {
                        self.flush(Kind::Para, 14.0);
                        self.containers.pop();
                        self.gap(14.0);
                    }
                    TagEnd::CodeBlock => {
                        let c = code.take().unwrap_or_default();
                        self.code(&c, lang);
                    }
                    TagEnd::HtmlBlock => {
                        let h = html.take().unwrap_or_default();
                        self.html(&h, true);
                        self.flush(Kind::Para, 14.0);
                    }
                    TagEnd::Item => {
                        self.flush(Kind::Para, 5.0);
                        self.empty_item();
                        self.containers.pop();
                    }
                    TagEnd::List(_) => {
                        self.containers.pop();
                        if self.list_depth() == 0 {
                            self.gap(14.0);
                        }
                    }
                    TagEnd::FootnoteDefinition => {
                        self.flush(Kind::Para, 6.0);
                        self.empty_item();
                        self.containers.pop();
                    }
                    TagEnd::TableCell => {
                        self.trim();
                        self.row.push(std::mem::take(&mut self.cur));
                        self.html_style = 0;
                        self.html_link = 0;
                    }
                    TagEnd::TableHead => self.table_row(true),
                    TagEnd::TableRow => self.table_row(false),
                    TagEnd::Table => {
                        self.in_table = false;
                        self.gap(16.0);
                    }
                    TagEnd::Emphasis => self.italic -= 1,
                    TagEnd::Strong => self.bold -= 1,
                    TagEnd::Strikethrough => self.strike -= 1,
                    TagEnd::Link => {
                        self.links.pop();
                    }
                    TagEnd::Image => {
                        if let Some((url, alt)) = self.image.take() {
                            self.picture(&url, &alt);
                        }
                    }
                    _ => {}
                },
                Event::Text(t) => {
                    if let Some(c) = &mut code {
                        c.push_str(&t);
                    } else if let Some(h) = &mut html {
                        h.push_str(&t);
                    } else {
                        self.text(&t, 0);
                    }
                }
                Event::Code(t) => self.text(&t, CODE),
                Event::Html(t) => match &mut html {
                    Some(h) => h.push_str(&t),
                    None => self.html(&t, false),
                },
                Event::InlineHtml(t) => self.html(&t, false),
                Event::SoftBreak => self.text(" ", 0),
                Event::HardBreak => self.text("\n", 0),
                Event::Rule => {
                    self.flush(Kind::Para, 6.0);
                    self.push(Kind::Rule, vec![], 14.0);
                }
                Event::TaskListMarker(done) => {
                    self.marker = Some(if done { "☑" } else { "☐" }.into())
                }
                Event::FootnoteReference(n) => self.text(&format!("[{n}]"), 0),
                _ => {}
            }
        }
        self.flush(Kind::Para, 14.0);
    }

    fn list_depth(&self) -> usize {
        self.containers.iter().filter(|c| matches!(c, Container::List(_))).count()
    }

    fn gap(&mut self, g: f32) {
        if let Some(b) = self.doc.blocks.last_mut() {
            b.after = b.after.max(g);
        }
    }

    fn link(&mut self, url: &str) -> u32 {
        self.doc.links.push(url.to_string());
        self.doc.links.len() as u32
    }

    fn text(&mut self, s: &str, extra: u8) {
        if let Some((_, alt)) = &mut self.image {
            alt.push_str(s);
            return;
        }
        let start = self.cur.text.len() as u32;
        self.cur.text.extend(s.encode_utf16());
        let len = self.cur.text.len() as u32 - start;
        let mut style = extra | self.html_style;
        if self.bold > 0 {
            style |= BOLD
        }
        if self.italic > 0 {
            style |= ITALIC
        }
        if self.strike > 0 {
            style |= STRIKE
        }
        let link = self.links.last().copied().unwrap_or(self.html_link);
        if len == 0 || (style == 0 && link == 0) {
            return;
        }
        if let Some(p) = self.cur.spans.last_mut() {
            if p.start + p.len == start && p.style == style && p.link == link {
                p.len += len;
                return;
            }
        }
        self.cur.spans.push(Span { start, len, style, link });
    }

    fn trim(&mut self) {
        while matches!(self.cur.text.last(), Some(&(32 | 10 | 13 | 9))) {
            self.cur.text.pop();
        }
        let n = self.cur.text.len() as u32;
        self.cur.spans.retain_mut(|s| {
            s.len = s.len.min(n.saturating_sub(s.start));
            s.len > 0
        });
    }

    fn flush(&mut self, kind: Kind, after: f32) {
        self.trim();
        self.html_style = 0;
        self.html_link = 0;
        if self.cur.text.is_empty() {
            self.cur.spans.clear();
            return;
        }
        let c = std::mem::take(&mut self.cur);
        self.push(kind, vec![c], after);
    }

    fn empty_item(&mut self) {
        if self.marker.is_some() {
            self.push(Kind::Para, vec![Cell::default()], 5.0);
        }
    }

    fn push(&mut self, kind: Kind, cells: Vec<Cell>, after: f32) {
        let mut x = 0.0;
        let mut bars = vec![];
        for c in &self.containers {
            match c {
                Container::Quote => {
                    bars.push(x);
                    x += QUOTE_STEP;
                }
                Container::Item => x += LIST_STEP,
                Container::List(_) => {}
            }
        }
        let marker = self.marker.take();
        self.doc.blocks.push(Block { kind, cells, x, bars, marker, after });
    }

    fn heading(&mut self, level: u8) {
        self.trim();
        if self.cur.text.is_empty() {
            return;
        }
        let base = slug(&String::from_utf16_lossy(&self.cur.text));
        let idx = self.doc.blocks.len();
        let mut key = base.clone();
        // Sayaç tutulur; aynı başlıktan binlerce varsa her seferinde baştan aranmaz.
        while self.doc.anchors.contains_key(&key) {
            let n = self.repeats.entry(base.clone()).or_insert(0);
            *n += 1;
            key = format!("{base}-{n}");
        }
        self.doc.anchors.insert(key, idx);
        self.flush(Kind::Heading(level), if level <= 2 { 14.0 } else { 8.0 });
    }

    fn code(&mut self, src: &str, lang: u8) {
        let src = src.strip_suffix('\n').unwrap_or(src);
        let lines: Vec<&str> = src.split('\n').collect();
        let n = lines.len().div_ceil(CODE_CHUNK);
        let mut state = 0;
        for (i, part) in lines.chunks(CODE_CHUNK).enumerate() {
            let text: Vec<u16> = part.join("\n").replace('\r', "").encode_utf16().collect();
            let last = i + 1 == n;
            let start = state;
            if !last {
                state = renk::scan(lang, &text, state, None);
            }
            self.push(
                Kind::Code { first: i == 0, last, lang, state: start },
                vec![Cell { text, spans: vec![] }],
                if last { 16.0 } else { 0.0 },
            );
        }
    }

    fn table_row(&mut self, header: bool) {
        let cells = std::mem::take(&mut self.row);
        let table = self.doc.tables.len() - 1;
        self.doc.tables[table].rows += 1;
        self.push(Kind::Row { table, header }, cells, 0.0);
    }

    fn picture(&mut self, url: &str, alt: &str) {
        if !self.in_table {
            if let Some(p) = local_path(url, self.base).filter(|p| is_picture(p) && p.is_file()) {
                self.flush(Kind::Para, 8.0);
                let mut c = Cell::default();
                c.text.extend(alt.encode_utf16());
                self.push(Kind::Image(p), vec![c], 14.0);
                return;
            }
        }
        // İnternetten hiçbir şey indirilmez: uzak resimler tıklanabilir yazı olarak görünür.
        let own = self.links.is_empty() && self.html_link == 0;
        if own {
            let id = self.link(url);
            self.links.push(id);
        }
        let label = if alt.trim().is_empty() { dil::t().picture } else { alt.trim() };
        self.text(&format!("🖼 {label}"), 0);
        if own {
            self.links.pop();
        }
    }

    /// READMEʼlerde sık geçen basit HTML etiketlerini destekler, kalanını sessizce atar.
    fn html(&mut self, s: &str, block: bool) {
        let mut rest = s;
        while !rest.is_empty() {
            if let Some(end) = self.html_skip {
                match find_ci(rest, end) {
                    Some(i) => {
                        rest = &rest[i..];
                        self.html_skip = None;
                    }
                    None => return,
                }
            }
            let lt = rest.find('<').unwrap_or(rest.len());
            if lt > 0 {
                self.html_text(&rest[..lt], block);
                rest = &rest[lt..];
                continue;
            }
            if rest.starts_with("<!--") {
                rest = rest.find("-->").map_or("", |i| &rest[i + 3..]);
                continue;
            }
            let Some(gt) = tag_end(rest) else {
                self.html_text(rest, block);
                return;
            };
            let tag = &rest[1..gt];
            rest = &rest[gt + 1..];
            self.html_tag(tag, block);
        }
    }

    fn html_text(&mut self, s: &str, block: bool) {
        let mut t = if block {
            let mut t = s.split_whitespace().collect::<Vec<_>>().join(" ");
            if s.starts_with(char::is_whitespace) && !matches!(self.cur.text.last(), None | Some(&(32 | 10))) {
                t.insert(0, ' ');
            }
            if s.ends_with(char::is_whitespace) && !t.is_empty() && !t.ends_with(' ') {
                t.push(' ');
            }
            t
        } else {
            s.to_string()
        };
        if t.contains('&') {
            for (a, b) in [("&nbsp;", "\u{a0}"), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&copy;", "©"), ("&#39;", "'"), ("&amp;", "&")] {
                t = t.replace(a, b);
            }
        }
        self.text(&t, 0);
    }

    fn html_tag(&mut self, tag: &str, block: bool) {
        let close = tag.starts_with('/');
        let body = tag.trim_start_matches('/');
        let name: String = body.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        let style = match name.as_str() {
            "b" | "strong" | "summary" | "th" => BOLD,
            "i" | "em" => ITALIC,
            "code" | "kbd" => CODE,
            "s" | "del" => STRIKE,
            _ => 0,
        };
        match name.as_str() {
            "br" => return self.text("\n", 0),
            "img" => {
                let src = attr(body, "src").unwrap_or_default();
                let alt = attr(body, "alt").unwrap_or_default();
                return self.picture(&src, &alt);
            }
            "a" => {
                self.html_link = match attr(body, "href") {
                    Some(h) if !close => self.link(&h),
                    _ => 0,
                };
                return;
            }
            "script" if !close => self.html_skip = Some("</script"),
            "style" if !close => self.html_skip = Some("</style"),
            _ => {}
        }
        if block {
            match name.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    if close {
                        self.heading(name.as_bytes()[1] - b'0');
                    } else {
                        self.flush(Kind::Para, 14.0);
                    }
                    return;
                }
                "hr" => {
                    self.flush(Kind::Para, 6.0);
                    self.push(Kind::Rule, vec![], 14.0);
                    return;
                }
                "li" => {
                    self.flush(Kind::Para, 5.0);
                    if !close {
                        self.text("• ", 0);
                    }
                    return;
                }
                "td" | "th" if close => self.text("   ", 0),
                "p" | "div" | "ul" | "ol" | "tr" | "table" | "details" | "summary" | "blockquote" | "pre" | "center" => {
                    self.flush(Kind::Para, 10.0)
                }
                _ => {}
            }
        }
        if close {
            self.html_style &= !style
        } else {
            self.html_style |= style
        }
    }
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    hay.as_bytes().windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

/// Tırnak içindeki `>` işaretlerini atlayarak etiketin sonunu bulur.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.bytes().enumerate() {
        match (quote, c) {
            (None, b'>') => return Some(i),
            (None, b'"' | b'\'') => quote = Some(c),
            (Some(q), c) if q == c => quote = None,
            _ => {}
        }
    }
    None
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = find_ci(&tag[from..], name) {
        let at = from + i;
        from = at + name.len();
        let before = at > 0 && tag.as_bytes()[at - 1].is_ascii_whitespace();
        let Some(v) = tag[from..].trim_start().strip_prefix('=') else { continue };
        if !before {
            continue;
        }
        let v = v.trim_start();
        return Some(match v.chars().next() {
            Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or("").to_string(),
            _ => v.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_string(),
        });
    }
    None
}

pub fn slug(s: &str) -> String {
    s.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' || c == '\u{307}' => Some(c),
            _ => None,
        })
        .collect()
}

fn is_picture(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["png", "jpg", "jpeg", "gif", "bmp", "ico", "webp", "tif", "tiff"].iter().any(|x| e.eq_ignore_ascii_case(x))
    })
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// Bağlantıyı yerel dosya yoluna çevirir. Ağ yolları (`\\sunucu\...`) bilerek reddedilir:
/// yalnızca belgeyi açmak başka bir bilgisayara bağlanmaya yol açmamalı.
pub fn local_path(url: &str, base: Option<&Path>) -> Option<PathBuf> {
    let p = percent_decode(url.split(['#', '?']).next()?).replace('/', "\\");
    if p.is_empty() || p.starts_with("\\\\") || p.contains('\0') {
        return None;
    }
    let drive = p.as_bytes().get(1) == Some(&b':') && p.as_bytes()[0].is_ascii_alphabetic();
    if p.contains(':') && !(drive && !p[2..].contains(':')) {
        return None;
    }
    Some(base?.join(p.strip_prefix(".\\").unwrap_or(&p)))
}

/// Arama için harf katlama. Türkçede I/ı/İ/i ayrımı aramayı bozmasın diye hepsi `i` sayılır.
pub fn fold(u: u16) -> u16 {
    match char::from_u32(u as u32) {
        Some('I' | 'ı' | 'İ') => 'i' as u16,
        Some(c) => {
            let mut l = c.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) if (x as u32) < 0x10000 => x as u32 as u16,
                _ => u,
            }
        }
        None => u,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(c: &Cell) -> String {
        String::from_utf16_lossy(&c.text)
    }

    #[test]
    fn bloklar() {
        let d = parse("# Başlık\n\nBir **kalın** ve `kod`.\n\n- a\n- [x] b\n  1. c\n\n> alıntı\n", None);
        let k: Vec<_> = d.blocks.iter().map(|b| (t(&b.cells[0]), b.marker.clone(), b.x)).collect();
        assert_eq!(k[0].0, "Başlık");
        assert_eq!(d.blocks[1].cells[0].spans.len(), 2);
        assert_eq!(k[2], ("a".into(), Some("•".into()), 28.0));
        assert_eq!(k[3], ("b".into(), Some("☑".into()), 28.0));
        assert_eq!(k[4], ("c".into(), Some("1.".into()), 56.0));
        assert_eq!(d.blocks[5].bars, vec![0.0]);
        assert_eq!(d.anchors["başlık"], 0);
    }

    #[test]
    fn tablo_ve_kod() {
        let code = "satır\n".repeat(100);
        let d = parse(&format!("|a|b|\n|-|-:|\n|1|2|\n\n```rs\n{code}```\n"), None);
        assert_eq!((d.tables[0].rows, d.tables[0].align.len()), (2, 2));
        assert_eq!(d.blocks.len(), 2 + 3);
        assert_eq!(d.blocks[2].kind, Kind::Code { first: true, last: false, lang: 1, state: 0 });
        assert_eq!(d.blocks[4].kind, Kind::Code { first: false, last: true, lang: 1, state: 0 });
    }

    #[test]
    fn uzun_yorum_parca_sinirini_asar() {
        let d = parse(&format!("```c\n/*\n{}*/ int x;\n```\n", "yorum\n".repeat(90)), None);
        let s: Vec<u8> = d.blocks.iter().map(|b| if let Kind::Code { state, .. } = b.kind { state } else { 9 }).collect();
        assert_eq!(s, [0, 1, 1]);
    }

    #[test]
    fn html_guvenli() {
        let d = parse("<h1 align=\"center\">Ad</h1>\n<script>kötü()</script>\n<p>x &amp; <b>y</b></p>\n\na<br>b <!-- gizli --> c\n", None);
        let all: Vec<_> = d.blocks.iter().map(|b| t(&b.cells[0])).collect();
        assert_eq!(all, ["Ad", "x & y", "a\nb  c"]);
        assert_eq!(d.blocks[0].kind, Kind::Heading(1));
    }

    #[test]
    fn bozuk_girdiler_cokmez() {
        for s in ["", "<", "<a", "<a href=", "<img src='", "![", "![a](", "- ", "|", "|a|\n|-|", "```", "&", "> - >", "<b>", "\u{0}", "[^1]: ", "---\na: b\n---"] {
            parse(s, Some(Path::new("C:\\")));
        }
    }

    #[test]
    fn ayni_basliklar_hizli() {
        let t = std::time::Instant::now();
        let d = parse(&"# Aynı\n\n".repeat(50_000), None);
        assert_eq!(d.anchors["aynı-49999"], 49_999);
        assert!(t.elapsed().as_secs() < 5);
    }

    #[test]
    fn yollar() {
        let b = Some(Path::new("C:\\d"));
        assert_eq!(local_path("a%20b.md#x", b), Some(PathBuf::from("C:\\d\\a b.md")));
        for bad in ["//sunucu/x.png", "\\\\sunucu\\x", "%5C%5Csunucu/x", "http://a/b", "file:///c:/x", "javascript:1", "#x", "\\/s/x"] {
            assert_eq!(local_path(bad, b), None, "{bad}");
        }
    }

    #[test]
    fn turkce_arama() {
        let f = |s: &str| s.encode_utf16().map(fold).collect::<Vec<_>>();
        assert_eq!(f("ISPARTA İĞÜŞÖÇ"), f("ısparta iğüşöç"));
    }
}
