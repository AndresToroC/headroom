// Shared utilities: Windows wide strings, environment variables, folder sizes and PowerShell
use serde_json::Value;
use std::{
    ffi::OsStr,
    fs::Metadata,
    os::windows::{ffi::OsStrExt, fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

/// Symbolic links and junctions: not followed, to avoid double counting and loops
pub const ATTR_REPARSE: u32 = 0x0000_0400;
/// Cloud files (OneDrive and similar) that take no local space
pub const ATTR_CLOUD: u32 = 0x0000_1000 | 0x0004_0000 | 0x0040_0000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// Reads a null-terminated string
///
/// # Safety
/// `p` must be null or point to a valid null-terminated UTF-16 string.
pub unsafe fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

pub fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

/// Expands %VARIABLES% in a string
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) => {
                let var = &after[..j];
                match std::env::var(var) {
                    Ok(v) if !var.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(var);
                        out.push('%');
                    }
                }
                rest = &after[j + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Executable path within a command line
pub fn exe_from_command(cmd: &str) -> String {
    let c = expand_env(cmd.trim());
    if let Some(stripped) = c.strip_prefix('"') {
        return stripped.split('"').next().unwrap_or("").to_string();
    }
    let lower = c.to_ascii_lowercase();
    if let Some(i) = lower.find(".exe") {
        return c[..i + 4].to_string();
    }
    c.split_whitespace().next().unwrap_or("").to_string()
}

pub fn file_len(md: &Metadata) -> u64 {
    if md.file_attributes() & ATTR_CLOUD != 0 { 0 } else { md.len() }
}

pub fn unix_secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Walks every file under `root` without following links. Returns how many folders could not be read.
pub fn walk_files(root: &Path, f: &mut dyn FnMut(&Path, &Metadata)) -> u64 {
    let mut denied = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => {
                denied += 1;
                continue;
            }
        };
        for e in rd.flatten() {
            let Ok(md) = e.metadata() else { continue };
            if md.file_attributes() & ATTR_REPARSE != 0 {
                continue;
            }
            if md.is_dir() {
                stack.push(e.path());
            } else {
                f(&e.path(), &md);
            }
        }
    }
    denied
}

pub struct DirStats {
    pub size: u64,
    pub files: u64,
    pub denied: bool,
}

pub fn dir_size(root: &Path) -> DirStats {
    let mut size = 0;
    let mut files = 0;
    if !root.exists() {
        return DirStats { size, files, denied: false };
    }
    let denied = walk_files(root, &mut |_, md| {
        size += file_len(md);
        files += 1;
    });
    DirStats { size, files, denied: denied > 0 }
}

/// Runs a read-only PowerShell script and returns its JSON output
pub fn powershell_json(script: &str) -> Value {
    let full = format!(
        "[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false; $ProgressPreference = 'SilentlyContinue'; {script}"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &full])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match out {
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout);
            serde_json::from_str(text.trim().trim_start_matches('\u{feff}')).unwrap_or(Value::Null)
        }
        Err(_) => Value::Null,
    }
}

pub fn as_array(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Null => vec![],
        other => vec![other.clone()],
    }
}

pub fn str_of(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_env_replaces_known_variables_and_keeps_the_rest() {
        std::env::set_var("HEADROOM_TEST_VAR", "value");
        assert_eq!(expand_env("a %HEADROOM_TEST_VAR% b"), "a value b");
        assert_eq!(expand_env("%HEADROOM_TEST_NOPE%"), "%HEADROOM_TEST_NOPE%");
        assert_eq!(expand_env("100% sure"), "100% sure");
        assert_eq!(expand_env("%%"), "%%");
        assert_eq!(expand_env(""), "");
    }

    #[test]
    fn exe_from_command_finds_the_program() {
        assert_eq!(exe_from_command("\"C:\\Program Files\\A\\a.exe\" /s"), "C:\\Program Files\\A\\a.exe");
        assert_eq!(exe_from_command("C:\\Tools\\b.exe --x"), "C:\\Tools\\b.exe");
        assert_eq!(exe_from_command("  C:\\Tools\\B.EXE"), "C:\\Tools\\B.EXE");
        assert_eq!(exe_from_command("tool arg"), "tool");
        assert_eq!(exe_from_command(""), "");
    }
}
