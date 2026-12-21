//! macOS implementation of the platform-facing parts of the app: native
//! notifications, presence detection, the AppKit settings window and the
//! seasonal artwork. The rest of the app only knows the module names, so the
//! same `crate::notify` / `crate::settings` calls work on both systems.

pub mod app;
pub mod autostart;
pub mod festive;
pub mod notify;
pub mod presence;
pub mod settings;
