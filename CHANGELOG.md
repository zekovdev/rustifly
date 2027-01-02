# Changelog

The main changes in each public release. The full notes, downloads and
checksums are on the [releases page](https://github.com/zekovdev/rustifly/releases).

## [3.2.0] - 2027-01-02

### Added

- Rustifly Tune: ten free filters on one curve, bass, voice and treble,
  virtual speakers, Smart Volume and up to nine favourites.
- Seven linked presets for 31 bands, six for the parametric EQ and six
  corrections that can be saved per output.
- Pure asks Windows for a raw stream on devices that support one, when Soloist
  plays.

### Changed

- New Home, search page, player bar, settings pages and icon set.
- When a peak would clip, only the boosted bass gives way.

### Fixed

- The window no longer redraws for level meters that aren't on screen.
- EQ handles no longer overlap, and selecting a point keeps its exact gain.
- A second launch no longer starts a competing Windows media session.
- A late response can't override a newer device choice.
- Portable copies import their window settings before the window opens.

## [3.1.0] - 2027-01-01

### Added

- Sound studio with the ten-band EQ, presets, metering and a local blind
  listening test.
- Mood and discovery level in Rustifly DJ.
- Three Home layouts and personal mixes from local history.
- Radio and available "This Is" playlists on artist pages.
- Undo for queue moves and removals, and lyrics timing per track or device.

### Changed

- Idle memory is returned by releasing unused heap blocks instead of trimming
  the whole working set. Resident memory is higher, with fewer page faults.

## [3.0.2] - 2026-12-30

### Changed

- Synced lyrics use less CPU and GPU.
- Unused memory is returned while music plays.

### Fixed

- The glass background survives closing to the tray.
- Empty pages no longer end a search early.
- The device list stays visible when a refresh fails.
- Long lyrics, shortcuts and settings prompts fit small windows.

## [3.0.1] - 2026-12-28

### Added

- Synced lyrics on a second screen, and your own timed lyrics or a translation.
- EQ corrections saved for each output device.
- Audio Inspector.
- Gaming and Training in Rustifly DJ.

[3.2.0]: https://github.com/zekovdev/rustifly/releases/tag/v3.2.0
[3.1.0]: https://github.com/zekovdev/rustifly/releases/tag/v3.1.0
[3.0.2]: https://github.com/zekovdev/rustifly/releases/tag/v3.0.2
[3.0.1]: https://github.com/zekovdev/rustifly/releases/tag/v3.0.1
