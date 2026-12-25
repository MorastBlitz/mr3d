# Etappe 2: Dateien und Projekt speichern, Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox syntax.

**Goal:** Projekt als 3MF speichern und wieder öffnen, STL für mehrere Objekte, Dateiauswahl, Nachfrage bei ungespeicherten Änderungen.

**Spec:** docs/superpowers/specs/2026-12-25-solid-builder-design.md

## Global Constraints
- Oberfläche auf Deutsch, Maße in Millimetern, läuft unter Windows und macOS.

## Review Focus
- Objektnamen mit `& < > "` und Umlauten überstehen Speichern und Öffnen.
- Ein Fehler beim Schreiben lässt die bisherige Datei unversehrt.
- Fremde 3MF mit Einheit Meter: auch die Verschiebung wird umgerechnet.
- Abbrechen in einem Dialog verwirft nichts.

### Task 1: 3MF schreiben, verlustfrei zurücklesen
**Files:** `crates/gb-io/src/threemf.rs`, `lib.rs`
**Interfaces:** `threemf::SceneObject { name: String, mesh: Mesh, transform: DMat4 }`; `threemf::write(&[SceneObject]) -> Result<Vec<u8>>`; `threemf::read_scene(&[u8]) -> Result<Scene>`; `Scene { own: bool, objects: Vec<SceneObject> }` (`own` = von Solid Builder geschrieben, dann Netz und Lage getrennt; sonst Lage eingerechnet und Einheitsmatrix).
- [ ] Tests: Rundreise (Namen, Netz, Lage), Sonderzeichen, Meter-Verschiebung, leere Liste wird abgelehnt
- [ ] Implementieren, Tests grün, Commit

### Task 2: STL für mehrere Objekte, sicheres Schreiben
**Files:** `crates/gb-io/src/lib.rs`
**Interfaces:** `merge(&[Mesh]) -> Result<Mesh>`; `write_file(&Path, &[u8]) -> std::io::Result<()>` (erst Nachbardatei, dann umbenennen)
- [ ] Tests: zwei Würfel ergeben 24 Dreiecke; vorhandene Datei wird ersetzt, keine Hilfsdatei bleibt
- [ ] Implementieren, Commit

### Task 3: Änderungsstand im Dokument
**Files:** `crates/gb-doc/src/lib.rs`
**Interfaces:** `Snapshot::same_content(&self, &Snapshot) -> bool` (ohne Auswahl)
- [ ] Test: Auswahl ändert nichts, Verschieben ändert, Rückgängig stellt Gleichheit her
- [ ] Implementieren, Commit

### Task 4: Oberfläche
**Files:** Create `crates/gb-app/src/files.rs`; Modify `main.rs`
- [ ] Knöpfe: Neu, Öffnen, Hinzufügen, Speichern, Speichern unter, STL exportieren, Modellinfo
- [ ] Strg/Cmd+O, +S, +Umschalt+S; `*` im Titel bei ungespeicherten Änderungen
- [ ] Nachfrage (Speichern / Verwerfen / Abbrechen) bei Neu, Öffnen, Fenster schließen
- [ ] STL: gewählte Objekte, ohne Auswahl alle
- [ ] Statuszeile sichtbar, „Dreiecke" statt Sonderzeichen, Tastenhinweise je System
- [ ] Tests für Titel und Exportauswahl; Bau, clippy, fmt; Fensteraufnahme; Commit
