//! What Sealo asks of Windows besides windows and sound.
use crate::canvas::Canvas;
use crate::config::{ALT, CTRL, SHIFT};
use crate::ffi::*;
use crate::icons;
use crate::words::t;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};

pub const TEXT_FONT: &str = "Segoe UI";
pub const SIGN_FONT: &str = "Segoe MDL2 Assets";
pub const AT_LOGIN: [&str; 2] = ["Mở cùng Windows", "Start with Windows"];
pub const TALK_KEY: u16 = 0x78; // F9
pub const MODIFIERS: [(u32, &str); 3] = [(CTRL, "Ctrl + "), (ALT, "Alt + "), (SHIFT, "Shift + ")];

pub fn vietnamese() -> bool {
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x2a }
}

/// The folder of the exe.
pub fn home() -> PathBuf {
    std::env::current_exe().unwrap_or_default().parent().map(PathBuf::from).unwrap_or_default()
}

pub fn server() -> Command {
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(home().join("tinyasr-server.exe"));
    command.creation_flags(NO_WINDOW);
    command
}

pub fn icon(i: usize, size: i32) -> H {
    let c: Canvas = icons::picture(i, size);
    unsafe {
        let blank = vec![0u8; (size * size) as usize];
        let mask = CreateBitmap(size, size, 1, 1, blank.as_ptr());
        let icon = CreateIconIndirect(&ICONINFO { icon: 1, x: 0, y: 0, mask, color: c.bitmap });
        DeleteObject(mask);
        icon
    }
}

/// Ctrl, Alt or Shift, left or right.
pub fn is_modifier(vk: u16) -> bool {
    (0xa0..=0xa5).contains(&vk)
}

pub fn key_name(vk: u16) -> String {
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

/// A closed-by-itself WinHTTP handle.
struct Web(H);
impl Drop for Web {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

pub fn fetch(path: &str, size: usize, progress: impl Fn(usize)) -> Result<Vec<u8>, String> {
    const HTTPS: u32 = 0x0080_0000;
    const STATUS: u32 = 19 | 0x2000_0000;
    let offline = || t("Không tải được, kiểm tra mạng rồi thử lại", "Download failed, check the network and try again").to_string();
    unsafe {
        let session = Web(WinHttpOpen(wide("Sealo/0.1").as_ptr(), 4, null(), null(), 0));
        let site = Web(WinHttpConnect(session.0, wide("huggingface.co").as_ptr(), 443, 0));
        let request = Web(WinHttpOpenRequest(site.0, wide("GET").as_ptr(), wide(path).as_ptr(), null(), null(), null_mut(), HTTPS));
        if request.0.is_null() || WinHttpSendRequest(request.0, null(), 0, null_mut(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            return Err(offline());
        }
        let (mut status, mut four) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, STATUS, null(), &mut status, &mut four, null_mut());
        if status != 200 {
            return Err(format!("{} {status}", t("Trang tải báo lỗi", "The download site says")));
        }
        let mut data = vec![0u8; size];
        let mut got = 0;
        while got < size {
            let mut n = 0;
            let want = (size - got).min(1 << 16) as u32;
            if WinHttpReadData(request.0, data[got..].as_mut_ptr(), want, &mut n) == 0 || n == 0 {
                return Err(offline());
            }
            got += n as usize;
            progress(got);
        }
        Ok(data)
    }
}

pub fn sha256(data: &[u8]) -> String {
    let (mut algorithm, mut out) = (null_mut(), [0u8; 32]);
    unsafe {
        BCryptOpenAlgorithmProvider(&mut algorithm, wide("SHA256").as_ptr(), null(), 0);
        BCryptHash(algorithm, null_mut(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32);
    }
    out.iter().map(|b| format!("{b:02x}")).collect()
}

const USER: H = 0x8000_0001u32 as i32 as isize as H; // HKEY_CURRENT_USER
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// Takes Sealo out of Windows' list of apps.
pub fn unregister() {
    unsafe { RegDeleteKeyW(USER, wide("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Sealo").as_ptr()) };
}

pub fn at_login() -> bool {
    const ANY: u32 = 0xffff;
    unsafe { RegGetValueW(USER, wide(RUN).as_ptr(), wide("Sealo").as_ptr(), ANY, null_mut(), null_mut(), null_mut()) == 0 }
}

pub fn set_at_login(on: bool) {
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
