// Headroom: application core (Tauri 2).
// Reads the PC's state, runs actions with preview and logging, and talks to the helper service
// (the same executable with --service) for anything that needs administrator rights.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod ai;
mod appshell;
mod disk;
mod guard;
mod helper;
mod inventory;
mod junk;
mod logstore;
mod mft;
mod ops;
mod procs;
mod programs;
mod recipes;
mod services;
mod startup;
mod uninstall;
mod util;
mod verinfo;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{Emitter, RunEvent, State};

type Procs = Arc<Mutex<procs::ProcState>>;
type Disk = Arc<disk::DiskState>;

/* ---------- Per-user settings: %APPDATA%\Headroom\config.json ---------- */

#[derive(Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    /// "auto" (Windows language) or a code: "es", "en", "ru"
    language: String,
    /// "system", "light" or "dark"
    theme: String,
    /// When the window is closed, stay in the tray (frees the UI and stays at a few MB)
    close_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { language: "auto".into(), theme: "system".into(), close_to_tray: true }
    }
}

fn config_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("Headroom").join("config.json"))
}

#[tauri::command]
fn get_settings() -> Settings {
    config_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[tauri::command]
fn save_settings(settings: Settings) -> Result<(), String> {
    let path = config_path().ok_or("The APPDATA variable is not available")?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct SystemInfo {
    locales: Vec<String>,
    user: String,
    version: String,
    session: u32,
}

#[tauri::command]
fn system_info(app: tauri::AppHandle) -> SystemInfo {
    SystemInfo {
        locales: sys_locale::get_locales().collect(),
        user: std::env::var("USERNAME").unwrap_or_default(),
        version: app.package_info().version.to_string(),
        session: procs::current_session(),
    }
}

/* ---------- Memory ---------- */

#[tauri::command]
async fn processes(state: State<'_, Procs>) -> Result<procs::Snapshot, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || procs::snapshot(&mut st.lock().unwrap()))
        .await
        .map_err(|e| e.to_string())
}

/// User of each process across all sessions (requires the helper service)
#[tauri::command]
async fn process_users() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| if helper::available() { helper::call("users", Value::Null, &mut |_, _| {}) } else { Err("helper-missing".into()) })
        .await
        .map_err(|e| e.to_string())?
}

/* ---------- Disk ---------- */

#[tauri::command]
fn drives() -> Vec<disk::Drive> {
    disk::drives()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    root: String,
    files: u64,
    bytes: u64,
    dirs: u64,
    denied: u64,
    elapsed_ms: u64,
    admin: bool,
    note: String,
}

#[tauri::command]
fn scan_start(app: tauri::AppHandle, state: State<'_, Disk>, root: String, admin: bool) -> Result<(), String> {
    let st = state.inner().clone();
    if st.running.swap(true, Ordering::SeqCst) {
        return Err("busy".into());
    }
    let ctx = Arc::new(disk::Ctx::default());
    *st.ctx.lock().unwrap() = Some(ctx.clone());
    let done = Arc::new(AtomicBool::new(false));
    let use_helper = admin && helper::available();
    let note = Arc::new(Mutex::new(String::new()));
    {
        let (app, ctx, done, root, note) = (app.clone(), ctx.clone(), done.clone(), root.clone(), note.clone());
        let started = Instant::now();
        std::thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                let _ = app.emit("scan-progress", Progress {
                    root: root.clone(),
                    files: ctx.files.load(Ordering::Relaxed),
                    bytes: ctx.bytes.load(Ordering::Relaxed),
                    dirs: ctx.dirs.load(Ordering::Relaxed),
                    denied: ctx.denied.load(Ordering::Relaxed),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    admin: use_helper,
                    note: note.lock().unwrap().clone(),
                });
                std::thread::sleep(Duration::from_millis(250));
            }
        });
    }
    std::thread::spawn(move || {
        let mut res = None;
        if use_helper {
            let mut on_line = |t: &str, _: &str| *note.lock().unwrap() = t.trim().to_string();
            if let Ok(v) = helper::call("scan", json!({ "root": root }), &mut on_line) {
                res = disk::from_flat(&v);
            }
        }
        let res = res.unwrap_or_else(|| disk::run_scan(PathBuf::from(&root), ctx));
        let summary = res.summary.clone();
        *st.result.lock().unwrap() = Some(res);
        done.store(true, Ordering::Relaxed);
        st.running.store(false, Ordering::SeqCst);
        let _ = app.emit("scan-done", json!({ "summary": summary, "admin": use_helper }));
    });
    Ok(())
}

#[tauri::command]
fn scan_cancel(state: State<'_, Disk>) {
    if let Some(ctx) = state.ctx.lock().unwrap().as_ref() {
        ctx.cancel.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
fn scan_view(state: State<'_, Disk>, path: Vec<u32>) -> Option<disk::NodeView> {
    state.result.lock().unwrap().as_ref().and_then(|r| disk::view(r, &path))
}

#[tauri::command]
fn scan_summary(state: State<'_, Disk>) -> Option<disk::Summary> {
    state.result.lock().unwrap().as_ref().map(|r| r.summary.clone())
}

/* ---------- Known junk, recipes, startup, services and programs ---------- */

#[tauri::command]
async fn junk(state: State<'_, Disk>) -> Result<Vec<junk::Junk>, String> {
    let nm = state.result.lock().unwrap().as_ref().map(|r| r.node_modules.clone());
    tauri::async_runtime::spawn_blocking(move || junk::measure(nm)).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn recipes_list() -> Vec<recipes::Recipe> {
    recipes::all()
}

#[tauri::command]
async fn startup_entries() -> Result<Vec<startup::Entry>, String> {
    tauri::async_runtime::spawn_blocking(startup::list).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn services_list() -> Result<Vec<services::ServiceInfo>, String> {
    tauri::async_runtime::spawn_blocking(services::third_party).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn programs_list() -> Result<Vec<programs::Program>, String> {
    tauri::async_runtime::spawn_blocking(programs::list).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn leftovers_find(program: Value) -> Result<Vec<uninstall::Leftover>, String> {
    let p: uninstall::Prog = serde_json::from_value(program).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || uninstall::find(&p)).await.map_err(|e| e.to_string())
}

/* ---------- Actions and activity log ---------- */

#[tauri::command]
fn action_run(app: tauri::AppHandle, id: u64, kind: String, args: Value) {
    actions::start(app, id, kind, args);
}

#[tauri::command]
fn log_list() -> Vec<Value> {
    logstore::list()
}

#[tauri::command]
fn log_add(entry: Value) -> Result<(), String> {
    logstore::add(entry)
}

#[tauri::command]
fn log_patch(id: u64, fields: Value) -> Result<(), String> {
    logstore::patch(id, fields)
}

/* ---------- Helper service, startup with Windows and updates ---------- */

#[tauri::command]
async fn helper_status() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(appshell::helper_status).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn helper_install() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(appshell::install_helper).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn autostart_get() -> bool {
    appshell::autostart_get()
}

#[tauri::command]
fn autostart_set(on: bool) -> Result<(), String> {
    appshell::autostart_set(on)
}

#[tauri::command]
async fn update_check() -> Result<appshell::UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(appshell::check_update).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    appshell::open_url(&url)
}

/* ---------- AI explanation (optional) ---------- */

#[tauri::command]
fn ai_status() -> bool {
    ai::has_key()
}

#[tauri::command]
fn ai_set_key(key: String) -> Result<(), String> {
    ai::set_key(&key)
}

#[tauri::command]
async fn ai_explain(item: Value, lang: String) -> Result<String, String> {
    let it: ai::Item = serde_json::from_value(item).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || ai::explain(&it, &lang)).await.map_err(|e| e.to_string())?
}

/// Development-only diagnostics: `headroom.exe --dump <section>` prints the reading as JSON and exits
#[cfg(debug_assertions)]
fn dump(section: &str) {
    let json = match section {
        "processes" => serde_json::to_string_pretty(&procs::snapshot(&mut procs::ProcState::new())),
        "drives" => serde_json::to_string_pretty(&disk::drives()),
        "junk" => serde_json::to_string_pretty(&junk::measure(None)),
        "startup" => serde_json::to_string_pretty(&startup::list()),
        "services" => serde_json::to_string_pretty(&services::third_party()),
        "programs" => serde_json::to_string_pretty(&programs::list()),
        "recipes" => serde_json::to_string_pretty(&recipes::all()),
        "leftovers" => {
            let name = std::env::args().nth(3).unwrap_or_default();
            let p = programs::list().into_iter().find(|p| serde_json::to_value(p).ok().and_then(|v| v["name"].as_str().map(|n| n == name)).unwrap_or(false));
            match p {
                Some(p) => {
                    let prog: uninstall::Prog = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
                    serde_json::to_string_pretty(&uninstall::find(&prog))
                }
                None => Ok("program not found".into()),
            }
        }
        "scan" => {
            let root = std::env::args().nth(3).unwrap_or_else(|| "C:\\".into());
            let res = disk::run_scan(PathBuf::from(root), Arc::new(disk::Ctx::default()));
            serde_json::to_string_pretty(&(res.summary.clone(), disk::view(&res, &[]), res.node_modules.len()))
        }
        _ => Ok("unknown section".into()),
    };
    println!("{}", json.unwrap_or_default());
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Headless modes: helper service and its installation (used by the installer)
    match args.get(1).map(|s| s.as_str()) {
        Some("--service") => {
            helper::run_service();
            return;
        }
        Some("--install-service") => std::process::exit(if helper::install().is_ok() { 0 } else { 1 }),
        Some("--uninstall-service") => std::process::exit(if helper::uninstall().is_ok() { 0 } else { 1 }),
        Some("--stop-service") => std::process::exit(if helper::stop().is_ok() { 0 } else { 1 }),
        #[cfg(debug_assertions)]
        Some("--dump") if args.len() > 2 => {
            dump(&args[2]);
            return;
        }
        _ => {}
    }
    let minimized = args.iter().any(|a| a == "--minimized");
    let settings = get_settings();
    let lang = if settings.language == "auto" {
        sys_locale::get_locale().unwrap_or_default().chars().take(2).collect::<String>()
    } else {
        settings.language.clone()
    };

    let app = tauri::Builder::default()
        // Single instance per Windows session: launching it again shows the existing window
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| appshell::show(app)))
        .manage::<Procs>(Arc::new(Mutex::new(procs::ProcState::new())))
        .manage::<Disk>(Arc::new(disk::DiskState::default()))
        .setup(move |app| {
            appshell::setup(app, minimized, &lang)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            system_info,
            processes,
            process_users,
            drives,
            scan_start,
            scan_cancel,
            scan_view,
            scan_summary,
            junk,
            recipes_list,
            startup_entries,
            services_list,
            programs_list,
            leftovers_find,
            action_run,
            log_list,
            log_add,
            log_patch,
            helper_status,
            helper_install,
            autostart_get,
            autostart_set,
            update_check,
            open_url,
            ai_status,
            ai_set_key,
            ai_explain
        ])
        .build(tauri::generate_context!())
        .expect("could not start Headroom");

    app.run(|handle, event| {
        // Closing the window destroys the UI (frees WebView2) and Headroom stays in the tray
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() && get_settings().close_to_tray {
                api.prevent_exit();
            }
        }
        let _ = handle;
    });
}
