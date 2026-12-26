use crate::settings::OverlaySettings;
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub color: u32,
}

/// Styles describe text here; the renderer repaints only when the content changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    pub lines: Vec<Vec<Span>>,
}

impl Canvas {
    pub fn new() -> Self {
        Canvas { lines: vec![Vec::new()] }
    }
    pub fn text(&mut self, text: &str, color: u32) {
        if let Some(line) = self.lines.last_mut() {
            line.push(Span { text: text.to_string(), color });
        }
    }
    pub fn new_line(&mut self) {
        self.lines.push(Vec::new());
    }
}

const PARGB32: i32 = 0x000E_200B;
const PAD: f32 = 8.0;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub struct Renderer {
    token: usize,
    dc: HDC,
    bitmap: Option<(HBITMAP, HGDIOBJ)>,
    bits: *mut c_void,
    pub width: i32,
    pub height: i32,
}

impl Renderer {
    pub fn new() -> Self {
        unsafe {
            let mut input: GdiplusStartupInput = std::mem::zeroed();
            input.GdiplusVersion = 1;
            let mut token = 0usize;
            let _ = GdiplusStartup(&mut token, &input, std::ptr::null_mut());
            Renderer { token, dc: CreateCompatibleDC(HDC::default()), bitmap: None, bits: std::ptr::null_mut(), width: 0, height: 0 }
        }
    }

    unsafe fn release_bitmap(&mut self) {
        if let Some((bmp, old)) = self.bitmap.take() {
            SelectObject(self.dc, old);
            let _ = DeleteObject(bmp);
        }
        self.bits = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }

    unsafe fn resize(&mut self, w: i32, h: i32) -> bool {
        if w == self.width && h == self.height && !self.bits.is_null() {
            return true;
        }
        self.release_bitmap();
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // The GdiPlus glob exports a constant named `Ok`, so the full path is needed.
        let std::result::Result::Ok(bmp) = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0) else {
            return false;
        };
        let old = SelectObject(self.dc, bmp);
        self.bitmap = Some((bmp, old));
        self.bits = bits;
        self.width = w;
        self.height = h;
        true
    }

    pub fn paint(&mut self, cfg: &OverlaySettings, canvas: &Canvas) -> bool {
        unsafe {
            let size = (cfg.font_size * cfg.ui_scale).clamp(8.0, 96.0);
            let name = wide(&cfg.font_family);
            let mut family: *mut GpFontFamily = std::ptr::null_mut();
            let _ = GdipCreateFontFamilyFromName(PCWSTR(name.as_ptr()), std::ptr::null_mut(), &mut family);
            if family.is_null() {
                let fallback = wide("Segoe UI");
                let _ = GdipCreateFontFamilyFromName(PCWSTR(fallback.as_ptr()), std::ptr::null_mut(), &mut family);
            }
            let mut font: *mut GpFont = std::ptr::null_mut();
            let _ = GdipCreateFont(family, size, i32::from(cfg.font_weight >= 600), UnitPixel, &mut font);
            let mut format: *mut GpStringFormat = std::ptr::null_mut();
            let _ = GdipStringFormatGetGenericTypographic(&mut format);
            // No wrapping, no clipping, and trailing spaces count towards the width.
            let _ = GdipSetStringFormatFlags(format, 0x1000 | 0x4000 | 0x0800);

            let mut measure: *mut GpGraphics = std::ptr::null_mut();
            let _ = GdipCreateFromHDC(self.dc, &mut measure);
            let zero = RectF { X: 0.0, Y: 0.0, Width: 0.0, Height: 0.0 };
            let widths: Vec<Vec<f32>> = canvas
                .lines
                .iter()
                .map(|line| {
                    line.iter()
                        .map(|span| {
                            let text = wide(&span.text);
                            let mut bounds = zero;
                            let (mut chars, mut lines) = (0, 0);
                            let _ = GdipMeasureString(measure, PCWSTR(text.as_ptr()), -1, font, &zero, format, &mut bounds, &mut chars, &mut lines);
                            bounds.Width
                        })
                        .collect()
                })
                .collect();
            let _ = GdipDeleteGraphics(measure);

            let longest = widths.iter().map(|l| l.iter().sum::<f32>()).fold(0.0, f32::max);
            let line_height = size * 1.4;
            let w = (longest + PAD * 2.0).ceil() as i32;
            let h = (line_height * canvas.lines.len() as f32 + PAD * 2.0).ceil() as i32;
            let ok = longest > 0.0 && self.resize(w, h);
            if ok {
                let mut image: *mut GpBitmap = std::ptr::null_mut();
                let _ = GdipCreateBitmapFromScan0(w, h, w * 4, PARGB32, Some(self.bits as *const u8), &mut image);
                let mut g: *mut GpGraphics = std::ptr::null_mut();
                let _ = GdipGetImageGraphicsContext(image as *mut GpImage, &mut g);
                let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                let _ = GdipSetTextRenderingHint(g, if cfg.crisp { TextRenderingHintSingleBitPerPixelGridFit } else { TextRenderingHintAntiAliasGridFit });
                let plate = (cfg.plate_opacity.clamp(0.0, 1.0) * 255.0) as u32;
                let _ = GdipGraphicsClear(g, (plate << 24) | 0x0014_0F1F);
                for (row, (line, sizes)) in canvas.lines.iter().zip(&widths).enumerate() {
                    let mut x = w as f32 - PAD - sizes.iter().sum::<f32>();
                    let y = PAD + row as f32 * line_height;
                    for (span, width) in line.iter().zip(sizes) {
                        let mut brush: *mut GpSolidFill = std::ptr::null_mut();
                        let _ = GdipCreateSolidFill(span.color, &mut brush);
                        let text = wide(&span.text);
                        let rect = RectF { X: x, Y: y, Width: 0.0, Height: 0.0 };
                        let _ = GdipDrawString(g, PCWSTR(text.as_ptr()), -1, font, &rect, format, brush as *mut GpBrush);
                        let _ = GdipDeleteBrush(brush as *mut GpBrush);
                        x += width;
                    }
                }
                let _ = GdipDeleteGraphics(g);
                let _ = GdipDisposeImage(image as *mut GpImage);
                let _ = GdiFlush();
            }
            let _ = GdipDeleteFont(font);
            let _ = GdipDeleteFontFamily(family);
            ok
        }
    }

    pub fn present(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) {
        if self.bits.is_null() {
            return;
        }
        let position = POINT { x, y };
        let size = SIZE { cx: self.width, cy: self.height };
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe {
            let _ = UpdateLayeredWindow(hwnd, HDC::default(), Some(&position), Some(&size), self.dc, Some(&source), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            self.release_bitmap();
            let _ = DeleteDC(self.dc);
            GdiplusShutdown(self.token);
        }
    }
}