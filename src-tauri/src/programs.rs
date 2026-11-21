// Installed programs: Uninstall keys from HKLM, HKLM WOW6432Node and HKCU, plus Store apps (read-only)
use crate::{inventory, util::str_of};
use serde::Serialize;
use std::collections::HashSet;
use winreg::{enums::*, RegKey};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    id: String,
    name: String,
    publisher: String,
    version: String,
    size: Option<u64>,
    date: Option<String>,
    /// win32, win32user, msi or store
    source: String,
    method: String,
    location: String,
}

const UNINSTALL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
const UNINSTALL32: &str = "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall";

fn s(k: &RegKey, name: &str) -> String {
    k.get_value::<String, _>(name).unwrap_or_default().trim().to_string()
}
fn n(k: &RegKey, name: &str) -> Option<u32> {
    k.get_value::<u32, _>(name).ok()
}

pub fn list() -> Vec<Program> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for (hive, path, label, user) in [
        (&hklm, UNINSTALL, "HKLM", false),
        (&hklm, UNINSTALL32, "HKLM32", false),
        (&hkcu, UNINSTALL, "HKCU", true),
    ] {
        let Ok(root) = hive.open_subkey(path) else { continue };
        for key in root.enum_keys().flatten() {
            let Ok(k) = root.open_subkey(&key) else { continue };
            let name = s(&k, "DisplayName");
            if name.is_empty() || n(&k, "SystemComponent") == Some(1) || !s(&k, "ParentKeyName").is_empty() {
                continue;
            }
            let release = s(&k, "ReleaseType").to_lowercase();
            if release.contains("update") || release.contains("hotfix") {
                continue;
            }
            let version = s(&k, "DisplayVersion");
            if !seen.insert(format!("{}|{}", name.to_lowercase(), version)) {
                continue;
            }
            let msi = n(&k, "WindowsInstaller") == Some(1);
            let quiet = s(&k, "QuietUninstallString");
            let method = if msi && key.starts_with('{') {
                format!("msiexec /x {key}")
            } else if !quiet.is_empty() {
                quiet
            } else {
                s(&k, "UninstallString")
            };
            let date = {
                let d = s(&k, "InstallDate");
                if d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()) { Some(format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..])) } else { None }
            };
            out.push(Program {
                id: format!("{label}:{key}"),
                name,
                publisher: s(&k, "Publisher"),
                version,
                size: n(&k, "EstimatedSize").filter(|x| *x > 0).map(|kb| kb as u64 * 1024),
                date,
                source: if user { "win32user".into() } else if msi { "msi".into() } else { "win32".into() },
                method,
                location: s(&k, "InstallLocation"),
            });
        }
    }
    // Store apps that can be uninstalled
    let inv = inventory::get(false);
    for a in &inv.appx {
        let family = str_of(a, "family");
        let name = inventory::display_name(&inv, &family).unwrap_or_else(|| inventory::pretty(&str_of(a, "name")));
        let publisher = str_of(a, "publisher");
        let publisher = publisher
            .split(',')
            .find_map(|p| p.trim().strip_prefix("CN=").map(|x| x.trim_matches('"').to_string()))
            .unwrap_or(publisher);
        out.push(Program {
            id: format!("store:{}", str_of(a, "full")),
            name,
            publisher,
            version: str_of(a, "version"),
            size: None,
            date: None,
            source: "store".into(),
            method: format!("Remove-AppxPackage {}", str_of(a, "full")),
            location: str_of(a, "loc"),
        });
    }
    out.sort_by(|a, b| b.size.unwrap_or(0).cmp(&a.size.unwrap_or(0)).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}
