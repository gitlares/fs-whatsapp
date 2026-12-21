//! Export settings and account-local progress for the system sheet.
use crate::app::App;
use crate::i18n::gettext;
use crate::macos::sheet::{Button, Check, Role, Spec};

pub(super) fn spec(app: &App, key: String, chat: &str, include_media: bool) -> Spec {
    let locale = app.locale;
    let mut paragraphs = Vec::new();
    if let Some(chat) = app.chat(chat) {
        paragraphs.push(app.chat_title(chat));
    }
    paragraphs.push(gettext(locale, "Save all messages stored on this computer. Missing history and attachments will not be downloaded.").into_owned());
    paragraphs.push(
        gettext(
            locale,
            "Exported files are not encrypted. Locked chats cannot be exported.",
        )
        .into_owned(),
    );
    let enabled = app.chat_export.is_none() && app.chat(chat).is_some_and(|chat| !chat.locked);
    Spec {
        key,
        title: gettext(locale, "Export chat").into_owned(),
        paragraphs,
        checks: vec![Check {
            id: "media".into(),
            title: gettext(locale, "Include downloaded attachments (ZIP)").into_owned(),
            value: include_media,
            enabled,
        }],
        busy: app
            .chat_export
            .map(|_| gettext(locale, "Exporting…").into_owned()),
        note: app.chat_export.map(|(_, counts)| {
            gettext(
                locale,
                "{messages} messages, {files} attachments; {missing} unavailable",
            )
            .replace("{messages}", &counts.messages.to_string())
            .replace("{files}", &counts.files.to_string())
            .replace("{missing}", &counts.missing.to_string())
        }),
        buttons: vec![
            Button::new(gettext(locale, "Export…"), Role::Primary).enabled(enabled),
            Button::new(gettext(locale, "Cancel"), Role::Cancel),
        ],
        ..Spec::default()
    }
}
