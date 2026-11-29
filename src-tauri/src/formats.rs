//! Katalog formatów plików znanych aplikacji.
//!
//! Format identyfikujemy po znormalizowanym rozszerzeniu (małe litery, bez kropki,
//! z ujednoliconymi aliasami, np. `jpeg` -> `jpg`).

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Image,
    Audio,
    Video,
    Document,
    Spreadsheet,
    Presentation,
    Pdf,
    Ebook,
    Markup,
    Data,
    Archive,
    Font,
    Subtitle,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct FormatInfo {
    pub ext: &'static str,
    pub label: &'static str,
    pub category: Category,
}

const fn f(ext: &'static str, label: &'static str, category: Category) -> FormatInfo {
    FormatInfo {
        ext,
        label,
        category,
    }
}

use Category::*;

pub static FORMATS: &[FormatInfo] = &[
    // Obrazy
    f("jpg", "JPEG", Image),
    f("png", "PNG", Image),
    f("webp", "WebP", Image),
    f("avif", "AVIF", Image),
    f("heic", "HEIC", Image),
    f("gif", "GIF", Image),
    f("bmp", "BMP", Image),
    f("tiff", "TIFF", Image),
    f("ico", "ICO (ikona)", Image),
    f("svg", "SVG", Image),
    f("psd", "Photoshop PSD", Image),
    f("tga", "TGA", Image),
    f("cr2", "Canon RAW (CR2)", Image),
    f("nef", "Nikon RAW (NEF)", Image),
    f("arw", "Sony RAW (ARW)", Image),
    f("dng", "Adobe DNG", Image),
    // Audio
    f("mp3", "MP3", Audio),
    f("wav", "WAV", Audio),
    f("flac", "FLAC", Audio),
    f("aac", "AAC", Audio),
    f("m4a", "M4A", Audio),
    f("ogg", "OGG Vorbis", Audio),
    f("opus", "Opus", Audio),
    f("wma", "WMA", Audio),
    f("aiff", "AIFF", Audio),
    // Wideo
    f("mp4", "MP4", Video),
    f("mkv", "MKV", Video),
    f("avi", "AVI", Video),
    f("mov", "MOV", Video),
    f("webm", "WebM", Video),
    f("flv", "FLV", Video),
    f("wmv", "WMV", Video),
    f("m4v", "M4V", Video),
    f("mpg", "MPEG", Video),
    f("ts", "MPEG-TS", Video),
    f("3gp", "3GP", Video),
    // Dokumenty
    f("docx", "Word (DOCX)", Document),
    f("doc", "Word 97-2003 (DOC)", Document),
    f("odt", "OpenDocument Text", Document),
    f("rtf", "RTF", Document),
    f("txt", "Tekst (TXT)", Document),
    f("html", "HTML", Document),
    // Arkusze
    f("xlsx", "Excel (XLSX)", Spreadsheet),
    f("xls", "Excel 97-2003 (XLS)", Spreadsheet),
    f("ods", "OpenDocument Spreadsheet", Spreadsheet),
    f("csv", "CSV", Spreadsheet),
    // Prezentacje
    f("pptx", "PowerPoint (PPTX)", Presentation),
    f("ppt", "PowerPoint 97-2003 (PPT)", Presentation),
    f("odp", "OpenDocument Presentation", Presentation),
    // PDF
    f("pdf", "PDF", Pdf),
    // E-booki
    f("epub", "EPUB", Ebook),
    f("mobi", "MOBI", Ebook),
    f("azw3", "Kindle AZW3", Ebook),
    f("fb2", "FictionBook (FB2)", Ebook),
    // Znaczniki
    f("md", "Markdown", Markup),
    f("rst", "reStructuredText", Markup),
    f("tex", "LaTeX", Markup),
    f("org", "Org mode", Markup),
    f("ipynb", "Jupyter Notebook", Markup),
    // Dane
    f("json", "JSON", Data),
    f("yaml", "YAML", Data),
    f("toml", "TOML", Data),
    // Archiwa
    f("zip", "ZIP", Archive),
    f("7z", "7-Zip (7Z)", Archive),
    f("rar", "RAR", Archive),
    f("tar", "TAR", Archive),
    // Czcionki
    f("ttf", "TrueType (TTF)", Font),
    f("otf", "OpenType (OTF)", Font),
    f("woff", "WOFF", Font),
    f("woff2", "WOFF2", Font),
    // Napisy
    f("srt", "SubRip (SRT)", Subtitle),
    f("vtt", "WebVTT (VTT)", Subtitle),
    f("ass", "Advanced SubStation (ASS)", Subtitle),
];

/// Ujednolica aliasy rozszerzeń.
pub fn normalize_ext(ext: &str) -> String {
    let e = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    match e.as_str() {
        "jpeg" | "jpe" | "jfif" => "jpg".into(),
        "tif" => "tiff".into(),
        "htm" | "xhtml" => "html".into(),
        "yml" => "yaml".into(),
        "markdown" => "md".into(),
        "heif" => "heic".into(),
        "aif" => "aiff".into(),
        "mpeg" => "mpg".into(),
        "oga" => "ogg".into(),
        "text" => "txt".into(),
        "ssa" => "ass".into(),
        _ => e,
    }
}

/// Zwraca znormalizowane rozszerzenie pliku (lub pusty napis).
pub fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(normalize_ext)
        .unwrap_or_default()
}

pub fn info(ext: &str) -> Option<&'static FormatInfo> {
    FORMATS.iter().find(|f| f.ext == ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_aliases() {
        assert_eq!(normalize_ext(".JPEG"), "jpg");
        assert_eq!(normalize_ext("yml"), "yaml");
        assert_eq!(ext_of(Path::new("/a/b/Plik.TIF")), "tiff");
        assert_eq!(ext_of(Path::new("bez_rozszerzenia")), "");
    }

    #[test]
    fn formats_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for f in FORMATS {
            assert!(seen.insert(f.ext), "duplikat formatu {}", f.ext);
        }
    }
}
