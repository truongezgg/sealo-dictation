//! Sealo: hold a key, speak, and the words land at the cursor.
//! One thread runs every window; only the talk with the recognizer and the download happen on others.
#![windows_subsystem = "windows"]

mod audio;
mod canvas;
mod config;
mod engine;
mod ffi;
mod icons;
mod look;
#[path = "../../shared/pattern.rs"]
mod pattern;
mod settings;
#[path = "windows/system.rs"]
mod system;
mod words;

use audio::Recorder;
use canvas::*;
use config::*;
use engine::VIETNAMESE;
use ffi::*;
use look::{Mode, PALETTES};
use settings::{Act, Fonts, View};
use system::{at_login, icon, is_modifier, set_at_login, unregister};
use words::{set_english, t};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

// messages to our own window
const TRAY: u32 = 0x8001;
const OPEN: u32 = 0x8002; // a second start of the app: show the settings of the first
const HEARD: u32 = 0x8003;
const PROGRESS: u32 = 0x8004;
const FETCHED: u32 = 0x8005;
const WORDS: u32 = 0x8006;
const QUIT: u32 = 0x8007; // from the setup, which is about to replace the program
// timers
const FRAME: usize = 1;
const TAIL: usize = 2;
const CLIPBOARD: usize = 3;

const HOST: &str = "SealoHost";
const LONGEST: Duration = Duration::from_secs(300);
/// People let go of the key on the last syllable; the microphone stays on this long (ms).
const TAIL_MS: u32 = 180;
/// Shorter than this (samples) is a slip of the finger.
const SHORTEST: usize = 16000 * 2 / 5;
const TEXT: u32 = 13; // CF_UNICODETEXT
/// A key code no keyboard has. Pressed while Alt is down, it keeps programs from opening their menu when Alt comes up.
const NO_MENU: u16 = 0xe8;

#[derive(PartialEq, Clone, Copy)]
enum State {
    Idle,
    Recording,
    Stopping,
    Working,
}

struct App {
    host: H,
    bar: H,
    /// Where the window of the bar is, and where in it the mouse took hold while it is dragged.
    at: POINT,
    drag: Option<POINT>,
    /// The line of words under the bar: its window, picture, text, and whether that must be drawn again.
    line: H,
    line_canvas: Option<Canvas>,
    words: String,
    new_words: bool,
    line_font: Font,
    /// Where the samples go while speaking, how many went, and which clip this is.
    feed: Option<Sender<Vec<i16>>>,
    fed: usize,
    clip: usize,
    s: f32,
    font: Font,
    icon: H,
    config: Config,
    paused: bool,
    state: State,
    recorder: Option<Recorder>,
    canvas: Option<Canvas>,
    mode: Mode,
    since: Instant,
    started: Instant,
    seconds: u32,
    level: f32,
    show: f32,
    /// The key is down; `clean` until another key joins it.
    held: bool,
    clean: bool,
    pasting: Instant,
    /// The user's clipboard text to put back, and the clipboard's number after ours.
    kept: Option<(Vec<u16>, u32)>,
    window: Option<Window>,
    download: Option<f32>,
}

/// The settings window while it is open.
struct Window {
    hwnd: H,
    /// Heard, right, search, and the big one for the whole dictionary.
    edits: [H; 4],
    brush: H,
    fonts: Fonts,
    page: usize,
    hits: Vec<([f32; 4], Act)>,
    rows: Vec<(String, String)>,
    find: String,
    list_page: usize,
    editing: Option<usize>,
    bulk: bool,
    note: String,
    capturing: bool,
    /// The next click on "Delete" deletes the model.
    deleting: bool,
    /// Ctrl, Alt and Shift pressed since the window began to ask.
    seen: u32,
}

static mut APP: *mut App = null_mut();

fn app() -> Option<&'static mut App> {
    // only the window thread comes here
    unsafe { APP.as_mut() }
}

impl App {
    // --- the key ---

    /// Takes or gives back the hot key; false when another program has it.
    fn watch(&self, on: bool) -> bool {
        const NO_REPEAT: u32 = 0x4000;
        unsafe {
            UnregisterHotKey(self.host, 1);
            !on || self.paused || self.config.only_modifiers() || RegisterHotKey(self.host, 1, self.config.mods | NO_REPEAT, self.config.vk as u32) != 0
        }
    }

    /// Every key of the keyboard, seen from the background; never stored.
    fn key(&mut self, vk: u16, down: bool) {
        if let Some(w) = self.window.as_mut().filter(|w| w.capturing) {
            if down && is_modifier(vk) {
                w.seen |= bit_of(vk);
                self.repaint();
            }
            return;
        }
        if vk == NO_MENU || self.paused || Instant::now() < self.pasting {
            return;
        }
        let (key, mods) = (self.config.vk, self.config.mods);
        if down && matches!(vk, 0xa4 | 0xa5) && (vk == key || key == 0 && mods & ALT != 0) && !in_game() {
            send(&[(NO_MENU, 0, true), (NO_MENU, 0, false)]); // after every repeat of the held key too
        }
        if !self.config.only_modifiers() {
            if vk == key && !down && !self.config.toggle {
                self.release();
            }
            return;
        }
        let joined = if key == 0 { modifiers_down() } else { 0 };
        let on = if key == 0 { joined == mods } else if vk == key { down } else { self.held };
        let other = if key == 0 { !is_modifier(vk) || joined & !mods != 0 } else { vk != key };
        if down && other && self.held {
            self.clean = false; // Ctrl+C and friends are not for us
            if !self.config.toggle && self.state == State::Recording {
                self.cancel();
            }
        }
        if on && !self.held {
            (self.held, self.clean) = (true, true);
            if !self.config.toggle {
                self.press();
            }
        } else if !on && self.held {
            self.held = false;
            if !self.config.toggle {
                self.release();
            } else if self.clean {
                self.press();
            }
        }
    }

    fn press(&mut self) {
        match self.state {
            State::Recording if self.config.toggle => self.release(),
            State::Idle if !in_game() => self.start(),
            _ => {}
        }
    }

    fn release(&mut self) {
        if self.state == State::Recording {
            self.state = State::Stopping;
            unsafe { SetTimer(self.host, TAIL, TAIL_MS, null_mut()) };
        }
    }

    // --- speaking ---

    fn start(&mut self) {
        if !VIETNAMESE.ready() {
            open_settings();
            return self.act(Act::Page(settings::MODELS));
        }
        self.level = 0.0;
        self.seconds = 0;
        self.started = Instant::now();
        self.set_mode(Mode::Opening);
        self.say("");
        self.clip += 1;
        self.fed = 0;
        if self.config.live {
            let (feed, blocks) = channel();
            self.feed = Some(feed);
            let (host, clip) = (self.host as usize, self.clip);
            std::thread::spawn(move || {
                engine::live(blocks, move |text| unsafe {
                    PostMessageW(host as H, WORDS, clip, Box::into_raw(Box::new(text)) as isize);
                })
            });
        } else {
            std::thread::spawn(engine::warm);
        }
        match Recorder::open(self.host, &self.config.mic) {
            Some(recorder) => {
                self.recorder = Some(recorder);
                self.state = State::Recording;
            }
            None => {
                self.feed = None;
                self.set_mode(Mode::Failed(t("Không mở được micro", "Cannot open the microphone").into()));
            }
        }
    }

    /// Drops the sentence, also one that is being recognized: its text is ignored when it comes.
    fn cancel(&mut self) {
        self.clip += 1;
        self.recorder = None;
        self.feed = None;
        self.say("");
        self.state = State::Idle;
        self.set_mode(Mode::Done);
        self.since -= Duration::from_secs(1);
    }

    fn finish(&mut self) {
        unsafe { KillTimer(self.host, TAIL) };
        let Some(recorder) = self.recorder.take() else { return };
        self.feed = None;
        let pcm = recorder.finish();
        if pcm.len() < SHORTEST {
            return self.cancel();
        }
        self.state = State::Working;
        self.set_mode(Mode::Working);
        let (host, clip) = (self.host as usize, self.clip);
        std::thread::spawn(move || {
            let result = Box::into_raw(Box::new(engine::transcribe(&pcm)));
            unsafe { PostMessageW(host as H, HEARD, clip, result as isize) };
        });
    }

    fn heard(&mut self, result: Result<String, String>) {
        self.state = State::Idle;
        self.clip += 1; // words still on their way are old news
        self.say(if let (Ok(text), true) = (&result, self.config.live) { text } else { "" });
        match result {
            Ok(text) if text.is_empty() => self.set_mode(Mode::Failed(t("Không nghe thấy gì", "Heard nothing").into())),
            Ok(text) => {
                self.insert(&(text + " "));
                self.set_mode(Mode::Done);
            }
            Err(why) => self.set_mode(Mode::Failed(why)),
        }
    }

    // --- the words ---

    /// Puts text at the cursor: through the clipboard, or key by key when the clipboard holds a picture or files.
    fn insert(&mut self, text: &str) {
        self.pasting = Instant::now() + Duration::from_millis(400);
        for vk in [0x10u16, 0x12, 0x5b, 0x5c] {
            // a Shift, Alt or Win still held would turn Ctrl+V into something else
            if unsafe { GetAsyncKeyState(vk as i32) } < 0 {
                send(&[(vk, 0, false)]);
            }
        }
        if self.paste(text) {
            unsafe { SetTimer(self.host, CLIPBOARD, 1500, null_mut()) };
        } else {
            let units: Vec<_> = text.encode_utf16().flat_map(|u| [(0, u, true), (0, u, false)]).collect();
            send(&units);
        }
    }

    fn paste(&mut self, text: &str) -> bool {
        unsafe {
            if !open_clipboard(self.host) {
                return false;
            }
            let old = clipboard_text();
            if old.is_none() && CountClipboardFormats() > 0 {
                CloseClipboard();
                return false;
            }
            // still our own text from a moment ago: keep what was there before it
            let kept = self.kept.take().filter(|(_, number)| *number == GetClipboardSequenceNumber()).map(|(text, _)| text);
            EmptyClipboard();
            put_clipboard(TEXT, &wide(text));
            // Win+H history and clipboard managers leave it alone
            put_clipboard(RegisterClipboardFormatW(wide("ExcludeClipboardContentFromMonitorProcessing").as_ptr()), &[0]);
            CloseClipboard();
            self.kept = Some((kept.or(old).unwrap_or_default(), GetClipboardSequenceNumber()));
        }
        send(&[(0xa2, 0, true), (0x56, 0, true), (0x56, 0, false), (0xa2, 0, false)]);
        true
    }

    fn restore_clipboard(&mut self) {
        unsafe {
            KillTimer(self.host, CLIPBOARD);
            if let Some((text, number)) = self.kept.take()
                && number == GetClipboardSequenceNumber()
                && open_clipboard(self.host)
            {
                EmptyClipboard();
                if !text.is_empty() {
                    put_clipboard(TEXT, &text);
                }
                CloseClipboard();
            }
        }
    }

    // --- the bar ---

    /// Changes the line of words.
    fn say(&mut self, text: &str) {
        if self.words != text {
            self.words = text.into();
            self.new_words = true;
        }
    }

    /// The line of words, under the bar whose window is at `at`, or above it when there is no room.
    fn frame_line(&mut self, at: POINT, above: bool) {
        let s = self.s;
        if self.words.is_empty() {
            if self.line_canvas.take().is_some() {
                unsafe { ShowWindow(self.line, 0) };
            }
            return;
        }
        let first = self.line_canvas.is_none();
        let c = self.line_canvas.get_or_insert_with(|| Canvas::new((look::LINE_W * s) as i32, (look::LINE_H * s) as i32));
        if std::mem::take(&mut self.new_words) || first {
            look::line(c, self.config.theme, s, &self.line_font, &self.words);
        }
        let at = POINT { x: at.x + ((look::BAR_W - look::LINE_W) / 2.0 * s) as i32, y: at.y + (if above { -24.0 } else { 74.0 } * s) as i32 };
        let blend = BLENDFUNCTION { op: 0, flags: 0, alpha: (self.show * 255.0) as u8, format: 1 };
        unsafe {
            UpdateLayeredWindow(self.line, null_mut(), &at, &POINT { x: c.w, y: c.h }, c.dc, &POINT::default(), 0, &blend, 2);
            if first {
                ShowWindow(self.line, 4);
            }
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.since = Instant::now();
        unsafe { SetTimer(self.host, FRAME, 25, null_mut()) };
    }

    /// Whether the mouse is on the cross of the bar; None while there is nothing to drop.
    fn cross(&self) -> Option<bool> {
        if !matches!(self.mode, Mode::Opening | Mode::Listening | Mode::Working) {
            return None;
        }
        let mut mouse = POINT::default();
        unsafe { GetCursorPos(&mut mouse) };
        Some(self.drag.is_none() && look::on_cross((mouse.x - self.at.x) as f32, (mouse.y - self.at.y) as f32, self.s))
    }

    fn frame(&mut self) {
        let t = self.since.elapsed().as_secs_f32();
        let leaving = match self.mode {
            // shown only to be placed
            Mode::Opening if self.state == State::Idle => t > 20.0,
            Mode::Done => t > if self.words.is_empty() { 0.4 } else { 1.3 },
            Mode::Failed(_) => t > 2.2,
            _ => false,
        } && self.drag.is_none();
        self.show = (self.show + if leaving { -0.16 } else { 0.2 }).clamp(0.0, 1.0);
        if leaving && self.show == 0.0 {
            unsafe {
                KillTimer(self.host, FRAME);
                ShowWindow(self.bar, 0);
                ShowWindow(self.line, 0);
            }
            self.canvas = None;
            self.line_canvas = None;
            return;
        }
        let loud = self.recorder.as_ref().map_or(0.0, |r| r.level);
        self.level += (loud - self.level) * if loud > self.level { 0.5 } else { 0.18 };
        if self.state == State::Recording {
            self.seconds = self.started.elapsed().as_secs() as u32;
            if self.started.elapsed() > LONGEST {
                self.release();
            }
        }
        let s = self.s;
        let size = POINT { x: (look::BAR_W * s) as i32, y: (look::BAR_H * s) as i32 };
        let (first, cross) = (self.canvas.is_none(), self.cross());
        let c = self.canvas.get_or_insert_with(|| Canvas::new(size.x, size.y));
        look::bar(c, self.config.theme, s, &self.font, &self.mode, t, self.level, self.seconds, cross);
        unsafe {
            let mut info = MONITORINFO { size: size_of::<MONITORINFO>() as u32, monitor: RECT::default(), work: RECT::default(), flags: 0 };
            let monitor = match self.config.place {
                Some((x, y)) => MonitorFromPoint(POINT { x: x + size.x / 2, y: y + size.y / 2 }, 2),
                None => MonitorFromWindow(GetForegroundWindow(), 2),
            };
            GetMonitorInfoW(monitor, &mut info);
            let slide = ((1.0 - self.show).powi(2) * 16.0 * s) as i32;
            let below = if self.config.live { 44.0 } else { 10.0 }; // room for the line of words
            let y = if self.config.top { info.work.top + (6.0 * s) as i32 - slide } else { info.work.bottom - size.y - (below * s) as i32 + slide };
            let at = match self.config.place {
                // on the screen, whatever happened to the monitors since; the shadow may hang over the edge
                Some((x, y)) => {
                    let (over, area) = ((14.0 * s) as i32, info.work);
                    let hold = |v: i32, low: i32, high: i32| v.min(high + over).max(low - over);
                    POINT { x: hold(x, area.left, area.right - size.x), y: hold(y, area.top, area.bottom - size.y) }
                }
                None => POINT { x: (info.work.left + info.work.right - size.x) / 2, y },
            };
            self.at = at;
            let above = at.y + (110.0 * s) as i32 > info.work.bottom;
            let blend = BLENDFUNCTION { op: 0, flags: 0, alpha: (self.show * 255.0) as u8, format: 1 };
            UpdateLayeredWindow(self.bar, null_mut(), &at, &size, c.dc, &POINT::default(), 0, &blend, 2);
            if first {
                ShowWindow(self.bar, 4);
            }
            self.frame_line(at, above);
        }
    }

    // --- the tray ---

    fn tray(&mut self, message: u32) {
        let mut data = NOTIFYICONDATAW {
            size: size_of::<NOTIFYICONDATAW>() as u32, hwnd: self.host, id: 1, flags: 7, message: TRAY, icon: self.icon, tip: [0; 128], state: 0, state_mask: 0,
            info: [0; 256], version: 0, title: [0; 64], info_flags: 0, guid: [0; 4], balloon: null_mut(),
        };
        let tip = if self.paused { t("Sealo (đang tắt)", "Sealo (paused)").into() } else { format!("Sealo · {}", self.config.key_name()) };
        for (to, from) in data.tip.iter_mut().zip(wide(&tip)) {
            *to = from;
        }
        unsafe { Shell_NotifyIconW(message, &data) };
    }

    fn set_icon(&mut self) {
        unsafe {
            let old = std::mem::replace(&mut self.icon, icon(self.config.theme, GetSystemMetrics(49)));
            if let Some(w) = &self.window {
                SendMessageW(w.hwnd, 0x80, 0, self.icon as isize);
            }
            self.tray(1);
            DestroyIcon(old);
        }
    }

    fn quit(&mut self) {
        self.restore_clipboard();
        self.recorder = None;
        self.tray(2);
        engine::stop();
        unsafe { PostQuitMessage(0) };
    }

    // --- the settings ---

    fn repaint(&self) {
        if let Some(w) = &self.window {
            unsafe { InvalidateRect(w.hwnd, null(), 0) };
        }
    }

    fn note(&mut self, text: &str) {
        if let Some(w) = &mut self.window {
            w.note = text.into();
        }
        self.repaint();
    }

    fn act(&mut self, act: Act) {
        self.note("");
        let sure = self.window.as_mut().is_some_and(|w| std::mem::take(&mut w.deleting));
        match act {
            Act::Page(i) => {
                if let Some(w) = &mut self.window {
                    w.page = i;
                    let first = if w.bulk { w.edits[3] } else { w.edits[2] };
                    unsafe { SetFocus(if i == settings::DICTIONARY { first } else { w.hwnd }) };
                }
                self.place_edits();
            }
            Act::Key => {
                self.watch(false);
                if let Some(w) = &mut self.window {
                    (w.capturing, w.seen) = (true, 0);
                    unsafe { SetFocus(w.hwnd) };
                }
                self.note(t("Nhấn phím, hoặc cụm như Ctrl + Alt, rồi thả ra. Esc để thôi.", "Press a key, or a set like Ctrl + Alt, then let go. Esc to keep the old one."));
            }
            Act::Toggle(on) => self.config.toggle = on,
            Act::Top(on) => (self.config.top, self.config.place) = (on, None),
            Act::Place => {
                if self.state == State::Idle {
                    self.say("");
                    self.set_mode(Mode::Opening);
                    self.note(t("Nắm thanh kéo tới chỗ bạn thích rồi thả ra.", "Drag the bar where you like and let go."));
                }
            }
            Act::Live => self.config.live = !self.config.live,
            Act::Theme(i) => {
                self.config.theme = i;
                self.paint_edits();
                self.set_icon();
            }
            Act::Mic => {
                let names = audio::microphones();
                let mut items = vec![t("Mặc định của máy", "System default").to_string()];
                items.extend(names.iter().cloned());
                let now = names.iter().position(|n| *n == self.config.mic).map_or(0, |i| i + 1);
                let Some(hwnd) = self.window.as_ref().map(|w| w.hwnd) else { return };
                if let Some(i) = menu(hwnd, &items, Some(now)) {
                    self.config.mic = if i == 0 { String::new() } else { names[i - 1].clone() };
                }
            }
            Act::English(on) => {
                self.config.english = on;
                set_english(on);
                self.tray(1);
            }
            Act::Autostart => set_at_login(!at_login()),
            Act::Download => self.fetch(),
            Act::Delete if self.state != State::Idle => self.note(t("Đang nghe dở, nói xong rồi xóa nhé.", "Still listening, finish the sentence first.")),
            Act::Delete if !sure => {
                if let Some(w) = &mut self.window {
                    w.deleting = true;
                }
            }
            Act::Delete => match VIETNAMESE.delete() {
                Ok(()) => self.note(t("Đã xóa. Bấm Tải về khi cần lại.", "Deleted. Download it again whenever you like.")),
                Err(why) => self.note(&why),
            },
            Act::Add => self.add_word(),
            Act::Remove(i) => {
                if let Some(w) = &mut self.window {
                    w.rows.remove(i);
                    save_dictionary(&w.rows);
                }
                self.edit_row(None);
                self.turn_page(0);
            }
            Act::Edit(i) => self.edit_row(Some(i).filter(|i| self.window.as_ref().is_some_and(|w| w.editing != Some(*i)))),
            Act::ListPage(i) => {
                if let Some(w) = &mut self.window {
                    w.list_page = i;
                }
            }
            Act::Bulk => {
                self.edit_row(None);
                if let Some(w) = &mut self.window {
                    let text: String = w.rows.iter().map(|(a, b)| format!("{a} = {b}\r\n")).collect();
                    w.bulk = true;
                    unsafe { SetWindowTextW(w.edits[3], wide(&text).as_ptr()) };
                }
                self.place_edits();
                if let Some(w) = &self.window {
                    unsafe { SetFocus(w.edits[3]) };
                }
            }
            Act::BulkDone(save) => {
                if save && !self.save_bulk() {
                    return;
                }
                if let Some(w) = &mut self.window {
                    w.bulk = false;
                }
                self.turn_page(0);
                self.place_edits();
            }
        }
        self.config.save();
        self.repaint();
    }

    /// Adds the pair in the boxes, or puts it in place of the row being changed.
    fn add_word(&mut self) {
        let Some(w) = &mut self.window else { return };
        let Some((heard, right)) = pair(&window_text(w.edits[0]), &window_text(w.edits[1])) else {
            if window_text(w.edits[0]).trim_start().starts_with('/') {
                return self.note(t("Regex chưa đúng.", "That regular expression is not valid."));
            }
            return self.note(t("Điền cả hai ô: từ máy hay nghe nhầm, và từ đúng.", "Fill in both boxes: the misheard word and the right one."));
        };
        let old = w.editing;
        let mut at = old.unwrap_or(0);
        if let Some(i) = old {
            w.rows.remove(i);
        }
        at -= w.rows[..at].iter().filter(|(a, _)| a.to_lowercase() == heard.to_lowercase()).count();
        w.rows.retain(|(a, _)| a.to_lowercase() != heard.to_lowercase());
        w.rows.insert(at, (heard, right));
        let saved = save_dictionary(&w.rows);
        if old.is_none() {
            w.list_page = 0;
        }
        unsafe { SetFocus(w.edits[0]) };
        self.edit_row(None);
        self.turn_page(0);
        self.saved(saved);
    }

    fn saved(&mut self, ok: bool) {
        self.note(if ok { t("Đã lưu. Có tác dụng từ câu sau.", "Saved. Works from the next sentence.") } else { t("Không ghi được dictionary.txt", "Cannot write dictionary.txt") });
    }

    /// Row `i` goes into the boxes to be changed; None empties them.
    fn edit_row(&mut self, i: Option<usize>) {
        let Some(w) = &mut self.window else { return };
        w.editing = i;
        let (heard, right) = i.map_or_else(Default::default, |i| w.rows[i].clone());
        unsafe {
            SetWindowTextW(w.edits[0], wide(&heard).as_ptr());
            SetWindowTextW(w.edits[1], wide(&right).as_ptr());
            if i.is_some() {
                SetFocus(w.edits[1]);
                SendMessageW(w.edits[1], SELECT, 0, -1);
            }
        }
        self.repaint();
    }

    /// Moves in the list, and never past its last page.
    fn turn_page(&mut self, by: isize) {
        if let Some(w) = &mut self.window {
            let last = settings::found(&w.rows, &w.find).len().div_ceil(settings::LIST_ROWS).max(1) - 1;
            w.list_page = w.list_page.saturating_add_signed(by).min(last);
        }
        self.repaint();
    }

    /// Takes the big text box as the new dictionary; false when a line makes no sense.
    fn save_bulk(&mut self) -> bool {
        let Some(w) = &mut self.window else { return false };
        match parse_pairs(&window_text(w.edits[3])) {
            Ok(rows) => {
                w.rows = rows;
                let saved = save_dictionary(&w.rows);
                self.saved(saved);
                true
            }
            Err(line) => {
                self.note(&format!("{} {line}: {}", t("Dòng", "Line"), t("chưa đúng dạng nghe = sửa, hoặc regex sai", "should read heard = right, or its pattern is wrong")));
                false
            }
        }
    }

    fn fetch(&mut self) {
        if self.download.is_some() {
            return;
        }
        self.download = Some(0.0);
        let host = self.host as usize;
        std::thread::spawn(move || {
            let last = std::cell::Cell::new(0);
            let result = VIETNAMESE.download(|done| {
                let done = (done * 1000.0) as usize;
                if done >= last.get() + 5 {
                    last.set(done);
                    unsafe { PostMessageW(host as H, PROGRESS, done, 0) };
                }
            });
            unsafe { PostMessageW(host as H, FETCHED, 0, Box::into_raw(Box::new(result)) as isize) };
        });
    }

    /// A key pressed while the window asks for the new one.
    fn capture(&mut self, vk: u16, bits: isize, down: bool) {
        let right = bits >> 24 & 1 == 1;
        let vk = match vk {
            0x11 => 0xa2 + right as u16,
            0x12 => 0xa4 + right as u16,
            0x10 => 0xa0 + (bits >> 16 & 255 == 0x36) as u16,
            _ => vk,
        };
        if down && is_modifier(vk) || !down && !is_modifier(vk) || matches!(vk, 0x5b | 0x5c) {
            return; // a modifier counts when it comes up alone
        }
        let held = |vk: i32, bit: u32| if unsafe { GetKeyState(vk) } < 0 { bit } else { 0 };
        let mut mods = held(0x11, CTRL) | held(0x12, ALT) | held(0x10, SHIFT);
        let mut vk = vk;
        if is_modifier(vk) {
            // when the last one is up: two or more are a combination, one is that very key
            if modifiers_down() != 0 {
                return;
            }
            let seen = bit_of(vk) | self.window.as_ref().map_or(0, |w| w.seen);
            (vk, mods) = if seen.count_ones() > 1 { (0, seen) } else { (vk, 0) };
        }
        let before = self.config.clone();
        if vk != 0x1b {
            let alone = vk == 0 || is_modifier(vk) || matches!(vk, 0x13 | 0x14 | 0x2d | 0x91) || (0x70..=0x87).contains(&vk);
            if !alone && mods & (CTRL | ALT) == 0 {
                return self.note(t("Phím này cần đi cùng Ctrl hoặc Alt, kẻo không gõ chữ được nữa.", "This key needs Ctrl or Alt with it, or you could not type it any more."));
            }
            (self.config.vk, self.config.mods) = (vk, mods);
        }
        if let Some(w) = &mut self.window {
            w.capturing = false;
        }
        self.held = false;
        if self.watch(true) {
            self.config.save();
            self.tray(1);
            self.note("");
        } else {
            self.config = before;
            self.watch(true);
            self.note(t("Phím đó đang bị chương trình khác dùng.", "Another program is using that key."));
        }
    }

    /// Edit boxes in the colours of the palette.
    fn paint_edits(&mut self) {
        if let Some(w) = &mut self.window {
            unsafe {
                DeleteObject(w.brush);
                w.brush = CreateSolidBrush(bgr(settings::field(&PALETTES[self.config.theme])));
                title_bar(w.hwnd, &PALETTES[self.config.theme]);
                w.edits.iter().for_each(|&e| _ = InvalidateRect(e, null(), 1));
                let set = GetProcAddress(LoadLibraryW(wide("uxtheme.dll").as_ptr()), c"SetWindowTheme".as_ptr().cast());
                if !set.is_null() {
                    // a dark scroll bar on dark themes
                    let set: unsafe extern "system" fn(H, *const u16, *const u16) -> i32 = std::mem::transmute(set);
                    let dark = (PALETTES[self.config.theme].back >> 8 & 255) < 128;
                    set(w.edits[3], wide(if dark { "DarkMode_Explorer" } else { "Explorer" }).as_ptr(), null());
                }
            }
        }
    }

    fn place_edits(&self) {
        if let Some(w) = &self.window {
            let line = w.fonts.normal.measure("Ấy").1 as f32;
            for (i, [x, y, width, height]) in settings::edits().into_iter().enumerate() {
                let big = i == 3;
                let high = if big { (height - 14.0) * self.s } else { line };
                let (x, y) = ((x + 8.0) * self.s, y * self.s + (height * self.s - high) / 2.0);
                let shown = w.page == settings::DICTIONARY && w.bulk == big;
                unsafe {
                    MoveWindow(w.edits[i], x as i32, y as i32, ((width - if big { 10.0 } else { 16.0 }) * self.s) as i32, high as i32, 1);
                    ShowWindow(w.edits[i], if shown { 5 } else { 0 });
                }
            }
        }
    }
}

const SELECT: u32 = 0xb1; // EM_SETSEL

fn window_text(hwnd: H) -> String {
    let mut text = vec![0u16; unsafe { SendMessageW(hwnd, 0x0e, 0, 0) } as usize + 1];
    unsafe { GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) };
    narrow(&text)
}

/// The modifier bit of a left or right Shift, Ctrl or Alt.
fn bit_of(vk: u16) -> u32 {
    [SHIFT, CTRL, ALT][(vk as usize - 0xa0) / 2]
}

/// Which of Ctrl, Alt and Shift are down right now, either side.
fn modifiers_down() -> u32 {
    [(0x11, CTRL), (0x12, ALT), (0x10, SHIFT)].iter().map(|&(vk, bit)| if unsafe { GetAsyncKeyState(vk) } < 0 { bit } else { 0 }).sum()
}

fn bgr(color: u32) -> u32 {
    color >> 16 & 255 | color & 0xff00 | (color & 255) << 16
}

/// League of Legends in front: its anti-cheat has nothing to say to an app that stays quiet.
fn in_game() -> bool {
    let mut title = [0u16; 64];
    unsafe { GetWindowTextW(GetForegroundWindow(), title.as_mut_ptr(), 64) };
    narrow(&title).starts_with("League of Legends (TM)")
}

/// Keys as (virtual key, UTF-16 unit when the key is 0, down).
fn send(keys: &[(u16, u16, bool)]) {
    let inputs: Vec<KEYINPUT> = keys
        .iter()
        .map(|&(vk, scan, down)| KEYINPUT { kind: 1, pad: 0, vk, scan, flags: if down { 0 } else { 2 } | if vk == 0 { 4 } else { 0 }, time: 0, pad2: 0, extra: 0, rest: 0 })
        .collect();
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<KEYINPUT>() as i32) };
}

unsafe fn open_clipboard(hwnd: H) -> bool {
    (0..10).any(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(20)); // another program is busy with it
        }
        unsafe { OpenClipboard(hwnd) != 0 }
    })
}

unsafe fn clipboard_text() -> Option<Vec<u16>> {
    unsafe {
        let memory = GetClipboardData(TEXT);
        let data = if memory.is_null() { null_mut() } else { GlobalLock(memory) };
        if data.is_null() {
            return None;
        }
        let text = std::slice::from_raw_parts(data as *const u16, GlobalSize(memory) / 2).to_vec();
        GlobalUnlock(memory);
        Some(text)
    }
}

unsafe fn put_clipboard(format: u32, data: &[u16]) {
    unsafe {
        let memory = GlobalAlloc(2, data.len() * 2);
        std::ptr::copy_nonoverlapping(data.as_ptr(), GlobalLock(memory) as *mut u16, data.len());
        GlobalUnlock(memory);
        SetClipboardData(format, memory);
    }
}

/// A pop-up menu at the mouse; "-" is a line. Returns the item chosen.
fn menu(hwnd: H, items: &[String], checked: Option<usize>) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu();
        for (i, text) in items.iter().enumerate() {
            let flags = if text == "-" { 0x800 } else if checked == Some(i) { 8 } else { 0 };
            AppendMenuW(menu, flags, i + 1, wide(text).as_ptr());
        }
        let mut at = POINT::default();
        GetCursorPos(&mut at);
        SetForegroundWindow(hwnd);
        const RETURN: u32 = 0x100;
        let chosen = TrackPopupMenu(menu, RETURN, at.x, at.y, 0, hwnd, null_mut());
        DestroyMenu(menu);
        (chosen > 0).then(|| chosen as usize - 1)
    }
}

/// Windows 11 paints the title bar in our ground colour; older ones ignore it.
unsafe fn title_bar(hwnd: H, p: &look::Palette) {
    unsafe {
        let set = GetProcAddress(LoadLibraryW(wide("dwmapi.dll").as_ptr()), c"DwmSetWindowAttribute".as_ptr().cast());
        if !set.is_null() {
            let set: unsafe extern "system" fn(H, u32, *const u32, u32) -> i32 = std::mem::transmute(set);
            let dark = (p.back >> 8 & 255) < 128;
            for (what, value) in [(20, dark as u32), (35, bgr(p.back_light)), (36, bgr(p.text))] {
                set(hwnd, what, &value, 4);
            }
        }
    }
}

fn open_settings() {
    let Some(a) = app() else { return };
    unsafe {
        if let Some(w) = &a.window {
            ShowWindow(w.hwnd, 9);
            SetForegroundWindow(w.hwnd);
            return;
        }
        const STYLE: u32 = 0x00ca_0000 | 0x0200_0000; // caption, close, minimise; children keep their pixels
        let mut r = RECT { left: 0, top: 0, right: (settings::W * a.s) as i32, bottom: (settings::HEIGHT * a.s) as i32 };
        AdjustWindowRectEx(&mut r, STYLE, 0, 0);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let (x, y) = ((GetSystemMetrics(0) - w) / 2, ((GetSystemMetrics(1) - h) / 2 - 20).max(0));
        let hwnd = CreateWindowExW(0, wide("SealoSettings").as_ptr(), wide("Sealo").as_ptr(), STYLE, x, y, w, h, null_mut(), null_mut(), null_mut(), null_mut());
        let fonts = Fonts::new(a.s);
        let edits = [0, 1, 2, 3].map(|i| {
            const EDIT: u32 = 0x4001_0080; // child, tab stop, scrolls sideways
            const BIG: u32 = 0x0020_1044; // scroll bar, many lines, Enter makes a new one
            let edit = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), if i == 3 { EDIT | BIG } else { EDIT }, 0, 0, 10, 10, hwnd, null_mut(), null_mut(), null_mut());
            SendMessageW(edit, 0xc5, 0, 0); // no limit but memory
            SendMessageW(edit, 0x30, fonts.normal.handle() as usize, 0);
            edit
        });
        a.window = Some(Window { hwnd, edits, brush: null_mut(), fonts, page: if VIETNAMESE.ready() { 0 } else { settings::MODELS }, hits: Vec::new(), rows: dictionary(), find: String::new(), list_page: 0, editing: None, bulk: false, note: String::new(), capturing: false, deleting: false, seen: 0 });
        SendMessageW(hwnd, 0x80, 0, a.icon as isize);
        a.paint_edits();
        a.place_edits();
        ShowWindow(hwnd, 1);
        SetForegroundWindow(hwnd);
    }
}

unsafe extern "system" fn settings_proc(hwnd: H, message: u32, wparam: usize, lparam: isize) -> isize {
    let other = || unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    let Some(a) = app() else { return other() };
    if a.window.is_none() {
        return other();
    }
    unsafe {
        match message {
            0x14 => 1, // the canvas covers everything
            0x0f => {
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut paint);
                let w = a.window.as_mut().unwrap();
                let mut c = Canvas::new((settings::W * a.s) as i32, (settings::HEIGHT * a.s) as i32);
                w.hits = settings::paint(&mut c, &View {
                    s: a.s, fonts: &w.fonts, config: &a.config, page: w.page, autostart: at_login(), ready: VIETNAMESE.ready(), download: a.download, deleting: w.deleting,
                    capturing: w.capturing, seen: w.seen, rows: &w.rows, find: &w.find, list_page: w.list_page, editing: w.editing, bulk: w.bulk, note: &w.note,
                });
                BitBlt(dc, 0, 0, c.w, c.h, c.dc, 0, 0, 0x00cc_0020);
                EndPaint(hwnd, &paint);
                0
            }
            0x201 => {
                let (x, y) = ((lparam & 0xffff) as i16 as f32, (lparam >> 16 & 0xffff) as i16 as f32);
                let w = a.window.as_mut().unwrap();
                let hit = w.hits.iter().find(|(r, _)| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]).map(|h| h.1);
                if std::mem::take(&mut w.capturing) {
                    a.watch(true);
                    a.note("");
                }
                if let Some(act) = hit {
                    a.act(act);
                }
                0
            }
            0x20a if a.window.as_ref().is_some_and(|w| w.page == settings::DICTIONARY && !w.bulk) => {
                a.turn_page(if (wparam >> 16) as i16 > 0 { -1 } else { 1 });
                0
            }
            // typing in the search box
            0x111 if wparam >> 16 == 0x300 => {
                let w = a.window.as_mut().unwrap();
                if lparam == w.edits[2] as isize {
                    w.find = window_text(w.edits[2]);
                    w.list_page = 0;
                    a.repaint();
                }
                0
            }
            0x100 | 0x101 | 0x104 | 0x105 if a.window.as_ref().unwrap().capturing => {
                a.capture(wparam as u16, lparam, message & 1 == 0);
                0
            }
            0x133 => {
                let p = &PALETTES[a.config.theme];
                SetTextColor(wparam as H, bgr(p.text));
                SetBkColor(wparam as H, bgr(settings::field(p)));
                a.window.as_ref().unwrap().brush as isize
            }
            0x10 => {
                let w = a.window.take().unwrap();
                DestroyWindow(hwnd);
                DeleteObject(w.brush);
                a.watch(true);
                0
            }
            _ => other(),
        }
    }
}

/// The bar can be dragged; it never takes the focus from the program being typed in.
unsafe extern "system" fn bar_proc(hwnd: H, message: u32, wparam: usize, lparam: isize) -> isize {
    unsafe {
        let mut mouse = POINT::default();
        GetCursorPos(&mut mouse);
        match (message, app()) {
            (0x21, _) => 3, // a click does not activate it
            (0x20, a) => {
                let hand = a.is_some_and(|a| a.cross() == Some(true));
                SetCursor(LoadCursorW(null_mut(), if hand { 32649 } else { 32646 }));
                1
            }
            (0x201, Some(a)) if a.cross() == Some(true) => {
                a.cancel();
                0
            }
            (0x201, Some(a)) => {
                a.drag = Some(POINT { x: mouse.x - a.at.x, y: mouse.y - a.at.y });
                SetCapture(hwnd);
                0
            }
            (0x200, Some(a)) => {
                if let Some(grip) = a.drag {
                    let (x, y) = (mouse.x - grip.x, mouse.y - grip.y);
                    if (x, y) != (a.at.x, a.at.y) {
                        a.config.place = Some((x, y));
                        SetWindowPos(hwnd, null_mut(), x, y, 0, 0, 0x15);
                    }
                }
                0
            }
            (0x202 | 0x215, Some(a)) => {
                if a.drag.take().is_some() {
                    ReleaseCapture();
                    if a.config.place.is_some() {
                        a.frame(); // holds it on the screen
                        a.config.place = Some((a.at.x, a.at.y));
                        a.config.save();
                        a.note(t("Đã nhớ chỗ này.", "This place is remembered."));
                    }
                    if a.state == State::Idle && a.mode == Mode::Opening {
                        a.set_mode(Mode::Done);
                    }
                }
                0
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

unsafe extern "system" fn host_proc(hwnd: H, message: u32, wparam: usize, lparam: isize) -> isize {
    let other = || unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    let Some(a) = app() else { return other() };
    match message {
        audio::MIC_DATA => {
            if let Some(r) = a.recorder.as_mut().filter(|r| r.is(wparam)) {
                r.collect(true);
                if let Some(feed) = &a.feed
                    && r.pcm.len() >= a.fed + 1600
                {
                    let _ = feed.send(r.pcm[a.fed..].to_vec());
                    a.fed = r.pcm.len();
                }
                if a.mode == Mode::Opening {
                    a.started = Instant::now();
                    a.set_mode(Mode::Listening);
                }
            }
        }
        0xff => {
            let (mut raw, mut size) = (RAWKEY::default(), size_of::<RAWKEY>() as u32);
            let got = unsafe { GetRawInputData(lparam as H, 0x1000_0003, &mut raw, &mut size, 24) };
            if got != u32::MAX && raw.kind == 1 {
                let right = raw.flags & 2 != 0;
                let vk = match raw.vk {
                    0x11 => 0xa2 + right as u16,
                    0x12 => 0xa4 + right as u16,
                    0x10 => 0xa0 + (raw.make == 0x36) as u16,
                    vk => vk,
                };
                a.key(vk, raw.flags & 1 == 0);
            }
            return other();
        }
        0x312 => a.press(),
        0x113 => match wparam {
            FRAME => a.frame(),
            TAIL => a.finish(),
            _ => a.restore_clipboard(),
        },
        HEARD => {
            let result = *unsafe { Box::from_raw(lparam as *mut Result<String, String>) };
            if wparam == a.clip {
                a.heard(result);
            }
        }
        WORDS => {
            let text = *unsafe { Box::from_raw(lparam as *mut String) };
            if wparam == a.clip {
                a.say(&text);
            }
        }
        PROGRESS => {
            a.download = Some(wparam as f32 / 1000.0);
            a.repaint();
        }
        FETCHED => {
            a.download = None;
            match *unsafe { Box::from_raw(lparam as *mut Result<(), String>) } {
                Ok(()) => a.note(&format!("{} {}.", t("Xong! Đặt con trỏ vào chỗ muốn gõ rồi dùng phím", "Done! Put the cursor anywhere and use"), a.config.key_name())),
                Err(why) => a.note(&why),
            }
            a.place_edits();
        }
        OPEN => open_settings(),
        QUIT => a.quit(),
        TRAY if lparam as u32 == 0x202 => open_settings(),
        TRAY if lparam as u32 == 0x205 => {
            let items = [if a.paused { t("Bật lại", "Resume") } else { t("Tạm tắt", "Pause") }, t("Hiện bản nháp", "Show draft"), t("Cài đặt và từ điển…", "Settings and dictionary…"), "-", t("Thoát", "Quit")].map(String::from);
            match menu(hwnd, &items, a.config.live.then_some(1)) {
                Some(0) => {
                    a.paused = !a.paused;
                    a.held = false;
                    a.watch(true);
                    a.tray(1);
                }
                Some(1) => a.act(Act::Live),
                Some(2) => open_settings(),
                Some(4) => {
                    a.quit();
                }
                _ => {}
            }
        }
        _ if message == unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) } => a.tray(0), // Explorer came back
        _ => return other(),
    }
    0
}

/// Settings > Apps > Sealo > Uninstall: undoes what Sealo-Setup.exe did. The folder goes too, if it is the one the setup made.
fn uninstall(quiet: bool) {
    set_english(Config::load().english);
    let ask = t("Gỡ Sealo khỏi máy? Bộ nghe, từ điển và cài đặt cũng bị xóa.", "Remove Sealo from this PC? Its speech model, dictionary and settings go too.");
    const YES: i32 = 6;
    if !quiet && unsafe { MessageBoxW(null_mut(), wide(ask).as_ptr(), wide("Sealo").as_ptr(), 0x24) } != YES {
        return;
    }
    for _ in 0..40 {
        let running = unsafe { FindWindowW(wide(HOST).as_ptr(), null()) };
        if running.is_null() {
            break;
        }
        unsafe { PostMessageW(running, QUIT, 0, 0) };
        std::thread::sleep(Duration::from_millis(150));
    }
    set_at_login(false);
    unregister();
    let place = |name: &str| std::env::var_os(name).map(std::path::PathBuf::from).unwrap_or_default();
    let _ = std::fs::remove_file(place("APPDATA").join("Microsoft\\Windows\\Start Menu\\Programs\\Sealo.lnk"));
    let ours = place("LOCALAPPDATA").join("Programs\\Sealo");
    if ours.is_absolute() && engine::beside("sealo.exe") == ours.join("sealo.exe") {
        // this very program is in there, so somebody else has to delete it a moment later
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("cmd")
            .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", ours.display()))
            .current_dir(std::env::temp_dir())
            .creation_flags(NO_WINDOW)
            .spawn();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--uninstall") {
        return uninstall(args.get(2).is_some_and(|a| a == "--quiet"));
    }
    if let [_, flag, path] = &args[..]
        && let Some(draw) = [("--shot", shot as fn(&str)), ("--demo", demo)].iter().find(|d| d.0 == flag)
    {
        return (draw.1)(path);
    }
    unsafe {
        let first = FindWindowW(wide(HOST).as_ptr(), null());
        if !first.is_null() {
            PostMessageW(first, OPEN, 0, 0);
            return;
        }
        SetProcessDPIAware();
        let instance = GetModuleHandleW(null());
        let class = |name: &str, proc: WindowProc| {
            let name = wide(name);
            RegisterClassW(&WNDCLASSW {
                style: 0, proc, class_extra: 0, window_extra: 0, instance, icon: null_mut(), cursor: LoadCursorW(null_mut(), 32512), background: null_mut(),
                menu: null(), name: name.as_ptr(),
            });
        };
        class(HOST, host_proc);
        class("SealoSettings", settings_proc);
        class("SealoBar", bar_proc);
        class("SealoLine", DefWindowProcW);
        let window = |ex: u32, name: &str| CreateWindowExW(ex, wide(name).as_ptr(), wide(name).as_ptr(), 0x8000_0000, 0, 0, 0, 0, null_mut(), null_mut(), instance, null_mut());
        let host = window(0x80, HOST);
        // layered, on top, not in the taskbar, never focused; clicks go through the line of words
        const FLOATING: u32 = 0x0008_0000 | 8 | 0x80 | 0x0800_0000 | 0x20;
        let bar = window(FLOATING & !0x20, "SealoBar");
        let line = window(FLOATING, "SealoLine");
        let screen = GetDC(null_mut());
        let s = GetDeviceCaps(screen, 88) as f32 / 96.0;
        ReleaseDC(null_mut(), screen);
        let mut config = Config::load();
        config.theme = config.theme.min(PALETTES.len() - 1);
        set_english(config.english);
        let now = Instant::now();
        APP = Box::into_raw(Box::new(App {
            host, bar, at: POINT::default(), drag: None, line, line_canvas: None, words: String::new(), new_words: false, line_font: Font::new("Segoe UI", 15.0 * s, 400, false), feed: None, fed: 0, clip: 0, s, font: Font::new("Segoe UI", 13.0 * s, 400, false), icon: null_mut(), config, paused: false, state: State::Idle, recorder: None, canvas: None,
            mode: Mode::Done, since: now, started: now, seconds: 0, level: 0.0, show: 0.0, held: false, clean: false, pasting: now, kept: None, window: None, download: None,
        }));
        let a = app().unwrap();
        a.icon = icon(a.config.theme, GetSystemMetrics(49));
        a.tray(0);
        // keys while another program is in front; Windows sends them, nothing hooks into the keyboard
        RegisterRawInputDevices(&RAWINPUTDEVICE { page: 1, usage: 6, flags: 0x100, target: host }, 1, size_of::<RAWINPUTDEVICE>() as u32);
        let free = a.watch(true);
        if !VIETNAMESE.ready() || !free {
            open_settings();
        }
        if !free {
            a.note(t("Phím nói đang bị chương trình khác dùng, chọn phím khác nhé.", "Another program is using the talk key, please choose another."));
        }
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            // Enter saves the pair, Tab goes to the other box, Ctrl+A takes everything
            if message.message == 0x100
                && let Some(w) = app().and_then(|a| a.window.as_ref())
                && let Some(i) = w.edits.iter().position(|&e| e == message.hwnd)
            {
                let other = w.edits[if i == 0 { 1 } else { 0 }];
                match message.wparam {
                    0x0d if i < 2 => {
                        app().unwrap().act(Act::Add);
                        continue;
                    }
                    0x0d if i == 2 => continue,
                    0x09 if i < 3 => {
                        SetFocus(other);
                        SendMessageW(other, SELECT, 0, -1);
                        continue;
                    }
                    0x41 if GetKeyState(0x11) < 0 => {
                        SendMessageW(message.hwnd, SELECT, 0, -1);
                        continue;
                    }
                    _ => {}
                }
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// `--shot FILE.bmp`: every theme's bar and the settings window, to look at without a desktop.
fn shot(path: &str) {
    let s = 1.5;
    let font = Font::new("Segoe UI", 13.0 * s, 400, false);
    let fonts = Fonts::new(s);
    let (w, h) = ((look::BAR_W * s) as i32, (look::BAR_H * s) as i32);
    let (sw, sh) = ((settings::W * s) as i32, (settings::HEIGHT * s) as i32);
    let mut sheet = Canvas::new(w * 3 + sw * 2, (sh * 3).max(h * 14 + 400));
    sheet.pixels().fill(0xffc9ccd2);
    let modes = [
        (Mode::Opening, 0.0, 0.0, 0), (Mode::Listening, 1.37, 0.3, 1), (Mode::Listening, 7.93, 0.65, 7), (Mode::Listening, 12.2, 1.0, 12), (Mode::Working, 0.55, 0.0, 12),
        (Mode::Done, 0.1, 0.0, 12), (Mode::Failed(t("Không nghe thấy gì", "Heard nothing").into()), 0.0, 0.0, 0),
    ];
    let mut bar = Canvas::new(w, h);
    for i in 0..PALETTES.len() {
        for (j, (mode, t, level, seconds)) in modes.iter().enumerate() {
            look::bar(&mut bar, i, s, &font, mode, *t, *level, *seconds, if j < 5 { Some(j == 3) } else { None });
            sheet.stamp(&mut bar, i as i32 % 3 * w, i as i32 / 3 * h * 7 + j as i32 * h);
        }
        let text = ["Mở GitHub lên giúp tôi", "Trong lúc mà tôi nói thì có thể hiện chữ ngay ở dưới được không, kiểu một dòng thôi, chữ cũ thì trôi dần sang bên trái"][i % 2];
        let mut line = Canvas::new((look::LINE_W * s) as i32, (look::LINE_H * s) as i32);
        look::line(&mut line, i, s, &Font::new("Segoe UI", 15.0 * s, 400, false), text);
        let y = h * 14 + i as i32 * line.h;
        sheet.stamp(&mut line, 0, y);
    }
    let rows = [("gu gồ", "Google"), ("phây búc", "Facebook"), ("gít hắp", "GitHub"), ("bằng rush", "bằng Rust"), ("place in", "plugin"), ("lúc idol", "lúc idle"), ("Golen", "Golang"), ("dép lôi", "deploy"), ("com mít", "commit")]
        .map(|(a, b)| (a.to_string(), b.to_string()));
    for i in 0..PALETTES.len() {
        let ready = i != 3;
        let config = Config { vk: 0x78, mods: 0, toggle: i % 2 == 1, top: false, place: (i == 5).then_some((0, 0)), live: true, mic: String::new(), theme: i, english: true };
        set_english(config.english);
        let mut c = Canvas::new(sw, sh);
        settings::paint(&mut c, &View { s, fonts: &fonts, config: &config, page: [0, 1, 2, 3, 4, 2][i], autostart: ready, ready, download: None, deleting: false, capturing: false, seen: 0, rows: &rows, find: "", list_page: 0, editing: (i == 2).then_some(1), bulk: i == 5, note: "" });
        // what the edit boxes, real windows of their own, would show
        let boxes = settings::edits();
        let (font, ink) = (&fonts.normal, PALETTES[i].text);
        if i == 2 {
            for (text, [x, y, ..]) in [&rows[1].0, &rows[1].1].into_iter().zip(boxes) {
                c.text(font, text, (x + 8.0) * s, (y + 5.0) * s, ink, 1.0);
            }
        } else if i == 5 {
            for (n, (a, b)) in rows.iter().enumerate() {
                c.text(font, &format!("{a} = {b}"), (boxes[3][0] + 8.0) * s, (boxes[3][1] + 8.0 + n as f32 * 20.0) * s, ink, 1.0);
            }
        }
        sheet.stamp(&mut c, w * 3 + i as i32 % 2 * sw, i as i32 / 2 * sh);
    }
    save_bmp(&mut sheet, path);
}

/// `--demo FOLDER`: 100 pictures (25 a second) of all bars while somebody speaks, for the animation in the README.
fn demo(folder: &str) {
    let s = 1.5;
    let font = Font::new("Segoe UI", 13.0 * s, 400, false);
    let (w, h) = ((look::BAR_W * s) as i32, (look::BAR_H * s) as i32);
    let (mut sheet, mut bar) = (Canvas::new(w * 2, h * 3), Canvas::new(w, h));
    for n in 0..100 {
        let t = n as f32 * 0.04;
        // words of a third of a second or so, with a breath in the middle; quiet at both ends, so it loops
        let word = (t * 8.3).sin().abs().sqrt() * (0.72 + 0.28 * (t * 2.9).sin());
        let level = (word * ((t - 0.1) * 3.0).clamp(0.0, 1.0) * ((3.85 - t) * 3.0).clamp(0.0, 1.0) * if (1.95..2.2).contains(&t) { 0.1 } else { 1.0 }).clamp(0.0, 1.0);
        sheet.pixels().fill(0xffeceef2);
        for i in 0..PALETTES.len() as i32 {
            look::bar(&mut bar, i as usize, s, &font, &Mode::Listening, t + 2.0, level, t as u32, Some(false));
            sheet.stamp(&mut bar, i % 2 * w, i / 2 * h);
        }
        save_bmp(&mut sheet, &format!("{folder}/{n:03}.bmp"));
    }
}

fn save_bmp(sheet: &mut Canvas, path: &str) {
    let size = (sheet.w * sheet.h * 4) as u32;
    let mut out = Vec::from(*b"BM");
    for v in [54 + size, 0, 54, 40, sheet.w as u32, -sheet.h as u32, 1 | 32 << 16, 0, size, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend(sheet.pixels().iter().flat_map(|p| p.to_le_bytes()));
    let _ = std::fs::write(path, out);
}
