//! Arayüz metinleri. Dil Windows'tan alınır: Türkçe ise Türkçe, değilse İngilizce.
use std::sync::OnceLock;

macro_rules! texts {
    ($($name:ident: $tr:expr, $en:expr;)*) => {
        pub struct Texts { $(pub $name: &'static str,)* }
        static TR: Texts = Texts { $($name: $tr,)* };
        static EN: Texts = Texts { $($name: $en,)* };
    };
}

texts! {
    open: "Aç…\tCtrl+O", "Open…\tCtrl+O";
    back: "Geri\tAlt+Sol", "Back\tAlt+Left";
    edit: "Düzenle\tCtrl+E", "Edit\tCtrl+E";
    print: "Yazdır / PDF…\tCtrl+P", "Print / PDF…\tCtrl+P";
    copy: "Kopyala\tCtrl+C", "Copy\tCtrl+C";
    all: "Tümünü seç\tCtrl+A", "Select all\tCtrl+A";
    find: "Bul…\tCtrl+F", "Find…\tCtrl+F";
    toc: "İçindekiler\tCtrl+B", "Contents\tCtrl+B";
    view: "Görünüm", "View";
    theme_system: "Tema: Sistem", "Theme: System";
    theme_light: "Tema: Açık", "Theme: Light";
    theme_dark: "Tema: Koyu", "Theme: Dark";
    theme_sepia: "Tema: Sepya", "Theme: Sepia";
    font_sans: "Yazı: Sade", "Font: Clean";
    font_serif: "Yazı: Kitap", "Font: Book";
    narrow: "Genişlik: Dar", "Width: Narrow";
    normal: "Genişlik: Normal", "Width: Normal";
    wide: "Genişlik: Geniş", "Width: Wide";
    zoom_in: "Büyüt\tCtrl++", "Zoom in\tCtrl++";
    zoom_out: "Küçült\tCtrl+-", "Zoom out\tCtrl+-";
    zoom_reset: "Normal boyut\tCtrl+0", "Actual size\tCtrl+0";
    clear: "Son açılanları temizle", "Clear recent files";
    drop_here: "Bir .md dosyasını buraya sürükleyin\nya da açmak için tıklayın", "Drop a .md file here\nor click to open one";
    recent: "Son açılanlar", "Recent files";
    no_headings: "Bu belgede başlık yok", "No headings in this document";
    none: "yok", "none";
    picture: "resim", "image";
    note: "Not", "Note";
    tip: "İpucu", "Tip";
    important: "Önemli", "Important";
    warning: "Uyarı", "Warning";
    caution: "Dikkat", "Caution";
    not_found: "Dosya bulunamadı", "File not found";
    denied: "Bu dosyayı açma izni yok", "You don't have permission to open this file";
    failed: "Dosya açılamadı", "The file could not be opened";
    pick_other: "Başka bir dosya seçmek için tıklayın", "Click to choose another file";
    all_files: "Tüm dosyalar", "All files";
    print_failed: "Belge yazdırılamadı.", "The document could not be printed.";
    locale: "tr-TR", "en-US";
}

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

pub fn t() -> &'static Texts {
    static CHOICE: OnceLock<bool> = OnceLock::new();
    let turkish = *CHOICE.get_or_init(|| match std::env::var("MDOKU_DIL").as_deref() {
        Ok("tr") => true,
        Ok("en") => false,
        _ => unsafe { GetUserDefaultUILanguage() & 0x3FF == 0x1F },
    });
    if turkish { &TR } else { &EN }
}
