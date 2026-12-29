//! Everything that goes to or comes from disk, and the questions asked first.

use std::path::{Path, PathBuf};

use eframe::egui;
use gb_doc::{Body, Document};
use gb_io::threemf::{self, SceneObject};

use super::{Mr3d, strings};

/// Title bar text: the project name, a star while there is something unsaved.
pub fn window_title(project: Option<&Path>, dirty: bool) -> String {
    let name = project
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Unbenannt".to_owned());
    let star = if dirty { "*" } else { "" };
    format!("{name}{star} – {}", strings::TITLE)
}

/// What an STL export contains: the selection, or everything without one.
pub fn export_bodies(document: &Document) -> Vec<&Body> {
    if document.selection().is_empty() {
        document.bodies().iter().collect()
    } else {
        document.selected_bodies()
    }
}

/// The scene as a project file.
fn project_bytes(document: &Document) -> gb_core::Result<Vec<u8>> {
    let objects: Vec<SceneObject> = document
        .bodies()
        .iter()
        .map(|body| SceneObject {
            name: body.name.clone(),
            mesh: (*body.mesh).clone(),
            transform: body.transform,
            group: body.group,
        })
        .collect();
    threemf::write(&objects)
}

/// Reads a file as a new scene. The flag says whether it is a project of ours,
/// which comes back with its placements and may be saved over; anything else is
/// only geometry and must never be overwritten by a plain "save".
fn load_scene(bytes: &[u8], path: &Path) -> gb_core::Result<(Document, bool)> {
    let is_3mf = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("3mf"));
    let project = if is_3mf {
        threemf::read_scene(bytes).ok().filter(|scene| scene.own)
    } else {
        None
    };

    let mut document = Document::new();
    if let Some(scene) = project {
        // Numbers from the file could collide with groups made later.
        let mut groups = std::collections::HashMap::new();
        for object in scene.objects {
            let mut body = Body::new(object.name, object.mesh).with_transform(object.transform);
            body.group = object
                .group
                .map(|old| *groups.entry(old).or_insert_with(gb_doc::new_group));
            document.add(body);
        }
        return Ok((document, true));
    }
    for object in gb_io::import(bytes, path)? {
        document.add(Body::new(object.name, object.mesh));
    }
    Ok((document, false))
}

/// Adds the extension when the dialog did not.
fn with_extension(path: PathBuf, extension: &str) -> PathBuf {
    let matches = path
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(extension));
    if matches {
        path
    } else {
        let mut name = path.into_os_string();
        name.push(".");
        name.push(extension);
        PathBuf::from(name)
    }
}

impl Mr3d {
    pub(super) fn is_dirty(&self) -> bool {
        !self.saved.same_content(&self.document.snapshot())
    }

    /// Asks before unsaved work would be lost. `true` means go ahead.
    pub(super) fn confirm_discard(&mut self) -> bool {
        if !self.is_dirty() {
            return true;
        }
        let answer = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(strings::TITLE)
            .set_description("Sollen die Änderungen gespeichert werden?")
            .set_buttons(rfd::MessageButtons::YesNoCancel)
            .show();
        match answer {
            // Only a save that worked may throw the scene away.
            rfd::MessageDialogResult::Yes => self.save(),
            rfd::MessageDialogResult::No => true,
            _ => false,
        }
    }

    /// Replaces the document and forgets the history of the old one.
    fn replace_document(&mut self, document: Document, project: Option<PathBuf>) {
        self.document = document;
        self.saved = self.document.snapshot();
        self.project = project;
        self.drag_snapshot = None;
        self.meshes_dirty = true;
        self.instances_dirty = true;
    }

    pub(super) fn new_scene(&mut self) {
        if self.confirm_discard() {
            self.replace_document(Document::new(), None);
            self.status = "Neue Szene".to_owned();
        }
    }

    pub(super) fn open_dialog(&mut self) {
        if !self.confirm_discard() {
            return;
        }
        if let Some(path) = model_dialog().pick_file() {
            self.open(&path);
        }
    }

    pub(super) fn add_dialog(&mut self) {
        if let Some(paths) = model_dialog().pick_files() {
            for path in paths {
                self.import(&path);
            }
        }
    }

    /// Opens a file as the new scene.
    fn open(&mut self, path: &Path) {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.status = format!("Datei nicht lesbar: {error}");
                return;
            }
        };
        match load_scene(&bytes, path) {
            Ok((document, own)) => {
                let count = document.bodies().len();
                self.replace_document(document, own.then(|| path.to_path_buf()));
                self.status = format!("{count} Objekt(e) geöffnet: {}", path.display());
                self.camera.frame(&self.document.bounds());
                self.offer_repair();
            }
            Err(error) => self.status = format!("Öffnen fehlgeschlagen: {error}"),
        }
    }

    /// Saves to the current project file, asking for one if there is none.
    pub(super) fn save(&mut self) -> bool {
        match self.project.clone() {
            Some(path) => self.save_to(path),
            None => self.save_as(),
        }
    }

    pub(super) fn save_as(&mut self) -> bool {
        let chosen = rfd::FileDialog::new()
            .add_filter("Projekt (3MF)", &["3mf"])
            .set_file_name("Unbenannt.3mf")
            .save_file();
        match chosen {
            Some(path) => self.save_to(with_extension(path, "3mf")),
            None => false,
        }
    }

    fn save_to(&mut self, path: PathBuf) -> bool {
        if self.document.is_empty() {
            self.status = "Die Szene ist leer, es gibt nichts zu speichern".to_owned();
            return false;
        }
        let written = project_bytes(&self.document)
            .map_err(|error| error.to_string())
            .and_then(|bytes| gb_io::write_file(&path, &bytes).map_err(|error| error.to_string()));
        match written {
            Ok(()) => {
                self.status = format!("Gespeichert: {}", path.display());
                self.saved = self.document.snapshot();
                self.project = Some(path);
                true
            }
            Err(error) => {
                self.status = format!("Speichern fehlgeschlagen: {error}");
                false
            }
        }
    }

    pub(super) fn export_stl(&mut self) {
        let meshes: Vec<_> = export_bodies(&self.document)
            .iter()
            .map(|body| body.world_mesh())
            .collect();
        if meshes.is_empty() {
            self.status = "Die Szene ist leer, es gibt nichts zu exportieren".to_owned();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("STL", &["stl"])
            .set_file_name("Unbenannt.stl")
            .save_file()
        else {
            return;
        };
        let path = with_extension(path, "stl");

        let written = gb_io::merge(&meshes)
            .map_err(|error| error.to_string())
            .and_then(|mesh| {
                gb_io::write_file(&path, &gb_io::write_stl_binary(&mesh))
                    .map_err(|error| error.to_string())
            });
        self.status = match written {
            Ok(()) => format!("{} Objekt(e) exportiert: {}", meshes.len(), path.display()),
            Err(error) => format!("Export fehlgeschlagen: {error}"),
        };
    }

    /// Keeps the title current and stops a close that would lose work.
    pub(super) fn window_upkeep(&mut self, context: &egui::Context) {
        let title = window_title(self.project.as_deref(), self.is_dirty());
        if title != self.title {
            context.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        let closing = context.input(|input| input.viewport().close_requested());
        if closing && !self.close_confirmed && self.is_dirty() {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.confirm_discard() {
                self.close_confirmed = true;
                context.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    pub(super) fn model_info(&mut self, context: &egui::Context) {
        if !self.show_info {
            return;
        }
        let bounds = self.document.bounds();
        let size = if bounds.is_empty() {
            gb_core::DVec3::ZERO
        } else {
            bounds.size()
        };
        let volume: f64 = self
            .document
            .bodies()
            .iter()
            .map(|body| body.world_mesh().signed_volume())
            .sum();
        let open = self
            .document
            .bodies()
            .iter()
            .filter(|body| !body.mesh.is_watertight())
            .count();

        let unit = self.unit;
        let label = super::unit_label(unit);
        let size = size / unit.millimetres_per_unit();

        egui::Window::new("Info")
            .open(&mut self.show_info)
            .resizable(false)
            .collapsible(false)
            // Below its button, beside the object list.
            .anchor(
                egui::Align2::RIGHT_TOP,
                egui::vec2(-super::OBJECT_LIST_WIDTH - 34.0, 110.0),
            )
            .show(context, |ui| {
                ui.label(format!("Objekte: {}", self.document.bodies().len()));
                ui.label(format!("Dreiecke: {}", self.document.triangle_count()));
                ui.label(format!(
                    "Größe: {:.2} × {:.2} × {:.2} {label}",
                    size.x, size.y, size.z
                ));
                ui.label(format!("Volumen: {:.2} cm³", volume / 1000.0));
                ui.label(format!("Nicht geschlossene Objekte: {open}"));
                ui.separator();
                ui.label(format!("{} {}", strings::TITLE, env!("CARGO_PKG_VERSION")));
                ui.hyperlink_to("Projekt auf GitHub", env!("CARGO_PKG_REPOSITORY"))
                    .on_hover_text(env!("CARGO_PKG_REPOSITORY"));
                ui.weak("Freie Software, Lizenz MIT oder Apache 2.0");
            });
    }
}

fn model_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("3D-Modelle", &gb_io::Format::EXTENSIONS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_core::DVec3;

    #[test]
    fn the_title_names_the_project_and_marks_unsaved_changes() {
        assert_eq!(window_title(None, false), "Unbenannt – Mr.3D");
        assert_eq!(
            window_title(Some(Path::new("Ordner/Haus.3mf")), true),
            "Haus.3mf* – Mr.3D"
        );
    }

    #[test]
    fn an_export_takes_the_selection_or_else_everything() {
        let mut document = Document::new();
        let first = document.add(Body::new("a", gb_kernel::cube(DVec3::ONE)));
        document.add(Body::new("b", gb_kernel::cube(DVec3::ONE)));
        assert_eq!(export_bodies(&document).len(), 2);

        document.select_only(first);
        assert_eq!(export_bodies(&document).len(), 1);
    }

    #[test]
    fn a_saved_project_opens_again_with_the_same_placements() {
        let mut document = Document::new();
        let moved = gb_doc::translated(DVec3::new(12.0, -3.0, 4.0));
        document.add(Body::new("Würfel", gb_kernel::cube(DVec3::ONE)).with_transform(moved));
        document.add(Body::new("Zweiter", gb_kernel::cube(DVec3::ONE)));
        let bytes = project_bytes(&document).expect("save");

        let (opened, own) = load_scene(&bytes, Path::new("Haus.3MF")).expect("open");

        assert!(own);
        assert_eq!(opened.bodies().len(), 2);
        assert_eq!(opened.bodies()[0].name, "Würfel");
        assert!(opened.bodies()[0].transform.abs_diff_eq(moved, 1e-9));
    }

    #[test]
    fn a_foreign_model_is_never_the_save_target() {
        let stl = gb_io::write_stl_binary(&gb_kernel::cube(DVec3::ONE));
        let (opened, own) = load_scene(&stl, Path::new("Teil.stl")).expect("open");

        assert!(!own);
        assert_eq!(opened.bodies().len(), 1);
    }

    #[test]
    fn a_missing_extension_is_added_without_eating_dots_in_the_name() {
        let added = with_extension(PathBuf::from("Teil v1.2"), "3mf");
        assert_eq!(added, PathBuf::from("Teil v1.2.3mf"));
        let kept = with_extension(PathBuf::from("Teil.3MF"), "3mf");
        assert_eq!(kept, PathBuf::from("Teil.3MF"));
    }
}
