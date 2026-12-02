# Desktop-Nachtest Ubuntu – 2026-12-02 (D-7, D-8)

Stand DashcamPlayer `2a1520c`, gleicher Rechner wie im Bericht `2026-12-02-ubuntu.md` (VM, 16 Kerne, llvmpipe,
kein VA-API, KDE Plasma unter Wayland). Karte nur lesend unter `/mnt`; Kartenzustand vor/nach dem Import verglichen:
**unverändert**.

## Bauen und Tests
- `cargo build --release` ok.
- `cargo test --workspace`: 83 bestanden, **1 fehlgeschlagen**: `dp-import` `karten_erkennen`
  (`tests/import.rs:82`, `left: 3, right: 2`). Der Test ruft `finden()` auf, das auch echte Einhängepunkte
  einbezieht – seit der `/mnt`-Korrektur wird die eingesteckte Karte gefunden. Kein Fehler im Player, aber der Test
  schlägt auf jedem Rechner mit eingesteckter Karte fehl. Vorschlag: im Test nur die übergebenen Pfade prüfen.
- Tests hinterlassen Ordner in `/tmp` (`dp-bibliothek-viofo-*`, `-tesla-*`, `-speicher-*`, je Lauf ~1 MB).

## D-8.1 Speicher – behoben
Echte Fahrt (Viofo, 4K + 2K + 1080p, durchgehend Video), 5 min abspielen, Tempolimits an:

| t | 0 s | 60 s | 120 s | 180 s | 240 s | 300 s |
|---|---|---|---|---|---|---|
| RSS | 1192 MB | 1208 MB | 1274 MB | 1402 MB | 1418 MB | 1464 MB |

Vorher > 10 GB nach 30 s. Bild und Kamerauhr synchron (Fahrtzeit 12:56:07, Einblendung 12:56:08).
Kleiner Befund: In einer Lücke der Fahrt (keine Aufnahme) bleibt das letzte Bild der Perspektive stehen
(Einblendung zeigt eine Zeit Minuten vor der Fahrtzeit), andere Perspektiven zeigen „…“ – ein Hinweis „Lücke“ fehlt.

## D-8.2 Spike S1 neu (je 2 Läufe, maxRSS aus `/usr/bin/time`)
Wichtig: Eine erste Messreihe war durch meine eigene Live-Ansicht (ffplay → kwin/krdpserver, Last 17–25) verfälscht
und ist verworfen. Während der gültigen Reihe lief nur der Remote-Desktop-Dienst (`krdpserver`, ~1,3 Kerne).

| Name | Lauf | flüssig | Sprung<300 | verworfen | Hänger max | erstes Bild ms | Sprung median/max ms | CPU | maxRSS |
|---|---|---|---|---|---|---|---|---|---|
| referenz | 1 | ja | ja | 0.0, 0.0, 0.0, 0.0 % | 0.0 % | 58 | 22/31 | 119% | 526 MB |
| referenz | 2 | ja | ja | 0.0, 0.0, 0.0, 0.0 % | 0.0 % | 42 | 34/36 | 134% | 550 MB |
| 4k-einzeln (1.58×) | 1 | ja | nein | 0.0 % | 0.1 % | 1147 | 294/410 | 349% | 1020 MB |
| 4k-einzeln (1.51×) | 2 | ja | ja | 0.0 % | 0.1 % | 965 | 234/268 | 327% | 1055 MB |
| 4k-einzeln-hw | 1 | nein | nein | 0.2 % | 62.6 % | 1340 | 327/514 | 310% | 686 MB |
| 4k-einzeln-hw | 2 | ja | nein | 0.0 % | 0.0 % | 1007 | 249/301 | 271% | 992 MB |
| 4k-x2 | 1 | ja | nein | 0.0, 0.0 % | 0.0 % | 1289 | 375/434 | 481% | 1382 MB |
| 4k-x2 | 2 | ja | nein | 0.3, 0.3 % | 0.0 % | 973 | 345/423 | 420% | 1436 MB |
| 4k-x2-proxy | 1 | ja | nein | 0.0, 0.0 % | 0.0 % | 954 | 347/411 | 382% | 802 MB |
| 4k-x2-proxy | 2 | ja | nein | 0.0, 0.0 % | 0.0 % | 933 | 313/416 | 382% | 806 MB |
| viofo-3x | 1 | ja | nein | 0.0, 0.0, 0.0 % | 0.0 % | 1042 | 883/1047 | 583% | 1698 MB |
| viofo-3x | 2 | nein | nein | 1.2, 0.3, 0.3 % | 50.2 % | 1801 | 834/864 | 799% | 1328 MB |
| viofo-3x-proxy | 1 | ja | nein | 0.0, 0.0, 0.0 % | 0.0 % | 1000 | 442/514 | 506% | 1008 MB |
| viofo-3x-proxy | 2 | ja | nein | 0.0, 0.0, 0.0 % | 0.0 % | 1087 | 478/513 | 508% | 1008 MB |
| tempo4-3x | 1 | nein | nein | 0.2, 36.1, 50.0 % | 56.4 % | 1091 | 469/513 | 1075% | 1300 MB |
| tempo4-3x | 2 | nein | nein | 0.1, 16.2, 31.5 % | 64.4 % | 1055 | 868/1239 | 983% | 1373 MB |

Ergebnis: Speicher ≤ 1,7 GB (vorher 7,7–10,7 GB). Die je Lauf **gleichen** Verwurfsraten aller Perspektiven sind
weg – waren ein Nebeneffekt des Fehlers. 1× 4K, 2× 4K (auch mit Proxy) und 3 Perspektiven mit Proxy laufen flüssig;
3 Perspektiven ohne Proxy in 1 von 2 Läufen (Ausreißer mit 50 % Hängern). Sprünge bleiben über 300 ms; bei
3 Perspektiven ohne Proxy ~0,85–1 s, mit Proxy ~0,45–0,5 s. Durchsatz 1× 4K: 1,5–1,6× Echtzeit. `--hw` → software.
Tempo 4× mit 3 Perspektiven: nicht flüssig.

## D-8.3 Bremsen (Schwelle 0,30 g, GPS-Filter)
Ganze Karte neu eingelesen (Auswertung Version 5): erfasst 16 „starkes Bremsen“ ab 0,25 g, keine G-Spitzen, keine
Ausweichbewegung (Viofo liefert nur Tempo und Kurs).

| Schwelle | gemeldet | echt | Fehlalarm |
|---|---|---|---|
| 0,30 g | 5 | 4 | 1 |
| 0,35 g | 3 | 2 | 1 |
| 0,40 g | 2 | 1 | 1 |
| 0,45 g | 0 | 0 | 0 |

Alle 7 früheren GPS-Fehlalarme (0,69–3,69 g) sind weg, die 4 echten bleiben (0,31 / 0,344 / 0,391 / 0,40 g; bei
0,391 ist die Stärke durch einen Aussetzer überhöht). **Ein Fehlalarm bleibt** (0,448 g): Tempo fällt bei
niedriger Geschwindigkeit für **zwei** Punkte auf 0 (16 → 0 → 0 → 9 km/h). Der Filter fängt offenbar nur einen
einzelnen Ausreißer.
Nebenbei: Erstes Einlesen des Kartenordners (1283 Videos) dauerte jetzt ~170 s, vorher 10,5 s (Auswertung
Version 4 → 5; vermutlich Ortsnamen/GPS-Filter). Zweites Öffnen weiter schnell.

## D-8.4 Import – behoben
- Karte direkt unter `/mnt` wird **ohne `DP_KARTEN`** erkannt („Karte: mnt (41 gesichert)“).
- Frische Bibliothek: 41 Dateien (7,83 GB), 408 Begleitdateien; Meldung „6 Aufnahmen ohne GPS – werden nicht mehr
  angeboten“. Zweites Prüfen: 0 zu kopieren, 41 schon da, **keine** erneute Ankündigung der 6. Bereits beim zweiten
  Öffnen des Dialogs wird nur noch „Telemetrie von 408“ angekündigt.
- Aufnahmen mit Schreibschutz-Attribut stehen in der Bibliothek als **gesichert**.
- Import auf Festplatte: ~784 s (≈ 10 MB/s, inkl. Prüfung).
- Fehlermeldungen beim Schreiben werden je Datei sauber angezeigt (getestet unfreiwillig: `/tmp` ist ein tmpfs mit
  Nutzerquote, „Disk quota exceeded (os error 122)“ nach 18 Dateien). Das Ziel lag danach auf der Festplatte.

## D-8.5 Tempolimits
- Fortschritt erscheint von Anfang an („0/26 Zellen“) und zählt hoch – behoben.
- Fahrt C (78 min, 26 Zellen): **26/26 geladen, 0 fehlen** trotz weiter überlasteter Overpass-API; Abruf 681 s.
  Mit Limit 80 % der Punkte, 33 Limitwechsel (davon 6 Flattern ≤ 5 s), > 30 km/h über Limit 0,8 % der Punkte,
  11 Überschreitungen (Toleranz 5 km/h, ≥ 3 s).
  Tempo je Limitklasse (median / p90 km/h): 30 → 25/79 (!), 50 → 34/52, 70 → 62/71, 80 → 82/101, 100 → 74/93,
  120 → 104/129, unbegrenzt → 122/131 (33,5 % der Punkte, Autobahn), ohne Limit 20,2 %.
  Auffällig: auf „30“ zugeordnete Punkte mit p90 79 km/h → einzelne Fehlzuordnungen (vermutlich Parallel- oder
  Anliegerstraßen neben schnellen Straßen).
- Fahrt D (179 min): **71/71 Zellen, 0 fehlen**; Abruf 2587 s (~43 min, Overpass sehr langsam).
  Mit Limit 67 %, 124 Limitwechsel (davon 29 Flattern), > 30 km/h über Limit 1,1 %, 21 Überschreitungen.
  Tempo je Limitklasse (median / p90): 50 → 7/47 (viel Stau/Stand), 80 → 69/81, 100 → 99/117, 120 → 96/121,
  unbegrenzt → 117/131 (31 %), ohne Limit 32,6 % (median 102 → vermutlich Autobahnabschnitte ohne `maxspeed`).
  Einzelne Fehlzuordnungen: 10 km/h-Punkte mit 112 km/h, 70 → median 120, 30/60 mit p90 120+ → Zuordnung zu
  Nebenstraßen neben der Autobahn (Rastplatz, Parallelweg).
- Ausgewertet mit einem kleinen Prüfprogramm, das `dp_tempolimit::Abruf` und `zuordnen` des aktuellen Stands nutzt
  (Player selbst zeigte bei den Testfahrten Abdeckung 90–100 %, Schild in der Einblendung).

## D-8.6 Zuschnitte
- Zuschnitte erscheinen als eigene Einträge „Zuschnitt“ mit Ortsnamen, nicht in der Originalfahrt; Wiedergabe mit
  allen Perspektiven, Karte aus der Begleitdatei, Tempolimit-Schild – ok.
- „nur Zuschnitte“ filtert („3 von 25“), „Filter zurücksetzen“ ok. „Original zeigen“ springt in die richtige Fahrt an
  die richtige Stelle (0:10, Einblendung passt).
- **Fehler: Mehrere Zuschnitte aus derselben Fahrt werden zu einem Eintrag zusammengefasst.** Aus einer Fahrt gibt es
  Zuschnitte 19:15:50 (15 s), 19:16:10 (10 s), 19:16:25 (10 s), 19:16:29 (21 s, dazu `_2`). Die Liste zeigt nur
  einen Eintrag „19:15:50 · 1:00 · Zuschnitt“ – die Zuschnitte werden wie Clips zu einer Fahrt verbunden (Pause < 5 min),
  die `_2`-Kopie überlappt. Ein neu angelegter Zuschnitt erscheint deshalb weder nach dem Schließen des Dialogs
  noch nach einem Neustart als eigener Eintrag.
- Schreibfehler einer Perspektive (Quota, s. o.) wird im Dialog rot gemeldet; die übrigen Perspektiven werden
  trotzdem geschrieben – ein halber Zuschnitt (Front + Heck ohne Innen) bleibt liegen.

## D-8.7 Offline-Karte – behoben
- Mausrad bis zur höchsten Stufe: Linien bleiben scharf (kein Hochskalieren mehr). Ortsnamen an der getesteten
  Stelle keine in der Nähe – nicht abschließend beurteilt.
- Fahrtenliste: „Start – Ziel“ mit Gedankenstrich, kein Kästchen mehr.
- Einstellungsfenster passt in 900 px Höhe, Titelleiste und Schließen-Knopf sichtbar, Inhalt scrollt.
- Fahrten ohne Video heißen jetzt „nur GPS“.

## D-7 Erscheinungsbild
- KDE Plasma 6, Wayland; Systemschema per `plasma-apply-colorscheme` BreezeLight → BreezeDark → BreezeLight, Portal
  `org.freedesktop.appearance color-scheme` meldete vorher 2 (hell). Player nativ unter Wayland, `--demo` ohne
  `--thema`, Einstellung „wie das System“.
- **Fehler: Der Player folgt dem System nicht.** Er startet bei hellem System **dunkel** und bleibt beim Umschalten
  dunkel (nur die KDE-Titelleiste wechselt). Ein Neustart im hellen System startet ebenfalls dunkel. X11-Sitzung
  nicht verfügbar.
- `--thema hell`: gut lesbar – Zeitleiste, Karte (Demo ohne Kacheln), Ereignisliste (rot/orange), Telemetrie.
  Schwacher Kontrast: Statusleiste „Automatiken“ und Hinweistexte („1 Fahrt“, „Keine Lesezeichen …“) hellgrau auf
  Weiß. Mit `--thema hell` zeigt die Einstellung „Erscheinungsbild“ trotzdem „wie das System“ als gewählt.
- Demo-Bildschirmfotos: `2026-12-02-ubuntu/demo-thema-hell.png`, `demo-thema-dunkel.png`.
