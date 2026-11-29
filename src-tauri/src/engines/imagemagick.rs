//! ImageMagick: obrazy (w tym RAW, PSD, HEIC) oraz obrazy -> PDF.

use super::*;

const IN: &[&str] = &[
    "jpg", "png", "webp", "avif", "heic", "gif", "bmp", "tiff", "ico", "svg", "psd", "tga", "cr2",
    "nef", "arw", "dng",
];
const OUT: &[&str] = &[
    "jpg", "png", "webp", "avif", "gif", "bmp", "tiff", "ico", "tga", "pdf",
];

static SETS: &[ConversionSet] = &[set(IN, OUT)];

/// Formaty, które mogą mieć wiele klatek/warstw.
const MULTI_FRAME_IN: &[&str] = &["gif", "psd", "ico", "tiff"];
/// Formaty wyjściowe przyjmujące wiele klatek.
const MULTI_FRAME_OUT: &[&str] = &["gif", "tiff", "pdf", "webp"];
/// Formaty wyjściowe bez kanału alfa.
const NO_ALPHA_OUT: &[&str] = &["jpg", "bmp", "pdf"];

pub struct ImageMagick;

impl Engine for ImageMagick {
    fn id(&self) -> &'static str {
        "imagemagick"
    }
    fn name(&self) -> &'static str {
        "ImageMagick"
    }
    fn homepage(&self) -> &'static str {
        "https://imagemagick.org/script/download.php"
    }
    fn detect(&self) -> Option<PathBuf> {
        // ImageMagick 7 to `magick`. W Windows `convert.exe` to narzędzie systemowe,
        // więc starsze `convert` (IM6) bierzemy pod uwagę tylko poza Windows.
        let names: &[&str] = if cfg!(windows) {
            &["magick"]
        } else {
            &["magick", "convert"]
        };
        find_program(
            &["imagemagick/magick"],
            names,
            &[
                "/opt/homebrew/bin/magick",
                "/usr/local/bin/magick",
                "%ProgramFiles%\\ImageMagick\\magick.exe",
            ],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        SETS
    }
    fn score(&self, _from: &str, _to: &str) -> u8 {
        80
    }
    /// Ten sam format: zmiana rozmiaru, wagi, usunięcie metadanych.
    fn supports(&self, from: &str, to: &str) -> bool {
        IN.contains(&from) && OUT.contains(&to)
    }

    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        Ok(Plan::Command(build(program, req)))
    }
}

pub fn build(program: &Path, req: &ConvertRequest) -> CommandPlan {
    let from = req.from.as_str();
    let to = req.to.as_str();
    let mut input = req.input.as_os_str().to_os_string();
    // Dla wielowarstwowych wejść i jednoklatkowych wyjść bierzemy pierwszą klatkę,
    // inaczej ImageMagick utworzyłby wiele plików (a-0.png, a-1.png, ...).
    // ICO to kilka rozmiarów tej samej ikony, a nie animacja: zawsze jedna klatka.
    let single = !MULTI_FRAME_OUT.contains(&to) || from == "ico";
    if MULTI_FRAME_IN.contains(&from) && single && from != "psd" {
        input.push("[0]");
    }

    let mut p = CommandPlan::new(program);
    if from == "svg" {
        p = p.args(["-density", "192", "-background", "none"]);
    }
    p = p.arg(input);
    if from == "psd" {
        // PSD: warstwa 0 to spłaszczony podgląd całego obrazu
        p.args.last_mut().unwrap().push("[0]");
    }
    p = p.arg("-auto-orient");
    if NO_ALPHA_OUT.contains(&to) {
        p = p.args(["-background", "white", "-alpha", "remove", "-alpha", "off"]);
    }
    let o = &req.options;
    if let Some(side) = o.max_side.filter(|s| *s > 0) {
        p = p.arg("-resize").arg(format!("{side}x{side}>"));
    } else if let Some(pct) = o.scale_percent.filter(|p| *p > 0 && *p != 100) {
        p = p.arg("-resize").arg(format!("{pct}%"));
    }
    if o.grayscale {
        p = p.args(["-colorspace", "Gray"]);
    }
    if o.strip_metadata {
        // usuwa EXIF (z GPS i danymi aparatu), XMP, IPTC i komentarze; profil kolorów zostaje
        p = p.args(["+profile", "!icc,*", "+set", "comment"]);
    }
    if let Some(text) = o
        .watermark
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        let (w, h) = match o.max_side {
            Some(side) => (side, side),
            None => image_size(program, &req.input).unwrap_or((1600, 1200)),
        };
        let size = ((w.min(h) as f64) * 0.045).clamp(12.0, 400.0).round() as u32;
        let margin = (size as f64 * 0.8).round() as u32;
        p = p.args(["-gravity", "SouthEast"]);
        if let Some(font) = watermark_font() {
            p = p.arg("-font").arg(font);
        }
        p = p
            .arg("-pointsize")
            .arg(size.to_string())
            .args([
                "-fill",
                "rgba(255,255,255,0.78)",
                "-stroke",
                "rgba(0,0,0,0.35)",
                "-strokewidth",
            ])
            .arg(((size / 24).max(1)).to_string())
            .arg("-annotate")
            .arg(format!("+{margin}+{margin}"))
            .arg(text);
    }
    let quality = o.image_quality.map(|q| q.clamp(1, 100).to_string());
    match to {
        "jpg" | "webp" | "avif" => {
            let q = quality.unwrap_or_else(|| req.quality.pick("60", "82", "94").to_string());
            p = p.arg("-quality").arg(q);
            if let Some(kb) = o.max_kb.filter(|k| *k > 0) {
                match to {
                    "jpg" => p = p.arg("-define").arg(format!("jpeg:extent={kb}KB")),
                    "webp" => {
                        p = p
                            .arg("-define")
                            .arg(format!("webp:target-size={}", kb as u64 * 1024))
                    }
                    _ => {}
                }
            }
        }
        "png" => p = p.args(["-quality", "95"]),
        "ico" => {
            p = p.args([
                "-resize",
                "256x256>",
                "-define",
                "icon:auto-resize=256,128,64,48,32,16",
            ])
        }
        "pdf" => p = p.args(["-quality", req.quality.pick("70", "85", "95")]),
        _ => {}
    }
    // Prefiks formatu wymusza typ wyjścia niezależnie od rozszerzenia.
    let mut out = std::ffi::OsString::from(format!("{}:", magick_format(to)));
    out.push(req.output.as_os_str());
    p.arg(out)
}

/// Szerokość i wysokość obrazu (do wielkości znaku wodnego).
pub fn image_size(program: &Path, input: &Path) -> Option<(u32, u32)> {
    let name = program.file_stem()?.to_string_lossy().to_ascii_lowercase();
    let mut cmd = if name == "magick" {
        let mut c = std::process::Command::new(program);
        c.arg("identify");
        c
    } else {
        std::process::Command::new(
            program.with_file_name(format!("identify{}", std::env::consts::EXE_SUFFIX)),
        )
    };
    let mut first = input.as_os_str().to_os_string();
    first.push("[0]");
    cmd.args(["-format", "%w %h"]).arg(first);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    let mut it = txt.split_whitespace();
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

fn watermark_font() -> Option<PathBuf> {
    [
        "C:\\Windows\\Fonts\\arialbd.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/Library/Fonts/Arial.ttf",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

fn magick_format(ext: &str) -> String {
    match ext {
        "jpg" => "JPEG".into(),
        other => other.to_ascii_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(from: &str, to: &str) -> ConvertRequest {
        ConvertRequest {
            job_id: "1".into(),
            input: format!("/in/a.{from}").into(),
            output: format!("/out/a.{to}").into(),
            from: from.into(),
            to: to.into(),
            quality: Quality::Medium,
            options: Default::default(),
        }
    }

    #[test]
    fn first_frame_for_gif_to_png() {
        let a = build(Path::new("magick"), &req("gif", "png")).args_lossy();
        assert_eq!(a[0], "/in/a.gif[0]");
        assert_eq!(a.last().unwrap(), "PNG:/out/a.png");
    }

    #[test]
    fn jpeg_flattens_alpha() {
        let a = build(Path::new("magick"), &req("png", "jpg")).args_lossy();
        assert!(a.contains(&"remove".to_string()));
        assert!(a.contains(&"82".to_string()));
        assert_eq!(a.last().unwrap(), "JPEG:/out/a.jpg");
    }

    #[test]
    fn photo_options() {
        let mut r = req("heic", "jpg");
        r.options.max_side = Some(1920);
        r.options.max_kb = Some(500);
        r.options.strip_metadata = true;
        r.options.image_quality = Some(85);
        let a = build(Path::new("magick"), &r).args_lossy().join(" ");
        assert!(a.contains("-resize 1920x1920>"), "{a}");
        assert!(a.contains("+profile !icc,*"), "{a}");
        assert!(a.contains("-quality 85"), "{a}");
        assert!(a.contains("jpeg:extent=500KB"), "{a}");
    }

    #[test]
    fn same_format_is_supported() {
        assert!(ImageMagick.supports("jpg", "jpg"));
        assert!(!ImageMagick.supports("heic", "heic"));
    }

    #[test]
    fn gif_to_webp_keeps_animation() {
        let a = build(Path::new("magick"), &req("gif", "webp")).args_lossy();
        assert_eq!(a[0], "/in/a.gif");
    }
}
