---
title: Download
description: Install FS Whats on an Apple Silicon Mac or update through Sparkle.
nav_order: 1
---

{% assign v = site.FS_WHATS_version %}
{% assign base = "https://github.com/gitlares/fs-whatsapp/releases/download/fs-whats-v" | append: v %}

## FS Whats {{ v }}

[Download for Apple Silicon]({{ base }}/FS-Whats-{{ v }}-arm64.zip) · [SHA-256 checksum]({{ base }}/SHA256SUMS) · [Changelog](https://github.com/gitlares/fs-whatsapp/blob/main/CHANGELOG.md)

Requires an Apple Silicon Mac running macOS 14 or later. Liquid Glass requires macOS 26 or later.

Unzip the download and drag **FS Whats** to Applications. This unofficial alpha is signed with Developer ID and has not been notarized. macOS may warn you when you first open it.

Already installed? Choose **FS Whats → Check for Updates…** to update through Sparkle.

## Updating from alpha 8

Use the existing app’s **Check for Updates…** command. Sparkle replaces the application bundle. Keep the account data and Keychain entries in place. After the restart, check **About FS Whats** for the new version.

Alpha 9 adds [optional access for personal agents](/agents/). Choose **FS Whats → Agents & MCP → Cómo conectar**. Updating leaves MCP off until you enable it. Start with one conversation, keep the token private and review where the client processes its data.

[Release notes and known limitations](https://github.com/gitlares/fs-whatsapp/releases/tag/fs-whats-v0.1.0-alpha.9)
