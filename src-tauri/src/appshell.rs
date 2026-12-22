// The app's day-to-day shell: system tray, a window that is destroyed on close (frees WebView2),
// startup with Windows, helper service and update information.
use crate::{helper, util::wide};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WebviewWindowBuilder,
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::Threading::{GetExitCodeProcess, WaitForSingleObject},
    UI::Shell::{ShellExecuteExW, ShellExecuteW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
};
use winreg::{enums::*, RegKey};

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn labels(lang: &str) -> (&'static str, &'static str) {
    match lang {
        "es" => ("Abrir Headroom", "Salir"),
        "ru" => ("Открыть Headroom", "Выход"),
        _ => ("Open Headroom", "Quit"),
    }
}

pub fn setup(app: &tauri::App, minimized: bool, lang: &str) -> tauri::Result<()> {
    let (lo, lq) = labels(lang);
    let open = MenuItem::with_id(app, "open", lo, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", lq, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Headroom")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id.as_ref() {
            "open" => show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    if !minimized {
        show(app.handle());
    }
    Ok(())
}

/// Shows the window; if it was destroyed on close, recreates it
pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    if let Some(cfg) = app.config().app.windows.first().cloned() {
        if let Ok(b) = WebviewWindowBuilder::from_config(app, &cfg) {
            if let Ok(w) = b.build() {
                let _ = w.set_focus();
            }
        }
    }
}

/* ---------- Startup with Windows (per user) ---------- */

pub fn autostart_get() -> bool {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN).and_then(|k| k.get_value::<String, _>("Headroom")).is_ok()
}

pub fn autostart_set(on: bool) -> Result<(), String> {
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN).map_err(|e| e.to_string())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        k.set_value("Headroom", &format!("\"{}\" --minimized", exe.display())).map_err(|e| e.to_string())
    } else {
        let _ = k.delete_value("Headroom");
        Ok(())
    }
}

/* ---------- Helper service ---------- */

/// Installs the service from the app (prompts UAC). Only works if Headroom is installed in Program Files.
pub fn install_helper() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = wide(&exe.to_string_lossy());
    let verb = wide("runas");
    let params = wide("--install-service");
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.nShow = 0;
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return Err("cancelled".into());
        }
        WaitForSingleObject(info.hProcess, 60_000);
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        if code == 0 { Ok(()) } else { Err(format!("exit {code}")) }
    }
}

pub fn installed_per_machine() -> bool {
    let pf = std::env::var("ProgramFiles").unwrap_or_default().to_lowercase();
    std::env::current_exe().map(|p| !pf.is_empty() && p.to_string_lossy().to_lowercase().starts_with(&pf)).unwrap_or(false)
}

/* ---------- Updates ---------- */

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    configured: bool,
    current: String,
    latest: Option<String>,
    url: Option<String>,
    notes: Option<String>,
    available: bool,
    error: Option<String>,
}

fn update_url() -> Option<String> {
    if let Ok(u) = std::env::var("HEADROOM_UPDATE_URL") {
        return Some(u);
    }
    let f = PathBuf::from(std::env::var("ProgramData").unwrap_or_default()).join("Headroom").join("update.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok()?;
    v["url"].as_str().map(String::from)
}

fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| s.trim_start_matches('v').split('.').map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    p(a) > p(b)
}

/// Fetches a JSON { version, url, notes } from the configured channel (none by default)
pub fn check_update() -> UpdateInfo {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let Some(url) = update_url() else {
        return UpdateInfo { configured: false, current, latest: None, url: None, notes: None, available: false, error: None };
    };
    match ureq::get(&url).timeout(std::time::Duration::from_secs(10)).call().map_err(|e| e.to_string()).and_then(|r| r.into_json::<serde_json::Value>().map_err(|e| e.to_string())) {
        Ok(v) => {
            let latest = v["version"].as_str().unwrap_or("").to_string();
            UpdateInfo {
                configured: true,
                available: newer(&latest, &current),
                current,
                latest: Some(latest),
                url: v["url"].as_str().map(String::from),
                notes: v["notes"].as_str().map(String::from),
                error: None,
            }
        }
        Err(e) => UpdateInfo { configured: true, current, latest: None, url: None, notes: None, available: false, error: Some(e) },
    }
}

/// Opens an https address in the default browser
pub fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("https only".into());
    }
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), wide("open").as_ptr(), wide(url).as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
    if r as isize > 32 { Ok(()) } else { Err("open".into()) }
}

pub fn helper_status() -> serde_json::Value {
    let st = helper::status();
    serde_json::json!({ "status": st, "perMachine": installed_per_machine() })
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn newer_compares_versions_numerically() {
        assert!(newer("1.0.1", "1.0.0"));
        assert!(newer("v1.10.0", "1.9.9"), "10 is greater than 9");
        assert!(newer("2.0", "1.9.9"));
        assert!(newer("1.0.0.1", "1.0.0"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("1.0.0", "1.0.1"));
        assert!(!newer("", "1.0.0"));
        assert!(!newer("garbage", "1.0.0"));
    }
}
