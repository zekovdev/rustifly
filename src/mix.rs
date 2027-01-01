//! The Rustifly DJ: a set of songs the listener does not know yet, put
//! together afresh every time. Spotify's own DJ is a special context that
//! other players cannot start.
//!
//! A set begins at a random handful of songs and artists the listener likes
//! and resolves Spotify's radio for each. From those it goes on to the radios
//! of artists new to the listener, so it travels further than any one station
//! does. It then plays a few songs from one station before it moves on to the
//! next, with a familiar song now and then.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use librespot_core::Session;
use rand::seq::{IndexedRandom, SliceRandom};

use crate::api::models::Track;
use crate::app::App;
use crate::model::Loadable;

mod profile;
pub use profile::{Mood, Profile};

/// What the DJ's page goes by where other radios name their seed.
pub const SEED: &str = "rustifly:dj";
pub const NAME: &str = "Rustifly DJ";

/// The most songs one set holds.
const SET: usize = 60;
/// Own only a short list of familiar candidates while the stations load.
/// The full library still participates in ranking and discovery exclusions.
const FAMILIAR_POOL: usize = 4 * SET;
/// Songs in a row from one station.
const BLOCK: usize = 4;
/// Every how many songs one is familiar.
const FAMILIAR: usize = 12;
/// Songs between two by the same artist, and how many an artist gets.
const ARTIST_GAP: usize = 8;
const ARTIST_MOST: usize = 2;
/// The last plays that stay out of a set.
const JUST_HEARD: usize = 20;
/// Stations around what the listener likes, and further out.
const NEAR: usize = 6;
const FAR: usize = 5;
/// Songs remembered from earlier sets, so the next ones differ.
const REMEMBERED: usize = 300;
/// How long one round of stations may take.
const PATIENCE: Duration = Duration::from_secs(9);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Auto,
    Similar,
    Surprise,
    Switch,
}

/// What a set is made from.
#[derive(Clone, Debug, Default)]
pub struct Request {
    profile: Profile,
    mood_artists: HashSet<String>,
    direction: Direction,
    anchor: HashSet<String>,
    /// Songs and artists to start at.
    seeds: Vec<String>,
    /// Songs Spotify recommended already.
    picked: Vec<Track>,
    familiar: Vec<Track>,
    /// Songs that would be nothing new.
    known: HashSet<String>,
    known_titles: HashSet<(String, String)>,
    session_titles: HashSet<(String, String)>,
    /// Artists the listener plays already, by name.
    artists: HashSet<String>,
    explicit: bool,
}

/// Whether there is enough to start a set from.
pub fn ready(app: &App) -> bool {
    app.home
        .top_tracks_by_period
        .iter()
        .chain([&app.home.top_tracks, &app.home.recommendations])
        .filter_map(Loadable::get)
        .any(|tracks| !tracks.is_empty())
        || !app.library.liked.items.is_empty()
        || app
            .home
            .recently_played
            .get()
            .is_some_and(|plays| !plays.is_empty())
        || app
            .home
            .top_artists
            .get()
            .is_some_and(|artists| !artists.is_empty())
}

/// Stable by construction: two equal scores keep the exact order drawn
/// by shuffle. Count scores once for large libraries, even when the first
/// hundred songs happen to have the same artist.
fn ranked(
    mut tracks: Vec<&Track>,
    score: impl Fn(&&Track) -> std::cmp::Reverse<i16>,
) -> Vec<&Track> {
    if tracks.len() < 256 {
        tracks.sort_by_cached_key(score);
        return tracks;
    }
    let ranks: Vec<_> = tracks.iter().map(|t| score(t).0).collect();
    let (lo, hi) = ranks
        .iter()
        .fold((i16::MAX, i16::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    if lo == hi {
        return tracks;
    }
    let mut offsets = vec![0usize; usize::from(hi.abs_diff(lo)) + 1];
    for &rank in &ranks {
        offsets[usize::from(hi.abs_diff(rank))] += 1;
    }
    let mut head = 0;
    for slot in &mut offsets {
        let n = *slot;
        *slot = head;
        head += n;
    }
    let mut sorted = vec![tracks[0]; tracks.len()];
    for (track, rank) in tracks.into_iter().zip(ranks) {
        let at = &mut offsets[usize::from(hi.abs_diff(rank))];
        sorted[*at] = track;
        *at += 1;
    }
    sorted
}

#[test]
fn ranking_large_libraries_preserves_artist_ties_and_all_tracks() {
    let tracks: Vec<_> = (0..10000)
        .map(|i| Track {
            duration_ms: i,
            ..Default::default()
        })
        .collect();
    let score = |t: &&Track| std::cmp::Reverse((t.duration_ms % 43) as i16 - 20);
    let mut reference: Vec<_> = tracks.iter().collect();
    let result = ranked(reference.clone(), score);
    reference.sort_by_cached_key(score);
    assert!(
        result
            .iter()
            .zip(&reference)
            .all(|(a, b)| std::ptr::eq(*a, *b))
    );
    assert_eq!(result.len(), reference.len());
}

/// What the next set is made from, with new places to start each time.
pub fn request(app: &App) -> Request {
    let home = &app.home;
    let mut rng = rand::rng();
    let top: Vec<&Track> = home
        .top_tracks_by_period
        .iter()
        .chain([&home.top_tracks])
        .filter_map(Loadable::get)
        .flatten()
        .collect();
    let recent: Vec<&Track> = home
        .recently_played
        .get()
        .into_iter()
        .flatten()
        .map(|play| &play.track)
        .collect();
    let liked: Vec<&Track> = app
        .library
        .liked
        .items
        .iter()
        .map(|saved| &saved.track)
        .collect();
    let mut picked = home.recommendations.get().cloned().unwrap_or_default();
    // Keep discoveries available even if a fresh station cannot be reached.
    for (seed, page) in &app.radio_pages {
        if seed != SEED
            && let Some(songs) = page.songs.get()
        {
            picked.extend(songs.iter().cloned());
        }
    }
    let top_artists = home.top_artists.get().map_or(&[][..], Vec::as_slice);
    let mut profile = app.dj_profile.clone();
    profile.check_day();
    profile.skipped.extend(profile.banned.keys().cloned());
    let today = jiff::ZonedDateTime::now();
    let hour = today.hour() as u8;
    profile.select_period(hour);
    if profile.daypart && profile.mood == Mood::Auto && !profile.random {
        let weekend = matches!(today.strftime("%u").to_string().as_str(), "5" | "6" | "7");
        profile.mood = match hour {
            0..=6 => Mood::Chill,
            7..=15 if !weekend => Mood::Focus,
            18..=23 if weekend => Mood::Party,
            22..=23 => Mood::Chill,
            _ => Mood::Drive,
        };
    }
    let since = today
        .date()
        .checked_sub(jiff::Span::new().days(21))
        .unwrap_or(today.date())
        .to_string();
    let mood_artists: HashSet<_> = top_artists
        .iter()
        .filter(|a| a.genres.iter().any(|g| profile.mood.matches(g)))
        .map(|a| a.name.clone())
        .collect();
    let rank = |track: &&Track| {
        std::cmp::Reverse(profile.rank(
            track,
            track.artists.iter().any(|a| mood_artists.contains(&a.name)),
        ))
    };

    // Songs by different artists, so the stations differ too, with two of
    // the artists themselves among them.
    let played = || top.iter().chain(&recent).chain(&liked).copied();
    let mut starts: Vec<&Track> = played().collect();
    starts.shuffle(&mut rng);
    let mut suggestions: Vec<_> = picked.iter().collect();
    suggestions.shuffle(&mut rng);
    // Random mode assigns every song the same rank. Keep the shuffle
    // directly instead of allocating and sorting a key for every saved song.
    if !profile.random {
        suggestions = ranked(suggestions, rank);
        starts = ranked(starts, rank);
    }

    // Give recommendations their own starting slots even with thousands
    // of likes, then fill unused slots from whichever source has more.
    let mut used = HashSet::new();
    let mut seeds: Vec<String> = top_artists
        .choose_multiple(&mut rng, 2)
        .filter(|artist| used.insert(artist.name.clone()))
        .map(|artist| artist.uri.clone())
        .collect();
    seeds.extend(
        suggestions
            .iter()
            .copied()
            .take(2)
            .chain(starts.iter().copied())
            .chain(suggestions.iter().copied().skip(2))
            .filter(|track| available(track, app.settings.allow_explicit, &profile.skipped))
            .filter(|track| {
                track
                    .artists
                    .first()
                    .is_none_or(|artist| used.insert(artist.name.clone()))
            })
            .map(|track| track.uri.clone())
            .take(NEAR.saturating_sub(seeds.len())),
    );

    let just_heard: HashSet<&str> = recent
        .iter()
        .take(JUST_HEARD)
        .map(|track| track.uri.as_str())
        .chain(app.dj_heard.iter().map(String::as_str))
        .chain(profile.heard.iter().map(String::as_str))
        .chain(
            app.studio
                .songs
                .iter()
                .filter(|(_, s)| s.last >= since)
                .map(|(uri, _)| uri.as_str()),
        )
        .chain(
            app.plays
                .plays()
                .iter()
                .take(100)
                .map(|p| p.track.uri.as_str()),
        )
        .collect();
    let mut known: HashSet<_> = played()
        .map(|track| track.uri.clone())
        .chain(
            app.saved
                .iter()
                .filter(|(_, saved)| **saved)
                .map(|(uri, _)| uri.clone()),
        )
        .chain(just_heard.iter().map(|uri| uri.to_string()))
        .collect();
    let artists = played()
        .flat_map(|track| &track.artists)
        .map(|artist| artist.name.clone())
        .chain(top_artists.iter().map(|artist| artist.name.clone()))
        .collect();
    let direction =
        if (profile.random || profile.mood == Mood::Wild) && app.dj_direction == Direction::Auto {
            Direction::Surprise
        } else {
            app.dj_direction
        };
    let mut anchor = HashSet::new();
    let current = app
        .now_playing()
        .filter(|n| n.uri.starts_with("spotify:track:"));
    let last = app
        .radio_pages
        .get(SEED)
        .and_then(|p| p.songs.get())
        .map_or(&[][..], Vec::as_slice);
    let focus = current
        .as_ref()
        .map(|n| (&n.uri, &n.artists))
        .or_else(|| last.first().map(|t| (&t.uri, &t.artists)));
    if let Some((uri, artists)) = focus {
        known.insert(uri.clone());
        anchor.extend(artists.iter().map(|a| a.name.clone()));
        if direction == Direction::Similar {
            seeds.clear();
            seeds.push(uri.clone());
            seeds.extend(
                artists
                    .iter()
                    .filter_map(|a| a.uri.as_ref())
                    .filter(|uri| uri.starts_with("spotify:artist:"))
                    .take(NEAR - 1)
                    .cloned(),
            );
        }
    }
    if direction == Direction::Switch {
        anchor.extend(
            last.iter()
                .take(BLOCK)
                .flat_map(|t| t.artists.iter().map(|a| a.name.clone())),
        );
        seeds.retain(|uri| {
            !played()
                .chain(&picked)
                .any(|t| t.uri == *uri && t.artists.iter().any(|a| anchor.contains(&a.name)))
                && !top_artists
                    .iter()
                    .any(|a| a.uri == *uri && anchor.contains(&a.name))
        });
    }
    let familiar = if profile.discovery >= 100 || direction == Direction::Surprise {
        Vec::new()
    } else {
        // Reuse the shuffled ranking. Avoid filling a small shortlist
        // with repeats or one prolific artist, even in a very large library.
        let mut seen: HashSet<_> = recent.iter().map(|t| t.uri.as_str()).collect();
        if let Some((uri, _)) = focus {
            seen.insert(uri.as_str());
        }
        let mut per_artist = HashMap::new();
        starts
            .into_iter()
            .filter(|t| {
                if just_heard.contains(t.uri.as_str())
                    || profile.excludes(t)
                    || !available(t, app.settings.allow_explicit, &profile.skipped)
                    || !seen.insert(t.uri.as_str())
                {
                    return false;
                }
                let related = t.artists.iter().any(|a| anchor.contains(&a.name));
                if (direction == Direction::Similar && !related)
                    || (direction == Direction::Switch && related)
                {
                    return false;
                }
                if let Some(artist) = t.artists.first() {
                    let count = per_artist.entry(artist.name.as_str()).or_insert(0);
                    if *count >= ARTIST_MOST * 2 {
                        return false;
                    }
                    *count += 1;
                }
                true
            })
            .take(FAMILIAR_POOL)
            .cloned()
            .collect()
    };
    Request {
        profile,
        mood_artists,
        direction,
        anchor,
        seeds,
        picked,
        familiar,
        known,
        known_titles: played().chain(last.iter()).map(Mix::title).collect(),
        session_titles: app.dj_recordings.iter().cloned().collect(),
        artists,
        explicit: app.settings.allow_explicit,
    }
}

pub(crate) fn remember_recordings(seen: &mut Vec<(String, String)>, songs: &[Track]) {
    seen.extend(songs.iter().map(Mix::title));
    seen.drain(..seen.len().saturating_sub(REMEMBERED));
}

/// Keeps `songs` out of the sets to come.
pub fn remember(heard: &mut Vec<String>, songs: &[Track]) {
    heard.extend(songs.iter().map(|track| track.uri.clone()));
    let over = heard.len().saturating_sub(REMEMBERED);
    heard.drain(..over);
}

/// A new set, in playing order.
pub async fn set(session: &Session, request: &Request) -> anyhow::Result<Vec<Track>> {
    use futures_util::stream::{FuturesUnordered, StreamExt};
    // Fan out from each successful station immediately. A slow or empty
    // response must never hold up the whole second wave.
    let mut pending = FuturesUnordered::new();
    for (index, seed) in request.seeds.iter().enumerate() {
        pending.push(station(session, index, seed.clone(), false));
    }
    let mut stations = Vec::new();
    let mut distant = Vec::new();
    let mut artists = HashSet::new();
    let mut tried = false;
    while let Some((index, far, songs)) = pending.next().await {
        let Some(songs) = songs.filter(|s| !s.is_empty()) else {
            continue;
        };
        if far {
            distant.push(songs);
        } else {
            if artists.len() < FAR
                && let Some(seed) = onward(&songs, request, &mut artists)
            {
                pending.push(station(session, index, seed, true));
            }
            stations.push((index, songs));
        }
        // Only release a complete, diverse set. Keep the primary station
        // first for "similar"; never fast-path a thin library.
        if !tried
            && !pending.is_empty()
            && stations.len() >= 4
            && distant.len() >= 3
            && stations.iter().any(|(i, _)| *i == 0)
        {
            tried = true;
            stations.sort_by_key(|(i, _)| *i);
            let near = stations.iter().map(|(_, s)| s.clone()).collect();
            let ready = join_stations(near, distant.clone(), request);
            if ready.len() == SET {
                return Ok(ready);
            }
        }
    }
    anyhow::ensure!(!stations.is_empty(), "Spotify has no stations for the DJ");
    stations.sort_by_key(|(i, _)| *i);
    Ok(join_stations(
        stations.into_iter().map(|(_, s)| s).collect(),
        distant,
        request,
    ))
}

fn join_stations(
    mut stations: Vec<Vec<Track>>,
    mut distant: Vec<Vec<Track>>,
    request: &Request,
) -> Vec<Track> {
    if request.direction == Direction::Surprise && !distant.is_empty() {
        distant.shuffle(&mut rand::rng());
        distant.append(&mut stations);
        stations = distant;
    } else {
        stations.append(&mut distant);
    }
    log::info!("the DJ mixes {} stations", stations.len());
    weave(stations, request)
}

/// A set from what is loaded already, for when no station can be reached.
pub fn local(request: &Request) -> Vec<Track> {
    weave(Vec::new(), request)
}

async fn station(
    session: &Session,
    index: usize,
    seed: String,
    far: bool,
) -> (usize, bool, Option<Vec<Track>>) {
    let songs = async {
        let uri = crate::util::station_uri(&seed)?;
        tokio::time::timeout(PATIENCE, crate::session_reads::station(session, &uri))
            .await
            .ok()?
            .ok()
    }
    .await;
    (index, far, songs)
}

fn onward(songs: &[Track], request: &Request, used: &mut HashSet<String>) -> Option<String> {
    use rand::seq::IteratorRandom;
    let track = songs
        .iter()
        .filter(|track| {
            track
                .artists
                .first()
                .is_some_and(|a| !used.contains(&a.name))
                && !by_known_artist(track, request)
                && request.discovery(track)
        })
        .choose(&mut rand::rng())?;
    used.insert(track.artists[0].name.clone());
    Some(track.uri.clone())
}

#[cfg(test)]
fn further(stations: &[Vec<Track>], request: &Request) -> Vec<String> {
    let mut used = HashSet::new();
    stations
        .iter()
        .filter_map(|songs| onward(songs, request, &mut used))
        .take(FAR)
        .collect()
}

pub(crate) fn available(track: &Track, explicit: bool, skipped: &[String]) -> bool {
    track.uri.starts_with("spotify:track:")
        && !track.is_local
        && track.is_playable != Some(false)
        && (explicit || !track.explicit)
        && !skipped.contains(&track.uri)
}

impl Request {
    fn rank(&self, track: &Track) -> std::cmp::Reverse<i16> {
        std::cmp::Reverse(
            self.profile.rank(
                track,
                track
                    .artists
                    .iter()
                    .any(|a| self.mood_artists.contains(&a.name)),
            ),
        )
    }

    fn playable(&self, track: &Track) -> bool {
        available(track, self.explicit, &self.profile.skipped)
            && !self.profile.excludes(track)
            && (self.session_titles.is_empty() || !self.session_titles.contains(&Mix::title(track)))
            && (self.direction != Direction::Switch || !self.related(track))
    }

    fn related(&self, track: &Track) -> bool {
        track.artists.iter().any(|a| self.anchor.contains(&a.name))
    }

    fn discovery(&self, track: &Track) -> bool {
        self.playable(track)
            && !self.known.contains(&track.uri)
            && !self.known_titles.contains(&Mix::title(track))
    }
}

fn by_known_artist(track: &Track, request: &Request) -> bool {
    track
        .artists
        .iter()
        .any(|artist| request.artists.contains(&artist.name))
}

/// The set so far and what it rules out.
#[derive(Default)]
struct Mix {
    songs: Vec<Track>,
    uris: HashSet<String>,
    /// The same song is often out more than once, on a single and an album.
    titles: HashSet<(String, String)>,
    artists: HashMap<String, (usize, usize)>,
}

impl Mix {
    fn title(track: &Track) -> (String, String) {
        let (mut title, artist) = crate::studio::identity(track);
        for suffix in [
            " (deluxe",
            " - album version",
            " (radio version",
            " - radio version",
            " (explicit)",
            " (clean)",
            " - clean",
            " (feat.",
            " [feat.",
            " - 20",
            " - 19",
        ] {
            if let Some((base, tail)) = title.split_once(suffix) {
                if suffix.ends_with(['0', '9']) && !tail.contains("remaster") {
                    continue;
                }
                if !base.trim().is_empty() {
                    title = base.trim().to_owned();
                }
            }
        }
        (title, artist)
    }

    /// Keep artist spacing even when only one station answers.
    fn takes(&self, track: &Track) -> bool {
        if self.uris.contains(&track.uri) || self.titles.contains(&Self::title(track)) {
            return false;
        }
        let lately = &self.songs[self.songs.len().saturating_sub(ARTIST_GAP)..];
        track.artists.iter().all(|artist| {
            let name = artist.name.trim().to_lowercase();
            if let Some(&(count, last)) = self.artists.get(&name)
                && (count >= ARTIST_MOST || self.songs.len() - last <= ARTIST_GAP)
            {
                return false;
            }
            !artist.uri.as_deref().is_some_and(|uri| {
                !uri.is_empty()
                    && lately
                        .iter()
                        .flat_map(|song| &song.artists)
                        .any(|other| other.uri.as_deref() == Some(uri))
            })
        })
    }

    /// Moves the first song that may come next out of `pool`, one that is
    /// `preferred` before any other.
    fn draw(&mut self, pool: &mut Vec<Track>, preferred: impl Fn(&Track) -> bool) -> bool {
        let fits = |track: &Track| self.takes(track);
        let Some(at) = pool
            .iter()
            .position(|track| preferred(track) && fits(track))
            .or_else(|| pool.iter().position(fits))
        else {
            return false;
        };
        let track = pool.remove(at);
        self.uris.insert(track.uri.clone());
        self.titles.insert(Self::title(&track));
        for artist in &track.artists {
            let (count, last) = self
                .artists
                .entry(artist.name.trim().to_lowercase())
                .or_default();
            *count += 1;
            *last = self.songs.len();
        }
        self.songs.push(track);
        true
    }
}

fn style(t: &Track) -> Option<Mood> {
    [
        Mood::Chill,
        Mood::Drive,
        Mood::Focus,
        Mood::Party,
        Mood::Gaming,
        Mood::Training,
    ]
    .into_iter()
    .find(|m| m.matches(&t.name) || t.album.as_ref().is_some_and(|a| m.matches(&a.name)))
}

fn weave(stations: Vec<Vec<Track>>, request: &Request) -> Vec<Track> {
    let mut rng = rand::rng();
    let offline = stations.is_empty();
    let mut pools: Vec<Vec<Track>> = stations
        .into_iter()
        .chain([request.picked.clone()])
        .map(|songs| {
            let mut songs: Vec<Track> = songs
                .into_iter()
                .filter(|track| request.discovery(track))
                .collect();
            songs.shuffle(&mut rng);
            if !request.profile.random {
                songs.sort_by_cached_key(|track| {
                    let flow = request.profile.flow.signum();
                    let energy = if flow == 0 {
                        0
                    } else if Mood::Party.matches(&track.name)
                        || Mood::Drive.matches(&track.name)
                        || Mood::Training.matches(&track.name)
                    {
                        1
                    } else if Mood::Chill.matches(&track.name) || Mood::Focus.matches(&track.name) {
                        -1
                    } else {
                        0
                    };
                    (energy * flow, request.rank(track))
                });
            }
            songs
        })
        .collect();
    // Keep the requested station first. At a change of station prefer a
    // song shared by both radios as a bridge, where one exists.
    if matches!(request.direction, Direction::Similar | Direction::Surprise) {
        pools[1..].shuffle(&mut rng);
    } else {
        pools.shuffle(&mut rng);
    }
    let bridges: Vec<HashSet<String>> = (0..pools.len())
        .map(|i| {
            if pools.len() < 2 {
                return HashSet::new();
            }
            let next = &pools[(i + 1) % pools.len()];
            let keys: HashSet<_> = next.iter().map(|t| &t.uri).collect();
            pools[i]
                .iter()
                .filter(|t| keys.contains(&t.uri))
                .map(|t| t.uri.clone())
                .collect()
        })
        .collect();
    let mut familiar: Vec<Track> = request
        .familiar
        .iter()
        .filter(|track| request.playable(track))
        .cloned()
        .collect();

    familiar.sort_by_cached_key(|track| request.rank(track));
    // A short discovery set stays short. Only a completely offline fallback
    // with no recommendations at all draws solely from the library.
    let library_only = offline
        && request.profile.discovery < 100
        && request.direction != Direction::Surprise
        && pools.iter().all(Vec::is_empty);
    let mut mix = Mix::default();
    let (mut station, mut in_a_row) = (0, 0);
    while mix.songs.len() < SET {
        if (library_only
            || (request.direction != Direction::Surprise
                && request.profile.familiar_at(mix.songs.len())))
            && mix.draw(&mut familiar, |t| {
                request.direction != Direction::Similar || request.related(t)
            })
        {
            continue;
        }
        // The station playing goes on, or the next one with a song does.
        let count = pools.len();
        let next = (0..count)
            .map(|ahead| (station + ahead) % count)
            .find(|&at| {
                let bridge = at == station && in_a_row + 1 == BLOCK && !bridges[at].is_empty();
                // At a station boundary, prefer a related mood over a hard
                // jump when the stations have no song in common.
                let previous = (at != station
                    && !request.profile.random
                    && request.direction == Direction::Auto)
                    .then(|| mix.songs.last().and_then(style))
                    .flatten();
                mix.draw(&mut pools[at], |track| {
                    if request.profile.random {
                        return true;
                    }
                    if bridge {
                        return bridges[at].contains(&track.uri);
                    }
                    if request.direction == Direction::Similar {
                        return request.related(track);
                    }
                    if previous.is_some() {
                        return previous == style(track) && !by_known_artist(track, request);
                    }
                    !by_known_artist(track, request)
                })
            });
        if let Some(at) = next {
            in_a_row = if at == station { in_a_row + 1 } else { 1 };
            station = at;
            if in_a_row == BLOCK {
                station = (station + 1) % pools.len();
                in_a_row = 0;
            }
        } else {
            break;
        }
    }
    mix.songs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::ArtistRef;

    fn track(id: &str, artist: &str) -> Track {
        Track {
            uri: format!("spotify:track:{id}"),
            name: id.into(),
            artists: vec![ArtistRef {
                id: None,
                name: artist.into(),
                uri: None,
            }],
            ..Track::default()
        }
    }

    fn station(name: &str) -> Vec<Track> {
        (0..40)
            .map(|n| track(&format!("{name}{n}"), &format!("{name} artist {n}")))
            .collect()
    }

    fn request() -> Request {
        let familiar: Vec<Track> = (0..40)
            .map(|n| track(&format!("old{n}"), &format!("old artist {n}")))
            .collect();
        Request {
            known: familiar.iter().map(|track| track.uri.clone()).collect(),
            artists: (0..40).map(|n| format!("old artist {n}")).collect(),
            familiar,
            explicit: true,
            ..Request::default()
        }
    }

    #[test]
    fn session_exclusions_survive_editions_and_new_station_ids() {
        let mut totals = [0usize; 3];
        for seed in 0..100 {
            let mut r = request();
            let first = station(&format!("near{seed}"));
            let mut version = first[0].clone();
            version.name.push_str(" - Remaster");
            version.uri.push_str("-version");
            r.session_titles.insert(Mix::title(&first[0]));
            let set = weave(
                vec![vec![version], first, station(&format!("away{seed}"))],
                &r,
            );
            assert!(!set.is_empty());
            assert!(
                set.iter()
                    .all(|t| !r.session_titles.contains(&Mix::title(t)))
            );
            let unique: HashSet<_> = set.iter().map(Mix::title).collect();
            assert_eq!(unique.len(), set.len());
            totals[0] += set.len();
            totals[1] += set.iter().filter(|t| !r.known.contains(&t.uri)).count();
            totals[2] += set
                .iter()
                .map(|t| &t.artists[0].name)
                .collect::<HashSet<_>>()
                .len();
        }
        println!("100 sets: tracks, unfamiliar, artist slots {totals:?}");
    }

    #[test]
    fn matching_editions_keep_distinct_recordings_apart() {
        let mut a = track("one", "Singer");
        let mut b = track("two", "Singer");
        a.name = "Night".into();
        b.name = "Night - 2020 Remaster".into();
        assert_eq!(Mix::title(&a), Mix::title(&b));
        b.name = "Night - 2020 live".into();
        assert_ne!(Mix::title(&a), Mix::title(&b));
        b.name = "Night (Clean)".into();
        assert_eq!(Mix::title(&a), Mix::title(&b));
    }

    #[test]
    fn directions_shape_the_set_without_bypassing_artist_limits() {
        let mut r = request();
        r.anchor.insert("anchor".into());
        r.picked = station("new");
        r.picked.push(track("match", "anchor"));
        r.direction = Direction::Similar;
        assert_eq!(local(&r)[0].name, "match");
        r.direction = Direction::Switch;
        assert!(local(&r).iter().all(|t| !r.related(t)));
        r.direction = Direction::Surprise;
        let set = weave(vec![station("far"), station("near")], &r);
        assert!(set[0].name.starts_with("far"));
        assert!(set.iter().all(|t| !r.known.contains(&t.uri)));
    }

    #[test]
    fn tuning_keeps_skips_out_and_ranks_new_discoveries() {
        let mut r = request();
        let mut songs = station("fresh");
        let rare = &mut songs[1];
        rare.popularity = Some(7);
        let id = rare.uri.clone();
        r.profile.deep = true;
        r.profile.discovery = 100;
        r.profile.feedback(&songs[0].uri, &songs[0].artists, -2);
        let mix = weave(vec![songs.clone()], &r);
        assert_eq!(mix[0].uri, id);
        assert!(
            mix.iter()
                .all(|t| t.uri != songs[0].uri && !r.known.contains(&t.uri))
        );
        r.profile.feedback(&songs[0].uri, &songs[0].artists, 3);
        assert!(r.profile.skipped.is_empty());
        r.profile.discovery = 0;
        assert!(
            weave(vec![songs], &r)
                .iter()
                .take(10)
                .all(|t| r.known.contains(&t.uri))
        );
    }

    #[test]
    fn a_set_is_nearly_all_new_and_repeats_nothing() {
        let request = request();
        let mut near = station("a");
        near.extend(request.familiar.iter().cloned());
        let set = weave(vec![near, station("b"), station("c")], &request);
        assert_eq!(set.len(), SET);
        let unique: HashSet<_> = set.iter().map(|track| &track.uri).collect();
        assert_eq!(unique.len(), SET);
        let known = set
            .iter()
            .filter(|track| request.known.contains(&track.uri))
            .count();
        assert_eq!(known, SET / FAMILIAR);
    }

    #[test]
    fn a_few_songs_play_from_one_station_before_the_next() {
        let request = Request {
            explicit: true,
            ..Request::default()
        };
        let set = weave(vec![station("a"), station("b")], &request);
        for block in set.chunks(BLOCK) {
            assert!(
                block
                    .iter()
                    .all(|song| song.name[..1] == block[0].name[..1])
            );
        }
        assert_ne!(set[0].name[..1], set[BLOCK].name[..1]);
    }

    #[test]
    fn artist_spacing_handles_non_ascii_names_and_blank_identifiers() {
        let mut mix = Mix::default();
        let mut first = track("one", "Björk");
        first.artists[0].uri = Some(String::new());
        assert!(mix.draw(&mut vec![first], |_| true));
        assert!(!mix.takes(&track("two", " BJÖRK ")));
        let mut other = track("three", "Emilíana Torrini");
        other.artists[0].uri = Some(String::new());
        assert!(mix.takes(&other));
        for i in 0..ARTIST_GAP {
            assert!(mix.draw(
                &mut vec![track(&format!("song-{i}"), &format!("guest-{i}"))],
                |_| true
            ));
        }
        assert!(mix.takes(&track("four", "Björk")));
    }

    #[test]
    fn an_artist_neither_returns_soon_nor_fills_the_set() {
        let request = request();
        let mut one = station("a");
        one.extend((0..30).map(|n| track(&format!("same{n}"), "Same")));
        let set = weave(vec![one, station("b")], &request);
        let at: Vec<usize> = (0..set.len())
            .filter(|&index| set[index].artists[0].name == "Same")
            .collect();
        assert!(at.len() <= ARTIST_MOST);
        assert!(at.windows(2).all(|pair| pair[1] - pair[0] > ARTIST_GAP));
    }

    #[test]
    fn the_same_song_on_another_album_is_not_played_twice() {
        let request = Request {
            explicit: true,
            ..Request::default()
        };
        let mut again = track("other", "One");
        again.name = "Song".into();
        let mut song = track("song", "One");
        song.name = "song".into();
        assert_eq!(weave(vec![vec![song, again]], &request).len(), 1);
    }

    #[test]
    fn large_libraries_rank_every_song_but_copy_only_a_shortlist() {
        let root = std::env::temp_dir().join(format!("rustifly-dj-library-{}", std::process::id()));
        let mut app = App::new(
            &crate::backend::Waker::default(),
            crate::paths::AppDirs {
                config: root.join("config"),
                state: root.join("state"),
                cache: root.join("cache"),
            },
            crate::settings::Settings::default(),
            crate::app::AppOptions {
                media_controls: false,
                restore_sign_in: false,
                tray: false,
                autostart: false,
            },
        );
        app.backend.shutdown();
        for n in 0..50_000 {
            app.library
                .liked
                .items
                .push(crate::api::models::SavedTrack {
                    added_at: None,
                    track: track(&format!("song{n}"), &format!("artist{n}")),
                });
        }
        let request = super::request(&app);
        assert!(request.known.contains("spotify:track:song49999"));
        assert_eq!(request.familiar.len(), FAMILIAR_POOL);
        assert_eq!(local(&request).len(), SET);
        app.dj_direction = Direction::Surprise;
        assert!(super::request(&app).familiar.is_empty());
    }

    #[test]
    fn unavailable_songs_do_not_enter_either_side_of_a_mix() {
        let mut blocked = track("blocked", "One");
        blocked.is_playable = Some(false);
        let mut req = request();
        req.familiar = vec![blocked.clone()];
        req.picked = vec![blocked.clone()];
        assert!(local(&req).is_empty());
        let songs = weave(vec![vec![blocked, track("ok", "One")]], &req);
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].name, "ok");
    }

    #[test]
    fn explicit_and_local_songs_stay_out_when_they_should() {
        let mut explicit = track("x", "One");
        explicit.explicit = true;
        let mut file = track("y", "Two");
        file.uri = "spotify:local:song".into();
        let songs = vec![explicit, file, track("z", "Three")];
        let set = weave(vec![songs], &Request::default());
        assert_eq!(set.len(), 1);
        assert_eq!(set[0].name, "z");
    }

    #[test]
    fn a_short_station_is_not_padded_with_likes_or_reissues() {
        let mut request = request();
        request
            .known_titles
            .insert(Mix::title(&request.familiar[0]));
        let mut reissue = request.familiar[0].clone();
        reissue.uri = "spotify:track:reissue".into();
        let mut songs = vec![reissue, track("fresh", "New")];
        songs.extend((0..30).map(|n| track(&format!("other{n}"), "One artist")));
        let set = weave(vec![songs], &request);
        assert_eq!(set.len(), 2);
        assert!(set.iter().any(|song| song.name == "fresh"));
        assert!(set.iter().any(|song| song.artists[0].name == "One artist"));
    }

    #[test]
    fn the_second_round_uses_different_new_artists() {
        let mut request = request();
        let mut explicit = track("explicit", "Not allowed");
        explicit.explicit = true;
        request.explicit = false;
        let same = vec![track("a", "One"), track("b", "One"), explicit];
        let mut seeds = further(&[same.clone(), same, vec![track("c", "Two")]], &request);
        seeds.sort();
        assert_eq!(seeds.len(), 2);
        assert_eq!(seeds[1], "spotify:track:c");
    }

    #[test]
    fn cached_discoveries_come_before_the_library() {
        let mut request = request();
        request.picked = station("new");
        let first = local(&request);
        assert_eq!(first.len(), 43);
        assert_eq!(
            first
                .iter()
                .filter(|song| song.name.starts_with("old"))
                .count(),
            3
        );
    }

    #[test]
    fn without_a_station_a_set_plays_what_there_is() {
        let set = local(&request());
        assert_eq!(set.len(), 40);
    }

    #[test]
    fn only_the_latest_sets_are_remembered() {
        let mut heard = Vec::new();
        for name in ["a", "b", "c", "d", "e", "f", "g", "h", "i"] {
            remember(&mut heard, &station(name));
        }
        assert_eq!(heard.len(), REMEMBERED);
        assert_eq!(heard.last().unwrap(), "spotify:track:i39");
    }
}
