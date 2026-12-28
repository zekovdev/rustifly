# Packaging

Use these recipes to test Rustifly changes locally. A public fork or tag
does not authorize publishing packages. Only zekovdev approves official
builds. Keep release credentials and release automation out of forks.

Before any distribution, review all components and required notices for the
actual build, including native dependencies. Provide any required source
links for third-party components. Keep the release private if obligations
conflict with the project's distribution rules. Only approved binary
packages, notices and updater files may go to a separate download repository.
Never copy the Git history, source archives or debug files there.

[`native-packages.yaml`](native-packages.yaml) is the packaging configuration:
it pins the shared CLI and nFPM versions and declares Linux amd64/arm64 inputs,
DEB/RPM/AppImage contents, dependencies, the macOS disk image and Windows
Installer packages, recipe templates and downstream repositories.
Application assets and native recipes stay in `packaging/`.

Public AUR, Homebrew, DEB/RPM/Arch and release download names use Rustifly, and
Linux packages install `rustifly` as the only executable.

Linux builds provide `rustifly.desktop` and `rustifly.svg`, matching the
native window and MPRIS desktop-entry ID. Flatpak installs those assets under
its full application ID and sets the window class to match.
`python3 packaging/test-launchers.py` exercises the actual AUR and Flatpak
installation commands with a release payload, using Ruby to read YAML.

Linux packages also install the optional Omarchy template and hook under
`share/rustifly/omarchy` in their installation prefix. The normal application
launch registers missing per-user files and prepares the current palette on an
Omarchy desktop, without changing existing files or the selected theme. Setup
runs in the background; package-manager scripts do not write into user homes.
DEB/RPM packages take these small assets from the checked-out configuration,
so package validation can still use the pinned older binary fixture. AUR and
portable Linux release archives carry the assets with their source/binary
payloads. Source and binary AUR recipes also accept older releases that predate
the integration; the git recipe requires the current files. Nix installs the
Linux desktop assets beside its binaries and packages the signed macOS
`Rustifly.app` bundle in the same derivation. Flatpak does not install host
desktop hooks.

```sh
gem install native-packages --version 0.17.0
native-packages validate
native-packages doctor --target linux-amd64 --target linux-arm64
native-packages build --release v1.2.3 --target linux-amd64 --target linux-arm64
native-packages build --release v1.2.3 --target appimage-amd64 --target appimage-arm64 --defer-recipes
```

Replace `v1.2.3` with an existing stable application release. Local use also
requires nFPM 2.47.0, `bsdtar`, `readelf` and, for the AppImage,
`mksquashfs` (squashfs-tools) and `zsyncmake` (zsync); AUR generation needs `makepkg`
or Docker. CI installs its tooling. To package local release archives, put
the selected target inputs and recipe assets under `dist/`, then run
`native-packages build --version 1.2.3 --target linux-amd64 --target linux-arm64`.
Outputs go to `dist/packages/1.2.3`; use `--output` for a fresh destination when rebuilding.

Before tagging, commit written notes at `packaging/release-notes/vVERSION.md`.
CI requires notes for the current Cargo version, and the release workflow
publishes that file immediately instead of a generated PR-only summary.
Verify the notes and their download links after the artifacts are published.

Stable tags run the existing native build jobs first. After binaries and
`checksums.txt` are published, the shared workflow verifies their hashes,
builds the configured packages, and attaches them to the GitHub release.
Configured recipes are attached as an archive. Package checksums are separate
from the original binary checksums. PR validation never publishes.

## Prereleases

Keep test packages private. Verify the Rustifly application ID, manufacturer,
release file names, licenses and updater targets before distributing any package.
This checkout does not configure a third-party hosted package repository.

## Automatic macOS notarization

The macOS release job builds the app first, then selects
`macos-universal` from `native-packages.yaml` and uses `packaging/macos/dmg.rb`
to package it. Native Mac builds pass `--defer-recipes`, so they do not require
Linux inputs, AUR tooling or the not-yet-published DMG for Homebrew. The Linux
packaging job selects `linux-amd64,linux-arm64` from the same configuration
after the release assets exist and generates downstream recipes then.
The shared gem signs its owned input copy, notarizes the DMG, staples and validates
Apple's ticket, and only then records final checksums. Configure these repository
secrets, which the job exposes as environment variables:

- `APPLE_CERTIFICATE_P12`: base64 PKCS#12 Developer ID Application certificate and private key.
- `APPLE_CERTIFICATE_PASSWORD`: the export password.
- `APPLE_SIGNING_IDENTITY`: exact `Developer ID Application: Name (TEAMID)` identity.
- `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD`: Apple email, Team ID and app-specific password.

A complete set enables notarization automatically. An incomplete set fails;
no values retain local builds without Developer ID signing. Application inputs
and the user's normal keychains remain unchanged. See the shared
[Apple setup and phase contract](https://github.com/crmne/native-packages/blob/v0.17.0/docs/apple-notarization.md).

After preparing `dist/macos-input` on a Mac, test packaging without publishing:

```sh
native-packages build \
  --version 1.2.3 --target macos-universal --defer-recipes --output dist/macos-packages-test
```

Secret configuration applies to future builds. Existing published DMGs retain
their original signatures; this setup does not replace release assets.

## Windows signing

Windows metadata identifies Rustifly and its publisher, zekovdev. Only configure
signing with a certificate and signing account controlled by the publisher.
A publisher string in the application resources is not a digital signature.

For the Windows x64 release channel, keep the Authenticode certificate in
the publisher's personal Windows certificate store. The certificate for
2.0.1 is self-signed. Never add it to a user's trusted roots. The second,
independent signature uses the Ed25519 key pinned by the app. A user must
install 2.0.1 manually to switch from the old verification key.

1. Build the locked x64 release. Run `packaging/windows/sign-windows.ps1`
   with `-Path` pointing to the staged EXE, the verified `-Thumbprint` and
   the Windows SDK `-SignTool` path. Use this same EXE for both packages.
2. Include LICENSE, third-party notices, the getting started guide and
   the appropriate installation marker. Put all portable files under the
   ZIP filename without its extension, so the updater finds the exact path
   `rustifly-vVERSION-x86_64-pc-windows-msvc/rustifly.exe`.
   Build the MSI with `IncludeNotices=1`.
   Check its extracted contents and validate the installer. Sign the final MSI
   with the same script. Verify both Authenticode signatures and timestamps.
3. Run `python packaging/windows/sign-update.py sign DIST` on the publisher's
   Windows account with cryptography and pywin32 installed. It signs the
   exact SHA-256 manifest bytes for the MSI and portable ZIP. Publish those
   two packages, `checksums.txt` and its raw 64-byte `checksums.txt.sig`
   together. Run the same command with `verify` on the downloaded files.
   The optional demo video is outside the updater manifest.

The private signing material stays on the publisher's PC. The Ed25519 seed
is protected by Windows DPAPI for that profile. Do not initialize a new
key for each release. Losing the profile or rotating the pin without a
transition release requires a manual installation for existing users.

## Windows Installer package

The release workflow's `windows` job, on x64 for both architectures, signs the
binary each Windows build job checked and builds the Windows Installer package
from it; releases up to 0.14.2 also shipped an Inno Setup program
(`-setup.exe`, `packaging/windows/rustifly.iss`). The package comes from `packaging/windows/rustifly.wxs` (WiX
Toolset 5): native-packages selects `windows-amd64` or `windows-arm64` with
`--defer-recipes` and runs `packaging/windows/build-msi.py`. That script
compiles the package's custom actions (`running-copy.c`,
`update-leftovers.c`) with the job's MSVC tools (cross-compiled for arm64), refuses an executable whose
version resource does not carry the release version, and runs WiX with
`-pdbtype none`, so the package is the only output.

Windows installs moved to the package while 0.13.0 to 0.14.2 shipped both
`-setup.exe` and `.msi`: those versions' updater prefers the package. Releases
after 0.14.2 ship only the package. 0.12.x and earlier look only for a
`-setup.exe`, so they no longer find updates; their users run the `.msi` once
(the download page says so), and it takes over their install.
`rustifly.iss` stays so `test-msi.py` can make a setup program install to
take over; `test-uninstall.py` and CI's Inno syntax check can go when nobody
needs them.

The updater (fastframe-update) runs `msiexec /i PACKAGE /qn /norestart /l*v LOG
INSTALLFOLDER="<the app's folder>"` and accepts exit codes 0 and 3010. The package:

- installs per user, without elevation, to `%LOCALAPPDATA%\Programs\Rustifly`
  or `INSTALLFOLDER`. Run by hand, it finds the folder an earlier package or
  the setup program used.
- keeps one `UpgradeCode`, `{3DFFED43-88FE-4A31-9461-50BE03094316}`, forever.
  An update replaces the earlier version in one transaction, so a failed
  update restores it.
- takes over a setup program install in the same transaction. It replaces the
  files, removes `unins000.*` and the `{FCED1EA0-EBF5-4C32-BA3B-A3AD724BACC3}_is1`
  uninstall entry, and keeps the Start menu entry and the desktop shortcut
  task. It never runs Inno's uninstaller, which would delete the package's files.
- installs the `rustifly-installer.txt` marker the updater looks for.
- replaces every file whatever its version or date (`REINSTALLMODE=amus`).
- closes a running installed copy before an update, and removes nothing while
  it runs (#766). A portable copy elsewhere is never closed.
- removes the updater's staging folders (`.rustifly-update-*`, its helper
  and the previous version) from the installation folder on a real uninstall,
  so the folder goes too. Never in an update: there the old version is
  uninstalled while the helper in one of them runs the package
  (`update-leftovers.c`, conditioned on `REMOVE="ALL" AND NOT UPGRADINGPRODUCTCODE`).

To build it on Windows, install WiX with
`dotnet tool install --global wix --version 5.0.2` and open a Visual Studio
developer prompt for the target architecture. Put `rustifly.exe`, `README.md`,
`LICENSE`, `THIRD-PARTY-NOTICES.txt` and `packaging\windows\rustifly-installer.txt` in a folder, then:

```powershell
python packaging\windows\build-msi.py FOLDER dist\rustifly.msi 1.2.3 amd64
```

With the same files in `dist\msi-input-x86_64-pc-windows-msvc`,
`native-packages build --version 1.2.3 --target windows-amd64 --defer-recipes`
builds it as the release does.

`python packaging\windows\test-msi.py [ISCC.exe]` installs, updates and removes
throwaway copies of the package, with an identity of their own, so it never
touches a real installation. It covers a running installed copy, a portable
copy, a missing executable, links another program took over, the updater's
staging folders in an uninstall and an update, and takeovers of a setup
program install. CI runs it on x64 and arm64.
`python packaging\windows\test-uninstall.py ISCC.exe` covers the setup
program's uninstaller.

## Portable archives

The release workflow puts `packaging/rustifly-portable.txt` (contents
`rustifly-portable-v1`) next to the executable in the Windows `.zip` and the
Linux `.tar.gz`. The updater reads it to decide that the copy may replace its
own executable. On Windows it also makes the copy keep its settings, state and
caches in `rustifly-data\` beside the executable (fastframe-dirs, #703), made
the first time from a copy of the per-user settings and state. Never put a
`rustifly-installer.txt` beside it: the installer marker wins, and the copy
would update through the package and use the per-user folders. Linux copies
keep the XDG folders. Keep the marker's name and contents as they are: older
releases recognise exactly that file.

## AppImages

The release's Linux build jobs build the AppImages, not the packaging
workflow: `native-packages build --target appimage-amd64` (or
`appimage-arm64`) packs the archive the job just made, and the files go into
the release with the binaries. `checksums.txt` therefore lists each AppImage
and its `.zsync` file, and `checksums.txt.sig` covers them; the app's updater
(fastframe-update with `appimage: true`) replaces an AppImage only with one
the signature covers. AppImages built by the packaging workflow would land in
the unsigned `packaging-checksums.txt` instead.

Each AppImage carries update information in its `.upd_info` section,
`gh-releases-zsync|zekovdev|rustifly|latest|rustifly-*-x86_64.AppImage.zsync`
(`aarch64` for ARM), so AppImageUpdate, AppImageLauncher, AM and Gear Lever
find the newest stable release's `.zsync` file and download only the blocks
that changed. The checks fail loudly instead of shipping a wrong string:

- native-packages refuses a pattern that does not match the target's own
  `.zsync` file name or a repository other than `release.repository`, reads
  the string back from the built AppImage, and checks the `.zsync` file's
  name, length and SHA-1 against it.
- `packaging/release-names.py` refuses a stable release without an AppImage
  and `.zsync` file for each Linux archive, an AppImage whose embedded string
  is not the expected one, and a `.zsync` file that does not describe its
  AppImage.
- The packaging workflow's AppImage jobs build one from the pinned release
  the same way, run it, read the string back through the runtime's
  `--appimage-updateinformation`, and on release runs check the published
  AppImage, its `.zsync` file and their lines in `checksums.txt`.

To check a built AppImage by hand: `python3 packaging/check-appimage.py
rustifly-1.2.3-x86_64.AppImage x86_64`. Building AppImages locally needs
`zsyncmake` (the zsync package) as well as `mksquashfs`.

`packaging/release-names.py DIST TAG` checks the release's `rustifly-`
downloads and writes their checksums. Run `python3 packaging/test-release-names.py`
when changing this step. Published historical downloads are never rewritten.
