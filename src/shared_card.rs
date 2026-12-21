//! Display data shared by the transcript and the message lists.
use crate::{
    i18n::Locale,
    model::{Content, Message, OnceMedia},
};

pub(crate) fn live_text(
    locale: Locale,
    message: &Message,
    now: i64,
) -> (String, Option<String>, Option<String>) {
    let Content::LiveLocation {
        accuracy_m,
        speed_mps,
        updated,
        newer_on_phone,
        ..
    } = &message.content
    else {
        unreachable!()
    };
    let sent = message.timestamp;
    let over = message.content.live_location_over(sent, now);
    let title = if over {
        crate::i18n::gettext(locale, "Live location ended")
    } else {
        crate::i18n::gettext(locale, "Live location")
    };
    let detail = (!over).then(|| {
        // An absolute time stays true without repainting.
        let at = if *updated > 0 { *updated } else { sent };
        let mut meta = vec![
            crate::i18n::gettext(locale, "Updated {time}")
                .replace("{time}", &crate::util::clock(at)),
        ];
        if let Some(speed) = speed_mps.filter(|speed| *speed >= 0.5) {
            meta.push(format!("{:.0} km/h", speed * 3.6));
        }
        if let Some(accuracy) = accuracy_m {
            meta.push(format!("±{accuracy} m"));
        }
        meta.join(" · ")
    });
    // The phone holds the positions that follow this one: WhatsApp
    // keeps live locations off linked devices, so say where the rest
    // of the share is instead of letting the pin look live.
    let note = (!over && *newer_on_phone).then(|| {
        crate::i18n::gettext(locale, "Open WhatsApp on your phone to follow it.").into_owned()
    });

    (title.into_owned(), detail, note)
}

pub(crate) fn phone_text(locale: Locale, view_once: bool, once: Option<OnceMedia>) -> String {
    use crate::i18n::gettext;

    let text = match once {
        Some(OnceMedia::Photo) => gettext(
            locale,
            "View once photo. For your privacy, it opens only on your phone.",
        ),
        Some(OnceMedia::Video) => gettext(
            locale,
            "View once video. For your privacy, it opens only on your phone.",
        ),
        Some(OnceMedia::Voice) => gettext(
            locale,
            "View once voice message. For your privacy, it opens only on your phone.",
        ),
        Some(OnceMedia::Audio) => gettext(
            locale,
            "View once audio. For your privacy, it opens only on your phone.",
        ),
        None if view_once => gettext(
            locale,
            "View once message. For your privacy, it opens only on your phone.",
        ),
        None => gettext(locale, "This message can only be seen on your phone."),
    };

    text.into_owned()
}

pub(crate) fn pack_detail(locale: Locale, publisher: &str, count: u32) -> String {
    let stickers = crate::i18n::ngettext(locale, "{} sticker", "{} stickers", count)
        .replace("{}", &count.to_string());
    if publisher.trim().is_empty() {
        stickers
    } else {
        format!("{publisher} · {stickers}")
    }
}

fn vcard_tel_preference(property: &str) -> Option<u8> {
    let mut best = None;
    for parameter in property.split(';').skip(1) {
        let (name, value) = parameter.split_once('=').unwrap_or(("TYPE", parameter));
        let value = value.trim_matches('"');
        let rank = if name.eq_ignore_ascii_case("PREF") {
            value
                .parse::<u8>()
                .ok()
                .filter(|rank| (1..=100).contains(rank))
        } else if name.eq_ignore_ascii_case("TYPE")
            && value
                .split(',')
                .any(|value| value.eq_ignore_ascii_case("PREF"))
        {
            Some(1)
        } else {
            None
        };
        if let Some(rank) = rank {
            best = Some(best.map_or(rank, |current: u8| current.min(rank)));
        }
    }
    best
}

/// The first card of a shared contact, as the bubble uses it.
#[derive(Debug, PartialEq)]
pub(crate) struct SharedContact {
    pub name: String,
    /// The telephone number as the card writes it.
    pub number: String,
    /// The WhatsApp account behind the number, in digits: the `waid`
    /// parameter WhatsApp adds, or a number written in international form.
    /// A local number without a country code cannot name one.
    pub account: Option<String>,
    /// The first name from the card's structured `N` property, middle names
    /// included, for the contact editor; none when the card has none.
    pub first_name: Option<String>,
}

/// The first name in a vCard `N` value
/// (`family;given;additional;prefix;suffix`), middle names included.
/// Components are split at unescaped semicolons only.
fn vcard_first_name(value: &str) -> Option<String> {
    let mut parts = vec![String::new()];
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        match character {
            '\\' => match chars.next() {
                Some('n' | 'N') => parts.last_mut()?.push(' '),
                Some(escaped) => parts.last_mut()?.push(escaped),
                None => {}
            },
            ';' => parts.push(String::new()),
            _ => parts.last_mut()?.push(character),
        }
    }
    let part = |index: usize| parts.get(index).map_or("", |part| part.trim());
    let first = [part(1), part(2)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!first.is_empty()).then_some(first)
}

fn vcard_tel_account(property: &str, value: &str) -> Option<String> {
    let digits = |text: &str| {
        text.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
    };
    let waid = property.split(';').skip(1).find_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        name.eq_ignore_ascii_case("WAID")
            .then(|| digits(value.trim_matches('"')))
    });
    waid.or_else(|| value.trim().starts_with('+').then(|| digits(value)))
        .filter(|account| account.len() >= 7)
}

/// The number a contact card shows under its name: the WhatsApp account that
/// **Chat** and **Add** act on when there is one, even where the card's own
/// telephone number differs, so the name cannot stand in for someone else.
pub(crate) fn shared_contact_number(contact: &SharedContact) -> String {
    contact
        .account
        .as_deref()
        .map_or_else(|| contact.number.clone(), crate::util::phone)
}

pub(crate) fn shared_contact_details(vcard: &str, fallback_name: &str) -> Option<SharedContact> {
    let mut name = None;
    let mut first_name = None;
    let mut first_phone = None;
    let mut preferred_phone: Option<(u8, (String, Option<String>))> = None;
    let mut first_card: Vec<String> = Vec::new();
    for line in vcard.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with([' ', '\t']) {
            if let Some(previous) = first_card.last_mut() {
                previous.push_str(line.trim_start());
            }
            continue;
        }
        if line.eq_ignore_ascii_case("END:VCARD") && !first_card.is_empty() {
            break;
        }
        if line.eq_ignore_ascii_case("BEGIN:VCARD") {
            if first_card.is_empty() {
                first_card.push(line.to_owned());
            }
            continue;
        }
        if !first_card.is_empty() {
            first_card.push(line.to_owned());
        }
    }
    if first_card.is_empty() {
        first_card.extend(vcard.lines().map(str::to_owned));
    }
    for line in first_card {
        let Some((property, value)) = line.split_once(':') else {
            continue;
        };
        let raw_name = property.split(';').next().unwrap_or(property);
        let property_name = raw_name.rsplit('.').next().unwrap_or(raw_name);
        if property_name.eq_ignore_ascii_case("FN") {
            name = Some(value.trim().to_owned());
        } else if property_name.eq_ignore_ascii_case("N") {
            first_name = vcard_first_name(value);
        } else if property_name.eq_ignore_ascii_case("TEL") {
            let number = value.trim().to_owned();
            if number.chars().filter(char::is_ascii_digit).count() < 7 {
                continue;
            }
            let phone = (number, vcard_tel_account(property, value));
            if let Some(rank) = vcard_tel_preference(property) {
                let replace = preferred_phone
                    .as_ref()
                    .is_none_or(|(best_rank, _)| rank < *best_rank);
                if replace {
                    preferred_phone = Some((rank, phone));
                }
            } else if first_phone.is_none() {
                first_phone = Some(phone);
            }
        }
    }
    let (number, account) = preferred_phone.map(|(_, phone)| phone).or(first_phone)?;
    let name = name
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| fallback_name.to_owned());
    Some(SharedContact {
        name,
        number,
        account,
        first_name,
    })
}
