//! 3D Manufacturing Format (3MF) reading.
//!
//! A 3MF file is a ZIP archive whose `3D/3dmodel.model` part holds an XML mesh
//! plus a `build` list that places objects with 4x3 transforms. Units are
//! declared in the model element, so unlike STL and OBJ this format states its
//! scale instead of leaving it to convention.
//!
//! Not supported: the production/extension parts (`<basematerials>`, beam
//! lattices, slice stacks). Meshes are what a solid modeller needs, so other
//! resources are skipped rather than half-parsed.

use std::io::{Cursor, Read};

use gb_core::{DMat4, DVec3, GbError, Mesh, Result};
use quick_xml::Reader;
use quick_xml::events::Event;

/// One placed object from the build list.
#[derive(Debug)]
pub struct ThreeMfObject {
    pub name: String,
    pub mesh: Mesh,
}

/// Parses a 3MF archive.
pub fn read(bytes: &[u8]) -> Result<Vec<ThreeMfObject>> {
    let model_xml = read_model_part(bytes)?;
    let model = parse_model(&model_xml)?;

    let mut objects = Vec::new();

    // A file without a build list still has geometry worth showing.
    let placements = if model.build.is_empty() {
        model
            .objects
            .iter()
            .map(|object| Placement {
                object_id: object.id.clone(),
                transform: DMat4::IDENTITY,
            })
            .collect()
    } else {
        model.build.clone()
    };

    for placement in placements {
        let Some(object) = model
            .objects
            .iter()
            .find(|object| object.id == placement.object_id)
        else {
            return Err(GbError::Format(format!(
                "3MF build references missing object '{}'",
                placement.object_id
            )));
        };

        if object.triangles.is_empty() {
            continue;
        }

        let scale = model.unit_scale;
        let positions: Vec<DVec3> = object
            .vertices
            .iter()
            .map(|vertex| placement.transform.transform_point3(*vertex * scale))
            .collect();

        for triangle in &object.triangles {
            if triangle
                .iter()
                .any(|index| *index as usize >= positions.len())
            {
                return Err(GbError::Format(format!(
                    "3MF object '{}' has a triangle outside its vertex list",
                    object.id
                )));
            }
        }

        // `Mesh::new` validates again, but the check above names the offending
        // object, which a generic index error cannot.
        let mesh = Mesh::new(positions, object.triangles.clone())?;

        objects.push(ThreeMfObject {
            name: if object.name.is_empty() {
                format!("Objekt {}", object.id)
            } else {
                object.name.clone()
            },
            mesh,
        });
    }

    if objects.is_empty() {
        return Err(GbError::Format(
            "3MF archive contains no built geometry".to_owned(),
        ));
    }

    Ok(objects)
}

/// Pulls the model XML out of the archive.
fn read_model_part(bytes: &[u8]) -> Result<String> {
    let cursor = Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|error| GbError::Format(format!("3MF is not a readable archive: {error}")))?;

    let model_name = archive
        .file_names()
        .find(|name| name.ends_with(".model"))
        .map(|name| name.to_owned())
        .ok_or_else(|| GbError::Format("3MF archive contains no .model part".to_owned()))?;

    let mut part = archive.by_name(&model_name).map_err(|error| {
        GbError::Format(format!(
            "3MF model part '{model_name}' is unreadable: {error}"
        ))
    })?;

    let mut xml = String::new();
    part.read_to_string(&mut xml)
        .map_err(|error| GbError::Format(format!("3MF model part is not UTF-8: {error}")))?;

    Ok(xml)
}

#[derive(Debug, Default)]
struct ModelObject {
    id: String,
    name: String,
    vertices: Vec<DVec3>,
    triangles: Vec<[u32; 3]>,
}

#[derive(Debug, Clone)]
struct Placement {
    object_id: String,
    transform: DMat4,
}

#[derive(Debug)]
struct Model {
    unit_scale: f64,
    objects: Vec<ModelObject>,
    build: Vec<Placement>,
}

fn parse_model(xml: &str) -> Result<Model> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut model = Model {
        unit_scale: 1.0,
        objects: Vec::new(),
        build: Vec::new(),
    };

    let mut inside_build = false;

    loop {
        match reader.read_event() {
            Err(error) => {
                return Err(GbError::Format(format!("3MF XML is malformed: {error}")));
            }
            Ok(Event::Eof) => break,
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                let name = String::from_utf8_lossy(element.name().as_ref()).into_owned();

                match name.as_str() {
                    "model" => {
                        for attribute in element.attributes().flatten() {
                            if attribute.key.as_ref() == b"unit" {
                                let unit = String::from_utf8_lossy(&attribute.value).into_owned();
                                model.unit_scale = unit_scale(&unit)?;
                            }
                        }
                    }
                    "object" => {
                        let mut object = ModelObject::default();
                        for attribute in element.attributes().flatten() {
                            let value = String::from_utf8_lossy(&attribute.value).into_owned();
                            match attribute.key.as_ref() {
                                b"id" => object.id = value,
                                b"name" => object.name = value,
                                _ => {}
                            }
                        }
                        model.objects.push(object);
                    }
                    "vertex" => {
                        let mut coordinate = [0.0_f64; 3];
                        for attribute in element.attributes().flatten() {
                            let value = attribute
                                // 3MF documents declare XML 1.0.
                                .normalized_value(quick_xml::XmlVersion::Explicit1_0)
                                .map(|value| value.parse::<f64>().unwrap_or(f64::NAN))
                                .unwrap_or(f64::NAN);
                            match attribute.key.as_ref() {
                                b"x" => coordinate[0] = value,
                                b"y" => coordinate[1] = value,
                                b"z" => coordinate[2] = value,
                                _ => {}
                            }
                        }
                        if coordinate.iter().any(|value| !value.is_finite()) {
                            return Err(GbError::Format(
                                "3MF vertex has a missing or non-finite coordinate".to_owned(),
                            ));
                        }
                        if let Some(object) = model.objects.last_mut() {
                            object.vertices.push(DVec3::from_array(coordinate));
                        }
                    }
                    "triangle" => {
                        let mut corners = [u32::MAX; 3];
                        for attribute in element.attributes().flatten() {
                            let value = attribute
                                .normalized_value(quick_xml::XmlVersion::Explicit1_0)
                                .ok()
                                .and_then(|value| value.parse::<u32>().ok())
                                .unwrap_or(u32::MAX);
                            match attribute.key.as_ref() {
                                b"v1" => corners[0] = value,
                                b"v2" => corners[1] = value,
                                b"v3" => corners[2] = value,
                                _ => {}
                            }
                        }
                        if corners.contains(&u32::MAX) {
                            return Err(GbError::Format(
                                "3MF triangle is missing a vertex index".to_owned(),
                            ));
                        }
                        if let Some(object) = model.objects.last_mut() {
                            object.triangles.push(corners);
                        }
                    }
                    "build" => inside_build = true,
                    "item" if inside_build => {
                        let mut object_id = String::new();
                        let mut transform = DMat4::IDENTITY;

                        for attribute in element.attributes().flatten() {
                            let value = String::from_utf8_lossy(&attribute.value).into_owned();
                            match attribute.key.as_ref() {
                                b"objectid" => object_id = value,
                                b"transform" => transform = parse_transform(&value)?,
                                _ => {}
                            }
                        }

                        if !object_id.is_empty() {
                            model.build.push(Placement {
                                object_id,
                                transform,
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(element)) => {
                let name = String::from_utf8_lossy(element.name().as_ref()).into_owned();
                if name == "build" {
                    inside_build = false;
                }
            }
            _ => {}
        }
    }

    if model.objects.is_empty() {
        return Err(GbError::Format("3MF model declares no objects".to_owned()));
    }

    Ok(model)
}

fn unit_scale(unit: &str) -> Result<f64> {
    Ok(match unit {
        "micron" => 0.001,
        "millimeter" => 1.0,
        "centimeter" => 10.0,
        "inch" => 25.4,
        "foot" => 304.8,
        "meter" => 1000.0,
        other => {
            return Err(GbError::Format(format!(
                "3MF unit '{other}' is not supported"
            )));
        }
    })
}

/// Parses the 12 numbers of a 3MF transform.
///
/// 3MF stores the first three columns of a 4x4 matrix as row-major triples, with
/// the translation in the last triple and the fourth column implicitly
/// `0, 0, 0, 1`.
fn parse_transform(value: &str) -> Result<DMat4> {
    let numbers: Vec<f64> = value
        .split_whitespace()
        .map(|token| token.parse::<f64>())
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| GbError::Format(format!("3MF transform '{value}' is not numeric")))?;

    if numbers.len() != 12 {
        return Err(GbError::Format(format!(
            "3MF transform needs 12 numbers, found {}",
            numbers.len()
        )));
    }

    // 3MF writes the matrix row-major with the last row holding the
    // translation, i.e. points are transformed as `p * M`. glam multiplies as
    // `M * p`, so the transpose is what goes in: column 3 carries the
    // translation, and the rotation columns lose their fourth component.
    let columns = [
        numbers[0],
        numbers[3],
        numbers[6],
        0.0,
        numbers[1],
        numbers[4],
        numbers[7],
        0.0,
        numbers[2],
        numbers[5],
        numbers[8],
        0.0,
        numbers[9],
        numbers[10],
        numbers[11],
        1.0,
    ];

    Ok(DMat4::from_cols_array(&columns))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a 3MF archive in memory around the given model XML.
    fn archive(model_xml: &str) -> Vec<u8> {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("3D/3dmodel.model", SimpleFileOptions::default())
            .expect("start entry");
        writer.write_all(model_xml.as_bytes()).expect("write entry");
        writer.finish().expect("finish archive").into_inner()
    }

    fn model(unit: &str, object: &str, build: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="{unit}" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    {object}
  </resources>
  <build>
    {build}
  </build>
</model>"#
        )
    }

    const TRIANGLE_OBJECT: &str = r#"<object id="1" type="model"><mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="10" y="0" z="0"/>
          <vertex x="0" y="10" z="0"/>
        </vertices>
        <triangles><triangle v1="0" v2="1" v3="2"/></triangles>
      </mesh></object>"#;

    #[test]
    fn a_single_triangle_is_read_from_the_archive() {
        let xml = model("millimeter", TRIANGLE_OBJECT, r#"<item objectid="1"/>"#);
        let objects = read(&archive(&xml)).expect("3MF parses");

        assert_eq!(objects.len(), 1);
        assert_eq!(objects[0].mesh.triangle_count(), 1);
        assert_eq!(objects[0].mesh.vertex_count(), 3);
    }

    #[test]
    fn the_declared_unit_scales_the_geometry() {
        let xml = model("meter", TRIANGLE_OBJECT, r#"<item objectid="1"/>"#);
        let objects = read(&archive(&xml)).expect("3MF parses");

        // 10 units of a metre are 10 000 mm.
        let bounds = objects[0].mesh.bounds();
        assert!((bounds.max.x - 10_000.0).abs() < 1e-6);
    }

    #[test]
    fn the_build_transform_is_applied() {
        // Translation of 5 mm along z in the last three numbers.
        let xml = model(
            "millimeter",
            TRIANGLE_OBJECT,
            r#"<item objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 5"/>"#,
        );
        let objects = read(&archive(&xml)).expect("3MF parses");

        let bounds = objects[0].mesh.bounds();
        assert!((bounds.min.z - 5.0).abs() < 1e-6, "{}", bounds.min.z);
        assert!((bounds.max.z - 5.0).abs() < 1e-6);
    }

    #[test]
    fn two_build_items_produce_two_objects() {
        let xml = model(
            "millimeter",
            TRIANGLE_OBJECT,
            r#"<item objectid="1"/><item objectid="1" transform="1 0 0 0 1 0 0 0 1 20 0 0"/>"#,
        );
        let objects = read(&archive(&xml)).expect("3MF parses");
        assert_eq!(objects.len(), 2);
    }

    #[test]
    fn a_non_zip_file_is_refused() {
        let error = read(b"definitely not a zip").expect_err("garbage must be refused");
        assert!(error.to_string().contains("archive"), "{error}");
    }

    #[test]
    fn an_archive_without_a_model_part_is_refused() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("readme.txt", SimpleFileOptions::default())
            .expect("start entry");
        writer.write_all(b"hello").expect("write");
        let bytes = writer.finish().expect("finish").into_inner();

        let error = read(&bytes).expect_err("missing model must be refused");
        assert!(error.to_string().contains("no .model part"), "{error}");
    }

    #[test]
    fn an_unsupported_unit_is_reported() {
        let xml = model("furlong", TRIANGLE_OBJECT, r#"<item objectid="1"/>"#);
        let error = read(&archive(&xml)).expect_err("unknown unit must be refused");
        assert!(error.to_string().contains("furlong"), "{error}");
    }

    #[test]
    fn a_build_item_pointing_at_no_object_is_reported() {
        let xml = model("millimeter", TRIANGLE_OBJECT, r#"<item objectid="7"/>"#);
        let error = read(&archive(&xml)).expect_err("dangling reference must be refused");
        assert!(error.to_string().contains("missing object"), "{error}");
    }

    #[test]
    fn a_transform_with_the_wrong_number_count_is_reported() {
        let xml = model(
            "millimeter",
            TRIANGLE_OBJECT,
            r#"<item objectid="1" transform="1 0 0"/>"#,
        );
        let error = read(&archive(&xml)).expect_err("short transform must be refused");
        assert!(error.to_string().contains("12 numbers"), "{error}");
    }

    #[test]
    fn without_a_build_list_all_objects_are_shown() {
        let xml = model("millimeter", TRIANGLE_OBJECT, "");
        let objects = read(&archive(&xml)).expect("3MF parses");
        assert_eq!(objects.len(), 1);
    }
}
