//! The recognizer behind the app: tinyasr-server on this PC (other programs may use it too), and the download of its model.
use crate::ffi::*;
use crate::words::t;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::mpsc::Receiver;
use std::time::Duration;

const PORT: u16 = 7946;
/// The server, when it was this app that started it.
static STARTED: Mutex<Option<Child>> = Mutex::new(None);

/// Ends the server this app started; one that somebody else started stays.
pub fn stop() {
    if let Some(mut server) = STARTED.lock().unwrap().take() {
        let _ = server.kill();
        let _ = server.wait();
    }
}

/// A recognizer the app can fetch. Another one is another entry here.
pub struct Model {
    pub lang: &'static str,
    pub megabytes: u32,
    /// Unpacked name, packed bytes, SHA-256 of the packed file. The first is the recognizer, the second Silero VAD.
    files: [(&'static str, usize, &'static str); 2],
}

/// Telegram's own upload, pinned to one revision.
const SOURCE: &str = "/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/";
pub const VIETNAMESE: Model = Model {
    lang: "vi",
    megabytes: 39,
    files: [
        ("vi.tzf", 36794068, "57435cb0ccc03aabd571b15fe550dcb5474f7abc75d4e7f541aaa7d5cf6d25fe"),
        ("silero_vad.onnx", 1936861, "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13"),
    ],
};

/// A file next to the exe: everything the app keeps lives there.
pub fn beside(name: &str) -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(name)
}

impl Model {
    fn path(&self, i: usize) -> PathBuf {
        beside("models").join(self.files[i].0)
    }

    pub fn ready(&self) -> bool {
        (0..2).all(|i| self.path(i).exists())
    }

    /// Takes the files off the disk; `download` brings them back. What the server has in memory goes when it is idle.
    pub fn delete(&self) -> Result<(), String> {
        for i in 0..2 {
            if self.path(i).exists() {
                std::fs::remove_file(self.path(i)).map_err(|e| format!("{}: {e}", t("Không xóa được", "Cannot delete the model")))?;
            }
        }
        Ok(())
    }

    /// Fetches what is missing; `progress` gets 0..1.
    pub fn download(&self, progress: impl Fn(f32)) -> Result<(), String> {
        std::fs::create_dir_all(beside("models")).map_err(|e| format!("{}: {e}", t("Không tạo được thư mục", "Cannot make the folder")))?;
        let total: usize = self.files.iter().map(|f| f.1).sum();
        let mut before = 0;
        for (i, (name, size, hash)) in self.files.iter().enumerate() {
            if !self.path(i).exists() {
                let packed = fetch(&format!("{SOURCE}{name}.gz"), *size, |n| progress((before + n) as f32 / total as f32))?;
                if sha256(&packed) != *hash {
                    return Err(t("Tệp tải về không khớp mã kiểm tra", "The download does not match its checksum").into());
                }
                let part = self.path(i).with_extension("part");
                let data = gunzip(&packed).ok_or(t("Tệp tải về bị hỏng", "The download is damaged"))?;
                std::fs::write(&part, data).and_then(|_| std::fs::rename(&part, self.path(i))).map_err(|e| format!("{}: {e}", t("Không ghi được tệp", "Cannot write the file")))?;
            }
            before += size;
        }
        Ok(())
    }
}

fn connect() -> Option<TcpStream> {
    TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, PORT)), Duration::from_millis(600)).ok()
}

/// A connection to the server, started first when nobody has.
fn server() -> Result<TcpStream, String> {
    if let Some(stream) = connect() {
        return Ok(stream);
    }
    const NO_WINDOW: u32 = 0x0800_0000;
    let child = Command::new(beside("tinyasr-server.exe"))
        .arg(PORT.to_string())
        .args([VIETNAMESE.path(0), VIETNAMESE.path(1)])
        .args([VIETNAMESE.lang, "10", "1.5"])
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|_| t("Thiếu tinyasr-server.exe", "tinyasr-server.exe is missing"))?;
    *STARTED.lock().unwrap() = Some(child);
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(150));
        if let Some(stream) = connect() {
            return Ok(stream);
        }
    }
    Err(t("Bộ nghe không khởi động được", "The speech model did not start").into())
}

fn post(path: &str, kind: &str, body: &[&[u8]]) -> Result<String, String> {
    let mut stream = server()?;
    let mut exchange = || -> std::io::Result<String> {
        stream.set_read_timeout(Some(Duration::from_secs(120)))?;
        let length: usize = body.iter().map(|b| b.len()).sum();
        write!(stream, "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n\r\n")?;
        for part in body {
            stream.write_all(part)?;
        }
        let mut reply = String::new();
        stream.read_to_string(&mut reply)?;
        Ok(reply)
    };
    let reply = exchange().map_err(|_| t("Bộ nghe không trả lời", "The speech model does not answer"))?;
    if reply.starts_with("HTTP/1.1 200") { Ok(reply) } else { Err(t("Bộ nghe báo lỗi", "The speech model reports an error").into()) }
}

/// Sends blocks of 16 kHz samples as they are spoken, until the sender is gone; `show` gets the text so far.
pub fn live(blocks: Receiver<Vec<i16>>, show: impl Fn(String) + Send + 'static) {
    let Ok(mut stream) = server() else { return };
    let Ok(answers) = stream.try_clone() else { return };
    if stream.write_all(b"POST /v1/live HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: audio/l16\r\n\r\n").is_err() {
        return;
    }
    std::thread::spawn(move || {
        let mut lines = BufReader::new(answers).lines().map_while(Result::ok);
        if lines.next().is_some_and(|status| status.contains(" 200 ")) {
            lines.skip_while(|l| !l.is_empty()).skip(1).for_each(show);
        }
    });
    for block in blocks {
        let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        if stream.write_all(&bytes).is_err() {
            return;
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

/// Loads the model while the user is still speaking.
pub fn warm() {
    let _ = post("/v1/warm", "text/plain", &[]);
}

/// Text of 16 kHz mono samples.
pub fn transcribe(pcm: &[i16]) -> Result<String, String> {
    let bytes: Vec<u8> = pcm.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut head = b"--sealo\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.wav\"\r\n\r\nRIFF".to_vec();
    head.extend((36 + bytes.len() as u32).to_le_bytes());
    head.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    head.extend(16000u32.to_le_bytes());
    head.extend(32000u32.to_le_bytes());
    head.extend(b"\x02\0\x10\0data");
    head.extend((bytes.len() as u32).to_le_bytes());
    let reply = post("/v1/audio/transcriptions", "multipart/form-data; boundary=sealo", &[&head, &bytes, b"\r\n--sealo--\r\n"])?;
    let mut rest = reply.split_once("{\"text\":\"").ok_or(t("Bộ nghe trả lời lạ", "The speech model gave a strange answer"))?.1.chars();
    let mut text = String::new();
    while let Some(c) = rest.next() {
        match c {
            '"' => break,
            '\\' => match rest.next() {
                Some('u') => {
                    let code: String = rest.by_ref().take(4).collect();
                    text.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                }
                Some(c) => text.push(c),
                None => break,
            },
            c => text.push(c),
        }
    }
    Ok(text)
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

fn fetch(path: &str, size: usize, progress: impl Fn(usize)) -> Result<Vec<u8>, String> {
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

fn sha256(data: &[u8]) -> String {
    let (mut algorithm, mut out) = (null_mut(), [0u8; 32]);
    unsafe {
        BCryptOpenAlgorithmProvider(&mut algorithm, wide("SHA256").as_ptr(), null(), 0);
        BCryptHash(algorithm, null_mut(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32);
    }
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// Unpacks a .gz whose name field may be there; its hash was checked already, so the CRC is not.
fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    if data.get(..3)? != [0x1f, 0x8b, 8] {
        return None;
    }
    let mut at = 10;
    if data[3] & 4 != 0 {
        at += 2 + u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]) as usize;
    }
    for flag in [8, 16] {
        if data[3] & flag != 0 {
            at += data.get(at..)?.iter().position(|&b| b == 0)? + 1;
        }
    }
    if data[3] & 2 != 0 {
        at += 2;
    }
    let size = u32::from_le_bytes(data[data.len() - 4..].try_into().ok()?) as usize;
    let out = Inflate { data, at, bits: 0, count: 0, out: Vec::with_capacity(size) }.run()?;
    (out.len() == size).then_some(out)
}

struct Inflate<'a> {
    data: &'a [u8],
    at: usize,
    bits: u32,
    count: u32,
    out: Vec<u8>,
}

/// Canonical Huffman codes: how many of each length, and the symbols in order.
struct Codes([u16; 16], Vec<u16>);

impl Codes {
    fn new(lengths: &[u8]) -> Codes {
        let mut counts = [0u16; 16];
        lengths.iter().for_each(|&l| counts[l as usize] += 1);
        counts[0] = 0;
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&s| lengths[s as usize] > 0).collect();
        symbols.sort_by_key(|&s| lengths[s as usize]);
        Codes(counts, symbols)
    }
}

impl Inflate<'_> {
    fn take(&mut self, n: u32) -> Option<u32> {
        while self.count < n {
            self.bits |= (*self.data.get(self.at)? as u32) << self.count;
            self.at += 1;
            self.count += 8;
        }
        let v = self.bits & ((1 << n) - 1);
        self.bits >>= n;
        self.count -= n;
        Some(v)
    }

    fn symbol(&mut self, codes: &Codes) -> Option<usize> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for length in 1..16 {
            code |= self.take(1)? as i32;
            let count = codes.0[length] as i32;
            if code - count < first {
                return codes.1.get((index + code - first) as usize).map(|&s| s as usize);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }

    fn run(mut self) -> Option<Vec<u8>> {
        loop {
            let last = self.take(1)? == 1;
            match self.take(2)? {
                0 => {
                    (self.bits, self.count) = (0, 0);
                    let n = u16::from_le_bytes([*self.data.get(self.at)?, *self.data.get(self.at + 1)?]) as usize;
                    self.out.extend(self.data.get(self.at + 4..self.at + 4 + n)?);
                    self.at += 4 + n;
                }
                1 => {
                    let mut lengths = [8u8; 288];
                    lengths[144..256].fill(9);
                    lengths[256..280].fill(7);
                    self.block(&Codes::new(&lengths), &Codes::new(&[5; 30]))?;
                }
                2 => {
                    let (literals, distances, n) = (self.take(5)? as usize + 257, self.take(5)? as usize + 1, self.take(4)? as usize + 4);
                    let mut lengths = [0u8; 320];
                    for &i in &[16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15][..n] {
                        lengths[i] = self.take(3)? as u8;
                    }
                    let codes = Codes::new(&lengths[..19]);
                    lengths.fill(0);
                    let mut i = 0;
                    while i < literals + distances {
                        let (value, times) = match self.symbol(&codes)? {
                            16 => (lengths[i.checked_sub(1)?], 3 + self.take(2)? as usize),
                            17 => (0, 3 + self.take(3)? as usize),
                            18 => (0, 11 + self.take(7)? as usize),
                            v => (v as u8, 1),
                        };
                        lengths.get_mut(i..i + times)?.fill(value);
                        i += times;
                    }
                    self.block(&Codes::new(&lengths[..literals]), &Codes::new(&lengths[literals..literals + distances]))?;
                }
                _ => return None,
            }
            if last {
                return Some(self.out);
            }
        }
    }

    fn block(&mut self, literals: &Codes, distances: &Codes) -> Option<()> {
        const LENGTH: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
        const LENGTH_BITS: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
        loop {
            match self.symbol(literals)? {
                byte @ 0..256 => self.out.push(byte as u8),
                256 => return Some(()),
                s => {
                    let length = *LENGTH.get(s - 257)? as usize + self.take(LENGTH_BITS[s - 257] as u32)? as usize;
                    let d = self.symbol(distances)?;
                    let extra = (d as u32 / 2).saturating_sub(1);
                    let base = if d < 4 { d + 1 } else { ((2 + (d & 1)) << extra) + 1 };
                    let from = self.out.len().checked_sub(base + self.take(extra)? as usize)?;
                    for i in from..from + length {
                        self.out.push(self.out[i]);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn unpacks_gzip() {
        #[rustfmt::skip]
        let packed = [
            31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 115, 204, 201, 215, 81, 200, 125, 184, 123, 102, 137, 66, 70, 98, 166, 66,
            82, 162, 66, 210, 195, 221, 19, 243, 244, 20, 28, 135, 137, 132, 223, 225, 205, 153, 10, 71, 38, 102, 234, 40, 148, 28,
            222, 146, 169, 144, 151, 158, 145, 10, 228, 30, 94, 84, 169, 56, 4, 164, 18, 147, 82, 179, 10, 171, 178, 43, 114, 83,
            202, 139, 242, 243, 242, 139, 202, 83, 114, 43, 178, 171, 10, 179, 82, 147, 70, 101, 208, 101, 0, 79, 238, 98, 83, 202,
            2, 0, 0,
        ];
        let text = String::from_utf8(super::gunzip(&packed).unwrap()).unwrap();
        assert!(text.starts_with("Alo, một hai ba bốn. Alo,") && text.contains("Nói đi, tôi nghe đây! abej"));
        assert_eq!(super::gunzip(b"not a gzip file at all"), None);
    }

    #[test]
    fn hashes() {
        assert_eq!(super::sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    /// `cargo test -- --ignored`: fetches the real model (39 MB) next to the test's exe.
    #[test]
    #[ignore]
    fn downloads_the_model() {
        let _ = std::fs::remove_dir_all(super::beside("models"));
        let last = std::cell::Cell::new(0.0);
        super::VIETNAMESE.download(|done| last.set(done)).unwrap();
        assert!(super::VIETNAMESE.ready() && last.get() == 1.0);
        let model = std::fs::read(super::beside("models/vi.tzf")).unwrap();
        assert_eq!(super::sha256(&model), "6c4f2ad58ad6444bae8c636c98d0ed6ef8305f266bac5769d948dcb366ade31f");
        super::VIETNAMESE.delete().unwrap();
        assert!(!super::VIETNAMESE.ready());
    }
}
