use std::{ptr::null_mut, sync::Once};
use windows::core::PCWSTR;
use windows::Win32::Graphics::GdiPlus::*;

const PARGB: i32 = 0x000E_200B;

fn startup() {
    static S: Once = Once::new();
    S.call_once(|| unsafe {
        let mut token = 0usize;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        GdiplusStartup(&mut token, &input, null_mut());
    });
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

enum Op {
    Rect { x: f32, y: f32, w: f32, h: f32, r: f32, color: u32 },
    Text { x: f32, y: f32, s: Vec<u16>, size: f32, color: u32 },
}

pub struct Canvas { ops: Vec<Op>, pub w: f32, pub h: f32, family: Vec<u16>, bold: bool, crisp: bool }

impl Canvas {
    pub fn new(family: &str, bold: bool, crisp: bool) -> Self {
        startup();
        let mut family = wide(family);
        family.push(0);
        Self { ops: Vec::new(), w: 0.0, h: 0.0, family, bold, crisp }
    }

    unsafe fn font(&self, size: f32) -> (*mut GpFontFamily, *mut GpFont) {
        let mut fam = null_mut();
        GdipCreateFontFamilyFromName(PCWSTR(self.family.as_ptr()), null_mut(), &mut fam);
        if fam.is_null() { GdipGetGenericFontFamilySansSerif(&mut fam); }
        let mut font = null_mut();
        GdipCreateFont(fam, size.max(6.0), self.bold as i32, Unit(2), &mut font);
        (fam, font)
    }

    pub fn text_width(&self, s: &str, size: f32) -> f32 {
        let s = wide(s);
        if s.is_empty() { return 0.0; }
        let mut px = [0u8; 4];
        unsafe {
            let (mut bmp, mut g, mut fmt) = (null_mut(), null_mut(), null_mut());
            GdipCreateBitmapFromScan0(1, 1, 4, PARGB, Some(px.as_mut_ptr() as *const u8), &mut bmp);
            GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g);
            GdipStringFormatGetGenericTypographic(&mut fmt);
            let (fam, font) = self.font(size);
            let layout = RectF::default();
            let mut out = RectF::default();
            GdipMeasureString(g, PCWSTR(s.as_ptr()), s.len() as i32, font, &layout, fmt, &mut out, null_mut(), null_mut());
            GdipDeleteFont(font);
            GdipDeleteFontFamily(fam);
            GdipDeleteGraphics(g);
            GdipDisposeImage(bmp as *mut GpImage);
            out.Width.ceil()
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        self.w = self.w.max(x + w);
        self.h = self.h.max(y + h);
        self.ops.push(Op::Rect { x, y, w, h, r, color });
    }

    pub fn text(&mut self, x: f32, y: f32, s: &str, size: f32, color: u32) {
        self.w = self.w.max(x + self.text_width(s, size));
        self.h = self.h.max(y + size * 1.3);
        self.ops.push(Op::Text { x, y, s: wide(s), size, color });
    }

    pub fn glow(&mut self, x: f32, y: f32, s: &str, size: f32, color: u32) {
        let soft = (color & 0x00FF_FFFF) | 0x3000_0000;
        for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (-1.0, -1.0), (1.0, 1.0)] {
            self.text(x + dx, y + dy, s, size, soft);
        }
        self.text(x, y, s, size, color);
    }

    pub fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, frac: f32, fg: u32) {
        self.rect(x, y, w, h, h / 2.0, 0x50FF_FFFF);
        let fill = w * frac.clamp(0.0, 1.0);
        if fill >= h { self.rect(x, y, fill, h, h / 2.0, fg); }
    }

    /// Adds a background behind everything drawn so far.
    pub fn plate(&mut self, pad: f32, r: f32, color: u32) {
        self.w += pad;
        self.h += pad;
        self.ops.insert(0, Op::Rect { x: 0.0, y: 0.0, w: self.w, h: self.h, r, color });
    }

    /// Returns (width, height, premultiplied BGRA), ready for a top-down DIB.
    pub fn rasterize(&self) -> (i32, i32, Vec<u8>) {
        let (w, h) = (self.w.ceil().max(1.0) as i32, self.h.ceil().max(1.0) as i32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        unsafe {
            let (mut bmp, mut g, mut fmt) = (null_mut(), null_mut(), null_mut());
            GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, Some(px.as_mut_ptr() as *const u8), &mut bmp);
            GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g);
            GdipSetSmoothingMode(g, SmoothingMode(4));
            GdipSetTextRenderingHint(g, TextRenderingHint(if self.crisp { 3 } else { 4 }));
            GdipStringFormatGetGenericTypographic(&mut fmt);
            for op in &self.ops {
                let mut brush = null_mut();
                match op {
                    Op::Rect { x, y, w, h, r, color } => {
                        GdipCreateSolidFill(*color, &mut brush);
                        let d = (r * 2.0).min(*w).min(*h);
                        if d < 1.0 {
                            GdipFillRectangle(g, brush as *mut GpBrush, *x, *y, *w, *h);
                        } else {
                            let mut p = null_mut();
                            GdipCreatePath(FillMode(0), &mut p);
                            GdipAddPathArc(p, *x, *y, d, d, 180.0, 90.0);
                            GdipAddPathArc(p, x + w - d, *y, d, d, 270.0, 90.0);
                            GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
                            GdipAddPathArc(p, *x, y + h - d, d, d, 90.0, 90.0);
                            GdipClosePathFigure(p);
                            GdipFillPath(g, brush as *mut GpBrush, p);
                            GdipDeletePath(p);
                        }
                    }
                    Op::Text { x, y, s, size, color } => {
                        if s.is_empty() { continue; }
                        GdipCreateSolidFill(*color, &mut brush);
                        let (fam, font) = self.font(*size);
                        let rc = RectF { X: *x, Y: *y, Width: 0.0, Height: 0.0 };
                        GdipDrawString(g, PCWSTR(s.as_ptr()), s.len() as i32, font, &rc, fmt, brush as *mut GpBrush);
                        GdipDeleteFont(font);
                        GdipDeleteFontFamily(fam);
                    }
                }
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeleteGraphics(g);
            GdipDisposeImage(bmp as *mut GpImage);
        }
        (w, h, px)
    }
}