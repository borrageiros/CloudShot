//! Localisation catalogue.
//!
//! Catalogues live in `locales/<lang>.toml` and are embedded at build time.
//! Nested tables flatten to dotted keys (`[tray] capture` → `tray.capture`).
//! English is the source of truth and the fallback for missing keys.
//! Rules: docs/CONVENTIONS.md § i18n.

use std::collections::HashMap;

/// Embedded catalogues; the first one is the fallback.
const CATALOGUES: &[(&str, &str)] = &[
    ("en", include_str!("../locales/en.toml")),
    ("es", include_str!("../locales/es.toml")),
];

/// Every shipped language: code and its own name (`language.name`).
pub(crate) fn languages() -> Vec<(&'static str, String)> {
    CATALOGUES
        .iter()
        .map(|(code, _)| (*code, Catalog::new(Some(code), None).t("language.name")))
        .collect()
}

/// Messages of one language, with English behind it.
pub(crate) struct Catalog {
    lang: &'static str,
    messages: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

impl Catalog {
    /// Picks the language from the user's choice, else the OS locale
    /// (`es-ES` → `es`), else English.
    pub(crate) fn new(preferred: Option<&str>, os_locale: Option<&str>) -> Self {
        let lang = [preferred, os_locale]
            .into_iter()
            .flatten()
            .find_map(supported)
            .unwrap_or("en");
        Self {
            lang,
            messages: load(lang),
            fallback: load("en"),
        }
    }

    /// Code of the language in use.
    pub(crate) fn lang(&self) -> &'static str {
        self.lang
    }

    /// Message for `key`. A missing key falls back to English, then to the
    /// key itself so the gap is visible.
    pub(crate) fn t(&self, key: &str) -> String {
        self.messages
            .get(key)
            .or_else(|| self.fallback.get(key))
            .cloned()
            .unwrap_or_else(|| {
                tracing::warn!(key, "missing translation");
                key.to_string()
            })
    }

    /// Message with `{name}` placeholders replaced.
    pub(crate) fn t_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut text = self.t(key);
        for (name, value) in args {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }
}

/// Supported language code for a locale tag, if any.
fn supported(tag: &str) -> Option<&'static str> {
    let primary = tag
        .split(['-', '_', '.', '@'])
        .next()?
        .trim()
        .to_ascii_lowercase();
    CATALOGUES
        .iter()
        .map(|(code, _)| *code)
        .find(|code| *code == primary)
}

fn load(lang: &str) -> HashMap<String, String> {
    let text = CATALOGUES
        .iter()
        .find(|(code, _)| *code == lang)
        .map_or("", |(_, text)| *text);
    let mut out = HashMap::new();
    match toml::from_str::<toml::Table>(text) {
        Ok(table) => flatten("", &table, &mut out),
        // Only reachable with a broken catalogue, which the tests reject.
        Err(e) => tracing::error!(lang, error = %e, "invalid locale catalogue"),
    }
    out
}

fn flatten(prefix: &str, table: &toml::Table, out: &mut HashMap<String, String>) {
    for (key, value) in table {
        let full = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            toml::Value::Table(t) => flatten(&full, t, out),
            toml::Value::String(s) => {
                out.insert(full, s.clone());
            }
            _ => tracing::error!(key = full, "locale values must be strings"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn placeholders(s: &str) -> BTreeSet<String> {
        s.split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name.to_string()))
            .collect()
    }

    #[test]
    fn every_catalogue_parses_and_has_every_key() {
        let en = load("en");
        assert!(!en.is_empty());
        for (code, text) in CATALOGUES {
            assert!(toml::from_str::<toml::Table>(text).is_ok(), "{code}");
            let other = load(code);
            let a: BTreeSet<_> = en.keys().collect();
            let b: BTreeSet<_> = other.keys().collect();
            assert_eq!(a, b, "keys of {code} differ from en");
            for (key, msg) in &en {
                assert_eq!(
                    placeholders(msg),
                    placeholders(&other[key]),
                    "placeholders of {code}:{key}"
                );
            }
        }
    }

    #[test]
    fn language_selection() {
        assert_eq!(Catalog::new(None, Some("es-ES")).lang(), "es");
        assert_eq!(Catalog::new(None, Some("es_AR.UTF-8")).lang(), "es");
        assert_eq!(Catalog::new(Some("en"), Some("es-ES")).lang(), "en");
        assert_eq!(Catalog::new(Some("fr"), Some("es")).lang(), "es");
        assert_eq!(Catalog::new(None, Some("de-DE")).lang(), "en");
        assert_eq!(Catalog::new(None, None).lang(), "en");
    }

    #[test]
    fn lookup_and_arguments() {
        let es = Catalog::new(Some("es"), None);
        assert_eq!(es.t("tray.exit"), "Salir");
        assert_eq!(es.t("no.such.key"), "no.such.key");
        let mut c = Catalog::new(Some("en"), None);
        c.messages.insert("x.y".into(), "Hi {name}, {name}!".into());
        assert_eq!(c.t_args("x.y", &[("name", "Ana")]), "Hi Ana, Ana!");
    }
}
