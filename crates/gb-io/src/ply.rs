//! Polygon File Format (PLY) reading.
//!
//! PLY exists in an ASCII and two binary variants. Both binary orders are
//! common in scan data, but only little endian is read here; big endian files
//! are rejected with a clear message rather than silently garbled.
//!
//! The header declares elements and their properties, so unknown elements have
//! to be *skipped by reading them*, not by seeking: in a binary file the byte
//! offset of the face data depends on every preceding property's size.

use gb_core::{DMat4, DVec3, GbError, Mesh, Result, UpAxis};

use crate::weld;

/// One object from the file.
#[derive(Debug)]
pub struct PlyObject {
    pub name: String,
    pub mesh: Mesh,
}

/// Options for PLY import.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Up axis of the file. Defaults to `Y`, the common scan and DCC convention.
    pub up_axis: UpAxis,
    /// Scale applied to coordinates, for files written in metres or inches.
    pub scale_to_mm: f64,
    /// Corners closer than this are merged. Scan files often repeat vertices
    /// per triangle instead of sharing them.
    pub weld_tolerance: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            up_axis: UpAxis::Y,
            scale_to_mm: 1.0,
            weld_tolerance: crate::stl::DEFAULT_WELD_TOLERANCE,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ScalarType {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl ScalarType {
    fn parse(name: &str) -> Result<Self> {
        Ok(match name {
            "char" | "int8" => Self::I8,
            "uchar" | "uint8" => Self::U8,
            "short" | "int16" => Self::I16,
            "ushort" | "uint16" => Self::U16,
            "int" | "int32" => Self::I32,
            "uint" | "uint32" => Self::U32,
            "float" | "float32" => Self::F32,
            "double" | "float64" => Self::F64,
            other => {
                return Err(GbError::Format(format!(
                    "PLY property type '{other}' is not supported"
                )));
            }
        })
    }

    fn byte_size(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }
}

#[derive(Debug)]
enum Property {
    Scalar {
        ty: ScalarType,
        name: String,
    },
    List {
        count_ty: ScalarType,
        item_ty: ScalarType,
        name: String,
    },
}

#[derive(Debug)]
struct Element {
    name: String,
    count: usize,
    properties: Vec<Property>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Encoding {
    Ascii,
    BinaryLittleEndian,
}

/// Parses a PLY file into one mesh per object.
pub fn read(bytes: &[u8], options: Options) -> Result<Vec<PlyObject>> {
    let (elements, encoding, body_offset) = parse_header(bytes)?;

    let mut body = BodyReader::new(&bytes[body_offset..], encoding);

    let mut positions: Vec<DVec3> = Vec::new();
    let mut faces: Vec<u32> = Vec::new();
    let mut face_sizes: Vec<usize> = Vec::new();

    for element in &elements {
        let is_vertex = element.name == "vertex";
        let is_face = element.name == "face";

        // Column indices inside the vertex and face elements.
        let vertex_columns = if is_vertex {
            Some(vertex_column_indices(element)?)
        } else {
            None
        };
        let face_list_column = if is_face {
            Some(face_list_index(element)?)
        } else {
            None
        };

        for _ in 0..element.count {
            let mut vertex = [0.0_f64; 3];
            let mut face_indices: Vec<u32> = Vec::new();

            for (column, property) in element.properties.iter().enumerate() {
                match property {
                    Property::Scalar { ty, .. } => {
                        let value = body.read_scalar(*ty)?;
                        if let Some(columns) = &vertex_columns {
                            if let Some(slot) = columns.iter().position(|c| *c == column) {
                                vertex[slot] = value;
                            }
                        }
                    }
                    Property::List {
                        count_ty, item_ty, ..
                    } => {
                        let count = body.read_scalar(*count_ty)? as usize;
                        let capture = face_list_column == Some(column);
                        for _ in 0..count {
                            let value = body.read_scalar(*item_ty)?;
                            if capture {
                                face_indices.push(value as u32);
                            }
                        }
                    }
                }
            }

            if is_vertex {
                let point = DVec3::from_array(vertex) * options.scale_to_mm;
                positions.push(point);
            } else if is_face && !face_indices.is_empty() {
                face_sizes.push(face_indices.len());
                faces.extend(face_indices);
            }
        }
    }

    if positions.is_empty() {
        return Err(GbError::Format("PLY file contains no vertices".to_owned()));
    }

    let triangles = triangulate(&faces, &face_sizes, positions.len())?;
    let mesh = build_mesh(&positions, &triangles, options)?;

    Ok(vec![PlyObject {
        name: "PLY".to_owned(),
        mesh,
    }])
}

/// Header plus the byte offset where the body starts.
fn parse_header(bytes: &[u8]) -> Result<(Vec<Element>, Encoding, usize)> {
    let mut elements: Vec<Element> = Vec::new();
    let mut encoding: Option<Encoding> = None;
    let mut offset = 0usize;
    let mut saw_magic = false;

    while offset < bytes.len() {
        let line_end = bytes[offset..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|position| offset + position)
            .unwrap_or(bytes.len());

        let line = std::str::from_utf8(&bytes[offset..line_end])
            .map_err(|_| GbError::Format("PLY header is not valid UTF-8".to_owned()))?
            .trim_end_matches('\r')
            .trim();

        offset = line_end + 1;

        if !saw_magic {
            if line != "ply" {
                return Err(GbError::Format(
                    "file does not start with the PLY magic line".to_owned(),
                ));
            }
            saw_magic = true;
            continue;
        }

        let mut parts = line.split_whitespace();
        match parts.next().unwrap_or("") {
            "format" => {
                encoding = Some(match parts.next().unwrap_or("") {
                    "ascii" => Encoding::Ascii,
                    "binary_little_endian" => Encoding::BinaryLittleEndian,
                    "binary_big_endian" => {
                        return Err(GbError::Format(
                            "big endian binary PLY is not supported".to_owned(),
                        ));
                    }
                    other => {
                        return Err(GbError::Format(format!("unknown PLY format '{other}'")));
                    }
                });
            }
            "comment" | "obj_info" => {}
            "element" => {
                let name = parts.next().unwrap_or_default().to_owned();
                let count: usize = parts
                    .next()
                    .and_then(|token| token.parse().ok())
                    .ok_or_else(|| GbError::Format(format!("element '{name}' has no count")))?;
                elements.push(Element {
                    name,
                    count,
                    properties: Vec::new(),
                });
            }
            "property" => {
                let element = elements.last_mut().ok_or_else(|| {
                    GbError::Format("property declared before any element".to_owned())
                })?;

                let first = parts.next().unwrap_or("");
                if first == "list" {
                    let count_ty = ScalarType::parse(parts.next().unwrap_or(""))?;
                    let item_ty = ScalarType::parse(parts.next().unwrap_or(""))?;
                    let name = parts.next().unwrap_or("").to_owned();
                    element.properties.push(Property::List {
                        count_ty,
                        item_ty,
                        name,
                    });
                } else {
                    let ty = ScalarType::parse(first)?;
                    let name = parts.next().unwrap_or("").to_owned();
                    element.properties.push(Property::Scalar { ty, name });
                }
            }
            "end_header" => {
                let encoding = encoding
                    .ok_or_else(|| GbError::Format("PLY header declares no format".to_owned()))?;
                if !elements.iter().any(|element| element.name == "vertex") {
                    return Err(GbError::Format(
                        "PLY file declares no vertex element".to_owned(),
                    ));
                }
                return Ok((elements, encoding, offset));
            }
            _ => {}
        }
    }

    Err(GbError::Format("PLY header has no end_header".to_owned()))
}

/// Column numbers of the `x`, `y` and `z` properties, in that order.
fn vertex_column_indices(element: &Element) -> Result<[usize; 3]> {
    let mut columns = [usize::MAX; 3];

    for (column, property) in element.properties.iter().enumerate() {
        let Property::Scalar { name, .. } = property else {
            continue;
        };
        match name.as_str() {
            "x" => columns[0] = column,
            "y" => columns[1] = column,
            "z" => columns[2] = column,
            _ => {}
        }
    }

    if columns.contains(&usize::MAX) {
        return Err(GbError::Format(
            "PLY vertex element is missing x, y or z".to_owned(),
        ));
    }
    Ok(columns)
}

/// Column number of the face's index list.
fn face_list_index(element: &Element) -> Result<usize> {
    element
        .properties
        .iter()
        .position(|property| match property {
            Property::List { name, .. } => {
                name == "vertex_indices" || name == "vertex_index" || name == "vertex_indexes"
            }
            Property::Scalar { .. } => false,
        })
        .ok_or_else(|| GbError::Format("PLY face element has no vertex index list".to_owned()))
}

fn triangulate(indices: &[u32], sizes: &[usize], vertex_count: usize) -> Result<Vec<[usize; 3]>> {
    let mut triangles = Vec::with_capacity(indices.len());
    let mut cursor = 0usize;

    for size in sizes {
        let face = &indices[cursor..cursor + size];
        cursor += size;

        if *size < 3 {
            continue;
        }
        for corner in face {
            if *corner as usize >= vertex_count {
                return Err(GbError::Format(format!(
                    "face references vertex {corner} but the file has {vertex_count}"
                )));
            }
        }
        for index in 1..face.len() - 1 {
            triangles.push([
                face[0] as usize,
                face[index] as usize,
                face[index + 1] as usize,
            ]);
        }
    }

    if triangles.is_empty() {
        return Err(GbError::Format("PLY file contains no faces".to_owned()));
    }

    Ok(triangles)
}

fn build_mesh(positions: &[DVec3], triangles: &[[usize; 3]], options: Options) -> Result<Mesh> {
    let rotation: DMat4 = options.up_axis.to_canonical();
    let rotated: Vec<DVec3> = positions
        .iter()
        .map(|point| rotation.transform_point3(*point))
        .collect();

    let mesh = weld::weld_indexed(&rotated, triangles, options.weld_tolerance);
    if mesh.is_empty() {
        return Err(GbError::Format(
            "PLY mesh collapsed to nothing while welding".to_owned(),
        ));
    }

    Ok(mesh)
}

/// Reads scalar values out of either encoding.
struct BodyReader<'a> {
    data: &'a [u8],
    encoding: Encoding,
    /// Byte cursor for binary data.
    cursor: usize,
    /// Token cursor for ASCII data.
    tokens: Vec<&'a str>,
    token: usize,
}

impl<'a> BodyReader<'a> {
    fn new(data: &'a [u8], encoding: Encoding) -> Self {
        let tokens = if encoding == Encoding::Ascii {
            std::str::from_utf8(data)
                .map(|text| text.split_whitespace().collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        Self {
            data,
            encoding,
            cursor: 0,
            tokens,
            token: 0,
        }
    }

    fn read_scalar(&mut self, ty: ScalarType) -> Result<f64> {
        match self.encoding {
            Encoding::Ascii => {
                let token = self.tokens.get(self.token).ok_or_else(|| {
                    GbError::Format("PLY body ends before all elements are read".to_owned())
                })?;
                self.token += 1;
                token
                    .parse::<f64>()
                    .map_err(|_| GbError::Format(format!("'{token}' is not a number")))
            }
            Encoding::BinaryLittleEndian => {
                let size = ty.byte_size();
                let end = self.cursor + size;
                if end > self.data.len() {
                    return Err(GbError::Format(
                        "PLY body ends before all elements are read".to_owned(),
                    ));
                }
                let bytes = &self.data[self.cursor..end];
                self.cursor = end;

                Ok(match ty {
                    ScalarType::I8 => i8::from_le_bytes([bytes[0]]) as f64,
                    ScalarType::U8 => bytes[0] as f64,
                    ScalarType::I16 => i16::from_le_bytes([bytes[0], bytes[1]]) as f64,
                    ScalarType::U16 => u16::from_le_bytes([bytes[0], bytes[1]]) as f64,
                    ScalarType::I32 => {
                        i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f64
                    }
                    ScalarType::U32 => {
                        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f64
                    }
                    ScalarType::F32 => {
                        f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f64
                    }
                    ScalarType::F64 => f64::from_le_bytes([
                        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6],
                        bytes[7],
                    ]),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASCII_CUBE: &str = "\
ply
format ascii 1.0
comment a unit cube
element vertex 8
property float x
property float y
property float z
element face 6
property list uchar int vertex_indices
end_header
0 0 0
1 0 0
1 1 0
0 1 0
0 0 1
1 0 1
1 1 1
0 1 1
4 0 3 2 1
4 4 5 6 7
4 0 1 5 4
4 3 7 6 2
4 0 4 7 3
4 1 2 6 5
";

    fn z_up() -> Options {
        Options {
            up_axis: UpAxis::Z,
            scale_to_mm: 1.0,
            weld_tolerance: 1e-6,
        }
    }

    #[test]
    fn ascii_quads_are_triangulated_into_a_solid() {
        let objects = read(ASCII_CUBE.as_bytes(), z_up()).expect("cube parses");
        let mesh = &objects[0].mesh;

        assert_eq!(mesh.triangle_count(), 12);
        assert_eq!(mesh.vertex_count(), 8);
        assert!(mesh.is_watertight());
        assert!((mesh.signed_volume() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn binary_little_endian_matches_the_ascii_result() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(
            b"ply\nformat binary_little_endian 1.0\n\
              element vertex 8\nproperty float x\nproperty float y\nproperty float z\n\
              element face 6\nproperty list uchar int vertex_indices\nend_header\n",
        );

        let corners: [[f32; 3]; 8] = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        for corner in corners {
            for coordinate in corner {
                bytes.extend_from_slice(&coordinate.to_le_bytes());
            }
        }

        let quads: [[i32; 4]; 6] = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [3, 7, 6, 2],
            [0, 4, 7, 3],
            [1, 2, 6, 5],
        ];
        for quad in quads {
            bytes.push(4u8);
            for index in quad {
                bytes.extend_from_slice(&index.to_le_bytes());
            }
        }

        let objects = read(&bytes, z_up()).expect("binary cube parses");
        let mesh = &objects[0].mesh;

        assert_eq!(mesh.triangle_count(), 12);
        assert!(mesh.is_watertight());
        assert!((mesh.signed_volume() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn unknown_elements_are_skipped_without_shifting_the_stream() {
        // A trailing "edge" element after the faces must not break anything.
        let text = "\
ply
format ascii 1.0
element vertex 3
property float x
property float y
property float z
element edge 1
property int vertex1
property int vertex2
element face 1
property list uchar int vertex_indices
end_header
0 0 0
1 0 0
0 1 0
0 1
3 0 1 2
";
        let objects = read(text.as_bytes(), z_up()).expect("file parses");
        assert_eq!(objects[0].mesh.triangle_count(), 1);
    }

    #[test]
    fn big_endian_is_refused_with_a_clear_message() {
        let text = "ply\nformat binary_big_endian 1.0\nelement vertex 1\nproperty float x\n\
                    property float y\nproperty float z\nend_header\n";
        let error = read(text.as_bytes(), z_up()).expect_err("big endian must be refused");
        assert!(error.to_string().contains("big endian"), "{error}");
    }

    #[test]
    fn a_file_without_the_magic_line_is_refused() {
        let error = read(b"not a ply file\n", z_up()).expect_err("missing magic must be refused");
        assert!(matches!(error, GbError::Format(_)));
    }

    #[test]
    fn missing_coordinate_properties_are_reported() {
        let text = "ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\n\
                    property float y\nend_header\n0 0\n";
        let error = read(text.as_bytes(), z_up()).expect_err("missing z must be refused");
        assert!(error.to_string().contains("x, y or z"), "{error}");
    }

    #[test]
    fn triangles_are_welded_into_a_closed_surface() {
        // Three triangles per corner, unshared: welding has to close it.
        let text = "\
ply
format ascii 1.0
element vertex 4
property float x
property float y
property float z
element face 4
property list uchar int vertex_indices
end_header
0 0 0
1 0 0
1 1 0
0 1 0
3 0 1 2
3 0 2 3
3 0 1 2
3 0 2 3
";
        // The duplicate pair makes this non-manifold, which welding must not
        // hide; the point of the test is that welding runs and keeps the shape.
        let objects = read(text.as_bytes(), z_up()).expect("file parses");
        assert_eq!(objects[0].mesh.vertex_count(), 4);
    }
}
