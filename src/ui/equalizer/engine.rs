//! Mode selection and native, keyboard-editable EQ controls.
use super::*;
use crate::eq::engine::{CENTRES, Correction, Engine, Mode};
use crate::eq::presets::{Fine, Focus, Relief};
use crate::i18n::Locale;

fn tr(de: bool, german: &'static str, english: &'static str) -> &'static str {
    if de { german } else { english }
}

pub(super) fn panel(app: &mut App, ui: &mut egui::Ui) -> bool {
    let palette = app.palette;
    let de = app.locale == Locale::German;
    let mut e = app.settings.audio_engine.clean();
    let before = e;
    let modes = [
        (Mode::Pure, "Pure"),
        (Mode::Studio, "Studio"),
        (Mode::Immersive, "Immersive"),
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        for (mode, label) in modes {
            if theme::soft_button(ui, &palette, None, label, !e.tune.on && e.mode == mode).clicked()
            {
                e.mode = mode;
                e.tune.on = false;
            }
        }
    });
    ui.add_space(10.);
    let mut classic = false;
    if e.tune.on {
        ui.label(
            egui::RichText::new(tr(
                de,
                "Rustifly Tune ist aktiv. Diese Bänder und Effekte ruhen so lange.",
                "Rustifly Tune is active. These bands and effects rest meanwhile.",
            ))
            .font(theme::regular(14.))
            .color(palette.secondary),
        );
    } else if e.mode == Mode::Pure {
        ui.label(egui::RichText::new(tr(de,
            "EQ, Korrektur, Balance und Effekte sind aus. Lautstärke und Quellformat bleiben erhalten. Mit Soloist werden auch Windows- und Treibereffekte umgangen, wenn das Gerät es erlaubt.",
            "EQ, correction, balance and effects are off. Volume and source format are preserved. With Soloist, Windows and driver effects are bypassed too where the device allows it.")).font(theme::regular(14.)).color(palette.secondary));
    } else {
        let id = ui
            .scope_id()
            .with(("engine-page", e.mode == Mode::Immersive));
        let mut page = ui
            .data(|d| d.get_temp::<usize>(id))
            .unwrap_or(if e.mode == Mode::Immersive { 4 } else { 0 });
        let pages = [
            (4, tr(de, "Effekte", "Effects")),
            (0, tr(de, "10 Bänder", "10 bands")),
            (1, tr(de, "31 Bänder", "31 bands")),
            (2, tr(de, "Parametrisch", "Parametric")),
            (3, tr(de, "Korrektur", "Correction")),
        ];
        if let Some(pick) = widgets::wrapped_chips(
            ui,
            &palette,
            &pages[usize::from(e.mode != Mode::Immersive)..],
            page,
        ) {
            page = pick;
            ui.data_mut(|d| d.insert_temp(id, pick));
        }
        ui.add_space(12.);
        ui.push_id(page, |ui| match page {
            4 => effects(ui, &palette, de, &mut e),
            3 => profiles(app, ui, de, &mut e),
            1 | 2 => bands(app, ui, de, &mut e, page == 2),
            _ => classic = true,
        });
    }
    if before != e {
        app.actions.push(Action::SetAudioEngine(Box::new(e)));
    }
    #[cfg(all(windows, feature = "soloist-native-audio"))]
    if e.pure() || app.settings.exclusive_output {
        ui.add_space(12.);
        let title = "WASAPI Exclusive";
        let detail = if app.settings.audio_device.is_some() {
            tr(
                de,
                "Nur für die Windows-Standardausgabe verfügbar.",
                "Only available on the Windows default output.",
            )
        } else {
            tr(
                de,
                "Nur native Wiedergabe mit 44,1 kHz. Kann andere Apps stummschalten. Bei Bedarf gemeinsame Ausgabe.",
                "Native 44.1 kHz playback only. Can silence other apps. Falls back to shared output.",
            )
        };
        widgets::setting_row(ui, &palette, title, detail, |ui| {
            let mut on = app.settings.exclusive_output;
            ui.add_enabled_ui(on || app.settings.audio_device.is_none(), |ui| {
                if widgets::switch(ui, &palette, title, &mut on).changed() {
                    app.actions.push(Action::ExclusiveOutput(on));
                }
            });
        });
    }
    classic
}

fn effects(ui: &mut egui::Ui, p: &Palette, de: bool, e: &mut Engine) {
    for (index, (name, detail, value)) in [
        (
            tr(de, "Tiefbass", "Sub-bass"),
            tr(
                de,
                "Nimmt sich bei kräftigen Bassspitzen zurück.",
                "Eases back on strong bass peaks.",
            ),
            &mut e.bass,
        ),
        (
            tr(de, "Stereobreite", "Stereo width"),
            tr(
                de,
                "Erweitert die Seiten und hält die Mitte stabil.",
                "Widens the sides while preserving the centre.",
            ),
            &mut e.width,
        ),
        (
            tr(de, "Präsenz", "Presence"),
            tr(
                de,
                "Betont Stimmen um 2,8 kHz.",
                "Brings voices forward around 2.8 kHz.",
            ),
            &mut e.presence,
        ),
        (
            tr(de, "Leise hören", "Low-volume compensation"),
            tr(
                de,
                "Gleicht Bässe und Höhen bei geringer Lautstärke an.",
                "Balances bass and treble at low volume.",
            ),
            &mut e.loudness,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        ui.push_id(name, |ui| {
            widgets::quiet_row(ui, p, name, detail, 260., |ui| {
                ui.horizontal(|ui| {
                    widgets::switch(ui, p, name, &mut e.effects[index]);
                    ui.add_enabled_ui(e.effects[index], |ui| {
                        let id = ui.scope_id().with("amount");
                        match widgets::thin_slider(ui, p, id, name, *value, 140., Some(0.01)) {
                            widgets::SliderEvent::Dragging(v)
                            | widgets::SliderEvent::Committed(v) => {
                                *value = (v * 100.).round() / 100.
                            }
                            _ => {}
                        }
                        let mut percent = (*value * 100.).round();
                        if ui
                            .add(
                                egui::DragValue::new(&mut percent)
                                    .range(0.0..=100.0)
                                    .suffix("%"),
                            )
                            .changed()
                        {
                            *value = percent / 100.;
                        }
                    });
                });
            });
        });
    }
    if theme::soft_button(
        ui,
        p,
        None,
        tr(de, "Effekte zurücksetzen", "Reset effects"),
        false,
    )
    .clicked()
    {
        let d = Engine::default();
        e.effects = d.effects;
        (e.bass, e.width, e.presence, e.loudness) = (d.bass, d.width, d.presence, d.loudness);
    }
}

fn profiles(app: &mut App, ui: &mut egui::Ui, de: bool, e: &mut Engine) {
    let p = app.palette;
    let device = app.audio_profile_id();
    let name = app
        .output_devices
        .get()
        .and_then(|devices| devices.iter().find(|d| Some(d.id.to_string()) == device))
        .map_or_else(
            || tr(de, "Ausgang suchen", "Find output").to_owned(),
            |d| d.name.clone(),
        );
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(name)
                .font(theme::medium(15.))
                .color(p.text),
        );
        if theme::soft_button(ui, &p, None, tr(de, "Aktualisieren", "Refresh"), false).clicked() {
            app.actions.push(Action::ListOutputDevices);
        }
    });
    if app.output_devices.get().is_none()
        && !app.output_devices.is_loading()
        && ui.data(|d| d.get_temp::<bool>(ui.scope_id())).is_none()
    {
        ui.data_mut(|d| d.insert_temp(ui.scope_id(), true));
        app.actions.push(Action::ListOutputDevices);
    }
    let Some(key) = device else {
        return;
    };
    let saved = app.settings.corrections.get(&key).copied();
    let mut profile = saved.unwrap_or_default();
    let imported = profile.filters.iter().any(|f| f.db != 0.) || profile.preamp != 0.;
    let title = tr(de, "Gerätekorrektur", "Device correction");
    let detail = if let Some(preset) = profile.relief {
        let peak = preset.peaks()[0];
        format!("{} Hz · {} · Q {}", peak.hz, decibels(peak.db), peak.q)
    } else if imported {
        format!(
            "{} {} · {}",
            profile.filters.iter().filter(|p| p.db != 0.).count(),
            tr(de, "Filter", "filters"),
            decibels(profile.preamp)
        )
    } else {
        tr(
            de,
            "Was stört dich an diesem Ausgang?",
            "What would you like to reduce on this output?",
        )
        .to_owned()
    };
    widgets::setting_row(ui, &p, title, &detail, |ui| {
        if saved.is_some() {
            widgets::switch(ui, &p, title, &mut e.correction_on);
        }
    });
    let manual = if imported {
        tr(de, "Import", "Imported")
    } else {
        tr(de, "Keine", "None")
    };
    let options = [
        (None, manual),
        (Some(Relief::Rumble), tr(de, "Rumpeln", "Rumble")),
        (Some(Relief::Boom), tr(de, "Dröhnen", "Boom")),
        (Some(Relief::Mud), tr(de, "Mulm", "Muddiness")),
        (Some(Relief::Nasal), tr(de, "Näseln", "Nasal tone")),
        (Some(Relief::Harsh), tr(de, "Schärfe", "Harshness")),
        (Some(Relief::Sibilance), tr(de, "S-Laute", "Sibilance")),
    ];
    if let Some(pick) = widgets::wrapped_chips(ui, &p, &options, profile.relief) {
        profile.relief = pick;
        let next = (imported || pick.is_some()).then_some(profile);
        if saved != next {
            app.actions
                .push(Action::SetCorrection(key.clone(), next.map(Box::new)));
        }
        if next.is_some() {
            e.correction_on = true;
        }
    }
    if imported
        && profile.relief.is_none()
        && theme::soft_button(
            ui,
            &p,
            Some(Icon::Trash),
            tr(de, "Import entfernen", "Remove import"),
            false,
        )
        .clicked()
    {
        app.actions.push(Action::SetCorrection(key.clone(), None));
    }
    ui.add_space(8.);
    ui.label(egui::RichText::new(tr(de,"Bis zu 10 Peak-Filter aus einem Messprofil einfügen. Pro Zeile Frequenz (Hz), Gain (dB) und Q oder ein AutoEQ-PK-Filter.",
        "Paste up to 10 measured peak filters. Use frequency (Hz), gain (dB) and Q per line or AutoEQ PK syntax.")).font(theme::regular(14.)).color(p.secondary));
    let id = ui.scope_id().with(&key);
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    egui::Frame::NONE
        .fill(p.surface)
        .corner_radius(10)
        .inner_margin(10.)
        .show(ui, |ui| {
            widgets::text_edit(
                ui,
                app.locale,
                egui::TextEdit::multiline(&mut text)
                    .char_limit(16384)
                    .hint_text("Filter 1: ON PK Fc 80 Hz Gain -2 dB Q 1.4")
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .frame(egui::Frame::NONE),
            );
        });
    let parsed = Correction::parse(&text);
    if !text.trim().is_empty() && parsed.is_none() {
        ui.colored_label(
            p.warning,
            tr(
                de,
                "Profil prüfen. Nur PK, 20–20.000 Hz, ±12 dB und Q 0,2–20.",
                "Check the profile. PK only, 20–20,000 Hz, ±12 dB and Q 0.2–20.",
            ),
        );
    }
    if ui
        .add_enabled_ui(parsed.is_some(), |ui| {
            theme::soft_button(
                ui,
                &p,
                Some(Icon::Plus),
                tr(de, "Profil übernehmen", "Apply profile"),
                false,
            )
        })
        .inner
        .clicked()
        && let Some(profile) = parsed
    {
        app.actions
            .push(Action::SetCorrection(key, Some(Box::new(profile))));
        e.correction_on = true;
        text.clear();
    }
    ui.data_mut(|d| d.insert_temp(id, text));
}

// A parametric bank may have multiple peaks at the same frequency. Prefer
// the actual handle under the pointer, then the nearest frequency column.
fn band_hit(pos: Pos2, handles: impl Iterator<Item = Pos2>, selected: usize) -> (usize, bool) {
    let mut best = (0, false);
    let mut score = f32::INFINITY;
    for (i, at) in handles.enumerate() {
        let distance = at.distance_sq(pos);
        let direct = distance <= 36.;
        let candidate = if direct {
            distance
        } else {
            37. + (at.x - pos.x).abs()
        };
        if candidate < score || (candidate == score && i == selected) {
            best = (i, direct);
            score = candidate;
        }
    }
    best
}

fn bands(app: &mut App, ui: &mut egui::Ui, de: bool, engine: &mut Engine, param: bool) {
    let p = &app.palette;
    let ten = app.settings.eq_bands_db;
    let rate = app.eq.preview_rate();
    let title = if param {
        tr(de, "Parametrischer EQ", "Parametric EQ")
    } else {
        tr(de, "31-Band-EQ", "31-band EQ")
    };
    let enabled = if param {
        &mut engine.parametric_on
    } else {
        &mut engine.graphic_on
    };
    let base = PRESETS
        .iter()
        .find(|preset| preset.bands_db == ten)
        .map_or(tr(de, "Eigenes Profil", "Custom"), |preset| preset.name);
    let detail = format!("{} · {base}", tr(de, "10-Band-EQ", "10-band EQ"));
    widgets::setting_row(ui, p, title, &detail, |ui| {
        widgets::switch(ui, p, title, enabled);
    });
    let manual = if (param && engine.parametric.iter().any(|p| p.db != 0.))
        || (!param && engine.graphic.iter().any(|v| *v != 0.))
    {
        tr(de, "Eigene", "Custom")
    } else {
        tr(de, "Linear", "Flat")
    };
    let original = *engine;
    let picked = if param {
        let choices = [
            (None, manual),
            (Some(Focus::Weight), tr(de, "Fundament", "Weight")),
            (Some(Focus::Attack), tr(de, "Anschlag", "Attack")),
            (Some(Focus::Body), tr(de, "Fülle", "Body")),
            (Some(Focus::Clarity), tr(de, "Klarheit", "Clarity")),
            (Some(Focus::Speech), tr(de, "Sprache", "Speech")),
            (Some(Focus::Detail), tr(de, "Details", "Detail")),
        ];
        widgets::wrapped_chips(ui, p, &choices, engine.focus).map(|v| engine.focus = v)
    } else {
        let choices = [
            (None, manual),
            (Some(Fine::Auto), tr(de, "Abgleich", "Match")),
            (Some(Fine::Sub), tr(de, "Tiefbass", "Sub-bass")),
            (Some(Fine::Kick), "Kick"),
            (Some(Fine::Warm), tr(de, "Wärme", "Warmth")),
            (Some(Fine::Voices), tr(de, "Stimmen", "Vocals")),
            (Some(Fine::Air), tr(de, "Brillanz", "Air")),
            (Some(Fine::Soft), tr(de, "Sanft", "Soft")),
        ];
        widgets::wrapped_chips(ui, p, &choices, engine.fine).map(|v| engine.fine = v)
    };
    if picked.is_some() {
        if param {
            engine.parametric_on = true;
        } else {
            engine.graphic_on = true;
        }
        if !app.settings.eq_on && original == *engine {
            app.actions.push(Action::ToggleEq);
        }
    }
    ui.add_space(6.);
    // Display the actual linked values, cached until the input or rate changes.
    // Only a hand edit commits them to the manual bank.
    let cache = ui.scope_id().with("resolved");
    let input = (*engine, ten, rate);
    let mut edit = ui.data_mut(|d| {
        if let Some((last, value)) = d.get_temp::<((Engine, [f32; 10], u32), Engine)>(cache)
            && last == input
        {
            return value;
        }
        let value = engine.editor(&ten, rate, param);
        d.insert_temp(cache, (input, value));
        value
    });
    let before = edit;
    let e = &mut edit;
    let id = ui.scope_id().with("band");
    let count = if param {
        e.parametric.len()
    } else {
        CENTRES.len()
    };
    let mut selected = ui
        .data(|d| d.get_temp::<usize>(id))
        .unwrap_or(0)
        .min(count - 1);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 221.), Sense::click_and_drag());
    let plot = Plot(Rect::from_min_max(
        rect.min + vec2(24., 20.),
        rect.max - vec2(25., 34.),
    ));
    let centre = |i: usize, eq: &Engine| {
        if param {
            eq.parametric[i].hz
        } else {
            CENTRES[i]
        }
    };
    let gain = |i: usize, eq: &Engine| {
        if param {
            eq.parametric[i].db
        } else {
            eq.graphic[i]
        }
    };
    let pick = |pos| {
        band_hit(
            pos,
            (0..count).map(|i| pos2(plot.x(centre(i, e)), plot.y(gain(i, e)))),
            selected,
        )
    };
    let hit = response
        .hover_pos()
        .or_else(|| response.interact_pointer_pos())
        .map(pick);
    if let Some((i, direct)) = hit
        && response.is_pointer_button_down_on()
        && let Some(pos) = response.interact_pointer_pos()
    {
        if param && response.drag_started() {
            // Press and movement can arrive in the same frame.
            selected = pick(
                ui.input(|input| input.pointer.press_origin())
                    .unwrap_or(pos),
            )
            .0;
        } else if !param || !response.dragged() {
            selected = i;
        }
        // Selecting a handle to inspect its precise value must not snap
        // it to the drag grid and inadvertently unlink the active preset.
        if !direct || response.dragged() {
            let db = plot.db(pos.y);
            if param {
                e.parametric[selected].db = db;
                if response.dragged() {
                    e.parametric[selected].hz = (20.
                        * 10f32
                            .powf(3. * ((pos.x - plot.0.left()) / plot.0.width()).clamp(0., 1.)))
                    .round();
                }
            } else {
                e.graphic[i] = db;
            }
        }
    }
    if response.double_clicked() {
        if param {
            e.parametric[selected].db = 0.;
        } else {
            e.graphic[selected] = 0.;
        }
    }
    let _ = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 14., p.surface.gamma_multiply(0.7));
    for db in [-12., -6., 0., 6., 12.] {
        painter.line_segment(
            [
                pos2(plot.0.left(), plot.y(db)),
                pos2(plot.0.right(), plot.y(db)),
            ],
            Stroke::new(
                1.,
                p.outline.gamma_multiply(if db == 0. { 1. } else { 0.45 }),
            ),
        );
    }
    for hz in [20., 100., 500., 2000., 10000., 20000.] {
        if hz == 10000. && rect.width() < 430. {
            continue;
        }
        painter.text(
            pos2(plot.x(hz), rect.bottom() - 16.),
            Align2::CENTER_CENTER,
            hertz(hz),
            theme::medium(12.),
            p.secondary,
        );
    }
    // Plot only the bank being edited. The handles are individual gains,
    // the continuous trace includes the overlap between adjacent filters.
    let preview = Engine {
        mode: Mode::Studio,
        tune: Default::default(),
        graphic_on: !param,
        parametric_on: param,
        ..*e
    };
    let key = id.with("curve");
    let points = ui.data_mut(|d| {
        if let Some((last, area, last_rate, points)) =
            d.get_temp::<(Engine, Rect, u32, Vec<Pos2>)>(key)
            && last == preview
            && area == plot.0
            && last_rate == rate
        {
            return points;
        }
        let curve = EqSettings {
            engine: preview,
            ..Default::default()
        }
        .curve_at(rate);
        let points: Vec<_> = (0..=300)
            .map(|i| {
                let hz = 20. * 10f32.powf(i as f32 / 100.);
                pos2(plot.x(hz), plot.y(curve.db_at(hz)))
            })
            .collect();
        d.insert_temp(key, (preview, plot.0, rate, points.clone()));
        points
    });
    painter.add(fill_to(
        &points,
        plot.y(0.),
        plot.0.height() * 0.5,
        p.accent.gamma_multiply(0.32),
        p.accent.gamma_multiply(0.025),
    ));
    painter.add(Shape::line(points, Stroke::new(2., p.accent)));
    for i in 0..count {
        let at = pos2(plot.x(centre(i, e)), plot.y(gain(i, e)));
        let hover = ui.ctx().animate_bool_with_time(
            id.with(i),
            hit.is_some_and(|(band, _)| band == i),
            0.12,
        );
        let radius = if selected == i {
            5.
        } else {
            (plot.0.width() / count as f32 * 0.26).clamp(2., 4.)
        };
        if selected == i || hover > 0. {
            painter.circle_filled(at, radius + 4. + hover * 2., p.accent.gamma_multiply(0.22));
        }
        painter.circle_filled(at, radius + hover, p.text);
    }
    ui.add_space(8.);
    let linked = if param {
        engine.focus.is_some()
    } else {
        engine.fine.is_some()
    };
    ui.horizontal_wrapped(|ui| {
        if theme::soft_button(ui, p, None, "−", false)
            .on_hover_text(tr(de, "Voriges Band", "Previous band"))
            .clicked()
        {
            selected = (selected + count - 1) % count;
        }
        ui.label(
            egui::RichText::new(format!("{:02} / {count}", selected + 1))
                .font(theme::medium(14.))
                .color(p.text),
        );
        if theme::soft_button(ui, p, None, "+", false)
            .on_hover_text(tr(de, "Nächstes Band", "Next band"))
            .clicked()
        {
            selected = (selected + 1) % count;
        }
        if param {
            let peak = &mut e.parametric[selected];
            ui.add(
                egui::DragValue::new(&mut peak.hz)
                    .range(20.0..=20000.0)
                    .speed(1.)
                    .suffix(" Hz"),
            );
            ui.add(
                egui::DragValue::new(&mut peak.db)
                    .range(-12.0..=12.0)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" dB"),
            );
            ui.add(
                egui::DragValue::new(&mut peak.q)
                    .range(0.2..=20.)
                    .speed(0.01)
                    .fixed_decimals(2)
                    .prefix("Q "),
            );
        } else {
            ui.label(format!("{} Hz", CENTRES[selected]));
            ui.add(
                egui::DragValue::new(&mut e.graphic[selected])
                    .range(-12.0..=12.0)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" dB"),
            );
        }
        let label = if linked {
            tr(de, "Preset entfernen", "Clear preset")
        } else {
            tr(de, "Zurücksetzen", "Reset")
        };
        if theme::soft_button(ui, p, None, label, false).clicked() {
            if linked {
                if param {
                    engine.focus = None;
                } else {
                    engine.fine = None;
                }
            } else if param {
                e.parametric = Engine::default().parametric;
            } else {
                e.graphic.fill(0.);
            }
        }
    });
    if param && e.parametric != before.parametric {
        engine.focus = None;
        engine.parametric = e.parametric;
    } else if !param && e.graphic != before.graphic {
        engine.fine = None;
        engine.graphic = e.graphic;
    }
    ui.data_mut(|d| d.insert_temp(id, selected));
}

#[test]
fn coincident_frequencies_select_the_clicked_peak() {
    let points = [pos2(30., 80.), pos2(30., 10.), pos2(31., 65.)];
    let hit = |x, y| band_hit(pos2(x, y), points.into_iter(), 0);
    assert_eq!(hit(30., 11.), (1, true));
    assert_eq!(hit(31., 79.), (0, true));
    assert_eq!(hit(31., 65.), (2, true));
    assert_eq!(hit(40., 65.), (2, false));
    assert_eq!(
        band_hit(points[0], [points[0]; 2].into_iter(), 1),
        (1, true)
    );
}
