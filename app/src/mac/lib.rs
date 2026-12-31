//! The part of Sealo a Mac shares with Windows, as C functions for the Swift app in /mac (declared in /mac/sealo.h).
//! Swift owns the windows, the keyboard, the microphone and the clipboard; this side draws, remembers and recognizes.
#![cfg(target_os = "macos")]
#![allow(dead_code)]

#[path = "../canvas.rs"]
mod canvas;
#[path = "../config.rs"]
mod config;
#[path = "../engine.rs"]
mod engine;
#[path = "../icons.rs"]
mod icons;
#[path = "../look.rs"]
mod look;
#[path = "../../../shared/pattern.rs"]
mod pattern;
#[path = "../settings.rs"]
mod settings;
mod system;
#[path = "../words.rs"]
mod words;

use canvas::{Canvas, Font};
use config::*;
use engine::VIETNAMESE;
use look::Mode;
use settings::{Act, Fonts, View};
use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, MutexGuard};
use words::{set_english, t};

/// What the settings window shows.
struct Core {
    config: Config,
    rows: Vec<(String, String)>,
    page: usize,
    find: String,
    list_page: usize,
    editing: Option<usize>,
    bulk: bool,
    capturing: bool,
    seen: u32,
    deleting: bool,
    download: Option<f32>,
    note: String,
    hits: Vec<([f32; 4], Act)>,
    /// Fonts for one scale: the pages', the bar's, the line's.
    fonts: Option<(f32, Fonts, Font, Font)>,
}

// the fonts are Core Text objects, which any thread may use
unsafe impl Send for Core {}
static CORE: Mutex<Option<Core>> = Mutex::new(None);

struct Held(MutexGuard<'static, Option<Core>>);
impl std::ops::Deref for Held {
    type Target = Core;
    fn deref(&self) -> &Core {
        self.0.as_ref().expect("sealo_start comes first")
    }
}
impl std::ops::DerefMut for Held {
    fn deref_mut(&mut self) -> &mut Core {
        self.0.as_mut().expect("sealo_start comes first")
    }
}
fn core() -> Held {
    Held(CORE.lock().unwrap_or_else(|e| e.into_inner()))
}

unsafe fn read(text: *const c_char) -> String {
    if text.is_null() { String::new() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() }
}

/// Text for Swift, which gives it back to sealo_free.
fn give(text: &str) -> *mut c_char {
    CString::new(text.replace('\0', "")).unwrap_or_default().into_raw()
}

unsafe fn copy(from: &mut Canvas, to: *mut u32) {
    unsafe { std::ptr::copy_nonoverlapping(from.pixels().as_ptr(), to, (from.w * from.h) as usize) };
}

impl Core {
    fn scale(&mut self, s: f32) {
        if self.fonts.as_ref().is_none_or(|f| f.0 != s) {
            self.fonts = Some((s, Fonts::new(s), Font::new(system::TEXT_FONT, 13.0 * s, 400, false), Font::new(system::TEXT_FONT, 15.0 * s, 400, false)));
        }
    }

    fn turn_page(&mut self, by: isize) {
        let last = settings::found(&self.rows, &self.find).len().div_ceil(settings::LIST_ROWS).max(1) - 1;
        self.list_page = self.list_page.saturating_add_signed(by).min(last);
    }

    fn saved(&mut self, ok: bool) {
        self.note = if ok { t("Đã lưu. Có tác dụng từ câu sau.", "Saved. Works from the next sentence.") } else { t("Không ghi được dictionary.txt", "Cannot write dictionary.txt") }.into();
    }

    /// Does what it can and says what is left for Swift: the TODO_ numbers of sealo.h.
    fn act(&mut self, act: Act) -> i32 {
        self.note.clear();
        let sure = std::mem::take(&mut self.deleting);
        let todo = match act {
            Act::Page(i) => {
                self.page = i;
                0
            }
            Act::Key => {
                (self.capturing, self.seen) = (true, 0);
                self.note = t("Nhấn phím, hoặc cụm như Control + Option, rồi thả ra. Esc để thôi.", "Press a key, or a set like Control + Option, then let go. Esc to keep the old one.").into();
                1
            }
            Act::Mic => 2,
            Act::Place => {
                self.note = t("Nắm thanh kéo tới chỗ bạn thích rồi thả ra.", "Drag the bar where you like and let go.").into();
                3
            }
            Act::Autostart => 4,
            Act::Download if self.download.is_none() => {
                self.download = Some(0.0);
                5
            }
            Act::Download => 0,
            Act::Add => 6,
            Act::Edit(i) => {
                self.editing = Some(i).filter(|_| self.editing != Some(i));
                7
            }
            Act::Bulk => {
                (self.bulk, self.editing) = (true, None);
                8
            }
            Act::BulkDone(true) => 9,
            Act::BulkDone(false) => {
                self.bulk = false;
                7
            }
            Act::Theme(i) => {
                self.config.theme = i;
                10
            }
            Act::English(on) => {
                self.config.english = on;
                set_english(on);
                10
            }
            Act::Toggle(on) => {
                self.config.toggle = on;
                0
            }
            Act::Top(on) => {
                (self.config.top, self.config.place) = (on, None);
                0
            }
            Act::Live => {
                self.config.live = !self.config.live;
                0
            }
            Act::ListPage(i) => {
                self.list_page = i;
                0
            }
            Act::Remove(i) => {
                self.rows.remove(i);
                self.editing = None;
                let ok = save_dictionary(&self.rows);
                self.saved(ok);
                self.turn_page(0);
                7
            }
            Act::Delete if !sure => {
                self.deleting = true;
                0
            }
            Act::Delete => {
                self.note = match VIETNAMESE.delete() {
                    Ok(()) => t("Đã xóa. Bấm Tải về khi cần lại.", "Deleted. Download it again whenever you like.").into(),
                    Err(why) => why,
                };
                0
            }
        };
        self.config.save();
        todo
    }
}

/// `data`: the folder for what Sealo keeps, `programs`: where tinyasr-server is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_start(data: *const c_char, programs: *const c_char, vietnamese: bool, symbols: canvas::DrawSymbol) {
    let (data, programs) = unsafe { (PathBuf::from(read(data)), PathBuf::from(read(programs))) };
    let _ = std::fs::create_dir_all(&data);
    let _ = system::PLACES.set((data, programs, vietnamese));
    let _ = canvas::SYMBOLS.set(symbols);
    let mut config = Config::load();
    config.theme = config.theme.min(look::PALETTES.len() - 1);
    set_english(config.english);
    let page = if VIETNAMESE.ready() { 0 } else { settings::MODELS };
    *CORE.lock().unwrap() = Some(Core {
        config, rows: dictionary(), page, find: String::new(), list_page: 0, editing: None, bulk: false, capturing: false, seen: 0, deleting: false, download: None,
        note: String::new(), hits: Vec::new(), fonts: None,
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_ready() -> bool {
    VIETNAMESE.ready()
}

/// 0 toggle, 1 top, 2 live, 3 English, 4 capturing the key, 5 a dark theme.
#[unsafe(no_mangle)]
pub extern "C" fn sealo_flag(which: i32) -> bool {
    let c = core();
    match which {
        0 => c.config.toggle,
        1 => c.config.top,
        2 => c.config.live,
        3 => c.config.english,
        4 => c.capturing,
        _ => (look::PALETTES[c.config.theme].back >> 8 & 255) < 128,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_theme() -> i32 {
    core().config.theme as i32
}

/// The colours of the theme's edit boxes, 0xRRGGBB: 0 ground, 1 text.
#[unsafe(no_mangle)]
pub extern "C" fn sealo_color(which: i32) -> u32 {
    let p = &look::PALETTES[core().config.theme];
    if which == 0 { settings::field(p) } else { p.text }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_place(x: *mut i32, y: *mut i32) -> bool {
    let place = core().config.place;
    if let Some((px, py)) = place {
        unsafe { (*x, *y) = (px, py) };
    }
    place.is_some()
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_set_place(x: i32, y: i32) {
    let mut c = core();
    c.config.place = Some((x, y));
    c.config.save();
    c.note = t("Đã nhớ chỗ này.", "This place is remembered.").into();
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_key() -> u32 {
    let c = core();
    c.config.mods << 16 | c.config.vk as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_only_modifiers() -> bool {
    core().config.only_modifiers()
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_is_modifier(key: u16) -> bool {
    system::is_modifier(key)
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_seen(mods: u32) {
    core().seen = mods;
}

/// The key the user pressed while asked for one; `cancel` keeps the old one. False when it would take a letter away.
#[unsafe(no_mangle)]
pub extern "C" fn sealo_set_key(key: u16, mods: u32, cancel: bool) -> bool {
    let mut c = core();
    if !cancel {
        let f = system::key_name(key).strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
        if !(key == 0 && mods.count_ones() > 1 || system::is_modifier(key) || f || mods & (CTRL | ALT | system::COMMAND) != 0) {
            c.note = t("Phím này cần đi cùng Control, Option hoặc Command, kẻo không gõ chữ được nữa.", "This key needs Control, Option or Command with it, or you could not type it any more.").into();
            return false;
        }
        (c.config.vk, c.config.mods) = (key, mods);
        c.config.save();
    }
    c.capturing = false;
    c.note.clear();
    true
}

/// 0 the name of the key, 1 the microphone, 2 and 3 the row being changed, 4 the whole dictionary as text.
#[unsafe(no_mangle)]
pub extern "C" fn sealo_get(which: i32) -> *mut c_char {
    let c = core();
    let row = c.editing.and_then(|i| c.rows.get(i));
    give(&match which {
        0 => c.config.key_name(),
        1 => c.config.mic.clone(),
        2 => row.map(|r| r.0.clone()).unwrap_or_default(),
        3 => row.map(|r| r.1.clone()).unwrap_or_default(),
        _ => c.rows.iter().map(|(a, b)| format!("{a} = {b}\n")).collect(),
    })
}

/// 0 a note at the bottom of the page, 1 the microphone, 2 the search box.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_set(which: i32, text: *const c_char) {
    let (mut c, text) = (core(), unsafe { read(text) });
    match which {
        0 => c.note = text,
        1 => {
            c.config.mic = text;
            c.config.save();
        }
        _ => (c.find, c.list_page) = (text, 0),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_add(heard: *const c_char, right: *const c_char) -> bool {
    let (mut c, heard, right) = unsafe { (core(), read(heard), read(right)) };
    let Some(row) = pair(&heard, &right) else {
        c.note = if heard.trim_start().starts_with('/') { t("Regex chưa đúng.", "That regular expression is not valid.") } else { t("Điền cả hai ô: từ máy hay nghe nhầm, và từ đúng.", "Fill in both boxes: the misheard word and the right one.") }.into();
        return false;
    };
    let old = c.editing.take().filter(|&i| i < c.rows.len());
    if let Some(i) = old {
        c.rows.remove(i);
    }
    let same = |r: &(String, String)| r.0.to_lowercase() == row.0.to_lowercase();
    let at = old.map_or(0, |i| i - c.rows[..i].iter().filter(|r| same(r)).count());
    c.rows.retain(|r| !same(r));
    c.rows.insert(at, row);
    let ok = save_dictionary(&c.rows);
    if old.is_none() {
        c.list_page = 0;
    }
    c.turn_page(0);
    c.saved(ok);
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_save_all(text: *const c_char) -> bool {
    let (mut c, text) = unsafe { (core(), read(text)) };
    match parse_pairs(&text) {
        Ok(rows) => {
            (c.rows, c.bulk) = (rows, false);
            let ok = save_dictionary(&c.rows);
            c.turn_page(0);
            c.saved(ok);
            true
        }
        Err(line) => {
            c.note = format!("{} {line}: {}", t("Dòng", "Line"), t("chưa đúng dạng nghe = sửa, hoặc regex sai", "should read heard = right, or its pattern is wrong"));
            false
        }
    }
}

/// The settings page, `w` x `h` pixels.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_page(px: *mut u32, w: i32, h: i32, s: f32, at_login: bool) {
    let mut c = core();
    c.scale(s);
    let mut canvas = Canvas::new(w, h);
    let c = &mut *c;
    let hits = settings::paint(&mut canvas, &View {
        s, fonts: &c.fonts.as_ref().unwrap().1, config: &c.config, page: c.page, autostart: at_login, ready: VIETNAMESE.ready(), download: c.download, deleting: c.deleting,
        capturing: c.capturing, seen: c.seen, rows: &c.rows, find: &c.find, list_page: c.list_page, editing: c.editing, bulk: c.bulk, note: &c.note,
    });
    c.hits = hits;
    unsafe { copy(&mut canvas, px) };
}

/// A click at a pixel of the page.
#[unsafe(no_mangle)]
pub extern "C" fn sealo_click(x: f32, y: f32) -> i32 {
    let mut c = core();
    c.capturing = false;
    let hit = c.hits.iter().find(|(r, _)| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]).map(|h| h.1);
    hit.map_or(0, |act| c.act(act))
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_show_page(page: i32) {
    core().page = page as usize;
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_scroll(by: i32) {
    core().turn_page(by as isize);
}

/// Edit box `i` (heard, right, search, everything) in points: false while it is hidden.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_box(i: i32, out: *mut f32) -> bool {
    let c = core();
    unsafe { std::ptr::copy_nonoverlapping(settings::edits()[i as usize].as_ptr(), out, 4) };
    c.page == settings::DICTIONARY && c.bulk == (i == 3)
}

/// The sizes everything is laid out for, in points: page, bar, line of words.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_sizes(out: *mut f32) {
    let sizes = [settings::W, settings::HEIGHT, look::BAR_W, look::BAR_H, look::LINE_W, look::LINE_H];
    unsafe { std::ptr::copy_nonoverlapping(sizes.as_ptr(), out, 6) };
}

/// The bar. `mode`: 0 opening, 1 listening, 2 working, 3 done, 4 failed because of `why`. `cross`: -1 none, 0 there, 1 under the mouse.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_bar(px: *mut u32, w: i32, h: i32, s: f32, mode: i32, why: *const c_char, t: f32, level: f32, seconds: u32, cross: i32) {
    let mut c = core();
    c.scale(s);
    let mode = match mode {
        0 => Mode::Opening,
        1 => Mode::Listening,
        2 => Mode::Working,
        3 => Mode::Done,
        _ => Mode::Failed(unsafe { read(why) }),
    };
    let mut canvas = Canvas::new(w, h);
    look::bar(&mut canvas, c.config.theme, s, &c.fonts.as_ref().unwrap().2, &mode, t, level, seconds, (cross >= 0).then_some(cross == 1));
    unsafe { copy(&mut canvas, px) };
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_on_cross(x: f32, y: f32) -> bool {
    look::on_cross(x, y, 1.0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_line(px: *mut u32, w: i32, h: i32, s: f32, text: *const c_char) {
    let mut c = core();
    c.scale(s);
    let mut canvas = Canvas::new(w, h);
    look::line(&mut canvas, c.config.theme, s, &c.fonts.as_ref().unwrap().3, &unsafe { read(text) });
    unsafe { copy(&mut canvas, px) };
}

/// The theme's icon with premultiplied colours.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_icon(px: *mut u32, side: i32) {
    let mut canvas = Canvas::new(side, side);
    icons::draw(&mut canvas, core().config.theme, 0.0, 0.0, side as f32);
    unsafe { copy(&mut canvas, px) };
}

/// Fetches the model; `progress` is called after every step so the page can be drawn again. Null when all went well.
#[unsafe(no_mangle)]
pub extern "C" fn sealo_download(progress: extern "C" fn()) -> *mut c_char {
    let result = VIETNAMESE.download(|done| {
        let mut c = core();
        let before = c.download.unwrap_or(0.0);
        if done >= before + 0.005 || done >= 1.0 {
            c.download = Some(done);
            drop(c);
            progress();
        }
    });
    core().download = None;
    result.err().map_or(std::ptr::null_mut(), |why| give(&why))
}

#[unsafe(no_mangle)]
pub extern "C" fn sealo_warm() {
    engine::warm();
}

/// The text of 16 kHz mono samples; `ok` false: the reason there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_transcribe(pcm: *const i16, count: usize, ok: *mut bool) -> *mut c_char {
    let result = engine::transcribe(unsafe { std::slice::from_raw_parts(pcm, count) });
    unsafe { *ok = result.is_ok() };
    give(&result.unwrap_or_else(|why| why))
}

/// Text while somebody speaks: feed the samples, end it, and `show` gets every new state together with `clip`.
#[unsafe(no_mangle)]
pub extern "C" fn sealo_live(clip: i32, show: extern "C" fn(i32, *const c_char)) -> *mut Sender<Vec<i16>> {
    let (feed, blocks) = channel();
    std::thread::spawn(move || {
        engine::live(blocks, move |text| {
            if let Ok(text) = CString::new(text) {
                show(clip, text.as_ptr());
            }
        })
    });
    Box::into_raw(Box::new(feed))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_live_feed(feed: *mut Sender<Vec<i16>>, pcm: *const i16, count: usize) {
    let _ = unsafe { (*feed).send(std::slice::from_raw_parts(pcm, count).to_vec()) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sealo_live_end(feed: *mut Sender<Vec<i16>>) {
    drop(unsafe { Box::from_raw(feed) });
}

/// Before Sealo quits: ends the server it started.
#[unsafe(no_mangle)]
pub extern "C" fn sealo_stop() {
    engine::stop();
}
