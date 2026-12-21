//! The settings window on Windows: WinUI 3 through windows-reactor (the macOS
//! version is AppKit, see `src/mac/settings.rs`). Same four tabs, same strings, same
//! config. The window is declared by the application (`app.rs`); showing it again
//! after it was closed builds a fresh component.

use crate::{
    APP, art,
    config::{self, Config, QuietSlot},
    history::{self, Period},
    i18n, store,
};
use std::{
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use windows_reactor::*;

const WIDTH: f64 = 420.0;
const HEADER_H: f64 = 170.0;
const CHART_W: f64 = 388.0;
const CHART_H: f64 = 170.0;

/// Set by `welcome` so the window opens with the introduction on top.
static WELCOME: AtomicBool = AtomicBool::new(false);

/// Open the settings, or bring them back to the front.
pub fn show() {
    crate::emit(crate::UserEvent::Menu("settings".into()));
}

/// The data behind the window changed elsewhere: the window re-reads it every
/// second while it is open, so there is nothing to do.
pub fn refresh() {}

/// First launch: open the settings with a short introduction.
pub fn welcome() {
    WELCOME.store(true, Ordering::SeqCst);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Settings,
    Reminders,
    History,
    About,
}

/// A day being corrected from the history chart.
#[derive(Clone)]
struct Edit {
    date: String,
    title: String,
    drank: f64,
    snoozed: f64,
    dismissed: f64,
}

#[derive(Clone)]
pub enum Message {
    Tab(Option<String>),
    HeaderClick(bool),
    PokeDrop,
    Tick,
    Interval(f64),
    Language(Option<usize>),
    Autostart(bool),
    Sound(bool),
    Weekly(bool),
    TestNotification,
    Goal(Option<f64>),
    StopAtGoal(bool),
    SkipAway(bool),
    SkipMeetings(bool),
    QuietTime {
        slot: usize,
        end: bool,
        index: Option<usize>,
    },
    QuietDay {
        slot: usize,
        day: u8,
        on: Option<bool>,
    },
    QuietAdd,
    QuietRemove(usize),
    Period(Option<String>),
    Older,
    Newer,
    OpenDay(String, String, u32, u32, u32),
    EditField(usize, Option<f64>),
    EditClosed(ContentDialogResult),
    AskReset,
    ResetClosed(ContentDialogResult),
    CloseWelcome,
    Open(String),
    CopyDiagnostics,
    ShowData,
}

pub struct SettingsWindow {
    tab: Tab,
    period: Period,
    offset: u32,
    edit: Option<Edit>,
    confirm_reset: bool,
    welcome: bool,
    copied: bool,
    timer: Option<ComponentTimer>,
    /// The frame on screen and the one decoding offscreen for the next tick.
    banner: EncodedImage,
    pending: EncodedImage,
}

/// What the banner is drawing right now.
fn banner_state() -> (u32, u32, bool) {
    let (glasses, goal) = crate::APP
        .get()
        .map(|a| {
            let c = a.config.lock().unwrap();
            (c.glasses, c.goal.max(1))
        })
        .unwrap_or((0, 8));
    (glasses, goal, !crate::season::reduced_motion())
}

impl Component for SettingsWindow {
    type Input = ();
    type Message = Message;

    fn create(_input: &(), context: &ComponentContext<Self>) -> Self {
        let (glasses, goal, animate) = banner_state();
        let first = art::banner_image(glasses, goal, animate);
        Self {
            tab: Tab::Settings,
            period: Period::Week,
            offset: 0,
            edit: None,
            confirm_reset: false,
            welcome: WELCOME.swap(false, Ordering::SeqCst),
            copied: false,
            timer: Some(context.set_timeout(frame_delay(), Message::Tick)),
            banner: first.clone(),
            pending: first,
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        let s = i18n::t();
        match message {
            Message::Tick => {
                self.copied = false;
                // Advance the artwork clock once per frame, then show the frame
                // the hidden image has been decoding and start decoding the
                // next one. WinUI keeps displaying a decoded source while we
                // swap, so there is no blank frame between animations.
                let (glasses, goal, animate) = banner_state();
                art::advance(animate);
                let next = art::banner_image(glasses, goal, animate);
                self.banner = std::mem::replace(&mut self.pending, next);
                self.timer = Some(context.set_timeout(frame_delay(), Message::Tick));
            }
            Message::HeaderClick(alt) => {
                if alt {
                    crate::season::secret_click(true);
                } else if crate::season::is_season() && !crate::season::reduced_motion() {
                    crate::season::flurry();
                }
            }
            Message::PokeDrop => {
                if crate::season::poke_clicked() {
                    unsafe {
                        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(
                            windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK,
                        );
                    }
                }
            }
            Message::Tab(text) => {
                let text = text.as_deref().unwrap_or_default();
                self.tab = if text == s.tab_reminders {
                    Tab::Reminders
                } else if text == s.tab_history {
                    Tab::History
                } else if text == s.tab_about {
                    Tab::About
                } else {
                    Tab::Settings
                };
            }
            Message::Interval(minutes) => {
                let secs = (minutes.round() as u64).clamp(1, 1440) * 60;
                if let Some(app) = APP.get() {
                    let changed = {
                        let mut cfg = app.config.lock().unwrap();
                        let changed = cfg.interval_secs != secs;
                        if changed {
                            cfg.interval_secs = secs;
                            cfg.save();
                        }
                        changed
                    };
                    if changed {
                        let mut timer = app.timer.lock().unwrap();
                        timer.interval = secs;
                        timer.remaining = secs;
                    }
                }
            }
            Message::Language(index) => {
                let entries = language_codes();
                if let Some(code) = index.and_then(|i| entries.get(i)).copied() {
                    if code != i18n::choice() {
                        with_config(|c| c.language = code.to_string());
                        i18n::set(code);
                        crate::language_changed();
                    }
                }
            }
            Message::Autostart(on) => {
                if with_config(|c| std::mem::replace(&mut c.autostart, on) != on) == Some(true) {
                    if let Err(err) = config::set_autostart(on) {
                        crate::win_log(&format!("could not update the login item: {err}"));
                    }
                }
            }
            Message::Sound(on) => with_config(|c| c.sound = on).unwrap_or_default(),
            Message::Weekly(on) => with_config(|c| c.weekly_summary = on).unwrap_or_default(),
            Message::TestNotification => {
                let (glasses, sound) = APP
                    .get()
                    .map(|a| {
                        let c = a.config.lock().unwrap();
                        (c.glasses, c.sound)
                    })
                    .unwrap_or((0, true));
                crate::notify::remind(glasses, sound);
            }
            Message::Goal(value) => {
                if let Some(goal) = value {
                    let goal = (goal.round() as u32).clamp(config::MIN_GOAL, config::MAX_GOAL);
                    with_config(|c| c.goal = goal);
                    crate::refresh_tray();
                }
            }
            Message::StopAtGoal(on) => with_config(|c| c.stop_at_goal = on).unwrap_or_default(),
            Message::SkipAway(on) => with_config(|c| c.skip_when_away = on).unwrap_or_default(),
            Message::SkipMeetings(on) => {
                with_config(|c| c.skip_in_meetings = on).unwrap_or_default()
            }
            Message::QuietTime { slot, end, index } => {
                if let Some(index) = index {
                    let minutes = time_options(None)[index.min(95)];
                    with_config(|c| {
                        if let Some(slot) = c.quiet_hours.get_mut(slot) {
                            if end {
                                slot.end = minutes;
                            } else {
                                slot.start = minutes;
                            }
                        }
                    });
                }
            }
            Message::QuietDay { slot, day, on } => {
                with_config(|c| {
                    if let Some(slot) = c.quiet_hours.get_mut(slot) {
                        match on {
                            Some(true) => slot.days |= 1 << day,
                            _ => slot.days &= !(1 << day),
                        }
                    }
                });
            }
            Message::QuietAdd => {
                with_config(|c| {
                    if c.quiet_hours.len() < config::MAX_QUIET_SLOTS {
                        c.quiet_hours.push(QuietSlot {
                            start: 22 * 60,
                            end: 7 * 60,
                            days: config::ALL_DAYS,
                        });
                    }
                });
            }
            Message::QuietRemove(index) => {
                with_config(|c| {
                    if index < c.quiet_hours.len() {
                        c.quiet_hours.remove(index);
                    }
                });
            }
            Message::Period(text) => {
                let text = text.as_deref().unwrap_or_default();
                self.period = if text == s.period_month {
                    Period::Month
                } else if text == s.period_year {
                    Period::Year
                } else {
                    Period::Week
                };
                self.offset = 0;
            }
            Message::Older => self.offset += 1,
            Message::Newer => self.offset = self.offset.saturating_sub(1),
            Message::OpenDay(date, title, drank, snoozed, dismissed) => {
                self.edit = Some(Edit {
                    date,
                    title,
                    drank: drank as f64,
                    snoozed: snoozed as f64,
                    dismissed: dismissed as f64,
                });
            }
            Message::EditField(series, value) => {
                if let (Some(edit), Some(value)) = (self.edit.as_mut(), value) {
                    let value = value.round().clamp(0.0, 999.0);
                    match series {
                        0 => edit.drank = value,
                        1 => edit.snoozed = value,
                        _ => edit.dismissed = value,
                    }
                }
            }
            Message::EditClosed(result) => {
                if let (Some(edit), Some(app)) = (self.edit.take(), APP.get()) {
                    if result == ContentDialogResult::Primary {
                        app.config.lock().unwrap().set_day_counts(
                            &edit.date,
                            edit.drank as u32,
                            edit.snoozed as u32,
                            edit.dismissed as u32,
                        );
                        crate::refresh_tray();
                    }
                }
            }
            Message::AskReset => self.confirm_reset = true,
            Message::ResetClosed(result) => {
                self.confirm_reset = false;
                if result == ContentDialogResult::Primary {
                    crate::erase_history();
                }
            }
            Message::CloseWelcome => self.welcome = false,
            Message::Open(url) => open(&url),
            Message::CopyDiagnostics => {
                copy_to_clipboard(&diagnostics_text());
                self.copied = true;
            }
            Message::ShowData => {
                if let Some(dir) = Config::path().parent() {
                    open(&dir.to_string_lossy());
                }
            }
        }
    }

    fn view(&self, _input: &(), context: &mut ViewContext<Self>) -> View {
        let s = i18n::t();
        let height = match self.tab {
            Tab::Settings => 640.0,
            Tab::Reminders => 650.0,
            Tab::History => 700.0,
            Tab::About => 640.0,
        } + if self.welcome { 130.0 } else { 0.0 };
        context.window_visuals(
            WindowVisuals::new()
                .client_size(WIDTH, height)
                .constraints(WindowConstraints {
                    min_width: Some(WIDTH),
                    max_width: Some(WIDTH),
                    ..WindowConstraints::default()
                })
                .maximizable(false)
                .backdrop(SystemBackdrop::Mica)
                .icon(crate::win_app::icon_path()),
        );

        let tabs = SelectorBar::new()
            .items((
                SelectorBarItem::new()
                    .text(s.tab_settings)
                    .is_selected(self.tab == Tab::Settings),
                SelectorBarItem::new()
                    .text(s.tab_reminders)
                    .is_selected(self.tab == Tab::Reminders),
                SelectorBarItem::new()
                    .text(s.tab_history)
                    .is_selected(self.tab == Tab::History),
                SelectorBarItem::new()
                    .text(s.tab_about)
                    .is_selected(self.tab == Tab::About),
            ))
            .on_selected_text_changed(
                context.callback(|t: Option<Rc<str>>| Message::Tab(t.map(|t| t.to_string()))),
            )
            .horizontal_alignment(HorizontalAlignment::Center)
            .margin(Thickness::new(0.0, 8.0, 0.0, 4.0))
            .grid_row(1);

        let mut sections: Vec<View> = Vec::new();
        if self.welcome {
            sections.push(self.welcome_card(context));
        }
        sections.extend(match self.tab {
            Tab::Settings => settings_tab(context),
            Tab::Reminders => reminders_tab(context),
            Tab::History => self.history_tab(context),
            Tab::About => self.about_tab(context),
        });
        let page = ScrollViewer::new().grid_row(2).content(
            StackPanel::new()
                .margin(Thickness::new(16.0, 0.0, 16.0, 16.0))
                .children(sections),
        );

        let root = Grid::new()
            .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
            .children((header(self, context), tabs, page));

        let edit_dialog = self.edit_dialog(context);
        let reset_dialog = ContentDialog::new()
            .is_open(self.confirm_reset)
            .title(s.reset_confirm_title)
            .content(
                TextBlock::new()
                    .text(s.reset_confirm_info)
                    .text_wrapping(TextWrapping::Wrap),
            )
            .primary_button_text(s.reset_confirm_action)
            .close_button_text(s.button_cancel)
            .on_closed(context.callback(Message::ResetClosed));
        let content = root
            .content_dialog(edit_dialog)
            .content_dialog(reset_dialog);
        context.window_frame(s.settings_title, content)
    }
}

// ---------- small building blocks ----------

fn with_config<R>(f: impl FnOnce(&mut Config) -> R) -> Option<R> {
    let app = APP.get()?;
    let mut cfg = app.config.lock().unwrap();
    let result = f(&mut cfg);
    cfg.save();
    Some(result)
}

fn open(target: &str) {
    let _ = std::process::Command::new("explorer.exe")
        .arg(target)
        .spawn();
}

fn copy_to_clipboard(text: &str) {
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    const NO_WINDOW: u32 = 0x0800_0000;
    if let Ok(mut child) = Command::new("clip.exe")
        .stdin(Stdio::piped())
        .creation_flags(NO_WINDOW)
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

fn text(value: impl AsRef<str>) -> TextBlock {
    TextBlock::new().text(value)
}

fn heading(value: &str) -> View {
    text(value)
        .font_size(14.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .margin(Thickness::new(2.0, 18.0, 0.0, 8.0))
        .into()
}

/// A rounded card with its rows separated by thin lines.
fn card(rows: Vec<View>) -> View {
    let mut children: Vec<View> = Vec::new();
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            children.push(
                Rectangle::new()
                    .height(1.0)
                    .fill(ThemeBrush::CardStroke)
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .into(),
            );
        }
        children.push(row);
    }
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .corner_radius(8.0)
        .padding(Thickness::new(16.0, 4.0, 16.0, 4.0))
        .content(StackPanel::new().children(children))
        .into()
}

/// A label on the left and its control on the right.
fn row(label: &str, control: impl Into<View>) -> View {
    Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .margin(Thickness::new(0.0, 8.0, 0.0, 8.0))
        .children((
            text(label)
                .text_wrapping(TextWrapping::Wrap)
                .margin(Thickness::new(0.0, 0.0, 12.0, 0.0))
                .vertical_alignment(VerticalAlignment::Center),
            StackPanel::new()
                .grid_column(1)
                .vertical_alignment(VerticalAlignment::Center)
                .children((control.into(),)),
        ))
        .into()
}

fn switch(on: bool, callback: impl IntoPayloadCallback<bool>) -> ToggleSwitch {
    // No "On"/"Off" word next to it: the row's label says what it is.
    // WinUI gives a switch a 154-pixel minimum width, which would park it on
    // the left of its column: let it be as wide as the switch itself.
    ToggleSwitch::new()
        .min_width(0.0)
        .margin(Thickness::new(0.0, 0.0, -11.0, 0.0))
        .horizontal_alignment(HorizontalAlignment::Right)
        .is_on(on)
        .on_content("")
        .off_content("")
        .on_toggled(callback)
}

// ---------- header ----------

/// The banner: the droplet filled to today's progress over soft waves, with the
/// caption and the streak on top.
fn header(window: &SettingsWindow, context: &mut ViewContext<SettingsWindow>) -> View {
    let s = i18n::t();
    let (glasses, goal) = {
        let c = APP.get().unwrap().config.lock().unwrap();
        (c.glasses, c.goal.max(1))
    };
    // Declared before the visible image on purpose: when both sources change
    // in one batch, WinUI releases this decoded frame before the visible image
    // takes it over, instead of creating and decoding a second copy.
    let loading = Image::new()
        .source_data(window.pending.clone())
        .stretch(Stretch::Fill)
        .width(WIDTH)
        .height(HEADER_H)
        .opacity(0.0)
        .is_hit_test_visible(false);
    let picture = Image::new()
        .source_data(window.banner.clone())
        .stretch(Stretch::Fill)
        .width(WIDTH)
        .height(HEADER_H);
    let streak = streak_text();
    let caption = StackPanel::new()
        .vertical_alignment(VerticalAlignment::Bottom)
        .horizontal_alignment(HorizontalAlignment::Center)
        .margin(Thickness::new(0.0, 0.0, 0.0, 14.0))
        .children((
            text(format!("{glasses} / {goal}  {}", s.settings_today))
                .font_size(18.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .foreground(Color::rgb(255, 255, 255))
                .horizontal_alignment(HorizontalAlignment::Center),
            text(streak)
                .font_size(12.0)
                .foreground(Color::argb(220, 255, 255, 255))
                .horizontal_alignment(HorizontalAlignment::Center),
        ));
    Border::new()
        .grid_row(0)
        .background(Color::argb(1, 0, 0, 0))
        .on_pointer_pressed(context.callback(|e: PointerEventInfo| {
            Message::HeaderClick(e.modifiers.contains(InputModifiers::ALT))
        }))
        .content(Grid::new().children((loading, picture, caption)))
        .into()
}

fn streak_text() -> String {
    let Some(app) = APP.get() else {
        return String::new();
    };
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

// ---------- Settings tab ----------

/// "Automatic" and every language, in the order of the pop-up on the Mac.
/// How long until the next redraw: fast while something moves in the banner.
fn frame_delay() -> Duration {
    let moving = (crate::season::is_season() && !crate::season::reduced_motion())
        || crate::season::cool_time().is_some()
        || crate::season::jelly_scale().is_some();
    Duration::from_millis(if moving { 50 } else { 1000 })
}

fn language_codes() -> Vec<&'static str> {
    i18n::menu_entries()
        .into_iter()
        .filter_map(|entry| match entry {
            i18n::Entry::Auto => Some("auto"),
            i18n::Entry::Language(code) => Some(code),
            i18n::Entry::Separator => None,
        })
        .collect()
}

fn settings_tab(context: &mut ViewContext<SettingsWindow>) -> Vec<View> {
    let s = i18n::t();
    let Some(app) = APP.get() else {
        return Vec::new();
    };
    let cfg = app.config.lock().unwrap().clone();
    let minutes = (cfg.interval_secs / 60).clamp(1, 1440) as f64;

    let codes = language_codes();
    let names: Vec<String> = codes
        .iter()
        .map(|c| {
            if *c == "auto" {
                s.lang_auto.to_string()
            } else {
                i18n::native_name(c).to_string()
            }
        })
        .collect();
    let selected = codes.iter().position(|c| *c == i18n::choice());

    vec![
        heading(s.settings_section_frequency),
        card(vec![
            Grid::new()
                .margin(Thickness::new(0.0, 8.0, 0.0, 8.0))
                .rows([GridLength::Auto, GridLength::Auto])
                .children((
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto])
                        .children((
                            text(s.settings_interval),
                            text(format!("{} {}", minutes as u64, s.settings_minutes))
                                .grid_column(1)
                                .foreground(ThemeBrush::Accent),
                        )),
                    Slider::new()
                        .grid_row(1)
                        .minimum(5.0)
                        .maximum(180.0)
                        .step_frequency(5.0)
                        .value(minutes.clamp(5.0, 180.0))
                        .on_value_changed(context.callback(Message::Interval)),
                ))
                .into(),
        ]),
        heading(s.settings_section_general),
        card(vec![
            row(
                s.settings_language,
                ComboBox::new()
                    .items_source(names)
                    .selected_index(selected)
                    .width(190.0)
                    .on_selection_changed(context.callback(Message::Language)),
            ),
            row(
                s.settings_autostart,
                switch(cfg.autostart, context.callback(Message::Autostart)),
            ),
        ]),
        heading(s.settings_section_notifications),
        card(vec![
            row(
                s.settings_sound,
                switch(cfg.sound, context.callback(Message::Sound)),
            ),
            row(
                s.settings_weekly,
                switch(cfg.weekly_summary, context.callback(Message::Weekly)),
            ),
            row(
                s.settings_test,
                Button::new()
                    .content(s.settings_test_action)
                    .on_click(context.message(Message::TestNotification)),
            ),
        ]),
    ]
}

// ---------- Reminders tab ----------

/// Every quarter of an hour, plus `extra` when a slot has some other time.
fn time_options(extra: Option<u16>) -> Vec<u16> {
    let mut options: Vec<u16> = (0..96).map(|i| i * 15).collect();
    if let Some(value) = extra {
        if !options.contains(&value) {
            options.push(value);
            options.sort_unstable();
        }
    }
    options
}

fn time_label(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn reminders_tab(context: &mut ViewContext<SettingsWindow>) -> Vec<View> {
    let s = i18n::t();
    let Some(app) = APP.get() else {
        return Vec::new();
    };
    let cfg = app.config.lock().unwrap().clone();

    let mut views: Vec<View> = vec![
        card(vec![
            row(
                s.settings_goal,
                NumberBox::new()
                    .minimum(config::MIN_GOAL as f64)
                    .maximum(config::MAX_GOAL as f64)
                    .small_change(1.0)
                    .value(Some(cfg.goal as f64))
                    .width(110.0)
                    .on_value_changed(context.callback(Message::Goal)),
            ),
            row(
                s.settings_goal_stop,
                switch(cfg.stop_at_goal, context.callback(Message::StopAtGoal)),
            ),
        ]),
        card(vec![
            row(
                s.skip_away,
                switch(cfg.skip_when_away, context.callback(Message::SkipAway)),
            ),
            row(
                s.skip_meetings,
                switch(
                    cfg.skip_in_meetings,
                    context.callback(Message::SkipMeetings),
                ),
            ),
        ]),
        heading(s.quiet_title),
    ];

    if cfg.quiet_hours.is_empty() {
        views.push(
            text(s.quiet_empty)
                .opacity(0.7)
                .margin(Thickness::new(4.0, 0.0, 0.0, 8.0))
                .into(),
        );
    }
    for (i, slot) in cfg.quiet_hours.iter().enumerate() {
        let time_box = |end: bool, value: u16, context: &mut ViewContext<SettingsWindow>| {
            let options = time_options(Some(value));
            let selected = options.iter().position(|o| *o == value);
            let labels: Vec<String> = options.iter().map(|m| time_label(*m)).collect();
            ComboBox::new()
                .items_source(labels)
                .selected_index(selected)
                .width(110.0)
                .on_selection_changed(context.callback(move |index| Message::QuietTime {
                    slot: i,
                    end,
                    index,
                }))
        };
        let days: Vec<View> = (0..7u8)
            .map(|day| {
                let name: String = s.weekdays[day as usize].chars().take(2).collect();
                ToggleButton::new()
                    .content(name)
                    .width(46.0)
                    .min_width(0.0)
                    .is_checked(Some(slot.days & (1 << day) != 0))
                    .on_is_checked_changed(context.callback(move |on| Message::QuietDay {
                        slot: i,
                        day,
                        on,
                    }))
                    .into()
            })
            .collect();
        views.push(card(vec![
            row(s.quiet_start, time_box(false, slot.start, context)),
            row(s.quiet_end, time_box(true, slot.end, context)),
            StackPanel::new()
                .margin(Thickness::new(0.0, 10.0, 0.0, 10.0))
                .spacing(10.0)
                .children((
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(2.0)
                        .children(days),
                    Button::new()
                        .horizontal_alignment(HorizontalAlignment::Right)
                        .content(s.quiet_remove)
                        .on_click(context.message(Message::QuietRemove(i))),
                ))
                .into(),
        ]));
        views.push(Rectangle::new().height(8.0).into());
    }
    if cfg.quiet_hours.len() < config::MAX_QUIET_SLOTS {
        views.push(
            Button::new()
                .content(s.quiet_add)
                .on_click(context.message(Message::QuietAdd))
                .into(),
        );
    }
    views
}

// ---------- History tab ----------

const DRANK: Color = Color::rgb(0x4d, 0xa3, 0xff);
const SNOOZED: Color = Color::rgb(0xff, 0xa8, 0x33);
const DISMISSED: Color = Color::rgb(0x9a, 0xa0, 0xaa);

fn series_color(series: usize) -> Color {
    match series {
        0 => DRANK,
        1 => SNOOZED,
        _ => DISMISSED,
    }
}

impl SettingsWindow {
    fn history_tab(&self, context: &mut ViewContext<Self>) -> Vec<View> {
        let s = i18n::t();
        let Some(app) = APP.get() else {
            return Vec::new();
        };
        let goal = app.config.lock().unwrap().goal;
        let stored = store::global().lock().unwrap().load();
        let data = history::Data {
            drank: &stored.drank,
            snoozed: &stored.snoozed,
            dismissed: &stored.dismissed,
        };
        let view = history::build(&data, self.period, self.offset, history::today(), goal, s);

        let period_bar = SelectorBar::new()
            .items((
                SelectorBarItem::new()
                    .text(s.period_week)
                    .is_selected(self.period == Period::Week),
                SelectorBarItem::new()
                    .text(s.period_month)
                    .is_selected(self.period == Period::Month),
                SelectorBarItem::new()
                    .text(s.period_year)
                    .is_selected(self.period == Period::Year),
            ))
            .on_selected_text_changed(
                context.callback(|t: Option<Rc<str>>| Message::Period(t.map(|t| t.to_string()))),
            )
            .margin(Thickness::new(0.0, 4.0, 0.0, 4.0));

        let nav = Grid::new()
            .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
            .margin(Thickness::new(0.0, 0.0, 0.0, 8.0))
            .children((
                Button::new()
                    .content("◀")
                    .on_click(context.message(Message::Older))
                    .tooltip(s.hist_prev),
                text(&view.title)
                    .grid_column(1)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center),
                // Disabled when there is nothing newer: the click is ignored by the state.
                Button::new()
                    .grid_column(2)
                    .content("▶")
                    .on_click(context.message(if view.can_next {
                        Message::Newer
                    } else {
                        Message::Tick
                    })),
            ));

        let tallest = view
            .bars
            .iter()
            .map(|b| b.drank + b.snoozed + b.dismissed)
            .max()
            .unwrap_or(0)
            .max(view.goal.unwrap_or(0))
            .max(1) as f64;
        let label_h = 18.0;
        let plot_h = CHART_H - label_h;
        let slot_w = CHART_W / view.bars.len().max(1) as f64;
        let bar_w = (slot_w * 0.7).max(1.0);
        let mut layers: Vec<View> = Vec::new();
        let step = if view.bars.len() > 12 { 5 } else { 1 };
        for (i, bar) in view.bars.iter().enumerate() {
            let x = slot_w * i as f64;
            let bar_x = x + (slot_w - bar_w) / 2.0;
            let mut y = plot_h;
            for (series, count) in [(0, bar.drank), (1, bar.snoozed), (2, bar.dismissed)] {
                if count == 0 {
                    continue;
                }
                let h = plot_h * count as f64 / tallest;
                layers.push(
                    Rectangle::new()
                        .canvas_left(bar_x)
                        .canvas_top(y - h)
                        .width(bar_w)
                        .height(h)
                        .radius_x(2.0)
                        .radius_y(2.0)
                        .fill(series_color(series))
                        .into(),
                );
                y -= h;
            }
            if bar.future {
                layers.push(
                    Rectangle::new()
                        .canvas_left(bar_x)
                        .canvas_top(plot_h - 3.0)
                        .width(bar_w)
                        .height(3.0)
                        .fill(Color::argb(60, 128, 128, 128))
                        .into(),
                );
            }
            if i % step == 0 || bar.current {
                layers.push(
                    text(&bar.label)
                        .font_size(10.0)
                        .opacity(if bar.current { 1.0 } else { 0.6 })
                        .canvas_left(x)
                        .canvas_top(plot_h + 2.0)
                        .width(slot_w)
                        .text_alignment(TextAlignment::Center)
                        .into(),
                );
            }
            // A see-through hit area per slot for the hover bubble and the click.
            let tip = format!(
                "{}\n{}: {}\n{}: {}\n{}: {}",
                bar.title,
                s.hist_drank,
                bar.drank,
                s.hist_snoozed,
                bar.snoozed,
                s.hist_dismissed,
                bar.dismissed
            );
            let mut slot = Border::new()
                .canvas_left(x)
                .canvas_top(0.0)
                .width(slot_w)
                .height(CHART_H)
                .background(Color::argb(1, 0, 0, 0));
            if let (false, Some(date)) = (bar.future, bar.date.clone()) {
                let (title, drank, snoozed, dismissed) =
                    (bar.title.clone(), bar.drank, bar.snoozed, bar.dismissed);
                slot = slot.on_pointer_pressed(context.callback(move |_: PointerEventInfo| {
                    Message::OpenDay(date.clone(), title.clone(), drank, snoozed, dismissed)
                }));
            }
            layers.push(if bar.future {
                slot.into()
            } else {
                slot.tooltip(tip)
            });
        }
        if let Some(goal) = view.goal {
            layers.push(
                Rectangle::new()
                    .canvas_left(0.0)
                    .canvas_top(plot_h - plot_h * goal as f64 / tallest)
                    .width(CHART_W)
                    .height(1.0)
                    .fill(Color::argb(90, 128, 128, 128))
                    .into(),
            );
        }
        let chart = Border::new()
            .background(ThemeBrush::CardBackground)
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(1.0)
            .corner_radius(8.0)
            .padding(8.0)
            .content(
                Canvas::new()
                    .width(CHART_W - 16.0)
                    .height(CHART_H)
                    .children(layers),
            );

        let legend = |series: usize, label: &str, value: u32| -> View {
            row(
                label,
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        text(value.to_string()).font_weight(FontWeight::SEMI_BOLD),
                        Ellipse::new()
                            .width(10.0)
                            .height(10.0)
                            .fill(series_color(series))
                            .vertical_alignment(VerticalAlignment::Center),
                    )),
            )
        };
        let totals = card(vec![
            row(s.hist_avg, text(format!("{:.1}", view.average))),
            legend(0, s.hist_drank, view.drank),
            legend(1, s.hist_snoozed, view.snoozed),
            legend(2, s.hist_dismissed, view.dismissed),
        ]);

        vec![
            period_bar.into(),
            nav.into(),
            chart.into(),
            Rectangle::new().height(10.0).into(),
            totals,
            text(s.hist_edit_hint)
                .font_size(11.0)
                .opacity(0.7)
                .margin(Thickness::new(4.0, 8.0, 0.0, 8.0))
                .into(),
            Button::new()
                .content(s.settings_reset)
                .on_click(context.message(Message::AskReset))
                .into(),
        ]
    }

    fn edit_dialog(&self, context: &mut ViewContext<Self>) -> ContentDialog {
        let s = i18n::t();
        let edit = self.edit.clone();
        let field =
            |series: usize, label: &str, value: f64, context: &mut ViewContext<Self>| -> View {
                row(
                    label,
                    NumberBox::new()
                        .minimum(0.0)
                        .maximum(999.0)
                        .small_change(1.0)
                        .value(Some(value))
                        .width(110.0)
                        .on_value_changed(context.callback(move |v| Message::EditField(series, v))),
                )
            };
        let (title, drank, snoozed, dismissed) = edit
            .as_ref()
            .map(|e| (e.title.clone(), e.drank, e.snoozed, e.dismissed))
            .unwrap_or_default();
        ContentDialog::new()
            .is_open(edit.is_some())
            .title(title)
            .content(StackPanel::new().children(vec![
                text(s.edit_day_info).text_wrapping(TextWrapping::Wrap).into(),
                field(0, s.hist_drank, drank, context),
                field(1, s.hist_snoozed, snoozed, context),
                field(2, s.hist_dismissed, dismissed, context),
            ]))
            .primary_button_text(s.button_save)
            .close_button_text(s.button_cancel)
            .on_closed(context.callback(Message::EditClosed))
    }

    fn welcome_card(&self, context: &mut ViewContext<Self>) -> View {
        let s = i18n::t();
        Border::new()
            .background(ThemeBrush::CardBackground)
            .border_brush(ThemeBrush::Accent)
            .border_thickness(1.0)
            .corner_radius(8.0)
            .padding(16.0)
            .margin(Thickness::new(0.0, 12.0, 0.0, 0.0))
            .content(
                StackPanel::new().spacing(6.0).children((
                    text(s.welcome_title).font_weight(FontWeight::SEMI_BOLD),
                    text(s.welcome_body_win).text_wrapping(TextWrapping::Wrap),
                    Button::new()
                        .content(s.welcome_ok)
                        .on_click(context.message(Message::CloseWelcome)),
                )),
            )
            .into()
    }

    // ---------- About tab ----------

    fn about_tab(&self, context: &mut ViewContext<Self>) -> Vec<View> {
        let s = i18n::t();
        let repo = "https://github.com/mattiamalonni/water";
        let (sx, sy) =
            crate::season::jelly_scale().map_or((1.0, 1.0), |(x, y)| (x as f32, y as f32));
        let droplet = Border::new()
            .horizontal_alignment(HorizontalAlignment::Center)
            .margin(Thickness::new(0.0, 16.0, 0.0, 0.0))
            .background(Color::argb(1, 0, 0, 0))
            .on_pointer_pressed(context.callback(|_: PointerEventInfo| Message::PokeDrop))
            .content(
                Image::new()
                    .source_data(art::about_drop_image(sx, sy))
                    .width(art::ABOUT_SIZE as f64)
                    .height(art::ABOUT_SIZE as f64),
            );
        vec![
            droplet.into(),
            text("Water")
                .font_size(24.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .horizontal_alignment(HorizontalAlignment::Center)
                .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
                .into(),
            text(s.about_tagline_win)
                .opacity(0.7)
                .horizontal_alignment(HorizontalAlignment::Center)
                .margin(Thickness::new(0.0, 2.0, 0.0, 16.0))
                .into(),
            card(vec![
                row(s.about_version, text(env!("CARGO_PKG_VERSION"))),
                row(
                    s.about_updates,
                    Button::new()
                        .content(s.about_check)
                        .on_click(context.message(Message::Open(format!("{repo}/releases")))),
                ),
                row(
                    s.about_support,
                    Button::new()
                        .content(s.about_issue)
                        .on_click(context.message(Message::Open(format!("{repo}/issues")))),
                ),
                row(
                    s.about_diag,
                    Button::new()
                        .content(if self.copied {
                            s.about_copied
                        } else {
                            s.about_copy
                        })
                        .on_click(context.message(Message::CopyDiagnostics)),
                ),
                row(
                    s.about_data,
                    Button::new()
                        .content(s.about_reveal_win)
                        .on_click(context.message(Message::ShowData)),
                ),
            ]),
            text(format!(
                "{} · github.com/mattiamalonni/water",
                s.about_license
            ))
            .font_size(11.0)
            .opacity(0.7)
            .horizontal_alignment(HorizontalAlignment::Center)
            .margin(Thickness::new(0.0, 12.0, 0.0, 0.0))
            .into(),
        ]
    }
}

fn diagnostics_text() -> String {
    let cfg = APP.get().map(|a| a.config.lock().unwrap().clone());
    let mut lines = vec![
        format!("Water {}", env!("CARGO_PKG_VERSION")),
        format!("Windows ({})", std::env::consts::ARCH),
        format!(
            "language: {} (UI {})",
            cfg.as_ref().map_or("?", |c| c.language.as_str()),
            i18n::choice()
        ),
        format!("login item: {}", config::is_autostart_installed()),
    ];
    if let Some(c) = cfg {
        lines.push(format!(
            "interval: {} min, goal: {}",
            c.interval_secs / 60,
            c.goal
        ));
        lines.push(format!(
            "quiet slots: {}, skip away: {}, skip meetings: {}, stop at goal: {}",
            c.quiet_hours.len(),
            c.skip_when_away,
            c.skip_in_meetings,
            c.stop_at_goal
        ));
        lines.push(format!("weekly summary: {}", c.weekly_summary));
        lines.push(format!(
            "days with data: {}",
            store::global().lock().unwrap().day_count()
        ));
    }
    lines.join("\n")
}
