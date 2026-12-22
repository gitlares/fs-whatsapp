---
title: Personal agents
description: Connect a local MCP client to selected FS Whats accounts and conversations.
nav_order: 4
---

## Connect a client

Alpha 9 includes an optional MCP server. It starts disabled.
For a rehearsal use the offline demo with `--demo --demo-page agents`.
The demo uses a temporary port, synthetic chats, in-memory grants and simulated sends.

1. Open **FS Whats → Agentes y MCP** (or **Agents & MCP**). Enable the local server.
2. Choose **Añadir agente**, give the client a unique name and select a linked account.
   Select individual chats or all current matches. Check the permissions needed
   for those chats. Repeat for any other accounts before registering the client.
   New chats remain private. Use a separate credential for each client.
3. Check where the client processes its input. A local process can forward
   messages to a hosted model. Only authorize remote processing if you consent.
   The checkbox records your decision. FS Whats cannot inspect or control
   what another process does with data once it has received it.
4. Register the agent. Copy the token once into your client's secret store.
   FS Whats clears the clipboard after one minute if it still has the same contents.
5. In your client's MCP settings add a Streamable HTTP server. Choose
   **Copiar URL** and paste the address into the client. Select Bearer
   authentication and use the token saved in the previous step. If the
   client accepts a header instead, set Authorization to Bearer followed
   by a space and the token. Keep it out of URLs, project files and chats.
6. Save and reconnect. Ask the agent to list permitted FS Whats accounts
   using `list_accounts`. Open **Cómo conectar** for these steps in the app.
   **Copiar instrucciones** copies connection details without the token.

The client must be able to run its MCP connection on the same Mac as FS Whats.
A cloud service connecting to its own loopback address cannot reach your Mac.
Keep the server local. If the list is empty, confirm that the assigned
account is linked and the granted conversations are unlocked.

Run `tools/list` after initialization. The catalog describes the interface.
Each call is independently authorized. Locking FS Whats suspends access.
To change grants or replace a lost token, revoke the client and register it again.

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
| Labels | `list_labels`, `assign_label` | Separate permissions to see local labels and set or clear a chat assignment. |
| Drafting | `propose_reply`, `get_proposal_status` | Ask for owner review of a reply and check its status. |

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
The last 512 request fingerprints are retained. In **Aprobaciones**, review
the exact account, chat and text. Reject the draft or approve a single send.
Drafts expire after ten minutes and are discarded on lock or shutdown.
A queued reply has been handed to the account worker. Delivery is separate.

The server runs inside FS Whats. It listens on IPv4 loopback only. The app stores
the credential secret in the macOS Keychain. The private `agents.json` beside
settings records enablement, client names and access choices, opaque handles,
request fingerprints and the selected model path. Message contents stay out
of this file. Stop the server with the switch or quit FS Whats.
