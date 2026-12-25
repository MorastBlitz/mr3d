//! Turning pictures into geometry: a height relief, or the outline of the dark
//! areas as a pattern for embossing.

use std::collections::HashMap;

use gb_core::{DVec2, DVec3, GbError, Mesh, Result};

use crate::shapes::normalise;

/// How far, in pixels, a traced outline may be straightened.
const TRACE_TOLERANCE: f64 = 0.9;

/// A plate whose top follows `heights` (row by row from the top, 0 to 1),
/// `width` millimetres wide, on a base of `base` with `raise` on top.
pub fn relief(heights: &[f64], columns: usize, width: f64, base: f64, raise: f64) -> Result<Mesh> {
    let rows = heights.len() / columns.max(1);
    if columns < 2 || rows < 2 || width <= 0.0 || base <= 0.0 || raise < 0.0 {
        return Err(GbError::OperationFailed(
            "a relief needs a picture of at least 2 × 2 pixels and a base".to_owned(),
        ));
    }
    // The pixels span the whole plate, so the outer ones lie on its rim.
    let depth = width * rows as f64 / columns as f64;
    let at = |column: usize, row: usize, z: f64| {
        DVec3::new(
            width * (column as f64 / (columns - 1) as f64 - 0.5),
            depth * (0.5 - row as f64 / (rows - 1) as f64),
            z,
        )
    };

    let mut positions = Vec::with_capacity(columns * rows * 2);
    for row in 0..rows {
        for column in 0..columns {
            let height = heights[row * columns + column].clamp(0.0, 1.0);
            positions.push(at(column, row, base + raise * height));
        }
    }
    for row in 0..rows {
        for column in 0..columns {
            positions.push(at(column, row, 0.0));
        }
    }

    let top = |column: usize, row: usize| (row * columns + column) as u32;
    let under = (columns * rows) as u32;
    let mut triangles = Vec::new();
    for row in 0..rows - 1 {
        for column in 0..columns - 1 {
            let [a, b, c, d] = [
                top(column, row),
                top(column + 1, row),
                top(column + 1, row + 1),
                top(column, row + 1),
            ];
            triangles.extend([[a, d, c], [a, c, b]]);
            triangles.extend([
                [a + under, c + under, d + under],
                [a + under, b + under, c + under],
            ]);
        }
    }
    // The rim, walked counter-clockwise seen from above.
    let rim: Vec<u32> = (0..rows - 1)
        .map(|row| top(0, row))
        .chain((0..columns - 1).map(|column| top(column, rows - 1)))
        .chain((1..rows).rev().map(|row| top(columns - 1, row)))
        .chain((1..columns).rev().map(|column| top(column, 0)))
        .collect();
    for (&from, &to) in rim.iter().zip(rim.iter().cycle().skip(1)) {
        triangles.extend([
            [from, from + under, to + under],
            [from, to + under, to],
        ]);
    }
    Mesh::new(positions, triangles)
}

/// Removes points that lie within `tolerance` of the line through their
/// neighbours (Ramer–Douglas–Peucker).
fn thin(points: &[DVec2], tolerance: f64, kept: &mut Vec<DVec2>) {
    let (first, last) = (points[0], points[points.len() - 1]);
    let along = (last - first).normalize_or_zero();
    let farthest = points
        .iter()
        .enumerate()
        .skip(1)
        .take(points.len().saturating_sub(2))
        .map(|(index, point)| (index, along.perp_dot(*point - first).abs()))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    match farthest {
        Some((index, distance)) if distance > tolerance => {
            thin(&points[..=index], tolerance, kept);
            thin(&points[index..], tolerance, kept);
        }
        _ => kept.push(first),
    }
}

/// The outlines of the marked pixels of a picture `columns` wide, centred and
/// one unit high.
pub fn trace(mask: &[bool], columns: usize) -> Vec<Vec<DVec2>> {
    let rows = mask.len() / columns.max(1);
    let set = |column: i64, row: i64| {
        column >= 0
            && row >= 0
            && (column as usize) < columns
            && (row as usize) < rows
            && mask[row as usize * columns + column as usize]
    };

    // Pixel borders between marked and unmarked, the marked side on the left
    // with y pointing up.
    let mut next: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
    let mut starts = Vec::new();
    for row in 0..rows as i64 {
        for column in 0..columns as i64 {
            if !set(column, row) {
                continue;
            }
            let (left, right, high, low) = (column, column + 1, -row, -row - 1);
            for (free, from, to) in [
                (!set(column, row + 1), (left, low), (right, low)),
                (!set(column + 1, row), (right, low), (right, high)),
                (!set(column, row - 1), (right, high), (left, high)),
                (!set(column - 1, row), (left, high), (left, low)),
            ] {
                if free {
                    next.entry(from).or_default().push(to);
                    starts.push(from);
                }
            }
        }
    }

    let mut contours = Vec::new();
    for start in starts {
        let mut loop_points = Vec::new();
        let mut at = start;
        while let Some(to) = next.get_mut(&at).and_then(Vec::pop) {
            loop_points.push(DVec2::new(at.0 as f64, at.1 as f64));
            at = to;
        }
        if loop_points.len() < 4 {
            continue;
        }
        // A closed loop is thinned in two halves.
        let half = loop_points.len() / 2;
        loop_points.push(loop_points[0]);
        let mut kept = Vec::new();
        thin(&loop_points[..=half], TRACE_TOLERANCE, &mut kept);
        thin(&loop_points[half..], TRACE_TOLERANCE, &mut kept);
        // Specks of a pixel or two are noise.
        if kept.len() >= 3 {
            contours.push(kept);
        }
    }
    normalise(&mut contours);
    contours
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_picture_gives_a_block() {
        // Twice as wide as high: 20 × 10 mm, 1 mm base plus 2 mm relief.
        let block = relief(&[1.0; 8 * 4], 8, 20.0, 1.0, 2.0).expect("relief");
        assert!(block.is_watertight());
        assert!((block.signed_volume() - 600.0).abs() < 1e-9);
        assert!((block.bounds().size() - DVec3::new(20.0, 10.0, 3.0)).length() < 1e-9);
    }

    #[test]
    fn bright_pixels_stand_higher() {
        let heights = [0.0, 1.0, 0.0, 1.0];
        let slope = relief(&heights, 2, 10.0, 1.0, 4.0).expect("relief");
        assert!(slope.is_watertight());
        assert!((slope.signed_volume() - 300.0).abs() < 1e-9);
        let high = slope
            .positions()
            .iter()
            .find(|p| p.z > 4.0)
            .expect("a high point");
        assert!(high.x > 0.0);
    }

    #[test]
    fn a_frame_of_pixels_traces_to_an_outline_and_a_hole() {
        let size = 12;
        let mask: Vec<bool> = (0..size * size)
            .map(|index| {
                let (x, y) = (index % size, index / size);
                (1..11).contains(&x)
                    && (1..11).contains(&y)
                    && !((4..8).contains(&x) && (4..8).contains(&y))
            })
            .collect();
        let contours = trace(&mask, size);
        assert_eq!(contours.len(), 2);

        let area = |points: &Vec<DVec2>| {
            points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(a, b)| a.perp_dot(*b))
                .sum::<f64>()
                * 0.5
        };
        // One unit high in total: ten pixels are 1.0.
        let total: f64 = contours.iter().map(area).sum();
        assert!((total - (1.0 - 0.16)).abs() < 0.05, "{total}");
    }

    #[test]
    fn an_empty_picture_has_no_outline() {
        assert!(trace(&[false; 9], 3).is_empty());
        assert!(relief(&[0.0], 1, 10.0, 1.0, 1.0).is_err());
    }
}
