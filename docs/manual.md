# Manual

English · [Deutsch](manual.de.md) · [back to the overview](../README.md)

The interface is in German. This manual gives each label in **bold** as it appears in the program, with its meaning next to it.

## The window

- **Top left**: new scene, open, save, save as, export STL.
- **Top middle**: the tabs **Einfügen** (insert), **Objekt** (object), **Bearbeiten** (edit) and **Ansicht** (view). The tools of the chosen tab are below.
- **Top right**: undo, redo, info.
- **Right**: the list of objects.
- **At the bottom of the view**: the number bar, as soon as something is selected.
- **At the very bottom**: messages, the number of triangles and **Bedienung** (controls); point at it for a short help.

At the start a cube and a cylinder are placed inside each other. To try things out: click the cube, add the cylinder with a
Shift-click, and click **Subtrahieren** (subtract) under **Bearbeiten**. The result is a cube with a bore.

## Keys and mouse

| Action | Mac | Windows |
| --- | --- | --- |
| Select | Click | Click |
| Add to the selection or take out | Shift-click | Shift-click |
| Select all | ⌘A | Ctrl+A |
| Clear the selection, leave a tool | Esc | Esc |
| Slide an object across the floor | Drag the object | Drag the object |
| Scale evenly | Drag a corner of the frame | Drag a corner of the frame |
| Turn the view | Drag empty space | Drag empty space |
| Shift the view | Drag with the right or middle button | Drag with the right or middle button |
| Zoom | Wheel | Wheel |
| Drag without snapping | Hold ⌥ | Hold Alt |
| Open | ⌘O | Ctrl+O |
| Save, save as | ⌘S, ⇧⌘S | Ctrl+S, Ctrl+Shift+S |
| Undo, redo | ⌘Z, ⇧⌘Z | Ctrl+Z, Ctrl+Shift+Z |
| Copy, cut, paste | ⌘C, ⌘X, ⌘V | Ctrl+C, Ctrl+X, Ctrl+V |
| Duplicate | ⌘D | Ctrl+D |
| Delete | ⌫ | Del or Backspace |

## Files

**Öffnen** (open) replaces the scene. **Einfügen > Datei** (file) adds one or more models to the scene, and so does dragging files into
the window.

**Speichern** (save) writes a project as a 3MF file with all objects, their positions and groups. The program never simply overwrites
models from elsewhere: the first time you save, it asks for a name. A star in the window title marks unsaved changes. Projects from
the time when the program was called "Solid Builder" still open.

**STL exportieren** (export STL) writes the selected objects to one file, or all of them if nothing is selected.

| Format | Unit when opening | Up is |
| --- | --- | --- |
| 3MF | stated in the file | Z |
| STL | 1 unit = 1 mm | Z |
| OBJ, PLY | 1 unit = 1 mm | Y |
| WRL (VRML 2.0) | 1 unit = 1 m | Y |

STL, OBJ, PLY and WRL do not state a unit; these are the usual assumptions. If a model lies on its side or has the wrong size, turn or scale it.
From WRL files only written-out surfaces (`IndexedFaceSet`) are read.

If a model is not closed, the program offers to repair it after opening.

## Insert (Einfügen)

| Tool | Effect |
| --- | --- |
| **Datei** (file) | Add a model from a file |
| **Relief** | Create a plate from a picture, see below |
| **Würfel, Zylinder, Pyramide, Kegel, Kugel, Keil, Ring, Sechseck, Tetraeder** (cube, cylinder, pyramid, cone, sphere, wedge, ring, hexagon, tetrahedron) | Add a basic shape; it stands on the floor in the middle |

**Relief aus Bild** (relief from picture) asks for a PNG, JPEG or BMP file and turns it into a plate whose height follows the brightness. You can
set **Breite** (width), **Grundplatte** (base plate) and **Reliefhöhe** (relief height), and whether **dunkle Stellen stehen höher** (dark areas
stand higher). Pictures are reduced to at most 256 pixels along the longer side for this.

## Selecting and arranging

The object list on the right selects just like a click in the view. Above it are **Alle** (all), **Keine** (none) and **Umkehren** (invert).
**Mehrfach** (multiple) collects more objects with every click, without holding Shift.

The number bar switches between three modes:

- **Verschieben** (move): arrows along X, Y and Z, in steps of 1 mm.
- **Drehen** (turn): one ring per axis, in steps of 1°.
- **Skalieren** (scale): handles along the axes of the object, in steps of 1 %. These handles appear only when exactly one object is
  selected; several can be scaled together with the corners of the frame.

You can type exact values into the fields or change them by dragging. They apply to the object selected first. When scaling, **Verhältnis**
(ratio) keeps the proportions, and **Maße** (dimensions) shows real lengths instead of percentages. The unit is millimetres, centimetres or
inches (**Zoll**).

**Snapping**: when a flat face of a dragged object comes closer than 3 mm to a flat face of another one, it jumps flush against it. Nearly
parallel faces (up to 10°) are turned straight, and the nearest edges are lined up. The objects stay separate. To switch it off, use
**Objekt > Einrasten**, or hold ⌥ or Alt while dragging.

## Object (Objekt)

| Tool | Effect |
| --- | --- |
| **Kopieren, Ausschneiden, Einfügen, Duplizieren, Löschen** (copy, cut, paste, duplicate, delete) | As usual; copies are placed 10 mm beside the original |
| **Boden** (floor) | Puts every selected object on the floor, groups as a whole |
| **Spiegeln** (mirror) | Mirrors the selection along X, Y or Z |
| **Messen** (measure) | Click two points; shows the distance and its X, Y and Z parts. Clicks near corners and edges snap to them. A third click starts over, Esc ends it |
| **Gruppieren, Auflösen** (group, ungroup) | Ties objects together so that they are selected and moved as one |
| **Reparieren** (repair) | Closes holes and aligns turned faces, in the selection or, without one, in all objects |
| **Einrasten** (snap) | Switches snapping on or off |

Repairing only changes what is unambiguous. Meshes in which more than two triangles share an edge are refused, and the message line names the
object. Self-intersections are not resolved.

## Edit (Bearbeiten)

All tools need a selection and closed objects. Longer computations run in the background and can be cancelled; each is one undo step.

| Tool | Effect | Settings |
| --- | --- | --- |
| **Zusammenführen** (unite) | Makes one object out of several | – |
| **Überschneiden** (intersect) | Keeps only what they have in common | – |
| **Subtrahieren** (subtract) | Takes the others away from the object **selected first** | – |
| **Aufteilen** (split) | Cuts along a plane shown in the view | **Abstand zur Mitte** (distance from the middle), **Neigung** (tilt) about X and Y, **Behalten** (keep): **Beide** (both), **Oben** (top), **Unten** (bottom) |
| **Vereinfachen** (simplify) | Reduces the number of triangles | **Stufe** (level) 1 to 100; at 100 the surface may move by 2 % of the object's size |
| **Glätten** (smooth) | Rounds off corners and bumps | **Stärke** (strength) 0 to 100, **Kanten scharf lassen** (keep edges sharp) |
| **Aushöhlen** (hollow) | Makes the object hollow inside | **Wandstärke mindestens** (minimum wall thickness) |
| **Extrudieren** (extrude) | Fills straight down to the floor from the cross-section at the chosen height | **Ab Höhe** (from height) |
| **Prägen** (emboss) | Applies a pattern to the surface | See below |

Hollowing creates a cavity that is closed all round, without an opening. If you need one for printing, subtract a thin cylinder, for example.

### Embossing (Prägen)

1. Select an object and click **Prägen**.
2. Set up **Text** with a font, **Form** (shape, 14 to choose from) or **Bild** (picture). Pictures use the outline of the dark areas, or of the
   bright ones if you tick **helle Stellen prägen**; black on white works best.
3. Drag the pattern to the right place with the mouse, or click there. On flat faces it snaps to the middle lines; ⌥ or Alt suspends that.
4. Choose the settings and click **Prägen**.

| Setting | Meaning |
| --- | --- |
| **Projektion** (projection) | **Flach** (flat) for flat faces, **Zylinder** wraps the pattern around the vertical axis, **Kugel** (sphere) around the centre |
| **Höhe** (height) | Height of the pattern |
| **Drehung** (rotation) | Rotation of the pattern |
| **Richtung** (direction) | **Erhaben** stands out, **Vertieft** goes in |
| **Tiefe** (depth) | How far |
| **Kanten abschrägen** (bevel edges) | Slanted instead of upright sides |

The pattern has to lie entirely on the object. If it sticks out, a message appears.

## View (Ansicht)

| Tool | Effect |
| --- | --- |
| **Zentrieren** (centre) | Shows the whole scene |
| **Raster** (grid) | Floor grid on or off |
| **Drahtmodell, Röntgen** (wireframe, X-ray) | Edges only, or transparent |
| **Schatten, Spiegelung** (shadows, reflection) | Shadows and mirror image on the floor |
| **Glatt darstellen** (show smooth) | Shows rounded surfaces smooth; changes only the picture, not the model |

**Info** (the "i" at the top right) lists the number of objects and triangles, the overall size, the volume and how many objects are not closed.
Below that are the version, the license and a link to the project on GitHub.

Light or dark follows the system.

## When something does not work

| Message | What helps |
| --- | --- |
| „ein Objekt ist nicht geschlossen, bitte erst reparieren“ (an object is not closed) | **Objekt > Reparieren** |
| „Nicht reparierbar, Kanten von mehr als zwei Dreiecken geteilt“ (cannot be repaired, edges shared by more than two triangles) | Clean up the model in another program |
| „das Muster ragt über das Objekt hinaus“ (the pattern sticks out) | Make the pattern smaller or move it |
| „das Objekt ist für diese Wandstärke zu dünn“ (too thin for this wall) | Choose a thinner wall |
| „das Objekt liegt unter der Grundfläche“ (the object is below the floor) | **Objekt > Boden**, then try again |
| „Es bliebe nichts übrig“ (nothing would be left) | The objects do not overlap, or the first one is entirely inside the others |
