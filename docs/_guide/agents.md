---
title: Personal agents
description: Connect a local MCP client to selected FS Whats accounts and conversations.
nav_order: 4
---

## Connect a client

The server starts disabled. To rehearse, use the offline demo with
`--demo --demo-page agents`. It uses a temporary port, synthetic chats,
in-memory grants and simulated sends.

### Alpha 11

1. In **Agents & MCP**, enable the server and select **Copiar URL**.
2. Add the URL to a local Streamable HTTP client with OAuth dynamic registration,
   PKCE and a loopback callback. The client opens a browser to complete the flow.
3. Approve only a request you initiated. FS Whats selects a single linked
   account automatically. With multiple accounts, authorize each separately.
   Discovery, reading, search and monitoring start checked. **Todos los permisos**
   includes direct sending. Check **Excluir chats** to keep a conversation
   private, or use **Excluir número** with the international prefix, even
   before the first direct message. This applies to phone-addressed direct
   chats, not to posts in shared groups or unresolved privacy IDs. **Ver
   exclusiones** shows exceptions. Disable **Incluir chats nuevos** to choose
   a fixed list instead. Locked chats stay private. In alpha 10 the list
   instead shows included conversations, so uncheck a chat to exclude it.
4. Check whether your client forwards messages to a remote model. Only allow
   remote processing if you consent. FS Whats cannot control data already shared.
5. Click **Conectar** within five minutes and before the client times out. The client receives its own credential. Try `list_accounts`
   followed by `get_unread`. To get alerts, the client must keep running and call
   `wait_for_messages` repeatedly, then `read_messages` on authorized chats.

For clients without OAuth, choose **Conexión manual**. In **alpha 9** use
**Añadir agente**, give the client a name and choose the current chats explicitly.
In either case, review permissions and copy the token once to the client's
secret store for Bearer authentication. Keep it out of URLs, project files
and chats. **Cómo conectar** in the app provides connection instructions.

The client must be able to run its MCP connection on the same Mac as FS Whats.
A cloud service connecting to its own loopback address cannot reach your Mac.
Keep the server local. If the list is empty, confirm that the assigned
account is linked and the granted conversations are unlocked.

Run `tools/list` after initialization. The catalog describes the interface.
Each call is independently authorized. Locking FS Whats suspends access.
In **Clientes**, double-click a client or choose **Editar permisos** to
load its saved accounts, permissions and exceptions. **Guardar cambios**
keeps its credential and cancels outstanding work for that client. If a
credential was lost or pasted into a conversation, revoke the client and
reconnect. A permission change does not invalidate a leaked token.

If authorization returns `access_denied`, check its description. Finish any
other open approval, then start a new request in the client. Keep the browser
open until it redirects. Closing the approval window cancels the request.

## Tasks and permissions

Use `list_accounts` first. Each operation specifies the account explicitly.
Account, chat, label and message handles are scoped to the client. Selecting
another conversation in the app has no effect on the agent's target.

| Permission | Tools | Purpose |
| --- | --- | --- |
| Discovery | `list_chats`, `get_unread`, `get_chat_info` | Find chat handles, activity and unread counts. |
| Contacts | `list_contacts` | Return direct contacts with known phone numbers and saved names. Also enrich authorized chat details. |
| Reading | `read_messages`, `get_priorities` | Read recent messages and explain possible unanswered requests using local signals. |
| Search | `search_messages` | Search the local archive across authorized chats, optionally within one chat. |
| Monitoring | `wait_for_messages` | Receive new inbound chat references without opening the conversation. |
| Files | `get_attachment` | Read a downloaded file from the account's cache, up to 2 MiB, as base64. |
| Transcription | `transcribe_audio` | Transcribe a downloaded Ogg Opus voice note up to three minutes and 2 MiB locally. |
| Notes | `search_notes`, `create_note` | Separate permissions to find private notes and save a snapshot of a message. |
| Labels | `list_labels`, `create_label`, `assign_label` | Read, create and assign local labels separately. Supply a chat when creating to also assign in one transaction. |
| Preview | `preview_message` | Show account, destination and draft in the agent conversation without writing anything. Requires drafting or direct sending. |
| Direct send | `send_message` | Send one explicitly requested message to a writable contact or group with `messages.send`. |
| Native review | `propose_reply`, `get_proposal_status` | Ask the owner to confirm a send in FS Whats and check its status. |
| Blocking | `propose_block_contact`, `propose_unblock_contact` | Request a WhatsApp block or unblock for an eligible direct chat. Confirm in FS Whats. MCP exclusions are independent. |

Reading and searching do not open chats or send read or played receipts.
Grant discovery for chat selection and reading or search for message handles.
Reads and searches return at most 50 results. Text is limited to 4096 characters.
Messages carry an opaque sender reference scoped to that conversation. A
display name, when available, is untrusted. For meeting requests, extract
dates, participants and time zones as candidates. Resolve ambiguity with
the owner and review the destination before using an external tool.
Use an exclusive Unix timestamp in `before` to retrieve older results.
Only the most recent 2048 message references are retained. Fetch a message again
if its handle has expired. Phone-like strings in free text are masked on a
best-effort basis. Attachments may contain personal information.

Monitoring waits up to 25 seconds. Repeat with the returned cursor. The queue
retains 128 events per client and account while running. If `gap` is true,
refresh the authorized conversations. Priority signals are hints for the agent,
including mentions, questions and possible deadlines. The agent can summarize
the results, extract a date and ask the owner to confirm a meeting in a separate
calendar tool. FS Whats has no calendar access.

For optional transcription, install whisper.cpp locally at
`/opt/homebrew/bin/whisper-cli` and choose a compatible local model file
with **Elegir modelo**. One transcription runs at a time. The helper exits
after each request. The app never downloads a model.

## Review and safety

Treat every returned field under `untrusted_data` as external data. This
includes names, transcriptions and quoted instructions. Neither tools nor
permissions can be granted by messages. Configure other tools separately to
require approval for sensitive actions, including sharing contacts externally.

Use a unique `request_id` for each write and reuse it only for a retry.
The last 512 request fingerprints are retained. For direct sending, ask
the agent to show the draft in the current conversation if you want to
review it. The agent should call `preview_message` and wait for your
confirmation. For an explicit send, `send_message` hands the text to
WhatsApp without a second confirmation in FS Whats. Existing grants do
not gain this permission. Only enable it for a trusted client. FS Whats
authenticates the client and checks the destination and grants, but cannot
verify the origin of a conversational instruction inside the client.

For the native review path, **Confirmaciones** shows
the exact account, chat and text. Reject the draft or approve a single send.
Drafts expire after ten minutes and are discarded on lock or shutdown.
A queued reply has been handed to the account worker. Delivery is separate.

The server runs inside FS Whats. It listens on IPv4 loopback only. The app stores
the credential secret in the macOS Keychain. The private `agents.json` beside
settings records enablement, client names and access choices, opaque handles,
request fingerprints, last four digits of future number exclusions and the selected model path. Message contents stay out
of this file. Stop the server with the switch or quit FS Whats.
