---
title: Release packaging
description: Shared packaging automation and application-specific release definitions.
nav_order: 20
---

Rustifly keeps release asset definitions, nFPM configuration and native AUR and
Homebrew templates in `native-packages.yaml` and `packaging/`. Common automation comes from the pinned
[native-packages](https://github.com/crmne/native-packages) gem, installed with `gem install native-packages --version 0.17.0`.

Stable releases build the existing Linux, macOS and Windows artifacts first.
The Linux build jobs also build the AppImages (`appimage-amd64`,
`appimage-arm64`) from the archives they just made, each with a `.zsync`
file beside it, so the signed `checksums.txt` lists both and the app's
updater can replace an AppImage with a signed one. Each AppImage carries the
update information `gh-releases-zsync|zekovdev|rustifly|latest|rustifly-*-ARCH.AppImage.zsync`
for AppImageUpdate and the updaters built on it; `packaging/release-names.py`
reads it back and checks each `.zsync` file before anything is signed.
The project keeps packaging templates separate from its private source backup.
Distribution requires a separately configured release repository and signing identity.

The application retains its Flatpak manifests, macOS bundle/signing configuration
and Windows installer sources. nFPM does not replace these platform tools.

The Windows Installer template is in `packaging/windows/rustifly.wxs`.
The local ZIP includes a per-user PowerShell installer.

If the installed `rustifly.exe` is running, uninstalling removes nothing until
it is closed. The package asks whether to close it (Yes), check again once you
have quit it (No) or cancel; the setup program offers Retry, Close Rustifly or
Cancel. Closing ends the installed copy immediately, so unsaved changes may be
lost. A silent uninstall stops without removing files, while a silent update
closes the installed copy first. A portable copy elsewhere is never closed and
never blocks either.
Uninstalling the package also removes the folders the updater stages updates
in (`.rustifly-update-*` inside the installation folder); an update keeps
them, since the updater runs the package from one.
See the repository's [maintainer packaging guide](../../PACKAGING.md)
for commands and the shared tool's [platform coverage](https://github.com/crmne/native-packages/blob/main/docs/platforms.md)
for the boundaries.

Linux, macOS and Windows share `native-packages.yaml`. The Linux workflow selects its two
architecture targets after release assets exist. The native Mac job selects
`macos-universal` with `--defer-recipes`, so it can package the app before the
Homebrew download exists, without requiring Linux inputs or AUR tooling. Each
Windows release job selects its `windows-*` target the same way to build the
Windows Installer package from the binary it built.
Complete Apple CI secrets
enable shared signing, notarization and ticket validation automatically before
checksums are written. Earlier downloads retain their original signing status.
