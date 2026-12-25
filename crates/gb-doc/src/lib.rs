//! The document model.
//!
//! What the user has, with no knowledge of the GPU, the file system or egui. A
//! body owns its mesh behind an `Arc`, so undo can later share unchanged meshes
//! between states instead of copying them.
//!
//! Placeholder transforms are kept on the body rather than baked into the mesh
//! so that moving an object is a matrix update, not a geometry operation. The
//! kernel still works on world-space meshes, so the bake happens at the moment a
//! boolean or an export needs it.

use std::sync::Arc;

use gb_core::{Aabb, DMat3, DMat4, DQuat, DVec3, EntityId, EulerRot, Mesh};

/// One solid in the document.
#[derive(Clone, Debug)]
pub struct Body {
    pub id: EntityId,
    pub name: String,
    pub mesh: Arc<Mesh>,
    /// Placement in world space. Identity until the user moves it.
    pub transform: DMat4,
    pub color: [f32; 3],
}

impl Body {
    /// A body at the origin with the default material colour.
    pub fn new(name: impl Into<String>, mesh: Mesh) -> Self {
        Self {
            id: EntityId::next(),
            name: name.into(),
            mesh: Arc::new(mesh),
            transform: DMat4::IDENTITY,
            color: [0.62, 0.66, 0.74],
        }
    }

    pub fn with_transform(mut self, transform: DMat4) -> Self {
        self.transform = transform;
        self
    }

    pub fn with_color(mut self, color: [f32; 3]) -> Self {
        self.color = color;
        self
    }

    /// The mesh with its placement baked in, in millimetres and world space.
    pub fn world_mesh(&self) -> Mesh {
        self.mesh.transformed(self.transform)
    }

    /// World-space bounds.
    pub fn bounds(&self) -> Aabb {
        if self.mesh.is_empty() {
            return Aabb::empty();
        }
        let corners = self
            .mesh
            .bounds()
            .corners()
            .map(|corner| self.transform.transform_point3(corner));
        Aabb::from_points(&corners)
    }

    /// The placement split into the parts the UI edits.
    ///
    /// Every transform this application creates is translation × rotation ×
    /// uniform scale, so the decomposition is exact here. A matrix with shear
    /// would not round-trip, which is why the UI never produces one.
    pub fn placement(&self) -> Placement {
        let linear = DMat3::from_mat4(self.transform);
        let scale = linear.x_axis.length();

        let rotation_degrees = if scale > 0.0 {
            let rotation = DQuat::from_mat3(&DMat3::from_cols(
                linear.x_axis / scale,
                linear.y_axis / scale,
                linear.z_axis / scale,
            ));
            let (x, y, z) = rotation.to_euler(EulerRot::XYZ);
            DVec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees())
        } else {
            DVec3::ZERO
        };

        Placement {
            translation: self.transform.w_axis.truncate(),
            rotation_degrees,
            scale,
        }
    }

    /// Rebuilds the transform from the editable parts.
    pub fn set_placement(&mut self, placement: Placement) {
        let radians = placement.rotation_degrees * (std::f64::consts::PI / 180.0);
        let scale = if placement.scale > 0.0 {
            placement.scale
        } else {
            1.0
        };

        self.transform = DMat4::from_scale_rotation_translation(
            DVec3::splat(scale),
            DQuat::from_euler(EulerRot::XYZ, radians.x, radians.y, radians.z),
            placement.translation,
        );
    }
}

/// A body's placement, in the form the inspector edits and shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Where the body sits, in millimetres.
    pub translation: DVec3,
    /// XYZ Euler angles in degrees, applied in that order.
    pub rotation_degrees: DVec3,
    /// Uniform scale factor; `1.0` is the imported size.
    pub scale: f64,
}

/// How many edits stay undoable.
///
/// A snapshot is cheap — bodies share their mesh through `Arc`, so it is about a
/// hundred bytes per body. It only gets expensive when an edit *replaces* a
/// mesh, because the old mesh has to stay alive for undo to work.
const HISTORY_LIMIT: usize = 32;

/// A copy of the document state.
///
/// Opaque on purpose: callers hand it back to [`Document::commit`] or
/// [`Document::restore`] instead of poking at internals.
#[derive(Clone, Debug)]
pub struct Snapshot {
    bodies: Vec<Body>,
    selection: Vec<EntityId>,
}

impl Snapshot {
    /// Whether both states hold the same bodies, whatever is selected. This is
    /// what decides if there is anything left to save.
    pub fn same_content(&self, other: &Snapshot) -> bool {
        self.bodies.len() == other.bodies.len()
            && self.bodies.iter().zip(&other.bodies).all(|(left, right)| {
                left.id == right.id
                    && left.name == right.name
                    && left.transform == right.transform
                    && left.color == right.color
                    && Arc::ptr_eq(&left.mesh, &right.mesh)
            })
    }

    /// Structural comparison, not element-wise mesh comparison.
    ///
    /// Meshes are compared by identity because they are immutable: a new mesh
    /// means an edit happened, and two `Arc`s pointing at the same mesh are by
    /// definition unchanged. Comparing vertices instead would cost a full mesh
    /// scan per edit.
    fn matches(&self, other: &Snapshot) -> bool {
        self.selection == other.selection && self.same_content(other)
    }
}

#[derive(Debug)]
struct Edit {
    description: String,
    before: Snapshot,
    after: Snapshot,
}

#[derive(Default, Debug)]
struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

/// The set of bodies, the current selection and the undo history.
#[derive(Default, Debug)]
pub struct Document {
    bodies: Vec<Body>,
    selection: Vec<EntityId>,
    history: History,
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bodies(&self) -> &[Body] {
        &self.bodies
    }

    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }

    /// Adds a body and returns its id.
    pub fn add(&mut self, body: Body) -> EntityId {
        let id = body.id;
        self.bodies.push(body);
        id
    }

    /// Removes a body and forgets it in the selection.
    ///
    /// Dropping the id from the selection is what keeps every later operation
    /// from acting on a body that no longer exists.
    pub fn remove(&mut self, id: EntityId) -> Option<Body> {
        let position = self.bodies.iter().position(|body| body.id == id)?;
        self.selection.retain(|selected| *selected != id);
        Some(self.bodies.remove(position))
    }

    pub fn get(&self, id: EntityId) -> Option<&Body> {
        self.bodies.iter().find(|body| body.id == id)
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Body> {
        self.bodies.iter_mut().find(|body| body.id == id)
    }

    pub fn selection(&self) -> &[EntityId] {
        &self.selection
    }

    pub fn is_selected(&self, id: EntityId) -> bool {
        self.selection.contains(&id)
    }

    /// Replaces the selection, keeping only ids that still exist.
    ///
    /// Used after an operation creates several bodies, such as duplicating a
    /// multi-selection, where the caller knows the intended result up front.
    pub fn set_selection(&mut self, ids: impl IntoIterator<Item = EntityId>) {
        self.selection.clear();
        for id in ids {
            if self.get(id).is_some() && !self.selection.contains(&id) {
                self.selection.push(id);
            }
        }
    }

    /// Removes every body and empties the selection.
    pub fn clear(&mut self) {
        self.bodies.clear();
        self.selection.clear();
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    pub fn select_only(&mut self, id: EntityId) {
        self.selection.clear();
        self.selection.push(id);
    }

    /// Adds `id` to the selection, or removes it if it was already there.
    pub fn toggle_selection(&mut self, id: EntityId) {
        if let Some(position) = self.selection.iter().position(|selected| *selected == id) {
            self.selection.remove(position);
        } else {
            self.selection.push(id);
        }
    }

    pub fn selected_bodies(&self) -> Vec<&Body> {
        self.bodies
            .iter()
            .filter(|body| self.selection.contains(&body.id))
            .collect()
    }

    /// Bounds of everything in the document.
    pub fn bounds(&self) -> Aabb {
        self.bodies
            .iter()
            .fold(Aabb::empty(), |bounds, body| bounds.union(body.bounds()))
    }

    /// Total triangle count, for the status bar.
    pub fn triangle_count(&self) -> usize {
        self.bodies
            .iter()
            .map(|body| body.mesh.triangle_count())
            .sum()
    }

    // -- history ---------------------------------------------------------

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            bodies: self.bodies.clone(),
            selection: self.selection.clone(),
        }
    }

    pub fn restore(&mut self, snapshot: &Snapshot) {
        self.bodies = snapshot.bodies.clone();
        self.selection = snapshot.selection.clone();
    }

    /// Records an edit that has already been applied.
    ///
    /// A no-op does not enter the history, so an action that happened to change
    /// nothing does not leave the user with a dead undo step.
    pub fn commit(&mut self, description: impl Into<String>, before: Snapshot) {
        let after = self.snapshot();
        if before.matches(&after) {
            return;
        }

        self.history.redo.clear();
        self.history.undo.push(Edit {
            description: description.into(),
            before,
            after,
        });

        if self.history.undo.len() > HISTORY_LIMIT {
            self.history.undo.remove(0);
        }
    }

    /// Runs `change` as one undoable edit and returns its result.
    pub fn edit<T>(
        &mut self,
        description: impl Into<String>,
        change: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let before = self.snapshot();
        let result = change(self);
        self.commit(description, before);
        result
    }

    /// Reverts the last edit and returns its description.
    pub fn undo(&mut self) -> Option<String> {
        let edit = self.history.undo.pop()?;
        self.restore(&edit.before);
        let description = edit.description.clone();
        self.history.redo.push(edit);
        Some(description)
    }

    /// Re-applies the last undone edit and returns its description.
    pub fn redo(&mut self) -> Option<String> {
        let edit = self.history.redo.pop()?;
        self.restore(&edit.after);
        let description = edit.description.clone();
        self.history.undo.push(edit);
        Some(description)
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    pub fn next_undo_description(&self) -> Option<&str> {
        self.history
            .undo
            .last()
            .map(|edit| edit.description.as_str())
    }

    pub fn next_redo_description(&self) -> Option<&str> {
        self.history
            .redo
            .last()
            .map(|edit| edit.description.as_str())
    }
}

/// Placement helper: translate a body by an offset.
pub fn translated(offset: DVec3) -> DMat4 {
    DMat4::from_translation(offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gb_core::DVec3;
    use gb_kernel::cube;

    fn block(name: &str, size: f64) -> Body {
        Body::new(name, cube(DVec3::splat(size)))
    }

    #[test]
    fn add_assigns_unique_ids() {
        let mut document = Document::new();
        let first = document.add(block("a", 10.0));
        let second = document.add(block("b", 10.0));

        assert_ne!(first, second);
        assert_eq!(document.bodies().len(), 2);
        assert!(document.get(first).is_some());
    }

    #[test]
    fn remove_forgets_the_body_in_the_selection() {
        let mut document = Document::new();
        let id = document.add(block("a", 10.0));
        document.select_only(id);

        assert!(document.remove(id).is_some());
        assert!(document.selection().is_empty());
        assert!(document.remove(id).is_none());
    }

    #[test]
    fn select_only_replaces_and_toggle_accumulates() {
        let mut document = Document::new();
        let a = document.add(block("a", 10.0));
        let b = document.add(block("b", 10.0));

        document.select_only(a);
        assert_eq!(document.selection(), &[a]);

        document.toggle_selection(b);
        assert_eq!(document.selection(), &[a, b]);

        document.toggle_selection(a);
        assert_eq!(document.selection(), &[b]);

        document.clear_selection();
        assert!(document.selection().is_empty());
    }

    #[test]
    fn bounds_follow_the_body_transform() {
        let mut document = Document::new();
        document.add(block("a", 10.0));
        document.add(block("b", 10.0).with_transform(translated(DVec3::new(100.0, 0.0, 0.0))));

        let bounds = document.bounds();
        assert!((bounds.min.x + 5.0).abs() < 1e-9);
        assert!((bounds.max.x - 105.0).abs() < 1e-9);
    }

    #[test]
    fn world_mesh_bakes_the_transform() {
        let body = block("a", 10.0).with_transform(translated(DVec3::new(0.0, 0.0, 50.0)));
        let mesh = body.world_mesh();

        assert!((mesh.bounds().center().z - 50.0).abs() < 1e-9);
        // Baking a translation must not change how much material there is.
        assert!((mesh.signed_volume() - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn triangle_count_sums_the_bodies() {
        let mut document = Document::new();
        document.add(block("a", 10.0));
        document.add(block("b", 20.0));
        assert_eq!(document.triangle_count(), 24);
    }

    #[test]
    fn undo_restores_bodies_and_selection() {
        let mut document = Document::new();
        let id = document.add(block("a", 10.0));
        document.select_only(id);

        document.edit("Körper löschen", |document| {
            document.remove(id);
        });
        assert!(document.bodies().is_empty());

        assert_eq!(document.undo().as_deref(), Some("Körper löschen"));
        assert_eq!(document.bodies().len(), 1);
        assert_eq!(document.selection(), &[id]);

        assert_eq!(document.redo().as_deref(), Some("Körper löschen"));
        assert!(document.bodies().is_empty());
    }

    #[test]
    fn a_replacing_edit_restores_both_operands() {
        let mut document = Document::new();
        let first = document.add(block("a", 10.0));
        let second = document.add(block("b", 10.0));

        document.edit("Differenz", |document| {
            document.remove(first);
            document.remove(second);
            document.add(block("result", 8.0));
        });
        assert_eq!(document.bodies().len(), 1);

        document.undo();
        assert_eq!(document.bodies().len(), 2);
        assert!(document.get(first).is_some());
        assert!(document.get(second).is_some());
    }

    #[test]
    fn an_edit_that_changes_nothing_does_not_enter_the_history() {
        let mut document = Document::new();
        document.add(block("a", 10.0));

        document.edit("nichts", |_| {});
        assert!(!document.can_undo());
        assert!(document.next_undo_description().is_none());
    }

    #[test]
    fn a_new_edit_clears_the_redo_stack() {
        let mut document = Document::new();
        let id = document.add(block("a", 10.0));

        document.edit("löschen", |document| {
            document.remove(id);
        });
        document.undo();
        assert!(document.can_redo());

        document.edit("auswählen", |document| {
            document.select_only(id);
        });
        assert!(
            !document.can_redo(),
            "a fresh edit invalidates the redo path"
        );
    }

    #[test]
    fn history_is_bounded() {
        let mut document = Document::new();
        let id = document.add(block("a", 10.0));

        for step in 0..HISTORY_LIMIT + 5 {
            document.edit(format!("Schritt {step}"), |document| {
                if let Some(body) = document.get_mut(id) {
                    body.transform = translated(DVec3::new(step as f64, 0.0, 0.0));
                }
            });
        }

        let mut undone = 0;
        while document.undo().is_some() {
            undone += 1;
        }
        assert_eq!(undone, HISTORY_LIMIT);
    }

    #[test]
    fn transform_only_edits_are_detected_without_touching_the_mesh() {
        let mut document = Document::new();
        let id = document.add(block("a", 10.0));

        document.edit("verschieben", |document| {
            if let Some(body) = document.get_mut(id) {
                body.transform = translated(DVec3::new(5.0, 0.0, 0.0));
            }
        });

        assert!(document.can_undo());
        document.undo();
        assert_eq!(
            document.get(id).map(|body| body.transform),
            Some(DMat4::IDENTITY)
        );
    }

    #[test]
    fn placement_of_an_untouched_body_is_identity() {
        let body = block("a", 10.0);
        let placement = body.placement();

        assert_eq!(placement.translation, DVec3::ZERO);
        assert_eq!(placement.rotation_degrees, DVec3::ZERO);
        assert!((placement.scale - 1.0).abs() < 1e-12);
    }

    #[test]
    fn placement_round_trips_rotation_and_scale() {
        let mut body = block("a", 10.0);
        body.set_placement(Placement {
            translation: DVec3::new(10.0, -5.0, 2.5),
            rotation_degrees: DVec3::new(0.0, 0.0, 90.0),
            scale: 2.0,
        });

        let placement = body.placement();
        assert!((placement.translation - DVec3::new(10.0, -5.0, 2.5)).length() < 1e-12);
        assert!((placement.rotation_degrees.z - 90.0).abs() < 1e-9);
        assert!(placement.rotation_degrees.x.abs() < 1e-9);
        assert!((placement.scale - 2.0).abs() < 1e-12);

        // A cube of 10 scaled by two is 20 wide in world space.
        assert!((body.bounds().size().x - 20.0).abs() < 1e-9);
    }

    #[test]
    fn a_zero_scale_is_clamped_instead_of_collapsing_the_body() {
        let mut body = block("a", 10.0);
        body.set_placement(Placement {
            translation: DVec3::ZERO,
            rotation_degrees: DVec3::ZERO,
            scale: 0.0,
        });

        assert!((body.placement().scale - 1.0).abs() < 1e-12);
    }

    #[test]
    fn set_selection_keeps_only_existing_ids() {
        let mut document = Document::new();
        let a = document.add(block("a", 10.0));
        let b = document.add(block("b", 10.0));
        let gone = document.add(block("c", 10.0));
        document.remove(gone);

        document.set_selection([a, gone, b, a]);

        assert_eq!(document.selection().len(), 2);
        assert!(document.is_selected(a));
        assert!(document.is_selected(b));
    }

    #[test]
    fn clear_empties_the_document_and_the_selection() {
        let mut document = Document::new();
        let id = document.add(block("a", 10.0));
        document.select_only(id);

        document.clear();

        assert!(document.is_empty());
        assert!(document.selection().is_empty());
    }

    #[test]
    fn same_content_ignores_the_selection_but_sees_moves() {
        let mut document = Document::new();
        let id = document.add(block("a", 10.0));
        let saved = document.snapshot();

        document.select_only(id);
        assert!(saved.same_content(&document.snapshot()));

        document.edit("verschieben", |document| {
            if let Some(body) = document.get_mut(id) {
                body.transform = translated(DVec3::X);
            }
        });
        assert!(!saved.same_content(&document.snapshot()));

        document.undo();
        assert!(saved.same_content(&document.snapshot()));
    }
}
