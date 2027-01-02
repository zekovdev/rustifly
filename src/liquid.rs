//! The liquid behind the window and the glass on top of it.
//!
//! The playing cover becomes a small, softened picture. A shader folds it into
//! a lit, slowly moving surface, and every panel is a sheet of glass over that
//! surface: it bends what lies below its edge and catches light along its rim.
//! The surface is drawn at a quarter of the window's size, since nothing in it
//! is sharp, and only again when it moved. A new song spreads out from its
//! cover in the player bar.
//!
//! Without a usable GPU program the window keeps its plain colour.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui_glow::{self, CallbackFn};
use eframe::glow::{self, HasContext as _};
use egui::{Color32, Context, Pos2, Rect, TextureHandle, TextureId, pos2, vec2};

use crate::images::ArtLoader;
use crate::skin::Material;
use crate::theme::Palette;

/// The space around and between the sheets of glass.
pub const GAP: f32 = 8.0;
/// How often the surface moves while it settles. It is soft and slow, so
/// twenty steps a second read as one movement.
const FRAME: Duration = Duration::from_millis(50);
/// The pace while a new song's colours spread, on a display of any rate.
const SPREAD_FRAME: Duration = Duration::ZERO;
/// How fast the surface's own time passes.
const PACE: f32 = 0.6;
/// How long a new song's colours take to spread across the window.
const SPREAD_SECONDS: f64 = 1.5;
/// The surface is drawn this many times smaller than the window's points.
const SHRINK: f32 = 4.0;
/// How long a cover that could not be read waits before it is asked for again.
const RETRY_SECONDS: f64 = 4.0;

/// What a sheet of glass is for, which decides how much colour comes through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Glass {
    /// Lists beside the page.
    Side,
    /// The page, for skins that give it a sheet of its own.
    Page,
    /// The player bar: the liquid itself.
    Player,
    /// A card in the middle of an otherwise empty window.
    Card,
    /// A message over arbitrary artwork, with a denser tint for readability.
    Notice,
}

impl Glass {
    /// How much the sheet covers what is below it.
    fn veil(self, material: &Material) -> f32 {
        match self {
            Self::Side => material.side,
            Self::Page => material.page.unwrap_or(material.backdrop),
            Self::Player => material.player,
            Self::Card => material.card,
            Self::Notice => material.card.max(0.82),
        }
    }

    /// How much the sheet bends the light at its edge.
    fn lens(self, material: &Material) -> f32 {
        match self {
            Self::Player => material.player_lens,
            _ => material.lens,
        }
    }

    fn radius(self, material: &Material) -> f32 {
        match self {
            Self::Player => material.player_radius,
            Self::Notice => f32::from(crate::theme::POPOVER_RADIUS),
            _ => material.radius,
        }
    }
}

/// Colour that falls from the top of a page, from its own cover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wash {
    pub color: Color32,
    pub strength: f32,
    /// How far the page has scrolled: the wash leaves with the page's header.
    pub scrolled: f32,
}

/// The cover's colours on their way to the window.
type Incoming = Receiver<Option<egui::ColorImage>>;

/// The surface's state between frames. The GPU's part lives in egui's memory,
/// so a new window, with its own GL context, starts with its own.
#[derive(Default)]
pub struct Liquid {
    url: Option<String>,
    ready: bool,
    retry_at: Option<f64>,
    incoming: Option<Incoming>,
    /// The colours shown, and the ones they replace while a song spreads.
    now: Option<TextureHandle>,
    before: Option<TextureHandle>,
    spread_from: Option<f64>,
    /// When the colours last changed.
    stirred_at: Option<f64>,
    /// Time as the surface sees it: it stands still while nothing plays.
    clock: f32,
    seen_at: Option<f64>,
    resting: Option<(Color32, f32, TextureHandle)>,
}

/// What the window tells the surface each frame.
pub struct Scene<'a> {
    pub art: &'a ArtLoader,
    pub url: Option<&'a str>,
    /// Whether the surface moves: music plays and somebody can see it.
    pub moving: bool,
    /// After input stops the background can follow playback's own clock.
    pub at_rest: bool,
    /// Whether words lie on it, so that the skin's veil goes over it.
    pub veiled: bool,
    pub wash: Option<Wash>,
}

impl Liquid {
    /// Paints the surface over the whole window. Call it before any panel.
    pub fn paint(&mut self, ui: &egui::Ui, palette: &Palette, scene: &Scene<'_>) {
        let ctx = ui.ctx();
        let window = ctx.content_rect();
        let painter = ui.painter().with_clip_rect(window);
        let material = palette.material();
        if material.plain {
            painter.rect_filled(window, 0.0, palette.window);
            // Nothing moves and nothing is kept.
            *self = Self::default();
            if let Some(wash) = scene.wash {
                let height = 400.0 - wash.scrolled.max(0.0);
                if height > 0.0 {
                    let top = Rect::from_min_size(window.min, vec2(window.width(), height));
                    let part = wash.strength * (height / 400.0);
                    painter.add(fall(
                        top,
                        wash.color.gamma_multiply(part),
                        Color32::TRANSPARENT,
                    ));
                }
            }
            return;
        }
        let now = ctx.input(|input| input.time);
        self.load(ctx, scene, palette, &material, now);
        let still = crate::motion::reduced(ctx);
        if scene.moving && !still && !scene.at_rest {
            let left = self
                .stirred_at
                .map_or(0.0, |at| momentum(now - at, material.settle));
            // Scroll and mouse events can arrive much faster than the
            // liquid moves. Only advance its texture at its own cadence.
            // Cover spreads below still run at full display speed.
            let elapsed = now - *self.seen_at.get_or_insert(now);
            let remaining = FRAME.as_secs_f64() - elapsed;
            if remaining <= 0.001 {
                self.seen_at = Some(now);
                let step = elapsed.clamp(0.0, 0.1) as f32;
                if left > 0.0 {
                    self.clock += step * PACE * left;
                } else if scene.url.is_some() && elapsed <= 0.1 {
                    // It drifts along with a window that is moving anyway.
                    // Single frames far apart would only make it jump.
                    self.clock += step * 0.07;
                }
            }
            if left > 0.0 {
                ctx.request_repaint_after(if remaining <= 0.001 {
                    FRAME
                } else {
                    Duration::from_secs_f64(remaining)
                });
            }
        } else {
            self.seen_at = None;
        }
        let spread = self.spread_from.map(|from| (now - from) / SPREAD_SECONDS);
        let spread = match spread {
            Some(part) if part < 1.0 && !still => {
                ctx.request_repaint_after(SPREAD_FRAME);
                Some(part as f32)
            }
            _ => {
                self.spread_from = None;
                self.before = None;
                None
            }
        };
        let Some(colours) = self.now.as_ref() else {
            painter.rect_filled(window, 0.0, palette.window);
            return;
        };
        let before = self.before.as_ref().unwrap_or(colours).id();
        let frame = Surface {
            now: colours.id(),
            before,
            clock: self.clock,
            // It starts slowly under the cover and leaves the window quickly.
            reach: spread.map_or(-1.0, |part| {
                part.powf(1.35) * (window.size().length() + 140.0)
            }),
            origin: pos2(window.left() + 60.0, window.bottom() - 54.0),
            size: window.size(),
            dark: palette.dark,
        };
        let backdrop = Backdrop {
            size: window.size(),
            color: palette.panel,
            veil: if scene.veiled { material.backdrop } else { 0.0 },
            page: material.page.filter(|_| scene.veiled),
            gain: BARE,
            page_gain: gain(material.shine),
            wash: scene.wash,
            dark: palette.dark,
        };
        let stage = stage(ctx);
        // Keep the solid fallback for first paint, new textures, resize and
        // failed GL setups. A proven opaque surface covers every pixel itself.
        if !stage
            .lock()
            .unwrap_or_else(|lock| lock.into_inner())
            .covers(&frame)
        {
            painter.rect_filled(window, 0.0, palette.window);
        }
        painter.add(egui::PaintCallback {
            rect: window,
            callback: Arc::new(CallbackFn::new(move |info, painter| {
                let mut stage = stage.lock().unwrap_or_else(|lock| lock.into_inner());
                stage.surface(&info, painter, &frame, backdrop);
            })),
        });
    }

    /// Follows the playing cover. The old colours stay until the new ones are
    /// ready, so a change of song never flashes.
    fn load(
        &mut self,
        ctx: &Context,
        scene: &Scene<'_>,
        palette: &Palette,
        material: &Material,
        now: f64,
    ) {
        let hues = material.hues.unwrap_or(1.0);
        // A skin with colours of its own keeps them whatever plays.
        let url = scene.url.filter(|_| material.hues.is_none());
        if self.url.as_deref() != url {
            self.url = url.map(str::to_owned);
            self.ready = false;
            self.incoming = None;
            self.retry_at = None;
        }
        if let Some(incoming) = &self.incoming {
            match incoming.try_recv() {
                Ok(Some(image)) => {
                    let texture =
                        ctx.load_texture("liquid-colours", image, egui::TextureOptions::LINEAR);
                    self.show(texture, now);
                    self.incoming = None;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.incoming = None;
                    self.ready = false;
                    self.retry_at = Some(now + RETRY_SECONDS);
                    ctx.request_repaint_after(Duration::from_secs_f64(RETRY_SECONDS));
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        // Another skin rests in other colours.
        if self.ready
            && self.url.is_none()
            && self
                .resting
                .as_ref()
                .is_none_or(|(from, turn, _)| (*from, *turn) != (palette.accent, hues))
        {
            self.ready = false;
        }
        if !self.ready && self.incoming.is_none() && self.retry_at.is_none_or(|at| now >= at) {
            match self.url.as_deref() {
                Some(url) => {
                    self.incoming = Some(scene.art.liquid_colours(ctx, url));
                    self.retry_at = None;
                }
                None => {
                    let resting = self.resting(ctx, palette.accent, hues);
                    if self.now.as_ref().map(TextureHandle::id) != Some(resting.id()) {
                        self.show(resting, now);
                    }
                    self.ready = true;
                }
            }
        }
        // Until the first cover is read the window rests in its own colours.
        if self.now.is_none() {
            self.now = Some(self.resting(ctx, palette.accent, hues));
        }
    }

    fn show(&mut self, texture: TextureHandle, now: f64) {
        self.before = self.now.replace(texture);
        self.spread_from = self.before.is_some().then_some(now);
        self.stirred_at = Some(now);
        self.ready = true;
    }

    /// The colours of a window where nothing plays, from the accent.
    fn resting(&mut self, ctx: &Context, accent: Color32, hues: f32) -> TextureHandle {
        if let Some((from, turn, texture)) = &self.resting
            && (*from, *turn) == (accent, hues)
        {
            return texture.clone();
        }
        let texture = ctx.load_texture(
            "liquid-resting",
            crate::images::resting_colours(accent, hues),
            egui::TextureOptions::LINEAR,
        );
        self.resting = Some((accent, hues, texture.clone()));
        texture
    }
}

/// How much of its movement the surface has left, from 1 to 0, this many
/// seconds after a song stirred it.
fn momentum(since: f64, settle: f64) -> f32 {
    let part = (since / settle).clamp(0.0, 1.0) as f32;
    (1.0 - part).powi(2)
}

/// A sheet of glass at `rect`, under whatever is painted after it.
/// It comes and goes with `ui`'s opacity.
pub fn glass(ui: &egui::Ui, palette: &Palette, rect: Rect, kind: Glass) {
    let window = ui.ctx().content_rect();
    ui.painter().with_clip_rect(window).add(sheet_shape(
        ui.ctx(),
        palette,
        rect,
        kind,
        ui.opacity(),
    ));
}

/// Dissolves what is painted in `rect` into the window behind it: entirely
/// at the bottom edge, or at the top when `upwards`, and not at the other.
pub fn dissolve(ui: &egui::Ui, palette: &Palette, rect: Rect, upwards: bool, strength: f32) {
    if !rect.is_positive() || strength <= 0.0 {
        return;
    }
    let material = palette.material();
    if material.plain {
        let full = palette.window.gamma_multiply(strength.min(1.0));
        let (top, bottom) = if upwards {
            (full, Color32::TRANSPARENT)
        } else {
            (Color32::TRANSPARENT, full)
        };
        ui.painter().add(fall(rect, top, bottom));
        return;
    }
    // The corners of the page's own sheet stay round.
    let rect = if material.page.is_some() {
        rect.shrink2(vec2(material.radius, 1.0))
    } else {
        rect
    };
    let stage = stage(ui.ctx());
    ui.painter()
        .with_clip_rect(ui.ctx().content_rect())
        .add(egui::PaintCallback {
            rect,
            callback: Arc::new(CallbackFn::new(move |info, painter| {
                let mut stage = stage.lock().unwrap_or_else(|lock| lock.into_inner());
                stage.dissolve(&info, painter, rect, upwards, strength);
            })),
        });
}

/// The sheet as a shape, for a card whose size is known only once its
/// contents are laid out.
pub fn glass_shape(ctx: &Context, palette: &Palette, rect: Rect, kind: Glass) -> egui::Shape {
    sheet_shape(ctx, palette, rect, kind, 1.0)
}

fn sheet_shape(
    ctx: &Context,
    palette: &Palette,
    rect: Rect,
    kind: Glass,
    alpha: f32,
) -> egui::Shape {
    if !rect.is_positive() || alpha <= 0.0 {
        return egui::Shape::Noop;
    }
    let material = palette.material();
    let radius = kind.radius(&material).min(rect.height() / 2.0);
    if material.plain {
        let raise = if kind == Glass::Player { 0.09 } else { 0.045 };
        let fill = palette.window.lerp_to_gamma(palette.text, raise);
        return egui::Shape::rect_filled(rect, radius, fill.gamma_multiply(alpha));
    }
    let stage = stage(ctx);
    let sheet = Sheet {
        rect,
        window: ctx.content_rect().size(),
        radius,
        color: palette.panel,
        veil: kind.veil(&material),
        alpha,
        lens: kind.lens(&material),
        shine: material.shine,
        glow: (palette.accent, material.glow),
        page: kind == Glass::Page,
        dark: palette.dark,
    };
    egui::PaintCallback {
        // Room for the shadow, which stays inside the gap between sheets.
        rect: rect.expand(GAP),
        callback: Arc::new(CallbackFn::new(move |info, painter| {
            let mut stage = stage.lock().unwrap_or_else(|lock| lock.into_inner());
            stage.sheet(&info, painter, &sheet);
        })),
    }
    .into()
}

fn stage(ctx: &Context) -> Arc<Mutex<Stage>> {
    ctx.data_mut(|data| {
        Arc::clone(
            data.get_temp_mut_or_default::<Arc<Mutex<Stage>>>(egui::Id::unique("liquid-stage")),
        )
    })
}

#[derive(Clone, Copy, PartialEq)]
struct Surface {
    now: TextureId,
    before: TextureId,
    clock: f32,
    reach: f32,
    origin: Pos2,
    size: egui::Vec2,
    dark: bool,
}

struct Sheet {
    rect: Rect,
    window: egui::Vec2,
    radius: f32,
    color: Color32,
    veil: f32,
    alpha: f32,
    lens: f32,
    shine: f32,
    glow: (Color32, f32),
    page: bool,
    dark: bool,
}

/// How much of the liquid's light the bare window keeps.
const BARE: f32 = 0.78;

/// How much of it a sheet of glass passes on.
fn gain(shine: f32) -> f32 {
    1.0 + 0.12 * shine
}

/// A plain fall from one colour to another, for skins without the liquid.
fn fall(rect: Rect, top: Color32, bottom: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    for (at, color) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.right_bottom(), bottom),
        (rect.left_bottom(), bottom),
    ] {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    egui::Shape::mesh(mesh)
}

/// What lies over the bare surface where no sheet is.
#[derive(Clone, Copy)]
struct Backdrop {
    size: egui::Vec2,
    color: Color32,
    veil: f32,
    /// The veil of the page's own sheet, where it has one.
    page: Option<f32>,
    gain: f32,
    page_gain: f32,
    wash: Option<Wash>,
    dark: bool,
}

impl Backdrop {
    /// The ground a page's rows melt into: its sheet, or the window.
    fn under_page(mut self) -> Self {
        if let Some(veil) = self.page {
            self.veil = veil;
            self.gain = self.page_gain;
        }
        self
    }

    fn wash(&self) -> ([f32; 4], f32) {
        self.wash.map_or(([0.0; 4], 0.0), |wash| {
            let [r, g, b] = rgb(wash.color);
            ([r, g, b, wash.strength], wash.scrolled.max(0.0))
        })
    }
}

fn rgb(color: Color32) -> [f32; 3] {
    [color.r(), color.g(), color.b()].map(|channel| f32::from(channel) / 255.0)
}

/// The GPU's part: made by the first frame that paints, and left out for good
/// when the driver refuses it.
#[derive(Default)]
struct Stage {
    gpu: Option<Gpu>,
    refused: bool,
    drawn: Option<Surface>,
    backdrop: Option<Backdrop>,
}

impl Stage {
    fn covers(&self, frame: &Surface) -> bool {
        self.drawn.is_some_and(|last| {
            last.size == frame.size && last.now == frame.now && last.before == frame.before
        })
    }

    fn gpu(&mut self, gl: &glow::Context) -> Option<&mut Gpu> {
        if self.gpu.is_none() && !self.refused {
            match Gpu::new(gl) {
                Ok(gpu) => self.gpu = Some(gpu),
                Err(error) => {
                    log::warn!("the window keeps a plain background: {error}");
                    self.refused = true;
                }
            }
        }
        self.gpu.as_mut()
    }

    fn surface(
        &mut self,
        info: &egui::PaintCallbackInfo,
        painter: &egui_glow::Painter,
        frame: &Surface,
        backdrop: Backdrop,
    ) {
        let gl = painter.gl();
        let (Some(now), Some(before)) = (painter.texture(frame.now), painter.texture(frame.before))
        else {
            self.drawn = None;
            self.backdrop = None;
            return;
        };
        let moved = self.drawn != Some(*frame);
        let Some(gpu) = self.gpu(gl) else {
            return;
        };
        let size = (vec2(frame.size.x, frame.size.y) / SHRINK)
            .ceil()
            .max(vec2(1.0, 1.0));
        let size = [size.x as i32, size.y as i32];
        unsafe {
            if moved && !gpu.resize(gl, size) {
                gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
                finish(gl);
                self.drawn = None;
                self.backdrop = None;
                return;
            }
            // Both the low-resolution picture and the whole-window pass
            // write opaque pixels. Restore blending for sheets and egui.
            gl.disable(glow::BLEND);
            if moved {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(gpu.target));
                gl.viewport(0, 0, size[0], size[1]);
                gl.disable(glow::SCISSOR_TEST);
                let program = &gpu.liquid;
                program.begin(gl);
                program.texture(gl, "GA", 0, now);
                program.texture(gl, "GB", 1, before);
                program.vec4(
                    gl,
                    "view",
                    [frame.size.x, frame.size.y, size[0] as f32, size[1] as f32],
                );
                program.vec2(gl, "origin", [frame.origin.x, frame.origin.y]);
                program.float(gl, "T", frame.clock);
                program.float(gl, "R", frame.reach);
                program.float(gl, "light", if frame.dark { 0.0 } else { 1.0 });
                gpu.quad.draw(gl);
                gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
                gl.enable(glow::SCISSOR_TEST);
                let port = info.viewport_in_pixels();
                gl.viewport(
                    port.left_px,
                    port.from_bottom_px,
                    port.width_px,
                    port.height_px,
                );
            }
            gpu.backdrop(gl, info, &backdrop);
            gpu.glass.float(gl, "whole", 1.0);
            gpu.quad.draw(gl);
            gl.enable(glow::BLEND);
            finish(gl);
        }
        self.drawn = Some(*frame);
        self.backdrop = Some(backdrop);
    }

    fn dissolve(
        &mut self,
        info: &egui::PaintCallbackInfo,
        painter: &egui_glow::Painter,
        rect: Rect,
        upwards: bool,
        strength: f32,
    ) {
        let gl = painter.gl();
        let Some(backdrop) = self.backdrop.map(Backdrop::under_page) else {
            return;
        };
        let Some(gpu) = self.gpu(gl) else {
            return;
        };
        unsafe {
            gpu.backdrop(gl, info, &backdrop);
            gpu.glass
                .float(gl, "whole", if upwards { 3.0 } else { 2.0 });
            gpu.glass.float(gl, "alpha", strength.min(1.0));
            gpu.glass.vec4(
                gl,
                "box",
                [rect.left(), rect.top(), rect.width(), rect.height()],
            );
            gpu.quad.draw(gl);
            finish(gl);
        }
    }

    fn sheet(
        &mut self,
        info: &egui::PaintCallbackInfo,
        painter: &egui_glow::Painter,
        sheet: &Sheet,
    ) {
        let gl = painter.gl();
        if self.drawn.is_none() {
            return;
        }
        let (wash, scrolled) = self
            .backdrop
            .filter(|_| sheet.page)
            .map_or(([0.0; 4], 0.0), |backdrop| backdrop.wash());
        let Some(gpu) = self.gpu(gl) else {
            return;
        };
        let [r, g, b] = rgb(sheet.color);
        let (color, glow) = sheet.glow;
        let [glow_r, glow_g, glow_b] = rgb(color);
        let program = &gpu.glass;
        unsafe {
            program.begin(gl);
            program.texture(gl, "L", 0, gpu.picture);
            program.screen(gl, info, sheet.window);
            program.float(gl, "whole", 0.0);
            program.float(gl, "light", if sheet.dark { 0.0 } else { 1.0 });
            program.vec4(
                gl,
                "box",
                [
                    sheet.rect.left(),
                    sheet.rect.top(),
                    sheet.rect.width(),
                    sheet.rect.height(),
                ],
            );
            program.float(gl, "rad", sheet.radius);
            program.vec4(gl, "veil", [r, g, b, sheet.veil]);
            program.float(gl, "alpha", sheet.alpha);
            program.float(gl, "bending", sheet.lens);
            program.float(gl, "gain", gain(sheet.shine));
            program.float(gl, "shine", sheet.shine);
            program.vec4(gl, "glow", [glow_r, glow_g, glow_b, glow]);
            program.vec4(gl, "wash", wash);
            program.float(gl, "scrolled", scrolled);
            gpu.quad.draw(gl);
            finish(gl);
        }
    }
}

/// Leaves the bindings egui sets only once per frame as it expects them.
unsafe fn finish(gl: &glow::Context) {
    unsafe {
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.active_texture(glow::TEXTURE0);
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
    }
}

struct Gpu {
    liquid: Program,
    glass: Program,
    quad: Quad,
    target: glow::Framebuffer,
    picture: glow::Texture,
    size: [i32; 2],
}

impl Gpu {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        let liquid = Program::new(
            gl,
            LIQUID,
            &["GA", "GB", "view", "origin", "T", "R", "light"],
        )?;
        let glass = Program::new(
            gl,
            GLASS,
            &[
                "L", "view", "window", "whole", "light", "box", "rad", "veil", "wash", "scrolled",
                "alpha", "bending", "gain", "shine", "glow",
            ],
        )?;
        unsafe {
            let quad = Quad::new(gl)?;
            let target = gl.create_framebuffer()?;
            let picture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(picture));
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            Ok(Self {
                liquid,
                glass,
                quad,
                target,
                picture,
                size: [0; 2],
            })
        }
    }

    /// Sets the glass program up to draw the window behind every sheet.
    unsafe fn backdrop(
        &self,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        backdrop: &Backdrop,
    ) {
        let program = &self.glass;
        let [r, g, b] = rgb(backdrop.color);
        let (wash, scrolled) = backdrop.wash();
        unsafe {
            program.begin(gl);
            program.texture(gl, "L", 0, self.picture);
            program.screen(gl, info, backdrop.size);
            program.float(gl, "light", if backdrop.dark { 0.0 } else { 1.0 });
            program.float(gl, "gain", backdrop.gain);
            program.vec4(gl, "veil", [r, g, b, backdrop.veil]);
            program.vec4(gl, "wash", wash);
            program.float(gl, "scrolled", scrolled);
        }
    }

    /// Gives the picture `size`, and answers whether it can be drawn into.
    unsafe fn resize(&mut self, gl: &glow::Context, size: [i32; 2]) -> bool {
        if self.size == size {
            return true;
        }
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.picture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA as i32,
                size[0],
                size[1],
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.target));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(self.picture),
                0,
            );
            let whole = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            if whole != glow::FRAMEBUFFER_COMPLETE {
                log::warn!("the liquid's picture is incomplete: {whole:#x}");
                return false;
            }
        }
        self.size = size;
        true
    }
}

/// Two triangles over the viewport.
struct Quad {
    array: glow::VertexArray,
    _buffer: glow::Buffer,
}

impl Quad {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let array = gl.create_vertex_array()?;
            let buffer = gl.create_buffer()?;
            gl.bind_vertex_array(Some(array));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
            // One triangle covers the viewport without an internal diagonal.
            let corners: [f32; 6] = [-1., -1., 3., -1., -1., 3.];
            let bytes = corners.map(f32::to_ne_bytes);
            let bytes = bytes.as_flattened();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
            gl.bind_vertex_array(None);
            Ok(Self {
                array,
                _buffer: buffer,
            })
        }
    }

    unsafe fn draw(&self, gl: &glow::Context) {
        unsafe {
            gl.bind_vertex_array(Some(self.array));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
}

struct Program {
    id: glow::Program,
    places: HashMap<&'static str, glow::UniformLocation>,
}

impl Program {
    fn new(gl: &glow::Context, fragment: &str, names: &[&'static str]) -> Result<Self, String> {
        let version = egui_glow::ShaderVersion::get(gl);
        let head = format!(
            "{}\n#define NEW {}\n{}",
            version.version_declaration(),
            i32::from(version.is_new_shader_interface()),
            if version.is_embedded() {
                "precision highp float;\n"
            } else {
                ""
            },
        );
        unsafe {
            let id = gl.create_program()?;
            let mut parts = Vec::new();
            for (kind, source) in [
                (glow::VERTEX_SHADER, VERTEX),
                (glow::FRAGMENT_SHADER, fragment),
            ] {
                let part = gl.create_shader(kind)?;
                gl.shader_source(part, &format!("{head}{source}"));
                gl.compile_shader(part);
                if !gl.get_shader_compile_status(part) {
                    return Err(gl.get_shader_info_log(part));
                }
                gl.attach_shader(id, part);
                parts.push(part);
            }
            gl.bind_attrib_location(id, 0, "corner");
            gl.link_program(id);
            if !gl.get_program_link_status(id) {
                return Err(gl.get_program_info_log(id));
            }
            for part in parts {
                gl.detach_shader(id, part);
                gl.delete_shader(part);
            }
            let places = names
                .iter()
                .filter_map(|name| Some((*name, gl.get_uniform_location(id, name)?)))
                .collect();
            Ok(Self { id, places })
        }
    }

    unsafe fn begin(&self, gl: &glow::Context) {
        unsafe { gl.use_program(Some(self.id)) }
    }

    unsafe fn float(&self, gl: &glow::Context, name: &str, value: f32) {
        unsafe { gl.uniform_1_f32(self.places.get(name), value) }
    }

    unsafe fn vec2(&self, gl: &glow::Context, name: &str, [x, y]: [f32; 2]) {
        unsafe { gl.uniform_2_f32(self.places.get(name), x, y) }
    }

    unsafe fn vec4(&self, gl: &glow::Context, name: &str, [x, y, z, w]: [f32; 4]) {
        unsafe { gl.uniform_4_f32(self.places.get(name), x, y, z, w) }
    }

    unsafe fn texture(&self, gl: &glow::Context, name: &str, unit: u32, texture: glow::Texture) {
        unsafe {
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.uniform_1_i32(self.places.get(name), unit as i32);
        }
    }

    /// Where a fragment is in the window, in points from its top left.
    unsafe fn screen(
        &self,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        window: egui::Vec2,
    ) {
        unsafe {
            self.vec2(
                gl,
                "view",
                [info.screen_size_px[1] as f32, info.pixels_per_point],
            );
            self.vec2(gl, "window", [window.x, window.y]);
        }
    }
}

const VERTEX: &str = "
#if NEW
in vec2 corner;
#else
attribute vec2 corner;
#endif
void main() { gl_Position = vec4(corner, 0.0, 1.0); }
";

/// The surface: the cover's colours folded over themselves, given a height so
/// it can be lit, and kept dark enough for white words.
const LIQUID: &str = "
#if NEW
out vec4 result;
#define SAMPLE texture
#else
#define result gl_FragColor
#define SAMPLE texture2D
#endif
uniform sampler2D GA, GB;
uniform vec4 view;
uniform vec2 origin;
uniform float T, R, light;

vec2 bend(vec2 q) {
    for (int i = 0; i < 4; i++) {
        float f = float(i);
        q += (0.30 / (f + 1.0)) * vec2(sin(q.y * (2.4 + f * 1.3) + T * 0.42 + f * 1.7),
                                       cos(q.x * (2.1 + f * 1.2) - T * 0.35 + f * 2.3));
    }
    return q;
}
float height(vec2 q) {
    return (0.5 + 0.5 * sin(q.x * 4.6 + q.y * 3.4)) * 0.62
         + 0.38 * (0.5 + 0.5 * sin(q.y * 6.2 - q.x * 2.7 + 1.3));
}
vec3 ink(vec3 c, vec3 n) {
    vec3 l = normalize(vec3(-0.45 + 0.25 * sin(T * 0.21), -0.75, 0.62));
    vec3 h = normalize(l + vec3(0.0, 0.0, 1.0));
    float shine = pow(max(dot(n, h), 0.0), 42.0);
    float rim = pow(1.0 - n.z, 2.0);
    vec3 hue = c / (max(c.r, max(c.g, c.b)) + 0.05);
    return c * (0.38 + 1.04 * max(dot(n, l), 0.0)) + hue * shine * 0.25 + hue * rim * 0.13;
}
/* Keeps the colour and only takes light away. */
vec3 calm(vec3 c, float top) {
    float l = dot(pow(max(c, 0.0), vec3(2.2)), vec3(0.2126, 0.7152, 0.0722));
    float k = top * 0.55;
    if (l <= k) return c;
    return c * pow((k + (top - k) * (1.0 - exp(-(l - k) / (top - k)))) / l, 1.0 / 2.2);
}
void main() {
    vec2 at = gl_FragCoord.xy / view.zw;
    vec2 p = vec2(at.x, 1.0 - at.y) * view.xy;
    float wave = 0.0, mixed = 1.0;
    /* R is negative between cover changes. No outgoing surface then. */
    if (R >= 0.0) {
        vec2 v = p - origin;
        float d = length(v), an = atan(v.y, v.x);
        float k = R - d + (sin(an * 3.0 + T * 2.0) * 9.0 + sin(an * 5.0 - T * 1.3) * 6.0) * min(1.0, d / 80.0);
        wave = exp(-k * k / 2600.0);
        mixed = smoothstep(-60.0, 50.0, k);
        p -= v / max(d, 1.0) * wave * 46.0;
    }

    vec2 m = p / 820.0 * 1.75;
    vec2 q = bend(m);
    const float e = 0.006;
    float high = height(q);
    vec2 slope = vec2(height(bend(m + vec2(e, 0.0))) - high,
                      height(bend(m + vec2(0.0, e))) - high) / e;
    vec3 n = normalize(vec3(-slope * 0.30, 1.0));
    vec2 u = q * 0.36 + 0.32 + n.xy * 0.10;
    /* Folded back instead of clamped, so no edge of the cover smears. */
    u = 1.0 - abs(1.0 - mod(u, 2.0));
    vec3 c = ink(SAMPLE(GA, u).rgb, n);
    if (R >= 0.0) c = mix(ink(SAMPLE(GB, u).rgb, n), c, mixed);
    c = calm(c * 1.25, 0.15);
    c += c * wave * 1.1 + wave * 0.02;
    /* A light window keeps the hue and fills up with white. */
    if (light != 0.0) {
        vec3 pale = c / (max(c.r, max(c.g, c.b)) + 0.04);
        c = mix(c, mix(vec3(1.0), pale, 0.42), light);
    }
    result = vec4(c, 1.0);
}
";

/// A sheet over the surface, or, as `whole`, the bare surface.
const GLASS: &str = "
#if NEW
out vec4 result;
#define SAMPLE texture
#else
#define result gl_FragColor
#define SAMPLE texture2D
#endif
uniform sampler2D L;
uniform vec2 view, window;
uniform vec4 box, veil, wash, glow;
uniform float whole, light, rad, scrolled, alpha, bending, gain, shine;

float rounded(vec2 p, vec4 b, float r) {
    vec2 q = abs(p - b.xy - b.zw * 0.5) - b.zw * 0.5 + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.99, 78.23))) * 43758.5); }
/* The page's own colour, falling from the window's top. */
vec3 washed(vec3 c, vec2 p) {
    if (wash.a == 0.0) return c;
    return mix(c, wash.rgb, wash.a * pow(clamp(1.0 - (p.y + scrolled) / 400.0, 0.0, 1.0), 1.6));
}
vec3 below(vec2 p) {
    vec2 u = p / window;
    return SAMPLE(L, vec2(u.x, 1.0 - u.y)).rgb;
}
void main() {
    vec2 p = vec2(gl_FragCoord.x, view.x - gl_FragCoord.y) / view.y;
    /* Hides the steps 8 bits leave in dark, slow gradients. */
    float grain = (hash(gl_FragCoord.xy) - 0.5) / 170.0;
    if (whole > 0.5) {
        vec3 c = below(p) * mix(gain, 1.0, light);
        c = mix(c, veil.rgb, veil.a);
        c = washed(c, p);
        float a = 1.0;
        if (whole > 1.5) {
            a = clamp((p.y - box.y) / box.w, 0.0, 1.0);
            if (whole > 2.5) a = 1.0 - a;
            a = a * a * (3.0 - 2.0 * a) * alpha;
        }
        result = vec4(max(c + grain, 0.0) * a, a);
        return;
    }
    float e = rounded(p, box, rad), soft = 0.75 / view.y;
    float inside = smoothstep(soft, -soft, e);
    float shade = 0.0;
    if (inside < 1.0 && bending != 0.0)
        shade = bending * mix(0.38, 0.10, light) * exp(-max(rounded(p - vec2(0.0, 3.0), box, rad), 0.0) / 5.0);

    /* The rim is a lens: close to it the light comes from further inside. */
    float lens = clamp(1.0 + e / 12.0, 0.0, 1.0);
    lens *= lens * bending;
    vec3 c;
    if (lens == 0.0) {
        /* All three coordinates coincide in the flat part of the sheet. */
        c = below(p);
    } else {
        vec2 out_ = normalize(vec2(rounded(p + vec2(0.5, 0.0), box, rad) - rounded(p - vec2(0.5, 0.0), box, rad),
                                   rounded(p + vec2(0.0, 0.5), box, rad) - rounded(p - vec2(0.0, 0.5), box, rad)) + 1e-5);
        vec2 q = p - out_ * lens * 46.0;
        vec2 split = out_ * lens * 5.0;
        c = vec3(below(q - split).r, below(q).g, below(q + split).b);
    }
    c *= mix(gain + mix(0.10, 0.30, shine) * lens, 1.0, light);
    c = washed(mix(c, veil.rgb, veil.a * (1.0 - mix(0.20, 0.42, shine) * lens)), p);

    float up = clamp(1.0 - (p.y - box.y) / box.w, 0.0, 1.0);
    float line = smoothstep(-1.0 - soft * 2.0, -1.0 + soft, e);
    c += (mix(0.035, 0.08, shine) + mix(0.075, 0.20, shine) * up * up * bending) * line
       * mix(1.0, mix(-0.8, 0.6, shine), light);
    /* Lit edges: a line of the accent, and its light on the sheet. */
    if (glow.a != 0.0)
        c = mix(c, glow.rgb, glow.a * clamp(line + 0.16 * exp(e / 9.0), 0.0, 1.0));
    c = max(c + grain, 0.0);
    result = vec4(c * inside, inside + shade * (1.0 - inside)) * alpha;
}
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_fallback_stays_until_the_same_surface_was_drawn() {
        let frame = Surface {
            now: TextureId::Managed(1),
            before: TextureId::Managed(2),
            clock: 1.0,
            reach: 30.0,
            origin: pos2(60.0, 490.0),
            size: vec2(960.0, 544.0),
            dark: true,
        };
        let mut stage = Stage::default();
        assert!(!stage.covers(&frame));
        stage.drawn = Some(frame);
        assert!(stage.covers(&Surface {
            clock: 2.0,
            reach: 55.0,
            ..frame
        }));
        assert!(!stage.covers(&Surface {
            size: vec2(980.0, 544.0),
            ..frame
        }));
        assert!(!stage.covers(&Surface {
            now: TextureId::Managed(3),
            ..frame
        }));
        assert!(!stage.covers(&Surface {
            before: frame.now,
            ..frame
        }));
    }

    #[test]
    fn resting_playback_reuses_the_background_until_input_resumes() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let art = ArtLoader::new(
            crate::http::plain_builder().no_proxy().build().unwrap(),
            runtime.handle().clone(),
            std::env::temp_dir(),
        );
        let ctx = Context::default();
        let mut liquid = Liquid::default();
        let mut frames = Vec::new();
        for (time, at_rest) in [
            (0.0, false),
            (0.2, false),
            (4.0, true),
            (15.0, true),
            (16.0, false),
            (16.05, false),
            (16.55, false),
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    liquid.paint(
                        ui,
                        &crate::skin::Skin::Aurora.palette(true),
                        &Scene {
                            art: &art,
                            url: Some("fixture"),
                            moving: true,
                            at_rest,
                            veiled: true,
                            wash: None,
                        },
                    );
                },
            );
            output.textures_delta.clear();
            frames.push(liquid.clock);
        }
        assert!(frames[1] > frames[0]);
        assert_eq!(frames[3], frames[1]);
        assert!(frames[5] > frames[3]);
        assert_eq!(
            frames[6], frames[5],
            "a frame long after the last one jumps"
        );
    }

    #[test]
    fn the_surface_comes_to_rest() {
        assert_eq!(momentum(0.0, 7.0), 1.0);
        assert!(momentum(2.0, 7.0) > momentum(4.0, 7.0));
        assert_eq!(momentum(7.0, 7.0), 0.0);
        assert_eq!(momentum(67.0, 7.0), 0.0);
    }

    #[test]
    fn a_new_cover_replaces_the_old_colours_only_once_it_is_ready() {
        let ctx = Context::default();
        let mut liquid = Liquid::default();
        let first = liquid.resting(&ctx, Color32::RED, 1.0);
        liquid.show(first.clone(), 1.0);
        assert!(liquid.spread_from.is_none(), "nothing to spread over");
        let (send, receive) = std::sync::mpsc::channel();
        liquid.url = Some("cover".into());
        liquid.ready = false;
        liquid.incoming = Some(receive);
        assert_eq!(liquid.now.as_ref().unwrap().id(), first.id());
        send.send(Some(crate::images::resting_colours(Color32::BLUE, 1.0)))
            .unwrap();
        let image = liquid
            .incoming
            .as_ref()
            .unwrap()
            .try_recv()
            .unwrap()
            .unwrap();
        let next = ctx.load_texture("next", image, egui::TextureOptions::LINEAR);
        liquid.show(next.clone(), 2.0);
        assert_eq!(liquid.before.as_ref().unwrap().id(), first.id());
        assert_eq!(liquid.now.as_ref().unwrap().id(), next.id());
        assert_eq!(liquid.spread_from, Some(2.0));
    }
}
