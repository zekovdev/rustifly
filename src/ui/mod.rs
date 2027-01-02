//! Window layout: panels, overlays, keyboard shortcuts.

use std::sync::Arc;

pub mod artist;
pub mod collection;
pub(crate) mod devices;
mod dialogs;
pub mod dock;
mod equalizer;
pub(crate) mod friends;
pub mod home;
mod keys;
pub mod library;
mod line;
mod listening;
pub mod login;
mod looks;
mod lyrics;
pub mod new_releases;
pub mod palette;
pub mod player_bar;
mod prerelease;
mod pulse;
pub mod queue;
pub mod radio;
pub mod search;
pub mod settings;
pub mod show;
pub mod sidebar;
mod soloist;
pub(crate) mod studio;
pub mod topbar;
mod tune;
mod update;
pub mod widgets;
use egui::{Align2, Color32, Context, CornerRadius, Frame, Id, Margin, Rect, Stroke, vec2};

use crate::api::models::pick_image;
use crate::app::App;
use crate::backend::AuthStatus;
use crate::model::{Action, Loadable, Page, ToastKind};
use crate::theme::{self, Icon};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    if !studio::is_open(ctx) {
        keys::handle(app, ctx);
    }
    backdrop(app, ui);
    let signed_in = app.is_connected() && app.user.is_some();
    let connecting = matches!(app.auth, AuthStatus::Connecting | AuthStatus::Starting)
        || (app.is_connected() && app.user.is_none());
    if !signed_in || *app.page() != Page::SoundStudio || app.lyrics_fullscreen.is_some() {
        app.listening_lab = None;
    }
    if !signed_in {
        player_bar::end_tint_session(ctx);
        login::show(app, ui, connecting);
        keep_room_for_panels(app, ctx);
        update::show(app, ctx);
        toasts(app, ctx, 20.0);
        caption_buttons(ui, &app.palette, app.locale);
        fastframe_titlebar::resize(ui);
        return;
    }
    let soloist_view = app.soloist_view();
    if soloist_view != crate::app::SoloistView::App {
        player_bar::end_tint_session(ctx);
        if soloist_view == crate::app::SoloistView::Loading {
            login::show(app, ui, true);
        } else {
            soloist::onboarding(app, ui);
        }
        keep_room_for_panels(app, ctx);
        toasts(app, ctx, 20.0);
        caption_buttons(ui, &app.palette, app.locale);
        fastframe_titlebar::resize(ui);
        return;
    }
    if titlebar_spans_window(cfg!(target_os = "macos"), fastframe_titlebar::enabled()) {
        fastframe_titlebar::drag(
            ui,
            Rect::from_min_size(
                ui.max_rect().min,
                vec2(
                    ui.max_rect().width(),
                    theme::top_bar_height() + theme::titlebar_inset(ui.ctx()),
                ),
            ),
        );
    }
    if app.lyrics_fullscreen.is_none() {
        dock::show(app, ui);
    }
    player_bar::show(app, ui);
    if app.lyrics_fullscreen.is_some() {
        lyrics::fullscreen(app, ui);
    } else {
        if app.show_queue_panel && app.show_lyrics_panel && !dual_panels(app, ctx) {
            app.show_lyrics_panel = false;
        }
        sidebar::show(app, ui);
        if app.show_queue_panel {
            queue::side_panel(app, ui);
        }
        if app.show_lyrics_panel {
            lyrics::side_panel(app, ui);
        }
        if app.show_friends_panel {
            friends::side_panel(app, ui);
        }
        central(app, ui);
    }
    keep_room_for_panels(app, ctx);
    // The same overlays the immersive branch draws. Both call this one
    // function, so neither can be missing an overlay the other has.
    modals(app, ctx);
    update::show(app, ctx);
    widgets::drag_ghost(ctx, &app.palette, app.locale);
    toasts(app, ctx, theme::PLAYER_BAR_HEIGHT + 16.0);
    // Full screen lyrics are dark whatever the theme.
    let palette = if app.lyrics_fullscreen.is_some() {
        app.palette.skin.palette(true)
    } else {
        app.palette
    };
    caption_buttons(ui, &palette, app.locale);
    fastframe_titlebar::resize(ui);
}

/// The liquid behind every panel, in the playing cover's colours.
fn backdrop(app: &mut App, ui: &egui::Ui) {
    let now = app.reading_now();
    let playing = now.as_ref().is_some_and(|now| now.playing);
    let seen = ui.input(|input| input.focused) || measuring();
    let moving = playing && seen && app.motion_fps().is_some();
    let at_rest = pulse::update(app, ui.ctx(), now.as_deref(), moving);
    let url = now
        .as_deref()
        .and_then(|now| now.art_small.as_ref().or(now.art_url.as_ref()))
        .filter(|_| app.settings.accent_from_art)
        .cloned();
    // It rests behind other windows, so a game or a build keeps the machine.
    // Full screen lyrics are white on dark in either theme.
    let palette = if app.lyrics_fullscreen.is_some() {
        app.palette.skin.palette(true)
    } else {
        app.palette
    };
    let veiled = app.lyrics_fullscreen.is_none() && pages(app);
    let wash = if veiled {
        page_wash(app, ui.ctx())
    } else {
        None
    };
    app.liquid.paint(
        ui,
        &palette,
        &crate::liquid::Scene {
            art: app.backend.art(),
            url: url.as_deref(),
            moving,
            at_rest,
            veiled,
            wash,
        },
    );
}

/// Whether the window shows pages, not a sign-in screen.
fn pages(app: &App) -> bool {
    app.is_connected() && app.user.is_some() && app.soloist_view() == crate::app::SoloistView::App
}

fn scrolled_id(page: &Page) -> Id {
    Id::unique(("page-scrolled", page.encode()))
}

/// The colour of the page's own cover, falling from the window's top. It
/// belongs to the page's header, so it scrolls away with it. The offset is
/// known once the page has been laid out, so the previous frame's serves.
fn page_wash(app: &mut App, ctx: &Context) -> Option<crate::liquid::Wash> {
    let tint = page_tint(app);
    let page = app.page();
    let overview = matches!(
        page,
        Page::Home | Page::Search | Page::Settings | Page::SoundStudio | Page::Tune | Page::Queue
    );
    // Countdown pages own their hero gradient.
    let countdown = matches!(page, Page::Album(id)
        if app.album_pages.get(id).is_some_and(|page| page.prerelease.is_some()));
    if countdown {
        return None;
    }
    let scrolled = ctx
        .data(|data| data.get_temp::<f32>(scrolled_id(page)))
        .unwrap_or(0.0);
    header_wash(&app.palette, overview, tint).map(|(color, strength)| crate::liquid::Wash {
        color,
        strength,
        scrolled,
    })
}

/// Whether the surface keeps moving behind other windows, so its cost can be
/// measured without taking the focus: `RUSTIFLY_MEASURE=1` in a demo build.
fn measuring() -> bool {
    #[cfg(feature = "demo")]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("RUSTIFLY_MEASURE").is_some())
    }
    #[cfg(not(feature = "demo"))]
    false
}

/// The frame of a panel beside the page: clear, with room around the glass.
/// `inner` is the space inside the sheet.
fn sheet_frame(inner: Margin, left: bool, right: bool) -> Frame {
    let gap = crate::liquid::GAP as i8;
    Frame::new().inner_margin(inner).outer_margin(Margin {
        left: if left { gap } else { 0 },
        right: if right { gap } else { 0 },
        top: gap,
        bottom: gap,
    })
}

/// How long a page and a panel take to come in, and how far they travel.
const PAGE_SECONDS: f32 = 0.31;
const PAGE_RISE: f32 = 6.0;
const PANEL_SECONDS: f32 = 0.25;
const PANEL_SLIDE: f32 = 28.0;

/// Shows what is new in the window, fading and sliding in by `from`.
fn enter<R>(
    ui: &mut egui::Ui,
    id: Id,
    seconds: f32,
    from: egui::Vec2,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let part = crate::motion::entrance(ui.ctx(), id, seconds);
    let shown = |ui: &mut egui::Ui| {
        ui.multiply_opacity(if seconds == PAGE_SECONDS {
            0.64 + 0.36 * part
        } else {
            part
        });
        add_contents(ui)
    };
    if part >= 1.0 {
        // The scope the transform makes too, so every id inside stays.
        return ui.scope(shown).inner;
    }
    let away = (from * (1.0 - part)).round();
    ui.with_visual_transform(egui::emath::TSTransform::from_translation(away), shown)
        .inner
}

/// Shows a panel's contents, glass and all, coming in from its side.
fn enter_panel(ui: &mut egui::Ui, id: &str, left: bool, add_contents: impl FnOnce(&mut egui::Ui)) {
    let from = if left { -PANEL_SLIDE } else { PANEL_SLIDE };
    enter(
        ui,
        Id::unique(id),
        PANEL_SECONDS,
        vec2(from, 0.0),
        add_contents,
    );
}

/// Paints the glass of a panel shown with [`sheet_frame`], before its content.
fn sheet(ui: &egui::Ui, palette: &theme::Palette, inner: Margin, kind: crate::liquid::Glass) {
    crate::liquid::glass(ui, palette, ui.max_rect() + inner, kind);
}

/// Everything drawn over the page, whichever view is under it: the device
/// picker, a dialog, and the Go to palette. Both the ordinary window and the
/// immersive one call this, so an overlay cannot be present in one and missing
/// from the other.
pub(crate) fn modals(app: &mut App, ctx: &Context) {
    studio::show(app, ctx);
    devices::popup(app, ctx);
    // `dialogs::show` steps aside for the palette, which draws its own modal.
    dialogs::show(app, ctx);
    palette::show(app, ctx);
}

/// Prefer room for the panels and page without demanding a window wider
/// than its monitor. Keep the base minimum on very small screens.
fn main_min_width(page: f32, sidebar: bool, right_panel: bool, monitor: Option<f32>) -> f32 {
    let sidebar = if sidebar { SIDEBAR_MIN_WIDTH } else { 0.0 };
    let right = if right_panel {
        theme::SIDE_PANEL_MIN_WIDTH
    } else {
        0.0
    };
    let desired = dock::WIDTH + sidebar + right + page;
    // Keep room for the native window frame on a portrait display, even
    // when open panels would prefer more width than the screen can hold.
    let available = monitor
        .filter(|width| width.is_finite() && *width > 0.0)
        .map_or(f32::INFINITY, |width| (width - 16.0).floor());
    desired.min(available).max(crate::window::MAIN_MIN_SIZE[0])
}

/// The sidebar's narrowest width.
pub(crate) const SIDEBAR_MIN_WIDTH: f32 = 210.0;

/// Raise the window's minimum width while the Queue or Lyrics panel is open,
/// so even at its narrowest the page beside the panels keeps the room its
/// top bar needs (#624), and lower it again once they close. Window managers
/// that tile ignore the minimum; the panels still give way there.
/// The monitor's width caps this request so portrait displays can hold it.
///
/// Full-screen lyrics draw no sidebar or side panel (an open queue becomes a
/// column inside them), so they ask for no room for them. A screen narrower
/// than the panels' minimum, such as a portrait monitor, then holds the
/// full-screen window without a minimum wider than itself (#783).
fn keep_room_for_panels(app: &App, ctx: &Context) {
    if crate::window::fixed_size() {
        return;
    }
    let panels = app.lyrics_fullscreen.is_none()
        && app.is_connected()
        && app.user.is_some()
        && app.soloist_view() == crate::app::SoloistView::App;
    let width = main_min_width(
        topbar::least_width(ctx),
        panels && app.settings.sidebar_visible,
        panels && (app.show_queue_panel || app.show_lyrics_panel || app.show_friends_panel),
        ctx.input(|input| input.viewport().monitor_size.map(|size| size.x)),
    )
    .round();
    let id = Id::unique("main-min-width");
    let target = (width, ctx.pixels_per_point());
    // The backend stores a physical minimum. Apply it on startup and again
    // after a DPI or zoom change, even when the logical width stays the same.
    if ctx.data(|data| data.get_temp::<(f32, f32)>(id)) != Some(target) {
        ctx.data_mut(|data| data.insert_temp(id, target));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(vec2(
            width,
            crate::window::MAIN_MIN_SIZE[1],
        )));
    }
}

/// How a resizable side panel fits beside the page.
pub(crate) struct PanelFit {
    /// The widths the panel may take this frame.
    pub range: std::ops::RangeInclusive<f32>,
    /// Whether the room the page needs holds the panel under the width the
    /// person chose for it.
    pub yielding: bool,
}

/// Fit a side panel between `range` and the page beside it. The panel gives
/// up width, down to its minimum, so the page keeps `room_for_page`, the
/// least its top bar needs (#624). The width chosen for the panel stays in
/// the settings and comes back once the window widens again.
///
/// `room` is what the panel and everything after it share. `ui` is the one
/// the panel is shown in: since egui 0.37 a panel's id comes from its parent
/// `Ui` and its salt.
pub(crate) fn yielding_panel(
    ui: &egui::Ui,
    id: &str,
    range: std::ops::RangeInclusive<f32>,
    chosen: f32,
    room: f32,
) -> PanelFit {
    let (min, max) = range.into_inner();
    let max = max.min(room).max(min);
    let width = chosen.clamp(min, max);
    // egui remembers the width the panel last drew at. While nobody drags
    // its handle, hand it back the chosen width, either way: a resize made
    // elsewhere (the fullscreen queue column shares the queue width) shows
    // here too, and the panel never writes a stale width back over it.
    let ctx = ui.ctx();
    let id = ui.make_persistent_id(id);
    if !ctx.is_being_dragged(id.with("__resize"))
        && let Some(mut state) = egui::containers::panel::PanelState::load(ctx, id)
        && (state.outer_rect.width() - width).abs() > 0.5
    {
        state.outer_rect.set_width(width);
        ctx.data_mut(|data| data.insert_persisted(id, state));
    }
    PanelFit {
        range: min..=max,
        yielding: max < chosen - 0.5,
    }
}

/// Whether the person is dragging the resize handle of the panel `id`
/// shown in `ui` right now.
pub(crate) fn panel_dragged(ui: &egui::Ui, id: &str) -> bool {
    ui.ctx()
        .is_being_dragged(ui.make_persistent_id(id).with("__resize"))
}

/// Whether a panel's new width is one the person chose: it moved while not
/// held back by the page, or by their own drag.
pub(crate) fn panel_width_chosen(ui: &egui::Ui, id: &str, fit: &PanelFit) -> bool {
    !fit.yielding || panel_dragged(ui, id)
}

/// The id of the panel `id` shown in the root `Ui`, as the app shows its
/// side panels and player bar.
#[cfg(test)]
pub(crate) fn root_panel_id(id: &str) -> Id {
    egui::ViewportId::ROOT.root_ui_id().with(id)
}

/// Keeps the most recent loading preview of each metadata type available to
/// the loaded hero as an artwork fallback. The fixed typed slot bounds this to
/// one playlist, album, artist, and show instead of scanning known metadata on
/// every loaded frame.
fn loading_preview<T>(
    ctx: &Context,
    key: &str,
    details: &Loadable<T>,
    known: impl FnOnce() -> Option<T>,
) -> Option<Arc<T>>
where
    T: Send + Sync + 'static,
{
    let memory_id = Id::unique("collection-loading-preview");
    let key = Id::unique(key);
    if details.get().is_some() {
        ctx.data(|data| data.get_temp::<(Id, Arc<T>)>(memory_id))
            .filter(|(stored_key, _)| *stored_key == key)
            .map(|(_, preview)| preview)
    } else {
        let preview = known().map(Arc::new);
        ctx.data_mut(|data| match &preview {
            Some(preview) => {
                data.insert_temp(memory_id, (key, Arc::clone(preview)));
            }
            None => data.remove::<(Id, Arc<T>)>(memory_id),
        });
        preview
    }
}

fn page_tint(app: &mut App) -> Option<Color32> {
    let page = app.page().clone();
    let image = match &page {
        Page::Playlist(id) => app
            .playlist_pages
            .get(id)
            .and_then(|page| page.playlist.get())
            .or_else(|| app.known_playlist(id))
            .and_then(|playlist| pick_image(&playlist.images, 64))
            .map(str::to_string),
        Page::Album(id) => app
            .album_pages
            .get(id)
            .and_then(|page| page.album.get())
            .or_else(|| app.known_album(id))
            .and_then(|album| pick_image(&album.images, 64))
            .map(str::to_string),
        Page::Artist(id) | Page::ArtistLikedSongs(id) => app
            .artist_pages
            .get(id)
            .and_then(|page| page.artist.get())
            .or_else(|| app.known_artist(id))
            .and_then(|artist| pick_image(&artist.images, 64))
            .map(str::to_string),
        Page::Show(id) => app
            .show_pages
            .get(id)
            .and_then(|page| page.show.get())
            .or_else(|| app.known_show(id))
            .and_then(|show| pick_image(&show.images, 64))
            .map(str::to_string),
        Page::Radio(seed) => pick_image(&app.radio_images(seed), 64).map(str::to_string),
        Page::LikedSongs => {
            return app
                .settings
                .accent_from_art
                .then_some(Color32::from_rgb(0x50, 0x38, 0xc8));
        }
        _ => None,
    };
    if !app.settings.accent_from_art && image.is_some() {
        return None;
    }
    match image {
        Some(url) => app.tint_for(Some(&url)).or_else(|| app.now_playing_tint()),
        None => app.now_playing_tint(),
    }
}

fn central(app: &mut App, ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(sheet_frame(Margin::ZERO, true, true))
        .show(ui, |ui| {
            let palette = app.palette;
            if palette.material().page.is_some() {
                sheet(ui, &palette, Margin::ZERO, crate::liquid::Glass::Page);
            }
            let page = app.page().clone();
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            // egui fades a scrolled page's edge into the panel's plain
            // colour, which shows as a pale band over a cover's tint; the
            // page dissolves into the liquid instead.
            ui.spacing_mut().scroll.fade.strength = 0.0;
            topbar::show(app, ui);
            // One banner at a time: a song that will not play matters more
            // than a slow app, which waits its turn.
            if app.dialog.is_none() && page != Page::Settings {
                if app.soloist_waiting() {
                    // Keep the page in place during normal device discovery.
                    // Errors, setup and extended waits still get the banner.
                    if !app.browsing_during_startup() {
                        soloist::banner(app, ui);
                    }
                } else if app.audio_key_banner {
                    audio_key_banner(app, ui);
                } else if app.slow_banner {
                    slow_banner(app, ui);
                }
            }
            let page_key = page.encode();
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some((_, offset)) = app.restore_scroll.take().filter(|(at, _)| *at == page_key) {
                area = area.vertical_scroll_offset(offset);
            }
            let scroll = crate::autoscroll::show(
                ui,
                ("page", &page_key),
                area,
                egui::Vec2b::new(false, true),
                |ui| {
                    let content = Frame::new().inner_margin(Margin {
                        left: widgets::PAGE_PADDING as i8,
                        right: widgets::PAGE_PADDING as i8,
                        top: 4,
                        bottom: 48,
                    });
                    let came = Id::unique(("page-came", &page_key));
                    let offset = match &page {
                        Page::Album(_) | Page::Artist(_) | Page::Playlist(_) | Page::Show(_) => {
                            vec2(PAGE_RISE, 6.0)
                        }
                        Page::Home => vec2(-PAGE_RISE * 0.6, 8.0),
                        _ => vec2(0.0, PAGE_RISE),
                    };
                    enter(ui, came, PAGE_SECONDS, offset, |ui| {
                        content.show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            match page {
                                Page::Home => home::show(app, ui),
                                Page::TopSongs => collection::top_songs(app, ui),
                                Page::NewReleases => new_releases::page(app, ui),
                                Page::Search => search::show(app, ui),
                                Page::LikedSongs => collection::liked(app, ui),
                                Page::Albums | Page::Artists | Page::Podcasts | Page::Episodes => {
                                    library::show(app, ui, page)
                                }
                                Page::Playlist(id) => collection::playlist(app, ui, &id),
                                Page::Album(id) => collection::album(app, ui, &id),
                                Page::Artist(id) => artist::show(app, ui, &id),
                                Page::ArtistLikedSongs(id) => artist::liked_songs(app, ui, &id),
                                Page::Show(id) => show::show(app, ui, &id),
                                Page::Radio(seed) => radio::radio(app, ui, &seed),
                                Page::Queue => queue::page(app, ui),
                                Page::Settings => settings::show(app, ui),
                                Page::SoundStudio => listening::show(app, ui),
                                Page::Tune => tune::show(app, ui),
                            }
                        });
                    });
                    if app.dialog.is_none() && !app.show_devices {
                        keys::scroll_page(ui);
                    }
                },
            );
            let offset = scroll.state.clamped_offset().y;
            let below = scroll.content_size.y - scroll.inner_rect.height() - offset;
            app.page_scroll = Some((page_key, offset));
            ui.ctx()
                .data_mut(|data| data.insert_temp(scrolled_id(app.page()), offset));
            // Rows melt away at the page's edges instead of being cut.
            let area = scroll.inner_rect;
            let top = Rect::from_min_size(area.min, vec2(area.width(), EDGE_TOP));
            crate::liquid::dissolve(ui, &palette, top, true, offset / 24.0);
            let bottom = Rect::from_min_max(area.max - vec2(area.width(), EDGE_BOTTOM), area.max);
            crate::liquid::dissolve(ui, &palette, bottom, false, below / 24.0);
        });
}

/// How far a scrolled page takes to melt into the window at its edges.
const EDGE_TOP: f32 = 26.0;
const EDGE_BOTTOM: f32 = 40.0;

/// A strip under the top bar suggesting a personal app, after Spotify
/// told the shared app, which only listeners signed in before 0.14.2 still
/// use, that it sent too many requests. It stays put while the
/// page scrolls, and goes when it is closed.
fn slow_banner(app: &mut App, ui: &mut egui::Ui) {
    use crate::i18n::gettext;
    let locale = app.locale;
    banner(
        app,
        ui,
        &gettext(locale, "Spotify is being slow on the shared sign-in."),
        &gettext(
            locale,
            "Rustifly no longer offers the shared sign-in, and Spotify can stop accepting it at any time. Register Rustifly and you won't have to wait.",
        ),
        false,
        vec![
            (
                gettext(locale, "Register Rustifly"),
                Action::OpenPersonalAppSetup,
            ),
            (
                // Translators: a button that opens a page explaining why
                // the banner it sits in appeared.
                gettext(locale, "Why?"),
                Action::OpenGuide(crate::opener::Guide::RateLimits),
            ),
        ],
        Some(Action::CloseSlowBanner),
    );
}

/// A strip under the top bar after Spotify refused the key that decrypts a
/// song on this computer, offering another Spotify device, which fetches
/// its own audio, and the guide's explanation.
fn audio_key_banner(app: &mut App, ui: &mut egui::Ui) {
    use crate::i18n::gettext;
    let locale = app.locale;
    banner(
        app,
        ui,
        &gettext(
            locale,
            "Spotify won't let this computer play this song right now.",
        ),
        &gettext(
            locale,
            "Spotify refused the key that unlocks the audio. Rustifly can't fix that, but it sometimes clears up on its own. You can still play on your phone or another Spotify device.",
        ),
        false,
        vec![
            (
                gettext(locale, "Play on another device"),
                Action::PlayOnAnotherDevice,
            ),
            (
                gettext(locale, "Why?"),
                Action::OpenGuide(crate::opener::Guide::AudioKey),
            ),
        ],
        Some(Action::CloseAudioKeyBanner),
    );
}

/// A notice under the top bar: a bold line, with a spinner while `busy`, a
/// sentence or two, its buttons with the main one first, and a close button
/// unless the notice goes by itself.
fn banner(
    app: &mut App,
    ui: &mut egui::Ui,
    title: &str,
    text: &str,
    busy: bool,
    buttons: Vec<(std::borrow::Cow<'static, str>, Action)>,
    close: Option<Action>,
) {
    use crate::i18n::gettext;
    let palette = app.palette;
    let locale = app.locale;
    Frame::new()
        .outer_margin(Margin {
            left: widgets::PAGE_PADDING as i8,
            right: widgets::PAGE_PADDING as i8,
            top: 0,
            bottom: 8,
        })
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .inner_margin(Margin {
            left: 16,
            right: 6,
            top: 12,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if let Some(close) = close
                    && theme::icon_button(
                        ui,
                        Icon::X,
                        16.0,
                        palette.secondary,
                        palette.text,
                        &gettext(locale, "Close banner"),
                    )
                    .clicked()
                {
                    app.actions.push(close);
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    ui.horizontal(|ui| {
                        if busy {
                            theme::spinner(ui, 14.0, palette.accent);
                        }
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(title)
                                    .font(theme::bold(14.0))
                                    .color(palette.text),
                            )
                            .wrap(),
                        );
                    });
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(text)
                                .font(theme::regular(13.0))
                                .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    if !buttons.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for (index, (label, action)) in buttons.into_iter().enumerate() {
                                if theme::pill_button(ui, &palette, &label, index == 0).clicked() {
                                    app.actions.push(action);
                                }
                            }
                        });
                    }
                });
            });
        });
}

/// The colour that falls from a page's header and its strength: the art's,
/// on a cover's own page only, or else the palette's `tint`, whose alpha is its
/// strength. `None` leaves the plain glass.
fn header_wash(
    palette: &theme::Palette,
    overview: bool,
    art: Option<Color32>,
) -> Option<(Color32, f32)> {
    if let Some(art) = art {
        return (!overview).then_some((art, 0.40));
    }
    let [r, g, b, alpha] = palette.tint.to_srgba_unmultiplied();
    (alpha > 0).then(|| (Color32::from_rgb(r, g, b), f32::from(alpha) / 255.0))
}

/// Without a native title bar, the top of every panel drags the window, not
/// only the page's top bar.
const fn titlebar_spans_window(on_macos: bool, custom_titlebar: bool) -> bool {
    on_macos || custom_titlebar
}

/// The room the top bar's own controls need beside the caption buttons: the
/// 760-point minimum with the default 250-point sidebar leaves 510 points.
const TOPBAR_MIN_CONTENT: f32 = 510.0;

/// What the queue's tabs with their buttons, and the lyrics' title with its
/// buttons, need beside the window buttons.
const QUEUE_HEADER_WIDTH: f32 = 220.0;
const LYRICS_HEADER_WIDTH: f32 = 150.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WindowControlsReservation {
    pub topbar_width: f32,
    pub topbar_top: f32,
    pub queue: PanelSpace,
    pub lyrics: PanelSpace,
}

/// The room a side panel's header leaves for the window buttons: at its right
/// end, or above it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PanelSpace {
    pub right: f32,
    pub top: f32,
}

/// The caption buttons on the right belong to the outermost header: the
/// queue's or the lyrics' when either panel is open, otherwise the top bar,
/// beside its controls or above them when the page is too narrow.
fn controls_reservation(
    footprint: fastframe_titlebar::Footprint,
    queue: bool,
    lyrics: bool,
    topbar_width: f32,
) -> WindowControlsReservation {
    let mut space = WindowControlsReservation {
        topbar_width: 0.0,
        topbar_top: 0.0,
        queue: PanelSpace::default(),
        lyrics: PanelSpace::default(),
    };
    if footprint.right <= 0.0 {
        return space;
    }
    // A panel's contents end this far before the window does.
    let inside = theme::PANEL_INSET;
    let panel = |content: f32| {
        let reserve = fastframe_titlebar::Footprint {
            right: (footprint.right - inside + 6.0).max(0.0),
            ..footprint
        }
        .reserve(topbar_width, content);
        PanelSpace {
            right: reserve.inline_width,
            top: reserve.push_down,
        }
    };
    if queue {
        space.queue = panel(QUEUE_HEADER_WIDTH);
    } else if lyrics {
        space.lyrics = panel(LYRICS_HEADER_WIDTH);
    } else {
        let reserve = footprint.reserve(topbar_width, TOPBAR_MIN_CONTENT);
        space.topbar_width = reserve.inline_width;
        space.topbar_top = reserve.push_down;
    }
    space
}

/// Left-hand Linux controls sit above the sidebar's navigation rows.
pub(super) fn linux_left_controls_inset(ctx: &egui::Context) -> f32 {
    if !cfg!(target_os = "linux") {
        return 0.0;
    }
    let footprint = fastframe_titlebar::footprint(ctx, theme::CUSTOM_TOP_BAR_HEIGHT);
    if footprint.left > 0.0 {
        footprint.height
    } else {
        0.0
    }
}

pub(super) fn window_controls_reservation(
    ctx: &egui::Context,
    queue: bool,
    lyrics: bool,
    topbar_width: f32,
) -> WindowControlsReservation {
    controls_reservation(
        fastframe_titlebar::footprint(ctx, theme::CUSTOM_TOP_BAR_HEIGHT),
        queue,
        lyrics,
        topbar_width,
    )
}

/// The middle of the row the window buttons sit in, from the window's top.
/// The headers beside them and the search field share it.
const CAPTION_MIDDLE: f32 = theme::CUSTOM_TOP_BAR_HEIGHT / 2.0 + 10.0;

/// The header of a side panel: `left` from its left edge, `right` towards its
/// right. Under the window buttons it shares their line and ends before them,
/// or, in a panel too narrow for both, sits below them.
pub(super) fn panel_header(
    ui: &mut egui::Ui,
    space: PanelSpace,
    left: impl FnOnce(&mut egui::Ui),
    right: impl FnOnce(&mut egui::Ui),
) {
    const HEIGHT: f32 = 36.0;
    let area = ui.available_rect_before_wrap();
    let window = ui.ctx().content_rect();
    let top = if cfg!(windows) && fastframe_titlebar::visible(ui.ctx()) {
        window.top() + CAPTION_MIDDLE - HEIGHT / 2.0 + space.top
    } else {
        area.top() + space.top
    };
    let row = Rect::from_min_max(
        egui::pos2(area.left(), top),
        egui::pos2(area.right() - space.right, top + HEIGHT),
    );
    let mut header = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    egui::Sides::new()
        .height(HEIGHT)
        .shrink_left()
        .show(&mut header, left, right);
    let bottom = header.min_rect().bottom().max(row.bottom());
    ui.add_space((bottom - area.top() + 8.0).max(0.0));
}

/// Draws the window buttons in the top right corner: thin glyphs that take a
/// soft round ground under the pointer, red for closing. GNOME keeps the
/// buttons its own settings ask for.
fn caption_buttons(ui: &mut egui::Ui, palette: &theme::Palette, locale: crate::i18n::Locale) {
    use crate::i18n::gettext;
    // Literal calls, so xgettext extracts each label.
    let minimize = gettext(locale, "Minimize");
    let maximize = gettext(locale, "Maximize");
    let restore = gettext(locale, "Restore");
    let close = gettext(locale, "Close");
    if !cfg!(windows) {
        let style = fastframe_titlebar::Style {
            icon: palette.text,
            button: palette.surface_hover,
            header_height: theme::CUSTOM_TOP_BAR_HEIGHT,
        };
        let labels = fastframe_titlebar::Labels {
            minimize: &minimize,
            maximize: &maximize,
            restore: &restore,
            close: &close,
        };
        fastframe_titlebar::controls(ui, &style, &labels);
        return;
    }
    if !fastframe_titlebar::visible(ui.ctx()) {
        return;
    }
    let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
    // Against the window's edges while maximized, so a pointer thrown into
    // the corner closes it; otherwise clear of the resize border.
    let edge = if maximized { 0.0 } else { CAPTION_EDGE };
    let footprint = fastframe_titlebar::footprint(ui.ctx(), theme::CUSTOM_TOP_BAR_HEIGHT);
    let buttons = [
        (&minimize, egui::ViewportCommand::Minimized(true)),
        (
            if maximized { &restore } else { &maximize },
            egui::ViewportCommand::Maximized(!maximized),
        ),
        (&close, egui::ViewportCommand::Close),
    ];
    egui::Area::new(egui::Id::unique("caption-buttons"))
        .anchor(egui::Align2::RIGHT_TOP, vec2(0.0, 0.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            let size = vec2(footprint.right, CAPTION_MIDDLE * 2.0);
            let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            // One capsule holds all three, so they read as the window's and
            // not as more of the panel's own buttons.
            let capsule = Rect::from_min_size(
                egui::pos2(
                    area.right() - CAPTION_INSET - 3.0 * CAPTION_CELL.x,
                    area.top() + CAPTION_MIDDLE - CAPTION_CELL.y / 2.0,
                ),
                vec2(3.0 * CAPTION_CELL.x, CAPTION_CELL.y),
            );
            ui.painter()
                .rect_filled(capsule, CAPTION_CELL.y / 2.0, palette.surface);
            for (index, (label, command)) in buttons.into_iter().enumerate() {
                let cell = Rect::from_min_size(
                    capsule.min + vec2(index as f32 * CAPTION_CELL.x, 0.0),
                    CAPTION_CELL,
                );
                let left = cell.left();
                let right = if index == 2 {
                    area.right() - edge
                } else {
                    cell.right()
                };
                let hit = Rect::from_min_max(
                    egui::pos2(left, area.top() + edge),
                    egui::pos2(right, area.bottom()),
                );
                let response = ui.interact(
                    hit,
                    egui::Id::unique("caption-button").with(index),
                    egui::Sense::click(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, label.as_ref())
                });
                caption_button(ui, palette, cell, index, maximized, &response);
                if response.clicked() {
                    ui.ctx().send_viewport_cmd(command);
                }
            }
        });
}

/// How far the window buttons keep from the edge that resizes the window.
const CAPTION_EDGE: f32 = 5.0;
/// Each button's part of the capsule, and the capsule's distance from the
/// window's right edge, which clears the edge of a sheet below it.
const CAPTION_CELL: egui::Vec2 = vec2(30.0, 28.0);
const CAPTION_INSET: f32 = 17.0;

fn caption_button(
    ui: &egui::Ui,
    palette: &theme::Palette,
    cell: Rect,
    index: usize,
    maximized: bool,
    response: &egui::Response,
) {
    let closes = index == 2;
    let ease = |part: &str, on: bool, time: f32| {
        ui.ctx()
            .animate_bool_with_time(response.id.with(part), on, time)
    };
    let near = ease("near", response.hovered() || response.has_focus(), 0.14);
    let down = ease("down", response.is_pointer_button_down_on(), 0.07);
    let painter = ui.painter();
    if near > 0.0 {
        let ground = if closes {
            Color32::from_rgb(0xe5, 0x48, 0x4d)
        } else {
            palette.surface_active
        };
        let shape = cell.shrink(2.0 + (1.0 - near) * 3.0 + down);
        painter.rect_filled(shape, shape.height() / 2.0, ground.gamma_multiply(near));
    }
    let lit = if closes { Color32::WHITE } else { palette.text };
    let color = palette.secondary.lerp_to_gamma(lit, near);
    let stroke = egui::Stroke::new(1.5, color);
    // Lines stay crisp on whole pixels, and end round.
    let center = egui::pos2(
        painter.round_to_pixel_center(cell.center().x),
        painter.round_to_pixel_center(cell.center().y),
    );
    let line = |from: egui::Vec2, to: egui::Vec2| {
        painter.line_segment([center + from, center + to], stroke);
        for end in [from, to] {
            painter.circle_filled(center + end, stroke.width / 2.0, color);
        }
    };
    match index {
        0 => line(vec2(-4.5, 0.0), vec2(4.5, 0.0)),
        1 if maximized => {
            let front = Rect::from_center_size(center + vec2(-1.0, 1.0), vec2(7.0, 7.0));
            painter.rect_stroke(front, 2.0, stroke, egui::StrokeKind::Middle);
            line(vec2(-1.5, -5.0), vec2(3.5, -5.0));
            line(vec2(3.5, -5.0), vec2(5.0, -3.5));
            line(vec2(5.0, -3.5), vec2(5.0, 1.5));
        }
        1 => {
            painter.rect_stroke(
                Rect::from_center_size(center, vec2(9.0, 9.0)),
                2.5,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        _ => {
            line(vec2(-4.0, -4.0), vec2(4.0, 4.0));
            line(vec2(-4.0, 4.0), vec2(4.0, -4.0));
        }
    }
}

pub fn blend(base: Color32, tint: Color32, amount: f32) -> Color32 {
    let a = egui::Rgba::from(base);
    let b = egui::Rgba::from(tint);
    let mixed = a * (1.0 - amount) + b * amount;
    let mut color = Color32::from(mixed);
    color[3] = 255;
    color
}

/// How long a toast takes to fade in, and to fade out at the end of its
/// life.
const TOAST_FADE_IN: f32 = 0.28;
const TOAST_FADE_OUT: f32 = 0.4;

/// How much of a toast `age` seconds old shows: it fades in and, at the end
/// of its life, out.
fn toast_opacity(age: f32) -> f32 {
    let life = crate::app::TOAST_LIFETIME.as_secs_f32();
    if age < TOAST_FADE_IN {
        age / TOAST_FADE_IN
    } else {
        ((life - age) / TOAST_FADE_OUT).clamp(0.0, 1.0)
    }
}

/// When the toasts of these `ages` next need a frame: at once while one
/// fades, otherwise when the next starts to fade out or, `unfaded`, leaves.
/// `None` with no toasts.
pub(crate) fn toast_wake(
    ages: impl Iterator<Item = f32>,
    unfaded: bool,
) -> Option<std::time::Duration> {
    let life = crate::app::TOAST_LIFETIME.as_secs_f32();
    ages.map(|age| {
        if unfaded {
            return crate::app::TOAST_LIFETIME
                .saturating_sub(std::time::Duration::from_secs_f32(age));
        }
        let fades_out = life - TOAST_FADE_OUT;
        let wait = if age < TOAST_FADE_IN || age >= fades_out {
            0.0
        } else {
            fades_out - age
        };
        std::time::Duration::from_secs_f32(wait.max(0.0))
    })
    .min()
}

fn toasts(app: &mut App, ctx: &egui::Context, bottom_offset: f32) {
    let undo = app
        .undo_timeout()
        .filter(|_| app.dialog.is_none())
        .and_then(|time| {
            ctx.request_repaint_after(time);
            app.undo_label()
        });
    if app.toasts.is_empty() && undo.is_none() {
        return;
    }
    let palette = if app.lyrics_fullscreen.is_some() {
        app.palette.skin.palette(true)
    } else {
        app.palette
    };
    let still = crate::motion::reduced(ctx);
    let frame = theme::popover_frame(palette.overlay, palette.outline, palette.text);
    let sheet = theme::Palette {
        panel: frame
            .fill
            .lerp_to_gamma(app.now_playing_tint().unwrap_or(frame.fill), 0.18),
        ..palette
    };
    let width = (ctx.content_rect().width() - 112.0).clamp(100.0, 320.0);
    egui::Area::new(egui::Id::unique("toasts"))
        .anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -bottom_offset))
        .layout(egui::Layout::top_down(egui::Align::RIGHT))
        .order(if undo.is_some() {
            egui::Order::Foreground
        } else {
            egui::Order::Tooltip
        })
        .interactable(undo.is_some())
        .movable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for toast in &app.toasts {
                if matches!(toast.kind, ToastKind::Info)
                    && undo.as_deref().is_some_and(|label| {
                        label == toast.message || toast.message == "Removed from playlist"
                    })
                {
                    continue;
                }
                let age = toast.created.elapsed().as_secs_f32();
                let alpha = if still { 1.0 } else { toast_opacity(age) };
                let (icon, color) = match toast.kind {
                    ToastKind::Info => (Icon::Check, palette.accent),
                    ToastKind::Error => (Icon::CircleAlert, palette.danger),
                };
                // Lay out each label independently of the preceding toast's width.
                let galley = ui.painter().layout(
                    toast.message.clone(),
                    theme::medium(14.0),
                    palette.text,
                    width,
                );
                let size = vec2(galley.size().x + 68.0, galley.size().y.max(26.0) + 22.0);
                let (bounds, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let bounds = bounds.translate(vec2(0.0, (1.0 - alpha).powi(2) * 9.0));
                {
                    let mut layer = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                    let ui = &mut layer;
                    ui.set_opacity(alpha);
                    let center = egui::pos2(bounds.left() + 26.0, bounds.center().y);
                    let badge = Rect::from_center_size(center, egui::Vec2::splat(28.0));
                    let painter = ui.painter().clone();
                    painter.add(frame.shadow.as_shape(bounds, frame.corner_radius));
                    crate::liquid::glass(ui, &sheet, bounds, crate::liquid::Glass::Notice);
                    painter.rect_stroke(
                        bounds,
                        frame.corner_radius,
                        frame.stroke,
                        egui::StrokeKind::Inside,
                    );
                    painter.circle_filled(center, 14.0, color.gamma_multiply(0.12));
                    painter.circle_stroke(
                        center,
                        13.0,
                        Stroke::new(1.5, color.gamma_multiply(0.22)),
                    );
                    if !still {
                        let remaining =
                            (1.0 - age / crate::app::TOAST_LIFETIME.as_secs_f32()).clamp(0.0, 1.0);
                        let segments = (48.0 * remaining).ceil() as usize;
                        if segments > 0 {
                            let arc = (0..=segments)
                                .map(|i| {
                                    let angle = std::f32::consts::TAU
                                        * (remaining * i as f32 / segments as f32 - 0.25);
                                    center + egui::Vec2::angled(angle) * 13.0
                                })
                                .collect();
                            painter.add(egui::Shape::line(arc, Stroke::new(1.65, color)));
                        }
                    }
                    theme::paint_icon(ui, icon, badge, 16.0, color);
                    let label = Rect::from_min_size(
                        egui::pos2(
                            bounds.left() + 51.0,
                            bounds.center().y - galley.size().y * 0.5,
                        ),
                        galley.size(),
                    );
                    ui.place(label, egui::Label::new(galley).selectable(false));
                }
            }
            if let Some(message) = undo {
                frame
                    .fill(sheet.panel)
                    .inner_margin(egui::Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.;
                            let (badge, _) =
                                ui.allocate_exact_size(vec2(24., 24.), egui::Sense::hover());
                            ui.painter().circle_filled(
                                badge.center(),
                                12.,
                                palette.accent.gamma_multiply(0.14),
                            );
                            theme::paint_icon(ui, Icon::Check, badge, 15., palette.accent);
                            theme::text(ui, message, theme::medium(14.), palette.text);
                            if theme::pill_button(
                                ui,
                                &palette,
                                &crate::i18n::gettext(app.locale, "Undo"),
                                true,
                            )
                            .on_hover_text(keys::platform_shortcut("Ctrl+Z", "Cmd+Z"))
                            .clicked()
                            {
                                app.undo_removal();
                            }
                        });
                    });
            }
        });
    if !app.toasts.is_empty() && !still && app.motion_fps().is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(32));
    }
}

#[cfg(test)]
mod toast_tests {
    use super::*;
    use std::time::Duration;

    /// Toasts ask for frames only while one fades in or out, and wait for
    /// the next fade otherwise. Unfaded, they wait until one leaves.
    #[test]
    fn toasts_wake_the_window_only_to_fade() {
        let wake = |ages: &[f32], unfaded| toast_wake(ages.iter().copied(), unfaded);
        assert_eq!(wake(&[], false), None);
        assert_eq!(wake(&[0.05], false), Some(Duration::ZERO));
        let held = wake(&[1.0], false).unwrap().as_secs_f32();
        assert!((held - 1.8).abs() < 1e-3, "{held}");
        assert_eq!(wake(&[1.0, 2.9], false), Some(Duration::ZERO));
        assert_eq!(wake(&[0.0], true), Some(crate::app::TOAST_LIFETIME));
        assert!(wake(&[0.05, 3.0], true).unwrap() > Duration::from_millis(190));
        let leaves = wake(&[1.0], true).unwrap().as_secs_f32();
        assert!((leaves - 2.2).abs() < 1e-3, "{leaves}");
        assert!(toast_opacity(0.05) < 0.5);
        assert_eq!(toast_opacity(1.0), 1.0);
        assert!(toast_opacity(3.1) < 0.5);
    }
}

#[cfg(test)]
mod window_chrome_tests {
    use super::*;
    use fastframe_titlebar::Footprint;

    /// Windows' three buttons in its 48-point header.
    const BUTTONS: Footprint = Footprint {
        left: 0.0,
        right: 3.0 * 36.0 + 5.0,
        height: theme::CUSTOM_TOP_BAR_HEIGHT,
    };

    #[test]
    fn the_side_panels_drag_a_window_without_a_native_title_bar() {
        assert!(titlebar_spans_window(true, false));
        assert!(titlebar_spans_window(false, true));
        assert!(!titlebar_spans_window(false, false));
    }

    #[test]
    fn caption_space_belongs_to_the_outermost_header() {
        let values = |footprint, queue, lyrics| {
            let space = controls_reservation(footprint, queue, lyrics, f32::INFINITY);
            [
                space.topbar_width,
                space.topbar_top,
                space.queue.right,
                space.lyrics.right,
            ]
        };
        let width = BUTTONS.right;
        let inside = width - theme::PANEL_INSET + 6.0;
        assert_eq!(values(BUTTONS, false, false), [width, 0.0, 0.0, 0.0]);
        assert_eq!(values(BUTTONS, true, false), [0.0, 0.0, inside, 0.0]);
        assert_eq!(values(BUTTONS, false, true), [0.0, 0.0, 0.0, inside]);
        assert_eq!(values(BUTTONS, true, true), [0.0, 0.0, inside, 0.0]);
        // No buttons on the right: full screen, the native frame, macOS's
        // traffic lights, or a GNOME layout with them all on the left.
        let none = Footprint {
            left: 50.0,
            ..Footprint::default()
        };
        for (queue, lyrics) in [(false, false), (true, false), (false, true)] {
            assert_eq!(values(none, queue, lyrics), [0.0; 4]);
        }
    }

    #[test]
    fn a_narrow_panel_puts_its_header_below_the_window_buttons() {
        let queue = controls_reservation(BUTTONS, true, false, 240.0).queue;
        assert_eq!((queue.right, queue.top), (0.0, BUTTONS.height));
        let lyrics = controls_reservation(BUTTONS, false, true, 256.0).lyrics;
        assert_eq!(lyrics.top, 0.0, "the lyrics fit beside them at any width");
    }

    #[test]
    fn minimum_windows_window_stacks_caption_space_above_the_topbar() {
        let available = 760.0 - 250.0;
        let space = controls_reservation(BUTTONS, false, false, available);
        assert_eq!(space.topbar_width, 0.0);
        assert_eq!(space.topbar_top, BUTTONS.height);

        let inline =
            controls_reservation(BUTTONS, false, false, TOPBAR_MIN_CONTENT + BUTTONS.right);
        assert_eq!(inline.topbar_width, BUTTONS.right);
        assert_eq!(inline.topbar_top, 0.0);
    }
}

pub(crate) fn dual_panels(app: &App, ctx: &Context) -> bool {
    let left = if app.settings.sidebar_visible {
        SIDEBAR_MIN_WIDTH
    } else {
        0.0
    };
    ctx.viewport_rect().width()
        >= 96.0 + left + 2.0 * theme::SIDE_PANEL_MIN_WIDTH + topbar::least_width(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_minimum_fits_a_portrait_monitor() {
        let desired = main_min_width(600.0, true, true, None);
        assert!(desired > 1080.0);
        for monitor in [1080.0, 864.0] {
            let width = main_min_width(600.0, true, true, Some(monitor));
            assert_eq!(width, desired.min(monitor - 16.0));
            assert!(width < monitor);
        }
        assert_eq!(main_min_width(600.0, true, true, Some(2560.0)), desired);
        for monitor in [0.0, f32::NAN, f32::INFINITY] {
            assert_eq!(main_min_width(600.0, true, true, Some(monitor)), desired);
        }
        assert_eq!(main_min_width(0.0, false, false, None), 760.0);
        assert_eq!(main_min_width(600.0, true, true, Some(720.0)), 760.0);
    }

    /// A page fades from its cover's colour while art tints the interface,
    /// otherwise from the palette's own wash, and from nothing when the
    /// palette has none.
    #[test]
    fn the_header_fades_from_the_art_or_the_palettes_wash() {
        let mut palette = theme::Palette::dark();
        assert_eq!(header_wash(&palette, false, None), None);

        let art = Color32::from_rgb(0x50, 0x38, 0xc8);
        let page = header_wash(&palette, false, Some(art)).unwrap();
        assert_eq!(page.0, art);
        assert_eq!(
            header_wash(&palette, true, Some(art)),
            None,
            "overviews stay plain"
        );

        palette.tint = Color32::from_black_alpha(24);
        assert_eq!(
            header_wash(&palette, false, None),
            Some((Color32::BLACK, 24.0 / 255.0))
        );
        assert_eq!(
            header_wash(&palette, false, Some(art)).unwrap(),
            page,
            "art wins over the wash"
        );
    }
}
