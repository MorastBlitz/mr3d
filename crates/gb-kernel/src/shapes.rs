//! Ready-made outlines for embossing, generated here.
//!
//! All are centred on the origin and one unit high; outer outlines run
//! counter-clockwise and holes clockwise.

use std::f64::consts::{PI, TAU};

use gb_core::DVec2;

/// One of the built-in outlines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Circle,
    Square,
    Rounded,
    Triangle,
    Star,
    Burst,
    Ring,
    Plus,
    Cross,
    Arrow,
    Chevron,
    Heart,
    Moon,
    Bolt,
}

fn polar(turn: f64, radius: f64) -> DVec2 {
    DVec2::new(turn.cos(), turn.sin()) * radius
}

fn circle(radius: f64) -> Vec<DVec2> {
    (0..64)
        .map(|step| polar(f64::from(step) / 64.0 * TAU, radius))
        .collect()
}

fn star(points: u32, inner: f64) -> Vec<DVec2> {
    (0..points * 2)
        .map(|step| {
            let radius = if step % 2 == 0 { 1.0 } else { inner };
            polar(
                PI / 2.0 + f64::from(step) / f64::from(points) * PI,
                radius,
            )
        })
        .collect()
}

fn corners(points: &[(f64, f64)]) -> Vec<DVec2> {
    points.iter().map(|&(x, y)| DVec2::new(x, y)).collect()
}

fn plus() -> Vec<DVec2> {
    let (a, b) = (0.18, 0.5);
    corners(&[
        (-a, -b),
        (a, -b),
        (a, -a),
        (b, -a),
        (b, a),
        (a, a),
        (a, b),
        (-a, b),
        (-a, a),
        (-b, a),
        (-b, -a),
        (-a, -a),
    ])
}

impl Shape {
    pub const ALL: [Shape; 14] = [
        Shape::Circle,
        Shape::Square,
        Shape::Rounded,
        Shape::Triangle,
        Shape::Star,
        Shape::Burst,
        Shape::Ring,
        Shape::Plus,
        Shape::Cross,
        Shape::Arrow,
        Shape::Chevron,
        Shape::Heart,
        Shape::Moon,
        Shape::Bolt,
    ];

    /// The outlines, centred and one unit high.
    pub fn contours(self) -> Vec<Vec<DVec2>> {
        let mut contours = match self {
            Self::Circle => vec![circle(0.5)],
            Self::Square => vec![corners(&[
                (-0.5, -0.5),
                (0.5, -0.5),
                (0.5, 0.5),
                (-0.5, 0.5),
            ])],
            Self::Rounded => {
                let points = (0..4).flat_map(|quarter| {
                    let turn = f64::from(quarter) * PI / 2.0;
                    let middle = polar(turn + PI / 4.0, 0.3 * 2.0_f64.sqrt());
                    (0..=8).map(move |step| {
                        middle + polar(turn + f64::from(step) / 8.0 * PI / 2.0, 0.2)
                    })
                });
                vec![points.collect()]
            }
            Self::Triangle => vec![corners(&[(-0.58, -0.5), (0.58, -0.5), (0.0, 0.5)])],
            Self::Star => vec![star(5, 0.42)],
            Self::Burst => vec![star(8, 0.55)],
            Self::Ring => {
                let mut hole = circle(0.3);
                hole.reverse();
                vec![circle(0.5), hole]
            }
            Self::Plus => vec![plus()],
            Self::Cross => {
                let turn = DVec2::from_angle(PI / 4.0);
                vec![plus().into_iter().map(|point| turn.rotate(point)).collect()]
            }
            Self::Arrow => vec![corners(&[
                (-0.7, -0.2),
                (0.1, -0.2),
                (0.1, -0.5),
                (0.7, 0.0),
                (0.1, 0.5),
                (0.1, 0.2),
                (-0.7, 0.2),
            ])],
            Self::Chevron => vec![corners(&[
                (-0.45, -0.5),
                (-0.05, -0.5),
                (0.45, 0.0),
                (-0.05, 0.5),
                (-0.45, 0.5),
                (0.05, 0.0),
            ])],
            Self::Heart => {
                let points = (0..64).map(|step| {
                    let t = f64::from(step) / 64.0 * TAU;
                    DVec2::new(
                        16.0 * t.sin().powi(3),
                        13.0 * t.cos()
                            - 5.0 * (2.0 * t).cos()
                            - 2.0 * (3.0 * t).cos()
                            - (4.0 * t).cos(),
                    )
                });
                // The curve runs clockwise; outlines run the other way.
                let mut points: Vec<DVec2> = points.collect();
                points.reverse();
                vec![points]
            }
            Self::Moon => {
                // The left of a circle, closed by a flatter arc.
                let outer = (0..=32).map(|step| {
                    polar(PI / 3.0 + f64::from(step) / 32.0 * PI * 4.0 / 3.0, 0.5)
                });
                let tip = polar(PI / 3.0, 0.5);
                let middle = DVec2::new(0.5, 0.0);
                let radius = tip.distance(middle);
                let start = (tip - middle).to_angle().rem_euclid(TAU);
                let end = TAU - start;
                let inner = (1..32).map(move |step| {
                    let turn = end + (start - end) * f64::from(step) / 32.0;
                    middle + polar(turn, radius)
                });
                vec![outer.chain(inner).collect()]
            }
            Self::Bolt => vec![corners(&[
                (0.05, -0.5),
                (0.0, -0.08),
                (-0.25, -0.08),
                (-0.02, 0.5),
                (0.28, 0.5),
                (0.08, 0.08),
                (0.3, 0.08),
            ])],
        };
        normalise(&mut contours);
        contours
    }
}

/// Centres the outlines on the origin and makes them one unit high.
pub fn normalise(contours: &mut [Vec<DVec2>]) {
    let (min, max) = contours
        .iter()
        .flatten()
        .fold((DVec2::MAX, DVec2::MIN), |(min, max), point| {
            (min.min(*point), max.max(*point))
        });
    let height = max.y - min.y;
    if height > 0.0 {
        for point in contours.iter_mut().flatten() {
            *point = (*point - (min + max) * 0.5) / height;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_can_be_extruded_and_is_one_unit_high() {
        for shape in Shape::ALL {
            let contours = shape.contours();
            let ys = contours.iter().flatten().map(|point| point.y);
            let height = ys.clone().fold(f64::MIN, f64::max) - ys.fold(f64::MAX, f64::min);
            assert!((height - 1.0).abs() < 1e-9, "{shape:?} {height}");
            let solid = gb_manifold::Solid::extrude(&contours, 0.0, 1.0).expect("extrudes");
            assert!(solid.volume() > 0.05, "{shape:?}");
        }
    }
}
