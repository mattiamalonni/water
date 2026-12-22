//! The settings banner (and the droplet on the About page), drawn in software.
//! The banner is three layers, so that animating it costs next to nothing: the
//! sky and waves (drawn once), the weather (small sprites the UI only moves
//! around) and, on top, the droplet with its costume (redrawn when it changes).
//! The shapes mirror the Mac version in `src/mac/festive.rs`.
//!//! Coordinates are in device-independent pixels with y pointing down; the
//! picture is rendered at the screen's scale. "Up" coordinates (`place`) follow
//! the Mac drawing code, where y grows upwards, so the two can be compared.

use crate::{
    icon,
    season::{self, Season, rnd},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::OnceLock,
    time::Instant,
};
use windows_reactor::EncodedImage;

/// Pixels per unit: the screen's scale, so nothing is drawn (or decoded) only
/// to be thrown away again by the downscaling.
fn scale() -> f32 {
    static SCALE: OnceLock<f32> = OnceLock::new();
    *SCALE.get_or_init(|| {
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() };
        (dpi as f32 / 96.0).clamp(1.0, 3.0)
    })
}

/// A length in units, in whole pixels.
fn pixels(units: usize) -> usize {
    (units as f32 * scale()).round() as usize
}
pub const BANNER_W: usize = 420;
pub const BANNER_H: usize = 170;
type P = (f32, f32);
type Rgb = [f32; 3];

const WHITE: Rgb = [1.0, 1.0, 1.0];

fn rgb(r: f32, g: f32, b: f32) -> Rgb {
    [r, g, b]
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Is the point inside the polygon (even-odd rule)?
fn inside(poly: &[P], x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let ((xi, yi), (xj, yj)) = (poly[i], poly[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<Rgb>,
    /// How opaque each pixel is: everything starts see-through.
    a: Vec<f32>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![[0.0; 3]; w * h],
            a: vec![0.0; w * h],
        }
    }

    /// Paint `color` over what is there.
    fn blend(&mut self, x: usize, y: usize, color: Rgb, alpha: f32) {
        if x < self.w && y < self.h && alpha > 0.0 {
            let i = y * self.w + x;
            let alpha = alpha.min(1.0);
            let total = alpha + self.a[i] * (1.0 - alpha);
            self.px[i] = mix(self.px[i], color, alpha / total);
            self.a[i] = total;
        }
    }

    fn to_png(&self) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(self.w * self.h * 4);
        for (&[r, g, b], &a) in self.px.iter().zip(&self.a) {
            rgba.extend_from_slice(&[
                (r * 255.0) as u8,
                (g * 255.0) as u8,
                (b * 255.0) as u8,
                (a * 255.0).round() as u8,
            ]);
        }
        png(self.w as u32, self.h as u32, &rgba)
    }
    /// Fill a polygon given in pixels, antialiased with 3×3 samples, optionally
    /// only inside another polygon.
    fn fill_in(&mut self, poly: &[P], clip: Option<&[P]>, color: Rgb, alpha: f32) {
        if poly.len() < 3 {
            return;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in poly {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        let (xa, xb) = (
            x0.floor().max(0.0) as usize,
            (x1.ceil() as usize + 1).min(self.w),
        );
        let (ya, yb) = (
            y0.floor().max(0.0) as usize,
            (y1.ceil() as usize + 1).min(self.h),
        );
        for y in ya..yb {
            for x in xa..xb {
                let mut hits = 0;
                for sy in 0..3 {
                    for sx in 0..3 {
                        let (px, py) = (
                            x as f32 + (sx as f32 + 0.5) / 3.0,
                            y as f32 + (sy as f32 + 0.5) / 3.0,
                        );
                        if inside(poly, px, py) && clip.is_none_or(|c| inside(c, px, py)) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    self.blend(x, y, color, alpha * hits as f32 / 9.0);
                }
            }
        }
    }

    fn fill(&mut self, poly: &[P], color: Rgb, alpha: f32) {
        self.fill_in(poly, None, color, alpha);
    }
}

// ---------- shapes (local coordinates, y up, like the Mac drawing code) ----------

/// Move/rotate/scale points built around the origin (y up, counter-clockwise
/// degrees) to `(x, y_down)` in units, then to pixels.
fn place(points: &[P], x: f32, y_down: f32, degrees: f32, sx: f32, sy: f32) -> Vec<P> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    points
        .iter()
        .map(|&(px, py)| {
            let (px, py) = (px * sx, py * sy);
            let (rx, ry) = (px * cos - py * sin, px * sin + py * cos);
            ((x + rx) * scale(), (y_down - ry) * scale())
        })
        .collect()
}

fn oval(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<P> {
    (0..28)
        .map(|i| {
            let a = i as f32 / 28.0 * std::f32::consts::TAU;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

fn bezier(p0: P, c1: P, c2: P, p1: P) -> Vec<P> {
    (1..=12)
        .map(|i| {
            let t = i as f32 / 12.0;
            let u = 1.0 - t;
            (
                u * u * u * p0.0
                    + 3.0 * u * u * t * c1.0
                    + 3.0 * u * t * t * c2.0
                    + t * t * t * p1.0,
                u * u * u * p0.1
                    + 3.0 * u * u * t * c1.1
                    + 3.0 * u * t * t * c2.1
                    + t * t * t * p1.1,
            )
        })
        .collect()
}

fn rect(l: f32, b: f32, r: f32, t: f32) -> Vec<P> {
    vec![(l, b), (r, b), (r, t), (l, t)]
}

/// Heart of height ~1, tip pointing down, centred on the origin.
fn heart() -> Vec<P> {
    (0..48)
        .map(|i| {
            let t = i as f32 / 48.0 * std::f32::consts::TAU;
            let x = 16.0 * t.sin().powi(3);
            let y =
                13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            (x / 32.0 * 1.15, (y + 4.0) / 29.0)
        })
        .collect()
}

fn sparkle() -> Vec<P> {
    vec![
        (0.0, 1.0),
        (0.2, 0.2),
        (1.0, 0.0),
        (0.2, -0.2),
        (0.0, -1.0),
        (-0.2, -0.2),
        (-1.0, 0.0),
        (-0.2, 0.2),
    ]
}

// ---------- the picture ----------

thread_local! {
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
    static PHASE: Cell<f64> = const { Cell::new(0.0) };
    /// WinUI pools decoded images by byte allocation, so handing out the same
    /// `EncodedImage` avoids re-decoding on every `view()`.
    static BACKGROUND: RefCell<Option<EncodedImage>> = const { RefCell::new(None) };
    static FOREGROUND: RefCell<Option<(u32, u32, Option<Season>, EncodedImage)>> =
        const { RefCell::new(None) };
    static SPRITES: RefCell<HashMap<Sprite, EncodedImage>> = RefCell::new(HashMap::new());
    static ABOUT_CACHE: RefCell<Option<(u64, u64, EncodedImage)>> = const { RefCell::new(None) };
    /// Coverage of the droplet outline, which never moves: built only once.
    static DROP_MASK: RefCell<Option<DropMask>> = const { RefCell::new(None) };
}

/// Advance the animation clock once per frame (a flurry makes it run faster).
///
/// This is driven by the weather's tick, never by `view()`: a view can be
/// rebuilt many times per frame (drag, hover, clicks).
pub fn advance() {
    let now = Instant::now();
    let dt = LAST
        .with(|l| l.replace(Some(now)))
        .map_or(0.0, |last| now.duration_since(last).as_secs_f64().min(0.1));
    PHASE.set(PHASE.get() + dt * (1.0 + 3.0 * season::flurry_level()));
}

/// Where the animation is; a fixed, pleasant moment when motion is reduced.
pub fn phase(animate: bool) -> f64 {
    if animate { PHASE.get() } else { 3.7 }
}

/// The sky and the soft waves, as a BMP: nothing in it ever moves.
fn background() -> Vec<u8> {
    let h = BANNER_H as f32;
    let mut c = Canvas::new(pixels(BANNER_W), pixels(BANNER_H));
    let (top, bottom) = (rgb(0.36, 0.67, 1.0), rgb(0.16, 0.37, 0.84));
    for y in 0..c.h {
        let row = mix(top, bottom, y as f32 / c.h as f32);
        for x in 0..c.w {
            c.blend(x, y, row, 1.0);
        }
    }
    for (k, (amp, lift, alpha, ph)) in [
        (4.0f32, 15.0f32, 0.09f32, 0.0f32),
        (3.0, 10.0, 0.09, 2.0),
        (2.5, 6.0, 0.12, 4.0),
    ]
    .into_iter()
    .enumerate()
    {
        for x in 0..c.w {
            let t = x as f32 / c.w as f32;
            let wave = (h - lift + amp * (t * 6.0 + ph + k as f32).sin()) * scale();
            for y in (wave.max(0.0) as usize)..c.h {
                c.blend(x, y, WHITE, alpha);
            }
        }
    }
    c.encode()
}

pub fn background_image() -> EncodedImage {
    BACKGROUND.with(|cache| {
        cache
            .borrow_mut()
            .get_or_insert_with(|| EncodedImage::new(background()))
            .clone()
    })
}

/// The droplet, centred and filled to today's progress, with whatever the date
/// and the secrets put on it: a see-through PNG the size of the banner.
fn foreground(glasses: u32, goal: u32, season: Option<Season>) -> Vec<u8> {
    let w = BANNER_W as f32;
    let mut c = Canvas::new(pixels(BANNER_W), pixels(BANNER_H));
    let size = 76.0;
    let (x0, y0) = (w / 2.0 - size / 2.0, 22.0);
    let outline: Vec<P> = icon::polygon()
        .iter()
        .map(|&(ux, uy)| {
            (
                (x0 + ux as f32 * size) * scale(),
                (y0 + (1.0 - uy as f32) * size) * scale(),
            )
        })
        .collect();
    let center = ((x0 + size / 2.0) * scale(), (y0 + size * 0.55) * scale());
    let inner: Vec<P> = outline
        .iter()
        .map(|&(x, y)| {
            (
                center.0 + (x - center.0) * 0.955,
                center.1 + (y - center.1) * 0.955,
            )
        })
        .collect();
    let progress = (glasses as f32 / goal.max(1) as f32).clamp(0.0, 1.0);
    let level = (y0 + size - size * (0.02 + 0.8 * progress)) * scale();
    // Faint glass, brighter water, and a rim. The outline itself never moves,
    // so its coverage is computed once and only re-composited here.
    DROP_MASK.with(|cache| {
        let mut cache = cache.borrow_mut();
        let mask = cache.get_or_insert_with(|| drop_mask(&inner, &outline));
        c.drop(mask, level);
    });

    if let Some(s) = season {
        accessory(&mut c, s, x0, y0, size);
    }
    cool(&mut c, x0, y0, size);
    c.to_png()
}

/// The droplet layer as an image, redrawn only when it would look different.
pub fn foreground_image(glasses: u32, goal: u32) -> EncodedImage {
    let season = season::season();
    // The sunglasses and their fountain move: draw those every time.
    if season::cool_time().is_some() {
        FOREGROUND.with(|cache| cache.borrow_mut().take());
        return EncodedImage::new(foreground(glasses, goal, season));
    }
    FOREGROUND.with(|cache| {
        if let Some((g, go, s, image)) = cache.borrow().as_ref() {
            if (*g, *go, *s) == (glasses, goal, season) {
                return image.clone();
            }
        }
        let image = EncodedImage::new(foreground(glasses, goal, season));
        *cache.borrow_mut() = Some((glasses, goal, season, image.clone()));
        image
    })
}
/// Coverage of the banner droplet, sampled once: its outline never moves.
///
/// Bits 0..9 hold the 3×3 hits of the inner polygon, bits 9..13 the 2×2 hits
/// of the rim. The water is a horizontal cut of the inner polygon, so its
/// coverage can be derived from those same bits at any level.
struct DropMask {
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
    bits: Vec<u16>,
}

fn drop_mask(inner: &[P], outer: &[P]) -> DropMask {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in inner.iter().chain(outer) {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    let (xa, xb) = (
        x0.floor().max(0.0) as usize,
        (x1.ceil() as usize + 1).min(pixels(BANNER_W)),
    );
    let (ya, yb) = (
        y0.floor().max(0.0) as usize,
        (y1.ceil() as usize + 1).min(pixels(BANNER_H)),
    );
    let mut bits = Vec::with_capacity((xb - xa) * (yb - ya));
    for y in ya..yb {
        for x in xa..xb {
            let mut hit = 0u16;
            for sy in 0..3 {
                for sx in 0..3 {
                    let (px, py) = (
                        x as f32 + (sx as f32 + 0.5) / 3.0,
                        y as f32 + (sy as f32 + 0.5) / 3.0,
                    );
                    if inside(inner, px, py) {
                        hit |= 1 << (sy * 3 + sx);
                    }
                }
            }
            for sy in 0..2 {
                for sx in 0..2 {
                    let (px, py) = (
                        x as f32 + 0.25 + 0.5 * sx as f32,
                        y as f32 + 0.25 + 0.5 * sy as f32,
                    );
                    if inside(outer, px, py) && !inside(inner, px, py) {
                        hit |= 1 << (9 + sy * 2 + sx);
                    }
                }
            }
            bits.push(hit);
        }
    }
    DropMask {
        x0: xa,
        y0: ya,
        w: xb - xa,
        h: yb - ya,
        bits,
    }
}

/// Pixels inside `outer` but not inside `inner`.
fn ring(c: &mut Canvas, outer: &[P], inner: &[P], alpha: f32) {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in outer {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    for y in (y0.floor() as usize)..(y1.ceil() as usize + 1).min(c.h) {
        for x in (x0.floor() as usize)..(x1.ceil() as usize + 1).min(c.w) {
            let mut hits = 0;
            for sy in 0..2 {
                for sx in 0..2 {
                    let (px, py) = (
                        x as f32 + 0.25 + 0.5 * sx as f32,
                        y as f32 + 0.25 + 0.5 * sy as f32,
                    );
                    if inside(outer, px, py) && !inside(inner, px, py) {
                        hits += 1;
                    }
                }
            }
            c.blend(x, y, WHITE, alpha * hits as f32 / 4.0);
        }
    }
}

impl Canvas {
    /// Composite the cached droplet coverage at `level` (pixels, y down).
    fn drop(&mut self, mask: &DropMask, level: f32) {
        for row in 0..mask.h {
            let y = mask.y0 + row;
            for col in 0..mask.w {
                let x = mask.x0 + col;
                let hit = mask.bits[row * mask.w + col];
                let glass = (hit & 0x1FF).count_ones();
                if glass > 0 {
                    self.blend(x, y, WHITE, 0.27 * glass as f32 / 9.0);
                    // A water sample counts only when its sub-pixel is below the level.
                    let mut water = 0;
                    for k in 0..9 {
                        let py = y as f32 + (k / 3) as f32 / 3.0 + 1.0 / 6.0;
                        if hit & (1 << k) != 0 && py >= level {
                            water += 1;
                        }
                    }
                    if water > 0 {
                        self.blend(x, y, WHITE, 0.62 * water as f32 / 9.0);
                    }
                }
                let rim = ((hit >> 9) & 0xF).count_ones();
                if rim > 0 {
                    self.blend(x, y, WHITE, 0.85 * rim as f32 / 4.0);
                }
            }
        }
    }

    /// 24-bit BMP, rows bottom-up, each padded to four bytes.
    fn encode(&self) -> Vec<u8> {
        let row_bytes = (self.w * 3).div_ceil(4) * 4;
        let data_len = row_bytes * self.h;
        let mut bmp = Vec::with_capacity(54 + data_len);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&((54 + data_len) as u32).to_le_bytes());
        bmp.extend_from_slice(&[0; 4]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(self.w as i32).to_le_bytes());
        bmp.extend_from_slice(&(self.h as i32).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&24u16.to_le_bytes());
        bmp.extend_from_slice(&[0; 4]);
        bmp.extend_from_slice(&(data_len as u32).to_le_bytes());
        bmp.extend_from_slice(&[0; 16]);
        for y in (0..self.h).rev() {
            for x in 0..self.w {
                let [r, g, b] = self.px[y * self.w + x];
                bmp.extend_from_slice(&[(b * 255.0) as u8, (g * 255.0) as u8, (r * 255.0) as u8]);
            }
            bmp.extend(std::iter::repeat_n(0, row_bytes - self.w * 3));
        }
        bmp
    }
}

// ---------- weather ----------

#[derive(Clone, Copy)]
enum Flow {
    Down,
    Up,
    Across,
}

fn weather_spec(season: Season) -> (u32, Flow, f64) {
    match season {
        Season::Christmas => (54, Flow::Down, 10.0),
        Season::NewYear => (46, Flow::Down, 28.0),
        Season::Valentine => (16, Flow::Up, 18.0),
        Season::StPatrick => (20, Flow::Down, 16.0),
        Season::WaterDay => (26, Flow::Up, 14.0),
        Season::Easter => (14, Flow::Down, 14.0),
        Season::Halloween => (6, Flow::Across, 30.0),
    }
}

const CONFETTI: [Rgb; 5] = [
    [1.0, 0.30, 0.40],
    [1.0, 0.80, 0.20],
    [0.30, 0.80, 0.50],
    [0.30, 0.60, 1.0],
    [0.80, 0.40, 1.0],
];
const PASTELS: [Rgb; 5] = [
    [1.0, 0.78, 0.86],
    [0.78, 0.90, 1.0],
    [1.0, 0.95, 0.70],
    [0.80, 1.0, 0.85],
    [0.90, 0.82, 1.0],
];

fn shamrock() -> Vec<Vec<P>> {
    let mut parts: Vec<Vec<P>> = (0..3)
        .map(|k| {
            let angle = 90.0 + 120.0 * k as f32;
            let (s, c) = angle.to_radians().sin_cos();
            let leaf = heart();
            let (sin, cos) = (angle - 90.0).to_radians().sin_cos();
            leaf.iter()
                .map(|&(x, y)| {
                    let (x, y) = (x * 0.62, y * 0.62);
                    (
                        x * cos - y * sin + 0.27 * c,
                        x * sin + y * cos + 0.27 * s + 0.1,
                    )
                })
                .collect()
        })
        .collect();
    parts.push(rect(-0.03, -0.5, 0.04, -0.1));
    parts
}

/// One picture of the weather. Whatever turns or flaps is a set of poses, as
/// the UI can move and resize an image but not rotate it. An image given a new
/// picture is blank for a frame, so a particle keeps all its poses loaded, one
/// over the other, and only shows a different one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sprite {
    Snow,
    Confetti { color: u8, angle: u8 },
    Heart { tint: u8, tilt: u8 },
    Shamrock { tint: u8, angle: u8 },
    Bubble,
    Sparkle,
    Egg { color: u8, tilt: u8 },
    Bat { flap: u8 },
}

const CONFETTI_ANGLES: u8 = 12;
const TINTS: u8 = 3;
const HEART_TILTS: u8 = 7;
const SHAMROCK_ANGLES: u8 = 12;
const EGG_TILTS: u8 = 7;
const BAT_FLAPS: u8 = 6;

/// The pose for `value` between `low` and `high`, out of `count`.
fn pose(value: f64, low: f64, high: f64, count: u8) -> u8 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    (t * f64::from(count - 1)).round() as u8
}

/// The value the pose stands for.
fn posed(pose: u8, low: f32, high: f32, count: u8) -> f32 {
    low + (high - low) * f32::from(pose) / f32::from(count - 1)
}

/// The pose of an angle that repeats every `turn` degrees.
fn turned(degrees: f64, turn: f64, count: u8) -> u8 {
    (degrees.rem_euclid(turn) / turn * f64::from(count)).round() as u8 % count
}

impl Sprite {
    /// The side, in units, of the square the picture is drawn in: room for
    /// its largest particle in any pose.
    fn side(self) -> f32 {
        match self {
            Sprite::Snow => 4.0,
            Sprite::Confetti { .. } => 11.0,
            Sprite::Heart { .. } => 27.0,
            Sprite::Shamrock { .. } => 32.0,
            Sprite::Bubble => 16.0,
            Sprite::Sparkle => 18.0,
            Sprite::Egg { .. } => 26.0,
            Sprite::Bat { .. } => 39.0,
        }
    }

    fn draw(self) -> Vec<u8> {
        let side = self.side();
        let n = pixels(side as usize);
        let mut c = Canvas::new(n, n);
        let mid = side / 2.0;
        match self {
            Sprite::Snow => {
                let r = 1.75 * scale();
                c.fill(&oval(mid * scale(), mid * scale(), r, r), WHITE, 1.0);
            }
            Sprite::Confetti { color, angle } => {
                let piece = rect(-0.5, -0.25, 0.5, 0.25);
                let spin = f32::from(angle) * 180.0 / f32::from(CONFETTI_ANGLES);
                c.fill(
                    &place(&piece, mid, mid, spin, 5.5 * 1.4, 5.0 * 1.4),
                    CONFETTI[usize::from(color)],
                    1.0,
                );
            }
            Sprite::Heart { tint, tilt } => {
                let tilt = posed(tilt, -18.0, 18.0, HEART_TILTS);
                c.fill(
                    &place(&heart(), mid, mid, tilt, 19.2, 19.2),
                    rgb(1.0, posed(tint, 0.50, 0.70, TINTS), 0.6),
                    1.0,
                );
            }
            Sprite::Shamrock { tint, angle } => {
                let spin = f32::from(angle) * 360.0 / f32::from(SHAMROCK_ANGLES);
                for part in shamrock() {
                    c.fill(
                        &place(&part, mid, mid, spin, 17.8, 17.8),
                        rgb(posed(tint, 0.28, 0.42, TINTS), 0.85, 0.45),
                        1.0,
                    );
                }
            }
            Sprite::Bubble => {
                let r = 7.0;
                let at = |x: f32, y: f32, r: f32| {
                    oval(x * scale(), y * scale(), r * scale(), r * scale())
                };
                c.fill(&at(mid, mid, r), WHITE, 0.14);
                ring(&mut c, &at(mid, mid, r), &at(mid, mid, r - 1.3), 0.55);
                c.fill(&at(mid - r * 0.35, mid - r * 0.35, r * 0.2), WHITE, 0.8);
            }
            Sprite::Sparkle => {
                c.fill(&place(&sparkle(), mid, mid, 0.0, 8.4, 8.4), WHITE, 1.0);
            }
            Sprite::Egg { color, tilt } => {
                let tilt = posed(tilt, -25.0, 25.0, EGG_TILTS);
                let s = 22.4;
                let egg = place(&oval(0.0, 0.0, 0.38, 0.5), mid, mid, tilt, s, s);
                c.fill(&egg, PASTELS[usize::from(color)], 0.95);
                let band = place(&rect(-1.0, -0.08, 1.0, 0.08), mid, mid, tilt, s, s);
                c.fill_in(&band, Some(&egg), WHITE, 0.7);
            }
            Sprite::Bat { flap } => {
                draw_bat(
                    &mut c,
                    mid,
                    mid,
                    0.0,
                    24.2,
                    posed(flap, 0.0, 1.0, BAT_FLAPS),
                );
            }
        }
        c.to_png()
    }

    /// The picture, drawn once and kept.
    pub fn image(self) -> EncodedImage {
        SPRITES.with(|cache| {
            cache
                .borrow_mut()
                .entry(self)
                .or_insert_with(|| EncodedImage::new(self.draw()))
                .clone()
        })
    }
}

impl Sprite {
    /// Every pose a particle showing this one can take, in a fixed order.
    pub fn poses(self) -> Vec<Sprite> {
        match self {
            Sprite::Snow | Sprite::Bubble | Sprite::Sparkle => vec![self],
            Sprite::Confetti { color, .. } => (0..CONFETTI_ANGLES)
                .map(|angle| Sprite::Confetti { color, angle })
                .collect(),
            Sprite::Heart { tint, .. } => (0..HEART_TILTS)
                .map(|tilt| Sprite::Heart { tint, tilt })
                .collect(),
            Sprite::Shamrock { tint, .. } => (0..SHAMROCK_ANGLES)
                .map(|angle| Sprite::Shamrock { tint, angle })
                .collect(),
            Sprite::Egg { color, .. } => (0..EGG_TILTS)
                .map(|tilt| Sprite::Egg { color, tilt })
                .collect(),
            Sprite::Bat { .. } => (0..BAT_FLAPS).map(|flap| Sprite::Bat { flap }).collect(),
        }
    }
}
/// A sprite on the banner: top-left corner, side and opacity, in units.
pub struct Particle {
    pub sprite: Sprite,
    pub x: f64,
    pub y: f64,
    pub side: f64,
    pub opacity: f64,
    /// Height relative to the side: confetti flips by flattening.
    pub squash: f64,
}

/// A particle centred on `(x, y)`, at `size` relative to the sprite's largest.
fn particle(sprite: Sprite, x: f64, y: f64, size: f64, opacity: f64) -> Particle {
    let side = f64::from(sprite.side()) * size;
    Particle {
        sprite,
        x: x - side / 2.0,
        y: y - side / 2.0,
        side,
        opacity: opacity.clamp(0.0, 1.0),
        squash: 1.0,
    }
}

/// Where the season's weather is at `phase`.
pub fn weather(season: Season, phase: f64) -> Vec<Particle> {
    let (w, h) = (BANNER_W as f64, BANNER_H as f64);
    let (base, flow, speed0) = weather_spec(season);
    let flurry = season::flurry_level();
    let count = base + (flurry * base as f64 * 0.7) as u32;
    let mut all = Vec::with_capacity(count as usize + 4);
    for i in 0..count {
        let size = 0.6 + rnd(i, 3) * 0.8;
        let speed = speed0 * (0.7 + 0.5 * size) + rnd(i, 2) * 6.0;
        let travel = phase * speed + rnd(i, 4) * (h + 24.0);
        let sway = (phase * 0.7 + i as f64).sin() * 5.0;
        let (x, y) = match flow {
            Flow::Down => (rnd(i, 1) * w + sway, -8.0 + travel % (h + 16.0)),
            Flow::Up => (rnd(i, 1) * w + sway, h + 8.0 - travel % (h + 16.0)),
            Flow::Across => (
                -30.0 + (phase * speed + rnd(i, 4) * (w + 60.0)) % (w + 60.0),
                h * (0.15 + 0.75 * rnd(i, 1)) + (phase * 1.5 + i as f64).sin() * 8.0,
            ),
        };
        let spin = phase * (40.0 + 60.0 * rnd(i, 6)) * if rnd(i, 7) > 0.5 { 1.0 } else { -1.0 };
        let alpha = 0.55 + 0.35 * rnd(i, 5);
        let tilt = (phase * 0.8 + i as f64).sin() * 18.0;
        let tint = pose(rnd(i, 8), 0.0, 1.0, TINTS);
        all.push(match season {
            Season::Christmas => {
                let r = (1.2 + size * 1.6) / 2.0;
                particle(Sprite::Snow, x, y, r / 1.75, 0.3 + 0.12 * size)
            }
            Season::NewYear => {
                let sprite = Sprite::Confetti {
                    color: (i % 5) as u8,
                    angle: turned(spin, 180.0, CONFETTI_ANGLES),
                };
                Particle {
                    squash: 0.4 + 0.6 * spin.to_radians().sin().abs(),
                    ..particle(sprite, x, y, size / 1.4, alpha)
                }
            }
            Season::Valentine => {
                let tilt = pose(tilt, -18.0, 18.0, HEART_TILTS);
                let s = 8.0 + 8.0 * size;
                particle(Sprite::Heart { tint, tilt }, x, y, s / 19.2, alpha)
            }
            Season::StPatrick => {
                let angle = turned(spin * 0.6, 360.0, SHAMROCK_ANGLES);
                let s = 8.0 + 7.0 * size;
                particle(Sprite::Shamrock { tint, angle }, x, y, s / 17.8, alpha)
            }
            Season::WaterDay => particle(Sprite::Bubble, x, y, (2.0 + size * 3.2) / 7.0, 1.0),
            Season::Easter => {
                let tilt = (phase * 0.9 + i as f64).sin() * 25.0;
                let sprite = Sprite::Egg {
                    color: (i % 5) as u8,
                    tilt: pose(tilt, -25.0, 25.0, EGG_TILTS),
                };
                particle(sprite, x, y, (14.0 + 6.0 * size) / 22.4, 1.0)
            }
            Season::Halloween => {
                let flap = 0.5 + 0.5 * (phase * 9.0 + i as f64 * 1.7).sin();
                let sprite = Sprite::Bat {
                    flap: pose(flap, 0.0, 1.0, BAT_FLAPS),
                };
                particle(sprite, x, y, (13.0 + 8.0 * size) / 24.2, 0.8)
            }
        });
    }
    // World Water Day: the droplet twinkles (positions as fractions of its box).
    if season == Season::WaterDay {
        let (size, x0, y0) = (76.0, w / 2.0 - 38.0, 22.0);
        for (k, (fx, fy, sz)) in [
            (-0.10, 0.80, 0.09),
            (1.08, 0.58, 0.11),
            (0.92, 1.00, 0.07),
            (0.05, 0.28, 0.06),
        ]
        .into_iter()
        .enumerate()
        {
            let twinkle = 0.55 + 0.45 * (phase * 3.0 + k as f64 * 1.7).sin();
            let r = sz * size * twinkle.max(0.3);
            all.insert(
                0,
                particle(
                    Sprite::Sparkle,
                    x0 + fx * size,
                    y0 + size - fy * size,
                    r / 8.4,
                    0.5 + 0.5 * twinkle,
                ),
            );
        }
    }
    all
}
// ---------- coming to rest ----------

/// After a while the weather stops, but not by freezing: each particle flies to
/// its place in a picture of the season. `k` goes from 0 (in flight, untouched)
/// to 1 (the picture is complete).
pub fn settle(season: Season, particles: &mut [Particle], k: f64) {
    if k <= 0.0 {
        return;
    }
    let twinkles = if season == Season::WaterDay { 4 } else { 0 };
    let slots = weather_spec(season).0 as usize;
    for (index, p) in particles.iter_mut().enumerate() {
        // The droplet's twinkles stay where they are.
        let Some(i) = index.checked_sub(twinkles) else {
            continue;
        };
        // A flurry's extra particles have no place in the picture: they leave.
        if i >= slots {
            p.opacity *= 1.0 - k.min(1.0);
            continue;
        }
        // Not all together: each one sets off in its own moment.
        let own = (k * 1.6 - f64::from(rnd(i as u32, 9)) * 0.6).clamp(0.0, 1.0);
        let e = own * own * (3.0 - 2.0 * own);
        let (x, y) = place_of(season, i, slots);
        let (from_x, from_y) = (p.x + p.side / 2.0, p.y + p.side / 2.0);
        let (side, opacity) = match p.sprite {
            Sprite::Snow => (f64::from(p.sprite.side()) * 1.4, 0.95),
            Sprite::Bubble => (p.side, 1.0),
            _ => (p.side, p.opacity.max(0.9)),
        };
        p.side += (side - p.side) * e;
        p.opacity += (opacity - p.opacity) * e;
        p.squash += (1.0 - p.squash) * e;
        // A swoop on the way, rather than a straight line.
        let swoop = (e * std::f64::consts::PI).sin() * 14.0;
        p.x = from_x + (x - from_x) * e - p.side / 2.0;
        p.y = from_y + (y - from_y) * e - swoop - p.side / 2.0;
        match &mut p.sprite {
            // Upright once they have landed.
            Sprite::Heart { tilt, .. } if own > 0.8 => {
                *tilt = pose(0.0, -18.0, 18.0, HEART_TILTS);
            }
            Sprite::Egg { tilt, .. } if own > 0.8 => {
                *tilt = pose(0.0, -25.0, 25.0, EGG_TILTS);
            }
            // Bats keep flapping on the way, and arrive with wings spread.
            Sprite::Bat { flap } if own > 0.0 => {
                let beat = 0.5 + 0.5 * (own * 8.0 * std::f64::consts::PI).cos();
                *flap = pose(beat, 0.0, 1.0, BAT_FLAPS);
            }
            _ => {}
        }
    }
}

/// The point a fraction `t` (0 to 1) of the way along a line through `points`.
fn along(points: &[(f64, f64)], t: f64) -> (f64, f64) {
    let length = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
    let total: f64 = points.windows(2).map(|s| length(s[0], s[1])).sum();
    let mut left = total * t.clamp(0.0, 1.0);
    for s in points.windows(2) {
        let l = length(s[0], s[1]);
        if left <= l && l > 0.0 {
            let f = left / l;
            return (
                s[0].0 + (s[1].0 - s[0].0) * f,
                s[0].1 + (s[1].1 - s[0].1) * f,
            );
        }
        left -= l;
    }
    points[points.len() - 1]
}

/// Where particle `i` of `n` rests (its centre, in banner units). The droplet
/// is in the middle, around (210, 62), and the caption below y = 115.
fn place_of(season: Season, i: usize, n: usize) -> (f64, f64) {
    use std::f64::consts::{PI, TAU};
    // Most pictures are two halves, one on each side of the droplet.
    let half = n.div_ceil(2);
    let (side, j, m) = if i < half {
        (-1.0, i, half)
    } else {
        (1.0, i - half, n - half)
    };
    let f = j as f64 / m.max(1) as f64;
    match season {
        // Two snowy fir trees.
        Season::Christmas => {
            const TREE: [(f64, f64); 16] = [
                (0.0, 14.0),
                (18.0, 42.0),
                (9.0, 42.0),
                (29.0, 70.0),
                (17.0, 70.0),
                (41.0, 100.0),
                (6.0, 100.0),
                (6.0, 114.0),
                (-6.0, 114.0),
                (-6.0, 100.0),
                (-41.0, 100.0),
                (-17.0, 70.0),
                (-29.0, 70.0),
                (-9.0, 42.0),
                (-18.0, 42.0),
                (0.0, 14.0),
            ];
            let (x, y) = along(&TREE, f);
            (210.0 + side * 115.0 + x, y)
        }
        // Two fireworks: an outer ring and an inner one.
        Season::NewYear => {
            let outer = m * 3 / 5;
            let (r, turn) = if j < outer {
                (48.0, j as f64 / outer as f64)
            } else {
                (25.0, (j - outer) as f64 / (m - outer) as f64 + 0.05)
            };
            let a = turn * TAU;
            (210.0 + side * 112.0 + r * a.cos(), 62.0 + r * a.sin())
        }
        // One big heart around the droplet.
        Season::Valentine => {
            let t = i as f64 / n as f64 * TAU;
            let x = 16.0 * t.sin().powi(3);
            let y =
                13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            (210.0 + x * 4.6, 58.0 - y * 3.4)
        }
        // A rainbow of shamrocks: two arcs.
        Season::StPatrick => {
            let outer = n * 3 / 5;
            let (rx, ry, turn) = if i < outer {
                (138.0, 96.0, i as f64 / (outer - 1) as f64)
            } else {
                (108.0, 74.0, (i - outer) as f64 / (n - outer - 1) as f64)
            };
            let a = PI * (1.0 - turn);
            (210.0 + rx * a.cos(), 108.0 - ry * a.sin())
        }
        // Ripples around the droplet.
        Season::WaterDay => {
            let inner = n * 2 / 5;
            let (rx, ry, turn) = if i < inner {
                (68.0, 20.0, i as f64 / inner as f64)
            } else {
                (132.0, 36.0, (i - inner) as f64 / (n - inner) as f64)
            };
            let a = turn * TAU;
            (210.0 + rx * a.cos(), 86.0 + ry * a.sin())
        }
        // Eggs hidden in a row on each side of the caption.
        Season::Easter => {
            let x = 18.0 + f * (m as f64 / (m as f64 - 1.0).max(1.0)) * 92.0;
            let y = if j % 2 == 0 { 138.0 } else { 130.0 };
            (210.0 + side * (210.0 - x), y)
        }
        // The bats line up in two formations.
        Season::Halloween => {
            let k = j as f64;
            (210.0 + side * (150.0 - k * 36.0), 34.0 + k * 22.0)
        }
    }
}

fn draw_bat(c: &mut Canvas, x: f32, y: f32, tilt: f32, s: f32, flap: f32) {
    let ink = rgb(0.07, 0.04, 0.16);
    let f = 0.4 + 0.6 * flap;
    let wing = |sign: f32| -> Vec<P> {
        [
            (0.08, 0.08),
            (0.34, 0.30 * f),
            (0.52, 0.28 * f),
            (0.72, 0.06 * f),
            (0.58, -0.06),
            (0.44, 0.0),
            (0.34, -0.12),
            (0.22, -0.02),
            (0.08, -0.10),
        ]
        .iter()
        .map(|&(px, py)| (sign * px, py))
        .collect()
    };
    for part in [
        oval(0.0, 0.0, 0.1, 0.17),
        wing(1.0),
        wing(-1.0),
        vec![(-0.08, 0.12), (-0.05, 0.28), (0.0, 0.16)],
        vec![(0.08, 0.12), (0.05, 0.28), (0.0, 0.16)],
    ] {
        c.fill(&place(&part, x, y, tilt, s, s), ink, 0.8);
    }
}

// ---------- what the droplet wears ----------

/// The season's costume on the droplet in the box `(x0, y0, size, size)`.
fn accessory(c: &mut Canvas, season: Season, x0: f32, y0: f32, size: f32) {
    let (w, h) = (size, size);
    // Heights are measured up from the bottom of the box, as on the Mac.
    let down = |up: f32| y0 + h - up;
    let (ax, ay) = (x0 + 0.5 * w, down(0.80 * h));
    let fill = |c: &mut Canvas, pts: Vec<P>, color: Rgb| c.fill(&pts, color, 1.0);
    match season {
        Season::Christmas => {
            let brim = {
                // A rounded bar: an oval is close enough at this size.
                oval(0.0, 0.0, 0.19 * w, 0.045 * h)
            };
            let mut cap = vec![(-0.17 * w, 0.03 * h)];
            cap.extend(bezier(
                (-0.17 * w, 0.03 * h),
                (-0.15 * w, 0.20 * h),
                (0.08 * w, 0.33 * h),
                (0.30 * w, 0.25 * h),
            ));
            cap.extend(bezier(
                (0.30 * w, 0.25 * h),
                (0.27 * w, 0.15 * h),
                (0.21 * w, 0.09 * h),
                (0.17 * w, 0.03 * h),
            ));
            fill(
                c,
                place(&cap, ax, ay, -9.0, 1.0, 1.0),
                rgb(0.86, 0.12, 0.17),
            );
            fill(c, place(&brim, ax, ay, -9.0, 1.0, 1.0), WHITE);
            fill(
                c,
                place(
                    &oval(0.30 * w, 0.25 * h, 0.065 * w, 0.065 * w),
                    ax,
                    ay,
                    -9.0,
                    1.0,
                    1.0,
                ),
                WHITE,
            );
        }
        Season::NewYear => {
            let cone = vec![(-0.16 * w, 0.0), (0.16 * w, 0.0), (0.04 * w, 0.40 * h)];
            let band = vec![
                (-0.16 * w, 0.0),
                (0.16 * w, 0.0),
                (0.145 * w, 0.06 * h),
                (-0.145 * w, 0.06 * h),
            ];
            let origin_y = down(0.80 * h - 0.02 * h);
            fill(
                c,
                place(&cone, ax, origin_y, 12.0, 1.0, 1.0),
                rgb(1.0, 0.78, 0.18),
            );
            fill(
                c,
                place(&band, ax, origin_y, 12.0, 1.0, 1.0),
                rgb(1.0, 0.35, 0.55),
            );
            for (dx, dy) in [(-0.03, 0.12), (0.03, 0.2), (-0.01, 0.28)] {
                fill(
                    c,
                    place(
                        &oval(dx * w, dy * h, 0.018 * w, 0.018 * w),
                        ax,
                        origin_y,
                        12.0,
                        1.0,
                        1.0,
                    ),
                    rgb(0.3, 0.6, 1.0),
                );
            }
            fill(
                c,
                place(
                    &sparkle(),
                    ax + 0.06 * w,
                    down(0.80 * h + 0.40 * h),
                    0.0,
                    0.10 * w,
                    0.10 * w,
                ),
                rgb(1.0, 0.95, 0.6),
            );
        }
        Season::Valentine => {
            fill(
                c,
                place(
                    &heart(),
                    x0 + 0.36 * w,
                    down(0.62 * h),
                    14.0,
                    0.2 * w,
                    0.2 * w,
                ),
                rgb(0.92, 0.18, 0.36),
            );
            fill(
                c,
                place(
                    &heart(),
                    x0 + 0.50 * w,
                    down(0.50 * h),
                    -12.0,
                    0.11 * w,
                    0.11 * w,
                ),
                rgb(1.0, 0.55, 0.7),
            );
            c.fill(
                &oval(
                    (x0 + 0.325 * w) * scale(),
                    down(0.655 * h) * scale(),
                    0.018 * w * scale(),
                    0.018 * w * scale(),
                ),
                WHITE,
                0.6,
            );
        }
        Season::StPatrick => {
            let oy = down(0.80 * h - 0.01 * h);
            let crown = vec![
                (-0.13 * w, 0.0),
                (0.13 * w, 0.0),
                (0.115 * w, 0.26 * h),
                (-0.115 * w, 0.26 * h),
            ];
            let band = vec![
                (-0.131 * w, 0.0),
                (0.131 * w, 0.0),
                (0.127 * w, 0.06 * h),
                (-0.127 * w, 0.06 * h),
            ];
            let buckle = vec![
                (-0.04 * w, 0.005 * h),
                (0.04 * w, 0.005 * h),
                (0.04 * w, 0.055 * h),
                (-0.04 * w, 0.055 * h),
            ];
            fill(
                c,
                place(&oval(0.0, 0.0, 0.22 * w, 0.045 * h), ax, oy, -8.0, 1.0, 1.0),
                rgb(0.08, 0.5, 0.25),
            );
            fill(
                c,
                place(&crown, ax, oy, -8.0, 1.0, 1.0),
                rgb(0.12, 0.62, 0.32),
            );
            fill(
                c,
                place(&band, ax, oy, -8.0, 1.0, 1.0),
                rgb(0.05, 0.12, 0.08),
            );
            fill(
                c,
                place(&buckle, ax, oy, -8.0, 1.0, 1.0),
                rgb(1.0, 0.8, 0.2),
            );
        }
        // Its twinkles move, so they are part of the weather.
        Season::WaterDay => {}
        Season::Easter => {
            for (dx, tilt) in [(-0.13f32, 14.0f32), (0.11, -8.0)] {
                let (ex, ey) = (ax + dx * w, down(0.80 * h + 0.17 * h));
                fill(
                    c,
                    place(&oval(0.0, 0.0, 0.075 * w, 0.21 * h), ex, ey, tilt, 1.0, 1.0),
                    rgb(0.97, 0.98, 1.0),
                );
                fill(
                    c,
                    place(&oval(0.0, 0.0, 0.035 * w, 0.15 * h), ex, ey, tilt, 1.0, 1.0),
                    rgb(1.0, 0.7, 0.8),
                );
            }
        }
        Season::Halloween => {
            let oy = down(0.80 * h - 0.01 * h);
            let mut cone = vec![(-0.15 * w, 0.0)];
            cone.extend(bezier(
                (-0.15 * w, 0.0),
                (-0.10 * w, 0.18 * h),
                (0.0, 0.32 * h),
                (0.14 * w, 0.40 * h),
            ));
            cone.extend(bezier(
                (0.14 * w, 0.40 * h),
                (0.10 * w, 0.30 * h),
                (0.14 * w, 0.12 * h),
                (0.15 * w, 0.0),
            ));
            let band = vec![
                (-0.152 * w, 0.0),
                (0.152 * w, 0.0),
                (0.138 * w, 0.065 * h),
                (-0.14 * w, 0.065 * h),
            ];
            let buckle = vec![
                (-0.035 * w, 0.01 * h),
                (0.035 * w, 0.01 * h),
                (0.035 * w, 0.055 * h),
                (-0.035 * w, 0.055 * h),
            ];
            fill(
                c,
                place(&oval(0.0, 0.0, 0.23 * w, 0.045 * h), ax, oy, -8.0, 1.0, 1.0),
                rgb(0.14, 0.07, 0.22),
            );
            fill(
                c,
                place(&cone, ax, oy, -8.0, 1.0, 1.0),
                rgb(0.14, 0.07, 0.22),
            );
            fill(c, place(&band, ax, oy, -8.0, 1.0, 1.0), rgb(1.0, 0.55, 0.1));
            fill(
                c,
                place(&buckle, ax, oy, -8.0, 1.0, 1.0),
                rgb(1.0, 0.85, 0.3),
            );
        }
    }
}

// ---------- the secret: sunglasses and a fountain ----------

fn cool(c: &mut Canvas, x0: f32, y0: f32, size: f32) {
    let Some(t) = season::cool_time() else { return };
    let t = t as f32;
    let (w, h) = (size, size);
    let (cx, tip) = (x0 + 0.5 * w, y0);

    for i in 0..26u32 {
        let life = 1.15f32;
        let local = (t * 1.1 + rnd(i, 1) as f32 * life) % life;
        let fade_in = (t / 0.4).min(1.0);
        let fade_out = ((season::COOL_SECONDS as f32 - t) / 0.6).clamp(0.0, 1.0);
        let vx = (rnd(i, 2) as f32 - 0.5) * 1.1 * w;
        let vy = (0.9 + rnd(i, 3) as f32 * 0.7) * h;
        let g = 2.0 * 1.25 * h;
        let (x, y) = (
            cx + vx * local,
            tip + 0.05 * h - (vy * local - 0.5 * g * local * local),
        );
        let r = 1.4 + 1.8 * rnd(i, 4) as f32;
        c.fill(
            &oval(x * scale(), y * scale(), r * scale(), r * 1.25 * scale()),
            WHITE,
            0.75 * fade_in * fade_out,
        );
    }

    let ease = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
    let secs = season::COOL_SECONDS as f32;
    let arrive = 1.0 - ease(t / 0.45);
    let leave = ease((t - (secs - 0.45)) / 0.45);
    let lift = (arrive + leave) * 0.9 * h;
    let bob = (t * 9.0).sin() * 0.012 * h;
    let gy = y0 + h - (0.36 * h) - lift - bob;
    let ink = rgb(0.05, 0.06, 0.12);
    for dx in [-0.16f32, 0.16] {
        let lens = place(
            &rect(-0.13 * w, -0.075 * h, 0.13 * w, 0.075 * h),
            cx + dx * w,
            gy,
            0.0,
            1.0,
            1.0,
        );
        c.fill(&lens, ink, 0.96);
        // A glint sweeping across.
        let sweep = (t * 0.9) % 1.0 * 1.4 - 0.2;
        let gx = -0.13 * w + sweep * 0.26 * w;
        let streak = place(
            &[
                (gx, -0.06 * h),
                (gx + 0.035 * w, -0.06 * h),
                (gx + 0.015 * w, 0.06 * h),
                (gx - 0.02 * w, 0.06 * h),
            ],
            cx + dx * w,
            gy,
            0.0,
            1.0,
            1.0,
        );
        c.fill_in(&streak, Some(&lens), WHITE, 0.5);
    }
    c.fill(
        &place(
            &rect(-0.04 * w, 0.012 * h, 0.04 * w, 0.035 * h),
            cx,
            gy,
            0.0,
            1.0,
            1.0,
        ),
        ink,
        0.96,
    );
}

// ---------- the droplet of the About page ----------

pub const ABOUT_SIZE: usize = 56;

/// The droplet alone, as a PNG with a transparent background, for the About
/// page. `(sx, sy)` squash it (the jelly secret), anchored at the bottom centre.
pub fn about_drop(sx: f32, sy: f32) -> Vec<u8> {
    let n = pixels(ABOUT_SIZE);
    let size = n as f32;
    let outline: Vec<P> = icon::polygon()
        .iter()
        .map(|&(ux, uy)| {
            let (x, y) = (ux as f32 * size, (1.0 - uy as f32) * size);
            (size / 2.0 + (x - size / 2.0) * sx, size - (size - y) * sy)
        })
        .collect();
    let (top, bottom) = ([0.36f32, 0.72, 1.0], [0.10f32, 0.34, 0.82]);
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        let color = mix(top, bottom, y as f32 / n as f32);
        for x in 0..n {
            let mut hits = 0;
            for sy in 0..3 {
                for sx in 0..3 {
                    if inside(
                        &outline,
                        x as f32 + (sx as f32 + 0.5) / 3.0,
                        y as f32 + (sy as f32 + 0.5) / 3.0,
                    ) {
                        hits += 1;
                    }
                }
            }
            rgba.extend_from_slice(&[
                (color[0] * 255.0) as u8,
                (color[1] * 255.0) as u8,
                (color[2] * 255.0) as u8,
                (hits * 255 / 9) as u8,
            ]);
        }
    }
    png(n as u32, n as u32, &rgba)
}

/// The About-page droplet, cached by its squash so the wobble renders once per
/// animation frame instead of once per view rebuild.
pub fn about_drop_image(sx: f32, sy: f32) -> EncodedImage {
    let key = (sx.to_bits() as u64, sy.to_bits() as u64);
    ABOUT_CACHE.with(|cache| {
        if let Some((x, y, image)) = cache.borrow().as_ref() {
            if (*x, *y) == key {
                return image.clone();
            }
        }
        let image = EncodedImage::new(about_drop(sx, sy));
        *cache.borrow_mut() = Some((key.0, key.1, image.clone()));
        image
    })
}

/// A PNG without compression (stored deflate blocks): big, but trivial.
fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &byte in data {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for row in rgba.chunks(w as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == blocks.len()));
        zlib.extend_from_slice(&(block.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&w.to_be_bytes());
    header.extend_from_slice(&h.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

// ---------- tests ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_drop_is_a_png() {
        let image = about_drop(1.0, 1.0);
        assert_eq!(&image[1..4], b"PNG");
        assert_eq!(&image[image.len() - 8..image.len() - 4], b"IEND");
    }

    #[test]
    fn background_is_a_bmp_of_the_banner_size() {
        let bmp = background();
        assert_eq!(&bmp[..2], b"BM");
        let width = i32::from_le_bytes(bmp[18..22].try_into().unwrap());
        let height = i32::from_le_bytes(bmp[22..26].try_into().unwrap());
        assert_eq!(
            (width, height),
            (pixels(BANNER_W) as i32, pixels(BANNER_H) as i32)
        );
    }

    #[test]
    fn foreground_is_shared_until_the_glasses_change() {
        let first = foreground_image(3, 8);
        assert_eq!(&first.as_bytes()[1..4], b"PNG");
        let again = foreground_image(3, 8);
        assert_eq!(first.as_bytes().as_ptr(), again.as_bytes().as_ptr());
        let more = foreground_image(4, 8);
        assert_ne!(first.as_bytes().as_ptr(), more.as_bytes().as_ptr());
    }

    #[test]
    fn at_rest_every_particle_has_a_place_on_the_banner() {
        use Season::*;
        for season in [
            Christmas, NewYear, Valentine, StPatrick, WaterDay, Easter, Halloween,
        ] {
            let mut particles = weather(season, 12.3);
            let poses: Vec<_> = particles.iter().map(|p| p.sprite.poses()).collect();
            settle(season, &mut particles, 1.0);
            for (p, poses) in particles.iter().zip(&poses) {
                let (x, y) = (p.x + p.side / 2.0, p.y + p.side / 2.0);
                assert!((0.0..=BANNER_W as f64).contains(&x), "{season:?} x={x}");
                assert!((0.0..=BANNER_H as f64).contains(&y), "{season:?} y={y}");
                assert!(poses.contains(&p.sprite), "{season:?} {:?}", p.sprite);
            }
        }
    }

    #[test]
    fn a_particle_only_ever_shows_one_of_its_own_poses() {
        for season in [
            Season::Christmas,
            Season::NewYear,
            Season::Valentine,
            Season::StPatrick,
            Season::WaterDay,
            Season::Easter,
            Season::Halloween,
        ] {
            let first: Vec<_> = weather(season, 0.0)
                .iter()
                .map(|p| p.sprite.poses())
                .collect();
            for step in 0..400 {
                for (p, poses) in weather(season, f64::from(step) * 0.173).iter().zip(&first) {
                    // The same images for the whole animation: none is reloaded.
                    assert_eq!(&p.sprite.poses(), poses);
                    assert!(poses.contains(&p.sprite), "{:?}", p.sprite);
                    assert!(p.side > 0.0 && p.side <= f64::from(p.sprite.side()) * 1.01);
                }
            }
        }
    }
}
