const IDENTIFIER_LENGTH: usize = 32;

pub struct Redaction {
    secrets: Vec<(String, &'static str)>,
}

impl Redaction {
    pub fn new(key: &str, account: &str) -> Self {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .and_then(|home| home.into_string().ok())
            .map(|home| home.trim_end_matches(['/', '\\']).to_owned());
        let mut secrets = vec![(key.to_owned(), "<key>"), (account.to_owned(), "<account>")];
        secrets.extend(home.map(|home| (home, "~")));
        secrets.retain(|(secret, _)| secret.len() > 1);
        Self { secrets }
    }

    #[cfg(test)]
    fn line(&self, line: &str) -> String {
        let mut out = String::new();
        self.append(line, &mut out);
        out
    }

    pub fn append(&self, line: &str, out: &mut String) {
        let mut text = std::borrow::Cow::Borrowed(line);
        for (secret, label) in &self.secrets {
            if text.contains(secret.as_str()) {
                text = text.replace(secret.as_str(), label).into();
            }
        }
        if text.contains('?') && text.contains("://") {
            text = queries(&text).into();
        }
        identifiers(&text, out);
    }
}

fn queries(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(scheme) = rest.find("://") {
        let end = rest[scheme..]
            .find(char::is_whitespace)
            .map_or(rest.len(), |offset| scheme + offset);
        let url = &rest[..end];
        match url[scheme..].find('?') {
            Some(query) => {
                out.push_str(&url[..scheme + query]);
                out.push_str("?<query>");
            }
            None => out.push_str(url),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn identifiers(text: &str, out: &mut String) {
    // Runs contain only ASCII, so both boundaries are UTF-8 boundaries.
    let mut start = 0;
    let mut copied = 0;
    for (end, byte) in text.bytes().chain([0]).enumerate() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-') {
            continue;
        }
        if end - start >= IDENTIFIER_LENGTH {
            out.push_str(&text[copied..start]);
            out.push_str("<id>");
            copied = end;
        }
        start = end + 1;
    }
    out.push_str(&text[copied..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redaction() -> Redaction {
        Redaction {
            secrets: vec![
                ("secret-key".into(), "<key>"),
                ("31zz3bafwfzcoutttfs7rdg67ca4".into(), "<account>"),
                ("/home/listener".into(), "~"),
            ],
        }
    }

    #[test]
    fn appending_handles_unicode_and_final_runs() {
        let mut batch = "🎧 ".to_owned();
        redaction().append(
            &format!("Ä{}é{}", "a".repeat(32), "-".repeat(33)),
            &mut batch,
        );
        assert_eq!(batch, "🎧 Ä<id>é<id>");
    }

    #[test]
    fn the_account_and_its_session_are_named_by_label() {
        let redaction = redaction();
        assert_eq!(
            redaction.line(
                "Session restored from store, session: [session:31zz3bafwfzcoutttfs7rdg67ca4]"
            ),
            "Session restored from store, session: [session:<account>]"
        );
        assert_eq!(
            redaction.line("started with --api-key secret-key"),
            "started with --api-key <key>"
        );
    }

    #[test]
    fn paths_lose_the_home_folder_and_the_account_hash() {
        assert_eq!(
            redaction().line(
                "cache_path: /home/listener/.local/state/rustifly/soloist/accounts/f7f49c0c05e545f5e3f6df87701985c698004da4a554e79a38a4e0f968460bb1/cache"
            ),
            "cache_path: ~/.local/state/rustifly/soloist/accounts/<id>/cache"
        );
    }

    #[test]
    fn identifiers_and_queries_go_but_tracks_and_numbers_stay() {
        let redaction = redaction();
        assert_eq!(
            redaction.line("ready, device_name=Rustifly Soloist (768242fc) device_id=5bda7d0a-e14f-490f-a362-06502dd229f2"),
            "ready, device_name=Rustifly Soloist (768242fc) device_id=<id>"
        );
        assert_eq!(
            redaction.line(
                "GET https://spclient.wg.spotify.com/metadata?token=abc&market=from_token done"
            ),
            "GET https://spclient.wg.spotify.com/metadata?<query> done"
        );
        let kept = "playing spotify:track:2q0pew6PrdLSZI2TYcJBMd \"Palisades\" [1:00 / 3:09] bitrate: 1400000 bits/s";
        assert_eq!(redaction.line(kept), kept);
    }
}
