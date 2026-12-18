//! Start at login on Windows: a value under the per-user `Run` registry key
//! (Settings → Apps → Startup lists it, so the user can also switch it off there).

use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "Water";

/// Is Water registered to start at login?
pub fn is_autostart_installed() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(VALUE))
        .is_ok()
}

/// Register or remove Water as a login item.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(RUN_KEY)
        .map_err(|err| err.to_string())?;
    if enabled {
        let exe = std::env::current_exe().map_err(|err| err.to_string())?;
        key.set_value(VALUE, &format!("\"{}\"", exe.display()))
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
