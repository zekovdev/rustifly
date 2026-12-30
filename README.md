<div align="center">
  <a href="docs/assets/images/logo.svg"><picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/images/rustifly-dark.svg">
    <img src="docs/assets/images/rustifly-light.svg" width="290" alt="Rustifly">
  </picture></a>
</div>

<p align="center">
  <strong>A native Spotify player for Windows.</strong><br>
  Built in Rust with synced lyrics, lossless playback and a separate EQ for each device.
</p>

<p align="center">
  <strong>Rustifly by zekovdev</strong><br>
  <a href="https://github.com/zekovdev/rustifly">https://github.com/zekovdev/rustifly</a><br>
  <sub>All forks are unofficial.</sub>
</p>

<p align="center">
  <a href="https://github.com/zekovdev/rustifly/releases/download/v3.0.2/rustifly-v3.0.2-x86_64-pc-windows-msvc.msi"><img src="docs/assets/images/windows.svg" width="175" alt="Download the Windows installer (13.69 MiB)"></a>
  <a href="https://github.com/zekovdev/rustifly/releases/download/v3.0.2/rustifly-v3.0.2-x86_64-pc-windows-msvc.zip"><img src="docs/assets/images/portable.svg" width="131" alt="Download the portable ZIP (16.12 MiB)"></a><br>
  <sub><a href="https://github.com/zekovdev/rustifly/releases/tag/v3.0.2">v3.0.2</a> &nbsp;·&nbsp; Windows x64 &nbsp;·&nbsp; Spotify Premium required</sub>
</p>

<p align="center">
  <sub><a href="#start-listening">Setup</a> &nbsp;·&nbsp;
  <a href="#features">Features</a> &nbsp;·&nbsp;
  <a href="#windows-benchmarks">Benchmarks</a> &nbsp;·&nbsp;
  <a href="#faq">FAQ</a> &nbsp;·&nbsp;
  <a href="#contributing">Contribute</a></sub>
</p>

https://github.com/user-attachments/assets/5422c0aa-6116-4d95-9e45-aa7e5db878cc

<p align="center">
  <sub><a href="https://github.com/zekovdev/rustifly/releases/download/v3.0.1/Rustifly-demo.mp4">Demo MP4</a> &nbsp;·&nbsp;
  <a href="https://github.com/zekovdev/rustifly/releases/tag/v3.0.2">What’s new</a> &nbsp;·&nbsp;
  <a href="https://github.com/zekovdev/rustifly/issues/new/choose">Report a bug</a></sub>
</p>

<h2 align="center"><a name="start-listening"></a>Start listening</h2>

1. **Get Rustifly.** Run the [Windows installer](https://github.com/zekovdev/rustifly/releases/download/v3.0.2/rustifly-v3.0.2-x86_64-pc-windows-msvc.msi) (13.69 MiB) or extract the entire [portable ZIP](https://github.com/zekovdev/rustifly/releases/download/v3.0.2/rustifly-v3.0.2-x86_64-pc-windows-msvc.zip) (16.12 MiB) and open `rustifly.exe`. If you’re on 2.x, install 3.0.2 manually. Windows may show a warning because the signing certificate is self-signed.
2. **Connect Spotify.** With a Spotify Premium account, [create an app in the Spotify dashboard](https://developer.spotify.com/dashboard). Select **Web API** and add `http://127.0.0.1:8989/login` as the redirect URI.
3. **Sign in.** Paste only the **Client ID** into Rustifly. Keep the client secret private. Finish signing in through your browser, then use the built-in player or choose **Set up Soloist** for lossless audio where available.

<p align="center">
  <sub><a href="docs/_guide/getting-started.md#sign-in">Sign in</a> &nbsp;·&nbsp;
  <a href="docs/_reference/soloist.md">Lossless</a> &nbsp;·&nbsp;
  <a href="docs/_guide/troubleshooting.md">Troubleshooting</a></sub>
</p>

<h2 align="center"><a name="features"></a>Features</h2>

| In Rustifly | What you can do |
|:--|:--|
| **Synced lyrics** | Follow the words as they’re sung when timing is available. Use the side panel, full screen or a second display. |
| **Rustifly DJ** | Click the cover above your playlists to start a discovery mix. Click the name to preview the tracks or try Gaming and Training. |
| **Equalizer** | Drag a ten-band curve over the live spectrum. Try 21 presets, adjust balance or switch to mono. Save profiles per device with automatic headroom. |
| **Audio Inspector** | Check the reported format and sample rate. With Soloist on Windows, you can also monitor buffering and underruns. |
| **Studio** | Revisit your listening year, find a past play and use **Other versions** to find alternate editions by artist and title. |
| **Library** | Pin albums, organize playlists in folders and drag tracks into place. Play local files from a folder you choose. |
| **Discovery** | Filter Home by music or podcasts, browse genres, search with the command palette and see what friends are playing. |
| **Playback** | Listen gaplessly, normalize volume, shuffle, repeat, start a song radio session or set a sleep timer. Hold `Shift` and scroll over the volume slider for one-point adjustments. |
| **Queue** | Reorder tracks, try Smart Queue on your local queue or save the current song and upcoming tracks as a private playlist. |
| **Devices** | Play on your PC or control other devices with Spotify Connect. Google Cast and Sonos are supported too. |
| **Desktop** | Switch themes, fonts and library layouts. Use media keys, the system tray, autostart and the command line. |

<details>
<summary><strong>Try a second set of lyrics</strong></summary>

Paste a timed LRC file into Studio. If the original lyrics are already synced, you can paste plain text instead. Match each nonempty line with one line of your own. Rustifly checks the line count and reuses the timing locally.

</details>

<details>
<summary><strong>How the glass player responds to album art</strong></summary>

When the track changes, colors spread from the cover behind the player. The glass edge bends the light. The GPU draws the background at quarter size only when it moves. Once it settles, the playing window draws two frames a second.

The background stays still when playback pauses, the window is in the background or your system requests reduced motion. If the shader is unavailable, Rustifly uses a solid color.

</details>

<p align="center">
  <sub><a href="docs/_guide/using-rustifly.md">Player guide</a> &nbsp;·&nbsp;
  <a href="docs/_guide/using-rustifly.md#keyboard-shortcuts">Shortcuts</a> &nbsp;·&nbsp;
  <a href="docs/_reference/settings-and-files.md">Settings</a></sub>
</p>

<h2 align="center"><a name="windows-benchmarks"></a>Windows benchmarks</h2>

<p align="center">
  <img src="docs/assets/images/windows-players-ram.svg" width="820" alt="Median private RAM during playback on one Windows 11 PC. Rustifly used 64.7 MiB, Spotifast 114.4 MiB and Spotify 732.9 MiB.">
</p>

All three players used the same track, account and output device on one Windows 11 PC. **Rustifly** used the least private RAM during playback and showed controls and album covers first (**384 ms**). **Spotifast** opened its first window in **194 ms**, just ahead of Rustifly at **197 ms**, and used the least CPU and GPU during foreground playback. Results vary with hardware, settings and library size.

<details>
<summary><strong>Compare startup, disk space, RAM, CPU and GPU</strong></summary>

![Rustifly, Spotifast and Spotify on Windows 11. Shorter bars indicate lower values. The full measurements follow.](docs/assets/images/windows-players.svg)

| Windows 11 | Rustifly | Spotifast | Spotify |
|:--|--:|--:|--:|
| App version | 3.0.1 | 0.19.0 | 1.3.14.3042 |
| First window · 9 starts | 197 ms | 194 ms | 608 ms |
| Controls and covers · 3 starts | 384 ms | 2166 ms | 3100 ms |
| Main executable | 34.84 MiB | 40.27 MiB | 3.96 MiB |
| App with active decoder | 58.23 MiB | 62.53 MiB | 459.91 MiB |
| Playing · processes | 4 | 4 | 7 |
| Playing · private RAM | 64.73 MiB | 114.35 MiB | 732.92 MiB |
| Playing · peak private RAM | 64.75 MiB | 114.37 MiB | 743.57 MiB |
| Playing · working set incl. shared pages | 137.62 MiB | 233.56 MiB | 1149.07 MiB |
| Playing · committed memory | 201.14 MiB | 199.19 MiB | 999.03 MiB |
| Playing · CPU | 0.6168% | 0.3495% | 0.9558% |
| Playing · GPU | 0.5258% | 0.1843% | 0.9357% |
| Playing, minimized · private RAM (MiB) | 41.27 / 42.54 | 90.56 / 112.51 | 564.84 / 568.62 |
| Playing, minimized · CPU (%) | 0.2018 / 0.1367 | 0.1823 / 0.0586 | 4.9863 / 5.3062 |
| Playing, minimized · GPU (%) | 0.0000 / 0.0000 | 0.0000 / 0.0000 | 0.0000 / 0.0000 |
| Paused, minimized · private RAM (MiB) | 41.84 / 42.80 | 91.71 / 113.36 | 539.39 / 576.15 |
| Paused, minimized · CPU (%) | 0.0195 / 0.0195 | 0.0195 / 0.0000 | 4.6759 / 5.3255 |
| Paused, minimized · GPU (%) | 0.0000 / 0.0000 | 0.0000 / 0.0000 | 0.0000 / 0.0000 |

</details>

<details>
<summary><strong>How the measurements were taken</strong></summary>

**Test setup · December 28, 2026.** Ryzen 7 7800X3D, RTX 4070 Ti, Windows 11 Pro build 26300. Same account, track, output device and maximized desktop area. Rustifly and Spotifast reported FLAC at 44.1 kHz. Spotify displayed Lossless. Audio paths and home screens differed.

- **Launch.** Median of nine Windows shell starts per app with the processes closed and file caches enabled. The second timing is a separate median over three starts. It requires controls and at least three real covers in the first five slots across two consecutive frames. Each app showed a different row. I captured Spotify from the screen and the others from their windows. This measures visible content only.
- **Playback.** One shared 9.5-second foreground interval per player, with audio in all 20 samples. The last half-second included a spike in Spotify’s GPU time. There was no matching foreground pause interval.
- **Minimized.** Each pair shows two 15-second runs in order, with at least 5 and 22 seconds of startup time before playback. Spotify’s unusually high background CPU repeated on this PC. The cause is unknown. A zero means the counter recorded no change at this resolution.
- **Counters.** Median private working set across the entire process tree, including active decoders. CPU is process time divided by elapsed time and 16 logical processors. GPU uses the busiest engine. Disk totals include the active decoder once and exclude caches, personal data and obsolete updates. 1 MiB = 1,048,576 bytes.

</details>

<h2 align="center"><a name="faq"></a>FAQ</h2>

<details>
<summary><strong>Can I try Rustifly without Spotify Premium?</strong></summary>

Yes. The [developer demo](#development) uses sample data and needs no account. Streaming Spotify music requires Premium and your own Client ID.

</details>

<details>
<summary><strong>How do I check whether a track is lossless?</strong></summary>

Follow the [Soloist setup guide](docs/_reference/soloist.md), then open **Studio → Audio Inspector** while a track plays. Check the format the player reports. Availability depends on your account and the track.

</details>

<details>
<summary><strong>Which Spotify features are missing?</strong></summary>

Rustifly doesn’t support offline downloads, Spotify’s AI DJ, Jam, creating a Blend, Smart Shuffle, Canvas videos, audiobooks or free-account playback. Rustifly DJ is a separate discovery feature.

</details>

<details>
<summary><strong>Where are my settings and listening history stored?</strong></summary>

See [settings and files](docs/_reference/settings-and-files.md) for storage locations and the [privacy guide](docs/_reference/privacy.md) for how Rustifly handles your data. Keep credentials, logs and personal listening history out of issues and commits.

</details>

<h2 align="center"><a name="contributing"></a>Contributing</h2>

<p align="center">
  <sub><a href="https://github.com/zekovdev/rustifly/issues/new/choose">Open an issue</a> &nbsp;·&nbsp;
  <a href="https://github.com/zekovdev/rustifly/fork">Fork Rustifly</a> &nbsp;·&nbsp;
  <a href="docs/_reference/translating.md">Translate</a></sub>
</p>

1. Read the [contribution license](LICENSE) and [contribution guide](CONTRIBUTING.md). Keep the credit, official link and unofficial fork notice at the top of your README.
2. Make a branch in your fork and [test your changes](#development).
3. Open a [pull request](https://github.com/zekovdev/rustifly/compare) against `zekovdev/rustifly:main`. Only [zekovdev](https://github.com/zekovdev) approves changes to the official project.

<h3 align="center"><a name="development"></a>Development</h3>

Install [Rust](https://rustup.rs) and review the [build checks](CONTRIBUTING.md#checks). From your checkout, run the demo with sample data.

```sh
cargo run --locked --no-default-features --features demo -- --demo
```

For playback, run `cargo run --locked` and follow the [sign-in guide](docs/_guide/getting-started.md#sign-in).

<h2 align="center"><a name="license"></a>License</h2>

**Using the app.** You can install the official Windows release on your own devices for personal, non-commercial use.

**Working on the code.** The [Rustifly contribution license](LICENSE) lets you fork, modify, build and test the covered code to contribute to Rustifly. Reusing it for another project, rebranding it, selling it, publishing builds or running a personal edition requires separate permission. Earlier grants and [third-party rights](THIRD-PARTY-NOTICES.txt) remain in effect.

<details>
<summary><strong>Libraries, fonts and icons</strong></summary>

Rustifly uses [librespot](https://github.com/librespot-org/librespot), [egui](https://www.egui.rs), [fastframe](https://fastframe.dev), [Inter](https://rsms.me/inter/) (OFL) and [Lucide](https://lucide.dev) icons (ISC). See the [third-party notices](THIRD-PARTY-NOTICES.txt) for details.

</details>

Rustifly is an independent project with no affiliation to Spotify. Spotify is a trademark of Spotify AB.

---

Built by [zekovdev](https://github.com/zekovdev).
