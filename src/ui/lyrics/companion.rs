use super::*;
use std::sync::atomic::Ordering::Relaxed;

pub(super) fn timing_offset(app: &App, uri: &str) -> i32 {
    let mut manual = i32::from(app.studio.lyric_offset(uri));
    if !app.studio.output_offsets.is_empty()
        && let Some(id) = output_id(app)
    {
        manual += i32::from(app.studio.output_offset(&id));
    }
    // Only the WASAPI bridge reports its real queue. Never guess Bluetooth,
    // a remote speaker's clock, or an unknown device's hardware latency.
    let queued = if app.targets_own_soloist() {
        app.tap.diagnostics.padding_ms.load(Relaxed).min(1000) as i32
    } else {
        0
    };
    manual - queued
}

pub(super) fn output_id(app: &App) -> Option<String> {
    match app.target() {
        crate::app::Target::Remote(id) if !app.targets_own_soloist() => id
            .filter(|s| !s.is_empty())
            .map(|id| format!("connect/{id}")),
        _ => app.audio_profile_id().map(|id| format!("audio/{id}")),
    }
}

pub(super) fn extra_line(app: &App, ui: &mut egui::Ui, now: &crate::app::NowPlaying) {
    let Some(extra) = app.studio.companion.iter().find(|c| c.uri == now.uri) else {
        return;
    };
    let size = (ui.available_width() / 31.).clamp(15., 29.);
    let at = now.position_ms;
    let next = extra
        .lines
        .partition_point(|l| l.at_ms.is_some_and(|t| t <= at));
    let until = extra.lines.get(next).and_then(|l| l.at_ms);
    if now.playing
        && let Some(t) = until
    {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(
                u64::from(t.saturating_sub(at)) + 1,
            ));
    }
    let Some(line) = extra.line(at) else { return };
    let p = app.palette;
    let font = theme::medium(if extra.kind == 3 { size * 0.88 } else { size });
    let color = if extra.kind == 2 {
        p.accent
    } else {
        p.secondary
    };
    if extra.kind >= 2
        && let Some(g) = sung_galley(
            ui.painter(),
            line,
            until,
            at,
            font.clone(),
            ui.available_width(),
            Filling {
                quiet: p.secondary,
                bright: p.accent,
            },
        )
    {
        ui.add(egui::Label::new(g));
        if now.playing
            && let Some(wait) = next_fill(line, until, at, crate::motion::reduced(ui.ctx()))
        {
            ui.ctx().request_repaint_after(wait.max(FILL_FRAME_BEHIND));
        }
    } else {
        ui.add(egui::Label::new(egui::RichText::new(&line.text).font(font).color(color)).wrap());
    }
}

pub(in crate::ui) fn companion_window(app: &mut App, ctx: &egui::Context) {
    let id = egui::ViewportId::from_hash_of("rustifly-lyrics-companion");
    let p = app.palette.skin.palette(true);
    let tint = app.now_playing_tint().unwrap_or(p.panel);
    ctx.show_viewport_immediate(
        id,
        egui::ViewportBuilder::default()
            .with_title("Rustifly Lyrics")
            .with_inner_size([840., 470.])
            .with_min_inner_size([320., 180.]),
        |ui, _| {
            if ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                app.studio_session.lyric_window = false;
                return;
            }
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .inner_margin(24)
                        .fill(p.panel.lerp_to_gamma(tint, 0.22)),
                )
                .show(ui, |ui| {
                    theme::apply_local(ui, &p);
                    let Some(mut now) = app.now_playing() else {
                        ui.label(gettext(app.locale, "Nothing playing"));
                        return;
                    };
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&now.title)
                                .font(theme::bold(19.))
                                .color(p.text),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(egui::RichText::new(&now.subtitle).color(p.secondary))
                            .truncate(),
                    );
                    let Some(text) = app.lyrics.get().and_then(Option::as_ref) else {
                        if matches!(app.lyrics, Loadable::Loading) {
                            widgets::loading_row(ui, &p, app.locale);
                        } else {
                            ui.label(gettext(app.locale, "No lyrics"));
                        }
                        return;
                    };
                    now.position_ms = now
                        .position_ms
                        .saturating_add_signed(timing_offset(app, &now.uri));
                    let active = text.active_line(now.position_ms);
                    let index = if text.synced {
                        active.unwrap_or(0)
                    } else {
                        (now.position_ms as usize * text.lines.len()
                            / now.duration_ms.max(1) as usize)
                            .min(text.lines.len().saturating_sub(1))
                    };
                    let size = (ui.available_width() / 19.)
                        .min(ui.available_height() / 5.)
                        .clamp(18., 72.);
                    ui.add_space((ui.available_height() * 0.10).max(0.));
                    if let Some(line) = text.lines.get(index) {
                        let font = theme::bold(size);
                        let until = text.lines.get(index + 1).and_then(|l| l.at_ms);
                        if let Some(g) = sung_galley(
                            ui.painter(),
                            line,
                            until,
                            now.position_ms,
                            font.clone(),
                            ui.available_width(),
                            Filling {
                                quiet: p.secondary,
                                bright: p.text,
                            },
                        ) {
                            ui.add(egui::Label::new(g));
                        } else {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&line.text).font(font).color(p.text),
                                )
                                .wrap(),
                            );
                        }
                        if now.playing && !ui.input(|i| i.viewport().minimized.unwrap_or(false)) {
                            let wait = next_fill(
                                line,
                                until,
                                now.position_ms,
                                crate::motion::reduced(ui.ctx()),
                            )
                            .map(|wait| wait.max(FILL_FRAME_BEHIND))
                            .into_iter()
                            .chain(until.map(|at| {
                                std::time::Duration::from_millis(
                                    u64::from(at.saturating_sub(now.position_ms)) + 1,
                                )
                            }))
                            .min();
                            if let Some(delay) = wait.or_else(|| {
                                (!text.synced).then(|| std::time::Duration::from_millis(250))
                            }) {
                                ctx.request_repaint_after_for(delay, egui::ViewportId::ROOT);
                            }
                        }
                    }
                    extra_line(app, ui, &now);
                    if let Some(next) = text.lines.get(index + 1) {
                        ui.add_space(12.);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&next.text)
                                    .font(theme::medium(size * 0.65))
                                    .color(p.secondary),
                            )
                            .wrap(),
                        );
                    }
                });
        },
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn second_voice_and_cached_word_boundaries_follow_exact_timestamps() {
        let line = crate::lyrics::parse_lrc("[00:01.00]alpha beta\n[00:02.00]gamma");
        let a = super::estimated_words(&line[0], Some(2000), 1050, false).unwrap();
        let b = super::estimated_words(&line[0], Some(2000), 1950, false).unwrap();
        assert!(std::sync::Arc::ptr_eq(&a, &b));
        assert!(super::estimated_words(&line[0], Some(2000), 2000, false).is_none());
        let track = crate::studio::Companion {
            uri: "test".into(),
            kind: 2,
            lines: line,
        };
        assert!(track.line(999).is_none());
        assert_eq!(track.line(1999).unwrap().text, "alpha beta");
        assert_eq!(track.line(2000).unwrap().text, "gamma");
    }
}
