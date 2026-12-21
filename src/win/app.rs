//! The Windows app shell: a WinUI application (windows-reactor) that owns the
//! tray icon with its menu and the settings window. The countdown thread, the
//! toasts and the second-launch listener talk to it through `crate::emit`.

use crate::{UserEvent, config, i18n, notify, settings};
use std::{cell::RefCell, collections::VecDeque, sync::Mutex};
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::SetTimer};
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

struct WaterApp;

impl Application for WaterApp {
    type Input = ();
    type Message = Msg;

    fn create(_input: &(), context: &ApplicationContext<Self>) -> Self {
        SENDER.with(|sender| *sender.borrow_mut() = Some(context.sender()));
        connect_events();
        notify::init();
        crate::instance::listen();
        crate::spawn_timer();
        let first_run = crate::APP.get().unwrap().config.lock().unwrap().first_run;
        if first_run {
            settings::welcome();
        }
        if first_run || std::env::var_os("WATER_OPEN_SETTINGS").is_some() {
            context.show_window("settings");
        }
        Self
    }

    fn update(&mut self, message: Msg, context: &ApplicationContext<Self>) {
        let menu = |id: &str| match crate::run_action(id) {
            crate::After::Quit => context.exit(),
            crate::After::Settings => context.show_window("settings"),
            crate::After::Nothing => {}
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

        ApplicationView::new()
            .window::<settings::SettingsWindow>("settings", ())
            .notify_icon(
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
        state.config.lock().unwrap().save();
    }
}
