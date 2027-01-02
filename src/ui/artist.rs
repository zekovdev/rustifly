//! The artist page.

use std::sync::Arc;

use crate::api::models::{Artist, PlayableItem, Playlist, pick_image};
use crate::app::App;
use crate::i18n::{Locale, gettext, ngettext, pgettext};
use crate::model::{Action, DiscographyFilter, Loadable, Page, RowContext};
use crate::theme::{self, Icon};
use crate::util;

use super::collection::{
    Actions, Hero, HeroArt, Table, ViewOptions, actions_row, disabled_actions_row, hero,
    hero_images, liked_row, prepare_table_view, remember_table_items, songs_and_duration, table,
    table_items_hit, total_duration,
};
use super::widgets::{self, TrackRow};

fn artist_library(app: &mut App, ui: &mut egui::Ui, artist: &Artist, liked: bool) {
    let de = app.locale == Locale::German;
    let id = artist.id.as_str();
    let t = |a: &'static str, b: &'static str| if de { a } else { b };
    let p = app.palette;
    let mut go = None;
    ui.push_id(("artist-library", id), |ui| {
        theme::disclosure(
            ui,
            format!("{} {}", t("Meine Musik von", "My music by"), artist.name),
            |ui| {
                if liked
                    && theme::link(
                        ui,
                        gettext(app.locale, "Liked Songs"),
                        theme::semibold(14.),
                        p.accent,
                    )
                    .clicked()
                {
                    go = Some(Page::ArtistLikedSongs(id.to_owned()));
                }
                let key = ui.scope_id().with("album-order");
                let mut mode = ui.data(|d| d.get_temp::<u8>(key)).unwrap_or_default();
                if let Some(choice) = widgets::chips(
                    ui,
                    &p,
                    &[
                        (0, t("Chronologisch", "By date")),
                        (1, t("Alben", "Albums")),
                        (2, t("Alle Ausgaben", "All editions")),
                    ],
                    mode,
                ) {
                    mode = choice;
                    ui.data_mut(|d| d.insert_temp(key, mode));
                }
                let mut albums: Vec<_> = app
                    .library
                    .albums
                    .items
                    .iter()
                    .map(|a| &a.album)
                    .filter(|a| {
                        a.artists.iter().any(|r| r.id.as_deref() == Some(id))
                            && (mode != 1 || a.album_type.as_deref() == Some("album"))
                    })
                    .collect();
                if mode != 2 {
                    albums.sort_by_key(|a| std::cmp::Reverse(a.release_date.as_deref()));
                }
                if albums.is_empty() {
                    ui.label(t(
                        "Keine passenden gespeicherten Alben",
                        "No matching saved albums",
                    ));
                }
                for a in albums {
                    ui.push_id(&a.id, |ui| {
                        let name =
                            format!("{} · {}", a.release_date.as_deref().unwrap_or("–"), a.name);
                        if theme::link(ui, name, theme::semibold(14.), p.text).clicked() {
                            go = Some(Page::Album(a.id.clone()));
                        }
                    });
                }
                theme::text(
                    ui,
                    t("Geladene eigene Playlists", "Loaded playlists you can edit"),
                    theme::semibold(13.),
                    p.secondary,
                );
                let mut found = false;
                let has_artist = |item: &crate::api::models::PlaylistItem| match item.playable() {
                    Some(PlayableItem::Track(track)) => {
                        track.artists.iter().any(|a| a.id.as_deref() == Some(id))
                    }
                    _ => false,
                };
                for list in app
                    .library
                    .playlists
                    .get()
                    .into_iter()
                    .flatten()
                    .filter(|l| app.can_edit_playlist(l))
                {
                    if app
                        .playlist_pages
                        .get(&list.id)
                        .is_some_and(|page| page.items.items.iter().any(has_artist))
                    {
                        found = true;
                        ui.push_id(&list.id, |ui| {
                            if theme::link(ui, &list.name, theme::semibold(14.), p.text).clicked() {
                                go = Some(Page::Playlist(list.id.clone()));
                            }
                        });
                    }
                }
                if !found {
                    ui.label(t("Keine Treffer", "No matches"));
                }
            },
        );
    });
    ui.add_space(20.0);
    if let Some(page) = go {
        app.actions.push(Action::Open(page));
    }
}

/// Draws the artist page and keeps discography loading placeholders in place.
pub fn show(app: &mut App, ui: &mut egui::Ui, id: &str) {
    if !app.artist_pages.contains_key(id) {
        app.ensure_loaded(Page::Artist(id.to_string()));
    }
    let Some(page) = app.artist_pages.remove(id) else {
        return;
    };
    let preview =
        super::loading_preview(ui.ctx(), id, &page.artist, || app.known_artist(id).cloned());
    let palette = app.palette;
    let locale = app.locale;
    match &page.artist {
        Loadable::Loaded(artist) => {
            artist_hero(app, ui, artist, preview.as_deref());
            artist_actions(app, ui, artist);
            // A popular song known to be liked tells of the list before the
            // liked songs it is in have loaded.
            let liked = app.liked_song_count_for_artist(&artist.id);
            let counted = app.liked_songs_counted();
            let show_liked = liked > 0
                || (!counted
                    && page.top_tracks.get().is_some_and(|tracks| {
                        tracks
                            .iter()
                            .any(|track| app.is_saved(&track.uri) == Some(true))
                    }));
            let playlist = app.this_is_playlist(&artist.uri);
            if show_liked || playlist.is_some() {
                let paired = show_liked && playlist.is_some() && ui.available_width() >= 436.0;
                let width = if paired {
                    ((ui.available_width() - 12.0) / 2.0).min(304.0)
                } else {
                    ui.available_width().min(440.0)
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(12.0, 4.0);
                    if show_liked {
                        artist_shortcut(
                            app,
                            ui,
                            artist,
                            width,
                            Shortcut::Liked(counted.then_some(liked)),
                        );
                    }
                    if let Some(playlist) = playlist.as_deref() {
                        artist_shortcut(app, ui, artist, width, Shortcut::ThisIs(playlist));
                    }
                });
                ui.add_space(20.0);
            }
            artist_library(app, ui, artist, show_liked);
            // One overview supplies play counts, This Is and the upcoming release.
            app.actions
                .push(Action::RequestPlayCounts(artist.uri.clone()));
            // Popular.
            theme::section_title(ui, &palette, &gettext(locale, "Popular"));
            ui.add_space(4.0);
            match &page.top_tracks {
                Loadable::Loaded(tracks) if !tracks.is_empty() => {
                    let uris: Arc<[String]> = tracks
                        .iter()
                        .map(|track| track.uri.clone())
                        .collect::<Vec<_>>()
                        .into();
                    let context = RowContext::Uris(Arc::clone(&uris));
                    let items: Vec<PlayableItem> =
                        tracks.iter().cloned().map(PlayableItem::Track).collect();
                    let limit = if page.show_all_top { items.len() } else { 5 };
                    let show_plays = app.has_play_counts(&artist.uri);
                    let render_top = |ui: &mut egui::Ui, app: &mut App| {
                        for (index, item) in items.iter().take(limit).enumerate() {
                            widgets::track_row(
                                ui,
                                app,
                                TrackRow {
                                    index,
                                    number: Some(index + 1),
                                    item,
                                    context: &context,
                                    show_cover: !app.settings.tracklist_compact,
                                    show_album: false,
                                    added_at: None,
                                    added_by: None,
                                    added_by_id: None,
                                    show_added_by: false,
                                    show_plays,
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
                    };
                    if !app.network_reachable {
                        ui.add_enabled_ui(false, |ui| {
                            ui.multiply_opacity(0.55);
                            render_top(ui, app);
                        });
                    } else {
                        render_top(ui, app);
                    }
                    if items.len() > 5 {
                        ui.add_space(6.0);
                        if theme::soft_button(
                            ui,
                            &palette,
                            None,
                            &if page.show_all_top {
                                gettext(locale, "Show less")
                            } else {
                                gettext(locale, "See more")
                            },
                            false,
                        )
                        .clicked()
                        {
                            app.actions.push(Action::ToggleShowAllTop(id.to_string()));
                        }
                    }
                }
                Loadable::Loaded(_) => {
                    theme::subtle(ui, &palette, &gettext(locale, "No popular songs to show."));
                }
                Loadable::Loading | Loadable::NotLoaded => {
                    widgets::skeleton_rows(ui, &palette, app.locale, 5)
                }
                Loadable::Failed(error) => {
                    let error = error.clone();
                    widgets::error_row(ui, app, &error, None);
                }
            }
            ui.add_space(20.0);

            if let Some(upcoming) = app.artist_prereleases.get(&artist.uri).cloned()
                && upcoming.is_upcoming(jiff::Timestamp::now().as_second())
            {
                upcoming_release(app, ui, &upcoming);
                ui.add_space(32.0);
            }

            // Discography.
            theme::section_title(ui, &palette, &gettext(locale, "Discography"));
            ui.add_space(6.0);
            let labels: Vec<_> = DiscographyFilter::ALL
                .iter()
                .map(|f| (*f, f.label(locale)))
                .collect();
            let options: Vec<(DiscographyFilter, &str)> = labels
                .iter()
                .map(|(filter, label)| (*filter, label.as_ref()))
                .collect();
            if let Some(filter) = widgets::chips(ui, &palette, &options, page.filter) {
                app.actions.push(Action::SetDiscographyFilter {
                    artist_id: id.to_string(),
                    filter,
                });
            }
            ui.add_space(10.0);
            // Reserve the previous list's height while a new category loads.
            // Its cards disappear immediately so they always match the chip.
            let height_id = ui.make_persistent_id(("discography-height", id));
            let list = page.albums.get(page.filter.groups());
            let loading = list.is_none_or(|list| !list.loaded_once && list.error.is_none());
            let previous = ui
                .ctx()
                .data(|data| data.get_temp::<(f32, usize)>(height_id));
            let discography = ui.scope(|ui| {
                if loading {
                    ui.set_min_height(previous.map_or(0.0, |(height, _)| height));
                }
                match list {
                    Some(list) if !loading => {
                        let mut seen = std::collections::HashSet::new();
                        let albums: Vec<_> = list
                            .items
                            .iter()
                            .filter(|album| seen.insert(album.name.to_lowercase()))
                            .collect();
                        widgets::grid(ui, |ui| {
                            for album in &albums {
                                let subtitle = format!(
                                    "{} • {}",
                                    album.year().unwrap_or(""),
                                    app.album_kind_label(album)
                                );
                                let context_here =
                                    app.playing_context().as_deref() == Some(album.uri.as_str());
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
                                    .id(ui.make_persistent_id(("discography-menu", &album.uri)))
                                    .show_context(&card.response, |ui| {
                                        widgets::context_menu_items(
                                            ui,
                                            app,
                                            &album.uri,
                                            &album.name,
                                            None,
                                        )
                                    });
                            }
                        });
                        if list.loading {
                            widgets::loading_row(ui, &palette, app.locale);
                        } else if let Some(error) = &list.error {
                            let error = error.clone();
                            widgets::error_row(ui, app, &error, None);
                        } else if list.items.is_empty() {
                            theme::subtle(
                                ui,
                                &palette,
                                &gettext(locale, "Nothing in this category."),
                            );
                        } else if list.can_load_more() {
                            ui.add_space(8.0);
                            if theme::soft_button(
                                ui,
                                &palette,
                                None,
                                &gettext(locale, "Load more"),
                                false,
                            )
                            .clicked()
                            {
                                app.actions
                                    .push(Action::LoadMoreArtistAlbums(id.to_string()));
                            }
                        }
                        albums.len()
                    }
                    _ => {
                        let count = previous.map_or(6, |(_, count)| count.max(1));
                        widgets::grid(ui, |ui| {
                            widgets::skeleton_cards_filling(
                                ui,
                                &palette,
                                app.locale,
                                count,
                                false,
                                previous.map_or(0.0, |(height, _)| height),
                            )
                        });
                        count
                    }
                }
            });
            if !loading {
                ui.ctx().data_mut(|data| {
                    data.insert_temp(
                        height_id,
                        (discography.response.rect.height(), discography.inner),
                    );
                });
            }
            ui.add_space(20.0);

            // Related.
            if let Loadable::Loaded(related) = &page.related
                && !related.is_empty()
            {
                let artist_label = gettext(locale, "Artist");
                let title = gettext(locale, "Fans also like");
                widgets::shelf(ui, &palette, locale, "related", &title, |ui| {
                    for artist in related {
                        let context_here =
                            app.playing_context().as_deref() == Some(artist.uri.as_str());
                        let playing_here = context_here && app.believed_playing();
                        let card_art = app.art_px(widgets::CARD_ART);
                        let card = widgets::card(
                            ui,
                            app,
                            pick_image(&artist.images, card_art),
                            &artist.name,
                            &artist_label,
                            widgets::CardCover::portrait(playing_here),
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
                            .id(ui.make_persistent_id(("related-artist-menu", &artist.uri)))
                            .show_context(&card.response, |ui| {
                                widgets::context_menu_items(
                                    ui,
                                    app,
                                    &artist.uri,
                                    &artist.name,
                                    None,
                                )
                            });
                    }
                });
            }
        }
        Loadable::Loading | Loadable::NotLoaded => {
            if let Some(artist) = &preview {
                artist_hero(app, ui, artist, None);
            } else {
                ui.add_space(40.0);
            }
            if !app.network_reachable {
                widgets::empty_state(
                    ui,
                    &palette,
                    Icon::WifiOff,
                    &gettext(app.locale, "You're offline"),
                    &gettext(
                        app.locale,
                        "Rustifly will reconnect automatically when your connection returns.",
                    ),
                );
            } else {
                if let Some(artist) = &preview {
                    ui.add_enabled_ui(false, |ui| artist_actions(app, ui, artist));
                }
                widgets::skeleton_rows(ui, &palette, app.locale, 5);
            }
        }
        Loadable::Failed(error) => {
            let error = error.clone();
            if let Some(artist) = &preview {
                artist_hero(app, ui, artist, None);
            } else {
                ui.add_space(40.0);
            }
            if !app.network_reachable
                || error.contains("network error")
                || error.contains("Network connection error")
            {
                widgets::empty_state(
                    ui,
                    &palette,
                    Icon::WifiOff,
                    &gettext(app.locale, "You're offline"),
                    &gettext(
                        app.locale,
                        "Rustifly will reconnect automatically when your connection returns.",
                    ),
                );
            } else {
                if let Some(artist) = &preview {
                    ui.add_enabled_ui(false, |ui| artist_actions(app, ui, artist));
                }
                widgets::error_row(ui, app, &error, Some(Page::Artist(id.to_string())));
            }
        }
    }
    app.artist_pages.insert(id.to_string(), page);
}

/// Draws the Liked Songs sub-page for a single artist: their liked tracks in
/// liked order, playable and shuffleable like an ordinary track list.
pub fn liked_songs(app: &mut App, ui: &mut egui::Ui, id: &str) {
    let key = Page::ArtistLikedSongs(id.to_string());
    let palette = app.palette;
    let locale = app.locale;
    let revision = app.library.liked.revision;
    let names = app.user_names_revision;
    let items = if let Some(items) = table_items_hit(app, &key, revision, revision, names) {
        items
    } else {
        let rows = app
            .library
            .liked
            .items
            .iter()
            .filter(|saved| {
                saved
                    .track
                    .artists
                    .iter()
                    .any(|artist| artist.id.as_deref() == Some(id))
            })
            .map(liked_row)
            .collect();
        remember_table_items(app, key.clone(), revision, revision, names, rows)
    };
    let artist = app
        .artist_pages
        .get(id)
        .and_then(|page| page.artist.get())
        .or_else(|| app.known_artist(id))
        .cloned();
    let artist_name = artist
        .as_ref()
        .map(|a| a.name.clone())
        .or_else(|| {
            items.first().and_then(|(item, _, _)| match item {
                PlayableItem::Track(track) => track
                    .artists
                    .iter()
                    .find(|a| a.id.as_deref() == Some(id))
                    .map(|a| a.name.clone()),
                _ => None,
            })
        })
        .unwrap_or_default();
    let liked_title = if artist_name.is_empty() {
        gettext(locale, "Liked Songs").into_owned()
    } else {
        gettext(locale, "Liked songs by {artist}").replace("{artist}", &artist_name)
    };
    let mut byline = Vec::new();
    if !artist_name.is_empty() {
        byline.push((artist_name, Some(Page::Artist(id.to_string()))));
    }
    // More of them may be waiting in the songs not loaded yet.
    if app.liked_songs_counted() {
        let count = u32::try_from(items.len()).unwrap_or(u32::MAX);
        byline.push((
            songs_and_duration(locale, count, total_duration(&items)),
            None,
        ));
    }
    let images = artist
        .as_ref()
        .map(|a| hero_images(&a.images, None, false, HeroArt::of(app)))
        .unwrap_or_default();
    hero(
        app,
        ui,
        Hero {
            images,
            album_uri: None,
            liked: artist.as_ref().is_none_or(|a| a.images.is_empty()),
            dj: false,
            kind: gettext(locale, "Liked Songs"),
            title: &liked_title,
            description: None,
            byline,
            byline_tooltip: None,
            avatar: None,
            round: artist.as_ref().is_some_and(|a| !a.images.is_empty()),
        },
    );
    let context_uri = format!("rustifly:artist-liked:{id}");
    let filter_id = ui.make_persistent_id(("artist-liked-filter", id));
    let mut filter = ui
        .data(|data| data.get_temp::<String>(filter_id))
        .unwrap_or_default();
    let needle = filter.trim().to_lowercase();
    let sort = app.table_sorts.get(&key).copied();
    let table_view = prepare_table_view(
        ui,
        app,
        &key,
        &items,
        ViewOptions {
            needle: &needle,
            sort,
            plays_shown_rows: true,
        },
        revision,
    );
    let view_uris = table_view.view_uris.as_ref().map(Arc::clone);
    let actions = Actions {
        play_uri: Some(context_uri.clone()),
        view: view_uris,
        saved: None,
        saved_icons: (Icon::Heart, Icon::HeartFilled),
        saved_tooltips: Default::default(),
        owned_playlist: None,
        reload: None,
        name: &liked_title,
        save_radio: None,
        plays_shown_rows: true,
    };
    if !app.network_reachable {
        disabled_actions_row(app, ui, actions, Some(&mut filter));
    } else {
        actions_row(app, ui, actions, Some(&mut filter));
    }
    ui.data_mut(|data| data.insert_temp(filter_id, filter.clone()));
    if items.is_empty() && !app.network_reachable && !app.liked_songs_counted() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::WifiOff,
            &gettext(locale, "You're offline"),
            &gettext(
                locale,
                "Rustifly will reconnect automatically when your connection returns.",
            ),
        );
        return;
    }
    if items.is_empty() && app.liked_songs_counted() && !app.library.liked.loading {
        theme::subtle(
            ui,
            &palette,
            &gettext(locale, "No liked songs by this artist."),
        );
        return;
    }
    let uris: Arc<[String]> = items
        .iter()
        .map(|(item, _, _)| item.uri().to_string())
        .collect::<Vec<_>>()
        .into();
    let error = app.library.liked.error.clone();
    let can_load_more = app.library.liked.can_load_more() && app.network_reachable;
    // With no song of theirs yet the table has no end to scroll to, so ask
    // for the next songs here until one turns up.
    let searching = items.is_empty() && can_load_more && error.is_none();
    if searching {
        app.actions.push(Action::LoadMore(key.clone()));
    }
    let loading = app.library.liked.loading || searching;
    table(
        app,
        ui,
        Table {
            items: &items,
            row_offset: 0,
            pagination: None,
            context: RowContext::View {
                uris,
                context_uri,
                editable_playlist: None,
            },
            editable_playlist_name: None,
            show_album: true,
            show_cover: true,
            show_added: true,
            show_added_by: false,
            show_plays: false,
            page: key,
            loading,
            error: error.as_deref(),
            can_load_more,
            filter: &filter,
            items_revision: revision,
            plays_shown_rows: true,
        },
    );
}

fn artist_liked_count_label(locale: Locale, count: usize) -> String {
    let n = u32::try_from(count).unwrap_or(u32::MAX);
    ngettext(
        locale,
        // Translators: {count} is the number of liked songs by this artist.
        "You've liked {count} song",
        "You've liked {count} songs",
        n,
    )
    .replace("{count}", &util::format_count(count as u64))
}

enum Shortcut<'a> {
    /// The count is unknown until all liked songs have loaded.
    Liked(Option<usize>),
    ThisIs(&'a Playlist),
}

fn artist_shortcut(
    app: &mut App,
    ui: &mut egui::Ui,
    artist: &Artist,
    width: f32,
    shortcut: Shortcut<'_>,
) {
    let palette = app.palette;
    let locale = app.locale;
    let (title, subtitle, images, radius, icon) = match shortcut {
        Shortcut::Liked(count) => (
            gettext(locale, "Liked Songs"),
            count.map(|count| artist_liked_count_label(locale, count)),
            &artist.images,
            24.0,
            Icon::User,
        ),
        Shortcut::ThisIs(playlist) => (
            std::borrow::Cow::Borrowed(playlist.name.as_str()),
            Some(format!("{} • Spotify", gettext(locale, "Playlist"))),
            &playlist.images,
            crate::look::CORNER,
            Icon::Music,
        ),
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 64.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled(),
            match &subtitle {
                Some(subtitle) => format!("{title}: {subtitle}"),
                None => title.to_string(),
            },
        )
    });
    theme::row_feedback(ui, &response, &palette, false);
    theme::focus_ring(ui, &response);
    let avatar =
        egui::Rect::from_min_size(rect.min + egui::vec2(8.0, 8.0), egui::Vec2::splat(48.0));
    widgets::paint_cover(
        ui,
        &palette,
        pick_image(images, app.art_px(48.0)),
        avatar,
        radius,
        icon,
        Some(app.backend.art()),
    );
    if matches!(shortcut, Shortcut::Liked(_)) {
        // Small heart badge in the avatar's bottom-right corner.
        let badge_center = avatar.right_bottom() - egui::vec2(6.0, 6.0);
        ui.painter()
            .circle_filled(badge_center, 10.0, palette.accent);
        theme::paint_icon(
            ui,
            Icon::HeartFilled,
            egui::Rect::from_center_size(badge_center, egui::Vec2::splat(16.0)),
            11.0,
            palette.on_accent,
        );
    }
    let left = avatar.right() + 14.0;
    let right = rect.right() - 12.0;
    let title_top = if subtitle.is_some() { 14.0 } else { 23.0 };
    let lines = [
        Some((
            title.as_ref(),
            title_top,
            theme::semibold(15.0),
            palette.text,
        )),
        subtitle
            .as_deref()
            .map(|text| (text, 36.0, theme::regular(13.0), palette.secondary)),
    ];
    for (text, y, font, color) in lines.into_iter().flatten() {
        let galley = widgets::ellipsized(ui, text, font, color, (right - left).max(1.0), 1);
        if galley.elided && y == title_top {
            response.clone().on_hover_text(text);
        }
        let x = if galley.job.halign == egui::Align::RIGHT {
            right
        } else {
            left
        };
        ui.painter()
            .galley(egui::pos2(x, rect.top() + y), galley, color);
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if let Shortcut::ThisIs(playlist) = shortcut {
        crate::theme::menu()
            .id(ui.make_persistent_id(("artist-playlist-menu", &playlist.uri)))
            .show_context(&response, |ui| {
                widgets::context_menu_items(ui, app, &playlist.uri, &playlist.name, None)
            });
    }
    if response.clicked() {
        app.actions.push(Action::Open(match shortcut {
            Shortcut::Liked(_) => Page::ArtistLikedSongs(artist.id.clone()),
            Shortcut::ThisIs(playlist) => Page::Playlist(playlist.id.clone()),
        }));
    }
}

fn upcoming_release(
    app: &mut App,
    ui: &mut egui::Ui,
    release: &crate::prerelease::UpcomingRelease,
) {
    let palette = app.palette;
    let heading = gettext(app.locale, "Release countdown");
    theme::section_title(ui, &palette, &heading);
    ui.add_space(12.0);
    let album_label = gettext(app.locale, "Album");
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().min(440.0), 96.0),
        egui::Sense::click_and_drag(),
    );
    widgets::set_album_drag(
        ui.ctx(),
        &response,
        &release.uri,
        &release.name,
        pick_image(&release.images, app.art_px(88.0)),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled(),
            format!("{heading}: {}", release.name),
        )
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    theme::row_feedback(ui, &response, &palette, false);
    let cover = egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 4.0), egui::Vec2::splat(88.0));
    widgets::paint_cover(
        ui,
        &palette,
        pick_image(&release.images, app.art_px(88.0)),
        cover,
        4.0,
        Icon::Music,
        Some(app.backend.art()),
    );
    let left = cover.right() + 12.0;
    let right = rect.right() - 12.0;
    for (text, y, font, color) in [
        (
            release.name.as_str(),
            28.0,
            theme::semibold(16.0),
            palette.text,
        ),
        (
            album_label.as_ref(),
            52.0,
            theme::regular(13.0),
            palette.secondary,
        ),
    ] {
        let galley = widgets::ellipsized(ui, text, font, color, (right - left).max(1.0), 1);
        let x = if galley.job.halign == egui::Align::RIGHT {
            right
        } else {
            left
        };
        ui.painter()
            .galley(egui::pos2(x, rect.top() + y), galley, color);
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&release.name)
        .clicked()
    {
        app.actions.push(Action::OpenLink(release.uri.clone()));
    }
}

fn artist_hero(app: &mut App, ui: &mut egui::Ui, artist: &Artist, preview: Option<&Artist>) {
    let locale = app.locale;
    let byline = artist_byline(locale, artist, app.play_counts.get(&artist.uri).copied());
    let images = hero_images(
        &artist.images,
        preview.map(|artist| artist.images.as_slice()),
        false,
        HeroArt::of(app),
    );
    hero(
        app,
        ui,
        Hero {
            images,
            album_uri: None,
            liked: false,
            dj: false,
            kind: gettext(locale, "Artist"),
            title: &artist.name,
            description: None,
            byline,
            byline_tooltip: None,
            avatar: None,
            round: true,
        },
    );
}

/// Monthly listeners, which Spotify's playback session reads with the
/// popular songs' play counts, then followers and genres.
fn artist_byline(
    locale: Locale,
    artist: &Artist,
    monthly_listeners: Option<u64>,
) -> Vec<(String, Option<Page>)> {
    let mut byline = Vec::new();
    if let Some(listeners) = monthly_listeners {
        byline.push((
            ngettext(
                locale,
                // Translators: {count} is the number of people who listened
                // to an artist in the last 28 days, as Spotify counts them.
                "{count} monthly listener",
                "{count} monthly listeners",
                u32::try_from(listeners).unwrap_or(u32::MAX),
            )
            .replace("{count}", &util::format_count(listeners)),
            None,
        ));
    }
    if let Some(followers) = &artist.followers {
        byline.push((
            ngettext(
                locale,
                // Translators: {count} is the number of people who follow an artist.
                "{count} follower",
                "{count} followers",
                u32::try_from(followers.total).unwrap_or(u32::MAX),
            )
            .replace("{count}", &util::format_count(followers.total)),
            None,
        ));
    }
    if !artist.genres.is_empty() {
        byline.push((
            artist
                .genres
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
            None,
        ));
    }
    byline
}

fn artist_actions(app: &mut App, ui: &mut egui::Ui, artist: &Artist) {
    let palette = app.palette;
    let locale = app.locale;
    let following = app.is_saved(&artist.uri).unwrap_or(false);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = if ui.available_width() < 400.0 {
            10.0
        } else {
            18.0
        };
        if app.play_pending(&artist.uri) {
            theme::circle_spinner(
                ui,
                56.0,
                palette.text,
                palette.window,
                &gettext(locale, "Starting…"),
            );
        } else if theme::circle_button(
            ui,
            Icon::PlayFilled,
            56.0,
            palette.accent,
            palette.accent_hover,
            palette.on_accent,
            &gettext(locale, "Play"),
        )
        .clicked()
        {
            app.actions.push(Action::PlayContext {
                uri: artist.uri.clone(),
                offset_uri: None,
                offset_index: None,
            });
        }
        if theme::pill_button(
            ui,
            &palette,
            &if following {
                pgettext(locale, "artist", "Following")
            } else {
                pgettext(locale, "artist", "Follow")
            },
            false,
        )
        .clicked()
        {
            app.actions.push(Action::ToggleSaved(artist.uri.clone()));
        }
        if util::station_uri(&artist.uri).is_some()
            && ui
                .add(
                    fastframe_ui::Button::new(gettext(locale, "Radio").as_ref())
                        .icon(Icon::Radio.image(egui::Color32::WHITE, 16.0))
                        .size(fastframe_ui::Size::Medium)
                        .style(&crate::look::FIRM),
                )
                .on_hover_text(gettext(locale, "Go to artist radio").into_owned())
                .clicked()
        {
            app.actions
                .push(Action::Open(Page::Radio(artist.uri.clone())));
        }
        let more = theme::icon_button(
            ui,
            Icon::Ellipsis,
            26.0,
            palette.secondary,
            palette.text,
            &gettext(locale, "More"),
        );
        crate::theme::menu().show(&more, |ui| {
            widgets::context_menu_items(ui, app, &artist.uri, &artist.name, None)
        });
    });
    ui.add_space(20.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::Followers;

    #[test]
    fn the_byline_leads_with_monthly_listeners_once_spotify_gives_them() {
        let artist = Artist {
            followers: Some(Followers { total: 1_200 }),
            genres: vec!["indie".into()],
            ..Artist::default()
        };
        let texts = |listeners| {
            artist_byline(Locale::English, &artist, listeners)
                .into_iter()
                .map(|(text, _)| text)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            texts(Some(8_123_456)),
            ["8,123,456 monthly listeners", "1,200 followers", "indie"]
        );
        assert_eq!(texts(None), ["1,200 followers", "indie"]);
    }

    #[test]
    fn artist_liked_count_label_handles_singular_and_plural() {
        assert_eq!(
            artist_liked_count_label(Locale::English, 1),
            "You've liked 1 song"
        );
        assert_eq!(
            artist_liked_count_label(Locale::English, 12),
            "You've liked 12 songs"
        );
    }

    #[test]
    fn artist_liked_page_round_trips_encoding() {
        let page = Page::ArtistLikedSongs("art123".into());
        assert_eq!(page.encode(), "artist-liked:art123");
        assert_eq!(Page::decode("artist-liked:art123"), Some(page));
    }
}
