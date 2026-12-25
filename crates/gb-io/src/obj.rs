//! Wavefront OBJ reading.
//!
//! OBJ carries no units and no declared up axis, so both are assumptions rather
//! than facts. The project treats incoming OBJ as millimetres with `+Y` up,
//! because that is what DCC tools write by default; callers that know better can
//! override [`ImportOptions`]. Turning the wrong one silently turns a model on
//! its side, so the choice is explicit and documented instead of hidden.
//!
//! Only geometry is imported: `v` and `f`. Normals are recomputed from winding,
//! texture coordinates and materials have no meaning for solid modelling here.

use std::collections::HashMap;

use gb_core::{DMat4, DVec3, GbError, Mesh, Result, UpAxis};

/// One object group from the file.
#[derive(Debug)]
pub struct ObjObject {
    pub name: String,
    pub mesh: Mesh,
}

/// Options for OBJ import.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Up axis of the file. Defaults to `Y`, the DCC convention.
    pub up_axis: UpAxis,
    /// Scale applied to coordinates, for files written in metres or inches.
    pub scale_to_mm: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            up_axis: UpAxis::Y,
            scale_to_mm: 1.0,
        }
    }
}

/// Parses an OBJ file into one mesh per `o`/`g` group.
///
/// A file without any group statement yields a single object named after the
/// file, which is what users expect when they drop a mesh in.
pub fn read(bytes: &[u8], options: Options) -> Result<Vec<ObjObject>> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| GbError::Format("OBJ file is not valid UTF-8".to_owned()))?;

    let rotation = options.up_axis.to_canonical();
    let mut positions: Vec<DVec3> = Vec::new();
    // Group name to the triangles that reference it.
    let mut groups: Vec<(String, Vec<[usize; 3]>)> = vec![("Objekt".to_owned(), Vec::new())];

    for (line_number, raw_line) in text.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }

        let mut parts = line.split_whitespace();
        let Some(keyword) = parts.next() else {
            continue;
        };

        match keyword {
            "v" => {
                let mut coordinate = [0.0_f64; 3];
                for slot in coordinate.iter_mut() {
                    let token = parts.next().ok_or_else(|| {
                        GbError::Format(format!(
                            "line {}: vertex has fewer than three coordinates",
                            line_number + 1
                        ))
                    })?;
                    *slot = parse_number(token, line_number)?;
                }
                let point = DVec3::from_array(coordinate) * options.scale_to_mm;
                positions.push(point);
            }
            "o" | "g" => {
                let name = parts.next().unwrap_or("Objekt").to_owned();
                groups.push((name, Vec::new()));
            }
            "f" => {
                let mut corners: Vec<usize> = Vec::with_capacity(4);
                for token in parts {
                    corners.push(parse_vertex_reference(token, positions.len(), line_number)?);
                }
                if corners.len() < 3 {
                    return Err(GbError::Format(format!(
                        "line {}: face has fewer than three corners",
                        line_number + 1
                    )));
                }

                // Fan triangulation: valid for the convex polygons OBJ files
                // contain, and it preserves the original winding.
                for index in 1..corners.len() - 1 {
                    let triangle = [corners[0], corners[index], corners[index + 1]];
                    groups
                        .last_mut()
                        .expect("there is always a current group")
                        .1
                        .push(triangle);
                }
            }
            // Normals, texture coordinates, materials and smoothing have no
            // meaning for the solid modelling pipeline; they are ignored.
            _ => {}
        }
    }

    if positions.is_empty() {
        return Err(GbError::Format("OBJ file contains no vertices".to_owned()));
    }

    let mut objects = Vec::with_capacity(groups.len());
    for (name, triangles) in groups {
        if triangles.is_empty() {
            continue;
        }
        objects.push(ObjObject {
            name,
            mesh: build_mesh(&positions, &triangles, rotation)?,
        });
    }

    if objects.is_empty() {
        return Err(GbError::Format("OBJ file contains no faces".to_owned()));
    }

    Ok(objects)
}

fn parse_number(token: &str, line_number: usize) -> Result<f64> {
    token.parse::<f64>().map_err(|_| {
        GbError::Format(format!(
            "line {}: '{token}' is not a number",
            line_number + 1
        ))
    })
}

/// Resolves `v`, `v/vt`, `v//vn` and `v/vt/vn`, including negative indices.
fn parse_vertex_reference(token: &str, vertex_count: usize, line_number: usize) -> Result<usize> {
    let first = token.split('/').next().unwrap_or("");
    let index: i64 = first.parse().map_err(|_| {
        GbError::Format(format!(
            "line {}: '{token}' is not a face reference",
            line_number + 1
        ))
    })?;

    // OBJ indices are one-based; negative counts backwards from the end.
    let resolved: i64 = if index > 0 {
        index - 1
    } else if index < 0 {
        vertex_count as i64 + index
    } else {
        return Err(GbError::Format(format!(
            "line {}: face references vertex 0, indices start at 1",
            line_number + 1
        )));
    };

    if resolved < 0 || resolved >= vertex_count as i64 {
        return Err(GbError::Format(format!(
            "line {}: face references vertex {} but the file has {}",
            line_number + 1,
            resolved + 1,
            vertex_count
        )));
    }

    Ok(resolved as usize)
}

/// Compacts the shared vertex array down to the vertices this group uses.
///
/// Without compaction every object would carry the whole file's vertex list,
/// which for a scene exported as many groups is a large and pointless copy.
fn build_mesh(positions: &[DVec3], triangles: &[[usize; 3]], rotation: DMat4) -> Result<Mesh> {
    let mut remap: HashMap<usize, u32> = HashMap::new();
    let mut used_positions = Vec::new();
    let mut indices = Vec::with_capacity(triangles.len());

    for triangle in triangles {
        let mut corners = [0_u32; 3];
        for (slot, vertex) in triangle.iter().enumerate() {
            let index = *remap.entry(*vertex).or_insert_with(|| {
                used_positions.push(rotation.transform_point3(positions[*vertex]));
                (used_positions.len() - 1) as u32
            });
            corners[slot] = index;
        }
        indices.push(corners);
    }

    Mesh::new(used_positions, indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit cube written as six quads, Z-up, so the expectations are simple.
    const CUBE: &str = r#"
# a unit cube
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
v 0 0 1
v 1 0 1
v 1 1 1
v 0 1 1
f 1 4 3 2
f 5 6 7 8
f 1 2 6 5
f 4 8 7 3
f 1 5 8 4
f 2 3 7 6
"#;

    fn read_z_up_result(text: &str) -> Result<Vec<ObjObject>> {
        read(
            text.as_bytes(),
            Options {
                up_axis: UpAxis::Z,
                scale_to_mm: 1.0,
            },
        )
    }

    fn read_z_up(text: &str) -> Vec<ObjObject> {
        read_z_up_result(text).expect("cube parses")
    }

    #[test]
    fn quads_are_triangulated_into_a_solid() {
        let objects = read_z_up(CUBE);
        assert_eq!(objects.len(), 1);
        let mesh = &objects[0].mesh;

        assert_eq!(
            mesh.triangle_count(),
            12,
            "six quads become twelve triangles"
        );
        assert_eq!(mesh.vertex_count(), 8, "unused vertices are dropped");
        assert!(mesh.is_watertight());
        assert!((mesh.signed_volume() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn groups_become_separate_objects() {
        let text = "v 0 0 0\nv 1 0 0\nv 0 1 0\n\
                    v 5 0 0\nv 6 0 0\nv 5 1 0\n\
                    o eins\nf 1 2 3\n\
                    o zwei\nf 4 5 6\n";
        let objects = read_z_up(text);

        assert_eq!(objects.len(), 2);
        assert_eq!(objects[0].name, "eins");
        assert_eq!(objects[1].name, "zwei");
        // Each group only carries the vertices it uses.
        assert_eq!(objects[0].mesh.vertex_count(), 3);
        assert_eq!(objects[1].mesh.vertex_count(), 3);
    }

    #[test]
    fn negative_indices_count_backwards() {
        let text = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf -3 -2 -1\n";
        let objects = read_z_up(text);
        assert_eq!(objects[0].mesh.triangle_count(), 1);
        assert!((objects[0].mesh.bounds().max.x - 1.0).abs() < 1e-12);
    }

    #[test]
    fn references_with_texture_and_normal_slots_are_accepted() {
        let text = "v 0 0 0\nv 1 0 0\nv 0 1 0\n\
                    vt 0 0\nvn 0 0 1\nf 1/1/1 2/1/1 3/1/1\n";
        let objects = read_z_up(text);
        assert_eq!(objects[0].mesh.triangle_count(), 1);
    }

    #[test]
    fn scale_option_converts_metres_to_millimetres() {
        let objects = read(
            CUBE.as_bytes(),
            Options {
                up_axis: UpAxis::Z,
                scale_to_mm: 1000.0,
            },
        )
        .expect("cube parses");

        assert!((objects[0].mesh.signed_volume() - 1e9).abs() < 1.0);
    }

    #[test]
    fn y_up_input_is_rotated_into_the_canonical_frame() {
        // Default options treat the file as Y-up.
        let objects = read(CUBE.as_bytes(), Options::default()).expect("cube parses");
        let bounds = objects[0].mesh.bounds();
        // Volume is preserved by a proper rotation.
        assert!((objects[0].mesh.signed_volume() - 1.0).abs() < 1e-12);
        assert!(bounds.size().length() > 1.0);
    }

    #[test]
    fn missing_geometry_is_reported() {
        let error = read(b"# only a comment\n", Options::default())
            .expect_err("a file without vertices must be refused");
        assert!(matches!(error, GbError::Format(_)));
    }

    #[test]
    fn an_out_of_range_face_is_reported_with_its_line() {
        let text = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 9\n";
        let error = read_z_up_result(text).expect_err("bad reference must be refused");
        let message = error.to_string();
        assert!(message.contains("line 4"), "{message}");
    }

    #[test]
    fn vertex_zero_is_refused() {
        let text = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n";
        assert!(read_z_up_result(text).is_err());
    }
}
