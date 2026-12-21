//! Build-time and shared artwork: the app icon, the dialog droplet, the
//! installer background and the README screenshots.

use super::*;

/// The shared droplet with the banner gradient, as an image (dialog icon).
pub(super) fn droplet_image(size: f64) -> Retained<NSImage> {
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
