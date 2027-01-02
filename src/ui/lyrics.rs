//! The words of the playing track, in a side panel that follows the song.

use egui::{Align, Color32, Frame, Layout, Margin, Rect, Sense, UiBuilder, pos2, vec2};

use crate::app::{App, NowPlaying};
use crate::i18n::{gettext, pgettext};
use crate::model::{Action, Loadable, LyricsPosition, Page};
use crate::theme::{self, Icon};

use super::widgets;

/// The size of the panel's lines: as large as its width carries.
const LINE_SIZE: std::ops::RangeInclusive<f32> = 19.0..=27.0;
const LINE_GAP: f32 = 16.0;
/// How bright the lines to come are, and the ones already sung.
const COMING: f32 = 0.52;
const SUNG: f32 = 0.34;
/// The gap between lines in full screen, wider than the panel's.
const FULLSCREEN_LINE_GAP: f32 = 27.0;
/// Where the line being sung sits, as a fraction of the visible lyrics from
/// the top: high up, so the lines to come fill most of the view.
const SUNG_LINE_AT: f32 = 0.2;

/// How much bigger the line being sung is in full screen.
const SUNG_LINE_GROWTH: f32 = 1.15;

/// How far the top of a `line_height` row sits from the top of the view when
/// it is scrolled to where a sung line sits. A row too tall to rise that far
/// sits at the top instead.
fn above_sung_line(viewport: f32, line_height: f32) -> f32 {
    (viewport * SUNG_LINE_AT - line_height / 2.0).max(0.0)
}

/// Scrolls so the middle of `line` sits `SUNG_LINE_AT` of the way down the
/// visible lyrics.
fn show_sung_line(ui: &egui::Ui, line: Rect, animation: Option<egui::style::ScrollAnimation>) {
    let above = above_sung_line(ui.clip_rect().height(), line.height());
    let target = Rect::from_min_max(pos2(line.left(), line.top() - above), line.max);
    match animation {
        Some(animation) => ui.scroll_to_rect_animation(target, Some(Align::Min), animation),
        None => ui.scroll_to_rect(target, Some(Align::Min)),
    }
}

fn lyrics_position(
    synced: bool,
    active: Option<usize>,
    position_ms: u32,
    duration_ms: u32,
) -> LyricsPosition {
    if synced {
        LyricsPosition::Line(active)
    } else {
        LyricsPosition::Clock {
            position_ms,
            duration_ms,
        }
    }
}

/// Target vertical coordinate to centre for untimed lyrics at `position_ms`
/// within `duration_ms`, clamped to the reachable scroll range. Returns `None`
/// when the lyrics already fit inside the viewport or duration is zero.
fn unsynced_scroll_center(
    content_top: f32,
    content_height: f32,
    viewport_height: f32,
    position_ms: u32,
    duration_ms: u32,
) -> Option<f32> {
    if duration_ms == 0 {
        return None;
    }
    let total_height = content_height + UNSYNCED_END_ROOM;
    if total_height <= viewport_height {
        return None;
    }
    let fraction = (f64::from(position_ms) / f64::from(duration_ms)).clamp(0.0, 1.0) as f32;
    let max_offset = total_height - viewport_height;
    let target_offset = (content_height * fraction - viewport_height * 0.5).clamp(0.0, max_offset);
    Some(content_top + target_offset + viewport_height * 0.5)
}

/// Scrolls so the estimated reading position for untimed lyrics sits in view,
/// without asking egui to animate past the ends of the scroll range.
fn show_unsynced_position(
    ui: &egui::Ui,
    viewport_height: f32,
    position_ms: u32,
    duration_ms: u32,
    animation: Option<egui::style::ScrollAnimation>,
) {
    let content = ui.min_rect();
    let Some(y) = unsynced_scroll_center(
        content.top(),
        content.height(),
        viewport_height,
        position_ms,
        duration_ms,
    ) else {
        return;
    };
    let target = Rect::from_min_max(
        pos2(content.left(), y - 0.5),
        pos2(content.right(), y + 0.5),
    );
    match animation {
        Some(animation) => ui.scroll_to_rect_animation(target, Some(Align::Center), animation),
        None => ui.scroll_to_rect(target, Some(Align::Center)),
    }
}

/// The empty room to leave past the last line so the line being sung can
/// rise to where a sung line sits. `content_below` runs from that line's
/// centre to the last line's bottom plus the gap after it: once it already
/// reaches that far, no room is needed, and none is needed when no line is
/// being sung. A row too tall to rise to that position uses the same clamped
/// target as `show_sung_line`.
fn room_after_sung_line(viewport: f32, line_height: f32, content_below: Option<f32>) -> f32 {
    content_below.map_or(0.0, |below| {
        (viewport - above_sung_line(viewport, line_height) - line_height / 2.0 - below).max(0.0)
    })
}

/// The room from the sung line's centre to the last line's bottom, plus the
/// gap the drawing loop leaves after the last line.
fn content_below_sung_line(
    sung_center: Option<f32>,
    last_bottom: f32,
    trailing_gap: f32,
) -> Option<f32> {
    sung_center.map(|center| (last_bottom - center).max(0.0) + trailing_gap)
}

/// The room to leave past the last lyric line. Timed words leave only what
/// the sung line still needs to rise; words without timing have no line to
/// raise, so they keep just this small floor.
const UNSYNCED_END_ROOM: f32 = 60.0;

fn end_room(viewport: f32, synced: bool, line_height: f32, content_below: Option<f32>) -> f32 {
    if synced {
        room_after_sung_line(viewport, line_height, content_below)
    } else {
        UNSYNCED_END_ROOM
    }
}

/// How long a line takes to light up or fade.
const LIGHT_UP_SECONDS: f32 = 0.22;

fn blend(from: egui::Color32, to: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    egui::Color32::from(egui::Rgba::from(from) * (1.0 - t) + egui::Rgba::from(to) * t)
}

/// What a line `grown` times its quiet size is drawn from: the size its
/// letters are laid out at, as a multiple of the quiet size, and how far
/// that picture is then scaled. Letters are only ever drawn at the quiet
/// and the sung size. The font atlas keeps every letter at every size it
/// was asked for until it is full, so a line growing through a size of its
/// own each frame fills it with letters used once, up to a gigabyte (#954).
fn drawn_from(grown: f32) -> (f32, f32) {
    if grown < (1.0 + SUNG_LINE_GROWTH) / 2.0 {
        (1.0, grown)
    } else {
        (SUNG_LINE_GROWTH, grown / SUNG_LINE_GROWTH)
    }
}

/// `galley` drawn `scale` times as large, from the letters it already has
/// in the font atlas.
fn scaled(galley: std::sync::Arc<egui::Galley>, scale: f32) -> std::sync::Arc<egui::Galley> {
    if scale == 1.0 {
        return galley;
    }
    let mut shape = egui::epaint::TextShape::new(pos2(0.0, 0.0), galley, Color32::TRANSPARENT);
    shape.transform(egui::emath::TSTransform::from_scaling(scale));
    // That scales the rows and their letters, and leaves each glyph where
    // and as large as it was laid out. The emoji plugin paints its pictures
    // from the glyphs, so they go along.
    for placed in &mut std::sync::Arc::make_mut(&mut shape.galley).rows {
        for glyph in &mut std::sync::Arc::make_mut(&mut placed.row).glyphs {
            glyph.pos *= scale;
            glyph.advance_width *= scale;
            glyph.line_height *= scale;
            glyph.font_ascent *= scale;
            glyph.font_height *= scale;
            glyph.font_face_ascent *= scale;
            glyph.font_face_height *= scale;
            glyph.uv_rect.offset *= scale;
            glyph.uv_rect.size *= scale;
        }
    }
    shape.galley
}

/// How much of a word the song has reached, from 0 to 1. A word fills over
/// the time it takes, which is until the next word starts.
fn word_fill(at_ms: u32, until_ms: u32, position_ms: u32) -> f32 {
    if position_ms <= at_ms {
        return 0.0;
    }
    if until_ms <= at_ms {
        return 1.0;
    }
    ((position_ms - at_ms) as f32 / (until_ms - at_ms) as f32).clamp(0.0, 1.0)
}

/// How long the last word of a line fills when nothing says where it ends.
/// Without this, a word before a break would keep filling until the singer
/// comes back.
const LAST_WORD_MS: u32 = 1_500;

/// When the word at `index` has filled: when the next word starts, or, for
/// the last word, when the next line does at `until_ms`, `LAST_WORD_MS` at
/// most. A word fills at once when the desktop asks for less motion.
fn word_until(
    line: &crate::lyrics::Line,
    index: usize,
    until_ms: Option<u32>,
    reduced: bool,
) -> u32 {
    let at = line.words[index].at_ms;
    if reduced {
        return at;
    }
    match line.words.get(index + 1) {
        Some(next) => next.at_ms,
        None => until_ms.map_or(at, |until| until.min(at.saturating_add(LAST_WORD_MS))),
    }
}

/// Estimate only while drawing the current line. Never change cached timing
/// or guess across an instrumental gap. Offsets are bytes, weights are chars.
fn estimated_words(
    line: &crate::lyrics::Line,
    until: Option<u32>,
    now: u32,
    reduced: bool,
) -> Option<std::sync::Arc<crate::lyrics::Line>> {
    if reduced || !line.words.is_empty() || !(line.at_ms?..until?).contains(&now) {
        return None;
    }
    // Drawing and the repaint scheduler ask for the same line. Reuse its
    // Unicode boundaries, including negative results, without hashing the song.
    struct Estimate {
        end: Option<u32>,
        start: Option<u32>,
        text: String,
        line: Option<std::sync::Arc<crate::lyrics::Line>>,
    }
    thread_local! { static LAST:std::cell::RefCell<Option<Estimate>>=const{std::cell::RefCell::new(None)}; }
    LAST.with_borrow_mut(|cache| {
        if let Some(hit) = cache
            && hit.end == until
            && hit.start == line.at_ms
            && hit.text == line.text
        {
            return hit.line.clone();
        }
        let result = estimate_line(line, until, now, reduced).map(std::sync::Arc::new);
        *cache = Some(Estimate {
            end: until,
            start: line.at_ms,
            text: line.text.clone(),
            line: result.clone(),
        });
        result
    })
}

fn estimate_line(
    line: &crate::lyrics::Line,
    until: Option<u32>,
    now: u32,
    reduced: bool,
) -> Option<crate::lyrics::Line> {
    let start = line.at_ms?;
    let end = until?;
    if reduced
        || !line.words.is_empty()
        || !(start..end).contains(&now)
        || !(500..=12_000).contains(&(end - start))
        || crate::bidi::is_rtl(&line.text)
    {
        return None;
    }
    let text = line.text.trim();
    let weight = text.chars().count() as u64;
    let mut boundary = true;
    let mut words = Vec::new();
    for (i, (byte, ch)) in text.char_indices().enumerate() {
        if boundary && !ch.is_whitespace() {
            words.push(crate::lyrics::Word {
                start: line.text.len() - line.text.trim_start().len() + byte,
                at_ms: start + (u64::from(end - start) * i as u64 / weight) as u32,
            });
        }
        boundary = ch.is_whitespace();
    }
    (words.len() > 1).then(|| crate::lyrics::Line {
        words,
        ..line.clone()
    })
}

/// How often a word that is filling is drawn again at the most: every refresh
/// of a display of up to 150 Hz and every other one of a faster display, like
/// the spinner. A little shorter than the frame it stands for.
const FILL_FRAME: std::time::Duration = std::time::Duration::from_micros(6_500);

/// The same while another window is in front, and for the lyrics' own window.
const FILL_FRAME_BEHIND: std::time::Duration = std::time::Duration::from_millis(16);

/// The steps a letter fills in, each a fraction of a pixel wide. The soft edge
/// is many pixels wide, so more frames than this cannot be told apart.
const LETTER_STEPS: u64 = 32;

/// How long one step of a word of `letters` sung for `length_ms` stays the
/// same: a held one moves slowly and needs fewer frames.
fn fill_frame(length_ms: u32, letters: usize) -> std::time::Duration {
    let steps = LETTER_STEPS * letters.max(1) as u64;
    std::time::Duration::from_micros(u64::from(length_ms) * 1_000 / steps)
        .clamp(FILL_FRAME, std::time::Duration::from_millis(66))
}

/// How long until `line` looks different at `position_ms`: a frame while a
/// word fills, the time to the next word before it starts, and `None` once
/// every word has filled, or for a line that does not fill.
fn next_fill(
    line: &crate::lyrics::Line,
    until_ms: Option<u32>,
    position_ms: u32,
    reduced: bool,
) -> Option<std::time::Duration> {
    if crate::bidi::is_rtl(&line.text) {
        return None;
    }
    let estimate = estimated_words(line, until_ms, position_ms, reduced);
    let line = estimate.as_deref().unwrap_or(line);
    (0..line.words.len())
        .filter_map(|index| {
            let word = &line.words[index];
            // A stamp with no word after it only ends the word before.
            let sung = line.text.get(word.start..line.word_end(index));
            let letters = sung.map_or(0, |sung| sung.trim().chars().count());
            if letters == 0 {
                return None;
            }
            if position_ms <= word.at_ms {
                // A word starts to fill just past its stamp.
                let wait = u64::from(word.at_ms - position_ms) + 1;
                Some(std::time::Duration::from_millis(wait))
            } else {
                {
                    let until = word_until(line, index, until_ms, reduced);
                    (position_ms < until).then(|| fill_frame(until - word.at_ms, letters))
                }
            }
        })
        .min()
}

/// Asks for the frames a line filling word by word needs, and for no others:
/// none while the song is paused or nobody can see the window, none for a
/// line scrolled out of view (`sung_in_view`), and between words, after the
/// last word and between lines only the one that starts the next word.
fn repaint_while_filling(
    ctx: &egui::Context,
    app: &App,
    now: &crate::app::NowPlaying,
    lyrics: &crate::lyrics::Lyrics,
    active: Option<usize>,
    sung_in_view: bool,
) {
    if !now.playing || !lyrics.synced || app.motion_fps().is_none() {
        return;
    }
    let next = lyrics.lines.get(active.map_or(0, |index| index + 1));
    let next_at = next.and_then(|line| line.at_ms);
    let filling = active
        .filter(|_| sung_in_view)
        .and_then(|index| lyrics.lines.get(index))
        .and_then(|line| next_fill(line, next_at, now.position_ms, crate::motion::reduced(ctx)))
        .map(|wait| {
            if app.motion_fps() == Some(0) {
                wait
            } else {
                wait.max(FILL_FRAME_BEHIND)
            }
        });
    // The next line's first word fills from its start, so be there for it.
    let gap = active
        .and_then(|index| lyrics.lines.get(index))
        .filter(|line| sung_in_view && line.text.is_empty() && !crate::motion::reduced(ctx))
        .map(|_| std::time::Duration::from_millis(32));
    let next_line = next_at.map(|at| {
        std::time::Duration::from_millis(u64::from(at.saturating_sub(now.position_ms)) + 1)
    });
    if let Some(wait) = [filling, next_line, gap].into_iter().flatten().min() {
        ctx.request_repaint_after(wait);
    }
}

/// The colours a sung line fills between: `quiet` until the song reaches a
/// word, `bright` once it has.
#[derive(Clone, Copy)]
struct Filling {
    quiet: Color32,
    bright: Color32,
}

/// Keep the typeset line in egui's cache. Only the current line's vertex
/// colours move, so the highlight never changes kerning, wrapping or atlas size.
/// Word offsets are UTF-8 bytes, while rows count characters.
fn sung_galley(
    painter: &egui::Painter,
    line: &crate::lyrics::Line,
    until_ms: Option<u32>,
    position_ms: u32,
    font: egui::FontId,
    wrap_width: f32,
    colours: Filling,
) -> Option<std::sync::Arc<egui::Galley>> {
    let reduced = crate::motion::reduced(painter.ctx());
    let estimate = estimated_words(line, until_ms, position_ms, reduced);
    let line = estimate.as_deref().unwrap_or(line);
    if line.words.is_empty() || crate::bidi::is_rtl(&line.text) {
        return None;
    }
    let mut job =
        egui::text::LayoutJob::simple(line.text.clone(), font, colours.bright, wrap_width);
    job.wrap.break_anywhere = false;
    let mut galley = painter.layout_job(job);
    let count = line.words.partition_point(|word| word.at_ms <= position_ms);
    let (cursor, strength) = if count == 0 {
        (0.0, 0.0)
    } else {
        let index = count - 1;
        let word = &line.words[index];
        let tail = word_until(line, index, until_ms, reduced);
        let fraction = word_fill(word.at_ms, tail, position_ms);
        let prefix = line.text.get(..word.start)?;
        let current = line.text.get(word.start..line.word_end(index))?;
        let width = if fraction >= 1.0 {
            current
        } else {
            current.trim_end()
        };
        (
            prefix.chars().count() as f32 + fraction * width.chars().count() as f32,
            if reduced {
                0.0
            } else {
                (std::f32::consts::PI * fraction).sin().max(0.0)
            },
        )
    };
    let mut first = 0;
    for placed in &mut std::sync::Arc::make_mut(&mut galley).rows {
        let last = first + placed.char_count_including_newline().0;
        let row = std::sync::Arc::make_mut(&mut placed.row);
        let col = cursor.floor() as usize;
        let x = col.saturating_sub(first);
        let offset = |index: usize| row.glyphs.get(index).map_or(row.size.x, |g| g.pos.x);
        let front = egui::lerp(offset(x)..=offset(x + 1), cursor.fract());
        let feather = (row.height() * 0.32).max(1.0);
        let lift = row.height() * 0.055 * strength;
        for v in &mut row.visuals.mesh.vertices {
            let distance = (front - v.pos.x) / feather;
            let part = if cursor <= first as f32 {
                0.0
            } else if cursor >= last as f32 {
                1.0
            } else if reduced {
                f32::from(distance >= 0.0)
            } else {
                (0.5 + distance).clamp(0.0, 1.0)
            };
            v.color = colours.quiet.lerp_to_gamma(colours.bright, part);
            if col >= first && col < last {
                v.pos.y -= lift * (1.0 - distance.abs() * 0.24).clamp(0.0, 1.0).powi(2);
            }
        }
        first = last;
    }
    Some(galley)
}

pub fn side_panel(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let fit = super::yielding_panel(
        ui,
        "lyrics-panel",
        theme::SIDE_PANEL_MIN_WIDTH..=640.0,
        app.settings.lyrics_width,
        ui.available_width() - super::topbar::least_width(ui.ctx()),
    );
    let panel = egui::Panel::right("lyrics-panel")
        .resizable(true)
        .default_size(app.settings.lyrics_width)
        .size_range(fit.range.clone())
        .show_separator_line(false)
        .frame(super::sheet_frame(Margin::same(12), false, true));
    let response = panel.show(ui, |ui| {
        super::enter_panel(ui, "lyrics-came", false, |ui| {
            super::sheet(ui, &palette, Margin::same(12), crate::liquid::Glass::Side);
            let window_controls = super::window_controls_reservation(
                ui.ctx(),
                app.show_queue_panel,
                app.show_lyrics_panel,
                ui.available_width(),
            );
            let title = gettext(app.locale, "Lyrics");
            let (mut close, mut expand) = (false, false);
            super::panel_header(
                ui,
                window_controls.lyrics,
                |ui| {
                    ui.add_space(4.0);
                    theme::text(ui, title, theme::bold(18.0), palette.text);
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
                    expand = theme::icon_button(
                        ui,
                        Icon::Expand,
                        18.0,
                        palette.secondary,
                        palette.text,
                        &gettext(app.locale, "Full screen lyrics"),
                    )
                    .clicked();
                },
            );
            if close {
                app.actions.push(Action::ToggleLyricsPanel);
            }
            if expand {
                app.actions.push(Action::SetLyricsFullscreen(true));
            }
            contents(app, ui);
        })
    });
    let current_width = response.response.rect.width();
    if (app.settings.lyrics_width - current_width).abs() > 1.0
        && super::panel_dragged(ui, "lyrics-panel")
    {
        app.settings.lyrics_width = current_width;
        app.actions.push(Action::SettingsChanged);
    }
}

fn contents(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let Some(now) = app.now_playing() else {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Mic,
            &gettext(app.locale, "Nothing playing"),
            &gettext(app.locale, "Play a song to see its lyrics."),
        );
        return;
    };
    let lyrics = match &app.lyrics {
        Loadable::NotLoaded | Loadable::Loading => {
            if !app.network_reachable {
                widgets::empty_state(
                    ui,
                    &palette,
                    Icon::WifiOff,
                    &gettext(app.locale, "You're offline"),
                    &gettext(
                        app.locale,
                        "Rustifly will reconnect automatically when your connection returns.",
                    ),
                );
            } else {
                widgets::loading_row(ui, &palette, app.locale);
            }
            return;
        }
        Loadable::Failed(error) => {
            if !app.network_reachable {
                widgets::empty_state(
                    ui,
                    &palette,
                    Icon::WifiOff,
                    &gettext(app.locale, "You're offline"),
                    &gettext(
                        app.locale,
                        "Rustifly will reconnect automatically when your connection returns.",
                    ),
                );
                return;
            }
            let message = gettext(
                app.locale,
                // Translators: Keep {error} unchanged. It is the original failure detail.
                "Couldn't fetch the lyrics: {error}",
            )
            .replace("{error}", error);
            ui.add_space(8.0);
            theme::text(ui, message, theme::regular(13.0), palette.secondary);
            ui.add_space(8.0);
            if theme::pill_button(ui, &palette, &gettext(app.locale, "Try again"), false).clicked()
            {
                app.request_lyrics();
            }
            return;
        }
        Loadable::Loaded(None) => {
            widgets::empty_state(
                ui,
                &palette,
                Icon::Mic,
                &gettext(app.locale, "No lyrics"),
                &gettext(app.locale, "No lyrics found for this track."),
            );
            return;
        }
        Loadable::Loaded(Some(lyrics)) if lyrics.instrumental => {
            widgets::empty_state(
                ui,
                &palette,
                Icon::Music,
                &gettext(app.locale, "Instrumental"),
                &gettext(app.locale, "No timed lyrics for this track."),
            );
            return;
        }
        Loadable::Loaded(Some(lyrics)) => lyrics,
    };

    let offset = if lyrics.synced {
        timing_offset(app, &now.uri)
    } else {
        0
    };
    let mut now = now;
    now.position_ms = now.position_ms.saturating_add_signed(offset);
    extra_line(app, ui, &now);
    let active = lyrics.active_line(now.position_ms);
    let position = lyrics_position(lyrics.synced, active, now.position_ms, now.duration_ms);
    let follow = app.lyrics_following && app.lyrics_line_shown != Some(position);
    // Every line has the sung line's weight and size, so lighting one up
    // never moves a word.
    let size = (ui.available_width() * 0.07).clamp(*LINE_SIZE.start(), *LINE_SIZE.end());
    let font = theme::bold(size);
    let wrap = (ui.available_width() - 20.0).max(80.0);
    let animation = crate::motion::scroll(ui.ctx(), 0.5);
    let room = ui.available_rect_before_wrap();
    let mut viewport = room;
    let manual = !app.lyrics_following;
    if manual {
        viewport.max.y -= 60.0_f32.min(room.height().max(0.0) * 0.5);
    }
    ui.spacing_mut().scroll.fade.strength = 0.0;
    let mut sung_in_view = false;
    let scroll = crate::autoscroll::show(
        ui,
        "lyrics-scroll",
        egui::ScrollArea::vertical()
            .max_height(viewport.height())
            .auto_shrink([false, false]),
        egui::Vec2b::new(false, true),
        |ui| {
            // Before the first line there is nothing to highlight, so the
            // panel sits at the top rather than wherever it was left.
            if follow && lyrics.synced && active.is_none() {
                let top = ui.cursor().min;
                ui.scroll_to_rect_animation(
                    egui::Rect::from_min_size(top, egui::vec2(1.0, 1.0)),
                    Some(Align::Min),
                    animation,
                );
            }
            ui.add_space(12.0);
            // Where the line being sung and the last line end, for the room
            // the last line needs below it.
            let mut sung_center = None;
            let mut sung_height = 0.0;
            let mut last_bottom = 0.0;
            for (index, line) in lyrics.lines.iter().enumerate() {
                let is_active = active == Some(index);
                let lit = ui.ctx().animate_bool_with_time(
                    egui::Id::unique("lyric-line").with(index),
                    is_active,
                    crate::motion::seconds(ui.ctx(), LIGHT_UP_SECONDS),
                );
                let rest = match active {
                    Some(active) if index < active => SUNG,
                    _ if lyrics.synced => COMING,
                    _ => 0.9,
                };
                let quiet = palette
                    .text
                    .gamma_multiply(ui.ctx().animate_value_with_time(
                        egui::Id::unique("lyric-rest").with(index),
                        rest,
                        crate::motion::seconds(ui.ctx(), 0.4),
                    ));
                let color = blend(quiet, palette.text, lit);
                // A timed line with no words is the band playing on.
                let text = if line.text.is_empty() && lyrics.synced {
                    "\u{266a}"
                } else {
                    line.text.as_str()
                };
                let sense = if lyrics.synced {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let next_at = lyrics.lines.get(index + 1).and_then(|line| line.at_ms);
                let galley = is_active
                    .then(|| {
                        sung_galley(
                            ui.painter(),
                            line,
                            next_at,
                            now.position_ms,
                            font.clone(),
                            wrap,
                            Filling {
                                quiet,
                                bright: color,
                            },
                        )
                    })
                    .flatten()
                    .unwrap_or_else(|| {
                        crate::bidi::layout(
                            ui.painter(),
                            text,
                            font.clone(),
                            color,
                            wrap,
                            usize::MAX,
                            None,
                        )
                    });
                // Lines come out of nothing at the top and bottom edges
                // instead of being cut through.
                let center = ui.cursor().top() + galley.size().y * 0.5;
                let edge = ((center - viewport.top()).min(viewport.bottom() - center)
                    / (size * 2.2))
                    .clamp(0.0, 1.0);
                let ground = ui.painter().add(egui::Shape::Noop);
                let response = ui
                    .horizontal(|ui| {
                        ui.add_space(6.0);
                        let depth = if app.lyrics_following
                            && lyrics.synced
                            && !ui.rect_contains_pointer(egui::Rect::from_min_size(
                                ui.cursor().min,
                                galley.size(),
                            )) {
                            1.0 - 0.19
                                * ((center - viewport.center().y).abs()
                                    / (viewport.height().max(1.0) * 0.5))
                                    .min(1.)
                                    .powi(2)
                        } else {
                            1.0
                        };
                        ui.multiply_opacity(depth * edge * edge * (3.0 - 2.0 * edge));
                        if line.text.is_empty() && lyrics.synced {
                            instrumental(ui, size, color, now.position_ms, is_active)
                        } else {
                            ui.add(egui::Label::new(galley).sense(sense))
                        }
                    })
                    .inner;
                if lyrics.synced && response.hovered() && !is_active {
                    ui.painter().set(
                        ground,
                        egui::Shape::rect_filled(
                            response.rect.expand2(vec2(8.0, 6.0)),
                            9.0,
                            palette.surface,
                        ),
                    );
                }
                let response = if lyrics.synced {
                    response.on_hover_cursor(egui::CursorIcon::PointingHand)
                } else {
                    response
                };
                crate::autoscroll::row(ui, &response);
                let rect = response.rect;
                if is_active {
                    sung_center = Some(rect.center().y);
                    sung_height = rect.height();
                    sung_in_view = ui.clip_rect().intersects(rect);
                }
                last_bottom = rect.bottom();
                if lyrics.synced
                    && response.clicked()
                    && let Some(at_ms) = line.at_ms
                {
                    app.actions
                        .push(Action::Seek(at_ms.saturating_add_signed(-offset)));
                    app.lyrics_following = true;
                }
                if is_active && follow {
                    show_sung_line(ui, rect, Some(animation));
                }
                ui.add_space(LINE_GAP);
            }
            // Words without timing can only be followed by the clock: sit
            // at the part of the text the song is probably at.
            if follow && !lyrics.synced {
                show_unsynced_position(
                    ui,
                    ui.clip_rect().height(),
                    now.position_ms,
                    now.duration_ms,
                    Some(animation),
                );
            }
            // Room for the last line to rise to where a sung line sits, only
            // as far as the line being sung still has to rise.
            ui.add_space(end_room(
                ui.clip_rect().height(),
                lyrics.synced,
                sung_height,
                content_below_sung_line(sung_center, last_bottom, LINE_GAP),
            ));
        },
    );
    crate::autoscroll::lyrics(ui, scroll.id);
    repaint_while_filling(ui.ctx(), app, &now, lyrics, active, sung_in_view);
    // Scrolling by hand means the reader wants to look elsewhere; the
    // Follow button in the header picks the song back up.
    if ui.rect_contains_pointer(scroll.inner_rect)
        && ui.input(|input| input.smooth_scroll_delta.y != 0.0)
    {
        app.lyrics_following = false;
    }
    app.lyrics_line_shown = Some(position);
    if manual && !app.lyrics_following {
        follow_button(app, ui, room);
    }
}

/// The way back to the song, floating over the lyrics' foot once the reader
/// has scrolled away from it.
fn follow_button(app: &mut App, ui: &mut egui::Ui, over: Rect) {
    let palette = app.palette;
    let came = crate::motion::entrance(ui.ctx(), egui::Id::unique("lyrics-follow"), 0.22);
    let place = Rect::from_min_max(
        pos2(over.left(), over.bottom() - 52.0 + 10.0 * (1.0 - came)),
        pos2(over.right(), over.bottom()),
    );
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(place)
            .layout(Layout::top_down(Align::Center)),
    );
    row.multiply_opacity(came);
    if theme::pill_button(
        &mut row,
        &palette,
        &pgettext(app.locale, "lyrics", "Follow"),
        true,
    )
    .clicked()
    {
        app.lyrics_following = true;
        app.lyrics_line_shown = None;
    }
}

pub fn fullscreen(app: &mut App, ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(Frame::new())
        .show(ui, |ui| {
            let rect = ui.max_rect();
            let palette = app.palette.skin.palette(true);
            background(ui, &palette, rect);
            let tint = app.now_playing_tint().unwrap_or(palette.surface_active);
            let phase = if crate::motion::reduced(ui.ctx()) {
                0.0
            } else {
                app.reading_now()
                    .map_or(0.0, |song| (song.position_ms as f32 * 0.00029).sin())
            };
            let focus = rect.lerp_inside(egui::vec2(0.23 + phase * 0.042, 0.39));
            bloom(
                ui,
                focus,
                rect.size() * 0.66,
                tint.lerp_to_gamma(Color32::from_rgb(128, 112, 224), 0.28)
                    .gamma_multiply(0.56),
            );
            bloom(
                ui,
                rect.lerp_inside(egui::vec2(0.87, 0.73 + phase * 0.045)),
                rect.size() * 0.56,
                tint.lerp_to_gamma(Color32::from_rgb(75, 135, 205), 0.38)
                    .gamma_multiply(0.25),
            );
            let top = theme::titlebar_inset(ui.ctx()) + 19.0;
            if rect.width() >= COVER_BESIDE_MIN_WIDTH && app.reading_now().is_some() {
                with_cover(app, ui, rect, top);
                return;
            }
            let width = fullscreen_content_width(rect.width());
            let region = Rect::from_min_max(
                pos2(rect.center().x - width / 2.0, rect.top() + top),
                pos2(rect.center().x + width / 2.0, rect.bottom()),
            );
            let mut content = ui.new_child(UiBuilder::new().max_rect(region));
            fullscreen_header(app, &mut content);
            content.add_space(20.0);
            track_heading(app, &mut content);
            content.add_space(16.0);
            fullscreen_contents(app, &mut content);
        });
}

/// The widest the lyrics get beside the cover, so lines stay easy to read.
const LYRICS_BESIDE_WIDTH: f32 = 640.0;

/// The narrowest window that shows the cover beside the lyrics; narrower
/// ones keep a single column with a small cover in the heading.
const COVER_BESIDE_MIN_WIDTH: f32 = 900.0;

/// Full screen with the cover large: beside the lyrics when there are
/// words to follow, and alone in the middle when there are none, a calm
/// view of what is playing.
fn with_cover(app: &mut App, ui: &mut egui::Ui, rect: Rect, top: f32) {
    let outer = Rect::from_min_max(
        pos2(rect.left() + 48.0, rect.top() + top),
        pos2(rect.right() - 48.0, rect.bottom() - 40.0),
    );
    let mut header = ui.new_child(UiBuilder::new().max_rect(outer));
    fullscreen_header(app, &mut header);
    let below = Rect::from_min_max(
        pos2(outer.left(), header.min_rect().bottom() + 24.0),
        outer.max,
    );
    // The cover moves aside only for words to read. While they load it
    // stays in the middle, so a song that turns out to have none never
    // moves at all.
    let words = matches!(&app.lyrics, Loadable::Loaded(Some(lyrics)) if !lyrics.instrumental);
    // The queue docks right while its flag is on, in both arrangements.
    // Without it the room below is untouched, preserving the stock layout.
    let gap = 64.0;
    let queue_width = if app.show_queue_panel {
        // Shared with the side panel's persisted width; the column's drag
        // strip below writes the same field.
        app.settings.queue_width.clamp(
            super::queue::FULLSCREEN_COLUMN_MIN,
            super::queue::FULLSCREEN_COLUMN_MAX,
        )
    } else {
        0.0
    };
    let queue_gap = if app.show_queue_panel { gap } else { 0.0 };
    let lyrics_end = below.right() - queue_width - queue_gap;
    if app.show_queue_panel {
        let queue_rect = Rect::from_min_max(
            pos2(below.right() - queue_width, below.top()),
            pos2(below.right(), below.bottom()),
        );
        let mut queue_ui = ui.new_child(UiBuilder::new().max_rect(queue_rect));
        super::queue::fullscreen_column(app, &mut queue_ui);
    }
    if words {
        if app.show_queue_panel {
            // The cover docks left; the lyrics take the middle that remains.
            let room = lyrics_end - below.left();
            let side = (room * 0.42).min(below.height() - 90.0).clamp(160.0, 520.0);
            let column = Rect::from_min_size(
                pos2(below.left(), below.center().y - (side + 90.0) / 2.0),
                vec2(side, side + 90.0),
            );
            big_cover(app, ui, column, Align::Min);
            let lyrics_avail = lyrics_end - column.right() - gap;
            let lyrics_width = lyrics_avail.clamp(80.0, LYRICS_BESIDE_WIDTH);
            // Centre the block between the cover and the queue when there is
            // room to spare; it hugs the cover on narrow windows.
            let lyrics_x = column.right() + gap + (lyrics_avail - lyrics_width).max(0.0) / 2.0;
            let lyrics = Rect::from_min_max(
                pos2(lyrics_x, below.top()),
                pos2(lyrics_x + lyrics_width, below.bottom()),
            );
            let mut content = ui.new_child(UiBuilder::new().max_rect(lyrics));
            fullscreen_contents(app, &mut content);
        } else {
            // The cover and the lyrics are one group, centred in the window.
            let side = (below.width() * 0.38)
                .min(below.height() - 90.0)
                .clamp(200.0, 520.0);
            let lyrics_width = (below.width() - side - gap).min(LYRICS_BESIDE_WIDTH);
            let left = below.center().x - (side + gap + lyrics_width) / 2.0;
            let column = Rect::from_min_size(
                pos2(left, below.center().y - (side + 90.0) / 2.0),
                vec2(side, side + 90.0),
            );
            big_cover(app, ui, column, Align::Min);
            let lyrics = Rect::from_min_max(
                pos2(column.right() + gap, below.top()),
                pos2(column.right() + gap + lyrics_width, below.bottom()),
            );
            let mut content = ui.new_child(UiBuilder::new().max_rect(lyrics));
            fullscreen_contents(app, &mut content);
        }
    } else {
        let span = Rect::from_min_max(
            pos2(below.left(), below.top()),
            pos2(lyrics_end, below.bottom()),
        );
        // Without the queue the span is the whole room, matching the stock
        // centred cover exactly.
        let min_side = if app.show_queue_panel { 160.0 } else { 200.0 };
        let side = (span.height() - 140.0)
            .min(span.width() * 0.5)
            .clamp(min_side, 560.0);
        let column = Rect::from_center_size(span.center(), vec2(side, side + 90.0));
        big_cover(app, ui, column, Align::Center);
        // Why there are no words, quietly, under the song, or that they
        // are still being fetched.
        let (heading, detail) = match &app.lyrics {
            Loadable::Loaded(Some(_)) => (
                gettext(app.locale, "Instrumental"),
                gettext(app.locale, "No timed lyrics for this track."),
            ),
            Loadable::Loaded(None) => (
                gettext(app.locale, "No lyrics"),
                gettext(app.locale, "No lyrics found for this track."),
            ),
            Loadable::Failed(error) => (
                gettext(
                    app.locale,
                    // Translators: Keep {error} unchanged. It is the original failure detail.
                    "Couldn't fetch the lyrics: {error}",
                )
                .replace("{error}", error)
                .into(),
                Default::default(),
            ),
            Loadable::NotLoaded | Loadable::Loading => {
                (gettext(app.locale, "Loading…"), Default::default())
            }
        };
        let heading = ui.painter().text(
            pos2(column.center().x, column.bottom() + 8.0),
            egui::Align2::CENTER_TOP,
            heading,
            theme::semibold(13.0),
            Color32::from_gray(200),
        );
        if matches!(app.lyrics, Loadable::Failed(_)) {
            let retry = Rect::from_center_size(
                pos2(column.center().x, heading.bottom() + 24.0),
                vec2(column.width(), 32.0),
            );
            let mut retry_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(retry)
                    .layout(Layout::top_down(Align::Center)),
            );
            let label = gettext(app.locale, "Try again");
            if theme::pill_button(
                &mut retry_ui,
                &app.palette.skin.palette(true),
                &label,
                false,
            )
            .clicked()
            {
                app.actions.push(Action::RetryLyrics);
            }
            return;
        }
        ui.painter().text(
            pos2(column.center().x, heading.bottom() + 4.0),
            egui::Align2::CENTER_TOP,
            detail,
            theme::regular(13.0),
            Color32::from_gray(170),
        );
    }
}

/// The playing song's cover filling the top of `column`, with its title and
/// artists beneath, aligned to its left edge or centred.
fn big_cover(app: &mut App, ui: &mut egui::Ui, column: Rect, align: Align) {
    let Some(now) = app.now_playing() else {
        return;
    };
    let side = column.width();
    let incoming = 1.
        - crate::motion::entrance(
            ui.ctx(),
            egui::Id::unique(("lyrics-cover-in", &now.uri)),
            0.46,
        );
    let cover = Rect::from_min_size(column.min, vec2(side, side))
        .shrink(side * 0.005 * incoming)
        .translate(vec2(0., 7. * incoming));
    let radius = (side * 0.055).clamp(12.0, 24.0);
    ui.painter().add(
        egui::epaint::Shadow {
            offset: [0, 18],
            blur: 48,
            spread: 0,
            color: Color32::from_black_alpha(140),
        }
        .as_shape(cover, radius),
    );
    widgets::playing_cover(
        ui,
        &app.palette.skin.palette(true),
        app.backend.art(),
        "fullscreen-lyrics",
        now.art_url.as_deref().or(now.art_small.as_deref()),
        cover,
        radius,
    );
    if app.settings.lyrics_visualizer && !app.motion.reduced() && now.local && now.playing {
        let wave = super::pulse::read(app, ui.ctx()).wave;
        let stride = cover.width() * 0.84 / wave.len() as f32;
        for (i, level) in wave
            .into_iter()
            .enumerate()
            .filter(|(_, level)| *level > 0.01)
        {
            let foot = pos2(
                cover.left() + side * 0.08 + stride * (i as f32 + 0.5),
                cover.bottom() - side * 0.06,
            );
            let line = [foot, foot - vec2(0.0, side * 0.084 * level.min(1.0))];
            ui.painter().line_segment(
                line,
                egui::Stroke::new(stride * 0.57, Color32::from_black_alpha(65)),
            );
            ui.painter().line_segment(
                line,
                egui::Stroke::new(stride * 0.36, Color32::from_white_alpha(210)),
            );
        }
    }
    let words = Rect::from_min_max(pos2(column.left(), cover.bottom() + 18.0), column.max);
    let mut text = ui.new_child(
        UiBuilder::new()
            .max_rect(words)
            .layout(Layout::top_down(align)),
    );
    text.spacing_mut().item_spacing.y = 4.0;
    text.set_clip_rect(words.intersect(ui.clip_rect()));
    clickable_track_text(
        app,
        &mut text,
        &now,
        theme::regular(14.0),
        Color32::from_gray(225),
        align,
    );
}

/// The playing song's title and artists under the cover, clickable as on
/// the player bar: the title opens the album (or the show, for a podcast),
/// an artist opens their page. The labels keep the sizes and colours the
/// view already had; the hover underline is the only sign they are links.
fn clickable_track_text(
    app: &mut App,
    ui: &mut egui::Ui,
    now: &NowPlaying,
    subtitle_font: egui::FontId,
    subtitle_color: Color32,
    align: Align,
) {
    // A title with nowhere to go reads as plain text: only a real
    // destination earns the link's underline, as with the artists below.
    let title = if now.album_id.is_some() || now.show_id.is_some() {
        theme::link(ui, &now.title, theme::semibold(22.0), Color32::WHITE)
    } else {
        theme::text(ui, &now.title, theme::semibold(22.0), Color32::WHITE)
    };
    if title.clicked() {
        if let Some(id) = &now.album_id {
            app.actions.push(Action::Open(Page::Album(id.clone())));
        } else if let Some(id) = &now.show_id {
            app.actions.push(Action::Open(Page::Show(id.clone())));
        }
    }
    if now.artists.is_empty() {
        // An episode: the line under the title is the show's name.
        let response = if now.show_id.is_some() {
            theme::link(ui, &now.subtitle, subtitle_font, subtitle_color)
        } else {
            theme::text(ui, &now.subtitle, subtitle_font, subtitle_color)
        };
        if response.clicked()
            && let Some(id) = &now.show_id
        {
            app.actions.push(Action::Open(Page::Show(id.clone())));
        }
    } else {
        // egui lays a row out from its left edge whatever the row's main
        // alignment says, so centring the names where the column centres
        // its words takes a row measured first, handed a rect of its own
        // width. The height is measured too: an unbounded rect would show
        // up unbounded in the screen-reader tree.
        let measure = |text: &str| {
            ui.painter()
                .layout_no_wrap(text.to_owned(), subtitle_font.clone(), subtitle_color)
                .size()
        };
        let mut size = egui::Vec2::ZERO;
        for (index, artist) in now.artists.iter().enumerate() {
            if index > 0 {
                size.x += measure(", ").x;
            }
            let measured = measure(&artist.name);
            size.x += measured.x;
            size.y = size.y.max(measured.y);
        }
        let width = size.x.min(ui.available_width());
        let left = match align {
            Align::Center => ui.cursor().min.x + (ui.available_width() - width) / 2.0,
            _ => ui.cursor().min.x,
        };
        let mut row = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    pos2(left, ui.cursor().min.y),
                    vec2(width, size.y),
                ))
                .layout(Layout::left_to_right(Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 0.0;
        for (index, artist) in now.artists.iter().enumerate() {
            if index > 0 {
                theme::text(&mut row, ", ", subtitle_font.clone(), subtitle_color);
            }
            let response = if artist.id.is_some() {
                theme::link(
                    &mut row,
                    &artist.name,
                    subtitle_font.clone(),
                    subtitle_color,
                )
            } else {
                theme::text(
                    &mut row,
                    &artist.name,
                    subtitle_font.clone(),
                    subtitle_color,
                )
            };
            if response.clicked()
                && let Some(id) = &artist.id
            {
                app.actions.push(Action::Open(Page::Artist(id.clone())));
            }
        }
    }
}

fn fullscreen_content_width(viewport_width: f32) -> f32 {
    let available = (viewport_width - 48.0).max(0.0);
    (viewport_width * 0.72).clamp(400.0, 960.0).min(available)
}

/// Soft elliptical light from a small triangle fan, no offscreen render target.
fn bloom(ui: &egui::Ui, center: egui::Pos2, radii: egui::Vec2, color: Color32) {
    const SIDES: u32 = 32;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, color);
    let lower = radii.y.min((ui.max_rect().bottom() - center.y).max(0.0));
    for n in 0..SIDES {
        let dir = egui::Vec2::angled(n as f32 * std::f32::consts::TAU / SIDES as f32);
        let height = if dir.y > 0.0 { lower } else { radii.y };
        let offset = egui::vec2(radii.x * dir.x, height * dir.y);
        mesh.colored_vertex(center + offset, Color32::TRANSPARENT);
        mesh.add_triangle(0, n + 1, 1 + (n + 1) % SIDES);
    }
    ui.painter().add(mesh);
}

fn instrumental(
    ui: &mut egui::Ui,
    size: f32,
    color: Color32,
    time: u32,
    active: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size * 1.95, size * 1.25), Sense::click());
    if ui.is_rect_visible(rect) {
        for i in 0..3 {
            let wave = if active && !crate::motion::reduced(ui.ctx()) {
                (time as f32 * 0.006 - i as f32 * 0.86).sin().max(0.0)
            } else {
                0.0
            };
            let pos = pos2(
                rect.left() + size * (0.2 + i as f32 * 0.56),
                rect.center().y - size * 0.18 * wave,
            );
            ui.painter().circle_filled(
                pos,
                size * (0.115 + 0.03 * wave),
                color.gamma_multiply(0.66 + 0.34 * wave),
            );
        }
    }
    response
}

fn background(ui: &mut egui::Ui, palette: &theme::Palette, rect: Rect) {
    theme::apply_local(ui, palette);
    // The window's liquid shows through, darkened enough for the words to
    // read over any cover. The dark lets go towards the
    // bottom, where the player bar floats on the bare liquid.
    let [top, low] = [106, 130].map(Color32::from_black_alpha);
    let turn = (rect.bottom() - 110.0).max(rect.top());
    let painter = ui.painter().with_clip_rect(rect);
    painter.add(widgets::vertical_gradient(
        Rect::from_min_max(rect.min, pos2(rect.right(), turn)),
        top,
        low,
    ));
    painter.add(widgets::vertical_gradient(
        Rect::from_min_max(pos2(rect.left(), turn), rect.max),
        low,
        Color32::TRANSPARENT,
    ));
}

pub(super) fn reset_idle(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<f64>(egui::Id::unique("lyrics-last-input")));
}
pub(super) fn fade_controls(ui: &mut egui::Ui) {
    let (time, active) = ui.input(|i| {
        (
            i.time,
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::PointerMoved(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::Key { .. }
                        | egui::Event::MouseWheel { .. }
                        | egui::Event::Touch { .. }
                )
            }),
        )
    });
    let id = egui::Id::unique("lyrics-last-input");
    let idle = ui.data_mut(|d| {
        let last = d.get_temp_mut_or_insert_with(id, || time);
        if active {
            *last = time;
        }
        time - *last
    });
    let visible = idle < 3.6;
    if visible {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(3.61 - idle));
    }
    let alpha = crate::motion::glide(
        ui.ctx(),
        id.with("visible"),
        if visible { 1.0 } else { 0.0 },
        0.22,
    );
    ui.multiply_opacity(alpha);
    if alpha <= 0.001 {
        ui.disable();
    }
}

fn fullscreen_header(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette.skin.palette(true);
    // Its own buttons end before the window's.
    let window = fastframe_titlebar::footprint(ui.ctx(), theme::CUSTOM_TOP_BAR_HEIGHT);
    let taken = if window.right > 0.0 {
        let free = ui.ctx().content_rect().right() - window.right - 8.0;
        (ui.max_rect().right() - free).max(0.0)
    } else {
        0.0
    };
    ui.horizontal(|ui| {
        if app.believed_playing() {
            fade_controls(ui);
        }
        theme::text(
            ui,
            gettext(app.locale, "Lyrics"),
            theme::bold(18.0),
            palette.text,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(taken);
            if theme::icon_button(
                ui,
                Icon::Shrink,
                18.0,
                palette.text,
                palette.text,
                &gettext(app.locale, "Leave full screen (Esc)"),
            )
            .clicked()
            {
                app.actions.push(Action::SetLyricsFullscreen(false));
            }
            if matches!(&app.lyrics,Loadable::Loaded(Some(text)) if text.synced)
                && let Some(now) = app.now_playing()
            {
                let de = app.locale == crate::i18n::Locale::German;
                let output = companion::output_id(app);
                let scope = ui.scope_id().with("lyrics-output");
                let mut device =
                    output.is_some() && ui.data(|d| d.get_temp::<bool>(scope).unwrap_or_default());
                if output.is_some()
                    && theme::overlay_tab(
                        ui,
                        match (device, de) {
                            (true, true) => "Gerät",
                            (true, false) => "Device",
                            (false, true) => "Titel",
                            (false, false) => "Track",
                        },
                        device,
                    )
                    .on_hover_text(if de {
                        "Zwischen Gerät und Titel wechseln"
                    } else {
                        "Switch between device and track timing"
                    })
                    .clicked()
                {
                    device = !device;
                    ui.data_mut(|d| d.insert_temp(scope, device));
                }
                let selected = output.filter(|_| device);
                let offset = selected.as_deref().map_or_else(
                    || app.studio.lyric_offset(&now.uri),
                    |id| app.studio.output_offset(id),
                );
                let mut next = offset;
                if theme::overlay_tab(ui, "+", false)
                    .on_hover_text(if de {
                        "Lyrics 50 ms früher"
                    } else {
                        "Show lyrics 50 ms earlier"
                    })
                    .clicked()
                {
                    next = next.saturating_add(50);
                }
                let label = if offset == 0 {
                    "0 ms".to_owned()
                } else {
                    format!("{offset:+} ms")
                };
                if theme::overlay_tab(ui, &label, offset != 0)
                    .on_hover_text(if de {
                        "Timing zurücksetzen"
                    } else {
                        "Reset timing"
                    })
                    .clicked()
                {
                    next = 0;
                }
                if theme::overlay_tab(ui, "−", false)
                    .on_hover_text(if de {
                        "Lyrics 50 ms später"
                    } else {
                        "Show lyrics 50 ms later"
                    })
                    .clicked()
                {
                    next = next.saturating_sub(50);
                }
                if next != offset {
                    if let Some(id) = selected {
                        app.studio.set_output_offset(id, next);
                    } else {
                        app.studio.set_lyric_offset(&now.uri, next);
                    }
                    app.session_dirty = true;
                    ui.ctx().request_repaint();
                }
            }
            let loaded = matches!(&app.lyrics, Loadable::Loaded(Some(_)));
            if loaded
                && !app.lyrics_following
                && theme::pill_button(
                    ui,
                    &palette,
                    &pgettext(app.locale, "lyrics", "Follow"),
                    false,
                )
                .clicked()
            {
                app.actions.push(Action::FollowLyrics);
            }
        });
    });
}

/// The narrow full-screen heading: the cover at 52 points with its title and
/// artists beside it, clickable like the wide view's, above the words.
fn track_heading(app: &mut App, ui: &mut egui::Ui) {
    if let Some(now) = app.now_playing() {
        ui.horizontal(|ui| {
            let size = 52.0;
            let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
            widgets::playing_cover(
                ui,
                &app.palette.skin.palette(true),
                app.backend.art(),
                "lyrics-heading",
                app.small_art(&now, size),
                rect,
                4.0,
            );
            ui.vertical(|ui| {
                clickable_track_text(
                    app,
                    ui,
                    &now,
                    theme::regular(13.0),
                    Color32::from_gray(235),
                    Align::Min,
                );
            });
        });
    }
}

mod companion;
pub(super) use companion::companion_window;
use companion::{extra_line, timing_offset};

fn fullscreen_contents(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette.skin.palette(true);
    let Some(now) = app.now_playing() else {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Mic,
            &gettext(app.locale, "Nothing playing"),
            &gettext(app.locale, "Play a song to see its lyrics."),
        );
        return;
    };
    let lyrics = match &app.lyrics {
        Loadable::NotLoaded | Loadable::Loading => {
            widgets::loading_row(ui, &palette, app.locale);
            return;
        }
        Loadable::Failed(error) => {
            let message = gettext(
                app.locale,
                // Translators: Keep {error} unchanged. It is the original failure detail.
                "Couldn't fetch the lyrics: {error}",
            )
            .replace("{error}", error);
            ui.add_space(8.0);
            theme::text(ui, message, theme::regular(13.0), palette.text);
            ui.add_space(8.0);
            if theme::pill_button(ui, &palette, &gettext(app.locale, "Try again"), false).clicked()
            {
                app.actions.push(Action::RetryLyrics);
            }
            return;
        }
        Loadable::Loaded(None) => {
            widgets::empty_state(
                ui,
                &palette,
                Icon::Mic,
                &gettext(app.locale, "No lyrics"),
                &gettext(app.locale, "No lyrics found for this track."),
            );
            return;
        }
        Loadable::Loaded(Some(lyrics)) if lyrics.instrumental => {
            widgets::empty_state(
                ui,
                &palette,
                Icon::Music,
                &gettext(app.locale, "Instrumental"),
                &gettext(app.locale, "No timed lyrics for this track."),
            );
            return;
        }
        Loadable::Loaded(Some(lyrics)) => lyrics,
    };

    let offset = if lyrics.synced {
        timing_offset(app, &now.uri)
    } else {
        0
    };
    let mut now = now;
    now.position_ms = now.position_ms.saturating_add_signed(offset);
    extra_line(app, ui, &now);
    let active = lyrics.active_line(now.position_ms);
    let position = lyrics_position(lyrics.synced, active, now.position_ms, now.duration_ms);
    // A Follow click resets the remembered position after drawing. Other frames
    // record the shown position before any line-click action restores following.
    if app.lyrics_line_shown != Some(position)
        && !app
            .actions
            .iter()
            .any(|action| matches!(action, Action::FollowLyrics))
    {
        app.actions.push(Action::LyricsLineShown(position));
    }
    let viewport = ui.available_rect_before_wrap();
    let manual_scroll = ui.rect_contains_pointer(viewport)
        && ui.input(|input| {
            input.smooth_scroll_delta.y != 0.0
                || (input.pointer.primary_down() && input.pointer.delta().y != 0.0)
        });
    let following = app.lyrics_following && !manual_scroll;
    let follow = following && app.lyrics_line_shown != Some(position);
    let animation = crate::motion::scroll(ui.ctx(), 0.45);
    let size = (ui.available_width() * 0.054).clamp(28.0, 46.0);
    // The line being sung lights up white and grows; each line wraps
    // for its full size all along, so growing can't rewrap its words.
    // A line takes 300 ms to light up or fade.
    let quiet = palette.text.gamma_multiply(0.54);
    ui.spacing_mut().scroll.fade.strength = 0.0;
    let mut sung_in_view = false;
    egui::ScrollArea::vertical()
        .id_salt(("fullscreen-lyrics-scroll", &now.uri))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Before the first line there is nothing to highlight, so the
            // panel sits at the top rather than wherever it was left.
            if follow && lyrics.synced && active.is_none() {
                let top = ui.cursor().min;
                ui.scroll_to_rect_animation(
                    egui::Rect::from_min_size(top, egui::vec2(1.0, 1.0)),
                    Some(Align::Min),
                    animation,
                );
            }
            // Room for the first line to sit where a sung line sits.
            let padding = if lyrics.synced {
                (viewport.height() * SUNG_LINE_AT - size).max(12.0)
            } else {
                12.0
            };
            ui.add_space(padding);
            // Where the line being sung and the last line end, for the room
            // the last line needs below it.
            let mut sung_center = None;
            let mut sung_height = 0.0;
            let mut last_bottom = 0.0;
            for (index, line) in lyrics.lines.iter().enumerate() {
                let is_active = active == Some(index);
                let lit = ui.ctx().animate_bool_with_time(
                    egui::Id::unique("lyric-line").with(("fullscreen", &now.uri, index)),
                    is_active,
                    crate::motion::seconds(ui.ctx(), 0.3),
                );
                let color = if lyrics.synced {
                    blend(quiet, palette.text, lit)
                } else {
                    palette.text
                };
                let grown = if lyrics.synced {
                    1.0 + (SUNG_LINE_GROWTH - 1.0) * lit
                } else {
                    1.0
                };
                // On its way between quiet and sung, a line is the nearer
                // size's letters scaled, never a size of its own.
                let (drawn, scale) = drawn_from(grown);
                let wrap = ui.available_width() / SUNG_LINE_GROWTH * drawn;
                let font = theme::bold(size * drawn);
                // A timed line with no words is the band playing on.
                let text = if line.text.is_empty() && lyrics.synced {
                    "\u{266a}"
                } else {
                    line.text.as_str()
                };
                // Untimed words have nowhere to jump to, but a click on them
                // is still on a line, so it must not reach the backdrop.
                let sense = Sense::click();
                let next_at = lyrics.lines.get(index + 1).and_then(|line| line.at_ms);
                let galley = is_active
                    .then(|| {
                        sung_galley(
                            ui.painter(),
                            line,
                            next_at,
                            now.position_ms,
                            font.clone(),
                            wrap,
                            Filling {
                                quiet,
                                bright: color,
                            },
                        )
                    })
                    .flatten()
                    .unwrap_or_else(|| {
                        crate::bidi::layout(ui.painter(), text, font, color, wrap, usize::MAX, None)
                    });
                let galley = scaled(galley, scale);
                let center = ui.cursor().top() + galley.size().y * 0.5;
                let edge = ((center - viewport.top()).min(viewport.bottom() - center)
                    / (size * 2.0))
                    .clamp(0.0, 1.0);
                let response = ui
                    .scope(|ui| {
                        let depth = if following
                            && lyrics.synced
                            && !ui.rect_contains_pointer(egui::Rect::from_min_size(
                                ui.cursor().min,
                                galley.size(),
                            )) {
                            1.0 - 0.19
                                * ((center - viewport.center().y).abs()
                                    / (viewport.height().max(1.0) * 0.5))
                                    .min(1.)
                                    .powi(2)
                        } else {
                            1.0
                        };
                        ui.multiply_opacity(depth * edge * edge * (3.0 - 2.0 * edge));
                        let bounds = egui::Rect::from_min_size(ui.cursor().min, galley.size());
                        if lyrics.synced && ui.is_rect_visible(bounds) {
                            if ui.rect_contains_pointer(bounds) {
                                ui.painter().rect_filled(
                                    bounds.expand2(vec2(7.0, 3.0)),
                                    10,
                                    Color32::from_white_alpha(18),
                                );
                            } else if following && let Some(a) = active {
                                let intensity = match a.abs_diff(index) {
                                    0 | 1 => 1.0,
                                    2 => 0.78,
                                    _ => 0.54,
                                };
                                ui.multiply_opacity(egui::lerp(intensity..=1.0, lit));
                            }
                        }
                        if line.text.is_empty() && lyrics.synced {
                            instrumental(ui, size, color, now.position_ms, is_active)
                        } else {
                            ui.add(egui::Label::new(galley).sense(sense))
                        }
                    })
                    .inner;
                let rect = response.rect;
                if is_active {
                    sung_center = Some(rect.center().y);
                    sung_height = rect.height();
                    sung_in_view = ui.clip_rect().intersects(rect);
                }
                last_bottom = rect.bottom();
                if lyrics.synced
                    && response.clicked()
                    && let Some(at_ms) = line.at_ms
                {
                    app.actions
                        .push(Action::Seek(at_ms.saturating_add_signed(-offset)));
                    app.actions.push(Action::FollowLyrics);
                }
                if is_active && follow {
                    show_sung_line(ui, rect, Some(animation));
                }
                ui.add_space(FULLSCREEN_LINE_GAP);
            }
            // Words without timing can only be followed by the clock: sit
            // at the part of the text the song is probably at.
            if follow && !lyrics.synced {
                show_unsynced_position(
                    ui,
                    viewport.height(),
                    now.position_ms,
                    now.duration_ms,
                    Some(animation),
                );
            }
            // Room for the last line to rise to where a sung line sits, only
            // as far as the line being sung still has to rise.
            ui.add_space(end_room(
                viewport.height(),
                lyrics.synced,
                sung_height,
                content_below_sung_line(sung_center, last_bottom, FULLSCREEN_LINE_GAP),
            ));
        });
    // Scrolling by hand means the reader wants to look elsewhere; the
    // Follow button in the header picks the song back up.
    if manual_scroll && app.lyrics_following {
        app.actions.push(Action::PauseLyricsFollow);
    }
    if now.playing
        && lyrics.synced
        && let Some(next) = lyrics
            .lines
            .iter()
            .filter_map(|line| line.at_ms)
            .find(|at| *at > now.position_ms)
    {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(u64::from(
                next - now.position_ms,
            )));
    }
    repaint_while_filling(ui.ctx(), app, &now, lyrics, active, sung_in_view);
}

#[cfg(test)]
mod tests {
    #[test]
    fn moving_highlight_is_local_to_the_copy_and_never_rewraps() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let line = crate::lyrics::Line {
                text: "Café morgen hell und klar".into(),
                at_ms: Some(0),
                ..Default::default()
            };
            let draw = |time| {
                super::sung_galley(
                    ui.painter(),
                    &line,
                    Some(5000),
                    time,
                    egui::FontId::proportional(24.0),
                    120.0,
                    super::Filling {
                        quiet: egui::Color32::GRAY,
                        bright: egui::Color32::WHITE,
                    },
                )
                .unwrap()
            };
            let a = draw(200);
            let b = draw(3400);
            let c = draw(200);
            assert!(a.rows.len() > 1);
            assert_eq!(a.size(), b.size());
            assert_ne!(
                a.rows[0].visuals.mesh.vertices,
                b.rows[0].visuals.mesh.vertices
            );
            assert_eq!(
                a.rows[0].visuals.mesh.vertices,
                c.rows[0].visuals.mesh.vertices
            );
        });
        output.textures_delta.clear();
    }

    #[test]
    fn line_only_fill_respects_unicode_and_original_timing() {
        let line = crate::lyrics::Line {
            text: "  Grün  blau".into(),
            at_ms: Some(1000),
            ..Default::default()
        };
        let estimate = super::estimated_words(&line, Some(3000), 1200, false).unwrap();
        assert_eq!(estimate.words[1].at_ms, 2200);
        assert_eq!(&line.text[estimate.words[1].start..], "blau");
        assert!(super::estimated_words(&estimate, Some(3000), 1200, false).is_none());
        assert!(super::estimated_words(&line, Some(3000), 1200, true).is_none());
        assert!(super::estimated_words(&line, Some(24000), 1200, false).is_none());
        assert!(line.words.is_empty());
    }

    use super::fullscreen_content_width;

    #[test]
    fn fullscreen_light_reaches_transparency_before_the_player_edge() {
        let ctx = egui::Context::default();
        for size in [egui::vec2(760.0, 424.0), egui::vec2(1280.0, 704.0)] {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    for (x, y, radius) in [(0.23, 0.39, 0.66), (0.87, 0.775, 0.56)] {
                        super::bloom(
                            ui,
                            rect.lerp_inside(egui::vec2(x, y)),
                            size * radius,
                            egui::Color32::WHITE,
                        );
                    }
                },
            );
            output.textures_delta.clear();
            let mut lights = 0;
            for shape in output.shapes {
                if let egui::Shape::Mesh(mesh) = shape.shape {
                    lights += 1;
                    assert_eq!(mesh.vertices[0].color, egui::Color32::WHITE);
                    for vertex in &mesh.vertices[1..] {
                        assert_eq!(vertex.color, egui::Color32::TRANSPARENT);
                        assert!(vertex.pos.y <= rect.bottom() + 0.01, "{:?}", vertex.pos);
                    }
                }
            }
            assert_eq!(lights, 2);
        }
    }

    /// The room past the last line is only what the centre of the line being
    /// sung still needs to reach its place: none when the lines below already
    /// fill the view, and more as they run out.
    #[test]
    fn room_after_the_sung_line_is_only_what_it_still_needs() {
        let h = 1000.0;
        assert_eq!(super::room_after_sung_line(h, 100.0, None), 0.0);
        assert_eq!(super::room_after_sung_line(h, 100.0, Some(5000.0)), 0.0);
        // From a centre 400 to a last bottom 900, plus the 27 gap, the
        // room left under a 100-tall row is 273.
        let below = super::content_below_sung_line(Some(400.0), 900.0, 27.0);
        assert_eq!(below, Some(527.0));
        assert_eq!(super::room_after_sung_line(h, 100.0, below), 273.0);
    }

    /// A row too tall for the follow position to let it rise is clamped to
    /// the top, so its room is measured from there rather than 20% down.
    #[test]
    fn a_tall_sung_row_does_not_need_room_above_its_clamped_follow() {
        let h = 1000.0;
        // A 600-tall final row: above clamps to zero, so only the 300 below
        // its centre and the 27 gap need room.
        let below = super::content_below_sung_line(Some(300.0), 600.0, 27.0);
        assert_eq!(super::above_sung_line(h, 600.0), 0.0);
        assert_eq!(below, Some(327.0));
        assert_eq!(super::room_after_sung_line(h, 600.0, below), 373.0);
        // A short row still rises to SUNG_LINE_AT.
        assert_eq!(super::above_sung_line(h, 100.0), 150.0);
    }

    /// Words without timing have no sung line to raise, so both views keep a
    /// small floor at the end instead of 80% of the view.
    #[test]
    fn untimed_lyrics_leave_only_the_small_end_floor() {
        let h = 1000.0;
        assert_eq!(super::end_room(h, false, 0.0, None), 60.0);
        assert_eq!(super::end_room(h, false, 0.0, Some(900.0)), 60.0);
        assert_ne!(
            super::end_room(h, false, 0.0, None),
            h * (1.0 - super::SUNG_LINE_AT)
        );
        // The timed path still returns what the sung line needs.
        assert_eq!(super::end_room(h, true, 100.0, Some(527.0)), 273.0);
    }

    /// A line growing into the sung line is laid out at one of two sizes all
    /// the way, and scaled to the rest, so the font atlas is asked for two
    /// sizes however long the songs go on.
    #[test]
    fn a_growing_line_is_drawn_from_the_quiet_or_the_sung_letters() {
        let sung = super::SUNG_LINE_GROWTH;
        for step in 0..=300 {
            let grown = 1.0 + (sung - 1.0) * step as f32 / 300.0;
            let (drawn, scale) = super::drawn_from(grown);
            assert!(drawn == 1.0 || drawn == sung, "step {step}");
            assert!((drawn * scale - grown).abs() < 1e-6, "step {step}");
        }
        // At rest a line is its letters as they were drawn.
        assert_eq!(super::drawn_from(1.0), (1.0, 1.0));
        assert_eq!(super::drawn_from(sung), (sung, 1.0));
    }

    /// A lyric line laid out at `size` points.
    fn line(ui: &egui::Ui, size: f32) -> std::sync::Arc<egui::Galley> {
        line_of(ui, "Words of a song", size)
    }

    /// `text` as a lyric line laid out at `size` points.
    fn line_of(ui: &egui::Ui, text: &str, size: f32) -> std::sync::Arc<egui::Galley> {
        crate::bidi::layout(
            ui.painter(),
            text,
            crate::theme::bold(size),
            egui::Color32::WHITE,
            f32::INFINITY,
            usize::MAX,
            None,
        )
    }

    /// What the font atlas holds after a pass that draws `pass`.
    fn atlas_after(ctx: &egui::Context, pass: impl Fn(&egui::Ui)) -> egui::ColorImage {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| pass(ui));
        output.textures_delta.clear();
        ctx.fonts(|fonts| fonts.image())
    }

    /// A scaled line takes the room of its size and is made of the letters
    /// already in the font atlas, where a line laid out at a size of its own
    /// adds its letters to it.
    #[test]
    fn a_scaled_line_adds_no_letters_to_the_font_atlas() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        // Fonts set on a context take effect from its next pass.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let before = atlas_after(&ctx, |ui| {
            let _galley = line(ui, 30.0);
        });
        let after = atlas_after(&ctx, |ui| {
            let size = line(ui, 30.0).size();
            for step in 1..=20 {
                let scale = 1.0 + 0.15 * step as f32 / 20.0;
                let grown = super::scaled(line(ui, 30.0), scale).size();
                assert!((grown.x - size.x * scale).abs() < 0.01, "step {step}");
                assert!((grown.y - size.y * scale).abs() < 0.01, "step {step}");
            }
        });
        assert!(before == after, "a scaled line added letters");
        let resized = atlas_after(&ctx, |ui| {
            let _galley = line(ui, 31.5);
        });
        assert!(after != resized, "a size of its own adds its letters");
    }

    /// Whether every letter `galley` draws has its middle inside the span
    /// its glyph says it takes.
    fn letters_in_place(galley: &egui::Galley) -> bool {
        galley.rows.iter().all(|placed| {
            let row = &placed.row;
            row.glyphs.iter().all(|glyph| {
                if glyph.uv_rect.is_nothing() {
                    return true;
                }
                let first = glyph.first_vertex as usize;
                let quad = &row.visuals.mesh.vertices[first..first + 4];
                let middle = quad.iter().map(|vertex| vertex.pos.x).sum::<f32>() / 4.0;
                (glyph.pos.x..=glyph.max_x()).contains(&middle)
            })
        })
    }

    /// A scaled line's glyphs say where its letters now are. An emoji's
    /// picture is painted from its glyph, so on a growing line it would
    /// otherwise stay where the emoji was laid out, off its place by more
    /// the further along the line it is.
    #[test]
    fn a_scaled_line_keeps_each_glyph_under_its_letter() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        // Fonts set on a context take effect from its next pass.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let text = "Words of a song that goes on \u{1F600} and on";
            let laid_out = line_of(ui, text, 30.0);
            assert!(letters_in_place(&laid_out), "as laid out");
            for scale in [0.935, 1.05, 1.075] {
                let scaled = super::scaled(laid_out.clone(), scale);
                assert!(letters_in_place(&scaled), "scaled by {scale}");
            }
        });
        output.textures_delta.clear();
    }

    /// A line asks for frames only while one of its words is filling: before
    /// a word it waits for it, and once they are all sung it is still.
    #[test]
    fn a_line_asks_for_frames_only_while_a_word_fills() {
        let ms = std::time::Duration::from_millis;
        let lines = crate::lyrics::parse_lrc(
            "[00:10]<00:11>one <00:12>two <00:13> <00:15>three
             [00:40]Whole line",
        );
        let at = |position| super::next_fill(&lines[0], Some(40_000), position, false);
        // The line has started and its first word has not.
        assert_eq!(at(10_000), Some(ms(1_001)));
        let step = |letters| Some(super::fill_frame(1_000, letters));
        assert_eq!(at(11_500), step(3));
        assert_eq!(at(12_500), step(3));
        // Stamped silence between two words.
        assert_eq!(at(13_500), Some(ms(1_501)));
        assert!(at(15_500).is_some_and(|wait| wait <= ms(66)));
        // The last word does not fill through the break that follows.
        assert_eq!(at(16_500), None);
        assert_eq!(at(30_000), None);
        assert_eq!(super::next_fill(&lines[1], None, 41_000, false), None);
    }

    /// The faster a word's edge moves, the more frames it gets, up to the
    /// most the display is asked for.
    #[test]
    fn a_word_is_drawn_as_often_as_its_edge_visibly_moves() {
        let ms = std::time::Duration::from_millis;
        assert_eq!(super::fill_frame(200, 6), super::FILL_FRAME);
        assert_eq!(super::fill_frame(1_280, 4), ms(10));
        assert_eq!(super::fill_frame(60_000, 2), ms(66));
        assert_eq!(super::fill_frame(0, 0), super::FILL_FRAME);
    }

    /// With less motion asked for, a word lights up whole as it is reached,
    /// so the line needs one frame a word.
    #[test]
    fn less_motion_lights_each_word_at_once() {
        let ms = std::time::Duration::from_millis;
        let lines = crate::lyrics::parse_lrc("[00:10]<00:10>one <00:12>two");
        let at = |position| super::next_fill(&lines[0], Some(20_000), position, true);
        assert_eq!(at(10_500), Some(ms(1_501)));
        assert_eq!(at(12_500), None);
        let until = super::word_until(&lines[0], 0, Some(20_000), true);
        assert_eq!(super::word_fill(10_000, until, 10_001), 1.0);
    }

    #[test]
    fn a_word_fills_between_its_own_stamp_and_the_next() {
        assert_eq!(super::word_fill(1_000, 2_000, 500), 0.0);
        assert_eq!(super::word_fill(1_000, 2_000, 1_000), 0.0);
        assert_eq!(super::word_fill(1_000, 2_000, 1_500), 0.5);
        assert_eq!(super::word_fill(1_000, 2_000, 3_000), 1.0);
        // A last word with nothing after it lights up once it is reached.
        assert_eq!(super::word_fill(1_000, 1_000, 1_000), 0.0);
        assert_eq!(super::word_fill(1_000, 1_000, 1_001), 1.0);
    }

    #[test]
    fn fullscreen_content_width_never_inverts_a_narrow_viewport() {
        for viewport_width in [0.0, 24.0, 47.0, 48.0, 64.0, 760.0, 2_000.0] {
            let width = fullscreen_content_width(viewport_width);
            assert!(width >= 0.0);
            assert!(width <= (viewport_width - 48.0).max(0.0));
        }
        assert_eq!(fullscreen_content_width(47.0), 0.0);
        assert_eq!(fullscreen_content_width(2_000.0), 960.0);
    }

    #[test]
    fn unsynced_scroll_center_clamps_to_the_reachable_scroll_range() {
        let top = 12.0;
        let height = 2000.0;
        let viewport = 600.0;
        let max_offset = height + super::UNSYNCED_END_ROOM - viewport;

        // Start of track clamps to offset 0 (centre of first viewport).
        assert_eq!(
            super::unsynced_scroll_center(top, height, viewport, 0, 200_000),
            Some(top + viewport * 0.5)
        );
        // Middle of track centres the estimated reading point.
        assert_eq!(
            super::unsynced_scroll_center(top, height, viewport, 100_000, 200_000),
            Some(top + height * 0.5)
        );
        // End of track clamps to max_offset instead of overshooting past it.
        assert_eq!(
            super::unsynced_scroll_center(top, height, viewport, 200_000, 200_000),
            Some(top + max_offset + viewport * 0.5)
        );
        // Short lyrics that already fit in the viewport need no scroll.
        assert_eq!(
            super::unsynced_scroll_center(top, 300.0, viewport, 100_000, 200_000),
            None
        );
        // Unknown duration needs no scroll.
        assert_eq!(
            super::unsynced_scroll_center(top, height, viewport, 0, 0),
            None
        );
    }
}
