# Etappe 6: Prägen, Text und Bildrelief

Entwurf: `docs/superpowers/specs/2026-12-25-solid-builder-design.md`. Umsetzung in dieser Sitzung,
test-zuerst.

Am Original gesehen (25.12.2026): Muster = Text, Datei laden oder fertige Formen; Projektion
planar, zylindrisch oder kugelförmig; Abschrägung; Text, Schriftart; Größe, Drehung, Tiefe.
Das Ergebnis ist leicht erhaben und mit dem Körper verschmolzen.

## Aufgaben
1. `gb-manifold`: Umrisse extrudieren (mit Einzug), Dreiecke auf Kantenlänge verfeinern.
2. `gb-kernel`: `emboss`, eigene Formen, Bildumriss abtasten, Höhenrelief.
3. `gb-io`: Schriften des Systems und Textumrisse; Bilder lesen.
4. App: Werkzeug „Prägen“ mit Vorschau und Klick zum Setzen; „Relief“ unter Einfügen.

## Festlegungen
- Formen werden selbst erzeugt, nicht vom Original übernommen.
- Zusätzlich zum Erhabenen gibt es „Vertieft“.
