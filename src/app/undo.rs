//! One short-lived undo step, kept in memory only for this account.
use super::{Action, ApiRequest, App, Instant, Loadable, PendingQueueAdd, PlayableItem};
use std::time::Duration;

enum Removed {
    Queue {
        after: Vec<String>,
        rows: Vec<(usize, PlayableItem)>,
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
    pub(super) fn remember_queue_rows(&mut self, mut rows: Vec<(usize, PlayableItem)>) {
        rows.sort_by_key(|r| r.0);
        self.offer_undo(Removed::Queue {
            after: self.manual_queue.clone(),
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
        if let Removed::Queue { after, .. } = &step.removed
            && (!self.queue_locally_reorderable() || self.manual_queue != *after)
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
