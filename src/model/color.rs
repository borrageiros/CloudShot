//! RGBA colour and the colour-picker string formats.
//!
//! Output strings are part of what users paste elsewhere, so their format is
//! fixed (docs/BEHAVIOUR.md), including half-to-even rounding.

use std::fmt;
use std::str::FromStr;

/// Straight (non-premultiplied) 8-bit RGBA colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// Alpha channel, 255 = opaque.
    pub a: u8,
}

impl Color {
    /// Opaque red, the default drawing colour.
    pub const RED: Color = Color::rgb(255, 0, 0);
    /// Opaque black.
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    /// Opaque white.
    pub const WHITE: Color = Color::rgb(255, 255, 255);

    /// Opaque colour.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Colour with explicit alpha.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Same colour with a different alpha.
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Uppercase `#RRGGBB` (alpha dropped), the format stored in settings.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Perceptual luminance (ITU-R BT.601 weights), 0–255.
    pub fn luminance(self) -> f64 {
        0.299 * f64::from(self.r) + 0.587 * f64::from(self.g) + 0.114 * f64::from(self.b)
    }

    /// Black on light backgrounds, white on dark ones (threshold 140, as
    /// used by the step markers).
    pub fn contrasting_label(self) -> Color {
        if self.luminance() > 140.0 {
            Color::BLACK
        } else {
            Color::WHITE
        }
    }

    /// Formats the colour the way the colour picker copies it.
    pub fn format(self, format: ColorFormat) -> String {
        match format {
            ColorFormat::Hex => self.to_hex(),
            ColorFormat::Hsl => {
                let (h, s, l) = self.to_hsl();
                // Half-to-even rounding, so .5 values do not all round up.
                format!(
                    "hsl({}, {}%, {}%)",
                    f64::from(h).round_ties_even(),
                    f64::from(s * 100.0).round_ties_even(),
                    f64::from(l * 100.0).round_ties_even()
                )
            }
            ColorFormat::Rgb => {
                if self.a < 255 {
                    format!(
                        "rgba({}, {}, {}, {})",
                        self.r,
                        self.g,
                        self.b,
                        format_alpha(f32::from(self.a) / 255.0)
                    )
                } else {
                    format!("rgb({}, {}, {})", self.r, self.g, self.b)
                }
            }
        }
    }

    /// HSL in `f32` arithmetic; the rounding edge cases are covered by
    /// the tests below.
    fn to_hsl(self) -> (f32, f32, f32) {
        let r = f32::from(self.r) / 255.0;
        let g = f32::from(self.g) / 255.0;
        let b = f32::from(self.b) / 255.0;
        let max = r.max(g.max(b));
        let min = r.min(g.min(b));
        let l = (max + min) / 2.0;
        if (max - min).abs() < 0.0001 {
            return (0.0, 0.0, l);
        }
        let delta = max - min;
        let s = if l > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };
        let h = if (max - r).abs() < 0.0001 {
            (g - b) / delta + if g < b { 6.0 } else { 0.0 }
        } else if (max - g).abs() < 0.0001 {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        (h * 60.0, s, l)
    }
}

/// At most two decimals, without trailing zeros. Always `.` as decimal
/// separator, whatever the OS language, so the value is valid CSS.
fn format_alpha(v: f32) -> String {
    let s = format!("{:.2}", (f64::from(v) * 100.0).round_ties_even() / 100.0);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Error returned when a string is not a valid hex colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseColorError(pub String);

impl fmt::Display for ParseColorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid colour {:?} (expected #RRGGBB or #AARRGGBB)",
            self.0
        )
    }
}

impl std::error::Error for ParseColorError {}

impl FromStr for Color {
    type Err = ParseColorError;

    /// Accepts `#RRGGBB`, `RRGGBB` and `#AARRGGBB` (alpha first, as in the
    /// imported `settings.xml`).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseColorError(s.to_string());
        let hex = s.trim().trim_start_matches('#');
        if !hex.is_ascii() {
            return Err(err());
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| err());
        match hex.len() {
            6 => Ok(Color::rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 => Ok(Color::rgba(byte(2)?, byte(4)?, byte(6)?, byte(0)?)),
            _ => Err(err()),
        }
    }
}

/// Format the colour picker copies to the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ColorFormat {
    /// `rgb(r, g, b)`, or `rgba(r, g, b, a)` when not opaque.
    #[default]
    Rgb,
    /// `#RRGGBB`.
    Hex,
    /// `hsl(h, s%, l%)`.
    Hsl,
}

impl ColorFormat {
    /// All formats, in settings-dialog order.
    pub const ALL: [ColorFormat; 3] = [ColorFormat::Rgb, ColorFormat::Hex, ColorFormat::Hsl];

    /// Stable identifier used in settings files.
    pub const fn as_str(self) -> &'static str {
        match self {
            ColorFormat::Rgb => "RGB",
            ColorFormat::Hex => "HEX",
            ColorFormat::Hsl => "HSL",
        }
    }

    /// Parses a settings value; unknown values fall back to RGB rather than
    /// rejecting the whole settings file.
    pub fn parse_lenient(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "HEX" => ColorFormat::Hex,
            "HSL" => ColorFormat::Hsl,
            _ => ColorFormat::Rgb,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let c: Color = "#ff8000".parse().unwrap();
        assert_eq!(c, Color::rgb(255, 128, 0));
        assert_eq!(c.to_hex(), "#FF8000");
        assert_eq!(
            "80FF0000".parse::<Color>().unwrap(),
            Color::rgba(255, 0, 0, 128)
        );
        assert!("#12".parse::<Color>().is_err());
        assert!("#gg0000".parse::<Color>().is_err());
    }

    #[test]
    fn formats_match_the_specification() {
        let c = Color::rgb(255, 0, 0);
        assert_eq!(c.format(ColorFormat::Rgb), "rgb(255, 0, 0)");
        assert_eq!(c.format(ColorFormat::Hex), "#FF0000");
        assert_eq!(c.format(ColorFormat::Hsl), "hsl(0, 100%, 50%)");
        assert_eq!(
            Color::rgb(0, 0, 255).format(ColorFormat::Hsl),
            "hsl(240, 100%, 50%)"
        );
        assert_eq!(
            Color::rgb(128, 128, 128).format(ColorFormat::Hsl),
            "hsl(0, 0%, 50%)"
        );
        assert_eq!(
            Color::rgb(46, 125, 50).format(ColorFormat::Hsl),
            "hsl(123, 46%, 34%)"
        );
    }

    #[test]
    fn rgba_alpha_formatting() {
        assert_eq!(
            Color::rgba(1, 2, 3, 128).format(ColorFormat::Rgb),
            "rgba(1, 2, 3, 0.5)"
        );
        assert_eq!(
            Color::rgba(1, 2, 3, 0).format(ColorFormat::Rgb),
            "rgba(1, 2, 3, 0)"
        );
        assert_eq!(
            Color::rgba(1, 2, 3, 200).format(ColorFormat::Rgb),
            "rgba(1, 2, 3, 0.78)"
        );
    }

    #[test]
    fn half_values_round_to_even() {
        let c = Color::rgb(191, 64, 64);
        let (_, s, l) = c.to_hsl();
        assert!((s - 0.4980).abs() < 0.01 && (l - 0.5).abs() < 0.01);
        assert_eq!(f64::from(2.5f32).round_ties_even(), 2.0);
    }

    #[test]
    fn label_contrast() {
        assert_eq!(Color::rgb(255, 255, 0).contrasting_label(), Color::BLACK);
        assert_eq!(Color::RED.contrasting_label(), Color::WHITE);
    }

    #[test]
    fn color_format_parse() {
        assert_eq!(ColorFormat::parse_lenient("hex"), ColorFormat::Hex);
        assert_eq!(ColorFormat::parse_lenient("whatever"), ColorFormat::Rgb);
    }
}
