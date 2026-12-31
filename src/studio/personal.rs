use super::{Studio, recording};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Consecutive listens on one calendar day, scoped to the local account.
/// Older journal entries have no daily durations. Count their events only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Visit {
    uri: String,
    day: String,
    ms: u64,
    plays: u32,
    skips: u32,
}

#[derive(Default)]
struct Rank<'a> {
    uri: &'a str,
    ms: u64,
    plays: u64,
    skips: u64,
    days: BTreeSet<&'a str>,
}

impl Studio {
    pub(super) fn visit(&mut self, uri: &str, day: &str, elapsed: u32, played: bool, skip: bool) {
        if !self
            .listening
            .front()
            .is_some_and(|v| v.uri == uri && v.day == day)
        {
            self.listening.push_front(Visit {
                uri: uri.to_owned(),
                day: day.to_owned(),
                ms: 0,
                plays: 0,
                skips: 0,
            });
            self.listening.truncate(4096);
        }
        if let Some(v) = self.listening.front_mut() {
            v.ms = v.ms.saturating_add(elapsed.into());
            v.plays = v.plays.saturating_add(played.into());
            v.skips = v.skips.saturating_add(skip.into());
        }
    }

    pub(crate) fn mix_stamp(&self) -> (usize, usize, u64, u32, u32) {
        let v = self.listening.front();
        (
            self.songs.len(),
            self.listening.len(),
            v.map_or(0, |v| v.ms / 60000),
            v.map_or(0, |v| v.plays),
            v.map_or(0, |v| v.skips),
        )
    }

    pub(crate) fn personal_mix(&self, today: jiff::civil::Date, days: i32) -> Vec<String> {
        let Ok(start) = today.checked_sub(jiff::Span::new().days(days - 1)) else {
            return Vec::new();
        };
        let (start, end) = (start.to_string(), today.to_string());
        let mut rows: BTreeMap<(&str, &str), (u64, u64, u64)> = BTreeMap::new();
        for v in &self.listening {
            if v.day < start || v.day > end {
                continue;
            }
            let totals = rows.entry((&v.uri, &v.day)).or_default();
            totals.0 = totals.0.saturating_add(v.ms);
            totals.1 += u64::from(v.plays);
            totals.2 += u64::from(v.skips);
        }
        let mut history = BTreeMap::new();
        for (uri, stamp, skip) in &self.timeline {
            let Some(day) = stamp.get(..10) else { continue };
            if day < start.as_str() || day > end.as_str() {
                continue;
            }
            let counts = history.entry((uri.as_str(), day)).or_insert([0u64; 2]);
            counts[usize::from(*skip)] += 1;
        }
        for (k, [plays, skips]) in history {
            let row = rows.entry(k).or_default();
            row.1 = row.1.max(plays);
            row.2 = row.2.max(skips);
        }
        let mut titles = BTreeMap::new();
        for ((uri, day), (ms, plays, skips)) in rows {
            let Some(song) = self.songs.get(uri) else {
                continue;
            };
            if !uri.starts_with("spotify:track:") {
                continue;
            }
            let key = (song.artist.trim().to_lowercase(), recording(&song.title));
            let rank = titles.entry(key).or_insert_with(Rank::default);
            if plays > 0 {
                rank.days.insert(day);
                rank.uri = uri;
                rank.ms = rank.ms.saturating_add(ms);
            }
            rank.plays += plays;
            rank.skips += skips;
        }
        let mut best: Vec<_> = titles.into_iter().filter(|(_, r)| r.plays > 0).collect();
        best.sort_by_cached_key(|(_, r)| {
            std::cmp::Reverse(
                (u128::from(r.ms) + u128::from(r.plays) * 60_000 + r.days.len() as u128 * 120_000)
                    * 10
                    / (10 + u128::from(r.skips) * 4),
            )
        });
        let mut result = Vec::new();
        while result.len() < 30 {
            let mut artists = BTreeMap::new();
            let before = result.len();
            best.retain(|((artist, _), rank)| {
                let n = artists.entry(artist.clone()).or_insert(0);
                if *n == 2 || result.len() - before == 10 {
                    return true;
                }
                *n += 1;
                result.push(rank.uri.to_owned());
                false
            });
            if result.len() - before < 10 {
                break;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periods_duplicates_skips_and_accounts() {
        let mut s = Studio::default();
        for (id, title, artist, day) in [
            ("a", "One", "A", 30),
            ("b", "One - Remaster", "A", 29),
            ("c", "Two", "B", 30),
            ("d", "Three", "A", 15),
            ("e", "Four", "C", 30),
            ("f", "Five", "A", 30),
        ] {
            let uri = format!("spotify:track:{id}");
            s.songs.insert(
                uri.clone(),
                super::super::Song {
                    title: title.into(),
                    artist: artist.into(),
                    ..Default::default()
                },
            );
            s.visit(
                &uri,
                &format!("2026-12-{day}"),
                60000,
                id != "e",
                id == "c" || id == "e",
            );
        }
        let today = "2026-12-30".parse().unwrap();
        let short = s.personal_mix(today, 7);
        assert_eq!(
            short,
            ["spotify:track:b", "spotify:track:f", "spotify:track:c"]
        );
        assert_eq!(s.personal_mix(today, 30).len(), 3);
        assert!(Studio::default().personal_mix(today, 180).is_empty());
        assert!(
            s.personal_mix("2027-07-01".parse().unwrap(), 180)
                .is_empty()
        );
    }
}
