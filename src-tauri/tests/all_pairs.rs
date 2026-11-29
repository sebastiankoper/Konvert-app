//! Test WSZYSTKICH par konwersji z kontrolą jakości wyniku.
//!
//! Dla każdego formatu wejściowego tworzona jest próbka (obraz, dźwięk, wideo,
//! dokument z polskimi znakami, arkusz, prezentacja, dane), a potem każda para
//! obsługiwana przez dostępny silnik jest konwertowana i sprawdzana:
//! * obrazy: poprawne wymiary, nie są puste i przypominają oryginał,
//! * audio/wideo: właściwe strumienie, czas trwania, dźwięk nie jest ciszą,
//!   klatka nie jest jednolita,
//! * dokumenty, arkusze, prezentacje, e-booki, PDF: tekst z polskimi znakami
//!   jest zachowany, a strona po wyrenderowaniu nie jest pusta; PDF → Word
//!   musi wyglądać jak oryginał,
//! * dane: zawartość się zgadza.
//!
//! Uruchomienie (kilkanaście minut):
//!   cargo test --test all_pairs -- --ignored --nocapture
//! Raport trafia do `target/konvert-matrix.txt`. Zmienna `KONVERT_PAIRS=pdf>docx,png>*`
//! zawęża test do wybranych par.

use konvert_lib::engines::{ConvertRequest, Quality, poppler};
use konvert_lib::formats::{self, Category};
use konvert_lib::registry::Registry;
use konvert_lib::runner::{self, Outcome};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WORD_A: &str = "Zażółć";
const WORD_B: &str = "jaźń";
const NUMBER: &str = "4711";
const AUDIO_SECONDS: f64 = 2.0;

type R<T> = Result<T, String>;

// ---------------------------------------------------------------------------
// Narzędzia

struct Tools {
    ffmpeg: Option<PathBuf>,
    magick: Option<PathBuf>,
    soffice: Option<PathBuf>,
    pandoc: Option<PathBuf>,
    pdftotext: Option<PathBuf>,
    pdftoppm: Option<PathBuf>,
    ebook_convert: Option<PathBuf>,
    sevenzip: Option<PathBuf>,
    fonts: Option<PathBuf>,
    work: PathBuf,
    counter: AtomicUsize,
}

impl Tools {
    fn new(reg: &Registry, work: PathBuf) -> Self {
        let path = |id: &str| {
            reg.engine_statuses()
                .into_iter()
                .find(|e| e.id == id)
                .and_then(|e| e.path)
                .map(PathBuf::from)
        };
        Tools {
            ffmpeg: path("ffmpeg"),
            magick: path("imagemagick"),
            soffice: path("libreoffice"),
            pandoc: path("pandoc"),
            pdftotext: path("pdftotext"),
            pdftoppm: path("pdftoppm"),
            ebook_convert: path("calibre"),
            sevenzip: path("7zip"),
            fonts: path("fonttools"),
            work,
            counter: AtomicUsize::new(0),
        }
    }

    fn scratch(&self, tag: &str) -> PathBuf {
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let d = self.work.join("spr").join(format!("{tag}-{n}"));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn need<'a>(&self, p: &'a Option<PathBuf>, what: &str) -> R<&'a PathBuf> {
        p.as_ref()
            .ok_or_else(|| format!("brak narzędzia do sprawdzenia: {what}"))
    }

    /// Rozpakowuje archiwum i zwraca listę (ścieżka względna, zawartość) posortowaną.
    fn archive_tree(&self, archive: &Path) -> R<Vec<(String, Vec<u8>)>> {
        let z = self.need(&self.sevenzip, "7-Zip")?;
        let d = self.scratch("rozpakuj");
        let mut o = std::ffi::OsString::from("-o");
        o.push(&d);
        run(
            Command::new(z).args(["x", "-y", "-p"]).arg(o).arg(archive),
            120,
        )?;
        let mut out = Vec::new();
        let mut stack = vec![d.clone()];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir)
                .map_err(|e| e.to_string())?
                .flatten()
            {
                let p = e.path();
                let rel = p
                    .strip_prefix(&d)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if p.is_dir() {
                    out.push((format!("{rel}/"), Vec::new()));
                    stack.push(p);
                } else {
                    out.push((rel, std::fs::read(&p).map_err(|e| e.to_string())?));
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// Obraz napisu złożonego czcionką (TTF/OTF; WOFF najpierw zamieniany na TTF).
    fn render_font(&self, font: &Path) -> R<PathBuf> {
        let im = self.need(&self.magick, "ImageMagick")?;
        let ext = formats::ext_of(font);
        let d = self.scratch("czcionka");
        let usable = if ext == "woff" || ext == "woff2" {
            let f = self.need(&self.fonts, "fontTools")?;
            let ttf = d.join("z-woff.ttf");
            run(Command::new(f).arg("convert").arg(font).arg(&ttf), 60)?;
            ttf
        } else {
            font.to_path_buf()
        };
        let png = d.join("napis.png");
        run(
            Command::new(im)
                .args(["-background", "white", "-fill", "black", "-font"])
                .arg(&usable)
                .args(["-pointsize", "40"])
                .arg(format!("label:{SAMPLE_TEXT_SHORT}"))
                .arg(&png),
            60,
        )?;
        Ok(png)
    }

    /// Statystyki obrazu: szerokość, wysokość, odchylenie standardowe jasności.
    fn image_stats(&self, file: &Path) -> R<(u32, u32, f64)> {
        let im = self.need(&self.magick, "ImageMagick")?;
        let out = run(
            Command::new(im)
                .arg(frame0(file))
                .args(["-background", "white", "-alpha", "remove", "-alpha", "off"])
                .args([
                    "-colorspace",
                    "gray",
                    "-format",
                    "%w %h %[fx:standard_deviation]\n",
                    "info:",
                ]),
            60,
        )?;
        let line = out.lines().next().unwrap_or_default();
        let v: Vec<&str> = line.split_whitespace().collect();
        if v.len() < 3 {
            return Err(format!("ImageMagick nie odczytał obrazu: {line}"));
        }
        Ok((
            v[0].parse().unwrap_or(0),
            v[1].parse().unwrap_or(0),
            v[2].parse().unwrap_or(0.0),
        ))
    }

    /// Średnia różnica dwóch obrazów (0 = identyczne, 1 = przeciwne), po
    /// przeskalowaniu do tej samej wielkości i skali szarości.
    fn image_diff(&self, a: &Path, b: &Path) -> R<f64> {
        let im = self.need(&self.magick, "ImageMagick")?;
        let prep = |p: &Path| -> Vec<String> {
            vec![
                "(".into(),
                frame0(p),
                "-background".into(),
                "white".into(),
                "-alpha".into(),
                "remove".into(),
                "-alpha".into(),
                "off".into(),
                "-colorspace".into(),
                "gray".into(),
                "-resize".into(),
                "96x96!".into(),
                ")".into(),
            ]
        };
        let out = run(
            Command::new(im).args(prep(a)).args(prep(b)).args([
                "-compose",
                "difference",
                "-composite",
                "-format",
                "%[fx:mean]",
                "info:",
            ]),
            60,
        )?;
        out.trim()
            .parse()
            .map_err(|_| format!("nie porównano obrazów: {out}"))
    }

    /// Porównanie stron dokumentu: (różnica po lekkim rozmyciu, ilość „tuszu”
    /// na oryginale). Rozmycie wybacza drobne przesunięcia tekstu, ale puste
    /// strony lub rozjechany układ dają różnicę bliską ilości tuszu.
    fn page_diff(&self, orig: &Path, conv: &Path) -> R<(f64, f64)> {
        let im = self.need(&self.magick, "ImageMagick")?;
        let prep = |p: &Path| -> Vec<String> {
            [
                "(",
                &frame0(p),
                "-background",
                "white",
                "-alpha",
                "remove",
                "-alpha",
                "off",
                "-colorspace",
                "gray",
                "-resize",
                "200x283!",
                "-blur",
                "0x2",
                ")",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect()
        };
        let out = run(
            Command::new(im).args(prep(orig)).args(prep(conv)).args([
                "-compose",
                "difference",
                "-composite",
                "-format",
                "%[fx:mean]",
                "info:",
            ]),
            60,
        )?;
        let diff: f64 = out
            .trim()
            .parse()
            .map_err(|_| format!("nie porównano stron: {out}"))?;
        let ink = run(
            Command::new(im).arg(frame0(orig)).args([
                "-colorspace",
                "gray",
                "-negate",
                "-format",
                "%[fx:mean]",
                "info:",
            ]),
            60,
        )?;
        Ok((diff, ink.trim().parse().unwrap_or(0.0)))
    }

    /// `ffmpeg -i` → (czas trwania, ma wideo, ma audio)
    fn probe(&self, file: &Path) -> R<(f64, bool, bool)> {
        let ff = self.need(&self.ffmpeg, "FFmpeg")?;
        let out = Command::new(ff)
            .args(["-hide_banner", "-i"])
            .arg(file)
            .output()
            .map_err(|e| e.to_string())?;
        let err = String::from_utf8_lossy(&out.stderr);
        let dur = konvert_lib::engines::ffmpeg::parse_duration_line(
            err.lines().find(|l| l.contains("Duration:")).unwrap_or(""),
        )
        .unwrap_or(0.0);
        let has_video = err
            .lines()
            .any(|l| l.contains("Stream #") && l.contains("Video:") && !l.contains("attached pic"));
        let has_audio = err
            .lines()
            .any(|l| l.contains("Stream #") && l.contains("Audio:"));
        Ok((dur, has_video, has_audio))
    }

    /// Rzeczywisty czas trwania po zdekodowaniu (odporne na brak nagłówków).
    fn decoded_duration(&self, file: &Path, stream: &str) -> R<f64> {
        let ff = self.need(&self.ffmpeg, "FFmpeg")?;
        let out = Command::new(ff)
            .args(["-hide_banner", "-nostats", "-i"])
            .arg(file)
            .args(["-map", stream, "-f", "null", "-"])
            .output()
            .map_err(|e| e.to_string())?;
        let err = String::from_utf8_lossy(&out.stderr);
        // ostatnie "time=00:00:02.00"
        let t = err
            .rsplit("time=")
            .next()
            .and_then(|s| s.split_whitespace().next())
            .and_then(parse_hms);
        t.ok_or_else(|| "nie zdekodowano strumienia".into())
    }

    fn mean_volume(&self, file: &Path) -> R<f64> {
        let ff = self.need(&self.ffmpeg, "FFmpeg")?;
        let out = Command::new(ff)
            .args(["-hide_banner", "-nostats", "-i"])
            .arg(file)
            .args(["-vn", "-af", "volumedetect", "-f", "null", "-"])
            .output()
            .map_err(|e| e.to_string())?;
        let err = String::from_utf8_lossy(&out.stderr);
        err.lines()
            .find_map(|l| l.split("mean_volume:").nth(1))
            .and_then(|s| s.trim().trim_end_matches("dB").trim().parse().ok())
            .ok_or_else(|| "brak pomiaru głośności".into())
    }

    fn video_frame(&self, file: &Path) -> R<PathBuf> {
        let ff = self.need(&self.ffmpeg, "FFmpeg")?;
        let png = self.scratch("klatka").join("k.png");
        run(
            Command::new(ff)
                .args(["-hide_banner", "-loglevel", "error", "-i"])
                .arg(file)
                // szukanie po wejściu (-ss przed -i) myli się, gdy plik nie zaczyna się od 0 s (TS)
                .args(["-ss", "0.8", "-frames:v", "1", "-y"])
                .arg(&png),
            60,
        )?;
        if !png.is_file() {
            return Err("nie wyciągnięto klatki".into());
        }
        Ok(png)
    }

    /// Konwersja LibreOffice poza testowaną aplikacją (do sprawdzania wyników).
    fn soffice_to(&self, file: &Path, to: &str) -> R<PathBuf> {
        let so = self.need(&self.soffice, "LibreOffice")?;
        let d = self.scratch("lo");
        let profile = d.join("profil");
        let url = format!(
            "file:///{}",
            profile
                .to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches('/')
        );
        run(
            Command::new(so)
                .arg(format!("-env:UserInstallation={url}"))
                .args(["--headless", "--norestore", "--convert-to", to, "--outdir"])
                .arg(&d)
                .arg(file),
            240,
        )?;
        let ext = to.split(':').next().unwrap();
        std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == ext))
            .ok_or_else(|| format!("LibreOffice nie otworzył pliku do sprawdzenia ({to})"))
    }

    fn pdf_text(&self, pdf: &Path) -> R<String> {
        let t = self.need(&self.pdftotext, "pdftotext")?;
        run(
            Command::new(t).args(["-enc", "UTF-8"]).arg(pdf).arg("-"),
            60,
        )
    }

    fn pdf_pages(&self, pdf: &Path, dpi: u32, first_only: bool) -> R<Vec<PathBuf>> {
        let t = self.need(&self.pdftoppm, "pdftoppm")?;
        let d = self.scratch("strony");
        let mut c = Command::new(t);
        c.args(["-png", "-r", &dpi.to_string()]);
        if first_only {
            c.args(["-f", "1", "-l", "1"]);
        }
        run(c.arg(pdf).arg(d.join("s")), 120)?;
        let mut v: Vec<PathBuf> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        v.sort();
        Ok(v)
    }

    fn pdf_page_count(&self, pdf: &Path) -> usize {
        self.pdf_pages(pdf, 10, false).map(|v| v.len()).unwrap_or(0)
    }

    fn pandoc_plain(&self, file: &Path, from: &str) -> R<String> {
        let p = self.need(&self.pandoc, "Pandoc")?;
        run(
            Command::new(p).args(["-f", from, "-t", "plain"]).arg(file),
            60,
        )
    }
}

fn frame0(p: &Path) -> String {
    format!("{}[0]", p.display())
}

fn parse_hms(s: &str) -> Option<f64> {
    let mut parts = s.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let sec: f64 = parts.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec)
}

/// Uruchamia program z limitem czasu; zwraca stdout.
fn run(cmd: &mut Command, timeout_s: u64) -> R<String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("nie uruchomiono {:?}: {e}", cmd.get_program()))?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let ho = std::thread::spawn(move || std::io::read_to_string(out).unwrap_or_default());
    let he = std::thread::spawn(move || std::io::read_to_string(err).unwrap_or_default());
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed() > Duration::from_secs(timeout_s) {
            let _ = child.kill();
            return Err(format!(
                "przekroczono {timeout_s} s: {:?}",
                cmd.get_program()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let stdout = ho.join().unwrap();
    let stderr = he.join().unwrap();
    if !status.success() {
        return Err(format!(
            "{:?} zakończył się błędem: {}",
            cmd.get_program(),
            stderr.lines().rev().take(3).collect::<Vec<_>>().join(" | ")
        ));
    }
    Ok(stdout)
}

fn has_markers(text: &str) -> R<()> {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for m in [WORD_A, WORD_B, NUMBER] {
        if !flat.contains(m) {
            let sample: String = flat.chars().take(160).collect();
            return Err(format!("brak tekstu „{m}” w wyniku (początek: „{sample}”)"));
        }
    }
    Ok(())
}

fn read_text(p: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).into_owned()
}

fn starts(p: &Path, at: usize, magic: &[u8]) -> bool {
    std::fs::read(p)
        .map(|b| b.len() >= at + magic.len() && &b[at..at + magic.len()] == magic)
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Próbki wejściowe

const SAMPLE_TEXT_SHORT: &str = "Zażółć gęślą jaźń 4711";

const SAMPLE_SRT: &str = "1\n00:00:00,200 --> 00:00:00,900\nZażółć gęślą jaźń\n\n2\n00:00:01,000 --> 00:00:01,800\nNumer 4711\n";

fn fixture(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

const SAMPLE_TEXT: &str = "Zażółć gęślą jaźń 4711. Konwersja powinna zachować polskie znaki, \
akapity i formatowanie dokumentu.";

fn sample_html() -> String {
    format!(
        r#"<!DOCTYPE html><html lang="pl"><head><meta charset="utf-8"><title>Raport 4711</title></head>
<body><h1>Raport Zażółć 4711</h1>
<p>{SAMPLE_TEXT}</p><p>Drugi akapit: <b>pogrubienie</b>, <i>kursywa</i>, jaźń.</p>
<ul><li>Pierwszy punkt</li><li>Drugi punkt – Łódź</li></ul>
<table border="1"><tr><th>Miasto</th><th>Liczba</th></tr><tr><td>Gdańsk</td><td>4711</td></tr><tr><td>Kraków</td><td>12</td></tr></table>
</body></html>"#
    )
}

fn sample_md() -> String {
    format!(
        "# Raport Zażółć 4711\n\n{SAMPLE_TEXT}\n\nDrugi akapit: **pogrubienie**, *kursywa*, jaźń.\n\n\
- Pierwszy punkt\n- Drugi punkt – Łódź\n\n| Miasto | Liczba |\n|---|---|\n| Gdańsk | 4711 |\n| Kraków | 12 |\n"
    )
}

const SAMPLE_CSV: &str =
    "Miasto,Liczba,Opis\nGdańsk,4711,Zażółć\nKraków,12,gęślą jaźń\nŁódź,3.5,koniec\n";

const SAMPLE_JSON: &str = r#"{"tytul":"Zażółć gęślą jaźń","numer":4711,"lista":[1,2,3],"zagniezdzone":{"aktywny":true,"miasto":"Łódź"}}"#;

const SAMPLE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="240" viewBox="0 0 320 240">
<rect width="320" height="240" fill="#f4efe6"/><rect x="20" y="20" width="140" height="90" fill="#0d7a62"/>
<circle cx="230" cy="150" r="60" fill="#d9822b"/><path d="M20 220 L160 130 L300 220 Z" fill="#2b4c8c"/></svg>"##;

/// Prezentacja w formacie Flat ODP (XML), z której LibreOffice robi ODP.
fn sample_fodp() -> String {
    let slide = |name: &str, title: &str, body: &str| {
        format!(
            r#"<draw:page draw:name="{name}" draw:master-page-name="Default">
<draw:frame svg:x="2cm" svg:y="1.5cm" svg:width="24cm" svg:height="3cm"><draw:text-box><text:p text:style-name="T">{title}</text:p></draw:text-box></draw:frame>
<draw:frame svg:x="2cm" svg:y="6cm" svg:width="24cm" svg:height="9cm"><draw:text-box><text:p>{body}</text:p></draw:text-box></draw:frame>
<draw:custom-shape svg:x="20cm" svg:y="12cm" svg:width="6cm" svg:height="4cm" draw:style-name="G"><draw:enhanced-geometry draw:type="rectangle"/></draw:custom-shape>
</draw:page>"#
        )
    };
    format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" office:version="1.2" office:mimetype="application/vnd.oasis.opendocument.presentation">
<office:styles><style:style style:name="T" style:family="paragraph"><style:text-properties fo:font-size="32pt" fo:font-weight="bold"/></style:style></office:styles>
<office:automatic-styles><style:page-layout style:name="PM"><style:page-layout-properties fo:page-width="28cm" fo:page-height="21cm"/></style:page-layout>
<style:style style:name="G" style:family="graphic"><style:graphic-properties draw:fill="solid" draw:fill-color="#0d7a62"/></style:style></office:automatic-styles>
<office:master-styles><style:master-page style:name="Default" style:page-layout-name="PM"/></office:master-styles>
<office:body><office:presentation>{}{}</office:presentation></office:body></office:document>"##,
        slide("s1", "Prezentacja Zażółć 4711", SAMPLE_TEXT),
        slide("s2", "Drugi slajd", "gęślą jaźń – Łódź, Gdańsk")
    )
}

struct Samples {
    dir: PathBuf,
    by_format: HashMap<&'static str, PathBuf>,
    missing: HashMap<&'static str, String>,
}

/// Formaty tworzone bezpośrednio; reszta powstaje konwersją z nich.
fn base_samples(t: &Tools, dir: &Path) -> HashMap<&'static str, PathBuf> {
    let mut m = HashMap::new();
    let w = |name: &str, body: &str| {
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        p
    };
    m.insert(
        "txt",
        w(
            "próbka.txt",
            &format!("{SAMPLE_TEXT}\n\nDrugi akapit, gęślą jaźń.\n"),
        ),
    );
    m.insert("html", w("próbka.html", &sample_html()));
    m.insert("md", w("próbka.md", &sample_md()));
    m.insert("csv", w("próbka.csv", SAMPLE_CSV));
    m.insert("json", w("próbka.json", SAMPLE_JSON));
    m.insert("svg", w("próbka.svg", SAMPLE_SVG));
    m.insert("srt", w("próbka.srt", SAMPLE_SRT));
    let ttf = dir.join("próbka.ttf");
    std::fs::copy(fixture("font/probka.ttf"), &ttf).unwrap();
    m.insert("ttf", ttf);
    let rar = dir.join("próbka.rar");
    std::fs::copy(fixture("archive/rar3-katalogi.rar"), &rar).unwrap();
    m.insert("rar", rar);
    if let Some(z) = &t.sevenzip {
        // ZIP z katalogiem i polskimi nazwami
        let src = dir.join("do-archiwum");
        std::fs::create_dir_all(src.join("zdjęcia")).unwrap();
        std::fs::write(src.join("dokument.txt"), SAMPLE_TEXT).unwrap();
        std::fs::write(src.join("zdjęcia").join("łódź.svg"), SAMPLE_SVG).unwrap();
        let zip = dir.join("próbka.zip");
        let mut c = Command::new(z);
        c.args(["a", "-tzip", "-mcu=on", "-y"])
            .arg(&zip)
            .arg(".")
            .current_dir(&src);
        if run(&mut c, 60).is_ok() && zip.is_file() {
            m.insert("zip", zip);
        }
    }

    if let Some(im) = &t.magick {
        let png = dir.join("próbka.png");
        let ok = run(
            Command::new(im)
                .args(["-size", "320x240", "gradient:#0d7a62-#f0c040"])
                .args(["-fill", "#2b4c8c", "-draw", "circle 160,120 160,60"])
                .args(["-fill", "#d9822b", "-draw", "rectangle 20,20 90,80"])
                .arg(&png),
            60,
        );
        if ok.is_ok() && png.is_file() {
            // PSD nie jest formatem wyjściowym aplikacji, więc próbka powstaje tu
            let psd = dir.join("próbka.psd");
            if run(Command::new(im).arg(&png).arg(&psd), 60).is_ok() && psd.is_file() {
                m.insert("psd", psd);
            }
            m.insert("png", png);
        }
    }
    if let Some(ff) = &t.ffmpeg {
        let wav = dir.join("próbka.wav");
        if run(
            Command::new(ff)
                .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg(format!(
                    "sine=frequency=440:duration={AUDIO_SECONDS}:sample_rate=44100"
                ))
                .args(["-ac", "2", "-y"])
                .arg(&wav),
            60,
        )
        .is_ok()
        {
            m.insert("wav", wav);
        }
        let raw = dir.join("surowy.mp4");
        let mp4 = dir.join("próbka.mp4");
        if run(
            Command::new(ff)
                .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg(format!(
                    "testsrc2=size=320x240:rate=25:duration={AUDIO_SECONDS}"
                ))
                .args(["-f", "lavfi", "-i"])
                .arg(format!("sine=frequency=660:duration={AUDIO_SECONDS}"))
                .args([
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-shortest",
                    "-y",
                ])
                .arg(&raw),
            120,
        )
        .is_ok()
            && run(
                Command::new(ff)
                    .args(["-hide_banner", "-loglevel", "error", "-i"])
                    .arg(&raw)
                    .arg("-i")
                    .arg(dir.join("próbka.srt"))
                    .args([
                        "-map", "0", "-map", "1", "-c", "copy", "-c:s", "mov_text", "-y",
                    ])
                    .arg(&mp4),
                60,
            )
            .is_ok()
        {
            // MKV z napisami (do wyciągania napisów i zachowania ich przy konwersji)
            let mkv = dir.join("próbka.mkv");
            if run(
                Command::new(ff)
                    .args(["-hide_banner", "-loglevel", "error", "-i"])
                    .arg(&raw)
                    .arg("-i")
                    .arg(dir.join("próbka.srt"))
                    .args(["-map", "0", "-map", "1", "-c", "copy", "-c:s", "srt", "-y"])
                    .arg(&mkv),
                60,
            )
            .is_ok()
            {
                m.insert("mkv", mkv);
            }
            m.insert("mp4", mp4);
        }
    }
    if t.soffice.is_some() {
        let fodp = w("próbka.fodp", &sample_fodp());
        if let Ok(odp) = t.soffice_to(&fodp, "odp") {
            let target = dir.join("próbka.odp");
            std::fs::copy(odp, &target).unwrap();
            m.insert("odp", target);
        }
    }
    m
}

/// Kolejność źródeł, z których próbujemy zrobić próbkę danego formatu.
fn seed_order(cat: Category) -> &'static [&'static str] {
    match cat {
        Category::Image => &["png", "svg", "pdf"],
        Category::Audio => &["wav", "mp4"],
        Category::Video => &["mp4"],
        Category::Document => &["html", "md", "txt"],
        Category::Spreadsheet => &["csv"],
        Category::Presentation => &["odp"],
        Category::Pdf => &["docx", "html", "odt"],
        Category::Ebook => &["md", "html", "docx", "epub"],
        Category::Markup => &["md", "html"],
        Category::Data => &["json"],
        Category::Archive => &["zip", "rar"],
        Category::Font => &["ttf", "otf"],
        Category::Subtitle => &["srt"],
    }
}

fn build_samples(reg: &Registry, t: &Tools, rt: &tokio::runtime::Runtime) -> Samples {
    let dir = t.work.join("próbki");
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Samples {
        by_format: base_samples(t, &dir),
        missing: HashMap::new(),
        dir,
    };
    // Kilka przebiegów: np. DOCX z HTML, potem PDF z DOCX, potem EPUB...
    for _ in 0..3 {
        for info in formats::FORMATS {
            if s.by_format.contains_key(info.ext) {
                continue;
            }
            let mut last_err = String::from("żaden dostępny silnik nie tworzy tego formatu");
            for seed in seed_order(info.category) {
                let Some(src) = s.by_format.get(seed).cloned() else {
                    continue;
                };
                let Some((engine, Some(_))) = reg.resolve(seed, info.ext) else {
                    continue;
                };
                if poppler::produces_directory(engine.id(), seed, info.ext) {
                    continue;
                }
                let out = s.dir.join(format!("próbka.{}", info.ext));
                match rt.block_on(convert(reg, &src, seed, info.ext, &out)) {
                    Ok(()) if out.exists() => {
                        s.by_format.insert(info.ext, out);
                        break;
                    }
                    Ok(()) => last_err = format!("{seed}→{}: brak pliku", info.ext),
                    Err(e) => last_err = format!("{seed}→{}: {e}", info.ext),
                }
            }
            if !s.by_format.contains_key(info.ext) {
                s.missing.insert(info.ext, last_err);
            }
        }
    }
    for k in s.by_format.keys() {
        s.missing.remove(k);
    }
    s
}

async fn convert(reg: &Registry, input: &Path, from: &str, to: &str, output: &Path) -> R<()> {
    let (engine, program) = reg.resolve(from, to).ok_or("brak silnika")?;
    let program = program.ok_or("silnik niedostępny")?;
    static JOB: AtomicUsize = AtomicUsize::new(0);
    let req = ConvertRequest {
        job_id: format!("m{}-{from}-{to}", JOB.fetch_add(1, Ordering::Relaxed)),
        input: input.to_path_buf(),
        output: output.to_path_buf(),
        from: from.into(),
        to: to.into(),
        quality: Quality::Medium,
        options: Default::default(),
    };
    let plan = engine.plan(program, &req).map_err(|e| format!("{e:#}"))?;
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let fut = runner::run(plan, Arc::new(|_| {}), rx);
    match tokio::time::timeout(Duration::from_secs(600), fut).await {
        Err(_) => Err("przekroczono 600 s".into()),
        Ok(Err(e)) => Err(format!("{e:#}")),
        Ok(Ok(Outcome::Cancelled)) => Err("anulowano".into()),
        Ok(Ok(Outcome::Done)) => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Sprawdzanie wyników

fn check_output(
    t: &Tools,
    from: &str,
    to: &str,
    input: &Path,
    out: &Path,
    dir_out: bool,
) -> R<String> {
    if dir_out {
        let mut pages: Vec<PathBuf> = std::fs::read_dir(out)
            .map_err(|_| "brak katalogu ze stronami")?
            .flatten()
            .map(|e| e.path())
            .collect();
        pages.sort();
        let first = pages.first().ok_or("katalog stron jest pusty")?;
        let (w, h, sd) = t.image_stats(first)?;
        if from == "pdf" {
            let expected = t.pdf_page_count(input);
            if expected > 0 && pages.len() != expected {
                return Err(format!("{} stron zamiast {expected}", pages.len()));
            }
        } else {
            // klatka co sekundę z {AUDIO_SECONDS} s wideo
            let n = pages.len() as f64;
            if (n - AUDIO_SECONDS).abs() > 1.0 {
                return Err(format!("{n} klatek zamiast ok. {AUDIO_SECONDS}"));
            }
        }
        if sd < 0.02 {
            return Err(format!("strona jest pusta (odchylenie {sd:.3})"));
        }
        return Ok(format!("{} str., {w}×{h}", pages.len()));
    }

    let meta = std::fs::metadata(out).map_err(|_| "brak pliku wynikowego")?;
    if meta.len() == 0 {
        return Err("pusty plik wynikowy".into());
    }
    check_magic(to, out)?;
    let cat = formats::info(to).map(|i| i.category).unwrap();
    let from_cat = formats::info(from).map(|i| i.category).unwrap();
    match cat {
        _ if to == "pdf" && from_cat == Category::Image => {
            let page = t.pdf_pages(out, 72, true)?;
            check_image(t, from_cat, input, "png", page.first().ok_or("pusty PDF")?)
        }
        Category::Image => check_image(t, from_cat, input, to, out),
        Category::Audio => check_audio(t, out),
        Category::Video => check_video(t, to, out),
        Category::Data => check_data(to, out),
        Category::Archive => check_archive(t, input, out),
        Category::Font => check_font(t, input, out),
        Category::Subtitle => check_subtitles(to, out),
        _ => check_text_like(t, from, to, input, out),
    }
    .map(|s| format!("{} KB, {s}", meta.len().div_ceil(1024)))
}

fn check_magic(to: &str, out: &Path) -> R<()> {
    let ok = match to {
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" => starts(out, 0, b"PK"),
        "doc" | "xls" | "ppt" => starts(out, 0, &[0xD0, 0xCF, 0x11, 0xE0]),
        "pdf" => starts(out, 0, b"%PDF"),
        "rtf" => starts(out, 0, b"{\\rtf"),
        "png" => starts(out, 0, b"\x89PNG"),
        "jpg" => starts(out, 0, &[0xFF, 0xD8]),
        "gif" => starts(out, 0, b"GIF8"),
        "bmp" => starts(out, 0, b"BM"),
        "webp" => starts(out, 8, b"WEBP"),
        "tiff" => starts(out, 0, b"II*\0") || starts(out, 0, b"MM\0*"),
        "ico" => starts(out, 0, &[0, 0, 1, 0]),
        "psd" => starts(out, 0, b"8BPS"),
        "avif" | "heic" | "mp4" | "m4a" | "mov" | "m4v" | "3gp" => starts(out, 4, b"ftyp"),
        "wav" => starts(out, 8, b"WAVE"),
        "aiff" => starts(out, 8, b"AIFF"),
        "flac" => starts(out, 0, b"fLaC"),
        "ogg" | "opus" => starts(out, 0, b"OggS"),
        "mkv" | "webm" => starts(out, 0, &[0x1A, 0x45, 0xDF, 0xA3]),
        "avi" => starts(out, 8, b"AVI "),
        "flv" => starts(out, 0, b"FLV"),
        "wmv" | "wma" => starts(out, 0, &[0x30, 0x26, 0xB2, 0x75]),
        "ts" => starts(out, 0, &[0x47]),
        "mpg" => starts(out, 0, &[0, 0, 1, 0xBA]),
        "mp3" => starts(out, 0, b"ID3") || starts(out, 0, &[0xFF]),
        "aac" => starts(out, 0, &[0xFF]),
        "mobi" | "azw3" => starts(out, 60, b"BOOKMOBI"),
        "svg" => read_text(out).contains("<svg"),
        "zip" => starts(out, 0, b"PK"),
        "7z" => starts(out, 0, b"7z\xBC\xAF\x27\x1C"),
        "rar" => starts(out, 0, b"Rar!"),
        "tar" => starts(out, 257, b"ustar"),
        "ttf" => starts(out, 0, &[0, 1, 0, 0]),
        "otf" => starts(out, 0, b"OTTO"),
        "woff" => starts(out, 0, b"wOFF"),
        "woff2" => starts(out, 0, b"wOF2"),
        "vtt" => read_text(out)
            .trim_start_matches('\u{feff}')
            .starts_with("WEBVTT"),
        "fb2" => read_text(out).contains("FictionBook"),
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("plik nie wygląda na {to} (zły nagłówek)"))
    }
}

fn check_image(t: &Tools, from_cat: Category, input: &Path, to: &str, out: &Path) -> R<String> {
    if to == "svg" {
        return Ok("svg".into());
    }
    let (w, h, sd) = t.image_stats(out)?;
    if w < 8 || h < 8 {
        return Err(format!("za mały obraz {w}×{h}"));
    }
    if sd < 0.02 {
        return Err(format!("obraz jest jednolity/pusty (odchylenie {sd:.3})"));
    }
    if from_cat == Category::Image {
        let diff = t.image_diff(input, out)?;
        if diff > 0.08 {
            return Err(format!(
                "obraz nie przypomina oryginału (różnica {diff:.3})"
            ));
        }
        return Ok(format!("{w}×{h}, różnica {diff:.3}"));
    }
    Ok(format!("{w}×{h}"))
}

fn check_archive(t: &Tools, input: &Path, out: &Path) -> R<String> {
    let a = t.archive_tree(input)?;
    let b = t.archive_tree(out)?;
    let files = |v: &Vec<(String, Vec<u8>)>| v.iter().filter(|(n, _)| !n.ends_with('/')).count();
    if a != b {
        let names = |v: &Vec<(String, Vec<u8>)>| {
            v.iter()
                .map(|(n, _)| n.clone())
                .collect::<Vec<_>>()
                .join(", ")
        };
        return Err(format!(
            "inna zawartość: [{}] zamiast [{}]",
            names(&b),
            names(&a)
        ));
    }
    Ok(format!("{} plików, zawartość zgodna", files(&a)))
}

fn check_font(t: &Tools, input: &Path, out: &Path) -> R<String> {
    let a = t.render_font(input)?;
    let b = t.render_font(out)?;
    let diff = t.image_diff(&a, &b)?;
    if diff > 0.03 {
        return Err(format!("litery wyglądają inaczej (różnica {diff:.3})"));
    }
    Ok(format!("napis zgodny (różnica {diff:.3})"))
}

fn check_subtitles(to: &str, out: &Path) -> R<String> {
    let text = read_text(out);
    has_markers(&text)?;
    let ok = match to {
        // z pliku wideo czasy mogą być przesunięte o kilkadziesiąt ms (start strumienia)
        "srt" => text.contains("-->") && text.contains("00:00:01,0"),
        "vtt" => text.contains("-->") && text.contains("00:01.0"),
        "ass" => {
            text.contains("[Events]") && text.contains("Dialogue:") && text.contains("0:00:01.0")
        }
        _ => false,
    };
    if !ok {
        return Err("brak poprawnych znaczników czasu".into());
    }
    Ok("tekst i czasy zgodne".into())
}

fn check_audio(t: &Tools, out: &Path) -> R<String> {
    let (_, _, has_audio) = t.probe(out)?;
    if !has_audio {
        return Err("brak ścieżki dźwiękowej".into());
    }
    let d = t.decoded_duration(out, "0:a:0")?;
    if (d - AUDIO_SECONDS).abs() > 0.35 {
        return Err(format!("czas {d:.2} s zamiast {AUDIO_SECONDS} s"));
    }
    let vol = t.mean_volume(out)?;
    if vol < -40.0 {
        return Err(format!("cisza ({vol:.1} dB)"));
    }
    Ok(format!("{d:.2} s, {vol:.1} dB"))
}

fn check_video(t: &Tools, to: &str, out: &Path) -> R<String> {
    let (_, has_video, has_audio) = t.probe(out)?;
    if !has_video {
        return Err("brak obrazu wideo".into());
    }
    let d = t.decoded_duration(out, "0:v:0")?;
    if (d - AUDIO_SECONDS).abs() > 0.45 {
        return Err(format!("czas {d:.2} s zamiast {AUDIO_SECONDS} s"));
    }
    let frame = t.video_frame(out)?;
    let (w, h, sd) = t.image_stats(&frame)?;
    if sd < 0.05 {
        return Err(format!("klatka jest jednolita (odchylenie {sd:.3})"));
    }
    let mut s = format!("{w}×{h}, {d:.2} s");
    if to != "gif" {
        if !has_audio {
            return Err("zgubiony dźwięk".into());
        }
        let vol = t.mean_volume(out)?;
        if vol < -40.0 {
            return Err(format!("dźwięk jest ciszą ({vol:.1} dB)"));
        }
        s.push_str(&format!(", dźwięk {vol:.1} dB"));
    }
    Ok(s)
}

fn check_data(to: &str, out: &Path) -> R<String> {
    let text = read_text(out);
    let value: serde_json::Value = match to {
        "json" => serde_json::from_str(&text).map_err(|e| format!("zły JSON: {e}"))?,
        "yaml" => serde_yaml::from_str(&text).map_err(|e| format!("zły YAML: {e}"))?,
        "toml" => {
            let v: toml::Value = toml::from_str(&text).map_err(|e| format!("zły TOML: {e}"))?;
            serde_json::to_value(v).unwrap()
        }
        "csv" => {
            let mut r = csv::Reader::from_reader(text.as_bytes());
            let rows = r.records().count();
            if rows == 0 {
                return Err("CSV bez wierszy".into());
            }
            has_markers(&text)?;
            return Ok(format!("{rows} wierszy"));
        }
        _ => return Err(format!("nieznany format danych {to}")),
    };
    has_markers(&value.to_string())?;
    Ok("dane zgodne".into())
}

/// Dokumenty, arkusze, prezentacje, PDF, e-booki i formaty znaczników.
fn check_text_like(t: &Tools, from: &str, to: &str, input: &Path, out: &Path) -> R<String> {
    // Jak wydobyć tekst i podgląd strony z wyniku
    let (text, render): (String, Option<PathBuf>) = match to {
        "pdf" => (t.pdf_text(out)?, Some(out.to_path_buf())),
        "docx" | "doc" | "odt" | "rtf" | "xlsx" | "xls" | "ods" | "pptx" | "ppt" | "odp" => {
            let pdf = t.soffice_to(out, "pdf")?;
            (t.pdf_text(&pdf)?, Some(pdf))
        }
        "html" => {
            let raw = read_text(out);
            if has_markers(&raw).is_ok() {
                (raw, None)
            } else {
                let pdf = t.soffice_to(out, "pdf")?;
                (t.pdf_text(&pdf)?, Some(pdf))
            }
        }
        "epub" => (t.pandoc_plain(out, "epub")?, None),
        "mobi" | "azw3" => match &t.ebook_convert {
            Some(ec) => {
                let txt = t.scratch("ebook").join("e.txt");
                run(Command::new(ec).arg(out).arg(&txt), 240)?;
                (read_text(&txt), None)
            }
            None => return Ok("nagłówek OK (brak Calibre do odczytu treści)".into()),
        },
        "csv" => (read_text(out), None),
        // txt, md, rst, tex, org, ipynb, fb2
        _ => (read_text(out), None),
    };
    has_markers(&text)?;

    let mut notes = vec!["tekst OK".to_string()];
    if let Some(pdf) = render {
        let pages = t.pdf_pages(&pdf, 40, true)?;
        let first = pages.first().ok_or("nie wyrenderowano strony")?;
        let (_, _, sd) = t.image_stats(first)?;
        if sd < 0.01 {
            return Err(format!("pierwsza strona jest pusta (odchylenie {sd:.4})"));
        }
        // PDF → dokument: wynik musi wyglądać jak oryginał, nie tylko mieć tekst
        if from == "pdf" {
            notes.push(compare_layout(t, input, &pdf)?);
        }
    }
    Ok(notes.join(", "))
}

/// PDF → dokument: każda strona wyniku (wyrenderowana przez LibreOffice)
/// musi wyglądać jak strona oryginału, a liczba stron się zgadzać.
fn compare_layout(t: &Tools, orig_pdf: &Path, conv_pdf: &Path) -> R<String> {
    let orig = t.pdf_pages(orig_pdf, 40, false)?;
    let conv = t.pdf_pages(conv_pdf, 40, false)?;
    if orig.len() != conv.len() {
        return Err(format!("{} stron zamiast {}", conv.len(), orig.len()));
    }
    let mut worst: f64 = 0.0;
    for (i, (a, b)) in orig.iter().zip(&conv).enumerate() {
        let (diff, ink) = t.page_diff(a, b)?;
        let ratio = if ink > 0.001 { diff / ink } else { 0.0 };
        if diff > 0.04 || ratio > 0.5 {
            return Err(format!(
                "strona {} odbiega od oryginału (różnica {diff:.3}, {:.0}% treści)",
                i + 1,
                ratio * 100.0
            ));
        }
        worst = worst.max(ratio);
    }
    Ok(format!(
        "układ jak w oryginale ({} str., odchyłka {:.0}%)",
        orig.len(),
        worst * 100.0
    ))
}

// ---------------------------------------------------------------------------

/// (z, do) → (wynik, silnik, sekundy)
type Results = BTreeMap<(String, String), (Res, String, f64)>;

#[derive(Clone)]
enum Res {
    Ok(String),
    Fail(String),
    Skip(String),
}

fn wanted(filter: &Option<Vec<(String, String)>>, from: &str, to: &str) -> bool {
    match filter {
        None => true,
        Some(v) => v
            .iter()
            .any(|(a, b)| (a == "*" || a == from) && (b == "*" || b == to)),
    }
}

#[test]
#[ignore = "długi test wszystkich par; uruchamiaj z --ignored"]
fn all_pairs_convert_with_quality() {
    if let Ok(dir) = std::env::var("KONVERT_ENGINES_DIR") {
        konvert_lib::engines::set_bundled_roots(vec![dir.into()]);
    }
    let reg = Arc::new(Registry::new());
    let work = std::env::temp_dir().join(format!("konvert-matrix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let tools = Arc::new(Tools::new(&reg, work.clone()));
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    let filter: Option<Vec<(String, String)>> = std::env::var("KONVERT_PAIRS").ok().map(|s| {
        s.split(',')
            .filter_map(|p| p.split_once('>'))
            .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
            .collect()
    });

    let started = Instant::now();
    let samples = Arc::new(build_samples(&reg, &tools, &rt));
    eprintln!("próbki gotowe po {:.0} s", started.elapsed().as_secs_f64());

    let mut jobs = Vec::new();
    for (from, tos) in reg.all_pairs() {
        for to in tos {
            if wanted(&filter, from, to) {
                jobs.push((from, to));
            }
        }
    }
    let total = jobs.len();
    let queue = Arc::new(Mutex::new(jobs));
    let results: Arc<Mutex<Results>> = Arc::default();
    let done = Arc::new(AtomicUsize::new(0));
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(1, 4);

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let (queue, results, reg, tools, samples, done) = (
                queue.clone(),
                results.clone(),
                reg.clone(),
                tools.clone(),
                samples.clone(),
                done.clone(),
            );
            scope.spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                loop {
                    let Some((from, to)) = queue.lock().unwrap().pop() else {
                        break;
                    };
                    let t0 = Instant::now();
                    let (engine, program) = reg.resolve(from, to).unwrap();
                    let engine_name = engine.name().to_string();
                    let res = if program.is_none() {
                        Res::Skip(format!("brak silnika {engine_name}"))
                    } else if let Some(input) = samples.by_format.get(from) {
                        let d = tools.scratch(&format!("{from}-{to}"));
                        let dir_out = poppler::produces_directory(engine.id(), from, to);
                        let out = if dir_out {
                            d.join("strony")
                        } else {
                            d.join(format!("wynik.{to}"))
                        };
                        let system_codec_missing = |e: &str| {
                            // ImageMagick z dystrybucji bywa bez koderów AVIF/HEIC/SVG;
                            // wersja w paczce Windows je ma i tam to jest błąd
                            !konvert_lib::engines::is_bundled(program.unwrap())
                                && (e.contains("no encode delegate")
                                    || e.contains("no decode delegate")
                                    || e.contains("delegate failed"))
                        };
                        match rt.block_on(convert(&reg, input, from, to, &out)) {
                            Err(e) if system_codec_missing(&e) => {
                                Res::Skip("ImageMagick w systemie nie ma tego kodera".into())
                            }
                            Err(e) => Res::Fail(format!("konwersja: {e}")),
                            Ok(()) => match check_output(&tools, from, to, input, &out, dir_out) {
                                Ok(s) => Res::Ok(s),
                                Err(e) => Res::Fail(e),
                            },
                        }
                    } else {
                        Res::Skip(format!(
                            "brak próbki {from}: {}",
                            samples.missing.get(from).cloned().unwrap_or_default()
                        ))
                    };
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    let mark = match &res {
                        Res::Ok(_) => "OK  ",
                        Res::Fail(_) => "BŁĄD",
                        Res::Skip(_) => "pom.",
                    };
                    eprintln!(
                        "[{n:>3}/{total}] {mark} {from:>5} → {to:<5} ({engine_name}, {:.1} s)",
                        t0.elapsed().as_secs_f64()
                    );
                    results.lock().unwrap().insert(
                        (from.into(), to.into()),
                        (res, engine_name, t0.elapsed().as_secs_f64()),
                    );
                }
            });
        }
    });

    let results = results.lock().unwrap();
    let (mut ok, mut fail, mut skip) = (0, 0, 0);
    let mut report = String::new();
    let mut failures = String::new();
    for ((from, to), (res, engine, secs)) in results.iter() {
        let (tag, msg) = match res {
            Res::Ok(m) => {
                ok += 1;
                ("OK", m)
            }
            Res::Fail(m) => {
                fail += 1;
                failures.push_str(&format!("  {from} → {to} ({engine}): {m}\n"));
                ("BŁĄD", m)
            }
            Res::Skip(m) => {
                skip += 1;
                ("POMINIĘTO", m)
            }
        };
        report.push_str(&format!(
            "{tag:<10} {from:>5} → {to:<5} {engine:<12} {secs:>6.1} s  {msg}\n"
        ));
    }
    let summary = format!(
        "Pary: {total}, poprawne: {ok}, błędy: {fail}, pominięte: {skip}, czas: {:.0} s\n",
        started.elapsed().as_secs_f64()
    );
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/konvert-matrix.txt");
    let _ = std::fs::write(&path, format!("{summary}\n{report}"));
    eprintln!("\n{summary}Raport: {}", path.display());
    if fail > 0 {
        eprintln!("Błędy:\n{failures}");
    }
    if std::env::var("KONVERT_KEEP").is_err() && fail == 0 {
        let _ = std::fs::remove_dir_all(&work);
    }
    assert_eq!(
        fail, 0,
        "{fail} par konwersji nie działa poprawnie:\n{failures}"
    );
}

/// PDF → Word na prawdziwych układach: raport z tabelą i wykresem, faktura
/// z nagłówkiem w dwóch kolumnach, umowa z Writera i CV z ciemnym paskiem bocznym.
#[test]
#[ignore = "uruchamiaj z --ignored razem z testem wszystkich par"]
fn pdf_to_word_keeps_layout() {
    if let Ok(dir) = std::env::var("KONVERT_ENGINES_DIR") {
        konvert_lib::engines::set_bundled_roots(vec![dir.into()]);
    }
    let reg = Registry::new();
    let work = std::env::temp_dir().join(format!("konvert-pdfword-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let t = Tools::new(&reg, work.clone());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pdf");
    let mut failures = Vec::new();
    for name in ["report", "invoice", "umowa", "cv"] {
        let pdf = fixtures.join(format!("{name}.pdf"));
        let words = t.pdf_text(&pdf).expect("pdftotext");
        for to in ["docx", "odt", "doc"] {
            let out = work.join(format!("{name}.{to}"));
            let r = rt
                .block_on(convert(&reg, &pdf, "pdf", to, &out))
                .and_then(|_| t.soffice_to(&out, "pdf"))
                .and_then(|rendered| {
                    let text = t.pdf_text(&rendered)?;
                    let recall = word_recall(&words, &text);
                    if recall < 0.98 {
                        return Err(format!("zachowano tylko {:.0}% słów", recall * 100.0));
                    }
                    compare_layout(&t, &pdf, &rendered)
                        .map(|s| format!("słowa {:.0}%, {s}", recall * 100.0))
                });
            match r {
                Ok(s) => eprintln!("OK   {name}.pdf → {to}: {s}"),
                Err(e) => {
                    eprintln!("BŁĄD {name}.pdf → {to}: {e}");
                    failures.push(format!("{name} → {to}: {e}"));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    assert!(failures.is_empty(), "PDF → Word:\n{}", failures.join("\n"));
}

/// Jaka część słów oryginału (z powtórzeniami) występuje w wyniku.
fn word_recall(orig: &str, conv: &str) -> f64 {
    let words = |s: &str| -> HashMap<String, usize> {
        let mut m = HashMap::new();
        for w in s
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
        {
            *m.entry(w.to_lowercase()).or_insert(0) += 1;
        }
        m
    };
    let (a, b) = (words(orig), words(conv));
    let total: usize = a.values().sum();
    let hit: usize = a
        .iter()
        .map(|(w, n)| (*n).min(*b.get(w).unwrap_or(&0)))
        .sum();
    if total == 0 {
        1.0
    } else {
        hit as f64 / total as f64
    }
}
