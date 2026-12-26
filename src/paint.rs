//! Retained bitmap and font cache for the native Win32 popup and reproducible previews.
use crate::{
    model::{Error, Result},
    platform::wide,
};
use std::result::Result::Ok;
use std::{
    cell::RefCell,
    collections::HashMap,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Graphics::{Gdi::HDC, GdiPlus::*},
    UI::WindowsAndMessaging::HICON,
};

pub type Ink = u32;
pub const START: i32 = StringAlignmentNear;
pub const MID: i32 = StringAlignmentCenter;
pub const END: i32 = StringAlignmentFar;
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Rect(pub i32, pub i32, pub i32, pub i32);
impl Rect {
    pub fn hit(self, x: i32, y: i32) -> bool {
        x >= self.0 && x < self.0 + self.2 && y >= self.1 && y < self.1 + self.3
    }
    pub fn inset(self, n: i32) -> Self {
        Self(self.0 + n, self.1 + n, self.2 - 2 * n, self.3 - 2 * n)
    }
    pub fn cx(self) -> i32 {
        self.0 + self.2 / 2
    }
    pub fn cy(self) -> i32 {
        self.1 + self.3 / 2
    }
    pub fn mirror(self, width: i32) -> Self {
        Self(width - self.0 - self.2, self.1, self.2, self.3)
    }
}
pub struct Runtime(usize);
impl Runtime {
    pub fn start() -> Result<Self> {
        let opts = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        let mut token = 0;
        if unsafe { GdiplusStartup(&mut token, &opts, null_mut()) } != 0 {
            return Err(Error::Storage);
        }
        Ok(Self(token))
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            GdiplusShutdown(self.0);
        }
    }
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub enum Face {
    Body,
    Strong,
    Num,
}
pub struct Canvas {
    image: *mut GpBitmap,
    g: *mut GpGraphics,
    pub width: i32,
    pub height: i32,
    stroke_unit: Unit,
    fonts: RefCell<HashMap<(Face, i32), *mut GpFont>>,
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            for f in self.fonts.get_mut().values() {
                GdipDeleteFont(*f);
            }
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.image.cast());
        }
    }
}
impl Canvas {
    pub fn new(w: i32, h: i32, scale: f32) -> Result<Self> {
        let mut image = null_mut();
        let mut g = null_mut();
        unsafe {
            if GdipCreateBitmapFromScan0(w, h, 0, 0x26200a, null(), &mut image) != 0 {
                return Err(Error::Storage);
            }
            if GdipGetImageGraphicsContext(image.cast(), &mut g) != 0 {
                GdipDisposeImage(image.cast());
                return Err(Error::Storage);
            }
            GdipSetPageUnit(g, UnitPixel);
            GdipScaleWorldTransform(g, scale, scale, MatrixOrderPrepend);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
        }
        Ok(Self {
            image,
            g,
            width: w,
            height: h,
            stroke_unit: UnitPixel,
            fonts: RefCell::default(),
        })
    }
    #[cfg(test)]
    pub fn save(&self, path: &std::path::Path) -> Result<()> {
        let png = windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
        let ok =
            unsafe { GdipSaveImageToFile(self.image.cast(), wide(path).as_ptr(), &png, null()) };
        if ok == 0 { Ok(()) } else { Err(Error::Storage) }
    }
    /// Resolve subpixels in premultiplied BGRA so transparent edges never pick up a matte.
    pub fn resolve(&self, side: usize) -> Result<Vec<[u8; 4]>> {
        const PARGB: i32 = 0x000e200b;
        let width = self.width as usize;
        if self.width != self.height
            || side == 0
            || !width.is_multiple_of(side)
            || !(1..=8).contains(&(width / side))
        {
            return Err(Error::Invalid);
        }
        let k = width / side;
        let mut pixels = vec![[0u8; 4]; side * side];
        let mut lock = BitmapData::default();
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            if GdipBitmapLockBits(
                self.image,
                null(),
                ImageLockModeRead as u32,
                PARGB,
                &mut lock,
            ) != 0
            {
                return Err(Error::Storage);
            }
            if lock.Scan0.is_null()
                || lock.Width as usize != width
                || lock.Height as usize != width
                || (lock.Stride.unsigned_abs() as usize) < 4 * width
            {
                GdipBitmapUnlockBits(self.image, &mut lock);
                return Err(Error::Storage);
            }
            let count = (k * k) as u16;
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let x = (i % side) * k;
                let y = (i / side) * k;
                let mut sum = [count / 2; 4];
                for row in y..y + k {
                    // Scan0 is the first logical row, even for a negative stride.
                    let ptr = lock
                        .Scan0
                        .cast::<u8>()
                        .offset(row as isize * lock.Stride as isize)
                        .add(4 * x);
                    for sample in std::slice::from_raw_parts(ptr.cast::<[u8; 4]>(), k) {
                        for ch in 0..4 {
                            sum[ch] += u16::from(sample[ch]);
                        }
                    }
                }
                *pixel = sum.map(|v| (v / count) as u8);
            }
            if GdipBitmapUnlockBits(self.image, &mut lock) != 0 {
                return Err(Error::Storage);
            }
        }
        Ok(pixels)
    }
    #[cfg(test)]
    pub fn save_pixels(side: i32, data: &[[u8; 4]], path: &std::path::Path) -> Result<()> {
        if side <= 0 || data.len() != side as usize * side as usize {
            return Err(Error::Invalid);
        }
        let png = windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
        unsafe {
            let mut image = null_mut();
            if GdipCreateBitmapFromScan0(
                side,
                side,
                side * 4,
                0x000e200b,
                data.as_ptr().cast(),
                &mut image,
            ) != 0
            {
                return Err(Error::Storage);
            }
            let status = GdipSaveImageToFile(image.cast(), wide(path).as_ptr(), &png, null());
            GdipDisposeImage(image.cast());
            if status == 0 {
                Ok(())
            } else {
                Err(Error::Storage)
            }
        }
    }
    pub fn blit(&self, dc: HDC) {
        unsafe {
            let mut g = null_mut();
            if GdipCreateFromHDC(dc, &mut g) == 0 {
                GdipDrawImageRectI(g, self.image.cast(), 0, 0, self.width, self.height);
                GdipDeleteGraphics(g);
            }
        }
    }
    pub fn icon(&self) -> HICON {
        let mut h = null_mut();
        unsafe {
            GdipCreateHICONFromBitmap(self.image, &mut h);
        }
        h
    }
    pub fn clear(&self, c: Ink) {
        unsafe {
            GdipGraphicsClear(self.g, c);
        }
    }
    pub fn clip(&self, Rect(x, y, w, h): Rect) {
        unsafe {
            GdipSetClipRectI(self.g, x, y, w, h, CombineModeReplace);
        }
    }
    pub fn unclip(&self) {
        unsafe {
            GdipResetClip(self.g);
        }
    }
    fn brush(&self, c: Ink, draw: impl FnOnce(*mut GpBrush)) {
        unsafe {
            let mut b = null_mut();
            if GdipCreateSolidFill(c, &mut b) == 0 {
                draw(b.cast());
                GdipDeleteBrush(b.cast());
            }
        }
    }
    fn pen(&self, c: Ink, t: f32, draw: impl FnOnce(*mut GpPen)) {
        unsafe {
            let mut pen = null_mut();
            if GdipCreatePen1(c, t, self.stroke_unit, &mut pen) == 0 {
                GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
                GdipSetPenLineJoin(pen, LineJoinRound);
                draw(pen);
                GdipDeletePen(pen);
            }
        }
    }
    pub fn line(&self, x: i32, y: i32, ex: i32, ey: i32, t: f32, c: Ink) {
        self.pen(c, t, |p| unsafe {
            GdipDrawLineI(self.g, p, x, y, ex, ey);
        });
    }
    pub fn logical_strokes(mut self) -> Self {
        self.stroke_unit = UnitWorld;
        self
    }
    pub fn dot(&self, x: i32, y: i32, r: i32, c: Ink) {
        self.brush(c, |b| unsafe {
            GdipFillEllipseI(self.g, b, x - r, y - r, 2 * r, 2 * r);
        });
    }
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&self, x: i32, y: i32, r: i32, angle: f32, sweep: f32, t: f32, c: Ink) {
        self.pen(c, t, |p| unsafe {
            GdipDrawArcI(self.g, p, x - r, y - r, 2 * r, 2 * r, angle, sweep);
        });
    }
    fn path(&self, Rect(x, y, w, h): Rect, r: i32, draw: impl FnOnce(*mut GpPath)) {
        unsafe {
            let mut p = null_mut();
            if GdipCreatePath(FillModeAlternate, &mut p) != 0 {
                return;
            }
            let d = (r * 2).min(w).min(h);
            if d > 0 {
                for (a, b, start) in [
                    (x, y, 180.),
                    (x + w - d, y, 270.),
                    (x + w - d, y + h - d, 0.),
                    (x, y + h - d, 90.),
                ] {
                    GdipAddPathArcI(p, a, b, d, d, start, 90.);
                }
            } else {
                GdipAddPathRectangleI(p, x, y, w, h);
            }
            GdipClosePathFigure(p);
            draw(p);
            GdipDeletePath(p);
        }
    }
    pub fn rect(&self, rect: Rect, r: i32, c: Ink) {
        self.path(rect, r, |path| {
            self.brush(c, |b| unsafe {
                GdipFillPath(self.g, b, path);
            })
        });
    }
    pub fn outline(&self, rect: Rect, r: i32, t: f32, c: Ink) {
        self.path(rect, r, |path| {
            self.pen(c, t, |p| unsafe {
                GdipDrawPath(self.g, p, path);
            })
        });
    }
    fn font(&self, face: Face, px: i32) -> *mut GpFont {
        *self
            .fonts
            .borrow_mut()
            .entry((face, px))
            .or_insert_with(|| unsafe {
                let name = match face {
                    Face::Body => "Segoe UI",
                    Face::Strong => "Segoe UI Semibold",
                    Face::Num => "Consolas",
                };
                let mut family = null_mut();
                if GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut family) != 0 {
                    GdipGetGenericFontFamilySansSerif(&mut family);
                }
                let mut f = null_mut();
                GdipCreateFont(family, px as f32, FontStyleRegular, UnitPixel, &mut f);
                GdipDeleteFontFamily(family);
                f
            })
    }
    pub fn text(&self, rect: Rect, s: &str, face: Face, px: i32, c: Ink, align: i32) {
        if s.is_empty() || rect.2 <= 0 {
            return;
        }
        let rtl = s
            .chars()
            .find(|ch| ch.is_alphabetic())
            .is_some_and(|ch| matches!(ch, '\u{0600}'..='\u{06ff}'));
        let layout = RectF {
            X: rect.0 as f32,
            Y: rect.1 as f32,
            Width: rect.2 as f32,
            Height: rect.3 as f32,
        };
        let mut fmt = null_mut();
        let flags = StringFormatFlagsNoWrap
            | if rtl {
                StringFormatFlagsDirectionRightToLeft
            } else {
                0
            };
        unsafe {
            if GdipCreateStringFormat(flags, 0, &mut fmt) != 0 {
                return;
            }
            GdipSetStringFormatAlign(fmt, if rtl { 2 - align } else { align });
            GdipSetStringFormatLineAlign(fmt, MID);
            GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
            self.brush(c, |b| {
                GdipDrawString(
                    self.g,
                    wide(s).as_ptr(),
                    -1,
                    self.font(face, px),
                    &layout,
                    fmt,
                    b,
                );
            });
            GdipDeleteStringFormat(fmt);
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub base: Ink,
    pub surface: Ink,
    pub raised: Ink,
    pub line: Ink,
    pub track: Ink,
    pub ink: Ink,
    pub sub: Ink,
    pub dim: Ink,
    pub mint: Ink,
    pub violet: Ink,
    pub warm: Ink,
    pub red: Ink,
    pub on_mint: Ink,
    pub accent_bg: Ink,
}
impl Palette {
    pub fn choose(theme: u8) -> Self {
        if theme == 2 {
            Self {
                base: 0xff191523,
                surface: 0xff261f34,
                raised: 0xff372c48,
                line: 0xff433853,
                track: 0xff453654,
                ink: 0xfffff6fb,
                sub: 0xffdacbdf,
                dim: 0xffb6a3c5,
                mint: 0xffffacbc,
                violet: 0xffffcf85,
                warm: 0xffffab65,
                red: 0xffff788d,
                on_mint: 0xff36132b,
                accent_bg: 0xff482b43,
            }
        } else if theme == 3 {
            Self {
                base: 0xff081b2a,
                surface: 0xff102b40,
                raised: 0xff1c405a,
                line: 0xff245069,
                track: 0xff27516b,
                ink: 0xffeffaff,
                sub: 0xffbad9e9,
                dim: 0xff9fbecf,
                mint: 0xff72c8ff,
                violet: 0xff6ce5bc,
                warm: 0xffffc17a,
                red: 0xffff8888,
                on_mint: 0xff092334,
                accent_bg: 0xff184560,
            }
        } else if theme == 1 {
            Self {
                base: 0xfff5f7fa,
                surface: 0xffffffff,
                raised: 0xffe8edf4,
                line: 0xffd8dfe6,
                track: 0xffe6ebf2,
                ink: 0xff152333,
                sub: 0xff455569,
                dim: 0xff586a80,
                mint: 0xff007960,
                violet: 0xff6551bf,
                warm: 0xff945400,
                red: 0xffb43143,
                on_mint: 0xffffffff,
                accent_bg: 0xffe1f6ef,
            }
        } else {
            Self {
                base: 0xff10141d,
                surface: 0xff191f2b,
                raised: 0xff242d3c,
                line: 0xff2e3746,
                track: 0xff303948,
                ink: 0xfff3f6fc,
                sub: 0xffb5bfd2,
                dim: 0xff94a2b9,
                mint: 0xff61edcc,
                violet: 0xffb0a2ff,
                warm: 0xffffc473,
                red: 0xffff8993,
                on_mint: 0xff09251f,
                accent_bg: 0xff1c3939,
            }
        }
    }
}

pub fn logo(c: &Canvas, x: i32, y: i32, p: Palette) {
    c.arc(x, y, 13, -17., 303., 3.4, p.mint);
    c.dot(x + 9, y - 9, 3, p.mint);
    c.arc(x, y, 7, 155., 293., 3.2, p.violet);
}
