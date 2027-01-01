//! A session-local set. Only explicit Play or Save actions cross the player boundary.
use crate::{
    api::models::{PlayableItem, Track},
    app::App,
    model::{Action, QueueTab},
};
use rand::seq::SliceRandom;
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    Familiar,
    #[default]
    Balanced,
    Discover,
}
#[derive(Clone, Debug)]
pub enum Edit {
    Add(Vec<Track>),
    Import,
    Pin,
    Up,
    Down,
    Remove,
    Hide,
    Replace,
    Fill,
    Undo,
    Clear,
    Play,
    Save,
    Preview,
    Apply,
    Retry(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Manual,
    Queue,
    Liked,
    Top,
    Radio,
    Suggested,
}
#[derive(Clone)]
pub(crate) struct Slot {
    pub track: Arc<Track>,
    pub pinned: bool,
    pub selected: bool,
    pub source: Source,
}
impl Slot {
    fn new(track: Track, source: Source) -> Self {
        Self {
            track: Arc::new(track),
            pinned: false,
            selected: false,
            source,
        }
    }
}
#[derive(Default)]
pub(crate) struct Draft {
    pub rows: Vec<Slot>,
    pub mode: Mode,
    pub batch: Batch,
    pub name: String,
    hidden: HashSet<String>,
    undo: VecDeque<(Vec<Slot>, HashSet<String>)>,
    pub feedback: Option<(usize, usize)>,
}
impl Draft {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    fn checkpoint(&mut self) {
        if self.undo.len() == 12 {
            self.undo.pop_front();
        }
        self.undo
            .push_back((self.rows.clone(), self.hidden.clone()));
        self.feedback = None;
    }
    fn change(&mut self, edit: Edit) {
        if matches!(edit, Edit::Undo) {
            if let Some(previous) = self.undo.pop_back() {
                (self.rows, self.hidden) = previous;
                self.feedback = None;
            }
            return;
        }
        if !matches!(edit, Edit::Clear) && !self.rows.iter().any(|r| r.selected) {
            return;
        }
        self.checkpoint();
        match edit {
            Edit::Clear => {
                self.rows.clear();
                self.hidden.clear();
            }
            Edit::Hide => {
                self.rows.retain(|row| {
                    if row.selected {
                        self.hidden.insert(row.track.uri.clone());
                    }
                    !row.selected
                });
            }
            Edit::Remove => self.rows.retain(|row| !row.selected),
            Edit::Pin => {
                let pin = self.rows.iter().any(|r| r.selected && !r.pinned);
                for row in &mut self.rows {
                    if row.selected {
                        row.pinned = pin;
                    }
                }
            }
            Edit::Up | Edit::Down => {
                let down = matches!(edit, Edit::Down);
                let n = self.rows.len();
                for step in 1..n {
                    let i = if down { n - step } else { step };
                    if self.rows[i].selected != down && self.rows[i - 1].selected == down {
                        self.rows.swap(i - 1, i);
                    }
                }
            }
            _ => unreachable!(),
        }
    }

    fn changeable(&self, replace: bool) -> Vec<usize> {
        // A manual duplicate is intentional. Never collapse or reroll its occurrences.
        let mut seen = HashSet::new();
        let duplicates: HashSet<_> = self
            .rows
            .iter()
            .filter_map(|row| {
                let uri = row.track.uri.as_str();
                (!seen.insert(uri)).then_some(uri)
            })
            .collect();
        (0..if replace {
            self.rows.len()
        } else {
            self.rows.len().max(30)
        })
            .filter(|&i| {
                self.rows.get(i).is_none_or(|r| {
                    !r.pinned
                        && if replace {
                            r.selected
                        } else {
                            !duplicates.contains(r.track.uri.as_str())
                        }
                })
            })
            .collect()
    }
    fn fill(&mut self, positions: Vec<usize>, pool: Vec<Slot>) {
        let wanted = positions.len();
        let count = wanted.min(pool.len());
        if count > 0 {
            self.checkpoint();
        }
        for (i, mut row) in positions.into_iter().zip(pool) {
            if i == self.rows.len() {
                self.rows.push(row);
            } else {
                row.selected = self.rows[i].selected;
                self.rows[i] = row;
            }
        }
        self.feedback = Some((count, wanted));
    }
}

// Borrow candidates, cloning metadata only for the chosen rows. No network request.
fn suggestions<'a>(app: &'a App, positions: &[usize]) -> Vec<Slot> {
    if positions.is_empty() {
        return Vec::new();
    }
    let mut rng = rand::rng();
    let mut known = Vec::new();
    let mut fresh = Vec::new();
    let p = &app.dj_profile;
    let mut used: HashSet<&str> = app
        .draft
        .rows
        .iter()
        .map(|r| r.track.uri.as_str())
        .collect();
    used.extend(app.draft.hidden.iter().map(String::as_str));
    used.extend(app.dj_heard.iter().map(String::as_str));
    used.extend(p.heard.iter().map(String::as_str));
    used.extend(
        app.home
            .recently_played
            .get()
            .into_iter()
            .flatten()
            .map(|r| r.track.uri.as_str()),
    );
    let current = app.current_track_uri();
    let n = positions.len().max(30);
    let mut add = |track: &'a Track, source: Source| {
        if crate::mix::available(track, app.settings.allow_explicit, &p.skipped)
            && !p.excludes(track)
            && current.as_deref() != Some(&track.uri)
            && used.insert(&track.uri)
        {
            let pool = if matches!(source, Source::Liked | Source::Top)
                || app.is_saved(&track.uri) == Some(true)
            {
                &mut known
            } else {
                &mut fresh
            };
            pool.push((track, source));
        }
    };
    for t in app.home.top_tracks.get().into_iter().flatten() {
        add(t, Source::Top);
    }
    // A uniform sample keeps the work bounded even for six-figure libraries.
    let liked = &app.library.liked.items;
    if !liked.is_empty() {
        for i in rand::seq::index::sample(&mut rng, liked.len(), liked.len().min(n * 8)) {
            add(&liked[i].track, Source::Liked);
        }
    }
    for t in app.home.recommendations.get().into_iter().flatten() {
        add(t, Source::Suggested);
    }
    for page in app.radio_pages.values() {
        for t in page.songs.get().into_iter().flatten() {
            add(t, Source::Radio);
        }
    }
    known.shuffle(&mut rng);
    fresh.shuffle(&mut rng);
    let mut rows: Vec<Slot> = Vec::with_capacity(positions.len().min(known.len() + fresh.len()));
    let proposed = positions.len().min(known.len() + fresh.len());
    for (i, &position) in positions.iter().take(proposed).enumerate() {
        let prefer_known = match app.draft.mode {
            Mode::Familiar => i % 5 != 4,
            Mode::Balanced => i % 2 == 1,
            Mode::Discover => i % 5 == 4,
        };
        // A retained neighbour can be a pin, an intentional duplicate or
        // simply an untouched row when replacing one song. Check both sides.
        let previous = position.checked_sub(1).and_then(|at| {
            if i > 0 && positions[i - 1] == at {
                rows.last()
            } else {
                app.draft.rows.get(at)
            }
        });
        let following = if i + 1 < proposed && positions[i + 1] == position + 1 {
            None
        } else {
            app.draft.rows.get(position + 1)
        };
        let (first, second) = if prefer_known {
            (&mut known, &mut fresh)
        } else {
            (&mut fresh, &mut known)
        };
        let fits = |pool: &[(&Track, Source)]| {
            pool.iter()
                .enumerate()
                .rev()
                .take(32)
                .find_map(|(j, (track, _))| {
                    let conflicts = [previous, following].into_iter().flatten().any(|slot| {
                        let Some(a) = slot.track.artists.first() else {
                            return false;
                        };
                        let Some(b) = track.artists.first() else {
                            return false;
                        };
                        match (a.id.as_deref(), b.id.as_deref()) {
                            (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => a == b,
                            _ => !a.name.is_empty() && a.name.eq_ignore_ascii_case(&b.name),
                        }
                    });
                    (!conflicts).then_some(j)
                })
        };
        let (track, source) = if let Some(j) = fits(first) {
            first.swap_remove(j)
        } else if let Some(j) = fits(second) {
            second.swap_remove(j)
        } else if let Some(item) = first.pop().or_else(|| second.pop()) {
            item
        } else {
            break;
        };
        rows.push(Slot::new(track.clone(), source));
    }
    rows
}

impl App {
    pub(crate) fn edit_set(&mut self, edit: Edit) {
        match edit {
            Edit::Preview => {
                let choices = self.editable_playlists();
                self.draft.preview(choices);
                self.next_preview();
            }
            Edit::Retry(id) => {
                self.draft.batch.retry(&id);
                self.next_preview();
            }
            Edit::Apply => {
                let writable = self.editable_playlists();
                let batch = &mut self.draft.batch;
                let token = batch.token;
                let mut writes = Vec::new();
                if batch.busy() {
                    return;
                }
                for target in &mut batch.targets {
                    let Status::Ready(existing) = &target.status else {
                        continue;
                    };
                    if !writable.iter().any(|(id, _)| id == &target.id) {
                        target.status = Status::Failed;
                        continue;
                    }
                    let items: Vec<_> = batch
                        .tracks
                        .iter()
                        .filter(|t| !existing.contains(&t.uri))
                        .map(|t| PlayableItem::Track((**t).clone()))
                        .collect();
                    if !items.is_empty() {
                        target.status = Status::Writing(items.len());
                        writes.push((target.id.clone(), target.name.clone(), items));
                    }
                }
                for (id, name, items) in writes {
                    self.add_playlist_batch(id, name, items, None, Some(token));
                }
            }
            Edit::Fill | Edit::Replace => {
                self.dj_profile.check_day();
                let positions = self.draft.changeable(matches!(edit, Edit::Replace));
                let pool = suggestions(self, &positions);
                self.draft.fill(positions, pool);
            }
            Edit::Import | Edit::Add(_) => {
                let (tracks, source) = if let Edit::Add(items) = edit {
                    (items, Source::Manual)
                } else {
                    (
                        self.queue
                            .get()
                            .into_iter()
                            .flat_map(|q| &q.queue)
                            .filter_map(|i| match i {
                                PlayableItem::Track(t) => Some(t.clone()),
                                _ => None,
                            })
                            .collect(),
                        Source::Queue,
                    )
                };
                let wanted = tracks.len();
                let rows: Vec<_> = tracks
                    .into_iter()
                    .filter(|t| crate::mix::available(t, self.settings.allow_explicit, &[]))
                    .map(|t| Slot::new(t, source))
                    .collect();
                let count = rows.len();
                if count > 0 {
                    self.draft.checkpoint();
                    for row in &rows {
                        self.draft.hidden.remove(&row.track.uri);
                    }
                    self.draft.rows.extend(rows);
                }
                self.draft.feedback = Some((count, wanted));
                self.show_queue_panel = true;
                self.show_friends_panel = false;
                self.queue_tab = QueueTab::Set;
            }
            Edit::Play | Edit::Save => {
                if self.draft.rows.is_empty() {
                    return;
                }
                let uris: Vec<_> = self
                    .draft
                    .rows
                    .iter()
                    .map(|r| r.track.uri.clone())
                    .collect();
                if matches!(edit, Edit::Play) {
                    let de = self.locale == crate::i18n::Locale::German;
                    if uris.len() > crate::app::MAX_PLAYED_URIS {
                        self.toast_error(if de {
                            "Über 500 Songs. Speichere das Set als Playlist."
                        } else {
                            "Over 500 songs. Save the set as a playlist."
                        });
                        return;
                    }
                    if (self.soloist_waiting() && !self.soloist_recovering())
                        || self.now_playing().is_some_and(|n| !n.can_control)
                    {
                        self.toast_error(if de {
                            "Wähle ein verfügbares Wiedergabegerät."
                        } else {
                            "Select an available playback device."
                        });
                        return;
                    }
                    if self.draft.rows.iter().any(|s| {
                        !crate::mix::available(&s.track, self.settings.allow_explicit, &[])
                    }) {
                        self.toast_error(if self.locale == crate::i18n::Locale::German {
                            "Ein Titel ist gesperrt."
                        } else {
                            "A song is restricted."
                        });
                        return;
                    }
                    self.actions.push(Action::PlayUris { uris, index: 0 });
                } else {
                    let name = self.draft.name.trim();
                    self.actions.push(Action::CreatePlaylist {
                        name: if name.is_empty() {
                            "Rustifly DJ".to_owned()
                        } else {
                            name.to_owned()
                        },
                        public: false,
                        add_uris: uris,
                    });
                }
            }
            _ => self.draft.change(edit),
        }
    }
}

/// A preview holds one immutable, deduplicated selection. Subsequent set edits
/// cannot change an operation which is already being reviewed.
#[derive(Default)]
pub(crate) struct Batch {
    pub choices: HashSet<String>,
    pub targets: Vec<Target>,
    pub tracks: Vec<Arc<Track>>,
    token: u64,
}
pub(crate) struct Target {
    pub id: String,
    pub name: String,
    pub status: Status,
}
pub(crate) enum Status {
    Pending,
    Checking,
    Ready(HashSet<String>),
    Writing(usize),
    Done(usize),
    Failed,
}
fn batch_token() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
impl Draft {
    fn preview(&mut self, writable: Vec<(String, String)>) {
        let batch = &mut self.batch;
        if !batch.targets.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        batch.tracks = self
            .rows
            .iter()
            .filter(|s| s.selected && seen.insert(&s.track.uri))
            .map(|r| Arc::clone(&r.track))
            .collect();
        if batch.tracks.is_empty() {
            return;
        }
        batch.token = batch_token();
        batch.targets = writable
            .into_iter()
            .filter(|(id, _)| batch.choices.contains(id))
            .map(|(id, name)| Target {
                id,
                name,
                status: Status::Pending,
            })
            .collect();
    }
}
impl Batch {
    pub fn busy(&self) -> bool {
        self.targets.iter().any(|t| {
            matches!(
                t.status,
                Status::Checking | Status::Pending | Status::Writing(_)
            )
        })
    }
    fn retry(&mut self, id: &str) {
        if self.busy() {
            return;
        }
        if let Some(t) = self
            .targets
            .iter_mut()
            .find(|t| t.id == id && matches!(t.status, Status::Failed))
        {
            self.token = batch_token();
            t.status = Status::Pending;
        }
    }
    pub fn checked(&mut self, token: u64, id: &str, result: Option<Vec<String>>) {
        if token == self.token
            && let Some(t) = self
                .targets
                .iter_mut()
                .find(|t| t.id == id && matches!(t.status, Status::Checking))
        {
            t.status = match result {
                Some(uris) => Status::Ready(uris.into_iter().collect()),
                None => Status::Failed,
            };
        }
    }
    pub fn written(&mut self, token: u64, id: &str, success: bool) {
        if token == self.token
            && let Some(t) = self.targets.iter_mut().find(|t| t.id == id)
            && let Status::Writing(n) = t.status
        {
            t.status = if success {
                Status::Done(n)
            } else {
                Status::Failed
            };
        }
    }
}
impl App {
    // One membership read in flight at a time. Never fall through to a write
    // when a remote preview is missing or fails.
    pub(crate) fn next_preview(&mut self) {
        let b = &mut self.draft.batch;
        if b.targets
            .iter()
            .any(|t| matches!(t.status, Status::Checking))
        {
            return;
        }
        if let Some(t) = b
            .targets
            .iter_mut()
            .find(|t| matches!(t.status, Status::Pending))
        {
            t.status = Status::Checking;
            self.backend
                .api(crate::backend::ApiRequest::CheckPlaylistDuplicates {
                    batch: Some(b.token),
                    playlist_id: t.id.clone(),
                    playlist_name: t.name.clone(),
                    items: b
                        .tracks
                        .iter()
                        .map(|t| PlayableItem::Track((**t).clone()))
                        .collect(),
                    position: None,
                });
        }
    }
}
