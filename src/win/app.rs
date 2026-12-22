//! The Windows app shell, in two processes built on WinUI (windows-reactor).
//! The tray one owns the icon, the countdown and the toasts, and never opens a
//! window. The settings window is `water.exe --settings`: closing it gives all
//! its memory back. They share `config.json` and the history on disk, and the
//! window tells the tray about changes over `instance`'s loopback port.

use crate::{UserEvent, config, i18n, notify, settings};
use std::{
    cell::RefCell,
    collections::VecDeque,
    process::{Child, Command},
    sync::Mutex,
};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow,
            SetTimer, ShowWindow,
        },
    },
    core::{HSTRING, PCWSTR},
};
use windows_reactor::*;

#[derive(Clone)]
enum Msg {
    /// An event from the countdown, a toast, the second launch, …
    Event(UserEvent),
    /// A click in the tray menu.
    Menu(String),
}

thread_local! {
    /// The UI thread's way into `update`.
    static SENDER: RefCell<Option<LocalSender<Msg>>> = const { RefCell::new(None) };
}

/// Events waiting for the UI thread. Other threads push; a thread timer on the
/// UI thread (every 200 ms, plenty for toast buttons) delivers them.
static QUEUE: Mutex<VecDeque<UserEvent>> = Mutex::new(VecDeque::new());

unsafe extern "system" fn deliver(_: HWND, _: u32, _: usize, _: u32) {
    let events: Vec<UserEvent> = QUEUE.lock().unwrap().drain(..).collect();
    SENDER.with(|sender| {
        if let Some(sender) = sender.borrow().as_ref() {
            for event in events {
                let _ = sender.send(Msg::Event(event));
            }
        }
    });
}

/// From now on `crate::emit` hands its events to the UI thread.
fn connect_events() {
    let _ = crate::SINK.set(Box::new(|event| QUEUE.lock().unwrap().push_back(event)));
    // A timer without a window belongs to this thread and runs inside the
    // message loop WinUI is about to pump.
    unsafe { SetTimer(None, 0, 200, Some(deliver)) };
}

/// Where the icon file lives: WinUI wants a path, so the embedded copy is
/// written next to the config once.
pub fn icon_path() -> String {
    let path = config::Config::path().with_file_name("water.ico");
    let bytes = include_bytes!("../../assets/icon-windows.ico");
    let up_to_date = std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64);
    if !up_to_date {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, bytes);
    }
    path.to_string_lossy().into_owned()
}

/// Take in what the settings window wrote, and apply what needs applying.
fn sync() {
    let state = crate::APP.get().unwrap();
    let (interval, language) = {
        let mut cfg = state.config.lock().unwrap();
        cfg.refresh();
        (cfg.interval_secs, cfg.language.clone())
    };
    if language != i18n::choice() {
        i18n::set(&language);
    }
    let changed = state.timer.lock().unwrap().interval != interval;
    if changed {
        let mut timer = state.timer_mut();
        timer.interval = interval;
        timer.remaining = interval;
    }
}

/// The settings window's process, while there is one.
#[derive(Default)]
struct Settings(Option<Child>);

impl Settings {
    fn running(&mut self) -> bool {
        self.0
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    /// Open the window, or bring the open one to the front.
    fn show(&mut self, welcome: bool) {
        if self.running() {
            let title = HSTRING::from(i18n::t().settings_title);
            unsafe {
                if let Ok(window) = FindWindowW(PCWSTR::null(), &title) {
                    if IsIconic(window).as_bool() {
                        let _ = ShowWindow(window, SW_RESTORE);
                    }
                    let _ = SetForegroundWindow(window);
                }
            }
            return;
        }
        let spawned = std::env::current_exe().and_then(|exe| {
            let mut command = Command::new(exe);
            command.arg("--settings");
            if welcome {
                command.arg("--welcome");
            }
            command.spawn()
        });
        match spawned {
            Ok(child) => {
                // The click was ours: pass on the right to come to the front.
                unsafe {
                    let _ = AllowSetForegroundWindow(child.id());
                }
                self.0 = Some(child);
            }
            Err(err) => crate::win_log(&format!("could not open the settings: {err}")),
        }
    }

    fn close(&mut self) {
        // Everything is saved as it is changed: nothing to lose.
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
        }
    }
}

struct WaterApp {
    settings: Settings,
}

impl Application for WaterApp {
    type Input = ();
    type Message = Msg;

    fn create(_input: &(), context: &ApplicationContext<Self>) -> Self {
        SENDER.with(|sender| *sender.borrow_mut() = Some(context.sender()));
        connect_events();
        notify::init();
        crate::instance::listen();
        crate::spawn_timer();
        let mut settings = Settings::default();
        let first_run = {
            let mut cfg = crate::APP.get().unwrap().config.lock().unwrap();
            if cfg.first_run {
                // So that the window reads a file, not a blank slate.
                cfg.save();
            }
            cfg.first_run
        };
        crate::autostart::add_flag();
        // Opening the app shows the settings; starting at login only brings
        // the icon.
        let at_login = std::env::args().any(|a| a == crate::autostart::FLAG);
        if first_run || !at_login {
            settings.show(first_run);
        }
        Self { settings }
    }

    fn update(&mut self, message: Msg, context: &ApplicationContext<Self>) {
        // Before acting on anything: never write over the window's changes.
        sync();
        let mut menu = |id: &str| match id {
            // Requests from the settings window.
            "reload" => {}
            "history-erased" => {
                let state = crate::APP.get().unwrap();
                state.config.lock().unwrap().pending_reminder = None;
            }
            "test-notification" => {
                let (glasses, sound) = {
                    let cfg = crate::APP.get().unwrap().config.lock().unwrap();
                    (cfg.glasses, cfg.sound)
                };
                notify::remind(glasses, sound);
            }
            _ => match crate::run_action(id) {
                crate::After::Quit => {
                    self.settings.close();
                    context.exit();
                }
                crate::After::Settings => self.settings.show(false),
                crate::After::Nothing => {}
            },
        };
        match message {
            Msg::Menu(id) | Msg::Event(UserEvent::Menu(id)) => menu(&id),
            Msg::Event(UserEvent::Tick) => crate::on_tick(),
            Msg::Event(UserEvent::Minute) => crate::on_minute(),
            Msg::Event(UserEvent::LanguageChanged) => notify::register_categories(),
            Msg::Event(UserEvent::Refresh | UserEvent::Presence) => {}
        }
    }

    fn view(&self, _input: &(), context: &ApplicationViewContext<Self>) -> ApplicationView {
        let s = i18n::t();
        let state = crate::APP.get().unwrap();
        let (glasses, paused) = {
            let cfg = state.config.lock().unwrap();
            let timer = state.timer.lock().unwrap();
            (cfg.glasses, timer.paused())
        };
        let status = crate::status_line();

        let pause = |key: &str, label: &str| MenuItem::item(key, label);
        let items = vec![
            MenuItem::disabled("status", status.clone()),
            MenuItem::item("drink", s.menu_drink),
            if glasses > 0 {
                MenuItem::item("undo", s.menu_undo)
            } else {
                MenuItem::disabled("undo", s.menu_undo)
            },
            MenuItem::item("snooze", s.menu_snooze),
            MenuItem::submenu(
                "pause",
                s.menu_pause,
                [
                    pause("pause_1h", s.pause_1h),
                    pause("pause_2h", s.pause_2h),
                    pause("pause_tomorrow", s.pause_tomorrow),
                    pause("pause_manual", s.pause_manual),
                    MenuItem::separator("pause_separator"),
                    if paused {
                        MenuItem::item("resume", s.pause_resume)
                    } else {
                        MenuItem::disabled("resume", s.pause_resume)
                    },
                ],
            ),
            MenuItem::separator("separator"),
            MenuItem::item("settings", s.menu_settings),
            MenuItem::item("quit", s.menu_quit),
        ];
        let menu = Menu::new(
            items,
            context.callback(|key: Key| Msg::Menu(key.as_str().unwrap_or_default().to_string())),
        );
        let tooltip = status;

        ApplicationView::new().notify_icon(
            "tray",
            NotifyIcon::new(icon_path())
                .tooltip(tooltip)
                .on_activate(context.callback(|_: ScreenPoint| Msg::Menu("settings".into())))
                .menu(menu),
        )
    }
}

pub fn run() {
    if let Err(err) = App::run_application::<WaterApp>(()) {
        crate::win_log(&format!("the app could not start: {err:?}"));
    }
    // Leaving through "Quit": make sure the day's counters are on disk.
    if let Some(state) = crate::APP.get() {
        let mut cfg = state.config.lock().unwrap();
        cfg.refresh();
        cfg.save();
    }
}

/// The settings process: one window, gone when it is closed.
struct SettingsApp;

impl Application for SettingsApp {
    type Input = ();
    type Message = ();

    fn create(_input: &(), context: &ApplicationContext<Self>) -> Self {
        context.show_window("settings");
        Self
    }

    fn update(&mut self, _message: (), _context: &ApplicationContext<Self>) {}

    fn view(&self, _input: &(), _context: &ApplicationViewContext<Self>) -> ApplicationView {
        ApplicationView::new().window::<settings::SettingsWindow>("settings", ())
    }
}

pub fn run_settings(welcome: bool) {
    // What the tray would want to know: something changed here.
    let _ = crate::SINK.set(Box::new(|_| crate::instance::send("reload")));
    if welcome {
        settings::welcome();
    }
    if let Err(err) = App::run_application::<SettingsApp>(()) {
        crate::win_log(&format!("the settings could not open: {err:?}"));
    }
}
