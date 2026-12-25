//! STL reading and writing.
//!
//! STL stores a bare triangle soup: each of the three corners of each triangle
//! is written in full, with no reference to any shared vertex. Reading therefore
//! has to weld, otherwise every edge of the imported mesh is used exactly once,
//! the surface is open everywhere, and no boolean can run on it.
//!
//! The format carries no unit and no axis convention of its own. The de-facto
//! convention is millimetres with `+Z` up, which is the project's canonical
//! frame, so [`ImportOptions::default`] converts nothing. Files from DCC tools
//! that are `Y`-up can opt in explicitly instead of lying about their size.

use gb_core::{DVec3, GbError, Mesh, Result, UpAxis};

use crate::weld;

/// Bytes per binary STL triangle record: 12 floats plus a `u16` attribute.
const BINARY_TRIANGLE_SIZE: usize = 50;
/// Binary STL header length, including the triangle count.
const BINARY_HEADER_SIZE: usize = 84;
/// Default welding distance in millimetres.
///
/// Well-formed STL files repeat coordinates bit for bit, so the default only
/// has to absorb decimal rounding from ASCII writers, not real geometric error.
pub const DEFAULT_WELD_TOLERANCE: f64 = 1e-6;

/// How to interpret an STL file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImportOptions {
    /// Distance below which two corners are considered the same vertex.
    pub weld_tolerance: f64,
    /// Up axis of the source data.
    pub up_axis: UpAxis,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            weld_tolerance: DEFAULT_WELD_TOLERANCE,
            up_axis: UpAxis::canonical(),
        }
    }
}

/// Parses STL bytes, detecting binary versus ASCII automatically.
pub fn read(bytes: &[u8]) -> Result<Mesh> {
    read_with_options(bytes, ImportOptions::default())
}

/// Parses STL bytes with explicit options.
pub fn read_with_options(bytes: &[u8], options: ImportOptions) -> Result<Mesh> {
    if bytes.is_empty() {
        return Err(GbError::Format("the file is empty".to_owned()));
    }

    let triangles = if is_binary(bytes) {
        parse_binary(bytes)?
    } else {
        parse_ascii(bytes)?
    };

    if triangles.is_empty() {
        return Err(GbError::Format("the file contains no triangles".to_owned()));
    }

    let welded = weld(&triangles, options.weld_tolerance)?;

    if options.up_axis.is_canonical() {
        Ok(welded)
    } else {
        let rotation = options.up_axis.to_canonical();
        let positions: Vec<DVec3> = welded
            .positions()
            .iter()
            .map(|position| rotation.transform_point3(*position))
            .collect();
        Mesh::new(positions, welded.triangles().to_vec())
    }
}

/// Serialises a mesh as binary STL.
///
/// Face normals are recomputed from the winding rather than stored, so the file
/// is correct even for a mesh that was built procedurally.
pub fn write_binary(mesh: &Mesh) -> Vec<u8> {
    let triangle_count = mesh.triangle_count();
    let mut out = Vec::with_capacity(BINARY_HEADER_SIZE + triangle_count * BINARY_TRIANGLE_SIZE);

    // Header: a short, human readable name followed by zero padding.
    let mut header = [0u8; 80];
    let name = b"Solid Builder";
    header[..name.len()].copy_from_slice(name);
    out.extend_from_slice(&header);

    out.extend_from_slice(&(triangle_count as u32).to_le_bytes());

    for index in 0..triangle_count {
        let normal = mesh.triangle_normal(index).unwrap_or(DVec3::ZERO);
        push_vec3(&mut out, normal);
        for corner in mesh.triangle_vertices(index) {
            push_vec3(&mut out, corner);
        }
        // Attribute byte count; no reader in the wild agrees on its meaning.
        out.extend_from_slice(&0u16.to_le_bytes());
    }

    out
}

fn push_vec3(out: &mut Vec<u8>, value: DVec3) {
    out.extend_from_slice(&(value.x as f32).to_le_bytes());
    out.extend_from_slice(&(value.y as f32).to_le_bytes());
    out.extend_from_slice(&(value.z as f32).to_le_bytes());
}

/// True when the bytes have the exact shape of a binary STL.
///
/// Some binary writers put the word `solid` in the header, so the length check
/// is the reliable discriminator and the textual prefix is not.
fn is_binary(bytes: &[u8]) -> bool {
    if bytes.len() < BINARY_HEADER_SIZE {
        return false;
    }
    let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    BINARY_HEADER_SIZE + count * BINARY_TRIANGLE_SIZE == bytes.len()
}

fn parse_binary(bytes: &[u8]) -> Result<Vec<[DVec3; 3]>> {
    let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    let mut triangles = Vec::with_capacity(count);

    for index in 0..count {
        let base = BINARY_HEADER_SIZE + index * BINARY_TRIANGLE_SIZE;
        // Skip the stored normal: it is frequently wrong and always redundant.
        let mut corners = [DVec3::ZERO; 3];
        for (corner, slot) in corners.iter_mut().enumerate() {
            let offset = base + 12 + corner * 12;
            *slot = DVec3::new(
                read_f32(bytes, offset) as f64,
                read_f32(bytes, offset + 4) as f64,
                read_f32(bytes, offset + 8) as f64,
            );
        }
        for corner in corners {
            if !corner.is_finite() {
                return Err(GbError::Format(format!(
                    "triangle {index} has a non-finite coordinate"
                )));
            }
        }
        triangles.push(corners);
    }

    Ok(triangles)
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    // The caller only reaches offsets inside the file, which `is_binary`
    // guaranteed by length.
    f32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn parse_ascii(bytes: &[u8]) -> Result<Vec<[DVec3; 3]>> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| GbError::Format("ASCII STL is not valid UTF-8".to_owned()))?;

    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut triangles = Vec::new();
    let mut pending: Vec<DVec3> = Vec::with_capacity(3);

    let mut index = 0;
    while index < tokens.len() {
        if !tokens[index].eq_ignore_ascii_case("vertex") {
            index += 1;
            continue;
        }

        let mut coordinate = [0.0_f64; 3];
        for (axis, slot) in coordinate.iter_mut().enumerate() {
            let token = tokens.get(index + 1 + axis).ok_or_else(|| {
                GbError::Format("ASCII STL ends in the middle of a vertex".to_owned())
            })?;
            *slot = token.parse::<f64>().map_err(|_| {
                GbError::Format(format!("'{token}' is not a coordinate in an ASCII STL"))
            })?;
        }

        let corner = DVec3::from_array(coordinate);
        if !corner.is_finite() {
            return Err(GbError::Format(
                "ASCII STL contains a non-finite coordinate".to_owned(),
            ));
        }

        pending.push(corner);
        index += 4;

        if pending.len() == 3 {
            triangles.push([pending[0], pending[1], pending[2]]);
            pending.clear();
        }
    }

    if !pending.is_empty() {
        return Err(GbError::Format(
            "ASCII STL ends with an incomplete triangle".to_owned(),
        ));
    }

    Ok(triangles)
}

/// Merges coincident corners and drops triangles that collapse doing so.
///
/// The implementation lives in [`crate::weld`] because PLY needs exactly the same
/// behaviour; this wrapper only adapts the soup-shaped STL data to it.
fn weld(triangles: &[[DVec3; 3]], tolerance: f64) -> Result<Mesh> {
    Ok(weld::weld_soup(triangles, tolerance))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_core::TopologyReport;

    const ASCII_CUBE: &str = r#"solid cube
  facet normal 0 0 -1
    outer loop
      vertex 0 0 0
      vertex 0 10 0
      vertex 10 10 0
    endloop
  endfacet
  facet normal 0 0 -1
    outer loop
      vertex 0 0 0
      vertex 10 10 0
      vertex 10 0 0
    endloop
  endfacet
  facet normal 0 0 1
    outer loop
      vertex 0 0 10
      vertex 10 0 10
      vertex 10 10 10
    endloop
  endfacet
  facet normal 0 0 1
    outer loop
      vertex 0 0 10
      vertex 10 10 10
      vertex 0 10 10
    endloop
  endfacet
  facet normal 0 -1 0
    outer loop
      vertex 0 0 0
      vertex 10 0 0
      vertex 10 0 10
    endloop
  endfacet
  facet normal 0 -1 0
    outer loop
      vertex 0 0 0
      vertex 10 0 10
      vertex 0 0 10
    endloop
  endfacet
  facet normal 0 1 0
    outer loop
      vertex 0 10 0
      vertex 0 10 10
      vertex 10 10 10
    endloop
  endfacet
  facet normal 0 1 0
    outer loop
      vertex 0 10 0
      vertex 10 10 10
      vertex 10 10 0
    endloop
  endfacet
  facet normal -1 0 0
    outer loop
      vertex 0 0 0
      vertex 0 0 10
      vertex 0 10 10
    endloop
  endfacet
  facet normal -1 0 0
    outer loop
      vertex 0 0 0
      vertex 0 10 10
      vertex 0 10 0
    endloop
  endfacet
  facet normal 1 0 0
    outer loop
      vertex 10 0 0
      vertex 10 10 0
      vertex 10 10 10
    endloop
  endfacet
  facet normal 1 0 0
    outer loop
      vertex 10 0 0
      vertex 10 10 10
      vertex 10 0 10
    endloop
  endfacet
endsolid cube
"#;

    fn assert_welded_cube(mesh: &Mesh, what: &str) {
        let report: TopologyReport = mesh.topology_report();
        assert!(report.is_watertight(), "{what}: {report:?}");
        assert_eq!(mesh.triangle_count(), 12, "{what}");
        assert_eq!(mesh.vertex_count(), 8, "{what}: corners must be welded");
        assert!((mesh.signed_volume() - 1000.0).abs() < 1e-6, "{what}");
    }

    #[test]
    fn ascii_cube_is_welded_into_a_solid() {
        let mesh = read(ASCII_CUBE.as_bytes()).expect("ASCII cube parses");
        assert_welded_cube(&mesh, "ascii cube");
    }

    #[test]
    fn unwelded_input_would_be_open() {
        // Guards the reason welding exists: the same triangle soup without
        // merging vertices reports every edge as open.
        let soup = Mesh::new(
            vec![
                DVec3::ZERO,
                DVec3::Y * 10.0,
                DVec3::new(10.0, 10.0, 0.0),
                DVec3::ZERO,
                DVec3::new(10.0, 10.0, 0.0),
                DVec3::new(10.0, 0.0, 0.0),
            ],
            vec![[0, 1, 2], [3, 4, 5]],
        )
        .expect("valid soup");
        assert_eq!(soup.topology_report().open_edges, 6);
    }

    #[test]
    fn binary_round_trip_preserves_the_solid() {
        let original = reference_cube();
        let bytes = write_binary(&original);
        assert_eq!(bytes.len(), BINARY_HEADER_SIZE + 12 * BINARY_TRIANGLE_SIZE);
        assert!(is_binary(&bytes));

        let reloaded = read(&bytes).expect("binary cube parses");
        assert_welded_cube(&reloaded, "binary round trip");
    }

    #[test]
    fn binary_detection_rejects_ascii_starting_with_the_word_solid() {
        assert!(!is_binary(ASCII_CUBE.as_bytes()));
    }

    #[test]
    fn empty_input_is_reported() {
        let error = read(b"").expect_err("empty file must be refused");
        assert!(matches!(error, GbError::Format(_)));
    }

    #[test]
    fn truncated_ascii_is_reported() {
        let truncated = "solid x\nfacet normal 0 0 1\nouter loop\nvertex 1 2 3\nvertex 4 5 6\n";
        let error = read(truncated.as_bytes()).expect_err("incomplete triangle must be refused");
        assert!(matches!(error, GbError::Format(_)));
    }

    #[test]
    fn non_numeric_coordinate_is_reported() {
        let bad = "solid x\nvertex 1 2 oops\nvertex 4 5 6\nvertex 7 8 9\nendsolid";
        let error = read(bad.as_bytes()).expect_err("garbage coordinate must be refused");
        assert!(matches!(error, GbError::Format(_)));
    }

    #[test]
    fn corners_on_opposite_sides_of_a_cell_boundary_still_weld() {
        // `cell` is twice the tolerance, so x = 0.0099 and x = 0.0101 land in
        // different quantization cells while being 0.0002 apart. The y offset
        // keeps these corners far from every other point, so only the intended
        // pair can merge.
        let tolerance = 0.01;
        let shared_other = DVec3::new(0.0, 200.0, 0.0);
        let third = DVec3::new(50.0, 150.0, 0.0);
        let triangles = vec![
            [DVec3::new(0.0099, 100.0, 0.0), shared_other, third],
            [DVec3::new(0.0101, 100.0, 0.0), shared_other, third],
        ];

        let mesh = weld(&triangles, tolerance).expect("weld succeeds");

        assert_eq!(
            mesh.vertex_count(),
            3,
            "the two near-coincident corners should have merged"
        );
        assert_eq!(mesh.triangle_count(), 2);
    }

    #[test]
    fn y_up_import_is_rotated_into_the_canonical_frame() {
        // The ASCII cube spans 0..10 in x, y and z, so a rotation by the axis
        // conversion keeps its volume but moves its bounds.
        let options = ImportOptions {
            up_axis: UpAxis::Y,
            ..ImportOptions::default()
        };
        let mesh = read_with_options(ASCII_CUBE.as_bytes(), options).expect("parses");
        assert!(mesh.is_watertight());
        assert!((mesh.signed_volume() - 1000.0).abs() < 1e-6);
    }

    /// A 10 mm cube built in memory, used for the round-trip test.
    fn reference_cube() -> Mesh {
        read(ASCII_CUBE.as_bytes()).expect("reference cube parses")
    }
}
