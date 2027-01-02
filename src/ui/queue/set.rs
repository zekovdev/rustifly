use super::*;
use crate::{
    i18n::Locale,
    set::{Edit, Mode, Source},
};

pub(super) fn info(app: &mut App, ui: &mut egui::Ui) {
    let p = app.palette;
    let de = app.locale == Locale::German;
    if let Some(now) = app.now_playing() {
        ui.add(
            egui::Label::new(
                egui::RichText::new(now.title)
                    .font(theme::bold(19.))
                    .color(p.text),
            )
            .wrap(),
        );
        ui.label(
            egui::RichText::new(crate::api::models::join_names(
                now.artists.iter().map(|a| a.name.as_str()),
            ))
            .color(p.secondary),
        );
        ui.label(egui::RichText::new(now.album_name).color(p.secondary));
        if now.is_episode && now.can_control && now.duration_ms > 0 {
            ui.horizontal_wrapped(|ui| {
                for (title, pos) in [
                    ("−15 s", now.position_ms.saturating_sub(15_000)),
                    (
                        "+15 s",
                        now.position_ms.saturating_add(15_000).min(now.duration_ms),
                    ),
                ] {
                    if theme::soft_button(ui, &p, None, title, false).clicked() {
                        app.actions.push(Action::Seek(pos));
                    }
                }
            });
        }
        if now.is_episode
            && let Some(description) = super::chapters::description(app, &now.uri)
        {
            let chapters = super::chapters::parse(description, now.duration_ms);
            if !chapters.is_empty() {
                ui.add_space(8.);
                theme::text(
                    ui,
                    if de { "Kapitel" } else { "Chapters" },
                    theme::semibold(14.),
                    p.secondary,
                );
                let current = chapters.partition_point(|(at, _)| *at <= now.position_ms);
                let mut seek = None;
                for (i, (at, title)) in chapters.into_iter().enumerate() {
                    let text = format!("{}   {title}", crate::util::format_duration_ms(at));
                    let active = i + 1 == current;
                    let label =
                        egui::RichText::new(text).color(if active { p.accent } else { p.text });
                    let row = egui::Button::selectable(active, label).wrap();
                    if ui.add_enabled(now.can_control, row).clicked() {
                        seek = Some(at);
                    }
                }
                if let Some(at) = seek {
                    app.actions.push(Action::Seek(at));
                }
            }
        }
        ui.add_space(10.);
    }
    if let Some(from) = app.playing_from() {
        if let Some(page) = from.page {
            if theme::link(ui, from.name, theme::semibold(14.), p.accent).clicked() {
                app.actions.push(Action::Open(page));
            }
        } else {
            ui.label(from.name);
        }
        ui.add_space(8.);
    }
    crate::ui::studio::inspector::show(app, ui);
    if let Some(q) = app.queue.get()
        && let Some(next) = q.queue.first()
        && q.currently_playing.as_ref().map(PlayableItem::uri) == app.current_track_uri().as_deref()
    {
        ui.add_space(12.);
        theme::text(
            ui,
            if de { "Danach" } else { "Up next" },
            theme::semibold(14.),
            p.secondary,
        );
        ui.label(next.name());
        ui.label(next.subtitle());
    }
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui) {
    let p = app.palette;
    let de = app.locale == Locale::German;
    let t = |de_text: &'static str, en: &'static str| if de { de_text } else { en };
    let d = &mut app.draft;
    let count = d.rows.len();
    let mut action = None;
    let mut button = |ui: &mut egui::Ui, icon, label, op| {
        if theme::icon_button(ui, icon, 17., p.secondary, p.text, label).clicked() {
            action = Some(op);
        }
    };
    ui.horizontal_wrapped(|ui| {
        theme::text(ui, "Rustifly DJ", theme::bold(18.), p.text);
        if d.can_undo() {
            button(ui, Icon::ArrowLeft, t("Rückgängig", "Undo"), Edit::Undo);
        }
        if count > 0 {
            button(ui, Icon::Trash, t("Set leeren", "Clear set"), Edit::Clear);
        }
        if app
            .queue
            .get()
            .is_some_and(|q| q.queue.iter().any(|i| matches!(i, PlayableItem::Track(_))))
        {
            button(
                ui,
                Icon::ListEnd,
                t(
                    "Songs aus Warteschlange übernehmen",
                    "Append songs from queue",
                ),
                Edit::Import,
            );
        }
    });
    if let Some(mode) = widgets::wrapped_chips(
        ui,
        &p,
        &[
            (Mode::Familiar, t("Vertraut", "Familiar")),
            (Mode::Balanced, "Mix"),
            (Mode::Discover, t("Entdecken", "Discover")),
        ],
        d.mode,
    ) {
        d.mode = mode;
    }
    ui.add_space(4.);
    ui.horizontal_wrapped(|ui| {
        if theme::soft_button(ui, &p, Some(Icon::Shuffle), t("DJ-Mix", "DJ mix"), false)
            .on_hover_text(t(
                "Freie Plätze neu besetzen und auf 30 Songs auffüllen",
                "Reroll unlocked slots and fill to 30 songs",
            ))
            .clicked()
        {
            app.actions.push(Action::EditSet(Edit::Fill));
        }
        if count > 0
            && theme::soft_button(
                ui,
                &p,
                Some(Icon::PlayFilled),
                t("Starten", "Play set"),
                true,
            )
            .clicked()
        {
            app.actions.push(Action::EditSet(Edit::Play));
        }
    });
    if count == 0 {
        ui.add_space(12.);
        ui.label(t(
            "Füge Songs per Rechtsklick oder über Strg+K hinzu. Oder lass den DJ starten.",
            "Add songs with a right-click or Ctrl+K, or let the DJ start.",
        ));
    } else {
        let minutes = d
            .rows
            .iter()
            .map(|r| u64::from(r.track.duration_ms))
            .sum::<u64>()
            / 60000;
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut d.name)
                    .hint_text("Rustifly DJ")
                    .char_limit(100)
                    .desired_width((ui.available_width() - 44.).max(40.)),
            );
            button(
                ui,
                Icon::ListMusic,
                t("Als private Playlist speichern", "Save as private playlist"),
                Edit::Save,
            );
        });
        ui.add_space(6.);
        theme::text(
            ui,
            format!("{count} Songs   ·   {minutes} min"),
            theme::semibold(13.),
            p.secondary,
        );
    }
    if let Some((actual, wanted)) = d.feedback
        && (actual < wanted || actual == 0)
    {
        ui.label(if de {
            format!("{actual} von {wanted} Plätzen neu besetzt.")
        } else {
            format!("{actual} of {wanted} slots filled.")
        });
    }
    let selected = d.rows.iter().filter(|r| r.selected).count();
    if selected > 0 {
        ui.horizontal_wrapped(|ui| {
            theme::text(ui, selected.to_string(), theme::bold(14.), p.accent);
            button(ui, Icon::ChevronUp, t("Nach oben", "Move up"), Edit::Up);
            button(
                ui,
                Icon::ChevronDown,
                t("Nach unten", "Move down"),
                Edit::Down,
            );
            let pin = d.rows.iter().any(|r| r.selected && !r.pinned);
            button(
                ui,
                if pin { Icon::Pin } else { Icon::PinOff },
                if pin {
                    t("Fixieren", "Pin")
                } else {
                    t("Lösen", "Unpin")
                },
                Edit::Pin,
            );
            if d.rows.iter().any(|r| r.selected && !r.pinned) {
                button(
                    ui,
                    Icon::Refresh,
                    t("Auswahl ersetzen", "Replace selection"),
                    Edit::Replace,
                );
            }
            button(ui, Icon::Minus, t("Entfernen", "Remove"), Edit::Remove);
            if theme::icon_button(
                ui,
                Icon::X,
                16.,
                p.secondary,
                p.text,
                t("Auswahl aufheben", "Deselect"),
            )
            .clicked()
            {
                for row in &mut d.rows {
                    row.selected = false;
                }
            }
        });
    }
    if selected > 0 {
        crate::theme::disclosure(ui, t("DJ-Ausschlüsse", "DJ exclusions"), |ui| {
            if theme::choice(
                ui,
                false,
                t("Nur aus diesem Set ausblenden", "Hide from this set"),
            )
            .clicked()
            {
                action = Some(Edit::Hide);
            }
            if theme::choice(ui, false, t("Heute auslassen", "Skip today")).clicked() {
                app.session_dirty = true;
                app.dj_profile.check_day();
                for s in d.rows.iter().filter(|s| s.selected) {
                    app.dj_profile
                        .today
                        .insert(s.track.uri.clone(), s.track.name.clone());
                }
            }
            if theme::choice(ui, false, t("Nie im DJ", "Never in DJ")).clicked() {
                app.session_dirty = true;
                for s in d.rows.iter().filter(|s| s.selected) {
                    app.dj_profile
                        .banned
                        .insert(s.track.uri.clone(), s.track.name.clone());
                }
            }
            for s in d.rows.iter().filter(|s| s.selected) {
                for a in &s.track.artists {
                    let key = a.id.as_ref().unwrap_or(&a.name);
                    if !app.dj_profile.blocked_artists.contains_key(key)
                        && theme::choice(
                            ui,
                            false,
                            format!("{} · {}", t("Künstler sperren", "Block artist"), a.name),
                        )
                        .clicked()
                    {
                        app.session_dirty = true;
                        app.dj_profile
                            .blocked_artists
                            .insert(key.clone(), a.name.clone());
                    }
                }
            }
        });
    }
    if let Some(edit) = action {
        app.actions.push(Action::EditSet(edit));
    }
    if selected > 0 || !app.draft.batch.targets.is_empty() {
        crate::theme::disclosure(ui, t("Mehrere Playlists", "Multiple playlists"), |ui| {
            multi_add(app, ui)
        });
    }
    let px = app.art_px(36.);
    let d = &mut app.draft;
    ui.add_space(6.);
    for (i, row) in d.rows.iter_mut().enumerate() {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.), egui::Sense::click());
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let hit = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let fade = ui
            .ctx()
            .animate_bool(hit.id, hit.hovered() || row.selected || hit.has_focus());
        if hit.clicked() {
            row.selected = !row.selected;
        }
        let track = &row.track;
        let ink = if row.selected { p.accent } else { p.text };
        ui.painter()
            .rect_filled(rect, 9., ink.gamma_multiply(fade * 0.10));
        let cover = egui::Rect::from_min_size(rect.min + egui::vec2(5., 6.), egui::vec2(36., 36.));
        widgets::paint_cover(
            ui,
            &p,
            track.image(px),
            cover,
            7.,
            Icon::Music,
            Some(app.backend.art()),
        );
        let start = rect.left() + 51.;
        let painter =
            ui.painter()
                .with_clip_rect(ui.clip_rect().intersect(egui::Rect::from_min_max(
                    egui::pos2(start, rect.top()),
                    rect.max - egui::vec2(29., 0.),
                )));
        for (dy, name, font, color) in [
            (6., track.name.as_str(), theme::semibold(14.), ink),
            (
                25.,
                track.artist_names().as_str(),
                theme::regular(13.),
                p.secondary,
            ),
        ] {
            painter.text(
                egui::pos2(start, rect.top() + dy),
                egui::Align2::LEFT_TOP,
                name,
                font,
                color,
            );
        }
        hit.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, row.selected, &track.name)
        });
        theme::focus_ring(ui, &hit);
        if row.selected || row.pinned {
            theme::paint_icon(
                ui,
                if row.pinned { Icon::Pin } else { Icon::Check },
                egui::Rect::from_center_size(
                    rect.right_center() - egui::vec2(16., 0.),
                    egui::Vec2::splat(18.),
                ),
                16.,
                p.accent,
            );
        } else {
            ui.painter().text(
                rect.right_center() - egui::vec2(9., 0.),
                egui::Align2::RIGHT_CENTER,
                (i + 1).to_string(),
                theme::semibold(13.),
                p.secondary,
            );
        }
        let reason = match row.source {
            Source::Manual => t("Selbst hinzugefügt", "Added by you"),
            Source::Queue => t("Aus der Warteschlange", "From your queue"),
            Source::Liked => t("Deine Lieblingssongs", "Your liked songs"),
            Source::Top => t("Deine Top-Songs", "Your top songs"),
            Source::Radio => t("Aus deinen Radios", "From your stations"),
            Source::Suggested => t("Aus deinen Empfehlungen", "From your recommendations"),
        };
        hit.on_hover_text(format!("{} · {reason}", track.name));
    }
}

fn multi_add(app: &mut App, ui: &mut egui::Ui) {
    use crate::set::Status;
    let de = app.locale == Locale::German;
    let t = |a: &'static str, b: &'static str| if de { a } else { b };
    let p = app.palette;
    if app.draft.batch.targets.is_empty() {
        let lists = app.editable_playlists();
        let b = &mut app.draft.batch;
        if lists.is_empty() {
            ui.label(t("Keine bearbeitbaren Playlists", "No editable playlists"));
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("set-lists")
            .max_height(145.)
            .show_rows(ui, 25., lists.len(), |ui, range| {
                for index in range {
                    let (id, name) = &lists[index];
                    let mut checked = b.choices.contains(id);
                    ui.push_id(id, |ui| {
                        let suffix = &id[id.char_indices().rev().nth(4).map_or(0, |(i, _)| i)..];
                        if ui
                            .checkbox(&mut checked, format!("{name} · {suffix}"))
                            .on_hover_text(id)
                            .changed()
                        {
                            if checked {
                                b.choices.insert(id.clone());
                            } else {
                                b.choices.remove(id);
                            }
                        }
                    });
                }
            });
        if !b.choices.is_empty()
            && theme::soft_button(ui, &p, None, t("Vorschau", "Preview"), false).clicked()
        {
            app.actions.push(Action::EditSet(Edit::Preview));
        }
        return;
    }
    let b = &mut app.draft.batch;
    let n = b.tracks.len();
    let busy = b.busy();
    let mut pending = 0;
    crate::theme::disclosure(
        ui,
        format!("{n} {}", t("verschiedene Songs", "distinct songs")),
        |ui| {
            for track in &b.tracks {
                ui.label(&track.name);
            }
        },
    );
    for target in &b.targets {
        ui.push_id(&target.id, |ui| {
            let id = &target.id;
            let suffix = &id[id.char_indices().rev().nth(4).map_or(0, |(i, _)| i)..];
            ui.label(egui::RichText::new(format!("{} · {suffix}", target.name)).strong())
                .on_hover_text(id);
            match &target.status {
                Status::Pending | Status::Checking => {
                    ui.label(t("Prüfung läuft…", "Checking…"));
                }
                Status::Ready(dups) => {
                    let count = b
                        .tracks
                        .iter()
                        .filter(|track| !dups.contains(&track.uri))
                        .count();
                    pending += count;
                    let label = format!(
                        "+{count} · {} {}",
                        n - count,
                        t("vorhanden", "already in playlist")
                    );
                    if count == n {
                        ui.label(label);
                    } else {
                        crate::theme::disclosure(ui, label, |ui| {
                            for track in b.tracks.iter().filter(|track| dups.contains(&track.uri)) {
                                ui.label(&track.name);
                            }
                        });
                    }
                }
                Status::Writing(count) => {
                    ui.label(format!("+{count} …"));
                }
                Status::Done(count) => {
                    ui.label(format!("+{count} · {}", t("Gespeichert", "Saved")));
                }
                Status::Failed => {
                    ui.label(t("Fehlgeschlagen", "Failed"));
                    if !busy
                        && theme::choice(ui, false, t("Erneut prüfen", "Check again")).clicked()
                    {
                        app.actions
                            .push(Action::EditSet(Edit::Retry(target.id.clone())));
                    }
                }
            }
        });
    }
    if !busy {
        if pending > 0
            && theme::soft_button(
                ui,
                &p,
                None,
                &format!("{} · +{pending}", t("Fehlende hinzufügen", "Add missing")),
                true,
            )
            .clicked()
        {
            app.actions.push(Action::EditSet(Edit::Apply));
        }
        if theme::choice(ui, false, t("Vorschau schließen", "Close preview")).clicked() {
            *b = Default::default();
        }
    }
}
