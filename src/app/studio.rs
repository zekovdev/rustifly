use super::*;
use crate::studio::{Command as Edit, DeviceEq};

impl App {
    pub(super) fn note_skip(&mut self) {
        if let Some(n) = self.now_playing()
            && !n.loading
            && n.position_ms < 30_000
        {
            self.studio.log(&n, 0, false, true);
            self.session_dirty = true;
        }
    }

    pub(super) fn tick_studio(&mut self, ctx: &egui::Context) {
        self.studio_session.sleeping =
            self.studio.gaming && !ctx.input(|i| i.viewport().focused.unwrap_or(i.focused));
        let now = Instant::now();
        if self.studio_session.next.is_some_and(|t| t > now) {
            return;
        }
        self.tap.overlap.store(
            u32::from(self.studio.overlap.min(180)),
            std::sync::atomic::Ordering::Relaxed,
        );
        let looping = self
            .studio_session
            .loop_point
            .as_ref()
            .is_some_and(|(_, _, b)| b.is_some());
        let tick = Duration::from_millis(if looping { 35 } else { 600 });
        self.studio_session.next = Some(now + tick);
        #[cfg(all(windows, feature = "soloist-native-audio"))]
        if !self.settings.corrections.is_empty() {
            let id = self.audio_profile_id();
            if id != self.studio_session.profile_output {
                self.studio_session.profile_output = id;
                self.sync_audio_profile();
            }
        }
        if (self.studio.preferred.is_some() || !self.settings.corrections.is_empty())
            && self.studio_session.poll.is_none_or(|t| t <= now)
        {
            self.actions.push(Action::ListOutputDevices);
            self.studio_session.poll = Some(now + Duration::from_secs(8));
        }
        let Some(n) = self.now_playing() else {
            self.studio_session.active = false;
            return;
        };
        let l = &mut self.studio_session;
        if l.loop_point
            .as_ref()
            .is_some_and(|(uri, _, _)| uri != &n.uri)
        {
            l.loop_point = None;
        }
        if n.loading {
            if let Some((uri, started)) = &l.loading
                && uri == &n.uri
            {
                if now.duration_since(*started) > Duration::from_secs(18) {
                    l.loading = None;
                    l.active = false;
                    self.refresh_devices();
                    self.refresh_queue(true);
                    return;
                }
            } else {
                l.loading = Some((n.uri.clone(), now));
            }
        } else {
            l.loading = None;
        }
        if l.uri != n.uri
            || (l.position > n.duration_ms.saturating_sub(2000)
                && n.position_ms < 1500
                && l.position > 2000)
        {
            l.active = false;
            l.counted = false;
            l.listened = 0;
            l.uri.clone_from(&n.uri);
        }
        let ms = l
            .last
            .replace(now)
            .map_or(0, |t| now.duration_since(t).as_millis().min(5000) as u32);
        let forward = n.position_ms.saturating_sub(l.position);
        if l.active && !n.loading && forward > 0 && forward <= ms + 500 && !self.studio.private {
            let time = forward.min(ms);
            l.listened = l.listened.saturating_add(time);
            let played = !l.counted
                && Duration::from_millis(u64::from(l.listened))
                    >= crate::history::counts_after(n.duration_ms);
            l.counted |= played;
            self.studio.log(&n, time, played, false);
            self.session_dirty |= played;
            if played {
                l.plays_revision = l.plays_revision.wrapping_add(1);
            }
        }
        l.position = n.position_ms;
        l.active = n.playing && !n.loading;
        if l.active
            && n.can_control
            && let Some((_, a, Some(b))) = l.loop_point
        {
            ctx.request_repaint_after(tick);
            if n.position_ms.saturating_add(20) >= b && l.loop_wait.is_none_or(|t| now >= t) {
                l.loop_wait = Some(now + Duration::from_millis(450));
                self.seek(a);
            }
        }
    }

    pub(super) fn choose_device(&mut self, devices: &[fastframe_audio::DeviceInfo]) {
        let Some(id) = &self.studio.preferred else {
            return;
        };
        let present = devices.iter().any(|d| d.id.to_string() == *id);
        let current = self.settings.audio_device.as_ref() == Some(id);
        if present && !current && !self.studio_session.switched {
            self.actions.push(Action::SetAudioDevice(Some(id.clone())));
        } else if !present && current && !devices.is_empty() {
            self.actions.push(Action::SetAudioDevice(None));
        }
        self.studio_session.switched = present;
    }

    pub(super) fn load_device_eq(&mut self) {
        if let Some(eq) = self
            .studio
            .eq
            .get(self.settings.audio_device.as_deref().unwrap_or_default())
        {
            let s = &mut self.settings;
            if let Some(engine) = eq.engine {
                s.audio_engine = engine.clean();
            }
            s.eq_on = eq.on;
            s.eq_bands_db = eq.bands;
            s.eq_preamp_db = eq.preamp;
            s.mono = eq.mono;
            s.eq_headroom = eq.headroom;
            s.balance = eq.balance;
            self.push_eq();
        }
    }

    pub(super) fn studio_action(&mut self, cmd: Edit) {
        match cmd {
            Edit::SmartQueue => self.smart_queue(),
            Edit::Loop(None) => self.studio_session.loop_point = None,
            Edit::Loop(Some(pos)) => {
                if let Some(n) = self.now_playing()
                    && n.can_control
                {
                    let pos = pos.min(n.duration_ms);
                    let l = &mut self.studio_session;
                    l.loop_wait = None;
                    l.next = None;
                    if let Some((uri, a, b)) = &mut l.loop_point
                        && *uri == n.uri
                        && b.is_none()
                        && pos >= a.saturating_add(500)
                    {
                        *b = Some(pos);
                    } else {
                        l.loop_point = Some((n.uri, pos, None));
                    }
                }
            }
            Edit::Prefer(id) => {
                self.studio.preferred = id;
                self.studio_session.switched = false;
                self.studio_session.poll = None;
            }
            Edit::BindDevice(save) => {
                let s = &self.settings;
                let id = s.audio_device.clone().unwrap_or_default();
                if save {
                    self.studio.eq.insert(
                        id,
                        DeviceEq {
                            engine: Some(s.audio_engine),
                            on: s.eq_on,
                            bands: s.eq_bands_db,
                            preamp: s.eq_preamp_db,
                            balance: s.balance,
                            mono: s.mono,
                            headroom: s.eq_headroom,
                        },
                    );
                } else {
                    self.studio.eq.remove(&id);
                }
            }
            Edit::Feedback(points) => {
                if let Some(n) = self.now_playing()
                    && n.uri.starts_with("spotify:track:")
                {
                    if points <= -5 {
                        self.dj_profile
                            .banned
                            .insert(n.uri.clone(), format!("{} · {}", n.title, n.subtitle));
                    }
                    self.dj_profile
                        .feedback(&n.uri, &n.artists, points.clamp(-2, 3));
                }
            }
        }
        self.session_dirty = true;
    }
}
