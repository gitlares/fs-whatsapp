#!/usr/bin/env bash
# Usage: bash packaging/test-install.sh ubuntu:24.04 native-packages-output
# The compiler runs on the host so it cannot supply missing runtime libraries.
set -euo pipefail
image=${1:?Supply an Ubuntu, Debian, Fedora or openSUSE container image}
packages=$(realpath "${2:?Supply a native-packages output directory}")
case "$(uname -m)" in
  x86_64) target=linux-amd64 ;;
  aarch64) target=linux-arm64 ;;
  *) echo 'Unsupported test architecture' >&2; exit 1 ;;
esac
case "$image" in
  ubuntu:*|debian:*) format=deb installer=apt ;;
  fedora:*) format=rpm installer=dnf ;;
  opensuse/*) format=rpm installer=zypper ;;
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
  --env "FORMAT=$format" --env "INSTALLER=$installer" "$image" sh -ec '
    set -- /packages/*."$FORMAT"
    test "$#" -eq 1
    test -f "$1"
    mkdir -p /root/.config/fs-whats
    printf "%s\n" "preserve-existing-settings" > /root/.config/fs-whats/fixture
    if [ "$FORMAT" = deb ]; then
      apt-get update
      DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "$1"
      dpkg-query -W fs-whats
    elif [ "$INSTALLER" = zypper ]; then
      # Release packages are not signed with a key zypper knows.
      zypper --non-interactive install --no-recommends --allow-unsigned-rpm "$1"
      rpm -q fs-whats
    else
      dnf install -y --setopt=install_weak_deps=False "$1"
      rpm -q fs-whats
    fi
    fs-whats --version
    /checks/check-runtime-libs
    test -s /usr/share/applications/fs-whats.desktop
    test -s /usr/share/icons/hicolor/scalable/apps/fs-whats.svg
    grep -qx "Icon=fs-whats" /usr/share/applications/fs-whats.desktop
    grep -qx "StartupWMClass=fs-whats" /usr/share/applications/fs-whats.desktop
    test -s /usr/share/fs-whats/omarchy/fs-whats.json.tpl
    test -x /usr/share/fs-whats/omarchy/fs-whats-theme
    case "$INSTALLER" in
      apt) apt-get remove -y fs-whats ;;
      zypper) zypper --non-interactive remove fs-whats ;;
      *) dnf remove -y fs-whats ;;
    esac
    test ! -e /usr/bin/fs-whats
    test ! -e /usr/share/applications/fs-whats.desktop
    test ! -e /usr/share/icons/hicolor/scalable/apps/fs-whats.svg
    test ! -e /usr/share/fs-whats/omarchy/fs-whats.json.tpl
    test ! -e /usr/share/fs-whats/omarchy/fs-whats-theme
    test "$(cat /root/.config/fs-whats/fixture)" = preserve-existing-settings
  '
