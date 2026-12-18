# Contributing

Thanks for looking! Water is a small native macOS app (Rust + AppKit). Before opening a pull request:

1. `cargo test --release` must pass.
2. `./scripts/build-app.sh` builds `Water.app`; run it and look at what you changed. UI changes should be checked in more than one language (the strings live in `src/i18n.rs`; every language must define every field, a test enforces it).
3. Keep the UI on the existing grid (card padding 16, row height 40, 12 between cards) and use the single droplet from `src/icon.rs` for any artwork.
4. New user-visible text goes into all languages.

Handy self-checks are listed in the README (`WATER_SELFTEST`, `WATER_CHECK`).
