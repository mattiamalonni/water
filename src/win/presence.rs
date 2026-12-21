//! Is the user around? Windows version: input idle time (a locked screen stops
//! input too, so it counts). No camera or calendar access.

use windows::Win32::{
    System::SystemInformation::GetTickCount,
    UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
};

/// No keyboard or mouse input for this long counts as away.
const AWAY_IDLE_SECS: u64 = 10 * 60;

/// Dev-only hook: pretend the user is away.
#[cfg(feature = "devtools")]
pub static FAKE_AWAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// No input for a while (a locked screen stops input too, so it counts).
pub fn is_away() -> bool {
    #[cfg(feature = "devtools")]
    if FAKE_AWAY.load(std::sync::atomic::Ordering::SeqCst) {
        return true;
    }
    idle_seconds() >= AWAY_IDLE_SECS
}

fn idle_seconds() -> u64 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            // Unknown: prefer reminding over silently holding every reminder.
            return 0;
        }
        // Both are milliseconds since boot, wrapping together.
        u64::from(GetTickCount().wrapping_sub(info.dwTime)) / 1000
    }
}
