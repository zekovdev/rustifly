//! What the settings pages are built from: a heading, titled groups of rows
//! standing openly on the page, and the few controls several of them share.
use super::*;
use egui::{Color32, Rect, Response, Sense, Stroke, Ui, pos2};

/// The widest a settings page gets, and how far the light under a row
/// reaches past its words.
pub(super) const WIDTH: f32 = 740.0;
const REACH: f32 = 12.0;

/// A word pair that has no catalogue entry.
pub(super) fn say(
    locale: crate::i18n::Locale,
    german: &'static str,
    english: &'static str,
) -> &'static str {
    if locale == crate::i18n::Locale::German {
        german
    } else {
        english
    }
}

/// A page's name.
pub(super) fn head(ui: &mut Ui, palette: &Palette, title: &str) {
    theme::text(ui, title, theme::bold(28.0), palette.text);
    ui.add_space(18.0);
}

/// Rows that belong together, under a heading of their own.
pub(super) fn group<R>(
    ui: &mut Ui,
    palette: &Palette,
    title: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    if !title.is_empty() {
        theme::text(ui, title, theme::bold(17.0), palette.text);
        ui.add_space(4.0);
    }
    let result = ui
        .scope(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui)
        })
        .inner;
    ui.add_space(26.0);
    result
}

/// Draws a row, with a quiet light under it while the pointer is there.
/// Returns where it stands.
pub(super) fn lit(ui: &mut Ui, palette: &Palette, add: impl FnOnce(&mut Ui)) -> Rect {
    let under = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().top();
    let across = ui.available_rect_before_wrap().x_range();
    add(ui);
    let rect = Rect::from_x_y_ranges(across, top..=ui.cursor().top());
    if ui.rect_contains_pointer(rect) {
        ui.painter().set(
            under,
            egui::Shape::rect_filled(
                rect.expand2(vec2(REACH, 0.0)),
                10.0,
                palette.surface_hover.gamma_multiply(0.45),
            ),
        );
    }
    rect
}

/// A row with a layout of its own, in the page's usual spacing.
pub(super) fn part<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(8.0);
    let result = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            add(ui)
        })
        .inner;
    ui.add_space(8.0);
    result
}

/// The box around a text field that sits on a group.
pub(super) fn field(palette: &Palette) -> Frame {
    Frame::new()
        .fill(palette.window.gamma_multiply(0.6))
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(11, 7))
}

fn segment_width(ui: &Ui, label: &str) -> f32 {
    theme::soft_button_width(ui, label) + 2.0
}

/// The room `segments` needs to stand on one line.
pub(super) fn segments_width<T>(ui: &Ui, choices: &[(T, std::borrow::Cow<'_, str>)]) -> f32 {
    choices
        .iter()
        .map(|(_, label)| segment_width(ui, label))
        .sum::<f32>()
        + 6.0
}

/// A few choices side by side, a pane gliding to the one in use. Without
/// room for a line they stand in a column. Returns another one picked.
pub(super) fn segments<T: Copy + PartialEq>(
    ui: &mut Ui,
    palette: &Palette,
    salt: &str,
    choices: &[(T, std::borrow::Cow<'_, str>)],
    current: T,
) -> Option<T> {
    const HEIGHT: f32 = 30.0;
    let wide = segments_width(ui, choices);
    let column = wide > ui.available_width() + 0.5;
    let size = if column {
        let widest = choices
            .iter()
            .map(|(_, label)| segment_width(ui, label))
            .fold(0.0, f32::max);
        vec2(
            (widest + 6.0).min(ui.available_width()),
            HEIGHT * choices.len() as f32 + 6.0,
        )
    } else {
        vec2(wide, HEIGHT + 6.0)
    };
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = egui::Id::unique(("settings-segments", salt));
    ui.painter().rect(
        rect,
        10.0,
        palette.window.gamma_multiply(0.6),
        Stroke::new(1.0, palette.outline.gamma_multiply(0.7)),
        egui::StrokeKind::Inside,
    );
    let pane = ui.painter().add(egui::Shape::Noop);
    let mut at = rect.min + Vec2::splat(3.0);
    let mut picked = None;
    for (index, (value, label)) in choices.iter().enumerate() {
        let on = *value == current;
        let place = if column {
            let place = Rect::from_min_size(at, vec2(rect.width() - 6.0, HEIGHT));
            at.y += HEIGHT;
            place
        } else {
            let place = Rect::from_min_size(at, vec2(segment_width(ui, label), HEIGHT));
            at.x = place.right();
            place
        };
        let response = ui.interact(place, id.with(index), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, &**label)
        });
        if on {
            let offset = place.min - rect.min;
            let ctx = ui.ctx();
            let x = crate::motion::glide(ctx, id.with("x"), offset.x, 0.24);
            let y = crate::motion::glide(ctx, id.with("y"), offset.y, 0.24);
            let width = crate::motion::glide(ctx, id.with("width"), place.width(), 0.24);
            ui.painter().set(
                pane,
                egui::Shape::rect_filled(
                    Rect::from_min_size(rect.min + vec2(x, y), vec2(width, HEIGHT)),
                    7.0,
                    palette.surface_active,
                ),
            );
        }
        let hover = ui
            .ctx()
            .animate_bool(response.id.with("hover"), response.hovered());
        let color = if on {
            palette.text
        } else {
            palette.secondary.lerp_to_gamma(palette.text, hover)
        };
        ui.painter().text(
            place.center(),
            egui::Align2::CENTER_CENTER,
            &**label,
            theme::medium(13.0),
            color,
        );
        theme::focus_ring(ui, &response);
        if response.clicked() && !on {
            picked = Some(*value);
        }
    }
    picked
}

/// A row that leads somewhere else, over the whole width of its group.
pub(super) fn link_row(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    label: &str,
    outside: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let hover = ui
        .ctx()
        .animate_bool(response.id.with("hover"), response.hovered());
    if hover > 0.0 {
        ui.painter().rect_filled(
            rect.expand2(vec2(REACH, 0.0)),
            10.0,
            palette.surface_hover.gamma_multiply(0.45 * hover),
        );
    }
    let color = palette.secondary.lerp_to_gamma(palette.text, hover);
    let middle = rect.center().y;
    let mark = |x: f32, size: f32| Rect::from_center_size(pos2(x, middle), Vec2::splat(size));
    theme::paint_icon(ui, icon, mark(rect.left() + 9.0, 18.0), 18.0, color);
    let end = if outside {
        Icon::ExternalLink
    } else {
        Icon::ChevronRight
    };
    theme::paint_icon(ui, end, mark(rect.right() - 8.0, 16.0), 16.0, color);
    ui.painter().text(
        pos2(rect.left() + 32.0, middle),
        egui::Align2::LEFT_CENTER,
        label,
        theme::medium(14.0),
        palette.text,
    );
    theme::focus_ring(ui, &response);
    response
}

/// One of a few large choices.
pub(super) struct Choice<'a, T> {
    pub value: T,
    /// Its whole name, as a screen reader says it.
    pub name: std::borrow::Cow<'a, str>,
    /// What stands under the picture, and smaller below that.
    pub label: &'a str,
    pub about: &'a str,
}

/// Large choices side by side, `across` to a row where there is room, each
/// a picture with its name below. Returns another one picked.
pub(super) fn pictures<T: Copy + PartialEq>(
    ui: &mut Ui,
    palette: &Palette,
    across: usize,
    shape: f32,
    choices: &[Choice<'_, T>],
    current: T,
    paint: impl Fn(&egui::Painter, Rect, T, Color32),
) -> Option<T> {
    const GAP: f32 = 14.0;
    const LEAST: f32 = 118.0;
    let room = ui.available_width();
    let fit = ((room + GAP) / (LEAST + GAP)) as usize;
    let columns = if fit >= across {
        across
    } else {
        fit.clamp(1, 2)
    };
    let width = (room - GAP * (columns as f32 - 1.0)) / columns as f32;
    let mut picked = None;
    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    for row in choices.chunks(columns) {
        ui.horizontal(|ui| {
            for choice in row {
                let on = choice.value == current;
                let response = picture(
                    ui,
                    palette,
                    width,
                    shape,
                    choice,
                    on,
                    |painter, rect, ink| {
                        paint(painter, rect, choice.value, ink);
                    },
                );
                if response.clicked() && !on {
                    picked = Some(choice.value);
                }
            }
        });
    }
    picked
}

fn picture<T>(
    ui: &mut Ui,
    palette: &Palette,
    width: f32,
    shape: f32,
    choice: &Choice<'_, T>,
    on: bool,
    paint: impl FnOnce(&egui::Painter, Rect, Color32),
) -> Response {
    const CORNER: f32 = 10.0;
    let words = if choice.about.is_empty() { 30.0 } else { 48.0 };
    let tall = (width * shape).round();
    let (rect, response) = ui.allocate_exact_size(vec2(width, tall + words), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, &*choice.name)
    });
    let ctx = ui.ctx();
    let hover = ctx.animate_bool(response.id.with("hover"), response.hovered());
    let chosen = ctx.animate_bool(response.id.with("chosen"), on);
    let card = Rect::from_min_size(rect.min, vec2(width, tall));
    let painter = ui.painter();
    painter.rect(
        card,
        CORNER,
        palette.window.gamma_multiply(0.55),
        Stroke::new(1.0, palette.text.gamma_multiply(0.10 + 0.22 * hover)),
        egui::StrokeKind::Inside,
    );
    let ink = palette
        .dim
        .lerp_to_gamma(palette.secondary, hover)
        .lerp_to_gamma(palette.accent, chosen);
    paint(
        &painter.with_clip_rect(card.intersect(ui.clip_rect())),
        card,
        ink,
    );
    if chosen > 0.0 {
        painter.rect_stroke(
            card.expand(1.0 + 2.0 * chosen),
            CORNER + 3.0,
            Stroke::new(2.0, palette.accent.gamma_multiply(chosen)),
            egui::StrokeKind::Middle,
        );
    }
    let words = painter.with_clip_rect(rect.expand(1.0).intersect(ui.clip_rect()));
    words.text(
        pos2(rect.left() + 2.0, card.bottom() + 19.0),
        egui::Align2::LEFT_CENTER,
        choice.label,
        theme::medium(14.0),
        palette
            .secondary
            .lerp_to_gamma(palette.text, chosen.max(hover)),
    );
    if !choice.about.is_empty() {
        words.text(
            pos2(rect.left() + 2.0, card.bottom() + 38.0),
            egui::Align2::LEFT_CENTER,
            choice.about,
            theme::regular(12.0),
            palette.dim,
        );
    }
    theme::focus_ring(ui, &response);
    response
}

/// A sound wave drawn in `steps` steps, so that more of them come closer to
/// the curve itself, and from 90 on follow it. None draws the curve as dots: somebody else decides.
pub(super) fn wave(painter: &egui::Painter, rect: Rect, steps: usize, color: Color32) {
    let inner = rect.shrink2(vec2(14.0, rect.height() * 0.2));
    let height = |at: f32| {
        let bow = (at * std::f32::consts::PI).sin();
        let swing = (at * 15.0).sin() * 0.72 + (at * 31.0).sin() * 0.28;
        inner.center().y - swing * bow * inner.height() / 2.0
    };
    if steps == 0 {
        for index in 0..=22 {
            let at = index as f32 / 22.0;
            let x = egui::lerp(inner.x_range(), at);
            painter.circle_filled(pos2(x, height(at)), 1.3, color);
        }
        return;
    }
    if steps >= 90 {
        let line = (0..=120)
            .map(|index| index as f32 / 120.0)
            .map(|at| pos2(egui::lerp(inner.x_range(), at), height(at)))
            .collect();
        painter.add(egui::Shape::line(line, Stroke::new(2.0, color)));
        return;
    }
    let mut line = Vec::with_capacity(steps * 2);
    for index in 0..steps {
        let left = index as f32 / steps as f32;
        let right = (index + 1) as f32 / steps as f32;
        let y = height((left + right) / 2.0);
        line.push(pos2(egui::lerp(inner.x_range(), left), y));
        line.push(pos2(egui::lerp(inner.x_range(), right), y));
    }
    painter.add(egui::Shape::line(line, Stroke::new(2.0, color)));
}

/// A small dot in front of a status line.
pub(super) fn status(ui: &mut Ui, palette: &Palette, color: Color32, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.5, color);
        theme::text(ui, text, theme::regular(13.0), palette.secondary);
    });
}

/// How much is stored in all, and a bar of what it is made of.
pub(super) fn usage(
    ui: &mut Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    parts: &[(std::borrow::Cow<'_, str>, crate::storage::Size)],
) {
    use crate::storage::Size;
    let colors = [
        palette.accent,
        palette.accent.lerp_to_gamma(palette.window, 0.55),
        palette.secondary,
    ];
    let bytes = |size: Size| match size {
        Size::Bytes(bytes) => bytes,
        Size::Checking | Size::Unavailable => 0,
    };
    let all: u64 = parts.iter().map(|(_, size)| bytes(*size)).sum();
    let total = if parts.iter().any(|(_, size)| *size == Size::Checking) {
        gettext(locale, "Checking…").into_owned()
    } else {
        crate::storage::format_bytes(all)
    };
    theme::text(ui, total, theme::bold(34.0), palette.text);
    theme::subtle(
        ui,
        palette,
        say(
            locale,
            "belegt Rustifly auf diesem Computer",
            "used by Rustifly on this computer",
        ),
    );
    ui.add_space(8.0);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
    ui.painter()
        .rect_filled(bar, 5.0, palette.surface_active.gamma_multiply(0.6));
    let mut left = bar.left();
    for ((_, size), color) in parts.iter().zip(colors) {
        let share = bytes(*size) as f32 / all.max(1) as f32;
        if share <= 0.0 {
            continue;
        }
        let right = (left + (bar.width() * share).max(4.0)).min(bar.right());
        ui.painter().rect_filled(
            Rect::from_x_y_ranges(left..=right, bar.y_range()),
            if share > 0.99 { 5.0 } else { 3.0 },
            color,
        );
        left = (right + 2.0).min(bar.right());
    }
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        for ((name, _), color) in parts.iter().zip(colors) {
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, color);
            theme::text(ui, name.as_ref(), theme::regular(13.0), palette.secondary);
            ui.add_space(12.0);
        }
    });
}
