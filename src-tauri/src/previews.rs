//! Podglądy dla interfejsu: miniatury stron PDF i zdjęć, podgląd OCR,
//! szacowanie rozmiaru zdjęć po zmianie. Obrazy wracają jako `data:` URL.

use crate::engines::imagemagick;
use crate::engines::tools::{self, OcrPage};
use crate::engines::{ConvertRequest, Options, Quality, temp_dir_for};
use crate::formats;
use base64::Engine as _;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn run_ok(cmd: &mut Command) -> anyhow::Result<std::process::Output> {
    let out = quiet(cmd).output()?;
    if !out.status.success() {
        anyhow::bail!(
            "{}",
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .last()
                .unwrap_or("błąd programu")
        );
    }
    Ok(out)
}

fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

fn sorted_files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    v.retain(|p| p.extension().is_some_and(|e| e == ext));
    // pdftoppm: s-1.png, s-2.png ... s-10.png – sortujemy po numerze
    v.sort_by_key(|p| {
        p.file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit('-').next())
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(0)
    });
    v
}

/// Miniatury wszystkich stron PDF (do układania stron).
pub fn pdf_thumbnails(pdftoppm: &Path, pdf: &Path, job: &str) -> anyhow::Result<Vec<String>> {
    let dir = temp_dir_for(job, "miniatury");
    std::fs::create_dir_all(&dir)?;
    let r = (|| {
        run_ok(
            Command::new(pdftoppm)
                .args(["-r", "20", "-png"])
                .arg(pdf)
                .arg(dir.join("s")),
        )?;
        let files = sorted_files(&dir, "png");
        if files.is_empty() {
            anyhow::bail!("PDF nie ma stron albo jest zabezpieczony hasłem");
        }
        files
            .iter()
            .map(|f| Ok(data_url("image/png", &std::fs::read(f)?)))
            .collect()
    })();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

/// Miniatura zdjęcia (JPEG, dłuższy bok `size`).
pub fn image_thumbnail(magick: &Path, image: &Path, size: u32) -> anyhow::Result<String> {
    let mut src = image.as_os_str().to_os_string();
    src.push("[0]");
    let out = run_ok(
        Command::new(magick)
            .arg(src)
            .arg("-auto-orient")
            .arg("-thumbnail")
            .arg(format!("{size}x{size}>"))
            .args([
                "-background",
                "white",
                "-alpha",
                "remove",
                "-quality",
                "72",
                "JPEG:-",
            ]),
    )?;
    Ok(data_url("image/jpeg", &out.stdout))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrPreviewPage {
    /// Podgląd strony (JPEG).
    pub image: String,
    #[serde(flatten)]
    pub page: OcrPage,
}

/// Rozpoznaje tekst ze wszystkich stron (PDF) albo obrazu i zwraca słowa z pewnością.
/// `progress(zrobione, wszystkie)` po każdej stronie.
pub fn ocr_preview(
    progs: &tools::Programs,
    input: &Path,
    lang: &str,
    deskew: bool,
    job: &str,
    progress: &dyn Fn(usize, usize),
) -> anyhow::Result<Vec<OcrPreviewPage>> {
    let tess = progs
        .tesseract
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("brak programu Tesseract OCR"))?;
    let magick = progs
        .magick
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("brak programu ImageMagick"))?;
    let dir = temp_dir_for(job, "ocr-podglad");
    std::fs::create_dir_all(&dir)?;
    let r = (|| {
        let ext = formats::ext_of(input);
        let pages: Vec<PathBuf> = if ext == "pdf" {
            let ppm = progs
                .pdftoppm
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("brak programu Poppler"))?;
            run_ok(
                Command::new(ppm)
                    .args(["-r", "300", "-png"])
                    .arg(input)
                    .arg(dir.join("s")),
            )?;
            sorted_files(&dir, "png")
        } else {
            let mut src = input.as_os_str().to_os_string();
            src.push("[0]");
            let out = dir.join("s-1.png");
            run_ok(Command::new(magick).arg(src).arg("-auto-orient").arg(&out))?;
            vec![out]
        };
        let total = pages.len();
        let mut result = Vec::new();
        for (i, p) in pages.iter().enumerate() {
            if deskew {
                run_ok(
                    Command::new(magick)
                        .arg(p)
                        .args(["-background", "white", "-deskew", "40%", "+repage"])
                        .arg(p),
                )?;
            }
            let out = quiet(&mut tools::tsv_command(tess, p, lang)).output()?;
            if !out.status.success() {
                anyhow::bail!(
                    "Tesseract: {}",
                    String::from_utf8_lossy(&out.stderr)
                        .lines()
                        .last()
                        .unwrap_or("")
                );
            }
            let page = tools::parse_tsv(&String::from_utf8_lossy(&out.stdout));
            let preview = run_ok(Command::new(magick).arg(p).args([
                "-resize",
                "1100x1100>",
                "-quality",
                "75",
                "JPEG:-",
            ]))?;
            result.push(OcrPreviewPage {
                image: data_url("image/jpeg", &preview.stdout),
                page,
            });
            progress(i + 1, total);
        }
        Ok(result)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

/// Szacunkowy łączny rozmiar zdjęć po zmianie: próbne przetworzenie do 3 plików
/// i przeskalowanie wyniku na wszystkie (proporcjonalnie do rozmiaru).
pub fn estimate_images(
    magick: &Path,
    paths: &[PathBuf],
    to: &str,
    quality: Quality,
    options: &Options,
    job: &str,
) -> anyhow::Result<u64> {
    let dir = temp_dir_for(job, "szacunek");
    std::fs::create_dir_all(&dir)?;
    let total_in: u64 = paths
        .iter()
        .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .sum();
    let r = (|| {
        let (mut sample_in, mut sample_out) = (0u64, 0u64);
        // największe pliki dają pewniejszy wynik
        let mut sample: Vec<&PathBuf> = paths.iter().collect();
        sample
            .sort_by_key(|p| std::cmp::Reverse(std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)));
        for (i, p) in sample.into_iter().take(3).enumerate() {
            let from = formats::ext_of(p);
            let out = dir.join(format!("{i}.{to}"));
            let mut req = ConvertRequest::simple(p.clone(), out.clone(), &from, to);
            req.quality = quality;
            req.options = options.clone();
            let plan = imagemagick::build(magick, &req);
            run_ok(Command::new(&plan.program).args(&plan.args))?;
            sample_in += std::fs::metadata(p)?.len();
            sample_out += std::fs::metadata(&out)?.len();
        }
        if sample_in == 0 {
            return Ok(0);
        }
        Ok((total_in as f64 * sample_out as f64 / sample_in as f64) as u64)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    r
}
