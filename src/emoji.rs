//! Emoji catalogue and picker eligibility shared by the macOS host.
//! Rendering and the fallback font are configured separately in markup.

/// The newest emoji version the bundled font draws in full (Noto Color
/// Emoji 2.057 has Emoji 18.0). The markup tests verify coverage.
const BUNDLED_VERSION: emojis::EmojiVersion = emojis::EmojiVersion::new(18, 0);

/// Whether FS Whats offers this emoji in its pickers and completions. The
/// bundled font is asked last on every platform, so an emoji it draws has a
/// picture everywhere; one the `emojis` list knows before the font does
/// would show as an empty box, so it is left out.
pub fn offered(emoji: &emojis::Emoji) -> bool {
    emoji.emoji_version() <= BUNDLED_VERSION
}

/// Whether the system's Apple Color Emoji draws `text` as one picture. An
/// emoji newer than the installed system would show as a square with a
/// question mark in AppKit's panel, so the pickers leave it out.
pub fn system_draws(text: &str) -> bool {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: std::sync::LazyLock<Mutex<HashMap<String, bool>>> =
        std::sync::LazyLock::new(Mutex::default);
    if let Some(known) = CACHE.lock().ok().and_then(|cache| cache.get(text).copied()) {
        return known;
    }
    let draws = crate::macos::emoji_panel::system_draws(text);
    if let Ok(mut cache) = CACHE.lock() {
        cache.insert(text.to_owned(), draws);
    }
    draws
}

/// What the pickers list: offered by the bundled font and drawn by the
/// system's own, which the native panel uses. Unit tests skip the system
/// check so they do not depend on the macOS they run on.
pub fn pickable(emoji: &emojis::Emoji) -> bool {
    offered(emoji) && (cfg!(test) || system_draws(emoji.as_str()))
}

/// Every emoji FS Whats offers, in the `emojis` list's order.
pub fn catalogue() -> impl Iterator<Item = &'static emojis::Emoji> + Clone {
    emojis::iter().filter(|emoji| pickable(emoji))
}

/// The emoji `text` names, when FS Whats offers it: what a saved recent or
/// frequent emoji is checked against before a picker shows it.
pub fn lookup(text: &str) -> Option<&'static emojis::Emoji> {
    emojis::get(text).filter(|emoji| offered(emoji))
}

/// [`lookup`] for a picker: also drawn by the system's font.
pub fn lookup_pickable(text: &str) -> Option<&'static emojis::Emoji> {
    lookup(text).filter(|emoji| pickable(emoji))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickers_list_what_the_bundled_font_offers_and_the_system_draws() {
        // Unit tests do not depend on the macOS they run on: every offered
        // emoji is pickable, and nothing the bundle lacks ever is.
        assert_eq!(
            catalogue().count(),
            emojis::iter().filter(|e| offered(e)).count()
        );
        assert!(lookup_pickable("\u{1F600}").is_some());
        assert!(lookup_pickable("not an emoji").is_none());
        // The system check itself: a common emoji is drawn, a lone private-use
        // code point is not.
        assert!(system_draws("\u{1F600}"));
        assert!(!system_draws("\u{10FFFD}"));
    }

    #[test]
    fn the_newest_emoji_are_offered() {
        let newest = lookup("\u{1FAEB}").expect("an Emoji 18.0 face is offered");
        assert_eq!(newest.emoji_version(), BUNDLED_VERSION);
        assert!(lookup("not an emoji").is_none());
    }
}
