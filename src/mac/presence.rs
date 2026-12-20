//! Is the user around, and are they in a meeting? Used to hold reminders back
//! while they would only pile up unseen or interrupt a call.

use block2::RcBlock;
use objc2::{
    rc::Retained,
    runtime::{AnyObject, Bool, NSObjectProtocol},
};
use objc2_event_kit::{EKAuthorizationStatus, EKEntityType, EKEventStatus, EKEventStore};
use objc2_foundation::{NSDate, NSDictionary, NSError, NSString};
use std::{cell::RefCell, ffi::c_void};

/// No keyboard or mouse input for this long counts as away.
const AWAY_IDLE_SECS: f64 = 10.0 * 60.0;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayIsAsleep(display: u32) -> u32;
    fn CGSessionCopyCurrentDictionary() -> *mut NSDictionary<NSString, AnyObject>;
}

/// Self-test hook: pretend the user is away.
pub static FAKE_AWAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Screen locked, display asleep, or no input for a while.
pub fn is_away() -> bool {
    FAKE_AWAY.load(std::sync::atomic::Ordering::SeqCst)
        || screen_locked()
        || display_asleep()
        || idle_seconds() >= AWAY_IDLE_SECS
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

// ---- meetings ----

#[repr(C)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreMediaIO", kind = "framework")]
unsafe extern "C" {
    fn CMIOObjectGetPropertyDataSize(
        object: u32,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> i32;
    fn CMIOObjectGetPropertyData(
        object: u32,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: u32,
        used: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

fn fourcc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

/// Some camera is running right now (video call, recording, …). Needs no
/// permission.
fn camera_in_use() -> bool {
    const SYSTEM_OBJECT: u32 = 1;
    let global = fourcc(b"glob");
    let devices = PropertyAddress {
        selector: fourcc(b"dev#"),
        scope: global,
        element: 0,
    };
    let mut size = 0u32;
    unsafe {
        if CMIOObjectGetPropertyDataSize(SYSTEM_OBJECT, &devices, 0, std::ptr::null(), &mut size)
            != 0
            || size == 0
        {
            return false;
        }
        let mut ids = vec![0u32; size as usize / 4];
        let mut used = 0u32;
        if CMIOObjectGetPropertyData(
            SYSTEM_OBJECT,
            &devices,
            0,
            std::ptr::null(),
            size,
            &mut used,
            ids.as_mut_ptr().cast(),
        ) != 0
        {
            return false;
        }
        let running = PropertyAddress {
            selector: fourcc(b"gone"),
            scope: global,
            element: 0,
        };
        ids.iter().take(used as usize / 4).any(|&device| {
            let mut value = 0u32;
            let mut got = 0u32;
            CMIOObjectGetPropertyData(
                device,
                &running,
                0,
                std::ptr::null(),
                4,
                &mut got,
                (&mut value as *mut u32).cast(),
            ) == 0
                && value != 0
        })
    }
}

thread_local! {
    // EventKit is only touched from the main thread, like the rest of the UI.
    static STORE: RefCell<Option<Retained<EKEventStore>>> = const { RefCell::new(None) };
}

fn store() -> Retained<EKEventStore> {
    STORE.with(|s| {
        s.borrow_mut()
            .get_or_insert_with(|| unsafe { EKEventStore::new() })
            .clone()
    })
}

fn calendar_authorized() -> bool {
    let status = unsafe { EKEventStore::authorizationStatusForEntityType(EKEntityType::Event) };
    status == EKAuthorizationStatus::FullAccess
}

/// Ask macOS for calendar access (shows its prompt the first time).
pub fn request_calendar_access() {
    if calendar_authorized() {
        return;
    }
    let done = RcBlock::new(|granted: Bool, _error: *mut NSError| {
        eprintln!("calendar access granted: {}", granted.as_bool());
    });
    let store = store();
    let handler = &*done as *const _ as *mut _;
    unsafe {
        // macOS 14 split calendar access into "full" and "write-only"; older
        // systems only have the single request.
        if store.respondsToSelector(objc2::sel!(requestFullAccessToEventsWithCompletion:)) {
            store.requestFullAccessToEventsWithCompletion(handler);
        } else {
            #[allow(deprecated)]
            store.requestAccessToEntityType_completion(EKEntityType::Event, handler);
        }
    }
}

/// A calendar event with other people is happening now.
fn calendar_meeting_now() -> bool {
    if !calendar_authorized() {
        return false;
    }
    let store = store();
    unsafe {
        let now = NSDate::now();
        let soon = NSDate::dateWithTimeIntervalSinceNow(60.0);
        let predicate = store.predicateForEventsWithStartDate_endDate_calendars(&now, &soon, None);
        store
            .eventsMatchingPredicate(&predicate)
            .iter()
            .any(|event| {
                !event.isAllDay()
                    && event.status() != EKEventStatus::Canceled
                    && event.attendees().is_some_and(|people| people.count() >= 2)
            })
    }
}

/// On a call (camera on) or in a calendar meeting.
pub fn in_meeting() -> bool {
    camera_in_use() || calendar_meeting_now()
}
