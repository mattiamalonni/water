# Contributing

Thanks for looking! Water is a small native macOS and Windows app (Rust). Before opening a pull request:

1. `cargo fmt --check` must pass (run `cargo fmt` to apply it).
2. `cargo test --release` must pass.
3. `./scripts/build-app-macos.sh` builds `Water.app`; run it and look at what you changed. UI changes should be checked in more than one language (the strings live in `src/i18n.rs`; every language must define every field, a test enforces it).
4. Keep the UI on the existing grid (card padding 16, row height 40, 12 between cards) and use the single droplet from `src/icon.rs` for any artwork.
5. New user-visible text goes into all languages.

## Project layout

| File | What it does |
| --- | --- |
| `src/main.rs` | Event loop, tray menu, timer, reminder logic |
| `src/history.rs` | Pure statistics: periods, streak, weekly summary |
| `src/config.rs` | Settings (JSON), quiet hours, login item |
| `src/store.rs` | The history: one SQLite row per day (`history.sqlite`), imported once from the old `config.json` maps |
| `src/i18n.rs` | All strings, plural rules and date patterns for the 11 languages |
| `src/icon.rs` | The one droplet shape used by the menu bar, the UI and the app icon |
| `src/instance.rs` | One running copy at a time |
| `src/season.rs` | The season calendar and the secrets' state, shared by both platforms |
| `src/mac/` | The macOS implementation: settings window (tabs, chart, dialogs, build-time renderers for app icon, installer background, README screenshots), away detection, notifications and banner actions (UserNotifications), seasonal easter eggs for the settings banner (`festive.rs`; set `WATER_FORCE_SEASON` to a season name, e.g. `easter`, to see one any time — the names are at the top of the file) |
| `src/win/` | The Windows implementation: app shell and settings window (WinUI 3 through `windows-reactor`), in two processes (the tray one, and `water.exe --settings`, which share `config.json` and the history), the banner drawn in software (`festive.rs`), toasts, presence and the login item; same module names as `src/mac/`, re-exported at the root of `main.rs`. There is no way to run the Windows UI on a Mac: CI builds and packages it on a Windows runner |

## Scripts

- `scripts/build-app-macos.sh` — `Water.app` (ad-hoc signed, for your own Mac). Renders the app icon from the code.
- `scripts/release-macos.sh` — also the styled `dist/Water-<version>.dmg` (background drawn by the app, laid out by `scripts/dmg-settings-macos.py`), a zip and `SHA256SUMS`.
- `scripts/screenshots-macos.sh` — regenerates `docs/` (README pictures and icon) from a throw-away demo config; your own data is never used.
- `scripts/screenshots-windows.ps1` — the same for the Windows pictures (`docs/screenshots/windows-*.png`); run at 100% scaling.
- `scripts/readme-tide.ps1` — rebuilds the README animation (`docs/tide-*.svg`) from both sets of pictures: run it after either script.
- `scripts/release-windows.ps1` — Windows installer (from `scripts/installer-windows.iss`) and portable zip.
- `assets/icon-windows.ico` — icon embedded in `water.exe` and used by the installer.

### Signing and notarization

Unsigned by default. To distribute to other people:

```bash
SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
NOTARY_PROFILE=water-notary \
./scripts/release-macos.sh
```

`NOTARY_PROFILE` is a keychain profile created once with `xcrun notarytool store-credentials water-notary --apple-id <id> --team-id <TEAMID>`. Pushing a tag like `v0.2.0` also builds a draft GitHub release (unsigned) through `.github/workflows/release.yml`.

### Self-checks

They only print to stderr:

- `WATER_SELFTEST=1 Water.app/Contents/MacOS/water` walks through pause, reminder outcomes, undo, away handling and the weekly summary.
- `WATER_CHECK=banner` shows a reminder every 20 s so you can press its buttons; `WATER_CHECK=presence` logs away state.

The binary is Apple silicon only unless you install the other Rust target (`rustup target add x86_64-apple-darwin`) and build both.
