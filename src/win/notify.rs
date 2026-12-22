//! Reminders as Windows toast notifications, with the same three buttons as on
//! the Mac ("I drank", "In 5 minutes", "Dismiss").

use crate::i18n;
use tauri_winrt_notification::{Duration, Sound, Toast, ToastDismissalReason};
use windows::{UI::Notifications::ToastNotificationManager, core::HSTRING};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

/// Identity the toasts are shown under (the name in the corner of each toast).
/// Registered for the current user in `init`, no installer needed.
const APP_ID: &str = "com.mattiamalonni.water";

/// Windows has no per-app permission prompt that can fail silently.
pub fn notifications_denied() -> bool {
    false
}

pub fn refresh_status() {}

/// Button titles are read from the language each time a toast is built.
pub fn register_categories() {}

/// Remove our older toasts from the notification center, so only the newest
/// reminder is left there to answer.
pub fn clear_delivered() {
    // Failing only means an old toast stays around.
    let _ = ToastNotificationManager::History()
        .and_then(|history| history.ClearWithId(&HSTRING::from(APP_ID)));
}

pub fn init() {
    // Without a registered identity Windows would label the toasts with
    // another app's name.
    let path = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path) {
        let _ = key.set_value("DisplayName", &"Water");
        let _ = key.set_value("IconUri", &crate::win_app::icon_path());
    }
}

pub fn remind(glasses: u32, sound: bool) {
    let s = i18n::t();
    let body = format!("{}\n{}{}", s.notify_message, s.notify_count, glasses);
    show(s.notify_title, &body, sound, true);
}

/// One-off congratulation when today's target is reached.
pub fn goal_reached(goal: u32, sound: bool) {
    let body = i18n::subst(i18n::t().notify_goal, &i18n::glasses(goal));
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
    let s = i18n::t();
    let mut toast = Toast::new(APP_ID)
        .title(title)
        .text1(body)
        .duration(Duration::Long)
        .sound(sound.then_some(Sound::Reminder));
    if with_actions {
        toast = toast
            .add_button(s.action_drink, "drink")
            .add_button(s.action_snooze, "snooze")
            .add_button(s.action_dismiss, "dismiss")
            // A click on the toast itself (not a button) is an answer too:
            // the reminder was seen and left alone.
            .on_activated(|action| {
                crate::menu_action(
                    action
                        .as_deref()
                        .filter(|a| !a.is_empty())
                        .unwrap_or("dismiss"),
                );
                Ok(())
            })
            // Closed by the user. A timeout only moves the toast to the
            // notification center, where its buttons still work: if nobody
            // answers, the next reminder counts it as dismissed.
            .on_dismissed(|reason| {
                if matches!(reason, Some(ToastDismissalReason::UserCanceled)) {
                    crate::menu_action("dismiss");
                }
                Ok(())
            });
    }
    if let Err(err) = toast.show() {
        crate::win_log(&format!("notification failed: {err}"));
    }
}
