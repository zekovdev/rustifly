//! A single short window from the local output drives all visible meters.
//! Nothing is retained from the audio except normalized levels.
use crate::{
    app::{App, NowPlaying},
    theme,
};
use egui::{Color32, Context, Id, Rect, Ui, pos2, vec2};

const BINS: usize = 48;

#[derive(Clone, Copy)]
pub(super) struct Pulse {
    pub beat: f32,
    pub wave: [f32; BINS],
    last: f64,
    floor: f32,
}

impl Default for Pulse {
    fn default() -> Self {
        Self {
            beat: 0.0,
            wave: [0.0; BINS],
            last: -1.0,
            floor: 0.0,
        }
    }
}

impl Pulse {
    fn sample(&mut self, time: f64, samples: &[f32]) {
        let dt = (time - self.last).clamp(0.0, 0.1) as f32;
        self.last = time;
        // A short low-pass envelope picks up bass accents relative to the
        // recent level, so sustained, loud passages don't pin the meter.
        let attack = 1.0 - (-dt * 24.0).exp();
        let mut bass = 0.0;
        let mut power = 0.0;
        for (slot, chunk) in self.wave.iter_mut().zip(samples.as_chunks::<32>().0) {
            let mut energy = 0.0;
            for &sample in chunk {
                bass += (sample - bass) * 0.032;
                power += bass * bass;
                energy += sample * sample;
            }
            let level = (energy / 32.0).sqrt();
            *slot += ((level * 5.0).min(1.0) - *slot) * attack;
        }
        let rms = (power / (32 * BINS) as f32).sqrt();
        self.floor += (rms - self.floor) * (1.0 - (-dt * 2.2).exp());
        let hit = ((rms - self.floor) / (self.floor + 0.045)).clamp(0.0, 1.0);
        self.beat = hit.max(self.beat * (-dt * 8.0).exp());
    }
}

fn key() -> Id {
    Id::unique("local-audio-levels")
}

pub(super) fn read(ctx: &Context) -> Pulse {
    ctx.data(|d| d.get_temp(key())).unwrap_or_default()
}

/// Decorative meters should not keep rendering the entire window at
/// full speed after input stops. Playback and input have separate clocks.
pub(super) fn at_rest(ctx: &Context) -> bool {
    // A window can report the same cursor coordinates repeatedly without
    // the mouse moving. Keep these events available to widgets, but don't
    // let them restart the meter's activity timer. Check intermediate
    // positions too, in case the pointer moved out and back in one pass.
    let (now, pos, active) = ctx.input(|i| {
        let pos = i.pointer.latest_pos();
        let active = i.pointer.any_down()
            || i.events.iter().any(|event| match event {
                egui::Event::PointerMoved(p) => Some(*p) != pos,
                egui::Event::MouseMoved(delta) => *delta != egui::Vec2::ZERO,
                _ => true,
            });
        (i.time, pos, active)
    });
    let id = Id::unique("meter-activity");
    ctx.data_mut(|d| {
        let (last, previous) = d.get_temp_mut_or_insert_with(id, || (now, pos));
        if active || *previous != pos {
            *last = now;
            *previous = pos;
        }
        now - *last >= 3.0
    })
}

pub(super) fn meter_frame(app: &App, ctx: &Context, max: u32) {
    theme::motion_frame(
        ctx,
        app.motion_fps()
            .map(|rate| if rate == 0 { max } else { rate.min(max) }),
    );
}

pub(super) fn update(app: &App, ctx: &Context, now: Option<&NowPlaying>, moving: bool) -> bool {
    if !moving
        || app.studio_session.sleeping
        || app.motion.reduced()
        || !app.playing_here_audibly(now)
    {
        ctx.data_mut(|d| d.remove::<Pulse>(key()));
        return moving && at_rest(ctx);
    }
    let time = ctx.input(|i| i.time);
    let mut pulse = read(ctx);
    if time - pulse.last >= 1.0 / 65.0 {
        app.tap.watch();
        let mut samples = [0.0; 32 * BINS];
        app.tap.read_window(&mut samples, app.sound_lag());
        pulse.sample(time, &samples);
        ctx.data_mut(|d| d.insert_temp(key(), pulse));
    }
    let resting = at_rest(ctx);
    meter_frame(app, ctx, if resting { 12 } else { 60 });
    resting
}

pub(super) fn equalizer(app: &App, ui: &Ui, rect: Rect, color: Color32) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let ctx = ui.ctx();
    let (active, time) = ctx.input(|i| (i.focused, i.time as f32));
    let live = active && !app.motion.reduced() && app.motion_fps().is_some() && !at_rest(ctx);
    let pulse = read(ctx);
    if live && pulse.last < 0.0 {
        // A playing indicator also works when Spotify Connect owns the audio.
        meter_frame(app, ctx, 24);
    }
    for i in 0..4 {
        let level = if pulse.last >= 0.0 {
            pulse.wave[5 + i * 11]
        } else if live {
            0.46 + 0.39 * (time * (6.0 + i as f32) + 2.3 * i as f32).sin()
        } else {
            [0.3, 0.95, 0.55, 0.7][i]
        };
        let h = 3.0 + level * 11.0;
        let center = rect.center() + vec2(i as f32 * 4.0 - 6.0, 7.0 - h / 2.0);
        ui.painter()
            .rect_filled(Rect::from_center_size(center, vec2(2.4, h)), 1.3, color);
    }
}

pub(super) fn waveform(ui: &Ui, bar: Rect, played: f32, ink: Color32) {
    let pulse = read(ui.ctx());
    if pulse.last < 0.0 {
        return;
    }
    let step = bar.width() / BINS as f32;
    for (i, level) in pulse.wave.into_iter().enumerate() {
        let x = bar.left() + step * (0.5 + i as f32);
        let h = level * 9.0;
        if h < 0.5 || x >= played - 4.0 {
            continue;
        }
        let size = vec2((step * 0.5).clamp(1.0, 2.5), bar.height() + h);
        ui.painter().rect_filled(
            Rect::from_center_size(pos2(x, bar.center().y), size),
            1.5,
            ink.gamma_multiply(0.70),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_meters_resume_on_the_first_input() {
        let ctx = Context::default();
        for (now, moved, resting) in [(0.0, false, false), (3.1, false, true), (3.2, true, false)] {
            let input = egui::RawInput {
                time: Some(now),
                events: if moved {
                    vec![egui::Event::PointerMoved(pos2(4.0, 4.0))]
                } else {
                    Vec::new()
                },
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| assert_eq!(at_rest(ui.ctx()), resting));
            output.textures_delta.clear();
        }
    }

    #[test]
    fn duplicate_pointer_reports_do_not_keep_meters_awake() {
        use egui::Event::{MouseMoved, PointerMoved};
        let ctx = Context::default();
        let p = pos2(20.0, 15.0);
        let q = pos2(21.0, 15.0);
        for (now, events, resting) in [
            (0.0, vec![PointerMoved(p)], false),
            (2.9, vec![PointerMoved(p)], false),
            (
                3.0,
                vec![MouseMoved(egui::Vec2::ZERO), PointerMoved(p)],
                true,
            ),
            (3.1, vec![PointerMoved(q)], false),
            (6.2, vec![PointerMoved(q)], true),
            (6.3, vec![PointerMoved(p), PointerMoved(q)], false),
            (9.4, vec![], true),
            (9.5, vec![MouseMoved(vec2(1.0, 0.0))], false),
        ] {
            let input = egui::RawInput {
                time: Some(now),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                for _ in 0..2 {
                    assert_eq!(at_rest(ui.ctx()), resting, "at {now}");
                }
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn silence_stays_still_and_an_attack_decays() {
        let mut p = Pulse::default();
        p.sample(0.0, &[0.0; BINS * 32]);
        assert_eq!(p.beat, 0.0);
        p.sample(0.02, &[0.4; BINS * 32]);
        assert!(p.beat > 0.8 && p.wave[4] > 0.0);
        for n in 2..40 {
            p.sample(n as f64 * 0.02, &[0.0; BINS * 32]);
        }
        assert!(p.beat < 0.01 && p.wave[4] < 0.01);
    }
}
