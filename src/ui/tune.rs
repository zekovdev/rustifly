//! Rustifly Tune: ten free filters on one curve, three broad controls, a
//! stage and a level of its own.

use egui::{Align, Color32, Layout, Pos2, Rect, Sense, Shape, Stroke, Ui, UiBuilder, pos2, vec2};

use super::{equalizer, studio::inspector, widgets};
use crate::{
    app::App,
    eq::{
        PRESETS, RANGE_DB,
        engine::{Kind, Loudness, Tune},
    },
    i18n::{Locale, gettext},
    model::Action,
    theme::{self, Icon, Palette},
};

pub(super) const TITLE: &str = "Rustifly Tune";

const LOW_HZ: f32 = 17.0;
const HIGH_HZ: f32 = 23_000.0;
/// What the graph shows at least, a little beyond the range of a filter.
const SHOWN_DB: f32 = 13.7;
/// What it shows at most, for filters that add up.
const MOST_DB: f32 = 49.7;
/// The height of the graph with its legends.
const GRAPH: f32 = 380.0;
/// How far a Q handle stays from its point at the narrowest.
const GRIP: f32 = 12.0;
const POPUP: egui::Vec2 = vec2(252.0, 94.0);

const COLORS: [Color32; 10] = [
    Color32::from_rgb(145, 92, 246),
    Color32::from_rgb(84, 112, 250),
    Color32::from_rgb(240, 82, 166),
    Color32::from_rgb(240, 76, 84),
    Color32::from_rgb(244, 124, 84),
    Color32::from_rgb(246, 166, 42),
    Color32::from_rgb(168, 232, 48),
    Color32::from_rgb(48, 206, 132),
    Color32::from_rgb(52, 196, 222),
    Color32::from_rgb(196, 202, 214),
];

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Point,
    Width,
}

/// The graph's area and how many decibels it shows each way.
#[derive(Clone, Copy)]
struct Plot(Rect, f32);

impl Plot {
    fn x(self, hz: f32) -> f32 {
        self.0.left() + (hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln() * self.0.width()
    }
    fn hz(self, x: f32) -> f32 {
        let part = (x - self.0.left()) / self.0.width();
        (LOW_HZ * (HIGH_HZ / LOW_HZ).powf(part)).clamp(20.0, 20_000.0)
    }
    fn y(self, db: f32) -> f32 {
        self.0.center().y - db / self.1 * self.0.height() / 2.0
    }
    fn db(self, y: f32) -> f32 {
        let db = (self.0.center().y - y) / (self.0.height() / 2.0) * self.1;
        (db.clamp(-RANGE_DB, RANGE_DB) * 10.0).round() / 10.0
    }
    fn octave(self) -> f32 {
        self.0.width() / (HIGH_HZ / LOW_HZ).log2()
    }
    /// How far a filter's Q handles are from its point: half of the bell's
    /// own half width.
    fn reach(self, q: f32) -> f32 {
        GRIP + (0.5 / q).asinh() / std::f32::consts::LN_2 / 2.0 * self.octave()
    }
    fn q(self, reach: f32) -> f32 {
        let octaves = ((reach - GRIP) / self.octave() * 2.0).max(0.01);
        (0.5 / (octaves * std::f32::consts::LN_2).sinh()).clamp(0.2, 20.0)
    }
}

/// How many decibels the graph has to show for a curve with this peak, in
/// whole steps of its grid.
fn shown_db(peak: f32) -> f32 {
    let steps = ((peak - SHOWN_DB + 0.5) / 6.0).max(0.0).ceil();
    (SHOWN_DB + 6.0 * steps).min(MOST_DB)
}

/// The furthest the whole curve gets from the middle.
fn peak_db(tune: Tune, rate: u32) -> f32 {
    const STEPS: usize = 96;
    let curve = tune.curve(rate);
    (0..=STEPS)
        .map(|step| LOW_HZ * (HIGH_HZ / LOW_HZ).powf(step as f32 / STEPS as f32))
        .take_while(|hz| hz * 2.04 < rate as f32)
        .map(|hz| curve.db_at(hz).abs())
        .fold(0.0, f32::max)
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Peak => "Peaking",
        Kind::LowShelf => "Low Shelf",
        Kind::HighShelf => "High Shelf",
    }
}

/// The page's tools in the reader's language.
#[derive(Clone, Copy)]
struct Say(bool);
impl Say {
    fn t(self, german: &'static str, english: &'static str) -> &'static str {
        if self.0 { german } else { english }
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    super::settings::beside_tune(app, ui, centred);
}

fn centred(app: &mut App, ui: &mut Ui) {
    let width = ui.available_width().min(1050.0);
    let room = ui.available_rect_before_wrap();
    let area = Rect::from_min_size(
        pos2(room.center().x - width / 2.0, room.top()),
        vec2(width, room.height()),
    );
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| page(app, ui));
}

fn page(app: &mut App, ui: &mut Ui) {
    let p = app.palette;
    let say = Say(app.locale == Locale::German);
    let before = app.settings.audio_engine;
    let mut engine = before;
    let active = before.tune.on && app.settings.eq_on;

    ui.horizontal(|ui| {
        theme::text(ui, TITLE, theme::bold(24.0), p.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut on = active;
            if widgets::switch(ui, &p, TITLE, &mut on).changed() {
                engine.tune.on = on;
                if on && !app.settings.eq_on {
                    app.actions.push(Action::ToggleEq);
                }
            }
        });
    });
    ui.add_space(14.0);
    presets(app, ui, &p, say, &mut engine.tune);
    ui.add_space(22.0);

    heading(ui, &p, "Equalizer", &mut engine.tune.eq, |_ui| {});
    ui.add_enabled_ui(engine.tune.eq, |ui| {
        graph(app, ui, &p, say, &mut engine.tune);
        ui.add_space(8.0);
        let tune = &mut engine.tune;
        broad(
            ui,
            &p,
            [
                (say.t("Bass", "Bass"), &mut tune.bass),
                (say.t("Stimme", "Voice"), &mut tune.voice),
                (say.t("Höhe", "Treble"), &mut tune.treble),
            ],
        );
    });
    ui.add_space(14.0);
    let mut gain = app.settings.eq_preamp_db;
    if equalizer::level_row(
        ui,
        &p,
        say.t("Gesamtpegel", "Overall level"),
        say.t(
            "Hebt oder senkt das ganze Signal.",
            "Raises or lowers the whole signal.",
        ),
        &mut gain,
        RANGE_DB,
        equalizer::decibels,
    ) {
        app.actions.push(Action::SetEqPreamp(gain));
    }

    ui.add_space(18.0);
    spatial(ui, &p, say, &mut engine.tune);
    ui.add_space(18.0);
    smart(ui, &p, say, &mut engine.tune);
    ui.add_space(18.0);
    inspector::route_hint(app, ui);
    ui.add_space(24.0);

    if engine != before {
        // Whoever moves something here wants to hear it.
        if engine.tune.on == before.tune.on {
            engine.tune.on = true;
        }
        app.actions.push(Action::SetAudioEngine(Box::new(engine)));
    }
}

/// A part of the page with its switch and what belongs beside it.
fn heading(ui: &mut Ui, p: &Palette, title: &str, on: &mut bool, beside: impl FnOnce(&mut Ui)) {
    let line = Stroke::new(1.0, p.text.gamma_multiply(0.12));
    let (left, right) = (ui.max_rect().left(), ui.max_rect().right());
    ui.painter().hline(left..=right, ui.cursor().top(), line);
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        widgets::switch(ui, p, title, on);
        ui.add_space(6.0);
        theme::text(ui, title, theme::medium(17.0), p.text);
        ui.with_layout(Layout::right_to_left(Align::Center), beside);
    });
    ui.add_space(12.0);
}

fn presets(app: &mut App, ui: &mut Ui, p: &Palette, say: Say, tune: &mut Tune) {
    let locale = app.locale;
    let fits = |tuning: Tune| tuning.curve_for(*tune) == *tune;
    let flat = say.t("Linear", "Flat").to_owned();
    let mut choices = vec![
        ("zekovdev's preset".to_owned(), Tune::ZEKOVDEV),
        (flat, Tune::bands([0.0; 10])),
    ];
    choices.extend(
        PRESETS
            .iter()
            .filter(|preset| preset.bands_db != [0.0; 10])
            .map(|preset| {
                (
                    gettext(locale, preset.name).into_owned(),
                    Tune::bands(preset.bands_db),
                )
            }),
    );
    let current = choices.iter().position(|(_, tuning)| fits(*tuning));
    let name = current.map_or_else(
        || say.t("Eigene Einstellung", "Custom").to_owned(),
        |index| choices[index].0.clone(),
    );
    let label = say.t("Voreinstellung", "Preset");
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        let response = egui::ComboBox::from_id_salt("tune-preset")
            .selected_text(name.as_str())
            .width(200.0_f32.min(ui.available_width()))
            .popup_style(theme::dropdown())
            .show_ui(ui, |ui| {
                for (index, (name, tuning)) in choices.iter().enumerate() {
                    if theme::choice(ui, current == Some(index), name).clicked() {
                        picked = Some(*tuning);
                    }
                }
            });
        response.response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), label);
            info.current_text_value = Some(name.clone());
            info
        });
        if theme::soft_button(
            ui,
            p,
            Some(Icon::Headphones),
            say.t("Hörtest", "Listening test"),
            false,
        )
        .clicked()
        {
            app.actions
                .push(Action::Open(crate::model::Page::SoundStudio));
        }
    });

    ui.add_space(12.0);
    let used = app.settings.tune_slots.iter().flatten().count();
    theme::text(
        ui,
        format!("{} {used}/9", say.t("Favoriten", "Favourites")),
        theme::regular(13.0),
        p.secondary,
    );
    ui.add_space(4.0);
    let rate = app.eq.preview_rate();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for index in 0..app.settings.tune_slots.len() {
            let slot = app.settings.tune_slots[index];
            let (rect, response) = ui.allocate_exact_size(vec2(64.0, 46.0), Sense::click());
            let here = slot.is_some_and(fits);
            let hot = response.hovered() || response.has_focus();
            let painter = ui.painter();
            painter.rect_filled(rect, 6.0, if hot { p.surface_hover } else { p.surface });
            if here {
                painter.rect_stroke(
                    rect,
                    6.0,
                    Stroke::new(1.5, p.accent),
                    egui::StrokeKind::Inside,
                );
            }
            let spoken = if let Some(tuning) = slot {
                let curve = tuning.curve(rate);
                let inner = rect.shrink2(vec2(8.0, 9.0));
                let line = (0..=28)
                    .map(|step| {
                        let part = step as f32 / 28.0;
                        let db = curve.db_at(20.0 * 1000f32.powf(part)).clamp(-14.0, 14.0);
                        pos2(
                            inner.left() + part * inner.width(),
                            inner.center().y - db / 14.0 * inner.height() / 2.0,
                        )
                    })
                    .collect();
                painter.add(Shape::line(
                    line,
                    Stroke::new(1.5, if here { p.accent } else { p.text }),
                ));
                say.t(
                    "Anwenden. Rechtsklick leert den Platz.",
                    "Apply. Right-click clears the place.",
                )
            } else {
                theme::paint_icon(ui, Icon::Plus, rect, 15.0, p.dim);
                say.t(
                    "Aktuelle Einstellung hier merken",
                    "Keep the current setting here",
                )
            };
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!("{} {}: {spoken}", say.t("Favorit", "Favourite"), index + 1),
                )
            });
            if response.clicked() {
                match slot {
                    Some(tuning) => {
                        picked = Some(tuning);
                    }
                    None => app
                        .actions
                        .push(Action::TuneSlot(index, Some(Box::new(*tune)))),
                }
            } else if slot.is_some() && response.secondary_clicked() {
                app.actions.push(Action::TuneSlot(index, None));
            }
            response.on_hover_text(spoken);
        }
    });
    if let Some(tuning) = picked {
        *tune = Tune {
            eq: true,
            ..tuning.curve_for(*tune)
        };
        // A preset already in place is still asked to play.
        if !tune.on {
            app.actions.push(Action::SetAudioEngine(Box::new(
                crate::eq::engine::Engine {
                    tune: Tune { on: true, ..*tune },
                    ..app.settings.audio_engine
                },
            )));
        }
    }
}

fn graph(app: &App, ui: &mut Ui, p: &Palette, say: Say, tune: &mut Tune) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), GRAPH), Sense::click_and_drag());
    let id = ui.scope_id().with("tune-point");
    let rate = app.eq.preview_rate();
    // The scale rests under a held point, or the point would run away.
    let scale = id.with("scale");
    let held = response.is_pointer_button_down_on() || response.drag_stopped();
    let held = held
        .then(|| ui.data(|d| d.get_temp::<f32>(scale)))
        .flatten();
    let shown = held.unwrap_or_else(|| {
        let wanted = shown_db(peak_db(*tune, rate));
        ui.ctx()
            .animate_value_with_time(id.with("scale-move"), wanted, 0.2)
    });
    ui.data_mut(|d| d.insert_temp(scale, shown));
    let area = Rect::from_min_max(rect.min + vec2(50.0, 34.0), rect.max - vec2(2.0, 28.0));
    let plot = Plot(area, shown);
    let drag = id.with("drag");
    // No point is open when the page is entered.
    let pass = ui.ctx().cumulative_pass_nr();
    let seen = id.with("seen");
    let stayed = ui
        .data(|d| d.get_temp::<u64>(seen))
        .is_some_and(|last| last + 1 >= pass);
    ui.data_mut(|d| d.insert_temp(seen, pass));
    let mut selected = ui
        .data(|d| d.get_temp::<Option<usize>>(id))
        .flatten()
        .filter(|_| stayed);
    let at = |tune: &Tune, index: usize| {
        let filter = tune.filters[index];
        pos2(plot.x(filter.hz), plot.y(filter.db))
    };
    let hit = |pointer: Pos2, tune: &Tune, selected: Option<usize>| {
        let mut best: Option<(f32, usize, Part)> = None;
        let mut consider = |distance: f32, index, part| {
            if distance < 15.0 && best.is_none_or(|(near, ..)| distance < near) {
                best = Some((distance, index, part));
            }
        };
        // The selected point comes first where two lie on each other.
        if let Some(selected) = selected {
            consider(pointer.distance(at(tune, selected)), selected, Part::Point);
            let reach = plot.reach(tune.filters[selected].q);
            for side in [-1.0, 1.0] {
                let handle = at(tune, selected) + vec2(side * reach, 0.0);
                consider(pointer.distance(handle), selected, Part::Width);
            }
        }
        for index in 0..tune.filters.len() {
            consider(pointer.distance(at(tune, index)), index, Part::Point);
        }
        best.map(|(_, index, part)| (index, part))
    };
    if (response.drag_started() || response.clicked() || response.double_clicked())
        && let Some(pointer) = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| response.interact_pointer_pos())
    {
        let found = hit(pointer, tune, selected);
        if let Some((index, _)) = found {
            selected = Some(index);
        }
        if response.drag_started() {
            ui.data_mut(|d| d.insert_temp(drag, found.map(|(_, part)| part)));
        } else if response.double_clicked()
            && let Some((index, _)) = found
        {
            tune.filters[index].db = 0.0;
        }
    } else if response.clicked() {
        // The keyboard has no pointer: each press opens the next point.
        selected = Some(selected.map_or(0, |index| (index + 1) % tune.filters.len()));
    }
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
        && let Some(Some(part)) = ui.data(|d| d.get_temp::<Option<Part>>(drag))
        && let Some(selected) = selected
    {
        let filter = &mut tune.filters[selected];
        match part {
            Part::Point => {
                let hz = plot.hz(pointer.x);
                let step = if hz < 100.0 {
                    1.0
                } else {
                    hz.log10().floor().exp2()
                };
                filter.hz = ((hz / step).round() * step).clamp(20.0, 20_000.0);
                filter.db = plot.db(pointer.y);
                filter.on = true;
            }
            Part::Width => {
                let reach = (pointer.x - plot.x(filter.hz)).abs();
                filter.q = (plot.q(reach) * 100.0).round() / 100.0;
            }
        }
    }
    // A press beside the point and its fields closes them. One in an open
    // list of the fields only closes that list.
    if let Some(index) = selected
        && let Some(pointer) = ui.input(|i| {
            i.pointer
                .primary_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        })
        && !card(plot, at(tune, index)).contains(pointer)
        && hit(pointer, tune, selected).is_none()
        && !egui::Popup::is_any_open(ui.ctx())
    {
        selected = None;
    }
    ui.data_mut(|d| d.insert_temp(id, selected));
    let over = response
        .hover_pos()
        .and_then(|pointer| hit(pointer, tune, selected));
    if over.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let painter = ui.painter();
    regions(ui, p, say, plot);
    painter.rect_filled(plot.0, 4.0, p.surface.gamma_multiply(0.6));
    let grid = Stroke::new(1.0, p.text.gamma_multiply(0.06));
    let step = if plot.1 > 26.0 { 12 } else { 6 };
    let lines = plot.1 as i32 / step;
    for db in (-lines..=lines).map(|line| (line * step) as f32) {
        painter.hline(plot.0.x_range(), plot.y(db), grid);
        painter.text(
            pos2(plot.0.left() - 8.0, plot.y(db)),
            egui::Align2::RIGHT_CENTER,
            format!("{db:+.0} dB").replace("+0", "0"),
            theme::regular(11.0),
            p.secondary,
        );
    }
    for hz in [
        20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0,
    ] {
        painter.vline(plot.x(hz), plot.0.y_range(), grid);
        // A narrow window keeps every second name.
        if plot.0.width() > 480.0 || [20.0, 100.0, 500.0, 2000.0, 10_000.0].contains(&hz) {
            painter.text(
                pos2(plot.x(hz), plot.0.bottom() + 15.0),
                egui::Align2::CENTER_CENTER,
                equalizer::hertz(hz),
                theme::regular(11.0),
                p.secondary,
            );
        }
    }

    let steps = (plot.0.width() / 3.0) as usize;
    let trace = |tuning: Tune| -> Vec<Pos2> {
        let curve = tuning.curve(rate);
        (0..=steps)
            .map(|step| step as f32 / steps.max(1) as f32)
            .map(|part| (part, LOW_HZ * (HIGH_HZ / LOW_HZ).powf(part)))
            // Nothing is heard above half of the sample rate.
            .take_while(|(_, hz)| hz * 2.04 < rate as f32)
            .map(|(part, hz)| {
                pos2(
                    plot.0.left() + part * plot.0.width(),
                    plot.y(curve.db_at(hz)),
                )
            })
            .collect()
    };
    let shown = painter.with_clip_rect(plot.0.intersect(ui.clip_rect()));
    if let Some(selected) = selected
        && tune.filters[selected].on
    {
        let color = COLORS[selected];
        let filter = tune.filters[selected];
        let mut own = Tune::bands([0.0; 10]);
        own.filters[selected] = filter;
        let line = trace(own);
        shown.add(equalizer::fill_to(
            &line,
            plot.y(0.0),
            plot.0.height() / 2.0,
            color.gamma_multiply(0.30),
            color.gamma_multiply(0.06),
        ));
        shown.add(Shape::line(line, Stroke::new(1.5, color)));
    }
    shown.add(Shape::line(trace(*tune), Stroke::new(2.0, p.text)));

    if let Some(selected) = selected {
        let color = COLORS[selected];
        let middle = at(tune, selected);
        let reach = plot.reach(tune.filters[selected].q);
        shown.line_segment(
            [middle - vec2(reach, 0.0), middle + vec2(reach, 0.0)],
            Stroke::new(2.0, color),
        );
        for side in [-1.0, 1.0] {
            shown.circle_filled(middle + vec2(side * reach, 0.0), 3.5, color);
        }
        shown.circle_filled(middle, 11.0, color.gamma_multiply(0.35));
    }
    for (index, filter) in tune.filters.iter().enumerate() {
        let point = at(tune, index);
        let size = if over == Some((index, Part::Point)) {
            7.0
        } else {
            5.5
        };
        if filter.on {
            shown.circle_filled(point, size, COLORS[index]);
        } else {
            shown.circle_stroke(point, size - 1.0, Stroke::new(1.5, COLORS[index]));
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Slider,
            ui.is_enabled(),
            selected.map_or_else(
                || say.t("Filterkurve", "Filter curve").to_owned(),
                |index| format!("Filter {}", index + 1),
            ),
        )
    });

    if let Some(selected) = selected {
        let rect = card(plot, at(tune, selected));
        fields(ui, p, say, rect, selected, tune);
    }
}

/// Where the fields of the point at `middle` are: above it, or below it
/// where the top is too near.
fn card(plot: Plot, middle: Pos2) -> Rect {
    let above = middle.y - 24.0 - POPUP.y;
    let top = if above > plot.0.top() {
        above
    } else {
        (middle.y + 24.0).min(plot.0.bottom() - POPUP.y)
    };
    let left = (middle.x - POPUP.x / 2.0)
        .min(plot.0.right() - POPUP.x - 4.0)
        .max(plot.0.left() + 4.0);
    Rect::from_min_size(pos2(left, top), POPUP)
}

fn regions(ui: &Ui, p: &Palette, say: Say, plot: Plot) {
    let edges = [LOW_HZ, 62.0, 265.0, 550.0, 2300.0, 7000.0, HIGH_HZ];
    let long = [
        say.t("Tiefbass", "Sub bass"),
        "Bass",
        say.t("Untere Mitten", "Low mids"),
        say.t("Mitten", "Mids"),
        say.t("Obere Mitten", "Upper mids"),
        say.t("Höhen", "Highs"),
    ];
    let short = [
        "Sub",
        "Bass",
        say.t("Tief", "Low"),
        say.t("Mitte", "Mids"),
        say.t("Präsenz", "Presence"),
        say.t("Höhen", "Highs"),
    ];
    let names = if plot.0.width() > 820.0 { long } else { short };
    for (pair, name) in edges.windows(2).zip(names) {
        let rect = Rect::from_min_max(
            pos2(plot.x(pair[0]) + 1.0, plot.0.top() - 32.0),
            pos2(plot.x(pair[1]) - 1.0, plot.0.top() - 4.0),
        );
        ui.painter().rect_filled(rect, 3.0, p.surface);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            name,
            theme::regular(11.0),
            p.secondary,
        );
    }
}

/// The selected filter in numbers.
fn fields(ui: &mut Ui, p: &Palette, say: Say, rect: Rect, index: usize, tune: &mut Tune) {
    // Keeps a press beside a field from reaching the graph below.
    ui.interact(
        rect,
        ui.scope_id().with("tune-fields"),
        Sense::click_and_drag(),
    );
    ui.painter().rect_filled(rect, 7.0, p.overlay);
    ui.painter().rect_stroke(
        rect,
        7.0,
        Stroke::new(1.0, p.outline),
        egui::StrokeKind::Inside,
    );
    let filter = &mut tune.filters[index];
    let inner = rect.shrink2(vec2(10.0, 8.0));
    // A child of its own, so that the page goes on below the graph.
    let mut child = ui.new_child(UiBuilder::new().id_salt("tune-fields").max_rect(inner));
    let ui = &mut child;
    ui.spacing_mut().interact_size.y = 24.0;
    ui.spacing_mut().button_padding.y = 2.0;
    ui.horizontal(|ui| {
        let name = format!("{} {}", say.t("Aktiv", "Enabled"), index + 1);
        let (dot, response) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::click());
        if response.clicked() {
            filter.on = !filter.on;
        }
        if filter.on {
            ui.painter().circle_filled(dot.center(), 7.0, COLORS[index]);
        } else {
            ui.painter()
                .circle_stroke(dot.center(), 6.0, Stroke::new(1.5, COLORS[index]));
        }
        let on = filter.on;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, &name)
        });
        let label = if on {
            say.t("An", "On")
        } else {
            say.t("Aus", "Off")
        };
        theme::text(ui, label, theme::medium(12.0), p.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("tune-kind")
                .selected_text(kind_name(filter.kind))
                .width(118.0)
                .popup_style(theme::dropdown())
                .show_ui(ui, |ui| {
                    for kind in [Kind::Peak, Kind::LowShelf, Kind::HighShelf] {
                        if theme::choice(ui, filter.kind == kind, kind_name(kind)).clicked() {
                            filter.kind = kind;
                        }
                    }
                });
        });
    });
    let speed = (filter.hz * 0.005).max(0.1);
    let places = usize::from(filter.hz < 1000.0);
    let controls = [
        (
            say.t("Verstärkung", "Gain"),
            egui::DragValue::new(&mut filter.db)
                .range(-RANGE_DB..=RANGE_DB)
                .speed(0.1)
                .fixed_decimals(1)
                .suffix(" dB"),
        ),
        (
            say.t("Frequenz", "Frequency"),
            egui::DragValue::new(&mut filter.hz)
                .range(20.0..=20_000.0)
                .speed(speed)
                .fixed_decimals(places)
                .suffix(" Hz"),
        ),
        (
            "Q",
            egui::DragValue::new(&mut filter.q)
                .range(0.2..=20.0)
                .speed(0.01)
                .fixed_decimals(2),
        ),
    ];
    let width = (inner.width() - 12.0) / 3.0;
    for (column, (name, control)) in controls.into_iter().enumerate() {
        let left = inner.left() + column as f32 * (width + 6.0);
        let field = Rect::from_min_size(pos2(left, inner.top() + 32.0), vec2(width, 24.0));
        ui.put(field, control).on_hover_text(name);
        ui.painter().text(
            pos2(field.center().x, field.bottom() + 12.0),
            egui::Align2::CENTER_CENTER,
            name,
            theme::regular(11.0),
            p.secondary,
        );
    }
}

/// The three broad controls beside each other, or under each other where
/// there is no room.
fn broad(ui: &mut Ui, p: &Palette, controls: [(&str, &mut f32); 3]) {
    if ui.available_width() < 700.0 {
        for (name, value) in controls {
            equalizer::level_row(ui, p, name, "", value, RANGE_DB, equalizer::decibels);
        }
        return;
    }
    ui.columns(3, |columns| {
        for (ui, (name, value)) in columns.iter_mut().zip(controls) {
            theme::text(ui, name, theme::medium(14.0), p.text);
            let width = ui.available_width();
            equalizer::level_slider(ui, p, name, value, RANGE_DB, width, equalizer::decibels);
        }
    });
}

/// A control from 0 to 1 with its name and value.
fn amount(ui: &mut Ui, p: &Palette, name: &str, part: &mut f32, value: impl Fn(f32) -> String) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(76.0, 26.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            name,
            theme::regular(14.0),
            p.text,
        );
        let width = (ui.available_width() - 70.0).clamp(80.0, 320.0);
        let id = ui.scope_id().with(("tune-amount", name));
        if let widgets::SliderEvent::Dragging(new) | widgets::SliderEvent::Committed(new) =
            widgets::thin_slider(ui, p, id, name, *part, width, None)
        {
            *part = new;
        }
        theme::text(ui, value(*part), theme::medium(13.0), p.secondary);
    });
}

fn percent(part: f32) -> String {
    format!("{:.0} %", part * 100.0)
}

fn spatial(ui: &mut Ui, p: &Palette, say: Say, tune: &mut Tune) {
    let mut headphones = tune.headphones;
    heading(ui, p, "Spatial Audio", &mut tune.spatial, |ui| {
        // Laid out from the right.
        for (mode, name) in [
            (false, say.t("Lautsprecher", "Speakers")),
            (true, say.t("Kopfhörer", "Headphones")),
        ] {
            if theme::tab_button(ui, None, name, headphones == mode).clicked() {
                headphones = mode;
            }
        }
    });
    tune.headphones = headphones;
    ui.add_enabled_ui(tune.spatial, |ui| {
        if !tune.headphones {
            amount(ui, p, say.t("Breite", "Width"), &mut tune.width, percent);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            stage(ui, p, say, tune);
            ui.add_space(20.0);
            ui.vertical(|ui| {
                ui.add_space(38.0);
                let mut part = (tune.angle - 10.0) / 80.0;
                let held = part;
                amount(ui, p, say.t("Winkel", "Angle"), &mut part, |part| {
                    format!("{:.0}°", 10.0 + part * 80.0)
                });
                if part != held {
                    tune.angle = (10.0 + part * 80.0).round();
                }
                amount(
                    ui,
                    p,
                    say.t("Stärke", "Strength"),
                    &mut tune.strength,
                    percent,
                );
            });
        });
    });
}

/// The listener from above, with both speakers to take hold of.
fn stage(ui: &mut Ui, p: &Palette, say: Say, tune: &mut Tune) {
    let (rect, response) = ui.allocate_exact_size(vec2(170.0, 150.0), Sense::click_and_drag());
    let ear = rect.center();
    let radius = 60.0;
    if response.is_pointer_button_down_on()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let from = pointer - ear;
        if from.length() > 12.0 {
            let angle = from.x.abs().atan2(-from.y).to_degrees();
            tune.angle = angle.clamp(10.0, 90.0).round();
        }
    }
    let painter = ui.painter();
    painter.circle_stroke(ear, radius, Stroke::new(1.0, p.text.gamma_multiply(0.18)));
    painter.circle_filled(ear, 13.0, p.surface_active);
    theme::paint_icon(
        ui,
        Icon::Headphones,
        Rect::from_center_size(ear, vec2(15.0, 15.0)),
        15.0,
        p.text,
    );
    let angle = tune.angle.to_radians();
    let color = if tune.spatial { p.accent } else { p.dim };
    for (side, name) in [(-1.0, "L"), (1.0, "R")] {
        let at = ear + vec2(side * angle.sin(), -angle.cos()) * radius;
        painter.line_segment([ear, at], Stroke::new(1.0, color.gamma_multiply(0.4)));
        painter.circle_filled(at, 11.0, color);
        painter.text(
            at,
            egui::Align2::CENTER_CENTER,
            name,
            theme::medium(11.0),
            p.on_accent,
        );
    }
    let spoken = f64::from(tune.angle);
    response.widget_info(|| {
        egui::WidgetInfo::slider(
            true,
            spoken,
            say.t("Winkel der Lautsprecher", "Speaker angle"),
        )
    });
}

fn smart(ui: &mut Ui, p: &Palette, say: Say, tune: &mut Tune) {
    heading(ui, p, "Smart Volume", &mut tune.smart, |_ui| {});
    ui.add_enabled_ui(tune.smart, |ui| {
        amount(ui, p, "Level", &mut tune.level, percent);
        ui.add_space(4.0);
        let choices = [
            (Loudness::Quiet, say.t("Leise", "Quiet")),
            (Loudness::Balanced, say.t("Ausgewogen", "Balanced")),
            (Loudness::Loud, say.t("Laut", "Loud")),
        ];
        if let Some(pick) = widgets::wrapped_chips(ui, p, &choices, tune.loudness) {
            tune.loudness = pick;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_give_back_the_width_they_show() {
        let plot = Plot(
            Rect::from_min_size(pos2(50.0, 0.0), vec2(1000.0, 300.0)),
            SHOWN_DB,
        );
        for q in [0.2, 0.7, 1.0, 3.0, 12.0] {
            assert!((plot.q(plot.reach(q)) / q - 1.0).abs() < 0.01, "{q}");
        }
        for hz in [20.0, 60.0, 1000.0, 20_000.0] {
            assert!((plot.hz(plot.x(hz)) / hz - 1.0).abs() < 0.001, "{hz}");
        }
        assert_eq!(plot.db(plot.y(-5.0)), -5.0);
    }

    #[test]
    fn the_graph_grows_with_a_curve_that_adds_up() {
        assert_eq!(shown_db(0.0), SHOWN_DB);
        assert_eq!(shown_db(12.0), SHOWN_DB);
        for peak in [14.0, 20.0, 31.0, 45.0] {
            assert!(shown_db(peak) > peak, "{peak}");
        }
        assert_eq!(shown_db(200.0), MOST_DB);
    }
}
