# Lastenheft – DashcamPlayer

**Stand:** 2026-12-01 · **Auftraggebersicht (Was & Wofür)** · IDs: **L-x.y**

Dieses Lastenheft beschreibt die Anforderungen aus Sicht des Nutzers. Das *Wie* steht im
[Projektplan](02-Projektplan.md) und später im Pflichtenheft. Herleitung und Marktvergleich:
[`00-Ideen.md`](00-Ideen.md).

---

## 1. Ausgangslage & Ziel

Dashcams erzeugen viele kurze Dateien je Perspektive, Telemetrie steckt – wenn überhaupt – in
herstellerspezifischen Formaten, und die mitgelieferten Programme zeigen meist eine Kamera, eine Datei,
kein Zusammenhang. Ziel ist ein **Player für Dashcam-Material**, der

- **Fahrten** statt Dateien zeigt: alle Perspektiven synchron, frei angeordnet, auf einer durchgehenden Zeitleiste,
- **Ort und Telemetrie** dazu darstellt (Karte, Tempo, G-Kräfte, bei Tesla Blinker, Lenkung, Pedale …),
  aus Metadaten oder – wenn die Kamera nichts einbettet – per **OCR der Einblendung**,
- **gesicherte Stellen** samt Grund markiert,
- Material **einmal einliest** und danach aus dem Zwischenspeicher bedient,
- **verlustfrei zuschneidet** und den Clip **direkt an einen Compilation-Kanal einsendet** –
  vorrangig an die Einsende-App des Autors,
- auf **Windows, macOS, Linux** und **Android** läuft,
- **von allen frei genutzt werden darf** (öffentlich, Lizenz AGPL-3.0),
- und seinen Fachkern als **eigenständige, öffentliche Bibliothek** bereitstellt, die auch andere Anwendungen
  nutzen können (u. a. eine private Anwendung des Autors) – Verbesserungen kommen allen zugute.

## 2. Rollen / Beteiligte

| Rolle | Beschreibung |
|---|---|
| **Nutzer** | jeder Fahrer mit Dashcam (öffentliches Programm); sichtet, filtert, schneidet, legt ab, sendet ein |
| **Kanal** | Empfänger einer Einsendung (Einsende-App des Autors, anderes Webformular, Upload-Dienst, E-Mail) |
| **Andere Anwendungen** | nutzen den öffentlichen Kern (z. B. eine private Anwendung des Autors); der Player hängt von keiner ab |
| **System** | Einlesen, Proxies, Erkennung im Hintergrund – jeweils abschaltbar (L-17) |

---

## 3. Grundsätze

### L-0 Übergreifend
- L-0.1 **Plattformen:** Windows 10/11, macOS (aktuelle und Vorversion), Linux (x86_64, arm64 wünschenswert),
  **Android**. Eine **Browser-Variante** nur, wenn sie performant und gut benutzbar ist (Entscheidung nach
  der Desktop-Fassung, siehe Projektplan M9).
- L-0.1a **Portable Ausgaben** ohne Installation: Linux als **AppImage** (eine Datei), Windows als **ZIP** (EXE +
  Bibliotheken) und als **einzelne EXE**. Liegt `portable.txt` neben dem Programm, schreibt es nur in den Ordner
  daneben (Einstellungen, Zwischenspeicher, Daten).
- L-0.2 **Video nativ:** Die Wiedergabe läuft über native, hardwarebeschleunigte Dekodierung – nicht über
  ein Browser-`<video>` in einer Webview.
- L-0.3 **Originale sind unantastbar.** Das Programm verändert, verschiebt oder löscht Originaldateien nie
  ohne ausdrückliche Bestätigung im Einzelfall. Speicherkarten werden nur gelesen – Ausnahmen, je nur auf Klick:
  gesicherte Videos löschen (L-2.12, erst nach bestätigter Warnung) und Begleitdateien auf die Karte (L-1.6,
  zusätzlich nur nach ausdrücklichem Einschalten).
- L-0.4 **Lokal zuerst.** Keine Cloud, kein Konto. Netzzugriffe (Kartenkacheln, Ortsnamen, Tempolimits,
  Einsendung) nur mit Zustimmung und einzeln abschaltbar; ohne Netz bleibt alles außer diesen Teilen benutzbar.
- L-0.5 **Jede Automatik ist abschaltbar.** Alles, was ohne ausdrücklichen Klick läuft, hat einen eigenen
  Schalter (Liste in L-17).
- L-0.6 **Mehrsprachig** von Anfang an (L-18).
- L-0.7 **Gemeinsamer Kern:** Die Fachlogik liegt in einer öffentlichen Bibliothek, die der Player und andere
  Anwendungen nutzen (Abschnitt 6) – in einer Richtung: der Kern kennt keine dieser Anwendungen.
- L-0.8 **Öffentlich und frei:** Player und Kern stehen unter **AGPL-3.0-or-later**; jeder darf sie nutzen,
  weitergeben und verändern.

---

## 4. Funktionale Anforderungen

### L-1 Bibliothek & einmaliges Einlesen
- L-1.1 Die Bibliothek besteht aus den Ordnern **„Ungesichtet“** (Ziel des Imports, Archiv der Aufnahmen), **„Clips“**
  (Zuschnitte) und **„Eingesendet“**; der Nutzer wählt sie frei. Neue Dateien darin werden erkannt. Aufnahmen in
  „Ungesichtet“ bleiben einzelne Einträge (nur lückenlos folgende Dateien gehören zusammen); über Pausen zu Fahrten
  verbinden ist wählbar.
- L-1.2 Dateien derselben Aufnahme (Front, Heck, Innen, Seiten …) werden **automatisch zu einer Gruppe**
  zusammengefasst (Zeitstempel im Namen, Ordnerstruktur, Herstellerkonvention). Die Zuordnung ist korrigierbar.
- L-1.3 Jede Datei wird **genau einmal** ausgewertet (Medieninfo, Telemetrie, Ereignisse, Vorschaubilder,
  ggf. Proxy). Danach kommen alle Ansichten aus dem Zwischenspeicher – auch nach Neustart.
- L-1.4 Der Zwischenspeicher erkennt Dateien **unabhängig vom Pfad** wieder (Umbenennen/Verschieben kostet
  kein erneutes Einlesen) und erkennt **Duplikate**.
- L-1.5 Wird ein Auswerter verbessert, liest das Programm **nur die betroffenen Daten** neu – automatisch im
  Hintergrund (abschaltbar) oder auf Knopfdruck.
- L-1.6 Telemetrie wird zusätzlich als **Begleitdatei neben dem Clip** abgelegt (`.gps.json`, bestehendes Format 1),
  sofern der Ordner beschreibbar ist und der Nutzer das **ausdrücklich eingeschaltet** hat (2026-12-06). Auf Speicherkarten nur, wenn
  ausdrücklich eingeschaltet, und auf Klick (nur wo noch keine Begleitdatei liegt).
- L-1.7 Einlesen läuft im Hintergrund, mit Fortschritt, **abbrechbar und fortsetzbar**; die Bibliothek ist
  währenddessen benutzbar.

### L-2 Import von der Speicherkarte und Nachsichern
*Grundsatz (2026-12-01): In der Regel werden **nur gesicherte Aufnahmen** auf den PC kopiert. Was die Kamera nicht
gesichert hat, lässt sich auf der Karte durchsehen und **nachsichern**.*

- L-2.1 Eine eingesteckte Dashcam-Karte wird **erkannt** und der Import angeboten (abschaltbar; auf Wunsch
  ohne Nachfrage).
- L-2.2 **Standard: nur gesicherte Aufnahmen** werden kopiert – nach den Konventionen der Hersteller
  (Event-/RO-/Locked-/Parking-Ordner, Präfixe, Schreibschutz; Tesla `SavedClips`/`SentryClips`). Abschaltbar:
  dann wird alles kopiert.
- L-2.3 Von den **ungesicherten** Aufnahmen wird – abschaltbar – **nur die Telemetrie** übernommen (GPS, Tempo,
  G-Kräfte; wenige MB). Dadurch bleiben Karte, Fahrten, „Was war hier?" und Vergleich vollständig, auch wo kein
  Video in der Bibliothek liegt.
- L-2.4 **Karte durchsehen:** ungesicherte Aufnahmen lassen sich **direkt von der Karte** abspielen – mit allen
  Perspektiven, Telemetrie und Karte –, ohne sie vorher zu kopieren.
- L-2.5 *(Grund und Notiz beim Zuschnitt gestrichen, 2026-12-06 – geschnitten wird über den Zuschnitt, L-13)*
  **Nachsichern:** einen Bereich (In/Out) oder ganze Dateien für alle oder ausgewählte Perspektiven in die
  Bibliothek übernehmen – **verlustfrei**, mit **Grund** (Auswahlliste + Freitext) und Notiz. Mehrere Bereiche
  lassen sich vormerken und gemeinsam nachsichern. Überlappt ein Bereich eine gesicherte Aufnahme, wird nur der
  fehlende Teil kopiert.
- L-2.6 **Vorschläge zum Nachsichern** aus der Telemetrie der ungesicherten Aufnahmen (Signale wie L-12) –
  abschaltbar.
- L-2.7 Das Programm zeigt, **welche Aufnahmen die Kamera als Nächstes überschreibt** und schätzt, wie viel
  Fahrzeit bis dahin bleibt (Füllstand der Karte, Aufnahmerate).
- L-2.8 Import legt **nur die Videodateien flach** in den Zielordner („Ungesichtet“), ohne Unterordner. Was die Karte
  sonst sagt (Einordnung über ihre Ordner, Zeiten der Fotos beim Sichern, GPS-Begleitdateien), kommt in den
  Zwischenspeicher.
- L-2.9 Jede kopierte Datei wird **gegen das Original geprüft** (Prüfsumme). Erst danach gilt sie als importiert.
- L-2.10 Bereits importierte Dateien werden **übersprungen** (Duplikaterkennung, L-1.4).
- L-2.11 Fortschritt, Restzeit, Abbruch; ein abgebrochener Import ist fortsetzbar.
- L-2.12 **Gesicherte Videos löschen:** Knopf im Fenster der Speicherkarte, **nie automatisch**. Gelöscht werden nur
  Videos aus den Gesichert-Ordnern der Karte (z. B. RO, Event, SavedClips), deren Kopie schon in der Bibliothek
  liegt – auch wenn sie dort inzwischen verschoben wurde. Vorher erscheint **immer eine Warnung**, die bestätigt
  werden muss; jede Datei wird unmittelbar vor dem Löschen mit ihrer Kopie verglichen (Größe, Prüfsumme) und
  bleibt bei Abweichung. Daueraufnahmen, Parkmodus und Fotos bleiben immer (die Kamera verwaltet sie selbst).
- L-2.13 Mehrere Kameras/Fahrzeuge: der Import ordnet die Karte einem **Profil** zu (L-19).
- L-2.14 Android: Import und Durchsehen über USB-OTG-Kartenleser bzw. Speicherzugriff des Systems.
- L-2.15 *(Langzeitziel, Android zuerst)* **Import über das WLAN der Kamera:** Handy verbindet sich mit dem
  Kamera-WLAN; Liste der Aufnahmen, gesicherte herunterladen, Ungesichertes durchsehen und nachsichern – derselbe
  Ablauf wie mit der Karte (L-2.2 bis L-2.12). Wegen der geringen Übertragungsrate gilt besonders:
  - nur übertragen, was gebraucht wird: Telemetrie und Vorschaubilder zuerst, Video nur für gesicherte Aufnahmen
    und nachgesicherte **Bereiche** (nicht ganze Dateien);
  - Restzeit vorher anzeigen, Übertragung fortsetzbar, im Hintergrund weiterlaufend;
  - die mobile Datenverbindung bleibt nutzbar (das Kamera-WLAN hat kein Internet);
  - Kamera-Protokolle als **Erweiterungen je Hersteller**, wie die Formatleser.

### L-3 Mehrperspektiven-Wiedergabe
- L-3.1 Alle Perspektiven einer Gruppe spielen **bildgenau synchron** – Start, Pause, Spulen, Tempo, Einzelbild.
- L-3.2 Die Perspektiven sind **frei anordenbar**: verschieben, Größe ändern, an einem Raster einrasten,
  übereinanderlegen (Bild-im-Bild), tauschen, einzelne ausblenden, eine maximieren – über einen sichtbaren
  **Vollbild-Knopf** in der Titelleiste jedes Perspektiven-Fensters (auch Doppelklick; Esc beendet). Ein zweiter
  Knopf öffnet eine Perspektive (ebenso den Vergleich) in einem **eigenen Programmfenster**, z. B. für einen zweiten
  Bildschirm; Schließen holt sie zurück.
- L-3.3 **Layout-Vorlagen** (z. B. „Front groß + Rest klein", „2×2", „Tesla 6"), eigene Layouts speicherbar,
  je Profil ein Standardlayout.
- L-3.4 **Spiegeln** einzelner Perspektiven (Heckkamera) und Drehen in 90°-Schritten.
- L-3.5 Zoom und Verschieben im Bild (Mausrad, Zwei-Finger, Knöpfe), Einzelbild vor/zurück, Tempo 0,1×–16×,
  rückwärts in Einzelbildern.
- L-3.6 Bei großer Last spielt das Programm **Proxies** (verkleinerte Fassungen) ab; die fokussierte und jede
  pausierte Ansicht zeigt das Original. Umschaltbar Auto / Proxy / Original. Außerdem richtet sich die
  Dekodierbreite nach der gezeigten Größe: klein gezeigte Perspektiven werden verkleinert (sehr kleine auch ohne
  Deblocking-Filter) dekodiert, gezoomte und angehaltene in voller Auflösung; nicht sichtbare ruhen (abschaltbar).
- L-3.7 Ton: Perspektive mit Ton wählbar, stumm.
- L-3.8 Bedienung vollständig über **Tastatur** (J/K/L, Einzelbild, In/Out, Perspektive wechseln) und über
  **Touch** (Android, Tablets).
- L-3.9 Versatz je Perspektive **manuell korrigierbar** (Kamera speichert Front und Heck leicht versetzt).

### L-4 Zeitleiste
- L-4.1 Eine **durchgehende Zeitleiste über die ganze Fahrt**, nicht je Datei; Dateigrenzen sind unsichtbar.
- L-4.2 Die Zeitleiste unterscheidet sichtbar: **Video vorhanden** (gesichert / nachgesichert), **nur GPS**
  (Video nicht importiert, ggf. noch auf der Karte) und **echte Aufnahmelücken** (Stromausfall, Karte voll).
  Abschnitte ohne Video werden beim Abspielen übersprungen; Karte und Diagramme laufen durch.
- L-4.3 Ereignisse (L-7), interessante Stellen (L-12), Lesezeichen (L-15) und Tempoüberschreitungen (L-11)
  erscheinen als Marker; Klick springt hin.
- L-4.4 Unter der Zeitleiste zuschaltbare **Diagramme**: Tempo, G-Kräfte, Höhe, bei Tesla Pedale/Lenkung; die Höhe
  jedes Diagramms ist ziehbar.
- L-4.5 In-/Out-Punkte für den Zuschnitt werden direkt auf der Zeitleiste gesetzt (L-13).

### L-5 GPS & Karte
- L-5.1 Karte mit der **gefahrenen Strecke** der Fahrt; ein Marker folgt der Wiedergabe in Fahrtrichtung.
- L-5.2 Strecke **nach Tempo eingefärbt** (umschaltbar: nach Tempoüberschreitung, nach Ereignis).
- L-5.3 **Klick auf die Strecke springt** im Video an diese Stelle.
- L-5.4 Quellen in fester Rangfolge: Begleitdatei → eingebettete Herstellerdaten → OCR der Einblendung →
  Ortsname (nur ein Punkt). Die genutzte Quelle ist sichtbar.
- L-5.5 Fehlerhafte GPS-Daten werden erkannt und bereinigt (Sprünge, 0/0-Koordinaten, Punkte im Meer,
  falsche Tempo-Einheit) – Regeln aus der bestehenden, im Einsatz erprobten Implementierung. Bereinigung ist nachvollziehbar.
- L-5.6 Der Nutzer kann GPS **von Hand korrigieren** (Punkte verwerfen, Einheit umstellen, Versatz).
- L-5.7 **Offline-Karten** herunterladbar (Region wählbar); ohne Netz und ohne Offline-Karte bleibt die
  Strecke auf neutralem Hintergrund sichtbar.
- L-5.8 Ortsnamen (Straße; Ort) per Reverse-Geocoding, nur mit Zustimmung, mit Zwischenspeicher.

### L-6 Telemetrie
- L-6.1 Anzeige aller Werte, die die Kamera liefert: Tempo, Kurs, Höhe, Satelliten/Genauigkeit, G-Kräfte (3 Achsen).
- L-6.2 **Tesla** (ab Firmware 2025.44.25, HW3+): zusätzlich Gang, Lenkwinkel, **Blinker links/rechts**,
  Bremse, Gaspedal, Autopilot-Zustand.
- L-6.3 Darstellung als **HUD über dem Video** (frei platzierbar, ausblendbar) und als Diagramm (L-4.4).
- L-6.4 **Einheiten** (km/h ↔ mph, m ↔ ft) unabhängig von der Sprache einstellbar.
- L-6.5 Telemetrie per **OCR** (Tempo, Koordinaten, Uhrzeit) für Kameras ohne eingebettete Daten.
  Lesebereich wählbar, Ergebnis korrigierbar.

### L-7 Sicherungen und Ereignisse
- L-7.1 Gesicherte Stellen werden **markiert** – Quellen: Ordner/Dateinamen der Hersteller (z. B. Event-,
  Parking-, Locked-Ordner, Präfixe), Tesla `SavedClips`/`SentryClips` samt `event.json`, Schreibschutz der Datei,
  und **vom Nutzer nachgesicherte** Bereiche (L-2.5) – diese eigens gekennzeichnet.
- L-7.2 Der **Grund** wird angezeigt, sofern bekannt (z. B. „manuell gesichert", „G-Sensor", „Parküberwachung",
  Tesla: „Hupe", „Objekt erkannt", „Bildschirm angetippt").
- L-7.3 Zusätzlich Ereignisse aus der **Telemetrie** (G-Kraft-Spitze, starkes Bremsen) – abschaltbar,
  Schwelle einstellbar.
- L-7.4 Ereignisliste je Fahrt und über alle Fahrten, filterbar nach Grund.

### L-8 Filtern und Suchen
- L-8.1 **Fahrt:** Clips werden zu Fahrten zusammengefasst (Lücke < einstellbarer Zeit, Standard 5 min);
  Fahrten können manuell getrennt oder zusammengeführt werden.
- L-8.2 **Tag:** Kalenderansicht mit Fahrten je Tag.
- L-8.3 **Ort:** benannte Orte (Punkt + Radius) anlegen, „alle Fahrten an/über Ort X";
  Filter „alles im aktuellen Kartenausschnitt".
- L-8.4 Weitere Filter: Profil/Kamera, Ereignis, Tempo über X, Tag/Notiz, Dauer.
- L-8.5 Freitextsuche über Ortsnamen, Notizen, Tags.

### L-9 „Was war hier?"
- L-9.1 Klick auf einen Kartenpunkt (oder Ort aus der Suche) zeigt **alle Durchfahrten** im wählbaren Radius,
  mit Datum, Richtung und Sprung direkt an die Stelle im Video.
- L-9.2 Zeitraum eingrenzbar (Datums-Schieber), sortierbar nach Datum.
- L-9.3 Durchfahrten **ohne Video** (nur Telemetrie, L-2.3) erscheinen ebenfalls, als solche gekennzeichnet.

### L-10 Durchfahrten vergleichen
- L-10.1 Zwei (wünschenswert: mehrere) Durchfahrten **derselben Strecke** nebeneinander abspielen,
  **ortsgleich** synchronisiert (gleiche Stelle der Strecke, nicht gleiche Uhrzeit).
- L-10.2 Anzeige der Unterschiede: Tempo an derselben Stelle, Zeitdifferenz laufend.
- L-10.3 Einstieg aus „Was war hier?" (L-9) oder aus zwei markierten Fahrten.
- L-10.4 Ohne Video auf einer Seite wird nur die Telemetrie verglichen (Tempo, Zeitdifferenz, Karte).
- L-10.5 Während des Vergleichs läuft das Video **nur im Vergleich** (die Hauptansicht zeigt dann kein Video).
  Außer dem Frontbild lassen sich weitere Perspektiven je Fahrt zuschalten. Das Vergleichsfenster hat einen
  Vollbild-Knopf in der Titelleiste und eine eigene Abspielen-/Pause-Taste.
- L-10.6 Der **gemeinsame Startpunkt** (ab dem Zeitdifferenz und Strecke zählen) lässt sich an der jetzigen Stelle
  selbst setzen.
- L-10.7 Wo zwei Fahrten zwischendurch **nicht denselben Weg** fahren (oder GPS fehlt), laufen beide Videos weiter,
  gleichmäßig so, dass sie zugleich an der nächsten gemeinsamen Stelle ankommen. Hat eine Fahrt **gar kein GPS**,
  laufen die Videos vom Startpunkt bis zum Ende gleichmäßig gestreckt. Je Video wird angezeigt, mit welchem Tempo
  es gerade abgespielt wird. Die Videos werden dabei gleitend schneller und langsamer (kein Ruckeln im Takt der
  GPS-Punkte, an Ampeln und Kreiseln ruhig); die Anzeige ist genau das Tempo, mit dem abgespielt wird. Auch auf
  einem anderen Weg zählt der Zeitabstand gleichmäßig hoch bzw. runter.
- L-10.8 **Fahrten zum Vergleichen suchen** (Rechtsklick auf eine Fahrt): Fahrten, die große Teile ihrer Strecke in
  gleicher Richtung fahren, mit gemeinsamer Strecke und Anteil; gewählte lassen sich gleich vergleichen oder
  vormerken.

### L-11 Gefahren vs. erlaubt
- L-11.1 Anzeige des **zulässigen Tempos** neben dem gefahrenen (Schild im HUD, Linie im Tempodiagramm).
- L-11.2 Überschreitungen als Marker auf Zeitleiste und Karte (Toleranz einstellbar).
- L-11.3 Datenquelle OpenStreetMap; Abruf nur mit Zustimmung, Zwischenspeicher, offline vorab ladbar.
  Die Anzeige weist darauf hin, dass die Daten unvollständig/veraltet sein können.

### L-12 Interessante Stellen erkennen
- L-12.1 Das Programm schlägt **Kandidaten** vor: starkes Bremsen, hohe G-Kraft, Ausweichbewegung,
  Hupe, deutliche Tempoüberschreitung, Piepton der Dashcam (Zeitpunkt der Sicherung; nur übersteuerte Töne, damit
  Blinker oder Scheibenwischer nicht zählen).
- L-12.2 Kandidaten erscheinen in einer Liste und auf der Zeitleiste; übernehmen → Lesezeichen,
  verwerfen → verschwindet.
- L-12.3 Signale einzeln ein-/ausschaltbar, Empfindlichkeit einstellbar.
- L-12.4 Aus einem Kandidaten mit einem Klick: In/Out vorbelegen (L-13) bzw. Einsendung vorbereiten (L-14).

### L-13 Verlustfreier Zuschnitt und Ablage
- L-13.1 In/Out setzen und den Ausschnitt **ohne Neukodierung** speichern – für **alle oder ausgewählte
  Perspektiven** zugleich.
- L-13.2 Der Ausschnitt darf **über Dateigrenzen** reichen; die Teile werden verlustfrei zusammengefügt.
- L-13.3 Grundsatz **„im Zweifel länger"**: verlustfreier Schnitt beginnt am Schlüsselbild vor dem In-Punkt;
  das Ergebnis wird auf Vollständigkeit geprüft (kein still gekürztes Ergebnis).
- L-13.4 Ablage in einen wählbaren Ordner, mit Begleitdatei (Telemetrie des Ausschnitts) und sprechendem Namen
  (Vorlage einstellbar, z. B. `Datum_Ort_Perspektive`).
- L-13.5 Ausschnitte bleiben in der Bibliothek als **eigene Einträge** sichtbar, mit Verweis auf das Original.
- L-13.6 Filter **„nur Zuschnitte“** in der Fahrtenliste (Grundlage für das Einsenden, L-14); Zuschnitte lassen sich
  wie Fahrten abspielen.

### L-14 Einsendung an Kanäle
- L-14.1 Aus einem Ausschnitt heraus **an einen Kanal einsenden**; Kanäle sind über **Integrationen
  nachrüstbar**, ohne das Programm neu zu bauen.
- L-14.2 **Erste Integration: die Einsende-App des Autors** – mit Ort, Koordinaten, Perspektiven-Rolle,
  Zuschnitt-Versatz und der Telemetrie-Begleitdatei (Letzteres erfordert eine kleine Erweiterung auf der
  Empfängerseite).
- L-14.3 Weitere Integrationstypen: einfaches Webformular (beschrieben per Konfigurationsdatei, ohne Code),
  wiederaufnehmbarer Upload (tus), E-Mail.
- L-14.4 Vor dem Senden: **Bedingungen des Kanals anzeigen und bestätigen**; die bestätigte Version wird gespeichert.
- L-14.5 Vor dem Hochladen prüft die Integration die Vorgaben des Kanals (Länge, Größe, Format) und meldet
  Probleme verständlich.
- L-14.6 Angaben (Name, E-Mail, anonym, Ort, Wünsche, Gewinnspiel) werden **je Kanal gemerkt** und vorbelegt.
- L-14.7 **Einsendehistorie:** was wann wohin, mit Status/Quittung.
- L-14.8 Nichts wird ohne ausdrücklichen Klick gesendet. Abbrüche sind wiederaufnehmbar.

### L-15 Lesezeichen, Notizen, Tags
- L-15.1 Lesezeichen an Zeitpunkten, Notizen und Tags an Fahrten, Gruppen und Zeitpunkten.
- L-15.2 *(Gestrichen, 2026-12-06.)* Markierungen im Bild (Kreis um Kennzeichen/Gefahr) an einem Zeitpunkt.
- L-15.3 Alles durchsuchbar (L-8.5) und exportierbar.

### L-16 Export
- L-16.1 Telemetrie einer Fahrt/eines Ausschnitts als **GPX, KML, CSV**.
- L-16.2 Standbild der aktuellen Ansicht (einzelne Perspektive oder ganzes Layout) als PNG.
- L-16.3 *(zweite Stufe)* Video mit eingeblendeter Telemetrie/Karte bzw. mehreren Perspektiven in einem Bild –
  mit Neukodierung, klar vom verlustfreien Zuschnitt getrennt.

### L-17 Einstellungen und Automatiken
- L-17.1 Jede Automatik hat einen **eigenen Schalter**; Vorschlag für die Standardwerte:

| Automatik | Standard | Bemerkung |
|---|---|---|
| Ordner der Bibliothek beobachten, neue Dateien einlesen | an | |
| Telemetrie beim Einlesen auswerten | an | |
| OCR-Rückfall beim Einlesen | **aus** | rechenintensiv; per Knopf je Clip jederzeit möglich |
| Proxies beim Einlesen erzeugen | an | wahlweise „nur ab Auflösung X" |
| Vorschaubilder erzeugen | an | |
| Fahrten automatisch bilden | an | Lückenzeit einstellbar |
| Ereignisse aus Dateinamen/Ordnern | an | |
| Ereignisse aus G-Kraft | an | Schwelle einstellbar |
| Interessante Stellen vorschlagen | **aus** | Signale einzeln wählbar (L-12.3) |
| Kartenkacheln online laden | nach Zustimmung | |
| Ortsnamen per Reverse-Geocoding | nach Zustimmung | |
| Tempolimits abrufen | nach Zustimmung | |
| Speicherkarte erkennen und Import anbieten | an | |
| Import ohne Nachfrage starten | aus | |
| Nur gesicherte Aufnahmen kopieren | an | aus = alles kopieren |
| Telemetrie ungesicherter Aufnahmen übernehmen | an | wenige MB; hält Karte/Fahrten vollständig |
| Vorschläge zum Nachsichern berechnen | an | nur Telemetrie, kein Video |
| Begleitdateien neben Clips schreiben | an | nie auf Speicherkarten |
| Verbesserte Auswerter: betroffene Daten neu lesen | an | |
| Aufbewahrung/automatisches Löschen | aus | L-20 |
| Nach Updates suchen | an | |

- L-17.2 Laufende Automatiken sind **sichtbar** (Statusleiste) und einzeln pausierbar.
- L-17.3 Einstellungen je Profil überschreibbar, wo sinnvoll (Layout, Einheiten, Versatz, Ereignis-Schwelle).
- L-17.4 Das **Erscheinungsbild folgt dem Systemthema** (hell/dunkel), auch wenn es während der Laufzeit wechselt;
  in den Einstellungen fest auf hell oder dunkel umstellbar. Karte, Zeitleiste und Akzentfarben passen sich an;
  Einblendungen über dem Video bleiben gleich.

### L-18 Mehrsprachigkeit
- L-18.1 Alle Texte der Oberfläche übersetzbar; zum Start **Deutsch und Englisch**.
- L-18.2 Sprache folgt dem System, im Programm umstellbar.
- L-18.3 Zahlen, Datum, Uhrzeit nach Sprache; Einheiten getrennt einstellbar (L-6.4).
- L-18.4 Zeitstempel von Clips werden als **Ortszeit der Kamera** behandelt und als solche gekennzeichnet;
  Zeitzone je Profil einstellbar.
- L-18.5 Neue Sprachen ohne Programmänderung ergänzbar (Übersetzungsdateien); Texte des gemeinsamen Kerns
  werden mit anderen Anwendungen des Kerns **geteilt**.

### L-19 Profile
- L-19.1 Mehrere Fahrzeuge/Kamerasets als Profile: Name, Kameramodell, Perspektivennamen, Standardlayout,
  Versatz je Perspektive, Zeitzone, Einheiten.
- L-19.2 Profil wird beim Import/Einlesen erkannt (Kameramodell, Kartenkennung) oder gewählt.

### L-20 Aufbewahrung *(zweite Stufe)*
- L-20.1 Regeln wie „Fahrten älter als N Tage löschen, außer gesichert/markiert/ausgeschnitten".
- L-20.2 Standard **aus**; vor dem ersten Löschen eine Vorschau, Löschen über den Papierkorb des Systems.

---

## 5. Kamera-Unterstützung (erste Stufe)

| Hersteller | Telemetrie | Ereignisse |
|---|---|---|
| **Tesla** (Firmware ≥ 2025.44.25, HW3+) | SEI je Videobild: alles aus L-6.2 | `SavedClips`, `SentryClips`, `event.json` mit Grund |
| **Viofo / Novatek-Familie** | eingebettete GPS-Daten (Novatek-Format) | Ordner/Präfixe der Firmware |
| **Vantrue, Kenwood, Transcend** | eingebettet, soweit vorhanden; sonst OCR | Ordner/Präfixe |
| **alle anderen** | **OCR der Einblendung** (Tempo, Koordinaten, Uhrzeit) | Schreibschutz, Ordnernamen |

Neue Hersteller werden über eine **Format-Erweiterung** ergänzt, ohne den Rest anzufassen.
Zweite Stufe (Vorschlag): BlackVue (NMEA-Begleitdatei), GoPro (GPMF), 70mai, Thinkware, Nextbase.

---

## 6. Gemeinsamer Kern

- L-21.1 Die fachliche Logik (Formate lesen, GPS bereinigen, OCR-Text auswerten, Zuschnittzeiten,
  Gruppierung, Ortsformat) liegt **an genau einer Stelle** – der öffentlichen Bibliothek `dashcam-core`. Sie ist
  auch aus anderen Umgebungen nutzbar (Browser/WebAssembly, Python, Kommandozeile).
- L-21.2 Bestehende, erprobte Logik aus einer privaten Anwendung des Autors wird **schrittweise** übernommen,
  jeweils abgesichert durch Paritätstests. Die private Anwendung ist im Einsatz – kein Schritt darf dort etwas
  verschlechtern.
- L-21.3 Das Begleitdatei-Format `.gps.json` bleibt **rückwärtskompatibel** zu Format 1.
- L-21.4 Eine Einsendung aus dem Player kann ihre **Telemetrie mitliefern**, sodass der Empfänger nichts selbst
  auswerten muss.
- L-21.5 **Nichts im Player und im Kern hängt von einer bestimmten Anwendung ab.** Anwendungsspezifisches ist
  höchstens eine Einsende-Integration unter mehreren (Adresse einstellbar).
- L-21.6 **Keine privaten Daten in öffentlichen Repos:** Testdaten nur anonymisiert oder selbst erzeugt; echtes
  Einsende-Material (Clips, Standbilder, Einblendungstexte mit Koordinaten/Zeiten) bleibt privat.

---

## 7. Nichtfunktionale Anforderungen

| # | Anforderung |
|---|---|
| N-1 | **Leistung Desktop** (Mittelklasse-Rechner der letzten 5 Jahre mit Hardware-Dekodierung): Tesla 6 Perspektiven flüssig im Original; 2 × 4K-HEVC flüssig im Original; 4 × 4K über Proxies. Messgrößen werden im Projektplan (Spike S1) festgelegt. |
| N-2 | **Leistung Android** (aktuelles Mittelklasse-Gerät): 2 Perspektiven flüssig, mehr über Proxies. |
| N-3 | Spulen: Bild nach Sprung in < 300 ms (Proxy) sichtbar. |
| N-4 | Bibliothek mit 10 000 Clips: Start < 3 s, Filter < 200 ms. |
| N-5 | Einlesen: ohne OCR schneller als Echtzeit je Datei (Telemetrie ist Metadaten-, keine Bildarbeit). |
| N-6 | Kein Datenverlust bei Absturz während Import/Zuschnitt (atomares Schreiben, Prüfung, Fortsetzen). |
| N-7 | Barrierearm: vollständige Tastaturbedienung, skalierbare Schrift, ausreichender Kontrast, Hell/Dunkel. |
| N-8 | Farbschema Blau `#0076de`, Grau `#323232`; keine fest verdrahteten Farben (Hell/Dunkel, Themes). |
| N-9 | Tests: Formatleser und Rechenkern gegen die gemeinsamen Testvektoren; reale Beispielclips je Hersteller. |
| N-10 | Lizenz **AGPL-3.0-or-later** für Player und Kern. |

---

## 8. Abgrenzung

- Kein Schnittprogramm: kein Überblenden, keine Titel, kein Mehrspur-Schnitt (dafür gibt es Schnittprogramme).
- Kein Live-Bild und keine Kamera-Einstellungen per WLAN (der **Import** per WLAN ist Langzeitziel, L-2.15).
- Kein Cloud-Speicher, kein Konto.
- Kein Kamera-Zeitabgleich per Audio-Kreuzkorrelation (setzt mehrere unabhängige Dashcams voraus).
- Kein Vorfallbericht als PDF.
- Keine automatische Objekterkennung.

## 9. Getroffene Entscheidungen

| Datum | Entscheidung |
|---|---|
| 2026-12-01 | Nativer Video-Pfad statt Webview-Player. |
| 2026-12-01 | Gemeinsamer Kern als eigenes Repository `dashcam-core`. |
| 2026-12-01 | Bestehende Logik aus einer privaten Anwendung des Autors wird schrittweise in den Kern übernommen; diese Anwendung stellt Modul für Modul auf den Kern um. |
| 2026-12-01 | Kameras zuerst: Tesla, Viofo/Novatek, Vantrue/Kenwood/Transcend, OCR-Rückfall. |
| 2026-12-01 | Gestrichen: Audio-Zeitabgleich, Vorfallbericht-PDF. Aufgenommen: interessante Stellen, gefahren vs. erlaubt, „Was war hier?", Durchfahrten vergleichen. |
| 2026-12-01 | Jede Automatik einzeln abschaltbar. |
| 2026-12-01 | Mehrsprachigkeit von Anfang an. |
| 2026-12-01 | Import: standardmäßig nur gesicherte Aufnahmen; Ungesichertes auf der Karte durchsehen und nachsichern. |
| 2026-12-01 | Langzeitziel Android: Import über das WLAN der Kamera. |
| 2026-12-01 | Player und Kern sind öffentlich, AGPL-3.0-or-later. |
| 2026-12-03 | Auf die Speicherkarte schreiben nur auf Klick; Begleitdateien auf die Karte (L-1.6) zusätzlich nur als ausdrückliches Opt-in. |
| 2026-12-06 | Begleitdateien neben Clips in Bibliotheksordnern (L-1.6) nur als Opt-in, standardmäßig aus. |
| 2026-12-06 | Nachsichern mit Grund (L-2.5) und Markierungen im Bild (L-15.2) gestrichen – in dieser Form nicht sinnvoll. |
| 2026-12-07 | Laute Stellen als Vorschlag gestrichen (trafen nicht); Piepton nur, wenn er übersteuert. Layout „Rückspiegel“: Heck als breiter, verschiebbarer Streifen über die volle Breite. |
| 2026-12-08 | „Fahrten zum Vergleichen suchen“ im Rechtsklickmenü der Fahrtenliste (L-10.8): ab 500 m und 20 % der kürzeren Fahrt gemeinsam. |
| 2026-12-08 | Perspektiven und Vergleich lassen sich in eigene Programmfenster herauslösen (L-3.2). |
| 2026-12-09 | Piepton der Dashcam (L-12) schmalbandig: Grundton mit Oberton, ohne tieferen Grundton; gleichmäßige Pulsfolgen zählen auch ohne Übersteuern (lauter Musik), reine Sinustöne ohne Oberton nur übersteuert. |
| 2026-12-09 | Offline-Karte: außerhalb ihres Gebiets Online-Kacheln, sofern die Online-Karte erlaubt ist; Ortsnamen bevorzugt in lateinischer Schrift, ohne passende Zeichen weggelassen. Das gewählte Layout bleibt über einen Neustart. |
| 2026-12-08 | Wiedergabe-Leistung (L-3.6): Auflösung je Perspektive nach der gezeigten Größe, gezoomt und angehalten voll, Unsichtbares ruht; Standbilder immer in voller Auflösung. |
| 2026-12-08 | Vergleich: Bei getrennten Wegen oder fehlendem GPS bleibt das zweite Video nicht stehen, sondern läuft gleichmäßig bis zur nächsten gemeinsamen Stelle (L-10.7); Abspieltempo je Video sichtbar. |
| 2026-12-07 | „Karte leeren“ wird „Gesicherte Videos löschen“ (L-2.12): nur aus Gesichert-Ordnern, Kopie irgendwo in der Bibliothek, Knopf immer sichtbar, ohne Einstellung, aber erst nach bestätigter Warnung. |
| 2026-12-03 | Katalog: kein SQLite – der Analyse-Zwischenspeicher je Datei (JSON nach Inhalt) bleibt, siehe Projektplan §3. |
| 2026-12-16 | Keine eigenen Bibliotheksordner mehr: Die Bibliothek sind „Ungesichtet“, „Clips“ und „Eingesendet“; der Import kopiert nach „Ungesichtet“. Ältere Bibliotheksordner bleiben als „weitere Ordner“ lesbar. |

## 10. Offen

1. Standardwerte der Automatiken (L-17.1) – Vorschlag oben bestätigen.
2. Sprachen nach Deutsch/Englisch.
3. Browser-Variante ja/nein (nach Desktop-Fassung).
4. Zweite Stufe Kameras (Vorschlag in Abschnitt 5).
5. Beitragsregeln (CLA ja/nein) vor dem ersten fremden Beitrag – siehe Projektplan §8.
