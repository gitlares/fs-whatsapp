# Product

## Users and purpose

FS Whats serves people reading and sending WhatsApp messages on Linux, macOS,
and Windows. It is a small native companion client built with Rust and egui.
The conversation is the primary workspace, with chats beside it and a composer
below it.

## Product character

Native, familiar, restrained. Preserve the existing interface, fonts, local
themes, and platform behaviour. WhatsApp Web is the supplied reference for
interactive message anatomy: media, readable text, message metadata, then
separated action rows.

## Design principles

- Keep messages readable and the composer immediately available.
- Use existing shared controls and theme colours consistently.
- Make working actions and unavailable actions distinguishable. Reply buttons
  send immediately, lists open dialogs with grouped choices, and copy-code actions stay local.
  Carousels keep independent cards in a horizontal strip. Poll results disclose
  known voters and vote times, preserving incomplete-history notices.
  Disable only unsupported actions or replies blocked by connection, chat
  permissions, or an in-flight send.
- Preserve selection, copying, emoji, links, and narrow-window usability.
- Validate screenshots with synthetic offline content only.

## Boundaries and accessibility

No browser engine, hosted backend, telemetry, or FS Whats-operated account system.
WhatsApp only: no other networks or protocols (Matrix, Signal, Telegram) and no bridges to them.
The optional [local MCP server](docs/_guide/agents.md) supports personal
agents with explicit grants. Every reply requires owner review.
The owner can schedule their own messages in the app, one chat at a time.
Bulk messages, and agent replies that are scheduled or unattended, remain out of scope.
Several WhatsApp accounts may be linked locally. Current feature limitations
are not permanent exclusions; see the product boundaries in [AGENTS.md](AGENTS.md#product-boundaries).
Avoid decorative dashboards and extra nested cards inside message bubbles.
Retain keyboard operation, zoom, text selection, and light and dark themes.
No additional accessibility certification target is specified by the project.
