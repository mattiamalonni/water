#![cfg_attr(not(windows), allow(dead_code))]
//! The settings window on Windows, drawn with egui (the macOS version is
//! AppKit, see `src/settings.rs`). Same four tabs, same strings, same config.
//!
//! The window lives on its own thread for the whole life of the app: the GUI
//! library only allows one event loop per process, so closing the window just
//! hides it and `show` brings it back.

use crate::{
    config::{self, Config, QuietSlot},
    history::{self, Period},
    i18n, icon, store, APP,
};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2, ViewportCommand,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

const REPO_URL: &str = "https://github.com/mattiamalonni/water";
const WIDTH: f32 = 420.0;
const HEADER_H: f32 = 170.0;

static STARTED: AtomicBool = AtomicBool::new(false);
static CTX: Mutex<Option<egui::Context>> = Mutex::new(None);
/// Set by `welcome` so the first window opens with the introduction on top.
static WELCOME: AtomicBool = AtomicBool::new(false);

/// Open the settings, or bring them back to the front.
pub fn show() {
    if !STARTED.swap(true, Ordering::SeqCst) {
        std::thread::Builder::new()
            .name("water-settings".into())
            .spawn(run)
            .expect("start settings thread");
        return;
    }
    if let Some(ctx) = CTX.lock().unwrap().as_ref() {
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }
}

/// The data behind the window changed elsewhere (a drink from the tray, a new
/// day): redraw.
pub fn refresh() {
    if let Some(ctx) = CTX.lock().unwrap().as_ref() {
        ctx.request_repaint();
    }
}

/// First launch: open the settings with a short introduction.
pub fn welcome() {
    WELCOME.store(true, Ordering::SeqCst);
    show();
}

fn options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(i18n::t().settings_title)
            .with_inner_size([WIDTH, 700.0])
            .with_resizable(false)
            .with_maximize_button(false),
        // DirectX through wgpu works on any PC (even in a VM: software WARP);
        // plain OpenGL is missing on many Windows machines.
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: wgpu_options(),
        #[cfg(windows)]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::windows::EventLoopBuilderExtWindows;
            builder.with_any_thread(true);
        })),
        ..Default::default()
    }
}

fn launch() -> eframe::Result<()> {
    eframe::run_native(
        "Water",
        options(),
        Box::new(|cc| {
            *CTX.lock().unwrap() = Some(cc.egui_ctx.clone());
            Ok(Box::new(SettingsApp::new()))
        }),
    )
}

#[cfg(windows)]
fn run() {
    if let Err(err) = launch() {
        // No console on Windows: leave a note next to the config instead.
        crate::win_log(&format!("settings window failed: {err}"));
    }
    // The event loop can't be created twice, so after a failure there is no
    // point in trying again: stay "started" and let `show` do nothing.
    *CTX.lock().unwrap() = None;
}

#[cfg(not(windows))]
fn run() {}

/// Development only: show this window on a Mac (on the main thread).
#[cfg(not(windows))]
pub fn preview() {
    if let Err(err) = launch() {
        eprintln!("preview failed: {err}");
    }
}

/// Take the best graphics adapter, but accept a software one (Windows' own
/// "WARP", used in virtual machines) rather than giving up.
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::wgpu::DeviceType;
    let mut options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup {
        setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, _surface| {
            adapters
                .iter()
                .max_by_key(|a| match a.get_info().device_type {
                    DeviceType::DiscreteGpu => 4,
                    DeviceType::IntegratedGpu => 3,
                    DeviceType::VirtualGpu => 2,
                    DeviceType::Other => 1,
                    DeviceType::Cpu => 0,
                })
                .cloned()
                .ok_or_else(|| "no graphics adapter found".to_string())
        }));
    }
    options
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Settings,
    Reminders,
    History,
    About,
}

/// A day being corrected from the history chart.
struct Edit {
    date: String,
    title: String,
    drank: u32,
    snoozed: u32,
    dismissed: u32,
}

struct SettingsApp {
    tab: Tab,
    period: Period,
    offset: u32,
    edit: Option<Edit>,
    confirm_reset: bool,
    show_welcome: bool,
    copied_at: Option<std::time::Instant>,
    /// The tab the window height was last fitted to.
    sized_for: Option<Tab>,
}

impl SettingsApp {
    fn new() -> Self {
        Self {
            tab: Tab::Settings,
            period: Period::Week,
            offset: 0,
            edit: None,
            confirm_reset: false,
            show_welcome: WELCOME.swap(false, Ordering::SeqCst),
            copied_at: None,
            sized_for: None,
        }
    }
}

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn blue() -> Color32 {
    rgb(0x4d, 0xa3, 0xff)
}

fn series_color(series: usize) -> Color32 {
    match series {
        0 => rgb(0x4d, 0xa3, 0xff),
        1 => rgb(0xff, 0xa8, 0x33),
        _ => rgb(0x9a, 0xa0, 0xaa),
    }
}

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The close button only hides the window; see the module comment.
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        // Keep the "next reminder" and counters honest while the window is open.
        ctx.request_repaint_after(std::time::Duration::from_secs(5));

        // Each tab gets the height it needs, like the Mac window.
        if self.sized_for != Some(self.tab) {
            self.sized_for = Some(self.tab);
            let height = match self.tab {
                Tab::Settings => 610.0,
                Tab::Reminders => 580.0,
                Tab::History => 670.0,
                Tab::About => 520.0,
            } + if self.show_welcome { 110.0 } else { 0.0 };
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(WIDTH, height)));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::default().inner_margin(0.0))
            .show(ctx, |ui| {
                draw_header(ui);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    let s = i18n::t();
                    for (tab, label) in [
                        (Tab::Settings, s.tab_settings),
                        (Tab::Reminders, s.tab_reminders),
                        (Tab::History, s.tab_history),
                        (Tab::About, s.tab_about),
                    ] {
                        ui.selectable_value(&mut self.tab, tab, label);
                    }
                });
                ui.add_space(6.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::default().inner_margin(egui::Margin::symmetric(16, 4)).show(ui, |ui| {
                        ui.set_width(WIDTH - 32.0);
                        if self.show_welcome {
                            self.welcome_card(ui);
                        }
                        match self.tab {
                            Tab::Settings => settings_tab(ui),
                            Tab::Reminders => reminders_tab(ui),
                            Tab::History => self.history_tab(ui),
                            Tab::About => self.about_tab(ui, ctx),
                        }
                        ui.add_space(12.0);
                    });
                });
            });

        self.edit_window(ctx);
        self.reset_window(ctx);
    }
}

// ---------- header ----------

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Keep the part of a convex polygon below `y` (screen coordinates, y down).
fn clip_below(points: &[Pos2], y: f32) -> Vec<Pos2> {
    let mut out = Vec::new();
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        let (a_in, b_in) = (a.y >= y, b.y >= y);
        if a_in {
            out.push(a);
        }
        if a_in != b_in {
            let t = (y - a.y) / (b.y - a.y);
            out.push(Pos2::new(a.x + (b.x - a.x) * t, y));
        }
    }
    out
}

fn draw_header(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(WIDTH, HEADER_H), Sense::hover());
    let painter = ui.painter_at(rect);
    let (top, bottom) = (rgb(0x5c, 0xaa, 0xff), rgb(0x2a, 0x5f, 0xd6));

    // Vertical gradient, in thin bands.
    let mut y = rect.top();
    while y < rect.bottom() {
        let band = Rect::from_min_max(Pos2::new(rect.left(), y), Pos2::new(rect.right(), (y + 3.0).min(rect.bottom())));
        painter.rect_filled(band, 0.0, lerp_color(top, bottom, (y - rect.top()) / rect.height()));
        y += 3.0;
    }

    // A few translucent waves along the bottom.
    for (k, (amp, lift, alpha, phase)) in [(4.0f32, 15.0f32, 20u8, 0.0f32), (3.0, 10.0, 20, 2.0), (2.5, 6.0, 26, 4.0)]
        .into_iter()
        .enumerate()
    {
        let mut x = rect.left();
        while x < rect.right() {
            let t = (x - rect.left()) / WIDTH;
            let wave = rect.bottom() - lift + amp * (t * 6.0 + phase + k as f32).sin();
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x, wave), Pos2::new(x + 2.0, rect.bottom())),
                0.0,
                Color32::from_white_alpha(alpha),
            );
            x += 2.0;
        }
    }

    let (glasses, goal) = APP
        .get()
        .map(|a| {
            let cfg = a.config.lock().unwrap();
            (cfg.glasses, cfg.goal.max(1))
        })
        .unwrap_or((0, 8));

    // The droplet, filled to today's progress.
    let size = 76.0;
    let (cx, base) = (rect.center().x, rect.top() + 14.0 + size);
    let outline: Vec<Pos2> = icon::polygon()
        .iter()
        .map(|&(ux, uy)| Pos2::new(cx - size / 2.0 + ux as f32 * size, base - uy as f32 * size))
        .collect();
    painter.add(Shape::convex_polygon(outline.clone(), Color32::from_white_alpha(70), Stroke::new(2.0_f32, Color32::from_white_alpha(220))));
    let progress = (glasses as f32 / goal as f32).clamp(0.0, 1.0);
    if progress > 0.0 {
        let level = base - size * (0.02 + 0.8 * progress);
        let water = clip_below(&outline, level);
        if water.len() >= 3 {
            painter.add(Shape::convex_polygon(water, Color32::from_white_alpha(235), Stroke::NONE));
        }
    }

    let s = i18n::t();
    let caption = format!("{} / {}  {}", glasses, goal, s.settings_today);
    let caption_at = Pos2::new(cx, rect.bottom() - 46.0);
    // A soft shadow keeps the text readable over the waves.
    painter.text(caption_at + Vec2::new(0.0, 1.0), Align2::CENTER_CENTER, &caption, FontId::proportional(17.0), Color32::from_black_alpha(70));
    painter.text(caption_at, Align2::CENTER_CENTER, caption, FontId::proportional(17.0), Color32::WHITE);
    let streak = streak_text();
    if !streak.is_empty() {
        painter.text(
            Pos2::new(cx, rect.bottom() - 27.0),
            Align2::CENTER_CENTER,
            streak,
            FontId::proportional(12.0),
            Color32::from_white_alpha(220),
        );
    }
}

fn streak_text() -> String {
    let Some(app) = APP.get() else { return String::new() };
    let goal = app.config.lock().unwrap().goal;
    let stored = store::global().lock().unwrap().load();
    let days = history::streak(&stored.drank, &stored.goals, goal, history::today());
    let s = i18n::t();
    match days {
        0 => String::new(),
        1 => s.streak_one.replace("{}", "1"),
        n => s.streak_many.replace("{}", &n.to_string()),
    }
}

// ---------- shared bits ----------

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text.to_uppercase()).size(11.0).strong().weak());
    ui.add_space(2.0);
}

/// One labelled row inside a card.
fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

fn card(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(12, 6))
        .corner_radius(10.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

fn with_config<R>(f: impl FnOnce(&mut Config) -> R) -> Option<R> {
    let app = APP.get()?;
    let mut cfg = app.config.lock().unwrap();
    let result = f(&mut cfg);
    cfg.save();
    Some(result)
}

fn open_url(url: &str) {
    let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
}

// ---------- Settings tab ----------

fn settings_tab(ui: &mut egui::Ui) {
    let s = i18n::t();
    let Some(app) = APP.get() else { return };
    let cfg = app.config.lock().unwrap().clone();

    heading(ui, s.settings_section_frequency);
    card(ui, |ui| {
        let mut minutes = (cfg.interval_secs / 60).clamp(1, 1440) as f64;
        ui.horizontal(|ui| {
            ui.label(s.settings_interval);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(format!("{} {}", minutes as u64, s.settings_minutes)).color(blue()).strong());
            });
        });
        ui.spacing_mut().slider_width = ui.available_width() - 8.0;
        let changed = ui
            .add(egui::Slider::new(&mut minutes, 5.0..=180.0).step_by(5.0).show_value(false))
            .changed();
        if changed {
            let secs = minutes as u64 * 60;
            with_config(|c| c.interval_secs = secs);
            let mut timer = app.timer.lock().unwrap();
            timer.interval = secs;
            timer.remaining = secs;
        }
    });

    heading(ui, s.settings_section_general);
    card(ui, |ui| {
        row(ui, s.settings_language, |ui| {
            let current = i18n::choice();
            let shown = if current == "auto" { s.lang_auto } else { i18n::native_name(current) };
            let mut picked: Option<&'static str> = None;
            egui::ComboBox::from_id_salt("language").selected_text(shown).show_ui(ui, |ui| {
                for entry in i18n::menu_entries() {
                    match entry {
                        i18n::Entry::Auto => {
                            if ui.selectable_label(current == "auto", s.lang_auto).clicked() {
                                picked = Some("auto");
                            }
                        }
                        i18n::Entry::Language(code) => {
                            if ui.selectable_label(current == code, i18n::native_name(code)).clicked() {
                                picked = Some(code);
                            }
                        }
                        i18n::Entry::Separator => {
                            ui.separator();
                        }
                    }
                }
            });
            if let Some(code) = picked {
                if code != current {
                    with_config(|c| c.language = code.to_string());
                    i18n::set(code);
                    crate::language_changed();
                }
            }
        });
        ui.separator();
        let mut autostart = cfg.autostart;
        row(ui, s.settings_autostart, |ui| {
            if ui.checkbox(&mut autostart, "").changed() {
                with_config(|c| c.autostart = autostart);
                if let Err(err) = config::set_autostart(autostart) {
                    eprintln!("could not update login item: {err}");
                }
            }
        });
    });

    heading(ui, s.settings_section_notifications);
    card(ui, |ui| {
        let mut sound = cfg.sound;
        row(ui, s.settings_sound, |ui| {
            if ui.checkbox(&mut sound, "").changed() {
                with_config(|c| c.sound = sound);
            }
        });
        ui.separator();
        let mut weekly = cfg.weekly_summary;
        row(ui, s.settings_weekly, |ui| {
            if ui.checkbox(&mut weekly, "").changed() {
                with_config(|c| c.weekly_summary = weekly);
            }
        });
        ui.separator();
        row(ui, s.settings_test, |ui| {
            if ui.button(s.settings_test_action).clicked() {
                crate::notify::remind(cfg.glasses, cfg.sound);
            }
        });
    });
}

// ---------- Reminders tab ----------

fn reminders_tab(ui: &mut egui::Ui) {
    let s = i18n::t();
    let Some(app) = APP.get() else { return };
    let cfg = app.config.lock().unwrap().clone();

    card(ui, |ui| {
        let mut goal = cfg.goal;
        row(ui, s.settings_goal, |ui| {
            if ui
                .add(egui::DragValue::new(&mut goal).range(config::MIN_GOAL..=config::MAX_GOAL).speed(0.1))
                .changed()
            {
                with_config(|c| c.goal = goal);
                refresh();
                crate::refresh_tray();
            }
        });
        ui.separator();
        let mut stop = cfg.stop_at_goal;
        row(ui, s.settings_goal_stop, |ui| {
            if ui.checkbox(&mut stop, "").changed() {
                with_config(|c| c.stop_at_goal = stop);
            }
        });
    });

    ui.add_space(6.0);
    card(ui, |ui| {
        let mut away = cfg.skip_when_away;
        row(ui, s.skip_away, |ui| {
            if ui.checkbox(&mut away, "").changed() {
                with_config(|c| c.skip_when_away = away);
            }
        });
        ui.separator();
        let mut meetings = cfg.skip_in_meetings;
        row(ui, s.skip_meetings, |ui| {
            if ui.checkbox(&mut meetings, "").changed() {
                with_config(|c| c.skip_in_meetings = meetings);
            }
        });
    });

    heading(ui, s.quiet_title);
    let mut slots = cfg.quiet_hours.clone();
    let mut changed = false;
    let mut remove: Option<usize> = None;
    card(ui, |ui| {
        if slots.is_empty() {
            ui.label(RichText::new(s.quiet_empty).weak());
        }
        for (i, slot) in slots.iter_mut().enumerate() {
            if i > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                ui.label(s.quiet_start);
                changed |= time_picker(ui, &mut slot.start, ("start", i));
                ui.label(s.quiet_end);
                changed |= time_picker(ui, &mut slot.end, ("end", i));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("✕").on_hover_text(s.quiet_remove).clicked() {
                        remove = Some(i);
                    }
                });
            });
            ui.horizontal(|ui| {
                for day in 0..7u8 {
                    let on = slot.days & (1 << day) != 0;
                    let short: String = s.weekdays[day as usize].chars().take(3).collect();
                    if ui.selectable_label(on, short).clicked() {
                        slot.days ^= 1 << day;
                        changed = true;
                    }
                }
            });
        }
    });
    if let Some(i) = remove {
        slots.remove(i);
        changed = true;
    }
    if slots.len() < config::MAX_QUIET_SLOTS {
        ui.add_space(4.0);
        if ui.button(s.quiet_add).clicked() {
            slots.push(QuietSlot { start: 22 * 60, end: 7 * 60, days: config::ALL_DAYS });
            changed = true;
        }
    }
    if changed {
        with_config(|c| c.quiet_hours = slots);
    }
}

/// Hours and minutes (minutes since midnight). Returns true when changed.
fn time_picker(ui: &mut egui::Ui, minutes: &mut u16, id: (&str, usize)) -> bool {
    let (mut h, mut m) = (*minutes / 60, *minutes % 60);
    let mut changed = false;
    ui.push_id(id, |ui| {
        changed |= ui.add(egui::DragValue::new(&mut h).range(0..=23).custom_formatter(|v, _| format!("{:02}", v as u32))).changed();
        ui.label(":");
        changed |= ui
            .add(egui::DragValue::new(&mut m).range(0..=55).speed(0.5).custom_formatter(|v, _| format!("{:02}", v as u32)))
            .changed();
    });
    if changed {
        *minutes = h * 60 + m;
    }
    changed
}

// ---------- History tab ----------

impl SettingsApp {
    fn history_tab(&mut self, ui: &mut egui::Ui) {
        let s = i18n::t();
        let Some(app) = APP.get() else { return };
        let goal = app.config.lock().unwrap().goal;
        let stored = store::global().lock().unwrap().load();
        let data = history::Data { drank: &stored.drank, snoozed: &stored.snoozed, dismissed: &stored.dismissed };
        let view = history::build(&data, self.period, self.offset, history::today(), goal, s);

        ui.horizontal(|ui| {
            for (period, label) in [(Period::Week, s.period_week), (Period::Month, s.period_month), (Period::Year, s.period_year)] {
                if ui.selectable_value(&mut self.period, period, label).clicked() {
                    self.offset = 0;
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("◀").on_hover_text(s.hist_prev).clicked() {
                self.offset += 1;
            }
            ui.label(RichText::new(&view.title).strong());
            if ui.add_enabled(view.can_next, egui::Button::new("▶")).on_hover_text(s.hist_next).clicked() {
                self.offset = self.offset.saturating_sub(1);
            }
        });
        ui.add_space(6.0);

        // Stacked bars: drank at the bottom, then snoozed, then dismissed.
        let (rect, response) = ui.allocate_exact_size(Vec2::new(WIDTH - 32.0, 170.0), Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, ui.visuals().extreme_bg_color);
        let plot = rect.shrink2(Vec2::new(8.0, 14.0));
        let label_h = 14.0;
        let chart = Rect::from_min_max(plot.min, Pos2::new(plot.max.x, plot.max.y - label_h));
        let tallest = view
            .bars
            .iter()
            .map(|b| b.drank + b.snoozed + b.dismissed)
            .max()
            .unwrap_or(0)
            .max(view.goal.unwrap_or(0))
            .max(1) as f32;
        let n = view.bars.len().max(1) as f32;
        let slot_w = chart.width() / n;
        let bar_w = (slot_w * 0.7).max(1.0);
        let hover = response.hover_pos();
        let mut hovered: Option<usize> = None;
        for (i, bar) in view.bars.iter().enumerate() {
            let x = chart.left() + slot_w * i as f32 + (slot_w - bar_w) / 2.0;
            let slot_rect = Rect::from_min_max(Pos2::new(chart.left() + slot_w * i as f32, rect.top()), Pos2::new(chart.left() + slot_w * (i as f32 + 1.0), rect.bottom()));
            if hover.is_some_and(|p| slot_rect.contains(p)) {
                hovered = Some(i);
                painter.rect_filled(slot_rect, 4.0, Color32::from_white_alpha(10));
            }
            let mut y = chart.bottom();
            for (series, count) in [(0, bar.drank), (1, bar.snoozed), (2, bar.dismissed)] {
                if count == 0 {
                    continue;
                }
                let h = chart.height() * count as f32 / tallest;
                painter.rect_filled(Rect::from_min_max(Pos2::new(x, y - h), Pos2::new(x + bar_w, y)), 2.0, series_color(series));
                y -= h;
            }
            if bar.future {
                painter.rect_stroke(
                    Rect::from_min_max(Pos2::new(x, chart.bottom() - 3.0), Pos2::new(x + bar_w, chart.bottom())),
                    1.0,
                    Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
                    egui::StrokeKind::Inside,
                );
            }
            // Few labels, or they collide.
            let step = if view.bars.len() > 12 { 5 } else { 1 };
            if i % step == 0 || bar.current {
                let color = if bar.current { blue() } else { ui.visuals().weak_text_color() };
                painter.text(
                    Pos2::new(x + bar_w / 2.0, plot.max.y),
                    Align2::CENTER_BOTTOM,
                    &bar.label,
                    FontId::proportional(10.0),
                    color,
                );
            }
        }
        if let Some(goal) = view.goal {
            let y = chart.bottom() - chart.height() * goal as f32 / tallest;
            painter.hline(chart.x_range(), y, Stroke::new(1.0_f32, Color32::from_white_alpha(60)));
        }
        if let Some(i) = hovered {
            let bar = &view.bars[i];
            if !bar.future {
                response.clone().on_hover_ui_at_pointer(|ui| {
                    ui.label(RichText::new(&bar.title).strong());
                    ui.label(format!("{}: {}", s.hist_drank, bar.drank));
                    ui.label(format!("{}: {}", s.hist_snoozed, bar.snoozed));
                    ui.label(format!("{}: {}", s.hist_dismissed, bar.dismissed));
                });
            }
            if response.clicked() {
                if let Some(date) = &bar.date {
                    self.edit = Some(Edit {
                        date: date.clone(),
                        title: bar.title.clone(),
                        drank: bar.drank,
                        snoozed: bar.snoozed,
                        dismissed: bar.dismissed,
                    });
                }
            }
        }

        ui.add_space(8.0);
        card(ui, |ui| {
            row(ui, s.hist_avg, |ui| {
                ui.label(format!("{:.1}", view.average));
            });
            for (series, label, value) in [(0, s.hist_drank, view.drank), (1, s.hist_snoozed, view.snoozed), (2, s.hist_dismissed, view.dismissed)] {
                ui.separator();
                row(ui, label, |ui| {
                    ui.label(RichText::new(value.to_string()).strong());
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.5, series_color(series));
                });
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new(s.hist_edit_hint).weak().size(11.0));
        ui.add_space(8.0);
        if ui.button(s.settings_reset).clicked() {
            self.confirm_reset = true;
        }
    }

    /// Correct the three counts of one day.
    fn edit_window(&mut self, ctx: &egui::Context) {
        let s = i18n::t();
        let Some(edit) = self.edit.as_mut() else { return };
        let (mut save, mut cancel) = (false, false);
        egui::Window::new(&edit.title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(s.edit_day_info);
                ui.add_space(6.0);
                for (series, label, value) in [
                    (0, s.hist_drank, &mut edit.drank),
                    (1, s.hist_snoozed, &mut edit.snoozed),
                    (2, s.hist_dismissed, &mut edit.dismissed),
                ] {
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4.5, series_color(series));
                        ui.label(label);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(egui::DragValue::new(value).range(0..=999));
                        });
                    });
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    save = ui.button(s.button_save).clicked();
                    cancel = ui.button(s.button_cancel).clicked();
                });
            });
        if save {
            if let (Some(edit), Some(app)) = (self.edit.take(), APP.get()) {
                app.config.lock().unwrap().set_day_counts(&edit.date, edit.drank, edit.snoozed, edit.dismissed);
                crate::refresh_tray();
            }
        } else if cancel {
            self.edit = None;
        }
    }

    /// "Erase all history?" confirmation.
    fn reset_window(&mut self, ctx: &egui::Context) {
        if !self.confirm_reset {
            return;
        }
        let s = i18n::t();
        egui::Window::new(s.reset_confirm_title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(300.0);
                ui.label(s.reset_confirm_info);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(s.reset_confirm_action).clicked() {
                        crate::erase_history();
                        self.confirm_reset = false;
                    }
                    if ui.button(s.button_cancel).clicked() {
                        self.confirm_reset = false;
                    }
                });
            });
    }

    fn welcome_card(&mut self, ui: &mut egui::Ui) {
        let s = i18n::t();
        card(ui, |ui| {
            ui.label(RichText::new(s.welcome_title).strong());
            ui.label(s.welcome_body);
            ui.add_space(4.0);
            if ui.button(s.welcome_ok).clicked() {
                self.show_welcome = false;
            }
        });
        ui.add_space(6.0);
    }

    // ---------- About tab ----------

    fn about_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let s = i18n::t();
        ui.vertical_centered(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("Water").size(22.0).strong());
            ui.label(RichText::new(s.about_tagline).weak());
        });
        ui.add_space(10.0);
        card(ui, |ui| {
            row(ui, s.about_version, |ui| {
                ui.label(env!("CARGO_PKG_VERSION"));
            });
            ui.separator();
            row(ui, s.about_updates, |ui| {
                if ui.button(s.about_check).clicked() {
                    open_url(&format!("{REPO_URL}/releases"));
                }
            });
            ui.separator();
            row(ui, s.about_support, |ui| {
                if ui.button(s.about_issue).clicked() {
                    open_url(&format!("{REPO_URL}/issues"));
                }
            });
            ui.separator();
            let recently = self.copied_at.is_some_and(|t| t.elapsed().as_secs() < 2);
            row(ui, s.about_diag, |ui| {
                if ui.button(if recently { s.about_copied } else { s.about_copy }).clicked() {
                    ctx.copy_text(diagnostics_text());
                    self.copied_at = Some(std::time::Instant::now());
                }
            });
            ui.separator();
            row(ui, s.about_data, |ui| {
                if ui.button(s.about_reveal).clicked() {
                    if let Some(dir) = Config::path().parent() {
                        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                    }
                }
            });
        });
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(format!("{} · github.com/mattiamalonni/water", s.about_license)).weak().size(11.0));
        });
    }
}

fn diagnostics_text() -> String {
    let cfg = APP.get().map(|a| a.config.lock().unwrap().clone());
    let mut lines = vec![
        format!("Water {}", env!("CARGO_PKG_VERSION")),
        format!("Windows ({})", std::env::consts::ARCH),
        format!("language: {} (UI {})", cfg.as_ref().map_or("?", |c| c.language.as_str()), i18n::choice()),
        format!("login item: {}", config::is_autostart_installed()),
    ];
    if let Some(c) = cfg {
        lines.push(format!("interval: {} min, goal: {}", c.interval_secs / 60, c.goal));
        lines.push(format!(
            "quiet slots: {}, skip away: {}, skip meetings: {}, stop at goal: {}",
            c.quiet_hours.len(),
            c.skip_when_away,
            c.skip_in_meetings,
            c.stop_at_goal
        ));
        lines.push(format!("weekly summary: {}", c.weekly_summary));
        lines.push(format!("days with data: {}", store::global().lock().unwrap().day_count()));
    }
    lines.join("\n")
}
