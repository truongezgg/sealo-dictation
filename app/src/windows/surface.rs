//! A bitmap Windows can show, and letters drawn by GDI.
use crate::ffi::*;
use std::ptr::null_mut;

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub dc: H,
    pub bitmap: H,
    old: H,
    px: *mut u32,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let info = BITMAPINFOHEADER { size: 40, width: w, height: -h, planes: 1, bits: 32, ..Default::default() };
            let mut px = null_mut();
            let bitmap = CreateDIBSection(dc, &info, 0, &mut px, null_mut(), 0);
            assert!(!bitmap.is_null(), "no memory for a bitmap");
            Canvas { w, h, dc, bitmap, old: SelectObject(dc, bitmap), px: px.cast() }
        }
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.px, (self.w * self.h) as usize) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub struct Font(H);

impl Font {
    pub fn new(name: &str, size: f32, weight: i32, italic: bool) -> Font {
        const ANTIALIASED: u32 = 4;
        Font(unsafe { CreateFontW(-size.round() as i32, 0, 0, 0, weight, italic as u32, 0, 0, 1, 0, 0, ANTIALIASED, 0, wide(name).as_ptr()) })
    }

    pub fn handle(&self) -> H {
        self.0
    }

    pub fn measure(&self, text: &str) -> (i32, i32) {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let old = SelectObject(dc, self.0);
            let text: Vec<u16> = text.encode_utf16().collect();
            let mut size = POINT::default();
            GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
            SelectObject(dc, old);
            DeleteDC(dc);
            (size.x, size.y)
        }
    }

    /// How much of every pixel the letters cover: width, height, and a byte per pixel. One empty column on the left.
    pub fn mask(&self, text: &str) -> (i32, i32, Vec<u8>) {
        let (w, h) = self.measure(text);
        if w == 0 {
            return (0, 0, Vec::new());
        }
        let mut mask = Canvas::new(w + 4, h);
        unsafe {
            let old = SelectObject(mask.dc, self.0);
            SetTextColor(mask.dc, 0xffffff);
            SetBkMode(mask.dc, 1);
            let text: Vec<u16> = text.encode_utf16().collect();
            TextOutW(mask.dc, 1, 0, text.as_ptr(), text.len() as i32);
            GdiFlush();
            SelectObject(mask.dc, old);
        }
        (w + 4, h, mask.pixels().iter().map(|p| (p >> 8) as u8).collect())
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.0) };
    }
}
