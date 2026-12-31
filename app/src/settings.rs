//! The settings window: a menu on the left, one page at a time on the right, painted on the same canvas as the bar.
//! `paint` only draws and says where things are; main acts.
use crate::canvas::*;
use crate::config::Config;
use crate::engine::VIETNAMESE;
use crate::look::{self, Mode, PALETTES, Palette};
use crate::system;
use crate::words::{english, t};

pub const W: f32 = 640.0;
pub const HEIGHT: f32 = 452.0;
pub const LIST_ROWS: usize = 7;

pub const DICTIONARY: usize = 2;
pub const MODELS: usize = 3;
/// Name, what it is about, and its sign in the symbol font of Windows (a Mac translates them).
const PAGES: [([&str; 2], [&str; 2], &str); 5] = [
    (["Nói", "Talk"], ["Phím, micro và cách bắt đầu một câu.", "The key, the microphone and how a sentence starts."], "\u{e720}"),
    (["Giao diện", "Theme"], ["Thanh hiện lên lúc bạn nói.", "The bar that shows while you talk."], "\u{e790}"),
    (["Từ điển", "Dictionary"], ["Những từ máy hay nghe nhầm.", "Words it keeps mishearing."], "\u{e82d}"),
    (["Models", "Models"], ["Chạy ngay trong máy, giọng nói không gửi đi đâu.", "Runs on this PC; your voice goes nowhere."], "\u{e896}"),
    (["Chung", "General"], ["Những thứ còn lại.", "Everything else."], "\u{e713}"),
];

const SIDE: f32 = 172.0;
const LEFT: f32 = SIDE + 28.0;
const RIGHT: f32 = W - 28.0;
const TOP: f32 = 96.0;
const ROW: f32 = 48.0;
const WIDE: f32 = 220.0; // the controls on the right of a row

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Page(usize),
    Key,
    Toggle(bool),
    Mic,
    Top(bool),
    Live,
    Place,
    Theme(usize),
    Autostart,
    English(bool),
    Download,
    /// The first click asks, the second one deletes.
    Delete,
    Add,
    Remove(usize),
    /// Puts a row of the dictionary into the boxes to be changed.
    Edit(usize),
    ListPage(usize),
    /// The whole dictionary as text: open, and leave it saved or not.
    Bulk,
    BulkDone(bool),
}

pub struct Fonts {
    small: Font,
    pub normal: Font,
    title: Font,
    signs: Font,
    tiny: Font,
}

impl Fonts {
    pub fn new(s: f32) -> Fonts {
        let text = |size: f32, weight| Font::new(system::TEXT_FONT, size * s, weight, false);
        Fonts { small: text(12.0, 400), normal: text(14.0, 400), title: text(22.0, 700), signs: Font::new(system::SIGN_FONT, 15.0 * s, 400, false), tiny: text(8.5, 400) }
    }
}

pub struct View<'a> {
    pub s: f32,
    pub fonts: &'a Fonts,
    pub config: &'a Config,
    pub page: usize,
    pub autostart: bool,
    pub ready: bool,
    pub download: Option<f32>,
    pub deleting: bool,
    pub capturing: bool,
    pub seen: u32,
    pub rows: &'a [(String, String)],
    /// What the search box says, the page of the list, the row being changed, and whether the big text box is open.
    pub find: &'a str,
    pub list_page: usize,
    pub editing: Option<usize>,
    pub bulk: bool,
    pub note: &'a str,
}

/// The dictionary's edit boxes, [x, y, w, h] before scaling: heard, right, search, and the big one.
pub fn edits() -> [[f32; 4]; 4] {
    [
        [LEFT, TOP + 52.0, 148.0, 30.0],
        [LEFT + 176.0, TOP + 52.0, 144.0, 30.0],
        [LEFT + 24.0, TOP - 4.0, 236.0, 30.0],
        [LEFT, TOP - 4.0, RIGHT - LEFT, 284.0],
    ]
}

/// Text to search in: lower case, without the Vietnamese marks.
fn plain(text: &str) -> String {
    const MARKED: [(&str, char); 7] = [
        ("àáảãạăằắẳẵặâầấẩẫậ", 'a'), ("èéẻẽẹêềếểễệ", 'e'), ("ìíỉĩị", 'i'), ("òóỏõọôồốổỗộơờớởỡợ", 'o'), ("ùúủũụưừứửữự", 'u'), ("ỳýỷỹỵ", 'y'), ("đ", 'd'),
    ];
    text.to_lowercase().chars().map(|c| MARKED.iter().find(|(marked, _)| marked.contains(c)).map_or(c, |m| m.1)).collect()
}

/// The rows of the dictionary that hold `find` on either side.
pub fn found(rows: &[(String, String)], find: &str) -> Vec<usize> {
    let find = plain(find.trim());
    (0..rows.len()).filter(|&i| plain(&rows[i].0).contains(&find) || plain(&rows[i].1).contains(&find)).collect()
}

/// The ground of an edit box.
pub fn field(p: &Palette) -> u32 {
    mix(p.back, p.text, 0.09)
}

pub fn paint(c: &mut Canvas, v: &View) -> Vec<([f32; 4], Act)> {
    let (s, f) = (v.s, v.fonts);
    let p = &PALETTES[v.config.theme];
    let (cw, ch) = (c.w as f32, c.h as f32);
    c.paint(0.0, 0.0, cw, ch, |_, y| (mix(p.back_light, p.back, y / ch * 1.4), 1.0));
    c.paint(0.0, 0.0, SIDE * s, ch, |_, _| (p.text, 0.045));
    let mut k = Pen { c, p, s, normal: &f.normal, hits: Vec::new() };

    crate::icons::draw(k.c, v.config.theme, 18.0 * s, 18.0 * s, 40.0 * s);
    k.write(&f.title, "Sealo", 68.0, 22.0, p.text);
    for (i, (name, _, sign)) in PAGES.iter().enumerate() {
        let (y, on) = (78.0 + i as f32 * 40.0, i == v.page);
        if on {
            k.c.round(10.0 * s, y * s, (SIDE - 20.0) * s, 36.0 * s, 9.0 * s, p.line, 0.2);
            k.c.round(10.0 * s, (y + 10.0) * s, 3.0 * s, 16.0 * s, 1.5 * s, p.body, 1.0);
        }
        k.write(&f.signs, sign, 25.0, y + 10.5, if on { p.body } else { p.dim });
        k.write(&f.normal, t(name[0], name[1]), 52.0, y + 8.0, if on { p.text } else { p.dim });
        if i == MODELS && !v.ready {
            k.c.round((SIDE - 28.0) * s, (y + 14.0) * s, 8.0 * s, 8.0 * s, 4.0 * s, p.body, 1.0);
        }
        k.hit(10.0, y, SIDE - 20.0, 36.0, Act::Page(i));
    }
    let key = v.config.key_name();
    k.write(&f.small, if v.config.toggle { t("Bấm để nói:", "Press to talk:") } else { t("Giữ để nói:", "Hold to talk:") }, 25.0, HEIGHT - 50.0, p.dim);
    k.write(&f.small, &key, 25.0, HEIGHT - 33.0, p.text);

    let (title, about, _) = PAGES[v.page];
    k.write(&f.title, t(title[0], title[1]), LEFT, 20.0, p.text);
    k.write(&f.small, t(about[0], about[1]), LEFT, 51.0, p.dim);
    look::rule(k.c, p, LEFT * s, RIGHT * s, 78.0 * s, s);

    let row = |k: &mut Pen, i: usize, name: &str, hint: &str| {
        let y = TOP + i as f32 * ROW;
        k.write(&f.normal, name, LEFT, y + if hint.is_empty() { 6.0 } else { 0.0 }, p.text);
        k.write(&f.small, hint, LEFT, y + 19.0, p.dim);
        y + 2.0
    };
    let x = RIGHT - WIDE;
    match v.page {
        0 => {
            let y = row(&mut k, 0, t("Phím nói", "Talk key"), "");
            let pressed = Config { vk: 0, mods: v.seen, ..v.config.clone() }.key_name() + " …";
            k.button(if !v.capturing { &key } else if v.seen == 0 { t("Nhấn phím mới…", "Press a new key…") } else { &pressed }, x, y, WIDE, v.capturing, Act::Key);
            let y = row(&mut k, 1, t("Cách nói", "How to talk"), "");
            k.pair([t("Giữ để nói", "Hold to talk"), t("Bấm bật/tắt", "Press on / off")], Some(v.config.toggle), x, y, [Act::Toggle(false), Act::Toggle(true)]);
            let y = row(&mut k, 2, t("Micro", "Microphone"), "");
            k.button(if v.config.mic.is_empty() { t("Mặc định của máy", "System default") } else { &v.config.mic }, x, y, WIDE, false, Act::Mic);
            let y = row(&mut k, 3, t("Hiện bản nháp", "Show draft"), "");
            k.switch(v.config.live, y, Act::Live);
            let steps = [
                t("1.  Đặt con trỏ vào chỗ muốn gõ.", "1.  Put the cursor where the words should go.").to_string(),
                match (v.config.toggle, english()) {
                    (false, false) => format!("2.  Giữ {key}, nói, rồi thả ra."),
                    (true, false) => format!("2.  Bấm {key}, nói, rồi bấm lần nữa."),
                    (false, true) => format!("2.  Hold {key}, talk, then let go."),
                    (true, true) => format!("2.  Press {key}, talk, then press again."),
                },
                t("3.  Chữ tự hiện ra. Bấm ✕ trên thanh để bỏ câu.", "3.  The words appear. Click ✕ on the bar to drop the sentence.").to_string(),
            ];
            k.fill(LEFT, 298.0, RIGHT - LEFT, 104.0, 12.0, 0.05);
            for (i, step) in steps.iter().enumerate() {
                k.write(&f.normal, step, LEFT + 18.0, 310.0 + i as f32 * 27.0, if i == 1 { p.text } else { p.dim });
            }
        }
        1 => {
            // every theme shows its own bar, at work
            let size = 0.56 * s;
            let mut bar = Canvas::new((look::BAR_W * size) as i32, (look::BAR_H * size) as i32);
            for i in 0..PALETTES.len() {
                let (x, y) = (LEFT - 2.0 + (i % 2) as f32 * 210.0, TOP - 4.0 + (i / 2) as f32 * 82.0);
                if i == v.config.theme {
                    k.c.round(x * s, y * s, 204.0 * s, 76.0 * s, 12.0 * s, p.line, 0.16);
                }
                k.ring(x, y, 204.0, 76.0, 12.0, i == v.config.theme);
                look::bar(&mut bar, i, size, &f.tiny, &Mode::Listening, 7.93, 0.7, 7, Some(false));
                k.c.stamp(&mut bar, ((x + 2.3) * s) as i32, ((y + 2.0) * s) as i32);
                let name = t(PALETTES[i].name[0], PALETTES[i].name[1]);
                let w = f.small.measure(name).0 as f32 / s;
                k.write(&f.small, name, x + 102.0 - w / 2.0, y + 54.0, if i == v.config.theme { p.text } else { p.dim });
                k.hit(x, y, 204.0, 76.0, Act::Theme(i));
            }
            k.write(&f.normal, t("Chỗ hiện thanh", "Bar position"), LEFT, 351.0, p.text);
            let (moved, top) = (v.config.place.is_some(), v.config.top);
            k.pair([t("Ở dưới", "Bottom"), t("Ở trên", "Top")], if moved { None } else { Some(top) }, x, 347.0, [Act::Top(false), Act::Top(true)]);
            k.write(&f.normal, if moved { t("Đang ở chỗ bạn kéo tới", "Where you dragged it") } else { t("Hoặc kéo tới chỗ khác", "Or somewhere else") }, LEFT, 389.0, p.text);
            k.button(t("Hiện thanh để kéo", "Show the bar to drag it"), x, 385.0, WIDE, false, Act::Place);
        }
        DICTIONARY => {
            let boxes = edits();
            let frame = |k: &mut Pen, x: f32, y: f32, w: f32, h: f32| {
                k.c.round(x * s, y * s, w * s, h * s, 8.0 * s, field(p), 1.0);
                k.ring(x, y, w, h, 8.0, false);
            };
            if v.bulk {
                let [x, y, w, h] = boxes[3];
                frame(&mut k, x, y, w, h);
                k.write(&f.small, t("Mỗi dòng: nghe = sửa. Dán 2 cột từ", "One per line: heard = right. Two"), LEFT + 2.0, y + h + 8.0, p.dim);
                k.write(&f.small, t("Excel cũng được.", "columns from Excel work too."), LEFT + 2.0, y + h + 23.0, p.dim);
                k.button(t("Bỏ", "Cancel"), RIGHT - 184.0, y + h + 9.0, 88.0, false, Act::BulkDone(false));
                k.button(t("Lưu", "Save"), RIGHT - 88.0, y + h + 9.0, 88.0, true, Act::BulkDone(true));
            } else {
                frame(&mut k, LEFT, boxes[2][1], 262.0, 30.0);
                k.write(&f.signs, "\u{e721}", LEFT + 9.0, boxes[2][1] + 8.0, p.dim);
                k.button(t("Sửa nhanh", "Quick edit"), RIGHT - 138.0, boxes[2][1], 138.0, false, Act::Bulk);
                let y = boxes[0][1];
                for ([x, y, w, h], name) in boxes.into_iter().zip([t("nghe thành", "heard as"), t("sửa thành", "change to")]) {
                    k.write(&f.small, name, x + 2.0, y - 18.0, p.dim);
                    frame(&mut k, x, y, w, h);
                }
                let arrow = LEFT + 155.0;
                k.write(&f.normal, "→", arrow, y + 4.0, p.dim);
                k.button(if v.editing.is_some() { t("Lưu", "Save") } else { t("Thêm", "Add") }, RIGHT - 80.0, y, 80.0, true, Act::Add);
                let (list, found) = (y + 38.0, found(v.rows, v.find));
                for (line, &i) in found.iter().skip(v.list_page * LIST_ROWS).take(LIST_ROWS).enumerate() {
                    let y = list + line as f32 * 27.0;
                    if v.editing == Some(i) {
                        k.c.round(LEFT * s, y * s, (RIGHT - LEFT) * s, 27.0 * s, 6.0 * s, p.line, 0.25);
                    } else if line % 2 == 0 {
                        k.fill(LEFT, y, RIGHT - LEFT, 27.0, 6.0, 0.05);
                    }
                    let (heard, good) = (k.fit(&v.rows[i].0, 138.0), k.fit(&v.rows[i].1, 190.0));
                    k.write(&f.normal, &heard, LEFT + 10.0, y + 3.0, p.dim);
                    k.write(&f.normal, "→", arrow, y + 3.0, p.dim);
                    k.write(&f.normal, &good, LEFT + 184.0, y + 3.0, p.text);
                    k.write(&f.normal, "✕", RIGHT - 24.0, y + 3.0, p.dim);
                    k.hit(RIGHT - 34.0, y, 34.0, 27.0, Act::Remove(i));
                    k.hit(LEFT, y, RIGHT - LEFT - 34.0, 27.0, Act::Edit(i));
                }
                if found.is_empty() {
                    let none = if v.rows.is_empty() { t("Chưa có từ nào. Ví dụ: «gu gồ» → «Google».", "No words yet. For example: \"gu gồ\" → \"Google\".") } else { t("Không tìm thấy từ nào.", "Nothing found.") };
                    k.write(&f.normal, none, LEFT + 10.0, list + 4.0, p.dim);
                }
                let (pages, y) = (found.len().div_ceil(LIST_ROWS).max(1), list + LIST_ROWS as f32 * 27.0 + 5.0);
                k.write(&f.small, &format!("{} {}", found.len(), t("từ", "words")), LEFT + 10.0, y + 4.0, p.dim);
                if pages > 1 {
                    let label = format!("{} / {pages}", v.list_page + 1);
                    let w = f.small.measure(&label).0 as f32 / s;
                    k.write(&f.small, &label, RIGHT - 56.0 - w / 2.0, y + 4.0, p.text);
                    for (x, sign, to, open) in [(RIGHT - 112.0, "\u{e76b}", v.list_page.wrapping_sub(1), v.list_page > 0), (RIGHT - 28.0, "\u{e76c}", v.list_page + 1, v.list_page + 1 < pages)] {
                        k.fill(x, y, 28.0, 24.0, 6.0, if open { 0.09 } else { 0.03 });
                        k.write(&f.signs, sign, x + 6.5, y + 4.5, if open { p.text } else { mix(p.back, p.dim, 0.45) });
                        if open {
                            k.hit(x, y, 28.0, 24.0, Act::ListPage(to));
                        }
                    }
                }
            }
        }
        MODELS => {
            let wide = RIGHT - LEFT;
            k.fill(LEFT, TOP, wide, 84.0, 12.0, 0.07);
            k.ring(LEFT, TOP, wide, 84.0, 12.0, v.ready);
            k.write(&f.normal, t("TinyASR tiếng Việt", "TinyASR Vietnamese"), LEFT + 18.0, TOP + 14.0, p.text);
            match (v.ready, v.download) {
                (true, _) => {
                    k.write(&f.small, t("Của Telegram · nghe được cả từ tiếng Anh chen vào", "By Telegram · knows English words mixed in"), LEFT + 18.0, TOP + 38.0, p.dim);
                    k.write(&f.small, t("✓ Đã sẵn sàng", "✓ Ready"), LEFT + 18.0, TOP + 56.0, p.line);
                    let ask = if v.deleting { t("Xóa thật?", "Really?") } else { t("Xóa", "Delete") };
                    k.button(ask, RIGHT - 112.0, TOP + 27.0, 94.0, v.deleting, Act::Delete);
                }
                (_, Some(done)) => {
                    k.write(&f.small, &format!("{} {:.0}%", t("Đang tải…", "Downloading…"), done * 100.0), LEFT + 18.0, TOP + 36.0, p.dim);
                    k.c.round((LEFT + 18.0) * s, (TOP + 60.0) * s, (wide - 36.0) * s, 6.0 * s, 3.0 * s, p.text, 0.14);
                    k.c.round((LEFT + 18.0) * s, (TOP + 60.0) * s, ((wide - 36.0) * done).max(6.0) * s, 6.0 * s, 3.0 * s, p.body, 1.0);
                }
                _ => {
                    k.write(&f.small, &format!("{} · {} MB", t("Của Telegram", "By Telegram"), VIETNAMESE.megabytes), LEFT + 18.0, TOP + 38.0, p.dim);
                    k.write(&f.small, t("Chưa có trong máy", "Not on this PC yet"), LEFT + 18.0, TOP + 56.0, p.dim);
                    k.button(t("Tải về", "Download"), RIGHT - 112.0, TOP + 27.0, 94.0, true, Act::Download);
                }
            }
        }
        _ => {
            let y = row(&mut k, 0, t("Ngôn ngữ", "Language"), "");
            k.pair(["Tiếng Việt", "English"], Some(english()), x, y, [Act::English(false), Act::English(true)]);
            let y = row(&mut k, 1, t(system::AT_LOGIN[0], system::AT_LOGIN[1]), t("Bật máy là nói được ngay.", "Ready as soon as the PC is on."));
            k.switch(v.autostart, y, Act::Autostart);
            row(&mut k, 2, t("Tạm tắt hoặc thoát", "Pause or quit"), t("Bấm chuột phải vào biểu tượng Sealo cạnh đồng hồ.", "Right-click the Sealo icon next to the clock."));
            row(&mut k, 3, t("Phiên bản", "Version"), &format!("Sealo {} · {}", env!("CARGO_PKG_VERSION"), t("không lưu giọng nói, không lưu câu đã nói", "keeps neither your voice nor your words")));
        }
    }
    k.write(&f.small, v.note, LEFT, HEIGHT - 33.0, mix(p.text, p.body, 0.5));
    k.hits
}

struct Pen<'a> {
    c: &'a mut Canvas,
    p: &'a Palette,
    s: f32,
    normal: &'a Font,
    hits: Vec<([f32; 4], Act)>,
}

impl Pen<'_> {
    fn write(&mut self, font: &Font, text: &str, x: f32, y: f32, color: u32) {
        self.c.text(font, text, x * self.s, y * self.s, color, 1.0);
    }

    fn centre(&mut self, text: &str, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let text = self.fit(text, w - 16.0);
        let (tw, th) = self.normal.measure(&text);
        self.c.text(self.normal, &text, (x + w / 2.0) * self.s - tw as f32 / 2.0, (y + h / 2.0) * self.s - th as f32 / 2.0, color, 1.0);
    }

    /// `text`, cut with an ellipsis when it is wider than `w`.
    fn fit(&self, text: &str, w: f32) -> String {
        let mut out = text.to_string();
        while self.normal.measure(&out).0 as f32 > w * self.s && out.chars().count() > 2 {
            out = out.trim_end_matches('…').to_string();
            out.pop();
            out.push('…');
        }
        out
    }

    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, alpha: f32) {
        self.c.round(x * self.s, y * self.s, w * self.s, h * self.s, r * self.s, self.p.text, alpha);
    }

    fn ring(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, strong: bool) {
        let (width, alpha) = if strong { (2.0, 1.0) } else { (1.0, 0.28) };
        self.c.outline(x * self.s, y * self.s, w * self.s, h * self.s, r * self.s, (width * self.s).max(1.0), self.p.line, alpha);
    }

    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, act: Act) {
        self.hits.push(([x * self.s, y * self.s, (x + w) * self.s, (y + h) * self.s], act));
    }

    fn button(&mut self, text: &str, x: f32, y: f32, w: f32, strong: bool, act: Act) {
        if strong {
            self.c.round(x * self.s, y * self.s, w * self.s, 30.0 * self.s, 8.0 * self.s, self.p.body, 1.0);
        } else {
            self.fill(x, y, w, 30.0, 8.0, 0.07);
            self.ring(x, y, w, 30.0, 8.0, false);
        }
        self.centre(text, x, y, w, 30.0, if strong { 0xfffaf0 } else { self.p.text });
        self.hit(x, y, w, 30.0, act);
    }

    fn switch(&mut self, on: bool, y: f32, act: Act) {
        let s = self.s;
        self.c.round((RIGHT - 46.0) * s, (y + 3.0) * s, 46.0 * s, 24.0 * s, 12.0 * s, if on { self.p.body } else { self.p.dim }, if on { 1.0 } else { 0.35 });
        self.c.round((RIGHT - if on { 21.0 } else { 43.0 }) * s, (y + 6.0) * s, 18.0 * s, 18.0 * s, 9.0 * s, 0xfffaf0, 1.0);
        self.hit(RIGHT - 46.0, y, 46.0, 30.0, act);
    }

    fn pair(&mut self, names: [&str; 2], second: Option<bool>, x: f32, y: f32, acts: [Act; 2]) {
        self.fill(x, y, WIDE, 30.0, 8.0, 0.07);
        let half = WIDE / 2.0;
        for i in 0..2 {
            let (left, on) = (x + i as f32 * half, second == Some(i == 1));
            if on {
                let (l, t, w, h, r) = ((left + 2.0) * self.s, (y + 2.0) * self.s, (half - 4.0) * self.s, 26.0 * self.s, 6.5 * self.s);
                self.c.round(l, t, w, h, r, self.p.line, 0.24);
                self.c.outline(l, t, w, h, r, self.s.max(1.0), self.p.line, 0.7);
            }
            self.centre(names[i], left, y, half, 30.0, if on { self.p.text } else { self.p.dim });
            self.hit(left, y, half, 30.0, acts[i]);
        }
    }
}
