//! WhatsApp Communities tab, overview pane, header switcher popup, and info card.

use crate::app::App;
use crate::i18n::{Locale, gettext, ngettext};
use crate::macos::WindowHost;
use crate::model::{Action, Chat, CommunityInfo, CommunitySubgroup};
use crate::theme::Icon;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
fn groups_count_label(locale: Locale, count: usize) -> String {
    ngettext(
        locale,
        "{} group",
        "{} groups",
        u32::try_from(count).unwrap_or(u32::MAX),
    )
    .replace("{}", &count.to_string())
}

fn members_count_label(locale: Locale, count: usize) -> String {
    ngettext(
        locale,
        "{} member",
        "{} members",
        u32::try_from(count).unwrap_or(u32::MAX),
    )
    .replace("{}", &count.to_string())
}

/// Accent tint for Announcements badges (emerald/teal).
pub const ANNOUNCEMENTS_COLOR: [u8; 4] = [20, 184, 166, 255];
/// Accent tint for Community badges on chat cards (cyan-indigo).
pub const COMMUNITY_COLOR: [u8; 4] = [56, 189, 248, 255];

/// Whether `id` belongs to a locked chat that must stay hidden outside the locked folder.
fn is_locked(app: &App, id: &str) -> bool {
    app.chat(id).is_some_and(|chat| chat.locked)
}

/// Returns the chat for `id` only when it is not locked.
fn visible_chat<'a>(app: &'a App, id: &str) -> Option<&'a Chat> {
    app.chat(id).filter(|chat| !chat.locked)
}

/// A subgroup counts as joined only while its chat exists, is not locked, and has not been left.
/// Does not use `can_send`, since read-only joined Announcements groups still count as joined.
fn is_joined(app: &App, id: &str) -> bool {
    visible_chat(app, id).is_some_and(|chat| !chat.left)
}

/// Returns the non-locked subgroups of `community` visible to the current user.
/// Hidden subgroups are shown only when the user is a current member.
fn visible_subgroups<'a>(app: &App, community: &'a CommunityInfo) -> Vec<&'a CommunitySubgroup> {
    community
        .subgroups
        .iter()
        .filter(|sg| !is_locked(app, &sg.id) && (!sg.is_hidden_group || is_joined(app, &sg.id)))
        .collect()
}

/// Returns the community's Announcements subgroup when it is not locked.
fn visible_announcements<'a>(
    app: &App,
    community: &'a CommunityInfo,
) -> Option<&'a CommunitySubgroup> {
    community
        .announcements()
        .filter(|sg| !is_locked(app, &sg.id) && (!sg.is_hidden_group || is_joined(app, &sg.id)))
}

/// Returns the community or Announcements badge to display on a chat card, if any.
pub fn chat_badge(app: &App, chat: &Chat) -> Option<(String, [u8; 4])> {
    if !chat.is_group() {
        return None;
    }
    if app.is_community_announcements(chat) {
        Some((
            gettext(app.locale, "Announcements").into_owned(),
            ANNOUNCEMENTS_COLOR,
        ))
    } else {
        app.community_of_chat(chat)
            .map(|community| (community.name.clone(), COMMUNITY_COLOR))
    }
}

type ListPage = (super::native_pages::Page, Vec<Option<Action>>);

pub(super) fn list(app: &mut App) -> Result<ListPage, super::calls::Empty> {
    let locale = app.locale;
    if app.communities.is_empty() {
        let (title, body) = if app.communities_loading {
            (
                gettext(locale, "Loading communities"),
                gettext(locale, "Fetching your WhatsApp Communities and subgroups…"),
            )
        } else {
            (
                gettext(locale, "No communities yet"),
                gettext(
                    locale,
                    "Communities you participate in on WhatsApp appear here.",
                ),
            )
        };
        return Err(super::calls::Empty {
            icon: Icon::Users,
            title: title.into_owned(),
            body: body.into_owned(),
        });
    }

    let needle = crate::util::search_key(app.communities_search.trim());
    let communities: Vec<CommunityInfo> = app
        .communities
        .iter()
        .filter(|community| {
            if needle.is_empty() {
                return true;
            }
            app.name_matches(&community.name, &needle)
                || visible_subgroups(app, community)
                    .into_iter()
                    .any(|sg| app.name_matches(&sg.name, &needle))
        })
        .cloned()
        .collect();

    if communities.is_empty() {
        return Err(super::calls::Empty {
            icon: Icon::Search,
            title: gettext(locale, "No matching communities").into_owned(),
            body: gettext(locale, "Try another community or group name.").into_owned(),
        });
    }
    Ok(native_list(app, &communities, &needle))
}
/// One row of the list for AppKit, with what a click on it does.
struct NativeEntry {
    row: crate::macos::chat_list::Row,
    action: Option<Action>,
    selected: bool,
}

#[allow(clippy::too_many_arguments)]
fn native_entry(
    app: &mut App,
    id: String,
    lead: Lead<'_>,
    title: &str,
    line: &str,
    stamp: String,
    unread: Option<(u32, bool, bool)>,
    chevron: bool,
    selected: bool,
    action: Action,
) -> NativeEntry {
    use crate::macos::chat_list::{Run, extra, flag};
    use crate::ui::native_pages::{avatar_row, badge_text};
    let palette = app.palette;
    let mut row = match lead {
        Lead::Avatar { name, id: lead_id } => {
            let picture = app.avatar(lead_id);
            avatar_row(&palette, id, name, lead_id, picture)
        }
        Lead::Announcements => {
            let mut row = avatar_row(&palette, id, title, "", None);
            row.placeholder = 3;
            row.initials.clear();
            row.avatar_fill = ANNOUNCEMENTS_COLOR;
            row.avatar_fill[3] = 51;
            row.ring = ANNOUNCEMENTS_COLOR;
            row
        }
    };
    row.title = title.to_owned();
    row.access = if line.is_empty() {
        title.to_owned()
    } else {
        format!("{title}, {line}")
    };
    row.stamp = stamp;
    let unread = unread.filter(|(count, marked, _)| *count > 0 || *marked);
    row.stamp_rgba = (if unread.is_some() {
        palette.accent
    } else {
        palette.dim
    })
    .to_srgba_unmultiplied();
    if let Some((count, _, muted)) = unread {
        row.flags |= flag::NAME_BOLD;
        if count > 0 {
            row.badge = 1;
            row.badge_text = badge_text(count);
        } else {
            row.badge = 2;
        }
        if muted {
            row.flags |= flag::BADGE_MUTED;
        }
    } else {
        row.extra |= extra::NAME_MEDIUM;
        if chevron {
            row.extra |= extra::CHEVRON;
        }
    }
    row.runs.push(Run {
        text: line.to_owned(),
        weight: 0,
        rgba: (if unread.is_some() {
            palette.secondary
        } else {
            palette.dim
        })
        .to_srgba_unmultiplied(),
    });
    NativeEntry {
        row,
        action: Some(action),
        selected,
    }
}

fn native_community(
    app: &mut App,
    community: &CommunityInfo,
    needle: &str,
    out: &mut Vec<NativeEntry>,
) {
    use crate::macos::chat_list::{Row, kind};
    let palette = app.palette;
    let locale = app.locale;
    let visible_count = visible_subgroups(app, community).len();
    let unread = app.community_unread(community);
    let meta = community_meta(locale, visible_count, community.participant_count);
    let selected =
        app.selected_community.as_deref() == Some(community.id.as_str()) && app.open_chat.is_none();
    out.push(native_entry(
        app,
        format!("c:{}", community.id),
        Lead::Avatar {
            name: &community.name,
            id: &community.id,
        },
        &community.name,
        &meta,
        String::new(),
        (unread > 0).then(|| (u32::try_from(unread).unwrap_or(u32::MAX), false, false)),
        true,
        selected,
        Action::OpenCommunity(community.id.clone()),
    ));
    if let Some(announce) = visible_announcements(app, community)
        && let Some(entry) = native_subgroup(app, community, announce, true)
    {
        out.push(entry);
    }
    let mut joined: Vec<&CommunitySubgroup> = community
        .subgroups
        .iter()
        .filter(|sg| !sg.is_default_sub_group)
        .filter(|sg| is_joined(app, &sg.id))
        .filter(|sg| needle.is_empty() || app.name_matches(&sg.name, needle))
        .collect();
    joined.sort_by_key(|sg| {
        std::cmp::Reverse(visible_chat(app, &sg.id).map_or(0, |chat| chat.last_activity))
    });
    for sg in joined.iter().take(3) {
        if let Some(entry) = native_subgroup(app, community, sg, false) {
            out.push(entry);
        }
    }
    if visible_count > 0 {
        let label = format!("{} ({visible_count})", gettext(locale, "View all"));
        out.push(NativeEntry {
            row: Row {
                id: format!("v:{}", community.id),
                access: format!("{label} \u{b7} {}", community.name),
                name_rgba: palette.accent.to_srgba_unmultiplied(),
                kind: kind::LINK,
                title: label,
                ..Default::default()
            },
            action: Some(Action::OpenCommunity(community.id.clone())),
            selected: false,
        });
    }
}

/// A subgroup's row for AppKit, as `subgroup_row` draws it.
fn native_subgroup(
    app: &mut App,
    community: &CommunityInfo,
    sg: &CommunitySubgroup,
    is_announcements: bool,
) -> Option<NativeEntry> {
    if is_locked(app, &sg.id) {
        return None;
    }
    let locale = app.locale;
    let chat = visible_chat(app, &sg.id).filter(|c| !c.left).cloned();
    let title = if is_announcements {
        gettext(locale, "Announcements").into_owned()
    } else {
        sg.name.clone()
    };
    let line = match &chat {
        Some(chat) => chat
            .last
            .as_ref()
            .map(|last| last_message_preview(app, last))
            .unwrap_or_default(),
        None => match sg.participant_count {
            Some(count) => format!(
                "{} \u{b7} {}",
                members_count_label(locale, count as usize),
                gettext(locale, "Not joined")
            ),
            None => gettext(locale, "Not joined").into_owned(),
        },
    };
    let stamp = chat
        .as_ref()
        .filter(|c| c.last_activity > 0)
        .map(|c| crate::util::chat_stamp(locale, c.last_activity))
        .unwrap_or_default();
    let unread = chat
        .as_ref()
        .map(|c| (c.unread, c.marked_unread, c.muted(crate::util::now())));
    let selected = app.open_chat.as_deref() == Some(sg.id.as_str());
    let action = group_action(app, community, sg);
    let lead = if is_announcements {
        Lead::Announcements
    } else {
        Lead::Avatar {
            name: &sg.name,
            id: &sg.id,
        }
    };
    // The same group is listed under its community and in the overview: each
    // place gives its row an id of its own.
    Some(native_entry(
        app,
        format!("s:{}:{}", community.id, sg.id),
        lead,
        &title,
        &line,
        stamp,
        unread,
        false,
        selected,
        action,
    ))
}

/// The communities drawn by AppKit's table, when the window can host it.
fn native_list(app: &mut App, communities: &[CommunityInfo], needle: &str) -> ListPage {
    use crate::macos::chat_list::{Row, kind};
    use crate::ui::native_pages as pages;

    let mut entries: Vec<NativeEntry> = Vec::new();
    for (index, community) in communities.iter().enumerate() {
        if index > 0 {
            // A hairline from the text's edge parts one community from the next.
            entries.push(NativeEntry {
                row: Row {
                    id: format!("d:{index}"),
                    name_rgba: app.palette.outline.to_srgba_unmultiplied(),
                    kind: kind::DIVIDER,
                    ..Default::default()
                },
                action: None,
                selected: false,
            });
        }
        native_community(app, community, needle, &mut entries);
    }
    let selected = entries
        .iter()
        .find(|entry| entry.selected)
        .map(|entry| entry.row.id.clone())
        .unwrap_or_default();
    let (rows, actions): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .map(|entry| (entry.row, entry.action))
        .unzip();
    let label = gettext(app.locale, "Communities").into_owned();
    let page = pages::Page {
        kind: pages::COMMUNITIES,
        rows,
        selected,
        label,
    };
    (page, actions)
}
/// What a list row leads with: a picture, or the Announcements bell.
enum Lead<'a> {
    Avatar { name: &'a str, id: &'a str },
    Announcements,
}

/// What a community's own row says under its name.
fn community_meta(locale: Locale, groups: usize, members: Option<u32>) -> String {
    match (groups, members) {
        (g, Some(m)) if g > 0 => format!(
            "{} · {}",
            groups_count_label(locale, g),
            members_count_label(locale, m as usize)
        ),
        (g, None) if g > 0 => groups_count_label(locale, g),
        (_, Some(m)) => members_count_label(locale, m as usize),
        _ => gettext(locale, "Community").into_owned(),
    }
}

fn last_message_preview(app: &App, last: &crate::model::LastMessage) -> String {
    let text = crate::markup::plain(&app.resolve_mention_tokens(&last.full_in(app.locale)), &[]);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
// A request lives for one layout pass. Identities and executable actions
// never cross the bridge. Tags are one-based indexes into this exact page.
#[derive(Default)]
struct Surface {
    rect: [f32; 4],
    clip: [f32; 4],
    data: Value,
    actions: Vec<Action>,
    account: String,
    subject: String,
}

impl Surface {
    fn action(&mut self, action: Action) -> usize {
        self.actions.push(action);
        self.actions.len()
    }
}

thread_local! {
    static MOUNTED: Cell<[bool; 3]> = const { Cell::new([false; 3]) };
    static PENDING: RefCell<[Option<Surface>;3]> = const { RefCell::new([None,None,None]) };
}

const OVERVIEW: usize = 0;
const INFO: usize = 1;
const SWITCHER: usize = 2;

fn submit(kind: usize, surface: Surface) {
    PENDING.with_borrow_mut(|pages| pages[kind] = Some(surface));
}

fn surface(app: &mut App, comm: &CommunityInfo, active: &str, kind: usize) -> Surface {
    let locale = app.locale;
    let visible = visible_subgroups(app, comm);
    let mut page = Surface {
        account: app.account().id.to_string(),
        subject: comm.id.clone(),
        ..Default::default()
    };
    // Invalidate a queued selection even if two accounts or subgroups
    // present identical names and pictures.
    let mut identity = DefaultHasher::new();
    (&page.account, &page.subject, active).hash(&mut identity);
    let key = identity.finish().to_string();
    let mut rows = Vec::new();
    let mut items = Vec::new();
    let title = gettext(locale, "Community");
    let mut subtitle = format!("{title} · {}", groups_count_label(locale, visible.len()));
    if let Some(members) = comm.participant_count {
        subtitle.push_str(&format!(
            " · {}",
            members_count_label(locale, members as usize)
        ));
    }
    let mut add = |page: &mut Surface, label: String, action: Action| {
        items.push(json!({"title":label, "tag":page.action(action)}));
    };
    if kind != SWITCHER
        && let Some(ann) = visible_announcements(app, comm)
        && (kind == OVERVIEW
            || !app
                .chat(active)
                .is_some_and(|c| app.is_community_announcements(c)))
    {
        add(
            &mut page,
            gettext(locale, "Open Announcements").into_owned(),
            group_action(app, comm, ann),
        );
    }
    if kind == OVERVIEW {
        let refresh = if app.communities_loading {
            gettext(locale, "Refreshing…")
        } else {
            gettext(locale, "Refresh")
        };
        add(&mut page, refresh.into_owned(), Action::RefreshCommunities);
    }
    let mut groups: Vec<_> = visible
        .into_iter()
        .filter(|sg| kind != INFO || (sg.id != active && !sg.is_default_sub_group))
        .collect();
    let total = groups.len();
    if kind == INFO {
        groups.truncate(6);
    }
    if kind == OVERVIEW {
        groups.sort_by_key(|sg| !is_joined(app, &sg.id));
    }
    let joined_count = groups.iter().filter(|sg| is_joined(app, &sg.id)).count();
    for (index, sg) in groups.into_iter().enumerate() {
        let joined = is_joined(app, &sg.id);
        let entry = native_subgroup(app, comm, sg, sg.is_default_sub_group && kind != INFO);
        let Some(entry) = entry else { continue };
        let row = entry.row;
        let mut section = String::new();
        if kind == INFO && index == 0 {
            section = format!("{} ({total})", gettext(locale, "Other groups"));
        } else if kind == OVERVIEW {
            if index == 0 && joined {
                section = format!("{} ({joined_count})", gettext(locale, "Groups you're in"));
            } else if index == joined_count {
                section = format!(
                    "{} ({})",
                    gettext(locale, "Groups you can join"),
                    total - joined_count
                );
            }
        }
        let joining = !joined && app.joining_subgroups.contains(&sg.id);
        let join = if joining {
            gettext(locale, "Joining…").into_owned()
        } else if !joined {
            gettext(locale, "Join").into_owned()
        } else {
            String::new()
        };
        let badge = if row.badge == 2 {
            "•"
        } else {
            &row.badge_text
        };
        (sg.id.as_str(), joined).hash(&mut identity);
        let tag = page.action(group_action(app, comm, sg));
        rows.push(json!({"title":row.title, "detail":row.runs.first().map(|r|r.text.as_str()).unwrap_or_default(),
            "avatar":row.picture, "bell":sg.is_default_sub_group, "stamp":row.stamp,
            "badge":badge,"muted":row.flags & crate::macos::chat_list::flag::BADGE_MUTED != 0,
            "active":sg.id==active, "join":join, "disabled":joining, "section":section, "tag":tag}));
    }
    let end = if kind == OVERVIEW {
        json!({"title":gettext(locale,"Back to communities"), "tag":page.action(Action::SelectCommunity(None))})
    } else {
        json!({"title":gettext(locale,"View community"), "tag":page.action(Action::OpenCommunity(comm.id.clone()))})
    };
    page.data = json!({"subject":key, "revision":identity.finish().to_string(), "title":comm.name,"subtitle":subtitle,"avatar":app.avatar(&comm.id),
        "description":comm.description,"buttons":items,"rows":rows,"end":end,
        "accent":app.palette.accent.to_srgba_unmultiplied()});
    page
}

fn group_action(app: &App, comm: &CommunityInfo, sg: &CommunitySubgroup) -> Action {
    if is_joined(app, &sg.id) {
        Action::OpenChat(sg.id.clone())
    } else {
        Action::JoinCommunitySubgroup {
            community: comm.id.clone(),
            subgroup: sg.id.clone(),
        }
    }
}

pub fn show(app: &mut App, rect: [f32; 4]) {
    let comm = app
        .selected_community
        .as_deref()
        .and_then(|id| app.community(id))
        .cloned();
    let mut page = if let Some(comm) = comm {
        surface(app, &comm, "", OVERVIEW)
    } else {
        Surface {
            account: app.account().id.to_string(),
            data: json!({"empty":true,"title":gettext(app.locale,"Communities"),"subtitle":gettext(app.locale,"Choose a community on the left to inspect its announcements and groups.")}),
            ..Default::default()
        }
    };
    page.rect = rect;
    page.clip = rect;
    submit(OVERVIEW, page);
}

pub fn switcher_popup(app: &mut App, comm: &CommunityInfo, chat: &str, rect: [f32; 4]) {
    let mut page = surface(app, comm, chat, SWITCHER);
    page.rect = rect;
    page.clip = rect;
    submit(SWITCHER, page);
}

pub fn info_height(
    app: &mut App,
    comm: &CommunityInfo,
    chat: &str,
    _announcements: bool,
    width: f32,
) -> f32 {
    let page = surface(app, comm, chat, INFO);
    let bytes = page.data.to_string();
    // SAFETY: Swift measures the borrowed snapshot synchronously on the window thread.
    let height = if app.window_attached {
        unsafe { fs_community_height(bytes.as_ptr(), bytes.len(), width) }
    } else {
        100.0
    };
    submit(INFO, page);
    height
}

pub fn info_section(rect: [f32; 4], clip: [f32; 4]) {
    PENDING.with_borrow_mut(|pages| {
        if let Some(page) = pages[INFO].as_mut() {
            page.rect = rect;
            page.clip = clip;
        }
    });
}

unsafe extern "C" {
    fn fs_community_height(data: *const u8, len: usize, width: f32) -> f32;
    fn fs_community_sync(
        host: *mut std::ffi::c_void,
        kind: i32,
        ppp: f32,
        rect: *const f32,
        clip: *const f32,
        data: *const u8,
        len: usize,
        wake: extern "C" fn(),
    ) -> i32;
}

pub fn sync(app: &mut App, ppp: f32, popup: bool, host: WindowHost<'_>) {
    let pages = PENDING.with_borrow_mut(std::mem::take);
    let Some(view) = host.view() else { return };
    let visible = app.accounts.get(app.active).is_some()
        && !popup
        && !app.app_lock.is_locked()
        && !app.media_overlay_up()
        && !app.call_screen_up()
        && app.dialog.is_none()
        && !app.dropping;
    for (kind, page) in pages.into_iter().enumerate() {
        let page = page.filter(|p| {
            visible
                && p.account == app.account().id.to_string()
                && (p.subject.is_empty() || app.community(&p.subject).is_some())
        });
        let mut mounted = MOUNTED.get();
        if page.is_none() && !mounted[kind] {
            continue;
        }
        mounted[kind] = page.is_some() && kind != SWITCHER;
        MOUNTED.set(mounted);
        let bytes = page
            .as_ref()
            .map(|p| p.data.to_string())
            .unwrap_or_default();
        let rect = page.as_ref().map_or([0.; 4], |p| p.rect);
        let clip = page.as_ref().map_or([0.; 4], |p| p.clip);
        // SAFETY: The borrowed view and buffers are valid until this call returns.
        // The only retained pointer is the static process wake callback.
        let tag = unsafe {
            fs_community_sync(
                view,
                kind as i32,
                ppp,
                rect.as_ptr(),
                clip.as_ptr(),
                bytes.as_ptr(),
                bytes.len(),
                crate::macos::wake_process,
            )
        };
        if tag > 0
            && let Some(page) = page
            && let Some(action) = page.actions.get(tag as usize - 1)
        {
            app.actions.push(action.clone());
            crate::macos::wake_process();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Chat, Page};
    use crate::paths::AppDirs;
    use crate::settings::Settings;

    #[test]
    fn community_subgroups_get_card_badges_and_parent_is_hidden_from_chats() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());

        app.communities = vec![CommunityInfo {
            id: "comm@g.us".into(),
            name: "Rust Berlin Community".into(),
            description: Some("Community description".into()),
            participant_count: Some(43),
            subgroups: vec![
                CommunitySubgroup {
                    id: "announce@g.us".into(),
                    name: "Rust Berlin Community".into(),
                    participant_count: Some(43),
                    is_default_sub_group: true,
                    is_general_chat: false,
                    is_hidden_group: false,
                },
                CommunitySubgroup {
                    id: "sub1@g.us".into(),
                    name: "Rust Berlin".into(),
                    participant_count: Some(12),
                    is_default_sub_group: false,
                    is_general_chat: false,
                    is_hidden_group: false,
                },
            ],
        }];

        let mut parent = Chat::new("comm@g.us".into(), "Rust Berlin Community".into());
        parent.is_parent_group = true;
        parent.last_activity = 300;

        let mut announce = Chat::new("announce@g.us".into(), "Rust Berlin Community".into());
        announce.parent_group_jid = Some("comm@g.us".into());
        announce.is_default_sub_group = true;
        announce.last_activity = 200;

        let mut sub1 = Chat::new("sub1@g.us".into(), "Rust Berlin".into());
        sub1.parent_group_jid = Some("comm@g.us".into());
        sub1.last_activity = 100;

        app.chats = vec![parent.clone(), announce.clone(), sub1.clone()];

        let visible_ids: Vec<&str> = app
            .visible_chats()
            .into_iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(visible_ids, vec!["announce@g.us", "sub1@g.us"]);

        assert_eq!(
            chat_badge(&app, &announce).map(|(name, _)| name),
            Some("Announcements".to_owned())
        );
        assert_eq!(
            chat_badge(&app, &sub1).map(|(name, _)| name),
            Some("Rust Berlin Community".to_owned())
        );

        // Render Communities tab list & overview without panicking
        app.page = Page::Communities;
        app.selected_community = Some("comm@g.us".into());

        let (page, actions) = list(&mut app).ok().unwrap();
        assert!(
            page.rows
                .iter()
                .any(|row| row.title == "Rust Berlin Community")
        );
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, Some(Action::OpenCommunity(_))))
        );
        let comm = app.communities[0].clone();
        let overview = surface(&mut app, &comm, "", OVERVIEW);
        assert_eq!(overview.data["rows"].as_array().unwrap().len(), 2);
        assert!(overview.actions.contains(&Action::RefreshCommunities));
    }

    #[test]
    fn locked_and_left_subgroups_respect_privacy_and_membership() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());

        let community = CommunityInfo {
            id: "comm@g.us".into(),
            name: "Community".into(),
            description: None,
            participant_count: Some(10),
            subgroups: vec![
                CommunitySubgroup {
                    id: "ann@g.us".into(),
                    name: "Announcements".into(),
                    participant_count: Some(10),
                    is_default_sub_group: true,
                    is_general_chat: false,
                    is_hidden_group: false,
                },
                CommunitySubgroup {
                    id: "locked@g.us".into(),
                    name: "Secret Subgroup".into(),
                    participant_count: Some(3),
                    is_default_sub_group: false,
                    is_general_chat: false,
                    is_hidden_group: false,
                },
                CommunitySubgroup {
                    id: "left@g.us".into(),
                    name: "Former Subgroup".into(),
                    participant_count: Some(5),
                    is_default_sub_group: false,
                    is_general_chat: false,
                    is_hidden_group: false,
                },
            ],
        };
        app.communities = vec![community.clone()];

        let mut ann = Chat::new("ann@g.us".into(), "Announcements".into());
        ann.is_default_sub_group = true;
        ann.read_only = true;

        let mut locked = Chat::new("locked@g.us".into(), "Secret Subgroup".into());
        locked.locked = true;
        locked.unread = 4;

        let mut left = Chat::new("left@g.us".into(), "Former Subgroup".into());
        left.left = true;
        left.unread = 2;

        app.chats = vec![ann, locked, left];

        // Read-only Announcements still counts as joined; locked and left do not.
        assert!(is_joined(&app, "ann@g.us"));
        assert!(!is_joined(&app, "locked@g.us"));
        assert!(!is_joined(&app, "left@g.us"));
        assert!(is_locked(&app, "locked@g.us"));
        assert_eq!(visible_subgroups(&app, &community).len(), 2);
        assert_eq!(app.community_unread(&community), 0);

        // Private chats have no badge; community groups do.
        let dm = Chat::new("15550001111@s.whatsapp.net".into(), "Ada".into());
        assert!(chat_badge(&app, &dm).is_none());
        assert!(chat_badge(&app, &app.chats[0]).is_some());

        // Disambiguates generic "Announcements" titles with the community name.
        assert_eq!(app.chat_title(&app.chats[0]), "Community · Announcements");

        // Community parent containers can never be sent to or opened as conversations.
        let mut parent = Chat::new("comm@g.us".into(), "Community".into());
        parent.is_parent_group = true;
        assert!(!parent.can_send());
        app.chats.push(parent);

        // Opening a community overview from an open chat preserves its draft.

        let host = crate::app::Background::default();
        let run_action = |app: &mut App, action: Action| {
            app.actions.push(action);
            app.apply_actions(&host);
        };
        app.open_chat = Some("ann@g.us".into());
        app.composer = "Unsent draft".into();
        run_action(&mut app, Action::OpenChat("comm@g.us".into()));
        assert_eq!(
            app.open_chat.as_deref(),
            Some("ann@g.us"),
            "opening a community parent container is refused"
        );
        run_action(&mut app, Action::OpenCommunity("comm@g.us".into()));
        assert_eq!(app.open_chat, None);
        assert_eq!(
            app.drafts.get("ann@g.us").map(String::as_str),
            Some("Unsent draft")
        );
        assert_eq!(app.page, Page::Communities);

        // Opening a subgroup while on Communities keeps Page::Communities active.
        run_action(&mut app, Action::OpenChat("ann@g.us".into()));
        assert_eq!(app.page, Page::Communities);
        assert_eq!(app.open_chat.as_deref(), Some("ann@g.us"));

        // The overview's header offers a way back to the community list.
        run_action(&mut app, Action::CloseChat);
        app.selected_community = Some("comm@g.us".into());

        for kind in [OVERVIEW, INFO, SWITCHER] {
            let page = surface(&mut app, &community, "ann@g.us", kind);
            assert!(!page.data.to_string().contains("Secret Subgroup"));
            assert!(page.actions.iter().any(
                |a| matches!(a,Action::JoinCommunitySubgroup{subgroup,..} if subgroup=="left@g.us")
            ));
            if kind == OVERVIEW {
                assert!(page.actions.contains(&Action::SelectCommunity(None)));
            }
        }
    }
}
