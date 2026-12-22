//! Start at login on macOS: a login item registered with `SMAppService`
//! (System Settings → General → Login Items lists it, so the user can also
//! switch it off there). Windows has the same functions in `win/autostart.rs`.

use objc2::{msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::NSAppleEventManager;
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

/// Did macOS start us as a login item, rather than the user opening the app?
/// It says so in the "open application" event, which can only be read while
/// the app is finishing launching.
pub fn launched_at_login() -> bool {
    const OPEN_APPLICATION: u32 = u32::from_be_bytes(*b"oapp");
    const PROPERTY_DATA: u32 = u32::from_be_bytes(*b"prdt");
    const AS_LOGIN_ITEM: u32 = u32::from_be_bytes(*b"lgit");
    let manager = NSAppleEventManager::sharedAppleEventManager();
    let event: Option<Retained<AnyObject>> = unsafe { msg_send![&manager, currentAppleEvent] };
    let Some(event) = event else {
        return false;
    };
    let id: u32 = unsafe { msg_send![&event, eventID] };
    let data: Option<Retained<AnyObject>> =
        unsafe { msg_send![&event, paramDescriptorForKeyword: PROPERTY_DATA] };
    id == OPEN_APPLICATION
        && data.is_some_and(|data| {
            let code: u32 = unsafe { msg_send![&data, enumCodeValue] };
            code == AS_LOGIN_ITEM
        })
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
