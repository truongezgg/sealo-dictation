//! What Sealo asks of macOS; the same questions as windows/system.rs.
use crate::config::{ALT, CTRL, SHIFT};
use crate::words::t;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

pub const TEXT_FONT: &str = "system";
pub const SIGN_FONT: &str = "symbols";
pub const AT_LOGIN: [&str; 2] = ["Mở khi đăng nhập", "Open at login"];
/// Right Option: the F keys of a Mac do other things unless Fn is held.
pub const TALK_KEY: u16 = 61;
pub const COMMAND: u32 = 8;
pub const MODIFIERS: [(u32, &str); 4] = [(CTRL, "Control + "), (ALT, "Option + "), (SHIFT, "Shift + "), (COMMAND, "Command + ")];

/// Where Sealo keeps its files, where its programs are, and whether the Mac speaks Vietnamese; the Swift side knows.
pub static PLACES: OnceLock<(PathBuf, PathBuf, bool)> = OnceLock::new();

pub fn vietnamese() -> bool {
    PLACES.get().is_some_and(|p| p.2)
}

pub fn home() -> PathBuf {
    PLACES.get().map(|p| p.0.clone()).unwrap_or_default()
}

pub fn server() -> Command {
    let mut command = Command::new(PLACES.get().map(|p| p.1.join("tinyasr-server")).unwrap_or_default());
    command.env("SEALO_DICTIONARY", home().join("dictionary.txt")).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

pub fn is_modifier(key: u16) -> bool {
    matches!(key, 54..=56 | 58..=62)
}

pub fn key_name(key: u16) -> String {
    const LETTERS: &str = "asdfhgzxcv§bqweryt123465=97-80]ou[ip\rlj'k;\\,/nm.\t `";
    let f = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90].iter().position(|&k| k == key);
    match key {
        _ if f.is_some() => format!("F{}", f.unwrap() + 1),
        54 => t("Command phải", "Right Command").into(),
        55 => t("Command trái", "Left Command").into(),
        56 => t("Shift trái", "Left Shift").into(),
        60 => t("Shift phải", "Right Shift").into(),
        58 => t("Option trái", "Left Option").into(),
        61 => t("Option phải", "Right Option").into(),
        59 => t("Control trái", "Left Control").into(),
        62 => t("Control phải", "Right Control").into(),
        36 => "Return".into(),
        48 => "Tab".into(),
        49 => t("Phím cách", "Space").into(),
        51 => "Delete".into(),
        123 => "←".into(),
        124 => "→".into(),
        125 => "↓".into(),
        126 => "↑".into(),
        0..=50 => LETTERS.chars().nth(key as usize).unwrap_or('?').to_uppercase().collect(),
        _ => format!("{} {key}", t("Phím", "Key")),
    }
}

/// curl is part of macOS and knows its proxies and certificates.
pub fn fetch(path: &str, size: usize, progress: impl Fn(usize)) -> Result<Vec<u8>, String> {
    let offline = || t("Không tải được, kiểm tra mạng rồi thử lại", "Download failed, check the network and try again").to_string();
    let mut curl = Command::new("/usr/bin/curl")
        .args(["-sfL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20", &format!("https://huggingface.co{path}")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| offline())?;
    let mut out = curl.stdout.take().ok_or_else(offline)?.take(size as u64 + 1);
    let (mut data, mut block) = (Vec::with_capacity(size), vec![0u8; 1 << 16]);
    while let Ok(n @ 1..) = out.read(&mut block) {
        data.extend(&block[..n]);
        progress(data.len());
    }
    drop(out);
    let fine = curl.wait().is_ok_and(|s| s.success());
    if fine && data.len() == size { Ok(data) } else { Err(offline()) }
}

pub fn sha256(data: &[u8]) -> String {
    unsafe extern "C" {
        fn CC_SHA256(data: *const u8, len: u32, out: *mut u8) -> *mut u8;
    }
    let mut out = [0u8; 32];
    unsafe { CC_SHA256(data.as_ptr(), data.len() as u32, out.as_mut_ptr()) };
    out.iter().map(|b| format!("{b:02x}")).collect()
}
