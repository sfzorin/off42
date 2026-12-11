//! App-provided status-bar badge and inspector sections (`App::status_badge`, `App::info_sections`).
//!
//! An editor can put one badge in the status bar after its status text (IMG42 shows where a picture came from:
//! "AI generated · Midjourney") and add sections of its own to the inspector's Document tab. Hosts draw both with
//! their own controls; clicking the badge reveals the section it names.

/// Colour of a status badge or of its trailing mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeTint {
    /// The app's accent colour (a highlighted fact, such as AI generation).
    Accent,
    /// Secondary text colour.
    #[default]
    Neutral,
    /// The error colour (for example a signature that no longer matches the file).
    Danger,
}

/// A badge in the status bar, after the app's status text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusBadge {
    pub text: String,
    /// Suite icon name (design/icons/suite-icons.json) drawn before the text; empty for none.
    pub icon: &'static str,
    pub tint: BadgeTint,
    /// Hover text; also the accessible description.
    pub tooltip: String,
    /// A small mark after the text (for example "seal" for a verified signature), with its own tint.
    pub trailing: Option<(&'static str, BadgeTint)>,
    /// What the trailing mark means in words ("Signature verified"): its tooltip, part of the accessible name, and
    /// the text hosts without icons show after the badge text.
    pub trailing_text: String,
    /// The `InfoSection::id` the badge reveals in the inspector when clicked.
    pub reveals: Option<&'static str>,
}

/// A titled group inside an inspector section, shown collapsed or expanded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InfoGroup {
    /// Stable id, unique within the section (hosts keep the expanded state by it).
    pub id: &'static str,
    pub title: String,
    pub rows: Vec<(String, String)>,
    /// Text the host can copy to the clipboard with a button under the rows, and that button's title.
    pub copy: Option<(String, String)>,
    /// Expanded when first shown.
    pub expanded: bool,
}

/// A section the app adds to the inspector's Document tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InfoSection {
    /// Stable id (`StatusBadge::reveals` names it).
    pub id: &'static str,
    pub title: String,
    /// Label/value rows; an empty label continues the previous row, an empty value makes the label a subheading.
    pub rows: Vec<(String, String)>,
    pub groups: Vec<InfoGroup>,
    /// Small text under the section.
    pub footnote: Option<String>,
}

impl StatusBadge {
    /// The badge as words: its text, then what the trailing mark says.
    pub fn plain_text(&self) -> String {
        if self.trailing.is_some() && !self.trailing_text.is_empty() {
            format!("{} · {}", self.text, self.trailing_text)
        } else {
            self.text.clone()
        }
    }
}

impl InfoSection {
    /// The section as plain text, for hosts that show it in a message box.
    pub fn plain_text(&self) -> String {
        let mut out = vec![self.title.clone(), String::new()];
        let rows = |out: &mut Vec<String>, rows: &[(String, String)]| {
            for (label, value) in rows {
                out.push(if label.is_empty() { format!("    {value}") } else { format!("{label}: {value}") });
            }
        };
        rows(&mut out, &self.rows);
        for group in &self.groups {
            out.push(String::new());
            out.push(group.title.clone());
            rows(&mut out, &group.rows);
        }
        if let Some(note) = &self.footnote {
            out.push(String::new());
            out.push(note.clone());
        }
        out.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_lists_rows_groups_and_footnote() {
        let section = InfoSection {
            id: "provenance",
            title: "Provenance".into(),
            rows: vec![("Verdict".into(), "AI generated".into()), (String::new(), "second line".into())],
            groups: vec![InfoGroup { id: "prompt", title: "Prompt".into(), rows: vec![("Prompt".into(), "a cat".into())], copy: None, expanded: false }],
            footnote: Some("Read from the file.".into()),
        };
        assert_eq!(
            section.plain_text(),
            "Provenance\n\nVerdict: AI generated\n    second line\n\nPrompt\nPrompt: a cat\n\nRead from the file."
        );
        assert_eq!(BadgeTint::default(), BadgeTint::Neutral);
        let mut badge = StatusBadge { text: "AI-generated · OpenAI".into(), trailing_text: "Signature verified".into(), ..Default::default() };
        assert_eq!(badge.plain_text(), "AI-generated · OpenAI", "no mark, no words");
        badge.trailing = Some(("seal", BadgeTint::Accent));
        assert_eq!(badge.plain_text(), "AI-generated · OpenAI · Signature verified");
    }
}
