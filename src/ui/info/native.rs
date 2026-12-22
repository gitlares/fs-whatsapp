//! Inspector snapshots and replies. A click resolves only against the
//! account, conversation and page that offered its control.

use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::{Value, json};

use super::pages;
use super::{
    COMMON_GROUPS_SHOWN, DESCRIPTION_LINES, MEMBERS_SHOWN, Shown, action_buttons, groups_in_common,
    media_title, take_members, view_photo,
};
use crate::app::App;
use crate::macos::info_column as column;
use crate::model::{Action, ChatMedia, Content, Dialog, InfoView, MediaTab, Message};
pub(super) type Owner = (String, String, InfoView);

/// What an item's id does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Reply {
    Actions(Vec<Action>),
    /// Read more under the description.
    Description,
    /// View all under the groups in common.
    CommonGroups,
    Offset(usize),
    Save,
}

thread_local! {
    /// What each id of the page last drawn does, for the next frame's clicks.
    static OWNER: RefCell<Option<Owner>> = const { RefCell::new(None) };
    static REPLIES: RefCell<HashMap<String, Reply>> = RefCell::new(HashMap::new());
}

/// The page, what each id does, and the pictures it names by bytes.
#[derive(Default)]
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

    pages::editors(app, shown, &mut items, &mut replies);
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
            json!({"id": key, "title": title, "symbol": icon})
        })
        .collect();
    let mut actions = json!({"t": "actions", "buttons": buttons});
    actions["space"] = json!(4);
    items.push(actions);
    if let Some(control) = super::super::blocking::control(app, id) {
        if control.enabled {
            replies.insert("block".into(), Reply::Actions(vec![control.action]));
        }
        items.push(json!({
            "t": "button", "id": "block", "symbol": "nosign",
            "title": control.text, "enabled": control.enabled,
        }));
    }
    if let Some(description) = shown.description.as_deref() {
        let runs:Vec<_>=crate::markup::parse(&app.resolve_mention_tokens(description),&[]).into_iter().enumerate().map(|(index,span)|{
            let target=span.link.map(|url|{
                let key=format!("open-link:{index}");
                replies.insert(key.clone(),Reply::Actions(vec![Action::OpenUrl(url)]));
                key
            });
            json!({"text":span.text,"bold":span.bold,"italic":span.italic,"mono":span.mono,"strike":span.strike,"link":target})
        }).collect();
        replies.insert("description".into(), Reply::Description);
        items.push(json!({"t": "heading", "text": crate::i18n::gettext(locale, "Description"), "space": 8}));
        items.push(json!({
            "t": "description", "runs": runs, "lines": DESCRIPTION_LINES,
            "expanded": app.info_expanded.description, "id": "description",
            "more": crate::i18n::gettext(locale, "Read more"),
        }));
    }
    pages::admin(app, shown, &mut items, &mut replies);
    if app.info_media_allowed() {
        if app.info_media_failed {
            pages::failed(app, &mut items, &mut replies);
        }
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
                thumbs.push(thumb(app, message, index, &mut replies, &mut images));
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
            for (index, (group, name)) in groups.iter().take(listed).enumerate() {
                let key = format!("group:{index}");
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
                items.push(json!({"t": "nav", "id": "groups-more", "symbol": "person.2",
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
        let rows = pages::rows(
            app,
            id,
            &roles,
            members.iter().take(MEMBERS_SHOWN),
            &mut replies,
        );
        items.push(json!({"t":"rows","rows":rows}));
        let more = members.len().saturating_sub(MEMBERS_SHOWN);
        app.info_members = Some((id.to_owned(), members));
        if more > 0 {
            replies.insert(
                "members-more".into(),
                Reply::Actions(vec![Action::ShowInfo(InfoView::Members)]),
            );
            items.push(json!({"t": "nav", "id": "members-more", "symbol": "person.2",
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

pub(super) fn thumb(
    app: &App,
    message: &Message,
    index: usize,
    replies: &mut HashMap<String, Reply>,
    images: &mut Vec<(String, Vec<u8>)>,
) -> Value {
    let locale = app.locale;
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
    let label = format!(
        "{what}, {}",
        crate::util::chat_stamp(locale, message.timestamp)
    );
    json!({"id":key,"path":path,"key":thumb_key,"video":video,"label":label,
        "seconds": seconds.map(crate::util::duration)})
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
        let mut actions = vec![Action::OpenMessage {
            chat: message.chat.clone(),
            message: message.id.clone(),
        }];
        if app.inspector.kind == 0 {
            actions.push(Action::CloseInfo);
        }
        actions
    }
}

/// All geometry and presentation decisions belong to the containing pane.
/// The column receives only point coordinates, controls and a scoped reply map.
pub(super) fn submit(built: Built, owner: Owner, rect: [f32; 4], overlay: bool) {
    let Built {
        page,
        replies,
        images,
    } = built;
    OWNER.set(Some(owner));
    REPLIES.with_borrow_mut(|map| *map = replies);
    column::submit(column::Frame {
        rect,
        clip: rect,
        hidden: false,
        overlay,
        key: page["key"].as_str().unwrap_or_default().to_owned(),
        json: page.to_string(),
        images,
    });
}

pub(crate) fn discard() {
    OWNER.take();
    REPLIES.with_borrow_mut(HashMap::clear);
    column::take_events();
}

pub(super) fn apply(app: &mut App, owner: &Owner) {
    if OWNER.with_borrow(|current| current.as_ref() != Some(owner)) {
        discard();
        return;
    }
    for id in column::take_events() {
        if let Some(event) = id.strip_prefix("notes:")
            && owner.2 == InfoView::Notes
        {
            super::notes::apply(app, event);
            continue;
        }
        if let Some(query) = id.strip_prefix("media-query:")
            && matches!(owner.2, InfoView::Media(_))
        {
            app.info_media_search.query = query.into();
            continue;
        }
        if let Some(query) = id.strip_prefix("members-query:")
            && owner.2 == InfoView::Members
        {
            app.info_member_search = query.into();
            continue;
        }
        if owner.2 == InfoView::Overview && pages::edit(app, &id) {
            continue;
        }
        let reply = REPLIES.with_borrow(|map| map.get(&id).cloned());
        match reply {
            Some(Reply::Actions(actions)) => app.actions.extend(actions),
            Some(Reply::Description) => app.info_expanded.description = true,
            Some(Reply::CommonGroups) => {
                app.info_expanded.common_groups = true;
                app.info_focus = Some(crate::app::InfoFocus::CommonGroup(COMMON_GROUPS_SHOWN));
            }
            Some(Reply::Offset(offset)) => app.info_media_search.offset = offset,
            Some(Reply::Save) => pages::save(app, &owner.1),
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
    fn a_contact_offers_all_available_actions() {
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
    fn a_click_resolves_against_its_original_subject() {
        let (mut app, _dir) = app_with(vec![Chat::new(PERSON.into(), "Ada".into())]);
        let shown = Shown::of(&app, PERSON);
        let built = build(&mut app, &shown);
        REPLIES.with_borrow_mut(|map| *map = built.replies);
        let owner = (
            app.account().id.to_string(),
            PERSON.to_owned(),
            InfoView::Overview,
        );
        OWNER.set(Some(owner.clone()));
        column::inject("act:0");
        column::inject("media");
        column::inject("gone");
        apply(&mut app, &owner);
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
        apply(&mut app, &owner);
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
    fn group_admin_actions_come_from_the_current_member_roles() {
        let id = "120363011122233344@g.us";
        let mut group = Chat::new(id.into(), "Family".into());
        group.admin = true;
        group.participants = vec![PERSON.into()];
        group.group_description = Some("Read *this* https://example.org/".into());
        let (mut app, _dir) = app_with(vec![group]);
        let shown = Shown::of(&app, id);
        let page = build(&mut app, &shown);
        assert!(page.replies.contains_key("permissions"));
        assert!(page.replies.keys().any(|k| k.starts_with("open-link:")));
        assert_eq!(
            page.replies[&format!("remove:{PERSON}")],
            Reply::Actions(vec![Action::ShowDialog(Dialog::ConfirmRemoveMember {
                chat: id.into(),
                member: PERSON.into()
            })])
        );
        app.chats[0].admin = false;
        let shown = Shown::of(&app, id);
        let page = build(&mut app, &shown);
        assert!(!page.replies.contains_key("permissions"));
        assert!(!page.replies.contains_key(&format!("remove:{PERSON}")));
    }

    #[test]
    fn a_media_search_finds_links_and_pages_only_the_visible_results() {
        use crate::model::{ChatLink, ChatMedia};
        let (mut app, _dir) = app_with(vec![Chat::new(PERSON.into(), "Ada".into())]);
        app.set_info_media(ChatMedia {
            chat: PERSON.into(),
            links: (0..61)
                .map(|i| ChatLink {
                    message: i.to_string(),
                    timestamp: 123,
                    url: format!("https://example.org/{i}"),
                    title: Some("Mi página".into()),
                })
                .collect(),
            ..Default::default()
        });
        app.info_media_search.query = "pagina".into();
        let page = pages::media(&mut app, PERSON, MediaTab::Media, false);
        assert_eq!(
            app.actions.last(),
            Some(&Action::ShowInfo(InfoView::Media(MediaTab::Links)))
        );
        assert_eq!(page.replies["next"], Reply::Offset(60));
        assert!(!page.replies.contains_key("url:60"));
        app.info_media_search.offset = 60;
        let page = pages::media(&mut app, PERSON, MediaTab::Links, false);
        assert_eq!(page.replies["previous"], Reply::Offset(0));
        assert_eq!(
            page.replies["url:60"],
            Reply::Actions(vec![Action::OpenUrl("https://example.org/60".into())])
        );
        app.info_media_search.query = "nothing here".into();
        let page = pages::media(&mut app, PERSON, MediaTab::Links, false);
        assert_eq!(app.info_media_search.offset, 0);
        assert!(!page.replies.contains_key("url:60"));
    }

    #[test]
    fn contact_fields_apply_the_latest_edit_before_submit() {
        let (mut app, _dir) = app_with(vec![Chat::new(PERSON.into(), "Ada".into())]);
        app.contact_edit = Some(("Ada".into(), String::new()));
        let shown = Shown::of(&app, PERSON);
        let page = build(&mut app, &shown);
        let owner = (
            app.account().id.to_string(),
            PERSON.to_owned(),
            InfoView::Overview,
        );
        REPLIES.with_borrow_mut(|map| *map = page.replies);
        OWNER.set(Some(owner.clone()));
        column::inject("last:Lovelace");
        column::inject("save");
        apply(&mut app, &owner);
        assert_eq!(
            app.actions.last(),
            Some(&Action::SaveContact {
                id: PERSON.into(),
                first: "Ada".into(),
                last: "Lovelace".into()
            })
        );
        discard();
    }

    #[test]
    fn events_discarded_when_changing_accounts() {
        let (mut app, _dir) = app_with(vec![Chat::new(PERSON.into(), "Ada".into())]);
        let owner = (
            app.account().id.to_string(),
            PERSON.to_owned(),
            InfoView::Media(MediaTab::Media),
        );
        OWNER.set(Some(owner.clone()));
        column::inject("media-query:example");
        apply(&mut app, &owner);
        assert_eq!(app.info_media_search.query, "example");
        column::inject("media-query:other");
        apply(&mut app, &("different".to_owned(), owner.1, owner.2));
        assert_eq!(app.info_media_search.query, "example");
    }
}
