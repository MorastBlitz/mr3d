# Handbuch

[English](manual.md) · Deutsch · [zurück zur Übersicht](../README.de.md)

## Das Fenster

- **Oben links**: Neue Szene, Öffnen, Speichern, Speichern unter, STL exportieren.
- **Oben Mitte**: die Reiter **Einfügen**, **Objekt**, **Bearbeiten** und **Ansicht**. Darunter stehen die Werkzeuge des gewählten Reiters.
- **Oben rechts**: Rückgängig, Wiederholen, Info.
- **Rechts**: die Liste der Objekte.
- **Unten in der Ansicht**: die Zahlenleiste, sobald etwas ausgewählt ist.
- **Ganz unten**: Meldungen, die Zahl der Dreiecke und **Bedienung**; mit der Maus darauf zeigen blendet eine Kurzhilfe ein.

Beim Start liegen ein Würfel und ein Zylinder ineinander bereit. Zum Ausprobieren: den Würfel anklicken, den Zylinder mit
Umschalt-Klick dazunehmen und unter **Bearbeiten** auf **Subtrahieren** klicken. Das ergibt einen Würfel mit Bohrung.

## Tasten und Maus

| Aktion | Mac | Windows |
| --- | --- | --- |
| Auswählen | Klick | Klick |
| Zur Auswahl dazu oder wieder heraus | Umschalt-Klick | Umschalt-Klick |
| Alles auswählen | ⌘A | Strg+A |
| Auswahl aufheben, Werkzeug beenden | Esc | Esc |
| Objekt über den Boden schieben | Objekt ziehen | Objekt ziehen |
| Gleichmäßig skalieren | Ecke des Rahmens ziehen | Ecke des Rahmens ziehen |
| Ansicht drehen | Leere Fläche ziehen | Leere Fläche ziehen |
| Ansicht schwenken | Rechte oder mittlere Taste ziehen | Rechte oder mittlere Taste ziehen |
| Zoomen | Mausrad | Mausrad |
| Ohne Einrasten ziehen | ⌥ halten | Alt halten |
| Öffnen | ⌘O | Strg+O |
| Speichern, Speichern unter | ⌘S, ⇧⌘S | Strg+S, Strg+Umschalt+S |
| Rückgängig, wiederholen | ⌘Z, ⇧⌘Z | Strg+Z, Strg+Umschalt+Z |
| Kopieren, ausschneiden, einfügen | ⌘C, ⌘X, ⌘V | Strg+C, Strg+X, Strg+V |
| Duplizieren | ⌘D | Strg+D |
| Löschen | ⌫ | Entf oder Rücktaste |

## Dateien

**Öffnen** ersetzt die Szene. **Einfügen > Datei** fügt ein oder mehrere Modelle zur Szene hinzu, ebenso das Ziehen von Dateien in
das Fenster.

**Speichern** schreibt ein Projekt als 3MF-Datei mit allen Objekten, ihren Positionen und Gruppen. Fremde Modelle überschreibt das
Programm nie einfach: Beim ersten Speichern fragt es nach einem Namen. Ein Stern im Fenstertitel zeigt ungespeicherte Änderungen an.
Projekte aus der Zeit, als das Programm noch „Solid Builder“ hieß, lassen sich weiter öffnen.

**STL exportieren** schreibt die ausgewählten Objekte in eine Datei, ohne Auswahl alle.

| Format | Einheit beim Öffnen | Oben ist |
| --- | --- | --- |
| 3MF | steht in der Datei | Z |
| STL | 1 Einheit = 1 mm | Z |
| OBJ, PLY | 1 Einheit = 1 mm | Y |
| WRL (VRML 2.0) | 1 Einheit = 1 m | Y |

STL, OBJ, PLY und WRL geben keine Einheit an, die Werte sind die üblichen Annahmen. Liegt ein Modell falsch oder hat es die falsche Größe,
hilft Drehen oder Skalieren. Aus WRL-Dateien werden nur ausgeschriebene Flächen (`IndexedFaceSet`) gelesen.

Ist ein Modell nicht geschlossen, bietet das Programm nach dem Öffnen an, es zu reparieren.

## Einfügen

| Werkzeug | Wirkung |
| --- | --- |
| Datei | Modell aus einer Datei hinzufügen |
| Relief | Platte aus einem Bild erzeugen, siehe unten |
| Würfel, Zylinder, Pyramide, Kegel, Kugel, Keil, Ring, Sechseck, Tetraeder | Grundkörper hinzufügen, er steht in der Mitte auf dem Boden |

**Relief aus Bild** fragt nach einer PNG-, JPEG- oder BMP-Datei und macht daraus eine Platte, deren Höhe den Helligkeiten folgt.
Einstellbar sind **Breite**, **Grundplatte** und **Reliefhöhe** und ob **dunkle Stellen höher stehen**. Bilder werden dafür auf höchstens
256 Bildpunkte an der längeren Seite verkleinert.

## Auswählen und anordnen

Die Objektliste rechts wählt wie ein Klick in der Ansicht. Darüber stehen **Alle**, **Keine** und **Umkehren**. **Mehrfach** sammelt mit
jedem Klick weitere Objekte, ohne dass Umschalt gehalten werden muss.

Die Zahlenleiste schaltet zwischen drei Arten um:

- **Verschieben**: Pfeile entlang X, Y und Z, in Schritten von 1 mm.
- **Drehen**: ein Ring je Achse, in Schritten von 1°.
- **Skalieren**: Griffe entlang der Achsen des Objekts, in Schritten von 1 %. Die Griffe gibt es nur bei genau einem ausgewählten
  Objekt; mehrere lassen sich über die Ecken des Rahmens gemeinsam skalieren.

In den Feldern lassen sich genaue Werte eintippen oder durch Ziehen ändern. Sie gelten für das zuerst gewählte Objekt. Beim Skalieren hält
**Verhältnis** die Proportionen fest, und **Maße** zeigt echte Längen statt Prozent. Die Einheit ist Millimeter, Zentimeter oder Zoll.

**Einrasten**: Kommt ein gezogenes Objekt mit einer ebenen Fläche näher als 3 mm an eine ebene Fläche eines anderen, springt es bündig an. Fast
parallele Flächen (bis 10°) werden dabei gerade gedreht und die nächsten Kanten aneinander ausgerichtet. Die Objekte bleiben getrennt.
Abschalten: **Objekt > Einrasten**, oder beim Ziehen ⌥ beziehungsweise Alt halten.

## Objekt

| Werkzeug | Wirkung |
| --- | --- |
| Kopieren, Ausschneiden, Einfügen, Duplizieren, Löschen | wie gewohnt; Kopien liegen 10 mm neben dem Original |
| Boden | setzt jedes gewählte Objekt auf den Boden, Gruppen als Ganzes |
| Spiegeln | spiegelt die Auswahl entlang X, Y oder Z |
| Messen | zwei Punkte anklicken; zeigt den Abstand und die Anteile in X, Y und Z. Klicks nahe an Ecken und Kanten rasten ein. Ein dritter Klick beginnt neu, Esc beendet |
| Gruppieren, Auflösen | verbindet Objekte, sodass sie zusammen ausgewählt und bewegt werden |
| Reparieren | schließt Löcher und richtet verdrehte Flächen aus, bei der Auswahl oder ohne Auswahl bei allen |
| Einrasten | schaltet das Einrasten ein oder aus |

Reparieren verändert nur, was eindeutig ist. Netze, bei denen sich mehr als zwei Dreiecke eine Kante teilen, lehnt es ab und nennt das
Objekt in der Meldungszeile. Selbstdurchdringungen löst es nicht auf.

## Bearbeiten

Alle Werkzeuge brauchen eine Auswahl und geschlossene Objekte. Längere Berechnungen laufen im Hintergrund und lassen sich abbrechen;
jede ist ein Schritt für Rückgängig.

| Werkzeug | Wirkung | Einstellungen |
| --- | --- | --- |
| Zusammenführen | macht aus mehreren Objekten eines | – |
| Überschneiden | behält nur, was allen gemeinsam ist | – |
| Subtrahieren | zieht vom **zuerst gewählten** Objekt die anderen ab | – |
| Aufteilen | schneidet an einer Ebene, die in der Ansicht zu sehen ist | Abstand zur Mitte, Neigung um X und Y, welche Hälfte bleibt |
| Vereinfachen | verringert die Zahl der Dreiecke | Stufe 1 bis 100; bei 100 darf sich die Oberfläche um 2 % der Objektgröße verschieben |
| Glätten | rundet Ecken und Unebenheiten | Stärke 0 bis 100, Kanten scharf lassen |
| Aushöhlen | macht das Objekt innen hohl | Wandstärke mindestens |
| Extrudieren | füllt vom Querschnitt in der gewählten Höhe gerade nach unten bis zum Boden | Ab Höhe |
| Prägen | bringt ein Muster auf die Oberfläche | siehe unten |

Aushöhlen erzeugt einen rundum geschlossenen Hohlraum ohne Öffnung. Wer für den Druck eine braucht, zieht zum Beispiel einen dünnen Zylinder ab.

### Prägen

1. Ein Objekt wählen und auf **Prägen** klicken.
2. **Text** mit Schriftart, **Form** (14 zur Wahl) oder **Bild** einstellen. Bei Bildern wird der Umriss der dunklen Stellen verwendet, auf
   Wunsch der hellen; am besten eignet sich Schwarz auf Weiß.
3. Das Muster mit der Maus an die richtige Stelle ziehen oder dorthin klicken. Auf ebenen Flächen rastet es an den Mittellinien ein; ⌥
   beziehungsweise Alt setzt das aus.
4. Einstellungen wählen und auf **Prägen** klicken.

| Einstellung | Bedeutung |
| --- | --- |
| Projektion | **Flach** für ebene Flächen, **Zylinder** legt das Muster um die senkrechte Achse, **Kugel** um den Mittelpunkt |
| Höhe | Höhe des Musters |
| Drehung | Drehung des Musters |
| Richtung | **Erhaben** steht hervor, **Vertieft** geht hinein |
| Tiefe | wie weit |
| Kanten abschrägen | schräge statt senkrechter Seiten |

Das Muster muss ganz auf dem Objekt liegen. Ragt es darüber hinaus, erscheint eine Meldung.

## Ansicht

| Werkzeug | Wirkung |
| --- | --- |
| Zentrieren | zeigt die ganze Szene |
| Raster | Bodenraster ein oder aus |
| Drahtmodell, Röntgen | nur Kanten, oder durchsichtig |
| Schatten, Spiegelung | Schatten und Spiegelbild auf dem Boden |
| Glatt darstellen | zeigt gerundete Flächen glatt; ändert nur das Bild, nicht das Modell |

**Info** (das „i“ oben rechts) nennt Zahl der Objekte und Dreiecke, Gesamtgröße, Volumen und wie viele Objekte nicht geschlossen sind.
Darunter stehen die Version, die Lizenz und ein Link zum Projekt auf GitHub.

Hell oder dunkel richtet sich nach dem System.

## Wenn etwas nicht geht

| Meldung | Was hilft |
| --- | --- |
| „ein Objekt ist nicht geschlossen, bitte erst reparieren“ | **Objekt > Reparieren** |
| „Nicht reparierbar, Kanten von mehr als zwei Dreiecken geteilt“ | Das Modell in einem anderen Programm bereinigen |
| „das Muster ragt über das Objekt hinaus“ | Muster verkleinern oder verschieben |
| „das Objekt ist für diese Wandstärke zu dünn“ | Kleinere Wandstärke wählen |
| „das Objekt liegt unter der Grundfläche“ | **Objekt > Boden**, dann noch einmal |
| „Es bliebe nichts übrig“ | Die Objekte überlappen nicht, oder das erste steckt ganz in den anderen |
