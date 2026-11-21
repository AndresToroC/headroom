// Headroom helper service (Windows, LocalSystem). Installed once, it serves every session.
// Talks over a local named pipe with a restricted ACL and only runs a closed list of operations.
use crate::{disk, mft, ops, procs, recipes, services};
use serde_json::{json, Value};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    os::windows::io::FromRawHandle,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use windows_service::{
    define_windows_service,
    service::{ServiceAccess, ServiceControl, ServiceControlAccept, ServiceErrorControl, ServiceExitCode, ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType},
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
    service_manager::{ServiceManager, ServiceManagerAccess},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE},
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, CreateWellKnownSid, EqualSid, GetTokenInformation, TokenGroups,
        WinBuiltinAdministratorsSid, SECURITY_ATTRIBUTES, TOKEN_GROUPS, TOKEN_QUERY,
    },
    System::{
        Pipes::{ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId},
        Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::Shell::IsUserAnAdmin,
};

pub const SERVICE: &str = "HeadroomHelper";
pub const PIPE: &str = r"\\.\pipe\HeadroomHelper";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/* ================= Client (used by the app) ================= */

fn connect() -> Result<File, String> {
    for _ in 0..30 {
        match OpenOptions::new().read(true).write(true).open(PIPE) {
            Ok(f) => return Ok(f),
            Err(e) if e.raw_os_error() == Some(231) => std::thread::sleep(Duration::from_millis(100)), // busy
            Err(e) => return Err(format!("helper: {e}")),
        }
    }
    Err("helper: busy".into())
}

/// Calls a service operation. Live output lines are delivered to `on_line`.
pub fn call(op: &str, args: Value, on_line: &mut dyn FnMut(&str, &str)) -> Result<Value, String> {
    let f = connect()?;
    let mut req = serde_json::to_vec(&json!({ "op": op, "args": args })).map_err(|e| e.to_string())?;
    req.push(b'\n');
    (&f).write_all(&req).map_err(|e| e.to_string())?;
    for line in BufReader::new(&f).lines() {
        let line = line.map_err(|e| e.to_string())?;
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        match msg["t"].as_str() {
            Some("line") => on_line(msg["text"].as_str().unwrap_or(""), msg["k"].as_str().unwrap_or("out")),
            Some("done") => {
                return if msg["ok"].as_bool().unwrap_or(false) { Ok(msg["data"].clone()) } else { Err(msg["error"].as_str().unwrap_or("error").to_string()) };
            }
            _ => {}
        }
    }
    Err("helper: connection closed".into())
}

#[derive(serde::Serialize)]
pub struct Status {
    installed: bool,
    running: bool,
    version: String,
}

pub fn status() -> Status {
    let mut st = Status { installed: false, running: false, version: String::new() };
    if let Ok(m) = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT) {
        if let Ok(s) = m.open_service(SERVICE, ServiceAccess::QUERY_STATUS) {
            st.installed = true;
            st.running = s.query_status().map(|x| x.current_state == ServiceState::Running).unwrap_or(false);
        }
    }
    if st.running {
        if let Ok(v) = call("ping", Value::Null, &mut |_, _| {}) {
            st.version = v["version"].as_str().unwrap_or("").to_string();
        }
    }
    st
}

pub fn available() -> bool {
    std::path::Path::new(PIPE).exists() || connect().is_ok()
}

/* ================= Installation (run by the installer, with administrator rights) ================= */

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn install() -> Result<(), String> {
    if !is_admin() {
        return Err("Administrator rights are required".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // The service is only registered from Program Files: a user-writable path would be a risk
    let pf = std::env::var("ProgramFiles").unwrap_or_default().to_lowercase();
    if pf.is_empty() || !exe.to_string_lossy().to_lowercase().starts_with(&pf) {
        return Err("The service can only be installed from Program Files (install for all users)".into());
    }
    let _ = uninstall();
    secure_data_dir();
    let m = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE).map_err(|e| e.to_string())?;
    let info = ServiceInfo {
        name: OsString::from(SERVICE),
        display_name: OsString::from("Headroom Helper"),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe,
        launch_arguments: vec![OsString::from("--service")],
        dependencies: vec![],
        account_name: None,
        account_password: None,
    };
    let s = m.create_service(&info, ServiceAccess::CHANGE_CONFIG | ServiceAccess::START).map_err(|e| e.to_string())?;
    let _ = s.set_description("Runs the administrator operations that Headroom offers, with a closed list of allowed actions.");
    s.start(&[] as &[&std::ffi::OsStr]).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn stop() -> Result<(), String> {
    let m = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).map_err(|e| e.to_string())?;
    let s = m.open_service(SERVICE, ServiceAccess::QUERY_STATUS | ServiceAccess::STOP).map_err(|e| e.to_string())?;
    if s.query_status().map(|x| x.current_state != ServiceState::Stopped).unwrap_or(false) {
        let _ = s.stop();
        for _ in 0..50 {
            if s.query_status().map(|x| x.current_state == ServiceState::Stopped).unwrap_or(true) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let _ = stop();
    let m = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).map_err(|e| e.to_string())?;
    let s = m.open_service(SERVICE, ServiceAccess::DELETE).map_err(|e| e.to_string())?;
    s.delete().map_err(|e| e.to_string())
}

/* ================= Service ================= */

define_windows_service!(ffi_service_main, service_main);

pub fn run_service() {
    let _ = service_dispatcher::start(SERVICE, ffi_service_main);
}

fn service_main(_args: Vec<OsString>) {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let handler = move |ev| match ev {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            s2.store(true, Ordering::SeqCst);
            let _ = OpenOptions::new().read(true).write(true).open(PIPE); // wakes up the connection loop
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let Ok(h) = service_control_handler::register(SERVICE, handler) else { return };
    let status = |state| ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: if state == ServiceState::Running { ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN } else { ServiceControlAccept::empty() },
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    };
    let _ = h.set_service_status(status(ServiceState::Running));
    serve(stop);
    let _ = h.set_service_status(status(ServiceState::Stopped));
}

fn serve(stop: Arc<AtomicBool>) {
    // SYSTEM and Administrators: full control. Interactive users: read and write. No one over the network.
    let sddl = crate::util::wide("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;IU)");
    let mut psd: *mut std::ffi::c_void = std::ptr::null_mut();
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut psd, std::ptr::null_mut()) };
    let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: psd, bInheritHandle: 0 };
    let name = crate::util::wide(PIPE);
    while !stop.load(Ordering::SeqCst) {
        // PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, unlimited instances
        let h: HANDLE = unsafe { CreateNamedPipeW(name.as_ptr(), 0x3, 0x8, 255, 65536, 65536, 0, &sa) };
        if h == INVALID_HANDLE_VALUE {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        let ok = unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) != 0 || GetLastError() == 535 };
        if stop.load(Ordering::SeqCst) || !ok {
            unsafe { CloseHandle(h) };
            continue;
        }
        let hv = h as usize;
        std::thread::spawn(move || handle_client(hv as HANDLE));
    }
}

/// The calling process belongs to an administrator account (even if not elevated: with UAC the Administrators
/// group shows up as "deny only" in the filtered token). Standard users cannot use the service.
fn caller_is_admin(pid: u32) -> bool {
    unsafe {
        let ph: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if ph.is_null() {
            return false;
        }
        let mut tok: HANDLE = std::ptr::null_mut();
        let opened = OpenProcessToken(ph, TOKEN_QUERY, &mut tok) != 0;
        CloseHandle(ph);
        if !opened {
            return false;
        }
        let mut len = 0u32;
        GetTokenInformation(tok, TokenGroups, std::ptr::null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8) + 1];
        let ok = len > 0 && GetTokenInformation(tok, TokenGroups, buf.as_mut_ptr() as _, len, &mut len) != 0;
        CloseHandle(tok);
        if !ok {
            return false;
        }
        let mut admins = [0u8; 68];
        let mut size = admins.len() as u32;
        if CreateWellKnownSid(WinBuiltinAdministratorsSid, std::ptr::null_mut(), admins.as_mut_ptr() as _, &mut size) == 0 {
            return false;
        }
        let groups = &*(buf.as_ptr() as *const TOKEN_GROUPS);
        let list = std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize);
        list.iter().any(|g| EqualSid(g.Sid, admins.as_ptr() as _) != 0)
    }
}

/// %ProgramData%\Headroom: only SYSTEM and Administrators can write (custom recipes, quarantine and backups).
/// This way a standard user cannot plant a recipe that the service would run as SYSTEM.
fn secure_data_dir() {
    use std::os::windows::process::CommandExt;
    let dir = ops::quarantine_root().parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let _ = std::fs::create_dir_all(dir.join("recipes"));
    let d = dir.to_string_lossy().to_string();
    let icacls = |args: &[&str]| {
        let _ = std::process::Command::new("icacls.exe").args(args).creation_flags(0x0800_0000).status();
    };
    icacls(&[&d, "/setowner", "*S-1-5-32-544", "/T", "/C", "/Q"]);
    icacls(&[&d, "/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", "*S-1-5-32-545:(OI)(CI)RX", "/C", "/Q"]);
    icacls(&[&format!("{d}\\*"), "/reset", "/T", "/C", "/Q"]);
}

fn same_exe(pid: u32) -> bool {
    let client = procs::exe_path(pid).to_lowercase();
    let me = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    !client.is_empty() && client == me
}

fn handle_client(h: HANDLE) {
    let mut pid = 0u32;
    unsafe { GetNamedPipeClientProcessId(h, &mut pid) };
    let file = unsafe { File::from_raw_handle(h as _) };
    let mut writer = &file;
    let mut send = |v: Value| {
        let mut b = serde_json::to_vec(&v).unwrap_or_default();
        b.push(b'\n');
        let _ = writer.write_all(&b);
        let _ = writer.flush();
    };
    if !same_exe(pid) {
        send(json!({ "t": "done", "ok": false, "error": "client not allowed" }));
        return;
    }
    let mut line = String::new();
    if BufReader::new(&file).read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let Ok(req) = serde_json::from_str::<Value>(&line) else { return };
    let op = req["op"].as_str().unwrap_or("").to_string();
    let args = req["args"].clone();
    if op != "ping" && !caller_is_admin(pid) {
        send(json!({ "t": "done", "ok": false, "error": "admin-account-required" }));
        return;
    }
    let result = {
        let mut out = |text: &str, k: &str| send(json!({ "t": "line", "text": text, "k": k }));
        dispatch(&op, &args, &mut out)
    };
    match result {
        Ok(data) => send(json!({ "t": "done", "ok": true, "data": data })),
        Err(e) => send(json!({ "t": "done", "ok": false, "error": e })),
    }
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// Closed list of privileged operations
fn dispatch(op: &str, a: &Value, out: ops::Out) -> Result<Value, String> {
    match op {
        "ping" => Ok(json!({ "version": VERSION })),

        "users" => Ok(json!(procs::users_all())),

        "kill" => {
            let mut failed = vec![];
            for p in a["pids"].as_array().cloned().unwrap_or_default() {
                let pid = p.as_u64().unwrap_or(0) as u32;
                let exe = procs::name_of(pid);
                if exe.is_empty() || ops::process_locked(&exe) {
                    out(&format!("  blocked: {exe} ({pid})"), "warn");
                    failed.push(pid);
                    continue;
                }
                failed.extend(ops::kill(&[pid]));
            }
            Ok(json!({ "failed": failed }))
        }

        "startup_set" => {
            let src = a["source"].as_str().unwrap_or("");
            if !(src == "task" || (src == "run" || src == "folder") && a["hive"] == "HKLM") {
                return Err("only machine entries".into());
            }
            let target = a["target"].as_str().unwrap_or("");
            if target.to_lowercase().contains("securityhealth") {
                return Err("locked".into());
            }
            let prev = ops::startup_set(src, "HKLM", a["sub"].as_str().unwrap_or("Run"), target, a["enabled"].as_bool().unwrap_or(true), out)?;
            Ok(json!({ "prev": prev }))
        }

        "service_start" => {
            let name = a["name"].as_str().unwrap_or("");
            let info = services::third_party().into_iter().find(|s| s.name.eq_ignore_ascii_case(name)).ok_or("not a third-party service")?;
            if ops::service_locked(&info.name, &info.company) {
                return Err("locked".into());
            }
            ops::service_start(&info.name, a["start"].as_str().unwrap_or(""), out)?;
            Ok(json!({ "prev": info.start }))
        }

        "recipe_step" => {
            let freed = recipes::run_admin_step(a["id"].as_str().unwrap_or(""), a["step"].as_u64().unwrap_or(0) as usize, &strs(&a["paths"]), a["confirm"].as_bool().unwrap_or(false), out)?;
            Ok(json!({ "freed": freed }))
        }

        "scan" => {
            let root = a["root"].as_str().unwrap_or("C:\\").to_string();
            let res = match mft::scan(&root, out) {
                Ok(r) => r,
                Err(e) => {
                    out(&format!("MFT: {e}. Falling back to a normal scan as administrator."), "warn");
                    disk::run_scan(PathBuf::from(&root), Arc::new(disk::Ctx::default()))
                }
            };
            Ok(disk::to_flat(&res))
        }

        "restore_point" => {
            ops::restore_point(a["desc"].as_str().unwrap_or("Headroom"), out)?;
            Ok(Value::Null)
        }

        "remove_leftovers" => crate::uninstall::remove_machine(a, out),

        "restore_batch" => crate::uninstall::restore_machine(a["batch"].as_str().unwrap_or(""), out),

        _ => Err(format!("unknown op: {op}")),
    }
}
