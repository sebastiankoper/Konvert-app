//! Testy prawdziwych konwersji. Każdy test jest pomijany, gdy w systemie brak
//! potrzebnego programu, więc zestaw przechodzi także na maszynach bez silników.

use konvert_lib::engines::{ConvertRequest, Quality};
use konvert_lib::registry::Registry;
use konvert_lib::runner::{self, Outcome};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

fn workdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("konvert-it-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Uruchamia konwersję przez rejestr. Zwraca `None`, gdy silnik niedostępny.
async fn convert(input: &Path, to: &str, output: &Path) -> Option<Vec<f32>> {
    let reg = registry();
    let from = konvert_lib::formats::ext_of(input);
    let (engine, program) = reg.resolve(&from, to).expect("brak silnika w rejestrze");
    let Some(program) = program else {
        eprintln!("POMINIĘTO {from}->{to}: brak {}", engine.name());
        return None;
    };
    let req = ConvertRequest {
        job_id: format!("t-{from}-{to}"),
        input: input.to_path_buf(),
        output: output.to_path_buf(),
        from,
        to: to.into(),
        quality: Quality::Low,
        options: Default::default(),
    };
    let plan = engine.plan(program, &req).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let outcome = runner::run(plan, Arc::new(move |p| s2.lock().unwrap().push(p)), rx)
        .await
        .unwrap_or_else(|e| panic!("konwersja nie powiodła się: {e:#}"));
    assert_eq!(outcome, Outcome::Done);
    Some(seen.lock().unwrap().clone())
}

/// Rejestr z silnikami dołączonymi (KONVERT_ENGINES_DIR) i systemowymi.
fn registry() -> Registry {
    if let Ok(dir) = std::env::var("KONVERT_ENGINES_DIR") {
        konvert_lib::engines::set_bundled_roots(vec![dir.into()]);
    }
    Registry::new()
}

/// Ścieżka programu silnika o danym id, jeśli jest dostępny.
fn engine(id: &str) -> Option<PathBuf> {
    registry()
        .engine_statuses()
        .into_iter()
        .find(|e| e.id == id)
        .and_then(|e| e.path)
        .map(PathBuf::from)
}

fn have(id: &str) -> bool {
    engine(id).is_some()
}

#[tokio::test]
async fn audio_wav_to_mp3_with_progress() {
    if !have("ffmpeg") {
        return;
    }
    let d = workdir("audio");
    let wav = d.join("ton.wav");
    let ok = Command::new(engine("ffmpeg").unwrap())
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3",
        ])
        .arg(&wav)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let mp3 = d.join("ton.mp3");
    let progress = convert(&wav, "mp3", &mp3).await.unwrap();
    assert!(mp3.metadata().unwrap().len() > 1000);
    assert_eq!(*progress.last().unwrap(), 1.0);
}

#[tokio::test]
async fn video_to_gif_and_audio_extract() {
    if !have("ffmpeg") {
        return;
    }
    let d = workdir("video");
    let mp4 = d.join("klip.mp4");
    let ok = Command::new(engine("ffmpeg").unwrap())
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x240:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=2",
            "-shortest",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&mp4)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let gif = d.join("klip.gif");
    convert(&mp4, "gif", &gif).await.unwrap();
    assert!(gif.metadata().unwrap().len() > 1000);
    let m4a = d.join("klip.m4a");
    convert(&mp4, "m4a", &m4a).await.unwrap();
    assert!(m4a.exists());
    let webm = d.join("klip.webm");
    convert(&mp4, "webm", &webm).await.unwrap();
    assert!(webm.exists());
}

#[tokio::test]
async fn image_png_to_jpg_webp_ico_pdf() {
    let reg = registry();
    if reg.resolve("png", "jpg").unwrap().1.is_none() {
        return;
    }
    let im = reg.resolve("png", "jpg").unwrap().1.unwrap().clone();
    let d = workdir("image");
    let png = d.join("obraz.png");
    assert!(
        Command::new(&im)
            .args(["-size", "64x48", "gradient:red-blue"])
            .arg(&png)
            .status()
            .unwrap()
            .success()
    );
    for to in ["jpg", "webp", "ico", "pdf", "bmp"] {
        let out = d.join(format!("obraz.{to}"));
        convert(&png, to, &out).await.unwrap();
        assert!(out.metadata().unwrap().len() > 0, "{to}");
    }
}

#[tokio::test]
async fn document_docx_to_pdf_via_libreoffice() {
    let reg = registry();
    if reg.resolve("txt", "docx").unwrap().1.is_none() {
        return;
    }
    let d = workdir("doc");
    let txt = d.join("notatka.txt");
    std::fs::write(&txt, "Zażółć gęślą jaźń\nDruga linia\n").unwrap();
    let docx = d.join("notatka.docx");
    convert(&txt, "docx", &docx).await.unwrap();
    assert!(docx.exists());
    let pdf = d.join("notatka.pdf");
    convert(&docx, "pdf", &pdf).await.unwrap();
    let head = std::fs::read(&pdf).unwrap();
    assert!(head.starts_with(b"%PDF"));

    // PDF -> DOCX (LibreOffice, filtr importu PDF)
    let from_pdf = d.join("z_pdf.docx");
    convert(&pdf, "docx", &from_pdf).await.unwrap();
    assert!(std::fs::read(&from_pdf).unwrap().starts_with(b"PK"));

    // PDF -> tekst i PDF -> obrazy (Poppler)
    if have("pdftotext") {
        let back = d.join("z_pdf.txt");
        convert(&pdf, "txt", &back).await.unwrap();
        assert!(
            std::fs::read_to_string(&back)
                .unwrap()
                .contains("Druga linia")
        );
    }
    if have("pdftoppm") {
        let pages = d.join("notatka_png");
        convert(&pdf, "png", &pages).await.unwrap();
        assert_eq!(std::fs::read_dir(&pages).unwrap().count(), 1);
    }
}

#[tokio::test]
async fn markdown_to_docx_and_html_via_pandoc() {
    if !have("pandoc") {
        return;
    }
    let d = workdir("md");
    let md = d.join("readme.md");
    std::fs::write(&md, "# Tytuł\n\nAkapit z **pogrubieniem**.\n").unwrap();
    let html = d.join("readme.html");
    convert(&md, "html", &html).await.unwrap();
    assert!(
        std::fs::read_to_string(&html)
            .unwrap()
            .contains("<strong>pogrubieniem</strong>")
    );
    let docx = d.join("readme.docx");
    convert(&md, "docx", &docx).await.unwrap();
    assert!(docx.exists());
}

#[tokio::test]
async fn data_json_to_yaml_builtin() {
    let d = workdir("data");
    let json = d.join("dane.json");
    std::fs::write(&json, r#"{"a": 1, "b": [true, null]}"#).unwrap();
    let yaml = d.join("dane.yaml");
    convert(&json, "yaml", &yaml).await.unwrap();
    assert!(std::fs::read_to_string(&yaml).unwrap().contains("a: 1"));
}

#[tokio::test]
async fn cancel_stops_long_ffmpeg_job() {
    if !have("ffmpeg") {
        return;
    }
    let d = workdir("cancel");
    assert!(
        Command::new(engine("ffmpeg").unwrap())
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=60:size=1280x720:rate=30"
            ])
            .arg(d.join("dlugi.mp4"))
            .status()
            .unwrap()
            .success()
    );
    let input = d.join("dlugi.mp4");
    let output = d.join("dlugi.webm");
    let reg = registry();
    let (engine, program) = reg.resolve("mp4", "webm").unwrap();
    let req = ConvertRequest {
        job_id: "cancel".into(),
        input,
        output: output.clone(),
        from: "mp4".into(),
        to: "webm".into(),
        quality: Quality::High,
        options: Default::default(),
    };
    let plan = engine.plan(program.unwrap(), &req).unwrap();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let start = std::time::Instant::now();
    let handle = tokio::spawn(runner::run(plan, Arc::new(|_| {}), rx));
    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
    tx.send(true).unwrap();
    let outcome = handle.await.unwrap().unwrap();
    assert_eq!(outcome, Outcome::Cancelled);
    assert!(start.elapsed().as_secs() < 10);
}
