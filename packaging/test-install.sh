#!/usr/bin/env bash
# Usage: bash packaging/test-install.sh ubuntu:24.04 dist/native-packages
# Run on the matching architecture, with a C compiler and Docker available.
# Debian and Ubuntu install the DEB with apt, Fedora the RPM with dnf,
# openSUSE the same RPM with zypper, and Arch the Arch package with pacman.
set -euo pipefail

image=${1:?Supply a Debian, Ubuntu, Fedora, openSUSE or Arch container image}
packages=$(realpath "${2:?Supply a native-packages output directory}")
case "$(uname -m)" in
  x86_64) target=linux-amd64 ;;
  aarch64) target=linux-arm64 ;;
  *) echo 'Unsupported test architecture' >&2; exit 1 ;;
esac
case "$image" in
  ubuntu:*|debian:*) format=deb manager=apt extension=deb ;;
  fedora:*) format=rpm manager=dnf extension=rpm ;;
  opensuse/*) format=rpm manager=zypper extension=rpm ;;
  archlinux:*) format=archlinux manager=pacman extension=pkg.tar.zst ;;
  *) echo 'Unsupported test distribution' >&2; exit 1 ;;
esac
package_dir="$packages/packages/$target/$format"
test -d "$package_dir"
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
checks=$(mktemp -d)
trap 'rm -rf -- "$checks"' EXIT
cc -std=c99 -Wall -Wextra -Werror "$script_dir/check-runtime-libs.c" -ldl -o "$checks/check-runtime-libs"

docker run --rm \
  --volume "$package_dir:/packages:ro" \
  --volume "$checks:/checks:ro" \
  --env "MANAGER=$manager" \
  --env "EXTENSION=$extension" \
  "$image" sh -ec '
    set -- /packages/*."$EXTENSION"
    test "$#" -eq 1
    test -f "$1"
    mkdir -p /root/.config/rustifly
    printf "%s\n" "preserve-existing-settings" > /root/.config/rustifly/settings-fixture
    case "$MANAGER" in
      apt)
        apt-get update
        DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "$1"
        dpkg-query -W rustifly ;;
      dnf)
        dnf install -y --setopt=install_weak_deps=False "$1"
        rpm -q rustifly ;;
      zypper)
        zypper --non-interactive install --no-recommends --allow-unsigned-rpm "$1"
        rpm -q rustifly ;;
      pacman)
        pacman -Sy --noconfirm
        pacman -U --noconfirm "$1"
        pacman -Q rustifly ;;
    esac
    # --version exercises linked libraries; the probe checks dlopen libraries
    # without installing a desktop, compiler, interpreter or test dependencies.
    # Trace the isolated fixture assertions so a failed check identifies itself.
    set -x
    rustifly --version
    ldd /usr/bin/rustifly > /tmp/ldd
    if grep -F "not found" /tmp/ldd; then exit 1; fi
    test -f /usr/bin/rustifly
    test ! -L /usr/bin/rustifly
    test -f /usr/share/licenses/rustifly/LICENSE
    test -s /usr/share/licenses/rustifly/THIRD-PARTY-NOTICES.txt
    if [ "$MANAGER" = apt ]; then
      # Slim Debian/Ubuntu images exclude /usr/share/doc at installation time.
      # Verify the regular file in the package, not the intentionally stripped root.
      dpkg-deb --contents "$1" | grep -E "^-.* ./usr/share/doc/rustifly/README.md$"
    elif [ "$MANAGER" = pacman ]; then
      # So does the Arch image (NoExtract in pacman.conf).
      pacman -Qlp "$1" | grep -qx "rustifly /usr/share/doc/rustifly/README.md"
    else
      test -f /usr/share/doc/rustifly/README.md
    fi
    /checks/check-runtime-libs
    test -s /usr/share/applications/rustifly.desktop
    test -s /usr/share/icons/hicolor/scalable/apps/rustifly.svg
    grep -qx "Icon=rustifly" /usr/share/applications/rustifly.desktop
    grep -qx "StartupWMClass=rustifly" /usr/share/applications/rustifly.desktop
    test -s /usr/share/rustifly/omarchy/rustifly.json.tpl
    test -x /usr/share/rustifly/omarchy/rustifly-theme
    test "$(cat /root/.config/rustifly/settings-fixture)" = preserve-existing-settings
    case "$MANAGER" in
      apt) apt-get remove -y rustifly ;;
      dnf) dnf remove -y rustifly ;;
      zypper) zypper --non-interactive remove rustifly ;;
      pacman) pacman -R --noconfirm rustifly ;;
    esac
    test ! -e /usr/bin/rustifly
    test ! -e /usr/share/applications/rustifly.desktop
    test ! -e /usr/share/icons/hicolor/scalable/apps/rustifly.svg
    test ! -e /usr/share/rustifly/omarchy/rustifly.json.tpl
    test ! -e /usr/share/rustifly/omarchy/rustifly-theme
    test "$(cat /root/.config/rustifly/settings-fixture)" = preserve-existing-settings
  '
