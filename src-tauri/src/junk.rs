// "Known junk" detectors: they only measure, never delete anything
use crate::{
    disk::NmEntry,
    util::{dir_size, env_path, file_len, unix_secs, walk_files},
};
use rayon::prelude::*;
use serde::Serialize;
use std::{
    path::PathBuf,
    time::{Duration, SystemTime},
};
use windows_sys::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};

#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub label: String,
    pub size: u64,
    pub count: u64,
}

#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Junk {
    pub id: String,
    pub found: bool,
    pub size: u64,
    pub reclaim: u64,
    pub count: u64,
    pub denied: bool,
    pub needs_scan: bool,
    pub paths: Vec<String>,
    pub details: Vec<Detail>,
}

fn local() -> PathBuf {
    env_path("LOCALAPPDATA").unwrap_or_default()
}

fn system_drive() -> PathBuf {
    PathBuf::from(format!("{}\\", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())))
}

fn folder(id: &str, paths: &[PathBuf]) -> Junk {
    let mut j = Junk { id: id.into(), ..Default::default() };
    for p in paths {
        if p.exists() {
            let s = dir_size(p);
            j.found = true;
            j.size += s.size;
            j.count += s.files;
            j.denied |= s.denied;
            j.paths.push(p.to_string_lossy().to_string());
        }
    }
    j.reclaim = j.size;
    j
}

fn temp() -> Junk {
    let root = env_path("TEMP").unwrap_or_else(|| local().join("Temp"));
    let week = SystemTime::now() - Duration::from_secs(7 * 24 * 3600);
    let mut j = Junk { id: "temp".into(), found: root.exists(), ..Default::default() };
    let (mut old, mut old_n, mut swap, mut swap_n) = (0u64, 0u64, 0u64, 0u64);
    let denied = walk_files(&root, &mut |p, md| {
        let sz = file_len(md);
        j.size += sz;
        j.count += 1;
        if md.modified().map(|t| t < week).unwrap_or(false) {
            old += sz;
            old_n += 1;
        }
        if p.file_name().map(|n| n.eq_ignore_ascii_case("swap.vhdx")).unwrap_or(false) {
            swap += sz;
            swap_n += 1;
        }
    });
    j.denied = denied > 0;
    j.reclaim = old;
    j.paths.push(root.to_string_lossy().to_string());
    j.details = vec![
        Detail { label: "old".into(), size: old, count: old_n },
        Detail { label: "swap".into(), size: swap, count: swap_n },
    ];
    j
}

fn files(id: &str, list: &[PathBuf], reclaimable: bool) -> Junk {
    let mut j = Junk { id: id.into(), ..Default::default() };
    for p in list {
        // Read from the folder listing to avoid opening system files that are in use
        let (Some(parent), Some(name)) = (p.parent(), p.file_name()) else { continue };
        let Ok(rd) = std::fs::read_dir(parent) else { continue };
        for e in rd.flatten() {
            if e.file_name().eq_ignore_ascii_case(name) {
                if let Ok(md) = e.metadata() {
                    j.found = true;
                    j.size += file_len(&md);
                    j.count += 1;
                    j.paths.push(p.to_string_lossy().to_string());
                    j.details.push(Detail { label: name.to_string_lossy().to_string(), size: file_len(&md), count: 1 });
                }
            }
        }
    }
    if reclaimable {
        j.reclaim = j.size;
    }
    j
}

fn wsl_disks() -> Junk {
    let mut list = Vec::new();
    let pkgs = local().join("Packages");
    if let Ok(rd) = std::fs::read_dir(&pkgs) {
        for e in rd.flatten() {
            let v = e.path().join("LocalState").join("ext4.vhdx");
            if v.exists() {
                list.push(v);
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(local().join("wsl")) {
        for e in rd.flatten() {
            let v = e.path().join("ext4.vhdx");
            if v.exists() {
                list.push(v);
            }
        }
    }
    let mut j = files("wsl", &list, false);
    j.details = j.paths.iter().zip(j.details.iter()).map(|(p, d)| Detail { label: p.clone(), size: d.size, count: 1 }).collect();
    j
}

fn browsers() -> Junk {
    let l = local();
    let roots = [
        ("Chrome", l.join("Google\\Chrome\\User Data")),
        ("Edge", l.join("Microsoft\\Edge\\User Data")),
        ("Brave", l.join("BraveSoftware\\Brave-Browser\\User Data")),
        ("Opera", env_path("APPDATA").unwrap_or_default().join("Opera Software\\Opera Stable")),
        ("Vivaldi", l.join("Vivaldi\\User Data")),
    ];
    let mut j = Junk { id: "browsers".into(), ..Default::default() };
    for (label, root) in roots {
        if !root.exists() {
            continue;
        }
        let mut profiles: Vec<PathBuf> = vec![root.clone()];
        if let Ok(rd) = std::fs::read_dir(&root) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n == "Default" || n.starts_with("Profile ") || n.starts_with("Guest Profile") {
                    profiles.push(e.path());
                }
            }
        }
        let mut size = 0;
        let mut count = 0;
        for p in profiles {
            for sub in ["Cache", "Code Cache", "GPUCache"] {
                let s = dir_size(&p.join(sub));
                size += s.size;
                count += s.files;
            }
        }
        if size > 0 {
            j.found = true;
            j.size += size;
            j.count += count;
            j.paths.push(root.to_string_lossy().to_string());
            j.details.push(Detail { label: label.into(), size, count });
        }
    }
    j.reclaim = j.size;
    j
}

fn recycle() -> Junk {
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, i64Size: 0, i64NumItems: 0 };
    let ok = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) } >= 0;
    let size = info.i64Size.max(0) as u64;
    Junk { id: "recycle".into(), found: ok, size, reclaim: size, count: info.i64NumItems.max(0) as u64, ..Default::default() }
}

fn node_modules(nm: &Option<Vec<NmEntry>>) -> Junk {
    let mut j = Junk { id: "nodemods".into(), ..Default::default() };
    let Some(list) = nm else {
        j.needs_scan = true;
        return j;
    };
    let limit = unix_secs(SystemTime::now() - Duration::from_secs(90 * 24 * 3600));
    for e in list.iter().filter(|e| e.modified > 0 && e.modified < limit) {
        j.found = true;
        j.size += e.size;
        j.count += 1;
        j.paths.push(e.path.clone());
        j.details.push(Detail { label: e.path.clone(), size: e.size, count: 1 });
    }
    j.reclaim = j.size;
    j
}

pub fn measure(nm: Option<Vec<NmEntry>>) -> Vec<Junk> {
    let l = local();
    let sd = system_drive();
    let windir = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()));
    let progdata = env_path("ProgramData").unwrap_or_else(|| sd.join("ProgramData"));
    type Job = Box<dyn Fn() -> Junk + Send + Sync>;
    let jobs: Vec<Job> = vec![
        Box::new(temp),
        {
            let l = l.clone();
            Box::new(move || {
                let mut j = files("docker", &[
                    l.join("Docker\\wsl\\disk\\docker_data.vhdx"),
                    l.join("Docker\\wsl\\data\\ext4.vhdx"),
                    l.join("Docker\\wsl\\main\\ext4.vhdx"),
                    l.join("Docker\\wsl\\distro\\ext4.vhdx"),
                ], false);
                j.reclaim = 0;
                j
            })
        },
        Box::new(wsl_disks),
        { let sd = sd.clone(); Box::new(move || files("hiber", &[sd.join("hiberfil.sys")], true)) },
        { let sd = sd.clone(); Box::new(move || files("pagefile", &[sd.join("pagefile.sys"), sd.join("swapfile.sys")], false)) },
        { let l = l.clone(); Box::new(move || folder("npm", &[l.join("npm-cache")])) },
        { let l = l.clone(); Box::new(move || folder("pip", &[l.join("pip\\Cache")])) },
        Box::new(browsers),
        {
            let (l, pd) = (l.clone(), progdata.clone());
            Box::new(move || folder("wer", &[
                pd.join("Microsoft\\Windows\\WER\\ReportArchive"),
                pd.join("Microsoft\\Windows\\WER\\ReportQueue"),
                l.join("Microsoft\\Windows\\WER"),
                l.join("CrashDumps"),
            ]))
        },
        { let w = windir.clone(); Box::new(move || folder("wu", &[w.join("SoftwareDistribution\\Download")])) },
        Box::new(recycle),
        { let sd = sd.clone(); Box::new(move || folder("windowsold", &[sd.join("Windows.old")])) },
        Box::new(|| folder("quarantine", &[crate::ops::quarantine_root()])),
    ];
    let mut out: Vec<Junk> = jobs.par_iter().map(|f| f()).collect();
    out.push(node_modules(&nm));
    out
}
