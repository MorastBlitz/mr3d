# Mr.3D

[![License: MIT or Apache 2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue)](#license)

English · [Deutsch](README.de.md)

<img src="crates/gb-app/assets/icon.png" width="128" align="right" alt="App icon: a blue cube with a top hat and a moustache">

A small, fast 3D modeller for macOS and Windows: put together simple shapes, cut, hollow and emboss them, repair downloaded models,
and export the result as STL. It is modelled on what Microsoft 3D Builder could do, written from scratch in Rust, and works entirely
offline.

<img src="docs/images/hero.jpg" width="100%" alt="Screenshot of Mr.3D: a rounded cube with three bores is selected and shows its move arrows, next to a ring, a hexagon, a cone and a block with the raised text Mr.3D">

**Independent project**, not affiliated with or endorsed by Microsoft. It contains no code, icons or texts from 3D Builder.
**The interface is in German**; the [manual](docs/manual.md) translates every label.

## What you need

| | |
| --- | --- |
| **Mac** | Apple silicon (M1 or later). The app is built for macOS 11 or later, but has only been tried on an M4 with macOS 27. |
| **Windows** | No download yet, but it can be built from the same source, see [below](#windows). |
| **Linux** | Not tried yet. |
| **Disk space** | About 17 MB. Building it yourself takes about 1.5 GB. |

## Download and start (macOS)

1. Download the ZIP file from the [latest release](https://github.com/MorastBlitz/mr3d/releases/latest) and unpack it with a double-click.
2. Move `Mr.3D.app` to the Applications folder and open it.
3. macOS blocks the first start, because the app is not notarised by Apple. Open System Settings > Privacy & Security, scroll down
   to the message about Mr.3D and click "Open Anyway". This is only needed once.

If you prefer not to do that, build the app yourself; then macOS does not ask.

## Building it yourself

### macOS

1. Install the tools. CMake is easiest with [Homebrew](https://brew.sh), Rust with [rustup](https://rustup.rs):

   ```sh
   xcode-select --install
   brew install cmake
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

2. Get the source code and create the app:

   ```sh
   git clone https://github.com/MorastBlitz/mr3d && cd mr3d
   sh dist/make-bundle.sh
   ```

3. Open `dist/Mr.3D.app`. You can move it anywhere, for example to the Applications folder.

Apart from these tools you need nothing. The first build downloads the libraries and compiles the geometry kernel, so it needs an
internet connection.

### Windows

Install [Rust](https://rustup.rs), [CMake](https://cmake.org/download/), [Git](https://git-scm.com) and the Visual Studio C++ Build
Tools, get the source code the same way and run this in its folder in PowerShell. The result is `dist\Mr.3D.exe`.

```powershell
scripts\windows-exe.ps1
```

## What it can do

- **Nine basic shapes**: cube, cylinder, pyramid, cone, sphere, wedge, ring, hexagon, tetrahedron
- **Combine** any number of objects: unite, intersect, subtract
- **Split** along a plane you can move and tilt, **hollow** to a wall thickness, **extrude down** to the floor
- **Smooth** and **simplify** meshes
- **Emboss** text in any installed font, 14 ready-made shapes or a picture, raised or engraved, flat or wrapped around cylinders and spheres
- **Relief** from a picture (PNG, JPEG, BMP)
- **Move, turn and scale** with handles or exact numbers, in millimetres, centimetres or inches
- **Snapping**: an object dragged close to another one jumps flush against it and lines up with its edges
- **Measure** between two points, with snapping to corners and edges
- **Repair** models with holes or turned faces, offered automatically when you open one
- Groups, copy and paste, mirroring, 32 undo steps
- Wireframe and X-ray view, shadows and reflections; light or dark, following the system

| Embossing on a cylinder | Splitting along a tilted plane |
| --- | --- |
| <img src="docs/images/emboss.jpg" width="400" alt="The emboss window with text, font, projection, height and depth; the outline of the text Mr.3D lies around a blue cylinder"> | <img src="docs/images/split.jpg" width="400" alt="The split window with distance, tilt and the choice of which half to keep; an orange plane cuts through the object"> |
| **Turning with rings** | **X-ray view of a hollow cube** |
| <img src="docs/images/rotate.jpg" width="400" alt="A flat block with an engraved star and three coloured rotation rings"> | <img src="docs/images/xray.jpg" width="400" alt="Transparent view: inside the cube its inner wall is visible, next to it a transparent ring"> |

<details>
<summary>The same scene in the light theme</summary>

<img src="docs/images/light.jpg" width="100%" alt="The scene from the first picture in the light theme, with clearly visible shadows and reflections">

</details>

## Files

| Format | Open | Save | Notes |
| --- | --- | --- | --- |
| 3MF | yes | as project | A project keeps objects, positions and groups apart |
| STL | yes | export | Text and binary are read, binary is written |
| OBJ, PLY, WRL | yes | no | Geometry only, no colours or textures |

## Controls

| Action | Mac | Windows |
| --- | --- | --- |
| Select, add to selection | Click, Shift-click | Click, Shift-click |
| Move an object | Drag it | Drag it |
| Turn, shift, zoom the view | Drag empty space, right-drag, wheel | the same |
| Drag without snapping | Hold ⌥ | Hold Alt |
| Undo, redo | ⌘Z, ⇧⌘Z | Ctrl+Z, Ctrl+Shift+Z |
| Duplicate, delete | ⌘D, ⌫ | Ctrl+D, Del |

Everything else is in the [manual](docs/manual.md).

## Status

Version 0.1.0. All features listed here work and the geometry is covered by automated tests, but the program is young and has seen
little everyday use. Save often. Not included: colours and textures, print preparation and slicing, online libraries, and the removal
of self-intersections when repairing.

## How it works

The program is split into small Rust crates. Geometry is computed by the [Manifold](https://github.com/elalish/manifold) kernel, the
picture is drawn with wgpu (Metal on the Mac), the interface with egui.

| Folder | Contents |
| --- | --- |
| `crates/gb-app` | Window, tools, mouse and keyboard |
| `crates/gb-doc` | Objects, selection, groups, undo, snapping |
| `crates/gb-kernel` | Shapes, combining, splitting, hollowing, embossing, repairing |
| `crates/gb-manifold` | Connection to the Manifold kernel |
| `crates/gb-io` | File formats, fonts, pictures |
| `crates/gb-view` | 3D view |
| `crates/gb-core` | Shared basics: meshes, units, errors |
| `dist/`, `scripts/` | Packaging for macOS and Windows |

More on this in the [developer guide](docs/development.md).

## Credits

- [Manifold](https://github.com/elalish/manifold) by Emmett Lalish and contributors (Apache 2.0) computes the solids, connected through [manifold-csg](https://github.com/zmerlynn/manifold-csg) (MIT or Apache 2.0).
- [egui](https://github.com/emilk/egui) and [wgpu](https://github.com/gfx-rs/wgpu) (both MIT or Apache 2.0) draw the interface and the 3D view.
- [rfd](https://github.com/PolyMeilex/rfd), [quick-xml](https://github.com/tafia/quick-xml), [zip](https://github.com/zip-rs/zip2) (all MIT), [ttf-parser](https://github.com/harfbuzz/ttf-parser), [image](https://github.com/image-rs/image) and [glam](https://github.com/bitshifter/glam-rs) (all MIT or Apache 2.0) take care of dialogs, files, fonts, pictures and maths.
- Microsoft 3D Builder was the model for the range of functions.

## License

The code is available under the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), whichever you prefer. The
libraries built into the app keep their own licenses; their texts are in the app under `Contents/Resources/Licenses` (right-click the
app, Show Package Contents). Unless you say otherwise, contributions are accepted under the same two licenses.
Microsoft and 3D Builder are names of Microsoft and are used here only to describe the model.
