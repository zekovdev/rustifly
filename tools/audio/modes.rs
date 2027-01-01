//! Offline stereo f64 PCM in and out, one mode per invocation.
#![allow(dead_code)]
extern crate self as librespot_playback;
pub const SAMPLE_RATE: u32 = 44_100;
pub const NUM_CHANNELS: u8 = 2;
mod eq;
mod limiter;

use eq::engine::Mode;
use std::io::{self, Read, Write};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let rate = args[1].parse::<u32>().unwrap();
    assert!((32000..=192000).contains(&rate));
    let shared = eq::shared();
    {
        let mut settings = shared.lock().unwrap();
        settings.engine.mode = match args[2].as_str() {
            "pure" => Mode::Pure,
            "studio" => Mode::Studio,
            "immersive" => Mode::Immersive,
            _ => panic!("Unknown mode"),
        };
        let preset = args[3].parse::<usize>().unwrap();
        if preset != 0 {
            settings.on = true;
            settings.headroom = true;
            settings.bands_db = eq::PRESETS[preset].bands_db;
        }
    }
    let mut dsp = eq::Processor::at_rate(shared, rate);
    let mut guard = limiter::Limiter::new(f64::from(rate));
    let mut bytes = Vec::new();
    io::stdin().read_to_end(&mut bytes).unwrap();
    assert!(bytes.len().is_multiple_of(16));
    let mut data: Vec<f64> = bytes
        .chunks_exact(8)
        .map(|p| f64::from_le_bytes(p.try_into().unwrap()))
        .collect();
    let delay = 2 * (f64::from(rate) * 0.008).round() as usize;
    data.resize(data.len() + delay, 0.);
    for block in data.chunks_mut(960) {
        dsp.process(block);
        guard.set_pure(dsp.pure());
        guard.process(block, 1.);
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    for x in &data[delay..] {
        out.write_all(&x.to_le_bytes()).unwrap();
    }
    out.flush().unwrap();
}
