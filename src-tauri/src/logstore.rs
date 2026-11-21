// Per-user activity log in %APPDATA%\Headroom\log.json (persistent, with undo data)
use serde_json::Value;
use std::{fs, path::PathBuf, sync::Mutex};

static LOCK: Mutex<()> = Mutex::new(());
const MAX: usize = 1000;

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Headroom").join("log.json"))
}

pub fn list() -> Vec<Value> {
    let _g = LOCK.lock().unwrap();
    path().and_then(|p| fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(list: &[Value]) -> Result<(), String> {
    let p = path().ok_or("APPDATA")?;
    if let Some(d) = p.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(tmp, p).map_err(|e| e.to_string())
}

/// Adds an entry at the top
pub fn add(entry: Value) -> Result<(), String> {
    let mut l = list();
    let _g = LOCK.lock().unwrap();
    l.insert(0, entry);
    l.truncate(MAX);
    save(&l)
}

/// Updates fields of an existing entry (for example, marking it as undone)
pub fn patch(id: u64, fields: Value) -> Result<(), String> {
    let mut l = list();
    let _g = LOCK.lock().unwrap();
    for e in l.iter_mut() {
        if e["id"].as_u64() == Some(id) {
            if let (Some(obj), Some(f)) = (e.as_object_mut(), fields.as_object()) {
                for (k, v) in f {
                    obj.insert(k.clone(), v.clone());
                }
            }
        }
    }
    save(&l)
}
