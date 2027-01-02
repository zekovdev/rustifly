//! The listening room uses the same settings, controls and navigation as the player.
use super::widgets::{SliderEvent, thin_slider_at};
use crate::{
    app::App,
    eq::{
        BANDS,
        engine::{Engine, Mode},
    },
    i18n::Locale,
    listening::{Lab, PRESETS, Side},
    model::Action,
    theme::{self, Icon, Palette},
};
use egui::{Align, Align2, Id, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use std::time::Instant;

pub(super) fn title(locale: Locale) -> &'static str {
    if locale == Locale::German {
        "Klangstudio"
    } else {
        "Sound studio"
    }
}
fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Pure => "Pure",
        Mode::Studio => "Studio",
        Mode::Immersive => "Immersive",
    }
}
fn area(ui: &mut Ui, r: Rect, id: &str, reverse: bool) -> Ui {
    let layout = if reverse {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(r).layout(layout));
    child.spacing_mut().item_spacing.x = 6.;
    child
}
fn block(ui: &mut Ui, w: f32, h: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    Rect::from_center_size(r.center(), vec2(w, h))
}
fn clock(t: f32) -> String {
    let t = t as u32;
    format!("{}:{:02}", t / 60, t % 60)
}
fn source(l: &Lab, de: bool) -> &str {
    l.clip
        .as_ref()
        .and_then(|p| p.name.as_deref())
        .unwrap_or(if de {
            "Stereo-Testsignal"
        } else {
            "Stereo test signal"
        })
}
fn play(ui: &mut Ui, p: &Palette, l: &Lab, de: bool) -> bool {
    let (icon, label) = if l.playing() {
        (Icon::PauseFilled, "Pause")
    } else {
        (
            Icon::PlayFilled,
            if de {
                "Hörtest starten"
            } else {
                "Play sample"
            },
        )
    };
    theme::circle_button(ui, icon, 44., p.text, p.text_hover(), p.window, label).clicked()
}

pub(super) fn sound_reset(app: &mut App, ui: &mut Ui) {
    let de = app.locale == Locale::German;
    let (label, tip, icon, action) = if app.sound_before_reset.is_some() {
        (
            if de { "Rückgängig" } else { "Undo reset" },
            if de {
                "Vorherigen Klang wiederherstellen"
            } else {
                "Restore your previous sound"
            },
            Icon::ArrowLeft,
            Action::UndoSoundReset,
        )
    } else {
        let current = crate::app::eq_settings(&app.settings);
        if current == current.signature() {
            return;
        }
        (
            if de {
                "Klang zurücksetzen"
            } else {
                "Reset sound"
            },
            if de {
                "Studio mit Rustifly Signature und automatischer Pegelabsenkung. Eigene Presets und Gerätekorrekturen bleiben erhalten."
            } else {
                "Restore Studio with Rustifly Signature and automatic headroom. Saved presets and device corrections are kept."
            },
            Icon::Refresh,
            Action::ResetSound,
        )
    };
    if theme::soft_button(ui, &app.palette, Some(icon), label, false)
        .on_hover_text(tip)
        .clicked()
    {
        app.actions.push(action);
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let settings = app.output_eq();
    let mut l = app.listening_lab.take().unwrap_or_else(|| {
        Box::new(Lab::new(
            ui.ctx(),
            settings,
            app.audio_profile_id()
                .or_else(|| app.settings.audio_device.clone()),
            app.settings.audio_buffer_ms,
        ))
    });
    l.tick(ui.ctx(), settings);
    // Media keys and Connect can resume the main player outside this view.
    if l.playing() && app.believed_playing() {
        l.toggle();
    }
    let p = app.palette;
    let de = app.locale == Locale::German;
    let w = ui.available_width().min(1050.);
    let compact = w < 650.;
    let sep = Stroke::new(1., p.text.gamma_multiply(0.12));
    let mode = settings.engine.mode;
    let tune = settings.engine.tune.on;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        ui.add_space(8.);
        let r = block(ui, w, 39.);
        ui.painter().text(
            r.left_center(),
            Align2::LEFT_CENTER,
            title(app.locale),
            theme::bold(30.),
            p.text,
        );
        let mut row = area(ui, r, "measure", true);
        if theme::soft_button(
            &mut row,
            &p,
            Some(Icon::Info),
            if de { "Messung" } else { "Measurement" },
            l.measuring,
        )
        .clicked()
        {
            l.measuring = !l.measuring
        }
        ui.add_space(13.);
        let r = block(ui, w, 32.);
        let mut row = area(ui, r, "mode", false);
        for m in [Mode::Pure, Mode::Studio, Mode::Immersive] {
            if theme::tab_button(&mut row, None, mode_name(m), !tune && mode == m).clicked()
                && (tune || m != mode)
            {
                let mut engine = settings.engine;
                engine.mode = m;
                engine.tune.on = false;
                app.actions.push(Action::SetAudioEngine(Box::new(engine)));
            }
        }
        if theme::tab_button(&mut row, None, super::tune::TITLE, tune).clicked() {
            app.actions.push(Action::Open(crate::model::Page::Tune));
        }
        let reset = if w < 560. {
            ui.add_space(6.);
            block(ui, w, 32.)
        } else {
            r
        };
        sound_reset(app, &mut area(ui, reset, "reset-sound", w >= 560.));
        if l.measuring {
            measurement(ui, w, &p, &mut l, de)
        }
        ui.add_space(19.);
        let r = block(ui, w, if compact { 120. } else { 80. });
        ui.painter().hline(r.x_range(), r.top(), sep);
        ui.painter().hline(r.x_range(), r.bottom(), sep);
        let first = if compact {
            r.with_max_y(r.top() + 64.)
        } else {
            r
        };
        if play(&mut area(ui, first, "play", false), &p, &l, de) {
            app.actions.push(Action::Listen)
        }
        let right = if compact { r.right() } else { r.right() - 272. };
        let paint = ui.painter().with_clip_rect(first.with_max_x(right));
        paint.text(
            first.left_center() + vec2(57., -8.),
            Align2::LEFT_CENTER,
            source(&l, de),
            theme::bold(14.),
            p.text,
        );
        let detail = if let Some(file) = l.error {
            if file {
                if de {
                    "Audioausgabe nicht verfügbar"
                } else {
                    "Audio device unavailable"
                }
            } else if de {
                "Bitte eine gültige Mono- oder Stereodatei wählen"
            } else {
                "Choose a valid mono or stereo file"
            }
            .to_owned()
        } else if !l.ready() {
            if de {
                "Wird vorbereitet …"
            } else {
                "Preparing …"
            }
            .to_owned()
        } else if let Some(pair) = l.clip.as_ref() {
            let rate = format!("{:.1}", pair.rate as f32 / 1000.);
            format!(
                "{} / {}    {} kHz · Stereo",
                clock(l.time()),
                clock(pair.seconds()),
                if de { rate.replace('.', ",") } else { rate }
            )
        } else {
            String::new()
        };
        paint.text(
            first.left_center() + vec2(57., 10.),
            Align2::LEFT_CENTER,
            detail,
            theme::regular(12.),
            if l.error.is_some() {
                p.danger
            } else {
                p.secondary
            },
        );
        let mut row = area(
            ui,
            if compact {
                r.with_min_y(r.top() + 59.)
            } else {
                r
            },
            "files",
            !compact,
        );
        row.add_enabled_ui(l.ready(), |ui| {
            let file = theme::soft_button(
                ui,
                &p,
                Some(Icon::Music),
                if de { "Eigene Datei" } else { "Local file" },
                false,
            )
            .on_hover_text(if de {
                "FLAC, WAV, MP3, Ogg Vorbis · bis zu 20 Sekunden lokal"
            } else {
                "FLAC, WAV, MP3, Ogg Vorbis · up to 20 seconds, locally"
            });
            if file.clicked() {
                l.load(true);
            }
            if theme::soft_button(
                ui,
                &p,
                Some(Icon::AudioLines),
                if de { "Testsignal" } else { "Test signal" },
                false,
            )
            .clicked()
            {
                l.load(false)
            }
        });
        ui.add_space(22.);
        let wrap_presets = w < 442.;
        let extra = if wrap_presets { 36. } else { 0. };
        let r = block(ui, w, if compact { 327. + extra } else { 297. });
        ui.painter().rect_filled(
            r,
            16.,
            p.text.gamma_multiply(if p.dark { 0.063 } else { 0.05 }),
        );
        let body = r.shrink2(vec2(if compact { 12. } else { 26. }, 22.));
        let pure = tune || mode == Mode::Pure;
        let name = if tune {
            super::tune::TITLE
        } else if pure {
            if de { "EQ umgangen" } else { "EQ bypassed" }
        } else {
            "Equalizer"
        };
        ui.painter().text(
            body.left_top() + vec2(0., 15.),
            Align2::LEFT_CENTER,
            name,
            theme::bold(18.),
            p.text,
        );
        let row = body.with_min_y(body.top() + if compact { 31. } else { 0. });
        let row = row.with_max_y(row.top() + 31.);
        let mut bands = if settings.on && !pure {
            settings.bands_db
        } else {
            [0.; 10]
        };
        let old = bands;
        let mut apply = false;
        let names = if de {
            ["Signature", "Kontur", "Tiefbass", "Stimmen", "Linear"]
        } else {
            ["Signature", "Contour", "Deep bass", "Vocals", "Flat"]
        };
        let mut presets = area(ui, row, "presets", !compact);
        for i in 0..PRESETS.len() {
            if wrap_presets && i == 3 {
                presets = area(ui, row.translate(vec2(0., extra)), "more-presets", false);
            }
            let index = if compact { i } else { PRESETS.len() - 1 - i };
            let (name, values) = (names[index], PRESETS[index]);
            let selected = !pure && settings.on && old == values;
            if presets
                .add_enabled_ui(!pure, |ui| theme::tab_button(ui, None, name, selected))
                .inner
                .clicked()
            {
                bands = values;
                apply = true;
            }
        }
        graph(
            ui,
            body.with_min_y(row.bottom() + 26. + extra),
            &p,
            &mut l,
            &mut bands,
            pure,
        );
        if !pure && (apply || old != bands) {
            app.actions.push(Action::StudioBands(bands))
        }
        ui.add_space(25.);
        let stack = w < 920.;
        let both = block(ui, w, if stack { 243. } else { 115. });
        let (left, right) = if stack {
            (
                both.with_max_y(both.top() + 110.),
                both.with_min_y(both.top() + 126.),
            )
        } else {
            let x = both.right() - 420.;
            ui.painter().vline(x - 32., both.y_range(), sep);
            (both.with_max_x(x - 45.), both.with_min_x(x))
        };
        compare(ui, left, &p, &mut l, settings.engine, de);
        meter(ui, right, &p, &l, de);
        ui.add_space(18.);
        let next = block(ui, w, 34.);
        let mut more = area(ui, next, "advanced", false);
        if theme::soft_button(
            &mut more,
            &p,
            Some(Icon::Settings),
            "Rustifly Studio",
            false,
        )
        .clicked()
        {
            super::studio::open(ui.ctx(), 0)
        }
        ui.add_space(16.);
    });
    app.listening_lab = Some(l);
}

fn side_button(ui: &mut Ui, label: &str, chosen: bool) -> egui::Response {
    ui.add(
        fastframe_ui::Button::new(label)
            .selected(chosen)
            .size(fastframe_ui::Size::Small)
            .style(&crate::look::TEST_SIDE),
    )
}

fn compare(ui: &mut Ui, r: Rect, p: &Palette, l: &mut Lab, engine: Engine, de: bool) {
    ui.painter().text(
        r.left_top(),
        Align2::LEFT_TOP,
        if de {
            "Hörvergleich"
        } else {
            "Listening comparison"
        },
        theme::bold(18.),
        p.text,
    );
    let mut row = area(
        ui,
        r.with_min_y(r.top() + 39.).with_max_y(r.top() + 71.),
        "compare",
        false,
    );
    let blind = if l.blind.is_some() {
        if de { "X anhören" } else { "Play X" }
    } else if de {
        "Blindtest"
    } else {
        "Blind test"
    };
    let b = if engine.tune.on {
        "B · Tune".to_owned()
    } else {
        format!("B · {}", mode_name(engine.mode))
    };
    for (side, name) in [(Side::A, "A · Original"), (Side::B, &b), (Side::X, blind)] {
        let enabled = side != Side::X
            || l.ready() && !engine.pure() && l.clip.as_ref().is_some_and(|pair| pair.different);
        if row
            .add_enabled_ui(enabled, |ui| side_button(ui, name, side == l.side))
            .inner
            .clicked()
        {
            l.switch(side)
        }
    }
    let mut reply = area(ui, r.with_min_y(r.top() + 80.), "blind", false);
    if l.blind.is_some() {
        theme::text(
            &mut reply,
            if de { "Was ist X?" } else { "Which is X?" },
            theme::regular(13.),
            p.secondary,
        );
        for (name, b) in [("A", false), ("B", true)] {
            if theme::soft_button(&mut reply, p, None, name, false).clicked() {
                l.guess(b)
            }
        }
        if theme::tab_button(&mut reply, None, if de { "Beenden" } else { "End" }, false).clicked()
        {
            l.reset_blind()
        }
    } else {
        let msg = match (l.result, de) {
            (Some(true), true) => "Richtig. Noch eine Runde?",
            (Some(true), false) => "Correct. Another round?",
            (Some(false), true) => "Diesmal daneben. Noch eine Runde?",
            (Some(false), false) => "Incorrect. Try again?",
            (None, true) => "Umschalten an derselben Stelle. Der Effektivpegel ist angeglichen.",
            (None, false) => "Switch at the same position. Both sides are RMS matched.",
        };
        theme::text(&mut reply, msg, theme::regular(13.), p.secondary);
    }
}

fn meter(ui: &Ui, r: Rect, p: &Palette, l: &Lab, de: bool) {
    let painter = ui.painter();
    painter.text(
        r.left_top(),
        Align2::LEFT_TOP,
        if de {
            "Pegelabgleich"
        } else {
            "Level matching"
        },
        theme::bold(18.),
        p.text,
    );
    painter.text(
        r.left_top() + vec2(0., 35.),
        Align2::LEFT_TOP,
        if de {
            "RMS und Sample-Peak vor dem Lautstärkeregler"
        } else {
            "RMS and sample peak before the volume control"
        },
        theme::regular(13.),
        p.secondary,
    );
    if let Some(pair) = l.clip.as_ref() {
        let db = |v: f64| {
            let s = format!("{:.2} dBFS", 20. * v.log10());
            if de { s.replace('.', ",") } else { s }
        };
        for (i, (name, level)) in ["A", "B"].into_iter().zip(pair.levels).enumerate() {
            let y = r.top() + 68. + i as f32 * 31.;
            painter.text(
                pos2(r.left(), y),
                Align2::LEFT_CENTER,
                name,
                theme::bold(12.),
                p.text,
            );
            let line =
                Rect::from_min_max(pos2(r.left() + 31., y - 3.), pos2(r.right() - 183., y + 3.));
            painter.rect_filled(line, 3., p.text.gamma_multiply(0.075));
            let amount = (1. + level.rms.log10() as f32 / 3.).clamp(0., 1.);
            let t = crate::motion::glide(ui.ctx(), Id::unique(("level", i)), amount, 0.22);
            painter.rect_filled(
                line.with_max_x(line.left() + line.width() * t),
                3.,
                p.accent,
            );
            for (x, value) in [(r.right() - 91., level.rms), (r.right(), level.peak)] {
                painter.text(
                    pos2(x, y),
                    Align2::RIGHT_CENTER,
                    db(value),
                    theme::regular(12.),
                    p.secondary,
                );
            }
        }
    }
}

fn measurement(ui: &mut Ui, w: f32, p: &Palette, l: &mut Lab, de: bool) {
    ui.add_space(10.);
    let r = block(ui, w, if w < 670. { 187. } else { 144. });
    let mut col = ui.new_child(
        UiBuilder::new()
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    col.spacing_mut().item_spacing.y = 7.;
    let method = if de {
        "Beide Seiten werden nur abgesenkt, auf denselben RMS-Pegel mit mindestens 3 dB Sample-Reserve. Kein LUFS- oder True-Peak-Test. X ist zufällig A oder B. Das Testsignal enthält Rauschen, einen Bass-Sweep und Impulse. Bitte leise beginnen."
    } else {
        "Both sides are attenuated to equal RMS with at least 3 dB of sample headroom. This does not measure LUFS or true peak. X is randomly A or B. The test signal contains noise, a bass sweep and impulses. Start quietly."
    };
    col.add(
        egui::Label::new(
            egui::RichText::new(method)
                .font(theme::regular(13.))
                .color(p.secondary),
        )
        .wrap(),
    );
    if col
        .add_enabled_ui(!l.testing, |ui| {
            theme::soft_button(
                ui,
                p,
                Some(Icon::AudioLines),
                if de {
                    "25 Audiotests ausführen"
                } else {
                    "Run 25 audio tests"
                },
                false,
            )
        })
        .inner
        .clicked()
    {
        l.test();
    }
    if l.testing {
        col.spinner();
    } else if let Some(t) = l.report {
        let msg = if de {
            format!(
                "{}/25 gemessen · Max. EQ-Abweichung {:.4} dB · RMS-Differenz {:.6} dB · Sample-Peak {:.2} dBFS · Linear-Nulltest {:.2e}",
                t.count,
                t.deviation,
                t.mismatch,
                20. * t.peak.log10(),
                t.null
            )
        } else {
            format!(
                "{}/25 measured · Max EQ error {:.4} dB · RMS difference {:.6} dB · Sample peak {:.2} dBFS · Flat null {:.2e}",
                t.count,
                t.deviation,
                t.mismatch,
                20. * t.peak.log10(),
                t.null
            )
        };
        col.add(egui::Label::new(egui::RichText::new(msg).color(p.text)).wrap());
    }
}
fn graph(ui: &Ui, r: Rect, p: &Palette, l: &mut Lab, bands: &mut [f32; 10], pure: bool) {
    if !ui.is_rect_visible(r) {
        return;
    }
    let chart = r
        .with_min_x(r.left() + 44.)
        .with_max_x(r.right() - 13.)
        .with_max_y(r.bottom() - 30.);
    let paint = ui.painter();
    let x = |hz: f32| chart.left() + chart.width() * (hz / 20.).log10() / 3.;
    let range = if bands.iter().any(|b| b.abs() > 7.95) {
        12.
    } else {
        8.
    };
    let y = |db: f32| chart.center().y - chart.height() * 0.5 * db / range;
    let grid = p.text.gamma_multiply(0.10);
    for step in -2..=2 {
        let db = step * if range == 8. { 3 } else { 5 };
        let row = y(db as f32);
        paint.text(
            pos2(r.left(), row),
            Align2::LEFT_CENTER,
            if db > 0 {
                format!("+{db}")
            } else {
                db.to_string()
            },
            theme::regular(12.),
            p.secondary,
        );
        if db == 0 {
            paint.hline(chart.x_range(), row, Stroke::new(1., grid));
        } else {
            let mut start = chart.left();
            while start < chart.right() {
                paint.hline(start..=start + 3., row, Stroke::new(1., grid));
                start += 8.;
            }
        }
    }
    let mut hot = None;
    let mut visual = [0.; 10];
    for (i, hz) in BANDS.into_iter().enumerate() {
        let center = x(hz);
        paint.vline(
            center,
            chart.y_range(),
            Stroke::new(1., p.text.gamma_multiply(0.057)),
        );
        paint.text(
            pos2(center, r.bottom() - 9.),
            Align2::CENTER_CENTER,
            if hz >= 1000. {
                format!("{}k", hz / 1000.)
            } else {
                hz.to_string()
            },
            theme::regular(12.),
            p.secondary,
        );
        let id = Id::unique(("listening-band", i));
        let col = chart
            .with_min_x(center - chart.width() * 0.046)
            .with_max_x(center + chart.width() * 0.046);
        if !pure {
            let response = ui
                .interact(col, id, Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::ResizeVertical);
            if response.double_clicked() {
                bands[i] = 0.
            } else if response.is_pointer_button_down_on()
                && let Some(ptr) = response.interact_pointer_pos()
            {
                let db = (chart.center().y - ptr.y) * range * 2. / chart.height();
                bands[i] = (db * 2.).round().clamp(-24., 24.) / 2.;
            }
            if response.has_focus() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        id,
                        egui::EventFilter {
                            vertical_arrows: true,
                            ..Default::default()
                        },
                    )
                });
                let shift = ui.input_mut(|input| {
                    input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) as f32
                        - input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                            as f32
                });
                bands[i] = (bands[i] + shift * 0.5).clamp(-12., 12.);
            }
            if response.hovered() || response.dragged() || response.has_focus() {
                hot = Some(i)
            }
        }
        visual[i] = crate::motion::glide(
            ui.ctx(),
            id.with("pos"),
            bands[i],
            if hot == Some(i) { 0.046 } else { 0.20 },
        );
    }
    if l.playing()
        && l.blind.is_none()
        && !crate::motion::reduced(ui.ctx())
        && let Some(pair) = l.clip.as_ref()
    {
        let samples = &pair.samples[usize::from(l.side == Side::B)];
        let start = (l.time() * pair.rate as f32) as usize;
        let window: [f32; crate::sound::SPECTRUM_SAMPLES] = std::array::from_fn(|i| {
            let frame = (start + i * pair.rate as usize / 44100) % (samples.len() / 2);
            (samples[frame * 2] + samples[frame * 2 + 1]) * 0.5
        });
        let values = l.spectrum.step(&window, Instant::now());
        let dx = chart.width() / values.len() as f32;
        for (i, v) in values.iter().enumerate() {
            let x = chart.left() + dx * (i as f32 + 0.5);
            let top = chart.bottom() - chart.height() * (v * 1.35).clamp(0., 1.);
            paint.vline(
                x,
                top..=chart.bottom(),
                Stroke::new(dx * 0.43, p.accent.gamma_multiply(0.30)),
            );
        }
    }
    let accent = if pure { p.secondary } else { p.accent };
    let curve = l.response(visual);
    let mut mesh = egui::Mesh::default();
    let mut points = Vec::with_capacity(257);
    for i in 0..=256u32 {
        let t = i as f32 / 256.;

        let pt = pos2(
            chart.left() + chart.width() * t,
            y(curve[i as usize].clamp(-range, range)),
        );
        points.push(pt);
        mesh.colored_vertex(pt, accent.gamma_multiply(0.29));
        mesh.colored_vertex(pos2(pt.x, chart.bottom()), accent.gamma_multiply(0.015));
        if i > 0 {
            let j = 2 * i;
            mesh.add_triangle(j - 2, j - 1, j);
            mesh.add_triangle(j, j - 1, j + 1);
        }
    }
    paint.add(egui::Shape::mesh(mesh));
    paint.add(egui::Shape::line(points, Stroke::new(2.4, accent)));
    for (i, hz) in BANDS.into_iter().enumerate() {
        let pt = pos2(x(hz), y(visual[i].clamp(-range, range)));
        let t = crate::motion::glide(
            ui.ctx(),
            Id::unique(("eq-dot", i)),
            f32::from(hot == Some(i)),
            0.13,
        );
        if t > 0. {
            paint.circle_filled(pt, 14. * t, accent.gamma_multiply(0.18 * t));
        }
        paint.circle(pt, 6. + 2. * t, p.panel, Stroke::new(2.5, accent));
        if hot == Some(i) {
            let label = pos2(
                pt.x.clamp(r.left() + 38., r.right() - 38.),
                if pt.y < r.top() + 25. {
                    pt.y + 24.
                } else {
                    pt.y - 23.
                },
            );
            paint.rect_filled(Rect::from_center_size(label, vec2(71., 22.)), 6., p.panel);
            paint.text(
                label,
                Align2::CENTER_CENTER,
                format!("{:+.1} dB", bands[i]),
                theme::medium(12.),
                p.text,
            );
        }
    }
}

pub(super) fn footer(app: &mut App, ui: &mut Ui, r: Rect) {
    let Some(mut l) = app.listening_lab.take() else {
        return;
    };
    let p = app.palette;
    let de = app.locale == Locale::German;
    let c = r.center();
    let wide = r.width() > 660.;
    let cover = Rect::from_center_size(pos2(r.left() + 26., c.y), vec2(53., 53.));
    if wide {
        super::radio::dj_cover(app, ui, cover, 8.);
    }
    let left = r.left() + if wide { 65. } else { 0. };
    let paint = ui.painter().with_clip_rect(r.with_max_x(c.x - 87.));
    paint.text(
        pos2(left, c.y - 9.),
        Align2::LEFT_CENTER,
        source(&l, de),
        theme::bold(14.),
        p.text,
    );
    paint.text(
        pos2(left, c.y + 11.),
        Align2::LEFT_CENTER,
        if de {
            "Lokaler Hörtest"
        } else {
            "Local listening test"
        },
        theme::regular(12.),
        p.secondary,
    );
    let at = |dx: f32| Rect::from_center_size(c + vec2(dx, -8.), vec2(44., 44.));
    for (dx, side, label) in [(-48., Side::A, "A"), (48., Side::B, "B")] {
        let mut row = area(ui, at(dx), label, false);
        if side_button(&mut row, label, l.side == side).clicked() {
            l.switch(side)
        }
    }
    if play(&mut area(ui, at(0.), "player-test", false), &p, &l, de) {
        app.actions.push(Action::Listen)
    }
    let length = l.clip.as_ref().map_or(0., |pair| pair.seconds());
    let pos = l.time();
    let y = c.y + 32.;
    let rail = Rect::from_center_size(pos2(c.x, y), vec2(372f32.min(r.width() - 115.), 18.));
    ui.painter().text(
        rail.left_center() - vec2(14., 0.),
        Align2::RIGHT_CENTER,
        clock(pos),
        theme::regular(12.),
        p.secondary,
    );
    ui.painter().text(
        rail.right_center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        clock(length),
        theme::regular(12.),
        p.secondary,
    );
    if let SliderEvent::Dragging(v) | SliderEvent::Committed(v) = thin_slider_at(
        ui,
        &p,
        Id::unique("local-seek"),
        if de { "Position" } else { "Seek" },
        pos / length.max(0.001),
        rail,
        None,
    ) {
        l.seek(v * length);
    }
    let vol = Rect::from_center_size(pos2(r.right() - 43., c.y), vec2(86., 20.));
    let mut row = area(
        ui,
        Rect::from_center_size(vol.left_center() - vec2(20., 0.), vec2(32., 32.)),
        "mute",
        false,
    );
    let percent = if l.volume > 0. {
        ((l.volume * 100.).round() as u8).max(1)
    } else {
        0
    };
    if theme::icon_button(
        &mut row,
        theme::volume_icon(percent),
        18.,
        p.secondary,
        p.text,
        match (de, percent == 0) {
            (true, true) => "Stummschaltung aufheben",
            (true, false) => "Stummschalten",
            (false, true) => "Unmute",
            (false, false) => "Mute",
        },
    )
    .clicked()
    {
        l.set_volume(if l.volume > 0. { 0. } else { l.last_volume });
    }
    if let SliderEvent::Dragging(v) | SliderEvent::Committed(v) = thin_slider_at(
        ui,
        &p,
        Id::unique("local-volume"),
        if de { "Lautstärke" } else { "Volume" },
        l.volume,
        vol,
        Some(0.025),
    ) {
        l.set_volume(v)
    }
    app.listening_lab = Some(l);
}
