# DashcamPlayer

Videoplayer für Dashcam-Aufnahmen. Ziel: mehrere Perspektiven synchron und frei angeordnet, gefahrene Strecke auf
der Karte, Telemetrie (Tempo, G-Kräfte, bei Tesla Blinker, Gang, Lenkung, Autopilot), Markierung gesicherter
Stellen mit Grund, Filter nach Fahrt, Tag und Ort, verlustfreier Zuschnitt und Import von der Speicherkarte.

**Stand:** frühe Entwicklung (Meilensteine M0–M4 in Arbeit). Lauffähig:

- Bibliothek aus mehreren beobachteten Ordnern oder ein einzelner Ordner; Fahrten, Zwischenspeicher, Filter nach
  Tag und Sicherung
- synchrone Wiedergabe mehrerer Perspektiven (FFmpeg, Hardware-Dekodierung mit Rückfall auf Software), drei
  Anordnungen, Telemetrie-Einblendung, Zeitleiste mit Ereignissen und Tempoverlauf
- Karte (auf Wunsch mit OpenStreetMap-Kacheln) und „Was war hier?“ über alle Fahrten
- verlustfreier Zuschnitt (In/Out, über Dateigrenzen und Perspektiven, GPS-Begleitdatei, Nachsichern mit Grund)
- Import von der Speicherkarte: nur gesicherte, mit Prüfsumme, fortsetzbar; Karte direkt durchsehen
- Einstellungen mit einzeln abschaltbaren Automatiken; Deutsch und Englisch

Unterstützt (über [dashcam-core](https://github.com/DasPoseidon/dashcam-core)): Tesla (Telemetrie aus den
Videos), Viofo/Novatek (GPS aus `freeGPS`-Blöcken), Vantrue/Kenwood/Transcend-Dateinamen, OCR-Rückfall in
Vorbereitung.

## Herunterladen

Unter [Releases](https://github.com/DasPoseidon/DashcamPlayer/releases) gibt es portable Ausgaben ohne Installation:

- **Linux:** `DashcamPlayer-…-x86_64.AppImage` – ausführbar machen (`chmod +x`) und starten; braucht glibc ≥ 2.39
  (Ubuntu 24.04, Debian 13, Fedora 40 oder neuer).
- **Windows:** `…-windows-x64-portable.zip` (entpacken, `DashcamPlayer.exe` starten; schreibt nur in den Ordner
  daneben) oder `…-windows-x64.exe` (eine einzelne Datei).

Details: [docs/07-Release.md](docs/07-Release.md).

## Bauen

Linux (Debian/Ubuntu):

```bash
sudo apt-get install -y build-essential pkg-config clang libavcodec-dev libavformat-dev libavutil-dev \
  libswscale-dev libswresample-dev libavdevice-dev libavfilter-dev libxkbcommon-dev libwayland-dev libasound2-dev
cargo run --release -p dashcam-player -- --demo
```

Windows/macOS vorerst ohne FFmpeg (nur Demo mit Testbildern):

```bash
cargo run --release -p dashcam-player --no-default-features -- --demo
```

Aufruf: `dashcam-player [ORDNER] [--demo] [--sprache de|en] [--abspielen] [--layout front|raster|bib] [--zeit S]`.
Tasten: Leertaste Wiedergabe, `,`/`.` Einzelbild, Pfeiltasten ±2 s, `I`/`O` In-/Out-Punkt, `B` Lesezeichen, `J`/`K`/`L`
langsamer/Pause/schneller. Rechtsklick ins Bild: Spiegeln, Drehen, Standbild.

## Dokumentation

- [Ideen](docs/00-Ideen.md) · [Lastenheft](docs/01-Lastenheft.md) · [Projektplan](docs/02-Projektplan.md)
- [Testanleitung Desktop](docs/03-Testanleitung-Desktop.md) · [Ergebnisse der Spikes](docs/04-Spikes.md)

## Lizenz

[AGPL-3.0-or-later](LICENSE)
