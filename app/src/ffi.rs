//! The Windows calls Sealo makes, declared by hand: no package to download or trust.
#![allow(non_snake_case, clippy::upper_case_acronyms, clippy::too_many_arguments)]
use std::ffi::c_void;

/// Any Windows handle.
pub type H = *mut c_void;
pub type WindowProc = unsafe extern "system" fn(H, u32, usize, isize) -> isize;

/// Text as Windows wants it: UTF-16 with a zero at the end.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The text of a UTF-16 buffer, up to its zero.
pub fn narrow(text: &[u16]) -> String {
    String::from_utf16_lossy(&text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())])
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BITMAPINFOHEADER {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub bits: u16,
    pub compression: u32,
    pub image: u32,
    pub x_per_meter: i32,
    pub y_per_meter: i32,
    pub used: u32,
    pub important: u32,
}

#[repr(C)]
pub struct WNDCLASSW {
    pub style: u32,
    pub proc: WindowProc,
    pub class_extra: i32,
    pub window_extra: i32,
    pub instance: H,
    pub icon: H,
    pub cursor: H,
    pub background: H,
    pub menu: *const u16,
    pub name: *const u16,
}

#[repr(C)]
pub struct MSG {
    pub hwnd: H,
    pub message: u32,
    pub wparam: usize,
    pub lparam: isize,
    pub time: u32,
    pub point: POINT,
}

#[repr(C)]
pub struct PAINTSTRUCT {
    pub dc: H,
    pub erase: i32,
    pub rect: RECT,
    pub restore: i32,
    pub update: i32,
    pub reserved: [u8; 32],
}

#[repr(C)]
pub struct MONITORINFO {
    pub size: u32,
    pub monitor: RECT,
    pub work: RECT,
    pub flags: u32,
}

#[repr(C)]
pub struct BLENDFUNCTION {
    pub op: u8,
    pub flags: u8,
    pub alpha: u8,
    pub format: u8,
}

#[repr(C)]
pub struct RAWINPUTDEVICE {
    pub page: u16,
    pub usage: u16,
    pub flags: u32,
    pub target: H,
}

/// A keyboard's RAWINPUT; `rest` leaves room for the larger mouse form.
#[repr(C)]
#[derive(Default)]
pub struct RAWKEY {
    pub kind: u32,
    pub size: u32,
    pub device: usize,
    pub wparam: usize,
    pub make: u16,
    pub flags: u16,
    pub reserved: u16,
    pub vk: u16,
    pub message: u32,
    pub extra: u32,
    pub rest: [u64; 2],
}

/// An INPUT that holds a key.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct KEYINPUT {
    pub kind: u32,
    pub pad: u32,
    pub vk: u16,
    pub scan: u16,
    pub flags: u32,
    pub time: u32,
    pub pad2: u32,
    pub extra: usize,
    pub rest: u64,
}

#[repr(C)]
pub struct ICONINFO {
    pub icon: i32,
    pub x: u32,
    pub y: u32,
    pub mask: H,
    pub color: H,
}

#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub size: u32,
    pub hwnd: H,
    pub id: u32,
    pub flags: u32,
    pub message: u32,
    pub icon: H,
    pub tip: [u16; 128],
    pub state: u32,
    pub state_mask: u32,
    pub info: [u16; 256],
    pub version: u32,
    pub title: [u16; 64],
    pub info_flags: u32,
    pub guid: [u32; 4],
    pub balloon: H,
}

#[repr(C, packed)]
pub struct WAVEFORMATEX {
    pub tag: u16,
    pub channels: u16,
    pub rate: u32,
    pub bytes_per_second: u32,
    pub block: u16,
    pub bits: u16,
    pub extra: u16,
}

#[repr(C)]
pub struct WAVEHDR {
    pub data: *mut i16,
    pub length: u32,
    pub recorded: u32,
    pub user: usize,
    pub flags: u32,
    pub loops: u32,
    pub next: H,
    pub reserved: usize,
}

#[repr(C)]
#[derive(Default)]
pub struct WAVEINCAPSW {
    pub maker: u16,
    pub product: u16,
    pub version: u32,
    pub name: [u16; 32],
    pub formats: u32,
    pub channels: u16,
    pub reserved: u16,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub fn CreateCompatibleDC(dc: H) -> H;
    pub fn DeleteDC(dc: H) -> i32;
    pub fn CreateDIBSection(dc: H, info: *const BITMAPINFOHEADER, usage: u32, bits: *mut H, section: H, offset: u32) -> H;
    pub fn CreateBitmap(w: i32, h: i32, planes: u32, bits: u32, data: *const u8) -> H;
    pub fn CreateSolidBrush(color: u32) -> H;
    pub fn SelectObject(dc: H, object: H) -> H;
    pub fn DeleteObject(object: H) -> i32;
    pub fn BitBlt(dc: H, x: i32, y: i32, w: i32, h: i32, from: H, fx: i32, fy: i32, op: u32) -> i32;
    pub fn GetDeviceCaps(dc: H, index: i32) -> i32;
    pub fn CreateFontW(height: i32, width: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32, strike: u32,
        charset: u32, out: u32, clip: u32, quality: u32, pitch: u32, face: *const u16) -> H;
    pub fn GetTextExtentPoint32W(dc: H, text: *const u16, len: i32, size: *mut POINT) -> i32;
    pub fn SetTextColor(dc: H, color: u32) -> u32;
    pub fn SetBkColor(dc: H, color: u32) -> u32;
    pub fn SetBkMode(dc: H, mode: i32) -> i32;
    pub fn TextOutW(dc: H, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    pub fn GdiFlush() -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub fn SetProcessDPIAware() -> i32;
    pub fn MessageBoxW(hwnd: H, text: *const u16, title: *const u16, kind: u32) -> i32;
    pub fn RegisterClassW(class: *const WNDCLASSW) -> u16;
    pub fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: H, menu: H, instance: H, param: H) -> H;
    pub fn DefWindowProcW(hwnd: H, message: u32, wparam: usize, lparam: isize) -> isize;
    pub fn DestroyWindow(hwnd: H) -> i32;
    pub fn FindWindowW(class: *const u16, title: *const u16) -> H;
    pub fn GetMessageW(message: *mut MSG, hwnd: H, first: u32, last: u32) -> i32;
    pub fn TranslateMessage(message: *const MSG) -> i32;
    pub fn DispatchMessageW(message: *const MSG) -> isize;
    pub fn PostMessageW(hwnd: H, message: u32, wparam: usize, lparam: isize) -> i32;
    pub fn SendMessageW(hwnd: H, message: u32, wparam: usize, lparam: isize) -> isize;
    pub fn PostQuitMessage(code: i32);
    pub fn RegisterWindowMessageW(name: *const u16) -> u32;
    pub fn ShowWindow(hwnd: H, how: i32) -> i32;
    pub fn SetForegroundWindow(hwnd: H) -> i32;
    pub fn GetForegroundWindow() -> H;
    pub fn GetWindowTextW(hwnd: H, text: *mut u16, max: i32) -> i32;
    pub fn SetWindowTextW(hwnd: H, text: *const u16) -> i32;
    pub fn SetFocus(hwnd: H) -> H;
    pub fn MoveWindow(hwnd: H, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    pub fn SetTimer(hwnd: H, id: usize, ms: u32, callback: H) -> usize;
    pub fn KillTimer(hwnd: H, id: usize) -> i32;
    pub fn InvalidateRect(hwnd: H, rect: *const RECT, erase: i32) -> i32;
    pub fn BeginPaint(hwnd: H, paint: *mut PAINTSTRUCT) -> H;
    pub fn EndPaint(hwnd: H, paint: *const PAINTSTRUCT) -> i32;
    pub fn GetDC(hwnd: H) -> H;
    pub fn ReleaseDC(hwnd: H, dc: H) -> i32;
    pub fn UpdateLayeredWindow(hwnd: H, screen: H, at: *const POINT, size: *const POINT, dc: H, from: *const POINT, key: u32, blend: *const BLENDFUNCTION, flags: u32) -> i32;
    pub fn AdjustWindowRectEx(rect: *mut RECT, style: u32, menu: i32, ex: u32) -> i32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn MonitorFromWindow(hwnd: H, flags: u32) -> H;
    pub fn GetMonitorInfoW(monitor: H, info: *mut MONITORINFO) -> i32;
    pub fn RegisterRawInputDevices(devices: *const RAWINPUTDEVICE, count: u32, size: u32) -> i32;
    pub fn GetRawInputData(input: H, command: u32, data: *mut RAWKEY, size: *mut u32, header: u32) -> u32;
    pub fn RegisterHotKey(hwnd: H, id: i32, modifiers: u32, vk: u32) -> i32;
    pub fn UnregisterHotKey(hwnd: H, id: i32) -> i32;
    pub fn GetKeyState(vk: i32) -> i16;
    pub fn GetAsyncKeyState(vk: i32) -> i16;
    pub fn SendInput(count: u32, inputs: *const KEYINPUT, size: i32) -> u32;
    pub fn OpenClipboard(hwnd: H) -> i32;
    pub fn CloseClipboard() -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn CountClipboardFormats() -> i32;
    pub fn GetClipboardData(format: u32) -> H;
    pub fn SetClipboardData(format: u32, data: H) -> H;
    pub fn GetClipboardSequenceNumber() -> u32;
    pub fn RegisterClipboardFormatW(name: *const u16) -> u32;
    pub fn SetCapture(hwnd: H) -> H;
    pub fn ReleaseCapture() -> i32;
    pub fn SetCursor(cursor: H) -> H;
    pub fn SetWindowPos(hwnd: H, after: H, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    pub fn MonitorFromPoint(point: POINT, flags: u32) -> H;
    pub fn GetCursorPos(point: *mut POINT) -> i32;
    pub fn LoadCursorW(instance: H, name: usize) -> H;
    pub fn CreatePopupMenu() -> H;
    pub fn AppendMenuW(menu: H, flags: u32, id: usize, text: *const u16) -> i32;
    pub fn TrackPopupMenu(menu: H, flags: u32, x: i32, y: i32, reserved: i32, hwnd: H, rect: H) -> i32;
    pub fn DestroyMenu(menu: H) -> i32;
    pub fn DestroyIcon(icon: H) -> i32;
    pub fn CreateIconIndirect(info: *const ICONINFO) -> H;
}

#[link(name = "shell32")]
unsafe extern "system" {
    pub fn Shell_NotifyIconW(message: u32, data: *const NOTIFYICONDATAW) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GetUserDefaultUILanguage() -> u16;
    pub fn GetModuleHandleW(name: *const u16) -> H;
    pub fn LoadLibraryW(name: *const u16) -> H;
    pub fn GetProcAddress(module: H, name: *const u8) -> H;
    pub fn GlobalAlloc(flags: u32, bytes: usize) -> H;
    pub fn GlobalLock(memory: H) -> H;
    pub fn GlobalUnlock(memory: H) -> i32;
    pub fn GlobalSize(memory: H) -> usize;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    pub fn RegGetValueW(root: H, key: *const u16, name: *const u16, flags: u32, kind: H, data: H, size: H) -> i32;
    pub fn RegSetKeyValueW(root: H, key: *const u16, name: *const u16, kind: u32, data: *const u16, bytes: u32) -> i32;
    pub fn RegDeleteKeyW(root: H, key: *const u16) -> i32;
    pub fn RegDeleteKeyValueW(root: H, key: *const u16, name: *const u16) -> i32;
}

#[link(name = "winmm")]
unsafe extern "system" {
    pub fn waveInGetNumDevs() -> u32;
    pub fn waveInGetDevCapsW(device: usize, caps: *mut WAVEINCAPSW, size: u32) -> u32;
    pub fn waveInOpen(wave: *mut H, device: u32, format: *const WAVEFORMATEX, callback: usize, instance: usize, flags: u32) -> u32;
    pub fn waveInPrepareHeader(wave: H, header: *mut WAVEHDR, size: u32) -> u32;
    pub fn waveInUnprepareHeader(wave: H, header: *mut WAVEHDR, size: u32) -> u32;
    pub fn waveInAddBuffer(wave: H, header: *mut WAVEHDR, size: u32) -> u32;
    pub fn waveInStart(wave: H) -> u32;
    pub fn waveInStop(wave: H) -> u32;
    pub fn waveInReset(wave: H) -> u32;
    pub fn waveInClose(wave: H) -> u32;
}

#[link(name = "winhttp")]
unsafe extern "system" {
    pub fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> H;
    pub fn WinHttpConnect(session: H, host: *const u16, port: u16, reserved: u32) -> H;
    pub fn WinHttpOpenRequest(connection: H, verb: *const u16, path: *const u16, version: *const u16, referrer: *const u16, accept: H, flags: u32) -> H;
    pub fn WinHttpSendRequest(request: H, headers: *const u16, headers_len: u32, body: H, body_len: u32, total: u32, context: usize) -> i32;
    pub fn WinHttpReceiveResponse(request: H, reserved: H) -> i32;
    pub fn WinHttpQueryHeaders(request: H, info: u32, name: *const u16, data: *mut u32, size: *mut u32, index: H) -> i32;
    pub fn WinHttpReadData(request: H, data: *mut u8, size: u32, read: *mut u32) -> i32;
    pub fn WinHttpCloseHandle(handle: H) -> i32;
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    pub fn BCryptOpenAlgorithmProvider(algorithm: *mut H, id: *const u16, provider: *const u16, flags: u32) -> i32;
    pub fn BCryptHash(algorithm: H, secret: H, secret_len: u32, data: *const u8, len: u32, out: *mut u8, out_len: u32) -> i32;
}
