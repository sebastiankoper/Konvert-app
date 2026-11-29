//! Narzędzia PDF (Ghostscript, qpdf) i rozpoznawanie tekstu (Tesseract).
//!
//! To nie są zwykłe konwersje „format → format”, tylko operacje na plikach:
//! łączenie, dzielenie, zmniejszanie, obracanie i usuwanie stron, hasło, PDF/A, OCR.
//! Silniki są w rejestrze (lista silników w ustawieniach), ale bez par konwersji.

use super::*;
use serde::Deserialize;
use std::ffi::OsString;

pub struct Ghostscript;

impl Engine for Ghostscript {
    fn id(&self) -> &'static str {
        "ghostscript"
    }
    fn name(&self) -> &'static str {
        "Ghostscript"
    }
    fn homepage(&self) -> &'static str {
        "https://ghostscript.com/releases/gsdnld.html"
    }
    fn detect(&self) -> Option<PathBuf> {
        let names: &[&str] = if cfg!(windows) {
            &["gswin64c", "gswin32c"]
        } else {
            &["gs"]
        };
        find_program(
            &["ghostscript/bin/gswin64c", "ghostscript/bin/gs"],
            names,
            &["/opt/homebrew/bin/gs", "/usr/local/bin/gs"],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        &[]
    }
    fn plan(&self, _: &Path, _: &ConvertRequest) -> anyhow::Result<Plan> {
        anyhow::bail!("Ghostscript nie wykonuje konwersji formatów")
    }
}

pub struct Qpdf;

impl Engine for Qpdf {
    fn id(&self) -> &'static str {
        "qpdf"
    }
    fn name(&self) -> &'static str {
        "qpdf"
    }
    fn homepage(&self) -> &'static str {
        "https://github.com/qpdf/qpdf/releases"
    }
    fn detect(&self) -> Option<PathBuf> {
        find_program(
            &["qpdf/bin/qpdf"],
            &["qpdf"],
            &["/opt/homebrew/bin/qpdf", "/usr/local/bin/qpdf"],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        &[]
    }
    fn plan(&self, _: &Path, _: &ConvertRequest) -> anyhow::Result<Plan> {
        anyhow::bail!("qpdf nie wykonuje konwersji formatów")
    }
}

pub struct Tesseract;

impl Engine for Tesseract {
    fn id(&self) -> &'static str {
        "tesseract"
    }
    fn name(&self) -> &'static str {
        "Tesseract OCR"
    }
    fn homepage(&self) -> &'static str {
        "https://github.com/UB-Mannheim/tesseract/wiki"
    }
    fn detect(&self) -> Option<PathBuf> {
        find_program(
            &["tesseract/tesseract"],
            &["tesseract"],
            &[
                "%ProgramFiles%\\Tesseract-OCR\\tesseract.exe",
                "/opt/homebrew/bin/tesseract",
                "/usr/local/bin/tesseract",
            ],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        &[]
    }
    fn plan(&self, _: &Path, _: &ConvertRequest) -> anyhow::Result<Plan> {
        anyhow::bail!("Tesseract działa w module „Tekst ze skanu”")
    }
}

/// Katalog z danymi języków obok dołączonego programu (`tesseract/tessdata`).
pub fn tessdata_dir(tesseract: &Path) -> Option<PathBuf> {
    let d = tesseract.parent()?.join("tessdata");
    d.is_dir().then_some(d)
}

/// Argumenty wspólne dla każdego wywołania Tesseracta.
fn tess_base(tesseract: &Path) -> CommandPlan {
    let mut p = CommandPlan::new(tesseract);
    if let Some(d) = tessdata_dir(tesseract) {
        p = p.arg("--tessdata-dir").arg(d);
    }
    p
}

// ---------------------------------------------------------------------------
// Opis zadań

/// Jedna strona w złożonym dokumencie: plik, numer strony (od 1; 0 = cały plik), obrót w stopniach.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PdfPage {
    pub path: PathBuf,
    pub page: u32,
    #[serde(default)]
    pub rotate: i32,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum OcrFormat {
    Docx,
    Pdf,
    Txt,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Tool {
    /// Połącz / przestaw / obróć / usuń strony (jeden lub wiele plików).
    PdfCompose {
        pages: Vec<PdfPage>,
        /// Zmniejsz wynik (jakość zdjęć).
        compress: Option<Quality>,
        password: Option<String>,
    },
    /// Podziel: `ranges` = None → każda strona osobno; inaczej np. „1-3, 4-6”.
    PdfSplit {
        input: PathBuf,
        ranges: Option<String>,
    },
    PdfCompress {
        input: PathBuf,
        level: Quality,
    },
    PdfProtect {
        input: PathBuf,
        password: String,
    },
    PdfUnlock {
        input: PathBuf,
        password: String,
    },
    PdfA {
        input: PathBuf,
    },
    Ocr {
        input: PathBuf,
        /// Kody Tesseracta, np. „pol+eng”.
        lang: String,
        format: OcrFormat,
        #[serde(default)]
        deskew: bool,
        /// Tekst poprawiony przez użytkownika (dla DOCX/TXT zamiast ponownego OCR).
        text: Option<String>,
    },
}

impl Tool {
    /// Główny plik wejściowy (do nazwy wyniku i domyślnego katalogu).
    pub fn first_input(&self) -> Option<&Path> {
        match self {
            Tool::PdfCompose { pages, .. } => pages.first().map(|p| p.path.as_path()),
            Tool::PdfSplit { input, .. }
            | Tool::PdfCompress { input, .. }
            | Tool::PdfProtect { input, .. }
            | Tool::PdfUnlock { input, .. }
            | Tool::PdfA { input }
            | Tool::Ocr { input, .. } => Some(input),
        }
    }

    /// Wszystkie pliki wejściowe (sprawdzamy, czy istnieją).
    pub fn inputs(&self) -> Vec<&Path> {
        match self {
            Tool::PdfCompose { pages, .. } => {
                let mut v: Vec<&Path> = Vec::new();
                for p in pages {
                    if !v.contains(&p.path.as_path()) {
                        v.push(&p.path);
                    }
                }
                v
            }
            _ => self.first_input().into_iter().collect(),
        }
    }

    /// Przyrostek nazwy wyniku i rozszerzenie; `None` w rozszerzeniu = katalog.
    pub fn output_name(&self) -> (&'static str, Option<&'static str>) {
        match self {
            Tool::PdfCompose { pages, .. } => {
                let many = self.inputs().len() > 1;
                let _ = pages;
                (if many { "połączony" } else { "zmieniony" }, Some("pdf"))
            }
            Tool::PdfSplit { .. } => ("części", None),
            Tool::PdfCompress { .. } => ("mniejszy", Some("pdf")),
            Tool::PdfProtect { .. } => ("z hasłem", Some("pdf")),
            Tool::PdfUnlock { .. } => ("bez hasła", Some("pdf")),
            Tool::PdfA { .. } => ("PDF-A", Some("pdf")),
            Tool::Ocr { format, .. } => (
                "tekst",
                Some(match format {
                    OcrFormat::Docx => "docx",
                    OcrFormat::Pdf => "pdf",
                    OcrFormat::Txt => "txt",
                }),
            ),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Tool::PdfCompose { .. } => "qpdf",
            Tool::PdfSplit { .. } => "qpdf",
            Tool::PdfCompress { .. } => "Ghostscript",
            Tool::PdfProtect { .. } | Tool::PdfUnlock { .. } => "qpdf",
            Tool::PdfA { .. } => "Ghostscript",
            Tool::Ocr { .. } => "Tesseract OCR",
        }
    }
}

/// Programy potrzebne narzędziom (ścieżki z rejestru).
#[derive(Debug, Clone, Default)]
pub struct Programs {
    pub qpdf: Option<PathBuf>,
    pub gs: Option<PathBuf>,
    pub tesseract: Option<PathBuf>,
    pub pdftoppm: Option<PathBuf>,
    pub magick: Option<PathBuf>,
    pub pandoc: Option<PathBuf>,
}

fn need<'a>(p: &'a Option<PathBuf>, name: &str) -> anyhow::Result<&'a Path> {
    p.as_deref().ok_or_else(|| {
        anyhow::anyhow!("brak programu {name} (powinien być w instalatorze Konvert)")
    })
}

/// Plan narzędzia zapisującego wynik w `output` (plik albo katalog dla podziału).
pub fn plan_tool(
    tool: &Tool,
    output: &Path,
    job_id: &str,
    progs: &Programs,
) -> anyhow::Result<Plan> {
    let temp = temp_dir_for(job_id, "narzedzie");
    let mut steps: Vec<Step> = Vec::new();
    match tool {
        Tool::PdfCompose {
            pages,
            compress,
            password,
        } => {
            if pages.is_empty() {
                anyhow::bail!("nie wybrano żadnych stron");
            }
            let qpdf = need(&progs.qpdf, "qpdf")?;
            let password = password.as_deref().filter(|p| !p.is_empty());
            let last_is_compose = compress.is_none() && password.is_none();
            let composed = if last_is_compose {
                output.to_path_buf()
            } else {
                temp.join("1.pdf")
            };
            let mut c = compose(qpdf, pages, &composed);
            c.prepare_dirs = vec![temp.clone()];
            steps.push(c.into());
            let mut current = composed;
            if let Some(level) = compress {
                let gs = need(&progs.gs, "Ghostscript")?;
                let out = if password.is_none() {
                    output.to_path_buf()
                } else {
                    temp.join("2.pdf")
                };
                steps.push(gs_pdfwrite(gs, &current, &out, Some(*level), false, false).into());
                current = out;
            }
            if let Some(pw) = password {
                steps.push(encrypt(qpdf, &current, output, pw).into());
            }
        }
        Tool::PdfSplit { input, ranges } => {
            let qpdf = need(&progs.qpdf, "qpdf")?;
            let stem = file_stem(input);
            match ranges.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
                None => {
                    let mut p = CommandPlan::new(qpdf)
                        .arg("--warning-exit-0")
                        .arg("--split-pages")
                        .arg(input)
                        .arg(output.join(format!("{stem}-strona-%d.pdf")));
                    p.prepare_dirs = vec![output.to_path_buf()];
                    steps.push(p.into());
                }
                Some(spec) => {
                    for (a, b) in super::poppler::parse_pages(spec)? {
                        let range = match b {
                            Some(b) if b == a => a.to_string(),
                            Some(b) => format!("{a}-{b}"),
                            None => format!("{a}-z"),
                        };
                        let name = match b {
                            Some(b) if b == a => format!("{stem}-strona-{a}.pdf"),
                            Some(b) => format!("{stem}-strony-{a}-{b}.pdf"),
                            None => format!("{stem}-od-strony-{a}.pdf"),
                        };
                        let mut p = CommandPlan::new(qpdf)
                            .args(["--warning-exit-0", "--empty", "--pages"])
                            .arg(input)
                            .arg(range)
                            .arg("--")
                            .arg(output.join(name));
                        p.prepare_dirs = vec![output.to_path_buf()];
                        steps.push(p.into());
                    }
                }
            }
        }
        Tool::PdfCompress { input, level } => {
            let gs = need(&progs.gs, "Ghostscript")?;
            steps.push(gs_pdfwrite(gs, input, output, Some(*level), false, false).into());
        }
        Tool::PdfProtect { input, password } => {
            if password.is_empty() {
                anyhow::bail!("podaj hasło");
            }
            let qpdf = need(&progs.qpdf, "qpdf")?;
            steps.push(encrypt(qpdf, input, output, password).into());
        }
        Tool::PdfUnlock { input, password } => {
            let qpdf = need(&progs.qpdf, "qpdf")?;
            steps.push(
                CommandPlan::new(qpdf)
                    .arg("--warning-exit-0")
                    .arg(format!("--password={password}"))
                    .arg("--decrypt")
                    .arg(input)
                    .arg(output)
                    .into(),
            );
        }
        Tool::PdfA { input } => {
            let gs = need(&progs.gs, "Ghostscript")?;
            std::fs::create_dir_all(&temp)?;
            steps.push(pdfa(gs, input, output, &temp, false)?.into());
        }
        Tool::Ocr {
            input,
            lang,
            format,
            deskew,
            text,
        } => {
            let lang = sanitize_lang(lang);
            let edited = text.as_ref().filter(|t| !t.trim().is_empty());
            match (format, edited) {
                (OcrFormat::Txt, Some(t)) => {
                    let (t, out) = (t.clone(), output.to_path_buf());
                    steps.push(Step::Native(Box::new(move || {
                        std::fs::write(&out, t.replace('\n', LINE_END))?;
                        Ok(())
                    })));
                }
                (OcrFormat::Docx, Some(t)) => {
                    let pandoc = need(&progs.pandoc, "Pandoc")?;
                    std::fs::create_dir_all(&temp)?;
                    let html = temp.join("tekst.html");
                    std::fs::write(&html, text_to_html(t))?;
                    steps.push(html_to_docx(pandoc, &html, output).into());
                }
                _ => {
                    let tess = need(&progs.tesseract, "Tesseract OCR")?;
                    let list = ocr_prepare(input, *deskew, &temp, progs, &mut steps)?;
                    let base = temp.join("wynik");
                    let kind = match format {
                        OcrFormat::Pdf => "pdf",
                        _ => "txt",
                    };
                    let mut t = tess_base(tess)
                        .arg(list.file_name().unwrap())
                        .arg(base.file_name().unwrap())
                        .arg("-l")
                        .arg(&lang)
                        .args(["--psm", "1"])
                        .arg(kind);
                    t.prepare_dirs = vec![temp.clone()];
                    t.cwd = Some(temp.clone());
                    steps.push(t.into());
                    let produced = base.with_extension(kind);
                    match format {
                        OcrFormat::Docx => {
                            let pandoc = need(&progs.pandoc, "Pandoc")?;
                            let html = temp.join("tekst.html");
                            let (p2, h2) = (produced.clone(), html.clone());
                            steps.push(Step::Native(Box::new(move || {
                                let t = std::fs::read_to_string(&p2)?;
                                std::fs::write(&h2, text_to_html(&t))?;
                                Ok(())
                            })));
                            steps.push(html_to_docx(pandoc, &html, output).into());
                        }
                        _ => {
                            let out = output.to_path_buf();
                            let is_txt = *format == OcrFormat::Txt;
                            steps.push(Step::Native(Box::new(move || {
                                if is_txt {
                                    let t = std::fs::read_to_string(&produced)?;
                                    let t = t.replace('\u{c}', "").replace("\r\n", "\n");
                                    std::fs::write(&out, t.trim_end().replace('\n', LINE_END))?;
                                } else {
                                    move_file(&produced, &out)?;
                                }
                                Ok(())
                            })));
                        }
                    }
                }
            }
        }
    }
    Ok(Plan::Chain {
        steps,
        temp_dir: temp,
    })
}

const LINE_END: &str = if cfg!(windows) { "\r\n" } else { "\n" };

fn file_stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "dokument".into())
}

fn move_file(from: &Path, to: &Path) -> anyhow::Result<()> {
    if std::fs::rename(from, to).is_err() {
        std::fs::copy(from, to)?;
        let _ = std::fs::remove_file(from);
    }
    Ok(())
}

/// Tylko litery, cyfry, „+” i „_” (kody języków Tesseracta).
pub fn sanitize_lang(lang: &str) -> String {
    let s: String = lang
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '_')
        .collect();
    if s.is_empty() { "pol+eng".into() } else { s }
}

/// `qpdf --empty --pages a.pdf 1,2 b.pdf 1 -- wynik.pdf` z obrotami stron.
pub fn compose(qpdf: &Path, pages: &[PdfPage], output: &Path) -> CommandPlan {
    let mut p = CommandPlan::new(qpdf).args(["--warning-exit-0", "--empty", "--pages"]);
    let mut i = 0;
    while i < pages.len() {
        let file = &pages[i].path;
        let num = |p: u32| {
            if p == 0 {
                "1-z".to_string()
            } else {
                p.to_string()
            }
        };
        let mut nums = vec![num(pages[i].page)];
        let mut j = i + 1;
        while j < pages.len() && &pages[j].path == file && pages[j].page != 0 && pages[i].page != 0
        {
            nums.push(num(pages[j].page));
            j += 1;
        }
        p = p.arg(file).arg(nums.join(","));
        i = j;
    }
    p = p.arg("--");
    // obroty według numerów stron wyniku
    let mut by_angle: Vec<(i32, Vec<String>)> = Vec::new();
    for (n, pg) in pages.iter().enumerate() {
        let a = pg.rotate.rem_euclid(360);
        if a == 0 {
            continue;
        }
        match by_angle.iter_mut().find(|(x, _)| *x == a) {
            Some((_, v)) => v.push((n + 1).to_string()),
            None => by_angle.push((a, vec![(n + 1).to_string()])),
        }
    }
    for (a, nums) in by_angle {
        p = p.arg(format!("--rotate=+{a}:{}", nums.join(",")));
    }
    p.arg(output)
}

fn encrypt(qpdf: &Path, input: &Path, output: &Path, password: &str) -> CommandPlan {
    // to samo hasło do otwierania i do zmiany uprawnień, AES-256
    CommandPlan::new(qpdf)
        .arg("--warning-exit-0")
        .arg(input)
        .arg("--encrypt")
        .arg(password)
        .arg(password)
        .arg("256")
        .arg("--")
        .arg(output)
}

/// Ghostscript `pdfwrite`: kompresja (jakość zdjęć) i/lub odcienie szarości.
pub fn gs_pdfwrite(
    gs: &Path,
    input: &Path,
    output: &Path,
    level: Option<Quality>,
    gray: bool,
    pdfa_compat: bool,
) -> CommandPlan {
    let mut p = CommandPlan::new(gs).args([
        "-q",
        "-dSAFER",
        "-dBATCH",
        "-dNOPAUSE",
        "-sDEVICE=pdfwrite",
        "-dAutoRotatePages=/None",
    ]);
    if !pdfa_compat {
        p = p.arg("-dCompatibilityLevel=1.6");
    }
    if let Some(l) = level {
        p = p.arg(format!(
            "-dPDFSETTINGS={}",
            l.pick("/screen", "/ebook", "/printer")
        ));
        // obrazy zawsze w dół do rozdzielczości poziomu (domyślnie gs zostawia mniejsze o <1/3 bez zmian)
        let dpi = l.pick("96", "150", "300");
        for kind in ["Color", "Gray"] {
            p = p
                .arg(format!("-dDownsample{kind}Images=true"))
                .arg(format!("-d{kind}ImageResolution={dpi}"))
                .arg(format!("-d{kind}ImageDownsampleThreshold=1.0"));
        }
    }
    if gray {
        p = p.args([
            "-sColorConversionStrategy=Gray",
            "-dProcessColorModel=/DeviceGray",
        ]);
    }
    let mut out = OsString::from("-sOutputFile=");
    out.push(output);
    p.arg(out).arg(input)
}

/// Profil sRGB dołączony do Ghostscripta (potrzebny jako „output intent” w PDF/A).
pub fn find_srgb_icc(gs: &Path) -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    for anc in gs.ancestors().skip(1).take(4) {
        cands.push(anc.join("iccprofiles").join("srgb.icc"));
        cands.push(anc.join("share/ghostscript/iccprofiles/srgb.icc"));
    }
    cands.push("/usr/share/color/icc/ghostscript/srgb.icc".into());
    cands.push("/opt/homebrew/share/ghostscript/iccprofiles/srgb.icc".into());
    cands.push("/usr/local/share/ghostscript/iccprofiles/srgb.icc".into());
    if let Ok(v) = std::fs::read_dir("/usr/share/ghostscript") {
        for e in v.flatten() {
            cands.push(e.path().join("iccprofiles/srgb.icc"));
        }
    }
    cands.into_iter().find(|p| p.is_file())
}

/// Napis PostScriptu: ukośniki zwykłe, nawiasy i „\” poprzedzone „\”.
fn ps_string(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    s.replace('(', "\\(").replace(')', "\\)")
}

/// PDF/A-2b przez Ghostscript (z profilem sRGB jako „output intent”).
pub fn pdfa(
    gs: &Path,
    input: &Path,
    output: &Path,
    temp: &Path,
    gray: bool,
) -> anyhow::Result<CommandPlan> {
    let icc = find_srgb_icc(gs)
        .ok_or_else(|| anyhow::anyhow!("nie znaleziono profilu kolorów sRGB Ghostscripta"))?;
    let def = temp.join("pdfa_def.ps");
    std::fs::write(
        &def,
        format!(
            "%!\n/ICCProfile ({}) def\n\
[/_objdef {{icc_PDFA}} /type /stream /OBJ pdfmark\n\
[{{icc_PDFA}} << /N 3 >> /PUT pdfmark\n\
[{{icc_PDFA}} ICCProfile (r) file /PUT pdfmark\n\
[/_objdef {{OutputIntent_PDFA}} /type /dict /OBJ pdfmark\n\
[{{OutputIntent_PDFA}} << /Type /OutputIntent /S /GTS_PDFA1 /DestOutputProfile {{icc_PDFA}} \
/OutputConditionIdentifier (sRGB) /Info (sRGB IEC61966-2.1) >> /PUT pdfmark\n\
[{{Catalog}} << /OutputIntents [ {{OutputIntent_PDFA}} ] >> /PUT pdfmark\n",
            ps_string(&icc)
        ),
    )?;
    let mut read = OsString::from("--permit-file-read=");
    read.push(&icc);
    let mut p = CommandPlan::new(gs)
        .args(["-q", "-dSAFER"])
        .arg(read)
        .args([
            "-dBATCH",
            "-dNOPAUSE",
            "-sDEVICE=pdfwrite",
            "-dPDFA=2",
            "-dPDFACompatibilityPolicy=1",
            "-dAutoRotatePages=/None",
        ]);
    // PDF/A z profilem RGB: szarość też zapisujemy jako RGB (wygląda tak samo)
    let _ = gray;
    p = p.arg("-sColorConversionStrategy=RGB");
    let mut out = OsString::from("-sOutputFile=");
    out.push(output);
    Ok(p.arg(out).arg(&def).arg(input))
}

/// Obróbka wyniku PDF po konwersji (PDF/A, docelowy rozmiar, szarość) – funkcja
/// blokująca, wywołuje Ghostscript tyle razy, ile trzeba.
pub fn pdf_post(
    gs: &Path,
    raw: &Path,
    output: &Path,
    o: &Options,
    temp: &Path,
) -> anyhow::Result<()> {
    std::fs::create_dir_all(temp)?;
    let run = |p: CommandPlan| -> anyhow::Result<()> {
        let mut cmd = std::process::Command::new(&p.program);
        cmd.args(&p.args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let out = cmd.output()?;
        if !out.status.success() {
            anyhow::bail!(
                "Ghostscript zakończył się błędem: {}",
                String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .last()
                    .unwrap_or("")
            );
        }
        Ok(())
    };
    let mut current = raw.to_path_buf();
    // 1. kompresja / szarość
    let levels: Vec<Quality> = match o.max_mb {
        Some(_) => vec![Quality::High, Quality::Medium, Quality::Low],
        None => vec![],
    };
    if o.grayscale || !levels.is_empty() {
        let limit = o.max_mb.map(|mb| (mb * 1024.0 * 1024.0) as u64);
        let fits = |p: &Path| match limit {
            Some(l) => std::fs::metadata(p).map(|m| m.len() <= l).unwrap_or(false),
            None => true,
        };
        if levels.is_empty() || !fits(&current) || o.grayscale {
            let candidates = if levels.is_empty() {
                vec![None]
            } else {
                levels.into_iter().map(Some).collect()
            };
            for (i, l) in candidates.iter().enumerate() {
                let out = temp.join(format!("post-{i}.pdf"));
                run(gs_pdfwrite(gs, &current, &out, *l, o.grayscale, false))?;
                let ok = fits(&out);
                if ok || i + 1 == candidates.len() {
                    current = out;
                    break;
                }
            }
        }
    }
    // 2. PDF/A
    if o.pdfa {
        let out = temp.join("post-pdfa.pdf");
        run(pdfa(gs, &current, &out, temp, o.grayscale)?)?;
        current = out;
    }
    if current == raw {
        move_file(raw, output)
    } else {
        move_file(&current, output)
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Tekst z OCR → HTML: akapity rozdzielone pustą linią, wiersze w akapicie łączone.
pub fn text_to_html(text: &str) -> String {
    let text = text.replace('\u{c}', "\n\n").replace("\r\n", "\n");
    let mut body = String::new();
    for para in text.split("\n\n") {
        let lines: Vec<&str> = para
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let mut joined = String::new();
        for l in lines {
            if joined.ends_with('-') && !joined.ends_with(" -") {
                // przeniesienie wyrazu
                joined.pop();
                joined.push_str(l);
            } else {
                if !joined.is_empty() {
                    joined.push(' ');
                }
                joined.push_str(l);
            }
        }
        body.push_str(&format!("<p>{}</p>\n", html_escape(&joined)));
    }
    format!(
        "<!DOCTYPE html><html lang=\"pl\"><head><meta charset=\"utf-8\"><title></title></head><body>\n{body}</body></html>\n"
    )
}

fn html_to_docx(pandoc: &Path, html: &Path, output: &Path) -> CommandPlan {
    CommandPlan::new(pandoc)
        .args(["-f", "html", "-t", "docx", "-o"])
        .arg(output)
        .arg(html)
}

/// Obrazy dla Tesseracta: strony PDF (300 dpi), formaty, których nie czyta
/// (HEIC, WebP...), opcjonalnie wyprostowane. Zwraca plik z listą obrazów.
fn ocr_prepare(
    input: &Path,
    deskew: bool,
    temp: &Path,
    progs: &Programs,
    steps: &mut Vec<Step>,
) -> anyhow::Result<PathBuf> {
    let ext = crate::formats::ext_of(input);
    let pages_dir = temp.join("strony");
    let list = temp.join("lista.txt");
    let direct = matches!(ext.as_str(), "png" | "jpg" | "tiff" | "bmp");
    if ext == "pdf" {
        let pdftoppm = need(&progs.pdftoppm, "Poppler")?;
        let mut p = CommandPlan::new(pdftoppm)
            .args(["-r", "300", "-png"])
            .arg(input)
            .arg(pages_dir.join("s"));
        p.prepare_dirs = vec![pages_dir.clone()];
        steps.push(p.into());
    } else if !direct || deskew {
        let magick = need(&progs.magick, "ImageMagick")?;
        let mut src = input.as_os_str().to_os_string();
        src.push("[0]");
        let mut p = CommandPlan::new(magick).arg(src).arg("-auto-orient");
        if deskew {
            p = p.args(["-background", "white", "-deskew", "40%", "+repage"]);
        }
        let mut out = OsString::from("PNG:");
        out.push(pages_dir.join("s-1.png"));
        p = p.arg(out);
        p.prepare_dirs = vec![pages_dir.clone()];
        steps.push(p.into());
    }
    let input = input.to_path_buf();
    let magick = progs.magick.clone();
    let (pd, l2) = (pages_dir.clone(), list.clone());
    let pdf_deskew = ext == "pdf" && deskew;
    steps.push(Step::Native(Box::new(move || {
        let mut files: Vec<PathBuf> = if direct && !deskew {
            // kopia pod nazwą ASCII: Tesseract w Windows nie otwiera ścieżek z polskimi znakami
            std::fs::create_dir_all(&pd)?;
            let copy = pd.join(format!("s-1.{}", crate::formats::ext_of(&input)));
            std::fs::copy(&input, &copy)?;
            vec![copy]
        } else {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&pd)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "png"))
                .collect();
            v.sort();
            v
        };
        if pdf_deskew && let Some(m) = &magick {
            for f in &mut files {
                let mut cmd = std::process::Command::new(m);
                cmd.arg(&*f)
                    .args(["-background", "white", "-deskew", "40%", "+repage"])
                    .arg(&*f);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0800_0000);
                }
                let _ = cmd.status();
            }
        }
        if files.is_empty() {
            anyhow::bail!("nie udało się przygotować stron do rozpoznania");
        }
        // ścieżki względem katalogu roboczego Tesseracta (też z powodu polskich znaków)
        let root = l2.parent().unwrap();
        let body: Vec<String> = files
            .iter()
            .map(|f| {
                f.strip_prefix(root)
                    .unwrap_or(f)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        std::fs::create_dir_all(l2.parent().unwrap())?;
        std::fs::write(&l2, body.join("\n") + "\n")?;
        Ok(())
    })));
    Ok(list)
}

// ---------------------------------------------------------------------------
// Podgląd OCR: słowa z pewnością i położeniem

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OcrWord {
    pub text: String,
    /// Pewność 0–100.
    pub conf: f32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrPage {
    pub width: u32,
    pub height: u32,
    pub words: Vec<OcrWord>,
    pub text: String,
}

/// Wynik `tesseract ... tsv` → słowa i tekst (akapity oddzielone pustą linią).
pub fn parse_tsv(tsv: &str) -> OcrPage {
    let mut page = OcrPage {
        width: 0,
        height: 0,
        words: Vec::new(),
        text: String::new(),
    };
    let mut last: Option<(u32, u32, u32)> = None; // blok, akapit, linia
    for line in tsv.lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        if c.len() < 12 {
            continue;
        }
        let n = |i: usize| c[i].trim().parse::<u32>().unwrap_or(0);
        let level = n(0);
        if level == 1 {
            page.width = n(8);
            page.height = n(9);
        }
        if level != 5 {
            continue;
        }
        let text = c[11].trim();
        if text.is_empty() {
            continue;
        }
        let key = (n(2), n(3), n(4));
        if let Some(prev) = last {
            if (prev.0, prev.1) != (key.0, key.1) {
                page.text.push_str("\n\n");
            } else if prev.2 != key.2 {
                page.text.push('\n');
            } else {
                page.text.push(' ');
            }
        }
        last = Some(key);
        page.text.push_str(text);
        page.words.push(OcrWord {
            text: text.to_string(),
            conf: c[10].trim().parse().unwrap_or(0.0),
            x: n(6),
            y: n(7),
            w: n(8),
            h: n(9),
        });
    }
    page
}

/// Polecenie podglądu: rozpoznanie jednego obrazu do TSV na standardowe wyjście.
pub fn tsv_command(tesseract: &Path, image: &Path, lang: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(tesseract);
    if let Some(d) = tessdata_dir(tesseract) {
        cmd.arg("--tessdata-dir").arg(d);
    }
    // względna nazwa pliku: Tesseract w Windows nie otwiera ścieżek z polskimi znakami
    if let (Some(dir), Some(name)) = (
        image.parent().filter(|d| !d.as_os_str().is_empty()),
        image.file_name(),
    ) {
        cmd.current_dir(dir).arg(name);
    } else {
        cmd.arg(image);
    }
    cmd.arg("stdout")
        .arg("-l")
        .arg(sanitize_lang(lang))
        .args(["--psm", "1", "tsv"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pg(path: &str, page: u32, rotate: i32) -> PdfPage {
        PdfPage {
            path: path.into(),
            page,
            rotate,
        }
    }

    #[test]
    fn compose_groups_pages_and_rotations() {
        let pages = [
            pg("/a.pdf", 1, 0),
            pg("/a.pdf", 2, 0),
            pg("/b.pdf", 1, 0),
            pg("/c.pdf", 1, 90),
            pg("/c.pdf", 3, -90),
        ];
        let a = compose(Path::new("qpdf"), &pages, Path::new("/o.pdf"))
            .args_lossy()
            .join(" ");
        assert_eq!(
            a,
            "--warning-exit-0 --empty --pages /a.pdf 1,2 /b.pdf 1 /c.pdf 1,3 -- --rotate=+90:4 --rotate=+270:5 /o.pdf"
        );
    }

    #[test]
    fn compose_with_compress_and_password_chains_three_steps() {
        let tool = Tool::PdfCompose {
            pages: vec![pg("/a.pdf", 1, 0)],
            compress: Some(Quality::Medium),
            password: Some("tajne".into()),
        };
        let progs = Programs {
            qpdf: Some("qpdf".into()),
            gs: Some("gs".into()),
            ..Default::default()
        };
        let Plan::Chain { steps, .. } =
            plan_tool(&tool, Path::new("/o.pdf"), "t1", &progs).unwrap()
        else {
            panic!()
        };
        assert_eq!(steps.len(), 3);
        let Step::Command(last) = &steps[2] else {
            panic!()
        };
        let a = last.args_lossy();
        assert!(a.contains(&"--encrypt".to_string()));
        assert_eq!(a.last().unwrap(), "/o.pdf");
    }

    #[test]
    fn missing_program_is_reported() {
        let tool = Tool::PdfCompress {
            input: "/a.pdf".into(),
            level: Quality::Low,
        };
        let err = plan_tool(&tool, Path::new("/o.pdf"), "t", &Programs::default())
            .err()
            .unwrap();
        assert!(err.to_string().contains("Ghostscript"));
    }

    #[test]
    fn tool_json_shape() {
        let t: Tool = serde_json::from_str(
            r#"{"kind":"pdfCompose","pages":[{"path":"/a.pdf","page":2,"rotate":90}],"compress":"low","password":null}"#,
        )
        .unwrap();
        assert_eq!(t.inputs(), vec![Path::new("/a.pdf")]);
        let t: Tool = serde_json::from_str(r#"{"kind":"ocr","input":"/s.jpg","lang":"pol+eng","format":"docx","deskew":true,"text":null}"#).unwrap();
        assert_eq!(t.output_name(), ("tekst", Some("docx")));
    }

    #[test]
    fn tsv_to_words_and_text() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
1\t1\t0\t0\t0\t0\t0\t0\t800\t600\t-1\t\n\
5\t1\t1\t1\t1\t1\t10\t10\t50\t20\t96.5\tUrząd\n\
5\t1\t1\t1\t1\t2\t70\t10\t60\t20\t91\tSkarbowy\n\
5\t1\t1\t1\t2\t1\t10\t40\t50\t20\t40\twezwanie\n\
5\t1\t2\t1\t1\t1\t10\t90\t50\t20\t88\tKoniec\n";
        let p = parse_tsv(tsv);
        assert_eq!((p.width, p.height), (800, 600));
        assert_eq!(p.text, "Urząd Skarbowy\nwezwanie\n\nKoniec");
        assert_eq!(p.words[2].conf, 40.0);
    }

    #[test]
    fn ocr_text_html_joins_lines_and_hyphens() {
        let h = text_to_html(
            "Na podstawie art. 274c wzywa się Pana do zło-\nżenia wyjaśnień\n\n<b>Koniec</b>",
        );
        assert!(
            h.contains("<p>Na podstawie art. 274c wzywa się Pana do złożenia wyjaśnień</p>"),
            "{h}"
        );
        assert!(h.contains("&lt;b&gt;Koniec"), "{h}");
    }

    #[test]
    fn langs_are_sanitized() {
        assert_eq!(sanitize_lang("pol+eng"), "pol+eng");
        assert_eq!(sanitize_lang("pol; rm -rf"), "polrmrf");
        assert_eq!(sanitize_lang(""), "pol+eng");
    }
}
