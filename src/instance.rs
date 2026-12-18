//! Only one Water at a time. Two copies would each keep their own timer and
//! overwrite each other's settings, so a second launch hands over to the
//! first one (which opens its settings) and quits.

use crate::config::Config;
use block2::RcBlock;
use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSString};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    path::PathBuf,
    ptr::NonNull,
    time::Duration,
};

const SHOW_SETTINGS: &str = "com.mattiamalonni.water.show-settings";

fn lock_path() -> PathBuf {
    Config::path().with_file_name("instance.lock")
}

/// Take the process-wide lock. `None` means another Water is already running
/// (and has been asked to show its settings); the caller should exit. The
/// returned file must stay alive for as long as the app runs.
pub fn acquire() -> Option<File> {
    let path = lock_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // If the lock file can't even be opened, don't refuse to start.
    let file = OpenOptions::new().create(true).write(true).truncate(false).open(path).ok()?;
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => {
            unsafe {
                NSDistributedNotificationCenter::defaultCenter()
                    .postNotificationName_object(&NSString::from_str(SHOW_SETTINGS), None);
            }
            // Give the notification a moment to leave this process.
            std::thread::sleep(Duration::from_millis(200));
            None
        }
        _ => Some(file),
    }
}

/// In the running copy: open the settings when another launch asks for it.
pub fn listen() {
    let show = RcBlock::new(|_: NonNull<NSNotification>| crate::menu_action("settings"));
    let observer = unsafe {
        NSDistributedNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(&NSString::from_str(SHOW_SETTINGS)),
            None,
            None,
            &show,
        )
    };
    // Observing for the whole life of the process.
    std::mem::forget(observer);
}
