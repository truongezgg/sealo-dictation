//! The themes' icons: 48 x 48 pictures in icons.bin (straight RGBA), one after the other.
use crate::canvas::Canvas;
use crate::ffi::*;

const SIZE: usize = 48;
static PICTURES: &[u8] = include_bytes!("../icons.bin");
const COUNT: usize = 6;

/// The colour (0xRRGGBB) and opacity of picture `i` over a box of source pixels.
fn average(i: usize, x0: f32, y0: f32, x1: f32, y1: f32) -> (u32, f32) {
    let (mut sum, mut area) = ([0.0f32; 4], 0.0);
    for y in y0 as usize..(y1.ceil() as usize).min(SIZE) {
        let high = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).max(0.0);
        for x in x0 as usize..(x1.ceil() as usize).min(SIZE) {
            let part = high * (x1.min(x as f32 + 1.0) - x0.max(x as f32)).max(0.0);
            let px = &PICTURES[((i * SIZE + y) * SIZE + x) * 4..][..4];
            let a = px[3] as f32 / 255.0 * part;
            for k in 0..3 {
                sum[k] += px[k] as f32 * a;
            }
            sum[3] += a;
            area += part;
        }
    }
    let byte = |k: usize| (sum[k] / sum[3].max(1e-6) + 0.5) as u32;
    (byte(0) << 16 | byte(1) << 8 | byte(2), sum[3] / area.max(1e-6))
}

pub fn draw(c: &mut Canvas, i: usize, x: f32, y: f32, size: f32) {
    let (x, y, size) = (x.round(), y.round(), size.round());
    let step = SIZE as f32 / size;
    c.paint(x, y, x + size, y + size, |px, py| {
        let (u, v) = ((px - 0.5 - x) * step, (py - 0.5 - y) * step);
        average(i.min(COUNT - 1), u, v, u + step, v + step)
    });
}

/// Picture `i` as a Windows icon.
pub fn icon(i: usize, size: i32) -> H {
    let mut c = Canvas::new(size, size);
    let step = SIZE as f32 / size as f32;
    for y in 0..size {
        for x in 0..size {
            let (u, v) = (x as f32 * step, y as f32 * step);
            let (color, alpha) = average(i.min(COUNT - 1), u, v, u + step, v + step);
            c.pixels()[(y * size + x) as usize] = ((alpha * 255.0 + 0.5) as u32) << 24 | color;
        }
    }
    unsafe {
        let blank = vec![0u8; (size * size) as usize];
        let mask = CreateBitmap(size, size, 1, 1, blank.as_ptr());
        let icon = CreateIconIndirect(&ICONINFO { icon: 1, x: 0, y: 0, mask, color: c.bitmap });
        DeleteObject(mask);
        icon
    }
}
