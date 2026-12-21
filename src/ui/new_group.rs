//! Native group creation and adding members to an existing group.
use crate::app::App;
use crate::i18n::{gettext, ngettext, pgettext};
use crate::macos::sheet::{Button, Event, Field, Picker, Role, Row, Spec};
use crate::model::{Action, Dialog, GROUP_NAME_LIMIT};
use crate::new_group::Stage;

#[cfg(test)]
#[path = "../demo/new_group_fixture.rs"]
mod fixture;
#[cfg(test)]
pub(crate) use fixture::{member_row_id, name_field_id, show};

pub(super) fn active(app: &App, dialog: &Dialog) -> bool {
    matches!(dialog, Dialog::NewChat | Dialog::AddGroupMembers(_)) && app.new_group.is_some()
}

pub(super) fn spec(app: &App, key: String) -> Option<Spec> {
    let draft = app.new_group.as_ref()?;
    let locale = app.locale;
    let cancel = Button::new(gettext(locale, "Close"), Role::Cancel);
    let back = Button::new(gettext(locale, "Back"), Role::Normal).enabled(!draft.creating);
    let count = draft.members.len();
    if draft.stage == Stage::Naming {
        let mut names = draft
            .members
            .iter()
            .take(8)
            .map(|id| app.display_name(id))
            .collect::<Vec<_>>()
            .join(", ");
        if count > 8 {
            names.push('…');
        }
        let heading = ngettext(
            locale,
            "{count} member besides you",
            "{count} members besides you",
            count as u32,
        )
        .replace("{count}", &count.to_string());
        let photo = if draft.picture.is_some() {
            gettext(locale, "Change photo")
        } else {
            gettext(locale, "Add group photo")
        };
        return Some(Spec {
            key,
            title: gettext(locale, "New group").into_owned(),
            icon: draft
                .picture
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            fields: vec![Field {
                id: "subject".into(),
                initial: draft.name.clone(),
                placeholder: gettext(locale, "Group name (required)").into_owned(),
                disabled: draft.creating,
                ..Field::default()
            }],
            busy: draft
                .creating
                .then(|| gettext(locale, "Creating the group…").into_owned()),
            note: Some(format!(
                "{}/{GROUP_NAME_LIMIT} · {heading}\n{names}",
                draft.name.chars().count()
            )),
            buttons: vec![
                Button::new(gettext(locale, "Create"), Role::Primary).enabled(draft.can_create()),
                back,
                Button::new(photo, Role::Normal).enabled(!draft.creating),
                Button::new(gettext(locale, "Remove photo"), Role::Normal)
                    .enabled(!draft.creating && draft.picture.is_some()),
                cancel,
            ],
            ..Spec::default()
        });
    }

    let adding = draft.adding.is_some();
    let ready = if adding {
        draft.can_add()
    } else {
        draft.can_advance()
    };
    let busy = draft.creating;
    let needle = crate::util::search_key(app.new_chat_search.trim());
    let members: std::collections::HashSet<_> = draft.members.iter().map(String::as_str).collect();
    let mut contacts = super::dialogs::contact_choices(app, &needle);
    contacts.retain(|contact| draft.offers(&contact.id));
    // Keep checked contacts above the search results so they can always be
    // removed, even when the current query targets somebody else.
    if !needle.is_empty() {
        let displayed: std::collections::HashSet<_> =
            contacts.iter().map(|c| c.id.clone()).collect();
        for member in &draft.members {
            if !displayed.contains(member) && !app.chat(member).is_some_and(|chat| chat.locked) {
                contacts.push(crate::model::Contact {
                    id: member.clone(),
                    ..Default::default()
                });
            }
        }
    }
    let mut rows = Vec::with_capacity(contacts.len());
    for contact in contacts {
        let id = contact.id;
        let title = app.display_name(&id);
        let subtitle = crate::model::phone_of(&id)
            .map(crate::util::phone)
            .filter(|phone| *phone != title)
            .unwrap_or_default();
        rows.push(Row {
            checked: members.contains(id.as_str()),
            enabled: !busy,
            title,
            subtitle,
            // Opening the picker must not start a download for every contact.
            avatar: app
                .avatars
                .get(&id)
                .and_then(Option::as_ref)
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            seed: id.clone(),
            id,
        });
    }
    rows.sort_by_key(|row| !row.checked);
    let next = if adding {
        pgettext(locale, "add group members", "Add")
    } else {
        gettext(locale, "Next")
    };
    Some(Spec {
        key,
        title: if adding {
            gettext(locale, "Add members")
        } else {
            gettext(locale, "Add group members")
        }
        .into_owned(),
        note: Some(
            ngettext(locale, "{count} selected", "{count} selected", count as u32)
                .replace("{count}", &count.to_string()),
        ),
        busy: busy.then(|| gettext(locale, "Loading…").into_owned()),
        picker: Some(Picker {
            placeholder: gettext(locale, "Search contacts").into_owned(),
            search: app.new_chat_search.clone(),
            rows,
            clear_on_pick: true,
            empty: gettext(locale, "No matching contacts").into_owned(),
            ..Picker::default()
        }),
        buttons: vec![
            Button::new(next, Role::Primary).enabled(ready),
            back,
            cancel,
        ],
        ..Spec::default()
    })
}

pub(super) fn answer(app: &mut App, event: &Event) {
    let Some(draft) = app.new_group.as_ref() else {
        return;
    };
    let stage = draft.stage;
    let cancel = if stage == Stage::Choosing { 2 } else { 4 };
    if matches!(event.kind.as_str(), "cancel" | "close")
        || (event.kind == "button" && event.index == cancel)
    {
        app.actions.push(Action::CloseDialog);
        return;
    }
    if draft.creating {
        return;
    }
    if event.kind == "toggle" && stage == Stage::Choosing {
        let needle = crate::util::search_key(event.search.trim());
        if draft.offers(&event.row)
            && (draft.picked(&event.row)
                || super::dialogs::contact_choices(app, &needle)
                    .iter()
                    .any(|contact| contact.id == event.row))
        {
            app.actions
                .push(Action::ToggleNewGroupMember(event.row.clone()));
        }
        return;
    }
    if event.kind == "search" && stage == Stage::Choosing {
        app.new_chat_search.clone_from(&event.search);
        return;
    }
    let Some(draft) = app.new_group.as_mut() else {
        return;
    };
    if stage == Stage::Naming
        && let Some(name) = event.fields.get("subject")
    {
        draft.name.clone_from(name);
    }
    if event.kind != "button" {
        return;
    }
    let action = match (stage, event.index) {
        (_, 1) => Action::NewGroupBack,
        (Stage::Choosing, 0) if draft.can_add() => Action::AddGroupMembers,
        (Stage::Choosing, 0) if draft.can_advance() => Action::NewGroupNext,
        (Stage::Naming, 0) if draft.can_create() => Action::CreateGroup,
        (Stage::Naming, 2) => Action::PickNewGroupPicture,
        (Stage::Naming, 3) if draft.picture.is_some() => Action::RemoveNewGroupPicture,
        _ => return,
    };
    app.actions.push(action);
}
