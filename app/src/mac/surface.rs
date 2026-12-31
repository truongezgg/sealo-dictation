//! Pixels in memory, and letters drawn by Core Text. Signs come from SF Symbols, through the Swift side.
use std::ffi::{CString, c_char, c_void};
use std::ptr::null;
use std::sync::OnceLock;

type Ref = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    static kCFBooleanTrue: Ref;
    fn CFRelease(object: Ref);
    fn CFStringCreateWithBytes(allocator: Ref, bytes: *const u8, len: isize, encoding: u32, external: u8) -> Ref;
    fn CFDictionaryCreate(allocator: Ref, keys: *const Ref, values: *const Ref, count: isize, key_calls: *const c_void, value_calls: *const c_void) -> Ref;
    fn CFAttributedStringCreate(allocator: Ref, text: Ref, attributes: Ref) -> Ref;
}
#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontAttributeName: Ref;
    static kCTForegroundColorFromContextAttributeName: Ref;
    fn CTFontCreateUIFontForLanguage(kind: u32, size: f64, language: Ref) -> Ref;
    fn CTLineCreateWithAttributedString(text: Ref) -> Ref;
    fn CTLineGetTypographicBounds(line: Ref, ascent: *mut f64, descent: *mut f64, leading: *mut f64) -> f64;
    fn CTLineDraw(line: Ref, context: Ref);
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceGray() -> Ref;
    fn CGBitmapContextCreate(data: *mut u8, w: usize, h: usize, bits: usize, row: usize, space: Ref, info: u32) -> Ref;
    fn CGContextSetGrayFillColor(context: Ref, gray: f64, alpha: f64);
    fn CGContextSetTextPosition(context: Ref, x: f64, y: f64);
}

/// Draws an SF Symbol of a point size into the middle of a square of bytes.
pub type DrawSymbol = extern "C" fn(name: *const c_char, points: f32, out: *mut u8, side: i32);
pub static SYMBOLS: OnceLock<DrawSymbol> = OnceLock::new();

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    px: Vec<u32>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        Canvas { w, h, px: vec![0; (w * h) as usize] }
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        &mut self.px
    }
}

/// `font` is null for the font of signs.
pub struct Font {
    font: Ref,
    size: f32,
}

impl Font {
    pub fn new(name: &str, size: f32, weight: i32, _italic: bool) -> Font {
        const SYSTEM: u32 = 2;
        const BOLD: u32 = 3;
        let font = if name == crate::system::SIGN_FONT { null() } else { unsafe { CTFontCreateUIFontForLanguage(if weight >= 600 { BOLD } else { SYSTEM }, size as f64, null()) } };
        Font { font, size }
    }

    /// Lines are as tall as those of Segoe UI, which the pages were laid out with.
    fn height(&self) -> i32 {
        (self.size * 1.33).ceil() as i32
    }

    fn line<R>(&self, text: &str, with: impl FnOnce(Ref) -> R) -> R {
        unsafe {
            const UTF8: u32 = 0x0800_0100;
            let string = CFStringCreateWithBytes(null(), text.as_ptr(), text.len() as isize, UTF8, 0);
            let (keys, values) = ([kCTFontAttributeName, kCTForegroundColorFromContextAttributeName], [self.font, kCFBooleanTrue]);
            let attributes = CFDictionaryCreate(null(), keys.as_ptr(), values.as_ptr(), 2, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
            let rich = CFAttributedStringCreate(null(), string, attributes);
            let line = CTLineCreateWithAttributedString(rich);
            let result = with(line);
            [line, rich, attributes, string].into_iter().for_each(|r| CFRelease(r));
            result
        }
    }

    pub fn measure(&self, text: &str) -> (i32, i32) {
        if text.is_empty() {
            return (0, self.height());
        }
        if self.font.is_null() {
            let side = (self.size * 1.3).ceil() as i32;
            return (side, side);
        }
        let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
        (self.line(text, |line| unsafe { CTLineGetTypographicBounds(line, &mut a, &mut b, &mut c) }).ceil() as i32, self.height())
    }

    /// How much of every pixel the letters cover: width, height, and a byte per pixel. One empty column on the left.
    pub fn mask(&self, text: &str) -> (i32, i32, Vec<u8>) {
        let (w, h) = self.measure(text);
        if w == 0 {
            return (0, 0, Vec::new());
        }
        if self.font.is_null() {
            let mut bytes = vec![0u8; (w * h) as usize];
            if let (Some(draw), Ok(name)) = (SYMBOLS.get(), CString::new(symbol(text))) {
                draw(name.as_ptr(), self.size, bytes.as_mut_ptr(), w);
            }
            return (w, h, bytes);
        }
        let w = w + 4;
        let mut bytes = vec![0u8; (w * h) as usize];
        self.line(text, |line| unsafe {
            let gray = CGColorSpaceCreateDeviceGray();
            let context = CGBitmapContextCreate(bytes.as_mut_ptr(), w as usize, h as usize, 8, w as usize, gray, 0);
            if !context.is_null() {
                CGContextSetGrayFillColor(context, 1.0, 1.0);
                CGContextSetTextPosition(context, 1.0, h as f64 - (self.size as f64 * 1.06).round());
                CTLineDraw(line, context);
                CFRelease(context);
            }
            CFRelease(gray);
        });
        (w, h, bytes)
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        if !self.font.is_null() {
            unsafe { CFRelease(self.font) };
        }
    }
}

/// The pages name their signs by the letters of Windows' symbol font.
fn symbol(sign: &str) -> &'static str {
    match sign {
        "\u{e720}" => "mic",
        "\u{e790}" => "paintpalette",
        "\u{e82d}" => "character.book.closed",
        "\u{e896}" => "arrow.down.circle",
        "\u{e713}" => "gearshape",
        "\u{e721}" => "magnifyingglass",
        "\u{e76b}" => "chevron.left",
        "\u{e76c}" => "chevron.right",
        _ => "questionmark",
    }
}
