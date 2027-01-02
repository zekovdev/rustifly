//! The dock: the places to go, in a slim column on the window itself. A
//! short bar at the edge glides to the place that is open.

use egui::{Align, Layout, Margin, Rect, Sense, Vec2, pos2, vec2};

use crate::api::models::pick_image;
use crate::app::App;
use crate::i18n::gettext;
use crate::model::{Action, Page};
use crate::theme::{self, Icon, Palette};

/// What the dock takes.
pub const WIDTH: f32 = 68.0;
/// One place's button, and the space between two.
const BUTTON: f32 = 44.0;
const SPACING: f32 = 6.0;
const ICON: f32 = 20.0;
const AVATAR: f32 = 36.0;
/// How long the bar takes from one place to the next.
const GLIDE_SECONDS: f32 = 0.32;
/// The account menu's width inside its hairline edge.
const ACCOUNT_MENU_WIDTH: f32 = 228.0;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let top = 12
        + theme::titlebar_inset(ui.ctx()) as i8
        + super::linux_left_controls_inset(ui.ctx()) as i8;
    let inner = Margin {
        left: 4,
        right: 0,
        top,
        bottom: 12,
    };
    egui::Panel::left("dock")
        .exact_size(WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(super::sheet_frame(inner, true, false))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, SPACING);
            let mut open = None;
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                places(app, ui, &palette, &mut open);
                if !app.settings.sidebar_visible {
                    covers(app, ui, &palette);
                }
            });
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(ui.max_rect())
                    .layout(Layout::bottom_up(Align::Center)),
                |ui| tools(app, ui, &palette, &mut open),
            );
            bar(ui, &palette, open);
        });
}

fn places(app: &mut App, ui: &mut egui::Ui, palette: &Palette, open: &mut Option<Rect>) {
    let locale = app.locale;
    if ui.available_height() > 440.0 {
        let (rect, _) = ui.allocate_exact_size(vec2(BUTTON, 40.0), Sense::hover());
        theme::logo(ui, rect.center(), 32.0);
        ui.add_space(8.0);
    }
    for (icon, label, target) in [
        (Icon::House, gettext(locale, "Home"), Page::Home),
        (Icon::Search, gettext(locale, "Search"), Page::Search),
    ] {
        let here = app.page() == &target;
        if place(ui, palette, icon, &label, here, open).clicked() {
            app.actions.push(if target == Page::Search {
                Action::FocusSearch
            } else {
                Action::Open(target)
            });
        }
    }
    let shown = app.settings.sidebar_visible;
    let label = if shown {
        super::keys::platform_shortcut(
            &gettext(locale, "Hide sidebar (Ctrl+B)"),
            &gettext(locale, "Hide sidebar (Cmd+B)"),
        )
        .to_owned()
    } else {
        super::keys::platform_shortcut(
            &gettext(locale, "Show sidebar (Ctrl+B)"),
            &gettext(locale, "Show sidebar (Cmd+B)"),
        )
        .to_owned()
    };
    if tool(ui, palette, Icon::Library, &label, shown).clicked() {
        app.actions.push(Action::ToggleSidebar);
    }
}

fn tools(app: &mut App, ui: &mut egui::Ui, palette: &Palette, open: &mut Option<Rect>) {
    let locale = app.locale;
    account(app, ui, palette);
    ui.add_space(4.0);
    let here = *app.page() == Page::Settings;
    if place(
        ui,
        palette,
        Icon::Settings,
        &gettext(locale, "Settings"),
        here,
        open,
    )
    .clicked()
    {
        app.actions.push(Action::Open(Page::Settings));
    }
    if tool(
        ui,
        palette,
        Icon::Users,
        &gettext(locale, "Listening activity"),
        app.show_friends_panel,
    )
    .clicked()
    {
        app.actions.push(Action::ToggleFriendsPanel);
    }
    if tool(
        ui,
        palette,
        Icon::AudioLines,
        super::listening::title(locale),
        *app.page() == Page::SoundStudio,
    )
    .clicked()
    {
        app.actions.push(Action::Open(Page::SoundStudio));
    }
}

/// A page's button.
fn place(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    label: &str,
    here: bool,
    open: &mut Option<Rect>,
) -> egui::Response {
    let color = if here {
        palette.text
    } else {
        palette.secondary
    };
    let icon = if here && matches!(icon, Icon::House) {
        Icon::HouseActive
    } else {
        icon
    };
    let response = button(ui, palette, icon, label, here, color);
    if here {
        *open = Some(response.rect);
    }
    response
}

/// A panel's switch, on a surface while its panel is shown.
fn tool(ui: &mut egui::Ui, palette: &Palette, icon: Icon, label: &str, on: bool) -> egui::Response {
    let below = ui.painter().add(egui::Shape::Noop);
    let color = if on { palette.text } else { palette.secondary };
    let response = button(ui, palette, icon, label, on, color);
    let shown = ui.ctx().animate_bool(response.id.with("dock-on"), on);
    if shown > 0.0 {
        ui.painter().set(
            below,
            egui::Shape::rect_filled(
                response.rect.shrink(2.0),
                crate::look::CORNER,
                palette.surface.gamma_multiply(shown),
            ),
        );
    }
    response
}

fn button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
    color: egui::Color32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(BUTTON), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label)
    });
    if ui.is_rect_visible(rect) {
        let (hover, down) = theme::button_feedback(ui, &response);
        let color = if selected {
            color
        } else {
            color.lerp_to_gamma(palette.text, hover)
        };
        ui.painter().rect_filled(
            rect.shrink(1.0),
            10.0,
            palette
                .surface_hover
                .gamma_multiply(0.75 * hover + 0.25 * down),
        );
        theme::paint_icon(
            ui,
            icon,
            rect,
            theme::feedback_size(ui, ICON, hover, down),
            color,
        );
    }
    theme::focus_ring(ui, &response);
    response.on_hover_text(label)
}

/// The bar beside the open page's icon, drawn out while it travels.
fn bar(ui: &egui::Ui, palette: &Palette, open: Option<Rect>) {
    let id = egui::Id::unique("dock-bar");
    let Some(open) = open else {
        ui.ctx().data_mut(|data| {
            data.remove::<(f32, f32, f64)>(id);
        });
        return;
    };
    let y = crate::motion::glide(ui.ctx(), id, open.center().y, GLIDE_SECONDS);
    let away = ((open.center().y - y).abs() / 40.0).min(1.0);
    let left = ui.ctx().content_rect().left();
    let rect = Rect::from_min_max(
        pos2(left, y - 9.0 - 9.0 * away),
        pos2(left + 3.0, y + 9.0 + 9.0 * away),
    );
    ui.painter()
        .with_clip_rect(ui.ctx().content_rect())
        .rect_filled(rect, 1.5, palette.text);
}

/// The avatar and its menu, which opens beside the dock.
fn account(app: &mut App, ui: &mut egui::Ui, palette: &Palette) {
    let locale = app.locale;
    let (name, avatar) = app
        .user
        .as_ref()
        .map(|user| {
            (
                user.name().to_string(),
                pick_image(&user.images, app.art_px(AVATAR)).map(str::to_string),
            )
        })
        .unwrap_or_default();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(AVATAR), Sense::click());
    let label = if name.is_empty() {
        gettext(locale, "Account")
    } else {
        name.as_str().into()
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
    if ui.is_rect_visible(rect) {
        match avatar.as_deref() {
            Some(url) => super::widgets::paint_cover(
                ui,
                palette,
                Some(url),
                rect,
                AVATAR / 2.0,
                Icon::User,
                Some(app.backend.art()),
            ),
            None => {
                let initial = name
                    .chars()
                    .next()
                    .unwrap_or('?')
                    .to_uppercase()
                    .to_string();
                ui.painter()
                    .circle_filled(rect.center(), AVATAR / 2.0, palette.surface_active);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    initial,
                    theme::bold(14.0),
                    palette.text,
                );
            }
        }
        let hover = ui
            .ctx()
            .animate_bool(response.id.with("avatar-hover"), response.hovered());
        if hover > 0.0 {
            ui.painter().circle_stroke(
                rect.center(),
                AVATAR / 2.0 + 2.5,
                egui::Stroke::new(1.5, palette.text.gamma_multiply(hover)),
            );
        }
    }
    theme::focus_ring(ui, &response);
    let response = response.on_hover_text(&name);
    crate::theme::menu()
        .min_width(ACCOUNT_MENU_WIDTH)
        .max_width(ACCOUNT_MENU_WIDTH)
        .placement(fastframe_ui::PopoverPlacement::Right)
        .show(&response, |menu| {
            let ui = menu.ui();
            ui.add_space(4.0);
            // The plan sits right under the name, as one block: a row of its
            // own each would put a control's height between them (#1038).
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                let (photo, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                super::widgets::paint_cover(
                    ui,
                    palette,
                    avatar.as_deref(),
                    photo,
                    16.0,
                    Icon::User,
                    Some(app.backend.art()),
                );
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.set_max_width(154.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(label.as_ref())
                                .font(theme::semibold(15.0))
                                .color(palette.text),
                        )
                        .truncate(),
                    );
                    if let Some(product) = app.user.as_ref().and_then(|user| user.product.clone()) {
                        theme::text(
                            ui,
                            capitalize(&product),
                            theme::regular(12.0),
                            palette.secondary,
                        );
                    }
                });
            });
            ui.add_space(6.0);
            super::widgets::menu_separator(menu, palette);
            if super::widgets::menu_item(
                menu,
                palette,
                Some(Icon::Settings),
                &gettext(locale, "Settings"),
            ) {
                app.actions.push(Action::Open(Page::Settings));
            }
            if super::widgets::menu_item(
                menu,
                palette,
                Some(Icon::Info),
                &gettext(locale, "Keyboard shortcuts"),
            ) {
                app.actions
                    .push(Action::ShowDialog(crate::model::Dialog::Shortcuts));
            }
            super::widgets::menu_separator(menu, palette);
            if super::widgets::menu_item(
                menu,
                palette,
                Some(Icon::LogOut),
                &gettext(locale, "Sign out"),
            ) {
                app.actions.push(Action::SignOut);
            }
        });
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The collapsed library uses the free strip above the permanent tools.
fn covers(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let height = ui.available_height() - 4. * (BUTTON + SPACING) - 18.;
    if height < BUTTON {
        return;
    }
    let height = ((height + SPACING) / (BUTTON + SPACING)).floor() * (BUTTON + SPACING) - SPACING;
    let tree = super::sidebar::dock_tree(app);
    let unnamed = gettext(app.locale, "Folder");
    let lists = app
        .library
        .playlists
        .get()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let px = app.art_px(40.);
    let current = app.page();
    let rows = tree.as_ref().map_or(lists.len(), |t| t.len());
    let mut go = None;
    egui::ScrollArea::vertical()
        .id_salt("dock-covers")
        .max_height(height)
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_rows(ui, BUTTON, rows + 2, |ui, range| {
            for index in range {
                let (rect, hit) = ui.allocate_exact_size(Vec2::splat(BUTTON), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let row = index.saturating_sub(2);
                let folder = tree
                    .as_ref()
                    .filter(|_| index >= 2)
                    .and_then(|t| t.folder(row, app, &unnamed));
                let list = tree.as_ref().and_then(|t| t.playlist(row)).unwrap_or(row);
                let (title, image, icon) = match index {
                    0 => ("Rustifly DJ", None, Icon::Dj),
                    1 => ("Liked Songs", None, Icon::Heart),
                    _ if folder.is_some() => {
                        let (_, name, closed) = folder.unwrap();
                        (
                            name,
                            None,
                            if closed {
                                Icon::ChevronRight
                            } else {
                                Icon::ChevronDown
                            },
                        )
                    }
                    _ => {
                        let Some(list) = lists.get(list) else {
                            continue;
                        };
                        (
                            list.name.as_str(),
                            pick_image(&list.images, px),
                            Icon::ListMusic,
                        )
                    }
                };
                let here = match (current, index) {
                    (Page::LikedSongs, 1) => true,
                    (Page::Playlist(id), i) if i >= 2 && folder.is_none() => *id == lists[list].id,
                    _ => false,
                };
                let fade = ui
                    .ctx()
                    .animate_bool(hit.id, hit.hovered() || hit.has_focus());
                let area = rect.shrink(3. - fade * 2.);
                if index <= 1 || folder.is_some() {
                    ui.painter().rect_filled(
                        area,
                        9.,
                        if index == 0 {
                            p.accent.gamma_multiply(0.23)
                        } else {
                            p.text.gamma_multiply(0.1)
                        },
                    );
                    theme::paint_icon(
                        ui,
                        icon,
                        area,
                        18. + fade * 2.,
                        if index == 0 { p.accent } else { p.text },
                    );
                } else {
                    super::widgets::paint_cover_with_thumbnail(
                        ui,
                        p,
                        super::widgets::CoverSources {
                            requested: image,
                            sample_size: Some(Vec2::splat(BUTTON - 2.)),
                            ..Default::default()
                        },
                        area,
                        9.,
                        icon,
                        Some(app.backend.art()),
                    );
                }
                theme::focus_ring(ui, &hit);
                if here {
                    ui.painter().rect_stroke(
                        rect,
                        10.,
                        egui::Stroke::new(1.5, p.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                if hit.clicked() {
                    go = Some(match index {
                        0 => Action::PlayDj,
                        1 => Action::Open(Page::LikedSongs),
                        _ => match folder {
                            Some((id, _, _)) => Action::ToggleLibraryFolder(id.to_owned()),
                            None => Action::Open(Page::Playlist(lists[list].id.clone())),
                        },
                    });
                }
                let name = if index == 1 {
                    gettext(app.locale, "Liked Songs")
                } else {
                    std::borrow::Cow::Borrowed(title)
                };
                hit.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, name.as_ref())
                });
                hit.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(name.as_ref());
            }
        });
    app.dock_rows = tree;
    if let Some(action) = go {
        app.actions.push(action);
    }
}
