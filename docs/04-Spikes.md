# Ergebnisse der Spikes (M0)

Stand der Messungen und Entscheidungen. Fragen und Erfolgskriterien: Projektplan §5.

## S1 – Mehrstrom-Dekodierung (libav)

Werkzeug: `dp-messung` (Anleitung: `docs/03-Testanleitung-Desktop.md` §3.1).

| Umgebung | Ergebnis |
|---|---|
| Cloud-Container, 4 Kerne, nur CPU, FFmpeg 6.1 | kleine Ströme flüssig; 1 × 4K HEVC ≈ 0,85 × Echtzeit; 2 × 4K ruckeln (Hänger 44–55 %); mit `--max-breite 1280` flüssig; Sprünge 280–600 ms |
| Debian-Desktop | **offen** – Messung durch den Test-Agenten |
| Windows | offen (FFmpeg-Anbindung noch nicht festgelegt) |

Vorläufige Folgerung: Proxy bzw. verkleinerte Darstellung für nicht fokussierte Perspektiven ist Pflicht;
Hardware-Dekodierung (VA-API/D3D11VA/VideoToolbox) vor M3 angehen.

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

## S2, S3, S4, S5, S7

Noch nicht begonnen.
