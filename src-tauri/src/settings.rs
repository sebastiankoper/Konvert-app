//! Ustawienia aplikacji i zestawy, zapisywane jako JSON w katalogu konfiguracji.

use crate::engines::{Options, Quality};
use crate::formats::Category;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// „light”, „dark” albo „system”.
    pub theme: String,
    /// „pl” albo „en”.
    pub language: String,
    /// Menu „Konvert” pod prawym przyciskiem w Eksploratorze Windows.
    pub explorer_menu: bool,
    /// Gdzie zapisywać wyniki; `None` = obok oryginału.
    pub output_dir: Option<PathBuf>,
    /// Sprawdzanie aktualizacji przy uruchomieniu.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            language: "pl".into(),
            explorer_menu: true,
            output_dir: None,
            check_updates: true,
        }
    }
}

impl Settings {
    pub fn english(&self) -> bool {
        self.language == "en"
    }
}

/// Zestaw: gotowe ustawienia dla określonych rodzajów plików.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    /// Nazwa w menu angielskim (dla zestawów wbudowanych).
    #[serde(default)]
    pub name_en: Option<String>,
    /// Ikona w interfejsie: photo, video, document, music, book, invoice, star.
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default)]
    pub builtin: bool,
    /// Rodzaje plików, których dotyczy zestaw.
    pub categories: Vec<Category>,
    /// Format docelowy.
    pub to: String,
    #[serde(default)]
    pub quality: Quality,
    #[serde(default)]
    pub options: Options,
    /// PDF: połącz wszystkie pliki w jeden (z kompresją `compress`).
    #[serde(default)]
    pub merge: bool,
    #[serde(default)]
    pub compress: Option<Quality>,
}

fn default_icon() -> String {
    "star".into()
}

impl Preset {
    pub fn applies_to(&self, cat: Option<Category>) -> bool {
        cat.is_some_and(|c| self.categories.contains(&c))
    }
    pub fn label(&self, english: bool) -> &str {
        if english {
            self.name_en.as_deref().unwrap_or(&self.name)
        } else {
            &self.name
        }
    }
}

pub fn builtin_presets() -> Vec<Preset> {
    use Category::*;
    let p = |id: &str,
             name: &str,
             en: &str,
             icon: &str,
             cats: Vec<Category>,
             to: &str,
             options: Options| Preset {
        id: id.into(),
        name: name.into(),
        name_en: Some(en.into()),
        icon: icon.into(),
        builtin: true,
        categories: cats,
        to: to.into(),
        quality: Quality::Medium,
        options,
        merge: false,
        compress: None,
    };
    vec![
        p(
            "zdjecia-allegro",
            "Zdjęcia na Allegro",
            "Photos for online shop",
            "photo",
            vec![Image],
            "jpg",
            Options {
                max_side: Some(2560),
                image_quality: Some(90),
                strip_metadata: true,
                ..Default::default()
            },
        ),
        p(
            "wideo-whatsapp",
            "Wideo na WhatsApp",
            "Video for WhatsApp",
            "video",
            vec![Video],
            "mp4",
            Options {
                height: Some(720),
                max_mb: Some(16.0),
                ..Default::default()
            },
        ),
        p(
            "dokument-urzad",
            "Dokument do urzędu",
            "Document for an office",
            "document",
            vec![Document, Image, Pdf, Spreadsheet, Presentation],
            "pdf",
            Options {
                pdfa: true,
                max_mb: Some(5.0),
                grayscale: true,
                ..Default::default()
            },
        ),
        p(
            "muzyka-auto",
            "Muzyka do auta",
            "Music for the car",
            "music",
            vec![Audio, Video],
            "mp3",
            Options {
                audio_kbps: Some(320),
                ..Default::default()
            },
        ),
        p(
            "ebook-kindle",
            "E-book na Kindle",
            "E-book for Kindle",
            "book",
            vec![Ebook],
            "azw3",
            Options::default(),
        ),
        Preset {
            merge: true,
            compress: Some(Quality::Medium),
            ..p(
                "faktury",
                "Faktury do księgowej",
                "Invoices for the accountant",
                "invoice",
                vec![Pdf],
                "pdf",
                Options::default(),
            )
        },
    ]
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(value)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Pliki ustawień w katalogu konfiguracji aplikacji.
#[derive(Debug, Clone)]
pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    pub fn settings(&self) -> Settings {
        read_json(&self.dir.join("ustawienia.json")).unwrap_or_default()
    }
    pub fn save_settings(&self, s: &Settings) -> anyhow::Result<()> {
        write_json(&self.dir.join("ustawienia.json"), s)
    }
    pub fn presets(&self) -> Vec<Preset> {
        read_json(&self.dir.join("zestawy.json")).unwrap_or_else(builtin_presets)
    }
    pub fn save_presets(&self, p: &[Preset]) -> anyhow::Result<()> {
        write_json(&self.dir.join("zestawy.json"), &p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_roundtrip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("konvert-ust-{}", std::process::id()));
        let st = Store { dir: dir.clone() };
        assert_eq!(st.settings(), Settings::default());
        assert_eq!(st.presets().len(), 6);
        let s = Settings {
            language: "en".into(),
            explorer_menu: false,
            ..Default::default()
        };
        st.save_settings(&s).unwrap();
        assert_eq!(st.settings(), s);
        let mut p = builtin_presets();
        p.truncate(2);
        p[0].options.max_side = Some(1000);
        st.save_presets(&p).unwrap();
        assert_eq!(st.presets(), p);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn preset_categories() {
        let p = builtin_presets();
        let urzad = p.iter().find(|p| p.id == "dokument-urzad").unwrap();
        assert!(urzad.applies_to(Some(Category::Image)));
        assert!(!urzad.applies_to(Some(Category::Video)));
        assert!(urzad.options.needs_pdf_post());
        let json = serde_json::to_string(urzad).unwrap();
        assert!(json.contains("\"maxMb\":5.0"), "{json}");
    }
}
