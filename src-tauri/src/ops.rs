// Operations that change the system. Used by the app (user scope) and the helper service
// (machine scope). Each one validates its arguments: blocklist, protected paths.
use crate::util::{expand_env, file_len, ATTR_REPARSE};
use std::{
    collections::HashSet,
    fs,
    io::{BufRead, BufReader},
    os::windows::{fs::MetadataExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, BOOL, HANDLE, HWND, LPARAM},
    System::Threading::{OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE},
    UI::{
        Shell::{SHEmptyRecycleBinW, SHFileOperationW, SHFILEOPSTRUCTW},
        WindowsAndMessaging::{EnumWindows, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, GW_OWNER, WM_CLOSE},
    },
};
use winreg::{enums::*, RegKey, RegValue};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Live output: (text, kind) where kind is cmd, out, ok, warn or dim
pub type Out<'a> = &'a mut dyn FnMut(&str, &str);

/* ---------- Blocklists (also enforced in the helper service) ---------- */

const CRITICAL: &[&str] = &[
    "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe",
    "memory compression", "secure system", "fontdrvhost.exe", "dwm.exe", "sgrmbroker.exe", "msmpeng.exe", "nissrv.exe",
    "mpdefendercoreservice.exe", "securityhealthservice.exe", "mssense.exe", "wudfhost.exe", "audiodg.exe", "spoolsv.exe",
    "svchost.exe", "explorer.exe", "headroom.exe",
];

pub fn process_locked(exe: &str) -> bool {
    let e = exe.to_lowercase();
    CRITICAL.contains(&e.as_str())
        || (e.starts_with("ep") && e.ends_with("service.exe"))
        || ["epconsole.exe", "bdredline.exe", "bdservicehost.exe", "bdagent.exe", "vsserv.exe", "bdntwrk.exe", "updatesrv.exe"].contains(&e.as_str())
}

pub fn service_locked(name: &str, company: &str) -> bool {
    let n = name.to_lowercase();
    company.to_lowercase().contains("bitdefender")
        || ["windefend", "wdnissvc", "sense", "mdcoresvc", "securityhealthservice", "wscsvc", "mpssvc", "headroomhelper"].contains(&n.as_str())
        || (n.starts_with("ep") && (n.ends_with("service") || n == "epredline"))
}

/// Paths that are never deleted: drive roots, Windows and base profile folders.
/// Checks the path as given and its canonical form (no "..", 8.3 short names or links).
pub fn path_protected(p: &Path) -> bool {
    if p.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return true;
    }
    let s = p.to_string_lossy();
    if s.contains('/') || s.starts_with("\\\\") {
        return true;
    }
    if path_protected_raw(p) {
        return true;
    }
    match fs::canonicalize(p) {
        Ok(c) => {
            let cs = c.to_string_lossy().to_string();
            match cs.strip_prefix("\\\\?\\") {
                Some(rest) if !rest.starts_with("UNC\\") => path_protected_raw(Path::new(rest)),
                _ => true,
            }
        }
        // If it does not exist, there is nothing to delete; if it cannot be resolved, it is protected
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

fn path_protected_raw(p: &Path) -> bool {
    let s = p.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string();
    if s.len() <= 3 || !p.is_absolute() {
        return true;
    }
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let allowed_in_windows = [format!("{windir}\\softwaredistribution\\download"), format!("{windir}\\temp")];
    if s == windir || (s.starts_with(&(windir.clone() + "\\")) && !allowed_in_windows.iter().any(|a| s == *a || s.starts_with(&(a.clone() + "\\")))) {
        return true;
    }
    let pf = std::env::var("ProgramFiles").unwrap_or_default().to_lowercase();
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_default().to_lowercase();
    let pd = std::env::var("ProgramData").unwrap_or_default().to_lowercase();
    let users = format!("{}\\users", &windir[..2]);
    if [pf.as_str(), pf86.as_str(), pd.as_str(), users.as_str()].contains(&s.as_str()) {
        return true;
    }
    // C:\Users\<x>, AppData and its three folders
    if let Some(rest) = s.strip_prefix(&(users + "\\")) {
        let parts: Vec<&str> = rest.split('\\').collect();
        if parts.len() == 1 || (parts.len() == 2 && parts[1] == "appdata") || (parts.len() == 3 && parts[1] == "appdata" && ["local", "roaming", "locallow"].contains(&parts[2])) {
            return true;
        }
    }
    false
}

/* ---------- Commands with live output ---------- */

/// Runs a command line with cmd.exe in UTF-8 and streams its output line by line
pub fn exec(line: &str, out: Out) -> Result<i32, String> {
    out(line, "cmd");
    let mut child = Command::new("cmd.exe")
        .raw_arg(format!("/d /s /c \"chcp 65001>nul & {line}\""))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    let (tx, rx) = mpsc::channel::<(String, &'static str)>();
    let so = child.stdout.take().unwrap();
    let se = child.stderr.take().unwrap();
    let t1 = { let tx = tx.clone(); std::thread::spawn(move || for l in BufReader::new(so).split(b'\n').flatten() { let _ = tx.send((String::from_utf8_lossy(&l).trim_end().to_string(), "out")); }) };
    let t2 = std::thread::spawn(move || for l in BufReader::new(se).split(b'\n').flatten() { let _ = tx.send((String::from_utf8_lossy(&l).trim_end().to_string(), "warn")); });
    for (l, k) in rx {
        // DISM-style progress bars rewrite the line with \r: show the latest state
        let l = l.rsplit('\r').next().unwrap_or("").to_string();
        if !l.trim().is_empty() {
            out(&format!("  {l}"), k);
        }
    }
    let _ = t1.join();
    let _ = t2.join();
    let code = child.wait().map_err(|e| e.to_string())?.code().unwrap_or(-1);
    Ok(code)
}

/// Strips anything that could break out of quotes in cmd.exe: quotes, %, line breaks and nulls
pub fn clean_arg(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '"' | '%' | '\r' | '\n' | '\0')).collect()
}

/// Safe argument for a cmd.exe command line
pub fn quote(s: &str) -> String {
    let c = clean_arg(s);
    if c.chars().any(|x| matches!(x, ' ' | '&' | '|' | '<' | '>' | '^' | '(' | ')' | ',' | ';' | '=')) { format!("\"{c}\"") } else { c }
}

/* ---------- Processes ---------- */

struct Wins {
    pids: HashSet<u32>,
    hwnds: Vec<HWND>,
}

unsafe extern "system" fn enum_cb(h: HWND, l: LPARAM) -> BOOL {
    let w = &mut *(l as *mut Wins);
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, &mut pid);
    if w.pids.contains(&pid) && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
        w.hwnds.push(h);
    }
    1
}

fn alive(pid: u32) -> bool {
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let running = WaitForSingleObject(h, 0) != 0;
        CloseHandle(h);
        running
    }
}

/// Graceful close: WM_CLOSE to the main windows, then wait. Returns the processes still running.
pub fn close_graceful(pids: &[u32], timeout: Duration, out: Out) -> Vec<u32> {
    let mut w = Wins { pids: pids.iter().copied().collect(), hwnds: vec![] };
    unsafe { EnumWindows(Some(enum_cb), &mut w as *mut Wins as LPARAM) };
    out(&format!("  WM_CLOSE → {} window(s)", w.hwnds.len()), "out");
    for h in &w.hwnds {
        unsafe { PostMessageW(*h, WM_CLOSE, 0, 0) };
    }
    let start = Instant::now();
    let mut last = usize::MAX;
    loop {
        let left: Vec<u32> = pids.iter().copied().filter(|p| alive(*p)).collect();
        if left.len() != last {
            out(&format!("  {}/{}", pids.len() - left.len(), pids.len()), "out");
            last = left.len();
        }
        if left.is_empty() || start.elapsed() > timeout {
            return left;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Force close. Returns the ones that could not be terminated (no permission).
pub fn kill(pids: &[u32]) -> Vec<u32> {
    let mut failed = vec![];
    for &pid in pids {
        unsafe {
            let h: HANDLE = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if h.is_null() || TerminateProcess(h, 1) == 0 {
                failed.push(pid);
            }
            if !h.is_null() {
                CloseHandle(h);
            }
        }
    }
    failed
}

/* ---------- Windows startup ---------- */

const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";
const SAD: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\SystemAppData";

fn hive(h: &str) -> RegKey {
    RegKey::predef(if h == "HKLM" { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
}

pub fn approved_enabled(h: &str, sub: &str, value: &str) -> bool {
    hive(h).open_subkey(format!("{APPROVED}\\{sub}"))
        .and_then(|k| k.get_raw_value(value))
        .map(|v| v.bytes.first().map(|b| b % 2 == 0).unwrap_or(true))
        .unwrap_or(true)
}

/// Enables or disables a startup entry the same way Task Manager does. Returns the previous state.
pub fn startup_set(source: &str, h: &str, sub: &str, target: &str, enabled: bool, out: Out) -> Result<bool, String> {
    match source {
        "run" | "folder" => {
            let prev = approved_enabled(h, sub, target);
            let (key, _) = hive(h).create_subkey(format!("{APPROVED}\\{sub}")).map_err(|e| e.to_string())?;
            let mut bytes = vec![if enabled { 0x02 } else { 0x03 }, 0, 0, 0];
            let ft: u64 = if enabled { 0 } else {
                SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos() as u64 / 100 + 116_444_736_000_000_000).unwrap_or(0)
            };
            bytes.extend_from_slice(&ft.to_le_bytes());
            out(&format!("reg add \"{h}\\{APPROVED}\\{sub}\" /v \"{target}\" /t REG_BINARY"), "cmd");
            key.set_raw_value(target, &RegValue { bytes, vtype: REG_BINARY }).map_err(|e| e.to_string())?;
            Ok(prev)
        }
        "task" => {
            let code = exec(&format!("schtasks /Change /TN {} {}", quote(target), if enabled { "/Enable" } else { "/Disable" }), out)?;
            if code == 0 { Ok(!enabled) } else { Err(format!("schtasks: {code}")) }
        }
        "store" => {
            let (family, task) = target.split_once('\\').ok_or("store")?;
            let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(format!("{SAD}\\{family}\\{task}"), KEY_READ | KEY_WRITE).map_err(|e| e.to_string())?;
            let prev: u32 = key.get_value("State").unwrap_or(2);
            out(&format!("reg add \"HKCU\\…\\SystemAppData\\{family}\\{task}\" /v State /d {}", if enabled { 2 } else { 1 }), "cmd");
            key.set_value("State", &(if enabled { 2u32 } else { 1u32 })).map_err(|e| e.to_string())?;
            Ok(prev == 2 || prev == 4)
        }
        _ => Err("source".into()),
    }
}

/* ---------- Services ---------- */

/// Changes the start type (auto, delayed, manual) with sc.exe. Requires administrator.
pub fn service_start(name: &str, start: &str, out: Out) -> Result<(), String> {
    let mode = match start { "auto" => "auto", "delayed" => "delayed-auto", "manual" => "demand", "disabled" => "disabled", _ => return Err("start".into()) };
    let code = exec(&format!("sc.exe config {} start= {mode}", quote(name)), out)?;
    if code == 0 { Ok(()) } else { Err(format!("sc.exe: {code}")) }
}

/* ---------- Files ---------- */

fn try_remove_file(p: &Path) -> bool {
    // Exclusive open: if another process has the file open, it fails and the file is skipped
    if fs::OpenOptions::new().read(true).share_mode(0).open(p).is_err() {
        return false;
    }
    fs::remove_file(p).is_ok()
}

/// Deletes files older than `days` days under `root`, skipping those that are open
pub fn delete_old(root: &Path, days: u64, out: Out) -> u64 {
    // A folder only has to be called "Temp" to skip this check if we trusted its name: use the same rules for all
    if path_protected(root) {
        out("  protected path", "warn");
        return 0;
    }
    // A junction would make the cleanup walk (and delete from) a different folder
    if fs::symlink_metadata(root).map(|m| m.file_attributes() & ATTR_REPARSE != 0).unwrap_or(false) {
        out("  the folder is a link: skipped", "warn");
        return 0;
    }
    let limit = SystemTime::now() - Duration::from_secs(days * 86400);
    let (mut freed, mut n, mut skipped) = (0u64, 0u64, 0u64);
    let mut dirs = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(md) = e.metadata() else { continue };
            if md.file_attributes() & ATTR_REPARSE != 0 {
                continue;
            }
            let p = e.path();
            if md.is_dir() {
                stack.push(p.clone());
                dirs.push(p);
            } else if md.modified().map(|t| t < limit).unwrap_or(false) {
                let sz = file_len(&md);
                if try_remove_file(&p) {
                    freed += sz;
                    n += 1;
                    if sz > 512 * 1024 * 1024 {
                        out(&format!("  − {}", p.display()), "out");
                    }
                } else {
                    skipped += 1;
                }
            }
        }
    }
    // Folders left empty, deepest first
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        let _ = fs::remove_dir(&d);
    }
    out(&format!("  files: {n} · skipped (in use): {skipped}"), "dim");
    freed
}

/// Expands a pattern with '*' in folder components (for example, browser profiles)
pub fn expand_glob(pattern: &str) -> Vec<PathBuf> {
    let full = expand_env(pattern);
    let mut acc = vec![PathBuf::new()];
    for (i, comp) in full.split('\\').enumerate() {
        let mut next = vec![];
        for base in &acc {
            if comp == "*" {
                if let Ok(rd) = fs::read_dir(base) {
                    for e in rd.flatten() {
                        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                            next.push(e.path());
                        }
                    }
                }
            } else if i == 0 {
                next.push(PathBuf::from(format!("{comp}\\")));
            } else {
                next.push(base.join(comp));
            }
        }
        acc = next;
    }
    acc.into_iter().filter(|p| p.exists()).collect()
}

/// Empties the contents of folders (without deleting the folder), skipping open files
pub fn delete_contents(patterns: &[String], out: Out) -> u64 {
    let mut freed = 0;
    for pat in patterns {
        for root in expand_glob(pat) {
            if path_protected(&root) {
                out(&format!("  protected path: {}", root.display()), "warn");
                continue;
            }
            let before = freed;
            let mut stack = vec![root.clone()];
            let mut dirs = vec![];
            while let Some(d) = stack.pop() {
                let Ok(rd) = fs::read_dir(&d) else { continue };
                for e in rd.flatten() {
                    let Ok(md) = e.metadata() else { continue };
                    if md.file_attributes() & ATTR_REPARSE != 0 {
                        continue;
                    }
                    if md.is_dir() {
                        stack.push(e.path());
                        dirs.push(e.path());
                    } else {
                        let sz = file_len(&md);
                        if try_remove_file(&e.path()) {
                            freed += sz;
                        }
                    }
                }
            }
            dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
            for d in dirs {
                let _ = fs::remove_dir(&d);
            }
            out(&format!("  {}  −{:.2} GB", root.display(), (freed - before) as f64 / 1073741824.0), "out");
        }
    }
    freed
}

pub fn dir_bytes(p: &Path) -> u64 {
    crate::util::dir_size(p).size
}

/// Deletes whole folders (for example node_modules). Only accepts unprotected paths.
pub fn delete_dirs(paths: &[String], must_end_with: Option<&str>, out: Out) -> u64 {
    let mut freed = 0;
    for p in paths {
        let path = PathBuf::from(p);
        if path_protected(&path) || must_end_with.map(|s| !p.to_lowercase().ends_with(s)).unwrap_or(false) {
            out(&format!("  path not allowed: {p}"), "warn");
            continue;
        }
        let sz = dir_bytes(&path);
        match fs::remove_dir_all(&path) {
            Ok(_) => { freed += sz; out(&format!("  − {p}"), "out"); }
            Err(e) => out(&format!("  {p}: {e}"), "warn"),
        }
    }
    freed
}

/// Sends files or folders to the current user's Recycle Bin
pub fn recycle(paths: &[String], out: Out) -> Result<(), String> {
    let mut list: Vec<u16> = vec![];
    for p in paths {
        if path_protected(Path::new(p)) {
            out(&format!("  protected path: {p}"), "warn");
            continue;
        }
        list.extend(p.encode_utf16());
        list.push(0);
        out(&format!("  → Recycle Bin: {p}"), "out");
    }
    if list.is_empty() {
        return Ok(());
    }
    list.push(0);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = 3; // FO_DELETE
    op.pFrom = list.as_ptr();
    op.fFlags = 0x0040 | 0x0010 | 0x0004 | 0x0400; // ALLOWUNDO | NOCONFIRMATION | SILENT | NOERRORUI
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 { Ok(()) } else { Err(format!("SHFileOperation {r}")) }
}

pub fn empty_recycle_bin(out: Out) -> Result<(), String> {
    out("Clear-RecycleBin", "cmd");
    let r = unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), 1 | 2 | 4) };
    // 0x8000FFFF is returned when the Recycle Bin was already empty
    if r >= 0 || r as u32 == 0x8000_FFFF { Ok(()) } else { Err(format!("SHEmptyRecycleBin {r:#x}")) }
}

/// Compacts virtual disks with diskpart (requires administrator and that nothing is using them)
pub fn compact_vhdx(paths: &[String], out: Out) -> u64 {
    let mut freed = 0;
    for p in paths {
        let lower = p.to_lowercase();
        let ok_place = lower.contains("\\appdata\\local\\docker\\") || lower.contains("\\appdata\\local\\packages\\") || lower.contains("\\appdata\\local\\wsl\\");
        let traversal = Path::new(p).components().any(|c| matches!(c, Component::ParentDir | Component::CurDir));
        if !lower.ends_with(".vhdx") || !ok_place || traversal || p.chars().any(|c| c == '"' || c.is_control()) || !Path::new(p).is_file() {
            out(&format!("  disk not allowed: {p}"), "warn");
            continue;
        }
        let before = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        // The script goes in Headroom's folder (administrators only) with a new name every time
        let dir = quarantine_root().parent().map(|d| d.join("tmp")).unwrap_or_else(std::env::temp_dir);
        let _ = fs::create_dir_all(&dir);
        let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let script = dir.join(format!("compact-{}-{nanos}.txt", std::process::id()));
        let body = format!("select vdisk file=\"{p}\"\r\nattach vdisk readonly\r\ncompact vdisk\r\ndetach vdisk\r\n");
        let written = fs::OpenOptions::new().write(true).create_new(true).open(&script).and_then(|mut f| std::io::Write::write_all(&mut f, body.as_bytes()));
        if written.is_err() {
            continue;
        }
        let _ = exec(&format!("diskpart /s {}", quote(&script.to_string_lossy())), out);
        let _ = fs::remove_file(&script);
        let after = fs::metadata(p).map(|m| m.len()).unwrap_or(before);
        out(&format!("  {}: {:.1} GB → {:.1} GB", Path::new(p).file_name().unwrap_or_default().to_string_lossy(), before as f64 / 1073741824.0, after as f64 / 1073741824.0), "ok");
        freed += before.saturating_sub(after);
    }
    freed
}

/* ---------- Backup and uninstall leftovers (machine) ---------- */

pub fn restore_point(desc: &str, out: Out) -> Result<(), String> {
    let d: String = clean_arg(desc).chars().filter(|c| *c != '\'').take(200).collect();
    let code = exec(&format!("powershell -NoProfile -NonInteractive -Command \"Checkpoint-Computer -Description '{d}' -RestorePointType APPLICATION_UNINSTALL -ErrorAction Stop\""), out)?;
    if code == 0 { Ok(()) } else { Err("restore point".into()) }
}

pub fn reg_export(key: &str, file: &Path, out: Out) -> bool {
    exec(&format!("reg export {} {} /y", quote(key), quote(&file.to_string_lossy())), out).map(|c| c == 0).unwrap_or(false)
}

/// Only vendor or product keys: HKxx\SOFTWARE[\WOW6432Node]\Vendor[\Product]
pub fn reg_key_allowed(key: &str) -> bool {
    let k = key.to_uppercase();
    if k.contains("..") || k.contains('"') || k.chars().any(|c| c.is_control()) {
        return false;
    }
    let parts: Vec<&str> = k.split('\\').collect();
    if parts.len() < 3 || !(parts[0] == "HKLM" || parts[0] == "HKCU") || parts[1] != "SOFTWARE" || parts.iter().any(|p| p.trim().is_empty()) {
        return false;
    }
    let rest = if parts[2] == "WOW6432NODE" { &parts[3..] } else { &parts[2..] };
    if rest.is_empty() || rest.len() > 2 {
        return false;
    }
    const BASE: &[&str] = &["CLASSES", "POLICIES", "CLIENTS", "REGISTEREDAPPLICATIONS", "WOW6432NODE", "ODBC", "WINDOWS", "SETUP", "SYSTEM", "MICROSOFT"];
    const MS: &[&str] = &["OFFICE", "CRYPTOGRAPHY", ".NETFRAMEWORK", "NET FRAMEWORK SETUP", "ACTIVE SETUP", "COM3", "OLE", "RPC", "WBEM", "CTF", "INPUT", "SECURITYMANAGER", "EDGEUPDATE", "EDGE", "EDGEWEBVIEW", "VISUALSTUDIO", "DEVDIV", "VCREDIST", "MSBUILD", "SQMCLIENT", "CLOUDSTORE", "TERMINAL SERVER CLIENT"];
    if rest[0] == "MICROSOFT" {
        // Under Microsoft, only specific product keys (Teams, OneDrive…), never Windows or shared components
        return rest.len() == 2 && !rest[1].starts_with("WINDOWS") && !MS.contains(&rest[1]);
    }
    !BASE.contains(&rest[0])
}

pub fn reg_delete(key: &str, out: Out) -> bool {
    if !reg_key_allowed(key) {
        out(&format!("  protected key: {key}"), "warn");
        return false;
    }
    exec(&format!("reg delete {} /f", quote(key)), out).map(|c| c == 0).unwrap_or(false)
}

/// Moves to Headroom's quarantine (same drive: it is a rename). Returns the destination path.
pub fn quarantine(path: &str, batch: &Path, out: Out) -> Option<String> {
    let src = PathBuf::from(path);
    if path_protected(&src) || !src.exists() {
        out(&format!("  path not allowed: {path}"), "warn");
        return None;
    }
    let _ = fs::create_dir_all(batch);
    let safe: String = path.chars().map(|c| if c == '\\' || c == ':' { '_' } else { c }).collect();
    let dst = batch.join(safe);
    match fs::rename(&src, &dst) {
        Ok(_) => { out(&format!("  → quarantine: {path}"), "out"); Some(dst.to_string_lossy().to_string()) }
        Err(e) => { out(&format!("  {path}: {e}"), "warn"); None }
    }
}

pub fn quarantine_root() -> PathBuf {
    PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into())).join("Headroom").join("Quarantine")
}

pub fn backups_root() -> PathBuf {
    PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into())).join("Headroom").join("Backups")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn windir() -> String {
        std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())
    }

    /// A folder inside the user's temp folder that is removed when the test ends
    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!("headroom-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
        fn join(&self, s: &str) -> PathBuf {
            self.0.join(s)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(p: &Path, bytes: usize, age_days: u64) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![b'x'; bytes]).unwrap();
        let t = SystemTime::now() - Duration::from_secs(age_days * 86400);
        fs::OpenOptions::new().write(true).open(p).unwrap().set_modified(t).unwrap();
    }

    fn junction(link: &Path, target: &Path) {
        let st = Command::new("cmd.exe").args(["/c", "mklink", "/J"]).arg(link).arg(target).creation_flags(CREATE_NO_WINDOW).output().unwrap();
        assert!(st.status.success(), "mklink failed: {}", String::from_utf8_lossy(&st.stdout));
    }

    fn collect(f: impl FnOnce(Out) -> u64) -> (u64, Vec<String>) {
        let mut lines = vec![];
        let r = f(&mut |t: &str, _k: &str| lines.push(t.to_string()));
        (r, lines)
    }

    /* ---------- block lists ---------- */

    #[test]
    fn critical_processes_are_locked_in_any_case() {
        for e in ["lsass.exe", "LSASS.EXE", "csrss.exe", "winlogon.exe", "svchost.exe", "explorer.exe", "headroom.exe", "msmpeng.exe", "System", "Memory Compression"] {
            assert!(process_locked(e), "{e}");
        }
    }

    #[test]
    fn antivirus_processes_are_locked() {
        for e in ["epsecurityservice.exe", "epprotectedservice.exe", "epintegrationservice.exe", "epupdateservice.exe", "bdagent.exe", "vsserv.exe", "bdredline.exe"] {
            assert!(process_locked(e), "{e}");
        }
    }

    #[test]
    fn ordinary_processes_are_not_locked() {
        for e in ["notepad.exe", "chrome.exe", "code.exe", "spotify.exe", "epicgameslauncher.exe", ""] {
            assert!(!process_locked(e), "{e}");
        }
    }

    #[test]
    fn protected_services() {
        assert!(service_locked("WinDefend", ""));
        assert!(service_locked("windefend", "Microsoft Corporation"));
        assert!(service_locked("MpsSvc", ""));
        assert!(service_locked("HeadroomHelper", ""));
        assert!(service_locked("EPSecurityService", ""));
        assert!(service_locked("AnythingAtAll", "Bitdefender SRL"));
        assert!(!service_locked("AnyDesk", "philandro Software GmbH"));
        assert!(!service_locked("LogiOptionsPlus", "Logitech"));
    }

    #[test]
    fn block_lists_match_the_shared_cases() {
        // The same file is used by the TypeScript tests (src/kb.test.ts)
        let v: serde_json::Value = serde_json::from_str(include_str!("../../test-data/blocklist-cases.json")).unwrap();
        for e in v["lockedProcesses"].as_array().unwrap() {
            assert!(process_locked(e.as_str().unwrap()), "{e}");
        }
        for e in v["unlockedProcesses"].as_array().unwrap() {
            assert!(!process_locked(e.as_str().unwrap()), "{e}");
        }
        for e in v["lockedServices"].as_array().unwrap() {
            assert!(service_locked(e["name"].as_str().unwrap(), e["company"].as_str().unwrap()), "{e}");
        }
        for e in v["unlockedServices"].as_array().unwrap() {
            assert!(!service_locked(e["name"].as_str().unwrap(), e["company"].as_str().unwrap()), "{e}");
        }
    }

    /* ---------- command arguments ---------- */

    #[test]
    fn clean_arg_removes_what_can_break_out_of_quotes() {
        assert_eq!(clean_arg("a\"b%c\r\nd\0e"), "abcde");
        assert_eq!(clean_arg("C:\\Program Files\\App"), "C:\\Program Files\\App");
    }

    #[test]
    fn quote_wraps_only_when_needed_and_never_leaves_a_quote_open() {
        assert_eq!(quote("simple"), "simple");
        assert_eq!(quote("C:\\Program Files\\App"), "\"C:\\Program Files\\App\"");
        for s in ["a&b", "a|b", "a>b", "a<b", "a^b", "a(b)", "a,b", "a;b", "a=b", "x\" & calc.exe & \"", "x%PATH%y", "x\r\ny & del z"] {
            let q = quote(s);
            let quotes = q.matches('"').count();
            assert!(quotes == 0 || (quotes == 2 && q.starts_with('"') && q.ends_with('"')), "{s:?} -> {q:?}");
            let inner = q.trim_matches('"');
            assert!(!inner.contains('%') && !inner.contains('\r') && !inner.contains('\n') && !inner.contains('"'), "{s:?} -> {q:?}");
        }
    }

    /* ---------- registry keys ---------- */

    #[test]
    fn registry_keys_of_vendors_are_allowed() {
        for k in ["HKLM\\SOFTWARE\\Vendor", "HKCU\\Software\\Vendor\\Product", "HKLM\\SOFTWARE\\WOW6432Node\\Vendor", "hklm\\software\\vendor", "HKLM\\SOFTWARE\\Microsoft\\Teams"] {
            assert!(reg_key_allowed(k), "{k}");
        }
    }

    #[test]
    fn registry_keys_of_windows_and_shared_components_are_refused() {
        for k in [
            "HKLM\\SOFTWARE",
            "HKLM\\SOFTWARE\\Microsoft",
            "HKLM\\SOFTWARE\\Microsoft\\Windows",
            "HKLM\\SOFTWARE\\Microsoft\\Windows NT",
            "HKLM\\SOFTWARE\\Microsoft\\Windows Defender",
            "HKLM\\SOFTWARE\\Microsoft\\Office",
            "HKLM\\SOFTWARE\\Microsoft\\.NETFramework",
            "HKLM\\SOFTWARE\\Classes",
            "HKLM\\SOFTWARE\\Policies",
            "HKLM\\SOFTWARE\\WOW6432Node",
            "HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows",
            "HKLM\\SYSTEM\\CurrentControlSet\\Services\\x",
            "HKCR\\Vendor",
            "HKU\\.DEFAULT\\Software\\Vendor",
            "HKLM\\SOFTWARE\\Vendor\\A\\B",
            "HKLM\\SOFTWARE\\..\\SYSTEM",
            "HKLM\\SOFTWARE\\\\Vendor",
            "HKLM\\SOFTWARE\\Vendor\"",
            "HKLM\\SOFTWARE\\Vendor\n",
            "",
        ] {
            assert!(!reg_key_allowed(k), "{k:?}");
        }
    }

    /* ---------- protected paths ---------- */

    #[test]
    fn system_folders_are_protected() {
        let w = windir();
        let sys = w.chars().take(2).collect::<String>();
        for p in [
            format!("{sys}\\"),
            sys.clone(),
            w.clone(),
            format!("{w}\\"),
            format!("{w}\\System32"),
            format!("{w}\\System32\\drivers"),
            format!("{sys}\\Program Files"),
            format!("{sys}\\Program Files (x86)"),
            format!("{sys}\\ProgramData"),
            format!("{sys}\\Users"),
            format!("{sys}\\Users\\bob"),
            format!("{sys}\\Users\\bob\\AppData"),
            format!("{sys}\\Users\\bob\\AppData\\Local"),
            format!("{sys}\\Users\\bob\\AppData\\Roaming"),
            format!("{sys}\\Users\\bob\\AppData\\LocalLow"),
        ] {
            assert!(path_protected(Path::new(&p)), "{p}");
        }
    }

    #[test]
    fn case_and_trailing_characters_do_not_unprotect_a_path() {
        let w = windir();
        for p in [w.to_uppercase(), w.to_lowercase(), format!("{w}\\"), format!("{w}\\\\"), format!("{w}."), format!("{w}\\System32.")] {
            assert!(path_protected(Path::new(&p)), "{p}");
        }
    }

    #[test]
    fn dot_dot_slashes_relative_and_network_paths_are_refused() {
        let w = windir();
        let sys = w.chars().take(2).collect::<String>();
        for p in [
            format!("{sys}\\Users\\bob\\..\\..\\Windows"),
            format!("{w}\\Temp\\..\\System32"),
            format!("{sys}/Windows/System32"),
            "relative\\path".to_string(),
            ".\\here".to_string(),
            "\\\\server\\share\\folder".to_string(),
            format!("\\\\?\\{w}"),
            "\\\\?\\UNC\\server\\share".to_string(),
            "".to_string(),
        ] {
            assert!(path_protected(Path::new(&p)), "{p:?}");
        }
    }

    #[test]
    fn short_names_of_protected_folders_are_resolved() {
        // C:\PROGRA~1 is the 8.3 name of Program Files; only checked where the PC has short names turned on
        let sys = windir().chars().take(2).collect::<String>();
        let short = PathBuf::from(format!("{sys}\\PROGRA~1"));
        if short.exists() {
            assert!(path_protected(&short));
        }
    }

    #[test]
    fn a_junction_to_a_protected_folder_is_protected() {
        let t = TempDir::new();
        let link = t.join("link");
        junction(&link, Path::new(&windir()));
        assert!(path_protected(&link));
        assert!(path_protected(&link.join("System32")));
    }

    #[test]
    fn temp_folders_and_missing_paths_are_not_protected() {
        let t = TempDir::new();
        assert!(!path_protected(&t.0));
        assert!(!path_protected(&t.join("does-not-exist")));
        assert!(!path_protected(Path::new(&format!("{}\\Temp", windir()))));
    }

    /* ---------- delete_old ---------- */

    #[test]
    fn delete_old_removes_old_files_keeps_new_ones_and_reports_the_size() {
        let t = TempDir::new();
        write(&t.join("old.txt"), 100, 30);
        write(&t.join("sub\\old2.txt"), 50, 30);
        write(&t.join("new.txt"), 10, 1);
        let (freed, _) = collect(|o| delete_old(&t.0, 7, o));
        assert_eq!(freed, 150);
        assert!(!t.join("old.txt").exists());
        assert!(!t.join("sub").exists(), "folder left empty is removed");
        assert!(t.join("new.txt").exists());
    }

    #[test]
    fn delete_old_skips_files_that_are_open() {
        let t = TempDir::new();
        let p = t.join("busy.txt");
        write(&p, 10, 30);
        let _held = fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&p).unwrap();
        let (freed, lines) = collect(|o| delete_old(&t.0, 7, o));
        assert_eq!(freed, 0);
        assert!(p.exists());
        assert!(lines.iter().any(|l| l.contains("skipped (in use): 1")), "{lines:?}");
    }

    #[test]
    fn delete_old_refuses_a_protected_folder_even_if_it_is_called_temp() {
        // The folder does not exist, so nothing can be deleted even if the check were missing
        let p = PathBuf::from(format!("{}\\System32\\NoSuchHeadroomTest\\Temp", windir()));
        let (freed, lines) = collect(|o| delete_old(&p, 7, o));
        assert_eq!(freed, 0);
        assert!(lines.iter().any(|l| l.contains("protected path")), "{lines:?}");
    }

    #[test]
    fn delete_old_refuses_a_folder_that_is_a_junction() {
        let t = TempDir::new();
        let other = TempDir::new();
        write(&other.join("old.txt"), 10, 30);
        let link = t.join("Temp");
        junction(&link, &other.0);
        let (freed, lines) = collect(|o| delete_old(&link, 7, o));
        assert_eq!(freed, 0);
        assert!(other.join("old.txt").exists());
        assert!(lines.iter().any(|l| l.contains("is a link")), "{lines:?}");
    }

    #[test]
    fn delete_old_does_not_follow_junctions_inside_the_folder() {
        let t = TempDir::new();
        let other = TempDir::new();
        write(&other.join("old.txt"), 10, 30);
        write(&t.join("old.txt"), 10, 30);
        junction(&t.join("link"), &other.0);
        let (freed, _) = collect(|o| delete_old(&t.0, 7, o));
        assert_eq!(freed, 10);
        assert!(other.join("old.txt").exists(), "the target of the junction must stay untouched");
    }
}
