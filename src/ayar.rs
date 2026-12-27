//! Ayarlar ve son açılan dosyalar: %LOCALAPPDATA%\MdOku içinde iki küçük metin dosyası.
use std::path::{Path, PathBuf};

const MAX_RECENT: usize = 50;

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub w: i32,
    pub h: i32,
    pub max: bool,
    pub zoom: f32,
    /// 0 sistem, 1 açık, 2 koyu, 3 sepya
    pub theme: u8,
    /// 0 sade, 1 kitap
    pub font: u8,
    /// 0 dar, 1 normal, 2 geniş
    pub width: u8,
    pub toc: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { w: 960, h: 820, max: false, zoom: 1.0, theme: 0, font: 0, width: 1, toc: false }
    }
}

impl Settings {
    /// Tanınmayan ya da bozuk satırlar atlanır; 1.0 sürümünün "g y tam zoom" biçimi de okunur.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let old: Vec<&str> = text.split_whitespace().collect();
        if let ([w, h, m, z], false) = (&old[..], text.contains('=')) {
            for (k, v) in [("w", w), ("h", h), ("max", m), ("zoom", z)] {
                s.set(k, v);
            }
            return s;
        }
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                s.set(k.trim(), v.trim());
            }
        }
        s
    }

    fn set(&mut self, key: &str, v: &str) {
        let Some(n) = v.parse::<f32>().ok().filter(|n| n.is_finite()) else { return };
        match key {
            "w" => self.w = n.clamp(360.0, 8000.0) as i32,
            "h" => self.h = n.clamp(240.0, 8000.0) as i32,
            "max" => self.max = n != 0.0,
            "zoom" => self.zoom = n.clamp(0.5, 3.0),
            "theme" => self.theme = n.clamp(0.0, 3.0) as u8,
            "font" => self.font = n.clamp(0.0, 1.0) as u8,
            "width" => self.width = n.clamp(0.0, 2.0) as u8,
            "toc" => self.toc = n != 0.0,
            _ => {}
        }
    }

    pub fn text(&self) -> String {
        format!(
            "w={}\nh={}\nmax={}\nzoom={:.2}\ntheme={}\nfont={}\nwidth={}\ntoc={}\n",
            self.w, self.h, self.max as u8, self.zoom, self.theme, self.font, self.width, self.toc as u8
        )
    }

    pub fn load() -> Settings {
        Settings::parse(&read("ayar.txt"))
    }

    pub fn save(&self) {
        let t = self.text();
        if read("ayar.txt") != t {
            write("ayar.txt", &t);
        }
    }
}

/// Açılmış bir dosya ve okunan yer: blok numarası, blok içindeki oran.
#[derive(Clone, PartialEq, Debug)]
pub struct Recent {
    pub path: PathBuf,
    pub place: (usize, f32),
}

pub fn parse_recent(text: &str) -> Vec<Recent> {
    text.lines()
        .filter_map(|l| {
            let mut p = l.splitn(3, '\t');
            let block = p.next()?.parse().ok()?;
            let frac = p.next()?.parse::<f32>().ok().filter(|f| f.is_finite())?.clamp(0.0, 1.0);
            let path = p.next().filter(|p| !p.is_empty())?;
            Some(Recent { path: path.into(), place: (block, frac) })
        })
        .take(MAX_RECENT)
        .collect()
}

pub fn recent_text(list: &[Recent]) -> String {
    list.iter()
        .filter_map(|r| Some(format!("{}\t{:.4}\t{}\n", r.place.0, r.place.1, r.path.to_str()?)))
        .collect()
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// `front`: dosya şimdi açıldı, başa geçer. Değilse yalnızca okunan yer güncellenir.
pub fn merge(mut list: Vec<Recent>, new: Recent, front: bool) -> Vec<Recent> {
    let at = list.iter().position(|r| same(&r.path, &new.path));
    match at {
        Some(i) if !front => list[i] = new,
        _ => {
            if let Some(i) = at {
                list.remove(i);
            }
            list.insert(0, new);
        }
    }
    list.truncate(MAX_RECENT);
    list
}

pub fn recent() -> Vec<Recent> {
    parse_recent(&read("son.txt"))
}

pub fn place_of(path: &Path) -> Option<(usize, f32)> {
    recent().into_iter().find(|r| same(&r.path, path)).map(|r| r.place)
}

/// Dosya her seferinde yeniden okunup birleştirilir; açık olan başka bir pencerenin kaydı kaybolmaz.
pub fn remember(path: &Path, place: (usize, f32), front: bool) {
    write("son.txt", &recent_text(&merge(recent(), Recent { path: path.into(), place }, front)));
}

pub fn forget(path: &Path) {
    let mut l = recent();
    l.retain(|r| !same(&r.path, path));
    write("son.txt", &recent_text(&l));
}

pub fn clear() {
    if let Some(p) = file("son.txt") {
        let _ = std::fs::remove_file(p);
    }
}

fn file(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("MdOku").join(name))
}

fn read(name: &str) -> String {
    file(name).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default()
}

/// Önce geçici dosyaya yazılır, sonra yerine taşınır; yarım kalan yazma eski kaydı bozmaz.
fn write(name: &str, text: &str) {
    let Some(p) = file(name) else { return };
    let _ = p.parent().map(std::fs::create_dir_all);
    let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &p).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eski_ve_yeni_bicim() {
        let s = Settings::parse("1200 700 1 1.30");
        assert_eq!((s.w, s.h, s.max, s.zoom, s.theme), (1200, 700, true, 1.3, 0));
        let s = Settings { theme: 3, font: 1, width: 2, toc: true, ..s };
        assert_eq!(Settings::parse(&s.text()), s);
    }

    #[test]
    fn bozuk_ayar() {
        for t in ["", "x", "=", "w=", "zoom=NaN", "theme=-5\nw=abc", "1 2", "\0\0\0"] {
            let s = Settings::parse(t);
            assert_eq!((s.w, s.zoom, s.theme), (960, 1.0, 0), "{t:?}");
        }
        assert_eq!(Settings::parse("zoom=99\nw=1").zoom, 3.0);
        assert!(parse_recent("a\tb\tc\n1\n\n3\t0.5\t\n4\tinf\tC:\\x").is_empty());
    }

    #[test]
    fn son_acilanlar() {
        let r = |p: &str, b| Recent { path: p.into(), place: (b, 0.25) };
        let l = merge(vec![r("C:\\a.md", 1), r("C:\\b\tc.md", 2)], r("c:\\B\tC.md", 9), true);
        assert_eq!(l, [r("c:\\B\tC.md", 9), r("C:\\a.md", 1)]);
        let l = merge(l, r("C:\\a.md", 5), false);
        assert_eq!(l[1], r("C:\\a.md", 5));
        assert_eq!(parse_recent(&recent_text(&l)), l);
        let many = (0..80).fold(vec![], |l, i| merge(l, r(&format!("{i}"), i), true));
        assert_eq!((many.len(), many[0].place.0), (50, 79));
    }
}
