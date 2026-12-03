# Stand je Anforderung

Kurzübersicht, was aus dem Lastenheft (`01-Lastenheft.md`) im Player umgesetzt ist. ✔ = umgesetzt,
◐ = teilweise, – = offen. Geprüft heißt: automatischer Test und/oder Bildschirmfoto unter Xvfb; auf echten
Rechnern mit echten Clips steht der Test noch aus (`03-Testanleitung-Desktop.md`).

| Bereich | Stand | Was fehlt |
|---|---|---|
| L-1 Bibliothek, einmaliges Einlesen | ◐ | Bibliotheksordner, Beobachten, Zwischenspeicher nach Inhalt, paralleles Einlesen ✔; Katalog (SQLite), Duplikat-Anzeige, Abbrechen/Fortsetzen des Einlesens, Begleitdateien neben Clips schreiben |
| L-2 Speicherkarte, Nachsichern | ◐ | Erkennen (auch direkt unter /mnt), nur gesicherte kopieren (Schreibschutz bleibt erhalten), Prüfsumme, Fortsetzen, Karte durchsehen, Nachsichern mit Grund, Telemetrie der ungesicherten als Begleitdatei ✔; Vorschläge, Überschreib-Schätzung, Ordnerstruktur wählbar, Karte leeren, Profile |
| L-3 Mehrperspektiven-Wiedergabe | ◐ | synchron, frei verschiebbar, drei Vorlagen nach Seitenverhältnis, Einzelbild, Tempo, J/K/L, Spiegeln/Drehen, Zoom im Bild, Maximieren ✔; Ton (Perspektive wählbar, Lautstärke, stumm, Taste M; richtet sich selbst an der Uhr aus), Zeitversatz je Perspektive (Kontextmenü, je Rolle gemerkt, gilt auch für den Ton) ✔; Proxies (nur Verkleinern beim Dekodieren), eigene Layouts |
| L-4 Zeitleiste | ◐ | durchgehend, Lücken, „nur GPS“-Abschnitte, Ereignisse, Lesezeichen, In/Out, Tempokurve ✔; weitere Diagramme |
| L-5 GPS & Karte | ◐ | Strecke nach Tempo, Positionspfeil in Fahrtrichtung, Klick springt, Bereinigung (Kern), Online-Kacheln nach Zustimmung ✔, Offline-Karte als Streifen um die Fahrten (Vektorkacheln aus dem Protomaps-Build, eigene Darstellung mit Ortsnamen, auch Android) ✔; Korrektur von Hand, Quellenanzeige, Laden der Offline-Karte unter Android |
| L-6 Telemetrie | ◐ | Tesla (Tempo, Gang, Lenkung, Blinker, Bremse, Autopilot), Novatek-GPS, HUD, km/h oder mph ✔, OCR-Rückfall: „GPS aus der Einblendung lesen“ – Schrift der Kamera aus einer korrigierten Zeile lernen (je Bildgröße gespeichert), ganze Fahrt mit 1 Bild/s lesen, Ergebnis im Zwischenspeicher als Telemetrie (Pixelschrift am echten Testbild gelesen) ✔; automatischer OCR-Lauf beim Einlesen (Standard aus), Lesebereich von Hand, Uhrzeit aus der Einblendung |
| L-7 Sicherungen, Ereignisse | ◐ | Ordner/Namen/Tesla-Grund, nachgesichert, G-Spitzen, starkes Bremsen, Liste über alle Fahrten mit Filter, Schwellen einstellbar (ohne neue Auswertung) ✔; Standardwerte an echten Fahrten prüfen (D-3) |
| L-8 Filtern, Suchen | ◐ | Kalender (Monat, Tage mit Fahrten), nur gesicherte, benannte Orte (Rechtsklick in die Karte) und „Fahrten über Ort X“, Kartenausschnitt, mit Ereignissen, Tempo über X, Mindestdauer, Freitext über Datum, Notizen, Orte, Ereignisse, Start- und Zielort (ohne Netz aus der Offline-Karte), Schlagwörter (#wort in Notizen) ✔; Fahrten von Hand trennen/zusammenführen, Profil/Kamera |
| L-9 „Was war hier?“ | ✔ | Zeitraum-Schieber |
| L-10 Durchfahrten vergleichen | ◐ | zwei Durchfahrten aus „Was war hier?“, ortsgleich synchron, Zeitdifferenz ✔; mehr als zwei, Einstieg aus zwei markierten Fahrten, nur Telemetrie |
| L-11 Gefahren vs. erlaubt | ◐ | Overpass nach Zustimmung, Zwischenspeicher je Zelle, Zuordnung mit Fahrtrichtung, Schild im HUD, Überschreitungen in der Zeitleiste, Toleranz einstellbar ✔ (hier nur mit nachgebauten Daten geprüft – Overpass über den Cloud-Proxy nicht erreichbar); Marker auf der Karte, Offline-Vorabladen |
| L-12 Interessante Stellen | ◐ | Signale G-Spitze, Bremsen, Ausweichbewegung (neu im Kern), Tempoüberschreitung, laute Stellen und Hupen/Signaltöne aus dem Ton (Profil je Datei im Zwischenspeicher, Schwellen einstellbar); Vorschläge übernehmen/verwerfen/In/Out, einzeln schaltbar ✔; Ton-Schwellen an echten Fahrten prüfen (D-11) |
| L-13 Zuschnitt | ✔ | paketgenau wie ffmpeg; Zuschnitte als eigene Einträge (Zielordner, getrennt von der Originalfahrt, GPS aus der Begleitdatei), Filter „nur Zuschnitte“, „Original zeigen“ ✔; Namensvorlage, an Dateigrenzen SPS/PPS wie die Kommandozeile (Bericht 2026-12-02) |
| L-14 Einsendung | ◐ | Kanäle als Beschreibungsdatei (Webformular/HTTP-Upload mit Vorlagen, E-Mail), Bedingungen bestätigen (versioniert), Vorgaben prüfen, Angaben je Kanal gemerkt, Senden nur auf Klick mit Fortschritt/Abbrechen, Telemetrie mitsenden, Historie ✔ (`docs/08-Einsendung.md`); Anonymisieren, YouTube, WASM-Erweiterungen, wiederaufnehmbares Hochladen |
| L-15 Lesezeichen | ◐ | Lesezeichen mit Notiz, Notiz zur Fahrt, Schlagwörter als „#wort“ (Filter, Suche, Knopf zeigt alle Fahrten damit), Export aller Notizen und Lesezeichen als CSV ✔; Notizen an Gruppen, Markierungen im Bild |
| L-16 Export | ◐ | GPX/KML/CSV, Standbild, ganze Ansicht ✔; Video mit Einblendungen (zweite Stufe) |
| L-17 Einstellungen, Automatiken | ◐ | Schalter für alle vorhandenen Automatiken, Statusleiste mit laufenden Arbeiten und Automatiken zum Pausieren, Erscheinungsbild folgt dem Systemthema (hell/dunkel, auch Offline-Karte und Zeitleiste; fest umstellbar) ✔; Live-Wechsel des Systemthemas auf echten Desktops prüfen (D-7), Einstellungen je Profil |
| L-18 Mehrsprachigkeit | ◐ | Deutsch/Englisch, Zahlen/Datum ✔; Zeitzone je Profil |
| L-19 Profile | – | |
| Hardware-Dekodierung | ◐ | VA-API/CUDA/D3D11VA/VideoToolbox eingebaut, Rückfall geprüft; Messung auf echter Hardware offen |
| Android | ◐ | APK (aarch64, x86_64) startet die Demo im Emulator der CI (Bildschirmfoto, kein Absturz) ✔, schmale Ansicht für Hochformat (Reiter Fahrten/Video/Karte, Menü) ✔; Bedienung per Touch auf echtem Gerät prüfen, Videos über den Speicherzugriff des Systems, FFmpeg für Android |
| L-0.1a Portable Ausgaben | ◐ | Release-Workflow baut AppImage (67 MB, unter Xvfb gestartet), Windows-ZIP (EXE + FFmpeg-8.1-DLLs) und Einzel-EXE (14 MB, FFmpeg und C-Laufzeit statisch, nur System-DLLs) ✔, portabler Betrieb über `portable.txt` ✔; Test auf echtem Windows und echtem Linux-Desktop (D-9) |
