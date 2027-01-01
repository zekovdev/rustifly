use super::*;
use std::sync::atomic::Ordering::Relaxed;

pub(in crate::ui) fn show(app: &App, ui: &mut Ui) {
    let p = app.palette;
    let t = label(app.locale == Locale::German);
    let diagnostics = &app.tap.diagnostics;
    let local = matches!(app.target(), crate::app::Target::Local);
    let solo = app.targets_own_soloist();
    let now = app.now_playing();
    let stream = now.as_ref().and_then(|n| app.soloist_stream(&n.uri));
    let rate = diagnostics.rate.load(Relaxed);
    let signal = if let Some(stream) = stream {
        let mut s = format!("{}  ·  {} kHz", stream.codec_name(), stream.khz());
        if let Some(bits) = stream.bit_depth() {
            s.push_str(&format!("  ·  {bits} bit"));
        }
        if stream.kbps() > 0 {
            s.push_str(&format!("  ·  {} kbps", stream.kbps()));
        }
        s
    } else if local && rate > 0 {
        format!("PCM  ·  {rate} Hz")
    } else {
        t("Format nicht gemeldet", "Format unavailable").to_owned()
    };
    let tint = app.now_playing_tint().unwrap_or(p.accent);
    egui::Frame::new()
        .inner_margin(14)
        .corner_radius(15)
        .fill(p.panel.lerp_to_gamma(tint, 0.12))
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 2.).max(0.));
            ui.horizontal_wrapped(|ui| {
                theme::icon(ui, theme::Icon::AudioLines, 18., p.accent);
                theme::text(ui, "Audio Inspector", theme::bold(17.), p.text);
            });
            ui.add(
                egui::Label::new(
                    egui::RichText::new(signal)
                        .font(theme::bold(20.))
                        .color(p.text),
                )
                .wrap(),
            );
            let device = now
                .as_ref()
                .and_then(|n| n.device_name.as_deref())
                .unwrap_or_else(|| t("Kein Gerätename", "Device unknown"));
            let route = if solo {
                "Soloist"
            } else if local {
                "Rustifly"
            } else {
                "Connect"
            };
            ui.label(egui::RichText::new(format!("{route}  ·  {device}")).color(p.secondary));
            if local || solo {
                let goal = if solo {
                    match app.settings.soloist_quality {
                        Some(5) => "Lossless",
                        Some(4) => t("Sehr hoch", "Very high"),
                        Some(3) => t("Hoch", "High"),
                        Some(2) => "Normal",
                        _ => t("Standard", "Default"),
                    }
                    .to_owned()
                } else {
                    format!("{} kbps", app.settings.native_format().0)
                };
                ui.label(format!("{}  ·  {goal}", t("Gewünscht", "Requested")));
                let mode = app.settings.audio_engine.mode;
                let profile = t("Klangprofil", "Sound profile");
                ui.label(format!("{profile}  ·  {mode:?}"));
                let eq = app.output_eq();
                let state = if app.comparing.is_some() {
                    "A/B"
                } else if eq.on && mode != crate::eq::engine::Mode::Pure {
                    t("An", "On")
                } else {
                    t("Aus", "Off")
                };
                ui.label(format!("EQ  ·  {state}"));
                let id = app.audio_profile_id();
                let name = id
                    .as_deref()
                    .and_then(|id| {
                        app.output_devices
                            .get()?
                            .iter()
                            .find(|d| d.id.as_str() == id)
                    })
                    .map(|d| d.name.as_str());
                ui.label(format!(
                    "{}  ·  {}",
                    t("Ausgabe", "Output"),
                    name.unwrap_or_else(|| t("Unbekannt", "Unknown"))
                ));
                if rate > 0 {
                    ui.label(format!(
                        "{}  ·  {rate} Hz",
                        t("Letzter DSP-Block", "Last DSP block")
                    ));
                }
                ui.label(t(
                    "Resampling · Nicht gemeldet",
                    "Resampling · Not reported",
                ));
            }
        });
    if theme::soft_button(
        ui,
        &p,
        None,
        t("Audio-Diagnose", "Audio diagnostics"),
        selection(ui, "diag") > 0,
    )
    .clicked()
    {
        let next = usize::from(selection(ui, "diag") == 0);
        select(ui, "diag", next);
    }
    if selection(ui, "diag") > 0 {
        for (name, counter) in [
            (
                t("Verarbeitete Blöcke", "Processed blocks"),
                &diagnostics.blocks,
            ),
            (
                t("Blöcke über Zeitbudget", "Blocks over budget"),
                &diagnostics.late,
            ),
            (
                t("Blöcke mit Pegelschutz", "Safety ceiling engaged (blocks)"),
                &diagnostics.hot,
            ),
            (
                t("Auffällige Blockübergänge", "Large boundary jumps"),
                &diagnostics.jumps,
            ),
            (
                t("Unterbrechungen der Aufnahme", "Capture gaps"),
                &diagnostics.gaps,
            ),
            (
                t("Leere Ausgabepuffer", "Output underruns"),
                &diagnostics.dry,
            ),
            (
                t("Unvollständige Ausgaben", "Short writes"),
                &diagnostics.overflow,
            ),
            (
                t("Ungültige Blöcke", "Invalid blocks"),
                &diagnostics.invalid,
            ),
        ] {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.monospace(counter.load(Relaxed).to_string());
                });
            });
        }
        let delay = diagnostics.padding_ms.load(Relaxed);
        if solo && delay > 0 {
            ui.label(format!("WASAPI  ·  {delay} ms"));
        }
    }
}

pub(super) fn companion_editor(app: &mut App, ui: &mut Ui) -> bool {
    let t = label(app.locale == Locale::German);
    let p = app.palette;
    let Some(now) = app.now_playing() else {
        return false;
    };
    let has = app.studio.companion.iter().any(|c| c.uri == now.uri);
    let mut dirty = false;
    ui.collapsing(t("Zweite Lyrics-Spur", "Second lyric track"), |ui| {
        let id = key().with(("lyrics-extra", &now.uri));
        let mut input = ui
            .data_mut(|d| d.remove_temp::<String>(id))
            .unwrap_or_default();
        let mut kind = selection(ui, "extra-kind");
        if let Some(i) = widgets::chips(
            ui,
            &p,
            &[
                (0, t("Übersetzung", "Translation")),
                (1, t("Umschrift", "Romanization")),
                (2, t("Duett", "Duet")),
                (3, "Backing"),
            ],
            kind,
        ) {
            kind = i;
            select(ui, "extra-kind", i);
        }
        let error_id = id.with("error");
        let mut error = ui.data_mut(|d| d.remove_temp::<String>(error_id));
        if ui
            .add(
                egui::TextEdit::multiline(&mut input)
                    .char_limit(16_384)
                    .desired_rows(3)
                    .desired_width(ui.available_width() - 16.)
                    .hint_text(t(
                        "LRC oder eine Zeile pro synchronisierter Lyrics-Zeile",
                        "LRC or one line per synced lyric line",
                    )),
            )
            .changed()
        {
            error = None;
        }
        ui.horizontal_wrapped(|ui| {
            if theme::pill_button(ui, &p, t("Übernehmen", "Apply"), false).clicked() {
                error = None;
                let reference = app
                    .lyrics
                    .get()
                    .and_then(Option::as_ref)
                    .filter(|_| app.lyrics_uri.as_deref() == Some(now.uri.as_str()));
                let lines = crate::lyrics::companion_lines(&input, reference);
                if lines.is_empty() || lines.len() > 800 {
                    error = Some(
                        t(
                            "Zeitmarken oder Zeilenzahl prüfen (1–800)",
                            "Check timestamps or line count (1–800)",
                        )
                        .to_owned(),
                    );
                } else if !has && app.studio.companion.len() >= 32 {
                    error = Some(t("32 Spuren gespeichert", "32 tracks stored").to_owned());
                } else {
                    app.studio.companion.retain(|c| c.uri != now.uri);
                    app.studio.companion.push(crate::studio::Companion {
                        uri: now.uri.clone(),
                        kind: kind as u8,
                        lines,
                    });
                    input.clear();
                    dirty = true;
                }
            }
            if has
                && theme::soft_button(ui, &p, None, t("Spur entfernen", "Remove track"), false)
                    .clicked()
            {
                app.studio.companion.retain(|c| c.uri != now.uri);
                error = None;
                dirty = true;
            }
        });
        if let Some(message) = error {
            ui.label(&message);
            ui.data_mut(|d| d.insert_temp(error_id, message));
        }
        ui.data_mut(|d| d.insert_temp(id, input));
    });
    dirty
}
