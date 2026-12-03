# Einsendung an Kanäle

Lastenheft L-14. Einen Zuschnitt (Eintrag „Zuschnitt“ in der Fahrtenliste) sendet „Einsenden …“ an einen **Kanal**.
Ein Kanal ist eine **Beschreibungsdatei (JSON)** im Ordner `kanaele/` der Einstellungen:

- Linux: `~/.config/dashcam-player/kanaele/`
- Windows: `%APPDATA%\dashcam-player\kanaele\`
- portabel: `DashcamPlayer-Daten/einstellungen/kanaele/` neben dem Programm

So lassen sich Kanäle nachrüsten, ohne den Player neu zu bauen – und Kanäle mit **privaten Interna** (eigene
Einsende-App, Zugangsdaten) bleiben in einer Datei beim Nutzer, nie im öffentlichen Quelltext. Der Knopf „Beispiel
anlegen“ im Dialog legt die Vorlage unten an.

## Aufbau

```json
{
  "name": "Beispielkanal (Test)",
  "beschreibung": "Vorlage für eigene Kanäle – sendet an eine Testadresse.",
  "bedingungen": {
    "version": "1",
    "text": "Ich habe das Video selbst aufgenommen und darf es weitergeben.",
    "url": "https://example.org/bedingungen"
  },
  "vorgaben": { "max_dauer_s": 120, "max_mb": 500, "endungen": ["mp4"] },
  "angaben": [
    { "schluessel": "name", "bezeichnung": "Name" },
    { "schluessel": "email", "bezeichnung": "E-Mail", "art": "email", "pflicht": true },
    { "schluessel": "anonym", "bezeichnung": "Anonym veröffentlichen", "art": "ja_nein" },
    { "schluessel": "wuensche", "bezeichnung": "Wünsche", "art": "mehrzeilig" }
  ],
  "ziel": {
    "art": "http",
    "url": "https://example.org/upload",
    "datei_feld": "video",
    "begleitdatei_feld": "telemetrie",
    "felder": {
      "name": "{name}", "email": "{email}", "anonym": "{anonym}", "nachricht": "{wuensche}",
      "ort": "{ort}", "lat": "{lat}", "lon": "{lon}", "datum": "{datum}", "uhrzeit": "{uhrzeit}",
      "perspektive": "{rolle}", "versatz_s": "{versatz_s}"
    }
  }
}
```

| Feld | Bedeutung |
|---|---|
| `name`, `beschreibung` | Anzeige im Dialog |
| `bedingungen` | Text/Link; vor dem Senden zu bestätigen. Neue `version` → neu bestätigen (L-14.4) |
| `vorgaben` | `max_dauer_s`, `min_dauer_s`, `max_mb`, `endungen` – geprüft vor dem Senden (L-14.5) |
| `angaben` | abgefragte Felder: `schluessel`, `bezeichnung`, `art` (`text`, `mehrzeilig`, `email`, `ja_nein`, `auswahl` mit `werte`), `pflicht`; je Kanal gemerkt (L-14.6) |
| `ziel` | `{"art": "http", …}` (Webformular, `multipart/form-data`), `{"art": "tus", "url", "metadaten", "begleitdatei"}` (wiederaufnehmbar, siehe unten) oder `{"art": "email", "adresse", "betreff", "text"}` |
| `telemetrie` | Begleitdatei (`.gps.json`) mitsenden, Standard `true` (Feld `begleitdatei_feld` beim HTTP-Ziel) |

**Vorlagen** in `felder`, `metadaten`, `betreff`, `text`: `{schluessel}` jeder Angabe sowie automatisch `{ort}`, `{lat}`, `{lon}`,
`{datum}`, `{uhrzeit}`, `{dauer_s}`, `{rolle}` (Perspektive), `{versatz_s}` (Beginn des Zuschnitts in der
Originalfahrt), `{datei}`, `{kanal}`; mit aktivem Profil (L-19) `{profil}`, `{kamera}` und – wenn die Zeitzone der
Kamera eingetragen ist – `{zeitzone}` (`UTC+1`) und `{zeit_utc}` (Beginn als UTC, `2026-03-14T08:20:00Z`).

### Wiederaufnehmbares Hochladen (tus)

Für große Videos über wacklige Verbindungen: Ziel `tus` spricht das offene [tus-Protokoll 1.0](https://tus.io)
(Kern: `POST` legt den Upload an, `HEAD` fragt den Stand ab, `PATCH` lädt ab dort hoch). Viele Upload-Dienste und
Server-Bausteine (z. B. tusd) können das.

```json
"ziel": {
  "art": "tus",
  "url": "https://example.org/files/",
  "metadaten": { "name": "{name}", "email": "{email}", "ort": "{ort}", "datum": "{datum}" },
  "begleitdatei": true
}
```

- `metadaten` gehen als `Upload-Metadata` mit (Base64); `filename` und `filetype` setzt der Player.
- `begleitdatei: true` lädt die Telemetrie als zweiten Upload hinterher; dessen Metadaten tragen unter `bezug` die
  Adresse des Videos.
- Die Adresse des angelegten Uploads wird sofort gemerkt (`einsendungen_offen.json` neben der Historie, mit Größe und
  Änderungszeit der Datei, höchstens 7 Tage). Nach Abbruch, Netzfehler oder Absturz steht im Dialog „Fortsetzen“: es
  geht an der Stelle weiter, die der Kanal bestätigt. Kennt der Kanal den Upload nicht mehr, wird neu angelegt.
  „Neu beginnen“ verwirft den angefangenen Upload.
- Als Quittung steht die Adresse des Uploads in der Historie.

## Verhalten

- Gesendet wird nur auf Klick „Senden“, mit Fortschritt und Abbrechen; das Video wird gestreamt (L-14.8). Fortsetzen
  nach einem Abbruch geht bei `tus`-Zielen; ein Webformular (`http`) beginnt von vorn.
- Jede Einsendung landet in der Historie (Datenordner `einsendungen.json`) mit Status und Antwort des Kanals
  (z. B. Eingangsnummer) – L-14.7. Doppelte Einsendungen werden angezeigt.
- E-Mail-Ziel: öffnet das E-Mail-Programm mit Betreff und Text; das Video hängt man selbst an.
- Anonymisieren (L-14.9): Liegen in der gewählten Perspektive Markierungen (Kennzeichen, Gesichter – von Hand
  gesetzt), bietet der Dialog „Markierungen verpixeln (neu kodiert)“ an. Die verpixelte Fassung entsteht im
  Zwischenspeicher (`einsenden/`, nur die jeweils letzte bleibt liegen) in Originalgröße, mit Ton, sofern das
  Original welchen hat; gesendet bzw. zum Anhängen genannt wird dann sie. In die Videodatei eingebettete Telemetrie
  geht dabei verloren, die Begleitdatei wird weiter mitgesendet, wenn der Kanal sie will.
- Noch offen: Erweiterungen per WASM (Spike S5); ganz zuletzt Markierungen zwischen zwei Zeitpunkten mitführen.
  YouTube ist gestrichen.
