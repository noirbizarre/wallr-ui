//! The texts of the user interface, in the language of the desktop.
//!
//! English is written in the source, and is what shows when there is no
//! translation. Each language is a `po/<language>.po` file.
//!
//! `tests/translations.rs` finds the messages by the names of these functions,
//! so their messages must be string literals.

use std::sync::OnceLock;

use adw::glib;
use gettext::Catalog;

include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

/// The translation of `message`.
pub(crate) fn tr(message: &'static str) -> &'static str {
    catalog().gettext(message)
}

/// Mark a message to be translated where it is shown, for constants and for
/// `state/`, which does not depend on the language.
pub(crate) const fn noop(message: &'static str) -> &'static str {
    message
}

/// The translation of `message`, with each `{name}` replaced by its value.
///
/// Named, so that a translation can put them in another order.
pub(crate) fn trf(message: &'static str, values: &[(&str, &str)]) -> String {
    fill(tr(message), values)
}

/// The translation of the form of a message that suits `count`, which differs
/// between languages: French says "0 dossier", English "0 folders".
pub(crate) fn trn(one: &'static str, several: &'static str, count: usize) -> &'static str {
    catalog().ngettext(one, several, count as u64)
}

/// In one pass, so that a value containing braces, such as a file name, is
/// never replaced in turn. Anything else in braces is kept.
fn fill(mut text: &str, values: &[(&str, &str)]) -> String {
    let mut filled = String::new();
    while let Some(start) = text.find('{') {
        filled.push_str(&text[..start]);
        text = &text[start..];
        let value = values.iter().find(|(name, _)| {
            text[1..]
                .strip_prefix(name)
                .is_some_and(|rest| rest.starts_with('}'))
        });
        let used = match value {
            Some((name, value)) => {
                filled.push_str(value);
                name.len() + 2
            }
            None => {
                filled.push('{');
                1
            }
        };
        text = &text[used..];
    }
    filled.push_str(text);
    filled
}

/// Chosen once: the desktop's language does not change while wallr-ui runs.
fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    // GLib reads LANGUAGE, LC_ALL, LC_MESSAGES and LANG, as GTK does.
    CATALOG.get_or_init(|| select(&glib::language_names()))
}

/// The catalog of the first language the user asks for that has one, else one
/// that leaves every message in English.
fn select(languages: &[impl AsRef<str>]) -> Catalog {
    for language in languages {
        let language = language.as_ref();
        // English is preferred to the languages that come after it.
        if language == "en" || language == "C" {
            break;
        }
        let found = CATALOGS.iter().find(|(name, _)| *name == language);
        if let Some(&(_, compiled)) = found {
            // A damaged file cannot be built, and English beats not starting.
            return Catalog::parse(compiled).unwrap_or_else(|_| Catalog::empty());
        }
    }
    Catalog::empty()
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::french(&["fr_FR.UTF-8", "fr_FR", "fr.UTF-8", "fr", "C"], "Enregistrer")]
    #[case::english_first(&["en_GB", "en", "fr", "C"], "Save")]
    #[case::unknown_then_french(&["de", "fr"], "Enregistrer")]
    #[case::unknown(&["de_DE", "de", "C"], "Save")]
    #[case::none(&["C"], "Save")]
    fn the_first_language_with_a_translation_is_used(
        #[case] languages: &[&str],
        #[case] expected: &str,
    ) {
        assert_eq!(select(languages).gettext("Save"), expected);
    }

    #[test]
    fn a_message_without_a_translation_stays_in_english() {
        assert_eq!(select(&["fr"]).gettext("Never written"), "Never written");
    }

    #[rstest]
    #[case::none(0, "dossier")]
    #[case::one(1, "dossier")]
    #[case::two(2, "dossiers")]
    fn french_uses_its_own_plural_rule(#[case] count: u64, #[case] noun: &str) {
        let text = select(&["fr"])
            .ngettext(
                "Cannot read the wallpaper folder",
                "Cannot read the wallpaper folders",
                count,
            )
            .to_owned();

        assert!(
            text.ends_with(&format!("{noun} de fonds d’écran")),
            "{text}"
        );
    }

    #[rstest]
    #[case::reordered("{b} then {a}", "2 then {b}")]
    #[case::repeated("{a}{a}", "{b}{b}")]
    #[case::unknown("${...} {c}", "${...} {c}")]
    #[case::unclosed("{a", "{a")]
    fn values_replace_their_names_once(#[case] message: &str, #[case] expected: &str) {
        assert_eq!(fill(message, &[("a", "{b}"), ("b", "2")]), expected);
    }
}
