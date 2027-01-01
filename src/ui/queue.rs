//! The playback queue, as a page or as a side panel.

mod chapters;
mod set;
use std::sync::Arc;

use egui::{Align, Layout, Margin, Rect, UiBuilder};

use crate::api::models::PlayableItem;
use crate::app::App;
use crate::i18n::gettext;
use crate::model::{Action, DragTrack, Loadable, QueueTab, RowContext};
use crate::theme::{self, Icon};

use super::widgets::{self, TrackRow};

pub fn page(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        theme::text(
            ui,
            gettext(app.locale, "Queue"),
            theme::bold(28.0),
            palette.text,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if save_button(ui, app) {
                app.actions.push(Action::SaveQueueAsPlaylist);
            }
        });
    });
    ui.add_space(12.0);
    contents(app, ui, false);
}

pub fn side_panel(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let fit = super::yielding_panel(
        ui,
        "queue-panel",
        theme::SIDE_PANEL_MIN_WIDTH..=560.0,
        app.settings.queue_width,
        ui.available_width()
            - super::topbar::least_width(ui.ctx())
            - if app.show_lyrics_panel {
                theme::SIDE_PANEL_MIN_WIDTH
            } else {
                0.
            },
    );
    let panel = egui::Panel::right("queue-panel")
        .resizable(true)
        .default_size(app.settings.queue_width)
        .size_range(fit.range.clone())
        .show_separator_line(false)
        .frame(super::sheet_frame(Margin::same(12), false, true));
    let response = panel.show(ui, |ui| {
        super::enter_panel(ui, "queue-came", false, |ui| {
            super::sheet(ui, &palette, Margin::same(12), crate::liquid::Glass::Side);
            let window_controls = super::window_controls_reservation(
                ui.ctx(),
                app.show_queue_panel,
                app.show_lyrics_panel,
                ui.available_width(),
            );
            let tab = app.queue_tab;
            let mut close = false;
            let mut save = false;
            super::panel_header(
                ui,
                window_controls.queue,
                |ui| {
                    ui.add_space(4.0);
                    theme::text(
                        ui,
                        gettext(app.locale, "Queue"),
                        theme::semibold(17.0),
                        palette.text,
                    );
                },
                |ui| {
                    close = theme::icon_button(
                        ui,
                        Icon::ChevronRight,
                        18.0,
                        palette.secondary,
                        palette.text,
                        &gettext(app.locale, "Close"),
                    )
                    .clicked();
                    save = tab == QueueTab::Queue && save_button(ui, app);
                },
            );
            let picked = widgets::chips(
                ui,
                &palette,
                &[
                    (QueueTab::Queue, &gettext(app.locale, "Next up")),
                    (QueueTab::Recents, &gettext(app.locale, "Recent")),
                    (QueueTab::Set, "Set"),
                    (QueueTab::Info, "Info"),
                ],
                tab,
            );
            ui.add_space(8.0);
            if let Some(tab) = picked {
                app.actions.push(Action::SetQueueTab(tab));
            }
            if close {
                app.actions.push(Action::ToggleQueuePanel);
            }
            if save {
                app.actions.push(Action::SaveQueueAsPlaylist);
            }
            // Lazy load recents when tab becomes visible.
            if app.queue_tab == QueueTab::Recents
                && !app.recents.loading
                && !app.recents.complete
                && app.recents.items.is_empty()
                && app.recents.error.is_none()
            {
                app.actions.push(Action::LoadMoreRecents);
            }
            crate::autoscroll::show(
                ui,
                "queue-panel-scroll",
                egui::ScrollArea::vertical()
                    .id_salt(app.queue_tab.encode())
                    .auto_shrink([false, false])
                    // Keep rows and headings clear of the scroll bar.
                    .content_margin(egui::Margin {
                        left: 0,
                        right: 12,
                        top: 0,
                        bottom: 0,
                    }),
                egui::Vec2b::new(false, true),
                |ui| match app.queue_tab {
                    QueueTab::Queue => contents(app, ui, true),
                    QueueTab::Recents => recents_contents(app, ui),
                    QueueTab::Set => set::show(app, ui),
                    QueueTab::Info => set::info(app, ui),
                },
            );
        })
    });
    let width = response.response.rect.width();
    // Adopt the drawn width only from the person's own drag. The panel
    // also draws clamped copies of widths chosen elsewhere (the
    // fullscreen column shares this setting below the panel minimum),
    // and those must never overwrite the remembered width.
    if (width - app.settings.queue_width).abs() > 1.0 && super::panel_dragged(ui, "queue-panel") {
        app.settings.queue_width = width;
        app.actions.push(Action::SettingsChanged);
    }
}

/// Fullscreen queue column width bounds, shared with the lyrics layout
/// so both agree without duplicating numbers.
pub(crate) const FULLSCREEN_COLUMN_MIN: f32 = 240.0;
pub(crate) const FULLSCREEN_COLUMN_MAX: f32 = 380.0;

/// The column width a drag gesture works from: the drawn width, not the
/// saved one. The saved side-panel width can sit outside this column's
/// range, and starting there would swallow the first movement back
/// inside it.
pub(crate) fn fullscreen_column_drag_width(saved: f32, delta_x: f32) -> f32 {
    let drawn = saved.clamp(FULLSCREEN_COLUMN_MIN, FULLSCREEN_COLUMN_MAX);
    (drawn - delta_x).clamp(FULLSCREEN_COLUMN_MIN, FULLSCREEN_COLUMN_MAX)
}

/// The queue as the right column of lyrics fullscreen: the same rows as
/// the side panel, without the resizable panel chrome. The caller provides
/// the rect; everything here draws inside it.
pub fn fullscreen_column(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    // Drag strip on the column's left edge: same persisted width the side
    // panel uses, so both follow each resize. Explicit id, stable across
    // frames for the whole drag gesture.
    let strip = egui::Rect::from_min_size(
        egui::pos2(ui.max_rect().left() - 4.0, ui.max_rect().top()),
        egui::vec2(8.0, ui.max_rect().height()),
    );
    let grip = ui.interact(
        strip,
        egui::Id::unique("queue-column-resize"),
        egui::Sense::drag(),
    );
    if grip.hovered() || grip.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
    }
    // Gutter between the divider and the content, mirroring the side
    // panel's frame margin, so headings never touch the edge.
    let mut inner = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(
        egui::pos2(ui.max_rect().left() + 12.0, ui.max_rect().top()),
        ui.max_rect().max,
    )));
    let ui = &mut inner;
    // The handle stays invisible until hovered, then fades a slim edge in:
    // the theme text color, so it reads white on dark and black on bright.
    let show = ui.ctx().animate_value_with_time(
        egui::Id::unique("queue-column-edge"),
        if grip.hovered() || grip.dragged() {
            1.0
        } else {
            0.0
        },
        0.15,
    );
    if show > 0.0 {
        ui.painter().vline(
            strip.center().x,
            strip.y_range(),
            egui::Stroke::new(1.0, palette.text.linear_multiply(show)),
        );
    }
    if grip.dragged() {
        let width = fullscreen_column_drag_width(app.settings.queue_width, grip.drag_delta().x);
        if (width - app.settings.queue_width).abs() > 0.5 {
            app.settings.queue_width = width;
            app.actions.push(Action::SettingsChanged);
        }
    }
    let tab = app.queue_tab;
    let mut picked = None;
    let mut close = false;
    let mut save = false;
    egui::Sides::new().shrink_left().show(
        ui,
        |ui| {
            ui.add_space(4.0);
            picked = widgets::chips(
                ui,
                &palette,
                &[
                    (QueueTab::Queue, &gettext(app.locale, "Queue")),
                    (QueueTab::Recents, &gettext(app.locale, "Recent")),
                    (QueueTab::Set, "Set"),
                    (QueueTab::Info, "Info"),
                ],
                tab,
            );
        },
        |ui| {
            close = theme::icon_button(
                ui,
                Icon::X,
                18.0,
                palette.secondary,
                palette.text,
                &gettext(app.locale, "Close"),
            )
            .clicked();
            save = tab == QueueTab::Queue && save_button(ui, app);
        },
    );
    if let Some(tab) = picked {
        app.actions.push(Action::SetQueueTab(tab));
    }
    if close {
        app.actions.push(Action::ToggleQueuePanel);
    }
    if save {
        app.actions.push(Action::SaveQueueAsPlaylist);
    }
    ui.add_space(8.0);
    // Lazy load recents when tab becomes visible.
    if app.queue_tab == QueueTab::Recents
        && !app.recents.loading
        && !app.recents.complete
        && app.recents.items.is_empty()
        && app.recents.error.is_none()
    {
        app.actions.push(Action::LoadMoreRecents);
    }
    crate::autoscroll::show(
        ui,
        "queue-fullscreen-scroll",
        egui::ScrollArea::vertical()
            .id_salt(app.queue_tab.encode())
            .auto_shrink([false, false])
            // Keep rows and headings clear of the scroll bar.
            .content_margin(egui::Margin {
                left: 0,
                right: 12,
                top: 0,
                bottom: 0,
            }),
        egui::Vec2b::new(false, true),
        |ui| match app.queue_tab {
            QueueTab::Queue => contents(app, ui, true),
            QueueTab::Recents => recents_contents(app, ui),
            QueueTab::Set => set::show(app, ui),
            QueueTab::Info => set::info(app, ui),
        },
    );
}

/// Saves the current and upcoming queue as a playlist.
fn save_button(ui: &mut egui::Ui, app: &App) -> bool {
    let palette = app.palette;
    (!queue_is_empty(app) || app.reading_now().is_some())
        && theme::icon_button(
            ui,
            Icon::ListPlus,
            18.0,
            palette.secondary,
            palette.text,
            &gettext(app.locale, "Save as a playlist"),
        )
        .clicked()
}

/// Clears manual rows from the active local queue.
fn clear_button(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    if theme::icon_button(
        ui,
        Icon::Trash,
        18.0,
        palette.secondary,
        palette.text,
        &gettext(app.locale, "Clear queue"),
    )
    .clicked()
    {
        app.actions.push(Action::ClearQueue);
    }
}

/// A song was dropped on the queue this frame: the primary button was
/// released while a drag was over the given rect.
fn queue_drop(ui: &egui::Ui, rect: egui::Rect) -> Option<Arc<DragTrack>> {
    if ui.rect_contains_pointer(rect)
        && ui.input(|input| input.pointer.button_released(egui::PointerButton::Primary))
    {
        egui::DragAndDrop::take_payload::<DragTrack>(ui.ctx())
    } else {
        None
    }
}

/// Space below the now-playing row and below Playing next, before the next
/// section's heading.
const SECTION_GAP: f32 = 14.0;

fn contents(app: &mut App, ui: &mut egui::Ui, compact: bool) {
    let palette = app.palette;
    // Neither the Web API nor librespot can reorder or insert into a live
    // remote queue, so without local playback active a song dropped from
    // elsewhere just appends, same as the "Add to queue" menu item.
    let reorderable = app.queue_locally_reorderable();
    let queued_len = app.queued_rows_len();
    if reorderable
        && app.manual_queue.len() >= 3
        && queued_len == app.manual_queue.len()
        && crate::theme::soft_button(ui, &palette, None, "Smart Queue", false)
            .on_hover_text(if app.locale == crate::i18n::Locale::German {
                "Ersten Titel behalten und Künstler abwechseln"
            } else {
                "Keep the first track and alternate artists"
            })
            .clicked()
    {
        app.actions
            .push(Action::Studio(crate::studio::Command::SmartQueue));
    }
    if !reorderable
        && let Some(track) = queue_drop(ui, ui.clip_rect())
        // A row of the queue itself is queued already and cannot move
        // here, so appending it would only queue the song a second time.
        && !track.from_queue
    {
        app.actions.push(Action::QueueMany {
            songs: track
                .items
                .iter()
                .map(|item| (item.uri().to_string(), item.name().to_string()))
                .collect(),
        });
    }
    match &app.queue {
        Loadable::Loaded(_) => {}
        Loadable::Loading | Loadable::NotLoaded => {
            widgets::loading_row(ui, &palette, app.locale);
            return;
        }
        Loadable::Failed(error) => {
            let error = error.clone();
            widgets::error_row(ui, app, &error, Some(crate::model::Page::Queue));
            return;
        }
    };
    let now = app.reading_now();
    // Prefer the player's current track because the Web API can lag after a
    // skip.
    let current: Option<PlayableItem> = match &now {
        Some(now) => app
            .queue
            .get()
            .and_then(|queue| queue.currently_playing.as_ref())
            .filter(|item| item.uri() == now.uri)
            .cloned()
            .or_else(|| app.now_playing_item()),
        None => app
            .queue
            .get()
            .and_then(|queue| queue.currently_playing.clone()),
    };
    // Where the songs come from, above the song itself. A radio has no
    // page, so its name is plain text.
    if let Some(from) = app.playing_from().filter(|_| current.is_some()) {
        ui.horizontal(|ui| {
            theme::text(
                ui,
                gettext(app.locale, "Playing from"),
                theme::regular(13.0),
                palette.secondary,
            );
            match from.page {
                Some(page) => {
                    if theme::link(ui, from.name, theme::semibold(13.0), palette.text).clicked() {
                        app.actions.push(Action::Open(page));
                    }
                }
                None => {
                    theme::text(ui, from.name, theme::semibold(13.0), palette.text);
                }
            }
        });
        ui.add_space(10.0);
    }
    if let Some(current) = current.as_ref() {
        theme::text(
            ui,
            gettext(app.locale, "Now playing"),
            theme::semibold(14.0),
            palette.text,
        );
        ui.add_space(4.0);
        let context = RowContext::Uris(Arc::from([current.uri().to_string()]));
        widgets::track_row(
            ui,
            app,
            TrackRow {
                index: 0,
                number: Some(1),
                item: current,
                context: &context,
                show_cover: true,
                show_album: !compact,
                added_at: None,
                added_by: None,
                added_by_id: None,
                show_added_by: false,
                show_plays: false,
                compact,
                thin: false,
                shift: 0.0,
                picked: false,
                picked_songs: &[],
                picked_positions: &[],
                position: None,
            },
        );
        ui.add_space(SECTION_GAP);
    }
    if queue_is_empty(app) {
        // Nothing queued at all yet: the only slot a drop could land on is
        // the first one.
        if reorderable
            && let Some(track) = queue_drop(ui, ui.clip_rect())
            // A queue row still held once the queue has emptied is the
            // song that just started, not a song to queue again.
            && !track.from_queue
        {
            app.actions.push(Action::InsertInQueue {
                items: track.items.clone(),
                position: 0,
            });
        }
        widgets::empty_state(
            ui,
            &palette,
            Icon::ListVideo,
            &gettext(app.locale, "Nothing queued"),
            &gettext(app.locale, "Queued songs appear here."),
        );
        return;
    }
    let row_height = if compact {
        theme::COMPACT_ROW_HEIGHT
    } else {
        theme::ROW_HEIGHT
    };
    let queue_len = app.queue.get().map(|queue| queue.queue.len()).unwrap_or(0);
    // The user's own songs get their own section on top; the playing
    // context's rows follow under the usual heading. One numbering runs
    // through both, because that is the order things play.
    if queued_len > 0 {
        // The trash sits with the songs it removes: only this section is
        // the user's to clear, the context below plays itself.
        ui.horizontal(|ui| {
            theme::text(
                ui,
                gettext(
                    app.locale,
                    // Translators: Songs added manually, before the current playlist or album continues.
                    "Playing next",
                ),
                theme::semibold(14.0),
                palette.text,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if reorderable {
                    clear_button(app, ui);
                }
            });
        });
        ui.add_space(4.0);
        if reorderable && egui::DragAndDrop::has_payload_of_type::<DragTrack>(ui.ctx()) {
            widgets::scroll_during_drag(ui);
        }
        let gap = ui.spacing().item_spacing.y;
        // Calculate the nearest drop slot from fixed row height because
        // virtualized rows are not all available during drawing.
        let list_top = ui.cursor().top();
        // Bound the hit test to Playing next's own rows and the space below
        // them, where the append-at-the-end slot sits. The scroll area's
        // clip rect also covers Next up below, which is never a drop target.
        let section_rect = egui::Rect::from_min_max(
            egui::pos2(ui.clip_rect().left(), list_top),
            egui::pos2(
                ui.clip_rect().right(),
                list_top + queued_len as f32 * (row_height + gap) + SECTION_GAP,
            ),
        );
        let magnet = ui.scope_id().with("queue-drop");
        let move_slot = reorderable
            .then(|| {
                let held = egui::DragAndDrop::payload::<DragTrack>(ui.ctx())?;
                // A queue row that carries no place to move from is a
                // Next up row, or one picked up while another device was
                // playing. It cannot move, and inserting it would queue a
                // second copy of its song, so it gets no slot.
                if held.from_queue && held.from.is_none() {
                    return None;
                }
                if !ui.rect_contains_pointer(section_rect) {
                    return None;
                }
                let pos = ui
                    .ctx()
                    .pointer_latest_pos()
                    .filter(|pos| section_rect.contains(*pos))?;
                let row = (pos.y - list_top) / (row_height + gap);
                (row >= 0.0).then(|| {
                    nearest_slot(row, ui.data(|d| d.get_temp::<usize>(magnet)), queued_len)
                })
            })
            .flatten();
        ui.data_mut(|d| match move_slot {
            Some(slot) => {
                d.insert_temp(magnet, slot);
            }
            None => {
                d.remove::<usize>(magnet);
                d.remove::<(f32, f32, f64)>(magnet.with("line"));
            }
        });
        warm_queue_covers(ui, app, 0, queued_len, row_height + gap, compact);
        let mut occurrences = std::collections::HashMap::new();
        widgets::virtual_rows(ui, queued_len, row_height + gap, |ui, index| {
            let width = ui.available_width();
            let mut travel = 0.0;
            if let Some(item) = app.queue.get().and_then(|q| q.queue.get(index)) {
                let id = ui.scope_id().with(("queue-place", item.uri()));
                let occurrence = occurrences.entry(id).or_insert(0_u32);
                let target = index as f32;
                let place = crate::motion::glide(ui.ctx(), id.with(*occurrence), target, 0.2);
                travel = (place - target).clamp(-1.5, 1.5) * (row_height + gap);
                *occurrence += 1;
            }
            let shift = ui.ctx().animate_value_with_time(
                ui.scope_id().with(("queue-move-shift", index)),
                match move_slot {
                    Some(slot) if index < slot => -4.0,
                    Some(_) => 4.0,
                    None => 0.0,
                },
                crate::motion::seconds(ui.ctx(), 0.12),
            );
            if let Some((at, start)) = ui.data(|d| d.get_temp::<(usize, f64)>(magnet.with("land")))
                && at == index
            {
                let t = ((ui.input(|i| i.time) - start) / 0.42) as f32;
                if t < 1.0 && !crate::motion::reduced(ui.ctx()) {
                    let bounds =
                        egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, row_height));
                    ui.painter().rect_filled(
                        bounds,
                        9,
                        palette.accent.gamma_multiply(0.20 * (1.0 - t).powi(2)),
                    );
                    ui.ctx().request_repaint();
                } else {
                    ui.data_mut(|d| d.remove::<(usize, f64)>(magnet.with("land")));
                }
            }
            queue_row(app, ui, index, compact, shift + travel);
            ui.allocate_space(egui::vec2(width, gap));
        });
        if let Some(slot) = move_slot {
            let y = list_top
                + crate::motion::glide(ui.ctx(), magnet.with("line"), slot as f32, 0.10)
                    * (row_height + gap);
            let point = egui::pos2(ui.max_rect().left() + 8., y);
            ui.painter().rect_filled(
                egui::Rect::from_center_size(
                    egui::pos2(ui.max_rect().center().x, y),
                    egui::vec2((ui.available_width() - 8.).max(1.), 10.),
                ),
                5,
                palette.accent.gamma_multiply(0.10),
            );
            ui.painter()
                .circle_filled(point, 6., palette.accent.gamma_multiply(0.19));
            ui.painter().circle_filled(point, 3.0, palette.accent);
            ui.painter().hline(
                ui.max_rect().x_range().shrink(8.0),
                y,
                egui::Stroke::new(2.0, palette.accent),
            );
            if ui.input(|input| input.pointer.button_released(egui::PointerButton::Primary))
                && let Some(track) = egui::DragAndDrop::take_payload::<DragTrack>(ui.ctx())
            {
                match track.from.as_ref() {
                    Some((origin, from)) if origin == "queue" => {
                        let from = *from as usize;
                        let uri = track.items[0].uri();
                        // Playback can advance mid-drag and shift queue
                        // indices; trust the recorded one only if it still
                        // names the dragged song, otherwise find where that
                        // song actually sits now. Not there at all means it
                        // left the queue, so there is nothing left to move.
                        let from = if app.manual_queue.get(from).map(String::as_str) == Some(uri) {
                            Some(from)
                        } else {
                            app.manual_queue.iter().position(|queued| queued == uri)
                        };
                        // A row dropped back on its own edges moves nothing.
                        if let Some(from) = from
                            && slot != from
                            && slot != from + 1
                        {
                            let destination = if slot > from { slot - 1 } else { slot };
                            let now = ui.input(|i| i.time);
                            ui.data_mut(|d| d.insert_temp(magnet.with("land"), (destination, now)));
                            app.actions.push(Action::MoveInQueue { from, to: slot });
                        }
                    }
                    _ => {
                        app.actions.push(Action::InsertInQueue {
                            items: track.items.clone(),
                            position: slot,
                        });
                    }
                }
            }
        }
        ui.add_space(SECTION_GAP);
    }
    // With Playing next empty, the panel holds no drop target at all: every
    // row on it belongs to Next up, which plays from the context and is never
    // rewritten. The player bar's Queue button still takes the drop.
    if queue_len > queued_len {
        theme::text(
            ui,
            gettext(
                app.locale,
                // Translators: Upcoming songs from the current playlist or album, after manually queued songs.
                "Next up",
            ),
            theme::semibold(14.0),
            palette.text,
        );
        ui.add_space(4.0);
        let unqueued = queue_len - queued_len;
        warm_queue_covers(ui, app, queued_len, unqueued, row_height, compact);
        widgets::virtual_rows(ui, queue_len - queued_len, row_height, |ui, index| {
            queue_row(app, ui, queued_len + index, compact, 0.0);
        });
    }
}

fn queue_is_empty(app: &App) -> bool {
    app.queue.get().is_none_or(|queue| queue.queue.is_empty())
}

#[derive(Default)]
struct Month {
    total: usize,
    artists: Vec<(String, usize)>,
}

fn recap(items: &[crate::api::models::PlayHistory]) -> Vec<(String, Month)> {
    let mut groups =
        std::collections::BTreeMap::<String, (usize, std::collections::HashMap<&str, usize>)>::new(
        );
    let zone = jiff::tz::TimeZone::system();
    for play in items {
        let Some(at) = play
            .played_at
            .as_deref()
            .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        else {
            continue;
        };
        let at = at.to_zoned_datetime(zone.clone());
        let month = format!("{:04}-{:02}", at.year(), at.month());
        let (total, artists) = groups.entry(month).or_default();
        *total += 1;
        if let Some(a) = play.track.artists.first() {
            *artists.entry(&a.name).or_default() += 1;
        }
    }
    groups
        .into_iter()
        .rev()
        .map(|(month, (total, artists))| {
            let mut artists: Vec<_> = artists
                .into_iter()
                .map(|(artist, count)| (artist.to_owned(), count))
                .collect();
            artists.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            artists.truncate(3);
            (month, Month { total, artists })
        })
        .collect()
}

fn monthly_recap(app: &App, ui: &mut egui::Ui) {
    let id = ui.scope_id().with("monthly-recap");
    let p = app.palette;
    let items = &app.recents_view;
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
    if theme::soft_button(
        ui,
        &p,
        Some(Icon::AudioLines),
        &gettext(app.locale, "Monthly recap"),
        open,
    )
    .clicked()
    {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if open {
        let cache = id.with("summary");
        let groups = ui.data_mut(|d| {
            let (source, months) = d.get_temp_mut_or_insert_with(cache, || {
                (Arc::downgrade(items), Arc::new(recap(items)))
            });
            if !source.ptr_eq(&Arc::downgrade(items)) {
                *source = Arc::downgrade(items);
                *months = Arc::new(recap(items));
            }
            Arc::clone(months)
        });
        let mut index = ui
            .data(|d| d.get_temp::<usize>(id.with("month")))
            .unwrap_or_default()
            .min(groups.len().saturating_sub(1));
        if let Some((date, stats)) = groups.get(index) {
            ui.horizontal_wrapped(|ui| {
                if groups.len() > 1
                    && theme::step_button(
                        ui,
                        &p,
                        Icon::ChevronLeft,
                        index + 1 < groups.len(),
                        &gettext(app.locale, "Previous"),
                    )
                    .clicked()
                {
                    index += 1;
                }
                theme::text(
                    ui,
                    format!(
                        "{date}  ·  {} {}",
                        stats.total,
                        gettext(app.locale, "Plays")
                    ),
                    theme::medium(13.0),
                    p.text,
                );
                if groups.len() > 1
                    && theme::step_button(
                        ui,
                        &p,
                        Icon::ChevronRight,
                        index > 0,
                        &gettext(app.locale, "Next"),
                    )
                    .clicked()
                {
                    index = index.saturating_sub(1);
                }
            });
            ui.data_mut(|d| d.insert_temp(id.with("month"), index));
            for (name, count) in &stats.artists {
                let (r, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 21.0),
                    egui::Sense::hover(),
                );
                let mut bar = r;
                bar.set_width(r.width() * (*count as f32 / stats.artists[0].1 as f32));
                ui.painter()
                    .rect_filled(bar, 4.0, p.accent.gamma_multiply(0.14));
                let text = crate::bidi::layout(
                    ui.painter(),
                    name,
                    theme::medium(12.0),
                    p.text,
                    (r.width() - 55.0).max(0.0),
                    1,
                    Some(crate::bidi::ELLIPSIS),
                );
                ui.painter().galley(
                    r.left_center() + egui::vec2(6.0, -0.5 * text.size().y),
                    text,
                    p.text,
                );
                ui.painter().text(
                    r.right_center() - egui::vec2(6.0, 0.0),
                    egui::Align2::RIGHT_CENTER,
                    count,
                    theme::medium(12.0),
                    p.text,
                );
            }
        } else {
            theme::text(
                ui,
                gettext(app.locale, "No recent plays"),
                theme::regular(13.0),
                p.secondary,
            );
        }
    }
    ui.add_space(6.0);
}

fn recents_contents(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    // Share the rows to avoid borrow issues while drawing. The rows are both
    // histories as one: what was played here, which Spotify is never told
    // about, and what Spotify knows of every other device.
    let items = Arc::clone(&app.recents_view);
    let loading = app.recents.loading;
    let error = app.recents.error.clone();
    let complete = app.recents.complete;
    let loaded_once = app.recents.loaded_once;

    if items.is_empty() {
        if loading {
            widgets::loading_row(ui, &palette, app.locale);
            return;
        }
        if let Some(err) = error {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                theme::icon(ui, Icon::CircleAlert, 16.0, palette.danger);
                theme::text(ui, &err, theme::regular(13.0), palette.secondary);
                if theme::soft_button(
                    ui,
                    &palette,
                    Some(Icon::Refresh),
                    &gettext(app.locale, "Retry"),
                    false,
                )
                .clicked()
                {
                    app.actions.push(Action::ReloadRecents);
                }
            });
            return;
        }
        if loaded_once {
            widgets::empty_state(
                ui,
                &palette,
                Icon::Clock,
                &gettext(app.locale, "No recent plays"),
                &gettext(app.locale, "Played songs appear here."),
            );
        } else {
            widgets::loading_row(ui, &palette, app.locale);
        }
        return;
    }

    monthly_recap(app, ui);

    // Show error inline if we have items but also an error on next page.
    if let Some(err) = error {
        ui.horizontal(|ui| {
            theme::icon(ui, Icon::CircleAlert, 14.0, palette.danger);
            theme::text(ui, &err, theme::regular(12.0), palette.secondary);
            if theme::soft_button(
                ui,
                &palette,
                Some(Icon::Refresh),
                &gettext(app.locale, "Retry"),
                false,
            )
            .clicked()
            {
                app.actions.push(Action::LoadMoreRecents);
            }
        });
        ui.add_space(6.0);
    }

    let row_height = theme::COMPACT_ROW_HEIGHT;
    // Build PlayableItems on the fly; virtual_rows needs stable index.
    widgets::virtual_rows(ui, items.len(), row_height, |ui, index| {
        let entry = &items[index];
        // Need owned PlayableItem for track_row; clone track.
        let item = PlayableItem::Track(entry.track.clone());
        let context = RowContext::Uris(Arc::from([entry.track.uri.clone()]));
        widgets::track_row(
            ui,
            app,
            TrackRow {
                index,
                number: None,
                item: &item,
                context: &context,
                show_cover: true,
                show_album: false,
                added_at: entry.played_at.as_deref(),
                added_by: None,
                added_by_id: None,
                show_added_by: false,
                show_plays: false,
                compact: true,
                thin: false,
                shift: 0.0,
                picked: false,
                picked_songs: &[],
                picked_positions: &[],
                position: None,
            },
        );
    });

    // Footer: loading more or load more trigger
    if loading {
        ui.add_space(8.0);
        widgets::loading_row(ui, &palette, app.locale);
    } else if !complete {
        ui.add_space(8.0);
        // Auto-load when near end, plus manual button as fallback.
        let can_load = app.recents.can_load_more();
        // Check if scroll is near end (same heuristic as widgets::load_more_when_near_end)
        let clip = ui.clip_rect();
        let cursor = ui.cursor().top();
        if can_load && cursor - clip.bottom() < 900.0 {
            app.actions.push(Action::LoadMoreRecents);
        }
        if theme::soft_button(
            ui,
            &palette,
            Some(Icon::Refresh),
            &gettext(app.locale, "Load more"),
            false,
        )
        .clicked()
        {
            app.actions.push(Action::LoadMoreRecents);
        }
    }
}

/// Fetches the covers of the queue's songs a little past those on screen,
/// for the `count` rows from `first` on that one `virtual_rows` call lays out.
fn warm_queue_covers(
    ui: &egui::Ui,
    app: &App,
    first: usize,
    count: usize,
    row_height: f32,
    compact: bool,
) {
    let songs = app.queue.get().map(|queue| queue.queue.as_slice());
    widgets::warm_row_covers(ui, app, count, row_height, compact, |index| {
        songs?.get(first + index)
    });
}

// Leave a little hysteresis at each midpoint so the target doesn't flicker
// when a stationary hand moves by a pixel or two.
fn nearest_slot(row: f32, previous: Option<usize>, len: usize) -> usize {
    previous
        .filter(|&slot| slot <= len && (slot as f32 - row).abs() < 0.60)
        .unwrap_or_else(|| (row.round() as usize).min(len))
}

#[test]
fn drop_slot_resists_jitter_and_clamps_to_the_editable_section() {
    assert_eq!(nearest_slot(2.51, None, 5), 3);
    assert_eq!(nearest_slot(2.51, Some(2), 5), 2);
    assert_eq!(nearest_slot(2.62, Some(2), 5), 3);
    assert_eq!(nearest_slot(6.2, Some(6), 5), 5);
}

/// One row of the queue, numbered and indexed by its place in the whole
/// queue, whichever section it sits in. `shift` parts rows around the slot
/// a dragged row would land in, in the "Playing next" section only.
fn queue_row(app: &mut App, ui: &mut egui::Ui, index: usize, compact: bool, shift: f32) {
    let Some(item) = app
        .queue
        .get()
        .and_then(|queue| queue.queue.get(index))
        .cloned()
    else {
        return;
    };
    widgets::track_row(
        ui,
        app,
        TrackRow {
            index,
            number: Some(index + 1),
            item: &item,
            context: &RowContext::Queue,
            show_cover: true,
            show_album: !compact,
            added_at: None,
            added_by: None,
            added_by_id: None,
            show_added_by: false,
            show_plays: false,
            compact,
            thin: false,
            shift,
            picked: false,
            picked_songs: &[],
            picked_positions: &[],
            position: None,
        },
    );
}
