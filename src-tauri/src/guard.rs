// Rules that decide whether a target sent to the helper service may be changed.
// They are plain functions with no system access, so they are easy to test.
use std::path::{Component, Path};

/// Startup entries that Headroom never changes: Windows Security and the antivirus
pub fn startup_name_locked(s: &str) -> bool {
    let l = s.to_lowercase();
    ["securityhealth", "windows security", "windows defender", "windowsdefender", "bitdefender"].iter().any(|k| l.contains(k))
}

/// Firewall rule names go into a PowerShell `-Name` argument, which accepts wildcards:
/// a name such as `*` would match every rule. Only plain names are allowed.
pub fn fw_rule_name_allowed(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= 256
        && !name.chars().any(|c| c.is_control() || matches!(c, '*' | '?' | '[' | ']' | '\'' | '"' | '`' | '$' | ';' | '|' | '&' | '<' | '>' | '%'))
}

/// Service and driver names are registry key names: no path parts, wildcards or control characters
pub fn service_name_allowed(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 256 && !name.chars().any(|c| c.is_control() || matches!(c, '\\' | '/' | '*' | '?' | '"' | '%'))
}

/// Scheduled task names: never the Microsoft folder, however the path is written
pub fn task_allowed(name: &str) -> bool {
    if name.trim().is_empty() || name.chars().any(|c| c.is_control() || matches!(c, '*' | '?' | '"' | '%')) {
        return false;
    }
    let parts: Vec<String> = name.replace('/', "\\").split('\\').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect();
    !parts.is_empty() && !parts.iter().any(|p| p == ".." || p == ".") && parts[0] != "microsoft"
}

/// Under `\Users\<name>\` only the AppData part may be changed by the helper (program data);
/// documents, desktop, downloads and the rest of a profile are the user's own files.
pub fn other_user_data(p: &Path) -> bool {
    let parts: Vec<String> = p
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    // Only `<drive>\Users\...` counts: a folder named Users deeper down (ProgramData\Vendor\Users) is program data
    match parts.iter().position(|c| c == "users").filter(|i| *i == 0) {
        // Public is shared by all users: its desktop and start menu hold machine-wide shortcuts
        Some(i) if i + 1 < parts.len() && parts[i + 1] == "public" => false,
        Some(i) if i + 2 < parts.len() => parts[i + 2] != "appdata",
        Some(_) => true, // the Users folder itself, or a profile folder
        None => false,
    }
}

/// A junction or link inside AppData can point at a user's documents: check where the path really leads
fn resolves_to_user_data(target: &str) -> bool {
    match std::fs::canonicalize(target) {
        Ok(real) => {
            let t = real.to_string_lossy().to_string();
            other_user_data(Path::new(t.strip_prefix("\\\\?\\").unwrap_or(&t)))
        }
        Err(_) => false,
    }
}

/// First check for every machine leftover the helper is asked to remove.
/// Returns why the item is refused, or None when the other checks (protected paths, registry
/// keys, Windows services) may go on. The client is not trusted: it sends the kind and the target.
pub fn refuse_machine_item(kind: &str, target: &str) -> Option<&'static str> {
    match kind {
        "file" | "lnk" if other_user_data(Path::new(target)) || resolves_to_user_data(target) => Some("a user's own files"),
        "task" if !task_allowed(target) => Some("protected task"),
        "fw" if !fw_rule_name_allowed(target) => Some("firewall rule name not allowed"),
        "run" if startup_name_locked(target) => Some("locked startup entry"),
        "svc" | "drv" if !service_name_allowed(target) => Some("service name not allowed"),
        _ => None,
    }
}

/// Executable file inside a service ImagePath (drivers may use \SystemRoot\ or \??\ prefixes)
pub fn image_file(image: &str, windir: &str) -> String {
    let mut p = image.trim().trim_matches('"').to_string();
    let low = p.to_lowercase();
    if low.starts_with("\\systemroot\\") {
        p = format!("{windir}{}", &p[11..]);
    } else if low.starts_with("system32\\") {
        p = format!("{windir}\\{p}");
    } else if let Some(rest) = p.strip_prefix("\\??\\") {
        p = rest.to_string();
    }
    let low = p.to_lowercase();
    let end = [".exe", ".sys"].iter().filter_map(|x| low.find(x).map(|i| i + 4)).min();
    match end {
        Some(i) => p[..i].to_string(),
        None => p.split_whitespace().next().unwrap_or("").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_users_folder_deeper_in_the_path_is_program_data() {
        assert!(!other_user_data(Path::new("C:\\ProgramData\\Vendor\\Users\\cfg")));
        assert!(!other_user_data(Path::new("C:\\Program Files\\X\\Users\\data")));
        assert!(other_user_data(Path::new("C:\\Users\\bob\\Documents\\x")));
    }

    #[test]
    fn a_junction_from_appdata_to_documents_is_refused() {
        let base = std::env::temp_dir().join(format!("headroom-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let docs = base.join("Users").join("bob").join("Documents");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(docs.join("x.txt"), "x").unwrap();
        let app = base.join("Users").join("bob").join("AppData");
        std::fs::create_dir_all(&app).unwrap();
        let link = app.join("link");
        let ok = std::process::Command::new("cmd").args(["/C", "mklink", "/J", &link.to_string_lossy(), &docs.to_string_lossy()]).output().map(|o| o.status.success()).unwrap_or(false);
        assert!(ok, "could not create the junction");
        let target = link.join("x.txt").to_string_lossy().to_string();
        // The temp folder is itself under AppData, so check the two steps apart: the link is
        // followed to the real folder, and the rule refuses that real folder
        let real = std::fs::canonicalize(&target).unwrap().to_string_lossy().to_lowercase();
        assert!(real.ends_with("users\\bob\\documents\\x.txt") && !real.contains("\\link\\"), "{real}");
        assert!(other_user_data(Path::new("C:\\Users\\bob\\Documents\\x.txt")));
        assert!(!resolves_to_user_data("C:\\this\\does\\not\\exist"));
        let _ = std::process::Command::new("cmd").args(["/C", "rmdir", &link.to_string_lossy()]).output();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn startup_names_that_are_locked() {
        for n in ["SecurityHealth", "SECURITYHEALTH", "Windows Security notification icon", "Windows Defender", "Bitdefender Agent"] {
            assert!(startup_name_locked(n), "{n}");
        }
        for n in ["Spotify", "OneDrive", "Razer Synapse", ""] {
            assert!(!startup_name_locked(n), "{n}");
        }
    }

    #[test]
    fn firewall_names_reject_wildcards_and_injection() {
        for n in ["*", "Rule*", "?", "a[bc]", "x'; Remove-Item C:\\ #", "a|b", "a&b", "a`b", "$x", "", "   ", "a\nb", "100%"] {
            assert!(!fw_rule_name_allowed(n), "{n:?}");
        }
        assert!(!fw_rule_name_allowed(&"a".repeat(257)));
        for n in ["{8F2A5C11-3B7E-4D2A-9C41-0A1B2C3D4E5F}", "Vendor App (TCP-In)", "TCP Query User{ABC}C:\\program files\\app\\app.exe"] {
            assert!(fw_rule_name_allowed(n), "{n}");
        }
    }

    #[test]
    fn service_names_cannot_climb_the_registry() {
        for n in ["", "a\\b", "..\\Other", "svc/x", "svc*", "a\"b", "%x%"] {
            assert!(!service_name_allowed(n), "{n:?}");
        }
        for n in ["VendorUpdater", "vendor-svc_2", "Vendor Service"] {
            assert!(service_name_allowed(n), "{n}");
        }
    }

    #[test]
    fn microsoft_tasks_are_never_allowed() {
        for n in [
            "\\Microsoft\\Windows\\Defrag\\ScheduledDefrag",
            "Microsoft\\Windows\\Defrag\\ScheduledDefrag",
            "\\\\Microsoft\\Windows\\X",
            "/Microsoft/Windows/X",
            "\\MICROSOFT\\Windows\\X",
            "\\ Microsoft \\Windows\\X",
            "Microsoft",
            "\\Vendor\\..\\Microsoft\\Windows\\X",
            "",
            "\\",
            "\\Vendor\\*",
        ] {
            assert!(!task_allowed(n), "{n:?}");
        }
        for n in ["\\Vendor\\Updater", "VendorUpdater", "\\Google\\GoogleUpdateTaskMachineUA", "\\MicrosoftEdgeUpdate\\Task"] {
            assert!(task_allowed(n), "{n}");
        }
    }

    #[test]
    fn only_appdata_of_other_profiles_is_allowed() {
        for p in [
            "C:\\Users\\bob\\Documents\\taxes.pdf",
            "C:\\Users\\bob\\Desktop\\x.lnk",
            "C:\\Users\\bob\\Downloads",
            "C:\\Users\\bob",
            "C:\\Users",
            "c:\\USERS\\Bob\\OneDrive\\file",
            "D:\\Users\\bob\\Pictures",
        ] {
            assert!(other_user_data(Path::new(p)), "{p}");
        }
        for p in [
            "C:\\Users\\bob\\AppData\\Local\\Vendor",
            "C:\\Users\\bob\\appdata\\roaming\\Vendor",
            "C:\\Program Files\\Vendor",
            "C:\\ProgramData\\Vendor",
            "D:\\Games\\Vendor",
            "C:\\Users\\Public\\Desktop\\x.lnk",
        ] {
            assert!(!other_user_data(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn every_kind_of_machine_item_is_checked() {
        let refused = [
            ("fw", "*"),
            ("fw", "Rule?"),
            ("run", "SecurityHealth"),
            ("run", "Bitdefender Agent"),
            ("task", "Microsoft\\Windows\\Defrag\\ScheduledDefrag"),
            ("task", "\\microsoft\\windows\\x"),
            ("file", "C:\\Users\\bob\\Documents\\x.docx"),
            ("lnk", "C:\\Users\\bob\\Desktop\\x.lnk"),
            ("svc", "..\\Other"),
            ("drv", "a\\b"),
        ];
        for (k, t) in refused {
            assert!(refuse_machine_item(k, t).is_some(), "{k} {t}");
        }
        let accepted = [
            ("fw", "{8F2A5C11-3B7E-4D2A-9C41-0A1B2C3D4E5F}"),
            ("run", "Spotify"),
            ("task", "\\Vendor\\Updater"),
            ("file", "C:\\Program Files\\Vendor"),
            ("lnk", "C:\\Users\\Public\\Desktop\\Vendor.lnk"),
            ("svc", "VendorService"),
            ("reg", "HKLM\\SOFTWARE\\Vendor"),
            ("unknown-kind", "anything"),
        ];
        for (k, t) in accepted {
            assert!(refuse_machine_item(k, t).is_none(), "{k} {t}");
        }
    }

    #[test]
    fn image_paths_are_resolved() {
        let w = "c:\\windows";
        assert_eq!(image_file("\"C:\\Program Files\\Vendor\\svc.exe\" -k run", w), "C:\\Program Files\\Vendor\\svc.exe");
        assert_eq!(image_file("\\SystemRoot\\System32\\drivers\\vendor.sys", w), "c:\\windows\\System32\\drivers\\vendor.sys");
        assert_eq!(image_file("system32\\drivers\\vendor.sys", w), "c:\\windows\\system32\\drivers\\vendor.sys");
        assert_eq!(image_file("\\??\\C:\\Vendor\\drv.sys", w), "C:\\Vendor\\drv.sys");
        assert_eq!(image_file("", w), "");
    }
}
