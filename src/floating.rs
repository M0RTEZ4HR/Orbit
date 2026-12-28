//! An independent, non-activating launcher. Coordinates are physical pixels.
mod face;
use crate::{
    model::{Error, Result},
    platform::wide,
    view::State,
};
use face::{Faceplate, Frame};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Registry::*},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const KEY: &str = r"Software\Orbit\UI";
const VALUE: &str = "FloatingV1";
const SIZE: i32 = 56;
const MK_LBUTTON: WPARAM = 0x0001;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
    pub dpi: u32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    pub x: i32,
    pub y: i32,
    pub size: i32,
    pub area: Area,
}
impl Area {
    pub fn near(x: i32, y: i32) -> Self {
        unsafe {
            let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return Self {
                    l: 0,
                    t: 0,
                    r: GetSystemMetrics(SM_CXSCREEN),
                    b: GetSystemMetrics(SM_CYSCREEN),
                    dpi: 96,
                };
            }
            let a = info.rcWork;
            let (mut dpi, mut dy) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
            Self {
                l: a.left,
                t: a.top,
                r: a.right,
                b: a.bottom,
                dpi: dpi.clamp(72, 768),
            }
        }
    }
    // Preserve the requested center. Clamp only the part outside the monitor's work area.
    fn position(self, cx: i32, cy: i32) -> Dock {
        let size = ((SIZE * self.dpi as i32 + 48) / 96)
            .min(self.r - self.l)
            .min(self.b - self.t)
            .max(1);
        let x = (cx - size / 2).clamp(self.l, (self.r - size).max(self.l));
        let y = (cy - size / 2).clamp(self.t, (self.b - size).max(self.t));
        Dock {
            x,
            y,
            size,
            area: self,
        }
    }
}
impl Dock {
    pub fn center(self) -> (i32, i32) {
        (self.x + self.size / 2, self.y + self.size / 2)
    }
    pub fn popup(self, w: i32, h: i32) -> (i32, i32) {
        let a = self.area;
        let (cx, cy) = self.center();
        // Pick the side with most room after accounting for the actual panel dimensions.
        // Tight layouts sacrifice the exterior margin before obscuring the button.
        let left = self.x - a.l - w;
        let right = a.r - self.x - self.size - w;
        let above = self.y - a.t - h;
        let below = a.b - self.y - self.size - h;
        let space = left.max(right).max(above).max(below);
        let margin = (space / 2).clamp(0, 6);
        let gap = (space - margin).clamp(0, 8);
        let (x, y) = if space == right {
            (self.x + self.size + gap, cy - h / 2)
        } else if space == left {
            (self.x - w - gap, cy - h / 2)
        } else if space == below {
            (cx - w / 2, self.y + self.size + gap)
        } else {
            (cx - w / 2, self.y - h - gap)
        };
        let clamp = |p: i32, start: i32, end: i32| {
            let inset = margin.min((end - start).max(0) / 2);
            p.clamp(start + inset, (end - inset).max(start + inset))
        };
        (clamp(x, a.l, a.r - w), clamp(y, a.t, a.b - h))
    }
}

fn load(demo: bool) -> (Dock, bool) {
    let mut data = [0i32; 3];
    let mut len = size_of_val(&data) as u32;
    if !demo
        && unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(KEY).as_ptr(),
                wide(VALUE).as_ptr(),
                RRF_RT_REG_BINARY,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut len,
            )
        } == 0
        && len == 12
        && data[0].unsigned_abs() < 1_000_000
        && data[1].unsigned_abs() < 1_000_000
    {
        let [x, y, hidden] = data;
        return (Area::near(x, y).position(x, y), hidden == 0);
    }
    let a = Area::near(0, 0);
    (a.position(a.r, a.t + (a.b - a.t) / 2), true)
}

pub struct Button {
    pub hwnd: HWND,
    pub dock: Dock,
    frame: Frame,
    drag: Option<(i32, i32)>,
    moved: bool,
    demo: bool,
}
impl Button {
    pub fn create(proc: WNDPROC, state: &mut State) -> Result<Self> {
        let (dock, enabled) = load(state.demo);
        let frame = Frame::new(dock.size)?;
        unsafe {
            let instance = GetModuleHandleW(null());
            let name = wide(if state.demo {
                "Orbit.Button.Demo"
            } else {
                "Orbit.Button"
            });
            let class = WNDCLASSW {
                lpfnWndProc: proc,
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                lpszClassName: name.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::Storage);
            }
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
                name.as_ptr(),
                wide("Orbit").as_ptr(),
                WS_POPUP,
                dock.x,
                dock.y,
                dock.size,
                dock.size,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return Err(Error::Storage);
            }
            let button = Self {
                hwnd,
                dock,
                frame,
                drag: None,
                moved: false,
                demo: state.demo,
            };
            state.floating = enabled;
            button
                .frame
                .show(hwnd, Faceplate::from_state(state, false))?;
            Ok(button)
        }
    }
    fn save(&self, enabled: bool) {
        if self.demo {
            return;
        }
        let (x, y) = self.dock.center();
        let data = [x, y, i32::from(!enabled)];
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(KEY).as_ptr(),
                wide(VALUE).as_ptr(),
                REG_BINARY,
                data.as_ptr().cast(),
                size_of_val(&data) as u32,
            );
        }
    }
    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }
    pub fn display(&self, on: bool, persist: bool) {
        unsafe {
            // The first ShowWindow call may inherit a hidden launcher state.
            let visibility = if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | visibility,
            );
        }
        if persist {
            self.save(on)
        }
    }
    fn place(&mut self, x: i32, y: i32) {
        let next = Area::near(x, y).position(x, y);
        if next.size != self.dock.size {
            let Ok(frame) = Frame::new(next.size) else {
                return;
            };
            self.frame = frame;
        }
        self.dock = next;
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                next.x,
                next.y,
                next.size,
                next.size,
                SWP_NOACTIVATE,
            );
        }
        self.invalidate()
    }
    pub fn redock(&mut self) {
        let (cx, cy) = self.dock.center();
        self.place(cx, cy);
    }
    pub fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
    fn paint(&self, s: &State) {
        let _ = self
            .frame
            .show(self.hwnd, Faceplate::from_state(s, self.drag.is_some()));
    }
    // Captured mouse coordinates are relative to the moving button, including negative offsets.
    fn motion(&mut self, x: i32, y: i32) {
        if let Some((dx, dy)) = self.drag {
            // Measure the grab offset from the center so crossing a DPI boundary
            // never shifts the next pointer sample by half the change in size.
            let half = self.dock.size / 2;
            let (mx, my) = (x - half - dx, y - half - dy);
            if !self.moved && mx.abs().max(my.abs()) < (self.dock.size / 12).max(4) {
                return;
            }
            self.moved = true;
            let (cx, cy) = self.dock.center();
            self.place(cx + mx, cy + my);
        }
    }
    pub fn message(&mut self, s: &State, msg: u32, w: WPARAM, l: LPARAM) -> Event {
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        unsafe {
            match msg {
                WM_PRINTCLIENT => self.frame.print(w as HDC),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    BeginPaint(self.hwnd, &mut ps);
                    self.paint(s);
                    EndPaint(self.hwnd, &ps);
                }
                WM_LBUTTONDOWN => {
                    let half = self.dock.size / 2;
                    self.drag = Some((x - half, y - half));
                    self.moved = false;
                    SetCapture(self.hwnd);
                    self.invalidate()
                }
                // Capture or a window move may generate a cursor update even when no button is held.
                WM_MOUSEMOVE if w & MK_LBUTTON != 0 => self.motion(x, y),
                WM_LBUTTONUP if self.drag.is_some() => {
                    self.motion(x, y);
                    self.drag = None;
                    ReleaseCapture();
                    self.invalidate();
                    if !self.moved {
                        return Event::Click;
                    }
                    self.save(true);
                }
                WM_CAPTURECHANGED | WM_CANCELMODE if self.drag.take().is_some() => {
                    self.redock();
                }
                WM_RBUTTONUP => return Event::Menu,
                WM_CLOSE => {}
                _ => return Event::Default,
            }
        }
        Event::Handled
    }
}
pub enum Event {
    Click,
    Menu,
    Handled,
    Default,
}
impl Drop for Button {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_edges_and_monitor_bounds() {
        for (l, t, dpi) in [(0, 0, 96), (-1920, -72, 144), (1920, 180, 192)] {
            let a = Area {
                l,
                t,
                r: l + 1920,
                b: t + 1080,
                dpi,
            };
            for (dx, dy, edge) in [(2, 450, 0), (1919, 820, 1), (900, 1, 2), (730, 1079, 3)] {
                let d = a.position(l + dx, t + dy);
                assert!(
                    [
                        d.x == a.l,
                        d.x + d.size == a.r,
                        d.y == a.t,
                        d.y + d.size == a.b
                    ][edge]
                );
                let (x, y) = d.popup(468, 724);
                assert!(x >= a.l && y >= a.t && x + 468 <= a.r && y + 724 <= a.b);
                let (cx, cy) = d.center();
                assert_eq!(d, a.position(cx, cy));
            }
        }
    }
    #[test]
    fn arbitrary_centers_survive_save_and_reload() {
        for (l, t, dpi) in [(0, 0, 96), (-1920, -72, 120), (1920, 180, 192)] {
            let area = Area {
                l,
                t,
                r: l + 1366,
                b: t + 720,
                dpi,
            };
            let radius = (SIZE * dpi as i32 + 48) / 96 / 2;
            for x in (l + radius..area.r - radius).step_by(29) {
                for y in (t + radius..area.b - radius).step_by(31) {
                    let dock = area.position(x, y);
                    let (cx, cy) = dock.center();
                    assert_eq!((cx, cy), (x, y));
                    assert_eq!(area.position(cx, cy), dock);
                }
            }
        }
    }
    #[test]
    fn popup_avoids_button_whenever_room_remains() {
        for (width, height) in [(1366, 768), (720, 1280), (600, 740), (525, 724)] {
            let area = Area {
                l: -width,
                t: -30,
                r: 0,
                b: height - 30,
                dpi: 96,
            };
            for x in (area.l - 200..area.r + 200).step_by(17) {
                for y in (area.t - 200..area.b + 200).step_by(23) {
                    let b = area.position(x, y);
                    let (l, t) = b.popup(468, 724);
                    assert!(b.x >= area.l && b.x + b.size <= area.r);
                    assert!(b.y >= area.t && b.y + b.size <= area.b);
                    assert!(l >= area.l && l + 468 <= area.r);
                    assert!(t >= area.t && t + 724 <= area.b);
                    let fits = b.x - area.l >= 468
                        || area.r - b.x - b.size >= 468
                        || b.y - area.t >= 724
                        || area.b - b.y - b.size >= 724;
                    if fits {
                        assert!(
                            l + 468 <= b.x
                                || l >= b.x + b.size
                                || t + 724 <= b.y
                                || t >= b.y + b.size
                        );
                    }
                }
            }
        }
    }
}
