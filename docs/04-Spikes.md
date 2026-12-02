# Ergebnisse der Spikes (M0)

Stand der Messungen und Entscheidungen. Fragen und Erfolgskriterien: Projektplan §5.

## S1 – Mehrstrom-Dekodierung (libav)

Werkzeug: `dp-messung` (Anleitung: `docs/03-Testanleitung-Desktop.md` §3.1).

| Umgebung | Ergebnis |
|---|---|
| Cloud-Container, 4 Kerne, nur CPU, FFmpeg 6.1 | kleine Ströme flüssig; 1 × 4K HEVC ≈ 0,85 × Echtzeit; 2 × 4K ruckeln (Hänger 44–55 %); mit `--max-breite 1280` flüssig; Sprünge 280–600 ms |
| Debian-Desktop | **offen** – Messung durch den Test-Agenten |
| Windows | offen (FFmpeg-Anbindung noch nicht festgelegt) |

Vorläufige Folgerung: Proxy bzw. verkleinerte Darstellung für nicht fokussierte Perspektiven ist Pflicht.

**Hardware-Dekodierung** ist eingebaut (`FfmpegDekoder::oeffnen_mit(…, hardware)`, `dp-messung --hw`, Einstellung im
Player, Standard an): VA-API/CUDA unter Linux, D3D11VA/DXVA2 unter Windows, VideoToolbox unter macOS; Gerät über
`hw_device_ctx`, Bilder per `av_hwframe_transfer_data` in den Hauptspeicher, dann wie bisher nach RGBA. Ohne
passendes Gerät Software. Hier (Container ohne GPU) nur der Rückfall geprüft – **Messung mit Hardware offen**
(Debian-Desktop). Nächster Schritt danach: Zero-Copy (NV12 direkt als Textur, Umrechnung im Shader).

## S6 – Verlustfreier Zuschnitt über libav

Baustein `dp-schnitt`: Umpacken ohne Neukodierung, Zeiten aus `dc-schnitt`, Muxer und concat-Demuxer von libav;
nachgebaut ist nur das Verhalten der ffmpeg-Kommandozeile beim Stromkopieren (Stromauswahl, Suchen inkl.
Schätzung für Container ohne PTS-Suche, Zeitversatz, Ende nach `-t`, Beginn am Schlüsselbild, `mux_fixup_ts`).

Test `crates/dp-schnitt/tests/vergleich.rs` gegen `ffmpeg [-ss] -i … [-t] -c copy -avoid_negative_ts make_zero`
plus concat, Vergleich über `framecrc` aller Ströme (Zeitstempel, Dauer, Größe, Prüfsumme jedes Pakets):

| Fall | Ergebnis (FFmpeg 6.1) |
|---|---|
| H.264 + AAC mit B-Frames: Mitte, bis Ende, ab Anfang | paketgenau gleich |
| MPEG-TS (ohne Index, 3 s Vorlauf) | paketgenau gleich |
| über eine Dateigrenze, über drei Dateien (ganze Dateien direkt) | paketgenau gleich |
| synthetischer Tesla-Clip (H.264, SEI-Telemetrie bleibt im Video) | paketgenau gleich |
| HEVC mit B-Frames (`hvc1`) | paketgenau gleich |

**Entscheidung:** Zuschnitt auf dem Desktop über libav im Prozess, kein ffmpeg-Programm nötig. Eingebettete
Telemetrie außerhalb des Videostroms (Novatek `freeGPS`) geht wie bei der Kommandozeile verloren – deshalb
schreibt der Player auf Wunsch eine Begleitdatei (`.gps.json`, Zeiten ab Anfang des Ergebnisses).
Offen: Android (MediaMuxer, M8).

## S4 – Karte

`walkers` (im Projektplan vorgesehen) ist zum Zeitpunkt des Spikes für egui 0.37 gebaut, der Player nutzt 0.38;
zwei egui-Versionen nebeneinander gehen nicht. **Entscheidung:** eigene, kleine Kachelkarte
(`dp-kacheln` + Widget im Player, zusammen rund 500 Zeilen): Web-Mercator, zwei Ladefäden, Zwischenspeicher auf
der Platte (30 Tage), gröbere Kachel als Platzhalter, Ziehen/Mausrad/„Folgen“, Klick springt. HTTP über `ureq`
(rustls + Zertifikate des Systems) statt reqwest/tokio – kleiner, auch für Android geeignet (dort muss der
Plattform-Verifier noch angebunden werden).

- Netz nur nach Zustimmung (Knopf in der Karte bzw. Einstellung), Namensnennung „© OpenStreetMap“ sichtbar,
  User-Agent nennt die Anwendung, keine Massenabrufe. Für viele Nutzer ist ein eigener Kachelserver bzw.
  ein Anbieter mit Nutzungsbedingungen nötig – die Vorlage ist dafür austauschbar (`Quelle`).
- Offen: Messung mit 10 000-Punkte-Strecke auf dem Desktop.

### Offline-Karte (Vektorkacheln, `dp-vektorkarte`)

Quelle sind die täglichen **Protomaps-Builds** (`https://build.protomaps.com/JJJJMMTT.pmtiles`, ganze Welt, Zoom
0–15, rund 140 GB, OpenStreetMap-Daten unter ODbL). Der Player lädt daraus per HTTP-Teilabruf (Range) nur die
Kacheln eines Gebiets und schreibt sie in eine eigene PMTiles-Datei im Zwischenspeicher
(`~/.cache/dashcam-player/karten/gebiet.pmtiles`). PMTiles lesen/schreiben, MVT-Dekoder und Zeichnen (tiny-skia,
dunkler Stil, Ortsnamen getrennt geliefert und von egui ohne Überlappung gesetzt) sind eigener Code ohne
Kartenbibliothek, laufen also auch unter Android. Eine Kachel (512 px) braucht im Release-Build rund 20 ms.

Gemessene Größen (Build 20261202; nur Verzeichnisse gelesen, gleiche Kacheln einmal gezählt):

| Gebiet | Kacheln | Größe |
|---|---|---|
| Welt, Zoom 0–6 | 5 461 | 45 MB |
| Deutschland (Rechteck), Zoom 0–10 | 1 370 | 157 MB |
| Deutschland (Rechteck), Zoom 0–12 | 20 827 | 889 MB |
| Deutschland (Rechteck), Zoom 0–13 | 82 171 | 1,8 GB |
| Stadt 20 × 20 km, Zoom 0–15 | 1 015 | 24 MB |
| Strecke ~200 km, ±0,5 km, Zoom 0–15 | 1 297 | 26 MB |
| Strecke ~200 km, ±2 km, Zoom 0–15 | 3 113 | 47 MB |
| Demo-Runde (~6 km), ±2 km, Zoom 0–15 | 131 | 6,6 MB |

**Entscheidung:** Standard ist ein **Streifen um alle Fahrten** (±2 km, wählbar 0,5/2/5 km): bis Zoom 10 das
umgebende Rechteck (Übersicht ohne Löcher), darüber nur die Kacheln nahe der Strecke. Ganz Deutschland in voller
Tiefe (geschätzt 5–8 GB) wird nicht angeboten. Erst „Größe ermitteln“, dann „Laden“ – beides nur auf Knopfdruck.
Builds werden etwa eine Woche vorgehalten; der Player nimmt den neuesten der letzten 14 Tage.

## S2, S3, S5, S7

Noch nicht begonnen.
