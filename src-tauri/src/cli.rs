//! Wiersz poleceń: wywołania z menu Eksploratora (`--to mp4 plik`) i „Otwórz za pomocą”.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Otwórz okno (z plikami w kolejce, jeśli podano).
    Open,
    /// Skonwertuj bez otwierania okna.
    To(String),
    Preset(String),
    /// `pdf-compress`, `pdf-a`, `ocr`.
    Tool(String),
    /// Usuń menu Eksploratora i zakończ (dezinstalator).
    UnregisterShell,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cli {
    pub action: Action,
    pub files: Vec<PathBuf>,
}

impl Cli {
    /// Praca w tle (bez okna).
    pub fn headless(&self) -> bool {
        matches!(
            self.action,
            Action::To(_) | Action::Preset(_) | Action::Tool(_)
        ) && !self.files.is_empty()
    }
}

/// `args` bez nazwy programu.
pub fn parse(args: &[String]) -> Cli {
    let mut action = Action::Open;
    let mut files = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--to" => {
                if let Some(v) = it.next() {
                    action = Action::To(crate::formats::normalize_ext(v));
                }
            }
            "--preset" => {
                if let Some(v) = it.next() {
                    action = Action::Preset(v.clone());
                }
            }
            "--tool" => {
                if let Some(v) = it.next() {
                    action = Action::Tool(v.clone());
                }
            }
            "--unregister-shell" => action = Action::UnregisterShell,
            s if s.starts_with('-') => {}
            s => {
                let p = PathBuf::from(s);
                if p.is_file() {
                    files.push(p);
                }
            }
        }
    }
    Cli { action, files }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_explorer_calls() {
        let me = std::env::current_exe().unwrap().display().to_string();
        let c = parse(&["--to".into(), "MP4".into(), me.clone()]);
        assert_eq!(c.action, Action::To("mp4".into()));
        assert_eq!(c.files.len(), 1);
        assert!(c.headless());
        let c = parse(std::slice::from_ref(&me));
        assert_eq!(c.action, Action::Open);
        assert!(!c.headless());
        let c = parse(&[
            "--preset".into(),
            "faktury".into(),
            "/nie/ma/pliku.pdf".into(),
        ]);
        assert!(c.files.is_empty() && !c.headless());
        assert_eq!(
            parse(&["--unregister-shell".into()]).action,
            Action::UnregisterShell
        );
    }
}
