//! Sending a location: preview the exact coordinates before sending.
use crate::app::App;
use crate::geo;
use crate::i18n::gettext;
use crate::macos::sheet::{Button, Field, Role, Spec};
use crate::model::Action;

pub(super) fn spec(app: &App, key: String) -> Spec {
    let locale = app.locale;
    let here = geo::spot(&app.location_draft);
    let note = match here {
        Some(spot) => Some(spot.text()),
        None if app.location_draft.trim().is_empty() => None,
        None if geo::is_short_link(&app.location_draft) => Some(
            gettext(
                locale,
                "Short links only open online. Paste the full map link or the coordinates.",
            )
            .into_owned(),
        ),
        None => Some(gettext(locale, "That is not a location.").into_owned()),
    };
    Spec {
        key,
        title: gettext(locale, "Send location").into_owned(),
        fields: vec![Field {
            id: "location".into(),
            placeholder: gettext(locale, "Paste a map link or coordinates").into_owned(),
            initial: app.location_draft.clone(),
            ..Field::default()
        }],
        note,
        buttons: vec![
            Button::new(gettext(locale, "Send"), Role::Primary)
                .enabled(here.is_some() && app.link.is_connected()),
            Button::new(gettext(locale, "Open in a map"), Role::Normal).enabled(here.is_some()),
            Button::new(gettext(locale, "Cancel"), Role::Cancel),
        ],
        ..Spec::default()
    }
}

pub(super) fn press(app: &mut App, chat: &str, index: usize) {
    if index == 2 {
        app.actions.push(Action::CloseDialog);
        return;
    }
    let Some(here) = geo::spot(&app.location_draft) else {
        return;
    };
    match index {
        0 if app.link.is_connected() => app.actions.push(Action::SendLocation {
            chat: chat.into(),
            latitude: here.latitude,
            longitude: here.longitude,
            quoting: app.reply_to.clone(),
        }),
        1 => app.actions.push(Action::OpenUrl(geo::map_url(here))),
        _ => {}
    }
}
