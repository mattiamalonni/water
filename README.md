<div align="center">

<img src="docs/icon.png" width="128" alt="Water icon">

# Water

**A tiny menu bar app that gently reminds you to drink water.**<br>
Native on macOS and Windows, written in Rust. No network, no accounts, no tracking.

[![Release](https://img.shields.io/github/v/release/mattiamalonni/water?color=2f7de1&label=release)](https://github.com/mattiamalonni/water/releases/latest)
[![macOS](https://img.shields.io/badge/macOS-13%2B-2f7de1)](#install)
[![License: MIT](https://img.shields.io/badge/license-MIT-2f7de1)](LICENSE)
[![CI](https://github.com/mattiamalonni/water/actions/workflows/ci.yml/badge.svg)](https://github.com/mattiamalonni/water/actions/workflows/ci.yml)

[**Download**](https://github.com/mattiamalonni/water/releases/latest) · [Features](#features) · [Privacy](#privacy) · [Build](#build-from-source)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/reminders-dark.png">
  <img src="docs/screenshots/reminders-light.png" width="270" alt="Reminders tab: daily goal, quiet hours, skip rules">
</picture>
&nbsp;
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/history-dark.png">
  <img src="docs/screenshots/history-light.png" width="270" alt="History tab: stacked chart of glasses, snoozes and dismissals">
</picture>
&nbsp;
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/settings-dark.png">
  <img src="docs/screenshots/settings-light.png" width="270" alt="Settings tab: frequency, general options, notifications">
</picture>

</div>

## Features

**A reminder that respects you**

- Reminders at the interval you choose, with buttons right on the banner: *I drank*, *snooze*, *dismiss*.
- **Quiet hours**, as many as you need, per weekday, overnight ranges included.
- **Skips by itself** while you are away (screen locked or idle) or in a meeting (camera on, or a calendar event with other people), then sends a single reminder when you are back.
- **Pause** from the menu: 1 hour, 2 hours, until tomorrow, or until you resume.

**Your numbers, at a glance**

- A **daily goal** with a droplet that fills up as you drink, a streak, and a Sunday weekly summary.
- A **history** with a week / month / year stacked chart of glasses, snoozes and dismissals. Hover for the numbers, click a day to correct it.
- The menu bar shows the count, the progress (`5/8`) or just the droplet. Undo the last glass if you clicked too fast.

**Feels at home on a Mac**

- Plain AppKit, no webview: it launches instantly and sips resources.
- Light and dark mode, VoiceOver labels, an optional Dock icon.
- **11 languages**: English, Italian, French, German, Spanish, Portuguese, Dutch, Polish, Russian, Japanese, Simplified Chinese.

## Install

Water needs **macOS 13 or later** (Apple silicon).

1. Download `Water-<version>.dmg` from the [latest release](https://github.com/mattiamalonni/water/releases/latest).
2. Drag **Water** onto *Applications* and open it.
3. Allow notifications when macOS asks. If you missed it: *System Settings → Notifications → Water*.

> [!NOTE]
> The app is not notarized yet, so macOS asks for confirmation the first time: right-click **Water → Open**.

### Windows (preview)

Download `Water-<version>-windows-x64.exe` (installer, no administrator rights needed) or the `.zip` from the latest release. Water lives in the system tray (the icon may be tucked under the **^** arrow; click it to open the settings, right-click for the menu, and the tooltip shows today's count). The settings window is a native Windows 11 (WinUI 3) window with the same four tabs as on the Mac, and reminders are Windows notifications with the same three buttons. Everything ships in the installer, including the Windows App Runtime, so there is nothing else to install. Same history, goal, quiet hours, 11 languages and easter eggs; the "menu bar icon" and "Dock" options and calendar-based meeting detection are Mac-only. The installer is not signed, so SmartScreen asks for confirmation (*More info → Run anyway*).

## Privacy

Water has no network code at all. Your settings and history live in two small files on your computer (`config.json` and `history.sqlite`, in `~/Library/Application Support/water/` on a Mac and `%APPDATA%\\water\\` on Windows); *History → Erase all history* clears the history. The optional "skip during meetings" feature only checks whether a camera is running and whether a calendar event with other people is happening now. Details in [PRIVACY.md](PRIVACY.md).

## Build from source

```bash
./scripts/build-app-macos.sh      # Water.app, signed for your own Mac
./scripts/release-macos.sh        # also dist/Water-<version>.dmg, .zip and SHA256SUMS
cargo test --release        # unit tests
```

On Windows: `powershell -File scripts\release-windows.ps1` builds the installer and a zip into `dist\` (Rust with the MSVC toolchain; Inno Setup for the installer).

You need a recent Rust toolchain and the Xcode command line tools. Signing, notarization and the project layout are described in [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE) © mattiamalonni
