//! The sound on its way out: the equalizer and the limiter in front of the
//! sink, and a picture of what plays for the equalizer's page.
//!
//! The tap keeps a moment of post-EQ, pre-volume audio, and only while
//! somebody looks at it: with the page closed it costs one atomic read.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use librespot_playback::audio_backend::{Sink, SinkResult};
use librespot_playback::convert::Converter;
use librespot_playback::decoder::AudioPacket;
use librespot_playback::mixer::VolumeGetter;
use librespot_playback::{NUM_CHANNELS, SAMPLE_RATE};

/// Half a second of audio.
const KEPT: usize = SAMPLE_RATE as usize / 2;
/// How far behind the newest sample the picture looks, so it shows what the
/// speaker plays rather than what the sink has queued: the sink keeps 180 to
/// 200 ms queued, and the device holds a little more.
pub const LAG: usize = SAMPLE_RATE as usize / 5;
/// How long the tap keeps listening after somebody last looked.
const WATCHED: Duration = Duration::from_millis(1_500);

/// The last half second of sound in mono, shared between the player's thread
/// and the equalizer's page.
pub struct AudioTap {
    pub diagnostics: Diagnostics,
    // Written once per Windows route by the worker, never in the sample loop.
    #[cfg(all(windows, feature = "soloist-native-audio"))]
    pub(crate) soloist_output: Mutex<Option<String>>,
    pub(crate) overlap: std::sync::atomic::AtomicU32,
    // Independent of the stored volume and of remote playback.
    sleep_gain: AtomicU64,
    samples: Mutex<VecDeque<f32>>,
    /// Until when it listens, in milliseconds since `epoch`.
    until: AtomicU64,
    epoch: Instant,
}

/// Process-local counters, without song, device or account identifiers.
#[derive(Default)]
pub struct Diagnostics {
    pub rate: AtomicU64,
    pub padding_ms: AtomicU64,
    /// Whether Windows passes Pure by its own and the driver's effects.
    pub raw: std::sync::atomic::AtomicBool,
    pub dry: AtomicU64,
    pub gaps: AtomicU64,
    pub overflow: AtomicU64,
    pub invalid: AtomicU64,
    pub hot: AtomicU64,
    pub late: AtomicU64,
    pub jumps: AtomicU64,
    pub blocks: AtomicU64,
    last: AtomicU64,
}
impl Diagnostics {
    pub(crate) fn observe(
        &self,
        samples: &[f64],
        rate: u32,
        scale: f64,
        guarded: bool,
        started: Instant,
    ) {
        if samples.len() < 2 || rate == 0 {
            return;
        }
        self.rate.store(u64::from(rate), Ordering::Relaxed);
        self.blocks.fetch_add(1, Ordering::Relaxed);
        if guarded {
            self.hot.fetch_add(1, Ordering::Relaxed);
        }
        let previous = self
            .last
            .swap(samples[samples.len() - 2].to_bits(), Ordering::Relaxed);
        if (f64::from_bits(previous) - samples[0]).abs() > 1.5 * scale {
            self.jumps.fetch_add(1, Ordering::Relaxed);
        }
        if started.elapsed().as_nanos() * u128::from(rate) > samples.len() as u128 * 500_000_000 {
            self.late.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl std::fmt::Debug for AudioTap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AudioTap")
    }
}

impl Default for AudioTap {
    fn default() -> Self {
        Self {
            diagnostics: Diagnostics::default(),
            samples: Mutex::new(VecDeque::new()),
            #[cfg(all(windows, feature = "soloist-native-audio"))]
            soloist_output: Mutex::default(),
            overlap: Default::default(),
            sleep_gain: AtomicU64::new(1.0f64.to_bits()),
            until: AtomicU64::new(0),
            epoch: Instant::now(),
        }
    }
}

impl AudioTap {
    pub(crate) fn set_sleep_gain(&self, gain: f64) {
        self.sleep_gain
            .store(gain.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn sleep_gain(&self) -> f64 {
        f64::from_bits(self.sleep_gain.load(Ordering::Relaxed))
    }

    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Keeps the tap listening for a moment. Whoever shows it calls this with
    /// every frame.
    pub fn watch(&self) {
        if self.until.load(Ordering::Relaxed) == 0 {
            let Ok(mut samples) = self.samples.try_lock() else {
                return;
            };
            let additional = KEPT.saturating_sub(samples.len());
            samples.reserve(additional);
        }
        let until = (self.epoch.elapsed() + WATCHED).as_millis() as u64;
        self.until.store(until, Ordering::Relaxed);
    }

    /// Tests push without a page to look at it.
    pub(crate) fn watched(&self) -> bool {
        let until = self.until.load(Ordering::Relaxed);
        cfg!(test) || (until != 0 && self.epoch.elapsed().as_millis() < u128::from(until))
    }

    /// Adds scaled stereo samples, mixed down, while somebody watches.
    pub fn push(&self, interleaved: &[f64], gain: f32) {
        if !self.watched() {
            return;
        }
        let mut samples = self.samples.lock().unwrap_or_else(|p| p.into_inner());
        record_mono(&mut samples, interleaved, gain);
    }

    /// `push` for a realtime thread: no allocation, and nothing it would
    /// have to wait for. A window being read costs the picture this block,
    /// which is better than the sound waiting for the picture.
    #[cfg(any(
        target_os = "linux",
        all(
            feature = "soloist-native-audio",
            any(test, target_os = "macos", target_os = "windows")
        )
    ))]
    pub fn try_push<T: Copy + Into<f64>>(&self, interleaved: &[T], gain: f32) {
        if self.watched()
            && let Ok(mut samples) = self.samples.try_lock()
            && samples.capacity() >= KEPT
        {
            record_mono(&mut samples, interleaved, gain);
        }
    }

    /// `try_push` for an already mixed-down mono signal, for the spectrum
    /// copy that was resampled as one channel instead of two.
    #[cfg(any(
        target_os = "linux",
        all(
            feature = "soloist-native-audio",
            any(test, target_os = "macos", target_os = "windows")
        )
    ))]
    pub fn try_push_mono(&self, mono: &[f32], gain: f32) {
        if self.watched()
            && let Ok(mut samples) = self.samples.try_lock()
            && samples.capacity() >= KEPT
        {
            let frames = &mono[mono.len().saturating_sub(KEPT)..];
            let kept = samples.len();
            samples.drain(..(kept + frames.len()).saturating_sub(KEPT));
            samples.extend(frames.iter().map(|&sample| sample * gain));
        }
    }

    /// `clear` for a realtime thread, when it can have the lock.
    #[cfg(target_os = "linux")]
    pub fn try_clear(&self) {
        if let Ok(mut samples) = self.samples.try_lock() {
            samples.clear();
        }
    }

    /// Copy the most recent window, excluding the output latency. The ring
    /// can wrap once. Never allocate or walk individual samples under lock.
    pub fn read_window(&self, out: &mut [f32], lag: usize) {
        let samples = self.samples.lock().unwrap_or_else(|p| p.into_inner());
        let end = samples.len().saturating_sub(lag);
        let start = end.saturating_sub(out.len());
        let (padding, ready) = out.split_at_mut(out.len() - (end - start));
        let (a, b) = samples.as_slices();
        let first = &a[start.min(a.len())..end.min(a.len())];
        let (left, right) = ready.split_at_mut(first.len());
        left.copy_from_slice(first);
        right.copy_from_slice(&b[start.saturating_sub(a.len())..end.saturating_sub(a.len())]);
        drop(samples);
        padding.fill(0.0);
    }

    #[cfg(test)]
    pub fn window(&self, count: usize, lag: usize) -> Vec<f32> {
        let mut out = vec![0.0; count];
        self.read_window(&mut out, lag);
        out
    }

    pub fn clear(&self) {
        self.samples
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }
}

fn record_mono<T: Copy + Into<f64>>(samples: &mut VecDeque<f32>, interleaved: &[T], gain: f32) {
    let frames = interleaved.as_chunks::<{ NUM_CHANNELS as usize }>().0;
    let frames = &frames[frames.len().saturating_sub(KEPT)..];
    samples.drain(..(samples.len() + frames.len()).saturating_sub(KEPT));
    samples.extend(frames.iter().map(|frame| {
        frame.iter().copied().map(Into::into).sum::<f64>() as f32 / frame.len() as f32 * gain
    }));
}

/// Runs the equalizer and taps the signal before passing it to the real sink.
pub struct Tapped {
    previous_gain: f64,
    inner: Box<dyn Sink>,
    control: Arc<crate::sink::AudioControl>,
    tap: Arc<AudioTap>,
    eq: crate::eq::Processor,
    /// Player volume, used to calculate the limiter ceiling.
    volume: Box<dyn VolumeGetter + Send>,
    /// Whether this wrapper applies volume after the tap. Otherwise the inner
    /// sink applies it, still after the tap and to already queued audio.
    applies_volume: bool,
    /// Final limiter, placed here because this stage knows the output volume.
    limiter: crate::limiter::Limiter,
    /// Track normalization factor. The tap removes it so the picture shows the
    /// source dynamics.
    normalisation: Arc<std::sync::atomic::AtomicU64>,
}

impl Tapped {
    pub fn new(
        inner: Box<dyn Sink>,
        control: Arc<crate::sink::AudioControl>,
        tap: Arc<AudioTap>,
        volume: Box<dyn VolumeGetter + Send>,
        applies_volume: bool,
        eq: crate::eq::SharedEq,
        normalisation: Arc<std::sync::atomic::AtomicU64>,
    ) -> Self {
        Self {
            inner,
            control,
            tap,
            previous_gain: 1.0,
            eq: crate::eq::Processor::new(eq),
            volume,
            applies_volume,
            limiter: crate::limiter::Limiter::new(f64::from(SAMPLE_RATE)),
            normalisation,
        }
    }
}

/// Full-scale level for samples leaving `Tapped`.
///
/// This is 1.0 after volume is applied. Before volume, it is the level that
/// becomes 1.0 after the inner sink applies volume.
fn full_scale(volume: f64, applied: bool) -> Option<f64> {
    if applied {
        Some(1.0)
    } else if volume > f64::EPSILON {
        Some(1.0 / volume)
    } else {
        // At zero volume, no finite pre-volume ceiling is needed.
        None
    }
}

impl Sink for Tapped {
    fn start(&mut self) -> SinkResult<()> {
        self.inner.start()
    }

    fn stop(&mut self) -> SinkResult<()> {
        self.tap.clear();
        self.inner.stop()
    }

    fn write(&mut self, packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        if self.control.take_processing_reset() {
            self.eq.reset();
            self.limiter.reset();
            self.tap.clear();
        }
        let packet = match packet {
            AudioPacket::Samples(mut samples) => {
                let started = Instant::now();
                let attenuation = self.volume.attenuation_factor();
                self.eq.volume(attenuation);
                self.eq.process(&mut samples);
                self.limiter.set_pure(self.eq.pure());
                // Post-EQ, pre-volume, pre-normalisation: the equalizer
                // shapes what the bars show; the volume knob and the
                // loudness housekeeping never move them.
                let factor = f64::from_bits(
                    self.normalisation
                        .load(std::sync::atomic::Ordering::Relaxed),
                );
                let restore = if factor > 0.05 && factor < 20.0 {
                    (1.0 / factor).clamp(0.125, 8.0) as f32
                } else {
                    1.0
                };
                self.tap.push(&samples, restore);
                if self.applies_volume {
                    for sample in &mut samples {
                        *sample *= attenuation;
                    }
                }
                if let Some(full_scale) = full_scale(attenuation, self.applies_volume) {
                    self.limiter.process(&mut samples, full_scale);
                    self.tap.diagnostics.observe(
                        &samples,
                        SAMPLE_RATE,
                        full_scale,
                        self.limiter.guarded,
                        started,
                    );
                } else {
                    // Advance the delay through silence. Never replay a
                    // pre-mute transient after the volume comes back.
                    samples.fill(0.0);
                    self.limiter.process(&mut samples, 1.0);
                    samples.fill(0.0);
                }
                self.control
                    .set_overlap(self.tap.overlap.load(Ordering::Relaxed));
                let target = self.tap.sleep_gain();
                if target != 1.0 || self.previous_gain != 1.0 {
                    let count = (samples.len() / 2).max(1) as f64;
                    for (i, pair) in samples.chunks_mut(2).enumerate() {
                        let gain = self.previous_gain
                            + (target - self.previous_gain) * ((i + 1) as f64 / count).min(1.0);
                        for sample in pair {
                            *sample *= gain;
                        }
                    }
                    self.previous_gain = target;
                }
                AudioPacket::Samples(samples)
            }
            raw => raw,
        };
        self.inner.write(packet, converter)
    }
}

/// Samples in one spectrum: 46 ms, fine enough to part the bass bands.
pub const SPECTRUM_SAMPLES: usize = 2048;
/// Points across the picture, evenly spaced by ear from 20 Hz to 20 kHz.
pub const SPECTRUM_POINTS: usize = 72;
/// What reads as silence and as full height, in decibels.
const FLOOR_DB: f32 = -72.0;
const CEILING_DB: f32 = -14.0;
/// How quickly the picture rises and falls, per second.
const RISE: f32 = 26.0;
const FALL: f32 = 5.5;

/// The live spectrum behind the equalizer's curve: heights from 0 to 1 that
/// follow the music quickly up and slowly down, alike at any frame rate.
pub struct Spectrum {
    window: Vec<f32>,
    twiddles: Vec<(f32, f32)>,
    work: Vec<(f32, f32)>,
    levels: [f32; SPECTRUM_POINTS],
    last: Option<Instant>,
}

impl Default for Spectrum {
    fn default() -> Self {
        let turn = std::f32::consts::TAU / SPECTRUM_SAMPLES as f32;
        Self {
            window: (0..SPECTRUM_SAMPLES)
                .map(|n| 0.5 - 0.5 * (turn * n as f32).cos())
                .collect(),
            twiddles: (0..SPECTRUM_SAMPLES / 2)
                .map(|n| {
                    let (sin, cos) = (turn * n as f32).sin_cos();
                    (cos, -sin)
                })
                .collect(),
            work: vec![(0.0, 0.0); SPECTRUM_SAMPLES],
            levels: [0.0; SPECTRUM_POINTS],
            last: None,
        }
    }
}

impl Spectrum {
    /// Moves the picture towards the spectrum of `samples`; none is silence.
    pub fn step(&mut self, samples: &[f32], now: Instant) -> &[f32; SPECTRUM_POINTS] {
        let elapsed = self
            .last
            .map_or(1.0 / 60.0, |last| {
                now.saturating_duration_since(last).as_secs_f32()
            })
            .min(0.25);
        self.last = Some(now);
        let silent = samples.iter().all(|sample| *sample == 0.0);
        if !silent {
            self.transform(samples);
        }
        let hertz_per_bin = SAMPLE_RATE as f32 / SPECTRUM_SAMPLES as f32;
        for index in 0..SPECTRUM_POINTS {
            let target = if silent {
                0.0
            } else {
                let edge = |step: f32| {
                    20.0 * 1000f32.powf(step / (SPECTRUM_POINTS - 1) as f32) / hertz_per_bin
                };
                let (from, to) = (edge(index as f32 - 0.5), edge(index as f32 + 0.5));
                let middle = (from * to).sqrt();
                // Bass points are finer than the bins: read between two of
                // them. Treble points take the loudest of theirs.
                let (first, last) = (from.ceil() as usize, to.floor() as usize);
                let level = if last > first {
                    (first..=last.min(SPECTRUM_SAMPLES / 2 - 1))
                        .map(|bin| self.magnitude(bin))
                        .fold(0.0, f32::max)
                } else {
                    let bin = middle.floor();
                    let part = middle - bin;
                    self.magnitude(bin as usize) * (1.0 - part)
                        + self.magnitude(bin as usize + 1) * part
                };
                // Music loses about 3 dB an octave; level it for the eye.
                let tilt = 3.0 * (middle * hertz_per_bin / 1000.0).log2();
                let db = 20.0 * level.max(1e-9).log10() + tilt;
                ((db - FLOOR_DB) / (CEILING_DB - FLOOR_DB)).clamp(0.0, 1.0)
            };
            let level = &mut self.levels[index];
            let speed = if target > *level { RISE } else { FALL };
            *level += (target - *level) * (1.0 - (-speed * elapsed).exp());
            if *level < 0.002 {
                *level = 0.0;
            }
        }
        &self.levels
    }

    /// Whether the picture has come to rest.
    pub fn settled(&self) -> bool {
        self.levels.iter().all(|level| *level == 0.0)
    }

    /// A bin's level, 1 for a full-scale sine.
    fn magnitude(&self, bin: usize) -> f32 {
        let (re, im) = self.work[bin.min(SPECTRUM_SAMPLES / 2)];
        re.hypot(im) * 4.0 / SPECTRUM_SAMPLES as f32
    }

    fn transform(&mut self, samples: &[f32]) {
        let bits = SPECTRUM_SAMPLES.trailing_zeros();
        for (index, window) in self.window.iter().enumerate() {
            let sample = samples.get(index).copied().unwrap_or(0.0);
            let slot = index.reverse_bits() >> (usize::BITS - bits);
            self.work[slot] = (sample * window, 0.0);
        }
        let mut half = 1;
        while half < SPECTRUM_SAMPLES {
            let stride = SPECTRUM_SAMPLES / (2 * half);
            for block in self.work.chunks_exact_mut(2 * half) {
                let (low, high) = block.split_at_mut(half);
                for (k, (a, b)) in low.iter_mut().zip(high).enumerate() {
                    let (cos, sin) = self.twiddles[k * stride];
                    let turned = (b.0 * cos - b.1 * sin, b.0 * sin + b.1 * cos);
                    *b = (a.0 - turned.0, a.1 - turned.1);
                    *a = (a.0 + turned.0, a.1 + turned.1);
                }
            }
            half *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RecordedSink(Arc<Mutex<Vec<f64>>>);

    impl Sink for RecordedSink {
        fn start(&mut self) -> SinkResult<()> {
            Ok(())
        }

        fn stop(&mut self) -> SinkResult<()> {
            Ok(())
        }

        fn write(&mut self, packet: AudioPacket, _: &mut Converter) -> SinkResult<()> {
            self.0
                .lock()
                .unwrap()
                .extend_from_slice(packet.samples().unwrap());
            Ok(())
        }
    }

    fn recorded_tap(
        control: Arc<crate::sink::AudioControl>,
        eq: crate::eq::SharedEq,
    ) -> (Tapped, Arc<Mutex<Vec<f64>>>) {
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let tapped = Tapped::new(
            Box::new(RecordedSink(Arc::clone(&recorded))),
            control,
            AudioTap::new(),
            Box::new(librespot_playback::mixer::NoOpVolume),
            false,
            eq,
            Arc::new(std::sync::atomic::AtomicU64::new(1.0f64.to_bits())),
        );
        (tapped, recorded)
    }

    fn write_level(tapped: &mut Tapped, level: f64) {
        tapped
            .write(
                AudioPacket::Samples(vec![level; 2048]),
                &mut Converter::new(None),
            )
            .unwrap();
    }

    #[test]
    fn replacing_a_track_discards_held_audio_before_its_silent_intro() {
        for equalizer_on in [false, true] {
            let control = crate::sink::AudioControl::new(crate::sink::DEFAULT_BUFFER_MS);
            let eq = crate::eq::shared();
            {
                let mut settings = eq.lock().unwrap();
                settings.on = equalizer_on;
                settings.bands_db[0] = 12.0;
            }
            let (mut tapped, recorded) = recorded_tap(Arc::clone(&control), eq);
            write_level(&mut tapped, 0.25);
            control.interrupt();
            // Old packets can still arrive while the replacement is loading.
            write_level(&mut tapped, 0.25);
            control.interrupt();
            control.track_changed();
            recorded.lock().unwrap().clear();
            write_level(&mut tapped, 0.0);
            assert!(
                recorded.lock().unwrap().iter().all(|sample| *sample == 0.0),
                "the old limiter delay and equalizer tail must not reach the new track"
            );
        }
    }

    #[test]
    fn a_confirmed_seek_discards_the_processing_history() {
        let control = crate::sink::AudioControl::new(crate::sink::DEFAULT_BUFFER_MS);
        let (mut tapped, recorded) = recorded_tap(Arc::clone(&control), crate::eq::shared());
        write_level(&mut tapped, 0.25);
        control.handle_player_event(&librespot_playback::player::PlayerEvent::Seeked {
            play_request_id: 1,
            track_id: librespot_core::SpotifyUri::from_uri("spotify:track:14XWXWv5FoCbFzLksawpEe")
                .unwrap(),
            position_ms: 0,
        });
        recorded.lock().unwrap().clear();
        write_level(&mut tapped, 0.0);
        assert!(recorded.lock().unwrap().iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn natural_track_changes_and_pause_keep_the_limiter_tail() {
        let control = crate::sink::AudioControl::new(crate::sink::DEFAULT_BUFFER_MS);
        let (mut tapped, recorded) = recorded_tap(Arc::clone(&control), crate::eq::shared());
        write_level(&mut tapped, 0.25);
        control.track_changed();
        tapped.stop().unwrap();
        tapped.start().unwrap();
        recorded.lock().unwrap().clear();
        write_level(&mut tapped, 0.0);
        let samples = recorded.lock().unwrap();
        assert!(samples[..706].iter().all(|sample| *sample == 0.25));
        assert!(samples[706..].iter().all(|sample| *sample == 0.0));
    }
    fn sine(hz: f32, amplitude: f32, count: usize) -> Vec<f32> {
        (0..count)
            .map(|i| amplitude * (i as f32 / SAMPLE_RATE as f32 * hz * std::f32::consts::TAU).sin())
            .collect()
    }

    #[test]
    fn narrow_spectrum_preserves_the_wide_mix_across_a_wrap() {
        let mut narrow = VecDeque::with_capacity(KEPT);
        let mut wide = VecDeque::with_capacity(KEPT);
        let samples: Vec<f32> = (0..4096).map(|i| (i as f32 * 0.31).sin()).collect();
        let converted: Vec<f64> = samples.iter().copied().map(f64::from).collect();
        for i in 0..(KEPT / 2048 + 2) {
            let gain = i as f32 * 0.13;
            record_mono(&mut narrow, &samples, gain);
            record_mono(&mut wide, &converted, gain);
            assert!(
                narrow
                    .iter()
                    .zip(&wide)
                    .all(|(x, y)| x.to_bits() == y.to_bits())
            );
            assert_eq!(narrow.len(), wide.len());
        }
    }

    #[test]
    fn the_mono_tap_push_matches_an_equal_channel_stereo_push() {
        let mono = AudioTap::new();
        let stereo = AudioTap::new();
        mono.watch();
        stereo.watch();
        let samples: Vec<f32> = (0..KEPT + 37).map(|i| (i as f32 * 0.17).sin()).collect();
        let doubled: Vec<f32> = samples.iter().flat_map(|&v| [v, v]).collect();
        mono.try_push_mono(&samples, 0.37);
        stereo.try_push(&doubled, 0.37);
        let (a, b) = (mono.samples.lock().unwrap(), stereo.samples.lock().unwrap());
        assert_eq!(a.len(), b.len());
        assert!(
            a.iter()
                .zip(b.iter())
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
    }

    #[test]
    fn the_tap_mixes_stereo_down_and_pads_with_silence() {
        let tap = AudioTap::new();
        let interleaved: Vec<f64> = vec![0.5, -0.5, 1.0, 0.0, 0.2, 0.2];
        tap.push(&interleaved, 2.0);
        assert_eq!(tap.window(5, 0), [0.0, 0.0, 0.0, 1.0, 0.4]);
        assert_eq!(tap.window(2, 1), [0.0, 1.0]);
        tap.clear();
        assert_eq!(tap.window(2, 0), [0.0, 0.0]);
    }

    #[test]
    fn the_tap_keeps_half_a_second_at_most() {
        let tap = AudioTap::new();
        let interleaved = vec![0.25f64; 2 * (KEPT + 100)];
        tap.push(&interleaved, 1.0);
        let samples = tap.samples.lock().unwrap();
        assert_eq!(samples.len(), KEPT);
    }

    #[test]
    fn tap_reads_across_the_wrap_without_growing_or_leaking_old_samples() {
        let tap = AudioTap::new();
        assert_eq!(tap.samples.lock().unwrap().capacity(), 0);
        tap.watch();
        let capacity = tap.samples.lock().unwrap().capacity();
        assert!(capacity >= KEPT);
        tap.push(&vec![0.25; 2 * (KEPT + 10)], 1.0);
        tap.push(&[0.5, 0.5, 0.75, 0.75, 1.0, 1.0], 1.0);
        assert_eq!(tap.window(4, 1), [0.25, 0.25, 0.5, 0.75]);
        assert_eq!(tap.window(1, 0), [1.0]);
        assert_eq!(tap.window(2, KEPT - 1), [0.0, 0.25]);
        let mut old = [1.0; 8];
        tap.read_window(&mut old, usize::MAX);
        assert_eq!(old, [0.0; 8]);
        assert_eq!(tap.samples.lock().unwrap().capacity(), capacity);
    }

    #[cfg(any(target_os = "linux", feature = "soloist-native-audio"))]
    #[test]
    fn realtime_tap_waits_for_reserved_storage_and_never_grows() {
        let tap = AudioTap::new();
        tap.try_push(&[0.5f32; 2], 1.0);
        assert_eq!(tap.samples.lock().unwrap().capacity(), 0);
        tap.watch();
        let capacity = tap.samples.lock().unwrap().capacity();
        tap.try_push(&vec![0.25f32; 2 * (KEPT + 10)], 1.0);
        tap.try_push(&[0.5f32, 0.5], 1.0);
        assert_eq!(tap.window(2, 0), [0.25, 0.5]);
        assert_eq!(tap.samples.lock().unwrap().capacity(), capacity);
    }

    #[test]
    fn full_scale_follows_the_volume_still_to_come() {
        assert_eq!(full_scale(0.5, true), Some(1.0), "already applied: one");
        assert_eq!(full_scale(0.25, false), Some(4.0), "a quarter to come");
        assert_eq!(full_scale(1.0, false), Some(1.0), "full volume to come");
        assert_eq!(full_scale(0.0, false), None, "silence has no ceiling");
    }

    fn point_of(hz: f32) -> usize {
        ((hz / 20.0).log(1000.0) * (SPECTRUM_POINTS - 1) as f32).round() as usize
    }

    #[test]
    fn the_spectrum_stands_where_the_tone_is_and_settles_in_silence() {
        for hz in [60.0, 440.0, 1000.0, 8000.0] {
            let mut spectrum = Spectrum::default();
            let start = Instant::now();
            let tone = sine(hz, 0.5, SPECTRUM_SAMPLES);
            let mut levels = [0.0; SPECTRUM_POINTS];
            for frame in 0..60u32 {
                levels = *spectrum.step(&tone, start + Duration::from_millis(16) * frame);
            }
            let top = (0..SPECTRUM_POINTS)
                .max_by(|a, b| levels[*a].total_cmp(&levels[*b]))
                .unwrap();
            assert!(top.abs_diff(point_of(hz)) <= 2, "{hz} Hz stands at {top}");
            assert!(levels[top] > 0.7, "{hz} Hz: {}", levels[top]);
            for frame in 60..240u32 {
                spectrum.step(&[], start + Duration::from_millis(16) * frame);
            }
            assert!(spectrum.settled());
        }
    }

    #[test]
    fn the_spectrum_falls_alike_at_any_frame_rate() {
        let fallen = |fps: u32| {
            let mut spectrum = Spectrum::default();
            let start = Instant::now();
            let tone = sine(1000.0, 0.5, SPECTRUM_SAMPLES);
            for _ in 0..50 {
                spectrum.step(&tone, start);
            }
            for frame in 1..=60u32 {
                spectrum.step(&tone, start + Duration::from_millis(20) * frame);
            }
            let start = start + Duration::from_millis(1_200);
            for frame in 1..=fps / 5 {
                spectrum.step(&[], start + Duration::from_secs(1) * frame / fps);
            }
            spectrum.levels[point_of(1000.0)]
        };
        assert!((fallen(30) - fallen(120)).abs() < 0.02);
    }
}
