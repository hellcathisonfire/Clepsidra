//! Windows integration: magnet / .torrent handlers, start with Windows,
//! local time offset. No-ops on other platforms.

use crate::config::Config;

#[cfg(windows)]
mod win {
    use super::Config;
    use winreg::RegKey;
    use winreg::enums::*;

    const PROG_ID: &str = "Clepsidra.Torrent";
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn exe() -> String {
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
    }

    fn classes() -> std::io::Result<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(r"Software\Classes", KEY_ALL_ACCESS)
    }

    fn set_command(root: &RegKey, path: &str, exe: &str) -> std::io::Result<()> {
        let (cmd, _) = root.create_subkey(format!(r"{path}\shell\open\command"))?;
        cmd.set_value("", &format!("\"{exe}\" \"%1\""))?;
        let (icon, _) = root.create_subkey(format!(r"{path}\DefaultIcon"))?;
        icon.set_value("", &format!("\"{exe}\",0"))?;
        Ok(())
    }

    fn register_magnet(exe: &str) -> std::io::Result<()> {
        let c = classes()?;
        let (k, _) = c.create_subkey("magnet")?;
        k.set_value("", &"URL:Magnet link")?;
        k.set_value("URL Protocol", &"")?;
        set_command(&c, "magnet", exe)
    }

    fn register_protocol(exe: &str) -> std::io::Result<()> {
        let c = classes()?;
        let (k, _) = c.create_subkey("clepsidra")?;
        k.set_value("", &"URL:Clepsidra")?;
        k.set_value("URL Protocol", &"")?;
        set_command(&c, "clepsidra", exe)
    }

    /// Chromium browsers installed for this user, by name and extensions page.
    pub fn browsers() -> Vec<(String, String, String)> {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
        let cands: [(&str, &str, Vec<String>); 7] = [
            ("Helium", "helium://extensions", vec![format!(r"{pf}\imput\Helium\Application\chrome.exe"), format!(r"{local}\imput\Helium\Application\chrome.exe")]),
            ("Chrome", "chrome://extensions", vec![format!(r"{pf}\Google\Chrome\Application\chrome.exe"), format!(r"{local}\Google\Chrome\Application\chrome.exe")]),
            ("Edge", "edge://extensions", vec![format!(r"{pf86}\Microsoft\Edge\Application\msedge.exe"), format!(r"{pf}\Microsoft\Edge\Application\msedge.exe")]),
            ("Brave", "brave://extensions", vec![format!(r"{pf}\BraveSoftware\Brave-Browser\Application\brave.exe"), format!(r"{local}\BraveSoftware\Brave-Browser\Application\brave.exe")]),
            ("Vivaldi", "vivaldi://extensions", vec![format!(r"{local}\Vivaldi\Application\vivaldi.exe"), format!(r"{pf}\Vivaldi\Application\vivaldi.exe")]),
            ("Opera", "opera://extensions", vec![format!(r"{local}\Programs\Opera\opera.exe")]),
            ("Firefox", "about:debugging#/runtime/this-firefox", vec![format!(r"{pf}\Mozilla Firefox\firefox.exe")]),
        ];
        cands
            .into_iter()
            .filter_map(|(n, u, paths)| {
                paths.iter().find(|p| std::path::Path::new(p).exists()).map(|p| (n.to_string(), u.to_string(), p.clone()))
            })
            .collect()
    }

    fn unregister_magnet(exe: &str) {
        // Only remove it if it points at us.
        if let Ok(c) = classes() {
            let ours = c
                .open_subkey(r"magnet\shell\open\command")
                .and_then(|k| k.get_value::<String, _>(""))
                .map(|v| v.contains(exe))
                .unwrap_or(false);
            if ours {
                let _ = c.delete_subkey_all("magnet");
            }
        }
    }

    fn register_torrent(exe: &str) -> std::io::Result<()> {
        let c = classes()?;
        let (p, _) = c.create_subkey(PROG_ID)?;
        p.set_value("", &"Torrent file")?;
        set_command(&c, PROG_ID, exe)?;
        let (ext, _) = c.create_subkey(".torrent")?;
        ext.set_value("", &PROG_ID)?;
        ext.set_value("Content Type", &"application/x-bittorrent")?;
        let (owp, _) = ext.create_subkey("OpenWithProgids")?;
        owp.set_value(PROG_ID, &"")?;
        Ok(())
    }

    fn unregister_torrent() {
        if let Ok(c) = classes() {
            let ours = c.open_subkey(".torrent").and_then(|k| k.get_value::<String, _>("")).map(|v| v == PROG_ID).unwrap_or(false);
            if ours {
                if let Ok(k) = c.open_subkey_with_flags(".torrent", KEY_ALL_ACCESS) {
                    let _ = k.delete_value("");
                }
            }
            let _ = c.delete_subkey_all(PROG_ID);
        }
    }

    fn set_autostart(on: bool, exe: &str) -> std::io::Result<()> {
        let run = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_ALL_ACCESS)?;
        if on {
            run.set_value("Clepsidra", &format!("\"{exe}\" --tray"))?;
        } else {
            let _ = run.delete_value("Clepsidra");
        }
        Ok(())
    }

    fn notify_shell() {
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn SHChangeNotify(event: i32, flags: u32, item1: *const core::ffi::c_void, item2: *const core::ffi::c_void);
        }
        // SHCNE_ASSOCCHANGED, SHCNF_IDLIST
        unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()) };
    }

    pub fn apply_integration(cfg: &Config) {
        let exe = exe();
        if exe.is_empty() {
            return;
        }
        let r = if cfg.handle_magnets { register_magnet(&exe) } else { Ok(unregister_magnet(&exe)) };
        if let Err(e) = r {
            tracing::warn!("magnet handler: {e}");
        }
        let r = if cfg.handle_torrent_files { register_torrent(&exe) } else { Ok(unregister_torrent()) };
        if let Err(e) = r {
            tracing::warn!(".torrent handler: {e}");
        }
        if let Err(e) = register_protocol(&exe) {
            tracing::warn!("clepsidra:// handler: {e}");
        }
        if let Err(e) = set_autostart(cfg.start_with_windows, &exe) {
            tracing::warn!("autostart: {e}");
        }
        notify_shell();
    }

    #[repr(C)]
    struct TimeZoneInformation {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: [u16; 8],
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: [u16; 8],
        daylight_bias: i32,
    }

    pub fn utc_offset_secs() -> i64 {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetTimeZoneInformation(tz: *mut TimeZoneInformation) -> u32;
        }
        let mut tz: TimeZoneInformation = unsafe { std::mem::zeroed() };
        let r = unsafe { GetTimeZoneInformation(&mut tz) };
        let extra = match r {
            1 => tz.standard_bias,
            2 => tz.daylight_bias,
            _ => 0,
        };
        -((tz.bias + extra) as i64) * 60
    }
}

#[cfg(windows)]
pub use win::{apply_integration, browsers, utc_offset_secs};

#[cfg(not(windows))]
pub fn apply_integration(_cfg: &Config) {}

#[cfg(not(windows))]
pub fn browsers() -> Vec<(String, String, String)> {
    if crate::demo::enabled() {
        return vec![
            ("Helium".into(), "helium://extensions".into(), String::new()),
            ("Chrome".into(), "chrome://extensions".into(), String::new()),
            ("Firefox".into(), "about:debugging".into(), String::new()),
        ];
    }
    vec![]
}

/// Show a file selected in Explorer (or open its folder elsewhere).
pub fn reveal(path: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = open::that_detached(path.parent().unwrap_or(path));
    }
}
