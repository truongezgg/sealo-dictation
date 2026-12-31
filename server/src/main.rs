//! tinyasr-server PORT MODEL.tzf VAD.onnx LANG [IDLE_MINUTES [HINT]]
//! OpenAI-style speech to text on 127.0.0.1: POST /v1/audio/transcriptions with a mono 16-bit WAV as "file".
//! The model is loaded by the first clip, or before it by POST /v1/warm, and dropped after IDLE_MINUTES (10) without one.
//! POST /v1/live takes raw 16 kHz mono 16-bit samples as they are spoken and answers with a line of the text so far on every change.
//! dictionary.txt next to the exe corrects the text; HINT (0: off) is how hard its right words pull the recognizer.
#![windows_subsystem = "windows"] // no console window

mod dictionary;
#[path = "../../shared/pattern.rs"]
mod pattern;

use dictionary::Dictionary;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const RATE: f64 = 16000.0;
const THREADS: usize = 4;
const LOBES: f64 = 12.0;
const MAX_BODY: usize = 200 << 20;

type Result<T> = std::result::Result<T, String>;
type Loaded = Option<(Arc<tinyasr::Models>, Instant)>;

struct Recognizer {
    model: String,
    vad: String,
    lang: String,
    hint: f32,
    loaded: Mutex<Loaded>,
}

impl Recognizer {
    /// A clip that panicked leaves the lock poisoned; the model itself is read-only, so it stays usable.
    fn lock(&self) -> MutexGuard<'_, Loaded> {
        self.loaded.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The model, loaded now if it is not.
    fn ready(&self) -> Result<Arc<tinyasr::Models>> {
        let mut loaded = self.lock();
        if loaded.is_none() {
            let mut models = tinyasr::Models::load_file(&self.model, &self.vad)?;
            models.set_threads(THREADS);
            *loaded = Some((Arc::new(models), Instant::now()));
        }
        let (models, used) = loaded.as_mut().unwrap();
        *used = Instant::now();
        Ok(models.clone())
    }

    fn transcribe(&self, pcm: &[f32]) -> Result<String> {
        let dictionary = Dictionary::load();
        let models = self.ready()?;
        let mut clip = tinyasr::Transcription::new(&models, &self.lang, tinyasr::DEFAULT_BEAM)?;
        if self.hint > 0.0 {
            clip.set_context_phrases(&dictionary.hints(), self.hint);
        }
        clip.push(pcm);
        clip.finish();
        let words: Vec<String> = clip.flatten().map(|w| w.text).collect();
        self.ready()?; // the idle time starts now
        Ok(dictionary.fix(&words.join(" ")))
    }

    /// The text so far, one line for every change, while the samples still come in.
    fn live(&self, input: &mut impl Read, out: &mut impl Write) -> std::io::Result<()> {
        let dictionary = Dictionary::load();
        let models = self.ready().map_err(std::io::Error::other)?;
        let start = Instant::now();
        let options = tinyasr::Options { clock: Some(Box::new(move || start.elapsed().as_secs_f64())), ..Default::default() };
        let mut session = tinyasr::Session::new(&models, &self.lang, options).map_err(std::io::Error::other)?;
        if self.hint > 0.0 {
            session.set_context_phrases(&dictionary.hints(), self.hint);
        }
        let join = |words: &[tinyasr::Word]| words.iter().flat_map(|w| [w.text.trim(), " "]).collect::<String>();
        let (mut settled, mut open, mut shown) = (String::new(), String::new(), String::new());
        let (mut bytes, mut have) = (vec![0u8; 32000], 0);
        loop {
            let n = input.read(&mut bytes[have..])?;
            if n == 0 {
                return Ok(());
            }
            have += n;
            let pcm: Vec<f32> = bytes[..have].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
            bytes.copy_within(have / 2 * 2..have, 0);
            have %= 2;
            for event in session.push(&pcm) {
                match event {
                    tinyasr::Event::Commit(words) => {
                        settled += &join(&words);
                        open.clear();
                    }
                    tinyasr::Event::Partial { open: words, tail } => open = join(&words) + &join(&tail),
                    _ => {}
                }
            }
            let text = dictionary.fix(&(settled.clone() + &open)).replace('\n', " "); // one line each
            if text != shown {
                out.write_all((text.clone() + "\n").as_bytes())?;
                shown = text;
            }
        }
    }

    fn drop_when_idle(&self, idle: Duration) {
        loop {
            std::thread::sleep(Duration::from_secs(15).min(idle));
            let mut loaded = self.lock();
            if loaded.as_ref().is_some_and(|(_, used)| used.elapsed() >= idle) {
                *loaded = None;
                println!("model dropped");
            }
        }
    }
}

fn find(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?.windows(what.len()).position(|w| w == what).map(|i| i + from)
}

/// The content of the multipart field "file".
fn file_field<'a>(body: &'a [u8], content_type: &str) -> Result<&'a [u8]> {
    let boundary = content_type.split("boundary=").nth(1).ok_or("not a multipart form")?;
    let mark = format!("--{}", boundary.split(';').next().unwrap().trim().trim_matches('"')).into_bytes();
    let mut at = find(body, &mark, 0).ok_or("empty form")? + mark.len();
    while let Some(head_end) = find(body, b"\r\n\r\n", at) {
        let start = head_end + 4;
        let end = find(body, &mark, start).ok_or("form cut short")?;
        if String::from_utf8_lossy(&body[at..head_end]).contains("name=\"file\"") {
            return Ok(&body[start..(end - 2).max(start)]);
        }
        at = end + mark.len();
    }
    Err("no field \"file\"".into())
}

/// Mono 16-bit WAV of any rate as mono 16 kHz samples in [-1, 1].
fn wav_to_pcm(wav: &[u8]) -> Result<Vec<f32>> {
    if wav.len() < 12 || &wav[..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let u16_at = |i: usize| u16::from_le_bytes([wav[i], wav[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([wav[i], wav[i + 1], wav[i + 2], wav[i + 3]]);
    let (mut at, mut rate) = (12, 0);
    while at + 8 <= wav.len() {
        let (size, body) = (u32_at(at + 4) as usize, at + 8);
        match &wav[at..at + 4] {
            b"fmt " if body + 16 <= wav.len() => {
                if (u16_at(body), u16_at(body + 2), u16_at(body + 14)) != (1, 1, 16) {
                    return Err("expected mono 16-bit PCM".into());
                }
                rate = u32_at(body + 4);
            }
            b"data" => {
                if !(8000..=192000).contains(&rate) {
                    return Err("bad sample rate".into());
                }
                let data = &wav[body..(body + size).min(wav.len())];
                let samples: Vec<f32> =
                    data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
                return Ok(resample(&samples, rate as f64));
            }
            _ => {}
        }
        at = body + size + (size & 1);
    }
    Err("WAV without audio".into())
}

/// Windowed-sinc resampling; the low-pass keeps what is above 8 kHz from folding back into speech.
fn resample(input: &[f32], rate: f64) -> Vec<f32> {
    if rate == RATE {
        return input.to_vec();
    }
    let step = rate / RATE;
    let cutoff = (1.0 / step).min(1.0);
    let reach = LOBES / cutoff;
    (0..(input.len() as f64 / step) as usize)
        .map(|n| {
            let center = n as f64 * step;
            let first = (center - reach).ceil().max(0.0) as usize;
            let last = ((center + reach) as usize).min(input.len() - 1);
            let (mut sum, mut weight) = (0.0, 0.0);
            for i in first..=last {
                let x = (i as f64 - center) * cutoff;
                let angle = std::f64::consts::PI * x;
                let sinc = if x == 0.0 { 1.0 } else { angle.sin() / angle };
                let w = sinc * (0.5 + 0.5 * (angle / LOBES).cos());
                sum += input[i] as f64 * w;
                weight += w;
            }
            (sum / weight) as f32
        })
        .collect()
}

fn json(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

fn error_json(message: &str) -> String {
    format!("{{\"error\":{{\"message\":{}}}}}", json(message))
}

/// The request body: `length` bytes, or chunks when there is no length.
fn read_body(reader: &mut impl BufRead, length: Option<usize>) -> std::io::Result<Vec<u8>> {
    let too_big = || std::io::Error::other("body too large");
    let mut body = Vec::new();
    if let Some(length) = length {
        if length > MAX_BODY {
            return Err(too_big());
        }
        body.resize(length, 0);
        reader.read_exact(&mut body)?;
        return Ok(body);
    }
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let size = usize::from_str_radix(line.trim(), 16).map_err(std::io::Error::other)?;
        if size > MAX_BODY - body.len() {
            return Err(too_big());
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader.read_exact(&mut body[start..])?;
        reader.read_exact(&mut [0; 2])?;
        if size == 0 {
            return Ok(body);
        }
    }
}

fn serve(mut stream: TcpStream, recognizer: &Recognizer) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(stream.try_clone()?.take(MAX_BODY as u64 + (1 << 20)));
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let (mut length, mut chunked, mut kind, mut from_page, mut wait) = (0, false, String::new(), false, false);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        let Some((name, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().unwrap_or(0),
            "transfer-encoding" => chunked = value.eq_ignore_ascii_case("chunked"),
            "content-type" => kind = value.to_string(),
            "origin" => from_page = true,
            "expect" => wait = true,
            _ => {}
        }
    }
    let path = request.split(' ').nth(1).unwrap_or("");
    if !from_page && request.starts_with("POST ") && path == "/v1/live" {
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nConnection: close\r\n\r\n")?;
        return recognizer.live(&mut reader, &mut stream);
    }
    let (status, body) = if from_page {
        ("403 Forbidden", error_json("not allowed")) // a web page, not a program on this PC
    } else if request.starts_with("POST ") && path == "/v1/warm" {
        match recognizer.ready() {
            Ok(_) => ("200 OK", "{}".to_string()),
            Err(error) => ("500 Internal Server Error", error_json(&error)),
        }
    } else if !request.starts_with("POST ") || !path.ends_with("/audio/transcriptions") {
        ("404 Not Found", error_json("unknown path"))
    } else {
        if wait {
            stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }
        let form = read_body(&mut reader, (!chunked).then_some(length))?;
        let started = Instant::now();
        let heard = file_field(&form, &kind).and_then(wav_to_pcm).and_then(|pcm| Ok((recognizer.transcribe(&pcm)?, pcm.len())));
        match heard {
            Ok((text, samples)) => {
                let (seconds, took) = (samples as f64 / RATE, started.elapsed().as_millis());
                println!("heard {seconds:.1}s in {took} ms, {} chars", text.chars().count());
                ("200 OK", format!("{{\"text\":{}}}", json(&text)))
            }
            Err(error) => {
                println!("failed: {error}");
                ("500 Internal Server Error", error_json(&error))
            }
        }
    };
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all((head + &body).as_bytes())
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let port: u16 = a[0].parse().expect("port");
    let idle = Duration::from_secs_f64(a.get(4).map_or(10.0, |m| m.parse().expect("idle minutes")) * 60.0);
    let hint = a.get(5).map_or(0.0, |h| h.parse().expect("hint"));
    let recognizer =
        Arc::new(Recognizer { model: a[1].clone(), vad: a[2].clone(), lang: a[3].clone(), hint, loaded: Mutex::new(None) });
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("listen");
    println!("listening on 127.0.0.1:{port}");
    let watcher = recognizer.clone();
    std::thread::spawn(move || watcher.drop_when_idle(idle));
    for stream in listener.incoming().flatten() {
        let recognizer = recognizer.clone();
        std::thread::spawn(move || {
            if let Err(error) = serve(stream, &recognizer) {
                println!("request failed: {error}");
            }
        });
    }
}
