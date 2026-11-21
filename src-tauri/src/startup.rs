// Programs that start with Windows: Run registry keys, Startup folders, scheduled tasks and Store apps (read-only)
use crate::{
    inventory,
    util::{env_path, exe_from_command, expand_env, str_of},
    verinfo,
};
use serde::Serialize;
use winreg::{enums::*, RegKey};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    id: String,
    name: String,
    command: String,
    path: String,
    publisher: String,
    /// run, folder, task or store
    source: String,
    /// user or machine
    scope: String,
    location: String,
    enabled: bool,
    /// Registry value, file, task path or Store family\task
    target: String,
    /// HKCU or HKLM
    hive: String,
    /// StartupApproved subkey: Run, Run32 or StartupFolder
    approved: String,
}

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN32: &str = "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run";
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";

/// In StartupApproved an even first byte means enabled (02, 06) and an odd one disabled (03)
fn approved(hive: &RegKey, sub: &str, value: &str) -> bool {
    hive.open_subkey(format!("{APPROVED}\\{sub}"))
        .and_then(|k| k.get_raw_value(value))
        .map(|v| v.bytes.first().map(|b| b % 2 == 0).unwrap_or(true))
        .unwrap_or(true)
}

fn name_for(exe: &str, fallback: &str) -> (String, String) {
    let vi = verinfo::get(exe);
    let name = if !vi.description.is_empty() && vi.description.len() <= 60 { vi.description.clone() } else { fallback.to_string() };
    (name, vi.company)
}

pub fn list() -> Vec<Entry> {
    let mut out = Vec::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

    // Registry: Run
    for (hive, path, scope, sub, label) in [
        (&hkcu, RUN, "user", "Run", "HKCU"),
        (&hklm, RUN, "machine", "Run", "HKLM"),
        (&hklm, RUN32, "machine", "Run32", "HKLM WOW6432Node"),
    ] {
        let Ok(key) = hive.open_subkey(path) else { continue };
        for (vname, _) in key.enum_values().flatten() {
            let cmd: String = key.get_value(&vname).unwrap_or_default();
            let exe = exe_from_command(&cmd);
            let (name, publisher) = name_for(&exe, &vname);
            out.push(Entry {
                id: format!("run:{label}:{vname}"),
                name,
                command: cmd,
                path: exe,
                publisher,
                source: "run".into(),
                scope: scope.into(),
                location: format!("{label}\\{path}"),
                enabled: approved(hive, sub, &vname),
                target: vname.clone(),
                hive: if scope == "user" { "HKCU".into() } else { "HKLM".into() },
                approved: sub.into(),
            });
        }
    }

    // Startup folders (current user and all users)
    let user_dir = env_path("APPDATA").map(|p| p.join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"));
    let common_dir = env_path("ProgramData").map(|p| p.join("Microsoft\\Windows\\Start Menu\\Programs\\StartUp"));
    for (dir, hive, scope) in [(user_dir, &hkcu, "user"), (common_dir, &hklm, "machine")] {
        let Some(dir) = dir else { continue };
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            if file.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let stem = file.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(file.clone());
            out.push(Entry {
                id: format!("folder:{scope}:{file}"),
                name: stem,
                command: e.path().to_string_lossy().to_string(),
                path: e.path().to_string_lossy().to_string(),
                publisher: String::new(),
                source: "folder".into(),
                scope: scope.into(),
                location: dir.to_string_lossy().to_string(),
                enabled: approved(hive, "StartupFolder", &file),
                target: file.clone(),
                hive: if scope == "user" { "HKCU".into() } else { "HKLM".into() },
                approved: "StartupFolder".into(),
            });
        }
    }

    // Scheduled tasks that run at sign-in or at boot
    let inv = inventory::get(false);
    for t in &inv.tasks {
        let exec = expand_env(&str_of(t, "exec"));
        let exe = exe_from_command(&exec);
        let tname = str_of(t, "name");
        let (name, mut publisher) = name_for(&exe, &tname);
        if publisher.is_empty() {
            publisher = str_of(t, "author");
        }
        let tpath = str_of(t, "path");
        out.push(Entry {
            id: format!("task:{tpath}{tname}"),
            name,
            command: format!("{} {}", exec, str_of(t, "args")).trim().to_string(),
            path: exe,
            publisher,
            source: "task".into(),
            scope: "machine".into(),
            location: format!("{tpath}{tname}"),
            enabled: str_of(t, "state") != "Disabled",
            target: format!("{tpath}{tname}"),
            hive: "HKLM".into(),
            approved: String::new(),
        });
    }

    // Store apps with a startup task
    let sad = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\SystemAppData";
    if let Ok(root) = hkcu.open_subkey(sad) {
        for family in root.enum_keys().flatten() {
            let Ok(fk) = root.open_subkey(&family) else { continue };
            for task in fk.enum_keys().flatten() {
                let Ok(tk) = fk.open_subkey(&task) else { continue };
                let Ok(state) = tk.get_value::<u32, _>("State") else { continue };
                let name = inventory::display_name(&inv, &family).unwrap_or_else(|| inventory::pretty(&family));
                out.push(Entry {
                    id: format!("store:{family}:{task}"),
                    name,
                    command: format!("{family}!{task}"),
                    path: String::new(),
                    publisher: String::new(),
                    source: "store".into(),
                    scope: "user".into(),
                    location: format!("HKCU\\{sad}\\{family}\\{task}"),
                    enabled: state == 2 || state == 4,
                    target: format!("{family}\\{task}"),
                    hive: "HKCU".into(),
                    approved: String::new(),
                });
            }
        }
    }
    out
}
