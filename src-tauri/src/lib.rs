//! Konvert – desktopowy konwerter plików.

pub mod cli;
pub mod engines;
pub mod formats;
pub mod jobs;
pub mod previews;
pub mod registry;
pub mod runner;
pub mod settings;
pub mod shell_menu;

use engines::tools::{PdfPage, Tool};
use engines::{Options, Quality};
use jobs::{JobManager, JobRequest, JobStatus, JobUpdate, ToolJob};
use registry::{EngineStatus, Registry, TargetOption};
use serde::Serialize;
use settings::{Preset, Settings, Store};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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

/// Pliki czekające na przejęcie przez okno (z wiersza poleceń, z drugiej instancji).
#[derive(Default)]
struct PendingFiles(Mutex<Vec<String>>);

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

fn file_info(reg: &Registry, p: PathBuf) -> FileInfo {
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
}

#[tauri::command]
fn inspect_files(state: State<'_, Arc<JobManager>>, paths: Vec<String>) -> Vec<FileInfo> {
    let reg = state.registry.read().unwrap();
    paths
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .map(|p| file_info(&reg, p))
        .collect()
}

fn emitter(app: &AppHandle) -> jobs::Emit {
    let app = app.clone();
    Arc::new(move |u: JobUpdate| {
        let _ = app.emit("job-update", u);
    })
}

#[tauri::command]
fn start_jobs(app: AppHandle, state: State<'_, Arc<JobManager>>, jobs: Vec<JobRequest>) {
    for job in jobs {
        state.inner().submit(job, emitter(&app));
    }
}

#[tauri::command]
fn start_tools(app: AppHandle, state: State<'_, Arc<JobManager>>, jobs: Vec<ToolJob>) {
    for job in jobs {
        state.inner().submit_tool(job, emitter(&app));
    }
}

/// Pliki podane przy uruchomieniu lub przekazane z kolejnego uruchomienia.
#[tauri::command]
fn take_pending_files(pending: State<'_, PendingFiles>) -> Vec<String> {
    std::mem::take(&mut *pending.0.lock().unwrap())
}

#[tauri::command]
fn cancel_job(state: State<'_, Arc<JobManager>>, id: String) -> bool {
    state.cancel(&id)
}

#[tauri::command]
fn get_settings(store: State<'_, Store>) -> Settings {
    store.settings()
}

#[tauri::command]
fn set_settings(app: AppHandle, store: State<'_, Store>, settings: Settings) -> Result<(), String> {
    let old = store.settings();
    store.save_settings(&settings).map_err(|e| e.to_string())?;
    if old.explorer_menu != settings.explorer_menu || old.language != settings.language {
        apply_shell_menu(&app);
    }
    Ok(())
}

#[tauri::command]
fn get_presets(store: State<'_, Store>) -> Vec<Preset> {
    store.presets()
}

#[tauri::command]
fn default_presets() -> Vec<Preset> {
    settings::builtin_presets()
}

#[tauri::command]
fn save_presets(app: AppHandle, store: State<'_, Store>, presets: Vec<Preset>) -> Result<(), String> {
    store.save_presets(&presets).map_err(|e| e.to_string())?;
    apply_shell_menu(&app);
    Ok(())
}

fn program(state: &JobManager, id: &str) -> Result<PathBuf, String> {
    state
        .registry
        .read()
        .unwrap()
        .program_path(id)
        .ok_or_else(|| format!("brak programu {id}"))
}

static PREVIEW_ID: AtomicUsize = AtomicUsize::new(0);
fn preview_id() -> String {
    format!("podglad-{}", PREVIEW_ID.fetch_add(1, Ordering::Relaxed))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| jobs::friendly_error(&format!("{e:#}")))
}

#[tauri::command]
async fn pdf_thumbnails(state: State<'_, Arc<JobManager>>, path: String) -> Result<Vec<String>, String> {
    let ppm = program(&state, "pdftoppm")?;
    blocking(move || previews::pdf_thumbnails(&ppm, &PathBuf::from(path), &preview_id())).await
}

#[tauri::command]
async fn image_thumbnails(
    state: State<'_, Arc<JobManager>>,
    paths: Vec<String>,
    size: Option<u32>,
) -> Result<Vec<Option<String>>, String> {
    let magick = program(&state, "imagemagick")?;
    let size = size.unwrap_or(320);
    blocking(move || {
        Ok(paths
            .iter()
            .map(|p| previews::image_thumbnail(&magick, &PathBuf::from(p), size).ok())
            .collect())
    })
    .await
}

#[tauri::command]
async fn estimate_images(
    state: State<'_, Arc<JobManager>>,
    paths: Vec<String>,
    to: String,
    quality: Quality,
    options: Options,
) -> Result<u64, String> {
    let magick = program(&state, "imagemagick")?;
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    blocking(move || previews::estimate_images(&magick, &paths, &to, quality, &options, &preview_id())).await
}

#[derive(Clone, Serialize)]
struct OcrProgress {
    done: usize,
    total: usize,
}

#[tauri::command]
async fn ocr_preview(
    app: AppHandle,
    state: State<'_, Arc<JobManager>>,
    path: String,
    lang: String,
    deskew: bool,
) -> Result<Vec<previews::OcrPreviewPage>, String> {
    let progs = {
        let reg = state.registry.read().unwrap();
        engines::tools::Programs {
            tesseract: reg.program_path("tesseract"),
            magick: reg.program_path("imagemagick"),
            pdftoppm: reg.program_path("pdftoppm"),
            ..Default::default()
        }
    };
    blocking(move || {
        let report = |done, total| {
            let _ = app.emit("ocr-progress", OcrProgress { done, total });
        };
        previews::ocr_preview(&progs, &PathBuf::from(path), &lang, deskew, &preview_id(), &report)
    })
    .await
}

// ---------------------------------------------------------------------------
// Menu Eksploratora i praca w tle

fn apply_shell_menu(app: &AppHandle) {
    let store = app.state::<Store>().inner().clone();
    let manager = app.state::<Arc<JobManager>>().inner().clone();
    std::thread::spawn(move || {
        let s = store.settings();
        if !cfg!(windows) {
            return;
        }
        if !s.explorer_menu {
            shell_menu::unregister();
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let reg = manager.registry.read().unwrap();
        if let Err(e) = shell_menu::register(&exe, &reg, &store.presets(), s.english()) {
            eprintln!("menu Eksploratora: {e:#}");
        }
    });
}

/// Zadania uruchomione z menu Eksploratora (bez okna): wspólne podsumowanie
/// w powiadomieniu, gdy wszystkie się skończą.
#[derive(Default)]
struct Headless {
    state: Mutex<HeadlessState>,
}

#[derive(Default)]
struct HeadlessState {
    active: usize,
    ok: usize,
    failed: Vec<String>,
    last_output: Option<String>,
    /// Pliki zebrane dla zestawu „połącz w jeden” (kolejne instancje dokładają pliki).
    merge: Vec<(Preset, PathBuf)>,
    generation: usize,
}

fn headless_emit(app: &AppHandle, name: String) -> jobs::Emit {
    let app = app.clone();
    let forward = emitter(&app);
    Arc::new(move |u: JobUpdate| {
        let finished = matches!(u.status, JobStatus::Done | JobStatus::Error | JobStatus::Cancelled);
        if finished {
            let h = app.state::<Headless>();
            let mut st = h.state.lock().unwrap();
            st.active = st.active.saturating_sub(1);
            match u.status {
                JobStatus::Done => {
                    st.ok += 1;
                    st.last_output = u.output.clone();
                }
                JobStatus::Error => st.failed.push(format!("{name}: {}", u.error.clone().unwrap_or_default())),
                _ => {}
            }
            if st.active == 0 {
                st.generation += 1;
                let generation = st.generation;
                let app = app.clone();
                // chwila zwłoki: kolejne pliki z tego samego zaznaczenia mogą jeszcze dojść
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    finish_headless(&app, generation);
                });
            }
        }
        forward(u);
    })
}

fn finish_headless(app: &AppHandle, generation: usize) {
    let (ok, failed, last) = {
        let h = app.state::<Headless>();
        let mut st = h.state.lock().unwrap();
        if st.active > 0 || st.generation != generation || !st.merge.is_empty() {
            return;
        }
        let r = (st.ok, std::mem::take(&mut st.failed), st.last_output.take());
        st.ok = 0;
        r
    };
    let en = app.state::<Store>().settings().english();
    let body = if failed.is_empty() {
        let name = last
            .as_deref()
            .and_then(|p| std::path::Path::new(p).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match (ok, en) {
            (1, false) => format!("Gotowe: {name}"),
            (1, true) => format!("Done: {name}"),
            (n, false) => format!("Gotowe: {n} plików obok oryginałów"),
            (n, true) => format!("Done: {n} files next to the originals"),
        }
    } else if en {
        format!("{} done, {} failed\n{}", ok, failed.len(), failed.join("\n"))
    } else {
        format!("Gotowe: {}, błędy: {}\n{}", ok, failed.len(), failed.join("\n"))
    };
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title("Konvert").body(body).show();
    let visible = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    if !visible {
        // powiadomienie musi zdążyć się pokazać
        std::thread::sleep(std::time::Duration::from_millis(800));
        app.exit(0);
    }
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn handle_cli(app: &AppHandle, c: cli::Cli) {
    use cli::Action;
    if !c.headless() {
        if !c.files.is_empty() {
            let pending = app.state::<PendingFiles>();
            pending
                .0
                .lock()
                .unwrap()
                .extend(c.files.iter().map(|p| p.display().to_string()));
            let _ = app.emit("files-added", ());
        }
        show_window(app);
        return;
    }
    let store = app.state::<Store>();
    let s = store.settings();
    let manager = app.state::<Arc<JobManager>>().inner().clone();
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let submit_convert = |file: &PathBuf, to: String, quality: Quality, options: Options| {
        app.state::<Headless>().state.lock().unwrap().active += 1;
        let job = JobRequest {
            id: format!("cli-{}", preview_id()),
            input: file.clone(),
            to,
            quality,
            output_dir: s.output_dir.clone(),
            options,
        };
        manager.submit(job, headless_emit(app, name(file)));
    };
    match &c.action {
        Action::To(to) => {
            for f in &c.files {
                submit_convert(f, to.clone(), Quality::Medium, Options::default());
            }
        }
        Action::Preset(id) => {
            let Some(p) = store.presets().into_iter().find(|p| &p.id == id) else {
                show_window(app);
                return;
            };
            if p.merge {
                let h = app.state::<Headless>();
                let first = {
                    let mut st = h.state.lock().unwrap();
                    let first = st.merge.is_empty();
                    st.merge.extend(c.files.iter().map(|f| (p.clone(), f.clone())));
                    first
                };
                if first {
                    let app = app.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                        flush_merge(&app);
                    });
                }
            } else {
                for f in &c.files {
                    submit_convert(f, p.to.clone(), p.quality, p.options.clone());
                }
            }
        }
        Action::Tool(kind) => {
            for f in &c.files {
                let tool = match kind.as_str() {
                    "pdf-compress" => Tool::PdfCompress { input: f.clone(), level: Quality::Medium },
                    "pdf-a" => Tool::PdfA { input: f.clone() },
                    "ocr" => Tool::Ocr {
                        input: f.clone(),
                        lang: "pol+eng".into(),
                        format: engines::tools::OcrFormat::Docx,
                        deskew: true,
                        text: None,
                    },
                    _ => continue,
                };
                app.state::<Headless>().state.lock().unwrap().active += 1;
                let job = ToolJob {
                    id: format!("cli-{}", preview_id()),
                    tool,
                    output_dir: s.output_dir.clone(),
                };
                manager.submit_tool(job, headless_emit(app, name(f)));
            }
        }
        Action::Open | Action::UnregisterShell => {}
    }
}

/// Zestaw „połącz w jeden” z menu: wszystkie zaznaczone PDF w kolejności nazw.
fn flush_merge(app: &AppHandle) {
    let items = {
        let h = app.state::<Headless>();
        let mut st = h.state.lock().unwrap();
        let items = std::mem::take(&mut st.merge);
        if !items.is_empty() {
            st.active += 1;
        }
        items
    };
    let Some((preset, _)) = items.first().cloned() else { return };
    let mut files: Vec<PathBuf> = items.into_iter().map(|(_, f)| f).filter(|f| formats::ext_of(f) == "pdf").collect();
    files.sort();
    files.dedup();
    let manager = app.state::<Arc<JobManager>>().inner().clone();
    let mut pages = Vec::new();
    {
        let reg = manager.registry.read().unwrap();
        let qpdf = reg.program_path("qpdf");
        for f in &files {
            let n = qpdf
                .as_ref()
                .and_then(|q| {
                    let mut c = std::process::Command::new(q);
                    c.arg("--show-npages").arg(f);
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        c.creation_flags(0x0800_0000);
                    }
                    c.output().ok()
                })
                .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok())
                .unwrap_or(0);
            for page in 1..=n {
                pages.push(PdfPage { path: f.clone(), page, rotate: 0 });
            }
        }
    }
    let job = ToolJob {
        id: format!("cli-{}", preview_id()),
        tool: Tool::PdfCompose { pages, compress: preset.compress, password: None },
        output_dir: app.state::<Store>().settings().output_dir,
    };
    manager.submit_tool(job, headless_emit(app, preset.name.clone()));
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

/// Wywołania, które kończą się przed uruchomieniem okna (np. z dezinstalatora).
/// Zwraca `true`, gdy program ma się od razu zakończyć.
pub fn early_exit() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::parse(&args).action == cli::Action::UnregisterShell {
        shell_menu::unregister();
        return true;
    }
    false
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let args: Vec<String> = argv.into_iter().skip(1).collect();
            handle_cli(app, cli::parse(&args));
        }));
    }
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;
            engines::set_bundled_roots(bundled_roots(app));
            let config = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("konvert"));
            app.manage(Store { dir: config });
            app.manage(Arc::new(JobManager::new(Registry::new())));
            app.manage(PendingFiles::default());
            app.manage(Headless::default());
            // ścieżka programu po aktualizacji mogła się zmienić – odświeżamy menu
            apply_shell_menu(app.handle());
            let args: Vec<String> = std::env::args().skip(1).collect();
            handle_cli(app.handle(), cli::parse(&args));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_engines,
            redetect_engines,
            inspect_files,
            start_jobs,
            start_tools,
            cancel_job,
            take_pending_files,
            get_settings,
            set_settings,
            get_presets,
            default_presets,
            save_presets,
            pdf_thumbnails,
            image_thumbnails,
            estimate_images,
            ocr_preview
        ])
        .run(tauri::generate_context!())
        .expect("błąd podczas uruchamiania aplikacji");
}
