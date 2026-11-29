//! Wykonywanie planów konwersji: uruchamianie procesów, postęp, anulowanie.

use crate::engines::{CommandPlan, NativeFn, Plan, PostStep, ProgressKind, Step, ffmpeg};
use anyhow::{Context, anyhow, bail};
use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;

/// Postęp w zakresie 0.0–1.0.
pub type ProgressFn = Arc<dyn Fn(f32) + Send + Sync>;

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done,
    Cancelled,
}

pub async fn run(
    plan: Plan,
    on_progress: ProgressFn,
    mut cancel: watch::Receiver<bool>,
) -> anyhow::Result<Outcome> {
    match plan {
        Plan::Native(f) => {
            if run_native(f, &mut cancel).await? == Outcome::Cancelled {
                return Ok(Outcome::Cancelled);
            }
            on_progress(1.0);
            Ok(Outcome::Done)
        }
        Plan::Command(p) => run_command(p, on_progress, cancel).await,
        Plan::Chain { steps, temp_dir } => {
            let r = run_chain(steps, on_progress, cancel).await;
            let _ = std::fs::remove_dir_all(&temp_dir);
            r
        }
    }
}

async fn run_native(f: NativeFn, cancel: &mut watch::Receiver<bool>) -> anyhow::Result<Outcome> {
    let task = tokio::task::spawn_blocking(f);
    tokio::select! {
        r = task => { r.map_err(|e| anyhow!("błąd wątku: {e}"))??; }
        _ = wait_cancel(cancel) => return Ok(Outcome::Cancelled),
    }
    Ok(Outcome::Done)
}

async fn run_chain(
    steps: Vec<Step>,
    on_progress: ProgressFn,
    mut cancel: watch::Receiver<bool>,
) -> anyhow::Result<Outcome> {
    let n = steps.len().max(1) as f32;
    for (i, step) in steps.into_iter().enumerate() {
        let outer = on_progress.clone();
        let scaled: ProgressFn = Arc::new(move |p| outer((i as f32 + p) / n));
        let outcome = match step {
            Step::Command(c) => run_command(c, scaled, cancel.clone()).await?,
            Step::Native(f) => {
                let o = run_native(f, &mut cancel).await?;
                scaled(1.0);
                o
            }
        };
        if outcome == Outcome::Cancelled {
            return Ok(Outcome::Cancelled);
        }
    }
    Ok(Outcome::Done)
}

async fn wait_cancel(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow() {
            return;
        }
        if rx.changed().await.is_err() {
            // nadawca zniknął – nigdy nie anulujemy
            std::future::pending::<()>().await;
        }
    }
}

async fn run_command(
    mut p: CommandPlan,
    on_progress: ProgressFn,
    cancel: watch::Receiver<bool>,
) -> anyhow::Result<Outcome> {
    loop {
        match run_once(&p, on_progress.clone(), cancel.clone()).await? {
            Attempt::Finished(o) => return Ok(o),
            Attempt::TimedOut(secs) if p.retries > 0 => {
                p.retries -= 1;
                eprintln!(
                    "{} nie odpowiada od {secs} s, ponawiam",
                    p.program.display()
                );
            }
            Attempt::TimedOut(secs) => {
                bail!("program nie zakończył pracy w ciągu {secs} s i został zatrzymany")
            }
        }
    }
}

enum Attempt {
    Finished(Outcome),
    TimedOut(u64),
}

async fn run_once(
    p: &CommandPlan,
    on_progress: ProgressFn,
    mut cancel: watch::Receiver<bool>,
) -> anyhow::Result<Attempt> {
    for d in &p.prepare_dirs {
        std::fs::create_dir_all(d)
            .with_context(|| format!("nie można utworzyć {}", d.display()))?;
    }

    let mut cmd = Command::new(&p.program);
    cmd.args(&p.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = &p.cwd {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW – bez migającego okna konsoli
        cmd.creation_flags(0x0800_0000);
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("nie można uruchomić {}", p.program.display()))?;

    let known = match p.progress {
        ProgressKind::FfmpegFor(d) => Some(d),
        _ => None,
    };
    let duration: Arc<Mutex<Option<f64>>> = Arc::new(Mutex::new(known));
    let tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));

    // stderr: ostatnie linie do komunikatu błędu + czas trwania dla FFmpeg
    let stderr = child.stderr.take().unwrap();
    let stderr_task = {
        let duration = duration.clone();
        let tail = tail.clone();
        let is_ffmpeg = p.progress.is_ffmpeg();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if is_ffmpeg {
                    let mut d = duration.lock().unwrap();
                    if d.is_none() {
                        *d = ffmpeg::parse_duration_line(&line);
                    }
                }
                let mut t = tail.lock().unwrap();
                t.push_back(line);
                if t.len() > 15 {
                    t.pop_front();
                }
            }
        })
    };

    let stdout = child.stdout.take().unwrap();
    let stdout_task = {
        let duration = duration.clone();
        let progress = p.progress.clone();
        let on_progress = on_progress.clone();
        let tail = tail.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                match progress {
                    ProgressKind::Ffmpeg | ProgressKind::FfmpegFor(_) => {
                        if let (Some(t), Some(d)) = (
                            ffmpeg::parse_progress_line(&line),
                            *duration.lock().unwrap(),
                        ) && d > 0.0
                        {
                            on_progress(((t / d) as f32).clamp(0.0, 0.99));
                        }
                    }
                    ProgressKind::None => {
                        let mut t = tail.lock().unwrap();
                        t.push_back(line);
                        if t.len() > 15 {
                            t.pop_front();
                        }
                    }
                }
            }
        })
    };

    let limit = async {
        match p.timeout_secs {
            Some(s) => tokio::time::sleep(std::time::Duration::from_secs(s)).await,
            None => std::future::pending::<()>().await,
        }
    };
    let status = tokio::select! {
        s = child.wait() => s?,
        _ = wait_cancel(&mut cancel) => {
            let _ = child.kill().await;
            cleanup(&p.post);
            return Ok(Attempt::Finished(Outcome::Cancelled));
        }
        _ = limit => {
            let _ = child.kill().await;
            cleanup(&p.post);
            return Ok(Attempt::TimedOut(p.timeout_secs.unwrap_or(0)));
        }
    };
    let _ = stdout_task.await;
    let _ = stderr_task.await;

    if !status.success() {
        cleanup(&p.post);
        let t = tail.lock().unwrap();
        let msg: Vec<&str> = t
            .iter()
            .map(String::as_str)
            .filter(|l| !l.trim().is_empty())
            .collect();
        let msg = msg[msg.len().saturating_sub(6)..].join("\n");
        bail!(
            "program zakończył się błędem ({}){}",
            status,
            if msg.is_empty() {
                String::new()
            } else {
                format!(":\n{msg}")
            }
        );
    }

    finish(&p.post)?;
    on_progress(1.0);
    Ok(Attempt::Finished(Outcome::Done))
}

/// Przenosi wynik z katalogu tymczasowego pod docelową ścieżkę.
fn finish(post: &PostStep) -> anyhow::Result<()> {
    if let PostStep::MoveFrom {
        produced, target, ..
    } = post
    {
        // LibreOffice potrafi zakończyć się kodem 0 bez utworzenia pliku.
        if !produced.exists() {
            cleanup(post);
            bail!("program nie utworzył pliku wynikowego");
        }
        if std::fs::rename(produced, target).is_err() {
            // inny dysk – kopiuj
            let r = std::fs::copy(produced, target)
                .with_context(|| format!("nie można zapisać {}", target.display()));
            if r.is_err() {
                cleanup(post);
            }
            r?;
        }
        cleanup(post);
    }
    Ok(())
}

fn cleanup(post: &PostStep) {
    if let PostStep::MoveFrom { temp_dir, .. } = post {
        let _ = std::fs::remove_dir_all(temp_dir);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hung_program_is_killed_and_retried() {
        let mut p = CommandPlan::new(std::path::Path::new("sleep")).arg("30");
        p.timeout_secs = Some(1);
        p.retries = 1;
        let (_tx, rx) = watch::channel(false);
        let start = std::time::Instant::now();
        let err = run(Plan::Command(p), Arc::new(|_| {}), rx)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("nie zakończył pracy"), "{err}");
        let secs = start.elapsed().as_secs_f64();
        assert!(
            (1.9..10.0).contains(&secs),
            "dwie próby po 1 s, było {secs}"
        );
    }
}
