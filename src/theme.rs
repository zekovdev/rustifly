//! Shared palette, typography, icons, and base widgets.
//!
//! The interface uses four font weights and Lucide icons.
//! All colors use [`Palette`] so light, dark, and album-art-tinted themes stay
//! consistent.

use crate::i18n::{Locale, gettext};
use crate::skin::{Material, Skin};
use egui::{Color32, CornerRadius, Rect, Response, Sense, Stroke, Vec2};
use std::borrow::Cow;

/// A palette file from the themes directory.
pub type CustomTheme = fastframe_theme::CustomTheme<Palette>;
/// The palette files, and the Omarchy palette where the desktop has one.
pub type Catalog = fastframe_theme::Catalog<Palette>;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Palette {
    pub dark: bool,
    pub window: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub surface_active: Color32,
    pub outline: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub overlay: Color32,
    pub shadow: Color32,
    /// The colour a page's header fades from when album art does not tint
    /// it; its alpha is the strength. Transparent leaves the plain window.
    #[serde(default)]
    pub tint: Color32,
    /// The look these colours are worn with: its glass, shapes and movement.
    #[serde(default)]
    pub skin: Skin,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            window: Color32::from_rgb(0x0c, 0x0c, 0x0d),
            panel: Color32::from_rgb(0x12, 0x12, 0x13),
            surface: Color32::from_white_alpha(15),
            surface_hover: Color32::from_white_alpha(24),
            surface_active: Color32::from_white_alpha(38),
            outline: Color32::from_white_alpha(20),
            text: Color32::from_rgb(0xf3, 0xf2, 0xee),
            secondary: Color32::from_rgb(0xb2, 0xb0, 0xab),
            dim: Color32::from_rgb(0x8a, 0x88, 0x83),
            accent: Color32::from_rgb(0x2e, 0xdb, 0x73),
            accent_hover: Color32::from_rgb(0x5a, 0xe8, 0x92),
            on_accent: Color32::from_rgb(0x03, 0x1b, 0x0c),
            danger: Color32::from_rgb(0xf5, 0x71, 0x7f),
            warning: Color32::from_rgb(0xf2, 0xb8, 0x5c),
            overlay: Color32::from_rgb(0x1d, 0x1d, 0x1e),
            shadow: Color32::from_black_alpha(140),
            tint: Color32::TRANSPARENT,
            skin: Skin::Rustifly,
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            window: Color32::from_rgb(0xf7, 0xf6, 0xf3),
            panel: Color32::from_rgb(0xff, 0xff, 0xff),
            surface: Color32::from_black_alpha(14),
            surface_hover: Color32::from_black_alpha(24),
            surface_active: Color32::from_black_alpha(36),
            outline: Color32::from_black_alpha(26),
            text: Color32::from_rgb(0x18, 0x17, 0x15),
            secondary: Color32::from_rgb(0x53, 0x50, 0x4a),
            dim: Color32::from_rgb(0x72, 0x6e, 0x66),
            accent: Color32::from_rgb(0x0e, 0x80, 0x3f),
            accent_hover: Color32::from_rgb(0x0a, 0x6a, 0x33),
            on_accent: Color32::WHITE,
            danger: Color32::from_rgb(0xd6, 0x3b, 0x4c),
            warning: Color32::from_rgb(0xb8, 0x7a, 0x14),
            overlay: Color32::from_rgb(0xff, 0xff, 0xff),
            shadow: Color32::from_black_alpha(50),
            tint: Color32::TRANSPARENT,
            skin: Skin::Rustifly,
        }
    }

    pub fn material(&self) -> Material {
        self.skin.material(self.dark)
    }

    pub fn accent_text(&self) -> Color32 {
        if !self.dark && self.accent == Self::light().accent {
            Color32::from_rgb(0x0a, 0x63, 0x30)
        } else {
            self.accent
        }
    }

    /// The hover fill of a disc filled with `text`, such as the play button.
    /// On a dark palette it is `text` a quarter brighter in linear light,
    /// capped at full brightness: the built-in dark text becomes white, and a
    /// theme's own text colour stays its colour (#1426). On a light palette
    /// it is `text` itself.
    pub fn text_hover(&self) -> Color32 {
        if !self.dark {
            return self.text;
        }
        // Premultiplied, so full brightness is the text's own alpha.
        let text = egui::Rgba::from(self.text);
        let brighter = |channel: f32| (channel * 1.25).min(text.a());
        egui::Rgba::from_rgba_premultiplied(
            brighter(text.r()),
            brighter(text.g()),
            brighter(text.b()),
            text.a(),
        )
        .into()
    }

    /// A colour derived from album art, softened so it can sit behind text.
    pub fn tint_from_art(&self, rgb: [u8; 3]) -> Color32 {
        let [r, g, b] = rgb.map(|c| c as f32 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let lightness = (max + min) / 2.0;
        let target = if self.dark { 0.30 } else { 0.72 };
        let (r, g, b) = if lightness < 0.01 {
            (target, target, target)
        } else {
            let scale = target / lightness;
            (
                (r * scale).min(1.0),
                (g * scale).min(1.0),
                (b * scale).min(1.0),
            )
        };
        Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
    }
}

impl fastframe_theme::Palette for Palette {
    fn base(base: fastframe_theme::Base) -> Self {
        match base {
            fastframe_theme::Base::Dark => Self::dark(),
            fastframe_theme::Base::Light => Self::light(),
        }
    }

    fn set(&mut self, name: &str, color: Color32) -> bool {
        match name {
            "window" => self.window = color,
            "panel" => self.panel = color,
            "surface" => self.surface = color,
            "surface_hover" => self.surface_hover = color,
            "surface_active" => self.surface_active = color,
            "outline" => self.outline = color,
            "text" => self.text = color,
            "secondary" => self.secondary = color,
            "dim" => self.dim = color,
            "accent" => self.accent = color,
            "accent_hover" => self.accent_hover = color,
            "on_accent" => self.on_accent = color,
            "danger" => self.danger = color,
            "warning" => self.warning = color,
            "overlay" => self.overlay = color,
            "shadow" => self.shadow = color,
            "tint" => self.tint = color,
            _ => return false,
        }
        true
    }

    /// Menus, tooltips and dialogs follow a file's window when it leaves
    /// `overlay` out, as Omarchy's template and the shared palettes do:
    /// otherwise they kept Rustifly's own blue-grey on every other theme.
    /// The proportions are the built-in palettes': a step above the window
    /// toward the text in dark ones, the panel in light ones.
    fn derive(&mut self, given: &std::collections::BTreeSet<&str>) {
        if given.contains("overlay") || !given.contains("window") {
            return;
        }
        self.overlay = if self.dark {
            self.window.lerp_to_gamma(self.text, 0.08)
        } else {
            self.panel
        };
    }
}

impl fastframe_theme::PaletteBase for Palette {
    fn palette_base(&self) -> fastframe_theme::Base {
        fastframe_theme::Base::from_dark(self.dark)
    }
}

/// The palettes Follow system shows in light and dark mode.
pub type ThemePair = fastframe_theme::Pair<Palette>;

/// Adds the desktop's palettes to a normal launch: the eight shared palettes,
/// installed into the themes folder as files on the first launch, and
/// Omarchy's on Linux, with the packaged template and hook installed for the
/// user.
pub fn enable_desktop_themes(catalog: &mut Catalog) {
    catalog.enable_desktop_themes(fastframe_theme::DesktopThemes {
        slug: "rustifly",
        omarchy_template: include_str!("../contrib/omarchy/rustifly.json.tpl"),
        // The first template blended every shade from the background and
        // foreground; an unchanged copy of it is upgraded to Omarchy's own
        // semantic shades.
        omarchy_previous_templates: &[include_str!("omarchy_template_v1.json.tpl")],
        presets: true,
    });
}

/// The status line under the Theme setting, empty when all is well.
pub fn catalog_detail(
    catalog: &Catalog,
    locale: Locale,
    selected: Option<&str>,
) -> Cow<'static, str> {
    status_detail(catalog.status(selected), locale)
}

/// The status line under a Follow system light or dark theme setting.
pub fn pair_detail(
    catalog: &Catalog,
    locale: Locale,
    pair: &ThemePair,
    base: fastframe_theme::Base,
) -> Cow<'static, str> {
    status_detail(pair.status(base, catalog), locale)
}

fn status_detail(status: Option<fastframe_theme::Status>, locale: Locale) -> Cow<'static, str> {
    use fastframe_theme::{Problem, Status};
    let Some(status) = status else {
        return Cow::Borrowed("");
    };
    match status {
        Status::Loading => gettext(locale, "Loading local themes…"),
        Status::SelectedUnavailable => gettext(
            locale,
            "The selected theme is unavailable. Keeping the last usable appearance. See the log for details.",
        ),
        Status::Problem(Problem::Unreadable) => gettext(
            locale,
            "The themes folder could not be read. See the log for details.",
        ),
        Status::Problem(Problem::TooManyEntries) => gettext(
            locale,
            "The themes folder has more than 512 entries. Keep fewer files there to list the custom palettes.",
        ),
        Status::Problem(Problem::TooManyThemes) => gettext(
            locale,
            "Only 128 custom palettes can be listed. Keep fewer JSON files in the themes folder to see the rest.",
        ),
        Status::Problem(Problem::OmarchyUnreadable) => gettext(
            locale,
            "The Omarchy palette could not be loaded. Keeping the last usable appearance. See the log for details.",
        ),
        Status::Problem(_) => gettext(
            locale,
            "Custom themes could not be loaded. Run rustifly reload-themes to try again.",
        ),
    }
}

pub fn menu() -> fastframe_ui::Menu {
    fastframe_ui::Menu::new().style(&RustiflyMenu)
}

pub const POPOVER_RADIUS: u8 = 16;

pub fn popover_frame(base: Color32, edge: Color32, text: Color32) -> egui::Frame {
    let dark = base.r() < text.r();
    let tint = if dark {
        Color32::from_rgb(99, 103, 167)
    } else {
        Color32::from_rgb(171, 183, 230)
    };
    egui::Frame::new()
        .fill(base.lerp_to_gamma(tint, if dark { 0.14 } else { 0.09 }))
        .corner_radius(POPOVER_RADIUS)
        .stroke(Stroke::new(1.0, edge.lerp_to_gamma(tint, 0.22)))
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 105 } else { 49 }),
        })
}

pub fn dropdown() -> egui::style::StyleModifier {
    static STYLE: std::sync::OnceLock<egui::style::StyleModifier> = std::sync::OnceLock::new();
    STYLE
        .get_or_init(|| {
            egui::style::StyleModifier::from(|style: &mut egui::Style| {
                // The global popup surface already carries the theme tint.
                style.spacing.interact_size.y = 32.0;
                style.spacing.button_padding.x = 10.0;
                style.spacing.item_spacing.y = 2.0;
            })
        })
        .clone()
}

struct RustiflyMenu;

impl fastframe_ui::MenuStyle for RustiflyMenu {
    fn frame(&self, theme: &fastframe_ui::Tokens) -> egui::Frame {
        let mut frame = popover_frame(theme.background, theme.border, theme.popover_foreground);
        frame.fill = theme.popover;
        frame
    }

    fn row_height(&self, _: &fastframe_ui::Tokens, small: bool) -> f32 {
        if small { 30.0 } else { 34.0 }
    }

    fn paint(&self, ui: &egui::Ui, item: &fastframe_ui::MenuItemConfiguration<'_>) {
        let theme = fastframe_ui::tokens(ui.ctx());
        let enabled = item.state.enabled;
        let over = enabled && (item.highlighted || item.open);
        let danger = item.role == fastframe_ui::ButtonRole::Destructive;
        let ink = theme.popover_foreground;
        let accent = if danger {
            theme.danger.background
        } else {
            theme.primary.background
        };
        let hover = crate::motion::glide(
            ui.ctx(),
            ui.scope_id().with((
                "menu-row",
                item.rect.min.x.to_bits(),
                item.rect.min.y.to_bits(),
            )),
            if over { 1.0 } else { 0.0 },
            0.12,
        );
        if hover > 0.0 {
            let press = crate::motion::glide(
                ui.ctx(),
                ui.scope_id().with((
                    "menu-press",
                    item.rect.min.x.to_bits(),
                    item.rect.min.y.to_bits(),
                )),
                if item.state.pressed { 1. } else { 0. },
                0.09,
            );
            let shape = item
                .rect
                .shrink2(egui::vec2(4. * (1. - hover) + 1.5 * press, press));
            item.paint_behind(egui::Shape::rect_filled(
                shape,
                9,
                accent.gamma_multiply(hover * (0.16 + 0.10 * press)),
            ));
        }
        let muted = if enabled {
            theme.muted_foreground
        } else {
            theme.muted_foreground.gamma_multiply(0.56)
        };
        item.paint_content(
            ui,
            fastframe_ui::MenuItemColors {
                label: if !enabled {
                    muted
                } else if danger {
                    accent
                } else {
                    ink
                },
                icon: muted.lerp_to_gamma(accent, hover),
                secondary: muted,
            },
        );
    }
}

pub const RADIUS: u8 = 12;
pub const RADIUS_SMALL: u8 = 6;
pub const ROW_HEIGHT: f32 = 56.0;
pub const COMPACT_ROW_HEIGHT: f32 = 48.0;
/// The compact track list: one line, no cover.
pub const THIN_ROW_HEIGHT: f32 = 36.0;
/// With the gap under the bar's sheet of glass.
pub const PLAYER_BAR_HEIGHT: f32 = 96.0;
/// The narrowest either right-hand panel goes. The queue and the lyrics
/// take the same edge and swap places there, so a width that suits one
/// has to suit the other, or the window would jump on the swap.
pub const SIDE_PANEL_MIN_WIDTH: f32 = 280.0;
/// From the window's edge to a side panel's contents: the gap round the
/// sheet and its margin.
pub const PANEL_INSET: f32 = crate::liquid::GAP + 12.0;
pub const TOP_BAR_HEIGHT: f32 = 56.0;
pub const CUSTOM_TOP_BAR_HEIGHT: f32 = 48.0;

/// Keep the custom Windows header close to its 36-point caption controls.
/// Linux's custom title bar keeps the ordinary height.
pub fn top_bar_height() -> f32 {
    if cfg!(windows) && fastframe_titlebar::enabled() {
        CUSTOM_TOP_BAR_HEIGHT
    } else {
        TOP_BAR_HEIGHT
    }
}

/// macOS hides the titlebar and draws the window content all the way to the
/// top edge, so whatever sits at the top of the window has to leave room for
/// the traffic lights. Zero everywhere else, and in fullscreen, where the
/// buttons are gone.
pub fn titlebar_inset(ctx: &egui::Context) -> f32 {
    if cfg!(target_os = "macos") && !ctx.input(|input| input.viewport().fullscreen.unwrap_or(false))
    {
        28.0
    } else {
        0.0
    }
}

pub fn regular(size: f32) -> egui::FontId {
    fastframe_fonts::Weight::Regular.font_id(size)
}

pub fn medium(size: f32) -> egui::FontId {
    fastframe_fonts::Weight::Medium.font_id(size)
}

pub fn semibold(size: f32) -> egui::FontId {
    fastframe_fonts::Weight::SemiBold.font_id(size)
}

pub fn bold(size: f32) -> egui::FontId {
    fastframe_fonts::Weight::Bold.font_id(size)
}

/// How light letters on a dark ground take their coverage on Windows.
const LIGHT_ON_DARK: egui::epaint::FontColorTransferFunction =
    egui::epaint::FontColorTransferFunction::Gamma(0.80);

/// How the desktop renders text, read once per process.
///
/// Tests use the platform's default instead of asking the desktop, so they
/// neither wait on D-Bus nor depend on the machine's settings.
pub fn text_rendering() -> fastframe_text::TextRendering {
    static RENDERING: std::sync::OnceLock<fastframe_text::TextRendering> =
        std::sync::OnceLock::new();
    *RENDERING.get_or_init(|| {
        let mut rendering = if cfg!(test) {
            fastframe_text::TextRendering::platform_default()
        } else {
            fastframe_text::detect()
        };
        // egui's own dark curve smears small letters; see `apply_to_style`.
        if cfg!(windows) {
            rendering.coverage = fastframe_text::Coverage::Linear;
        }
        rendering
    })
}

/// Install fonts, icons, and the base style once.
pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    egui_extras::install_image_loaders(ctx);
    fastframe_icons::install::<Icon>(ctx);
    fastframe_titlebar::install(ctx);
    // Keep embedded SVG UI icon textures cached across hover
    // transitions instead of letting egui's default loader evict secondary
    // icon sizes every pass (which re-rasterises with resvg and re-uploads
    // GPU textures on every row hover).
    ctx.add_texture_loader(std::sync::Arc::new(SvgIconTextureLoader::default()));
    // Colour emoji over every text egui draws (see `crate::emoji`).
    ctx.add_plugin(fastframe_emoji::EmojiPlugin::default());
}

struct SvgVariant {
    hint: egui::load::SizeHint,
    options: egui::TextureOptions,
    size: Vec2,
    handle: egui::TextureHandle,
    last_use: u64,
}

const SVG_CACHE_BYTES: usize = 4 * 1024 * 1024;
const SVG_CACHE_COUNT: usize = 512;

#[derive(Default)]
struct SvgCacheMap {
    by_uri: std::collections::HashMap<String, Vec<SvgVariant>>,
    count: usize,
    bytes: usize,
    clock: u64,
}

impl SvgCacheMap {
    fn get(
        &mut self,
        uri: &str,
        hint: egui::load::SizeHint,
        options: egui::TextureOptions,
    ) -> Option<egui::load::SizedTexture> {
        let item = self
            .by_uri
            .get_mut(uri)?
            .iter_mut()
            .find(|v| v.hint == hint && v.options == options)?;
        self.clock += 1;
        item.last_use = self.clock;
        Some(egui::load::SizedTexture::new(item.handle.id(), item.size))
    }

    fn insert(&mut self, uri: &str, mut item: SvgVariant) {
        self.clock += 1;
        item.last_use = self.clock;
        self.bytes += item.handle.byte_size();
        let variants = self.by_uri.entry(uri.to_owned()).or_default();
        if let Some(existing) = variants
            .iter_mut()
            .find(|v| v.hint == item.hint && v.options == item.options)
        {
            self.bytes -= existing.handle.byte_size();
            *existing = item;
        } else {
            variants.push(item);
            self.count += 1;
        }
        // Only scan on overflow. Hits need neither a key clone nor a timer.
        while self.count > SVG_CACHE_COUNT || self.bytes > SVG_CACHE_BYTES {
            let Some((key, index, _)) = self
                .by_uri
                .iter()
                .flat_map(|(key, group)| {
                    group
                        .iter()
                        .enumerate()
                        .map(move |(i, v)| (key, i, v.last_use))
                })
                .min_by_key(|(_, _, last)| *last)
            else {
                break;
            };
            let key = key.clone();
            let group = self.by_uri.get_mut(&key).unwrap();
            self.bytes -= group.swap_remove(index).handle.byte_size();
            self.count -= 1;
            if group.is_empty() {
                self.by_uri.remove(&key);
            }
        }
    }
}

#[derive(Default)]
struct SvgIconTextureLoader {
    cache: std::sync::Mutex<SvgCacheMap>,
}

impl egui::load::TextureLoader for SvgIconTextureLoader {
    fn id(&self) -> &str {
        concat!(module_path!(), "::SvgIconTextureLoader")
    }

    fn load(
        &self,
        ctx: &egui::Context,
        uri: &str,
        texture_options: egui::TextureOptions,
        size_hint: egui::load::SizeHint,
    ) -> egui::load::TextureLoadResult {
        if !(uri.starts_with("bytes://") && uri.ends_with(".svg")) {
            return Err(egui::load::LoadError::NotSupported);
        }
        if let Ok(mut guard) = self.cache.lock()
            && let Some(texture) = guard.get(uri, size_hint, texture_options)
        {
            return Ok(egui::load::TexturePoll::Ready { texture });
        }
        match ctx.try_load_image(uri, size_hint)? {
            egui::load::ImagePoll::Pending { size } => {
                Ok(egui::load::TexturePoll::Pending { size })
            }
            egui::load::ImagePoll::Ready { image } => {
                if image.pixels().len() > SVG_CACHE_BYTES / size_of::<Color32>() {
                    // Leave oversized illustrations to the normal texture loader.
                    return Err(egui::load::LoadError::NotSupported);
                }
                let source_size = image.source_size();
                let handle = ctx.load_texture(uri, image, texture_options);
                // The texture delta owns the pixels until upload. Keep the SVG
                // source and cached handles, not a second raster for every size.
                crate::images::forget_decoded(ctx, uri);
                let texture = egui::load::SizedTexture::new(handle.id(), source_size);
                if let Ok(mut guard) = self.cache.lock() {
                    guard.insert(
                        uri,
                        SvgVariant {
                            hint: size_hint,
                            options: texture_options,
                            size: source_size,
                            handle,
                            last_use: 0,
                        },
                    );
                }
                Ok(egui::load::TexturePoll::Ready { texture })
            }
        }
    }

    fn forget(&self, uri: &str) {
        if let Ok(mut guard) = self.cache.lock()
            && let Some(removed) = guard.by_uri.remove(uri)
        {
            guard.count -= removed.len();
            guard.bytes -= removed.iter().map(|v| v.handle.byte_size()).sum::<usize>();
        }
    }

    fn forget_all(&self) {
        if let Ok(mut guard) = self.cache.lock() {
            *guard = SvgCacheMap::default();
        }
    }

    fn byte_size(&self) -> usize {
        self.cache.lock().map_or(0, |guard| guard.bytes)
    }
}

/// Applies the palette to egui's own widgets so dialogs, menus, and text
/// fields agree with the custom views.
pub fn apply(ctx: &egui::Context, palette: &Palette) {
    let mut style = (*ctx.global_style()).clone();
    apply_to_style(&mut style, palette);
    ctx.set_global_style(style);
    crate::look::apply(ctx, palette);
}

/// Applies a palette to this view and children without changing global style.
pub fn apply_local(ui: &mut egui::Ui, palette: &Palette) {
    apply_to_style(ui.style_mut(), palette);
}

fn apply_to_style(style: &mut egui::Style, palette: &Palette) {
    let visuals = &mut style.visuals;
    *visuals = if palette.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.dark_mode = palette.dark;
    text_rendering().apply_to_visuals(visuals);
    // Light letters on a dark ground look thinner than they are. This gives
    // them back their weight and keeps their edges.
    if cfg!(windows) && palette.dark {
        visuals.text_options.color_transfer_function = LIGHT_ON_DARK;
    }
    visuals.panel_fill = palette.panel;
    let panel = popover_frame(palette.overlay, palette.outline, palette.text);
    visuals.window_fill = panel.fill;
    visuals.extreme_bg_color = palette.surface;
    visuals.faint_bg_color = palette.surface;
    visuals.code.bg_color = palette.surface;
    visuals.override_text_color = Some(palette.text);
    visuals.weak_text_color = Some(palette.secondary);
    visuals.hyperlink_color = palette.text;
    visuals.selection.bg_fill = palette.accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0, palette.accent);
    visuals.window_stroke = panel.stroke;
    visuals.window_corner_radius = panel.corner_radius;
    visuals.menu_corner_radius = panel.corner_radius;
    visuals.window_shadow = panel.shadow;
    visuals.popup_shadow = panel.shadow;
    let corner = CornerRadius::same(RADIUS_SMALL + 2);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = corner;
        widget.bg_stroke = Stroke::NONE;
        widget.fg_stroke = Stroke::new(1.0, palette.text);
        widget.expansion = 0.0;
    }
    visuals.widgets.noninteractive.corner_radius = corner;
    visuals.widgets.noninteractive.bg_fill = palette.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.outline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.text);
    visuals.widgets.inactive.bg_fill = palette.surface;
    visuals.widgets.inactive.weak_bg_fill = palette.surface;
    visuals.widgets.hovered.bg_fill = palette.surface_hover;
    visuals.widgets.hovered.weak_bg_fill = palette.surface_hover;
    visuals.widgets.active.bg_fill = palette.surface_active;
    visuals.widgets.active.weak_bg_fill = palette.surface_active;
    visuals.widgets.open.bg_fill = palette.surface_hover;
    visuals.widgets.open.weak_bg_fill = palette.surface_hover;
    visuals.text_cursor.stroke = Stroke::new(2.0, palette.accent);
    visuals.grid.striped = false;
    visuals.table.striped = false;
    visuals.slider_trailing_fill = true;
    visuals.handle_shape = egui::style::HandleShape::Circle;

    use egui::FontFamily::{Monospace, Proportional};
    use egui::{FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Small, FontId::new(12.0, Proportional)),
        (TextStyle::Body, FontId::new(14.0, Proportional)),
        (TextStyle::Button, FontId::new(14.0, Proportional)),
        (TextStyle::Heading, FontId::new(22.0, Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, Monospace)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size = Vec2::new(40.0, 28.0);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 8.0,
        floating_width: 6.0,
        floating_allocated_width: 0.0,
        handle_min_length: 28.0,
        bar_inner_margin: 3.0,
        bar_outer_margin: 2.0,
        dormant_background_opacity: 0.0,
        dormant_handle_opacity: 0.0,
        active_background_opacity: 0.0,
        active_handle_opacity: 0.55,
        interact_handle_opacity: 0.85,
        foreground_color: true,
        ..egui::style::ScrollStyle::floating()
    };
    style.interaction.selectable_labels = false;
    style.interaction.tooltip_delay = 0.4;
    style.animation_time = crate::motion::ANIMATION_TIME;
    style.url_in_tooltip = false;
}

/// Keep emoji ahead of the installed script fallbacks at every weight.
fn install_fonts(ctx: &egui::Context) {
    let emoji = egui::FontData::from_static(include_bytes!("../assets/fonts/NotoEmoji.ttf"));
    // Inter on every system: the same letters, and figures of one width, so a
    // running clock never trembles.
    let mut fonts = fastframe_fonts::FontSetup::default()
        .primary(fastframe_fonts::Primary::Inter)
        .companion("noto_emoji", std::sync::Arc::new(emoji))
        .definitions();
    // Small words want the open text cut, headings the tight display cut.
    for (weight, size) in [
        (fastframe_fonts::Weight::Regular, 18.0),
        (fastframe_fonts::Weight::Medium, 18.0),
        (fastframe_fonts::Weight::SemiBold, 24.0),
        (fastframe_fonts::Weight::Bold, 32.0),
    ] {
        if let Some(data) = fonts.font_data.get_mut(weight.name()) {
            std::sync::Arc::make_mut(data).tweak.coords =
                egui::epaint::text::VariationCoords::new([
                    (b"wght", weight.value()),
                    (b"opsz", size),
                ]);
            // The bundled Inter gives the hyphen a figure's width. One of its
            // own width goes ahead of it, from the same face.
            let mut hyphen =
                egui::FontData::from_static(include_bytes!("../assets/fonts/InterHyphen.ttf"));
            hyphen.tweak = data.tweak.clone();
            let name = format!("{}-hyphen", weight.name());
            fonts
                .font_data
                .insert(name.clone(), std::sync::Arc::new(hyphen));
            if let Some(family) = fonts.families.get_mut(&weight.family()) {
                family.insert(0, name);
            }
        }
    }
    text_rendering().apply_to(&mut fonts);
    ctx.set_fonts(fonts);
}

fastframe_icons::icons! {
    /// Every icon the interface draws. The shared Lucide icons come from
    /// fastframe-icons; the rest are Rustifly's own files.
    pub enum Icon {
        prefix: "rustifly-icon-",
        directory: "../assets/icons/",
        ArrowLeft => lucide "arrow-left",
        ArrowRight => "arrow-right",
        AudioLines => "audio-lines",
        BadgeCheck => "badge-check",
        Bookmark => "bookmark",
        BookmarkFilled => "bookmark-filled",
        Car => "car",
        Cast => "cast",
        Check => lucide "check",
        ChevronDown => lucide "chevron-down",
        ChevronLeft => lucide "chevron-left",
        ChevronRight => lucide "chevron-right",
        ChevronUp => lucide "chevron-up",
        CircleAlert => lucide "circle-alert",
        CircleCheck => lucide "circle-check",
        CirclePlay => "circle-play",
        CirclePlus => "circle-plus",
        CircleX => lucide "circle-x",
        Clock => lucide "clock",
        Compass => "compass",
        Copy => lucide "copy",
        Disc => "disc-3",
        Storage => "storage",
        Ellipsis => lucide "ellipsis",
        Expand => "expand",
        Eye => "eye",
        EyeOff => "eye-off",
        ExternalLink => lucide "external-link",
        Gamepad => "gamepad-2",
        Globe => "globe",
        GripVertical => "grip-vertical",
        Headphones => "headphones",
        Heart => "heart",
        HeartFilled => "heart-filled",
        House => "house",
        HouseActive => "house-active",
        Info => lucide "info",
        Laptop => "laptop",
        Library => "library",
        LayoutGrid => "layout-grid",
        LayoutList => "layout-list",
        ListEnd => "list-end",
        ListMusic => "list-music",
        ListPlus => "list-plus",
        ListVideo => "list-video",
        Loader => "loader-circle",
        Lock => lucide "lock",
        LogOut => lucide "log-out",
        Mic => "lyrics",
        Minus => lucide "minus",
        Monitor => lucide "monitor",
        Moon => lucide "moon",
        Music => "music",
        Pause => lucide "pause",
        PauseFilled => "pause-filled",
        PanelLeft => lucide "panel-left",
        PictureInPicture => "picture-in-picture",
        Pin => lucide "pin",
        PinOff => lucide "pin-off",
        Pencil => lucide "pencil",
        Play => lucide "play",
        PlayFilled => "play-filled",
        Plus => lucide "plus",
        Radio => "radio",
        Refresh => lucide "refresh-cw",
        Repeat => "repeat",
        Repeat1 => "repeat-1",
        Search => lucide "search",
        Settings => lucide "settings",
        Shrink => "shrink",
        Shuffle => "shuffle",
        SkipBack => "skip-back",
        SkipBackFilled => "skip-back-filled",
        SkipForward => "skip-forward",
        SkipForwardFilled => "skip-forward-filled",
        Smartphone => lucide "smartphone",
        Dj => "dj",
        Appearance => "appearance",
        Dice => "dice",
        Sliders => "sliders",
        Speaker => "speaker",
        Square => "square",
        SquarePen => lucide "square-pen",
        Sun => lucide "sun",
        Tablet => "tablet",
        Trash => lucide "trash-2",
        TrendingUp => "trending-up",
        Tv => "tv",
        User => lucide "user",
        Users => lucide "users",
        Volume => "volume",
        Volume1 => "volume-1",
        Volume2 => "volume-2",
        VolumeX => "volume-x",
        Watch => "watch",
        WifiOff => "wifi-off",
        X => lucide "x",
        Zap => "zap",
    }
}

pub fn volume_icon(percent: u8) -> Icon {
    match percent {
        0 => Icon::VolumeX,
        1..=33 => Icon::Volume,
        34..=66 => Icon::Volume1,
        _ => Icon::Volume2,
    }
}

/// A static icon.
pub fn icon(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) -> Response {
    ui.add(icon.image(color, size))
}

/// Paints an icon centred in `rect` without allocating space.
pub fn paint_icon(ui: &egui::Ui, icon: Icon, rect: egui::Rect, size: f32, color: Color32) {
    let icon_rect = egui::Rect::from_center_size(
        rect.center() + play_glyph_offset(icon, size),
        Vec2::splat(size),
    );
    icon.image(color, size).paint_at(ui, icon_rect);
}

/// Make keyboard focus visible without changing the control's layout.
pub fn focus_ring(ui: &egui::Ui, response: &Response) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            4.0,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Outside,
        );
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
}

/// The padding [`icon_button`] keeps around its glyph on every side. A
/// caller that places an icon button inside a fixed box must give the box
/// at least `size + ICON_BUTTON_PAD`: in a tighter one, egui clamps the
/// centered layout to the box's top edge and the glyph lands off-center.
pub const ICON_BUTTON_PAD: f32 = 12.0;

/// A frameless icon control whose colour lifts on hover: a fastframe-ui
/// icon-only button drawn with fastframe-ui's `FramelessIcon` (or
/// [`crate::look::PlayIconStyle`] for a play triangle), at the control size
/// nearest `size + ICON_BUTTON_PAD`.
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    size: f32,
    color: Color32,
    hover: Color32,
    tooltip: &str,
) -> Response {
    // A hidden row button (a song row's heart and More off hover) keeps its
    // place, focus and name but paints nothing anyway.
    let hidden = ui.opacity() == 0.0;
    let ctx = ui.ctx().clone();
    let response = show_icon_button(&ctx, icon, size, color, hover, hidden, |button| {
        ui.add(button)
    });
    name_icon_button(ui, response, tooltip)
}

/// An [`icon_button`] drawn at its own size centred in `rect`, without a
/// place in `ui`'s layout or a Ui of its own, and sensed as `id`: for a
/// button in a table's painted cell. `hidden` keeps its place, focus and
/// name but paints nothing, where `icon_button` reads that from `ui`'s
/// opacity.
#[allow(
    clippy::too_many_arguments,
    reason = "icon_button's own arguments and where to draw it"
)]
pub fn icon_button_at(
    ui: &egui::Ui,
    id: egui::Id,
    rect: Rect,
    icon: Icon,
    size: f32,
    color: Color32,
    hover: Color32,
    hidden: bool,
    tooltip: &str,
) -> Response {
    let response = show_icon_button(ui.ctx(), icon, size, color, hover, hidden, |button| {
        button.show_at(ui, id, rect)
    });
    name_icon_button(ui, response, tooltip)
}

/// An [`icon_button`] in `cell`, as it is in a centred, justified child Ui
/// over the cell, without that Ui: it senses the whole cell, as `id`, and
/// paints at its own size in the middle. `hidden` as [`icon_button_at`].
#[allow(
    clippy::too_many_arguments,
    reason = "icon_button's own arguments and where to draw it"
)]
pub fn icon_button_in_cell(
    ui: &egui::Ui,
    id: egui::Id,
    cell: Rect,
    icon: Icon,
    size: f32,
    color: Color32,
    hover: Color32,
    hidden: bool,
    tooltip: &str,
) -> Response {
    let response = show_icon_button(ui.ctx(), icon, size, color, hover, hidden, |button| {
        button.show_in_cell(ui, id, cell)
    });
    name_icon_button(ui, response, tooltip)
}

/// Builds an icon button and hands it to `show`.
fn show_icon_button(
    ctx: &egui::Context,
    icon: Icon,
    size: f32,
    color: Color32,
    hover: Color32,
    hidden: bool,
    show: impl FnOnce(fastframe_ui::Button<'_>) -> Response,
) -> Response {
    // The control's height for its size: a bare icon button that names
    // its icon size and no height would be the icon and the size's padding
    // round it, 46 points rather than 38 for a 26-point icon.
    let control = crate::look::size_for(size + ICON_BUTTON_PAD);
    let height = icon_button_side(ctx, size);
    let button = fastframe_ui::Button::icon_only(icon.image(Color32::WHITE, size))
        .size(control)
        .height(height)
        .icon_size(size);
    let frameless = play_glyph_offset(icon, size) == Vec2::ZERO;
    if frameless && hidden {
        // Hidden, it would paint nothing anyway: skip loading its icon,
        // which every row would pay every frame.
        show(button.style(&Unpainted))
    } else {
        let style = crate::look::PlayIconStyle {
            icon,
            size,
            color,
            hover,
        };
        show(button.style(&style))
    }
}

/// Names an icon button by its tooltip and shows the tooltip.
fn name_icon_button(ui: &egui::Ui, response: Response, tooltip: &str) -> Response {
    // fastframe-ui names an icon-only button by its label, which it has none of.
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tooltip));
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// The side of the square `icon_button` draws for a `size`-point icon:
/// its control size's height.
pub fn icon_button_side(ctx: &egui::Context, size: f32) -> f32 {
    let control = crate::look::size_for(size + ICON_BUTTON_PAD);
    fastframe_ui::tokens(ctx).shape.controls.heights[control]
}

/// The style of an icon button drawn at zero opacity, which would paint
/// nothing: it lays out as `FramelessIcon` does.
struct Unpainted;

impl fastframe_ui::ButtonStyle for Unpainted {
    fn paint(&self, _ui: &egui::Ui, _button: &fastframe_ui::ButtonConfiguration<'_>) {}

    fn fits_icon(&self) -> bool {
        true
    }
}

/// Horizontal offset that optically centers play triangles.
///
/// Lucide includes a 1/24-width shift; a measured 3% shift centers the icon at
/// Rustifly's sizes. Use this everywhere instead of per-call adjustments.
pub fn play_glyph_offset(icon: Icon, icon_size: f32) -> Vec2 {
    if matches!(icon, Icon::PlayFilled | Icon::Play) {
        Vec2::new(icon_size * (0.03 - 1.0 / 24.0), 0.0)
    } else {
        Vec2::ZERO
    }
}

/// Rasterise the shared app icon once at each physical size.
pub fn logo(ui: &egui::Ui, center: egui::Pos2, diameter: f32) {
    let ppp = ui.ctx().pixels_per_point();
    let pixels = (diameter * ppp).round() as usize + 4;
    let id = egui::Id::unique(("rustifly-logo", pixels));
    let texture = ui
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [pixels, pixels],
                &crate::util::app_icon_rgba(pixels),
            );
            let texture =
                ui.ctx()
                    .load_texture("rustifly-logo", image, egui::TextureOptions::LINEAR);
            ui.ctx()
                .data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        });
    let side = pixels as f32 / ppp;
    let rect = egui::Rect::from_center_size(center, Vec2::splat(side));
    ui.painter().image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

pub fn circle_button(
    ui: &mut egui::Ui,
    icon: Icon,
    diameter: f32,
    fill: Color32,
    fill_hover: Color32,
    icon_color: Color32,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    paint_circle_button(
        ui, rect, response, icon, diameter, fill, fill_hover, icon_color, tooltip,
    )
}

/// Animate only the paint. The hit target and neighbouring controls never move.
pub fn button_feedback(ui: &egui::Ui, response: &Response) -> (f32, f32) {
    let active = response.enabled() && (response.hovered() || response.has_focus());
    let down = response.enabled() && response.is_pointer_button_down_on();
    crate::look::feedback(ui, response.id, active, down)
}

pub fn feedback_size(ui: &egui::Ui, size: f32, hover: f32, down: f32) -> f32 {
    if crate::motion::reduced(ui.ctx()) {
        size
    } else {
        size * (1.0 + 0.065 * hover - 0.14 * down)
    }
}

/// Shared row feedback. With no interaction a selected row keeps its own surface.
pub fn row_feedback(ui: &egui::Ui, response: &Response, palette: &Palette, selected: bool) {
    if !ui.is_rect_visible(response.rect) {
        return;
    }
    let (hover, down) = button_feedback(ui, response);
    if selected || hover > 0.0 || down > 0.0 {
        let base = if selected {
            palette.surface
        } else {
            Color32::TRANSPARENT
        };
        let fill = base
            .lerp_to_gamma(palette.surface_hover, hover)
            .lerp_to_gamma(palette.accent, 0.16 * down);
        ui.painter()
            .rect_filled(response.rect, crate::look::CORNER, fill);
    }
}

pub fn link_feedback(ui: &egui::Ui, response: &Response, color: Color32) {
    let (hover, down) = button_feedback(ui, response);
    if hover > 0.0 {
        let rect = response.rect;
        let y = rect.bottom() - 1.0;
        ui.painter().hline(
            rect.x_range(),
            y,
            Stroke::new(1.0 + down, color.gamma_multiply(hover)),
        );
    }
}

/// Keep native selection, wrapping and keyboard behaviour while easing the row fill.
pub fn choice<'a>(ui: &mut egui::Ui, chosen: bool, label: impl egui::IntoAtoms<'a>) -> Response {
    let below = ui.painter().add(egui::Shape::Noop);
    let response = ui.add(
        egui::Button::selectable(chosen, label)
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE),
    );
    if ui.is_rect_visible(response.rect) {
        let (hover, down) = button_feedback(ui, &response);
        let accent = ui.visuals().selection.stroke.color;
        let strength = if chosen { 0.18 } else { 0.0 } + hover * 0.12 + down * 0.13;
        if strength > 0.0 {
            ui.painter().set(
                below,
                egui::Shape::rect_filled(
                    response.rect,
                    crate::look::CORNER,
                    accent.gamma_multiply(strength),
                ),
            );
        }
        focus_ring(ui, &response);
    }
    response
}

pub fn step_button(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    enabled: bool,
    label: &str,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        icon_button(ui, icon, 16.0, p.secondary, p.text, label)
    })
    .inner
}

/// The main play button of a page, which says what it does.
pub fn play_pill(
    ui: &mut egui::Ui,
    palette: &Palette,
    playing: bool,
    play: &str,
    pause: &str,
    pending: Option<&str>,
) -> Response {
    const HEIGHT: f32 = 42.0;
    const GLYPH: f32 = 15.0;
    // Keep the entire action row in place through play, buffering and pause.
    let layout = |label: &str| {
        ui.painter()
            .layout_no_wrap(label.to_owned(), semibold(14.5), palette.window)
    };
    let play_text = layout(play);
    let pause_text = layout(pause);
    let width = play_text.size().x.max(pause_text.size().x);
    let (label, text) = if playing {
        (pause, pause_text)
    } else {
        (play, play_text)
    };
    let size = egui::vec2(width + GLYPH + 46.0, HEIGHT);
    let sense = if pending.is_some() {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| match pending {
        Some(status) => {
            egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, ui.is_enabled(), status)
        }
        None => egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label),
    });
    if ui.is_rect_visible(rect) {
        let (hover, down) = button_feedback(ui, &response);
        let travel = if crate::motion::reduced(ui.ctx()) {
            0.0
        } else {
            hover - 1.7 * down
        };
        let rect = rect.translate(egui::vec2(0.0, -travel * 1.5));
        let surface = rect.expand2(egui::vec2(2.0, 0.75) * travel);
        let fill = palette
            .text
            .lerp_to_gamma(palette.text_hover(), hover)
            .lerp_to_gamma(palette.accent, 0.13 * hover + 0.16 * down);
        if travel > 0.0 {
            let shadow = egui::epaint::Shadow {
                offset: [0, 4],
                blur: 12,
                spread: 0,
                color: palette.shadow.gamma_multiply(travel),
            };
            ui.painter()
                .add(shadow.as_shape(surface, CornerRadius::same(9)));
        }
        ui.painter()
            .rect_filled(surface, crate::look::CORNER + 2.0 * hover, fill);
        let left = rect.left() + 18.0 + (width - text.size().x) * 0.5;
        let center = egui::pos2(left + GLYPH / 2.0, rect.center().y);
        let pause = crate::motion::glide(
            ui.ctx(),
            response.id.with("morph"),
            if playing { 1.0 } else { 0.0 },
            0.19,
        );
        let busy = if pending.is_none() {
            0.0
        } else if crate::motion::reduced(ui.ctx()) {
            1.0
        } else {
            spinner_strength(ui.ctx(), response.id.with("spinner-strength"))
        };
        if busy < 1.0 {
            transport_glyph(
                ui.painter(),
                center,
                GLYPH + travel * 2.0,
                palette.window.gamma_multiply(1.0 - busy),
                pause,
            );
        }
        if pending.is_some() {
            let rect = Rect::from_center_size(center, Vec2::splat(GLYPH + 1.0));
            paint_spinner(
                ui,
                rect,
                palette.window.gamma_multiply(busy),
                [6_500, 14_000],
            );
        }
        ui.painter().galley(
            egui::pos2(left + GLYPH + 10.0, rect.center().y - text.size().y / 2.0),
            text,
            palette.window,
        );
    }
    focus_ring(ui, &response);
    if let Some(status) = pending {
        response.on_hover_text(status)
    } else {
        response
    }
}

/// An [`icon_button`] whose surface shows under the pointer, for the actions
/// beside a page's play button.
pub fn pane_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    color: Color32,
    hover: Color32,
    tooltip: &str,
) -> Response {
    let below = ui.painter().add(egui::Shape::Noop);
    let response = icon_button(ui, icon, 21.0, color, hover, tooltip);
    let over = ui
        .ctx()
        .animate_bool(response.id.with("pane-hover"), response.hovered());
    ui.painter().set(
        below,
        egui::Shape::rect_filled(
            Rect::from_center_size(response.rect.center(), Vec2::splat(42.0)),
            crate::look::CORNER,
            palette.surface_hover.gamma_multiply(over),
        ),
    );
    response
}

/// A [`circle_button`] in `cell`, as it is in a centred, justified child Ui
/// over the cell, without that Ui: it senses the whole cell, as `id`, and
/// paints at `diameter` in the middle.
#[allow(
    clippy::too_many_arguments,
    reason = "circle_button's own arguments and where to draw it"
)]
pub fn circle_button_in_cell(
    ui: &egui::Ui,
    id: egui::Id,
    cell: Rect,
    icon: Icon,
    diameter: f32,
    fill: Color32,
    fill_hover: Color32,
    icon_color: Color32,
    tooltip: &str,
) -> Response {
    use egui::emath::GuiRounding as _;
    let cell = cell.round_ui();
    let rect = egui::Align2::CENTER_CENTER
        .align_size_within_rect(Vec2::splat(diameter), cell)
        .round_ui();
    let response = ui.interact(cell, id, Sense::click());
    paint_circle_button(
        ui, rect, response, icon, diameter, fill, fill_hover, icon_color, tooltip,
    )
}

/// Names and paints a circle button at `rect`, sensed by `response`.
#[allow(
    clippy::too_many_arguments,
    reason = "circle_button's own arguments and where it landed"
)]
fn paint_circle_button(
    ui: &egui::Ui,
    rect: Rect,
    response: Response,
    icon: Icon,
    diameter: f32,
    fill: Color32,
    fill_hover: Color32,
    icon_color: Color32,
    tooltip: &str,
) -> Response {
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tooltip));
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        let near = ctx.animate_bool(response.id.with("disc-hover"), response.hovered());
        // It gives under the finger and comes back up.
        let down = ctx.animate_bool_with_time(
            response.id.with("disc-down"),
            response.is_pointer_button_down_on(),
            0.07,
        );
        let radius = diameter / 2.0 * (1.0 + 0.05 * near - 0.08 * down);
        let fill = fill.lerp_to_gamma(fill_hover, near);
        let center = rect.center() + egui::vec2(0.0, down - near);
        ui.painter().circle_filled(center, radius, fill);
        let icon_size = radius * 0.92;
        if matches!(icon, Icon::PlayFilled | Icon::PauseFilled) {
            let pause = crate::motion::glide(
                ctx,
                response.id.with("morph"),
                if icon == Icon::PauseFilled { 1.0 } else { 0.0 },
                0.19,
            );
            transport_glyph(ui.painter(), center, icon_size, icon_color, pause);
        } else {
            icon.image(icon_color, icon_size)
                .paint_at(ui, Rect::from_center_size(center, Vec2::splat(icon_size)));
        }
    }
    focus_ring(ui, &response);
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// The two halves of a play triangle separate into pause bars.
fn transport_glyph(
    painter: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    ink: Color32,
    pause: f32,
) {
    let transition = pause * pause * (3.0 - 2.0 * pause);
    for (x0, x1, h0, h1, left, right) in [
        (-0.33, 0.04, 0.43, 0.225, -0.35, -0.09),
        (0.04, 0.45, 0.225, 0.005, 0.09, 0.35),
    ] {
        let corner = |x: f32, y: f32, target: f32, sign: f32| {
            let a = egui::vec2(x, y * sign);
            let b = egui::vec2(target, 0.41 * sign);
            center + (a + (b - a) * transition) * size
        };
        let vertices = vec![
            corner(x0, h0, left, -1.0),
            corner(x1, h1, right, -1.0),
            corner(x1, h1, right, 1.0),
            corner(x0, h0, left, 1.0),
        ];
        painter.add(egui::Shape::convex_polygon(
            vertices,
            ink,
            egui::Stroke::new(0.8, ink),
        ));
    }
}

/// A disc the size of a [`circle_button`] whose icon is replaced by a
/// spinner: the pressed play button itself shows that Spotify is reacting.
///
/// The arc fades in over [`crate::motion::ANIMATION_TIME`], so an answer that
/// comes in a frame or two leaves only a faint trace instead of a dark arc
/// flashing across the disc. It is gone the frame the button returns.
pub fn circle_spinner(
    ui: &mut egui::Ui,
    diameter: f32,
    fill: Color32,
    spin: Color32,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, ui.is_enabled(), tooltip)
    });
    let strength = spinner_strength(ui.ctx(), response.id.with("spinner-strength"));
    if ui.is_rect_visible(rect) {
        ui.painter()
            .circle_filled(rect.center(), diameter / 2.0, fill);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(
            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
        ));
        spinner(&mut child, diameter * 0.55, spin.gamma_multiply(strength));
    }
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// How strongly the spinner kept under `id` is drawn, from 0 on the frame it
/// first shows to 1 after [`crate::motion::ANIMATION_TIME`]. A spinner
/// missing for a frame starts over, so each wait fades in its own arc.
fn spinner_strength(ctx: &egui::Context, id: egui::Id) -> f32 {
    let now = ctx.input(|input| input.time);
    let frame = ctx.cumulative_frame_nr();
    let started = ctx
        .data(|data| data.get_temp::<(f64, u64)>(id))
        .filter(|(_, seen)| frame.saturating_sub(*seen) <= 1)
        .map_or(now, |(started, _)| started);
    ctx.data_mut(|data| data.insert_temp(id, (started, frame)));
    ((now - started) / f64::from(crate::motion::ANIMATION_TIME)).clamp(0.0, 1.0) as f32
}

/// A text button: light for the primary action, a quiet surface otherwise.
pub fn pill_button(ui: &mut egui::Ui, _palette: &Palette, label: &str, primary: bool) -> Response {
    let role = if primary {
        fastframe_ui::ButtonRole::Primary
    } else {
        fastframe_ui::ButtonRole::default()
    };
    ui.add(
        fastframe_ui::Button::new(label)
            .role(role)
            .size(fastframe_ui::Size::Medium)
            .style(&crate::look::FIRM),
    )
}

/// A muted button with an icon and label, for row and header actions.
pub fn soft_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Option<Icon>,
    label: &str,
    active: bool,
) -> Response {
    let _ = palette;
    let mut button = fastframe_ui::Button::new(label)
        .selected(active)
        .size(fastframe_ui::Size::Small)
        .style(&crate::look::SOFT);
    if let Some(icon) = icon {
        button = button.icon(icon.image(Color32::WHITE, 15.0));
    }
    ui.add(button)
}

/// One of a row of views: words alone, on a surface once chosen.
pub fn tab_button(ui: &mut egui::Ui, icon: Option<Icon>, label: &str, chosen: bool) -> Response {
    let mut button = fastframe_ui::Button::new(label)
        .selected(chosen)
        .size(fastframe_ui::Size::Small)
        .style(&crate::look::TAB);
    if let Some(icon) = icon {
        button = button.icon(icon.image(Color32::WHITE, 15.0));
    }
    ui.add(button)
}

/// Fullscreen lyrics always draw on a dark surface, even with a light app theme.
pub(crate) fn overlay_tab(ui: &mut egui::Ui, label: &str, chosen: bool) -> Response {
    ui.add(
        fastframe_ui::Button::new(label)
            .selected(chosen)
            .size(fastframe_ui::Size::Small)
            .style(&crate::look::OVERLAY_TAB),
    )
}

/// A [`soft_button`] whose icon turns into a cross on hover, allowing the
/// entry to be dismissed. The returned flag reports clicks on that cross.
pub fn soft_button_dismiss(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    label: &str,
) -> (Response, bool) {
    soft_button_inner(ui, palette, icon, label)
}

/// The width `soft_button` gives a button without an icon, for laying out
/// a row of them before drawing it.
pub fn soft_button_width(ui: &egui::Ui, label: &str) -> f32 {
    let galley = crate::bidi::layout_line(ui.painter(), label, medium(13.0), Color32::WHITE);
    galley.size().x + 24.0
}

/// fastframe-ui's buttons have no icon that turns into a dismiss cross
/// of its own, so this one is still drawn here.
fn soft_button_inner(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    label: &str,
) -> (Response, bool) {
    let icon = Some(icon);
    let active = false;
    let dismissible = true;
    let font = medium(13.0);
    let color = if active { palette.window } else { palette.text };
    let galley = crate::bidi::layout_line(ui.painter(), label, font, color);
    let icon_size = 15.0;
    let icon_width = if icon.is_some() { icon_size + 6.0 } else { 0.0 };
    let padding = Vec2::new(12.0, 7.0);
    let size = Vec2::new(galley.size().x + icon_width, galley.size().y) + padding * 2.0;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + padding.x + icon_size / 2.0, rect.center().y),
        Vec2::splat(icon_size),
    );
    // Claimed after the button, so the cross sits on top and keeps its own click.
    let dismiss = (dismissible && icon.is_some()).then(|| {
        let dismiss = ui.interact(
            icon_rect.expand(3.0),
            response.id.with("dismiss"),
            Sense::click(),
        );
        dismiss.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                ui.is_enabled(),
                format!("Remove {label}"),
            )
        });
        dismiss
    });
    let dismissed = dismiss.as_ref().is_some_and(Response::clicked);
    let over_dismiss = dismiss
        .as_ref()
        .is_some_and(|dismiss| dismiss.hovered() || dismiss.has_focus());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered() || over_dismiss;
        let fill = if active {
            palette.text
        } else if hovered {
            palette.surface_hover
        } else {
            palette.surface
        };
        ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
        let mut x = rect.left() + padding.x;
        if let Some(icon) = icon {
            let icon = if dismiss.is_some() && hovered {
                Icon::X
            } else {
                icon
            };
            icon.image(color, icon_size).paint_at(ui, icon_rect);
            x += icon_width;
        }
        let pos = egui::pos2(x, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(pos, galley, color);
    }
    focus_ring(ui, &response);
    if let Some(dismiss) = dismiss {
        focus_ring(ui, &dismiss);
    }
    (response, dismissed)
}

/// Asks for the next frame `interval` from now, for animations that mean to
/// run slower than the display. Since 0.37 egui keeps the whole delay
/// instead of taking one predicted frame off it.
pub fn repaint_after(ctx: &egui::Context, interval: std::time::Duration) {
    ctx.request_repaint_after(interval);
}

/// Asks for a moving part's next frame at `rate` frames a second, from
/// [`crate::power::motion_fps`]: 0 is the display's own rate, and `None`
/// asks for nothing, since nobody can see it.
pub fn motion_frame(ctx: &egui::Context, rate: Option<u32>) {
    let Some(rate) = rate else {
        return;
    };
    if rate == 0 {
        // The display paces it, through the vsync swap or, on Wayland, the
        // compositor's frame callback that eframe waits for.
        ctx.request_repaint();
        return;
    }
    let interval = 1.0 / f64::from(rate);
    // Independent cadences let the fastest visible animation win,
    // regardless of the order in which widgets were painted.
    let id = egui::Id::unique(("motion-frame-due", rate));
    let now = ctx.input(|input| input.time);
    let pass = ctx.cumulative_pass_nr();
    let (mut due, seen) = ctx
        .data(|data| data.get_temp::<(f64, u64)>(id))
        .unwrap_or((now, u64::MAX));
    // Count each pass once, however many moving parts it draws.
    if seen != pass {
        due = next_beat(due, now, interval);
    }
    ctx.data_mut(|data| data.insert_temp(id, (due, pass)));
    let wait = due - now;
    if wait <= 0.0 {
        ctx.request_repaint();
    } else {
        repaint_after(ctx, std::time::Duration::from_secs_f64(wait));
    }
}

/// When the frame after one drawn at `now` is due, when this one was `due`.
///
/// Frames are due on a fixed beat, each one interval after the last was due
/// rather than after it was drawn, so a rate the display does not divide
/// evenly (60 on a 144 Hz screen) still averages out to the rate asked for,
/// and a rate equal to the display's does not slip to every other refresh.
/// A frame up to a millisecond early counts as on time; one drawn before
/// that (something else asked for it) keeps the beat; and after a pause
/// the beat starts again from now rather than rushing to catch up.
fn next_beat(due: f64, now: f64, interval: f64) -> f64 {
    if now + 0.001 < due {
        due
    } else if now - due > interval {
        now + interval
    } else {
        due + interval
    }
}

/// A turning arc for a wait of unknown length, `size` points square. It is
/// drawn with every refresh of a display of up to 150 Hz and every other one
/// of a faster display, or sixty times a second while another window is in
/// front. Under reduced motion it holds still.
pub fn spinner(ui: &mut egui::Ui, size: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::new(egui::Role::ProgressIndicator));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    // The waits are a little shorter than the frames they stand for, so
    // none misses its refresh.
    paint_spinner(ui, rect, color, [6_500, 14_000]);
    response
}

/// A [`spinner`] for work nobody waits on. It can show for minutes while
/// Spotify holds requests back, and each of its frames redraws the window,
/// so it turns at sixty frames a second, or thirty behind another window.
pub fn quiet_spinner(ui: &mut egui::Ui, size: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::new(egui::Role::ProgressIndicator));
    if ui.is_rect_visible(rect) {
        paint_spinner(ui, rect, color, [14_000, 31_000]);
    }
    response
}

/// `waits` are the microseconds between frames with and without the focus.
fn paint_spinner(ui: &egui::Ui, rect: Rect, color: Color32, waits: [u64; 2]) {
    let size = rect.width();
    const TURN_SECONDS: f64 = 0.9;
    const SWEEP: f32 = 1.7;
    const STEPS: u16 = 24;
    let ctx = ui.ctx();
    let turn = if crate::motion::reduced(ctx) {
        0.0
    } else {
        // Out of focus it goes on, more slowly: one waits here while doing
        // something in Spotify's window.
        let wait = waits[usize::from(!ctx.input(|input| input.focused))];
        ctx.request_repaint_after(std::time::Duration::from_micros(wait));
        (ctx.input(|input| input.time) / TURN_SECONDS).fract() as f32 * std::f32::consts::TAU
    };
    let width = (size * 0.12).max(1.5);
    let radius = (size - width) / 2.0;
    let at = |angle: f32| rect.center() + radius * Vec2::angled(angle);
    let painter = ui.painter();
    painter.circle_stroke(
        rect.center(),
        radius,
        egui::Stroke::new(width, color.gamma_multiply(0.18)),
    );
    let points = (0..=STEPS)
        .map(|step| at(turn + SWEEP * f32::from(step) / f32::from(STEPS)))
        .collect();
    painter.add(egui::Shape::line(points, egui::Stroke::new(width, color)));
    for end in [turn, turn + SWEEP] {
        painter.circle_filled(at(end), width / 2.0, color);
    }
}

/// Truncated single-line text in a given font and colour.
pub fn text(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
) -> Response {
    text_with_sense(ui, text, font, color, Sense::hover())
}

pub fn draggable_text(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
) -> Response {
    text_with_sense(ui, text, font, color, Sense::click_and_drag())
}

fn text_with_sense(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
    sense: Sense,
) -> Response {
    let text = text.into();
    if crate::bidi::is_rtl(&text) {
        // Laid out here so a cut lands at the reading end, on the left.
        let galley = crate::bidi::layout(
            ui.painter(),
            &text,
            font,
            color,
            ui.available_width(),
            1,
            Some(crate::bidi::ELLIPSIS),
        );
        return ui.add(egui::Label::new(galley).selectable(false).sense(sense));
    }
    // Large words sit closer together, as type drawn for headings does.
    let tracking = if font.size >= 19.0 {
        font.size * -0.018
    } else {
        0.0
    };
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(font)
                .color(color)
                .extra_letter_spacing(tracking),
        )
        .truncate()
        .selectable(false)
        .sense(sense),
    )
}

/// Single-line text that acts like a link: underlines on hover, clickable.
pub fn link(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
) -> Response {
    link_with_sense(ui, text, font, color, Sense::click())
}

pub fn draggable_link(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
) -> Response {
    link_with_sense(ui, text, font, color, Sense::click_and_drag())
}

fn link_with_sense(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    font: egui::FontId,
    color: Color32,
    sense: Sense,
) -> Response {
    let text = text.into();
    let response = if crate::bidi::is_rtl(&text) {
        let galley = crate::bidi::layout(
            ui.painter(),
            &text,
            font,
            color,
            ui.available_width(),
            1,
            Some(crate::bidi::ELLIPSIS),
        );
        ui.add(egui::Label::new(galley).selectable(false).sense(sense))
    } else {
        ui.add(
            egui::Label::new(egui::RichText::new(text.clone()).font(font).color(color))
                .truncate()
                .selectable(false)
                .sense(sense),
        )
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, ui.is_enabled(), &text));
    focus_ring(ui, &response);
    link_feedback(ui, &response, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn section_title(ui: &mut egui::Ui, palette: &Palette, label: &str) -> Response {
    text(ui, label, bold(20.0), palette.text)
}

pub fn subtle(ui: &mut egui::Ui, palette: &Palette, label: &str) -> Response {
    text(ui, label, regular(13.0), palette.secondary)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn playing_text_has_contrast_on_light_rows() {
        let light = Palette::light();
        let luminance = |color| {
            let rgb = egui::Rgba::from(color);
            0.2126 * rgb.r() + 0.7152 * rgb.g() + 0.0722 * rgb.b()
        };
        for background in [
            light.panel,
            light.window,
            // These let the sheet below them through.
            light.panel.blend(light.surface_hover),
            light.panel.blend(light.surface_active),
        ] {
            let contrast = (luminance(background) + 0.05) / (luminance(light.accent_text()) + 0.05);
            assert!(contrast >= 4.5, "{contrast}");
        }
        let custom = Palette {
            accent: Color32::DARK_BLUE,
            ..light
        };
        assert_eq!(custom.accent_text(), custom.accent);
        assert_eq!(Palette::dark().accent_text(), Palette::dark().accent);
    }

    /// The play disc's hover follows the palette's text (#1426): the
    /// built-in dark theme's is white as it always was, a custom theme's
    /// stays that theme's colour, and a light palette keeps its text.
    #[test]
    fn the_play_discs_hover_follows_the_palettes_text() {
        assert_eq!(Palette::dark().text_hover(), Color32::WHITE);
        assert_eq!(Palette::light().text_hover(), Palette::light().text);

        let red = Palette {
            text: Color32::from_rgb(0xff, 0x00, 0x3c),
            ..Palette::dark()
        };
        let hover = red.text_hover();
        assert_ne!(hover, Color32::WHITE);
        assert_eq!((hover.r(), hover.g()), (0xff, 0x00), "{hover:?}");
        assert!(hover.b() >= 0x3c && hover.b() < 0x50, "{hover:?}");
    }

    /// The logo drawn in the app is the app icon's own picture, not a
    /// disc in the theme's accent colour: it uploads the icon's pixels.
    #[test]
    fn the_logo_in_the_app_is_the_app_icon() {
        // #given the logo drawn 40 points wide at twice the pixel density
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(2.0);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            logo(ui, egui::pos2(40.0, 40.0), 40.0);
        });

        // #then the frame uploads the icon rasterised at that size
        let uploaded = output
            .textures_delta
            .set
            .values()
            .flat_map(|deltas| deltas.iter())
            .find_map(|delta| match &delta.image {
                egui::ImageData::Color(image) if image.resolution() == [84, 84] => {
                    Some(image.clone())
                }
                _ => None,
            })
            .expect("the logo's texture");
        let icon = crate::util::app_icon_rgba(84);
        for (x, y) in [(42, 10), (47, 42), (42, 4)] {
            let expected = &icon[(y * 84 + x) * 4..(y * 84 + x) * 4 + 4];
            let got = uploaded.pixels()[y * 84 + x].to_srgba_unmultiplied();
            assert_eq!(&got[..], expected, "pixel {x},{y}");
        }
        output.textures_delta.clear();
    }

    /// A button placed in its cell (`icon_button_in_cell`,
    /// `circle_button_in_cell`) senses, hovers and paints as it did in a
    /// centred, justified child Ui over the cell, where the transport's
    /// buttons and a song row's Like and More sat before.
    #[test]
    fn a_button_in_its_cell_matches_one_in_a_centred_child() {
        type Draw = dyn Fn(&mut egui::Ui, Rect) -> Response;
        // The last of a few frames: the button's rect, whether the pointer
        // hovers it, and what it painted.
        fn frame(pixels_per_point: f32, pointer: egui::Pos2, draw: &Draw) -> (Rect, bool, String) {
            let ctx = egui::Context::default();
            install(&ctx);
            let cell = Rect::from_min_size(egui::pos2(40.3, 20.7), egui::vec2(29.0, 36.0));
            let mut last = None;
            for _ in 0..3 {
                let mut input = egui::RawInput::default();
                input
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .native_pixels_per_point = Some(pixels_per_point);
                input.events.push(egui::Event::PointerMoved(pointer));
                let mut drawn = None;
                let mut output = ctx.run_ui(input, |ui| {
                    let response = draw(ui, cell);
                    drawn = Some((response.rect, response.hovered()));
                });
                output.textures_delta.clear();
                let (rect, hovered) = drawn.expect("drawn");
                last = Some((rect, hovered, format!("{:?}", output.shapes)));
            }
            last.expect("a frame")
        }
        let child = |ui: &mut egui::Ui, cell: Rect| {
            ui.new_child(egui::UiBuilder::new().max_rect(cell).layout(
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
            ))
        };
        let id = egui::Id::unique("in-cell-test");
        let white = Color32::WHITE;
        let grey = Color32::GRAY;
        let icon_child: &Draw = &move |ui, cell| {
            icon_button(
                &mut child(ui, cell),
                Icon::Shuffle,
                17.0,
                grey,
                white,
                "Shuffle",
            )
        };
        let icon_in_cell: &Draw = &move |ui, cell| {
            icon_button_in_cell(
                ui,
                id,
                cell,
                Icon::Shuffle,
                17.0,
                grey,
                white,
                false,
                "Shuffle",
            )
        };
        let disc_child: &Draw = &move |ui, cell| {
            circle_button(
                &mut child(ui, cell),
                Icon::PlayFilled,
                29.0,
                white,
                grey,
                grey,
                "Play",
            )
        };
        let disc_in_cell: &Draw = &move |ui, cell| {
            circle_button_in_cell(
                ui,
                id,
                cell,
                Icon::PlayFilled,
                29.0,
                white,
                grey,
                grey,
                "Play",
            )
        };
        for pixels_per_point in [1.0, 1.5] {
            // The cell's corner, outside the button but inside its cell,
            // and far away.
            for pointer in [egui::pos2(41.0, 21.5), egui::pos2(300.0, 300.0)] {
                for (before, after) in [(icon_child, icon_in_cell), (disc_child, disc_in_cell)] {
                    assert_eq!(
                        frame(pixels_per_point, pointer, before),
                        frame(pixels_per_point, pointer, after),
                        "at {pixels_per_point}x, pointer at {pointer:?}"
                    );
                }
            }
        }
    }

    /// Palette files name the sixteen colours every app shares and
    /// Rustifly's own `tint`, and only those: a typo is an invalid file,
    /// not an ignored colour.
    #[test]
    fn palette_files_set_every_base_colour() {
        use fastframe_theme::Palette as _;
        for name in fastframe_theme::BASE_COLORS.iter().chain(&["tint"]) {
            let mut palette = Palette::dark();
            assert!(palette.set(name, Color32::from_rgb(1, 2, 3)), "{name}");
            assert_ne!(palette, Palette::dark(), "{name}");
        }
        assert!(!Palette::dark().set("typo", Color32::RED));
        assert_eq!(Palette::dark().tint, Color32::TRANSPARENT);
        assert_eq!(Palette::light().tint, Color32::TRANSPARENT);
        let light: Palette =
            fastframe_theme::parse_palette(r##"{"base":"light","colors":{"accent":"#8c3fa5"}}"##)
                .unwrap();
        assert!(!light.dark);
        assert_eq!(light.accent, Color32::from_rgb(140, 63, 165));
        assert_eq!(light.window, Palette::light().window);
    }

    /// Ristretto's brown window must not open blue-grey menus.
    #[test]
    fn menus_follow_a_palette_that_leaves_overlay_out() {
        let shared: Palette = fastframe_theme::presets::themes()
            .find(|theme: &CustomTheme| theme.filename == "Ristretto.json")
            .unwrap()
            .palette;
        let [r, _, b, _] = shared.overlay.to_array();
        assert!(r > b, "{:?}", shared.overlay);
        assert_ne!(shared.overlay, Palette::dark().overlay);

        let latte: Palette = fastframe_theme::parse_palette(
            r##"{"base":"light","colors":{"window":"#eff1f5","panel":"#edeff3"}}"##,
        )
        .unwrap();
        assert_eq!(latte.overlay, latte.panel);

        let own: Palette = fastframe_theme::parse_palette(
            r##"{"colors":{"window":"#2c2525","overlay":"#010203"}}"##,
        )
        .unwrap();
        assert_eq!(own.overlay, Color32::from_rgb(1, 2, 3));
        let accent_only: Palette =
            fastframe_theme::parse_palette(r##"{"colors":{"accent":"#8c3fa5"}}"##).unwrap();
        assert_eq!(accent_only.overlay, Palette::dark().overlay);
    }

    /// Compared line by line: a Windows checkout may turn the files' line
    /// endings into CRLF, which no Linux package ships.
    #[test]
    fn the_shipped_omarchy_files_are_the_shared_ones() {
        let lines = |text: &str| text.replace("\r\n", "\n");
        assert_eq!(
            lines(include_str!("../contrib/omarchy/rustifly-theme")),
            lines(&fastframe_theme::omarchy::hook_script("rustifly"))
        );
        // The first template was the shared one, so an unchanged copy of it
        // is recognised and upgraded.
        assert_eq!(
            lines(include_str!("omarchy_template_v1.json.tpl")),
            lines(fastframe_theme::omarchy::BASE_TEMPLATE)
        );
    }

    /// Rustifly's own template takes Omarchy's semantic shades: the panels
    /// its darker background, selections its selection, outlines its muted
    /// colour, menus its lighter background.
    #[test]
    fn the_omarchy_template_uses_the_themes_own_shades() {
        let colors = "accent\t#7fbbb3\nbackground\t#2d353b\ndark_background\t#21272c\n\
            darker_background\t#181d20\nlighter_background\t#343f44\nforeground\t#d3c6aa\n\
            muted\t#475258\nselection\t#3d484d\nred\t#e67e80\nyellow\t#dbbc7f\nmode\tdark\n";
        let text = fastframe_theme::omarchy::render_seed::<Palette>(
            include_str!("../contrib/omarchy/rustifly.json.tpl"),
            colors,
        )
        .unwrap();
        let palette: Palette = fastframe_theme::parse_palette(&text).unwrap();
        assert!(palette.dark);
        assert_eq!(palette.window, Color32::from_rgb(0x2d, 0x35, 0x3b));
        assert_eq!(palette.panel, Color32::from_rgb(0x21, 0x27, 0x2c));
        assert_eq!(palette.surface_active, Color32::from_rgb(0x3d, 0x48, 0x4d));
        assert_eq!(palette.outline, Color32::from_rgb(0x3a, 0x44, 0x4a));
        assert_eq!(palette.accent, Color32::from_rgb(0x7f, 0xbb, 0xb3));
        assert!(palette.tint.a() > 0 && palette.tint.a() < 64);
        assert!(palette.shadow.a() < 255);
    }

    #[test]
    fn every_catalog_problem_has_a_sentence() {
        let catalog = Catalog::default();
        assert_eq!(catalog_detail(&catalog, Locale::English, None), "");
        assert!(
            catalog_detail(&catalog, Locale::English, Some("gone.json")).contains("last usable")
        );
    }

    /// A palette replaces egui's visuals, which must not take back the
    /// desktop's text rendering: on Linux, linear coverage in both themes.
    /// On Windows light letters on a dark ground get a little more weight.
    #[test]
    fn palettes_keep_the_desktops_text_rendering() {
        for palette in [Palette::dark(), Palette::light()] {
            let ctx = egui::Context::default();
            apply(&ctx, &palette);
            let options = ctx.global_style().visuals.text_options;
            let expected = if cfg!(windows) && palette.dark {
                LIGHT_ON_DARK
            } else {
                text_rendering().color_transfer_function(palette.dark)
            };
            assert_eq!(
                options.color_transfer_function, expected,
                "dark: {}",
                palette.dark
            );
            if cfg!(target_os = "linux") || (cfg!(windows) && !palette.dark) {
                assert_eq!(
                    options.color_transfer_function,
                    egui::epaint::FontColorTransferFunction::Off
                );
            }
            assert!(options.subpixel_binning);
        }
    }

    #[test]
    fn volume_icons_follow_the_player_thresholds() {
        assert_eq!(volume_icon(0), Icon::VolumeX);
        for percent in 1..=33 {
            assert_eq!(volume_icon(percent), Icon::Volume);
        }
        for percent in 34..=66 {
            assert_eq!(volume_icon(percent), Icon::Volume1);
        }
        for percent in 67..=100 {
            assert_eq!(volume_icon(percent), Icon::Volume2);
        }
    }

    /// Native desktop apps keep the arrow over buttons and switch to the
    /// hand only over links (#508).
    /// An icon button keeps the control height of its size, whatever the
    /// icon's size: a 26-point icon sits in a 38-point square, as the
    /// player's controls always did, and a 17-point one (the heart) in 28.
    #[test]
    fn icon_buttons_keep_their_control_height() {
        let ctx = egui::Context::default();
        install(&ctx);
        let palette = Palette::dark();
        apply(&ctx, &palette);
        let mut sides = Vec::new();
        for _ in 0..2 {
            sides.clear();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for (icon, size) in [(Icon::Heart, 17.0), (Icon::Shuffle, 26.0)] {
                    let rect =
                        icon_button(ui, icon, size, palette.secondary, palette.text, "").rect;
                    sides.push((rect.width(), rect.height()));
                }
            });
            output.textures_delta.clear();
        }
        assert_eq!(sides, [(28.0, 28.0), (38.0, 38.0)]);
    }

    #[test]
    fn play_pill_changes_its_face_without_moving_the_hit_target() {
        for palette in [Palette::dark(), Palette::light()] {
            for reduced in [false, true] {
                let ctx = egui::Context::default();
                install(&ctx);
                crate::motion::apply(&ctx, reduced);
                let draw = |events, playing, pending| {
                    let mut target = Rect::NOTHING;
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(400.0, 180.0),
                        )),
                        events,
                        ..Default::default()
                    };
                    let mut output = ctx.run_ui(input, |ui| {
                        ui.add_space(16.0);
                        target =
                            play_pill(ui, &palette, playing, "Wiedergabe", "Pause", pending).rect;
                    });
                    output.textures_delta.clear();
                    let face = output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(r)
                                if r.fill.is_opaque() && r.rect.contains(target.center()) =>
                            {
                                Some(r)
                            }
                            _ => None,
                        })
                        .expect("play button surface");
                    (target, face.rect, face.fill)
                };
                let (target, rest, base) = draw(vec![], false, None);
                assert_eq!(target, draw(vec![], false, Some("Startet…")).0);
                assert_eq!(target, draw(vec![], true, None).0);
                assert_eq!(target, draw(vec![], false, None).0);
                let point = target.center();
                let (over, raised, tint) =
                    draw(vec![egui::Event::PointerMoved(point)], false, None);
                let (down, pressed, contact) = draw(
                    vec![egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    }],
                    false,
                    None,
                );
                assert_eq!(target, over);
                assert_eq!(target, down);
                assert_ne!(base, tint);
                assert_ne!(tint, contact);
                if reduced {
                    assert_eq!(rest, raised);
                    assert_eq!(rest, pressed);
                } else {
                    assert!(raised.top() < rest.top());
                    assert!(pressed.width() < raised.width());
                }
            }
        }
    }

    #[test]
    fn only_links_show_the_hand_cursor() {
        let ctx = egui::Context::default();
        install(&ctx);
        let palette = Palette::dark();
        let draw = |ctx: &egui::Context, pointer: Option<egui::Pos2>| {
            let mut rects = (
                egui::Rect::NOTHING,
                egui::Rect::NOTHING,
                egui::Rect::NOTHING,
            );
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 200.0),
                )),
                events: pointer
                    .map(|at| vec![egui::Event::PointerMoved(at)])
                    .unwrap_or_default(),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                rects.0 = pill_button(ui, &palette, "Play", true).rect;
                rects.1 = link(ui, "Bonobo", regular(14.0), palette.text).rect;
                rects.2 = icon_button(
                    ui,
                    Icon::Heart,
                    17.0,
                    palette.secondary,
                    palette.text,
                    "Save",
                )
                .rect;
            });
            output.textures_delta.clear();
            (rects, output.platform_output.cursor_icon)
        };
        draw(&ctx, None);
        let ((button, link_rect, icon), _) = draw(&ctx, None);
        let (_, over_button) = draw(&ctx, Some(button.center()));
        assert_eq!(over_button, egui::CursorIcon::Default);
        let (_, over_icon) = draw(&ctx, Some(icon.center()));
        assert_eq!(over_icon, egui::CursorIcon::Default);
        let (_, over_link) = draw(&ctx, Some(link_rect.center()));
        assert_eq!(over_link, egui::CursorIcon::PointingHand);
    }

    #[test]
    fn a_local_palette_keeps_rustiflys_widget_style_local() {
        let ctx = egui::Context::default();
        apply(&ctx, &Palette::light());
        let dark = Palette::dark();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            apply_local(ui, &dark);
            let style = ui.style();
            assert!(style.visuals.dark_mode);
            assert_eq!(
                style.visuals.widgets.inactive.corner_radius,
                CornerRadius::same(RADIUS_SMALL + 2)
            );
            assert_eq!(
                style.visuals.selection.stroke,
                Stroke::new(1.0, dark.accent)
            );
            assert_eq!(style.spacing.button_padding, Vec2::new(12.0, 6.0));
        });
        output.textures_delta.clear();
        assert!(!ctx.global_style().visuals.dark_mode);
    }

    #[test]
    fn fonts_install_and_layout_emojis() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = ui.painter().layout_no_wrap(
                "Rosewood 🔥 Otomo 🎵 ❤️ 🚀".to_string(),
                regular(14.0),
                Color32::WHITE,
            );
            assert!(galley.rows[0].glyphs.len() >= 5);
        });
        output.textures_delta.clear();
    }

    /// The monochrome emoji face comes right after the UI face at every weight
    /// and in the monospace family, ahead of egui's own emoji pair.
    #[test]
    fn the_emoji_face_follows_the_ui_font_everywhere() {
        let ctx = egui::Context::default();
        install(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let fonts = ctx.fonts(|fonts| fonts.definitions().clone());
        for weight in fastframe_fonts::Weight::ALL {
            let family = &fonts.families[&weight.family()];
            // Only the interface face's own hyphen goes ahead of it.
            let hyphen = format!("{}-hyphen", weight.name());
            assert_eq!(
                family[..3],
                [hyphen.as_str(), weight.name(), "noto_emoji"],
                "{weight:?}"
            );
        }
        assert_eq!(
            fonts.families[&egui::FontFamily::Monospace][1],
            "noto_emoji"
        );
    }

    #[test]
    fn fonts_install_and_layout_mixed_cjk() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = ui.painter().layout_no_wrap(
                "Track 87: 恋におちて -Fall in love- (Live)".to_string(),
                regular(14.0),
                Color32::WHITE,
            );
            assert!(!galley.rows.is_empty());
            assert!(galley.rows[0].glyphs.len() >= 10);
        });
        output.textures_delta.clear();
    }

    /// An animation asking for its next frame in 33 ms gets it in 33 ms, not
    /// in the 16 ms left after egui's predicted frame.
    #[test]
    fn a_timed_repaint_waits_the_whole_interval() {
        let ctx = egui::Context::default();
        let delays = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = std::sync::Arc::clone(&delays);
        ctx.set_request_repaint_callback(move |info| seen.lock().unwrap().push(info.delay));
        repaint_after(&ctx, std::time::Duration::from_millis(33));
        let delays = delays.lock().unwrap();
        assert_eq!(delays.len(), 1);
        let ms = delays[0].as_secs_f64() * 1_000.0;
        assert!((ms - 33.0).abs() < 0.5, "{ms} ms");
    }

    /// Frames `add` draws in two seconds with no input, the next coming
    /// when egui's repaint delay says, in a focused window or not.
    pub(crate) fn frames_in_two_seconds(focused: bool, mut add: impl FnMut(&mut egui::Ui)) -> u32 {
        let ctx = egui::Context::default();
        crate::look::apply(&ctx, &Palette::dark());
        let mut time = 0.0;
        let mut frames = 0;
        while time < 2.0 {
            let mut input = egui::RawInput {
                time: Some(time),
                focused,
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .focused = Some(focused);
            let mut output = ctx.run_ui(input, |ui| add(ui));
            output.textures_delta.clear();
            frames += 1;
            let delay = output
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map_or(std::time::Duration::MAX, |viewport| viewport.repaint_delay);
            if delay == std::time::Duration::MAX {
                break;
            }
            time += delay.as_secs_f64().max(0.001);
        }
        frames
    }

    /// Every spinner turns smoothly in front and more slowly behind another
    /// window, and asks for nothing under reduced motion. The quiet one can
    /// show for minutes and takes half the frames.
    #[test]
    fn the_spinners_turn_smoothly_and_rest_under_reduced_motion() {
        type Add = fn(&mut egui::Ui);
        let spinners: [(Add, f64); 3] = [
            (
                |ui| {
                    spinner(ui, 16.0, Color32::WHITE);
                },
                1.0,
            ),
            (
                |ui| {
                    circle_spinner(ui, 32.0, Color32::BLACK, Color32::WHITE, "Loading");
                },
                1.0,
            ),
            (
                |ui| {
                    quiet_spinner(ui, 16.0, Color32::WHITE);
                },
                2.0,
            ),
        ];
        for (add, slower) in spinners {
            let delay = |focused: bool, reduced: bool| {
                let ctx = egui::Context::default();
                crate::look::apply(&ctx, &Palette::dark());
                crate::motion::apply(&ctx, reduced);
                let mut delay = std::time::Duration::ZERO;
                for frame in 0..4 {
                    let input = egui::RawInput {
                        time: Some(f64::from(frame)),
                        focused,
                        ..Default::default()
                    };
                    let mut output = ctx.run_ui(input, add);
                    output.textures_delta.clear();
                    delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                }
                delay
            };
            let front = delay(true, false).as_secs_f64();
            assert!((0.004..=0.0075).contains(&(front / slower)), "{front}");
            let behind = delay(false, false).as_secs_f64();
            assert!((0.010..=0.016).contains(&(behind / slower)), "{behind}");
            assert_eq!(delay(true, true), std::time::Duration::MAX);
        }
    }

    /// A moving part nobody can see asks for no frames at all.
    #[test]
    fn an_unseen_part_asks_for_no_frame() {
        let ctx = egui::Context::default();
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let seen = std::sync::Arc::clone(&asked);
        ctx.set_request_repaint_callback(move |_| {
            seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        motion_frame(&ctx, None);
        assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), 0);
        motion_frame(&ctx, Some(30));
        assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    /// Frames drawn in one second of a display refreshing `hz` times, when
    /// motion asks for `rate`: each frame lands on the first refresh
    /// at or after it is due.
    fn frames_in_a_second(hz: u32, rate: u32) -> u32 {
        let refresh = 1.0 / f64::from(hz);
        let interval = 1.0 / f64::from(rate);
        let mut due = 0.0;
        let mut drawn = 0;
        for tick in 0..hz {
            let now = f64::from(tick) * refresh;
            if now + 0.001 >= due {
                drawn += 1;
                due = next_beat(due, now, interval);
            }
        }
        drawn
    }

    /// The beat holds the rate asked for whether or not the display divides
    /// it, and a rate equal to the display's draws every refresh.
    #[test]
    fn motion_keeps_its_beat_on_any_display() {
        assert_eq!(frames_in_a_second(144, 144), 144, "no slipped refreshes");
        assert_eq!(frames_in_a_second(60, 60), 60);
        assert_eq!(frames_in_a_second(144, 72), 72);
        let sixty = frames_in_a_second(144, 60);
        assert!((59..=61).contains(&sixty), "60 on 144 Hz drew {sixty}");
        let thirty = frames_in_a_second(165, 30);
        assert!((29..=31).contains(&thirty), "30 on 165 Hz drew {thirty}");
        assert_eq!(frames_in_a_second(60, 144), 60, "never above the display");
    }

    /// A frame something else asked for keeps the beat, and a pause starts
    /// it again from now instead of rushing frames to catch up.
    #[test]
    fn the_motion_beat_ignores_extra_frames_and_restarts_after_a_pause() {
        let interval = 1.0 / 60.0;
        assert_eq!(next_beat(1.0, 0.99, interval), 1.0, "early frame");
        assert_eq!(next_beat(1.0, 1.0, interval), 1.0 + interval);
        assert_eq!(
            next_beat(1.0, 5.0, interval),
            5.0 + interval,
            "after a pause"
        );
    }

    /// Embedded SVG icons rendered at multiple sizes stay cached across passes
    /// instead of being evicted when a hover-only size temporarily disappears.
    #[test]
    fn svg_icon_textures_stay_cached_across_passes() {
        let ctx = egui::Context::default();
        install(&ctx);
        let uri = Icon::PlayFilled.uri();
        let opts = egui::TextureOptions::LINEAR;
        let large = egui::load::SizeHint::Size {
            width: 24,
            height: 24,
            maintain_aspect_ratio: true,
        };
        let hover = egui::load::SizeHint::Size {
            width: 18,
            height: 18,
            maintain_aspect_ratio: true,
        };

        let load_id = |size: egui::load::SizeHint| match ctx.try_load_texture(uri, opts, size) {
            Ok(egui::load::TexturePoll::Ready { texture }) => texture.id,
            Ok(egui::load::TexturePoll::Pending { .. }) => {
                panic!("expected ready SVG icon texture, got Pending")
            }
            Err(err) => panic!("expected ready SVG icon texture, got error: {err}"),
        };

        let large_id = load_id(large);
        let hover_id = load_id(hover);
        assert_ne!(large_id, hover_id);

        // Advance several passes using only the large size; the hover size
        // must keep the exact same TextureId without re-uploading.
        for _ in 0..4 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |_ui| {
                assert_eq!(load_id(large), large_id);
            });
            out.textures_delta.clear();
        }
        assert_eq!(load_id(hover), hover_id);
    }

    #[test]
    fn svg_upload_releases_the_cpu_image() {
        let ctx = egui::Context::default();
        install(&ctx);
        let held = || {
            ctx.loaders()
                .image
                .lock()
                .iter()
                .map(|l| l.byte_size())
                .sum::<usize>()
        };
        let before = held();
        let id = || match ctx.try_load_texture(
            Icon::PlayFilled.uri(),
            egui::TextureOptions::LINEAR,
            egui::load::SizeHint::Size {
                width: 64,
                height: 64,
                maintain_aspect_ratio: true,
            },
        ) {
            Ok(egui::load::TexturePoll::Ready { texture }) => texture.id,
            _ => panic!("missing play icon"),
        };
        let first = id();
        assert_eq!(id(), first);
        assert_eq!(held(), before);
    }

    #[test]
    fn svg_budget_counts_bytes_and_forgetting() {
        use egui::load::TextureLoader;
        let ctx = egui::Context::default();
        install(&ctx);
        let loader = SvgIconTextureLoader::default();
        for n in 0..5 {
            let uri = format!("bytes://large-{n}.svg");
            ctx.include_bytes(uri.clone(), &b"<svg xmlns='http://www.w3.org/2000/svg' width='512' height='512'><rect width='512' height='512'/></svg>"[..]);
            loader
                .load(
                    &ctx,
                    &uri,
                    egui::TextureOptions::LINEAR,
                    egui::load::SizeHint::default(),
                )
                .unwrap();
        }
        assert_eq!(loader.byte_size(), SVG_CACHE_BYTES);
        loader.forget("bytes://large-0.svg");
        assert_eq!(loader.byte_size(), SVG_CACHE_BYTES);
        loader.forget("bytes://large-4.svg");
        assert_eq!(loader.byte_size(), 3 * 1024 * 1024);
        loader.forget_all();
        assert_eq!(loader.byte_size(), 0);
    }

    #[test]
    fn svg_overflow_preserves_a_hot_variant() {
        use egui::load::TextureLoader;
        let ctx = egui::Context::default();
        install(&ctx);
        let loader = SvgIconTextureLoader::default();
        let id = |n: u32| {
            let uri = format!("bytes://test-{n}.svg");
            ctx.include_bytes(uri.clone(), &b"<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'><rect width='8' height='8'/></svg>"[..]);
            match loader
                .load(
                    &ctx,
                    &uri,
                    egui::TextureOptions::LINEAR,
                    egui::load::SizeHint::default(),
                )
                .unwrap()
            {
                egui::load::TexturePoll::Ready { texture } => texture.id,
                _ => panic!("missing variant"),
            }
        };
        let hot = id(0);
        let cold = id(1);
        for n in 2..512 {
            id(n);
        }
        assert_eq!(id(0), hot);
        id(512);
        assert_eq!(id(0), hot);
        assert_ne!(id(1), cold);
        assert_eq!(loader.byte_size(), 512 * 8 * 8 * 4);
    }

    /// Draws a play disc's spinner in one frame at `time` (or nothing, for a
    /// frame that shows the button instead), and answers the alpha its arc is
    /// drawn with, or `None` when it draws no arc.
    fn spinner_alpha(ctx: &egui::Context, time: f64, drawn: bool) -> Option<u8> {
        let input = egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            if drawn {
                circle_spinner(ui, 36.0, Color32::WHITE, Color32::BLACK, "");
            }
        });
        output.textures_delta.clear();
        fn arc_alpha(shape: &egui::Shape) -> Option<u8> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(arc_alpha),
                egui::Shape::Path(path) => match path.stroke.color {
                    egui::epaint::ColorMode::Solid(color) => Some(color.a()),
                    egui::epaint::ColorMode::UV(_) => None,
                },
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|clipped| arc_alpha(&clipped.shape))
    }

    /// A play button's spinner fades its arc in, so an answer that comes
    /// within a frame or two never flashes a dark arc on the disc.
    #[test]
    fn a_play_spinner_fades_its_arc_in() {
        // #given a spinner that first shows at 10 s
        let ctx = egui::Context::default();

        // #then its arc is invisible on that frame, faint soon after, and
        // fully drawn once it has had time to fade in
        assert_eq!(spinner_alpha(&ctx, 10.0, true), Some(0), "first frame");
        let partway = spinner_alpha(&ctx, 10.06, true).expect("an arc");
        assert!(
            (1..255).contains(&partway),
            "a faint arc, got alpha {partway}"
        );
        assert_eq!(spinner_alpha(&ctx, 10.2, true), Some(255), "faded in");
        assert_eq!(spinner_alpha(&ctx, 11.0, true), Some(255), "stays drawn");
    }

    /// Each wait fades in its own arc: a spinner that went away for a frame
    /// starts again from nothing rather than coming back fully drawn.
    #[test]
    fn a_play_spinner_starts_over_after_the_button_returns() {
        // #given a spinner that faded in fully, then gave way to the button
        let ctx = egui::Context::default();
        spinner_alpha(&ctx, 10.0, true);
        assert_eq!(spinner_alpha(&ctx, 10.5, true), Some(255));
        spinner_alpha(&ctx, 10.6, false);

        // #then the next wait starts with an invisible arc again
        assert_eq!(spinner_alpha(&ctx, 10.7, true), Some(0));
    }
}
