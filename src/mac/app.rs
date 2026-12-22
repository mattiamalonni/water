//! The macOS app shell: a tao event loop that owns the menu-bar item and its
//! menu. The countdown thread, notifications and the settings window talk to
//! it through `crate::emit`. Windows has the same role in `win/app.rs`.

use crate::{
    APP, After, SINK, UserEvent, autostart, debug_log, emit, i18n, icon, instance, notify,
    on_minute, on_tick, presence, run_action, settings, spawn_timer, status_line,
};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApp, NSApplicationActivationPolicy};
use std::sync::Arc;
use tao::{
    event::{Event, StartCause},
    event_loop::{ControlFlow, EventLoopBuilder},
};
use tray_icon::{
    TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};

/// Everything in the tray menu that changes at run time.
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

pub fn run() {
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
            let mtm = MainThreadMarker::new().expect("main thread");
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
                if autostart::migrate_legacy_autostart() {
                    let wanted = APP.get().unwrap().config.lock().unwrap().autostart;
                    if wanted {
                        if let Err(err) = autostart::set_autostart(true) {
                            eprintln!("could not register the login item: {err}");
                        }
                    }
                }
            }
            // Read now: the launch event is gone once this handler returns.
            let at_login = autostart::launched_at_login();
            // First launch: explain before the system asks for notification access.
            if APP.get().unwrap().config.lock().unwrap().first_run {
                settings::welcome();
                // Written now, so it is shown once even if Water never quits cleanly.
                APP.get().unwrap().config.lock().unwrap().save();
            }
            notify::init(mtm);
            #[cfg(windows)]
            notify::init();
            instance::listen();
            #[cfg(feature = "devtools")]
            {
                if std::env::var_os("WATER_SELFTEST").is_some() {
                    crate::spawn_selftest();
                }
                // Guided checks that need a person: see `spawn_guided_checks`.
                if let Some(mode) = std::env::var_os("WATER_CHECK") {
                    crate::spawn_guided_checks(mode.to_string_lossy().into_owned());
                }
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
            // Opening the app shows the settings; starting at login only
            // brings the icon.
            if !at_login {
                settings::show();
            }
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
                debug_log(&format!("presence: away={}", presence::is_away()));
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

/// Build-time helpers that render artwork and exit: `--write-icon out.png` (the
/// app icon) and `--write-dmg-background out.png [--unsigned]` (the installer
/// art). Returns an exit code when one of them ran.
pub fn build_tool(args: &[String]) -> Option<i32> {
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

fn sync_ui(ui: Option<&Ui>) {
    settings::refresh();
    let Some(ui) = ui else { return };
    let state = APP.get().unwrap();
    let cfg = state.config.lock().unwrap();
    let timer = state.timer.lock().unwrap();
    match cfg.tray_style.as_str() {
        "icon" => ui.tray.set_title(None::<&str>),
        "progress" => ui
            .tray
            .set_title(Some(format!("{}/{}", cfg.glasses, cfg.goal))),
        _ => ui.tray.set_title(Some(cfg.glasses.to_string())),
    }
    ui.undo.set_enabled(cfg.glasses > 0);
    let paused = timer.paused();
    drop((cfg, timer));
    ui.status.set_text(status_line());
    ui.resume.set_enabled(paused);
}
