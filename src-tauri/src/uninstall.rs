// Full uninstall: official uninstaller, leftover search and approved removal with backup.
// User-scope items (HKCU, AppData) are handled by the app; machine-scope items (HKLM, Program Files, services, tasks,
// firewall) by the helper service, which moves files to quarantine and exports the registry before deleting.
use crate::{
    guard, inventory,
    ops::{self, quote, Out},
    startup,
    util::{dir_size, env_path, exe_from_command, expand_env, powershell_json, as_array, str_of},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use winreg::{enums::*, RegKey};

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Prog {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Leftover {
    pub id: String,
    /// file, reg, svc, drv, task, run, lnk, fw, wsl
    pub kind: String,
    pub target: String,
    #[serde(default)]
    pub extra: String,
    pub size: Option<u64>,
    /// seguro, revisar, compartido
    pub conf: String,
    /// user or machine
    pub scope: String,
    /// reason key for the UI
    pub why: String,
}

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// "Blender 4.2 (x64)" → "Blender"
fn core_name(name: &str) -> String {
    let mut out = vec![];
    for t in name.split_whitespace() {
        if t.starts_with('(') || t.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) || t.starts_with('v') && t[1..].chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            break;
        }
        out.push(t);
    }
    if out.is_empty() { name.to_string() } else { out.join(" ") }
}

fn vendor_of(publisher: &str) -> String {
    publisher.split(|c: char| c == ' ' || c == ',' || c == '.').next().unwrap_or("").to_string()
}

fn install_dir(p: &Prog) -> Option<PathBuf> {
    let loc = p.location.trim().trim_matches('"');
    let cand = if !loc.is_empty() {
        PathBuf::from(expand_env(loc))
    } else {
        let exe = exe_from_command(&p.method);
        let parent = Path::new(&exe).parent()?.to_path_buf();
        let l = parent.to_string_lossy().to_lowercase();
        if l.contains("\\windows\\") || l.contains("\\system32") || l.contains("package cache") || l.contains("\\installer") { return None; }
        parent
    };
    if cand.exists() && !ops::path_protected(&cand) { Some(cand) } else { None }
}

fn scope_of(path: &Path) -> &'static str {
    let l = path.to_string_lossy().to_lowercase();
    let user = std::env::var("USERPROFILE").unwrap_or_default().to_lowercase();
    if !user.is_empty() && l.starts_with(&user) { "user" } else { "machine" }
}

fn add_folder(list: &mut Vec<Leftover>, seen: &mut HashSet<String>, path: &Path, conf: &str, why: &str) {
    let key = path.to_string_lossy().to_lowercase();
    if !path.exists() || ops::path_protected(path) || !seen.insert(key.clone()) {
        return;
    }
    // A folder inside one already listed is not repeated
    if seen.iter().any(|s| s != &key && key.starts_with(&(s.clone() + "\\"))) {
        return;
    }
    let size = dir_size(path).size;
    let big = size > 5 * 1024 * 1024 * 1024;
    list.push(Leftover {
        id: format!("f{}", list.len()),
        kind: "file".into(),
        target: path.to_string_lossy().to_string(),
        extra: String::new(),
        size: Some(size),
        conf: if big && conf == "seguro" { "revisar".into() } else { conf.into() },
        scope: scope_of(path).into(),
        why: if big { "big".into() } else { why.into() },
    });
}

/// Finds a program's leftovers (read-only)
pub fn find(p: &Prog) -> Vec<Leftover> {
    let mut list: Vec<Leftover> = vec![];
    let mut seen = HashSet::new();
    let core = core_name(&p.name);
    let vendor = vendor_of(&p.publisher);
    let ncore = norm(&core);
    let nvendor = norm(&vendor);
    let short = norm(core.strip_prefix(&vendor).unwrap_or(&core));
    let matches = |n: &str| { let x = norm(n); !x.is_empty() && (x == ncore || (short.len() >= 4 && x == short)) };
    let is_ms = nvendor == "microsoft";
    let dir = install_dir(p);
    let dirl = dir.as_ref().map(|d| d.to_string_lossy().to_lowercase());
    let inside = |s: &str| dirl.as_ref().map(|d| { let l = expand_env(s).to_lowercase().trim_matches('"').to_string(); l.starts_with(&(d.clone() + "\\")) || l == *d }).unwrap_or(false);

    // Folders
    if let Some(d) = &dir {
        add_folder(&mut list, &mut seen, d, "seguro", "install");
    }
    let local = env_path("LOCALAPPDATA").unwrap_or_default();
    let bases: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramData", "APPDATA", "LOCALAPPDATA"]
        .iter()
        .filter_map(|v| env_path(v))
        .chain(env_path("USERPROFILE").map(|u| u.join("AppData\\LocalLow")))
        .collect();
    for base in &bases {
        let Ok(rd) = fs::read_dir(base) else { continue };
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) { continue; }
            let n = e.file_name().to_string_lossy().to_string();
            if matches(&n) {
                add_folder(&mut list, &mut seen, &e.path(), "seguro", "name");
            } else if !nvendor.is_empty() && norm(&n) == nvendor && !is_ms {
                let mut others = 0;
                if let Ok(sub) = fs::read_dir(e.path()) {
                    for s in sub.flatten() {
                        if matches(&s.file_name().to_string_lossy()) { add_folder(&mut list, &mut seen, &s.path(), "seguro", "name"); } else { others += 1; }
                    }
                }
                let vendor_dir = e.path();
                let key = vendor_dir.to_string_lossy().to_lowercase();
                if !seen.contains(&key) {
                    list.push(Leftover { id: format!("v{}", list.len()), kind: "file".into(), target: vendor_dir.to_string_lossy().to_string(), extra: String::new(), size: None, conf: if others == 0 { "revisar".into() } else { "compartido".into() }, scope: scope_of(&vendor_dir).into(), why: "vendor".into() });
                }
            }
        }
    }
    // Docker Desktop: virtual disks and internal WSL distributions
    if ncore.contains("docker") {
        for sub in ["Docker\\wsl\\disk\\docker_data.vhdx", "Docker\\wsl\\data\\ext4.vhdx", "Docker\\wsl\\main\\ext4.vhdx", "Docker\\wsl\\distro\\ext4.vhdx"] {
            let v = local.join(sub);
            if let Ok(md) = fs::metadata(&v) {
                list.push(Leftover { id: format!("x{}", list.len()), kind: "file".into(), target: v.to_string_lossy().to_string(), extra: "permanent".into(), size: Some(md.len()), conf: "revisar".into(), scope: "user".into(), why: "vhdx".into() });
            }
        }
        if let Ok(o) = std::process::Command::new("wsl.exe").args(["-l", "-q"]).output() {
            let w: Vec<u16> = o.stdout.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            for d in String::from_utf16_lossy(&w).lines().map(|l| l.trim().trim_matches('\0')).filter(|l| l.starts_with("docker-desktop")) {
                list.push(Leftover { id: format!("w{}", list.len()), kind: "wsl".into(), target: d.to_string(), extra: String::new(), size: None, conf: "seguro".into(), scope: "user".into(), why: "wsl".into() });
            }
        }
    }

    // Registry: vendor and product keys
    for (hk, label, base) in [(HKEY_CURRENT_USER, "HKCU", "Software"), (HKEY_LOCAL_MACHINE, "HKLM", "SOFTWARE"), (HKEY_LOCAL_MACHINE, "HKLM", "SOFTWARE\\WOW6432Node")] {
        let root = RegKey::predef(hk);
        let Ok(b) = root.open_subkey(base) else { continue };
        for k in b.enum_keys().flatten() {
            let scope = if label == "HKCU" { "user" } else { "machine" };
            if matches(&k) && !is_ms {
                list.push(Leftover { id: format!("r{}", list.len()), kind: "reg".into(), target: format!("{label}\\{base}\\{k}"), extra: String::new(), size: None, conf: "seguro".into(), scope: scope.into(), why: "name".into() });
            } else if !nvendor.is_empty() && norm(&k) == nvendor {
                let Ok(vk) = b.open_subkey(&k) else { continue };
                let subs: Vec<String> = vk.enum_keys().flatten().collect();
                for s in subs.iter().filter(|s| matches(s)) {
                    list.push(Leftover { id: format!("r{}", list.len()), kind: "reg".into(), target: format!("{label}\\{base}\\{k}\\{s}"), extra: String::new(), size: None, conf: if is_ms { "revisar".into() } else { "seguro".into() }, scope: scope.into(), why: "name".into() });
                }
                if subs.iter().any(|s| matches(s)) && !is_ms {
                    let only = subs.iter().all(|s| matches(s));
                    list.push(Leftover { id: format!("r{}", list.len()), kind: "reg".into(), target: format!("{label}\\{base}\\{k}"), extra: String::new(), size: None, conf: if only { "revisar".into() } else { "compartido".into() }, scope: scope.into(), why: "vendor".into() });
                }
            }
        }
    }

    // Services and drivers whose executable is in the program's folder
    if let Ok(svcs) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SYSTEM\\CurrentControlSet\\Services") {
        for name in svcs.enum_keys().flatten() {
            let Ok(k) = svcs.open_subkey(&name) else { continue };
            let image: String = k.get_value("ImagePath").unwrap_or_default();
            if image.is_empty() { continue; }
            let typ: u32 = k.get_value("Type").unwrap_or(0);
            let exe = exe_from_command(&image.replace("\\??\\", ""));
            let by_dir = inside(&exe);
            let display: String = k.get_value("DisplayName").unwrap_or_default();
            let by_name = !is_ms && (matches(&name) || (ncore.len() >= 5 && norm(&display).contains(&ncore)));
            if by_dir || by_name {
                list.push(Leftover { id: format!("s{}", list.len()), kind: if typ & 0x3 != 0 && typ < 0x10 { "drv".into() } else { "svc".into() }, target: name.clone(), extra: display, size: None, conf: if by_dir { "seguro".into() } else { "revisar".into() }, scope: "machine".into(), why: if by_dir { "install".into() } else { "name".into() } });
            }
        }
    }

    // Scheduled tasks
    for t in inventory::get(true).tasks {
        let exec = str_of(&t, "exec");
        let name = str_of(&t, "name");
        let by_dir = inside(&exe_from_command(&exec));
        let by_name = ncore.len() >= 4 && norm(&name).contains(&ncore);
        if by_dir || by_name {
            list.push(Leftover { id: format!("t{}", list.len()), kind: "task".into(), target: format!("{}{}", str_of(&t, "path"), name), extra: String::new(), size: None, conf: if by_dir { "seguro".into() } else { "revisar".into() }, scope: "machine".into(), why: if by_dir { "install".into() } else { "name".into() } });
        }
    }

    // Startup entries (registry and Startup folder)
    for e in startup::list() {
        let v: Value = serde_json::to_value(&e).unwrap_or(Value::Null);
        let src = str_of(&v, "source");
        if src != "run" && src != "folder" { continue; }
        let by_dir = inside(&str_of(&v, "path"));
        let by_name = ncore.len() >= 4 && norm(&str_of(&v, "name")).contains(&ncore);
        if by_dir || by_name {
            list.push(Leftover { id: format!("u{}", list.len()), kind: if src == "run" { "run".into() } else { "lnk".into() }, target: if src == "run" { str_of(&v, "target") } else { str_of(&v, "path") }, extra: format!("{}|{}", str_of(&v, "hive"), str_of(&v, "approved")), size: None, conf: if by_dir { "seguro".into() } else { "revisar".into() }, scope: if str_of(&v, "scope") == "user" { "user".into() } else { "machine".into() }, why: "startup".into() });
        }
    }

    // Start menu and desktop shortcuts
    let lnk_dirs: Vec<PathBuf> = [
        env_path("APPDATA").map(|p| p.join("Microsoft\\Windows\\Start Menu\\Programs")),
        env_path("ProgramData").map(|p| p.join("Microsoft\\Windows\\Start Menu\\Programs")),
        env_path("USERPROFILE").map(|p| p.join("Desktop")),
        env_path("PUBLIC").map(|p| p.join("Desktop")),
    ].into_iter().flatten().collect();
    for d in lnk_dirs {
        let mut stack = vec![d];
        while let Some(dd) = stack.pop() {
            let Ok(rd) = fs::read_dir(&dd) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if matches(&e.file_name().to_string_lossy()) { add_folder(&mut list, &mut seen, &p, "seguro", "shortcut"); } else { stack.push(p); }
                } else if p.extension().map(|x| x.eq_ignore_ascii_case("lnk")).unwrap_or(false) && ncore.len() >= 3 && norm(&p.file_stem().unwrap_or_default().to_string_lossy()).contains(&ncore) {
                    let key = p.to_string_lossy().to_lowercase();
                    if seen.insert(key) {
                        list.push(Leftover { id: format!("l{}", list.len()), kind: "lnk".into(), target: p.to_string_lossy().to_string(), extra: String::new(), size: None, conf: "seguro".into(), scope: scope_of(&p).into(), why: "shortcut".into() });
                    }
                }
            }
        }
    }

    // Firewall rules for programs in the install folder
    if let Some(d) = &dir {
        let ps = format!(
            "Get-NetFirewallApplicationFilter -ErrorAction SilentlyContinue | Where-Object {{ $_.Program -like '{}*' }} | Get-NetFirewallRule -ErrorAction SilentlyContinue | ForEach-Object {{ [pscustomobject]@{{ id = $_.Name; name = $_.DisplayName }} }} | ConvertTo-Json -Compress",
            d.to_string_lossy().replace('\'', "''")
        );
        for r in as_array(&powershell_json(&ps)) {
            list.push(Leftover { id: format!("w{}", list.len()), kind: "fw".into(), target: str_of(&r, "id"), extra: str_of(&r, "name"), size: None, conf: "seguro".into(), scope: "machine".into(), why: "install".into() });
        }
    }
    list
}

/* ---------- Official uninstaller ---------- */

fn still_installed(p: &Prog) -> bool {
    let Some((label, key)) = p.id.split_once(':') else { return false };
    let (hk, base) = match label {
        "HKLM" => (HKEY_LOCAL_MACHINE, "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        "HKLM32" => (HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        "HKCU" => (HKEY_CURRENT_USER, "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        _ => return false,
    };
    RegKey::predef(hk).open_subkey(format!("{base}\\{key}")).is_ok()
}

/// Runs the official uninstaller in the user's session (asks for UAC if needed) and waits for it to finish
/// Splits "program arguments" from an uninstall command line
fn split_cmd(c: &str) -> (String, String) {
    let c = expand_env(c.trim());
    if let Some(s) = c.strip_prefix('"') {
        if let Some(i) = s.find('"') {
            return (s[..i].to_string(), s[i + 1..].trim().to_string());
        }
    }
    let low = c.to_ascii_lowercase();
    if let Some(i) = low.find(".exe") {
        return (c[..i + 4].to_string(), c[i + 4..].trim().to_string());
    }
    match c.split_once(' ') {
        Some((a, b)) => (a.to_string(), b.trim().to_string()),
        None => (c, String::new()),
    }
}

/// Launches the uninstaller with UAC (Start-Process -Verb RunAs) and waits. Returns its exit code, or 1223 if cancelled.
fn run_elevated(line: &str, out: Out) -> Result<i32, String> {
    use std::os::windows::process::CommandExt;
    let (exe, args) = split_cmd(line);
    out(&format!("{exe} {args}  (UAC)"), "cmd");
    let script = if args.is_empty() {
        "try { $p = Start-Process -FilePath $env:HR_EXE -Verb RunAs -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode } catch { exit 1223 }"
    } else {
        "try { $p = Start-Process -FilePath $env:HR_EXE -ArgumentList $env:HR_ARGS -Verb RunAs -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode } catch { exit 1223 }"
    };
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("HR_EXE", &exe)
        .env("HR_ARGS", &args)
        .creation_flags(0x0800_0000)
        .status()
        .map_err(|e| e.to_string())?;
    Ok(status.code().unwrap_or(-1))
}

pub fn run(p: &Prog, out: Out) -> Result<bool, String> {
    let line = if p.source == "store" {
        let full = p.id.trim_start_matches("store:");
        format!("powershell -NoProfile -NonInteractive -Command \"Remove-AppxPackage -Package '{full}'\"")
    } else if p.method.to_lowercase().starts_with("msiexec") {
        format!("{} /qb", p.method)
    } else {
        p.method.clone()
    };
    if line.trim().is_empty() {
        return Err("no uninstaller".into());
    }
    let mut code = ops::exec(&line, out)?;
    // 740: the uninstaller requires administrator rights and cannot run unelevated; ask for UAC
    if code == 740 && p.source != "store" {
        code = run_elevated(&line, out)?;
    }
    out(&format!("  exit code {code}"), "dim");
    // 1223: UAC cancelled · 1602: the user cancelled msiexec
    if code == 1223 || code == 1602 {
        return Err("cancelled".into());
    }
    if p.source == "store" {
        return Ok(code == 0);
    }
    // Many uninstallers copy themselves to Temp and keep running in the background: wait for their registry entry to disappear.
    // If it ended with an error, wait only briefly: it was probably cancelled.
    let limit = Duration::from_secs(if code == 0 { 600 } else { 20 });
    let start = Instant::now();
    let mut last = 0;
    while still_installed(p) && start.elapsed() < limit {
        let s = start.elapsed().as_secs();
        if s / 15 != last { last = s / 15; out("  waiting for the uninstaller to finish…", "dim"); }
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(!still_installed(p))
}

/* ---------- Leftover removal ---------- */

fn backup_dir_user(batch: &str) -> PathBuf {
    env_path("APPDATA").unwrap_or_default().join("Headroom").join("Backups").join(batch)
}

/// User leftovers: Recycle Bin, HKCU registry (exported first), startup entries and WSL
pub fn remove_user(items: &[Leftover], batch: &str, out: Out) -> Value {
    let dir = backup_dir_user(batch);
    let _ = fs::create_dir_all(&dir);
    let mut manifest = vec![];
    let mut files = vec![];
    let mut permanent = vec![];
    for (i, it) in items.iter().enumerate() {
        match it.kind.as_str() {
            "file" | "lnk" => {
                if it.extra == "permanent" { permanent.push(it.target.clone()); } else { files.push(it.target.clone()); }
            }
            "reg" if it.target.starts_with("HKCU") => {
                let f = dir.join(format!("{i}.reg"));
                if ops::reg_export(&it.target, &f, out) && ops::reg_delete(&it.target, out) {
                    manifest.push(json!({ "kind": "reg", "file": f }));
                }
            }
            "run" => {
                let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags("Software\\Microsoft\\Windows\\CurrentVersion\\Run", KEY_READ | KEY_WRITE);
                if let Ok(k) = key {
                    let data: String = k.get_value(&it.target).unwrap_or_default();
                    if k.delete_value(&it.target).is_ok() {
                        out(&format!("  − HKCU Run · {}", it.target), "out");
                        manifest.push(json!({ "kind": "run", "name": it.target, "data": data }));
                    }
                }
            }
            "wsl" => {
                let _ = ops::exec(&format!("wsl --unregister {}", quote(&it.target)), out);
            }
            _ => {}
        }
    }
    if !files.is_empty() {
        if let Err(e) = ops::recycle(&files, out) { out(&format!("  Recycle Bin: {e}"), "warn"); }
    }
    for p in permanent {
        let r = if Path::new(&p).is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
        match r { Ok(_) => out(&format!("  permanently deleted: {p}"), "warn"), Err(e) => out(&format!("  {p}: {e}"), "warn") }
    }
    let _ = fs::write(dir.join("manifest.json"), serde_json::to_vec_pretty(&manifest).unwrap_or_default());
    json!({ "backup": dir })
}

/// Windows services and drivers, or ones signed by Microsoft: never removed
fn windows_component(image: &str, windir: &str) -> bool {
    let file = guard::image_file(&expand_env(image), windir);
    if file.is_empty() {
        return true;
    }
    let company = crate::verinfo::get(&file).company.to_lowercase();
    company.contains("microsoft") || (file.to_lowercase().starts_with(windir) && company.is_empty())
}

/// Machine leftovers (run by the helper service)
pub fn remove_machine(a: &Value, out: Out) -> Result<Value, String> {
    let batch: String = a["batch"].as_str().unwrap_or("batch").chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
    let items: Vec<Leftover> = serde_json::from_value(a["items"].clone()).map_err(|e| e.to_string())?;
    let qdir = ops::quarantine_root().join(&batch);
    let bdir = ops::backups_root().join(&batch);
    fs::create_dir_all(&bdir).map_err(|e| e.to_string())?;
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let mut manifest = vec![];
    for (i, it) in items.iter().enumerate() {
        if it.scope != "machine" || it.conf == "compartido" { continue; }
        // The client is not trusted: every target is checked here, whatever the app showed the user
        if let Some(why) = guard::refuse_machine_item(&it.kind, &it.target) {
            out(&format!("  refused ({why}): {}", it.target), "warn");
            continue;
        }
        match it.kind.as_str() {
            "file" | "lnk" => {
                if let Some(dst) = ops::quarantine(&it.target, &qdir, out) {
                    manifest.push(json!({ "kind": "file", "from": it.target, "to": dst }));
                }
            }
            "reg" if it.target.starts_with("HKLM") => {
                let f = bdir.join(format!("{i}.reg"));
                if ops::reg_export(&it.target, &f, out) && ops::reg_delete(&it.target, out) {
                    manifest.push(json!({ "kind": "reg", "file": f }));
                }
            }
            "svc" | "drv" => {
                let key = format!("HKLM\\SYSTEM\\CurrentControlSet\\Services\\{}", it.target);
                let image: String = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(format!("SYSTEM\\CurrentControlSet\\Services\\{}", it.target)).and_then(|k| k.get_value("ImagePath")).unwrap_or_default();
                let file = guard::image_file(&expand_env(&image), &windir);
                let company = if file.is_empty() { String::new() } else { crate::verinfo::get(&file).company };
                if ops::service_locked(&it.target, &company) || expand_env(&image).to_lowercase().contains(&(windir.clone() + "\\system32\\svchost")) || windows_component(&image, &windir) {
                    out(&format!("  protected service: {}", it.target), "warn");
                    continue;
                }
                let f = bdir.join(format!("{i}.reg"));
                ops::reg_export(&key, &f, out);
                let _ = ops::exec(&format!("sc.exe stop {}", quote(&it.target)), out);
                if ops::exec(&format!("sc.exe delete {}", quote(&it.target)), out).map(|c| c == 0).unwrap_or(false) {
                    manifest.push(json!({ "kind": "reg", "file": f }));
                }
            }
            "task" => {
                let f = bdir.join(format!("{i}.xml"));
                let _ = ops::exec(&format!("schtasks /Query /TN {} /XML > {}", quote(&it.target), quote(&f.to_string_lossy())), out);
                if ops::exec(&format!("schtasks /Delete /TN {} /F", quote(&it.target)), out).map(|c| c == 0).unwrap_or(false) {
                    manifest.push(json!({ "kind": "task", "name": it.target, "file": f }));
                }
            }
            "fw" => {
                let _ = ops::exec(&format!("powershell -NoProfile -NonInteractive -Command \"Remove-NetFirewallRule -Name '{}'\"", it.target), out);
            }
            "run" => {
                let (hive, sub) = it.extra.split_once('|').unwrap_or(("HKLM", "Run"));
                if hive != "HKLM" { continue; }
                let path = if sub == "Run32" { "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run" } else { "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run" };
                if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(path, KEY_READ | KEY_WRITE) {
                    let data: String = k.get_value(&it.target).unwrap_or_default();
                    if k.delete_value(&it.target).is_ok() {
                        out(&format!("  − HKLM Run · {}", it.target), "out");
                        manifest.push(json!({ "kind": "runlm", "path": path, "name": it.target, "data": data }));
                    }
                }
            }
            _ => {}
        }
    }
    let _ = fs::write(bdir.join("manifest.json"), serde_json::to_vec_pretty(&manifest).unwrap_or_default());
    Ok(json!({ "backup": bdir, "quarantine": qdir }))
}

/// Undoes a machine leftover removal: restores files from quarantine and imports the registry
pub fn restore_machine(batch: &str, out: Out) -> Result<Value, String> {
    let batch: String = batch.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
    let bdir = ops::backups_root().join(&batch);
    let manifest: Vec<Value> = fs::read_to_string(bdir.join("manifest.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).ok_or("no backup")?;
    for m in manifest.iter().rev() {
        match m["kind"].as_str() {
            Some("file") => {
                let (from, to) = (m["from"].as_str().unwrap_or(""), m["to"].as_str().unwrap_or(""));
                if let Some(parent) = Path::new(from).parent() { let _ = fs::create_dir_all(parent); }
                match fs::rename(to, from) { Ok(_) => out(&format!("  ← {from}"), "out"), Err(e) => out(&format!("  {from}: {e}"), "warn") }
            }
            Some("reg") => { let _ = ops::exec(&format!("reg import {}", quote(m["file"].as_str().unwrap_or(""))), out); }
            Some("task") => { let _ = ops::exec(&format!("schtasks /Create /TN {} /XML {} /F", quote(m["name"].as_str().unwrap_or("")), quote(m["file"].as_str().unwrap_or(""))), out); }
            Some("runlm") => {
                if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(m["path"].as_str().unwrap_or(""), KEY_WRITE) {
                    let _ = k.set_value(m["name"].as_str().unwrap_or(""), &m["data"].as_str().unwrap_or("").to_string());
                }
            }
            _ => {}
        }
    }
    Ok(Value::Null)
}

/// Undoes the user part: imports the registry and restores startup entries (the files are in the Recycle Bin)
pub fn restore_user(batch: &str, out: Out) -> Result<(), String> {
    let dir = backup_dir_user(batch);
    let manifest: Vec<Value> = fs::read_to_string(dir.join("manifest.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    for m in manifest {
        match m["kind"].as_str() {
            Some("reg") => { let _ = ops::exec(&format!("reg import {}", quote(m["file"].as_str().unwrap_or(""))), out); }
            Some("run") => {
                if let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run") {
                    let _ = k.set_value(m["name"].as_str().unwrap_or(""), &m["data"].as_str().unwrap_or("").to_string());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_reduced_to_the_product_name() {
        assert_eq!(core_name("Blender 4.2 (x64)"), "Blender");
        assert_eq!(core_name("Docker Desktop"), "Docker Desktop");
        assert_eq!(core_name("Microsoft Visual C++ 2015-2022 Redistributable (x64)"), "Microsoft Visual C++");
        assert_eq!(core_name("VLC v3.0.20"), "VLC");
        assert_eq!(core_name("7-Zip 23.01"), "7-Zip 23.01", "a name that starts with a digit is kept whole");
        assert_eq!(core_name(""), "");
    }

    #[test]
    fn vendor_is_the_first_word_of_the_publisher() {
        assert_eq!(vendor_of("Docker Inc."), "Docker");
        assert_eq!(vendor_of("Microsoft Corporation"), "Microsoft");
        assert_eq!(vendor_of("Razer, Inc"), "Razer");
        assert_eq!(vendor_of(""), "");
    }

    #[test]
    fn norm_keeps_only_letters_and_digits_in_lowercase() {
        assert_eq!(norm("Docker Desktop!"), "dockerdesktop");
        assert_eq!(norm("7-Zip"), "7zip");
        assert_eq!(norm("  "), "");
    }

    #[test]
    fn uninstall_command_lines_are_split_into_program_and_arguments() {
        assert_eq!(split_cmd("\"C:\\Program Files\\A\\unins000.exe\" /SILENT"), ("C:\\Program Files\\A\\unins000.exe".into(), "/SILENT".into()));
        assert_eq!(split_cmd("MsiExec.exe /X{GUID}"), ("MsiExec.exe".into(), "/X{GUID}".into()));
        assert_eq!(split_cmd("C:\\My Apps\\u.exe -q"), ("C:\\My Apps\\u.exe".into(), "-q".into()));
        assert_eq!(split_cmd("setup"), ("setup".into(), "".into()));
        assert_eq!(split_cmd("\"C:\\x\\u.exe\""), ("C:\\x\\u.exe".into(), "".into()));
    }
}
