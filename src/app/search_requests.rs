use super::*;

impl App {
    pub(super) fn run_search(&mut self, query: String) {
        if !query.is_empty()
            && query == self.search.committed
            && !self.search.results.needs_load()
            && self.search.error.is_none()
        {
            return;
        }
        self.search.serial += 1;
        self.search.committed = query.clone();
        self.search.committed_run = None;
        self.search.playlists = None;
        self.search.error = None;
        self.search.catalogue_pending = !query.is_empty();
        self.search.playlists_pending = false;
        self.search.more = None;
        // Results and their query change together. In particular, a failed
        // new query must never inherit the previous query's songs.
        self.search.results = if query.is_empty() {
            Loadable::NotLoaded
        } else {
            Loadable::Loading
        };
        // An empty query also cancels requests waiting on Spotify's quota.
        self.backend.api(ApiRequest::Search {
            query,
            serial: self.search.serial,
        });
    }

    /// A search the debounce started while the user may still be typing.
    pub(super) fn run_typed_search(&mut self, query: String) {
        let serial = self.search.serial;
        self.run_search(query);
        if self.search.serial != serial {
            self.search.committed_run = Some((self.search.edit_run, true));
        }
    }

    /// Searches for what the field holds, ending its run of typing.
    pub(super) fn submit_typed_search(&mut self, query: String) {
        let run = self.search.edit_run;
        self.search.edit_run += 1;
        let serial = self.search.serial;
        self.run_search(query);
        if self.search.serial != serial
            || self.search.catalogue_pending
            || self.search.playlists_pending
        {
            self.search.committed_run = Some((run, false));
        }
    }

    /// Records a query that found results. While typing, a pause commits
    /// each prefix in turn, so a query that extends or shortens the one the
    /// same run recorded takes its place instead of adding another. Only an
    /// entry the run itself added is replaced.
    pub(super) fn remember_search(&mut self, query: &str) {
        let query = query.trim();
        if let Some((run, typing)) = self.search.committed_run
            && self.search.typed_entry != Some((run, query.to_string()))
        {
            if let Some((entry_run, entry)) = self.search.typed_entry.take()
                && entry_run == run
                && (query.starts_with(entry.as_str()) || entry.starts_with(query))
                && self.settings.search_history.first() == Some(&entry)
            {
                self.settings.search_history.remove(0);
            }
            let added = !self
                .settings
                .search_history
                .iter()
                .any(|entry| entry == query);
            self.search.typed_entry = (typing && added).then(|| (run, query.to_string()));
        }
        self.settings.remember_search(query);
        self.settings_dirty = true;
    }

    pub(super) fn show_search_playlists(&mut self) {
        let Some((serial, page)) = self.search.playlists.as_ref() else {
            return;
        };
        if *serial != self.search.serial {
            return;
        }
        if self.search.results_serial != *serial || self.search.results.get().is_none() {
            self.search.results = Loadable::Loaded(Default::default());
            self.search.results_serial = *serial;
        }
        if let Some(results) = self.search.results.get_mut() {
            std::sync::Arc::make_mut(results).playlists = Some(page.clone());
        }
    }

    pub(super) fn search_failed(&mut self, part: &str, error: impl std::fmt::Display) {
        let message = format!("{part}: {error}");
        self.search.error = Some(match self.search.error.take() {
            Some(previous) => format!("{previous}\n{message}"),
            None => message,
        });
        if self.search.results_serial != self.search.serial
            && !self.search.catalogue_pending
            && !self.search.playlists_pending
        {
            self.search.results = Loadable::Failed(self.search.error.clone().unwrap());
        }
    }

    /// Resolves user IDs that do not have a cached display name.
    pub fn request_user_names(&mut self, ids: Vec<String>) {
        let unknown: Vec<String> = ids
            .into_iter()
            .filter(|id| !self.user_names.contains_key(id))
            .collect();
        if unknown.is_empty() {
            return;
        }
        for id in &unknown {
            self.user_names.insert(id.clone(), None);
        }
        self.backend.send(Command::UserNames(unknown));
    }

    /// Asks again for the user names whose lookup failed, each after a wait
    /// that doubles from `USER_NAME_RETRY`, up to `USER_NAME_TRIES` asks in
    /// all. Until then the id stays shown, and scrolling in more rows by
    /// the same adder does not ask. Returns when the next ask is due.
    pub(super) fn retry_user_names_when_due(&mut self, now: Instant) -> Option<Instant> {
        if !self.local_ready || !self.network_reachable {
            return None;
        }
        let wait = |asked: u32| USER_NAME_RETRY * 2u32.pow(asked - 1);
        let (mut due, mut next) = (Vec::new(), None::<Instant>);
        for (id, (asked, failed_at)) in &mut self.user_name_failures {
            if *asked < USER_NAME_TRIES && now >= *failed_at + wait(*asked) {
                // Restarting the clock keeps the next tick from asking
                // again while this lookup is still out.
                (*asked, *failed_at) = (*asked + 1, now);
                due.push(id.clone());
            }
            if *asked < USER_NAME_TRIES {
                let at = *failed_at + wait(*asked);
                next = Some(next.map_or(at, |next| next.min(at)));
            }
        }
        if !due.is_empty() {
            self.backend.send(Command::UserNames(due));
        }
        next
    }
}
