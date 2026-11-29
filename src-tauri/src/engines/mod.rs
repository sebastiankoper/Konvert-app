//! Abstrakcja silników konwersji.
//!
//! Każdy silnik deklaruje, jakie pary (format wejściowy -> wyjściowy) obsługuje,
//! jak wykryć swój program w systemie i jak zbudować **plan** konwersji.
//! Plan to albo wywołanie zewnętrznego programu (FFmpeg, LibreOffice, ...),
//! albo funkcja natywna w Ruście. Wykonaniem planu zajmuje się `runner`.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub mod calibre;
pub mod data;
pub mod ffmpeg;
pub mod imagemagick;
pub mod libreoffice;
pub mod pandoc;
pub mod pdf2docx;
pub mod poppler;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Low,
    #[default]
    Medium,
    High,
}

impl Quality {
    /// Wybiera jedną z trzech wartości zależnie od jakości.
    pub fn pick<T>(self, low: T, medium: T, high: T) -> T {
        match self {
            Quality::Low => low,
            Quality::Medium => medium,
            Quality::High => high,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConvertRequest {
    pub job_id: String,
    pub input: PathBuf,
    pub output: PathBuf,
    pub from: String,
    pub to: String,
    pub quality: Quality,
}

/// Jak odczytywać postęp z działającego programu.
#[derive(Debug, Clone, PartialEq)]
pub enum ProgressKind {
    /// Brak informacji o postępie (pasek nieokreślony).
    None,
    /// `ffmpeg -progress pipe:1`: czas wyjścia porównywany z czasem trwania wejścia.
    Ffmpeg,
}

/// Krok wykonywany po zakończeniu programu.
#[derive(Debug, Clone, PartialEq)]
pub enum PostStep {
    None,
    /// Program zapisał wynik pod inną nazwą; przenieś `produced` do `target`
    /// i usuń katalog tymczasowy.
    MoveFrom {
        produced: PathBuf,
        target: PathBuf,
        temp_dir: PathBuf,
    },
}

#[derive(Debug, Clone)]
pub struct CommandPlan {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub progress: ProgressKind,
    pub post: PostStep,
    /// Katalogi do utworzenia przed uruchomieniem.
    pub prepare_dirs: Vec<PathBuf>,
    /// Po tylu sekundach bez zakończenia program jest zabijany i uruchamiany
    /// ponownie (`retries` razy). LibreOffice potrafi rzadko zawiesić się w trybie headless.
    pub timeout_secs: Option<u64>,
    pub retries: u8,
}

impl CommandPlan {
    pub fn new(program: &Path) -> Self {
        Self {
            program: program.to_path_buf(),
            args: Vec::new(),
            progress: ProgressKind::None,
            post: PostStep::None,
            prepare_dirs: Vec::new(),
            timeout_secs: None,
            retries: 0,
        }
    }

    pub fn arg(mut self, a: impl Into<OsString>) -> Self {
        self.args.push(a.into());
        self
    }

    pub fn args<I, S>(mut self, items: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(items.into_iter().map(Into::into));
        self
    }

    /// Argumenty jako napisy (do testów i logów).
    pub fn args_lossy(&self) -> Vec<String> {
        self.args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }
}

pub type NativeFn = Box<dyn FnOnce() -> anyhow::Result<()> + Send>;

pub enum Plan {
    Command(CommandPlan),
    Native(NativeFn),
    /// Kilka programów po kolei (np. PDF → DOCX → ODT). `temp_dir` jest
    /// usuwany po zakończeniu, także po błędzie lub anulowaniu.
    Chain {
        steps: Vec<CommandPlan>,
        temp_dir: PathBuf,
    },
}

/// Zbiór konwersji: każdy format z `inputs` na każdy z `outputs` (poza identycznymi).
pub struct ConversionSet {
    pub inputs: &'static [&'static str],
    pub outputs: &'static [&'static str],
}

pub const fn set(
    inputs: &'static [&'static str],
    outputs: &'static [&'static str],
) -> ConversionSet {
    ConversionSet { inputs, outputs }
}

pub trait Engine: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn homepage(&self) -> &'static str;

    /// Znajduje program silnika w systemie. Silniki wbudowane zwracają `Some`
    /// z umowną ścieżką.
    fn detect(&self) -> Option<PathBuf>;

    fn conversions(&self) -> &'static [ConversionSet];

    /// Ocena jakości silnika dla danej pary (wyższa = lepsza). Rejestr wybiera
    /// dostępny silnik o najwyższej ocenie.
    fn score(&self, _from: &str, _to: &str) -> u8 {
        50
    }

    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan>;

    fn supports(&self, from: &str, to: &str) -> bool {
        from != to
            && self
                .conversions()
                .iter()
                .any(|s| s.inputs.contains(&from) && s.outputs.contains(&to))
    }
}

/// Wszystkie silniki znane aplikacji.
pub fn all_engines() -> Vec<Box<dyn Engine>> {
    vec![
        Box::new(ffmpeg::Ffmpeg),
        Box::new(imagemagick::ImageMagick),
        Box::new(libreoffice::LibreOffice),
        Box::new(pandoc::Pandoc),
        Box::new(calibre::Calibre),
        Box::new(poppler::PdfToPpm),
        Box::new(poppler::PdfToText),
        Box::new(pdf2docx::Pdf2Docx),
        Box::new(data::DataEngine),
    ]
}

static BUNDLED_ROOTS: std::sync::RwLock<Vec<PathBuf>> = std::sync::RwLock::new(Vec::new());

/// Ustawia katalogi z silnikami dołączonymi do aplikacji (np. `<zasoby>/engines`).
pub fn set_bundled_roots(roots: Vec<PathBuf>) {
    *BUNDLED_ROOTS.write().unwrap() = roots;
}

/// Szuka programu dołączonego do aplikacji. `rel` to ścieżka względem katalogu
/// silników, bez `.exe` (dodawane automatycznie w Windows, chyba że podano inne rozszerzenie).
pub fn find_bundled(rels: &[&str]) -> Option<PathBuf> {
    let roots = BUNDLED_ROOTS.read().unwrap();
    for root in roots.iter() {
        for rel in rels {
            let mut p = root.join(rel);
            if p.extension().is_none() && !std::env::consts::EXE_SUFFIX.is_empty() {
                p.set_extension(std::env::consts::EXE_EXTENSION);
            }
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Szuka programu: najpierw wśród silników dołączonych do aplikacji,
/// potem w PATH, na końcu w typowych miejscach instalacji.
pub fn find_program(bundled: &[&str], names: &[&str], extra_locations: &[&str]) -> Option<PathBuf> {
    if let Some(p) = find_bundled(bundled) {
        return Some(p);
    }
    for name in names {
        if let Ok(p) = which::which(name) {
            return Some(p);
        }
    }
    for loc in extra_locations {
        let p = PathBuf::from(expand_env(loc));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Czy program pochodzi z paczki aplikacji.
pub fn is_bundled(path: &Path) -> bool {
    BUNDLED_ROOTS
        .read()
        .unwrap()
        .iter()
        .any(|r| path.starts_with(r))
}

/// Rozwija `%ZMIENNA%` (Windows) w ścieżkach typowych lokalizacji.
fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%')
            && let Ok(v) = std::env::var(&after[..end])
        {
            out.push_str(&rest[..start]);
            out.push_str(&v);
            rest = &after[end + 1..];
            continue;
        }
        out.push_str(&rest[..=start]);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Unikalny katalog tymczasowy dla zadania.
pub fn temp_dir_for(job_id: &str, tag: &str) -> PathBuf {
    let safe: String = job_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    std::env::temp_dir().join(format!("konvert-{tag}-{safe}-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_env_works() {
        unsafe { std::env::set_var("KONVERT_TEST_DIR", "C:\\X") };
        assert_eq!(expand_env("%KONVERT_TEST_DIR%\\a.exe"), "C:\\X\\a.exe");
        assert_eq!(expand_env("/usr/bin/a"), "/usr/bin/a");
        assert_eq!(expand_env("%NIE_ISTNIEJE_123%\\a"), "%NIE_ISTNIEJE_123%\\a");
    }

    #[test]
    fn every_engine_format_is_known() {
        for e in all_engines() {
            for s in e.conversions() {
                for ext in s.inputs.iter().chain(s.outputs.iter()) {
                    assert!(
                        crate::formats::info(ext).is_some(),
                        "silnik {} używa nieznanego formatu {ext}",
                        e.id()
                    );
                }
            }
        }
    }
}
