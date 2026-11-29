//! Kolejka zadań konwersji: równoległość, zdarzenia postępu, anulowanie.

use crate::engines::tools::{self, Tool};
use crate::engines::{ConvertRequest, Options, Plan, Quality, Step, poppler, temp_dir_for};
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
    #[serde(default)]
    pub options: Options,
}

/// Zadanie narzędzia (PDF, OCR) w tej samej kolejce co konwersje.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolJob {
    pub id: String,
    pub tool: Tool,
    pub output_dir: Option<PathBuf>,
}

enum Work {
    Convert(JobRequest),
    Tool(ToolJob),
}

/// Gotowe do uruchomienia: nazwa silnika, plan, ścieżka wyniku.
struct Prepared {
    engine_name: &'static str,
    plan: Plan,
    output: PathBuf,
    input: PathBuf,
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
        self.submit_work(job.id.clone(), Work::Convert(job), emit);
    }

    pub fn submit_tool(self: &Arc<Self>, job: ToolJob, emit: Emit) {
        self.submit_work(job.id.clone(), Work::Tool(job), emit);
    }

    /// Liczba zadań w kolejce lub w trakcie.
    pub fn pending(&self) -> usize {
        self.cancels.lock().unwrap().len()
    }

    fn submit_work(self: &Arc<Self>, id: String, work: Work, emit: Emit) {
        let (tx, rx) = watch::channel(false);
        self.cancels.lock().unwrap().insert(id.clone(), tx);
        emit(update(&id, JobStatus::Queued, Some(0.0)));
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = me.execute(&id, work, emit.clone(), rx).await;
            me.cancels.lock().unwrap().remove(&id);
            match result {
                Ok(Some(u)) => emit(u),
                Ok(None) => emit(update(&id, JobStatus::Cancelled, None)),
                Err(e) => emit(JobUpdate {
                    error: Some(friendly_error(&format!("{e:#}"))),
                    ..update(&id, JobStatus::Error, None)
                }),
            }
        });
    }

    async fn execute(
        &self,
        id: &str,
        work: Work,
        emit: Emit,
        mut cancel: watch::Receiver<bool>,
    ) -> anyhow::Result<Option<JobUpdate>> {
        let _permit = tokio::select! {
            p = self.limit.clone().acquire_owned() => p?,
            _ = cancel.wait_for(|c| *c) => return Ok(None),
        };

        let Prepared {
            engine_name,
            plan,
            output,
            input,
        } = match &work {
            Work::Convert(job) => self.prepare_convert(job)?,
            Work::Tool(job) => self.prepare_tool(job)?,
        };

        if let Some(dir) = output.parent() {
            std::fs::create_dir_all(dir)?;
        }

        emit(JobUpdate {
            engine: Some(engine_name.to_string()),
            ..update(id, JobStatus::Running, None)
        });

        let progress_emit = emit.clone();
        let pid = id.to_string();
        let on_progress: runner::ProgressFn = Arc::new(move |p| {
            progress_emit(JobUpdate {
                engine: Some(engine_name.to_string()),
                ..update(&pid, JobStatus::Running, Some(p))
            });
        });

        let result = runner::run(plan, on_progress, cancel).await;
        let outcome = match result {
            Ok(o) => o,
            Err(e) => {
                remove_partial(&output, &input);
                return Err(e);
            }
        };
        if outcome == Outcome::Cancelled {
            remove_partial(&output, &input);
            return Ok(None);
        }
        if !output.exists() {
            anyhow::bail!("{engine_name}: nie powstał plik wynikowy");
        }
        Ok(Some(JobUpdate {
            output: Some(output.display().to_string()),
            engine: Some(engine_name.to_string()),
            ..update(id, JobStatus::Done, Some(1.0))
        }))
    }

    fn prepare_convert(&self, job: &JobRequest) -> anyhow::Result<Prepared> {
        let from = formats::ext_of(&job.input);
        let to = formats::normalize_ext(&job.to);
        if !job.input.is_file() {
            anyhow::bail!("plik nie istnieje: {}", job.input.display());
        }
        let out_dir = job
            .output_dir
            .clone()
            .or_else(|| job.input.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let reg = self.registry.read().unwrap();
        let post = to == "pdf" && job.options.needs_pdf_post();
        let gs = || {
            reg.program_path("ghostscript").ok_or_else(|| {
                anyhow::anyhow!("PDF/A i zmniejszanie PDF wymagają programu Ghostscript")
            })
        };

        // PDF → PDF: sama obróbka (PDF/A, rozmiar, szarość)
        if from == "pdf" && to == "pdf" {
            if !post {
                anyhow::bail!("wybierz PDF/A, docelowy rozmiar albo odcienie szarości");
            }
            let gs = gs()?;
            let output = unique_output(&job.input, &out_dir, "pdf", false);
            let temp = temp_dir_for(&job.id, "pdf");
            let (input, out, opts) = (job.input.clone(), output.clone(), job.options.clone());
            let plan = Plan::Native(Box::new(move || {
                std::fs::create_dir_all(&temp)?;
                let raw = temp.join("wejscie.pdf");
                std::fs::copy(&input, &raw)?;
                let r = tools::pdf_post(&gs, &raw, &out, &opts, &temp);
                let _ = std::fs::remove_dir_all(&temp);
                r
            }));
            return Ok(Prepared {
                engine_name: "Ghostscript",
                plan,
                output,
                input: job.input.clone(),
            });
        }

        let (engine, program) = reg
            .resolve(&from, &to)
            .ok_or_else(|| anyhow::anyhow!("brak silnika dla konwersji {from} -> {to}"))?;
        let program = program.ok_or_else(|| {
            anyhow::anyhow!(
                "ta konwersja wymaga programu {} (nie znaleziono go w systemie)",
                engine.name()
            )
        })?;
        let output = unique_output(
            &job.input,
            &out_dir,
            &to,
            poppler::produces_directory(engine.id(), &from, &to),
        );
        let post_gs = if post { Some(gs()?) } else { None };
        let post_temp = temp_dir_for(&job.id, "pdfpost");
        let engine_output = if post {
            post_temp.join("surowy.pdf")
        } else {
            output.clone()
        };
        let req = ConvertRequest {
            job_id: job.id.clone(),
            input: job.input.clone(),
            output: engine_output.clone(),
            from: from.clone(),
            to: to.clone(),
            quality: job.quality,
            options: job.options.clone(),
        };
        let mut plan = engine.plan(program, &req)?;
        if let Some(gs) = post_gs {
            std::fs::create_dir_all(&post_temp)?;
            let (mut steps, temp) = plan.into_steps();
            let (out, opts) = (output.clone(), job.options.clone());
            steps.push(Step::Native(Box::new(move || {
                let r = tools::pdf_post(&gs, &engine_output, &out, &opts, &post_temp);
                let _ = std::fs::remove_dir_all(&post_temp);
                r
            })));
            plan = Plan::Chain {
                steps,
                temp_dir: temp.unwrap_or_else(|| temp_dir_for(&job.id, "pusty")),
            };
        }
        Ok(Prepared {
            engine_name: engine.name(),
            plan,
            output,
            input: job.input.clone(),
        })
    }

    fn prepare_tool(&self, job: &ToolJob) -> anyhow::Result<Prepared> {
        for i in job.tool.inputs() {
            if !i.is_file() {
                anyhow::bail!("plik nie istnieje: {}", i.display());
            }
        }
        let first = job
            .tool
            .first_input()
            .ok_or_else(|| anyhow::anyhow!("nie wybrano plików"))?
            .to_path_buf();
        let out_dir = job
            .output_dir
            .clone()
            .or_else(|| first.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let (suffix, ext) = job.tool.output_name();
        let output = unique_named(&first, &out_dir, suffix, ext);
        let reg = self.registry.read().unwrap();
        let progs = tools::Programs {
            qpdf: reg.program_path("qpdf"),
            gs: reg.program_path("ghostscript"),
            tesseract: reg.program_path("tesseract"),
            pdftoppm: reg.program_path("pdftoppm"),
            magick: reg.program_path("imagemagick"),
            pandoc: reg.program_path("pandoc"),
        };
        let plan = tools::plan_tool(&job.tool, &output, &job.id, &progs)?;
        Ok(Prepared {
            engine_name: job.tool.label(),
            plan,
            output,
            input: first,
        })
    }
}

/// Komunikaty programów przetłumaczone na zrozumiałe zdania.
pub fn friendly_error(msg: &str) -> String {
    let low = msg.to_lowercase();
    if low.contains("wrong password") || low.contains("can not open encrypted archive") {
        return "plik jest zabezpieczony hasłem albo hasło jest błędne".into();
    }
    if low.contains("invalid password") {
        return "błędne hasło do pliku PDF".into();
    }
    if low.contains("no space left on device") {
        return "brak miejsca na dysku".into();
    }
    msg.to_string()
}

/// `umowa-połączony.pdf`, `umowa-połączony (1).pdf`; dla katalogu `umowa_części`.
pub fn unique_named(input: &Path, out_dir: &Path, suffix: &str, ext: Option<&str>) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "plik".into());
    let make = |n: u32| {
        let num = if n == 0 {
            String::new()
        } else {
            format!(" ({n})")
        };
        match ext {
            Some(e) => out_dir.join(format!("{stem}-{suffix}{num}.{e}")),
            None => out_dir.join(format!("{stem}_{suffix}{num}")),
        }
    };
    (0..)
        .map(make)
        .find(|p| !p.exists())
        .expect("nieskończony iterator")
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
