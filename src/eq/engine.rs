//! Native-rate audio modes. Device profiles can be imported or selected by ear.
//! The streaming backend, format negotiation and output fader stay independent.
use super::{
    Biquad, RANGE_DB,
    presets::{Fine, Focus, Relief},
};
use serde::{Deserialize, Serialize};
use std::f32::consts::FRAC_1_SQRT_2;

pub const CENTRES: [f32; 31] = [
    20., 25., 31.5, 40., 50., 63., 80., 100., 125., 160., 200., 250., 315., 400., 500., 630., 800.,
    1000., 1250., 1600., 2000., 2500., 3150., 4000., 5000., 6300., 8000., 10000., 12500., 16000.,
    20000.,
];
pub const FILTERS: usize = 10;
pub(super) const CAPACITY: usize = super::BANDS.len() + CENTRES.len() + FILTERS * 2 + 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Pure,
    #[default]
    Studio,
    Immersive,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Peak {
    pub hz: f32,
    pub db: f32,
    pub q: f32,
}
impl Default for Peak {
    fn default() -> Self {
        Self {
            hz: 1000.,
            db: 0.,
            q: 1.,
        }
    }
}

fn finite(v: f32, lo: f32, hi: f32, default: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        default
    }
}

impl Peak {
    pub fn clean(self) -> Self {
        Self {
            hz: finite(self.hz, 20., 20000., 1000.),
            db: finite(self.db, -RANGE_DB, RANGE_DB, 0.),
            q: finite(self.q, 0.2, 20., 1.),
        }
    }
    fn append(self, rate: f64, bank: &mut Vec<Biquad>) {
        let freq = f64::from(self.hz);
        if self.db == 0. || freq >= 0.5 * rate {
            return;
        }
        let (sin, cos) = (std::f64::consts::TAU * freq / rate).sin_cos();
        let a = 10f64.powf(f64::from(self.db) / 40.);
        let alpha = sin / (2. * f64::from(self.q));
        let a0 = 1. + alpha / a;
        bank.push(Biquad {
            sample_rate: rate,
            delta: alpha * (a - a.recip()) / a0,
            a1: -2. * cos / a0,
            a2: (1. - alpha / a) / a0,
            ..Default::default()
        });
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Peak,
    LowShelf,
    HighShelf,
}

/// One point of the Tune page.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub on: bool,
    pub kind: Kind,
    pub hz: f32,
    pub db: f32,
    pub q: f32,
}
impl Default for Filter {
    fn default() -> Self {
        Self::new(false, Kind::Peak, 1000., 0., FRAC_1_SQRT_2)
    }
}

impl Filter {
    const fn new(on: bool, kind: Kind, hz: f32, db: f32, q: f32) -> Self {
        Self {
            on,
            kind,
            hz,
            db,
            q,
        }
    }
    fn clean(self) -> Self {
        let peak = Peak {
            hz: self.hz,
            db: self.db,
            q: self.q,
        }
        .clean();
        Self {
            hz: peak.hz,
            db: peak.db,
            q: peak.q,
            ..self
        }
    }
    fn append(self, rate: f64, bank: &mut Vec<Biquad>) {
        if !self.on {
            return;
        }
        let (hz, db, q) = (self.hz, self.db, self.q);
        if self.kind == Kind::Peak {
            Peak { hz, db, q }.append(rate, bank);
        } else if db != 0. && f64::from(hz) < 0.5 * rate {
            bank.push(Biquad::shelf(
                self.kind == Kind::HighShelf,
                hz.into(),
                q.into(),
                db.into(),
                rate,
            ));
        }
    }
}

/// Boosts down here carry the energy that overloads an output.
fn mark_boost(hz: f32, db: f32, filters: &mut [Biquad]) {
    for filter in filters {
        filter.boost = hz <= 160. && db > 0.;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Loudness {
    Quiet,
    #[default]
    Balanced,
    Loud,
}

/// A sound of its own beside the three modes: ten free filters and three
/// broad controls. While it is on, no other curve or effect is added.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tune {
    pub on: bool,
    /// The curve alone; the stage and the level have their own switches.
    pub eq: bool,
    pub filters: [Filter; FILTERS],
    pub bass: f32,
    pub voice: f32,
    pub treble: f32,
    pub spatial: bool,
    /// Virtual speakers for headphones, or a wider stage for real ones.
    pub headphones: bool,
    /// Degrees from the front to each virtual speaker.
    pub angle: f32,
    pub strength: f32,
    pub width: f32,
    pub smart: bool,
    pub level: f32,
    pub loudness: Loudness,
}
impl Default for Tune {
    fn default() -> Self {
        Self::ZEKOVDEV
    }
}

impl Tune {
    /// zekovdev's own tuning for music.
    pub const ZEKOVDEV: Self = Self {
        on: false,
        eq: true,
        filters: [
            Filter::new(true, Kind::LowShelf, 60., 7., 0.7),
            Filter::new(true, Kind::Peak, 105., 1.5, 1.),
            Filter::new(true, Kind::Peak, 650., 1.5, 1.),
            Filter::new(true, Kind::Peak, 6000., -3., 3.),
            Filter::new(true, Kind::Peak, 8000., -5., 2.),
            Filter::new(true, Kind::Peak, 200., -3., 1.),
            Filter::new(true, Kind::HighShelf, 12000., -2., 0.7),
            Filter::new(false, Kind::Peak, 4000., 0., FRAC_1_SQRT_2),
            Filter::new(false, Kind::Peak, 8000., 0., FRAC_1_SQRT_2),
            Filter::new(false, Kind::Peak, 16000., 0., FRAC_1_SQRT_2),
        ],
        bass: 12.,
        voice: 0.,
        treble: 0.,
        spatial: false,
        headphones: true,
        angle: 30.,
        strength: 0.5,
        width: 0.3,
        smart: false,
        level: 0.5,
        loudness: Loudness::Balanced,
    };

    /// Ten bells on the usual bands, an octave wide.
    pub fn bands(bands_db: [f32; FILTERS]) -> Self {
        let mut tuning = Self {
            bass: 0.,
            ..Self::ZEKOVDEV
        };
        for ((filter, hz), db) in tuning.filters.iter_mut().zip(super::BANDS).zip(bands_db) {
            *filter = Filter::new(true, Kind::Peak, hz, db, 1.41);
        }
        tuning
    }

    /// This curve with the switches, stage and level of `other`.
    pub fn curve_for(self, other: Self) -> Self {
        Self {
            filters: self.filters,
            bass: self.bass,
            voice: self.voice,
            treble: self.treble,
            ..other
        }
    }

    pub fn clean(self) -> Self {
        let level = |db| finite(db, -RANGE_DB, RANGE_DB, 0.);
        Self {
            filters: self.filters.map(Filter::clean),
            bass: level(self.bass),
            voice: level(self.voice),
            treble: level(self.treble),
            angle: finite(self.angle, 10., 90., 30.),
            strength: finite(self.strength, 0., 1., 0.5),
            width: finite(self.width, 0., 1., 0.3),
            level: finite(self.level, 0., 1., 0.5),
            ..self
        }
    }

    fn append(&self, rate: f64, bank: &mut Vec<Biquad>) {
        for filter in self.filters {
            let from = bank.len();
            filter.append(rate, bank);
            if filter.kind != Kind::HighShelf {
                mark_boost(filter.hz, filter.db, &mut bank[from..]);
            }
        }
        // The bass bell follows a measured curve. Voice and treble have the
        // same width, placed by ear.
        for (hz, db) in [(80., self.bass), (2000., self.voice), (8000., self.treble)] {
            let from = bank.len();
            Peak { hz, db, q: 0.7 }.append(rate, bank);
            mark_boost(hz, db, &mut bank[from..]);
        }
    }

    /// The response without any level adjustment, for drawing.
    pub(crate) fn curve(self, rate: u32) -> super::Curve {
        let mut filters = Vec::with_capacity(FILTERS + 3);
        self.append(rate.into(), &mut filters);
        super::Curve {
            preamp_db: 0.,
            filters,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Correction {
    // Keep an imported measurement intact while auditioning general presets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relief: Option<Relief>,
    pub preamp: f32,
    pub filters: [Peak; FILTERS],
}

impl Correction {
    pub fn active(self) -> Self {
        match self.relief {
            Some(preset) => Self {
                filters: preset.peaks(),
                ..Default::default()
            },
            None => self,
        }
    }

    pub fn clean(self) -> Self {
        Self {
            relief: self.relief,
            preamp: finite(self.preamp, -36., 0., 0.),
            filters: self.filters.map(Peak::clean),
        }
    }
    /// Accept only complete supported profiles. A silently dropped shelf
    /// would turn a measured correction into a different curve.
    pub fn parse(text: &str) -> Option<Self> {
        if text.len() > 16384 {
            return None;
        }
        let mut profile = Self::default();
        let mut preamp = false;
        let mut count = 0;
        for line in text.lines() {
            let line = line.split('#').next()?.trim();
            if line.is_empty() {
                continue;
            }
            let parts: Vec<_> = line.split_ascii_whitespace().collect();
            let (hz, db, q) = match parts.as_slice() {
                ["Preamp:", val, "dB"] if !preamp => {
                    preamp = true;
                    profile.preamp = val.parse().ok()?;
                    continue;
                }
                [
                    "Filter",
                    _,
                    "ON",
                    "PK",
                    "Fc",
                    hz,
                    "Hz",
                    "Gain",
                    db,
                    "dB",
                    "Q",
                    q,
                ] => (*hz, *db, *q),
                ["Filter", _, "OFF", ..] => continue,
                [hz, db, q] => (*hz, *db, *q),
                _ => return None,
            };
            *profile.filters.get_mut(count)? = Peak {
                hz: hz.parse().ok()?,
                db: db.parse().ok()?,
                q: q.parse().ok()?,
            };
            count += 1;
        }
        (count > 0 && profile == profile.clean()).then_some(profile)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Engine {
    pub mode: Mode,
    // Presets overlay the last manual curves. Old profiles stay manual.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fine: Option<Fine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<Focus>,
    pub graphic: [f32; 31],
    pub graphic_on: bool,
    pub parametric: [Peak; FILTERS],
    pub parametric_on: bool,
    pub correction_on: bool,
    pub effects: [bool; 4],
    pub bass: f32,
    pub width: f32,
    pub presence: f32,
    pub loudness: f32,
    #[serde(alias = "sonar")]
    pub tune: Tune,
}
impl Default for Engine {
    fn default() -> Self {
        Self {
            mode: Mode::Studio,
            fine: None,
            focus: None,
            graphic: [0.; 31],
            graphic_on: true,
            parametric: super::BANDS.map(|hz| Peak {
                hz,
                ..Default::default()
            }),
            parametric_on: true,
            correction_on: true,
            effects: [true; 4],
            bass: 0.48,
            width: 0.32,
            presence: 0.4,
            loudness: 0.35,
            tune: Tune::default(),
        }
    }
}
impl Engine {
    /// Whether the sound passes through untouched.
    pub fn pure(&self) -> bool {
        self.mode == Mode::Pure && !self.tune.on
    }

    pub(super) fn effective(mut self) -> Self {
        for (on, value) in self.effects.into_iter().zip([
            &mut self.bass,
            &mut self.width,
            &mut self.presence,
            &mut self.loudness,
        ]) {
            if !on {
                *value = 0.;
            }
        }
        self
    }

    pub fn clean(mut self) -> Self {
        self.graphic = self.graphic.map(|v| finite(v, -RANGE_DB, RANGE_DB, 0.));
        self.parametric = self.parametric.map(Peak::clean);
        for value in [
            &mut self.bass,
            &mut self.width,
            &mut self.presence,
            &mut self.loudness,
        ] {
            *value = finite(*value, 0., 1., 0.);
        }
        self.tune = self.tune.clean();
        self
    }
    /// Resolve only the requested editor. Its own switch can be off during
    /// preview, but preceding stages must honour their actual bypass state.
    pub(crate) fn editor(mut self, ten: &[f32; 10], rate: u32, param: bool) -> Self {
        let rate = f64::from(rate);
        if (param && self.focus.is_some()) || (!param && self.fine.is_some()) {
            let mut bank = Vec::with_capacity(CAPACITY);
            super::write_chain(ten, rate, &mut bank);
            if param && self.graphic_on {
                self.append_graphic(&mut bank, rate, ten);
            }
            if let Some(preset) = self.focus.filter(|_| param) {
                self.parametric = preset.peaks(&bank);
            } else if let Some(preset) = self.fine {
                self.graphic = preset.gains(ten, &bank, rate);
            }
        }
        self.fine = None;
        self.focus = None;
        self
    }

    fn append_graphic(&self, bank: &mut Vec<Biquad>, rate: f64, ten: &[f32; 10]) {
        let n = CENTRES.partition_point(|&hz| f64::from(hz) < rate * 0.49);
        let gains = self.fine.map(|preset| preset.gains(ten, bank, rate));
        super::solved(
            &CENTRES[..n],
            gains.as_ref().unwrap_or(&self.graphic),
            rate,
            1. / 3.,
            bank,
        );
    }

    pub(super) fn append(
        &self,
        bank: &mut Vec<Biquad>,
        rate: f64,
        on: bool,
        ten: &[f32; 10],
        correction: Option<Correction>,
    ) -> f64 {
        if self.pure() {
            return 0.;
        }
        if self.tune.on {
            if on && self.tune.eq {
                self.tune.append(rate, bank);
            }
            return self.append_correction(bank, rate, correction);
        }
        if on && self.graphic_on {
            self.append_graphic(bank, rate, ten);
        }
        if on && self.parametric_on {
            let filters = self
                .focus
                .map(|preset| preset.peaks(bank))
                .unwrap_or(self.parametric);
            for p in filters {
                p.append(rate, bank);
            }
        }
        if self.mode == Mode::Immersive && self.effects[2] {
            Peak {
                hz: 2800.,
                db: 2.5 * self.presence,
                q: 0.75,
            }
            .append(rate, bank);
        }
        self.append_correction(bank, rate, correction)
    }

    fn append_correction(
        &self,
        bank: &mut Vec<Biquad>,
        rate: f64,
        correction: Option<Correction>,
    ) -> f64 {
        if let Some(profile) = correction.filter(|_| self.correction_on) {
            let profile = profile.active();
            for p in profile.filters {
                p.append(rate, bank);
            }
            return f64::from(profile.preamp);
        }
        0.
    }
}

/// Short audio windows drive the controls independently of device packet size.
/// No buffered audio or extra lookahead. Both channels use the same attack gain.
#[derive(Default)]
struct Detail {
    count: u32,
    mid_energy: f64,
    side_energy: f64,
    voice_energy: f64,
    bed: f64,
    peak: f64,
    target: [f64; 3],
    current: [f64; 3],
    voice_state: [f64; 2],
    average: [f64; 3],
}

impl Detail {
    fn update(&mut self, frames: u32) {
        // Avoid subnormal arithmetic after an isolated attack decays.
        // Only clear detector state, never the incoming audio.
        for value in self
            .current
            .iter_mut()
            .chain(&mut self.average)
            .chain(&mut self.voice_state)
        {
            if value.abs() < 1e-100 {
                *value = 0.;
            }
        }
        let energy = self.mid_energy + self.side_energy;
        // Estimate balance over ~50 ms rather than tracking individual cycles.
        for (mean, value) in
            self.average
                .iter_mut()
                .zip([self.mid_energy, self.side_energy, self.voice_energy])
        {
            *mean += (value - *mean) * 0.04;
        }
        let [mid, sides, voice] = self.average;
        // Suppress extra widening on already side-heavy recordings. The
        // original stereo signal is never narrowed.
        let side = sides / (sides + mid + 1e-14);
        self.target[0] = ((side - 0.35) * 2.).clamp(0., 1.);
        // Back off on dense upper mids. Avoid adding centre information
        // to an isolated left or right channel.
        let density = voice / (mid + 1e-14);
        self.target[1] = (1. - 2. * side).max(0.) * (1. - 1.25 * density).max(0.);
        // Compare a 2 ms burst to the previous ~80 ms. Require energy
        // well above a steady sinusoid and leave full-scale attacks alone.
        let power = energy / f64::from(frames);
        self.target[2] = if self.bed > 1e-9 {
            ((power / self.bed - 3.) * 0.2).clamp(0., 1.) * ((0.9 - self.peak) * 3.).clamp(0., 1.)
        } else {
            0.
        };
        if self.bed < 1e-9 {
            self.bed = power;
        } else {
            self.bed += (power - self.bed) * 0.025;
        }
        self.mid_energy = 0.;
        self.side_energy = 0.;
        self.voice_energy = 0.;
        self.peak = 0.;
        self.count = 0;
    }
}

/// A shared, smoothed level detector controls both low-frequency channels.
/// The side path adds only the high-passed L-R component, never the centre.
pub(super) struct Space {
    detail: Detail,
    window: u32,
    presence: f64,
    voice_k: [f64; 3],
    smooth: f64,
    onset: f64,
    low: [f64; 2],
    low_side: f64,
    high: [f64; 2],
    envelope: f64,
    level: [f64; 2],
    level_k: f64,
    bass: f64,
    width: f64,
    amount: f64,
    compensation: f64,
    target: f64,
    low_k: f64,
    side_k: f64,
    high_k: f64,
    attack: f64,
    release: f64,
}
impl Space {
    pub(super) fn new(e: Engine, rate: f64, volume: f64) -> Option<Self> {
        let e = e.effective();
        if e.mode != Mode::Immersive
            || e.tune.on
            || (e.bass == 0. && e.width == 0. && e.loudness == 0. && e.presence == 0.)
        {
            return None;
        }
        let pole = |hz: f64| 1. - (-std::f64::consts::TAU * hz / rate).exp();
        // Unity-peak band pass, Q = 0.9. Both DC and Nyquist have zero gain.
        let (sin, cos) = (std::f64::consts::TAU * (2200. / rate).min(0.4)).sin_cos();
        let alpha = sin / 1.8;
        let norm = (1. + alpha).recip();
        let mut s = Self {
            detail: Detail::default(),
            window: (0.002 * rate).round().max(1.) as u32,
            presence: f64::from(e.presence),
            voice_k: [alpha * norm, 2. * cos * norm, (alpha - 1.) * norm],
            smooth: pole(3.),
            onset: pole(180.),
            low: [0.; 2],
            high: [0.; 2],
            low_side: 0.,
            envelope: 0.,
            level: [0.; 2],
            level_k: pole(10.),
            bass: f64::from(e.bass) * 0.85,
            width: f64::from(e.width) * 0.45,
            amount: f64::from(e.loudness),
            compensation: 0.,
            target: 0.,
            low_k: pole(74.),
            side_k: pole(240.),
            high_k: pole(5200.),
            attack: pole(32.),
            release: pole(1.45),
        };
        s.volume(volume);
        s.compensation = s.target;
        Some(s)
    }
    pub(super) fn volume(&mut self, volume: f64) {
        self.target = (1. - volume.clamp(0., 1.).sqrt()) * self.amount;
    }
    pub(super) fn reset(&mut self) {
        self.detail = Detail::default();
        self.low = [0.; 2];
        self.high = [0.; 2];
        self.low_side = 0.;
        self.envelope = 0.;
        self.level = [0.; 2];
        self.compensation = self.target;
    }
    #[inline]
    pub(super) fn run(&mut self, frame: &mut [f64; 2]) {
        let side = (frame[0] - frame[1]) * 0.5;
        self.low_side += (side - self.low_side) * self.side_k;
        let mut extra = (side - self.low_side) * self.width;
        if self.width > 0. || self.presence > 0. {
            let mid = (frame[0] + frame[1]) * 0.5;
            let d = &mut self.detail;
            let input = mid * self.voice_k[0];
            let voice = input + d.voice_state[0];
            d.voice_state = [
                d.voice_state[1] + self.voice_k[1] * voice,
                self.voice_k[2] * voice - input,
            ];
            d.mid_energy += mid * mid;
            d.side_energy += side * side;
            d.voice_energy += voice * voice;
            d.peak = d.peak.max(mid.abs() + side.abs());
            d.count += 1;
            if d.count == self.window {
                d.update(self.window);
            }
            d.current[0] += (d.target[0] - d.current[0]) * self.smooth;
            d.current[1] += (d.target[1] - d.current[1]) * self.smooth;
            let k = if d.target[2] > d.current[2] {
                self.onset
            } else {
                self.attack
            };
            d.current[2] += (d.target[2] - d.current[2]) * k;
            extra *= 1. - d.current[0];
            let clarity = voice * d.current[1] * self.presence * 0.32;
            let punch = d.current[2] * self.presence * 0.24;
            for sample in &mut *frame {
                *sample += clarity + *sample * punch;
            }
        }
        for (c, &sample) in frame.iter().enumerate() {
            self.low[c] += (sample - self.low[c]) * self.low_k;
            self.high[c] += (sample - self.high[c]) * self.high_k;
        }
        let peak = self.low[0].abs().max(self.low[1].abs());
        self.envelope += (peak - self.envelope)
            * if peak > self.envelope {
                self.attack
            } else {
                self.release
            };
        self.compensation += (self.target - self.compensation) * self.release;
        // Rectification leaves a twice-frequency ripple. Feeding it directly
        // into the gain creates a third harmonic even on a steady bass note.
        // Smooth only the control signal. Keep the original fast attack as
        // a hard floor for detection so a transient never gets extra boost.
        self.level[0] += (self.envelope - self.level[0]) * self.level_k;
        self.level[1] += (self.level[0] - self.level[1]) * self.level_k;
        let level = self.envelope.max(self.level[1] * 1.035);
        let bass = (self.bass + self.compensation * 0.55) * (1. - 1.8 * level).max(0.);
        for (c, sample) in frame.iter_mut().enumerate() {
            *sample += self.low[c] * bass + (*sample - self.high[c]) * self.compensation * 0.22;
        }
        frame[0] += extra;
        frame[1] -= extra;
    }
}
