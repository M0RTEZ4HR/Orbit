//! A cached, per-pixel alpha surface for a small circular desktop overlay.
use super::SIZE as LOGICAL;
use crate::{
    model::{Error, Result, now},
    paint::{Canvas, Face, MID, Palette, Rect, logo},
    view::State,
};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

const BLEND: BLENDFUNCTION = BLENDFUNCTION {
    BlendOp: AC_SRC_OVER as u8,
    BlendFlags: 0,
    SourceConstantAlpha: 255,
    AlphaFormat: AC_SRC_ALPHA as u8,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Faceplate {
    theme: u8,
    value: Option<u8>,
    low: u8,
    pressed: bool,
    spinner: Option<u16>,
}
impl Faceplate {
    pub(super) fn from_state(s: &State, pressed: bool) -> Self {
        Self {
            theme: s.prefs.theme,
            value: s.indicator(now()).map(|v| v.1),
            low: s.prefs.low,
            pressed,
            spinner: s.refreshing().then_some(s.spin),
        }
    }
    fn draw(self, c: &Canvas) {
        let p = Palette::choose(self.theme);
        c.clear(0);
        c.dot(28, 28, 27, if self.pressed { p.raised } else { p.surface });
        c.arc(28, 28, 23, 0., 360., 3.25, p.track);
        if let Some(n) = self.value {
            let color = if n <= self.low && self.low > 0 {
                p.warm
            } else {
                p.mint
            };
            if n > 0 {
                c.arc(28, 28, 23, -90., 3.6 * n as f32, 3.25, color)
            }
            let (size, left, width, sign) = match n {
                100 => (15, 9, 26, 41),
                0..=9 => (19, 14, 15, 34),
                _ => (18, 9, 26, 40),
            };
            c.text(
                Rect(left - 4, 0, width + 8, 55),
                &n.to_string(),
                Face::Strong,
                size,
                p.ink,
                MID,
            );
            c.text(
                Rect(sign - 10, 1, 20, 56),
                "%",
                Face::Strong,
                12,
                p.sub,
                MID,
            );
        } else {
            logo(c, 28, 28, p);
        }
        if let Some(angle) = self.spinner {
            c.arc(28, 28, 19, angle as f32, 84., 1.6, p.violet)
        }
    }
}

pub(super) struct Frame {
    side: i32,
    canvas: Canvas,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut [u8; 4],
    last: std::cell::Cell<Option<Faceplate>>,
}
impl Frame {
    pub(super) fn new(side: i32) -> Result<Self> {
        let high = side * 4;
        let canvas = Canvas::new(high, high, high as f32 / LOGICAL as f32)?.logical_strokes();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(Error::Storage);
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                DeleteDC(dc);
                return Err(Error::Storage);
            }
            let old = SelectObject(dc, bitmap);
            if old.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err(Error::Storage);
            }
            Ok(Self {
                side,
                canvas,
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                last: std::cell::Cell::new(None),
            })
        }
    }
    pub(super) fn show(&self, hwnd: HWND, face: Faceplate) -> Result<()> {
        if self.last.get() == Some(face) {
            return Ok(());
        }
        face.draw(&self.canvas);
        let data = self.canvas.resolve(self.side as usize)?;
        let size = SIZE {
            cx: self.side,
            cy: self.side,
        };
        unsafe {
            // The top-down DIB above is exactly side * side BGRA pixels and is UI-thread only.
            GdiFlush();
            std::ptr::copy_nonoverlapping(data.as_ptr(), self.bits, data.len());
            if UpdateLayeredWindow(
                hwnd,
                null_mut(),
                null(),
                &size,
                self.dc,
                &POINT::default(),
                0,
                &BLEND,
                ULW_ALPHA,
            ) == 0
            {
                return Err(Error::Storage);
            }
        }
        self.last.set(Some(face));
        Ok(())
    }
    pub(super) fn print(&self, dc: HDC) {
        unsafe {
            GdiAlphaBlend(
                dc, 0, 0, self.side, self.side, self.dc, 0, 0, self.side, self.side, BLEND,
            );
        }
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::Runtime;
    fn sample(side: i32, k: i32, theme: u8, value: u8) -> Vec<[u8; 4]> {
        let high = side * k;
        let canvas = Canvas::new(high, high, high as f32 / LOGICAL as f32)
            .unwrap()
            .logical_strokes();
        Faceplate {
            theme,
            value: Some(value),
            low: 10,
            pressed: false,
            spinner: None,
        }
        .draw(&canvas);
        canvas.resolve(side as usize).unwrap()
    }
    #[test]
    fn transparent_rim_and_opaque_face() {
        let _rt = Runtime::start().unwrap();
        for side in [56, 70, 84, 112] {
            for theme in 0..4 {
                let data = sample(side, 4, theme, 41);
                assert_eq!(data.len(), (side * side) as usize);
                assert_eq!(data[0], [0; 4]);
                assert_eq!(data[data.len() / 2 + side as usize / 2][3], 255);
                assert!(
                    data.iter().filter(|p| (1..255).contains(&p[3])).count() > side as usize * 2
                );
                assert!(data.iter().all(|p| p[..3].iter().all(|v| *v <= p[3])));
                // A device-pixel pen would shrink the ring to a hairline after downsampling.
                let mid = side as usize / 2;
                let row = &data[mid * side as usize + mid..(mid + 1) * side as usize];
                let ink = Palette::choose(theme).mint.to_le_bytes();
                let thickness = row[mid / 2..].iter().filter(|p| **p == ink).count();
                assert!(thickness >= side as usize / 28, "thin ring at {side}px");
            }
        }
    }
    #[test]
    #[ignore = "compare 1x, 2x and 4x rendering with an 8x reference, using synthetic readings"]
    fn compare_button_samples() {
        let _rt = Runtime::start().unwrap();
        let dir = std::path::PathBuf::from(std::env::var_os("ORBIT_PREVIEWS").unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let mut err = [0u64; 3];
        for (theme, n) in [
            (1, 41),
            (1, 0),
            (1, 5),
            (1, 99),
            (1, 100),
            (0, 78),
            (2, 15),
            (3, 36),
        ] {
            let reference = sample(56, 8, theme, n);
            for (idx, k) in [1, 2, 4].into_iter().enumerate() {
                let data = sample(56, k, theme, n);
                err[idx] += data
                    .iter()
                    .flatten()
                    .zip(reference.iter().flatten())
                    .map(|(x, y)| u64::from(x.abs_diff(*y)))
                    .sum::<u64>();
                Canvas::save_pixels(56, &data, &dir.join(format!("button-{n}-{k}.png"))).unwrap();
            }
        }
        println!("Total absolute error (1x/2x/4x): {err:?}");
        assert!(err[2] < err[0] && err[2] < err[1]);
    }
}
