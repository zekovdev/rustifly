// Included by blocks.py with both revisions in one process.
use std::hint::black_box;
use std::time::Instant;

fn verify_native() {
    // Includes conversion to and from f32 and an active spectrum tap.
    let mut a = after::setup(2);
    for rate in [44100, 48000, 88200, 96000, 192000] {
        let delay = 2 * (0.008 * f64::from(rate)).round() as usize;
        let mut source = signal(48000);
        source[..4].copy_from_slice(&[-1., 1., -0., 0.]);
        let mut out = source.clone();
        out.resize(out.len() + delay, 0.);
        for packet in out.chunks_mut(960) {
            a.process(packet, rate, 100);
        }
        assert!(
            out[delay..]
                .iter()
                .zip(source)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "Pure at {rate} Hz"
        );
    }
}
fn signal(n: usize) -> Vec<f32> {
    let mut seed = 1214u64;
    (0..n * 2)
        .map(|i| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let x = (seed >> 11) as f64 / (1_u64 << 52) as f64 - 1.;
            let t = (i / 2) as f64;
            (0.25 * x + 0.49 * (t * 0.037).sin() + 0.26 * (t * 0.1201).sin()) as f32
        })
        .collect()
}

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
struct Meter;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static ALLOC: Meter = Meter;
fn run(input: &[f32], mut f: impl FnMut(&mut [f32])) {
    let mut buf = [0_f32; 960];
    for x in input.chunks_exact(960).take(100) {
        buf.copy_from_slice(x);
        f(&mut buf);
    }
    let mut t = Vec::with_capacity(input.len() / 960);
    let n = ALLOCS.load(Ordering::Relaxed);
    let start = Instant::now();
    for x in input.chunks_exact(960) {
        buf.copy_from_slice(x);
        let block = Instant::now();
        f(black_box(&mut buf));
        black_box(&buf);
        t.push(block.elapsed().as_nanos());
    }
    let time = start.elapsed().as_secs_f64();
    let alloc = ALLOCS.load(Ordering::Relaxed) - n;
    t.sort_unstable();
    println!(
        "{:.5},{:.3},{:.3},{}",
        time * 1e9 / (input.len() / 2) as f64,
        t[t.len() * 99 / 100] as f64 / 1e3,
        t[t.len() - 1] as f64 / 1e3,
        alloc
    );
}
// Drive a single warmed processing chain for hours of source time. This
// isolates steady-state allocations from audio drivers and scheduling.
fn endurance(hours: u32) {
    assert!((1..=24).contains(&hours));
    let input = signal(48000);
    let mut a = after::setup(4);
    let mut buf = [0_f32; 960];
    let mut late = 0u32;
    let mut worst = 0;
    a.process(&mut buf, 48000, 100);
    let start = Instant::now();
    let n = ALLOCS.load(Ordering::Relaxed);
    for chunk in input
        .chunks_exact(960)
        .cycle()
        .take(hours as usize * 360000)
    {
        buf.copy_from_slice(chunk);
        let t = Instant::now();
        a.process(black_box(&mut buf), 48000, 100);
        let nanos = t.elapsed().as_nanos();
        worst = worst.max(nanos);
        late += u32::from(nanos >= 10_000_000);
        assert!(buf.iter().all(|v| v.is_finite()));
    }
    let elapsed = start.elapsed().as_secs_f64();
    let allocs = ALLOCS.load(Ordering::Relaxed) - n;
    eprintln!(
        "hours={hours}, blocks={}, allocations={allocs}, max_ns={worst}, over_10ms={late}, elapsed_s={elapsed:.3}",
        hours * 360000
    );
    assert_eq!(allocs, 0, "steady-state allocations");
}

fn main() {
    if let Ok(v) = std::env::var("RUSTIFLY_STRESS_HOURS") {
        endurance(v.parse().expect("expected hours as an integer, 1..=24"));
        return;
    }
    verify_native();
    // Reject even single-bit changes in the processed samples. Include
    // transitions between rates and non-integral buffer lengths.
    for mode in 1..=4 {
        let mut a = before::setup(mode);
        let mut b = after::setup(mode);
        for hz in [44100, 48000, 88200, 96000, 192000] {
            for volume in [60, 100] {
                for input in signal(49001).chunks(934) {
                    let mut x = input.to_vec();
                    let mut y = x.clone();
                    a.process(&mut x, hz, volume);
                    b.process(&mut y, hz, volume);
                    assert!(
                        x.iter().zip(&y).all(|(l, r)| l.to_bits() == r.to_bits()),
                        "mode {mode}, {hz}, {volume}"
                    );
                }
            }
        }
    }
    let input = signal(48000 * 18);
    println!("repeat,mode,volume,build,ns_per_frame,p99_us,max_us,allocs");
    for i in 0..7 {
        for j in 0..4 {
            let mode = (i * 3 + j) % 4 + 1;
            for vol in [60, 100] {
                for before in [i % 2 == 0, i % 2 != 0] {
                    if before {
                        print!("{i},{mode},{vol},before,");
                        let mut a = before::setup(mode);
                        run(&input, |s| a.process(s, 48000, vol));
                    } else {
                        print!("{i},{mode},{vol},after,");
                        let mut a = after::setup(mode);
                        run(&input, |s| a.process(s, 48000, vol));
                    }
                }
            }
        }
    }
}
