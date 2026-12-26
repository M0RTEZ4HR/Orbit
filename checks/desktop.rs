//! Fake Desktop used only by the isolated restart integration tests.
#![windows_subsystem = "windows"]
use std::{
    ffi::c_void,
    fs, thread,
    time::{Duration, Instant},
};
#[repr(C)]
#[derive(Default)]
struct Message {
    hwnd: *mut c_void,
    id: u32,
    w: usize,
    l: isize,
    time: u32,
    x: i32,
    y: i32,
    private: u32,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: *mut c_void,
        menu: *mut c_void,
        instance: *mut c_void,
        data: *mut c_void,
    ) -> *mut c_void;
    fn PeekMessageW(msg: *mut Message, window: *mut c_void, min: u32, max: u32, remove: u32)
    -> i32;
    fn DispatchMessageW(msg: *const Message) -> isize;
}
fn main() {
    use std::ptr::{null, null_mut};
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap();
    let Ok(mode) = fs::read_to_string(dir.join("fixture-mode")) else {
        return;
    };
    let home = dir.join("codex/auth.json");
    let raw = fs::read_to_string(home).unwrap();
    let marker = if raw.contains("test-original") {
        "original"
    } else if raw.contains("test-target") {
        "target"
    } else {
        return;
    };
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            0x80000000,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    assert!(!window.is_null());
    fs::write(dir.join("seen"), format!("{} {marker}", std::process::id())).unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && !dir.join("finish").exists() {
        let mut msg = Message::default();
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, 1) } != 0 {
            if msg.id == 0x10 {
                fs::write(dir.join("close-requested"), "yes").unwrap();
                if mode == "respawn" && !dir.join("respawned").exists() {
                    fs::write(dir.join("respawned"), "yes").unwrap();
                    let _helper = std::process::Command::new(&exe).spawn().unwrap();
                }
                if mode == "tray" {
                    continue;
                }
                return;
            }
            unsafe {
                DispatchMessageW(&msg);
            }
        }
        thread::sleep(Duration::from_millis(20))
    }
}
