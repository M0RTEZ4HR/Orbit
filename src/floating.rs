//! An independent, non-activating launcher. Coordinates are physical pixels.
use crate::{
    model::{Error, Result, now},
    paint::{Canvas, Face, MID, Palette, Rect, logo},
    platform::wide,
    view::State,
};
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
    fn position(self, cx: i32, cy: i32, snap: bool) -> Dock {
        let size = (SIZE * self.dpi as i32 + 48) / 96;
        let (right, bottom) = ((self.r - size).max(self.l), (self.b - size).max(self.t));
        let mut x = (cx - size / 2).clamp(self.l, right);
        let mut y = (cy - size / 2).clamp(self.t, bottom);
        if snap {
            let d = [x - self.l, right - x, y - self.t, bottom - y];
            match (0..4).min_by_key(|&i| d[i]).unwrap() {
                0 => x = self.l,
                1 => x = right,
                2 => y = self.t,
                _ => y = bottom,
            }
        }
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
        let (x, y) = if self.x == a.l {
            (self.x + self.size + 8, cy - h / 2)
        } else if self.x + self.size == a.r {
            (self.x - w - 8, cy - h / 2)
        } else if self.y == a.t {
            (cx - w / 2, self.y + self.size + 8)
        } else {
            (cx - w / 2, self.y - h - 8)
        };
        (
            x.clamp(a.l + 6, (a.r - w - 6).max(a.l + 6)),
            y.clamp(a.t + 6, (a.b - h - 6).max(a.t + 6)),
        )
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
        return (Area::near(x, y).position(x, y, true), hidden == 0);
    }
    let a = Area::near(0, 0);
    (a.position(a.r, a.t + (a.b - a.t) / 2, true), true)
}

pub struct Button {
    pub hwnd: HWND,
    pub dock: Dock,
    canvas: Canvas,
    drag: Option<(i32, i32)>,
    moved: bool,
    demo: bool,
}
impl Button {
    pub fn create(proc: WNDPROC, state: &mut State) -> Result<Self> {
        let (dock, enabled) = load(state.demo);
        let canvas = Canvas::new(dock.size, dock.size, dock.size as f32 / SIZE as f32)?;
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
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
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
                canvas,
                drag: None,
                moved: false,
                demo: state.demo,
            };
            state.floating = enabled;
            button.round();
            Ok(button)
        }
    }
    fn round(&self) {
        unsafe {
            let n = self.dock.size;
            let r = CreateEllipticRgn(0, 0, n + 1, n + 1);
            if SetWindowRgn(self.hwnd, r, 1) == 0 {
                DeleteObject(r);
            }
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
    fn place(&mut self, x: i32, y: i32, snap: bool) {
        let next = Area::near(x, y).position(x, y, snap);
        let resize = next.size != self.dock.size;
        if resize {
            let Ok(canvas) = Canvas::new(next.size, next.size, next.size as f32 / SIZE as f32)
            else {
                return;
            };
            self.canvas = canvas;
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
        if resize {
            self.round();
        }
        self.invalidate()
    }
    pub fn redock(&mut self) {
        let (cx, cy) = self.dock.center();
        self.place(cx, cy, true);
    }
    pub fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
    fn paint(&self, s: &State, dc: HDC) {
        let c = &self.canvas;
        let p = Palette::choose(s.prefs.theme);
        c.clear(p.base);
        c.dot(
            28,
            28,
            27,
            if self.drag.is_some() {
                p.raised
            } else {
                p.surface
            },
        );
        c.arc(28, 28, 24, 0., 360., 3., p.track);
        if let Some((_, n)) = s.indicator(now()) {
            let color = if n <= s.prefs.low && s.prefs.low > 0 {
                p.warm
            } else {
                p.mint
            };
            if n > 0 {
                c.arc(28, 28, 24, -90., 3.6 * n as f32, 3., color)
            }
            c.text(
                Rect(3, 4, 50, 47),
                &format!("{n}%"),
                Face::Strong,
                if n == 100 { 15 } else { 18 },
                p.ink,
                MID,
            );
        } else {
            logo(c, 28, 28, p)
        }
        if s.refreshing() {
            c.arc(28, 28, 20, s.spin as f32, 85., 2., p.violet)
        }
        c.blit(dc)
    }
    // Captured mouse coordinates are relative to the moving button, including negative offsets.
    fn motion(&mut self, x: i32, y: i32) {
        if let Some((dx, dy)) = self.drag {
            if !self.moved && (x - dx).abs().max((y - dy).abs()) < (self.dock.size / 12).max(4) {
                return;
            }
            self.moved = true;
            let (cx, cy) = self.dock.center();
            self.place(cx + x - dx, cy + y - dy, false);
        }
    }
    pub fn message(&mut self, s: &State, msg: u32, w: WPARAM, l: LPARAM) -> Event {
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        unsafe {
            match msg {
                WM_PRINTCLIENT => self.paint(s, w as HDC),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(self.hwnd, &mut ps);
                    self.paint(s, dc);
                    EndPaint(self.hwnd, &ps);
                }
                WM_LBUTTONDOWN => {
                    self.drag = Some((x, y));
                    self.moved = false;
                    SetCapture(self.hwnd);
                    self.invalidate()
                }
                WM_MOUSEMOVE => self.motion(x, y),
                WM_LBUTTONUP if self.drag.is_some() => {
                    self.motion(x, y);
                    self.drag = None;
                    ReleaseCapture();
                    self.invalidate();
                    if !self.moved {
                        return Event::Click;
                    }
                    self.redock();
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
                let d = a.position(l + dx, t + dy, true);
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
                assert_eq!(d, a.position(cx, cy, true));
            }
        }
    }
    #[test]
    fn drag_then_snap_keeps_tangential_position() {
        let a = Area {
            l: 0,
            t: 0,
            r: 1366,
            b: 720,
            dpi: 96,
        };
        let mut motion_error = [0i64; 3];
        let mut release_error = [0i64; 3];
        for x in (30..1336).step_by(29) {
            for y in (30..690).step_by(31) {
                let direct = a.position(x, y, false);
                let dock = a.position(x, y, true);
                let (cx, cy) = dock.center();
                let (fx, fy) = direct.center();
                assert_eq!((fx, fy), (x, y));
                // Compare fixed edge centers, continuous edge snapping and release-only snapping.
                let distance = |(px, py): (i32, i32)| i64::from((px - x).abs() + (py - y).abs());
                let fixed = [(28, 360), (1338, 360), (683, 28), (683, 692)]
                    .into_iter()
                    .map(distance)
                    .min()
                    .unwrap();
                for (i, (moving, released)) in [
                    (fixed, fixed),
                    (distance((cx, cy)), distance((cx, cy))),
                    (distance((fx, fy)), distance((cx, cy))),
                ]
                .into_iter()
                .enumerate()
                {
                    motion_error[i] += moving;
                    release_error[i] += released;
                }
                assert_eq!(
                    (cx - x).abs() + (cy - y).abs(),
                    [x - 28, 1338 - x, y - 28, 692 - y]
                        .into_iter()
                        .min()
                        .unwrap()
                );
            }
        }
        assert_eq!(motion_error[2], 0);
        assert!(motion_error[2] < motion_error[1] && release_error[2] < release_error[0]);
        assert_eq!(release_error[2], release_error[1]);
    }
}
