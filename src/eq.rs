//! Rustifly audio engine for local playback.
//!
//! Each band is a second-order peaking filter. Bands and preamp range from -12
//! to +12 dB. The UI writes settings behind a mutex; the player reads them once
//! per packet, rebuilds filters only after changes, and blends old into new so
//! that nothing clicks.
//!
//! This stage does not clip boosted samples. `sound::Tapped` limits the signal
//! later, after accounting for output volume.

use std::sync::{Arc, Mutex};

use librespot_playback::{NUM_CHANNELS, SAMPLE_RATE};

pub mod engine;
#[cfg(test)]
mod engine_tests;
mod field;
mod guard;
pub mod presets;

/// The centre frequencies in hertz, an octave apart as ISO 266 has them, so
/// every band covers as much music as the next.
pub const BANDS: [f32; 10] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
/// Each band's width between its half-gain points, in octaves: a little over
/// the spacing, so neighbours join into one smooth curve.
const WIDTH: f64 = 1.2;
/// How far a band goes either way, in decibels.
pub const RANGE_DB: f32 = 12.0;
/// Skip an entire curve when all controls are within the UI dead band.
const FLAT: f32 = 0.05;
/// How far the solved gains may go past the sliders while making the
/// combined response meet them; a guard, not a target.
const SOLVED_LIMIT: f64 = 36.0;

/// Equalizer, preamp, balance, and mono settings.
///
/// Balance and mono apply even when the equalizer is off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqSettings {
    pub engine: engine::Engine,
    pub correction: Option<engine::Correction>,
    pub on: bool,
    /// Twelve decibels either way, like the bands.
    pub preamp_db: f32,
    pub bands_db: [f32; 10],
    /// -1 is all left, 1 all right.
    pub balance: f32,
    pub mono: bool,
    /// Turns the whole signal down by as much as the curve makes music louder
    /// overall, so a boost changes the sound and not the volume.
    pub headroom: bool,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            engine: engine::Engine::default(),
            correction: None,
            on: false,
            preamp_db: 0.0,
            bands_db: [0.0; 10],
            balance: 0.0,
            mono: false,
            headroom: false,
        }
    }
}

impl EqSettings {
    /// Studio voicing is independent of the listener's output calibration,
    /// accessibility controls and choice of streaming format.
    pub(crate) fn signature(self) -> Self {
        Self {
            engine: engine::Engine {
                correction_on: self.engine.correction_on,
                // The tuning of the Tune page is the user's own work.
                tune: engine::Tune {
                    on: false,
                    ..self.engine.tune
                },
                ..Default::default()
            },
            on: true,
            bands_db: SIGNATURE.bands_db,
            preamp_db: 0.,
            headroom: true,
            ..self
        }
    }

    /// The same settings kept within what the equalizer can do.
    pub fn clamped(mut self) -> Self {
        let clamp = |value: f32, limit: f32| {
            if value.is_nan() {
                0.0
            } else {
                value.clamp(-limit, limit)
            }
        };
        self.preamp_db = clamp(self.preamp_db, RANGE_DB);
        for band in &mut self.bands_db {
            *band = clamp(*band, RANGE_DB);
        }
        self.balance = clamp(self.balance, 1.0);
        self.engine = self.engine.clean();
        self.correction = self.correction.map(engine::Correction::clean);
        self
    }

    /// Per-channel balance gains. The quieter side is attenuated.
    pub fn channel_gains(&self) -> [f64; 2] {
        let balance = f64::from(self.balance);
        [(1.0 - balance).min(1.0), (1.0 + balance).min(1.0)]
    }

    /// Filter response used for playback and the curve display.
    pub fn curve(&self) -> Curve {
        self.curve_at(SAMPLE_RATE)
    }

    pub(crate) fn curve_at(&self, rate: u32) -> Curve {
        let mut filters = Vec::with_capacity(engine::CAPACITY);
        let preamp_db = self.prepare(true, f64::from(rate), &mut filters);
        Curve {
            preamp_db: preamp_db as f32,
            filters,
        }
    }

    fn prepare(&self, preview: bool, rate: f64, filters: &mut Vec<Biquad>) -> f64 {
        filters.clear();
        if self.engine.pure() {
            return 0.;
        }
        let on = self.on || preview;
        if on && !self.engine.tune.on {
            write_chain(&self.bands_db, rate, filters);
        }
        let legacy = filters.len();
        let offset = self
            .engine
            .append(filters, rate, on, &self.bands_db, self.correction);
        let preamp = if on { f64::from(self.preamp_db) } else { 0. };
        // Tune is levelled by loudness, like the ten bands. Its bass boost
        // takes no part: that gives way by itself, see `guard`.
        if self.headroom && filters.len() > legacy && !self.engine.tune.on {
            // Narrow boosts can fall between the ten legacy weighting points.
            // Include the actual filter centres, plus a logarithmic grid to
            // catch overlapping boosts. Credit any attenuation in the profile.
            let mut max = 0_f64;
            let mut check = |hz: f64| {
                if hz < rate * 0.5 {
                    let value = filters.iter().map(|f| f.gain_db_at(hz)).sum::<f64>();
                    max = max.max(value);
                }
            };
            for i in 0..=96 {
                check(20. * 10f64.powf(f64::from(i) / 32.));
            }
            for filter in filters.iter() {
                let cos = (-filter.a1 / (1. + filter.a2)).clamp(-1., 1.);
                check(cos.acos() * rate / std::f64::consts::TAU);
            }
            return preamp + offset - (max + offset).max(0.);
        }
        preamp + offset - self.lift(filters)
    }

    /// What the headroom takes off, in decibels: the loudness the curve adds.
    pub fn headroom_db(&self) -> f32 {
        let mut filters = Vec::with_capacity(engine::CAPACITY);
        if self.engine.pure() {
            return 0.;
        }
        self.preamp_db - self.prepare(true, f64::from(SAMPLE_RATE), &mut filters) as f32
    }

    fn lift(&self, filters: &[Biquad]) -> f64 {
        if self.headroom {
            loudness_db(filters, false)
        } else {
            0.0
        }
    }

    /// Compare the EQ curves for a single output. Measure both with the
    /// same weighted spectrum, then attenuate only. No live PCM is retained.
    /// This is a filter estimate, not a LUFS measurement of the recording.
    pub(crate) fn compare(mut pair: [Self; 2], rate: u32) -> Option<[Self; 2]> {
        if rate < 8000 || pair.iter().any(|p| !p.on || p.engine.pure()) {
            return None;
        }
        let mut target = f64::INFINITY;
        let mut levels = [0.; 2];
        for (i, p) in pair.iter().enumerate() {
            let mut filters = Vec::with_capacity(engine::CAPACITY);
            let gain = p.prepare(false, rate.into(), &mut filters);
            let response = |hz: f64| gain + filters.iter().map(|f| f.gain_db_at(hz)).sum::<f64>();
            let energy: f64 = active_bands(rate.into())
                .iter()
                .zip(LOUDNESS)
                .map(|(&hz, w)| 10f64.powf((w + response(hz.into())) / 10.))
                .sum();
            let level = 10. * energy.log10();
            levels[i] = level;
            let ceiling = (0..=384)
                .map(|n| 20. * 10f64.powf(f64::from(n) / 128.))
                .filter(|&hz| hz < 0.49 * f64::from(rate))
                .map(response)
                .fold(0., f64::max);
            target = target.min(level - ceiling);
        }
        for (p, level) in pair.iter_mut().zip(levels) {
            let gain = p.preamp_db + (target - level) as f32;
            if !gain.is_finite() || gain < -RANGE_DB {
                return None;
            }
            p.preamp_db = gain;
        }
        Some(pair)
    }

    /// The response at one frequency, in decibels, with the switch on.
    pub fn response_db(&self, hz: f32) -> f32 {
        self.curve().db_at(hz)
    }
}

/// Equalizer response by frequency.
pub struct Curve {
    preamp_db: f32,
    filters: Vec<Biquad>,
}

impl Curve {
    pub fn db_at(&self, hz: f32) -> f32 {
        let mut db = f64::from(self.preamp_db);
        for filter in &self.filters {
            db += filter.gain_db_at(f64::from(hz));
        }
        db as f32
    }
}

/// How loud each band of ordinary music is to the ear, in decibels: the
/// long-term spectrum of finished records under the K weighting of BS.1770.
const LOUDNESS: [f64; 10] = [-12.0, -2.0, 0.0, -1.0, -3.0, -5.0, -6.0, -7.0, -11.0, -18.0];

/// How much louder music plays through the filters, in decibels, never below
/// 0. Taking off the curve's highest point instead would hide every boost
/// behind quieter mids; the limiter catches the few peaks this lets by.
fn loudness_db(filters: &[Biquad], boost: bool) -> f64 {
    if filters.is_empty() {
        return 0.0;
    }
    let (mut before, mut after) = (0.0, 0.0);
    for (hz, weight) in active_bands(filters[0].sample_rate).iter().zip(LOUDNESS) {
        let gain: f64 = filters
            .iter()
            .filter(|filter| boost || !filter.boost)
            .map(|filter| filter.gain_db_at(f64::from(*hz)))
            .sum();
        before += 10f64.powf(weight / 10.0);
        after += 10f64.powf((weight + gain) / 10.0);
    }
    (10.0 * (after / before).log10()).max(0.0)
}

fn active_bands(sample_rate: f64) -> &'static [f32] {
    &BANDS[..BANDS.partition_point(|&hz| f64::from(hz) < 0.48 * sample_rate)]
}

#[cfg(test)]
fn chain_at_rate(bands_db: &[f32; 10], sample_rate: f64) -> Vec<Biquad> {
    let mut filters = Vec::new();
    write_chain(bands_db, sample_rate, &mut filters);
    filters
}

fn write_chain(bands_db: &[f32; 10], sample_rate: f64, filters: &mut Vec<Biquad>) {
    let bands = active_bands(sample_rate);
    solved(bands, bands_db, sample_rate, WIDTH, filters);
}

/// Solve adjacent filter overlap independently for each graphic bank.
fn solved<const N: usize>(
    bands: &[f32],
    bands_db: &[f32; N],
    sample_rate: f64,
    width: f64,
    filters: &mut Vec<Biquad>,
) {
    let target = bands_db.map(f64::from);
    if target[..bands.len()]
        .iter()
        .all(|gain| gain.abs() <= f64::from(FLAT))
    {
        return;
    }
    // Evaluate the cookbook response and its derivative at the actual
    // gain. A fixed 1 dB interaction matrix drifts on large boosts/cuts.
    // Dividing the squared transfer by (alpha * sin(w))^2 leaves one
    // frequency-only term z and a gain term A^2 (or its reciprocal).
    let n = bands.len();
    let mut z = [[0.0; N]; N];
    for (j, &hz) in bands.iter().enumerate() {
        let (cos, alpha) = shape(f64::from(hz), width, sample_rate);
        for (i, &centre) in bands.iter().enumerate() {
            let w = std::f64::consts::TAU * f64::from(centre) / sample_rate;
            let (s, c) = w.sin_cos();
            z[i][j] = ((c - cos) / (alpha * s)).powi(2);
        }
    }
    let mut gains = target;
    let mut best = target;
    let mut error = f64::INFINITY;
    for _ in 0..10 {
        let mut jacobian = [[0.0; N]; N];
        let mut residual = target;
        for (j, gain) in gains[..n].iter().enumerate() {
            let power = 10f64.powf(gain / 20.0);
            let inverse = power.recip();
            for i in 0..n {
                let top = z[i][j] + power;
                let bottom = z[i][j] + inverse;
                residual[i] -= 10.0 * (top / bottom).log10();
                jacobian[i][j] = 0.5 * (power / top + inverse / bottom);
            }
        }
        let worst = residual[..n].iter().fold(0.0_f64, |m, r| m.max(r.abs()));
        if worst < error {
            best = gains;
            error = worst;
        }
        if worst < 1e-8 {
            break;
        }
        let correction = solve(jacobian, residual, n);
        for (gain, step) in gains.iter_mut().zip(correction) {
            *gain = (*gain + step).clamp(-SOLVED_LIMIT, SOLVED_LIMIT);
        }
    }
    filters.extend(
        bands
            .iter()
            .zip(best)
            .filter(|(_, gain)| gain.abs() > 1e-8)
            .map(|(&hz, gain)| Biquad::peaking(f64::from(hz), width, gain, sample_rate)),
    );
}

fn shape(hz: f64, width: f64, sample_rate: f64) -> (f64, f64) {
    let w0 = std::f64::consts::TAU * hz / sample_rate;
    let (sin, cos) = w0.sin_cos();
    (
        cos,
        sin * ((std::f64::consts::LN_2 / 2.0) * width * w0 / sin).sinh(),
    )
}

/// Gaussian elimination with partial pivoting for the interaction of the bands.
fn solve<const N: usize>(mut matrix: [[f64; N]; N], mut rhs: [f64; N], n: usize) -> [f64; N] {
    for column in 0..n {
        let pivot = (column..n)
            .max_by(|a, b| {
                matrix[*a][column]
                    .abs()
                    .total_cmp(&matrix[*b][column].abs())
            })
            .unwrap_or(column);
        matrix.swap(column, pivot);
        rhs.swap(column, pivot);
        let lead = matrix[column][column];
        if lead.abs() < 1e-12 {
            continue;
        }
        let pivot_row = matrix[column];
        let pivot_rhs = rhs[column];
        for row in column + 1..n {
            let factor = matrix[row][column] / lead;
            if factor == 0.0 {
                continue;
            }
            for (cell, above) in matrix[row][column..].iter_mut().zip(&pivot_row[column..]) {
                *cell -= factor * above;
            }
            rhs[row] -= factor * pivot_rhs;
        }
    }
    let mut solution = [0.0; N];
    for row in (0..n).rev() {
        let mut sum = rhs[row];
        for k in row + 1..n {
            sum -= matrix[row][k] * solution[k];
        }
        let lead = matrix[row][row];
        solution[row] = if lead.abs() < 1e-12 { 0.0 } else { sum / lead };
    }
    solution
}

/// A named set of band gains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub name: &'static str,
    pub bands_db: [f32; 10],
}

pub const SIGNATURE: Preset = Preset {
    name: "Rustifly Signature",
    bands_db: [4.0, 3.0, 0.5, -1.0, -0.5, 0.0, 1.0, 1.5, 1.0, 0.5],
};

/// The built-in presets, each strong enough to hear at once.
pub const PRESETS: &[Preset] = &[
    Preset {
        name: "Flat",
        bands_db: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Bass Boost",
        bands_db: [9.0, 8.5, 6.0, 2.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Deep Bass",
        bands_db: [12.0, 9.0, 3.5, -1.0, -2.0, -1.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Warm",
        bands_db: [4.0, 5.0, 3.5, 1.0, 0.0, -1.0, -2.0, -3.0, -3.5, -4.0],
    },
    Preset {
        name: "Clear",
        bands_db: [0.0, 0.0, -2.0, -3.5, -2.0, 0.0, 2.5, 4.0, 5.0, 4.5],
    },
    Preset {
        name: "Vocal",
        bands_db: [-6.0, -4.0, -2.0, 0.0, 2.5, 5.0, 5.5, 4.0, 1.0, -1.5],
    },
    Preset {
        name: "Treble Boost",
        bands_db: [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 5.5, 8.0, 9.0],
    },
    Preset {
        name: "Hip-Hop",
        bands_db: [9.0, 8.0, 4.0, 2.0, -1.5, -1.5, 1.0, 2.0, 3.5, 4.0],
    },
    Preset {
        name: "Electronic",
        bands_db: [8.5, 7.0, 2.0, -1.5, -2.5, 0.5, 2.0, 3.5, 5.5, 6.5],
    },
    Preset {
        name: "Rock",
        bands_db: [6.5, 5.5, 3.0, 0.5, -2.0, -1.0, 2.0, 4.0, 5.5, 5.5],
    },
    Preset {
        name: "Metal",
        bands_db: [5.5, 6.5, 2.5, -2.5, -4.0, -1.0, 3.5, 5.5, 5.0, 3.5],
    },
    Preset {
        name: "Pop",
        bands_db: [2.0, 3.5, 3.0, 0.0, -2.0, -0.5, 3.0, 4.5, 3.5, 3.5],
    },
    Preset {
        name: "R&B",
        bands_db: [7.0, 8.0, 5.0, 1.5, -1.5, 0.0, 2.0, 2.5, 3.5, 4.0],
    },
    Preset {
        name: "Acoustic",
        bands_db: [3.0, 3.5, 2.0, -1.0, -1.0, 1.0, 3.0, 4.5, 3.5, 2.5],
    },
    Preset {
        name: "Jazz",
        bands_db: [4.0, 3.5, 2.0, 2.5, -1.5, -1.5, 0.0, 2.0, 3.5, 4.0],
    },
    Preset {
        name: "Classical",
        bands_db: [4.0, 3.5, 2.0, 0.0, 0.0, 0.0, -1.0, 2.0, 3.5, 4.0],
    },
    Preset {
        name: "Lounge",
        bands_db: [-2.0, 0.0, 2.0, 3.5, 4.0, 2.0, 0.0, -1.0, 1.5, 1.0],
    },
    Preset {
        name: "Podcast",
        bands_db: [-12.0, -8.0, -2.0, 1.0, 3.0, 4.5, 5.5, 4.0, 0.0, -4.0],
    },
    Preset {
        name: "Late Night",
        bands_db: [-9.0, -6.0, -2.5, 0.0, 2.5, 3.5, 2.5, 1.0, -2.5, -5.0],
    },
    Preset {
        name: "Small Speakers",
        bands_db: [-10.0, -2.0, 5.5, 2.0, -1.5, -1.0, 1.5, 3.5, 4.0, 3.5],
    },
    Preset {
        name: "Loudness",
        bands_db: [9.0, 7.0, 3.0, 0.0, -1.5, -1.5, 0.0, 2.5, 6.0, 8.0],
    },
    SIGNATURE,
];

/// The settings as the window and the player's thread share them.
pub type SharedEq = Arc<Published>;

#[derive(Debug)]
pub struct Published {
    settings: Mutex<EqSettings>,
    rate: std::sync::atomic::AtomicU32,
    coefficients: Mutex<Option<Bank>>,
}
#[derive(Debug)]
struct Bank {
    settings: EqSettings,
    rate: u32,
    db: f64,
    chain: Vec<Biquad>,
}

impl std::ops::Deref for Published {
    type Target = Mutex<EqSettings>;
    fn deref(&self) -> &Self::Target {
        &self.settings
    }
}
impl Published {
    pub(crate) fn preview_rate(&self) -> u32 {
        match self.rate.load(std::sync::atomic::Ordering::Relaxed) {
            0 => SAMPLE_RATE,
            rate => rate,
        }
    }

    /// Solve the graphic banks and compute headroom on the control side.
    /// The callback only copies clean coefficients into its reserved storage.
    pub fn publish(&self, settings: EqSettings) {
        let settings = settings.clamped();
        let rate = self.rate.load(std::sync::atomic::Ordering::Relaxed);
        if rate != 0 {
            let mut chain = Vec::with_capacity(engine::CAPACITY);
            let db = settings.prepare(false, f64::from(rate), &mut chain);
            if let Ok(mut bank) = self.coefficients.lock() {
                *bank = Some(Bank {
                    settings,
                    rate,
                    db,
                    chain,
                });
            }
        }
        if let Ok(mut slot) = self.settings.lock() {
            *slot = settings;
        }
    }
}

pub fn shared() -> SharedEq {
    Arc::new(Published {
        settings: Mutex::new(EqSettings::default()),
        rate: Default::default(),
        coefficients: Mutex::new(None),
    })
}

/// Stereo transposed direct form II for the correction branch of a peak filter.
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    sample_rate: f64,
    delta: f64,
    a1: f64,
    a2: f64,
    /// A shelf's own numerator over its denominator's. Bells need only
    /// `delta`, and keep their faster path.
    shelf: Option<[f64; 2]>,
    /// A boost of Tune's bass, which `guard` takes back where it must.
    boost: bool,
    z1: [f64; 2],
    z2: [f64; 2],
}

impl Biquad {
    /// A peaking filter after the Audio EQ Cookbook, `width` octaves wide
    /// between its half-gain points and normalised by `a0`. The width is
    /// taken the cookbook's digital way, with its `w0 / sin(w0)` term: near
    /// the top of the band the plain analog Q would have come out three
    /// times too narrow, which is what rippled the treble.
    fn peaking(hz: f64, width: f64, gain_db: f64, sample_rate: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let (cos, alpha) = shape(hz, width, sample_rate);
        let a0 = 1.0 + alpha / a;
        Self {
            sample_rate,
            delta: alpha * (a - a.recip()) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / a) / a0,
            ..Self::default()
        }
    }

    /// A shelf after the same cookbook, its steepness given by `q`.
    fn shelf(high: bool, hz: f64, q: f64, gain_db: f64, sample_rate: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let (sin, cos) = (std::f64::consts::TAU * hz / sample_rate).sin_cos();
        let root = a.sqrt() * sin / q;
        // The high shelf is the low one mirrored around a quarter of the rate.
        let side = if high { -1.0 } else { 1.0 };
        let (up, down) = (a + 1.0, a - 1.0);
        let a0 = up + side * down * cos + root;
        let a1 = -2.0 * side * (down + side * up * cos) / a0;
        let a2 = (up + side * down * cos - root) / a0;
        let b0 = a * (up - side * down * cos + root) / a0;
        let b1 = 2.0 * side * a * (down - side * up * cos) / a0;
        let b2 = a * (up - side * down * cos - root) / a0;
        Self {
            sample_rate,
            delta: b0 - 1.0,
            a1,
            a2,
            shelf: Some([b1 - a1, b2 - a2]),
            ..Self::default()
        }
    }

    /// One frame through a shelf: the recurrence of a bell with a numerator
    /// of its own.
    #[inline]
    fn run_shelf(&mut self, [d1, d2]: [f64; 2], frame: &mut [f64; 2]) {
        for (i, sample) in frame.iter_mut().enumerate() {
            let change = self.delta * *sample + self.z1[i];
            self.z1[i] = d1 * *sample + self.z2[i] - self.a1 * change;
            self.z2[i] = d2 * *sample - self.a2 * change;
            *sample += change;
        }
    }

    /// The filter's gain at a frequency, in decibels, from its transfer
    /// function on the unit circle: what is played, including the bend
    /// the bilinear transform puts near the top of the band.
    fn gain_db_at(&self, hz: f64) -> f64 {
        let w = std::f64::consts::TAU * hz / self.sample_rate;
        let (sin, cos) = w.sin_cos();
        if let Some([d1, d2]) = self.shelf {
            let (sin2, cos2) = (2.0 * w).sin_cos();
            let power = |c0: f64, c1: f64, c2: f64| {
                (c0 + c1 * cos + c2 * cos2).powi(2) + (c1 * sin + c2 * sin2).powi(2)
            };
            let over = power(1.0 + self.delta, self.a1 + d1, self.a2 + d2);
            return 10.0 * (over / power(1.0, self.a1, self.a2)).log10();
        }
        let re = ((1.0 + self.a2) * cos + self.a1).powi(2);
        let im = 1.0 - self.a2;
        let numerator = re + ((im + 2.0 * self.delta) * sin).powi(2);
        let denominator = re + (im * sin).powi(2);
        10.0 * (numerator / denominator).log10()
    }

    // H(z) = 1 + delta * (1 - z^-2) / (1 + a1*z^-1 + a2*z^-2).
    // Only the correction recirculates. This avoids subtracting two
    // almost equal full-level signals for small EQ changes at low Hz.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "fma")]
    unsafe fn run_fma(&mut self, frame: &mut [f64; 2]) {
        use std::arch::x86_64::*;
        unsafe {
            let x = _mm_loadu_pd(frame.as_ptr());
            let z1 = _mm_loadu_pd(self.z1.as_ptr());
            let z2 = _mm_loadu_pd(self.z2.as_ptr());
            let input = _mm_mul_pd(_mm_set1_pd(self.delta), x);
            let change = _mm_add_pd(input, z1);
            let next_z1 = _mm_fmadd_pd(_mm_set1_pd(-self.a1), change, z2);
            let next_z2 = _mm_fmadd_pd(
                _mm_set1_pd(-self.a2),
                change,
                _mm_xor_pd(input, _mm_set1_pd(-0.0)),
            );
            _mm_storeu_pd(self.z1.as_mut_ptr(), next_z1);
            _mm_storeu_pd(self.z2.as_mut_ptr(), next_z2);
            _mm_storeu_pd(frame.as_mut_ptr(), _mm_add_pd(x, change));
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[inline]
    fn run(&mut self, frame: &mut [f64; 2]) {
        if let Some(shelf) = self.shelf {
            return self.run_shelf(shelf, frame);
        }
        if cfg!(target_feature = "fma") {
            // SAFETY: only enabled for explicit FMA builds. Match the block path.
            unsafe { self.run_fma(frame) }
        } else {
            self.run_sse(frame)
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    fn run_sse(&mut self, frame: &mut [f64; 2]) {
        use std::arch::x86_64::*;
        // One SSE2 lane per channel: the same operations in the same order as
        // the scalar loop, multiply and add kept apart so every bit matches.
        unsafe {
            let x = _mm_loadu_pd(frame.as_ptr());
            let z1 = _mm_loadu_pd(self.z1.as_ptr());
            let z2 = _mm_loadu_pd(self.z2.as_ptr());
            let input = _mm_mul_pd(_mm_set1_pd(self.delta), x);
            let change = _mm_add_pd(input, z1);
            let next_z1 = _mm_sub_pd(z2, _mm_mul_pd(_mm_set1_pd(self.a1), change));
            let negative = _mm_xor_pd(input, _mm_set1_pd(-0.0));
            let next_z2 = _mm_sub_pd(negative, _mm_mul_pd(_mm_set1_pd(self.a2), change));
            _mm_storeu_pd(self.z1.as_mut_ptr(), next_z1);
            _mm_storeu_pd(self.z2.as_mut_ptr(), next_z2);
            _mm_storeu_pd(frame.as_mut_ptr(), _mm_add_pd(x, change));
        }
    }

    /// `N` filters over the whole block with both channel states of each in
    /// registers and the coefficients broadcast once: the same per-frame
    /// arithmetic as `run`, without the state and coefficient reloads.
    /// The same recurrence with the two state updates fused: their products
    /// round once per multiply-add. The single-frame path uses the same operations.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "fma")]
    unsafe fn run_group_fma<const N: usize>(f: &mut [Biquad; N], frames: &mut [[f64; 2]]) {
        use std::arch::x86_64::*;
        unsafe {
            let sign = _mm_set1_pd(-0.0);
            let mut z1: [__m128d; N] = std::array::from_fn(|k| _mm_loadu_pd(f[k].z1.as_ptr()));
            let mut z2: [__m128d; N] = std::array::from_fn(|k| _mm_loadu_pd(f[k].z2.as_ptr()));
            for frame in frames.iter_mut() {
                let mut x = _mm_loadu_pd(frame.as_ptr());
                for k in 0..N {
                    let delta = _mm_set1_pd(f[k].delta);
                    let input = _mm_mul_pd(delta, x);
                    let change = _mm_add_pd(input, z1[k]);
                    let next_z1 = _mm_fmadd_pd(_mm_set1_pd(-f[k].a1), change, z2[k]);
                    let next_z2 =
                        _mm_fmadd_pd(_mm_set1_pd(-f[k].a2), change, _mm_xor_pd(input, sign));
                    z1[k] = next_z1;
                    z2[k] = next_z2;
                    x = _mm_add_pd(x, change);
                }
                _mm_storeu_pd(frame.as_mut_ptr(), x);
            }
            for k in 0..N {
                _mm_storeu_pd(f[k].z1.as_mut_ptr(), z1[k]);
                _mm_storeu_pd(f[k].z2.as_mut_ptr(), z2[k]);
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[inline]
    fn run_group<const N: usize>(f: &mut [Biquad; N], frames: &mut [[f64; 2]]) {
        if cfg!(target_feature = "fma") {
            // SAFETY: the target requires FMA. Portable builds keep SSE2 rounding.
            unsafe { Self::run_group_fma(f, frames) }
        } else {
            Self::run_group_sse(f, frames)
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    fn run_group_sse<const N: usize>(f: &mut [Biquad; N], frames: &mut [[f64; 2]]) {
        use std::arch::x86_64::*;
        unsafe {
            let sign = _mm_set1_pd(-0.0);
            let c: [[__m128d; 3]; N] = std::array::from_fn(|k| {
                [
                    _mm_set1_pd(f[k].delta),
                    _mm_set1_pd(f[k].a1),
                    _mm_set1_pd(f[k].a2),
                ]
            });
            let mut z1: [__m128d; N] = std::array::from_fn(|k| _mm_loadu_pd(f[k].z1.as_ptr()));
            let mut z2: [__m128d; N] = std::array::from_fn(|k| _mm_loadu_pd(f[k].z2.as_ptr()));
            for frame in frames.iter_mut() {
                let mut x = _mm_loadu_pd(frame.as_ptr());
                for k in 0..N {
                    let input = _mm_mul_pd(c[k][0], x);
                    let change = _mm_add_pd(input, z1[k]);
                    let next_z1 = _mm_sub_pd(z2[k], _mm_mul_pd(c[k][1], change));
                    let next_z2 = _mm_sub_pd(_mm_xor_pd(input, sign), _mm_mul_pd(c[k][2], change));
                    z1[k] = next_z1;
                    z2[k] = next_z2;
                    x = _mm_add_pd(x, change);
                }
                _mm_storeu_pd(frame.as_mut_ptr(), x);
            }
            for k in 0..N {
                _mm_storeu_pd(f[k].z1.as_mut_ptr(), z1[k]);
                _mm_storeu_pd(f[k].z2.as_mut_ptr(), z2[k]);
            }
        }
    }

    #[cfg(not(target_arch = "x86_64"))]
    #[inline]
    fn run(&mut self, frame: &mut [f64; 2]) {
        if let Some(shelf) = self.shelf {
            return self.run_shelf(shelf, frame);
        }
        for (i, sample) in frame.iter_mut().enumerate() {
            let input = self.delta * *sample;
            let change = input + self.z1[i];
            self.z1[i] = self.z2[i] - self.a1 * change;
            self.z2[i] = -input - self.a2 * change;
            *sample += change;
        }
    }
}

/// The frames a changed setting takes to replace the old one: the new filters
/// first settle unheard on the running signal, then the two are blended.
#[cfg(target_arch = "x86_64")]
const GROUP: usize = 5;
const SETTLE_SECONDS: f64 = 0.015;
const BLEND_SECONDS: f64 = 0.030;

/// One complete setting, ready to run: filters, gain and channel placing.
struct Stage {
    space: Option<engine::Space>,
    field: Option<field::Field>,
    /// Shared coefficients with independent left and right histories.
    chain: Vec<Biquad>,
    /// Filters ahead of the bass boosts, which the guard keeps in check.
    plain: usize,
    guard: Option<guard::Guard>,
    gain: f64,
    shaping: bool,
    mono: bool,
    sides: [f64; NUM_CHANNELS as usize],
}

impl Stage {
    fn new(settings: &EqSettings, sample_rate: f64) -> Self {
        Self::build(
            settings,
            sample_rate,
            1.,
            Vec::with_capacity(engine::CAPACITY),
        )
    }

    fn build(settings: &EqSettings, sample_rate: f64, volume: f64, mut chain: Vec<Biquad>) -> Self {
        let db = settings.prepare(false, sample_rate, &mut chain);
        Self::from_bank(settings, sample_rate, volume, chain, db)
    }
    fn from_bank(
        settings: &EqSettings,
        sample_rate: f64,
        volume: f64,
        mut chain: Vec<Biquad>,
        db: f64,
    ) -> Self {
        chain.sort_unstable_by_key(|filter| filter.boost);
        let plain = chain.partition_point(|filter| !filter.boost);
        let guard = (plain < chain.len()).then(|| {
            let lift = if settings.headroom {
                loudness_db(&chain, true) - loudness_db(&chain, false)
            } else {
                0.
            };
            guard::Guard::new(sample_rate, lift, volume)
        });
        let gain = 10f64.powf(db / 20.);
        let space = engine::Space::new(settings.engine, sample_rate, volume);
        let field = settings
            .on
            .then(|| field::Field::new(&settings.engine.tune, sample_rate))
            .flatten();
        let pure = settings.engine.pure();
        Self {
            shaping: space.is_some() || field.is_some() || !(chain.is_empty() && gain == 1.0),
            space,
            field,
            chain,
            plain,
            guard,
            gain,
            mono: !pure && settings.mono,
            sides: if pure {
                [1.; 2]
            } else {
                settings.channel_gains()
            },
        }
    }

    /// Whether samples pass through as they came.
    fn idle(&self) -> bool {
        !self.shaping && !self.mono && self.sides == [1.0; NUM_CHANNELS as usize]
    }

    #[inline]
    fn run(&mut self, mut frame: [f64; NUM_CHANNELS as usize]) -> [f64; NUM_CHANNELS as usize] {
        if self.shaping {
            frame = frame.map(|s| if s.is_finite() { s * self.gain } else { 0.0 });
            for filter in &mut self.chain[..self.plain] {
                filter.run(&mut frame);
            }
            self.boost(std::slice::from_mut(&mut frame));
        }
        if let Some(space) = &mut self.space {
            space.run(&mut frame);
        }
        if let Some(field) = &mut self.field {
            field.run(&mut frame);
        }
        if self.mono {
            frame = [(frame[0] + frame[1]) / 2.0; NUM_CHANNELS as usize];
        }
        // No ceiling here. These are floats with room to spare, and the one
        // ceiling sits at the end, past the volume: a boost that would clip
        // at full volume is fine three notches down. See `sound::Tapped`.
        for (sample, gain) in frame.iter_mut().zip(self.sides) {
            *sample *= gain;
        }
        frame
    }

    /// The bass boosts, each frame beside its unboosted self.
    #[inline]
    fn boost(&mut self, frames: &mut [[f64; 2]]) {
        if let Some(guard) = &mut self.guard {
            for frame in frames {
                let plain = *frame;
                for filter in &mut self.chain[self.plain..] {
                    filter.run(frame);
                }
                let after = self.field.as_ref().map_or(1., field::Field::gain);
                *frame = guard.run(plain, *frame, after);
            }
        }
    }

    // Process a fixed number of filters per pass so the compiler can hold
    // both channel histories in registers. Per-channel operation order is
    // unchanged, including rounding at every filter.
    fn block(&mut self, frames: &mut [[f64; 2]]) {
        if self.shaping {
            for frame in &mut *frames {
                *frame = frame.map(|s| if s.is_finite() { s * self.gain } else { 0.0 });
            }
            #[cfg(target_arch = "x86_64")]
            {
                let chain = &mut self.chain[..self.plain];
                let mut at = 0;
                while at < chain.len() {
                    if let Some(shelf) = chain[at].shelf {
                        for frame in &mut *frames {
                            chain[at].run_shelf(shelf, frame);
                        }
                        at += 1;
                    } else if let Some(group) = chain[at..]
                        .first_chunk_mut::<GROUP>()
                        .filter(|group| group.iter().all(|f| f.shelf.is_none()))
                    {
                        Biquad::run_group(group, frames);
                        at += GROUP;
                    } else {
                        Biquad::run_group(std::array::from_mut(&mut chain[at]), frames);
                        at += 1;
                    }
                }
            }
            #[cfg(not(target_arch = "x86_64"))]
            {
                let (groups, tail) = self.chain[..self.plain].as_chunks_mut::<3>();
                for group in groups {
                    for frame in &mut *frames {
                        for filter in &mut *group {
                            filter.run(frame);
                        }
                    }
                }
                for filter in tail {
                    for frame in &mut *frames {
                        filter.run(frame);
                    }
                }
            }
            self.boost(frames);
        }
        if let Some(space) = &mut self.space {
            for frame in &mut *frames {
                space.run(frame);
            }
        }
        if let Some(field) = &mut self.field {
            for frame in &mut *frames {
                field.run(frame);
            }
        }
        if self.mono || self.sides != [1.0; 2] {
            for frame in frames {
                if self.mono {
                    *frame = [(frame[0] + frame[1]) / 2.0; 2];
                }
                frame[0] *= self.sides[0];
                frame[1] *= self.sides[1];
            }
        }
    }

    fn forget(&mut self) {
        if let Some(space) = &mut self.space {
            space.reset();
        }
        if let Some(field) = &mut self.field {
            field.reset();
        }
        if let Some(guard) = &mut self.guard {
            guard.reset();
        }
        for filter in &mut self.chain {
            filter.z1 = [0.0; 2];
            filter.z2 = [0.0; 2];
        }
    }
}

/// The filters on the player's thread, rebuilt when the settings change.
pub struct Processor {
    volume: f64,
    sample_rate: f64,
    shared: SharedEq,
    applied: EqSettings,
    stage: Stage,
    /// What played before the last change, blended out over the first frames
    /// after it. It stays allocated until the next change, so `apply` frees
    /// nothing.
    before: Stage,
    /// Frames since the last change, up to the end of its blend.
    since: usize,
    /// Whether anything has played since the start or the last reset; until
    /// then a change has nothing to blend with.
    sounding: bool,
}

impl Processor {
    pub fn new(shared: SharedEq) -> Self {
        Self::at_rate(shared, SAMPLE_RATE)
    }

    /// Process native-rate audio without resampling it for the equalizer.
    pub fn at_rate(shared: SharedEq, sample_rate: u32) -> Self {
        shared
            .rate
            .store(sample_rate.max(1), std::sync::atomic::Ordering::Relaxed);
        let sample_rate = f64::from(sample_rate.max(1));
        let applied = EqSettings::default();
        Self {
            volume: 1.,
            sample_rate,
            shared,
            applied,
            stage: Stage::new(&applied, sample_rate),
            before: Stage::new(&applied, sample_rate),
            since: usize::MAX,
            sounding: false,
        }
    }

    fn settle(&self) -> usize {
        (self.sample_rate * SETTLE_SECONDS) as usize
    }

    fn blend(&self) -> usize {
        ((self.sample_rate * BLEND_SECONDS) as usize).max(1)
    }

    fn blending(&self) -> bool {
        self.since < self.settle() + self.blend()
    }

    /// Discards the previous signal without changing the filter settings.
    pub fn reset(&mut self) {
        self.stage.forget();
        self.since = usize::MAX;
        self.sounding = false;
    }

    /// Runs interleaved stereo samples through the equalizer, in place.
    pub fn process(&mut self, samples: &mut [f64]) {
        self.sync();
        self.apply(samples);
    }

    pub fn volume(&mut self, gain: f64) {
        if self.volume == gain || !gain.is_finite() {
            return;
        }
        self.volume = gain;
        for stage in [&mut self.stage, &mut self.before] {
            if let Some(space) = &mut stage.space {
                space.volume(gain);
            }
            if let Some(guard) = &mut stage.guard {
                guard.volume(gain);
            }
        }
    }

    /// Keep protection active while any part of the old effects is audible.
    pub fn pure(&self) -> bool {
        self.applied.engine.pure() && !self.blending()
    }

    /// Reuse both banks. If a writer holds the lock, retry next block.
    /// A change made while
    /// the last one still blends waits for it, so a drag makes no clicks.
    fn sync(&mut self) {
        if self.sounding && self.blending() {
            return;
        }
        let Ok(current) = self.shared.try_lock() else {
            return;
        };
        if *current == self.applied {
            return;
        }
        let wanted = *current;
        drop(current);
        let wanted = wanted.clamped();
        if wanted != self.applied {
            self.applied = wanted;
            let mut chain = std::mem::take(&mut self.before.chain);
            let ready = self.shared.coefficients.try_lock().ok().and_then(|slot| {
                let b = slot.as_ref()?;
                if b.settings != wanted || f64::from(b.rate) != self.sample_rate {
                    return None;
                }
                chain.clear();
                chain.extend_from_slice(&b.chain);
                Some(b.db)
            });
            // A new native format can arrive before the first publication.
            let stage = if let Some(db) = ready {
                Stage::from_bank(&wanted, self.sample_rate, self.volume, chain, db)
            } else {
                Stage::build(&wanted, self.sample_rate, self.volume, chain)
            };
            self.before = std::mem::replace(&mut self.stage, stage);
            if let (Some(guard), Some(before)) = (&mut self.stage.guard, &self.before.guard) {
                guard.follow(before);
            }
            if let (Some(field), Some(before)) = (&mut self.stage.field, &self.before.field) {
                field.follow(before);
            }
            self.since = if self.sounding { 0 } else { usize::MAX };
        }
    }

    /// A processor with the shared settings already applied, for handing to
    /// a realtime thread that calls `apply` and never looks at them.
    #[cfg(target_os = "linux")]
    pub fn prepared(shared: SharedEq, sample_rate: u32) -> Self {
        let mut processor = Self::at_rate(shared, sample_rate);
        processor.sync();
        processor
    }

    /// `process` with the settings as they stand. No lock, no allocation.
    pub fn apply(&mut self, samples: &mut [f64]) {
        self.sounding |= !samples.is_empty();
        let (frames, _) = samples.as_chunks_mut::<{ NUM_CHANNELS as usize }>();
        let mut frames = frames.iter_mut();
        if self.blending() {
            let (settle, blend) = (self.settle(), self.blend());
            for frame in frames.by_ref() {
                let (old, new) = (self.before.run(*frame), self.stage.run(*frame));
                let part = (self.since.saturating_sub(settle) as f64 / blend as f64).min(1.0);
                // Eased at both ends: a straight ramp has corners to hear.
                let part = part * part * (3.0 - 2.0 * part);
                for ((out, old), new) in frame.iter_mut().zip(old).zip(new) {
                    *out = old + (new - old) * part;
                }
                self.since += 1;
                if self.since >= settle + blend {
                    break;
                }
            }
        }
        if !self.stage.idle() {
            self.stage.block(frames.into_slice());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, frames: usize) -> Vec<f64> {
        (0..frames)
            .flat_map(|i| {
                let t = i as f64 / f64::from(SAMPLE_RATE);
                let sample = 0.25 * (std::f64::consts::TAU * f64::from(hz) * t).sin();
                [sample, sample]
            })
            .collect()
    }

    fn rms(samples: &[f64]) -> f64 {
        (samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64).sqrt()
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn grouped_sse2_fallback_keeps_the_signal_and_history_without_fma() {
        let mut single = [
            Biquad::peaking(60.0, 1.0, 5.0, 48_000.0),
            Biquad::peaking(970.0, 1.2, -2.0, 48_000.0),
            Biquad::peaking(9000.0, 0.9, 3.0, 48_000.0),
        ];
        let mut grouped = single;
        for size in [1, 21, 512, 97] {
            let mut signal: Vec<_> = (0..size)
                .map(|i| [(i as f64 * 0.31).sin(), (i as f64 * 0.22).cos()])
                .collect();
            let mut expected = signal.clone();
            for frame in &mut expected {
                for filter in &mut single {
                    filter.run_sse(frame);
                }
            }
            Biquad::run_group_sse(&mut grouped, &mut signal);
            for (output, reference) in signal.into_iter().zip(expected) {
                assert_eq!(output.map(f64::to_bits), reference.map(f64::to_bits));
            }
        }
    }

    #[test]
    fn grouped_filters_keep_the_frame_by_frame_signal_and_history() {
        for n in 0..=10 {
            let mut s = EqSettings {
                on: true,
                mono: n % 2 == 0,
                balance: 0.21,
                preamp_db: -1.5,
                ..Default::default()
            };
            s.bands_db[..n].fill(3.0);
            let mut reference = Stage::new(&s, 48_000.);
            let mut grouped = Stage::new(&s, 48_000.);
            for size in [1, 17, 512, 97] {
                let mut signal: Vec<_> = (0..size)
                    .map(|i| [(i as f64 * 0.31).sin(), (i as f64 * 0.22).cos()])
                    .collect();
                signal[0][1] = f64::INFINITY;
                let expected: Vec<_> = signal
                    .iter()
                    .map(|&f| reference.run(f).map(f64::to_bits))
                    .collect();
                grouped.block(&mut signal);
                assert!(signal.into_iter().map(|f| f.map(f64::to_bits)).eq(expected));
            }
        }
    }

    #[test]
    fn a_bad_sample_cannot_poison_filter_history() {
        let eq = shared();
        let mut settings = EqSettings {
            on: true,
            preamp_db: f32::NAN,
            balance: f32::NAN,
            ..Default::default()
        };
        settings.bands_db[2] = f32::NAN;
        settings.bands_db[5] = 4.0;
        *eq.lock().unwrap() = settings;
        let mut dirty = Processor::at_rate(eq.clone(), 44_100);
        let mut samples = tone(1000.0, 2048);
        let mut reference = samples.clone();
        samples[80..83].copy_from_slice(&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY]);
        reference[80..83].fill(0.0);
        dirty.process(&mut samples);
        settings.preamp_db = 0.0;
        settings.balance = 0.0;
        settings.bands_db[2] = 0.0;
        assert_eq!(dirty.applied, settings);
        *eq.lock().unwrap() = settings;
        Processor::at_rate(eq, 44_100).process(&mut reference);
        assert_eq!(samples, reference);
    }

    #[test]
    fn low_rates_keep_the_audible_bands_and_ignore_unreachable_centres() {
        for rate in [8_000, 11_025, 16_000, 22_050, 32_000, 32_001] {
            let mut bands = [0.0; 10];
            bands[9] = 12.0;
            assert!(chain_at_rate(&bands, f64::from(rate)).is_empty());
            bands[5] = 6.0;
            let filters = chain_at_rate(&bands, f64::from(rate));
            let gain: f64 = filters.iter().map(|f| f.gain_db_at(1000.0)).sum();
            assert!((gain - 6.0).abs() < 0.3, "{rate} Hz, gain {gain}");
            assert!(loudness_db(&filters, true).is_finite());
            let eq = shared();
            *eq.lock().unwrap() = EqSettings {
                on: true,
                bands_db: bands,
                headroom: true,
                ..Default::default()
            };
            let mut impulse = vec![0.0; 8192];
            impulse[0] = 0.25;
            Processor::at_rate(eq, rate).process(&mut impulse);
            assert!(impulse.iter().all(|s| s.is_finite()));
            assert!(impulse.as_chunks::<2>().0.iter().all(|pair| pair[1] == 0.0));
        }
    }

    #[test]
    fn a_boosted_band_makes_its_tone_louder_and_leaves_others_alone() {
        let shared = shared();
        shared.lock().unwrap().on = true;
        shared.lock().unwrap().bands_db[5] = 12.0; // 1 kHz
        let mut processor = Processor::new(shared);
        let mut at_band = tone(1000.0, 8192);
        let before = rms(&at_band[4096..]);
        processor.process(&mut at_band);
        let after = rms(&at_band[4096..]);
        let gain_db = 20.0 * (after / before).log10();
        assert!((gain_db - 12.0).abs() < 1.0, "1 kHz gained {gain_db:.1} dB");

        let mut far = tone(60.0, 8192);
        let before = rms(&far[4096..]);
        processor.process(&mut far);
        let after = rms(&far[4096..]);
        let gain_db = 20.0 * (after / before).log10();
        assert!(gain_db.abs() < 1.0, "60 Hz moved {gain_db:.1} dB");
    }

    #[test]
    fn off_or_flat_changes_nothing_and_the_preamp_scales() {
        let shared = shared();
        let original = tone(440.0, 1024);
        let mut samples = original.clone();
        Processor::new(shared.clone()).process(&mut samples);
        assert_eq!(samples, original);

        shared.lock().unwrap().on = true;
        let mut samples = original.clone();
        Processor::new(shared.clone()).process(&mut samples);
        assert_eq!(samples, original);

        shared.lock().unwrap().preamp_db = 6.0;
        let mut samples = original.clone();
        Processor::new(shared.clone()).process(&mut samples);
        let ratio = rms(&samples) / rms(&original);
        assert!((20.0 * ratio.log10() - 6.0).abs() < 0.1);

        shared.lock().unwrap().preamp_db = -6.0;
        let mut samples = original.clone();
        Processor::new(shared.clone()).process(&mut samples);
        let ratio = rms(&samples) / rms(&original);
        assert!((20.0 * ratio.log10() + 6.0).abs() < 0.1);
    }

    #[test]
    fn the_drawn_response_peaks_at_the_band_and_adds_the_preamp() {
        let mut settings = EqSettings::default();
        settings.bands_db[8] = 6.0; // 8 kHz
        settings.preamp_db = -3.0;
        assert!((settings.response_db(8_000.0) - 3.0).abs() < 0.1);
        assert!((settings.response_db(100.0) + 3.0).abs() < 0.2);
        let clamped = EqSettings {
            preamp_db: 20.0,
            bands_db: [20.0; 10],
            ..settings
        }
        .clamped();
        assert_eq!(clamped.preamp_db, RANGE_DB);
        assert!(clamped.bands_db.iter().all(|band| *band == RANGE_DB));
    }

    #[test]
    fn balance_turns_one_side_down_and_mono_makes_the_sides_the_same() {
        let shared = shared();
        let mut samples = vec![0.5, -0.25, 0.5, -0.25];
        shared.lock().unwrap().balance = 0.5;
        Processor::new(shared.clone()).process(&mut samples);
        assert_eq!(samples, vec![0.25, -0.25, 0.25, -0.25]);

        shared.lock().unwrap().balance = 0.0;
        shared.lock().unwrap().mono = true;
        let mut samples = vec![0.5, -0.25];
        Processor::new(shared.clone()).process(&mut samples);
        assert_eq!(samples, vec![0.125, 0.125]);
        assert_eq!(
            EqSettings {
                balance: 3.0,
                ..EqSettings::default()
            }
            .clamped()
            .balance,
            1.0
        );
    }

    /// Every preset, played, meets its sliders at every band's centre.
    #[test]
    fn what_is_played_meets_the_sliders_at_every_band() {
        for preset in PRESETS {
            let settings = EqSettings {
                on: true,
                bands_db: preset.bands_db,
                ..EqSettings::default()
            };
            let curve = settings.curve();
            for (hz, wanted) in BANDS.iter().zip(preset.bands_db) {
                let got = curve.db_at(*hz);
                assert!(
                    (got - wanted).abs() < 0.3,
                    "{} at {hz} Hz plays {got:.1} dB for {wanted:.1}",
                    preset.name
                );
            }
        }
    }

    #[test]
    fn deep_bass_hits_the_centres_in_the_actual_sample_stream() {
        for rate in [44100, 48000, 96000, 192000] {
            let settings = shared();
            let bands = PRESETS
                .iter()
                .find(|p| p.name == "Deep Bass")
                .unwrap()
                .bands_db;
            *settings.lock().unwrap() = EqSettings {
                on: true,
                bands_db: bands,
                headroom: false,
                ..Default::default()
            };
            let mut processor = Processor::at_rate(settings, rate);
            let mut impulse = vec![0.0; rate as usize * 2];
            impulse[0] = 1.0;
            processor.process(&mut impulse);
            assert!(impulse.iter().skip(1).step_by(2).all(|s| *s == 0.0));
            for (f, target) in BANDS.into_iter().zip(bands) {
                let w = std::f64::consts::TAU * f64::from(f) / f64::from(rate);
                let mut re = 0.0;
                let mut im = 0.0;
                for (i, sample) in impulse.iter().step_by(2).enumerate() {
                    let (sin, cos) = (w * i as f64).sin_cos();
                    re += sample * cos;
                    im += sample * sin;
                }
                let error = 20.0 * re.hypot(im).log10() - f64::from(target);
                assert!(error.abs() < 1e-6, "{rate} Hz, {f} Hz: {error} dB");
            }
        }
    }

    /// One slider moves its own band and leaves the neighbours' centres
    /// alone, even at the top, and two raised together hold what is between.
    #[test]
    fn a_slider_leaves_its_neighbours_centres_alone() {
        let mut settings = EqSettings::default();
        settings.bands_db[8] = 12.0; // 8 kHz
        let curve = settings.curve();
        assert!((curve.db_at(8_000.0) - 12.0).abs() < 0.3);
        for hz in [1_000.0, 4_000.0, 16_000.0] {
            let db = curve.db_at(hz);
            assert!(db.abs() < 0.3, "{hz} Hz moved {db:.1}");
        }
        settings.bands_db[7] = 12.0; // 4 kHz too
        let between = settings.curve().db_at(5_657.0);
        assert!(
            (11.0..13.5).contains(&between),
            "between plays {between:.1}"
        );
    }

    /// The outer sliders reach past their centres, to the ends of hearing.
    #[test]
    fn published_banks_match_live_solving_at_both_device_rates() {
        for rate in [44_100, 48_000] {
            let shared = shared();
            let mut a = Processor::at_rate(shared.clone(), rate);
            let other = super::shared();
            let mut b = Processor::at_rate(other.clone(), rate);
            let mut settings = EqSettings {
                on: true,
                ..Default::default()
            };
            settings.engine.graphic[5] = 3.;
            settings.bands_db[4] = -2.;
            shared.publish(settings);
            *other.lock().unwrap() = settings;
            assert_eq!(
                shared.coefficients.lock().unwrap().as_ref().unwrap().rate,
                rate
            );
            let mut x = vec![0.05; 4096];
            let mut y = x.clone();
            a.process(&mut x);
            b.process(&mut y);
            assert_eq!(x, y);
        }
    }

    #[test]
    fn the_outer_sliders_reach_the_ends() {
        let mut settings = EqSettings::default();
        settings.bands_db[0] = 12.0;
        settings.bands_db[9] = 12.0;
        let curve = settings.curve();
        for hz in [24.0, 19_000.0] {
            assert!(curve.db_at(hz) > 5.0, "{hz} Hz gets {:.1}", curve.db_at(hz));
        }
        assert!(curve.db_at(500.0).abs() < 0.3);
    }

    /// With headroom, a preset changes the sound of music, not its volume,
    /// and still raises what it is there to raise.
    #[test]
    fn comparison_never_boosts_and_leaves_bypass_alone() {
        let a = EqSettings {
            on: true,
            ..Default::default()
        };
        let b = EqSettings {
            preamp_db: -5.,
            ..a
        };
        let [x, y] = EqSettings::compare([a, b], 44100).unwrap();
        assert_eq!(x, y);
        assert_eq!(x.preamp_db, -5.);
        assert!(EqSettings::compare([a, EqSettings::default()], 44100).is_none());
        let pure = EqSettings {
            engine: engine::Engine {
                mode: engine::Mode::Pure,
                ..a.engine
            },
            ..a
        };
        assert!(EqSettings::compare([pure, b], 48000).is_none());
    }

    #[test]
    fn headroom_keeps_the_loudness_and_leaves_the_boost_audible() {
        for preset in PRESETS {
            let settings = EqSettings {
                on: true,
                bands_db: preset.bands_db,
                headroom: true,
                ..EqSettings::default()
            };
            let curve = settings.curve();
            let sum = |gain: &dyn Fn(f32) -> f32| -> f64 {
                BANDS
                    .iter()
                    .zip(LOUDNESS)
                    .map(|(hz, weight)| 10f64.powf((weight + f64::from(gain(*hz))) / 10.0))
                    .sum()
            };
            let louder = 10.0 * (sum(&|hz| curve.db_at(hz)) / sum(&|_| 0.0)).log10();
            assert!(
                louder < 0.05,
                "{} plays {louder:+.2} dB louder",
                preset.name
            );
            let top = preset.bands_db.iter().copied().fold(0.0, f32::max);
            assert!(
                settings.headroom_db() <= top * 0.65,
                "{} loses {:.1} of its {top:.1} dB",
                preset.name,
                settings.headroom_db()
            );
        }
        let cut = EqSettings {
            bands_db: [-6.0; 10],
            headroom: true,
            ..EqSettings::default()
        };
        assert_eq!(cut.headroom_db(), 0.0, "a cut needs no room");
    }

    /// Moving a slider while a tone plays bends the wave without a step in
    /// it, and arrives at the new level.
    #[test]
    fn a_change_while_playing_makes_no_click() {
        let shared = shared();
        let mut processor = Processor::new(shared.clone());
        let mut samples = tone(100.0, 44_100);
        for (index, block) in samples.chunks_mut(1024).enumerate() {
            if index == 10 {
                let mut settings = shared.lock().unwrap();
                settings.on = true;
                settings.preamp_db = -12.0;
                settings.bands_db[0] = 12.0;
            }
            processor.process(block);
        }
        let left: Vec<f64> = samples.iter().step_by(2).copied().collect();
        // A 100 Hz tone at a quarter of full scale curves by at most this
        // much from one sample to the next; a click bends it far more.
        let bend = left
            .windows(3)
            .map(|w| (w[0] - 2.0 * w[1] + w[2]).abs())
            .fold(0.0, f64::max);
        let natural = 0.25 * (std::f64::consts::TAU * 100.0 / f64::from(SAMPLE_RATE)).powi(2);
        assert!(bend < natural * 1.5, "bends by {}", bend / natural);
        let fell = 20.0 * (rms(&samples[60_000..]) / rms(&tone(100.0, 14_100))).log10();
        assert!((-13.0..-8.0).contains(&fell), "{fell:.1} dB");
    }

    #[test]
    fn every_preset_stays_within_the_range() {
        assert_eq!(PRESETS[0].name, "Flat");
        for preset in PRESETS {
            assert!(
                preset.bands_db.iter().all(|band| band.abs() <= RANGE_DB),
                "{} leaves the range",
                preset.name
            );
        }
    }
}
