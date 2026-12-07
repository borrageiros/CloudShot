//! Translation settings: the language OCR text is translated into.
//!
//! Behaviour: docs/BEHAVIOUR.md § Translation. Stored in the
//! `[translation]` table of `settings.toml`.

use serde::{Deserialize, Serialize};

use crate::model::translate::Language;

/// The `[translation]` table.
#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct TranslationFile {
    /// Target language code (`en`).
    target: String,
}

impl Default for TranslationFile {
    fn default() -> Self {
        Self::from(Language::English)
    }
}

impl From<Language> for TranslationFile {
    fn from(target: Language) -> Self {
        Self {
            target: target.code().to_string(),
        }
    }
}

impl TranslationFile {
    /// The target language. Lenient: an unknown code means English, so a
    /// typo here does not cost the user every other setting.
    pub(super) fn target(&self) -> Language {
        Language::from_code(&self.target).unwrap_or(Language::English)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_target_defaults_to_english_and_tolerates_typos() {
        assert_eq!(TranslationFile::default().target(), Language::English);
        let f = TranslationFile {
            target: " ES ".into(),
        };
        assert_eq!(f.target(), Language::Spanish);
        let f = TranslationFile {
            target: "klingon".into(),
        };
        assert_eq!(f.target(), Language::English);
    }
}
