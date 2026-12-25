//! Canonical units and axis conventions.
//!
//! Canonical frame: **millimetres**, **+Z up**, right-handed.
//!
//! Every importer converts into this frame and every exporter converts out of
//! it. Keeping the conversion in exactly one place is what stops the classic
//! "model is 25.4x too large" and "model lies on its side" bugs from spreading
//! into the geometry kernel.

use crate::math::DMat4;

/// Exactly 25.4 mm per inch, by definition of the international inch.
pub const MM_PER_INCH: f64 = 25.4;

/// A length unit as it appears in a file format or a user setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    Micron,
    Millimeter,
    Centimeter,
    Meter,
    Inch,
    Foot,
}

impl Unit {
    /// The canonical unit of the project.
    pub const fn canonical() -> Self {
        Self::Millimeter
    }

    /// How many millimetres one unit spans.
    pub const fn millimetres_per_unit(self) -> f64 {
        match self {
            Self::Micron => 0.001,
            Self::Millimeter => 1.0,
            Self::Centimeter => 10.0,
            Self::Meter => 1000.0,
            Self::Inch => MM_PER_INCH,
            Self::Foot => MM_PER_INCH * 12.0,
        }
    }

    /// Converts a value expressed in `self` into millimetres.
    pub fn to_mm(self, value: f64) -> f64 {
        value * self.millimetres_per_unit()
    }

    /// Converts a value in millimetres into `self`.
    pub fn from_mm(self, millimetres: f64) -> f64 {
        millimetres / self.millimetres_per_unit()
    }
}

impl Default for Unit {
    fn default() -> Self {
        Self::canonical()
    }
}

/// The up axis of a source or target coordinate frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UpAxis {
    /// `+Y` up, `-Z` forward (OBJ/PLY convention, most DCC tools).
    Y,
    /// `+Z` up, `+Y` forward (the project's canonical frame, STL/3MF convention).
    Z,
}

impl UpAxis {
    /// The canonical up axis.
    pub const fn canonical() -> Self {
        Self::Z
    }

    /// Whether this axis already matches the canonical frame.
    pub const fn is_canonical(self) -> bool {
        matches!(self, Self::Z)
    }

    /// Rotation that takes a mesh in this frame into the canonical frame.
    ///
    /// `Y`-up maps `+Y` to `+Z` and `-Z` (forward) to `+Y`, i.e. a proper
    /// rotation of +90 degrees about `X`, so triangle winding and volumes are
    /// preserved. `Z`-up is the identity.
    pub fn to_canonical(self) -> DMat4 {
        match self {
            Self::Y => DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2),
            Self::Z => DMat4::IDENTITY,
        }
    }

    /// Rotation taking a canonical mesh into this frame.
    pub fn from_canonical(self) -> DMat4 {
        match self {
            Self::Y => DMat4::from_rotation_x(-std::f64::consts::FRAC_PI_2),
            Self::Z => DMat4::IDENTITY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::DVec3;

    #[test]
    fn unit_conversions_are_exact_at_canonical_scale() {
        assert_eq!(Unit::Millimeter.to_mm(1.0), 1.0);
        assert_eq!(Unit::Inch.to_mm(1.0), 25.4);
        assert_eq!(Unit::Inch.from_mm(25.4), 1.0);
        assert_eq!(Unit::Centimeter.to_mm(2.0), 20.0);
        assert_eq!(Unit::Meter.to_mm(1.0), 1000.0);
        assert_eq!(Unit::Micron.to_mm(1000.0), 1.0);
    }

    #[test]
    fn unit_round_trip_is_lossless_enough_for_printing() {
        for unit in [Unit::Micron, Unit::Centimeter, Unit::Inch, Unit::Foot] {
            let mm = 123.456;
            assert!((unit.to_mm(unit.from_mm(mm)) - mm).abs() < 1e-9);
        }
    }

    #[test]
    fn y_up_maps_up_to_plus_z_and_forward_to_plus_y() {
        let to_canonical = UpAxis::Y.to_canonical();

        let up = to_canonical.transform_vector3(DVec3::Y);
        assert!((up - DVec3::Z).length() < 1e-12, "up mapped to {up:?}");

        // In a Y-up frame "forward" points along -Z.
        let forward = to_canonical.transform_vector3(-DVec3::Z);
        assert!(
            (forward - DVec3::Y).length() < 1e-12,
            "forward mapped to {forward:?}"
        );
    }

    #[test]
    fn axis_conversions_are_inverses() {
        for axis in [UpAxis::Y, UpAxis::Z] {
            let round_trip = axis.from_canonical() * axis.to_canonical();
            let probe = DVec3::new(1.0, -2.0, 3.0);
            assert!((round_trip.transform_vector3(probe) - probe).length() < 1e-12);
        }
    }
}
