//! Import and export.
//!
//! Every reader returns [`gb_core::Mesh`] in the canonical frame: millimetres,
//! `+Z` up, right-handed. Every writer converts out of it. This crate never
//! edits geometry beyond what a file format itself forces — STL and PLY carry no
//! shared vertices, so reading them has to weld.
//!
//! # Supported formats
//!
//! | Format | Import | Notes |
//! |---|---|---|
//! | STL | yes | binary and ASCII, no units in the format |
//! | OBJ | yes | geometry only, one body per `o`/`g` group |
//! | PLY | yes | ASCII and little-endian binary |
//! | 3MF | yes | honours the declared unit and the build transforms |
//! | VRML | yes | `IndexedFaceSet` geometry, metres by convention |
//! | STL | export | binary |
//!
//! That is the complete import list of Microsoft's 3D Builder. Exporting is
//! deliberately STL-only: it is the one format every slicer and printer accepts,
//! and one well-tested writer beats four half-tested ones.

pub mod obj;
pub mod ply;
pub mod stl;
pub mod threemf;
pub mod vrml;
pub mod weld;

use std::path::Path;

use gb_core::{GbError, Mesh, Result};

pub use stl::{read as read_stl, write_binary as write_stl_binary};

/// One object produced by an importer.
#[derive(Debug)]
pub struct ImportedObject {
    pub name: String,
    pub mesh: Mesh,
}

/// A file format the importer understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Stl,
    Obj,
    Ply,
    ThreeMf,
    Vrml,
}

impl Format {
    /// Extensions offered in the open dialog.
    pub const EXTENSIONS: [&'static str; 5] = ["stl", "obj", "ply", "3mf", "wrl"];

    /// Human readable name, for status messages.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stl => "STL",
            Self::Obj => "OBJ",
            Self::Ply => "PLY",
            Self::ThreeMf => "3MF",
            Self::Vrml => "VRML",
        }
    }

    fn from_extension(extension: &str) -> Option<Self> {
        match extension {
            "stl" => Some(Self::Stl),
            "obj" => Some(Self::Obj),
            "ply" => Some(Self::Ply),
            "3mf" | "model" => Some(Self::ThreeMf),
            "wrl" | "vrml" => Some(Self::Vrml),
            _ => None,
        }
    }

    /// Guesses the format from the first bytes.
    ///
    /// Files are frequently named `.txt` or have no extension at all, so the
    /// extension alone is not enough. The order matters: ZIP magic is
    /// unambiguous, `ply` is a fixed magic line, and STL and OBJ are told apart
    /// by their keywords because both are plain text.
    fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"PK\x03\x04") {
            return Some(Self::ThreeMf);
        }
        if bytes.starts_with(b"ply\n") || bytes.starts_with(b"ply\r\n") {
            return Some(Self::Ply);
        }

        let head = &bytes[..bytes.len().min(2048)];
        if let Ok(text) = std::str::from_utf8(head) {
            if text.contains("facet normal") || text.trim_start().starts_with("solid") {
                return Some(Self::Stl);
            }
            // VRML starts with a comment, which the OBJ scan below skips.
            if text
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .is_some_and(|line| line.starts_with("#VRML"))
            {
                return Some(Self::Vrml);
            }
            // OBJ keywords at the start of a line.
            for line in text.lines().take(64) {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let keyword = line.split_whitespace().next().unwrap_or("");
                if matches!(keyword, "v" | "vt" | "vn" | "f" | "o" | "g" | "mtllib") {
                    return Some(Self::Obj);
                }
                break;
            }
        }

        // A binary blob that is not a ZIP is almost always binary STL.
        Some(Self::Stl)
    }
}

/// Imports any supported format, choosing the reader by extension and magic.
pub fn import(bytes: &[u8], path: &Path) -> Result<Vec<ImportedObject>> {
    let format = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .and_then(|extension| Format::from_extension(&extension))
        .or_else(|| Format::sniff(bytes))
        .ok_or_else(|| {
            GbError::Format(
                "unbekanntes 3D-Format; unterstützt werden STL, OBJ, PLY, 3MF und VRML".to_owned(),
            )
        })?;

    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Import".to_owned());

    match format {
        Format::Stl => Ok(vec![ImportedObject {
            name: stem,
            mesh: stl::read(bytes)?,
        }]),
        Format::Obj => Ok(obj::read(bytes, obj::Options::default())?
            .into_iter()
            .map(|object| ImportedObject {
                name: object.name,
                mesh: object.mesh,
            })
            .collect()),
        Format::Ply => Ok(ply::read(bytes, ply::Options::default())?
            .into_iter()
            .map(|object| ImportedObject {
                name: object.name,
                mesh: object.mesh,
            })
            .collect()),
        Format::ThreeMf => Ok(threemf::read(bytes)?
            .into_iter()
            .map(|object| ImportedObject {
                name: object.name,
                mesh: object.mesh,
            })
            .collect()),
        Format::Vrml => Ok(vrml::read(bytes, vrml::Options::default())?
            .into_iter()
            .map(|object| ImportedObject {
                name: object.name,
                mesh: object.mesh,
            })
            .collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_selects_the_reader() {
        assert_eq!(Format::from_extension("stl"), Some(Format::Stl));
        assert_eq!(Format::from_extension("obj"), Some(Format::Obj));
        assert_eq!(Format::from_extension("ply"), Some(Format::Ply));
        assert_eq!(Format::from_extension("3mf"), Some(Format::ThreeMf));
        assert_eq!(Format::from_extension("wrl"), Some(Format::Vrml));
        assert_eq!(Format::from_extension("fbx"), None);
    }

    #[test]
    fn sniffing_recognises_vrml_before_the_obj_scan() {
        // The header is a comment, so a naive "skip comments, look at the first
        // keyword" scan would fall through to STL.
        assert_eq!(
            Format::sniff(b"#VRML V2.0 utf8\nShape { geometry IndexedFaceSet { } }\n"),
            Some(Format::Vrml)
        );
    }

    #[test]
    fn sniffing_recognises_zip_as_three_mf() {
        assert_eq!(Format::sniff(b"PK\x03\x04rest"), Some(Format::ThreeMf));
    }

    #[test]
    fn sniffing_recognises_the_ply_magic_line() {
        assert_eq!(Format::sniff(b"ply\nformat ascii 1.0\n"), Some(Format::Ply));
    }

    #[test]
    fn sniffing_separates_ascii_stl_from_obj() {
        assert_eq!(
            Format::sniff(b"solid part\nfacet normal 0 0 1\n"),
            Some(Format::Stl)
        );
        assert_eq!(
            Format::sniff(b"# exported\nv 0 0 0\nf 1 2 3\n"),
            Some(Format::Obj)
        );
    }

    #[test]
    fn an_unknown_extension_still_imports_by_sniffing() {
        let obj = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
        let objects = import(obj, Path::new("model.txt")).expect("sniffed as OBJ");
        assert_eq!(objects.len(), 1);
        assert_eq!(objects[0].mesh.triangle_count(), 1);
    }
}
