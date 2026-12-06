//! SVG path data (`d` attribute) to a tiny-skia path, for shapes written as
//! text (toolbar icons). Supports `M L H V C Q A Z` in both absolute and
//! relative form; arcs become cubic Bezier curves.

use std::f32::consts::{FRAC_PI_2, TAU};

use tiny_skia::{Path, PathBuilder};

/// Parses `d`; `None` if it is malformed or draws nothing.
pub(crate) fn parse(d: &str) -> Option<Path> {
    let mut tokens = Tokens {
        s: d.as_bytes(),
        i: 0,
    };
    let mut pb = PathBuilder::new();
    let (mut cur, mut start) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
    let mut cmd = tokens.command()?;
    loop {
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { cur } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            b'M' => {
                cur = tokens.point(base)?;
                start = cur;
                pb.move_to(cur.0, cur.1);
                // Further pairs after a move are lines.
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                cur = tokens.point(base)?;
                pb.line_to(cur.0, cur.1);
            }
            b'H' => {
                cur.0 = base.0 + tokens.number()?;
                pb.line_to(cur.0, cur.1);
            }
            b'V' => {
                cur.1 = base.1 + tokens.number()?;
                pb.line_to(cur.0, cur.1);
            }
            b'C' => {
                let (a, b, c) = (
                    tokens.point(base)?,
                    tokens.point(base)?,
                    tokens.point(base)?,
                );
                pb.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1);
                cur = c;
            }
            b'Q' => {
                let (a, b) = (tokens.point(base)?, tokens.point(base)?);
                pb.quad_to(a.0, a.1, b.0, b.1);
                cur = b;
            }
            b'A' => {
                let (rx, ry, rot) = (tokens.number()?, tokens.number()?, tokens.number()?);
                let (large, sweep) = (tokens.flag()?, tokens.flag()?);
                let end = tokens.point(base)?;
                arc(&mut pb, cur, (rx, ry), rot, large, sweep, end);
                cur = end;
            }
            b'Z' => {
                pb.close();
                cur = start;
            }
            _ => return None,
        }
        if tokens.at_end() {
            break;
        }
        if let Some(next) = tokens.peek_command() {
            cmd = next;
        } else if cmd.eq_ignore_ascii_case(&b'Z') {
            return None;
        }
    }
    pb.finish()
}

struct Tokens<'a> {
    s: &'a [u8],
    i: usize,
}

impl Tokens<'_> {
    fn skip_separators(&mut self) {
        while self
            .s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_whitespace() || *c == b',')
        {
            self.i += 1;
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip_separators();
        self.i >= self.s.len()
    }

    fn command(&mut self) -> Option<u8> {
        self.skip_separators();
        let c = *self.s.get(self.i)?;
        c.is_ascii_alphabetic().then(|| {
            self.i += 1;
            c
        })
    }

    /// The next command letter, consumed; `None` (nothing consumed) when
    /// a number follows, which repeats the previous command.
    fn peek_command(&mut self) -> Option<u8> {
        self.skip_separators();
        if self.s.get(self.i).is_some_and(u8::is_ascii_alphabetic) {
            self.command()
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let begin = self.i;
        if self.s.get(self.i).is_some_and(|c| *c == b'-' || *c == b'+') {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        std::str::from_utf8(self.s.get(begin..self.i)?)
            .ok()?
            .parse()
            .ok()
    }

    fn flag(&mut self) -> Option<bool> {
        self.skip_separators();
        let c = *self.s.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }

    fn point(&mut self, base: (f32, f32)) -> Option<(f32, f32)> {
        Some((base.0 + self.number()?, base.1 + self.number()?))
    }
}

/// Appends an SVG elliptical arc from `from` to `to` (SVG 1.1, F.6.5),
/// as one cubic per quarter turn at most.
fn arc(
    pb: &mut PathBuilder,
    from: (f32, f32),
    radii: (f32, f32),
    rotation_deg: f32,
    large: bool,
    sweep: bool,
    to: (f32, f32),
) {
    let (mut rx, mut ry) = (radii.0.abs(), radii.1.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        pb.line_to(to.0, to.1);
        return;
    }
    let (sin, cos) = rotation_deg.to_radians().sin_cos();
    let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (x1, y1) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    // Radii too small to reach: scale them up just enough.
    let fit = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if fit > 1.0 {
        rx *= fit.sqrt();
        ry *= fit.sqrt();
    }
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num / den).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cx1, cy1) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let (cx, cy) = (
        cos * cx1 - sin * cy1 + (from.0 + to.0) / 2.0,
        sin * cx1 + cos * cy1 + (from.1 + to.1) / 2.0,
    );
    let start = ((y1 - cy1) / ry).atan2((x1 - cx1) / rx);
    let end = ((-y1 - cy1) / ry).atan2((-x1 - cx1) / rx);
    let mut delta = end - start;
    if sweep && delta < 0.0 {
        delta += TAU;
    } else if !sweep && delta > 0.0 {
        delta -= TAU;
    }
    // The tolerance keeps an exact half or quarter turn from becoming one
    // more segment through rounding in `atan2`, which differs between
    // platforms' maths libraries.
    let segments = (delta.abs() / FRAC_PI_2 - 1e-3).ceil().max(1.0);
    let step = delta / segments;
    // Control point distance of a cubic approximating `step` radians.
    let handle = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |a: f32, along: f32| {
        let (s, c) = a.sin_cos();
        let (ex, ey) = (rx * (c - along * s), ry * (s + along * c));
        (cx + cos * ex - sin * ey, cy + sin * ex + cos * ey)
    };
    let mut a = start;
    for _ in 0..segments as u32 {
        let b = a + step;
        let c1 = point(a, handle);
        let c2 = point(b, -handle);
        let p = point(b, 0.0);
        pb.cubic_to(c1.0, c1.1, c2.0, c2.1, p.0, p.1);
        a = b;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(d: &str) -> (f32, f32, f32, f32) {
        let b = parse(d).unwrap().compute_tight_bounds().unwrap();
        (b.left(), b.top(), b.right(), b.bottom())
    }

    #[test]
    fn absolute_and_relative_commands_reach_the_same_points() {
        assert_eq!(bounds("M2 3 L10 3 V8 H2 Z"), (2.0, 3.0, 10.0, 8.0));
        assert_eq!(bounds("m2 3 l8 0 v5 h-8 z"), (2.0, 3.0, 10.0, 8.0));
    }

    #[test]
    fn numbers_without_separators_and_implicit_lines_parse() {
        assert_eq!(bounds("M1-1L3.5.5 4 6"), (1.0, -1.0, 4.0, 6.0));
    }

    #[test]
    fn half_circle_arc_bulges_by_its_radius() {
        let (l, t, r, b) = bounds("M2 10 A5 5 0 0 1 12 10");
        // Two cubics, not three: control points of a third would reach
        // past the circle.
        let path = parse("M2 10 A5 5 0 0 1 12 10").unwrap();
        assert_eq!(path.len(), 3, "move + 2 cubics");
        for (got, want) in [(l, 2.0), (t, 5.0), (r, 12.0), (b, 10.0)] {
            assert!((got - want).abs() < 0.01, "{got} != {want}");
        }
    }

    #[test]
    fn malformed_data_gives_nothing() {
        assert!(parse("").is_none());
        assert!(parse("M1").is_none());
        assert!(parse("X1 2").is_none());
        assert!(parse("M1 2 A1 1 0 2 0 3 4").is_none());
    }
}
