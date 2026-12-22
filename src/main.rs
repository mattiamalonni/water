// No console window next to the tray icon on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]
// Platform-specific modules leave some helpers unused on the other system.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod config;
mod history;
mod i18n;
mod icon;
mod instance;
mod season;
mod store;
mod view;

// The parts that talk to the operating system live in `mac/` and `win/`: one
// implementation per platform, same function names. Re-exported at the root so
// the shared code can keep calling `crate::notify`, `crate::settings`, etc.
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::{app as mac_app, autostart, festive, notify, presence, settings};

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::{app as win_app, autostart, festive, notify, presence, settings};

use config::{Config, SNOOZE_SECS};
use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

#[derive(Debug, Clone)]
pub enum UserEvent {
    Menu(String),
    Tick,
    /// Once a minute: housekeeping that doesn't need second precision.
    Minute,
    /// Self-check: log what the presence detectors currently say.
    Presence,
    Refresh,
    LanguageChanged,
}

/// Whether reminders are on hold, and until when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    Off,
    Until(SystemTime),
    /// Until the user resumes from the menu.
    Manual,
}

#[derive(Debug)]
pub struct TimerState {
    pub remaining: u64,
    pub interval: u64,
    pub pause: Pause,
    /// A reminder came due while the user was away; deliver one as soon as
    /// they are back.
    pub owed: bool,
}

impl TimerState {
    pub fn paused(&self) -> bool {
        self.pause != Pause::Off
    }
}

#[derive(Debug)]
pub struct AppState {
    pub config: Mutex<Config>,
    pub timer: Mutex<TimerState>,
}

impl AppState {
    /// Lock the countdown for changing it: the timer thread is woken when the
    /// guard goes away, because it sleeps until the next deadline and must
    /// recompute it. Read-only access can use `timer` directly.
    pub fn timer_mut(&self) -> TimerGuard<'_> {
        TimerGuard(self.timer.lock().unwrap())
    }
}

pub struct TimerGuard<'a>(std::sync::MutexGuard<'a, TimerState>);

impl std::ops::Deref for TimerGuard<'_> {
    type Target = TimerState;
    fn deref(&self) -> &TimerState {
        &self.0
    }
}

impl std::ops::DerefMut for TimerGuard<'_> {
    fn deref_mut(&mut self) -> &mut TimerState {
        &mut self.0
    }
}

impl Drop for TimerGuard<'_> {
    fn drop(&mut self) {
        let (poked, wake) = &TIMER_WAKE;
        *poked.lock().unwrap() = true;
        wake.notify_all();
    }
}

static TIMER_WAKE: (Mutex<bool>, std::sync::Condvar) =
    (Mutex::new(false), std::sync::Condvar::new());

/// Sleep for up to `limit`; `true` if the countdown was changed meanwhile.
fn sleep_until_poked(limit: Duration) -> bool {
    let (poked, wake) = &TIMER_WAKE;
    let guard = poked.lock().unwrap();
    let (mut guard, _) = wake.wait_timeout_while(guard, limit, |p| !*p).unwrap();
    std::mem::take(&mut *guard)
}

/// Seconds until the timer thread has something to do: the minute tick, the
/// end of a pause, or the next whole minute of the countdown (the status line
/// shows minutes) / the reminder itself.
fn next_wait(timer: &TimerState, now: SystemTime, since_minute: u64) -> u64 {
    let to_minute = 60u64.saturating_sub(since_minute).max(1);
    let own = match timer.pause {
        Pause::Manual => u64::MAX,
        Pause::Until(end) => end.duration_since(now).map_or(1, |d| d.as_secs() + 1),
        Pause::Off => match timer.remaining {
            0 => 1,
            r if r % 60 == 0 => 60,
            r => r % 60,
        },
    };
    to_minute.min(own).max(1)
}

pub static APP: OnceLock<Arc<AppState>> = OnceLock::new();
/// Where events for the main loop go: set once the platform's loop exists (tao
/// on the Mac, WinUI on Windows). Callable from any thread.
static SINK: OnceLock<Box<dyn Fn(UserEvent) + Send + Sync>> = OnceLock::new();

pub fn emit(event: UserEvent) {
    if let Some(sink) = SINK.get() {
        sink(event);
    }
}

fn main() {
    // A panic in a release build aborts without a message; on Windows there is
    // no console at all. Keep a trace where the user (or support) can find it.
    std::panic::set_hook(Box::new(|info| {
        let message = format!("Water panicked: {info}");
        #[cfg(windows)]
        win_log(&message);
        #[cfg(not(windows))]
        eprintln!("{message}");
    }));

    #[cfg(target_os = "macos")]
    let args: Vec<String> = std::env::args().collect();
    #[cfg(target_os = "macos")]
    if let Some(code) = mac_app::build_tool(&args) {
        std::process::exit(code);
    }
    // The Windows settings window is this same program, started by the tray.
    #[cfg(windows)]
    if std::env::args().any(|a| a == "--settings") {
        init_state(Config::load());
        win_app::run_settings(std::env::args().any(|a| a == "--welcome"));
        return;
    }
    // One copy at a time; held until the process ends.
    let Some(_instance_lock) = instance::acquire() else {
        return;
    };
    init_state(Config::load());

    #[cfg(target_os = "macos")]
    if let [_, flag, dir] = args.as_slice() {
        if flag == "--write-screenshots" {
            if let Err(err) = settings::write_screenshots(dir) {
                eprintln!("could not write screenshots: {err}");
                std::process::exit(1);
            }
            return;
        }
    }

    #[cfg(target_os = "macos")]
    mac_app::run();
    #[cfg(windows)]
    win_app::run();
}

/// Language and the state every part of the app reads.
fn init_state(cfg: Config) {
    i18n::init(&cfg.language);
    let interval = cfg.interval_secs;
    APP.set(Arc::new(AppState {
        config: Mutex::new(cfg),
        timer: Mutex::new(TimerState {
            remaining: interval,
            interval,
            pause: Pause::Off,
            owed: false,
        }),
    }))
    .unwrap();
}

/// The countdown: one thread that sleeps until something is due (at most a
/// minute) and tells the main loop what it is.
fn spawn_timer() {
    // macOS may stretch sleeps of idle background apps (App Nap), so the
    // countdown must not assume "one sleep = what I asked for": it advances by
    // the wall-clock time that really passed. That also means a reminder that came
    // due while the Mac was asleep fires right after wake-up.
    keep_timer_accurate();
    std::thread::Builder::new()
        .name("water-timer".into())
        .spawn(move || {
            let mut last = SystemTime::now();
            let mut since_minute = 0;
            loop {
                let wait = {
                    let timer = APP.get().unwrap().timer.lock().unwrap();
                    next_wait(&timer, SystemTime::now(), since_minute)
                };
                if sleep_until_poked(Duration::from_secs(wait)) {
                    // The countdown was changed: time that passed so far
                    // belongs to the old state.
                    last = SystemTime::now();
                    continue;
                }
                let now = SystemTime::now();
                let whole = match now.duration_since(last) {
                    Ok(elapsed) => elapsed.as_secs(),
                    Err(_) => {
                        // Clock moved backwards: start counting again from here.
                        last = now;
                        0
                    }
                };
                if whole == 0 {
                    continue;
                }
                last += Duration::from_secs(whole);

                // The loop normally advances one second at a time. A big jump
                // means the Mac was asleep: don't fire what came due meanwhile,
                // just start a fresh countdown.
                if whole > 120 {
                    let state = APP.get().unwrap();
                    let mut timer = state.timer.lock().unwrap();
                    timer.remaining = timer.interval;
                    timer.owed = false;
                    continue;
                }

                since_minute += whole;
                if since_minute >= 60 {
                    since_minute = 0;
                    emit(UserEvent::Minute);
                }

                let state = APP.get().unwrap();
                let mut timer = state.timer.lock().unwrap();
                match timer.pause {
                    Pause::Manual => continue,
                    Pause::Until(end) if now < end => continue,
                    Pause::Until(_) => {
                        // The pause ran out: start a fresh countdown.
                        timer.pause = Pause::Off;
                        timer.remaining = timer.interval;
                        emit(UserEvent::Refresh);
                        continue;
                    }
                    Pause::Off => {}
                }
                if whole >= timer.remaining {
                    timer.remaining = timer.interval;
                    emit(UserEvent::Tick);
                } else {
                    timer.remaining -= whole;
                    // Keep the "next reminder in N min" line current.
                    if timer.remaining % 60 == 0 || whole >= 60 {
                        emit(UserEvent::Refresh);
                    }
                }
            }
        })
        .unwrap();
}

/// What the caller still has to do after `run_action`.
pub enum After {
    Nothing,
    Settings,
    Quit,
}

/// A tray-menu action ("drink", "snooze", …), or one from a notification button.
pub fn run_action(id: &str) -> After {
    match id {
        "drink" => {
            let state = APP.get().unwrap();
            // Crossing the target (not just being above it) earns a cheer.
            let cheer = {
                let mut cfg = state.config.lock().unwrap();
                cfg.roll_day();
                cfg.glasses += 1;
                cfg.resolve_pending();
                cfg.save();
                (cfg.glasses == cfg.goal).then_some((cfg.goal, cfg.sound))
            };
            if let Some((goal, sound)) = cheer {
                notify::goal_reached(goal, sound);
            }
            // Just drank: the next reminder is a full interval away.
            let mut timer = state.timer_mut();
            timer.remaining = timer.interval;
            timer.owed = false;
        }
        "undo" => {
            let state = APP.get().unwrap();
            state.config.lock().unwrap().undo_glass();
        }
        "snooze" => {
            let state = APP.get().unwrap();
            state.config.lock().unwrap().record_snooze();
            let mut timer = state.timer_mut();
            timer.remaining = SNOOZE_SECS;
            timer.owed = false;
        }
        "dismiss" => {
            // From a notification button, or a notification that was
            // tapped or swiped away.
            let state = APP.get().unwrap();
            state.config.lock().unwrap().dismiss_pending();
        }
        "pause_1h" => set_pause(Pause::Until(SystemTime::now() + Duration::from_secs(3600))),
        "pause_2h" => set_pause(Pause::Until(SystemTime::now() + Duration::from_secs(7200))),
        "pause_tomorrow" => set_pause(Pause::Until(config::tomorrow_morning())),
        "pause_manual" => set_pause(Pause::Manual),
        "resume" => {
            let state = APP.get().unwrap();
            let mut timer = state.timer_mut();
            timer.pause = Pause::Off;
            timer.remaining = timer.interval;
        }
        "settings" => return After::Settings,
        "quit" => return After::Quit,
        _ => {}
    }
    After::Nothing
}

/// The countdown reached zero: remind, hold back or skip.
pub fn on_tick() {
    let state = APP.get().unwrap();
    let (silenced, held_back) = {
        let mut cfg = state.config.lock().unwrap();
        if cfg.roll_day() {
            cfg.save();
        }
        (
            cfg.reminders_silenced(),
            cfg.skip_when_away && presence::is_away(),
        )
    };
    if silenced {
        // Quiet hours and a met goal are skipped for good.
    } else if held_back {
        state.timer_mut().owed = true;
    } else {
        deliver_reminder();
    }
}

/// Once a minute: weekly summary and reminders that were held back.
pub fn on_minute() {
    send_weekly_summary_if_due();
    deliver_owed_reminder();
}

/// "Glasses today: 5 / 8  ·  next in 12 min", the tray menu's first line.
pub fn status_line() -> String {
    let state = APP.get().unwrap();
    let cfg = state.config.lock().unwrap();
    let timer = state.timer.lock().unwrap();
    let s = i18n::t();
    let next = match timer.pause {
        Pause::Manual => s.paused.to_string(),
        Pause::Until(end) => i18n::subst(s.status_paused_until, &config::clock_text(end)),
        Pause::Off if cfg.reminders_silenced() => s.status_quiet.to_string(),
        Pause::Off => i18n::subst(
            s.status_next,
            &timer.remaining.div_ceil(60).max(1).to_string(),
        ),
    };
    let line = format!(
        "{}  ·  {}",
        i18n::subst(s.status, &format!("{} / {}", cfg.glasses, cfg.goal)),
        next
    );
    debug_log(&format!("status: {line}"));
    line
}

/// Show the reminder banner (the previous one, if still there, counts as
/// ignored).
fn deliver_reminder() {
    let state = APP.get().unwrap();
    let (glasses, sound) = {
        let mut cfg = state.config.lock().unwrap();
        cfg.reminder_shown();
        (cfg.glasses, cfg.sound)
    };
    notify::clear_delivered();
    notify::remind(glasses, sound);
}

/// A reminder was held back: deliver it once the user is back, unless a pause,
/// quiet hours or a met goal say otherwise.
fn deliver_owed_reminder() {
    let state = APP.get().unwrap();
    {
        let timer = state.timer.lock().unwrap();
        if !timer.owed || timer.paused() {
            return;
        }
    }
    let ready = {
        let cfg = state.config.lock().unwrap();
        !cfg.reminders_silenced() && !(cfg.skip_when_away && presence::is_away())
    };
    if ready {
        let mut timer = state.timer_mut();
        timer.owed = false;
        timer.remaining = timer.interval;
        drop(timer);
        deliver_reminder();
    }
}

fn set_pause(pause: Pause) {
    APP.get().unwrap().timer_mut().pause = pause;
}

/// Sunday evening (or the next chance we get): a short recap of the week, once.
fn send_weekly_summary_if_due() {
    let state = APP.get().unwrap();
    let (text, sound) = {
        let mut cfg = state.config.lock().unwrap();
        let Some(sunday) = cfg.summary_week_end() else {
            return;
        };
        let s = i18n::t();
        let days = store::global().lock().unwrap().load();
        let summary = history::week_summary(&days.drank, &days.goals, cfg.goal, sunday, s);
        let diff = summary.total as i64 - summary.previous_total as i64;
        let delta = if diff > 0 {
            format!("+{diff}")
        } else {
            diff.to_string()
        };
        let text = i18n::fill(
            s.summary_body,
            &[
                ("total", summary.total.to_string()),
                ("avg", format!("{:.1}", summary.average)),
                ("days", summary.days_at_goal.to_string()),
                ("delta", delta),
            ],
        );
        cfg.last_summary = config::week_key(sunday);
        cfg.save();
        (text, cfg.sound)
    };
    notify::weekly_summary(&text, sound);
}

/// Delete all history (glasses, snoozes, dismissals) and zero today's counter.
pub fn erase_history() {
    let state = APP.get().unwrap();
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.erase_history();
        cfg.save();
    }
    refresh_tray();
}

/// Run a menu action ("drink", "snooze", …) from somewhere else, e.g. a
/// button on a notification.
pub fn menu_action(id: &str) {
    emit(UserEvent::Menu(id.to_string()));
}

pub fn refresh_tray() {
    emit(UserEvent::Refresh);
}

pub fn language_changed() {
    emit(UserEvent::LanguageChanged);
}

/// Opt out of App Nap while the app runs, so the 1-second timer isn't throttled.
/// System sleep is still allowed.
#[cfg(not(target_os = "macos"))]
fn keep_timer_accurate() {}

#[cfg(target_os = "macos")]
fn keep_timer_accurate() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Water reminder timer"),
    );
    // Held for the lifetime of the process.
    std::mem::forget(activity);
}

/// Windows apps have no console: problems are appended to `water.log` next to
/// the config instead.
#[cfg(windows)]
pub fn win_log(message: &str) {
    use std::io::Write;
    let path = Config::path().with_file_name("water.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{message}");
    }
}

#[cfg(feature = "devtools")]
/// Printed to stderr only when a dev check is running.
pub fn debug_log(message: &str) {
    if std::env::var_os("WATER_SELFTEST").is_some() || std::env::var_os("WATER_CHECK").is_some() {
        eprintln!("SELFTEST {message}");
    }
}

#[cfg(not(feature = "devtools"))]
pub fn debug_log(_message: &str) {}

/// Set when a write to config.json or history.sqlite failed. Shown in the
/// About tab's diagnostics; the error itself is logged at most once an hour.
static STORAGE_DEGRADED: AtomicBool = AtomicBool::new(false);
static LAST_PERSIST_ERROR: AtomicU64 = AtomicU64::new(0);

pub fn storage_degraded() -> bool {
    STORAGE_DEGRADED.load(Ordering::Relaxed)
}

/// Report a persistence failure instead of swallowing it. The app keeps
/// running with whatever it has in memory, but the user can see what happened.
pub fn report_persistence_error(what: &str, err: impl std::fmt::Display) {
    STORAGE_DEGRADED.store(true, Ordering::Relaxed);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let last = LAST_PERSIST_ERROR.load(Ordering::Relaxed);
    if now.saturating_sub(last) < 3600 {
        return;
    }
    LAST_PERSIST_ERROR.store(now, Ordering::Relaxed);
    let message = format!("could not save {what}: {err}");
    #[cfg(windows)]
    win_log(&message);
    #[cfg(not(windows))]
    eprintln!("{message}");
}

/// `WATER_SELFTEST=1 Water.app/Contents/MacOS/water` walks through the paths
/// that are awkward to click by hand (tray menu, reminder outcomes, weekly
/// summary) and logs what happened, then leaves the app running.
#[cfg(feature = "devtools")]
fn spawn_selftest() {
    use std::thread::sleep;
    std::thread::spawn(|| {
        let pause = || sleep(Duration::from_millis(700));
        let snapshot = |label: &str| {
            let state = APP.get().unwrap();
            let cfg = state.config.lock().unwrap();
            let timer = state.timer.lock().unwrap();
            let (_, snoozes, dismissals) = store::global().lock().unwrap().day(&config::today());
            debug_log(&format!(
                "{label}: owed={} glasses={} snoozes={} dismissals={} pending={} pause={:?} remaining={}/{}",
                timer.owed,
                cfg.glasses,
                snoozes,
                dismissals,
                cfg.pending_reminder.is_some(),
                timer.pause,
                timer.remaining,
                timer.interval
            ));
        };
        let tick = || {
            emit(UserEvent::Tick);
        };

        pause();
        snapshot("start");
        for action in [
            "pause_1h",
            "pause_2h",
            "pause_tomorrow",
            "pause_manual",
            "resume",
        ] {
            menu_action(action);
            pause();
            snapshot(action);
        }

        // A reminder nobody answers, then a second one: the first is dismissed.
        tick();
        pause();
        snapshot("reminder 1 shown");
        tick();
        pause();
        snapshot("reminder 2 shown (1 should be dismissed)");
        // Explicit dismiss of the pending one.
        menu_action("dismiss");
        pause();
        snapshot("dismiss pending");
        // Dismissing again with nothing pending must not count twice.
        menu_action("dismiss");
        pause();
        snapshot("dismiss with nothing pending");

        tick();
        pause();
        menu_action("snooze");
        pause();
        snapshot("reminder then snooze (timer should be 300)");

        tick();
        pause();
        menu_action("drink");
        pause();
        snapshot("reminder then drink (timer should be full)");

        // Undo the last glass.
        menu_action("undo");
        pause();
        snapshot("undo (glasses should drop by one)");

        // Away: the reminder is held back, then delivered once back.
        presence::FAKE_AWAY.store(true, std::sync::atomic::Ordering::SeqCst);
        tick();
        pause();
        snapshot("tick while away (owed, no banner)");
        presence::FAKE_AWAY.store(false, std::sync::atomic::Ordering::SeqCst);
        emit(UserEvent::Minute);
        pause();
        snapshot("back again (owed delivered, timer full)");
        debug_log(&format!("away: {}", presence::is_away()));

        // Weekly summary, as if it were Sunday evening.
        config::FORCE_SUMMARY.store(true, std::sync::atomic::Ordering::SeqCst);
        emit(UserEvent::Minute);
        pause();
        debug_log("SELFTEST DONE");
    });
}

/// `WATER_CHECK=banner|presence` for the parts only a person can trigger:
/// - `banner`: shows a real reminder every 20 seconds; press its buttons and
///   the log prints which one arrived and what it did to the counters.
/// - `presence`: logs away/idle state every 3 seconds; lock the screen or stop
///   touching input for a while to see it flip.
#[cfg(feature = "devtools")]
fn spawn_guided_checks(mode: String) {
    use std::thread::sleep;
    std::thread::spawn(move || match mode.as_str() {
        "banner" => loop {
            {
                let state = APP.get().unwrap();
                let glasses = state.config.lock().unwrap().glasses;
                let (_, snoozes, dismissals) =
                    store::global().lock().unwrap().day(&config::today());
                debug_log(&format!(
                    "banner check: glasses={glasses} snoozes={snoozes} dismissals={dismissals}"
                ));
            }
            emit(UserEvent::Tick);
            sleep(Duration::from_secs(20));
        },
        _ => loop {
            emit(UserEvent::Presence);
            sleep(Duration::from_secs(3));
        },
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timer(remaining: u64, pause: Pause) -> TimerState {
        TimerState {
            remaining,
            interval: 1800,
            pause,
            owed: false,
        }
    }

    #[test]
    fn timer_sleeps_until_the_next_deadline() {
        let now = SystemTime::now();
        // Whole minutes left: wake each minute, but never past the minute tick.
        assert_eq!(next_wait(&timer(1800, Pause::Off), now, 0), 60);
        assert_eq!(next_wait(&timer(1800, Pause::Off), now, 45), 15);
        // Part of a minute left: land on the minute boundary of the countdown.
        assert_eq!(next_wait(&timer(125, Pause::Off), now, 0), 5);
        assert_eq!(next_wait(&timer(30, Pause::Off), now, 0), 30);
        assert_eq!(next_wait(&timer(0, Pause::Off), now, 0), 1);
        // Paused: only the minute tick, or the end of the pause if sooner.
        assert_eq!(next_wait(&timer(1800, Pause::Manual), now, 10), 50);
        let soon = now + Duration::from_secs(20);
        assert_eq!(next_wait(&timer(1800, Pause::Until(soon)), now, 0), 21);
        let over = now - Duration::from_secs(5);
        assert_eq!(next_wait(&timer(1800, Pause::Until(over)), now, 0), 1);
    }
}
