# Projektplan – DashcamPlayer und `dashcam-core`

**Stand:** 2026-12-01 · Umsetzungssicht (Wie & Wann) zu [`01-Lastenheft.md`](01-Lastenheft.md).
Detailliertes Pflichtenheft (Datenmodell, Schnittstellen, Algorithmen) entsteht je Meilenstein.

**Mockups** (9 Ansichten, teils anklickbar): <https://claude.ai/artifact/DtavnF6TeY6nRogdCzytLo> – privat, nur für
den Eigentümer sichtbar, bis er sie über „Teilen“ freigibt.

---

## 1. Überblick

Zwei öffentliche Repositories, ein Fachkern:

```
                    ┌─────────────────────────────────────────────┐
                    │  dashcam-core   (Rust, öffentlich)          │
                    │  Formate · GPS-Spur · OCR · Zuschnitt-      │
                    │  planung · Gruppierung · Fahrten/Ereignisse │
                    │  · Begleitdatei · Testvektoren              │
                    └──┬─────────────┬─────────────┬──────────┬───┘
                 Rust-Crate    WASM (npm)    Python (PyO3)   CLI
                       │             │             │          │
          ┌────────────▼───┐   ┌─────▼─────────────▼──────────▼─────┐
          │ DashcamPlayer  │   │ andere Anwendungen: Web-Oberflächen, │
          │ Win/Mac/Linux/ │   │ Python-Werkzeuge, Server, Skripte    │
          │ Android        │   │ (u. a. eine private App des Autors)  │
          └────────────────┘   └──────────────────────────────────────┘
```

**Öffentlich und privat:** `dashcam-core` und `DashcamPlayer` sind **öffentlich** (AGPL-3.0-or-later). Eine private
Anwendung des Autors nutzt den Kern ebenfalls. Abhängigkeiten laufen nur von privat nach öffentlich; in die
öffentlichen Repos gelangen weder deren Interna noch Daten aus Einsendungen.

**Warum Rust:** Mit dem nativen Video-Pfad ist der Player kein Web-Code. Ein Rust-Kern erreicht trotzdem jede
Umgebung – nativ im Player, als WebAssembly im Browser, über PyO3 in Python und als Kommandozeilenprogramm für
Server und Skripte. So können auch bestehende Anwendungen in anderen Sprachen denselben Kern nutzen, statt die
Logik je Sprache nachzubauen. Eine TypeScript-Bibliothek hätte nur die Web-Seite erreicht.

---

## 2. `dashcam-core`

### 2.1 Aufbau (Cargo-Workspace)

| Crate | Inhalt |
|---|---|
| `dc-io` | Lesen über **Byte-Bereiche** (`ReadAt`-Trait): Datei, Android-Speicherzugriff, Browser-Blob, später **HTTP mit Range-Anfragen** (Kamera-WLAN). Kein Vollladen großer Videos. |
| `dc-mp4` | MP4/MOV-Boxen, Probentabellen (`stsz`/`stco`/`stsc`/`stts`), Spuren, Zeitbasis |
| `dc-format` | Telemetrie-Leser als Erweiterungen: **Tesla-SEI** (Mini-Protobuf), **Novatek** (`gps `-Atom, `freeGPS`), Vantrue/Kenwood/Transcend soweit eingebettet; später GPMF, CAMM, BlackVue-NMEA. Plus **Ereignis-Leser** (Ordner/Präfixe, Tesla `event.json`). exiftool nur als optionaler Rückfall. |
| `dc-spur` | `Punkt`/`Spur`, Einheitenerkennung und -korrektur, Glättung, Extremstellen, Sprünge, „im Meer", Plausibilität, Kamera-Versatz je Modell, Korrekturen des Nutzers |
| `dc-ocr` | Lesebereiche, Vorverarbeitung, Mehrheitsentscheid, **Textauswertung** (Tempo, Koordinaten in allen bekannten Schreibweisen), Pixelschrift-Erkennung; OCR-Maschine austauschbar (`OcrMaschine`-Trait) |
| `dc-schnitt` | Zuschnittzeiten „im Zweifel länger", `framecrc`-Auswertung, Vollständigkeitsprüfung, Zeitleiste über mehrere Dateien |
| `dc-heuristik` | Aufnahme-Schlüssel, Teile, Perspektiven-Rolle, Ortsformat „Straße; Ort" |
| `dc-analyse` | Fahrten bilden, Ereignisse aus Telemetrie, interessante Stellen, Streckenabgleich (für „Was war hier?" und Vergleich), Tempolimit-Zuordnung |
| `dc-begleit` | `.gps.json` lesen (Format 1) und schreiben (Format 2, rückwärtskompatibel) |
| `dc-l10n` | Meldungen des Kerns als **Codes mit Parametern**; Übersetzungskatalog (gettext-PO), den alle Anwendungen des Kerns teilen |
| `dc-wasm` | `wasm-bindgen`-Hülle → npm-Paket für Web-Anwendungen |
| `dc-py` | PyO3-Hülle → Python-Paket |
| `dc-cli` | `dashcam probe | extract | ocr | cut-plan` mit JSON-Ausgabe – für Server und Skripte |

Vieles davon liegt bereits erprobt in einer privaten Anwendung des Autors vor (in mehreren Sprachen) und wird nach
Rust übertragen – nicht neu erfunden. Die Zuordnung im Einzelnen ist privat dokumentiert.

### 2.2 Testvektoren als Vertrag

Gemeinsame **Testvektoren** (JSON: Eingabe → erwartetes Ergebnis) legen das Verhalten fest; jede Hülle (Rust, WASM,
Python, CLI) läuft in CI gegen dieselben Vektoren. Herkunft:

- **Rechnerische Vektoren** (Zuschnittzeiten, `framecrc`, Ortsformat, Dateinamen) werden aus der bestehenden
  Implementierung übernommen – nach Durchsicht, dass nichts Personenbezogenes darin steht.
- **Vektoren aus echtem Material** (OCR-Einblendungen mit Koordinaten und Uhrzeiten, Standbilder, Beispielclips)
  werden **anonymisiert oder durch selbst erzeugtes Material ersetzt** – Schreibweisen bleiben erhalten,
  Orte, Zeiten und Freitexte nicht.
- Zusätzlich ein **Korpus echter Clips** je Hersteller – **privat, nie im öffentlichen Repo**. Die öffentliche CI
  nutzt nur die öffentlichen Vektoren; Korpus- und **Paritätstests** gegen die bestehende Implementierung laufen
  lokal bzw. in einer privaten Umgebung (Speicherort klären, §8).
- Für öffentliche Beispielclips: eigene Aufnahmen bzw. Beiträge aus der Community mit ausdrücklicher Erlaubnis.

---

## 3. DashcamPlayer

### 3.1 Technikwahl (Vorschlag, durch Spikes in M0 abgesichert)

| Bereich | Vorschlag | Begründung / Alternative |
|---|---|---|
| Sprache | **Rust** | gleiche Sprache wie der Kern; nativ auf allen Zielen inkl. Android |
| Oberfläche | **egui** + `egui_tiles` + `egui-wgpu` | läuft nativ auf Win/Mac/Linux/Android **und** als WASM im Browser; Kacheln + frei schwebende Fenster für L-3.2; wgpu-Texturen für Video direkt. Vorbild mit ähnlichem Profil (Zeitleiste, viele synchrone Ansichten, Video, Diagramme, nativ und im Browser): **Rerun-Viewer**. Alternative: Slint (schönere Standard-Optik, aber kein Kartenbaustein, Diagramme selbst bauen). |
| Video-Dekodierung | eigener `Dekoder`-Trait; **libav im Prozess** (FFmpeg-Bibliotheken) mit Hardware-Beschleunigung: VideoToolbox (macOS), D3D11VA (Windows), VA-API/NVDEC (Linux); **Android: MediaCodec** über das NDK; Browser (M9): WebCodecs | **Nicht** die ffmpeg-Binary als Unterprozess: Rerun nennt genau diesen Weg in einem eigenen Issue [„riddled with bugs and performance issues"](https://github.com/rerun-io/rerun/issues/9815). Alternative: GStreamer (gleicher Takt für alle Ströme eingebaut, aber schwerer zu verteilen). |
| Darstellung | wgpu; NV12/P010 → RGB im Shader; zunächst Kopie über die CPU, später Zero-Copy je Plattform | |
| Wiedergabe-Takt | **eine Hauptuhr** für alle Perspektiven; jeder Dekoder füllt eine kleine Bildwarteschlange, der Renderer zeigt je Kachel das Bild mit PTS ≤ Uhr | keine unabhängigen Player, die per Drift-Korrektur nachgezogen werden müssen (so lösen es Web-Player mit mehreren `<video>`) |
| Ton | `cpal`; mit Ton wird die Audiouhr zur Hauptuhr | |
| Karte | `walkers` (Kachelkarte für egui) + eigene Ebenen (Strecke, Marker, Heatmap) | Spike S4; Offline über PMTiles in M3 |
| Diagramme | `egui_plot` | |
| Katalog | **kein SQLite** (Entscheidung 2026-12-03): Analyse-Zwischenspeicher als JSON je Datei, Schlüssel ist der Inhalt; Fahrten, Suche und „Was war hier?" werden beim Einlesen im Speicher gebildet | geplant war SQLite mit FTS5 und R\*-Baum; der Zwischenspeicher trägt bisher alle Funktionen, ist robuster gegen Abbrüche (jede Datei für sich) und braucht keine Migrationen. Neu prüfen erst, wenn Bibliotheken mit vielen zehntausend Dateien zu langsam werden |
| Hintergrundarbeit | Arbeiter-Threads; Fortsetzen nach Abbruch über den Zwischenspeicher (schon ausgewertete Dateien werden übersprungen, L-1.7) | |
| Zuschnitt | Desktop: libav-Remux (`-c copy`-Äquivalent); Android: `MediaExtractor` + `MediaMuxer`. Zeitenplanung immer aus `dc-schnitt` | |
| Proxies | libav-Kodierung mit Hardware-Encoder (VideoToolbox, NVENC, QSV, VA-API, AMF, MediaCodec), Rückfall Software | Lizenz siehe §8 |
| Kanal-Integrationen | eingebaut: **Einsende-App des Autors**, **Webformular per Beschreibungsdatei**, wiederaufnehmbarer Upload (tus), E-Mail (YouTube gestrichen); nachrüstbar: **WASM-Erweiterungen** in einer Sandbox (nur freigegebene Hosts, nur das Clip-Paket) | läuft auf allen Zielen inkl. Android, ohne den Player neu zu bauen; Laufzeit wasmtime oder wasmi – Spike S5 |
| Übersetzung | gettext-PO, Quelltext = Schlüssel | Kataloge des Kerns von allen Anwendungen des Kerns geteilt |
| Pakete | `cargo-packager`/`cargo-dist` (MSI/NSIS, DMG, AppImage/deb), Android-APK/AAB | |

### 3.2 Bausteine des Players

```
player/
  app/         Fenster, Navigation, Einstellungen, Profile, Statusleiste der Automatiken
  bibliothek/  Ordner beobachten, Einlesen (Pipeline), Katalog, Filter, Suche, Kalender
  import/      Kartenerkennung, Kopieren + Prüfen, Duplikate, Karte leeren
  wiedergabe/  Dekoder-Trait + Umsetzungen, Hauptuhr, Bildwarteschlangen, Proxy-Wahl
  ansicht/     Kachel-Layout, HUD, Zoom/Verschieben, Layout-Vorlagen
  zeitleiste/  durchgehende Zeitleiste, Lücken, Marker, Diagramme, In/Out
  karte/       Strecke, Marker, Klick→Sprung, „Was war hier?", Offline-Kacheln
  vergleich/   ortsgleiche Synchronisation zweier Durchfahrten
  schnitt/     verlustfreier Zuschnitt, Ablage
  kanaele/     KanalZiel-Trait, eingebaute Integrationen, Webformular, tus, WASM-Sandbox, Historie
  l10n/        Kataloge, Formatierung, Einheiten
```

### 3.3 Kernabläufe (Skizze)

**Einlesen** (je Datei genau einmal; jeder Schritt einzeln abschaltbar, L-17):
```
finden → Identität (Größe+mtime+Teil-Hash) → bekannt? → fertig
       → Medieninfo → Gruppe (Aufnahme-Schlüssel) → Telemetrie (Leser nach Rangfolge, L-5.4)
       → Spur bereinigen → Ereignisse → [Ortsnamen] → Fahrt zuordnen
       → Vorschaubilder → [Proxy] → Katalog + [Begleitdatei]
```
Jedes Ergebnis trägt die **Version seines Auswerters**; steigt sie, wird nur dieser Teil neu gerechnet (L-1.5).

**Speicherkarte, Kartensicht und Nachsichern:** Die Karte ist eine **vorübergehende Quelle** neben der
Bibliothek. Gesicherte Aufnahmen werden kopiert und geprüft; von ungesicherten wird nur die Telemetrie gelesen –
über Byte-Bereiche, nicht die ganze Datei: bei Novatek das `gps `-Verzeichnis, bei Tesla die SEI am Anfang jedes
Bildes. Die bestehende Implementierung liest dafür je Bild die ersten 4 KB; da die Begleitdatei ohnehin nur 5 Punkte je Sekunde
behält, genügt jedes siebte Bild der Frontkamera → grob 1–2 MB je Aufnahmeminute statt der ganzen Datei.
Diese Telemetrie landet im Katalog (Fahrten, Karte, „Was war hier?"), markiert als „ohne Video". In der Kartensicht
spielen die Dekoder direkt von der Karte; Vorschaubilder entstehen bei Bedarf, Proxies nicht. **Nachsichern** ist
ein verlustfreier Zuschnitt (`dc-schnitt`) mit der Karte als Quelle und der Bibliothek als Ziel, danach Prüfung wie
beim Import. Die Überschreib-Schätzung rechnet aus freiem Platz, Aufnahmerate des Profils und dem Ringpuffer-Verhalten
des Herstellers.

**Synchrone Wiedergabe:** Spulen → alle Dekoder springen zum Schlüsselbild ≤ Ziel und dekodieren bis zum Ziel;
die Uhr startet erst, wenn jede sichtbare Kachel ihr Bild hat. Bei Last: Proxy für nicht fokussierte Kacheln.

**„Was war hier?":** R\*-Baum über ausgedünnte Streckenabschnitte aller Fahrten → Abschnitte im Radius →
je Fahrt zusammenhängende Durchgänge mit Richtung und Zeitpunkt.

**Durchfahrten vergleichen:** beide Spuren auf eine Bezugslinie projizieren → je Bild die **zurückgelegte
Strecke s** statt der Uhrzeit; die zweite Durchfahrt folgt der ersten über s. Zeitdifferenz = t₂(s) − t₁(s).

**Gefahren vs. erlaubt:** Overpass-Abfrage `maxspeed` im Korridor um die Strecke (Abfrage und Cache aus einer vorhandenen Overpass-Anbindung) → Zuordnung Spurpunkt ↔ Straße (nächste Straße mit passender Richtung) → Grenzwert
je Zeitpunkt. Schildgrafiken: StVO-SVGs. Bekannte Schwäche: Zuordnung an Kreuzungen und parallelen Straßen –
deshalb Toleranz und der Hinweis aus L-11.3.

**Interessante Stellen:** Signale aus der Spur (Verzögerung, Querbeschleunigung, Ruck), Tesla-Ereignisgründe,
Tempoüberschreitung, Lautstärkespitzen der Tonspur → gewichtete Kandidaten mit Zeitfenster.

---

## 4. Übernahme bestehender Logik

Der Kern startet nicht bei null: Tesla-SEI-Leser, GPS-Bereinigung, OCR-Auswertung von Einblendungen,
Zuschnittregeln für verlustfreies Schneiden und Dateinamen-Heuristiken liegen erprobt in einer privaten Anwendung
des Autors vor und werden nach Rust übertragen. Grundsätze:

1. Je Baustein ein **Paritätstest**: der Kern muss auf Testvektoren und Korpus dieselben Ergebnisse liefern wie die
   bestehende Implementierung, bevor diese umgestellt wird.
2. Die private Anwendung stellt **Modul für Modul** um, mit Schalter zum Zurückschalten.
3. **Nichts Privates wandert mit** – weder Interna noch Daten aus Einsendungen (§2.2).

Die konkrete Zuordnung und Reihenfolge ist privat dokumentiert.

---

## 5. Spikes (M0) – vor der Festlegung

| # | Frage | Aufbau | Erfolgskriterium | Wenn nicht |
|---|---|---|---|---|
| **S1** | Schafft libav + wgpu die Last? | 6 × Tesla 1280×960 H.264; 2 × 4K HEVC; 4 × 4K über Proxy; Windows, macOS, Linux | N-1; Sprung < 300 ms (N-3); verworfene Bilder < 1 % | Zero-Copy vorziehen; sonst GStreamer prüfen |
| **S2** | Trägt egui auf Android? | eframe-App, 2 Ströme über MediaCodec → wgpu, Datei über Speicherzugriff, Touch-Gesten | N-2, flüssige Bedienung, kein Absturz bei App-Wechsel | Android-Oberfläche in Kotlin/Compose, Kern + Wiedergabe in Rust über uniffi (nur die Oberfläche doppelt) |
| **S3** | Welche OCR-Maschine? | Tesseract vs. `ocrs` (reines Rust) vs. Pixelschrift-Vergleich, auf den OCR-Testvektoren und eigenen Testbildern | mindestens die Trefferquote der bestehenden Implementierung; läuft auf Android und als WASM | Tesseract je Plattform mitliefern |
| **S4** | Karte | `walkers` mit 10 000-Punkte-Strecke, Klick→Sprung, Kachel-Cache | flüssig bei Zoom/Verschieben | eigene Kachelebene auf wgpu |
| **S5** | Erweiterungs-Sandbox | Beispiel-Integration als WASM-Komponente, Upload über Host-Funktion | läuft auf allen Zielen, Mehrgröße vertretbar | Integrationen nur deklarativ + eingebaut |
| **S7** *(vor M10)* | Trägt das Kamera-WLAN? | Viofo A229 Pro am Android-Handy: Dateiliste, Download-Rate, **Range-Anfragen** (sonst kein Teil-Lesen), Aufnahmeverhalten der Kamera während der WLAN-Verbindung, Netzbindung neben mobilen Daten | Telemetrie einer Aufnahmeminute in Sekunden; Restzeiten realistisch | nur ganze gesicherte Dateien, Telemetrie erst nach Download |
| **S6** | Verlustfreier Zuschnitt über libav | Ergebnisse gegen `schnittzeiten_vektoren`/`framecrc_vektoren` und gegen Ergebnisse der ffmpeg-Kommandozeile | bitgleiche Videospur, gleiche Start-/Endzeiten | libav-Ausgabe an die bestehenden Zuschnittregeln anpassen |

---

## 6. Meilensteine

Größen relativ (S < M < L < XL); belastbare Zeitschätzung erst nach M0.

| M | Inhalt | Ergebnis | Größe | Abhängig |
|---|---|---|---|---|
| **M0** | Repos anlegen (`dashcam-core`, Player), CI-Matrix (Win/Mac/Linux/Android), Testvektoren übernehmen, **Spikes S1–S6**, Mockups bestätigen | Technik festgelegt | M | – |
| **M1** | **Kern: Extraktion.** `dc-io`, `dc-mp4`, `dc-format` (Tesla, Novatek), `dc-spur`, `dc-begleit`, `dc-heuristik`, `dc-cli` | `dashcam extract` liefert für Tesla und Viofo dieselben Spuren wie die bestehende Implementierung (Paritätstest) | L | M0 |
| **M2** | **Player-Grundgerüst:** Ordner öffnen, Gruppen, synchrone Wiedergabe mit Hauptuhr, Kachel-Layout frei anordenbar, Zeitleiste über die Fahrt, Karte mit Strecke + Marker, Telemetrie-HUD, i18n-Gerüst (de/en) | erste benutzbare Desktop-Fassung | XL | M1 |
| **M3** | **Bibliothek & einmaliges Einlesen:** Katalog, Auftragswarteschlange, Proxies, Vorschaubilder, Fahrten, Kalender, Orte, Filter, Suche, Ereignisse mit Grund, Einstellungen mit allen Automatik-Schaltern, Offline-Kacheln | Lastenheft L-1, L-4, L-5, L-6, L-7, L-8, L-17 | L | M2 |
| **M4** | **Import, Nachsichern & Zuschnitt:** Kartenerkennung, nur gesicherte kopieren + prüfen, Telemetrie der ungesicherten, **Kartensicht und Nachsichern**, Vorschläge, Überschreib-Schätzung, Duplikate, Karte leeren; verlustfreier Zuschnitt über Dateigrenzen und Perspektiven, Ablage; GPX/KML/CSV | L-2, L-13, L-16.1/2 | L | M3 |
| **M5** | **OCR-Rückfall** (`dc-ocr`, Lesebereich wählen, Korrektur) + **Vantrue/Kenwood/Transcend** | L-6.5, Kameras Stufe 1 komplett | M | M1, S3 |
| **M6** | **Einsendung:** `KanalZiel`, Integration für die Einsende-App des Autors (samt Mitliefern der Telemetrie), Webformular-Beschreibung, Bedingungen, Historie; WASM-Erweiterungen | L-14 | M | M4 |
| **M7** | **Analyse:** interessante Stellen, gefahren vs. erlaubt, „Was war hier?", Durchfahrten vergleichen | L-9 – L-12 | L | M3 |
| **M8** | **Android** auf Basis von S2: Wiedergabe, Bibliothek, Zuschnitt (MediaMuxer), Einsendung, USB-OTG-Import | L-0.1 Android | L | M4, S2 |
| **M9** | *(optional)* **Browser:** egui als WASM + WebCodecs-Dekoder + Zugriff über File System Access API; nur wenn N-1-Ziele im Browser erreichbar sind | Entscheidung „Browser ja/nein" | M | M3 |
| **M10** | *(Langzeitziel)* **Import über Kamera-WLAN, Android zuerst:** Kamera-Protokolle als Erweiterungen (zuerst Novatek/Viofo), `dc-io`-HTTP-Quelle, Kartensicht und Nachsichern über WLAN, Netzbindung an das Kamera-WLAN | L-2.15 | L | M4, M8, Spike S7 |
| **Übernahme** | Bestehende Logik je Baustein nach Rust übertragen, mit Paritätstest (§4) – parallel zu den Meilensteinen | eine Quelle für die Fachlogik | je S–M | M1, M5 |

Danach (zweite Stufe): Overlay-Export (L-16.3), Aufbewahrung (L-20), weitere Kameras (BlackVue, GoPro, 70mai,
Thinkware, Nextbase).

**Ganz am Ende der Prioritäten** (Entscheidung 2026-12-03): **Markierungen mitführen** (L-14.9/L-15.2). Zwei
Markierungen desselben Objekts zu verschiedenen Zeiten werden verbunden; Mitte und Größe gleiten dazwischen linear
mit, sodass ein durchs Bild wanderndes Kennzeichen mit wenigen Klicks durchgehend verpixelt ist. Umfang: Markierung
bekommt eine optionale Objekt-Kennung („gehört zu …“, beim Setzen kurz nach einer anderen vorgeschlagen), Zeitleiste
zeigt die Spanne, Export und Einsendung rechnen die Zwischenstellen aus; ohne Modell, ohne Netz. Größe S–M.

---

## 7. Risiken

| Risiko | Wirkung | Gegenmaßnahme |
|---|---|---|
| Mehrere 4K-HEVC-Ströme überfordern Rechner/Treiber | Ruckeln, Hauptversprechen verfehlt | Proxies als Standard (L-3.6), Spike S1 vor allem anderen |
| egui auf Android unausgereift (kaum Produktionserfahrung bekannt) | Android-Fassung verzögert | Spike S2 früh; Plan B Kotlin-Oberfläche über demselben Rust-Kern |
| Hardware-Dekodierung je Plattform unterschiedlich (Treiber, Profile, 10 Bit) | Plattformfehler | Software-Rückfall, Testmatrix mit echten Geräten, Diagnoseseite |
| Herstellerformate ändern sich mit Firmware | Telemetrie fehlt plötzlich | Leser als Erweiterungen, Korpus je Firmware, OCR-Rückfall |
| Übernahme in den Kern verschlechtert die bestehende Anwendung | Störungen im laufenden Betrieb | Paritätstest auf Korpus, Schalter zum Zurückschalten je Modul, alte Implementierung bleibt bis zur Freigabe |
| Tempolimit-Daten lückenhaft, Zuordnung an Kreuzungen falsch | falsche Überschreitungen | Toleranz, Hinweis (L-11.3), Funktion abschaltbar |
| OSM-Dienste (Kacheln, Nominatim, Overpass) drosseln | Ausfälle | Zwischenspeicher, eigener Server einstellbar, Offline-Pakete |
| Kartensicht langsam (Kartenleser, viele kleine Lesezugriffe beim Telemetrie-Lesen) | zäher Import | Lesezugriffe bündeln und ausdünnen, Telemetrie im Hintergrund nachladen, Fortschritt zeigen |
| Überschreib-Schätzung falsch (Firmware verhält sich anders) | Nutzer verlässt sich darauf | als Schätzung kennzeichnen, je Hersteller am Korpus prüfen |
| Kamera-WLAN-Schnittstellen sind nicht offiziell dokumentiert (Novatek: von der Szene nachgebaut), teils instabil, langsam (Berichte um 800 KB/s beim A129) | M10 aufwendig oder nur eingeschränkt | Spike S7 vorab; nur Teilbereiche übertragen; je Hersteller als Erweiterung, abschaltbar |
| FFmpeg-Lizenz (LGPL/GPL, Patente HEVC) | Verteilungsfrage | AGPL-Projekt kann eine GPL-Fassung nutzen; Hardware-Encoder bevorzugen; Entscheidung in M0 dokumentieren |
| Private Daten oder Interna der privaten Anwendung gelangen in die öffentlichen Repos | Datenschutzverstoß gegenüber Einsendern | Testdaten nur anonymisiert/selbst erzeugt (§2.2), Korpus privat, Durchsicht vor jeder Übernahme |
| Fremde AGPL-Beiträge im Kern binden nicht-öffentliche Nutzung durch den Autor | Pflicht zur Quelltext-Herausgabe dort | Entscheidung zu CLA vor dem ersten fremden Beitrag (§8) |

---

## 8. Organisation

- **Repos:** `DasPoseidon/dashcam-core` (neu, öffentlich), `DasPoseidon/DashcamPlayer` (dieses, öffentlich).
- **Sprache:** Deutsch in Doku, Commits und Bezeichnern der Fachlogik; Oberfläche mehrsprachig; README zusätzlich auf Englisch.
- **Versionen:** Kern semantisch versioniert; Player und andere Anwendungen nennen die Kernversion, gegen die sie gebaut sind.
- **Testkorpus echter Clips:** zu groß für Git und enthält personenbezogene Daten (Kennzeichen, Orte) →
  privater Speicher (z. B. eigener Cloud-Ordner), CI lädt ihn bei Bedarf. **Zu klären.**
- **Lizenz:** **AGPL-3.0-or-later** für `dashcam-core` und `DashcamPlayer` (entschieden 2026-12-01).
- **Beiträge Dritter – vor dem ersten fremden Pull Request entscheiden:** Solange nur der Autor Code beisteuert,
  kann er den Kern auch in eigener, nicht-öffentlicher Software frei nutzen. Stecken fremde AGPL-Beiträge im Kern,
  gilt dort die AGPL – bei Netzdiensten samt Quelltext-Angebot an deren Nutzer (AGPL §13). Wege: eine
  **Beitragsvereinbarung (CLA)**, die dem Autor die Nutzung unter anderen Bedingungen erlaubt, oder die eigene
  Software dann AGPL-konform betreiben. *(Keine Rechtsberatung – im Zweifel prüfen lassen.)*
- **Veröffentlichung:** Releases auf GitHub; Windows-Installer signieren (sonst SmartScreen-Warnung), macOS
  notarisieren (Apple-Entwicklerkonto nötig); Android über F-Droid und/oder Google Play.
- **Video-Lizenzen:** Bevorzugt die Hardware-Dekoder des Systems (VideoToolbox, Media Foundation, MediaCodec) –
  dann bringt das System die HEVC-Lizenz mit; eine mitgelieferte FFmpeg-Fassung ohne patentbelastete Software-Kodierer.

## 9. Nächste Schritte

1. Mockups abnehmen (Rückmeldung zu Layout, Abläufen, Begriffen).
2. Offene Punkte aus dem Lastenheft (§10) und diesem Plan (Korpus-Speicherort, Beitragsregeln) klären.
3. `dashcam-core` anlegen, Testvektoren übernehmen, CI aufsetzen.
4. Spike S1 (Mehrstrom-Dekodierung) – entscheidet am meisten.
