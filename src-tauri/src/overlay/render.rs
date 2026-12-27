use std::{cell::RefCell, collections::HashMap, ptr::null_mut, sync::Once};
use windows::Win32::Foundation::{COLORREF, HANDLE, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW, DeleteDC, DeleteObject, GdiFlush,
    GetTextExtentPoint32W, SelectObject, SetBkMode, SetTextColor, TextOutW, ANTIALIASED_QUALITY, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DEFAULT_CHARSET, DIB_RGB_COLORS, HDC, HFONT, LOGFONTW, NONANTIALIASED_QUALITY,
    TRANSPARENT,
};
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
    Text { x: f32, y: f32, s: Vec<u16>, size: i32, color: u32, bold: bool },
}

/// Text is measured and drawn by GDI with the same font handles.
/// Rectangles are drawn by GDI+.
pub struct Canvas {
    ops: Vec<Op>,
    /// Clickable areas (x, y, w, h, code) of the quick filter controls.
    pub zones: Vec<(f32, f32, f32, f32, u8)>,

    w: f32,
    h: f32,
    face: [u16; 32],
    bold: bool,
    crisp: bool,
    dc: HDC,
    fonts: RefCell<HashMap<(i32, bool), HFONT>>,
}

impl Canvas {
    pub fn new(family: &str, bold: bool, crisp: bool) -> Self {
        startup();
        let mut face = [0u16; 32];
        // The last element stays zero as the terminator.
        for (slot, c) in face.iter_mut().take(31).zip(family.encode_utf16()) {
            *slot = c;

        }
        let dc = unsafe { CreateCompatibleDC(HDC::default()) };
        Self { ops: Vec::new(), zones: Vec::new(), w: 0.0, h: 0.0, face, bold, crisp, dc, fonts: Default::default() }
    }

    fn pixel_size(size: f32) -> i32 {
        size.round().max(6.0) as i32
    }

    fn font(&self, size: i32, bold: bool) -> HFONT {
        *self.fonts.borrow_mut().entry((size, bold)).or_insert_with(|| {
            let font = LOGFONTW {
                lfHeight: -size,
                lfWeight: if bold { 700 } else { 400 },
                lfCharSet: DEFAULT_CHARSET,
                lfQuality: if self.crisp { NONANTIALIASED_QUALITY } else { ANTIALIASED_QUALITY },

                lfFaceName: self.face,
                ..Default::default()
            };
            unsafe { CreateFontIndirectW(&font) }
        })
    }

    fn extent(&self, s: &[u16], size: i32, bold: bool) -> (i32, i32) {
        if s.is_empty() { return (0, 0); }
        let font = self.font(size, bold);
        let mut out = SIZE::default();
        unsafe {
            SelectObject(self.dc, font);
            let _ = GetTextExtentPoint32W(self.dc, s, &mut out);
        }
        (out.cx, out.cy)

    }

    /// Pixel width and height of a string.
    pub fn measure(&self, s: &str, size: f32) -> (f32, f32) {
        self.measure_weight(s, size, self.bold)
    }

    pub fn measure_weight(&self, s: &str, size: f32, bold: bool) -> (f32, f32) {
        let (w, h) = self.extent(&wide(s), Self::pixel_size(size), bold);
        (w as f32, h as f32)
    }

    fn include(&mut self, right: f32, bottom: f32) {
        self.w = self.w.max(right);
        self.h = self.h.max(bottom);
    }

    /// Makes the canvas at least as large as the layout.
    pub fn reserve(&mut self, w: f32, h: f32) {
        self.include(w, h);

    }

    /// Final size in pixels.
    pub fn size(&self) -> (i32, i32) {
        (self.w.ceil().max(1.0) as i32, self.h.ceil().max(1.0) as i32)
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        self.include(x + w, y + h);
        self.ops.push(Op::Rect { x, y, w, h, r, color });
    }

    pub fn text(&mut self, x: f32, y: f32, s: &str, size: f32, color: u32) {
        self.text_weight(x, y, s, size, color, self.bold);
    }

    pub fn text_weight(&mut self, x: f32, y: f32, s: &str, size: f32, color: u32, bold: bool) {
        if s.is_empty() { return; }
        let (s, size) = (wide(s), Self::pixel_size(size));
        let (w, h) = self.extent(&s, size, bold);

        self.include(x + w as f32, y + h as f32);
        self.ops.push(Op::Text { x, y, s, size, color, bold });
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

    /// Adds a background behind everything, covering the whole canvas.
    pub fn plate(&mut self, r: f32, color: u32) {
        let (w, h) = self.size();
        self.ops.insert(0, Op::Rect { x: 0.0, y: 0.0, w: w as f32, h: h as f32, r, color });
    }

    /// Moves everything right and widens the canvas by the same amount on both sides.
    pub fn shift(&mut self, dx: f32) {
        if dx <= 0.0 { return; }
        for op in &mut self.ops {
            match op {
                Op::Rect { x, .. } | Op::Text { x, .. } => *x += dx,
            }
        }
        for zone in &mut self.zones { zone.0 += dx; }
        self.w += dx * 2.0;
    }

    /// Returns (width, height, premultiplied BGRA), ready for a top-down DIB.
    pub fn rasterize(&self) -> (i32, i32, Vec<u8>) {
        let (w, h) = self.size();
        let mut px = vec![0u8; (w * h * 4) as usize];
        self.draw_rects(w, h, &mut px);
        for op in &self.ops {
            if let Op::Text { x, y, s, size, color, bold } = op {
                self.draw_text(&mut px, (w, h), (x.round() as i32, y.round() as i32), s, (*size, *bold), *color);

            }
        }
        (w, h, px)
    }

    fn draw_rects(&self, w: i32, h: i32, px: &mut [u8]) {
        unsafe {
            let (mut bmp, mut g) = (null_mut(), null_mut());
            GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, Some(px.as_mut_ptr() as *const u8), &mut bmp);
            GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g);
            GdipSetSmoothingMode(g, SmoothingMode(4));
            for op in &self.ops {
                let Op::Rect { x, y, w, h, r, color } = op else { continue };
                let mut brush = null_mut();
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
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeleteGraphics(g);

            GdipDisposeImage(bmp as *mut GpImage);
        }
    }

    /// GDI does not write alpha, so the text is drawn white on black and used as
    /// a coverage mask for the requested colour.
    fn draw_text(&self, px: &mut [u8], (w, h): (i32, i32), (x, y): (i32, i32), s: &[u16], (size, bold): (i32, bool), color: u32) {
        let (tw, th) = self.extent(s, size, bold);
        if tw <= 0 || th <= 0 { return; }
        // Room for glyphs that reach beyond their advance width.
        let margin = (th / 4).max(2);
        let (bw, bh) = (tw + margin * 2, th);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bw, biHeight: -bh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,

                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mut bits = std::ptr::null_mut();
            // Spelled out because the GdiPlus glob import has its own constant named `Ok`.
            let std::result::Result::Ok(bmp) =
                CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0)
            else {
                return;
            };
            let old = SelectObject(self.dc, bmp);
            SelectObject(self.dc, self.font(size, bold));
            SetTextColor(self.dc, COLORREF(0x00FF_FFFF));
            SetBkMode(self.dc, TRANSPARENT);

            let _ = TextOutW(self.dc, margin, 0, s);
            let _ = GdiFlush();

            let mask = std::slice::from_raw_parts(bits as *const u8, (bw * bh * 4) as usize);
            let [b, g, r, alpha] = color.to_le_bytes().map(u32::from);
            for my in 0..bh {
                let py = y + my;
                if py < 0 || py >= h { continue; }
                for mx in 0..bw {
                    let pxx = x - margin + mx;
                    if pxx < 0 || pxx >= w { continue; }
                    let coverage = mask[((my * bw + mx) * 4 + 1) as usize] as u32;
                    let a = coverage * alpha / 255;
                    if a == 0 { continue; }
                    let at = ((py * w + pxx) * 4) as usize;
                    for (out, source) in px[at..at + 4].iter_mut().zip([b, g, r, 255]) {

                        *out = ((source * a + *out as u32 * (255 - a)) / 255) as u8;
                    }
                }
            }

            SelectObject(self.dc, old);
            let _ = DeleteObject(bmp);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            for font in self.fonts.get_mut().values() {

                let _ = DeleteObject(*font);
            }
        }
    }
}
