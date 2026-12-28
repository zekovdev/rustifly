//! Compiled next to copies of the unmodified production modules by measure.py.
#![allow(dead_code)]
extern crate self as librespot_playback;
pub const SAMPLE_RATE: u32 = 44_100;
pub const NUM_CHANNELS: u8 = 2;
mod eq;
mod limiter;
mod normal;
mod resample;

use std::hint::black_box;
use std::io::{self, Read, Write};
use std::time::Instant;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mode = args[1].as_str();
    let rate = args[2].parse::<u32>().unwrap();
    let to = args[3].parse::<u32>().unwrap();
    let preset = args[4].parse::<usize>().unwrap();
    let shared = eq::shared();
    if preset > 0 {
        let mut settings = shared.lock().unwrap();
        settings.on = true;
        settings.headroom = mode.starts_with("perf");
        settings.bands_db = eq::PRESETS[preset].bands_db;
    }
    let mut eq = eq::Processor::at_rate(shared, rate);
    eq.process(&mut []);
    let mut lim = limiter::Limiter::new(rate as f64);
    let mut src = resample::Resampler::new(rate, to, 2);
    if mode.starts_with("perf") {
        // A 256-frame stereo packet, a stereo EQ, linked limiter and rate conversion.
        let mut data = [0.0; 512];
        for (i, x) in data.iter_mut().enumerate() {
            *x = 0.21 * (i as f64 * 0.073).sin() + 0.08 * (i as f64 * 0.439).cos();
        }
        if mode == "perf-hot" {
            data.iter_mut().for_each(|s| *s *= 4.0);
        }
        let mut buf = Vec::with_capacity(4096);
        let mut timings = Vec::with_capacity(12000);
        for i in 0..12500 {
            let begin = Instant::now();
            let mut x = black_box(data);
            eq.apply(&mut x);
            lim.process(&mut x, 1.);
            let pcm = x.map(|v| v as f32);
            if let Some(s) = &mut src {
                buf.clear();
                s.process_into(&pcm, &mut buf);
                black_box(&buf);
            } else {
                black_box(pcm);
            }
            let ns = begin.elapsed().as_nanos();
            if i >= 500 {
                timings.push(ns);
            }
        }
        let mut out = io::BufWriter::new(io::stdout().lock());
        for v in timings {
            writeln!(out, "{v}").unwrap();
        }
        out.flush().unwrap();
        let _ = io::stdin().read(&mut [0u8]);
        return;
    }
    let mut bytes = Vec::new();
    io::stdin().read_to_end(&mut bytes).unwrap();
    assert!(bytes.len().is_multiple_of(16));
    let mut x: Vec<_> = bytes
        .chunks_exact(8)
        .map(|p| f64::from_le_bytes(p.try_into().unwrap()))
        .collect();
    if mode == "normalized" {
        normal::upstream(&mut x, args[5].parse().unwrap());
    }
    for block in x.chunks_mut(512) {
        eq.apply(block);
        if mode == "chain" || mode == "normalized" {
            lim.process(block, 1.);
        }
    }
    if mode != "eq" {
        let mut pcm: Vec<_> = x.iter().map(|&v| v as f32).collect();
        if let Some(s) = &mut src {
            let mut output = Vec::new();
            s.process_into(&pcm, &mut output);
            pcm = output;
        }
        x = pcm.into_iter().map(f64::from).collect();
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    for v in x {
        out.write_all(&v.to_le_bytes()).unwrap();
    }
}
