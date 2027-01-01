//! Page-scoped local listening room. No stream or files are opened at launch.
mod clip;
use crate::eq::EqSettings;
use clip::Source;
pub use clip::{PRESETS, Pair};
use fastframe_audio::{Output, Render};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    mpsc,
};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Controls {
    wet: AtomicBool,
    level: AtomicU32,
    position: AtomicU32,
    seek: AtomicU32,
    active: AtomicBool,
}

struct Reader {
    clip: Arc<Pair>,
    converted: Option<[Vec<f32>; 2]>,
    control: Arc<Controls>,
    channels: usize,
    rate: u32,
    cursor: usize,
    mix: f32,
    gain: f32,
}

impl Reader {
    fn new(clip: Arc<Pair>, control: Arc<Controls>) -> Self {
        Self {
            rate: clip.rate,
            mix: f32::from(control.wet.load(Relaxed)),
            clip,
            control,
            converted: None,
            channels: 2,
            cursor: 0,
            gain: 0.,
        }
    }
}
impl Render for Reader {
    fn configure(&mut self, rate: u32, channels: u16) {
        self.channels = channels.max(1) as usize;
        self.rate = rate.max(1);
        self.converted =
            crate::resample::Resampler::new(self.clip.rate, self.rate, 2).map(|mut converter| {
                std::array::from_fn(|i| {
                    let mut out = Vec::new();
                    converter.reset();
                    converter.process_into(&self.clip.samples[i], &mut out);
                    out
                })
            });
        self.cursor =
            (self.control.position.load(Relaxed) as u64 * self.rate as u64 / 1_000_000) as usize;
    }
    fn render(&mut self, out: &mut [f32]) {
        out.fill(0.);
        if !self.control.active.load(Relaxed) {
            return;
        }
        let pair = self.converted.as_ref().unwrap_or(&self.clip.samples);
        let len = pair[0].len() / 2;
        if len == 0 {
            return;
        }
        let seek = self.control.seek.swap(u32::MAX, Relaxed);
        if seek != u32::MAX {
            self.cursor = (seek as u64 * self.rate as u64 / 1_000_000) as usize;
            self.gain = 0.;
        }
        let target = f32::from(self.control.wet.load(Relaxed));
        let volume = f32::from_bits(self.control.level.load(Relaxed));
        let delta = 40. / self.rate as f32;
        for frame in out.chunks_exact_mut(self.channels) {
            if self.cursor >= len {
                self.cursor = 0
            }
            self.mix += (target - self.mix).clamp(-delta, delta);
            self.gain += (volume - self.gain).clamp(-delta, delta);
            let edge = self.cursor.min(len - 1 - self.cursor) as f32;
            let gain = self.gain * (edge * 200. / self.rate as f32).min(1.);
            let channel = |i: usize| {
                let index = 2 * self.cursor + i;
                (gain * (pair[0][index] * (1. - self.mix) + pair[1][index] * self.mix))
                    .clamp(-1., 1.)
            };
            if self.channels == 1 {
                frame[0] = (channel(0) + channel(1)) * 0.5;
            } else {
                frame[0] = channel(0);
                frame[1] = channel(1)
            }
            self.cursor += 1;
        }
        self.control.position.store(
            (self.cursor as u64 * 1_000_000 / self.rate as u64) as u32,
            Relaxed,
        );
    }
}

enum Job {
    Signal,
    Pick,
    Change(Box<EqSettings>),
    Transport,
    Test,
}
enum Event {
    Ready(Arc<Pair>),
    Cancel,
    DeviceError,
    FileError,
    Report(Report),
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Report {
    pub count: usize,
    pub deviation: f64,
    pub mismatch: f64,
    pub peak: f64,
    pub null: f64,
}

pub fn diagnostics() -> Report {
    use crate::eq::{BANDS, engine::Mode};
    let mut r = Report::default();
    let source = Source::signal();
    for bands_db in PRESETS {
        let mut settings = EqSettings {
            on: true,
            bands_db,
            ..Default::default()
        };
        for rate in [44100, 48000, 96000] {
            let mut impulse = vec![0.; rate as usize];
            impulse[0] = 1.;
            clip::process(&mut impulse, settings, rate);
            for (hz, expected) in BANDS.into_iter().zip(bands_db) {
                let w = std::f64::consts::TAU * hz as f64 / rate as f64;
                let (mut x, mut y) = (0., 0.);
                for (i, &sample) in impulse.iter().step_by(2).enumerate() {
                    let (s, c) = (w * i as f64).sin_cos();
                    x += sample * c;
                    y += sample * s;
                }
                r.deviation = r
                    .deviation
                    .max((20. * x.hypot(y).log10() - expected as f64).abs());
            }
            r.count += 1;
        }
        for mode in [Mode::Studio, Mode::Immersive] {
            settings.engine.mode = mode;
            if let Some(pair) = Pair::make(&source, settings) {
                let [a, b] = pair.levels;
                r.mismatch = r.mismatch.max((20. * (a.rms / b.rms).log10()).abs());
                r.peak = r.peak.max(a.peak.max(b.peak));
                if bands_db == [0.; 10] && mode == Mode::Studio {
                    for (a, b) in pair.samples[0].iter().zip(&pair.samples[1]) {
                        r.null = r.null.max((a - b).abs() as f64);
                    }
                }
                r.count += 1;
            }
        }
    }
    r
}

fn worker(
    ctx: egui::Context,
    rx: mpsc::Receiver<Job>,
    tx: mpsc::Sender<Event>,
    control: Arc<Controls>,
    mut settings: EqSettings,
    device: Option<String>,
    buffer_ms: u32,
) {
    let mut source = Source::signal();
    let mut clip = None;
    let mut stream: Option<Output<Reader>> = None;
    let send = |event| {
        let _ = tx.send(event);
        ctx.request_repaint();
    };
    loop {
        let job = if stream.is_some() {
            match rx.recv_timeout(Duration::from_millis(300)) {
                Ok(j) => j,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) => {
                    if stream.as_ref().is_some_and(|s| s.failed()) {
                        stream = None;
                        control.active.store(false, Relaxed);
                        send(Event::DeviceError);
                    }
                    continue;
                }
            }
        } else if let Ok(j) = rx.recv() {
            j
        } else {
            break;
        };
        let transport = matches!(job, Job::Transport);
        let mut new = None;
        match job {
            Job::Pick => {
                stream = None;
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Audio", &["flac", "mp3", "ogg", "wav"])
                    .pick_file()
                else {
                    send(Event::Cancel);
                    continue;
                };
                new = Source::load(&path);
                if new.is_none() {
                    send(Event::FileError);
                    continue;
                }
            }
            Job::Signal => new = Some(Source::signal()),
            Job::Change(eq) => settings = *eq,
            Job::Test => {
                send(Event::Report(diagnostics()));
                continue;
            }
            Job::Transport => {}
        }
        if !transport {
            let Some(pair) = Pair::make(new.as_ref().unwrap_or(&source), settings).map(Arc::new)
            else {
                send(Event::FileError);
                continue;
            };
            stream = None;
            if let Some(s) = new {
                source = s;
                control.position.store(0, Relaxed);
                control.seek.store(0, Relaxed);
            }
            clip = Some(pair.clone());
            send(Event::Ready(pair));
        }
        if !control.active.load(Relaxed) {
            stream = None;
        } else if let Some(pair) = clip.as_ref()
            && stream.is_none()
        {
            let opts = crate::sink::listening_options(device.as_deref(), buffer_ms, pair.rate);
            if let Ok(mut device) = Output::open(opts, Reader::new(pair.clone(), control.clone())) {
                device.resume();
                stream = Some(device);
            } else {
                control.active.store(false, Relaxed);
                send(Event::DeviceError);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    A,
    B,
    X,
}

pub struct Lab {
    tx: mpsc::Sender<Job>,
    rx: mpsc::Receiver<Event>,
    control: Arc<Controls>,
    pub clip: Option<Arc<Pair>>,
    settings: EqSettings,
    changed: Option<Instant>,
    busy: bool,
    pub error: Option<bool>,
    pub report: Option<Report>,
    pub testing: bool,
    pub measuring: bool,
    pub side: Side,
    pub blind: Option<bool>,
    pub result: Option<bool>,
    pub volume: f32,
    pub last_volume: f32,
    pub spectrum: crate::sound::Spectrum,
    response: Option<([f32; 10], [f32; 257])>,
}
impl Drop for Lab {
    fn drop(&mut self) {
        self.control.active.store(false, Relaxed);
    }
}
impl Lab {
    pub fn new(
        ctx: &egui::Context,
        settings: EqSettings,
        device: Option<String>,
        buffer_ms: u32,
    ) -> Self {
        let (tx, jobs) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let control = Arc::new(Controls::default());
        control.level.store(0.25f32.to_bits(), Relaxed);
        control.wet.store(true, Relaxed);
        let ctx = ctx.clone();
        let c = control.clone();
        let spawned = std::thread::Builder::new()
            .name("listening-room".into())
            .spawn(move || worker(ctx, jobs, events, c, settings, device, buffer_ms))
            .is_ok();
        let busy = spawned && tx.send(Job::Signal).is_ok();
        Self {
            tx,
            rx,
            control,
            clip: None,
            settings,
            changed: None,
            busy,
            error: (!busy).then_some(true),
            report: None,
            testing: false,
            measuring: false,
            side: Side::B,
            blind: None,
            result: None,
            volume: 0.25,
            last_volume: 0.25,
            spectrum: Default::default(),
            response: None,
        }
    }
    pub fn tick(&mut self, ctx: &egui::Context, settings: EqSettings) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Ready(pair) => {
                    self.clip = Some(pair);
                    self.error = None;
                    self.busy = false
                }
                Event::FileError => {
                    self.error = Some(false);
                    self.busy = false
                }
                Event::DeviceError => self.error = Some(true),
                Event::Cancel => self.busy = false,
                Event::Report(r) => {
                    self.report = Some(r);
                    self.testing = false
                }
            }
        }
        if self.settings != settings {
            self.settings = settings;
            self.changed = Some(Instant::now());
            self.reset_blind();
        }
        if let Some(at) = self.changed
            && !self.busy
        {
            let delay = Duration::from_millis(90).saturating_sub(at.elapsed());
            if delay.is_zero() {
                self.busy = self.tx.send(Job::Change(Box::new(settings))).is_ok();
                self.changed = None;
            } else {
                ctx.request_repaint_after(delay)
            }
        }
        if self.playing() {
            ctx.request_repaint_after(Duration::from_millis(16))
        }
    }
    /// The analyser repaints at playback cadence. Recompute the stationary
    /// EQ only when a control or its animation actually changes.
    pub fn response(&mut self, bands_db: [f32; 10]) -> &[f32; 257] {
        let cached = self.response.get_or_insert(([f32::NAN; 10], [0.; 257]));
        if cached.0 != bands_db {
            let curve = EqSettings {
                on: true,
                bands_db,
                ..Default::default()
            }
            .curve();
            cached.0 = bands_db;
            cached.1 = std::array::from_fn(|i| curve.db_at(20. * 1000f32.powf(i as f32 / 256.)));
        }
        &cached.1
    }
    pub fn ready(&self) -> bool {
        !self.busy && self.changed.is_none()
    }
    pub fn playing(&self) -> bool {
        self.control.active.load(Relaxed)
    }
    pub fn time(&self) -> f32 {
        self.control.position.load(Relaxed) as f32 / 1e6
    }
    pub fn seek(&self, seconds: f32) {
        let value = (seconds * 1e6) as u32;
        self.control.position.store(value, Relaxed);
        self.control.seek.store(value, Relaxed);
    }
    pub fn set_volume(&mut self, value: f32) {
        if self.volume > 0. {
            self.last_volume = self.volume
        }
        self.volume = value.clamp(0., 1.);
        self.control.level.store(self.volume.to_bits(), Relaxed);
    }
    pub fn toggle(&mut self) {
        if self.clip.is_none() || (!self.playing() && !self.ready()) {
            return;
        }
        self.control.active.fetch_xor(true, Relaxed);
        if self.error == Some(true) {
            self.error = None
        }
        if self.tx.send(Job::Transport).is_err() {
            self.error = Some(true);
            self.control.active.store(false, Relaxed)
        }
    }
    pub fn load(&mut self, file: bool) {
        if !self.ready() {
            return;
        }
        self.control.active.store(false, Relaxed);
        self.reset_blind();
        self.busy = self
            .tx
            .send(if file { Job::Pick } else { Job::Signal })
            .is_ok();
    }
    pub fn test(&mut self) {
        if !self.testing {
            self.testing = self.tx.send(Job::Test).is_ok();
        }
    }
    pub fn reset_blind(&mut self) {
        self.blind = None;
        self.result = None;
        self.switch(Side::B);
    }
    pub fn switch(&mut self, side: Side) {
        if side == Side::X && self.blind.is_none() {
            self.blind = Some(rand::random());
            self.result = None
        }
        self.side = side;
        self.control.wet.store(
            match side {
                Side::A => false,
                Side::B => true,
                Side::X => self.blind.unwrap_or_default(),
            },
            Relaxed,
        );
    }
    pub fn guess(&mut self, b: bool) {
        if let Some(answer) = self.blind.take() {
            self.result = Some(answer == b);
            self.switch(if answer { Side::B } else { Side::A });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matched() {
        let r = diagnostics();
        println!("lab: {r:?}");
        assert_eq!(r.count, 20);
        assert_eq!(r.null, 0.);
        assert!(r.mismatch < 0.00001);
        assert!(r.peak < 0.708);
        assert!(r.deviation < 0.15);
    }
    #[test]
    fn output_is_continuous_across_ab_and_rates() {
        let source = Source::signal();
        let settings = EqSettings {
            on: true,
            bands_db: PRESETS[0],
            ..Default::default()
        };
        let p = Arc::new(Pair::make(&source, settings).unwrap());
        let c = Arc::new(Controls::default());
        c.active.store(true, Relaxed);
        c.level.store(1f32.to_bits(), Relaxed);
        let mut r = Reader::new(p, c.clone());
        r.configure(48000, 2);
        let mut b = [0.; 4800];
        r.render(&mut b);
        assert_eq!(r.cursor, 2400);
        c.wet.store(true, Relaxed);
        r.render(&mut b);
        assert_eq!(r.cursor, 4800);
        assert_eq!(r.mix, 1.);
        r.configure(44100, 2);
        r.render(&mut b);
        assert!(b.iter().all(|v| v.is_finite() && v.abs() < 1.));
        assert!(b.iter().any(|&v| v != 0.));
        c.active.store(false, Relaxed);
        r.render(&mut b);
        assert_eq!(b, [0.; 4800]);
    }
}
