use super::*;

impl App {
    pub(super) fn refresh_queue(&mut self, force: bool) {
        if !self.is_connected() || !self.network_reachable {
            return;
        }
        if self.resume_only() && matches!(self.queue, Loadable::Loaded(_)) {
            // Nothing is playing anywhere and the queue on show is the
            // remembered one; a fetch could only replace it with less.
            return;
        }
        if self.queue.is_loading() && !force {
            return;
        }
        if !matches!(self.queue, Loadable::Loaded(_)) {
            self.queue = Loadable::Loading;
        }
        self.queue_fetched_at = Some(Instant::now());
        self.queue_seq += 1;
        self.backend.api(ApiRequest::Queue {
            seq: self.queue_seq,
        });
    }

    /// A chosen row of Next up plays at once, and the rows above it go
    /// with it: skips consume the queue, so the playing context and the
    /// songs queued after the chosen one stay intact. Loading the queue's
    /// rows as a fresh list instead used to take seconds, threw the
    /// context away, and left Spotify's copy of the queue to reappear.
    pub(super) fn play_queue_item(&mut self, index: usize, uri: String) {
        if self.is_subscriber_only(&uri) {
            self.subscriber_only_notice();
            return;
        }
        self.resume_load = None;
        if self.resume_only() {
            // Nothing is playing anywhere, so there is no live queue to
            // consume: play the shown rows as a plain list.
            let uris: Vec<String> = self
                .queue
                .get()
                .map(|queue| {
                    queue
                        .queue
                        .iter()
                        .map(|item| item.uri().to_string())
                        .collect()
                })
                .unwrap_or_default();
            if uris.is_empty() {
                return;
            }
            let (uris, index) = cap_uris(&uris, index as u32);
            self.play_request(PlayRequest::tracks(uris).starting_at_index(index), false);
            return;
        }
        let local = matches!(self.target(), Target::Local);
        let current = self.current_track_uri();
        let Loadable::Loaded(queue) = &mut self.queue else {
            self.refresh_queue(true);
            return;
        };
        // The engine drops rows by their place in its own queue, so the
        // shown rows must start at the song it is playing. A restored or
        // stale queue does not: fetch the live one instead of guessing.
        if local && current.as_deref() != queue.currently_playing.as_ref().map(PlayableItem::uri) {
            self.refresh_queue(true);
            return;
        }
        // The click names a song; if the rows shifted under the pointer,
        // the song wins over the row number.
        let position = match queue.queue.get(index) {
            Some(item) if item.uri() == uri => Some(index),
            _ => queue.queue.iter().position(|item| item.uri() == uri),
        };
        let Some(position) = position else {
            self.refresh_queue(true);
            return;
        };
        let skips = position + 1;
        let mut items: Vec<_> = queue.queue.drain(..=position).collect();
        let chosen = items.pop().expect("the chosen row was just drained");
        let skipped: Vec<String> = items.iter().map(|item| item.uri().to_string()).collect();
        let mut consumed = skipped.clone();
        consumed.push(chosen.uri().to_string());
        queue.currently_playing = Some(chosen);
        for gone in &consumed {
            if let Some(at) = self.manual_queue.iter().position(|queued| queued == gone) {
                self.remove_manual_queue_row(at);
            }
        }
        self.expect_track(uri.clone(), 0);
        self.mark_queue_start(self.target());
        self.set_play_pending(vec![uri]);
        self.optimistic_playing = Some((true, Instant::now()));
        match self.target() {
            Target::Local => {
                // Every Next loads and starts the next song, so a skip per
                // row played each song in between. The engine drops the
                // rows above the chosen one from its own queue instead, and
                // one skip starts the chosen song.
                for uri in skipped {
                    self.backend
                        .player(PlayerCommand::RemoveNextTrack { index: 0, uri });
                }
                self.backend.player(PlayerCommand::Next);
            }
            Target::Remote(device_id) => {
                // The Web API and Soloist cannot take a song out of a live
                // queue, so another device steps down to the row.
                // With nothing to act on, one call earns the "pick
                // something first" toast; a skip per row would repeat it.
                if device_id.is_none() && self.remote_fresh().is_none() {
                    self.remote(RemoteAction::Next, None);
                    return;
                }
                for _ in 0..skips {
                    self.remote(RemoteAction::Next, device_id.clone());
                }
            }
        }
    }

    /// How many leading rows of Next up are songs the user queued here,
    /// so the view can give them their own section.
    pub fn queued_rows_len(&self) -> usize {
        match &self.queue {
            Loadable::Loaded(queue) => {
                Self::end_of_queued_rows(&queue.queue, self.queued_by_hand())
            }
            _ => 0,
        }
    }

    /// The songs the user queued here. Before resume, the saved manual
    /// queue, which splits the restored rows.
    pub(super) fn queued_by_hand(&self) -> &[String] {
        if self.manual_queue.is_empty() && self.resume_only() {
            &self.resume_queue
        } else {
            &self.manual_queue
        }
    }

    /// Whether the local player is the active target, so its queue can be
    /// rewritten directly. Neither the Web API nor librespot can reorder or
    /// insert into a live queue; the only way to change one is to clear it
    /// and re-add its songs in the new order, which only reaches the
    /// engine actually playing them.
    pub fn queue_locally_reorderable(&self) -> bool {
        self.local.is_active() && matches!(self.target(), Target::Local)
    }

    /// Whether the active local queue has rows that can be cleared.
    pub fn can_clear_queue(&self) -> bool {
        self.queue_locally_reorderable() && self.queued_rows_len() > 0
    }

    /// Whether the queue row at `index` is one of the manually queued
    /// songs the active local queue lets the user take out.
    pub fn can_remove_from_queue(&self, index: usize) -> bool {
        self.queue_locally_reorderable() && index < self.queued_rows_len()
    }

    /// Takes the chosen rows out of Playing next. The Web API cannot remove
    /// one queued song, so like a move this rewrites the local engine's
    /// queue by clearing it and re-adding the rest, and only that one. A
    /// row whose index no longer holds its song is left alone.
    pub(super) fn remove_from_queue(&mut self, rows: Vec<(usize, String)>) {
        if !self.queue_locally_reorderable() {
            return;
        }
        let queued_len = self.queued_rows_len();
        let Loadable::Loaded(queue) = &self.queue else {
            return;
        };
        let mut indexes: Vec<usize> = rows
            .into_iter()
            .filter(|(index, uri)| {
                *index < queued_len
                    && queue
                        .queue
                        .get(*index)
                        .is_some_and(|item| item.uri() == uri)
            })
            .map(|(index, _)| index)
            .collect();
        indexes.sort_unstable();
        indexes.dedup();
        let mut removed = std::collections::HashSet::new();
        // From the bottom up, so the rows still to go keep their indexes.
        let mut taken = Vec::new();
        for index in indexes.into_iter().rev() {
            let Loadable::Loaded(queue) = &mut self.queue else {
                return;
            };
            let uri = queue.queue[index].uri().to_string();
            // Copies of one song are interchangeable: the shown row's
            // occurrence among the queued rows is the same occurrence in
            // `manual_queue`, whatever order Spotify last reported.
            let occurrence = queue.queue[..index]
                .iter()
                .filter(|item| item.uri() == uri)
                .count();
            let Some(manual) = self
                .manual_queue
                .iter()
                .enumerate()
                .filter(|(_, queued)| **queued == uri)
                .nth(occurrence)
                .map(|(manual, _)| manual)
            else {
                continue;
            };
            taken.push((manual, queue.queue.remove(index)));
            self.remove_manual_queue_row(manual);
            removed.insert(uri);
        }
        if removed.is_empty() {
            return;
        }
        if let Some((earlier, at)) = self.queue_removed.take()
            && at.elapsed() < PLAYBACK_HOLD
        {
            removed.extend(earlier);
        }
        self.queue_removed = Some((removed, Instant::now()));
        self.remember_queue_rows(taken);
        self.resync_local_queue();
    }

    /// Clears manually queued tracks while keeping the context's upcoming rows.
    pub(super) fn clear_queue(&mut self) {
        if !matches!(self.target(), Target::Local) {
            return;
        }
        self.pending_album_queues.clear();
        self.last_album_queue = None;
        // `queue_one` writes every queued song to both lists, so they hold
        // the same wishes and adding their counts asks for twice the rows
        // Next up was given. The extra row taken is the context's own copy
        // of that song, which stays. Neither list alone is the count
        // either: a pending add outlives its `manual_queue` entry once the
        // song starts.
        // Take as many rows as the longer of the two holds.
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for uri in &self.manual_queue {
            *counts.entry(uri.clone()).or_insert(0) += 1;
        }
        let mut pending: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for addition in &self.pending_queue_adds {
            *pending.entry(addition.item.uri()).or_insert(0) += 1;
        }
        for (uri, count) in pending {
            let held = counts.entry(uri.to_string()).or_insert(0);
            *held = (*held).max(count);
        }
        if let Loadable::Loaded(queue) = &mut self.queue {
            // Remove one row per queued copy, starting at the front.
            queue.queue.retain(|item| match counts.get_mut(item.uri()) {
                Some(left) if *left > 0 => {
                    *left -= 1;
                    false
                }
                _ => true,
            });
        }
        let cleared: std::collections::HashSet<String> = counts.into_keys().collect();
        if !self.manual_queue.is_empty() {
            self.session_dirty = true;
        }
        self.manual_queue.clear();
        self.pending_queue_adds.clear();
        if !cleared.is_empty() {
            self.queue_cleared = Some((cleared, Instant::now()));
        }
        self.backend.player(PlayerCommand::ClearQueue);
        // Refresh to remove queued tracks added by another client.
        self.queue_recheck_at = Some(Instant::now() + QUEUE_RECHECK);
        self.toast(gettext(self.locale, "Queue cleared"));
    }

    /// Current and upcoming track URIs, deduplicated in playback order.
    pub fn queue_playlist_uris(&self) -> Vec<String> {
        let current = self.reading_now();
        let mut seen = std::collections::HashSet::new();
        current
            .as_deref()
            .map(|now| now.uri.as_str())
            .into_iter()
            .chain(
                self.queue
                    .get()
                    .into_iter()
                    .flat_map(|queue| queue.queue.iter().map(PlayableItem::uri)),
            )
            .filter(|&uri| seen.insert(uri))
            .map(str::to_owned)
            .collect()
    }

    /// Name for a playlist created from the queue.
    pub fn queue_playlist_name(&self) -> String {
        if let Some(context) = self.playing_context_uri()
            && let Some(name) = self.station_name(&context)
        {
            return name;
        }
        let today = jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string();
        // Translators: Keep {date} unchanged. It is a date in YYYY-MM-DD form.
        gettext(self.locale, "Queue {date}").replace("{date}", &today)
    }

    /// Saves the queue as a new playlist.
    pub(super) fn save_queue_as_playlist(&mut self) {
        let uris = self.queue_playlist_uris();
        if uris.is_empty() {
            return;
        }
        let name = self.queue_playlist_name();
        self.actions.push(Action::CreatePlaylist {
            name,
            public: false,
            add_uris: uris,
        });
    }

    /// Shows the head of Next up as playing before the engine confirms it.
    pub(super) fn pop_queue_head(&mut self) {
        // A restored or stale queue has no trustworthy relationship to the
        // current player state. It can stay visible while the live queue is
        // fetched, but must not be used to guess where Next will land.
        let current = self.current_track_uri();
        let Loadable::Loaded(queue) = &mut self.queue else {
            return;
        };
        let anchored =
            current.as_deref() == queue.currently_playing.as_ref().map(PlayableItem::uri);
        if !anchored || queue.queue.is_empty() {
            return;
        }
        let item = queue.queue.remove(0);
        let uri = item.uri().to_string();
        // The queue row already has the song's details, so the player bar
        // can name it now instead of waiting for the engine to load it.
        let track = match &item {
            crate::api::models::PlayableItem::Track(track) => Some(track.clone()),
            crate::api::models::PlayableItem::Episode(_) => None,
        };
        queue.currently_playing = Some(item);
        if let Some(track) = track
            && let Some(id) = util::uri_id(&uri)
        {
            // A local URI's id is its duration, so the entry here may be
            // another song of the same length: the row being played now
            // replaces it, so the song's preview stays findable.
            if self
                .track_cache
                .get(id)
                .is_some_and(|cached| !cached.answers_to(&uri))
            {
                self.track_cache.remove(id);
            }
            self.track_cache.entry(id.to_owned()).or_insert(track);
        }
        self.consume_manual_queue_head(&uri);
        self.mark_queue_start(self.target());
        self.expect_track(uri, 0);
    }

    /// Consume one queued occurrence, retaining any later copy of this song.
    pub(super) fn consume_manual_queue_head(&mut self, uri: &str) {
        if self.manual_queue.first().map(String::as_str) == Some(uri) {
            self.remove_manual_queue_row(0);
        }
    }

    pub(super) fn remove_manual_queue_row(&mut self, index: usize) {
        self.manual_queue.remove(index);
        self.pending_queue_adds.retain_mut(|addition| {
            if addition.manual_index == index {
                return false;
            }
            if addition.manual_index > index {
                addition.manual_index -= 1;
            }
            true
        });
        self.session_dirty = true;
    }

    /// Whether a fetched queue predates the latest local change.
    pub(super) fn queue_fetch_is_stale(&self, fetched: &Queue) -> bool {
        if self.queue_stale_retries >= QUEUE_STALE_RETRIES {
            return false;
        }
        // A recent play or pop must be reflected in the fetched current row.
        if let Some(intent) = &self.intent_track
            && self.intent_held(intent)
            && fetched
                .currently_playing
                .as_ref()
                .is_none_or(|item| item.uri() != intent.uri)
        {
            return true;
        }
        // For local playback, reject a fetched current row that differs from
        // the engine's current track.
        if self.local.is_active()
            && let Some(track) = &self.local.track
            && fetched
                .currently_playing
                .as_ref()
                .is_some_and(|item| item.uri() != track.uri)
        {
            return true;
        }
        // A cleared row still on top means the clear has not landed yet.
        if let Some((cleared, at)) = &self.queue_cleared
            && at.elapsed() < PLAYBACK_HOLD
            && fetched
                .queue
                .first()
                .is_some_and(|item| cleared.contains(item.uri()))
        {
            return true;
        }
        // An unchanged context order right after toggling shuffle means the
        // reordered queue has not landed yet.
        if let Some(pending) = &self.queue_shuffle_pending
            && pending.at.elapsed() < PLAYBACK_HOLD
            && fetched.currently_playing.as_ref().map(|item| item.uri())
                == pending.current_uri.as_deref()
        {
            let at = Self::end_of_queued_rows(&fetched.queue, &self.manual_queue);
            let fetched_context = &fetched.queue[at..];
            if fetched_context.len() == pending.context_uris.len()
                && fetched_context
                    .iter()
                    .map(|item| item.uri())
                    .eq(pending.context_uris.iter().map(String::as_str))
            {
                return true;
            }
        }
        // A local reorder or positional insert is optimistic; reject a
        // fetch whose queued rows have not caught up to it yet.
        if let Some(at) = self.queue_reorder_pending
            && at.elapsed() < PLAYBACK_HOLD
            && !fetched
                .queue
                .iter()
                .take(self.manual_queue.len())
                .map(|item| item.uri())
                .eq(self.manual_queue.iter().map(String::as_str))
        {
            return true;
        }
        // A removed song still right after the queued rows means the
        // removal has not landed yet: the prefix alone cannot tell, since
        // taking out the last queued row leaves the rest of it unchanged.
        if let Some((removed, at)) = &self.queue_removed
            && at.elapsed() < PLAYBACK_HOLD
            && fetched
                .queue
                .get(self.manual_queue.len())
                .is_some_and(|item| removed.contains(item.uri()))
        {
            return true;
        }
        false
    }
}

/// Preserve the first choice, alternate artists and prefer similar track lengths.
/// Never infer tempo from the metadata, or move podcasts and contextual rows.
fn smart_order(rows: &[PlayableItem]) -> Vec<usize> {
    let mut order: Vec<_> = (0..rows.len()).collect();
    let artist = |i: usize| match &rows[i] {
        PlayableItem::Track(t) => t.artists.first().map(|a| a.name.as_str()),
        _ => None,
    };
    for i in 1..order.len() {
        let PlayableItem::Track(prev) = &rows[order[i - 1]] else {
            continue;
        };
        let Some(previous) = artist(order[i - 1]) else {
            continue;
        };
        let best = (i..order.len().min(i + 12))
            .take_while(|&j| artist(order[j]).is_some())
            .min_by_key(|&j| {
                let PlayableItem::Track(next) = &rows[order[j]] else {
                    unreachable!()
                };
                (
                    artist(order[j]) == Some(previous),
                    i >= 2 && artist(order[j]) == artist(order[i - 2]),
                    next.duration_ms.abs_diff(prev.duration_ms) / 30_000,
                    j,
                )
            });
        if let Some(j) = best {
            order[i..=j].rotate_right(1);
        }
    }
    order
}

impl App {
    pub(super) fn smart_queue(&mut self) {
        if !self.queue_locally_reorderable() || !self.pending_queue_adds.is_empty() {
            return;
        }
        let n = self.manual_queue.len();
        if n < 3 || self.queued_rows_len() != n {
            return;
        }
        let Some(queue) = self.queue.get() else {
            return;
        };
        if !queue
            .queue
            .iter()
            .take(n)
            .map(PlayableItem::uri)
            .eq(self.manual_queue.iter().map(String::as_str))
        {
            return;
        }
        let order = smart_order(&queue.queue[..n]);
        if order.iter().copied().eq(0..n) {
            return;
        }
        let Loadable::Loaded(queue) = &mut self.queue else {
            return;
        };
        let mut rows: Vec<_> = queue.queue.drain(..n).map(Some).collect();
        queue
            .queue
            .splice(..0, order.iter().map(|&i| rows[i].take().unwrap()));
        self.manual_queue = queue
            .queue
            .iter()
            .take(n)
            .map(|row| row.uri().to_owned())
            .collect();
        self.session_dirty = true;
        self.resync_local_queue();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smart_order_spaces_artists_and_preserves_every_copy() {
        let tracks: Vec<_> = ["A", "A", "B", "C", "B"]
            .iter()
            .map(|name| {
                let track = crate::api::models::Track {
                    uri: "spotify:track:1".into(),
                    name: "x".into(),
                    duration_ms: 1000,
                    artists: vec![crate::api::models::ArtistRef {
                        name: (*name).into(),
                        id: None,
                        uri: None,
                    }],
                    ..Default::default()
                };
                PlayableItem::Track(track)
            })
            .collect();
        let mut order = smart_order(&tracks);
        assert_eq!(&order[..3], &[0, 2, 3]);
        order.sort_unstable();
        assert_eq!(order, vec![0, 1, 2, 3, 4]);
    }
}
