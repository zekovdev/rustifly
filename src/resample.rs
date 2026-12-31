//! Sample rate conversion for an output that will not take 44.1 kHz.
//!
//! Spotify audio is stereo 44.1 kHz, but many shared Windows devices run at
//! 48 kHz. rodio resets its resampler at each chunk boundary, which can cause
//! crackle. This converter preserves state across chunks.
//!
//! It uses a polyphase windowed-sinc filter and computes only the taps needed
//! for each output sample.

use std::f64::consts::PI;

/// Maintain the transition width relative to the *lower* sample rate.
/// A fixed input length is progressively less effective when decimating.
const BASE_TAPS: usize = 128;
/// Frames each step of the stereo dot product takes, each with its own
/// running sum per channel, so the sums do not wait on one another and
/// the compiler can keep them in vector registers on any target.
const LANES: usize = 16;

pub struct Resampler {
    up: usize,
    down: usize,
    channels: usize,
    width: usize,
    /// `up` phases of `width` coefficients each, normalised to unit gain.
    taps: Vec<f32>,
    /// Interleaved input frames still in reach: the tail of what came
    /// before, then whatever has not produced its outputs yet.
    input: Vec<f32>,
    /// The frame in `input` the next output sample sits on or just after.
    next: usize,
    /// How far past `next` the output sits, in steps of `1 / up`.
    phase: usize,
}

impl Resampler {
    /// `None` when the rates agree and nothing needs doing.
    pub fn new(from_hz: u32, to_hz: u32, channels: usize) -> Option<Self> {
        if from_hz == to_hz || from_hz == 0 || to_hz == 0 || channels == 0 {
            return None;
        }
        let divisor = gcd(from_hz, to_hz);
        let up = (to_hz / divisor) as usize;
        let down = (from_hz / divisor) as usize;
        let width = (BASE_TAPS * down.max(up))
            .div_ceil(up)
            .next_multiple_of(LANES);
        let half = width / 2;
        Some(Self {
            up,
            down,
            channels,
            width,
            taps: kernel(up, down, width, from_hz.min(to_hz)),
            input: vec![0.0; (half - 1) * channels],
            next: half - 1,
            phase: 0,
        })
    }

    /// Converts a chunk of interleaved frames. The output is what the
    /// input so far allows; the last few frames wait for the next chunk.
    #[cfg(test)]
    pub fn process(&mut self, samples: &[f32]) -> Vec<f32> {
        let expected = samples.len() * self.up / self.down + self.channels;
        let mut out = Vec::with_capacity(expected);
        self.process_into(samples, &mut out);
        out
    }

    /// `process`, appending to `out`. Allocates nothing when `reserve` was
    /// told the size of `samples` and `out` has room for what comes of it.
    pub fn process_into(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("avx2") {
            // SAFETY: the OS and processor support AVX2, checked once per
            // packet. The numerical kernel below uses only safe slice access.
            unsafe { self.convert_avx2(samples, out) };
            return;
        }
        self.convert(samples, out);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn convert_avx2(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        self.convert(samples, out);
    }

    #[inline(always)]
    fn convert(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        // Keep both common directions fixed-size, including the 48 kHz
        // native player's conversion to the 44.1 kHz meter.
        const METER_TAPS: usize = BASE_TAPS + LANES;
        match self.width {
            BASE_TAPS => self.filter(samples, out, BASE_TAPS),
            METER_TAPS => self.filter(samples, out, METER_TAPS),
            width => self.filter(samples, out, width),
        }
    }

    #[inline(always)]
    fn filter(&mut self, samples: &[f32], out: &mut Vec<f32>, width: usize) {
        self.input.extend_from_slice(samples);
        let half = width / 2;
        let frames = self.input.len() / self.channels;
        let advance = self.down / self.up;
        let remainder = self.down % self.up;
        while self.next + half < frames {
            let taps = &self.taps[self.phase * width..(self.phase + 1) * width];
            let start = (self.next + 1 - half) * self.channels;
            let reach = &self.input[start..start + width * self.channels];
            if self.channels == 2 {
                out.extend_from_slice(&stereo_dot(reach, taps));
            } else if self.channels == 1 {
                out.push(mono_dot(reach, taps));
            } else {
                for channel in 0..self.channels {
                    let sum: f32 = taps
                        .iter()
                        .enumerate()
                        .map(|(k, tap)| reach[k * self.channels + channel] * tap)
                        .sum();
                    out.push(sum);
                }
            }
            let position = self.phase + remainder;
            let carry = position >= self.up;
            self.next += advance + usize::from(carry);
            self.phase = if carry { position - self.up } else { position };
        }
        // Keep only the frames the next output still reaches back to.
        let keep_from = (self.next + 1 - half).min(frames);
        self.input.drain(..keep_from * self.channels);
        self.next -= keep_from;
    }

    /// Room for chunks of up to `samples`, on top of what is kept between them.
    pub fn reserve(&mut self, samples: usize) {
        let kept = (self.width + 1) * self.channels;
        self.input
            .reserve((kept + samples).saturating_sub(self.input.len()));
    }

    /// Forgets the signal, as a new resampler would start, without allocating.
    pub fn reset(&mut self) {
        let half = self.width / 2;
        self.input.clear();
        self.input.resize((half - 1) * self.channels, 0.0);
        self.next = half - 1;
        self.phase = 0;
    }
}

/// Both channels of one output frame: `width` interleaved stereo frames
/// against one phase's taps. The sums run in `LANES` parts per channel and
/// are added at the end, which is a rounding's difference (about 1e-7 of
/// full scale, under -130 dB) from adding the taps one after another.
#[inline(always)]
fn stereo_dot(reach: &[f32], taps: &[f32]) -> [f32; 2] {
    let mut sums = [[0.0f32; 2]; LANES];
    let (frames, _) = reach.as_chunks::<2>();
    let (frames, _) = frames.as_chunks::<LANES>();
    let (taps, _) = taps.as_chunks::<LANES>();
    for (frames, taps) in frames.iter().zip(taps) {
        for ((sum, frame), tap) in sums.iter_mut().zip(frames).zip(taps) {
            sum[0] += frame[0] * tap;
            sum[1] += frame[1] * tap;
        }
    }
    [sum_lanes(sums.map(|s| s[0])), sum_lanes(sums.map(|s| s[1]))]
}

/// One channel of one output frame, accumulated in the same `LANES` parts
/// as `stereo_dot` so the compiler keeps the sums in vector registers.
#[inline(always)]
fn mono_dot(reach: &[f32], taps: &[f32]) -> f32 {
    let mut sums = [0.0f32; LANES];
    let (frames, _) = reach.as_chunks::<LANES>();
    let (taps, _) = taps.as_chunks::<LANES>();
    for (frames, taps) in frames.iter().zip(taps) {
        for ((sum, &frame), &tap) in sums.iter_mut().zip(frames).zip(taps) {
            *sum += frame * tap;
        }
    }
    sum_lanes(sums)
}

/// Reduce adjacent pairs before the final tree, halving the longest
/// partial sum compared with the eight-lane accumulator.
#[inline]
fn sum_lanes(lanes: [f32; LANES]) -> f32 {
    let v: [f32; 8] = std::array::from_fn(|i| lanes[2 * i] + lanes[2 * i + 1]);
    ((v[0] + v[4]) + (v[2] + v[6])) + ((v[1] + v[5]) + (v[3] + v[7]))
}

/// Linear-phase lowpass. At 44.1 kHz, centre the transition between
/// 20 kHz and Nyquist. The cosine window minimizes weighted passband
/// and stopband error, with zero endpoints and unit centre. At 48 kHz
/// and above there is room for the wider Blackman-Harris main lobe.
fn kernel(up: usize, down: usize, width: usize, lower_rate: u32) -> Vec<f32> {
    let half = (width / 2) as f64;
    let narrow = lower_rate < 48_000;
    let edge = if narrow { 21_025.0 / 44_100.0 } else { 0.46875 };
    let cutoff = edge * (up as f64 / down as f64).min(1.0);
    let mut taps = Vec::with_capacity(up * width);
    let mut phase_taps = vec![0.0; width];
    for phase in 0..up {
        let offset = phase as f64 / up as f64;
        for (k, tap) in phase_taps.iter_mut().enumerate() {
            let u = offset + half - 1.0 - k as f64;
            let c = (PI * u / half).cos();
            let c2 = 2.0 * c * c - 1.0;
            let c3 = 2.0 * c * c2 - c;
            let window = if narrow {
                let c4 = 2.0 * c * c3 - c2;
                let c5 = 2.0 * c * c4 - c3;
                let c6 = 2.0 * c * c5 - c4;
                0.39250413835797443
                    + 0.4986256352041281 * c
                    + 0.10710969243746384 * c2
                    + 0.001562663440108955 * c3
                    + 0.000304288580707149 * c4
                    - 0.000188298644237074 * c5
                    + 0.000081880623854579 * c6
            } else {
                0.35875 + 0.48829 * c + 0.14128 * c2 + 0.01168 * c3
            };
            let angle = 2.0 * PI * cutoff * u;
            let sinc = if u == 0.0 { 1.0 } else { angle.sin() / angle };
            *tap = 2.0 * cutoff * sinc * window;
        }
        let sum: f64 = phase_taps.iter().sum();
        taps.extend(phase_taps.iter().map(|v| (v / sum) as f32));
    }
    taps
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stereo tone at half scale.
    fn tone(hz: f64, rate: u32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let sample = 0.5 * (2.0 * PI * hz * i as f64 / f64::from(rate)).sin();
                [sample as f32, sample as f32]
            })
            .collect()
    }

    /// Where output frame `n` sits on the input's clock, in input frames:
    /// the filter is symmetric about its output, so there is no delay.
    fn input_time(resampler: &Resampler, n: usize) -> f64 {
        n as f64 * resampler.down as f64 / resampler.up as f64
    }

    fn check(from: u32, to: u32, tolerance: f32) {
        let mut resampler = Resampler::new(from, to, 2).unwrap();
        let out = resampler.process(&tone(1000.0, from, from as usize));
        let frames = out.len() / 2;
        assert!(
            (frames as i64 - i64::from(to)).abs() < 100,
            "{frames} frames"
        );
        let mut worst = 0.0f32;
        for n in 200..frames - 200 {
            let t = input_time(&resampler, n) / f64::from(from);
            let ideal = (0.5 * (2.0 * PI * 1000.0 * t).sin()) as f32;
            worst = worst.max((out[2 * n] - ideal).abs());
            assert_eq!(out[2 * n], out[2 * n + 1]);
        }
        assert!(worst < tolerance, "{from} to {to}: off by {worst}");
    }

    #[test]
    fn the_same_rate_needs_nothing() {
        assert!(Resampler::new(44100, 44100, 2).is_none());
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_level_going_up() {
        check(44100, 48000, 0.005);
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_level_going_down() {
        check(44100, 22050, 0.02);
    }

    #[test]
    fn output_is_flat_through_the_high_octave_and_rejects_images() {
        for (rate, to, hz, max_error) in [
            (44_100, 48_000, 18_000.0, 0.00001),
            (44_100, 48_000, 20_000.0, 0.00003),
            (48_000, 44_100, 23_000.0, 0.00001),
            (48_000, 44_100, 20_000.0, 0.00003),
            (48_000, 44_100, 22_100.0, 0.00003),
            (96_000, 44_100, 20_000.0, 0.00003),
            (96_000, 44_100, 22_100.0, 0.00003),
            (192_000, 44_100, 22_100.0, 0.00003),
        ] {
            let out = Resampler::new(rate, to, 2)
                .unwrap()
                .process(&tone(hz, rate, 10_000));
            let mut error = 0.0_f64;
            for n in 200..out.len() / 2 - 200 {
                let ideal = if hz < 0.5 * f64::from(to) {
                    0.5 * (2.0 * PI * hz * n as f64 / f64::from(to)).sin()
                } else {
                    0.0
                };
                error = error.max((f64::from(out[2 * n]) - ideal).abs());
            }
            assert!(error < max_error, "{hz} Hz, error {error}");
        }
    }

    #[test]
    fn reset_reuses_the_kernel_and_discards_history_and_phase() {
        for rate in [22_050, 48_000, 96_000] {
            let mut converter = Resampler::new(44_100, rate, 2).unwrap();
            let taps = converter.taps.as_ptr();
            converter.process(&tone(440.0, 44_100, 997));
            let input = converter.input.as_ptr();
            converter.reset();
            assert_eq!(converter.taps.as_ptr(), taps);
            assert_eq!(converter.input.as_ptr(), input);
            let next = tone(1000.0, 44_100, 256);
            let mut fresh = Resampler::new(44_100, rate, 2).unwrap();
            assert_eq!(converter.process(&next), fresh.process(&next));
        }
    }

    #[test]
    fn chunking_makes_no_difference() {
        let input = tone(440.0, 44100, 20_000);
        let whole = Resampler::new(44100, 48000, 2).unwrap().process(&input);
        let mut chunked = Resampler::new(44100, 48000, 2).unwrap();
        let mut out = Vec::new();
        let mut at = 0;
        for size in [2, 14, 200, 3256, 6, 1000, 2, 8000].iter().cycle() {
            if at >= input.len() {
                break;
            }
            let end = (at + size).min(input.len());
            out.extend(chunked.process(&input[at..end]));
            at = end;
        }
        assert_eq!(out, whole);
    }

    #[test]
    fn phase_carry_matches_the_exact_clock_across_packets() {
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 44_100),
            (192_000, 48_000),
            (32_000, 96_000),
        ] {
            let mut converter = Resampler::new(from, to, 2).unwrap();
            let mut out = Vec::new();
            let mut received = 0;
            for count in [1, 13, 4096, 51, 8209, 2, 500] {
                converter.process_into(&vec![0.0; count * 2], &mut out);
                received += count;
                let position = out.len() / 2 * converter.down;
                assert_eq!(converter.phase, position % converter.up);
                assert_eq!(
                    received + converter.next - converter.input.len() / 2,
                    position / converter.up
                );
            }
        }
    }

    #[test]
    fn native_dispatch_matches_portable_across_chunk_boundaries() {
        for (rate, to) in [(44100, 48000), (48000, 44100), (96000, 44100)] {
            let input = tone(13457.0, rate, 12345);
            let mut native = Resampler::new(rate, to, 2).unwrap();
            let mut portable = Resampler::new(rate, to, 2).unwrap();
            let (mut a, mut b) = (Vec::new(), Vec::new());
            for block in input.chunks(158) {
                native.process_into(block, &mut a);
                portable.convert(block, &mut b);
            }
            assert_eq!(a, b);
        }
    }

    /// The stereo path's split sums land within a rounding of the plain
    /// one-tap-after-another sum the other channel counts use.
    #[test]
    fn stereo_matches_the_plain_sum_within_a_rounding() {
        let stereo: Vec<f32> = tone(997.0, 44100, 20_000)
            .chunks(2)
            .enumerate()
            .flat_map(|(i, frame)| [frame[0], frame[1] * if i % 3 == 0 { -0.7 } else { 0.4 }])
            .collect();
        let left: Vec<f32> = stereo.iter().step_by(2).copied().collect();
        let right: Vec<f32> = stereo.iter().skip(1).step_by(2).copied().collect();
        let both = Resampler::new(44100, 48000, 2).unwrap().process(&stereo);
        let plain_left = Resampler::new(44100, 48000, 1).unwrap().process(&left);
        let plain_right = Resampler::new(44100, 48000, 1).unwrap().process(&right);
        assert_eq!(both.len(), plain_left.len() * 2);
        for (n, frame) in both.chunks(2).enumerate() {
            assert!((frame[0] - plain_left[n]).abs() < 1e-6, "left {n}");
            assert!((frame[1] - plain_right[n]).abs() < 1e-6, "right {n}");
        }
    }
}
