//! Poppler: PDF -> obrazy (`pdftoppm`) i PDF -> tekst (`pdftotext`).

use super::*;

static PPM_SETS: &[ConversionSet] = &[set(&["pdf"], &["png", "jpg", "tiff"])];
static TXT_SETS: &[ConversionSet] = &[set(&["pdf"], &["txt"])];

fn locations(bin: &str) -> Vec<String> {
    vec![
        format!("/opt/homebrew/bin/{bin}"),
        format!("/usr/local/bin/{bin}"),
        format!("%ProgramFiles%\\poppler\\Library\\bin\\{bin}.exe"),
    ]
}

fn detect_bin(bin: &str) -> Option<PathBuf> {
    let locs = locations(bin);
    let refs: Vec<&str> = locs.iter().map(String::as_str).collect();
    find_program(&[&format!("poppler/{bin}")], &[bin], &refs)
}

pub struct PdfToPpm;

impl Engine for PdfToPpm {
    fn id(&self) -> &'static str {
        "pdftoppm"
    }
    fn name(&self) -> &'static str {
        "Poppler (pdftoppm)"
    }
    fn homepage(&self) -> &'static str {
        "https://poppler.freedesktop.org/"
    }
    fn detect(&self) -> Option<PathBuf> {
        detect_bin("pdftoppm")
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        PPM_SETS
    }
    fn score(&self, _: &str, _: &str) -> u8 {
        90
    }

    /// Każda strona trafia do osobnego pliku w katalogu `<nazwa>_strony`,
    /// a `output` wskazuje na ten katalog.
    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        let dir = req.output.clone();
        let stem = req
            .input
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "strona".into());
        let flag = match req.to.as_str() {
            "jpg" => "-jpeg",
            "tiff" => "-tiff",
            _ => "-png",
        };
        let mut p = CommandPlan::new(program)
            .arg(flag)
            .arg("-r")
            .arg(req.quality.pick("96", "150", "300"))
            .arg(&req.input)
            .arg(dir.join(stem));
        p.prepare_dirs = vec![dir];
        Ok(Plan::Command(p))
    }
}

pub struct PdfToText;

impl Engine for PdfToText {
    fn id(&self) -> &'static str {
        "pdftotext"
    }
    fn name(&self) -> &'static str {
        "Poppler (pdftotext)"
    }
    fn homepage(&self) -> &'static str {
        "https://poppler.freedesktop.org/"
    }
    fn detect(&self) -> Option<PathBuf> {
        detect_bin("pdftotext")
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        TXT_SETS
    }
    fn score(&self, _: &str, _: &str) -> u8 {
        90
    }
    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        Ok(Plan::Command(
            CommandPlan::new(program)
                .args(["-layout", "-enc", "UTF-8"])
                .arg(&req.input)
                .arg(&req.output),
        ))
    }
}

/// Czy wynik konwersji jest katalogiem (wiele plików), a nie pojedynczym plikiem.
pub fn produces_directory(engine_id: &str) -> bool {
    engine_id == "pdftoppm"
}
