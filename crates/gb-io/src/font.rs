//! The fonts installed on this computer, and the outlines of a text in one.

use std::path::{Path, PathBuf};

use gb_core::{DVec2, GbError, Result};
use ttf_parser::{Face, OutlineBuilder};

/// Straight pieces per curve.
const CURVE_STEPS: u32 = 8;

/// One face of an installed font file.
#[derive(Clone, Debug)]
pub struct Font {
    /// Family and style, as the font names itself.
    pub name: String,
    pub path: PathBuf,
    pub index: u32,
}

fn folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if cfg!(windows) {
        if let Some(windows) = std::env::var_os("WINDIR") {
            folders.push(PathBuf::from(windows).join("Fonts"));
        }
        // Fonts installed for one user only.
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            folders.push(PathBuf::from(local).join("Microsoft/Windows/Fonts"));
        }
    } else {
        folders.push(PathBuf::from("/System/Library/Fonts"));
        folders.push(PathBuf::from("/System/Library/Fonts/Supplemental"));
        folders.push(PathBuf::from("/Library/Fonts"));
        if let Some(home) = std::env::var_os("HOME") {
            folders.push(PathBuf::from(home).join("Library/Fonts"));
        }
    }
    folders
}

fn full_name(face: &Face) -> Option<String> {
    face.names()
        .into_iter()
        .filter(|name| name.name_id == ttf_parser::name_id::FULL_NAME)
        .find_map(|name| name.to_string())
}

fn faces_in(path: &Path, found: &mut Vec<Font>) {
    let Ok(data) = std::fs::read(path) else {
        return;
    };
    let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
    for index in 0..count {
        let Ok(face) = Face::parse(&data, index) else {
            continue;
        };
        // Symbol fonts cannot write words.
        if face.glyph_index('a').is_none() {
            continue;
        }
        if let Some(name) = full_name(&face).filter(|name| !name.starts_with('.')) {
            found.push(Font {
                name,
                path: path.to_path_buf(),
                index,
            });
        }
    }
}

/// All usable fonts, sorted by name.
pub fn system_fonts() -> Vec<Font> {
    let mut found = Vec::new();
    for folder in folders() {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let font = path.extension().is_some_and(|extension| {
                ["ttf", "otf", "ttc"]
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            });
            if font {
                faces_in(&path, &mut found);
            }
        }
    }
    found.sort_by_cached_key(|font| font.name.to_lowercase());
    found.dedup_by(|a, b| a.name == b.name);
    found
}

/// Collects glyph outlines as polygons.
#[derive(Default)]
struct Pen {
    contours: Vec<Vec<DVec2>>,
    points: Vec<DVec2>,
    /// Where the current glyph starts.
    offset: f64,
}

impl Pen {
    fn point(&self, x: f32, y: f32) -> DVec2 {
        DVec2::new(self.offset + f64::from(x), f64::from(y))
    }

    fn curve(&mut self, at: impl Fn(DVec2, f64) -> DVec2) {
        let Some(&from) = self.points.last() else {
            return;
        };
        for step in 1..=CURVE_STEPS {
            self.points
                .push(at(from, f64::from(step) / f64::from(CURVE_STEPS)));
        }
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        let point = self.point(x, y);
        self.points.push(point);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let point = self.point(x, y);
        self.points.push(point);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (middle, end) = (self.point(x1, y1), self.point(x, y));
        self.curve(|from, t| from.lerp(middle, t).lerp(middle.lerp(end, t), t));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, end) = (self.point(x1, y1), self.point(x2, y2), self.point(x, y));
        self.curve(|from, t| {
            let ab = a.lerp(b, t);
            let first = from.lerp(a, t).lerp(ab, t);
            let second = ab.lerp(b.lerp(end, t), t);
            first.lerp(second, t)
        });
    }

    fn close(&mut self) {
        let mut points = std::mem::take(&mut self.points);
        points.dedup();
        if points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        if points.len() >= 3 {
            self.contours.push(points);
        }
    }
}

/// The outlines of one line of text, in font units.
///
/// TrueType and OpenType draw outer outlines in opposite directions; the
/// result is turned so that outer outlines run counter-clockwise.
pub fn text_contours(data: &[u8], index: u32, text: &str) -> Result<Vec<Vec<DVec2>>> {
    let face = Face::parse(data, index)
        .map_err(|error| GbError::Format(format!("unreadable font: {error}")))?;
    let mut pen = Pen::default();
    for letter in text.chars() {
        let Some(glyph) = face.glyph_index(letter) else {
            continue;
        };
        face.outline_glyph(glyph, &mut pen);
        pen.close();
        pen.offset += f64::from(face.glyph_hor_advance(glyph).unwrap_or(0));
    }
    if pen.contours.is_empty() {
        return Err(GbError::Format(
            "the text has no visible letters in this font".to_owned(),
        ));
    }

    // The area of all outlines together is positive when outer ones run
    // counter-clockwise, since holes are smaller than what surrounds them.
    let area: f64 = pen
        .contours
        .iter()
        .flat_map(|points| {
            points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(a, b)| a.perp_dot(*b))
        })
        .sum();
    if area < 0.0 {
        for points in &mut pen.contours {
            points.reverse();
        }
    }
    Ok(pen.contours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_font_draws_letters_with_holes() {
        let fonts = system_fonts();
        // A machine without any of these has nothing to check this with.
        let Some(font) = fonts
            .iter()
            .find(|font| ["Arial", "Segoe UI", "Helvetica"].contains(&font.name.as_str()))
        else {
            return;
        };
        let data = std::fs::read(&font.path).expect("font file");

        let round = text_contours(&data, font.index, "o").expect("outline");
        assert_eq!(round.len(), 2, "a ring and its hole");
        let two = text_contours(&data, font.index, "oo").expect("outline");
        assert_eq!(two.len(), 4);
        let rightmost = |contours: &[Vec<DVec2>]| {
            contours
                .iter()
                .flatten()
                .map(|p| p.x)
                .fold(f64::MIN, f64::max)
        };
        assert!(rightmost(&two) > rightmost(&round) * 1.8, "letters advance");
    }

    #[test]
    fn text_without_visible_letters_is_refused() {
        assert!(text_contours(&[0; 16], 0, "a").is_err());
    }
}
