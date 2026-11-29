//! Czcionki: TTF, OTF, WOFF, WOFF2 (fontTools, nakładka scripts/fonts_konvert.py).

use super::*;

const FONTS: &[&str] = &["ttf", "otf", "woff", "woff2"];

static SETS: &[ConversionSet] = &[set(FONTS, FONTS)];

pub struct FontTools;

impl Engine for FontTools {
    fn id(&self) -> &'static str {
        "fonttools"
    }
    fn name(&self) -> &'static str {
        "fontTools"
    }
    fn homepage(&self) -> &'static str {
        "https://github.com/fonttools/fonttools"
    }
    fn detect(&self) -> Option<PathBuf> {
        find_program(&["fonttools/fonts-konvert"], &["fonts-konvert"], &[])
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        SETS
    }
    fn score(&self, _: &str, _: &str) -> u8 {
        90
    }
    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        Ok(Plan::Command(
            CommandPlan::new(program)
                .arg("convert")
                .arg(&req.input)
                .arg(&req.output),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_is_convert_in_out() {
        let req = ConvertRequest::simple("/f/Logo.ttf", "/f/Logo.woff2", "ttf", "woff2");
        let Plan::Command(p) = FontTools.plan(Path::new("fonts-konvert"), &req).unwrap() else {
            panic!()
        };
        assert_eq!(p.args_lossy(), ["convert", "/f/Logo.ttf", "/f/Logo.woff2"]);
    }
}
