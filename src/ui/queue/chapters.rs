//! Podcast chapter marks from the currently playing episode's own description.
use crate::api::models::PlayableItem;
use crate::app::App;

pub(super) fn description<'a>(app: &'a App, uri: &str) -> Option<&'a str> {
    let matching = |ep: &&crate::api::models::Episode| ep.uri == uri && !ep.description.is_empty();
    let live = app.remote.as_ref().and_then(|r| r.state.item.as_ref());
    let queued = app.queue.get().and_then(|q| q.currently_playing.as_ref());
    [live, queued]
        .into_iter()
        .flatten()
        .filter_map(|item| match item {
            PlayableItem::Episode(ep) => Some(ep),
            _ => None,
        })
        .find(matching)
        .or_else(|| {
            app.library
                .episodes
                .items
                .iter()
                .map(|saved| &saved.episode)
                .find(matching)
        })
        .or_else(|| {
            app.show_pages
                .values()
                .flat_map(|show| &show.episodes.items)
                .find(matching)
        })
        .map(|ep| ep.description.as_str())
}

fn mark(line: &str) -> Option<(u32, &str)> {
    let line = line.trim_start_matches([' ', '\t', '-', '•', '–']);
    let line = match line.as_bytes().first()? {
        b'[' => line[1..].split_once(']')?,
        b'(' => line[1..].split_once(')')?,
        _ => line.split_once(char::is_whitespace)?,
    };
    let label = line
        .1
        .trim_start_matches([' ', '\t', '-', '–', '—', '|', ':'])
        .trim_end();
    let (minutes, seconds) = line.0.rsplit_once(':')?;
    fn number(text: &str) -> Option<u32> {
        if !text.bytes().all(|n| n.is_ascii_digit()) {
            return None;
        }
        text.parse().ok()
    }
    fn pair(text: &str) -> Option<u32> {
        number(text).filter(|n| text.len() == 2 && *n < 60)
    }
    let minutes = match minutes.split_once(':') {
        Some((h, m)) => number(h)?.checked_mul(60)?.checked_add(pair(m)?)?,
        None => number(minutes)?,
    };
    let ms = minutes
        .checked_mul(60)?
        .checked_add(pair(seconds)?)?
        .checked_mul(1000)?;
    (!label.is_empty()).then_some((ms, label))
}

pub(super) fn parse(text: &str, duration: u32) -> Vec<(u32, &str)> {
    let mut result = Vec::new();
    for (time, title) in text.lines().filter_map(mark) {
        if time >= duration {
            continue;
        }
        if result.last().is_some_and(|&(last, _)| last >= time) {
            return Vec::new();
        }
        result.push((time, title));
    }
    if result.len() < 2 {
        result.clear();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_ordered_marks_within_the_episode_are_chapters() {
        let text =
            "Intro\n[00:00] Start\n• (08:55) – First topic\n1:02:03 | Second topic\n89:10 Outside";
        assert_eq!(
            parse(text, 4_000_000),
            [
                (0, "Start"),
                (535000, "First topic"),
                (3723000, "Second topic")
            ]
        );
        for bad in [
            "12:34 Event",
            "1:03 A\n0:55 B",
            "0:00 A\n0:00 B",
            "0:00 A\n1:59 B",
        ] {
            assert!(parse(bad, 119000).is_empty());
        }
        for bad in [
            "1:60 X",
            "1:2 X",
            "1:60:00 X",
            "- [00:01]  ",
            "99999999:00:00 X",
            "1:23:45:00 Y",
            "https://test:01 X",
        ] {
            assert_eq!(mark(bad), None);
        }
    }
}
