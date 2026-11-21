// Processes grouped by application and session, with private memory, working set and user (read-only).
// NtQuerySystemInformation returns memory and session for every process without opening them,
// so it also works for system processes and other sessions without administrator rights.
use crate::{services, util::from_wide, verinfo};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{GetLengthSid, LookupAccountSidW, SID_NAME_USE},
    System::{
        RemoteDesktop::{ProcessIdToSessionId, WTSEnumerateProcessesW, WTSFreeMemory, WTS_PROCESS_INFOW},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

/// Documented layout of SYSTEM_PROCESS_INFORMATION (winternl.h)
#[repr(C)]
struct SpInfo {
    next_entry_offset: u32,
    number_of_threads: u32,
    reserved1: [u8; 48],
    image_name: UnicodeString,
    base_priority: i32,
    unique_process_id: usize,
    reserved2: usize,
    handle_count: u32,
    session_id: u32,
    reserved3: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    reserved4: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    reserved5: usize,
    quota_paged_pool_usage: usize,
    reserved6: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_page_count: usize,
    reserved7: [i64; 6],
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, buffer: *mut c_void, length: u32, return_length: *mut u32) -> i32;
}
const SYSTEM_PROCESS_INFORMATION: u32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;

struct Raw {
    pid: u32,
    name: String,
    session: u32,
    ws: u64,
    private: u64,
}

fn read_processes(buf: &mut Vec<u64>) -> Vec<Raw> {
    let mut out = Vec::new();
    unsafe {
        loop {
            let mut ret = 0u32;
            let st = NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, buf.as_mut_ptr() as *mut c_void, (buf.len() * 8) as u32, &mut ret);
            if st == STATUS_INFO_LENGTH_MISMATCH {
                buf.resize((ret as usize + 65536) / 8 + 1, 0);
                continue;
            }
            if st < 0 {
                return out;
            }
            break;
        }
        let base = buf.as_ptr() as *const u8;
        let mut off = 0usize;
        loop {
            let p = &*(base.add(off) as *const SpInfo);
            let name = if p.image_name.buffer.is_null() {
                String::new()
            } else {
                String::from_utf16_lossy(std::slice::from_raw_parts(p.image_name.buffer, p.image_name.length as usize / 2))
            };
            out.push(Raw {
                pid: p.unique_process_id as u32,
                name,
                session: p.session_id,
                ws: p.working_set_size as u64,
                private: p.private_page_count as u64,
            });
            if p.next_entry_offset == 0 {
                break;
            }
            off += p.next_entry_offset as usize;
        }
    }
    out
}

/// User of each process (used by the helper service, which as SYSTEM sees every session)
pub fn users_all() -> HashMap<u32, String> {
    users_by_pid(&mut HashMap::new())
}

/// Executable name of a process
pub fn name_of(pid: u32) -> String {
    let mut buf = vec![0u64; 1 << 17];
    read_processes(&mut buf).into_iter().find(|r| r.pid == pid).map(|r| r.name).unwrap_or_default()
}

pub fn exe_path(pid: u32) -> String {
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        if ok { String::from_utf16_lossy(&buf[..len as usize]) } else { String::new() }
    }
}

/// User of each process according to Remote Desktop Services (includes SYSTEM and other sessions)
fn users_by_pid(sid_names: &mut HashMap<Vec<u8>, String>) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    unsafe {
        let mut info: *mut WTS_PROCESS_INFOW = null_mut();
        let mut count = 0u32;
        if WTSEnumerateProcessesW(null_mut(), 0, 1, &mut info, &mut count) == 0 {
            return map;
        }
        for p in std::slice::from_raw_parts(info, count as usize) {
            if p.pUserSid.is_null() {
                continue;
            }
            let len = GetLengthSid(p.pUserSid) as usize;
            let key = std::slice::from_raw_parts(p.pUserSid as *const u8, len).to_vec();
            let name = sid_names
                .entry(key)
                .or_insert_with(|| {
                    let mut n = [0u16; 256];
                    let mut nl = 256u32;
                    let mut dm = [0u16; 256];
                    let mut dl = 256u32;
                    let mut use_: SID_NAME_USE = 0;
                    if LookupAccountSidW(null(), p.pUserSid, n.as_mut_ptr(), &mut nl, dm.as_mut_ptr(), &mut dl, &mut use_) != 0 {
                        String::from_utf16_lossy(&n[..nl as usize])
                    } else {
                        String::new()
                    }
                })
                .clone();
            let _ = from_wide(p.pProcessName);
            map.insert(p.ProcessId, name);
        }
        WTSFreeMemory(info as *mut c_void);
    }
    map
}

pub struct ProcState {
    buf: Vec<u64>,
    paths: HashMap<u32, String>,
    users: HashMap<u32, String>,
    sid_names: HashMap<Vec<u8>, String>,
}

impl ProcState {
    pub fn new() -> Self {
        Self { buf: vec![0u64; 1 << 17], paths: HashMap::new(), users: HashMap::new(), sid_names: HashMap::new() }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kid {
    pid: u32,
    ws: u64,
    private: u64,
    services: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    id: String,
    exe: String,
    name: String,
    company: String,
    path: String,
    session: u32,
    user: String,
    procs: u32,
    ws: u64,
    private: u64,
    kids: Vec<Kid>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    total: u64,
    available: u64,
    session: u32,
    processes: usize,
    groups: Vec<Group>,
}

pub fn current_session() -> u32 {
    let mut s = 0u32;
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut s) };
    s
}

fn pick_name(vi: &verinfo::VerInfo, exe: &str) -> String {
    let d = vi.description.trim();
    if !d.is_empty() && d.len() <= 60 {
        return d.to_string();
    }
    let p = vi.product.trim();
    if !p.is_empty() && p.len() <= 60 {
        return p.to_string();
    }
    let lower = exe.to_ascii_lowercase();
    if lower.ends_with(".exe") { exe[..exe.len() - 4].to_string() } else { exe.to_string() }
}

pub fn snapshot(st: &mut ProcState) -> Snapshot {
    let mut buf = std::mem::take(&mut st.buf);
    let raw = read_processes(&mut buf);
    st.buf = buf;

    let alive: HashSet<u32> = raw.iter().map(|r| r.pid).collect();
    st.paths.retain(|pid, _| alive.contains(pid));
    st.users.retain(|pid, _| alive.contains(pid));
    if raw.iter().any(|r| r.pid != 0 && !st.users.contains_key(&r.pid)) {
        let fresh = users_by_pid(&mut st.sid_names);
        for r in &raw {
            st.users.entry(r.pid).or_insert_with(|| fresh.get(&r.pid).cloned().unwrap_or_default());
        }
    }
    let svc = services::by_pid();

    let mut groups: HashMap<String, Group> = HashMap::new();
    for r in &raw {
        if r.pid == 0 {
            continue;
        }
        let path = st.paths.entry(r.pid).or_insert_with(|| exe_path(r.pid)).clone();
        let user = st.users.get(&r.pid).cloned().unwrap_or_default();
        let key = format!("{}|{}", r.name.to_lowercase(), r.session);
        let g = groups.entry(key.clone()).or_insert_with(|| Group {
            id: key,
            exe: r.name.clone(),
            name: String::new(),
            company: String::new(),
            path: String::new(),
            session: r.session,
            user: String::new(),
            procs: 0,
            ws: 0,
            private: 0,
            kids: Vec::new(),
        });
        if g.path.is_empty() && !path.is_empty() {
            g.path = path;
        }
        if g.user.is_empty() {
            g.user = user;
        }
        g.procs += 1;
        g.ws += r.ws;
        g.private += r.private;
        g.kids.push(Kid { pid: r.pid, ws: r.ws, private: r.private, services: svc.get(&r.pid).cloned().unwrap_or_default() });
    }
    let mut list: Vec<Group> = groups
        .into_values()
        .map(|mut g| {
            let vi = verinfo::get(&g.path);
            g.name = pick_name(&vi, &g.exe);
            g.company = vi.company;
            g.kids.sort_by(|a, b| b.ws.cmp(&a.ws));
            g
        })
        .collect();
    list.sort_by(|a, b| b.ws.cmp(&a.ws));

    let mut ms: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    unsafe { GlobalMemoryStatusEx(&mut ms) };
    Snapshot {
        total: ms.ullTotalPhys,
        available: ms.ullAvailPhys,
        session: current_session(),
        processes: raw.len().saturating_sub(1),
        groups: list,
    }
}
