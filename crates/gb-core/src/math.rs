//! Spatial math re-exports plus the axis-aligned bounding box.
//!
//! `glam`'s `f64` types are re-exported rather than wrapped: they are the
//! project's vocabulary, and a newtype layer around them would only add
//! conversion noise at every call site.

pub use glam::{DMat3, DMat4, DQuat, DVec2, DVec3, EulerRot};

/// Axis-aligned bounding box.
///
/// An empty box is represented by inverted bounds (`min > max`), which makes
/// [`Aabb::empty`] plus [`Aabb::expand`] a correct fold without a separate
/// "is initialised" flag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: DVec3,
    pub max: DVec3,
}

impl Aabb {
    /// A box containing nothing.
    pub fn empty() -> Self {
        Self {
            min: DVec3::splat(f64::INFINITY),
            max: DVec3::splat(f64::NEG_INFINITY),
        }
    }

    /// A degenerate box containing exactly `point`.
    pub fn from_point(point: DVec3) -> Self {
        Self {
            min: point,
            max: point,
        }
    }

    /// The tight box around all `points`.
    pub fn from_points(points: &[DVec3]) -> Self {
        let mut bounds = Self::empty();
        for &point in points {
            bounds.expand(point);
        }
        bounds
    }

    /// Grows the box so that it contains `point`.
    pub fn expand(&mut self, point: DVec3) {
        self.min = self.min.min(point);
        self.max = self.max.max(point);
    }

    /// The smallest box containing both inputs.
    pub fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// True when the box contains no volume at all, i.e. nothing was expanded
    /// into it.
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y || self.min.z > self.max.z
    }

    /// Midpoint. Meaningless for an empty box; callers check
    /// [`Aabb::is_empty`] first.
    pub fn center(&self) -> DVec3 {
        (self.min + self.max) * 0.5
    }

    /// Extent along each axis, or zero for an empty box.
    pub fn size(&self) -> DVec3 {
        if self.is_empty() {
            DVec3::ZERO
        } else {
            self.max - self.min
        }
    }

    /// Length of the space diagonal, useful for building sensible camera
    /// framing distances.
    pub fn diagonal(&self) -> f64 {
        self.size().length()
    }

    /// The eight corners in `min`/`max` bit order.
    pub fn corners(&self) -> [DVec3; 8] {
        let (lo, hi) = (self.min, self.max);
        [
            DVec3::new(lo.x, lo.y, lo.z),
            DVec3::new(hi.x, lo.y, lo.z),
            DVec3::new(lo.x, hi.y, lo.z),
            DVec3::new(hi.x, hi.y, lo.z),
            DVec3::new(lo.x, lo.y, hi.z),
            DVec3::new(hi.x, lo.y, hi.z),
            DVec3::new(lo.x, hi.y, hi.z),
            DVec3::new(hi.x, hi.y, hi.z),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_box_reports_empty_and_zero_size() {
        let bounds = Aabb::empty();
        assert!(bounds.is_empty());
        assert_eq!(bounds.size(), DVec3::ZERO);
    }

    #[test]
    fn expand_grows_to_contain_points() {
        let mut bounds = Aabb::empty();
        bounds.expand(DVec3::new(1.0, 2.0, 3.0));
        bounds.expand(DVec3::new(-1.0, 0.0, 6.0));

        assert!(!bounds.is_empty());
        assert_eq!(bounds.min, DVec3::new(-1.0, 0.0, 3.0));
        assert_eq!(bounds.max, DVec3::new(1.0, 2.0, 6.0));
        assert_eq!(bounds.size(), DVec3::new(2.0, 2.0, 3.0));
        assert_eq!(bounds.center(), DVec3::new(0.0, 1.0, 4.5));
    }

    #[test]
    fn union_of_empty_is_identity() {
        let unit = Aabb::from_point(DVec3::ZERO).union(Aabb::from_point(DVec3::ONE));
        assert_eq!(unit.union(Aabb::empty()), unit);
    }
}
