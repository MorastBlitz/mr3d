# Etappe 1: Windows und git Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox syntax.

**Goal:** Der vorhandene Stand baut, besteht seine Tests und startet unter Windows; er liegt unter git.

**Architecture:** Keine neuen Funktionen. Nur Werkzeuge, Versionsverwaltung und nötige Windows-Korrekturen.

**Tech Stack:** Rust 1.99.1 (rust-toolchain.toml), MSVC C++ Build Tools, CMake, Manifold über manifold-csg-sys.

**Spec:** docs/superpowers/specs/2026-12-25-solid-builder-design.md

## Global Constraints
- Läuft weiter unter macOS; die dortige `.cargo/config.toml` bleibt unverändert.
- Unter Windows liegt die Build-Ausgabe lokal (`CARGO_TARGET_DIR=%LOCALAPPDATA%\solid-builder\target`), nicht auf der Netzfreigabe.
- Kein Push, kein Remote.

- Die Mac-Version wird hier nicht geprüft.

## Review Focus
- Quellen auf UNC-Pfad: Build und C++-Build müssen damit zurechtkommen.
- Pfade mit Umlauten oder Leerzeichen beim Öffnen und Speichern.

### Task 1: git einrichten
**Files:** Modify: `.gitignore`
- [ ] `.history/` und `/dist/*.app` sind ausgeschlossen; `git init -b main`
- [ ] `git status --short` zeigt weder `target`, `.history` noch Binärdateien
- [ ] Commit "Stand vor Windows-Portierung"

### Task 2: Werkzeuge installieren
- [ ] winget: `Rustlang.Rustup`, `Kitware.CMake`, `Microsoft.VisualStudio.2022.BuildTools` (Workload `Microsoft.VisualStudio.Workload.VCTools`, mit empfohlenen Komponenten)
- [ ] `cargo --version` meldet 1.99.1, `cmake --version` läuft

### Task 3: Bauen und testen
- [ ] `cargo test --workspace --all-targets` mit gesetztem `CARGO_TARGET_DIR`: alle Tests grün
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` und `cargo fmt --all -- --check` sauber
- [ ] Fehler nach superpowers:systematic-debugging beheben, je Ursache ein Commit

### Task 4: Starten und prüfen
- [ ] `cargo run --release -p gb-app -- --screenshot <Datei>.bmp` meldet Bedeckung > 0 % und ein Objekt in der Bildmitte
- [ ] Fenster starten, Aufnahme nur dieses Fensters zeigt Würfel und Zylinder
