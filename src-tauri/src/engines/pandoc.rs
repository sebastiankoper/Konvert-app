//! Pandoc: formaty tekstowe i znacznikowe.

use super::*;

const IN: &[&str] = &[
    "md", "html", "docx", "odt", "epub", "rst", "tex", "org", "ipynb", "txt", "fb2", "rtf",
];
const OUT: &[&str] = &[
    "md", "html", "docx", "odt", "epub", "rst", "tex", "org", "ipynb", "txt", "rtf", "fb2",
];

static SETS: &[ConversionSet] = &[set(IN, OUT)];

const MARKUP: &[&str] = &["md", "rst", "tex", "org", "ipynb"];

pub struct Pandoc;

impl Engine for Pandoc {
    fn id(&self) -> &'static str {
        "pandoc"
    }
    fn name(&self) -> &'static str {
        "Pandoc"
    }
    fn homepage(&self) -> &'static str {
        "https://pandoc.org/installing.html"
    }
    fn detect(&self) -> Option<PathBuf> {
        find_program(
            &["pandoc/pandoc"],
            &["pandoc"],
            &[
                "/opt/homebrew/bin/pandoc",
                "/usr/local/bin/pandoc",
                "%LOCALAPPDATA%\\Pandoc\\pandoc.exe",
                "%ProgramFiles%\\Pandoc\\pandoc.exe",
            ],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        SETS
    }
    fn score(&self, from: &str, to: &str) -> u8 {
        if MARKUP.contains(&from) || MARKUP.contains(&to) {
            95
        } else if matches!(from, "epub" | "fb2")
            && matches!(to, "docx" | "odt" | "rtf" | "txt" | "html")
        {
            // czystszy dokument niż Calibre (bez pustych stron tytułowych z EPUB)
            92
        } else if matches!(
            (from, to),
            ("html", "docx") | ("docx", "html") | (_, "epub")
        ) {
            75
        } else if (from, to) == ("docx", "txt") {
            // LibreOffice w Windows zawiesza się na niektórych DOCX przy zapisie TXT
            85
        } else {
            40
        }
    }

    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        let mut p = CommandPlan::new(program);
        // --sandbox: Pandoc czyta tylko plik wejściowy i nie łączy się z siecią
        // (np. nie pobiera obrazków wskazanych adresem URL). Tylko dla wersji
        // z paczki: oficjalne buildy mają wbudowane pliki danych, a pakiety
        // dystrybucji Linuksa czytają je z dysku, co sandbox blokuje.
        if is_bundled(program) {
            p = p.arg("--sandbox");
        }
        let p = p
            .arg("-f")
            .arg(reader(&req.from))
            .arg("-t")
            .arg(writer(&req.to))
            .arg("-s")
            .arg("-o")
            .arg(&req.output)
            .arg(&req.input);
        Ok(Plan::Command(p))
    }
}

fn reader(ext: &str) -> &str {
    match ext {
        "md" | "txt" => "markdown",
        "tex" => "latex",
        "html" => "html",
        other => other,
    }
}

fn writer(ext: &str) -> &str {
    match ext {
        "md" => "gfm",
        "tex" => "latex",
        "txt" => "plain",
        "html" => "html5",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_formats() {
        let req = ConvertRequest {
            job_id: "1".into(),
            input: "a.md".into(),
            output: "a.tex".into(),
            from: "md".into(),
            to: "tex".into(),
            quality: Quality::Medium,
            options: Default::default(),
        };
        let Plan::Command(p) = Pandoc.plan(Path::new("pandoc"), &req).unwrap() else {
            panic!()
        };
        assert_eq!(
            p.args_lossy(),
            ["-f", "markdown", "-t", "latex", "-s", "-o", "a.tex", "a.md"]
        );
    }
}
