---
seo:
  title: "What is Rustifly? A Native Spotify Client"
title: What is Rustifly?
description: What Rustifly offers, what you need to use it, and its current limits.
nav_order: 0
---

## Why Rustifly

Rustifly is a native Spotify client developed by [zekovdev](https://github.com/zekovdev).

Your Spotify playlists stay on your account.

**Playback needs Spotify Premium.** Free accounts can browse and search, but
cannot play music through Rustifly on this computer or another device.

## What it does

- **Plays music on this computer.** Rustifly appears as a Spotify Connect
  device. Select it from your phone or play music in the app. Playback has
  no added gaps between songs and supports up to 320 kbps. Optional settings
  keep songs at a similar loudness and reduce repeat downloads by keeping
  recently played audio.
- **Controls other devices.** Move playback to a speaker, a phone, or
  another computer from the device picker, and keep controlling it: play,
  pause, skip, seek, shuffle, repeat, volume. The picker expands upward to
  show several devices at once, fitting the window; longer lists scroll.
- **Library.** Browse playlists, Liked Songs, saved albums, followed artists,
  podcasts, and saved episodes. Create, edit, and reorder your playlists.
- **Search** across songs, artists, albums, playlists, podcasts, and
  episodes, with artist pages, discographies, and related artists. When Spotify
  provides an artist profile, select its name on a song, including the top
  result, to open that page.
- **Background playback.** Closing the window keeps the music playing from
  the system tray. Use your keyboard's media keys to play, pause, and skip.
- **Themes.** Choose light, dark, or your own colours. On Omarchy, Rustifly
  can follow your desktop theme automatically. Pages can also take a colour
  from album art.

<a id="account-safety"></a>

## Is it safe for my Spotify account?

[Soloist](../_reference/soloist.md) is Spotify's official player for third-party apps, so
with Soloist you're listening the way Spotify provides for.

Rustifly never receives your Spotify password: you sign in on Spotify's own
website. It doesn't unlock Premium, remove ads, export songs, or bypass
Spotify's copy protection.

The built-in player uses
[librespot](https://github.com/librespot-org/librespot) and stays available.
We know of no confirmed bans from normal Premium listening with it, though
Spotify sometimes refuses it, which shows up as an
[audio key error](troubleshooting.md#audio-key).

## What it does not do

Rustifly has a limited scope:

- **Playing needs Spotify Premium**, both on this computer and when
  controlling another device. Free accounts can browse and search.
- Built-in playback setup asks for two Spotify approvals: one to access your library, another
  to play music on this computer. [How it connects](../_reference/how-it-connects.md)
  explains why.
- **The built-in player supports up to 320 kbps.** librespot cannot play
  Spotify Lossless. Since 0.15, Rustifly also offers the optional
  [Soloist player](../_reference/soloist.md), which uses Spotify's own implementation with
  lossless support, and shows the audio format Soloist reports.
  Rustifly's [private audio routes](../_reference/soloist.md#playback-and-current-limits)
  provide EQ and visualizers on Linux and Mac, and visualizers on Windows.
- No video podcasts or social features.
- Changes at Spotify can briefly interrupt features until an update.

Bug reports should include `rustifly.log`, `panic.log` after a crash, and
steps to reproduce the problem. See the
[issue form](https://github.com/zekovdev/rustifly/issues/new/choose).
Development builds after 0.8.0 also record the app version, operating system,
and graphics details in the log. If the window fails to open, the log can
help explain why, even when you started the app from your desktop.

## Prior art

Rustifly is written in Rust, with [egui](https://www.egui.rs) and
[fastframe](https://fastframe.dev) for its interface and
[librespot](https://github.com/librespot-org/librespot) for Spotify playback.
Rustifly is an independent project, not affiliated with or endorsed by
Spotify AB. Spotify is a trademark of Spotify AB.
