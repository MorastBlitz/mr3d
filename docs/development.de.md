# Entwicklerdoku

[English](development.md) · Deutsch · [zurück zur Übersicht](../README.de.md)

## Voraussetzungen

| | |
| --- | --- |
| Rust | Die Version steht in `rust-toolchain.toml`; `rustup` lädt sie beim ersten Bauen selbst |
| CMake, Git, C++-Compiler | Für den Geometriekern Manifold, dessen Quellen beim ersten Bauen aus dem Netz geholt werden |
| Python 3 | Nur für `dist/make-bundle.sh` und das App-Symbol; auf dem Mac in den Xcode-Befehlszeilenwerkzeugen enthalten |

## Befehle

| Befehl | Wirkung |
| --- | --- |
| `cargo run -p gb-app` | Programm starten |
| `cargo test --workspace --all-targets` | Alle Tests |
| `cargo clippy --workspace --all-targets -- -D warnings` | Prüfung auf Auffälligkeiten |
| `cargo fmt --all -- --check` | Formatierung prüfen |
| `sh dist/make-bundle.sh` | `dist/Mr.3D.app` erzeugen, für den Prozessor des eigenen Macs |
| `scripts\windows-exe.ps1` | `dist\Mr.3D.exe` erzeugen |
| `scripts\windows.ps1 test --workspace` | Beliebiger cargo-Befehl unter Windows |
| `python3 dist/make_icon.py ziel.png` | App-Symbol zeichnen (1024 × 1024) |

Tests, Clippy und Formatierung laufen in dieser Form auch in `.github/workflows/ci.yml`, unter Linux, macOS und Windows.

Liegt der Quellcode auf einem Netzlaufwerk, sollte die Ausgabe auf die lokale Platte gehen. Dafür eine eigene, nicht eingecheckte
`.cargo/config.toml` anlegen:

```toml
[build]
target-dir = "/Pfad/auf/der/lokalen/Platte"
```

Zwei Hilfen zum Prüfen des Programms:

- `mr3d --screenshot bild.bmp` zeichnet ohne Fenster eine Testszene und prüft, ob etwas zu sehen und anklickbar ist.
- `MR3D_THEME=light` oder `dark` als Umgebungsvariable erzwingt die helle oder dunkle Darstellung.

## Aufbau

Abhängigkeiten zeigen nur in eine Richtung: Die Oberfläche kennt das Dokument, das Dokument kennt die Oberfläche nicht. Der Kern
läuft ohne Fenster und ohne Dateien und lässt sich deshalb einzeln testen.

```mermaid
graph TD
    App[gb-app: Fenster und Werkzeuge] --> Doc[gb-doc: Szene und Rückgängig]
    App --> View[gb-view: 3D-Ansicht]
    App --> IO[gb-io: Dateien, Schriften, Bilder]
    App --> Kernel[gb-kernel: Geometrie]
    Kernel --> Manifold[gb-manifold: Anbindung an Manifold]
    Doc --> Core[gb-core: Netze, Einheiten, Fehler]
    View --> Core
    IO --> Core
    Manifold --> Core
```

| Crate | Aufgabe | Wichtige Dateien |
| --- | --- | --- |
| `gb-core` | Dreiecksnetz, Einheiten, Fehlertyp, Abbruch | `mesh.rs`, `units.rs`, `progress.rs` |
| `gb-manifold` | Einzige Stelle mit `unsafe`: Aufrufe des C++-Kerns | `lib.rs` |
| `gb-kernel` | Grundkörper und alle Werkzeuge, die Geometrie ändern | `csg.rs`, `edit.rs`, `emboss.rs`, `relief.rs`, `repair.rs` |
| `gb-io` | Lesen und Schreiben, Schriften, Bilder | `threemf.rs`, `stl.rs`, `obj.rs`, `ply.rs`, `vrml.rs`, `font.rs` |
| `gb-doc` | Objekte, Auswahl, Gruppen, Rückgängig, Einrasten, Messpunkte | `lib.rs`, `snap.rs`, `measure.rs` |
| `gb-view` | Zeichnen mit wgpu, Kamera, Anklicken | `renderer.rs`, `camera.rs` |
| `gb-app` | Oberfläche | `chrome.rs` (Leisten), `drag.rs` und `gizmo.rs` (Griffe), `edit.rs` und `stamp.rs` (Werkzeugfenster), `files.rs` |

## Regeln im Code

- Intern gilt immer: Millimeter, Z zeigt nach oben, rechtshändig, `f64`. Umgerechnet wird nur beim Lesen und Schreiben von Dateien und bei der Anzeige.
- Kombinierende Werkzeuge nehmen nur geschlossene Netze an und melden sonst einen Fehler, statt zu raten.
- Längere Berechnungen laufen in einem eigenen Thread (`start` in `edit.rs`). Das Ergebnis wird nur übernommen, wenn sich die Szene in
  der Zwischenzeit nicht geändert hat.
- Jede Änderung läuft über `Document::edit` oder `Document::commit` und ist damit ein Schritt für Rückgängig.
- Dateien werden erst daneben geschrieben und dann in einem Schritt ersetzt, damit nie eine halbe Datei liegen bleibt.

## Projektformat

Ein Projekt ist eine normale 3MF-Datei, die auch andere Programme öffnen können. Eigene Dateien erkennt das Programm an
`<metadata name="Application">`: „Mr.3D“, oder „Solid Builder“ bei Projekten von vor der Umbenennung. Gruppen stehen im Attribut `sb:group` mit dem
Namensraum `urn:solid-builder`. Dieser Name bleibt absichtlich, damit das Format stabil ist.

## Neues Werkzeug hinzufügen

1. Die Berechnung als Funktion in `gb-kernel` schreiben: Netz hinein, `Result<Mesh>` heraus, mit Tests für Volumen und Geschlossenheit.
2. In `crates/gb-app/src/edit.rs` eine Variante in `Tool` ergänzen, samt Titel, Aufruf in `run` und Feldern im Fenster.
3. In `crates/gb-app/src/chrome.rs` den Knopf im passenden Reiter ergänzen, das Symbol dazu in `icons.rs`.

## Weitergeben

Das Bundle ist nur ad hoc signiert, also ohne Entwicklerzertifikat und ohne Beglaubigung durch Apple. Auf dem eigenen Mac stört das nicht. Eine
heruntergeladene Kopie blockiert macOS beim ersten Start; sie lässt sich unter Systemeinstellungen > Datenschutz & Sicherheit freigeben.

`make-bundle.sh` ruft außerdem `dist/third_party_licenses.py` auf. Das Skript legt die Lizenztexte aller eingebauten Bibliotheken in der App unter
`Contents/Resources/Licenses` ab und bricht ab, wenn zu einer Bibliothek kein Text zu finden ist. Dem Windows-Programm fehlt das noch; vor dem
Weitergeben müssen die Texte dazu.

App für ein Release verpacken:

```sh
ditto -c -k --keepParent "dist/Mr.3D.app" Mr.3D-0.1.0-macos-arm64.zip
```

Die Ordner `plans/` und `docs/superpowers/` enthalten Entwürfe aus der Entstehungszeit. Sie beschreiben teils Geplantes und teils Überholtes; maßgeblich
ist diese Seite.
