//! One short-lived undo step, kept in memory only for this account.
use super::{Action, ApiRequest, App, Instant, Loadable, PendingQueueAdd, PlayableItem};
use std::time::Duration;

enum Removed {
    Queue {
        after: u64,
        rows: Vec<(usize, PlayableItem)>,
    },
    Move {
        after: u64,
        from: usize,
        to: usize,
    },
    Playlist {
        id: String,
        name: String,
        groups: Vec<(u32, Vec<PlayableItem>)>,
        confirmed: bool,
    },
    Saved(Vec<String>),
}
pub(super) struct Undo {
    removed: Removed,
    created: Instant,
    requested: bool,
}

impl App {
    fn offer_undo(&mut self, removed: Removed) {
        self.last_removal = Some(Undo {
            removed,
            created: Instant::now(),
            requested: false,
        });
    }
    pub(super) fn remember_saved(&mut self, items: &[String]) {
        let tracks: Vec<_> = items
            .iter()
            .filter(|s| s.starts_with("spotify:track:") && self.is_saved(s) == Some(true))
            .cloned()
            .collect();
        if !tracks.is_empty() {
            self.offer_undo(Removed::Saved(tracks));
        }
    }
    fn queue_revision(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut rev = std::hash::DefaultHasher::new();
        self.manual_queue.hash(&mut rev);
        match self.target() {
            super::Target::Local => 0u8.hash(&mut rev),
            super::Target::Remote(id) => {
                1u8.hash(&mut rev);
                id.hash(&mut rev);
            }
        }
        rev.finish()
    }

    pub(super) fn move_manual(&mut self, from: usize, at: usize, queued: usize, remember: bool) {
        if at == from || from >= self.manual_queue.len() || at >= self.manual_queue.len() {
            return;
        }
        let uri = self.manual_queue.remove(from);
        self.manual_queue.insert(at, uri);
        for addition in &mut self.pending_queue_adds {
            if addition.manual_index == from {
                addition.manual_index = at;
            } else if from < addition.manual_index && addition.manual_index <= at {
                addition.manual_index -= 1;
            } else if at <= addition.manual_index && addition.manual_index < from {
                addition.manual_index += 1;
            }
        }
        self.show_manual_queue_order(queued);
        self.session_dirty = true;
        self.resync_local_queue();
        if remember {
            self.offer_undo(Removed::Move {
                after: self.queue_revision(),
                from: at,
                to: from,
            });
        }
    }

    pub(super) fn remember_queue_rows(&mut self, mut rows: Vec<(usize, PlayableItem)>) {
        // These are the original rows moved out of the queue. Dropping
        // them would lose undo for large selections or rich metadata.
        // Keep only this action until expiry and no copy of the remaining queue.
        rows.sort_by_key(|r| r.0);
        self.offer_undo(Removed::Queue {
            after: self.queue_revision(),
            rows,
        });
    }
    pub(super) fn remember_playlist_rows(&mut self, id: &str, uris: &[String], positions: &[u32]) {
        self.last_removal = None;
        let Some(page) = self
            .playlist_pages
            .get(id)
            .filter(|p| p.pending_writes == 0)
        else {
            return;
        };
        let Some(playlist) = page.playlist.get().filter(|p| self.can_edit_playlist(p)) else {
            return;
        };
        let mut groups: Vec<(u32, Vec<PlayableItem>)> = Vec::new();
        for (i, row) in page.items.items.iter().enumerate() {
            let Some(song) = row.playable() else {
                continue;
            };
            let absolute = page.items.base_offset + i as u32;
            let selected = if positions.is_empty() {
                uris.iter().any(|u| u == song.uri())
            } else {
                positions
                    .iter()
                    .zip(uris)
                    .any(|(pos, u)| *pos == absolute && u == song.uri())
            };
            if selected {
                if song.uri().starts_with("spotify:local:") {
                    return;
                }
                if let Some((start, items)) = groups.last_mut()
                    && start.saturating_add(items.len() as u32) == absolute
                {
                    items.push(song.clone());
                } else {
                    groups.push((absolute, vec![song.clone()]));
                }
            }
        }
        if !groups.is_empty() {
            self.offer_undo(Removed::Playlist {
                id: id.to_owned(),
                name: playlist.name.clone(),
                groups,
                confirmed: false,
            });
        }
    }
    pub(super) fn confirm_removal(&mut self, playlist: &str, success: bool) {
        if let Some(Undo {
            removed: Removed::Playlist { id, confirmed, .. },
            ..
        }) = &mut self.last_removal
            && id == playlist
        {
            if success && !*confirmed {
                *confirmed = true;
            } else {
                self.last_removal = None;
            }
        }
    }
    pub(crate) fn undo_label(&self) -> Option<String> {
        let de = self.locale == crate::i18n::Locale::German;
        Some(match &self.last_removal.as_ref()?.removed {
            Removed::Saved(_) => {
                crate::i18n::gettext(self.locale, "Removed from Liked Songs").into_owned()
            }
            Removed::Move { .. } => if de {
                "Titel verschoben"
            } else {
                "Moved in queue"
            }
            .to_owned(),
            Removed::Queue { .. } => if de {
                "Aus Warteschlange entfernt"
            } else {
                "Removed from queue"
            }
            .to_owned(),
            Removed::Playlist { .. } => if de {
                "Aus Playlist entfernt"
            } else {
                "Removed from playlist"
            }
            .to_owned(),
        })
    }

    pub(crate) fn undo_timeout(&self) -> Option<Duration> {
        let step = self.last_removal.as_ref()?;
        if step.requested {
            return None;
        }
        Duration::from_secs(8).checked_sub(step.created.elapsed())
    }
    pub(crate) fn undo_removal(&mut self) {
        if self.undo_timeout().is_some()
            && let Some(step) = &mut self.last_removal
        {
            step.requested = true;
        }
    }
    pub(super) fn tick_undo(&mut self) {
        let Some(step) = self.last_removal.as_ref() else {
            return;
        };
        if step.created.elapsed() > Duration::from_secs(if step.requested { 60 } else { 8 }) {
            self.last_removal = None;
            return;
        }
        if let Removed::Queue { after, .. } | Removed::Move { after, .. } = &step.removed
            && (!self.queue_locally_reorderable()
                || (step.requested && self.queue_revision() != *after))
        {
            self.last_removal = None;
            return;
        }
        if !step.requested
            || matches!(
                step.removed,
                Removed::Playlist {
                    confirmed: false,
                    ..
                }
            )
        {
            return;
        }
        let Some(step) = self.last_removal.take() else {
            return;
        };
        match step.removed {
            Removed::Saved(uris) => self
                .actions
                .push(Action::SetSavedMany { uris, saved: true }),
            Removed::Playlist {
                id, name, groups, ..
            } => {
                if self
                    .playlist_pages
                    .get(&id)
                    .filter(|p| p.pending_writes == 0)
                    .and_then(|p| p.playlist.get())
                    .is_some_and(|p| self.can_edit_playlist(p))
                {
                    self.playlist_busy = true;
                    self.prepare_playlist_mutation(&id);
                    let groups = groups
                        .into_iter()
                        .map(|(position, items)| {
                            self.insert_playlist_items(&id, &items, Some(position));
                            (
                                position,
                                items.iter().map(|item| item.uri().to_string()).collect(),
                            )
                        })
                        .collect();
                    self.backend.api(ApiRequest::RestorePlaylist {
                        playlist_id: id,
                        playlist_name: name,
                        groups,
                    });
                }
            }
            Removed::Move { from, to, .. } => {
                self.move_manual(from, to, self.queued_rows_len(), false)
            }
            Removed::Queue { rows, .. } => {
                for (at, item) in rows {
                    if let Some((removed, _)) = &mut self.queue_removed {
                        removed.remove(item.uri());
                    }
                    self.insert_manual_row(at, item);
                }
                self.session_dirty = true;
                self.resync_local_queue();
            }
        }
    }

    pub(super) fn insert_manual_row(&mut self, at: usize, item: PlayableItem) {
        let at = at.min(self.manual_queue.len());
        // Keep outstanding writes tied to the correct occurrence of a song.
        for addition in &mut self.pending_queue_adds {
            if addition.manual_index >= at {
                addition.manual_index += 1;
            }
        }
        self.pending_queue_adds.push(PendingQueueAdd {
            item: item.clone(),
            at: Instant::now(),
            manual_index: at,
            write: None,
        });
        self.manual_queue.insert(at, item.uri().to_string());
        if let Loadable::Loaded(queue) = &mut self.queue {
            queue.queue.insert(at.min(queue.queue.len()), item);
        }
    }
}
