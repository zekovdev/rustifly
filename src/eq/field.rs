//! What the Tune page does after its curve: virtual speakers for headphones,
//! a wider stage for real ones, and a slow level control.
use super::Biquad;
use super::engine::{Loudness, Tune};

/// Radius of a head in metres, and the speed of sound.
const HEAD: f64 = 0.0875;
const SOUND: f64 = 343.0;
/// How far the level control may move the music, in decibels.
const REACH: f64 = 9.0;
/// Early reflections for each ear: seconds, which speaker, level. Uneven
/// times keep them from ringing at one pitch.
const WALLS: [[(f64, usize, f64); 3]; 2] = [
    [(0.0071, 0, 0.62), (0.0137, 1, -0.55), (0.0229, 0, 0.41)],
    [(0.0089, 1, 0.62), (0.0163, 0, -0.55), (0.0267, 1, 0.41)],
];
/// The reflections together at full strength, against the direct sound.
const ROOM: f64 = 0.2;

fn pole(hz: f64, rate: f64) -> f64 {
    1.0 - (-std::f64::consts::TAU * hz / rate).exp()
}

/// Two speakers in front of a head. Both ears hear what is common to them
/// alike, so a voice in the middle stays as it was recorded. Only the
/// difference between the speakers passes around the head: later, and with
/// the highs in its shadow.
struct Speakers {
    /// Left, right and their half difference.
    ring: Box<[[f64; 3]]>,
    at: usize,
    whole: usize,
    part: f64,
    /// The far ear against the near one: one zero, one pole.
    shadow: [f64; 3],
    shadow_at: [f64; 2],
    cross: f64,
    walls: [[(usize, usize, f64); 3]; 2],
    /// Walls take the highs, and the bass stays dry.
    dull: [f64; 2],
    thin: [f64; 2],
    dull_k: f64,
    thin_k: f64,
}

impl Speakers {
    fn new(tune: &Tune, rate: f64) -> Self {
        let angle = f64::from(tune.angle).to_radians();
        let strength = f64::from(tune.strength);
        let delay = HEAD / SOUND * (angle + angle.sin()) * rate;
        // Brown and Duda's model of a round head, by the angle between the
        // speaker and the ear's own axis.
        let highs = |incidence: f64| 1.05 + 0.95 * (incidence * 1.2).cos();
        let front = std::f64::consts::FRAC_PI_2;
        let (near, far) = (highs(front - angle), highs(front + angle));
        let k = rate * HEAD / SOUND;
        let norm = (1.0 + near * k).recip();
        Self {
            ring: vec![[0.0; 3]; (0.027 * rate) as usize + 2].into(),
            at: 0,
            whole: delay as usize,
            part: delay.fract(),
            shadow: [
                (1.0 + far * k) * norm,
                (1.0 - far * k) * norm,
                (1.0 - near * k) * norm,
            ],
            shadow_at: [0.0; 2],
            cross: strength * 0.95,
            walls: WALLS.map(|ear| {
                ear.map(|(time, speaker, level)| {
                    ((time * rate) as usize, speaker, level * ROOM * strength)
                })
            }),
            dull: [0.0; 2],
            thin: [0.0; 2],
            dull_k: pole(4500.0, rate),
            thin_k: pole(350.0, rate),
        }
    }

    fn reset(&mut self) {
        self.ring.fill([0.0; 3]);
        self.shadow_at = [0.0; 2];
        self.dull = [0.0; 2];
        self.thin = [0.0; 2];
    }

    #[inline]
    fn run(&mut self, frame: &mut [f64; 2]) {
        let size = self.ring.len();
        let side = (frame[0] - frame[1]) * 0.5;
        self.ring[self.at] = [frame[0], frame[1], side];
        let back = |frames: usize| {
            if self.at >= frames {
                self.at - frames
            } else {
                self.at + size - frames
            }
        };
        let (near, next) = (
            self.ring[back(self.whole)][2],
            self.ring[back(self.whole + 1)][2],
        );
        let late = near + (next - near) * self.part;
        let [b0, b1, a1] = self.shadow;
        let [before, out] = self.shadow_at;
        let shaded = b0 * late + b1 * before - a1 * out;
        self.shadow_at = [late, shaded];
        let echoes = self.walls.map(|ear| {
            ear.iter()
                .map(|&(frames, speaker, level)| self.ring[back(frames)][speaker] * level)
                .sum::<f64>()
        });
        self.at += 1;
        if self.at == size {
            self.at = 0;
        }
        frame[0] -= shaded * self.cross;
        frame[1] += shaded * self.cross;
        for (ear, echo) in echoes.into_iter().enumerate() {
            self.dull[ear] += (echo - self.dull[ear]) * self.dull_k;
            self.thin[ear] += (self.dull[ear] - self.thin[ear]) * self.thin_k;
            frame[ear] += self.dull[ear] - self.thin[ear];
        }
    }
}

/// Follows the loudness of whole passages rather than single beats, under the
/// K weighting of BS.1770. Unweighted, a strong bass would turn the voices
/// down.
struct Level {
    head: Biquad,
    low: [[f64; 2]; 2],
    low_k: f64,
    power: f64,
    count: u32,
    every: u32,
    /// Blocks heard so far, up to the length of the long average.
    heard: f64,
    long: f64,
    short: f64,
    gain: f64,
    wanted: f64,
    rise: f64,
    fall: f64,
    target: f64,
    amount: f64,
}

/// Blocks of 10 ms in the long and the short average.
const LONG: f64 = 300.0;
const SHORT: f64 = 40.0;

impl Level {
    fn new(tune: &Tune, rate: f64) -> Self {
        Self {
            head: Biquad::shelf(
                true,
                1500.0,
                std::f64::consts::FRAC_1_SQRT_2,
                4.0,
                rate.max(8000.0),
            ),
            low: [[0.0; 2]; 2],
            low_k: pole(38.0, rate),
            power: 0.0,
            count: 0,
            every: (rate * 0.01).max(1.0) as u32,
            heard: 0.0,
            long: 0.0,
            short: 0.0,
            gain: 1.0,
            wanted: 1.0,
            rise: pole(0.12, rate),
            fall: pole(0.5, rate),
            target: match tune.loudness {
                Loudness::Quiet => -26.0,
                Loudness::Balanced => -20.0,
                Loudness::Loud => -15.0,
            },
            amount: f64::from(tune.level),
        }
    }

    fn reset(&mut self) {
        self.head.z1 = [0.0; 2];
        self.head.z2 = [0.0; 2];
        self.low = [[0.0; 2]; 2];
        self.power = 0.0;
        self.count = 0;
        self.heard = 0.0;
        self.long = 0.0;
        self.short = 0.0;
        self.gain = 1.0;
        self.wanted = 1.0;
    }

    #[inline]
    fn run(&mut self, frame: &mut [f64; 2]) {
        let mut ear = *frame;
        self.head.run(&mut ear);
        for stage in &mut self.low {
            for (sample, low) in ear.iter_mut().zip(stage) {
                *low += (*sample - *low) * self.low_k;
                *sample -= *low;
            }
        }
        self.power += (ear[0] * ear[0] + ear[1] * ear[1]) * 0.5;
        self.count += 1;
        if self.count >= self.every {
            self.block();
        }
        let k = if self.wanted < self.gain {
            self.fall
        } else {
            self.rise
        };
        self.gain += (self.wanted - self.gain) * k;
        frame[0] *= self.gain;
        frame[1] *= self.gain;
    }

    fn block(&mut self) {
        let power = self.power / f64::from(self.count);
        self.power = 0.0;
        self.count = 0;
        let db = |power: f64| 10.0 * power.max(1e-12).log10();
        // Silence and fade-outs are left alone.
        if db(power) < -55.0 {
            return;
        }
        self.heard = (self.heard + 1.0).min(LONG);
        // A quiet passage counts little, so that it may stay quiet.
        let part = if db(power) < db(self.long) - 10.0 {
            0.2
        } else {
            1.0
        };
        self.long += (power - self.long) * part / self.heard;
        self.short += (power - self.short) / self.heard.min(SHORT);
        // A sudden loud song is not waited for.
        let now = db(self.long).max(db(self.short) - 4.0);
        let change = ((self.target - now) * self.amount).clamp(-REACH, REACH);
        self.wanted = 10f64.powf(change / 20.0);
    }
}

pub(super) struct Field {
    speakers: Option<Speakers>,
    width: f64,
    low_side: f64,
    side_k: f64,
    level: Option<Level>,
}

impl Field {
    pub(super) fn new(tune: &Tune, rate: f64) -> Option<Self> {
        let speakers = tune.spatial && tune.headphones && tune.strength > 0.0;
        let width = if tune.spatial && !tune.headphones {
            f64::from(tune.width)
        } else {
            0.0
        };
        let level = tune.smart && tune.level > 0.0;
        if !tune.on || !(speakers || width > 0.0 || level) {
            return None;
        }
        Some(Self {
            speakers: speakers.then(|| Speakers::new(tune, rate)),
            width,
            low_side: 0.0,
            side_k: pole(240.0, rate),
            level: level.then(|| Level::new(tune, rate)),
        })
    }

    /// Goes on from the level another setting had reached, so that moving a
    /// control does not start the level over.
    pub(super) fn follow(&mut self, before: &Self) {
        if let (Some(level), Some(before)) = (&mut self.level, &before.level) {
            level.heard = before.heard;
            level.long = before.long;
            level.short = before.short;
            level.gain = before.gain;
            level.wanted = before.wanted;
        }
    }

    /// What the level control does to the music at the moment.
    pub(super) fn gain(&self) -> f64 {
        self.level.as_ref().map_or(1.0, |level| level.gain)
    }

    pub(super) fn reset(&mut self) {
        self.low_side = 0.0;
        if let Some(speakers) = &mut self.speakers {
            speakers.reset();
        }
        if let Some(level) = &mut self.level {
            level.reset();
        }
    }

    #[inline]
    pub(super) fn run(&mut self, frame: &mut [f64; 2]) {
        if let Some(speakers) = &mut self.speakers {
            speakers.run(frame);
        }
        if self.width > 0.0 {
            // The bass stays in the middle.
            let side = (frame[0] - frame[1]) * 0.5;
            self.low_side += (side - self.low_side) * self.side_k;
            let extra = (side - self.low_side) * self.width;
            frame[0] += extra;
            frame[1] -= extra;
        }
        if let Some(level) = &mut self.level {
            level.run(frame);
        }
    }
}
