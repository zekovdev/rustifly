//! Native-rate audio modes. Device profiles are supplied by the listener.
//! The streaming backend, format negotiation and output fader stay independent.
use super::{Biquad, RANGE_DB};
use serde::{Deserialize, Serialize};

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Correction {
    pub preamp: f32,
    pub filters: [Peak; FILTERS],
}

impl Correction {
    pub fn clean(self) -> Self {
        Self {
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
}
impl Default for Engine {
    fn default() -> Self {
        Self {
            mode: Mode::Studio,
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
        }
    }
}
impl Engine {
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
        self
    }
    pub(super) fn append(
        &self,
        bank: &mut Vec<Biquad>,
        rate: f64,
        on: bool,
        correction: Option<Correction>,
    ) -> f64 {
        if self.mode == Mode::Pure {
            return 0.;
        }
        if on && self.graphic_on {
            let n = CENTRES.partition_point(|&hz| f64::from(hz) < rate * 0.49);
            super::solved(&CENTRES[..n], &self.graphic, rate, 1. / 3., bank);
        }
        if on && self.parametric_on {
            for p in self.parametric {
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
        if let Some(profile) = correction.filter(|_| self.correction_on) {
            for p in profile.filters {
                p.append(rate, bank);
            }
            return f64::from(profile.preamp);
        }
        0.
    }
}

/// A shared, smoothed level detector controls both low-frequency channels.
/// The side path adds only the high-passed L-R component, never the centre.
pub(super) struct Space {
    low: [f64; 2],
    low_side: f64,
    high: [f64; 2],
    envelope: f64,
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
        if e.mode != Mode::Immersive || (e.bass == 0. && e.width == 0. && e.loudness == 0.) {
            return None;
        }
        let pole = |hz: f64| 1. - (-std::f64::consts::TAU * hz / rate).exp();
        let mut s = Self {
            low: [0.; 2],
            high: [0.; 2],
            low_side: 0.,
            envelope: 0.,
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
        self.low = [0.; 2];
        self.high = [0.; 2];
        self.low_side = 0.;
        self.envelope = 0.;
        self.compensation = self.target;
    }
    #[inline]
    pub(super) fn run(&mut self, frame: &mut [f64; 2]) {
        let side = (frame[0] - frame[1]) * 0.5;
        self.low_side += (side - self.low_side) * self.side_k;
        let extra = (side - self.low_side) * self.width;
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
        let bass = (self.bass + self.compensation * 0.55) * (1. - 1.8 * self.envelope).max(0.);
        for (c, sample) in frame.iter_mut().enumerate() {
            *sample += self.low[c] * bass + (*sample - self.high[c]) * self.compensation * 0.22;
        }
        frame[0] += extra;
        frame[1] -= extra;
    }
}
