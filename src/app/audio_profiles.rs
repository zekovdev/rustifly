use super::*;

impl App {
    pub(crate) fn audio_profile_id(&self) -> Option<String> {
        let selected = self.settings.audio_device.as_deref();
        // Windows can route the child through an application-specific device.
        // Do not guess its profile from the system or built-in player's output.
        #[cfg(all(windows, feature = "soloist-native-audio"))]
        if self.targets_own_soloist() {
            return self.tap.soloist_output.lock().ok()?.clone();
        }
        let devices = self.output_devices.get()?;
        devices
            .iter()
            .find(|d| selected.is_some_and(|s| d.id.as_str() == s || d.name == s))
            .or_else(|| devices.iter().find(|d| d.is_default))
            .map(|d| d.id.to_string())
    }

    pub(crate) fn output_eq(&self) -> crate::eq::EqSettings {
        let mut settings = eq_settings(&self.settings);
        if !self.settings.corrections.is_empty() {
            settings.correction = self
                .audio_profile_id()
                .and_then(|id| self.settings.corrections.get(&id).copied())
                .map(|p| p.clean());
        }
        settings.clamped()
    }

    pub(crate) fn end_comparison(&mut self) {
        if self.comparing.take().is_some() {
            self.sync_audio_profile();
        }
    }

    pub(super) fn sync_audio_profile(&self) {
        self.eq.publish(self.output_eq());
    }

    /// Sends equalizer settings to the player and marks them for saving.
    pub(super) fn push_eq(&mut self) {
        self.comparing = None;
        self.sound_before_reset = None;
        self.sync_audio_profile();
        self.settings_dirty = true;
    }
}
