//! The one droplet used everywhere: settings header, About page and menu bar
//! icon. The outline is defined once here, in a unit box (origin bottom-left,
//! y pointing up), and each place scales it into its own rectangle.
//!
//! Standard for all three: the shape fills the box top to bottom (the box is
//! square, the drop is ~0.78 wide), no outline-specific decoration, same
//! proportions. Colour is the only thing that varies by context.

use tray_icon::Icon;

pub(crate) type Point = (f64, f64);
/// Cubic Bézier segment: first control point, second control point, end point.
pub type Segment = (Point, Point, Point);

pub const START: Point = (0.5, 1.0);
pub const SEGMENTS: [Segment; 4] = [
    ((0.58, 0.82), (0.89, 0.58), (0.89, 0.33)),
    ((0.89, 0.13), (0.70, 0.00), (0.50, 0.00)),
    ((0.30, 0.00), (0.11, 0.13), (0.11, 0.33)),
    ((0.11, 0.58), (0.42, 0.82), START),
];

/// Menu bar canvas: 22pt at 2x. The drop takes 16pt of it, centred, which
/// leaves the margin macOS expects around status-item glyphs.
const CANVAS_PX: u32 = 44;
const DROP_PX: f64 = 32.0;
const SAMPLES: u32 = 4;

/// The outline flattened into a closed polygon, in unit coordinates.
pub(crate) fn polygon() -> Vec<Point> {
    let mut points = vec![START];
    let mut from = START;
    for &(c1, c2, to) in &SEGMENTS {
        const STEPS: u32 = 32;
        for i in 1..=STEPS {
            let t = i as f64 / STEPS as f64;
            let u = 1.0 - t;
            let x = u * u * u * from.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * to.0;
            let y = u * u * u * from.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * to.1;
            points.push((x, y));
        }
        from = to;
    }
    points
}

fn contains(polygon: &[Point], (px, py): Point) -> bool {
    let mut inside = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let (xi, yi) = polygon[i];
        let (xj, yj) = polygon[j];
        if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Black-and-alpha pixels of the menu bar icon, row by row.
fn raster() -> Vec<u8> {
    let polygon = polygon();
    let mut rgba = vec![0u8; (CANVAS_PX * CANVAS_PX * 4) as usize];
    let origin = (CANVAS_PX as f64 - DROP_PX) / 2.0;
    for y in 0..CANVAS_PX {
        for x in 0..CANVAS_PX {
            // Supersample for smooth edges.
            let mut hits = 0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = x as f64 + (sx as f64 + 0.5) / SAMPLES as f64;
                    // Image rows grow downwards; the shape's y grows upwards.
                    let py = y as f64 + (sy as f64 + 0.5) / SAMPLES as f64;
                    let unit = ((px - origin) / DROP_PX, 1.0 - (py - origin) / DROP_PX);
                    if contains(&polygon, unit) {
                        hits += 1;
                    }
                }
            }
            let alpha = (hits * 255 / (SAMPLES * SAMPLES)) as u8;
            rgba[((y * CANVAS_PX + x) * 4 + 3) as usize] = alpha;
        }
    }
    rgba
}

/// Menu bar icon: the shared droplet as a black-and-alpha template image, so
/// macOS tints it for light/dark mode.
pub fn droplet() -> Icon {
    Icon::from_rgba(raster(), CANVAS_PX, CANVAS_PX).expect("valid built-in icon")
}

/// The same droplet in colour, for trays that don't tint template images
/// (Windows).
#[cfg(not(target_os = "macos"))]
pub fn droplet_color() -> Icon {
    let mut rgba = raster();
    for px in rgba.chunks_exact_mut(4) {
        px[0] = 0x2f;
        px[1] = 0x8c;
        px[2] = 0xf0;
    }
    Icon::from_rgba(rgba, CANVAS_PX, CANVAS_PX).expect("valid built-in icon")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_bar_drop_is_centred_with_margin() {
        let rgba = raster();
        let alpha = |x: u32, y: u32| rgba[((y * CANVAS_PX + x) * 4 + 3) as usize];
        // Margin all around, ink in the middle.
        for edge in 0..4 {
            for i in 0..CANVAS_PX {
                assert_eq!(alpha(edge, i), 0);
                assert_eq!(alpha(CANVAS_PX - 1 - edge, i), 0);
                assert_eq!(alpha(i, edge), 0);
                assert_eq!(alpha(i, CANVAS_PX - 1 - edge), 0);
            }
        }
        assert_eq!(alpha(CANVAS_PX / 2, CANVAS_PX / 2 + 4), 255);
        // Left/right mirror.
        for y in 0..CANVAS_PX {
            for x in 0..CANVAS_PX / 2 {
                let (l, r) = (alpha(x, y) as i32, alpha(CANVAS_PX - 1 - x, y) as i32);
                assert!((l - r).abs() <= 8, "asymmetric at {x},{y}");
            }
        }
        // Print a preview with `cargo test -- --nocapture`.
        for y in 0..CANVAS_PX {
            let row: String = (0..CANVAS_PX)
                .map(|x| match alpha(x, y) {
                    0 => ' ',
                    1..=127 => '.',
                    _ => '#',
                })
                .collect();
            println!("{row}");
        }
    }
}
