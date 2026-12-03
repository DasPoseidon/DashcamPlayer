# DashcamPlayer – Ideen und Vorüberlegungen

**Stand:** 2026-12-01 · Vorstufe zu [`01-Lastenheft.md`](01-Lastenheft.md) und [`02-Projektplan.md`](02-Projektplan.md),
die verbindlich sind. Dieses Dokument hält fest, was es schon gibt, welche Ideen auf dem Tisch lagen und was daraus
wurde.

Ziel: ein Videoplayer **für Dashcam-Material** – mehrere Perspektiven synchron, GPS-Karte, Telemetrie,
Fahrten-/Tages-/Ortsfilter, verlustfreier Zuschnitt, Import von der Speicherkarte, Einsendung an Kanäle. Für
Windows, macOS, Linux und Android, öffentlich unter AGPL-3.0-or-later.

> **Entscheidungen 2026-12-01**
> - **Nativer Video-Pfad** statt Webview-Player; der Fachkern wird eine **öffentliche Rust-Bibliothek
>   `dashcam-core`** (nutzbar nativ, als WebAssembly, aus Python und per Kommandozeile).
> - Kameras zuerst: **Tesla, Viofo/Novatek, Vantrue/Kenwood/Transcend und der OCR-Rückfall.**
> - **Import-Modell:** standardmäßig nur gesicherte Aufnahmen kopieren; Ungesichertes auf der Karte durchsehen und
>   nachsichern; von ungesicherten Aufnahmen optional nur die Telemetrie übernehmen.
> - **Jede Automatik ist einzeln abschaltbar.** Mehrsprachig von Anfang an.
> - **Langzeitziel Android:** Import über das WLAN der Kamera.
> - **Öffentlich:** Player und Kern für alle, AGPL-3.0-or-later.

---

## 1. Was es schon gibt – und was fehlt

Es gibt reichlich Vorarbeit. Keines der Projekte deckt aber die hier gewünschte Kombination ab.

| Projekt | Plattform | Technik | Kameras | Stärken | Lücken |
|---|---|---|---|---|---|
| [everydashcam](https://github.com/everydashcam/everydashcam) (AGPL) | Browser/PWA | Mediabunny, MapLibre, Chart.js, ONNX | VIOFO, 70mai, Vantrue, Thinkware, BlackVue, Garmin, GoPro, Nextbase, REDTIGER | Zuschnitt **ohne Neukodierung**, Tempo/G-Kraft-Diagramme, Ereignisse aus G-Kraft, Overlay-Export, GPX, Plate/Face-Erkennung | feste Layouts, kein Desktop/SD-Import, kein Kanal-Versand |
| [trip-viewer](https://github.com/alinnastac/trip-viewer) (MIT) | Win/Mac/Linux | **Tauri 2** + React + Rust (`mp4`, `rusqlite`) | Wolf Box, Thinkware, 70mai, Novatek-Familie | 1–4 Kanäle via `requestVideoFrameCallback`, SD-Import mit SHA-256 + Karte leeren, Places (lat/lon+Radius), Tags, SQLite | **kein Zuschnitt**, nur Timelapse-Export, GPS je Format lückenhaft |
| [Sentry-Six / Sentry Studio](https://github.com/Sentry-Six/Sentry-Six) (MIT) | Win/Mac/Linux | **Rust nativ**, VideoToolbox / MediaFoundation / GStreamer | nur Tesla + GM | 6 Kameras synchron, volle SEI-Telemetrie-HUD, Route nach Fahrzustand gefärbt, FSD-Disengagements, Blur-Editor | Tesla-only, Export neukodiert |
| [dashcam-studio](https://github.com/shinrajp/dashcam-studio) | Browser | JS, PP-OCRv4, WebCodecs | nur Tesla (auch verschlüsselt) | 6er-Grid, Telemetrie-HUD, Mehrfach-Zuschnitt, „Find in video" per Vision-Modell, IndexedDB-Index | Prototyp, Export immer neukodiert, keine Lizenz |
| [tripframe](https://github.com/JJanyar/tripframe) (MIT) | Browser | Vanilla JS, Leaflet, mp4-muxer | Viofo/Novatek `freeGPS`, BlackVue NMEA, GoPro GPMF | Export einer Kamera **ohne Neukodierung**, viele Diagramme (Höhe, Satelliten, HDOP), Marker→GPX, „Loud moments" | nur Front/Heck, keine freie Anordnung |
| [Cammetry](https://github.com/anivdas/Cammetry) (MIT) | Win/Mac | Python | nur Tesla | bis 6 Kameras, Offline-Karte, CSV-Telemetrie, Blur-Zonen | Tesla-only |
| [SentryDeck](https://github.com/danielchalmers/SentryDeck) | Windows | C# | nur Tesla | 2×2-Grid, 0,25–16× | Windows-only |
| [Dashcam Viewer Pro](https://dashcamviewer.com/features/) (kommerziell) | Win/Mac | – | sehr viele | Referenz für Funktionsumfang: Trips nach Lückenzeit (einstellbar), 100 Geotags mit Adresse per Reverse-Geocoding, G-Sensor | kein Lossless-Export dokumentiert, closed source |

**Formate / Vorarbeit, auf die man sich stützen kann**

- **Novatek/Viofo:** `moov` enthält ein nicht standardisiertes `gps ` Sub-Atom mit Offset/Größe je GPS-Box; Koordinaten im Format `DDDmm.mmmm`. Referenz: [`nvtk_mp42gpx.py`](https://github.com/miahi/a119_join/blob/master/nvtk_mp42gpx.py), [Beschreibung von Sergei Franco](https://sergei.nz/extracting-gps-data-from-viofo-a119-and-other-novatek-powered-cameras/), [DashCam_GPS_extractor](https://github.com/77Aymeric/DashCam_GPS_extractor), [dashcam-gpx](https://github.com/kingster/dashcam-gpx).
- **BlackVue:** GPS in separater Datei, „fast NMEA" (Zeitstempel-Präfix je Zeile abschneiden).
- **GoPro:** GPMF-Telemetriespur. **Google/Android:** CAMM. Beide von Mapillary-Tools gelesen.
- **Tesla:** ab Firmware 2025.44.25 (HW3+) je Videobild eine SEI-NAL mit Protobuf – [offiziell dokumentiert](https://github.com/teslamotors/dashcam). **Liegt in einer privaten Anwendung des Autors bereits erprobt vor**.
- **Offene Wünsche in der Szene** (also Differenzierungschancen): transparente Karten-Overlays, Höhenprofil,
  manueller GPS-Zeitabgleich, strukturierter Vorfallbericht.

### Unsere Nische

Die Kombination, die es **nirgends** gibt:

1. **Herstellerübergreifend _und_ mit OCR-Rückfall** für Kameras ohne eingebettete Telemetrie – das kann bisher niemand; eine erprobte Umsetzung des Autors existiert bereits.
2. **Frei anordenbare Perspektiven** statt fester Grids/PiP.
3. **Verlustfreier Zuschnitt auf allen Plattformen** (nur 2 von 7 Projekten können lossless überhaupt).
4. **Einsendung an Compilation-Kanäle** per nachrüstbarer Integration – gibt es nirgends.
5. **Desktop + Android + Browser aus einer Codebasis.**
6. **Öffentlicher Fachkern** (`dashcam-core`), den auch andere Anwendungen nutzen können – Verbesserungen wirken überall.

---

## 2. Funktionen – Wünsche und Vorschläge

### 2.1 Gewünscht

| # | Funktion | Ergebnis |
|---|---|---|
| F1 | Mehrere Perspektiven synchron, **frei anordenbar** | L-3 |
| F2 | GPS-Karte mit gefahrener Strecke – aus Metadaten **oder OCR** | L-5, L-6.5 |
| F3 | Sicherungen markieren, **mit Grund** | L-7 |
| F4 | Weitere Telemetrie (G-Kräfte, bei Tesla Blinker, Lenkung, Pedale …) | L-6 |
| F5 | Einmal einlesen, dann zwischenspeichern | L-1 |
| F6 | Filter nach Fahrt, Tag, Ort | L-8 |
| F7 | Verlustfreier Zuschnitt zum Ablegen | L-13 |
| F8 | Automatischer Import von der Speicherkarte – nur Gesichertes, Nachsichern möglich | L-2 |
| F9 | Einsendung an Kanäle, Integrationen nachrüstbar (YouTube gestrichen 2026-12-03) | L-14 |
| F10 | Mehrsprachige Oberfläche | L-18 |

### 2.2 Vorschläge und was daraus wurde

| Vorschlag | Status |
|---|---|
| Durchgehende Zeitleiste über die Fahrt, Lücken und „nur GPS" sichtbar | übernommen (L-4) |
| Zeitstempel-Korrektur je Karte/Fahrzeug, Versatz je Perspektive | übernommen (L-3.9, L-19) |
| Erkennung interessanter Stellen (Bremsen, G-Spitzen, Ausweichen, Hupe, Lautstärke) | übernommen, abschaltbar (L-12); auch als Vorschläge zum Nachsichern (L-2.6) |
| Tempo gefahren vs. erlaubt (OpenStreetMap `maxspeed`) | übernommen (L-11) |
| „Was war hier?" – alle Durchfahrten um einen Punkt | übernommen (L-9) |
| Zwei Durchfahrten derselben Strecke ortsgleich vergleichen | übernommen (L-10) |
| Lesezeichen, Notizen, Tags, Markierungen im Bild | übernommen (L-15) |
| Offline-Karten | übernommen (L-5.7) |
| Export GPX/KML/CSV, Standbilder | übernommen (L-16) |
| Profile für mehrere Fahrzeuge/Kamerasets | übernommen (L-19) |
| Anonymisieren vor dem Teilen über einen Blur-Dienst | übernommen, optional (L-14.9) |
| Overlay-Export (Tacho, Karte ins Bild), Aufbewahrungsregeln | zweite Stufe (L-16.3, L-20) |
| Statistik (km, Heatmap), CLI, Plugin-System für Kameraformate | in Planung (Kern: `dc-cli`, Format-Erweiterungen) |
| Kamera-Zeitabgleich per Audio-Kreuzkorrelation | **gestrichen** – setzt mehrere unabhängige Dashcams voraus |
| Vorfallbericht als PDF mit Prüfsummen | **gestrichen** |

## 3. Weiter

Anforderungen: [`01-Lastenheft.md`](01-Lastenheft.md) · Architektur, Probeläufe, Meilensteine:
[`02-Projektplan.md`](02-Projektplan.md).
