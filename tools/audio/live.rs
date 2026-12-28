//! Windows timing probe. Does DSP in an actual WASAPI callback, then
//! mutes the frames before handing them to the designated virtual cable.
#![allow(dead_code)]
extern crate self as librespot_playback;
pub const SAMPLE_RATE: u32 = 44_100;
pub const NUM_CHANNELS: u8 = 2;
mod eq;
mod limiter;
mod resample;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

fn main() {
    let host = cpal::default_host();
    let device = host
        .output_devices()
        .unwrap()
        .find(|d| {
            d.description()
                .is_ok_and(|desc| desc.name() == "CABLE Input (VB-Audio Virtual Cable)")
        })
        .expect("dedicated VB-Audio endpoint unavailable");
    let config = device.default_output_config().unwrap();
    assert_eq!(config.sample_rate(), 48000);
    assert_eq!(config.channels(), 2);
    assert_eq!(config.sample_format(), cpal::SampleFormat::F32);
    let shared = eq::shared();
    {
        let mut s = shared.lock().unwrap();
        s.on = true;
        s.headroom = true;
        s.bands_db = eq::PRESETS[2].bands_db;
    }
    let mut eq = eq::Processor::at_rate(shared, 44100);
    eq.process(&mut []);
    let mut lim = limiter::Limiter::new(44100.);
    let mut src = resample::Resampler::new(44100, 48000, 2).unwrap();
    let mut block = Vec::with_capacity(1024);
    let mut sample_index = 0;
    let mut render = move |out: &mut Vec<f32>| {
        let mut input = [0.; 512];
        for pair in input.chunks_exact_mut(2) {
            let t = sample_index as f64 / 44100.0;
            pair[0] = 0.22 * (t * std::f64::consts::TAU * 63.).sin()
                + 0.16 * (t * std::f64::consts::TAU * 997.).sin();
            pair[1] = 0.76 * pair[0];
            sample_index += 1;
        }
        eq.apply(&mut input);
        lim.process(&mut input, 1.);
        out.clear();
        src.process_into(&input.map(|v| v as f32), out);
    };
    for _ in 0..4 {
        render(&mut block);
    }
    let mut offset = 0;
    let (tx, rx) = mpsc::sync_channel(8192);
    let faults = Arc::new(AtomicUsize::new(0));
    let err = faults.clone();
    let start = Instant::now();
    let stream = device
        .build_output_stream(
            config.into(),
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let begin = Instant::now();
                for v in out.iter_mut() {
                    if offset >= block.len() {
                        render(&mut block);
                        offset = 0;
                    }
                    *v = block[offset];
                    offset += 1;
                }
                std::hint::black_box(&out);
                out.fill(0.);
                let _ = tx.try_send((
                    begin.duration_since(start).as_nanos(),
                    out.len() / 2,
                    begin.elapsed().as_nanos(),
                ));
            },
            move |_| {
                err.fetch_add(1, Ordering::Relaxed);
            },
            None,
        )
        .unwrap();
    stream.play().unwrap();
    std::thread::sleep(Duration::from_secs(12));
    drop(stream);
    println!("start_ns,frames,dsp_ns,stream_errors");
    for (time, frames, cost) in rx.try_iter() {
        println!("{time},{frames},{cost},{}", faults.load(Ordering::Relaxed));
    }
}
