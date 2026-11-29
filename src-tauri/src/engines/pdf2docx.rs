//! PDF → Word: pdf2docx (z poprawkami Konvert, zob. `scripts/pdf2docx_konvert.py`).
//!
//! Odtwarza akapity, tabele, obrazy i układ kolumn jako edytowalny dokument.
//! Import PDF w LibreOffice daje tylko ramki rysunkowe, które w Wordzie
//! wyglądają jak puste strony, dlatego PDF → ODT/DOC idzie przez DOCX.
//! PDF → RTF nie jest oferowany: eksport RTF w LibreOffice gubi warstwy
//! (np. biały tekst na ciemnym pasku CV znika pod tłem).

use super::*;

static SETS: &[ConversionSet] = &[set(&["pdf"], &["docx", "odt", "doc"])];

pub struct Pdf2Docx;

impl Engine for Pdf2Docx {
    fn id(&self) -> &'static str {
        "pdf2docx"
    }
    fn name(&self) -> &'static str {
        "pdf2docx"
    }
    fn homepage(&self) -> &'static str {
        "https://github.com/ArtifexSoftware/pdf2docx"
    }
    fn detect(&self) -> Option<PathBuf> {
        find_program(
            &["pdf2docx/pdf2docx"],
            &["pdf2docx-konvert", "pdf2docx"],
            &[],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        SETS
    }
    fn score(&self, _from: &str, _to: &str) -> u8 {
        95
    }

    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        let temp = temp_dir_for(&req.job_id, "pdf2docx");
        let docx = temp.join("dokument.docx");
        let mut first = CommandPlan::new(program)
            .arg("convert")
            .arg(&req.input)
            .arg(&docx);
        first.prepare_dirs = vec![temp.clone()];

        if req.to == "docx" {
            first.post = PostStep::MoveFrom {
                produced: docx,
                target: req.output.clone(),
                temp_dir: temp,
            };
            return Ok(Plan::Command(first));
        }

        // ODT/DOC: DOCX z pdf2docx, potem LibreOffice
        let lo = super::libreoffice::LibreOffice;
        let soffice = lo.detect().ok_or_else(|| {
            anyhow::anyhow!("PDF → {} wymaga też LibreOffice", req.to.to_uppercase())
        })?;
        let second = ConvertRequest {
            job_id: format!("{}-2", req.job_id),
            input: docx,
            output: req.output.clone(),
            from: "docx".into(),
            to: req.to.clone(),
            quality: req.quality,
            options: req.options.clone(),
        };
        let Plan::Command(second) = lo.plan(&soffice, &second)? else {
            anyhow::bail!("nieoczekiwany plan LibreOffice");
        };
        Ok(Plan::Chain {
            steps: vec![first.into(), second.into()],
            temp_dir: temp,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(to: &str) -> ConvertRequest {
        ConvertRequest {
            job_id: "j1".into(),
            input: "/a/skan.pdf".into(),
            output: format!("/a/skan.{to}").into(),
            from: "pdf".into(),
            to: to.into(),
            quality: Quality::Medium,
            options: Default::default(),
        }
    }

    #[test]
    fn docx_is_single_step_via_temp() {
        let Plan::Command(p) = Pdf2Docx.plan(Path::new("pdf2docx"), &req("docx")).unwrap() else {
            panic!("oczekiwano jednego kroku")
        };
        assert_eq!(p.args_lossy()[0], "convert");
        assert!(
            matches!(p.post, PostStep::MoveFrom { ref target, .. } if target.ends_with("skan.docx"))
        );
    }
}
