//! Start at login on macOS: a login item registered with `SMAppService`
//! (System Settings → General → Login Items lists it, so the user can also
//! switch it off there). Windows has the same functions in `win/autostart.rs`.

use std::{fs, path::PathBuf, process::Command};

/// Label of the LaunchAgent that versions before 0.2 installed.
const LEGACY_LAUNCH_LABEL: &str = "com.water.reminder";

fn legacy_agent_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library/LaunchAgents")
        .join(format!("{LEGACY_LAUNCH_LABEL}.plist"))
}

/// Remove the LaunchAgent an older version wrote, so the app does not start
/// twice. Returns true when there was one (the caller then re-registers the
/// login item the supported way if the user had it on).
pub fn migrate_legacy_autostart() -> bool {
    let path = legacy_agent_path();
    if !path.exists() {
        return false;
    }
    let _ = Command::new("launchctl").arg("unload").arg(&path).output();
    let _ = fs::remove_file(&path);
    true
}

/// Is Water registered as a login item?
pub fn is_autostart_installed() -> bool {
    use objc2_service_management::{SMAppService, SMAppServiceStatus};
    let service = unsafe { SMAppService::mainAppService() };
    let status = unsafe { service.status() };
    status == SMAppServiceStatus::Enabled
}

/// Register or remove Water as a login item (System Settings → General →
/// Login Items lists it, so the user can also switch it off there).
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    use objc2_service_management::SMAppService;
    let service = unsafe { SMAppService::mainAppService() };
    let result = if enabled {
        unsafe { service.registerAndReturnError() }
    } else {
        unsafe { service.unregisterAndReturnError() }
    };
    result.map_err(|err| err.localizedDescription().to_string())
}
