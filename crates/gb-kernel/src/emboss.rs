//! Raising or engraving a flat pattern on the surface of a body.
//!
//! The pattern is extruded as a flat slab, cut fine, and then every point is
//! carried onto the surface: straight down for the planar projection, toward
//! the body's axis or centre for the cylindrical and spherical ones.

use gb_core::{DVec2, DVec3, GbError, Mesh, Progress, Result};
use gb_manifold::Solid;

use crate::distance::Surface;

/// Steps of the staircase that stands in for a bevel; finer than a printer's
/// layers at the usual sizes.
const BEVEL_STEPS: u32 = 4;

/// How a flat pattern is brought onto a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Planar,
    /// Around the vertical axis through the middle of the body.
    Cylindrical,
    /// Around the middle of the body.
    Spherical,
}

/// Where and how a pattern is applied. Lengths are millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emboss {
    pub projection: Projection,
    /// Point on the surface that gets the middle of the pattern.
    pub anchor: DVec3,
    /// Outward normal there; only the planar projection uses it.
    pub normal: DVec3,
    /// Height of the pattern.
    pub size: f64,
    /// Turn of the pattern, in degrees, counter-clockwise seen from outside.
    pub angle: f64,
    /// How far it stands out or goes in.
    pub depth: f64,
    pub raised: bool,
    pub bevel: bool,
}

/// Carries flat pattern coordinates onto the body.
struct Carrier {
    surface: Surface,
    how: Emboss,
    centre: DVec3,
    /// Distance from which rays start; beyond everything.
    far: f64,
}

impl Carrier {
    fn new(body: &Mesh, how: Emboss) -> Self {
        let bounds = body.bounds();
        Self {
            surface: Surface::new(body),
            how,
            centre: bounds.center(),
            far: bounds.size().length() + how.anchor.distance(bounds.center()) + 1.0,
        }
    }

    /// The surface point for a pattern point, the direction outward, and
    /// whether there is any surface there.
    fn place(&self, at: DVec2) -> (DVec3, DVec3, bool) {
        let (sin, cos) = self.how.angle.to_radians().sin_cos();
        let at = DVec2::new(at.x * cos - at.y * sin, at.x * sin + at.y * cos) * self.how.size;
        let anchor = self.how.anchor;
        let away = anchor - self.centre;

        // `base` is the point on the ideal plane, cylinder or ball.
        let (base, out) = match self.how.projection {
            Projection::Planar => {
                let out = self.how.normal.normalize_or(DVec3::Z);
                let hint = if out.z.abs() > 0.99 {
                    DVec3::Y
                } else {
                    DVec3::Z
                };
                let up = (hint - out * hint.dot(out)).normalize();
                let right = up.cross(out);
                (anchor + right * at.x + up * at.y, out)
            }
            Projection::Cylindrical => {
                let radius = away.truncate().length().max(1e-3);
                let turn = away.y.atan2(away.x) + at.x / radius;
                let out = DVec3::new(turn.cos(), turn.sin(), 0.0);
                let axis = DVec3::new(self.centre.x, self.centre.y, anchor.z + at.y);
                (axis + out * radius, out)
            }
            Projection::Spherical => {
                let radius = away.length().max(1e-3);
                let latitude = (away.z / radius).clamp(-1.0, 1.0).asin();
                let turn = away.y.atan2(away.x) + at.x / (radius * latitude.cos().max(0.1));
                let latitude = (latitude + at.y / radius).clamp(-1.55, 1.55);
                let out = DVec3::new(
                    latitude.cos() * turn.cos(),
                    latitude.cos() * turn.sin(),
                    latitude.sin(),
                );
                (self.centre + out * radius, out)
            }
        };

        let origin = base + out * self.far;
        match self.surface.raycast(origin, -out) {
            Some((distance, _)) => (origin - out * distance, out, true),
            None => (base, out, false),
        }
    }
}

/// Where a ray first meets the body, and the outward normal there.
pub fn raycast(body: &Mesh, origin: DVec3, direction: DVec3) -> Option<(DVec3, DVec3)> {
    let direction = direction.normalize_or_zero();
    Surface::new(body)
        .raycast(origin, direction)
        .map(|(distance, normal)| (origin + direction * distance, normal))
}

/// Length edges are cut down to, so a slab can bend with the surface.
fn detail(size: f64) -> f64 {
    (size / 12.0).clamp(0.2, 2.0)
}

/// The pattern's outlines as they would lie on the body, for a preview.
pub fn emboss_outline(body: &Mesh, contours: &[Vec<DVec2>], how: &Emboss) -> Vec<Vec<DVec3>> {
    let carrier = Carrier::new(body, *how);
    let step = detail(how.size) / how.size.max(1e-6);
    contours
        .iter()
        .map(|contour| {
            let mut points = Vec::new();
            for (from, to) in contour.iter().zip(contour.iter().cycle().skip(1)) {
                let pieces = (from.distance(*to) / step).ceil().max(1.0) as usize;
                for piece in 0..pieces {
                    let at = from.lerp(*to, piece as f64 / pieces as f64);
                    points.push(carrier.place(at).0);
                }
            }
            points
        })
        .collect()
}

/// Raises the pattern on the body, or cuts it into it.
pub fn emboss(
    body: &Mesh,
    contours: &[Vec<DVec2>],
    how: &Emboss,
    progress: &Progress,
) -> Result<Mesh> {
    body.require_watertight()?;
    if how.size <= 0.0 || how.depth <= 0.0 {
        return Err(GbError::OperationFailed(
            "size and depth must be positive".to_owned(),
        ));
    }
    let carrier = Carrier::new(body, *how);
    let mut result = Solid::from_mesh(body)?;
    // The slab reaches into the body so that the two really join.
    let sink = (how.depth * 0.5).max(0.5);
    // In pattern units, one unit high.
    let scaled: Vec<Vec<DVec2>> = contours
        .iter()
        .map(|contour| contour.iter().map(|point| *point * how.size).collect())
        .collect();
    let bevel = if how.bevel {
        how.depth.min(how.size * 0.04)
    } else {
        0.0
    };
    let steps = if bevel > 0.0 { BEVEL_STEPS } else { 0 };

    // Layer 0 has the full outline; each further one is drawn in a little more
    // and reaches a little further.
    for step in 0..=steps {
        progress.check()?;
        let share = if steps == 0 {
            1.0
        } else {
            f64::from(step) / f64::from(steps)
        };
        let inset = if steps == 0 { 0.0 } else { bevel * share };
        let reach = how.depth - bevel + if steps == 0 { 0.0 } else { bevel * share };
        // Heights relative to the surface, outward positive.
        let (low, high) = if how.raised {
            (-sink, reach)
        } else {
            (-reach, sink)
        };
        let slab = Solid::extrude(&scaled, inset, high - low)?;
        if slab.triangle_count() == 0 {
            continue;
        }
        let flat = slab.refine_to_length(detail(how.size))?.to_mesh()?;
        let mut positions = Vec::with_capacity(flat.vertex_count());
        for point in flat.positions() {
            let (surface, out, found) = carrier.place(point.truncate() / how.size);
            if !found {
                return Err(GbError::OperationFailed(
                    "the pattern reaches past the body".to_owned(),
                ));
            }
            positions.push(surface + out * (low + point.z));
        }
        let bent = Solid::from_mesh(&Mesh::new(positions, flat.triangles().to_vec())?)?;
        result = if how.raised {
            Solid::union(&result, &bent)?
        } else {
            Solid::difference(&result, &bent)?
        };
    }
    result.to_mesh()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::{cube, cylinder, sphere};
    use crate::shapes::Shape;

    fn settings(projection: Projection, anchor: DVec3, normal: DVec3) -> Emboss {
        Emboss {
            projection,
            anchor,
            normal,
            size: 6.0,
            angle: 0.0,
            depth: 1.0,
            raised: true,
            bevel: false,
        }
    }

    fn gained(body: &Mesh, shape: Shape, how: &Emboss) -> f64 {
        let result =
            emboss(body, &shape.contours(), how, &Progress::silent()).expect("emboss works");
        assert!(result.is_watertight(), "{:?}", result.topology_report());
        result.signed_volume() - body.signed_volume()
    }

    fn near(found: f64, wanted: f64, tolerance: f64) {
        assert!((found - wanted).abs() <= tolerance, "{found} != {wanted}");
    }

    fn front() -> (Mesh, Emboss) {
        let body = cube(DVec3::splat(20.0));
        let how = settings(Projection::Planar, DVec3::new(0.0, -10.0, 0.0), -DVec3::Y);
        (body, how)
    }

    #[test]
    fn a_square_is_raised_or_engraved_on_a_flat_face() {
        let (body, mut how) = front();
        near(gained(&body, Shape::Square, &how), 36.0, 1e-3);
        how.raised = false;
        near(gained(&body, Shape::Square, &how), -36.0, 1e-3);
    }

    #[test]
    fn a_bevel_takes_a_little_off_the_edges() {
        let (body, mut how) = front();
        how.bevel = true;
        let volume = gained(&body, Shape::Square, &how);
        assert!(volume < 36.0 - 0.3 && volume > 30.0, "{volume}");
        how.raised = false;
        let removed = gained(&body, Shape::Square, &how);
        assert!(removed > -36.0 + 0.3 && removed < -30.0, "{removed}");
    }

    #[test]
    fn holes_in_a_pattern_stay_holes() {
        let (body, how) = front();
        // Outer radius 3, inner radius 1.8.
        near(
            gained(&body, Shape::Ring, &how),
            std::f64::consts::PI * (9.0 - 3.24),
            0.3,
        );
    }

    #[test]
    fn the_cylindrical_projection_wraps_around_a_cylinder() {
        let body = cylinder(10.0, 30.0, 256);
        let how = settings(
            Projection::Cylindrical,
            DVec3::new(0.0, -10.0, 0.0),
            -DVec3::Y,
        );
        // A shell segment: a little more than the flat area times the height.
        near(gained(&body, Shape::Square, &how), 36.0 * 1.05, 0.6);
    }

    #[test]
    fn the_spherical_projection_follows_a_ball() {
        let body = sphere(15.0, 128, 64);
        let how = settings(
            Projection::Spherical,
            DVec3::new(0.0, -15.0, 0.0),
            -DVec3::Y,
        );
        near(gained(&body, Shape::Square, &how), 36.0 * 1.07, 2.0);
    }

    #[test]
    fn the_preview_lies_on_the_surface() {
        let (body, how) = front();
        let lines = emboss_outline(&body, &Shape::Square.contours(), &how);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].iter().all(|point| (point.y + 10.0).abs() < 1e-6));
        let width = lines[0].iter().map(|p| p.x).fold(f64::MIN, f64::max);
        near(width, 3.0, 1e-9);
    }

    #[test]
    fn a_pattern_hanging_over_an_edge_is_refused() {
        let (body, mut how) = front();
        how.anchor = DVec3::new(9.0, -10.0, 0.0);
        let found = emboss(&body, &Shape::Square.contours(), &how, &Progress::silent());
        assert!(found.is_err());
    }

    #[test]
    fn a_ray_reports_point_and_outward_normal() {
        let body = cube(DVec3::splat(20.0));
        let (point, normal) = raycast(&body, DVec3::new(1.0, -50.0, 2.0), DVec3::Y).expect("hit");
        assert!((point - DVec3::new(1.0, -10.0, 2.0)).length() < 1e-9);
        assert!((normal + DVec3::Y).length() < 1e-9);
    }
}
