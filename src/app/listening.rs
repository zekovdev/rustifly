//! Observe real DJ playback separately from sets shown on screen.
use super::*;
use crate::mix::SEED;

#[derive(PartialEq)]
struct MixOptions {
    mood: crate::mix::Mood,
    discovery: u8,
    deep: bool,
    random: bool,
    flow: i8,
    daypart: bool,
    explicit: bool,
}

#[derive(Default)]
pub(super) struct Listening {
    current: String,
    last_position: u32,
    listened: u32,
    recorded: bool,
    completed: bool,
    waiting: Option<u64>,
    requested_for: Option<u64>,
    next: Vec<Track>,
    prepared: Option<MixOptions>,
    queued_for: String,
    continuing: bool,
}

impl Listening {
    fn observe(&mut self, uri: &str, position: u32, duration: u32) -> Option<i8> {
        if self.current != uri {
            self.current = uri.to_owned();
            self.last_position = position;
            self.listened = 0;
            self.recorded = false;
            self.completed = false;
        }
        let step = position.saturating_sub(self.last_position);
        self.last_position = position;
        // A seek close to the end is not a completed listen.
        if step <= 5000 {
            self.listened = self.listened.saturating_add(step);
        }
        if duration > 0 && self.listened >= duration - duration / 5 && !self.completed {
            self.completed = true;
            self.recorded = true;
            Some(1)
        } else if self.listened >= 30000 && !self.recorded {
            self.recorded = true;
            Some(0)
        } else {
            None
        }
    }
}
impl App {
    pub(super) fn note_dj_like(&mut self, uri: &str, saved: bool) {
        if !self.dj_playing_here() {
            return;
        }
        if let Some(track) = self
            .radio_pages
            .get(SEED)
            .and_then(|p| p.songs.get())
            .and_then(|songs| songs.iter().find(|t| t.uri == uri))
        {
            self.dj_profile
                .feedback(uri, &track.artists, if saved { 3 } else { -1 });
            self.session_dirty = true;
        }
    }

    pub(super) fn note_dj_skip(&mut self) {
        if self.dj_playing_here()
            && let Some(n) = self.now_playing()
            && !n.loading
            && n.position_ms < 30000
            && !self.dj_progress.completed
            && !self.dj_profile.skipped.contains(&n.uri)
        {
            self.dj_profile.feedback(
                &n.uri,
                &n.artists,
                if n.position_ms < 8000 { -3 } else { -2 },
            );
            self.session_dirty = true;
        }
    }

    pub(super) fn awaiting_continuation(&self, generation: u64) -> bool {
        self.dj_progress.waiting == Some(generation)
    }

    pub(super) fn receive_continuation(&mut self, result: Result<Vec<Track>, String>) {
        self.dj_progress.waiting = None;
        self.dj_progress.next = match result {
            Ok(songs) if !songs.is_empty() => songs,
            _ => crate::mix::local(&crate::mix::request(self)),
        };
    }

    fn current_mix_options(&self) -> MixOptions {
        let p = &self.dj_profile;
        MixOptions {
            mood: p.mood,
            discovery: p.discovery,
            deep: p.deep,
            random: p.random,
            flow: p.flow,
            daypart: p.daypart,
            explicit: self.settings.allow_explicit,
        }
    }

    /// Reuse an entire prepared continuation for an explicit new set only
    /// before it has touched the queue. Never replay a rejected song.
    pub(super) fn take_prepared_set(&mut self) -> Option<(u64, Vec<Track>)> {
        let page = self.radio_pages.get(SEED)?;
        let d = &self.dj_progress;
        if page.refreshing
            || d.requested_for != Some(page.generation)
            || d.prepared != Some(self.current_mix_options())
            || !d.queued_for.is_empty()
            || d.waiting.is_some()
            || d.next.is_empty()
            || !self.dj_playing_here()
            || !d.next.iter().all(|t| {
                t.uri != d.current
                    && !self.dj_profile.banned.contains_key(&t.uri)
                    && crate::mix::available(
                        t,
                        self.settings.allow_explicit,
                        &self.dj_profile.skipped,
                    )
            })
        {
            return None;
        }
        let songs = std::mem::take(&mut self.dj_progress.next);
        self.dj_progress = Default::default();
        Some((page.generation, songs))
    }

    pub(super) fn tick_dj(&mut self) {
        if self.dj_stations.is_empty() || !self.dj_playing_here() {
            if !self.dj_progress.current.is_empty() {
                self.dj_progress = Default::default();
            }
            return;
        }
        let Some(n) = self.now_playing().filter(|n| n.playing && !n.loading) else {
            return;
        };
        if let Some(score) = self
            .dj_progress
            .observe(&n.uri, n.position_ms, n.duration_ms)
        {
            self.dj_profile.feedback(&n.uri, &n.artists, score);
            self.session_dirty = true;
        }
        if !self.dj_profile.continuous
            || n.shuffle
            || n.repeat != RepeatMode::Off
            || self.dj_wanted
            || !n.can_control
        {
            return;
        }
        let Some(page) = self.radio_pages.get(SEED).filter(|p| !p.refreshing) else {
            return;
        };
        let generation = page.generation;
        if self
            .dj_progress
            .next
            .first()
            .is_some_and(|t| t.uri == n.uri)
            && !self.dj_progress.queued_for.is_empty()
        {
            let songs = std::mem::take(&mut self.dj_progress.next);
            self.receive_radio(SEED, generation, Ok(songs));
            self.dj_progress.continuing = true;
            self.dj_progress.queued_for.clear();
            return;
        }
        if !self.dj_progress.continuing && self.playing_context_uri() != self.dj_station() {
            return;
        }
        let Some(songs) = page.songs.get() else {
            return;
        };
        let Some(at) = songs.iter().position(|t| t.uri == n.uri) else {
            return;
        };
        let allowed = |app: &App, t: &Track| {
            t.uri != n.uri
                && !app.dj_profile.banned.contains_key(&t.uri)
                && crate::mix::available(t, app.settings.allow_explicit, &app.dj_profile.skipped)
                && app.can_queue(&t.uri)
        };
        let remaining = &songs[at + 1..];
        let horizon = if songs.len() >= 24 { 6 } else { 3 };
        let left = if self.dj_progress.continuing {
            remaining
                .iter()
                .filter(|t| allowed(self, t))
                .take(horizon + 1)
                .count()
        } else {
            remaining.len()
        };
        if left <= horizon && self.dj_progress.requested_for != Some(generation) {
            self.dj_progress.prepared = Some(self.current_mix_options());
            self.dj_progress.requested_for = Some(generation);
            self.load_generation = self.load_generation.wrapping_add(1);
            let request = crate::mix::request(self);
            if matches!(
                self.local_playback,
                LocalPlayback::Unavailable | LocalPlayback::Failed(_)
            ) {
                self.dj_progress.next = crate::mix::local(&request);
            } else {
                self.dj_progress.waiting = Some(self.load_generation);
                self.backend.send(Command::Dj {
                    request: Box::new(request),
                    generation: self.load_generation,
                });
            }
        }
        // Only add one song at the end of the actual set. Never replace
        // the listener's queue or issue a Play command from a background job.
        if (!self.dj_progress.continuing && left != 0)
            || self.dj_progress.queued_for == n.uri
            || !self.manual_queue.is_empty()
            || self.sleep_timer.is_some()
        {
            return;
        }
        // Filter again at queue time. Availability and the listener's
        // exclusions may have changed since the next set was prepared.
        let following = if left == 0 {
            self.dj_progress
                .next
                .iter()
                .enumerate()
                .find(|(_, t)| allowed(self, t))
        } else {
            remaining.iter().enumerate().find(|(_, t)| allowed(self, t))
        };
        if let Some((index, next)) = following {
            let (uri, name) = (next.uri.clone(), next.name.clone());
            if left == 0 {
                // Promotion to the new page watches its first song.
                self.dj_progress.next.drain(..index);
            }
            self.dj_progress.queued_for = n.uri;
            self.queue_one(uri, name, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listening_rewards_elapsed_audio_once_and_ignores_seeks() {
        let mut state = Listening::default();
        assert_eq!(state.observe("a", 0, 100000), None);
        assert_eq!(state.observe("a", 99000, 100000), None);
        let points: Vec<_> = (0..=100)
            .filter_map(|s| state.observe("b", s * 1000, 100000))
            .collect();
        assert_eq!(points, [0, 1]);
    }
}
