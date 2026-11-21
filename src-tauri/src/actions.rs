// Actions that change the PC. Each one runs on a thread and streams its live output to the UI
// through the "action-line" and "action-done" events. Anything that needs administrator goes through the helper service.
use crate::{helper, ops, recipes, uninstall};
use serde::Serialize;
use serde_json::{json, Value};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

#[derive(Clone, Serialize)]
struct LineEv {
    id: u64,
    text: String,
    k: String,
}

#[derive(Clone, Serialize)]
struct DoneEv {
    id: u64,
    ok: bool,
    data: Value,
    error: Option<String>,
}

pub fn start(app: AppHandle, id: u64, kind: String, args: Value) {
    std::thread::spawn(move || {
        let app2 = app.clone();
        let mut out = |text: &str, k: &str| {
            let _ = app2.emit("action-line", LineEv { id, text: text.to_string(), k: k.to_string() });
        };
        let res = run(&kind, &args, &mut out);
        let ev = match res {
            Ok(data) => DoneEv { id, ok: true, data, error: None },
            Err(e) => DoneEv { id, ok: false, data: Value::Null, error: Some(e) },
        };
        let _ = app.emit("action-done", ev);
    });
}

fn u32s(v: &Value) -> Vec<u32> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n as u32)).collect()).unwrap_or_default()
}
fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn via_helper(op: &str, args: Value, out: ops::Out) -> Result<Value, String> {
    if !helper::available() {
        return Err("helper-missing".into());
    }
    out("[helper service]", "dim");
    helper::call(op, args, out)
}

fn startup(a: &Value, enabled: bool, out: ops::Out) -> Result<Value, String> {
    let src = a["source"].as_str().unwrap_or("");
    let hive = a["hive"].as_str().unwrap_or("HKCU");
    let target = a["target"].as_str().unwrap_or("");
    if target.to_lowercase().contains("securityhealth") {
        return Err("locked".into());
    }
    if src == "task" || hive == "HKLM" {
        let mut b = a.clone();
        b["enabled"] = json!(enabled);
        via_helper("startup_set", b, out)
    } else {
        let prev = ops::startup_set(src, "HKCU", a["sub"].as_str().unwrap_or("Run"), target, enabled, out)?;
        Ok(json!({ "prev": prev }))
    }
}

fn run(kind: &str, a: &Value, out: ops::Out) -> Result<Value, String> {
    match kind {
        "close" => {
            if a["wsl"].as_bool() == Some(true) {
                ops::exec("wsl --shutdown", out)?;
                std::thread::sleep(Duration::from_secs(2));
                return Ok(json!({ "remaining": [] }));
            }
            let pids = u32s(&a["pids"]);
            out("Graceful close (WM_CLOSE)", "cmd");
            let left = ops::close_graceful(&pids, Duration::from_secs(10), out);
            Ok(json!({ "remaining": left }))
        }
        "kill" => {
            let pids = u32s(&a["pids"]);
            let exe = a["exe"].as_str().unwrap_or("");
            if ops::process_locked(exe) {
                return Err("locked".into());
            }
            out("TerminateProcess", "cmd");
            let failed = ops::kill(&pids);
            if !failed.is_empty() && helper::available() {
                return via_helper("kill", json!({ "pids": failed }), out);
            }
            Ok(json!({ "failed": failed }))
        }
        "startup" => startup(a, a["enabled"].as_bool().unwrap_or(true), out),
        "service" => via_helper("service_start", a.clone(), out),
        "recipe" => {
            let id = a["id"].as_str().unwrap_or("");
            let paths = strs(&a["paths"]);
            let confirm = a["confirm"].as_bool().unwrap_or(false);
            let r = recipes::find(id).ok_or("unknown recipe")?;
            if r.custom && !confirm {
                return Err("custom-needs-confirm".into());
            }
            let measure = || -> u64 { r.measure.iter().map(|m| ops::dir_bytes(std::path::Path::new(&crate::util::expand_env(m)))).sum() };
            let before = measure();
            let mut freed = 0;
            for (i, step) in r.steps.iter().enumerate() {
                freed += if step.admin {
                    via_helper("recipe_step", json!({ "id": id, "step": i, "paths": paths, "confirm": confirm }), out)?["freed"].as_u64().unwrap_or(0)
                } else {
                    recipes::run_step(step, &paths, out)?
                };
            }
            if !r.measure.is_empty() {
                freed = freed.max(before.saturating_sub(measure()));
            }
            Ok(json!({ "freed": freed }))
        }
        "uninstall" => {
            let p: uninstall::Prog = serde_json::from_value(a["program"].clone()).map_err(|e| e.to_string())?;
            let removed = uninstall::run(&p, out)?;
            Ok(json!({ "removed": removed }))
        }
        "leftovers" => {
            let p: uninstall::Prog = serde_json::from_value(a["program"].clone()).map_err(|e| e.to_string())?;
            let items: Vec<uninstall::Leftover> = serde_json::from_value(a["items"].clone()).map_err(|e| e.to_string())?;
            let batch = a["batch"].as_str().unwrap_or("batch").to_string();
            let machine: Vec<_> = items.iter().filter(|i| i.scope == "machine" && i.conf != "compartido").cloned().collect();
            let user: Vec<_> = items.iter().filter(|i| i.scope == "user" && i.conf != "compartido").cloned().collect();
            if !machine.is_empty() {
                out("Checkpoint-Computer (restore point)", "cmd");
                if let Err(e) = via_helper("restore_point", json!({ "desc": format!("Headroom · {}", p.name) }), out) {
                    if !a["allowNoRestore"].as_bool().unwrap_or(false) {
                        return Err(format!("restore-point: {e}"));
                    }
                    out("  continuing without a restore point", "warn");
                }
                via_helper("remove_leftovers", json!({ "items": machine, "batch": batch }), out)?;
            }
            let u = uninstall::remove_user(&user, &batch, out);
            Ok(json!({ "batch": batch, "user": u, "machine": !machine.is_empty() }))
        }
        "undo" => match a["type"].as_str().unwrap_or("") {
            "startup" => startup(&a["entry"], a["prev"].as_bool().unwrap_or(true), out),
            "service" => via_helper("service_start", json!({ "name": a["name"], "start": a["prev"] }), out),
            "leftovers" => {
                let batch = a["batch"].as_str().unwrap_or("");
                if a["machine"].as_bool().unwrap_or(false) {
                    via_helper("restore_batch", json!({ "batch": batch }), out)?;
                }
                uninstall::restore_user(batch, out)?;
                Ok(Value::Null)
            }
            other => Err(format!("undo: {other}")),
        },
        other => Err(format!("unknown action: {other}")),
    }
}
