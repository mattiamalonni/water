# Changelog

## Unreleased

- Opening the app now always shows the settings; starting at login only brings the icon (macOS and Windows).
- macOS: the first-launch welcome is a card inside the settings window, as on Windows, instead of a separate dialog.

## 0.5.0

- Windows: a reminder that times out into the notification center is no longer counted as dismissed right away; its buttons still work, and older reminders are cleared when a new one arrives.
- Windows: the settings window is now its own process, so closing it gives its memory back to the system.
- Windows: less CPU with the settings open on a seasonal day (the weather is moved around instead of redrawn), and the animation holds still while the window is behind others.
- The history is read from disk only when it has changed (macOS and Windows).
- In a season, hovering the droplet says what is being celebrated (macOS and Windows).
- Windows: after ten seconds the seasonal weather gathers into a picture (fir trees, fireworks, a heart, a rainbow, ripples, hidden eggs, bats in formation) and rests there, using next to no CPU; a click on the banner sets it flying again.
- Windows: the history chart is no longer cut off on the right, and the window is tall enough for each tab (within the screen).
- Windows: notifications carry the Water icon; uninstalling also removes the login item.

## 0.4.0

- **Removed meeting detection.** The "skip during meetings" option (camera and calendar) is gone, along with the calendar permission and the EventKit dependency. Skipping while you are away (screen locked or idle) stays. An old `skip_in_meetings` entry in `config.json` is ignored.
- Fixed "pause until tomorrow" and the resume time shown around a daylight-saving change.
- The weekly summary now catches up if Water was closed or paused on Sunday evening, instead of being skipped.
- Reading or writing `config.json` or the history can no longer fail silently: the problem is logged and shown in the About page's diagnostics.
- Windows: launching Water a second time reliably brings up the running copy's settings, even while it is still starting.
- `config.json` records a `schema_version`, so future releases can migrate it explicitly.
- Lighter on the battery: the countdown no longer wakes up every second; it sleeps until something is due (at most a minute). The binary is also about 8% smaller.
- Source tree: `mac/` and `win/` now have the same files (`app`, `autostart`, `festive`, `notify`, `presence`, `settings`).
- Dev-only hooks (fake presence, forced seasons, guided checks) are no longer in the shipped binary; they live behind the `devtools` feature.

## 0.3.2

- **Windows.** Removed the remaining flicker from the animated settings banner: the next frame is decoded in a hidden image and then swapped in already decoded, so WinUI never shows a blank frame.

## 0.3.1

- **Windows.** Fixed the flickering banner, choppy window dragging and high CPU with the settings window open. The artwork now advances once per animation frame instead of on every view rebuild, its image is reused between frames so WinUI does not re-decode it, and the droplet's coverage is cached (a frame went from ~30 ms to ~2 ms). The rendered picture is unchanged.

## 0.3.0

- **Windows (preview).** A native WinUI 3 app: tray icon and menu, toast notifications with the same buttons, start at login, away/camera detection, and a settings window with the same four tabs, the seasonal banners and both secrets. The installer includes the Windows App Runtime. The menu bar icon style and the Dock option stay Mac-only. Installer and zip are built by CI.
- History now lives in a small SQLite file (`history.sqlite`) next to `config.json` instead of inside it. Existing history is imported automatically on first launch (the old config is kept as `config.json.before-db-<time>`).
- Each day remembers the goal in force that day, so changing the goal no longer rewrites past streaks or the weekly summary.
- Seasonal surprises in the settings banner: Christmas, New Year, Valentine's Day, St Patrick's Day, World Water Day, Easter and Halloween (falling pieces plus something fun on the droplet; click the droplet for more). Off with Reduce Motion.
- A secret, any day of the year. (Hint: Option and the droplet.) And another one on the About page, for the persistent.

## 0.2.1

- A styled installer disk image: background with the droplet and an arrow, big icons laid out for drag-and-drop, the app's icon on the volume.
- README rewritten with screenshots (light and dark), plus `scripts/screenshots-macos.sh` to regenerate them.

## 0.2.0

- Reminders tab: interval, quiet hours (per weekday, overnight ranges), skip when away and during meetings (camera / calendar).
- Pause from the menu bar for 1 hour, 2 hours, until tomorrow or until resumed.
- Daily goal, streak, optional "stop reminders once the goal is met" and a Sunday weekly summary.
- Notification quick actions (I drank / snooze / dismiss) and statistics for drank, snoozed and dismissed reminders.
- History tab: week / month / year stacked chart, hover details, click a day to correct it, erase all history.
- Undo the last glass, menu bar icon style, optional Dock icon.
- Languages: English, Italian, French, German, Spanish, Portuguese, Dutch, Polish, Russian, Japanese, Simplified Chinese (with proper plural forms and date formats). The language menu lists the Mac's language first, then the rest by name.
- First-launch welcome, a warning when notifications are off, diagnostics you can copy from the About tab.
- Login item now uses the system's `SMAppService` (the old LaunchAgent is removed automatically). Requires macOS 13.
- Safer config saving, one running copy at a time, new bundle identifier `com.mattiamalonni.water`.

## 0.1.0

- First version: menu bar reminder with counter, snooze and pause.
