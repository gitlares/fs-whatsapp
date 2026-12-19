//! The overview page as the native column (`macos::info_column`). This file
//! describes the page as plain items from the same state, strings and actions
//! as `identity` and its parts (`action_buttons`, `media_row`, `members`,
//! `common_groups`), and keeps what each item's id does until AppKit reports a
//! click. The egui page stays for everything the column has no control for;
//! see [`eligible`].

use std::cell::RefCell;
use std::collections::HashMap;

use egui::Sense;
use serde_json::{Value, json};

use super::{
    COMMON_GROUPS_SHOWN, DESCRIPTION_LINES, MEMBERS_SHOWN, Shown, action_buttons, groups_in_common,
    media_title, take_members, view_photo,
};
use crate::app::App;
use crate::macos::info_column as column;
use crate::model::{Action, ChatMedia, Content, Dialog, InfoView, MediaTab, Message};
use crate::theme::Icon;

/// What an item's id does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Reply {
    Actions(Vec<Action>),
    /// Read more under the description.
    Description,
    /// View all under the groups in common.
    CommonGroups,
}

thread_local! {
    /// What each id of the page last drawn does, for the next frame's clicks.
    static REPLIES: RefCell<HashMap<String, Reply>> = RefCell::new(HashMap::new());
}

/// The SF Symbol standing for an icon the page uses.
fn symbol(icon: Icon) -> &'static str {
    match icon {
        Icon::MessageCircle => "message",
        Icon::User => "person",
        Icon::Copy => "doc.on.doc",
        Icon::Bell => "bell",
        Icon::BellOff => "bell.slash",
        Icon::Pin => "pin",
        Icon::PinOff => "pin.slash",
        Icon::Archive => "archivebox",
        Icon::Ban => "nosign",
        Icon::Users => "person.2",
        _ => "circle",
    }
}

/// Whether a description is plain text: markup, mentions and links need the
/// egui layout, which the column does not have.
fn plain(text: &str) -> bool {
    let linked = |word: &str| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        word.to_ascii_lowercase().starts_with("www.")
            || word.rsplit_once('.').is_some_and(|(head, tail)| {
                !head.is_empty() && tail.len() >= 2 && tail.chars().all(char::is_alphabetic)
            })
    };
    !text.contains(['*', '_', '~', '`', '@'])
        && !text.contains("://")
        && !text.split_whitespace().any(linked)
}

/// Whether the column draws this overview: a docked panel in a window that
/// can host it, with no editor open, none of a group admin's rows, no
/// community section, and a description without markup or links.
pub(super) fn eligible(app: &App, ctx: &egui::Context, shown: &Shown, overlay: bool) -> bool {
    column::hosted(ctx)
        && !overlay
        && app.contact_edit.is_none()
        && app.group_name_edit.is_none()
        && app.group_description_edit.is_none()
        && !shown.can_edit_info
        && !shown.can_add
        && !shown.can_share_link
        && !shown.can_manage
        && !app.info_media_failed
        && shown.description.as_deref().is_none_or(plain)
        && !app
            .chat(&shown.id)
            .is_some_and(|chat| app.community_of_chat(chat).is_some())
}

/// The page, what each id does, and the pictures it names by bytes.
pub(super) struct Built {
    pub page: Value,
    pub replies: HashMap<String, Reply>,
    pub images: Vec<(String, Vec<u8>)>,
}

/// Describes the page.
pub(super) fn build(app: &mut App, shown: &Shown) -> Built {
    let locale = app.locale;
    let id = shown.id.as_str();
    let mine = app.me.as_deref() == Some(id);
    let editable = shown.phone.is_some() && !mine;
    let mut items: Vec<Value> = Vec::new();
    let mut replies: HashMap<String, Reply> = HashMap::new();
    let mut images: Vec<(String, Vec<u8>)> = Vec::new();

    // The picture opens the viewer when there is one.
    let picture = app.avatar_full(id).or_else(|| app.avatar(id));
    let mut photo = json!({
        "t": "photo",
        "path": picture.as_deref().map(|p| p.to_string_lossy().into_owned()),
        "name": shown.name.trim_start_matches('~'),
        "seed": id,
    });
    if let Some(picture) = picture.as_deref() {
        photo["id"] = json!("photo");
        photo["label"] = json!(crate::i18n::gettext(locale, "View photo"));
        replies.insert("photo".into(), Reply::Actions(vec![view_photo(picture)]));
    }
    items.push(photo);
    items.push(json!({"t": "title", "text": shown.name}));
    if let Some(phone) = &shown.phone {
        items.push(json!({"t": "line", "text": crate::util::phone(phone), "size": 13.5, "selectable": true}));
    }
    if app.group_saving.contains(id) {
        items.push(json!({"t": "line", "text": crate::i18n::gettext(locale, "Saving…"), "size": 12.5, "tone": "dim"}));
    }
    if shown.group && shown.members > 0 {
        items.push(json!({"t": "line", "size": 13.5, "text":
            crate::i18n::ngettext(locale, "{} member", "{} members", shown.members as u32)
                .replace("{}", &shown.members.to_string())}));
    }
    if let Some(presence) = app.presence.get(id) {
        let status = if presence.online {
            "online".to_owned()
        } else if let Some(seen) = presence.last_seen {
            crate::util::last_seen(locale, seen)
        } else {
            String::new()
        };
        if !status.is_empty() {
            items.push(json!({"t": "line", "text": status, "size": 12.5, "tone": "dim"}));
        }
    }
    if let Some(until) = shown.muted_until {
        let muted = if until == 0 {
            crate::i18n::gettext(locale, "Muted").into_owned()
        } else {
            crate::i18n::gettext(locale, "Muted until {}")
                .replace("{}", &crate::util::chat_stamp(locale, until))
        };
        items.push(json!({"t": "line", "text": muted, "size": 12.5}));
    }
    // A known timer stays visible even when it is read-only; an editable chat
    // with no known timer still offers the choice.
    let eligible = shown.has_chat && !shown.channel && !shown.left;
    let changeable = eligible && (!shown.group || shown.can_edit_info);
    if eligible && (changeable || shown.timer.is_some()) {
        let saving = app.timer_saving.contains(id);
        let can_change = changeable && !saving;
        let label = shown
            .timer
            .clone()
            .unwrap_or_else(|| crate::i18n::gettext(locale, "Disappearing messages").into_owned());
        let choices: Vec<Value> = [
            (0, crate::i18n::gettext(locale, "Off")),
            (86_400, crate::i18n::gettext(locale, "24 hours")),
            (604_800, crate::i18n::gettext(locale, "7 days")),
            (7_776_000, crate::i18n::gettext(locale, "90 days")),
        ]
        .into_iter()
        .map(|(seconds, title)| {
            let key = format!("timer:{seconds}");
            replies.insert(
                key.clone(),
                Reply::Actions(vec![Action::SetDisappearingTimer {
                    chat: id.to_owned(),
                    seconds,
                }]),
            );
            json!({"id": key, "title": title, "checked": shown.timer_seconds == Some(seconds)})
        })
        .collect();
        let mut timer = json!({"t": "timer", "text": label, "enabled": can_change, "choices": choices, "space": 5});
        if saving {
            timer["saving"] = json!(crate::i18n::gettext(locale, "Saving…"));
        }
        items.push(timer);
    }
    let buttons: Vec<Value> = action_buttons(app, shown, mine, editable)
        .into_iter()
        .enumerate()
        .map(|(index, (icon, title, actions))| {
            let key = format!("act:{index}");
            replies.insert(key.clone(), Reply::Actions(actions));
            json!({"id": key, "title": title, "symbol": symbol(icon)})
        })
        .collect();
    let mut actions = json!({"t": "actions", "buttons": buttons});
    actions["space"] = json!(4);
    items.push(actions);
    if crate::blocking::eligible(id, app.me.as_deref(), app.me_lid.as_deref()) {
        replies.insert(
            "block".into(),
            Reply::Actions(vec![super::super::blocking::confirm(
                id,
                !app.blocklist.contains(id),
                false,
            )]),
        );
        items.push(json!({
            "t": "button", "id": "block", "symbol": symbol(Icon::Ban),
            "title": super::super::blocking::label(app, id),
            "enabled": app.is_connected() && app.blocklist.editable(),
        }));
    }
    if let Some(description) = shown.description.as_deref() {
        replies.insert("description".into(), Reply::Description);
        items.push(json!({"t": "heading", "text": crate::i18n::gettext(locale, "Description"), "space": 8}));
        items.push(json!({
            "t": "description", "text": description, "lines": DESCRIPTION_LINES,
            "expanded": app.info_expanded.description, "id": "description",
            "more": crate::i18n::gettext(locale, "Read more"),
        }));
    }
    if app.info_media_allowed() {
        let listing = app.info_media.as_ref().filter(|media| media.chat == id);
        let detail = listing.map(|media: &ChatMedia| {
            let count = media.media.len() + media.docs.len() + media.links.len();
            if media.truncated() {
                crate::i18n::gettext(locale, "{}+").replace("{}", &count.to_string())
            } else {
                count.to_string()
            }
        });
        let mut thumbs: Vec<Value> = Vec::new();
        if let Some(media) = listing {
            for (index, message) in media.media.iter().take(3).enumerate() {
                let key = format!("thumb:{index}");
                replies.insert(key.clone(), Reply::Actions(open_message(app, message)));
                let (path, thumb_key) = match (&message.thumbnail, &message.content) {
                    (Some(bytes), _) => {
                        let name = format!("{}|{}", message.chat, message.id);
                        images.push((name.clone(), bytes.clone()));
                        (None, Some(name))
                    }
                    (_, Content::Image { media, .. }) => (
                        media
                            .path
                            .as_deref()
                            .map(|p| p.to_string_lossy().into_owned()),
                        None,
                    ),
                    _ => (None, None),
                };
                let (video, seconds) = match &message.content {
                    Content::Video { seconds, .. } => (true, *seconds),
                    _ => (false, None),
                };
                let what = if video {
                    crate::i18n::gettext(locale, "Video")
                } else {
                    crate::i18n::gettext(locale, "Photo")
                };
                items_thumb(
                    &mut thumbs,
                    &key,
                    path,
                    thumb_key,
                    video,
                    seconds,
                    format!(
                        "{what}, {}",
                        crate::util::chat_stamp(locale, message.timestamp)
                    ),
                );
            }
        }
        replies.insert(
            "media".into(),
            Reply::Actions(vec![Action::ShowInfo(InfoView::Media(MediaTab::Media))]),
        );
        items.push(json!({
            "t": "media", "id": "media", "title": media_title(app), "detail": detail,
            "thumbs": thumbs, "space": 8,
        }));
    }
    // Our own details, under either of our ids, share no groups with us.
    if !shown.group && !shown.channel && !app.our_ids().contains(&id) {
        let groups = groups_in_common(app, id);
        if !groups.is_empty() {
            let listed = if app.info_expanded.common_groups {
                groups.len()
            } else {
                groups.len().min(COMMON_GROUPS_SHOWN)
            };
            items.push(json!({"t": "heading", "space": 8, "text":
                crate::i18n::ngettext(locale, "{} group in common", "{} groups in common", groups.len() as u32)
                    .replace("{}", &groups.len().to_string())}));
            let mut rows = Vec::new();
            for (group, name) in groups.iter().take(listed) {
                let key = format!("group:{group}");
                replies.insert(
                    key.clone(),
                    Reply::Actions(vec![Action::OpenChat(group.clone()), Action::CloseInfo]),
                );
                rows.push(json!({
                    "id": key, "name": name, "seed": group,
                    "avatar": app.avatar(group).map(|p| p.to_string_lossy().into_owned()),
                }));
            }
            items.push(json!({"t": "rows", "rows": rows}));
            let more = groups.len() - listed;
            if more > 0 {
                replies.insert("groups-more".into(), Reply::CommonGroups);
                items.push(json!({"t": "nav", "id": "groups-more", "symbol": symbol(Icon::Users),
                    "title": crate::i18n::ngettext(locale, "View all ({} more)", "View all ({} more)", more as u32)
                        .replace("{}", &more.to_string())}));
            }
        }
    }
    if shown.group && shown.members > 0 {
        let members = take_members(app, id);
        let roles = super::MemberRoles::of(app, id);
        items.push(json!({"t": "heading", "space": 8, "text":
            crate::i18n::gettext(locale, "Members ({})").replace("{}", &members.len().to_string())}));
        let mut rows = Vec::new();
        for (member, name) in members.iter().take(MEMBERS_SHOWN) {
            let key = format!("member:{member}");
            if Some(member.as_str()) != app.me.as_deref() {
                replies.insert(
                    key.clone(),
                    Reply::Actions(vec![Action::OpenInfo(member.clone())]),
                );
            }
            rows.push(json!({
                "id": key, "name": name, "seed": member,
                "avatar": app.avatar(member).map(|p| p.to_string_lossy().into_owned()),
                "tag": roles.roles.is_admin(member).then(|| crate::i18n::gettext(locale, "Group admin")),
            }));
        }
        items.push(json!({"t": "rows", "rows": rows}));
        let more = members.len().saturating_sub(MEMBERS_SHOWN);
        app.info_members = Some((id.to_owned(), members));
        if more > 0 {
            replies.insert(
                "members-more".into(),
                Reply::Actions(vec![Action::ShowInfo(InfoView::Members)]),
            );
            items.push(json!({"t": "nav", "id": "members-more", "symbol": symbol(Icon::Users),
                "title": crate::i18n::ngettext(locale, "View all ({} more)", "View all ({} more)", more as u32)
                    .replace("{}", &more.to_string())}));
        }
    }
    if shown.can_leave {
        replies.insert(
            "leave".into(),
            Reply::Actions(vec![Action::ShowDialog(Dialog::ConfirmLeaveGroup(
                id.to_owned(),
            ))]),
        );
        items.push(json!({
            "t": "button", "id": "leave", "danger": true, "space": 8,
            "title": if shown.channel {
                crate::i18n::gettext(locale, "Leave channel")
            } else {
                crate::i18n::gettext(locale, "Leave group")
            },
        }));
    }
    Built {
        page: json!({"key": id, "items": items}),
        replies,
        images,
    }
}

fn items_thumb(
    thumbs: &mut Vec<Value>,
    id: &str,
    path: Option<String>,
    key: Option<String>,
    video: bool,
    seconds: Option<u32>,
    label: String,
) {
    thumbs.push(json!({
        "id": id, "path": path, "key": key, "video": video, "label": label,
        "seconds": seconds.map(crate::util::duration),
    }));
}

/// What a listed picture does: the viewer's album, or the message itself.
fn open_message(app: &App, message: &Message) -> Vec<Action> {
    if app.open_chat.as_ref() == Some(&message.chat) && message.content.gallery_kind().is_some() {
        vec![Action::OpenSharedMedia {
            chat: message.chat.clone(),
            message: message.id.clone(),
        }]
    } else {
        // Inline GIFs and contacts opened from a different chat have no album
        // in the current viewer.
        vec![Action::OpenMessage {
            chat: message.chat.clone(),
            message: message.id.clone(),
        }]
    }
}

/// Reserves the page's rectangle and hands it to the column, when the column
/// draws this overview. Returns whether it did.
pub(super) fn page(app: &mut App, ui: &mut egui::Ui, shown: &Shown, overlay: bool) -> bool {
    if !eligible(app, ui.ctx(), shown, overlay) {
        return false;
    }
    let Built {
        page,
        replies,
        images,
    } = build(app, shown);
    REPLIES.with_borrow_mut(|map| *map = replies);
    // The strip along the pane's edge belongs to its resize handle.
    let mut rect = ui.available_rect_before_wrap();
    rect.min.x += 4.0;
    ui.allocate_rect(rect, Sense::hover());
    // A dialog or a popup of egui's would be under the column, so it steps aside.
    let covered = app.dialog.is_some()
        || app.image_preview.is_some()
        || app.sticker_view.is_some()
        || app.reaction_target.is_some()
        || (app.call.is_some() && !app.call_surface_hidden)
        || app.app_lock.is_locked()
        || app.dropping
        || egui::Popup::is_any_open(ui.ctx());
    if ui.is_rect_visible(rect) {
        column::submit(column::Frame {
            rect,
            clip: ui.clip_rect(),
            hidden: covered,
            json: page.to_string(),
            key: shown.id.clone(),
            images,
        });
    }
    true
}

/// Applies what the column reported since the last frame, as the egui page's
/// own clicks would have.
pub(super) fn apply(app: &mut App) {
    for id in column::take_events() {
        let reply = REPLIES.with_borrow(|map| map.get(&id).cloned());
        match reply {
            Some(Reply::Actions(actions)) => app.actions.extend(actions),
            Some(Reply::Description) => app.info_expanded.description = true,
            Some(Reply::CommonGroups) => app.info_expanded.common_groups = true,
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Chat;
    use crate::paths::AppDirs;
    use crate::settings::Settings;

    fn app_with(chats: Vec<Chat>) -> (App, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) =
            App::headless(AppDirs::under(directory.path()), Settings::default());
        app.chats = chats;
        if let Some(id) = app.chats.first().map(|chat| chat.id.clone()) {
            app.open_chat = Some(id.clone());
            app.info = Some(crate::model::InfoPanel {
                chat: id,
                view: InfoView::Overview,
            });
        }
        (app, directory)
    }

    const PERSON: &str = "15551234567@s.whatsapp.net";

    fn kinds(page: &Value) -> Vec<String> {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["t"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn a_contacts_page_lists_what_the_egui_page_does() {
        let (mut app, _dir) = app_with(vec![Chat::new(PERSON.into(), "Ada".into())]);
        let shown = Shown::of(&app, PERSON);
        let built = build(&mut app, &shown);
        let kinds = kinds(&built.page);
        assert_eq!(&kinds[..3], ["photo", "title", "line"], "{kinds:?}");
        assert!(kinds.contains(&"actions".to_owned()));
        assert!(kinds.contains(&"media".to_owned()));
        assert!(
            !kinds.contains(&"rows".to_owned()),
            "a person has no members"
        );
        let buttons = built.page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["t"] == "actions")
            .unwrap()["buttons"]
            .as_array()
            .unwrap()
            .clone();
        let expected = action_buttons(&app, &shown, false, true);
        assert_eq!(buttons.len(), expected.len());
        for (index, (_, title, actions)) in expected.into_iter().enumerate() {
            assert_eq!(buttons[index]["title"], title);
            assert_eq!(
                built.replies[&format!("act:{index}")],
                Reply::Actions(actions)
            );
        }
        assert_eq!(
            built.replies["media"],
            Reply::Actions(vec![Action::ShowInfo(InfoView::Media(MediaTab::Media))])
        );
    }

    #[test]
    fn a_click_does_what_the_egui_control_did() {
        let (mut app, _dir) = app_with(vec![Chat::new(PERSON.into(), "Ada".into())]);
        let shown = Shown::of(&app, PERSON);
        let built = build(&mut app, &shown);
        REPLIES.with_borrow_mut(|map| *map = built.replies);
        column::inject("act:0");
        column::inject("media");
        column::inject("gone");
        apply(&mut app);
        assert_eq!(app.actions.len(), 3);
        assert!(matches!(app.actions[0], Action::StartChat { .. }));
        assert_eq!(
            app.actions[2],
            Action::ShowInfo(InfoView::Media(MediaTab::Media))
        );
        // Read more and View all are the page's own state.
        REPLIES.with_borrow_mut(|map| {
            map.insert("description".into(), Reply::Description);
            map.insert("groups-more".into(), Reply::CommonGroups);
        });
        column::inject("description");
        column::inject("groups-more");
        apply(&mut app);
        assert!(app.info_expanded.description && app.info_expanded.common_groups);
    }

    #[test]
    fn a_group_page_lists_members_and_leave() {
        let mut group = Chat::new("120363011122233344@g.us".into(), "Family".into());
        group.participants = (0..13)
            .map(|n| format!("4915{n:07}@s.whatsapp.net"))
            .collect();
        let (mut app, _dir) = app_with(vec![group]);
        let shown = Shown::of(&app, "120363011122233344@g.us");
        let built = build(&mut app, &shown);
        let rows = built.page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["t"] == "rows")
            .unwrap()["rows"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(rows, MEMBERS_SHOWN);
        assert_eq!(
            built.replies["members-more"],
            Reply::Actions(vec![Action::ShowInfo(InfoView::Members)])
        );
    }

    #[test]
    fn the_column_gives_way_to_egui_where_it_has_no_control() {
        let ctx = egui::Context::default();
        let mut chat = Chat::new(PERSON.into(), "Ada".into());
        chat.group_description = Some("Plain words".into());
        let (mut app, _dir) = app_with(vec![chat]);
        // A headless window hosts nothing.
        let shown = Shown::of(&app, PERSON);
        assert!(!eligible(&app, &ctx, &shown, false));
        column::begin(&ctx);
        assert!(eligible(&app, &ctx, &shown, false));
        assert!(!eligible(&app, &ctx, &shown, true), "an overlaid panel");
        app.contact_edit = Some((String::new(), String::new()));
        assert!(!eligible(&app, &ctx, &shown, false), "an editor is open");
        app.contact_edit = None;
        app.info_media_failed = true;
        assert!(
            !eligible(&app, &ctx, &shown, false),
            "the retry line is egui's"
        );
    }

    #[test]
    fn only_plain_descriptions_reach_the_column() {
        assert!(plain("Everything for the family. Sunday at one."));
        assert!(!plain("Rules: *bold* matters"));
        assert!(!plain("Join https://example.org today"));
        assert!(!plain("See example.com"));
        assert!(!plain("Ping @Ana"));
        assert!(plain("e.g. a plain list, etc."));
    }
}
