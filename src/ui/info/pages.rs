//! Inspector pages share the native column and its action table.

use super::native::{self, Built, Reply};
use super::{MemberRoles, Shown, domain, member_matches, tab_label, take_members};
use crate::app::App;
use crate::group_admin::{LinkState, MemberChange, Permission};
use crate::i18n::gettext;
use crate::model::{Action, Content, Dialog, InfoView, MediaTab};
use serde_json::{Value, json};
use std::collections::HashMap;

type Replies = HashMap<String, Reply>;

fn action(replies: &mut Replies, key: &str, title: &str, symbol: &str, action: Action) -> Value {
    replies.insert(key.into(), Reply::Actions(vec![action]));
    json!({"t":"button","id":key,"title":title,"symbol":symbol})
}

pub(super) fn failed(app: &App, items: &mut Vec<Value>, replies: &mut Replies) {
    items
        .push(json!({"t":"line","text":gettext(app.locale,"Could not list the media."),"size":13}));
    items.push(action(
        replies,
        "retry",
        &gettext(app.locale, "Try again"),
        "arrow.clockwise",
        Action::RetryInfoMedia,
    ));
}

pub(super) fn media(app: &mut App, chat: &str, mut tab: MediaTab, overlay: bool) -> Built {
    // A single page bounds decoded thumbnails and the number of live AppKit controls.
    const PAGE: usize = 60;
    let mut built = Built::default();
    let replies = &mut built.replies;
    let locale = app.locale;
    let mut search = std::mem::take(&mut app.info_media_search);
    let mut items = vec![
        json!({"t":"search","id":"media-query:","hint":gettext(locale,"Search by name or type"),"text":search.query}),
    ];
    let tabs = [MediaTab::Media, MediaTab::Docs, MediaTab::Links];
    if let Some(listing) = app.info_media.as_ref().filter(|m| m.chat == chat)
        && search.update(listing)
        && !search.query.trim().is_empty()
        && search.indices(tab).is_empty()
        && let Some(found) = tabs.into_iter().find(|t| !search.indices(*t).is_empty())
    {
        tab = found;
        app.actions.push(Action::ShowInfo(InfoView::Media(tab)));
    }
    if search.page_tab != Some(tab) {
        search.page_tab = Some(tab);
        search.offset = 0;
    }
    let buttons: Vec<_> = tabs
        .into_iter()
        .map(|choice| {
            let count = search.indices(choice).len();
            let mut title = tab_label(app, choice);
            if count > 0 {
                title.push_str(&format!(" {count}"));
            }
            let key = format!("tab:{choice:?}");
            let mut b = action(
                replies,
                &key,
                &title,
                "",
                Action::ShowInfo(InfoView::Media(choice)),
            );
            b["selected"] = json!(choice == tab);
            b
        })
        .collect();
    items.push(json!({"t":"actions","buttons":buttons}));
    if let Some(listing) = app.info_media.as_ref().filter(|m| m.chat == chat) {
        let cut = match tab {
            MediaTab::Media => listing.media_truncated,
            MediaTab::Docs => listing.docs_truncated,
            MediaTab::Links => listing.links_truncated,
        };
        if cut {
            items.push(json!({"t":"line","text":gettext(locale,"Only the newest items are listed."),"tone":"dim","size":12}));
        }
        let indices = search.indices(tab);
        if indices.is_empty() {
            let label = if !search.query.trim().is_empty() {
                gettext(locale, "No results")
            } else {
                match tab {
                    MediaTab::Media => gettext(locale, "No media"),
                    MediaTab::Docs => gettext(locale, "No documents"),
                    MediaTab::Links => gettext(locale, "No links"),
                }
            };
            items.push(json!({"t":"line","text":label,"size":14}));
        }
        let start = search.offset.min(indices.len());
        let end = (start + PAGE).min(indices.len());
        if start > 0 {
            replies.insert("previous".into(), Reply::Offset(start.saturating_sub(PAGE)));
            items.push(json!({"t":"button","id":"previous","title":gettext(locale,"Previous"),"symbol":"chevron.left"}));
        }
        let slice = &indices[start..end];
        match tab {
            MediaTab::Media => {
                for chunk in slice.chunks(3) {
                    let thumbs: Vec<_> = chunk
                        .iter()
                        .map(|&i| {
                            native::thumb(app, &listing.media[i], i, replies, &mut built.images)
                        })
                        .collect();
                    items.push(json!({"t":"grid","thumbs":thumbs}));
                }
            }
            MediaTab::Docs => {
                for &i in slice {
                    let message = &listing.docs[i];
                    let Content::Document {
                        file_name,
                        media,
                        pages,
                        ..
                    } = &message.content
                    else {
                        continue;
                    };
                    let mut actions = vec![Action::OpenMessage {
                        chat: message.chat.clone(),
                        message: message.id.clone(),
                    }];
                    if overlay {
                        actions.push(Action::CloseInfo);
                    }
                    let key = format!("doc:{i}");
                    replies.insert(key.clone(), Reply::Actions(actions));
                    let mut detail = Vec::new();
                    detail.extend(crate::ui::conversation::page_count(locale, *pages));
                    detail.push(crate::util::bytes(media.size));
                    detail.push(crate::util::chat_stamp(locale, message.timestamp));
                    items.push(json!({"t":"nav","id":key,"title":file_name,"symbol":"doc.text","detail":detail.join(" · ")}));
                }
            }
            MediaTab::Links => {
                for &i in slice {
                    let link = &listing.links[i];
                    let key = format!("url:{i}");
                    replies.insert(
                        key.clone(),
                        Reply::Actions(vec![Action::OpenUrl(link.url.clone())]),
                    );
                    let detail = format!(
                        "{} · {}",
                        domain(&link.url),
                        crate::util::chat_stamp(locale, link.timestamp)
                    );
                    items.push(json!({"t":"nav","id":key,"title":link.title.as_deref().unwrap_or(&link.url),"symbol":"link","detail":detail}));
                }
            }
        }
        if end < indices.len() {
            replies.insert("next".into(), Reply::Offset(end));
            items.push(json!({"t":"button","id":"next","title":gettext(locale,"Next"),"symbol":"chevron.right"}));
        }
    } else if app.info_media_failed {
        failed(app, &mut items, replies);
    } else if app.info_media_pending {
        items.push(json!({"t":"line","text":gettext(locale,"Loading…"),"size":13}));
    }
    built.page = json!({"key":search.offset,"items":items});
    app.info_media_search = search;
    built
}

pub(super) fn rows<'a>(
    app: &App,
    chat: &str,
    roles: &MemberRoles,
    members: impl Iterator<Item = &'a (String, String)>,
    replies: &mut Replies,
) -> Vec<Value> {
    let ours: Vec<_> = roles.ours.iter().map(String::as_str).collect();
    let mut snapshot = Vec::new();
    for (member, name) in members {
        let key = format!("member:{member}");
        if app.me.as_deref() != Some(member.as_str()) {
            replies.insert(
                key.clone(),
                Reply::Actions(vec![Action::OpenInfo(member.clone())]),
            );
        }
        let mut choices = Vec::new();
        for change in roles.roles.changes(member, &ours) {
            let title = match change {
                MemberChange::Promote => gettext(app.locale, "Make group admin"),
                MemberChange::Demote => gettext(app.locale, "Dismiss as admin"),
                MemberChange::Remove => gettext(app.locale, "Remove from group"),
            };
            let action = match change {
                MemberChange::Remove => Action::ShowDialog(Dialog::ConfirmRemoveMember {
                    chat: chat.into(),
                    member: member.clone(),
                }),
                _ => Action::ChangeGroupMember {
                    chat: chat.into(),
                    member: member.clone(),
                    change,
                },
            };
            let id = format!("{}:{member}", change.kind());
            replies.insert(id.clone(), Reply::Actions(vec![action]));
            choices.push(json!({"title":title,"id":id}));
        }
        let avatar = app
            .avatars
            .get(member)
            .and_then(Option::as_ref)
            .map(|p| p.to_string_lossy().into_owned());
        let tag = roles
            .roles
            .is_admin(member)
            .then(|| gettext(app.locale, "Group admin"));
        snapshot.push(json!({
            "id": key, "name": name, "seed": member,
            "avatar": avatar, "tag": tag, "choices": choices,
        }));
    }
    snapshot
}

pub(super) fn members(app: &mut App, id: &str) -> Built {
    let mut built = Built::default();
    let members = take_members(app, id);
    let query = app.info_member_search.trim();
    let needle = crate::util::search_key(query);
    let digits: String = query.chars().filter(char::is_ascii_digit).collect();
    let shown = members.iter().filter(|(member, name)| {
        needle.is_empty() || member_matches(member, name, &needle, &digits)
    });
    let visible = rows(
        app,
        id,
        &MemberRoles::of(app, id),
        shown,
        &mut built.replies,
    );
    let mut items = vec![
        json!({"t":"search","id":"members-query:","text":app.info_member_search,"hint":gettext(app.locale,"Search name or number")}),
    ];
    if visible.is_empty() {
        items.push(json!({"t":"line","text":gettext(app.locale,"No results"),"size":13}));
    } else {
        items.push(json!({"t":"rows","rows":visible}));
    }
    app.info_members = Some((id.into(), members));
    built.page = json!({"key":"members","items":items});
    built
}

pub(super) fn permissions(app: &App, chat: &str) -> Built {
    let mut built = Built::default();
    let saving = app.group_saving.contains(chat);
    let mut items = Vec::new();
    for (index, &permission) in Permission::ALL.iter().enumerate() {
        if index == 0 || permission == Permission::ApproveMembers {
            let heading = if index == 0 {
                gettext(app.locale, "Members can:")
            } else {
                gettext(app.locale, "Admins can:")
            };
            items.push(json!({"t":"heading","text":heading}));
        }
        let id = format!("permission:{index}");
        let value = app.chat(chat).and_then(|row| permission.value(row));
        if let Some(old) = value
            && !saving
        {
            built.replies.insert(
                id.clone(),
                Reply::Actions(vec![Action::SetGroupPermission {
                    chat: chat.into(),
                    permission,
                    members: !old,
                }]),
            );
        }
        items.push(json!({"t":"permission","id":id,"title":permission.label(app.locale),"detail":permission.description(app.locale),
            "value":value,"enabled":value.is_some()&&!saving}));
    }
    if saving {
        items.push(json!({"t":"line","text":gettext(app.locale,"Saving…"),"size":13}));
    }
    built.page = json!({"key":"permissions","items":items});
    built
}

pub(super) fn admin(app: &mut App, shown: &Shown, items: &mut Vec<Value>, replies: &mut Replies) {
    let id = &shown.id;
    let locale = app.locale;
    if let Some(comm) = app
        .chat(id)
        .and_then(|chat| app.community_of_chat(chat))
        .cloned()
    {
        let (data, actions) = crate::ui::communities::info_items(app, &comm, id);
        items.push(json!({"t":"heading","text":data["title"]}));
        items.push(json!({"t":"line","text":data["subtitle"],"size":13}));
        for row in ["buttons", "rows", "end"]
            .map(|key| &data[key])
            .into_iter()
            .flat_map(|v| {
                v.as_array()
                    .map_or_else(|| std::slice::from_ref(v), Vec::as_slice)
            })
        {
            let Some(i) = row["tag"].as_u64() else {
                continue;
            };
            let key = format!("community:{i}");
            if let Some(a) = actions.get(i as usize - 1)
                && row["disabled"] != true
            {
                replies.insert(key.clone(), Reply::Actions(vec![a.clone()]));
            }
            let detail = row["join"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| row["detail"].as_str());
            items.push(json!({"t":"nav","title":row["title"],"detail":detail,"id":key,"symbol":"person.2"}));
        }
    }
    if shown.can_edit_info && !app.group_saving.contains(id) {
        let unnamed =
            shown.subject.trim().is_empty() || (shown.subject == "Group" && !shown.subject_known);
        let name = if unnamed {
            String::new()
        } else {
            shown.subject.clone()
        };
        let mut buttons = vec![
            action(
                replies,
                "rename",
                &gettext(locale, "Edit group name"),
                "pencil",
                Action::EditGroupName(name),
            ),
            action(
                replies,
                "edit-description",
                &gettext(locale, "Group description"),
                "square.and.pencil",
                Action::EditGroupDescription(shown.description.clone().unwrap_or_default()),
            ),
            action(
                replies,
                "picture",
                &gettext(locale, "Change photo"),
                "photo",
                Action::PickGroupPicture(id.clone()),
            ),
        ];
        if app.avatar_full(id).or_else(|| app.avatar(id)).is_some() {
            buttons.push(action(
                replies,
                "remove-picture",
                &gettext(locale, "Remove photo"),
                "trash",
                Action::RemoveGroupPicture(id.clone()),
            ));
        }
        items.push(json!({"t":"actions","buttons":buttons}));
    }
    if shown.can_manage {
        items.push(action(
            replies,
            "permissions",
            &gettext(locale, "Group permissions"),
            "gearshape",
            Action::ShowInfo(InfoView::Permissions),
        ));
    }
    if shown.can_add {
        items.push(action(
            replies,
            "add-members",
            &gettext(locale, "Add members"),
            "person.badge.plus",
            Action::ShowDialog(Dialog::AddGroupMembers(id.clone())),
        ));
    }
    if !shown.can_share_link {
        return;
    }
    items.push(json!({"t":"heading","text":gettext(locale,"Invite via link")}));
    let state = app
        .info_invite
        .as_ref()
        .filter(|(chat, _)| chat == id)
        .map(|(_, state)| state.clone());
    if state.is_none() {
        app.actions.push(Action::FetchInviteLink(id.clone()));
    }
    let state = state.unwrap_or(LinkState::Loading);
    let text = match &state {
        LinkState::Known(link) => link.as_str().to_owned(),
        LinkState::Loading => gettext(locale, "Getting the link…").into_owned(),
        LinkState::Failed(error) => error.link_message(locale).to_string(),
    };
    items.push(json!({"t":"line","text":text,"size":12.5,"selectable":true}));
    let mut buttons = Vec::new();
    match state {
        LinkState::Loading => return,
        LinkState::Known(_) => buttons.push(action(
            replies,
            "copy-link",
            &gettext(locale, "Copy link"),
            "doc.on.doc",
            Action::CopyInviteLink(id.clone()),
        )),
        LinkState::Failed(_) => buttons.push(action(
            replies,
            "retry-link",
            &gettext(locale, "Try again"),
            "arrow.clockwise",
            Action::FetchInviteLink(id.clone()),
        )),
    }
    if shown.can_manage {
        buttons.push(action(
            replies,
            "reset-link",
            &gettext(locale, "Reset link"),
            "arrow.counterclockwise",
            Action::ShowDialog(Dialog::ConfirmResetInviteLink(id.clone())),
        ));
    }
    items.push(json!({"t":"actions","buttons":buttons}));
}

pub(super) fn editors(app: &App, shown: &Shown, items: &mut Vec<Value>, replies: &mut Replies) {
    let locale = app.locale;
    let cancel = if let Some((first, last)) = &app.contact_edit
        && shown.phone.is_some()
        && app.me.as_ref() != Some(&shown.id)
    {
        items.push(json!({"t":"fields","id":"contact","fields":[{"hint":gettext(locale,"First name"),"text":first,"id":"first:"},{"hint":gettext(locale,"Last name"),"text":last,"id":"last:"}]}));
        Action::CloseContactEdit
    } else if !shown.can_edit_info || app.group_saving.contains(&shown.id) {
        return;
    } else if let Some(name) = &app.group_name_edit {
        items.push(json!({"t":"fields","id":"name","fields":[{"hint":gettext(locale,"Group name"),"text":name,"id":"name:"}]}));
        Action::CloseGroupName
    } else if let Some(description) = &app.group_description_edit {
        items.push(json!({"t":"editor","id":"description:","text":description,"hint":gettext(locale,"Group description"),"title":gettext(locale,"Group description"),"enabled":true}));
        Action::CloseGroupDescription
    } else {
        return;
    };
    let cancel = action(
        replies,
        "cancel",
        &gettext(locale, "Cancel"),
        "xmark",
        cancel,
    );
    replies.insert("save".into(), Reply::Save);
    items.push(json!({"t":"actions","buttons":[cancel,{"id":"save","title":gettext(locale,"Save"),"symbol":"checkmark"}]}));
}

pub(super) fn edit(app: &mut App, id: &str) -> bool {
    let Some((key, text)) = id.split_once(':') else {
        return false;
    };
    let field = match key {
        "first" => app.contact_edit.as_mut().map(|s| &mut s.0),
        "last" => app.contact_edit.as_mut().map(|s| &mut s.1),
        "name" => app.group_name_edit.as_mut(),
        "description" => app.group_description_edit.as_mut(),
        _ => None,
    };
    if let Some(field) = field {
        *field = text.into();
        return true;
    }
    false
}

pub(super) fn save(app: &mut App, id: &str) {
    let action = if let Some((first, last)) = &app.contact_edit {
        Action::SaveContact {
            id: id.into(),
            first: first.clone(),
            last: last.clone(),
        }
    } else if let Some(name) = &app.group_name_edit {
        let name = name.trim();
        if name.is_empty() || app.chat(id).is_some_and(|row| row.name == name) {
            Action::CloseGroupName
        } else {
            Action::SetGroupName {
                chat: id.into(),
                name: name.into(),
            }
        }
    } else if let Some(description) = &app.group_description_edit {
        Action::SetGroupDescription {
            chat: id.into(),
            description: description.clone(),
        }
    } else {
        return;
    };
    if !app.actions.contains(&action) {
        app.actions.push(action);
    }
}
