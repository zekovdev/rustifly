//! Look-ahead soft-knee limiter for final audio output.
//!
//! Equalizer and preamp boosts can exceed full scale. Hard clipping would add
//! audible harmonics, so this limiter reduces gain before the output:
//!
//! - Both channels use the same gain to preserve the stereo image.
//! - Fast attack and slow release catch transients without pumping.
//! - A soft knee introduces gain reduction gradually.
//! - An 8x sidechain estimates inter-sample peaks without resampling the audio.
//! - Eight milliseconds of look-ahead lets gain settle before a peak arrives.
//!
//! Signals that stay below the knee pass unchanged. A final clamp only guards against
//! numerical overshoot.

/// Limiting threshold, below full scale to allow for inter-sample peaks.
///
/// Unity gain ends at -2 dBFS. This is the primary output limiter;
/// upstream track normalization has a separate overload guard.
const THRESHOLD_DB: f64 = -1.0;
/// Width of the soft knee below the threshold.
const KNEE_DB: f64 = 2.0;
/// Attack and release times in milliseconds.
const ATTACK_MS: f64 = 1.5;
const RELEASE_MS: f64 = 100.0;
/// Look-ahead duration, long enough for the attack to settle.
const LOOKAHEAD_MS: f64 = 8.0;

/// One-pole smoothing coefficient for a time constant in milliseconds:
/// the fraction of the distance left to travel each sample.
fn coefficient(ms: f64, sample_rate: f64) -> f64 {
    if ms <= 0.0 {
        return 1.0;
    }
    1.0 - (-1.0 / (ms / 1000.0 * sample_rate)).exp()
}

fn to_db(linear: f64) -> f64 {
    20.0 * linear.max(1e-12).log10()
}

fn from_db(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Gain reduction for a signal `over_db` above the threshold.
/// Uses a quadratic curve through the knee.
fn reduction_db(over_db: f64) -> f64 {
    if over_db <= -KNEE_DB / 2.0 {
        0.0
    } else if over_db >= KNEE_DB / 2.0 {
        over_db
    } else {
        let above = over_db + KNEE_DB / 2.0;
        above * above / (2.0 * KNEE_DB)
    }
}

const POINTS: usize = 32;
const QUIET: f64 = 0.30;

/// An 8x peak detector, not an upsampler in the audible path. The original
/// samples and seven fractional phases share one envelope. The extra phases
/// arrive 16 frames late, inside the existing eight milliseconds of lookahead.
struct Detector {
    history: [[f64; 2]; POINTS * 2],
    cursor: usize,
    active: usize,
    kernel: &'static Kernel,
    #[cfg(target_arch = "x86_64")]
    avx2: bool,
}

struct Kernel {
    even: [[f64; 4]; POINTS / 2],
    odd: [[f64; 4]; POINTS / 2],
}

impl Kernel {
    fn new() -> Self {
        // DC-normalized fractional delay, Kaiser beta 4. I0's constant
        // denominator cancels in the normalization.
        let phase = |offset: f64| {
            let weights: [f64; POINTS] = std::array::from_fn(|i| {
                let half = (POINTS / 2) as f64;
                let x = i as f64 + 1.0 - half - offset;
                let angle = std::f64::consts::PI * x;
                let arg = 4.0 * (1.0 - (x / half).powi(2));
                let mut window = 1.0;
                for k in (1..=14).rev() {
                    window = 1.0 + arg * window / f64::from(k * k);
                }
                angle.sin() / angle * window
            });
            let sum = weights.iter().sum::<f64>();
            weights.map(|w| w / sum)
        };
        let phases = [phase(0.125), phase(0.25), phase(0.375), phase(0.5)];
        let kernel = |sign: f64| {
            std::array::from_fn(|i| phases.map(|q| (q[i] + sign * q[POINTS - 1 - i]) * 0.5))
        };
        Self {
            even: kernel(1.),
            odd: kernel(-1.),
        }
    }
}

// Keep the portable release's two rounding steps even on CPUs that could
// fuse them. Only an explicit FMA build uses the local profile's arithmetic.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn accumulate(
    sum: std::arch::x86_64::__m256d,
    signal: std::arch::x86_64::__m256d,
    weight: std::arch::x86_64::__m256d,
) -> std::arch::x86_64::__m256d {
    use std::arch::x86_64::*;
    #[cfg(target_feature = "fma")]
    unsafe {
        _mm256_fmadd_pd(signal, weight, sum)
    }
    #[cfg(not(target_feature = "fma"))]
    unsafe {
        _mm256_add_pd(sum, _mm256_mul_pd(signal, weight))
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn detect_avx2(
    even: &[[f64; 4]; POINTS / 2],
    odd: &[[f64; 4]; POINTS / 2],
    samples: &[[f64; 2]],
) -> f64 {
    use std::arch::x86_64::*;
    unsafe {
        let mut le = _mm256_setzero_pd();
        let mut lo = _mm256_setzero_pd();
        let mut re = _mm256_setzero_pd();
        let mut ro = _mm256_setzero_pd();
        #[inline(always)]
        unsafe fn widen(v: std::arch::x86_64::__m128d) -> std::arch::x86_64::__m256d {
            unsafe { _mm256_insertf128_pd(_mm256_castpd128_pd256(v), v, 1) }
        }
        for j in 0..POINTS / 2 {
            let a = _mm_loadu_pd(samples.get_unchecked(j).as_ptr());
            let b = _mm_loadu_pd(samples.get_unchecked(POINTS - 1 - j).as_ptr());
            let plus = _mm_add_pd(a, b);
            let minus = _mm_sub_pd(a, b);
            let lp = widen(_mm_unpacklo_pd(plus, plus));
            let rp = widen(_mm_unpackhi_pd(plus, plus));
            let lm = widen(_mm_unpacklo_pd(minus, minus));
            let rm = widen(_mm_unpackhi_pd(minus, minus));
            let e = _mm256_loadu_pd(even.get_unchecked(j).as_ptr());
            let o = _mm256_loadu_pd(odd.get_unchecked(j).as_ptr());
            le = accumulate(le, lp, e);
            re = accumulate(re, rp, e);
            lo = accumulate(lo, lm, o);
            ro = accumulate(ro, rm, o);
        }
        let (mut le_a, mut lo_a, mut re_a, mut ro_a) = ([0f64; 4], [0f64; 4], [0f64; 4], [0f64; 4]);
        _mm256_storeu_pd(le_a.as_mut_ptr(), le);
        _mm256_storeu_pd(lo_a.as_mut_ptr(), lo);
        _mm256_storeu_pd(re_a.as_mut_ptr(), re);
        _mm256_storeu_pd(ro_a.as_mut_ptr(), ro);
        let mut best = 0f64;
        for j in 0..4 {
            best = best
                .max(le_a[j].abs() + lo_a[j].abs())
                .max(re_a[j].abs() + ro_a[j].abs());
        }
        best
    }
}

/// Both windows share kernel loads and broadcasts, preserving the tap
/// order and rounding of the single-window path.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn detect_avx2_pair(
    even: &[[f64; 4]; POINTS / 2],
    odd: &[[f64; 4]; POINTS / 2],
    s0: &[[f64; 2]],
    s1: &[[f64; 2]],
) -> [f64; 2] {
    use std::arch::x86_64::*;
    unsafe {
        #[inline(always)]
        unsafe fn widen(v: __m128d) -> __m256d {
            unsafe { _mm256_insertf128_pd(_mm256_castpd128_pd256(v), v, 1) }
        }
        macro_rules! tap {
            ($s:expr, $le:ident, $re:ident, $lo:ident, $ro:ident, $i:expr, $e:expr, $o:expr) => {{
                let a = _mm_loadu_pd($s.get_unchecked($i).as_ptr());
                let b = _mm_loadu_pd($s.get_unchecked(POINTS - 1 - $i).as_ptr());
                let plus = _mm_add_pd(a, b);
                let minus = _mm_sub_pd(a, b);
                $le = accumulate($le, widen(_mm_unpacklo_pd(plus, plus)), $e);
                $re = accumulate($re, widen(_mm_unpackhi_pd(plus, plus)), $e);
                $lo = accumulate($lo, widen(_mm_unpacklo_pd(minus, minus)), $o);
                $ro = accumulate($ro, widen(_mm_unpackhi_pd(minus, minus)), $o);
            }};
        }
        let z = _mm256_setzero_pd();
        let (mut le0, mut re0, mut lo0, mut ro0) = (z, z, z, z);
        let (mut le1, mut re1, mut lo1, mut ro1) = (z, z, z, z);
        for i in 0..POINTS / 2 {
            let e = _mm256_loadu_pd(even.get_unchecked(i).as_ptr());
            let o = _mm256_loadu_pd(odd.get_unchecked(i).as_ptr());
            tap!(s0, le0, re0, lo0, ro0, i, e, o);
            tap!(s1, le1, re1, lo1, ro1, i, e, o);
        }
        let best = |le: __m256d, re: __m256d, lo: __m256d, ro: __m256d| -> f64 {
            let (mut le_a, mut lo_a, mut re_a, mut ro_a) =
                ([0f64; 4], [0f64; 4], [0f64; 4], [0f64; 4]);
            _mm256_storeu_pd(le_a.as_mut_ptr(), le);
            _mm256_storeu_pd(lo_a.as_mut_ptr(), lo);
            _mm256_storeu_pd(re_a.as_mut_ptr(), re);
            _mm256_storeu_pd(ro_a.as_mut_ptr(), ro);
            let mut out = 0f64;
            for j in 0..4 {
                out = out
                    .max(le_a[j].abs() + lo_a[j].abs())
                    .max(re_a[j].abs() + ro_a[j].abs());
            }
            out
        };
        [best(le0, re0, lo0, ro0), best(le1, re1, lo1, ro1)]
    }
}

impl Detector {
    fn new() -> Self {
        // Normalized sample offsets are independent of device rate.
        static KERNEL: std::sync::LazyLock<Kernel> = std::sync::LazyLock::new(Kernel::new);
        Self {
            history: [[0.; 2]; POINTS * 2],
            cursor: 0,
            active: 0,
            kernel: &KERNEL,
            #[cfg(target_arch = "x86_64")]
            avx2: std::is_x86_feature_detected!("avx2"),
        }
    }

    fn reset(&mut self) {
        self.history.fill([0.0; 2]);
        self.active = 0;
        self.cursor = 0;
    }

    #[inline(always)]
    fn push(&mut self, frame: [f64; 2], knee: f64) -> f64 {
        let peak = frame[0].abs().max(frame[1].abs());
        self.history[self.cursor] = frame;
        self.history[self.cursor + POINTS] = frame;
        self.cursor = (self.cursor + 1) % POINTS;
        // The largest absolute coefficient sum is < 2.62. Even at unity
        // output volume a quiet window therefore cannot reach the knee.
        if peak > QUIET || knee < 0.79 {
            self.active = POINTS;
        }
        if self.active == 0 {
            return peak;
        }
        self.active -= 1;
        let samples = &self.history[self.cursor..self.cursor + POINTS];
        #[cfg(target_arch = "x86_64")]
        if self.avx2 {
            // SAFETY: AVX2 was detected at construction; the kernel arrays and
            // the 32-sample window are in place.
            let best = unsafe { detect_avx2(&self.kernel.even, &self.kernel.odd, samples) };
            return peak.max(best);
        }
        // Symmetric fractional phases share a pair of multiply-accumulates.
        // Four independent phase lanes, with no reassociation across taps.
        // max(|a + b|, |a - b|) = |a| + |b| for either channel.
        let mut le = [0.; 4];
        let mut lo = [0.; 4];
        let mut re = [0.; 4];
        let mut ro = [0.; 4];
        for i in 0..POINTS / 2 {
            let [l, r] = samples[i];
            let [x, y] = samples[POINTS - 1 - i];
            for j in 0..4 {
                le[j] += (l + x) * self.kernel.even[i][j];
                re[j] += (r + y) * self.kernel.even[i][j];
                lo[j] += (l - x) * self.kernel.odd[i][j];
                ro[j] += (r - y) * self.kernel.odd[i][j];
            }
        }
        let mut best = peak;
        for i in 0..4 {
            best = best
                .max(le[i].abs() + lo[i].abs())
                .max(re[i].abs() + ro[i].abs());
        }
        best
    }
}

impl Detector {
    /// Compute two consecutive peaks from overlapping windows. Write the second
    /// frame into the mirror first, leaving the oldest sample of the first window
    /// intact until both convolutions finish. This also works across ring wrap.
    #[inline(always)]
    fn push2(&mut self, frames: [[f64; 2]; 2], knee: f64) -> [f64; 2] {
        #[cfg(target_arch = "x86_64")]
        if self.avx2 {
            let at = self.cursor;
            let start = (at + 1) % POINTS;
            self.history[at] = frames[0];
            self.history[at + POINTS] = frames[0];
            self.history[start + POINTS] = frames[1];
            let mut peaks = frames.map(|[l, r]| l.abs().max(r.abs()));
            let needed = peaks.map(|peak| {
                if peak > QUIET || knee < 0.79 {
                    self.active = POINTS;
                }
                let active = self.active != 0;
                self.active = self.active.saturating_sub(1);
                active
            });
            let window = &self.history[start..=start + POINTS];
            let (even, odd) = (&self.kernel.even, &self.kernel.odd);
            // SAFETY: AVX2 was detected at construction. Both windows contain POINTS pairs.
            unsafe {
                match needed {
                    [true, true] => {
                        let best = detect_avx2_pair(even, odd, &window[..POINTS], &window[1..]);
                        peaks[0] = peaks[0].max(best[0]);
                        peaks[1] = peaks[1].max(best[1]);
                    }
                    [true, false] => {
                        peaks[0] = peaks[0].max(detect_avx2(even, odd, &window[..POINTS]))
                    }
                    [false, true] => peaks[1] = peaks[1].max(detect_avx2(even, odd, &window[1..])),
                    [false, false] => {}
                }
            }
            self.history[start] = frames[1];
            self.cursor = (start + 1) % POINTS;
            return peaks;
        }
        frames.map(|frame| self.push(frame, knee))
    }
}

/// Limiter state shared across audio blocks.
pub struct Limiter {
    /// A linked safety ceiling was needed during the most recent block.
    pub guarded: bool,
    bypass: f64,
    pure: bool,
    /// Current linear gain. One means no reduction.
    gain: f64,
    attack: f64,
    release: f64,
    /// The next slot holds the oldest frame. Initial silence preserves block lengths.
    held: Vec<[f64; 2]>,
    next: usize,
    // Descending raw peaks across the entire delay. Keep raw levels so a
    // volume change immediately applies to frames still waiting to play.
    peaks: std::collections::VecDeque<(usize, f64)>,
    clock: usize,
    detector: Detector,
}

impl Limiter {
    pub fn new(sample_rate: f64) -> Self {
        let lookahead = ((LOOKAHEAD_MS / 1000.0 * sample_rate).round() as usize).max(1);
        Self {
            guarded: false,
            bypass: 0.,
            pure: false,
            gain: 1.0,
            attack: coefficient(ATTACK_MS, sample_rate),
            release: coefficient(RELEASE_MS, sample_rate),
            held: vec![[0.0; 2]; lookahead],
            next: 0,
            peaks: std::collections::VecDeque::with_capacity(lookahead + 1),
            clock: 0,
            detector: Detector::new(),
        }
    }

    /// Forgets the signal, as a new limiter would start, without allocating.
    pub fn reset(&mut self) {
        self.guarded = false;
        self.bypass = 0.;
        self.pure = false;
        self.gain = 1.0;
        self.peaks.clear();
        self.clock = 0;
        self.detector.reset();
        self.next = 0;
        self.held.fill([0.0; 2]);
    }

    /// Keep a common delay across mode changes. The linked hard ceiling
    /// remains for invalid or out-of-range input even during bypass.
    pub fn set_pure(&mut self, pure: bool) {
        if self.pure && !pure && self.bypass == 1. {
            self.detector.reset();
            self.peaks.clear();
        }
        if self.clock == 0 {
            self.bypass = if pure { 1. } else { 0. };
        }
        self.pure = pure;
    }

    /// Limits interleaved stereo `frames` to `full_scale`.
    ///
    /// `full_scale` may exceed one when output volume is applied later. For
    /// example, at quarter volume a sample level of four reaches full scale.
    pub fn process(&mut self, frames: &mut [f64], full_scale: f64) {
        self.guarded = false;
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("avx2") {
            // SAFETY: checked once per buffer. The filter uses only safe slice access.
            unsafe { self.process_avx2(frames, full_scale) };
            return;
        }
        self.limit(frames, full_scale);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn process_avx2(&mut self, frames: &mut [f64], full_scale: f64) {
        self.limit(frames, full_scale);
    }

    #[inline(always)]
    fn remember(&mut self, incoming: f64) {
        if self
            .peaks
            .front()
            .is_some_and(|(at, _)| self.clock.wrapping_sub(*at) > self.held.len())
        {
            self.peaks.pop_front();
        }
        while self.peaks.back().is_some_and(|&(_, v)| v <= incoming) {
            self.peaks.pop_back();
        }
        self.peaks.push_back((self.clock, incoming));
        self.clock = self.clock.wrapping_add(1);
    }

    /// A quiet block at a settled gain only needs the original delay and gain.
    /// Keep the exact peak queue and filter history for the next block, even
    /// if its ceiling changes or it starts with a transient.
    #[inline(always)]
    fn delay_quiet(&mut self, mut pairs: &mut [[f64; 2]]) {
        let tail = &pairs[pairs.len() - POINTS..];
        self.detector.history[..POINTS].copy_from_slice(tail);
        self.detector.history[POINTS..].copy_from_slice(tail);
        self.detector.cursor = 0;

        let delay = self.held.len();
        self.clock = self.clock.wrapping_add(pairs.len());
        if pairs.len() > delay {
            self.peaks.clear();
        } else {
            while self
                .peaks
                .front()
                .is_some_and(|(at, _)| self.clock.wrapping_sub(*at) > delay + 1)
            {
                self.peaks.pop_front();
            }
        }
        // Build the new suffix at the front. A backwards scan keeps only
        // record highs, always retaining the most recent of equal peaks.
        let mut added = 0;
        let mut max = -1.0;
        for (i, pair) in pairs.iter().rev().take(delay + 1).enumerate() {
            let peak = pair[0].abs().max(pair[1].abs());
            if peak > max {
                max = peak;
                while self.peaks.len() > added && self.peaks.back().is_some_and(|&(_, v)| v <= peak)
                {
                    self.peaks.pop_back();
                }
                self.peaks
                    .push_front((self.clock.wrapping_sub(i + 1), peak));
                added += 1;
            }
        }
        if self.peaks.len() > added {
            self.peaks.rotate_left(added);
        }
        while !pairs.is_empty() {
            let end = (delay - self.next).min(pairs.len());
            let (block, rest) = pairs.split_at_mut(end);
            self.held[self.next..self.next + end].swap_with_slice(block);
            self.next += end;
            if self.next == delay {
                self.next = 0;
            }
            pairs = rest;
        }
    }

    #[inline(always)]
    fn limit(&mut self, frames: &mut [f64], full_scale: f64) {
        if !(full_scale.is_finite() && full_scale > 0.0) {
            return;
        }
        if self.pure && self.bypass == 1. && frames.len().is_multiple_of(2) {
            // Pure keeps the same delay. Swap contiguous runs and only
            // visit individual pairs when sanitisation or linked gain is needed.
            self.clock = self.clock.wrapping_add(frames.len() / 2);
            let mut pairs = frames.as_chunks_mut::<2>().0;
            while !pairs.is_empty() {
                let count = pairs.len().min(self.held.len() - self.next);
                let (block, rest) = pairs.split_at_mut(count);
                let slot = &mut self.held[self.next..self.next + count];
                slot.swap_with_slice(block);
                for v in slot.as_flattened_mut() {
                    if !v.is_finite() {
                        *v = 0.;
                    }
                }
                for frame in block {
                    let peak = frame[0].abs().max(frame[1].abs());
                    if peak > full_scale {
                        self.guarded = true;
                        for v in frame {
                            *v *= full_scale / peak;
                        }
                    }
                }
                self.next += count;
                if self.next == self.held.len() {
                    self.next = 0;
                }
                pairs = rest;
            }
            self.peaks.clear();
            self.gain = 1.;
            return;
        }
        if !self.pure && self.bypass==0. && full_scale >= 1.0
            && self.detector.active == 0
            && frames.len() >= POINTS * 2
            && frames.len().is_multiple_of(2)
            && self.peaks.front().is_none_or(|&(_, v)| v <= QUIET)
            // After a release the next gain can round back to exactly the
            // stored value, a few ulps below unity. Never snap it to one.
            && self.gain + (1.0 - self.gain) * self.release == self.gain
            && frames.iter().all(|v| v.abs() <= QUIET)
        {
            self.delay_quiet(frames.as_chunks_mut::<2>().0);
            if self.gain != 1.0 {
                for sample in frames {
                    *sample *= self.gain;
                }
            }
            return;
        }
        let threshold_db = to_db(full_scale) + THRESHOLD_DB;
        // Below the knee the target is exactly unity. Compare in the linear
        // domain so ordinary audio does not need a log and a power per frame.
        // Keep to_db's floor for very small ceilings and near-silent samples.
        let knee_start = from_db(threshold_db - KNEE_DB / 2.0);
        let knee_end = from_db(threshold_db + KNEE_DB / 2.0);
        let threshold = from_db(threshold_db);
        let delay = self.held.len();
        let clean = |v: f64| if v.is_finite() { v } else { 0.0 };
        let mut last_peak = -1.0;
        let mut target = 1.0;
        // Bound scratch space even when a decoder delivers a large packet.
        // Never restart the gain envelope or quiet fast path at a tile edge.
        let mut peaks = [0.0; 256];
        for block in frames.chunks_mut(peaks.len() * 2) {
            let (quads, rest) = block.as_chunks::<4>();
            for (dst, quad) in peaks.as_chunks_mut::<2>().0.iter_mut().zip(quads) {
                *dst = self.detector.push2(
                    [
                        [clean(quad[0]), clean(quad[1])],
                        [clean(quad[2]), clean(quad[3])],
                    ],
                    knee_start,
                );
            }
            for (dst, frame) in peaks[quads.len() * 2..].iter_mut().zip(rest.chunks(2)) {
                *dst = self.detector.push(
                    [clean(frame[0]), frame.get(1).copied().map_or(0.0, clean)],
                    knee_start,
                );
            }
            for (frame, &incoming) in block.chunks_mut(2).zip(&peaks) {
                let pair = [clean(frame[0]), clean(frame.get(1).copied().unwrap_or(0.0))];
                // A one-frame hit must drive attack until its delayed copy
                // leaves. Every peak enters and leaves the queue at most once.
                self.remember(incoming);
                let peak = self.peaks[0].1.max(1e-12);
                if peak != last_peak {
                    target = if peak <= knee_start {
                        1.0
                    } else if peak >= knee_end {
                        threshold / peak
                    } else {
                        from_db(-reduction_db(to_db(peak) - threshold_db))
                    };
                    last_peak = peak;
                }
                // Reduce gain quickly and restore it slowly.
                let coefficient = if target < self.gain {
                    self.attack
                } else {
                    self.release
                };
                self.gain += (target - self.gain) * coefficient;

                let due = std::mem::replace(&mut self.held[self.next], pair);
                self.next += 1;
                if self.next == delay {
                    self.next = 0;
                }
                // Even extreme boosts or a suddenly lowered ceiling must not
                // distort just one channel. Keep the guard linked, too.
                let level = due[0].abs().max(due[1].abs());
                if level * self.gain > full_scale {
                    self.guarded = true;
                    self.gain = threshold.min(full_scale) / level;
                }
                let gain = if self.pure || self.bypass > 0. {
                    let step = 1. / (delay as f64 * 2.);
                    self.bypass = if self.pure {
                        (self.bypass + step).min(1.)
                    } else {
                        (self.bypass - step).max(0.)
                    };
                    (self.gain + (1. - self.gain) * self.bypass)
                        .min(full_scale / level.max(f64::MIN_POSITIVE))
                } else {
                    self.gain
                };
                for (sample, held) in frame.iter_mut().zip(due) {
                    *sample = (held * gain).clamp(-full_scale, full_scale);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 44_100.0;
    /// Number of frames held for look-ahead.
    const DELAY: usize = 353;

    #[test]
    fn safety_diagnostics_count_blocks_and_clear_between_calls() {
        let mut limiter = Limiter::new(RATE);
        limiter.set_pure(true);
        let mut block = tone(2.0, DELAY + 1);
        limiter.process(&mut block, 1.);
        assert!(limiter.guarded);
        assert!(block.iter().all(|v| v.abs() <= 1.));
        limiter.process(&mut [], 1.);
        assert!(!limiter.guarded);
    }

    fn tone(level: f64, frames: usize) -> Vec<f64> {
        (0..frames * 2).map(|_| level).collect()
    }

    fn peak(samples: &[f64]) -> f64 {
        samples
            .iter()
            .fold(0.0f64, |loudest, sample| loudest.max(sample.abs()))
    }

    /// Samples below the knee pass unchanged.
    #[test]
    fn quiet_sound_passes_through_untouched() {
        let mut limiter = Limiter::new(RATE);
        let mut samples = tone(0.5, DELAY * 2);
        limiter.process(&mut samples, 1.0);
        assert!(
            samples[DELAY * 2..]
                .iter()
                .all(|sample| (sample - 0.5).abs() < 1e-12),
            "half scale is well under the knee and must be left alone"
        );
    }

    /// Output never exceeds full scale, including with a +12 dB preamp.
    #[test]
    fn a_loud_boost_is_held_to_full_scale() {
        let mut limiter = Limiter::new(RATE);
        let mut samples = tone(4.0, 44_100);
        limiter.process(&mut samples, 1.0);
        assert!(peak(&samples) <= 1.0, "nothing may leave above full scale");
    }

    /// Look-ahead reduces gain before the first loud sample reaches output.
    #[test]
    fn a_sudden_transient_is_caught_before_it_arrives() {
        let mut limiter = Limiter::new(RATE);
        let mut samples = tone(0.0, DELAY);
        samples.extend(tone(4.0, DELAY * 2));
        limiter.process(&mut samples, 1.0);
        // The reconstructed step overshoots its samples by about 13%.
        // The anticipatory reduction should protect that peak as well.
        let loudest = peak(&samples);
        assert!(
            loudest < 0.95,
            "the gain was down in time and the clamp never fired: {loudest}"
        );
        assert!(
            (0.78..0.83).contains(&loudest),
            "a 4x step should settle near 0.8 while its edge is held: {loudest}"
        );
    }

    /// Sustained output settles at the threshold, leaving resampling headroom.
    #[test]
    fn it_settles_a_decibel_under_the_ceiling() {
        let mut limiter = Limiter::new(RATE);
        let mut samples = tone(4.0, 44_100);
        limiter.process(&mut samples, 1.0);
        let settled = peak(&samples[80_000..]);
        let wanted = from_db(THRESHOLD_DB);
        assert!(
            (settled - wanted).abs() < 0.01,
            "settled at {settled}, wanted about {wanted}"
        );
    }

    /// The ceiling accounts for volume applied after the limiter.
    #[test]
    fn a_volume_still_to_come_raises_the_ceiling() {
        let mut limiter = Limiter::new(RATE);
        let mut samples = tone(1.0, DELAY * 2);
        limiter.process(&mut samples, 4.0);
        assert!(
            samples[DELAY * 2..]
                .iter()
                .all(|sample| (sample - 1.0).abs() < 1e-12),
            "a quarter volume leaves room for four times the signal"
        );
    }

    /// Both channels use the same gain, preserving the stereo image.
    #[test]
    fn the_stereo_image_does_not_move() {
        let mut limiter = Limiter::new(RATE);
        // Only the left channel peaks.
        let mut samples: Vec<f64> = (0..DELAY * 4).flat_map(|_| [4.0, 0.25]).collect();
        limiter.process(&mut samples, 1.0);
        for frame in samples[DELAY * 2..].chunks(2) {
            let ratio = frame[0] / frame[1];
            assert!(
                (ratio - 16.0).abs() < 1e-9,
                "the two channels kept their proportion: {ratio}"
            );
        }
    }

    /// Gain recovers slowly after a loud passage.
    #[test]
    fn it_lets_go_slowly() {
        let mut limiter = Limiter::new(RATE);
        limiter.process(&mut tone(4.0, 4410), 1.0);
        let held = limiter.gain;
        assert!(held < 0.3, "a four-times signal is well turned down");
        // After 100 ms of quiet, gain is recovering but has not reached unity.
        // The trailing edge is a reconstructed peak of its own.
        limiter.process(&mut tone(0.1, 4410), 1.0);
        assert!(limiter.gain > held, "it recovers");
        assert!(limiter.gain < 1.0, "but not all at once");
    }

    /// Output block length always matches input block length.
    #[test]
    fn a_block_leaves_as_long_as_it_arrived() {
        let mut limiter = Limiter::new(RATE);
        for frames in [1, 7, 512, 4410] {
            let mut samples = tone(0.3, frames);
            let before = samples.len();
            limiter.process(&mut samples, 1.0);
            assert_eq!(samples.len(), before, "a block of {frames} frames");
        }
    }

    #[test]
    fn paired_detector_matches_single_pushes_through_wraps_and_quiet_edges() {
        for mode in 0..2 {
            let mut paired = Detector::new();
            let mut single = Detector::new();
            #[cfg(target_arch = "x86_64")]
            for d in [&mut paired, &mut single] {
                d.avx2 &= mode != 0;
            }
            for i in 0..800 {
                let knee = if i % 173 == 0 { 0.6 } else { 0.8 };
                let pair = [2 * i, 2 * i + 1].map(|j| {
                    let level = if j % 103 < 41 { 1.6 } else { 0.05 };
                    let t = (j + mode) as f64;
                    [level * (t * 0.132).sin(), level * (t * 0.37).cos()]
                });
                let want = pair.map(|f| single.push(f, knee));
                assert_eq!(
                    paired.push2(pair, knee).map(f64::to_bits),
                    want.map(f64::to_bits)
                );
                if i % 43 == 0 {
                    assert_eq!(paired.push(pair[0], knee), single.push(pair[0], knee));
                }
                assert_eq!(paired.active, single.active);
                assert_eq!(paired.history, single.history);
                assert_eq!(paired.cursor, single.cursor);
            }
        }
    }

    #[test]
    fn large_packets_match_single_frames_including_a_partial_tail() {
        let mut batch = Limiter::new(48000.);
        let mut reference = Limiter::new(48000.);
        for n in [511, 512, 513, 8192, 32771] {
            let mut samples: Vec<_> = (0..n).map(|i| (i as f64 * 0.193).cos() * 1.37).collect();
            samples[n / 2] = f64::NAN;
            let mut expected = samples.clone();
            let mut guarded = false;
            for frame in expected.chunks_mut(2) {
                reference.process(frame, 1.);
                guarded |= reference.guarded;
            }
            batch.process(&mut samples, 1.);
            assert_eq!(batch.guarded, guarded);
            assert!(
                samples
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
        }
    }

    #[test]
    fn one_frame_peak_survives_packet_boundaries_in_stereo() {
        for rate in [44_100, 48_000, 96_000, 192_000] {
            let mut limiter = Limiter::new(f64::from(rate));
            let delay = limiter.held.len();
            let cap = limiter.peaks.capacity();
            let mut samples = tone(0.0, delay * 3);
            samples[30..32].copy_from_slice(&[4.0, -1.0]);
            for block in samples.chunks_mut(32) {
                limiter.process(block, 1.0);
            }
            let at = 30 + delay * 2;
            assert!((0.89..0.92).contains(&samples[at]));
            assert_eq!(samples[at], -4.0 * samples[at + 1]);
            assert_eq!(cap, limiter.peaks.capacity());
            limiter.reset();
            let mut quiet = tone(0.25, delay * 2);
            limiter.process(&mut quiet, 1.0);
            assert!(quiet[..delay * 2].iter().all(|&x| x == 0.0));
            assert!(quiet[delay * 2..].iter().all(|&x| x == 0.25));
        }
    }

    #[test]
    fn quiet_blocks_match_individual_frames_across_wraps_and_level_changes() {
        for rate in [8000.0, RATE, 48_000.0, 192_000.0] {
            let mut batched = Limiter::new(rate);
            let mut scalar = Limiter::new(rate);
            let delay = batched.held.len();
            let capacity = batched.peaks.capacity();
            for limiter in [&mut batched, &mut scalar] {
                limiter.clock = usize::MAX - 50;
                limiter.gain = 1.0 - f64::EPSILON;
            }
            for (count, ceiling, loud) in [
                (32, 1.0, false),
                (delay - 1, 2.0, false),
                (delay, 1.0, false),
                (delay + 1, 1.0, false),
                (delay * 3, 1.0, false),
                (73, 1.0, false),
                (51, 1.0, true),
                (delay + 42, 0.18, false),
            ] {
                let mut block: Vec<f64> = (0..count)
                    .flat_map(|i| {
                        let x = if loud && i == 0 {
                            1.6
                        } else {
                            QUIET / (i + 1) as f64
                        };
                        [x, if i % 11 == 0 { -0.0 } else { -x * 0.5 }]
                    })
                    .collect();
                let mut expected = block.clone();
                batched.process(&mut block, ceiling);
                for pair in expected.as_chunks_mut::<2>().0 {
                    scalar.process(pair, ceiling);
                }
                assert!(
                    block
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
                assert_eq!(batched.peaks, scalar.peaks);
                assert_eq!(batched.peaks.capacity(), capacity);
                assert_eq!(batched.held, scalar.held);
                assert_eq!(batched.next, scalar.next);
                assert_eq!(batched.gain, scalar.gain);
                let window =
                    |d: &Detector| std::array::from_fn::<_, POINTS, _>(|i| d.history[d.cursor + i]);
                assert_eq!(window(&batched.detector), window(&scalar.detector));
            }
        }
    }

    #[test]
    fn changing_volume_while_a_peak_is_held_keeps_the_stereo_ratio() {
        let mut limiter = Limiter::new(RATE);
        let mut frames = tone(0.0, DELAY);
        frames[..2].copy_from_slice(&[4.0, -1.0]);
        limiter.process(&mut frames, 8.0);
        let mut out = [f64::NAN, f64::INFINITY];
        limiter.process(&mut out, 1.0);
        assert!(out[0] <= 1.0 && out[0] > 0.88);
        assert_eq!(out[0], -4.0 * out[1]);
        limiter.process(&mut frames, 1.0);
        assert!(frames.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn resolves_a_crest_between_quarter_sample_phases() {
        let mut detector = Detector::new();
        let mut best = 0_f64;
        // A quarter-rate tone with the first peak 1/8 sample after zero.
        for i in 0..96 {
            let x = ((f64::from(i) - 0.125) * std::f64::consts::FRAC_PI_2).cos();
            let peak = detector.push([x, 0.], 0.79);
            if i >= POINTS as i32 {
                best = best.max(peak);
            }
        }
        let best_quarter = (std::f64::consts::PI / 16.).cos();
        assert!(
            best > best_quarter + 0.012 && (best - 1.).abs() < 0.005,
            "{best}"
        );
    }

    #[test]
    fn intersample_overload_is_caught_without_changing_delay() {
        let mut limiter = Limiter::new(RATE);
        let mut frames = (0..44100)
            .flat_map(|i| {
                let x = if i % 4 < 2 { 0.98 } else { -0.98 };
                [x, -x * 0.25]
            })
            .collect::<Vec<_>>();
        let mut whole = frames.clone();
        Limiter::new(RATE).limit(&mut whole, 1.0);
        for block in frames.chunks_mut(26) {
            limiter.process(block, 1.0);
        }
        assert_eq!(frames, whole);
        assert!(frames[..DELAY * 2].iter().all(|v| *v == 0.0));
        assert!(frames[DELAY * 2] > 0.0);
        // fs/4, pi/4 phase: the true crest is sqrt(2) times the samples.
        let reconstructed = peak(&frames[80000..]) * 2f64.sqrt();
        assert!((0.88..0.90).contains(&reconstructed));
        let detector = &limiter.detector;
        for lane in 0..4 {
            let phase: [f64; POINTS] = std::array::from_fn(|i| {
                let j = i.min(POINTS - 1 - i);
                if i < POINTS / 2 {
                    detector.kernel.even[j][lane] + detector.kernel.odd[j][lane]
                } else {
                    detector.kernel.even[j][lane] - detector.kernel.odd[j][lane]
                }
            });
            assert!((phase.iter().sum::<f64>() - 1.).abs() < 1e-12);
            assert!(phase.iter().map(|x| x.abs()).sum::<f64>() * 0.30 < 0.79);
        }
        limiter.reset();
        let mut quiet = tone(0.25, 2 * DELAY);
        limiter.process(&mut quiet, 1.0);
        assert!(quiet[DELAY * 2..].iter().all(|v| *v == 0.25));
    }

    /// Compare output and gain recovery to the original decibel calculation,
    /// including the knee's edges, tiny ceilings, and volume changes mid-stream.
    #[test]
    fn the_linear_fast_path_preserves_the_decibel_response() {
        let mut limiter = Limiter::new(RATE);
        let mut expected_gain = 1.0;
        let mut detector = Detector::new();
        let mut levels = std::collections::VecDeque::from(vec![0.0_f64; DELAY]);
        let mut held = std::collections::VecDeque::from(vec![[0.0; 2]; DELAY]);
        for full_scale in [1.0, 4.0, 0.25, 1e-14, 1e-12, 0.5, 1.0] {
            let threshold_db = to_db(full_scale) + THRESHOLD_DB;
            let knee = from_db(threshold_db - KNEE_DB / 2.0);
            let mut input = Vec::new();
            // Silence, quiet passages, both sides of the knee, and overload.
            for level in [0.0, 0.1 * full_scale, knee, full_scale, 4.0 * full_scale] {
                for offset in [-1e-14, 0.0, 1e-14] {
                    let level = level * (1.0 + offset);
                    input.extend((0..512).flat_map(|_| [level, -level / 2.0]));
                }
            }
            let mut actual = input.clone();
            limiter.process(&mut actual, full_scale);
            for (frame, got) in input
                .as_chunks::<2>()
                .0
                .iter()
                .zip(actual.as_chunks::<2>().0)
            {
                levels.push_back(detector.push(*frame, knee));
                let peak = levels.iter().copied().fold(0.0, f64::max);
                levels.pop_front();
                let target = from_db(-reduction_db(to_db(peak) - threshold_db));
                let coefficient = if target < expected_gain {
                    limiter.attack
                } else {
                    limiter.release
                };
                expected_gain += (target - expected_gain) * coefficient;
                held.push_back([frame[0], frame[1]]);
                let due = held.pop_front().unwrap();
                let level = due[0].abs().max(due[1].abs());
                if level * expected_gain > full_scale {
                    expected_gain = from_db(threshold_db).min(full_scale) / level;
                }
                for (sample, delayed) in got.iter().zip(due) {
                    let expected = (delayed * expected_gain).clamp(-full_scale, full_scale);
                    assert!(
                        (sample - expected).abs() <= full_scale * 1e-12,
                        "at full scale {full_scale}: got {sample}, expected {expected}"
                    );
                }
            }
            assert!((limiter.gain - expected_gain).abs() < 1e-12);
        }
    }
}
