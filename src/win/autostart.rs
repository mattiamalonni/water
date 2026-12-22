//! Start at login on Windows: a value under the per-user `Run` registry key
//! (Settings → Apps → Startup lists it, so the user can also switch it off there).

use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "Water";
/// On the registered command: started at login, so only the tray icon.
pub const FLAG: &str = "--autostart";

/// Is Water registered to start at login?
pub fn is_autostart_installed() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(VALUE))
        .is_ok()
}

/// Entries written by older versions lack `FLAG`: add it, leaving the path alone.
pub fn add_flag() {
    let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY) else {
        return;
    };
    if let Ok(command) = key.get_value::<String, _>(VALUE) {
        if !command.ends_with(FLAG) {
            let _ = key.set_value(VALUE, &format!("{command} {FLAG}"));
        }
    }
}

/// Register or remove Water as a login item.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(RUN_KEY)
        .map_err(|err| err.to_string())?;
    if enabled {
        let exe = std::env::current_exe().map_err(|err| err.to_string())?;
        key.set_value(VALUE, &format!("\"{}\" {FLAG}", exe.display()))
            .map_err(|err| err.to_string())
    } else {
        match key.delete_value(VALUE) {
            Ok(()) => Ok(()),
            // Already gone is fine.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.to_string()),
        }
    }
}
