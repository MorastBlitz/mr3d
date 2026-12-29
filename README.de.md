# Mr.3D

[![Lizenz: MIT oder Apache 2.0](https://img.shields.io/badge/Lizenz-MIT%20oder%20Apache--2.0-blue)](#lizenz)

[English](README.md) · Deutsch

<img src="crates/gb-app/assets/icon.png" width="128" align="right" alt="App-Symbol: ein blauer Würfel mit Zylinderhut und Schnurrbart">

Ein kleines, schnelles 3D-Programm für macOS und Windows: einfache Formen zusammensetzen, schneiden, aushöhlen und prägen,
heruntergeladene Modelle reparieren und das Ergebnis als STL weitergeben. Vorbild ist der Funktionsumfang von Microsoft 3D Builder,
geschrieben ist es von Grund auf neu in Rust, und es arbeitet vollständig offline.

<img src="docs/images/hero.jpg" width="100%" alt="Bildschirmfoto von Mr.3D: Ein abgerundeter Würfel mit drei Bohrungen ist ausgewählt und zeigt seine Verschiebepfeile, daneben ein Ring, ein Sechseck, ein Kegel und ein Block mit dem erhabenen Schriftzug Mr.3D">

**Eigenständiges Projekt**, ohne Verbindung zu Microsoft. Es enthält weder Code noch Symbole oder Texte aus 3D Builder.

## Was du brauchst

| | |
| --- | --- |
| **Mac** | Apple Silicon (M1 oder neuer). Gebaut für macOS 11 oder neuer, ausprobiert aber nur auf einem M4 mit macOS 27. |
| **Windows** | Noch kein Download, lässt sich aber aus demselben Quellcode bauen, siehe [unten](#windows). |
| **Linux** | Noch nicht ausprobiert. |
| **Speicherplatz** | Etwa 17 MB. Zum Selberbauen etwa 1,5 GB. |

## Herunterladen und starten (macOS)

1. Die ZIP-Datei aus dem [neuesten Release](https://github.com/MorastBlitz/mr3d/releases/latest) laden und mit einem Doppelklick entpacken.
2. `Mr.3D.app` in den Programme-Ordner ziehen und öffnen.
3. Den ersten Start blockiert macOS, weil die App nicht von Apple beglaubigt ist. Systemeinstellungen > Datenschutz & Sicherheit
   öffnen, nach unten bis zum Hinweis auf Mr.3D gehen und „Dennoch öffnen“ klicken. Das ist nur einmal nötig.

Wer das nicht möchte, baut die App selbst; dann fragt macOS nicht nach.

## Selbst bauen

### macOS

1. Werkzeuge installieren. CMake geht am einfachsten mit [Homebrew](https://brew.sh/de/), Rust mit [rustup](https://rustup.rs):

   ```sh
   xcode-select --install
   brew install cmake
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

2. Quellcode holen und die App erzeugen:

   ```sh
   git clone https://github.com/MorastBlitz/mr3d && cd mr3d
   sh dist/make-bundle.sh
   ```

3. `dist/Mr.3D.app` öffnen. Die App kann überall liegen, zum Beispiel im Programme-Ordner.

Mehr als diese Werkzeuge ist nicht nötig. Beim ersten Bauen werden die Bibliotheken geladen und der Geometriekern übersetzt, dafür
braucht es eine Internetverbindung.

### Windows

[Rust](https://rustup.rs), [CMake](https://cmake.org/download/), [Git](https://git-scm.com) und die Visual Studio C++ Build Tools
installieren, den Quellcode genauso holen und in seinem Ordner in PowerShell ausführen. Das Ergebnis ist `dist\Mr.3D.exe`.

```powershell
scripts\windows-exe.ps1
```

## Was es kann

- **Neun Grundkörper**: Würfel, Zylinder, Pyramide, Kegel, Kugel, Keil, Ring, Sechseck, Tetraeder
- **Kombinieren** beliebig vieler Objekte: zusammenführen, überschneiden, subtrahieren
- **Aufteilen** an einer verschiebbaren und kippbaren Ebene, **Aushöhlen** auf eine Wandstärke, **Extrudieren** bis zum Boden
- Netze **glätten** und **vereinfachen**
- **Prägen** von Text in jeder installierten Schrift, von 14 fertigen Formen oder einem Bild, erhaben oder vertieft, flach oder um Zylinder und Kugeln gelegt
- **Relief** aus einem Bild (PNG, JPEG, BMP)
- **Verschieben, Drehen und Skalieren** mit Griffen oder genauen Zahlen, in Millimetern, Zentimetern oder Zoll
- **Einrasten**: Ein Objekt, das nah an ein anderes gezogen wird, springt bündig an und richtet sich an dessen Kanten aus
- **Messen** zwischen zwei Punkten, mit Einrasten an Ecken und Kanten
- **Reparieren** von Modellen mit Löchern oder verdrehten Flächen, beim Öffnen automatisch angeboten
- Gruppen, Zwischenablage, Spiegeln, 32 Schritte rückgängig
- Drahtmodell und Röntgenansicht, Schatten und Spiegelung; hell oder dunkel, je nach Systemeinstellung

| Prägen auf einem Zylinder | Aufteilen an einer gekippten Ebene |
| --- | --- |
| <img src="docs/images/emboss.jpg" width="400" alt="Das Fenster Prägen mit Text, Schrift, Projektion, Höhe und Tiefe; der Umriss des Schriftzugs Mr.3D liegt um einen blauen Zylinder"> | <img src="docs/images/split.jpg" width="400" alt="Das Fenster Aufteilen mit Abstand, Neigung und der Wahl, welche Hälfte bleibt; eine orangefarbene Ebene schneidet das Objekt"> |
| **Drehen mit Ringen** | **Röntgenansicht eines hohlen Würfels** |
| <img src="docs/images/rotate.jpg" width="400" alt="Ein flacher Block mit vertieftem Stern und drei farbigen Drehringen"> | <img src="docs/images/xray.jpg" width="400" alt="Durchsichtige Ansicht: Im Würfel ist die innere Wand zu sehen, daneben ein durchsichtiger Ring"> |

<details>
<summary>Dieselbe Szene in heller Darstellung</summary>

<img src="docs/images/light.jpg" width="100%" alt="Die Szene des ersten Bildes in heller Darstellung, mit deutlich sichtbaren Schatten und Spiegelungen">

</details>

## Dateien

| Format | Öffnen | Speichern | Hinweise |
| --- | --- | --- | --- |
| 3MF | ja | als Projekt | Ein Projekt behält Objekte, Positionen und Gruppen getrennt |
| STL | ja | Export | Gelesen werden Text und binär, geschrieben wird binär |
| OBJ, PLY, WRL | ja | nein | Nur die Geometrie, keine Farben oder Texturen |

## Bedienung

| Aktion | Mac | Windows |
| --- | --- | --- |
| Auswählen, dazuwählen | Klick, Umschalt-Klick | Klick, Umschalt-Klick |
| Objekt verschieben | Objekt ziehen | Objekt ziehen |
| Ansicht drehen, schwenken, zoomen | Leere Fläche ziehen, rechts ziehen, Mausrad | genauso |
| Ohne Einrasten ziehen | ⌥ halten | Alt halten |
| Rückgängig, wiederholen | ⌘Z, ⇧⌘Z | Strg+Z, Strg+Umschalt+Z |
| Duplizieren, löschen | ⌘D, ⌫ | Strg+D, Entf |

Alles Weitere steht im [Handbuch](docs/manual.de.md).

## Stand

Version 0.1.0. Alle genannten Funktionen sind eingebaut, und die Geometrie wird automatisch getestet. Das Programm ist aber jung und
im Alltag noch wenig erprobt, also lieber oft speichern. Nicht enthalten sind Farben und Texturen, Druckvorbereitung und Slicen,
Online-Bibliotheken und das Auflösen von Selbstdurchdringungen beim Reparieren.

## Wie es funktioniert

Das Programm besteht aus kleinen Rust-Crates. Die Körper berechnet der Kern [Manifold](https://github.com/elalish/manifold), das Bild
zeichnet wgpu (auf dem Mac über Metal), die Oberfläche egui.

| Ordner | Inhalt |
| --- | --- |
| `crates/gb-app` | Fenster, Werkzeuge, Maus und Tastatur |
| `crates/gb-doc` | Objekte, Auswahl, Gruppen, Rückgängig, Einrasten |
| `crates/gb-kernel` | Grundkörper, Kombinieren, Aufteilen, Aushöhlen, Prägen, Reparieren |
| `crates/gb-manifold` | Anbindung des Kerns Manifold |
| `crates/gb-io` | Dateiformate, Schriften, Bilder |
| `crates/gb-view` | 3D-Ansicht |
| `crates/gb-core` | Gemeinsame Grundlagen: Netze, Einheiten, Fehler |
| `dist/`, `scripts/` | Verpacken für macOS und Windows |

Mehr dazu in der [Entwicklerdoku](docs/development.de.md).

## Dank

- [Manifold](https://github.com/elalish/manifold) von Emmett Lalish und Mitwirkenden (Apache 2.0) berechnet die Körper, angebunden über [manifold-csg](https://github.com/zmerlynn/manifold-csg) (MIT oder Apache 2.0).
- [egui](https://github.com/emilk/egui) und [wgpu](https://github.com/gfx-rs/wgpu) (beide MIT oder Apache 2.0) zeichnen Oberfläche und 3D-Ansicht.
- [rfd](https://github.com/PolyMeilex/rfd), [quick-xml](https://github.com/tafia/quick-xml), [zip](https://github.com/zip-rs/zip2) (alle MIT), [ttf-parser](https://github.com/harfbuzz/ttf-parser), [image](https://github.com/image-rs/image) und [glam](https://github.com/bitshifter/glam-rs) (alle MIT oder Apache 2.0) kümmern sich um Dialoge, Dateien, Schriften, Bilder und Mathematik.
- Microsoft 3D Builder war das Vorbild für den Funktionsumfang.

## Lizenz

Der Code steht wahlweise unter der [MIT-Lizenz](LICENSE-MIT) oder der [Apache-Lizenz 2.0](LICENSE-APACHE). Die eingebauten
Bibliotheken behalten ihre eigenen Lizenzen; die Texte liegen in der App unter `Contents/Resources/Licenses` (Rechtsklick auf die App,
Paketinhalt zeigen). Beiträge werden, wenn nicht anders angegeben, unter denselben beiden Lizenzen
angenommen. Microsoft und 3D Builder sind Bezeichnungen von Microsoft und dienen hier nur der Beschreibung des Vorbilds.
