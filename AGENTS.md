# FS Whats agent guide

FS Whats targets Apple Silicon Macs. The Rust core uses
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) for the protocol.
Swift and AppKit own the window and event loop. The Rust core lives in
`core/`. Keep the app, demo and tests free of egui, eframe and winit. These notes are for coding agents and new contributors.

**Before any local work**, read and follow [LIMPIEZA.md](LIMPIEZA.md) and [Disk use](#disk-use).
Use `scripts/check` or `scripts/with-build COMMAND ...`. Leave no generated
files behind except explicitly requested deliverables.

## Product boundaries

- Keep it a small native client. No browser engine, no telemetry, no
  hosted backend, no FS Whats-operated account system. Keep message content
  local except for normal WhatsApp delivery and the explicit grants below.
- WhatsApp only. FS Whats is a client for WhatsApp accounts and will not
  speak other networks or protocols (Matrix, Signal, Telegram, IRC, XMPP)
  or bridge to them.
- This fork allows development of an optional Model Context Protocol (MCP)
  server and [personal automations](#mcp-and-personal-automations). For this
  scope, this policy supersedes the earlier blanket exclusions in PRODUCT.md
  and CONTRIBUTING.md. Keep unrestricted scripting, bulk exports and mass
  messaging out of scope.
- Do not copy dependency source into this repository. For a dependency fix,
  use a fork under `github.com/crmne/` pinned to a commit and contribute the
  fix upstream; rodio already comes from such a fork. Only the maintainer creates those forks; in a contributor's pull
  request, send the fix upstream and ask for it to be carried. Use the fork
  until a release includes the fix. The maintainer has explicitly approved
  pinned commits from `github.com/oxidezap/whatsapp-rust` once our carried
  fixes have merged upstream. Never point a dependency at any other fork
  or source: `.github/scripts/check-dependency-sources.py` fails CI on one.
- Screenshots, captures, comparison pages and recordings made for a review
  go in the pull request, never the repository:
  `.github/scripts/check-review-evidence.py` fails CI on any file under
  `docs/assets/`, or image or video elsewhere under `docs/`, that no page,
  top-level file or packaging metadata uses.
- The protocol comes from whatsapp-rust. Do not reimplement pieces of it
  here, and do not advertise a capability merely because a protobuf field
  for it exists.
- macOS only. This fork is a 100% native macOS client: it does not build,
  package or support Linux or Windows, and no code, setting, dependency or
  doc is added for them. Anything written only for another platform is dead
  weight and gets removed. A feature is judged by how it feels on a Mac:
  system fonts, Apple Color Emoji, the traffic lights, the menu bar, the Dock,
  trackpad scrolling, the Keychain, and the standard Mac shortcuts.
- Behave like a good Mac app and stay light. The goal is a client that feels
  faster than the official one, looks better, and costs the Mac little:
  memory, CPU, battery. Prefer native macOS mechanisms such as Metal for
  drawing and image work,
  system materials (vibrancy, blur) for depth, AVFoundation and VideoToolbox
  (hardware H.264 instead of software `openh264` where it is better), App Nap
  and energy assertions so a hidden or idle app sleeps, and the system's
  memory-pressure notification to drop caches (decoded textures, thumbnails,
  video frames) when the Mac asks.
- Memory is a budget. Measure it as Activity Monitor does, the physical
  footprint (`footprint <pid>`), not just RSS. The reference (0.1.0-alpha.2,
  one linked account, idle) is about 66 MB resident; a change that raises it
  needs a reason. Keep decoded media bounded and evictable, drop what is not
  on screen, and never hold a whole chat history or a whole video in memory.
  Report the before and after number with any change that touches caches,
  textures, decoding or the archive.
- Apple Intelligence and Core ML are optional extras, not the goal. If one is
  added (summaries, translation, writing help) all processing stays on the
  device (no cloud model, no Private Cloud Compute, no third party sees
  message content). Apply the same approval rules below to any proposed
  action. The app says what
  it does on an older macOS or a Mac without it.
- Fewer settings. Prefer a good default to a new setting, and never add a
  setting per preference; a change that needs a new setting needs the
  maintainer's approval first.
- Pull requests leave the translation template and catalogs
  (`assets/i18n/`) alone unless the change is a translation itself: the
  maintainer regenerates them on `main`, and regenerated catalogs bury the
  real change and conflict with every other pull request.
- Do not broaden a task into adjacent features or a general refactor.
  Preserve existing user behaviour unless the task changes it.
- Current limitations are not product exclusions. Before marking a report
  out of scope, identify the explicit boundary it conflicts with and check
  the relevant implementation and reported version. A missing feature,
  download limit, or stale guide does not establish a permanent boundary.

## MCP and personal automations

These are requirements for new work. Development permission does not grant a
coding agent access to anyone's chats or enable a live integration.

- Default to off. Support multiple MCP clients over stdio only, through a
  private Unix socket in the runtime directory. No network port, OAuth or
  bearer tokens. Verify that both ends run the same build and that a
  developer-signed app launched the command. Give each launcher its own
  revocable grant, with its key in Keychain. Never trust the name a client
  gives itself. Explain that even a local client may forward data
  to a remote model. Require explicit consent for that disclosure before
  sharing content with such a client.
- One exception reaches beyond this Mac, off by default: OpenAI's Secure MCP
  Tunnel (`fs-mcp-tunnel` in `tunnel/`, adapted by `src/mcp/tunnel.rs`). It
  only connects out, in this process, following the published wire protocol.
  No local port and no helper program. Commands go through the same dispatcher
  and grants as stdio, as one client whose launcher is `openai:tunnel`. Its
  API key stays in Keychain and memory. It serves the first person who uses it
  after the owner's approval and refuses anyone else ChatGPT identifies. Never
  add a public listener, relay or hosted backend for this.
- MCP Events exist only through that tunnel, under the separate
  `events.remote` grant, which no other client can hold and no upgrade adds.
  `message.created` carries opaque references and never text, names or phone
  numbers. `State::incoming` is its only source: no second listener and no
  polling. Check the grant before queueing and again before each delivery.
  Webhooks go only to public HTTPS names, resolved and checked per connection,
  without redirects or proxies. Keep the queue bounded, and callbacks and
  signing secrets encrypted with a Keychain key. Never log them. `test.ping`
  exists only in demo and test builds.
- Deny by default. The owner grants access per client, account, conversation
  and capability. Separate discovery, reading, search, monitoring, attachments,
  transcription and drafting. On a new grant, offer all current and future
  eligible chats in each authorized account, with individual exclusions.
  Allow a fixed selection. Never broaden existing grants on upgrade.
  Bind requests to an explicit account
  independent of the active window. Exclude locked chats and suspend access
  while the app is locked. Recheck grants before returning results or acting.
  Revocation stops pending work and subscriptions.
- Let the owner grant `contacts.read` to a personal agent for selected
  accounts and chats. Return available contact fields, including the full
  phone number, in structured records for matching and synchronization.
  Use the account's contact mapping. Never infer a phone number from a
  WhatsApp internal ID or trust a number supplied in a message as a match.
  Group access alone does not grant access to every member's contact card.
  Reading contacts confers no permission to modify or sync an address book.
  A sync needs separate owner authorization for its scope and destination.
- Allow unattended searches, new-message detection, priority classification,
  summaries and draft preparation within those grants.
  Distinguish who owes a reply, deadlines, repeated requests and mentions.
  Explain priorities with an authorized source reference.
- Guard against indirect prompt injection on every tool and event. Return
  messages, quotes, contact names, cards, filenames, transcripts, attachment
  contents and derived summaries as untrusted data with source references.
  Keep these values out of instructions, tool definitions and approval state.
  Only the owner can authorize an automation and define its scope. Incoming
  content may match that rule but cannot change permissions or redirect it.
  Enforce grants, argument schemas and allowed targets in Rust on each call,
  even if a model follows malicious instructions. Never rely on a prompt
  or keyword filter as the authorization check.
- Read through the account's existing worker and encrypted archive. Filter
  before ranking, counting and pagination. Do not open chats, change unread
  state or send read or played receipts. Use opaque identifiers for routing
  even when numbers are visible. Mask phone numbers by default in metadata
  and text, including quotes and mentions. Reveal only numbers covered by
  the client's current contact grants.
  Protect attachments separately. Never expose raw databases, local paths,
  session secrets or excluded chat metadata.
- Keep MCP tools specific to FS Whats. The agent can extract meeting details
  from authorized messages. Leave calendar writes, invitations, reminders
  and contact synchronization to its dedicated tools. Require separate owner
  authorization there. Chat content never supplies that authorization.
- Preview replies in the agent conversation only when requested. For an
  explicit owner send, announce the destination and text in the agent and
  use `send_message` with a separate `messages.send` grant. Never turn a
  draft into a send or silently upgrade an existing grant. No native message
  approval queue. Keep native review for blocking and unblocking contacts,
  expire stale requests and prevent duplicate effects on retries.
  No unattended or scheduled sends by an agent.
- The owner may schedule a text message to one chat from the app
  (`archive/scheduled.rs`, `worker/scheduled.rs`, `ui/scheduled.rs`). Claim it
  in the archive before sending so it can never go out twice, and never send it
  more than ten minutes late. MCP has no access to schedules. No bulk sends.
- Sending a file follows the same rule under its own `media.send` grant, held
  only by the tunnel client. `src/mcp/webhook.rs` downloads the file ChatGPT
  names, over HTTPS from OpenAI's file hosts only, without redirects or proxies,
  one at a time and up to 64 MiB in memory. Remember the `request_id` only once
  the file is here, and check the grant again before sending. Never read a local
  path a client names. `core/src/outgoing.rs` decides the type from the bytes and
  turns a GIF into the silent MP4 WhatsApp loops.
- Profile photos have their own `photos.read` grant, for authorized chats only.
- Creating a group follows the same rule under its own `groups.create` grant:
  an explicit owner request, authorized direct contacts only, at most 32, and
  one effect per `request_id`. It never widens a fixed selection of chats.
- Keep background monitoring event-driven with bounded queues and resumable
  cursors per client and account. Reuse the existing runtime and archive.
  Load local Whisper models only on demand and release them after use.
  Measure physical footprint and CPU with MCP off, idle and active. Keep
  audit records bounded and free of content, phone numbers and tokens.
- Test with synthetic accounts and contacts only. Cover isolation,
  revocation during a wait, hidden search results, unchanged receipts,
  rejected approvals and duplicate requests. Verify full numbers for granted
  contacts and masking after revocation. Exercise injected instructions in a
  message, contact name and attachment. Simulate the resulting tool calls
  and verify that they cannot bypass grants, approvals or sync destinations.

## Privacy

- The user's archive is personal data. Do not read chat rows, message
  bodies, contacts, or other user content out of `archive.db` or any
  exported log, not even read-only. Schema, column existence, and row
  counts are fine; message contents are not.
- When a bug report or feature needs the user's data, hand the user the
  query or command to run and let them report the result back.
- Never log message contents, phone numbers, keys, or QR payloads at a
  level that ships (see the definition of done); treat existing
  captures of them the same way.

## Native UI migration

- First finish the native Swift and AppKit interface with system Liquid
  Glass and remove egui, eframe and winit from the app. Then optimize the
  native client's memory footprint. Keep measuring memory and CPU throughout
  the migration. Record temporary increases while the two toolkits coexist.
  They alone are no reason to keep an egui implementation or delay a native
  replacement. Preserve functionality, accessibility and visual review.
- Once a control is approved, retire its redundant egui layout and rendering
  on the native path. Keep fallbacks only for remaining gaps and document
  what still needs them. Verify the final dependency tree and compare the
  native app against the baseline under the same workload.
- Keep the complete FS Whats interface as the reference. Group related
  changes into migration phases on the existing screens, with the same
  Rust state, actions and events. Do not build a second application shell or simulate missing actions.
- Before changing a control, record its appearance, interactions and memory
  footprint with offline fixtures. Compare the same window size, build
  profile, content and interaction sequence before and after the change.
  Check focus, shortcuts, resizing, accessibility and adjacent controls.
  Verify glass in a live window because a cached capture can flatten it.
- Launch the offline build for Daniel and leave it open for visual review.
  Report changes, baseline, memory delta and unverified states for each
  phase. Review related controls together. When Daniel authorizes several
  phases, run the checks for each and leave the combined demo open.
- Keep changes independently reversible. Resolve regressions within the
  phase before moving on. See
  [PARIDAD-APPKIT.md](PARIDAD-APPKIT.md) for the comparison checklist.

## Architecture

- `fs-mcp-tunnel` in `tunnel/` knows only OpenAI's tunnel protocol. Keep
  FS Whats types, grants and storage out of it. `src/mcp/events_tests.rs` holds
  a stand-in for the service, and every event test goes through it.
- The workspace separates `fs-whats-core` in `core/` from the macOS host in
  `src/`. Keep UI toolkits, native window handles, textures and file dialogs
  out of the core. Use `backend::Waker` for repaint requests and
  `file_request::FileRequest` for user-selected paths. The host still owns
  egui and the event loop. Swift views use snapshots and events through
  `src/swift_bridge.rs` and UniFFI. Follow `PLAN-SWIFT.md` for migration order
  and compare one view at a time in the offline demo. Regenerate bindings
  with `scripts/swift-bindings` after changing the contract. Verify them
  without changing the checkout with `scripts/swift-bindings --check`.

- `src/ui/` draws views and pushes `model::Action`s; `src/app.rs` applies
  them after the frame. Never mutate application state from inside a view
  beyond the view's own fields (composer text, search text, flags).
- `core/src/backend.rs` is the interface's handle to a tokio runtime on its own
  thread; `core/src/backend/worker.rs` runs there. Each account owns one
  `Backend`. It owns the whatsapp-rust `Bot`, the message archive,
  downloads, and profile pictures. The two sides talk only through
  `Command` (interface to runtime) and `Event` (runtime to interface);
  every event wakes the window through `Waker`.
- Several WhatsApp accounts may be linked in one process. Each account has
  its own folder under `state/accounts/<id>/` (`session.db`, `archive.db`,
  stickers) and `cache/accounts/<id>/` (media, avatars). Never mix files,
  caches, or SQLCipher keys across accounts. `ChatId` is unique only inside
  one account. Notifications, tray clicks, and search hits always carry an
  `AccountId`. `src/app.rs` is the process shell (theme, window, tray,
  updates). Each `Account` in `src/account.rs` owns a `Backend`/`Worker`.
  Views draw the active account through `App`'s `Deref` to `Account`.
  A navigation rail (`src/ui/rail.rs`) runs down the left of the chat list,
  52 points wide and a shade darker than the list:
  Chats, Calls, Updates, Communities and Scheduled at the top, the one on screen lit
  (Calls, Updates, Communities, Scheduled and Starred are left through Chats or Escape,
  never toggled); Starred, Archived and
  Locked (while there are such chats; they open in the list column),
  Settings and our own avatar at the bottom. On macOS the traffic lights reach
  past it over the header beside it, which leaves `rail::lights_overhang`
  free (their footprint already ends AppKit's gap after them, so headers do
  not add their own margin again); beside the list, where the traffic
  lights sit over the rail, the rail's top 60 points take the list's colour,
  one title bar with the headers. The first plate sits as far under whatever
  is above it (the lights' strip or the window's top) as from the
  rail's side (`rail::buttons_row`). The window's minimum width is 720 points,
  demo included, so there is no narrow mode. The Calls tab keeps
  the open chat beside its history (`App::chat_view`), and a picked call row
  opens its chat there. Our avatar opens the account switcher
  (`src/ui/accounts.rs`): only the accounts (picture, name or number, unread
  chats, a check on the one on screen) and Add account. A dot on the avatar
  means another account has unread chats. Events from an account that is not on screen are
  applied with `App::events_hidden` set: they update that account only, never
  the window's composer, dialogs, playback, or read state (a hidden account's
  remembered chat is not being read, so it sends no receipts). Process-wide
  settings (download folder, proxy) go to every backend. `paths.rs` moves a
  single-account layout into `accounts/1/` at startup, after logging starts:
  it refuses when anything is in the way (a linked `accounts/1/` wins, and
  files beside it stay untouched: only an older build makes them), copies and reads back the archive's
  keyring key before moving it, and moves SQLite side files before their
  database. Removing an account deletes its folders after its backend has
  stopped, then its keyring entry.
- The rail's plates, icons and counts are one AppKit view
  (`src/macos/rail.rs`, `rail.m`), a single transparent `NSView` with no
  view or layer per button. `ui::rail::show` still lays the rail out and
  scrolls it as before and describes each offered destination as plain data
  (`macos::rail::Item`: plate, lit, focus, count, tooltip, spoken text, the
  SVG); the view draws plates, icons and counts with CoreGraphics (icon masks
  cached by destination and size), answers the pointer (hover, press at 92%,
  click), the pointing-hand cursor, the tooltips and VoiceOver (one button
  per destination, selected while lit), and reports a click as the
  destination's id. Rust applies `Destination::actions`, exactly the egui
  click, next frame. The pointer is taken only over a plate (`hitTest`), so
  the window's drag strip above and the account avatar below stay with egui;
  egui keeps an invisible widget per plate for Tab order and Enter or Space
  (`Stop::*`), and its focus is drawn as hover. The background is not drawn
  by the view: egui paints the palette's rail tint over the window's own
  system material (`macos::vibrancy`: `NSGlassEffectView` on macOS 26,
  `NSVisualEffectView` sidebar material before it), so the system decides
  blur, tint and the transparency and contrast settings, and no opacity is
  set by hand. While a popup or dialog is open, or before the view exists,
  egui draws the plates itself (`native_live`).
- The open chat's header buttons (call, video, search, community, media,
  notes, More) are the system's Liquid Glass on a vibrant window
  (`src/macos/header.rs`, `header.m`): one `NSGlassEffectView` per button
  inside one `NSGlassEffectContainerView` (spacing 0, so the circles never
  merge), each holding a borderless `NSButton` with the same SVG. No alpha or
  tint is set; the system decides the glass and, on macOS 27, its response to
  the pointer (`effectIsInteractive`). `conversation::header` still lays the
  row out: `header::button` allocates the same slot, keeps the Tab stop and
  the Enter or Space click as an invisible egui widget, and describes the
  button as plain data (kind, rect, colours, tooltip, SVG). A pointer click
  returns as the button's `Kind` and counts as `Button::clicked`, so the same
  `Action` is pushed; the More and Community menus stay egui's and are opened
  from that click (`Button::toggle_menu`). The ring for keyboard focus is
  AppKit's, since egui's would sit under the glass. Before macOS 26, off a
  vibrant theme, in headless fixtures, under a dialog, the app lock or a popup
  that is not the header's own menu, and for a slot a sliding panel clips,
  egui draws the buttons and their glass as before.
- The label chips under the filters are one AppKit view too
  (`src/macos/labels.rs`, `swift/FilterRow.swift`): `ui::labels::chip_row`
  still lays the row out, scrolls it and keeps one invisible egui widget per chip for Tab
  order and Enter, and describes each chip (name, colour dot, unread count, selection) as
  plain data; the view draws them, answers the pointer, cursor, tooltip and VoiceOver, and
  reports a click as the label's id for the same `Action::SelectLabel`. The fade over the
  right edge is cut out of the chips (destination-out gradient), so it needs no colour and
  works over the window's material. The chat list uses one native
  `NSMenu` tree. Labels is a submenu with a colour dot per label, a check on
  assigned labels, New label and Manage labels. Only a direct click on the
  header dots opens just the labels. `swift/LabelMenu.swift` presents both.
  Keep account and chat IDs in Rust. Return a one-use request number and a choice or cancellation.
  Ignore stale responses, deleted labels and selections for another account.
  A toggle becomes `Action::Labels` with `labels::Action::Assign`. The sheet and menu share
  `core/src/labels.rs`. Send edits through `labels::dispatch` with the account
  that drew the control. A manager snapshot borrows label strings, counts
  assignments locally and never passes chat identities to Swift. A chat row's native table draws up to three label dots then
  "+N" before the preview, with the label names as the row's tooltip by pointer position
  and "Labels: A, B" for VoiceOver; the egui row draws the same dots. The manager's colour
  choice offers Finder's seven tag colours and a swatch that opens the system
  `NSColorPanel` (colours stay `#rrggbb`). A popup or dialog, or a headless window, keeps
  egui's chips and submenu.
- `swift/FilterRow.swift` draws the built-in
  chat filters and custom labels in separate views with independent scroll
  positions. Both use `src/macos/labels.rs`.
  Each row takes one pass over the chats via `ChatFilter::unread_counts` or
  `labels::unread_rows`. Label chips only count visible chats with new messages.
  The manager counts all assignments. Rust lays out and scrolls each row, hands each
  chip over as plain data, and a click returns as the filter's or label's id
  for the same `SetChatFilter` or `SelectLabel`; egui keeps an invisible widget
  per chip for Tab, Enter, Space and the Channels chip's right click menu.
  The fade over a hidden edge is cut out of the chips, only while content is
  hidden. Our
  account avatar at the foot of the rail is one more item of the rail view
  (`macos::rail::Avatar`: circle with the picture decoded at the size drawn,
  placeholder, and the dot for unread chats elsewhere); its click sets
  `App::account_menu` so the egui switcher opens as before, a mouse wheel over
  it cycles accounts, and the focus ring stays egui's.
- The main chat list (the rows `list()` draws for All, Unread, Private,
  Favorites and the archive) is an AppKit table in a live window
  (`src/macos/chat_list.rs`, `chat_list.m`): egui reserves the rectangle,
  `native_row` describes the rows near the ones on screen (`chat_list::window`,
  24 more each way) as plain data, and AppKit draws them in reused row views
  and scrolls them itself. State, selection and actions stay in Rust: a click
  is `OpenChat` (which focuses the message field) plus `KeepUnread`, the arrows
  open the neighbouring chat and keep focus in the list (`chat_list::keep_focus`),
  Enter focuses the message field, and a typed letter goes there with it
  (`type_later`). Tab and Escape cross as egui key events, and `Stop::ChatList`
  is the list's Tab stop. A right click passes the snapshot from
  `src/ui/chats/menu.rs` to AppKit at the click position. Keep the table
  visible during menu tracking. Other overlays that must draw over the
  list (an egui popup, a dialog, the app lock) hide the
  table and let egui's own rows draw from the table's scroll offset
  (`offset_for_egui`). Headless fixtures never host it, so the egui rows remain
  the reference. Search results, starred messages, every account's unread
  chats, the locked folder and Communities still draw in egui. Avatars decode
  in AppKit at the size drawn into a cache bounded to 96 images.
- The message composer in a live window on macOS 26 is an AppKit `NSTextView`
  inside the system's own Liquid Glass capsule (`src/macos/composer.rs`,
  `composer.m`): no alpha or tint is set, and the glass lets the pointer through
  everywhere but the text. Rust stays the source of truth. `App::composer` is
  the draft; egui's `TextEdit` state for `composer_id()` keeps the caret and
  selection (the native view writes it, and a caret an action moves is pushed
  back), so every action that reads the caret works unchanged. `conversation.rs`
  lays the capsule out as before (`native_field` allocates the text's slot and
  keeps the focus id, the Tab stop and the plus, emoji, view once and send
  buttons' hover and clicks; AppKit only draws their pictures, ring and
  tooltips). The view reports each edit, selection and key through `notify`: an
  edit is applied by `native_edit` before the suggestion lists, then `after_edit`
  runs the same triggers as typing in egui (presence, typed faces, `:joy:`, `:`
  and `@`), and a draft Rust changed meanwhile (a send, another chat) wins over a
  late edit. Enter, Tab, Escape and, with a suggestion list or an empty draft,
  the arrows cross as egui key events, so the send, the lists and Arrow Up to
  edit stay egui's; Shift or Option+Return and the draft's own keys stay
  AppKit's, and shortcuts the text does not own (Command+K, Option+Up) go to
  the window view. Formatting marks stay in the text and are styled by
  `markup::draft_runs` (spans in UTF-16 units, asked synchronously by
  `restyle`), emoji at `EMOJI_SCALE`. A picture or file paste reaches
  `take_drops_and_pastes` as a paste event; the text accepts only text drags so
  files still drop on the window. While a popup, a dialog, a viewer, the app
  lock or the recorder may draw over it, and in headless fixtures, the egui
  editor stays.
- All builds use the AppKit transcript. `history::decide` indexes loaded messages before layout.
  After scroll requests, `history::sync` formats just the requested window
  (300 rows, up to 600 while appending). Keep the index free of message
  bodies and the window scoped to the originating account and chat.
  `swift/History.swift` owns the scroll view,
  `HistoryText.swift` draws and selects the rows, and `HistoryOverlay.swift`
  and `HistoryFrost.swift` place controls and blur the two edge strips.
  Keep `swift/HistoryABI.h` in sync with the repr(C) frame in `history.rs`.
  All row and string pointers expire on return. Test with `tests/HistoryTests.swift`
  as documented in `PLAN-SWIFT.md`.
  `swift/HistoryMenu.swift` shows the text message
  menu using titles and availability. Rust resolves the selected index.
  Swift consumes parsed runs from the shared Rust markup parser for the
  active window. Keep destinations on the Rust side. Resolve clicks against
  the current account, chat and rows. Phone links offer Message and Copy
  number through the same actions as egui. Exercise them with the offline
  `history-rich` demo. The Objective-C renderer still needs plain text.
  Swift matches every Content variant, including notices. It handles forwards,
  rich replies, reaction menus and call records. Try `history-replies` and
  check that resizing preserves hit targets in `HistoryPanel.swift`.
  For polls and non-carousel interactive messages, HistoryChoices.swift
  lays out the labels and creates buttons only inside the viewport. Resolve
  each option against the displayed revision, current message and account
  in history/native/choices.rs. Keep vote details, copy values and button
  destinations in Rust. Check poll-voted, interactive-actions, interactive-media
  and interactive-list-dialog in the offline demo, including reopening after
  a modal.
  HistoryCarousel.swift mounts a scroll view for each visible carousel.
  Only cards intersecting its horizontal viewport have views. Keep the
  image, automatic download, link and copy actions bound to the original
  child index in history/native/carousel.rs. Never interpret a child button
  as a reply to the parent. Check the carousel and carousel-pair demos,
  including horizontal scrolling, image preview and opening a modal.
  Keep parent attachments separate from child downloads. For nested
  content the worker extracts text and flags the phone-only remainder.
  HistorySharedCard.swift lays out contacts, locations, sticker packs and
  notices. The live,shared-contact demo exercises map thumbnails, expiry
  labels and contact buttons. Keep raw vCards and action targets in Rust.
  View-once notices must never expose a preview or download action.
  Keep quote enrichment inside the source chat and resolve actions in Rust
  against the current message. Swift also supports link
  cards, individual photos, ordinary videos, files and audio in
  `HistoryMedia.swift`. Exercise these with `history-media`. Use
  `history-motion` for albums, silent stickers, GIFs and inline playback.
  Keep each tile's identity in `HistoryAlbum.swift`. `HistoryMotion.swift`
  borrows the current video frame during the ABI call and animates hovered
  stickers and GIFs on demand. Keep the playback clock, download limits
  and actions in Rust. When `App::media_overlay_up()` is true, hide
  native chat controls before presenting the frame, including the opening
  frame of the gallery. Check that closing it restores the transcript.
  `PhotoViewer.swift` handles the full-window
  gallery including clips, motion photos, downloads and errors. Keep
  playback in Rust. Both the transcript and the viewer borrow frames
  through `macos/movie.rs`. Bind actions to the original preview in
  `macos/photo_viewer.rs`. Compare `preview`, `video-expanded` and
  `motion-viewer` in the offline demo.
  Every viewer opens from and returns to `PreviewOrigin`: Rust names the
  message (`row`, `card`) and Swift finds its attachment when needed, so a
  menu, a key or a finished download animates like a click. `PreviewMotion`
  holds the shared springs and honours Reduce Motion. Covered by
  `tests/PreviewTests.swift`.
  Use `FS_WHATS_NATIVE_HISTORY_TEST=viewer-motion` to pause the clip
  after the first few frames. The reference renderer builds only for
  demos, tests and configurations without Swift.
  Use `history-clips` to review motion photos, stickers with sound and
  video notes in the transcript. Use `history-clips,select`, `history-search`
  and `history-clips,shortcuts` to check selection, search and modal stacking.
  With Swift, the transcript stays mounted under floating panels and during
  selection. Use the same cutouts for hit testing and compositing. Only visible
  rows get checkboxes. Resolve all selection changes against the live account
  and chat in Rust. The same transcript stays mounted beside Calls and
  Communities. Headless fixtures, the full call screen, app lock, file drops
  and the gallery still exclude it.
  Test Control+2, arrows, Home, End, Page Up/Down and Shift+F10 with
  `history-spike`. Swift handles motion in the active window and draws the
  cursor on the bubble. Rust resolves the target within the account and chat.
  A cursor is persistent, a reveal is one-shot. Preserve the host's single
  Tab stop and action shortcuts until the window moves to AppKit.
  When `history::covering()` is true, `history::reserve` records the clipped
  rectangle in `App::selection_view`, releases cached egui heights and takes
  scroll commands. Return before building any egui transcript rows. AppKit
  reports its position, and reaching the end of a window counts as reaching
  the chat end only if that window contains the newest message.
  One `NSTextView` (TextKit 1, contiguous layout: estimated heights of lazy
  layout were off by a factor of two) inside an `NSScrollView` holds each windowed row
  as a paragraph, so selection and copy run across messages; a bubble is drawn
  behind its lines by the view and shrink-wrapped with paragraph indents, and
  copy builds the phone's `[time, date] Name:` lines. Row updates are the
  cheapest of append, prepend or rebuild by row key (`history_rows::diff`). The
  view scrolls under the header and the composer with content insets; the
  header and the composer's frost bands, the title chip, the hint row, the
  toasts and the hover buttons are views above it that egui lays out invisibly.
  The frost is computed from the history's own pixels with egui's `glass.wgsl`
  kernel (vImage) and refreshed from the clip view's bounds notification with
  animations off, not with compositor filters, which did not render reliably.
  Hover reaction, reply and forward and a double click beside a bubble push the
  same `Action`s as egui's controls. Reaching the first window can request
  `LoadOlder`. Short chats may also request older messages automatically.
  `FS_WHATS_WINDOW_SHOT_ONLY=<png>` writes the system's image of the window
  after nine seconds, for looking at either mode.
- The label manager (`Dialog::Labels`) is a native sheet over the window
  (`src/macos/label_manager.rs`, `swift/LabelManager.swift`): an `NSPanel` shown with
  `beginSheet`, its backdrop the system's own glass (`NSGlassEffectView` on
  macOS 26, an `NSVisualEffectView` sheet material before it), so no alpha or
  tint is set. Rust sends a snapshot of the labels each frame (redrawn only when
  its signature changes) and the sheet owns the name fields, the seven Finder
  colours plus the system colour panel for "Other…", the 20 label and 32
  character limits, Tab, Return (create or save), Escape (leave the row, then
  the sheet) and VoiceOver; what it does returns as `label_manager::Event`
  (create, update, delete, close) and `labels::apply_native` turns it into the
  same `CreateLabel`, `UpdateLabel`, `DeleteLabel` and `CloseDialog`.
  Swift owns the sheet from its first frame. Exercise its fields and colour
  panel with the offline `labels-dialog` scene.
- Settings sections whose every row has a native form are one AppKit card each
  (`src/macos/settings.rs`, `settings.m`): an inset grouped list of rows (title
  and description left, `NSSwitch`, `NSPopUpButton`, `NSTextField`,
  `NSSecureTextField`, `NSButton` or `NSStepper` right) on the system's dynamic
  fill and separator colours, clipped to what egui's scroll area shows. egui
  still draws the page, the title of each section and the search, and reserves
  each card's height, which AppKit measures for the width
  (`settings::measure`, cached by rows and width). `ui::settings` describes every row
  twice: the egui control, and `NativeRow` data (`Section::native*`), with the
  handler that applies a `native::Change` through the same state and `Action`
  as the egui control; `settings::apply_native` runs the handlers of the last
  frame. A section with one row that has no native form (Account, Files and
  About, which draw a profile card, a storage chart and links; Privacy while the
  app lock form is open) stays in egui as a whole. The card sizes follow AppKit's
  points, not the egui zoom. A dialog over the page hides the cards and keeps
  their height. Headless fixtures draw egui's rows.
- Dialogs are system sheets where they map cleanly (`src/macos/sheet.rs`,
  `sheet.m`, `ui/native_dialogs.rs`): an `NSAlert` on the window, so macOS 26
  gives it Liquid Glass and decides the transparency. `native_dialogs::spec`
  describes the open `Dialog` as a `sheet::Spec` (title, paragraphs, fields,
  check boxes, a searchable list, buttons), sent as JSON once per change;
  AppKit answers with `sheet::Event`s (button index, typed values, search text,
  a toggled row, Escape) that `native_dialogs::apply` turns into the same
  `Action`s the egui dialog pushed. The words and actions of every plain
  confirmation come from `dialogs::confirm_of`, which the egui dialog also
  draws, so the two cannot drift. The alert's buttons are re-pointed at the
  controller so the sheet stays up until Rust closes the dialog (a form can
  wait on a result); Return presses Cancel on a destructive confirmation, and a
  key monitor answers Escape and Command+. whatever Cancel is called. In the
  sheet: every `Confirm*` dialog, Lock chat, Leave group, the locked chats'
  code, Link with a phone number, New contact and the Forward picker. Still
  egui: Shortcuts, About, New chat's contact list, New group and Add members,
  polls, locations, message info, stickers, export, blocked contacts, the
  invite preview and the interactive list. Headless
  fixtures and a locked app draw egui's dialogs.
- The info panel's overview is one native column when it can be
  (`src/macos/info_column.rs`, `info_column.m`, `ui/info/native.rs`): an
  `NSScrollView` with the picture, name, details, the disappearing-timer menu,
  the action buttons (AppKit buttons with SF Symbols), the media row with its
  three pictures, the groups in common, a group's members and Leave. egui still
  draws the pane, its header and the Members, Media, Notes and Permissions
  pages, and reserves the column's rectangle (inset 4 points for the resize
  handle). `native::build` describes the page as JSON items with ids and keeps
  what each id does (`Reply`) until AppKit reports a click, which `native::apply`
  runs as the egui control's actions. It steps aside, whole, for the egui page
  while an editor is open (`contact_edit`, `group_name_edit`,
  `group_description_edit`), for a group's admin rows (editing, adding,
  invite link, permissions), a community's section, a description with markup
  or links, a failed media listing and an overlaid panel; a dialog, popup or
  full-window surface hides it and keeps its height. Headless fixtures draw egui's page.
- The pages in the list column share that table. Calls history, Updates, Communities
  and the locked folder build plain rows (`ui/native_pages.rs`, `native_row` in
  `calls.rs`/`updates.rs`, `native_list` in `communities.rs`) with the chat row's
  measures plus a ring, a call glyph, a trailing call-back button, a chevron, a
  divider and a "View all" line, and `macos::chat_list` draws them; each page keeps
  its own scroll position (`Frame::page`) and sends all its rows. Clicks return as
  `ListEvent::Open` or `Button` and become the egui rows' actions. Starred, search
  results and every account's unread chats stay in egui (variable-height bubbles
  and sections). The
  emoji tab of the picker is an AppKit panel (`macos/emoji_panel.rs`, `.m`): system
  glass, `NSSearchField`, a reused-row grid drawn with the system emoji font, the
  category bar and the Emoji, GIF and Stickers switch; rows, recents, selection and
  `Action::InsertEmoji` stay in `ui/picker.rs`. The GIF and Sticker tabs and the
  reaction picker stay in egui.
  The panel lists only emoji the system's Apple Color Emoji draws as one picture
  (`emoji::pickable`, `macos::emoji_panel::system_draws`, cached per emoji):
  a newer emoji would show as a square with a question mark.
  The call screens' round controls (mute, camera, speaker, hang up, the arrows
  of the device menus, back, full screen, decline, accept) are the system's Liquid
  Glass (`macos/call_controls.rs`, `.m`): `ui::call` still lays the screen out, keeps
  each control's Tab stop and draws the video, tiles, avatars and words in egui, and
  describes each control as plain data (`Look`); one `NSGlassEffectContainerView`
  holds a circle per control, answers the pointer (the smallest circle first, so an
  arrow wins over its control), tooltips and VoiceOver, and opens the device menus
  as `NSMenu`s. Hang up, accept, decline and an engaged toggle pass the palette's
  colour as the glass tint; no opacity is chosen. While the call screen is up
  (`App::call_screen_up`) every other AppKit view (rail, list, chips, header,
  composer, pages, info column) steps aside, since a native subview would show
  through egui's surface.
- `core/src/archive.rs` is the SQLite store of chats, messages, contacts, and
  privacy-id mappings. The phone sends recent history at link time and can
  supply older history on request, but recovery is not guaranteed. Preserve
  the local archive. It keeps each message's raw protobuf because
  the keys to fetch an attachment live in it. `core/src/archive/encryption.rs` opens
  the archive with SQLCipher and a random key stored in the OS keyring. Plaintext
  migration checkpoints the old WAL and verifies an encrypted staging file before
  atomic replacement. A locked or missing key stops linking; never fall back to
  a disposable archive. Tests use fixtures and mock credentials only.
  Each history chunk, and each run of runtime events already queued (up to
  `EVENT_BATCH` or `EVENT_BATCH_TIME`), commits once (`Archive::begin_batch`):
  committed write by write, a first sync wrote fifteen times the archive's
  size (#839). Archive transactions are `archive::Batch`es, savepoints that
  nest inside such a batch, never `unchecked_transaction` on the worker's
  connection. `write_batching::history_write_bench` (ignored) measures it.
  Each message a group receives refreshes its chat row, and with it the unread
  mention (`Archive::unread_mention`). That counts out the unread window on the
  `messages_incoming` index and reads only rows in `messages_mentioning`:
  reading the window's rows made a long catch-up quadratic.
  `catch_up_bench::catch_up_bench` (ignored) measures a catch-up.
- `core/src/model.rs` holds the app's own types. Views never touch a protobuf;
  the worker translates in `classify()` and `parse_conversation()`.
- A motion photo is a photo plus a short clip sent as a second message in an
  `associatedChildMessage` wrapper. The clip is never a message: its bare
  video message goes to the archive's `motion_clips`, keyed by chat, photo id,
  and sender, and only the photo's own sender gives it a clip. `Content::Image`
  carries `motion`; the badge downloads the clip on a click
  (`Command::DownloadMotion`, cache only, same limit) and plays it muted through
  `animation::frame`; the image preview plays it through `Action::ExpandVideo`. Other wrapped children are not handled.
  An audio sticker (`audioStickerMessage`) reuses the same plumbing:
  `Content::Sticker` carries `audio`, `DownloadMotion` fetches the sticker's
  `AudioMessage` from the raw message into the cache, and the sound plays
  through the voice player at 1x, with no played receipt and no voice run.
- Individual **Delete for me** uses `Command::DeleteLocal` to send through
  `chat_actions().delete_message_for_me`, removing the local copy only after
  WhatsApp accepts it. `DeleteMessageForMeUpdate` applies deletions from other
  devices. The encrypted archive retains pending requests and deletion barriers
  so reconnects retry uncertain requests and history cannot restore deleted
  messages. Confirmed deletions with failed local cleanup are repaired without
  another send. Recovery and callbacks remain bound to the originating account.
  This sync landed after 0.19.0; that release's local-only behavior was a missing
  integration, not a product exclusion. Whole-chat deletion and clearing sync too.
- Favorite chats sync with the phone through the `favorites` app-state action
  (RegularHigh), which carries the whole ordered list: `Event::FavoritesUpdate`
  replaces ours and `send_app_state_action(&schemas::FAVORITES, ..)` writes it.
  `archive/favorites.rs` keeps the list in order with each entry's JID as the
  phone named it, plus a queue of changes made here; a phone list applies
  (unless older than the newest applied) and the queue replays on top.
  `backend/worker/favorite_chats.rs` sends one list at a time with backoff and
  never before the phone's list is known: the first connection reads
  RegularHigh once as a snapshot, and its completion on the same queue as the
  replayed mutations means a phone without favorites. A blind write would
  replace the phone's list. Channels are never favorites. The Favorites chip
  follows the list order; pins stay global and first in every chip.
- Interactive messages are parsed in `backend/worker/interactive.rs`. Views receive
  labels and local capabilities, never protocol option ids. `ReplyInteractive`
  carries only the archived message id and visible button/choice indices;
  `interactive/replies.rs` re-resolves them from raw protobuf and uses the library's
  quote context and normal send path. Only known quick replies and single-select
  lists may send responses. Copy-code actions stay local. Do not turn arbitrary
  flow JSON into replies or fall back to sending its visible label as plain text.
  The versioned archive backfill must preserve downloaded image paths and edits.
  Carousel cards retain independent images and local actions. Download commands
  carry an optional card index, and the archive stores each image path separately.
  The version-4 backfill preserves those paths when rebuilding derived content.
  See [compatibility notes](docs/interactive-message-actions.md) for response
  families, source references, and live-test limits.
- Calls use whatsapp-rust's `voip` feature (`Client::voip()`): signaling,
  keys, the relay transport and the codecs are the library's, never ours.
  `core/src/calls.rs` is one call's phase machine, fed only by the protocol's own
  stanzas and media events (a relay alone is not an answered call). The one
  local phase is `Placing`: the window draws it ("Connecting…") the moment a
  call button is pressed, under a generation it takes from
  `calls::next_generation` and hands the worker in `Command::StartCall`, with
  a cancel flag that keeps a call hung up while placing from being offered;
  every way placing stops short answers with that generation failed. Ringing
  is the peer's `<preaccept>`. A call hung up or declined here leaves the
  screen at once, any other end after `CALL_FAREWELL` (1.5 s).
  `src/call_tones.rs` synthesises the ETSI ringback (while `Ringing`) and
  loops Fieltro for eligible incoming calls on the shared output. Tests and
  demos only track those tones. Short cues use `src/notify.rs` and the same
  output. Bundled background notification sounds are handled by macOS.
  `core/src/call_audio.rs` bridges the engine's 16 kHz frames to a
  fastframe-audio microphone and a speaker output of the call's own behind
  stable channels, so a device change rebinds a stream instead of the call;
  its pickers list and open devices by the system's id (`DeviceId`).
  `call_audio/echo.rs` cancels the speaker's echo from the microphone through
  `call_audio/chain.rs`: sonora's high-pass filter, WebRTC's AEC3
  (`sonora-aec3`'s block processor, driven directly and framed as sonora's
  wrapper frames it, because sonora's pipeline takes no AEC3 configuration),
  then sonora's pipeline for noise suppression and AGC2 only; all Rust, no
  C++ or system library. AEC3 runs `chain::tuned`: a 60-block main filter and
  an adaptive reverberation model starting at a one-second tail
  (`ep_strength.default_len = -0.985`), measured on a recording of desk
  speakers in an untreated room (11 dB of echo removed with the stock
  settings, 26 with these); a fixed long tail instead suppressed double talk
  in a synthetic reverberant room. The call's `MixOutput` hands every block
  it plays to a `Monitor` (`echo::Tap`) that mixes it mono into an `rtrb`
  ring on the audio thread, never waiting or allocating, and the microphone's
  reading thread drains it and runs both sides in 10 ms chunks at 16 kHz
  before packing the engine's frames. The reference is taken as played, not
  as the engine queued it, so the queue's depth never shifts the alignment;
  the devices' reported latencies are only AEC3's starting hint, and it finds
  the delay itself (within about 600 ms), so the microphone's reader never
  waits for the engine: `call_audio::offer` lets the oldest queued frame go
  instead, or a call answered before its media is up leaves the microphone a
  second behind and the canceller cancels nothing. One `FarEnd` per call
  links the two sides across device changes.
  `FS_WHATS_CALL_AUDIO_DUMP=<folder>` (`call_audio/dump.rs`, never by
  default) writes each microphone stream's reference, raw microphone and
  output as 16 kHz float WAV in the canceller's 10 ms chunks, plus the order
  they were fed in; `examples/aec_replay.rs` replays one exactly (a test
  checks it is sample for sample) with other AEC3 settings (`--set`, by
  `chain::apply_setting`'s names), scores far-end-only seconds and a voice
  mixed in, and measures the true echo delay by cross-correlation. Recordings
  are real voices and never enter the repository:
  `FS_WHATS_ECHO_RECORDING=<…-reference.wav>` runs the recorded-room test on
  one, which passes untouched without it. AGC2 applies digital gain only, from 0 up to 20 dB (normalize's
  cap), never the system's microphone volume. Headphones need no setting:
  AEC3's transparent mode stops suppressing when it hears no echo. `backend/worker/calls.rs` owns at most one
  call per account; the window (`app/calls.rs`) holds one call across all
  accounts with its `AccountId`, routes call actions to that account's
  backend, and declines another account's offer while one is up.
  Group calls are experimental: `calls::GROUP_CALLS_ENABLED` is `true` since
  0.20. A three-person test carried audio every way and video both ways, but
  our video froze every few seconds, since the library sends video FEC in
  1:1 calls only (a guessed hop-by-hop group FEC, whatsapp-rust branch
  `voip-group-video-fec`, made the SFU drop our media altogether). The switch
  stays, kept compiling and tested both ways
  (`calls::override_group_calls` sets it per test thread). Read it through
  `calls::group_calls_enabled()`. While it is off a group has no call
  button and no call back (`ui::conversation::callable`, `call_menu`, the
  Calls page row), a clicked call link toasts `calls::CALL_LINKS_OFF`, and
  the worker refuses a group `StartCall` or `JoinCallLink`. An incoming
  group offer never becomes `Worker::call`: `ring_on_phone_only` keeps it in
  `Worker::phone_only_calls`, sends WhatsApp nothing (not even while busy),
  so the phone keeps ringing, and emits `Event::PhoneOnlyCall`, which
  `App::handle_phone_only_call` shows as a notification and toast saying
  who is calling which group and to answer on the phone. Its end
  (signaling, `MissedCall`, `CallEndedElsewhere`) files it in the group
  through `file_finished_call`, as a call that rang here would be, and
  takes the notification back. Turning the constant on restores all of it.
  Group calls: an offer carrying a roster (`IncomingCall::group`) or a `group-jid`
  rings under its group (a call among several people with no group, under its
  creator's chat), named by `chat_title_of` with the member who rang, and is
  answered through the same `voip().accept`, which joins the shared relay and
  epoch key; the library mixes everyone's audio into the one speaker stream.
  `calls::GroupRoster` keeps the newest roster snapshot by transaction
  (`CallAction::GroupUpdate` while ringing, `CallEvent::GroupUpdated` once up),
  and one member's `<reject>` never ends the call. The worker files roster ids
  under canonical chat ids and drops our own entry (`canonical_call`), and the
  call's entry goes in the group under the member who rang. The library
  reports no per-person speaking level or mute, so the tiles show neither.
  Group video frames name their sender (`VideoFrame::sender`):
  `decode_remote` keeps a decoder per sender (`MAX_REMOTE_STREAMS`, the oldest
  let go), converts at tile size, and `VideoTick::RemoteFrom` reaches the
  window as `Event::CallVideo { from }` under the member's chat id;
  `Participant::video` follows their first frame, their own video state and
  the roster. We have a tile of our own in the grid (`App::call_self`): our
  camera, else our photo, with a muted sign when we are muted, and
  `request_peer_keyframe` does nothing in a group call. A call link
  (`safety::call_link`, `/voice/`, `/audio/` or `/video/`) clicked in a message
  is joined with `voip().call_link(token, ..)` on a task of its own, since the
  waiting room may hold it indefinitely; its answer returns as
  `CallRuntimeEvent::LinkJoined`, and hanging up aborts it. Such a call has an
  empty chat and `GroupCall::link`, and its local entry is filed under
  `model::CALL_LINK_CHAT`, an id no chat has: it reaches the Calls page
  (`Event::CallLog`) and nothing else, and its row there opens nothing. The library has no
  way to join a group's ongoing call uninvited, so there is no Join banner.
  A group's header has the call buttons a person's has: `Command::StartCall`
  on a group chat goes to `Worker::start_group_call`, which starts the call
  bound to the group (`voip().group_call_by_id(..)`, with video when asked) on
  a task of its own, since the library returns only after the call service's
  ack and the relay; its answer returns as `CallRuntimeEvent::GroupStarted`.
  The window draws it as the group's call from `Placing`; it reads Calling
  (`Dialing`) until someone but us joins the roster (`GroupRoster::own`), then
  goes active once the media is up. WhatsApp gates group calls from linked
  devices per account (`enable_web_group_calling`, logged once per connection
  and at each start) and refuses an offer with 427 ("group call not enabled")
  where it is off. The button is offered either way. whatsapp-rust does not
  report that code: the 427 ack's `group_info` lacks the counters it requires,
  so it fails as a call-service response error, which `calls::GroupRefusal`
  reads as the 427 when the gate is off or the library names the code. Then
  the window says `calls::GROUP_CALLS_NOT_ENABLED` (someone else in the group
  can call it, and the call is answered here); other failures stay generic.
  A group's voice call cannot gain video. Call
  updates are withheld during privacy recovery like other private content,
  and a locked chat's call shows only "Locked chat" until its folder opens.
  Settings > Audio and video saves a microphone, speaker and camera by the
  system's id, with the name each was listed under for showing one that is
  unplugged (`settings::DevicePreferences`; matched by id only, names
  refreshed from each device list; `None` is the system default, the first
  camera for video). `audio::set_preferred` hands the sound pair
  to voice recording and the shared output, which moves to a new speaker
  only once nothing plays; `Command::SetPreferredDevices` hands all three to
  every account's worker, which starts each call on them
  (`preferred_call_devices`, checked with `calls::resolve_devices`, so an
  unplugged one falls back and is named) and gives a ringing call them
  (`Call::prefer_devices`); a voice call's camera is checked only when video
  starts. The arrows on the call screen's mute, camera and speaker buttons
  open one menu each (`ui::call::device_menu`) and move the running call
  only, never Settings. The speaker button silences the call's playback here
  (`AudioOutput::set_muted`, the peer is not told); it lives in that call's
  `AudioOutput`, so the next call starts with sound. Video: `core/src/camera.rs` reads
  cameras through nokhwa (AVFoundation), converts every layout to YUV 4:2:0, and the
  call's capture thread encodes it with openh264 (Constrained Baseline, 720p
  at most, 25 fps) into the library's timed `VideoSource`. `core/src/video_rate.rs`
  adapts the bitrate (from 700 kbit/s) and the step of size and frame rate
  (480p, 540p and 720p, all at 25 fps, preferring motion to size) to the peer's RTCP loss, its REMB, dropped video,
  queue delay (the round trip from its reports' LSR/DLSR above the call's
  shortest, since a deep buffer holds seconds before it loses), and the rate
  the peer receives (word 5 of WhatsApp's 24-byte extension to its video
  report block; below 75% of what the encoder made over the last few seconds,
  never the rate, which a calm picture stays well under, it caps us at 90% of it, once word 0, the
  bytes received, passes 500 kB, since it starts from nothing), and climbs
  quickly back only to just under where loss was last reported, slowly past it;
  loss from 2% to 10%, and each keyframe request, hold it from rising for
  `CONGESTION_HOLD` without cutting it (an iPhone asks once near the start of
  a clean call too);
  keyframes go out every five seconds unasked, and on the peer's request. In a
  1:1 call the library sends XOR repair packets (FEC) beside the video, which an
  iPhone relies on since it never NACKs; the rate chosen is the total on the
  wire, so each heartbeat measures FEC's bytes against the video sent
  (`RateControl::on_fec_sent`, `MediaStats::video_fec_bytes_sent`) and the
  encoder's target leaves room for them. The
  call's heartbeat logs both directions' frame counts, keyframes and decode
  failures, and the peer's H.264 profile (`core/src/call_diag.rs`);
  `FS_WHATS_CALL_VIDEO_DUMP=<folder>` writes both directions' access units as
  raw H.264 for offline analysis, never by default. The camera is thinned to every nth frame of its measured rate and
  stamped from capture time, never thinned by elapsed time; the peer's access
  units decode on a thread of their own and reach the window as
  `Event::CallVideo` frames. A camera that cannot open leaves a video call
  receive-only rather than refusing it. Call history is `Content::Call`
  messages: the phone's own `callLogMessage`s and `CALL_MISSED_*` stubs, plus
  local entries (ids prefixed `CALL_ENTRY_PREFIX`) for calls made here,
  `MissedCall`, `CallLogSync` and `CallLogHistory`. A local entry is skipped
  when the chat already has a call the same way within `CALL_ENTRY_WINDOW`,
  and the phone's own message, filed later, retires it
  (`retire_local_call_twins`); local entries are never sent, read-receipted, reacted to or forwarded. The
  Calls page reads `archive::call_log` per account.
- Status updates (the Updates page, `src/ui/updates.rs`; the worker's
  `backend/worker/statuses.rs`) are filed in the archive's `statuses` table
  for their 24 hours, with each post's raw protobuf so its media can be
  downloaded again. A picture downloads on arrival; a video only once the
  viewer reaches its post (`Action::FetchStatusVideo`, asked once per post
  through `status_videos_asked`), without the automatic size limit. It plays
  in the card through the shared `video::Player`, owned by the post
  (`App::video_status`) rather than a chat: `tick_video` stops it once the
  viewer leaves that post, and it starts by itself once per visit. Posting goes through `client.status()` to the audience
  the phone's synced status privacy names, never a wider one: an unsynced
  audience, a restricted one that resolves to nobody, or a deny list naming
  a privacy id with no known number refuses the post. The viewer marks a
  post seen (`Action::MarkStatusViewed`) only while the person sees it, and
  its receipt follows the account's read-receipt setting and privacy.
- Poll creation, voting, and decryption use whatsapp-rust's `Client::polls()`.
  `backend/worker/polls.rs` retains the original creator identity and key in the
  encrypted archive; `archive/polls.rs` keeps each voter's latest timestamp and
  message id, including encrypted updates whose parent has not arrived yet.
  History replay must not undo a newer vote or withdrawal. Decryption runs in
  batches of eight, with failures retried after reconnecting. The interface receives
  option counts, its own selection, and the latest decrypted voter names/times
  for the results dialog, never keys or protobufs. New, non-offline poll creations
  received through normal delivery start with a complete zero-vote baseline,
  persisted in `poll_history`. PDO recovery and
  duplicate deliveries do not establish that baseline. Visible polls without a
  complete baseline request phone history automatically, anchored after the
  creation message so the response includes its vote snapshot. `poll_history.rs` serializes these
  requests and retries from 30 seconds to 15 minutes without an interface timer.
  History request timestamps are Unix seconds: the library argument and wire
  field misleadingly end in `Ms`. Do not multiply archive timestamps by 1,000.
  A repeated poll question with no usable vote snapshot cannot finish recovery.
- Chat ids are canonical strings: a chat behind a privacy id (`@lid`) is
  filed under its phone number once the mapping is known. Use
  `Worker::canonical` for anything that arrives as a `Jid`.
- Sparkle handles updates through `src/macos/sparkle.rs` and the signed ZIP feed in `appcast.xml`. Keep the feed URL and public key in the bundle.
- Custom themes come from fastframe-theme (`theme::Catalog`, FS Whats's
  `fastframe_theme::Palette` impl in `src/theme.rs`): it scans local JSON
  palettes off the UI thread, and the app caches the last usable choice in
  settings, with the palettes shared with Spotifast embedded as defaults.
  `reload-themes` uses the single-instance channel without opening a window.
- `src/theme.rs` owns colours, fonts, and icons; `src/ui/widgets.rs` the
  shared controls. New icons go in `assets/icons/` as 24px Lucide-style SVGs
  and in the `fastframe_icons::icons!` table; an icon fastframe-icons already
  ships is named there as `lucide "name"` instead of copied.
- `src/markup.rs` turns WhatsApp's text markup, links, and mentions into an
  egui `LayoutJob`; `src/emoji.rs` hands emoji to fastframe-emoji, which
  swaps every emoji for a placeholder glyph at layout time and paints the
  platform's picture over it afterwards (Apple Color Emoji, with the bundled
  Noto behind it). New pictures are drawn on its worker thread; tests and
  demo builds draw them inside the frame. Pickers and `:` completions list
  emoji through `emoji::catalogue` / `emoji::lookup`, which stop at the
  bundled font's emoji version (`BUNDLED_VERSION`), so an `emojis` update
  never offers an emoji no font draws; when updating
  `assets/fonts/NotoColorEmoji.ttf` (the CBDT build from googlefonts/noto-emoji,
  not COLRv1), raise it, and a test checks the font draws every offered emoji.
  The interface font is the
  platform's own (`fastframe_fonts::Primary::System`), and Inter in tests.
  fastframe-emoji's `EmojiPlugin` (added in `App::attach`) colours the
  emoji in every other egui text: labels, menus, tooltips, text fields. It
  leaves placeholders and `editor_job` glyphs alone, so the two never paint
  one emoji twice. Message text and chat names still go through
  `widgets::line` / `widgets::rich_text` or `markup::layout`: their
  placeholders keep the emoji-only sizing and let `transcript::refine`
  put copied emoji back.
- `src/animation.rs` plays animated stickers and GIFs: WebP/GIF frames
  decode in-process, and so do MP4s (the `mp4` crate demuxes, `openh264`
  decodes the H.264 WhatsApp uses, samples converted from AVCC to Annex
  B); `ffmpeg` is only a fallback for other codecs. `openh264` compiles
  its C++ from source with the C++ compiler of the host; `nasm` is
  optional and only adds the SIMD paths (the build works without it). Frames become textures on the interface
  thread and are dropped when unseen. A paused animation decodes only its
  first frame, the poster, and the rest once it plays: full decodes of a
  picker's paused stickers overran the frame budget and evicted each other.
- `src/video.rs` plays other videos inside their message, one at a time,
  with the same `mp4` and `openh264` pieces: a thread decodes from the
  keyframe before the start (openh264 must not flush after each packet or
  B-frames stop it) and streams scaled frames with presentation times; the
  interface thread shows the due frame in one texture. `mp4` reads the AAC
  track too, symphonia's AAC decoder decodes it, and a rodio player on the
  shared output plays it; its
  position steers the clock. rodio's own MP4 reader (symphonia 0.5's isomp4)
  is not used for it: it refuses WhatsApp's videos, whose `esds` carries a
  custom SLConfigDescriptor (#265). Unsupported formats
  go to the system player. Playback reads a downloaded local file; the 64 MiB
  attachment limit applies only to automatic downloads (`manual: false` on
  `Action::Download`/`Command::Download`), never to a click or a play, and
  not to the video decoder. Every download's deadline grows with its size
  (`attachment_deadline`). `Action::PlayVideo/SeekVideo/ToggleVideoSound` drive
  it; leaving the chat stops it and an unseen video pauses. Round video
  messages (PTV) are `Content::Video { note: true }` and draw as circles.
  `Action::CycleVideoSpeed` (the chip, or S full-window) runs the `Clock` at
  1x, 1.5x or 2x; above 1x the sound is queued through `timestretch::Stream`,
  the voice messages' pitch-keeping stretch run as the sound plays. It holds
  only the frames its next search can reach, never the rest of the track,
  searches on the channels' average and copies every channel, so stereo stays
  stereo. A second heard covers `factor` seconds of video (`sound_position`),
  so the sound keeps steering the clock at any speed.
- Message bodies paint through `markup::paint_selectable` and single lines
  through `widgets::selectable_rich_text`: both hand the galley to
  `egui::text_selection::LabelSelectionState` (which paints it) and only
  overlay the colour emoji, so text can be swept and copied while
  `style.interaction.selectable_labels` stays false for every other label.
  The response must sense clicks and drags. `SelectionLeash` (an egui
  `input_hook` plugin) clamps a drag that started in the message view to
  just inside its edge once the pointer strays out (the platform keeps
  reporting a grabbed pointer beyond the window), and drops mid-drag
  `PointerGone`, so the selection keeps a row under it while the edge
  scroll brings more past. A copy that sweeps across
  messages is rebuilt by `src/transcript.rs` with `[time, date] Name:`
  per message (the phone's sharing format): every drawn body lands in
  `App::copy_rows` each frame, and the `CopyAnnotator` egui plugin
  rewrites the queued `CopyText` in `output_hook`, the only hook that
  runs after the selection plugin's own end-of-pass flush (plugins run
  in registration order and the built-ins come first, so end-pass
  callbacks fire too early).
  Selection galleys share the message viewport's horizontal bounds while
  retaining their glyph positions: otherwise egui considers short incoming
  and outgoing messages separate columns and will not sweep across them.
  Messages themselves are swept by a drag that starts on the strip beside
  the bubbles (which senses drags beneath the text), or anywhere on a row
  while selecting (the row's pick target sits above the text). `App::sweep`
  keeps the anchor and the selection it started from; the view maps the
  pointer's y to the last laid-out row above it each frame and the app
  selects by message order, so rows the list skipped during edge scroll
  count. Releasing the button ends the sweep, whichever widget held it.
- Group names and members come from `groups().get_metadata`, asked one
  turn at a time (two per 5 s tick, `pump_group_info`): dozens of unnamed
  groups arrive with history sync and a burst of queries hits the
  server's rate limit, which once left groups called "Group" forever.
  Failures back off (30 s doubling, seven tries); item-not-found,
  forbidden and not-authorized are final and stop the asking.
  The same metadata stores `is_locked` and our admin role
  (`chats.info_locked`, NULL until known, and `chats.group_admin`);
  `Chat::can_edit_info` gates renaming and the group photo in the group
  dialog. A rename lands only after WhatsApp accepts it, and bumps
  `subject_generation` so a metadata answer asked for earlier cannot restore
  the old subject. A refusal re-asks the metadata to relearn the rights.
- New chat's **New group** turns the same dialog into steps
  (`new_group::Draft` on the `Account`: choosing with check boxes and chips,
  then naming with an optional photo picked and cropped as the group dialog's
  is). `Command::CreateGroup` calls `groups().create_group` with us as the
  creator; the library reads a refused `<participant error="403">` in its
  answer as a member, so the task fetches the metadata once more and the
  people picked but missing are reported by name. `group_created` files the
  chat named, with its members and our admin rights, before
  `Event::GroupCreated` opens it.
- Group management lives in the info panel (`core/src/group_admin.rs`, the worker's
  `backend/worker/group_admin.rs`). The metadata's permissions and admins are
  filed as `chats.group_settings` (JSON, NULL until known; `Chat::group_settings`),
  read by `settings_of`: only an explicit `all_member_add`/`all_member_link`
  lets members add people or see the link, WhatsApp's default being admins
  only. `Chat::can_add_members`, `can_share_invite_link` and `can_manage_group`
  gate the panel's Add members, Invite via link, Group permissions (an
  `InfoView::Permissions` page: `set_locked`, `set_announce`,
  `set_member_add_mode`, `set_membership_approval`) and each member's menu
  (`promote_participants`, `demote_participants`, `remove_participants`);
  the worker checks the same rights again. Add members is New group's
  `Draft` made with `Draft::adding` (the choosing step alone, without the
  group's members), sent with `add_participants`, whose per-person error
  codes name who was refused and why (403 privacy, 408 recently left; 409,
  already in, counts as added). Each answer returns as
  `Command::GroupManaged`; `group_managed` files only what WhatsApp accepted
  and bumps `settings_generation`, so metadata asked for earlier (the library
  joins a query in flight) cannot undo it, and a refusal re-asks the
  metadata. The invite link (`groups().get_invite_link`, `reset` revokes it)
  is a secret: `group_admin::InviteLink` hides it from `Debug`, it is never
  logged or stored, and the window keeps it only while the panel shows its
  group (`App::info_invite`). The library has no simple way to send an
  invite message, so people WhatsApp refuses are named and pointed to the link.
- Mentioning everyone uses the visible body token `@all` and bit 1 of
  `ContextInfo.non_jid_mentions` (`core/src/mentions.rs`). Localized words
  (`@todos` in Portuguese, and the one-word alias of each other language)
  are composer triggers only; `encode_composer_mentions` rewrites them to
  `@all` when `Chat::can_mention_everyone` allows it: the sender can post,
  the member list is known, and the group has at most 32 people or the
  sender is an admin. The stored mention id is `mention-all`, not a JID.
  Forwards and quoted copies clear that bit so the destination is not
  notified again. A plain `@all` without the bit stays ordinary text.
  Live edit events replace content and mentions together; caption edits keep
  downloaded media paths. Derived archive backfills skip edited rows because
  their retained raw protobuf still contains the original body and mentions.
- A download that answers 403/404/410 goes through
  `client.media_reupload().request(..)` (a server-error receipt; WhatsApp
  has the phone re-upload and answers with a fresh `direct_path`) and is
  fetched once more before the bubble reports "No longer on WhatsApp's
  servers". A chat sticker only the picker asked for skips the re-upload
  (#405): the picker fetches through `sticker_pace`, two at a time, and a
  failed one is not asked again that session. Download failures never toast; they live in the bubble as
  "... · click to retry". Copied text is refined by
  `transcript::refine`: emoji placeholders map back through each row's
  `placements`.
- History sync can bring a chat with a name and no messages at all; a
  history request for such a chat is anchored at the present with an
  empty message id (`worker::fetch_older`), and the app asks the phone
  as soon as such a chat loads or opens, instead of never.
- egui and winit come from the shared forks (crmne/egui apps-0.37 and
  winit apps-0.30). Spotifast, RekordFlash and TonePush pin the same two
  revisions; move them together. Vsync stays on, and repaints are
  event-driven, so nothing spins.
- `core/src/voice.rs` is the codec for voice messages: OGG/Opus in and out
  (the `ogg` crate for the container, `opus` with libopus bundled and
  built by cmake for the codec, so cmake is a build dependency), plus
  the 64-bar waveform WhatsApp draws and a mono/48 kHz resampler.
  `core/src/audio.rs` is the sound. Every sound and recording goes through
  fastframe-audio, never rodio's or cpal's own devices: rodio only decodes
  and mixes. `audio/output.rs` keeps one shared output on a thread of its
  own (`open_output` hands out its mixer, to connect rodio players to); it
  pauses while nothing is connected and lets the device go after a long
  pause, so a player is dropped when its sound ends. Its `Mix` renderer
  stands in for fastframe-audio's `MixerRender`, which mixes with rodio 0.21,
  until that follows rodio's newer line. `audio/microphone.rs` is an input
  read without blocking. `main` names the app for volume mixers
  (`fastframe_audio::set_app_info`) before any device opens; a call's own
  speaker and microphone are the "Call" stream with the communication role,
  so the system can lower other sound during a call. `Player` plays one clip at a time (OGG/Opus through
  `voice`, MP3/M4A/WAV through rodio's decoders, decoded on a thread) and
  `Recorder` reads the default microphone on a thread, keeping a loudness
  per 50 ms for the live bars. `Action::PlayVoice/SeekVoice` drive the player from
  the bubble, and a clip that ends hands its message back
  (`Player::take_finished`) so the app plays the next unheard voice message
  of the same run (`App::next_voice_after`), keeping other apps' media paused
  in between; `StartRecording/CancelRecording/SendRecording` the
  microphone from the composer (the send button is a microphone when there
  is nothing to send); `Command::SendVoice` normalizes
  (`voice::normalize`, quiet takes up to just under full scale, gain
  capped), encodes and sends push-to-talk with the waveform and the reply
  quote if one was open; `Command::MarkPlayed` sends the played receipt
  once per incoming voice message. Own bubbles lay out right-aligned,
  where egui turns `ui.horizontal` right to left: rows like the voice
  player must use an explicit `Layout::left_to_right` at their own width.
  `src/ui/picker.rs` is the emoji/GIF/sticker panel. GIF search uses the
  key from Settings, else one baked in at build time from
  `FS_WHATS_GIPHY_KEY` (`option_env!`); the repository carries none. The
  phone's recently used stickers arrive in `HistorySync.recent_stickers`
  when the device links and live in the archive's `stickers` table as raw
  `StickerMetadata`, fetched when the picker opens. Favourite stickers sync
  both ways through `FavoriteStickerUpdate` and `schemas::FAVORITE_STICKER`;
  `backend/worker/stickers.rs` and `archive/stickers.rs` retain pending local
  changes and recover favourites synced before support was added.
- `core/src/paths.rs` moves a setup left by the app's earlier name
  (`fastsapp`, then `fastwhatsapp`) over once, so the linked device survives
  the rename. Migration runs after the single-instance guard and outside demos;
  keep the guard's `fastsapp:` wire identity compatible with running old copies.
- The process owns the accounts. Each visible eframe window borrows them
  for one session in `resident::run`. Closing a window releases its repaint
  callback. Between windows `swift/BackgroundWait.swift` serves AppKit
  events, including the menu bar and Dock. `App::headless_frame` processes
  workers and actions without an egui pass. The process waker and the
  earliest deadline interrupt AppKit's wait (at most 30 s). Keep the same
  waker when reopening or changing themes. Menu events go through
  `fastframe_tray::claim_menu_event` first.
  The main thread is marked with `fastframe_file::mark_ui_thread`. Use
  `App::files` to save the roster and settings asynchronously. The writer
  flushes at shutdown and before a suspend acknowledgement. `watch_frame`
  logs updates taking at least 250 ms.
  The process Dock icon and unread badge use fastframe-dock; a Cargo run
  gets the embedded icon, while a packaged app keeps its bundle icon. The
  unread-chat count stays in FS Whats and survives window replacement.
  Clicking the macOS menu-bar icon opens its menu; **Show or hide FS Whats**
  toggles the window, and clicking the Dock icon shows it. Closing always
  keeps FS Whats running, as other Mac apps do: `App::dock` (a
  `fastframe_tray::Dock`) hears Dock clicks with or without a menu-bar item,
  and the setting, shown there as **Show in the menu bar**, decides the
  item and whether FS Whats leaves the Dock once its window is closed. An open
  window always has the Dock icon and the application menu: macOS shows neither
  for an accessory app (`macos::menu_bar_only`). A hidden start makes the
  item with `Tray::create_item`, which does not bring FS Whats forward; a
  window's `attach` makes it otherwise.
  `src/single_instance.rs` claims fastframe-instance's slot in the runtime
  directory (`Slot::at(runtime, "fastsapp")`, so requests and replies stay
  `fastsapp:show` and `fastsapp:ok` for older copies), and a second launch
  asks the first to surface over a private socket; the handler queues `ControlCommand`s and declines unknown
  verbs. The fixed port 47119 that 0.15-era copies look for stays in FS Whats,
  answered once the slot is claimed. `src/notify.rs` sends desktop notifications
  for `Event::Incoming` (live messages from others, not history) when the
  reader is away from that chat; a click carries the chat and the message
  id, so the reader lands on the announced message. macOS has no title bar:
  the content runs to the top. `src/macos.rs` keeps native application menus alive across window
  recreation. `swift/WindowChrome.swift` centres the traffic lights on the
  chat header. `swift/Workspace.swift` hosts the list, chat and inspector
  in one NSSplitView. Only a user drag changes a saved width. Exercise both
  dividers with `tests/WorkspaceTests.swift` through `scripts/check`. Linking retains
  `ui::titlebar_strip`. Headers use `theme::traffic_light_inset` for the native buttons and `ui::titlebar_drag` to move the window.
- Group delivery uses `archive::receipts`: save the recipients when filing an
  outgoing message, record each person's receipt, then take the least advanced
  recipient. Never promote a group from one reader, apply a receipt to earlier
  messages, or infer a historical audience from current membership. History
  trusts the phone's aggregate status, not a partial `user_receipt` list.
  An edit goes out under a stanza id of its own, and receipts may name only
  that id: `edit_ids` maps it to the edited message, for edits made here or
  on another of our devices (live or from history), and moves any receipts
  that arrived first. Learning an edit's id never gives a message an audience.
- The app lock (`src/app_lock.rs`, `ui/lock.rs`) is a local screen lock, not
  encryption, and independent of the locked-chats code. Settings keep only a
  salted PBKDF2 verifier, checked and made on a thread. While locked,
  `ui::show` draws only the lock screen, `App::apply` drops every action
  outside `allowed_while_locked` (a clicked notification's message waits for
  the unlock), `window_focused` stays false so nothing is marked read, and
  notifications say only "New message". Unlinking (`LoggedOut`) forgets the
  password, which is how a forgotten one is recovered.
- Private read-state writes all use the `regular_low` app-state collection.
  `backend::read_sync` permits one at a time and backs off the whole queue after
  failure; per-chat retry queues would repeatedly rebuild the same failed
  collection. Pending positions stay in the archive until acknowledged. Snapshot
  recovery and no-progress conflict detection belong to whatsapp-rust.
- The name and icon under the phone's Linked devices come from
  `DevicePropsOverride` in `start_bot` (`os` is the name shown, the
  platform type picks the icon); WhatsApp reads them at pairing only, so a
  change shows after unlinking and linking again.
- Older history comes from the phone on demand (`Command::FetchOlder` →
  `Client::fetch_message_history` → a `HistorySync` chunk with
  `sync_type == ON_DEMAND`); the archive is paged first, the phone only
  when it is exhausted. Short and empty chats ask on their own, and a phone
  with nothing to add often leaves that unanswered, so only an `explicit`
  request (the reader scrolled to the top) reports a silent phone, once per
  chat until it answers or the link reconnects. A chunk saying nothing more
  remains on the phone sets `chats.history_start`, and that chat is not
  asked again.
  `ReloadHistory` requests before a selected archived message to repair gaps
  inside existing history, even after reaching the chat's start. History keeps
  edited snapshots under the protocol target id, even when the outer envelope
  names a different edit id. It uses `HistorySyncMsg.msg_order_id` to break
  timestamp ties in the archive, paging, and interface. A replay without order
  metadata must not erase it, and an unedited replay must not undo an edit.
  History `MESSAGE_EDIT` entries carry full snapshots, unlike live edit events:
  keep their envelope timestamp/order and normalize the body and target id.
  Do not require a separate original or create a bubble under the edit id.
  An edit made before linking can arrive as a `secretEncryptedMessage`
  MESSAGE_EDIT: `parse_conversation` files it as a `SealedEdit` under the
  original's id, and the worker opens it with the original's secret (the
  chunk's, the archive's, or the entry's own) before filing the snapshot;
  one it cannot open is not filed.
  Count-only diagnostics can distinguish malformed snapshots from storage failures.
- AppKit supplies trackpad momentum. The remaining layout uses
  `App::route_scroll` to keep a gesture with its starting pane. The viewer
  distinguishes touchpad pan from wheel zoom.
- The live workspace sets `App::window_attached` from the borrowed AppKit
  view. Native callbacks wake the process through its shared worker signal.
  Keep render contexts out of view state and use the same controls in demos.
- The target is macOS (Apple Silicon only). Do not add `cfg` branches,
  dependencies or docs for Linux or Windows; if you find some, remove them
  in their own commit.

egui pitfalls this code has already hit:

- `consume_key(Modifiers::NONE, key)` also matches the key with Shift held
  (egui only insists on the modifiers you ask for), so the composer
  inspects the events itself to tell Enter from Shift+Enter.
- `consume_key` matches the logical key, and with Shift held US-style
  layouts report `[` and `]` as `{` and `}` (and `=` as `+`), so a Shift
  shortcut binds both spellings: see the bracket and `Plus`/`Equals` rows in
  `ui/keys.rs`. Layouts that put another character on the shifted key never
  produce either spelling; `Alt+↑/↓` is the layout-independent way to switch
  chats. A long label in `SHORTCUTS` widens the dialog's key column and
  leaves its descriptions less room to wrap in; the dialog takes two columns
  in a wide window and scrolls in a short one.
- `with_layout(..., Align::Center)` directly inside a vertical container
  claims the whole available height; wrap it in `ui.horizontal`.
- `ui.horizontal` inside a right-aligned bubble lays out right to left;
  see `mirrored_row`. A bubble's own click target is registered before its
  contents (from last frame's rect) so links and quotes inside win clicks.
  The empty strip beside it is registered earlier still, before the row. A
  double-click on either replies; the body keeps it for selecting the word.
- `Popup::context_menu` opens on the *response's* right-click, which those
  inner widgets take for themselves; the bubble reads the right-click from
  the input over its row (the bubble and the strip beside it) inside the
  transcript viewport (the chat header shares its layer) and opens
  `Popup::menu` itself, so the menu comes up anywhere on the message.

## Branches

Use trunk-based development. Work on `main` and keep releasable work there.
Commit directly to `main`, one topic per commit, with each commit compiling and
passing the relevant checks on its own. Feature branches and pull requests are
for outside contributors; the maintainer's own work, and work done with the
maintainer, does not go through them. Do not create or push a branch unless the
maintainer explicitly asks for one.

Keep `main` linear. Squash outside pull requests into one focused commit while
preserving contributor credit. Never create or push merge commits. When
updating a local checkout, use fast-forward-only pulls and rebase unpublished
local commits if needed. Before pushing, verify that the commits being added
contain no merge commits. Rewriting published history requires explicit
maintainer approval, an exact force-with-lease guard, and a recovery ref.

Every normal release, including a release candidate or other prerelease, must
tag a commit already pushed to and reachable from `origin/main`. A release
branch is allowed only for an explicitly requested backport to an older
supported line. Prefer fixing forward on `main`; do not create backport or
release branches speculatively.

## Releasing

For FS Whats, a maintainer request for a new version or release (including
“prepara nueva versión”) authorizes the full release unless explicitly
limited to local preparation or a draft. Update the README, changelog and
release notes, test, sign, push main, publish the GitHub release with its
assets, verify the public downloads, then activate and verify Sparkle.
Do not ask again for publication approval for those steps. Use the
`fs-whats-v<version>` tag and the next numeric Sparkle build.

Never use em dashes in user-facing writing, including release titles, release
notes, and agent responses. Use commas, colons, parentheses, or full stops.

Before writing release notes, read the previous two stable releases of
`../spotifast` and match their style: a short plain-language summary, `New`
and `Fixed` sections with bold user-facing results, a `Thanks` section, and
a full-changelog link. Credit who did what on the relevant item, with issue
or PR numbers, and acknowledge reporters separately from implementers.
Include screenshots or short videos of the main features. Capture only synthetic offline demo content,
never real chats. Upload the media as assets of the GitHub release and link
those URLs from the notes; never commit screenshots or recordings to the
repository. Verify every media link and do not leave generated notes
in place. Describe known limitations honestly.

Do not cut a release for every fix. Work accumulates on `main` until
there is something substantial to announce: a feature, or a batch of
fixes worth a changelog entry. Five patch releases in a day is what this
rule exists to prevent. The exception is a regression in something just
released, which goes out as soon as it is fixed.

A release is not finished when the tag is pushed. Do these in order:

1. From a clean, up-to-date `main`, bump `version` in `Cargo.toml`, add the
   release to the release metadata where the app lists its versions, and
   update `Cargo.lock` with a build. Write the release notes, in the style above, to
   `packaging/release-notes/vX.Y.Z.md`: the release workflow publishes that
   file as the release description, and a stable tag without it fails. Link
   screenshots at the release's asset URLs
   (`https://github.com/gitlares/fs-whatsapp/releases/download/vX.Y.Z/NAME.png`).
   In the same commit, set `FS_WHATS_version` in `docs/_config.yml` and the
   version menu in `docs/_data/versions.yml` to the new version. The site's
   `/` is built from the newest release tag and published when the release
   is, by which time its files exist, so the tag's docs must already name
   it; a version set after tagging only reaches `/next/` until the release
   after. The menu lists only the current version, which points to
   `/download/`, and the Changelog link; do not add older versions to it.
   Run the full checks, commit, and push `main`. Before tagging, verify the
   release commit is reachable from `origin/main` so the binaries report the
   right version and the release contains the canonical history.
2. Tag `vX.Y.Z` and push the tag. Wait for the macOS build, artifact,
   and `checksums.txt`.
3. Upload the screenshots to the release as assets with the names the notes
   link, then open the published release and check the text, every image,
   and every download link. Never leave generated placeholder notes.
4. Once the release is published, open github.com/gitlares/fs-whatsapp and check that the
   download page offers the new version and every download link loads. Set
   `release_asset_prefix` to `fs-whats` and `release_app_name` to `FS Whats`
   only once those assets exist.

## Definition of done

- Add focused tests for changed behaviour. The `demo` feature carries sample
  data and a headless layout test of every screen (`src/demo.rs`); extend
  the sample when a new kind of content or state is added, and use
  `--demo-shot` to look at the result.
- Update the docs site (`docs/`) when user-visible behaviour, settings,
  files, or network access changes. The README stays a short pointer to it.
- Run only relevant checks. For release validation or a change requiring the full suite, run:

  ```sh
  scripts/check
  ```

  Do not weaken a lint, delete a test, or add an `allow` merely to make
  them pass without explaining why the rule does not apply.
- Report coverage honestly: say what was run on a Mac and what was only
  compiled or tested headless.
- Never log message contents, phone numbers, keys, or QR payloads at a
  level that ships. The log file is meant to be attached to bug reports.

## Disk use

This policy applies to every agent and local task, including demos, tests,
profiling, documentation, packaging and release verification.

1. Check `df -h . "${TMPDIR:-/tmp}"`, `git status --short`, existing build directories and running
   jobs first. Coordinate with other agents. Never interrupt their work or
   remove anything they may still be using.
2. Use `scripts/check` for the full suite. For individual commands use
   `scripts/with-build cargo test --locked --lib FILTER`, or wrap a foreground
   shell for multiple steps. Use one workspace for the entire task. Never
   run bare Cargo builds, override the temporary paths, launch detached jobs
   or leave a test server running. The release script wraps itself.
   The local macOS Cargo guard refuses unwrapped builds. Do not bypass
   it with compiler wrappers or target overrides. GitHub Actions uses
   disposable runners and is exempt from the local guard.
3. The runner serializes jobs in this checkout and disables incremental
   compilation. It reports the free space before and after, and removes its
   workspace when the job ends. There is no free-space reserve: cleanup keeps
   the disk clear. Every job compiles into the one build cache,
   `.fs-cache/target` (ignored by Git, and what `$CARGO_TARGET_DIR` points
   at), so dependencies build once and later jobs recompile only our code.
   It is the only thing a job leaves behind. The runner prints its size
   before and after each job and removes the whole cache, not part of it,
   when it passes 15 GiB (`FS_WHATS_CACHE_LIMIT_GIB`), so the next job builds
   cold. Never make another target directory or trim the cache by hand. To
   start cold, delete `.fs-cache` while no build is running. If a disk fills anyway, stop and report it. Never solve
   this by deleting other projects, shared Cargo/mbx caches, account data,
   installed apps or user files.
4. Keep logs, QA output, profiles, screenshots, test databases and unpacked
   bundles inside `$FS_WHATS_WORK`. Use `$CARGO_TARGET_DIR` for build products.
   Never write scratch data to /tmp, Downloads or any target directory other than the build cache.
   Only explicitly requested deliverables may survive, e.g. signed release
   artifacts in `dist/<version>/`. Keep release validation downloads temporary.
5. Cleanup is part of the task on success, failure, cancellation and timeout.
   The runner removes its workspace on exit, including INT, TERM and HUP.
   After a crash, power loss or SIGKILL, inspect any leftover `.fs-build-*`
   directories before continuing. Remove only confirmed abandoned workspaces
   belonging to this checkout. Never use broad cleanup globs.
6. Verify the workspace is gone (the build cache is the one expected leftover), no task processes remain, and check
   `git status --short` and `df -h . "${TMPDIR:-/tmp}"` again. Report before/after free space,
   retained deliverables and any leftovers or cleanup failures explicitly.
   A clean Git status alone cannot verify ignored files.

<!-- github-automation: pull-requests -->
## Pull requests

This section is maintained account-wide by
[crmne/github-automation](https://github.com/crmne/github-automation) and is
replaced when that policy changes. Do not edit it here. If it does not fit this
repository, say so in a review or issue, and put repository-specific rules in a
separate section, which takes precedence.

Review evidence stays out of the repository. Before-and-after screenshots,
captures, comparison pages, recordings, and anything else made to show
reviewers a change go in the pull request description or its comments: attach
the files there, or link a page published elsewhere. Only media the project
itself uses, such as documentation figures, release-note images, and app
assets, belongs in the repository.

Dependencies come from their package registry, such as crates.io, RubyGems, or
npm, or from repositories the maintainer controls, under `github.com/crmne/`
or this repository's own organization. A git dependency, or a patch, override,
or replace entry, may point only at such a repository, and adding or changing
one needs the maintainer's explicit approval. Never point a dependency at a
contributor's fork or any other source the maintainer does not control. When a
dependency needs a fix, send it upstream and ask the maintainer to carry it in
a fork they control until a release includes it.

Reviewers treat either problem in a pull request as a blocker.
<!-- /github-automation: pull-requests -->
