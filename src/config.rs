use serde::{Deserialize, Serialize};
#[cfg(target_os = "macos")]
use std::process::Command;
use std::{collections::BTreeMap, fs, path::PathBuf};

pub const DEFAULT_INTERVAL_SECS: u64 = 30 * 60;
pub const DEFAULT_GOAL: u32 = 8;
pub const MIN_GOAL: u32 = 1;
pub const MAX_GOAL: u32 = 30;
pub const SNOOZE_SECS: u64 = 5 * 60;
/// Label of the LaunchAgent that versions before 0.2 installed.
#[cfg(target_os = "macos")]
const LEGACY_LAUNCH_LABEL: &str = "com.water.reminder";

/// Every day of the week (bit 0 = Monday … bit 6 = Sunday).
pub const ALL_DAYS: u8 = 0b0111_1111;

fn all_days() -> u8 {
    ALL_DAYS
}

/// A time range (minutes since local midnight) with no reminders, on the
/// chosen days. `end < start` wraps past midnight (e.g. 22:00 → 07:00) and
/// belongs to the day it *starts* on: Friday 22:00 → 07:00 also covers
/// Saturday 03:00.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietSlot {
    pub start: u16,
    pub end: u16,
    /// Days it applies to; older configs had no such field and meant "every day".
    #[serde(default = "all_days")]
    pub days: u8,
}

impl QuietSlot {
    /// `weekday`: 0 = Monday … 6 = Sunday.
    pub fn contains(&self, minute: u16, weekday: u8) -> bool {
        let on = |day: u8| self.days & (1 << (day % 7)) != 0;
        if self.start < self.end {
            on(weekday) && (self.start..self.end).contains(&minute)
        } else if self.start > self.end {
            (minute >= self.start && on(weekday)) || (minute < self.end && on(weekday + 6))
        } else {
            false
        }
    }
}

/// Self-test hook: pretend it is Sunday evening once.
pub static FORCE_SUMMARY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub const MAX_QUIET_SLOTS: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Seconds between two reminders.
    pub interval_secs: u64,
    /// Glasses logged today.
    pub glasses: u32,
    /// Local date (`YYYY-MM-DD`) the glass count refers to.
    pub day: String,
    /// Install a LaunchAgent so Water starts at login.
    pub autostart: bool,
    /// Play a sound with the notification.
    pub sound: bool,
    /// UI language: `auto` (from macOS) or `it` / `en` / `fr` / `de`.
    pub language: String,
    /// Daily target, in glasses.
    pub goal: u32,
    /// Stop reminding once today's target is reached.
    pub stop_at_goal: bool,
    /// Hold reminders back while the screen is locked, asleep or idle, and
    /// deliver one when the user is back.
    pub skip_when_away: bool,
    /// Same, during calls (camera on) and calendar meetings.
    pub skip_in_meetings: bool,
    /// Also show the app in the Dock (otherwise: menu bar only, and the Dock
    /// icon appears just while the settings are open).
    pub show_in_dock: bool,
    /// What the menu bar icon shows next to the drop: "count", "progress"
    /// (3/8) or "icon" (nothing).
    pub tray_style: String,
    /// Send a weekly summary on Sunday evening.
    pub weekly_summary: bool,
    /// Date the last weekly summary went out (so it is sent once a week).
    pub last_summary: String,
    /// Time ranges during which reminders are skipped.
    pub quiet_hours: Vec<QuietSlot>,
    /// First launch ever (no config file yet): show the welcome. Not saved.
    #[serde(skip)]
    pub first_run: bool,
    /// Day of the last reminder nobody has answered yet (not saved: a reminder
    /// pending across a restart is simply forgotten).
    #[serde(skip)]
    pub pending_reminder: Option<String>,
}

/// The per-day maps that older versions kept inside `config.json`. They now
/// live in the history database (`store.rs`); this only reads them once so
/// they can be imported.
#[derive(Debug, Default, Deserialize)]
struct LegacyHistory {
    #[serde(default)]
    history: BTreeMap<String, u32>,
    #[serde(default)]
    snoozes: BTreeMap<String, u32>,
    #[serde(default)]
    dismissals: BTreeMap<String, u32>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            interval_secs: DEFAULT_INTERVAL_SECS,
            glasses: 0,
            day: today(),
            autostart: false,
            sound: true,
            language: "auto".into(),
            goal: DEFAULT_GOAL,
            stop_at_goal: false,
            skip_when_away: true,
            skip_in_meetings: false,
            show_in_dock: false,
            tray_style: "count".into(),
            weekly_summary: true,
            last_summary: String::new(),
            quiet_hours: Vec::new(),
            pending_reminder: None,
            first_run: false,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("water")
            .join("config.json")
    }

    pub fn load() -> Self {
        let mut legacy = LegacyHistory::default();
        let mut cfg = match fs::read_to_string(Self::path()) {
            Err(_) => Self {
                first_run: true,
                ..Self::default()
            },
            // Editors on Windows like to start a file with a byte-order mark.
            Ok(text) => serde_json::from_str::<Self>(text.trim_start_matches('\u{feff}'))
                .map(|cfg| {
                    legacy = serde_json::from_str(text.trim_start_matches('\u{feff}'))
                        .unwrap_or_default();
                    cfg
                })
                .unwrap_or_else(|err| {
                    // Don't silently start from scratch and overwrite the user's
                    // history: keep the unreadable file next to it.
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let backup = Self::path().with_extension(format!("json.corrupt-{stamp}"));
                    eprintln!("config unreadable ({err}); kept as {}", backup.display());
                    let _ = fs::rename(Self::path(), backup);
                    Self::default()
                }),
        };

        // Sanitize values coming from a hand-edited config file.
        cfg.interval_secs = cfg.interval_secs.clamp(60, 24 * 60 * 60);
        cfg.quiet_hours
            .retain(|slot| slot.start < 1440 && slot.end < 1440);
        cfg.quiet_hours.truncate(MAX_QUIET_SLOTS);
        cfg.goal = cfg.goal.clamp(MIN_GOAL, MAX_GOAL);
        if !matches!(cfg.tray_style.as_str(), "count" | "progress" | "icon") {
            cfg.tray_style = "count".into();
        }
        if !crate::i18n::CHOICES.contains(&cfg.language.as_str()) {
            cfg.language = "auto".into();
        }
        // Move history out of an older config file into the database, once.
        if !legacy.history.is_empty() || !legacy.snoozes.is_empty() || !legacy.dismissals.is_empty()
        {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = fs::copy(
                Self::path(),
                Self::path().with_extension(format!("json.before-db-{stamp}")),
            );
            crate::store::global().lock().unwrap().import(
                &legacy.history,
                &legacy.snoozes,
                &legacy.dismissals,
            );
            cfg.save(); // rewritten without the history
        }
        // Counts logged on a day the app never got to save must not be lost
        // when the day rolls over.
        cfg.sync_history();
        cfg.roll_day();
        cfg
    }

    /// Mirror today's counter into the history database.
    fn sync_history(&mut self) {
        crate::store::global()
            .lock()
            .unwrap()
            .set_drank(&self.day, self.glasses, self.goal);
    }

    /// Start a fresh counter when the calendar day has changed.
    pub fn roll_day(&mut self) -> bool {
        let now = today();
        if self.day == now {
            return false;
        }
        self.sync_history();
        self.day = now;
        self.glasses = 0;
        true
    }

    /// Today's target has been met and the user asked to stop reminders.
    pub fn goal_silences_reminders(&self) -> bool {
        self.stop_at_goal && self.glasses >= self.goal
    }

    /// Right now falls inside one of the quiet-hours slots.
    pub fn in_quiet_hours(&self) -> bool {
        let (minute, weekday) = (now_minutes(), now_weekday());
        self.quiet_hours
            .iter()
            .any(|slot| slot.contains(minute, weekday))
    }

    /// Reminders should be skipped right now (target met, or a quiet slot).
    pub fn reminders_silenced(&self) -> bool {
        self.goal_silences_reminders() || self.in_quiet_hours()
    }

    /// Sunday evening, not yet sent this week, and not during quiet hours.
    pub fn weekly_summary_due(&self) -> bool {
        if FORCE_SUMMARY.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return true;
        }
        self.weekly_summary
            && now_weekday() == 6
            && now_minutes() >= 18 * 60
            && self.last_summary != today()
            && !self.in_quiet_hours()
    }

    /// Correct all three counts of any day. Zero removes the entry; today's
    /// glasses also update the live counter.
    pub fn set_day_counts(&mut self, date: &str, drank: u32, snoozed: u32, dismissed: u32) {
        self.roll_day();
        if date == self.day {
            self.glasses = drank;
        }
        crate::store::global()
            .lock()
            .unwrap()
            .set_counts(date, drank, snoozed, dismissed, self.goal);
        self.save();
    }

    /// Forget everything counted so far: today's glasses and every day's
    /// glasses, snoozes and dismissals. The caller saves.
    pub fn erase_history(&mut self) {
        self.glasses = 0;
        self.day = today();
        crate::store::global().lock().unwrap().erase_all();
        self.pending_reminder = None;
    }

    /// Take back the last glass logged today.
    pub fn undo_glass(&mut self) {
        self.roll_day();
        self.glasses = self.glasses.saturating_sub(1);
        self.save();
    }

    /// A reminder was just shown. If the previous one was never answered it
    /// counts as dismissed.
    pub fn reminder_shown(&mut self) {
        self.dismiss_pending();
        self.pending_reminder = Some(today());
    }

    /// The pending reminder (if any) was answered with a drink or a snooze.
    pub fn resolve_pending(&mut self) {
        self.pending_reminder = None;
    }

    /// The pending reminder was dismissed (explicitly, or by being ignored).
    pub fn dismiss_pending(&mut self) {
        if let Some(day) = self.pending_reminder.take() {
            crate::store::global()
                .lock()
                .unwrap()
                .add_dismissal(&day, self.goal);
            self.save();
        }
    }

    pub fn record_snooze(&mut self) {
        self.resolve_pending();
        crate::store::global()
            .lock()
            .unwrap()
            .add_snooze(&today(), self.goal);
        self.save();
    }

    pub fn save(&mut self) {
        self.sync_history();
        if let Some(parent) = Self::path().parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            // Write beside the real file and rename over it: readers (and a
            // crash halfway) never see a half-written config.
            let path = Self::path();
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() && fs::rename(&tmp, &path).is_err() {
                let _ = fs::remove_file(&tmp);
            }
        }
    }
}

/// Minutes since local midnight.
pub fn now_minutes() -> u16 {
    let now = local_now();
    now.hour() as u16 * 60 + now.minute() as u16
}

fn local_now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc())
}

/// 0 = Monday … 6 = Sunday.
pub fn now_weekday() -> u8 {
    local_now().weekday().number_days_from_monday()
}

/// The next 08:00 local time, as a point in time.
pub fn tomorrow_morning() -> std::time::SystemTime {
    let now = local_now();
    let at_eight = now.replace_time(time::Time::from_hms(8, 0, 0).unwrap());
    let target = if now < at_eight {
        at_eight
    } else {
        at_eight + time::Duration::days(1)
    };
    target.into()
}

/// "14:30" in local time.
pub fn clock_text(at: std::time::SystemTime) -> String {
    let offset = local_now().offset();
    let local = time::OffsetDateTime::from(at).to_offset(offset);
    format!("{:02}:{:02}", local.hour(), local.minute())
}

pub fn today() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    now.date().to_string()
}

#[cfg(target_os = "macos")]
fn legacy_agent_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library/LaunchAgents")
        .join(format!("{LEGACY_LAUNCH_LABEL}.plist"))
}

/// Remove the LaunchAgent an older version wrote, so the app does not start
/// twice. Returns true when there was one (the caller then re-registers the
/// login item the supported way if the user had it on).
#[cfg(target_os = "macos")]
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
#[cfg(target_os = "macos")]
pub fn is_autostart_installed() -> bool {
    use objc2_service_management::{SMAppService, SMAppServiceStatus};
    let service = unsafe { SMAppService::mainAppService() };
    let status = unsafe { service.status() };
    status == SMAppServiceStatus::Enabled
}

/// Register or remove Water as a login item (System Settings → General →
/// Login Items lists it, so the user can also switch it off there).
#[cfg(target_os = "macos")]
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

#[cfg(windows)]
pub use crate::win_autostart::{is_autostart_installed, set_autostart};

#[cfg(test)]
mod tests {
    use super::*;

    const MON: u8 = 0;
    const FRI: u8 = 4;
    const SAT: u8 = 5;
    const SUN: u8 = 6;

    #[test]
    fn quiet_slot_handles_midnight_wrap() {
        let day = QuietSlot {
            start: 12 * 60,
            end: 14 * 60,
            days: ALL_DAYS,
        };
        assert!(day.contains(12 * 60, MON) && day.contains(13 * 60 + 59, SUN));
        assert!(!day.contains(14 * 60, MON) && !day.contains(9 * 60, MON));

        let night = QuietSlot {
            start: 22 * 60,
            end: 7 * 60,
            days: ALL_DAYS,
        };
        assert!(
            night.contains(23 * 60, MON)
                && night.contains(0, MON)
                && night.contains(6 * 60 + 59, MON)
        );
        assert!(!night.contains(7 * 60, MON) && !night.contains(12 * 60, MON));

        assert!(
            !QuietSlot {
                start: 60,
                end: 60,
                days: ALL_DAYS
            }
            .contains(60, MON)
        );
    }

    #[test]
    fn quiet_slot_respects_days() {
        // Weekend mornings only.
        let weekend = QuietSlot {
            start: 0,
            end: 10 * 60,
            days: 1 << SAT | 1 << SUN,
        };
        assert!(weekend.contains(9 * 60, SAT) && weekend.contains(9 * 60, SUN));
        assert!(!weekend.contains(9 * 60, MON) && !weekend.contains(9 * 60, FRI));

        // A Friday night slot runs into Saturday morning, but not Friday morning.
        let friday_night = QuietSlot {
            start: 22 * 60,
            end: 7 * 60,
            days: 1 << FRI,
        };
        assert!(friday_night.contains(23 * 60, FRI));
        assert!(friday_night.contains(3 * 60, SAT));
        assert!(!friday_night.contains(3 * 60, FRI));
        assert!(!friday_night.contains(23 * 60, SAT));
    }

    #[test]
    fn old_configs_without_days_mean_every_day() {
        let slot: QuietSlot = serde_json::from_str(r#"{"start": 60, "end": 120}"#).unwrap();
        assert_eq!(slot.days, ALL_DAYS);
    }

    #[test]
    fn erasing_history_clears_every_counter() {
        let mut cfg = Config::default();
        cfg.glasses = 5;
        cfg.pending_reminder = Some("2026-12-11".into());
        {
            let store = crate::store::global().lock().unwrap();
            store.set_drank("2026-12-10", 8, 8);
            store.add_snooze("2026-12-10", 8);
            store.add_dismissal("2026-12-11", 8);
        }
        cfg.erase_history();
        assert_eq!(cfg.glasses, 0);
        assert_eq!(crate::store::global().lock().unwrap().day_count(), 0);
        assert!(cfg.pending_reminder.is_none());
    }
}
