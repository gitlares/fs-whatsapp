//! The poll sheet owns editing controls. Only the validated draft is submitted.
use crate::app::App;
use crate::i18n::{gettext, ngettext};
use crate::macos::sheet::{Button, Check, Event, Field, Picker, Role, Row, Spec};
use crate::model::{Action, Content, PollState};

pub(super) fn create(app: &App, key: String) -> Spec {
    let locale = app.locale;
    let draft = &app.poll_draft;
    let mut fields = vec![Field {
        id: "question".into(),
        initial: draft.question.clone(),
        placeholder: gettext(locale, "Ask a question").into_owned(),
        disabled: app.poll_creating,
        ..Field::default()
    }];
    for (index, option) in draft.options.iter().enumerate() {
        fields.push(Field {
            id: index.to_string(),
            initial: option.clone(),
            placeholder: gettext(locale, "Answer {index}")
                .replace("{index}", &(index + 1).to_string()),
            remove: (draft.options.len() > 2)
                .then(|| gettext(locale, "Remove answer").into_owned()),
            disabled: app.poll_creating,
            ..Field::default()
        });
    }
    let valid = draft.validated();
    Spec {
        key,
        title: gettext(locale, "Create poll").into_owned(),
        fields,
        checks: vec![Check {
            id: "multiple".into(),
            title: gettext(locale, "Allow multiple answers").into_owned(),
            value: draft.multiple,
            enabled: !app.poll_creating,
        }],
        buttons: vec![
            Button::new(
                if app.poll_creating {
                    gettext(locale, "Sending…")
                } else {
                    gettext(locale, "Send poll")
                },
                Role::Primary,
            )
            .enabled(!app.poll_creating && app.is_connected() && valid.is_ok()),
            Button::new(gettext(locale, "Add answer"), Role::Normal)
                .enabled(!app.poll_creating && draft.options.len() < 12),
            Button::new(gettext(locale, "Cancel"), Role::Cancel),
        ],
        note: valid.err().map(|error| error.said(locale).into_owned()),
        ..Spec::default()
    }
}

pub(super) fn answer(app: &mut App, chat: &str, event: &Event) {
    if matches!(event.kind.as_str(), "cancel" | "close")
        || (event.kind == "button" && event.index == 2)
    {
        app.actions.push(Action::CloseDialog);
        return;
    }
    if app.poll_creating {
        return;
    }
    let connected = app.is_connected();
    let draft = &mut app.poll_draft;
    if let Some(question) = event.fields.get("question") {
        draft.question.clone_from(question);
    }
    for (index, option) in draft.options.iter_mut().enumerate() {
        if let Some(value) = event.fields.get(&index.to_string()) {
            option.clone_from(value);
        }
    }
    if let Some(&multiple) = event.checks.get("multiple") {
        draft.multiple = multiple;
    }
    match (event.kind.as_str(), event.index) {
        ("button", 0) if connected && draft.validated().is_ok() => {
            let draft = draft.clone();
            app.actions.push(Action::CreatePoll {
                chat: chat.into(),
                draft,
            });
        }
        ("button", 1) if draft.options.len() < 12 => draft.options.push(String::new()),
        ("remove", _) if draft.options.len() > 2 => {
            if let Ok(index) = event.row.parse::<usize>()
                && index < draft.options.len()
            {
                draft.options.remove(index);
            }
        }
        _ => {}
    }
}

pub(super) fn results(app: &mut App, key: String, chat: &str, id: &str) -> Spec {
    let locale = app.locale;
    let mut sheet = Spec {
        key,
        title: gettext(locale, "Poll results").into_owned(),
        buttons: vec![Button::new(gettext(locale, "Close"), Role::Cancel)],
        ..Spec::default()
    };
    let Some(Content::Poll {
        question,
        options,
        state,
    }) = app
        .conversations
        .get(chat)
        .and_then(|conversation| conversation.message(id))
        .map(|m| m.content.clone())
    else {
        sheet
            .paragraphs
            .push(gettext(locale, "This poll is no longer available.").into_owned());
        return sheet;
    };
    let mut rows = vec![Row {
        title: question,
        ..Row::default()
    }];
    if !state.history_complete {
        sheet.note = Some(
            gettext(
                locale,
                "Earlier votes may still be missing. Results update as they arrive.",
            )
            .into_owned(),
        );
    }
    for (index, option) in options.into_iter().enumerate() {
        let count = state.counts.get(index).copied().unwrap_or(0);
        rows.push(Row {
            id: index.to_string(),
            title: option,
            subtitle: ngettext(locale, "{} vote", "{} votes", count as u32)
                .replace("{}", &count.to_string()),
            ..Row::default()
        });
        if state.hide_voter_names {
            continue;
        }
        let mut shown = 0;
        for voter in state
            .votes
            .iter()
            .filter(|vote| vote.choices.contains(&index))
        {
            rows.push(Row {
                title: voter.name.clone(),
                subtitle: crate::util::moment_stamp(locale, voter.timestamp),
                seed: voter.id.clone(),
                avatar: app
                    .avatar(&voter.id)
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                ..Row::default()
            });
            shown += 1;
        }
        if shown < count {
            rows.push(Row {
                title: gettext(locale, "Participant details are not available yet").into_owned(),
                ..Row::default()
            });
        }
    }
    sheet.picker = Some(Picker {
        rows,
        ..Picker::default()
    });
    sheet
}

pub(crate) fn vote_detail(
    locale: crate::i18n::Locale,
    state: &PollState,
    pending: bool,
) -> std::borrow::Cow<'static, str> {
    if pending {
        crate::i18n::gettext(locale, "Sending vote…")
    } else if state.refresh_failed {
        crate::i18n::gettext(
            locale,
            "Waiting for your phone · earlier votes may be missing",
        )
    } else if state.refreshing && !state.history_complete {
        crate::i18n::gettext(locale, "Loading earlier votes from your phone…")
    } else if !state.history_complete {
        crate::i18n::gettext(locale, "Earlier votes have not been loaded yet")
    } else {
        crate::i18n::ngettext(locale, "{} voter", "{} voters", state.voters as u32)
            .replace("{}", &state.voters.to_string())
            .into()
    }
}

pub(crate) fn selection_after_click(state: &PollState, index: usize) -> Option<Vec<usize>> {
    let mut choices = state.selected.clone();
    if choices.contains(&index) {
        choices.retain(|&choice| choice != index);
    } else {
        if state.selectable == 1 {
            choices.clear();
        }
        if state.selectable > 0 && choices.len() >= state.selectable {
            return None;
        }
        choices.push(index);
    }
    choices.sort_unstable();
    Some(choices)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_and_multiple_choices_can_be_replaced_and_withdrawn() {
        let mut state = PollState {
            selectable: 1,
            selected: vec![0],
            ..Default::default()
        };
        assert_eq!(selection_after_click(&state, 1), Some(vec![1]));
        assert_eq!(selection_after_click(&state, 0), Some(vec![]));
        state.selectable = 2;
        assert_eq!(selection_after_click(&state, 1), Some(vec![0, 1]));
        state.selected.push(1);
        assert_eq!(selection_after_click(&state, 2), None);
        assert_eq!(selection_after_click(&state, 1), Some(vec![0]));
    }
}
