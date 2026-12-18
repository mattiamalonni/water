# Water

A tiny native macOS menu bar app that reminds you to drink water. Written in Rust with plain AppKit — no webview, no network, no accounts. Everything stays on your Mac.

[Italiano](README.it.md)

## Features

- **Reminders** every few minutes, with quick actions on the banner: *I drank*, *snooze 5 min*, *dismiss*.
- **Quiet hours**: several time ranges, per weekday, overnight ranges supported.
- **Smart skipping**: hold reminders back while you are away (screen locked or idle) or in a meeting (camera on, or a calendar event with other people). One reminder arrives when you are back.
- **Pause** from the menu: 1 hour, 2 hours, until tomorrow, or until you resume.
- **Daily goal** with a filling droplet, a streak, optional "stop reminders once the goal is met" and a Sunday weekly summary.
- **History**: week / month / year stacked chart of glasses, snoozes and dismissals; hover for numbers, click a day to correct it.
- **Menu bar** icon with count, progress (`3/8`) or just the droplet; optional Dock icon.
- Undo the last glass, eleven languages (English, Italian, French, German, Spanish, Portuguese, Dutch, Polish, Russian, Japanese, Simplified Chinese), VoiceOver labels.

## Install

Requires **macOS 13 or later** (Apple silicon; see *Build* for Intel).

1. Download `Water-<version>.dmg` from the [releases page](https://github.com/mattiamalonni/water/releases).
2. Drag **Water** to *Applications* and open it.
3. Allow notifications when macOS asks. If you missed it: System Settings → Notifications → Water.

Builds that are not signed with a Developer ID are blocked by Gatekeeper the first time: right-click the app → *Open*.

## Build

```bash
./scripts/build-app.sh        # creates Water.app (ad-hoc signed, for your own Mac)
./scripts/release.sh          # also creates dist/Water-<version>.dmg, .zip and SHA256SUMS
cargo test --release          # unit tests
```

Signing and notarization for distribution are described at the top of `scripts/release.sh`. The binary is Apple silicon only unless you install the other Rust target (`rustup target add x86_64-apple-darwin`) and build both.

Handy self-checks (they only print to stderr):

- `WATER_SELFTEST=1 Water.app/Contents/MacOS/water` walks through pause, reminder outcomes, undo, away handling and the weekly summary.
- `WATER_CHECK=banner` shows a reminder every 20 s so you can press its buttons; `WATER_CHECK=presence` logs away / camera / meeting state.

## Layout

- `src/main.rs` — event loop, tray menu, timer, reminder logic.
- `src/settings.rs` — the native settings window (tabs, chart, dialogs).
- `src/history.rs` — pure statistics (periods, streak, weekly summary).
- `src/config.rs` — persistence, quiet hours, login item.
- `src/presence.rs` — away / camera / calendar detection.
- `src/notify.rs` — notifications and banner actions (UserNotifications).
- `src/i18n.rs` — all strings and the six translations.
- `src/icon.rs` — the single droplet shape used by the menu bar, UI and app icon.
- `src/instance.rs` — one copy at a time.

## Privacy and license

See [PRIVACY.md](PRIVACY.md). Released under the [MIT License](LICENSE).
