//! Text for copying whole messages. AppKit handles partial selections.
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub header: String,
    pub body: String,
    /// Non-text message description:
    /// "\[photo\]", "\[video\]", "\[document: notes.pdf\]", and so on.
    pub marker: Option<String>,
    /// Preformatted reactions, such as " (❤️ Roberta)".
    pub reactions: String,
    /// Preformatted reply context:
    /// `(replying to Roberta: "…")`.
    pub quote: Option<String>,
}

impl Row {
    /// Formats one transcript line from its available parts.
    pub(crate) fn line(&self, body: &str) -> String {
        let mut line = self.header.clone();
        if let Some(quote) = &self.quote {
            line.push_str(quote);
            line.push(' ');
        }
        if let Some(marker) = &self.marker {
            line.push_str(marker);
            if !body.is_empty() {
                line.push(' ');
            }
        }
        line.push_str(body);
        line.push_str(&self.reactions);
        line
    }
}
