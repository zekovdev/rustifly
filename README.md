<div align="center">
  <a href="docs/assets/images/logo.svg"><picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/images/rustifly-dark.svg">
    <img src="docs/assets/images/rustifly-light.svg" width="290" alt="Rustifly">
  </picture></a>
</div>

<p align="center">
  <strong>A native Spotify player for Windows.</strong><br>
  Built in Rust, without a browser inside. Synced lyrics, lossless playback through Soloist and a serious equalizer.
</p>

<p align="center">
  <strong>Rustifly by zekovdev</strong><br>
  <a href="https://github.com/zekovdev/rustifly">https://github.com/zekovdev/rustifly</a><br>
  <sub>All forks are unofficial.</sub>
</p>

<p align="center">
  <a href="https://github.com/zekovdev/rustifly/releases/download/v3.2.0/rustifly-v3.2.0-x86_64-pc-windows-msvc.msi"><img src="docs/assets/images/windows.svg" width="175" alt="Download the Windows installer (13.73 MiB)"></a>
  <a href="https://github.com/zekovdev/rustifly/releases/download/v3.2.0/rustifly-v3.2.0-x86_64-pc-windows-msvc.zip"><img src="docs/assets/images/portable.svg" width="131" alt="Download the portable ZIP (16.20 MiB)"></a><br>
  <sub><a href="https://github.com/zekovdev/rustifly/releases/tag/v3.2.0">v3.2.0</a> &nbsp;·&nbsp; Windows x64 &nbsp;·&nbsp; Spotify Premium required</sub>
</p>

<p align="center">
  <a href="https://github.com/zekovdev/rustifly/actions/workflows/ci.yml"><img src="https://github.com/zekovdev/rustifly/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="https://github.com/zekovdev/rustifly/releases/latest"><img src="https://img.shields.io/github/v/release/zekovdev/rustifly?label=release&color=1ed760" alt="Latest release"></a>
  <a href="https://github.com/zekovdev/rustifly/releases"><img src="https://img.shields.io/github/downloads/zekovdev/rustifly/total?color=555" alt="Total downloads"></a>
</p>

<p align="center">
  <sub><a href="#start-listening">Setup</a> &nbsp;·&nbsp;
  <a href="#features">Features</a> &nbsp;·&nbsp;
  <a href="#windows-benchmarks">Benchmarks</a> &nbsp;·&nbsp;
  <a href="#roadmap">Roadmap</a> &nbsp;·&nbsp;
  <a href="#faq">FAQ</a> &nbsp;·&nbsp;
  <a href="#contributing">Contribute</a></sub>
</p>

<p align="center">
  <img src="docs/assets/images/tour.webp" width="900" alt="A tour of Rustifly: Home with covers and mixes, a filter dragged across the curve in Rustifly Tune, and synced lyrics in full screen.">
</p>

<p align="center">
  <sub>Recorded in the built-in demo with invented artists and covers. &nbsp;·&nbsp;
  <a href="CHANGELOG.md">What’s new</a> &nbsp;·&nbsp;
  <a href="https://github.com/zekovdev/rustifly/issues/new/choose">Report a bug</a></sub>
</p>

<h2 align="center"><a name="start-listening"></a>Start listening</h2>

You need Windows x64 and Spotify Premium. Spotify asks every listener to register the app once, which takes about two minutes and no code.

1. **Install.** Run the [installer](https://github.com/zekovdev/rustifly/releases/download/v3.2.0/rustifly-v3.2.0-x86_64-pc-windows-msvc.msi) (13.73 MiB), or extract the whole [portable ZIP](https://github.com/zekovdev/rustifly/releases/download/v3.2.0/rustifly-v3.2.0-x86_64-pc-windows-msvc.zip) (16.20 MiB) and open `rustifly.exe`.
2. **Register.** In the [Spotify dashboard](https://developer.spotify.com/dashboard), choose **Create app**, tick **Web API** and add this redirect URI:

   ```
   http://127.0.0.1:8989/login
   ```

3. **Sign in.** Copy the **Client ID** into Rustifly and approve access in your browser. Never paste the client secret anywhere.
4. **Play.** Choose **Set up Soloist** for lossless audio where available, or use the built-in player.

<details>
<summary><strong>Windows shows a warning, or you’re coming from 2.x</strong></summary>

The signing certificate is self-signed, so Windows may warn you. Compare the file with `checksums.txt` from the [release](https://github.com/zekovdev/rustifly/releases/tag/v3.2.0) first. [SECURITY.md](SECURITY.md#check-a-download) has the command. From 2.x, install 3.2.0 manually.

</details>

<p align="center">
  <sub><a href="docs/_guide/getting-started.md#sign-in">Sign in</a> &nbsp;·&nbsp;
  <a href="docs/_reference/soloist.md">Lossless</a> &nbsp;·&nbsp;
  <a href="docs/_guide/troubleshooting.md">Troubleshooting</a></sub>
</p>

<h2 align="center"><a name="features"></a>Features</h2>

<table>
  <tr>
    <td width="50%"><img src="docs/assets/images/tune.webp" alt="A filter dragged across the curve in Rustifly Tune"><br><strong>Rustifly Tune.</strong> Ten free filters on one curve.</td>
    <td width="50%"><img src="docs/assets/images/lyrics.webp" alt="Synced lyrics in full screen"><br><strong>Lyrics.</strong> Side panel, full screen or a second display.</td>
  </tr>
  <tr>
    <td><img src="docs/assets/images/home.webp" alt="Scrolling through Home"><br><strong>Home.</strong> Your picks, playlists and mixes.</td>
    <td><picture><source media="(prefers-color-scheme: light)" srcset="docs/assets/images/home-light.webp"><img src="docs/assets/images/looks.webp" alt="Rustifly in another look"></picture><br><strong>Looks.</strong> Light, dark and six looks.</td>
  </tr>
</table>

<details>
<summary><strong>All features</strong></summary>

| In Rustifly | What you can do |
|:--|:--|
| **Synced lyrics** | Follow the words as they’re sung when timing is available. Use the side panel, full screen or a second display. |
| **Rustifly DJ** | Click the cover above your playlists to start a discovery mix. Click the name to preview the tracks or try Gaming and Training. |
| **Artist pages** | Open **Radio** next to **Follow** or browse **This Is [Artist]** when Spotify features the playlist on the artist’s page. |
| **Equalizer** | Start with one of 22 ten-band presets. Fine-tune it with seven linked 31-band presets and six parametric presets. Choose one of six corrections per output or import your own measurements. |
| **Rustifly Tune** | Place ten free filters on one curve and adjust bass, voice and treble. Add virtual speakers for headphones, a wider stage for real ones or Smart Volume. Keep nine favourites. |
| **Audio Inspector** | Check the reported format and sample rate. With Soloist on Windows, you can also monitor buffering and underruns. |
| **Studio** | Revisit your listening year, find a past play and use **Other versions** to find alternate editions by artist and title. |
| **Library** | Pin albums, organize playlists in folders and drag tracks into place. Play local files from a folder you choose. |
| **Discovery** | Filter Home by music or podcasts, browse genres, search with the command palette and see what friends are playing. |
| **Playback** | Listen gaplessly, normalize volume, shuffle, repeat, start a song radio session or set a sleep timer. Hold `Shift` and scroll over the volume slider for one-point adjustments. |
| **Queue** | Reorder tracks, try Smart Queue on your local queue or save the current song and upcoming tracks as a private playlist. |
| **Devices** | Play on your PC or control other devices with Spotify Connect. Google Cast and Sonos are supported too. |
| **Desktop** | Switch themes, fonts and library layouts. Use media keys, the system tray, autostart and the command line. |

</details>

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

<h2 align="center"><a name="which-app"></a>Rustifly or the official app?</h2>

**Stay with Spotify’s app** if you use offline downloads, Jam, Spotify’s AI DJ, Smart Shuffle, Canvas or audiobooks, or if you have a free account. Rustifly has none of these.

**Try Rustifly** if you want a player that used 64.73 MiB of private working set where Spotify used 732.92 MiB ([3.0.1, one PC](#windows-benchmarks)), a parametric equalizer, lyrics on a second display and code you can read.

<h2 align="center"><a name="windows-benchmarks"></a>Windows benchmarks</h2>

<p align="center">
  Rustifly 3.0.1 · Spotifast 0.19.0 · Spotify 1.3.14.3042<br>
  <a href="#test-setup">Test setup and limits</a> · December 28, 2026
</p>

<p align="center">
  <img src="docs/assets/images/windows-players-ram.svg" width="820" alt="Median private working set during playback on one Windows 11 PC. Rustifly used 64.7 MiB, Spotifast 114.4 MiB and Spotify 732.9 MiB.">
</p>

On this PC, **Rustifly** showed controls and covers first (**384 ms**). **Spotifast** opened its first window first (**194 ms**) and used the least CPU and GPU during the 9.5-second foreground run. All three used the same track, account and output device.

The charts show **private working set**, the private pages resident in RAM. Rustifly 3.0.1 had the lowest median at 64.73 MiB. Its committed memory was 201.14 MiB. Windows can evict pages while their memory stays allocated. Hardware, settings and library size affect both figures.

**Since then.** 3.2.0 stopped redrawing for level meters that aren’t on screen. On Home with music, GPU use went from 1.009% to 0.082% and CPU use from 0.155% to 0.041% of the whole PC. That is one 12-second run each on the same PC, with development builds from just before and after the change. A new comparison with the other players is still to come.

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
| Playing · median private working set | 64.73 MiB | 114.35 MiB | 732.92 MiB |
| Playing · peak private working set | 64.75 MiB | 114.37 MiB | 743.57 MiB |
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

<a name="test-setup"></a>
<details>
<summary><strong>How the measurements were taken</strong></summary>

The table covers the versions shown above. Only the foreground private working set has a recorded peak here. Startup figures are medians, CPU and GPU cover a measurement interval, and minimized results list both runs. These are historical results. They cannot establish current memory use or long-term stability.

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
<summary><strong>Where are my settings and listening history stored?</strong></summary>

See [settings and files](docs/_reference/settings-and-files.md) for storage locations and the [privacy guide](docs/_reference/privacy.md) for how Rustifly handles your data. Keep credentials, logs and personal listening history out of issues and commits.

</details>

<h2 align="center"><a name="roadmap"></a>Roadmap</h2>

No dates, and plans can change.

- Measure 3.2 against Spotifast and Spotify with the same song.
- Use less CPU while scrolling and while lyrics are open.
- Design a way to browse local files inside Rustifly.

Finished work is in the [changelog](CHANGELOG.md). Ideas belong in an [issue](https://github.com/zekovdev/rustifly/issues/new/choose).

<h2 align="center"><a name="contributing"></a>Contributing</h2>

<p align="center">
  <sub><a href="https://github.com/zekovdev/rustifly/issues/new/choose">Open an issue</a> &nbsp;·&nbsp;
  <a href="https://github.com/zekovdev/rustifly/fork">Fork Rustifly</a> &nbsp;·&nbsp;
  <a href="docs/_reference/translating.md">Translate</a></sub>
</p>

1. Read the [contribution license](LICENSE), the [contribution guide](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md). Keep the credit, official link and unofficial fork notice at the top of your README.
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
