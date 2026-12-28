#![windows_subsystem = "windows"]
mod automation;
mod cli;
mod credential;
mod desktop;
mod engine;
mod floating;
mod model;
mod paint;
mod platform;
mod quota;
mod rotation;
mod sessions;
mod store;
mod strings;
mod telegram;
mod tray;
mod view;
mod window;
fn main() {
    let has = |arg: &str| std::env::args_os().any(|a| a == arg);
    if has("--self-test") {
        std::process::exit(if store::self_test().is_ok() { 0 } else { 1 });
    }
    if let Err(e) = window::run(has("--demo"), has("--hidden")) {
        let text = strings::status(engine::Notice::Failed(e), model::Locale::En);
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                platform::wide(text).as_ptr(),
                platform::wide("Orbit").as_ptr(),
                16,
            );
        }
        std::process::exit(1);
    }
}
