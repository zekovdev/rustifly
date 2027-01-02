//! The equalizer: a curve to take hold of, with the music moving behind it.

use egui::{Align2, Color32, Mesh, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};

use crate::app::App;
use crate::eq::{BANDS, EqSettings, PRESETS, RANGE_DB};
use crate::i18n::{gettext, pgettext};
use crate::model::Action;
use crate::sound::{SPECTRUM_POINTS, SPECTRUM_SAMPLES, Spectrum};
use crate::theme::{self, Icon, Palette};

use super::widgets;
mod engine;

const GRAPH_HEIGHT: f32 = 264.0;
/// Room under the plot for the frequencies.
const LEGEND: f32 = 26.0;
/// How far the plot stays from the graph's sides.
const SIDE: f32 = 34.0;
const LOW_HZ: f32 = 20.0;
const DECADES: f32 = 3.0;

pub(super) fn hertz(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{}k", (hz / 1000.0).round() as u32)
    } else {
        format!("{}", hz.round() as u32)
    }
}

pub(super) fn decibels(db: f32) -> String {
    if db.abs() < 0.05 {
        "0 dB".to_owned()
    } else {
        format!("{db:+.1} dB")
    }
}

/// Where the graph draws frequencies and levels.
#[derive(Clone, Copy)]
struct Plot(Rect);

impl Plot {
    fn x(self, hz: f32) -> f32 {
        self.0.left() + (hz / LOW_HZ).log10() / DECADES * self.0.width()
    }

    fn y(self, db: f32) -> f32 {
        self.0.center().y - db.clamp(-RANGE_DB, RANGE_DB) / RANGE_DB * self.0.height() / 2.0
    }

    fn db(self, y: f32) -> f32 {
        let db = (self.0.center().y - y) / (self.0.height() / 2.0) * RANGE_DB;
        // Half steps, and flat is easy to hit.
        let db = (db.clamp(-RANGE_DB, RANGE_DB) * 2.0).round() / 2.0;
        if db.abs() < 0.6 { 0.0 } else { db }
    }
}

/// Fills between `line` and the height `base`, `near` at the line's farthest
/// reach and `far` at the base.
pub(super) fn fill_to(line: &[Pos2], base: f32, reach: f32, near: Color32, far: Color32) -> Shape {
    let mut mesh = Mesh::default();
    for point in line {
        let part = ((point.y - base).abs() / reach).clamp(0.0, 1.0);
        mesh.colored_vertex(*point, far.lerp_to_gamma(near, part));
        mesh.colored_vertex(pos2(point.x, base), far);
    }
    for index in 0..line.len().saturating_sub(1) as u32 * 2 {
        mesh.add_triangle(index, index + 1, index + 2);
    }
    Shape::mesh(mesh)
}

/// The whole page under the switch: presets, curve, and what surrounds it.
pub(super) fn show(app: &mut App, ui: &mut egui::Ui) {
    let (palette, locale) = (app.palette, app.locale);
    if !engine::panel(app, ui) {
        return;
    }
    presets(app, ui);
    compare(app, ui);
    ui.add_space(14.0);
    graph(app, ui);
    ui.add_space(20.0);

    let mut preamp = app.settings.eq_preamp_db;
    let title = gettext(locale, "Preamp");
    level_row(
        ui,
        &palette,
        &title,
        &gettext(locale, "Raises or lowers the whole signal."),
        &mut preamp,
        RANGE_DB,
        decibels,
    )
    .then(|| app.actions.push(Action::SetEqPreamp(preamp)));

    let settings = crate::app::eq_settings(&app.settings);
    let key = ui.scope_id().with("headroom");
    let room = ui.data_mut(|data| {
        if let Some((before, room)) = data.get_temp::<(EqSettings, f32)>(key)
            && before == settings
        {
            return room;
        }
        let room = settings.headroom_db();
        data.insert_temp(key, (settings, room));
        room
    });
    let title = gettext(locale, "Automatic headroom");
    let detail = gettext(
        locale,
        "Makes room for boosted bands, so loud songs stay clean.",
    );
    let detail = if room > 0.05 {
        format!("{detail} ({})", decibels(-room).replace(' ', "\u{00a0}"))
    } else {
        detail.into_owned()
    };
    widgets::quiet_row(ui, &palette, &title, &detail, 0.0, |ui| {
        let mut on = app.settings.eq_headroom;
        if widgets::switch(ui, &palette, &title, &mut on).changed() {
            app.actions.push(Action::ToggleEqHeadroom);
        }
    });

    let mut balance = app.settings.balance;
    let title = gettext(locale, "Balance");
    let (left, right) = (
        // Translators: the left loudspeaker, shortened to a letter.
        pgettext(locale, "balance", "L").into_owned(),
        // Translators: the right loudspeaker, shortened to a letter.
        pgettext(locale, "balance", "R").into_owned(),
    );
    level_row(
        ui,
        &palette,
        &title,
        &gettext(locale, "Moves the sound to the left or right."),
        &mut balance,
        1.0,
        |balance| {
            let part = (balance.abs() * 100.0).round();
            match balance {
                _ if part < 1.0 => "0".to_owned(),
                b if b < 0.0 => format!("{left} {part:.0}"),
                _ => format!("{right} {part:.0}"),
            }
        },
    )
    .then(|| app.actions.push(Action::SetBalance(balance)));

    let title = gettext(locale, "Mono audio");
    widgets::quiet_row(
        ui,
        &palette,
        &title,
        &gettext(locale, "Plays the same on both sides."),
        0.0,
        |ui| {
            let mut on = app.settings.mono;
            if widgets::switch(ui, &palette, &title, &mut on).changed() {
                app.actions.push(Action::ToggleMono);
            }
        },
    );
}

fn compare(app: &mut App, ui: &mut egui::Ui) {
    let Some(device) = app.audio_profile_id() else {
        return;
    };
    let current = app.output_eq();
    if !current.on || current.engine.pure() {
        return;
    }
    let id = ui.scope_id().with(("curve-a", app.user_id(), &device));
    let de = app.locale == crate::i18n::Locale::German;
    ui.horizontal_wrapped(|ui| {
        if theme::tab_button(
            ui,
            None,
            if de { "Als A merken" } else { "Capture A" },
            false,
        )
        .clicked()
        {
            app.end_comparison();
            ui.data_mut(|d| d.insert_temp(id, current));
        }
        let Some(a) = ui.data(|d| d.get_temp::<crate::eq::EqSettings>(id)) else {
            return;
        };
        let rate = app
            .tap
            .diagnostics
            .rate
            .load(std::sync::atomic::Ordering::Relaxed) as u32;
        let rate = if rate == 0 { 44100 } else { rate };
        let cache = id.with("match");
        type Pair = (
            crate::eq::EqSettings,
            crate::eq::EqSettings,
            u32,
            Option<[crate::eq::EqSettings; 2]>,
        );
        let pair = if let Some((old, b, r, pair)) = ui.data(|d| d.get_temp::<Pair>(cache))
            && old == a
            && b == current
            && rate == r
        {
            pair
        } else {
            let p = crate::eq::EqSettings::compare([a, current], rate);
            ui.data_mut(|d| d.insert_temp(cache, (a, current, rate, p)));
            p
        };
        let Some(pair) = pair else {
            ui.label(if de {
                "Für den Vergleich fehlt Pegelreserve"
            } else {
                "Not enough headroom to compare"
            });
            return;
        };
        for (name, p) in ["A", "B"].into_iter().zip(pair) {
            let text = format!("{name} · {:+.1} dB", p.preamp_db);
            if theme::tab_button(ui, None, &text, false)
                .on_hover_text(if de {
                    "20 s · Pegel anhand der Filter geschätzt"
                } else {
                    "20 s · Level estimated from filter response"
                })
                .clicked()
            {
                app.comparing = Some((
                    device.clone(),
                    std::time::Instant::now() + std::time::Duration::from_secs(20),
                    current,
                ));
                app.eq.publish(p);
                ui.ctx().request_repaint();
            }
        }
        if app.comparing.is_some()
            && theme::tab_button(ui, None, if de { "Beenden" } else { "Stop" }, true).clicked()
        {
            app.end_comparison();
        }
    });
}

fn presets(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    // The built-in presets, then the ones saved here (#702), which carry
    // their preamp too and are the current one when both match.
    let saved = &app.settings.eq_user_presets;
    let in_use = saved.iter().position(|preset| {
        preset.bands_db == app.settings.eq_bands_db && preset.preamp_db == app.settings.eq_preamp_db
    });
    let current = in_use.map(|index| PRESETS.len() + index).or_else(|| {
        PRESETS
            .iter()
            .position(|preset| preset.bands_db == app.settings.eq_bands_db)
    });
    let names: Vec<(usize, &str)> = PRESETS
        .iter()
        .map(|preset| preset.name)
        .chain(saved.iter().map(|preset| preset.name.as_str()))
        .enumerate()
        .collect();
    if let Some(picked) =
        widgets::wrapped_chips(ui, &palette, &names, current.unwrap_or(usize::MAX))
    {
        let action = match picked.checked_sub(PRESETS.len()) {
            Some(user) => Action::ApplyUserEqPreset(saved[user].name.clone()),
            None => Action::ApplyEqPreset(picked),
        };
        app.actions.push(action);
    }
    let in_use = in_use.map(|index| saved[index].name.clone());
    // A curve of one's own can be kept; a preset as it stands needs no name.
    if current.is_none() || in_use.is_some() {
        ui.add_space(10.0);
        preset_controls(app, ui, in_use.as_deref());
    }
}

/// Saving the equalizer as a named preset, and deleting the saved preset
/// that is in use (#702).
pub(super) fn preset_controls(app: &mut App, ui: &mut egui::Ui, current: Option<&str>) {
    let palette = app.palette;
    let locale = app.locale;
    let name_id = ui.make_persistent_id("eq-preset-name");
    let mut name = ui.data(|data| data.get_temp::<String>(name_id).unwrap_or_default());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::splat(8.0);
        let field = egui::Frame::new()
            .fill(palette.surface)
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(ui, |ui| {
                widgets::text_edit(
                    ui,
                    locale,
                    egui::TextEdit::singleline(&mut name)
                        .hint_text(gettext(locale, "Preset name"))
                        .font(theme::regular(14.0))
                        .frame(egui::Frame::NONE)
                        .desired_width(160.0),
                )
            })
            .inner;
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let ready = !name.trim().is_empty();
        let saved = ui
            .add_enabled_ui(ready, |ui| {
                theme::soft_button(
                    ui,
                    &palette,
                    Some(Icon::Plus),
                    &gettext(locale, "Save preset"),
                    false,
                )
            })
            .inner
            .clicked();
        if ready && (saved || entered) {
            app.actions
                .push(Action::SaveEqPreset(name.trim().to_string()));
            name.clear();
        }
        if let Some(current) = current
            && theme::soft_button(
                ui,
                &palette,
                Some(Icon::Trash),
                // Translators: {name} is the name of an equalizer preset the user saved.
                &gettext(locale, "Delete “{name}”").replace("{name}", current),
                false,
            )
            .clicked()
        {
            app.actions
                .push(Action::DeleteEqPreset(current.to_string()));
        }
    });
    ui.data_mut(|data| data.insert_temp(name_id, name));
}

/// The curve over the audible range with a handle on every band. A press
/// anywhere takes the nearest band; a double-click puts it back to flat.
fn graph(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let ctx = ui.ctx().clone();
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), GRAPH_HEIGHT), Sense::hover());
    let plot = Plot(Rect::from_min_max(
        pos2(rect.left() + SIDE, rect.top() + 26.0),
        pos2(rect.right() - 14.0, rect.bottom() - LEGEND - 10.0),
    ));
    let on = app.settings.eq_on;

    // Each band's column takes the pointer, so nothing has to be aimed at.
    let columns: [Rect; 10] = std::array::from_fn(|band| {
        let edge = |other: Option<f32>, end: f32| {
            other.map_or(end, |hz| (plot.x(BANDS[band]) + plot.x(hz)) / 2.0)
        };
        Rect::from_x_y_ranges(
            edge(
                band.checked_sub(1).map(|below| BANDS[below]),
                rect.left() + SIDE - 12.0,
            )..=edge(BANDS.get(band + 1).copied(), rect.right()),
            rect.y_range(),
        )
    });
    let mut held = None;
    let mut near = None;
    for (band, column) in columns.into_iter().enumerate() {
        let value = app.settings.eq_bands_db[band];
        let response = ui.interact(
            column,
            ui.scope_id().with(("eq-band", band)),
            Sense::click_and_drag(),
        );
        let mut wanted = value;
        if response.double_clicked() {
            wanted = 0.0;
        } else if response.is_pointer_button_down_on()
            && let Some(pointer) = response.interact_pointer_pos()
            // The second press of a double-click must not move it again.
            && (response.dragged() || (plot.y(value) - pointer.y).abs() > 9.0)
        {
            wanted = plot.db(pointer.y);
        }
        if response.has_focus() {
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
            let steps = ui.input_mut(|input| {
                let up = input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
                let down = input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
                up as f32 - down as f32
            });
            wanted = (wanted + steps * 0.5).clamp(-RANGE_DB, RANGE_DB);
        }
        if wanted != value {
            app.actions.push(Action::SetEqBand(band, wanted));
        }
        if response.is_pointer_button_down_on() {
            held = Some(band);
        }
        if response.hovered() || response.has_focus() {
            near = Some(band);
        }
        response
            .on_hover_cursor(egui::CursorIcon::ResizeVertical)
            .widget_info(|| {
                egui::WidgetInfo::slider(true, f64::from(value), format!("{} Hz", BANDS[band]))
            });
    }
    if !ui.is_rect_visible(rect) {
        return;
    }

    // A preset glides in; a held handle stays under the pointer.
    let shown = EqSettings {
        on: true,
        bands_db: std::array::from_fn(|band| {
            let seconds = if held == Some(band) { 0.0001 } else { 0.32 };
            crate::motion::glide(
                &ctx,
                ui.scope_id().with(("eq-shown", band)),
                app.settings.eq_bands_db[band],
                seconds,
            )
        }),
        ..EqSettings::default()
    };
    let lit = ctx.animate_bool(ui.scope_id().with("eq-lit"), on);
    let color = palette.dim.lerp_to_gamma(palette.accent, lit);

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 14.0, palette.surface.gamma_multiply(0.7));
    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let y = plot.y(db);
        let strength = if db == 0.0 { 1.0 } else { 0.45 };
        painter.hline(
            plot.0.x_range(),
            y,
            Stroke::new(1.0, palette.outline.gamma_multiply(strength)),
        );
        painter.text(
            pos2(plot.0.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            if db == 0.0 {
                "0".to_owned()
            } else {
                format!("{db:+.0}")
            },
            theme::regular(11.0),
            palette.dim,
        );
    }

    spectrum(app, ui, &painter, plot, color);

    let curve = shown.curve();
    let steps = (plot.0.width() / 3.0).clamp(80.0, 320.0) as usize;
    let line: Vec<Pos2> = (0..=steps)
        .map(|step| {
            let part = step as f32 / steps as f32;
            let hz = LOW_HZ * 10f32.powf(part * DECADES);
            pos2(
                plot.0.left() + part * plot.0.width(),
                plot.y(curve.db_at(hz)),
            )
        })
        .collect();
    painter.add(fill_to(
        &line,
        plot.y(0.0),
        plot.0.height() / 2.0,
        color.gamma_multiply(0.42),
        color.gamma_multiply(0.05),
    ));
    painter.add(Shape::line(line, Stroke::new(2.5, color)));

    for (band, hz) in BANDS.into_iter().enumerate() {
        let taken = held == Some(band) || (held.is_none() && near == Some(band));
        let grow = ctx.animate_bool_with_time(ui.scope_id().with(("eq-near", band)), taken, 0.12);
        let center = pos2(plot.x(hz), plot.y(shown.bands_db[band]));
        if grow > 0.0 {
            painter.vline(
                center.x,
                plot.0.y_range(),
                Stroke::new(1.0, palette.outline.gamma_multiply(grow)),
            );
            painter.circle_filled(center, 8.0 + 8.0 * grow, color.gamma_multiply(0.18 * grow));
        }
        painter.circle_filled(center, 5.5 + 1.5 * grow, color);
        painter.circle_filled(center, 2.5 + 1.5 * grow, palette.window);
        painter.text(
            pos2(center.x, rect.bottom() - LEGEND / 2.0 - 4.0),
            Align2::CENTER_CENTER,
            hertz(hz),
            theme::medium(12.0),
            palette.dim.lerp_to_gamma(palette.text, grow),
        );
        if grow > 0.0 {
            painter.text(
                pos2(center.x, rect.top() + 13.0),
                Align2::CENTER_CENTER,
                decibels(app.settings.eq_bands_db[band]),
                theme::semibold(12.0),
                palette.text.gamma_multiply(grow),
            );
        }
    }
}

/// The music as it plays, faint behind the curve. It costs nothing once the
/// page closes or the music stops.
fn spectrum(app: &App, ui: &egui::Ui, painter: &egui::Painter, plot: Plot, color: Color32) {
    let ctx = ui.ctx();
    if app.motion.reduced() {
        return;
    }
    app.tap.watch();
    let id = ui.scope_id().with("eq-spectrum");
    let state = ctx.data_mut(|data| {
        std::sync::Arc::clone(
            data.get_temp_mut_or_default::<std::sync::Arc<egui::mutex::Mutex<Spectrum>>>(id),
        )
    });
    let mut state = state.lock();
    let playing = app.playing_here_audibly(app.now_playing().as_ref());
    let mut samples = [0.0; SPECTRUM_SAMPLES];
    if playing {
        app.tap.read_window(&mut samples, app.sound_lag());
    }
    let input = if playing { &samples[..] } else { &[] };
    let levels = *state.step(input, std::time::Instant::now());
    if playing || !state.settled() {
        theme::motion_frame(ctx, app.motion_fps());
    }
    if state.settled() {
        return;
    }
    let line: Vec<Pos2> = levels
        .iter()
        .enumerate()
        .map(|(index, level)| {
            pos2(
                plot.0.left() + index as f32 / (SPECTRUM_POINTS - 1) as f32 * plot.0.width(),
                plot.0.bottom() - level * plot.0.height() * 0.92,
            )
        })
        .collect();
    painter.add(fill_to(
        &line,
        plot.0.bottom(),
        plot.0.height(),
        color.gamma_multiply(0.34),
        color.gamma_multiply(0.04),
    ));
}

/// A settings row with a slider that fills from its middle. Returns whether
/// it moved.
pub(super) fn level_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    title: &str,
    detail: &str,
    value: &mut f32,
    range: f32,
    text: impl Fn(f32) -> String,
) -> bool {
    const WIDTH: f32 = 230.0;
    let mut moved = false;
    widgets::quiet_row(ui, palette, title, detail, WIDTH, |ui| {
        moved = level_slider(ui, palette, title, value, range, WIDTH, text);
    });
    moved
}

/// The slider of such a row on its own, `width` wide with its value.
pub(super) fn level_slider(
    ui: &mut egui::Ui,
    palette: &Palette,
    title: &str,
    value: &mut f32,
    range: f32,
    width: f32,
    text: impl Fn(f32) -> String,
) -> bool {
    let before = *value;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click_and_drag());
    let track = Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.center().y - 2.0),
        pos2(rect.right() - 72.0, rect.center().y + 2.0),
    );
    if response.double_clicked() {
        *value = 0.0;
    } else if response.is_pointer_button_down_on()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let part = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let wanted = (part * 2.0 - 1.0) * range;
        // It holds on to the middle.
        *value = if wanted.abs() < range * 0.05 {
            0.0
        } else {
            (wanted / range * 48.0).round() / 48.0 * range
        };
    }
    if response.has_focus() {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        let steps = ui.input_mut(|input| {
            let up = input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight);
            let down = input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft);
            up as f32 - down as f32
        });
        *value = (*value + steps * range / 24.0).clamp(-range, range);
    }
    let near = ui.ctx().animate_bool_with_time(
        response.id.with("near"),
        response.hovered() || response.dragged() || response.has_focus(),
        0.12,
    );
    let x = track.center().x + *value / range * track.width() / 2.0;
    let painter = ui.painter();
    painter.rect_filled(track, 2.0, palette.surface_active);
    painter.rect_filled(
        Rect::from_two_pos(pos2(track.center().x, track.top()), pos2(x, track.bottom())),
        2.0,
        palette.accent,
    );
    painter.circle_filled(pos2(x, track.center().y), 6.0 + 1.5 * near, palette.text);
    painter.text(
        pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        text(*value),
        theme::medium(13.0),
        palette.secondary,
    );
    let spoken = f64::from(*value);
    response.widget_info(|| egui::WidgetInfo::slider(true, spoken, title));
    *value != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_graph_reads_back_what_it_draws() {
        let plot = Plot(Rect::from_min_size(pos2(40.0, 20.0), vec2(600.0, 200.0)));
        for db in [-12.0, -4.5, 0.0, 3.0, 12.0] {
            assert_eq!(plot.db(plot.y(db)), db);
        }
        assert_eq!(plot.db(-500.0), RANGE_DB);
        assert!((plot.x(20.0) - 40.0).abs() < 0.01);
        assert!((plot.x(20_000.0) - 640.0).abs() < 0.01);
    }
}
