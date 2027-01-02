use super::*;
use std::sync::atomic::Ordering::Relaxed;

/// The name of the output playing, where it is known.
fn output_name(app: &App) -> Option<String> {
    let id = app.audio_profile_id()?;
    let devices = app.output_devices.get()?;
    let device = devices.iter().find(|device| device.id.as_str() == id)?;
    Some(device.name.clone())
}

/// Says when another program's sound comes after Rustifly's, and where to
/// change that. Nothing for a real device.
pub(in crate::ui) fn route_hint(app: &App, ui: &mut egui::Ui) {
    if !output_name(app).is_some_and(|name| virtual_output(&name)) {
        return;
    }
    let p = app.palette;
    let german = app.locale == crate::i18n::Locale::German;
    let t = |de, en| if german { de } else { en };
    ui.add_space(6.);
    ui.add(
        egui::Label::new(
            egui::RichText::new(t(
                "Diese Ausgabe ist ein Programm, kein Kopfhörer. Dessen Equalizer kommt zum Klang von Rustifly dazu. Für den direkten Weg im Lautstärkemixer bei Soloist deine Kopfhörer wählen.",
                "This output is a program, not your headphones. Its equalizer is added to the sound of Rustifly. For the direct path, choose your headphones for Soloist in the volume mixer.",
            ))
            .font(theme::regular(13.))
            .color(p.secondary),
        )
        .wrap(),
    );
    #[cfg(windows)]
    if theme::soft_button(
        ui,
        &p,
        None,
        t("Lautstärkemixer öffnen", "Open volume mixer"),
        false,
    )
    .clicked()
    {
        std::thread::spawn(|| {
            if let Err(error) = crate::opener::open("ms-settings:apps-volume") {
                log::warn!("unable to open the volume mixer: {error}");
            }
        });
    }
}

/// Whether an output is a program that passes the sound on, by the name its
/// maker gives it. Such a program can change the sound after Rustifly.
fn virtual_output(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "sonar",
        "vb-audio",
        "vb-cable",
        "cable input",
        "voicemeeter",
        "wave link",
        "nahimic",
        "virtual",
    ]
    .iter()
    .any(|known| name.contains(known))
}

/// How Windows brings the song's sample rate to the output's, when both are known.
fn conversion(source: u32, output: u64) -> Option<String> {
    if source == 0 || output == 0 {
        return None;
    }
    let khz = |hz: f64| (hz / 100.).round() / 10.;
    let to = khz(output as f64);
    Some(if u64::from(source) == output {
        format!("{to} kHz")
    } else {
        format!("{} → {to} kHz", khz(f64::from(source)))
    })
}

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
                if app.settings.audio_engine.tune.on {
                    ui.label(format!("{profile}  ·  {}", crate::ui::tune::TITLE));
                } else {
                    ui.label(format!("{profile}  ·  {mode:?}"));
                }
                let eq = app.output_eq();
                let state = if app.comparing.is_some() {
                    "A/B"
                } else if eq.on && !eq.engine.pure() {
                    t("An", "On")
                } else {
                    t("Aus", "Off")
                };
                ui.label(format!("EQ  ·  {state}"));
                let name = output_name(app);
                ui.label(format!(
                    "{}  ·  {}",
                    t("Ausgabe", "Output"),
                    name.as_deref().unwrap_or_else(|| t("Unbekannt", "Unknown"))
                ));
                if rate > 0 {
                    ui.label(format!(
                        "{}  ·  {rate} Hz",
                        t("Letzter DSP-Block", "Last DSP block")
                    ));
                }
                let converted = stream
                    .filter(|_| solo)
                    .and_then(|stream| conversion(stream.sample_rate, rate));
                ui.label(format!(
                    "{}  ·  {}",
                    t("Abtastrate", "Sample rate"),
                    converted
                        .as_deref()
                        .unwrap_or_else(|| t("Nicht gemeldet", "Not reported"))
                ));
                if solo && app.settings.audio_engine.pure() {
                    ui.label(format!(
                        "{}  ·  {}",
                        t("Windows-Effekte", "Windows effects"),
                        if diagnostics.raw.load(Relaxed) {
                            t("Umgangen", "Bypassed")
                        } else {
                            t("Gerät entscheidet", "Up to the device")
                        }
                    ));
                }
                if solo {
                    route_hint(app, ui);
                }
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
    crate::theme::disclosure(ui, t("Zweite Lyrics-Spur", "Second lyric track"), |ui| {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_that_pass_sound_on_are_told_from_headphones() {
        for name in [
            "SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)",
            "CABLE Input (VB-Audio Virtual Cable)",
            "Voicemeeter Input",
        ] {
            assert!(virtual_output(name), "{name}");
        }
        for name in [
            "Headphones (High Definition Audio Device)",
            "Lautsprecher (Realtek(R) Audio)",
            "SteelSeries Arctis 7",
        ] {
            assert!(!virtual_output(name), "{name}");
        }
    }

    #[test]
    fn sample_rates_are_shown_as_they_are() {
        assert_eq!(conversion(44_100, 96_000).unwrap(), "44.1 → 96 kHz");
        assert_eq!(conversion(44_100, 44_100).unwrap(), "44.1 kHz");
        assert_eq!(conversion(0, 96_000), None);
        assert_eq!(conversion(44_100, 0), None);
    }
}
