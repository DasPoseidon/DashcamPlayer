# DashcamPlayer

Videoplayer für Dashcam-Aufnahmen. Ziel: mehrere Perspektiven synchron und frei angeordnet, gefahrene Strecke auf
der Karte, Telemetrie (Tempo, G-Kräfte, bei Tesla Blinker, Gang, Lenkung, Autopilot), Markierung gesicherter
Stellen mit Grund, Filter nach Fahrt, Tag und Ort, verlustfreier Zuschnitt und Import von der Speicherkarte.

> **Stand:** frühe Entwicklung (Meilenstein M0/M1). Lauffähig: Einlesen eines Ordners mit Fahrtenbildung und
> Zwischenspeicher, synchrone Wiedergabe mehrerer Perspektiven (FFmpeg), drei Anordnungen, Karte (auf Wunsch mit
> OpenStreetMap-Kacheln und „Was war hier?“), Telemetrie,
> Ereignisse, Filter nach Tag und Sicherung, verlustfreier Zuschnitt (In/Out, über Dateigrenzen, mit
> GPS-Begleitdatei), Import von der Speicherkarte (nur gesicherte, geprüft, fortsetzbar; Karte durchsehen und
> nachsichern), Einstellungen mit abschaltbaren Automatiken, Deutsch/Englisch.

Unterstützt (über [dashcam-core](https://github.com/DasPoseidon/dashcam-core)): Tesla (Telemetrie aus den
Videos), Viofo/Novatek (GPS aus `freeGPS`-Blöcken), Vantrue/Kenwood/Transcend-Dateinamen, OCR-Rückfall in
Vorbereitung.

## Bauen

Linux (Debian/Ubuntu):

```bash
sudo apt-get install -y build-essential pkg-config clang libavcodec-dev libavformat-dev libavutil-dev \
  libswscale-dev libswresample-dev libavdevice-dev libavfilter-dev libxkbcommon-dev libwayland-dev
cargo run --release -p dashcam-player -- --demo
```

Windows/macOS vorerst ohne FFmpeg (nur Demo mit Testbildern):

```bash
cargo run --release -p dashcam-player --no-default-features -- --demo
```

Aufruf: `dashcam-player [ORDNER] [--demo] [--sprache de|en] [--abspielen] [--layout front|raster|bib] [--zeit S]`.
Tasten: Leertaste Wiedergabe, `,`/`.` Einzelbild, Pfeiltasten ±2 s, `I`/`O` In-/Out-Punkt.

## Dokumentation

- [Ideen](docs/00-Ideen.md) · [Lastenheft](docs/01-Lastenheft.md) · [Projektplan](docs/02-Projektplan.md)
- [Testanleitung Desktop](docs/03-Testanleitung-Desktop.md) · [Ergebnisse der Spikes](docs/04-Spikes.md)

## Lizenz

[AGPL-3.0-or-later](LICENSE)
