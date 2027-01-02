//! Keeps a strong bass boost from turning down or distorting the rest.
//!
//! The boosted and the unboosted signal run side by side. Where their sum
//! would pass the output's ceiling, only the boost gives way, a few
//! milliseconds ahead of the peak. Voices and highs keep their level, and
//! while there is room the curve plays exactly as it is drawn.

/// Peaks the boost makes room for, just under the limiter's knee.
const CEILING: f64 = 0.77;
/// The way down to a peak, and so the delay of the signal.
const AHEAD_SECONDS: f64 = 0.006;
/// Longer than half a cycle of 35 Hz: the gain never follows the wave.
const HOLD_SECONDS: f64 = 0.015;
const RELEASE_SECONDS: f64 = 0.16;
/// Part of the boost's loudness taken off where the volume leaves no room.
const MAKE_ROOM: f64 = 0.5;

pub(super) struct Guard {
    /// The unboosted signal and what the boost adds, waiting for their gain.
    held: Box<[[f64; 4]]>,
    at: usize,
    /// Falling-to-rising minima of the wanted gain over the hold.
    low: Box<[(u64, f64)]>,
    first: usize,
    count: usize,
    hold: u64,
    clock: u64,
    release: f64,
    gain: f64,
    steps: Box<[f64]>,
    sum: f64,
    ceiling: f64,
    lift: f64,
    room: f64,
    room_wanted: f64,
    room_k: f64,
}

impl Guard {
    /// `lift` is how much louder the boost makes ordinary music, in decibels.
    pub(super) fn new(rate: f64, lift: f64, volume: f64) -> Self {
        let ahead = ((AHEAD_SECONDS * rate) as usize).max(1);
        let hold = ((HOLD_SECONDS * rate) as usize).max(ahead);
        let mut guard = Self {
            held: vec![[0.0; 4]; ahead].into(),
            at: 0,
            low: vec![(0, 1.0); hold + 1].into(),
            first: 0,
            count: 0,
            hold: hold as u64,
            clock: 0,
            release: 1.0 - (-1.0 / (RELEASE_SECONDS * rate)).exp(),
            gain: 1.0,
            steps: vec![1.0; ahead].into(),
            sum: ahead as f64,
            ceiling: CEILING,
            lift,
            room: 1.0,
            room_wanted: 1.0,
            room_k: 1.0 - (-1.0 / (0.03 * rate)).exp(),
        };
        guard.volume(volume);
        guard.room = guard.room_wanted;
        guard
    }

    /// The fader comes after this stage, so a lower one leaves more room.
    pub(super) fn volume(&mut self, volume: f64) {
        let volume = volume.clamp(1e-4, 1.0);
        self.ceiling = CEILING / volume;
        let short = (self.lift + 20.0 * volume.log10()).max(0.0);
        self.room_wanted = 10f64.powf(-short * MAKE_ROOM / 20.0);
    }

    /// Goes on from where another curve's guard stood, so that moving a
    /// control while the bass is held back lets nothing through.
    pub(super) fn follow(&mut self, before: &Self) {
        self.gain = before.gain;
        self.steps.fill(self.gain);
        self.sum = self.gain * self.steps.len() as f64;
    }

    pub(super) fn reset(&mut self) {
        self.held.fill([0.0; 4]);
        self.steps.fill(1.0);
        self.sum = self.steps.len() as f64;
        self.at = 0;
        self.first = 0;
        self.count = 0;
        self.clock = 0;
        self.gain = 1.0;
        self.room = self.room_wanted;
    }

    /// `after` is a gain still to come that the ceiling has to allow for.
    #[inline]
    pub(super) fn run(&mut self, plain: [f64; 2], boosted: [f64; 2], after: f64) -> [f64; 2] {
        self.room += (self.room_wanted - self.room) * self.room_k;
        let plain = plain.map(|s| s * self.room);
        let boosted = boosted.map(|s| s * self.room);
        let ceiling = self.ceiling / after;
        let mut wanted = 1.0_f64;
        for (plain, boosted) in plain.iter().zip(boosted) {
            if boosted.abs() > ceiling {
                let side = boosted.signum();
                let added = (boosted - plain) * side;
                // Without its boost the peak is no lower: nothing to gain.
                if added > 0.0 {
                    wanted = wanted.min(((ceiling - plain * side) / added).max(0.0));
                }
            }
        }

        let size = self.low.len();
        while self.count > 0 && self.low[(self.first + self.count - 1) % size].1 >= wanted {
            self.count -= 1;
        }
        self.low[(self.first + self.count) % size] = (self.clock, wanted);
        self.count += 1;
        if self.clock - self.low[self.first].0 >= self.hold {
            self.first = (self.first + 1) % size;
            self.count -= 1;
        }
        self.clock += 1;
        let low = self.low[self.first].1;
        self.gain = if low < self.gain {
            low
        } else {
            self.gain + (low - self.gain) * self.release
        };
        if self.gain > 0.999_999 {
            self.gain = self.gain.max(low);
        }

        let late = std::mem::replace(
            &mut self.held[self.at],
            [
                plain[0],
                plain[1],
                boosted[0] - plain[0],
                boosted[1] - plain[1],
            ],
        );
        self.sum += self.gain - self.steps[self.at];
        self.steps[self.at] = self.gain;
        self.at += 1;
        if self.at == self.steps.len() {
            self.at = 0;
            // Rounding must not add up over an evening.
            self.sum = self.steps.iter().sum();
        }
        let gain = self.sum / self.steps.len() as f64;
        [late[0] + late[2] * gain, late[1] + late[3] * gain]
    }
}
