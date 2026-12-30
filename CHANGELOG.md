# FS Whats changelog

## [0.1.0-alpha.24](packaging/release-notes/v0.1.0-alpha.24.md) · Sparkle build 24

- Let a local agent send a file it can read on this Mac without selecting it again in FS Whats. Enable **Send files from this agent** once per client and account. Local command access is required. Documents can be up to 2 GB.
- Keep the previous selected-file permission and the 2 MiB image permission. Updating leaves existing grants unchanged.
- Allow multiple sessions of the same authorized MCP client to connect at once. Closing one session leaves the others connected.

## [0.1.0-alpha.23](packaging/release-notes/v0.1.0-alpha.23.md) · Sparkle build 23

- Send photos, videos, audio, GIFs and documents from local MCP clients using a filename. Choose up to 32 files per client and account. Select a file again if it changes.
- Send local files over 64 MiB as documents up to 2 GB. Encryption and upload work in chunks and use a temporary encrypted copy on disk.
- Existing image permissions stay unchanged. Local clients can still supply inline images up to 2 MiB. The OpenAI tunnel keeps its 64 MiB limit.

## [0.1.0-alpha.22](packaging/release-notes/v0.1.0-alpha.22.md) · Sparkle build 22

- Let Claude and other local MCP clients send one JPEG, PNG or WebP up to 2 MiB with the new **Send images** permission. Existing permissions stay unchanged.
- Retry missing group names on reconnect and preserve newer names when older history arrives.
- Keep playable messages when a duplicate says to open them on the phone. Show the playable copy when it arrives later.

## [0.1.0-alpha.21](packaging/release-notes/v0.1.0-alpha.21.md) · Sparkle build 21

- Fix choosing the wrong chat when forwarding or sharing a contact. The list no longer moves or reorders while it is open, and a click takes the person you pressed.
- See everyone you chose under the list and remove them with a click, also in **Review**.
- Copy a photo, video, PDF or any other attachment from its right-click menu, and paste it in another chat, Finder or another app. One that is not on the Mac yet downloads first.

## [0.1.0-alpha.20](packaging/release-notes/v0.1.0-alpha.20.md) · Sparkle build 20

- Write a message now and send it later with **Schedule message…** in the plus menu. The calendar in the rail lists what is waiting and what was sent, delivered, read or missed, and lets you change, send or delete what has not gone out. Search it, or show only waiting, sent or missed messages.
- Keep a message's right-click menu open when the mouse button is released near the edge of the screen.
- Bring back **Edit** and **Message info** in the menu of your own messages, and offer **Delete for everyone** only while WhatsApp allows it.

## [0.1.0-alpha.19](packaging/release-notes/v0.1.0-alpha.19.md) · Sparkle build 19

- Keep the **Agents & MCP** window closed when the Mac wakes up or changes network. It still opens when an agent asks for permission.
- Draw the sent, delivered and read ticks in a chat like the ones in the chat list.
- Turn the hourglass over while an attachment downloads. It stays still with Reduce Motion.

## [0.1.0-alpha.18](packaging/release-notes/v0.1.0-alpha.18.md) · Sparkle build 18

- Rename **Send files** in the plus menu to **Photos, videos and files**, so it is clear where to attach a photo or video and write a caption.

## [0.1.0-alpha.17](packaging/release-notes/v0.1.0-alpha.17.md) · Sparkle build 17

- Show the application menu and the Dock icon whenever the window is open. With **Show in the menu bar** on, FS Whats leaves the Dock only once its window is closed.
- Fix the missing ampersand of **Agents & MCP…** in the application menu.

## [0.1.0-alpha.16](packaging/release-notes/v0.1.0-alpha.16.md) · Sparkle build 16

- Send one or more contacts, yours included, with **Send contact** in the plus menu. Reply to a message with a contact too.
- Share a person with up to five chats with **Share contact** in their contact info.

## [0.1.0-alpha.15](packaging/release-notes/v0.1.0-alpha.15.md) · Sparkle build 15

- Send photos, videos, GIFs and files from ChatGPT with `send_media`, under the new **Send photos, videos and files** permission. Existing clients do not gain it.
- Agents with the new profile photo permission can see the picture of an authorized contact or group with `get_profile_photo`. Pictures from `get_attachment` also arrive as images.
- The Agents & MCP window is in English, groups permissions by task, hides the setup once it is done and stays above the chats window.
- **Paste** in the message field's right-click menu now works with copied pictures and files.

## [0.1.0-alpha.14](packaging/release-notes/v0.1.0-alpha.14.md) · Sparkle build 14

- Photos, albums, carousels, videos, files and stickers always open from their message and return to it, whether opened by click, menu, key or after a download.
- Connect ChatGPT through OpenAI's Secure MCP Tunnel, built into FS Whats, and let it react to new messages with MCP Events. Off by default, with its own permission.
- Agents can tell whether you already read a message or wrote in its chat since. Each tool declares whether it only reads.
- An agent with the new **Crear grupos** permission can create a group with `create_group`. Existing clients do not gain it.
- Agents on this Mac connect over stdio only. Connections by URL, OAuth and tokens stop working and must be replaced. FS Whats opens no network port for them.

## [0.1.0-alpha.13](packaging/release-notes/v0.1.0-alpha.13.md) · Sparkle build 13

- Read PDFs and other documents inside FS Whats, copy photos from the viewer, return to the newest message with one button and reply privately to a group message. Chats glide to their new place in the list.
- Photos and files wait for a click when automatic downloads are off, status pictures included. Pasting text from other apps, inserting from the emoji panel and typed faces such as `:(` now work.
- Connect a signed local MCP client over stdio without copying a token.

## [0.1.0-alpha.12](packaging/release-notes/v0.1.0-alpha.12.md) · Sparkle build 12

- Direct message requests use `send_message`. Preview drafts inside the agent conversation on request. Only block and unblock requests still open an approval in FS Whats. Existing grants remain unchanged.
- Subscribe to authorized inbox updates over MCP. Check listening activity in **Clientes** or with `get_monitor_status`. Clients without subscriptions can keep polling after an idle timeout.

## [0.1.0-alpha.11](packaging/release-notes/v0.1.0-alpha.11.md) · Sparkle build 11

- Connect a local MCP client with clearer OAuth approval and cancellation feedback. Edit saved permissions in place, select all permissions per account and exclude direct chats by phone number before the first message.
- Preview a message in the agent conversation or grant a trusted client direct sending to writable contacts and groups. Existing clients do not gain direct sending on upgrade. Native reply review remains available.
- Create a local label and optionally apply it to a chat in one operation. Request a WhatsApp block or unblock for a contact with native confirmation.

## [0.1.0-alpha.10](packaging/release-notes/v0.1.0-alpha.10.md) · Sparkle build 10

- Connect a local MCP client by URL and approve its request in FS Whats. Keep manual Bearer setup for other clients. New grants default to eligible current and future chats with individual exclusions. Existing grants retain their scope.
- Restore the chat controls as soon as search closes. Ease sidebar transitions and page scrolling, respecting Reduce Motion.
- Keep visible photo previews during reflow and same-chat updates. Skip automatic download requests from the transcript when automatic downloads are off.
- Run from the menu bar while background mode is active. Open settings, agents, About and updates or change login startup from its menu. Show the label color beside each menu choice.
- Treat inactive and minimized windows as background for notifications and retry notification worker initialization after a temporary failure.

## [0.1.0-alpha.9](packaging/release-notes/v0.1.0-alpha.9.md) · Sparkle build 9

- Open **Cómo conectar** in the native Agents & MCP panel for setup steps. Copy the URL or client-independent instructions without including a credential.
- Connect personal agents through the optional [local MCP server](docs/_guide/agents.md). Choose accounts, chats and permissions in the Mac app. Revoke clients individually.
- Search messages, follow incoming activity, review priorities, consult authorized contact details and work with local notes and labels. Downloaded attachments and local voice transcription have separate permissions.
- Review the exact destination and proposed text in FS Whats before sending each reply. The server starts disabled.

## [0.1.0-alpha.8](packaging/release-notes/v0.1.0-alpha.8.md) · Sparkle build 8

### Native macOS interface

- Run the app and demo in the same Swift AppKit window. Handle window dragging, resizing, closing, reopening and background events through macOS. Keep the chat list visible and resizable, with an opaque background in full screen.
- Move the composer, search results, emoji and sticker picker, settings, account controls, dialogs, contact details, calls, updates and communities to AppKit. Use system glass on supported Macs.
- Keep the picker above the whole composer. Prevent the chat list and conversation controls from drawing or accepting clicks over the media viewer.
- Assign local labels directly from the chat menu. Bind label edits to their original account and chat. Calculate unread counts in one pass per filter row.

### Messages, media and audio

- Render formatted text, lists, links, mentions, quoted replies, reactions, forwards, call records and disappearing-message notices in the Swift history. Keep the transcript mounted through selection, search and side panels.
- Handle shared contacts, locations, polls, interactive replies and carousel cards in the same transcript. Preserve each card’s own actions and attachments.
- Support albums, documents, voice notes, inline video, motion photos, round video notes, GIFs and stickers with audio in the native history. Open pictures and videos in the Swift gallery with zoom, keyboard navigation and thumbnails.
- Add the eight Brisa Fieltro sounds for chat and call events. Share audio output and include the notification sound in the signed app.

### Architecture and verification

- Separate accounts, the WhatsApp worker, encrypted storage, calls and decoding into the Rust library `fs-whats-core`. Keep AppKit views in Swift with macOS adapters and generated UniFFI bindings.
- Remove egui, eframe, winit and wgpu from the app, demo and test dependency trees. Check those trees, generated bindings and AppKit entry points. Exercise eight offline window scenes.
- Keep history rows bounded and reuse aligned image buffers. In the foreground attachment demo, physical footprint fell from 144.91 to 110.86 MiB compared with the last hybrid revision. A linked account can use more memory. [Method and results](PLAN-SWIFT.md#memoria-tras-retirar-el-bucle-de-egui).

## [0.1.0-alpha.7](packaging/release-notes/v0.1.0-alpha.7.md) · Sparkle build 7

- Host the chat list, the navigation rail, the conversation header buttons and the label chips in AppKit, with system Liquid Glass on macOS 26. Remove the narrow window mode and the sidebar collapse, and keep a 720 point minimum width.
- Show chat labels as colour dots in the list and beside the status in the header, with a native menu and the system colour panel. Labels stay local to this Mac.
- Insert the emoji when a whole shortcode such as `:joy:` is closed by its colon.
- Bound retained image textures, decode JPEG photos with ImageIO, release inactive chat history and limit video prefetch.
- Keep one bounded local build cache between jobs.

## [0.1.0-alpha.6](packaging/release-notes/v0.1.0-alpha.6.md) · Sparkle build 6

- Use Sparkle exclusively. Remove the previous update helper and test the bundled framework and feed configuration.
- Keep AppKit window controls and simplify keyboard, notification and camera handling for macOS. Release the clipboard handle after copying an image.
- Restrict builds, packaging and CI to Apple Silicon Macs. Remove remaining Linux desktop portal and theme integrations.

## [0.1.0-alpha.5](packaging/release-notes/v0.1.0-alpha.5.md) · Sparkle build 5

- Enlarge inline emoji by 50% in messages and drafts without enlarging surrounding text. Messages containing only one to three emoji now use 3 times the text size, up from 2.4. Group descriptions keep their normal line height.
- Replace the previous chat pattern with a seamless Yucatán illustration tinted for each theme. The Messages theme now respects the wallpaper selection.
- Remove Windows and Linux integrations and dependencies from the Apple Silicon client.
- Isolate local builds and tests, monitor free disk space and clean up temporary outputs after each task. Signed packages remain in `dist/<version>/`.

## [0.1.0-alpha.4](packaging/release-notes/v0.1.0-alpha.4.md) · Sparkle build 4

- Preview text formatting while composing. Keep markup editable and emoji aligned. Both Shift + Return and Option + Return insert a line break with either **Enter sends** setting.
- Tighten chat typography and place styled reply previews inside message bubbles. Dragging the chat header now moves the window without scrolling the conversation.
- Decode compatible H.264 clips with AVFoundation. Import matching video surfaces directly into Metal and use Accelerate when resizing. Limit buffering in the expanded player.
- Release large off-screen images on the next cache sweep. Reduce the decoded image budget from 8 to 4 MiB while keeping visible images available. Reclaim idle resources when closing the window.
- Pause automatic history requests and skip redraws for remote typing indicators when hidden, minimized or the display is asleep. Resume on return without changing per-account settings.

## [0.1.0-alpha.3](packaging/release-notes/v0.1.0-alpha.3.md) · Sparkle build 3

- Save private, searchable notes with an independent text snapshot of a message. Notes belong to one chat and account on this Mac. Removing the local account archive removes the notes.
- Open shared media from the chat header. Filter by file name, extension, type, caption or URL within the newest 500 items per tab.
- Preview staged files with Quick Look. Draw and add text to a copy of a photo before sending it.
- Reduce memory use with display-sized photo previews and eviction of inactive conversations. Keep zoom available while loading the original.
- Fix gallery navigation, window control spacing, the Dock icon, composer transparency and sidebar transitions.
- Use ⌘F within a chat and ⇧⌘F or ⌘K across chats. Convert `:D` and `:-D` to 😀.

## [0.1.0-alpha.2](https://github.com/gitlares/fs-whatsapp/releases/tag/fs-whats-v0.1.0-alpha.2) · Sparkle build 2

- Render with Metal, trim idle caches under memory pressure and release history when minimized.
- Introduce the green palette, lighter chat background, revised system typography, sidebar motion and FS Wink icon.

## [0.1.0-alpha.1](https://github.com/gitlares/fs-whatsapp/releases/tag/fs-whats-v0.1.0-alpha.1) · Sparkle build 1

- First FS Whats build for Apple Silicon with signed updates through Sparkle.
