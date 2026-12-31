//! The looks to choose from in Settings, each drawn in its own colours as a
//! small window of its own.

use egui::{Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::app::App;
use crate::model::Action;
use crate::skin::Skin;
use crate::theme::{self, Palette};

use super::widgets;

const GAP: f32 = 14.0;
/// The narrowest a picture goes before a row holds one fewer.
const LEAST: f32 = 190.0;
/// A picture's height for its width.
const SHAPE: f32 = 0.60;
const NAME: f32 = 34.0;
const CORNER: f32 = 10.0;

pub(super) fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let room = ui.available_width();
    let columns = (((room + GAP) / (LEAST + GAP)) as usize).clamp(1, 3);
    let width = (room - GAP * (columns as f32 - 1.0)) / columns as f32;
    // A palette file or the desktop's colours are no look of ours.
    let chosen = app.preview_skin.or_else(|| {
        (palette == app.settings.skin.palette(palette.dark)).then_some(app.settings.skin)
    });
    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
    for row in Skin::ALL.chunks(columns) {
        ui.horizontal(|ui| {
            for skin in row {
                if choice(ui, &palette, *skin, width, chosen == Some(*skin)) {
                    app.preview_skin = Some(*skin);
                    ui.ctx().request_repaint();
                }
            }
        });
    }
    if let Some(skin) = app.preview_skin {
        let de = app.locale == crate::i18n::Locale::German;
        ui.horizontal_wrapped(|ui| {
            if theme::pill_button(ui, &palette, if de { "Übernehmen" } else { "Apply" }, true)
                .clicked()
            {
                app.actions.push(Action::SetSkin(skin));
            }
            if theme::tab_button(ui, None, if de { "Abbrechen" } else { "Cancel" }, false).clicked()
            {
                app.preview_skin = None;
                ui.ctx().request_repaint();
            }
        });
    }
}

/// One look with its name; true once it is picked.
fn choice(ui: &mut egui::Ui, palette: &Palette, skin: Skin, width: f32, chosen: bool) -> bool {
    let size = vec2(width, (width * SHAPE).round() + NAME);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::RadioButton,
            ui.is_enabled(),
            chosen,
            skin.name(),
        )
    });
    if ui.is_rect_visible(rect) {
        let hover = ui
            .ctx()
            .animate_bool(response.id.with("look-hover"), response.hovered());
        let on = ui.ctx().animate_bool(response.id.with("look-on"), chosen);
        let picture = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - NAME));
        preview(ui, &skin.palette(palette.dark), picture);
        let painter = ui.painter();
        painter.rect_stroke(
            picture,
            CORNER,
            Stroke::new(1.0, palette.text.gamma_multiply(0.14 + 0.22 * hover)),
            StrokeKind::Inside,
        );
        if on > 0.0 {
            painter.rect_stroke(
                picture.expand(1.0 + 2.0 * on),
                CORNER + 3.0,
                Stroke::new(2.0, palette.accent.gamma_multiply(on)),
                StrokeKind::Middle,
            );
        }
        painter.text(
            pos2(rect.left() + 2.0, rect.bottom() - 11.0),
            egui::Align2::LEFT_CENTER,
            skin.name(),
            theme::medium(14.0),
            palette.secondary.lerp_to_gamma(palette.text, on.max(hover)),
        );
    }
    theme::focus_ring(ui, &response);
    response.clicked() && !chosen
}

/// A window in miniature: its dock, a panel, a page of covers, its player.
fn preview(ui: &egui::Ui, colors: &Palette, rect: Rect) {
    let material = colors.material();
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, CORNER, colors.window);
    let light = if colors.dark { 0.42 } else { 0.30 };
    // How much of the liquid is seen on the bare window.
    let clear = if material.plain {
        0.0
    } else {
        (1.15 - material.backdrop) * light
    };
    if clear > 0.0 {
        let inner = rect.shrink2(vec2(0.0, CORNER));
        painter.add(widgets::vertical_gradient(
            inner,
            colors.accent.gamma_multiply(clear * 0.35),
            colors.accent.gamma_multiply(clear),
        ));
        let foot = Rect::from_min_max(pos2(rect.left(), inner.bottom()), rect.max);
        painter.rect_filled(
            foot,
            CornerRadius {
                sw: CORNER as u8,
                se: CORNER as u8,
                ..CornerRadius::ZERO
            },
            colors.accent.gamma_multiply(clear),
        );
    }
    let unit = rect.width() / 100.0;
    let at = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(rect.min + vec2(x, y) * unit, vec2(w, h) * unit)
    };
    let sheet = |veil: f32| {
        if material.plain {
            colors.window.lerp_to_gamma(colors.text, 0.06)
        } else {
            colors.panel.gamma_multiply(veil)
        }
    };
    let corner = (material.radius * 0.35).max(1.0);
    let edge = |shape: Rect, radius: f32| {
        let color = if material.glow > 0.0 {
            colors.accent.gamma_multiply(0.35 + material.glow * 0.6)
        } else {
            Color32::from_white_alpha((14.0 + 60.0 * material.shine) as u8)
        };
        painter.rect_stroke(shape, radius, Stroke::new(1.0, color), StrokeKind::Inside);
    };

    for index in 0..4 {
        let color = if index == 0 {
            colors.accent
        } else {
            colors.dim
        };
        painter.circle_filled(
            at(5.5, 8.0 + 7.0 * index as f32, 0.0, 0.0).min,
            1.5 * unit,
            color,
        );
    }
    let side = at(11.0, 4.0, 23.0, 39.0);
    painter.rect_filled(side, corner, sheet(material.side));
    if material.shine > 0.0 || material.glow > 0.0 {
        edge(side, corner);
    }
    for index in 0..4 {
        let y = 8.0 + 8.0 * index as f32;
        painter.rect_filled(at(14.0, y, 5.0, 5.0), 1.0, colors.surface_active);
        painter.rect_filled(at(21.0, y + 1.8, 10.0, 1.5), 1.0, colors.dim);
    }
    if let Some(veil) = material.page {
        let page = at(36.0, 4.0, 60.0, 39.0);
        painter.rect_filled(page, corner, sheet(veil));
        edge(page, corner);
    }
    painter.rect_filled(at(40.0, 9.0, 24.0, 3.0), 1.0, colors.text);
    for index in 0..3 {
        let x = 40.0 + 18.0 * index as f32;
        painter.rect_filled(at(x, 17.0, 15.0, 15.0), 2.0, colors.surface_active);
        painter.rect_filled(at(x, 34.5, 10.0, 1.5), 1.0, colors.secondary);
    }
    let player = at(11.0, 45.5, 85.0, 11.0);
    let round = (material.player_radius * 0.35).min(player.height() / 2.0);
    painter.rect_filled(player, round, sheet(material.player.max(0.35)));
    edge(player, round);
    painter.rect_filled(at(14.0, 48.0, 6.0, 6.0), 1.0, colors.surface_active);
    painter.rect_filled(at(22.0, 49.0, 14.0, 1.5), 1.0, colors.text);
    painter.rect_filled(at(22.0, 52.0, 9.0, 1.3), 1.0, colors.dim);
    painter.circle_filled(player.center(), 3.2 * unit, colors.accent);
}
