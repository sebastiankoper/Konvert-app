//! Menu „Konvert ▸ …” pod prawym przyciskiem myszy w Eksploratorze Windows.
//!
//! Wpisy trafiają do `HKCU\Software\Classes\SystemFileAssociations\.<ext>\shell\Konvert`
//! (bez uprawnień administratora, tylko dla bieżącego użytkownika). Każda pozycja
//! uruchamia `Konvert.exe --to <format> "%1"` (albo `--preset`, `--tool`), a wynik
//! powstaje obok pliku bez otwierania okna.

use crate::formats::{self, Category};
use crate::registry::Registry;
use crate::settings::Preset;

#[derive(Debug, Clone, PartialEq)]
pub struct MenuItem {
    pub label: String,
    /// Argumenty przed ścieżką pliku.
    pub args: Vec<String>,
    pub separator_before: bool,
}

/// Najczęściej wybierane formaty docelowe dla rodzaju pliku (kolejność = kolejność w menu).
pub fn preferred(cat: Category) -> &'static [&'static str] {
    use Category::*;
    match cat {
        Image => &["jpg", "png", "webp", "pdf"],
        Audio => &["mp3", "wav", "flac", "m4a"],
        Video => &["mp4", "mp3", "gif", "jpg"],
        Document => &["pdf", "docx", "txt"],
        Spreadsheet => &["pdf", "xlsx", "csv"],
        Presentation => &["pdf", "pptx"],
        Pdf => &["docx", "jpg", "txt"],
        Ebook => &["epub", "azw3", "pdf"],
        Markup => &["docx", "html", "pdf"],
        Data => &["json", "yaml", "csv"],
        Archive => &["zip", "7z"],
        Font => &["woff2", "ttf", "otf"],
        Subtitle => &["srt", "vtt"],
    }
}

fn target_label(from_cat: Category, to: &str, en: bool) -> String {
    let up = to.to_uppercase();
    match (from_cat, to) {
        (Category::Video, "jpg" | "png") => {
            if en {
                format!("Frames to {up}")
            } else {
                format!("Klatki do {up}")
            }
        }
        (Category::Video, "mp3" | "m4a" | "wav") => {
            if en {
                format!("To {up} (audio only)")
            } else {
                format!("Na {up} (sam dźwięk)")
            }
        }
        _ => {
            if en {
                format!("To {up}")
            } else {
                format!("Na {up}")
            }
        }
    }
}

/// Pozycje podmenu dla pliku o danym rozszerzeniu.
pub fn menu_items(ext: &str, reg: &Registry, presets: &[Preset], en: bool) -> Vec<MenuItem> {
    let Some(cat) = formats::info(ext).map(|f| f.category) else {
        return vec![];
    };
    let targets = reg.targets_for(ext);
    let mut items: Vec<MenuItem> = preferred(cat)
        .iter()
        .filter(|t| **t != ext && targets.iter().any(|o| o.format == **t && o.available))
        .take(4)
        .map(|t| MenuItem {
            label: target_label(cat, t, en),
            args: vec!["--to".into(), t.to_string()],
            separator_before: false,
        })
        .collect();

    let tool = |label_pl: &str, label_en: &str, kind: &str| MenuItem {
        label: if en { label_en.into() } else { label_pl.into() },
        args: vec!["--tool".into(), kind.into()],
        separator_before: false,
    };
    let tools_ok = |id: &str| reg.program_path(id).is_some();
    let mut extra = Vec::new();
    if cat == Category::Pdf && tools_ok("ghostscript") {
        extra.push(tool("Zmniejsz PDF", "Compress PDF", "pdf-compress"));
        extra.push(tool("PDF/A do urzędu", "PDF/A for archiving", "pdf-a"));
    }
    if (cat == Category::Image || cat == Category::Pdf) && tools_ok("tesseract") {
        extra.push(tool(
            "Tekst ze skanu (Word)",
            "Text from scan (Word)",
            "ocr",
        ));
    }
    if let Some(first) = extra.first_mut() {
        first.separator_before = !items.is_empty();
    }
    items.extend(extra);

    let mut first_preset = true;
    for p in presets.iter().filter(|p| p.applies_to(Some(cat))) {
        // zestaw ma sens, gdy jego format docelowy jest osiągalny z tego pliku
        let reachable =
            p.merge || p.to == ext || targets.iter().any(|o| o.format == p.to && o.available);
        if !reachable {
            continue;
        }
        items.push(MenuItem {
            label: if en {
                format!("Preset: {}", p.label(true))
            } else {
                format!("Zestaw: {}", p.label(false))
            },
            args: vec!["--preset".into(), p.id.clone()],
            separator_before: first_preset && !items.is_empty(),
        });
        first_preset = false;
    }
    items.push(MenuItem {
        label: if en {
            "Open in Konvert…".into()
        } else {
            "Otwórz w Konvert…".into()
        },
        args: vec![],
        separator_before: !items.is_empty(),
    });
    items
}

/// Wszystkie rozszerzenia, dla których dodajemy menu (każdy format wejściowy).
pub fn menu_extensions(reg: &Registry) -> Vec<&'static str> {
    reg.all_pairs().keys().copied().collect()
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::path::Path;
    use winreg::RegKey;
    use winreg::enums::*;

    const ROOT: &str = r"Software\Classes\SystemFileAssociations";
    /// ECF_SEPARATORBEFORE
    const SEPARATOR_BEFORE: u32 = 0x20;

    fn quote(arg: &str) -> String {
        if arg.contains(' ') || arg.is_empty() {
            format!("\"{arg}\"")
        } else {
            arg.to_string()
        }
    }

    pub fn register(
        exe: &Path,
        reg: &Registry,
        presets: &[Preset],
        en: bool,
    ) -> anyhow::Result<usize> {
        unregister();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let exe_s = exe.display().to_string();
        let mut n = 0;
        for ext in menu_extensions(reg) {
            let items = menu_items(ext, reg, presets, en);
            if items.is_empty() {
                continue;
            }
            let (key, _) = hkcu.create_subkey(format!(r"{ROOT}\.{ext}\shell\Konvert"))?;
            key.set_value("MUIVerb", &"Konvert")?;
            key.set_value("Icon", &format!("\"{exe_s}\",0"))?;
            key.set_value("SubCommands", &"")?;
            key.set_value("MultiSelectModel", &"Player")?;
            for (i, item) in items.iter().enumerate() {
                let (sub, _) = key.create_subkey(format!(r"shell\{:02}", i + 1))?;
                sub.set_value("MUIVerb", &item.label)?;
                if item.separator_before {
                    sub.set_value("CommandFlags", &SEPARATOR_BEFORE)?;
                }
                let args: Vec<String> = item.args.iter().map(|a| quote(a)).collect();
                let cmd = if args.is_empty() {
                    format!("\"{exe_s}\" \"%1\"")
                } else {
                    format!("\"{exe_s}\" {} \"%1\"", args.join(" "))
                };
                let (c, _) = sub.create_subkey("command")?;
                c.set_value("", &cmd)?;
            }
            n += 1;
        }
        Ok(n)
    }

    /// Usuwa menu ze wszystkich znanych rozszerzeń (także tych z poprzednich wersji).
    pub fn unregister() {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for f in formats::FORMATS {
            let _ = hkcu.delete_subkey_all(format!(r"{ROOT}\.{}\shell\Konvert", f.ext));
        }
        for alias in [
            "jpeg", "tif", "htm", "yml", "markdown", "heif", "aif", "mpeg", "ssa",
        ] {
            let _ = hkcu.delete_subkey_all(format!(r"{ROOT}\.{alias}\shell\Konvert"));
        }
    }
}

#[cfg(windows)]
pub use win::{register, unregister};

#[cfg(not(windows))]
pub fn register(
    _exe: &std::path::Path,
    _reg: &Registry,
    _presets: &[Preset],
    _en: bool,
) -> anyhow::Result<usize> {
    Ok(0)
}

#[cfg(not(windows))]
pub fn unregister() {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::builtin_presets;

    #[test]
    fn video_menu_has_formats_presets_and_open() {
        let reg = Registry::new();
        if reg.program_path("ffmpeg").is_none() {
            return;
        }
        let items = menu_items("mov", &reg, &builtin_presets(), false);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels[0], "Na MP4");
        assert!(labels.contains(&"Na MP3 (sam dźwięk)"));
        assert!(labels.contains(&"Klatki do JPG"));
        assert!(labels.contains(&"Zestaw: Wideo na WhatsApp"));
        assert!(!labels.iter().any(|l| l.contains("Allegro")));
        assert_eq!(*labels.last().unwrap(), "Otwórz w Konvert…");
        assert!(items.last().unwrap().separator_before);
        assert_eq!(items[0].args, ["--to", "mp4"]);
    }

    #[test]
    fn english_labels_and_unknown_ext() {
        let reg = Registry::new();
        assert!(menu_items("xyz", &reg, &[], true).is_empty());
        let items = menu_items("png", &reg, &builtin_presets(), true);
        assert_eq!(items.last().unwrap().label, "Open in Konvert…");
    }
}
