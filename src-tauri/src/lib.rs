//! Konvert – desktopowy konwerter plików.

pub mod engines;
pub mod formats;
pub mod jobs;
pub mod registry;
pub mod runner;

use jobs::{JobManager, JobRequest, JobUpdate};
use registry::{EngineStatus, Registry, TargetOption};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileInfo {
    path: String,
    name: String,
    ext: String,
    size: u64,
    category: Option<formats::Category>,
    targets: Vec<TargetOption>,
}

#[tauri::command]
fn list_engines(state: State<'_, Arc<JobManager>>) -> Vec<EngineStatus> {
    state.registry.read().unwrap().engine_statuses()
}

#[tauri::command]
fn redetect_engines(state: State<'_, Arc<JobManager>>) -> Vec<EngineStatus> {
    let mut reg = state.registry.write().unwrap();
    reg.detect();
    reg.engine_statuses()
}

#[tauri::command]
fn inspect_files(state: State<'_, Arc<JobManager>>, paths: Vec<String>) -> Vec<FileInfo> {
    let reg = state.registry.read().unwrap();
    paths
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .map(|p| {
            let ext = formats::ext_of(&p);
            FileInfo {
                name: p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                size: std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0),
                category: formats::info(&ext).map(|f| f.category),
                targets: reg.targets_for(&ext),
                path: p.display().to_string(),
                ext,
            }
        })
        .collect()
}

#[tauri::command]
fn start_jobs(app: AppHandle, state: State<'_, Arc<JobManager>>, jobs: Vec<JobRequest>) {
    for job in jobs {
        let app = app.clone();
        let emit: jobs::Emit = Arc::new(move |u: JobUpdate| {
            let _ = app.emit("job-update", u);
        });
        state.inner().submit(job, emit);
    }
}

/// Pliki podane w wierszu poleceń (np. „Otwórz za pomocą → Konvert”).
#[tauri::command]
fn initial_files() -> Vec<String> {
    std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-') && std::path::Path::new(a).is_file())
        .collect()
}

#[tauri::command]
fn cancel_job(state: State<'_, Arc<JobManager>>, id: String) -> bool {
    state.cancel(&id)
}

/// Katalogi, w których szukamy silników dołączonych do aplikacji.
fn bundled_roots(app: &tauri::App) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(dir) = std::env::var("KONVERT_ENGINES_DIR") {
        roots.push(PathBuf::from(dir));
    }
    if let Ok(res) = app.path().resource_dir() {
        roots.push(res.join("engines"));
    }
    // wersja przenośna: katalog `engines` obok pliku wykonywalnego
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
    {
        roots.push(dir.join("engines"));
    }
    if cfg!(debug_assertions) {
        roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("engines"));
    }
    roots
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;
            engines::set_bundled_roots(bundled_roots(app));
            app.manage(Arc::new(JobManager::new(Registry::new())));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_engines,
            redetect_engines,
            inspect_files,
            start_jobs,
            cancel_job,
            initial_files
        ])
        .run(tauri::generate_context!())
        .expect("błąd podczas uruchamiania aplikacji");
}
