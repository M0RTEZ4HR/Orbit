use crate::{
    model::*,
    paint::{Canvas, Face, MID, Palette, Rect},
    platform::wide,
    view::State,
};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    System::Registry::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub const TRAY: u32 = WM_APP + 12;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn startup(set: Option<bool>) -> Result<bool> {
    let run = wide(RUN);
    let key = wide("CodexOrbit");
    unsafe {
        let rc = match set {
            Some(true) => {
                let data = wide(format!(
                    "\"{}\" --hidden",
                    std::env::current_exe()?.display()
                ));
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    run.as_ptr(),
                    key.as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    (2 * data.len()) as u32,
                )
            }
            Some(false) => RegDeleteKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), key.as_ptr()),
            None => {
                let mut len = 0;
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    run.as_ptr(),
                    key.as_ptr(),
                    RRF_RT_REG_SZ,
                    null_mut(),
                    null_mut(),
                    &mut len,
                )
            }
        };
        if rc == 0 {
            Ok(set.unwrap_or(true))
        } else if rc == ERROR_FILE_NOT_FOUND {
            Ok(false)
        } else {
            Err(Error::Storage)
        }
    }
}
fn put(dst: &mut [u16], s: &str) {
    let n = dst.len() - 1;
    for (a, b) in dst.iter_mut().take(n).zip(s.encode_utf16()) {
        *a = b
    }
}

pub struct Tray {
    pub window: HWND,
    base: HICON,
    icon: HICON,
    registered: bool,
    low: Option<(u64, u8)>,
}
impl Tray {
    pub fn new(window: HWND, base: HICON) -> Self {
        Self {
            window,
            base,
            icon: null_mut(),
            registered: false,
            low: None,
        }
    }
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uCallbackMessage: TRAY,
            ..Default::default()
        }
    }
    pub fn update(&mut self, state: &State, recreated: bool) {
        let mut data = self.data();
        if recreated {
            self.registered = false;
        }
        data.uFlags = NIF_MESSAGE | NIF_TIP | NIF_ICON;
        let p = state.prefs;
        let value = state.indicator(now());
        let mut icon = null_mut();
        let mut tip = if state.demo {
            state
                .t("Orbit · Demo", "اوربیت · نمایش", "أوربت · عرض تجريبي")
                .to_string()
        } else {
            "Orbit".into()
        };
        if let Some((id, n)) = value {
            tip += &format!("  ·  {}  {n}%", state.provider.name());
            if let Ok(canvas) = Canvas::new(64, 64, 2.) {
                let colors = Palette::choose(p.theme);
                canvas.clear(0);
                canvas.rect(Rect(0, 0, 32, 32), 8, colors.raised);
                canvas.text(
                    Rect(-1, -1, 34, 33),
                    &n.to_string(),
                    Face::Strong,
                    if n == 100 { 16 } else { 22 },
                    if n <= p.low { colors.warm } else { colors.mint },
                    MID,
                );
                icon = canvas.icon();
            }
            if n <= p.low && p.low > 0 && !state.demo {
                if self.low != Some((id, p.low)) {
                    self.low = Some((id, p.low));
                    data.uFlags |= NIF_INFO;
                    data.dwInfoFlags = NIIF_INFO;
                    put(&mut data.szInfoTitle, "Orbit");
                    put(
                        &mut data.szInfo,
                        &format!(
                            "{} · {}% {}",
                            state.provider.name(),
                            n,
                            state.t("quota remaining", "سهمیه باقی‌مانده", "من الحصة متبقٍّ")
                        ),
                    );
                }
            } else {
                self.low = None;
            }
        }
        put(&mut data.szTip, &tip);
        data.hIcon = if icon.is_null() { self.base } else { icon };
        unsafe {
            self.registered = (self.registered && Shell_NotifyIconW(NIM_MODIFY, &data) != 0)
                || Shell_NotifyIconW(NIM_ADD, &data) != 0;
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
            self.icon = icon;
        }
    }
    pub fn menu(&self, s: &State) -> u32 {
        unsafe {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            let menu = CreatePopupMenu();
            for (id, name) in [
                (1, s.t("Open Orbit", "باز کردن اوربیت", "فتح Orbit")),
                (2, s.t("Settings", "تنظیمات", "الإعدادات")),
                (
                    4,
                    if s.floating {
                        s.t(
                            "Hide floating button",
                            "پنهان کردن دکمهٔ شناور",
                            "إخفاء الزر العائم",
                        )
                    } else {
                        s.t(
                            "Show floating button",
                            "نمایش دکمهٔ شناور",
                            "إظهار الزر العائم",
                        )
                    },
                ),
                (3, s.t("Quit", "خروج", "خروج")),
            ] {
                AppendMenuW(menu, MF_STRING, id, wide(name).as_ptr());
            }
            SetForegroundWindow(self.window);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD
                    | TPM_RIGHTBUTTON
                    | if s.prefs.locale.rtl() {
                        TPM_LAYOUTRTL
                    } else {
                        0
                    },
                pt.x,
                pt.y,
                0,
                self.window,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.window, WM_NULL, 0, 0);
            id as u32
        }
    }
    pub fn registered(&self) -> bool {
        self.registered
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data());
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
    }
}
