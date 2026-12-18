//! Seasonal easter eggs for the settings window. On a few special dates the
//! banner gets its own weather (snow, confetti, hearts, shamrocks, bubbles,
//! eggs, bats) and the droplet wears something fitting (a Santa hat, a party
//! hat, a heart pin, a leprechaun hat, sparkles, bunny ears, a witch hat). A
//! click on the droplet makes the weather pick up for a moment.
//!
//! There is also one secret that has nothing to do with the calendar: see
//! `secret_click`.
//!
//! Everything is drawn with the same AppKit calls as the rest of the banner and
//! costs nothing outside the seasons. `WATER_FORCE_SEASON=<name>` shows one any
//! time (`christmas`, `newyear`, `valentine`, `stpatrick`, `waterday`, `easter`,
//! `halloween`; `1` = Christmas, `0` = none).

use crate::settings::rgb;
use objc2::rc::Retained;
use objc2_app_kit::{NSBezierPath, NSGraphicsContext};
use objc2_foundation::{NSAffineTransform, NSPoint, NSRect, NSSize};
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
    static LAST_FRAME: Cell<Option<Instant>> = const { Cell::new(None) };
    static PHASE: Cell<f64> = const { Cell::new(0.0) };
    static FLURRY: Cell<Option<Instant>> = const { Cell::new(None) };
    static COOL: Cell<Option<Instant>> = const { Cell::new(None) };
    static CLICKS: std::cell::RefCell<Vec<Instant>> = const { std::cell::RefCell::new(Vec::new()) };
}

const COOL_SECONDS: f64 = 5.0;
const JELLY_SECONDS: f64 = 1.8;

thread_local! {
    static JELLY: Cell<Option<Instant>> = const { Cell::new(None) };
    static JELLY_CLICKS: std::cell::RefCell<Vec<Instant>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The second secret: poke the droplet on the About page five times in a row,
/// fast. It wobbles like jelly and goes "blub". Returns true when found.
pub fn poke() -> bool {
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
        use objc2_app_kit::NSSound;
        use objc2_foundation::NSString;
        if let Some(sound) = NSSound::soundNamed(&NSString::from_str("Bottle")) {
            sound.play();
        }
    }
    found
}

/// While the jelly wobble is on: how much to squash the droplet, as
/// (horizontal, vertical) scales that never exceed 1, so it stays in its box.
pub fn jelly_scale() -> Option<(f64, f64)> {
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
fn cool_time() -> Option<f64> {
    COOL.with(|c| {
        let t = c.get()?.elapsed().as_secs_f64();
        (t < COOL_SECONDS).then_some(t)
    })
}

/// Anything in the banner that needs redrawing many times a second.
pub fn animating() -> bool {
    !reduced_motion() && (is_season() || cool_time().is_some())
}

/// The secret show: the droplet slides on a pair of sunglasses, bobs to the beat
/// and a fountain of drops shoots out of its tip. `drop` is the droplet's box.
pub fn draw_cool(drop: NSRect) {
    let Some(t) = cool_time() else { return };
    let (w, h) = (drop.size.width, drop.size.height);
    let (cx, tip) = (drop.origin.x + 0.5 * w, drop.origin.y + h);

    // Fountain: drops thrown up and out from the tip, falling back with gravity.
    for i in 0..26u32 {
        let life = 1.15;
        let local = (t * 1.1 + rnd(i, 1) * life) % life;
        let fade_in = (t / 0.4).min(1.0);
        let fade_out = ((COOL_SECONDS - t) / 0.6).clamp(0.0, 1.0);
        let vx = (rnd(i, 2) - 0.5) * 1.1 * w;
        let vy = (0.9 + rnd(i, 3) * 0.7) * h;
        let g = 2.0 * 1.25 * h;
        let (x, y) = (cx + vx * local, tip - 0.05 * h + vy * local - 0.5 * g * local * local);
        let r = 1.4 + 1.8 * rnd(i, 4);
        rgb(1.0, 1.0, 1.0, 0.75 * fade_in * fade_out).setFill();
        oval(x, y, r, r * 1.25).fill();
    }

    // Sunglasses: drop in from above, hang on the beat, lift off at the end.
    let ease = |x: f64| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
    let arrive = 1.0 - ease(t / 0.45);
    let leave = ease((t - (COOL_SECONDS - 0.45)) / 0.45);
    let lift = (arrive + leave) * 0.9 * h;
    let bob = (t * 9.0).sin() * 0.012 * h;
    let (gx, gy) = (cx, drop.origin.y + 0.36 * h + lift + bob);
    let lens = |dx: f64| {
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            NSRect::new(
                NSPoint::new(gx + dx * w - 0.13 * w, gy - 0.075 * h),
                NSSize::new(0.26 * w, 0.15 * h),
            ),
            0.06 * h,
            0.06 * h,
        )
    };
    let (left, right) = (lens(-0.16), lens(0.16));
    rgb(0.05, 0.06, 0.12, 0.96).setFill();
    left.fill();
    right.fill();
    let bridge = polygon(&[
        (gx - 0.04 * w, gy + 0.035 * h),
        (gx + 0.04 * w, gy + 0.035 * h),
        (gx + 0.04 * w, gy + 0.012 * h),
        (gx - 0.04 * w, gy + 0.012 * h),
    ]);
    bridge.fill();
    // A glint sweeping across both lenses.
    let sweep = ((t * 0.9) % 1.0) * 1.4 - 0.2;
    rgb(1.0, 1.0, 1.0, 0.5).setFill();
    for dx in [-0.16, 0.16] {
        let x = gx + dx * w - 0.13 * w + sweep * 0.26 * w;
        let streak = polygon(&[
            (x, gy - 0.06 * h),
            (x + 0.035 * w, gy - 0.06 * h),
            (x + 0.015 * w, gy + 0.06 * h),
            (x - 0.02 * w, gy + 0.06 * h),
        ]);
        NSGraphicsContext::saveGraphicsState_class();
        lens(dx - 0.0).addClip();
        streak.fill();
        NSGraphicsContext::restoreGraphicsState_class();
    }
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
pub fn reduced_motion() -> bool {
    use objc2_app_kit::NSWorkspace;
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Click on the droplet: the weather picks up for a moment.
pub fn flurry() {
    FLURRY.with(|f| f.set(Some(Instant::now())));
}

fn flurry_level() -> f64 {
    FLURRY.with(|f| match f.get() {
        Some(at) => (1.0 - at.elapsed().as_secs_f64() / 2.5).max(0.0),
        None => 0.0,
    })
}

/// Small deterministic pseudo-random number in 0..1.
fn rnd(i: u32, salt: u32) -> f64 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f64 / 65535.0
}

// ---------- little drawing helpers ----------

/// Move/rotate/scale a path that was built around the origin.
fn placed(path: &NSBezierPath, x: f64, y: f64, degrees: f64, sx: f64, sy: f64) {
    let t = NSAffineTransform::transform();
    t.translateXBy_yBy(x, y);
    t.rotateByDegrees(degrees);
    t.scaleXBy_yBy(sx, sy);
    path.transformUsingAffineTransform(&t);
}

fn oval(cx: f64, cy: f64, rx: f64, ry: f64) -> Retained<NSBezierPath> {
    NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
        NSPoint::new(cx - rx, cy - ry),
        NSSize::new(2.0 * rx, 2.0 * ry),
    ))
}

fn polygon(points: &[(f64, f64)]) -> Retained<NSBezierPath> {
    let path = NSBezierPath::bezierPath();
    path.moveToPoint(NSPoint::new(points[0].0, points[0].1));
    for &(x, y) in &points[1..] {
        path.lineToPoint(NSPoint::new(x, y));
    }
    path.closePath();
    path
}

/// Heart of height ~1, centred on the origin, tip pointing down.
fn heart() -> Retained<NSBezierPath> {
    let p = NSBezierPath::bezierPath();
    let pt = NSPoint::new;
    p.moveToPoint(pt(0.0, -0.5));
    p.curveToPoint_controlPoint1_controlPoint2(pt(-0.25, 0.45), pt(-0.6, -0.1), pt(-0.5, 0.45));
    p.curveToPoint_controlPoint1_controlPoint2(pt(0.0, 0.25), pt(-0.1, 0.45), pt(0.0, 0.35));
    p.curveToPoint_controlPoint1_controlPoint2(pt(0.25, 0.45), pt(0.0, 0.35), pt(0.1, 0.45));
    p.curveToPoint_controlPoint1_controlPoint2(pt(0.0, -0.5), pt(0.5, 0.45), pt(0.6, -0.1));
    p.closePath();
    p
}

/// Three-leaf clover of height ~1 with a short stem.
fn shamrock() -> Retained<NSBezierPath> {
    let clover = NSBezierPath::bezierPath();
    for k in 0..3 {
        let angle = 90.0 + 120.0 * k as f64;
        let leaf = heart();
        let (s, c) = angle.to_radians().sin_cos();
        // Each leaf's tip points at the centre.
        placed(&leaf, 0.27 * c, 0.27 * s + 0.1, angle - 90.0, 0.62, 0.62);
        clover.appendBezierPath(&leaf);
    }
    clover.appendBezierPath(&polygon(&[(-0.03, -0.1), (0.03, -0.1), (0.05, -0.5), (-0.02, -0.5)]));
    clover
}

/// Bat silhouette, wingspan ~1.4, `flap` 0..1 raises the wing tips.
fn bat(flap: f64) -> Retained<NSBezierPath> {
    let f = 0.4 + 0.6 * flap;
    let wing = |sign: f64| {
        let p = NSBezierPath::bezierPath();
        let pt = |x: f64, y: f64| NSPoint::new(sign * x, y);
        p.moveToPoint(pt(0.08, 0.08));
        p.curveToPoint_controlPoint1_controlPoint2(pt(0.72, 0.06 * f), pt(0.3, 0.34 * f), pt(0.5, 0.3 * f));
        p.curveToPoint_controlPoint1_controlPoint2(pt(0.5, -0.06), pt(0.62, 0.02), pt(0.58, -0.06));
        p.curveToPoint_controlPoint1_controlPoint2(pt(0.3, -0.2), pt(0.44, -0.14), pt(0.34, -0.12));
        p.curveToPoint_controlPoint1_controlPoint2(pt(0.08, -0.1), pt(0.2, -0.12), pt(0.12, -0.1));
        p.closePath();
        p
    };
    let body = oval(0.0, 0.0, 0.1, 0.17);
    body.appendBezierPath(&wing(1.0));
    body.appendBezierPath(&wing(-1.0));
    body.appendBezierPath(&polygon(&[(-0.08, 0.12), (-0.05, 0.28), (0.0, 0.16)]));
    body.appendBezierPath(&polygon(&[(0.08, 0.12), (0.05, 0.28), (0.0, 0.16)]));
    body
}

/// Four-pointed sparkle, radius 1.
fn sparkle() -> Retained<NSBezierPath> {
    polygon(&[
        (0.0, 1.0),
        (0.2, 0.2),
        (1.0, 0.0),
        (0.2, -0.2),
        (0.0, -1.0),
        (-0.2, -0.2),
        (-1.0, 0.0),
        (-0.2, 0.2),
    ])
}

// ---------- weather ----------

#[derive(Clone, Copy)]
enum Flow {
    Down,
    Up,
    Across,
}

struct Weather {
    count: u32,
    flow: Flow,
    /// Base speed in points per second, and how much bigger pieces add.
    speed: f64,
}

fn weather(season: Season) -> Weather {
    match season {
        Season::Christmas => Weather { count: 54, flow: Flow::Down, speed: 10.0 },
        Season::NewYear => Weather { count: 46, flow: Flow::Down, speed: 28.0 },
        Season::Valentine => Weather { count: 16, flow: Flow::Up, speed: 18.0 },
        Season::StPatrick => Weather { count: 20, flow: Flow::Down, speed: 16.0 },
        Season::WaterDay => Weather { count: 26, flow: Flow::Up, speed: 14.0 },
        Season::Easter => Weather { count: 14, flow: Flow::Down, speed: 14.0 },
        Season::Halloween => Weather { count: 6, flow: Flow::Across, speed: 30.0 },
    }
}

const CONFETTI: [(f64, f64, f64); 5] = [
    (1.0, 0.30, 0.40),
    (1.0, 0.80, 0.20),
    (0.30, 0.80, 0.50),
    (0.30, 0.60, 1.0),
    (0.80, 0.40, 1.0),
];
const PASTELS: [(f64, f64, f64); 5] = [
    (1.0, 0.78, 0.86),
    (0.78, 0.90, 1.0),
    (1.0, 0.95, 0.70),
    (0.80, 1.0, 0.85),
    (0.90, 0.82, 1.0),
];

/// The season's weather over `bounds`. `animate` false draws one still frame.
pub fn draw_weather(season: Season, bounds: NSRect, animate: bool) {
    let (w, h) = (bounds.size.width, bounds.size.height);
    // Advance the animation clock; a flurry makes it run faster. Integrating
    // the speed (instead of multiplying time) keeps the pieces from jumping.
    let phase = if animate {
        let now = Instant::now();
        let dt = LAST_FRAME
            .with(|l| l.replace(Some(now)))
            .map_or(0.0, |last| now.duration_since(last).as_secs_f64().min(0.1));
        PHASE.with(|p| {
            let next = p.get() + dt * (1.0 + 3.0 * flurry_level());
            p.set(next);
            next
        })
    } else {
        3.7
    };

    let spec = weather(season);
    let count = spec.count + (flurry_level() * spec.count as f64 * 0.7) as u32;
    for i in 0..count {
        let size = 0.6 + rnd(i, 3) * 0.8; // 0.6..1.4, bigger = closer
        let speed = spec.speed * (0.7 + 0.5 * size) + rnd(i, 2) * 6.0;
        let travel = phase * speed + rnd(i, 4) * (h + 24.0);
        let sway = (phase * 0.7 + i as f64).sin() * 5.0;
        let (x, y) = match spec.flow {
            Flow::Down => (rnd(i, 1) * w + sway, h + 8.0 - travel % (h + 16.0)),
            Flow::Up => (rnd(i, 1) * w + sway, -8.0 + travel % (h + 16.0)),
            Flow::Across => (
                -30.0 + (phase * speed + rnd(i, 4) * (w + 60.0)) % (w + 60.0),
                h * (0.15 + 0.75 * rnd(i, 1)) + (phase * 1.5 + i as f64).sin() * 8.0,
            ),
        };
        let spin = phase * (40.0 + 60.0 * rnd(i, 6)) * if rnd(i, 7) > 0.5 { 1.0 } else { -1.0 };
        let alpha = 0.55 + 0.35 * rnd(i, 5);

        match season {
            Season::Christmas => {
                let r = 1.2 + size * 1.6;
                rgb(1.0, 1.0, 1.0, 0.3 + 0.12 * size).setFill();
                oval(x, y, r / 2.0, r / 2.0).fill();
            }
            Season::NewYear => {
                let (r, g, b) = CONFETTI[(i % 5) as usize];
                let piece = polygon(&[(-0.5, -0.25), (0.5, -0.25), (0.5, 0.25), (-0.5, 0.25)]);
                // Tumbling: the rectangle's height pulses as it turns.
                placed(&piece, x, y, spin, 5.5 * size, (0.4 + 0.6 * (spin.to_radians().sin().abs())) * 5.0 * size);
                rgb(r, g, b, alpha).setFill();
                piece.fill();
            }
            Season::Valentine => {
                let piece = heart();
                placed(&piece, x, y, (phase * 0.8 + i as f64).sin() * 18.0, 8.0 + 8.0 * size, 8.0 + 8.0 * size);
                rgb(1.0, 0.45 + 0.3 * rnd(i, 8), 0.6, alpha).setFill();
                piece.fill();
            }
            Season::StPatrick => {
                let piece = shamrock();
                placed(&piece, x, y, spin * 0.6, 8.0 + 7.0 * size, 8.0 + 7.0 * size);
                rgb(0.25 + 0.2 * rnd(i, 8), 0.85, 0.45, alpha).setFill();
                piece.fill();
            }
            Season::WaterDay => {
                let r = 2.0 + size * 3.2;
                rgb(1.0, 1.0, 1.0, 0.14).setFill();
                oval(x, y, r, r).fill();
                rgb(1.0, 1.0, 1.0, 0.55).setStroke();
                let ring = oval(x, y, r, r);
                ring.setLineWidth(0.9);
                ring.stroke();
                rgb(1.0, 1.0, 1.0, 0.8).setFill();
                oval(x - r * 0.35, y + r * 0.35, r * 0.2, r * 0.2).fill();
            }
            Season::Easter => {
                let egg = oval(0.0, 0.0, 0.38, 0.5);
                placed(&egg, x, y, (phase * 0.9 + i as f64).sin() * 25.0, 14.0 + 6.0 * size, 14.0 + 6.0 * size);
                let (r, g, b) = PASTELS[(i % 5) as usize];
                rgb(r, g, b, 0.95).setFill();
                egg.fill();
                // A stripe across the middle, clipped to the egg.
                NSGraphicsContext::saveGraphicsState_class();
                egg.addClip();
                let band = polygon(&[(-1.0, -0.08), (1.0, -0.08), (1.0, 0.08), (-1.0, 0.08)]);
                placed(&band, x, y, (phase * 0.9 + i as f64).sin() * 25.0, 14.0 + 6.0 * size, 14.0 + 6.0 * size);
                rgb(1.0, 1.0, 1.0, 0.7).setFill();
                band.fill();
                NSGraphicsContext::restoreGraphicsState_class();
            }
            Season::Halloween => {
                let flap = 0.5 + 0.5 * (phase * 9.0 + i as f64 * 1.7).sin();
                let piece = bat(flap);
                placed(&piece, x, y, (phase * 1.5 + i as f64).sin() * 10.0, 13.0 + 8.0 * size, 13.0 + 8.0 * size);
                rgb(0.07, 0.04, 0.16, 0.8).setFill();
                piece.fill();
            }
        }
    }
}

// ---------- what the droplet wears ----------

/// The season's accessory on the droplet drawn in `drop` (its bounding box).
pub fn draw_accessory(season: Season, drop: NSRect) {
    let (w, h) = (drop.size.width, drop.size.height);
    // Most accessories sit on the narrow top of the drop, around this point.
    let (ax, ay) = (drop.origin.x + 0.5 * w, drop.origin.y + 0.80 * h);
    match season {
        Season::Christmas => {
            let brim = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                NSRect::new(NSPoint::new(-0.19 * w, -0.045 * h), NSSize::new(0.38 * w, 0.09 * h)),
                0.045 * h,
                0.045 * h,
            );
            let cap = NSBezierPath::bezierPath();
            cap.moveToPoint(NSPoint::new(-0.17 * w, 0.03 * h));
            cap.curveToPoint_controlPoint1_controlPoint2(
                NSPoint::new(0.30 * w, 0.25 * h),
                NSPoint::new(-0.15 * w, 0.20 * h),
                NSPoint::new(0.08 * w, 0.33 * h),
            );
            cap.curveToPoint_controlPoint1_controlPoint2(
                NSPoint::new(0.17 * w, 0.03 * h),
                NSPoint::new(0.27 * w, 0.15 * h),
                NSPoint::new(0.21 * w, 0.09 * h),
            );
            cap.closePath();
            let pompom = oval(0.30 * w, 0.25 * h, 0.065 * w, 0.065 * w);
            for path in [&cap, &brim, &pompom] {
                placed(path, ax, ay, -9.0, 1.0, 1.0);
            }
            rgb(0.86, 0.12, 0.17, 1.0).setFill();
            cap.fill();
            rgb(0.62, 0.05, 0.10, 0.35).setStroke();
            cap.setLineWidth(0.01 * w + 0.5);
            cap.stroke();
            rgb(1.0, 1.0, 1.0, 0.97).setFill();
            brim.fill();
            pompom.fill();
        }
        Season::NewYear => {
            // A gold party cone with a pink band and a star on top.
            let cone = polygon(&[(-0.16 * w, 0.0), (0.16 * w, 0.0), (0.04 * w, 0.40 * h)]);
            let band = polygon(&[(-0.16 * w, 0.0), (0.16 * w, 0.0), (0.145 * w, 0.06 * h), (-0.145 * w, 0.06 * h)]);
            let star = sparkle();
            placed(&cone, ax, ay - 0.02 * h, 12.0, 1.0, 1.0);
            placed(&band, ax, ay - 0.02 * h, 12.0, 1.0, 1.0);
            placed(&star, ax + 0.06 * w, ay + 0.40 * h, 0.0, 0.10 * w, 0.10 * w);
            rgb(1.0, 0.78, 0.18, 1.0).setFill();
            cone.fill();
            rgb(1.0, 0.35, 0.55, 1.0).setFill();
            band.fill();
            rgb(1.0, 0.95, 0.6, 1.0).setFill();
            star.fill();
            // Three dots on the cone.
            for (dx, dy) in [(-0.03, 0.12), (0.03, 0.2), (-0.01, 0.28)] {
                let dot = oval(dx * w, dy * h, 0.018 * w, 0.018 * w);
                placed(&dot, ax, ay - 0.02 * h, 12.0, 1.0, 1.0);
                rgb(0.3, 0.6, 1.0, 1.0).setFill();
                dot.fill();
            }
        }
        Season::Valentine => {
            // A heart pin on the upper left of the drop, and a smaller one.
            let big = heart();
            placed(&big, drop.origin.x + 0.36 * w, drop.origin.y + 0.62 * h, 14.0, 0.2 * w, 0.2 * w);
            rgb(0.92, 0.18, 0.36, 1.0).setFill();
            big.fill();
            let small = heart();
            placed(&small, drop.origin.x + 0.50 * w, drop.origin.y + 0.50 * h, -12.0, 0.11 * w, 0.11 * w);
            rgb(1.0, 0.55, 0.7, 1.0).setFill();
            small.fill();
            rgb(1.0, 1.0, 1.0, 0.6).setFill();
            oval(drop.origin.x + 0.325 * w, drop.origin.y + 0.655 * h, 0.018 * w, 0.018 * w).fill();
        }
        Season::StPatrick => {
            // A leprechaun's green top hat with a gold buckle.
            let crown = polygon(&[(-0.13 * w, 0.0), (0.13 * w, 0.0), (0.115 * w, 0.26 * h), (-0.115 * w, 0.26 * h)]);
            let band = polygon(&[(-0.131 * w, 0.0), (0.131 * w, 0.0), (0.127 * w, 0.06 * h), (-0.127 * w, 0.06 * h)]);
            let buckle = polygon(&[(-0.04 * w, 0.005 * h), (0.04 * w, 0.005 * h), (0.04 * w, 0.055 * h), (-0.04 * w, 0.055 * h)]);
            let brim = oval(0.0, 0.0, 0.22 * w, 0.045 * h);
            for path in [&crown, &band, &buckle, &brim] {
                placed(path, ax, ay - 0.01 * h, -8.0, 1.0, 1.0);
            }
            rgb(0.08, 0.5, 0.25, 1.0).setFill();
            brim.fill();
            rgb(0.12, 0.62, 0.32, 1.0).setFill();
            crown.fill();
            rgb(0.05, 0.12, 0.08, 1.0).setFill();
            band.fill();
            rgb(1.0, 0.8, 0.2, 1.0).setFill();
            buckle.fill();
        }
        Season::WaterDay => {
            // Sparkles around the drop, twinkling.
            let t = PHASE.with(|p| p.get());
            for (k, (fx, fy, size)) in [(-0.10, 0.80, 0.09), (1.08, 0.58, 0.11), (0.92, 1.00, 0.07), (0.05, 0.28, 0.06)].iter().enumerate() {
                let twinkle = 0.55 + 0.45 * (t * 3.0 + k as f64 * 1.7).sin();
                let star = sparkle();
                placed(&star, drop.origin.x + fx * w, drop.origin.y + fy * h, 0.0, size * w * twinkle.max(0.3), size * w * twinkle.max(0.3));
                rgb(1.0, 1.0, 1.0, 0.5 + 0.5 * twinkle).setFill();
                star.fill();
            }
        }
        Season::Easter => {
            // Bunny ears over the tip of the drop.
            for (dx, tilt) in [(-0.13, 14.0), (0.11, -8.0)] {
                let ear = oval(0.0, 0.0, 0.075 * w, 0.21 * h);
                let inner = oval(0.0, 0.0, 0.035 * w, 0.15 * h);
                placed(&ear, ax + dx * w, ay + 0.17 * h, tilt, 1.0, 1.0);
                placed(&inner, ax + dx * w, ay + 0.17 * h, tilt, 1.0, 1.0);
                rgb(0.97, 0.98, 1.0, 1.0).setFill();
                ear.fill();
                rgb(0.62, 0.72, 0.9, 0.8).setStroke();
                ear.setLineWidth(0.01 * w + 0.5);
                ear.stroke();
                rgb(1.0, 0.7, 0.8, 1.0).setFill();
                inner.fill();
            }
        }
        Season::Halloween => {
            // A witch hat: bent black cone, brim, orange band and a buckle.
            let cone = NSBezierPath::bezierPath();
            cone.moveToPoint(NSPoint::new(-0.15 * w, 0.0));
            cone.curveToPoint_controlPoint1_controlPoint2(
                NSPoint::new(0.14 * w, 0.40 * h),
                NSPoint::new(-0.10 * w, 0.18 * h),
                NSPoint::new(0.0, 0.32 * h),
            );
            cone.curveToPoint_controlPoint1_controlPoint2(
                NSPoint::new(0.15 * w, 0.0),
                NSPoint::new(0.10 * w, 0.30 * h),
                NSPoint::new(0.14 * w, 0.12 * h),
            );
            cone.closePath();
            let band = polygon(&[(-0.152 * w, 0.0), (0.152 * w, 0.0), (0.138 * w, 0.065 * h), (-0.14 * w, 0.065 * h)]);
            let buckle = polygon(&[(-0.035 * w, 0.01 * h), (0.035 * w, 0.01 * h), (0.035 * w, 0.055 * h), (-0.035 * w, 0.055 * h)]);
            let brim = oval(0.0, 0.0, 0.23 * w, 0.045 * h);
            for path in [&cone, &band, &buckle, &brim] {
                placed(path, ax, ay - 0.01 * h, -8.0, 1.0, 1.0);
            }
            rgb(0.14, 0.07, 0.22, 1.0).setFill();
            brim.fill();
            cone.fill();
            rgb(1.0, 0.55, 0.1, 1.0).setFill();
            band.fill();
            rgb(1.0, 0.85, 0.3, 1.0).setFill();
            buckle.fill();
        }
    }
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
