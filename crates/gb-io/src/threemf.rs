//! 3D Manufacturing Format (3MF) reading and writing.
//!
//! A 3MF file is a ZIP archive whose `3D/3dmodel.model` part holds an XML mesh
//! plus a `build` list that places objects with 4x3 transforms. Units are
//! declared in the model element, so unlike STL and OBJ this format states its
//! scale instead of leaving it to convention.
//!
//! Not supported: the production/extension parts (`<basematerials>`, beam
//! lattices, slice stacks). Meshes are what a solid modeller needs, so other
//! resources are skipped rather than half-parsed.

use std::io::{Cursor, Read, Write};

use gb_core::{DMat4, DVec3, GbError, Mesh, Result};
use quick_xml::Reader;
use quick_xml::events::Event;
use zip::write::SimpleFileOptions;

/// Marks a file as written by this application, so it can be reopened with
/// each object's mesh and placement kept apart.
const APPLICATION: &str = "Mr.3D";
/// The name before the program was renamed; projects saved then stay ours.
const FORMER_APPLICATION: &str = "Solid Builder";

/// One placed object from the build list.
#[derive(Debug)]
pub struct ThreeMfObject {
    pub name: String,
    pub mesh: Mesh,
}

/// One object of a scene, with its placement kept apart from its mesh.
#[derive(Debug)]
pub struct SceneObject {
    pub name: String,
    pub mesh: Mesh,
    pub transform: DMat4,
    /// Kept only in our own files.
    pub group: Option<u64>,
}

/// A whole 3MF file.
#[derive(Debug)]
pub struct Scene {
    /// Written by this application. Only then are the placements separate; in
    /// foreign files they may contain shear, so they are baked into the mesh
    /// and every transform is the identity.
    pub own: bool,
    pub objects: Vec<SceneObject>,
}

/// Parses a 3MF archive into placed meshes.
pub fn read(bytes: &[u8]) -> Result<Vec<ThreeMfObject>> {
    Ok(read_scene(bytes)?
        .objects
        .into_iter()
        .map(|object| ThreeMfObject {
            name: object.name,
            mesh: if object.transform == DMat4::IDENTITY {
                object.mesh
            } else {
                object.mesh.transformed(object.transform)
            },
        })
        .collect())
}

/// Parses a 3MF archive.
pub fn read_scene(bytes: &[u8]) -> Result<Scene> {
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
                group: None,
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
        // The offset is stated in the file's unit just like the vertices.
        let mut transform = placement.transform;
        transform.w_axis = (transform.w_axis.truncate() * scale).extend(1.0);

        let positions: Vec<DVec3> = object
            .vertices
            .iter()
            .map(|vertex| {
                if model.own {
                    *vertex * scale
                } else {
                    transform.transform_point3(*vertex * scale)
                }
            })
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

        objects.push(SceneObject {
            name: if object.name.is_empty() {
                format!("Objekt {}", object.id)
            } else {
                object.name.clone()
            },
            mesh,
            group: placement.group.filter(|_| model.own),
            transform: if model.own {
                transform
            } else {
                DMat4::IDENTITY
            },
        });
    }

    if objects.is_empty() {
        return Err(GbError::Format(
            "3MF archive contains no built geometry".to_owned(),
        ));
    }

    Ok(Scene {
        own: model.own,
        objects,
    })
}

/// Writes objects as a 3MF archive in millimetres.
pub fn write(objects: &[SceneObject]) -> Result<Vec<u8>> {
    if objects.is_empty() {
        return Err(GbError::Format(
            "a 3MF file needs at least one object".to_owned(),
        ));
    }

    let mut model = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:sb="urn:solid-builder">
<metadata name="Application">{APPLICATION}</metadata>
<resources>
"#
    );
    let mut build = String::new();

    for (index, object) in objects.iter().enumerate() {
        let id = index + 1;
        let name = quick_xml::escape::escape(object.name.as_str());
        model.push_str(&format!(
            "<object id=\"{id}\" name=\"{name}\" type=\"model\"><mesh><vertices>\n"
        ));
        for vertex in object.mesh.positions() {
            let DVec3 { x, y, z } = *vertex;
            model.push_str(&format!("<vertex x=\"{x}\" y=\"{y}\" z=\"{z}\"/>\n"));
        }
        model.push_str("</vertices><triangles>\n");
        for [a, b, c] in object.mesh.triangles() {
            model.push_str(&format!("<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"/>\n"));
        }
        model.push_str("</triangles></mesh></object>\n");

        let numbers: Vec<String> = [
            object.transform.x_axis,
            object.transform.y_axis,
            object.transform.z_axis,
            object.transform.w_axis,
        ]
        .iter()
        .flat_map(|column| [column.x, column.y, column.z])
        .map(|number| number.to_string())
        .collect();
        let group = object
            .group
            .map(|group| format!(" sb:group=\"{group}\""))
            .unwrap_or_default();
        build.push_str(&format!(
            "<item objectid=\"{id}\" transform=\"{}\"{group}/>\n",
            numbers.join(" ")
        ));
    }

    model.push_str(&format!(
        "</resources>\n<build>\n{build}</build>\n</model>\n"
    ));

    let parts = [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#,
        ),
        ("3D/3dmodel.model", model.as_str()),
    ];

    let failed = |error: String| GbError::Format(format!("3MF could not be written: {error}"));
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in parts {
        archive
            .start_file(name, SimpleFileOptions::default())
            .map_err(|error| failed(error.to_string()))?;
        archive
            .write_all(content.as_bytes())
            .map_err(|error| failed(error.to_string()))?;
    }
    let cursor = archive
        .finish()
        .map_err(|error| failed(error.to_string()))?;
    Ok(cursor.into_inner())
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
    group: Option<u64>,
}

#[derive(Debug)]
struct Model {
    unit_scale: f64,
    objects: Vec<ModelObject>,
    build: Vec<Placement>,
    own: bool,
}

fn parse_model(xml: &str) -> Result<Model> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut model = Model {
        unit_scale: 1.0,
        objects: Vec::new(),
        build: Vec::new(),
        own: false,
    };

    let mut inside_build = false;
    let mut inside_application = false;

    loop {
        match reader.read_event() {
            Err(error) => {
                return Err(GbError::Format(format!("3MF XML is malformed: {error}")));
            }
            Ok(Event::Eof) => break,
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                let name = String::from_utf8_lossy(element.name().as_ref()).into_owned();

                match name.as_str() {
                    "metadata" => {
                        inside_application = element.attributes().flatten().any(|attribute| {
                            attribute.key.as_ref() == b"name"
                                && attribute.value.as_ref() == b"Application"
                        });
                    }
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
                            // Names may contain escaped markup characters.
                            let value = attribute
                                .normalized_value(quick_xml::XmlVersion::Explicit1_0)
                                .map_err(|error| {
                                    GbError::Format(format!("3MF XML is malformed: {error}"))
                                })?
                                .into_owned();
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
                        let mut group = None;

                        for attribute in element.attributes().flatten() {
                            let value = String::from_utf8_lossy(&attribute.value).into_owned();
                            match attribute.key.as_ref() {
                                b"objectid" => object_id = value,
                                b"transform" => transform = parse_transform(&value)?,
                                b"sb:group" => group = value.parse().ok(),
                                _ => {}
                            }
                        }

                        if !object_id.is_empty() {
                            model.build.push(Placement {
                                object_id,
                                transform,
                                group,
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(text)) if inside_application => {
                let content: &[u8] = &text;
                model.own = [APPLICATION, FORMER_APPLICATION]
                    .iter()
                    .any(|name| content == name.as_bytes());
            }
            Ok(Event::End(element)) => {
                inside_application = false;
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
/// 3MF stores a 4x4 matrix for row vectors as four triples, the last one being
/// the translation; the fourth column is implicitly `0, 0, 0, 1`.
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

    // 3MF multiplies row vectors (`p * M`), glam column vectors (`M * p`). The
    // transpose of a row-vector matrix has each file triple as one column.
    let n = &numbers;
    let columns = [
        n[0], n[1], n[2], 0.0, //
        n[3], n[4], n[5], 0.0, //
        n[6], n[7], n[8], 0.0, //
        n[9], n[10], n[11], 1.0,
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

    fn scene_object(name: &str, transform: DMat4) -> SceneObject {
        SceneObject {
            name: name.to_owned(),
            mesh: Mesh::new(
                vec![DVec3::ZERO, DVec3::X * 10.0, DVec3::Y * 10.0],
                vec![[0, 1, 2]],
            )
            .expect("triangle"),
            transform,
            group: None,
        }
    }

    #[test]
    fn groups_survive_a_round_trip() {
        let mut first = scene_object("a", DMat4::IDENTITY);
        first.group = Some(7);
        let second = scene_object("b", DMat4::IDENTITY);
        let scene = read_scene(&write(&[first, second]).expect("write")).expect("read");

        assert_eq!(scene.objects[0].group, Some(7));
        assert_eq!(scene.objects[1].group, None);
    }

    #[test]
    fn a_written_project_reads_back_with_names_meshes_and_placement() {
        let moved = DMat4::from_scale_rotation_translation(
            DVec3::splat(2.0),
            gb_core::DQuat::from_rotation_z(0.5),
            DVec3::new(1.0, -2.5, 3.0),
        );
        let written = [scene_object("a", DMat4::IDENTITY), scene_object("b", moved)];
        let scene = read_scene(&write(&written).expect("write")).expect("read");

        assert!(scene.own);
        assert_eq!(scene.objects.len(), 2);
        assert_eq!(scene.objects[1].name, "b");
        assert_eq!(
            scene.objects[1].mesh.positions(),
            written[1].mesh.positions()
        );
        assert_eq!(
            scene.objects[1].mesh.triangles(),
            written[1].mesh.triangles()
        );
        assert!(scene.objects[1].transform.abs_diff_eq(moved, 1e-9));
    }

    /// The program used to be called "Solid Builder"; those projects must not
    /// turn into foreign files.
    #[test]
    fn a_project_saved_under_the_former_name_is_still_ours() {
        let xml = model(
            "millimeter",
            TRIANGLE_OBJECT,
            r#"<item objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 2" sb:group="7"/>"#,
        );
        let xml = xml.replacen(
            "<resources>",
            "<metadata name=\"Application\">Solid Builder</metadata><resources>",
            1,
        );
        let scene = read_scene(&archive(&xml)).expect("read");

        assert!(scene.own);
        assert_eq!(scene.objects[0].group, Some(7));
        assert_eq!(scene.objects[0].transform.w_axis.z, 2.0);
    }

    #[test]
    fn names_with_markup_characters_and_umlauts_survive() {
        let name = r#"Würfel <1> & "zwei" 'drei'"#;
        let bytes = write(&[scene_object(name, DMat4::IDENTITY)]).expect("write");
        assert_eq!(read_scene(&bytes).expect("read").objects[0].name, name);
        assert_eq!(read(&bytes).expect("import")[0].name, name);
    }

    #[test]
    fn the_unit_also_scales_the_translation() {
        let xml = model(
            "meter",
            TRIANGLE_OBJECT,
            r#"<item objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 2"/>"#,
        );
        let scene = read_scene(&archive(&xml)).expect("read");

        assert!(!scene.own, "a foreign file is not one of ours");
        assert_eq!(scene.objects[0].transform, DMat4::IDENTITY);
        assert!((scene.objects[0].mesh.bounds().min.z - 2000.0).abs() < 1e-6);
    }

    #[test]
    fn a_rotation_turns_the_way_the_3mf_specification_says() {
        // Row-vector convention: the first triple is where the X axis ends up.
        // "0 1 0" therefore turns +X into +Y.
        let xml = model(
            "millimeter",
            TRIANGLE_OBJECT,
            r#"<item objectid="1" transform="0 1 0 -1 0 0 0 0 1 0 0 0"/>"#,
        );
        let bounds = read(&archive(&xml)).expect("read")[0].mesh.bounds();

        assert!((bounds.max.y - 10.0).abs() < 1e-9, "{bounds:?}");
        assert!((bounds.min.x + 10.0).abs() < 1e-9, "{bounds:?}");
    }

    #[test]
    fn writing_nothing_is_refused() {
        assert!(write(&[]).is_err());
    }
}
