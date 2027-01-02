# Contributing to Rustifly

Rustifly is a native Spotify client. Changes should improve the
desktop app without adding a browser or fallback audio services. Playback uses
Spotify Soloist through guided setup, with librespot as the built-in alternative.

## Send a change

1. Read the [Rustifly contribution license](LICENSE). Fork
   [zekovdev/rustifly](https://github.com/zekovdev/rustifly/fork) on GitHub.
2. Keep **Rustifly by zekovdev**, https://github.com/zekovdev/rustifly and
   the unofficial fork notice at the top of your README. Keep all licenses.
3. Create a branch for one change. Build and test it for Rustifly development.
   Keep builds local. Do not publish packages or use the code for another app.
4. Open a pull request to `zekovdev/rustifly` on `main`. Explain the problem,
   the change and how you tested it. Never attach credentials or raw logs.
5. Only [zekovdev](https://github.com/zekovdev) approves changes to the
   official project. New changes after approval need another review.

You keep the rights to your own work. Submitting it gives the project the
permissions described in [Contributions](LICENSE), including the right to
ship your work in official releases. Identify any third-party material.

## Before opening an issue

Search open and closed issues first. For a bug, use the bug form and give
the exact steps to reproduce it. Reports are public. Share only relevant,
redacted error lines. Remove account data, personal paths and sign-in details.

For a feature, explain the user problem. Discuss large changes in an issue
before writing code. Existing code does not guarantee that a feature fits the
project.

Some boundaries come from Spotify or from upstream libraries:

- Local playback requires Spotify Premium because librespot requires it.
- Spotify Lossless is not available through librespot. The optional Soloist
  integration uses Spotify's own player. Proposals that depend on bypassing
  Spotify's DRM are out of scope.
- Spotify tracks must come from Spotify. Substituting audio from YouTube,
  Piped, `yt-dlp`, or another catalogue is out of scope.
- Rustifly will not embed a browser engine, add telemetry, or introduce a
  Rustifly-operated service.

[What Spotify Lets a Client Do](docs/_reference/what-spotify-allows.md)
lists what each of the three surfaces offers and the requests none of them
can serve, with the reason for each; a request in its last section is
answered from there and closed.

Duplicate, out-of-scope, or incomplete issues may be closed with a short
explanation.

A bug can be closed once its fix is on `main` and the relevant checks pass,
with the commit and release status stated. Reporter confirmation is welcome
but is not required for closure. Reopen the issue if it persists after updating.

## Design principles

1. **Native and fast.** Startup time, idle work, memory use, and binary size
   are product features. Keep the UI thread free of network and disk waits.
2. **Focused.** Prefer a complete, coherent workflow over a collection of
   settings, modes, and speculative features.
3. **Honest integrations.** Use Spotify's Web API, librespot and Soloist for what they
   support. Do not scrape, impersonate capabilities, bypass technical
   protections, or silently replace one service with another.
4. **Cross-platform by default.** Linux, macOS, and Windows are supported
   products. Platform-specific code must be isolated and the other targets
   must keep compiling.
5. **Small dependency surface.** Reuse the standard library and existing
   crates where practical. A new dependency needs a concrete benefit worth
   its build time, binary size, maintenance, and security cost.
6. **Visible failure, private data.** Errors should be actionable, rate limits
   should be respected, and credentials must never appear in logs. Network
   behaviour belongs in the documentation.

## Settled decisions

These are decided. Issues and pull requests that reopen them are closed with a
link here.

### Full screen

Full screen is the lyrics view: the cover, the player bar, and the lyrics when
a song has them. It gets no further buttons, queue toggles, hints or a
separate full-screen player.

### One look

Rustifly has one appearance, tinted by the album's colours, in light and
dark. It does not take alternative themes.

### Player bar buttons

The player bar's buttons stay. Buttons that do not fit hide when the window is
narrow, so there are no settings to hide individual buttons.

### Mini player skins

Skins live in one Mini player section of Settings, where the skin is a Winamp
skin or, once supported, another kind. Another kind of skin does not get a
section of its own.

### Local files

Local files play from the folder chosen in Settings. A view to browse them,
several folders and similar requests wait for a design from the maintainer;
until then they are collected, not promised.

### Other projects' Spotify apps

Use your own registered Spotify Client ID. A change that ships another
project's Client ID or redirects sign-in through a third party will be closed.

### Windowing fixes

Rustifly uses a winit fork shared with other apps, so a fix to how the
operating system treats the window goes to winit upstream first, and the
maintainer carries it in the fork. Rustifly does not patch window procedures
or other native window code itself.

## Pull requests

Keep each pull request to one change. Unrelated fixes, even small ones, go in
separate pull requests. Explain why it belongs in Rustifly,
what changed, and how you tested it. Avoid unrelated formatting, refactors,
generated prose, and large mechanical rewrites.

Outside changes need approval from zekovdev and are squash-merged into
one focused commit. Only the project owner maintains `main` directly.
Keep your branch up to date and resolve review comments before merging.

The same rules apply to hand-written and AI-assisted changes. The author must
understand every line and answer review comments with specific reasoning.

Code changes should include tests for behaviour that can regress. UI changes
should include before/after screenshots or a short recording in the pull
request, not in the repository, and should use demo mode where possible.
User-visible behaviour, settings, files, or network access must be documented
in the same pull request.

Dependencies come from crates.io or an explicitly approved repository.
The Git sources used by Rustifly are listed in
`.github/scripts/check-dependency-sources.py`. Send dependency fixes upstream
and ask zekovdev to review any change to a pinned source. The source check fails when `Cargo.toml`, `Cargo.lock` or `.cargo/config.toml`
names any other git source or registry.

### Settings

Do not add a setting (a new field in `Settings`, a toggle, a slider, a choice
of options) without the maintainer's approval in the issue first. The answer is
usually no: prefer a good default that serves everyone, or a keyboard shortcut
or command for the people who want something else. A pull request that adds a
setting without that approval will be asked to remove it. Run the settings check below and link the approval in your pull request.

### Visual reviews

Review evidence lives in the pull request, never in the repository. Attach
captures and recordings to the pull request description, or to a comment when
you update them, by dragging the files into GitHub's editor. Do not commit
screenshots, comparison pages or recordings, under `docs/assets/` or anywhere
else. The product pictures shown in the README are the only exception. Run the
review evidence check below to catch stray files.
If an interface change has no visible effect, explain why in your pull request.

Use actual before-and-after captures, from demo mode where possible. Match the
data, page, interaction state, zoom and window size so the difference shows the
proposed change. Identify the baseline and candidate, and report which
platforms actually produced the captures.

Lay the captures out in the description as a table with Before and After side
by side, for light and dark themes at a narrow and a normal window size. Show
relevant open menus, loading, error and empty states, and attach a short
recording when the change moves. Explain the visible change briefly and list
any remaining checks.

### Checks

Run the relevant checks before submitting. Use your remote for the
official repository in place of `upstream` if you named it differently.

```sh
python3 .github/scripts/check-dependency-sources.py
python3 .github/scripts/check-review-evidence.py
python3 .github/scripts/test-policy-checks.py
python3 .github/scripts/check-new-settings.py --base upstream/main
python3 packaging/test-launchers.py
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets
cargo test --locked --all-targets --all-features
cargo test --locked --all-features --doc
RUSTDOCFLAGS='-D warnings' cargo doc --locked --all-features --no-deps
```

Linux needs the development packages listed under
[Build from source](docs/_guide/getting-started.md#build-from-source); `nix develop`
provides the complete development environment. The command compatibility test
also needs `dbus-run-session`, to use a private bus instead of the desktop's.
On Windows, install the Visual Studio C++ build tools and Windows SDK.
The default build includes native Soloist audio. To work on the UI without
a Spotify account, follow the [demo instructions](README.md#development).
Report which platforms you tested and which checks you could not run.

The Cast tests use a publicly available, synthetic device key in
`src/testdata/cast/`. It belongs to the simulated device only. Keep real
credentials, certificates with private keys and release signing keys out of Git.

Credential-storage changes also need a native store round trip. With the
desktop keyring unlocked, run
`cargo test --locked --lib credentials::tests::native_store_round_trip -- --ignored --exact`.
It uses temporary dummy grants and deletes them afterward. Linux requires an available Secret Service provider.
The ordinary test suite uses an isolated fake store and never reads a real
Spotify grant. Demo mode also skips credential restoration.

Flatpak state-persistence changes also need
`packaging/flatpak/test-state.sh`. It requires Flatpak, Ruby, and an installed
Platform runtime, and checks both manifests using disposable dummy state.
Pass a runtime and branch to use an existing installation, for example
`packaging/flatpak/test-state.sh org.kde.Platform 6.9`.

Translation changes also need `.github/scripts/update-translations.sh --check`,
using GNU gettext tools with Rust support. Run the script without `--check` when
translatable source strings change, and review any fuzzy or missing entries in
the updated PO files. Normal Cargo builds compile the catalogs without gettext
tools. See [Translating Rustifly](docs/_reference/translating.md) for language
coverage and the contributor workflow.

When changing `Cargo.lock` or `flake.nix`, verify `nix build .#default`
on a Nix host if available. The package reads `Cargo.lock` directly.
