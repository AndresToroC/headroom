// Windows services: list, host process and startup configuration (read-only)
use crate::{util::{exe_from_command, from_wide, wide}, verinfo};
use serde::Serialize;
use std::{
    collections::HashMap,
    ptr::{null, null_mut},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Services::*;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceInfo {
    pub name: String,
    pub display: String,
    pub pid: u32,
    pub running: bool,
    /// auto, delayed, manual, disabled or other
    pub start: String,
    pub path: String,
    pub company: String,
    pub description: String,
}

struct Basic {
    name: String,
    display: String,
    pid: u32,
    running: bool,
}

fn enumerate(scm: SC_HANDLE) -> Vec<Basic> {
    let mut out = Vec::new();
    unsafe {
        let mut needed = 0u32;
        let mut count = 0u32;
        let mut resume = 0u32;
        EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, null_mut(), 0, &mut needed, &mut count, &mut resume, null());
        if needed == 0 {
            return out;
        }
        // 8-byte aligned buffer because it holds pointers
        let mut buf = vec![0u64; (needed as usize + 8192) / 8 + 1];
        let bytes = (buf.len() * 8) as u32;
        resume = 0;
        if EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, buf.as_mut_ptr() as *mut u8, bytes, &mut needed, &mut count, &mut resume, null()) == 0 {
            return out;
        }
        let arr = std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
        for s in arr {
            out.push(Basic {
                name: from_wide(s.lpServiceName),
                display: from_wide(s.lpDisplayName),
                pid: s.ServiceStatusProcess.dwProcessId,
                running: s.ServiceStatusProcess.dwCurrentState == SERVICE_RUNNING,
            });
        }
    }
    out
}

/// Services grouped by their host process (to expand each svchost). Refreshed every 30 s.
pub fn by_pid() -> HashMap<u32, Vec<String>> {
    static C: OnceLock<Mutex<(Option<Instant>, HashMap<u32, Vec<String>>)>> = OnceLock::new();
    let cell = C.get_or_init(|| Mutex::new((None, HashMap::new())));
    let mut g = cell.lock().unwrap();
    if g.0.map(|t| t.elapsed() < Duration::from_secs(30)).unwrap_or(false) {
        return g.1.clone();
    }
    let mut map: HashMap<u32, Vec<String>> = HashMap::new();
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE);
        if !scm.is_null() {
            for s in enumerate(scm) {
                if s.pid != 0 {
                    map.entry(s.pid).or_default().push(s.display);
                }
            }
            CloseServiceHandle(scm);
        }
    }
    *g = (Some(Instant::now()), map.clone());
    map
}

unsafe fn query_config(scm: SC_HANDLE, name: &str) -> Option<(u32, String, bool, String)> {
    let h = OpenServiceW(scm, wide(name).as_ptr(), SERVICE_QUERY_CONFIG);
    if h.is_null() {
        return None;
    }
    let mut needed = 0u32;
    QueryServiceConfigW(h, null_mut(), 0, &mut needed);
    let mut buf = vec![0u64; needed as usize / 8 + 2];
    let ok = QueryServiceConfigW(h, buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW, (buf.len() * 8) as u32, &mut needed) != 0;
    let mut result = None;
    if ok {
        let cfg = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
        let path = from_wide(cfg.lpBinaryPathName);
        // Delayed automatic start
        let mut delayed = false;
        let mut n2 = 0u32;
        let mut b2 = vec![0u64; 4];
        if QueryServiceConfig2W(h, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, b2.as_mut_ptr() as *mut u8, 32, &mut n2) != 0 {
            delayed = (*(b2.as_ptr() as *const SERVICE_DELAYED_AUTO_START_INFO)).fDelayedAutostart != 0;
        }
        // Description
        let mut desc = String::new();
        let mut n3 = 0u32;
        QueryServiceConfig2W(h, SERVICE_CONFIG_DESCRIPTION, null_mut(), 0, &mut n3);
        if n3 > 0 {
            let mut b3 = vec![0u64; n3 as usize / 8 + 2];
            if QueryServiceConfig2W(h, SERVICE_CONFIG_DESCRIPTION, b3.as_mut_ptr() as *mut u8, (b3.len() * 8) as u32, &mut n3) != 0 {
                desc = from_wide((*(b3.as_ptr() as *const SERVICE_DESCRIPTIONW)).lpDescription);
            }
        }
        result = Some((cfg.dwStartType, path, delayed, desc));
    }
    CloseServiceHandle(h);
    result
}

/// Services installed by programs (their executable is not inside Windows)
pub fn third_party() -> Vec<ServiceInfo> {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let mut out = Vec::new();
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE);
        if scm.is_null() {
            return out;
        }
        for s in enumerate(scm) {
            let Some((start_type, bin, delayed, desc)) = query_config(scm, &s.name) else { continue };
            let exe = exe_from_command(&bin);
            let lower = exe.to_lowercase();
            if lower.is_empty() || lower.starts_with(&windir) || lower.starts_with("\\systemroot") || lower.starts_with("system32") {
                continue;
            }
            let start = match start_type {
                SERVICE_AUTO_START if delayed => "delayed",
                SERVICE_AUTO_START => "auto",
                SERVICE_DEMAND_START => "manual",
                SERVICE_DISABLED => "disabled",
                _ => "other",
            };
            if start == "disabled" || start == "other" {
                continue;
            }
            let vi = verinfo::get(&exe);
            out.push(ServiceInfo {
                name: s.name,
                display: s.display,
                pid: s.pid,
                running: s.running,
                start: start.into(),
                path: exe,
                company: vi.company,
                description: if desc.starts_with('@') { String::new() } else { desc },
            });
        }
        CloseServiceHandle(scm);
    }
    out.sort_by(|a, b| {
        let rank = |x: &ServiceInfo| if x.start == "manual" { 1 } else { 0 };
        rank(a).cmp(&rank(b)).then(a.display.to_lowercase().cmp(&b.display.to_lowercase()))
    });
    out
}
