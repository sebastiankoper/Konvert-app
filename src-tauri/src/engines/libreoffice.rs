//! LibreOffice (tryb headless): dokumenty, arkusze i prezentacje.

use super::*;

const DOC_IN: &[&str] = &["docx", "doc", "odt", "rtf", "txt", "html"];
const DOC_OUT: &[&str] = &["pdf", "docx", "doc", "odt", "rtf", "txt", "html", "epub"];
const SHEET_IN: &[&str] = &["xlsx", "xls", "ods", "csv"];
const SHEET_OUT: &[&str] = &["pdf", "xlsx", "xls", "ods", "csv", "html"];
const PRES_IN: &[&str] = &["pptx", "ppt", "odp"];
const PRES_OUT: &[&str] = &["pdf", "pptx", "ppt", "odp", "png", "jpg"];

static SETS: &[ConversionSet] = &[
    set(DOC_IN, DOC_OUT),
    set(SHEET_IN, SHEET_OUT),
    set(PRES_IN, PRES_OUT),
    // PDF → dokumenty robi pdf2docx: import PDF w LibreOffice daje ramki
    // rysunkowe, które w Wordzie wyglądają jak puste strony.
];

pub struct LibreOffice;

impl Engine for LibreOffice {
    fn id(&self) -> &'static str {
        "libreoffice"
    }
    fn name(&self) -> &'static str {
        "LibreOffice"
    }
    fn homepage(&self) -> &'static str {
        "https://www.libreoffice.org/download/"
    }
    fn detect(&self) -> Option<PathBuf> {
        find_program(
            // w Windows soffice.com czeka na zakończenie konwersji, soffice.exe nie zawsze
            &[
                "libreoffice/program/soffice.com",
                "libreoffice/program/soffice",
            ],
            &["soffice", "libreoffice"],
            &[
                "/Applications/LibreOffice.app/Contents/MacOS/soffice",
                "%ProgramFiles%\\LibreOffice\\program\\soffice.com",
                "%ProgramFiles%\\LibreOffice\\program\\soffice.exe",
                "%ProgramFiles(x86)%\\LibreOffice\\program\\soffice.exe",
                "/opt/libreoffice/program/soffice",
                "/usr/lib/libreoffice/program/soffice",
            ],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        SETS
    }
    fn score(&self, from: &str, to: &str) -> u8 {
        // EPUB z dokumentów lepiej robi Pandoc/Calibre; HTML<->DOCX też Pandoc.
        match (from, to) {
            (_, "epub") => 40,
            ("html", "docx") | ("docx", "html") => 60,
            _ => 80,
        }
    }

    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        let temp = temp_dir_for(&req.job_id, "lo");
        // Osobny profil dla każdego zadania pozwala uruchamiać kilka konwersji naraz.
        let profile = temp.join("profile");
        let out_dir = temp.join("out");
        let stem = req
            .input
            .file_stem()
            .ok_or_else(|| anyhow::anyhow!("nieprawidłowa nazwa pliku"))?;
        let mut produced_name = stem.to_os_string();
        produced_name.push(".");
        produced_name.push(&req.to);
        let produced = out_dir.join(produced_name);

        let mut p = CommandPlan::new(program)
            .arg(format!("-env:UserInstallation={}", file_url(&profile)))
            .args(["--headless", "--norestore", "--nolockcheck"]);
        if req.from == "html" {
            // bez tego HTML otwiera się w Writer/Web, który nie zapisuje DOC ani RTF
            p = p.arg("--infilter=HTML (StarWriter)");
        }
        p = p
            .arg("--convert-to")
            .arg(convert_to_spec(&req.from, &req.to))
            .arg("--outdir")
            .arg(&out_dir)
            .arg(&req.input);
        p.prepare_dirs = vec![out_dir.clone()];
        // 2 min + 1 min na każdy MB wejścia (duże prezentacje), najwyżej 30 min
        let mb = std::fs::metadata(&req.input)
            .map(|m| m.len() / 1_048_576)
            .unwrap_or(0);
        p.timeout_secs = Some((120 + 60 * mb).min(1800));
        p.retries = 1;
        p.post = PostStep::MoveFrom {
            produced,
            target: req.output.clone(),
            temp_dir: temp,
        };
        Ok(Plan::Command(p))
    }
}

/// Argument `--convert-to` z filtrem tam, gdzie domyślny jest nieodpowiedni.
pub fn convert_to_spec(from: &str, to: &str) -> String {
    let sheet = SHEET_IN.contains(&from);
    match to {
        "txt" => "txt:Text (encoded):UTF8".into(),
        // 44 = przecinek, 34 = cudzysłów, 76 = UTF-8
        "csv" => "csv:Text - txt - csv (StarCalc):44,34,76".into(),
        "html" if sheet => "html:HTML (StarCalc)".into(),
        "html" => "html:XHTML Writer File:UTF8".into(),
        "png" => "png:impress_png_Export".into(),
        "jpg" => "jpg:impress_jpg_Export".into(),
        other => other.into(),
    }
}

fn file_url(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut enc = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/:-_.~".contains(&b) {
            enc.push(b as char);
        } else {
            enc.push_str(&format!("%{b:02X}"));
        }
    }
    if enc.starts_with('/') {
        format!("file://{enc}")
    } else {
        format!("file:///{enc}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_moves_output_from_temp() {
        let req = ConvertRequest {
            job_id: "abc".into(),
            input: "/docs/raport roczny.docx".into(),
            output: "/docs/raport roczny.pdf".into(),
            from: "docx".into(),
            to: "pdf".into(),
            quality: Quality::Medium,
            options: Default::default(),
        };
        let Plan::Command(p) = LibreOffice.plan(Path::new("soffice"), &req).unwrap() else {
            panic!()
        };
        let a = p.args_lossy();
        assert!(a[0].starts_with("-env:UserInstallation=file://"));
        assert!(a.contains(&"pdf".to_string()));
        match p.post {
            PostStep::MoveFrom { produced, .. } => {
                assert!(produced.ends_with("raport roczny.pdf"))
            }
            _ => panic!("brak przeniesienia wyniku"),
        }
    }

    #[test]
    fn file_url_encodes_windows_paths() {
        assert_eq!(
            file_url(Path::new("C:\\Users\\Łukasz K\\tmp")),
            "file:///C:/Users/%C5%81ukasz%20K/tmp"
        );
    }

    #[test]
    fn csv_uses_utf8_filter() {
        assert!(convert_to_spec("xlsx", "csv").ends_with("44,34,76"));
        assert_eq!(convert_to_spec("xlsx", "html"), "html:HTML (StarCalc)");
    }
}
