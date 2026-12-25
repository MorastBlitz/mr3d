# Etappe 5: Bearbeiten

Entwurf: `docs/superpowers/specs/2026-12-25-solid-builder-design.md`. Umsetzung in dieser Sitzung,
test-zuerst.

## Aufgaben
1. `gb-manifold`: `Solid::trim_by_plane`, `simplify`, `footprint_prism`, `level_set`.
2. `gb-kernel`: `combine` (beliebig viele), `split`, `simplify`, `extrude_down`, `hollow`, `smooth`.
3. `gb-doc`: `Document::replace(id, Netze)` behält Name, Farbe, Gruppe.
4. App: Werkzeugfenster mit Werten, Schnittebene im Ansichtsfenster, Rechnen im Hintergrund mit
   Abbrechen, Reparatur-Angebot nach dem Öffnen.

## Festlegungen
- Abziehen: vom zuerst gewählten werden alle anderen abgezogen.
- Aushöhlen: geschlossener Hohlraum, Wand mindestens so dick wie eingegeben.
- Extrudieren: Querschnitt in der gewählten Höhe bis zur Grundfläche, darüber unverändert.
