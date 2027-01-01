//! The Search page.

use std::sync::Arc;

use egui::{Align, Layout, Rect, Sense, Vec2, pos2, vec2};

use crate::api::models::{Artist, ArtistRef, PlayableItem, SearchResults, pick_image};
use crate::app::App;
use crate::i18n::gettext;
use crate::model::{Action, Loadable, Page, RowContext, SearchFilter};
use crate::theme::{self, Icon};

use super::widgets::{self, TrackRow};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    if app.search.committed.is_empty() && app.search.typed_at.is_none() {
        if !app.studio.private {
            recent_pages(app, ui);
        }
        recent(app, ui);
        return;
    }
    ui.add_space(4.0);
    let labels: Vec<_> = SearchFilter::ALL
        .iter()
        .map(|f| (*f, f.label(app.locale)))
        .collect();
    let options: Vec<(SearchFilter, &str)> = labels
        .iter()
        .map(|(filter, label)| (*filter, label.as_ref()))
        .collect();
    if let Some(filter) = widgets::chips(ui, &palette, &options, app.search.filter) {
        app.actions.push(Action::SetSearchFilter(filter));
    }
    ui.add_space(12.0);
    let local = matches!(app.search.filter, SearchFilter::All | SearchFilter::Songs)
        && super::studio::instant(app, ui);
    let pending = app.search.catalogue_pending || app.search.playlists_pending;
    if pending {
        widgets::loading_row(ui, &palette, app.locale);
    }
    if let Some(error) = app.search.error.clone() {
        widgets::error_row(ui, app, &error, None);
    }
    let results = match &app.search.results {
        Loadable::Loaded(results) => Arc::clone(results),
        Loadable::Loading | Loadable::NotLoaded => {
            if !pending && !local {
                widgets::skeleton_rows(ui, &palette, app.locale, 6);
            }
            return;
        }
        Loadable::Failed(error) => {
            let error = error.clone();
            if app.search.error.is_none() {
                widgets::error_row(ui, app, &error, None);
            }
            return;
        }
    };
    let songs_found = results
        .tracks
        .as_ref()
        .is_some_and(|page| !page.items.is_empty());
    let artists_found = results
        .artists
        .as_ref()
        .is_some_and(|page| !page.items.is_empty());
    let albums_found = results
        .albums
        .as_ref()
        .is_some_and(|page| !page.items.is_empty());
    let playlists_found = results
        .playlists
        .as_ref()
        .is_some_and(|page| !page.items.is_empty());
    let shows_found = results
        .shows
        .as_ref()
        .is_some_and(|page| !page.items.is_empty());
    let episodes_found = results
        .episodes
        .as_ref()
        .is_some_and(|page| !page.items.is_empty());
    let top = songs_found || artists_found || albums_found || playlists_found || shows_found;
    let more = app.search.filter != SearchFilter::All && app.search.more.is_some();
    let can_load = app.can_load_more_search().is_some();
    match app.search.filter {
        SearchFilter::All if top || episodes_found => {
            if top {
                all(app, ui, &results, songs_found);
            }
            if episodes_found {
                theme::section_title(ui, &palette, &gettext(app.locale, "Episodes"));
                ui.add_space(4.0);
                episodes(app, ui, &results, 4);
            }
        }
        SearchFilter::Songs if songs_found => songs(app, ui, &results),
        SearchFilter::Artists if artists_found => artists_grid(app, ui, &results),
        SearchFilter::Albums if albums_found => albums_grid(app, ui, &results),
        SearchFilter::Playlists if playlists_found => playlists_grid(app, ui, &results),
        SearchFilter::Podcasts if shows_found => shows_grid(app, ui, &results),
        SearchFilter::Episodes if episodes_found => episodes(app, ui, &results, usize::MAX),
        _ if local || pending || more || can_load || app.search.error.is_some() => {}
        _ => widgets::empty_state(
            ui,
            &palette,
            Icon::Search,
            // Translators: {query} is the text the user searched for.
            &gettext(app.locale, "No results for “{query}”")
                .replace("{query}", &app.search.committed),
            &gettext(app.locale, "Check the spelling, or try fewer words."),
        ),
    }
    if more {
        widgets::loading_row(ui, &palette, app.locale);
    }
    widgets::load_more_when_near_end(ui, app, Page::Search, can_load);
}

fn recent_pages(app: &mut App, ui: &mut egui::Ui) {
    let mut seen = Vec::with_capacity(5);
    for page in app.history.iter().take(app.history_index).rev().take(40) {
        if seen.iter().any(|(p, _, _)| *p == page) {
            continue;
        }
        let item = match page {
            Page::Album(id) => app
                .album_pages
                .get(id)
                .and_then(|p| p.album.get())
                .map(|a| (Icon::Music, &a.name)),
            Page::Playlist(id) => app
                .playlist_pages
                .get(id)
                .and_then(|p| p.playlist.get())
                .map(|a| (Icon::Music, &a.name)),
            Page::Artist(id) => app
                .artist_pages
                .get(id)
                .and_then(|p| p.artist.get())
                .map(|a| (Icon::User, &a.name)),
            _ => None,
        };
        if let Some((icon, title)) = item {
            seen.push((page, icon, title));
            if seen.len() >= 5 {
                break;
            }
        }
    }
    if seen.is_empty() {
        return;
    }
    let de = app.locale == crate::i18n::Locale::German;
    theme::section_title(
        ui,
        &app.palette,
        if de {
            "Zuletzt geöffnet"
        } else {
            "Recently opened"
        },
    );
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        for (page, icon, title) in seen {
            let mut short = title.chars().take(29).collect::<String>();
            if short.len() < title.len() {
                short.push('…');
            }
            if theme::soft_button(ui, &app.palette, Some(icon), &short, false)
                .on_hover_text(title)
                .clicked()
            {
                app.actions.push(Action::Open(page.clone()));
            }
        }
    });
    ui.add_space(16.);
}

fn recent(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    ui.add_space(6.0);
    if !app.network_reachable && app.settings.search_history.is_empty() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::WifiOff,
            &gettext(app.locale, "You're offline"),
            &gettext(
                app.locale,
                "Connect to the internet to search songs, artists, and playlists.",
            ),
        );
        return;
    }
    if app.settings.search_history.is_empty() {
        genres(app, ui);
        return;
    }
    theme::section_title(ui, &palette, &gettext(app.locale, "Recent searches"));
    ui.add_space(6.0);
    // A single letter was only ever the start of a search.
    let history: Vec<String> = app
        .settings
        .search_history
        .iter()
        .filter(|query| !query.is_ascii() || query.len() > 1)
        .cloned()
        .collect();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for query in &history {
            let (response, forget) = theme::soft_button_dismiss(ui, &palette, Icon::Clock, query);
            if forget {
                app.actions.push(Action::ForgetSearch(query.clone()));
            } else if response.clicked() {
                app.actions.push(Action::Search(query.clone()));
            }
        }
    });
    ui.add_space(22.0);
    genres(app, ui);
}

/// The genres to start from. Their number fills rows of five, four and two.
const GENRES: [&str; 20] = [
    "Pop",
    "Hip-Hop",
    "Rock",
    "Electronic",
    "House",
    "Techno",
    "Drum and Bass",
    "R&B",
    "Soul",
    "Jazz",
    "Classical",
    "Metal",
    "Indie",
    "Folk",
    "Reggae",
    "Latin",
    "K-Pop",
    "Ambient",
    "Lo-Fi",
    "Soundtracks",
];

/// Tiles that search for a genre, so the page has somewhere to go before
/// anything is typed.
fn genres(app: &mut App, ui: &mut egui::Ui) {
    const GAP: f32 = 12.0;
    let palette = app.palette;
    theme::section_title(ui, &palette, &gettext(app.locale, "Browse by genre"));
    ui.add_space(8.0);
    let width = ui.available_width();
    // Never a row left half empty.
    let columns = match width {
        width if width >= 960.0 => 5,
        width if width >= 640.0 => 4,
        width if width >= 340.0 => 2,
        _ => 1,
    };
    let side = (width - GAP * (columns as f32 - 1.0)) / columns as f32;
    let size = vec2(side, (side * 0.38).clamp(84.0, 136.0));
    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    for (row, names) in GENRES.chunks(columns).enumerate() {
        ui.horizontal(|ui| {
            for (column, name) in names.iter().enumerate() {
                // One sweep of colour runs across the page from corner to
                // corner, so neighbours always go together.
                let steps = columns + GENRES.len() / columns - 2;
                let along = (row + column) as f32 / steps as f32;
                if genre(ui, &palette, name, along, size).clicked() {
                    app.actions.push(Action::Search((*name).to_string()));
                }
            }
        });
    }
}

/// A tile's colours, at its top and at its foot, `along` the sweep from
/// green over blue to magenta: one lightness and strength for all.
fn genre_colours(palette: &theme::Palette, along: f32) -> (egui::Color32, egui::Color32) {
    // A look without colours keeps its tiles a quiet grey.
    if palette.material().plain {
        return (egui::Color32::from_gray(46), egui::Color32::from_gray(30));
    }
    let hue = 0.42 + 0.50 * along;
    let tone = |value: f32| {
        // Blue looks darker than green of the same value.
        let even = 1.0 + 0.22 * (-((hue - 0.68) / 0.12).powi(2)).exp();
        egui::Color32::from(egui::ecolor::Hsva::new(
            hue,
            0.86,
            egui::ecolor::linear_from_gamma((value * even).min(1.0)),
            1.0,
        ))
    };
    (tone(0.56), tone(0.36))
}

fn genre(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    name: &str,
    along: f32,
    size: Vec2,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    theme::focus_ring(ui, &response);
    if ui.is_rect_visible(rect) {
        let over = ui
            .ctx()
            .animate_bool_with_time(response.id, response.hovered(), 0.22);
        let (top, foot) = genre_colours(palette, along);
        let lit = |color: egui::Color32| color.lerp_to_gamma(egui::Color32::WHITE, 0.10 * over);
        let corner = palette.material().cover_radius + 2.0;
        ui.painter()
            .add(rounded_fall(rect, corner, lit(top), lit(foot)));
        // A few bars of sound at the foot, each genre with its own, which
        // rise under the pointer.
        const BARS: usize = 7;
        const BAR: f32 = 4.0;
        const STEP: f32 = 9.0;
        let seed = name
            .bytes()
            .fold(17_u32, |seed, byte| seed.wrapping_mul(31) + u32::from(byte));
        let right = rect.right() - 18.0;
        // They stay below the name.
        let tall = (rect.height() - 60.0) / 0.56;
        for bar in 0..BARS {
            let share = (seed.rotate_left(bar as u32 * 5) % 97) as f32 / 96.0;
            let height = (0.16 + 0.24 * share + 0.16 * over * (1.0 - share)) * tall;
            let x = right - BAR - (BARS - 1 - bar) as f32 * STEP;
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(x, rect.bottom() - 18.0 - height),
                    pos2(x + BAR, rect.bottom() - 18.0),
                ),
                BAR / 2.0,
                egui::Color32::from_white_alpha((46.0 + 70.0 * over) as u8),
            );
        }
        ui.painter().text(
            rect.left_top() + vec2(18.0, 16.0),
            egui::Align2::LEFT_TOP,
            name,
            theme::bold(17.0),
            egui::Color32::WHITE,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A rounded tile whose colour falls from `top` to `foot`.
pub(super) fn rounded_fall(
    rect: Rect,
    corner: f32,
    top: egui::Color32,
    foot: egui::Color32,
) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    let colour = |y: f32| top.lerp_to_gamma(foot, (y - rect.top()) / rect.height());
    mesh.colored_vertex(rect.center(), colour(rect.center().y));
    let inner = rect.shrink(corner);
    const STEPS: usize = 8;
    for (quarter, middle) in [
        inner.right_bottom(),
        inner.left_bottom(),
        inner.left_top(),
        inner.right_top(),
    ]
    .into_iter()
    .enumerate()
    {
        for step in 0..=STEPS {
            let angle = (quarter as f32 + step as f32 / STEPS as f32) * std::f32::consts::FRAC_PI_2;
            let at = middle + corner * Vec2::angled(angle);
            mesh.colored_vertex(at, colour(at.y));
        }
    }
    let rim = 4 * (STEPS as u32 + 1);
    for index in 0..rim {
        mesh.add_triangle(0, 1 + index, 1 + (index + 1) % rim);
    }
    egui::Shape::mesh(mesh)
}

fn all(app: &mut App, ui: &mut egui::Ui, results: &SearchResults, songs_found: bool) {
    let palette = app.palette;
    let locale = app.locale;
    let query = app.search.committed.to_lowercase();
    let top_artist = results
        .artists
        .as_ref()
        .and_then(|page| page.items.first())
        .filter(|artist| !songs_found || artist.name.to_lowercase() == query);
    let compact = ui.ctx().content_rect().height() < 660.0;
    let top_art = app.art_px(if compact { 80.0 } else { TOP_RESULT_ART });
    let wide = ui.available_width() > 720.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        let top_width = if wide && songs_found {
            (ui.available_width() * 0.36).clamp(280.0, 480.0)
        } else {
            ui.available_width()
        };
        ui.vertical(|ui| {
            ui.set_width(top_width);
            theme::section_title(ui, &palette, &gettext(locale, "Top result"));
            ui.add_space(4.0);
            if let Some(artist) = top_artist {
                top_result(
                    app,
                    ui,
                    pick_image(&artist.images, top_art),
                    &artist.name,
                    TopResultSubtitle::Text(&gettext(locale, "Artist")),
                    true,
                    Some(artist.uri.clone()),
                    Page::Artist(artist.id.clone()),
                    |ui, app| {
                        widgets::context_menu_items(ui, app, &artist.uri, &artist.name, None);
                    },
                );
            } else if let Some(track) = results.tracks.as_ref().and_then(|page| page.items.first())
            {
                let page = track
                    .album
                    .as_ref()
                    .map(|album| Page::Album(album.id.clone()))
                    .unwrap_or(Page::Search);
                top_result(
                    app,
                    ui,
                    track.image(top_art),
                    &track.name,
                    TopResultSubtitle::SongArtists(&track.artists),
                    false,
                    Some(track.uri.clone()),
                    page,
                    |ui, app| {
                        widgets::item_menu(
                            ui,
                            app,
                            &PlayableItem::Track(track.clone()),
                            None,
                            None,
                        );
                    },
                );
            } else if let Some(album) = results.albums.as_ref().and_then(|page| page.items.first())
            {
                top_result(
                    app,
                    ui,
                    pick_image(&album.images, top_art),
                    &album.name,
                    TopResultSubtitle::Text(
                        // Translators: {artists} is the album's artist names.
                        &gettext(locale, "Album • {artists}").replace(
                            "{artists}",
                            &crate::api::models::join_names(
                                album.artists.iter().map(|a| a.name.as_str()),
                            ),
                        ),
                    ),
                    false,
                    Some(album.uri.clone()),
                    Page::Album(album.id.clone()),
                    |ui, app| {
                        widgets::context_menu_items(ui, app, &album.uri, &album.name, None);
                    },
                );
            } else if let Some(playlist) = results
                .playlists
                .as_ref()
                .and_then(|page| page.items.first())
            {
                top_result(
                    app,
                    ui,
                    pick_image(&playlist.images, top_art),
                    &playlist.name,
                    TopResultSubtitle::Text(
                        // Translators: {owner} is the name of the playlist's owner.
                        &gettext(locale, "Playlist • {owner}")
                            .replace("{owner}", playlist.owner_name()),
                    ),
                    false,
                    Some(playlist.uri.clone()),
                    Page::Playlist(playlist.id.clone()),
                    |ui, app| {
                        let owned = app.user_id().is_some_and(|id| playlist.owned_by(id));
                        widgets::context_menu_items(
                            ui,
                            app,
                            &playlist.uri,
                            &playlist.name,
                            owned.then_some(playlist),
                        );
                    },
                );
            } else if let Some(show) = results.shows.as_ref().and_then(|page| page.items.first()) {
                top_result(
                    app,
                    ui,
                    pick_image(&show.images, top_art),
                    &show.name,
                    TopResultSubtitle::Text(
                        // Translators: {publisher} is the podcast's publisher.
                        &gettext(locale, "Podcast • {publisher}")
                            .replace("{publisher}", &show.publisher),
                    ),
                    false,
                    Some(show.uri.clone()),
                    Page::Show(show.id.clone()),
                    |ui, app| {
                        widgets::context_menu_items(ui, app, &show.uri, &show.name, None);
                    },
                );
            }
        });
        if wide {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                best_songs(app, ui, results);
            });
        }
    });
    if !wide {
        ui.add_space(12.0);
        best_songs(app, ui, results);
    }
    ui.add_space(8.0);
    shelf_artists(app, ui, results);
    shelf_albums(app, ui, results);
    shelf_playlists(app, ui, results);
    shelf_shows(app, ui, results);
}

enum TopResultSubtitle<'a> {
    Text(&'a str),
    SongArtists(&'a [ArtistRef]),
}

/// The top result's cover size where there is room, and the height of its
/// card, which ends with the songs beside it.
const TOP_RESULT_ART: f32 = 176.0;
const TOP_RESULT_HEIGHT: f32 = SONG_ROWS as f32 * SONG_ROW + (SONG_ROWS as f32 - 1.0) * SONG_GAP;

/// The best songs stand in columns of this many rows.
const SONG_ROWS: usize = 4;
const SONG_ROW: f32 = 48.0;
const SONG_GAP: f32 = 8.0;
/// How far a row's ground reaches out beyond its cover.
const SONG_INSET: f32 = 10.0;
/// The narrowest a column of songs gets before a second one goes.
const SONG_COLUMN: f32 = 340.0;

#[allow(clippy::too_many_arguments)]
fn top_result(
    app: &mut App,
    ui: &mut egui::Ui,
    image: Option<&str>,
    title: &str,
    subtitle: TopResultSubtitle<'_>,
    round: bool,
    play_uri: Option<String>,
    page: Page,
    menu: impl FnOnce(&mut fastframe_ui::MenuUi<'_>, &mut App),
) {
    let compact = ui.ctx().content_rect().height() < 660.0;
    let pad = if compact { 12.0 } else { 20.0 };
    const PLAY: f32 = 44.0;
    let palette = app.palette;
    let mut subtitle_clicked = false;
    let tint = app.tint_for(image);
    let (rect, response) = ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            if compact { 104.0 } else { TOP_RESULT_HEIGHT },
        ),
        Sense::click(),
    );
    if ui.is_rect_visible(rect) {
        let corner = palette.material().radius;
        let near = ui.ctx().animate_bool(
            response.id.with("top-hover"),
            ui.rect_contains_pointer(rect),
        );
        let fill = palette.surface.lerp_to_gamma(palette.surface_hover, near);
        ui.painter().rect_filled(rect, corner, fill);
        // The cover's own colour lies over the card.
        if let Some(tint) = tint {
            let strength = if palette.dark { 0.20 } else { 0.14 } + 0.06 * near;
            ui.painter()
                .rect_filled(rect, corner, tint.gamma_multiply(strength));
        }
        // Beside its words the cover fills the card; a narrow card has it
        // smaller, so the name keeps its room.
        let side =
            (rect.height() - 2.0 * pad).min(rect.width() * if compact { 0.26 } else { 0.42 });
        let image_rect = Rect::from_min_size(
            pos2(rect.left() + pad, rect.center().y - side / 2.0),
            Vec2::splat(side),
        );
        let radius = if round {
            side / 2.0
        } else {
            palette.material().cover_radius
        };
        widgets::paint_shadow(ui, &palette, image_rect, radius);
        widgets::paint_cover(
            ui,
            &palette,
            image,
            image_rect,
            radius,
            if round { Icon::User } else { Icon::Music },
            Some(app.backend.art()),
        );
        let action = if compact && play_uri.is_some() {
            PLAY + pad
        } else {
            0.0
        };
        let words = Rect::from_min_max(
            pos2(image_rect.right() + pad, image_rect.top()),
            pos2(rect.right() - pad - action, image_rect.bottom()),
        );
        let size = if compact {
            19.0
        } else if words.width() < 200.0 {
            22.0
        } else {
            28.0
        };
        let name = crate::bidi::layout(
            ui.painter(),
            title,
            theme::bold(size),
            palette.text,
            words.width().max(0.0),
            2,
            Some(crate::bidi::ELLIPSIS),
        );
        // The name, the line below it, and the play button read as one block.
        const LINE: f32 = 20.0;
        let block = name.size().y
            + 6.0
            + LINE
            + if compact || play_uri.is_none() {
                0.0
            } else {
                16.0 + PLAY
            };
        let top = words.center().y - block / 2.0;
        let name_rect =
            Rect::from_min_size(pos2(words.left(), top), vec2(words.width(), name.size().y));
        let text_clip = Rect::from_min_size(
            pos2(words.left(), name_rect.bottom() + 6.0),
            vec2(words.width(), LINE),
        );
        let play_rect = Rect::from_min_size(
            if compact {
                pos2(rect.right() - pad - PLAY, rect.center().y - PLAY / 2.0)
            } else {
                pos2(words.left(), text_clip.bottom() + 16.0)
            },
            Vec2::splat(PLAY),
        );
        ui.painter().galley(
            crate::bidi::galley_pos(name_rect, &name),
            name,
            palette.text,
        );
        let painter = ui
            .painter()
            .with_clip_rect(text_clip.intersect(ui.clip_rect()));
        match subtitle {
            TopResultSubtitle::SongArtists(artists) => {
                let subtitle_rect = text_clip;
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(subtitle_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                child.set_clip_rect(subtitle_rect.intersect(ui.clip_rect()));
                child.spacing_mut().item_spacing.x = 0.0;
                theme::text(
                    &mut child,
                    // Translators: Precedes the song's artist names, which follow as links.
                    gettext(app.locale, "Song • ").as_ref(),
                    theme::regular(14.0),
                    palette.secondary,
                );
                subtitle_clicked = widgets::artist_links(
                    &mut child,
                    app,
                    artists,
                    theme::regular(14.0),
                    palette.secondary,
                );
            }
            TopResultSubtitle::Text(subtitle) => {
                crate::bidi::paint_line(
                    &painter,
                    text_clip.left(),
                    text_clip.right(),
                    text_clip.center().y,
                    subtitle,
                    theme::regular(14.0),
                    palette.secondary,
                );
            }
        }
        if let Some(uri) = &play_uri {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(play_rect)
                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
            );
            if theme::circle_button(
                &mut child,
                Icon::PlayFilled,
                PLAY,
                palette.accent,
                palette.accent_hover,
                palette.on_accent,
                &gettext(app.locale, "Play"),
            )
            .clicked()
            {
                if uri.starts_with("spotify:track:") {
                    app.actions.push(Action::PlayUris {
                        uris: vec![uri.clone()],
                        index: 0,
                    });
                } else {
                    app.actions.push(Action::PlayContext {
                        uri: uri.clone(),
                        offset_uri: None,
                        offset_index: None,
                    });
                }
            }
        }
    }
    if response.clicked() && !subtitle_clicked && page != Page::Search {
        app.actions.push(Action::Open(page));
    }
    crate::theme::menu().show_context(&response, |ui| menu(ui, app));
}

/// The songs beside the top result, in as many columns as fit, so a wide
/// window shows more of them and not more of nothing.
fn best_songs(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    const GAP: f32 = 20.0;
    let Some(page) = &results.tracks else {
        return;
    };
    if page.items.is_empty() {
        return;
    }
    if section_link(ui, app, &gettext(app.locale, "Songs")) {
        app.actions
            .push(Action::SetSearchFilter(SearchFilter::Songs));
    }
    ui.add_space(4.0);
    // The covers stand under the title; only a row's ground reaches further.
    let room = ui.available_width() + SONG_INSET;
    let fitting = ((room + GAP) / (SONG_COLUMN + GAP)) as usize;
    let columns = page
        .items
        .len()
        .div_ceil(SONG_ROWS)
        .min(fitting)
        .clamp(1, 3);
    let width = (room - GAP * (columns as f32 - 1.0)) / columns as f32;
    let area = Rect::from_min_size(
        ui.cursor().min - vec2(SONG_INSET, 0.0),
        vec2(room, ui.available_height()),
    );
    let builder = egui::UiBuilder::new()
        .max_rect(area)
        .layout(Layout::left_to_right(Align::Min));
    ui.scope_builder(builder, |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (column, tracks) in page.items.chunks(SONG_ROWS).take(columns).enumerate() {
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = SONG_GAP;
                for (row, track) in tracks.iter().enumerate() {
                    song(app, ui, column * SONG_ROWS + row, track, false);
                }
            });
        }
    });
}

/// A section's title that leads to all there is of its kind.
fn section_link(ui: &mut egui::Ui, app: &App, title: &str) -> bool {
    theme::link(ui, title, theme::bold(20.0), app.palette.text).clicked()
}

fn songs(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    let palette = app.palette;
    let Some(page) = &results.tracks else {
        return;
    };
    if page.items.is_empty() {
        return;
    }
    theme::section_title(ui, &palette, &gettext(app.locale, "Songs"));
    ui.add_space(4.0);
    for (index, track) in page.items.iter().enumerate() {
        song(app, ui, index, track, true);
    }
}

fn song(
    app: &mut App,
    ui: &mut egui::Ui,
    index: usize,
    track: &crate::api::models::Track,
    full: bool,
) {
    let item = PlayableItem::Track(track.clone());
    // A search result plays on its own, and Spotify continues with what
    // follows it (autoplay), as the Spotify apps do; the other results are
    // not a queue. A one-song list loads as that song's own context.
    let context = RowContext::Uris(Arc::from([item.uri().to_string()]));
    widgets::track_row(
        ui,
        app,
        TrackRow {
            index,
            number: None,
            item: &item,
            context: &context,
            show_cover: true,
            show_album: full,
            added_at: None,
            added_by: None,
            added_by_id: None,
            show_added_by: false,
            show_plays: false,
            compact: !full,
            thin: false,
            shift: 0.0,
            picked: false,
            picked_songs: &[],
            picked_positions: &[],
            position: None,
        },
    );
}

fn artist_card(app: &mut App, ui: &mut egui::Ui, artist: &Artist) {
    let context_here = app.playing_context_uri().as_deref() == Some(artist.uri.as_str());
    let playing_here = context_here && app.believed_playing();
    let card_art = app.art_px(widgets::CARD_ART);
    let card = widgets::card(
        ui,
        app,
        pick_image(&artist.images, card_art),
        &artist.name,
        &gettext(app.locale, "Artist"),
        widgets::CardCover::artist(playing_here),
    );
    if card.play {
        if context_here {
            app.actions.push(Action::TogglePlay);
        } else {
            app.actions.push(Action::PlayContext {
                uri: artist.uri.clone(),
                offset_uri: None,
                offset_index: None,
            });
        }
    }
    if card.clicked {
        app.actions
            .push(Action::Open(Page::Artist(artist.id.clone())));
    }
    crate::theme::menu()
        .id(ui.make_persistent_id(("search-artist-menu", &artist.uri)))
        .show_context(&card.response, |ui| {
            widgets::context_menu_items(ui, app, &artist.uri, &artist.name, None);
        });
}

fn shelf_artists(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    let palette = app.palette;
    let Some(page) = &results.artists else { return };
    if page.items.is_empty() {
        return;
    }
    let all = widgets::linked_shelf(
        ui,
        &palette,
        app.locale,
        "search-artists",
        &gettext(app.locale, "Artists"),
        |ui| {
            for artist in &page.items {
                artist_card(app, ui, artist);
            }
        },
    );
    if all {
        app.actions
            .push(Action::SetSearchFilter(SearchFilter::Artists));
    }
}

fn artists_grid(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    let Some(page) = &results.artists else { return };
    widgets::grid(ui, |ui| {
        for artist in &page.items {
            artist_card(app, ui, artist);
        }
    });
}

fn album_card(app: &mut App, ui: &mut egui::Ui, album: &crate::api::models::Album) {
    let subtitle = format!(
        "{} • {}",
        album.year().unwrap_or(""),
        crate::api::models::join_names(album.artists.iter().map(|a| a.name.as_str()))
    );
    let context_here = app.playing_context_uri().as_deref() == Some(album.uri.as_str());
    let playing_here = context_here && app.believed_playing();
    let card_art = app.art_px(widgets::CARD_ART);
    let card = widgets::card(
        ui,
        app,
        pick_image(&album.images, card_art),
        &album.name,
        subtitle.trim_start_matches(" • "),
        widgets::CardCover::square(playing_here),
    );
    widgets::set_album_drag(
        ui.ctx(),
        &card.response,
        &album.uri,
        &album.name,
        pick_image(&album.images, card_art),
    );
    if card.play {
        if context_here {
            app.actions.push(Action::TogglePlay);
        } else {
            app.actions.push(Action::PlayContext {
                uri: album.uri.clone(),
                offset_uri: None,
                offset_index: None,
            });
        }
    }
    if card.clicked {
        app.actions
            .push(Action::Open(Page::Album(album.id.clone())));
    }
    crate::theme::menu()
        .id(ui.make_persistent_id(("search-album-menu", &album.uri)))
        .show_context(&card.response, |ui| {
            widgets::context_menu_items(ui, app, &album.uri, &album.name, None);
        });
}

fn shelf_albums(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    let palette = app.palette;
    let Some(page) = &results.albums else { return };
    if page.items.is_empty() {
        return;
    }
    let all = widgets::linked_shelf(
        ui,
        &palette,
        app.locale,
        "search-albums",
        &gettext(app.locale, "Albums"),
        |ui| {
            for album in &page.items {
                album_card(app, ui, album);
            }
        },
    );
    if all {
        app.actions
            .push(Action::SetSearchFilter(SearchFilter::Albums));
    }
}

fn albums_grid(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    let Some(page) = &results.albums else { return };
    widgets::grid(ui, |ui| {
        for album in &page.items {
            album_card(app, ui, album);
        }
    });
}

fn playlist_card(app: &mut App, ui: &mut egui::Ui, playlist: &crate::api::models::Playlist) {
    let context_here = app.playing_context_uri().as_deref() == Some(playlist.uri.as_str());
    let playing_here = context_here && app.believed_playing();
    let card_art = app.art_px(widgets::CARD_ART);
    let card = widgets::card(
        ui,
        app,
        pick_image(&playlist.images, card_art),
        &playlist.name,
        // Translators: {owner} is the name of the playlist's owner.
        &gettext(app.locale, "By {owner}").replace("{owner}", playlist.owner_name()),
        widgets::CardCover::square(playing_here),
    );
    if card.play {
        if context_here {
            app.actions.push(Action::TogglePlay);
        } else {
            app.actions.push(Action::PlayContext {
                uri: playlist.uri.clone(),
                offset_uri: None,
                offset_index: None,
            });
        }
    }
    if card.clicked {
        app.actions
            .push(Action::Open(Page::Playlist(playlist.id.clone())));
    }
    crate::theme::menu()
        .id(ui.make_persistent_id(("search-playlist-menu", &playlist.uri)))
        .show_context(&card.response, |ui| {
            let owned = app.user_id().is_some_and(|id| playlist.owned_by(id));
            widgets::context_menu_items(
                ui,
                app,
                &playlist.uri,
                &playlist.name,
                owned.then_some(playlist),
            );
        });
}

fn shelf_playlists(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    let palette = app.palette;
    let Some(page) = &results.playlists else {
        return;
    };
    if page.items.is_empty() {
        return;
    }
    let all = widgets::linked_shelf(
        ui,
        &palette,
        app.locale,
        "search-playlists",
        &gettext(app.locale, "Playlists"),
        |ui| {
            for playlist in &page.items {
                playlist_card(app, ui, playlist);
            }
        },
    );
    if all {
        app.actions
            .push(Action::SetSearchFilter(SearchFilter::Playlists));
    }
}

fn playlists_grid(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    let Some(page) = &results.playlists else {
        return;
    };
    widgets::grid(ui, |ui| {
        for playlist in &page.items {
            playlist_card(app, ui, playlist);
        }
    });
}

fn show_card(app: &mut App, ui: &mut egui::Ui, show: &crate::api::models::Show) {
    let card_art = app.art_px(widgets::CARD_ART);
    let card = widgets::card(
        ui,
        app,
        pick_image(&show.images, card_art),
        &show.name,
        &show.publisher,
        widgets::CardCover::default(),
    );
    if card.clicked {
        app.actions.push(Action::Open(Page::Show(show.id.clone())));
    }
    crate::theme::menu()
        .id(ui.make_persistent_id(("search-show-menu", &show.uri)))
        .show_context(&card.response, |ui| {
            widgets::context_menu_items(ui, app, &show.uri, &show.name, None);
        });
}

fn shelf_shows(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    let palette = app.palette;
    let Some(page) = &results.shows else { return };
    if page.items.is_empty() {
        return;
    }
    let all = widgets::linked_shelf(
        ui,
        &palette,
        app.locale,
        "search-shows",
        &gettext(app.locale, "Podcasts"),
        |ui| {
            for show in &page.items {
                show_card(app, ui, show);
            }
        },
    );
    if all {
        app.actions
            .push(Action::SetSearchFilter(SearchFilter::Podcasts));
    }
}

fn shows_grid(app: &mut App, ui: &mut egui::Ui, results: &SearchResults) {
    let Some(page) = &results.shows else { return };
    widgets::grid(ui, |ui| {
        for show in &page.items {
            show_card(app, ui, show);
        }
    });
}

fn episodes(app: &mut App, ui: &mut egui::Ui, results: &SearchResults, limit: usize) {
    let Some(page) = &results.episodes else {
        return;
    };
    for episode in page.items.iter().take(limit) {
        super::show::episode_row(app, ui, episode, None);
    }
}

#[allow(dead_code)]
fn align_right(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.with_layout(Layout::right_to_left(Align::Center), add);
}
