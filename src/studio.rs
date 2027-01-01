//! Offline listening journal, mix archive and personal library rules.
//! All durable state lives in the same account-scoped file as the queue.
use crate::api::models::Track;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod personal;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Studio {
    pub days: BTreeMap<String, Day>,
    pub songs: BTreeMap<String, Song>,
    #[serde(skip_serializing_if = "std::collections::VecDeque::is_empty")]
    pub(crate) listening: std::collections::VecDeque<personal::Visit>,
    #[serde(skip_serializing_if = "std::collections::VecDeque::is_empty")]
    pub timeline: std::collections::VecDeque<(String, String, bool)>,
    pub mixes: Vec<Set>,
    pub rules: Vec<Rule>,
    pub home_view: HomeView,
    pub shelves: Vec<u8>,
    pub hidden: Vec<u8>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub layouts: BTreeMap<u8, HomeLayout>,
    pub eq: BTreeMap<String, DeviceEq>,
    pub covers: BTreeMap<String, Artwork>,
    pub preferred: Option<String>,
    pub gaming: bool,
    pub private: bool,
    pub overlap: u16,
    pub mini_opacity: u8,
    pub mini_plain: bool,
    pub mini_unpinned: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub companion: Vec<Companion>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) lyric_offsets: Vec<(String, i16)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) output_offsets: Vec<(String, i16)>,
}

/// Optional local timed text. Never sent to a lyrics provider.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Companion {
    pub uri: String,
    pub kind: u8,
    pub lines: Vec<crate::lyrics::Line>,
}
impl Companion {
    pub fn line(&self, ms: u32) -> Option<&crate::lyrics::Line> {
        let index = self
            .lines
            .partition_point(|l| l.at_ms.is_some_and(|t| t <= ms))
            .checked_sub(1)?;
        self.lines.get(index).filter(|line| !line.text.is_empty())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Artwork {
    pub hue: u8,
    pub letters: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceEq {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<crate::eq::engine::Engine>,
    pub on: bool,
    pub bands: [f32; 10],
    pub preamp: f32,
    pub balance: f32,
    pub mono: bool,
    pub headroom: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub week: String,
    pub ms: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub first: String,
    pub last: String,
    pub plays: u32,
    pub skips: u32,
    pub ms: u64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub date: String,
    pub names: Vec<String>,
    pub uris: Vec<String>,
    pub starred: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub label: String,
    pub text: String,
    pub unplayed: bool,
    pub clean: bool,
    pub max_minutes: u8,
    pub popularity: u8,
    pub after: u16,
    pub duplicates: bool,
    pub versions: bool,
    pub min_plays: u16,
    pub genre: String,
    pub mood: crate::mix::Mood,
}
impl Default for Rule {
    fn default() -> Self {
        Self {
            label: String::new(),
            text: String::new(),
            unplayed: false,
            clean: false,
            max_minutes: 0,
            popularity: 100,
            after: 0,
            duplicates: false,
            versions: false,
            min_plays: 0,
            genre: String::new(),
            mood: Default::default(),
        }
    }
}
impl Rule {
    pub fn accepts(&self, t: &Track, played: bool, query: &str) -> bool {
        (!self.unplayed || !played)
            && (!self.clean || !t.explicit)
            && (self.max_minutes == 0 || t.duration_ms <= u32::from(self.max_minutes) * 60_000)
            && (self.popularity >= 100 || t.popularity.is_some_and(|p| p <= self.popularity))
            && (self.after == 0
                || t.album
                    .as_ref()
                    .and_then(|a| a.release_date.as_deref())
                    .and_then(|d| d.get(..4))
                    .and_then(|d| d.parse::<u16>().ok())
                    .is_some_and(|y| y >= self.after))
            && (query.is_empty()
                || t.name.to_lowercase().contains(query)
                || t.artists
                    .iter()
                    .any(|a| a.name.to_lowercase().contains(query))
                || t.album
                    .as_ref()
                    .is_some_and(|a| a.name.to_lowercase().contains(query)))
    }
}
pub fn identity(t: &Track) -> (String, String) {
    (
        recording(&t.name),
        t.artists
            .first()
            .map_or_else(String::new, |a| a.name.trim().to_lowercase()),
    )
}

fn recording(raw: &str) -> String {
    let title = raw.to_lowercase();
    let mut name = title.trim();
    for suffix in [
        " - remaster",
        " (remaster",
        " [remaster",
        " - single version",
        " - radio edit",
        " (radio edit)",
    ] {
        if let Some((head, _)) = name.split_once(suffix) {
            name = head;
        }
    }
    name.trim().to_owned()
}

/// Match explicitly labelled editions only. A shared title by unrelated
/// artists or a second copy of the exact same recording is not an edition.
type Edition = ((String, String), String);
fn edition(t: &Track) -> Option<Edition> {
    let artist = t.artists.first()?;
    let artist = artist
        .id
        .as_ref()
        .filter(|id| !id.is_empty())
        .cloned()
        .unwrap_or_else(|| artist.name.trim().to_lowercase());
    let title = t.name.trim().to_lowercase();
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    let mut root = title.as_str();
    while let Some((head, tail)) = [" - ", " (", " [", " – "]
        .into_iter()
        .filter_map(|s| root.rsplit_once(s))
        .max_by_key(|(h, _)| h.len())
    {
        let tag = tail.trim_end_matches([')', ']']).trim();
        if head.is_empty()
            || !(tag.split_whitespace().any(|word| {
                matches!(
                    word,
                    "remix"
                        | "remaster"
                        | "remastered"
                        | "akustik"
                        | "acoustic"
                        | "instrumental"
                        | "demo"
                )
            }) || tag == "live"
                || tag.starts_with("live ")
                || matches!(
                    tag,
                    "radio edit"
                        | "single version"
                        | "album version"
                        | "studio version"
                        | "sped up"
                        | "slowed"
                        | "extended mix"
                ))
        {
            break;
        }
        root = head.trim_end();
    }
    Some(((artist, root.to_string()), title))
}

pub(crate) fn version_rows<'a>(rows: impl Iterator<Item = (usize, &'a Track)>) -> Vec<usize> {
    use std::collections::{HashMap, HashSet};
    let mut groups = HashMap::new();
    let mut unique = HashSet::new();
    let mut found = Vec::new();
    for (idx, track) in rows {
        if !unique.insert(&track.uri) {
            continue;
        }
        let Some((group, title)) = edition(track) else {
            continue;
        };
        let (first, original, shown) = groups
            .entry(group)
            .or_insert_with(|| (idx, title.clone(), false));
        if *original != title {
            if !*shown {
                found.push(*first);
                *shown = true;
            }
            found.push(idx);
        }
    }
    found
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HomeView {
    #[default]
    Quick,
    Focus,
    Compact,
}

pub const DEFAULT_SHELVES: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HomeLayout {
    #[serde(default)]
    view: HomeView,
    order: Vec<u8>,
    hidden: Vec<u8>,
}

impl Studio {
    pub fn save_layout(&mut self, slot: u8) {
        self.layouts.insert(
            slot,
            HomeLayout {
                view: self.home_view,
                order: self.order().to_vec(),
                hidden: self.hidden.clone(),
            },
        );
    }

    pub fn restore_layout(&mut self, slot: u8) -> bool {
        let Some(layout) = self.layouts.get(&slot) else {
            return false;
        };
        self.home_view = layout.view;
        self.shelves.clone_from(&layout.order);
        self.hidden.clone_from(&layout.hidden);
        true
    }

    pub fn output_offset(&self, id: &str) -> i16 {
        self.output_offsets
            .iter()
            .rev()
            .find(|(k, _)| k == id)
            .map_or(0, |(_, n)| (*n).clamp(-5000, 5000))
    }
    pub fn set_output_offset(&mut self, id: String, ms: i16) {
        if id.is_empty() {
            return;
        }
        self.output_offsets.retain(|(key, _)| key != &id);
        if ms != 0 {
            self.output_offsets.push((id, ms.clamp(-5000, 5000)));
            self.output_offsets
                .drain(..self.output_offsets.len().saturating_sub(32));
        }
    }
    pub fn lyric_offset(&self, uri: &str) -> i16 {
        self.lyric_offsets
            .iter()
            .rev()
            .find(|(key, _)| key == uri)
            .map_or(0, |(_, offset)| (*offset).clamp(-5000, 5000))
    }

    pub fn set_lyric_offset(&mut self, uri: &str, ms: i16) {
        if uri.is_empty() {
            return;
        }
        self.lyric_offsets.retain(|(key, _)| key != uri);
        if ms != 0 {
            self.lyric_offsets
                .push((uri.to_owned(), ms.clamp(-5000, 5000)));
            self.lyric_offsets
                .drain(..self.lyric_offsets.len().saturating_sub(256));
        }
    }

    pub fn order(&self) -> [u8; 8] {
        let mut out = DEFAULT_SHELVES;
        let mut used = 0;
        for &id in self.shelves.iter().chain(&DEFAULT_SHELVES) {
            if id < 8 && !out[..used].contains(&id) {
                out[used] = id;
                used += 1;
            }
        }
        out
    }
    pub fn archive(&mut self, tracks: &[Track]) {
        if self.private || tracks.is_empty() {
            return;
        }
        let uris: Vec<_> = tracks.iter().take(60).map(|t| t.uri.clone()).collect();
        if self.mixes.iter().any(|m| m.uris == uris) {
            return;
        }
        let names = tracks
            .iter()
            .take(60)
            .map(|t| {
                format!(
                    "{} · {}",
                    t.name,
                    t.artists.first().map_or("", |a| a.name.as_str())
                )
            })
            .collect();
        let date = jiff::ZonedDateTime::now()
            .strftime("%d.%m.%Y  %H:%M")
            .to_string();
        self.mixes.insert(
            0,
            Set {
                date,
                names,
                uris,
                starred: false,
            },
        );
        if self.mixes.len() > 24
            && let Some(i) = self.mixes.iter().rposition(|s| !s.starred)
        {
            self.mixes.remove(i);
        }
    }
    pub fn log(&mut self, n: &crate::app::NowPlaying, elapsed: u32, played: bool, skip: bool) {
        if self.private || !n.uri.starts_with("spotify:track:") || n.is_episode {
            return;
        }
        let date = jiff::ZonedDateTime::now();
        // The common 600 ms tick only advances two existing counters.
        // Look up by reference, and keep the original per-day boundary.
        let day = date.date().to_string();
        self.visit(&n.uri, &day, elapsed, played, skip);
        if !played
            && !skip
            && let Some(item) = self.songs.get_mut(n.uri.as_str())
            && item.last == day
            && let Some(total) = self.days.get_mut(day.as_str())
        {
            total.ms = total.ms.saturating_add(u64::from(elapsed));
            item.ms = item.ms.saturating_add(u64::from(elapsed));
            return;
        }
        if played || skip {
            self.timeline.push_front((
                n.uri.clone(),
                date.strftime("%Y-%m-%d  %H:%M").to_string(),
                skip,
            ));
            self.timeline.truncate(512);
        }
        let total = self.days.entry(day.clone()).or_insert_with(|| Day {
            week: date.strftime("%G-%V").to_string(),
            ms: 0,
        });
        total.ms = total.ms.saturating_add(u64::from(elapsed));
        while self.days.len() > 740 {
            self.days.pop_first();
        }
        if self.songs.len() >= 4096
            && !self.songs.contains_key(&n.uri)
            && let Some(key) = self
                .songs
                .iter()
                .min_by_key(|(_, s)| (&s.last, s.plays))
                .map(|(key, _)| key.clone())
        {
            self.songs.remove(&key);
        }
        let item = self.songs.entry(n.uri.clone()).or_insert_with(|| Song {
            title: n.title.clone(),
            artist: n
                .artists
                .first()
                .map_or_else(|| n.subtitle.clone(), |a| a.name.clone()),
            first: day.clone(),
            ..Song::default()
        });
        if item.last.get(..4) != day.get(..4) {
            item.ms = 0;
            item.plays = 0;
            item.skips = 0;
        }
        item.last = day;
        item.ms = item.ms.saturating_add(u64::from(elapsed));
        item.skips = item.skips.saturating_add(u32::from(skip));
        item.plays = item.plays.saturating_add(u32::from(played));
    }
}

#[derive(Clone, Debug)]
pub enum Command {
    SmartQueue,
    Loop(Option<u32>),
    Feedback(i8),
    BindDevice(bool),
    Prefer(Option<String>),
}
#[derive(Default)]
pub(crate) struct Session {
    pub mini: bool,
    pub lyric_window: bool,
    pub plays_revision: u64,
    pub next: Option<std::time::Instant>,
    pub last: Option<std::time::Instant>,
    pub position: u32,
    pub uri: String,
    pub counted: bool,
    pub listened: u32,
    pub active: bool,
    pub loop_point: Option<(String, u32, Option<u32>)>,
    pub loop_wait: Option<std::time::Instant>,
    pub poll: Option<std::time::Instant>,
    #[cfg(all(windows, feature = "soloist-native-audio"))]
    pub profile_output: Option<String>,
    pub sleeping: bool,
    pub loading: Option<(String, std::time::Instant)>,
    pub switched: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn home_profiles_survive_roundtrip_independently() {
        let mut s: Studio = serde_json::from_str("{}").unwrap();
        assert!(!s.restore_layout(0));
        s.shelves = vec![5, 2];
        s.hidden = vec![3];
        s.save_layout(0);
        s.shelves.clear();
        s.hidden.clear();
        s.save_layout(1);
        let mut loaded: Studio = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert!(loaded.restore_layout(0));
        assert_eq!(&loaded.order()[..2], &[5, 2]);
        assert_eq!(loaded.hidden, vec![3]);
        assert!(loaded.restore_layout(1));
        assert_eq!(loaded.order(), s.order());
        assert!(loaded.hidden.is_empty());
    }
    #[test]
    fn three_hours_of_ticks_survive_save_resume_and_private_mode() {
        let mut journal = Studio::default();
        let mut song = crate::app::NowPlaying {
            local: true,
            device_name: None,
            device_kind: None,
            uri: String::new(),
            id: None,
            title: "Test".into(),
            artists: vec![],
            subtitle: String::new(),
            album_name: String::new(),
            album_id: None,
            show_id: None,
            art_url: None,
            art_small: None,
            duration_ms: 180_000,
            position_ms: 0,
            playing: true,
            loading: false,
            shuffle: false,
            repeat: crate::player::RepeatMode::Off,
            volume_percent: 70,
            can_control: true,
            can_set_volume: true,
            is_episode: false,
            resuming: false,
        };
        for track in 0..60 {
            song.uri = format!("spotify:track:demo{track}");
            for tick in 0..300 {
                journal.log(&song, 600, tick == 50, false);
            }
            if track % 10 == 0 {
                let saved = serde_json::to_string(&journal).unwrap();
                journal = serde_json::from_str(&saved).unwrap();
            }
        }
        assert_eq!(journal.timeline.len(), 60);
        assert_eq!(journal.timeline[0].0, "spotify:track:demo59");
        assert_eq!(journal.days.values().map(|d| d.ms).sum::<u64>(), 10_800_000);
        assert!(
            journal
                .songs
                .values()
                .all(|s| s.plays == 1 && s.ms == 180_000)
        );
        journal.private = true;
        let before = journal.clone();
        journal.log(&song, 600, true, true);
        assert_eq!(journal, before);
    }

    #[test]
    fn versions_include_original_and_require_artist_and_distinct_editions() {
        let make = |name: &str, artist: &str, id: &str| Track {
            uri: id.into(),
            name: name.into(),
            artists: vec![crate::api::models::ArtistRef {
                name: artist.into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let tracks = [
            make("One", "A", "0"),
            make("One", "B", "1"),
            make("One (Live)", "A", "2"),
            make("One (Live)", "A", "2"),
            make("One - 2025 Remaster", "A", "3"),
            make("Two", "C", "4"),
            make("Two", "C", "5"),
            make("Two (Part II)", "C", "6"),
        ];
        assert_eq!(version_rows(tracks.iter().enumerate()), [0, 2, 4]);
        let old: Rule = serde_json::from_str(r#"{"duplicates":true}"#).unwrap();
        assert!(old.duplicates && !old.versions);
    }

    #[test]
    fn missing_sections_and_corrupt_order_recover() {
        let mut s: Studio = serde_json::from_str("{}").unwrap();
        s.shelves = vec![5, 9, 5, 1];
        assert_eq!(s.order(), [5, 1, 0, 2, 3, 4, 6, 7]);
    }
    #[test]
    fn archive_keeps_favourites_and_bounds_unpinned_history() {
        let mut s = Studio::default();
        let track = |n| Track {
            uri: format!("spotify:track:{n}"),
            ..Track::default()
        };
        s.archive(&[track(0)]);
        s.mixes[0].starred = true;
        for n in 1..40 {
            s.archive(&[track(n)])
        }
        assert_eq!(s.mixes.len(), 24);
        assert!(s.mixes.last().unwrap().starred);
        assert_eq!(
            serde_json::from_str::<Studio>(&serde_json::to_string(&s).unwrap()).unwrap(),
            s
        );
    }
}

#[cfg(test)]
mod timing_tests {
    use super::*;
    #[test]
    fn song_timing_is_bounded_and_round_trips() {
        let mut s: Studio = serde_json::from_str("{}").unwrap();
        assert_eq!(s.lyric_offset("a"), 0);
        for i in 0..257 {
            s.set_lyric_offset(&i.to_string(), -100);
        }
        assert_eq!(s.lyric_offset("0"), 0);
        s.set_lyric_offset("a", 9000);
        let mut s: Studio = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(s.lyric_offset("a"), 5000);
        s.set_lyric_offset("a", 0);
        assert_eq!(s.lyric_offset("a"), 0);
        assert_eq!(s.lyric_offset("256"), -100);
        s.set_output_offset("audio/a".into(), 200);
        assert_eq!(s.output_offset("audio/a"), 200);
        assert_eq!(s.output_offset("connect/a"), 0);
        let mut saved: Studio = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        saved.set_output_offset("audio/a".into(), 0);
        assert_eq!(saved.output_offset("audio/a"), 0);
        assert_eq!(saved.lyric_offset("256"), -100);
    }
}
