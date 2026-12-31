//! Sealo-Setup.exe: one file that puts Sealo into the user's own programs folder and opens it. No administrator, no questions.
//! `Sealo-Setup.exe --to FOLDER` only unpacks the files there: no shortcut, no entry in Windows' list of apps, nothing started.
#![windows_subsystem = "windows"]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Duration;

type H = *mut c_void;

const FILES: [(&str, &[u8]); 5] = [
    ("sealo.exe", include_bytes!("../../dist/sealo.exe")),
    ("tinyasr-server.exe", include_bytes!("../../dist/tinyasr-server.exe")),
    ("LICENSE.txt", include_bytes!("../../dist/LICENSE.txt")),
    ("TINYASR-LICENSE.txt", include_bytes!("../../dist/TINYASR-LICENSE.txt")),
    ("THIRD-PARTY.md", include_bytes!("../../dist/THIRD-PARTY.md")),
];

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const SHELL_LINK: Guid = Guid(0x00021401, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const I_SHELL_LINK: Guid = Guid(0x000214f9, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const I_PERSIST_FILE: Guid = Guid(0x0000010b, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);

#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> H;
    fn PostMessageW(hwnd: H, message: u32, wparam: usize, lparam: isize) -> i32;
    fn MessageBoxW(hwnd: H, text: *const u16, title: *const u16, kind: u32) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: H, how: u32) -> i32;
    fn CoCreateInstance(class: *const Guid, outer: H, context: u32, id: *const Guid, object: *mut H) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegSetKeyValueW(root: H, key: *const u16, name: *const u16, kind: u32, data: *const c_void, bytes: u32) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn t(vietnamese: &'static str, english: &'static str) -> &'static str {
    if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x2a { vietnamese } else { english }
}

/// Asks a running Sealo to leave, and waits for it.
fn close_sealo() -> Result<(), String> {
    const QUIT: u32 = 0x8007; // the same number in the app
    let running = || unsafe { FindWindowW(wide("SealoHost").as_ptr(), null()) };
    for _ in 0..40 {
        let window = running();
        if window.is_null() {
            return Ok(());
        }
        unsafe { PostMessageW(window, QUIT, 0, 0) };
        std::thread::sleep(Duration::from_millis(150));
    }
    Err(t("Sealo đang chạy. Bấm chuột phải vào biểu tượng Sealo cạnh đồng hồ, chọn Thoát, rồi mở lại file này.",
        "Sealo is running. Right-click its icon next to the clock, choose Quit, then open this file again.").into())
}

fn unpack(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for (name, data) in FILES {
        let (path, old) = (folder.join(name), folder.join(format!("{name}.old")));
        let _ = std::fs::remove_file(&old);
        if std::fs::write(&path, data).is_err() {
            // a program that still runs cannot be overwritten, but it can be moved aside
            std::fs::rename(&path, &old)?;
            std::fs::write(&path, data)?;
        }
    }
    Ok(())
}

/// Calls method number `N` of a COM object with one argument or two.
macro_rules! method {
    ($object:expr, $n:literal, ($($kind:ty),*), $($argument:expr),*) => {{
        let table = *($object as *const *const usize);
        let call: unsafe extern "system" fn(H $(, $kind)*) -> i32 = std::mem::transmute(*table.add($n));
        call($object $(, $argument)*)
    }};
}

fn shortcut(program: &Path, folder: &Path, file: &Path) -> bool {
    let (program, folder, file) = (wide(&program.to_string_lossy()), wide(&folder.to_string_lossy()), wide(&file.to_string_lossy()));
    unsafe {
        CoInitializeEx(null_mut(), 2);
        let (mut link, mut disk) = (null_mut(), null_mut());
        if CoCreateInstance(&SHELL_LINK, null_mut(), 1, &I_SHELL_LINK, &mut link) < 0 {
            return false;
        }
        method!(link, 20, (*const u16), program.as_ptr()); // SetPath
        method!(link, 9, (*const u16), folder.as_ptr()); // SetWorkingDirectory
        method!(link, 7, (*const u16), wide("Vietnamese voice typing").as_ptr()); // SetDescription
        let mut saved = method!(link, 0, (*const Guid, *mut H), &I_PERSIST_FILE, &mut disk); // QueryInterface
        if saved >= 0 {
            saved = method!(disk, 6, (*const u16, i32), file.as_ptr(), 1); // Save
            method!(disk, 2, (),); // Release
        }
        method!(link, 2, (),);
        saved >= 0
    }
}

/// The entry in Settings > Apps, where Sealo can be removed again.
fn register(folder: &Path) {
    const USER: H = 0x8000_0001u32 as i32 as isize as H;
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Sealo");
    let program = folder.join("sealo.exe").display().to_string();
    let texts = [
        ("DisplayName", "Sealo".to_string()), ("DisplayVersion", env!("CARGO_PKG_VERSION").into()), ("Publisher", "truongezgg".into()), ("DisplayIcon", program.clone()),
        ("InstallLocation", folder.display().to_string()), ("UninstallString", format!("\"{program}\" --uninstall")),
        ("QuietUninstallString", format!("\"{program}\" --uninstall --quiet")), ("URLInfoAbout", "https://github.com/truongezgg/sealo-dictation".into()),
    ];
    for (name, text) in texts {
        let text = wide(&text);
        unsafe { RegSetKeyValueW(USER, key.as_ptr(), wide(name).as_ptr(), 1, text.as_ptr().cast(), text.len() as u32 * 2) };
    }
    let kilobytes = FILES.iter().map(|f| f.1.len()).sum::<usize>() as u32 / 1024;
    for (name, number) in [("NoModify", 1u32), ("NoRepair", 1), ("EstimatedSize", kilobytes)] {
        unsafe { RegSetKeyValueW(USER, key.as_ptr(), wide(name).as_ptr(), 4, (&raw const number).cast(), 4) };
    }
}

fn install() -> Result<(), String> {
    let broken = |e: std::io::Error| format!("{}: {e}", t("Không cài được Sealo", "Sealo could not be installed"));
    let args: Vec<String> = std::env::args().collect();
    if let [_, flag, folder] = &args[..]
        && flag == "--to"
    {
        return unpack(Path::new(folder)).map_err(broken);
    }
    let place = |name: &str| std::env::var_os(name).map(PathBuf::from).ok_or(format!("%{name}% ?"));
    let folder = place("LOCALAPPDATA")?.join("Programs\\Sealo");
    close_sealo()?;
    unpack(&folder).map_err(broken)?;
    let program = folder.join("sealo.exe");
    shortcut(&program, &folder, &place("APPDATA")?.join("Microsoft\\Windows\\Start Menu\\Programs\\Sealo.lnk"));
    register(&folder);
    std::process::Command::new(&program).current_dir(&folder).spawn().map_err(broken)?;
    Ok(())
}

fn main() {
    if let Err(why) = install() {
        unsafe { MessageBoxW(null_mut(), wide(&why).as_ptr(), wide("Sealo").as_ptr(), 0x10) };
        std::process::exit(1);
    }
}
