//! The microphone: 48 kHz from Windows, kept as 16 kHz mono in memory only.
use crate::ffi::*;
use std::ptr::null_mut;

pub const MIC_DATA: u32 = 0x3c0; // MM_WIM_DATA, sent to the window for every filled buffer
const BLOCK: usize = 960; // 20 ms
const BLOCKS: usize = 8;
const TAPS: usize = 48;
const DONE: u32 = 1;
const HEADER: u32 = size_of::<WAVEHDR>() as u32;

pub fn microphones() -> Vec<String> {
    unsafe {
        (0..waveInGetNumDevs() as usize)
            .map(|i| {
                let mut caps = WAVEINCAPSW::default();
                waveInGetDevCapsW(i, &mut caps, size_of::<WAVEINCAPSW>() as u32);
                narrow(&caps.name)
            })
            .collect()
    }
}

pub struct Recorder {
    wave: H,
    headers: Vec<Box<WAVEHDR>>,
    _data: Vec<Vec<i16>>,
    next: usize,
    filter: [f32; TAPS],
    recent: Vec<f32>,
    pub pcm: Vec<i16>,
    /// Loudness of the last block, 0..1.
    pub level: f32,
}

impl Recorder {
    /// Opens the microphone called `name`, or the Windows default when it is empty or gone.
    pub fn open(hwnd: H, name: &str) -> Option<Recorder> {
        const CALLBACK_WINDOW: u32 = 0x10000;
        let device = microphones().iter().position(|m| !name.is_empty() && m == name).map_or(u32::MAX, |i| i as u32);
        let format = WAVEFORMATEX { tag: 1, channels: 1, rate: 48000, bytes_per_second: 96000, block: 2, bits: 16, extra: 0 };
        let mut wave = null_mut();
        if unsafe { waveInOpen(&mut wave, device, &format, hwnd as usize, 0, CALLBACK_WINDOW) } != 0 {
            return None;
        }
        let mut data = vec![vec![0i16; BLOCK]; BLOCKS];
        let mut headers: Vec<Box<WAVEHDR>> = data
            .iter_mut()
            .map(|d| Box::new(WAVEHDR { data: d.as_mut_ptr(), length: BLOCK as u32 * 2, recorded: 0, user: 0, flags: 0, loops: 0, next: null_mut(), reserved: 0 }))
            .collect();
        for header in &mut headers {
            unsafe {
                waveInPrepareHeader(wave, &mut **header, HEADER);
                waveInAddBuffer(wave, &mut **header, HEADER);
            }
        }
        // low-pass at 7.4 kHz before keeping every third sample
        let mut filter = [0.0; TAPS];
        for (i, f) in filter.iter_mut().enumerate() {
            let x = i as f32 - (TAPS as f32 - 1.0) / 2.0;
            let angle = std::f32::consts::PI * x * 2.0 * 7400.0 / 48000.0;
            let hann = 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / TAPS as f32).cos();
            *f = angle.sin() / angle * hann;
        }
        let sum: f32 = filter.iter().sum();
        filter.iter_mut().for_each(|f| *f /= sum);
        let recorder = Recorder { wave, headers, _data: data, next: 0, filter, recent: vec![0.0; TAPS - 3], pcm: Vec::new(), level: 0.0 };
        if unsafe { waveInStart(wave) } != 0 {
            return None;
        }
        Some(recorder)
    }

    pub fn is(&self, wave: usize) -> bool {
        self.wave as usize == wave
    }

    /// Takes the filled buffers in order and, while `running`, gives them back to be filled again.
    pub fn collect(&mut self, running: bool) {
        for _ in 0..BLOCKS {
            let header = &mut *self.headers[self.next];
            // Windows fills these behind the compiler's back
            if unsafe { std::ptr::read_volatile(&header.flags) } & DONE == 0 {
                break;
            }
            let block = unsafe { std::slice::from_raw_parts(header.data, header.recorded as usize / 2) };
            self.recent.extend(block.iter().map(|&v| v as f32));
            if !block.is_empty() {
                let power = block.iter().map(|&v| (v as f32 / 32768.0).powi(2)).sum::<f32>() / block.len() as f32;
                self.level = ((10.0 * power.max(1e-9).log10() + 52.0) / 38.0).clamp(0.0, 1.0);
            }
            header.flags &= !DONE;
            header.recorded = 0;
            if running {
                unsafe { waveInAddBuffer(self.wave, header, HEADER) };
            }
            self.next = (self.next + 1) % BLOCKS;
        }
        let mut at = 0;
        while at + TAPS <= self.recent.len() {
            let v: f32 = self.recent[at..at + TAPS].iter().zip(&self.filter).map(|(a, b)| a * b).sum();
            self.pcm.push(v.round().clamp(-32768.0, 32767.0) as i16);
            at += 3;
        }
        self.recent.drain(..at);
    }

    /// Stops and returns everything heard.
    pub fn finish(mut self) -> Vec<i16> {
        unsafe { waveInStop(self.wave) };
        self.collect(false);
        std::mem::take(&mut self.pcm)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        unsafe {
            waveInReset(self.wave);
            for header in &mut self.headers {
                waveInUnprepareHeader(self.wave, &mut **header, HEADER);
            }
            waveInClose(self.wave);
        }
    }
}
