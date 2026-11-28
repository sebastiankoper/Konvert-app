//! Kolejka zadań konwersji: równoległość, zdarzenia postępu, anulowanie.

use crate::engines::{ConvertRequest, Quality, poppler};
use crate::formats;
use crate::registry::Registry;
use crate::runner::{self, Outcome};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::{Semaphore, watch};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRequest {
    pub id: String,
    pub input: PathBuf,
    pub to: String,
    #[serde(default)]
    pub quality: Quality,
    /// Katalog wynikowy; domyślnie katalog pliku źródłowego.
    pub output_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Error,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobUpdate {
    pub id: String,
    pub status: JobStatus,
    /// 0.0–1.0; `None` = nieokreślony.
    pub progress: Option<f32>,
    pub output: Option<String>,
    pub error: Option<String>,
    pub engine: Option<String>,
}

pub type Emit = Arc<dyn Fn(JobUpdate) + Send + Sync>;

pub struct JobManager {
    pub registry: Arc<RwLock<Registry>>,
    cancels: Mutex<HashMap<String, watch::Sender<bool>>>,
    limit: Arc<Semaphore>,
}

impl JobManager {
    pub fn new(registry: Registry) -> Self {
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        Self {
            registry: Arc::new(RwLock::new(registry)),
            cancels: Mutex::new(HashMap::new()),
            limit: Arc::new(Semaphore::new((cpus / 2).clamp(1, 4))),
        }
    }

    pub fn cancel(&self, id: &str) -> bool {
        match self.cancels.lock().unwrap().get(id) {
            Some(tx) => tx.send(true).is_ok(),
            None => false,
        }
    }

    /// Dodaje zadanie do kolejki i od razu wraca; postęp przychodzi przez `emit`.
    pub fn submit(self: &Arc<Self>, job: JobRequest, emit: Emit) {
        let (tx, rx) = watch::channel(false);
        self.cancels.lock().unwrap().insert(job.id.clone(), tx);
        emit(update(&job.id, JobStatus::Queued, Some(0.0)));
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let id = job.id.clone();
            let result = me.execute(job, emit.clone(), rx).await;
            me.cancels.lock().unwrap().remove(&id);
            match result {
                Ok(Some(u)) => emit(u),
                Ok(None) => emit(update(&id, JobStatus::Cancelled, None)),
                Err(e) => emit(JobUpdate {
                    error: Some(format!("{e:#}")),
                    ..update(&id, JobStatus::Error, None)
                }),
            }
        });
    }

    async fn execute(
        &self,
        job: JobRequest,
        emit: Emit,
        mut cancel: watch::Receiver<bool>,
    ) -> anyhow::Result<Option<JobUpdate>> {
        let _permit = tokio::select! {
            p = self.limit.clone().acquire_owned() => p?,
            _ = cancel.wait_for(|c| *c) => return Ok(None),
        };

        let from = formats::ext_of(&job.input);
        let to = formats::normalize_ext(&job.to);
        if !job.input.is_file() {
            anyhow::bail!("plik nie istnieje: {}", job.input.display());
        }

        let (engine_id, engine_name, plan, output) = {
            let reg = self.registry.read().unwrap();
            let (engine, program) = reg
                .resolve(&from, &to)
                .ok_or_else(|| anyhow::anyhow!("brak silnika dla konwersji {from} -> {to}"))?;
            let program = program.ok_or_else(|| {
                anyhow::anyhow!(
                    "ta konwersja wymaga programu {} (nie znaleziono go w systemie)",
                    engine.name()
                )
            })?;
            let out_dir = job
                .output_dir
                .clone()
                .or_else(|| job.input.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| PathBuf::from("."));
            let output = unique_output(
                &job.input,
                &out_dir,
                &to,
                poppler::produces_directory(engine.id()),
            );
            let req = ConvertRequest {
                job_id: job.id.clone(),
                input: job.input.clone(),
                output: output.clone(),
                from: from.clone(),
                to: to.clone(),
                quality: job.quality,
            };
            (
                engine.id(),
                engine.name(),
                engine.plan(program, &req)?,
                output,
            )
        };

        if let Some(dir) = output.parent() {
            std::fs::create_dir_all(dir)?;
        }

        emit(JobUpdate {
            engine: Some(engine_name.to_string()),
            ..update(&job.id, JobStatus::Running, None)
        });

        let progress_emit = emit.clone();
        let id = job.id.clone();
        let on_progress: runner::ProgressFn = Arc::new(move |p| {
            progress_emit(JobUpdate {
                engine: Some(engine_name.to_string()),
                ..update(&id, JobStatus::Running, Some(p))
            });
        });

        let result = runner::run(plan, on_progress, cancel).await;
        let outcome = match result {
            Ok(o) => o,
            Err(e) => {
                remove_partial(&output, &job.input);
                return Err(e);
            }
        };
        if outcome == Outcome::Cancelled {
            remove_partial(&output, &job.input);
            return Ok(None);
        }
        if !output.exists() {
            anyhow::bail!("{engine_id}: nie powstał plik wynikowy");
        }
        Ok(Some(JobUpdate {
            output: Some(output.display().to_string()),
            engine: Some(engine_name.to_string()),
            ..update(&job.id, JobStatus::Done, Some(1.0))
        }))
    }
}

fn update(id: &str, status: JobStatus, progress: Option<f32>) -> JobUpdate {
    JobUpdate {
        id: id.to_string(),
        status,
        progress,
        output: None,
        error: None,
        engine: None,
    }
}

fn remove_partial(output: &Path, input: &Path) {
    if output == input {
        return;
    }
    if output.is_dir() {
        let _ = std::fs::remove_dir_all(output);
    } else {
        let _ = std::fs::remove_file(output);
    }
}

/// `raport.pdf`, a gdy zajęte: `raport (1).pdf`, `raport (2).pdf`, ...
/// Dla wyników wieloplikowych: katalog `raport_strony`.
pub fn unique_output(input: &Path, out_dir: &Path, to: &str, directory: bool) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "plik".into());
    let make = |n: u32| {
        let suffix = if n == 0 {
            String::new()
        } else {
            format!(" ({n})")
        };
        if directory {
            out_dir.join(format!("{stem}_{to}{suffix}"))
        } else {
            out_dir.join(format!("{stem}{suffix}.{to}"))
        }
    };
    (0..)
        .map(make)
        .find(|p| !p.exists() && p != input)
        .expect("nieskończony iterator")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_output_skips_existing() {
        let dir = std::env::temp_dir().join(format!("konvert-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("zdjecie.png");
        std::fs::write(&input, b"x").unwrap();
        assert_eq!(
            unique_output(&input, &dir, "jpg", false),
            dir.join("zdjecie.jpg")
        );
        std::fs::write(dir.join("zdjecie.jpg"), b"x").unwrap();
        assert_eq!(
            unique_output(&input, &dir, "jpg", false),
            dir.join("zdjecie (1).jpg")
        );
        assert_eq!(
            unique_output(&input, &dir, "png", true),
            dir.join("zdjecie_png")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
