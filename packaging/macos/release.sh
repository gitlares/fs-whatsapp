#!/bin/bash
# Build and sign on the maintainer's Mac. No private key is exported to CI.
set -euo pipefail
cd "$(dirname "$0")/../.."
root="$PWD"
if [[ -z "${FS_WHATS_WORK:-}" ]]; then
    exec scripts/with-build bash packaging/macos/release.sh "$@"
fi
repo=gitlares/fs-whatsapp
build="${1:?usage: packaging/macos/release.sh BUILD [--publish]}"
[[ "$build" =~ ^[1-9][0-9]*$ ]] || exit 2
version=$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)
tag="fs-whats-v$version"
zip="FS-Whats-$version-arm64.zip"
export SPARKLE_ROOT="${SPARKLE_ROOT:-$root/../fs-terminal/App/.build/artifacts/sparkle/Sparkle}"
export CODESIGN_IDENTITY="668FAAE011C2A8FF28C2C6685BDC95EBE126E2AC"
bin="$SPARKLE_ROOT/bin"
key=$(plutil -extract SUPublicEDKey raw packaging/macos/Info.plist)
[[ "$("$bin/generate_keys" -p)" == "$key" ]] || { echo "Check the FS Terminal Sparkle keychain entry." >&2; exit 1; }
[[ "$(uname -m)" == arm64 ]]
if [[ "${2:-}" == --publish ]]; then
    [[ "$(git branch --show-current)" == main && -z "$(git status --porcelain)" ]] || { echo "Commit changes on main first."; exit 1; }
    [[ "$(gh api "repos/$repo/commits/main" --jq .sha)" == "$(git rev-parse HEAD)" ]] || { echo "Push main first."; exit 1; }
fi
if [[ -e appcast.xml ]]; then
    python3 - "$build" <<'PY'
import sys, xml.etree.ElementTree as ET
old = ET.parse("appcast.xml").findall(".//{*}version")
if not old or int(sys.argv[1]) <= max(int(e.text) for e in old):
    sys.exit("Increase the Sparkle build number.")
PY
fi
cargo build --release --locked
out="$root/dist/$version"
work="$(mktemp -d "$FS_WHATS_WORK/staging.XXXXXX")"
trap 'rm -rf "$work"' EXIT
app="$work/FS Whats.app"
# Strip the staging copy before signing. Some Rust toolchains leave local
# symbols and build paths in the executable when rust-objcopy cannot load LLVM.
xcrun strip -S -x -o "$work/fs-whats" "$CARGO_TARGET_DIR/release/fs-whats"
bash packaging/macos/bundle.sh "$work/fs-whats" "$app" "$version" "$build"
codesign -dv --verbose=4 "$app" 2>&1 | grep -Fx 'TeamIdentifier=8VF4WQL462'
notes="FS Whats $version para Mac con Apple Silicon (macOS 14 o posterior). Descomprime el ZIP y arrastra FS Whats a Aplicaciones. Cliente no oficial. Liquid Glass requiere macOS 26."
if [[ -n "${FSWHATS_NOTARY_PROFILE:-}" ]]; then
    ditto -c -k --keepParent "$app" "$work/notary.zip"
    xcrun notarytool submit "$work/notary.zip" --keychain-profile "$FSWHATS_NOTARY_PROFILE" --wait
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
else
    notes="$notes Firmada con Developer ID, sin notarizar."
fi
ditto -c -k --sequesterRsrc --keepParent "$app" "$work/$zip"
ditto -x -k "$work/$zip" "$work/unpacked"
codesign --verify --strict --deep "$work/unpacked/FS Whats.app"
sig=$("$bin/sign_update" -p "$work/$zip")
"$bin/sign_update" --verify "$work/$zip" "$sig"
(cd "$work" && shasum -a 256 "$zip" > SHA256SUMS)
url="https://github.com/$repo/releases/download/$tag/$zip"
python3 - "$version" "$build" "$url" "$sig" "$work/$zip" <<'PY'
from pathlib import Path
import sys, email.utils, xml.etree.ElementTree as ET
version, build, url, sig, archive = sys.argv[1:]
ns = "http://www.andymatuschak.org/xml-namespaces/sparkle"
ET.register_namespace("sparkle", ns)
feed = Path("appcast.xml")
root = ET.parse(feed).getroot() if feed.exists() else ET.Element("rss", version="2.0")
channel = root.find("channel")
if channel is None:
    channel = ET.SubElement(root, "channel")
    ET.SubElement(channel, "title").text = "FS Whats"
    ET.SubElement(channel, "link").text = "https://github.com/gitlares/fs-whatsapp"
item = ET.Element("item")
channel.insert(2, item)
ET.SubElement(item, "title").text = "FS Whats " + version
ET.SubElement(item, "pubDate").text = email.utils.formatdate(usegmt=True)
for name, value in [("version", build), ("shortVersionString", version), ("minimumSystemVersion", "14.0")]:
    ET.SubElement(item, f"{{{ns}}}{name}").text = value
ET.SubElement(item, "enclosure", url=url, length=str(Path(archive).stat().st_size),
              type="application/octet-stream", attrib={f"{{{ns}}}edSignature": sig})
ET.indent(root)
ET.ElementTree(root).write(Path(archive).with_name("appcast.xml"), encoding="utf-8", xml_declaration=True)
PY
mkdir -p "$out"
mv "$work/$zip" "$work/SHA256SUMS" "$work/appcast.xml" "$out/"
echo "$out/$zip"
[[ "${2:-}" == --publish ]] || exit 0
pre=()
if [[ "$version" == *-* ]]; then pre+=(--prerelease); fi
gh release create "$tag" "$out/$zip" "$out/SHA256SUMS" --repo "$repo" --target "$(git rev-parse HEAD)" \
    --title "FS Whats $version" --notes "$notes" ${pre[@]+"${pre[@]}"}
curl --fail --location --retry 4 --retry-all-errors "$url" -o "$work/download.zip"
cmp "$work/download.zip" "$out/$zip"
cp "$out/appcast.xml" appcast.xml
git add appcast.xml
git commit -m "Publish Sparkle feed for FS Whats $version ($build)" -- appcast.xml
git push origin main
gh api "repos/$repo/contents/appcast.xml?ref=main" -H "Accept: application/vnd.github.raw+json" > "$work/feed.xml"
cmp appcast.xml "$work/feed.xml"
echo "Verified $url"
