//! Only one Water at a time. Two copies would each keep their own timer and
//! overwrite each other's settings, so a second launch hands over to the
//! first one (which opens its settings) and quits.

use crate::config::Config;
#[cfg(target_os = "macos")]
use block2::RcBlock;
#[cfg(target_os = "macos")]
use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSString};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    path::PathBuf,
    time::Duration,
};

#[cfg(target_os = "macos")]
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
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .ok()?;
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => {
            ask_running_copy_to_show_settings();
            // Give the notification a moment to leave this process.
            std::thread::sleep(Duration::from_millis(200));
            None
        }
        _ => Some(file),
    }
}

#[cfg(target_os = "macos")]
fn ask_running_copy_to_show_settings() {
    unsafe {
        NSDistributedNotificationCenter::defaultCenter()
            .postNotificationName_object(&NSString::from_str(SHOW_SETTINGS), None);
    }
}

/// In the running copy: open the settings when another launch asks for it.
#[cfg(target_os = "macos")]
pub fn listen() {
    use std::ptr::NonNull;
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

/// Windows has no distributed notifications: the running copy listens on a
/// loopback UDP port and a second launch pings it.
#[cfg(windows)]
const PORT: u16 = 47_911;

/// What one Water can ask the running one: the wire word and the menu action.
#[cfg(windows)]
const REQUESTS: [(&str, &str); 4] = [
    ("show-settings", "settings"),
    // From the settings window, which is a process of its own.
    ("reload", "reload"),
    ("history-erased", "history-erased"),
    ("test-notification", "test-notification"),
];

#[cfg(windows)]
fn ask_running_copy_to_show_settings() {
    send("show-settings");
}

/// Hand a request to the running tray process.
#[cfg(windows)]
pub fn send(request: &str) {
    // The running copy may not be listening yet (it is still starting up):
    // ping until it acknowledges, for about two seconds.
    let Ok(socket) = std::net::UdpSocket::bind(("127.0.0.1", 0)) else {
        return;
    };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));
    let mut ack = [0u8; 8];
    for _ in 0..8 {
        if socket
            .send_to(request.as_bytes(), ("127.0.0.1", PORT))
            .is_err()
        {
            return;
        }
        if socket.recv_from(&mut ack).is_ok() {
            return;
        }
    }
}

/// In the running copy: open the settings when another launch asks for it.
#[cfg(windows)]
pub fn listen() {
    let Ok(socket) = std::net::UdpSocket::bind(("127.0.0.1", PORT)) else {
        return;
    };
    std::thread::spawn(move || {
        let mut buf = [0u8; 32];
        while let Ok((n, from)) = socket.recv_from(&mut buf) {
            let request = REQUESTS
                .iter()
                .find(|(word, _)| word.as_bytes() == &buf[..n]);
            if let Some((_, action)) = request {
                let _ = socket.send_to(b"ok", from);
                crate::menu_action(action);
            }
        }
    });
}
