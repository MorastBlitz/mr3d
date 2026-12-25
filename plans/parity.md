# Feature parity audit: Solid Builder vs. Microsoft 3D Builder

Scope of this audit: the macOS build, used offline. Every row was checked against
the source, not against intentions.

Legend

| Mark | Meaning |
|---|---|
| **Yes** | Implemented and covered by a test or by a verified manual run |
| **Partial** | Works, but with a narrower capability than 3D Builder |
| **No** | Not implemented |
| **Out of scope** | Deliberately excluded at the user's request |

Verified state at the time of writing: 182 tests green workspace-wide, `cargo
clippy --workspace --all-targets -- -D warnings` clean, the bundled application
launches and renders through Metal, and the offscreen screenshot shows all seven
primitives.

---

## 1. Files

| Capability | 3D Builder | Here | Notes |
|---|---|---|---|
| Import `.stl` | yes | **Yes** | Binary and ASCII, detected by length; corners welded |
| Import `.obj` | yes | **Yes** | One body per `o`/`g` group, negative indices, polygon fan triangulation |
| Import `.ply` | yes | **Yes** | ASCII and little-endian binary, header-driven, unknown elements skipped |
| Import `.3mf` | yes | **Yes** | Reads the ZIP model part, honours the declared unit and the build transforms |
| Import `.wrl` (VRML) | yes | **Yes** | `IndexedFaceSet` with inline `point`/`coordIndex`; metres to millimetres |
| Import `.gltf`/`.glb`, `.fbx`, `.dae`, `.3ds`, `.amf` | no | **No** | 3D Builder does not read these either |
| Export `.stl` | yes | **Yes** | Binary, one solid at a time |
| Export `.3mf`, `.obj`, `.ply` | yes | **Out of scope** | STL-only export by request |
| Project file (`.3dbuilder`) | yes | **No** | Scene is not persisted; only the geometry is |
| New empty scene | yes | **Yes** | "Neu" in the action bar, undoable; startup shows a demo cube and cylinder |
| Offline operation | yes | **Yes** | No network code and no network dependency anywhere in the tree |

## 2. Creating geometry

| Capability | 3D Builder | Here | Notes |
|---|---|---|---|
| Cube, cylinder, sphere | yes | **Yes** | In the tool rail |
| Cone, torus, pyramid, wedge | yes | **Yes** | In the tool rail; each primitive is asserted against its analytic volume |
| 2D sketch, extrude | yes | **No** | Planned |
| Text as 3D geometry | yes | **No** | Planned; needs glyph outline triangulation with holes |
| Import as a body | yes | **Yes** | Each object of a multi-object file becomes its own body |

## 3. Transforming

| Capability | 3D Builder | Here | Notes |
|---|---|---|---|
| Move with a handle | yes | **Yes** | Screen-space axis handles, 1 mm snap, one undo step per drag |
| Drag the body itself | yes | **Yes** | A primary drag that starts on a body slides the whole selection across the ground plane, snapped to 1 mm; a drag on empty space orbits the camera |
| Move numerically | yes | **Yes** | Inspector, in millimetres |
| Rotate | yes | **Partial** | Numeric XYZ Euler degrees only; no rotation rings |
| Scale | yes | **Partial** | Four corner handles on the selection box, uniform, snapped to 1 %; a group scales about its own centre. No non-uniform scale |
| Transform survives other edits | yes | **Yes** | `Body::placement` / `set_placement` compose translation, rotation and scale, so the gizmo cannot wipe a typed rotation |
| Duplicate | yes | **Yes** | Tool rail and `Cmd+D`; the copy is offset 10 mm so it cannot hide behind the original |
| Delete | yes | **Yes** | Tool rail and undoable |
| Per-body colour | yes | **Partial** | Stored on the body and rendered, but there is no colour picker in the UI |

## 4. Combining and cutting

| Capability | 3D Builder | Here | Notes |
|---|---|---|---|
| Union | yes | **Yes** | Manifold kernel, exact volumes asserted |
| Subtract | yes | **Yes** | Operand order is selection order |
| Intersect | yes | **Yes** | |
| Boolean on >2 bodies | yes | **Partial** | Exactly two bodies must be selected per operation |
| Boolean on imperfect input | silently repaired | **No** | Open or non-manifold operands are refused with a message instead of being repaired |
| Split with a plane | yes | **No** | Planned, needs cap generation |
| Emboss / deboss | yes | **No** | Planned |
| Hollow | yes | **Out of scope** | By request |
| Smoothen / simplify | yes | **No** | Planned |
| Voxel remesh | yes (as a repair path) | **No** | Planned |
| Auto-orient for printing | yes | **Out of scope** | By request |

## 5. Mesh repair

| Capability | 3D Builder | Here | Notes |
|---|---|---|---|
| Detect open and non-manifold meshes | implicit | **Yes** | `Mesh::topology_report`, reported in the status line after import |
| Fill holes | yes | **Yes** | "Reparieren" closes every boundary loop by ear clipping on the loop's own plane; a mesh with non-manifold edges is refused rather than guessed at |
| Unify flipped normals | yes | **Yes** | Alignment walks the triangle adjacency shell by shell and orients each shell outwards by its own volume |
| Weld shells | yes | **Yes** | Every importer welds with a 27-cell neighbour search |
| Self-intersection removal | yes | **No** | Planned |

## 6. Inspecting and viewing

| Capability | 3D Builder | Here | Notes |
|---|---|---|---|
| Orbit, pan, zoom | yes | **Yes** | Primary drag orbits, secondary/middle pans, wheel zooms |
| Frame all | yes | **Yes** | "Einpassen" |
| Shaded view with hard edges | yes | **Yes** | Crease-aware normals at 35° |
| Reference grid | yes | **Yes** | Fixed 10 mm spacing, no toggle |
| Wireframe | yes | **No** | Planned via an optional edge buffer |
| X-ray / transparency | yes | **No** | Planned |
| Hover highlight | yes | **No** | Planned with an asynchronous readback ring |
| Marquee selection | yes | **No** | Clicking and Shift-clicking only |
| Selection box with corner handles | yes | **Yes** | One box around the whole selection, drawn from the projected bounds; the corners resize it with the mouse |
| Orientation presets / view cube | yes | **No** | Planned |
| Measure distance, angle, volume | yes | **Partial** | Volume and area exist in `gb-core`; no UI tool |
| Unit switch (mm, cm, inch) | yes | **No** | Canonical unit is the millimetre; `Unit` and `MM_PER_INCH` exist but are not exposed |

## 7. Editing history

| Capability | 3D Builder | Here | Notes |
|---|---|---|---|
| Undo / redo | yes | **Yes** | 32 steps, `Cmd+Z` / `Cmd+Shift+Z`, one step per action and per drag |
| Description of the next undo step | no | **Yes** | Shown on the undo button |
| Delete / Backspace removes the selection | yes | **Yes** | `Escape` clears the selection |

## 8. Requested deviations (confirmed absent)

| Feature | Status |
|---|---|
| Print preparation | **Out of scope** — not implemented anywhere |
| Slicing | **Out of scope** — not implemented anywhere |
| Auto-orientation for printing | **Out of scope** — not implemented anywhere |
| Hollowing | **Out of scope** — not implemented anywhere |
| Online template search / model library | **Out of scope** — the binary makes no network calls |
| Export beyond STL | **Out of scope** — `gb-io` ships one writer |

## 9. Platform

| Capability | Here | Notes |
|---|---|---|
| macOS | **Yes** | `dist/make-bundle.sh` produces `Solid Builder.app` with icon and `Info.plist` |
| Windows, Linux | **No** | Deferred by request; the code has no macOS-only dependency except the bundle script |

---

## 10. The honest gap list

Ordered by how much it costs a user of 3D Builder, not by implementation effort:

1. **Repair is manual and partial.** "Reparieren" aligns the winding and closes
   holes, and end-to-end tests prove that both a torn and a flipped STL survive a
   boolean afterwards. But 3D Builder repairs automatically on import, and it
   also removes self-intersections, which is not implemented here.
2. **No split-by-plane, no emboss/deboss, no 3D text.** These are the three
   construction tools people reach for after booleans.
3. **Rotation has no handle.** It exists numerically, which is honest but
   slower than dragging a ring.
4. **Only two bodies per boolean**, so combining four bodies takes three
   gestures.
5. **No wireframe, X-ray or hover highlight**, which makes inspecting imported
   geometry harder than in 3D Builder.
6. **No scene persistence.** Closing the window loses the arrangement; only STL
   export survives, which bakes transforms into the geometry.
7. **No colour picker**, although colour is stored and rendered per body.

Nothing above is out of scope by the user's request; it is simply not built yet.
