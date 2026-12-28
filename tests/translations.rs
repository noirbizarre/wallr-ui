//! The translations follow the source.
//!
//! The messages are read from the source here rather than by `xgettext`, which
//! silently misses the ones inside `glib::clone!` and in the error attributes.
//!
//! `mise l10n:update` rewrites `po/wallr-ui.pot` from what is found here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};

const TEMPLATE: &str = "po/wallr-ui.pot";
/// Languages that must translate every message.
const COMPLETE: [&str; 1] = ["fr"];
/// Where a string literal is text for the user unless it is a name.
const USER_FACING: [&str; 3] = ["src/ui/", "src/state/", "src/error.rs"];
/// Names that look like words.
const NAMES: [&str; 2] = ["WebM", "WebP"];

/// A message and its plural form, when it has one.
type Message = (String, Option<String>);

#[derive(Default)]
struct Source {
    /// Each message with the files that use it, in the order they are read.
    messages: Vec<(Message, BTreeSet<String>)>,
    /// Literals that look like text and are not marked for translation.
    unmarked: Vec<String>,
}

impl Source {
    fn read() -> Self {
        let mut source = Self::default();
        for file in files(&root().join("src"), "rs") {
            let name = file.strip_prefix(root()).unwrap().display().to_string();
            // Fixtures and assertions are not shown to users.
            if name == "src/testing.rs" {
                continue;
            }
            let code = std::fs::read_to_string(&file).unwrap();
            let code = code.split("#[cfg(test)]\nmod tests").next().unwrap();
            let checked = USER_FACING.iter().any(|path| name.starts_with(path));
            source.walk(code.parse().unwrap(), &name, checked);
        }
        source
    }

    fn walk(&mut self, tokens: TokenStream, file: &str, checked: bool) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        let mut index = 0;
        while let Some(token) = tokens.get(index) {
            index += 1;
            match token {
                TokenTree::Ident(name) => {
                    let literals = match name.to_string().as_str() {
                        "tr" | "trf" | "noop" => 1,
                        "trn" => 2,
                        _ => continue,
                    };
                    let Some(TokenTree::Group(call)) = tokens.get(index) else {
                        continue;
                    };
                    if call.delimiter() != Delimiter::Parenthesis {
                        continue;
                    }
                    index += 1;
                    let arguments: Vec<_> = call.stream().into_iter().collect();
                    // The literals, with a comma between them.
                    let found: Vec<_> = arguments
                        .iter()
                        .step_by(2)
                        .take(literals)
                        .map_while(string)
                        .collect();
                    if found.len() == literals {
                        self.add((found[0].clone(), found.get(1).cloned()), file);
                    }
                    // A value can itself be a translated message.
                    let rest = arguments.into_iter().skip(found.len() * 2);
                    self.walk(rest.collect(), file, checked);
                }
                // Documentation comments are attributes holding strings.
                TokenTree::Group(group) if is_documentation(&group.stream()) => {}
                TokenTree::Group(group) => self.walk(group.stream(), file, checked),
                TokenTree::Literal(_) => {
                    if let Some(text) = string(token)
                        && checked
                        && looks_like_text(&text)
                    {
                        self.unmarked.push(format!("{file}: {text:?}"));
                    }
                }
                TokenTree::Punct(_) => {}
            }
        }
    }

    fn add(&mut self, message: Message, file: &str) {
        let found = self
            .messages
            .iter()
            .position(|(other, _)| *other == message);
        let index = found.unwrap_or_else(|| {
            self.messages.push((message, BTreeSet::new()));
            self.messages.len() - 1
        });
        self.messages[index].1.insert(file.to_owned());
    }

    fn template(&self) -> String {
        let mut template = String::from(concat!(
            "# The messages of wallr-ui. Written by `mise l10n:update`: do not edit.\n",
            "msgid \"\"\n",
            "msgstr \"\"\n",
            "\"Project-Id-Version: wallr-ui\\n\"\n",
            "\"MIME-Version: 1.0\\n\"\n",
            "\"Content-Type: text/plain; charset=UTF-8\\n\"\n",
            "\"Content-Transfer-Encoding: 8bit\\n\"\n",
            "\"Plural-Forms: nplurals=INTEGER; plural=EXPRESSION;\\n\"\n",
        ));
        for ((one, several), files) in &self.messages {
            template.push('\n');
            for file in files {
                template.push_str(&format!("#: {file}\n"));
            }
            template.push_str(&format!("msgid \"{}\"\n", escape(one)));
            match several {
                Some(several) => template.push_str(&format!(
                    "msgid_plural \"{}\"\nmsgstr[0] \"\"\nmsgstr[1] \"\"\n",
                    escape(several)
                )),
                None => template.push_str("msgstr \"\"\n"),
            }
        }
        template
    }
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The files with this extension, in a stable order.
fn files(dir: &Path, extension: &str) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path, extension));
        } else if path.extension().is_some_and(|e| e == extension) {
            found.insert(path);
        }
    }
    found
}

/// The value of a string literal.
fn string(token: &TokenTree) -> Option<String> {
    let TokenTree::Literal(literal) = token else {
        return None;
    };
    let literal = syn::parse_str::<syn::LitStr>(&literal.to_string()).ok()?;
    Some(literal.value())
}

fn is_documentation(attribute: &TokenStream) -> bool {
    matches!(
        attribute.clone().into_iter().next(),
        Some(TokenTree::Ident(name)) if name == "doc"
    )
}

/// Words separated by spaces, or a capitalised word. Identifiers, icon names
/// and format strings are neither.
fn looks_like_text(literal: &str) -> bool {
    // A date format.
    if literal.contains('%') || NAMES.contains(&literal) {
        return false;
    }
    let mut outside = String::new();
    let mut depth = 0;
    for character in literal.chars() {
        match character {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 => outside.push(character),
            _ => {}
        }
    }
    let mut characters = outside.chars();
    let capitalised = characters.next().is_some_and(char::is_uppercase)
        && characters.next().is_some_and(char::is_lowercase);
    let words = outside
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphabetic));
    capitalised || words.count() > 1
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// The `{name}`s that wallr-ui replaces.
fn placeholders(text: &str) -> BTreeSet<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}'))
        .map(|(name, _)| name)
        .filter(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase()))
        .collect()
}

#[test]
fn the_template_lists_every_message_of_the_source() {
    let expected = Source::read().template();
    let path = root().join(TEMPLATE);
    if std::env::var_os("UPDATE_TRANSLATIONS").is_some() {
        std::fs::write(&path, &expected).unwrap();
    }

    let template = std::fs::read_to_string(&path).unwrap();

    assert!(
        template == expected,
        "{TEMPLATE} is out of date: run `mise l10n:update`"
    );
}

#[test]
fn the_translations_match_the_messages_of_the_source() {
    let messages: BTreeMap<_, _> = Source::read().messages.into_iter().collect();
    let mut errors = Vec::new();
    for path in files(&root().join("po"), "po") {
        let language = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        if text.lines().any(|line| line.starts_with("#~")) {
            errors.push(format!("{language}: remove the obsolete `#~` messages"));
        }
        let catalog = polib::po_file::parse(&path).unwrap();
        let mut translated = BTreeSet::new();
        for message in catalog.messages() {
            let one = message.msgid().to_owned();
            let several = message.msgid_plural().ok().map(str::to_owned);
            let key = (one, several);
            if !messages.contains_key(&key) {
                errors.push(format!("{language}: obsolete message {:?}", key.0));
                continue;
            }
            if message.is_fuzzy() || !message.is_translated() {
                continue;
            }
            let forms = match message.msgstr_plural() {
                Ok(forms) => forms.iter().map(String::as_str).collect(),
                Err(_) => vec![message.msgstr().unwrap()],
            };
            let expected = if message.is_plural() {
                catalog.metadata.plural_rules.nplurals
            } else {
                1
            };
            if forms.len() != expected {
                errors.push(format!("{language}: {:?} needs {expected} forms", key.0));
            }
            let allowed = [
                placeholders(&key.0),
                placeholders(key.1.as_deref().unwrap_or(&key.0)),
            ];
            if forms
                .iter()
                .any(|form| !allowed.contains(&placeholders(form)))
            {
                errors.push(format!(
                    "{language}: {:?} must keep the same {{names}}",
                    key.0
                ));
            }
            translated.insert(key);
        }
        if COMPLETE.contains(&language.as_str()) {
            for (message, _) in messages.iter().filter(|(m, _)| !translated.contains(m)) {
                errors.push(format!("{language}: not translated {:?}", message.0));
            }
        }
    }

    assert!(errors.is_empty(), "\n{}", errors.join("\n"));
}

#[test]
fn every_complete_language_has_a_file() {
    for language in COMPLETE {
        assert!(root().join(format!("po/{language}.po")).is_file());
    }
}

#[test]
fn no_text_of_the_interface_is_left_untranslated() {
    let unmarked = Source::read().unmarked;

    assert!(
        unmarked.is_empty(),
        "wrap these in `tr`, `trf` or `noop`:\n{}",
        unmarked.join("\n")
    );
}
