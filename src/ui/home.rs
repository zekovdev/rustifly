//! The Home page.

use std::sync::Arc;

use egui::{CornerRadius, Rect, Sense, Vec2, pos2, vec2};

use crate::api::models::{Episode, PlayableItem, Playlist, Show, pick_image};
use crate::app::App;
use crate::i18n::gettext;
use crate::model::{Action, Loadable, Page, RowContext, TopPeriod};
use crate::theme::{self, Icon};

use super::widgets::{self, TrackRow};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    if !app.network_reachable {
        let space = ((ui.available_height() - 160.0) / 2.0).max(48.0);
        ui.add_space(space);
        ui.vertical_centered(|ui| {
            theme::icon(ui, Icon::WifiOff, 54.0, palette.dim);
            ui.add_space(16.0);
            theme::text(
                ui,
                gettext(app.locale, "You're offline"),
                theme::bold(28.0),
                palette.text,
            );
            ui.add_space(8.0);
            theme::text(
                ui,
                gettext(
                    app.locale,
                    "Rustifly will reconnect automatically when your connection returns.",
                ),
                theme::regular(14.0),
                palette.secondary,
            );
        });
        return;
    }
    let short = ui.ctx().content_rect().height() < 660.0;
    ui.add_space(if short { 0.0 } else { 6.0 });
    let greeting = crate::util::greeting(app.locale);
    let size = if short || ui.available_width() < 520.0 {
        28.0
    } else {
        34.0
    };
    theme::text(ui, greeting.as_ref(), theme::bold(size), palette.text);
    ui.add_space(if short { 4.0 } else { 8.0 });
    let part = parts(app, ui);
    ui.add_space(if short { 8.0 } else { 14.0 });
    // Another part's shelves come up softly instead of jumping in.
    let came = crate::motion::entrance(ui.ctx(), egui::Id::unique(("home-part", part)), 0.28);
    ui.scope(|ui| {
        ui.multiply_opacity(came);
        ui.add_space((1.0 - came) * 10.0);
        if part == Part::Podcasts {
            podcasts(app, ui);
            return;
        }
        let mut recent = Vec::new();
        let layout = ShelfLayout::new(ui, app.locale, app.settings.tracklist_compact);
        for id in app.studio.order() {
            if app.studio.hidden.contains(&id) {
                continue;
            }
            match id {
                0 => {
                    recent = quick_access(app, ui);
                    ui.add_space(16.0);
                }
                1 if app.settings.home.made_for_you.visible => {
                    layout.draw(ui, "mixes", shelf_key(&app.home.made_for_you), |ui| {
                        made_for_you(app, ui, &recent)
                    });
                    layout.draw(ui, "top-mixes", shelf_key(&app.home.top_mixes), |ui| {
                        top_mixes(app, ui)
                    });
                    local_mix(app, ui);
                }
                2 => layout.draw(ui, "releases", shelf_key(&app.home.new_releases), |ui| {
                    new_releases(app, ui)
                }),
                3 => layout.draw(ui, "recent", shelf_key(&app.home.recently_played), |ui| {
                    recently_played(app, ui)
                }),
                4 if part == Part::All => podcasts(app, ui),
                5 => layout.draw(ui, "artists", shelf_key(&app.home.top_artists), |ui| {
                    top_artists(app, ui)
                }),
                6 => layout.draw(ui, "tracks", shelf_key(&app.home.top_tracks), |ui| {
                    top_tracks(app, ui)
                }),
                7 if app.settings.home.recommendations.visible => {
                    layout.draw(ui, "picks", shelf_key(&app.home.recommendations), |ui| {
                        recommendations(app, ui)
                    })
                }
                _ => {}
            }
        }
    });
}

// Keep measured shelves on either side of the viewport in the scroll
// geometry. A single child per shelf also keeps downstream IDs stable.
struct ShelfLayout {
    key: egui::Id,
    skip_below: f32,
    skip_above: f32,
}

fn shelf_key<T>(items: &Loadable<Vec<T>>) -> Option<(usize, usize)> {
    items.get().map(|v| (v.as_ptr() as usize, v.len()))
}

impl ShelfLayout {
    fn new(ui: &egui::Ui, locale: crate::i18n::Locale, compact: bool) -> Self {
        let interactive = ui.ctx().has_accesskit_node(ui.unique_id())
            || egui::Popup::is_any_open(ui.ctx())
            || ui.memory(|m| m.focused().is_some())
            || ui.input(|i| !i.keys_down.is_empty() || i.pointer.any_down());
        Self {
            key: egui::Id::unique((
                ui.available_width().to_bits(),
                ui.ctx().pixels_per_point().to_bits(),
                locale as u32,
                compact,
            )),
            skip_above: if interactive {
                f32::NEG_INFINITY
            } else {
                ui.clip_rect().top() - 80.0
            },
            skip_below: if interactive {
                f32::INFINITY
            } else {
                ui.clip_rect().bottom() + 80.0
            },
        }
    }

    fn draw(
        &self,
        ui: &mut egui::Ui,
        name: &'static str,
        data: Option<(usize, usize)>,
        draw: impl FnOnce(&mut egui::Ui),
    ) {
        let id = egui::Id::unique(("home-shelf", name));
        let key = self.key.with(data);
        let y = ui.cursor().min.y;
        if data.is_some()
            && let Some((saved, height)) = ui.data(|d| d.get_temp::<(egui::Id, f32)>(id))
            && saved == key
            && (y > self.skip_below || y + height < self.skip_above)
        {
            ui.skip_ahead_auto_ids(1);
            ui.add_space(height);
            return;
        }
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(name));
        draw(&mut child);
        let height = child.cursor().min.y - y;
        drop(child);
        ui.add_space(height);
        if data.is_some() {
            ui.data_mut(|d| *d.get_temp_mut_or(id, (key, height)) = (key, height));
        }
    }
}

/// What Home shows: everything, or one kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Part {
    #[default]
    All,
    Music,
    Podcasts,
}

/// The choice of what Home shows.
fn parts(app: &App, ui: &mut egui::Ui) -> Part {
    let palette = app.palette;
    let id = egui::Id::unique("home-part-shown");
    let part: Part = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    let all = crate::i18n::pgettext(app.locale, "filter", "All");
    let music = gettext(app.locale, "Music");
    let podcasts = gettext(app.locale, "Podcasts");
    let has_podcasts = !app.home.podcasts.is_empty();
    let mut options: Vec<(Part, &str)> = vec![(Part::All, &all), (Part::Music, &music)];
    if has_podcasts {
        options.push((Part::Podcasts, &podcasts));
    }
    let picked = widgets::chips(ui, &palette, &options, part);
    if let Some(picked) = picked {
        ui.data_mut(|data| data.insert_temp(id, picked));
    }
    let part = picked.unwrap_or(part);
    if part == Part::Podcasts && !has_podcasts {
        return Part::All;
    }
    part
}

struct Tile {
    image: Option<String>,
    name: String,
    page: Page,
    uri: Option<String>,
    liked: bool,
    owned_playlist: bool,
    /// A song played on its own, which the tile plays and whose menu it
    /// offers, rather than a playlist, album or artist.
    song: Option<TileSong>,
}

/// Tiles are built and painted in the same pass. Keep just the source
/// index until a menu actually needs an owned track.
#[derive(Clone, Copy)]
enum TileSong {
    Recent(usize),
    Recommendation(usize),
}

impl TileSong {
    fn get(self, app: &App) -> Option<&crate::api::models::Track> {
        match self {
            Self::Recent(i) => Some(&app.home.recently_played.get()?.get(i)?.track),
            Self::Recommendation(i) => app.home.recommendations.get()?.get(i),
        }
    }
}

/// The height of a quick-access tile, and so the side of its cover.
const TILE_HEIGHT: f32 = 72.0;
const TILE_GAP: f32 = 8.0;
/// The space between a tile's edge and its cover.
const TILE_INSET: f32 = 6.0;
/// How many quick-access tiles Home shows: the last thing played, large,
/// and two columns of three beside it.
const TILES: usize = 10;
const TILE_ROWS: usize = 3;
/// The narrowest page that has room for the large one.
const FEATURE_MIN: f32 = 640.0;

/// What was played most recently, as Spotify's Home shows it: the playlists,
/// albums, artists and podcasts songs were played from, Liked Songs, and
/// songs played on their own, newest first (#942). Until Spotify's play
/// history arrives, or when it holds fewer, Liked Songs and the first
/// playlists in the Library fill the rest.
fn quick_access_tiles(app: &App) -> Vec<Tile> {
    tiles_with_art(app, TILE_HEIGHT, TILES)
}

fn tiles_with_art(app: &App, width: f32, count: usize) -> Vec<Tile> {
    let tile_art = app.art_px(width);
    let collection = app
        .user
        .as_ref()
        .map(|user| crate::link::liked_songs_uri(&user.id));
    let liked_tile = || Tile {
        image: None,
        name: gettext(app.locale, "Liked Songs").into_owned(),
        page: Page::LikedSongs,
        uri: collection.clone(),
        liked: true,
        owned_playlist: false,
        song: None,
    };
    let playlist_tile = |playlist: &Playlist| Tile {
        image: pick_image(&playlist.images, tile_art).map(str::to_string),
        name: playlist.name.clone(),
        page: Page::Playlist(playlist.id.clone()),
        uri: Some(playlist.uri.clone()),
        liked: false,
        owned_playlist: app.user_id().is_some_and(|id| playlist.owned_by(id)),
        song: None,
    };
    let mut tiles: Vec<Tile> = Vec::with_capacity(count + 1);
    for (index, play) in app
        .home
        .recently_played
        .get()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if tiles.len() == count {
            break;
        }
        let track = &play.track;
        let context = play.context.as_ref().map(|context| context.uri.as_str());
        // Long listening sessions often repeat one playlist or album. Avoid
        // resolving it and allocating its strings again on every frame.
        if let Some(uri) = context
            && (uri.starts_with("spotify:playlist:")
                || uri.starts_with("spotify:album:")
                || uri.starts_with("spotify:artist:")
                || uri.starts_with("spotify:show:"))
            && tiles.iter().any(|tile| tile.uri.as_deref() == Some(uri))
        {
            continue;
        }
        let tile = match context.map(|uri| (uri, uri.rsplit(':').next().unwrap_or(""))) {
            Some((uri, _)) if uri.ends_with(":collection") => Some(liked_tile()),
            Some((uri, id)) if uri.starts_with("spotify:playlist:") => {
                app.known_playlist(id).map(playlist_tile)
            }
            Some((uri, id)) if uri.starts_with("spotify:album:") => app
                .known_album(id)
                .or(track.album.as_ref().filter(|album| album.id == id))
                .map(|album| Tile {
                    image: pick_image(&album.images, tile_art).map(str::to_string),
                    name: album.name.clone(),
                    page: Page::Album(album.id.clone()),
                    uri: Some(uri.to_string()),
                    liked: false,
                    owned_playlist: false,
                    song: None,
                }),
            Some((uri, id)) if uri.starts_with("spotify:artist:") => {
                app.known_artist(id).map(|artist| Tile {
                    image: pick_image(&artist.images, tile_art).map(str::to_string),
                    name: artist.name.clone(),
                    page: Page::Artist(artist.id.clone()),
                    uri: Some(uri.to_string()),
                    liked: false,
                    owned_playlist: false,
                    song: None,
                })
            }
            Some((uri, id)) if uri.starts_with("spotify:show:") => {
                app.known_show(id).map(|show| Tile {
                    image: pick_image(&show.images, tile_art).map(str::to_string),
                    name: show.name.clone(),
                    page: Page::Show(show.id.clone()),
                    uri: Some(uri.to_string()),
                    liked: false,
                    owned_playlist: false,
                    song: None,
                })
            }
            // A song played on its own, or from somewhere Home cannot name.
            _ => track
                .album
                .as_ref()
                .filter(|album| !album.id.is_empty())
                .map(|album| Tile {
                    image: track.image(tile_art).map(str::to_string),
                    name: track.name.clone(),
                    page: Page::Album(album.id.clone()),
                    uri: Some(track.uri.clone()),
                    liked: false,
                    owned_playlist: false,
                    song: Some(TileSong::Recent(index)),
                }),
        };
        if let Some(tile) = tile
            && !tiles.iter().any(|existing| existing.page == tile.page)
        {
            tiles.push(tile);
        }
    }
    if tiles.len() == count {
        return tiles;
    }
    let library = app.library.playlists.get().into_iter().flatten();
    let repeated = |p: &&Playlist| {
        app.settings.home.made_for_you.visible
            && [&app.home.made_for_you, &app.home.top_mixes]
                .into_iter()
                .any(|rows| {
                    rows.get()
                        .is_some_and(|group| group.iter().any(|other| other.id == p.id))
                })
    };
    let ordered = library
        .clone()
        .filter(|p| !repeated(p))
        .chain(library.filter(repeated));
    for tile in std::iter::once(liked_tile()).chain(ordered.map(playlist_tile)) {
        if !tiles.iter().any(|existing| existing.page == tile.page) {
            tiles.push(tile);
            if tiles.len() == count {
                break;
            }
        }
    }
    tiles
}

fn quick_access_columns(width: f32) -> usize {
    if width >= 4.0 * 216.0 + 3.0 * TILE_GAP {
        4
    } else if width >= 2.0 * 200.0 + TILE_GAP {
        2
    } else {
        1
    }
}

/// Keep the current selection under the pointer. The rotating choice
/// comes only from the recommendation shelf the listener enabled.
fn spotlight(app: &App, ui: &egui::Ui, rect: Rect) -> Option<Tile> {
    if !app.settings.home.recommendations.visible {
        return None;
    }
    let tracks = app.home.recommendations.get()?;
    let px = app.art_px(rect.width());
    // At most twelve choices. Keep the ranking on the stack, using the
    // source index both for lookup and to preserve the order of ties.
    let mut ranked = [(0usize, false, std::cmp::Reverse(0usize)); 12];
    let mut count = 0;
    for (index, _) in tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            t.uri.starts_with("spotify:track:")
                && t.is_playable != Some(false)
                && (app.settings.allow_explicit || !t.explicit)
                && t.album.as_ref().is_some_and(|a| !a.id.is_empty())
                && t.image(px).is_some()
        })
        .take(ranked.len())
    {
        ranked[count].0 = index;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    let candidates = &mut ranked[..count];
    let id = egui::Id::unique("home-spotlight");
    // Rank the first card by artists heard around this hour, without
    // putting a song that just finished straight back in the spotlight.
    let plays = app.plays.plays();
    if !plays.is_empty() {
        let hour = jiff::ZonedDateTime::now().hour();
        let key = id.with((
            hour,
            plays.len(),
            plays.first().and_then(|play| play.played_at.as_deref()),
            &plays[0].track.uri,
        ));
        type ArtistCounts = Arc<std::collections::HashMap<String, usize>>;
        let slot = id.with("artists");
        let cached = ui.data(|d| d.get_temp::<(egui::Id, ArtistCounts)>(slot));
        let artists = match cached {
            Some((saved, counts)) if saved == key => counts,
            _ => {
                let mut counts = std::collections::HashMap::<String, usize>::new();
                let zone = jiff::tz::TimeZone::system();
                for play in plays.iter().take(120) {
                    let Some(at) = play
                        .played_at
                        .as_deref()
                        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
                    else {
                        continue;
                    };
                    let offset = at.to_zoned_datetime(zone.clone()).hour().abs_diff(hour);
                    if offset.min(24 - offset) <= 2
                        && let Some(a) = play.track.artists.first()
                    {
                        *counts.entry(a.name.clone()).or_default() += 1;
                    }
                }
                let counts = Arc::new(counts);
                ui.data_mut(|d| d.insert_temp(slot, (key, Arc::clone(&counts))));
                counts
            }
        };
        for (index, seen, rank) in candidates.iter_mut() {
            let t = &tracks[*index];
            let recent = plays.iter().take(25).any(|p| p.track.uri == t.uri);
            let weight = t
                .artists
                .first()
                .and_then(|a| artists.get(&a.name))
                .copied()
                .unwrap_or_default();
            *seen = recent;
            *rank = std::cmp::Reverse(weight);
        }
        candidates.sort_unstable_by_key(|&(index, seen, rank)| (seen, rank, index));
    }
    let (now, focused) = ui.input(|i| (i.time, i.focused));
    let (mut slot, mut since) = ui
        .data(|d| d.get_temp::<(usize, f64)>(id))
        .unwrap_or((0, now));
    let visible = focused && ui.is_rect_visible(rect) && app.motion_fps().is_some();
    if visible && !app.motion.reduced() && candidates.len() > 1 {
        if ui.rect_contains_pointer(rect) || egui::Popup::is_any_open(ui.ctx()) {
            since = now;
        } else if now - since >= 24.0 {
            slot = slot.wrapping_add(1);
            since = now;
        }
        // Warm the next full-resolution texture before the crossfade.
        let warm = now - since >= 22.0;
        if warm {
            let next = candidates[slot.wrapping_add(1) % candidates.len()].0;
            if let Some(url) = tracks[next].image(px) {
                let _ = widgets::cover_copy(ui, url, rect.size(), Some(app.backend.art()));
            }
        }
        let deadline = if warm { 24.0 } else { 22.0 };
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(
                (since + deadline - now).max(0.001),
            ));
    }
    ui.data_mut(|d| *d.get_temp_mut_or(id, (slot, since)) = (slot, since));
    let index = candidates[slot % candidates.len()].0;
    let track = &tracks[index];
    Some(Tile {
        image: track.image(px).map(str::to_string),
        name: track.name.clone(),
        page: Page::Album(track.album.as_ref()?.id.clone()),
        uri: Some(track.uri.clone()),
        liked: false,
        owned_playlist: false,
        song: Some(TileSong::Recommendation(index)),
    })
}

fn quick_access(app: &mut App, ui: &mut egui::Ui) -> Vec<Page> {
    let available = ui.available_width();
    use crate::studio::HomeView;
    match app.studio.home_view {
        HomeView::Focus => {
            let height = (ui.ctx().content_rect().width() * 0.25).clamp(250., 390.);
            let size = vec2(available, height);
            let bounds = Rect::from_min_size(ui.cursor().min, size);
            if let Some(feature) =
                spotlight(app, ui, bounds).or_else(|| tiles_with_art(app, available, 1).pop())
            {
                tile(app, ui, &feature, size, true);
                return vec![feature.page];
            }
            return Vec::new();
        }
        HomeView::Compact => {
            let tiles = tiles_with_art(app, 60., 6);
            let cols = quick_access_columns(available).min(3);
            let width = (available - TILE_GAP * (cols as f32 - 1.)) / cols as f32;
            tile_rows(app, ui, &tiles, cols, vec2(width, 60.));
            return tiles.into_iter().map(|t| t.page).collect();
        }
        HomeView::Quick => {}
    }
    let mut tiles = if available < FEATURE_MIN {
        tiles_with_art(app, TILE_HEIGHT, 6)
    } else {
        quick_access_tiles(app)
    };
    let tile_height = if ui.ctx().content_rect().height() < 660.0 {
        60.0
    } else if available >= FEATURE_MIN {
        TILE_HEIGHT + 6.0
    } else {
        TILE_HEIGHT
    };
    let size = |columns: usize, width: f32| {
        vec2(
            (width - TILE_GAP * (columns as f32 - 1.0)) / columns as f32,
            tile_height,
        )
    };
    if available < FEATURE_MIN {
        let columns = quick_access_columns(available).min(2);
        tiles.truncate(6);
        tile_rows(app, ui, &tiles, columns, size(columns, available));
        return tiles.into_iter().map(|t| t.page).collect();
    }
    let height = TILE_ROWS as f32 * tile_height + (TILE_ROWS as f32 - 1.0) * TILE_GAP;
    let feature = (available * 0.46).clamp(264.0, 650.0);
    let bounds = Rect::from_min_size(ui.cursor().min, vec2(feature, height));
    let featured = spotlight(app, ui, bounds);
    // The same tile, with a picture large enough for its place.
    if let Some(pick) = featured {
        tiles.retain(|t| t.uri != pick.uri);
        tiles.insert(0, pick);
    } else if let Some(first) = tiles_with_art(app, feature, 1).pop() {
        tiles[0] = first;
    }
    let mut visible = 1;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        tile(app, ui, &tiles[0], vec2(feature, height), true);
        ui.vertical(|ui| {
            let room = ui.available_width();
            // A third column where two would be mostly empty.
            let columns = if room >= 840.0 {
                3
            } else {
                quick_access_columns(room).min(2)
            };
            let shown = (columns * TILE_ROWS + 1).min(tiles.len());
            visible = shown;
            tile_rows(app, ui, &tiles[1..shown], columns, size(columns, room));
        });
    });
    tiles.into_iter().take(visible).map(|t| t.page).collect()
}

fn tile_rows(app: &mut App, ui: &mut egui::Ui, tiles: &[Tile], columns: usize, size: Vec2) {
    ui.spacing_mut().item_spacing = Vec2::splat(TILE_GAP);
    for row in tiles.chunks(columns) {
        ui.horizontal(|ui| {
            for entry in row {
                tile(app, ui, entry, size, false);
            }
        });
    }
}

/// One thing to go back to: a row with its cover, or, as `feature`, its
/// picture filling the place, with its name over the picture's foot.
fn tile(app: &mut App, ui: &mut egui::Ui, tile: &Tile, size: Vec2, feature: bool) {
    let palette = app.palette;
    let Tile {
        image,
        name,
        page,
        uri,
        liked,
        owned_playlist,
        song,
    } = tile;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name.as_str())
    });
    theme::focus_ring(ui, &response);
    if let Some(uri) = uri
        .as_deref()
        .filter(|uri| crate::util::uri_kind(uri) == Some("album"))
    {
        widgets::set_album_drag(ui.ctx(), &response, uri, name, image.as_deref());
    }
    if ui.is_rect_visible(rect) {
        let hovered = ui.rect_contains_pointer(rect);
        let hover = ui
            .ctx()
            .animate_bool(response.id.with("tile-hover"), hovered);
        let context_here = if song.is_some() {
            uri.as_deref().is_some_and(|uri| app.showing_uri(uri))
        } else {
            uri.is_some() && app.playing_context().as_deref() == uri.as_deref()
        };
        let playing_here = context_here && app.believed_playing();
        let picture = |ui: &egui::Ui, at: Rect, radius: f32| {
            if *liked {
                super::sidebar::liked_cover(ui, at, radius);
            } else {
                widgets::paint_cover_with_thumbnail(
                    ui,
                    &palette,
                    widgets::CoverSources {
                        requested: image.as_deref(),
                        sample_size: Some(Vec2::splat(rect.height() - 2.0 * TILE_INSET)),
                        ..Default::default()
                    },
                    at,
                    radius,
                    Icon::Music,
                    Some(app.backend.art()),
                );
            }
        };
        let (text_rect, button, text, font) = if feature {
            // Only the painting moves. The original tile owns the pointer,
            // including when it crosses the play button.
            let rest_size = rect.size();
            let rect = widgets::lifted_card(rect, hover);
            let corner = (palette.material().cover_radius * 1.25).round();
            let edge = corner as u8;
            widgets::paint_shadow(ui, &palette, rect, corner);
            if *liked {
                picture(ui, rect, corner);
            } else {
                widgets::playing_cover_sized(
                    ui,
                    &palette,
                    app.backend.art(),
                    "home-feature",
                    image.as_deref(),
                    (rect, rest_size),
                    corner,
                );
            }
            // Two sheets of shade, so the words read on any picture.
            let foot = Rect::from_min_max(pos2(rect.left(), rect.bottom() - corner), rect.max);
            let shade = |alpha: u8| egui::Color32::from_rgba_unmultiplied(8, 6, 12, alpha);
            widgets::paint_vertical_gradient(
                ui,
                Rect::from_min_max(pos2(rect.left(), rect.center().y - 40.0), foot.right_top()),
                shade(0),
                shade(226),
            );
            ui.painter().rect_filled(
                foot,
                CornerRadius {
                    sw: edge,
                    se: edge,
                    ..CornerRadius::ZERO
                },
                shade(226),
            );
            let label = if let Some(track) = song.and_then(|source| source.get(app)) {
                let caption = gettext(app.locale, "Recommended for you");
                let tag = ui.painter().layout_no_wrap(
                    caption.into_owned(),
                    theme::semibold(12.0),
                    egui::Color32::WHITE,
                );
                let tag_rect =
                    Rect::from_min_size(rect.min + vec2(15.0, 15.0), tag.size() + vec2(23.0, 12.0));
                if tag_rect.width() <= rect.width() - 30.0 {
                    ui.painter().rect_filled(tag_rect, 8.0, shade(162));
                    ui.painter()
                        .galley(tag_rect.min + vec2(11.5, 6.0), tag, egui::Color32::WHITE);
                }
                std::borrow::Cow::Owned(track.artist_names())
            } else {
                gettext(
                    app.locale,
                    if playing_here {
                        "Now playing"
                    } else {
                        "Recently played"
                    },
                )
            };
            crate::bidi::paint_line(
                ui.painter(),
                rect.left() + 20.0,
                rect.right() - 80.0,
                rect.bottom() - 24.0,
                &label,
                theme::medium(14.0),
                egui::Color32::from_white_alpha(222),
            );
            let button =
                Rect::from_center_size(rect.right_bottom() - vec2(42.0, 42.0), Vec2::splat(48.0));
            (
                Rect::from_min_max(
                    pos2(rect.left() + 20.0, rect.bottom() - 62.0),
                    pos2(button.left() - 12.0, rect.bottom() - 32.0),
                ),
                button,
                egui::Color32::WHITE,
                theme::bold(25.0),
            )
        } else {
            let corner = palette.material().cover_radius;
            ui.painter().rect_filled(
                rect,
                corner,
                palette.surface.lerp_to_gamma(palette.surface_active, hover),
            );
            let cover = Rect::from_min_size(
                rect.min + Vec2::splat(TILE_INSET),
                Vec2::splat(rect.height() - 2.0 * TILE_INSET),
            );
            picture(ui, cover.expand(1.75 * hover), (corner - 2.0).max(2.0));
            (
                Rect::from_min_max(
                    pos2(cover.right() + 12.0, rect.top()),
                    pos2(rect.right() - 12.0, rect.bottom()),
                ),
                Rect::from_center_size(cover.center(), Vec2::splat(38.0)),
                palette.text,
                theme::semibold(15.0),
            )
        };
        let galley = crate::bidi::layout(
            ui.painter(),
            name,
            font,
            text,
            text_rect.width().max(0.0),
            1,
            Some(crate::bidi::ELLIPSIS),
        );
        if galley.elided {
            response.clone().on_hover_text(name);
        }
        let pos = crate::bidi::galley_pos(text_rect, &galley)
            + vec2(0.0, (text_rect.height() - galley.size().y) / 2.0);
        ui.painter()
            .with_clip_rect(text_rect)
            .galley(pos, galley, text);
        if (hovered || feature)
            && let Some(uri) = uri
        {
            let (fill, fill_hover, ink) = if feature {
                let dark = palette.skin.palette(true);
                (dark.accent, dark.accent_hover, dark.on_accent)
            } else {
                (palette.accent, palette.accent_hover, palette.on_accent)
            };
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(button).layout(
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
            ));
            if !feature {
                child.multiply_opacity(hover.max(0.05));
            }
            if theme::circle_button(
                &mut child,
                if playing_here {
                    Icon::PauseFilled
                } else {
                    Icon::PlayFilled
                },
                button.width(),
                fill,
                fill_hover,
                ink,
                &gettext(app.locale, if playing_here { "Pause" } else { "Play" }),
            )
            .clicked()
            {
                if context_here {
                    app.actions.push(Action::TogglePlay);
                } else if song.is_some() {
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
    if response.clicked() {
        app.actions.push(Action::Open(page.clone()));
    }
    if !liked && let Some(uri) = uri {
        crate::theme::menu()
            .id(ui.make_persistent_id(("quick-access-menu", uri)))
            .show_context(&response, |ui| {
                match song.and_then(|source| source.get(app)).cloned() {
                    Some(track) => {
                        widgets::item_menu(ui, app, &PlayableItem::Track(track), None, None)
                    }
                    None => {
                        let owned = match page {
                            Page::Playlist(id) if *owned_playlist => {
                                app.known_playlist(id).cloned()
                            }
                            _ => None,
                        };
                        widgets::context_menu_items(ui, app, uri, name, owned.as_ref())
                    }
                }
            });
    }
}

/// Renders session Home cards or approximate fallback cards in the same shelf.
fn made_for_you(app: &mut App, ui: &mut egui::Ui, recent: &[Page]) {
    let palette = app.palette;
    // Keep only the display order. Artwork, owners and descriptions stay in
    // Home until a context menu actually needs an owned playlist.
    let (mut playlists, loading, failure) = match &app.home.made_for_you {
        Loadable::Loaded(items) => ((0..items.len()).collect::<Vec<_>>(), false, None),
        Loadable::Loading | Loadable::NotLoaded => (Vec::new(), true, None),
        Loadable::Failed(error) => (Vec::new(), false, Some(error.clone())),
    };
    let repeated = |index: &usize| {
        let Some(p) = app
            .home
            .made_for_you
            .get()
            .and_then(|list| list.get(*index))
        else {
            return false;
        };
        recent
            .iter()
            .any(|row| matches!(row,Page::Playlist(id) if *id==p.id))
    };
    if playlists.iter().filter(|p| !repeated(p)).count() >= 3 {
        playlists.retain(|p| !repeated(p));
    } else {
        playlists.sort_by_key(repeated);
    }
    if playlists.is_empty() && !loading && failure.is_none() {
        return;
    }
    widgets::shelf(
        ui,
        &palette,
        app.locale,
        "made-for-you",
        &gettext(app.locale, "Made for you"),
        |ui| {
            if playlists.is_empty() && loading {
                widgets::skeleton_cards(ui, &palette, app.locale, 7, false);
            } else if playlists.is_empty()
                && let Some(message) = &failure
            {
                widgets::error_row(ui, app, message, Some(Page::Home));
            }
            playlist_cards(app, ui, "home-made_for_you-menu", &playlists, |home| {
                &home.made_for_you
            });
        },
    );
}

/// Only materialise the selected period. Keep a single result even when
/// listeners change periods repeatedly. Never address a cache by title.
fn local_mix(app: &mut App, ui: &mut egui::Ui) {
    if app.studio.private
        || app.studio.songs.is_empty()
        || app.studio.timeline.is_empty()
        || app.user_id().is_none()
    {
        return;
    }
    let de = app.locale == crate::i18n::Locale::German;
    let id = ui.scope_id().with("personal-period");
    let mut days = ui.data(|d| d.get_temp::<i32>(id)).unwrap_or(30);
    theme::section_title(
        ui,
        &app.palette,
        if de {
            "Dein Mix · Lokaler Verlauf"
        } else {
            "Your mix · Local history"
        },
    );
    ui.horizontal_wrapped(|ui| {
        for period in [7, 30, 180] {
            let label = if de {
                format!("{period} Tage")
            } else {
                format!("{period} days")
            };
            if theme::tab_button(ui, None, &label, days == period).clicked() {
                days = period;
                ui.data_mut(|d| d.insert_temp(id, days));
            }
        }
        let date = jiff::ZonedDateTime::now().date();
        let key = egui::Id::unique((
            app.user_id(),
            date,
            days,
            app.studio.mix_stamp(),
            app.studio.timeline.front(),
            app.studio.timeline.len(),
        ));
        let cached = ui.data(|d| d.get_temp::<(egui::Id, Arc<Vec<String>>)>(id.with("tracks")));
        let songs = match cached {
            Some((stamp, titles)) if stamp == key => titles,
            _ => {
                let titles = Arc::new(app.studio.personal_mix(date, days));
                ui.data_mut(|d| d.insert_temp(id.with("tracks"), (key, titles.clone())));
                titles
            }
        };
        if songs.is_empty() {
            ui.weak(if de {
                "Noch keine Wiedergaben in diesem Zeitraum"
            } else {
                "No plays in this period yet"
            });
            return;
        }
        let play = if de {
            format!("Abspielen · {}", songs.len())
        } else {
            format!("Play · {}", songs.len())
        };
        if theme::pill_button(ui, &app.palette, &play, true).clicked() {
            app.actions.push(Action::PlayUris {
                uris: (*songs).clone(),
                index: 0,
            });
        }
        if theme::tab_button(
            ui,
            None,
            if de {
                "Als Playlist speichern"
            } else {
                "Save as playlist"
            },
            false,
        )
        .clicked()
        {
            let name = if de {
                format!("Rustifly · {days} Tage")
            } else {
                format!("Rustifly · {days} days")
            };
            app.actions.push(Action::CreatePlaylist {
                name,
                public: false,
                add_uris: (*songs).clone(),
            });
        }
    });
    ui.add_space(16.);
}

fn top_mixes(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let Some(items) = app.home.top_mixes.get() else {
        return;
    };
    let already = app.home.made_for_you.get();
    let playlists: Vec<_> = (0..items.len())
        .filter(|&i| !already.is_some_and(|list| list.iter().any(|other| other.id == items[i].id)))
        .collect();
    if playlists.is_empty() {
        return;
    }
    widgets::shelf(
        ui,
        &palette,
        app.locale,
        "top-mixes",
        &gettext(app.locale, "Your top mixes"),
        |ui| {
            playlist_cards(app, ui, "home-top_mixes-menu", &playlists, |home| {
                &home.top_mixes
            })
        },
    );
}

/// The latest releases from followed artists. A card opens its release;
/// the title opens the page that plays all their songs, newest first.
fn new_releases(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let (albums, loading, failure) = match &app.home.new_releases {
        Loadable::Loaded(albums) => (albums.len(), false, None),
        Loadable::Loading | Loadable::NotLoaded => (0, true, None),
        Loadable::Failed(error) => (0, false, Some(error.clone())),
    };
    if albums == 0 && !loading && failure.is_none() {
        return;
    }
    let open = widgets::linked_shelf(
        ui,
        &palette,
        app.locale,
        "new-releases",
        &gettext(app.locale, "New releases"),
        |ui| {
            if albums == 0 && loading {
                widgets::loading_row(ui, &palette, app.locale);
            } else if albums == 0
                && let Some(message) = &failure
            {
                widgets::error_row(ui, app, message, Some(Page::Home));
            }
            let context = app.playing_context_uri();
            for index in 0..albums {
                release_card(app, ui, index, context.as_deref());
            }
        },
    );
    if open {
        app.actions.push(Action::Open(Page::NewReleases));
    }
}

fn release_card(app: &mut App, ui: &mut egui::Ui, index: usize, context: Option<&str>) {
    let Some(album) = app.home.new_releases.get().and_then(|rows| rows.get(index)) else {
        return;
    };
    let artists =
        crate::api::models::join_names(album.artists.iter().map(|artist| artist.name.as_str()));
    let subtitle = if artists.is_empty() {
        album.kind_label(app.locale).into_owned()
    } else {
        format!("{} • {artists}", album.kind_label(app.locale))
    };
    let context_here = context == Some(album.uri.as_str());
    let playing_here = context_here && app.believed_playing();
    let card_art = app.art_px(widgets::CARD_ART);
    let card = widgets::card(
        ui,
        app,
        pick_image(&album.images, card_art),
        &album.name,
        &subtitle,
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
        .id(ui.make_persistent_id(("home-new-releases-menu", &album.uri)))
        .show_context(&card.response, |ui| {
            if let Some(album) = app.home.new_releases.get().and_then(|rows| rows.get(index)) {
                let (uri, name) = (album.uri.clone(), album.name.clone());
                widgets::context_menu_items(ui, app, &uri, &name, None);
            }
        });
}

fn playlist_cards(
    app: &mut App,
    ui: &mut egui::Ui,
    menu: &str,
    playlists: &[usize],
    source: fn(&crate::model::HomeData) -> &Loadable<Vec<Playlist>>,
) {
    let context = app.playing_context_uri();
    let card_art = app.art_px(widgets::CARD_ART);
    for &index in playlists {
        let Some(playlist) = source(&app.home).get().and_then(|rows| rows.get(index)) else {
            continue;
        };
        let subtitle = playlist
            .description
            .as_deref()
            .map(crate::util::strip_html)
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| {
                // Translators: {owner} is the name of the playlist's owner.
                gettext(app.locale, "By {owner}").replace("{owner}", playlist.owner_name())
            });
        let context_here = context.as_deref() == Some(playlist.uri.as_str());
        let playing_here = context_here && app.believed_playing();
        let card = widgets::card(
            ui,
            app,
            pick_image(&playlist.images, card_art),
            &playlist.name,
            &subtitle,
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
            .id(ui.make_persistent_id((menu, &playlist.uri)))
            .show_context(&card.response, |ui| {
                let Some(playlist) = source(&app.home)
                    .get()
                    .and_then(|rows| rows.get(index))
                    .cloned()
                else {
                    return;
                };
                let owned = app.user_id().is_some_and(|id| playlist.owned_by(id));
                widgets::context_menu_items(
                    ui,
                    app,
                    &playlist.uri,
                    &playlist.name,
                    owned.then_some(&playlist),
                );
            });
    }
}

fn recently_played(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let history = match &app.home.recently_played {
        Loadable::Loaded(history) => history,
        Loadable::Loading | Loadable::NotLoaded => {
            widgets::shelf(
                ui,
                &palette,
                app.locale,
                "recent",
                &gettext(app.locale, "Recently played"),
                |ui| widgets::skeleton_cards(ui, &palette, app.locale, 7, false),
            );
            return;
        }
        Loadable::Failed(message) => {
            let message = message.clone();
            widgets::shelf(
                ui,
                &palette,
                app.locale,
                "recent",
                &gettext(app.locale, "Recently played"),
                |ui| {
                    widgets::error_row(ui, app, &message, Some(Page::Home));
                },
            );
            return;
        }
    };
    let mut seen = std::collections::HashSet::new();
    let tracks: Vec<_> = history
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            entry
                .track
                .id
                .as_ref()
                .filter(|id| seen.insert(*id))
                .map(|_| index)
        })
        .take(16)
        .collect();
    if tracks.is_empty() {
        return;
    }
    widgets::shelf(
        ui,
        &palette,
        app.locale,
        "recent",
        &gettext(app.locale, "Recently played"),
        |ui| {
            let card_art = app.art_px(widgets::CARD_ART);
            for &index in &tracks {
                let Some(entry) = app
                    .home
                    .recently_played
                    .get()
                    .and_then(|rows| rows.get(index))
                else {
                    continue;
                };
                let track = &entry.track;
                let card = widgets::card(
                    ui,
                    app,
                    track.image(card_art),
                    &track.name,
                    &track.artist_names(),
                    widgets::CardCover::square(false),
                );
                if card.play {
                    app.actions.push(Action::PlayUris {
                        uris: vec![track.uri.clone()],
                        index: 0,
                    });
                }
                if card.clicked
                    && let Some(album) = &track.album
                    && !album.id.is_empty()
                {
                    app.actions
                        .push(Action::Open(Page::Album(album.id.clone())));
                }
                crate::theme::menu()
                    .id(ui.make_persistent_id(("home-recently_played-menu", &track.uri)))
                    .show_context(&card.response, |ui| {
                        let Some(entry) = app
                            .home
                            .recently_played
                            .get()
                            .and_then(|rows| rows.get(index))
                        else {
                            return;
                        };
                        let item = PlayableItem::Track(entry.track.clone());
                        widgets::item_menu(ui, app, &item, None, None);
                    });
            }
        },
    );
}

/// Why an episode is on the podcast shelf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EpisodeReason {
    /// Started and not finished, with this much left.
    Continue { left_ms: u32 },
    /// The show's newest episode, recently released and not yet started.
    New,
}

/// How many days after its release an unplayed episode still counts as new.
const NEW_EPISODE_DAYS: i64 = 30;
/// The podcast shelf's card limit, as for Recently played.
const PODCAST_CARDS: usize = 16;

/// The episodes on the podcast shelf: those to continue first, then each
/// show's newest unstarted episode from the last month, each group newest
/// first. `skip` leaves out shows that are audiobooks or no longer saved.
pub(crate) fn podcast_episodes(
    podcasts: &[(Show, Vec<Episode>)],
    skip: impl Fn(&Show) -> bool,
    today: jiff::civil::Date,
) -> Vec<(Show, Episode, EpisodeReason)> {
    let oldest_new = today
        .checked_sub(jiff::Span::new().days(NEW_EPISODE_DAYS))
        .unwrap_or(today);
    let released = |episode: &Episode| {
        episode
            .release_date
            .as_deref()
            .and_then(|date| date.get(..10))
            .and_then(|date| date.parse::<jiff::civil::Date>().ok())
    };
    let mut continuing = Vec::new();
    let mut new = Vec::new();
    for (show, episodes) in podcasts {
        if skip(show) {
            continue;
        }
        for episode in episodes {
            if let Some(resume) = &episode.resume_point
                && !resume.fully_played
                && resume.resume_position_ms > 0
            {
                let left_ms = episode
                    .duration_ms
                    .saturating_sub(resume.resume_position_ms);
                continuing.push((show, episode, EpisodeReason::Continue { left_ms }));
            }
        }
        // Spotify lists a show's episodes newest first.
        if let Some(newest) = episodes.first()
            && newest
                .resume_point
                .as_ref()
                .is_none_or(|resume| !resume.fully_played && resume.resume_position_ms == 0)
            && released(newest).is_some_and(|date| date >= oldest_new)
        {
            new.push((show, newest, EpisodeReason::New));
        }
    }
    for group in [&mut continuing, &mut new] {
        group.sort_by_key(|(_, episode, _)| std::cmp::Reverse(released(episode)));
    }
    let mut seen = std::collections::HashSet::new();
    continuing
        .into_iter()
        .chain(new)
        .filter(|(_, episode, _)| !episode.uri.is_empty() && seen.insert(&episode.uri))
        .take(PODCAST_CARDS)
        .map(|(show, episode, reason)| {
            let mut episode = episode.clone();
            // A show's episode list leaves out the show; menus need it.
            if episode.show.is_none() {
                episode.show = Some(show.clone());
            }
            (show.clone(), episode, reason)
        })
        .collect()
}

fn podcasts(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let episodes = podcast_episodes(
        &app.home.podcasts,
        |show| app.audiobook_shows.contains(&show.uri) || app.is_saved(&show.uri) == Some(false),
        jiff::ZonedDateTime::now().date(),
    );
    if episodes.is_empty() {
        return;
    }
    widgets::shelf(
        ui,
        &palette,
        app.locale,
        "podcasts",
        &gettext(app.locale, "Your podcasts"),
        |ui| {
            for (show, episode, reason) in &episodes {
                // Only the podcast's paying subscribers can play it (#1361).
                let locked = app.is_subscriber_only(&episode.uri);
                let subtitle = match reason {
                    _ if locked => {
                        // Translators: {show} is the podcast's name.
                        gettext(app.locale, "Subscribers only • {show}")
                            .replace("{show}", &show.name)
                    }
                    EpisodeReason::Continue { left_ms } => {
                        // Translators: {time} is the time left in an episode, such as 12 min; {show} is the podcast's name.
                        gettext(app.locale, "{time} left • {show}")
                            .replace(
                                "{time}",
                                &crate::util::format_episode_ms(app.locale, *left_ms),
                            )
                            .replace("{show}", &show.name)
                    }
                    EpisodeReason::New => {
                        // Translators: {show} is the podcast's name.
                        gettext(app.locale, "New • {show}").replace("{show}", &show.name)
                    }
                };
                let card_art = app.art_px(widgets::CARD_ART);
                let card = widgets::card(
                    ui,
                    app,
                    pick_image(&episode.images, card_art)
                        .or_else(|| pick_image(&show.images, card_art)),
                    &episode.name,
                    &subtitle,
                    widgets::CardCover {
                        playable: !locked,
                        ..widgets::CardCover::square(false)
                    },
                );
                if card.play {
                    app.actions.push(Action::PlayEpisode {
                        uri: episode.uri.clone(),
                        resume_ms: episode.resume_ms(),
                    });
                }
                if card.clicked && !show.id.is_empty() {
                    app.actions.push(Action::Open(Page::Show(show.id.clone())));
                }
                crate::theme::menu()
                    .id(ui.make_persistent_id(("home-podcasts-menu", &episode.uri)))
                    .show_context(&card.response, |ui| {
                        widgets::item_menu(
                            ui,
                            app,
                            &PlayableItem::Episode(episode.clone()),
                            None,
                            None,
                        );
                    });
            }
        },
    );
}

fn top_artists(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let artists = match &app.home.top_artists {
        Loadable::Loaded(artists) => artists.len(),
        Loadable::Loading | Loadable::NotLoaded => {
            widgets::shelf(
                ui,
                &palette,
                app.locale,
                "top-artists",
                &gettext(app.locale, "Your top artists"),
                |ui| widgets::skeleton_cards(ui, &palette, app.locale, 7, true),
            );
            return;
        }
        Loadable::Failed(message) => {
            let message = message.clone();
            widgets::shelf(
                ui,
                &palette,
                app.locale,
                "top-artists",
                &gettext(app.locale, "Your top artists"),
                |ui| {
                    widgets::error_row(ui, app, &message, Some(Page::Home));
                },
            );
            return;
        }
    };
    if artists == 0 {
        return;
    }
    widgets::shelf(
        ui,
        &palette,
        app.locale,
        "top-artists",
        &gettext(app.locale, "Your top artists"),
        |ui| {
            let context = app.playing_context_uri();
            let card_art = app.art_px(widgets::CARD_ART);
            let subtitle = gettext(app.locale, "Artist");
            for index in 0..artists {
                let Some(artist) = app.home.top_artists.get().and_then(|rows| rows.get(index))
                else {
                    continue;
                };
                let context_here = context.as_deref() == Some(artist.uri.as_str());
                let playing_here = context_here && app.believed_playing();
                let card = widgets::card(
                    ui,
                    app,
                    pick_image(&artist.images, card_art),
                    &artist.name,
                    &subtitle,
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
                    .id(ui.make_persistent_id(("home-top_artists-menu", &artist.uri)))
                    .show_context(&card.response, |ui| {
                        if let Some(artist) =
                            app.home.top_artists.get().and_then(|rows| rows.get(index))
                        {
                            let (uri, name) = (artist.uri.clone(), artist.name.clone());
                            widgets::context_menu_items(ui, app, &uri, &name, None);
                        }
                    });
            }
        },
    );
}

fn top_tracks(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let title = gettext(app.locale, "Your top songs");
    let more = gettext(app.locale, "Show more top songs");
    let tracks = &app.home.top_tracks;

    if theme::link(ui, &*title, theme::bold(20.0), palette.text).clicked() {
        app.actions.push(Action::Open(Page::TopSongs));
    }
    ui.add_space(4.0);

    let labels: Vec<_> = TopPeriod::ALL
        .iter()
        .map(|p| (*p, p.label(app.locale)))
        .collect();
    let options: Vec<(TopPeriod, &str)> = labels
        .iter()
        .map(|(period, label)| (*period, label.as_ref()))
        .collect();
    if let Some(period) = widgets::chips(ui, &palette, &options, app.home.top_period) {
        app.actions.push(Action::SetTopPeriod(period));
    }
    ui.add_space(8.0);

    let tracks = match tracks {
        Loadable::Loaded(tracks) => tracks,
        Loadable::Loading | Loadable::NotLoaded => {
            widgets::loading_row(ui, &palette, app.locale);
            ui.add_space(12.0);
            return;
        }
        Loadable::Failed(message) => {
            widgets::error_row(ui, app, &message.clone(), Some(Page::TopSongs));
            ui.add_space(12.0);
            return;
        }
    };

    let uris: Arc<[String]> = tracks
        .iter()
        .map(|track| track.uri.clone())
        .collect::<Vec<_>>()
        .into();
    let context = RowContext::Uris(Arc::clone(&uris));
    let preview = tracks[..tracks.len().min(10)].to_vec();
    for (index, track) in preview.into_iter().enumerate() {
        let item = PlayableItem::Track(track);
        widgets::track_row(
            ui,
            app,
            TrackRow {
                index,
                number: None,
                item: &item,
                context: &context,
                show_cover: !app.settings.tracklist_compact,
                show_album: true,
                added_at: None,
                added_by: None,
                added_by_id: None,
                show_added_by: false,
                show_plays: false,
                compact: false,
                thin: app.settings.tracklist_compact,
                shift: 0.0,
                picked: false,
                picked_songs: &[],
                picked_positions: &[],
                position: None,
            },
        );
    }
    if uris.len() > 10
        && theme::link(ui, &*more, theme::semibold(14.0), palette.secondary).clicked()
    {
        app.actions.push(Action::Open(Page::TopSongs));
    }
    ui.add_space(16.0);
}

fn recommendations(app: &mut App, ui: &mut egui::Ui) {
    let title = gettext(app.locale, "Recommended for you");
    let palette = app.palette;
    let tracks = match &app.home.recommendations {
        Loadable::Loaded(tracks) if tracks.is_empty() => return,
        Loadable::Loaded(tracks) => tracks,
        Loadable::Loading | Loadable::NotLoaded => {
            theme::section_title(ui, &palette, &title);
            widgets::skeleton_rows(ui, &palette, app.locale, 4);
            ui.add_space(12.0);
            return;
        }
        Loadable::Failed(message) => {
            let message = message.clone();
            theme::section_title(ui, &palette, &title);
            widgets::error_row(ui, app, &message, Some(Page::Home));
            ui.add_space(12.0);
            return;
        }
    };
    theme::section_title(ui, &palette, &title);
    ui.add_space(4.0);
    let uris: Arc<[String]> = tracks
        .iter()
        .map(|track| track.uri.clone())
        .collect::<Vec<_>>()
        .into();
    // Playback includes every recommendation. Only the displayed preview
    // needs owned metadata while the row borrows the rest of the app.
    let preview = uris.len().min(20);
    let context = RowContext::Uris(uris);
    for index in 0..preview {
        let Some(track) = app
            .home
            .recommendations
            .get()
            .and_then(|list| list.get(index))
        else {
            break;
        };
        let item = PlayableItem::Track(track.clone());
        widgets::track_row(
            ui,
            app,
            TrackRow {
                index,
                number: None,
                item: &item,
                context: &context,
                show_cover: !app.settings.tracklist_compact,
                show_album: true,
                added_at: None,
                added_by: None,
                added_by_id: None,
                show_added_by: false,
                show_plays: false,
                compact: false,
                thin: app.settings.tracklist_compact,
                shift: 0.0,
                picked: false,
                picked_songs: &[],
                picked_positions: &[],
                position: None,
            },
        );
    }
    ui.add_space(16.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::ResumePoint;

    #[test]
    fn shelves_above_view_keep_the_next_control_stable() {
        let ctx = egui::Context::default();
        let frame = |top: f32| {
            let mut answer = None;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_clip_rect(Rect::from_min_size(egui::pos2(0., top), vec2(600., 400.)));
                let mut drew = false;
                ShelfLayout::new(ui, Default::default(), false).draw(
                    ui,
                    "above",
                    Some((0, 3)),
                    |ui| {
                        drew = true;
                        ui.horizontal(|ui| {
                            ui.label("A");
                        });
                        ui.add_space(60.);
                    },
                );
                answer = Some((drew, ui.cursor().min.y, ui.next_auto_id()));
            });
            output.textures_delta.clear();
            answer.unwrap()
        };
        let (drawn, y, id) = frame(0.);
        assert!(drawn);
        assert_eq!(frame(500.), (false, y, id));
        assert_eq!(frame(0.), (true, y, id));
    }

    #[test]
    fn offscreen_shelves_keep_their_height_and_refresh_when_revealed() {
        let ctx = egui::Context::default();
        let frame = |below: bool, count: usize| {
            let mut drew = false;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_clip_rect(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0)));
                if below {
                    ui.add_space(600.0);
                }
                let y = ui.cursor().min.y;
                let layout = ShelfLayout::new(ui, Default::default(), false);
                layout.draw(ui, "test", Some((0, count)), |ui| {
                    drew = true;
                    ui.add_space(count as f32 * 48.0);
                });
                assert_eq!(ui.cursor().min.y - y, count as f32 * 48.0);
            });
            output.textures_delta.clear();
            drew
        };
        assert!(frame(true, 5));
        assert!(!frame(true, 5));
        assert!(frame(true, 3));
        assert!(frame(false, 3));
        ctx.enable_accesskit();
        assert!(frame(true, 3));
    }

    fn show(id: &str) -> Show {
        Show {
            id: id.into(),
            uri: format!("spotify:show:{id}"),
            name: id.to_uppercase(),
            ..Show::default()
        }
    }

    fn episode(id: &str, date: &str, played: Option<u32>, finished: bool) -> Episode {
        Episode {
            id: id.into(),
            uri: format!("spotify:episode:{id}"),
            duration_ms: 3_600_000,
            release_date: Some(date.into()),
            resume_point: Some(ResumePoint {
                fully_played: finished,
                resume_position_ms: played.unwrap_or(0),
            }),
            ..Episode::default()
        }
    }

    fn ids(shelf: &[(Show, Episode, EpisodeReason)]) -> Vec<&str> {
        shelf
            .iter()
            .map(|(_, episode, _)| episode.id.as_str())
            .collect()
    }

    #[test]
    fn quick_access_keeps_room_for_titles_with_both_sidebars_open() {
        assert_eq!(quick_access_columns(222.0), 1);
        assert_eq!(quick_access_columns(462.0), 2);
        assert_eq!(quick_access_columns(942.0), 4);
    }

    /// A tile's cover is 60 points. Spotify's 64 pixel rendition would be
    /// blurry even at 100%, so the tile takes the 300 pixel one and scales
    /// it down; at 300% the 300 pixel one still has a quarter more pixels
    /// than the tile shows.
    #[cfg(feature = "demo")]
    #[test]
    fn quick_access_tiles_ask_for_art_the_display_can_show() {
        let root = std::env::temp_dir().join(format!("rustifly-tiles-{}", std::process::id()));
        let mut app = App::new(
            &crate::backend::Waker::default(),
            crate::paths::AppDirs {
                config: root.join("config"),
                state: root.join("state"),
                cache: root.join("cache"),
            },
            crate::settings::Settings::default(),
            crate::app::AppOptions {
                media_controls: false,
                restore_sign_in: false,
                tray: false,
                autostart: false,
            },
        );
        crate::demo::populate(&mut app);
        // Only the Library's playlists, so the second tile is the first one.
        app.home.recently_played = Loadable::Loaded(Vec::new());
        let first = app.library.playlists.get().unwrap()[0].images.clone();
        let width = |url: Option<&str>| {
            first
                .iter()
                .find(|image| Some(image.url.as_str()) == url)
                .and_then(|image| image.width)
        };
        app.pixels_per_point = 1.0;
        assert_eq!(
            width(quick_access_tiles(&app)[1].image.as_deref()),
            Some(300)
        );
        app.pixels_per_point = 3.0;
        assert_eq!(
            width(quick_access_tiles(&app)[1].image.as_deref()),
            Some(300)
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// Home's tiles follow what was played, newest first: the playlist,
    /// album or Liked Songs a song came from, or the song itself, each once.
    /// The Library's playlists fill what history leaves, and stand in until
    /// it arrives (#942).
    #[cfg(feature = "demo")]
    #[test]
    fn quick_access_tiles_follow_what_was_played() {
        let root =
            std::env::temp_dir().join(format!("rustifly-recent-tiles-{}", std::process::id()));
        let mut app = App::new(
            &crate::backend::Waker::default(),
            crate::paths::AppDirs {
                config: root.join("config"),
                state: root.join("state"),
                cache: root.join("cache"),
            },
            crate::settings::Settings::default(),
            crate::app::AppOptions {
                media_controls: false,
                restore_sign_in: false,
                tray: false,
                autostart: false,
            },
        );
        crate::demo::populate(&mut app);
        let history = app.home.recently_played.get().unwrap().clone();
        let tiles = quick_access_tiles(&app);
        assert_eq!(tiles.len(), TILES);
        assert_eq!(
            tiles[0].page,
            Page::Playlist("pl1".into()),
            "played from it"
        );
        let song = &history[2].track;
        assert_eq!(
            tiles[1].uri.as_deref(),
            Some(song.uri.as_str()),
            "played on its own"
        );
        assert!(tiles[1].song.is_some());
        assert_eq!(tiles[1].song.unwrap().get(&app).unwrap().uri, song.uri);
        let pages: Vec<_> = tiles.iter().map(|tile| tile.page.clone()).collect();
        assert_eq!(
            pages
                .iter()
                .filter(|page| **page == Page::LikedSongs)
                .count(),
            1
        );
        let unique: std::collections::HashSet<_> = pages.iter().collect();
        assert_eq!(unique.len(), pages.len(), "each once");

        app.home.recently_played = Loadable::Loading;
        let tiles = quick_access_tiles(&app);
        assert_eq!(
            tiles[0].page,
            Page::LikedSongs,
            "the Library until history arrives"
        );
        let first = app.library.playlists.get().unwrap()[0].id.clone();
        assert_eq!(tiles[1].page, Page::Playlist(first));
        assert_eq!(tiles.len(), TILES);
        app.backend.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    fn today() -> jiff::civil::Date {
        "2026-09-23".parse().unwrap()
    }

    #[test]
    fn episodes_to_continue_come_before_new_ones() {
        let podcasts = vec![
            (
                show("a"),
                vec![
                    episode("a-new", "2026-09-20", None, false),
                    episode("a-started", "2026-09-01", Some(600_000), false),
                    episode("a-done", "2026-08-25", Some(0), true),
                ],
            ),
            (
                show("b"),
                vec![
                    episode("b-started", "2026-09-10", Some(60_000), false),
                    episode("b-old", "2026-09-03", None, false),
                ],
            ),
            (show("c"), vec![episode("c-new", "2026-09-22", None, false)]),
        ];
        let shelf = podcast_episodes(&podcasts, |_| false, today());
        assert_eq!(ids(&shelf), ["b-started", "a-started", "c-new", "a-new"]);
        assert_eq!(shelf[1].2, EpisodeReason::Continue { left_ms: 3_000_000 });
        assert_eq!(shelf[2].2, EpisodeReason::New);
        assert_eq!(
            shelf[0].1.show.as_ref().map(|show| show.id.as_str()),
            Some("b"),
            "the episode menu can go to its podcast"
        );
    }

    #[test]
    fn only_a_recent_unstarted_newest_episode_is_new() {
        let podcasts = vec![
            (show("old"), vec![episode("old", "2026-07-01", None, false)]),
            (
                show("finished"),
                vec![episode("finished", "2026-09-20", Some(0), true)],
            ),
            (
                show("undated"),
                vec![episode("undated", "2026", None, false)],
            ),
            (
                show("second"),
                vec![
                    episode("second-done", "2026-09-21", Some(0), true),
                    episode("second-new", "2026-09-20", None, false),
                ],
            ),
        ];
        assert!(podcast_episodes(&podcasts, |_| false, today()).is_empty());
    }

    #[test]
    fn skipped_shows_leave_the_shelf_and_it_stays_bounded() {
        let podcasts: Vec<_> = (0..20)
            .map(|index| {
                let id = format!("s{index}");
                let started = episode(&format!("{id}-e"), "2026-09-01", Some(1), false);
                (show(&id), vec![started])
            })
            .collect();
        let shelf = podcast_episodes(&podcasts, |show| show.id == "s0", today());
        assert_eq!(shelf.len(), PODCAST_CARDS);
        assert!(!ids(&shelf).contains(&"s0-e"));
    }
}
