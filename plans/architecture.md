# Solid Builder — Architecture & Phase Plan

A cross-platform (Windows, Linux, macOS) reconstruction of Microsoft 3D Builder:
a consumer-faced **solid modeller** for triangle meshes with CSG, repair, surface
detail, and print preparation. Full parity target, delivered in phases.

## 1. Why Rust and not Go

Both languages can host the app. The decision is driven by three things:

| Criterion | Rust | Go |
|---|---|---|
| CSG kernel binding | `manifold-csg-sys` (vendored C++), no GC interaction | `cgo` call overhead per vertex batch, GC + C++ memory interop friction |
| GPU viewport | `wgpu` is first-party mature, shader hot-reload, all three backends | Gio/Fyne are 2D-first; custom 3D needs raw GL with weak abstractions |
| Geometry hot loops | SIMD-friendly, no bounds checks in inner loops, `rayon` parallel iterators | escapes to unsafe pointer math or becomes 3x slower |
| Packaging | one binary, static C++ link, MSI/app/AppImage fine | one binary, but cgo static C++ linking is the weakest cross-compile path |

Go's advantage is compile speed and simplicity for the app shell — real, but it
does not touch the part of this project that is actually hard. **Rust chosen.**
The kernel sits behind the `SolidKernel` trait, so a future pure-Rust B-rep
(`truck`, `fornjot`) or a Go frontend can be swapped in without touching `gb-doc`.

## 2. Layering

Strict direction of dependencies: UI knows document, document knows kernel, never
the reverse. The kernel is headless and unit-testable without a window.

```mermaid
graph TD
    App[gb-app egui desktop shell] --> Doc[gb-doc scene and undo]
    App --> View[gb-view wgpu viewport]
    App --> Text[gb-text glyph extrusion]
    App --> Print[gb-print preparation]
    View --> Doc
    Doc --> Kernel[gb-kernel solid modelling]
    Doc --> IO[gb-io file formats]
    Text --> Kernel
    Print --> Kernel
    Kernel --> Manifold[Manifold C++ CSG core]
    Kernel --> Remesh[voxel remesh and repair]
    Plugin[gb-plugin wasm sandbox] --> Doc
    Plugin --> Kernel
```

| Layer | Responsibility | Must not do |
|---|---|---|
| `gb-core` | math (f64 3D), ids, units (mm canonical), error type, progress/cancel token | own state |
| `gb-kernel` | half-edge mesh, CSG, repair, remesh, smoothing, simplify, cut, shell, mass properties | touch files or GPU |
| `gb-io` | STL, OBJ, PLY, 3MF, project format; unit conversion; import diagnostics | apply edits to the document |
| `gb-doc` | scene graph, entity transforms, selection, command pattern, undo stack | block on long geometry work |
| `gb-view` | wgpu renderer, camera, picking, gizmos, overlays | mutate geometry |
| `gb-text` | font outlines, triangulation with holes, emboss projection | know about the UI |
| `gb-print` | orientation, split, hollow, wall checks, profiles, pre-flight report | render |
| `gb-plugin` | wasm component host, manifests, capability permissions, operator registry | hold a lifetime into the document |
| `gb-app` | egui shell, tools, panels, shortcuts, settings, telemetry opt-in | contain geometry algorithms |

## 3. Crate layout

```
3d_builder/
├── Cargo.toml                 # workspace, resolver 3, edition 2024
├── rust-toolchain.toml
├── crates/
│   ├── gb-core/               # math, ids, units, errors, progress
│   ├── gb-kernel/             # mesh + all geometry operators
│   ├── gb-manifold/           # thin, safe FFI wrapper over the C++ kernel
│   ├── gb-io/                 # importers/exporters + project format
│   ├── gb-doc/                # scene, selection, commands, undo
│   ├── gb-view/               # wgpu renderer, picking, gizmos
│   ├── gb-text/               # fonts -> contours -> meshes -> emboss
│   ├── gb-print/              # print preparation and checks
│   ├── gb-plugin/             # wasm plugin host
│   └── gb-app/                # binary: solid-builder
├── assets/                    # icons, profiles, test meshes
├── plans/
└── .github/workflows/         # 3-OS matrix
```

Key crates: `wgpu`, `egui`/`eframe`, `glam` (f64), `thiserror`, `rayon`, `bvh`,
`ttf-parser` or `ab_glyph`, `lyon` or `earcutr`, `zip`, `serde` + `postcard`/`rkyv`,
`wasmtime` + `wit-bindgen`, `manifold-csg-sys` (vendored C++ CSG kernel),
`proptest`, `criterion`.

### Build requirements for the kernel

`manifold-csg-sys` pins upstream manifold `v3.5.3`, clones it during its build
script and compiles it with CMake. Consequences to plan around:

- A cold build needs `git`, `cmake` and a C++ compiler, plus network access.
  Contributors with an air-gapped setup need a pre-warmed sccache or a vendored
  source cache; this is the accepted cost of not maintaining our own CMake glue
  for three platforms.
- The C++ compile dominates cold build time, so CI caches `target/` per OS.
- `gb-manifold` stays the only crate containing `unsafe`: it converts
  [`Mesh`](../crates/gb-core/src/mesh.rs) to and from `MeshGL64`, owns every
  kernel handle through a `Drop` guard, and maps kernel status codes to
  [`GbError`](../crates/gb-core/src/error.rs).

## 4. Threading and interaction model

All geometry operations are submitted to a worker pool as cancellable jobs. The
UI never blocks; document mutation happens only on commit of a completed job, so
an aborted boolean leaves the scene untouched.

```mermaid
sequenceDiagram
    participant U as User
    participant A as gb-app
    participant D as gb-doc
    participant W as Worker pool
    participant K as gb-kernel
    U->>A: press Subtract
    A->>D: validate operands and build command
    D->>W: submit BooleanJob with cancel token
    W->>K: manifold boolean on evaluated meshes
    K-->>W: result mesh and mass properties
    W->>D: commit reversible command
    D-->>A: scene changed event
    A->>A: re-upload changed buffers only
```

## 5. Undo model

Commands are reversible diffs, not full scene snapshots. A command stores the
pre-images of only the meshes it touched; unchanged meshes are `Arc`-shared.
Eviction by memory budget (default 512 MB) drops the oldest entries and
coalesces consecutive transform commands into one gizmo-drag undo step.

## 6. Plugin architecture

Two tiers, both registered against the same `Operator` trait:

1. **Built-in operators** — plain Rust in `gb-kernel`/`gb-print`, statically linked.
2. **Third-party plugins** — WebAssembly components run in `wasmtime`, sandboxed,
   with a `plugin.toml` manifest declaring name, version, the operators it
   provides, and required capabilities (`read-mesh`, `write-mesh`, `read-scene`,
   `filesystem`, `dialog`, `gpu`). Host passes mesh data over the component ABI;
   a plugin can never receive raw pointers or block the UI.

Rationale: native dylib plugins would break the one-binary-per-OS promise and
make sandboxing impossible. Wasm gives deterministic cross-OS behaviour, a
capability security model, and safe crash containment.

## 7. Phases

```mermaid
graph LR
    P0[Phase 0 Foundation and spikes] --> P1[Phase 1 Solid modelling MVP]
    P1 --> P2[Phase 2 Inspection repair and remesh]
    P2 --> P3[Phase 3 Surface detail and text]
    P3 --> P4[Phase 4 Print preparation]
    P4 --> P5[Phase 5 Plugins and scripting]
    P5 --> P6[Phase 6 Hardening and release]
```

| Phase | Exit criterion |
|---|---|
| 0 | Three spikes green: kernel FFI on 3 OS, 1M-triangle viewport at 60 fps, packaging triple from CI |
| 1 | Import an STL, add a cylinder, subtract it, undo, export a watertight 3MF |
| 2 | Import a broken scan, see diagnostics, repair it to watertight, remesh and smooth it |
| 3 | Extrude 2D text, emboss it onto a curved surface, measure the result |
| 4 | Auto-orient for printing, hollow to 2 mm walls with drainage holes, pass pre-flight |
| 5 | Load a third-party wasm plugin providing a new operator, with capabilities enforced |
| 6 | Signed, notarised builds on all three OS with crash reporting and documentation |

## 8. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| Manifold C++ build across 3 toolchains | blocks everything | Phase 0 spike per OS; CI matrix runs the spike on every push; sccache for cold-build cost |
| Float robustness in CSG on degenerate input | corrupt geometry | validate operands first, quantise to kernel epsilon, property-based invariant tests |
| egui immediate-mode cost on huge scenes | UI lag | draw only visible meshes, LOD + frustum cull, GPU-side instancing |
| Watertightness lost after repair/remesh | exports rejected by slicers | every operator asserts manifold-and-closed before returning |
| Emboss on high-curvature surfaces | ugly text | raycast projection with adaptive subdivision and normal-aligned offset |
| Hollowing thin or self-intersecting walls | invalid shell | offset-surface voxel method plus intersection culling and thickness report |
| Undo memory blowup on dense meshes | OOM | Arc sharing, diff-based commands, budget eviction |

## 9. Explicit non-goals

- No parametric feature tree or NURBS B-rep authoring (that is CAD, not 3D Builder).
- No slicing engine / G-code generation — only printability pre-flight and 3MF plate export.
- No cloud model library or accounts in the core plan; it is a separable service.
- No mobile or web targets in the phased plan, though the wasm plugin boundary keeps the door open.

## 10. Phase 0 measurements (macOS arm64: Apple M4, Metal backend)

Measured with `spikes/viewport --headless`. Every frame is synchronised with
`poll(Wait)`, so the numbers include GPU execution rather than only submission.

| Load | Triangles | Resolution | Median frame | p95 | Throughput |
|---|---|---|---|---|---|
| target | 1,048,576 | 1600x900 | 1.36 ms (736 fps) | 1.63 ms | 0.77 G tris/s |
| 4x target | 4,194,304 | 1600x900 | 3.01 ms (332 fps) | 3.09 ms | 1.39 G tris/s |

Consequences for the architecture:

- **The viewport is not the bottleneck.** At four times the intended load there
  is still an elevenfold margin against the 16.7 ms frame budget of 60 fps. Only
  egui's own CPU cost can plausibly threaten interactivity, and that is measured
  in the interactive mode, not inferred.
- **The scene renders offscreen into its own color and depth targets and is
  handed to egui as a native texture.** This is structural, not a performance
  workaround: `egui_wgpu::CallbackTrait::paint` draws into egui's own render
  pass, which has no depth attachment, so depth-tested geometry cannot go there
  at all. Render-to-texture additionally provides the ID buffer for GPU picking
  and decouples viewport resolution from window size.
- Vertex data is interleaved `f32` position plus normal at 24 bytes per vertex.
  The kernel's `f64` meshes are converted to `f32` only at the render boundary.

Verification caveat: the headless mode produced these numbers. The interactive
window mode compiles and shares the same renderer, but its egui texture
registration path has not yet been run.
