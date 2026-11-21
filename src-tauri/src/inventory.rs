// Data that is only convenient to get through PowerShell (scheduled tasks and Store apps).
// A single read-only query, cached for the session.
use crate::util::{as_array, powershell_json};
use serde_json::Value;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Default)]
pub struct Inventory {
    pub tasks: Vec<Value>,
    pub start_apps: Vec<Value>,
    pub appx: Vec<Value>,
}

const SCRIPT: &str = r#"
$t = @(Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object {
  $_.TaskPath -notlike '\Microsoft\*' -and ($_.Triggers | Where-Object { $_.CimClass.CimClassName -in @('MSFT_TaskLogonTrigger','MSFT_TaskBootTrigger') })
} | ForEach-Object {
  [pscustomobject]@{ name = $_.TaskName; path = $_.TaskPath; state = [string]$_.State; exec = [string](($_.Actions | Select-Object -First 1).Execute); args = [string](($_.Actions | Select-Object -First 1).Arguments); author = [string]$_.Author }
})
$s = @(Get-StartApps -ErrorAction SilentlyContinue | ForEach-Object { [pscustomobject]@{ name = $_.Name; id = $_.AppID } })
$a = @(Get-AppxPackage -ErrorAction SilentlyContinue | Where-Object { -not $_.IsFramework -and -not $_.NonRemovable -and [string]$_.SignatureKind -eq 'Store' } | ForEach-Object {
  [pscustomobject]@{ name = $_.Name; family = $_.PackageFamilyName; full = $_.PackageFullName; version = [string]$_.Version; publisher = [string]$_.Publisher; loc = [string]$_.InstallLocation }
})
[pscustomobject]@{ tasks = $t; startApps = $s; appx = $a } | ConvertTo-Json -Depth 4 -Compress
"#;

fn cell() -> &'static Mutex<Option<Inventory>> {
    static C: OnceLock<Mutex<Option<Inventory>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

pub fn get(refresh: bool) -> Inventory {
    let mut g = cell().lock().unwrap();
    if !refresh {
        if let Some(inv) = g.as_ref() {
            return inv.clone();
        }
    }
    let v = powershell_json(SCRIPT);
    let inv = Inventory {
        tasks: as_array(v.get("tasks").unwrap_or(&Value::Null)),
        start_apps: as_array(v.get("startApps").unwrap_or(&Value::Null)),
        appx: as_array(v.get("appx").unwrap_or(&Value::Null)),
    };
    *g = Some(inv.clone());
    inv
}

/// Display name of a Store app from its package family
pub fn display_name(inv: &Inventory, family: &str) -> Option<String> {
    let prefix = format!("{family}!");
    inv.start_apps.iter().find_map(|s| {
        let id = s.get("id")?.as_str()?;
        if id.starts_with(&prefix) { s.get("name")?.as_str().map(|x| x.to_string()) } else { None }
    })
}

/// Readable name when there is no better one: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0" → "SpotifyMusic"
pub fn pretty(name: &str) -> String {
    let base = name.split('_').next().unwrap_or(name);
    base.rsplit('.').next().unwrap_or(base).to_string()
}
