//! Native Soloist audio adapters. Both take over Soloist's output, hold its
//! own volume at unity, and play it through the equalizer at our fader.
//! The OS callbacks never run Rust DSP: a dedicated worker owns this state.
#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::{Bridge, State};
use std::sync::Arc;

/// The gain Soloist itself applies at a source volume percent: 0.5 dB per
/// percent down to 10%, then a linear fade to silence.
fn soloist_gain(volume: u8) -> f64 {
    let volume = f64::from(volume.min(100));
    if volume >= 10.0 {
        10_f64.powf((volume - 100.0) / 40.0)
    } else {
        volume / 10.0 * 10_f64.powf(-90.0 / 40.0)
    }
}

/// The fader's way from silence to full, so that no step in it clicks.
const FADE_SECONDS: f64 = 0.030;

struct Audio {
    shared: crate::eq::SharedEq,
    eq: crate::eq::Processor,
    tap: Arc<crate::sound::AudioTap>,
    limiter: crate::limiter::Limiter,
    resampler: Option<crate::resample::Resampler>,
    // Retain buffers at their high-water mark across native callbacks.
    output: Vec<f64>,
    narrow: Vec<f32>,
    converted: Vec<f32>,
    observing: bool,
    rate: u32,
    process_output: bool,
    /// The fader's gain as it plays now, on its way to the wanted one.
    gain: Option<f64>,
}
impl Audio {
    fn new(
        shared: crate::eq::SharedEq,
        tap: Arc<crate::sound::AudioTap>,
        process_output: bool,
    ) -> Self {
        if tap.watched() {
            tap.watch();
        }
        Self {
            eq: crate::eq::Processor::new(shared.clone()),
            shared,
            tap,
            limiter: crate::limiter::Limiter::new(44_100.0),
            resampler: None,
            output: Vec::with_capacity(4096),
            // Native-rate playback needs neither visualisation buffer.
            narrow: Vec::new(),
            converted: Vec::new(),
            observing: false,
            rate: 44_100,
            process_output,
            gain: None,
        }
    }
    fn reset(&mut self, rate: u32) {
        if rate != self.rate {
            self.rate = rate;
            self.eq = crate::eq::Processor::at_rate(self.shared.clone(), rate);
            self.limiter = crate::limiter::Limiter::new(f64::from(rate));
            self.resampler = None;
        } else {
            self.eq.reset();
            self.limiter.reset();
            if let Some(converter) = &mut self.resampler {
                converter.reset();
            }
        }
        self.observing = false;
        self.tap.clear();
    }
    fn process(&mut self, samples: &mut [f32], rate: u32, volume: u8) {
        let started = std::time::Instant::now();
        if !(8_000..=192_000).contains(&rate) || !samples.len().is_multiple_of(2) {
            self.tap
                .diagnostics
                .invalid
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            samples.fill(0.0);
            return;
        }
        if self.rate != rate {
            self.reset(rate);
        }
        let watch = self.tap.watched();
        if !watch && self.observing {
            if let Some(converter) = &mut self.resampler {
                converter.reset();
            }
            self.observing = false;
        }
        if !watch && !self.process_output {
            return;
        }
        let output = &mut self.output;
        output.clear();
        output.extend(
            samples
                .iter()
                .map(|&v| if v.is_finite() { f64::from(v) } else { 0.0 }),
        );
        if self.process_output {
            self.eq.volume((f64::from(volume.min(100)) / 100.).powi(3));
            self.eq.process(output);
            self.limiter.set_pure(self.eq.pure());
        }
        // Only a visible spectrum needs the 44.1 kHz copy. Keep native
        // playback at its own rate and never wait on the UI's reader.
        if watch {
            let tap_gain = if self.process_output {
                1.0
            } else if volume > 0 {
                soloist_gain(volume).recip() as f32
            } else {
                0.0
            };
            if !self.observing && self.resampler.is_none() {
                // The spectrum only needs the mono mix, so one channel is
                // resampled instead of two.
                self.resampler = crate::resample::Resampler::new(rate, 44_100, 1);
                if let Some(resampler) = &mut self.resampler {
                    resampler.reserve((output.len() / 2).max(2048));
                }
            }
            self.observing = true;
            if let Some(resampler) = &mut self.resampler {
                self.narrow.clear();
                self.narrow
                    .extend(output.as_chunks::<2>().0.iter().map(|frame| {
                        // The same mono value the stereo path would mix down.
                        let left = frame[0] as f32;
                        let right = frame[1] as f32;
                        ((f64::from(left) + f64::from(right)) as f32) / 2.0
                    }));
                self.converted.clear();
                resampler.process_into(&self.narrow, &mut self.converted);
                self.tap.try_push_mono(&self.converted, tap_gain);
            } else {
                self.tap.try_push(output, tap_gain);
            }
        }
        if self.process_output {
            // Volume comes after the tap and before the limiter, so a boost
            // that fits below full scale at this volume is not held back.
            // Cubic gain matches the built-in player and PipeWire route.
            let wanted = (f64::from(volume.min(100)) / 100.0).powi(3) * self.tap.sleep_gain();
            let gain = self.gain.get_or_insert(wanted);
            // A steady fader has no inter-frame dependency. Keep the exact
            // per-frame ramp on every block that starts with a gain change.
            if *gain == wanted {
                if wanted != 1.0 {
                    for sample in output.iter_mut() {
                        *sample *= wanted;
                    }
                }
            } else {
                let step = 1.0 / (f64::from(rate) * FADE_SECONDS);
                for frame in output.as_chunks_mut::<2>().0 {
                    *gain += (wanted - *gain).clamp(-step, step);
                    frame[0] *= *gain;
                    frame[1] *= *gain;
                }
            }
            self.limiter.process(output, 1.0);
            self.tap
                .diagnostics
                .observe(output, rate, 1., self.limiter.guarded, started);
            for (sample, output) in samples.iter_mut().zip(output.iter().copied()) {
                *sample = output as f32;
            }
        }
    }
}

#[cfg(windows)]
pub(super) struct Wake(Option<std::os::windows::io::OwnedHandle>);

#[cfg(windows)]
impl Wake {
    pub(super) fn new() -> Self {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::Threading::CreateEventW;
        // SAFETY: unnamed auto-reset event, one owner until the worker exits.
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        Self(
            (!handle.is_null())
                .then(|| unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(handle) }),
        )
    }

    fn raw(&self) -> std::os::windows::io::RawHandle {
        use std::os::windows::io::AsRawHandle;
        self.0
            .as_ref()
            .map_or(std::ptr::null_mut(), AsRawHandle::as_raw_handle)
    }

    pub(super) fn signal(&self) {
        if self.0.is_some() {
            // SAFETY: the shared state owns the event during this call.
            unsafe {
                windows_sys::Win32::System::Threading::SetEvent(self.raw());
            }
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod adapter {
    use super::*;
    use std::{cell::UnsafeCell, ffi::c_void, sync::atomic::Ordering, time::Duration};
    struct Context {
        state: Arc<State>,
        audio: UnsafeCell<Audio>,
    }
    // The native function borrows Context until it returns. Only its worker
    // calls process/event, sequentially; real-time callbacks only call control.
    unsafe extern "C" {
        fn rustifly_soloist_audio(
            pid: u32,
            context: *mut c_void,
            control: extern "C" fn(*mut c_void) -> u32,
            process: extern "C" fn(*mut c_void, *mut f32, usize, u32),
            event: extern "C" fn(*mut c_void, u32),
            #[cfg(windows)] wake: *mut c_void,
            #[cfg(windows)] endpoint: extern "C" fn(*mut c_void, *const u16, usize),
        ) -> i32;
    }
    #[cfg(all(test, target_os = "windows"))]
    mod windows_test {
        include!("native/windows_test.rs");
    }
    #[cfg(windows)]
    extern "C" fn endpoint(context: *mut c_void, id: *const u16, len: usize) {
        // SAFETY: the worker calls this synchronously before route(), with
        // its own IMMDevice identifier and no concurrent access to Audio.
        let context = unsafe { &*context.cast::<Context>() };
        let audio = unsafe { &*context.audio.get() };
        let id = unsafe { std::slice::from_raw_parts(id, len) };
        if let Ok(mut output) = audio.tap.soloist_output.lock() {
            *output = String::from_utf16(id).ok().filter(|s| !s.is_empty());
        }
    }
    extern "C" fn control(context: *mut c_void) -> u32 {
        // SAFETY: the native worker joins its callbacks before returning.
        let state = unsafe { &(*context.cast::<Context>()).state };
        u32::from(state.stop.load(Ordering::Acquire))
            | (u32::from(state.playing.load(Ordering::Acquire)) << 1)
            | (u32::from(state.pure.load(Ordering::Acquire)) << 2)
    }
    extern "C" fn process(context: *mut c_void, data: *mut f32, count: usize, rate: u32) {
        // SAFETY: exclusive buffer for this call; Audio has one worker owner.
        let context = unsafe { &*context.cast::<Context>() };
        let samples = unsafe { std::slice::from_raw_parts_mut(data, count) };
        let audio = unsafe { &mut *context.audio.get() };
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            audio.process(samples, rate, context.state.output_volume.percent());
            context.state.pure.store(audio.eq.pure(), Ordering::Release);
        }))
        .is_err()
        {
            samples.fill(0.0);
            context.state.fail("native capture stopped");
        }
    }
    extern "C" fn event(context: *mut c_void, event: u32) {
        // SAFETY: events and processing run serially on the native worker.
        let context = unsafe { &*context.cast::<Context>() };
        // SAFETY: this callback runs on the sole owner of Audio, between process calls.
        let diagnostics = unsafe { &(*context.audio.get()).tap.as_ref().diagnostics };
        match event {
            5 => {
                diagnostics.gaps.fetch_add(1, Ordering::Relaxed);
            }
            6 => {
                diagnostics.dry.fetch_add(1, Ordering::Relaxed);
            }
            7 => {
                diagnostics.overflow.fetch_add(1, Ordering::Relaxed);
            }
            1000..=2000 => diagnostics
                .padding_ms
                .store(u64::from(event - 1000), Ordering::Relaxed),
            1 => {
                context.state.routed.store(true, Ordering::Release);
                #[cfg(windows)]
                context.state.route_changed.notify_one();
                log::info!("Soloist native audio capture is ready");
            }
            2 => {
                let audio = unsafe { &mut *context.audio.get() };
                audio.tap.diagnostics.padding_ms.store(0, Ordering::Relaxed);
                audio.reset(audio.rate);
            }
            8 | 9 => diagnostics.raw.store(event == 9, Ordering::Relaxed),
            3 => {
                context.state.fail("native capture stopped");
            }
            4 => {
                log::warn!(
                    "Soloist keeps its ordinary output, without the equalizer: this computer's sound output cannot be redirected"
                );
            }
            _ => {}
        }
    }
    pub fn open(
        config: crate::player::EngineConfig,
        output_volume: super::super::OutputVolume,
    ) -> Option<Bridge> {
        let state = Arc::new(State {
            output_volume,
            ..State::new()
        });
        let worker = state.clone();
        std::thread::Builder::new().name("soloist-native-audio".into()).spawn(move || {
            while worker.child.load(Ordering::Acquire) == 0 && !worker.stop.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(20));
            }
            if worker.stop.load(Ordering::Acquire) { return; }
            let mut context = Context {
                audio: UnsafeCell::new(Audio::new(config.eq, config.tap, true)),
                state: worker.clone(),
            };
            // SAFETY: Context stays alive until every native callback ends.
            let status = unsafe { rustifly_soloist_audio(worker.child.load(Ordering::Acquire),
                (&mut context as *mut Context).cast(), control, process, event,
                #[cfg(windows)] worker.wake.raw(),
                #[cfg(windows)] endpoint) };
            #[cfg(windows)]
            if let Ok(mut output) = unsafe { &*context.audio.get() }.tap.soloist_output.lock() {
                *output = None;
            }
            worker.routed.store(false, Ordering::Release);
            #[cfg(windows)]
            worker.route_changed.notify_one();
            // Errors before the source is muted leave ordinary Soloist
            // playback alone. Later ones send event 3 and wait for the child
            // to be shut down instead.
            if status != 0 && !worker.stop.load(Ordering::Acquire) {
                log::warn!("Soloist native audio capture unavailable (OS code {status}); using its ordinary output");
            }
            // No visual samples from the old child survive a reconnect.
            unsafe { &*context.audio.get() }.tap.clear();
        }).ok()?;
        Some(Bridge { state })
    }
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) use adapter::open;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mac_eq_shapes_the_tap_and_output_but_windows_only_observes() {
        for processing in [false, true] {
            let eq = crate::eq::shared();
            {
                let mut settings = eq.lock().unwrap();
                settings.on = true;
                settings.preamp_db = 6.0;
            }
            let tap = crate::sound::AudioTap::new();
            let mut audio = Audio::new(eq, tap.clone(), processing);
            let mut samples = vec![0.1; 4410];
            audio.process(&mut samples, 44_100, 100);
            let expected = if processing {
                0.1 * 10_f32.powf(6.0 / 20.0)
            } else {
                0.1
            };
            assert!((tap.window(32, 0)[31] - expected).abs() < 0.0001);
            assert!((samples[samples.len() - 1] - expected).abs() < 0.0001);
        }
    }
    #[test]
    fn sleep_fade_reaches_only_the_output_and_recovers_on_cancel() {
        let tap = crate::sound::AudioTap::new();
        let mut audio = Audio::new(crate::eq::shared(), tap.clone(), true);
        for gain in [1.0, 0.5, 0.0, 1.0] {
            tap.set_sleep_gain(gain);
            let mut block = vec![0.25; 9600];
            audio.process(&mut block, 48_000, 100);
            assert!((block[9599] - 0.25 * gain as f32).abs() < 1e-6);
            assert!(tap.window(256, 0).iter().all(|v| (*v - 0.25).abs() < 1e-5));
        }
    }

    #[test]
    fn mac_output_fader_leaves_eq_visuals_unchanged_even_at_zero() {
        for rate in [44_100, 48_000] {
            let eq = crate::eq::shared();
            {
                let mut settings = eq.lock().unwrap();
                settings.on = true;
                settings.preamp_db = 6.0;
            }
            let tap = crate::sound::AudioTap::new();
            let mut audio = Audio::new(eq, tap.clone(), true);
            let expected = 0.1 * 10_f32.powf(6.0 / 20.0);
            // Changes use the same live processor, including its held samples.
            for volume in [100, 50, 0, 25, 100] {
                let mut samples = vec![0.1; rate as usize / 5];
                audio.process(&mut samples, rate, volume);
                assert!(
                    tap.window(256, 0)
                        .iter()
                        .all(|v| (*v - expected).abs() < 0.0001)
                );
                let gain = (f32::from(volume) / 100.0).powi(3);
                assert!((samples[samples.len() - 1] - expected * gain).abs() < 0.0001);
                if volume == 0 {
                    // Silent once the fade and the limiter's look-ahead ran.
                    let faded = rate as usize / 10;
                    assert!(samples[faded..].iter().all(|v| *v == 0.0));
                }
            }
        }
    }
    fn heard(audio: &mut Audio, hz: f32, rate: u32, level: f64, volume: u8) -> [f64; 2] {
        let frames = rate as usize / 2;
        let mut samples: Vec<f32> = (0..frames)
            .flat_map(|i| {
                let turn = std::f64::consts::TAU * f64::from(hz) * i as f64 / f64::from(rate);
                [(level * turn.sin()) as f32; 2]
            })
            .collect();
        for block in samples.chunks_mut(960) {
            audio.process(block, rate, volume);
        }
        // Whole periods from the settled second half.
        let tail = &samples[frames..];
        [0, 1].map(|side| {
            let side: Vec<f64> = tail
                .iter()
                .skip(side)
                .step_by(2)
                .map(|v| f64::from(*v))
                .collect();
            let power = side.iter().map(|v| v * v).sum::<f64>() / side.len() as f64;
            10.0 * (power * 2.0 / (level * level)).max(1e-30).log10()
        })
    }
    /// What leaves for the speakers is what the page draws: every preset at
    /// every band, at the rates Windows and macOS play at.
    #[test]
    fn every_preset_is_heard_as_drawn() {
        for rate in [44_100, 48_000, 96_000] {
            for preset in crate::eq::PRESETS {
                let settings = crate::eq::EqSettings {
                    on: true,
                    bands_db: preset.bands_db,
                    headroom: true,
                    ..Default::default()
                };
                let curve = settings.curve();
                for hz in crate::eq::BANDS {
                    let eq = crate::eq::shared();
                    eq.publish(settings);
                    let mut audio = Audio::new(eq, crate::sound::AudioTap::new(), true);
                    let got = heard(&mut audio, hz, rate, 0.05, 100);
                    let wanted = f64::from(curve.db_at(hz));
                    assert!(
                        got.iter().all(|db| (db - wanted).abs() < 0.4),
                        "{} at {hz} Hz, {rate}: {got:?} for {wanted:.1}",
                        preset.name
                    );
                }
            }
        }
    }
    /// A strong boost of a loud song keeps its full strength at a lower
    /// volume and stays under full scale at the highest.
    #[test]
    fn boosts_are_only_limited_where_they_would_clip() {
        let mut settings = crate::eq::EqSettings {
            on: true,
            ..Default::default()
        };
        settings.bands_db[1] = 9.0;
        let play = |volume| {
            let eq = crate::eq::shared();
            eq.publish(settings);
            let mut audio = Audio::new(eq, crate::sound::AudioTap::new(), true);
            heard(&mut audio, 64.0, 48_000, 0.8, volume)[0]
        };
        let fader = 60.0 * 0.7_f64.log10();
        assert!((play(70) - fader - 9.0).abs() < 0.3, "{}", play(70) - fader);
        assert!(play(100) < 2.0, "{}", play(100));
    }
    #[test]
    fn soloist_volume_curve_matches_its_output() {
        for (volume, db) in [
            (100, 0.0),
            (72, -14.0),
            (40, -30.0),
            (10, -45.0),
            (5, -51.02),
            (1, -65.0),
        ] {
            let measured = 20.0 * soloist_gain(volume).log10();
            assert!((measured - db).abs() < 0.05, "{volume}%: {measured} dB");
        }
        assert_eq!(soloist_gain(0), 0.0);
    }
    #[test]
    fn windows_observer_undoes_source_volume_only_for_the_spectrum() {
        let tap = crate::sound::AudioTap::new();
        let mut audio = Audio::new(crate::eq::shared(), tap.clone(), false);
        for volume in [100, 50, 10, 5, 1] {
            let heard = 0.1 * soloist_gain(volume) as f32;
            let mut samples = vec![heard; 4410];
            audio.process(&mut samples, 44_100, volume);
            assert!(samples.iter().all(|v| *v == heard));
            assert!(
                tap.window(100, 0).iter().all(|v| (*v - 0.1).abs() < 0.0001),
                "{volume}%"
            );
        }
        let mut samples = vec![0.1; 4410];
        audio.process(&mut samples, 44_100, 0);
        assert!(samples.iter().all(|v| *v == 0.1));
        assert!(tap.window(100, 0).iter().all(|v| *v == 0.0));
    }
    #[test]
    fn buffers_stay_allocated_and_flat_audio_is_transparent_at_native_rates() {
        for rate in [44_100, 48_000, 96_000] {
            let mut audio = Audio::new(crate::eq::shared(), crate::sound::AudioTap::new(), true);
            let delay = (rate as f64 * 0.008).round() as usize;
            let source: Vec<f32> = (0..4096).map(|i| (i as f32).sin() * 0.25).collect();
            let mut block = source.clone();
            audio.process(&mut block, rate, 100);
            assert_eq!(block[delay * 2..], source[..block.len() - delay * 2]);
            let sizes = |a: &Audio| {
                (
                    a.output.capacity(),
                    a.narrow.capacity(),
                    a.converted.capacity(),
                )
            };
            audio.process(&mut block, rate, 100);
            let retained = sizes(&audio);
            for _ in 0..5 {
                audio.process(&mut block, rate, 100);
            }
            assert_eq!(retained, sizes(&audio));
        }
    }

    #[test]
    fn pause_and_format_changes_clear_old_audio() {
        let tap = crate::sound::AudioTap::new();
        let mut audio = Audio::new(crate::eq::shared(), tap.clone(), true);
        audio.process(&mut vec![0.25; 4800], 48_000, 100);
        assert!(tap.window(100, 0).iter().any(|v| *v > 0.1));
        audio.reset(48_000);
        audio.process(&mut vec![0.0; 4800], 48_000, 100);
        assert!(tap.window(100, 0).iter().all(|v| *v == 0.0));
        let mut silence = vec![0.0; 4410];
        audio.process(&mut silence, 44_100, 100);
        assert!(silence.iter().all(|v| *v == 0.0));
        assert!(tap.window(100, 0).iter().all(|v| *v == 0.0));
    }
    #[test]
    fn native_capture_never_invents_audio_when_the_source_is_muted() {
        let tap = crate::sound::AudioTap::new();
        let mut audio = Audio::new(crate::eq::shared(), tap.clone(), false);
        audio.process(&mut vec![0.0; 4800], 48_000, 100);
        assert!(tap.window(100, 0).iter().all(|v| *v == 0.0));
        let mut invalid = vec![f32::NAN; 200];
        audio.process(&mut invalid, 1, 100);
        assert!(invalid.iter().all(|v| *v == 0.0));
    }
}
