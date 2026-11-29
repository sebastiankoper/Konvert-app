//! 7-Zip: archiwa (ZIP, 7Z, RAR, TAR). Konwersja = rozpakowanie do katalogu
//! tymczasowego i spakowanie od nowa w docelowym formacie.

use super::*;

const IN: &[&str] = &["zip", "7z", "rar", "tar"];
const OUT: &[&str] = &["zip", "7z", "tar"];

static SETS: &[ConversionSet] = &[set(IN, OUT)];

pub struct SevenZip;

impl Engine for SevenZip {
    fn id(&self) -> &'static str {
        "7zip"
    }
    fn name(&self) -> &'static str {
        "7-Zip"
    }
    fn homepage(&self) -> &'static str {
        "https://www.7-zip.org/"
    }
    fn detect(&self) -> Option<PathBuf> {
        find_program(
            &["7zip/7z"],
            &["7z", "7zz"],
            &[
                "%ProgramFiles%\\7-Zip\\7z.exe",
                "/opt/homebrew/bin/7zz",
                "/usr/local/bin/7zz",
            ],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        SETS
    }
    fn score(&self, _: &str, _: &str) -> u8 {
        90
    }

    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        let temp = temp_dir_for(&req.job_id, "archiwum");
        let unpacked = temp.join("pliki");
        let mut out_dir = std::ffi::OsString::from("-o");
        out_dir.push(&unpacked);
        // `-p` bez hasła: zaszyfrowane archiwum kończy się błędem zamiast czekać na hasło
        let mut extract = CommandPlan::new(program)
            .args(["x", "-y", "-p", "-bso0", "-bsp0"])
            .arg(out_dir)
            .arg(&req.input);
        extract.prepare_dirs = vec![unpacked.clone()];

        let mut pack = CommandPlan::new(program)
            .arg("a")
            .arg(format!("-t{}", req.to))
            .args(["-y", "-bso0", "-bsp0"]);
        match req.to.as_str() {
            "zip" => {
                // nazwy z polskimi znakami zapisane w UTF-8
                pack = pack
                    .arg(format!("-mx={}", req.quality.pick("3", "6", "9")))
                    .arg("-mcu=on");
            }
            "7z" => pack = pack.arg(format!("-mx={}", req.quality.pick("3", "6", "9"))),
            _ => {}
        }
        let mut pack = pack.arg(&req.output).arg(".");
        pack.cwd = Some(unpacked);

        Ok(Plan::Chain {
            steps: vec![extract.into(), pack.into()],
            temp_dir: temp,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rar_to_zip_unpacks_and_repacks() {
        let req = ConvertRequest::simple("/a/dok.rar", "/a/dok.zip", "rar", "zip");
        let Plan::Chain { steps, temp_dir } = SevenZip.plan(Path::new("7z"), &req).unwrap() else {
            panic!()
        };
        let (Step::Command(x), Step::Command(a)) = (&steps[0], &steps[1]) else {
            panic!()
        };
        assert_eq!(x.args_lossy()[0], "x");
        assert_eq!(x.args_lossy().last().unwrap(), "/a/dok.rar");
        let pa = a.args_lossy();
        assert_eq!(&pa[..2], &["a", "-tzip"]);
        assert!(pa.contains(&"-mcu=on".to_string()));
        assert_eq!(pa.last().unwrap(), ".");
        assert_eq!(a.cwd.as_deref(), Some(temp_dir.join("pliki").as_path()));
    }
}
