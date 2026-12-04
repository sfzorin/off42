//! Interface words, translated by the suite catalogs (`suite42_app::localization`) in all 20 languages. LBL42's
//! own words come from the Mac app's catalogs (`Sources/LBL42/Strings.swift`, the shared translations) and, where
//! the Mac has no such word, from `windows-translations.json`.
use suite42_app::localization;

/// Template language for the core (`label42::templates`): it writes Russian and English samples.
pub fn lang() -> &'static str {
    if localization::current().code == "ru" {
        "ru"
    } else {
        "en"
    }
}

pub fn tr(source: &str) -> String {
    localization::text(source)
}

/// `tr` with `%@` replaced in order.
pub fn trf(source: &str, values: &[&str]) -> String {
    let mut out = tr(source);
    for value in values {
        out = out.replacen("%@", value, 1);
    }
    out
}

/// "1 label", "3 labels"; Russian takes its three plural forms.
pub fn count(n: usize, one: &str, many: &str) -> String {
    if lang() == "ru" && localization::text(many) == many {
        let forms: Option<[&str; 3]> = match many {
            "labels" => Some(["этикетка", "этикетки", "этикеток"]),
            "sheets" => Some(["лист", "листа", "листов"]),
            "problems" => Some(["проблема", "проблемы", "проблем"]),
            "skipped" => Some(["пропущено", "пропущено", "пропущено"]),
            "free" => Some(["свободно", "свободно", "свободно"]),
            _ => None,
        };
        if let Some(forms) = forms {
            let form = match (n % 10, n % 100) {
                (1, h) if h != 11 => forms[0],
                (2..=4, h) if !(12..=14).contains(&h) => forms[1],
                _ => forms[2],
            };
            return format!("{n} {form}");
        }
    }
    format!("{n} {}", tr(if n == 1 { one } else { many }))
}

#[cfg(test)]
mod tests {
    use suite42_app::localization::{translate_in, LANGUAGES};

    fn normalized(value: &str) -> String {
        value.replace("...", "…").trim().trim_end_matches(['…', ':']).trim().to_lowercase()
    }

    /// The words the LBL42 window draws: `tr`/`trf` calls, inspector headings and command titles.
    fn words() -> Vec<String> {
        let source: String = [include_str!("view.rs"), include_str!("main.rs"), include_str!("canvas.rs"), include_str!("graphics.rs")]
            .iter()
            .map(|file| file.split("#[cfg(test)]\nmod").next().unwrap_or(""))
            .collect();
        let mut words = vec![];
        for call in ["tr(\"", "trf(\"", "heading(c, y, \""] {
            for part in source.split(call).skip(1) {
                let word = &part[..part.find('"').unwrap_or(0)];
                if word.chars().any(char::is_alphabetic) {
                    words.push(word.to_owned());
                }
            }
        }
        for part in source.split("spec(").skip(1) {
            if let Some(word) = part.split('"').nth(1).filter(|w| w.chars().any(char::is_alphabetic)) {
                words.push(word.to_owned());
            }
        }
        words.sort();
        words.dedup();
        words
    }

    /// Every word the LBL42 window draws is translated in every interface language, as on the Mac. A catalog value
    /// may equal the English word ("PDF"); then the Windows catalog names it explicitly.
    #[test]
    fn every_language_covers_the_editor_frame() {
        let windows: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> =
            serde_json::from_str(include_str!("../../../crates/suite42-app/resources/windows-translations.json")).unwrap();
        let words = words();
        assert!(words.len() > 100, "found {} words", words.len());
        let mut missing = vec![];
        for language in LANGUAGES.iter().filter(|l| l.code != "en") {
            let explicit = |w: &str| windows.get(language.code).is_some_and(|c| c.keys().any(|k| normalized(k) == normalized(w)));
            for word in &words {
                if translate_in(*language, word) == *word && !explicit(word) {
                    missing.push(format!("{}: {word}", language.code));
                }
            }
        }
        assert!(missing.is_empty(), "{} untranslated: {:?}", missing.len(), &missing[..missing.len().min(40)]);
    }
}
