// No console window next to the tray icon on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

// Platform-specific modules leave some helpers unused on the other system.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod config;
mod history;
mod season;
mod i18n;
mod icon;
mod instance;
mod store;

// The parts that talk to the operating system: one implementation per platform,
// same function names, so the rest of the app doesn't care which it is.
#[cfg(target_os = "macos")]
mod festive;
#[cfg(target_os = "macos")]
mod notify;
#[cfg(target_os = "macos")]
mod presence;
#[cfg(target_os = "macos")]
mod settings;
#[cfg(windows)]
#[path = "win/autostart.rs"]
mod win_autostart;
#[cfg(windows)]
#[path = "win/notify.rs"]
mod notify;
#[cfg(windows)]
#[path = "win/presence.rs"]
mod presence;
#[cfg(windows)]
#[path = "win/settings.rs"]
mod settings;
#[cfg(windows)]
#[path = "win/app.rs"]
mod win_app;
#[cfg(windows)]
#[path = "win/art.rs"]
mod art;

use config::{Config, SNOOZE_SECS};
#[cfg(target_os = "macos")]
use objc2::MainThreadMarker;
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSApp, NSApplicationActivationPolicy};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, SystemTime},
};
#[cfg(target_os = "macos")]
use tao::{
    event::{Event, StartCause},
    event_loop::{ControlFlow, EventLoopBuilder},
};
#[cfg(target_os = "macos")]
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
    TrayIcon, TrayIconBuilder,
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
    /// A reminder came due while the user was away or in a meeting; deliver
    /// one as soon as they are back.
    pub owed: bool,
}

impl TimerState {
    pub fn paused(&self) -> bool {
        self.pause != Pause::Off
    }
}

/// Everything in the tray menu that changes at run time.
#[cfg(target_os = "macos")]
struct Ui {
    tray: TrayIcon,
    status: MenuItem,
    drink: MenuItem,
    undo: MenuItem,
    snooze: MenuItem,
    pause_menu: Submenu,
    /// 1 hour, 2 hours, until tomorrow, until resumed.
    pause_items: [MenuItem; 4],
    resume: MenuItem,
    prefs: MenuItem,
    quit: MenuItem,
}

#[derive(Debug)]
pub struct AppState {
    pub config: Mutex<Config>,
    pub timer: Mutex<TimerState>,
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
    #[cfg(target_os = "macos")]
    let args: Vec<String> = std::env::args().collect();
    #[cfg(target_os = "macos")]
    if let Some(code) = build_tool(&args) {
        std::process::exit(code);
    }
    // One copy at a time; held until the process ends.
    let Some(_instance_lock) = instance::acquire() else {
        return;
    };
    let cfg = Config::load();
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
    run_mac_loop();
    #[cfg(windows)]
    win_app::run();
}

/// The countdown: one thread that wakes every second and tells the main loop
/// what is due.
fn spawn_timer() {
    // macOS may stretch sleeps of idle background apps (App Nap), so the
    // countdown must not assume "one loop = one second": it advances by the
    // wall-clock time that really passed. That also means a reminder that came
    // due while the Mac was asleep fires right after wake-up.
    keep_timer_accurate();
    std::thread::Builder::new()
        .name("water-timer".into())
        .spawn(move || {
            let mut last = SystemTime::now();
            let mut since_minute = 0;
            loop {
                std::thread::sleep(Duration::from_secs(1));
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
                    if timer.remaining % 60 == 0 {
                        emit(UserEvent::Refresh);
                    }
                }
            }
        })
        .unwrap();

}

#[cfg(target_os = "macos")]
fn run_mac_loop() {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let sink_proxy = proxy.clone();
    let _ = SINK.set(Box::new(move |event| {
        let _ = sink_proxy.send_event(event);
    }));

    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        emit(UserEvent::Menu(event.id.0.clone()));
    })));

    spawn_timer();

    let mut ui: Option<Ui> = None;

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;

        if let Event::NewEvents(StartCause::Init) = &event {
            #[cfg(target_os = "macos")]
            let mtm = MainThreadMarker::new().expect("main thread");
            #[cfg(target_os = "macos")]
            {
                // LSUIElement-style behaviour: no Dock icon, no app menu.
                // Menu bar only, unless the user also wants the Dock icon.
                let in_dock = APP.get().unwrap().config.lock().unwrap().show_in_dock;
                NSApp(mtm).setActivationPolicy(if in_dock {
                    NSApplicationActivationPolicy::Regular
                } else {
                    NSApplicationActivationPolicy::Accessory
                });
                settings::set_app_icon(mtm);
                // Older versions started at login through a LaunchAgent.
                if config::migrate_legacy_autostart() {
                    let wanted = APP.get().unwrap().config.lock().unwrap().autostart;
                    if wanted {
                        if let Err(err) = config::set_autostart(true) {
                            eprintln!("could not register the login item: {err}");
                        }
                    }
                }
            }
            // First launch: explain before the system asks for notification access.
            if APP.get().unwrap().config.lock().unwrap().first_run {
                #[cfg(target_os = "macos")]
                settings::welcome(mtm);
                #[cfg(windows)]
                settings::welcome();
            }
            #[cfg(target_os = "macos")]
            notify::init(mtm);
            #[cfg(windows)]
            notify::init();
            instance::listen();
            if std::env::var_os("WATER_SELFTEST").is_some() {
                spawn_selftest();
            }
            // Guided checks that need a person: see `spawn_guided_checks`.
            if let Some(mode) = std::env::var_os("WATER_CHECK") {
                spawn_guided_checks(mode.to_string_lossy().into_owned());
            }

            let s = i18n::t();
            let status = MenuItem::with_id("status", s.status.replace("{}", "0"), false, None);
            let drink = MenuItem::with_id("drink", s.menu_drink, true, None);
            let undo = MenuItem::with_id("undo", s.menu_undo, false, None);
            let snooze = MenuItem::with_id("snooze", s.menu_snooze, true, None);
            let pause_items = [
                MenuItem::with_id("pause_1h", s.pause_1h, true, None),
                MenuItem::with_id("pause_2h", s.pause_2h, true, None),
                MenuItem::with_id("pause_tomorrow", s.pause_tomorrow, true, None),
                MenuItem::with_id("pause_manual", s.pause_manual, true, None),
            ];
            let resume = MenuItem::with_id("resume", s.pause_resume, false, None);
            let pause_menu = Submenu::with_items(
                s.menu_pause,
                true,
                &[
                    &pause_items[0],
                    &pause_items[1],
                    &pause_items[2],
                    &pause_items[3],
                    &PredefinedMenuItem::separator(),
                    &resume,
                ],
            )
            .expect("build pause menu");
            let prefs = MenuItem::with_id("settings", s.menu_settings, true, None);
            let quit = MenuItem::with_id("quit", s.menu_quit, true, None);

            let menu = Menu::new();
            menu.append_items(&[
                &status,
                &drink,
                &undo,
                &snooze,
                &pause_menu,
                &PredefinedMenuItem::separator(),
                &prefs,
                &quit,
            ])
            .expect("build tray menu");

            let builder = TrayIconBuilder::new().with_menu(Box::new(menu));
            // macOS tints a black-and-alpha template to match the menu bar;
            // other trays get the coloured drop.
            #[cfg(target_os = "macos")]
            let builder = builder.with_icon_templated(icon::droplet());
            #[cfg(not(target_os = "macos"))]
            let builder = builder.with_icon(icon::droplet_color());
            let tray = builder
                .with_tooltip(s.tray_tooltip)
                .build()
                .expect("create menu bar icon");

            ui = Some(Ui {
                tray,
                status,
                drink,
                undo,
                snooze,
                pause_menu,
                pause_items,
                resume,
                prefs,
                quit,
            });
            sync_ui(ui.as_ref());
        }

        match event {
            Event::UserEvent(UserEvent::Menu(id)) => {
                match run_action(&id) {
                    After::Quit => {
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    After::Settings => settings::show(),
                    After::Nothing => {}
                }
                sync_ui(ui.as_ref());
            }
            Event::UserEvent(UserEvent::Tick) => {
                on_tick();
                sync_ui(ui.as_ref());
            }
            Event::UserEvent(UserEvent::LanguageChanged) => {
                let s = i18n::t();
                notify::register_categories();
                if let Some(ui) = &ui {
                    ui.drink.set_text(s.menu_drink);
                    ui.undo.set_text(s.menu_undo);
                    ui.snooze.set_text(s.menu_snooze);
                    ui.prefs.set_text(s.menu_settings);
                    ui.quit.set_text(s.menu_quit);
                    ui.pause_menu.set_text(s.menu_pause);
                    ui.pause_items[0].set_text(s.pause_1h);
                    ui.pause_items[1].set_text(s.pause_2h);
                    ui.pause_items[2].set_text(s.pause_tomorrow);
                    ui.pause_items[3].set_text(s.pause_manual);
                    ui.resume.set_text(s.pause_resume);
                    let _ = ui.tray.set_tooltip(Some(s.tray_tooltip));
                }
                sync_ui(ui.as_ref());
            }
            // Clicking the Dock icon: bring up the settings.
            Event::Reopen { .. } => settings::show(),
            Event::UserEvent(UserEvent::Presence) => {
                debug_log(&format!(
                    "presence: away={} camera_or_calendar_meeting={}",
                    presence::is_away(),
                    presence::in_meeting()
                ));
            }
            Event::UserEvent(UserEvent::Minute) => {
                on_minute();
                sync_ui(ui.as_ref());
            }
            Event::UserEvent(UserEvent::Refresh) => {
                sync_ui(ui.as_ref());
            }
            Event::LoopDestroyed => {
                let state = APP.get().unwrap();
                state.config.lock().unwrap().save();
            }
            _ => {}
        }
    });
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
                let mut timer = state.timer.lock().unwrap();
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
                let mut timer = state.timer.lock().unwrap();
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
                let mut timer = state.timer.lock().unwrap();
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
            (cfg.reminders_silenced(), user_unavailable(&cfg))
        };
        if silenced {
            // Quiet hours and a met goal are skipped for good.
        } else if held_back {
            state.timer.lock().unwrap().owed = true;
        } else {
            deliver_reminder();
        }
}

/// Once a minute: weekly summary and reminders that were held back.
pub fn on_minute() {
    send_weekly_summary_if_due();
    deliver_owed_reminder();
}

/// Build-time helpers that render artwork and exit: `--write-icon out.png` (the
/// app icon) and `--write-dmg-background out.png [--unsigned]` (the installer
/// art). Returns an exit code when one of them ran.
#[cfg(target_os = "macos")]
fn build_tool(args: &[String]) -> Option<i32> {
    if let [_, flag, path] = args {
        if flag == "--write-icon" {
            return Some(match settings::write_icon_png(path) {
                Ok(()) => 0,
                Err(err) => {
                    eprintln!("could not write icon: {err}");
                    1
                }
            });
        }
    }
    if let [_, flag, path, rest @ ..] = args {
        if flag == "--write-dmg-background" {
            let unsigned = rest.iter().any(|a| a == "--unsigned");
            return Some(match settings::write_dmg_background(path, unsigned) {
                Ok(()) => 0,
                Err(err) => {
                    eprintln!("could not write background: {err}");
                    1
                }
            });
        }
    }
    None
}

/// "Glasses today: 5 / 8  ·  next in 12 min", the tray menu's first line.
pub fn status_line() -> String {
    let state = APP.get().unwrap();
    let cfg = state.config.lock().unwrap();
    let timer = state.timer.lock().unwrap();
    let s = i18n::t();
    let next = match timer.pause {
        Pause::Manual => s.paused.to_string(),
        Pause::Until(end) => s.status_paused_until.replace("{}", &config::clock_text(end)),
        Pause::Off if cfg.reminders_silenced() => s.status_quiet.to_string(),
        Pause::Off => s
            .status_next
            .replace("{}", &timer.remaining.div_ceil(60).max(1).to_string()),
    };
    let line = format!(
        "{}  ·  {}",
        s.status.replace("{}", &format!("{} / {}", cfg.glasses, cfg.goal)),
        next
    );
    debug_log(&format!("status: {line}"));
    line
}

#[cfg(target_os = "macos")]
fn sync_ui(ui: Option<&Ui>) {
    settings::refresh();
    let Some(ui) = ui else { return };
    let state = APP.get().unwrap();
    let cfg = state.config.lock().unwrap();
    let timer = state.timer.lock().unwrap();
    match cfg.tray_style.as_str() {
        "icon" => ui.tray.set_title(None::<&str>),
        "progress" => ui.tray.set_title(Some(format!("{}/{}", cfg.glasses, cfg.goal))),
        _ => ui.tray.set_title(Some(cfg.glasses.to_string())),
    }
    ui.undo.set_enabled(cfg.glasses > 0);
    let (paused, glasses) = (timer.paused(), cfg.glasses);
    drop((cfg, timer));
    let _ = glasses;
    ui.status.set_text(status_line());
    ui.resume.set_enabled(paused);
}

/// The user is away from the Mac or in a meeting, and asked not to be
/// interrupted then.
fn user_unavailable(cfg: &Config) -> bool {
    (cfg.skip_when_away && presence::is_away()) || (cfg.skip_in_meetings && presence::in_meeting())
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
        !cfg.reminders_silenced() && !user_unavailable(&cfg)
    };
    if ready {
        let mut timer = state.timer.lock().unwrap();
        timer.owed = false;
        timer.remaining = timer.interval;
        drop(timer);
        deliver_reminder();
    }
}

fn set_pause(pause: Pause) {
    APP.get().unwrap().timer.lock().unwrap().pause = pause;
}

/// Sunday evening: a short recap of the week, once.
fn send_weekly_summary_if_due() {
    let state = APP.get().unwrap();
    let (text, sound) = {
        let mut cfg = state.config.lock().unwrap();
        if !cfg.weekly_summary_due() {
            return;
        }
        let s = i18n::t();
        let days = store::global().lock().unwrap().load();
        let summary = history::week_summary(&days.drank, &days.goals, cfg.goal, history::today(), s);
        let diff = summary.total as i64 - summary.previous_total as i64;
        let delta = if diff > 0 { format!("+{diff}") } else { diff.to_string() };
        let text = s
            .summary_body
            .replace("{total}", &summary.total.to_string())
            .replace("{avg}", &format!("{:.1}", summary.average))
            .replace("{days}", &summary.days_at_goal.to_string())
            .replace("{delta}", &delta);
        cfg.last_summary = config::today();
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
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{message}");
    }
}

/// Printed to stderr only when WATER_SELFTEST is set.
pub fn debug_log(message: &str) {
    if std::env::var_os("WATER_SELFTEST").is_some() || std::env::var_os("WATER_CHECK").is_some() {
        eprintln!("SELFTEST {message}");
    }
}

/// `WATER_SELFTEST=1 Water.app/Contents/MacOS/water` walks through the paths
/// that are awkward to click by hand (tray menu, reminder outcomes, weekly
/// summary) and logs what happened, then leaves the app running.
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
        for action in ["pause_1h", "pause_2h", "pause_tomorrow", "pause_manual", "resume"] {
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
        debug_log(&format!("camera in use: {}, away: {}", presence::in_meeting(), presence::is_away()));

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
/// - `presence`: logs away / camera / calendar every 3 seconds; cover the
///   camera, lock the screen or open a meeting event to see them flip.
fn spawn_guided_checks(mode: String) {
    use std::thread::sleep;
    std::thread::spawn(move || {
        let state = APP.get().unwrap();
        match mode.as_str() {
            "banner" => loop {
                {
                    let state = APP.get().unwrap();
                    let glasses = state.config.lock().unwrap().glasses;
                    let (_, snoozes, dismissals) = store::global().lock().unwrap().day(&config::today());
                    debug_log(&format!(
                        "banner check: glasses={glasses} snoozes={snoozes} dismissals={dismissals}"
                    ));
                }
                emit(UserEvent::Tick);
                sleep(Duration::from_secs(20));
            },
            _ => loop {
                // Presence calls touch EventKit, which must stay on the main
                // thread: ask the main loop through a Minute-like event.
                emit(UserEvent::Presence);
                let _ = &state;
                sleep(Duration::from_secs(3));
            },
        }
    });
}

