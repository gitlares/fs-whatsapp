//! The native receipt list never exposes times for stages hidden by privacy settings.
use crate::app::App;
use crate::i18n::{gettext, ngettext};
use crate::macos::sheet::{Button, Picker, Role, Row, Spec};
use crate::model::{ChatKind, Delivery, Recipient};

pub(super) fn spec(app: &mut App, key: String, chat: &str, id: &str) -> Spec {
    let locale = app.locale;
    let mut sheet = Spec {
        key,
        title: gettext(locale, "Message info").into_owned(),
        buttons: vec![Button::new(gettext(locale, "Close"), Role::Cancel)],
        ..Spec::default()
    };
    let Some(message) = app.conversations.get(chat).and_then(|c| c.message(id)) else {
        sheet
            .paragraphs
            .push(gettext(locale, "This message is no longer available.").into_owned());
        return sheet;
    };
    let kind = ChatKind::from_id(chat);
    let delivery = super::conversation::display_delivery(
        message.status,
        message.from_me,
        kind,
        app.account_receipts_off,
    );
    let mut preview = message
        .content
        .summary_in(locale)
        .replace(['\n', '\r'], " ");
    if let Some((end, _)) = preview.char_indices().nth(160) {
        preview.truncate(end);
        preview.push('…');
    }
    let mark = match delivery {
        Delivery::Pending => "◷",
        Delivery::Sent => "✓",
        Delivery::Delivered | Delivery::Read | Delivery::Played => "✓✓",
        Delivery::Failed => "!",
        Delivery::None => "",
    };
    let mut rows = vec![Row {
        title: preview,
        subtitle: format!("{} {mark}", crate::util::clock(message.timestamp)),
        ..Row::default()
    }];
    if kind != ChatKind::Group {
        let read = matches!(delivery, Delivery::Read | Delivery::Played);
        let label = if delivery == Delivery::Played {
            gettext(locale, "Played")
        } else {
            gettext(locale, "Read")
        };
        for (title, reached, time) in [
            (label, read, message.read_at),
            (
                gettext(locale, "Delivered"),
                read || delivery == Delivery::Delivered,
                message.delivered_at,
            ),
        ] {
            rows.push(Row {
                title: title.into_owned(),
                subtitle: match (reached, known_time(time)) {
                    (true, Some(at)) => crate::util::moment_stamp(locale, at),
                    (true, None) => gettext(locale, "Time not recorded").into_owned(),
                    (false, _) => "—".into(),
                },
                ..Row::default()
            });
        }
    } else if let Some(receipts) = app
        .message_receipts
        .clone()
        .filter(|r| r.chat == chat && r.message == id)
    {
        if receipts.recipients.is_empty() {
            sheet.note = Some(gettext(locale, "No receipts were recorded for this message. Details are available for messages sent from now on.").into_owned());
        } else {
            if !receipts.audience_known() {
                sheet.note = Some(gettext(locale, "Some receipts for this message were not recorded. Details are complete for messages sent from now on.").into_owned());
            }
            let played = receipts.played();
            if !played.is_empty() {
                section(
                    app,
                    &mut rows,
                    &gettext(locale, "Played by"),
                    &played,
                    |r| r.played_at,
                );
            }
            section(
                app,
                &mut rows,
                &gettext(locale, "Read by"),
                &receipts.read(),
                |r| r.read_at,
            );
            section(
                app,
                &mut rows,
                &gettext(locale, "Delivered to"),
                &receipts.delivered(),
                |r| r.delivered_at,
            );
            let remaining = receipts.remaining();
            if remaining > 0 {
                rows.push(Row {
                    title: ngettext(locale, "{} remaining", "{} remaining", remaining as u32)
                        .replace("{}", &remaining.to_string()),
                    ..Row::default()
                });
            }
        }
    } else {
        sheet.busy = Some(gettext(locale, "Loading…").into_owned());
    }
    sheet.picker = Some(Picker {
        rows,
        ..Picker::default()
    });
    sheet
}

fn section(
    app: &mut App,
    rows: &mut Vec<Row>,
    title: &str,
    recipients: &[&Recipient],
    at: impl Fn(&Recipient) -> Option<i64>,
) {
    rows.push(Row {
        title: title.into(),
        subtitle: if recipients.is_empty() {
            gettext(app.locale, "No one yet").into_owned()
        } else {
            String::new()
        },
        ..Row::default()
    });
    for recipient in recipients {
        rows.push(Row {
            title: app.display_name(&recipient.id),
            seed: recipient.id.clone(),
            avatar: app
                .avatar(&recipient.id)
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            subtitle: known_time(at(recipient))
                .map(|time| crate::util::moment_stamp(app.locale, time))
                .unwrap_or_default(),
            ..Row::default()
        });
    }
}

/// A receipt time of zero or less is unknown, not the Unix epoch. Archives
/// filed before history receipts dropped it still hold a zero.
fn known_time(at: Option<i64>) -> Option<i64> {
    at.filter(|&at| at > 0)
}

#[cfg(test)]
mod tests {
    use super::known_time;

    #[test]
    fn a_zero_receipt_time_is_unknown() {
        assert_eq!(known_time(Some(0)), None);
        assert_eq!(known_time(Some(-1)), None);
        assert_eq!(known_time(None), None);
        assert_eq!(known_time(Some(1_700_000_000)), Some(1_700_000_000));
    }
}
