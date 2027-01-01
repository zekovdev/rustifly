//! Rustifly's look for fastframe-ui's components: fastframe's own look
//! customised to Rustifly's shapes, drawn in Rustifly's palette, and the
//! button styles Rustifly's controls draw with.
//!
//! The palette fills fastframe-ui's colours through the sixteen base
//! names every fastframe palette shares, so a theme file, Omarchy's palette
//! or the album-art tint reach the components the same way they reach
//! Rustifly's own views.

use egui::{Color32, Rect, StrokeKind, Vec2};
use fastframe_ui::{
    BaseColors, ButtonConfiguration, ButtonStyle, Colors, ControlSizes, Elevation, Look, PerSize,
    ShadowColors, ShadowShape, Size, Theme, Tokens,
};

use crate::theme::{Icon, Palette, RADIUS, RADIUS_SMALL};

/// fastframe-ui's colours from a Rustifly palette.
pub fn colors(palette: &Palette) -> Colors {
    let mut colors = Colors::from_base(
        "Rustifly",
        palette.dark,
        &BaseColors {
            window: palette.window,
            panel: palette.panel,
            surface: palette.surface,
            surface_hover: palette.surface_hover,
            surface_active: palette.surface_active,
            outline: palette.outline,
            text: palette.text,
            secondary: palette.secondary,
            accent: palette.accent,
            accent_hover: palette.accent_hover,
            on_accent: palette.on_accent,
            danger: palette.danger,
            warning: palette.warning,
            popover: crate::theme::popover_frame(palette.overlay, palette.outline, palette.text)
                .fill,
            // egui::Modal's backdrop, which the dialogs always had.
            scrim: Color32::from_black_alpha(if palette.dark { 150 } else { 80 }),
        },
    );
    colors.shadows = ShadowColors::uniform(palette.shadow, palette.shadow, palette.shadow);
    // The song table sits on the page as the song lists always did: no
    // background, header band or line under the header. Its rows and
    // headings are its style's (`ui::collection::SongTableStyle`).
    colors.table.background = Color32::TRANSPARENT;
    colors.table.head = Color32::TRANSPARENT;
    colors.table.row_border = Color32::TRANSPARENT;
    colors
}

/// The heights Rustifly's controls come in, by fastframe-ui size: the
/// 28-point icon button, the 30-point soft button and 30-point toolbar
/// icons, the 32-point pill, and the player's 38-point controls.
const HEIGHTS: [f32; 4] = [28.0, 30.0, 32.0, 38.0];

/// Rustifly's look: fastframe's, with Rustifly's corners, control
/// heights, menu rows and shadows, in `palette`.
pub fn look(palette: &Palette) -> Look {
    let colors = colors(palette);
    Look::fastframe()
        .named("Rustifly")
        .with_theme(Theme::uniform("Rustifly", colors))
        .with_shape(|shape| {
            // Controls round at 6, cards and menus at 8 (theme.rs RADIUS).
            shape.radius = f32::from(RADIUS_SMALL + 2);
            shape.radius_lg = f32::from(RADIUS);
            let [xsmall, small, medium, large] = HEIGHTS;
            shape.controls = ControlSizes {
                heights: PerSize::new(xsmall, small, medium, large),
                paddings: PerSize::new(8.0, 12.0, 18.0, 20.0),
                text_sizes: PerSize::new(12.0, 13.0, 13.0, 14.0),
                icon_sizes: PerSize::new(16.0, 15.0, 19.0, 26.0),
                gaps: PerSize::new(4.0, 6.0, 6.0, 8.0),
            };
            shape.elevation = Elevation::uniform(
                ShadowShape::down(1, 3),
                ShadowShape::down(6, 20),
                ShadowShape::down(6, 24),
            );
            // Descriptions under a setting's title, at 13.
            shape.type_scale.subheadline.size = 13.0;
            let metrics = &mut shape.metrics;
            // Menus: 28-point rows, text 10 in, the icon's 16 and 10 to the
            // label, 6 around the rows (widgets.rs before fastframe-ui).
            metrics.menu.row_height = 28.0;
            metrics.menu.padding = 6.0;
            metrics.menu.inset = 10.0;
            metrics.menu.icon = 16.0;
            metrics.menu.icon_gap = 10.0;
            metrics.menu.separator = 9.0;
            metrics.popover.radius =
                fastframe_ui::metrics::Corner::Points(f32::from(crate::theme::POPOVER_RADIUS));
            metrics.dialog.radius = metrics.popover.radius;
            // Settings rows sit back to back with their text at the top, as
            // Rustifly's did; the space between them is the caller's.
            metrics.settings.row_height = 0.0;
            metrics.settings.row_padding = 0.0;
        })
}

/// Draws fastframe-ui's components in Rustifly's look and `palette`,
/// keeping the egui style [`crate::theme::apply`] builds.
pub fn apply(ctx: &egui::Context, palette: &Palette) {
    fastframe_ui::set_look(ctx, look(palette));
}

/// The size whose height is nearest `edge` points, for a control that
/// used to take its own size.
pub fn size_for(edge: f32) -> Size {
    let index = HEIGHTS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - edge).abs().total_cmp(&(*b - edge).abs()))
        .map_or(1, |(index, _)| index);
    [Size::XSmall, Size::Small, Size::Medium, Size::Large][index]
}

/// A play triangle's frameless icon: fastframe-ui's
/// [`FramelessIcon`](fastframe_ui::button_styles::FramelessIcon), moved by
/// the triangle's optical offset ([`crate::theme::play_glyph_offset`]),
/// which fastframe-ui's style has no room for. Every other icon button
/// draws with fastframe-ui's own.
pub struct PlayIconStyle {
    pub icon: Icon,
    pub size: f32,
    pub color: Color32,
    pub hover: Color32,
}

impl ButtonStyle for PlayIconStyle {
    fn paint(&self, ui: &egui::Ui, button: &ButtonConfiguration<'_>) {
        let state = button.state;
        let ctx = ui.ctx();
        let near = crate::motion::glide(
            ctx,
            button.id.with("icon-hover"),
            if state.enabled && (state.hovered || state.focused) {
                1.0
            } else {
                0.0
            },
            0.14,
        );
        let down = crate::motion::glide(
            ctx,
            button.id.with("icon-down"),
            if state.pressed { 1.0 } else { 0.0 },
            0.10,
        );
        let tint = if state.enabled {
            self.color.lerp_to_gamma(self.hover, near)
        } else {
            self.color.gamma_multiply(0.5)
        };
        let mut size = self.size * (1.0 + 0.055 * near - 0.135 * down);
        if matches!(
            self.icon,
            Icon::Shuffle
                | Icon::Repeat
                | Icon::Repeat1
                | Icon::Play
                | Icon::Pause
                | Icon::PlayFilled
                | Icon::PauseFilled
        ) && !crate::motion::reduced(ctx)
        {
            let key = button.id.with("mode-change");
            let now = ctx.input(|i| i.time);
            let mode = (self.icon, self.color);
            let t = ctx.data_mut(|d| {
                let state = d.get_temp_mut_or_insert_with(key, || (mode, now - 1.0, now));
                if state.0 != mode {
                    state.0 = mode;
                    state.1 = if now - state.2 < 0.5 || button.state.pressed {
                        now
                    } else {
                        now - 1.0
                    };
                }
                state.2 = now;
                ((now - state.1) / 0.28) as f32
            });
            if (0.0..1.0).contains(&t) {
                size *= 1.0 + 0.19 * (t * std::f32::consts::TAU).sin() * (1.0 - t);
                ctx.request_repaint();
            }
        }
        let center = button.rect.center() + egui::vec2(0.0, down - 1.25 * near);
        if matches!(self.icon, Icon::Heart | Icon::HeartFilled) && !crate::motion::reduced(ctx) {
            let key = button.id.with("heart-press");
            let now = ctx.input(|i| i.time);
            if self.icon == Icon::Heart && state.pressed {
                ctx.data_mut(|d| d.insert_temp(key, now));
            }
            if self.icon == Icon::HeartFilled
                && let Some(since) = ctx.data(|d| d.get_temp::<f64>(key))
            {
                let part = ((now - since) / 0.46) as f32;
                if part < 1.0 {
                    ctx.request_repaint();
                    let t = (part * (0.46 / 0.35)).min(1.0);
                    size *= if t < 0.5 {
                        0.68 + 0.58 * (t * std::f32::consts::PI).sin()
                    } else {
                        1.0 + 0.26 * (t * std::f32::consts::PI).sin()
                    };
                    for j in 0..7 {
                        let (s, c) = (j as f32 * std::f32::consts::TAU / 7.0 - 0.3).sin_cos();
                        let distance = self.size * (0.4 + (1.0 - (1.0 - part).powi(3)) * 0.95);
                        ui.painter().circle_filled(
                            center + egui::vec2(c, s) * distance,
                            1.8 * (1.0 - part),
                            tint.gamma_multiply(1.0 - part),
                        );
                    }
                } else {
                    ctx.data_mut(|d| d.remove::<f64>(key));
                }
            }
        }
        let icon_rect = Rect::from_center_size(
            center + crate::theme::play_glyph_offset(self.icon, size),
            Vec2::splat(size),
        );
        self.icon.image(tint, self.size).paint_at(ui, icon_rect);
        focus_ring(ui, button);
    }
}

/// The corners every button, field and row shares.
pub const CORNER: f32 = 8.0;

/// A page's text buttons: light when primary, a quiet surface otherwise.
pub struct FirmStyle;

impl ButtonStyle for FirmStyle {
    fn paint(&self, ui: &egui::Ui, button: &ButtonConfiguration<'_>) {
        let theme = button.tokens();
        let state = button.state;
        let primary = button.role == fastframe_ui::ButtonRole::Primary;
        let (hover, down) = button_feedback(ui, button);
        let (fill, text) = if primary {
            (theme.foreground, theme.background)
        } else {
            (
                theme
                    .secondary
                    .background
                    .lerp_to_gamma(theme.secondary.hover, hover),
                theme.foreground,
            )
        };
        let fade = if state.enabled { 1.0 } else { 0.5 };
        let fill = if primary {
            fill.lerp_to_gamma(theme.primary.background, 0.13 * hover)
        } else {
            fill
        };
        paint_button(
            ui,
            button,
            fill.gamma_multiply(fade),
            text.gamma_multiply(fade),
            hover,
            down,
        );
        focus_ring(ui, button);
    }

    fn font(
        &self,
        _ctx: &egui::Context,
        _theme: &Tokens,
        _size: Size,
        _tint: Option<fastframe_ui::Tint>,
    ) -> egui::FontId {
        crate::theme::semibold(13.0)
    }
}

/// One of a row of views: words alone until it is chosen.
pub struct TabStyle {
    on_dark: bool,
    accented: bool,
}

impl ButtonStyle for TabStyle {
    fn paint(&self, ui: &egui::Ui, button: &ButtonConfiguration<'_>) {
        let theme = button.tokens();
        let state = button.state;
        let (hover, down) = button_feedback(ui, button);
        let fill = if state.selected {
            theme
                .secondary
                .hover
                .lerp_to_gamma(theme.primary.background.gamma_multiply(0.19), hover)
        } else {
            theme.secondary.hover.gamma_multiply(hover * 0.8)
        };
        let ink = if self.on_dark {
            Color32::WHITE
        } else {
            theme.foreground
        };
        let text = if state.selected && self.accented {
            theme.primary.background
        } else if state.selected {
            ink
        } else {
            ink.gamma_multiply(0.68 + 0.32 * hover)
        };
        paint_button(ui, button, fill, text, hover, down);
        focus_ring(ui, button);
    }

    fn font(
        &self,
        _ctx: &egui::Context,
        _theme: &Tokens,
        _size: Size,
        _tint: Option<fastframe_ui::Tint>,
    ) -> egui::FontId {
        crate::theme::medium(13.0)
    }
}

/// The muted rounded button of row and header actions: a surface fill
/// that lifts on hover, inverted while selected.
pub struct SoftStyle;

pub(crate) fn feedback(ui: &egui::Ui, id: egui::Id, active: bool, pressed: bool) -> (f32, f32) {
    let hover = crate::motion::glide(
        ui.ctx(),
        id.with("fill"),
        if active { 1.0 } else { 0.0 },
        0.14,
    );
    let down = crate::motion::glide(
        ui.ctx(),
        id.with("press"),
        if pressed { 1.0 } else { 0.0 },
        0.07,
    );
    (hover, down)
}

fn button_feedback(ui: &egui::Ui, button: &ButtonConfiguration<'_>) -> (f32, f32) {
    let state = button.state;
    feedback(
        ui,
        button.id,
        state.enabled && (state.hovered || state.focused),
        state.enabled && state.pressed,
    )
}

fn paint_button(
    ui: &egui::Ui,
    button: &ButtonConfiguration<'_>,
    fill: Color32,
    ink: Color32,
    hover: f32,
    down: f32,
) {
    let lift = if crate::motion::reduced(ui.ctx()) {
        0.0
    } else {
        hover - 1.8 * down
    };
    let offset = egui::vec2(0.0, -lift);
    let rect = button
        .rect
        .translate(offset)
        .expand2(egui::vec2(0.7, 0.3) * lift);
    let fill = fill.lerp_to_gamma(ink, 0.11 * down);
    button
        .painter()
        .rect_filled(rect, button.corners(CORNER + hover), fill);
    button.paint_content_offset(ui, ink, false, offset);
}

impl ButtonStyle for SoftStyle {
    fn paint(&self, ui: &egui::Ui, button: &ButtonConfiguration<'_>) {
        let theme = button.tokens();
        let state = button.state;
        let (hover, down) = button_feedback(ui, button);
        let fill = if state.selected {
            theme.foreground.gamma_multiply(1.0 - 0.09 * hover)
        } else {
            theme
                .secondary
                .background
                .lerp_to_gamma(theme.secondary.hover, hover)
        };
        let text = if state.selected {
            theme.background
        } else {
            theme.foreground
        };
        paint_button(ui, button, fill, text, hover, down);
        focus_ring(ui, button);
    }

    fn font(
        &self,
        _ctx: &egui::Context,
        _theme: &Tokens,
        _size: Size,
        _tint: Option<fastframe_ui::Tint>,
    ) -> egui::FontId {
        crate::theme::medium(13.0)
    }
}

/// Rustifly's focus ring: the accent, two points out, on any button.
fn focus_ring(ui: &egui::Ui, button: &ButtonConfiguration<'_>) {
    if button.state.focused {
        button.painter().rect_stroke(
            button.rect.expand(2.0),
            4.0,
            ui.visuals().selection.stroke,
            StrokeKind::Outside,
        );
    }
}

/// The styles, shared so a `Button::style` can borrow them for `'static`.
pub static SOFT: SoftStyle = SoftStyle;
pub static FIRM: FirmStyle = FirmStyle;
pub static TAB: TabStyle = TabStyle {
    on_dark: false,
    accented: false,
};
pub static OVERLAY_TAB: TabStyle = TabStyle {
    on_dark: true,
    accented: false,
};
pub static TEST_SIDE: TabStyle = TabStyle {
    on_dark: false,
    accented: true,
};
