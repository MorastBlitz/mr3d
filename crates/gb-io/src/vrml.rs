//! VRML 2.0 (`.wrl`) reading.
//!
//! VRML is the one format on Microsoft's 3D Builder import list that the rest of
//! this crate did not cover: its complete list is `.3mf`, `.obj`, `.ply`, `.stl`
//! and `.wrl`.
//!
//! Only geometry a solid modeller can use is read: an `IndexedFaceSet` with an
//! inline `Coordinate.point` list and a `coordIndex` list, which is how virtually
//! every exported `.wrl` carries its triangles. Materials, textures, normals,
//! lights, `DEF`/`USE` reuse and the procedural nodes (`Box`, `Sphere`, `Cone`,
//! `IndexedTriangleSet`) are ignored, so a file built only from those yields no
//! geometry instead of a wrong shape.
//!
//! VRML declares no unit. The convention is metres, so the default scale
//! converts to the canonical millimetres.

use gb_core::{DMat4, DVec3, GbError, Mesh, Result, UpAxis};

use crate::weld;

/// One object produced by the reader.
#[derive(Debug)]
pub struct VrmlObject {
    pub name: String,
    pub mesh: Mesh,
}

/// How the file's numbers are interpreted.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Factor from file units to millimetres.
    pub scale_to_mm: f64,
    /// The file's up axis; VRML is defined as Y-up.
    pub up_axis: UpAxis,
    /// Distance below which corners of different faces count as one vertex.
    pub weld_tolerance: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scale_to_mm: 1000.0,
            up_axis: UpAxis::Y,
            weld_tolerance: weld::DEFAULT_TOLERANCE,
        }
    }
}

/// Parses every indexed face set in the file into its own object.
pub fn read(bytes: &[u8], options: Options) -> Result<Vec<VrmlObject>> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| GbError::Format("VRML file is not valid UTF-8".to_owned()))?;

    // The header is the only reliable marker: an `.obj` or ASCII STL is also
    // plain text, so refusing anything else keeps a mis-detected file from
    // producing an empty body.
    if !text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .is_some_and(|line| line.starts_with("#VRML"))
    {
        return Err(GbError::Format(
            "not a VRML file: the #VRML header is missing".to_owned(),
        ));
    }

    let body = strip_comments(text);
    let rotation = options.up_axis.to_canonical();

    let mut objects: Vec<VrmlObject> = Vec::new();
    let mut pending: Option<Vec<DVec3>> = None;
    let mut cursor = 0;

    while let Some(block) = next_block(&body, cursor) {
        cursor = block.end;
        match block.kind {
            BlockKind::Points => {
                pending = Some(parse_points(
                    &body[block.start..block.end],
                    options.scale_to_mm,
                )?);
            }
            BlockKind::Indices => {
                // An index list without a preceding point list belongs to a
                // face set that reuses a `DEF`ed coord; it cannot be resolved
                // without a full scene graph, so it is skipped.
                let Some(points) = pending.take() else {
                    continue;
                };
                let triangles = parse_indices(&body[block.start..block.end], points.len())?;
                if triangles.is_empty() {
                    continue;
                }
                objects.push(VrmlObject {
                    name: String::new(),
                    mesh: build_mesh(&points, &triangles, rotation, options.weld_tolerance),
                });
            }
        }
    }

    if objects.is_empty() {
        return Err(GbError::Format(
            "VRML file contains no indexed face set geometry".to_owned(),
        ));
    }

    let count = objects.len();
    for (index, object) in objects.iter_mut().enumerate() {
        object.name = if count == 1 {
            "Objekt".to_owned()
        } else {
            format!("Objekt {}", index + 1)
        };
    }

    Ok(objects)
}

/// A `point [ ... ]` or `coordIndex [ ... ]` list, located in the source.
struct Block {
    kind: BlockKind,
    /// Byte offset of the first character inside the brackets.
    start: usize,
    /// Byte offset of the closing bracket.
    end: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Points,
    Indices,
}

/// Finds whichever of the two relevant lists comes first at or after `from`.
fn next_block(text: &str, from: usize) -> Option<Block> {
    let points = find_block(text, "point", from).map(|(start, end)| Block {
        kind: BlockKind::Points,
        start,
        end,
    });
    let indices = find_block(text, "coordIndex", from).map(|(start, end)| Block {
        kind: BlockKind::Indices,
        start,
        end,
    });

    match (points, indices) {
        (Some(points), Some(indices)) => Some(if points.start <= indices.start {
            points
        } else {
            indices
        }),
        (Some(block), None) | (None, Some(block)) => Some(block),
        (None, None) => None,
    }
}

/// Returns the byte range inside the first `keyword [ ... ]` block at or after
/// `from`.
///
/// The keyword must stand alone, so `controlPoint` and `pointLight` do not match,
/// and must be followed by an opening bracket, so a bare `point` attribute
/// reference is not mistaken for a list.
fn find_block(text: &str, keyword: &str, from: usize) -> Option<(usize, usize)> {
    let mut search = from;

    while let Some(offset) = text[search..].find(keyword) {
        let at = search + offset;
        let after_keyword = at + keyword.len();
        search = after_keyword;

        if text[..at].chars().next_back().is_some_and(is_word_char) {
            continue;
        }
        if text[after_keyword..]
            .chars()
            .next()
            .is_some_and(is_word_char)
        {
            continue;
        }

        let rest = text[after_keyword..].trim_start();
        let Some(inside) = rest.strip_prefix('[') else {
            continue;
        };

        let start = text.len() - inside.len();
        let end = start + inside.find(']')?;
        return Some((start, end));
    }

    None
}

fn is_word_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Drops `#` comments and keeps the rest, including line breaks.
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        match line.find('#') {
            Some(index) => out.push_str(&line[..index]),
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

/// Splits a VRML value list, which separates numbers by commas, whitespace or
/// both.
fn split_fields(text: &str) -> impl Iterator<Item = &str> {
    text.split(|character: char| character.is_whitespace() || character == ',')
        .filter(|token| !token.is_empty())
}

fn parse_points(inside: &str, scale_to_mm: f64) -> Result<Vec<DVec3>> {
    let mut values = Vec::new();
    for token in split_fields(inside) {
        let value: f64 = token.parse().map_err(|_| {
            GbError::Format(format!(
                "VRML point list contains '{token}', which is not a number"
            ))
        })?;
        values.push(value);
    }

    if values.len() % 3 != 0 {
        return Err(GbError::Format(format!(
            "VRML point list has {} coordinates, which is not a multiple of three",
            values.len()
        )));
    }

    Ok(values
        .chunks_exact(3)
        .map(|chunk| DVec3::new(chunk[0], chunk[1], chunk[2]) * scale_to_mm)
        .collect())
}

/// Turns a `coordIndex` list into triangles.
///
/// A `-1` closes a polygon, and each polygon is fan triangulated, which keeps the
/// original winding for the convex polygons files contain.
fn parse_indices(inside: &str, vertex_count: usize) -> Result<Vec<[usize; 3]>> {
    let mut triangles = Vec::new();
    let mut polygon: Vec<usize> = Vec::new();

    for token in split_fields(inside) {
        let index: i64 = token.parse().map_err(|_| {
            GbError::Format(format!(
                "VRML coordIndex contains '{token}', which is not an index"
            ))
        })?;

        if index == -1 {
            push_polygon(&mut polygon, &mut triangles);
            continue;
        }

        if index < 0 || index as usize >= vertex_count {
            return Err(GbError::Format(format!(
                "VRML coordIndex references vertex {index} but the face set has {vertex_count}"
            )));
        }

        polygon.push(index as usize);
    }

    // The last polygon is allowed to omit its terminator.
    push_polygon(&mut polygon, &mut triangles);
    Ok(triangles)
}

fn push_polygon(polygon: &mut Vec<usize>, triangles: &mut Vec<[usize; 3]>) {
    for index in 1..polygon.len().saturating_sub(1) {
        triangles.push([polygon[0], polygon[index], polygon[index + 1]]);
    }
    polygon.clear();
}

fn build_mesh(
    points: &[DVec3],
    triangles: &[[usize; 3]],
    rotation: DMat4,
    weld_tolerance: f64,
) -> Mesh {
    let rotated: Vec<DVec3> = points
        .iter()
        .map(|point| rotation.transform_point3(*point))
        .collect();
    weld::weld_indexed(&rotated, triangles, weld_tolerance)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit tetrahedron with an apex on `+Z`, wound outwards.
    const TETRA: &str = r#"#VRML V2.0 utf8
Shape {
  geometry IndexedFaceSet {
    coord Coordinate { point [ 0 0 0, 1 0 0, 0 1 0, 0 0 1 ] }
    coordIndex [ 0, 2, 1, -1, 0, 1, 3, -1, 1, 2, 3, -1, 2, 0, 3, -1 ]
  }
}
"#;

    fn options_in_file_units() -> Options {
        Options {
            scale_to_mm: 1.0,
            ..Options::default()
        }
    }

    #[test]
    fn a_tetrahedron_is_read_as_a_solid() {
        let objects = read(TETRA.as_bytes(), options_in_file_units()).expect("tetra parses");

        assert_eq!(objects.len(), 1);
        assert_eq!(objects[0].mesh.triangle_count(), 4);
        assert!(objects[0].mesh.is_watertight());
        assert!((objects[0].mesh.signed_volume() - 1.0 / 6.0).abs() < 1e-12);
    }

    #[test]
    fn the_default_scale_converts_metres_to_millimetres() {
        let objects = read(TETRA.as_bytes(), Options::default()).expect("tetra parses");

        // 1/6 m³ scaled by 1000 per axis.
        assert!((objects[0].mesh.signed_volume() - 1e9 / 6.0).abs() < 1.0);
    }

    #[test]
    fn one_polygon_is_fan_triangulated() {
        let text = r#"#VRML V2.0 utf8
coord Coordinate { point [ 0 0 0, 1 0 0, 1 1 0, 0 1 0 ] }
coordIndex [ 0, 1, 2, 3, -1 ]
"#;
        let objects = read(text.as_bytes(), options_in_file_units()).expect("quad parses");

        assert_eq!(objects[0].mesh.triangle_count(), 2);
    }

    #[test]
    fn two_face_sets_become_two_objects() {
        let text = r#"#VRML V2.0 utf8
Shape { geometry IndexedFaceSet {
  coord Coordinate { point [ 0 0 0, 1 0 0, 0 1 0 ] }
  coordIndex [ 0, 1, 2 ]
} }
Shape { geometry IndexedFaceSet {
  coord Coordinate { point [ 0 0 0, 1 0 0, 0 1 0 ] }
  coordIndex [ 0, 1, 2 ]
} }
"#;
        let objects = read(text.as_bytes(), options_in_file_units()).expect("two sets parse");

        assert_eq!(objects.len(), 2);
        assert_eq!(objects[1].name, "Objekt 2");
    }

    #[test]
    fn commented_out_lists_are_ignored() {
        let text = r#"#VRML V2.0 utf8
# coordIndex [ 0, 1, 2 ]
Shape { geometry IndexedFaceSet {
  coord Coordinate { point [ 0 0 0, 1 0 0, 0 1 0 ] }
  coordIndex [ 0, 1, 2 ]
} }
"#;
        let objects = read(text.as_bytes(), options_in_file_units()).expect("face set parses");

        assert_eq!(objects[0].mesh.triangle_count(), 1);
    }

    #[test]
    fn a_polygon_without_a_terminator_is_still_read() {
        let text = r#"#VRML V2.0 utf8
coord Coordinate { point [ 0 0 0, 1 0 0, 0 1 0 ] }
coordIndex [ 0, 1, 2 ]
"#;
        let objects = read(text.as_bytes(), options_in_file_units()).expect("face set parses");

        assert_eq!(objects[0].mesh.triangle_count(), 1);
    }

    #[test]
    fn a_file_without_a_vrml_header_is_refused() {
        let error = read(b"solid part\nfacet normal 0 0 1\n", Options::default())
            .expect_err("an STL must not be accepted as VRML");

        assert!(matches!(error, GbError::Format(_)));
    }

    #[test]
    fn a_file_without_geometry_is_refused() {
        let error = read(
            b"#VRML V2.0 utf8\nShape { geometry Box { size 1 1 1 } }\n",
            Options::default(),
        )
        .expect_err("a procedural box node is not geometry we can read");

        assert!(matches!(error, GbError::Format(_)));
    }

    #[test]
    fn an_incomplete_coordinate_is_reported() {
        let text =
            "#VRML V2.0 utf8\ncoord Coordinate { point [ 0 0 0, 1 0 ] }\ncoordIndex [ 0, 1, 2 ]\n";
        assert!(read(text.as_bytes(), Options::default()).is_err());
    }

    #[test]
    fn an_out_of_range_index_is_reported() {
        let text = "#VRML V2.0 utf8\ncoord Coordinate { point [ 0 0 0, 1 0 0, 0 1 0 ] }\ncoordIndex [ 0, 1, 7 ]\n";
        assert!(read(text.as_bytes(), Options::default()).is_err());
    }
}
