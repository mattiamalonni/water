//! Native AppKit settings panel. No webview: plain AppKit controls plus one
//! small custom-drawn header, so the binary stays tiny and feels at home on
//! macOS. Every change is applied and saved immediately — there is no Save
//! button.

use crate::{
    APP, config,
    history::{self, Period},
    i18n, icon,
};
use objc2::{
    AnyThread, MainThreadMarker, MainThreadOnly, define_class, extern_methods, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSAccessibility, NSAlert, NSApp, NSApplicationActivationPolicy, NSAutoresizingMaskOptions,
    NSBackingStoreType, NSBezelStyle, NSBezierPath, NSBox, NSBoxType, NSButton, NSColor,
    NSControlStateValueOff, NSControlStateValueOn, NSDatePicker, NSDatePickerElementFlags,
    NSDatePickerStyle, NSEvent, NSFont, NSFontAttributeName, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSGradient, NSImage, NSImageScaling, NSMenuItem, NSPopUpButton,
    NSSegmentDistribution, NSSegmentSwitchTracking, NSSegmentedControl, NSSlider, NSStepper,
    NSStringDrawing, NSSwitch, NSTextAlignment, NSTextField, NSTitlePosition, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
    NSWindowTitleVisibility,
};
use objc2_foundation::{
    NSArray, NSCalendar, NSCalendarOptions, NSCalendarUnit, NSDate, NSDictionary, NSObjectProtocol,
    NSPoint, NSRect, NSSize, NSString, NSTimer,
};
use std::cell::{Cell, RefCell};

const WIDTH: f64 = 400.0;
const HEADER_H: f64 = 170.0;
/// Header + tab strip (14 above, 26 tall, 14 below): everything but the page.
const CHROME_H: f64 = HEADER_H + 14.0 + 26.0 + 14.0;
/// Horizontal padding inside a card, and the height of one card row.
const PAD: f64 = 16.0;
const ROW_H: f64 = 40.0;
/// Vertical gap between cards.
const GAP: f64 = 12.0;
const BOTTOM: f64 = 20.0;
const BUTTON_H: f64 = 30.0;
const INTERVAL_H: f64 = 84.0;

// Each tab has its own page height; the window resizes when switching.
const TAB_SETTINGS: isize = 0;
const TAB_REMINDERS: isize = 1;
const TAB_HISTORY: isize = 2;
const TAB_ABOUT: isize = 3;
/// Five rows (version, updates, support, diagnostics, data) and a licence line.
const ABOUT_ROWS: f64 = 5.0;
const ABOUT_PAGE_H: f64 =
    BOTTOM + 16.0 + 10.0 + ABOUT_ROWS * ROW_H + 20.0 + 18.0 + 4.0 + 28.0 + 10.0 + 56.0;
const REPO_URL: &str = "https://github.com/mattiamalonni/water";
/// Section caption above a card: 18pt label + 6pt gap.
const HEADING_H: f64 = 24.0;
const SECTION_GAP: f64 = 14.0;
const SETTINGS_PAGE_H: f64 = BOTTOM
    + (INTERVAL_H + HEADING_H) // frequency
    + (4.0 * ROW_H + HEADING_H) // general
    + (3.0 * ROW_H + HEADING_H) // notifications
    + 2.0 * SECTION_GAP;
/// Room for the "click a bar to edit" hint under the chart.
const HINT_H: f64 = 20.0;
const HISTORY_H: f64 = 424.0 + HINT_H + BUTTON_H + GAP;

/// A quiet-hours slot: 12 padding, the two times (24), 8 gap, the days (24), 12 padding.
const SLOT_H: f64 = 80.0;

/// Height of the quiet-hours card: heading row plus one block per slot (or a
/// single row saying there are none).
fn quiet_height(slots: usize) -> f64 {
    ROW_H
        + if slots == 0 {
            ROW_H
        } else {
            slots as f64 * SLOT_H
        }
}

/// Card under the quiet hours: skip when away / during meetings.
const SKIP_H: f64 = 2.0 * ROW_H;
/// Daily goal card on the Reminders tab: goal and "stop once met".
const GOAL_H: f64 = 2.0 * ROW_H;

fn reminders_page_h(slots: usize) -> f64 {
    BOTTOM + SKIP_H + GAP + quiet_height(slots) + GAP + GOAL_H
}

fn page_h(tab: isize) -> f64 {
    match tab {
        TAB_REMINDERS => reminders_page_h(
            APP.get()
                .map(|a| a.config.lock().unwrap().quiet_hours.len())
                .unwrap_or(0),
        ),
        TAB_HISTORY => HISTORY_H,
        TAB_ABOUT => ABOUT_PAGE_H,
        _ => SETTINGS_PAGE_H,
    }
}

const MARGIN: f64 = 20.0;
const CARD_W: f64 = WIDTH - 2.0 * MARGIN;

const MIN_MINUTES: f64 = 5.0;
const MAX_MINUTES: f64 = 120.0;
const STEP_MINUTES: f64 = 5.0;

/// Start time, end time and day selector of one quiet-hours slot.
type SlotControls = (
    Retained<NSDatePicker>,
    Retained<NSDatePicker>,
    Retained<NSSegmentedControl>,
);

struct Fields {
    tab: Retained<NSSegmentedControl>,
    page_settings: Retained<NSView>,
    page_reminders: Retained<NSView>,
    page_history: Retained<NSView>,
    page_about: Retained<NSView>,
    period: Retained<NSSegmentedControl>,
    next: Retained<NSButton>,
    period_title: Retained<NSTextField>,
    stat_drank: Retained<NSTextField>,
    stat_avg: Retained<NSTextField>,
    stat_snoozed: Retained<NSTextField>,
    stat_dismissed: Retained<NSTextField>,
    chart: Retained<NSView>,
    hint: Retained<NSTextField>,
    header: Retained<NSView>,
    count: Retained<NSTextField>,
    streak: Retained<NSTextField>,
    interval: Retained<NSSlider>,
    interval_value: Retained<NSTextField>,
    language: Retained<NSPopUpButton>,
    autostart: Retained<NSSwitch>,
    sound: Retained<NSSwitch>,
    weekly: Retained<NSSwitch>,
    test_label: Retained<NSTextField>,
    test_button: Retained<NSButton>,
    skip_away: Retained<NSSwitch>,
    skip_meetings: Retained<NSSwitch>,
    tray: Retained<NSPopUpButton>,
    goal_value: Retained<NSTextField>,
    goal_stepper: Retained<NSStepper>,
    stop_goal: Retained<NSSwitch>,
}

thread_local! {
    /// Selected tab (0 = settings, 1 = history) and history period/offset.
    static TAB: Cell<isize> = Cell::new(TAB_SETTINGS);
    // Start/end pickers of each quiet-hours row, in config order.
    static SLOT_PICKERS: RefCell<Vec<SlotControls>> = RefCell::new(Vec::new());
    static HIST: Cell<(Period, u32)> = Cell::new((Period::Week, 0));
    /// Index of the chart bar under the mouse, if any.
    /// "Copy diagnostics" button and when it last said "Copied".
    static COPY_BUTTON: RefCell<Option<Retained<NSButton>>> = RefCell::new(None);
    static COPIED_AT: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    /// What each row of the language pop-up stands for.
    static LANGUAGE_ROWS: RefCell<Vec<i18n::Entry>> = const { RefCell::new(Vec::new()) };
    static HOVER: Cell<Option<usize>> = const { Cell::new(None) };
    static CHART: RefCell<history::View> = RefCell::new(history::View::default());
    static WINDOW: RefCell<Option<Retained<NSWindow>>> = RefCell::new(None);
    static FIELDS: RefCell<Option<Fields>> = RefCell::new(None);
    // NSControl does not retain its target, so keep it alive ourselves.
    static CONTROLLER: RefCell<Option<Retained<SettingsController>>> = RefCell::new(None);
    // Windows replaced by a language switch. Dropping one while AppKit is still
    // running the popup's action could crash, so they just stay parked here.
    static RETIRED_VIEWS: RefCell<Vec<Retained<NSView>>> = RefCell::new(Vec::new());
    static RETIRED: RefCell<Vec<Retained<NSWindow>>> = RefCell::new(Vec::new());
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "WaterSettingsController"]
    #[thread_kind = MainThreadOnly]
    struct SettingsController;

    unsafe impl NSObjectProtocol for SettingsController {}

    // Red close button must restore the menu-bar-only activation policy too.
    unsafe impl NSWindowDelegate for SettingsController {
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, _window: &NSWindow) -> bool {
            hide();
            false
        }
    }

    impl SettingsController {
        #[unsafe(method(intervalChanged:))]
        fn interval_changed(&self, _sender: &AnyObject) {
            apply_interval();
        }

        #[unsafe(method(optionChanged:))]
        fn option_changed(&self, _sender: &AnyObject) {
            apply_options();
        }

        #[unsafe(method(addSlot:))]
        fn add_slot(&self, _sender: &AnyObject) {
            let state = APP.get().expect("app state initialised");
            {
                let mut cfg = state.config.lock().unwrap();
                if cfg.quiet_hours.len() >= config::MAX_QUIET_SLOTS {
                    return;
                }
                // First slot: a typical night; later ones: lunch time.
                let slot = if cfg.quiet_hours.is_empty() {
                    config::QuietSlot { start: 22 * 60, end: 7 * 60, days: config::ALL_DAYS }
                } else {
                    config::QuietSlot { start: 12 * 60, end: 14 * 60, days: config::ALL_DAYS }
                };
                cfg.quiet_hours.push(slot);
                cfg.save();
            }
            rebuild_reminders();
        }

        #[unsafe(method(removeSlot:))]
        fn remove_slot(&self, sender: &AnyObject) {
            let index: isize = unsafe { msg_send![sender, tag] };
            let state = APP.get().expect("app state initialised");
            {
                let mut cfg = state.config.lock().unwrap();
                if index < 0 || index as usize >= cfg.quiet_hours.len() {
                    return;
                }
                cfg.quiet_hours.remove(index as usize);
                cfg.save();
            }
            rebuild_reminders();
        }

        #[unsafe(method(slotChanged:))]
        fn slot_changed(&self, _sender: &AnyObject) {
            apply_slots();
        }

        #[unsafe(method(trayStyleChanged:))]
        fn tray_style_changed(&self, _sender: &AnyObject) {
            let index = FIELDS.with(|f| f.borrow().as_ref().map(|f| f.tray.indexOfSelectedItem()));
            if let Some(index) = index {
                let style = match index {
                    1 => "progress",
                    2 => "icon",
                    _ => "count",
                };
                let state = APP.get().expect("app state initialised");
                {
                    let mut cfg = state.config.lock().unwrap();
                    cfg.tray_style = style.to_string();
                    cfg.save();
                }
                crate::refresh_tray();
            }
        }

        #[unsafe(method(dockChanged:))]
        fn dock_changed(&self, sender: &AnyObject) {
            let index: isize = unsafe { msg_send![sender, indexOfSelectedItem] };
            let state = APP.get().expect("app state initialised");
            {
                let mut cfg = state.config.lock().unwrap();
                cfg.show_in_dock = index == 1;
                cfg.save();
            }
            apply_dock_policy();
        }

        #[unsafe(method(goalChanged:))]
        fn goal_changed(&self, _sender: &AnyObject) {
            apply_goal();
        }

        #[unsafe(method(languageChanged:))]
        fn language_changed(&self, _sender: &AnyObject) {
            apply_language();
        }

        #[unsafe(method(tabChanged:))]
        fn tab_changed(&self, _sender: &AnyObject) {
            apply_tab(true);
        }

        #[unsafe(method(periodChanged:))]
        fn period_changed(&self, _sender: &AnyObject) {
            let index = FIELDS.with(|f| f.borrow().as_ref().map(|f| f.period.selectedSegment()));
            if let Some(index) = index {
                let period = match index {
                    1 => Period::Month,
                    2 => Period::Year,
                    _ => Period::Week,
                };
                HIST.with(|h| h.set((period, 0)));
                refresh_history();
            }
        }

        #[unsafe(method(historyPrev:))]
        fn history_prev(&self, _sender: &AnyObject) {
            HIST.with(|h| {
                let (period, offset) = h.get();
                h.set((period, offset + 1));
            });
            refresh_history();
        }

        #[unsafe(method(historyNext:))]
        fn history_next(&self, _sender: &AnyObject) {
            HIST.with(|h| {
                let (period, offset) = h.get();
                h.set((period, offset.saturating_sub(1)));
            });
            refresh_history();
        }

        #[unsafe(method(testNotification:))]
        fn test_notification(&self, _sender: &AnyObject) {
            let state = APP.get().expect("app state initialised");
            let (glasses, sound) = {
                let cfg = state.config.lock().unwrap();
                (cfg.glasses, cfg.sound)
            };
            crate::notify::remind(glasses, sound);
        }

        #[unsafe(method(openNotificationSettings:))]
        fn open_notification_settings(&self, _sender: &AnyObject) {
            open_url("x-apple.systempreferences:com.apple.Notifications-Settings.extension");
        }

        #[unsafe(method(openReleases:))]
        fn open_releases(&self, _sender: &AnyObject) {
            open_url(&format!("{REPO_URL}/releases"));
        }

        #[unsafe(method(openIssues:))]
        fn open_issues(&self, _sender: &AnyObject) {
            open_url(&format!("{REPO_URL}/issues"));
        }

        #[unsafe(method(copyDiagnostics:))]
        fn copy_diagnostics(&self, sender: &NSButton) {
            use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
            let pasteboard = NSPasteboard::generalPasteboard();
            pasteboard.clearContents();
            unsafe {
                pasteboard.setString_forType(&NSString::from_str(&diagnostics_text()), NSPasteboardTypeString);
            }
            // Brief confirmation on the button itself.
            sender.setTitle(&NSString::from_str(i18n::t().about_copied));
            place_right(sender, CARD_W - PAD, 1.5 * ROW_H, 0.0);
            COPIED_AT.with(|c| c.set(Some(std::time::Instant::now())));
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(1700));
                crate::refresh_tray();
            });
        }

        #[unsafe(method(revealConfig:))]
        fn reveal_config(&self, _sender: &AnyObject) {
            let _ = std::process::Command::new("open")
                .arg("-R")
                .arg(config::Config::path())
                .spawn();
        }

        #[unsafe(method(resetCounter:))]
        fn reset_counter(&self, _sender: &AnyObject) {
            confirm_reset();
        }
    }
);

impl SettingsController {
    extern_methods!(
        #[unsafe(method(new))]
        fn new() -> Retained<Self>;
    );
}

// Custom header: blue gradient, soft waves and a droplet that fills up as
// the day's glasses are logged.
define_class!(
    #[unsafe(super(NSView))]
    #[name = "WaterHeaderView"]
    #[thread_kind = MainThreadOnly]
    struct HeaderView;

    impl HeaderView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            draw_header(self.bounds());
        }

        // Easter egg: in a season, a click makes the weather pick up.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let option = event
                .modifierFlags()
                .contains(objc2_app_kit::NSEventModifierFlags::Option);
            if crate::festive::secret_click(option) {
                start_festive_timer();
            } else if !option && crate::festive::is_season() && !crate::festive::reduced_motion() {
                crate::festive::flurry();
            }
            self.setNeedsDisplay(true);
        }
    }
);

// Bar chart for the history tab, drawn from the data cached in `CHART`.
define_class!(
    #[unsafe(super(NSView))]
    #[name = "WaterChartView"]
    #[thread_kind = MainThreadOnly]
    struct ChartView;

    impl ChartView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            draw_chart(self.bounds());
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let hovered = CHART.with(|chart| {
                let n = chart.borrow().bars.len();
                if n == 0 {
                    return None;
                }
                let slot = (self.bounds().size.width - CHART_PAD_X * 2.0) / n as f64;
                let index = ((point.x - CHART_PAD_X) / slot).floor();
                (index >= 0.0 && (index as usize) < n).then_some(index as usize)
            });
            if HOVER.with(|h| h.replace(hovered)) != hovered {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            if HOVER.with(|h| h.replace(None)).is_some() {
                self.setNeedsDisplay(true);
            }
        }

        // Click a day to correct its numbers.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let width = self.bounds().size.width;
            let day = CHART.with(|chart| {
                let chart = chart.borrow();
                let n = chart.bars.len();
                if n == 0 {
                    return None;
                }
                let slot = (width - CHART_PAD_X * 2.0) / n as f64;
                let index = ((point.x - CHART_PAD_X) / slot).floor();
                if index < 0.0 || index as usize >= n {
                    return None;
                }
                let bar = &chart.bars[index as usize];
                bar.date
                    .clone()
                    .map(|date| (date, [bar.drank, bar.snoozed, bar.dismissed]))
            });
            if let Some((date, values)) = day {
                edit_day(&date, values);
            }
        }
    }
);

/// Left and right padding of the chart's plot area.
const CHART_PAD_X: f64 = 16.0;

fn draw_text_styled(text: &str, center_x: f64, y: f64, size: f64, color: &NSColor, bold: bool) {
    let font = if bold {
        NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightSemibold })
    } else {
        NSFont::systemFontOfSize(size)
    };
    let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let attrs: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(
        &[keys[0], keys[1]],
        &[&*font as &AnyObject, color as &AnyObject],
    );
    let text = NSString::from_str(text);
    unsafe {
        let width = text.sizeWithAttributes(Some(&attrs)).width;
        text.drawAtPoint_withAttributes(NSPoint::new(center_x - width / 2.0, y), Some(&attrs));
    }
}

fn draw_text(text: &str, center_x: f64, y: f64, size: f64, color: &NSColor) {
    draw_text_styled(text, center_x, y, size, color, false);
}

/// Like `draw_text`, but anchored on the left edge, optionally bold.
fn draw_text_left(text: &str, x: f64, y: f64, size: f64, color: &NSColor, bold: bool) {
    let font = if bold {
        NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightSemibold })
    } else {
        NSFont::systemFontOfSize(size)
    };
    let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let attrs: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(
        &[keys[0], keys[1]],
        &[&*font as &AnyObject, color as &AnyObject],
    );
    unsafe {
        NSString::from_str(text).drawAtPoint_withAttributes(NSPoint::new(x, y), Some(&attrs));
    }
}

/// The shared droplet with the banner gradient, as an image (dialog icon).
fn droplet_image(size: f64) -> Retained<NSImage> {
    let draw = block2::RcBlock::new(move |rect: NSRect| {
        let path = droplet_path(NSRect::new(
            NSPoint::new(
                rect.origin.x + rect.size.width * 0.1,
                rect.origin.y + rect.size.height * 0.05,
            ),
            NSSize::new(rect.size.width * 0.8, rect.size.height * 0.9),
        ));
        if let Some(gradient) = NSGradient::initWithStartingColor_endingColor(
            NSGradient::alloc(),
            &rgb(0.36, 0.72, 1.0, 1.0),
            &rgb(0.10, 0.34, 0.82, 1.0),
        ) {
            gradient.drawInBezierPath_angle(&path, -90.0);
        }
        objc2::runtime::Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(size, size), false, &draw)
}

/// App icon for the Dock and the app switcher: the shared droplet, in white,
/// on a rounded tile with the banner gradient.
fn app_icon_image() -> Retained<NSImage> {
    let draw = block2::RcBlock::new(|rect: NSRect| {
        let tile = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            NSRect::new(
                NSPoint::new(
                    rect.origin.x + rect.size.width * 0.06,
                    rect.origin.y + rect.size.height * 0.06,
                ),
                NSSize::new(rect.size.width * 0.88, rect.size.height * 0.88),
            ),
            rect.size.width * 0.2,
            rect.size.width * 0.2,
        );
        if let Some(gradient) = NSGradient::initWithStartingColor_endingColor(
            NSGradient::alloc(),
            &rgb(0.36, 0.72, 1.0, 1.0),
            &rgb(0.10, 0.34, 0.82, 1.0),
        ) {
            gradient.drawInBezierPath_angle(&tile, -90.0);
        }
        let drop = droplet_path(NSRect::new(
            NSPoint::new(
                rect.origin.x + rect.size.width * 0.27,
                rect.origin.y + rect.size.height * 0.24,
            ),
            NSSize::new(rect.size.width * 0.46, rect.size.height * 0.52),
        ));
        rgb(1.0, 1.0, 1.0, 0.96).setFill();
        drop.fill();
        objc2::runtime::Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(1024.0, 1024.0), false, &draw)
}

pub fn set_app_icon(mtm: MainThreadMarker) {
    unsafe { NSApp(mtm).setApplicationIconImage(Some(&app_icon_image())) };
}

/// Render the app icon to a PNG file (used by `scripts/build-app-macos.sh` to make
/// the bundle's icon from the same drawing as everything else).
pub fn write_icon_png(path: &str) -> Result<(), String> {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
    let tiff = app_icon_image()
        .TIFFRepresentation()
        .ok_or("no image data")?;
    let rep = NSBitmapImageRep::imageRepWithData(&tiff).ok_or("no bitmap")?;
    let png = unsafe {
        rep.representationUsingType_properties(
            NSBitmapImageFileType::PNG,
            &objc2_foundation::NSDictionary::new(),
        )
    }
    .ok_or("PNG encoding failed")?;
    std::fs::write(path, png.to_vec()).map_err(|e| e.to_string())
}

/// Ask before erasing the whole history.
fn confirm_reset() {
    let mtm = MainThreadMarker::new().expect("alerts run on the main thread");
    let s = i18n::t();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(s.reset_confirm_title));
    alert.setInformativeText(&NSString::from_str(s.reset_confirm_info));
    unsafe { alert.setIcon(Some(&droplet_image(64.0))) };
    // Cancel first so Return does the safe thing.
    alert.addButtonWithTitle(&NSString::from_str(s.button_cancel));
    let reset = alert.addButtonWithTitle(&NSString::from_str(s.reset_confirm_action));
    reset.setHasDestructiveAction(true);

    // 1001 = the second button.
    if alert.runModal() == 1001 {
        crate::erase_history();
    }
}

/// Background of the installer disk image, `k` times 660×400 points: sky
/// gradient, soft waves, the droplet, a title and an arrow from the app to the
/// Applications folder. The icons themselves are placed by Finder on top, at
/// (170, 215) and (490, 215) from the top left (see `scripts/dmg-settings-macos.py`).
/// Anything important stays above the bottom ~70 points: Finder windows may
/// show a path bar and status bar over them.
fn dmg_background_image(k: f64, unsigned: bool) -> Retained<NSImage> {
    let (w, h) = (660.0 * k, 400.0 * k);
    let draw = block2::RcBlock::new(move |rect: NSRect| {
        if let Some(sky) = NSGradient::initWithStartingColor_endingColor(
            NSGradient::alloc(),
            &rgb(0.80, 0.90, 0.99, 1.0),
            &rgb(0.95, 0.98, 1.0, 1.0),
        ) {
            sky.drawInRect_angle(rect, 90.0);
        }

        // Two translucent waves along the bottom, like the app's banner.
        for (base, amp, phase, color) in [
            (46.0, 9.0, 0.0, rgb(0.36, 0.72, 1.0, 0.26)),
            (30.0, 11.0, 2.2, rgb(0.10, 0.34, 0.82, 0.20)),
        ] {
            let wave = NSBezierPath::bezierPath();
            wave.moveToPoint(NSPoint::new(0.0, 0.0));
            wave.lineToPoint(NSPoint::new(0.0, base * k));
            let mut x = 0.0;
            while x <= w {
                let y = base * k + amp * k * (x / w * std::f64::consts::TAU * 1.5 + phase).sin();
                wave.lineToPoint(NSPoint::new(x, y));
                x += 3.0 * k;
            }
            wave.lineToPoint(NSPoint::new(w, 0.0));
            wave.closePath();
            color.setFill();
            wave.fill();
        }

        let navy = rgb(0.09, 0.24, 0.50, 1.0);

        // Droplet, title and instruction at the top.
        let drop = 46.0 * k;
        let drop_rect = NSRect::new(
            NSPoint::new((w - drop) / 2.0, h - 28.0 * k - drop),
            NSSize::new(drop, drop),
        );
        if let Some(fill) = NSGradient::initWithStartingColor_endingColor(
            NSGradient::alloc(),
            &rgb(0.36, 0.72, 1.0, 1.0),
            &rgb(0.10, 0.34, 0.82, 1.0),
        ) {
            fill.drawInBezierPath_angle(&droplet_path(drop_rect), -90.0);
        }
        draw_text_styled(
            "Water",
            w / 2.0,
            drop_rect.origin.y - 40.0 * k,
            30.0 * k,
            &navy,
            true,
        );
        draw_text_styled(
            "Drag Water to the Applications folder",
            w / 2.0,
            drop_rect.origin.y - 64.0 * k,
            13.0 * k,
            &navy.colorWithAlphaComponent(0.75),
            false,
        );

        // Arrow between the two icons (their centres are 185 points above the bottom).
        let y = 185.0 * k;
        let (x0, x1) = (262.0 * k, 396.0 * k);
        let shaft = NSBezierPath::bezierPath();
        shaft.moveToPoint(NSPoint::new(x0, y));
        shaft.lineToPoint(NSPoint::new(x1 - 4.0 * k, y));
        shaft.setLineWidth(3.0 * k);
        shaft.setLineCapStyle(objc2_app_kit::NSLineCapStyle::Round);
        let dash = [1.0_f64 * k, 9.0 * k];
        unsafe { shaft.setLineDash_count_phase(dash.as_ptr(), 2, 0.0) };
        navy.colorWithAlphaComponent(0.55).setStroke();
        shaft.stroke();
        let head = NSBezierPath::bezierPath();
        head.moveToPoint(NSPoint::new(x1 + 14.0 * k, y));
        head.lineToPoint(NSPoint::new(x1 - 6.0 * k, y + 12.0 * k));
        head.lineToPoint(NSPoint::new(x1 - 6.0 * k, y - 12.0 * k));
        head.closePath();
        navy.colorWithAlphaComponent(0.55).setFill();
        head.fill();

        if unsigned {
            draw_text_styled(
                "First launch: right-click Water \u{2192} Open",
                w / 2.0,
                74.0 * k,
                11.5 * k,
                &navy.colorWithAlphaComponent(0.8),
                false,
            );
        }
        objc2::runtime::Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(w, h), false, &draw)
}

fn write_png(image: &NSImage, path: &str) -> Result<(), String> {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
    let tiff = image.TIFFRepresentation().ok_or("no image data")?;
    let rep = NSBitmapImageRep::imageRepWithData(&tiff).ok_or("no bitmap")?;
    let png = unsafe {
        rep.representationUsingType_properties(
            NSBitmapImageFileType::PNG,
            &objc2_foundation::NSDictionary::new(),
        )
    }
    .ok_or("PNG encoding failed")?;
    std::fs::write(path, png.to_vec()).map_err(|e| e.to_string())
}

/// Render each tab of the settings window to a PNG for the README:
/// `<dir>/<tab>-<light|dark>.png`, 2x, on a transparent canvas with rounded
/// corners and a soft shadow. Meant to run against a demo config (see
/// `scripts/screenshots-macos.sh`).
pub fn write_screenshots(dir: &str) -> Result<(), String> {
    use objc2_app_kit::{
        NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
        NSShadow,
    };
    use objc2_foundation::{NSDate, NSRunLoop};

    let mtm = MainThreadMarker::new().ok_or("must run on the main thread")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    show_at(None);
    let window = WINDOW.with(|w| w.borrow().clone()).ok_or("no window")?;
    let settle = || {
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.25));
    };

    for dark in [true, false] {
        let name = unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        window.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
        for (tab, label) in ["settings", "reminders", "history", "about"]
            .iter()
            .enumerate()
        {
            FIELDS.with(|f| {
                if let Some(fields) = f.borrow().as_ref() {
                    fields.tab.setSelectedSegment(tab as isize);
                }
            });
            // A hover bubble on the History chart makes for a better picture.
            HOVER.with(|h| h.set((tab == 2).then_some(3)));
            apply_tab(false);
            refresh();
            settle();

            // The window's frame view, not just its content: that includes the
            // window background (dark or light) and the traffic lights.
            let content = window.contentView().ok_or("no content view")?;
            let view = unsafe { content.superview() }.unwrap_or(content);
            let bounds = view.bounds();
            let rep = view
                .bitmapImageRepForCachingDisplayInRect(bounds)
                .ok_or("could not create a bitmap")?;
            view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);

            // Canvas: the window plus a margin for the shadow, all at 2x.
            let (margin, radius, scale) = (28.0, 14.0, 2.0);
            let canvas = NSSize::new(
                (bounds.size.width + 2.0 * margin) * scale,
                (bounds.size.height + 2.0 * margin) * scale,
            );
            let body = NSRect::new(
                NSPoint::new(margin * scale, margin * scale),
                NSSize::new(bounds.size.width * scale, bounds.size.height * scale),
            );
            let rep_for_draw = rep.clone();
            let draw = block2::RcBlock::new(move |_rect: NSRect| {
                let shape = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                    body,
                    radius * scale,
                    radius * scale,
                );
                // Shadow first, from an opaque copy of the window's outline.
                objc2_app_kit::NSGraphicsContext::saveGraphicsState_class();
                let shadow = NSShadow::new();
                shadow.setShadowColor(Some(&NSColor::blackColor().colorWithAlphaComponent(0.35)));
                shadow.setShadowBlurRadius(22.0 * scale);
                shadow.setShadowOffset(NSSize::new(0.0, -8.0 * scale));
                shadow.set();
                NSColor::blackColor().setFill();
                shape.fill();
                objc2_app_kit::NSGraphicsContext::restoreGraphicsState_class();
                // Then the window itself, clipped to the rounded rectangle.
                objc2_app_kit::NSGraphicsContext::saveGraphicsState_class();
                shape.addClip();
                rep_for_draw.drawInRect(body);
                objc2_app_kit::NSGraphicsContext::restoreGraphicsState_class();
                objc2::runtime::Bool::YES
            });
            let image = NSImage::imageWithSize_flipped_drawingHandler(canvas, false, &draw);
            write_png(
                &image,
                &format!("{dir}/{label}-{}.png", if dark { "dark" } else { "light" }),
            )?;
        }
    }
    let _ = mtm;
    Ok(())
}

/// Write the disk image background as `path` (1x) and `…@2x.png` (retina).
pub fn write_dmg_background(path: &str, unsigned: bool) -> Result<(), String> {
    write_png(&dmg_background_image(1.0, unsigned), path)?;
    let retina = path.trim_end_matches(".png").to_string() + "@2x.png";
    write_png(&dmg_background_image(2.0, unsigned), &retina)
}

/// "14 dec" for a `YYYY-MM-DD` key.
fn day_label(date: &str) -> String {
    match history::parse_date(date) {
        Some(d) => i18n::fill(
            i18n::t().fmt_day_month,
            &[
                ("d", d.day().to_string()),
                (
                    "m",
                    i18n::t().months_short[d.month() as usize - 1].to_string(),
                ),
            ],
        ),
        None => date.to_string(),
    }
}

/// Ask for the three numbers of a day (drank, snoozed, dismissed) and store
/// the answers.
fn edit_day(date: &str, current: [u32; 3]) {
    let mtm = MainThreadMarker::new().expect("alerts run on the main thread");
    let s = i18n::t();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(
        &s.edit_day_title.replace("{}", &day_label(date)),
    ));
    alert.setInformativeText(&NSString::from_str(s.edit_day_info));
    unsafe { alert.setIcon(Some(&droplet_image(64.0))) };
    alert.addButtonWithTitle(&NSString::from_str(s.button_save));
    alert.addButtonWithTitle(&NSString::from_str(s.button_cancel));

    // One row per number: coloured label on the left, field on the right.
    let rows = [
        (s.hist_drank, series_color(0), current[0]),
        (s.hist_snoozed, series_color(1), current[1]),
        (s.hist_dismissed, series_color(2), current[2]),
    ];
    let (row_h, label_w, field_w, width) = (28.0, 130.0, 72.0, 252.0);
    let height = row_h * rows.len() as f64;
    let form = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
    );
    let mut fields = Vec::new();
    for (i, (label, color, value)) in rows.iter().enumerate() {
        let y = height - row_h * (i as f64 + 1.0);
        let text = NSTextField::labelWithString(&NSString::from_str(label), mtm);
        text.setFrame(NSRect::new(
            NSPoint::new(0.0, y + 4.0),
            NSSize::new(label_w, 20.0),
        ));
        text.setTextColor(Some(color));
        text.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, unsafe {
            NSFontWeightSemibold
        })));
        form.addSubview(&text);

        let field = NSTextField::initWithFrame(
            NSTextField::alloc(mtm),
            NSRect::new(
                NSPoint::new(width - field_w, y + 2.0),
                NSSize::new(field_w, 24.0),
            ),
        );
        field.setStringValue(&NSString::from_str(&value.to_string()));
        field.setAlignment(NSTextAlignment::Center);
        form.addSubview(&field);
        fields.push(field);
    }
    alert.setAccessoryView(Some(&form));
    alert.window().makeFirstResponder(Some(&fields[0]));

    // 1000 = the first button ("Save").
    if alert.runModal() != 1000 {
        return;
    }
    let read = |i: usize| -> u32 {
        fields[i]
            .stringValue()
            .to_string()
            .trim()
            .parse()
            .unwrap_or(current[i])
            .min(99)
    };
    let state = APP.get().expect("app state initialised");
    state
        .config
        .lock()
        .unwrap()
        .set_day_counts(date, read(0), read(1), read(2));
    crate::refresh_tray();
}

/// Colour of each series: 0 drank, 1 snoozed, 2 dismissed.
fn series_color(series: usize) -> Retained<NSColor> {
    match series {
        0 => rgb(0.30, 0.64, 1.0, 1.0),
        1 => rgb(1.0, 0.66, 0.20, 1.0),
        _ => rgb(0.95, 0.40, 0.40, 1.0),
    }
}

fn draw_chart(bounds: NSRect) {
    let (w, h) = (bounds.size.width, bounds.size.height);
    let (pad_l, pad_r, pad_t, pad_b) = (CHART_PAD_X, CHART_PAD_X, 24.0, 26.0);
    let (plot_w, plot_h) = (w - pad_l - pad_r, h - pad_t - pad_b);

    CHART.with(|chart| {
        let chart = chart.borrow();
        let n = chart.bars.len();
        if n == 0 {
            return;
        }
        // Each day is one bar, stacked: drank at the bottom, then snoozed, then
        // dismissed. The scale fits the tallest stack.
        let max = chart
            .bars
            .iter()
            .map(|b| b.drank + b.snoozed + b.dismissed)
            .chain(chart.goal)
            .max()
            .unwrap_or(1)
            .max(1) as f64;
        let slot = plot_w / n as f64;
        let bar_w = (slot * 0.6).clamp(3.0, 30.0);
        let radius = (bar_w / 2.0).min(5.0);
        let few = n <= 12;

        let lighter = |series: usize| series_color(series).colorWithAlphaComponent(0.85);
        let strong = [
            rgb(0.10, 0.45, 0.95, 1.0),
            rgb(0.98, 0.55, 0.05, 1.0),
            rgb(0.90, 0.25, 0.25, 1.0),
        ];
        let green = rgb(0.20, 0.78, 0.55, 1.0);

        for (i, bar) in chart.bars.iter().enumerate() {
            let x = pad_l + slot * i as f64 + (slot - bar_w) / 2.0;

            // Faint track behind the bar.
            let track = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                NSRect::new(NSPoint::new(x, pad_b), NSSize::new(bar_w, plot_h)),
                radius,
                radius,
            );
            let hovered = HOVER.with(|h| h.get()) == Some(i);
            NSColor::labelColor()
                .colorWithAlphaComponent(if hovered {
                    0.18
                } else if bar.future {
                    0.03
                } else {
                    0.07
                })
                .setFill();
            track.fill();

            let values = [bar.drank, bar.snoozed, bar.dismissed];
            let total: u32 = values.iter().sum();
            if total == 0 {
                if few || i == 0 || (i + 1) % 5 == 0 {
                    let color = if bar.current {
                        NSColor::labelColor()
                    } else {
                        NSColor::secondaryLabelColor()
                    };
                    draw_text(&bar.label, x + bar_w / 2.0, 8.0, 10.0, &color);
                }
                continue;
            }

            // Heights, with a thin minimum so a lone snooze stays visible.
            let heights: Vec<f64> = values
                .iter()
                .map(|&v| {
                    if v == 0 {
                        0.0
                    } else {
                        (plot_h * v as f64 / max).max(2.5)
                    }
                })
                .collect();
            let stack: f64 = heights.iter().sum::<f64>().max(radius * 2.0);

            // Round the outline of the whole stack, then fill the segments inside.
            objc2_app_kit::NSGraphicsContext::saveGraphicsState_class();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                NSRect::new(NSPoint::new(x, pad_b), NSSize::new(bar_w, stack)),
                radius,
                radius,
            )
            .addClip();
            let mut y = pad_b;
            for (series, &height) in heights.iter().enumerate() {
                if height == 0.0 {
                    continue;
                }
                let color = if series == 0 && chart.goal.is_some_and(|g| values[0] >= g) {
                    green.clone()
                } else if bar.current {
                    strong[series].clone()
                } else {
                    lighter(series)
                };
                color.setFill();
                // The last segment runs to the top so no hairline shows.
                let top_of_stack = series == values.iter().rposition(|&v| v > 0).unwrap_or(0);
                let seg_h = if top_of_stack {
                    pad_b + stack - y
                } else {
                    height
                };
                NSBezierPath::fillRect(NSRect::new(NSPoint::new(x, y), NSSize::new(bar_w, seg_h)));

                y += height;
            }
            objc2_app_kit::NSGraphicsContext::restoreGraphicsState_class();

            if few || i == 0 || (i + 1) % 5 == 0 {
                let color = if bar.current {
                    NSColor::labelColor()
                } else {
                    NSColor::secondaryLabelColor()
                };
                draw_text(&bar.label, x + bar_w / 2.0, 8.0, 10.0, &color);
            }
        }

        // Dashed daily-goal line.
        if let Some(goal) = chart.goal {
            let y = pad_b + plot_h * goal as f64 / max;
            let line = NSBezierPath::bezierPath();
            line.moveToPoint(NSPoint::new(pad_l - 4.0, y));
            line.lineToPoint(NSPoint::new(w - pad_r + 4.0, y));
            let dash = [4.0_f64, 3.0];
            unsafe { line.setLineDash_count_phase(dash.as_ptr(), 2, 0.0) };
            line.setLineWidth(1.0);
            NSColor::labelColor()
                .colorWithAlphaComponent(0.35)
                .setStroke();
            line.stroke();
        }

        // Numbers of the hovered day, in a small bubble above its bar.
        if let Some(bar) = HOVER
            .with(|h| h.get())
            .and_then(|i| chart.bars.get(i).map(|b| (i, b)))
        {
            let (i, bar) = bar;
            if !bar.future {
                let rows = [
                    (series_color(0), i18n::t().hist_drank, bar.drank),
                    (series_color(1), i18n::t().hist_snoozed, bar.snoozed),
                    (series_color(2), i18n::t().hist_dismissed, bar.dismissed),
                ];
                let (bw, bh, pad, line_h) = (138.0, 80.0, 9.0, 16.0);
                let total = bar.drank + bar.snoozed + bar.dismissed;
                let top = pad_b + plot_h * total as f64 / max;
                let center = pad_l + slot * (i as f64 + 0.5);
                // Above the bar when there is room; otherwise beside it, so the
                // bubble never covers the bar it describes.
                let room_above = top + 8.0 + bh <= h - 2.0;
                let half_bar = (slot * 0.6).clamp(3.0, 30.0) / 2.0 + 8.0;
                let x = if room_above {
                    (center - bw / 2.0).clamp(4.0, w - bw - 4.0)
                } else if center + half_bar + bw <= w - 4.0 {
                    center + half_bar
                } else {
                    (center - half_bar - bw).max(4.0)
                };
                let y = (top + 8.0).min(h - bh - 2.0).max(2.0);

                let bubble = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                    NSRect::new(NSPoint::new(x, y), NSSize::new(bw, bh)),
                    8.0,
                    8.0,
                );
                NSColor::windowBackgroundColor()
                    .colorWithAlphaComponent(0.97)
                    .setFill();
                bubble.fill();
                NSColor::labelColor()
                    .colorWithAlphaComponent(0.25)
                    .setStroke();
                bubble.setLineWidth(1.0);
                bubble.stroke();

                draw_text_left(
                    &bar.title,
                    x + pad,
                    y + bh - pad - 13.0,
                    12.0,
                    &NSColor::labelColor(),
                    true,
                );
                for (k, (color, name, value)) in rows.iter().enumerate() {
                    let ry = y + bh - pad - 13.0 - 6.0 - line_h * (k as f64 + 1.0);
                    color.setFill();
                    NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                        NSPoint::new(x + pad, ry + 3.0),
                        NSSize::new(8.0, 8.0),
                    ))
                    .fill();
                    draw_text_left(
                        name,
                        x + pad + 14.0,
                        ry,
                        11.0,
                        &NSColor::secondaryLabelColor(),
                        false,
                    );
                    draw_text_left(
                        &value.to_string(),
                        x + bw - pad - 20.0,
                        ry,
                        11.0,
                        &NSColor::labelColor(),
                        true,
                    );
                }
            }
        }
    });
}

pub(crate) fn rgb(r: f64, g: f64, b: f64, a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, a)
}

fn glasses_today() -> u32 {
    APP.get()
        .map(|a| a.config.lock().unwrap().glasses)
        .unwrap_or(0)
}

/// The canonical droplet outline (also used for the menu bar icon, see
/// `icon.rs`) scaled into `rect`.
fn droplet_path(rect: NSRect) -> Retained<NSBezierPath> {
    let at = |(x, y): (f64, f64)| {
        NSPoint::new(
            rect.origin.x + x * rect.size.width,
            rect.origin.y + y * rect.size.height,
        )
    };
    let path = NSBezierPath::bezierPath();
    path.moveToPoint(at(icon::START));
    for (c1, c2, end) in icon::SEGMENTS {
        path.curveToPoint_controlPoint1_controlPoint2(at(end), at(c1), at(c2));
    }
    path.closePath();
    path
}

// The droplet on the About page: same shape and gradient as the header.
define_class!(
    #[unsafe(super(NSView))]
    #[name = "WaterDropView"]
    #[thread_kind = MainThreadOnly]
    struct DropView;

    impl DropView {
        // The second secret (see festive::poke): wobble like jelly.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            if !crate::festive::poke() {
                return;
            }
            let me = objc2::Message::retain(self);
            let tick = block2::RcBlock::new(move |timer: std::ptr::NonNull<NSTimer>| {
                me.setNeedsDisplay(true);
                if crate::festive::jelly_scale().is_none() {
                    unsafe { timer.as_ref().invalidate() };
                }
            });
            unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 60.0, true, &tick) };
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let jelly = crate::festive::jelly_scale();
            if let Some((sx, sy)) = jelly {
                // Squash around the bottom centre, like a blob sitting on a table.
                let b = self.bounds();
                let t = objc2_foundation::NSAffineTransform::transform();
                t.translateXBy_yBy(b.size.width / 2.0, 0.0);
                t.scaleXBy_yBy(sx, sy);
                t.translateXBy_yBy(-b.size.width / 2.0, 0.0);
                objc2_app_kit::NSGraphicsContext::saveGraphicsState_class();
                objc2_app_kit::NSAffineTransformNSAppKitAdditions::concat(&*t);
            }
            draw_drop(self.bounds());
            if jelly.is_some() {
                objc2_app_kit::NSGraphicsContext::restoreGraphicsState_class();
            }
        }
    }
);

/// The droplet of the About page, drawn into `b`.
fn draw_drop(b: NSRect) {
    // In the holiday season the drop shrinks a little to leave room
    // for the Santa hat above it.
    let season = crate::festive::season();
    let rect = if season.is_some() {
        NSRect::new(
            NSPoint::new(b.origin.x + b.size.width * 0.08, b.origin.y),
            NSSize::new(b.size.width * 0.84, b.size.height * 0.84),
        )
    } else {
        b
    };
    let path = droplet_path(rect);
    if let Some(gradient) = NSGradient::initWithStartingColor_endingColor(
        NSGradient::alloc(),
        &rgb(0.36, 0.72, 1.0, 1.0),
        &rgb(0.10, 0.34, 0.82, 1.0),
    ) {
        gradient.drawInBezierPath_angle(&path, -90.0);
    }
    if let Some(season) = season {
        crate::festive::draw_accessory(season, rect);
    }
}

fn goal_today() -> u32 {
    APP.get()
        .map(|a| a.config.lock().unwrap().goal)
        .unwrap_or(config::DEFAULT_GOAL)
        .max(1)
}

fn draw_header(bounds: NSRect) {
    let (w, h) = (bounds.size.width, bounds.size.height);
    let mtm = MainThreadMarker::new().expect("drawing happens on the main thread");

    // Background gradient.
    if let Some(gradient) = NSGradient::initWithStartingColor_endingColor(
        NSGradient::alloc(),
        &rgb(0.36, 0.72, 1.0, 1.0),
        &rgb(0.10, 0.34, 0.82, 1.0),
    ) {
        gradient.drawInRect_angle(bounds, -90.0);
    }

    // Two translucent waves along the bottom edge.
    for (base, amp, phase, alpha) in [(46.0, 7.0, 0.0, 0.14), (34.0, 9.0, 2.2, 0.12)] {
        let wave = NSBezierPath::bezierPath();
        wave.moveToPoint(NSPoint::new(0.0, 0.0));
        wave.lineToPoint(NSPoint::new(0.0, base));
        let mut x = 0.0;
        while x <= w {
            let y = base + amp * (x / w * std::f64::consts::TAU * 1.5 + phase).sin();
            wave.lineToPoint(NSPoint::new(x, y));
            x += 4.0;
        }
        wave.lineToPoint(NSPoint::new(w, 0.0));
        wave.closePath();
        rgb(1.0, 1.0, 1.0, alpha).setFill();
        wave.fill();
    }

    // A seasonal easter egg: weather behind the droplet (see festive.rs).
    let season = crate::festive::season();
    let animate = !crate::festive::reduced_motion();
    if let Some(season) = season {
        crate::festive::draw_weather(season, bounds, animate);
    }

    // The shared droplet, centred above the caption.
    let (cx, bottom, top) = (w / 2.0, 62.0, h - 36.0);
    let half = (top - bottom) / 2.0;
    let drop = droplet_path(NSRect::new(
        NSPoint::new(cx - half, bottom),
        NSSize::new(2.0 * half, top - bottom),
    ));

    rgb(1.0, 1.0, 1.0, 0.20).setFill();
    drop.fill();

    // Water level, clipped to the droplet.
    let level = (glasses_today() as f64 / goal_today() as f64).min(1.0);
    if level > 0.0 {
        objc2_app_kit::NSGraphicsContext::saveGraphicsState_class();
        drop.addClip();
        let water_y = bottom + (top - bottom) * level;
        rgb(1.0, 1.0, 1.0, 0.92).setFill();
        let water = NSBezierPath::bezierPath();
        water.moveToPoint(NSPoint::new(cx - half - 2.0, bottom - 2.0));
        water.lineToPoint(NSPoint::new(cx - half - 2.0, water_y));
        let mut x = cx - half - 2.0;
        while x <= cx + half + 2.0 {
            let y = water_y + 2.5 * ((x - cx) / 9.0).sin();
            water.lineToPoint(NSPoint::new(x, y));
            x += 2.0;
        }
        water.lineToPoint(NSPoint::new(cx + half + 2.0, bottom - 2.0));
        water.closePath();
        water.fill();
        objc2_app_kit::NSGraphicsContext::restoreGraphicsState_class();
    }

    rgb(1.0, 1.0, 1.0, 0.85).setStroke();
    drop.setLineWidth(2.0);
    drop.stroke();
    if let Some(season) = season {
        crate::festive::draw_accessory(
            season,
            NSRect::new(
                NSPoint::new(cx - half, bottom),
                NSSize::new(2.0 * half, top - bottom),
            ),
        );
    }
    crate::festive::draw_cool(NSRect::new(
        NSPoint::new(cx - half, bottom),
        NSSize::new(2.0 * half, top - bottom),
    ));
    let _ = mtm;
}

#[allow(deprecated)] // `activate` is macOS 14+; keep compatibility back to 11.
pub fn show() {
    show_at(None);
}

#[allow(deprecated)]
fn show_at(top_left: Option<NSPoint>) {
    let mtm = MainThreadMarker::new().expect("settings must open on the main thread");

    if let Some(window) = WINDOW.with(|w| w.borrow().clone()) {
        set_dock_visible(true);
        NSApp(mtm).activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
        start_festive_timer();
        return;
    }

    let controller = match CONTROLLER.with(|c| c.borrow().clone()) {
        Some(controller) => controller,
        None => {
            let controller = SettingsController::new();
            CONTROLLER.with(|c| *c.borrow_mut() = Some(controller.clone()));
            controller
        }
    };
    let target: &AnyObject = <SettingsController as AsRef<AnyObject>>::as_ref(&*controller);
    let delegate: &ProtocolObject<dyn NSWindowDelegate> = ProtocolObject::from_ref(&*controller);

    let tab_index = TAB.with(|t| t.get());
    let height = CHROME_H + page_h(tab_index);

    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height)),
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::FullSizeContentView,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    let s = i18n::t();
    window.setTitle(&NSString::from_str(s.settings_title));
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setTitlebarAppearsTransparent(true);
    window.setMovableByWindowBackground(true);
    window.setDelegate(Some(delegate));
    match top_left {
        Some(point) => window.setFrameTopLeftPoint(point),
        None => window.center(),
    }

    let content = window.contentView().expect("NSWindow has a content view");
    let pin_top = NSAutoresizingMaskOptions::ViewMinYMargin;

    let state = APP.get().expect("app state initialised");
    let glasses = state.config.lock().unwrap().glasses;

    // ---------- header (pinned to the top while the window resizes) ----------
    let header: Retained<NSView> = {
        let view = mtm.alloc::<HeaderView>();
        let view: Retained<HeaderView> = unsafe {
            msg_send![view, initWithFrame: NSRect::new(
                NSPoint::new(0.0, height - HEADER_H),
                NSSize::new(WIDTH, HEADER_H),
            )]
        };
        Retained::into_super(view)
    };
    header.setAutoresizingMask(pin_top);
    content.addSubview(&header);

    let count = NSTextField::labelWithString(&NSString::from_str(&caption(glasses)), mtm);
    count.setFrame(NSRect::new(
        NSPoint::new(0.0, height - HEADER_H + 12.0),
        NSSize::new(WIDTH, 22.0),
    ));
    count.setAutoresizingMask(pin_top);
    count.setAlignment(NSTextAlignment::Center);
    count.setTextColor(Some(&NSColor::whiteColor()));
    count.setFont(Some(&NSFont::systemFontOfSize_weight(15.0, unsafe {
        NSFontWeightSemibold
    })));
    content.addSubview(&count);

    // Streak badge, top right of the banner.
    let streak = NSTextField::labelWithString(&NSString::from_str(&streak_text()), mtm);
    streak.setFrame(NSRect::new(
        NSPoint::new(WIDTH - 16.0 - 170.0, height - 34.0),
        NSSize::new(170.0, 18.0),
    ));
    streak.setAutoresizingMask(pin_top);
    streak.setAlignment(NSTextAlignment::Right);
    streak.setTextColor(Some(&NSColor::whiteColor()));
    streak.setFont(Some(&NSFont::systemFontOfSize_weight(12.0, unsafe {
        NSFontWeightSemibold
    })));
    content.addSubview(&streak);

    // ---------- tab strip ----------
    let tab = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&[
                NSString::from_str(s.tab_settings),
                NSString::from_str(s.tab_reminders),
                NSString::from_str(s.tab_history),
                NSString::from_str(s.tab_about),
            ]),
            NSSegmentSwitchTracking::SelectOne,
            Some(target),
            Some(sel!(tabChanged:)),
            mtm,
        )
    };
    tab.setSegmentDistribution(NSSegmentDistribution::Fill);
    tab.setSelectedSegment(tab_index);
    tab.setFrame(NSRect::new(
        NSPoint::new(MARGIN, height - HEADER_H - 14.0 - 26.0),
        NSSize::new(CARD_W, 26.0),
    ));
    tab.setAutoresizingMask(pin_top);
    content.addSubview(&tab);

    // ---------- pages ----------
    // Each page hangs from the tab strip (pinned to the top like the header),
    // so when the window grows or shrinks the content stays put and only the
    // bottom edge moves — no sliding or shearing during the animation.
    let page = |h: f64| {
        let view = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(
                NSPoint::new(0.0, height - CHROME_H - h),
                NSSize::new(WIDTH, h),
            ),
        );
        view.setAutoresizingMask(pin_top);
        content.addSubview(&view);
        view
    };
    let page_settings = page(SETTINGS_PAGE_H);
    let slots_now = state.config.lock().unwrap().quiet_hours.len();
    let page_reminders = page(reminders_page_h(slots_now));
    let page_history = page(HISTORY_H);
    let page_about = page(ABOUT_PAGE_H);

    let settings_ui = build_settings_page(mtm, target, &page_settings);
    let reminders_ui = build_reminders_page(mtm, target, &page_reminders);
    let history_ui = build_history_page(mtm, target, &page_history);
    build_about_page(mtm, target, &page_about);

    WINDOW.with(|w| *w.borrow_mut() = Some(window.clone()));
    SLOT_PICKERS.with(|p| *p.borrow_mut() = reminders_ui.pickers);
    FIELDS.with(|f| {
        *f.borrow_mut() = Some(Fields {
            tab,
            page_settings,
            page_reminders,
            page_history,
            page_about,
            period: history_ui.period,
            next: history_ui.next,
            period_title: history_ui.title,
            stat_drank: history_ui.drank,
            stat_avg: history_ui.avg,
            stat_snoozed: history_ui.snoozed,
            stat_dismissed: history_ui.dismissed,
            chart: history_ui.chart,
            hint: history_ui.hint,
            header,
            count,
            streak,
            interval: settings_ui.interval,
            interval_value: settings_ui.interval_value,
            language: settings_ui.language,
            autostart: settings_ui.autostart,
            sound: settings_ui.sound,
            weekly: settings_ui.weekly,
            test_label: settings_ui.test_label,
            test_button: settings_ui.test_button,
            skip_away: reminders_ui.skip_away,
            skip_meetings: reminders_ui.skip_meetings,
            tray: settings_ui.tray,
            goal_value: reminders_ui.goal_value,
            goal_stepper: reminders_ui.goal_stepper,
            stop_goal: reminders_ui.stop_goal,
        })
    });

    apply_tab(false);
    refresh_history();
    crate::notify::refresh_status();
    update_notification_row();

    set_dock_visible(true);
    NSApp(mtm).activateIgnoringOtherApps(true);
    window.makeKeyAndOrderFront(None);
    // Don't let the first time picker grab focus (it would show selected).
    window.makeFirstResponder(None);
    start_festive_timer();
}

struct SettingsUi {
    interval: Retained<NSSlider>,
    interval_value: Retained<NSTextField>,
    language: Retained<NSPopUpButton>,
    autostart: Retained<NSSwitch>,
    sound: Retained<NSSwitch>,
    weekly: Retained<NSSwitch>,
    test_label: Retained<NSTextField>,
    test_button: Retained<NSButton>,
    tray: Retained<NSPopUpButton>,
}

/// Goal, general app settings and notification delivery.
fn build_settings_page(mtm: MainThreadMarker, target: &AnyObject, page: &NSView) -> SettingsUi {
    let s = i18n::t();
    let (interval_minutes, autostart_on, sound_on, weekly_on, tray_style, show_in_dock) = {
        let cfg = APP
            .get()
            .expect("app state initialised")
            .config
            .lock()
            .unwrap();
        (
            cfg.interval_secs as f64 / 60.0,
            config::is_autostart_installed(),
            cfg.sound,
            cfg.weekly_summary,
            cfg.tray_style.clone(),
            cfg.show_in_dock,
        )
    };

    // Sections stack upwards: Notifications, General, Frequency.
    let notif_card_y = BOTTOM;
    let notif_h = 3.0 * ROW_H;
    let general_h = 4.0 * ROW_H;
    let general_y = notif_card_y + notif_h + HEADING_H + SECTION_GAP;
    let interval_y = general_y + general_h + HEADING_H + SECTION_GAP;

    // ----- Frequency: how often reminders come -----
    section_heading(
        mtm,
        page,
        s.settings_section_frequency,
        interval_y + INTERVAL_H,
    );
    let interval_card = card(mtm, MARGIN, interval_y, CARD_W, INTERVAL_H);
    let interval_box = interval_card.contentView().expect("box content view");
    let title_cy = INTERVAL_H - 14.0 - 10.0;
    let title = row_label(mtm, s.settings_interval);
    title.setFrame(NSRect::new(
        NSPoint::new(PAD, title_cy - 10.0),
        NSSize::new(220.0, 20.0),
    ));
    interval_box.addSubview(&title);

    let interval_value =
        NSTextField::labelWithString(&NSString::from_str(&minutes_text(interval_minutes)), mtm);
    interval_value.setFrame(NSRect::new(
        NSPoint::new(CARD_W - PAD - 110.0, title_cy - 10.0),
        NSSize::new(110.0, 20.0),
    ));
    interval_value.setAlignment(NSTextAlignment::Right);
    interval_value.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        13.0,
        unsafe { NSFontWeightSemibold },
    )));
    interval_value.setTextColor(Some(&NSColor::controlAccentColor()));
    interval_box.addSubview(&interval_value);

    let interval = NSSlider::initWithFrame(
        NSSlider::alloc(mtm),
        NSRect::new(
            NSPoint::new(PAD, 14.0),
            NSSize::new(CARD_W - 2.0 * PAD, 24.0),
        ),
    );
    interval.setMinValue(MIN_MINUTES);
    interval.setMaxValue(MAX_MINUTES);
    interval.setNumberOfTickMarks(((MAX_MINUTES - MIN_MINUTES) / STEP_MINUTES) as isize + 1);
    interval.setAllowsTickMarkValuesOnly(true);
    interval.setDoubleValue(interval_minutes.clamp(MIN_MINUTES, MAX_MINUTES));
    interval.setContinuous(true);
    unsafe {
        interval.setTarget(Some(target));
        interval.setAction(Some(sel!(intervalChanged:)));
    }
    interval.setAccessibilityLabel(Some(&NSString::from_str(s.settings_interval)));
    interval_box.addSubview(&interval);
    page.addSubview(&interval_card);

    // ----- General: language, menu bar icon, login -----
    section_heading(mtm, page, s.settings_section_general, general_y + general_h);
    let general_card = card(mtm, MARGIN, general_y, CARD_W, general_h);
    let box_ = general_card.contentView().expect("box content view");

    add_label(mtm, &box_, s.settings_language, 3.5 * ROW_H);
    let language = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(140.0, 26.0)),
        false,
    );
    // Pop-up rows in order; the separator has no language.
    let entries = i18n::menu_entries();
    let current = i18n::choice();
    for (row, entry) in entries.iter().enumerate() {
        match entry {
            i18n::Entry::Separator => language
                .menu()
                .expect("pop-up has a menu")
                .addItem(&NSMenuItem::separatorItem(mtm)),
            i18n::Entry::Auto => language.addItemWithTitle(&NSString::from_str(s.lang_auto)),
            i18n::Entry::Language(code) => {
                language.addItemWithTitle(&NSString::from_str(i18n::native_name(code)))
            }
        }
        let selected = match entry {
            i18n::Entry::Auto => current == "auto",
            i18n::Entry::Language(code) => current == *code,
            i18n::Entry::Separator => false,
        };
        if selected {
            language.selectItemAtIndex(row as isize);
        }
    }
    LANGUAGE_ROWS.with(|r| *r.borrow_mut() = entries);
    unsafe {
        language.setTarget(Some(target));
        language.setAction(Some(sel!(languageChanged:)));
    }
    language.setAccessibilityLabel(Some(&NSString::from_str(s.settings_language)));
    box_.addSubview(&language);

    add_label(mtm, &box_, s.settings_tray, 2.5 * ROW_H);
    let tray = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(140.0, 26.0)),
        false,
    );
    for title in [s.tray_count, s.tray_progress, s.tray_icon_only] {
        tray.addItemWithTitle(&NSString::from_str(title));
    }
    tray.selectItemAtIndex(match tray_style.as_str() {
        "progress" => 1,
        "icon" => 2,
        _ => 0,
    });
    unsafe {
        tray.setTarget(Some(target));
        tray.setAction(Some(sel!(trayStyleChanged:)));
    }
    tray.setAccessibilityLabel(Some(&NSString::from_str(s.settings_tray)));
    box_.addSubview(&tray);

    add_label(mtm, &box_, s.settings_dock, 1.5 * ROW_H);
    let dock = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(140.0, 26.0)),
        false,
    );
    for title in [s.dock_menu_only, s.dock_with_dock] {
        dock.addItemWithTitle(&NSString::from_str(title));
    }
    dock.selectItemAtIndex(if show_in_dock { 1 } else { 0 });
    unsafe {
        dock.setTarget(Some(target));
        dock.setAction(Some(sel!(dockChanged:)));
    }
    dock.setAccessibilityLabel(Some(&NSString::from_str(s.settings_dock)));
    box_.addSubview(&dock);

    // The three pop-ups share one width (the widest), so their edges line up.
    let popup_w = [&language, &tray, &dock]
        .iter()
        .map(|p| p.fittingSize().width)
        .fold(140.0_f64, f64::max);
    place_right(&language, CARD_W - PAD, 3.5 * ROW_H, popup_w);
    place_right(&tray, CARD_W - PAD, 2.5 * ROW_H, popup_w);
    place_right(&dock, CARD_W - PAD, 1.5 * ROW_H, popup_w);

    let autostart = switch_row(
        mtm,
        &box_,
        target,
        s.settings_autostart,
        0.5 * ROW_H,
        autostart_on,
    );
    add_separator(mtm, &box_, ROW_H);
    add_separator(mtm, &box_, 2.0 * ROW_H);
    add_separator(mtm, &box_, 3.0 * ROW_H);
    page.addSubview(&general_card);

    // ----- Notifications: how a reminder is delivered -----
    section_heading(
        mtm,
        page,
        s.settings_section_notifications,
        notif_card_y + notif_h,
    );
    let notif_card = card(mtm, MARGIN, notif_card_y, CARD_W, notif_h);
    let notif_box = notif_card.contentView().expect("box content view");
    let sound = switch_row(
        mtm,
        &notif_box,
        target,
        s.settings_sound,
        2.5 * ROW_H,
        sound_on,
    );
    let weekly = switch_row(
        mtm,
        &notif_box,
        target,
        s.settings_weekly,
        1.5 * ROW_H,
        weekly_on,
    );
    // Test button; turns into a warning with a shortcut when macOS has
    // notifications switched off for the app (see `update_notification_row`).
    let test_label = row_label(mtm, s.settings_test);
    test_label.setFrame(NSRect::new(
        NSPoint::new(PAD, 0.5 * ROW_H - 10.0),
        NSSize::new(CARD_W - 2.0 * PAD - 150.0, 20.0),
    ));
    notif_box.addSubview(&test_label);
    let test = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(s.settings_test_action),
            Some(target),
            Some(sel!(testNotification:)),
            mtm,
        )
    };
    test.setBezelStyle(NSBezelStyle::Automatic);
    notif_box.addSubview(&test);
    place_right(&test, CARD_W - PAD, 0.5 * ROW_H, 0.0);
    let (test_label, test_button) = (test_label, test);
    add_separator(mtm, &notif_box, ROW_H);
    add_separator(mtm, &notif_box, 2.0 * ROW_H);
    page.addSubview(&notif_card);

    SettingsUi {
        interval,
        interval_value,
        language,
        autostart,
        sound,
        weekly,
        test_label,
        test_button,
        tray,
    }
}

struct RemindersUi {
    goal_value: Retained<NSTextField>,
    goal_stepper: Retained<NSStepper>,
    stop_goal: Retained<NSSwitch>,
    skip_away: Retained<NSSwitch>,
    skip_meetings: Retained<NSSwitch>,
    pickers: Vec<SlotControls>,
}

/// Everything about *when* reminders show up and when they stop: the daily
/// goal, quiet hours and the situations to skip.
fn build_reminders_page(mtm: MainThreadMarker, target: &AnyObject, page: &NSView) -> RemindersUi {
    let s = i18n::t();
    let (goal, stop_at_goal, quiet) = {
        let cfg = APP
            .get()
            .expect("app state initialised")
            .config
            .lock()
            .unwrap();
        (cfg.goal, cfg.stop_at_goal, cfg.quiet_hours.clone())
    };
    let page_height = reminders_page_h(quiet.len());

    // ----- goal: the target and what happens when it is met -----
    let goal_card = card(mtm, MARGIN, page_height - GOAL_H, CARD_W, GOAL_H);
    let goal_box = goal_card.contentView().expect("box content view");

    let cy = 1.5 * ROW_H;
    add_label(mtm, &goal_box, s.settings_goal, cy);
    let goal_stepper = NSStepper::initWithFrame(
        NSStepper::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(19.0, 27.0)),
    );
    goal_stepper.setMinValue(config::MIN_GOAL as f64);
    goal_stepper.setMaxValue(config::MAX_GOAL as f64);
    goal_stepper.setIncrement(1.0);
    goal_stepper.setValueWraps(false);
    goal_stepper.setDoubleValue(goal as f64);
    unsafe {
        goal_stepper.setTarget(Some(target));
        goal_stepper.setAction(Some(sel!(goalChanged:)));
    }
    goal_stepper.setAccessibilityLabel(Some(&NSString::from_str(s.settings_goal)));
    goal_box.addSubview(&goal_stepper);
    let stepper_left = place_right(&goal_stepper, CARD_W - PAD, cy, 0.0);

    let goal_value = NSTextField::labelWithString(&NSString::from_str(&goal_text(goal)), mtm);
    goal_value.setFrame(NSRect::new(
        NSPoint::new(stepper_left - 8.0 - 120.0, cy - 10.0),
        NSSize::new(120.0, 20.0),
    ));
    goal_value.setAlignment(NSTextAlignment::Right);
    goal_value.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        13.0,
        unsafe { NSFontWeightSemibold },
    )));
    goal_value.setTextColor(Some(&NSColor::controlAccentColor()));
    goal_box.addSubview(&goal_value);

    let stop_goal = switch_row(
        mtm,
        &goal_box,
        target,
        s.settings_goal_stop,
        0.5 * ROW_H,
        stop_at_goal,
    );
    add_separator(mtm, &goal_box, ROW_H);
    page.addSubview(&goal_card);

    // ----- quiet hours -----
    let quiet_h = quiet_height(quiet.len());
    let quiet_y = page_height - GOAL_H - GAP - quiet_h;
    let quiet_card = card(mtm, MARGIN, quiet_y, CARD_W, quiet_h);
    let quiet_box = quiet_card.contentView().expect("box content view");

    let header_cy = quiet_h - 0.5 * ROW_H;
    let heading = row_label(mtm, s.quiet_title);
    heading.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, unsafe {
        NSFontWeightSemibold
    })));
    heading.setFrame(NSRect::new(
        NSPoint::new(PAD, header_cy - 10.0),
        NSSize::new(220.0, 20.0),
    ));
    quiet_box.addSubview(&heading);

    let add_button = symbol_button(
        mtm,
        target,
        "plus.circle.fill",
        "+",
        s.quiet_add,
        NSColor::controlAccentColor(),
        sel!(addSlot:),
    );
    add_button.setEnabled(quiet.len() < config::MAX_QUIET_SLOTS);
    quiet_box.addSubview(&add_button);
    place_icon(&add_button, header_cy);
    // Tooltip so the icon-only button is self-explanatory.
    add_button.setToolTip(Some(&NSString::from_str(s.quiet_add)));

    let mut pickers = Vec::new();
    add_separator(mtm, &quiet_box, quiet_h - ROW_H);
    if quiet.is_empty() {
        let cy = quiet_h - 1.5 * ROW_H;
        let empty = row_label(mtm, s.quiet_empty);
        empty.setTextColor(Some(&NSColor::secondaryLabelColor()));
        empty.setFrame(NSRect::new(
            NSPoint::new(PAD, cy - 10.0),
            NSSize::new(CARD_W - 2.0 * PAD, 20.0),
        ));
        quiet_box.addSubview(&empty);
    }
    for (i, slot) in quiet.iter().enumerate() {
        let block_top = quiet_h - ROW_H - i as f64 * SLOT_H;
        let block_bottom = block_top - SLOT_H;
        let cy = block_top - 24.0;
        if i > 0 {
            add_separator(mtm, &quiet_box, block_top);
        }

        let start = time_picker(mtm, target, slot.start, s.quiet_start);
        quiet_box.addSubview(&start);
        let start_right = place_left(&start, PAD, cy);

        let dash = row_label(mtm, "–");
        dash.setFrame(NSRect::new(
            NSPoint::new(start_right + 8.0, cy - 10.0),
            NSSize::new(14.0, 20.0),
        ));
        dash.setAlignment(NSTextAlignment::Center);
        quiet_box.addSubview(&dash);

        let end = time_picker(mtm, target, slot.end, s.quiet_end);
        quiet_box.addSubview(&end);
        place_left(&end, start_right + 8.0 + 14.0 + 8.0, cy);

        let remove = symbol_button(
            mtm,
            target,
            "minus.circle.fill",
            "−",
            s.quiet_remove,
            NSColor::systemRedColor(),
            sel!(removeSlot:),
        );
        remove.setTag(i as isize);
        quiet_box.addSubview(&remove);
        place_icon(&remove, cy);

        // Which days the slot applies to: seven toggles, Monday first.
        let labels: Vec<Retained<NSString>> = s
            .weekdays
            .iter()
            .map(|d| NSString::from_str(&d.to_string()))
            .collect();
        let days = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &NSArray::from_retained_slice(&labels),
                NSSegmentSwitchTracking::SelectAny,
                Some(target),
                Some(sel!(slotChanged:)),
                mtm,
            )
        };
        days.setSegmentDistribution(NSSegmentDistribution::Fill);
        for d in 0..7 {
            days.setSelected_forSegment(slot.days & (1 << d) != 0, d);
        }
        days.setFrame(NSRect::new(
            NSPoint::new(PAD, block_bottom + 12.0),
            NSSize::new(CARD_W - 2.0 * PAD, 24.0),
        ));
        quiet_box.addSubview(&days);

        pickers.push((start, end, days));
    }
    page.addSubview(&quiet_card);

    // ----- when to hold reminders back -----
    let (away_on, meetings_on) = {
        let cfg = APP
            .get()
            .expect("app state initialised")
            .config
            .lock()
            .unwrap();
        (cfg.skip_when_away, cfg.skip_in_meetings)
    };
    let skip_card = card(mtm, MARGIN, BOTTOM, CARD_W, SKIP_H);
    let skip_box = skip_card.contentView().expect("box content view");
    let skip_away = switch_row(mtm, &skip_box, target, s.skip_away, 1.5 * ROW_H, away_on);
    let skip_meetings = switch_row(
        mtm,
        &skip_box,
        target,
        s.skip_meetings,
        0.5 * ROW_H,
        meetings_on,
    );
    add_separator(mtm, &skip_box, ROW_H);
    page.addSubview(&skip_card);

    RemindersUi {
        goal_value,
        goal_stepper,
        stop_goal,
        skip_away,
        skip_meetings,
        pickers,
    }
}

/// App name, version and where the data lives.
fn build_about_page(mtm: MainThreadMarker, target: &AnyObject, page: &NSView) {
    let s = i18n::t();

    // Top-down: icon, name, tagline, card.
    let mut top = ABOUT_PAGE_H;
    let icon_size = 56.0;
    top -= icon_size;
    let icon_frame = NSRect::new(
        NSPoint::new((WIDTH - icon_size) / 2.0, top),
        NSSize::new(icon_size, icon_size),
    );
    let icon: Retained<DropView> =
        unsafe { msg_send![mtm.alloc::<DropView>(), initWithFrame: icon_frame] };
    page.addSubview(&icon);

    top -= 10.0 + 28.0;
    let name = NSTextField::labelWithString(&NSString::from_str("Water"), mtm);
    name.setFrame(NSRect::new(
        NSPoint::new(0.0, top),
        NSSize::new(WIDTH, 28.0),
    ));
    name.setAlignment(NSTextAlignment::Center);
    name.setFont(Some(&NSFont::systemFontOfSize_weight(22.0, unsafe {
        NSFontWeightSemibold
    })));
    page.addSubview(&name);

    top -= 4.0 + 18.0;
    let tagline = NSTextField::labelWithString(&NSString::from_str(s.about_tagline), mtm);
    tagline.setFrame(NSRect::new(
        NSPoint::new(MARGIN, top),
        NSSize::new(CARD_W, 18.0),
    ));
    tagline.setAlignment(NSTextAlignment::Center);
    tagline.setTextColor(Some(&NSColor::secondaryLabelColor()));
    page.addSubview(&tagline);

    let card_h = ABOUT_ROWS * ROW_H;
    let card_y = BOTTOM + 16.0 + 10.0;
    let about_card = card(mtm, MARGIN, card_y, CARD_W, card_h);
    let box_ = about_card.contentView().expect("box content view");

    // Row: label on the left, either a value or a button on the right.
    let button_row =
        |title: &str, button: &str, action: objc2::runtime::Sel, cy: f64| -> Retained<NSButton> {
            add_label(mtm, &box_, title, cy);
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(button),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            b.setBezelStyle(NSBezelStyle::Automatic);
            box_.addSubview(&b);
            place_right(&b, CARD_W - PAD, cy, 0.0);
            b
        };

    add_label(mtm, &box_, s.about_version, 4.5 * ROW_H);
    let version = NSTextField::labelWithString(&NSString::from_str(env!("CARGO_PKG_VERSION")), mtm);
    version.setFrame(NSRect::new(
        NSPoint::new(CARD_W - PAD - 110.0, 4.5 * ROW_H - 10.0),
        NSSize::new(110.0, 20.0),
    ));
    version.setAlignment(NSTextAlignment::Right);
    version.setTextColor(Some(&NSColor::secondaryLabelColor()));
    box_.addSubview(&version);

    button_row(
        s.about_updates,
        s.about_check,
        sel!(openReleases:),
        3.5 * ROW_H,
    );
    button_row(
        s.about_support,
        s.about_issue,
        sel!(openIssues:),
        2.5 * ROW_H,
    );
    let copy_button = button_row(
        s.about_diag,
        s.about_copy,
        sel!(copyDiagnostics:),
        1.5 * ROW_H,
    );
    COPY_BUTTON.with(|b| *b.borrow_mut() = Some(copy_button));
    button_row(
        s.about_data,
        s.about_reveal,
        sel!(revealConfig:),
        0.5 * ROW_H,
    );
    for k in 1..ABOUT_ROWS as usize {
        add_separator(mtm, &box_, k as f64 * ROW_H);
    }
    page.addSubview(&about_card);

    let legal = NSTextField::labelWithString(
        &NSString::from_str(&format!(
            "{} · github.com/mattiamalonni/water",
            s.about_license
        )),
        mtm,
    );
    legal.setFrame(NSRect::new(
        NSPoint::new(MARGIN, BOTTOM),
        NSSize::new(CARD_W, 16.0),
    ));
    legal.setAlignment(NSTextAlignment::Center);
    legal.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    legal.setTextColor(Some(&NSColor::tertiaryLabelColor()));
    page.addSubview(&legal);
}

fn open_url(url: &str) {
    let _ = std::process::Command::new("open").arg(url).spawn();
}

/// What to paste into a bug report: versions and settings, never the
/// history or any personal data.
fn diagnostics_text() -> String {
    use objc2_foundation::NSProcessInfo;
    let os = NSProcessInfo::processInfo()
        .operatingSystemVersionString()
        .to_string();
    let cfg = APP.get().map(|a| a.config.lock().unwrap().clone());
    let mut lines = vec![
        format!("Water {}", env!("CARGO_PKG_VERSION")),
        format!("macOS {os} ({})", std::env::consts::ARCH),
        format!(
            "language: {} (UI {})",
            cfg.as_ref().map_or("?", |c| c.language.as_str()),
            i18n::choice()
        ),
        format!(
            "notifications denied: {}",
            crate::notify::notifications_denied()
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
        lines.push(format!(
            "dock: {}, tray: {}, weekly summary: {}",
            c.show_in_dock, c.tray_style, c.weekly_summary
        ));
        lines.push(format!(
            "days with data: {}",
            crate::store::global().lock().unwrap().day_count()
        ));
    }
    lines.join("\n")
}

/// Small caption above a card, with its top edge at `top`.
fn section_heading(mtm: MainThreadMarker, parent: &NSView, text: &str, top: f64) {
    let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, unsafe {
        NSFontWeightSemibold
    })));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label.setFrame(NSRect::new(
        NSPoint::new(MARGIN + 4.0, top + 6.0),
        NSSize::new(CARD_W - 8.0, 16.0),
    ));
    parent.addSubview(&label);
}

/// Borderless icon button (SF Symbol, with a text fallback).
fn symbol_button(
    mtm: MainThreadMarker,
    target: &AnyObject,
    symbol: &str,
    fallback: &str,
    label: &str,
    tint: Retained<NSColor>,
    action: objc2::runtime::Sel,
) -> Retained<NSButton> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        None,
    );
    let button = unsafe {
        match &image {
            Some(image) => {
                NSButton::buttonWithImage_target_action(image, Some(target), Some(action), mtm)
            }
            None => NSButton::buttonWithTitle_target_action(
                &NSString::from_str(fallback),
                Some(target),
                Some(action),
                mtm,
            ),
        }
    };
    button.setBordered(false);
    button.setAccessibilityLabel(Some(&NSString::from_str(label)));
    button.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    button.setContentTintColor(Some(&tint));
    button
}

/// Square icon button, right-aligned in a card row.
fn place_icon(button: &NSButton, cy: f64) {
    button.setFrame(NSRect::new(
        NSPoint::new(CARD_W - PAD - 22.0, cy - 11.0),
        NSSize::new(22.0, 22.0),
    ));
}

fn time_picker(
    mtm: MainThreadMarker,
    target: &AnyObject,
    minutes: u16,
    label: &str,
) -> Retained<NSDatePicker> {
    let picker = NSDatePicker::initWithFrame(
        NSDatePicker::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(80.0, 24.0)),
    );
    picker.setDatePickerStyle(NSDatePickerStyle::TextFieldAndStepper);
    picker.setDatePickerElements(NSDatePickerElementFlags::HourMinute);
    picker.setDateValue(&minutes_to_date(minutes));
    picker.setAccessibilityLabel(Some(&NSString::from_str(label)));
    unsafe {
        picker.setTarget(Some(target));
        picker.setAction(Some(sel!(slotChanged:)));
    }
    picker
}

fn minutes_to_date(minutes: u16) -> Retained<NSDate> {
    let calendar = NSCalendar::currentCalendar();
    calendar
        .dateBySettingHour_minute_second_ofDate_options(
            (minutes / 60) as isize,
            (minutes % 60) as isize,
            0,
            &NSDate::now(),
            NSCalendarOptions::empty(),
        )
        .unwrap_or_else(NSDate::now)
}

fn date_to_minutes(date: &NSDate) -> u16 {
    let calendar = NSCalendar::currentCalendar();
    let hour = calendar.component_fromDate(NSCalendarUnit::Hour, date);
    let minute = calendar.component_fromDate(NSCalendarUnit::Minute, date);
    (hour * 60 + minute).clamp(0, 1439) as u16
}

/// Pickers → config, whenever one of them changes.
fn apply_slots() {
    let slots: Vec<config::QuietSlot> = SLOT_PICKERS.with(|pickers| {
        pickers
            .borrow()
            .iter()
            .map(|(start, end, days)| config::QuietSlot {
                start: date_to_minutes(&start.dateValue()),
                end: date_to_minutes(&end.dateValue()),
                days: (0..7)
                    .filter(|&d| days.isSelectedForSegment(d))
                    .fold(0u8, |mask, d| mask | 1 << d),
            })
            .collect()
    });
    let state = APP.get().expect("app state initialised");
    let mut cfg = state.config.lock().unwrap();
    cfg.quiet_hours = slots;
    cfg.save();
}

struct HistoryUi {
    period: Retained<NSSegmentedControl>,
    next: Retained<NSButton>,
    title: Retained<NSTextField>,
    drank: Retained<NSTextField>,
    avg: Retained<NSTextField>,
    snoozed: Retained<NSTextField>,
    dismissed: Retained<NSTextField>,
    chart: Retained<NSView>,
    hint: Retained<NSTextField>,
}

fn build_history_page(mtm: MainThreadMarker, target: &AnyObject, page: &NSView) -> HistoryUi {
    let s = i18n::t();

    // Top-down: period, previous/next row, chart; hint and stats at the bottom.
    let period_y = HISTORY_H - 24.0;
    let nav_y = period_y - 10.0 - 28.0;
    let stats_h = 56.0;
    // Hint line between the chart and the summary (8 above and below).
    let stats_y = BOTTOM + BUTTON_H + GAP;
    let hint_y = stats_y + stats_h + 8.0;
    let chart_y = hint_y + 12.0 + 8.0;
    let chart_h = nav_y - GAP - chart_y;

    let period = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&[
                NSString::from_str(s.period_week),
                NSString::from_str(s.period_month),
                NSString::from_str(s.period_year),
            ]),
            NSSegmentSwitchTracking::SelectOne,
            Some(target),
            Some(sel!(periodChanged:)),
            mtm,
        )
    };
    period.setSegmentDistribution(NSSegmentDistribution::Fill);
    period.setSelectedSegment(match HIST.with(|h| h.get()).0 {
        Period::Week => 0,
        Period::Month => 1,
        Period::Year => 2,
    });
    period.setFrame(NSRect::new(
        NSPoint::new(MARGIN, period_y),
        NSSize::new(CARD_W, 24.0),
    ));
    page.addSubview(&period);

    // Previous / next period.
    let arrow = |symbol: &str, label: &str, action: objc2::runtime::Sel, x: f64| {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            None,
        );
        let button = unsafe {
            match &image {
                Some(image) => {
                    NSButton::buttonWithImage_target_action(image, Some(target), Some(action), mtm)
                }
                None => NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(if x < WIDTH / 2.0 { "‹" } else { "›" }),
                    Some(target),
                    Some(action),
                    mtm,
                ),
            }
        };
        button.setAccessibilityLabel(Some(&NSString::from_str(label)));
        button.setBezelStyle(NSBezelStyle::Automatic);
        button.setFrame(NSRect::new(NSPoint::new(x, nav_y), NSSize::new(36.0, 28.0)));
        page.addSubview(&button);
        button
    };
    arrow("chevron.left", s.hist_prev, sel!(historyPrev:), MARGIN);
    let next = arrow(
        "chevron.right",
        s.hist_next,
        sel!(historyNext:),
        WIDTH - MARGIN - 36.0,
    );

    let title = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    title.setFrame(NSRect::new(
        NSPoint::new(MARGIN + 44.0, nav_y + 4.0),
        NSSize::new(CARD_W - 88.0, 20.0),
    ));
    title.setAlignment(NSTextAlignment::Center);
    title.setFont(Some(&NSFont::systemFontOfSize_weight(14.0, unsafe {
        NSFontWeightSemibold
    })));
    page.addSubview(&title);

    // Chart card.
    let chart_card = card(mtm, MARGIN, chart_y, CARD_W, chart_h);
    let chart_box = chart_card.contentView().expect("box content view");
    let chart: Retained<NSView> = {
        let view = mtm.alloc::<ChartView>();
        let view: Retained<ChartView> = unsafe {
            msg_send![view, initWithFrame: NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(CARD_W, chart_h - 2.0),
            )]
        };
        Retained::into_super(view)
    };
    // Hover feedback: mouse-moved events for the chart's whole visible area.
    let tracking = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::ZERO,
            NSTrackingAreaOptions::MouseMoved
                | NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::ActiveAlways
                | NSTrackingAreaOptions::InVisibleRect,
            Some(&chart),
            None,
        )
    };
    chart.addTrackingArea(&tracking);
    chart.setAccessibilityElement(true);
    chart_box.addSubview(&chart);
    page.addSubview(&chart_card);

    // Tells the user the bars are clickable (only shown where they are).
    let hint = NSTextField::labelWithString(
        &NSString::from_str(&format!("✎  {}", s.hist_edit_hint)),
        mtm,
    );
    hint.setFrame(NSRect::new(
        NSPoint::new(MARGIN, hint_y),
        NSSize::new(CARD_W, 14.0),
    ));
    hint.setAlignment(NSTextAlignment::Center);
    hint.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    hint.setTextColor(Some(&NSColor::secondaryLabelColor()));
    page.addSubview(&hint);

    // Summary card: four columns, big number over a small caption.
    // Erase the whole history, under the numbers it affects (asks first).
    let reset = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(s.settings_reset),
            Some(target),
            Some(sel!(resetCounter:)),
            mtm,
        )
    };
    reset.setBezelStyle(NSBezelStyle::Automatic);
    reset.setHasDestructiveAction(true);
    reset.setFrame(NSRect::new(
        NSPoint::new(MARGIN, BOTTOM),
        NSSize::new(CARD_W, BUTTON_H),
    ));
    page.addSubview(&reset);

    let stats_card = card(mtm, MARGIN, stats_y, CARD_W, stats_h);
    let stats_box = stats_card.contentView().expect("box content view");
    let column = |caption: &str, index: usize, color: Option<Retained<NSColor>>| {
        let x = CARD_W / 4.0 * index as f64;
        let value = NSTextField::labelWithString(&NSString::from_str("0"), mtm);
        value.setFrame(NSRect::new(
            NSPoint::new(x, 24.0),
            NSSize::new(CARD_W / 4.0, 24.0),
        ));
        value.setAlignment(NSTextAlignment::Center);
        if let Some(color) = &color {
            value.setTextColor(Some(color));
        }
        value.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
            19.0,
            unsafe { NSFontWeightSemibold },
        )));
        stats_box.addSubview(&value);

        let label = NSTextField::labelWithString(&NSString::from_str(caption), mtm);
        label.setFrame(NSRect::new(
            NSPoint::new(x, 7.0),
            NSSize::new(CARD_W / 4.0, 14.0),
        ));
        label.setAlignment(NSTextAlignment::Center);
        label.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        stats_box.addSubview(&label);
        value
    };
    // The numbers double as the chart's legend: same colours as the bars.
    let drank = column(s.hist_drank, 0, Some(series_color(0)));
    let avg = column(s.hist_avg, 1, None);
    let snoozed = column(s.hist_snoozed, 2, Some(series_color(1)));
    let dismissed = column(s.hist_dismissed, 3, Some(series_color(2)));
    page.addSubview(&stats_card);

    HistoryUi {
        period,
        next,
        title,
        drank,
        avg,
        snoozed,
        dismissed,
        chart,
        hint,
    }
}

/// Show the page matching the selected tab, resizing the window to fit it.
fn apply_tab(animate: bool) {
    let Some(window) = WINDOW.with(|w| w.borrow().clone()) else {
        return;
    };
    let tab = FIELDS.with(|holder| {
        holder.borrow().as_ref().map(|fields| {
            let tab = fields.tab.selectedSegment();
            fields.page_settings.setHidden(tab != TAB_SETTINGS);
            fields.page_reminders.setHidden(tab != TAB_REMINDERS);
            fields.page_history.setHidden(tab != TAB_HISTORY);
            fields.page_about.setHidden(tab != TAB_ABOUT);
            tab
        })
    });
    let Some(tab) = tab else { return };
    TAB.with(|t| t.set(tab));

    // Keep the top edge where it is; the header and tabs are pinned to it.
    let height = CHROME_H + page_h(tab);
    let frame = window.frame();
    if (frame.size.height - height).abs() > 0.5 {
        let new = NSRect::new(
            NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height - height),
            NSSize::new(frame.size.width, height),
        );
        window.setFrame_display_animate(new, true, animate);
    }
}

/// Rebuild the chart data and the labels around it for the chosen period.
fn refresh_history() {
    let Some(app) = APP.get() else { return };
    let (period, offset) = HIST.with(|h| h.get());
    let goal = app.config.lock().unwrap().goal;
    let days = crate::store::global().lock().unwrap().load();
    let data = history::Data {
        drank: &days.drank,
        snoozed: &days.snoozed,
        dismissed: &days.dismissed,
    };
    let view = history::build(&data, period, offset, history::today(), goal, i18n::t());

    FIELDS.with(|holder| {
        if let Some(fields) = holder.borrow().as_ref() {
            fields
                .period_title
                .setStringValue(&NSString::from_str(&view.title));
            fields.next.setEnabled(view.can_next);
            fields
                .stat_drank
                .setStringValue(&NSString::from_str(&view.drank.to_string()));
            fields
                .stat_avg
                .setStringValue(&NSString::from_str(&format!("{:.1}", view.average)));
            fields
                .stat_snoozed
                .setStringValue(&NSString::from_str(&view.snoozed.to_string()));
            fields
                .stat_dismissed
                .setStringValue(&NSString::from_str(&view.dismissed.to_string()));
            // Days can be corrected; the year view only has months.
            fields.hint.setHidden(period == Period::Year);
            // VoiceOver can't see the bars: describe them in words.
            let t = i18n::t();
            let spoken: Vec<String> = view
                .bars
                .iter()
                .filter(|b| !b.future)
                .map(|b| {
                    format!(
                        "{}: {} {}, {} {}, {} {}",
                        b.title,
                        b.drank,
                        t.hist_drank,
                        b.snoozed,
                        t.hist_snoozed,
                        b.dismissed,
                        t.hist_dismissed
                    )
                })
                .collect();
            fields
                .chart
                .setAccessibilityLabel(Some(&NSString::from_str(&format!(
                    "{} {}. {}",
                    t.tab_history,
                    view.title,
                    spoken.join("; ")
                ))));
            fields.chart.setNeedsDisplay(true);
        }
    });
    CHART.with(|c| *c.borrow_mut() = view);
}

/// Rounded "grouped" container, like a System Settings section.
fn card(mtm: MainThreadMarker, x: f64, y: f64, w: f64, h: f64) -> Retained<NSBox> {
    let card = NSBox::initWithFrame(
        NSBox::alloc(mtm),
        NSRect::new(NSPoint::new(x, y), NSSize::new(w, h)),
    );
    card.setBoxType(NSBoxType::Custom);
    card.setTitlePosition(NSTitlePosition::NoTitle);
    card.setCornerRadius(10.0);
    card.setBorderWidth(1.0);
    card.setBorderColor(&NSColor::separatorColor());
    card.setFillColor(&NSColor::controlBackgroundColor());
    card.setContentViewMargins(NSSize::new(0.0, 0.0));
    card
}

fn row_label(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    label
}

/// Label on the left of a card row, vertically centred on `cy`.
fn add_label(mtm: MainThreadMarker, parent: &NSView, text: &str, cy: f64) {
    let label = row_label(mtm, text);
    label.setFrame(NSRect::new(
        NSPoint::new(PAD, cy - 10.0),
        NSSize::new(CARD_W - 2.0 * PAD - 70.0, 20.0),
    ));
    parent.addSubview(&label);
}

fn add_separator(mtm: MainThreadMarker, parent: &NSView, y: f64) {
    let line = NSBox::initWithFrame(
        NSBox::alloc(mtm),
        NSRect::new(NSPoint::new(PAD, y), NSSize::new(CARD_W - 2.0 * PAD, 1.0)),
    );
    line.setBoxType(NSBoxType::Separator);
    parent.addSubview(&line);
}

/// Size `view` to its natural size (at least `min_width`), put its right edge
/// at `right` and centre it vertically on `cy`. Controls grow between macOS
/// releases, so hard-coded frames drift out of alignment. Returns its left edge.
fn place_right(view: &NSView, right: f64, cy: f64, min_width: f64) -> f64 {
    let fit = view.fittingSize();
    let (w, h) = (fit.width.max(min_width), fit.height);
    view.setFrame(NSRect::new(
        NSPoint::new(right - w, cy - h / 2.0),
        NSSize::new(w, h),
    ));
    right - w
}

/// Like `place_right`, anchored on the left edge. Returns the right edge.
fn place_left(view: &NSView, left: f64, cy: f64) -> f64 {
    let fit = view.fittingSize();
    view.setFrame(NSRect::new(NSPoint::new(left, cy - fit.height / 2.0), fit));
    left + fit.width
}

fn switch_row(
    mtm: MainThreadMarker,
    parent: &NSView,
    target: &AnyObject,
    title: &str,
    cy: f64,
    on: bool,
) -> Retained<NSSwitch> {
    add_label(mtm, parent, title, cy);

    let switch = NSSwitch::initWithFrame(
        NSSwitch::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(38.0, 22.0)),
    );
    switch.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    unsafe {
        switch.setTarget(Some(target));
        switch.setAction(Some(sel!(optionChanged:)));
    }
    switch.setAccessibilityLabel(Some(&NSString::from_str(title)));
    parent.addSubview(&switch);
    place_right(&switch, CARD_W - PAD, cy, 0.0);
    switch
}

fn caption(glasses: u32) -> String {
    format!("{glasses} / {}  {}", goal_today(), i18n::t().settings_today)
}

/// "🔥 7 day streak", or nothing while there is no streak.
fn streak_text() -> String {
    let Some(app) = APP.get() else {
        return String::new();
    };
    let goal = app.config.lock().unwrap().goal;
    let stored = crate::store::global().lock().unwrap().load();
    let days = history::streak(&stored.drank, &stored.goals, goal, history::today());
    let s = i18n::t();
    match days {
        0 => String::new(),
        1 => format!("🔥 {}", s.streak_one.replace("{}", "1")),
        n => format!("🔥 {}", s.streak_many.replace("{}", &n.to_string())),
    }
}

fn goal_text(goal: u32) -> String {
    i18n::glasses(goal)
}

fn minutes_text(minutes: f64) -> String {
    format!("{} {}", minutes.round() as u64, i18n::t().settings_minutes)
}

/// Re-read the day's glass count (called when it changes elsewhere).
pub fn refresh() {
    update_notification_row();
    // Put the "Copy" title back a moment after it said "Copied".
    if COPIED_AT
        .with(|c| c.get())
        .is_some_and(|t| t.elapsed().as_millis() > 1500)
    {
        COPIED_AT.with(|c| c.set(None));
        COPY_BUTTON.with(|b| {
            if let Some(button) = b.borrow().as_ref() {
                button.setTitle(&NSString::from_str(i18n::t().about_copy));
                place_right(button, CARD_W - PAD, 1.5 * ROW_H, 0.0);
            }
        });
    }
    FIELDS.with(|holder| {
        if let Some(fields) = holder.borrow().as_ref() {
            fields
                .count
                .setStringValue(&NSString::from_str(&caption(glasses_today())));
            fields
                .streak
                .setStringValue(&NSString::from_str(&streak_text()));
            fields.header.setNeedsDisplay(true);
        }
    });
    refresh_history();
}

/// "Test notification" normally; a warning with a shortcut to System Settings
/// when macOS has notifications off for Water.
fn update_notification_row() {
    let denied = crate::notify::notifications_denied();
    FIELDS.with(|holder| {
        let holder = holder.borrow();
        let Some(fields) = holder.as_ref() else {
            return;
        };
        let s = i18n::t();
        let (label, title, action, color) = if denied {
            (
                s.notif_off,
                s.notif_open,
                sel!(openNotificationSettings:),
                NSColor::systemOrangeColor(),
            )
        } else {
            (
                s.settings_test,
                s.settings_test_action,
                sel!(testNotification:),
                NSColor::labelColor(),
            )
        };
        fields.test_label.setStringValue(&NSString::from_str(label));
        fields.test_label.setTextColor(Some(&color));
        fields.test_button.setTitle(&NSString::from_str(title));
        unsafe { fields.test_button.setAction(Some(action)) };
        place_right(&fields.test_button, CARD_W - PAD, 0.5 * ROW_H, 0.0);
    });
}

/// First launch: say what the app is and what macOS is about to ask.
#[allow(deprecated)]
pub fn welcome(mtm: MainThreadMarker) {
    let s = i18n::t();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(s.welcome_title));
    alert.setInformativeText(&NSString::from_str(s.welcome_body));
    unsafe { alert.setIcon(Some(&droplet_image(64.0))) };
    alert.addButtonWithTitle(&NSString::from_str(s.welcome_ok));
    NSApp(mtm).activateIgnoringOtherApps(true);
    alert.runModal();
}

thread_local! {
    static FESTIVE_TIMER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
}

/// Redraw the banner ~20 times a second while the window is open in the holiday
/// season (and the user hasn't asked for reduced motion). Stopped on hide.
fn start_festive_timer() {
    if !crate::festive::animating() {
        return;
    }
    FESTIVE_TIMER.with(|t| {
        if t.borrow().is_some() {
            return;
        }
        let tick = block2::RcBlock::new(|_: std::ptr::NonNull<NSTimer>| {
            FIELDS.with(|f| {
                if let Some(fields) = f.borrow().as_ref() {
                    fields.header.setNeedsDisplay(true);
                }
            });
            // The secret show ends by itself: stop ticking once nothing moves.
            if !crate::festive::animating() {
                stop_festive_timer();
            }
        });
        let timer =
            unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.05, true, &tick) };
        *t.borrow_mut() = Some(timer);
    });
}

fn stop_festive_timer() {
    FESTIVE_TIMER.with(|t| {
        if let Some(timer) = t.borrow_mut().take() {
            timer.invalidate();
        }
    });
}

pub fn hide() {
    stop_festive_timer();
    if let Some(window) = WINDOW.with(|w| w.borrow().clone()) {
        window.orderOut(None);
    }
    apply_dock_policy();
}

fn show_in_dock() -> bool {
    APP.get()
        .is_some_and(|a| a.config.lock().unwrap().show_in_dock)
}

/// Dock icon: always when the user asked for it, otherwise only while the
/// settings window is open.
pub fn apply_dock_policy() {
    let settings_open = WINDOW.with(|w| w.borrow().as_ref().is_some_and(|w| w.isVisible()));
    set_dock_visible(show_in_dock() || settings_open);
}

fn set_dock_visible(visible: bool) {
    let mtm = MainThreadMarker::new().expect("settings must run on the main thread");
    let policy = if visible {
        NSApplicationActivationPolicy::Regular
    } else {
        NSApplicationActivationPolicy::Accessory
    };
    if !NSApp(mtm).setActivationPolicy(policy) {
        eprintln!("could not change dock visibility");
    }
    // The Dock tile is created when the app becomes a regular one.
    if visible {
        set_app_icon(mtm);
    }
}

fn apply_interval() {
    let Some(minutes) = FIELDS.with(|holder| {
        holder.borrow().as_ref().map(|fields| {
            let minutes = fields.interval.doubleValue().round().max(1.0);
            fields
                .interval_value
                .setStringValue(&NSString::from_str(&minutes_text(minutes)));
            minutes as u64
        })
    }) else {
        return;
    };
    let interval_secs = minutes.clamp(1, 1440) * 60;

    let state = APP.get().expect("app state initialised");
    {
        let mut cfg = state.config.lock().unwrap();
        if cfg.interval_secs == interval_secs {
            return;
        }
        cfg.interval_secs = interval_secs;
        cfg.save();
    }
    let mut timer = state.timer.lock().unwrap();
    timer.interval = interval_secs;
    timer.remaining = interval_secs;
}

fn apply_options() {
    let Some((autostart, sound, stop_at_goal, weekly, away, meetings)) = FIELDS.with(|holder| {
        holder.borrow().as_ref().map(|fields| {
            (
                fields.autostart.state() == NSControlStateValueOn,
                fields.sound.state() == NSControlStateValueOn,
                fields.stop_goal.state() == NSControlStateValueOn,
                fields.weekly.state() == NSControlStateValueOn,
                fields.skip_away.state() == NSControlStateValueOn,
                fields.skip_meetings.state() == NSControlStateValueOn,
            )
        })
    }) else {
        return;
    };

    let state = APP.get().expect("app state initialised");
    let (autostart_changed, newly_skipping_meetings) = {
        let mut cfg = state.config.lock().unwrap();
        let changed = cfg.autostart != autostart;
        cfg.sound = sound;
        cfg.stop_at_goal = stop_at_goal;
        cfg.weekly_summary = weekly;
        let newly_skipping_meetings = meetings && !cfg.skip_in_meetings;
        cfg.skip_when_away = away;
        cfg.skip_in_meetings = meetings;
        cfg.autostart = autostart;
        cfg.save();
        (changed, newly_skipping_meetings)
    };

    // Meeting detection also reads the calendar: ask for access when it is
    // switched on (macOS shows its prompt once).
    if newly_skipping_meetings {
        crate::presence::request_calendar_access();
    }

    if autostart_changed {
        if let Err(err) = config::set_autostart(autostart) {
            eprintln!("could not update login item: {err}");
        }
    }
}

fn apply_goal() {
    let Some(goal) = FIELDS.with(|holder| {
        holder.borrow().as_ref().map(|fields| {
            let goal = (fields.goal_stepper.doubleValue().round() as u32)
                .clamp(config::MIN_GOAL, config::MAX_GOAL);
            fields
                .goal_value
                .setStringValue(&NSString::from_str(&goal_text(goal)));
            goal
        })
    }) else {
        return;
    };

    let state = APP.get().expect("app state initialised");
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.goal = goal;
        cfg.save();
    }
    // Droplet, caption, chart and menu status all depend on the goal.
    refresh();
    crate::refresh_tray();
}

fn apply_language() {
    let Some(index) = FIELDS.with(|holder| {
        holder
            .borrow()
            .as_ref()
            .map(|fields| fields.language.indexOfSelectedItem().max(0) as usize)
    }) else {
        return;
    };
    let language = match LANGUAGE_ROWS.with(|r| r.borrow().get(index).copied()) {
        Some(i18n::Entry::Auto) => "auto",
        Some(i18n::Entry::Language(code)) => code,
        _ => return,
    };
    if language == i18n::choice() {
        return;
    }

    let state = APP.get().expect("app state initialised");
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.language = language.to_string();
        cfg.save();
    }
    i18n::set(language);
    crate::language_changed();

    rebuild();
}

/// Rebuild only the Reminders page after a quiet-hours slot was added or
/// removed, then animate the window to the new height. The rest of the window
/// stays untouched, so nothing flashes.
fn rebuild_reminders() {
    let Some(window) = WINDOW.with(|w| w.borrow().clone()) else {
        return;
    };
    let Some(controller) = CONTROLLER.with(|c| c.borrow().clone()) else {
        return;
    };
    let Some(content) = window.contentView() else {
        return;
    };
    let mtm = MainThreadMarker::new().expect("settings run on the main thread");
    let target: &AnyObject = <SettingsController as AsRef<AnyObject>>::as_ref(&*controller);

    let slots = APP
        .get()
        .map(|a| a.config.lock().unwrap().quiet_hours.len())
        .unwrap_or(0);
    let page_height = reminders_page_h(slots);
    let current_height = window.frame().size.height;

    let page = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(
            NSPoint::new(0.0, current_height - CHROME_H - page_height),
            NSSize::new(WIDTH, page_height),
        ),
    );
    page.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
    content.addSubview(&page);
    let ui = build_reminders_page(mtm, target, &page);

    SLOT_PICKERS.with(|p| *p.borrow_mut() = ui.pickers);
    FIELDS.with(|holder| {
        if let Some(fields) = holder.borrow_mut().as_mut() {
            let old = std::mem::replace(&mut fields.page_reminders, page);
            old.removeFromSuperview();
            // The clicked button lives in it: keep it alive past this action.
            RETIRED_VIEWS.with(|r| r.borrow_mut().push(old));
            fields.goal_value = ui.goal_value;
            fields.goal_stepper = ui.goal_stepper;
            fields.stop_goal = ui.stop_goal;
        }
    });

    apply_tab(true);
    window.makeFirstResponder(None);
}

/// Throw the window away and build it again from the current config, in the
/// same place on screen (used when its structure depends on the data).
fn rebuild() {
    let old = WINDOW.with(|w| w.borrow_mut().take());
    FIELDS.with(|f| *f.borrow_mut() = None);
    SLOT_PICKERS.with(|p| p.borrow_mut().clear());
    let top_left = old.as_ref().map(|window| {
        let frame = window.frame();
        NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height)
    });
    if let Some(old) = old {
        old.orderOut(None);
        RETIRED.with(|r| r.borrow_mut().push(old));
    }
    show_at(top_left);
}
