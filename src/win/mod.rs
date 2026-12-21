//! Windows implementation of the platform-facing parts of the app: the WinUI
//! app shell and settings window, software-drawn artwork, toasts, presence
//! detection and the login item. Same module names as `mac`, so the shared code
//! in `crate` doesn't need to know which system it is running on.

pub mod app;
pub mod autostart;
pub mod festive;
pub mod notify;
pub mod presence;
pub mod settings;
