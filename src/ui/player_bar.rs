//! The now-playing bar along the bottom of the window.

use egui::emath::GuiRounding as _;
use egui::{Align, Color32, Frame, Layout, Margin, Rect, Sense, UiBuilder, Vec2, pos2, vec2};

use crate::app::{App, NowPlaying};
use crate::i18n::gettext;
use crate::model::{Action, DragTrack, Page};
use crate::player::RepeatMode;
use crate::theme::{self, Icon};
use crate::util;

use super::widgets::{PlaylistChecks, SliderEvent, thin_slider, thin_slider_at};

/// How much of the playing art's tint the bar's fill carries.
const TINT_STRENGTH: f32 = 0.12;
/// How long the bar takes to cross over to a new song's tint.
const TINT_FADE_SECONDS: f32 = 0.80;
const TINT_SESSION_ID: &str = "player-bar-tint-session";
/// The playlist checklist a liked song's heart opens.
const LIKED_POPUP_ID: &str = "player-bar-liked-playlists";
/// From this width on the line of progress stands under the buttons alone.
const WIDE: f32 = 1040.0;
/// The longest that line gets there.
const PROGRESS_WIDTH: f32 = 640.0;
/// The cover's side and corners, and how far its middle and the buttons'
/// sit above the bar's, over the line of progress.
const COVER: f32 = 58.0;
/// The cover's side where the bar has its full width.
const COVER_WIDE: f32 = 70.0;
/// The song that comes next, at the right of a roomy bar.
const NEXT_UP: std::ops::RangeInclusive<f32> = 180.0..=250.0;
const LIFT: f32 = 8.0;
/// The play disc.
const PLAY: f32 = 44.0;

/// Forget this bar's animation session while the sign-in screen is shown.
pub(crate) fn end_tint_session(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<TitleChange>(egui::Id::unique("title-transition")));
    ctx.data_mut(|data| data.remove::<u64>(egui::Id::unique(TINT_SESSION_ID)));
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if app.lyrics_fullscreen.is_none() || !app.believed_playing() {
        super::lyrics::reset_idle(ui.ctx());
    }
    if app.lyrics_fullscreen.is_none() || app.palette.dark {
        bar(app, ui);
        return;
    }
    // Full screen lyrics are dark in either theme, and so is their bar.
    let light = app.palette;
    app.palette = light.skin.palette(true);
    // Not a scope: the panel takes its room from this very ui.
    let style = ui.style().clone();
    theme::apply_local(ui, &app.palette);
    bar(app, ui);
    ui.set_style(style);
    app.palette = light;
}

#[derive(Clone)]
struct TitleChange {
    uri: String,
    title: String,
    subtitle: String,
    since: f64,
    previous: Option<(String, String)>,
}
fn transition_title(ui: &mut egui::Ui, now: &NowPlaying, palette: &crate::theme::Palette) {
    if crate::motion::reduced(ui.ctx()) || cfg!(test) {
        return;
    }
    let time = ui.input(|i| i.time);
    let id = egui::Id::unique("title-transition");
    let previous = ui.data_mut(|d| {
        let state = d.get_temp_mut_or_insert_with(id, || TitleChange {
            uri: now.uri.clone(),
            title: now.title.clone(),
            subtitle: now.subtitle.clone(),
            since: time,
            previous: None,
        });
        if state.uri != now.uri {
            state.previous = Some((
                std::mem::replace(&mut state.title, now.title.clone()),
                std::mem::replace(&mut state.subtitle, now.subtitle.clone()),
            ));
            state.uri.clone_from(&now.uri);
            state.since = time;
        }
        let t = ((time - state.since) / 0.40).clamp(0.0, 1.0) as f32;
        if t >= 1.0 {
            state.previous = None;
        }
        state.previous.clone().map(|old| (old, t))
    });
    if let Some(((title, subtitle), t)) = previous {
        let start =
            ui.max_rect().min - vec2(0.0, 7.0 * crate::motion::ease_out((t * 2.7).min(1.0)));
        let opacity = (1.0 - t * 2.7).max(0.0);
        if opacity > 0.0 {
            ui.painter().text(
                start,
                egui::Align2::LEFT_TOP,
                title,
                theme::semibold(15.0),
                palette.text.gamma_multiply(opacity),
            );
            ui.painter().text(
                start + vec2(0.0, 20.0),
                egui::Align2::LEFT_TOP,
                subtitle,
                theme::regular(13.0),
                palette.secondary.gamma_multiply(opacity),
            );
        }
        ui.multiply_opacity(crate::motion::ease_out(((t - 0.18) / 0.82).max(0.0)));
        ui.ctx().request_repaint();
    }
}

fn bar(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let fill = eased_fill(ui.ctx(), palette.panel, app.now_playing_tint());
    egui::Panel::bottom("player-bar")
        .exact_size(theme::PLAYER_BAR_HEIGHT)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .inner_margin(Margin::symmetric(16, 0))
                .outer_margin(Margin {
                    left: crate::liquid::GAP as i8,
                    right: crate::liquid::GAP as i8,
                    top: 0,
                    bottom: crate::liquid::GAP as i8,
                }),
        )
        .show(ui, |ui| {
            if app.lyrics_fullscreen.is_some() && app.believed_playing() {
                super::lyrics::fade_controls(ui);
                if ui.opacity() <= 0.001 {
                    return;
                }
            }
            // Only exposed page edges need the page's text inset. Side
            // panels and pages with a sheet already share the bar's gap.
            let mut rect = ui.max_rect();
            if rect.width() >= 550.0
                && palette.material().page.is_none()
                && app.lyrics_fullscreen.is_none()
            {
                if !app.settings.sidebar_visible {
                    rect.min.x += super::widgets::PAGE_PADDING;
                }
                if !(app.show_queue_panel || app.show_lyrics_panel || app.show_friends_panel) {
                    rect.max.x -= super::widgets::PAGE_PADDING;
                }
            }
            let now = app.now_playing();
            // The whole bar, margins included, behind everything else.
            let behind = rect.expand2(vec2(16.0, 0.0));
            let sheet = crate::theme::Palette {
                panel: fill,
                ..palette
            };
            crate::liquid::glass(ui, &sheet, behind, crate::liquid::Glass::Player);
            if app.listening_lab.is_some() && app.lyrics_fullscreen.is_none() {
                super::listening::footer(app, ui, rect);
                return;
            }
            let width = rect.width();
            if width < 550.0 {
                let split =
                    rect.right() - TRANSPORT_WIDTHS[1..4].iter().sum::<f32>() - 2.0 * TRANSPORT_GAP;
                now_playing_block(
                    app,
                    ui,
                    Rect::from_min_max(rect.min, pos2(split - 6.0, rect.bottom())),
                    now.as_ref(),
                    (COVER, LIFT),
                );
                transport(
                    app,
                    ui,
                    now.as_ref(),
                    Rect::from_min_max(pos2(split, rect.top()), rect.max),
                );
                progress(
                    app,
                    ui,
                    now.as_ref(),
                    Rect::from_min_max(
                        pos2(rect.left() + COVER + 12.0, rect.center().y + 24.0),
                        pos2(rect.right(), rect.center().y + 40.0),
                    ),
                );
                return;
            }
            let side = (width * 0.3).clamp(180.0, 420.0);
            let cy = rect.center().y;
            let left = Rect::from_min_max(rect.min, pos2(rect.left() + side, rect.bottom()));
            let center = Rect::from_min_max(
                pos2(rect.left() + side, rect.top()),
                pos2(rect.right() - side, rect.bottom()),
            );

            // egui's cross-axis centring is unreliable across nested layouts of
            // mixed heights, so each region is placed in an explicit band that
            // is sized to its content and centred on the bar's midline.
            let wide = width > WIDE;
            let lift = if wide { 0.0 } else { LIFT };
            let cover = if wide { COVER_WIDE } else { COVER };
            now_playing_block(app, ui, left, now.as_ref(), (cover, lift));

            transport(app, ui, now.as_ref(), center);
            progress(
                app,
                ui,
                now.as_ref(),
                if wide {
                    let length = PROGRESS_WIDTH.min(center.width() - 32.0);
                    Rect::from_center_size(pos2(center.center().x, cy + 32.0), vec2(length, 16.0))
                } else {
                    Rect::from_min_max(
                        pos2(rect.left() + COVER + 12.0, cy + 24.0),
                        pos2(rect.right(), cy + 40.0),
                    )
                },
            );

            let right_band = Rect::from_min_size(
                pos2(rect.right() - side, cy - lift - 15.0),
                vec2(side, 30.0),
            );
            let mut right_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(right_band)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            let transport_right = center.center().x + transport_width() / 2.0;
            extras(app, &mut right_ui, now.as_ref(), transport_right);
            if wide {
                let length = PROGRESS_WIDTH.min(center.width() - 32.0);
                let room = Rect::from_min_max(
                    pos2(center.center().x + length / 2.0 + 24.0, rect.top()),
                    pos2(right_ui.min_rect().left() - 20.0, rect.bottom()),
                );
                next_up(app, ui, room);
            }
        });
}

/// Ease the final fill's RGB. Untinted custom panels keep their alpha while
/// the colour returns to the panel colour.
fn eased_fill(ctx: &egui::Context, panel: Color32, tint: Option<Color32>) -> Color32 {
    let target = tint.map_or(panel, |tint| super::blend(panel, tint, TINT_STRENGTH));
    // Color32 stores premultiplied RGB, so interpolate unmultiplied channels.
    let [r, g, b, _] = target.to_srgba_unmultiplied();
    // A new pass after sign-out gets new ids without clearing other animations.
    let pass = ctx.cumulative_pass_nr();
    let session = ctx.data_mut(|data| {
        *data.get_temp_mut_or_insert_with(egui::Id::unique(TINT_SESSION_ID), || pass)
    });
    let channel = |axis: &'static str, value: u8| {
        ctx.animate_value_with_time(
            egui::Id::unique(("player-bar-tint", session, axis)),
            f32::from(value),
            crate::motion::seconds(ctx, TINT_FADE_SECONDS),
        )
        .round() as u8
    };
    let eased = [channel("r", r), channel("g", g), channel("b", b)];
    if eased == [r, g, b] {
        target
    } else {
        Color32::from_rgba_unmultiplied(eased[0], eased[1], eased[2], target.a())
    }
}

fn now_playing_block(
    app: &mut App,
    ui: &mut egui::Ui,
    region: Rect,
    now: Option<&NowPlaying>,
    (side, lift): (f32, f32),
) {
    let palette = app.palette;
    let cover_rect = Rect::from_min_size(
        pos2(region.left() - 2.0, region.center().y - side / 2.0),
        Vec2::splat(side),
    );
    let cy = region.center().y - lift;

    let Some(now) = now else {
        super::widgets::paint_cover(
            ui,
            &palette,
            None,
            cover_rect,
            app.palette.material().cover_radius,
            Icon::Music,
            None,
        );
        let text_left = cover_rect.right() + if side > COVER { 16.0 } else { 12.0 };
        let text_rect = Rect::from_min_size(
            pos2(text_left, cy - 17.0),
            vec2((region.right() - text_left - 8.0).max(40.0), 34.0),
        );
        let mut text_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(text_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        text_ui.spacing_mut().item_spacing.y = 2.0;
        theme::text(
            &mut text_ui,
            gettext(app.locale, "Nothing playing"),
            theme::semibold(15.0),
            palette.secondary,
        );
        theme::text(
            &mut text_ui,
            gettext(app.locale, "Pick a song, album, or playlist"),
            theme::regular(13.0),
            palette.dim,
        );
        return;
    };

    let song = app.now_playing_item();
    let drag_sense = if song.is_some() {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let cover_response = ui
        .interact(
            cover_rect,
            egui::Id::unique("now-playing-cover"),
            drag_sense,
        )
        .on_hover_cursor(if song.is_some() {
            egui::CursorIcon::Grab
        } else {
            egui::CursorIcon::Default
        });
    let (near, down) = theme::button_feedback(ui, &cover_response);
    let visual = cover_rect
        .expand(near * 1.5 - down * 2.0)
        .translate(vec2(0.0, -near * 2.0));
    super::widgets::playing_cover_sized(
        ui,
        &palette,
        app.backend.art(),
        "player-bar",
        app.small_art(now, cover_rect.width()),
        (visual, cover_rect.size()),
        app.palette.material().cover_radius,
    );
    // Hovering the cover offers to dock the art large at the sidebar's
    // bottom, the way Spotify expands it. (#92)
    let art_available = now.art_url.is_some() || now.art_small.is_some();
    let expand_rect = Rect::from_center_size(
        pos2(cover_rect.right() - 10.0, cover_rect.top() + 10.0),
        Vec2::splat(18.0),
    );
    let offer_expand = art_available && !app.settings.art_expanded && app.settings.sidebar_visible;
    let over_expand = offer_expand && ui.rect_contains_pointer(expand_rect);
    if cover_response.clicked() && !over_expand {
        if let Some(id) = &now.album_id {
            app.actions.push(Action::Open(Page::Album(id.clone())));
        } else if let Some(id) = &now.show_id {
            app.actions.push(Action::Open(Page::Show(id.clone())));
        }
    }
    if offer_expand && (cover_response.hovered() || over_expand) {
        let expand = ui.interact(
            expand_rect,
            egui::Id::unique("now-playing-art-expand"),
            Sense::click(),
        );
        ui.painter()
            .circle_filled(expand_rect.center(), 9.0, palette.panel.gamma_multiply(0.9));
        Icon::ChevronUp.image(palette.text, 12.0).paint_at(
            ui,
            Rect::from_center_size(expand_rect.center(), Vec2::splat(12.0)),
        );
        if expand.clicked() {
            app.settings.art_expanded = true;
            app.actions.push(Action::SettingsChanged);
        }
    }
    let show_heart = !now.is_episode && region.width() >= side + 12.0 + 42.0 + 48.0;
    let heart_width = if show_heart { 42.0 } else { 0.0 };
    let text_left = cover_rect.right() + if side > COVER { 16.0 } else { 12.0 };
    let text_width = (region.right() - text_left - heart_width).max(40.0);
    // What Soloist reports for the song, on a line of its own under the
    // artist, as Spotify's Lossless is. Without it the two lines stay centred.
    let format = app.soloist_stream(&now.uri).map(|stream| {
        let colour = if stream.lossless() {
            palette.accent
        } else {
            palette.secondary
        };
        (stream.label(), colour)
    });
    let format_font = theme::medium(12.0);
    let displayed_text_width: f32 = {
        let title =
            ui.painter()
                .layout_no_wrap(now.title.clone(), theme::semibold(15.0), palette.text);
        let subtitle = ui.painter().layout_no_wrap(
            now.subtitle.clone(),
            theme::regular(13.0),
            palette.secondary,
        );
        let format = format.as_ref().map_or(0.0, |(label, colour)| {
            ui.painter()
                .layout_no_wrap(label.clone(), format_font.clone(), *colour)
                .size()
                .x
        });
        title
            .size()
            .x
            .max(subtitle.size().x)
            .max(format)
            .min(text_width)
    };
    let text_height = if format.is_some() { 57.0 } else { 39.0 };
    let info_rect = Rect::from_min_size(
        pos2(text_left, cy - text_height / 2.0),
        vec2(text_width, text_height),
    );

    let mut text_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(info_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    text_ui.set_clip_rect(info_rect.intersect(ui.clip_rect()));
    transition_title(&mut text_ui, now, &palette);
    text_ui.spacing_mut().item_spacing.y = 2.0;
    // A title with nowhere to go reads as plain text: only a real
    // destination earns the link's underline.
    let title_response = if now.album_id.is_some() || now.show_id.is_some() {
        theme::link(
            &mut text_ui,
            &now.title,
            theme::semibold(15.0),
            palette.text,
        )
    } else {
        theme::text(
            &mut text_ui,
            &now.title,
            theme::semibold(15.0),
            palette.text,
        )
    }
    .interact(drag_sense);
    if title_response.clicked() {
        if let Some(id) = &now.album_id {
            app.actions.push(Action::Open(Page::Album(id.clone())));
        } else if let Some(id) = &now.show_id {
            app.actions.push(Action::Open(Page::Show(id.clone())));
        }
    }
    let mut responses = vec![cover_response, title_response];
    text_ui.horizontal_top(|ui| {
        if now.artists.is_empty() {
            // An episode: the line under the title is the show's name, a
            // link only when the show's page exists.
            let response = if now.show_id.is_some() {
                theme::link(ui, &now.subtitle, theme::regular(13.0), palette.secondary)
            } else {
                theme::text(ui, &now.subtitle, theme::regular(13.0), palette.secondary)
            }
            .interact(drag_sense);
            if response.clicked()
                && let Some(id) = &now.show_id
            {
                app.actions.push(Action::Open(Page::Show(id.clone())));
            }
            responses.push(response);
        } else {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (index, artist) in now.artists.iter().enumerate() {
                if index > 0 {
                    theme::text(ui, ", ", theme::regular(13.0), palette.secondary);
                }
                let response = if artist.id.is_some() {
                    theme::link(ui, &artist.name, theme::regular(13.0), palette.secondary)
                } else {
                    theme::text(ui, &artist.name, theme::regular(13.0), palette.secondary)
                }
                .interact(drag_sense);
                if response.clicked()
                    && let Some(id) = &artist.id
                {
                    app.actions.push(Action::Open(Page::Artist(id.clone())));
                }
                responses.push(response);
            }
        }
    });
    if let Some((label, colour)) = format {
        // It takes the pointer as the other lines do, so the visualizer
        // behind it is not hovered and keeps its own tooltip away (#1512).
        let response = theme::text(&mut text_ui, label, format_font, colour)
            .interact(egui::Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_ui(|ui| {
                if let Some(stream) = app.soloist_stream(&now.uri) {
                    let level = match app.settings.soloist_quality {
                        Some(2) => "Normal",
                        Some(3) => "High",
                        Some(4) => "Very high",
                        Some(5) => "Lossless",
                        _ => "Spotify's default",
                    };
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · {}",
                            gettext(app.locale, "Audio quality"),
                            gettext(app.locale, level)
                        ))
                        .strong(),
                    );
                    ui.label(stream_detail(
                        app.locale,
                        stream,
                        app.settings.soloist_normalize,
                    ));
                }
            });
        egui::Popup::from_toggle_button_response(&response)
            .frame(theme::popover_frame(
                palette.overlay,
                palette.outline,
                palette.text,
            ))
            .show(|ui| {
                ui.set_width(300.);
                super::studio::inspector::show(app, ui);
            });
        responses.push(response);
    }
    if responses
        .iter()
        .any(|response| response.drag_started_by(egui::PointerButton::Primary))
        && let Some(item) = &song
    {
        egui::DragAndDrop::set_payload(
            ui.ctx(),
            DragTrack {
                title: item.name().to_string(),
                image: app.item_image(item, 64),
                items: vec![item.clone()],
                from: None,
                source_playlist: None,
                from_queue: false,
            },
        );
    }

    // The playing thing answers the same right-click menu as a table row,
    // from the cover or the words.
    if let Some(item) = &song {
        let context = app.editable_context_playlist();
        for response in &responses {
            crate::theme::menu().show_context(response, |ui| {
                super::widgets::item_menu(ui, app, item, context.as_ref(), None)
            });
        }
    }

    if show_heart {
        let saved = app.is_saved(&now.uri).unwrap_or(false);
        // A liked heart stays green under the pointer, like shuffle.
        let (icon, color, hover, tooltip) = if saved {
            (
                Icon::HeartFilled,
                palette.accent,
                palette.accent_hover,
                gettext(app.locale, "Add to playlist"),
            )
        } else {
            (
                Icon::Heart,
                palette.secondary,
                palette.text,
                gettext(app.locale, "Save to Liked Songs"),
            )
        };
        // Sit the heart just past the actual text, not at the region's far
        // edge, so it stays visually attached to the title.
        let heart_x = (text_left + displayed_text_width + 21.0).min(region.right() - 21.0);
        let heart_rect = Rect::from_center_size(pos2(heart_x, cy), Vec2::splat(30.0));
        let mut heart_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(heart_rect)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        );
        let response = theme::icon_button(&mut heart_ui, icon, 17.0, color, hover, &tooltip);
        let popup_id = egui::Id::unique(LIKED_POPUP_ID);
        let query_id = popup_id.with("query");
        let checks_id = popup_id.with("checks");
        // What the menu holds while open, dropped once it closes.
        let forget = |ui: &mut egui::Ui| {
            ui.data_mut(|data| {
                data.remove::<String>(query_id);
                data.remove::<PlaylistChecks>(checks_id);
            });
        };
        // A liked song's heart opens a checklist of Liked Songs and the
        // playlists, as Spotify's phone app does: checks change nothing
        // until Done, and a click outside drops them. The first click on a
        // song not yet liked still likes it at once (#792).
        match song.as_ref().filter(|_| saved) {
            None => {
                egui::Popup::close_id(ui.ctx(), popup_id);
                forget(ui);
                if response.clicked() {
                    app.actions.push(Action::ToggleSaved(now.uri.clone()));
                }
            }
            Some(item) => {
                let shown = crate::theme::menu()
                    .id(popup_id)
                    .close_on_click_outside(true)
                    .show(&response, |menu| {
                        let ui = menu.ui();
                        let stored = ui.data(|data| data.get_temp::<String>(query_id));
                        let fresh = stored.is_none();
                        let mut query = stored.unwrap_or_default();
                        let mut checks = ui
                            .data(|data| data.get_temp::<PlaylistChecks>(checks_id))
                            .filter(|checks| checks.uri == item.uri())
                            .unwrap_or_else(|| {
                                let checks = PlaylistChecks::new(app, item);
                                if checks.has_unread() {
                                    app.actions
                                        .push(Action::FindInPlaylists(checks.uri.clone()));
                                }
                                checks
                            });
                        checks.learn(app);
                        let before = app.actions.len();
                        let field = super::widgets::playlist_picker(
                            ui,
                            app,
                            std::slice::from_ref(item),
                            &mut query,
                            Some(&mut checks),
                        );
                        if fresh {
                            field.request_focus();
                        }
                        super::widgets::picker_separator(ui, &palette);
                        let done = ui
                            .with_layout(Layout::right_to_left(Align::Center), |ui| {
                                theme::pill_button(ui, &palette, &gettext(app.locale, "Done"), true)
                            })
                            .inner
                            .clicked();
                        if done {
                            if !checks.liked {
                                app.actions.push(Action::ToggleSaved(now.uri.clone()));
                            }
                            let changes = checks.changes(app, item);
                            app.actions.extend(changes);
                        }
                        ui.data_mut(|data| {
                            data.insert_temp(query_id, query);
                            data.insert_temp(checks_id, checks);
                        });
                        // Done or New playlist closes it.
                        if done || app.actions.len() > before {
                            menu.close();
                        }
                    });
                if shown.is_none() {
                    forget(ui);
                }
            }
        }
    }
}

/// The transport's button widths: icon buttons occupy icon size + 12.
const TRANSPORT_WIDTHS: [f32; 5] = [29.0, 32.0, PLAY, 32.0, 29.0];
const TRANSPORT_GAP: f32 = 10.0;

/// The transport's buttons from Shuffle to Repeat, centred in the bar.
fn transport_width() -> f32 {
    TRANSPORT_WIDTHS.iter().sum::<f32>() + TRANSPORT_GAP * 4.0
}

/// The id of the transport's `name` button, drawn in its cell without the
/// child Ui it once had: the id the child took from `ui` stays taken, so
/// the bar's later widgets keep theirs.
fn transport_id(ui: &mut egui::Ui, name: &'static str) -> egui::Id {
    ui.skip_ahead_auto_ids(1);
    ui.scope_id().with(("transport", name))
}

/// Whether the transport draws its loading spinner in place of play/pause.
/// It spins from a press of Play or a song pick until Spotify reacts. A play
/// held for a connecting engine keeps the pause control instead: the wait may
/// be long, and Pause is what cancels it (#1324).
pub(crate) fn transport_shows_spinner(app: &App, now: Option<&NowPlaying>) -> bool {
    let playing = now.is_some_and(|now| now.playing);
    let loading = now.is_some_and(|now| now.loading);
    (loading || app.any_play_pending()) && !(playing && app.play_held())
}

fn transport(app: &mut App, ui: &mut egui::Ui, now: Option<&NowPlaying>, region: Rect) {
    let palette = app.palette;
    // Everything here is placed with explicit rects: egui's implicit rows
    // centre each widget in the row height known when it is added, which
    // left earlier icons riding high next to the play disc.
    //
    // The buttons share the title's line, above the line of progress.
    let cy = region.center().y - LIFT;
    let enabled = now.is_some_and(|now| now.can_control) || app.is_connected();
    let playing = now.is_some_and(|now| now.playing);
    let shuffle = now.map_or_else(|| app.playing_context_shuffle(), |now| now.shuffle);
    let repeat = now.map(|now| now.repeat).unwrap_or_default();
    let dim = if enabled {
        palette.secondary
    } else {
        palette.dim
    };

    let widths = TRANSPORT_WIDTHS;
    let compact = region.width() < transport_width() - 1.0;
    let mut x = if compact {
        region.center().x - (TRANSPORT_WIDTHS[1..4].iter().sum::<f32>() + 2.0 * TRANSPORT_GAP) / 2.0
    } else {
        region.center().x - transport_width() / 2.0
    };
    let mut slot = |width: f32| {
        let rect = Rect::from_center_size(pos2(x + width / 2.0, cy), vec2(width, PLAY));
        x += width + TRANSPORT_GAP;
        rect
    };
    let centered = |ui: &mut egui::Ui, rect: Rect| {
        ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        )
    };
    let hidden = ui.opacity() == 0.0;

    if !compact {
        let shuffle_color = if shuffle { palette.accent } else { dim };
        let id = transport_id(ui, "shuffle");
        let shuffle_button = theme::icon_button_in_cell(
            ui,
            id,
            slot(widths[0]),
            Icon::Shuffle,
            17.0,
            shuffle_color,
            if shuffle {
                palette.accent_hover
            } else {
                palette.text
            },
            hidden,
            &gettext(app.locale, "Shuffle"),
        );
        shuffle_button.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::CheckBox,
                ui.is_enabled(),
                shuffle,
                gettext(app.locale, "Shuffle"),
            )
        });
        if shuffle_button.clicked() {
            app.actions.push(Action::ToggleShuffle);
        }
    }
    let id = transport_id(ui, "previous");
    if theme::icon_button_in_cell(
        ui,
        id,
        slot(widths[1]),
        Icon::SkipBackFilled,
        20.0,
        dim,
        palette.text,
        hidden,
        &gettext(app.locale, "Previous"),
    )
    .clicked()
    {
        app.actions.push(Action::Previous);
    }

    let disc = slot(widths[2]);
    let playing = playing || app.startup_resume_pending();
    if transport_shows_spinner(app, now) {
        let mut cell = centered(ui, disc);
        theme::circle_spinner(
            &mut cell,
            PLAY,
            palette.text,
            palette.window,
            &gettext(app.locale, "Loading…"),
        );
    } else {
        let icon = if playing {
            Icon::PauseFilled
        } else {
            Icon::PlayFilled
        };
        let hover = palette.text_hover();
        let id = transport_id(ui, "play");
        if theme::circle_button_in_cell(
            ui,
            id,
            disc,
            icon,
            PLAY,
            palette.text,
            hover,
            palette.window,
            &if playing {
                gettext(app.locale, "Pause")
            } else {
                gettext(app.locale, "Play")
            },
        )
        .clicked()
        {
            app.actions.push(Action::TogglePlay);
        }
    }

    let id = transport_id(ui, "next");
    let next = theme::icon_button_in_cell(
        ui,
        id,
        slot(widths[3]),
        Icon::SkipForwardFilled,
        20.0,
        dim,
        palette.text,
        hidden,
        "",
    );
    let label = gettext(app.locale, "Next");
    next.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label.as_ref())
    });
    if next.clicked() {
        app.actions.push(Action::Next);
    }
    if next.hovered() {
        app.preview_next();
    }
    next.on_hover_ui(|ui| {
        if let Some(item) = app.queue.get().and_then(|q| q.queue.first()) {
            ui.set_max_width(264.0);
            ui.horizontal(|ui| {
                super::widgets::cover(
                    ui,
                    &palette,
                    item.image(app.art_px(44.0)),
                    44.0,
                    6.0,
                    Icon::Music,
                );
                ui.vertical(|ui| {
                    theme::text(ui, item.name(), theme::medium(14.0), palette.text);
                    theme::text(ui, item.subtitle(), theme::regular(12.0), palette.secondary);
                });
            });
        } else {
            ui.label(label.as_ref());
        }
    });
    if compact {
        return;
    }

    let (repeat_icon, repeat_color, tooltip) = match repeat {
        RepeatMode::Off => (Icon::Repeat, dim, gettext(app.locale, "Repeat")),
        RepeatMode::Context => (
            Icon::Repeat,
            palette.accent,
            gettext(app.locale, "Repeat one"),
        ),
        RepeatMode::Track => (
            Icon::Repeat1,
            palette.accent,
            gettext(app.locale, "Repeat off"),
        ),
    };
    let id = transport_id(ui, "repeat");
    if theme::icon_button_in_cell(
        ui,
        id,
        slot(widths[4]),
        repeat_icon,
        17.0,
        repeat_color,
        if repeat == RepeatMode::Off {
            palette.text
        } else {
            palette.accent_hover
        },
        hidden,
        &tooltip,
    )
    .clicked()
    {
        app.actions.push(Action::CycleRepeat);
    }
}

/// The time played, the line to seek on, and the song's length, along the
/// foot of the bar.
fn progress(app: &mut App, ui: &mut egui::Ui, now: Option<&NowPlaying>, row: Rect) {
    let palette = app.palette;
    const TIME: f32 = 44.0;
    let row_cy = row.center().y;
    let (position, duration) = now
        .map(|now| (now.position_ms, now.duration_ms))
        .unwrap_or((0, 0));
    let shown_position = match app.seek_preview {
        Some(fraction) => (fraction * duration as f32) as u32,
        None => position,
    };
    let time_color = if now.is_some() {
        palette.secondary
    } else {
        palette.dim
    };
    ui.painter().text(
        pos2(row.left(), row_cy),
        egui::Align2::LEFT_CENTER,
        util::format_duration_ms(shown_position),
        theme::regular(12.0),
        time_color,
    );
    let slider_rect = row.shrink2(vec2(TIME, 0.0));
    if duration > 0 && slider_rect.width() > 0.0 {
        let hover = ui
            .ctx()
            .pointer_hover_pos()
            .filter(|p| ui.rect_contains_pointer(slider_rect) && slider_rect.contains(*p));
        if let Some(value) = hover
            .map(|p| (p.x - slider_rect.left()) / slider_rect.width())
            .or(app.seek_preview)
        {
            let ms = (value.clamp(0., 1.) * duration as f32) as u32;
            let t = format!("{}.{:02}", util::format_duration_ms(ms), ms / 10 % 100);
            let id = egui::Id::unique("seek-time");
            let pop = crate::motion::entrance(ui.ctx(), id, 0.12);
            let mut painter = ui
                .ctx()
                .layer_painter(egui::LayerId::new(egui::Order::Tooltip, id));
            painter.set_opacity(pop);
            let label = painter.layout_no_wrap(t, theme::semibold(13.0), palette.text);
            let center = pos2(
                slider_rect.left() + slider_rect.width() * value,
                row_cy - theme::PLAYER_BAR_HEIGHT - 4.0 - 4.0 * pop,
            );
            let bounds = Rect::from_center_size(center, label.size() + vec2(20.0, 10.0));
            let frame = theme::popover_frame(palette.overlay, palette.outline, palette.text);
            let corner = egui::CornerRadius::same(12);
            painter.add(frame.shadow.as_shape(bounds, corner));
            painter.rect_filled(bounds, corner, frame.fill);
            painter.rect_stroke(bounds, corner, frame.stroke, egui::StrokeKind::Inside);
            painter.galley(center - label.size() * 0.5, label, palette.text);
        }
    }
    // The slider fills its rectangle, as it did in a child Ui of its own;
    // the id that child took stays taken, so the bar's later ids keep.
    ui.skip_ahead_auto_ids(1);
    let fraction = if duration > 0 {
        position as f32 / duration as f32
    } else {
        0.0
    };
    match thin_slider_at(
        ui,
        &palette,
        egui::Id::unique("seek-slider"),
        &gettext(app.locale, "Playback position (%)"),
        fraction,
        slider_rect.round_ui(),
        None,
    ) {
        SliderEvent::Dragging(value) => app.seek_preview = Some(value),
        SliderEvent::Committed(value) => {
            app.seek_preview = None;
            if duration > 0 {
                app.actions
                    .push(Action::Seek((value * duration as f32) as u32));
            }
        }
        SliderEvent::None => {}
    }
    ui.painter().text(
        pos2(row.right(), row_cy),
        egui::Align2::RIGHT_CENTER,
        util::format_duration_ms(duration),
        theme::regular(12.0),
        time_color,
    );
}

/// The next song of the queue, where the bar has room to spare. It opens the
/// queue and goes away once the queue is in sight.
fn next_up(app: &mut App, ui: &mut egui::Ui, room: Rect) {
    if room.width() < *NEXT_UP.start() || app.show_queue_panel || matches!(app.page(), Page::Queue)
    {
        return;
    }
    let Some(item) = app.queue.get().and_then(|queue| queue.queue.first()) else {
        return;
    };
    let palette = app.palette;
    const SIDE: f32 = 44.0;
    let rect = Rect::from_min_max(
        pos2(
            room.right() - room.width().min(*NEXT_UP.end()),
            room.center().y - 29.0,
        ),
        pos2(room.right(), room.center().y + 29.0),
    );
    let label = gettext(app.locale, "Next up");
    let response = ui.interact(rect, egui::Id::unique("next-up"), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled(),
            format!("{label}: {}", item.name()),
        )
    });
    theme::focus_ring(ui, &response);
    let over = ui.ctx().animate_bool(response.id, response.hovered());
    if over > 0.0 {
        ui.painter()
            .rect_filled(rect, 8.0, palette.text.gamma_multiply(0.08 * over));
    }
    let cover = Rect::from_center_size(
        pos2(rect.left() + 7.0 + SIDE / 2.0, rect.center().y),
        Vec2::splat(SIDE),
    );
    super::widgets::paint_cover(
        ui,
        &palette,
        item.image(app.art_px(SIDE)),
        cover,
        5.0,
        Icon::Music,
        Some(app.backend.art()),
    );
    let (left, right) = (cover.right() + 12.0, rect.right() - 8.0);
    for (y, words, font, ink) in [
        (
            -9.5,
            label.as_ref(),
            theme::regular(12.0),
            palette.secondary,
        ),
        (8.5, item.name(), theme::semibold(13.0), palette.text),
    ] {
        crate::bidi::paint_line(
            ui.painter(),
            left,
            right,
            rect.center().y + y,
            words,
            font,
            ink,
        );
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        app.actions.push(Action::ToggleQueuePanel);
    }
}

/// What the right of the bar always holds, in points: the volume slider and
/// its button, the devices, queue and lyrics buttons, and the gaps.
const VOLUME_WIDTH: f32 = 92.0;
const EXTRAS_WIDTH: f32 = VOLUME_WIDTH + 4.0 * (18.0 + theme::ICON_BUTTON_PAD) + 4.0 * 6.0 + 4.0;

/// How many of the two window buttons, full screen first and then the mini
/// player, have room beside the rest, keeping clear of the transport, with
/// `room` points to the right of it.
fn window_buttons_that_fit(room: f32) -> usize {
    let spare = room - EXTRAS_WIDTH - TRANSPORT_GAP;
    let button = 18.0 + theme::ICON_BUTTON_PAD + 6.0;
    (0..2)
        .take_while(|fitted| spare >= button * (fitted + 1) as f32)
        .count()
}

/// The controls at the bar's right end.
fn extras(app: &mut App, ui: &mut egui::Ui, now: Option<&NowPlaying>, transport_right: f32) {
    let palette = app.palette;
    ui.spacing_mut().item_spacing.x = 6.0;
    let volume = now
        .map(|now| now.volume_percent)
        .unwrap_or_else(|| crate::app::volume_to_percent(app.local.volume));
    let shown = match app.volume_preview {
        Some(fraction) => (fraction * 100.0).round() as u8,
        None => volume,
    };
    // Some remote devices, such as a phone playing over Bluetooth, refuse
    // volume changes from other apps: show their volume but don't offer to
    // change it.
    let adjustable = !app.soloist_waiting() && now.is_none_or(|now| now.can_set_volume);
    // The bar's last controls, right of the volume, like Spotify's. They give
    // way before anything else, the mini player first; their shortcuts stay.
    let room = ui.max_rect().right() - transport_right;
    let window_buttons = window_buttons_that_fit(room);
    // At the minimum window width the slider yields to Repeat and Lyrics.
    let slider_width = (room - TRANSPORT_GAP - EXTRAS_WIDTH + VOLUME_WIDTH)
        .clamp(36.0, VOLUME_WIDTH)
        + if room >= 560.0 { 24.0 } else { 0.0 };
    if window_buttons > 0 {
        let inside = app.lyrics_fullscreen.is_some();
        let (icon, tip) = if inside {
            (Icon::Shrink, gettext(app.locale, "Leave full screen (Esc)"))
        } else {
            (Icon::Expand, gettext(app.locale, "Full screen lyrics"))
        };
        if theme::icon_button(ui, icon, 18.0, palette.secondary, palette.text, &tip).clicked() {
            app.actions.push(Action::SetLyricsFullscreen(!inside));
        }
    }
    let controls = ui.add_enabled_ui(adjustable, |ui| {
        match thin_slider(
            ui,
            &palette,
            egui::Id::unique("volume-slider"),
            &gettext(app.locale, "Volume (%)"),
            shown as f32 / 100.0,
            slider_width,
            Some(0.03),
        ) {
            SliderEvent::Dragging(value) => {
                app.volume_preview = Some(value);
                app.actions
                    .push(Action::PreviewVolume((value * 100.0).round() as u8));
            }
            SliderEvent::Committed(value) => {
                app.volume_preview = None;
                app.actions
                    .push(Action::SetVolume((value * 100.0).round() as u8));
            }
            SliderEvent::None => {}
        }
        if theme::icon_button(
            ui,
            theme::volume_icon(shown),
            18.0,
            palette.secondary,
            palette.text,
            &if shown == 0 {
                gettext(app.locale, "Unmute")
            } else {
                gettext(app.locale, "Mute")
            },
        )
        .clicked()
        {
            app.actions.push(Action::ToggleMute);
        }
    });
    if !adjustable {
        ui.interact(
            controls.response.rect,
            egui::Id::unique("volume-fixed"),
            egui::Sense::hover(),
        )
        .on_hover_text(gettext(
            app.locale,
            "This device's volume can't be changed from Rustifly",
        ));
    }
    ui.add_space(4.0);
    let remote = now.is_some_and(|now| !now.local) && !app.targets_own_soloist();
    // Playing elsewhere, the button shows that device's own icon.
    let icon = now
        .filter(|_| remote)
        .and_then(|now| now.device_kind.as_deref())
        .map_or(Icon::Speaker, super::devices::device_icon);
    let devices = theme::icon_button(
        ui,
        icon,
        18.0,
        if remote {
            palette.accent
        } else {
            palette.secondary
        },
        palette.text,
        &gettext(app.locale, "Connect to a device"),
    );
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::unique(super::devices::BUTTON_RECT_ID),
            devices.rect,
        )
    });
    if devices.clicked() {
        app.actions.push(Action::ToggleDevicesPopup);
    }
    let queue_open = app.show_queue_panel || matches!(app.page(), Page::Queue);
    let queue_button = theme::icon_button(
        ui,
        Icon::ListVideo,
        18.0,
        if queue_open {
            palette.accent
        } else {
            palette.secondary
        },
        palette.text,
        &gettext(app.locale, "Queue"),
    );
    if queue_button.clicked() {
        app.actions.push(Action::ToggleQueuePanel);
    }
    // A dragged song dropped on the queue button queues it, same as the
    // "Add to queue" menu item.
    if let Some(track) = queue_button.dnd_release_payload::<DragTrack>() {
        app.actions.push(Action::QueueMany {
            songs: track
                .items
                .iter()
                .map(|item| (item.uri().to_string(), item.name().to_string()))
                .collect(),
        });
    }
    if theme::icon_button(
        ui,
        Icon::Mic,
        18.0,
        if app.show_lyrics_panel {
            palette.accent
        } else {
            palette.secondary
        },
        palette.text,
        &gettext(app.locale, "Lyrics"),
    )
    .clicked()
    {
        app.actions.push(Action::ToggleLyricsPanel);
    }
}

fn stream_detail(
    locale: crate::i18n::Locale,
    stream: &crate::soloist::quality::Stream,
    normalize: bool,
) -> String {
    let mut lines = vec![format!(
        "{}: {}",
        gettext(locale, "Format"),
        if stream.lossless() {
            format!("{} ({})", stream.codec_name(), gettext(locale, "lossless"))
        } else {
            stream.codec_name()
        }
    )];
    if let Some(bits) = stream.bit_depth() {
        lines.push(format!("{}: {bits}-bit", gettext(locale, "Bit depth")));
    }
    lines.push(format!(
        "{}: {} kHz",
        gettext(locale, "Sample rate"),
        stream.khz()
    ));
    if stream.average_bitrate > 0 {
        lines.push(format!(
            "{}: {} kbps",
            gettext(locale, "Bitrate"),
            stream.kbps()
        ));
    }
    if stream.bitrate > 0 {
        lines.push(format!(
            "{}: {} kbps",
            gettext(locale, "Quality tier"),
            stream.bitrate / 1000
        ));
    }
    if !stream.sample_format.is_empty() {
        lines.push(format!(
            "{}: {}",
            gettext(locale, "Decoded as"),
            stream.sample_format
        ));
    }
    if !stream.output.is_empty() {
        lines.push(format!("{}: {}", gettext(locale, "Output"), stream.output));
    }
    let normalization = match stream.gain_db {
        _ if !normalize => gettext(locale, "Off").into_owned(),
        Some(gain) => format!("{} ({gain:+.1} dB)", stream.normalization),
        None if stream.normalization.is_empty() => gettext(locale, "On").into_owned(),
        None => stream.normalization.clone(),
    };
    lines.push(format!(
        "{}: {normalization}",
        gettext(locale, "Normalization")
    ));
    lines.join("\n")
}

#[cfg(test)]
mod player_bar_tint_tests {
    use super::*;
    use crate::theme::Palette;

    /// Run one frame at `time` and report the bar's actual fill.
    fn frame(ctx: &egui::Context, time: f64, panel: Color32, tint: Option<Color32>) -> Color32 {
        let mut fill = Color32::PLACEHOLDER;
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ui| fill = eased_fill(ui.ctx(), panel, tint),
        );
        output.textures_delta.clear();
        fill
    }

    #[test]
    fn a_song_without_art_preserves_translucent_panel() {
        for panel in [
            Palette::dark().panel,
            Palette::light().panel,
            Color32::from_rgba_unmultiplied(80, 120, 180, 128),
        ] {
            let ctx = egui::Context::default();
            assert_eq!(frame(&ctx, 0.0, panel, None), panel);
            let art = Color32::from_rgb(200, 40, 90);
            frame(&ctx, 0.1, panel, Some(art));
            let settled = 0.2 + f64::from(TINT_FADE_SECONDS);
            frame(&ctx, settled, panel, Some(art));
            assert_eq!(frame(&ctx, settled + 0.1, panel, None).a(), panel.a());
            assert_eq!(frame(&ctx, 2.0 * settled, panel, None), panel);
        }
    }

    #[test]
    fn the_first_frame_shows_the_tint_without_fading_in() {
        let ctx = egui::Context::default();
        let panel = Palette::dark().panel;
        let art = Color32::from_rgb(200, 40, 90);
        assert_eq!(
            frame(&ctx, 0.0, panel, Some(art)),
            super::super::blend(panel, art, TINT_STRENGTH)
        );
    }

    #[test]
    fn first_art_after_an_untinted_frame_fades_in() {
        let ctx = egui::Context::default();
        let panel = Palette::dark().panel;
        let art = Color32::from_rgb(220, 140, 160);
        let target = super::super::blend(panel, art, TINT_STRENGTH);
        let fade = f64::from(TINT_FADE_SECONDS);

        assert_eq!(frame(&ctx, 0.0, panel, None), panel);
        assert_eq!(frame(&ctx, 0.1, panel, Some(art)), panel);
        let middle = frame(&ctx, 0.1 + fade / 2.0, panel, Some(art));
        assert_ne!(middle, panel);
        assert_ne!(middle, target);
        assert_eq!(frame(&ctx, 0.1 + fade, panel, Some(art)), target);
    }

    #[test]
    fn changing_songs_mid_fade_continues_from_the_visible_colour() {
        let ctx = egui::Context::default();
        let panel = Palette::dark().panel;
        let first = Color32::from_rgb(20, 40, 60);
        let second = Color32::from_rgb(220, 140, 160);
        let third = Color32::from_rgb(40, 230, 30);
        let first_fill = super::super::blend(panel, first, TINT_STRENGTH);
        let second_fill = super::super::blend(panel, second, TINT_STRENGTH);
        let third_fill = super::super::blend(panel, third, TINT_STRENGTH);
        let fade = f64::from(TINT_FADE_SECONDS);

        assert_eq!(frame(&ctx, 0.0, panel, Some(first)), first_fill);
        assert_eq!(frame(&ctx, 0.05, panel, Some(second)), first_fill);
        let middle = frame(&ctx, 0.2, panel, Some(second));
        assert_ne!(middle, first_fill);
        assert_ne!(middle, second_fill);
        assert_eq!(frame(&ctx, 0.2, panel, Some(third)), middle);
        assert_ne!(frame(&ctx, 0.2 + fade / 2.0, panel, Some(third)), middle);
        assert_eq!(frame(&ctx, 0.2 + fade, panel, Some(third)), third_fill);
    }

    #[test]
    fn a_new_session_does_not_reuse_the_previous_tint() {
        let ctx = egui::Context::default();
        let panel = Palette::dark().panel;
        let first = Color32::from_rgb(20, 40, 60);
        let second = Color32::from_rgb(220, 140, 160);
        let next_session = Color32::from_rgb(40, 230, 30);

        frame(&ctx, 0.0, panel, Some(first));
        frame(&ctx, 0.1, panel, Some(second));
        assert_ne!(
            frame(&ctx, 0.2, panel, Some(second)),
            super::super::blend(panel, second, TINT_STRENGTH)
        );

        end_tint_session(&ctx);
        assert_eq!(
            frame(&ctx, 0.21, panel, Some(next_session)),
            super::super::blend(panel, next_session, TINT_STRENGTH)
        );

        end_tint_session(&ctx);
        assert_eq!(frame(&ctx, 0.22, panel, None), panel);
    }

    /// A window too narrow for them loses the buttons, not the volume.
    #[test]
    fn the_window_buttons_go_one_at_a_time_when_the_bar_is_tight() {
        assert_eq!(window_buttons_that_fit(400.0), 2);
        assert_eq!(window_buttons_that_fit(300.0), 1);
        assert_eq!(window_buttons_that_fit(200.0), 0);
    }
}
