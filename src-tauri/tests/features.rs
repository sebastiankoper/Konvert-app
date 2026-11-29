//! Testy nowych funkcji 0.3 na prawdziwych programach: narzędzia PDF, OCR,
//! ustawienia konwersji (zdjęcia, wideo, audio, PDF/A). Każdy test sprawdza
//! wynik (strony, wymiary, rozmiar, tekst, metadane), a nie tylko to, że plik powstał.
//!
//! `cargo test --test features -- --ignored --nocapture`
//! Test pomija się, gdy brakuje potrzebnego programu (lokalnie), ale
//! z KONVERT_REQUIRE_ALL=1 (CI) brak programu jest błędem.

use konvert_lib::engines::tools::{OcrFormat, PdfPage, Tool};
use konvert_lib::engines::{Options, Quality};
use konvert_lib::jobs::{Emit, JobManager, JobRequest, JobStatus, JobUpdate, ToolJob};
use konvert_lib::registry::Registry;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Duration;

type R<T> = Result<T, String>;

fn setup() -> &'static (Arc<JobManager>, PathBuf) {
    static S: OnceLock<(Arc<JobManager>, PathBuf)> = OnceLock::new();
    S.get_or_init(|| {
        if let Ok(dir) = std::env::var("KONVERT_ENGINES_DIR") {
            konvert_lib::engines::set_bundled_roots(vec![dir.into()]);
        }
        let work = std::env::temp_dir().join(format!("konvert-features-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).unwrap();
        (Arc::new(JobManager::new(Registry::new())), work)
    })
}

fn manager() -> Arc<JobManager> {
    setup().0.clone()
}

fn scratch(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = setup()
        .1
        .join(format!("{tag}-{}", N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn program(id: &str) -> Option<PathBuf> {
    manager().registry.read().unwrap().program_path(id)
}

/// Program potrzebny do testu; `None` = pomiń test (chyba że CI wymaga wszystkich).
fn need(id: &str) -> Option<PathBuf> {
    let p = program(id);
    if p.is_none() {
        if std::env::var("KONVERT_REQUIRE_ALL").is_ok() {
            panic!("brak programu {id}, a KONVERT_REQUIRE_ALL jest ustawione");
        }
        eprintln!("POMINIĘTO: brak {id}");
    }
    p
}

fn fixture(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

fn run(cmd: &mut Command) -> R<String> {
    let out = cmd.output().map_err(|e| format!("{cmd:?}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{:?} zakończył się błędem: {}",
            cmd.get_program(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn wait(submit: impl FnOnce(Emit)) -> JobUpdate {
    let (tx, rx) = mpsc::channel::<JobUpdate>();
    let tx = std::sync::Mutex::new(tx);
    let emit: Emit = Arc::new(move |u: JobUpdate| {
        let _ = tx.lock().unwrap().send(u);
    });
    submit(emit);
    loop {
        let u = rx
            .recv_timeout(Duration::from_secs(900))
            .expect("zadanie nie skończyło się w 15 min");
        if matches!(
            u.status,
            JobStatus::Done | JobStatus::Error | JobStatus::Cancelled
        ) {
            return u;
        }
    }
}

static IDS: AtomicUsize = AtomicUsize::new(0);
fn id(tag: &str) -> String {
    format!("{tag}-{}", IDS.fetch_add(1, Ordering::Relaxed))
}

/// Uruchamia konwersję i zwraca ścieżkę wyniku (panika z komunikatem przy błędzie).
fn convert(input: &Path, to: &str, options: Options, out_dir: &Path) -> PathBuf {
    let job = JobRequest {
        id: id("k"),
        input: input.to_path_buf(),
        to: to.into(),
        quality: Quality::Medium,
        output_dir: Some(out_dir.to_path_buf()),
        options,
    };
    let m = manager();
    let u = wait(|e| m.submit(job, e));
    assert_eq!(
        u.status,
        JobStatus::Done,
        "konwersja {input:?} → {to}: {:?}",
        u.error
    );
    PathBuf::from(u.output.unwrap())
}

fn tool(t: Tool, out_dir: &Path) -> R<PathBuf> {
    let job = ToolJob {
        id: id("n"),
        tool: t,
        output_dir: Some(out_dir.to_path_buf()),
    };
    let m = manager();
    let u = wait(|e| m.submit_tool(job, e));
    match u.status {
        JobStatus::Done => Ok(PathBuf::from(u.output.unwrap())),
        _ => Err(u.error.unwrap_or_default()),
    }
}

// --- pomocnicze sprawdzenia -------------------------------------------------

fn pdf_pages(pdf: &Path) -> usize {
    let qpdf = program("qpdf").expect("qpdf");
    run(Command::new(qpdf).arg("--show-npages").arg(pdf))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

fn pdf_text(pdf: &Path) -> String {
    let t = program("pdftotext").expect("pdftotext");
    run(Command::new(t).args(["-enc", "UTF-8"]).arg(pdf).arg("-")).unwrap()
}

/// Obrót strony (/Rotate) z `qpdf --json`.
fn page_rotation(pdf: &Path, page: usize) -> i64 {
    let qpdf = program("qpdf").expect("qpdf");
    let json = run(Command::new(qpdf)
        .args(["--json", "--json-key=pages", "--json-key=qpdf"])
        .arg(pdf))
    .unwrap();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let obj = v["pages"][page - 1]["object"].as_str().unwrap();
    v["qpdf"][1][format!("obj:{obj}")]["value"]["/Rotate"]
        .as_i64()
        .unwrap_or(0)
}

fn magick() -> PathBuf {
    program("imagemagick").expect("ImageMagick")
}

fn identify(file: &Path, fmt: &str) -> String {
    let im = magick();
    let mut c = Command::new(&im);
    let name = im.file_stem().unwrap().to_string_lossy().to_lowercase();
    if name == "magick" {
        c.arg("identify");
    } else {
        c = Command::new(im.with_file_name("identify"));
    }
    let mut f = file.as_os_str().to_os_string();
    f.push("[0]");
    run(c.arg("-format").arg(fmt).arg(f)).unwrap()
}

fn ffprobe_like(file: &Path) -> String {
    // ffmpeg -i bez wyjścia: opis strumieni na stderr
    let ff = program("ffmpeg").expect("ffmpeg");
    let out = Command::new(ff)
        .args(["-hide_banner", "-i"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn duration(file: &Path) -> f64 {
    konvert_lib::engines::ffmpeg::parse_probe(&ffprobe_like(file))
        .duration
        .unwrap_or(0.0)
}

fn size(p: &Path) -> u64 {
    std::fs::metadata(p).unwrap().len()
}

/// PDF z dwiema stronami tekstu i dużym zdjęciem (do kompresji).
fn heavy_pdf(dir: &Path) -> PathBuf {
    let pdf = dir.join("ciężki.pdf");
    let img = dir.join("szum.png");
    run(Command::new(magick())
        .args([
            "-size",
            "2000x2800",
            "plasma:",
            "-blur",
            "0x1",
            "+noise",
            "Gaussian",
        ])
        .arg(&img))
    .unwrap();
    run(Command::new(magick())
        .arg(&img)
        .args(["-quality", "100", "-density", "200"])
        .arg(&pdf))
    .unwrap();
    pdf
}

// ---------------------------------------------------------------------------
// PDF

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn pdf_merge_reorder_rotate_and_delete() {
    if need("qpdf").is_none() || need("pdftotext").is_none() {
        return;
    }
    let d = scratch("łącz");
    let umowa = fixture("pdf/umowa.pdf");
    let faktura = fixture("pdf/invoice.pdf");
    let n_umowa = pdf_pages(&umowa);
    assert!(n_umowa >= 2);
    // umowa: strona 2, potem faktura obrócona, potem umowa strona 1; reszta umowy usunięta
    let pages = vec![
        PdfPage {
            path: umowa.clone(),
            page: 2,
            rotate: 0,
        },
        PdfPage {
            path: faktura.clone(),
            page: 1,
            rotate: 90,
        },
        PdfPage {
            path: umowa.clone(),
            page: 1,
            rotate: 0,
        },
    ];
    let out = tool(
        Tool::PdfCompose {
            pages,
            compress: None,
            password: None,
        },
        &d,
    )
    .unwrap();
    assert!(
        out.file_name()
            .unwrap()
            .to_string_lossy()
            .contains("połączony"),
        "{out:?}"
    );
    assert_eq!(pdf_pages(&out), 3);
    assert_eq!(page_rotation(&out, 2), 90);
    assert_eq!(page_rotation(&out, 1), 0);
    let text = pdf_text(&out);
    let p1 = text.split('\u{c}').next().unwrap();
    let orig2 = pdf_text(&umowa).split('\u{c}').nth(1).unwrap().to_string();
    let first_line = orig2
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap()
        .trim()
        .to_string();
    assert!(
        p1.contains(&first_line),
        "pierwsza strona wyniku to nie strona 2 umowy"
    );
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn pdf_merge_compress_and_password() {
    if need("qpdf").is_none() || need("ghostscript").is_none() || need("imagemagick").is_none() {
        return;
    }
    let d = scratch("łącz-hasło");
    let heavy = heavy_pdf(&d);
    let umowa = fixture("pdf/umowa.pdf");
    let pages = vec![
        PdfPage {
            path: heavy.clone(),
            page: 1,
            rotate: 0,
        },
        PdfPage {
            path: umowa.clone(),
            page: 1,
            rotate: 0,
        },
    ];
    let out = tool(
        Tool::PdfCompose {
            pages,
            compress: Some(Quality::Medium),
            password: Some("Tajne123".into()),
        },
        &d,
    )
    .unwrap();
    let qpdf = program("qpdf").unwrap();
    // bez hasła nie da się otworzyć
    let st = Command::new(&qpdf)
        .arg("--requires-password")
        .arg(&out)
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(0), "plik nie wymaga hasła");
    // z hasłem: 2 strony, tekst umowy, mniejszy niż suma wejść
    let plain = d.join("odszyfrowany.pdf");
    run(Command::new(&qpdf)
        .arg("--password=Tajne123")
        .arg("--decrypt")
        .arg(&out)
        .arg(&plain))
    .unwrap();
    assert_eq!(pdf_pages(&plain), 2);
    assert!(pdf_text(&plain).contains("Wynajmujący"));
    assert!(
        size(&out) < size(&heavy) / 2,
        "kompresja nie zadziałała: {} → {}",
        size(&heavy),
        size(&out)
    );
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn pdf_split_each_page_and_ranges() {
    if need("qpdf").is_none() {
        return;
    }
    let d = scratch("podziel");
    let src = fixture("pdf/report.pdf");
    let n = pdf_pages(&src);
    assert!(n >= 2, "raport ma {n} stron");
    let dir = tool(
        Tool::PdfSplit {
            input: src.clone(),
            ranges: None,
        },
        &d,
    )
    .unwrap();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    assert_eq!(files.len(), n);
    assert!(files.iter().all(|f| pdf_pages(f) == 1));

    let dir = tool(
        Tool::PdfSplit {
            input: src.clone(),
            ranges: Some("1, 2-".into()),
        },
        &d,
    )
    .unwrap();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    assert_eq!(files.len(), 2, "{files:?}");
    let counts: Vec<usize> = files.iter().map(|f| pdf_pages(f)).collect();
    assert_eq!(counts.iter().sum::<usize>(), n);

    let bad = tool(
        Tool::PdfSplit {
            input: src,
            ranges: Some("5-2".into()),
        },
        &d,
    )
    .unwrap_err();
    assert!(bad.contains("zakres"), "{bad}");
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn pdf_compress_keeps_look() {
    if need("ghostscript").is_none() || need("imagemagick").is_none() || need("pdftoppm").is_none()
    {
        return;
    }
    let d = scratch("zmniejsz");
    let heavy = heavy_pdf(&d);
    let out = tool(
        Tool::PdfCompress {
            input: heavy.clone(),
            level: Quality::Medium,
        },
        &d,
    )
    .unwrap();
    let (a, b) = (size(&heavy), size(&out));
    assert!(b * 3 < a, "za słaba kompresja: {a} → {b}");
    // wygląd: obie strony wyrenderowane i porównane
    let ppm = program("pdftoppm").unwrap();
    for (p, name) in [(&heavy, "a"), (&out, "b")] {
        run(Command::new(&ppm)
            .args(["-r", "30", "-png", "-singlefile"])
            .arg(p)
            .arg(d.join(name)))
        .unwrap();
    }
    let diff = run(Command::new(magick())
        .arg(d.join("a.png"))
        .arg(d.join("b.png"))
        .args([
            "-blur",
            "0x2",
            "-compose",
            "difference",
            "-composite",
            "-colorspace",
            "gray",
            "-format",
            "%[fx:mean]",
            "info:",
        ]))
    .unwrap();
    let diff: f64 = diff.trim().parse().unwrap();
    assert!(diff < 0.06, "po kompresji strona wygląda inaczej ({diff})");
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn pdf_password_roundtrip() {
    if need("qpdf").is_none() || need("pdftotext").is_none() {
        return;
    }
    let d = scratch("hasło");
    let src = fixture("pdf/umowa.pdf");
    let locked = tool(
        Tool::PdfProtect {
            input: src.clone(),
            password: "zażółć".into(),
        },
        &d,
    )
    .unwrap();
    let qpdf = program("qpdf").unwrap();
    assert_eq!(
        Command::new(&qpdf)
            .arg("--requires-password")
            .arg(&locked)
            .status()
            .unwrap()
            .code(),
        Some(0)
    );
    let wrong = tool(
        Tool::PdfUnlock {
            input: locked.clone(),
            password: "zle".into(),
        },
        &d,
    )
    .unwrap_err();
    assert!(wrong.contains("hasło"), "{wrong}");
    let open = tool(
        Tool::PdfUnlock {
            input: locked,
            password: "zażółć".into(),
        },
        &d,
    )
    .unwrap();
    assert_eq!(
        Command::new(&qpdf)
            .arg("--requires-password")
            .arg(&open)
            .status()
            .unwrap()
            .code(),
        Some(2)
    );
    assert_eq!(pdf_text(&open), pdf_text(&src));
}

/// Struktura PDF/A: metadane pdfaid i „output intent”; z veraPDF w PATH pełna walidacja.
fn assert_pdfa(pdf: &Path) {
    let qpdf = program("qpdf").expect("qpdf");
    let qdf = run(Command::new(qpdf)
        .args(["--qdf", "--object-streams=disable"])
        .arg(pdf)
        .arg("-"))
    .unwrap_or_else(|_| String::from_utf8_lossy(&std::fs::read(pdf).unwrap()).into_owned());
    assert!(
        qdf.contains("pdfaid:part") && qdf.contains("/OutputIntents"),
        "brak znaczników PDF/A w {pdf:?}"
    );
    if let Ok(vera) = which("verapdf") {
        let out = Command::new(vera)
            .args(["--flavour", "2b", "--format", "text"])
            .arg(pdf)
            .output()
            .unwrap();
        let txt = String::from_utf8_lossy(&out.stdout);
        assert!(txt.contains("PASS"), "veraPDF odrzucił {pdf:?}:\n{txt}");
        eprintln!("veraPDF: {}", txt.trim());
    }
}

fn which(name: &str) -> Result<PathBuf, ()> {
    let path = std::env::var_os("PATH").ok_or(())?;
    for dir in std::env::split_paths(&path) {
        for cand in [
            dir.join(name),
            dir.join(format!("{name}.bat")),
            dir.join(format!("{name}.exe")),
        ] {
            if cand.is_file() {
                return Ok(cand);
            }
        }
    }
    Err(())
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn pdfa_from_pdf_tool_and_from_word_preset() {
    if need("ghostscript").is_none() || need("qpdf").is_none() {
        return;
    }
    let d = scratch("pdfa");
    let src = fixture("pdf/umowa.pdf");
    let out = tool(Tool::PdfA { input: src.clone() }, &d).unwrap();
    assert_pdfa(&out);
    assert!(pdf_text(&out).contains("Wynajmujący"));
    assert_eq!(pdf_pages(&out), pdf_pages(&src));

    // „Dokument do urzędu”: Word → PDF/A do 5 MB w odcieniach szarości
    if need("libreoffice").is_none() || need("pandoc").is_none() {
        return;
    }
    let md = d.join("pismo.md");
    std::fs::write(
        &md,
        "# Wniosek\n\nZażółć gęślą jaźń 4711. Proszę o wydanie zaświadczenia.\n",
    )
    .unwrap();
    let docx = convert(&md, "docx", Options::default(), &d);
    let opts = Options {
        pdfa: true,
        max_mb: Some(5.0),
        grayscale: true,
        ..Default::default()
    };
    let pdf = convert(&docx, "pdf", opts.clone(), &d);
    assert_pdfa(&pdf);
    assert!(pdf_text(&pdf).contains("Zażółć gęślą jaźń 4711"));
    // zdjęcie skanu → PDF/A
    let pdf = convert(&fixture("image/zdjecie-gps.jpg"), "pdf", opts, &d);
    assert_pdfa(&pdf);
    assert!(size(&pdf) <= 5 * 1024 * 1024);
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn pdf_to_pdf_shrinks_to_target_size() {
    if need("ghostscript").is_none() || need("imagemagick").is_none() {
        return;
    }
    let d = scratch("pdf-rozmiar");
    let heavy = heavy_pdf(&d);
    let limit = (size(&heavy) as f64 / 1024.0 / 1024.0 / 4.0).max(0.2);
    let out = convert(
        &heavy,
        "pdf",
        Options {
            max_mb: Some(limit),
            ..Default::default()
        },
        &d,
    );
    assert!(
        size(&out) as f64 <= limit * 1024.0 * 1024.0,
        "{} B > {limit} MB",
        size(&out)
    );
}

// ---------------------------------------------------------------------------
// OCR

fn text_image(dir: &Path, rotate: f64) -> PathBuf {
    let png = dir.join("skan.png");
    let font = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
        "C:\\Windows\\Fonts\\times.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
    ]
    .into_iter()
    .find(|f| Path::new(f).is_file());
    let mut c = Command::new(magick());
    c.args([
        "-size",
        "1700x700",
        "xc:white",
        "-fill",
        "black",
        "-pointsize",
        "46",
    ]);
    if let Some(f) = font {
        c.arg("-font").arg(f);
    }
    c.args(["-annotate", "+80+150", "Urząd Skarbowy w Łodzi"])
        .args(["-annotate", "+80+260", "Wezwanie do złożenia wyjaśnień"])
        .args(["-annotate", "+80+370", "Termin: 14 dni, sygnatura 4711"])
        .args(["-background", "white", "-rotate"])
        .arg(rotate.to_string())
        .args([
            "-attenuate",
            "0.15",
            "+noise",
            "Gaussian",
            "-colorspace",
            "gray",
        ])
        .arg(&png);
    run(&mut c).unwrap();
    png
}

fn ocr_words_ok(text: &str) {
    for w in [
        "Urząd",
        "Skarbowy",
        "Łodzi",
        "Wezwanie",
        "złożenia",
        "wyjaśnień",
        "4711",
    ] {
        assert!(text.contains(w), "OCR nie rozpoznał „{w}”:\n{text}");
    }
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn ocr_image_to_txt_docx_and_searchable_pdf() {
    if need("tesseract").is_none() || need("imagemagick").is_none() {
        return;
    }
    let d = scratch("ocr");
    let img = text_image(&d, 0.0);
    let ocr = |format, deskew, text: Option<String>| {
        tool(
            Tool::Ocr {
                input: img.clone(),
                lang: "pol+eng".into(),
                format,
                deskew,
                text,
            },
            &d,
        )
        .unwrap()
    };
    let txt = ocr(OcrFormat::Txt, false, None);
    ocr_words_ok(&std::fs::read_to_string(&txt).unwrap());

    if need("pandoc").is_some() {
        let docx = ocr(OcrFormat::Docx, false, None);
        let pandoc = program("pandoc").unwrap();
        let back = run(Command::new(pandoc).arg(&docx).args(["-t", "plain"])).unwrap();
        ocr_words_ok(&back);
        // tekst poprawiony przez użytkownika trafia do dokumentu
        let edited = ocr(
            OcrFormat::Docx,
            false,
            Some("Poprawiony tekst: zażółć 4711\n\nDrugi akapit".into()),
        );
        let back = run(Command::new(program("pandoc").unwrap())
            .arg(&edited)
            .args(["-t", "plain"]))
        .unwrap();
        assert!(
            back.contains("Poprawiony tekst: zażółć 4711") && back.contains("Drugi akapit"),
            "{back}"
        );
    }
    if need("pdftotext").is_some() {
        let pdf = ocr(OcrFormat::Pdf, false, None);
        ocr_words_ok(&pdf_text(&pdf));
    }
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn ocr_crooked_scan_and_scanned_pdf() {
    if need("tesseract").is_none() || need("imagemagick").is_none() || need("pdftoppm").is_none() {
        return;
    }
    let d = scratch("ocr-krzywy");
    let img = text_image(&d, 4.0);
    let txt = tool(
        Tool::Ocr {
            input: img.clone(),
            lang: "pol".into(),
            format: OcrFormat::Txt,
            deskew: true,
            text: None,
        },
        &d,
    )
    .unwrap();
    ocr_words_ok(&std::fs::read_to_string(&txt).unwrap());

    // PDF bez warstwy tekstu (sam obraz strony) → PDF z tekstem
    let scan_pdf = d.join("skan.pdf");
    run(Command::new(magick())
        .arg(&img)
        .args(["-density", "150"])
        .arg(&scan_pdf))
    .unwrap();
    assert!(
        pdf_text(&scan_pdf).trim().is_empty(),
        "próbka miała już tekst"
    );
    let pdf = tool(
        Tool::Ocr {
            input: scan_pdf,
            lang: "pol+eng".into(),
            format: OcrFormat::Pdf,
            deskew: true,
            text: None,
        },
        &d,
    )
    .unwrap();
    ocr_words_ok(&pdf_text(&pdf));
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn ocr_preview_gives_confidence_and_boxes() {
    let Some(tess) = need("tesseract") else {
        return;
    };
    if need("imagemagick").is_none() {
        return;
    }
    let d = scratch("ocr-podgląd");
    let img = text_image(&d, 0.0);
    let out = konvert_lib::engines::tools::tsv_command(&tess, &img, "pol")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let page = konvert_lib::engines::tools::parse_tsv(&String::from_utf8_lossy(&out.stdout));
    ocr_words_ok(&page.text);
    assert_eq!((page.width, page.height), (1700, 700));
    let w = page.words.iter().find(|w| w.text == "Skarbowy").unwrap();
    assert!(w.conf > 60.0 && w.x > 80 && w.y > 80 && w.y < 200, "{w:?}");
}

// ---------------------------------------------------------------------------
// Zdjęcia

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn photos_resize_weight_and_remove_gps() {
    if need("imagemagick").is_none() {
        return;
    }
    let d = scratch("zdjęcia");
    let src = fixture("image/zdjecie-gps.jpg");
    assert!(
        !identify(&src, "%[EXIF:GPSLatitude]").trim().is_empty(),
        "próbka bez GPS"
    );
    let opts = Options {
        max_side: Some(1200),
        max_kb: Some(120),
        strip_metadata: true,
        ..Default::default()
    };
    for to in ["jpg", "webp"] {
        let out = convert(&src, to, opts.clone(), &d);
        let wh = identify(&out, "%w %h");
        assert_eq!(wh.trim(), "1200 800", "{to}: {wh}");
        assert!(size(&out) <= 125 * 1024, "{to}: {} B", size(&out));
        let meta = identify(&out, "%[EXIF:*]");
        assert!(
            !meta.contains("GPS") && !meta.contains("Konvert Test Camera"),
            "{to}: zostały metadane: {meta}"
        );
    }
    // ten sam format bez usuwania metadanych: GPS zostaje, wymiar w procentach
    let out = convert(
        &src,
        "jpg",
        Options {
            scale_percent: Some(50),
            ..Default::default()
        },
        &d,
    );
    assert_eq!(identify(&out, "%w %h").trim(), "1200 800");
    assert!(!identify(&out, "%[EXIF:GPSLatitude]").trim().is_empty());
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn photo_watermark_is_in_corner() {
    if need("imagemagick").is_none() {
        return;
    }
    let d = scratch("znak");
    let src = fixture("image/zdjecie-gps.jpg");
    let plain = convert(
        &src,
        "png",
        Options {
            max_side: Some(1200),
            ..Default::default()
        },
        &d,
    );
    let marked = convert(
        &src,
        "png",
        Options {
            max_side: Some(1200),
            watermark: Some("© Konvert 4711".into()),
            ..Default::default()
        },
        &d,
    );
    let region = |geom: &str| -> f64 {
        let v = run(Command::new(magick()).arg(&plain).arg(&marked).args([
            "-crop",
            geom,
            "+repage",
            "-compose",
            "difference",
            "-composite",
            "-colorspace",
            "gray",
            "-format",
            "%[fx:mean]",
            "info:",
        ]))
        .unwrap();
        v.trim().parse().unwrap()
    };
    let corner = region("400x120+800+680");
    let elsewhere = region("400x300+0+0");
    assert!(corner > 0.02, "brak znaku wodnego w rogu ({corner})");
    assert!(elsewhere < 0.001, "znak wodny poza rogiem ({elsewhere})");
}

// ---------------------------------------------------------------------------
// Wideo i audio

fn sample_video(dir: &Path, seconds: u32) -> PathBuf {
    let ff = program("ffmpeg").unwrap();
    let mp4 = dir.join("film.mp4");
    run(Command::new(ff)
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size=1280x720:rate=30:duration={seconds}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=500:duration={seconds}"))
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "12",
            "-c:a",
            "aac",
            "-shortest",
            "-y",
        ])
        .arg(&mp4))
    .unwrap();
    mp4
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn video_trim_resolution_and_target_size() {
    if need("ffmpeg").is_none() {
        return;
    }
    let d = scratch("wideo");
    let src = sample_video(&d, 12);
    let opts = Options {
        trim_start: Some(2.0),
        trim_end: Some(9.0),
        height: Some(360),
        max_mb: Some(1.0),
        ..Default::default()
    };
    let out = convert(&src, "mp4", opts, &d);
    let info = ffprobe_like(&out);
    assert!(info.contains("640x360"), "{info}");
    let dur = duration(&out);
    assert!((dur - 7.0).abs() < 0.3, "czas {dur}");
    assert!(size(&out) <= 1024 * 1024, "{} B > 1 MB", size(&out));
    assert!(info.contains("Audio:"), "zgubiony dźwięk");

    // WebM bez powiększania (wysokość większa niż oryginał)
    let out = convert(
        &src,
        "webm",
        Options {
            height: Some(1080),
            trim_end: Some(2.0),
            ..Default::default()
        },
        &d,
    );
    assert!(ffprobe_like(&out).contains("1280x720"));
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn video_frames_every_half_second() {
    if need("ffmpeg").is_none() || need("imagemagick").is_none() {
        return;
    }
    let d = scratch("klatki");
    let src = sample_video(&d, 3);
    let dir = convert(
        &src,
        "jpg",
        Options {
            frame_every: Some(0.5),
            height: Some(240),
            ..Default::default()
        },
        &d,
    );
    let files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert!((5..=7).contains(&files.len()), "{} klatek", files.len());
    assert_eq!(identify(&files[0], "%h").trim(), "240");
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn music_320_keeps_cover() {
    let Some(ff) = need("ffmpeg") else { return };
    if need("imagemagick").is_none() {
        return;
    }
    let d = scratch("muzyka");
    let cover = d.join("okładka.png");
    run(Command::new(magick())
        .args(["-size", "300x300", "gradient:red-blue"])
        .arg(&cover))
    .unwrap();
    let flac = d.join("utwór.flac");
    run(Command::new(&ff)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=5",
            "-i",
        ])
        .arg(&cover)
        .args([
            "-map",
            "0",
            "-map",
            "1",
            "-c:a",
            "flac",
            "-c:v",
            "png",
            "-disposition:v",
            "attached_pic",
            "-metadata",
            "title=Zażółć",
            "-y",
        ])
        .arg(&flac))
    .unwrap();
    let mp3 = convert(
        &flac,
        "mp3",
        Options {
            audio_kbps: Some(320),
            ..Default::default()
        },
        &d,
    );
    let info = ffprobe_like(&mp3);
    assert!(info.contains("320 kb/s"), "{info}");
    assert!(info.contains("attached pic"), "zgubiona okładka: {info}");
    assert!(info.contains("Zażółć"), "zgubiony tytuł: {info}");
}

#[test]
#[ignore = "prawdziwe programy; uruchamiaj z --ignored"]
fn pdf_to_images_selected_pages() {
    if need("pdftoppm").is_none() || need("imagemagick").is_none() {
        return;
    }
    let d = scratch("pdf-strony");
    let src = fixture("pdf/report.pdf");
    let dir = convert(
        &src,
        "png",
        Options {
            pages: Some("2".into()),
            dpi: Some(72),
            ..Default::default()
        },
        &d,
    );
    let files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].to_string_lossy().contains("-2.png"), "{files:?}");
    let w: u32 = identify(&files[0], "%w").trim().parse().unwrap();
    assert!((590..=615).contains(&w), "szerokość {w} przy 72 dpi");
}
