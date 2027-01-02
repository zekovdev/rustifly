//! A radio page: Spotify's mix for a song, playlist, album, or artist, laid
//! out as a playlist, with the songs it shows being the songs it plays.

use std::sync::Arc;

use crate::api::models::{PlayableItem, Track};
use crate::app::App;
use crate::backend::LocalPlayback;
use crate::i18n::{Locale, gettext};
use crate::model::{Loadable, Page, RowContext};
use crate::theme::Icon;
use crate::util;

use super::collection::{
    Actions, Hero, HeroArt, Table, actions_row, hero, hero_images, remember_table_items,
    songs_and_duration, table, table_items_hit,
};
use super::widgets;

pub fn radio(app: &mut App, ui: &mut egui::Ui, seed: &str) {
    let key = Page::Radio(seed.to_string());
    let dj = seed == crate::mix::SEED;
    // The DJ's context is known once its set is.
    let station = if dj {
        app.dj_station().unwrap_or_default()
    } else if let Some(station) = util::station_uri(seed) {
        station
    } else {
        return;
    };
    if !app.radio_pages.contains_key(seed) {
        app.ensure_loaded(key.clone());
    }
    let Some(page) = app.radio_pages.get(seed) else {
        return;
    };
    let locale = app.locale;
    let name = app
        .radio_name(seed)
        .or_else(|| page.name.clone())
        .unwrap_or_else(|| gettext(locale, "Radio").into_owned());
    let mut images = app.radio_images(seed);
    if images.is_empty() && !dj {
        images.clone_from(&page.images);
    }
    let generation = page.generation;
    let refreshing = page.refreshing;
    let state = match &page.songs {
        Loadable::Loaded(songs) => Ok(Some((
            songs.len(),
            songs
                .iter()
                .map(|song| song.duration_ms as u64)
                .sum::<u64>(),
            featuring(locale, songs),
        ))),
        Loadable::Failed(error) => Err(error.clone()),
        Loadable::Loading | Loadable::NotLoaded => Ok(None),
    };
    let seed_page = match util::uri_kind(seed) {
        Some("track") => None,
        _ => Page::from_uri(seed),
    };

    let mut byline = Vec::new();
    if let Some(seed_page) = seed_page {
        byline.push((based_on(locale, seed).into_owned(), Some(seed_page)));
    }
    let mut description = None;
    if let Ok(Some((count, duration, artists))) = &state {
        byline.push((
            songs_and_duration(locale, u32::try_from(*count).unwrap_or(u32::MAX), *duration),
            None,
        ));
        description.clone_from(artists);
    }
    let compact_dj = dj && ui.available_width() < 600.0;
    if compact_dj {
        description = None;
    }
    hero(
        app,
        ui,
        Hero {
            images: hero_images(&images, None, false, HeroArt::of(app)),
            album_uri: None,
            liked: false,
            dj,
            kind: if compact_dj {
                gettext(locale, "Radio")
            } else if dj {
                dj_line(locale)
            } else {
                gettext(locale, "Radio")
            },
            title: &name,
            description,
            byline,
            byline_tooltip: None,
            avatar: None,
            round: false,
        },
    );

    match state {
        Ok(Some(_)) => {}
        Ok(None) => {
            ui.add_enabled_ui(false, |ui| {
                actions_row(
                    app,
                    ui,
                    radio_actions(seed, &station, &name, None, false),
                    None,
                )
            });
            if matches!(
                app.local_playback,
                LocalPlayback::Unavailable | LocalPlayback::Failed(_)
            ) {
                widgets::error_row(
                    ui,
                    app,
                    &gettext(
                        locale,
                        "Radio comes from playback on this computer. Turn it on in Settings.",
                    ),
                    None,
                );
            } else {
                widgets::skeleton_rows(ui, &app.palette, app.locale, 8);
            }
            return;
        }
        Err(error) => {
            ui.add_enabled_ui(false, |ui| {
                actions_row(
                    app,
                    ui,
                    radio_actions(seed, &station, &name, None, false),
                    None,
                )
            });
            widgets::error_row(ui, app, &error, Some(key));
            return;
        }
    }
    let names = app.user_names_revision;
    let items = match table_items_hit(app, &key, generation, generation, names) {
        Some(items) => items,
        None => {
            let rows = app
                .radio_pages
                .get(seed)
                .and_then(|page| page.songs.get())
                .into_iter()
                .flatten()
                .map(|track| (PlayableItem::Track(track.clone()), None, None))
                .collect();
            remember_table_items(app, key.clone(), generation, generation, names, rows)
        }
    };
    // Keep only the current page's queue. Weak identity also invalidates
    // it after a sign-out, even if the generation number is reused.
    type Uris = (std::sync::Weak<Vec<crate::model::TableItem>>, Arc<[String]>);
    let id = egui::Id::unique("radio-uris");
    let source = Arc::downgrade(&items);
    let uris = match ui.data(|d| d.get_temp::<Uris>(id)) {
        Some((cached, uris)) if cached.ptr_eq(&source) => uris,
        _ => {
            let uris: Arc<[String]> = items
                .iter()
                .map(|(item, _, _)| item.uri().to_string())
                .collect();
            ui.data_mut(|d| d.insert_temp(id, (source, Arc::clone(&uris))));
            uris
        }
    };
    actions_row(
        app,
        ui,
        radio_actions(seed, &station, &name, Some(Arc::clone(&uris)), !refreshing),
        None,
    );
    if dj {
        use crate::mix::Direction;
        let mix_details = || {
            let new = uris
                .iter()
                .filter(|uri| !app.studio.songs.contains_key(uri.as_str()))
                .count();
            let discovery = app.dj_profile.discovery;
            let de = locale == crate::i18n::Locale::German;
            let mut reason = if de {
                format!(
                    "{new} von {} ohne lokalen Verlauf · Entdeckungen {discovery} %",
                    uris.len()
                )
            } else {
                format!(
                    "{new} of {} outside local history · Discovery {discovery}%",
                    uris.len()
                )
            };
            if uris.len() < 60 {
                reason.push_str(if de {
                    " · Begrenzte Auswahl"
                } else {
                    " · Limited selection"
                });
            }
            reason
        };
        ui.add_enabled_ui(!refreshing && !app.dj_mixing(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                let tuning = egui::Id::unique("dj-tuning");
                let open = ui.data(|d| d.get_temp::<bool>(tuning)).unwrap_or(true);
                if crate::theme::soft_button(
                    ui,
                    &app.palette,
                    Some(Icon::Settings),
                    &if locale == crate::i18n::Locale::German {
                        "Mix-Einstellungen".into()
                    } else {
                        gettext(locale, "Mix settings")
                    },
                    open,
                )
                .on_hover_ui(|ui| {
                    if !refreshing && !uris.is_empty() {
                        ui.label(mix_details());
                    }
                })
                .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(tuning, !open));
                }
                if crate::theme::soft_button(
                    ui,
                    &app.palette,
                    Some(Icon::ListMusic),
                    &gettext(locale, "Save mix"),
                    false,
                )
                .clicked()
                {
                    app.actions
                        .push(crate::model::Action::SaveRadio(seed.to_owned()));
                }
                if !open {
                    for (direction, icon, label) in [
                        (
                            Direction::Similar,
                            Icon::AudioLines,
                            gettext(locale, "More like this"),
                        ),
                        (
                            Direction::Surprise,
                            Icon::Dice,
                            gettext(locale, "Surprise me"),
                        ),
                        (
                            Direction::Switch,
                            Icon::Radio,
                            gettext(locale, "Different vibe"),
                        ),
                    ] {
                        if crate::theme::soft_button(
                            ui,
                            &app.palette,
                            Some(icon),
                            &label,
                            app.dj_direction == direction,
                        )
                        .clicked()
                        {
                            app.actions.push(crate::model::Action::SteerDj(direction));
                        }
                    }
                }
                if refreshing {
                    crate::theme::spinner(ui, 18.0, app.palette.accent);
                }
            });
        });
        if ui
            .data(|d| d.get_temp::<bool>(egui::Id::unique("dj-tuning")))
            .unwrap_or(true)
        {
            tuning(app, ui, refreshing || app.dj_mixing());
        }
        ui.add_space(12.0);
    }
    table(
        app,
        ui,
        Table {
            items: &items,
            row_offset: 0,
            pagination: None,
            context: RowContext::View {
                uris,
                context_uri: station,
                editable_playlist: None,
            },
            editable_playlist_name: None,
            show_album: true,
            show_cover: true,
            show_added: false,
            show_added_by: false,
            show_plays: false,
            page: key,
            loading: false,
            error: None,
            can_load_more: false,
            filter: "",
            items_revision: generation,
            plays_shown_rows: false,
        },
    );
}

fn tuning(app: &mut App, ui: &mut egui::Ui, busy: bool) {
    use crate::{mix::Mood, theme};
    let p = app.palette;
    let locale = app.locale;
    ui.add_space(10.0);
    let mut dirty = false;
    let profile = &mut app.dj_profile;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 9.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (mood, label) in [
                (
                    Mood::Auto,
                    crate::i18n::pgettext(locale, "language", "Automatic"),
                ),
                (Mood::Chill, gettext(locale, "Chill")),
                (Mood::Party, gettext(locale, "Party")),
                (Mood::Drive, gettext(locale, "Night drive")),
                (Mood::Focus, gettext(locale, "Focus")),
                (Mood::Gaming, "Gaming".into()),
                (Mood::Training, "Workout".into()),
                (Mood::Wild, gettext(locale, "Surprise me")),
            ] {
                if theme::soft_button(ui, &p, None, &label, profile.mood == mood).clicked() {
                    profile.mood = mood;
                    dirty = true;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let name = if locale == crate::i18n::Locale::German {
                "Entdeckungen".into()
            } else {
                gettext(locale, "Discovery")
            };
            theme::text(ui, &*name, theme::medium(14.0), p.text);
            ui.spacing_mut().slider_width = (ui.available_width() - 66.0).clamp(96.0, 230.0);
            let slider =
                ui.add(egui::Slider::new(&mut profile.discovery, 0..=100).show_value(false));
            slider.widget_info(|| {
                egui::WidgetInfo::slider(ui.is_enabled(), profile.discovery.into(), name.as_ref())
            });
            dirty |= slider.changed();
            theme::text(
                ui,
                format!("{} %", profile.discovery),
                theme::medium(14.0),
                p.text,
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for (on, label) in [
                (
                    &mut profile.deep,
                    if locale == crate::i18n::Locale::German {
                        "Tiefer suchen".into()
                    } else {
                        gettext(locale, "Deep discovery")
                    },
                ),
                (&mut profile.continuous, gettext(locale, "Endless DJ")),
            ] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    dirty |= widgets::switch(ui, &p, &label, on).changed();
                    theme::text(ui, &*label, theme::medium(13.0), p.secondary);
                });
            }
            ui.add_enabled_ui(!busy, |ui| {
                if theme::pill_button(
                    ui,
                    &p,
                    &if locale == crate::i18n::Locale::German {
                        "Neuer Mix".into()
                    } else {
                        gettext(locale, "Start new mix")
                    },
                    true,
                )
                .clicked()
                {
                    app.actions
                        .push(crate::model::Action::SteerDj(crate::mix::Direction::Auto));
                }
            });
        });
    });
    if theme::pill_button(ui, &p, "DJ Studio", false).clicked() {
        super::studio::open(ui.ctx(), 1);
    }
    if dirty {
        app.note_session_change();
    }
}
fn radio_actions<'a>(
    seed: &str,
    station: &str,
    name: &'a str,
    view: Option<Arc<[String]>>,
    loaded: bool,
) -> Actions<'a> {
    Actions {
        play_uri: Some(station.to_string()),
        view,
        saved: None,
        saved_icons: (Icon::CirclePlus, Icon::CircleCheck),
        saved_tooltips: Default::default(),
        owned_playlist: None,
        reload: Some((Page::Radio(seed.to_string()), !loaded)),
        name,
        save_radio: Some(seed.to_string()),
        plays_shown_rows: false,
    }
}

/// What the DJ does, in a line.
pub(super) fn dj_line(locale: Locale) -> std::borrow::Cow<'static, str> {
    if locale == crate::i18n::Locale::German {
        return "Jedes Mal ein neuer Mix, abgestimmt auf deinen Geschmack.".into();
    }
    gettext(
        locale,
        "A fresh mix every time: new songs that fit your taste",
    )
}

/// Resume from the last visible angle after blur, scrolling offscreen or a
/// delayed frame. Time spent asleep must not become a visible catch-up step.
fn next_angle(angle: f64, elapsed: f64, moving: bool) -> f64 {
    if moving && (0.0..0.12).contains(&elapsed) {
        angle + elapsed.min(1.0 / 24.0) * 0.73
    } else {
        angle
    }
}

/// Refracted bands inside a sphere. The compact library version gets a
/// coarser mesh. Both use the same timeline and signal from the audio tap.
pub(super) fn dj_cover(app: &App, ui: &egui::Ui, rect: egui::Rect, radius: f32) {
    use crate::mix::Direction;
    use egui::{Color32 as C, vec2};
    if !ui.is_rect_visible(rect) {
        return;
    }
    let ctx = ui.ctx();
    let painter = ui.painter();
    let small = rect.width() < 90.0;
    let playing = app.dj_playing_here() && app.now_playing().is_some_and(|n| n.playing);
    let resting = super::pulse::at_rest(ctx);
    let active = !app.motion.reduced()
        && app.motion_fps().is_some()
        && ui.input(|i| i.focused)
        && (app.dj_mixing()
            || ui.rect_contains_pointer(rect)
            || (!small && playing)
            || ((!small || playing) && !resting));
    // A still sphere needs no levels, and asking for them costs frames.
    let pulse = if active {
        super::pulse::read(app, ctx)
    } else {
        Default::default()
    };
    if active && pulse.wave.iter().all(|v| *v == 0.0) {
        super::pulse::meter_frame(app, ctx, if resting { 24 } else { 60 });
    }
    // Keep the sphere at its last angle on blur, and resume without a jump.
    let clock = egui::Id::unique(("dj-phase", small));
    let now = ui.input(|i| i.time);
    let (angle, last, moving) = ctx
        .data(|d| d.get_temp::<(f64, f64, bool)>(clock))
        .unwrap_or((0.0, now, false));
    let angle = next_angle(angle, now - last, moving && active);
    ctx.data_mut(|d| d.insert_temp(clock, (angle, now, active)));
    let t = angle as f32;
    let beat = if active { pulse.beat } else { 0.0 };
    let rgb = C::from_rgb;
    let (a, b, base) = match app.dj_direction {
        Direction::Auto => (rgb(80, 255, 224), rgb(91, 106, 255), rgb(13, 21, 65)),
        Direction::Similar => (rgb(158, 255, 145), rgb(0, 186, 198), rgb(6, 43, 51)),
        Direction::Surprise => (rgb(255, 201, 100), rgb(255, 61, 141), rgb(74, 13, 56)),
        Direction::Switch => (rgb(255, 126, 236), rgb(126, 80, 255), rgb(42, 13, 77)),
    };
    let tween = |tag, c: C| {
        let ch = |n, v: u8| {
            crate::motion::glide(
                ctx,
                egui::Id::unique(("dj-hue", small, tag, n)),
                v as f32,
                0.65,
            ) as u8
        };
        rgb(ch(0, c.r()), ch(1, c.g()), ch(2, c.b()))
    };
    let (a, b, base) = (tween(0, a), tween(1, b), tween(2, base));
    painter.add(super::search::rounded_fall(
        rect,
        radius,
        base.lerp_to_gamma(a, 0.12),
        base.lerp_to_gamma(C::BLACK, 0.68),
    ));
    let center = rect.center();
    // Alternate the two 3.8 s keyframe passes on the existing motion clock.
    let phase = 1. - ((t / (0.73 * 3.8)).rem_euclid(2.) - 1.).abs();
    let blend = 0.5 - 0.5 * (std::f32::consts::TAU * phase).cos();
    let (degrees, scale) = if phase < 0.5 {
        (-26. * blend, 1. + 0.07 * blend)
    } else {
        (17. - 43. * blend, 1.05 + 0.02 * blend)
    };
    let r = rect.width() * (0.368 * scale + 0.025 * beat);
    for i in 0..10 {
        painter.circle_filled(
            center,
            r * (1.0 + i as f32 * 0.029),
            b.gamma_multiply(0.055),
        );
    }
    let sphere = || {
        let mut mesh = egui::Mesh::default();
        let (nx, ny) = if small { (18, 14) } else { (64, 48) };
        mesh.vertices.reserve_exact((nx + 1) * (ny + 1));
        mesh.indices.reserve_exact(6 * nx * ny);
        let mut bands: Vec<_> = (0..if small { 5 } else { 14 })
            .map(|_| Vec::with_capacity(nx + 1))
            .collect();
        let mut levels = [0.0; 49];
        for (j, v) in levels[..=ny].iter_mut().enumerate() {
            *v = -(std::f32::consts::PI * j as f32 / ny as f32).cos();
        }
        let tilt = -0.37 + degrees.to_radians();
        let (sn, cs) = tilt.sin_cos();
        let point = |x: f32, y: f32| center + vec2(cs * x - sn * y, sn * x + cs * y) * r;
        for i in 0..=nx {
            let x = -(std::f32::consts::PI * i as f32 / nx as f32).cos();
            let chord = (1.0 - x * x).max(0.0).sqrt();
            let curl =
                (x * 3.1 + t).sin() * (0.33 + beat * 0.105) + (x * 4.8 - t * 0.68).cos() * 0.13;
            for (j, band) in bands.iter_mut().enumerate() {
                let v = (j as f32 / if small { 4.0 } else { 13.0 }) - 0.5;
                band.push(point(
                    x,
                    chord * (curl + v * (0.5 + 0.36 * (x * 4.0 - t).sin())),
                ));
            }
            for (j, &v) in levels[..=ny].iter().enumerate() {
                let y = chord * v;
                let z = (1.0 - x * x - y * y).max(0.0).sqrt();
                let edge = (1.0 - z).powi(3);
                let d = v - curl;
                let caustic = 1.0 / (1.0 + 34.0 * d * d);
                let reflection =
                    1.0 / (1.0 + 12.0 * (x + 0.38).powi(2) + 32.0 * (y + 0.69).powi(2));
                let hue = b.lerp_to_gamma(a, (0.52 - d * 1.1 + x * 0.32).clamp(0.0, 1.0));
                let light =
                    (0.15 + 0.72 * caustic + 0.27 * y.abs() + 0.4 * edge + beat * 0.1).min(1.0);
                let color = base.lerp_to_gamma(hue, light).lerp_to_gamma(
                    C::WHITE,
                    (0.76 * reflection + 0.47 * edge + 0.22 * caustic).min(1.0),
                );
                mesh.colored_vertex(point(x, y), color);
                if i > 0 && j > 0 {
                    let k = (i * (ny + 1) + j) as u32;
                    let p = k - (ny + 1) as u32;
                    mesh.add_triangle(p - 1, p, k);
                    mesh.add_triangle(k, k - 1, p - 1);
                }
            }
        }
        let mut shapes = Vec::with_capacity(bands.len() + 1);
        shapes.push(egui::Shape::from(mesh));
        for (j, points) in bands.into_iter().enumerate() {
            let strong = j == if small { 2 } else { 7 };
            shapes.push(egui::Shape::line(
                points,
                egui::Stroke::new(
                    if strong { 1.6 } else { 0.8 },
                    C::from_white_alpha(if strong { 232 } else { 105 }),
                ),
            ));
        }
        shapes
    };
    if active {
        painter.extend(sphere());
    } else {
        // Moving the viewport does not change the shading. Reuse the
        // mesh and translate from its original center without accumulating drift.
        type Sphere = (egui::Id, egui::Pos2, Arc<Vec<egui::Shape>>);
        let id = clock.with("geometry");
        let key = egui::Id::unique((r.to_bits(), t.to_bits(), a, b, base));
        let (origin, shapes) = match ctx.data(|d| d.get_temp::<Sphere>(id)) {
            Some((saved, origin, shapes)) if saved == key => (origin, shapes),
            _ => {
                let shapes = Arc::new(sphere());
                ctx.data_mut(|d| d.insert_temp(id, (key, center, Arc::clone(&shapes))));
                (center, shapes)
            }
        };
        painter.extend(shapes.iter().cloned().map(|mut shape| {
            if center != origin {
                shape.translate(center - origin);
            }
            shape
        }));
    }
    painter.circle_stroke(center, r, egui::Stroke::new(0.9, a.gamma_multiply(0.7)));
}

/// What the radio is based on, linking to the seed's page.
fn based_on(locale: Locale, seed: &str) -> std::borrow::Cow<'static, str> {
    match util::uri_kind(seed) {
        Some("playlist") => gettext(locale, "Based on this playlist"),
        Some("album") => gettext(locale, "Based on this album"),
        Some("artist") => gettext(locale, "Based on this artist"),
        _ => gettext(locale, "Based on this song"),
    }
}

/// "With A, B and C": the first few artists the mix plays, as Spotify's
/// own radio pages describe themselves.
fn featuring(locale: Locale, songs: &[Track]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for artist in songs.iter().flat_map(|song| &song.artists) {
        if !artist.name.is_empty() && !names.contains(&artist.name.as_str()) {
            names.push(&artist.name);
        }
        if names.len() == 4 {
            break;
        }
    }
    match names.as_slice() {
        [] => None,
        // Translators: {first} is an artist name.
        [first] => Some(gettext(locale, "With {first}").replace("{first}", first)),
        [first, second] => Some(
            // Translators: {first} and {second} are artist names.
            gettext(locale, "With {first} and {second}")
                .replace("{first}", first)
                .replace("{second}", second),
        ),
        [first, second, third] => Some(
            // Translators: {first}, {second} and {third} are artist names.
            gettext(locale, "With {first}, {second} and {third}")
                .replace("{first}", first)
                .replace("{second}", second)
                .replace("{third}", third),
        ),
        [first, second, third, ..] => Some(
            // Translators: {first}, {second} and {third} are artist names; more follow.
            gettext(locale, "With {first}, {second}, {third} and more")
                .replace("{first}", first)
                .replace("{second}", second)
                .replace("{third}", third),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::featuring;
    use crate::api::models::{ArtistRef, Track};
    use crate::i18n::Locale;

    #[test]
    fn dj_does_not_jump_on_resume_or_after_a_stall() {
        assert_eq!(super::next_angle(1.0, 2.0, true), 1.0);
        assert_eq!(super::next_angle(1.0, 0.03, false), 1.0);
        let frame = super::next_angle(1.0, 1.0 / 60.0, true);
        assert!(frame > 1.0 && frame < 1.02);
        assert!(super::next_angle(1.0, 0.1, true) < 1.04);
    }

    fn by(names: &[&str]) -> Track {
        Track {
            artists: names
                .iter()
                .map(|name| ArtistRef {
                    name: (*name).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_radio_names_its_first_artists() {
        assert_eq!(featuring(Locale::English, &[]), None);
        assert_eq!(
            featuring(Locale::English, &[by(&["Björk"])]).as_deref(),
            Some("With Björk")
        );
        assert_eq!(
            featuring(Locale::English, &[by(&["Björk", "Arca"]), by(&["Björk"])]).as_deref(),
            Some("With Björk and Arca")
        );
        assert_eq!(
            featuring(
                Locale::English,
                &[by(&["A"]), by(&["B"]), by(&["C"]), by(&["D"]), by(&["E"])]
            )
            .as_deref(),
            Some("With A, B, C and more")
        );
    }
}
