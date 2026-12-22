# Desktop-Backlog

Aufgaben, die auf dem **Rechner des Nutzers** besser gehen als in der Cloud – wegen echter Hardware (GPU,
Bildschirm), **echter Dashcam-Clips und der Speicherkarte** (nur lesend!) oder eines Netzes ohne Proxy. Die
Cloud-Sitzung trägt neue Aufgaben hier ein; der Desktop-Agent arbeitet sie ab.

## Für den Desktop-Agenten

0. **Aktuell zuerst D-16** (Nachtest der Befunde aus D-11, D-12 und D-15).
1. Erst den **Desktop-Test** nach `03-Testanleitung-Desktop.md`, falls es für den aktuellen Stand noch keinen
   Bericht unter `berichte/` gibt (Commit-Stand im Bericht vergleichen).
2. Dann die **offenen Aufgaben** unten, von oben nach unten. Je Aufgabe: Status auf `in Arbeit` setzen, erledigen,
   Ergebnis nach `berichte/<Datum>-<ID>.md`, Status auf `erledigt` (oder `blockiert: Grund`).
3. Alles auf den Zweig `test/<system>-JJJJ-MM-TT` committen und pushen; keinen Pull Request. Dem Nutzer am Ende
   kurz sagen, was erledigt ist und was blockiert.
4. Die Regeln der Testanleitung (Abschnitt 0) gelten auch hier: **nichts auf die Karte schreiben**, keine echten
   Clips, Koordinaten, Kennzeichen oder Bildschirmfotos echter Aufnahmen ins Repository – nur Zahlen und Befunde.
5. **Entwickeln ist erlaubt** (gleiches Modell wie in der Cloud): Fehler, die sich mit echten Clips oder der Karte
   zeigen, selbst beheben – Ursache im Bericht beschreiben (Befehl, Ausgabe, Erwartung), den Fall **synthetisch**
   als Test nachbauen (nur relative Lagen, keine echten Koordinaten oder Zeiten), Prüfungen aus `CLAUDE.md` vor
   jedem Commit, auf dem Zweig `test/…`. Änderungen an der Auswertung gehören nach `dashcam-core` (eigener Zweig
   gleichen Namens, `rev` in `Cargo.toml` nachziehen). Größere Umbauten erst beschreiben und dem Nutzer vorschlagen.

## Welche Aufgaben unter Windows?

Unter **Windows**: erst Testanleitung Abschnitt „Windows“ (W.1–W.5), dann **D-9** (Windows-Teil), **D-1**
(W.3: Leistung mit D3D11VA), **D-8** Punkte 1, 6, 7 und 8 (Speicher, Zuschnitte, Dateigrenze, Karte/Liste/Einstellungen), **D-10** (OCR, falls Clips ohne Telemetrie da sind), **D-11** (Ton über WASAPI), **D-7**
(Erscheinungsbild: Windows-Einstellungen → Personalisierung → Farben). Die übrigen Aufgaben gelten für Linux. Status
in der Tabelle mit „(Windows)“ ergänzen, z. B. „erledigt (Windows)“.

## Aufgaben

| ID | Status | Aufgabe |
|---|---|---|
| D-1 | erledigt (VM ohne GPU, s. Bericht) | Leistung (Spike S1) mit echter Hardware |
| D-2 | erledigt | Import und Einlesen mit der echten Karte |
| D-3 | erledigt | Schwellen für Ereignisse an echten Fahrten prüfen |
| D-4 | erledigt (nur Viofo) | Zuschnitt echter Clips gegen die ffmpeg-Kommandozeile |
| D-5 | erledigt (2 von 4 Fahrten, Overpass 502) | Tempolimits (Overpass) mit echten Fahrten |
| D-6 | erledigt | Offline-Karte mit der eigenen Bibliothek laden, Größe und Darstellung prüfen |
| D-7 | teilweise (Windows: kein Live-Wechsel, s. Bericht 2026-12-09-windows) | Erscheinungsbild folgt dem Systemthema (hell/dunkel) |
| D-8 | teilweise (Windows: 1, 7, 8 – s. Bericht 2026-12-09-windows) | Nachtest nach den Korrekturen aus dem Bericht 2026-12-02 |
| D-9 | erledigt (Windows; nur HW-Dekodierung offen – s. Bericht 2026-12-09-windows) | Portable Ausgaben (AppImage, Windows-ZIP, Einzel-EXE) ausprobieren |
| D-10 | erledigt (über D-13, s. Bericht 2026-12-04-D-13) | OCR-Rückfall mit echten Clips ohne eingebettete Telemetrie |
| D-11 | erledigt (ohne Ohr, Messung s. Bericht 2026-12-04-D-11) | Ton echter Clips: hörbar, synchron zum Bild, über Dateigrenzen; Zeitversatz je Perspektive; laute Stellen/Hupen |
| D-12 | teilweise (2, 8, 10, 11, 16–18 + Export; s. Bericht 2026-12-04-D-12) | Bedienung neuer Funktionen: eigene Layouts, Notizen/Schlagwörter, Namensvorlage für Zuschnitte, Duplikate, Einlesen abbrechen, Vergleich vorgemerkter Fahrten, GPS-Korrektur, Fahrten trennen/zusammenführen, Einrasten, Überschreib-Schätzung und Import-Ordnerstruktur, Profile, Vorschläge zum Nachsichern, Diagramme, Markierungen im Bild, Videoexport, Proxies |
| D-13 | erledigt (Befunde s. Bericht 2026-12-04-D-13) | **Zuerst (Sitzung mit der neuen Speicherkarte):** Karte einlesen/importieren, OCR mit Tesseract und gelernter Schrift an Kameras ohne eingebettetes GPS (VANTRUE, Pixelschrift), Nachtest der OCR-Korrekturen |
| D-14 | erledigt (s. Bericht 2026-12-04-D-14) | Nur mit Zustimmung des Nutzers: OCR-Vergleich Tesseract gegen ocrs (Rust-OCR) an echten Einblendungen |
| D-15 | erledigt (Befunde s. Bericht 2026-12-04-D-15) | **Zuerst:** Nachtest der Befunde aus D-13 (MPH, Dazulernen, Treppen-Spur, „W“, Abbrechen, Import neben der Vorschlagssuche) |
| D-16 | fast erledigt (s. Bericht 2026-12-08-D-16; 3, 5, 11, 47, Sprung, Piepton-Häufung, Aufnahmelücke, Hinweis-Fenster behoben; offen: 9 Gesten, 22 Browser, 39 bei 429, 40, 48) | **Zuerst:** Nachtest der Befunde aus D-11, D-12, D-15 (OCR-Fehllesungen, Hupen, Tempolimits ohne Antwort, Export-Feld, Zeitversatz eintippen) und ocrs im Player |

### D-13 Neue Speicherkarte und OCR (vor allen anderen offenen Aufgaben)

Stand: neuester Commit auf Zweig `claude/sharp-cannon-pkzaun` (mindestens „OCR-Lauf lernt die Schrift aus stimmigen
Tesseract-Lesungen dazu“). Selbst bauen
(`cargo build --release`) oder das AppImage aus dem Release-Workflow nehmen. **Nichts auf die Karte schreiben.**

1. **Tesseract bereitstellen:** `tesseract --version` (sonst `sudo apt install tesseract-ocr tesseract-ocr-eng`).
   In den Einstellungen → „Texterkennung (OCR)“ muss „Gefunden: …“ stehen.
2. **Karte:** Speicherkarte erkennen lassen, Import (nur gesicherte) in einen Testordner, danach den Ordner
   einlesen. Kamera(s), Zahl der Dateien/Fahrten, Dauer des Einlesens, Auffälligkeiten notieren.
3. **OCR mit Tesseract (ohne Anlernen):** Eine Fahrt ohne GPS öffnen (z. B. VANTRUE mit gelber Einblendung),
   „GPS aus der Einblendung lesen“. Werden Tempo/Position/Uhrzeit sofort erkannt (Zeile unter „Noch keine Werte“)?
   Sind die Zeichen unter der Zeile orange vorbelegt? Dann „Ganze Fahrt lesen“: Dauer je Minute Video, Zahl der
   Sekunden mit Werten, erscheint die Spur auf der Karte und ist sie plausibel (keine Sprünge)? Danach „Alle Fahrten
   lesen“ für höchstens ~20 Dateien starten und abbrechen können; Zeit je Datei notieren.
   Neu: Der Lauf lernt aus stimmigen Tesseract-Lesungen die Schrift dazu und liest danach ohne Tesseract – die
   ersten Sekunden sind langsamer, danach sollte es deutlich schneller gehen. Stimmen die Werte auch nach dem
   Wechsel (keine plötzlich falschen Ziffern)?
4. **Front verdeckt / andere Perspektive:** Bei Fahrten mit mehreren Perspektiven: Liest der Player auch, wenn die
   Front keine Einblendung hat (Perspektive im Dialog umstellen)?
5. **Pixelschrift (falls Kamera vorhanden):** Tesseract liest sie schlecht – Schrift lernen (Zeichen tippen,
   „Lernen“), ggf. „Vorlagen übernehmen …“ mit der lokalen `ocr_pixel.json` der udcc-App. Wie viele Zeichen muss
   man tippen, bis Tempo und Position erkannt werden? Danach „Ganze Fahrt lesen“.
   Neu: Datum und Uhrzeit am Zeilenanfang schlägt der Player aus der Dateizeit selbst vor (orange) – stimmen sie,
   und in welchem Format zeigt die Kamera das Datum?
   Neu: Die aus der Uhrzeit geratenen Ziffern belegen auch Position und Tempo vor (orange); fehlende Ziffern lernt
   der Lauf aus der Uhrzeit der Datei selbst dazu. Reicht es also, nur die Buchstaben (N, E, km/h …) und den Punkt
   zu tippen? Stimmen die Werte im Lauf danach?
6. **Nachtest Korrekturen:** Zeichen, die einen hellen Hintergrund berühren (Äste, Leitplanke), dürfen nicht mehr
   verloren gehen („N 50.0…“ statt „N5 .0…“); „Kein Zeichen“ in einer Lücke behält das Leerzeichen.
7. Laufzeiten, Erkennungsraten (z. B. „52 von 60 Sekunden mit Position“) und Fehlermeldungen in
   `berichte/<Datum>-D-13.md`; **keine Koordinaten, Kennzeichen, Namen aus der Einblendung oder Bildschirmfotos
   echter Aufnahmen** – nur Zahlen und Beschreibungen. Danach mit D-10, D-8, D-11, D-12 weitermachen.

### D-15 Nachtest der Befunde aus D-13

Stand: neuester Commit auf `claude/sharp-cannon-pkzaun` (mindestens „D-13-Befunde: MPH, Dazulernen ohne Tempo,
Treppen-Spur …“). Dieselbe Karte bzw. die importierte Bibliothek; vorher die beiseitegelegte Schrift **nicht**
zurücklegen (ohne Anlernen beginnen). Alte OCR-Ergebnisse in `~/.cache/dashcam-player/ocr/` beiseitelegen.

1. **MPH (Befund 1):** Dialog zeigt jetzt auch das Tempo (in km/h umgerechnet, 63 MPH ≈ 101,4 km/h)?
2. **Dazulernen (Befund 2):** „Alle Fahrten lesen“ für ~20 Dateien: Wird der Lauf nach den ersten Dateien deutlich
   schneller als ~50 s je Minute Video? Stimmen die Werte danach noch (Gegenprobe wie in D-13 an einigen Sekunden)?
3. **Treppe (Befund 3):** Spur auf der Karte ohne Stufen, Tempo aus der Spur plausibel (keine ~600 km/h)?
4. **„W“ (Befund 4):** Zerfällt das „W“ im Dialog noch? Falls ja: mit „Bruchstück“ verbinden, lernen – liest die
   gelernte Schrift danach ohne Tesseract eine Position (mit richtigem Vorzeichen)?
5. **Abbrechen (Befund 7):** „Alle Fahrten lesen“ nach einigen Dateien abbrechen – zeigt die geöffnete Fahrt danach
   ihre Spur? Eine schon gelesene Datei mit abgeschaltetem Tesseract erneut lesen: Die Spur bleibt erhalten?
6. **Import (Befund 5):** Import mit offenem Kartenfenster: Kopiert er jetzt mit voller Geschwindigkeit (~30 MB/s)
   und erscheinen die Vorschläge zum Nachsichern erst danach?
7. `cargo test --workspace` (Befund 6: `karten_erkennen` mit eingesteckter Karte).
8. Bericht `berichte/<Datum>-D-15.md` (Regeln wie D-13: keine Koordinaten, Kennzeichen, Namen, Bildschirmfotos echter
   Aufnahmen).

### D-16 Nachtest der Befunde aus D-11, D-12 und D-15

Stand: neuester Commit auf `claude/sharp-cannon-pkzaun` (mindestens „D-11/D-12/D-15-Befunde …“). Regeln für den
Bericht wie D-13.

1. **OCR (D-15):** Die Datei mit den hellen Spiegelungen erneut mit „Ganze Fahrt lesen“ (ohne gelernte Schrift,
   mit Tesseract): keine „7“ statt „1“ mehr, keine Sprünge > 180 km/h? Am Dateianfang kein doppeltes Tempo mehr?
   Danach 20 Dateien wie in D-15: Zeit und Sprünge zählen.
2. **Hupen (D-11):** Dieselbe Fahrt (Stimmen im Auto): Wie viele „Hupe oder Signalton“ jetzt (vorher 7 Fehlalarme)?
   Wird eine echte Hupe (falls vorhanden) noch gefunden? Das Tonprofil wird beim ersten Öffnen neu berechnet.
3. **Tempolimits (D-12):** Ohne Netz zu Overpass (z. B. `overpass-api.de` in `/etc/hosts` auf 127.0.0.1 – nur mit
   Zustimmung; sonst überspringen): Erscheint nach wenigen Minuten „Tempolimits nicht verfügbar: …“ statt endlos
   „0 von n“?
4. **Videoexport (D-12):** Drei Perspektiven im Raster: Tempo/Uhrzeit und Strecke liegen jetzt im freien vierten
   Feld, keine Perspektive wird verdeckt? Ist die Uhrzeit im Export noch 1 s vor der Kamera-Einblendung?
5. **Zeitversatz eintippen (D-11/D-12):** Bitte genau beschreiben, was passiert (Menü schließt? Wert springt zurück?
   Erst beim Schließen?) – die Ursache ließ sich in der Cloud nicht nachstellen.
6. **ocrs im Player (neu, nach D-14):** Einstellungen → „Texterkennung (OCR)“ → „Modelle laden (etwa 12 MB)“
   (lädt nur auf Klick, prüft die SHA-256). Danach muss „Modelle geladen – ocrs liest.“ stehen. Dieselbe Datei wie in
   Punkt 1 und die Kamera mit Proportionalschrift (D-13) mit „Ganze Fahrt lesen“ (ohne gelernte Schrift): Sekunden
   mit Position, Sprünge, Zeit je Minute Video – im Vergleich zu Tesseract (ocrs in den Einstellungen aus). Im
   AppImage ohne installiertes Tesseract prüfen, dass ocrs allein reicht.
7. **Foto beim Sichern (neu):** Auf der Karte eine Aufnahme per Knopf sichern (die Kamera legt dabei meist ein Foto
   ab) und eine per Klopfen (G-Sensor). Nach Import und Einlesen: Steht bei der ersten „manuell“, bei der zweiten
   weiter „G-Sensor“ bzw. kein Grund? Wurde das Foto mitkopiert? Kamera, Ordner und Namen der Fotos notieren (ohne
   Bildinhalte).
8. **Einblendung im Video:** Bei Aufnahmen mit nur Tempo (Novatek/OCR) ist der dunkle Kasten unten links nur so breit
   wie „NN km/h“ (vorher immer 420 Punkte).
9. **Zoomen per Geste:** Video und Karte mit zwei Fingern (Touchscreen bzw. Touchpad) und mit Strg+Mausrad zoomen.
10. **Datei im Dateimanager:** Unten neben der Kamerazeit steht der Name der laufenden Datei; Klick (bzw. im
    Kontextmenü einer Perspektive „Im Dateimanager zeigen“) öffnet den Dateimanager mit der Datei markiert (unter
    Linux über `org.freedesktop.FileManager1`, sonst nur den Ordner). Welcher Dateimanager, wurde markiert?
11. **G-Sensor:** Bei Kameras, die ihn mitschreiben (Viofo A119 V3/A129, Tesla), zeigt die Zeitleiste eine zweite,
    lila Kurve. Passt sie zu den Vorschlägen „G-Kraft-Spitze“/„starkes Bremsen“? Welche Kamera liefert ihn?
12. **Alle Fahrten auf der Karte:** Knopf „Alle Fahrten“ in der Karte: Erscheinen alle Strecken der Bibliothek?
    Wie flüssig ist das bei der ganzen Bibliothek (Zahl der Fahrten notieren)? Überfahren hebt eine Strecke hervor,
    Klick öffnet die Fahrt an der Stelle; mit „nur im Kartenausschnitt“ und anderen Filtern kombinieren.
13. **Vergleich zweier Durchfahrten (neu abgeglichen):** Zwei Fahrten derselben Strecke vergleichen, die vorher ab
    einer Stelle auseinanderliefen. Bleiben beide Bilder bis zum Ende ungefähr an derselben Stelle? Wo sich die Wege
    trennen, soll „Diese Fahrt hat diese Stelle nicht“ stehen und die Kurve eine Lücke haben. Hat die erste Fahrt im
    Tempo-Diagramm lange waagrechte Stücke (vorher bei ≈ 92 km/h über 13 km), die GPS-Spur dieser Fahrt auf der
    Karte ansehen (Lücke, Sprünge?) und im Bericht ohne Koordinaten beschreiben.
14. **Klick ins Video:** Ein Klick in eine Perspektive (und in eine Kachel im Vergleich) hält an bzw. spielt weiter;
    Doppelklick maximiert weiterhin, Ziehen im gezoomten Bild verschiebt, ohne anzuhalten.
15. **Vantrue E2 (GPS eingebettet):** Die E2 speichert GPS und G-Sensor in der Datei (eigener freeGPS-Aufbau mit
    NMEA-Satz), bisher galt sie als „ohne GPS“. Einen Ordner mit E2-Aufnahmen einlesen: „GPS: eingebettet (Novatek)“,
    Spur, Tempo und lila G-Kurve ohne OCR? Stimmt das Tempo mit der Einblendung überein? Aufnahmen ohne GPS-Fix
    (Tiefgarage, Kaltstart) und Parkmodus-Aufnahmen ansehen. Die GPS-Zeit ist UTC – passt die Uhrzeit der Fahrten
    zur Kamerauhr bzw. zur Zeitzone im Profil?
16. **Zeitleiste zoomen:** Lange Fahrt (≥ 30 min): Mausrad bzw. zwei Finger über der Zeitleiste zoomen,
    Umschalt+Rad bzw. waagrecht wischen verschiebt, Übersichtsleiste darunter ziehen, „Ganze Fahrt“. Läuft der
    Ausschnitt beim Abspielen mit? Springt ein Klick auf ein Ereignis außerhalb des Ausschnitts dorthin?
17. **Karte groß:** Knopf unter „−“ öffnet die Karte in einem eigenen Fenster (Größe ziehen), Schließen bzw.
    „Zurück in die Seitenleiste“. „Alle Fahrten“ auf der Online-Karte gut zu sehen (Magenta mit hellem Saum)?
18. **Systemthema:** Erscheinungsbild „wie das System“, dann im System hell/dunkel umschalten (GNOME/KDE): Wechselt der
    Player sofort? (seit D-16 direkt per D-Bus/zbus, kein `gdbus`-Prozess mehr)
19. **Bild im Bild:** Klick ins große Front-Bild: Die kleinen Fenster bleiben sichtbar. Fahrtenliste mit vielen
    Fahrten: Scrollbalken am rechten Rand.
20. **Eine Sicherung = ein Ereignis (Vantrue):** Ordner mit Vantrue-Aufnahmen, einmal manuell gesichert: Steht in der
    Fahrt nur noch **ein** „Gesichert: manuell“ (zur Zeit des Fotos) statt „G-Sensor“ und 30 s später „manuell“?
    Eine echte G-Sensor-Sicherung (Klopfen) ohne Foto: „Grund unbekannt“ (der Ordner `Event` verrät ihn nicht).
21. **Ordner-Ablauf (neu):** Einstellungen → „Ordner-Ablauf“: „Ungesichtet“, „Clips“ und „Eingesendet“ wählen,
    „Verschieben und Papierkorb … erlauben“ einschalten. Liegen die Aufnahmen in „Ungesichtet“ jetzt einzeln (nicht mehr
    über Pausen zu einer Fahrt verbunden)? Eine schneiden (Feld „Freier Text“, ggf. „{text} anhängen“), danach im
    Zuschnitt-Dialog „Original in den Papierkorb“ – landen die Dateien im Papierkorb des Systems und lassen sich
    zurückholen? Eine andere über „Ablage“ → „Ungesichtet“ → „Verwerfen …“.
22. **Herausziehen (neu):** „Ablage“ → „Clips“ → Clips wählen → „Herausziehen“. Linux: Es öffnet sich ein kleines
    Fenster „Clips herausziehen“ – von dort in ein Upload-Feld im Browser (Firefox und Chromium) und in den Dateimanager
    ziehen. Klappt das unter Wayland und unter X11? Windows: direkt mit gedrückter Maus vom Knopf „Herausziehen“ ins
    Browserfenster. Danach Kanal wählen und „Verschieben …“: liegen Clip und `.gps.json` in „Eingesendet/<Kanal>“?
23. **Vergleich an Kreuzungen (neu):** Zwei Durchfahrten mit Halt an einer Ampel bzw. Stau vergleichen: Spult die zweite
    dort noch hin und her? Wartet sie, wenn nur die erste hält? Ton je Kachel ein-/ausschalten.
24. **Einstellungen und Assistent (neu):** Einstellungsfenster mit Bereichen links, Schaltern und Erklärtexten – passt
    es auf kleine Bildschirme (1366×768) und unter Windows mit Skalierung 125/150 %? Einrichtungsassistent: mit
    leerem Konfigurationsordner starten (Linux: `XDG_CONFIG_HOME=$(mktemp -d)`), durchklicken, „Fertig“ – kommt er beim
    nächsten Start nicht wieder? Schließen mit X – kommt er wieder? Sprache im ersten Schritt wechseln.
25. **Ton bei anderem Tempo (neu):** Eine Fahrt mit Ton bei 0,5×, 2×, 4× und 16× abspielen: Ton hörbar, gleiche
    Tonhöhe, ohne Knacken, bleibt synchron zum Bild (z. B. Hupe oder Blinker)? Schalter „Ton auch bei Zeitlupe und
    schnellem Vorlauf“ aus – schweigt er dann? Nach dem Update erscheint der Assistent nur mit „Wiedergabe“.
26. **Piepton der Dashcam (neu):** Gesicherte Aufnahmen (Knopf und G-Sensor, je Kamera) mit „Interessante Stellen
    vorschlagen“ öffnen: Erscheint „Piepton der Dashcam – vermutlich gesichert“ genau am Piep? Falsche Treffer
    (Blinker, Musik, Warnton des Autos)? Tonhöhe und Länge des Pieps je Kamera notieren (für die Schwellen).
27. **Fahrten über Karte und Bibliothek (neu):** Gesicherte Aufnahmen nach „Ungesichtet“ verschieben, Karte eingesteckt
    lassen. Bibliothek: Erscheint die ganze Fahrt mit den ungesicherten Aufnahmen der Karte davor und danach? Karte
    durchsehen: Sind die verschobenen Aufnahmen wieder Teil der Fahrt? Karte ziehen – wird neu eingelesen, ohne Fehler?
    Wie lange dauert das Ergänzen bei einer vollen Karte?
28. **Tempolimits schneller (neu):** Tempolimits für eine längere Fahrt (Stadt und Land) abrufen: Wie lange dauert es
    jetzt (vorher „absurd langsam“)? Stimmen die Limits weiterhin, auch an Zellgrenzen? Zwischenspeicher liegt jetzt
    unter `~/.cache/dashcam-player/tempolimits/zellen-0.01/`.
29. **Volle Auflösung (neu):** Bisher wurde jede Perspektive auf 1280 Pixel Breite verkleinert. Fahrt mit 4K- bzw.
    1440p-Front abspielen: Ist die Front jetzt scharf (maximieren, im Bild zoomen)? Läuft die Wiedergabe mit allen
    Perspektiven flüssig (CPU-Last, Hänger)? Einstellungen → Wiedergabe → Auflösung auf „höchstens 1920“ bzw.
    „höchstens 1280“ stellen – wirkt das sofort, ohne dass die Stelle springt? Flimmert das verkleinert gezeigte
    Bild in kleinen Fenstern (Mipmaps)?
30. **Platzhalter `{original}` (neu):** Zuschnitt mit Vorlage `{original}_{perspektive}` bzw.
    `{Original Dateiname}`: Tragen die Ergebnisse den Namen der ersten Originaldatei der jeweiligen Perspektive?
    Bei einem Ausschnitt über eine Dateigrenze: der Name der ersten Datei?
31. **Unbekannter Ort (neu):** Zuschnitt mit `{datum}_{ort}_{perspektive}` an einer Fahrt ohne GPS bzw. ohne
    Offline-Karte: Heißt die Datei `…_?_Front.mp4` (unter Windows mit breitem Fragezeichen „？“)? Ersatz in den
    Einstellungen (Bibliothek → Zuschnitt → „Unbekannter Ort“) ändern bzw. leeren – wirkt das im nächsten Dialog?
    Lässt sich eine solche Datei unter Windows normal öffnen, kopieren und einsenden?
32. **Begleitdateien neben Clips (neu, Opt-in):** Einstellungen → Bibliothek & Ablage → „Begleitdateien (.gps.json)
    neben die Clips schreiben“ einschalten. Liegt nach kurzer Zeit neben jedem Front-Video mit GPS eine `.gps.json`
    (Meldung unten), nicht aber neben Heck-Videos, Videos ohne GPS und auf der Karte? Wird danach nur einmal neu
    eingelesen (keine Schleife)? Ausgeschaltet: wird nichts mehr geschrieben?
33. **„nur Speicherkarte“:** ersetzt durch Punkt 56 (der Filter steht jetzt beim Durchsehen der Karte).
34. **Vergleich entlastet (neu):** Zwei Fahrten mit hochauflösender Front vergleichen (Einstellung „Auflösung“ auf
    „wie aufgenommen“). Läuft der Vergleich jetzt flüssig (Einstellungen → Wiedergabe → „Im Vergleich“ ist ab Werk
    „höchstens 1280 Pixel breit“; weitere Fahrten dekodieren nur noch ihr Frontbild)? CPU-Last vorher/nachher grob
    notieren. Vergleich schließen: kommt die volle Auflösung zurück?
35. **Tempo vorgeben (neu):** Im Vergleich unter einer anderen Fahrt „Tempo vorgeben“ – läuft danach diese Fahrt in
    Echtzeit an derselben Stelle weiter und die übrigen folgen ihr? Bleibt die Wiedergabe dabei an bzw. aus?
36. **OCR mit Spiegelung (neu):** Die Kamera, bei der bisher nur Datum/Uhrzeit gelesen wurde (helle Spiegelung bzw.
    Motorhaubenkante läuft durch die Einblendung): „GPS aus der Einblendung lesen“ – werden jetzt auch Tempo und
    Koordinaten gelesen (ggf. nach Lernen an einem Bild)? Nur Zahlen in den Bericht, keine Bilder mit Koordinaten.
37. **Karte „Alle Fahrten“ (neu):** Mit vielen Fahrten (auch solchen mit OCR-GPS) „Alle Fahrten“ einschalten. Laufen
    noch Striche quer über die Karte? Ist der Knopf eingeschaltet deutlich gefärbt (hell und dunkel)?
38. **Layout „Rückspiegel“ (geändert):** Fahrt mit Front und Heck, Layout „Rückspiegel“. Steht das Heckbild gespiegelt
    oben in der Mitte als breiter Streifen (volle Breite, mittleres Drittel der Höhe)? Lässt er sich durch Ziehen im
    Heckbild nach oben/unten verschieben, und bleibt die Lage nach einem Neustart? Ist der Streifen groß genug? Bei
    eingeschaltetem „Spiegeln“ für Heck: bleibt es gespiegelt (nicht doppelt)?
39. **Overpass (neu):** Tempolimits für eine lange Fahrt und gleichzeitig „Vorab laden“ starten. Laufen die Abfragen
    nacheinander (nie zwei zugleich), und gibt es weniger 429-Fehler? Bei 429: wartet der Player die von
    `/api/status` genannte Zeit?
40. **Gesicherte Videos löschen (neu, ersetzt „Karte leeren“ aus Punkt 24):** echte Karte (möglichst Zweitkarte), deren
    gesicherte Videos schon importiert sind; einige Kopien in der Bibliothek in einen anderen Unterordner
    verschieben. Im Fenster der Karte „Gesicherte Videos löschen …“ (ohne Einstellung immer da): erscheint erst die
    Warnung, lässt sich „Endgültig löschen“ erst nach dem Haken drücken? Stimmt die Zahl, werden auch die
    verschobenen Kopien gefunden? Danach: fehlen nur Videos aus den Gesichert-Ordnern (RO/Event/SavedClips), bleiben
    Daueraufnahmen, Parkmodus und Fotos? Unter Windows: werden schreibgeschützte (RO) Dateien gelöscht? Nimmt die
    Kamera danach normal auf?
41. **Piepton der Dashcam (geändert):** Fahrten mit Blinker, Scheibenwischer und gesicherten Aufnahmen (Knopf bzw.
    G-Sensor), Vorschläge an. Erscheint „Piepton der Dashcam“ nur noch beim echten Sichern, nicht mehr beim Blinken
    oder Wischen? Falls ein echter Piepton fehlt: ab welcher Einstellung „Spitze ab … dBFS“ wird er gefunden (Zahl in
    den Bericht)? Die ersten Fahrten nach dem Update werten den Ton einmal neu aus.
42. **Diagramme ziehen (neu):** Diagramme Tempo und G-Kraft einschalten, am Strich über einem Diagramm nach oben
    ziehen: wird es höher, bleibt die Höhe nach einem Neustart, setzt ein Doppelklick sie zurück?
43. **Vergleich (geändert):** Zwei echte Durchfahrten vergleichen. Zeigt die Hauptansicht nur den Hinweis (kein Video,
    Last spürbar geringer als vorher)? „Weitere Perspektiven“ → Heck: erscheint es klein unter jeder Fahrt und läuft
    synchron? „Hier als Startpunkt“ an einer Ampel: stehen die Zeitabstände dort auf 0,0 s und zählen ab dort? Nach
    „Vergleich beenden“: sind die Perspektiven in der Hauptansicht wieder da? Zwei Fahrten, die zwischendurch
    verschiedene Wege nehmen: läuft das zweite Video auf dem Umweg gleichmäßig („Anderer Weg“, Tempo unter dem Bild)
    und kommt es zugleich mit dem ersten wieder an der gemeinsamen Stelle an – ohne Vorspulen und Warten? Eine Fahrt
    ohne GPS vormerken und mit einer anderen vergleichen: laufen beide gestreckt und enden zugleich?
44. **Vollbild-Knopf (neu):** In einem Perspektiven-Fenster den Knopf rechts in der Titelleiste (vier Ecken) drücken. Füllt die
    Perspektive die Videofläche und geht das Programmfenster ins Vollbild (Windows und Linux)? Zurück per Knopf, Esc
    und Doppelklick – kommt das Fenster in die alte Größe zurück? Hält ein Klick auf den Knopf die Wiedergabe nicht
    an? Dasselbe im Fenster „Durchfahrten vergleichen“ (Knopf links neben dem Kreuz): füllt es den Bildschirm, lässt
    es sich mit „Abspielen“/„Pause“ im Fenster bedienen, kommt es nach Esc an seine alte Stelle zurück?
45. **Eigene Fenster (neu):** Knopf links neben dem Vollbild-Knopf (Fenster mit Pfeil) in einer Perspektive, z. B.
    Heck: öffnet sich ein eigenes Programmfenster mit dem Heckbild, das sich auf einen zweiten Bildschirm ziehen
    lässt, und teilen sich die übrigen Perspektiven die Videofläche? Läuft es synchron, hält Klick/Leertaste an,
    schaltet Doppelklick dort Vollbild? Schließen des Fensters: ist die Perspektive wieder in der Videofläche?
    Dasselbe im Vergleich (Knopf in der Titelleiste, „Zurück ins Hauptfenster“). Unter Windows und Linux (X11 und
    Wayland) prüfen.
46. **Fahrten zum Vergleichen suchen (neu):** Rechtsklick auf eine Pendelfahrt → „Fahrten zum Vergleichen suchen“.
    Erscheinen die anderen Fahrten derselben Strecke (gleiche Richtung) mit plausibler gemeinsamer Strecke und
    Anteil, die Rückfahrten aber nicht? Wie lange dauert die Suche in einer großen Bibliothek? „Vergleichen“ startet
    den Vergleich mit den gewählten Fahrten.
47. **Vergleich springt bei einer Tunneldurchfahrt (Fehler, vom Nutzer gemeldet; SD-Karte nötig):** Zwei Fahrten
    durch denselben Tunnel am 07. und 08.12.2026, jeweils vormittags – im Vergleich läuft ein Video nicht sauber
    synchron, sondern springt. Kurz danach eine Autobahnausfahrt als Kleeblatt (die Strecke kreuzt sich selbst,
    Brücke über die Autobahn): dort scheiterte der Abgleich ganz. Außerdem: Nach dem Anhalten sprang das andere
    Video weiter ständig ein paar Sekunden vor und zurück – das ist im Code nicht nachvollziehbar, bitte im
    Protokoll festhalten (Spalte „gezeigt“). Mit dem neuesten Stand prüfen (Lücken überbrückt seit b1a953b,
    Kleeblatt und gleitendes Tempo seit dem Commit nach 58736df):
    - Beide Fahrten von der Karte einlesen (nur lesen), „Fahrten zum Vergleichen suchen“ an der ersten; vergleichen,
      ab etwa 1 km vor dem Tunnel abspielen. Springt es noch? Steht im Tunnel „Anderer Weg“, und welches Tempo zeigt
      „Wiedergabe …×“?
    - Protokoll aufnehmen: `DP_VERGLEICH_PROTOKOLL=/tmp/vergleich.csv` setzen und den Player daraus starten. Je Bild
      eine Zeile: Zeit der ersten Fahrt; je weitere Sollzeit, Art (Ortsgleich/Ueberbrueckt/Gestreckt/Frei),
      Tempoverhältnis, Zeit des tatsächlich gezeigten Front-Bildes, `sprung` bei einem Suchsprung. Die Zeilen um die
      Sprünge herum in den Bericht – auch während angehalten ist (Sollzeit fest, springt „gezeigt“?).
    - Die GPS-Spur im Tunnel beschreiben, **ohne Koordinaten**: Wie lange fehlt GPS (Zeitlücke), liefert die Kamera
      im Tunnel weiter Punkte (eingefroren, driftend, springend – Abstände in m zwischen Folgepunkten), Tempo laut
      Kamera, Länge der Lücke in m zwischen letztem Punkt davor und erstem danach.
    - Wenn möglich einen synthetischen Nachbau der Spuren (nur relative Lage, z. B. als Test in
      `dp-bibliothek/src/vergleich.rs`, Hilfsfunktion `linienzug`), der den Sprung zeigt – nichts von den echten
      Daten committen. Den Fehler dann selbst beheben (siehe Regel 5).
    - **Weitere Angaben des Nutzers:** Auf der Hinfahrt kommt später noch eine Routenabweichung – an den beiden Tagen
      zwei verschiedene Routen zum selben Ziel. Auf den **Rückfahrten** an denselben Tagen (abends) scheiterte der
      Vergleich ebenfalls an Tunneln, und an einer Stelle mit abweichender Route sprang ein Video eine Weile wild hin
      und her. Erwartung: Auf anderem Weg läuft das Video gleichmäßig („Anderer Weg“), der Zeitabstand zählt dabei
      gleichmäßig hoch bzw. runter, und an Ampeln und Kreiseln ändert sich das Tempo des zweiten Videos gleitend
      (seit dem Commit nach c3cbc02: zweifache Glättung, kurze Berührungen verschiedener Wege verworfen).

48. **Wiedergabe-Leistung (neu, auf echter Hardware messen):** Einstellungen → Wiedergabe → „Auflösung an die
    Größe anpassen“ (Standard an). Eine Fahrt mit allen Perspektiven im Raster abspielen, je einmal mit und ohne den
    Schalter: CPU-Last (`top`/Task-Manager) und ob es ruckelt. Dann: eine Perspektive zoomen (Mausrad) – wird sie nach
    kurzer Zeit scharf? Anhalten – volle Schärfe nach etwa ¼ s? Eine maximieren – laufen die anderen danach weiter,
    wenn man zurückschaltet (kurzer Stand, dann weiter)? Standbild speichern bei kleiner Ansicht – hat das PNG die
    volle Auflösung? Mit `dp-messung --durchsatz [--max-breite 480] [--schnell] DATEI` den Dekodier-Durchsatz einer
    echten Datei messen (Bilder/s) und in den Bericht.
49. **Eigenes Fenster – läuft das Hauptfenster weiter? (vom Nutzer gemeldet):** Nach dem Öffnen einer Perspektive
    oder des Vergleichs in einem eigenen Fenster „scheint der Player im Hintergrund im Hauptfenster weiterzulaufen“.
    In der Cloud zeigte das Hauptfenster nur noch die übrigen Perspektiven bzw. den Hinweis beim Vergleich. Prüfen,
    was genau zu sehen ist (Bildschirmfotos ohne echte Inhalte beschreiben) – und beheben, falls es ein Fehler ist.

50. **Piepton schmalbandig (geändert, SD-Karte bzw. Fahrten aus D-16):** Die Fahrt vom 08.12. mit Musik (dort fand
    der Player den echten Piep beim Sichern nicht, sonst rund 100 Fehltreffer) und die Fahrten 07.12. (Treffer bei
    0:01, breitbandig) und 04.12. (Halle, drei Treffer). Die Profile werden einmal neu berechnet. Wird der echte
    Sicherungs-Piep jetzt gefunden (Zeitpunkt und „n Pieptöne“ in den Bericht), bleiben die Fehltreffer weg?
    Falls nicht: im Spektrogramm Grundton, Oberton und Pulsabstand des echten Pieps notieren (nur Zahlen).
51. **Layout, Ortsnamen, Rückfall der Offline-Karte (neu):** Layout „Rückspiegel“ wählen, Player schließen und neu
    starten – steht es noch? Offline-Karte laden, Online-Karte erlauben und aus dem Streifen herauszoomen bzw.
    -schieben: erscheinen außerhalb Online-Kacheln (ohne Lücken an der Grenze, Quellenangabe beider Karten)? Ohne
    Online-Karte: leer wie bisher? In einem Gebiet mit nicht-lateinischer Schrift (z. B. Griechenland in der
    Weltübersicht): Namen lateinisch oder weggelassen, keine Kästchen?

52. **Windows-Nachtest (Bericht 2026-12-09-windows, nur Windows):**
    - Systemthema: Player mit „wie das System“ starten, dann in den Einstellungen von Windows zwischen hell und
      dunkel wechseln. Folgt der Inhalt jetzt innerhalb von etwa 2 s (nicht nur die Titelleiste)?
    - Ohne OpenGL 2 (Mesa-DLLs entfernen): erscheint ein Meldungsfenster mit dem Hinweis auf Grafiktreiber bzw.
      Mesa, statt dass sich der Player stumm beendet?
    - Bildschirm 1280 × 800: ist das Startfenster maximiert statt über den Rand zu ragen?
    - `dp-messung --hw`: meldet es bei fehlgeschlagener Hardware-Einrichtung (Basic Display Adapter) jetzt
      `software` statt `dxva2`? Mit echter Grafikkarte: welches Gerät (`d3d11va` erwartet)?
    - Zuschnitt: bleibt „Schneiden“ an seiner Stelle, wenn die Ergebniszeilen erscheinen? Mit `--fenster
      zuschnitt` kommt der Assistent nicht mehr dazwischen.

53. **Vergleich im Tunnel (vom Nutzer gemeldet):** In einigen Tunneln liefen die Clips kurz auseinander, vermutlich
    durch einzelne falsche oder verzögerte GPS-Werte. Abgleich lässt jetzt kurze Ausreißer (bis 20 s, B spränge vor
    und zurück) weg; wo GPS fehlt, steht „GPS-Lücke“ statt „Anderer Weg“. Mit den Fahrten vom 07.–09.12. die
    Tunnelstellen im Vergleich ansehen: laufen die Videos durch, ohne zu springen? Falls nicht: mit
    `DP_VERGLEICH_PROTOKOLL=…csv` die Zeiten um die Stelle festhalten (nur Zeiten, keine Koordinaten) und, wenn
    möglich, die GPS-Punkte dort beschreiben (eingefroren, Sprung, hinkt hinterher, Tempo 0?).

54. **Vergleich auf ausgelastetem Rechner (Windows, vom Nutzer gemeldet):** Beim Vergleich zweier Fahrten auf einem
    stark ausgelasteten Laptop liefen die Videos immer weiter auseinander; nach einer Pause sprangen sie wieder
    synchron. Ursache: Der Dekoder kam nicht mit, das gezeigte Bild fiel immer weiter hinter die Uhr zurück. Jetzt
    springt ein Strom ab 0,5 s Rückstand nach vorn (um die Dauer eines Sprungs voraus). Prüfen: Vergleich zweier
    Fahrten unter Last (z. B. zusätzlich ein Videoexport oder Tempo 2×), mehrere Minuten – bleiben die Videos
    beieinander (Abstand der Uhrzeit-Einblendungen unter etwa 1 s)? Ruckelt es dabei stark (häufige kleine
    Sprünge)? Mit `DP_VERGLEICH_PROTOKOLL=…csv` die Spalte „gezeigt“ gegen die Sollzeit festhalten.

55. **70mai X800 (Karte des Nutzers):** Karte einstecken (bzw. als Ordner öffnen). Zeigen die Fahrten eine Strecke
    auf der Karte, Tempo und G-Kraft (Quelle „GPS: 70mai“)? Stimmt die Position im Bild mit dem Pfeil auf der Karte
    überein (auf etwa 1–2 s)? Import nur der gesicherten: Liegt neben jedem kopierten `EV…F.MP4` eine `.gps.json`,
    und zeigt die Bibliothek danach dieselbe Strecke? Heckvideos (`…R.MP4`) als zweite Perspektive derselben
    Aufnahme? Im Bericht nur ja/nein und Zahlen, keine Koordinaten oder Ortsnamen.
56. **Filter „nur Speicherkarte“:** Er steht jetzt nur beim Durchsehen einer Karte („Speicherkarte“ → „Karte
    durchsehen“; Überschrift links „Speicherkarte“), nicht mehr in der Bibliothek. Angehakt: Verschwinden genau die
    Fahrten, die schon vollständig importiert sind? Bleiben Fahrten mit nur ungesicherten Aufnahmen stehen? Haken weg:
    wieder alle Fahrten der Karte?
57. **Einlesen mit Vorschau und genauer Statuszeile (vom Nutzer gemeldet):** Bibliothek mit vielen Fahrten, dazu
    neue Clips nach „Ungesichtet“ kopieren (oder die Karte durchsehen, wenn ein Teil schon eingelesen war).
    Erscheinen die schon bekannten Fahrten sofort, während unten noch „n von m Dateien“ läuft? Steht rechts daneben,
    was gerade geschieht (Dateiname mit „GPS und Sensoren werden ausgelesen“, „Ordnet … zu“, „Bildet die Fahrten“,
    „Zuschnitte: …“)? Bei „m von m“: Welcher Text steht wie lange da? Im Bericht die Zeiten je Schritt (Stoppuhr
    genügt) – wo die Zeit nach dem letzten Zählerschritt hingeht, ist die eigentliche Frage. Ist das erste Einlesen
    einer vollen Karte schneller als vorher (jede Datei wird jetzt nur einmal angelesen statt zweimal)?
    Nachtrag (2026-12-16, Nutzer: „steht wieder bei 285 von 285 und lädt einen Haufen weiter ein“): Die Fahrten
    erscheinen jetzt auch ohne Zwischenspeicher nach wenigen Sekunden und wachsen mit; nach einem Update kommen sie
    vorläufig aus der älteren Auswertung. Nach „m von m“ zeigen sie sich sofort, unten läuft dann „Lese Zuschnitte
    ein … n von m Dateien“. Stimmt die angezeigte Restzeit ungefähr (Stoppuhr)? Springt die gewählte Fahrt beim
    Auffrischen, oder läuft ein angefangenes Video ungestört weiter?
58. **Windows: nur Wechseldatenträger als Karte (vom Nutzer gemeldet, nur Windows):** Mit einer zweiten festen
    Platte (auch per USB) mit Dashcam-Ordnern oder der Bibliothek darauf: Erscheint sie nicht mehr als Speicherkarte?
    SD-Karte im eingebauten Kartenleser und in einem USB-Kartenleser: wird sie weiter erkannt? Falls ein Kartenleser
    sich als feste Platte meldet, im Bericht Modell und Laufwerksart nennen.
59. **Ordner der Bibliothek (geändert):** Mit den bisherigen Einstellungen starten: Ist unter Einstellungen →
    Bibliothek & Ablage das frühere Importziel jetzt „Ungesichtet“, stehen andere frühere Bibliotheksordner unter
    „Weitere Ordner“, und zeigt „Bibliothek“ dieselben Fahrten wie vorher (Anzahl vergleichen)? Import von der Karte:
    landet er in „Ungesichtet“ und erscheint danach in der Bibliothek? Zuschnitte bleiben Zuschnitte, auch wenn
    „Clips“ in „Ungesichtet“ liegt?
60. **Zuschnitt mit eingebettetem GPS (neu):** Einen Ausschnitt einer Fahrt mit GPS schneiden (Haken „GPS-Daten ins
    Video einbetten“ an). Spielt der Zuschnitt in VLC, mpv und dem Windows-Player ohne Fehler und mit derselben
    Länge? Zeigt `exiftool -ee -n -GPSLatitude -GPSLongitude -GPSSpeed DATEI` Punkte? Wird er in der Bibliothek ohne
    `.gps.json` (umbenennen) mit Strecke angezeigt? Danach „Originale in den Papierkorb verschieben“: landen die
    Quelldateien im Papierkorb des Systems, und nur die aus der Bibliothek? Im Bericht nur ja/nein, keine Koordinaten.
61. **Sicherungsmarke (vom Nutzer gemeldet):** Bei Fahrten ohne Foto beim Sichern und ohne Auslösezeit soll statt
    eines Punkts ein oranges Band über den gesicherten Dateien stehen, mit „Zeitpunkt unbekannt“ in der Liste. Wo ist
    der Punkt noch, obwohl die Kamera den Zeitpunkt nicht kennt? Dazu „Vorige/Nächste Fahrt“ (mit Filter) und die Höhe der
    Knöpfe in der Steuerleiste (Windows und Linux).
62. **Zuschnitt Front + Heck gleich lang (vom Nutzer gemeldet):** Bei der Kamera mit Schlüsselbildern alle 0,5 s
    vorn und 1 s hinten beide Perspektiven schneiden. Sind beide Ergebnisse gleich lang und beginnen mit demselben
    Bild (`ffprobe -show_entries format=duration`)? Wie lange dauert das Schneiden im Vergleich zu vorher?
63. **Ortsname im Zuschnitt (vom Nutzer gemeldet: ging nicht):** Mit Offline-Karte und Vorlage `{ort}` mehrere
    Ausschnitte schneiden, auch abseits von Orten. Steht ein Ort im Namen? Wenn nicht: liegt die Fahrt im Gebiet der
    Offline-Karte (Einstellungen → Karte), und hat sie GPS? Im Bericht nur ja/nein, keine Ortsnamen.
64. **Viofo-Parkaufnahmen (vom Nutzer gemeldet):** Dateien `…PF.MP4`/`…PR.MP4`: als Parkmodus, Front und Heck
    getrennt? Zeigt der letzte Frame jetzt das eigene Bild und nicht das eines anderen Clips?
65. **„Nur Front“:** Einstellung an, Fahrt öffnen: nur Front sichtbar, CPU-Last wie bei einer Perspektive? Knopf
    „Nur Front“ aus: alle Perspektiven erscheinen und laufen synchron weiter?
66. **Import flach, löschen, Fortschritt (vom Nutzer gemeldet):** Karte mit gesicherten und Parkaufnahmen in einen
    leeren Ordner „Ungesichtet“ importieren (Vorgabe „nur die Dateien, ohne Unterordner“). Liegen die Videos direkt im
    Ordner (Tesla: mit Ereignisordnern)? Zeigt die Bibliothek sie danach als gesichert bzw. Parkmodus? Zeigt der
    Balken nach dem Kopieren „GPS-Daten speichern: i von n“ mit Dateinamen und endet bei „Fertig“? Nach dem Import
    „Von der Karte löschen …“: Warnung, danach genau die importierten Dateien weg, Ungesichertes noch da?
67. **Mausrad und Neustart am Ende (vom Nutzer gemeldet):** Mausrad über „Tempo“ (Stufe für Stufe), über „Ton“ bzw.
    der Lautstärke (5 %-Schritte) und über „Abspielen“ (Bild für Bild, nach unten vor) – mit Mausrad und Touchpad.
    Video bis zum Ende laufen lassen, dann „Abspielen“: kommt das Bild sofort mit dem Ton?
68. **Papierkorb (vom Nutzer gemeldet):** Front und Heck einer Aufnahme in „Ungesichtet“, nur die Front schneiden:
    Bietet „Originale in den Papierkorb verschieben“ auch die Heck-Datei an (vorgewählt, „nicht geschnitten“)?
    „Verwerfen …“ in der Leiste: alle Perspektiven der offenen Aufnahme im Papierkorb, die Liste danach ohne sie –
    unter Windows auch ohne Fehler „Datei wird verwendet“? Öffnet sich danach die nächste Fahrt der Liste (bei der
    letzten die vorige), und erscheint „… Dateien im Papierkorb“ als Hinweis, nicht als Fehler? Eigenes Layout im
    Menü „Layout“ speichern und löschen. **Unter Windows** je zehnmal hintereinander: während der Wiedergabe
    „Verwerfen …“, nach dem Zuschnitt „Originale in den Papierkorb“ und in der Ablage eine Datei der offenen Fahrt
    in den Papierkorb – kommt noch „The source is in use by another process“? Nach dem Zuschnitt soll die Fahrt
    hinter dem Ausschnitt weiterlaufen.
69. **Generische Tempolimits (vom Nutzer gemeldet):** Eine Fahrt über Landstraßen in Deutschland ohne Schild (nur
    „100 außerorts“) mit eingeschalteten Tempolimits öffnen: Steht dort jetzt 100 statt nichts? Straßen ganz ohne
    Angabe in OpenStreetMap bleiben ohne Limit – im Bericht nur die Zahl solcher Stellen, keine Orte.
70. **In/Out ziehen (vom Nutzer gewünscht):** In und Out setzen, dann die gelben Marken in der Zeitleiste mit der
    Maus verschieben (auch gezoomt, auch mit Touchpad). Zeigt der Mauszeiger über einer Marke den Doppelpfeil, folgt
    das Bild der Marke, und bleibt In vor Out? Ein Klick neben die Marke springt weiter nur an die Stelle.
71. **Im Fenster maximieren (vom Nutzer gewünscht):** In der Titelleiste jeder Perspektive der mittlere Knopf
    (Rechteck) bzw. im Kontextmenü „Im Fenster maximieren“: die Perspektive füllt die Videofläche, das Programmfenster
    bleibt, wie es ist (kein Vollbild). Noch einmal klicken oder Esc zeigt wieder alle. Doppelklick und der rechte Knopf
    schalten weiter das Vollbild; Wechsel zwischen beiden direkt möglich?
72. **Einsenden an den eigenen Kanal (vom Nutzer gewünscht):** Sobald die Einsende-App den Kanal unter einer Adresse
    anbietet: im Dialog „Einsenden“ → „Kanal von Adresse hinzufügen“ die Adresse eintragen, „Abrufen“. Einen Zuschnitt
    mit Front und Heck senden; während der zweiten Datei abbrechen, dann „Fortsetzen“: kommen beide in **einer**
    Einsendung an, die erste nicht doppelt? Steht danach die Eingangsnummer in der Meldung und in der Historie?
    Im Bericht nur gesendet/nicht gesendet und Fehlermeldungen, keine Adressen, Namen oder Inhalte.
73. **Karte „Alle Fahrten“: Klick öffnet die hervorgehobene Fahrt (vom Nutzer gemeldet):** Stellen suchen, an denen
    eine andere Fahrt dicht neben der gewählten verläuft (Auffahrten, Parallelstraßen). Die Maus auf die andere
    Strecke: wird sie orange hervorgehoben, muss ein Klick genau diese Fahrt an dieser Stelle öffnen; liegt die Maus
    näher an der gewählten Fahrt, wird nichts hervorgehoben und der Klick springt auf der gewählten.
74. **Import: nur Videos flach, Rest im Zwischenspeicher (vom Nutzer gewünscht):** Mit der 70mai- und der Viofo-Karte
    importieren. In „Ungesichtet“ dürfen nur Videodateien liegen, ohne Unterordner und ohne `.gps.json`, Fotos oder
    versteckte Dateien. Danach die Bibliothek: gesicherte Aufnahmen gelten als gesichert (Parkmodus als Parkmodus),
    70mai-Videos haben ihre Strecke, die Telemetrie ungesicherter Aufnahmen erscheint als „nur GPS“. Unter
    `~/.cache/dashcam-player/import/` (Windows `%LOCALAPPDATA%`) liegen `einordnung.jsonl`, `fotos.txt`, `begleit/`
    und `telemetrie/`. Im Bericht nur Anzahlen, keine Namen oder Orte.
75. **„Ordner öffnen …“ zeigt nur diesen Ordner (vom Nutzer gewünscht):** Einen Ordner mit wenigen Clips öffnen,
    während eine Karte steckt und Zuschnitte im Ordner „Clips“ liegen: Die Liste darf nur die Clips dieses Ordners
    zeigen – keine Zuschnitte von anderswo, nichts von der Karte oder aus der Bibliothek. „Karte durchsehen“ ergänzt
    weiter wie bisher.
76. **Ort im Zuschnitt (vom Nutzer gemeldet: GPS und Offline-Karte da, kein Ort):** Bei einer Fahrt, die nach dem
    Laden der Offline-Karte dazukam, muss der Zuschnitt sagen, dass die Offline-Karte die Strecke nicht abdeckt. Nach
    „Laden“ unter Einstellungen → Karte muss ein Ort erscheinen. Im Bericht nur ob/welcher Hinweis, keine Orte.
77. **Nur In oder nur Out:** Nur In setzen → „Zuschnitt …“ und „Video exportieren …“ sind bereit, der Ausschnitt
    reicht bis zum Ende der Fahrt (Zeitleiste hell hinterlegt); nur Out → ab dem Anfang. Unterordner von
    „Ungesichtet“ in den Einstellungen abschalten: Aufnahmen in Unterordnern verschwinden aus der Bibliothek.
78. **Einzelne Aufnahmen in „Ungesichtet“ (vom Nutzer gemeldet):** Gesicherte Clips einer Fahrt mit Lücken dazwischen
    erscheinen als eigene Einträge, nicht als eine Fahrt mit leeren Stellen in der Zeitleiste. Mehrere lückenlos
    folgende Dateien (eine Sicherung über zwei Dateien) bleiben ein Eintrag. Mit dem Schalter in Einstellungen →
    Bibliothek & Ablage wieder als Fahrten.
    Bei einer Fahrt mit Lücken (Schalter an oder ältere Ordner) zieht die Karte keinen geraden Strich mehr über
    die Zeit zwischen zwei Clips, auch nicht der Videoexport.

### D-14 Vergleich Tesseract – ocrs (nur nach Zustimmung des Nutzers)

`ocrs` (github.com/robertknight/ocrs) ist eine OCR in reinem Rust; sie bräuchte unter Windows keine
Tesseract-Installation. Die Cloud-Sitzung durfte sie nicht bauen. **Erst den Nutzer fragen**, dann
`cargo install ocrs-cli` (lädt beim ersten Lauf zwei Modelle, ~12 MB). Je Kamera 5 Bildausschnitte der Einblendung
(lokal, nicht ins Repository) mit `ocrs BILD` und `tesseract BILD stdout --psm 7` lesen. Im Bericht nur: Zeichen
richtig/falsch je Werkzeug und Kamera, Laufzeit je Bild. Keine Texte mit Koordinaten.

### D-1 Leistung mit echter Hardware

Testanleitung §3.1 vollständig, **jede Messung einmal ohne und einmal mit `--hw`**. Vorher `vainfo` (Paket
`vainfo`) ausführen und die unterstützten Profile (H.264, HEVC) notieren. Ergebnis: Tabelle wie in §4 plus
`dekodierung` je Strom; CPU-Last (`top`) bei 2 × 4K mit und ohne Hardware. Frage dahinter: Reicht Hardware-
Dekodierung für 2–4 Perspektiven in 4K, oder brauchen wir Proxies / Zero-Copy zuerst?

### D-2 Import und Einlesen mit der echten Karte

Testanleitung §3.5 mit der eingesteckten Karte (nur lesend) und Ziel unter `/tmp/dp-bibliothek`. Zusätzlich:
Bibliothek `/tmp/dp-bibliothek` im Player als „Ungesichtet“ einrichten, Dauer des ersten Einlesens (alle Kerne)
und des zweiten (Zwischenspeicher) messen. Prüfen: stimmen Fahrten (Anzahl, Grenzen), Perspektiven, Gründe der
Sicherung, „nur GPS“-Abschnitte für ungesicherte Aufnahmen? Auffälligkeiten mit anonymisierten Dateinamen-Mustern
berichten (z. B. `JJJJ_MMTT_hhmmss_NNNNF.MP4`).

### D-3 Schwellen für Ereignisse

Mit 3–5 echten Fahrten (gesicherte Clips): Wie viele „G-Kraft-Spitze“, „starkes Bremsen“ und „Ausweichbewegung“ meldet der Player, wie
viele davon sind echte Ereignisse (im Video ansehen), wie viele Fehlalarme (Schlaglöcher, Ruckeln)? Heute gelten
0,40 g (G-Spitze), 0,45 g (Bremsen über das Tempo) und 0,35 g quer in beide Richtungen
(Ausweichbewegung, neu). Die Schwellen sind jetzt unter *Einstellungen → Fahrten → Ereignisse ab* einstellbar
(erfasst wird ab 0,25/0,30/0,25 g, nach dem Ändern Bibliothek neu einlesen – geht dank Zwischenspeicher schnell).
Bitte jede Schwelle in 0,05-g-Schritten durchprobieren. Ergebnis: Tabelle Schwelle → Anzahl gemeldet, davon echt
/ Fehlalarm, Vorschlag für die Standardwerte. Keine Zeiten oder Orte ins Repository, nur Zählungen.

### D-4 Zuschnitt echter Clips

Testanleitung §3.4, und für **je einen Clip jeder Kamera** (Tesla, Viofo …) den `framecrc`-Vergleich gegen die
Kommandozeile: einmal mitten im Clip, einmal über eine Dateigrenze. Ergebnis: gleich/ungleich je Fall, bei
ungleich die ersten abweichenden Zeilen (ohne Pfade).

### D-5 Tempolimits mit echten Fahrten

In den Einstellungen „Tempolimits aus OpenStreetMap abrufen“ einschalten (oder einmalig mit
`--tempolimits` und einer gespeicherten Overpass-Antwort), dann 3 bekannte Fahrten öffnen. Zuerst prüfen, ob der Abruf überhaupt klappt (in der Cloud bricht der Proxy die
Verbindung zu `overpass-api.de` ab): Stimmen die angezeigten Limits auf den Abschnitten, die du kennst (Ort,
Landstraße, Autobahn)? Wie viele Abschnitte haben kein Limit? Ergebnis: Trefferquote grob in %, Auffälligkeiten
(Kreuzungen, Parallelstraßen). Keine Orte ins Repository.

### D-6 Offline-Karte mit der eigenen Bibliothek

Die Größen öffentlicher Gebiete sind gemessen (`docs/04-Spikes.md`, S4). Offen ist der echte Ablauf mit den
eigenen Fahrten: Bibliothek einlesen (D-2), dann *Einstellungen → Offline-Karte → Streifen ±2 km → Größe ermitteln
→ Laden*. Notieren: ermittelte und tatsächliche Größe (`ls -l ~/.cache/dashcam-player/karten/`), Ladedauer,
Darstellung beim Abspielen mehrerer Fahrten (Ortsnamen lesbar? Lücken am Rand des Streifens? Ruckeln beim
Zoomen?). Danach dieselbe Fahrt mit `--online-karte` und abgeschalteter Offline-Karte vergleichen. **Keine
Bildschirmfotos mit echten Strecken in den Bericht** – nur Zahlen und Beschreibung.

### D-7 Erscheinungsbild folgt dem Systemthema

Player mit `--demo` starten (ohne `--thema`), dann das Systemthema umschalten (GNOME: *Einstellungen → Darstellung*;
KDE: *Farbschema*; Windows: *Personalisierung → Farben*). Prüfen: Wechselt der Player **ohne Neustart** mit?
Unter X11 und Wayland getrennt, falls beides verfügbar (`echo $XDG_SESSION_TYPE`). Wenn nicht: mit welchem Thema
startet er, und folgt er nach einem Neustart? Außerdem *Einstellungen → Darstellung* auf hell/dunkel stellen und
Lesbarkeit von Zeitleiste, Karte (Offline-Karte, falls aus D-6 vorhanden), Ereignisliste und Statusleiste
beschreiben. Bildschirmfotos nur mit der Demo.

### D-8 Nachtest nach den Korrekturen (Bericht 2026-12-02)

Erst `git pull` – alle Punkte brauchen mindestens den Stand mit „Zuschnitte als eigene Einträge“.

1. **Speicher:** Der Speicherfehler lag in `Strom::einsammeln` (Vorrat wurde nach dem Empfang geprüft, die
   Warteschlange wuchs ohne Ende). Player mit einer echten 3-Perspektiven-Fahrt 5 min abspielen, dazu
   Tempolimits an: RSS alle 30 s notieren (`ps -o rss= -p PID`). Erwartung: stabil (≲ 1–2 GB bei 4K).
2. **D-1 neu messen** (die alten Werte sind durch den Fehler verfälscht – auch die je Lauf gleichen
   Verwurfsraten): dieselben Zeilen wie im Bericht, dazu maxRSS.
3. **D-3 Bremsen:** Mit Schwelle 0,30 g (damals Standard, jetzt 0,35 g) und dem GPS-Fehlerfilter im Kern dieselbe Karte:
   gemeldet / echt / Fehlalarm. Erwartung: die 7 GPS-Fehlalarme sind weg, die 4 echten bleiben.
4. **D-2 Import:** Karte direkt unter `/mnt` wird ohne `DP_KARTEN` erkannt; Aufnahmen mit Schreibschutz-Attribut
   stehen in der Bibliothek als gesichert; die 6 Aufnahmen ohne GPS werden nach dem ersten Import nicht mehr
   angekündigt (Bericht nennt sie einmal).
5. **D-5 Tempolimits:** Fahrten C und D erneut – der Abruf wiederholt jetzt jeden Bereich bis zu dreimal und
   lässt einzelne fehlende Bereiche aus. Fortschritt „n/m“ von Anfang an.
6. **Zuschnitte:** Zwei Zuschnitte anlegen (Ziel = Zuschnitt-Ordner der Einstellungen). Sie erscheinen nach dem
   Schließen des Dialogs als eigene Einträge „Zuschnitt“ (nicht in der Originalfahrt), lassen sich abspielen
   (alle Perspektiven, Karte mit GPS aus der Begleitdatei), „nur Zuschnitte“ filtert, „Original zeigen“ springt
   an die richtige Stelle.
7. **Zuschnitt über die Dateigrenze** (D-4, Viofo): Der Vergleich muss genau den Referenzablauf nutzen, den auch
   der Test `vergleich` nachbildet – je Datei `ffmpeg [-ss SS] -i DATEI [-t T] -c copy -avoid_negative_ts make_zero
   teilN.mp4`, dann `ffmpeg -f concat -safe 0 -i liste.txt -c copy ref.mp4` (Zeiten aus `dc_schnitt::schnitt_args`,
   ganze Mittel-Dateien direkt in die Liste). Ein synthetischer Fall mit unterschiedlichem SPS je Datei ist gegen diesen
   Ablauf paketgleich (inkl. Extradaten). Bitte `framecrc` beider Ergebnisse vergleichen und, falls verschieden, die
   genauen Referenzbefehle und `ffprobe -show_streams` (Extradaten-Größe) beider Dateien berichten.
8. **Offline-Karte:** Mit dem Mausrad bis Stufe 19 hineinzoomen – scharf, Ortsnamen bleiben. Fahrtenliste zeigt
   „Start – Ziel“ ohne Kästchen. Einstellungsfenster passt in ein 900 px hohes Fenster (scrollt).
9. Danach D-7 (Erscheinungsbild).

### D-9 Portable Ausgaben

Die Dateien liegen als Artefakte am letzten Lauf von „Release“ (GitHub → Actions) bzw. später im Release-Entwurf.
1. **AppImage** (Linux): `chmod +x`, starten (Doppelklick und Terminal). Erscheint das Symbol im Dock/Fenster?
   Echte Fahrt abspielen (FFmpeg im AppImage), Hardware-Dekodierung, Datei-Dialog. Mit `portable.txt` neben der
   AppImage-Datei: entsteht `DashcamPlayer-Daten/` daneben und bleibt `~/.config/dashcam-player` unberührt?
2. **Windows** (falls ein Windows-Rechner da ist, sonst überspringen): ZIP entpacken, `DashcamPlayer.exe`
   starten – kein Konsolenfenster, Symbol vorhanden, echte Clips abspielbar, `DashcamPlayer-Daten/` entsteht
   im Ordner. Dasselbe mit der Einzel-EXE (ohne `portable.txt` → `%APPDATA%`).
Ergebnis: läuft / läuft nicht (Fehlermeldung), Größe der Dateien, Startzeit.

### D-10 OCR-Rückfall (Linux oder Windows)

Braucht Clips einer Kamera, die Tempo/Koordinaten **nur ins Bild** schreibt (keine GPS-Spur in der Datei; in der
Fahrtenliste fehlt die Karte). Ohne solche Clips: „blockiert: keine Clips ohne Telemetrie“.
1. Fahrt öffnen, an eine Stelle mit gut lesbarer Einblendung springen, rechts „GPS aus der Einblendung lesen …“.
2. Werden die Zeilen gefunden (Bildausschnitte im Dialog)? Wie viele Zeichen je Zeile im Vergleich zum echten Text?
   Eine Zeile richtig eintippen (unklare Zeichen „?“), „Lernen“, dann an anderen Stellen „Aktuelles Bild lesen“:
   wie viele Zeichen werden richtig erkannt? Tempo und Position plausibel?
3. „Ganze Fahrt lesen“: Dauer je Minute Video, Anteil Sekunden mit Werten, danach Karte/HUD prüfen (Ausreißer?).
4. Kamera, Auflösung, Schriftfarbe notieren. **Keine Bildausschnitte, Koordinaten oder Kennzeichen ins Repository** –
   nur Zählungen und Beschreibung.

### D-11 Ton (Linux oder Windows)

Braucht Clips mit Tonspur (Viofo/Novatek fast immer; Tesla meist ohne) und Lautsprecher oder Kopfhörer – ohne
hörbare Ausgabe nur Punkte 4 und 5 und „Ohr nicht geprüft“ vermerken.
1. Fahrt mit Ton abspielen: In der Leiste unten „Ton“ an, Lautstärke-Regler. Ist der Ton zu hören, ohne Knacken
   oder Aussetzer? Taste **M** schaltet ihn aus und wieder an.
2. Synchron? An einer Stelle mit deutlichem Geräusch (Tür, Blinker, Schlagloch) Bild und Ton vergleichen – Versatz
   schätzen (gleich / < 0,1 s / mehr). Über eine Dateigrenze (z. B. Minute 1 → 2) weiterlaufen lassen: Lücke, Doppler?
3. Springen (Zeitleiste, Pfeiltasten), Pause, Tempo 2× (Ton schweigt), zurück auf 1× (Ton setzt wieder ein).
   Mehrere Perspektiven mit Ton: rechts neben dem Regler die Perspektive wechseln.
   Zeitversatz (Rechtsklick ins Bild einer Perspektive, „Zeitversatz“ in ms): Lässt sich ein Versatz zwischen Front
   und Heck damit ausgleichen? Welcher Wert passt bei der eigenen Kamera (bleibt er über mehrere Fahrten gleich)?
4. Laute Stellen und Hupen (Einstellungen → „Interessante Stellen vorschlagen“, darunter „Laute Stelle im Ton“ und
   „Hupe oder Signalton“): Fahrten mit bekannten Geräuschen öffnen. Erscheinen sie unter „Vorschläge“ (Statusleiste
   zeigt „Ton auswerten n von m“)? Zählen: echte Treffer, Fehlalarme (was war es – Blinker, Musik, Wind, Schlagloch?),
   übersehene Stellen; ggf. Schwellen ändern und notieren, welche besser passen. Dauer der Auswertung je Minute Video.
5. Ohne Ausgabegerät (z. B. VM ohne Ton): erscheint im Hinweis am Schalter „Keine Tonausgabe: …“, läuft das Bild
   weiter? Meldungen auf der Konsole notieren.

### D-12 Bedienung neuer Funktionen (Linux oder Windows)

Ohne echte Clips mit der Demo möglich (Zuschnitt braucht echte Clips).
1. Eigene Layouts: Perspektiven-Fenster verschieben und in der Größe ändern, unten „Speichern …“, Namen eingeben,
   „Speichern“. Erscheint das Layout in der Liste? Anderes Layout wählen, dann wieder das eigene: stehen die Fenster
   wie gespeichert? Fenster des Programms vergrößern: wächst das Layout mit? Neustart: noch da? „Löschen“.
2. Notiz zur Fahrt mit „#wort“: erscheint die erste Zeile in der Fahrtenliste, Knopf „#wort“ filtert, Suche findet die
   Notiz, „Alle Notizen und Lesezeichen als CSV …“ öffnet sich in einer Tabellenkalkulation sauber?
3. Zuschnitt-Fenster: Dateiname-Vorlage `{datum}_{ort}_{perspektive}` mit geladener Offline-Karte – stimmt der Ort?
   Ohne Offline-Karte: steht „?“ (bzw. der Ersatz aus den Einstellungen) für den Ort? Sonderzeichen in der Vorlage (`/`, `:`) – Name trotzdem gültig?
4. Duplikate: einen Ordner mit Clips zusätzlich als Kopie (z. B. auf einem zweiten Laufwerk) als weiteren Ordner (Einstellungen aus einer älteren Fassung) bzw. nach „Ungesichtet“
   eintragen. Steht unter der Fahrtenzahl „n Duplikate“ mit den Pfaden, und gibt es jede Fahrt nur einmal?
5. Einlesen abbrechen: großen Ordner einlesen, in der Statusleiste „Abbrechen“. Bleibt das Programm bedienbar? Danach
   neu einlesen: geht es schneller als beim ersten Mal?
6. Durchfahrten vergleichen mit echten Fahrten derselben Strecke: zwei bis vier Fahrten per Rechtsklick in der
   Fahrtenliste „Zum Vergleich vormerken“, „Vergleichen“. Passt der gemeinsame Punkt, laufen die Videos ortsgleich
   (gleiche Kreuzung zur gleichen Zeit), stimmt die Zeitdifferenz ungefähr? Ruckelt es mit vier Videos? Passen die
   Kurven im Diagramm „Tempo über der Strecke“ zum Gefühl (Ampel, Kurve), springt ein Klick an die Stelle?
7. GPS korrigieren an einer echten Fahrt (Novatek/Viofo o. ä.): unter der Karte „GPS: …“ – stimmt die Quelle, zeigt
   der Hinweis beim Überfahren die Bereinigung? „Korrigieren …“: Versatz so einstellen, dass der Pfeil an einer
   Kreuzung mit dem Bild übereinstimmt; einen Abschnitt mit In/Out wählen und „Von In bis Out verwerfen“;
   „Anwenden“. Liest der Player neu ein und gilt die Korrektur nach einem Neustart noch? „Alles zurücksetzen“.
8. Fahrten trennen/zusammenführen: in einer langen Fahrt in eine spätere Datei springen, Rechtsklick auf die Fahrt
   „Hier trennen“ – zwei Fahrten? Rechtsklick auf die zweite „Mit der vorherigen Fahrt zusammenführen“ – wieder
   eine? Zwei Fahrten mit großer Lücke zusammenführen und wieder „aufheben“. Nach Neustart unverändert?
9. Einrasten: ein Perspektiven-Fenster an der Titelleiste verschieben und an der Ecke vergrößern – springt es nach
   dem Loslassen sauber ans Raster, ohne zu flackern? Fühlt sich das gut an oder stört es (Einstellungen →
   „Perspektiven am Raster einrasten“ zum Vergleich ausschalten)?
10. Speicherkarte (echte Karte aus der Dashcam): Stimmt „Als Nächstes überschreibt die Kamera die Aufnahme von …“
    (älteste ungesicherte)? Ist die Schätzung der Fahrzeit plausibel (freier Platz, Aufnahmerate der Kamera)? Import
    mit „Jahr/Monat“ – landen die Dateien in `JJJJ/MM/…`?
11. Profile: oben „Profile“ → „Neues Profil“, Kameramodell, „Erkennen an der Kamera“ und den Namen der Karte
    eintragen, die Heckkamera umbenennen und spiegeln, Standardlayout „Raster“. Zweites Profil anlegen, hin- und
    herschalten: wechseln Namen, Spiegeln, Versatz, Einheit und Layout mit? Karte einstecken: wählt das
    Import-Fenster das richtige Profil (und mit „Karte … künftig an diesem Profil erkennen“ beim nächsten Mal von
    selbst)? Ordner der Karte öffnen: Meldung „Profil … gewählt (erkannt)“? Nach Neustart alles noch da?
12. Vorschläge auffälliger Stellen (echte Karte mit einer Vollbremsung o. ä. in einer ungesicherten Aufnahme): Steht die
    Stelle im Karten-Fenster unter „Auffällige Stellen“? Wie lange dauert die Suche bei einer vollen Karte
    (beim zweiten Einstecken schneller, Zwischenspeicher)? „Ansehen“: springt der Player an die Stelle, stehen In/Out
    davor und danach? Mit „Zuschnitt …“ schneiden.
13. Diagramme unter der Zeitleiste an einer echten Tesla-Fahrt: „Diagramme“ G-Kraft, Gaspedal, Lenkung, Tempo
    zuschalten. Passen die Kurven zum Video (Anfahren, Kurve, Bremsen)? Ist die G-Kraft im Stand nahe 0? Mit
    Tempolimits: liegt die rote Linie beim erlaubten Tempo? Bleibt die Wiedergabe flüssig?
14. *(Entfällt – Markierungen gestrichen.)* Markierungen im Bild an einem echten Clip: Rechtsklick auf eine Perspektive „Markierung zeichnen“, einen Kreis um
    ein Kennzeichen ziehen, Notiz eingeben, „Speichern“. Ist der Kreis etwa zwei Sekunden vor und nach der Stelle zu
    sehen, auch nach Zoomen, Verschieben und anderer Fenstergröße an derselben Stelle im Bild? Nach Neustart noch
    da? Erscheint sie in „Alle Notizen und Lesezeichen als CSV …“? „Markierungen hier entfernen“.
15. Notiz zur Aufnahme an echten Minuten-Dateien: rechts „Notiz zur Aufnahme“ – stimmt der Zeitraum mit den Dateien
    überein (alle Perspektiven)? Notiz eingeben und weiterspielen: Wechselt das Feld bei der nächsten Datei, und ist
    die Notiz beim Zurückspulen wieder da? Findet die Suche sie, steht sie in der CSV?
16. Filter „Kamera“ mit Aufnahmen zweier Kameras (z. B. Tesla und Viofo) in der Bibliothek: unter „Weitere Filter“
    „Alle Kameras“ – stimmen die Arten und die Profile in Klammern, zeigt die Auswahl nur die passenden Fahrten?
17. Zeitzone aus GPS (echte Novatek/Viofo-Aufnahmen): unter „Profile“ beim Profil „laut GPS: UTC+…“ – stimmt die
    Zeitzone der Kamera (Sommer-/Winterzeit)? Stimmt der Hinweis „Die Kamerauhr geht etwa … s vor/nach“ ungefähr mit
    der Uhr im Bild gegenüber einer Funkuhr? Hat die Kamera Ortszeit statt UTC im GPS (dann fehlt der Vorschlag)?
18. OCR mit echten Aufnahmen einer Kamera mit Einblendung (ohne eingebettetes GPS): unter „GPS aus der Einblendung
    lesen“ den Lesebereich aufziehen – findet er nur die Zeilen darin? Steht die Uhrzeit richtig da (bei Tag/Monat
    mehrdeutig beide Lesarten)? Ganze Fahrt lesen: Hat eine Datei ohne Zeit im Namen danach die Uhrzeit der
    Einblendung als Beginn? Einstellungen → „Einblendung neuer Aufnahmen per OCR lesen“ an, neue Aufnahmen derselben
    Kamera einlesen: läuft „Einblendung lesen n von m“ in der Statusleiste, erscheint danach die Spur, und wird beim
    nächsten Start nicht noch einmal gelesen? Wie lange dauert es je Minute Video?
19. Tempolimits vorab laden (mit Netz, eigene Bibliothek): Einstellungen → Netz → „Vorab laden“. Läuft „Tempolimits
    vorab n von m“ in der Statusleiste, steht danach „m von m Gebieten gespeichert“? Dann ohne Netz (WLAN aus) eine
    Fahrt öffnen: erscheinen Schild und Überschreitungen sofort, ohne lange Wartezeit?
20. Videoexport mit echten Clips (mehrere Perspektiven): In/Out setzen, „Video exportieren …“. Passt die Vorschau zum
    Ergebnis? Je einmal „nebeneinander“ und „Hauptbild“, 720p und 1080p: Welcher Kodierer steht in der Meldung
    (unter Windows vermutlich `h264_mf` oder `mpeg4`)? Läuft die Datei in VLC und im Browser, ist sie synchron, wie
    lange dauert eine Minute? Gedrehte/gespiegelte Perspektive richtig? Abbrechen während
    des Laufs: bleibt keine halbe Datei liegen? Ton an: passt er lippensynchron zum Bild, auch über die Grenze zweier
    Clips hinweg?
21. Proxies mit echten Clips (mehrere hochauflösende Perspektiven, möglichst schwacher Rechner): Einstellungen →
    Wiedergabe → „Für diese Fahrt erstellen“. Wie lange dauert eine Minute Video, wie groß werden sie? Mit „Proxy“
    abspielen: steht „· Proxy“ im Titel, läuft es flüssiger (Hänger), stimmen Bild und Ton zeitlich überein? Mit
    „Auto“: wechseln die Ansichten erst bei Last auf Proxy, zeigt Anhalten bzw. Maximieren sofort das Original? Sieht
    man beim Umschalten einen Sprung oder ein schwarzes Bild?
22. *(Entfällt – Verpixeln gestrichen.)* Einsenden mit Verpixeln (echter Zuschnitt, Testkanal z. B. gegen einen lokalen Empfänger): Markierung auf ein
    Kennzeichen setzen, Zuschnitt anlegen, „Einsenden …“ → „Markierungen verpixeln“ → „Verpixelte Fassung
    erstellen“. Ist das Kennzeichen in der Datei unter `~/.cache/dashcam-player/einsenden/` unkenntlich, solange die
    Markierung gilt? Stimmen Größe, Drehung und Ton? Wird beim Senden diese Datei übertragen (Dateiname
    `…_anonym.mp4`) und in der Historie das Original eingetragen?
23. Wiederaufnehmbares Hochladen gegen einen echten tus-Server (z. B. `tusd` lokal oder ein Dienst mit tus):
    Kanal mit `"art": "tus"` anlegen, großes Video senden, mittendrin abbrechen bzw. das Netz trennen. Steht danach
    „Fortsetzen“ im Dialog, geht es an der richtigen Stelle weiter (Fortschrittsbalken), ist die Datei beim Server
    am Ende vollständig (Prüfsumme)? Auch nach Neustart des Players?
24. Begleitdateien auf die Karte (echte Karte in einem Kartenleser, möglichst eine Zweitkarte; das Löschen prüft
    jetzt Punkt 40): Einstellungen → Bibliothek → „Auf die Speicherkarte schreiben“ erlauben, dann „Begleitdateien
    schreiben“: liegen `.gps.json` neben den Front-Videos, stört das die Kamera?
25. OCR lernen mit einer Kamera, die GPS nur einblendet (Clip, an dem das Lernen bisher an „58 im Bild“
    scheiterte): „GPS aus der Einblendung lesen“. Steht unter der Zeile je Zeichen ein „?“, lässt es sich direkt
    lostippen (ohne vorher zu klicken), erscheint das ausgewählte Zeichen darunter groß? Füllt der Player beim
    Tippen gleich aussehende Stellen grün aus, und stimmen diese Vorschläge? Klick in die Zeile wählt das Zeichen
    dort, Pfeiltasten und Rücktaste wie erwartet? Zerfallene Zeichen (z. B. „:“ als zwei Teile) mit „Gehört zum
    Zeichen davor“ verbinden. Nach „Lernen“ ein anderes Bild lesen: richtig erkannt? Dann „Alle Fahrten lesen“:
    stimmt die Zahl der Dateien, erscheinen danach Spuren auf der Karte? Bildschirmfotos nur ohne echte
    Koordinaten in den Bericht.
26. OCR mit mehreren Perspektiven (Tesla oder 2-Kanal-Kamera mit Einblendung auf allen Bildern): Schrift an der
    Front lernen, dann „Ganze Fahrt lesen“ – findet der Lauf jetzt Werte (vorher: nichts, weil das Lernbild
    1280 breit war und der Lauf in voller Größe las)? Front abdecken bzw. eine Fahrt nehmen, bei der die Front
    keine Einblendung zeigt: liest der Player den Stempel aus den anderen Perspektiven? Im Dialog
    „Perspektive automatisch“ gegen eine feste Perspektive tauschen. Ist „Alle Fahrten lesen“ nicht mehr
    ausgegraut, wenn Aufnahmen ohne GPS da sind?
27. Vorlagen übernehmen: im Dialog „GPS aus der Einblendung lesen“ „Vorlagen übernehmen …“ und die
    `ocr_pixel.json` der udcc-App wählen (nur lokal, nicht in den Bericht kopieren). Bei einer Kamera mit dieser
    Pixelschrift, für die noch nichts gelernt ist: Wie viele Zeichen erscheinen orange, wie viele davon stimmen?
    Falsche überschreiben, „Lernen“, dann ein anderes Bild lesen. Im Bericht nur die Zahlen, keine Bilder mit
    echten Koordinaten.
79. **Tunnel auf dem eindeutigen Weg (vom Nutzer gewünscht):** Fahrt mit Tunnel (GPS fällt mitten in einer Aufnahme
    aus), Offline-Karte geladen. Zieht die Karte die Strecke durch den Tunnel entlang der Straße statt eine Lücke
    oder eine Gerade zu zeigen? Bei mehreren möglichen Wegen (Stadt) bleibt die Lücke? Zwischen zwei Clips (Zeit ohne
    Video) wird nicht gefüllt? Bleibt eine eingefrorene Position vor dem Tunnel nicht als Knick stehen? Gleiches im
    Videoexport mit Strecke. Bildschirmfotos nur ohne echte Orte in den Bericht.
80. **Zuschnitt „Schreiben: Invalid data found“ (vom Nutzer gemeldet, 70mai-Ereignisclip):** Ursache war ein leeres
    Tonpaket am Anfang der Ereignisaufnahme (am gesendeten Clip nachgestellt). Denselben Ausschnitt noch einmal
    schneiden: gelingt er, spielt das Ergebnis mit Ton ab, auch in einem anderen Player?
81. **OCR mit dem 70mai-Clip (vom Nutzer gemeldet: nicht hinbekommen):** „GPS aus der Einblendung lesen“. Stehen
    Ergebnis und „Ganze Fahrt lesen“ oben im Dialog, ist das „70mai“-Logo nur klein, geht das Tippen gleich in die
    Zeile mit Datum, Tempo und Position? Zeile ohne Tesseract von Hand eintippen (auch ° und '), „Lernen“, dann
    „Ganze Fahrt lesen“: erscheinen Strecke und Tempo? (Am gesendeten Clip ohne Oberfläche nachgestellt: 60 von 60
    Sekunden mit Position und Tempo.)
