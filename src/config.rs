use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf};

pub const DEFAULT_INTERVAL_SECS: u64 = 30 * 60;
/// Version of the `config.json` layout; see `Config::load`.
pub const SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_GOAL: u32 = 8;
pub const MIN_GOAL: u32 = 1;
pub const MAX_GOAL: u32 = 30;
pub const SNOOZE_SECS: u64 = 5 * 60;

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
            // start == end means "all day" (00:00 → 00:00 is the natural way
            // to draw that in the UI), not an empty slot.
            on(weekday)
        }
    }
}

/// Dev-only hook: pretend the week's recap is due once.
#[cfg(feature = "devtools")]
pub static FORCE_SUMMARY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub const MAX_QUIET_SLOTS: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Layout of this file. Bumped when a release changes what the fields
    /// mean; `load` migrates older files (see `SCHEMA_VERSION`).
    #[serde(default = "u32::default")]
    pub schema_version: u32,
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
    /// Also show the app in the Dock (otherwise: menu bar only, and the Dock
    /// icon appears just while the settings are open).
    pub show_in_dock: bool,
    /// What the menu bar icon shows next to the drop: "count", "progress"
    /// (3/8) or "icon" (nothing).
    pub tray_style: String,
    /// Send a weekly summary on Sunday evening.
    pub weekly_summary: bool,
    /// Monday (`YYYY-MM-DD`) of the last week whose summary went out. Older
    /// versions stored the send date there; `load` converts it.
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
            schema_version: SCHEMA_VERSION,
            interval_secs: DEFAULT_INTERVAL_SECS,
            glasses: 0,
            day: today(),
            autostart: false,
            sound: true,
            language: "auto".into(),
            goal: DEFAULT_GOAL,
            stop_at_goal: false,
            skip_when_away: true,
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
        // For screenshots on Windows, where the config folder can't be moved
        // through the environment the way `HOME` moves it on a Mac.
        #[cfg(windows)]
        if let Some(dir) = std::env::var_os("WATER_DATA_DIR") {
            return PathBuf::from(dir).join("config.json");
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("water")
            .join("config.json")
    }

    /// Take in what the other process wrote: the Windows settings window runs
    /// apart from the tray. An unreadable file leaves things as they are.
    #[cfg(windows)]
    pub fn refresh(&mut self) {
        let Ok(text) = fs::read_to_string(Self::path()) else {
            return;
        };
        if let Ok(mut fresh) = serde_json::from_str::<Self>(text.trim_start_matches('\u{feff}')) {
            fresh.first_run = self.first_run;
            fresh.pending_reminder = self.pending_reminder.take();
            *self = fresh;
        }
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
        // Schema 0 (no version field, up to 0.3.x) kept the send date in
        // `last_summary`; the conversion below is that migration. Files from
        // a newer release are read as far as they make sense and saved back
        // with the version this build understands.
        if cfg.schema_version > SCHEMA_VERSION {
            eprintln!(
                "config written by a newer Water (schema {}); unknown settings may be dropped",
                cfg.schema_version
            );
        }
        cfg.schema_version = SCHEMA_VERSION;
        // Older versions stored the *send date* here. Turn it into the week
        // key we use now, so a config written by 0.3.x does not get a second
        // recap right after the upgrade. A fresh install is treated as if
        // this week's recap had already gone out: nothing to recap yet.
        cfg.last_summary = match crate::history::parse_date(&cfg.last_summary) {
            Some(date) => week_key(date),
            None => week_key(crate::history::today()),
        };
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

    /// The Sunday of the week whose recap is due, if any. It normally goes
    /// out Sunday evening, but one missed because the app was closed, paused
    /// or in quiet hours is caught up later in the week.
    pub fn summary_week_end(&self) -> Option<time::Date> {
        #[cfg(feature = "devtools")]
        if FORCE_SUMMARY.swap(false, std::sync::atomic::Ordering::SeqCst) {
            let today = crate::history::today();
            return Some(if today.weekday() == time::Weekday::Sunday {
                today
            } else {
                last_sunday(today)
            });
        }
        if !self.weekly_summary || self.last_summary.is_empty() {
            return None;
        }
        let today = crate::history::today();
        let sunday = if today.weekday() == time::Weekday::Sunday && now_minutes() >= 18 * 60 {
            today
        } else {
            last_sunday(today)
        };
        if self.last_summary == week_key(sunday) || self.in_quiet_hours() {
            return None;
        }
        Some(sunday)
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
            if let Err(err) = fs::create_dir_all(parent) {
                crate::report_persistence_error("the config directory", err);
            }
        }
        let json = match serde_json::to_string_pretty(self) {
            Ok(json) => json,
            Err(err) => {
                crate::report_persistence_error("config.json", err);
                return;
            }
        };
        // Write beside the real file and rename over it: readers (and a
        // crash halfway) never see a half-written config.
        let path = Self::path();
        let tmp = path.with_extension("json.tmp");
        match fs::write(&tmp, json) {
            Ok(()) => {
                if let Err(err) = fs::rename(&tmp, &path) {
                    let _ = fs::remove_file(&tmp);
                    crate::report_persistence_error("config.json", err);
                }
            }
            Err(err) => {
                let _ = fs::remove_file(&tmp);
                crate::report_persistence_error("config.json", err);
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

/// Monday of the week containing `date`: the key kept in `last_summary`.
pub fn week_key(date: time::Date) -> String {
    (date - time::Duration::days(date.weekday().number_days_from_monday() as i64)).to_string()
}

/// Sunday of the last completed week (or `date` itself when it is Sunday).
fn last_sunday(date: time::Date) -> time::Date {
    date - time::Duration::days(date.weekday().number_days_from_monday() as i64 + 1)
}

/// 08:00 local time *tomorrow*, as a point in time. Calendar arithmetic, not
/// "now + 24 h": the latter is an hour off across a daylight-saving change.
pub fn tomorrow_morning() -> std::time::SystemTime {
    let tomorrow = local_now()
        .date()
        .next_day()
        .expect("the day after today exists");
    let wall = tomorrow.with_time(time::Time::from_hms(8, 0, 0).expect("08:00 is a valid time"));
    // Use the offset in force at 08:00 tomorrow, not the one right now.
    let offset = time::UtcOffset::local_offset_at(wall.assume_utc())
        .unwrap_or_else(|_| local_now().offset());
    wall.assume_offset(offset).into()
}

/// "14:30" in local time, using the offset in force at that instant (a pause
/// can end on the other side of a daylight-saving change).
pub fn clock_text(at: std::time::SystemTime) -> String {
    let utc = time::OffsetDateTime::from(at);
    let offset = time::UtcOffset::local_offset_at(utc).unwrap_or_else(|_| local_now().offset());
    let local = utc.to_offset(offset);
    format!("{:02}:{:02}", local.hour(), local.minute())
}

pub fn today() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    now.date().to_string()
}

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

        // Equal ends cover the whole day on the chosen weekdays.
        let whole_day = QuietSlot {
            start: 60,
            end: 60,
            days: ALL_DAYS,
        };
        assert!(whole_day.contains(60, MON) && whole_day.contains(23 * 60, SUN));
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

    #[test]
    fn week_keys_and_last_sunday() {
        let wed = time::Date::from_calendar_date(2026, time::Month::December, 16).unwrap();
        assert_eq!(week_key(wed), "2026-12-14");
        assert_eq!(last_sunday(wed).to_string(), "2026-12-13");
        let sun = time::Date::from_calendar_date(2026, time::Month::December, 20).unwrap();
        assert_eq!(week_key(sun), "2026-12-14");
    }

    #[test]
    fn tomorrow_morning_is_within_a_day_or_two() {
        let now = std::time::SystemTime::now();
        let wake = tomorrow_morning();
        let gap = wake.duration_since(now).unwrap();
        assert!(gap > std::time::Duration::from_secs(60 * 60 * 8 - 60 * 60));
        assert!(gap < std::time::Duration::from_secs(60 * 60 * 33));
        assert_eq!(clock_text(wake), "08:00");
    }

    #[test]
    fn config_without_schema_version_deserializes_as_version_zero() {
        let cfg: Config = serde_json::from_str(r#"{"goal": 6}"#).unwrap();
        assert_eq!((cfg.goal, cfg.schema_version), (6, 0));
        assert_eq!(Config::default().schema_version, SCHEMA_VERSION);
    }
}
