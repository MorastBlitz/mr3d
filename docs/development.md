# Developer guide

English · [Deutsch](development.de.md) · [back to the overview](../README.md)

## Requirements

| | |
| --- | --- |
| Rust | The version is set in `rust-toolchain.toml`; `rustup` fetches it on the first build |
| CMake, Git, C++ compiler | For the Manifold geometry kernel, whose source is downloaded on the first build |
| Python 3 | Only for `dist/make-bundle.sh` and the app icon; on the Mac it comes with the Xcode command line tools |

## Commands

| Command | Effect |
| --- | --- |
| `cargo run -p gb-app` | Start the program |
| `cargo test --workspace --all-targets` | All tests |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lints |
| `cargo fmt --all -- --check` | Check the formatting |
| `sh dist/make-bundle.sh` | Create `dist/Mr.3D.app` for the processor of your own Mac |
| `scripts\windows-exe.ps1` | Create `dist\Mr.3D.exe` |
| `scripts\windows.ps1 test --workspace` | Any cargo command on Windows |
| `python3 dist/make_icon.py target.png` | Draw the app icon (1024 × 1024) |

`.github/workflows/ci.yml` runs the same tests, lints and formatting check on Linux, macOS and Windows.

If the source is on a network drive, send the build output to the local disk with your own `.cargo/config.toml`, which is not checked in:

```toml
[build]
target-dir = "/path/on/the/local/disk"
```

Two aids for checking the program:

- `mr3d --screenshot picture.bmp` draws a test scene without a window and checks that something is visible and can be clicked.
- The environment variable `MR3D_THEME=light` or `dark` forces the light or dark theme.

## Structure

Dependencies point in one direction only: the interface knows the document, but the document does not know the interface. The kernel runs
without a window and without files, so it can be tested on its own.

```mermaid
graph TD
    App[gb-app: window and tools] --> Doc[gb-doc: scene and undo]
    App --> View[gb-view: 3D view]
    App --> IO[gb-io: files, fonts, pictures]
    App --> Kernel[gb-kernel: geometry]
    Kernel --> Manifold[gb-manifold: connection to Manifold]
    Doc --> Core[gb-core: meshes, units, errors]
    View --> Core
    IO --> Core
    Manifold --> Core
```

| Crate | Task | Important files |
| --- | --- | --- |
| `gb-core` | Triangle mesh, units, error type, cancellation | `mesh.rs`, `units.rs`, `progress.rs` |
| `gb-manifold` | The only place with `unsafe`: calls into the C++ kernel | `lib.rs` |
| `gb-kernel` | Basic shapes and every tool that changes geometry | `csg.rs`, `edit.rs`, `emboss.rs`, `relief.rs`, `repair.rs` |
| `gb-io` | Reading and writing, fonts, pictures | `threemf.rs`, `stl.rs`, `obj.rs`, `ply.rs`, `vrml.rs`, `font.rs` |
| `gb-doc` | Objects, selection, groups, undo, snapping, measuring points | `lib.rs`, `snap.rs`, `measure.rs` |
| `gb-view` | Drawing with wgpu, camera, picking | `renderer.rs`, `camera.rs` |
| `gb-app` | Interface | `chrome.rs` (bars), `drag.rs` and `gizmo.rs` (handles), `edit.rs` and `stamp.rs` (tool windows), `files.rs` |

## Rules in the code

- Internally it is always millimetres, Z up, right-handed, `f64`. Conversion happens only when reading and writing files and for display.
- Combining tools accept only closed meshes and otherwise report an error instead of guessing.
- Longer computations run in their own thread (`start` in `edit.rs`). The result is used only if the scene has not changed in the meantime.
- Every change goes through `Document::edit` or `Document::commit`, which makes it one undo step.
- Files are first written next to the target and then replace it in one step, so that a half-written file is never left behind.

## Project format

A project is an ordinary 3MF file that other programs can open too. The program recognises its own files by
`<metadata name="Application">`: "Mr.3D", or "Solid Builder" for projects from before the renaming. Groups are stored in the attribute
`sb:group` with the namespace `urn:solid-builder`. That name stays on purpose, to keep the format stable.

## Adding a tool

1. Write the computation as a function in `gb-kernel`: mesh in, `Result<Mesh>` out, with tests for volume and closedness.
2. In `crates/gb-app/src/edit.rs`, add a variant to `Tool`, with its title, the call in `run` and the fields in the window.
3. In `crates/gb-app/src/chrome.rs`, add the button to the right tab, and its icon in `icons.rs`.

## Distributing

The bundle is only signed ad hoc, that is, without a developer certificate and without notarisation by Apple. On your own Mac this makes no
difference. macOS blocks a downloaded copy on the first start; it can be allowed under System Settings > Privacy & Security.

`make-bundle.sh` also runs `dist/third_party_licenses.py`, which puts the license texts of all built-in libraries into the app under
`Contents/Resources/Licenses`. It stops when it finds no text for a library. The Windows program does not have this yet; add the texts
before passing it on.

To pack the app for a release:

```sh
ditto -c -k --keepParent "dist/Mr.3D.app" Mr.3D-0.1.0-macos-arm64.zip
```

The folders `plans/` and `docs/superpowers/` contain drafts from the early days. Some of what they describe was only planned and some is outdated;
this page is what counts.
