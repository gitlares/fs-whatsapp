# FS Whats

**Fuking Simple WhatsApp** · Unofficial private-use client for Apple Silicon Macs running macOS 14 or later. Liquid Glass requires macOS 26 or later.

[Download alpha 4 for Apple Silicon](https://github.com/gitlares/fs-whatsapp/releases/download/fs-whats-v0.1.0-alpha.4/FS-Whats-0.1.0-alpha.4-arm64.zip) · [Changelog](CHANGELOG.md) · [GitHub Releases](https://github.com/gitlares/fs-whatsapp/releases) · [Build from source](#build-from-source)

FS Whats is a native desktop WhatsApp client written in Rust with
[egui](https://www.egui.rs) and [fastframe](https://fastframe.dev). It links to
your phone as a companion device through
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) and ships no browser
engine: chats, media, calls, notifications and settings are drawn natively.

## Install or update

Unzip the download and drag **FS Whats** to Applications. The alpha is signed with Developer ID and has not been notarized. macOS may warn you on first launch. If you already have FS Whats, choose **FS Whats → Check for Updates…**.

## New in [alpha 4](packaging/release-notes/v0.1.0-alpha.4.md)

- **See formatting as you type.** Write `*bold*`, `_italic_` or `~strikethrough~`. The markers stay visible so you can edit them. Press **Shift + Return** or **Option + Return** to add a line without sending.
- **Follow replies more easily.** Quoted text sits inside the message bubble with a coloured edge. Chat text is more compact. Dragging the window by the chat header keeps your place in the conversation.
- **Use less memory during playback.** Compatible H.264 videos pass directly from AVFoundation to Metal. FS Whats limits buffered frames and releases large photos as they scroll out of view.
- **Reduce background work.** When the window is hidden or minimized, or the display sleeps, automatic requests for older history pause. New messages still arrive.

## Chats, notes and media

- **Private notes.** Right-click a message and choose **Add private note**. Open the folded-page icon to search by sender, message or note. The saved text survives edits and message deletion. Notes stay in the encrypted account archive on this Mac. Removing that archive deletes them. Attachments retain only a description.
- **Shared media.** Click the photo icon to browse the latest 500 items per tab. Search by caption or URL, or combine filters such as `name:notes kind:pdf`.
- **Photos.** Use the pencil to draw or add text to a copy. Preview files with Quick Look. Photos open at display resolution before loading the original for zoom.
- **Keyboard.** Press ⌘F to search the open chat, or ⇧⌘F or ⌘K to search across chats.

## Origin and attribution

FS Whats is a derivative work of **ZapFast** by Carmine Paolino
(<https://github.com/crmne/zapfast>), used under the MIT license. The Rust
sources, the documentation and the packaging recipes of this repository are
the ZapFast 0.22.1 codebase rebranded and reworked as FS Whats.

- Upstream project: <https://github.com/crmne/zapfast>
- Upstream documentation: <https://zapfast.rocks>
- Shared foundation: [fastframe](https://fastframe.dev) by the same author

ZapFast is itself unofficial and not affiliated with WhatsApp or Meta. Using an
unofficial client may break WhatsApp's terms of service and can get an account
suspended. Use it at your own risk. WhatsApp is a trademark of WhatsApp LLC.

## What it does

| Feature | What you can do |
|---|---|
| **Messages** | Send formatted text, replies, edits, reactions, forwards, pictures, files, stickers, GIFs, polls, and voice messages. |
| **Media in the chat** | Play voice messages, videos, round video messages, GIFs, and animated stickers in place. |
| **Your history** | Keep your chats in an encrypted archive on this computer, fetch older messages from your phone as you scroll, and export locally saved chat history as text or a ZIP with downloaded attachments. |
| **Several numbers** | Link more than one WhatsApp number and switch between them in one window. |
| **Desktop controls** | Use keyboard shortcuts, select and copy text across messages, and stay linked in the tray with notifications. |
| **Themes** | Choose light, dark, system appearance, or custom colours. |
| **Privacy** | Hide locked chats behind a code, or the whole window behind an app lock. Nothing goes to a server of ours. |

## Build from source

Read the [mandatory local cleanup policy](LIMPIEZA.md) before working in this checkout.

Requires Rust 1.98 or newer (see `rust-toolchain.toml`).

```sh
git clone https://github.com/gitlares/fs-whatsapp.git
cd fs-whatsapp
scripts/with-build cargo build --locked --release
```

Local macOS builds use `scripts/with-build` and installed dependencies.
The runner requires Python 3 and 30 GiB free. It removes the binary and
temporary files on exit. Use `scripts/check` for the complete suite.
For a signed package, see the release instructions below.

If dependencies are missing, fetch them into a temporary Cargo home and
build in the same task. This requires network access.

```sh
scripts/with-build sh -ec 'export CARGO_HOME="$FS_WHATS_WORK/cargo" CARGO_NET_OFFLINE=false; cargo build --locked --release'
```

To look at the interface without a WhatsApp account:

```sh
scripts/with-build cargo run --features demo -- --demo
```

## Signed Apple Silicon releases

Run `packaging/macos/release.sh BUILD` to prepare the signed ZIP, `SHA256SUMS` and a candidate Sparkle feed under `dist/<version>/`. This leaves the live feed unchanged.
Follow [the release checklist](AGENTS.md#releasing) before publishing from a clean, pushed `main`.
The version comes from Cargo.toml. Increase the build number for each release.
The script uses the same Developer ID and Sparkle keychain entry as FS Terminal.
Set `SPARKLE_ROOT` to an extracted Sparkle 2.10.1 SPM artifact if the sibling FS Terminal checkout is unavailable.
The signed ZIP is published before the appcast is committed. Alpha and beta releases are marked as prereleases.
Set `FSWHATS_NOTARY_PROFILE` for notarization.

## Link your phone

1. Open FS Whats. It shows a QR code.
2. On your phone, open WhatsApp, then **Settings**, **Linked devices**,
   **Link a device**, and scan the code. Or click **Link with phone number**
   and enter the eight-character code on your phone.
3. Your recent chats arrive from the phone. Older messages follow as you
   scroll up.

The link survives restarts, and your phone does not need to stay online to
read what FS Whats has already stored.

## Layout

| Path | What lives there |
|---|---|
| `src/` | The client: `src/ui/` draws, `src/app.rs` applies actions, `src/backend/` talks to the protocol. |
| `assets/i18n/` | Gettext catalogs compiled at build time. |
| `packaging/` | macOS bundle, release scripts and version notes. |
| `docs/` | The documentation site sources (still branded as ZapFast, to be reworked). |
| `tests/` | Integration tests. |

[AGENTS.md](AGENTS.md) describes the architecture, [DEMO.md](DEMO.md) the demo
pages, and [PACKAGING.md](PACKAGING.md) releases and packages.

## License

FS Whats is released under the [MIT License](LICENSE), the same license as
ZapFast. See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for the licenses of
the bundled assets and dependencies.
