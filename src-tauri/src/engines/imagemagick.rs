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
    match to {
        "jpg" | "webp" | "avif" => {
            p = p.args(["-quality", req.quality.pick("60", "82", "94")]);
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
    fn gif_to_webp_keeps_animation() {
        let a = build(Path::new("magick"), &req("gif", "webp")).args_lossy();
        assert_eq!(a[0], "/in/a.gif");
    }
}
