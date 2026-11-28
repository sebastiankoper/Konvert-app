//! Calibre (`ebook-convert`): e-booki.

use super::*;

const IN: &[&str] = &[
    "epub", "mobi", "azw3", "fb2", "docx", "odt", "rtf", "txt", "html", "pdf",
];
const OUT: &[&str] = &["epub", "mobi", "azw3", "fb2", "pdf", "txt", "docx", "rtf"];

static SETS: &[ConversionSet] = &[set(IN, OUT)];

const EBOOK: &[&str] = &["epub", "mobi", "azw3", "fb2"];

pub struct Calibre;

impl Engine for Calibre {
    fn id(&self) -> &'static str {
        "calibre"
    }
    fn name(&self) -> &'static str {
        "Calibre"
    }
    fn homepage(&self) -> &'static str {
        "https://calibre-ebook.com/download"
    }
    fn detect(&self) -> Option<PathBuf> {
        find_program(
            &["calibre/ebook-convert"],
            &["ebook-convert"],
            &[
                "/Applications/calibre.app/Contents/MacOS/ebook-convert",
                "%ProgramFiles%\\Calibre2\\ebook-convert.exe",
                "%ProgramFiles(x86)%\\Calibre2\\ebook-convert.exe",
            ],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        SETS
    }
    fn score(&self, from: &str, to: &str) -> u8 {
        if EBOOK.contains(&from) || EBOOK.contains(&to) {
            90
        } else {
            30
        }
    }

    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        Ok(Plan::Command(
            CommandPlan::new(program).arg(&req.input).arg(&req.output),
        ))
    }
}
