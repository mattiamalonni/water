//! Native macOS notifications through UserNotifications. That framework only
//! works for an app launched from a bundle with an identifier; when running
//! the bare binary (e.g. `cargo run`) we fall back to AppleScript's
//! `display notification`, which also produces a banner.

use crate::i18n;
use block2::RcBlock;
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class,
    rc::Retained,
    runtime::{Bool, ProtocolObject},
};
use objc2_foundation::{NSArray, NSBundle, NSError, NSObject, NSObjectProtocol, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::{
    cell::RefCell,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

/// macOS said no to notifications (or the user switched them off later).
static DENIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn notifications_denied() -> bool {
    DENIED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Re-read the permission and tell the UI when it changes.
pub fn refresh_status() {
    if !has_bundle() {
        return;
    }
    let status = RcBlock::new(
        |settings: std::ptr::NonNull<objc2_user_notifications::UNNotificationSettings>| {
            let denied = unsafe { settings.as_ref() }.authorizationStatus()
                == objc2_user_notifications::UNAuthorizationStatus::Denied;
            if DENIED.swap(denied, std::sync::atomic::Ordering::Relaxed) != denied {
                crate::refresh_tray();
            }
        },
    );
    UNUserNotificationCenter::currentNotificationCenter()
        .getNotificationSettingsWithCompletionHandler(&status);
}

const REMINDER_CATEGORY: &str = "WATER_REMINDER";

thread_local! {
    // The notification center keeps only a weak reference to its delegate.
    static DELEGATE: RefCell<Option<Retained<Delegate>>> = RefCell::new(None);
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "WaterNotificationDelegate"]
    #[thread_kind = MainThreadOnly]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        // Without this, macOS hides banners while the app is frontmost, which
        // is exactly the case when the user presses "Test notification".
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            handler.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        // A button on the banner was pressed. Hand it to the main loop exactly
        // like the equivalent menu item.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            handler: &block2::DynBlock<dyn Fn()>,
        ) {
            crate::debug_log(&format!("banner response: {}", response.actionIdentifier()));
            match response.actionIdentifier().to_string().as_str() {
                "drink" => crate::menu_action("drink"),
                "snooze" => crate::menu_action("snooze"),
                // The button, a tap on the banner, or swiping it away: anything
                // that isn't a drink or a snooze means the reminder was dismissed.
                _ => crate::menu_action("dismiss"),
            }
            handler.call(());
        }
    }
);

fn has_bundle() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

/// Quick actions shown on reminder banners. Titles follow the UI language, so
/// this is called again when the language changes.
pub fn register_categories() {
    if !has_bundle() {
        return;
    }
    let s = i18n::t();
    let action = |id: &str, title: &str| {
        UNNotificationAction::actionWithIdentifier_title_options(
            &NSString::from_str(id),
            &NSString::from_str(title),
            UNNotificationActionOptions::empty(),
        )
    };
    let actions = NSArray::from_retained_slice(&[
        action("drink", s.action_drink),
        action("snooze", s.action_snooze),
        action("dismiss", s.action_dismiss),
    ]);
    let category = UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &NSString::from_str(REMINDER_CATEGORY),
        &actions,
        &NSArray::new(),
        UNNotificationCategoryOptions::CustomDismissAction,
    );
    UNUserNotificationCenter::currentNotificationCenter()
        .setNotificationCategories(&NSSet::from_retained_slice(&[category]));
}

/// Remove reminders still sitting in Notification Center.
pub fn clear_delivered() {
    if has_bundle() {
        UNUserNotificationCenter::currentNotificationCenter().removeAllDeliveredNotifications();
    }
}

/// Install the delegate and ask for permission (macOS shows its prompt once).
pub fn init(mtm: MainThreadMarker) {
    if !has_bundle() {
        return;
    }
    let delegate: Retained<Delegate> = unsafe { objc2::msg_send![mtm.alloc::<Delegate>(), init] };
    let center = UNUserNotificationCenter::currentNotificationCenter();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    DELEGATE.with(|d| *d.borrow_mut() = Some(delegate));
    register_categories();

    let done = RcBlock::new(|granted: Bool, error: *mut NSError| {
        if !granted.as_bool() {
            DENIED.store(true, std::sync::atomic::Ordering::Relaxed);
            crate::refresh_tray();
            let reason = unsafe { error.as_ref() }
                .map(|e| e.localizedDescription().to_string())
                .unwrap_or_else(|| "denied".into());
            eprintln!("notifications not authorised: {reason}");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &done,
    );
    refresh_status();
}

pub fn remind(glasses: u32, sound: bool) {
    let s = i18n::t();
    let body = format!("{}\n{}{}", s.notify_message, s.notify_count, glasses);
    show(i18n::t().notify_title, &body, sound, true);
}

/// One-off congratulation when today's target is reached.
pub fn goal_reached(goal: u32, sound: bool) {
    let body = i18n::t().notify_goal.replace("{}", &i18n::glasses(goal));
    show(i18n::t().notify_title, &body, sound, false);
}

/// Sunday-evening recap.
pub fn weekly_summary(body: &str, sound: bool) {
    show(i18n::t().summary_title, body, sound, false);
}

fn show(title: &str, body: &str, sound: bool, with_actions: bool) {
    crate::debug_log(&format!(
        "notification: [{title}] {body} (actions={with_actions})"
    ));
    if !has_bundle() {
        fallback(body);
        return;
    }

    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    if with_actions {
        content.setCategoryIdentifier(&NSString::from_str(REMINDER_CATEGORY));
    }
    if sound {
        content.setSound(Some(&UNNotificationSound::defaultSound()));
    }

    // A fresh identifier per notification so each one is delivered.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&format!("water-{nanos}")),
        &content,
        None,
    );

    let body = body.to_string();
    let done = RcBlock::new(move |error: *mut NSError| {
        if let Some(error) = unsafe { error.as_ref() } {
            eprintln!(
                "notification failed ({}), using AppleScript fallback",
                error.localizedDescription()
            );
            fallback(&body);
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, Some(&done));
}

fn fallback(body: &str) {
    let escaped = body
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ");
    let script = format!("display notification \"{escaped}\" with title \"Water\"");
    let _ = Command::new("osascript").args(["-e", &script]).spawn();
}
