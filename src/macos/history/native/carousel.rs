//! Bind a child action to the index of the original message's card. Neither
//! destinations nor button payloads come back from the native view.
use super::{App, FfiSpan, FfiStr, Row, choices, history_rows, media};
use crate::model::{Action, Content, InteractiveAction, MediaState, Message};

#[repr(C)]
pub(super) struct FfiSlide {
    pub spans: *const FfiSpan,
    pub span_count: usize,
    pub buttons: *const choices::FfiChoice,
    pub button_count: usize,
    pub image: media::FfiMedia,
    pub picture: i32,
    pub picture_label: FfiStr,
    pub previous: FfiStr,
    pub next: FfiStr,
}

pub(super) fn action(app: &App, row: &Row, code: i32) -> Option<Action> {
    if app.dialog.is_some() || app.selection.is_some() || code >= 0 {
        return None;
    }
    let chat = &app.current_chat()?.id;
    let m = app.conversations.get(chat)?.message(&row.id)?;
    if row.revision != history_rows::interaction_revision(m) {
        return None;
    }
    let Content::Interactive {
        card: Some(parent), ..
    } = &m.content
    else {
        return None;
    };
    for (index, slide) in row.slides.iter().enumerate() {
        let child = parent.carousel.get(index)?;
        if code == slide.picture || code == slide.picture - 1 {
            return picture(
                m,
                index,
                code == slide.picture,
                app.account().settings.auto_download,
            );
        }
        if let Some(i) = slide
            .buttons
            .iter()
            .position(|b| b.code == code && b.enabled)
        {
            let button = child.buttons.get(i)?;
            if button.url.is_some() || matches!(button.action, InteractiveAction::Copy(_)) {
                return crate::ui::conversation::interactive_action(m, i, button);
            }
            return None;
        }
    }
    None
}

fn picture(m: &Message, index: usize, manual: bool, auto: bool) -> Option<Action> {
    let Content::Interactive {
        card: Some(parent), ..
    } = &m.content
    else {
        return None;
    };
    let image = parent.carousel.get(index)?.image.as_ref()?;
    let chat = m.chat.clone();
    let message = m.id.clone();
    let card = Some(index);
    if let Some(path) = &image.path {
        if !manual {
            return None;
        }
        return Some(match crate::image_preview::open_target(path, true) {
            crate::image_preview::OpenTarget::Preview => Action::PreviewImage {
                chat,
                message,
                card,
                path: path.clone(),
            },
            crate::image_preview::OpenTarget::External => Action::PreviewFile {
                chat,
                path: path.clone(),
            },
        });
    }
    if matches!(image.state, MediaState::Downloading)
        || (!manual
            && !(auto
                && image.is_within_download_limit()
                && matches!(image.state, MediaState::Idle)))
    {
        return None;
    }
    Some(Action::Download {
        chat,
        message,
        manual,
        card,
    })
}
