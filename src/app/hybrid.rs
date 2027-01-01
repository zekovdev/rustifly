//! Choose one local output. Connect discovery and the signed-in session
//! remain available to both. Never change the saved quality on a failure.
use super::{Action, App, Command, LocalPlayback, Playback, PlayerCommand, percent_to_volume};
use crate::soloist::Status;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Route {
    Soloist,
    Waiting(Instant),
    Transferring(Instant),
    Native,
}

impl App {
    pub(crate) fn hybrid_bitrate_active(&self) -> Option<u16> {
        self.hybrid_native().then_some(self.native_format.0)
    }

    pub(crate) fn hybrid_native(&self) -> bool {
        self.hybrid == Route::Native
    }

    pub(super) fn can_start_native(&self) -> bool {
        self.settings.hybrid_bitrate().is_some()
            && self.soloist_onboarding == crate::settings::SoloistOnboarding::Complete
            && !self.audio_key_banner
            && self
                .user
                .as_ref()
                .and_then(|u| u.product.as_deref())
                .is_none_or(|p| p == "premium")
    }

    pub(super) fn owns_current_session(&self) -> bool {
        self.targets_own_soloist()
            && self.remote_elsewhere().is_none_or(|remote| {
                remote.state.device.as_ref().and_then(|d| d.id.as_ref())
                    == self.soloist_device_id.as_ref()
            })
    }

    pub(super) fn prepare_native(&mut self, ctx: &egui::Context) -> bool {
        if !self.can_start_native() || !(self.local_ready || self.local_player_coming()) {
            return false;
        }
        let restart = self.native_format != self.settings.native_format();
        if restart {
            self.local_playback = LocalPlayback::Connecting;
            self.apply(Action::RestartEngine, ctx);
        }
        // A bitrate/normalisation change while already native uses the
        // engine's normal resume path, with its queue and pause state.
        if !self.hybrid_native() {
            self.hybrid = Route::Waiting(Instant::now());
        }
        true
    }

    pub(super) fn drive_hybrid(&mut self, ctx: &egui::Context) {
        let since = match self.hybrid {
            Route::Soloist => return,
            Route::Native => {
                if matches!(
                    self.local_playback,
                    LocalPlayback::Failed(_) | LocalPlayback::Unavailable
                ) || self.local.error.as_deref() == Some(crate::player::AUDIO_KEY_REFUSED)
                {
                    self.return_to_soloist();
                }
                return;
            }
            Route::Waiting(at) | Route::Transferring(at) => at,
        };
        if self.soloist_prefs_changed.is_some() {
            return;
        }
        let timeout = Duration::from_secs(8);
        if !self.can_start_native()
            || matches!(self.local_playback, LocalPlayback::Failed(_))
            || since.elapsed() >= timeout
        {
            if matches!(self.hybrid, Route::Transferring(_)) {
                self.local_transfer_sequence = None;
            }
            self.return_to_soloist();
            return;
        }
        ctx.request_repaint_after(timeout.saturating_sub(since.elapsed()));
        if !self.local_ready || !matches!(self.local_playback, LocalPlayback::Ready { .. }) {
            return;
        }
        if matches!(self.hybrid, Route::Transferring(_)) {
            // Loading alone doesn't prove that the new player can decode
            // this track. Keep the helper until we get a real confirmation.
            if self.local.error.is_some() {
                self.local_transfer_sequence = None;
                self.return_to_soloist();
                return;
            }
            if self.local.track.is_none()
                || !matches!(self.local.playback, Playback::Playing | Playback::Paused)
            {
                return;
            }
        } else if self.owns_current_session()
            && self.remote_elsewhere().is_some()
            && let Some(local) = self.local_device_id.clone()
        {
            if let Some(now) = self.now_playing() {
                self.backend
                    .player(PlayerCommand::Volume(percent_to_volume(now.volume_percent)));
            }
            self.hybrid = Route::Transferring(Instant::now());
            self.transfer(local);
            return;
        }
        self.hybrid = Route::Native;
        if self.settings.soloist_enabled {
            self.backend.send(Command::Soloist {
                enabled: false,
                key: None,
                prefs: self.soloist_prefs(),
            });
        }
        self.clear_soloist_target();
        self.soloist_select = false;
        self.soloist_resume = false;
        self.soloist_retry_at = None;
        self.soloist_bound_at = None;
        self.soloist_settled = true;
        self.soloist_status = Status::Off;
        self.soloist_streams.clear();
        self.soloist_audio = false;
        self.replay_queued_play();
        self.resolve_startup_play(matches!(self.target(), super::Target::Local));
    }
}
