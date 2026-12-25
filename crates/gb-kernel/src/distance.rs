//! Distance and inside/outside queries against a closed mesh.
//!
//! Hollowing samples hundreds of thousands of points, so the triangles are
//! kept in a tree of boxes and a query only visits the ones nearby.

use gb_core::{DVec3, Mesh};

const LEAF_SIZE: usize = 8;
/// An arbitrary direction that is unlikely to run along an edge or a face.
const RAY: DVec3 = DVec3::new(0.577_215_664, 0.618_033_988, 0.533_441_2);

struct Node {
    min: DVec3,
    max: DVec3,
    /// Range in `triangles` for a leaf; otherwise the two children.
    start: usize,
    end: usize,
    children: Option<(usize, usize)>,
}

pub(crate) struct Surface {
    triangles: Vec<[DVec3; 3]>,
    nodes: Vec<Node>,
}

impl Surface {
    pub(crate) fn new(mesh: &Mesh) -> Self {
        let mut surface = Self {
            triangles: (0..mesh.triangle_count())
                .map(|index| mesh.triangle_vertices(index))
                .collect(),
            nodes: Vec::new(),
        };
        let count = surface.triangles.len();
        surface.build(0, count);
        surface
    }

    fn build(&mut self, start: usize, end: usize) -> usize {
        let (min, max) = self.triangles[start..end]
            .iter()
            .flatten()
            .fold((DVec3::MAX, DVec3::MIN), |(min, max), point| {
                (min.min(*point), max.max(*point))
            });
        let index = self.nodes.len();
        self.nodes.push(Node {
            min,
            max,
            start,
            end,
            children: None,
        });
        if end - start > LEAF_SIZE {
            // Halve along the longest side of the box.
            let size = max - min;
            let axis = if size.x >= size.y && size.x >= size.z {
                0
            } else if size.y >= size.z {
                1
            } else {
                2
            };
            let middle = (end - start) / 2;
            self.triangles[start..end].select_nth_unstable_by(middle, |a, b| {
                let along = |t: &[DVec3; 3]| t[0][axis] + t[1][axis] + t[2][axis];
                along(a).total_cmp(&along(b))
            });
            let left = self.build(start, start + middle);
            let right = self.build(start + middle, end);
            self.nodes[index].children = Some((left, right));
        }
        index
    }

    /// Distance from `point` to the nearest triangle.
    pub(crate) fn distance(&self, point: DVec3) -> f64 {
        let mut best = f64::INFINITY;
        if !self.nodes.is_empty() {
            self.nearest(0, point, &mut best);
        }
        best.sqrt()
    }

    fn nearest(&self, index: usize, point: DVec3, best: &mut f64) {
        let node = &self.nodes[index];
        match node.children {
            None => {
                for triangle in &self.triangles[node.start..node.end] {
                    let found = closest(point, triangle).distance_squared(point);
                    *best = best.min(found);
                }
            }
            Some((left, right)) => {
                let gap = |child: usize| {
                    let node = &self.nodes[child];
                    point.clamp(node.min, node.max).distance_squared(point)
                };
                let (mut first, mut second) = ((left, gap(left)), (right, gap(right)));
                if second.1 < first.1 {
                    std::mem::swap(&mut first, &mut second);
                }
                for (child, gap) in [first, second] {
                    if gap < *best {
                        self.nearest(child, point, best);
                    }
                }
            }
        }
    }

    /// The first hit of a ray: distance along it and the outward normal there.
    pub(crate) fn raycast(&self, origin: DVec3, direction: DVec3) -> Option<(f64, DVec3)> {
        let mut best: Option<(f64, DVec3)> = None;
        let mut pending = vec![0];
        while let Some(index) = pending.pop() {
            let Some(node) = self.nodes.get(index) else {
                continue;
            };
            let limit = best.map_or(f64::INFINITY, |(distance, _)| distance);
            // A box flat along an axis must still be hit.
            let near = (node.min - 1e-9 - origin) / direction;
            let far = (node.max + 1e-9 - origin) / direction;
            let enter = near.min(far).max_element();
            let leave = near.max(far).min_element();
            if enter > leave || leave < 0.0 || enter > limit {
                continue;
            }
            match node.children {
                Some((left, right)) => pending.extend([left, right]),
                None => {
                    for triangle in &self.triangles[node.start..node.end] {
                        if let Some(distance) = hit(origin, direction, triangle)
                            && distance < best.map_or(f64::INFINITY, |(found, _)| found)
                        {
                            let [a, b, c] = *triangle;
                            best = Some((distance, (b - a).cross(c - a).normalize_or_zero()));
                        }
                    }
                }
            }
        }
        best
    }

    /// Whether `point` is enclosed: a ray from it leaves an odd number of times.
    pub(crate) fn contains(&self, point: DVec3) -> bool {
        let mut crossings = 0;
        let mut pending = vec![0];
        while let Some(index) = pending.pop() {
            let Some(node) = self.nodes.get(index) else {
                continue;
            };
            let near = (node.min - point) / RAY;
            let far = (node.max - point) / RAY;
            if near.min(far).max_element() > near.max(far).min_element()
                || near.max(far).min_element() < 0.0
            {
                continue;
            }
            match node.children {
                Some((left, right)) => pending.extend([left, right]),
                None => {
                    crossings += self.triangles[node.start..node.end]
                        .iter()
                        .filter(|triangle| hit(point, RAY, triangle).is_some())
                        .count();
                }
            }
        }
        crossings % 2 == 1
    }
}

/// Distance along the ray to the triangle, seen from either side.
fn hit(origin: DVec3, direction: DVec3, [a, b, c]: &[DVec3; 3]) -> Option<f64> {
    let (ab, ac) = (*b - *a, *c - *a);
    let p = direction.cross(ac);
    let determinant = ab.dot(p);
    if determinant.abs() < 1e-12 {
        return None;
    }
    let from_a = origin - *a;
    let u = from_a.dot(p) / determinant;
    let q = from_a.cross(ab);
    let v = direction.dot(q) / determinant;
    let distance = ac.dot(q) / determinant;
    (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 && distance > 0.0).then_some(distance)
}

/// The point of a triangle closest to `point` (Ericson, Real-Time Collision
/// Detection, 5.1.5).
fn closest(point: DVec3, [a, b, c]: &[DVec3; 3]) -> DVec3 {
    let (a, b, c) = (*a, *b, *c);
    let (ab, ac, ap) = (b - a, c - a, point - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = point - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = point - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let scale = 1.0 / (va + vb + vc);
    a + ab * (vb * scale) + ac * (vc * scale)
}
