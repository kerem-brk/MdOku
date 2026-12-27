//! Belgeyi Direct2D / DirectWrite ile çizer. Yalnızca ekranda görünen bloklar işlenir.
use crate::ayar::Recent;
use crate::dil;
use crate::doc::{fold, Block, Cell, Doc, Kind, BOLD, CODE, ITALIC, STRIKE};
use crate::renk::{self, Class};
use crate::sayfa::{Item, Part};
use pulldown_cmark::Alignment;
use std::path::Path;
use windows::core::{w, Interface, Result, BOOL, HSTRING};
use windows::Win32::Foundation::{GENERIC_READ, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows_numerics::Vector2;

/// Metin sütununun en geniş hali: dar, normal, geniş
const WIDTHS: [f32; 3] = [640.0, 820.0, 1240.0];
/// İçindekiler paneli; pencere `DOCK` kadar genişse metnin yanında, değilse üstünde durur.
const PANEL: f32 = 260.0;
const DOCK: f32 = 860.0;
const TOC_ROW: f32 = 28.0;
const TOC_TOP: f32 = 14.0;
const RECENT_ROW: f32 = 46.0;
const MAX_RECENT: usize = 6;
const SIDE: f32 = 32.0;
const TOP: f32 = 24.0;
const CODE_PAD: f32 = 14.0;
const CELL_X: f32 = 12.0;
const CELL_Y: f32 = 7.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Theme {
    Light,
    Dark,
    Sepia,
}

struct Palette {
    bg: u32,
    fg: u32,
    dim: u32,
    link: u32,
    line: u32,
    code_bg: u32,
    sel: f32,
    hit: f32,
    /// anahtar kelime, metin, yorum, sayı
    syntax: [u32; 4],
}

impl Theme {
    fn palette(self) -> Palette {
        match self {
            Theme::Light => Palette { bg: 0xFFFFFF, fg: 0x1F2328, dim: 0x656D76, link: 0x0A5FD0, line: 0xD8DCE1, code_bg: 0xF3F4F6, sel: 0.28, hit: 0.45, syntax: [0xB4232F, 0x0A5A3C, 0x5F6872, 0x0550AE] },
            Theme::Dark => Palette { bg: 0x1B1B1D, fg: 0xE3E3E6, dim: 0x9A9AA2, link: 0x6CB2FF, line: 0x3A3A40, code_bg: 0x29292D, sel: 0.45, hit: 0.35, syntax: [0xFF8A80, 0xA5D6A7, 0x9099A3, 0x82C4FF] },
            Theme::Sepia => Palette { bg: 0xF6EEDC, fg: 0x40362A, dim: 0x6F6150, link: 0x8A4410, line: 0xDCCFB4, code_bg: 0xECE1C8, sel: 0.25, hit: 0.55, syntax: [0x9A3412, 0x47611B, 0x6E5F4B, 0x1D5C84] },
        }
    }
    pub fn bg(self) -> u32 {
        self.palette().bg
    }
    pub fn fg(self) -> u32 {
        self.palette().fg
    }
    pub fn panel(self) -> u32 {
        self.palette().code_bg
    }
}

/// Belge içinde bir konum: blok, hücre, karakter.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Pos {
    pub block: usize,
    pub cell: usize,
    pub ch: u32,
}

struct Laid {
    cells: Vec<(IDWriteTextLayout, f32, f32)>,
    marker: Option<IDWriteTextLayout>,
    image: Option<(ID2D1Bitmap, f32, f32)>,
    code_rects: Vec<D2D_RECT_F>,
}

#[derive(Default)]
struct State {
    h: f32,
    exact: bool,
    laid: Option<Box<Laid>>,
}

struct Target {
    rt: ID2D1RenderTarget,
    /// Kâğıda çizerken yok
    screen: Option<ID2D1HwndRenderTarget>,
    bg: ID2D1SolidColorBrush,
    fg: ID2D1SolidColorBrush,
    dim: ID2D1SolidColorBrush,
    link: ID2D1SolidColorBrush,
    line: ID2D1SolidColorBrush,
    code_bg: ID2D1SolidColorBrush,
    sel: ID2D1SolidColorBrush,
    hit: ID2D1SolidColorBrush,
    hit_now: ID2D1SolidColorBrush,
    syntax: [ID2D1SolidColorBrush; 4],
}

struct Fonts {
    body: IDWriteTextFormat,
    code: IDWriteTextFormat,
    heads: Vec<IDWriteTextFormat>,
    ui: IDWriteTextFormat,
    row: IDWriteTextFormat,
    small: IDWriteTextFormat,
}

pub struct View {
    hwnd: HWND,
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    fonts: Fonts,
    target: Option<Target>,
    pub theme: Theme,
    font: u8,
    width: u8,
    pub zoom: f32,
    pub dpi: f32,
    /// Pencere boyutu, DIP
    pub w: f32,
    pub h: f32,
    pub doc: Doc,
    pub empty: bool,
    pub note: String,
    st: Vec<State>,
    cols: Vec<Option<Vec<f32>>>,
    live: Vec<usize>,
    visible: Vec<(usize, f32)>,
    /// Ekranın üstündeki blok ve o bloğun içindeki kayma
    top: usize,
    off: f32,
    /// Blok henüz ölçülmediyse `off` yerine blok içindeki oran
    frac: Option<f32>,
    pub sel: Option<(Pos, Pos)>,
    pub needle: Vec<u16>,
    pub matches: Vec<Pos>,
    pub current: usize,
    pub bar: Option<D2D_RECT_F>,
    toc: Vec<(usize, u8, Vec<u16>)>,
    /// En üst başlık düzeyi; girinti buna göre
    toc_low: u8,
    /// Panelde görünen satırların hazır yazıları
    toc_rows: Vec<(usize, f32, IDWriteTextLayout)>,
    /// Geniş pencerede panel açık mı (hatırlanır)
    pub toc_on: bool,
    /// Dar pencerede metnin üstüne geçici olarak açıldı
    pub toc_over: bool,
    toc_scroll: f32,
    toc_now: usize,
    pub recent: Vec<Recent>,
    /// Farenin altındaki satır (içindekiler ya da son açılanlar)
    pub hover: Option<usize>,
    /// Yazdırırken kenar boşluğu ve sayfanın iç yüksekliği
    page: Option<(f32, f32)>,
}

fn rgb(v: u32) -> D2D1_COLOR_F {
    let c = |s: u32| ((v >> s) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: 1.0 }
}

fn alpha(v: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a, ..rgb(v) }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

fn round(r: D2D_RECT_F, k: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: r, radiusX: k, radiusY: k }
}

fn range(start: u32, length: u32) -> DWRITE_TEXT_RANGE {
    DWRITE_TEXT_RANGE { startPosition: start, length }
}

#[derive(Clone, Copy)]
enum Face {
    Sans,
    Book,
    Code,
}

fn format(dw: &IDWriteFactory, face: Face, bold: bool, size: f32, spacing: f32) -> Result<IDWriteTextFormat> {
    // Yazı tipinin kendi satır yüksekliği ve taban çizgisi; metin satırın ortasında dursun diye.
    let (name, own, base) = match face {
        Face::Sans => (w!("Segoe UI"), 1.33, 1.08),
        Face::Book => (w!("Georgia"), 1.136, 0.917),
        Face::Code => (w!("Consolas"), 1.33, 1.08),
    };
    unsafe {
        let f = dw.CreateTextFormat(
            name,
            None,
            if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from(dil::t().locale),
        )?;
        let line = size * spacing;
        f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, (line - size * own) / 2.0 + size * base)?;
        Ok(f)
    }
}

fn fonts(dw: &IDWriteFactory, z: f32, font: u8) -> Result<Fonts> {
    let face = if font == 1 { Face::Book } else { Face::Sans };
    let ui = format(dw, Face::Sans, false, 14.0, 1.5)?;
    let row = format(dw, Face::Sans, false, 14.0, 1.5)?;
    let small = format(dw, Face::Sans, false, 12.0, 1.4)?;
    unsafe {
        ui.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        ui.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        for f in [&row, &small] {
            // Tek satır; sığmayan ad "…" ile kısalır.
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let dots = dw.CreateEllipsisTrimmingSign(f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
        }
    }
    let code = format(dw, Face::Code, false, 14.0 * z, 1.45)?;
    unsafe { code.SetIncrementalTabStop(14.0 * z * 0.55 * 4.0)? };
    Ok(Fonts {
        body: format(dw, face, false, 16.0 * z, 1.6)?,
        code,
        heads: [30.0, 24.0, 20.0, 17.5, 16.0, 15.0]
            .iter()
            .map(|s| format(dw, face, true, s * z, 1.35))
            .collect::<Result<_>>()?,
        ui,
        row,
        small,
    })
}

/// Bir metin aralığının satır satır kapladığı dikdörtgenler.
fn rects(l: &IDWriteTextLayout, start: u32, len: u32, x: f32, y: f32) -> Vec<D2D_RECT_F> {
    if len == 0 {
        return vec![];
    }
    unsafe {
        let mut n = 0;
        let mut v = vec![DWRITE_HIT_TEST_METRICS::default(); 8];
        if l.HitTestTextRange(start, len, x, y, Some(&mut v), &mut n).is_err() {
            v = vec![DWRITE_HIT_TEST_METRICS::default(); n as usize];
            if l.HitTestTextRange(start, len, x, y, Some(&mut v), &mut n).is_err() {
                return vec![];
            }
        }
        v.truncate(n as usize);
        v.iter().map(|m| rect(m.left, m.top, m.width, m.height)).collect()
    }
}

/// Pencere oluşturulurken arka planda çalışır: kitaplıkları ve yazı tiplerini önceden yükler.
pub fn warm_up(font: u8) {
    unsafe {
        crate::system_dll(w!("d3d10warp.dll"));
        let Ok(dw) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else { return };
        let Ok(f) = fonts(&dw, 1.0, font) else { return };
        let text: Vec<u16> = "Aa ğ •".encode_utf16().collect();
        for f in [&f.body, &f.heads[0], &f.code] {
            if let Ok(l) = dw.CreateTextLayout(&text, f, 500.0, 100.0) {
                View::height_of(&l);
            }
        }
    }
}

impl View {
    pub fn new(hwnd: HWND, theme: Theme, (font, width): (u8, u8), zoom: f32, dpi: f32) -> Result<View> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(View {
                hwnd,
                fonts: fonts(&dw, zoom, font)?,
                d2d,
                dw,
                target: None,
                theme,
                font,
                width,
                zoom,
                dpi,
                w: 0.0,
                h: 0.0,
                doc: Doc::default(),
                empty: true,
                note: String::new(),
                st: vec![],
                cols: vec![],
                live: vec![],
                visible: vec![],
                top: 0,
                off: 0.0,
                frac: None,
                sel: None,
                needle: vec![],
                matches: vec![],
                current: 0,
                bar: None,
                toc: vec![],
                toc_low: 1,
                toc_rows: vec![],
                toc_on: false,
                toc_over: false,
                toc_scroll: 0.0,
                toc_now: 0,
                recent: vec![],
                hover: None,
                page: None,
            })
        }
    }

    pub fn set_doc(&mut self, doc: Doc, keep: bool) {
        let place = if keep { self.place() } else { (0, 0.0) };
        self.doc = doc;
        self.empty = false;
        self.note.clear();
        self.sel = None;
        self.hover = None;
        self.toc = self
            .doc
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match b.kind {
                Kind::Heading(n) => Some((i, n, b.cells[0].text.iter().map(|&u| if u == 10 { 32 } else { u }).collect())),
                _ => None,
            })
            .collect();
        self.toc_low = self.toc.iter().map(|t| t.1).min().unwrap_or(1);
        self.toc_rows.clear();
        if !keep {
            self.toc_scroll = 0.0;
            self.toc_over = false;
        }
        self.go(place);
        self.relayout();
        self.search();
    }

    /// Genişlik, yakınlaştırma ya da belge değişince tüm ölçüler geçersizleşir; okunan yer korunur.
    pub fn relayout(&mut self) {
        let place = self.place();
        self.live.clear();
        self.visible.clear();
        self.cols = vec![None; self.doc.tables.len()];
        self.st = (0..self.doc.blocks.len()).map(|i| State { h: self.estimate(i), ..Default::default() }).collect();
        self.go(place);
    }

    pub fn resize(&mut self, px_w: u32, px_h: u32) {
        let (w, h) = (px_w as f32 * 96.0 / self.dpi, px_h as f32 * 96.0 / self.dpi);
        let changed = self.column_for(w) != self.column();
        self.w = w;
        self.h = h;
        if let Some(t) = self.target.as_ref().and_then(|t| t.screen.as_ref()) {
            if unsafe { t.Resize(&D2D_SIZE_U { width: px_w.max(1), height: px_h.max(1) }) }.is_err() {
                self.drop_target();
            }
        }
        if w >= DOCK {
            self.toc_over = false;
        }
        if changed || self.st.len() != self.doc.blocks.len() {
            self.relayout();
        }
    }

    pub fn set_zoom(&mut self, z: f32) -> Result<()> {
        self.zoom = z.clamp(0.5, 3.0);
        self.fonts = fonts(&self.dw, self.zoom, self.font)?;
        self.relayout();
        Ok(())
    }

    pub fn set_look(&mut self, font: u8, width: u8) -> Result<()> {
        (self.font, self.width) = (font, width);
        self.set_zoom(self.zoom)
    }

    pub fn look(&self) -> (u8, u8) {
        (self.font, self.width)
    }

    /// Fırçalar ve resimler ekran hedefine bağlıdır; hedef gidince önbellek de boşaltılır.
    pub fn drop_target(&mut self) {
        self.target = None;
        for i in self.live.drain(..) {
            self.st[i].laid = None;
        }
    }

    fn docked(&self, w: f32) -> f32 {
        if self.toc_on && w >= DOCK && !self.empty { PANEL } else { 0.0 }
    }

    fn column_for(&self, w: f32) -> f32 {
        if let Some((margin, _)) = self.page {
            return w - 2.0 * margin;
        }
        let max = WIDTHS[self.width.min(2) as usize] * self.zoom.max(1.0);
        (w - self.docked(w) - 2.0 * SIDE).min(max).max(80.0).floor()
    }

    fn column(&self) -> f32 {
        self.column_for(self.w)
    }

    fn left(&self) -> f32 {
        if let Some((margin, _)) = self.page {
            return margin;
        }
        let d = self.docked(self.w);
        d + ((self.w - d - self.column()) / 2.0).floor()
    }

    fn before(&self, i: usize) -> f32 {
        match self.doc.blocks[i].kind {
            Kind::Heading(n) if i > 0 => (if n <= 2 { 18.0 } else { 10.0 }) * self.zoom,
            _ if i == 0 => if self.page.is_some() { 0.0 } else { TOP },
            _ => 0.0,
        }
    }

    fn after(&self, i: usize) -> f32 {
        self.doc.blocks[i].after * self.zoom + if i + 1 == self.doc.blocks.len() && self.page.is_none() { TOP * 2.0 } else { 0.0 }
    }

    fn line_height(&self, k: &Kind) -> f32 {
        self.zoom
            * match k {
                Kind::Code { .. } => 14.0 * 1.45,
                Kind::Heading(n) => [30.0, 24.0, 20.0, 17.5, 16.0, 15.0][(*n as usize - 1).min(5)] * 1.35,
                _ => 16.0 * 1.6,
            }
    }

    fn estimate(&self, i: usize) -> f32 {
        let b = &self.doc.blocks[i];
        let lh = self.line_height(&b.kind);
        let w = (self.column() - b.x * self.zoom).max(60.0);
        let inner = match &b.kind {
            Kind::Rule => 1.0,
            Kind::Image(_) => 240.0,
            Kind::Row { .. } => lh + 2.0 * CELL_Y,
            Kind::Code { first, last, .. } => {
                let lines = b.cells[0].text.iter().filter(|&&c| c == 10).count() + 1;
                lines as f32 * lh + (*first as u8 + *last as u8) as f32 * CODE_PAD
            }
            _ => ((b.cells[0].text.len() as f32 * lh * 0.32 / w).ceil()).max(1.0) * lh,
        };
        inner + self.before(i) + self.after(i)
    }

    fn style(&self, l: &IDWriteTextLayout, c: &Cell, t: &Target) -> Result<()> {
        unsafe {
            for s in &c.spans {
                let r = range(s.start, s.len);
                if s.style & BOLD != 0 {
                    l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, r)?;
                }
                if s.style & ITALIC != 0 {
                    l.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, r)?;
                }
                if s.style & STRIKE != 0 {
                    l.SetStrikethrough(true, r)?;
                }
                if s.style & CODE != 0 {
                    l.SetFontFamilyName(w!("Consolas"), r)?;
                    let mut size = 0.0;
                    l.GetFontSize(s.start, &mut size, None)?;
                    l.SetFontSize(size * 0.92, r)?;
                }
                if s.link != 0 {
                    l.SetDrawingEffect(&t.link, r)?;
                }
            }
        }
        Ok(())
    }

    fn height_of(l: &IDWriteTextLayout) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        m.height.ceil()
    }

    /// Sütun genişlikleri: sığıyorsa doğal genişlik, sığmıyorsa dar sütunlar korunup geniş olanlar paylaşılır.
    fn columns(&mut self, table: usize, avail: f32) -> Result<Vec<f32>> {
        if let Some(Some(c)) = self.cols.get(table) {
            return Ok(c.clone());
        }
        let t = &self.doc.tables[table];
        let n = t.align.len().max(1);
        let mut w = vec![24.0f32; n];
        for b in self.doc.blocks[t.first..].iter().take(t.rows.min(100)) {
            for (i, c) in b.cells.iter().enumerate().take(n) {
                let text = &c.text[..c.text.len().min(200)];
                let l = unsafe { self.dw.CreateTextLayout(text, &self.fonts.body, 1e5, 100.0)? };
                unsafe {
                    if matches!(b.kind, Kind::Row { header: true, .. }) {
                        l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range(0, text.len() as u32))?;
                    }
                    for s in c.spans.iter().filter(|s| s.style & (BOLD | CODE) != 0) {
                        l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range(s.start, s.len))?;
                    }
                    let mut m = DWRITE_TEXT_METRICS::default();
                    l.GetMetrics(&mut m)?;
                    w[i] = w[i].max(m.width.ceil() + 2.0 * CELL_X + 2.0);
                }
            }
        }
        if w.iter().sum::<f32>() > avail {
            let mut room = avail;
            let mut open: Vec<usize> = (0..n).collect();
            loop {
                let share = room / open.len() as f32;
                let (small, big): (Vec<usize>, Vec<usize>) = open.iter().partition(|&&i| w[i] <= share);
                if small.is_empty() || big.is_empty() {
                    big.iter().for_each(|&i| w[i] = share.floor());
                    break;
                }
                room -= small.iter().map(|&i| w[i]).sum::<f32>();
                open = big;
            }
        }
        self.cols[table] = Some(w.clone());
        Ok(w)
    }

    fn load_image(&self, p: &Path, max_w: f32, t: &Target) -> Result<(ID2D1Bitmap, f32, f32)> {
        unsafe {
            let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let d = f.CreateDecoderFromFilename(&HSTRING::from(p), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            let frame = d.GetFrame(0)?;
            let (mut w, mut h) = (0u32, 0u32);
            frame.GetSize(&mut w, &mut h)?;
            let max_h = self.page.map_or(f32::MAX, |p| p.1);
            let k = (max_w / w.max(1) as f32).min(max_h / h.max(1) as f32).min(self.zoom);
            let (dw, dh) = ((w as f32 * k).max(1.0), (h as f32 * k).max(1.0));
            // Büyük resimler ekranda görüneceği boyutta belleğe alınır.
            let px = |v: f32, max: u32| ((v * self.dpi / 96.0).ceil() as u32).clamp(1, max.clamp(1, 8192));
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&frame, px(dw, w), px(dh, h), WICBitmapInterpolationModeFant)?;
            let c = f.CreateFormatConverter()?;
            c.Initialize(&s, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            Ok((t.rt.CreateBitmapFromWicBitmap(&c, None)?, dw, dh))
        }
    }

    fn lay(&mut self, i: usize) -> Result<()> {
        if self.st[i].laid.is_some() {
            return Ok(());
        }
        self.ensure_target()?;
        let z = self.zoom;
        let (kind, x) = (self.doc.blocks[i].kind.clone(), self.doc.blocks[i].x * z);
        let width = (self.column() - x).max(60.0);
        let cols = match kind {
            Kind::Row { table, .. } => self.columns(table, width)?,
            _ => vec![],
        };
        let t = self.target.as_ref().unwrap();
        let b = &self.doc.blocks[i];
        let mut laid = Laid { cells: vec![], marker: None, image: None, code_rects: vec![] };
        let y0 = self.before(i);
        let mut h = 0.0f32;
        let make = |text: &[u16], f: &IDWriteTextFormat, w: f32| unsafe { self.dw.CreateTextLayout(text, f, w.max(20.0), 1e6) };
        match &kind {
            Kind::Rule => h = 1.0,
            Kind::Row { table, header } => {
                let mut cx = x;
                for (k, w) in cols.iter().enumerate() {
                    if let Some(c) = b.cells.get(k) {
                        let l = make(&c.text, &self.fonts.body, w - 2.0 * CELL_X)?;
                        unsafe {
                            if *header {
                                l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range(0, c.text.len() as u32))?;
                            }
                            l.SetTextAlignment(match self.doc.tables[*table].align[k] {
                                Alignment::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                                Alignment::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
                            })?;
                        }
                        self.style(&l, c, t)?;
                        h = h.max(Self::height_of(&l));
                        laid.cells.push((l, cx + CELL_X, y0 + CELL_Y));
                    }
                    cx += w;
                }
                h += 2.0 * CELL_Y;
            }
            Kind::Code { first, last, lang, state } => {
                let text = &b.cells[0].text;
                let l = make(text, &self.fonts.code, width - 2.0 * CODE_PAD)?;
                if *lang > 0 {
                    renk::scan(*lang, text, *state, Some(&mut |a, n, c| unsafe {
                        let brush = match c {
                            Class::Keyword => &t.syntax[0],
                            Class::Text => &t.syntax[1],
                            Class::Comment => &t.syntax[2],
                            Class::Number => &t.syntax[3],
                        };
                        let _ = l.SetDrawingEffect(brush, range(a as u32, n as u32));
                    }));
                }
                let pad = if *first { CODE_PAD } else { 0.0 };
                h = Self::height_of(&l) + pad + if *last { CODE_PAD } else { 0.0 };
                laid.cells.push((l, x + CODE_PAD, y0 + pad));
            }
            _ => {
                if let Kind::Image(p) = &kind {
                    laid.image = self.load_image(p, width, t).ok();
                }
                if let Some((_, _, ih)) = &laid.image {
                    h = *ih;
                } else {
                    let f = match kind {
                        Kind::Heading(n) => &self.fonts.heads[(n as usize - 1).min(5)],
                        _ => &self.fonts.body,
                    };
                    let l = make(&b.cells[0].text, f, width)?;
                    self.style(&l, &b.cells[0], t)?;
                    h = Self::height_of(&l);
                    laid.cells.push((l, x, y0));
                }
            }
        }
        for (k, (l, cx, cy)) in laid.cells.iter().enumerate() {
            for s in b.cells[k].spans.iter().filter(|s| s.style & CODE != 0) {
                laid.code_rects.extend(rects(l, s.start, s.len, *cx, *cy).into_iter().map(|r| D2D_RECT_F {
                    left: r.left - 2.0,
                    right: r.right + 2.0,
                    top: r.top + 2.5 * z,
                    bottom: r.bottom - 2.5 * z,
                }));
            }
        }
        if let Some(m) = &b.marker {
            let m: Vec<u16> = m.encode_utf16().collect();
            let l = make(&m, &self.fonts.body, 80.0 * z)?;
            unsafe {
                l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                if m[0] == 0x2610 || m[0] == 0x2611 {
                    l.SetFontFamilyName(w!("Segoe UI Symbol"), range(0, 1))?;
                }
            }
            laid.marker = Some(l);
        }
        h += y0 + self.after(i);
        let s = &mut self.st[i];
        s.h = h;
        s.exact = true;
        s.laid = Some(Box::new(laid));
        self.live.push(i);
        Ok(())
    }

    fn measure(&mut self, i: usize) -> f32 {
        if !self.st[i].exact && self.lay(i).is_err() {
            self.st[i].exact = true;
        }
        self.st[i].h
    }

    // ---- kaydırma ----

    pub fn scroll(&mut self, dy: f32) {
        self.anchor();
        self.off += dy;
        self.settle();
    }

    /// Bekleyen oranı, blok ölçülünce gerçek kaymaya çevirir.
    fn anchor(&mut self) {
        if let Some(f) = self.frac.take() {
            self.top = self.top.min(self.st.len().saturating_sub(1));
            self.off = if self.st.is_empty() { 0.0 } else { f * self.measure(self.top) };
        }
    }

    fn settle(&mut self) {
        self.anchor();
        let n = self.st.len();
        if n == 0 {
            self.top = 0;
            self.off = 0.0;
            return;
        }
        self.top = self.top.min(n - 1);
        while self.off < 0.0 && self.top > 0 {
            self.top -= 1;
            self.off += self.measure(self.top);
        }
        self.off = self.off.max(0.0);
        while self.top + 1 < n {
            let h = self.measure(self.top);
            if self.off < h {
                break;
            }
            self.off -= h;
            self.top += 1;
        }
        // Belgenin sonundan öteye kaydırma.
        let mut below = -self.off;
        for i in self.top..n {
            below += self.measure(i);
            if below >= self.h {
                return;
            }
        }
        let mut need = self.h;
        for i in (0..n).rev() {
            let h = self.measure(i);
            if h >= need {
                self.top = i;
                self.off = h - need;
                return;
            }
            need -= h;
        }
        self.top = 0;
        self.off = 0.0;
    }

    /// (konum, toplam) — ölçülmemiş bloklar için tahmini yükseklik kullanılır.
    pub fn extent(&self) -> (f32, f32) {
        let above: f32 = self.st[..self.top.min(self.st.len())].iter().map(|s| s.h).sum();
        let rest: f32 = self.st[self.top.min(self.st.len())..].iter().map(|s| s.h).sum();
        (above + self.off, above + rest)
    }

    pub fn scroll_to(&mut self, y: f32) {
        let mut y = y.max(0.0);
        self.frac = None;
        self.top = self.st.len().saturating_sub(1);
        for (i, s) in self.st.iter().enumerate() {
            if y < s.h {
                self.top = i;
                break;
            }
            y -= s.h;
        }
        self.off = y.min(self.st.get(self.top).map_or(0.0, |s| s.h));
        self.settle();
    }

    pub fn scroll_end(&mut self) {
        self.top = self.st.len().saturating_sub(1);
        self.off = f32::MAX / 4.0;
        self.frac = None;
        self.settle();
    }

    /// Okunan yer: blok ve blok içindeki oran. Pencere genişliğinden bağımsızdır.
    pub fn place(&self) -> (usize, f32) {
        let h = self.st.get(self.top).map_or(0.0, |s| s.h);
        (self.top, self.frac.unwrap_or(if h > 0.0 { (self.off / h).clamp(0.0, 1.0) } else { 0.0 }))
    }

    pub fn go(&mut self, (block, frac): (usize, f32)) {
        self.top = block.min(self.doc.blocks.len().saturating_sub(1));
        self.off = 0.0;
        self.frac = Some(if block == self.top { frac } else { 0.0 });
    }

    /// Konum ekranda değilse görünür hale getirir.
    fn reveal(&mut self, p: Pos) {
        if self.lay(p.block).is_err() {
            return;
        }
        let Some(laid) = &self.st[p.block].laid else { return };
        let y = laid.cells.get(p.cell).map_or(0.0, |(l, x, y)| rects(l, p.ch, 1, *x, *y).first().map_or(*y, |r| r.top));
        if let Some((_, by)) = self.visible.iter().find(|v| v.0 == p.block) {
            if by + y > 60.0 && by + y + 40.0 < self.h {
                return;
            }
        }
        self.top = p.block;
        self.off = y - self.h * 0.35;
        self.frac = None;
        self.settle();
    }

    // ---- çizim ----

    fn ensure_target(&mut self) -> Result<()> {
        if self.target.is_some() {
            return Ok(());
        }
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                // Yazılımla çizim: ekran kartı uyanmaz, bellek yarıya iner; kaydırma yine akıcı.
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                dpiX: self.dpi,
                dpiY: self.dpi,
                ..Default::default()
            };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: (self.w * self.dpi / 96.0).round().max(1.0) as u32,
                    height: (self.h * self.dpi / 96.0).round().max(1.0) as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let screen = self.d2d.CreateHwndRenderTarget(&props, &hp)?;
            self.set_target(screen.cast()?, Some(screen))
        }
    }

    fn set_target(&mut self, rt: ID2D1RenderTarget, screen: Option<ID2D1HwndRenderTarget>) -> Result<()> {
        let b = |c: D2D1_COLOR_F| unsafe { rt.CreateSolidColorBrush(&c, None) };
        let p = self.theme.palette();
        let [k, t, c, n] = p.syntax;
        self.target = Some(Target {
            bg: b(rgb(p.bg))?,
            fg: b(rgb(p.fg))?,
            dim: b(rgb(p.dim))?,
            link: b(rgb(p.link))?,
            line: b(rgb(p.line))?,
            code_bg: b(rgb(p.code_bg))?,
            sel: b(alpha(0x3B82F6, p.sel))?,
            hit: b(alpha(0xFACC15, p.hit))?,
            hit_now: b(alpha(0xF97316, 0.65))?,
            syntax: [b(rgb(k))?, b(rgb(t))?, b(rgb(c))?, b(rgb(n))?],
            rt,
            screen,
        });
        Ok(())
    }

    pub fn paint(&mut self) -> Result<()> {
        self.ensure_target()?;
        self.visible.clear();
        if !self.empty {
            self.settle();
            let mut y = -self.off;
            for i in self.top..self.st.len() {
                if y >= self.h {
                    break;
                }
                let _ = self.lay(i);
                self.visible.push((i, y));
                y += self.st[i].h;
            }
            if self.live.len() > 200 {
                let (a, b) = (self.top, self.visible.last().map_or(0, |v| v.0));
                let st = &mut self.st;
                self.live.retain(|&i| {
                    let keep = i >= a && i <= b;
                    if !keep {
                        st[i].laid = None;
                    }
                    keep
                });
            }
        }
        self.follow_toc();
        let res = unsafe { self.draw() };
        if res.is_err() {
            self.drop_target();
        }
        res
    }

    unsafe fn draw(&self) -> Result<()> {
        let t = self.target.as_ref().unwrap();
        let rt = &t.rt;
        rt.BeginDraw();
        rt.FillRectangle(&rect(0.0, 0.0, self.w, self.h), &t.bg);
        if self.empty {
            self.draw_empty(t);
        }
        let left = self.left();
        for &(i, y) in &self.visible {
            self.draw_block(t, i, left, y);
        }
        if self.toc_open() {
            self.draw_toc(t);
        }
        if let Some(r) = &self.bar {
            rt.FillRoundedRectangle(&round(*r, 8.0), &t.code_bg);
            rt.DrawRoundedRectangle(&round(*r, 8.0), &t.line, 1.0, None);
            let s = if self.needle.is_empty() {
                String::new()
            } else if self.matches.is_empty() {
                dil::t().none.into()
            } else {
                format!("{} / {}", self.current + 1, self.matches.len())
            };
            let s: Vec<u16> = s.encode_utf16().collect();
            rt.DrawText(&s, &self.fonts.ui, &rect(r.right - 96.0, r.top, 92.0, r.bottom - r.top), &t.dim, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
        rt.EndDraw(None, None)
    }

    fn text_at(&self, t: &Target, s: &[u16], f: &IDWriteTextFormat, r: D2D_RECT_F, b: &ID2D1SolidColorBrush) {
        unsafe { t.rt.DrawText(s, f, &r, b, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL) };
    }

    // ---- boş ekran ----

    /// (x, ilk satırın y'si, genişlik, satır sayısı, üst yazının yüksekliği)
    fn recent_box(&self) -> (f32, f32, f32, usize, f32) {
        let head = if self.note.is_empty() { 56.0 } else { 130.0 };
        let room = ((self.h - head - 80.0) / RECENT_ROW).max(0.0) as usize;
        let n = self.recent.len().min(MAX_RECENT).min(room);
        let w = (self.w - 2.0 * SIDE).clamp(60.0, 520.0);
        let y = ((self.h - head - 50.0 - n as f32 * RECENT_ROW) / 2.0).max(0.0) + head + 50.0;
        (((self.w - w) / 2.0).floor(), y.floor(), w, n, head)
    }

    pub fn recent_at(&self, x: f32, y: f32) -> Option<usize> {
        let (bx, by, w, n, _) = self.recent_box();
        let i = ((y - by) / RECENT_ROW).floor();
        (self.empty && x >= bx && x < bx + w && i >= 0.0 && i < n as f32).then_some(i as usize)
    }

    unsafe fn draw_empty(&self, t: &Target) {
        let u = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let head = u(if self.note.is_empty() { dil::t().drop_here } else { &self.note });
        let (x, y, w, n, hh) = self.recent_box();
        if n == 0 {
            return self.text_at(t, &head, &self.fonts.ui, rect(SIDE, 0.0, self.w - 2.0 * SIDE, self.h), &t.dim);
        }
        self.text_at(t, &head, &self.fonts.ui, rect(x, y - 50.0 - hh, w, hh), &t.dim);
        self.text_at(t, &u(dil::t().recent), &self.fonts.small, rect(x + 12.0, y - 28.0, w, 24.0), &t.dim);
        for (i, r) in self.recent.iter().take(n).enumerate() {
            let y = y + i as f32 * RECENT_ROW;
            if self.hover == Some(i) {
                t.rt.FillRoundedRectangle(&round(rect(x, y, w, RECENT_ROW - 2.0), 6.0), &t.code_bg);
            }
            let name = r.path.file_name().unwrap_or_default().to_string_lossy();
            let dir = r.path.parent().map(|p| p.to_string_lossy()).unwrap_or_default();
            self.text_at(t, &u(&name), &self.fonts.row, rect(x + 12.0, y + 3.0, w - 24.0, 21.0), &t.fg);
            self.text_at(t, &u(&dir), &self.fonts.small, rect(x + 12.0, y + 23.0, w - 24.0, 17.0), &t.dim);
        }
    }

    // ---- içindekiler ----

    pub fn toc_open(&self) -> bool {
        !self.empty && (self.docked(self.w) > 0.0 || self.toc_over)
    }

    pub fn toggle_toc(&mut self) {
        if self.empty {
            return;
        }
        self.hover = None;
        if self.w >= DOCK {
            self.toc_on = !self.toc_on;
            self.relayout();
        } else {
            self.toc_over = !self.toc_over;
        }
        self.toc_now = usize::MAX; // etkin başlık yeniden görünür kılınsın
    }

    pub fn in_toc(&self, x: f32) -> bool {
        self.toc_open() && x < PANEL
    }

    pub fn toc_at(&self, y: f32) -> Option<usize> {
        let i = ((y - TOC_TOP + self.toc_scroll) / TOC_ROW).floor();
        (i >= 0.0 && i < self.toc.len() as f32).then_some(i as usize)
    }

    pub fn toc_pick(&mut self, y: f32) {
        if let Some(i) = self.toc_at(y) {
            self.go((self.toc[i].0, 0.0));
            self.toc_over = false;
        }
    }

    pub fn toc_scroll(&mut self, dy: f32) {
        let max = (self.toc.len() as f32 * TOC_ROW + 2.0 * TOC_TOP - self.h).max(0.0);
        self.toc_scroll = (self.toc_scroll + dy).clamp(0.0, max);
    }

    /// Okunan bölümü bulur; değiştiyse panelde görünür hale getirir.
    fn follow_toc(&mut self) {
        if !self.toc_open() || self.toc.is_empty() {
            return;
        }
        let first = self.visible.iter().find(|(i, y)| y + self.st[*i].h > 30.0).map_or(self.top, |v| v.0);
        let now = self.toc.partition_point(|t| t.0 <= first).saturating_sub(1);
        if now != self.toc_now {
            self.toc_now = now;
            let y = now as f32 * TOC_ROW + TOC_TOP - self.toc_scroll;
            if y < TOC_ROW || y > self.h - 2.0 * TOC_ROW {
                self.toc_scroll += y - self.h * 0.4;
            }
        }
        self.toc_scroll(0.0);
        let from = ((self.toc_scroll - TOC_TOP) / TOC_ROW).max(0.0) as usize;
        let to = (from + (self.h / TOC_ROW) as usize + 2).min(self.toc.len());
        self.toc_rows.retain(|r| r.0 >= from && r.0 < to);
        for i in from..to {
            if self.toc_rows.iter().any(|r| r.0 == i) {
                continue;
            }
            let (_, level, name) = &self.toc[i];
            let x = 18.0 + (level - self.toc_low).min(4) as f32 * 14.0;
            let text = &name[..name.len().min(200)];
            if let Ok(l) = unsafe { self.dw.CreateTextLayout(text, &self.fonts.row, PANEL - 17.0 - x, TOC_ROW) } {
                self.toc_rows.push((i, x, l));
            }
        }
    }

    unsafe fn draw_toc(&self, t: &Target) {
        let rt = &t.rt;
        rt.FillRectangle(&rect(0.0, 0.0, PANEL, self.h), &t.bg);
        rt.FillRectangle(&rect(PANEL - 1.0, 0.0, 1.0, self.h), &t.line);
        if self.toc.is_empty() {
            let s: Vec<u16> = dil::t().no_headings.encode_utf16().collect();
            return self.text_at(t, &s, &self.fonts.ui, rect(12.0, 0.0, PANEL - 24.0, 80.0), &t.dim);
        }
        for (i, x, l) in &self.toc_rows {
            let y = TOC_TOP + *i as f32 * TOC_ROW - self.toc_scroll;
            let now = *i == self.toc_now;
            if now || self.hover == Some(*i) {
                rt.FillRoundedRectangle(&round(rect(8.0, y, PANEL - 17.0, TOC_ROW), 6.0), &t.code_bg);
            }
            rt.DrawTextLayout(Vector2 { X: *x, Y: y }, l, if now { &t.link } else { &t.fg }, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    // ---- kâğıt ----

    /// Ekrandaki görünümden bağımsız, açık temalı bir yazdırma görünümü.
    pub fn for_print(doc: Doc, font: u8, (w, h): (f32, f32), margin: f32) -> Result<View> {
        let mut v = View::new(HWND::default(), Theme::Light, (font, 1), 0.9, 96.0)?;
        (v.w, v.h, v.page) = (w, h, Some((margin, h - 2.0 * margin)));
        v.set_doc(doc, false);
        Ok(v)
    }

    pub fn factory(&self) -> &ID2D1Factory {
        &self.d2d
    }

    pub fn attach(&mut self, rt: ID2D1RenderTarget) -> Result<()> {
        self.set_target(rt, None)
    }

    /// Sayfalara bölmek için her bloğun boyu ve satır sonları.
    pub fn items(&mut self) -> Result<Vec<Item>> {
        let mut out = Vec::with_capacity(self.st.len());
        for i in 0..self.st.len() {
            self.lay(i)?;
            let mut cuts = vec![];
            for (l, _, top) in &self.st[i].laid.as_ref().unwrap().cells {
                let mut n = 0;
                let mut m = vec![];
                unsafe {
                    let _ = l.GetLineMetrics(None, &mut n);
                    m.resize(n as usize, DWRITE_LINE_METRICS::default());
                    l.GetLineMetrics(Some(&mut m), &mut n)?;
                }
                if m.len() > cuts.len() + 1 {
                    let mut y = *top;
                    cuts = m[..m.len() - 1].iter().map(|m| { y += m.height; y }).collect();
                }
            }
            let kind = &self.doc.blocks[i].kind;
            out.push(Item {
                before: self.before(i),
                after: self.after(i),
                h: self.st[i].h,
                cuts,
                solid: matches!(kind, Kind::Row { .. } | Kind::Image(_)),
                keep_next: matches!(kind, Kind::Heading(_) | Kind::Row { header: true, .. }) && i + 1 < self.st.len(),
            });
            self.forget(i);
        }
        Ok(out)
    }

    fn forget(&mut self, i: usize) {
        self.st[i].laid = None;
        self.live.retain(|&k| k != i);
    }

    pub fn draw_page(&mut self, parts: &[Part], label: &str) -> Result<()> {
        let (margin, inner) = self.page.unwrap_or_default();
        for p in parts {
            self.lay(p.item)?;
            unsafe {
                let t = self.target.as_ref().unwrap();
                let top = margin + p.y;
                t.rt.PushAxisAlignedClip(&rect(0.0, top + p.from, self.w, p.to - p.from), D2D1_ANTIALIAS_MODE_ALIASED);
                self.draw_block(t, p.item, margin, top);
                // Önceki sayfadan süren tablonun üst çizgisi
                if let (Kind::Row { table, .. }, true) = (&self.doc.blocks[p.item].kind, p.y + p.from < 0.5) {
                    let w: f32 = self.cols[*table].iter().flatten().sum();
                    t.rt.FillRectangle(&rect(margin + self.doc.blocks[p.item].x * self.zoom, margin, w, 1.0), &t.line);
                }
                t.rt.PopAxisAlignedClip();
            }
            self.forget(p.item);
        }
        let t = self.target.as_ref().unwrap();
        let s: Vec<u16> = label.encode_utf16().collect();
        self.text_at(t, &s, &self.fonts.ui, rect(margin, margin + inner + 8.0, self.w - 2.0 * margin, 24.0), &t.dim);
        Ok(())
    }

    unsafe fn draw_block(&self, t: &Target, i: usize, left: f32, y: f32) {
        let rt = &t.rt;
        let b: &Block = &self.doc.blocks[i];
        let s = &self.st[i];
        let z = self.zoom;
        let bottom = y + s.h - self.after(i);
        let y1 = y + self.before(i);
        let x = left + b.x * z;
        let right = left + self.column();
        for bar in &b.bars {
            let joined = self.doc.blocks.get(i + 1).is_some_and(|n| n.bars.contains(bar));
            let end = if joined { y + s.h } else { bottom };
            rt.FillRectangle(&rect(left + bar * z, y, 3.0, end - y), &t.line);
        }
        let Some(laid) = &s.laid else { return };
        match &b.kind {
            Kind::Rule => rt.FillRectangle(&rect(x, y1, right - x, 1.0), &t.line),
            Kind::Code { first, last, .. } => {
                // Parçalar tek kutu gibi görünsün diye yuvarlak köşeler yalnızca uçlarda kalır.
                let r = D2D_RECT_F { left: x, right, top: y1, bottom };
                rt.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
                let full = D2D_RECT_F {
                    top: if *first { r.top } else { r.top - 20.0 },
                    bottom: if *last { r.bottom } else { r.bottom + 20.0 },
                    ..r
                };
                rt.FillRoundedRectangle(&round(full, 6.0), &t.code_bg);
                rt.PopAxisAlignedClip();
            }
            Kind::Row { table, header } => {
                if let Some(Some(cols)) = self.cols.get(*table) {
                    let w: f32 = cols.iter().sum();
                    if *header {
                        rt.FillRectangle(&rect(x, y1, w, bottom - y1), &t.code_bg);
                        rt.FillRectangle(&rect(x, y1, w, 1.0), &t.line);
                    }
                    rt.FillRectangle(&rect(x, bottom - 1.0, w, 1.0), &t.line);
                    let mut cx = x;
                    for k in 0..=cols.len() {
                        let edge = if k == cols.len() { cx - 1.0 } else { cx };
                        rt.FillRectangle(&rect(edge, y1, 1.0, bottom - y1), &t.line);
                        cx += cols.get(k).unwrap_or(&0.0);
                    }
                }
            }
            Kind::Heading(n) if *n <= 2 => rt.FillRectangle(&rect(x, bottom + 5.0 * z, right - x, 1.0), &t.line),
            _ => {}
        }
        for r in &laid.code_rects {
            let r = D2D_RECT_F { left: r.left + left, right: r.right + left, top: r.top + y, bottom: r.bottom + y };
            rt.FillRoundedRectangle(&round(r, 4.0), &t.code_bg);
        }
        if let Some((bmp, w, h)) = &laid.image {
            rt.DrawBitmap(bmp, Some(&rect(x, y1, *w, *h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
        let color = match b.kind {
            Kind::Heading(6) => &t.dim,
            _ if !b.bars.is_empty() => &t.dim,
            _ => &t.fg,
        };
        if let Some(m) = &laid.marker {
            rt.DrawTextLayout(Vector2 { X: x - 88.0 * z, Y: y1 }, m, &t.dim, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        let n = self.needle.len() as u32;
        for (k, (l, cx, cy)) in laid.cells.iter().enumerate() {
            let (cx, cy) = (cx + left, cy + y);
            if n > 0 {
                let from = self.matches.partition_point(|m| (m.block, m.cell) < (i, k));
                for (j, m) in self.matches[from..].iter().enumerate().take_while(|(_, m)| (m.block, m.cell) == (i, k)) {
                    let br = if from + j == self.current { &t.hit_now } else { &t.hit };
                    for r in rects(l, m.ch, n, cx, cy) {
                        rt.FillRectangle(&r, br);
                    }
                }
            }
            if let Some((a, e)) = self.selected(i, k) {
                for r in rects(l, a, e - a, cx, cy) {
                    rt.FillRectangle(&r, &t.sel);
                }
            }
            rt.DrawTextLayout(Vector2 { X: cx, Y: cy }, l, color, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    // ---- seçim, bağlantı, arama ----

    /// Bu hücrenin seçili karakter aralığı.
    fn selected(&self, block: usize, cell: usize) -> Option<(u32, u32)> {
        let (a, b) = self.sel?;
        let (a, b) = (a.min(b), a.max(b));
        let len = self.doc.blocks[block].cells.get(cell)?.text.len() as u32;
        let key = (block, cell);
        if a == b || key < (a.block, a.cell) || key > (b.block, b.cell) {
            return None;
        }
        let s = if key == (a.block, a.cell) { a.ch.min(len) } else { 0 };
        let e = if key == (b.block, b.cell) { b.ch.min(len) } else { len };
        (e > s).then_some((s, e))
    }

    /// Ekrandaki noktaya karşılık gelen konum; ikinci değer noktanın harfin üstünde olup olmadığı.
    pub fn hit(&self, x: f32, y: f32) -> Option<(Pos, u32, bool)> {
        let &(block, by) = self.visible.iter().rev().find(|v| v.1 <= y).or(self.visible.first())?;
        let laid = self.st[block].laid.as_ref()?;
        let (x, y) = (x - self.left(), y - by);
        let cell = laid.cells.iter().rposition(|c| c.1 - CELL_X <= x).unwrap_or(0);
        let Some((l, cx, cy)) = laid.cells.get(cell) else {
            return Some((Pos { block, cell: 0, ch: 0 }, 0, false));
        };
        let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        unsafe { l.HitTestPoint(x - cx, y - cy, &mut trail, &mut inside, &mut m).ok()? };
        let ch = m.textPosition + if trail.as_bool() { m.length } else { 0 };
        let len = self.doc.blocks[block].cells[cell].text.len() as u32;
        Some((Pos { block, cell, ch: ch.min(len) }, m.textPosition, inside.as_bool()))
    }

    pub fn link_at(&self, x: f32, y: f32) -> Option<&str> {
        let (p, ch, inside) = self.hit(x, y)?;
        let c = self.doc.blocks[p.block].cells.get(p.cell)?;
        let s = c.spans.iter().find(|s| inside && s.link != 0 && ch >= s.start && ch < s.start + s.len)?;
        self.doc.links.get(s.link as usize - 1).map(|s| s.as_str())
    }

    pub fn select_word(&mut self, x: f32, y: f32) {
        let Some((p, ch, _)) = self.hit(x, y) else { return };
        let Some(c) = self.doc.blocks[p.block].cells.get(p.cell) else { return };
        let word = |i: usize| c.text.get(i).is_some_and(|&u| u == 95 || char::from_u32(u as u32).is_none_or(char::is_alphanumeric));
        let (mut a, mut b) = (ch as usize, ch as usize);
        while a > 0 && word(a - 1) {
            a -= 1
        }
        while word(b) {
            b += 1
        }
        if b > a {
            self.sel = Some((Pos { ch: a as u32, ..p }, Pos { ch: b as u32, ..p }));
        }
    }

    pub fn select_all(&mut self) {
        let Some(b) = self.doc.blocks.last() else { return };
        self.sel = Some((Pos::default(), Pos { block: self.doc.blocks.len() - 1, cell: b.cells.len().saturating_sub(1), ch: u32::MAX }));
    }

    pub fn has_selection(&self) -> bool {
        self.sel.is_some_and(|(a, b)| a != b)
    }

    pub fn selected_text(&self) -> Vec<u16> {
        let mut out: Vec<u16> = vec![];
        let Some((a, b)) = self.sel else { return out };
        let (a, b) = (a.min(b), a.max(b));
        let mut prev: Option<(usize, usize)> = None;
        for i in a.block..=b.block.min(self.doc.blocks.len().saturating_sub(1)) {
            for k in 0..self.doc.blocks[i].cells.len() {
                let Some((s, e)) = self.selected(i, k) else { continue };
                let bl = &self.doc.blocks[i];
                match prev {
                    Some((pi, _)) if pi == i => out.push(9),
                    Some(_) => out.extend([13, 10]),
                    None => {}
                }
                if let (0, 0, Some(m)) = (k, s, &bl.marker) {
                    if a.block != b.block {
                        out.extend(m.encode_utf16().chain([32]));
                    }
                }
                for &u in &bl.cells[k].text[s as usize..e as usize] {
                    if u == 10 {
                        out.push(13);
                    }
                    out.push(u);
                }
                prev = Some((i, k));
            }
        }
        out
    }

    pub fn find(&mut self, s: &[u16]) {
        self.needle = s.iter().copied().map(fold).collect();
        self.search();
        if !self.matches.is_empty() {
            self.current = self.matches.partition_point(|m| m.block < self.top) % self.matches.len();
            self.reveal(self.matches[self.current]);
        }
    }

    fn search(&mut self) {
        self.matches.clear();
        self.current = 0;
        let n = self.needle.len();
        if n == 0 {
            return;
        }
        let mut buf = vec![];
        for (block, b) in self.doc.blocks.iter().enumerate() {
            for (cell, c) in b.cells.iter().enumerate() {
                buf.clear();
                buf.extend(c.text.iter().copied().map(fold));
                let mut i = 0;
                while i + n <= buf.len() {
                    if buf[i] == self.needle[0] && buf[i..i + n] == self.needle[..] {
                        self.matches.push(Pos { block, cell, ch: i as u32 });
                        i += n;
                    } else {
                        i += 1;
                    }
                }
            }
        }
    }

    pub fn next(&mut self, back: bool) {
        let n = self.matches.len();
        if n > 0 {
            self.current = (self.current + if back { n - 1 } else { 1 }) % n;
            self.reveal(self.matches[self.current]);
        }
    }

    pub fn line(&self) -> f32 {
        16.0 * 1.6 * self.zoom
    }
}
