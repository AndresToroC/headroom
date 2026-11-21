// Version info of executables (publisher and description), cached
use crate::util::{from_wide, wide};
use std::{
    collections::HashMap,
    ffi::c_void,
    ptr::null_mut,
    sync::{Mutex, OnceLock},
};
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};

#[derive(Clone, Default)]
pub struct VerInfo {
    pub company: String,
    pub description: String,
    pub product: String,
}

fn cache() -> &'static Mutex<HashMap<String, VerInfo>> {
    static C: OnceLock<Mutex<HashMap<String, VerInfo>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn get(path: &str) -> VerInfo {
    if path.is_empty() {
        return VerInfo::default();
    }
    let key = path.to_lowercase();
    if let Some(v) = cache().lock().unwrap().get(&key) {
        return v.clone();
    }
    let info = read(path);
    cache().lock().unwrap().insert(key, info.clone());
    info
}

fn read(path: &str) -> VerInfo {
    unsafe {
        let w = wide(path);
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(w.as_ptr(), &mut handle);
        if size == 0 {
            return VerInfo::default();
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, size, buf.as_mut_ptr() as *mut c_void) == 0 {
            return VerInfo::default();
        }
        let base = buf.as_ptr() as *const c_void;
        let mut langs: Vec<String> = Vec::new();
        let mut ptr: *mut c_void = null_mut();
        let mut len = 0u32;
        if VerQueryValueW(base, wide("\\VarFileInfo\\Translation").as_ptr(), &mut ptr, &mut len) != 0 && len >= 4 {
            let p = ptr as *const u16;
            langs.push(format!("{:04x}{:04x}", *p, *p.add(1)));
        }
        langs.extend(["040904b0", "040904e4", "000004b0", "040904B0"].iter().map(|s| s.to_string()));
        let query = |field: &str| -> String {
            for l in &langs {
                let mut p: *mut c_void = null_mut();
                let mut n = 0u32;
                let q = wide(&format!("\\StringFileInfo\\{l}\\{field}"));
                if VerQueryValueW(base, q.as_ptr(), &mut p, &mut n) != 0 && n > 0 {
                    let s = from_wide(p as *const u16);
                    if !s.trim().is_empty() {
                        return s.trim().to_string();
                    }
                }
            }
            String::new()
        };
        VerInfo { company: query("CompanyName"), description: query("FileDescription"), product: query("ProductName") }
    }
}
