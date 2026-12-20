//! Is the user around, and are they in a meeting? Windows version: input idle
//! time for "away", and the camera privacy log for calls (Windows records which
//! apps are using the camera; there is no calendar to ask).

use windows::Win32::{
    System::SystemInformation::GetTickCount,
    UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

/// No keyboard or mouse input for this long counts as away.
const AWAY_IDLE_SECS: u64 = 10 * 60;

/// Self-test hook: pretend the user is away.
pub static FAKE_AWAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// No input for a while (a locked screen stops input too, so it counts).
pub fn is_away() -> bool {
    FAKE_AWAY.load(std::sync::atomic::Ordering::SeqCst) || idle_seconds() >= AWAY_IDLE_SECS
}

fn idle_seconds() -> u64 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return 0;
        }
        // Both are milliseconds since boot, wrapping together.
        u64::from(GetTickCount().wrapping_sub(info.dwTime)) / 1000
    }
}

/// The camera is on (a call). Windows keeps, per app, when the camera was last
/// switched on and off; "on" is later than "off".
pub fn in_meeting() -> bool {
    const WEBCAM: &str =
        r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam";
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let in_use = |key: &RegKey| -> bool {
        let start: u64 = key.get_value("LastUsedTimeStart").unwrap_or(0);
        let stop: u64 = key.get_value("LastUsedTimeStop").unwrap_or(0);
        start > 0 && start > stop
    };
    for path in [WEBCAM.to_string(), format!(r"{WEBCAM}\NonPackaged")] {
        let Ok(parent) = root.open_subkey(&path) else {
            continue;
        };
        for name in parent.enum_keys().flatten() {
            if let Ok(app) = parent.open_subkey(&name) {
                if in_use(&app) {
                    return true;
                }
            }
        }
    }
    false
}

/// Nothing to ask for on Windows.
#[allow(dead_code)]
pub fn request_calendar_access() {}
