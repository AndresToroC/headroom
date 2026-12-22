// Declarative cleanup recipes (JSON). Known ones are built into the program; custom ones are read
// from %ProgramData%\Headroom\recipes and, if they have administrator steps, require explicit confirmation.
use crate::ops::{self, Out};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows_sys::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub op: String,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub line: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub days: Option<u64>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub suffix: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Recipe {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    pub icon: String,
    pub risk: String,
    #[serde(default)]
    pub close: Vec<String>,
    pub steps: Vec<Step>,
    #[serde(default)]
    pub custom: bool,
    /// Folders measured before and after (for steps that are commands, such as npm cache clean)
    #[serde(default)]
    pub measure: Vec<String>,
}

pub fn embedded() -> Vec<Recipe> {
    serde_json::from_str(include_str!("../recipes.json")).expect("recipes.json")
}

fn custom_dir() -> PathBuf {
    PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into())).join("Headroom").join("recipes")
}

/// Known recipes plus custom ones (marked as such)
pub fn all() -> Vec<Recipe> {
    let mut list = embedded();
    let known: Vec<String> = list.iter().map(|r| r.id.clone()).collect();
    if let Ok(rd) = std::fs::read_dir(custom_dir()) {
        for e in rd.flatten() {
            if e.path().extension().map(|x| x == "json").unwrap_or(false) {
                if let Ok(mut r) = std::fs::read_to_string(e.path()).map_err(|_| ()).and_then(|s| serde_json::from_str::<Recipe>(&s).map_err(|_| ())) {
                    if !known.contains(&r.id) {
                        r.custom = true;
                        list.push(r);
                    }
                }
            }
        }
    }
    list
}

pub fn find(id: &str) -> Option<Recipe> {
    all().into_iter().find(|r| r.id == id)
}

fn recycle_bytes() -> u64 {
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, i64Size: 0, i64NumItems: 0 };
    unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) };
    info.i64Size.max(0) as u64
}

/// Runs a step in the current context. Returns the freed bytes that could be measured.
pub fn run_step(step: &Step, paths: &[String], out: Out) -> Result<u64, String> {
    match step.op.as_str() {
        "exec" => {
            let line = step.line.clone().unwrap_or_default();
            let code = ops::exec(&line, out)?;
            if code == 9009 && step.optional {
                out("  tool not installed: skipped", "dim");
            } else if code != 0 && !step.optional {
                return Err(format!("exit {code}"));
            } else if code != 0 {
                out(&format!("  exit code {code}"), "warn");
            }
            Ok(0)
        }
        "delete_old" => {
            let p = crate::util::expand_env(step.path.as_deref().unwrap_or(""));
            out(&format!("Delete files older than {} days in {p}", step.days.unwrap_or(7)), "cmd");
            Ok(ops::delete_old(&PathBuf::from(p), step.days.unwrap_or(7), out))
        }
        "delete_contents" => {
            out("Empty cache folders", "cmd");
            Ok(ops::delete_contents(&step.paths, out))
        }
        "delete_dirs" => {
            out("Delete approved folders", "cmd");
            Ok(ops::delete_dirs(paths, step.suffix.as_deref(), out))
        }
        "empty_recycle" => {
            let before = recycle_bytes();
            ops::empty_recycle_bin(out)?;
            Ok(before.saturating_sub(recycle_bytes()))
        }
        "wsl_shutdown" => {
            let _ = ops::exec("wsl --shutdown", out)?;
            std::thread::sleep(std::time::Duration::from_secs(3));
            Ok(0)
        }
        "compact_vhdx" => Ok(ops::compact_vhdx(paths, out)),
        other => Err(format!("unknown step: {other}")),
    }
}

/// Called by the helper service: only administrator steps of known recipes,
/// or of custom recipes when the user explicitly confirmed.
pub fn run_admin_step(id: &str, index: usize, paths: &[String], confirm: bool, out: Out) -> Result<u64, String> {
    let known = embedded().into_iter().find(|r| r.id == id);
    let recipe = match known {
        Some(r) => r,
        None => {
            let r = find(id).ok_or("unknown recipe")?;
            if !confirm {
                return Err("custom recipes require explicit confirmation".into());
            }
            r
        }
    };
    let step = recipe.steps.get(index).ok_or("step does not exist")?;
    if !step.admin {
        return Err("this step does not require administrator".into());
    }
    run_step(step, paths, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN_OPS: &[&str] = &["exec", "delete_old", "delete_contents", "delete_dirs", "empty_recycle", "wsl_shutdown", "compact_vhdx"];

    #[test]
    fn built_in_recipes_are_valid() {
        let list = embedded();
        assert!(list.len() >= 10);
        let mut ids: Vec<&str> = list.iter().map(|r| r.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), list.len(), "ids are unique");
        for r in &list {
            assert!(!r.steps.is_empty(), "{}", r.id);
            assert!(["bajo", "medio", "revisar"].contains(&r.risk.as_str()), "{} risk {}", r.id, r.risk);
            for s in &r.steps {
                assert!(KNOWN_OPS.contains(&s.op.as_str()), "{}: unknown op {}", r.id, s.op);
                if s.op == "exec" {
                    assert!(s.line.as_deref().map(|l| !l.trim().is_empty()).unwrap_or(false), "{}: empty command", r.id);
                }
            }
        }
    }

    #[test]
    fn built_in_recipes_never_target_protected_folders() {
        for r in embedded() {
            for s in &r.steps {
                let mut paths: Vec<String> = s.paths.clone();
                paths.extend(s.path.clone());
                for p in paths.iter().filter(|p| !p.contains('*')) {
                    let full = crate::util::expand_env(p);
                    assert!(!ops::path_protected(std::path::Path::new(&full)), "{}: {full}", r.id);
                }
            }
        }
    }

    #[test]
    fn admin_steps_refuse_unknown_recipes_missing_steps_and_non_admin_steps() {
        let mut sink = |_: &str, _: &str| {};
        // Neither of these can run anything: each fails before a step starts
        assert_eq!(run_admin_step("no-such-recipe-xyz", 0, &[], false, &mut sink).unwrap_err(), "unknown recipe");
        assert_eq!(run_admin_step("temp", 99, &[], false, &mut sink).unwrap_err(), "step does not exist");
        assert_eq!(run_admin_step("temp", 0, &[], true, &mut sink).unwrap_err(), "this step does not require administrator");
    }
}
