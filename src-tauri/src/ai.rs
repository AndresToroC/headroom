// Optional AI (Claude) explanation of unknown processes, programs, services or startup entries.
// Only used if the user saves their own API key and confirms each request. The key is encrypted with DPAPI
// (only that Windows user can decrypt it) and responses are cached locally.
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB},
};

const ENDPOINT: &str = "https://api.anthropic.com/v1/messages";
const MODEL: &str = "claude-opus-5-5";

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Headroom")
}

fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = if protect {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut output)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut output)
        };
        if ok == 0 || output.pbData.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData as _);
        Some(v)
    }
}

pub fn has_key() -> bool {
    dir().join("ai.key").exists()
}

pub fn set_key(key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        let _ = fs::remove_file(dir().join("ai.key"));
        return Ok(());
    }
    let enc = dpapi(key.as_bytes(), true).ok_or("DPAPI")?;
    fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    fs::write(dir().join("ai.key"), enc).map_err(|e| e.to_string())
}

fn get_key() -> Option<String> {
    let enc = fs::read(dir().join("ai.key")).ok()?;
    String::from_utf8(dpapi(&enc, false)?).ok()
}

#[derive(Deserialize)]
pub struct Item {
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub exe: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub extra: String,
}

fn cache_key(it: &Item, lang: &str) -> String {
    format!("{}|{}|{}|{}", it.kind, it.name.to_lowercase(), it.exe.to_lowercase(), lang)
}

fn cache() -> Value {
    fs::read_to_string(dir().join("ai-cache.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}))
}

/// Explains an item in the UI language. What is sent is exactly what the preview shows.
pub fn explain(it: &Item, lang: &str) -> Result<String, String> {
    let ck = cache_key(it, lang);
    if let Some(s) = cache()[&ck].as_str() {
        return Ok(s.to_string());
    }
    let key = get_key().ok_or("no-key")?;
    let language = match lang { "es" => "Spanish", "ru" => "Russian", _ => "English" };
    let system = format!(
        "You explain Windows processes, programs, services and startup entries to a non-technical user of a disk and memory cleanup app. \
Reply in {language}, in plain prose, at most 4 short sentences: what it is and who makes it, whether it is safe to close, disable or uninstall, \
and what the user would notice if they did. If the details are not enough to identify it, say so plainly instead of guessing."
    );
    let user = format!(
        "Kind: {}\nName: {}\nExecutable: {}\nPath: {}\nPublisher: {}\nOther details: {}",
        it.kind, it.name, it.exe, it.path, it.company, it.extra
    );
    let body = json!({
        "model": MODEL,
        "max_tokens": 4096,
        "output_config": { "effort": "low" },
        "fallbacks": "default",
        "system": system,
        "messages": [{ "role": "user", "content": user }]
    });
    let resp = ureq::post(ENDPOINT)
        .timeout(std::time::Duration::from_secs(90))
        .set("content-type", "application/json")
        .set("x-api-key", &key)
        .set("anthropic-version", "2026-10-21")
        .set("anthropic-beta", "server-side-fallback-2026-07-01")
        .send_json(body);
    let v: Value = match resp {
        Ok(r) => r.into_json().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(401, _)) => return Err("invalid-key".into()),
        Err(ureq::Error::Status(429, _)) => return Err("rate-limited".into()),
        Err(ureq::Error::Status(code, r)) => return Err(format!("http {code}: {}", r.into_string().unwrap_or_default())),
        Err(e) => return Err(e.to_string()),
    };
    if v["stop_reason"] == "refusal" {
        return Err("refusal".into());
    }
    let text: String = v["content"]
        .as_array()
        .map(|a| a.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
        .trim()
        .to_string();
    if text.is_empty() {
        return Err("empty".into());
    }
    let mut c = cache();
    c[&ck] = json!(text);
    let _ = fs::create_dir_all(dir());
    let _ = fs::write(dir().join("ai-cache.json"), serde_json::to_vec(&c).unwrap_or_default());
    Ok(text)
}
