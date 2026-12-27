//! A line of text blended into the bottom-right corner of each recorded frame.

use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Gdi::*;

pub struct Watermark { width: usize, height: usize, alpha: Vec<u8> }

impl Watermark {
    /// Draws the text once, sized for a frame of this height. None if there is nothing to draw.
    pub fn new(text: &str, frame_height: u32) -> Option<Watermark> {
        let text: Vec<u16> = text.trim().encode_utf16().take(80).collect();
        if text.is_empty() { return None; }
        unsafe {
            let dc = CreateCompatibleDC(HDC::default());
            let font = CreateFontW((frame_height / 30).max(14) as i32, 0, 0, 0, 600, 0, 0, 0,
                DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32,
                ANTIALIASED_QUALITY.0 as u32, 0, windows::core::w!("Segoe UI"));
            let old_font = SelectObject(dc, font);
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &text, &mut size);
            let (width, height) = (size.cx.max(1), size.cy.max(1));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let mark = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok().map(|bitmap| {
                let old = SelectObject(dc, bitmap);
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0x00FF_FFFF));
                let _ = TextOutW(dc, 0, 0, &text);
                let _ = GdiFlush();
                // White text on black: any colour channel is the coverage.
                let pixels = std::slice::from_raw_parts(bits as *const u8, (width * height * 4) as usize);
                let alpha = pixels.chunks_exact(4).map(|p| p[0]).collect();
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap);
                Watermark { width: width as usize, height: height as usize, alpha }
            });
            SelectObject(dc, old_font);
            let _ = DeleteObject(font);
            let _ = DeleteDC(dc);
            mark
        }
    }

    /// The height of the drawn line.
    pub fn line_height(&self) -> usize { self.height }

    /// Blends into a top-down BGRA frame: a dark shadow, then the text in white.
    pub fn apply(&self, frame: &mut [u8], w: usize, h: usize) {
        self.apply_at(frame, w, h, w.saturating_sub(self.width + h / 50), h.saturating_sub(self.height + h / 50));
    }

    /// The same with its top-left corner at a chosen place. White text, so the
    /// channel order of the frame does not matter.
    pub fn apply_at(&self, frame: &mut [u8], w: usize, h: usize, left: usize, top: usize) {
        for (offset, color) in [(2usize, 0u32), (0, 255)] {
            for y in 0..self.height.min(h.saturating_sub(top + offset)) {
                for x in 0..self.width.min(w.saturating_sub(left + offset)) {
                    let a = self.alpha[y * self.width + x] as u32 * 3 / 4;
                    if a == 0 { continue; }
                    let at = ((top + y + offset) * w + left + x + offset) * 4;
                    for c in &mut frame[at..at + 3] {
                        *c = ((*c as u32 * (255 - a) + color * a) / 255) as u8;
                    }
                }
            }
        }
    }
}
