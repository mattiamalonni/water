//! Which special day it is, and the state of the secrets (shared by the Mac and
//! Windows drawing code): the season calendar, the click counters, the timers.
//! Nothing here draws.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use time::{Date, Month};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Season {
    Christmas,
    NewYear,
    Valentine,
    StPatrick,
    WaterDay,
    Easter,
    Halloween,
}

/// Easter Sunday of `year` (Gregorian calendar, "anonymous" algorithm).
pub fn easter_sunday(year: i32) -> Date {
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let (d, e) = (b / 4, b % 4);
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let (i, k) = (c / 4, c % 4);
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    Date::from_calendar_date(year, Month::try_from(month as u8).unwrap(), day as u8).unwrap()
}

/// Which season (if any) `date` falls in. More specific, shorter windows win
/// over the long ones.
pub fn season_for(date: Date) -> Option<Season> {
    let (m, d) = (date.month() as u8, date.day());
    let easter = easter_sunday(date.year());
    let days_from_easter = (date - easter).whole_days();
    if (m == 12 && d == 31) || (m == 1 && d == 1) {
        Some(Season::NewYear)
    } else if m == 2 && (10..=14).contains(&d) {
        Some(Season::Valentine)
    } else if m == 3 && (15..=17).contains(&d) {
        Some(Season::StPatrick)
    } else if m == 3 && (20..=22).contains(&d) {
        Some(Season::WaterDay) // World Water Day is March 22
    } else if (-9..=1).contains(&days_from_easter) {
        Some(Season::Easter) // the Friday before Palm Sunday to Easter Monday
    } else if (m == 10 && d >= 24) || (m == 11 && d == 1) {
        Some(Season::Halloween)
    } else if m == 12 || (m == 1 && d <= 6) {
        Some(Season::Christmas)
    } else {
        None
    }
}

thread_local! {
    static CURRENT: Cell<Option<(Instant, Option<Season>)>> = const { Cell::new(None) };
    static FLURRY: Cell<Option<Instant>> = const { Cell::new(None) };
    static COOL: Cell<Option<Instant>> = const { Cell::new(None) };
    static CLICKS: std::cell::RefCell<Vec<Instant>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub const COOL_SECONDS: f64 = 5.0;
const JELLY_SECONDS: f64 = 1.8;

thread_local! {
    static JELLY: Cell<Option<Instant>> = const { Cell::new(None) };
    static JELLY_CLICKS: std::cell::RefCell<Vec<Instant>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The second secret: poke the droplet on the About page five times in a row,
/// fast. It wobbles like jelly and goes "blub". Returns true when found.
pub fn poke_clicked() -> bool {
    if reduced_motion() {
        return false;
    }
    let now = Instant::now();
    let found = JELLY_CLICKS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|t| now.duration_since(*t) < Duration::from_millis(2500));
        c.push(now);
        if c.len() >= 5 {
            c.clear();
            true
        } else {
            false
        }
    });
    if found {
        JELLY.with(|j| j.set(Some(now)));
    }
    found
}

/// While the jelly wobble is on: how much to squash the droplet, as
/// (horizontal, vertical) scales that never exceed 1, so it stays in its box.
pub fn jelly_scale() -> Option<(f64, f64)> {
    // For screenshots: freeze the wobble at its squashiest.
    if std::env::var_os("WATER_FORCE_JELLY").is_some() {
        return Some((0.86, 1.0));
    }
    let t = JELLY.with(|j| j.get())?.elapsed().as_secs_f64();
    if t >= JELLY_SECONDS {
        return None;
    }
    let decay = (-2.6 * t).exp();
    let p = 0.5 + 0.5 * (t * 22.0).sin();
    Some((1.0 - 0.16 * p * decay, 1.0 - 0.16 * (1.0 - p) * decay))
}

/// The secret: ⌥-click the droplet in the banner three times in a row, quickly.
/// Plain clicks never count, so it can't happen by accident. Returns true when
/// the secret was just found.
pub fn secret_click(option_held: bool) -> bool {
    if !option_held || reduced_motion() {
        CLICKS.with(|c| c.borrow_mut().clear());
        return false;
    }
    let now = Instant::now();
    let found = CLICKS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|t| now.duration_since(*t) < Duration::from_millis(1500));
        c.push(now);
        if c.len() >= 3 {
            c.clear();
            true
        } else {
            false
        }
    });
    if found {
        COOL.with(|c| c.set(Some(now)));
    }
    found
}

/// Seconds since the secret was found, while its show is on.
pub fn cool_time() -> Option<f64> {
    // For screenshots: freeze the show at its most colourful moment.
    if std::env::var_os("WATER_FORCE_COOL").is_some() {
        return Some(1.2);
    }
    COOL.with(|c| {
        let t = c.get()?.elapsed().as_secs_f64();
        (t < COOL_SECONDS).then_some(t)
    })
}

fn forced() -> Option<Option<Season>> {
    match std::env::var("WATER_FORCE_SEASON").ok()?.as_str() {
        "1" | "christmas" => Some(Some(Season::Christmas)),
        "newyear" => Some(Some(Season::NewYear)),
        "valentine" => Some(Some(Season::Valentine)),
        "stpatrick" => Some(Some(Season::StPatrick)),
        "waterday" => Some(Some(Season::WaterDay)),
        "easter" => Some(Some(Season::Easter)),
        "halloween" => Some(Some(Season::Halloween)),
        "0" => Some(None),
        // A tour: every season in turn, five seconds each.
        "cycle" => {
            const ALL: [Season; 7] = [
                Season::Christmas,
                Season::NewYear,
                Season::Valentine,
                Season::StPatrick,
                Season::WaterDay,
                Season::Easter,
                Season::Halloween,
            ];
            thread_local!(static START: Instant = Instant::now());
            let n = START.with(|s| s.elapsed().as_secs() / 5) as usize;
            Some(Some(ALL[n % ALL.len()]))
        }
        _ => None,
    }
}

/// The season right now, if any.
pub fn season() -> Option<Season> {
    if let Some(forced) = forced() {
        return forced;
    }
    // Looking up the local date at every frame would be wasteful: once a minute.
    let now = Instant::now();
    if let Some((at, value)) = CURRENT.with(|c| c.get()) {
        if now.duration_since(at) < Duration::from_secs(60) {
            return value;
        }
    }
    let value = season_for(crate::history::today());
    CURRENT.with(|c| c.set(Some((now, value))));
    value
}

pub fn is_season() -> bool {
    season().is_some()
}
/// The user asked the system for less motion.
#[cfg(target_os = "macos")]
pub fn reduced_motion() -> bool {
    use objc2_app_kit::NSWorkspace;
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// The user asked the system for less motion (animations off in Settings).
#[cfg(windows)]
pub fn reduced_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut enabled = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    !enabled.as_bool()
}

/// Click on the droplet: the weather picks up for a moment.
pub fn flurry() {
    FLURRY.with(|f| f.set(Some(Instant::now())));
}

pub fn flurry_level() -> f64 {
    FLURRY.with(|f| match f.get() {
        Some(at) => (1.0 - at.elapsed().as_secs_f64() / 2.5).max(0.0),
        None => 0.0,
    })
}

/// Small deterministic pseudo-random number in 0..1.
pub fn rnd(i: u32, salt: u32) -> f64 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f64 / 65535.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(year: i32, month: u8, day: u8) -> Option<Season> {
        season_for(Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap())
    }

    #[test]
    fn easter_dates_are_right() {
        let sunday = |y: i32| easter_sunday(y).to_string();
        assert_eq!(sunday(2024), "2024-03-31");
        assert_eq!(sunday(2025), "2025-04-20");
        assert_eq!(sunday(2026), "2026-04-05");
        assert_eq!(sunday(2027), "2027-03-28");
    }

    #[test]
    fn christmas_runs_from_december_first_to_january_sixth() {
        assert_eq!(on(2026, 11, 30), None);
        assert_eq!(on(2026, 12, 1), Some(Season::Christmas));
        assert_eq!(on(2026, 12, 25), Some(Season::Christmas));
        assert_eq!(on(2027, 1, 6), Some(Season::Christmas));
        assert_eq!(on(2027, 1, 7), None);
    }

    #[test]
    fn short_seasons_win_over_long_ones() {
        assert_eq!(on(2026, 12, 31), Some(Season::NewYear));
        assert_eq!(on(2027, 1, 1), Some(Season::NewYear));
        assert_eq!(on(2027, 1, 2), Some(Season::Christmas));
        assert_eq!(on(2027, 2, 14), Some(Season::Valentine));
        assert_eq!(on(2027, 2, 15), None);
        assert_eq!(on(2027, 3, 17), Some(Season::StPatrick));
        assert_eq!(on(2026, 3, 22), Some(Season::WaterDay));
        assert_eq!(on(2026, 10, 24), Some(Season::Halloween));
        assert_eq!(on(2026, 11, 1), Some(Season::Halloween));
        assert_eq!(on(2026, 11, 2), None);
    }

    #[test]
    fn easter_window_spans_the_week_before_to_easter_monday() {
        // Easter 2026 is April 5.
        assert_eq!(on(2026, 3, 26), None);
        assert_eq!(on(2026, 3, 27), Some(Season::Easter));
        assert_eq!(on(2026, 4, 5), Some(Season::Easter));
        assert_eq!(on(2026, 4, 6), Some(Season::Easter));
        assert_eq!(on(2026, 4, 7), None);
    }
}
