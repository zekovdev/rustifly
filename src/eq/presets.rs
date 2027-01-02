//! Linked listening presets. Resolve against the filters already in the chain
//! when coefficients change, never by analysing or storing playback samples.
use super::engine::{CENTRES, FILTERS, Peak};
use super::{BANDS, Biquad, RANGE_DB};
use serde::{Deserialize, Serialize};

fn response(bank: &[Biquad], hz: f32) -> f32 {
    bank.iter().map(|f| f.gain_db_at(hz.into())).sum::<f64>() as f32
}

// Keep the full accent at a flat point. Back off when the preceding controls
// already emphasise (or attenuate) that frequency in the same direction.
fn accent(db: f32, base: f32) -> f32 {
    db * (1. - base * db.signum() / RANGE_DB).clamp(0., 1.)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fine {
    Auto,
    Sub,
    Kick,
    Warm,
    Voices,
    Air,
    Soft,
}

impl Fine {
    // Broad accents, specified as (centre, gain, width in octaves at half gain).
    fn colour(self, hz: f32) -> f32 {
        let lobes = match self {
            Self::Auto => return 0.,
            Self::Sub => [(38., 2., 1.3), (145., -0.8, 1.1)],
            Self::Kick => [(85., 1.8, 1.), (260., -0.8, 1.1)],
            Self::Warm => [(195., 1.4, 1.8), (3800., -0.7, 1.6)],
            Self::Voices => [(2100., 1.6, 1.6), (340., -0.9, 1.1)],
            Self::Air => [(11000., 1.6, 1.3), (5200., -0.5, 0.8)],
            Self::Soft => [(3600., -1.6, 1.3), (7600., -1., 0.9)],
        };
        lobes
            .into_iter()
            .map(|(centre, db, width)| db * (-4. * ((hz / centre).log2() / width).powi(2)).exp2())
            .sum()
    }

    pub(super) fn gains(self, ten: &[f32; 10], bank: &[Biquad], rate: f64) -> [f32; 31] {
        let bands = super::active_bands(rate);
        CENTRES.map(|hz| {
            if f64::from(hz) >= rate * 0.49 {
                return 0.;
            }
            let base = response(bank, hz);
            // Correct only the residual between octave centres. Leave the
            // two endpoints' natural roll-off alone, especially near Nyquist.
            let i = bands.partition_point(|&f| f < hz);
            let trim = if i > 0 && i < bands.len() {
                let t = (hz / BANDS[i - 1]).log2() / (BANDS[i] / BANDS[i - 1]).log2();
                let target = ten[i - 1] + t * (ten[i] - ten[i - 1]);
                (target - base).clamp(-1.5, 1.5)
            } else {
                0.
            };
            let db = trim + accent(self.colour(hz), base + trim);
            db.clamp(-2.5, 2.5)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Focus {
    Weight,
    Attack,
    Body,
    Clarity,
    Speech,
    Detail,
}

fn peaks(points: &[(f32, f32, f32)]) -> [Peak; FILTERS] {
    let mut result = BANDS.map(|hz| Peak {
        hz,
        ..Default::default()
    });
    for (p, &(hz, db, q)) in result.iter_mut().zip(points) {
        *p = Peak { hz, db, q };
    }
    result
}

impl Focus {
    pub(super) fn peaks(self, bank: &[Biquad]) -> [Peak; FILTERS] {
        let mut filters = peaks(match self {
            Self::Weight => &[(44., 1.8, 1.1), (135., -0.9, 1.4)],
            Self::Attack => &[(78., 1.4, 1.5), (245., -1., 1.3), (3200., 0.7, 1.1)],
            Self::Body => &[(185., 1.3, 0.95), (480., -0.6, 1.45)],
            Self::Clarity => &[(315., -1.5, 1.1), (2400., 1.2, 1.)],
            Self::Speech => &[(110., -1.8, 0.8), (1850., 1.6, 1.), (6800., -1., 2.)],
            Self::Detail => &[(4400., -0.65, 1.5), (10500., 1.45, 0.9)],
        });
        for p in &mut filters {
            if p.db != 0. {
                p.db = accent(p.db, response(bank, p.hz));
            }
        }
        filters
    }
}

/// Listening aids for specific symptoms, never claimed to be a measurement
/// of the selected output. These are cuts only and replace no imported data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Relief {
    Rumble,
    Boom,
    Mud,
    Nasal,
    Harsh,
    Sibilance,
}

impl Relief {
    pub fn peaks(self) -> [Peak; FILTERS] {
        peaks(match self {
            Self::Rumble => &[(32., -3., 0.9)],
            Self::Boom => &[(105., -2.5, 1.25)],
            Self::Mud => &[(280., -2., 1.1)],
            Self::Nasal => &[(1050., -1.7, 1.6)],
            Self::Harsh => &[(3400., -2., 1.35)],
            Self::Sibilance => &[(7200., -2.5, 2.)],
        })
    }
}
