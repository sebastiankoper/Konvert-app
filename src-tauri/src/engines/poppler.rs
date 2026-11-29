//! Poppler: PDF -> obrazy (`pdftoppm`) i PDF -> tekst (`pdftotext`).

use super::*;

static PPM_SETS: &[ConversionSet] = &[set(&["pdf"], &["png", "jpg", "tiff"])];
static TXT_SETS: &[ConversionSet] = &[set(&["pdf"], &["txt"])];

fn locations(bin: &str) -> Vec<String> {
    vec![
        format!("/opt/homebrew/bin/{bin}"),
        format!("/usr/local/bin/{bin}"),
        format!("%ProgramFiles%\\poppler\\Library\\bin\\{bin}.exe"),
    ]
}

fn detect_bin(bin: &str) -> Option<PathBuf> {
    let locs = locations(bin);
    let refs: Vec<&str> = locs.iter().map(String::as_str).collect();
    find_program(&[&format!("poppler/{bin}")], &[bin], &refs)
}

pub struct PdfToPpm;

impl Engine for PdfToPpm {
    fn id(&self) -> &'static str {
        "pdftoppm"
    }
    fn name(&self) -> &'static str {
        "Poppler (pdftoppm)"
    }
    fn homepage(&self) -> &'static str {
        "https://poppler.freedesktop.org/"
    }
    fn detect(&self) -> Option<PathBuf> {
        detect_bin("pdftoppm")
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        PPM_SETS
    }
    fn score(&self, _: &str, _: &str) -> u8 {
        90
    }

    /// Każda strona trafia do osobnego pliku w katalogu `<nazwa>_strony`,
    /// a `output` wskazuje na ten katalog.
    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        let dir = req.output.clone();
        let stem = req
            .input
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "strona".into());
        let flag = match req.to.as_str() {
            "jpg" => "-jpeg",
            "tiff" => "-tiff",
            _ => "-png",
        };
        let dpi = req
            .options
            .dpi
            .map(|d| d.clamp(36, 1200).to_string())
            .unwrap_or_else(|| req.quality.pick("96", "150", "300").to_string());
        let gray = req.options.grayscale;
        let build = |range: Option<(u32, Option<u32>)>| {
            let mut p = CommandPlan::new(program).arg(flag).arg("-r").arg(&dpi);
            if gray {
                p = p.arg("-gray");
            }
            if let Some((a, b)) = range {
                p = p.arg("-f").arg(a.to_string());
                if let Some(b) = b {
                    p = p.arg("-l").arg(b.to_string());
                }
            }
            let mut p = p.arg(&req.input).arg(dir.join(&stem));
            p.prepare_dirs = vec![dir.clone()];
            p
        };
        match req
            .options
            .pages
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => Ok(Plan::Command(build(None))),
            Some(spec) => {
                let ranges = parse_pages(spec)?;
                if ranges.len() == 1 {
                    return Ok(Plan::Command(build(Some(ranges[0]))));
                }
                Ok(Plan::Chain {
                    steps: ranges.into_iter().map(|r| build(Some(r)).into()).collect(),
                    temp_dir: temp_dir_for(&req.job_id, "strony"),
                })
            }
        }
    }
}

pub struct PdfToText;

impl Engine for PdfToText {
    fn id(&self) -> &'static str {
        "pdftotext"
    }
    fn name(&self) -> &'static str {
        "Poppler (pdftotext)"
    }
    fn homepage(&self) -> &'static str {
        "https://poppler.freedesktop.org/"
    }
    fn detect(&self) -> Option<PathBuf> {
        detect_bin("pdftotext")
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        TXT_SETS
    }
    fn score(&self, _: &str, _: &str) -> u8 {
        90
    }
    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        Ok(Plan::Command(
            CommandPlan::new(program)
                .args(["-layout", "-enc", "UTF-8"])
                .arg(&req.input)
                .arg(&req.output),
        ))
    }
}

/// Czy wynik konwersji jest katalogiem (wiele plików), a nie pojedynczym plikiem.
pub fn produces_directory(engine_id: &str, from: &str, to: &str) -> bool {
    engine_id == "pdftoppm"
        || (engine_id == "ffmpeg"
            && super::ffmpeg::VIDEO.contains(&from)
            && super::ffmpeg::FRAMES.contains(&to))
}

/// Zakresy stron z napisu „1-3, 5, 8-”. Strony liczone od 1; `None` w końcu = do końca.
pub fn parse_pages(spec: &str) -> anyhow::Result<Vec<(u32, Option<u32>)>> {
    let mut out = Vec::new();
    for part in spec
        .split([',', ';'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let bad = || anyhow::anyhow!("niepoprawny zakres stron: „{part}” (przykład: 1-3, 5)");
        let (a, b) = match part.split_once(['-', '–']) {
            Some((a, b)) => {
                let a: u32 = if a.trim().is_empty() {
                    1
                } else {
                    a.trim().parse().map_err(|_| bad())?
                };
                let b = b.trim();
                let b: Option<u32> = if b.is_empty() {
                    None
                } else {
                    Some(b.parse().map_err(|_| bad())?)
                };
                (a, b)
            }
            None => {
                let n: u32 = part.parse().map_err(|_| bad())?;
                (n, Some(n))
            }
        };
        if a == 0 || b.is_some_and(|b| b < a) {
            return Err(bad());
        }
        out.push((a, b));
    }
    if out.is_empty() {
        anyhow::bail!("nie podano stron");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_parse() {
        assert_eq!(
            parse_pages("1-3, 5,8-").unwrap(),
            vec![(1, Some(3)), (5, Some(5)), (8, None)]
        );
        assert!(parse_pages("3-1").is_err());
        assert!(parse_pages("a").is_err());
        assert!(parse_pages(" ").is_err());
    }

    #[test]
    fn pdftoppm_ranges_become_chain() {
        let mut req = ConvertRequest::simple("/a/x.pdf", "/a/x_png", "pdf", "png");
        req.options.pages = Some("1-2,4".into());
        req.options.dpi = Some(200);
        let Plan::Chain { steps, .. } = PdfToPpm.plan(Path::new("pdftoppm"), &req).unwrap() else {
            panic!()
        };
        assert_eq!(steps.len(), 2);
        let Step::Command(c) = &steps[1] else {
            panic!()
        };
        assert_eq!(
            c.args_lossy().join(" "),
            "-png -r 200 -f 4 -l 4 /a/x.pdf /a/x_png/x"
        );
    }
}
