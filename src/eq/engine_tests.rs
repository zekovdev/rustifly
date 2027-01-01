use super::*;
use engine::{CENTRES, Correction, Engine, Mode, Peak};

fn configured(mode: Mode) -> EqSettings {
    EqSettings {
        engine: Engine {
            mode,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn pure_nulls_exactly_at_five_rates_including_full_scale() {
    let mut settings = configured(Mode::Pure);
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
