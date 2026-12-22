# FS Whats

**Fuking Simple WhatsApp** · Unofficial private-use client for Apple Silicon Macs running macOS 14 or later. Liquid Glass requires macOS 26 or later.

[Download alpha 10 for Apple Silicon](https://github.com/gitlares/fs-whatsapp/releases/download/fs-whats-v0.1.0-alpha.10/FS-Whats-0.1.0-alpha.10-arm64.zip) · [Changelog](CHANGELOG.md) · [GitHub Releases](https://github.com/gitlares/fs-whatsapp/releases) · [Build from source](#build-from-source)

FS Whats uses a Rust core with a native macOS interface.
Swift and AppKit own the window and event loop. The client links to
your phone as a companion device through
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) and ships no browser
engine: chats, media, calls, notifications and settings are drawn natively.

Connect a personal agent using [local MCP access](docs/_guide/agents.md). The server starts disabled.

## Install or update

Unzip the download and drag **FS Whats** to Applications. The alpha is signed with Developer ID and has not been notarized. macOS may warn you on first launch. To update through Sparkle, choose **Check for Updates…** from the FS Whats menu bar icon or the application menu.

## [Alpha 10](packaging/release-notes/v0.1.0-alpha.10.md)

- **Connect by URL.** In **Agents & MCP**, enable the local server and copy the URL. Clients on this Mac that support Streamable HTTP and OAuth with dynamic registration can request access directly. Approve the request in FS Whats. Manual Bearer setup remains available.
- **Choose the scope.** New account grants include current and future eligible chats by default. Uncheck any exceptions or turn off future chats for a fixed list. Existing grants keep their scope. Locked conversations remain unavailable.
- **Follow new messages.** A running agent can monitor incoming activity without marking messages as read. Phone numbers, files and local transcription require separate permissions. Check where a client processes your data. Review each proposed reply in FS Whats before sending.
- **Work from the menu bar.** Open settings, change startup at login or check for updates. With background mode enabled, FS Whats stays in the menu bar when you close its window and leaves the Dock.
- **Return to a chat after search.** The controls return to their correct positions. The transcript keeps visible previews during layout changes. Label menus show a color dot beside each name.

[Connection guide and tool list](docs/_guide/agents.md) · [Previous release](packaging/release-notes/v0.1.0-alpha.9.md)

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
The Python 3 runner checks the same 12 GiB free-space reserve at startup
and during the build. It removes the binary and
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

To test the Swift label manager with sample chats and temporary, in-memory edits, run the command below. Close the sheet to try the Swift chat filters and label chips. Right-click any chat and hover over **Labels** to assign or remove a label without switching chats. A checkmark shows each assigned label. Clicking the coloured dots under the chat name opens the same choices directly. To open the header menu on launch, replace `labels-dialog` with `label-menu`.

```sh
scripts/with-build sh -ec 'cargo build --locked --features demo --bin fs-whats && HOME="$FS_WHATS_WORK" CFFIXED_USER_HOME="$FS_WHATS_WORK" "$CARGO_TARGET_DIR/debug/fs-whats" --demo --demo-page labels-dialog'
```

On an unlocked Mac, run `scripts/check-native-demo` to open eight offline
scenes. Each scene must produce a PNG at the expected window size and exit
cleanly. The runner discards the screenshots and temporary profiles.

To sample physical memory for the same demo scenes, run

```sh
scripts/with-build sh -ec 'cargo build --locked --features demo --bin fs-whats && python3 -B scripts/demo-memory.py "$CARGO_TARGET_DIR/debug/fs-whats"'
```

Keep the display unlocked and the demo visible. The last column indicates whether the window was in front at all three checks. Pass two demo executables and `--rounds 2` to alternate the order of the builds. Use `--page label-chips` to measure both rows together. For the native label menu, pass `--page label-menu` and leave the menu open while sampling.

All application builds include the Swift transcript. Use `--demo-page live,shared-contact` to check a live map preview, a pin and Chat and Add actions on a shared contact. Both the app and the demo start in the same AppKit window.

Press Control+2 to focus the conversation. Move between messages with the arrow keys, Page Up, Page Down, Home and End. Shift+F10 opens the current message’s menu. On a Mac keyboard without dedicated navigation keys, use Fn with the arrow keys.

Try the Swift transcript in an offline chat with 5,000 messages. Scroll back, resize the window, select text across messages or right-click a bubble. Use `history-date` instead of `history-spike` to test a jump to a message. Use `history-rich` to try formatting, lists, mentions, web addresses, email and phone actions. Use `history-replies` to test forwarded messages, formatted quotes, reaction menus and call records. Click a quote to jump to the original message or right-click a call to see the available actions. Use `history-media` for local photos, a video, a voice note, a document and a link card. Click the photo and press Escape to check the gallery and return to the chat. Set `FS_WHATS_NATIVE_HISTORY_TEST=viewer` to click a visible photo automatically in the offline demo. Use `--demo-page preview` to open the Swift photo viewer directly. Try zooming, dragging and switching pictures with the arrow keys or the thumbnail strip.

Use `poll-voted` for voting and results, `interactive-actions` for reply, list and copy buttons, and `interactive-media` for a card with a picture. Use `carousel` to review horizontal scrolling, card buttons and photos, or `carousel-pair` for two cards.

Use `history-motion` to try an album, a sticker, a GIF and inline video. Hover over the sticker or GIF to animate it. Scroll up to play the video. Set `FS_WHATS_NATIVE_HISTORY_TEST=motion` in the offline demo to test playback with an idle pointer. Use `history-clips` to test motion photos, stickers with sound and round video notes in the Swift transcript. Try `history-clips,select` for checkboxes, `history-search` for a jump from search results and `history-clips,shortcuts` for a dialog over the same transcript.

Use `video-expanded` and `motion-viewer` to try the Swift gallery with a video and a motion photo. Press Space to pause or resume while the viewer has focus. Press Escape to return to the conversation.

```sh
scripts/with-build sh -ec 'cargo build --locked --features demo --bin fs-whats && HOME="$FS_WHATS_WORK" CFFIXED_USER_HOME="$FS_WHATS_WORK" "$CARGO_TARGET_DIR/debug/fs-whats" --demo --demo-page history-spike --demo-size 1096x781'
```

Run `scripts/demo-memory.py --page history-spike` with the Swift demo executable for the native measurement. Compare two revisions by passing both demo executables.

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
| `core/src/` | The Rust library `fs-whats-core` handles accounts, protocol, storage, media decoding and calls. |
| `src/` | The window host draws the current interface, applies actions and adapts macOS services. |
| `swift/` | Native Swift views and generated UniFFI bindings. All builds use Swift for the transcript, photo and video viewer, filters, label menu and label manager. |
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
