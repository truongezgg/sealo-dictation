//! What the user chose: sealo.ini and dictionary.txt next to the exe, and the "start with Windows" key.
use crate::engine::beside;
use crate::ffi::*;
use crate::pattern::{Line, Pattern, split_line};
use crate::words::t;
use std::ptr::null_mut;

/// The language number of a Vietnamese Windows; the app starts in English on any other.
const VIETNAMESE_WINDOWS: u16 = 0x2a;

pub const ALT: u32 = 1;
pub const CTRL: u32 = 2;
pub const SHIFT: u32 = 4;

#[derive(Clone, PartialEq)]
pub struct Config {
    /// The key to speak: a virtual key (left and right told apart) and the modifiers held with it.
    /// 0: the modifiers by themselves, such as Ctrl + Alt.
    pub vk: u16,
    pub mods: u32,
    /// Press once to start and once to stop, instead of holding.
    pub toggle: bool,
    /// The bar at the top of the screen instead of the bottom.
    pub top: bool,
    /// Where the user dragged the bar to: the corner of its window on the desktop. It stays there instead of `top`.
    pub place: Option<(i32, i32)>,
    /// The words on a line under the bar while speaking.
    pub live: bool,
    pub mic: String,
    pub theme: usize,
    /// The app speaks English; what it hears stays Vietnamese.
    pub english: bool,
}

impl Config {
    pub fn load() -> Config {
        let mut c = Config { vk: 0x78, mods: 0, toggle: false, top: false, place: None, live: false, mic: String::new(), theme: 2, english: unsafe { GetUserDefaultUILanguage() } & 0x3ff != VIETNAMESE_WINDOWS };
        for (key, value) in std::fs::read_to_string(beside("sealo.ini")).unwrap_or_default().lines().filter_map(|l| l.split_once('=')) {
            let number = value.trim().parse::<u32>();
            match (key.trim(), number) {
                ("mic", _) => c.mic = value.trim().into(),
                ("place", _) => c.place = value.split_once(',').and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?))),
                ("vk", Ok(n)) => c.vk = n as u16,
                ("mods", Ok(n)) => c.mods = n,
                ("toggle", Ok(n)) => c.toggle = n != 0,
                ("top", Ok(n)) => c.top = n != 0,
                ("live", Ok(n)) => c.live = n != 0,
                ("english", Ok(n)) => c.english = n != 0,
                ("theme", Ok(n)) => c.theme = n as usize,
                _ => {}
            }
        }
        c
    }

    pub fn save(&self) {
        let text = format!(
            "vk={}\nmods={}\ntoggle={}\ntop={}\nlive={}\ntheme={}\nenglish={}\nmic={}\n",
            self.vk, self.mods, self.toggle as u8, self.top as u8, self.live as u8, self.theme, self.english as u8, self.mic
        );
        let place = self.place.map_or(String::new(), |(x, y)| format!("place={x},{y}\n"));
        let _ = std::fs::write(beside("sealo.ini"), text + &place);
    }

    /// Ctrl, Alt and Shift only: Windows has no hot key for those, the app watches the keyboard instead.
    pub fn only_modifiers(&self) -> bool {
        self.vk == 0 || is_modifier(self.vk)
    }

    pub fn key_name(&self) -> String {
        let mut name = String::new();
        for (bit, word) in [(CTRL, "Ctrl + "), (ALT, "Alt + "), (SHIFT, "Shift + ")] {
            if self.mods & bit != 0 {
                name += word;
            }
        }
        if self.vk == 0 { name.trim_end_matches(" + ").into() } else { name + &key_name(self.vk) }
    }
}

/// Ctrl, Alt or Shift, left or right.
pub fn is_modifier(vk: u16) -> bool {
    (0xa0..=0xa5).contains(&vk)
}

fn key_name(vk: u16) -> String {
    match vk {
        0xa0 => t("Shift trái", "Left Shift").into(),
        0xa1 => t("Shift phải", "Right Shift").into(),
        0xa2 => t("Ctrl trái", "Left Ctrl").into(),
        0xa3 => t("Ctrl phải", "Right Ctrl").into(),
        0xa4 => t("Alt trái", "Left Alt").into(),
        0xa5 => t("Alt phải", "Right Alt").into(),
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0d => "Enter".into(),
        0x13 => "Pause".into(),
        0x14 => "Caps Lock".into(),
        0x20 => t("Phím cách", "Space").into(),
        0x21 => "Page Up".into(),
        0x22 => "Page Down".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "←".into(),
        0x26 => "↑".into(),
        0x27 => "→".into(),
        0x28 => "↓".into(),
        0x2d => "Insert".into(),
        0x2e => "Delete".into(),
        0x30..=0x39 | 0x41..=0x5a => (vk as u8 as char).to_string(),
        0x60..=0x69 => format!("{} {}", t("Số", "Num"), vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6f),
        0x91 => "Scroll Lock".into(),
        0xc0 => "`".into(),
        _ => format!("{} {vk:#x}", t("Phím", "Key")),
    }
}

const HEADER: &str = "# nghe thành = sửa thành (mỗi dòng một cặp; sửa xong là có tác dụng từ câu sau)\n";

pub fn dictionary() -> Vec<(String, String)> {
    let text = std::fs::read_to_string(beside("dictionary.txt")).unwrap_or_default();
    let lines = text.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim_start().starts_with('#'));
    lines
        .filter_map(|l| match split_line(l)? {
            Line::Words(a, b) => Some((a.to_string(), b.to_string())),
            Line::Pattern(a, b) => Some((format!("/{a}/"), b.to_string())),
        })
        .collect()
}

/// One pair as it goes into the dictionary: words tidied up, a `/pattern/` as it is. None: a side is missing or the pattern is wrong.
pub fn pair(heard: &str, right: &str) -> Option<(String, String)> {
    let (heard, right) = (heard.trim(), right.trim());
    if let Some(Line::Pattern(pattern, _)) = split_line(&format!("{heard} ="))
        && heard.len() == pattern.len() + 2
    {
        return Pattern::new(pattern).map(|_| (heard.to_string(), right.to_string()));
    }
    let clean = |s: &str| s.replace(['=', '\t'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    Some((clean(heard), clean(right))).filter(|(a, b)| !a.is_empty() && !b.is_empty())
}

/// Pairs typed or pasted as text, one on a line: "heard = right", or two columns from Excel. Err: the first line that makes no sense.
pub fn parse_pairs(text: &str) -> Result<Vec<(String, String)>, usize> {
    let mut rows: Vec<(String, String)> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let row = match split_line(line) {
            Some(Line::Words(a, b)) => pair(a, b),
            Some(Line::Pattern(a, b)) => pair(&format!("/{a}/"), b),
            None => None,
        };
        let row = row.ok_or(i + 1)?;
        if !rows.iter().any(|(a, _)| a.to_lowercase() == row.0.to_lowercase()) {
            rows.push(row);
        }
    }
    Ok(rows)
}

pub fn save_dictionary(rows: &[(String, String)]) -> bool {
    let text: String = rows.iter().map(|(a, b)| format!("{a} = {b}\n")).collect();
    std::fs::write(beside("dictionary.txt"), HEADER.to_string() + &text).is_ok()
}

const USER: H = 0x8000_0001u32 as i32 as isize as H; // HKEY_CURRENT_USER
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// Takes Sealo out of Windows' list of apps.
pub fn unregister() {
    unsafe { RegDeleteKeyW(USER, wide("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Sealo").as_ptr()) };
}

pub fn starts_with_windows() -> bool {
    const ANY: u32 = 0xffff;
    unsafe { RegGetValueW(USER, wide(RUN).as_ptr(), wide("Sealo").as_ptr(), ANY, null_mut(), null_mut(), null_mut()) == 0 }
}

pub fn start_with_windows(on: bool) {
    let (key, name) = (wide(RUN), wide("Sealo"));
    unsafe {
        if on {
            let path = wide(&format!("\"{}\"", std::env::current_exe().unwrap_or_default().display()));
            RegSetKeyValueW(USER, key.as_ptr(), name.as_ptr(), 1, path.as_ptr(), path.len() as u32 * 2);
        } else {
            RegDeleteKeyValueW(USER, key.as_ptr(), name.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_typed_and_pasted_pairs() {
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let text = "# note\r\nPasel = Paseo\r\n\r\nba  xeo\tPaseo\t\r\npasel = other\r\nplace in → plugin\r\nGolen -> Golang";
        assert_eq!(super::parse_pairs(text), Ok(vec![pair("Pasel", "Paseo"), pair("ba xeo", "Paseo"), pair("place in", "plugin"), pair("Golen", "Golang")]));
        assert_eq!(super::parse_pairs("a = b\nno sign"), Err(2));
        assert_eq!(super::parse_pairs("a ="), Err(1));
        assert_eq!(super::parse_pairs(""), Ok(vec![]));
        assert_eq!(super::parse_pairs("/ba\\s?(xeo|seo)/ = Paseo\n/ờ+/ ="), Ok(vec![pair("/ba\\s?(xeo|seo)/", "Paseo"), pair("/ờ+/", "")]));
        assert_eq!(super::parse_pairs("a = b\n/(a/ = b"), Err(2));
    }
}
