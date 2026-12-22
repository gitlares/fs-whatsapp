//! Native views consume the core parser directly. AppKit shapes and draws
//! complete grapheme clusters, so offsets always refer to the original text.
pub use fs_whats_core::markup::*;

pub(crate) const EMOJI_SCALE: f32 = 1.5;

#[cfg(test)]
mod monospace_tests {
    use super::*;

    fn mono(text: &str) -> Vec<(String, bool)> {
        parse(text, &[])
            .into_iter()
            .map(|span| (span.text, span.mono))
            .collect()
    }

    #[test]
    fn triple_backticks_mark_monospace_on_a_line() {
        assert_eq!(
            mono("say ```hello``` now"),
            vec![
                ("say ".into(), false),
                ("hello".into(), true),
                (" now".into(), false),
            ]
        );
        assert_eq!(mono("```hello```"), vec![("hello".into(), true)]);
        // Preserve all text after an unmatched marker.
        assert_eq!(
            mono("```a```\nb"),
            vec![
                ("a".into(), true),
                ("\n".into(), false),
                ("b".into(), false)
            ]
        );
    }

    #[test]
    fn a_fence_line_still_opens_a_block() {
        let spans = mono("```\ncode\n```\nafter");
        assert!(spans.iter().any(|(text, mono)| text == "code" && *mono));
        assert!(spans.iter().any(|(text, mono)| text == "after" && !*mono));
    }

    #[test]
    fn web_links_are_listed_once_without_mail_addresses() {
        assert_eq!(
            links("see https://a.b/c, then spotifast.rocks and https://a.b/c again"),
            vec!["https://a.b/c", "https://spotifast.rocks"]
        );
        assert!(links("mail hello@section8berlin.com or nothing").is_empty());
        assert!(links("version 0.3.0 of main.rs").is_empty());
    }

    #[test]
    fn emoji_only_messages_are_counted() {
        use unicode_segmentation::UnicodeSegmentation;
        let count = |s: &str| {
            s.graphemes(true)
                .filter(|g| !g.trim().is_empty())
                .try_fold(0, |n, g| crate::emoji::lookup(g).map(|_| n + 1))
        };
        assert_eq!(count("😂"), Some(1));
        assert_eq!(count("😂 🙏"), Some(2));
        assert_eq!(count("ok 😂"), None);
    }

    #[test]
    fn draft_previews_styles_without_changing_emoji_or_edit_offsets() {
        use draft_flags::*;
        let text = "¡Hola! *café 👍🏽 _sí_* ~ayer~ `día` ```漢字```\n```\n*literal*\n```\nnormal";
        let runs = draft_runs(text);
        let at = |word: &str| {
            let start = text.find(word).unwrap();
            runs.iter()
                .find(|(range, _)| range.contains(&start))
                .map_or(0, |(_, flags)| *flags)
        };
        assert_eq!(at("café"), BOLD);
        assert_eq!(at("👍🏽"), BOLD);
        assert_eq!(at("sí"), BOLD | ITALIC);
        assert_eq!(at("ayer"), STRIKE);
        for word in ["día", "漢字", "literal"] {
            assert_eq!(at(word), MONO);
        }
        assert_eq!(at("normal"), 0);
        assert_eq!(at("*"), MARKER);
    }

    #[test]
    fn draft_reverts_when_a_marker_is_removed_and_leaves_urls_alone() {
        assert!(
            draft_runs("*text*")
                .iter()
                .any(|(_, flags)| *flags == draft_flags::BOLD)
        );
        for text in [
            "*text",
            "text*",
            "https://example.org/_file_/a",
            "a_b_c",
            "* list",
        ] {
            assert!(draft_runs(text).is_empty(), "{text}");
        }
    }
}
