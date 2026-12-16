# FS Whats

<p align="center">
  <strong>WhatsApp, native and fast.</strong><br>
  A lightweight WhatsApp client for Linux, macOS, and Windows.
</p>

<p align="center">
  <a href="https://github.com/gitlares/fs-whatsapp/releases/latest"><strong>Downloads</strong></a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="#link-your-phone">Link your phone</a>
</p>

<p align="center">
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Built_with-Rust-00a884" alt="Built with Rust"></a>
  <a href="https://img.shields.io/badge/Linux_%C2%B7_macOS_%C2%B7_Windows-24292f" alt="Linux, macOS, and Windows"><img src="https://img.shields.io/badge/Linux_%C2%B7_macOS_%C2%B7_Windows-24292f" alt="Linux, macOS, and Windows"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-00a884" alt="MIT license"></a>
</p>

FS Whats is a native desktop WhatsApp client written in Rust with
[egui](https://www.egui.rs) and [fastframe](https://fastframe.dev). It links to
your phone as a companion device through
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) and ships no browser
engine: chats, media, calls, notifications and settings are drawn natively.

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

Requires Rust 1.98 or newer (see `rust-toolchain.toml`).

```sh
git clone https://github.com/gitlares/fs-whatsapp.git
cd fs-whatsapp
cargo build --release
```

To look at the interface without a WhatsApp account:

```sh
cargo run --features demo -- --demo
```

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
| `packaging/` | Installers and package recipes for each platform. |
| `docs/` | The documentation site sources (still branded as ZapFast, to be reworked). |
| `tests/` | Integration tests. |

[AGENTS.md](AGENTS.md) describes the architecture, [DEMO.md](DEMO.md) the demo
pages, and [PACKAGING.md](PACKAGING.md) releases and packages.

## License

FS Whats is released under the [MIT License](LICENSE), the same license as
ZapFast. See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for the licenses of
the bundled assets and dependencies.
