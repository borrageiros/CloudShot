//! Translation of OCR text: languages, the route between two of them, the
//! source language guess, reflowing OCR lines and the model manifest.
//!
//! Behaviour: docs/BEHAVIOUR.md § Translation. Models are Mozilla's
//! Firefox Translations models, one per direction to or from English; the
//! binary downloads and runs them (`actions::translate`).

use std::fmt;

/// A language that can be translated (Latin script only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Language {
    /// Afrikaans.
    Afrikaans,
    /// Azerbaijani.
    Azerbaijani,
    /// Catalan.
    Catalan,
    /// Czech.
    Czech,
    /// Danish.
    Danish,
    /// German.
    German,
    /// English.
    English,
    /// Spanish.
    Spanish,
    /// Estonian.
    Estonian,
    /// Finnish.
    Finnish,
    /// French.
    French,
    /// Croatian.
    Croatian,
    /// Hungarian.
    Hungarian,
    /// Indonesian.
    Indonesian,
    /// Italian.
    Italian,
    /// Lithuanian.
    Lithuanian,
    /// Latvian.
    Latvian,
    /// Norwegian (Bokmål).
    Norwegian,
    /// Dutch.
    Dutch,
    /// Polish.
    Polish,
    /// Portuguese.
    Portuguese,
    /// Romanian.
    Romanian,
    /// Slovak.
    Slovak,
    /// Slovenian.
    Slovenian,
    /// Swedish.
    Swedish,
    /// Tagalog.
    Tagalog,
    /// Turkish.
    Turkish,
}

/// Codes of one language: (language, model code, Tesseract code, detector).
const CODES: [(Language, &str, &str, whatlang::Lang); 27] = [
    (Language::Afrikaans, "af", "afr", whatlang::Lang::Afr),
    (Language::Azerbaijani, "az", "aze", whatlang::Lang::Aze),
    (Language::Catalan, "ca", "cat", whatlang::Lang::Cat),
    (Language::Czech, "cs", "ces", whatlang::Lang::Ces),
    (Language::Danish, "da", "dan", whatlang::Lang::Dan),
    (Language::German, "de", "deu", whatlang::Lang::Deu),
    (Language::English, "en", "eng", whatlang::Lang::Eng),
    (Language::Spanish, "es", "spa", whatlang::Lang::Spa),
    (Language::Estonian, "et", "est", whatlang::Lang::Est),
    (Language::Finnish, "fi", "fin", whatlang::Lang::Fin),
    (Language::French, "fr", "fra", whatlang::Lang::Fra),
    (Language::Croatian, "hr", "hrv", whatlang::Lang::Hrv),
    (Language::Hungarian, "hu", "hun", whatlang::Lang::Hun),
    (Language::Indonesian, "id", "ind", whatlang::Lang::Ind),
    (Language::Italian, "it", "ita", whatlang::Lang::Ita),
    (Language::Lithuanian, "lt", "lit", whatlang::Lang::Lit),
    (Language::Latvian, "lv", "lav", whatlang::Lang::Lav),
    (Language::Norwegian, "nb", "nor", whatlang::Lang::Nob),
    (Language::Dutch, "nl", "nld", whatlang::Lang::Nld),
    (Language::Polish, "pl", "pol", whatlang::Lang::Pol),
    (Language::Portuguese, "pt", "por", whatlang::Lang::Por),
    (Language::Romanian, "ro", "ron", whatlang::Lang::Ron),
    (Language::Slovak, "sk", "slk", whatlang::Lang::Slk),
    (Language::Slovenian, "sl", "slv", whatlang::Lang::Slv),
    (Language::Swedish, "sv", "swe", whatlang::Lang::Swe),
    (Language::Tagalog, "tl", "tgl", whatlang::Lang::Tgl),
    (Language::Turkish, "tr", "tur", whatlang::Lang::Tur),
];

impl Language {
    /// Every language, in code order.
    pub fn all() -> impl Iterator<Item = Self> {
        CODES.iter().map(|c| c.0)
    }

    fn codes(self) -> &'static (Language, &'static str, &'static str, whatlang::Lang) {
        // CODES lists every variant (checked by a test), so the fallback
        // to English is never taken.
        CODES.iter().find(|c| c.0 == self).unwrap_or(&CODES[6])
    }

    /// The ISO 639-1 code the models use (`es`); also the settings name.
    pub fn code(self) -> &'static str {
        self.codes().1
    }

    /// The Tesseract language code (`spa`).
    pub fn tesseract(self) -> &'static str {
        self.codes().2
    }

    /// Parses [`Self::code`], ignoring case.
    pub fn from_code(code: &str) -> Option<Self> {
        let code = code.trim();
        CODES
            .iter()
            .find(|c| c.1.eq_ignore_ascii_case(code))
            .map(|c| c.0)
    }

    /// The language of a Tesseract code (`spa`), if it can be translated.
    pub fn from_tesseract(code: &str) -> Option<Self> {
        CODES.iter().find(|c| c.2 == code.trim()).map(|c| c.0)
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// One translation direction, served by one model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pair {
    /// Source language.
    pub from: Language,
    /// Target language.
    pub to: Language,
}

impl Pair {
    /// The pair's name in the manifest and on disk: `es-en`.
    pub fn name(self) -> String {
        format!("{}-{}", self.from, self.to)
    }

    /// Parses [`Self::name`].
    pub fn from_name(name: &str) -> Option<Self> {
        let (from, to) = name.split_once('-')?;
        Some(Self {
            from: Language::from_code(from)?,
            to: Language::from_code(to)?,
        })
    }
}

/// The models to run, in order, to translate `from` into `to`: one when
/// either side is English, two through English otherwise, none when both
/// are the same.
pub fn route(from: Language, to: Language) -> Vec<Pair> {
    use Language::English;
    if from == to {
        Vec::new()
    } else if from == English || to == English {
        vec![Pair { from, to }]
    } else {
        vec![Pair { from, to: English }, Pair { from: English, to }]
    }
}

/// The detected language of `text`, when the detector is confident and the
/// language can be translated.
pub fn detect(text: &str) -> Option<Language> {
    let info = whatlang::detect(text)?;
    if !info.is_reliable() {
        return None;
    }
    CODES.iter().find(|c| c.3 == info.lang()).map(|c| c.0)
}

/// The source language to offer for `text` translated into `target`: the
/// detected language, else the first OCR language (Tesseract codes, in
/// order of preference) that is not the target, else English, else
/// Spanish when the target is English.
pub fn source_language(text: &str, ocr_languages: &[String], target: Language) -> Language {
    if let Some(lang) = detect(text) {
        return lang;
    }
    ocr_languages
        .iter()
        .filter_map(|code| Language::from_tesseract(code))
        .find(|&l| l != target)
        .unwrap_or(if target == Language::English {
            Language::Spanish
        } else {
            Language::English
        })
}

/// Joins the lines of OCR text into the sentences they belong to, so each
/// is translated whole. A line goes on with the next unless it ends a
/// sentence (`.`, `!`, `?`, `:`, `;`) or the next one starts a list item;
/// a blank line separates paragraphs. A word split with a hyphen at the
/// end of a line is joined again.
pub fn reflow(text: &str) -> Vec<String> {
    let mut paragraphs = Vec::new();
    let mut current = String::new();
    let mut flush = |current: &mut String| {
        if !current.is_empty() {
            paragraphs.push(std::mem::take(current));
        }
    };
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            flush(&mut current);
            continue;
        }
        if current.is_empty() {
            current.push_str(line);
        } else if ends_sentence(&current) || starts_item(line) {
            flush(&mut current);
            current.push_str(line);
        } else if current.ends_with('-') && line.starts_with(char::is_lowercase) {
            current.pop();
            current.push_str(line);
        } else {
            current.push(' ');
            current.push_str(line);
        }
    }
    flush(&mut current);
    paragraphs
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end_matches(['"', '\'', ')', '»', '”'])
        .ends_with(['.', '!', '?', ':', ';'])
}

fn starts_item(line: &str) -> bool {
    line.starts_with(['-', '•', '*', '–', '—'])
        || line
            .split_once(['.', ')'])
            .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// What a model file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    /// The model weights.
    Model,
    /// The SentencePiece vocabulary (source and target share it).
    Vocab,
    /// The lexical shortlist (speeds decoding up).
    Shortlist,
}

impl FileKind {
    /// Every kind a pair needs.
    pub const ALL: [Self; 3] = [Self::Model, Self::Vocab, Self::Shortlist];

    /// Name in the manifest.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Vocab => "vocab",
            Self::Shortlist => "lex",
        }
    }

    /// File name on disk, once unpacked.
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Model => "model.bin",
            Self::Vocab => "vocab.spm",
            Self::Shortlist => "lex.bin",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// One downloadable file: a gzip-compressed release asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFile {
    /// The direction it serves.
    pub pair: Pair,
    /// What it is.
    pub kind: FileKind,
    /// Release asset name.
    pub asset: String,
    /// Size of the asset in bytes.
    pub size: u64,
    /// SHA-256 of the asset, lower-case hex.
    pub sha256: String,
}

/// Why the manifest cannot be read. `Display` is for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestError {
    /// 1-based line number.
    pub line: usize,
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid translation manifest line {}", self.line)
    }
}

impl std::error::Error for ManifestError {}

/// Parses the manifest: one file per line,
/// `<pair> <kind> <asset> <size> <sha256> [<source>]`; `#` starts a comment.
pub fn parse_manifest(text: &str) -> Result<Vec<ModelFile>, ManifestError> {
    let mut files = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let bad = ManifestError { line: i + 1 };
        let mut parts = line.split_whitespace();
        let mut next = || parts.next().ok_or_else(|| bad.clone());
        let pair = Pair::from_name(next()?).ok_or_else(|| bad.clone())?;
        let kind = FileKind::from_name(next()?).ok_or_else(|| bad.clone())?;
        let asset = next()?.to_string();
        let size = next()?.parse().map_err(|_| bad.clone())?;
        let sha256 = next()?.to_ascii_lowercase();
        if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad);
        }
        files.push(ModelFile {
            pair,
            kind,
            asset,
            size,
            sha256,
        });
    }
    Ok(files)
}

/// The files of `pair`, one per [`FileKind`] in that order; `None` when
/// the manifest lacks any of them.
pub fn files_for(manifest: &[ModelFile], pair: Pair) -> Option<Vec<&ModelFile>> {
    FileKind::ALL
        .iter()
        .map(|&kind| manifest.iter().find(|f| f.pair == pair && f.kind == kind))
        .collect()
}

/// The download URL of `asset` under `base` (a release download folder).
pub fn asset_url(base: &str, asset: &str) -> String {
    format!("{}/{asset}", base.trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Language::*;

    const HASH: &str = "d43baa7ab565a6cdc2bc230a4ab6fcaf7b4a871e53e42cc7128e55871ef36086";

    #[test]
    fn every_language_has_its_codes() {
        assert_eq!(Language::all().count(), 27);
        for lang in Language::all() {
            assert_eq!(Language::from_code(lang.code()), Some(lang));
            assert_eq!(Language::from_tesseract(lang.tesseract()), Some(lang));
        }
        assert_eq!(Language::from_code(" ES "), Some(Spanish));
        assert_eq!(Norwegian.tesseract(), "nor");
        assert_eq!(Language::from_tesseract("chi_sim"), None);
    }

    #[test]
    fn routes_go_through_english_when_neither_side_is_english() {
        assert!(route(Spanish, Spanish).is_empty());
        assert_eq!(
            route(Spanish, English),
            [Pair {
                from: Spanish,
                to: English
            }]
        );
        assert_eq!(
            route(English, French),
            [Pair {
                from: English,
                to: French
            }]
        );
        assert_eq!(
            route(French, Spanish),
            [
                Pair {
                    from: French,
                    to: English
                },
                Pair {
                    from: English,
                    to: Spanish
                }
            ]
        );
        assert_eq!(
            Pair::from_name("fr-en").map(Pair::name).as_deref(),
            Some("fr-en")
        );
        assert_eq!(Pair::from_name("xx-en"), None);
    }

    #[test]
    fn detection_finds_clear_paragraphs_only() {
        assert_eq!(
            detect(
                "Para instalar la aplicación, descarga el instalador desde la página oficial y ejecútalo."
            ),
            Some(Spanish)
        );
        assert_eq!(
            detect("The update failed because the download was interrupted. Please try again."),
            Some(English)
        );
        assert_eq!(
            detect("Die Aktualisierung ist fehlgeschlagen, weil der Download unterbrochen wurde."),
            Some(German)
        );
        assert_eq!(detect("OK"), None);
        // Russian is detected but cannot be translated (Cyrillic).
        assert_eq!(
            detect("Обновление не удалось, потому что загрузка была прервана."),
            None
        );
    }

    #[test]
    fn the_source_falls_back_to_the_ocr_languages() {
        let ocr = ["spa".to_string(), "eng".to_string()];
        assert_eq!(source_language("OK", &ocr, English), Spanish);
        assert_eq!(source_language("OK", &ocr, Spanish), English);
        assert_eq!(source_language("OK", &["chi_sim".into()], English), Spanish);
        assert_eq!(source_language("OK", &[], German), English);
        assert_eq!(
            source_language(
                "Le téléchargement a été interrompu, veuillez réessayer plus tard.",
                &ocr,
                English
            ),
            French
        );
    }

    #[test]
    fn ocr_lines_are_joined_into_sentences() {
        let text = "To install the app, download the\ninstaller and run it. The infor-\nmation is here.\n\nNew paragraph:\n- first item\n- second item\n1. numbered\nEnd";
        assert_eq!(
            reflow(text),
            [
                "To install the app, download the installer and run it. The information is here.",
                "New paragraph:",
                "- first item",
                "- second item",
                "1. numbered End",
            ]
        );
        assert!(reflow(" \n\n").is_empty());
        assert_eq!(
            reflow("Said \"yes.\"\nThen left"),
            ["Said \"yes.\"", "Then left"]
        );
        assert_eq!(reflow("well-\nKnown"), ["well- Known"]);
    }

    #[test]
    fn the_manifest_lists_each_file_of_a_pair() {
        let text = format!(
            "# comment\n\
             es-en model translation-es-en-model.bin.gz 23275925 {HASH} models/es-en/x.gz\n\
             es-en vocab translation-es-en-vocab.spm.gz 410725 {HASH}\n\
             es-en lex translation-es-en-lex.bin.gz 2481365 {}  # trailing\n",
            HASH.to_uppercase()
        );
        let manifest = parse_manifest(&text).unwrap();
        assert_eq!(manifest.len(), 3);
        assert_eq!(manifest[2].sha256, HASH);
        let pair = Pair {
            from: Spanish,
            to: English,
        };
        let files = files_for(&manifest, pair).unwrap();
        assert_eq!(
            files.iter().map(|f| f.kind).collect::<Vec<_>>(),
            FileKind::ALL
        );
        assert_eq!(files[0].size, 23_275_925);
        assert!(
            files_for(
                &manifest,
                Pair {
                    from: English,
                    to: Spanish
                }
            )
            .is_none()
        );
        assert_eq!(
            asset_url("https://example.org/dl/v3.1.0/", "a.gz"),
            "https://example.org/dl/v3.1.0/a.gz"
        );
    }

    #[test]
    fn bad_manifest_lines_are_reported() {
        for (text, line) in [
            ("es-en model a.gz 10", 1),
            ("\nes-xx model a.gz 10 {HASH}", 2),
            ("es-en weights a.gz 10 {HASH}", 1),
            ("es-en model a.gz ten {HASH}", 1),
            ("es-en model a.gz 10 abc", 1),
        ] {
            let text = text.replace("{HASH}", HASH);
            assert_eq!(parse_manifest(&text), Err(ManifestError { line }), "{text}");
        }
    }
}
