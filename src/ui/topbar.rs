//! Navigation arrows, the search field in the middle, and what needs saying
//! at the end: an update or a lost connection.

use std::sync::Arc;

use egui::{Align, Galley, Layout, Sense, Vec2, pos2, vec2};

use crate::app::App;
use crate::i18n::gettext;
use crate::model::{Action, BackgroundActivity, Page};
use crate::theme::{self, Icon, Palette};

/// The gap the bar keeps between everything it lays out.
const ITEM_SPACING: f32 = 8.0;
const ICON_BUTTON_ICON: f32 = 19.0;
/// `theme::icon_button` pads its icon by 12 px.
const ICON_BUTTON_SIZE: f32 = ICON_BUTTON_ICON + 12.0;
const SPINNER_SIZE: f32 = 15.0;
/// A badge is as tall as its text plus this, and as wide as its text plus
/// the icon and matching padding at both ends.
const BADGE_PADDING_Y: f32 = 12.0;
const BADGE_ICON_CENTER: f32 = 14.0;
const BADGE_TEXT_LEFT: f32 = 24.0;
/// The text starts 24 px in; leave 8 px after it to match the space before
/// the icon.
const BADGE_PADDING_X: f32 = BADGE_TEXT_LEFT + 8.0;
/// The width the search field aims for, the most it ever takes, and the
/// least it shrinks to before the badge gives up its label instead.
const SEARCH_IDEAL: f32 = 200.0;
const SEARCH_MAX: f32 = 420.0;
const SEARCH_FLOOR: f32 = 130.0;
// After the badge collapses, a right panel can leave less than 130 points.
// Keep the original 80-point minimum inside the page's own toolbar.
const SEARCH_MIN: f32 = 80.0;
/// What always stays free at the right end. The spinner and the badge are
/// measured on top of it because they come and go.
const RIGHT_CONTROLS_WIDTH: f32 = super::widgets::PAGE_PADDING + ITEM_SPACING;

/// What precedes the field until the bar has drawn once: the page padding,
/// the back and forward buttons and the gaps after them.
const LEAD_GUESS: f32 = super::widgets::PAGE_PADDING + 2.0 * 32.0 + 3.0 * ITEM_SPACING + 8.0;
/// A badge collapsed to its icon: a square as tall as its 12.5 pt label.
const BADGE_CHIP: f32 = 15.0 + BADGE_PADDING_Y;

fn lead_id() -> egui::Id {
    egui::Id::unique("topbar-lead")
}

/// The narrowest the bar, and so the page under it, can be before its
/// controls run into each other: the narrowest field, with the spinner and
/// the update icon. Counting them even while they are away keeps the
/// panels and the window from changing width as they come and go.
pub fn least_width(ctx: &egui::Context) -> f32 {
    let lead = ctx
        .data(|data| data.get_temp(lead_id()))
        .unwrap_or(LEAD_GUESS);
    // With the gaps beside the page's sheet of glass.
    least_width_after(lead) + 2.0 * crate::liquid::GAP
}

fn least_width_after(lead: f32) -> f32 {
    lead + SEARCH_MIN
        + RIGHT_CONTROLS_WIDTH
        + SPINNER_SIZE
        + ITEM_SPACING
        + ITEM_SPACING
        + BADGE_CHIP
}

/// How the top bar divides itself for one window width.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TopbarFit {
    /// How wide the search field may be.
    search: f32,
    /// Whether the update label fits.
    labels: bool,
}

/// Divide the bar. The search field keeps the half it has always had, but
/// never so much that the right end has to reach over it, and the badge
/// falls back to its icon before the field shrinks past reading size.
///
/// `labelled` and `icons` are what the badge needs with and without its
/// text, each already including the spacing that precedes it.
fn topbar_fit(room: f32, controls: f32, labelled: f32, icons: f32) -> TopbarFit {
    // SEARCH_IDEAL is above SEARCH_FLOOR, so the clamp below is well ordered.
    let ideal = (room * 0.5).clamp(SEARCH_IDEAL, SEARCH_MAX);
    let labels = room - controls - labelled >= SEARCH_FLOOR;
    let badges = if labels { labelled } else { icons };
    TopbarFit {
        // Never wider than what is left: on the narrowest page not even
        // SEARCH_MIN fits.
        search: (room - controls - badges).clamp(0.0, ideal),
        labels,
    }
}

/// What at the right end makes way, one at a time in this order, when a
/// window held narrow by its monitor leaves less than `least_width`. The
/// offline sign makes way last.
const YIELDING: [Yielding; 3] = [Yielding::Spinner, Yielding::Update, Yielding::Offline];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Yielding {
    Spinner,
    Update,
    Offline,
}

/// How many of the `YIELDING` controls to leave out so the rest fits beside
/// the narrowest search field. `needed` is the room everything asks for with
/// that field, and `widths` what each control gives back, 0 when it is away.
fn controls_to_drop(room: f32, mut needed: f32, widths: [f32; YIELDING.len()]) -> usize {
    if needed <= room {
        return 0;
    }
    // With this little room, keep the field and the first control apart.
    needed += ITEM_SPACING;
    let mut dropped = 0;
    while needed > room && dropped < widths.len() {
        needed -= widths[dropped];
        dropped += 1;
    }
    dropped
}

/// What a badge asks of the bar, including the spacing before it.
fn badge_width(galley: Option<&Arc<Galley>>, labels: bool) -> f32 {
    galley.map_or(0.0, |galley| {
        ITEM_SPACING
            + if labels {
                galley.size().x + BADGE_PADDING_X
            } else {
                galley.size().y + BADGE_PADDING_Y
            }
    })
}

/// A pill at the right end of the bar: an icon with its label, or the icon
/// alone once the bar is too narrow to spare the room for words.
fn badge(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    galley: Arc<Galley>,
    labels: bool,
) -> egui::Response {
    let height = galley.size().y + BADGE_PADDING_Y;
    let size = if labels {
        vec2(galley.size().x + BADGE_PADDING_X, height)
    } else {
        Vec2::splat(height)
    };
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    // Collapsed to its icon the badge has no text on screen, so its label
    // reaches a screen reader as the widget's name.
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), galley.text())
    });
    ui.painter()
        .rect_filled(rect, crate::look::CORNER, palette.surface);
    let icon_center = if labels {
        pos2(rect.left() + BADGE_ICON_CENTER, rect.center().y)
    } else {
        rect.center()
    };
    icon.image(palette.secondary, 13.0).paint_at(
        ui,
        egui::Rect::from_center_size(icon_center, Vec2::splat(13.0)),
    );
    if labels {
        ui.painter().galley(
            pos2(
                rect.left() + BADGE_TEXT_LEFT,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            palette.secondary,
        );
    }
    response
}

fn nav_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    enabled: bool,
    tooltip: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::splat(32.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    if ui.is_rect_visible(rect) {
        let (hover, down) = if enabled {
            theme::button_feedback(ui, &response)
        } else {
            (0.0, 0.0)
        };
        ui.painter().circle_filled(
            rect.center(),
            16.0,
            palette.surface_hover.gamma_multiply(hover),
        );
        let color = if enabled {
            palette.secondary.lerp_to_gamma(palette.text, hover)
        } else {
            palette.dim
        };
        theme::paint_icon(
            ui,
            icon,
            rect,
            theme::feedback_size(ui, 18.0, hover, down),
            color,
        );
    }
    theme::focus_ring(ui, &response);
    if enabled {
        response.on_hover_text(tooltip)
    } else {
        response
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let width = ui.available_width();
    let window_controls = super::window_controls_reservation(
        ui.ctx(),
        app.show_queue_panel || app.show_friends_panel,
        app.show_lyrics_panel,
        width,
    );
    // Where the titlebar used to be: the bar grows upwards into that space and
    // its empty parts drag the window.
    let inset = theme::titlebar_inset(ui.ctx());
    let content_height = theme::top_bar_height() + inset;
    if fastframe_titlebar::enabled() {
        fastframe_titlebar::drag(
            ui,
            egui::Rect::from_min_size(
                ui.cursor().min,
                vec2(width, content_height + window_controls.topbar_top),
            ),
        );
    }
    // Balance the visible Windows header, including the gap below the
    // control row.
    let top_padding = if cfg!(windows) && fastframe_titlebar::enabled() {
        4.0
    } else {
        0.0
    };
    ui.add_space(window_controls.topbar_top + top_padding);
    ui.allocate_ui_with_layout(
        vec2(width, content_height - top_padding),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add_space(super::widgets::PAGE_PADDING);
            ui.spacing_mut().item_spacing.x = ITEM_SPACING;
            if nav_button(
                ui,
                &palette,
                Icon::ChevronLeft,
                app.can_go_back(),
                &gettext(locale, "Back"),
            )
            .clicked()
            {
                app.actions.push(Action::Back);
            }
            if nav_button(
                ui,
                &palette,
                Icon::ChevronRight,
                app.can_go_forward(),
                &gettext(locale, "Forward"),
            )
            .clicked()
            {
                app.actions.push(Action::Forward);
            }
            ui.add_space(8.0);

            // Measure the update before the search field takes its share.
            let update = app.update.clone().filter(|release| {
                app.snoozed_release.as_ref() != Some(&release.version)
                    || matches!(
                        app.update_download,
                        crate::updates::DownloadState::Downloading { .. }
                            | crate::updates::DownloadState::Ready(_)
                            | crate::updates::DownloadState::Failed(_)
                    )
            });
            let update_galley = update.as_ref().map(|update| {
                let label = match &app.update_download {
                    crate::updates::DownloadState::Ready(_) => {
                        gettext(locale, "Update ready").into_owned()
                    }
                    crate::updates::DownloadState::Downloading { .. } => {
                        gettext(locale, "Downloading update…").into_owned()
                    }
                    _ => {
                        // Translators: {version} is a version number such as 1.2.0.
                        gettext(locale, "Update to {version}").replace("{version}", &update.version)
                    }
                };
                ui.painter()
                    .layout_no_wrap(label, theme::medium(13.0), palette.secondary)
            });
            // Ask once, so the bar reserves room for exactly the spinner it
            // then draws.
            let activity = app.background_activity();
            let busy = activity.is_some();
            let update_width = |labels: bool| badge_width(update_galley.as_ref(), labels);
            let offline_width = if app.network_reachable {
                0.0
            } else {
                ICON_BUTTON_SIZE + 4.0
            };
            let controls = RIGHT_CONTROLS_WIDTH
                + offline_width
                + if busy {
                    SPINNER_SIZE + ITEM_SPACING
                } else {
                    0.0
                };

            let search_room = (ui.available_width() - window_controls.topbar_width).max(0.0);
            // What sits before the field: the page padding, the navigation
            // buttons, and any window buttons. The panels beside the page
            // keep room for it (`least_width`).
            let lead = width - ui.available_width() + window_controls.topbar_width;
            ui.ctx().data_mut(|data| data.insert_temp(lead_id(), lead));
            let widths = YIELDING.map(|control| match control {
                Yielding::Spinner if busy => SPINNER_SIZE + ITEM_SPACING,
                Yielding::Spinner => 0.0,
                Yielding::Update => update_width(false),
                Yielding::Offline => offline_width,
            });
            let icons = update_width(false);
            let dropped = controls_to_drop(search_room, controls + icons + SEARCH_MIN, widths);
            let shows = |control: Yielding| !YIELDING[..dropped].contains(&control);
            let fit = if dropped == 0 {
                topbar_fit(search_room, controls, update_width(true), icons)
            } else {
                let freed: f32 = widths[..dropped].iter().sum();
                TopbarFit {
                    search: (search_room - ITEM_SPACING - (controls + icons - freed)).max(0.0),
                    labels: false,
                }
            };
            let search_width = fit.search;
            // The field sits in the middle of the page while there is room.
            let badges = update_width(fit.labels);
            let spare = search_room - controls - badges - search_width;
            let middle = (width - search_width) / 2.0 - (width - ui.available_width());
            ui.add_space(middle.min(spare).max(0.0));
            let id = egui::Id::unique("global-search");
            let before = app.search.query.clone();
            if app.search.focus_requested {
                app.search.focus_requested = false;
                // As in browsers, select the query on focus so typing replaces
                // it. Apply the selection before the field draws: egui handles
                // typed text inside `TextEdit::show`, so a character arriving
                // this frame must already see the selection.
                let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                let end = app.search.query.chars().count();
                if end > 0 {
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(end),
                        )));
                    state.store(ui.ctx(), id);
                }
                ui.memory_mut(|memory| memory.request_focus(id));
            }
            let selected = egui::TextEdit::load_state(ui.ctx(), id)
                .and_then(|state| state.cursor.char_range())
                .is_some_and(|range| !range.is_empty());
            let response = super::widgets::search_field(
                ui,
                &palette,
                app.locale,
                id,
                &mut app.search.query,
                &gettext(locale, "What do you want to play?"),
                search_width,
            );
            // Clear empties the field and hands it focus in the same frame.
            // Neither should leave the page: only typing a query does.
            let cleared = app.search.query.is_empty() && !before.is_empty();
            if response.gained_focus() && !cleared && !matches!(app.page(), Page::Search) {
                app.actions.push(Action::Open(Page::Search));
            }
            if app.search.query != before {
                // Typing over a selection, or emptying the field, starts a
                // new query rather than editing the last one.
                if selected || app.search.query.is_empty() {
                    app.actions.push(Action::EndSearchRun);
                }
                app.search.typed_at = Some(std::time::Instant::now());
                if !cleared && !matches!(app.page(), Page::Search) {
                    app.actions.push(Action::Open(Page::Search));
                }
            }
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                let query = app.search.query.clone();
                app.actions.push(Action::Search(query));
            }
            if response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                response.surrender_focus();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(window_controls.topbar_width);
                ui.add_space(super::widgets::PAGE_PADDING);
                if !app.network_reachable && shows(Yielding::Offline) {
                    ui.add_space(4.0);
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::splat(ICON_BUTTON_SIZE), Sense::hover());
                    if ui.is_rect_visible(rect) {
                        let fill = if response.hovered() {
                            if palette.dark {
                                egui::Color32::from_rgb(38, 110, 205)
                            } else {
                                egui::Color32::from_rgb(66, 133, 244)
                            }
                        } else if palette.dark {
                            egui::Color32::from_rgb(28, 92, 178)
                        } else {
                            egui::Color32::from_rgb(41, 121, 255)
                        };
                        ui.painter().circle_filled(rect.center(), 14.5, fill);
                        theme::paint_icon(
                            ui,
                            Icon::WifiOff,
                            rect,
                            ICON_BUTTON_ICON,
                            egui::Color32::WHITE,
                        );
                    }
                    response.on_hover_text(gettext(
                        locale,
                        "Rustifly is offline. Reconnecting automatically when connection returns.",
                    ));
                }
                // A quiet spinner once the app has been at something in the
                // background for a while, long enough that fast requests
                // never flash it.
                if let Some(activity) = activity.filter(|_| shows(Yielding::Spinner)) {
                    let hint = match activity {
                        BackgroundActivity::Library => gettext(locale, "Updating your library…"),
                        BackgroundActivity::Updates => gettext(locale, "Checking for updates…"),
                        BackgroundActivity::Spotify => gettext(locale, "Waiting for Spotify…"),
                    };
                    theme::quiet_spinner(ui, SPINNER_SIZE, palette.secondary)
                        .on_hover_text(hint.as_ref());
                }
                // A newer release. Most people never visit a releases page,
                // so the app says so, quietly, until they do.
                if let (Some(galley), Some(update)) = (update_galley, update)
                    && shows(Yielding::Update)
                    && badge(ui, &palette, Icon::Info, galley, fit.labels)
                        .on_hover_text(
                            // Translators: {version} is a version number such as 1.2.0.
                            gettext(locale, "Version {version} is available.")
                                .replace("{version}", &update.version),
                        )
                        .clicked()
                {
                    app.actions.push(Action::ShowUpdate);
                }
            });
        },
    );
}

#[cfg(test)]
mod topbar_fit_tests {
    use super::*;

    const UPDATE: f32 = ITEM_SPACING + 152.0;
    // Collapsed, a badge is a square chip as tall as its text.
    const CHIP: f32 = ITEM_SPACING + 15.0 + BADGE_PADDING_Y;

    /// The narrowest bar the app can produce: a 760 px window, its sidebar,
    /// and the navigation buttons all taken out.
    const NARROWEST_BAR: f32 = 398.0;

    fn right_end(room: f32, labelled: f32, icons: f32) -> f32 {
        let fit = topbar_fit(room, RIGHT_CONTROLS_WIDTH, labelled, icons);
        let badges = if fit.labels { labelled } else { icons };
        RIGHT_CONTROLS_WIDTH + badges - (room - fit.search)
    }

    #[test]
    fn a_wide_bar_keeps_the_field_it_always_had() {
        let fit = topbar_fit(2000.0, RIGHT_CONTROLS_WIDTH, UPDATE, CHIP);
        assert_eq!(fit.search, SEARCH_MAX);
        assert!(fit.labels);
        // Half the room, as before, while half still fits.
        let fit = topbar_fit(700.0, RIGHT_CONTROLS_WIDTH, 0.0, 0.0);
        assert_eq!(fit.search, 350.0);
    }

    #[test]
    fn the_right_end_never_reaches_over_the_search_field() {
        let mut room = NARROWEST_BAR;
        while room <= 2400.0 {
            for (labelled, icons) in [(0.0, 0.0), (UPDATE, CHIP)] {
                let over = right_end(room, labelled, icons);
                assert!(
                    over <= 0.0,
                    "badges overlap the field by {over} px on a {room} px bar"
                );
            }
            room += 1.0;
        }
    }

    #[test]
    fn a_right_panel_can_narrow_search_after_the_badge_collapses() {
        let room = RIGHT_CONTROLS_WIDTH + CHIP + 100.0;
        let fit = topbar_fit(room, RIGHT_CONTROLS_WIDTH, UPDATE, CHIP);
        assert!(!fit.labels);
        assert_eq!(fit.search, 100.0);
        assert_eq!(right_end(room, UPDATE, CHIP), 0.0);
    }

    #[test]
    fn a_narrow_bar_trades_the_badge_label_for_its_icon() {
        assert!(topbar_fit(1400.0, RIGHT_CONTROLS_WIDTH, UPDATE, CHIP).labels);
        // The 1080 px window of the report that started this.
        assert!(topbar_fit(952.0, RIGHT_CONTROLS_WIDTH, UPDATE, CHIP).labels);
        let tight = RIGHT_CONTROLS_WIDTH + CHIP + SEARCH_MIN;
        assert!(!topbar_fit(tight, RIGHT_CONTROLS_WIDTH, UPDATE, CHIP).labels);
    }

    /// At the least width the panels leave it, the bar still holds the
    /// spinner and update icon beside the narrowest field (#624).
    #[test]
    fn the_least_width_holds_every_control_beside_the_field() {
        let lead = LEAD_GUESS;
        let room = least_width_after(lead) - lead;
        let controls = RIGHT_CONTROLS_WIDTH + SPINNER_SIZE + ITEM_SPACING;
        let fit = topbar_fit(room, controls, UPDATE, CHIP);
        assert!(!fit.labels);
        assert_eq!(fit.search, SEARCH_MIN);
        assert!(controls + CHIP + fit.search <= room);
    }

    /// Below the least width, controls make way one at a time, only as many
    /// as it takes, and never while everything fits.
    #[test]
    fn a_bar_below_its_least_width_leaves_out_what_does_not_fit() {
        let spinner = SPINNER_SIZE + ITEM_SPACING;
        let offline = ICON_BUTTON_SIZE + ITEM_SPACING;
        let widths = [spinner, CHIP, offline];
        let needed = least_width_after(0.0) + offline;
        assert_eq!(controls_to_drop(needed, needed, widths), 0);
        assert_eq!(controls_to_drop(needed - 1.0, needed, widths), 1);
        assert_eq!(controls_to_drop(needed - 40.0, needed, widths), 2);
        // A control that is away gives nothing back.
        assert_eq!(
            controls_to_drop(needed - 1.0, needed, [0.0, CHIP, offline]),
            2
        );
        // The offline sign stays while leaving out the rest is enough.
        assert_eq!(
            controls_to_drop(needed - spinner - CHIP + ITEM_SPACING, needed, widths),
            2
        );
        assert_eq!(controls_to_drop(needed - spinner - CHIP, needed, widths), 3);
        assert_eq!(controls_to_drop(0.0, needed, widths), 3);
    }

    #[test]
    fn the_field_stays_readable_however_tight_the_bar_gets() {
        let mut room = NARROWEST_BAR;
        while room <= 2400.0 {
            let fit = topbar_fit(room, RIGHT_CONTROLS_WIDTH, UPDATE, CHIP);
            assert!(fit.search >= SEARCH_FLOOR, "field is {} px", fit.search);
            assert!(fit.search <= SEARCH_MAX);
            room += 1.0;
        }
    }

    #[test]
    fn badge_leaves_matching_end_padding() {
        let ctx = egui::Context::default();
        let palette = Palette::dark();
        let mut rect = egui::Rect::NOTHING;
        let mut text_width = 0.0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = ui.painter().layout_no_wrap(
                "Update to 9.9.9".into(),
                theme::medium(13.0),
                palette.accent,
            );
            text_width = galley.size().x;
            assert_eq!(
                badge_width(Some(&galley), true),
                ITEM_SPACING + text_width + BADGE_PADDING_X
            );
            rect = badge(ui, &palette, Icon::Info, galley, true).rect;
        });
        output.textures_delta.clear();
        let right_padding = rect.width() - (BADGE_TEXT_LEFT + text_width);
        let left_icon_box_padding = BADGE_ICON_CENTER - 13.0 / 2.0;
        assert_eq!(right_padding, 8.0);
        assert!((right_padding - left_icon_box_padding).abs() <= 0.5);
    }
}
