# DashcamPlayer – Hinweise für Claude Code

Videoplayer für Dashcam-Material (mehrere Perspektiven synchron, GPS-Karte, Telemetrie, Sicherungen).
Lizenz AGPL-3.0-or-later, öffentlich. Planung: `docs/00-Ideen.md`, `docs/01-Lastenheft.md`, `docs/02-Projektplan.md`.

## Zuerst: Wo läufst du, was ist zu tun?

- **Auf dem Rechner des Nutzers** (keine Umgebungsvariable `CLAUDE_CODE_REMOTE_SDK_URL`; unter Linux ist `DISPLAY`
  oder `WAYLAND_DISPLAY` gesetzt, **unter Windows gilt das immer**) **und ohne genaueren Auftrag** – „mach mal“,
  „leg los“, „teste“, „prüf das“ o. ä.:
  Das ist ein **Desktop-Auftrag**: erst der Desktop-Test nach **`docs/03-Testanleitung-Desktop.md`** (Kurzfassung
  dort am Anfang; **unter Windows der Abschnitt „Windows“** am Ende), dann die offenen Aufgaben aus
  **`docs/06-Desktop-Backlog.md`** (dort steht, welche für Windows gelten). **Entwickeln ist erlaubt** (gleiches
  Modell wie in der Cloud): Fehler, die sich nur mit echten Clips oder der Karte zeigen, selbst beheben – nach den
  Regeln unten, mit synthetisch nachgebautem Test, denselben Prüfungen vor jedem Commit, auf dem eigenen Zweig
  `test/*` (kein Pull Request) und im Bericht genannt.
- **In einer Cloud-Sitzung** oder mit konkretem Entwicklungsauftrag: Weiterentwicklung nach Lastenheft und
  Projektplan; Stand je Anforderung in `docs/05-Stand.md`.
  Aufgaben, die echte Hardware, echte Clips, die Speicherkarte oder ein Netz ohne Proxy brauchen, kommen in
  `docs/06-Desktop-Backlog.md`. Ergebnisse des Desktop-Agenten liegen auf Zweigen `test/*` unter `berichte/`.

## Aufbau

- Auswertung der Dateien (MP4, Telemetrie, GPS-Bereinigung, OCR-Text, Ereignisse, Fahrten, Zuschnitt) liegt im
  eigenen Repo **`dashcam-core`** (`dc-*`-Crates), eingebunden als Git-Abhängigkeit mit fester `rev` in
  `Cargo.toml`. Änderungen an der Auswertung gehören dorthin, nicht hierher.
- `crates/dp-wiedergabe` – Uhr, Dekoder-Schnittstelle, Kette über Dateien, Strom (Dekoder-Thread), FFmpeg-Dekoder
  (Feature `ffmpeg`) mit optionaler Hardware-Dekodierung (`unsafe` nur im Modul `roh`); Ton über cpal (Feature
  `ton`, unter Linux mit `libasound2-dev`; ohne Gerät läuft der Player stumm).
- `crates/dp-bibliothek` – Ordner einlesen, Analyse-Zwischenspeicher, Fahrten, Demo-Bibliothek.
- `crates/dp-l10n` – Übersetzung (gettext-PO, `po/en.po`); Quelltexte sind Deutsch.
- `crates/dp-schnitt` – verlustfreier Zuschnitt über libav; Test `vergleich` prüft paketgenau gegen die
  ffmpeg-Kommandozeile (Spike S6). `unsafe` nur im Modul `roh`.
- `crates/dp-export` – Videoexport mit Neukodierung: Leinwand (tiny-skia, Text über ab_glyph), Perspektiven
  zusammensetzen, Kodieren als MP4 (Feature `ffmpeg`; libx264 → Hardware/System-H.264 → MPEG-4).
- `crates/dp-import` – Speicherkarte erkennen, nur gesicherte Aufnahmen kopieren und prüfen (BLAKE3); schreibt nur
  auf Klick auf die Karte (Modul `karte_schreiben`).
- `crates/dp-kacheln` – Kartenkacheln (Web-Mercator, Laden, Zwischenspeicher); Netz nur nach Zustimmung.
- `crates/dp-vektorkarte` – Offline-Karte: PMTiles lesen/schreiben, MVT dekodieren, mit tiny-skia zeichnen, Gebiet
  (Streifen um Fahrten) aus dem Protomaps-Build per HTTP-Teilabruf übernehmen.
- `crates/dp-tempolimit` – Tempolimits aus OpenStreetMap (Overpass), Zuordnung zur Spur, Überschreitungen.
- `crates/dp-einsendung` – Einsendung an Kanäle: Kanalbeschreibung (JSON, `docs/08-Einsendung.md`), Prüfen,
  HTTP-Upload, Historie. Private Kanäle nur als Datei beim Nutzer, nie im Repository.
- `crates/dp-messung` – Messwerkzeug für Spike S1 (Wiedergabe-Leistung).
- `crates/dashcam-player` – egui/eframe-Oberfläche.

## Regeln

- Bezeichner, Kommentare, Commit-Nachrichten und Doku auf **Deutsch**.
- Jeder sichtbare Text läuft über `tr.t("…")`, `tr.tf(…)` oder `tr.tn(einzahl, mehrzahl, n)` und braucht einen
  Eintrag in `crates/dp-l10n/po/en.po` – der Test `alle_texte_im_englischen_katalog` prüft das.
- Jede automatische Funktion muss abschaltbar sein.
- Nie in eingelesene Ordner oder auf Speicherkarten schreiben; nur in den Zwischenspeicher
  (`~/.cache/dashcam-player/`) oder in vom Nutzer gewählte Ziele. Ausnahmen, je nur auf Klick:
  `dp-import/src/karte_schreiben.rs` – gesicherte Videos löschen (nur nach bestätigter Warnung) und Begleitdateien
  auf die Karte (zusätzlich nur nach Opt-in in den Einstellungen) – sowie, nach Opt-in, Begleitdateien neben die
  Clips der Bibliotheksordner (`App::begleitdateien_schreiben`, nur wo noch keine liegt).
- Keine echten Dashcam-Clips, Koordinaten, Kennzeichen oder persönlichen Daten committen. Testdaten in
  `testdaten/` sind synthetisch (erzeugt mit den Skripten in `dashcam-core/werkzeuge/testdaten/`).
- Ändert sich das Format von `DateiAnalyse`, `AUSWERTER_VERSION` in `dp-bibliothek` erhöhen.

## Prüfen vor jedem Commit

```bash
cargo fmt --all
RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets
RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets --no-default-features --exclude dp-schnitt
cargo test --workspace
```

Linux braucht für das Feature `ffmpeg` die libav-Entwicklungspakete (siehe CI bzw. Testanleitung).

Oberfläche ohne Bildschirm prüfen (Ergebnis-PNG ansehen):

```bash
xvfb-run -a -s "-screen 0 1600x1000x24" ./target/debug/dashcam-player --demo --abspielen --ohne-einstellungen \
  --sprache en --layout raster --zeit 55 --bildschirmfoto /tmp/demo.png
```

Weitere Schalter für Bildschirmfotos: `--layout NAME` (auch ein eigenes Layout aus den Einstellungen), `--marken IN,OUT`, `--zeitleiste VON,BIS` (gezoomte Zeitleiste), `--thema hell|dunkel|system`, `--fenstergroesse 400x800 --bereich fahrten|video|karte`
(schmale Ansicht unter 720 Punkten Breite), `--fenster einstellungen|zuschnitt|import|hier|ereignisse|vergleich|aehnliche|vorgemerkt|kalender|ocr|einsenden|gps|profile|videoexport|karte|ablage|assistent` (`einstellungen:bibliothek` u. ä. öffnet einen Bereich; bei
`import` ist ORDNER die Karte); `DP_KARTEN=/pfad` lässt die Kartensuche einen Ordner wie eine eingesteckte Karte behandeln. `--diagramme tempo,g,gaspedal,lenkung` schaltet Diagramme unter der Zeitleiste zu. `--eigenes-fenster Heck|vergleich` öffnet eine Perspektive bzw. den Vergleich in einem eigenen Programmfenster (das interne Bildschirmfoto zeigt nur das Hauptfenster; das eigene mit `import -window root` aufnehmen). `--ziehen X,Y,DX,DY` spielt eine Sekunde nach dem Start ein Ziehen mit der Maus ein (z. B. ein Fenster an der Titelleiste). Neue Fenster
`.order(egui::Order::Foreground)` geben – sonst liegen sie hinter den Perspektiven-Fenstern. `ui.put` verschiebt in
egui 0.38 den Layout-Cursor – für Überlagerungen eine Kind-Ebene (`ui.new_child`) nehmen. Die Standardschrift
hat keine Zeichen wie ●, ▶, ◀, ⚠ – Text oder gezeichnete Formen verwenden. Farben nie fest für dunklen Grund
wählen: `crate::farben` (`fb`, `je`, `passend`) bzw. `ui.visuals()` nutzen und beide Themen ansehen. `--alle-fahrten` schaltet „Alle Fahrten“ auf der Karte ein. `--online-karte` lädt echte Kacheln
(nicht in der CI); `--offline-karte DATEI.pmtiles` nimmt eine bestimmte Offline-Karte. Echte Netztests (Protomaps)
laufen nur mit `DP_NETZTEST=1`; das Herausziehen (XDND) prüft `xvfb-run -a cargo test -p dashcam-player ziehfenster -- --ignored`; `DP_GEBIET_ZIEL=/pfad.pmtiles` legt dabei den Streifen um die Demo-Runde ab.
