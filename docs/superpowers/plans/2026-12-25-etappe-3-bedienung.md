# Etappe 3: Bedienung, Auswahl, Einrasten, Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox syntax.

**Goal:** Sechseck und Tetraeder, Gruppen und Auswahlbefehle, Zwischenablage, Drehringe, Skalieren je Achse, Einrasten.

**Spec:** docs/superpowers/specs/2026-12-25-solid-builder-design.md

## Global Constraints
- Deutsch, Millimeter, Windows und macOS, jede Änderung rückgängig zu machen.
- Einrasten: ab 3 mm; fast parallele Flächen (unter 10 Grad) bündig drehen; nächste Kanten ausrichten; Alt setzt aus; abschaltbar; Objekte bleiben getrennt; nur ebene Flächen.

## Review Focus
- Rundungen (Kugel, Zylindermantel) rasten nicht ein.
- Weit voneinander entfernte, nur zufällig parallele Flächen rasten nicht ein.
- Gruppen überstehen Speichern und Öffnen; Einfügen erzeugt eigene Gruppen.
- Skalieren eines gedrehten Körpers verschert ihn nicht.

### Task 1: Grundkörper
**Files:** `gb-kernel/src/primitives.rs`
**Interfaces:** `hexagon(radius, height) -> Mesh`, `tetrahedron(edge) -> Mesh`
- [ ] Tests: geschlossen, Volumen analytisch; implementieren; Commit

### Task 2: Dokument
**Files:** `gb-doc/src/lib.rs`, `gb-io/src/threemf.rs`
**Interfaces:** `Placement.scale: DVec3`; `Body.group: Option<u64>`; `Document::{click(id, additive), select_all, invert_selection, group_selection, ungroup_selection, paste(&[Body]) -> Vec<EntityId>}`; `SceneObject.group: Option<u64>`
- [ ] Tests: je Befehl; Rundreise Skalierung je Achse; Gruppe in 3MF; implementieren; Commit

### Task 3: Einrasten
**Files:** Create `gb-doc/src/snap.rs`
**Interfaces:** `flat_faces(&Mesh) -> Vec<Face>`; `snap(moving: &[Face], fixed: &[Face]) -> Option<DMat4>`
- [ ] Tests: Lücke schließen, Kanten ausrichten, Schräglage drehen, zu weit, Kugel; implementieren; Commit

### Task 4: Griffe
**Files:** Create `gb-app/src/drag.rs`; `gb-app/src/gizmo.rs`, `main.rs`, `chrome.rs`
- [ ] Modus bestimmt die Griffe: Pfeile, Ringe, Achswürfel; Ecken skalieren weiter gleichmäßig
- [ ] Tests für Drehwinkel und Achsfaktor; Commit

### Task 5: Befehle in der Oberfläche
- [ ] Sechseck, Tetraeder; Kopieren, Ausschneiden, Einfügen; Gruppieren, Auflösen; Alle, Keine, Umkehren, Mehrfachauswahl; Einrasten-Schalter
- [ ] Bau, clippy, Tests, Aufnahme; Commit
