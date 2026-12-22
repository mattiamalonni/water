// Windows: give water.exe its icon and version info (Explorer, taskbar, the
// installer). Nothing to do on other platforms.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon-windows.ico");
    // The target, not the machine building: a cross-check must skip this too.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon-windows.ico");
        resource.set("ProductName", "Water");
        resource.set("FileDescription", "Water — a lightweight water reminder");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=could not embed the Windows icon: {err}");
        }
        // Ship the Windows App Runtime next to the exe so WinUI needs no install.
        windows_reactor_setup::as_self_contained();
    }
}
