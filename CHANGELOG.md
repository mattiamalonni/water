# Changelog

## 0.2.1

- A styled installer disk image: background with the droplet and an arrow, big icons laid out for drag-and-drop, the app's icon on the volume.
- README rewritten with screenshots (light and dark), plus `scripts/screenshots.sh` to regenerate them.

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
