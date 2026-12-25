# Etappe 4: Objektwerkzeuge und Ansichten

Entwurf: `docs/superpowers/specs/2026-12-25-solid-builder-design.md`. Umsetzung in dieser Sitzung,
test-zuerst, ein Commit je Aufgabe.

## Aufgaben
1. Auf den Boden setzen und Spiegeln (`gb-doc`): `Document::settle_selection()` (jede Gruppe bzw.
   jeder Körper einzeln, tiefster Punkt auf z = 0); `Document::mirror_selection(axis: usize)`
   (um die Mitte der Auswahl; Netz lokal spiegeln, Umlaufsinn drehen, Transform bleibt ohne
   negative Skalierung).
2. Messen (`gb-doc/src/measure.rs`): Strahl gegen Dreiecke; Punkt rastet auf Ecke, dann auf
   scharfe Kante, sonst Fläche. In der App: zwei Klicks, Abstand und X/Y/Z, Esc beendet.
3. Ansicht (`gb-view`, App): Drahtmodell, Röntgen, Glätten der Darstellung an/aus.
4. Einheit (mm, cm, Zoll) für Verschieben, Maße und Messen; Skalieren in Prozent oder als
   absolutes Maß.

Zurückgestellt: Schatten und Spiegelungen (laut Entwurf zuletzt).
