//! The Settings page.

use egui::{Align, CornerRadius, Frame, Layout, Margin, Vec2, vec2};

use crate::api::models::pick_image;
use crate::app::App;
use crate::i18n::{gettext, ngettext, pgettext};
use crate::model::{Action, Dialog};
use crate::settings::{LanguageChoice, ProxyMode, ThemeChoice};
use crate::theme::{self, Icon, Palette};

use super::widgets;
mod music_check;
mod parts;
use parts::{field, group, head, link_row, part, say, segments, segments_width};

const PLAYBACK_DIRTY_ID: &str = "playback-settings-dirty";
pub(crate) const PERSONAL_APP_FOCUS_ID: &str = "focus-personal-app-setup";
const SETTINGS_FILTER_ID: &str = "settings-filter";

/// Whether a settings row matches the filter query (case-insensitive).
/// An empty query matches everything, so the page reads exactly as
/// before when the search field is empty.
pub(crate) fn row_matches(needle: &str, title: &str, description: &str) -> bool {
    let needle = needle.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    title.to_lowercase().contains(&needle) || description.to_lowercase().contains(&needle)
}

/// Text shared by section selection and the rendered row. Conditional rows
/// participate only on the platforms and account states where they exist.
pub(super) struct RowText<'a> {
    title: std::borrow::Cow<'a, str>,
    description: std::borrow::Cow<'a, str>,
    available: bool,
    /// Whether the description says how things stand, and so always shows.
    live: bool,
}

impl<'a> RowText<'a> {
    pub(super) fn new(
        title: impl Into<std::borrow::Cow<'a, str>>,
        description: impl Into<std::borrow::Cow<'a, str>>,
    ) -> Self {
        Self {
            title: title.into(),
            description: description.into(),
            available: true,
            live: false,
        }
    }

    /// Keeps the description in sight: it reports something, or names a
    /// condition to know before choosing.
    pub(super) fn live(mut self, live: bool) -> Self {
        self.live = live;
        self
    }

    pub(super) fn when(mut self, available: bool) -> Self {
        self.available = available;
        self
    }

    fn matches(&self, needle: &str, section: &str) -> bool {
        self.available
            && (needle.is_empty()
                || section.to_lowercase().contains(needle)
                || row_matches(needle, &self.title, &self.description))
    }
}

/// The GitHub release page of the running version, opened by About's
/// Release notes button. Every release is tagged `v` and its version.
const RELEASE_NOTES_URL: &str = concat!(
    env!("CARGO_PKG_REPOSITORY"),
    "/releases/tag/v",
    env!("CARGO_PKG_VERSION")
);

/// fastframe's site, opened by About's fastframe button. fastframe is the
/// shared desktop layer Rustifly is built on, so it is named there by name.
const FASTFRAME_URL: &str = "https://fastframe.dev";

fn section_matches(needle: &str, title: &str, rows: &[RowText<'_>]) -> bool {
    let needle = needle.trim().to_lowercase();
    rows.iter().any(|row| row.matches(&needle, title))
}

pub(super) fn filtered_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    needle: &str,
    section: &str,
    row: &RowText<'_>,
    control: impl FnOnce(&mut egui::Ui),
) {
    filtered_row_sized(ui, palette, needle, section, row, 0.0, control);
}

/// `filtered_row` for a row with no control.
pub(super) fn filtered_note(
    ui: &mut egui::Ui,
    palette: &Palette,
    needle: &str,
    section: &str,
    row: &RowText<'_>,
) {
    if row.matches(needle, section) {
        parts::lit(ui, palette, |ui| {
            ui.add_space(ROW_PADDING);
            fastframe_ui::SettingItem::new(&*row.title)
                .description(&*row.description)
                .show_note(ui);
            ui.add_space(ROW_PADDING);
        });
    }
}

/// `filtered_row` for a choice that stands under its name.
pub(super) fn filtered_choice(
    ui: &mut egui::Ui,
    palette: &Palette,
    needle: &str,
    section: &str,
    row: &RowText<'_>,
    choice: impl FnOnce(&mut egui::Ui),
) {
    if row.matches(needle, section) {
        grouped_row(ui, palette, row, !needle.is_empty(), None, |_| {});
        ui.add_space(4.0);
        ui.scope(choice);
        ui.add_space(14.0);
    }
}

/// A row of a group: its name, and a control at the right that keeps
/// `width` points for itself. What the row does is told once the pointer
/// rests on its name; a search and a `live` row show it at once.
fn grouped_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    row: &RowText<'_>,
    told: bool,
    width: Option<f32>,
    control: impl FnOnce(&mut egui::Ui),
) {
    let reserved = width.map_or(0.0, |width| {
        width.max(ROW_CONTROL).min(ui.available_width())
    });
    let about = &*row.description;
    let told = told || row.live;
    let mut item = fastframe_ui::SettingItem::new(&*row.title);
    if told && !about.is_empty() {
        item = item.description(about);
    }
    let draw = |ui: &mut egui::Ui| {
        ui.add_space(ROW_PADDING);
        if width.is_some() {
            item.show(ui, |ui| {
                ui.set_min_width(reserved);
                control(ui);
            });
        } else {
            item.show_note(ui);
        }
        ui.add_space(ROW_PADDING);
    };
    let rect = if width.is_some() {
        parts::lit(ui, palette, draw)
    } else {
        let top = ui.cursor().min;
        draw(ui);
        egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.cursor().top()))
    };
    if !told && !about.is_empty() {
        widgets::about_on_hover(ui, rect, reserved, &row.title, about);
    }
}

/// The room above and below a row's words, on top of the row's own.
const ROW_PADDING: f32 = 6.0;

/// The width a row keeps free for its control.
const ROW_CONTROL: f32 = 200.0;

/// A group of `rows`, left out when none of them matches.
#[allow(clippy::too_many_arguments, reason = "a group and its search")]
fn matching_group(
    ui: &mut egui::Ui,
    palette: &Palette,
    title: &str,
    needle: &str,
    section: &str,
    rows: &[&RowText<'_>],
    add: impl FnOnce(&mut egui::Ui),
) {
    if rows.iter().any(|row| row.matches(needle, section)) {
        group(ui, palette, title, add);
    }
}

/// `filtered_row` for a control that needs `control_width` points.
fn filtered_row_sized(
    ui: &mut egui::Ui,
    palette: &Palette,
    needle: &str,
    section: &str,
    row: &RowText<'_>,
    control_width: f32,
    control: impl FnOnce(&mut egui::Ui),
) {
    if row.matches(needle, section) {
        let told = !needle.is_empty();
        grouped_row(ui, palette, row, told, Some(control_width), control);
    }
}

/// Forget the search text, so a flow that lands on a specific row (like
/// the Personal App setup) always finds that row visible and focusable.
pub(crate) fn clear_search(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<String>(egui::Id::unique(SETTINGS_FILTER_ID)));
}
const PROXY_DIRTY_ID: &str = "proxy-settings-dirty";

/// The last row of Soloist's group, which opens its guide.
pub(super) fn guide_row(ui: &mut egui::Ui, palette: &Palette, label: &str) -> bool {
    link_row(ui, palette, Icon::Info, label, true).clicked()
}

/// An area's own page: its name and its groups.
fn section(
    ui: &mut egui::Ui,
    palette: &Palette,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(parts::WIDTH));
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            head(ui, palette, title);
        }
        add_contents(ui);
    });
    ui.add_space(4.0);
}

/// What the local files row says: the folder and how many songs it holds,
/// or what a folder is for.
fn local_files_detail(app: &App) -> String {
    let locale = app.locale;
    let Some(folder) = app.settings.local_files_folder() else {
        return gettext(
            locale,
            "Play the local files your playlists list from a folder on this computer.",
        )
        .into_owned();
    };
    let folder = if app.settings.more_music_folders.is_empty() {
        folder.display().to_string()
    } else {
        format!(
            "{} (+{})",
            folder.display(),
            app.settings.more_music_folders.len()
        )
    };
    match &app.local_files {
        Some((_, uris)) => ngettext(
            locale,
            // Translators: {count} is a number of songs, {folder} a folder on this computer.
            "{count} song in {folder}",
            "{count} songs in {folder}",
            uris.len() as u32,
        )
        .replace("{count}", &uris.len().to_string())
        .replace("{folder}", &folder),
        // Translators: {folder} is a folder on this computer.
        None => gettext(locale, "Looking for songs in {folder}…").replace("{folder}", &folder),
    }
}

/// Soloist supplies audio, while this separate Spotify approval supplies
/// library features. Reuse the existing grant without changing players.
pub(super) fn spotify_access_control(app: &mut App, ui: &mut egui::Ui) {
    use crate::backend::LocalPlayback;
    let locale = app.locale;
    let palette = app.palette;
    let (status, busy, action) = match &app.local_playback {
        LocalPlayback::Ready { .. } => (gettext(locale, "Connected"), false, None),
        LocalPlayback::Authorizing => (
            gettext(locale, "Finish authorizing in your browser."),
            true,
            None,
        ),
        LocalPlayback::Connecting => (gettext(locale, "Connecting to Spotify…"), true, None),
        LocalPlayback::WaitingForNetwork => (gettext(locale, "Waiting for network…"), true, None),
        LocalPlayback::Unavailable => ("".into(), false, Some(gettext(locale, "Authorize"))),
        LocalPlayback::Failed(_) => ("".into(), false, Some(gettext(locale, "Try again"))),
    };
    if let Some(action) = action {
        let mut response = theme::pill_button(ui, &palette, &action, true);
        if let LocalPlayback::Failed(error) = &app.local_playback {
            response = response.on_hover_text(error);
        }
        if response.clicked() {
            app.actions.push(Action::EnablePlayback);
        }
    } else {
        ui.horizontal_wrapped(|ui| {
            if busy {
                theme::spinner(ui, 14.0, palette.secondary);
            }
            let galley = crate::bidi::layout(
                ui.painter(),
                &status,
                theme::regular(13.0),
                palette.secondary,
                ui.available_width(),
                usize::MAX,
                None,
            );
            ui.add(egui::Label::new(galley));
        });
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    #[cfg(any(test, feature = "demo"))]
    if let Some(filter) = app.demo_settings_filter.take() {
        ui.data_mut(|data| data.insert_temp(egui::Id::unique(SETTINGS_FILTER_ID), filter));
    }
    let page_start = ui.cursor().min;
    let area_id = egui::Id::unique("settings-area");
    let mut area = ui
        .data(|data| data.get_temp::<Option<Area>>(area_id))
        .unwrap_or_else(Area::first);
    let mut filter = ui
        .data(|data| data.get_temp::<String>(egui::Id::unique(SETTINGS_FILTER_ID)))
        .unwrap_or_default();
    beside_rail(app, ui, area, &mut filter, |app, ui, filter, picked| {
        match picked {
            Some(Area::Tune) => app.actions.push(Action::Open(crate::model::Page::Tune)),
            Some(picked) => {
                area = Some(picked);
                filter.clear();
            }
            None => {}
        }
        settle(ui, area_id, area, filter, page_start);
        page(app, ui, filter, area);
    });
}

/// Rustifly Tune is a page of its own and still a part of the settings, so
/// their areas and search stay beside it.
pub(super) fn beside_tune(
    app: &mut App,
    ui: &mut egui::Ui,
    content: impl FnOnce(&mut App, &mut egui::Ui),
) {
    let mut filter = String::new();
    beside_rail(
        app,
        ui,
        Some(Area::Tune),
        &mut filter,
        |app, ui, filter, picked| {
            let picked = picked.filter(|picked| *picked != Area::Tune);
            if picked.is_some() || !filter.is_empty() {
                ui.data_mut(|data| {
                    if let Some(picked) = picked {
                        data.insert_temp(egui::Id::unique("settings-area"), Some(picked));
                    }
                    data.insert_temp(egui::Id::unique(SETTINGS_FILTER_ID), filter.clone());
                });
                app.actions.push(Action::Open(crate::model::Page::Settings));
            }
            let came = egui::Id::unique(("settings-came", Some(Area::Tune)));
            super::enter(ui, came, 0.24, vec2(0.0, 14.0), |ui| content(app, ui));
        },
    );
}

/// The settings' name, search and areas: a rail beside `content`, or rows
/// above it in a narrow window. `content` gets the area just picked.
fn beside_rail(
    app: &mut App,
    ui: &mut egui::Ui,
    area: Option<Area>,
    filter: &mut String,
    content: impl FnOnce(&mut App, &mut egui::Ui, &mut String, Option<Area>),
) {
    let palette = app.palette;
    let locale = app.locale;
    let search = |ui: &mut egui::Ui, filter: &mut String, width: f32| {
        widgets::search_field(
            ui,
            &palette,
            locale,
            egui::Id::unique("settings-search-field"),
            filter,
            &gettext(locale, "Search settings"),
            width,
        );
    };
    let title = gettext(locale, "Settings");
    if ui.available_width() < RAIL_MIN_PAGE {
        let short = ui.ctx().content_rect().height() < 660.0;
        theme::text(
            ui,
            title,
            theme::bold(if short { 22.0 } else { 26.0 }),
            palette.text,
        );
        ui.add_space(if short { 2.0 } else { 6.0 });
        let width = ui.available_width().min(400.0);
        search(ui, filter, width);
        ui.add_space(4.0);
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for choice in Area::ALL {
                let on = area == Some(choice) && filter.trim().is_empty();
                let label = choice.label(locale);
                if theme::tab_button(ui, Some(choice.icon()), &label, on).clicked() {
                    picked = Some(choice);
                }
            }
        });
        ui.add_space(12.0);
        content(app, ui, filter, picked);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = RAIL_GAP;
        let (space, _) = ui.allocate_exact_size(vec2(RAIL, RAIL_HEIGHT), egui::Sense::hover());
        // The rail stays in view while the settings scroll past it, unless
        // the window is too low to show all of it.
        let view = ui.clip_rect();
        let top = if view.height() >= RAIL_HEIGHT + 32.0 {
            space.top().max(view.top() + 16.0)
        } else {
            space.top()
        };
        let mut rail = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("settings-rail")
                .max_rect(egui::Rect::from_min_size(
                    egui::pos2(space.left(), top),
                    vec2(RAIL, RAIL_HEIGHT),
                ))
                .layout(Layout::top_down(Align::Min)),
        );
        theme::text(&mut rail, title, theme::bold(24.0), palette.text);
        rail.add_space(6.0);
        search(&mut rail, filter, RAIL);
        rail.add_space(10.0);
        let picked = areas(&mut rail, &palette, locale, area, filter);
        ui.vertical(|ui| content(app, ui, filter, picked));
    });
}

/// Keeps what is chosen and typed for the next frame.
fn settle(ui: &egui::Ui, id: egui::Id, area: Option<Area>, filter: &str, top: egui::Pos2) {
    let changed = ui.data_mut(|data| {
        let switched = data
            .get_temp::<Option<Area>>(id)
            .is_some_and(|old| old != area);
        data.insert_temp(id, area);
        let last =
            data.get_temp_mut_or_insert_with(egui::Id::unique(SETTINGS_FILTER_ID), String::new);
        if last == filter {
            switched
        } else {
            filter.clone_into(last);
            true
        }
    });
    if changed && top.y < ui.clip_rect().top() {
        ui.scroll_to_rect_animation(
            egui::Rect::from_min_size(top, Vec2::ZERO),
            Some(Align::Min),
            egui::style::ScrollAnimation::none(),
        );
    }
}

/// The open area, or what matches the words typed, wherever it is.
fn page(app: &mut App, ui: &mut egui::Ui, filter: &str, area: Option<Area>) {
    let area = area.filter(|_| filter.trim().is_empty());
    let came = egui::Id::unique(("settings-came", area));
    super::enter(ui, came, 0.24, vec2(0.0, 14.0), |ui| {
        sections(app, ui, filter, area);
    });
}

/// The rail's width, the space beside it, and the narrowest page with room
/// for it; a narrower one shows the areas as a row of buttons.
const RAIL: f32 = 268.0;
const RAIL_HEIGHT: f32 = 466.0;
const RAIL_GAP: f32 = 28.0;
const RAIL_MIN_PAGE: f32 = RAIL + 480.0;

/// A part of the settings, opened on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Area {
    Account,
    Playback,
    /// Opens its own page.
    Tune,
    Equalizer,
    Appearance,
    Proxy,
    Storage,
    About,
}

impl Area {
    const ALL: [Self; 8] = [
        Self::Account,
        Self::Playback,
        Self::Tune,
        Self::Equalizer,
        Self::Appearance,
        Self::Proxy,
        Self::Storage,
        Self::About,
    ];

    /// What opens first. Tests read every setting, so they start with all.
    #[allow(clippy::unnecessary_wraps, reason = "a test's answer is `None`")]
    fn first() -> Option<Self> {
        #[cfg(test)]
        return None;
        #[cfg(not(test))]
        Some(Self::Account)
    }

    fn icon(self) -> Icon {
        match self {
            Self::Account => Icon::User,
            Self::Playback => Icon::Headphones,
            Self::Tune => Icon::Sliders,
            Self::Equalizer => Icon::AudioLines,
            Self::Appearance => Icon::Appearance,
            Self::Proxy => Icon::Globe,
            Self::Storage => Icon::Storage,
            Self::About => Icon::Info,
        }
    }

    fn label(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Account => gettext(locale, "Account"),
            Self::Playback => gettext(locale, "Playback"),
            Self::Tune => super::tune::TITLE.into(),
            Self::Equalizer => gettext(locale, "Equalizer"),
            Self::Appearance => gettext(locale, "Appearance"),
            Self::Proxy => gettext(locale, "Proxy"),
            Self::Storage => gettext(locale, "Storage"),
            Self::About => gettext(locale, "About"),
        }
    }
}

/// The areas one below the other, a pane gliding to the open one. Returns
/// the one picked.
fn areas(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    open: Option<Area>,
    filter: &str,
) -> Option<Area> {
    let open = open.filter(|_| filter.trim().is_empty());
    let below = ui.painter().add(egui::Shape::Noop);
    let mut place = None;
    let mut picked = None;
    ui.spacing_mut().item_spacing.y = 3.0;
    for area in Area::ALL {
        let on = open == Some(area);
        let label = area.label(locale);
        let (rect, response) = ui.allocate_exact_size(vec2(RAIL, 38.0), egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, &*label)
        });
        let hover = ui
            .ctx()
            .animate_bool(response.id.with("area-hover"), response.hovered());
        if hover > 0.0 && !on {
            ui.painter().rect_filled(
                rect,
                crate::look::CORNER,
                palette.surface.gamma_multiply(hover),
            );
        }
        let color = if on {
            palette.text
        } else {
            palette.secondary.lerp_to_gamma(palette.text, hover)
        };
        let icon = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 24.0, rect.center().y),
            Vec2::splat(18.0),
        );
        theme::paint_icon(ui, area.icon(), icon, 18.0, color);
        ui.painter().text(
            egui::pos2(rect.left() + 46.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            &label,
            theme::medium(14.0),
            color,
        );
        theme::focus_ring(ui, &response);
        if on {
            place = Some(rect);
        }
        if response.clicked() {
            picked = Some(area);
        }
    }
    if let Some(rect) = place {
        // Measured from the rail's top, so scrolling does not set it moving.
        let top = ui.min_rect().top();
        let id = egui::Id::unique("settings-area-pane");
        let offset = crate::motion::glide(ui.ctx(), id, rect.top() - top, 0.28);
        let pane = egui::Rect::from_min_size(egui::pos2(rect.left(), top + offset), rect.size());
        ui.painter().set(
            below,
            egui::Shape::rect_filled(pane, crate::look::CORNER, palette.surface_hover),
        );
    }
    picked
}

/// The settings themselves: those of `area`, or every one that matches.
/// Only list preferences whose reset is safe while a track is playing.
/// This allowlist deliberately excludes accounts, paths and library data.
fn changed_preferences(app: &mut App, ui: &mut egui::Ui, playback_dirty: &mut bool) -> bool {
    let de = app.locale == crate::i18n::Locale::German;
    let defaults = crate::settings::Settings::default();
    let mut any = false;
    let mut dirty = false;
    macro_rules! group{
        ($area:ident,$restart:expr,$($key:ident=>$name:literal),+)=>{{
            let mut rows=Vec::new();
            $(if app.settings.$key!=defaults.$key{
                let state=match (de,app.settings.$key){(true,true)=>"An",(true,false)=>"Aus",(false,true)=>"On",(false,false)=>"Off"};
                rows.push(format!("{} · {state}",gettext(app.locale,$name)));
            })+
            if !rows.is_empty(){
                any=true;
                ui.push_id(stringify!($area),|ui|{
                    ui.strong(Area::$area.label(app.locale).as_ref());
                    for line in rows{ui.label(line);}
                    if theme::tab_button(ui,None,if de{"Angezeigte Werte zurücksetzen"}else{"Reset listed settings"},false).clicked(){
                        $(app.settings.$key=defaults.$key;)+
                        dirty=true;
                        *playback_dirty|=$restart;
                    }
                });
            }
        }};
    }
    group!(Playback,true,normalisation=>"Normalize volume",autoplay=>"Autoplay",gapless=>"Gapless playback",sleep_fade=>"Fade out",keep_playing_in_background=>"Keep playing in the background");
    group!(Appearance,false,accent_from_art=>"Colour from album art",reduced_motion=>"Reduce motion",lyrics_visualizer=>"Visualizer",sidebar_compact=>"Compact sidebar",tracklist_compact=>"Compact track list",middle_click_autoscroll=>"Middle-click scrolling",show_shortcut_hints=>"Show keyboard shortcuts");
    group!(About,false,check_for_updates=>"Check for updates");
    if !any {
        ui.label(if de {
            "Alle aufgeführten Optionen haben ihre Standardwerte."
        } else {
            "Listed options use their defaults."
        });
    }
    dirty
}

fn sections(app: &mut App, ui: &mut egui::Ui, filter: &str, area: Option<Area>) {
    let palette = app.palette;
    let locale = app.locale;
    let needle = filter.trim().to_lowercase();
    let within = |wanted: Area| area.is_none_or(|area| area == wanted);
    let dirty_id = egui::Id::unique(PLAYBACK_DIRTY_ID);
    let mut playback_dirty = ui
        .data(|data| data.get_temp::<bool>(dirty_id))
        .unwrap_or(false);
    let proxy_dirty_id = egui::Id::unique(PROXY_DIRTY_ID);
    let mut proxy_dirty = ui
        .data(|data| data.get_temp::<bool>(proxy_dirty_id))
        .unwrap_or(false);
    let mut changed = false;
    let mut any_visible = false;
    let de = locale == crate::i18n::Locale::German;
    let changes = if de {
        "Geänderte Einstellungen"
    } else {
        "Changed settings"
    };
    let keys = if de {
        "Tastenkürzel"
    } else {
        "Keyboard shortcuts"
    };
    let soloist = gettext(locale, "Spotify Soloist");
    let soloist_rows = super::soloist::rows(app);
    let soloist_keywords = row_matches(
        &needle,
        &soloist,
        &gettext(locale, "Playback lossless setup key download updates"),
    );
    let soloist_visible = within(Area::Playback)
        && (soloist_keywords || section_matches(&needle, &soloist, &soloist_rows));

    let open_folder = gettext(locale, "Open folder");

    let wanted = app
        .settings
        .web_client_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let in_use = wanted
        .as_deref()
        .is_some_and(|wanted| app.web_app.as_deref() == Some(wanted));
    let account = gettext(locale, "Account");
    let sign_out = gettext(locale, "Sign out");
    let account_rows = [
        RowText::new(
            gettext(locale, "Spotify registration"),
            if app.shared_grant && !in_use {
                gettext(
                    locale,
                    "You're still on the shared sign-in Rustifly used before, which Spotify can stop accepting at any time. Register Rustifly to keep listening.",
                )
            } else {
                gettext(
                    locale,
                    "Rustifly connects with the Client ID you registered with Spotify.",
                )
            },
        )
        .live(app.shared_grant && !in_use),
        RowText::new(
            gettext(locale, "Register Rustifly"),
            gettext(
                locale,
                "It takes about two minutes in Spotify's developer dashboard.",
            ),
        )
        .when(!in_use),
        RowText::new(
            gettext(locale, "Rustifly registered"),
            if app.shared_grant {
                gettext(
                    locale,
                    "Supported requests use your Client ID. Other requests use the shared sign-in.",
                )
            } else {
                gettext(
                    locale,
                    "Rustifly uses your Client ID for Spotify's Web API.",
                )
            },
        )
        .when(in_use),
        RowText::new(
            gettext(locale, "Authorize your Client ID"),
            gettext(
                locale,
                "Spotify opens in your browser to verify the account.",
            ),
        )
        .when(!in_use && wanted.is_some()),
        RowText::new(sign_out.clone(), account.clone()),
    ];
    if within(Area::Account) && section_matches(&needle, &account, &account_rows) {
        any_visible = true;
        section(ui, &palette, &account, |ui| {
            if row_matches(&needle, &format!("{sign_out} {account}"), "") {
                group(ui, &palette, "", |ui| {
                    part(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 18.0;
                            let avatar = app.user.as_ref().and_then(|user| {
                                pick_image(&user.images, app.art_px(72.0)).map(str::to_string)
                            });
                            widgets::cover(ui, &palette, avatar.as_deref(), 72.0, 36.0, Icon::User);
                            ui.vertical(|ui| {
                                ui.add_space(6.0);
                                let name = app
                                    .user
                                    .as_ref()
                                    .map(|user| user.name().to_string())
                                    .unwrap_or_default();
                                theme::text(ui, name, theme::bold(20.0), palette.text);
                                let product = app
                                    .user
                                    .as_ref()
                                    .and_then(|user| user.product.clone())
                                    .map(|product| match product.as_str() {
                                        "premium" => "Spotify Premium".to_string(),
                                        "free" | "open" => gettext(
                                            locale,
                                            "Spotify Free, local playback needs Premium",
                                        )
                                        .into_owned(),
                                        other => other.to_string(),
                                    })
                                    .unwrap_or_default();
                                theme::text(ui, product, theme::regular(13.0), palette.secondary);
                                if let Some(username) =
                                    app.local.connected.then(|| app.local.username.clone())
                                    && !username.is_empty()
                                {
                                    theme::text(
                                        ui,
                                        // Translators: {username} is the Spotify account's user name.
                                        gettext(locale, "Connected as {username}")
                                            .replace("{username}", &username),
                                        theme::regular(12.0),
                                        palette.dim,
                                    );
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::pill_button(ui, &palette, &sign_out, false).clicked() {
                                    app.actions.push(Action::SignOut);
                                }
                            });
                        });
                    })
                });
            }
            let rows = [
                &account_rows[0],
                &account_rows[1],
                &account_rows[2],
                &account_rows[3],
            ];
            let title = say(locale, "Verbindung zu Spotify", "Connection to Spotify");
            matching_group(ui, &palette, title, &needle, &account, &rows, |ui| {
                // What is typed stays a draft while it is empty: clearing the
                // field must not forget the app the session signs in with.
                let draft_id = egui::Id::unique("personal-web-client-id-draft");
                let mut client_id = ui
                    .data(|data| data.get_temp::<String>(draft_id))
                    .unwrap_or_else(|| app.settings.web_client_id.clone().unwrap_or_default());
                filtered_row(ui, &palette, &needle, &account, &account_rows[0], |ui| {
                    let response = field(&palette)
                        .show(ui, |ui| {
                            widgets::text_edit(
                                ui,
                                app.locale,
                                egui::TextEdit::singleline(&mut client_id)
                                    .id(egui::Id::unique("personal-web-client-id"))
                                    .hint_text(
                                        egui::RichText::new(gettext(locale, "Client ID"))
                                            .color(palette.dim),
                                    )
                                    .font(theme::regular(13.0))
                                    .frame(egui::Frame::NONE)
                                    .desired_width(200.0),
                            )
                        })
                        .inner;
                    if ui
                        .data_mut(|data| {
                            data.remove_temp::<bool>(egui::Id::unique(PERSONAL_APP_FOCUS_ID))
                        })
                        .unwrap_or(false)
                    {
                        response.scroll_to_me(Some(Align::Center));
                        response.request_focus();
                    }
                    if response.changed() {
                        let trimmed = client_id.trim().to_string();
                        if trimmed.is_empty() {
                            ui.data_mut(|data| data.insert_temp(draft_id, client_id.clone()));
                        } else {
                            ui.data_mut(|data| data.remove_temp::<String>(draft_id));
                            app.settings.web_client_id = Some(trimmed);
                            changed = true;
                        }
                    }
                });
                filtered_row(ui, &palette, &needle, &account, &account_rows[1], |ui| {
                    if theme::pill_button(ui, &palette, &gettext(locale, "Setup guide"), false)
                        .clicked()
                    {
                        app.actions
                            .push(Action::OpenGuide(crate::opener::Guide::Registration));
                    }
                });
                if in_use {
                    filtered_note(ui, &palette, &needle, &account, &account_rows[2]);
                } else if wanted.is_some() {
                    filtered_row(ui, &palette, &needle, &account, &account_rows[3], |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Authorize"), true)
                            .clicked()
                        {
                            app.actions.push(Action::ConfigurePersonalWebApp);
                        }
                    });
                }
            });
        });
    }

    let (status, detail, action) = match &app.local_playback {
        crate::backend::LocalPlayback::Ready { .. } => (
            pgettext(locale, "playback status", "Ready"),
            gettext(locale, "This computer is a Spotify Connect device."),
            None,
        ),
        crate::backend::LocalPlayback::Authorizing => (
            pgettext(locale, "playback status", "Setting up"),
            gettext(locale, "Finish authorizing in your browser."),
            None,
        ),
        crate::backend::LocalPlayback::Connecting => (
            pgettext(locale, "playback status", "Connecting"),
            gettext(locale, "Connecting to Spotify…"),
            None,
        ),
        crate::backend::LocalPlayback::WaitingForNetwork => (
            pgettext(locale, "playback status", "Waiting for network"),
            gettext(
                locale,
                "Waiting for network connectivity to resume playback.",
            ),
            None,
        ),
        crate::backend::LocalPlayback::Failed(message) => (
            pgettext(locale, "playback status", "Unavailable"),
            message.clone().into(),
            Some(gettext(locale, "Try again")),
        ),
        crate::backend::LocalPlayback::Unavailable => (
            pgettext(locale, "playback status", "Not set up"),
            gettext(
                locale,
                "Requires Spotify Premium and a one-time browser sign-in.",
            ),
            Some(gettext(locale, "Enable playback here")),
        ),
    };
    let built_in = !app.settings.soloist_enabled;
    let audio_processing = app.audio_processing_available();
    let playback = if built_in {
        gettext(locale, "Playback on this computer")
    } else {
        gettext(locale, "Application")
    };
    let normalize_volume = gettext(locale, "Normalize volume");
    let autoplay = gettext(locale, "Autoplay");
    let allow_explicit = gettext(locale, "Allow explicit content");
    let gapless = gettext(locale, "Gapless playback");
    let keep_playing = gettext(locale, "Keep music playing when the window closes");
    let audio_cache = gettext(locale, "Audio cache");
    let apply_playback = gettext(locale, "Apply and restart playback");
    let apply_playback_note = gettext(locale, "Restart local playback to apply these settings.");
    let show_in_dock = gettext(locale, "Show in Dock");
    let start_with_computer = gettext(locale, "Start with your computer");
    let start_choice = app.start_with_computer();
    let start_detail = start_with_computer_detail(
        locale,
        app.autostart,
        start_choice,
        app.settings.keep_playing_in_background,
    );
    let start_available = app
        .autostart
        .is_some_and(|state| state != fastframe_autostart::State::Unsupported);
    let mut playback_rows = [
        RowText::new(
            // Translators: {status} is a playback state such as Ready or Not set up.
            gettext(locale, "Status: {status}").replace("{status}", &status),
            detail,
        )
        .live(!app.local_ready),
        RowText::new(
            gettext(locale, "Device name"),
            gettext(locale, "How this computer appears in Spotify Connect."),
        ),
        RowText::new(
            gettext(locale, "Audio quality"),
            gettext(locale, "Higher bitrates use more data and cache space."),
        ),
        RowText::new(
            normalize_volume.clone(),
            gettext(locale, "Keep loud and quiet tracks at a similar level."),
        ),
        RowText::new(
            autoplay.clone(),
            gettext(locale, "Keep playing similar songs when your music ends."),
        ),
        RowText::new(
            gapless.clone(),
            gettext(locale, "Play tracks without silence between them."),
        ),
        RowText::new(
            keep_playing.clone(),
            super::keys::platform_shortcut(
                &gettext(
                    locale,
                    "Rustifly hides to the system tray. Quit from the tray menu or with Ctrl+Q.",
                ),
                // macOS has a menu bar where the others have a tray (#1006).
                &gettext(
                    locale,
                    "Rustifly hides to the menu bar. Quit from its menu-bar icon or with Cmd+Q.",
                ),
            )
            .to_owned(),
        ),
        RowText::new(
            gettext(locale, "Output buffer"),
            gettext(
                locale,
                "More buffering can prevent clicks on busy computers. Less buffering makes controls respond sooner.",
            ),
        )
        .when(cfg!(windows)),
        RowText::new(
            audio_cache.clone(),
            gettext(locale, "Save downloaded audio for later playback."),
        ),
        RowText::new(apply_playback.clone(), apply_playback_note.clone())
            .when(playback_dirty)
            .live(true),
        RowText::new(gettext(locale, "Playback settings applied"), "").when(!playback_dirty),
        RowText::new(
            allow_explicit.clone(),
            gettext(locale, "When off, songs marked explicit are skipped."),
        ),
        RowText::new(gettext(locale, "Local files"), local_files_detail(app))
            .live(app.settings.local_files_folder().is_some()),
        RowText::new(
            show_in_dock.clone(),
            gettext(
                locale,
                "When off, Rustifly lives in the menu bar and leaves Cmd+Tab. Open it from its menu-bar icon.",
            ),
        )
        .when(cfg!(target_os = "macos")),
        // The macOS menu bar already draws its icon black or white to match.
        RowText::new(
            gettext(locale, "Tray icon"),
            gettext(locale, "White or black can match your panel or taskbar."),
        )
        .when(!cfg!(target_os = "macos")),
        RowText::new(start_with_computer.clone(), start_detail)
            .when(start_available)
            .live(
                matches!(
                    app.autostart,
                    Some(fastframe_autostart::State::NeedsApproval(_))
                ) && start_choice.is_some()
                    || start_choice == Some(fastframe_autostart::Start::Hidden)
                        && !app.settings.keep_playing_in_background,
            ),
        RowText::new(gettext(locale,"Fade out before sleep"),"").when(built_in),
    ];
    for index in [0, 1, 2, 3, 4, 5, 7, 8, 9, 10, 12] {
        playback_rows[index].available &= built_in;
    }
    if soloist_visible
        || within(Area::Playback) && section_matches(&needle, &playback, &playback_rows)
    {
        any_visible = true;
        let heading = Area::Playback.label(locale);
        section(ui, &palette, &heading, |ui| {
            if soloist_visible {
                let rows_needle = if soloist_keywords {
                    ""
                } else {
                    needle.as_str()
                };
                group(ui, &palette, &soloist, |ui| {
                    super::soloist::settings(app, ui, rows_needle, &soloist, &soloist_rows);
                });
            }
            let title = &*gettext(locale, "Playback on this computer");
            let rows = [&playback_rows[0], &playback_rows[1]];
            matching_group(ui, &palette, title, &needle, &playback, &rows, |ui| {
                filtered_row(ui, &palette, &needle, &playback, &playback_rows[0], |ui| {
                    if let Some(label) = action {
                        if theme::pill_button(ui, &palette, &label, true).clicked() {
                            app.actions.push(Action::EnablePlayback);
                        }
                    } else if app.local_ready
                        && theme::soft_button(
                            ui,
                            &palette,
                            Some(Icon::Refresh),
                            &gettext(locale, "Reconnect"),
                            false,
                        )
                        .clicked()
                    {
                        app.actions.push(Action::RestartEngine);
                    }
                });
                filtered_row(ui, &palette, &needle, &playback, &playback_rows[1], |ui| {
                    let response = field(&palette)
                        .show(ui, |ui| {
                            widgets::text_edit(
                                ui,
                                locale,
                                egui::TextEdit::singleline(&mut app.settings.device_name)
                                    .font(theme::regular(14.0))
                                    .frame(egui::Frame::NONE)
                                    .desired_width(200.0),
                            )
                        })
                        .inner;
                    if response.changed() {
                        changed = true;
                        playback_dirty = true;
                    }
                });
            });
            let title = say(locale, "Klang", "Sound");
            let rows = [
                &playback_rows[2],
                &playback_rows[3],
                &playback_rows[5],
                &playback_rows[7],
            ];
            matching_group(ui, &palette, title, &needle, &playback, &rows, |ui| {
                let choices = [
                    (96u16, gettext(locale, "Normal · 96 kbps")),
                    (160, gettext(locale, "High · 160 kbps")),
                    (320, gettext(locale, "Very high · 320 kbps")),
                ];
                let row = &playback_rows[2];
                filtered_choice(ui, &palette, &needle, &playback, row, |ui| {
                    let steps = |kbps| match kbps {
                        96 => 14,
                        160 => 30,
                        _ => 90,
                    };
                    let current = app.settings.bitrate;
                    if let Some(kbps) = quality_choice(ui, &palette, &choices, current, steps) {
                        app.settings.bitrate = kbps;
                        changed = true;
                        playback_dirty = true;
                    }
                });
                filtered_row(ui, &palette, &needle, &playback, &playback_rows[3], |ui| {
                    if widgets::switch(
                        ui,
                        &palette,
                        &normalize_volume,
                        &mut app.settings.normalisation,
                    )
                    .changed()
                    {
                        changed = true;
                        playback_dirty = true;
                    }
                });
                filtered_row(ui, &palette, &needle, &playback, &playback_rows[5], |ui| {
                    if widgets::switch(ui, &palette, &gapless, &mut app.settings.gapless).changed()
                    {
                        changed = true;
                        playback_dirty = true;
                    }
                });
                #[cfg(windows)]
                {
                    let choices = [50u32, 100, 200].map(|ms| (ms, format!("{ms} ms").into()));
                    let width = segments_width(ui, &choices);
                    filtered_row_sized(
                        ui,
                        &palette,
                        &needle,
                        &playback,
                        &playback_rows[7],
                        width,
                        |ui| {
                            let current = app.settings.audio_buffer_ms;
                            if let Some(ms) = segments(ui, &palette, "buffer", &choices, current) {
                                app.settings.audio_buffer_ms = ms;
                                changed = true;
                                playback_dirty = true;
                            }
                        },
                    );
                }
            });
            let title = say(locale, "Abspielen", "Playing");
            let rows = [&playback_rows[4], &playback_rows[11], &playback_rows[16]];
            matching_group(ui, &palette, title, &needle, &playback, &rows, |ui| {
                filtered_row(ui, &palette, &needle, &playback, &playback_rows[4], |ui| {
                    if widgets::switch(ui, &palette, &autoplay, &mut app.settings.autoplay)
                        .changed()
                    {
                        changed = true;
                        playback_dirty = true;
                    }
                });
                filtered_row(ui, &palette, &needle, &playback, &playback_rows[11], |ui| {
                    changed |= widgets::switch(
                        ui,
                        &palette,
                        &allow_explicit,
                        &mut app.settings.allow_explicit,
                    )
                    .changed();
                });
                filtered_row(ui, &palette, &needle, &playback, &playback_rows[16], |ui| {
                    changed |= widgets::switch(
                        ui,
                        &palette,
                        &playback_rows[16].title,
                        &mut app.settings.sleep_fade,
                    )
                    .changed();
                });
            });
            let title = say(locale, "Dateien und Speicher", "Files and storage");
            let rows = [&playback_rows[12], &playback_rows[8]];
            matching_group(ui, &palette, title, &needle, &playback, &rows, |ui| {
                let multiple = !app.settings.more_music_folders.is_empty();
                let choose_folder = if app.settings.local_files_folder().is_some() {
                    std::borrow::Cow::Borrowed(if locale == crate::i18n::Locale::German {
                        "Ordner hinzufügen"
                    } else {
                        "Add folder"
                    })
                } else {
                    gettext(locale, "Choose folder")
                };
                let remove_folder = gettext(locale, "Remove");
                let has_folder = app.settings.local_files_folder().is_some();
                // Pill buttons are a little wider than soft ones; the open
                // button carries an icon. Narrow windows put them under the text.
                let pill_width = |label: &str| theme::soft_button_width(ui, label) + 16.0;
                let folder_controls_width = pill_width(&choose_folder)
                    + if has_folder {
                        pill_width(&remove_folder)
                            + theme::soft_button_width(ui, &open_folder)
                            + 22.0
                            + 12.0
                    } else {
                        0.0
                    };
                filtered_row_sized(
                    ui,
                    &palette,
                    &needle,
                    &playback,
                    &playback_rows[12],
                    folder_controls_width,
                    |ui| {
                        // The control area lays out right-to-left: add the rightmost item first.
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if has_folder {
                            if !multiple
                                && theme::pill_button(ui, &palette, &remove_folder, false).clicked()
                            {
                                app.actions.push(Action::ForgetLocalFilesFolder);
                            }
                            if theme::soft_button(
                                ui,
                                &palette,
                                Some(Icon::ExternalLink),
                                &open_folder,
                                false,
                            )
                            .clicked()
                            {
                                app.actions.push(Action::OpenLocalFilesFolder);
                            }
                        }
                        if theme::pill_button(ui, &palette, &choose_folder, false).clicked() {
                            app.actions.push(Action::ChooseLocalFilesFolder);
                        }
                    },
                );
                if has_folder && needle.is_empty() {
                    part(ui, |ui| music_check::show(app, ui));
                }
                if multiple && needle.is_empty() {
                    part(ui, |ui| {
                        for root in app.settings.music_folders() {
                            ui.horizontal_wrapped(|ui| {
                                if theme::icon_button(
                                    ui,
                                    Icon::Minus,
                                    16.,
                                    palette.secondary,
                                    palette.text,
                                    &remove_folder,
                                )
                                .clicked()
                                {
                                    app.actions.push(Action::RemoveMusicFolder(root.clone()));
                                }
                                ui.label(root.display().to_string());
                            });
                        }
                    });
                }
                let sizes: [(u64, std::borrow::Cow<'_, str>); 3] = [
                    (512, "512 MB".into()),
                    (1024, "1 GB".into()),
                    (4096, "4 GB".into()),
                ];
                let width = segments_width(ui, &sizes) + 60.0;
                filtered_row_sized(
                    ui,
                    &palette,
                    &needle,
                    &playback,
                    &playback_rows[8],
                    width,
                    |ui| {
                        // The control area lays out right-to-left: add the rightmost item first.
                        ui.spacing_mut().item_spacing.x = 12.0;
                        // As tall as the sizes beside it from the start, so
                        // the switch stands on their middle.
                        ui.set_min_height(36.0);
                        if widgets::switch(
                            ui,
                            &palette,
                            &audio_cache,
                            &mut app.settings.audio_cache,
                        )
                        .changed()
                        {
                            changed = true;
                            playback_dirty = true;
                        }
                        if app.settings.audio_cache {
                            let current = app.settings.audio_cache_mb;
                            if let Some(mb) = segments(ui, &palette, "cache", &sizes, current) {
                                app.settings.audio_cache_mb = mb;
                                changed = true;
                                playback_dirty = true;
                            }
                        }
                    },
                );
            });
            if built_in && playback_dirty {
                group(
                    ui,
                    &palette,
                    say(locale, "Noch nicht übernommen", "Not applied yet"),
                    |ui| {
                        filtered_row(ui, &palette, "", &playback, &playback_rows[9], |ui| {
                            if theme::pill_button(ui, &palette, &apply_playback, true).clicked() {
                                app.actions.push(Action::RestartEngine);
                                playback_dirty = false;
                            }
                        });
                    },
                );
            } else if built_in
                && !needle.is_empty()
                && playback_rows[10].matches(&needle, &playback)
            {
                // Only an answer to a search: nothing waits to be applied.
                theme::subtle(ui, &palette, &gettext(locale, "Playback settings applied."));
                ui.add_space(20.0);
            }
            let title = &*gettext(locale, "Application");
            let rows = [
                &playback_rows[6],
                &playback_rows[13],
                &playback_rows[14],
                &playback_rows[15],
            ];
            matching_group(ui, &palette, title, &needle, &playback, &rows, |ui| {
                filtered_row(ui, &palette, &needle, &playback, &playback_rows[6], |ui| {
                    if widgets::switch(
                        ui,
                        &palette,
                        &keep_playing,
                        &mut app.settings.keep_playing_in_background,
                    )
                    .changed()
                    {
                        changed = true;
                    }
                });
                // Applied by the app's next pass (App::sync_dock_icon).
                #[cfg(target_os = "macos")]
                filtered_row(ui, &palette, &needle, &playback, &playback_rows[13], |ui| {
                    if widgets::switch(
                        ui,
                        &palette,
                        &show_in_dock,
                        &mut app.settings.mac_show_in_dock,
                    )
                    .changed()
                    {
                        changed = true;
                    }
                });
                {
                    use crate::settings::TrayIcon;
                    let choices = [
                        (TrayIcon::Colour, pgettext(locale, "tray icon", "Colour")),
                        (TrayIcon::White, pgettext(locale, "tray icon", "White")),
                        (TrayIcon::Black, pgettext(locale, "tray icon", "Black")),
                    ];
                    let width = segments_width(ui, &choices);
                    filtered_row_sized(
                        ui,
                        &palette,
                        &needle,
                        &playback,
                        &playback_rows[14],
                        width,
                        |ui| {
                            if let Some(icon) =
                                segments(ui, &palette, "tray", &choices, app.settings.tray_icon)
                            {
                                app.settings.tray_icon = icon;
                                changed = true;
                            }
                        },
                    );
                }
                if start_available {
                    start_with_computer_row(
                        app,
                        ui,
                        &palette,
                        &needle,
                        &playback,
                        &playback_rows[15],
                        start_choice,
                    );
                }
            });
        });
    }

    let appearance = gettext(locale, "Appearance");
    let theme_title = gettext(locale, "Theme");
    let theme_guide = gettext(locale, "How to make a theme");
    let themes_folder = gettext(locale, "Open themes folder");
    let accent_from_art = gettext(locale, "Colour from album art");
    let sidebar_compact = gettext(locale, "Compact library sidebar");
    let tracklist_compact = gettext(locale, "Compact track list");
    let middle_click = gettext(locale, "Middle-click autoscroll");
    let custom_titlebar = gettext(locale, "Custom title bar");
    let show_custom_titlebar = cfg!(target_os = "linux") || app.windows_controls_visible();
    // Follow system's own light and dark palettes. Omarchy's palette already
    // follows the desktop, so they are offered only without it.
    let show_pair = app.settings.custom_theme.is_none()
        && app.settings.theme == ThemeChoice::System
        && !app.custom_themes.follows_omarchy();
    let pair_row = |base: fastframe_theme::Base| {
        let (title, usage) = match base {
            fastframe_theme::Base::Light => (
                gettext(locale, "Light mode theme"),
                gettext(
                    locale,
                    "Used while your computer is in light mode. Only light themes are listed.",
                ),
            ),
            fastframe_theme::Base::Dark => (
                gettext(locale, "Dark mode theme"),
                gettext(
                    locale,
                    "Used while your computer is in dark mode. Only dark themes are listed.",
                ),
            ),
        };
        let detail = theme::pair_detail(&app.custom_themes, locale, &app.settings.theme_pair, base);
        let live = !detail.is_empty();
        RowText::new(title, if live { detail } else { usage })
            .when(show_pair)
            .live(live)
    };
    let appearance_rows = [
        RowText::new(theme_title.clone(), {
            let detail = theme::catalog_detail(
                &app.custom_themes,
                locale,
                app.settings.custom_theme.as_deref(),
            );
            if !detail.is_empty() {
                detail
            } else if app.custom_themes.follows_omarchy() {
                gettext(locale, "Follow system uses your Omarchy colours.")
            } else {
                gettext(
                    locale,
                    "Follow system uses your desktop's light or dark appearance.",
                )
            }
        })
        .live(
            !theme::catalog_detail(
                &app.custom_themes,
                locale,
                app.settings.custom_theme.as_deref(),
            )
            .is_empty(),
        ),
        RowText::new(
            gettext(locale, "Language"),
            gettext(
                locale,
                "Automatic follows your Spotify account's language, or else your computer's. Untranslated text stays in English.",
            ),
        ),
        RowText::new(
            accent_from_art.clone(),
            gettext(
                locale,
                "Use the current cover's colour on pages and the player bar.",
            ),
        ),
        RowText::new(
            sidebar_compact.clone(),
            gettext(locale, "Show names without covers in the sidebar."),
        ),
        RowText::new(
            tracklist_compact.clone(),
            gettext(locale, "Show each track on one line without a cover."),
        ),
        RowText::new(
            gettext(locale, "Interface zoom"),
            super::keys::platform_shortcut(
                &gettext(
                    locale,
                    "Ctrl+Plus and Ctrl+Minus work anywhere; Ctrl+0 resets.",
                ),
                &gettext(
                    locale,
                    "Cmd+Plus and Cmd+Minus work anywhere; Cmd+0 resets.",
                ),
            )
            .to_owned(),
        ),
        RowText::new(
            middle_click.clone(),
            gettext(
                locale,
                "Middle-click a list, then move the pointer to scroll it. Off by default, because a middle click usually pastes on Linux.",
            ),
        )
        .when(cfg!(target_os = "linux")),
        RowText::new(
            custom_titlebar.clone(),
            gettext(
                locale,
                "Draw Rustifly's own title bar and window buttons instead of the desktop's.",
            ),
        )
        .when(show_custom_titlebar),
        pair_row(fastframe_theme::Base::Light),
        pair_row(fastframe_theme::Base::Dark),
        RowText::new(
            // Translators: the look of the whole window, chosen from pictures.
            gettext(locale, "Look"),
            gettext(locale, "Colours, glass and shapes of the whole window."),
        ),
        RowText::new(gettext(locale,"Reduce motion"),""),
        RowText::new(gettext(locale,"Full-screen visualizer"),""),
    ];
    if within(Area::Appearance) && section_matches(&needle, &appearance, &appearance_rows) {
        any_visible = true;
        section(ui, &palette, &appearance, |ui| {
            let look = &appearance_rows[10];
            if look.matches(&needle, &appearance) {
                group(ui, &palette, &look.title, |ui| {
                    part(ui, |ui| {
                        if !needle.is_empty() {
                            theme::subtle(ui, &palette, &look.description);
                            ui.add_space(6.0);
                        }
                        super::looks::show(app, ui);
                    });
                });
                group(ui, &palette, say(locale, "Startseite", "Home page"), |ui| {
                    part(ui, |ui| {
                        if home_choice(app, ui) {
                            app.note_session_change();
                        }
                    });
                });
            }
            let title = say(locale, "Farben", "Colours");
            let rows = [
                &appearance_rows[0],
                &appearance_rows[8],
                &appearance_rows[9],
                &appearance_rows[2],
            ];
            matching_group(ui, &palette, title, &needle, &appearance, &rows, |ui| {
                // Wide enough for the theme's two buttons side by side.
                let theme_buttons_width = theme::soft_button_width(ui, &theme_guide)
                    + theme::soft_button_width(ui, &themes_folder)
                    + 6.0;
                filtered_row_sized(
                    ui,
                    &palette,
                    &needle,
                    &appearance,
                    &appearance_rows[0],
                    theme_buttons_width,
                    |ui| {
                        ui.with_layout(Layout::top_down(Align::Max), |ui| {
                            // The setting row lays its control out with no
                            // vertical spacing, so the buttons would touch the
                            // menu above them: keep them as far below it as
                            // they are apart.
                            let gap = 6.0;
                            ui.spacing_mut().item_spacing.y = gap;
                            let selected = app
                                .settings
                                .custom_theme
                                .as_deref()
                                .map(|filename| fastframe_theme::display_name(filename).into())
                                .unwrap_or_else(|| app.settings.theme.label(locale));
                            let response = egui::ComboBox::from_id_salt("appearance_theme")
                                .selected_text(selected.as_ref())
                                .width(200.0_f32.min(ui.available_width()))
                                .popup_style(crate::theme::dropdown())
                                .show_ui(ui, |ui| {
                                    for choice in ThemeChoice::ALL {
                                        if crate::theme::choice(
                                            ui,
                                            app.settings.custom_theme.is_none()
                                                && app.settings.theme == choice,
                                            choice.label(locale).as_ref(),
                                        )
                                        .clicked()
                                        {
                                            app.actions.push(Action::SetTheme(choice));
                                        }
                                    }
                                    if app.custom_themes.picker_themes().next().is_some() {
                                        ui.separator();
                                    }
                                    for theme in app.custom_themes.picker_themes() {
                                        if crate::theme::choice(
                                            ui,
                                            app.settings.custom_theme.as_deref()
                                                == Some(theme.filename.as_str()),
                                            fastframe_theme::display_name(&theme.filename),
                                        )
                                        .clicked()
                                        {
                                            app.actions.push(Action::SetCustomTheme(
                                                theme.filename.clone(),
                                            ));
                                        }
                                    }
                                });
                            response.response.widget_info(|| {
                                let mut info = egui::WidgetInfo::labeled(
                                    egui::Role::ComboBox,
                                    ui.is_enabled(),
                                    theme_title.as_ref(),
                                );
                                info.current_text_value = Some(selected.to_string());
                                info
                            });
                            // The guide to writing a theme sits beside the folder
                            // it goes in, and above it when both do not fit.
                            let (guide, folder) = (&theme_guide, &themes_folder);
                            let mut buttons = |ui: &mut egui::Ui| {
                                if theme::soft_button(ui, &palette, Some(Icon::Globe), guide, false)
                                    .clicked()
                                {
                                    app.actions
                                        .push(Action::OpenGuide(crate::opener::Guide::Themes));
                                }
                                if theme::soft_button(
                                    ui,
                                    &palette,
                                    Some(Icon::ExternalLink),
                                    folder,
                                    false,
                                )
                                .clicked()
                                {
                                    app.actions.push(Action::OpenThemesFolder);
                                }
                            };
                            let both = theme::soft_button_width(ui, guide)
                                + theme::soft_button_width(ui, folder)
                                + gap;
                            if ui.available_width() >= both {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    buttons(ui);
                                });
                            } else {
                                buttons(ui);
                            }
                        });
                    },
                );
                for (row, base) in [
                    (&appearance_rows[8], fastframe_theme::Base::Light),
                    (&appearance_rows[9], fastframe_theme::Base::Dark),
                ] {
                    filtered_row(ui, &palette, &needle, &appearance, row, |ui| {
                        pair_picker(app, ui, base, &row.title);
                    });
                }
                filtered_row(
                    ui,
                    &palette,
                    &needle,
                    &appearance,
                    &appearance_rows[2],
                    |ui| {
                        if widgets::switch(
                            ui,
                            &palette,
                            &accent_from_art,
                            &mut app.settings.accent_from_art,
                        )
                        .changed()
                        {
                            changed = true;
                        }
                    },
                );
            });
            let title = say(locale, "Sprache und Fenster", "Language and window");
            let rows = [
                &appearance_rows[1],
                &appearance_rows[5],
                &appearance_rows[7],
            ];
            matching_group(ui, &palette, title, &needle, &appearance, &rows, |ui| {
                filtered_row(
                    ui,
                    &palette,
                    &needle,
                    &appearance,
                    &appearance_rows[1],
                    |ui| language_picker(app, ui),
                );
                filtered_row(
                    ui,
                    &palette,
                    &needle,
                    &appearance,
                    &appearance_rows[5],
                    |ui| {
                        // The control area lays out right-to-left: add the rightmost item first.
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let mut zoom = app.settings.zoom;
                        if theme::soft_button(ui, &palette, None, "+", false).clicked() {
                            zoom = (zoom + 0.1).min(2.5);
                        }
                        let (place, _) =
                            ui.allocate_exact_size(vec2(48.0, 24.0), egui::Sense::hover());
                        ui.put(
                            place,
                            egui::Label::new(
                                egui::RichText::new(format!("{:.0}%", zoom * 100.0))
                                    .font(theme::medium(14.0))
                                    .color(palette.text),
                            ),
                        );
                        if theme::soft_button(ui, &palette, None, "-", false).clicked() {
                            zoom = (zoom - 0.1).max(0.5);
                        }
                        if (zoom - app.settings.zoom).abs() > 0.001 {
                            app.settings.zoom = zoom;
                            ui.ctx().set_zoom_factor(zoom);
                            app.mark_settings_dirty();
                        }
                    },
                );
                if show_custom_titlebar {
                    filtered_row(
                        ui,
                        &palette,
                        &needle,
                        &appearance,
                        &appearance_rows[7],
                        |ui| {
                            let mut custom = app.settings.custom_titlebar;
                            if widgets::switch(ui, &palette, &custom_titlebar, &mut custom)
                                .changed()
                            {
                                app.actions.push(Action::SetCustomTitlebar(custom));
                            }
                        },
                    );
                }
            });
            let title = say(locale, "Listen", "Lists");
            let rows = [
                &appearance_rows[3],
                &appearance_rows[4],
                &appearance_rows[6],
            ];
            matching_group(ui, &palette, title, &needle, &appearance, &rows, |ui| {
                filtered_row(
                    ui,
                    &palette,
                    &needle,
                    &appearance,
                    &appearance_rows[3],
                    |ui| {
                        if widgets::switch(
                            ui,
                            &palette,
                            &sidebar_compact,
                            &mut app.settings.sidebar_compact,
                        )
                        .changed()
                        {
                            changed = true;
                        }
                    },
                );
                filtered_row(
                    ui,
                    &palette,
                    &needle,
                    &appearance,
                    &appearance_rows[4],
                    |ui| {
                        if widgets::switch(
                            ui,
                            &palette,
                            &tracklist_compact,
                            &mut app.settings.tracklist_compact,
                        )
                        .changed()
                        {
                            changed = true;
                        }
                    },
                );
                if cfg!(target_os = "linux") {
                    filtered_row(
                        ui,
                        &palette,
                        &needle,
                        &appearance,
                        &appearance_rows[6],
                        |ui| {
                            if widgets::switch(
                                ui,
                                &palette,
                                &middle_click,
                                &mut app.settings.middle_click_autoscroll,
                            )
                            .changed()
                            {
                                changed = true;
                            }
                        },
                    );
                }
            });
            let title = say(locale, "Bewegung", "Motion");
            let rows = [&appearance_rows[11], &appearance_rows[12]];
            matching_group(ui, &palette, title, &needle, &appearance, &rows, |ui| {
                for (row, on) in [
                    (&appearance_rows[11], &mut app.settings.reduced_motion),
                    (&appearance_rows[12], &mut app.settings.lyrics_visualizer),
                ] {
                    filtered_row(ui, &palette, &needle, &appearance, row, |ui| {
                        changed |= widgets::switch(ui, &palette, &row.title, on).changed();
                    });
                }
            });
        });
    }

    let proxy = gettext(locale, "Proxy");
    let proxy_rows = [RowText::new(
        gettext(locale, "Mode, host, port, username and password"),
        gettext(
            locale,
            "Off, System, HTTP or SOCKS5 proxy for network requests.",
        ),
    )];
    if within(Area::Proxy) && section_matches(&needle, &proxy, &proxy_rows) {
        any_visible = true;
        ui.push_id("proxy-settings", |ui| {
            section(ui, &palette, &proxy, |ui| {
                group(ui, &palette, &pgettext(locale, "proxy", "Mode"), |ui| {
                    part(ui, |ui| {
                        if let Some(choice) =
                            proxy_tiles(ui, &palette, locale, app.settings.proxy_mode)
                        {
                            app.settings.proxy_mode = choice;
                            changed = true;
                            app.actions.push(Action::ProxyEdited);
                            proxy_dirty = choice.is_manual();
                            if !choice.is_manual() {
                                app.actions.push(Action::ApplyProxy);
                            }
                        }
                    });
                });
                if app.settings.proxy_mode.is_manual() {
                    group(ui, &palette, "Server", |ui| {
                        part(ui, |ui| {
                            // The fields sit on the group's surface.
                            let fields = Palette {
                                surface: palette.window.gamma_multiply(0.6),
                                ..palette
                            };
                            if widgets::proxy_manual_form(
                                ui,
                                &fields,
                                app.locale,
                                &mut app.settings.proxy_host,
                                &mut app.settings.proxy_port,
                                &mut app.settings.proxy_username,
                                &mut app.settings.proxy_password,
                            ) {
                                changed = true;
                                app.actions.push(Action::ProxyEdited);
                                proxy_dirty = true;
                            }
                        });
                        part(ui, |ui| {
                            widgets::proxy_scope_note(
                                ui,
                                &palette,
                                app.locale,
                                app.settings.proxy_mode,
                            );
                            ui.add_space(6.0);
                            let label = gettext(locale, "Apply settings");
                            if theme::pill_button(ui, &palette, &label, true).clicked() {
                                app.actions.push(Action::ApplyProxy);
                                if app.settings.proxy_config().is_ok() {
                                    proxy_dirty = false;
                                }
                            }
                        });
                    });
                }
            });
        });
    }

    let equalizer = gettext(locale, "Equalizer");
    let equalizer_rows = [
        RowText::new(
            equalizer.clone(),
            if locale == crate::i18n::Locale::German {
                "10 und 31 Bänder sowie parametrische Filter auf diesem Gerät."
            } else {
                "10-band, 31-band and parametric filters on this device."
            },
        ),
        RowText::new(
            format!(
                "{} {} {} dB Rustifly Audio Engine Pure Studio Immersive 31 EQ Parametric WASAPI Exclusive AutoEQ Korrektur Tiefbass",
                gettext(locale, "Presets"),
                // Translators: a search keyword for the equalizer's preamplifier slider.
                gettext(locale, "Preamp"),
                // Translators: a search keyword for the equalizer's frequency band sliders.
                gettext(locale, "Bands"),
            ),
            crate::eq::PRESETS
                .iter()
                .map(|preset| preset.name)
                .chain(
                    app.settings
                        .eq_user_presets
                        .iter()
                        .map(|preset| preset.name.as_str()),
                )
                .chain([
                    // Translators: a search keyword for saving equalizer presets.
                    gettext(locale, "Save preset").as_ref(),
                ])
                .collect::<Vec<_>>()
                .join(" "),
        ),
    ];
    if within(Area::Equalizer) && section_matches(&needle, &equalizer, &equalizer_rows) {
        any_visible = true;
        section(ui, &palette, &equalizer, |ui| {
            let rows = [&equalizer_rows[0]];
            matching_group(ui, &palette, "", &needle, &equalizer, &rows, |ui| {
                filtered_row(
                    ui,
                    &palette,
                    &needle,
                    &equalizer,
                    &equalizer_rows[0],
                    |ui| {
                        let active = !app.settings.audio_engine.pure();
                        let mut on = active && app.settings.eq_on;
                        ui.add_enabled_ui(active, |ui| {
                            if widgets::switch(ui, &palette, &equalizer, &mut on).changed() {
                                app.actions.push(Action::ToggleEq);
                            }
                        });
                    },
                );
            });
            if !audio_processing {
                widgets::setting_note(
                    ui,
                    &palette,
                    &gettext(locale, "Waiting for playback on this computer"),
                    &gettext(
                        locale,
                        "What you set here is kept and takes effect as soon as Rustifly plays on this computer.",
                    ),
                );
            }
            if equalizer_rows[1].matches(&needle, &equalizer) {
                ui.horizontal_wrapped(|ui| {
                    if theme::soft_button(
                        ui,
                        &palette,
                        Some(Icon::AudioLines),
                        super::listening::title(app.locale),
                        false,
                    )
                    .clicked()
                    {
                        app.actions
                            .push(Action::Open(crate::model::Page::SoundStudio));
                    }
                    if theme::soft_button(
                        ui,
                        &palette,
                        Some(Icon::Sliders),
                        super::tune::TITLE,
                        app.settings.audio_engine.tune.on,
                    )
                    .clicked()
                    {
                        app.actions.push(Action::Open(crate::model::Page::Tune));
                    }
                    super::listening::sound_reset(app, ui);
                });
                super::equalizer::show(app, ui);
            }
        });
    }

    let storage = gettext(locale, "Storage");
    let mut storage_rows = [
        RowText::new(
            gettext(locale, "Artwork cache"),
            // Translators: {folder} is the path of a cache folder.
            gettext(locale, "Stored in {folder}")
                .replace("{folder}", &app.dirs.art_cache_dir().display().to_string()),
        ),
        RowText::new(
            audio_cache.clone(),
            // Translators: {folder} is the path of a cache folder.
            gettext(locale, "Stored in {folder}").replace(
                "{folder}",
                &app.dirs.audio_cache_dir().display().to_string(),
            ),
        )
        .when(built_in),
        RowText::new(
            gettext(locale, "Play history"),
            gettext(
                locale,
                // Translators: {file} is the path of the play history file.
                "Tracks played here are stored in {file}. This file is never uploaded.",
            )
            .replace("{file}", &app.dirs.history_file().display().to_string()),
        ),
        RowText::new(
            gettext(locale, "Sign-in"),
            gettext(
                locale,
                "Sign-ins are saved in the system credential store when available.",
            ),
        ),
    ];
    if within(Area::Storage) && section_matches(&needle, &storage, &storage_rows) {
        any_visible = true;
        app.finish_art_clear();
        app.storage_usage.update(&app.dirs, ui.ctx());
        let parts: Vec<_> = storage_rows
            .iter()
            .zip(app.storage_usage.sizes)
            .filter(|(row, _)| row.available)
            .map(|(row, size)| (row.title.clone(), size))
            .collect();
        for (row, size) in storage_rows.iter_mut().zip(app.storage_usage.sizes) {
            let size = match size {
                crate::storage::Size::Checking => gettext(locale, "Checking…").into_owned(),
                crate::storage::Size::Bytes(bytes) => crate::storage::format_bytes(bytes),
                crate::storage::Size::Unavailable => gettext(locale, "Unavailable").into_owned(),
            };
            row.title = format!("{} · {size}", row.title).into();
        }
        section(ui, &palette, &storage, |ui| {
            if needle.is_empty() {
                group(ui, &palette, "", |ui| {
                    part(ui, |ui| parts::usage(ui, &palette, locale, &parts));
                });
            }
            let caches = [&storage_rows[0], &storage_rows[1]];
            let title = say(locale, "Zwischenspeicher", "Caches");
            matching_group(ui, &palette, title, &needle, &storage, &caches, |ui| {
                filtered_row(ui, &palette, &needle, &storage, &storage_rows[0], |ui| {
                    if theme::soft_button(
                        ui,
                        &palette,
                        Some(Icon::Trash),
                        &gettext(locale, "Clear artwork"),
                        false,
                    )
                    .clicked()
                    {
                        app.actions.push(Action::ClearArtCache);
                    }
                });
                filtered_row(ui, &palette, &needle, &storage, &storage_rows[1], |ui| {
                    let label = if app.clearing_audio_cache {
                        gettext(locale, "Clearing…")
                    } else {
                        gettext(locale, "Clear audio")
                    };
                    if ui
                        .add_enabled_ui(!app.clearing_audio_cache, |ui| {
                            theme::soft_button(ui, &palette, Some(Icon::Trash), &label, false)
                        })
                        .inner
                        .clicked()
                    {
                        app.actions.push(Action::ClearAudioCache);
                    }
                });
            });
            let kept = [&storage_rows[2], &storage_rows[3]];
            let title = say(locale, "Deine Daten", "Your data");
            matching_group(ui, &palette, title, &needle, &storage, &kept, |ui| {
                filtered_row(ui, &palette, &needle, &storage, &storage_rows[2], |ui| {
                    if theme::soft_button(
                        ui,
                        &palette,
                        Some(Icon::Trash),
                        &gettext(locale, "Clear history"),
                        false,
                    )
                    .clicked()
                    {
                        app.actions.push(Action::ClearPlayHistory);
                    }
                });
                filtered_note(ui, &palette, &needle, &storage, &storage_rows[3]);
            });
        });
    }

    let updates = gettext(locale, "Updates");
    let update_checks = gettext(locale, "Automatic update checks");
    let update_automatically_label = gettext(locale, "Update automatically");
    let update_rows = [
        RowText::new(
            update_checks.clone(),
            gettext(
                locale,
                "Checks GitHub once a day. No personal data is sent.",
            ),
        ),
        RowText::new(
            update_automatically_label.clone(),
            gettext(
                locale,
                "Downloads new releases in the background and installs them the next time Rustifly starts.",
            ),
        ),
    ];
    let about = gettext(locale, "About");
    let built_with = gettext(
        locale,
        "Built with Rust, egui, fastframe, and librespot. Not affiliated with Spotify.",
    );
    let check_for_updates = gettext(locale, "Check for updates");
    let checking = gettext(locale, "Checking…");
    let keyboard_shortcuts = gettext(locale, "Keyboard shortcuts");
    let release_notes = gettext(locale, "Release notes");
    let source_code = gettext(locale, "Source code");
    let about_rows = [
        RowText::new(
            format!("Rustifly {}", env!("CARGO_PKG_VERSION")),
            built_with.clone(),
        ),
        RowText::new(
            format!("{check_for_updates} {checking} {release_notes}"),
            format!("{keyboard_shortcuts} {source_code} fastframe"),
        ),
    ];
    let about_visible = section_matches(&needle, &about, &about_rows);
    if within(Area::About) && (about_visible || section_matches(&needle, &updates, &update_rows)) {
        any_visible = true;
        section(ui, &palette, &about, |ui| {
            if about_visible {
                group(ui, &palette, "", |ui| {
                    part(ui, |ui| about_hero(app, ui));
                });
            }
            let rows = [&update_rows[0], &update_rows[1]];
            matching_group(ui, &palette, &updates, &needle, &updates, &rows, |ui| {
                filtered_row(ui, &palette, &needle, &updates, &update_rows[0], |ui| {
                    changed |= widgets::switch(
                        ui,
                        &palette,
                        &update_checks,
                        &mut app.settings.check_for_updates,
                    )
                    .changed();
                });
                filtered_row(ui, &palette, &needle, &updates, &update_rows[1], |ui| {
                    changed |= widgets::switch(
                        ui,
                        &palette,
                        &update_automatically_label,
                        &mut app.settings.update_automatically,
                    )
                    .changed();
                });
                if about_visible {
                    previous_version_row(app, ui);
                }
            });
            if about_visible {
                let title = say(locale, "Mehr erfahren", "Learn more");
                group(ui, &palette, title, |ui| {
                    if link_row(ui, &palette, Icon::TrendingUp, &release_notes, true).clicked() {
                        app.actions
                            .push(Action::OpenUrl(RELEASE_NOTES_URL.to_owned()));
                    }
                    if link_row(ui, &palette, Icon::Info, &keyboard_shortcuts, false).clicked() {
                        app.actions.push(Action::ShowDialog(Dialog::Shortcuts));
                    }
                    if link_row(ui, &palette, Icon::Globe, &source_code, true).clicked() {
                        ui.ctx()
                            .open_url(egui::OpenUrl::new_tab(env!("CARGO_PKG_REPOSITORY")));
                    }
                    // fastframe is a name, so the label stays untranslated.
                    if link_row(ui, &palette, Icon::LayoutGrid, "fastframe", true).clicked() {
                        app.actions.push(Action::OpenUrl(FASTFRAME_URL.to_owned()));
                    }
                });
                if widgets::credit(ui, &palette, locale) {
                    app.actions
                        .push(Action::OpenUrl(widgets::AUTHOR_URL.to_owned()));
                }
                ui.add_space(4.0);
                theme::text(ui, &*built_with, theme::regular(12.0), palette.dim);
                ui.add_space(12.0);
            }
        });
    }

    // Both are for looking something up, so they stay below the settings.
    let listed = within(Area::Playback) || within(Area::Appearance) || within(Area::About);
    if (listed || !needle.is_empty()) && changes.to_lowercase().contains(&needle) {
        ui.add_space(4.0);
        changed |= theme::disclosure(ui, changes, |ui| {
            changed_preferences(app, ui, &mut playback_dirty)
        })
        .unwrap_or(false);
        any_visible = true;
    }
    if (within(Area::Appearance) || !needle.is_empty()) && keys.to_lowercase().contains(&needle) {
        ui.add_space(4.0);
        theme::disclosure(ui, keys, |ui| super::keys::bindings(app, ui));
        any_visible = true;
    }

    if !needle.is_empty() && !any_visible {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Search,
            // Translators: {query} is the text typed into the settings search field.
            &gettext(locale, "No settings for “{query}”").replace("{query}", &needle),
            &gettext(locale, "Try fewer words, or check the spelling."),
        );
    }

    ui.data_mut(|data| data.insert_temp(dirty_id, playback_dirty));
    ui.data_mut(|data| data.insert_temp(proxy_dirty_id, proxy_dirty));
    if changed {
        app.actions.push(Action::SettingsChanged);
    }
}

/// The proxy modes side by side, or two by two. Returns another one picked.
fn proxy_tiles(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    current: ProxyMode,
) -> Option<ProxyMode> {
    let labels = ProxyMode::ALL.map(|mode| mode.label(locale));
    let mut index = 0;
    let choices = ProxyMode::ALL.map(|value| {
        let label = &*labels[index];
        index += 1;
        parts::Choice {
            value,
            name: label.into(),
            label,
            about: match value {
                ProxyMode::Off => say(locale, "Direkte Verbindung", "Direct connection"),
                ProxyMode::System => say(locale, "Wie im System", "As set in the system"),
                ProxyMode::Http => say(locale, "Eigener Server", "Your own server"),
                ProxyMode::Socks => say(locale, "Eigener Server", "Your own server"),
            },
        }
    });
    parts::pictures(
        ui,
        palette,
        4,
        0.46,
        &choices,
        current,
        |painter, rect, mode, ink| {
            // This computer, the internet, and what stands between them.
            let middle = rect.center().y;
            let (left, right) = (rect.left() + 26.0, rect.right() - 26.0);
            let line = egui::Stroke::new(2.0, ink);
            let round = mode != ProxyMode::Off;
            if round {
                let size = if mode == ProxyMode::System { 7.0 } else { 10.0 };
                let stop = egui::Rect::from_center_size(rect.center(), Vec2::splat(size * 2.0));
                painter.hline(left + 5.0..=stop.left(), middle, line);
                painter.hline(stop.right()..=right - 5.0, middle, line);
                match mode {
                    ProxyMode::System => {
                        painter.circle_stroke(stop.center(), size, line);
                    }
                    _ => {
                        painter.rect_stroke(stop, 5.0, line, egui::StrokeKind::Inside);
                    }
                }
                if mode == ProxyMode::Socks {
                    painter.circle_filled(stop.center(), 3.0, ink);
                }
            } else {
                painter.hline(left + 5.0..=right - 5.0, middle, line);
            }
            painter.circle_filled(egui::pos2(left, middle), 5.0, ink);
            painter.circle_filled(egui::pos2(right, middle), 5.0, ink);
        },
    )
}

/// Sound qualities as pictures of a wave that gets finer. A name's part
/// behind a dot stands below it. Returns another one picked.
pub(super) fn quality_choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    palette: &Palette,
    choices: &[(T, std::borrow::Cow<'_, str>)],
    current: T,
    steps: impl Fn(T) -> usize,
) -> Option<T> {
    let pictures: Vec<_> = choices
        .iter()
        .map(|(value, name)| {
            let (label, about) = name.split_once(" · ").unwrap_or((name, ""));
            parts::Choice {
                value: *value,
                name: name.clone(),
                label,
                about,
            }
        })
        .collect();
    let across = choices.len();
    let shape = if across > 3 { 0.5 } else { 0.36 };
    parts::pictures(
        ui,
        palette,
        across,
        shape,
        &pictures,
        current,
        |painter, rect, value, ink| {
            parts::wave(painter, rect, steps(value), ink);
        },
    )
}

/// The home pages to choose from, each in miniature.
fn home_choice(app: &mut App, ui: &mut egui::Ui) -> bool {
    use crate::studio::HomeView;
    let palette = app.palette;
    let locale = app.locale;
    let choices = [
        (
            HomeView::Quick,
            say(locale, "Schnellzugriff", "Quick access"),
        ),
        (HomeView::Focus, say(locale, "Fokus", "Focus")),
        (HomeView::Compact, say(locale, "Kompakt", "Compact")),
    ]
    .map(|(value, label)| parts::Choice {
        value,
        name: label.into(),
        label,
        about: "",
    });
    let current = app.studio.home_view;
    let picked = parts::pictures(
        ui,
        &palette,
        3,
        0.52,
        &choices,
        current,
        |painter, rect, view, ink| {
            let unit = rect.width() / 100.0;
            let block = |x: f32, y: f32, w: f32, h: f32, color: egui::Color32| {
                let place =
                    egui::Rect::from_min_size(rect.min + vec2(x, y) * unit, vec2(w, h) * unit);
                painter.rect_filled(place, 1.2 * unit, color);
            };
            let quiet = palette.surface_active;
            match view {
                HomeView::Quick => {
                    block(8.0, 7.0, 84.0, 15.0, quiet);
                    block(12.0, 10.5, 26.0, 2.4, palette.secondary);
                    block(12.0, 15.5, 10.0, 3.4, ink);
                    for index in 0..6 {
                        let (column, row) = (index % 3, index / 3);
                        block(
                            8.0 + 28.67 * column as f32,
                            25.0 + 10.5 * row as f32,
                            26.67,
                            8.0,
                            quiet,
                        );
                    }
                }
                HomeView::Focus => {
                    block(8.0, 7.0, 84.0, 38.0, quiet);
                    block(13.0, 28.5, 36.0, 3.2, palette.secondary);
                    block(13.0, 35.5, 14.0, 4.6, ink);
                }
                HomeView::Compact => {
                    for index in 0..6 {
                        let (column, row) = (index % 2, index / 2);
                        let x = 8.0 + 43.0 * column as f32;
                        let y = 7.5 + 13.5 * row as f32;
                        block(x, y, 9.5, 9.5, ink);
                        block(x + 12.5, y + 2.2, 24.0, 1.8, palette.secondary);
                        block(x + 12.5, y + 5.8, 15.0, 1.5, palette.dim);
                    }
                }
            }
        },
    );
    if let Some(view) = picked {
        app.studio.home_view = view;
    }
    picked.is_some()
}

/// The program's name, version and state, and its one main action.
fn about_hero(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let words = |app: &App, ui: &mut egui::Ui| {
        let version = format!("Rustifly {}", env!("CARGO_PKG_VERSION"));
        theme::text(ui, version, theme::bold(22.0), palette.text);
        let (color, state) = if app.update_checking {
            (palette.dim, gettext(locale, "Checking…").into_owned())
        } else if let Some(release) = &app.update {
            let ready = say(locale, "ist verfügbar", "is available");
            (
                palette.accent,
                format!("Rustifly {} {ready}", release.version),
            )
        } else if let Some((timestamp, version)) = &app.settings.last_update_result
            && let Ok(time) = jiff::Timestamp::from_second(*timestamp)
        {
            let state = version
                .as_deref()
                .unwrap_or(say(locale, "Aktuell", "Up to date"));
            let checked = say(locale, "zuletzt geprüft", "last checked");
            let time = time.to_zoned_datetime(jiff::tz::TimeZone::system());
            let format = say(locale, "%d.%m.%Y, %H:%M", "%Y-%m-%d %H:%M");
            (
                palette.accent,
                format!("{state} · {checked} {}", time.strftime(format)),
            )
        } else {
            let state = say(locale, "Noch nicht geprüft", "Not checked yet");
            (palette.dim, state.to_owned())
        };
        parts::status(ui, &palette, color, &state);
    };
    let button = |app: &mut App, ui: &mut egui::Ui| {
        if let Some(release) = &app.update {
            let label = format!("Rustifly {}", release.version);
            if theme::pill_button(ui, &palette, &label, true).clicked() {
                app.actions.push(Action::ShowUpdate);
            }
        }
        let label = if app.update_checking {
            gettext(locale, "Checking…")
        } else {
            gettext(locale, "Check for updates")
        };
        if theme::soft_button(ui, &palette, Some(Icon::Refresh), &label, false).clicked()
            && !app.update_checking
        {
            app.actions.push(Action::CheckForUpdates);
        }
    };
    let beside = ui.available_width() >= 560.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        let (logo, _) = ui.allocate_exact_size(Vec2::splat(64.0), egui::Sense::hover());
        theme::logo(ui, logo.center(), 64.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            ui.add_space(6.0);
            words(app, ui);
        });
        if beside {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                button(app, ui);
            });
        }
    });
    if !beside {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| button(app, ui));
    }
}

/// The version before this one, and the way back to it.
fn previous_version_row(app: &mut App, ui: &mut egui::Ui) {
    use crate::updates::Previous;
    let palette = app.palette;
    let Some(version) = crate::updates::previous_version(app.settings.previous_version.as_deref())
    else {
        return;
    };
    let can_prepare = app.can_prepare_previous();
    let local = |de: &'static str, en: &'static str| say(app.locale, de, en);
    let status = match app.previous {
        Previous::Fetching => local(
            "Paket wird geladen und geprüft",
            "Downloading and verifying package",
        ),
        Previous::Unavailable => local(
            "Kein passendes Paket verfügbar",
            "No compatible package available",
        ),
        Previous::Failed => local("Wiederherstellung fehlgeschlagen", "Restore failed"),
        Previous::Ready(_) => local("Signatur geprüft", "Signature verified"),
        Previous::Installing => local("Wird wiederhergestellt", "Restoring"),
        Previous::Idle => local("Vorher installiert", "Previously installed"),
    };
    let load = local("Vorversion laden", "Get previous version");
    let cancel = local("Abbrechen", "Cancel");
    let restart = format!("{} {version}", local("Neu starten mit", "Restart with"));
    part(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            theme::text(
                ui,
                format!("Rustifly {version} · {status}"),
                theme::medium(14.0),
                palette.text,
            );
            ui.add_space(8.0);
            if can_prepare
                && theme::soft_button(ui, &palette, Some(Icon::Refresh), load, false).clicked()
            {
                app.actions.push(Action::PreparePrevious);
            }
            if matches!(app.previous, Previous::Ready(_)) {
                if theme::pill_button(ui, &palette, &restart, true).clicked() {
                    app.actions.push(Action::InstallPrevious);
                }
                if theme::tab_button(ui, None, cancel, false).clicked() {
                    app.actions.push(Action::CancelPrevious);
                }
            }
        });
    });
}

/// The choices for starting with the computer, left to right when side by
/// side and top to bottom in a column.
fn start_with_computer_choices(
    locale: crate::i18n::Locale,
) -> [(
    Option<fastframe_autostart::Start>,
    std::borrow::Cow<'static, str>,
); 3] {
    use fastframe_autostart::Start;
    [
        (None, pgettext(locale, "start with your computer", "Off")),
        (Some(Start::Window), gettext(locale, "With the window")),
        (
            Some(Start::Hidden),
            if cfg!(target_os = "macos") {
                gettext(locale, "In the menu bar")
            } else {
                gettext(locale, "In the tray")
            },
        ),
    ]
}

/// What the row says under its title: how to finish a registration the
/// system holds for approval, why a start in the tray opens the window
/// while nothing keeps Rustifly there, or what the choices do.
fn start_with_computer_detail(
    locale: crate::i18n::Locale,
    state: Option<fastframe_autostart::State>,
    choice: Option<fastframe_autostart::Start>,
    keeps_running: bool,
) -> std::borrow::Cow<'static, str> {
    use fastframe_autostart::{Start, State};
    if matches!(state, Some(State::NeedsApproval(_))) && choice.is_some() {
        gettext(
            locale,
            "Allow Rustifly in System Settings, General, Login Items.",
        )
    } else if choice == Some(Start::Hidden) && !keeps_running {
        if cfg!(target_os = "macos") {
            gettext(
                locale,
                "Starting in the menu bar needs Keep music playing when the window closes. Until then, the window opens.",
            )
        } else {
            gettext(
                locale,
                "Starting in the tray needs Keep music playing when the window closes. Until then, the window opens.",
            )
        }
    } else if cfg!(target_os = "macos") {
        gettext(
            locale,
            "Open Rustifly when you log in, with its window or in the menu bar.",
        )
    } else {
        gettext(
            locale,
            "Open Rustifly when you log in, with its window or in the tray.",
        )
    }
}

fn start_with_computer_row(
    app: &mut App,
    ui: &mut egui::Ui,
    palette: &Palette,
    needle: &str,
    section: &str,
    row: &RowText<'_>,
    current: Option<fastframe_autostart::Start>,
) {
    let choices = start_with_computer_choices(app.locale);
    let width = segments_width(ui, &choices);
    filtered_row_sized(ui, palette, needle, section, row, width, |ui| {
        if let Some(start) = segments(ui, palette, "start", &choices, current) {
            app.actions.push(Action::SetStartWithComputer(start));
        }
    });
}

/// The interface language: System first, then each language by its own name,
/// so a reader can find theirs whatever language the app is showing.
/// Follow system's palette for light or dark mode: Rustifly's own, or a
/// palette file of that base.
fn pair_picker(app: &mut App, ui: &mut egui::Ui, base: fastframe_theme::Base, name: &str) {
    let locale = app.locale;
    let own = match base {
        fastframe_theme::Base::Light => ThemeChoice::Light,
        fastframe_theme::Base::Dark => ThemeChoice::Dark,
    }
    .label(locale);
    let current = app.settings.theme_pair.filename(base).map(str::to_owned);
    let selected = current.as_deref().map_or_else(
        || own.clone(),
        |filename| fastframe_theme::display_name(filename).to_owned().into(),
    );
    let salt = match base {
        fastframe_theme::Base::Light => "appearance_light_theme",
        fastframe_theme::Base::Dark => "appearance_dark_theme",
    };
    let response = egui::ComboBox::from_id_salt(salt)
        .selected_text(selected.as_ref())
        .width(200.0_f32.min(ui.available_width()))
        .popup_style(crate::theme::dropdown())
        .show_ui(ui, |ui| {
            if crate::theme::choice(ui, current.is_none(), own.as_ref()).clicked()
                && current.is_some()
            {
                app.actions.push(Action::SetPairTheme(base, None));
            }
            let mut themes = app.custom_themes.pair_themes(base).peekable();
            if themes.peek().is_some() {
                ui.separator();
            }
            for theme in themes {
                let chosen = current.as_deref() == Some(theme.filename.as_str());
                if crate::theme::choice(ui, chosen, fastframe_theme::display_name(&theme.filename))
                    .clicked()
                    && !chosen
                {
                    app.actions
                        .push(Action::SetPairTheme(base, Some(theme.filename.clone())));
                }
            }
        });
    response.response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), name);
        info.current_text_value = Some(selected.to_string());
        info
    });
}

fn language_picker(app: &mut App, ui: &mut egui::Ui) {
    let locale = app.locale;
    let system = pgettext(locale, "language", "Automatic");
    let current = app.settings.language;
    let selected = match current {
        LanguageChoice::System => system.clone(),
        LanguageChoice::Locale(chosen) => chosen.native_name().into(),
    };
    let response = egui::ComboBox::from_id_salt("interface_language")
        .selected_text(selected.as_ref())
        .width(200.0_f32.min(ui.available_width()))
        // As many languages as a menu holds before it scrolls, not five.
        .height(1000.0)
        .popup_style(crate::theme::dropdown())
        .show_ui(ui, |ui| {
            let choices = std::iter::once((LanguageChoice::System, system.clone())).chain(
                crate::i18n::LOCALES
                    .iter()
                    .map(|&each| (LanguageChoice::Locale(each), each.native_name().into())),
            );
            for (choice, label) in choices {
                if crate::theme::choice(ui, current == choice, label.as_ref()).clicked()
                    && current != choice
                {
                    app.actions.push(Action::SetLanguage(choice));
                }
            }
        });
    let name = gettext(locale, "Language");
    response.response.widget_info(|| {
        let mut info =
            egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), name.as_ref());
        info.current_text_value = Some(selected.to_string());
        info
    });
}

#[cfg(test)]
mod tests {
    use super::{RELEASE_NOTES_URL, RowText, row_matches, section_matches};

    /// macOS has a menu bar where Linux and Windows have a tray, and the
    /// start-up choices say so (#1006).
    #[test]
    fn starting_hidden_names_the_menu_bar_on_macos_and_the_tray_elsewhere() {
        use fastframe_autostart::{Start, State};
        let locale = crate::i18n::Locale::English;
        let [_, _, (_, hidden)] = super::start_with_computer_choices(locale);
        let texts = [
            hidden.into_owned(),
            super::start_with_computer_detail(
                locale,
                Some(State::On(Start::Hidden)),
                Some(Start::Hidden),
                false,
            )
            .into_owned(),
            super::start_with_computer_detail(locale, Some(State::Off), None, true).into_owned(),
        ];
        for text in texts {
            if cfg!(target_os = "macos") {
                assert!(
                    text.contains("menu bar") && !text.contains("tray"),
                    "{text}"
                );
            } else {
                assert!(
                    text.contains("tray") && !text.contains("menu bar"),
                    "{text}"
                );
            }
        }
    }

    /// Save preset saves the typed name, and the saved preset in use offers
    /// its Delete (#702).
    #[test]
    fn equalizer_preset_controls_save_and_delete_by_name() {
        use crate::model::Action;
        use egui::accesskit::{Action as AccessibleAction, ActionRequest, TreeId};
        let mut app =
            crate::app::App::isolated_test(&crate::backend::Waker::default(), "eq-presets");
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let frame = |app: &mut crate::app::App, current: Option<&str>, events| {
            app.actions.clear();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| super::super::equalizer::preset_controls(app, ui, current),
            );
            output.textures_delta.clear();
            output.platform_output.accesskit_update.unwrap()
        };
        let click = |tree: &egui::accesskit::TreeUpdate, label: &str| {
            let (id, node) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label))
                .unwrap_or_else(|| panic!("missing {label}"));
            assert!(!node.is_disabled(), "{label} is enabled");
            vec![egui::Event::AccessKitActionRequest(ActionRequest {
                target_tree: TreeId::ROOT,
                target_node: *id,
                action: AccessibleAction::Click,
                data: None,
            })]
        };
        let tree = frame(&mut app, None, vec![]);
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Save preset") && node.is_disabled()),
            "nothing to save without a name"
        );
        assert!(
            !tree.nodes.iter().any(|(_, node)| node
                .label()
                .is_some_and(|label| label.starts_with("Delete"))),
            "a built-in preset cannot be deleted"
        );
        // Type into the field: focus it first, then send the text.
        let field = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == egui::accesskit::Role::TextInput)
            .map(|(id, _)| *id)
            .expect("the name field");
        frame(
            &mut app,
            None,
            vec![egui::Event::AccessKitActionRequest(ActionRequest {
                target_tree: TreeId::ROOT,
                target_node: field,
                action: AccessibleAction::Focus,
                data: None,
            })],
        );
        frame(&mut app, None, vec![egui::Event::Text("AirPods".into())]);
        let tree = frame(&mut app, None, vec![]);
        frame(&mut app, None, click(&tree, "Save preset"));
        assert!(
            app.actions
                .iter()
                .any(|action| matches!(action, Action::SaveEqPreset(name) if name == "AirPods")),
            "{:?}",
            app.actions
        );
        let tree = frame(&mut app, Some("AirPods"), vec![]);
        frame(&mut app, Some("AirPods"), click(&tree, "Delete “AirPods”"));
        assert!(
            app.actions
                .iter()
                .any(|action| matches!(action, Action::DeleteEqPreset(name) if name == "AirPods"))
        );
        app.backend.shutdown();
    }

    /// About names fastframe, and a search for it finds the button that
    /// opens fastframe.dev.
    #[test]
    fn about_links_to_fastframe() {
        use crate::model::Action;
        use egui::accesskit::{Action as AccessibleAction, ActionRequest, TreeId};
        let mut app =
            crate::app::App::isolated_test(&crate::backend::Waker::default(), "about-fastframe");
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique(super::SETTINGS_FILTER_ID),
                "fastframe".to_owned(),
            );
        });
        let frame = |app: &mut crate::app::App, events| {
            app.actions.clear();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 800.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| super::show(app, ui),
            );
            output.textures_delta.clear();
            output.platform_output.accesskit_update.unwrap()
        };
        frame(&mut app, vec![]);
        let tree = frame(&mut app, vec![]);
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("fastframe"))
            .expect("a fastframe button in About");
        frame(
            &mut app,
            vec![egui::Event::AccessKitActionRequest(ActionRequest {
                target_tree: TreeId::ROOT,
                target_node: *id,
                action: AccessibleAction::Click,
                data: None,
            })],
        );
        assert!(
            app.actions.iter().any(
                |action| matches!(action, Action::OpenUrl(url) if url == "https://fastframe.dev")
            ),
            "{:?}",
            app.actions
        );
        app.backend.shutdown();
    }

    #[test]
    fn release_notes_open_the_running_version_release_page() {
        assert_eq!(
            RELEASE_NOTES_URL,
            format!(
                "https://github.com/zekovdev/rustifly/releases/tag/v{}",
                env!("CARGO_PKG_VERSION")
            )
        );
    }

    #[test]
    fn empty_filter_matches_everything() {
        assert!(row_matches(
            "",
            "Normalize volume",
            "Keep loud tracks level"
        ));
        assert!(section_matches(
            "",
            "Playback on this computer",
            &[RowText::new("Status", "Spotify")]
        ));
    }

    #[test]
    fn row_matches_title_or_description_case_insensitively() {
        assert!(row_matches(
            "volume",
            "Normalize volume",
            "Keep loud tracks level"
        ));
        assert!(row_matches(
            "VOLUME",
            "Normalize volume",
            "Keep loud tracks level"
        ));
        assert!(row_matches(
            "quiet",
            "Normalize volume",
            "Keep loud and quiet tracks level"
        ));
        assert!(!row_matches(
            "theme",
            "Normalize volume",
            "Keep loud tracks level"
        ));
    }

    #[test]
    fn section_matches_title_or_any_row() {
        let rows = [
            RowText::new("Normalize volume", "Keep loud and quiet tracks level"),
            RowText::new("Autoplay", "Keep playing similar songs"),
        ];
        assert!(section_matches(
            "playback",
            "Playback on this computer",
            &rows
        ));
        assert!(section_matches(
            "autoplay",
            "Playback on this computer",
            &rows
        ));
        assert!(section_matches("quiet", "Playback on this computer", &rows));
        assert!(!section_matches(
            "theme",
            "Playback on this computer",
            &rows
        ));
    }
}
