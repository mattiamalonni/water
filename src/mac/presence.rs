//! Is the user around? Used to hold reminders back while they would only pile
//! up unseen, and deliver one when they are back. No camera or calendar access.

use objc2::{rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSDictionary, NSString};

/// No keyboard or mouse input for this long counts as away.
const AWAY_IDLE_SECS: f64 = 10.0 * 60.0;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayIsAsleep(display: u32) -> u32;
    fn CGSessionCopyCurrentDictionary() -> *mut NSDictionary<NSString, AnyObject>;
}

/// Dev-only hook: pretend the user is away.
#[cfg(feature = "devtools")]
pub static FAKE_AWAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Screen locked, display asleep, or no input for a while.
pub fn is_away() -> bool {
    #[cfg(feature = "devtools")]
    if FAKE_AWAY.load(std::sync::atomic::Ordering::SeqCst) {
        return true;
    }
    screen_locked() || display_asleep() || idle_seconds() >= AWAY_IDLE_SECS
}

fn idle_seconds() -> f64 {
    // kCGEventSourceStateCombinedSessionState, kCGAnyInputEventType (~0).
    unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) }
}

fn display_asleep() -> bool {
    unsafe { CGDisplayIsAsleep(CGMainDisplayID()) != 0 }
}

fn screen_locked() -> bool {
    // The session dictionary only has this key while the screen is locked.
    let raw = unsafe { CGSessionCopyCurrentDictionary() };
    let Some(dict) = (unsafe { Retained::from_raw(raw) }) else {
        return false;
    };
    dict.objectForKey(&NSString::from_str("CGSSessionScreenIsLocked"))
        .is_some()
}
