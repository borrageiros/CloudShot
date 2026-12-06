//! Text recognition with Tesseract: the pure parts (languages, arguments,
//! preprocessing decisions, result cleanup, preview).
//!
//! The binary runs the `tesseract` executable (`actions/ocr.rs`).

/// Languages tried when the settings name none: Spanish, then English.
pub const DEFAULT_LANGUAGES: [&str; 2] = ["spa", "eng"];

/// Which bundled language models Tesseract uses. Builds that bundle
/// Tesseract ship both sets; a system Tesseract has whatever its packages
/// installed, and this setting does not apply to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OcrModel {
    /// `tessdata_fast`: small and quick, good for screen text.
    #[default]
    Fast,
    /// `tessdata_best`: somewhat more accurate, 2-3 times slower.
    Best,
}

impl OcrModel {
    /// Both models, in menu order.
    pub const ALL: [Self; 2] = [Self::Fast, Self::Best];

    /// Name in the settings file.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Best => "best",
        }
    }

    /// Parses [`Self::name`], ignoring case.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(name.trim()))
    }

    /// Folder of this model's `.traineddata` files inside the bundled
    /// `tesseract/` folder. Fast is plain `tessdata`, the name Tesseract
    /// looks for by default.
    pub const fn tessdata_dir(self) -> &'static str {
        match self {
            Self::Fast => "tessdata",
            Self::Best => "tessdata_best",
        }
    }

    /// The other model, used when this one is not installed.
    pub const fn fallback(self) -> Self {
        match self {
            Self::Fast => Self::Best,
            Self::Best => Self::Fast,
        }
    }
}

/// Whether `code` looks like a Tesseract language (`eng`, `chi_sim`,
/// `script/Latin`). Guards the `-l` argument.
pub fn is_valid_language(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 64
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/'))
}

/// Languages listed by `tesseract --list-langs` (its first line is a
/// header; `osd` is orientation data, not a language).
pub fn parse_installed_languages(list: &str) -> Vec<String> {
    list.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains(' ') && *l != "osd")
        .filter(|l| is_valid_language(l))
        .map(String::from)
        .collect()
}

/// The configured languages that are installed, in the configured order.
/// `Err` with the configured list when none is installed.
pub fn languages_to_use(
    configured: &[String],
    installed: &[String],
) -> Result<Vec<String>, Vec<String>> {
    let usable: Vec<String> = configured
        .iter()
        .filter(|c| installed.contains(c))
        .cloned()
        .collect();
    if usable.is_empty() {
        Err(configured.to_vec())
    } else {
        Ok(usable)
    }
}

/// Command-line arguments: image on stdin, text on stdout, automatic page
/// segmentation.
pub fn tesseract_args(languages: &[String]) -> Vec<String> {
    vec![
        "stdin".into(),
        "stdout".into(),
        "-l".into(),
        languages.join("+"),
        "--psm".into(),
        "3".into(),
    ]
}

/// How much to enlarge a `width`×`height` selection before recognition.
/// Screen text is small for Tesseract (it prefers ~30 px capitals), so
/// smaller selections are enlarged more; big ones stay as they are.
pub fn upscale_factor(width: u32, height: u32) -> u32 {
    let pixels = u64::from(width) * u64::from(height);
    match pixels {
        0..=500_000 => 3,
        500_001..=2_000_000 => 2,
        _ => 1,
    }
}

/// Whether Tesseract's error output says language data is missing.
pub fn reports_missing_language(stderr: &str) -> bool {
    stderr.contains("Failed loading language") || stderr.contains("Error opening data file")
}

/// Tidies Tesseract output: no form feed, no trailing spaces, at most one
/// blank line in a row, no leading or trailing blank lines.
/// Line breaks are kept, so pasted text keeps its layout.
pub fn clean_text(raw: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for line in raw
        .split('\n')
        .map(|l| l.trim_end_matches(['\r', '\x0c', ' ', '\t']))
    {
        if line.is_empty() && out.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        out.push(line);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// Notification preview: over 50 characters, the first 47 plus `...`.
pub fn preview(text: &str) -> String {
    if text.chars().count() > 50 {
        let head: String = text.chars().take(47).collect();
        format!("{head}...")
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn language_codes_are_checked() {
        for ok in ["eng", "chi_sim", "script/Latin", "deu-frak"] {
            assert!(is_valid_language(ok), "{ok}");
        }
        for bad in ["", "eng spa", "eng;rm", "../x y", "spa+eng"] {
            assert!(!is_valid_language(bad), "{bad}");
        }
    }

    #[test]
    fn installed_languages_skip_the_header_and_osd() {
        let list = "List of available languages in \"/usr/share/tessdata/\" (3):\neng\nosd\nspa\n";
        assert_eq!(parse_installed_languages(list), strings(&["eng", "spa"]));
    }

    #[test]
    fn missing_languages_are_dropped_in_order() {
        let installed = strings(&["eng", "fra"]);
        assert_eq!(
            languages_to_use(&strings(&["spa", "eng"]), &installed),
            Ok(strings(&["eng"]))
        );
        assert_eq!(
            languages_to_use(&strings(&["spa"]), &installed),
            Err(strings(&["spa"]))
        );
    }

    #[test]
    fn arguments_join_languages() {
        assert_eq!(
            tesseract_args(&strings(&["spa", "eng"])),
            strings(&["stdin", "stdout", "-l", "spa+eng", "--psm", "3"])
        );
    }

    #[test]
    fn small_selections_are_enlarged_more() {
        assert_eq!(upscale_factor(300, 40), 3);
        assert_eq!(upscale_factor(1200, 800), 2);
        assert_eq!(upscale_factor(1920, 1080), 1);
    }

    #[test]
    fn output_is_tidied_but_keeps_lines() {
        assert_eq!(
            clean_text("\nHola  \nmundo\n\n\n\nadios\n\x0c"),
            "Hola\nmundo\n\nadios"
        );
        assert_eq!(clean_text(" \n\x0c"), "");
    }

    #[test]
    fn preview_cuts_long_text() {
        let fifty = "x".repeat(50);
        assert_eq!(preview(&fifty), fifty);
        let long = "ñ".repeat(51);
        assert_eq!(preview(&long), format!("{}...", "ñ".repeat(47)));
    }

    #[test]
    fn missing_language_errors_are_recognised() {
        assert!(reports_missing_language(
            "Error opening data file /usr/share/tessdata/spa.traineddata"
        ));
        assert!(!reports_missing_language("Empty page!!"));
    }

    #[test]
    fn ocr_models_round_trip_their_names() {
        for m in OcrModel::ALL {
            assert_eq!(OcrModel::from_name(m.name()), Some(m));
        }
        assert_eq!(OcrModel::from_name(" BEST "), Some(OcrModel::Best));
        assert_eq!(OcrModel::from_name("huge"), None);
        assert_eq!(OcrModel::default(), OcrModel::Fast);
        assert_eq!(OcrModel::Fast.fallback().tessdata_dir(), "tessdata_best");
    }
}
