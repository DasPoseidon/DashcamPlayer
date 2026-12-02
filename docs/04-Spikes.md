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
- Offen: Offline-Kacheln (PMTiles, M3), Messung mit 10 000-Punkte-Strecke auf dem Desktop.

## S2, S3, S5, S7

Noch nicht begonnen.
