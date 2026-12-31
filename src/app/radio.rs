//! Radio pages: Spotify's station for a song, playlist, album, or artist.
//!
//! Spotify mixes a station afresh each time it is resolved, so the page
//! keeps the songs it was given and its Play button plays exactly those,
//! with the station as their context so the queue names the radio.

use super::*;

impl App {
    /// "`<Name>` Radio" for a seed whose name is known.
    pub fn radio_name(&self, seed: &str) -> Option<String> {
        if seed == crate::mix::SEED {
            return Some(crate::mix::NAME.to_string());
        }
        let id = util::uri_id(seed)?;
        let name = match util::uri_kind(seed)? {
            "track" => self.track_cache.get(id).map(|track| track.name.clone()),
            "playlist" => self
                .playlist_pages
                .get(id)
                .and_then(|page| page.playlist.get())
                .or_else(|| self.known_playlist(id))
                .map(|playlist| playlist.name.clone()),
            "album" => self
                .album_pages
                .get(id)
                .and_then(|page| page.album.get())
                .or_else(|| self.known_album(id))
                .map(|album| album.name.clone()),
            "artist" => self
                .artist_pages
                .get(id)
                .and_then(|page| page.artist.get())
                .or_else(|| self.known_artist(id))
                .map(|artist| artist.name.clone()),
            _ => None,
        }?;
        Some(
            // Translators: Keep {track} unchanged. It is the name of the song,
            // playlist, album, or artist the radio is based on, not translated.
            gettext(self.locale, "{track} Radio").replace("{track}", &name),
        )
    }

    /// The seed's artwork, for the radio page's cover.
    pub fn radio_images(&self, seed: &str) -> Vec<crate::api::models::Image> {
        let Some(id) = util::uri_id(seed) else {
            return Vec::new();
        };
        let images = match util::uri_kind(seed) {
            Some("track") => self
                .track_cache
                .get(id)
                .and_then(|track| track.album.as_ref())
                .map(|album| album.images.clone()),
            Some("playlist") => self
                .playlist_pages
                .get(id)
                .and_then(|page| page.playlist.get())
                .or_else(|| self.known_playlist(id))
                .map(|playlist| playlist.images.clone()),
            Some("album") => self
                .album_pages
                .get(id)
                .and_then(|page| page.album.get())
                .or_else(|| self.known_album(id))
                .map(|album| album.images.clone()),
            Some("artist") => self
                .artist_pages
                .get(id)
                .and_then(|page| page.artist.get())
                .or_else(|| self.known_artist(id))
                .map(|artist| artist.images.clone()),
            _ => None,
        };
        images.unwrap_or_default()
    }

    /// Opens the radio of a song shown in a list. The page takes its name
    /// and cover from the song cache, which holds only songs that played or
    /// came back from a radio, so a song from Liked Songs, a playlist or a
    /// search opened as an unnamed "Radio" with no cover (#644). The row
    /// already has the song's details, so cache them first. A cached entry
    /// is kept, but takes the row's album when it has no artwork of its own:
    /// an album's song list comes without the album.
    pub(crate) fn open_song_radio(&mut self, uri: &str, track: &Track) {
        if let Some(id) = util::uri_id(uri) {
            let cached = self
                .track_cache
                .entry(id.to_owned())
                .or_insert_with(|| track.clone());
            let has_art = |t: &Track| t.album.as_ref().is_some_and(|a| !a.images.is_empty());
            if !has_art(cached) && has_art(track) {
                cached.album = track.album.clone();
            }
            self.track_used.insert(id.to_owned(), Instant::now());
        }
        self.open(Page::Radio(uri.to_string()));
    }

    /// Asks for the seed's songs unless the page already has or awaits them.
    pub(super) fn load_radio(&mut self, seed: &str) {
        let name = self.radio_name(seed);
        let images = self.radio_images(seed);
        let page = self.radio_pages.entry(seed.to_string()).or_default();
        if name.is_some() {
            page.name = name;
        }
        if !images.is_empty() {
            page.images = images;
        }
        if !page.songs.needs_load() {
            return;
        }
        self.load_generation = self.load_generation.wrapping_add(1);
        page.generation = self.load_generation;
        page.songs = Loadable::Loading;
        self.ask_for_radio(seed, self.load_generation);
    }

    fn ask_for_radio(&mut self, seed: &str, generation: u64) {
        if seed != crate::mix::SEED {
            self.backend.send(Command::Radio {
                seed: seed.to_string(),
                generation,
            });
            return;
        }
        self.dj_progress = Default::default();
        let request = Box::new(crate::mix::request(self));
        // Stations come through playback on this computer. Without it the
        // DJ makes do with what is loaded.
        if matches!(
            self.local_playback,
            LocalPlayback::Unavailable | LocalPlayback::Failed(_)
        ) {
            let songs = crate::mix::local(&request);
            self.receive_radio(seed, generation, Ok(songs));
        } else {
            self.backend.send(Command::Dj {
                request,
                generation,
            });
        }
    }

    /// The station a set of the DJ plays as: its first song's, which carries
    /// on in the same vein once the set has ended.
    pub fn dj_station(&self) -> Option<String> {
        let songs = self.radio_pages.get(crate::mix::SEED)?.songs.get()?;
        util::station_uri(&songs.first()?.uri)
    }

    /// Whether the DJ's set is what plays.
    pub fn dj_playing_here(&self) -> bool {
        self.playing_context_uri()
            .is_some_and(|context| self.dj_stations.contains(&context))
    }

    /// Whether a set is being put together to play at once.
    pub fn dj_mixing(&self) -> bool {
        self.dj_wanted
    }

    /// Plays the set on the DJ's page if it has not been played, and a new
    /// one otherwise.
    pub(super) fn play_dj(&mut self) {
        if self.dj_wanted {
            return;
        }
        let unheard = self
            .dj_station()
            .is_some_and(|station| !self.dj_stations.contains(&station));
        if unheard {
            self.start_dj_set();
            return;
        }
        self.dj_direction = Default::default();
        self.dj_wanted = true;
        if let Some((generation, songs)) = self.take_prepared_set() {
            self.receive_radio(crate::mix::SEED, generation, Ok(songs));
            return;
        }
        if !self.refresh_radio(crate::mix::SEED) {
            self.load_radio(crate::mix::SEED);
        }
    }

    /// Keep the current set playable until its replacement is ready.
    pub(super) fn steer_dj(&mut self, direction: crate::mix::Direction) {
        let seed = crate::mix::SEED;
        if self.dj_wanted
            || !self
                .radio_pages
                .get(seed)
                .is_some_and(|p| !p.refreshing && p.songs.get().is_some())
        {
            return;
        }
        self.dj_direction = direction;
        self.dj_wanted = true;
        self.refresh_radio(seed);
    }

    fn start_dj_set(&mut self) {
        let Some(context_uri) = self.dj_station() else {
            return;
        };
        let uris = self.radio_pages[crate::mix::SEED]
            .songs
            .get()
            .into_iter()
            .flatten()
            .map(|track| track.uri.clone())
            .collect();
        self.actions.push(Action::PlayFromRow {
            context: RowContext::View {
                uris,
                context_uri,
                editable_playlist: None,
            },
            uri: String::new(),
            index: 0,
        });
    }

    /// Notes a set that starts, from its page or anywhere else, so its
    /// context is known by the DJ's name.
    pub(super) fn noting_dj_start(&mut self, started: RowContext) -> RowContext {
        if let RowContext::View { context_uri, .. } = &started
            && self.dj_station().as_ref() == Some(context_uri)
        {
            self.dj_progress = Default::default();
            if self.dj_stations.contains(context_uri) {
                return started;
            }
            // The set before may play on until this one begins.
            let over = self.dj_stations.len().saturating_sub(3);
            self.dj_stations.drain(..over);
            self.dj_stations.push(context_uri.clone());
        }
        started
    }

    /// Asks for a new mix while the page keeps showing its songs. False
    /// when there are no songs to keep, so the page loads afresh.
    pub(super) fn refresh_radio(&mut self, seed: &str) -> bool {
        let Some(page) = self
            .radio_pages
            .get_mut(seed)
            .filter(|page| page.songs.get().is_some())
        else {
            return false;
        };
        if !page.refreshing {
            self.load_generation = self.load_generation.wrapping_add(1);
            page.generation = self.load_generation;
            page.refreshing = true;
            self.ask_for_radio(seed, self.load_generation);
        }
        true
    }

    pub(super) fn receive_radio(
        &mut self,
        seed: &str,
        generation: u64,
        result: Result<Vec<Track>, String>,
    ) {
        if seed == crate::mix::SEED && self.awaiting_continuation(generation) {
            self.receive_continuation(result);
            return;
        }
        let Some(page) = self
            .radio_pages
            .get_mut(seed)
            .filter(|page| page.generation == generation)
        else {
            return;
        };
        let refreshing = std::mem::take(&mut page.refreshing);
        let dj = seed == crate::mix::SEED;
        let play = dj && std::mem::take(&mut self.dj_wanted);
        // Keep a previous set on screen if every candidate was filtered out.
        let result = match result {
            Ok(songs) if dj && songs.is_empty() => {
                Err(gettext(self.locale, "No playable songs in this view").into_owned())
            }
            Err(error) if dj => {
                let songs = crate::mix::local(&crate::mix::request(self));
                if songs.is_empty() {
                    Err(error)
                } else {
                    Ok(songs)
                }
            }
            result => result,
        };
        let Some(page) = self.radio_pages.get_mut(seed) else {
            return;
        };
        match result {
            Ok(songs) => {
                let uris = songs.iter().map(|track| track.uri.clone()).collect();
                for track in &songs {
                    if let Some(id) = &track.id {
                        self.track_cache
                            .entry(id.clone())
                            .or_insert_with(|| track.clone());
                    }
                }
                page.songs = Loadable::Loaded(songs);
                // The table's cached rows follow the new songs.
                self.load_generation = self.load_generation.wrapping_add(1);
                page.generation = self.load_generation;
                self.request_contains(uris);
                if dj {
                    let songs = self.radio_pages[seed].songs.get();
                    crate::mix::remember(&mut self.dj_heard, songs.map_or(&[][..], Vec::as_slice));
                    if let Some(tracks) = songs {
                        crate::mix::remember_recordings(&mut self.dj_recordings, tracks);
                    }
                    if let Some(tracks) = songs {
                        self.studio.archive(tracks);
                    }
                    self.session_dirty = true;
                    if play {
                        self.start_dj_set();
                    }
                }
            }
            // A failed refresh keeps the mix on screen and says why.
            Err(error) if refreshing => self.toast(error),
            Err(error) => {
                page.songs = Loadable::Failed(error.clone());
                if play {
                    self.toast(error);
                }
            }
        }
    }

    /// Saves the radio's songs, as shown, to a new playlist named after it.
    pub(super) fn save_radio(&mut self, seed: &str) {
        let Some(songs) = self.radio_pages.get(seed).and_then(|page| page.songs.get()) else {
            return;
        };
        let add_uris: Vec<String> = songs.iter().map(|track| track.uri.clone()).collect();
        if add_uris.is_empty() {
            return;
        }
        let name = self
            .radio_name(seed)
            .or_else(|| self.radio_pages.get(seed)?.name.clone())
            .unwrap_or_else(|| gettext(self.locale, "Radio").into_owned());
        self.actions.push(Action::CreatePlaylist {
            name,
            public: false,
            add_uris,
        });
    }
}
