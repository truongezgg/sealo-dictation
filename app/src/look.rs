//! What Sealo looks like: six themes, each with its own bar, all drawn from the loudness of the voice.
use crate::canvas::*;
use std::f32::consts::PI;

/// The colours of a theme's settings window, and of the text on its bar.
pub struct Palette {
    /// Vietnamese, English.
    pub name: [&'static str; 2],
    pub back: u32,
    pub back_light: u32,
    pub line: u32,
    /// Buttons and switches.
    pub body: u32,
    pub text: u32,
    pub dim: u32,
    /// Text on the bar.
    ink: u32,
}

pub const PALETTES: [Palette; 6] = [
    Palette { name: ["Kính", "Glass"], back: 0xdde1f6, back_light: 0xf5f5fe, line: 0x7280ee, body: 0x7a6cf0, text: 0x2b2f4a, dim: 0x6f7594, ink: 0xffffff },
    Palette { name: ["Đen", "Black"], back: 0x08080a, back_light: 0x18181c, line: 0xf2f2f5, body: 0xf26a21, text: 0xf5f5f7, dim: 0x8f8f98, ink: 0xffffff },
    Palette { name: ["Mặt cười", "Smiley"], back: 0xf8ece8, back_light: 0xfffaf8, line: 0xf08878, body: 0xf0695a, text: 0x3a2b2a, dim: 0x937c78, ink: 0x3a2b2a },
    Palette { name: ["Pixel", "Pixel"], back: 0x11133a, back_light: 0x1c1f55, line: 0x7f8cf0, body: 0x2c9f55, text: 0xf2f4ff, dim: 0x979dd0, ink: 0xf2f4ff },
    Palette { name: ["Quả cầu", "Orb"], back: 0x030a24, back_light: 0x0b1b4a, line: 0x43c8ff, body: 0x7f49ea, text: 0xeef4ff, dim: 0x8494c4, ink: 0xeef4ff },
    Palette { name: ["Đất nặn", "Clay"], back: 0xa9d9c5, back_light: 0xcdeee0, line: 0xdd7a52, body: 0xe37e56, text: 0x20402f, dim: 0x4d7364, ink: 0x24493c },
];

pub const BAR_W: f32 = 356.0;
pub const BAR_H: f32 = 92.0;
const EDGE: f32 = 18.0; // room for the shadow

#[derive(Clone, PartialEq)]
pub enum Mode {
    Opening,
    Listening,
    Working,
    Done,
    Failed(String),
}

pub const LINE_W: f32 = 600.0;
pub const LINE_H: f32 = 36.0;

/// The words so far on one line; when they do not fit, the newest stay and the oldest fade out on the left.
pub fn line(c: &mut Canvas, theme: usize, s: f32, font: &Font, text: &str) {
    let p = &PALETTES[theme];
    c.pixels().fill(0);
    let from = text.char_indices().rev().nth(130).map_or(0, |(i, _)| i);
    let text = &text[from..];
    let (tw, th) = font.measure(text);
    let (tw, pad, most) = (tw as f32, 16.0 * s, (LINE_W - 40.0) * s);
    let (w, h) = (tw.min(most) + 2.0 * pad, 32.0 * s);
    let (x, y) = ((LINE_W * s - w) / 2.0, 2.0 * s);
    let round = if theme == 3 { 0.0 } else { h / 2.0 };
    let ground = mix(p.back, p.back_light, 0.5);
    let inside = |px: f32, py: f32| cover(box_distance(px, py, x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0, round));
    c.round(x, y, w, h, round, ground, 0.95);
    c.text(font, text, x + pad + (tw.min(most) - tw), y + (h - th as f32) / 2.0, p.text, 1.0);
    if tw > most {
        c.paint(x, y, x + pad + 26.0 * s, y + h, |px, py| (ground, inside(px, py) * ((x + pad + 26.0 * s - px) / (26.0 * s)).clamp(0.0, 1.0)));
        let wide = c.w;
        for (i, dot) in c.pixels().iter_mut().enumerate() {
            let (px, py) = ((i as i32 % wide) as f32 + 0.5, (i as i32 / wide) as f32 + 0.5);
            if px < x + pad && inside(px, py) <= 0.0 {
                *dot = 0;
            }
        }
    }
    c.outline(x, y, w, h, round, s.max(1.0), p.line, 0.35);
}

/// One picture of the bar being drawn.
struct Scene<'a> {
    c: &'a mut Canvas,
    s: f32,
    mode: &'a Mode,
    t: f32,
    level: f32,
    // the pill, and its middle line
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    cy: f32,
    /// The centre of the badge on the left, and the stretch where the voice shows.
    badge: f32,
    x0: f32,
    x1: f32,
}

/// Is a point of the bar's window on the cross?
pub fn on_cross(x: f32, y: f32, s: f32) -> bool {
    (x / s - (BAR_W - EDGE - 23.0)).hypot(y / s - (BAR_H / 2.0 - 4.0)) < 13.0
}

/// The whole bar. `t`: seconds in this mode, `level`: loudness 0..1, `cross`: the button that drops the sentence, if any, and
/// whether the mouse is on it.
pub fn bar(c: &mut Canvas, theme: usize, s: f32, font: &Font, mode: &Mode, t: f32, level: f32, seconds: u32, cross: Option<bool>) {
    c.pixels().fill(0);
    let (x, y, w, h) = (EDGE * s, (EDGE - 4.0) * s, (BAR_W - 2.0 * EDGE) * s, (BAR_H - 2.0 * EDGE) * s);
    let level = if *mode == Mode::Listening { level } else { 0.0 };
    let mut k = Scene { c, s, mode, t, level, x, y, w, h, cy: y + h / 2.0, badge: x + 34.0 * s, x0: x + 62.0 * s, x1: x + w - 94.0 * s };
    let failed = if let Mode::Failed(why) = mode { Some(why) } else { None };
    let alive = failed.is_none();
    match theme {
        0 => k.glass(alive),
        1 => k.black(alive),
        2 => k.smile(alive),
        3 => k.pixel(alive, seconds),
        4 => k.orb(alive),
        _ => k.clay(alive),
    }
    let ink = PALETTES[theme].ink;
    // six dots to take the bar by
    for i in 0..6 {
        let (dx, dy) = ((i % 2) as f32 * 4.0, (i / 2) as f32 * 5.0);
        k.c.round(x + (7.0 + dx) * s, k.cy + (dy - 6.0) * s, 2.0 * s, 2.0 * s, s, ink, 0.5);
    }
    if let Some(hot) = cross {
        let (cx, cy) = (x + w - 23.0 * s, k.cy);
        let (arm, half) = if theme == 3 { (6.0 * s, 1.5 * s) } else { (4.8 * s, 0.85 * s) };
        k.c.round(cx - 11.0 * s, cy - 11.0 * s, 22.0 * s, 22.0 * s, if theme == 3 { 0.0 } else { 11.0 * s }, if hot { 0xe5484d } else { ink }, if hot { 1.0 } else { 0.14 });
        k.c.paint(cx - 8.0 * s, cy - 8.0 * s, cx + 8.0 * s, cy + 8.0 * s, |px, py| {
            let (a, b) = ((px - cx + py - cy) * 0.7071, (px - cx - py + cy) * 0.7071);
            let d = box_distance(a, b, 0.0, 0.0, arm, half, half).min(box_distance(b, a, 0.0, 0.0, arm, half, half));
            (if hot { 0xffffff } else { ink }, cover(d) * if hot { 1.0 } else { 0.8 })
        });
    }
    if let Some(why) = failed {
        let (_, th) = font.measure(why);
        k.c.text(font, why, x + 62.0 * s, k.cy - th as f32 / 2.0, ink, 1.0);
    } else if theme != 3 {
        k.c.round(x + w - 84.0 * s, k.cy - 10.0 * s, s.max(1.0), 20.0 * s, 0.0, ink, 0.3);
        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
        let (tw, th) = font.measure(&time);
        k.c.text(font, &time, x + w - 44.0 * s - tw as f32, k.cy - th as f32 / 2.0, ink, if *mode == Mode::Listening { 1.0 } else { 0.6 });
    }
}

/// Colour along a row of stops, `u` in 0..1.
fn ramp(stops: &[u32], u: f32) -> u32 {
    let at = u.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (at as usize).min(stops.len() - 2);
    mix(stops[i], stops[i + 1], at - i as f32)
}

/// Distance to a microphone centred on the origin (about 24 units tall): (its head, its stand).
fn microphone(x: f32, y: f32) -> (f32, f32) {
    let head = box_distance(x, y, 0.0, -4.0, 4.2, 7.2, 4.2);
    let cup = if y > -3.0 { (x.hypot(y + 3.0) - 8.2).abs() - 1.1 } else { (x.abs() - 8.2).hypot(y + 3.0) - 1.1 };
    let stand = box_distance(x, y, 0.0, 8.0, 1.1, 3.2, 0.6).min(box_distance(x, y, 0.0, 11.4, 5.0, 1.1, 1.1));
    (head, cup.min(stand))
}

impl Scene<'_> {
    /// How strongly the voice shows at `u` along the bar, 0..1, in every mode.
    fn voice(&self, u: f32) -> f32 {
        let t = self.t;
        match self.mode {
            Mode::Listening => {
                let ripple = 0.62 + 0.24 * (t * 11.0 + u * 13.0).sin() + 0.2 * (t * 7.3 - u * 21.0).sin();
                (0.05 + self.level * (u * PI).sin().max(0.0).powf(0.8) * ripple).clamp(0.0, 1.0)
            }
            Mode::Working => 0.05 + 0.42 * (-((u - ((t * 0.95).fract() * 1.4 - 0.2)) / 0.13).powi(2)).exp(),
            Mode::Done => 0.05 + 0.4 * (-t * 9.0).exp() * (u * PI).sin(),
            _ => 0.04,
        }
    }

    fn shadow(&mut self, color: u32, alpha: f32) {
        let (cx, cy, w, h, s) = (self.x + self.w / 2.0, self.cy + 5.0 * self.s, self.w / 2.0, self.h / 2.0, self.s);
        self.c.paint(0.0, 0.0, BAR_W * s, BAR_H * s, |px, py| (color, alpha * (-(box_distance(px, py, cx, cy, w, h, h).max(0.0) / (7.0 * s)).powi(2)).exp()));
    }

    /// The pill, filled by `shade(u, v, depth)`: place in 0..1 and distance from the edge in units.
    fn pill(&mut self, alpha: f32, shade: impl Fn(f32, f32, f32) -> u32) {
        let (x, y, w, h, s) = (self.x, self.y, self.w, self.h, self.s);
        self.c.paint(x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0, |px, py| {
            let d = box_distance(px, py, x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0, h / 2.0);
            (shade((px - x) / w, (py - y) / h, -d / s), alpha * cover(d))
        });
    }

    fn microphone(&mut self, size: f32, shade: impl Fn(bool, f32, f32) -> u32, alpha: f32) {
        let (cx, cy, k) = (self.badge, self.cy, self.s * size);
        self.c.paint(cx - 12.0 * k, cy - 14.0 * k, cx + 12.0 * k, cy + 15.0 * k, |px, py| {
            let (x, y) = ((px - cx) / k, (py - cy) / k);
            let (head, stand) = microphone(x, y);
            (shade(head < stand, x, y), alpha * cover(head.min(stand) * k))
        });
    }

    /// Three short strokes beside the badge while the voice is loud.
    fn rays(&mut self, dx: f32, dy: f32, color: u32) {
        let alpha = ((self.level - 0.25) * 4.0).clamp(0.0, 1.0);
        let (cx, cy, s) = (self.badge + dx * self.s, self.cy + dy * self.s, self.s);
        for angle in [-0.95f32, -0.45, 0.05] {
            let (ax, ay) = (angle.cos(), angle.sin());
            self.c.paint(cx - 2.0 * s, cy - 20.0 * s, cx + 20.0 * s, cy + 10.0 * s, |px, py| {
                let (x, y) = (px - cx, py - cy);
                let along = (x * ax + y * ay).clamp(9.0 * s, 14.0 * s);
                (color, alpha * cover((x - along * ax).hypot(y - along * ay) - 1.3 * s))
            });
        }
    }

    // --- 0: glass with a ribbon of northern light ---

    fn glass(&mut self, alive: bool) {
        const LIGHT: [u32; 4] = [0x1fb2ff, 0x3f5cff, 0x8a3dff, 0xff5fd6];
        self.shadow(0x5a4fc0, 0.3);
        self.pill(0.88, |u, v, depth| {
            let base = ramp(&[0x86bdf0, 0x8f97e6, 0xa98be6, 0xd391dd], u);
            let sheen = 0.34 * (1.0 - v * 2.2).max(0.0) + 0.6 * (v - 0.72).max(0.0);
            mix(mix(base, 0xffffff, sheen), 0xffffff, 0.75 * (-(depth / 2.6).powi(2)).exp())
        });
        self.c.outline(self.x, self.y, self.w, self.h, self.h / 2.0, 1.4 * self.s, 0xffffff, 0.85);
        self.microphone(0.92, |_, _, _| 0xffffff, if alive { 1.0 } else { 0.6 });
        if !alive {
            return;
        }
        let (x0, x1, cy, s, t) = (self.x0, self.x1, self.cy, self.s, self.t);
        for (phase, thick, alpha) in [(2.1f32, 0.8, 0.6), (0.0, 1.0, 1.0)] {
            for column in x0 as i32..x1 as i32 {
                let u = ((column as f32 + 0.5 - x0) / (x1 - x0)).clamp(0.0, 1.0);
                let (loud, ends) = (self.voice(u), (u * PI).sin().max(0.0).powf(0.6));
                let mid = cy + (1.5 + 17.0 * loud) * s * ends * (u * 6.6 + phase - t * 4.2).sin();
                let half = (1.0 + 7.5 * loud * (0.55 + 0.45 * (u * 5.0 + phase * 2.0 + t * 2.6).sin())) * s * thick * ends;
                let color = ramp(&LIGHT, u);
                self.c.paint(column as f32, cy - 26.0 * s, column as f32 + 1.0, cy + 26.0 * s, |_, py| {
                    let d = (py - mid).abs() - half;
                    let rim = (-((py - mid + half) / (1.6 * s)).powi(2)).exp();
                    let glow = 0.4 * (-(d.max(0.0) / (4.0 * s)).powi(2)).exp();
                    (mix(color, 0xffffff, 0.9 * rim), alpha * ends.sqrt() * cover(d).max(glow))
                });
            }
        }
    }

    // --- 1: black, white bars, an orange dot ---

    fn black(&mut self, alive: bool) {
        self.shadow(0x000000, 0.3);
        self.pill(1.0, |_, _, _| 0x050506);
        self.badge -= 3.0 * self.s;
        self.microphone(0.85, |_, _, _| 0xffffff, if alive { 1.0 } else { 0.45 });
        if !alive {
            return;
        }
        let s = self.s;
        let beat = if *self.mode == Mode::Listening { 0.75 + 0.25 * (self.t * 4.0).cos() } else { 0.35 };
        self.c.round(self.badge + 15.0 * s, self.cy - 3.0 * s, 6.0 * s, 6.0 * s, 3.0 * s, 0xff7a33, beat);
        const BARS: usize = 17;
        let step = (self.x1 - self.x0 - 3.4 * s) / (BARS - 1) as f32;
        for i in 0..BARS {
            let high = (4.0 + 32.0 * self.voice(i as f32 / (BARS - 1) as f32)) * s;
            self.c.round(self.x0 + i as f32 * step, self.cy - high / 2.0, 3.4 * s, high, 1.7 * s, 0xffffff, 1.0);
        }
    }

    // --- 2: a round little fellow who talks with you ---

    fn smile(&mut self, alive: bool) {
        const DARK: u32 = 0x4a2320;
        let (s, t, level) = (self.s, self.t, self.level);
        let done = *self.mode == Mode::Done;
        self.shadow(0x7a4a40, 0.24);
        self.pill(1.0, |_, v, _| ramp(&[0xfffdfc, 0xfdf5f2, 0xf3e3de], v));
        let hop = if done { -5.0 * (t * 12.0).sin().max(0.0) * (-t * 4.0).exp() } else { 0.0 };
        let cx = self.badge;
        let (hw, hh) = ((15.5 - 0.8 * level) * s, (12.0 + 1.8 * level) * s);
        let base = self.cy + (13.5 + hop) * s; // he stands on it, so he grows upwards
        let middle = base - hh;
        let (low, high) = if alive { (0xf0685a, 0xffa294) } else { (0xb9a5a0, 0xd8c8c3) };
        self.c.paint(cx - 20.0 * s, base - 4.0 * s, cx + 20.0 * s, base + 5.0 * s, |px, py| {
            (0x8a4a40, 0.28 * (-((px - cx) / (13.0 * s)).powi(2) - ((py - base) / (2.4 * s)).powi(2)).exp())
        });
        self.c.paint(cx - 18.0 * s, middle - 18.0 * s, cx + 18.0 * s, base + 1.0, |px, py| {
            let r = if py < middle { 11.8 } else { 8.0 } * s;
            // a little narrower at the top
            let lean = 1.0 + 0.16 * ((middle - py) / hh).clamp(-1.0, 1.0);
            (mix(high, low, (py - middle + hh) / (2.0 * hh) + 0.12 * (px - cx) / hw), cover(box_distance(cx + (px - cx) * lean, py, cx, middle, hw, hh, r)))
        });
        let ey = middle - 1.6 * s;
        for side in [-1.0f32, 1.0] {
            let x = cx + (1.5 + side * 5.2) * s;
            let shut = alive && (*self.mode == Mode::Opening || t % 3.1 > 2.98);
            if done || shut {
                // a smiling arc, or a closed lid
                let turn = if done { 1.0 } else { -1.0 };
                self.c.paint(x - 4.0 * s, ey - 4.0 * s, x + 4.0 * s, ey + 4.0 * s, |px, py| {
                    let (dx, dy) = (px - x, (py - ey) * turn);
                    (DARK, if dy < s { cover((dx.hypot(dy - s) - 2.6 * s).abs() - 0.7 * s) } else { 0.0 })
                });
            } else {
                let up = if *self.mode == Mode::Working { -1.4 * s } else { 0.0 };
                self.c.round(x - 1.5 * s, ey - 2.2 * s + up, 3.0 * s, 4.4 * s, 1.5 * s, DARK, 1.0);
                self.c.round(x - 0.7 * s, ey - 1.7 * s + up, 1.3 * s, 1.3 * s, 0.65 * s, 0xffffff, 0.9);
            }
        }
        let open = match self.mode {
            Mode::Listening => level * (0.75 + 0.25 * (t * 19.0).sin()),
            Mode::Done => 0.5,
            _ => 0.0,
        };
        let (mw, mh) = ((2.6 + 1.4 * open) * s, (0.7 + 4.4 * open) * s);
        let (mx, my) = (cx + 1.5 * s, middle + 3.4 * s + mh * 0.5);
        self.c.paint(mx - mw - 1.0, my - mh - 1.0, mx + mw + 1.0, my + mh + 1.0, |px, py| {
            let tongue = cover((px - mx).hypot(py - my - mh * 0.9) - mw * 0.8);
            (mix(0x7c2320, 0xff8f84, tongue * open), cover(box_distance(px, py, mx, my, mw, mh, mw.min(mh))))
        });
        if !alive {
            return;
        }
        self.rays(6.0, -5.0, 0xf58474);
        const DROPS: usize = 11;
        for i in 0..DROPS {
            let u = i as f32 / (DROPS - 1) as f32;
            let r = (1.6 + 13.0 * self.voice(u)) * s;
            let x = self.x0 + 6.0 * s + u * (self.x1 - self.x0 - 12.0 * s);
            self.c.round(x - r, self.cy - r, 2.0 * r, 2.0 * r, r, mix(0xf7887a, 0xfb9d90, u), 0.52);
        }
    }

    // --- 3: eight bits ---

    fn pixel(&mut self, alive: bool, seconds: u32) {
        const COLUMNS: usize = 11;
        let loud: [f32; COLUMNS] = std::array::from_fn(|i| match self.mode {
            Mode::Working => if (self.t * 14.0) as usize % (COLUMNS + 3) == i { 0.6 } else { 0.0 },
            _ => (self.voice((i as f32 + 1.0) / (COLUMNS + 1) as f32) - 0.05) * 1.25,
        });
        let q = (3.0 * self.s).round().max(2.0);
        let (x, y) = (self.x.round(), self.y.round());
        let (columns, rows) = ((self.w / q) as i32, (self.h / q) as i32);
        // stepped corners: how far a cell is inside the staircase
        let inside = |i: i32, j: i32| {
            let (a, b) = (i.min(columns - 1 - i), j.min(rows - 1 - j));
            if a < 0 || b < 0 { -1 } else { a.min(b).min(a + b - 4) }
        };
        self.c.paint(x, y, x + columns as f32 * q, y + (rows + 1) as f32 * q, |px, py| {
            let (i, j) = (((px - x) / q) as i32, ((py - y) / q) as i32);
            match inside(i, j) {
                0 => (0x7481ec, 1.0),
                1 => (0x3a409c, 1.0),
                2.. => (if j < rows / 2 { 0x15183f } else { 0x101233 }, 1.0),
                _ if inside(i, j - 1) >= 0 => (0x272b78, 1.0),
                _ => (0, 0.0),
            }
        });
        let mut cell = |i: i32, j: i32, w: i32, h: i32, color: u32| {
            let (left, top) = (x + i as f32 * q, y + j as f32 * q);
            self.c.paint(left, top, left + w as f32 * q, top + h as f32 * q, |_, _| (color, 1.0));
        };
        const MICROPHONE: [&[u8; 8]; 11] =
            [b"  wwww  ", b"  wgGw  ", b"  wgGw  ", b"  wgGw  ", b"w wgGw w", b"w wwww w", b"ww    ww", b" wwwwww ", b"   ww   ", b"   ww   ", b" wwwwww "];
        for (j, line) in MICROPHONE.iter().enumerate() {
            for (i, mark) in line.iter().enumerate() {
                let color = match mark {
                    b'w' => 0xeef0ff,
                    b'g' if alive => 0x6fee8a,
                    b'G' if alive => 0x35b45a,
                    b'g' | b'G' => 0x5a5f92,
                    _ => continue,
                };
                cell(8 + i as i32, (rows - 11) / 2 + j as i32, 1, 1, color);
            }
        }
        if !alive {
            return;
        }
        // small bars have room for fewer columns beside the clock
        let (left, top) = (columns - 27, (rows - 5) / 2);
        for (i, loud) in loud.iter().enumerate().take(((left - 21) / 4).max(0) as usize) {
            for b in 0..(1 + (loud * 4.0) as i32).min(4) {
                cell(21 + i as i32 * 4, rows - 6 - b * 3, 3, 2, [0x35d06a, 0x74dd5c, 0xc3e455, 0xffe24d][b as usize]);
            }
        }
        // 3 x 5 digits, a row of three bits at a time
        const DIGITS: [u16; 10] = [0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71222, 0o75757, 0o75717];
        let color = if *self.mode == Mode::Listening { 0xf2f4ff } else { 0x979dd0 };
        for (at, digit) in [(0, seconds / 60 % 10), (6, seconds % 60 / 10), (10, seconds % 10)] {
            for bit in 0..15 {
                if DIGITS[digit as usize] >> (14 - bit) & 1 == 1 {
                    cell(left + at + bit % 3, top + bit / 3, 1, 1, color);
                }
            }
        }
        cell(left + 4, top + 1, 1, 1, color);
        cell(left + 4, top + 3, 1, 1, color);
    }

    // --- 4: an orb of energy and its dust ---

    fn orb(&mut self, alive: bool) {
        let (s, t, level) = (self.s, self.t, self.level);
        self.shadow(0x02071c, 0.4);
        self.pill(1.0, |u, v, depth| mix(mix(0x071640, 0x020820, v * 1.2 + 0.2 * u), 0x3b6bd8, 0.55 * (-(depth / 1.1).powi(2)).exp()));
        let fast = if *self.mode == Mode::Working { 7.0 } else { 2.4 };
        let (cx, cy, r) = (self.badge, self.cy, (14.0 + 2.6 * level) * s);
        let power = if alive { 1.0 } else { 0.3 };
        self.c.paint(cx - 30.0 * s, cy - 28.0 * s, cx + 30.0 * s, cy + 28.0 * s, |px, py| {
            let (x, y) = ((px - cx) / r, (py - cy) / r);
            let (d, angle) = (x.hypot(y), y.atan2(x));
            let color = ramp(&[0x20c8ff, 0x5a78ff, 0xb455ff, 0xff5fe0], 0.5 + 0.5 * (x * 0.8 - y * 0.5));
            if d > 1.0 {
                return (color, power * (0.35 + 0.5 * level) * (-((d - 1.0) * r / (5.0 * s)).powi(2)).exp());
            }
            let rim = (-((1.0 - d) / 0.13).powi(2)).exp();
            let swirl = (0.5 + 0.5 * (angle * 2.0 + d * 5.5 - t * fast).sin()).powi(3) * (1.0 - d * d * 0.6);
            let light = (0.85 * rim + 0.8 * swirl + 0.25 * level) * power;
            (mix(mix(0x0a1c58, color, 0.25 + light), 0xffffff, (light - 0.75).max(0.0)), 1.0)
        });
        if !alive {
            return;
        }
        const ALONG: usize = 44;
        for i in 0..ALONG {
            let u = i as f32 / (ALONG - 1) as f32;
            let (loud, ends) = (self.voice(u), (u * PI).sin().max(0.0).powf(0.5));
            let mid = self.cy + (1.0 + 13.0 * loud) * s * ends * (u * 7.4 - t * 3.6).sin();
            let spread = (0.5 + 3.4 * loud * (0.6 + 0.4 * (u * 9.0 + t * 2.0).sin())) * s;
            let color = ramp(&[0x25d0ff, 0x4a7dff, 0x9a5cff, 0xff62e6], u);
            for row in -3i32..=3 {
                let far = (row as f32 / 3.0).abs();
                let y = mid + row as f32 * spread;
                let x = self.x0 + u * (self.x1 - self.x0) + (row as f32 * 2.1).sin() * 1.2 * s;
                let dot = (1.15 - 0.45 * far) * s;
                self.c.round(x - dot, y - dot, 2.0 * dot, 2.0 * dot, dot, mix(color, 0xffffff, 0.35 * loud * (1.0 - far)), (1.0 - 0.62 * far) * (0.45 + 0.55 * ends));
            }
        }
    }

    // --- 5: modelling clay ---

    /// A puffy lump of clay with its own small shadow.
    fn lump(&mut self, cx: f32, cy: f32, hw: f32, hh: f32, color: u32) {
        let (s, r) = (self.s, hw.min(hh));
        self.c.paint(cx - hw - 5.0 * s, cy - hh - 3.0 * s, cx + hw + 5.0 * s, cy + hh + 7.0 * s, |px, py| {
            (0x2f6a55, 0.34 * (-(box_distance(px, py, cx + 0.6 * s, cy + 2.2 * s, hw, hh, r).max(0.0) / (2.4 * s)).powi(2)).exp())
        });
        self.c.paint(cx - hw - 1.0, cy - hh - 1.0, cx + hw + 1.0, cy + hh + 1.0, |px, py| {
            let d = box_distance(px, py, cx, cy, hw, hh, r);
            (puffy(color, (px - cx) / hw, (py - cy) / hh, -d / r), cover(d))
        });
    }

    fn clay(&mut self, alive: bool) {
        let s = self.s;
        self.shadow(0x2f6a55, 0.32);
        self.pill(1.0, |_, v, depth| {
            let edge = (-(depth / 5.0).powi(2)).exp();
            mix(mix(0xb5e2d0, 0x9dd2bd, v), mix(0xe2f8ee, 0x74b299, (v - 0.2) / 0.6), 0.75 * edge)
        });
        let head = if alive { 0xf0906a } else { 0xb9c4b4 };
        let (cx, cy) = (self.badge, self.cy);
        self.c.paint(cx - 14.0 * s, cy - 14.0 * s, cx + 14.0 * s, cy + 18.0 * s, |px, py| {
            let (a, b) = microphone((px - cx) / s, (py - cy - 2.0 * s) / s);
            (0x2f6a55, 0.32 * (-(a.min(b).max(0.0) / 2.2).powi(2)).exp())
        });
        self.microphone(1.0, |is_head, x, y| if is_head { puffy(head, x / 4.2, (y + 4.0) / 7.2, 0.5) } else { puffy(0xf6e3c8, x / 9.0, y / 12.0, 0.6) }, 1.0);
        if !alive {
            return;
        }
        self.rays(4.0, -4.0, 0xffd45e);
        const LUMPS: usize = 9;
        let step = (self.x1 - self.x0) / LUMPS as f32;
        // the outer ones first, so the middle sits on top
        for i in [0, 8, 1, 7, 2, 6, 3, 5, 4] {
            let loud = self.voice((i as f32 + 0.5) / LUMPS as f32);
            let color = if i == 0 || i == 8 { 0xf7e0bf } else { ramp(&[0xf6cfa8, 0xf5a582, 0xee8a62], loud * 2.2) };
            self.lump(self.x0 + (i as f32 + 0.5) * step, cy, (4.4 + 4.6 * loud) * s, (4.0 + 17.0 * loud) * s, color);
        }
    }
}

/// Clay colour lit from the upper left; `x`, `y` in -1..1 across the lump, `depth` 0..1 from its edge.
fn puffy(color: u32, x: f32, y: f32, depth: f32) -> u32 {
    let light = -0.45 * y - 0.25 * x;
    let shine = (-((x + 0.3).powi(2) + (y + 0.5).powi(2)) * 5.0).exp() * 0.4;
    let round = 0.11 * (1.0 - depth).clamp(0.0, 1.0);
    let lit = if light > 0.0 { mix(color, 0xffffff, light * 0.55) } else { mix(color, 0x8a4a2c, -light * 0.45 + round) };
    mix(lit, 0xffffff, shine)
}

/// The line under the settings' title, brighter where it catches the light.
pub fn rule(c: &mut Canvas, p: &Palette, x0: f32, x1: f32, y: f32, s: f32) {
    c.paint(x0, y, x1, y + s.max(1.0), |px, _| (p.line, 0.2 + 0.6 * (-(((px - x0) / (x1 - x0) - 0.2) / 0.2).powi(2)).exp()));
}
