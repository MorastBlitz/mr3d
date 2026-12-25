# Solid Builder: Entwurf (Stand 25.12.2026, freigegeben)

## Ziel
Ein eigenes Programm für macOS und Windows mit dem Funktionsumfang von Microsoft 3D Builder
zum Modellieren. Eigener Name, eigene Symbole, eigenes Aussehen, eigene Texte.
Das Original wird nur bedient und beobachtet, nie zerlegt.

## Nicht Teil davon
Druckvorbereitung und Drucken, Bemalen (Farben, Texturen), Online-Funktionen
(Bibliothek, Bestellen, Feedback). GLB/glTF.

## Vorgehen
Gewählt: auf dem vorhandenen Rust-Code aufbauen (egui, wgpu, Manifold).
Verworfen: Neubeginn in C++/Qt oder C#/Avalonia, weil Funktionierendes verloren ginge.

## Dateien
- Öffnen: STL, OBJ, PLY, 3MF, WRL (vorhanden).
- Weitergeben: STL, alle gewählten oder alle Objekte.
- Projekt speichern (Speichern, Speichern unter): 3MF, mit getrennten Objekten,
  Gruppen und Einheit. Vorschlag, noch zu bestätigen.
- Neue Szene, Nachfrage bei ungespeicherten Änderungen, Modellinfo.

## Funktionen (am Original beobachtet)
| Bereich | Funktion | Heute |
|---|---|---|
| Einfügen | Datei hinzufügen | vorhanden |
| Einfügen | Würfel, Zylinder, Pyramide, Kegel, Kugel, Keil, Ring | vorhanden |
| Einfügen | Sechseckprisma, Tetraeder | fehlt |
| Objekt | Duplizieren, Löschen | vorhanden |
| Objekt | Kopieren, Ausschneiden, Einfügen | fehlt |
| Objekt | Auf die Grundfläche setzen, Spiegeln, Messen mit Einrasten | fehlt |
| Verändern | Verschieben, Drehen, Skalieren mit Griffen und Zahlenfeldern | teilweise: keine Drehringe, nur gleichmäßiges Skalieren |
| Verändern | Skalieren relativ oder absolut, Seitenverhältnis sperren, Einheit wählen | fehlt |
| Auswahl | Gruppieren, auflösen, alle, keine, umkehren, dauerhafte Mehrfachauswahl, Objektliste | teilweise: nur Liste und Umschalt-Klick |
| Bearbeiten | Vereinigen, Überschneiden, Abziehen | vorhanden für genau zwei Körper, soll für beliebig viele gelten |
| Bearbeiten | Aufteilen: verschiebbare, drehbare Ebene; oben, unten oder beide behalten | fehlt |
| Bearbeiten | Vereinfachen mit Reduktionsstufe | fehlt |
| Bearbeiten | Glätten mit Stärke, Option für Kanten | fehlt |
| Bearbeiten | Aushöhlen mit Mindestwandstärke | fehlt |
| Bearbeiten | Nach unten extrudieren bis zur Grundfläche, ab wählbarer Höhe | fehlt |
| Bearbeiten | Prägen: Text, Schriftart, Projektion, Abschrägung, Ausrichtung | fehlt |
| Ansicht | Zentrieren, Drahtmodell, Raster, Röntgen, Glätten der Darstellung | teilweise: Zentrieren und Raster |

Mein Vorschlag: Schatten und Spiegelungen der Ansicht zuletzt, da nur Optik.
Reparieren (vorhanden) bleibt und wird beim Öffnen automatisch angeboten.

## Zusätzlich gewünscht (hat das Original nicht): Einrasten beim Verschieben
Nähern sich zwei Objekte beim Ziehen, rasten sie automatisch aneinander und richten sich an
einer Kante aus. Vorschlag, noch zu bestätigen:
- Gilt für ebene Flächen; ab etwa 3 mm Abstand springt das gezogene Objekt an.
- Fast parallele Flächen (unter 10 Grad) werden durch Drehen bündig gemacht.
- Die nächstliegenden Kanten werden bündig ausgerichtet.
- Alt (Mac: Wahltaste) setzt das Einrasten beim Ziehen aus; abschaltbar.
- Die Objekte bleiben nach dem Einrasten getrennt (entschieden).

Gehört zu Etappe 3.

## Noch nicht geprüft
Vor Umsetzung des jeweiligen Teils am Original nachsehen: eigene Form ("Benutzerdefiniert"),
Bild als Relief einfügen, weitere Prägen-Optionen (Kontur, Bild), Spiegelachsen,
Verhalten bei fehlerhaften Modellen, Einstellungen, Maus- und Tastenbedienung.

## Etappen (jede endet mit einem lauffähigen Programm)
1. Unter Windows bauen und testen; Versionsverwaltung (git) einrichten.
2. Dateien und Projekt speichern.
3. Bedienung: Griffe zum Drehen und Skalieren, Auswahl, Gruppen, Zwischenablage, neue Grundkörper.
4. Objektwerkzeuge: Platzieren, Spiegeln, Messen, Ansichtsarten.
5. Bearbeiten: mehrere Körper, Aufteilen, Vereinfachen, Glätten, Aushöhlen, Extrudieren.
6. Prägen und Text, danach Bild als Relief.

## Rahmen
- Oberfläche auf Deutsch, Maße intern in Millimetern.
- Jede Änderung ist rückgängig zu machen; lange Berechnungen blockieren die Oberfläche nicht.
- Geometrie wird mit automatischen Tests geprüft (Volumen, geschlossene Oberfläche).
- Windows wird auf diesem PC geprüft. macOS kann von hier aus nicht geprüft werden.
- Auf diesem PC nötig: Rust, CMake, Visual Studio C++ Build Tools.

## Dem Umsetzenden überlassen
Aufteilung des Codes, Wahl der Verfahren für Glätten, Vereinfachen und Aushöhlen,
Anordnung der Bedienelemente im Detail.
