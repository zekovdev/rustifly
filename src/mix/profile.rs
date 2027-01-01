//! Local DJ preferences. Only the small, account-scoped profile is persisted.
use super::{FAMILIAR, Track};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mood {
    #[default]
    Auto,
    Chill,
    Party,
    Drive,
    Focus,
    Wild,
    Gaming,
    Training,
}

impl Mood {
    fn terms(self) -> &'static [&'static str] {
        match self {
            Self::Chill => &[
                "chill",
                "acoustic",
                "downtempo",
                "soul",
                "lo-fi",
                "lofi",
                "sunset",
                "mellow",
                "lounge",
            ],
            Self::Gaming => &[
                "gaming",
                "soundtrack",
                "synthwave",
                "electronic",
                "phonk",
                "drum and bass",
                "cyberpunk",
                "instrumental",
            ],
            Self::Training => &[
                "training",
                "workout",
                "running",
                "gym",
                "hardstyle",
                "energy",
                "cardio",
                "power",
                "techno",
                "drum and bass",
            ],
            Self::Party => &[
                "dance", "club", "disco", "house", "party", "remix", "techno", "rave", "edm",
            ],
            Self::Drive => &[
                "night", "drive", "synth", "road", "wave", "midnight", "electro", "garage", "city",
            ],
            Self::Focus => &[
                "ambient",
                "piano",
                "instrumental",
                "classical",
                "study",
                "focus",
                "minimal",
                "lo-fi",
                "lofi",
            ],
            _ => &[],
        }
    }

    pub(crate) fn matches(self, text: &str) -> bool {
        if self.terms().is_empty() {
            return false;
        }
        let text = text.to_lowercase();
        self.terms().iter().any(|term| text.contains(term))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub mood: Mood,
    pub discovery: u8,
    pub deep: bool,
    pub continuous: bool,
    // Suggested tracks expire sooner than tracks that actually played.
    pub heard: Vec<String>,
    pub skipped: Vec<String>,
    pub banned: BTreeMap<String, String>,
    pub blocked_artists: BTreeMap<String, String>,
    pub skip_day: String,
    pub today: BTreeMap<String, String>,
    pub random: bool,
    pub flow: i8,
    pub daypart: bool,
    affinities: BTreeMap<String, i8>,
    by_time: [BTreeMap<String, i8>; 4],
    #[serde(skip)]
    period: usize,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            mood: Mood::Auto,
            discovery: 92,
            deep: false,
            continuous: true,
            heard: Vec::new(),
            skipped: Vec::new(),
            banned: BTreeMap::new(),
            blocked_artists: Default::default(),
            skip_day: String::new(),
            today: Default::default(),
            random: false,
            flow: 0,
            daypart: false,
            affinities: BTreeMap::new(),
            by_time: Default::default(),
            period: 0,
        }
    }
}
fn remember(list: &mut Vec<String>, uri: &str, limit: usize) {
    list.retain(|v| v != uri);
    list.push(uri.to_owned());
    list.drain(..list.len().saturating_sub(limit));
}
impl Profile {
    pub(super) fn select_period(&mut self, hour: u8) {
        self.period = usize::from(hour.min(23) / 6);
    }
    pub fn feedback(&mut self, uri: &str, artists: &[crate::api::models::ArtistRef], points: i8) {
        if !uri.starts_with("spotify:track:") {
            return;
        }
        remember(&mut self.heard, uri, 600);
        if points < 0 {
            remember(&mut self.skipped, uri, 80);
        } else if points > 0 {
            self.skipped.retain(|s| s != uri);
        }
        if points == 0 {
            return;
        }
        for a in artists {
            let key = a.uri.as_deref().unwrap_or(&a.name);
            if key.is_empty() {
                continue;
            }
            if self.daypart {
                let hour = jiff::ZonedDateTime::now()
                    .strftime("%H")
                    .to_string()
                    .parse::<u8>()
                    .unwrap_or(12);
                let weights = &mut self.by_time[usize::from(hour / 6)];
                if weights.len() >= 96 && !weights.contains_key(key) {
                    weights.retain(|_, v| {
                        *v -= v.signum();
                        *v != 0
                    });
                    if weights.len() >= 96 {
                        weights.pop_first();
                    }
                }
                let weight = weights.entry(key.to_owned()).or_default();
                *weight = weight.saturating_add(points).clamp(-4, 4);
            }
            if self.affinities.len() >= 256 && !self.affinities.contains_key(key) {
                self.affinities.retain(|_, v| {
                    *v -= v.signum();
                    *v != 0
                });
                if self.affinities.len() >= 256 {
                    self.affinities.pop_first();
                }
            }
            let v = self.affinities.entry(key.to_string()).or_default();
            *v = v.saturating_add(points).clamp(-5, 5);
            if *v == 0 {
                self.affinities.remove(key);
            }
        }
    }

    pub(super) fn rank(&self, t: &Track, genre_match: bool) -> i16 {
        if self.random {
            return 0;
        }
        let affinity = t
            .artists
            .first()
            .and_then(|a| self.affinities.get(a.uri.as_deref().unwrap_or(&a.name)))
            .copied()
            .unwrap_or_default();
        let rhythm = if self.daypart {
            t.artists
                .first()
                .and_then(|a| self.by_time[self.period].get(a.uri.as_deref().unwrap_or(&a.name)))
                .copied()
                .unwrap_or_default()
        } else {
            0
        };
        let style = genre_match
            || self.mood.matches(&t.name)
            || t.album.as_ref().is_some_and(|a| self.mood.matches(&a.name));
        let rare = if self.deep {
            t.popularity.map_or(0, |p| (50 - i16::from(p)) / 6)
        } else {
            0
        };
        i16::from(affinity) + i16::from(rhythm) + rare + if style { 12 } else { 0 }
    }

    pub(super) fn familiar_at(&self, index: usize) -> bool {
        if self.discovery == 92 {
            return (index + 1).is_multiple_of(FAMILIAR);
        }
        let ratio = 100 - usize::from(self.discovery.min(100));
        (index + 1) * ratio / 100 > index * ratio / 100
    }
}

impl Profile {
    pub(crate) fn excludes(&self, track: &crate::api::models::Track) -> bool {
        self.banned.contains_key(&track.uri)
            || (self.today.contains_key(&track.uri)
                && self.skip_day == jiff::ZonedDateTime::now().strftime("%F").to_string())
            || track.artists.iter().any(|a| {
                self.blocked_artists
                    .contains_key(a.id.as_deref().unwrap_or(&a.name))
            })
    }
    pub(crate) fn check_day(&mut self) {
        let now = jiff::ZonedDateTime::now().strftime("%F").to_string();
        if self.skip_day != now {
            self.skip_day = now;
            self.today.clear();
        }
    }
}
