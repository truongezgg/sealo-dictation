//! A small software canvas: premultiplied BGRA pixels, shapes by signed distance. The bitmap and the letters come from the system.
#[cfg_attr(windows, path = "windows/surface.rs")]
#[cfg_attr(target_os = "macos", path = "mac/surface.rs")]
mod surface;
pub use surface::{Canvas, Font};

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    [16, 8, 0].iter().fold(0, |out, &s| {
        let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32);
        out | ((x + (y - x) * t + 0.5) as u32) << s
    })
}

/// Distance from a point to a rounded box given by its centre and half size; negative inside.
pub fn box_distance(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let (x, y) = ((px - cx).abs() - hw + r, (py - cy).abs() - hh + r);
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - r
}

/// How much of a pixel a shape covers, from the distance at its centre.
pub fn cover(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

impl Canvas {
    /// Paints `shade(x, y)` = (colour, opacity) over the pixels of a box; x and y are pixel centres.
    pub fn paint(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, shade: impl Fn(f32, f32) -> (u32, f32)) {
        let (w, h) = (self.w, self.h);
        let (left, right) = ((x0.floor() as i32).clamp(0, w), (x1.ceil() as i32).clamp(0, w));
        let px = self.pixels();
        for y in (y0.floor() as i32).clamp(0, h)..(y1.ceil() as i32).clamp(0, h) {
            for x in left..right {
                let (color, alpha) = shade(x as f32 + 0.5, y as f32 + 0.5);
                if alpha > 0.002 {
                    let at = &mut px[(y * w + x) as usize];
                    *at = over(*at, color, alpha.min(1.0));
                }
            }
        }
    }

    pub fn round(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32, alpha: f32) {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        self.paint(x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0, |px, py| (color, alpha * cover(box_distance(px, py, cx, cy, w / 2.0, h / 2.0, r))));
    }

    pub fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, color: u32, alpha: f32) {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        self.paint(x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0, |px, py| {
            let d = box_distance(px, py, cx, cy, w / 2.0, h / 2.0, r);
            (color, alpha * cover((d + width / 2.0).abs() - width / 2.0))
        });
    }

    /// Another canvas on top of this one, with its top left corner at (x, y).
    pub fn stamp(&mut self, from: &mut Canvas, x: i32, y: i32) {
        let (w, h, fw) = (self.w, self.h, from.w);
        for row in 0..from.h.min(h - y) {
            for column in 0..fw.min(w - x) {
                let p = from.pixels()[(row * fw + column) as usize];
                let under = &mut self.pixels()[((y + row) * w + x + column) as usize];
                let keep = 255 - (p >> 24);
                *under = [24, 16, 8, 0].iter().fold(0, |out, &k| out | ((p >> k & 255) + (*under >> k & 255) * keep / 255).min(255) << k);
            }
        }
    }

    /// Text with its top left corner at (x, y).
    pub fn text(&mut self, font: &Font, text: &str, x: f32, y: f32, color: u32, alpha: f32) {
        let (mw, mh, mask) = font.mask(text);
        let (x, y) = (x.round() as i32 - 1, y.round() as i32);
        self.paint(x as f32, y as f32, (x + mw) as f32, (y + mh) as f32, |px, py| {
            (color, mask[((py as i32 - y) * mw + px as i32 - x) as usize] as f32 / 255.0 * alpha)
        });
    }
}

fn over(under: u32, color: u32, alpha: f32) -> u32 {
    let keep = 1.0 - alpha;
    let channel = |s: u32, c: u32| (((under >> s & 255) as f32 * keep + c as f32 * alpha + 0.5) as u32).min(255) << s;
    channel(24, 255) | channel(16, color >> 16 & 255) | channel(8, color >> 8 & 255) | channel(0, color & 255)
}
