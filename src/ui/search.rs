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
        if seen
            .iter()
            .any(|tile: &super::home::Tile| tile.page == *page)
        {
            continue;
        }
        let px = app.art_px(super::home::TILE_HEIGHT);
        let item = match page {
            Page::Album(id) => app
                .album_pages
                .get(id)
                .and_then(|p| p.album.get())
                .map(|a| (&a.name, &a.uri, &a.images, false)),
            Page::Playlist(id) => app
                .playlist_pages
                .get(id)
                .and_then(|p| p.playlist.get())
                .map(|a| {
                    let own = app.user_id().is_some_and(|user| a.owned_by(user));
                    (&a.name, &a.uri, &a.images, own)
                }),
            Page::Artist(id) => app
                .artist_pages
                .get(id)
                .and_then(|p| p.artist.get())
                .map(|a| (&a.name, &a.uri, &a.images, false)),
            _ => None,
        };
        if let Some((name, uri, images, owned_playlist)) = item {
            seen.push(super::home::Tile {
                image: crate::api::models::pick_image(images, px).map(str::to_string),
                name: name.clone(),
                page: page.clone(),
                uri: Some(uri.clone()),
                liked: false,
                owned_playlist,
                song: None,
            });
            if seen.len() >= 5 {
                break;
            }
        }
    }
    let de = app.locale == crate::i18n::Locale::German;
    // Nothing opened yet: what was played last is as good a way back.
    let title = if seen.is_empty() {
        seen = super::home::tiles_with_art(app, super::home::TILE_HEIGHT, 5);
        gettext(app.locale, "Recently played")
    } else if de {
        "Zuletzt geöffnet".into()
    } else {
        "Recently opened".into()
    };
    if seen.is_empty() {
        return;
    }
    theme::section_title(ui, &app.palette, &title);
    ui.add_space(8.);
    let width = ui.available_width();
    let columns = if width >= 1180.0 {
        5
    } else {
        super::home::quick_access_columns(width)
    };
    // One row, or two where only two stand side by side.
    seen.truncate(if columns < 4 { 4 } else { columns });
    let gap = super::home::TILE_GAP;
    let side = (width - gap * (columns as f32 - 1.0)) / columns as f32;
    ui.scope(|ui| {
        super::home::tile_rows(
            app,
            ui,
            &seen,
            columns,
            vec2(side, super::home::TILE_HEIGHT),
        );
    });
    ui.add_space(26.);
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

/// The genres to start from, each a record of its own: the colour of its
/// sleeve, the colour printed on it, and what is printed. Their number fills
/// every row, whether it holds five, four, two or one.
const GENRES: [(&str, u32, u32, Print); 20] = [
    ("Pop", 0xE8_4A_7F, 0xFF_D9_E4, Print::Sun),
    ("Hip-Hop", 0xE3_B3_2C, 0x2A_1E_08, Print::Blocks),
    ("Rock", 0xC9_2F_35, 0xF8_E4_D8, Print::Stripes),
    ("Electronic", 0x1F_6F_EB, 0xBF_E3_FF, Print::Dots),
    ("House", 0x12_A3_8B, 0xE0_FF_F2, Print::Rings),
    ("Techno", 0x2B_2E_36, 0xE6_E8_EC, Print::Wedges),
    ("Drum and Bass", 0x7C_C8_3A, 0x12_24_0A, Print::Peaks),
    ("R&B", 0x7A_2E_4D, 0xF3_B9_C8, Print::Arches),
    ("Soul", 0xB3_52_3E, 0xFF_E3_B8, Print::Quarters),
    ("Jazz", 0x1D_3F_72, 0xF0_C9_5A, Print::Quarters),
    ("Classical", 0xE9_E0_CF, 0x3A_2F_26, Print::Waves),
    ("Metal", 0x17_18_1B, 0xC8_2B_2B, Print::Peaks),
    ("Indie", 0x3F_8F_A8, 0xFB_EE_C9, Print::Sun),
    ("Folk", 0x5E_73_45, 0xF0_E2_BE, Print::Arches),
    ("Reggae", 0x1E_8A_4C, 0xF6_D2_3E, Print::Stripes),
    ("Latin", 0xD8_38_5E, 0xFF_D1_66, Print::Wedges),
    ("K-Pop", 0xA9_C4_FF, 0x2B_3C_8C, Print::Rings),
    ("Ambient", 0x2A_5C_66, 0xBF_E8_E4, Print::Waves),
    ("Lo-Fi", 0xC9_A9_8C, 0x4A_2F_2A, Print::Blocks),
    ("Soundtracks", 0x25_2B_4A, 0xD6_DC_FF, Print::Dots),
];

/// What is printed on a sleeve.
#[derive(Clone, Copy)]
enum Print {
    Sun,
    Blocks,
    Stripes,
    Dots,
    Rings,
    Wedges,
    Peaks,
    Arches,
    Quarters,
    Waves,
}

/// Tiles that search for a genre, so the page has somewhere to go before
/// anything is typed.
fn genres(app: &mut App, ui: &mut egui::Ui) {
    const GAP: f32 = 12.0;
    let palette = app.palette;
    theme::section_title(ui, &palette, &gettext(app.locale, "Browse by genre"));
    ui.add_space(8.0);
    let width = ui.available_width();
    let columns = match width {
        width if width >= 1180.0 => 5,
        width if width >= 760.0 => 4,
        width if width >= 340.0 => 2,
        _ => 1,
    };
    let side = (width - GAP * (columns as f32 - 1.0)) / columns as f32;
    let height = (side * 0.38).clamp(84.0, 124.0);
    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    for row in GENRES.chunks(columns) {
        ui.horizontal(|ui| {
            for record in row {
                if genre(ui, &palette, record, vec2(side, height)).clicked() {
                    app.actions.push(Action::Search(record.0.to_string()));
                }
            }
        });
    }
}

fn rgb(hex: u32) -> egui::Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    egui::Color32::from_rgb(r, g, b)
}

/// A genre's record: its name, and the sleeve with the disc looking out of
/// it, which slides out under the pointer.
fn genre(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    &(name, sleeve, ink, print): &(&str, u32, u32, Print),
    size: Vec2,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    theme::focus_ring(ui, &response);
    if ui.is_rect_visible(rect) {
        let over = ui.ctx().animate_bool_with_time(
            response.id,
            response.hovered(),
            crate::motion::seconds(ui.ctx(), 0.24),
        );
        let out = crate::motion::ease_out(over);
        // A look without colours prints its sleeves in grey.
        let (sleeve, ink) = if palette.material().plain {
            (egui::Color32::from_gray(58), egui::Color32::from_gray(190))
        } else {
            (rgb(sleeve), rgb(ink))
        };
        let corner = palette.material().cover_radius + 2.0;
        let ground = super::blend(palette.surface, sleeve, 0.16 + 0.10 * over);
        ui.painter().rect_filled(rect, corner, ground);

        let side = (rect.height() - 20.0).min(rect.width() * 0.42);
        let cover = Rect::from_center_size(
            pos2(rect.right() - 12.0 - side / 2.0, rect.center().y),
            Vec2::splat(side),
        );
        let radius = side * 0.47;
        let disc = pos2(
            cover.left() + radius - side * (0.16 + 0.26 * out),
            cover.center().y,
        );
        let painter = ui.painter();
        painter.circle_filled(disc, radius, egui::Color32::from_gray(17));
        for groove in [0.9, 0.76, 0.62] {
            painter.circle_stroke(
                disc,
                radius * groove,
                egui::Stroke::new(1.0, egui::Color32::from_gray(44)),
            );
        }
        painter.circle_filled(disc, radius * 0.36, sleeve);
        painter.circle_filled(disc, radius * 0.07, egui::Color32::from_gray(17));
        painter.rect_filled(cover, 3.0, sleeve);
        print_sleeve(
            &painter.with_clip_rect(cover.intersect(ui.clip_rect())),
            cover,
            (sleeve, ink),
            print,
        );

        let left = rect.left() + 18.0;
        let font = theme::bold(if rect.height() >= 100.0 { 20.0 } else { 17.0 });
        let galley = crate::bidi::layout(
            ui.painter(),
            name,
            font,
            palette.text,
            (cover.left() - side * 0.2 - left).max(0.0),
            2,
            Some(crate::bidi::ELLIPSIS),
        );
        let at = pos2(left, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, palette.text);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Prints a sleeve. The painter is clipped to it, so shapes may run off it.
fn print_sleeve(
    painter: &egui::Painter,
    sleeve: Rect,
    (paper, ink): (egui::Color32, egui::Color32),
    print: Print,
) {
    let side = sleeve.width();
    let at = |x: f32, y: f32| sleeve.min + vec2(x, y) * side;
    let line = |width: f32| egui::Stroke::new(width * side, ink);
    match print {
        Print::Sun => {
            painter.circle_filled(at(0.5, 0.56), 0.30 * side, ink);
            for row in 0..4 {
                let y = 0.60 + 0.075 * row as f32;
                let gap = 0.014 + 0.007 * row as f32;
                let cut = Rect::from_min_max(at(0.0, y), at(1.0, y + gap));
                // The ground shows through the sun as through a blind.
                painter.rect_filled(cut, 0.0, paper);
            }
        }
        Print::Blocks => {
            for (x, y, w, h) in [
                (0.0, 0.0, 0.5, 0.25),
                (0.25, 0.25, 0.25, 0.5),
                (0.75, 0.25, 0.25, 0.25),
                (0.5, 0.75, 0.5, 0.25),
            ] {
                painter.rect_filled(Rect::from_min_max(at(x, y), at(x + w, y + h)), 0.0, ink);
            }
        }
        Print::Stripes => {
            for step in 0..4 {
                let x = 0.30 * step as f32 - 0.1;
                painter.line_segment([at(x - 0.3, 1.1), at(x + 0.5, -0.1)], line(0.11));
            }
        }
        Print::Dots => {
            for row in 0..5 {
                for column in 0..5 {
                    let size = 0.018 + 0.016 * (row + column) as f32 / 1.6;
                    let spot = at(0.14 + 0.18 * column as f32, 0.14 + 0.18 * row as f32);
                    painter.circle_filled(spot, size * side, ink);
                }
            }
        }
        Print::Rings => {
            for ring in 0..4 {
                painter.circle_stroke(
                    at(0.5, 0.5),
                    (0.08 + 0.12 * ring as f32) * side,
                    line(0.045),
                );
            }
        }
        Print::Wedges => {
            for row in 0..3 {
                for column in 0..3 {
                    let (x, y) = (column as f32 / 3.0, row as f32 / 3.0);
                    let third = 1.0 / 3.0;
                    let corners = vec![at(x, y), at(x + third, y), at(x, y + third)];
                    painter.add(egui::Shape::convex_polygon(
                        corners,
                        ink,
                        egui::Stroke::NONE,
                    ));
                }
            }
        }
        Print::Peaks => {
            for row in 0..3 {
                let y = 0.34 + 0.24 * row as f32;
                let points = (0..=6)
                    .map(|step| {
                        let lift = if step % 2 == 0 { 0.08 } else { -0.14 };
                        at(step as f32 / 6.0, y + lift)
                    })
                    .collect::<Vec<_>>();
                painter.add(egui::Shape::line(points, line(0.05)));
            }
        }
        Print::Arches => {
            for arch in 0..3 {
                let reach = (0.42 - 0.14 * arch as f32) * side;
                painter.circle_stroke(at(0.5, 0.78), reach, line(0.06));
            }
            painter.rect_filled(Rect::from_min_max(at(0.0, 0.78), at(1.0, 0.84)), 0.0, ink);
        }
        Print::Quarters => {
            for (x, y, centre) in [
                (0.0, 0.0, (0.0, 0.0)),
                (0.5, 0.0, (1.0, 0.5)),
                (0.0, 0.5, (0.0, 1.0)),
                (0.5, 0.5, (0.5, 0.5)),
            ] {
                let cell = Rect::from_min_max(at(x, y), at(x + 0.5, y + 0.5));
                painter
                    .with_clip_rect(cell.intersect(painter.clip_rect()))
                    .circle_filled(at(centre.0, centre.1), 0.46 * side, ink);
            }
        }
        Print::Waves => {
            for row in 0..5 {
                let y = 0.18 + 0.16 * row as f32;
                let points = (0..=24)
                    .map(|step| {
                        let x = step as f32 / 24.0;
                        let turn = (x * 1.5 + 0.12 * row as f32) * std::f32::consts::TAU;
                        at(x, y + 0.05 * turn.sin())
                    })
                    .collect::<Vec<_>>();
                painter.add(egui::Shape::line(points, line(0.028)));
            }
        }
    }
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
    let columns = page
        .items
        .len()
        .div_ceil(SONG_ROWS)
        .min(song_columns_fitting(ui))
        .clamp(1, 3);
    song_columns(app, ui, "best", &page.items, columns, SONG_ROWS);
}

/// The few liked songs that match, in two columns where they fit.
pub(super) fn liked_hits(
    app: &mut App,
    ui: &mut egui::Ui,
    tracks: &[impl std::borrow::Borrow<crate::api::models::Track>],
) {
    let columns = tracks.len().min(song_columns_fitting(ui)).clamp(1, 2);
    let rows = tracks.len().div_ceil(columns).max(1);
    song_columns(app, ui, "liked", tracks, columns, rows);
}

/// The space between two columns of songs.
const SONG_COLUMN_GAP: f32 = 20.0;

fn song_columns_fitting(ui: &egui::Ui) -> usize {
    let room = ui.available_width() + SONG_INSET;
    ((room + SONG_COLUMN_GAP) / (SONG_COLUMN + SONG_COLUMN_GAP)) as usize
}

/// Songs in `columns` of `rows` each.
fn song_columns(
    app: &mut App,
    ui: &mut egui::Ui,
    salt: &str,
    tracks: &[impl std::borrow::Borrow<crate::api::models::Track>],
    columns: usize,
    rows: usize,
) {
    // The covers stand under the title; only a row's ground reaches further.
    let room = ui.available_width() + SONG_INSET;
    let width = (room - SONG_COLUMN_GAP * (columns as f32 - 1.0)) / columns as f32;
    let area = Rect::from_min_size(
        ui.cursor().min - vec2(SONG_INSET, 0.0),
        vec2(room, ui.available_height()),
    );
    let builder = egui::UiBuilder::new()
        .id_salt(salt)
        .max_rect(area)
        .layout(Layout::left_to_right(Align::Min));
    // A child of its own: what follows must not start at the inset.
    let left = ui.cursor().left();
    let mut child = ui.new_child(builder);
    child.spacing_mut().item_spacing.x = SONG_COLUMN_GAP;
    for (column, tracks) in tracks.chunks(rows).take(columns).enumerate() {
        child.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = SONG_GAP;
            for (row, track) in tracks.iter().enumerate() {
                song(app, ui, column * rows + row, track.borrow(), false);
            }
        });
    }
    let used = child.min_rect();
    let used = used.with_min_x(left.min(used.right()));
    ui.advance_cursor_after_rect(used);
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
    let context_here = app.playing_context().as_deref() == Some(artist.uri.as_str());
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
    let context_here = app.playing_context().as_deref() == Some(album.uri.as_str());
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
    let context_here = app.playing_context().as_deref() == Some(playlist.uri.as_str());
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
