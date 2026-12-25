//! The flat face around a point, so that a pattern can snap to its middle.

use std::collections::HashMap;

use gb_core::{DVec2, DVec3, Mesh};

/// A flat face seen from outside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// Middle of the rectangle that encloses the face.
    pub middle: DVec3,
    pub right: DVec3,
    pub up: DVec3,
    /// Half width and half height of that rectangle.
    pub half: DVec2,
}

/// A point pulled onto the middle lines of its face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapped {
    pub point: DVec3,
    /// Onto the upright line through the middle.
    pub upright: bool,
    /// Onto the level line through the middle.
    pub level: bool,
}

/// Neighbouring triangles that meet at less than about 20 degrees belong to a
/// rounded surface.
const ROUNDED: f64 = 0.94;

/// The directions "right" and "up" of a pattern on a surface with this normal.
pub(crate) fn frame(out: DVec3) -> (DVec3, DVec3) {
    let hint = if out.z.abs() > 0.99 {
        DVec3::Y
    } else {
        DVec3::Z
    };
    let up = (hint - out * hint.dot(out)).normalize();
    (up.cross(out), up)
}

/// The flat face of `body` that holds `point`. `None` where the surface is
/// rounded, because a single facet of it has no middle worth finding.
pub fn flat_face(body: &Mesh, point: DVec3, normal: DVec3) -> Option<Face> {
    let out = normal.normalize_or_zero();
    let corners = |triangle: &[u32; 3]| triangle.map(|index| body.positions()[index as usize]);
    let normals: Vec<DVec3> = body
        .triangles()
        .iter()
        .map(|triangle| {
            let [a, b, c] = corners(triangle);
            (b - a).cross(c - a).normalize_or_zero()
        })
        .collect();

    // The triangle of this plane under the point.
    let start = body
        .triangles()
        .iter()
        .enumerate()
        .position(|(index, triangle)| {
            let [a, b, c] = corners(triangle);
            normals[index].dot(out) > 0.9999
                && (point - a).dot(out).abs() < 1e-3
                && [(a, b), (b, c), (c, a)]
                    .iter()
                    .all(|&(from, to)| (to - from).cross(point - from).dot(out) >= -1e-6)
        })?;

    let mut by_edge: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    let edges = |triangle: [u32; 3]| {
        let [a, b, c] = triangle;
        [(a, b), (b, c), (c, a)].map(|(from, to)| (from.min(to), from.max(to)))
    };
    for (index, triangle) in body.triangles().iter().enumerate() {
        for edge in edges(*triangle) {
            by_edge.entry(edge).or_default().push(index);
        }
    }

    // Spread over all triangles of the same plane that hang together.
    let (right, up) = frame(out);
    let (mut min, mut max) = (DVec2::MAX, DVec2::MIN);
    let mut seen = vec![false; normals.len()];
    let mut open = vec![start];
    seen[start] = true;
    while let Some(index) = open.pop() {
        let triangle = body.triangles()[index];
        for corner in corners(&triangle) {
            let flat = DVec2::new((corner - point).dot(right), (corner - point).dot(up));
            min = min.min(flat);
            max = max.max(flat);
        }
        for edge in edges(triangle) {
            for &other in &by_edge[&edge] {
                let alike = normals[other].dot(out);
                if alike > 0.9999 {
                    if !seen[other] {
                        seen[other] = true;
                        open.push(other);
                    }
                } else if alike > ROUNDED {
                    return None;
                }
            }
        }
    }

    let centre = (min + max) * 0.5;
    Some(Face {
        middle: point + right * centre.x + up * centre.y,
        right,
        up,
        half: (max - min) * 0.5,
    })
}

impl Face {
    /// Pulls a point of the face onto the middle lines closer than `reach`.
    pub fn snap(&self, point: DVec3, reach: f64) -> Snapped {
        let across = (point - self.middle).dot(self.right);
        let along = (point - self.middle).dot(self.up);
        let upright = across.abs() <= reach;
        let level = along.abs() <= reach;
        let mut pulled = point;
        if upright {
            pulled -= self.right * across;
        }
        if level {
            pulled -= self.up * along;
        }
        Snapped {
            point: pulled,
            upright,
            level,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cube, cylinder};

    fn front() -> Face {
        let body = cube(DVec3::new(30.0, 20.0, 10.0));
        flat_face(&body, DVec3::new(9.0, -10.0, 2.0), -DVec3::Y).expect("face")
    }

    #[test]
    fn the_middle_of_a_box_side_is_found() {
        let face = front();
        assert!((face.middle - DVec3::new(0.0, -10.0, 0.0)).length() < 1e-9);
        assert!((face.right - DVec3::X).length() < 1e-9);
        assert!((face.up - DVec3::Z).length() < 1e-9);
        assert!((face.half - DVec2::new(15.0, 5.0)).length() < 1e-9);
    }

    #[test]
    fn each_middle_line_catches_on_its_own() {
        let face = front();
        let near_upright = face.snap(DVec3::new(0.4, -10.0, 3.0), 1.0);
        assert_eq!((near_upright.upright, near_upright.level), (true, false));
        assert!((near_upright.point - DVec3::new(0.0, -10.0, 3.0)).length() < 1e-9);

        let near_both = face.snap(DVec3::new(-0.4, -10.0, 0.6), 1.0);
        assert_eq!((near_both.upright, near_both.level), (true, true));
        assert!((near_both.point - face.middle).length() < 1e-9);

        let far = face.snap(DVec3::new(6.0, -10.0, 3.0), 1.0);
        assert_eq!((far.upright, far.level), (false, false));
    }

    #[test]
    fn a_round_side_has_no_middle_but_a_round_top_has() {
        let body = cylinder(10.0, 20.0, 64);
        let turn = std::f64::consts::PI / 64.0;
        let side = DVec3::new(turn.cos(), turn.sin(), 0.0);
        let point = side * 10.0 * turn.cos();
        assert!(flat_face(&body, point, side).is_none());

        let top = body.bounds().max.z;
        let face = flat_face(&body, DVec3::new(3.0, 1.0, top), DVec3::Z).expect("top");
        assert!((face.middle - DVec3::new(0.0, 0.0, top)).length() < 1e-9);
    }
}
