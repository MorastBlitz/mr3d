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

pub mod measure;
pub mod snap;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gb_core::{Aabb, DMat3, DMat4, DQuat, DVec3, EntityId, EulerRot, Mesh};

/// A group number no other group in this run has.
pub fn new_group() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// One solid in the document.
#[derive(Clone, Debug)]
pub struct Body {
    pub id: EntityId,
    pub name: String,
    pub mesh: Arc<Mesh>,
    /// Placement in world space. Identity until the user moves it.
    pub transform: DMat4,
    pub color: [f32; 3],
    /// Bodies with the same number are selected and moved together.
    pub group: Option<u64>,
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
            group: None,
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
    /// scale, with the scale along the body's own axes, so the decomposition is
    /// exact here. A matrix with shear would not round-trip, which is why the
    /// UI never produces one.
    pub fn placement(&self) -> Placement {
        let linear = DMat3::from_mat4(self.transform);
        let scale = DVec3::new(
            linear.x_axis.length(),
            linear.y_axis.length(),
            linear.z_axis.length(),
        );

        let rotation_degrees = if scale.min_element() > 0.0 {
            let rotation = DQuat::from_mat3(&DMat3::from_cols(
                linear.x_axis / scale.x,
                linear.y_axis / scale.y,
                linear.z_axis / scale.z,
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
        // A zero or negative factor would collapse or mirror the body.
        let valid = |factor: f64| if factor > 0.0 { factor } else { 1.0 };
        let scale = DVec3::new(
            valid(placement.scale.x),
            valid(placement.scale.y),
            valid(placement.scale.z),
        );

        self.transform = DMat4::from_scale_rotation_translation(
            scale,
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
    /// Factor along each of the body's own axes; `1.0` is the imported size.
    pub scale: DVec3,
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
                    && left.group == right.group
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

    /// The ids that belong together with `id`, itself included.
    fn group_of(&self, id: EntityId) -> Vec<EntityId> {
        match self.get(id).and_then(|body| body.group) {
            Some(group) => self
                .bodies
                .iter()
                .filter(|body| body.group == Some(group))
                .map(|body| body.id)
                .collect(),
            None => vec![id],
        }
    }

    /// What a click on a body does: select its group, or with `additive` add
    /// the group to the selection or take it out again.
    pub fn click(&mut self, id: EntityId, additive: bool) {
        let group = self.group_of(id);
        if !additive {
            self.set_selection(group);
        } else if self.is_selected(id) {
            self.selection.retain(|selected| !group.contains(selected));
        } else {
            for member in group {
                if !self.selection.contains(&member) {
                    self.selection.push(member);
                }
            }
        }
    }

    pub fn select_all(&mut self) {
        self.selection = self.bodies.iter().map(|body| body.id).collect();
    }

    pub fn invert_selection(&mut self) {
        self.selection = self
            .bodies
            .iter()
            .map(|body| body.id)
            .filter(|id| !self.selection.contains(id))
            .collect();
    }

    /// Makes the selected bodies one group; fewer than two stay as they are.
    pub fn group_selection(&mut self) {
        if self.selection.len() < 2 {
            return;
        }
        let group = Some(new_group());
        for body in &mut self.bodies {
            if self.selection.contains(&body.id) {
                body.group = group;
            }
        }
    }

    pub fn ungroup_selection(&mut self) {
        for body in &mut self.bodies {
            if self.selection.contains(&body.id) {
                body.group = None;
            }
        }
    }

    /// Inserts copies and selects them. Groups among the copies stay groups,
    /// but new ones, so the copies do not stick to their originals.
    pub fn paste(&mut self, bodies: &[Body]) -> Vec<EntityId> {
        let mut groups: Vec<(u64, u64)> = Vec::new();
        let mut ids = Vec::with_capacity(bodies.len());
        for source in bodies {
            let mut copy = source.clone();
            copy.id = EntityId::next();
            copy.group =
                source
                    .group
                    .map(|old| match groups.iter().find(|(known, _)| *known == old) {
                        Some((_, fresh)) => *fresh,
                        None => {
                            let fresh = new_group();
                            groups.push((old, fresh));
                            fresh
                        }
                    });
            ids.push(self.add(copy));
        }
        self.selection = ids.clone();
        ids
    }

    /// Puts the selection on the ground plane. Every group, and every body
    /// outside a group, comes down (or up) on its own.
    pub fn settle_selection(&mut self) {
        let mut done: Vec<EntityId> = Vec::new();
        for id in self.selection.clone() {
            if done.contains(&id) {
                continue;
            }
            let members: Vec<EntityId> = self
                .group_of(id)
                .into_iter()
                .filter(|member| self.selection.contains(member))
                .collect();
            let low = members
                .iter()
                .filter_map(|member| self.get(*member))
                .filter(|body| !body.mesh.is_empty())
                .map(|body| body.bounds().min.z)
                .fold(f64::INFINITY, f64::min);
            if low.is_finite() {
                let drop = DMat4::from_translation(DVec3::new(0.0, 0.0, -low));
                for member in &members {
                    if let Some(body) = self.get_mut(*member) {
                        body.transform = drop * body.transform;
                    }
                }
            }
            done.extend(members);
        }
    }

    /// Mirrors the selection across the middle of its bounds; `axis` is 0, 1
    /// or 2 for X, Y or Z.
    ///
    /// The geometry itself is mirrored, along the body's own axis, so that the
    /// transform stays rotation and positive scale. A negative scale would turn
    /// the surface inside out and could not be edited as numbers.
    pub fn mirror_selection(&mut self, axis: usize) {
        let Some(bounds) = self
            .selected_bodies()
            .iter()
            .map(|body| body.bounds())
            .filter(|bounds| !bounds.is_empty())
            .reduce(Aabb::union)
        else {
            return;
        };
        let mut factors = DVec3::ONE;
        factors[axis.min(2)] = -1.0;
        let flip = DMat4::from_scale(factors);
        let centre = bounds.center();
        let mirror = DMat4::from_translation(centre) * flip * DMat4::from_translation(-centre);

        let selection = self.selection.clone();
        for body in &mut self.bodies {
            if !selection.contains(&body.id) {
                continue;
            }
            let positions = body
                .mesh
                .positions()
                .iter()
                .map(|position| flip.transform_point3(*position))
                .collect();
            let triangles = body
                .mesh
                .triangles()
                .iter()
                .map(|[a, b, c]| [*a, *c, *b])
                .collect();
            if let Ok(mesh) = Mesh::new(positions, triangles) {
                body.mesh = Arc::new(mesh);
                body.transform = mirror * body.transform * flip;
            }
        }
    }

    /// Gives a body new geometry in world coordinates. It keeps its identity;
    /// further meshes become bodies beside it, and without any it is removed.
    /// Returns the ids that now hold the result.
    pub fn replace(&mut self, id: EntityId, meshes: Vec<Mesh>) -> Vec<EntityId> {
        let Some(old) = self.get(id).cloned() else {
            return Vec::new();
        };
        let mut ids = Vec::new();
        for mesh in meshes.into_iter().filter(|mesh| !mesh.is_empty()) {
            // Around its own origin, so the position stays an editable number.
            let centre = mesh.bounds().center();
            let mesh = Arc::new(mesh.transformed(DMat4::from_translation(-centre)));
            let transform = DMat4::from_translation(centre);
            if ids.is_empty() {
                if let Some(body) = self.get_mut(id) {
                    body.mesh = mesh;
                    body.transform = transform;
                }
                ids.push(id);
            } else {
                let mut body = old.clone();
                body.id = EntityId::next();
                body.name = format!("{} {}", old.name, ids.len() + 1);
                body.mesh = mesh;
                body.transform = transform;
                ids.push(self.add(body));
            }
        }
        if ids.is_empty() {
            self.remove(id);
        }
        ids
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
        assert!((placement.scale - DVec3::ONE).length() < 1e-12);
    }

    #[test]
    fn placement_round_trips_rotation_and_scale() {
        let mut body = block("a", 10.0);
        body.set_placement(Placement {
            translation: DVec3::new(10.0, -5.0, 2.5),
            rotation_degrees: DVec3::new(0.0, 0.0, 90.0),
            scale: DVec3::splat(2.0),
        });

        let placement = body.placement();
        assert!((placement.translation - DVec3::new(10.0, -5.0, 2.5)).length() < 1e-12);
        assert!((placement.rotation_degrees.z - 90.0).abs() < 1e-9);
        assert!(placement.rotation_degrees.x.abs() < 1e-9);
        assert!((placement.scale - DVec3::splat(2.0)).length() < 1e-12);

        // A cube of 10 scaled by two is 20 wide in world space.
        assert!((body.bounds().size().x - 20.0).abs() < 1e-9);
    }

    #[test]
    fn a_zero_scale_is_clamped_instead_of_collapsing_the_body() {
        let mut body = block("a", 10.0);
        body.set_placement(Placement {
            translation: DVec3::ZERO,
            rotation_degrees: DVec3::ZERO,
            scale: DVec3::ZERO,
        });

        assert!((body.placement().scale - DVec3::ONE).length() < 1e-12);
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

    #[test]
    fn scale_per_axis_round_trips_on_a_rotated_body() {
        let mut body = block("a", 10.0);
        let wanted = Placement {
            translation: DVec3::new(1.0, 2.0, 3.0),
            rotation_degrees: DVec3::new(10.0, 20.0, 30.0),
            scale: DVec3::new(2.0, 0.5, 3.0),
        };
        body.set_placement(wanted);
        let found = body.placement();

        assert!((found.scale - wanted.scale).length() < 1e-9);
        assert!((found.rotation_degrees - wanted.rotation_degrees).length() < 1e-9);
        // No shear: the local axes stay at right angles.
        let x = body.transform.x_axis.truncate();
        let y = body.transform.y_axis.truncate();
        assert!(x.dot(y).abs() < 1e-9);
    }

    fn three() -> (Document, [EntityId; 3]) {
        let mut document = Document::new();
        let ids = ["a", "b", "c"].map(|name| document.add(block(name, 10.0)));
        (document, ids)
    }

    #[test]
    fn clicking_a_group_member_selects_the_whole_group() {
        let (mut document, [a, b, c]) = three();
        document.set_selection([a, b]);
        document.group_selection();

        document.click(b, false);
        assert_eq!(document.selection().len(), 2);
        document.click(c, true);
        assert_eq!(document.selection().len(), 3);
        document.click(a, true);
        assert_eq!(document.selection(), &[c]);

        document.click(a, false);
        document.ungroup_selection();
        document.click(a, false);
        assert_eq!(document.selection(), &[a]);
    }

    #[test]
    fn a_group_needs_two_objects() {
        let (mut document, [a, ..]) = three();
        document.select_only(a);
        document.group_selection();
        assert_eq!(document.get(a).and_then(|body| body.group), None);
    }

    #[test]
    fn select_all_and_invert() {
        let (mut document, [a, b, c]) = three();
        document.select_all();
        assert_eq!(document.selection().len(), 3);
        document.set_selection([a]);
        document.invert_selection();
        assert_eq!(document.selection(), &[b, c]);
    }

    #[test]
    fn pasted_bodies_are_new_and_form_their_own_group() {
        let (mut document, [a, b, _]) = three();
        document.set_selection([a, b]);
        document.group_selection();
        let copied: Vec<Body> = document.selected_bodies().into_iter().cloned().collect();

        let pasted = document.paste(&copied);

        assert_eq!(document.bodies().len(), 5);
        assert_eq!(document.selection(), pasted.as_slice());
        assert!(!pasted.contains(&a));
        let old = document.get(a).and_then(|body| body.group);
        let new = document.get(pasted[0]).and_then(|body| body.group);
        assert!(new.is_some() && new != old);
        assert_eq!(new, document.get(pasted[1]).and_then(|body| body.group));
    }

    fn shifted(name: &str, x: f64, z: f64) -> Body {
        block(name, 10.0).with_transform(DMat4::from_translation(DVec3::new(x, 0.0, z)))
    }

    #[test]
    fn settling_drops_each_body_but_keeps_a_group_together() {
        let mut document = Document::new();
        let a = document.add(shifted("a", 0.0, 20.0));
        let b = document.add(shifted("b", 20.0, 50.0));
        let c = document.add(shifted("c", 40.0, -7.0));

        document.set_selection([a, b]);
        document.group_selection();
        document.set_selection([a, b, c]);
        document.settle_selection();

        let low = |id| document.get(id).expect("body").bounds().min.z;
        assert!(low(a).abs() < 1e-9);
        assert!((low(b) - 30.0).abs() < 1e-9, "keeps its height above a");
        assert!(low(c).abs() < 1e-9);
    }

    #[test]
    fn mirroring_flips_shape_and_position_without_negative_scale() {
        // A wedge is not symmetric, so a mirror is visible.
        let wedge = gb_kernel::wedge(DVec3::new(30.0, 20.0, 10.0));
        let mut document = Document::new();
        let mut body = Body::new("Keil", wedge);
        body.set_placement(Placement {
            translation: DVec3::new(5.0, 6.0, 7.0),
            rotation_degrees: DVec3::new(10.0, 20.0, 30.0),
            scale: DVec3::new(2.0, 1.0, 1.0),
        });
        let id = document.add(body);
        let other = document.add(shifted("b", 100.0, 0.0));
        document.set_selection([id, other]);

        let before = document.get(id).expect("body").world_mesh();
        let bounds = document
            .selected_bodies()
            .iter()
            .map(|body| body.bounds())
            .reduce(gb_core::Aabb::union)
            .expect("two bodies");
        document.mirror_selection(0);

        let body = document.get(id).expect("body");
        let after = body.world_mesh();
        let centre = bounds.center().x;
        for point in before.positions() {
            let wanted = DVec3::new(2.0 * centre - point.x, point.y, point.z);
            assert!(
                after
                    .positions()
                    .iter()
                    .any(|p| (*p - wanted).length() < 1e-6),
                "{wanted} missing"
            );
        }
        // Still right side out, and still an ordinary placement.
        assert!((after.signed_volume() - before.signed_volume()).abs() < 1e-6);
        assert!(body.transform.determinant() > 0.0);
        let mut rebuilt = body.clone();
        rebuilt.set_placement(body.placement());
        assert!(rebuilt.transform.abs_diff_eq(body.transform, 1e-9));
    }

    #[test]
    fn replacing_keeps_identity_and_places_the_new_geometry() {
        let mut document = Document::new();
        let mut body = block("a", 10.0);
        body.group = Some(new_group());
        let group = body.group;
        let id = document.add(body);
        let far = |x: f64| {
            gb_kernel::cube(DVec3::splat(2.0))
                .transformed(DMat4::from_translation(DVec3::new(x, 0.0, 0.0)))
        };

        let ids = document.replace(id, vec![far(5.0), Mesh::empty(), far(9.0)]);

        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], id);
        let first = document.get(id).expect("kept");
        assert_eq!((first.name.as_str(), first.group), ("a", group));
        assert!((first.placement().translation.x - 5.0).abs() < 1e-9);
        let second = document.get(ids[1]).expect("added");
        assert_eq!((second.name.as_str(), second.group), ("a 2", group));
        assert!((second.bounds().center().x - 9.0).abs() < 1e-9);

        assert!(document.replace(id, Vec::new()).is_empty());
        assert!(document.get(id).is_none());
    }
}
