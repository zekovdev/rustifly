use super::*;
use engine::{CENTRES, Correction, Engine, Mode, Peak};
use presets::{Fine, Focus, Relief};

#[test]
fn linked_match_tracks_the_ten_band_target_between_controls() {
    let mut total = [0.0_f64; 2];
    let mut count = 0;
    for rate in [44100, 48000, 96000] {
        for preset in PRESETS {
            let mut eq = configured(Mode::Studio);
            eq.on = true;
            eq.bands_db = preset.bands_db;
            let before = eq.curve_at(rate);
            eq.engine.fine = Some(Fine::Auto);
            let after = eq.curve_at(rate);
            let mut error = [0.0; 2];
            // A straight line on the logarithmic frequency axis between
            // adjacent controls, independent of the filter implementation.
            for (i, pair) in BANDS.windows(2).enumerate() {
                // Sample between the centres as well, away from the solver's grid.
                for step in 0..96 {
                    let t = (step as f32 + 0.5) / 96.;
                    let hz = pair[0] * (pair[1] / pair[0]).powf(t);
                    let target = (1. - t) * eq.bands_db[i] + t * eq.bands_db[i + 1];
                    for (sum, curve) in error.iter_mut().zip([&before, &after]) {
                        *sum += f64::from(curve.db_at(hz) - target).powi(2);
                    }
                    count += 1;
                }
            }
            assert!(
                error[1] <= error[0] + 1e-8,
                "{} at {rate} Hz: {error:?}",
                preset.name
            );
            total[0] += error[0];
            total[1] += error[1];
        }
    }
    let rms = total.map(|sum| (sum / f64::from(count)).sqrt());
    println!(
        "Match: {} presets, {count} points, RMS dB {rms:.5?}",
        PRESETS.len()
    );
    assert!(rms[1] < rms[0] * 0.5);
}

#[test]
fn linked_response_is_present_in_actual_stereo_samples() {
    let mut eq = configured(Mode::Studio).signature();
    eq.engine.fine = Some(Fine::Sub);
    eq.engine.focus = Some(Focus::Clarity);
    eq.correction = Some(Correction {
        relief: Some(Relief::Sibilance),
        ..Default::default()
    });
    let tones = [40., 84., 316., 1000., 2400., 7200., 14500.];
    let mut worst = 0_f64;
    for rate in [44100, 48000, 96000] {
        let w = std::f64::consts::TAU / f64::from(rate);
        let n = rate as usize;
        let bus = shared();
        let mut processor = Processor::at_rate(bus.clone(), rate);
        bus.publish(eq);
        let mut limiter = crate::limiter::Limiter::new(f64::from(rate));
        let mut data = Vec::with_capacity(n * 2);
        for i in 0..n {
            let value = tones
                .iter()
                .map(|hz| (w * i as f64 * hz).sin())
                .sum::<f64>()
                * 0.025;
            data.extend([value, 0.]);
        }
        for block in data.chunks_mut(510) {
            processor.process(block);
            limiter.process(block, 1.);
        }
        assert!(data.iter().skip(1).step_by(2).all(|&x| x == 0.));
        let curve = eq.curve_at(rate);
        for hz in tones {
            let (mut re, mut im) = (0., 0.);
            for (i, sample) in data[n..].iter().step_by(2).enumerate() {
                let (s, c) = (w * i as f64 * hz).sin_cos();
                re += sample * c;
                im += sample * s;
            }
            let measured = 20. * (re.hypot(im) * 4. / (0.025 * f64::from(rate))).log10();
            let error = (measured - f64::from(curve.db_at(hz as f32))).abs();
            assert!(error < 0.001, "at {rate} Hz, {hz} Hz: {error}");
            worst = worst.max(error);
        }
    }
    println!("Linked audio, maximum deviation from response {worst:.7} dB");
}

#[test]
fn linked_profiles_keep_manual_values_and_restore_imported_preamp() {
    let mut engine = Engine::default();
    engine.graphic[7] = 4.;
    engine.parametric[1].db = -2.;
    let manual = engine;
    engine.fine = Some(Fine::Sub);
    engine.focus = Some(Focus::Clarity);
    let imported = Correction::parse("Preamp: -4 dB\n88 3 2").unwrap();
    let mut profile = imported;
    for relief in [
        Relief::Rumble,
        Relief::Boom,
        Relief::Mud,
        Relief::Nasal,
        Relief::Harsh,
        Relief::Sibilance,
    ] {
        profile.relief = Some(relief);
        let json = serde_json::to_string(&(engine, profile)).unwrap();
        let (mut saved, mut correction): (Engine, Correction) =
            serde_json::from_str(&json).unwrap();
        assert_eq!((saved.clean(), correction.clean()), (engine, profile));
        let cut = correction.active();
        assert_eq!(cut.preamp, 0.);
        assert_eq!(cut.filters.iter().filter(|p| p.db < 0.).count(), 1);
        let mut eq = configured(Mode::Studio);
        eq.correction = Some(correction);
        let peak = cut.filters[0];
        assert!((eq.curve().db_at(peak.hz) - peak.db).abs() < 0.001);
        saved.fine = None;
        saved.focus = None;
        correction.relief = None;
        assert_eq!(saved, manual);
        assert_eq!(correction.active(), imported);
    }
}

#[test]
fn linked_presets_match_the_editor_and_keep_headroom() {
    let mut max_db = f32::NEG_INFINITY;
    let mut count = 0;
    for rate in [44100, 48000, 96000] {
        for preset in [PRESETS[0], PRESETS[2], SIGNATURE] {
            let mut eq = configured(Mode::Studio);
            eq.on = true;
            eq.headroom = true;
            eq.bands_db = preset.bands_db;
            for fine in [
                Fine::Auto,
                Fine::Sub,
                Fine::Kick,
                Fine::Warm,
                Fine::Voices,
                Fine::Air,
                Fine::Soft,
            ] {
                eq.engine.fine = Some(fine);
                for focus in [
                    Focus::Weight,
                    Focus::Attack,
                    Focus::Body,
                    Focus::Clarity,
                    Focus::Speech,
                    Focus::Detail,
                ] {
                    eq.engine.focus = Some(focus);
                    let mut manual = eq;
                    manual.engine = eq.engine.editor(&eq.bands_db, rate, false);
                    manual.engine.parametric =
                        eq.engine.editor(&eq.bands_db, rate, true).parametric;
                    let a = eq.curve_at(rate);
                    let b = manual.curve_at(rate);
                    for hz in CENTRES {
                        assert_eq!(a.db_at(hz), b.db_at(hz));
                    }
                    for i in 0..=360 {
                        let gain = a.db_at(20. * 10_f32.powf(i as f32 / 120.));
                        assert!(gain.is_finite());
                        max_db = max_db.max(gain);
                    }
                    count += 1;
                }
            }
        }
    }
    println!("{count} linked responses, peak after headroom {max_db:.4} dB");
    assert!(max_db < 0.15);
}

#[test]
fn linked_bass_adapts_to_the_base_and_respects_bypass() {
    let mut eq = configured(Mode::Studio);
    eq.on = true;
    eq.engine.fine = Some(Fine::Sub);
    eq.engine.focus = Some(Focus::Weight);
    let flat = eq.engine.editor(&eq.bands_db, 48000, true).parametric[0].db;
    eq.bands_db = PRESETS[2].bands_db;
    let bass = eq.engine.editor(&eq.bands_db, 48000, true).parametric[0].db;
    assert!(bass < flat && bass >= 0.);
    eq.engine.graphic_on = false;
    let without_graphic = eq.engine.editor(&eq.bands_db, 48000, true).parametric[0].db;
    eq.engine.fine = None;
    assert_eq!(
        eq.engine.editor(&eq.bands_db, 48000, true).parametric[0].db,
        without_graphic
    );
    eq.on = false;
    assert!(Stage::new(&eq, 48000.).idle());
}

fn configured(mode: Mode) -> EqSettings {
    EqSettings {
        engine: Engine {
            mode,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Measure the old flat start and the first-run sound through both live stages.
/// A coherent stereo multitone allows a direct level comparison at every band.
#[test]
fn signature_measured_against_flat_with_the_output_limiter() {
    let flat = EqSettings {
        headroom: true,
        ..Default::default()
    };
    let signature = flat.signature();
    for rate in [44100, 48000, 96000] {
        let w = std::f64::consts::TAU / f64::from(rate);
        let n = rate as usize;
        let mut input = Vec::with_capacity(n * 3);
        for i in 0..n + n / 2 {
            let sample = BANDS
                .iter()
                .map(|&hz| (w * f64::from(hz) * i as f64).sin())
                .sum::<f64>();
            input.extend([sample * 0.035, 0.]);
        }
        let render = |settings, mut data: Vec<f64>| {
            let bus = shared();
            let mut eq = Processor::at_rate(bus.clone(), rate);
            bus.publish(settings);
            let mut limiter = crate::limiter::Limiter::new(f64::from(rate));
            for block in data.chunks_mut(510) {
                eq.process(block);
                limiter.process(block, 1.);
            }
            assert!(data.iter().all(|v| v.abs() < 1.));
            assert!(data.iter().skip(1).step_by(2).all(|v| *v == 0.));
            data
        };
        let a = render(flat, input.clone());
        let b = render(signature, input);
        let magnitude = |data: &[f64], hz: f32| {
            let (mut x, mut y) = (0., 0.);
            for (i, v) in data[n..].iter().step_by(2).enumerate() {
                let (s, c) = (w * f64::from(hz) * i as f64).sin_cos();
                x += v * c;
                y += v * s;
            }
            x.hypot(y)
        };
        let db = BANDS.map(|hz| 20. * (magnitude(&b, hz) / magnitude(&a, hz)).log10());
        let relative = db.map(|gain| gain - db[5]);
        println!("{rate} Hz, Signature vs flat in dB {db:.3?}");
        for (gain, target) in relative.into_iter().zip(SIGNATURE.bands_db) {
            assert!((gain - f64::from(target)).abs() < 0.001);
        }
        assert!(db[5] < 0.);
        let mut bass = vec![0.; n / 2];
        for (i, sample) in bass.iter_mut().step_by(2).enumerate() {
            *sample = (32. * w * i as f64).sin();
        }
        let peak = render(signature, bass)
            .into_iter()
            .map(f64::abs)
            .fold(0., f64::max);
        println!(
            "32 Hz full scale, sample peak {:.3} dBFS",
            20. * peak.log10()
        );
        assert!((0.7..0.95).contains(&peak));
    }
}

#[test]
fn pure_nulls_exactly_at_five_rates_including_full_scale() {
    let mut settings = configured(Mode::Pure);
    settings.engine.fine = Some(Fine::Kick);
    settings.engine.focus = Some(Focus::Attack);
    settings.on = true;
    settings.preamp_db = 10.;
    settings.bands_db = PRESETS[2].bands_db;
    settings.engine.graphic.fill(8.);
    settings.mono = true;
    settings.balance = 0.8;
    settings.correction = Correction::parse("Preamp: -8 dB\n80 3 1");
    for rate in [44100, 48000, 88200, 96000, 192000] {
        let share = shared();
        *share.lock().unwrap() = settings;
        let mut eq = Processor::at_rate(share, rate);
        let mut limiter = crate::limiter::Limiter::new(f64::from(rate));
        let delay = 2 * (f64::from(rate) * 0.008).round() as usize;
        let mut seed = 3344_u32;
        let mut src = vec![1., -1., -0., 0.];
        src.extend((0..14400).map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from((seed as i32) >> 8) / 8388608.
        }));
        let mut data = src.clone();
        data.resize(data.len() + delay, 0.);
        for packet in data.chunks_mut(254) {
            eq.process(packet);
            assert!(eq.pure());
            limiter.set_pure(eq.pure());
            limiter.process(packet, 1.);
        }
        assert!(data[..delay].iter().all(|v| *v == 0.));
        assert!(
            data[delay..]
                .iter()
                .zip(src)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "{rate}"
        );
    }
}

#[test]
fn studio_preserves_flat_defaults_and_saved_modes() {
    let old: Engine = serde_json::from_str("{}").unwrap();
    assert_eq!(old, Engine::default());
    assert_eq!(old.mode, Mode::Studio);
    let mut settings = configured(Mode::Studio);
    settings.on = true;
    assert!(Stage::new(&settings, 44100.).idle());
    let mut engine = configured(Mode::Immersive).engine;
    engine.graphic[30] = -8.;
    engine.effects[1] = false;
    let saved = serde_json::to_string(&engine).unwrap();
    assert_eq!(serde_json::from_str::<Engine>(&saved).unwrap(), engine);
}

#[test]
fn graphic_bank_corrects_adjacent_band_overlap() {
    let mut eq = configured(Mode::Studio);
    eq.on = true;
    eq.engine.graphic = std::array::from_fn(|i| (i as f32 * 0.63).sin() * 4.);
    for rate in [44100., 48000., 96000., 192000.] {
        let stage = Stage::new(&eq, rate);
        for (&freq, &wanted) in CENTRES.iter().zip(&eq.engine.graphic) {
            let actual: f64 = stage.chain.iter().map(|f| f.gain_db_at(freq.into())).sum();
            assert!(
                (actual - f64::from(wanted)).abs() < 0.01,
                "{freq} Hz at {rate}: {actual} vs {wanted}"
            );
        }
    }
}

#[test]
fn narrow_boost_is_compensated_even_between_grid_points() {
    let mut eq = configured(Mode::Studio);
    eq.on = true;
    eq.engine.parametric[0] = Peak {
        hz: 1793.,
        db: 9.5,
        q: 20.,
    };
    assert!((eq.response_db(1793.) - 9.5).abs() < 0.001);
    eq.headroom = true;
    assert!(eq.response_db(1793.).abs() < 0.001);
    eq.engine.parametric[1] = Peak {
        hz: 18000.,
        db: 9.,
        q: 1.,
    };
    assert_eq!(Stage::new(&eq, 32000.).chain.len(), 1);
}

#[test]
fn correction_rejects_partial_profiles_and_can_be_bypassed() {
    let line = "Filter 1: ON PK Fc 80 Hz Gain 4.5 dB Q 1.2\n";
    let mut eq = configured(Mode::Studio);
    let profile = Correction::parse(&format!("Preamp: -5 dB\n{line}")).unwrap();
    eq.correction = Some(profile);
    assert!((eq.response_db(80.) + 0.5).abs() < 0.001);
    eq.engine.correction_on = false;
    assert!(Stage::new(&eq, 48000.).idle());
    for invalid in [
        "",
        "NaN 2 2",
        "80 2 0",
        "50 13 1",
        "Preamp: 1 dB\n80 3 1",
        &line.repeat(11),
        &format!("{line}Filter 2: ON LS Fc 80 Hz Gain 2 dB Q 2"),
    ] {
        assert!(Correction::parse(invalid).is_none());
    }
}

#[test]
fn width_keeps_center_and_disabled_effects_null() {
    let mut eq = configured(Mode::Immersive);
    eq.engine.effects = [false, true, false, false];
    let mut stage = Stage::new(&eq, 48000.);
    for sample in [-0.5, 0.2, 0.7, 0.] {
        assert_eq!(stage.run([sample; 2]), [sample; 2]);
    }
    let [l, r] = stage.run([0.5, -0.5]);
    assert!(l > 0.5 && l == -r);
    eq.engine.effects = [false; 4];
    assert!(Stage::new(&eq, 48000.).idle());
}

#[test]
fn immersive_reset_and_packet_boundaries_are_transparent() {
    let eq = configured(Mode::Immersive);
    let mut stage = Stage::new(&eq, 44100.);
    let mut a: Vec<_> = (0..12000)
        .map(|i| [(i as f64 * 0.3).sin() * 0.3, (i as f64 * 0.2).cos() * 0.1])
        .collect();
    let mut b = a.clone();
    stage.block(&mut a);
    stage.forget();
    for packet in b.chunks_mut(137) {
        stage.block(packet);
    }
    assert_eq!(a, b);
}

#[test]
fn immersive_stops_widening_opposite_channels() {
    let mut eq = configured(Mode::Immersive);
    eq.engine.effects = [false, true, false, false];
    let mut stage = Stage::new(&eq, 48000.);
    for i in 0..48000 {
        let x = if i % 2 == 0 { 0.3 } else { -0.3 };
        let [l, r] = stage.run([x, -x]);
        assert_eq!(l, -r);
        if i > 47000 {
            assert!((l - x).abs() < 1e-8);
        }
    }
}

#[test]
fn immersive_presence_emphasizes_onsets_over_sustained_notes() {
    let mut eq = configured(Mode::Immersive);
    eq.engine.effects = [false, false, true, false];
    eq.engine.presence = 1.;
    let energy = |before| {
        let mut stage = Stage::new(&eq, 48000.);
        let mut power = 0.;
        for i in 0..14976 {
            let level = if i < 14400 { before } else { 0.25 };
            let x = level * (std::f64::consts::TAU * i as f64 / 48.).sin();
            let y = stage.run([x; 2]);
            assert_eq!(y[0], y[1]);
            if i >= 14592 {
                power += y[0] * y[0];
            }
        }
        power
    };
    assert!(energy(0.02) > 1.1 * energy(0.25));
}

#[test]
fn bass_backs_off_and_loudness_tracks_fader() {
    let response = |effects, gain, level| {
        let mut eq = configured(Mode::Immersive);
        eq.engine.effects = effects;
        let mut stage = Stage::build(&eq, 48000., gain, Vec::new());
        let mut sum = 0.;
        let mut reference = 0.;
        for i in 0..24000 {
            let x = level * (f64::from(i) * std::f64::consts::TAU * 40. / 48000.).sin();
            let [l, r] = stage.run([x; 2]);
            assert_eq!(l, r);
            if i >= 12000 {
                sum += l * l;
                reference += x * x;
            }
        }
        (sum / reference).sqrt()
    };
    let bass = [true, false, false, false];
    assert!(response(bass, 1., 0.05) > response(bass, 1., 0.95) + 0.1);
    let loudness = [false, false, false, true];
    assert!(response(loudness, 0.05, 0.05) > response(loudness, 1., 0.05) + 0.05);
}

#[test]
fn immersive_bass_keeps_a_steady_tone_clean_and_boosted() {
    let mut eq = configured(Mode::Immersive);
    eq.engine.effects = [true, false, false, false];
    for rate in [44100, 48000, 96000, 192000] {
        for hz in [20, 40, 80] {
            let mut stage = Stage::new(&eq, f64::from(rate));
            let (mut sine, mut cosine, mut power) = (0., 0., 0.);
            // Discard the attack. Project onto both phases over whole periods
            // so that the phase shift of the low pass is not counted as noise.
            for i in 0..rate {
                let phase = std::f64::consts::TAU * f64::from(hz * i) / f64::from(rate);
                let (s, c) = phase.sin_cos();
                let [left, right] = stage.run([0.3 * s; 2]);
                assert_eq!(left, right);
                if i >= rate / 2 {
                    sine += left * s;
                    cosine += left * c;
                    power += left * left;
                }
            }
            let fundamental = 4. * (sine * sine + cosine * cosine) / f64::from(rate);
            let residual = ((power - fundamental).max(0.) / fundamental).sqrt();
            let gain = (4. * fundamental / f64::from(rate)).sqrt() / 0.3;
            assert!(residual < 0.00025, "{hz} Hz at {rate}: {residual}");
            assert!((1.1..1.24).contains(&gain), "{hz} Hz at {rate}: {gain}");
        }
    }
}

#[test]
fn change_waits_for_writer_and_reuses_both_banks() {
    let shared = shared();
    let mut eq = Processor::at_rate(shared.clone(), 48000);
    let banks = [eq.stage.chain.as_ptr(), eq.before.chain.as_ptr()];
    eq.process(&mut [0.1; 128]);
    let mut settings = shared.lock().unwrap();
    settings.engine.mode = Mode::Pure;
    eq.process(&mut [0.1; 128]);
    assert!(!eq.pure());
    drop(settings);
    for mode in [Mode::Pure, Mode::Immersive, Mode::Studio, Mode::Pure] {
        let mut next = configured(mode);
        next.on = true;
        next.engine.graphic.fill(2.);
        next.bands_db.fill(-1.);
        for p in &mut next.engine.parametric {
            p.db = 0.5;
        }
        next.correction = Correction::parse(&"700 -1 1\n".repeat(10));
        *shared.lock().unwrap() = next;
        eq.process(&mut [0.1; 2]);
        assert!(!eq.pure());
        let mut data = [0.1; 5120];
        eq.process(&mut data);
        assert!(data.iter().all(|v| v.is_finite()));
        assert_eq!(eq.pure(), mode == Mode::Pure);
        assert!(banks.contains(&eq.stage.chain.as_ptr()));
        assert!(banks.contains(&eq.before.chain.as_ptr()));
    }
}

fn tune(change: impl FnOnce(&mut engine::Tune)) -> EqSettings {
    let mut eq = configured(Mode::Pure);
    eq.on = true;
    eq.engine.tune = engine::Tune {
        on: true,
        ..engine::Tune::ZEKOVDEV
    };
    change(&mut eq.engine.tune);
    eq
}

fn played(eq: EqSettings, rate: u32, input: impl Fn(f64) -> [f64; 2], frames: usize) -> Vec<f64> {
    let bus = shared();
    *bus.lock().unwrap() = eq;
    let mut processor = Processor::at_rate(bus, rate);
    let mut samples: Vec<f64> = (0..frames)
        .flat_map(|i| input(i as f64 / f64::from(rate)))
        .collect();
    for block in samples.chunks_mut(960) {
        processor.process(block);
    }
    samples
}

fn power(samples: &[f64]) -> f64 {
    10. * (samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64).log10()
}

/// Readings from the curve the user's own tuning was taken from.
#[test]
fn tune_follows_the_measured_curve() {
    let curve = engine::Tune::ZEKOVDEV.curve(48_000);
    for (hz, db) in [
        (17., 8.32),
        (20., 8.76),
        (30., 10.24),
        (38., 11.36),
        (99.8, 12.16),
        (120., 9.12),
        (150., 5.32),
        (200., 1.79),
        (300., 0.88),
        (664., 1.76),
        (2000., 0.16),
        (5000., -2.08),
        (6000., -4.8),
        (8000., -5.76),
        (12_300., -1.84),
        (20_000., -2.),
    ] {
        let here = curve.db_at(hz);
        assert!((here - db).abs() < 0.12, "{hz} Hz: {here} instead of {db}");
    }
}

#[test]
fn tune_sounds_as_it_is_drawn() {
    let eq = tune(|_| {});
    let curve = eq.curve_at(48_000);
    for hz in [30.0_f32, 80., 1000., 6000., 15_000.] {
        let tone = |t: f64| [0.05 * (std::f64::consts::TAU * f64::from(hz) * t).sin(); 2];
        let output = played(eq, 48_000, tone, 48_000);
        let input: Vec<f64> = (0..48_000)
            .flat_map(|i| tone(f64::from(i) / 48_000.))
            .collect();
        let gain = power(&output[48_000..]) - power(&input[48_000..]);
        assert!(
            (gain - f64::from(curve.db_at(hz))).abs() < 0.05,
            "{hz} Hz: {gain} instead of {}",
            curve.db_at(hz)
        );
    }
}

#[test]
fn tune_rests_the_other_curves_and_leaves_them_as_they_were() {
    let mut eq = tune(|_| {});
    let alone = eq.curve_at(48_000).db_at(1000.);
    eq.engine.mode = Mode::Immersive;
    eq.bands_db = [6.; 10];
    eq.engine.graphic = [4.; 31];
    assert_eq!(eq.curve_at(48_000).db_at(1000.), alone);
    eq.engine.tune.on = false;
    assert_ne!(eq.curve_at(48_000).db_at(1000.), alone);
    let off = tune(|s| s.eq = false);
    assert_eq!(off.curve_at(48_000).db_at(60.), 0.);
}

#[test]
fn virtual_speakers_reach_both_ears_and_keep_a_centred_bass() {
    let quiet = |s: &mut engine::Tune| {
        s.eq = false;
        s.spatial = true;
        s.strength = 1.;
    };
    for rate in [44_100, 192_000, 384_000] {
        let frames = rate as usize / 2;
        let left = played(tune(quiet), rate, |t| [0.2 * (3000. * t).sin(), 0.], frames);
        let ear = |ear: usize| {
            let side: Vec<f64> = left[frames..]
                .iter()
                .skip(ear)
                .step_by(2)
                .copied()
                .collect();
            power(&side)
        };
        assert!(ear(1) > ear(0) - 12. && ear(1) < ear(0), "{rate}");
        let middle = |t: f64| [0.2 * (250. * t).sin(); 2];
        let output = power(&played(tune(quiet), rate, middle, frames)[frames..]);
        let input = power(&[0.2 / 2f64.sqrt()]);
        assert!((output - input).abs() < 0.5, "{rate}: {output} {input}");
    }
}

#[test]
fn smart_volume_brings_songs_closer_and_leaves_silence() {
    let even = |level: f64| {
        let eq = tune(|s| {
            s.eq = false;
            s.smart = true;
            s.level = 1.;
        });
        let output = played(
            eq,
            48_000,
            move |t| [level * (3000. * t).sin(); 2],
            48_000 * 15,
        );
        power(&output[48_000 * 28..])
    };
    let (quiet, loud) = (even(0.06), even(0.3));
    assert!((loud - quiet).abs() < 1., "{quiet} {loud}");
    let hiss = even(0.0005);
    assert!(
        (hiss - power(&[0.0005 / 2f64.sqrt()])).abs() < 0.1,
        "{hiss}"
    );
}

#[test]
fn settings_without_tune_load_it_resting() {
    let engine: Engine = serde_json::from_str(r#"{"mode":"Studio","bass":0.3}"#).unwrap();
    assert_eq!(engine.tune, engine::Tune::ZEKOVDEV);
    assert!(!engine.tune.on);
    // The page had another name before its first release.
    let old: Engine = serde_json::from_str(r#"{"sonar":{"on":true,"bass":4.0}}"#).unwrap();
    assert!(old.tune.on && old.tune.bass == 4.0);
    let broken = engine::Tune {
        angle: f32::NAN,
        bass: 90.,
        ..engine::Tune::ZEKOVDEV
    }
    .clean();
    assert_eq!((broken.angle, broken.bass), (30., 12.));
}

/// A song with a kick drum under a voice, loud as today's records are.
fn kick_and_voice(t: f64) -> [f64; 2] {
    let beat = t % 0.5;
    let kick = 0.55 * (-beat * 9.).exp() * (std::f64::consts::TAU * 55. * beat).sin();
    let voice = 0.16 * (std::f64::consts::TAU * 1000. * t).sin();
    [kick + voice; 2]
}

/// The level of one tone in the left channel, in decibels.
fn tone_db(samples: &[f64], rate: f64, hz: f64) -> f64 {
    let (mut re, mut im) = (0., 0.);
    for (i, frame) in samples.as_chunks::<2>().0.iter().enumerate() {
        let (sin, cos) = (std::f64::consts::TAU * hz * i as f64 / rate).sin_cos();
        re += frame[0] * cos;
        im += frame[0] * sin;
    }
    20. * (2. * re.hypot(im) / (samples.len() / 2) as f64).log10()
}

fn heard(eq: EqSettings, rate: u32, volume: f64, block: usize) -> Vec<f64> {
    let bus = shared();
    *bus.lock().unwrap() = eq;
    let mut processor = Processor::at_rate(bus, rate);
    processor.volume(volume);
    let mut samples: Vec<f64> = (0..rate * 3)
        .flat_map(|i| kick_and_voice(f64::from(i) / f64::from(rate)))
        .collect();
    for block in samples.chunks_mut(block * 2) {
        processor.process(block);
    }
    samples
}

/// The bass boost once cost the whole song 8.3 dB. Now a voice keeps the
/// level of the curve while the kick drum plays at the edge of the output.
#[test]
fn a_boosted_kick_does_not_turn_the_voice_down() {
    for rate in [44_100, 48_000, 192_000] {
        for volume in [0.125, 0.343, 0.7, 1.] {
            let mut eq = tune(|_| {});
            eq.headroom = true;
            let curve = f64::from(eq.engine.tune.curve(rate).db_at(1000.));
            let output = heard(eq, rate, volume, 480);
            let tail = &output[rate as usize * 2..];
            let voice = tone_db(tail, f64::from(rate), 1000.);
            let change = voice - 20. * 0.16_f64.log10();
            let peak = tail.iter().fold(0_f64, |a, s| a.max(s.abs())) * volume;
            eprintln!(
                "{rate} Hz, volume {volume}: voice {change:+.2} dB, curve {curve:+.2}, peak {peak:.3}"
            );
            let least = if volume < 0.38 { 0.3 } else { 4.5 };
            assert!(change > curve - least && change < curve + 0.3);
            assert!(peak <= 0.775, "{rate} {volume}: {peak}");
        }
    }
}

/// Where there is room, the bass plays as it is drawn.
#[test]
fn the_bass_boost_is_whole_while_there_is_room() {
    let mut eq = tune(|_| {});
    eq.headroom = true;
    let output = heard(eq, 48_000, 0.05, 480);
    let input: Vec<f64> = (0..48_000 * 3)
        .flat_map(|i| kick_and_voice(f64::from(i) / 48_000.))
        .collect();
    for hz in [54., 56., 80., 1000.] {
        let gain = tone_db(&output[96_000..], 48_000., hz) - tone_db(&input[96_000..], 48_000., hz);
        let drawn = f64::from(eq.engine.tune.curve(48_000).db_at(hz as f32));
        assert!((gain - drawn).abs() < 0.2, "{hz} Hz: {gain} for {drawn}");
    }
}

#[test]
fn tune_plays_the_same_in_blocks_of_any_size() {
    // The guard reads the level control once a block, and that moves slowly.
    for (smart, apart) in [(false, 1e-9), (true, 0.01)] {
        let mut eq = tune(|s| {
            s.spatial = true;
            s.smart = smart;
        });
        eq.headroom = true;
        let whole = heard(eq, 48_000, 0.5, 1024);
        let worst = whole
            .iter()
            .zip(heard(eq, 48_000, 0.5, 37))
            .fold(0_f64, |worst, (a, b)| worst.max((a - b).abs()));
        assert!(worst < apart, "smart {smart}: {worst}");
    }
}

/// Widening must not hollow out what the speakers share.
#[test]
fn virtual_speakers_leave_the_middle_as_recorded() {
    let eq = tune(|s| {
        s.eq = false;
        s.spatial = true;
        s.strength = 0.5;
    });
    for hz in [60., 440., 1000., 3000., 9000.] {
        let tone = move |t: f64| [0.2 * (std::f64::consts::TAU * hz * t).sin(); 2];
        let output = tone_db(&played(eq, 48_000, tone, 96_000)[96_000..], 48_000., hz);
        let change = output - 20. * 0.2_f64.log10();
        assert!(change.abs() < 1.5, "{hz} Hz: {change}");
    }
}
