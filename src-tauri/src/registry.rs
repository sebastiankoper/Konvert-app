//! Rejestr formatów i silników: mapuje (wejście -> wyjście) na najlepszy silnik.

use crate::engines::{Engine, all_engines};
use crate::formats::{self, Category};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub available: bool,
    pub path: Option<String>,
    pub homepage: &'static str,
    pub conversion_count: usize,
    /// Program pochodzi z instalatora aplikacji (a nie z systemu).
    pub bundled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetOption {
    pub format: &'static str,
    pub label: &'static str,
    pub category: Category,
    pub engine_id: &'static str,
    pub engine_name: &'static str,
    /// `false`, gdy żaden silnik obsługujący tę konwersję nie jest zainstalowany.
    pub available: bool,
}

pub struct Registry {
    engines: Vec<Box<dyn Engine>>,
    detected: HashMap<&'static str, Option<PathBuf>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::with_engines(all_engines())
    }

    pub fn with_engines(engines: Vec<Box<dyn Engine>>) -> Self {
        let mut r = Self {
            engines,
            detected: HashMap::new(),
        };
        r.detect();
        r
    }

    /// Ponownie wyszukuje programy silników (np. po instalacji FFmpeg).
    pub fn detect(&mut self) {
        self.detected = self.engines.iter().map(|e| (e.id(), e.detect())).collect();
    }

    fn program(&self, id: &str) -> Option<&PathBuf> {
        self.detected.get(id).and_then(|p| p.as_ref())
    }

    /// Ścieżka programu silnika o danym identyfikatorze (jeśli wykryty).
    pub fn program_path(&self, id: &str) -> Option<PathBuf> {
        self.program(id).cloned()
    }

    pub fn engine_statuses(&self) -> Vec<EngineStatus> {
        self.engines
            .iter()
            .map(|e| {
                let path = self.program(e.id());
                EngineStatus {
                    id: e.id(),
                    name: e.name(),
                    available: path.is_some(),
                    path: path.map(|p| p.display().to_string()),
                    homepage: e.homepage(),
                    conversion_count: pairs_of(e.as_ref()).len(),
                    bundled: path.is_some_and(|p| crate::engines::is_bundled(p)),
                }
            })
            .collect()
    }

    /// Najlepszy silnik dla pary, z preferencją dla zainstalowanych.
    /// Zwraca (silnik, ścieżka programu jeśli dostępny).
    pub fn resolve(&self, from: &str, to: &str) -> Option<(&dyn Engine, Option<&PathBuf>)> {
        self.engines
            .iter()
            .filter(|e| e.supports(from, to))
            .map(|e| (e.as_ref(), self.program(e.id())))
            .max_by_key(|(e, p)| (p.is_some(), e.score(from, to)))
    }

    /// Wszystkie formaty docelowe dla danego formatu wejściowego.
    pub fn targets_for(&self, from: &str) -> Vec<TargetOption> {
        let mut out: Vec<TargetOption> = formats::FORMATS
            .iter()
            .filter_map(|f| {
                let (engine, program) = self.resolve(from, f.ext)?;
                Some(TargetOption {
                    format: f.ext,
                    label: f.label,
                    category: f.category,
                    engine_id: engine.id(),
                    engine_name: engine.name(),
                    available: program.is_some(),
                })
            })
            .collect();
        // Najpierw dostępne, potem kolejność z katalogu formatów.
        out.sort_by_key(|t| !t.available);
        out
    }

    /// Wszystkie obsługiwane pary (bez względu na instalację), pogrupowane po wejściu.
    pub fn all_pairs(&self) -> BTreeMap<&'static str, Vec<&'static str>> {
        let mut m: BTreeMap<&'static str, Vec<&'static str>> = BTreeMap::new();
        for e in &self.engines {
            for (a, b) in pairs_of(e.as_ref()) {
                let v = m.entry(a).or_default();
                if !v.contains(&b) {
                    v.push(b);
                }
            }
        }
        m
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

fn pairs_of(e: &dyn Engine) -> Vec<(&'static str, &'static str)> {
    let mut v = Vec::new();
    for s in e.conversions() {
        for a in s.inputs {
            for b in s.outputs {
                if a != b && e.supports(a, b) && !v.contains(&(*a, *b)) {
                    v.push((*a, *b));
                }
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::*;

    /// Silnik testowy udający brak lub obecność programu.
    struct Fake {
        id: &'static str,
        installed: bool,
        score: u8,
    }
    static FAKE_SETS: &[ConversionSet] = &[set(&["docx"], &["pdf", "md"])];
    impl Engine for Fake {
        fn id(&self) -> &'static str {
            self.id
        }
        fn name(&self) -> &'static str {
            self.id
        }
        fn homepage(&self) -> &'static str {
            ""
        }
        fn detect(&self) -> Option<PathBuf> {
            self.installed.then(|| PathBuf::from("/bin/true"))
        }
        fn conversions(&self) -> &'static [ConversionSet] {
            FAKE_SETS
        }
        fn score(&self, _: &str, _: &str) -> u8 {
            self.score
        }
        fn plan(&self, _: &std::path::Path, _: &ConvertRequest) -> anyhow::Result<Plan> {
            unreachable!()
        }
    }

    #[test]
    fn prefers_installed_engine_over_higher_score() {
        let r = Registry::with_engines(vec![
            Box::new(Fake {
                id: "best-missing",
                installed: false,
                score: 99,
            }),
            Box::new(Fake {
                id: "ok-installed",
                installed: true,
                score: 10,
            }),
        ]);
        let (e, p) = r.resolve("docx", "pdf").unwrap();
        assert_eq!(e.id(), "ok-installed");
        assert!(p.is_some());
    }

    #[test]
    fn prefers_higher_score_among_installed() {
        let r = Registry::with_engines(vec![
            Box::new(Fake {
                id: "low",
                installed: true,
                score: 10,
            }),
            Box::new(Fake {
                id: "high",
                installed: true,
                score: 90,
            }),
        ]);
        assert_eq!(r.resolve("docx", "md").unwrap().0.id(), "high");
        assert!(r.resolve("docx", "docx").is_none());
        assert!(r.resolve("pdf", "docx").is_none());
    }

    #[test]
    fn unavailable_targets_are_listed_last() {
        let r = Registry::with_engines(vec![Box::new(Fake {
            id: "x",
            installed: false,
            score: 1,
        })]);
        let t = r.targets_for("docx");
        assert_eq!(t.len(), 2);
        assert!(t.iter().all(|t| !t.available));
    }

    #[test]
    fn real_registry_has_hundreds_of_pairs() {
        let r = Registry::new();
        let total: usize = r.all_pairs().values().map(Vec::len).sum();
        eprintln!("łącznie par: {total}");
        assert!(total > 300, "tylko {total} par");
        // kilka kluczowych konwersji
        for (a, b) in [
            ("png", "jpg"),
            ("wav", "mp3"),
            ("mp4", "gif"),
            ("docx", "pdf"),
            ("md", "docx"),
            ("json", "yaml"),
            ("pdf", "png"),
            ("epub", "mobi"),
        ] {
            assert!(r.resolve(a, b).is_some(), "{a} -> {b}");
        }
    }
}
