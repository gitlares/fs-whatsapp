#!/bin/bash
# Build FSWhats.app from a GUI binary on macOS.
#
#   packaging/macos/bundle.sh <binary> <output.app> <version> <build>
#
# Set CODESIGN_IDENTITY to use a Developer ID. Otherwise, use the ad-hoc
# signature required on arm64.
#
# Generate the .icns from the committed 1024px PNG with macOS sips.
# Info.plist is next to this script.
set -euo pipefail

binary="$1"
app="$2"
version="$3"
build="${4:?supply a numeric Sparkle build}"
[[ "$build" =~ ^[1-9][0-9]*$ && "$version" =~ ^[0-9]+[.][0-9]+[.][0-9]+(-[a-z]+[.][0-9]+)?$ ]]
[[ "$(lipo -archs "$binary")" == arm64 ]]
[[ "$app" == *.app && ! -e "$app" ]] || { echo "Choose a new .app path" >&2; exit 1; }
here="$(cd "$(dirname "$0")" && pwd)"

sparkle="${SPARKLE_ROOT:?set SPARKLE_ROOT to Sparkle 2.10.1}"
framework="$sparkle/Sparkle.xcframework/macos-arm64_x86_64/Sparkle.framework"
[[ "$(plutil -extract CFBundleShortVersionString raw "$framework/Resources/Info.plist")" == 2.10.1 ]]
mkdir -p "$app/Contents/Frameworks"
spk="$app/Contents/Frameworks/Sparkle.framework"
ditto "$framework" "$spk"
rm -rf "$spk/Versions/B/"{Headers,PrivateHeaders,Modules,XPCServices} "$spk/"{Headers,PrivateHeaders,Modules,XPCServices}
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

cp "$binary" "$app/Contents/MacOS/fs-whats"
chmod 755 "$app/Contents/MacOS/fs-whats"
sed "s/__VERSION__/$version/g;s/__BUILD__/$build/g" "$here/Info.plist" > "$app/Contents/Info.plist"

# Starting in the tray at login: a login item cannot pass --start-hidden, so
# SMAppService registers this agent from the bundle instead.
identifier=com.gitlares.fswhats
mkdir -p "$app/Contents/Library/LaunchAgents"
cp "$here/autostart.plist" "$app/Contents/Library/LaunchAgents/$identifier.autostart.plist"

temporary="$(mktemp -d)"
trap 'rm -rf "$temporary"' EXIT
# PNG-backed ICNS representations, including all Retina sizes.
python3 - "$here/FS-Wink-Plano.png" "$temporary" "$app/Contents/Resources/FS-Wink.icns" <<'PYICON'
import pathlib, struct, subprocess, sys
source, folder, dest = map(pathlib.Path, sys.argv[1:])
def chunk(kind, data):
    return struct.pack(">4sI", kind.encode(), 8 + len(data)) + data
icons = []
for size, kinds in [(16, ["icp4"]), (32, ["icp5", "ic11"]), (64, ["ic12"]),
                    (128, ["ic07"]), (256, ["ic08", "ic13"]), (512, ["ic09", "ic14"]), (1024, ["ic10"])]:
    file = folder / f"{size}.png"
    subprocess.run(["sips", "-z", str(size), str(size), source, "--out", file], check=True, stdout=subprocess.DEVNULL)
    icons.extend(chunk(kind, file.read_bytes()) for kind in kinds)
dest.write_bytes(chunk("icns", b"".join(icons)))
PYICON

# The notification plays FS Whats's built-in sounds from the bundle by name, so
# Do Not Disturb and Focus silence them (src/notify/macos.rs).
fonts="$here/../../assets/fonts"
cp "$fonts/InterVariable.ttf" "$fonts/Inter-LICENSE.txt" "$app/Contents/Resources/"
sounds="$here/../../assets/sounds"
cp "$sounds/fieltro/message-received.wav" "$app/Contents/Resources/fs-whats-receive.wav"
cp "$sounds/alert.wav" "$app/Contents/Resources/fs-whats-alert.wav"

sign=(codesign --force --sign "${CODESIGN_IDENTITY:--}")
if [[ -n "${CODESIGN_IDENTITY:-}" ]]; then
    sign+=(--timestamp --options runtime)
fi
"${sign[@]}" "$spk/Versions/B/Autoupdate"
"${sign[@]}" "$spk/Versions/B/Updater.app"
"${sign[@]}" "$spk"
"${sign[@]}" --entitlements "$here/entitlements.plist" "$app"
codesign --verify --deep --strict "$app"
echo "$app"
