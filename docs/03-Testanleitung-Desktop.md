# Testanleitung Desktop (für einen Claude-Code-Agenten)

Diese Anleitung richtet sich an einen Claude-Code-Agenten, der auf einem **echten Desktop-Rechner** testet –
zuerst **Debian** (Linux), später **Windows**. Die CI prüft Bauen, Tests und Bildschirmfotos unter Xvfb; sie
kann aber **nicht** prüfen, was nur ein echter Rechner zeigt:

- Wiedergabe-Leistung mit echter CPU/GPU und **echten Dashcam-Clips** (Spike S1, Lastenheft N-1/N-3),
- Darstellung unter echtem Wayland/X11, HiDPI, Dateidialog (xdg-portal),
- Einlesen großer echter Ordner (Dauer, Zwischenspeicher, Fahrtenbildung).

Android, iOS und macOS haben keine Testumgebung – dort gilt nur die CI (Android zusätzlich im Emulator der CI).

## Kurzfassung – so gehst du vor

1. **Regeln** in Abschnitt 0 lesen und einhalten.
2. **Vorbereitung** (Abschnitt 1): Pakete installieren. `sudo` braucht womöglich ein Passwort – dann den
   Installationsbefehl dem Nutzer zeigen, ihn ausführen lassen und danach weitermachen. Rust ohne `sudo` über rustup.
3. **Speicherkarte finden**, nicht erfragen: `findmnt -rn -o TARGET,FSTYPE,OPTIONS | grep -E 'vfat|exfat|fuseblk'`
   unter `/media` oder `/run/media`. Sie ist nur lesend eingehängt (`ro`). Keine gefunden → den Nutzer einmal fragen,
   wo die Dashcam-Aufnahmen liegen; ohne Antwort mit `testdaten/` weitermachen und das im Bericht vermerken.
4. **Kern prüfen** (Abschnitt 2), **Player prüfen** (Abschnitt 3: Messungen, Bildschirmfotos, Bedienung,
   Zuschnitt, Import) – jeweils mit der gefundenen Karte als Quelle und Zielen unter `/tmp`.
5. **Bericht** (Abschnitt 4) schreiben, auf den Zweig `test/debian-JJJJ-MM-TT` committen, pushen, dem Nutzer
   in wenigen Sätzen sagen, was ging und was nicht.

Dauer: etwa 1–2 Stunden, je nach Kartengröße. Was sich nicht prüfen lässt (z. B. keine Grafikkarte mit VA-API):
überspringen, im Bericht als „nicht geprüft“ mit Grund aufführen.

---

## 0. Regeln (unbedingt einhalten)

1. **Nie in den eingelesenen Ordner oder auf die Speicherkarte schreiben.** Der Player schreibt nur in
   `~/.cache/dashcam-player/`. Ausgaben der Kommandozeile gehen nach `/tmp/…`; **`dashcam extract --schreiben`
   nicht verwenden** (schreibt neben das Video).
2. **Echte Clips, Bildschirmfotos echter Clips, Koordinaten, Kennzeichen und Pfade mit Benutzernamen gehören
   nicht ins Repository.** Der Bericht enthält nur Messwerte, Kameramodell, Auflösung, Codec, Bildrate und
   Dateianzahl. Bildschirmfotos von Demo und Testdaten (`testdaten/`) dürfen in den Bericht.
3. Ergebnisse auf einen **eigenen Zweig** `test/debian-JJJJ-MM-TT` committen (Ordner `berichte/`) und pushen.
   **Keinen Pull Request** anlegen, außer der Nutzer bittet darum.
4. Fehlschläge ehrlich berichten (Befehl, Ausgabe, Erwartung). Nichts „reparieren“, ohne es im Bericht zu nennen.

## 1. Vorbereitung (Debian 12/13)

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config clang git curl \
  libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev libavdevice-dev libavfilter-dev libasound2-dev \
  libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev libgl1-mesa-dev libegl1 \
  ffmpeg libimage-exiftool-perl xvfb xdotool
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
```

Die FFmpeg-Anbindung (`ffmpeg-next`) ist mit FFmpeg 6.1 erprobt; Debian 12 bringt 5.1, Debian 13 bringt 7.1.
Schlägt das Bauen an der FFmpeg-Anbindung fehl, den Fehler im Bericht festhalten und mit
`--no-default-features` weitermachen (dann nur Testbild-Dekoder).

```bash
git clone https://github.com/DasPoseidon/dashcam-core
git clone https://github.com/DasPoseidon/DashcamPlayer
```

Rechnerdaten für den Bericht sammeln:

```bash
uname -a; lsb_release -ds; lscpu | grep -E 'Model name|^CPU\(s\)'; free -h; ffmpeg -version | head -1
echo "$XDG_SESSION_TYPE"; glxinfo -B 2>/dev/null | grep -E 'renderer|version' || true
```

## 2. Kern (`dashcam-core`)

```bash
cd dashcam-core
cargo test --workspace
cargo build --release -p dc-cli
```

Mit einem **echten Ordner** (Pfad vom Nutzer erfragen, nur lesen):

```bash
./target/release/dashcam ordner /pfad/zum/ordner > /tmp/ordner.json
./target/release/dashcam probe /pfad/zu/einem/clip.mp4
./target/release/dashcam spur /pfad/zu/einem/clip.mp4 > /tmp/spur.json
./target/release/dashcam ereignisse /pfad/zu/einem/clip.mp4
```

Prüfen und berichten: Anzahl Dateien/Aufnahmen/Fahrten, erkannte Rollen (Front/Heck/…), Sicherungsstatus und
Grund, ob eine GPS-Spur gefunden wurde (Punktezahl, Tempo plausibel?), Laufzeit (`time`). Bei Dateien ohne
Ergebnis: Kamera, Dateiname-Muster (anonymisiert, z. B. `JJJJ_MMTT_hhmmss_NNNNF.MP4`).

## 3. Player (`DashcamPlayer`)

```bash
cd DashcamPlayer
cargo test --workspace
cargo build --release
```

### 3.1 Spike S1 – Wiedergabe-Leistung

Für jede Zeile die JSON-Ausgabe speichern (`> /tmp/s1-NAME.json`) und im Bericht `bewertung`, `erstes_bild_ms`,
`verworfen_anteil`, `haenger_anteil`, `sprung_ms` zusammenfassen.

| Name | Befehl |
|---|---|
| Referenz | `./target/release/dp-messung --testbild 4 --sekunden 10` |
| Tesla 6× | `./target/release/dp-messung --sekunden 20 FRONT.mp4 BACK.mp4 LEFT.mp4 RIGHT.mp4 L_PILLAR.mp4 R_PILLAR.mp4` (eine Tesla-Aufnahme) |
| 4K einzeln | `./target/release/dp-messung --sekunden 20 --durchsatz FRONT_4K.MP4` |
| 4K ×2 | `./target/release/dp-messung --sekunden 20 FRONT_4K.MP4 HECK.MP4` |
| 4K ×2 Proxy | wie oben mit `--max-breite 1280` |
| Tempo 4× | `--tempo 4` mit der Tesla-Aufnahme |
| … mit Hardware | jede Zeile zusätzlich mit `--hw` (vorher `sudo apt-get install -y vainfo intel-media-va-driver mesa-va-drivers` bzw. passender Treiber; `vainfo` ins Protokoll) |

In der Ausgabe steht unter `dekodierung`, ob tatsächlich `vaapi`/`cuda` oder doch `software` lief.

Erfolgskriterium (Projektplan, Spike S1): `bewertung.fluessig` und `bewertung.sprung_unter_300ms` sind `true`.
Vergleichswerte aus dem Cloud-Container (nur CPU, 4 Kerne): 1 × 4K HEVC ≈ 0,85 × Echtzeit; 2 × 4K ruckeln; mit
`--max-breite 1280` flüssig; Sprünge 280–600 ms.

### 3.2 Oberfläche – automatisch

```bash
mkdir -p /tmp/fotos
for s in de en; do for l in front raster bib; do
  ./target/release/dashcam-player --demo --abspielen --ohne-einstellungen --sprache $s --layout $l --zeit 55 \
    --bildschirmfoto /tmp/fotos/demo_${s}_${l}.png
done; done
./target/release/dashcam-player --demo --ohne-einstellungen --fenster einstellungen --bildschirmfoto /tmp/fotos/einstellungen.png
./target/release/dashcam-player /pfad/zum/ordner --abspielen --nach-sekunden 15 --bildschirmfoto /tmp/fotos/echt.png
```

Die Bilder ansehen (Read-Werkzeug) und prüfen: Texte vollständig und in der richtigen Sprache, nichts
abgeschnitten, Perspektiven zeigen Bilder (kein „…“, keine Fehlermeldung), HUD auf der Front, Karte mit Strecke,
Zeitleiste mit Markierungen. Das Foto des echten Ordners **nicht** committen – nur beschreiben.

### 3.3 Oberfläche – Bedienung

Den Player normal starten (`./target/release/dashcam-player --demo`) und – wenn möglich mit `xdotool` bzw. auf
Wayland mit dem Nutzer zusammen – prüfen:

- [ ] Perspektiven haben das Format ihres Videos (16:9, Tesla 4:3) ohne schwarze Balken; Programmfenster
      vergrößern ordnet neu an; Rechtsklick ins Bild: Spiegeln, Drehen (bleibt je Rolle gemerkt), Standbild,
      ganze Ansicht als Bild
- [ ] Tempolimits mit Testdaten: `--demo --tempolimits testdaten/tempolimits_demo.json` → Schild 50 bzw. 100 in der
      Einblendung, Zeile „Erlaubt“, rote Balken in der Zeitleiste bei Überschreitung
- [ ] Export GPX/KML/CSV (ganze Fahrt bzw. In/Out) lässt sich in einem Kartenprogramm öffnen
- [ ] J/K/L: K Pause, L abspielen bzw. schneller, J langsamer bzw. 5 s zurück
- [ ] Leertaste startet/stoppt, `,`/`.` ein Bild zurück/vor, Pfeiltasten springen 2 s, `B` setzt ein Lesezeichen
      (bleibt nach Neustart, erscheint in Zeitleiste und Liste; Klick springt)
- [ ] Klick in Zeitleiste und Karte springt; Klick auf ein Ereignis springt kurz davor
- [ ] Perspektiven-Fenster lassen sich verschieben und in der Größe ändern; Layout-Wechsel ordnet neu an
- [ ] Sprachwechsel oben rechts wirkt sofort
- [ ] „Ordner öffnen …“ öffnet den Systemdialog; Einlesen zeigt Fortschritt; zweites Öffnen desselben Ordners
      ist deutlich schneller (Zwischenspeicher)
- [ ] Tempo 0,25× bis 16× läuft ohne Absturz; Ende der Fahrt hält an
- [ ] Fenster auf 900 × 600 verkleinern: nichts überlappt unbedienbar
- [ ] CPU-Last während der Wiedergabe (`top`), Speicher nach 5 min Wiedergabe
- [ ] Filter „Tag“ und „Alle / nur Zuschnitte / nur ungeschnittene“ in der Bibliothek
- [ ] Ordner der Bibliothek (Einstellungen → Bibliothek & Ablage): „Ungesichtet“ und „Clips“ wählen → „Bibliothek“
      zeigt beide (Clips als Zuschnitte); neue Datei nach „Ungesichtet“ kopieren → nach spätestens ~30 s erscheint sie, laufende Fahrt und Stelle bleiben; Beobachten aus →
      nichts passiert
- [ ] Karte: ohne Zustimmung keine Netzzugriffe (z. B. `ss -tp` bzw. Firewall-Log); nach „Online-Karte
      einschalten“ Kacheln sichtbar, Ziehen, Mausrad, „Folgen“, Klick auf die Strecke springt; Neustart lädt
      Kacheln aus `~/.cache/dashcam-player/kacheln`
- [ ] „Was war hier?“: Rechtsklick auf die Karte, Radius wählen; Liste nennt alle Durchfahrten (auch anderer
      Fahrten desselben Ordners) mit Richtung; Klick springt in die richtige Fahrt an die Stelle
- [ ] Vergleich: zwei Durchfahrten derselben Strecke anhaken → „Vergleichen“; beide Videos zeigen dieselbe Stelle,
      Zeitdifferenz plausibel; Spulen in der Hauptfahrt nimmt die zweite mit
- [ ] Hardware-Dekodierung an/aus (Einstellungen) → Bild gleich, CPU-Last (`top`) deutlich niedriger mit Hardware
- [ ] Einstellungen: jeder Schalter wirkt (z. B. „zuletzt geöffneten Ordner einlesen“ aus → Neustart startet leer)

### 3.4 Zuschnitt (mit echten Clips, Ziel nach `/tmp`!)

Im Player In-/Out-Punkt setzen (Tasten `I`/`O`), „Zuschnitt …“, Zielordner **unter `/tmp`** wählen, schneiden:

- [ ] über eine Dateigrenze und über alle Perspektiven einer Aufnahme
- [ ] Ergebnis spielt in einem anderen Player (`ffplay`, `mpv`) ab, Ton passt, Beginn am Schlüsselbild vor In
- [ ] `.gps.json` daneben, Punkte passen zur Länge
- [ ] zweiter Zuschnitt gleichen Namens → `_2` statt Überschreiben
- [ ] Vergleich mit der Kommandozeile für einen echten Clip (Zeiten aus dem Fenster):
      `ffmpeg -ss SS -i CLIP -t T -c copy -avoid_negative_ts make_zero /tmp/ref.mp4`, dann
      `ffmpeg -i X -map 0 -c copy -f framecrc - | grep -v '^#software'` für beide Dateien vergleichen

### 3.5 Import von der Speicherkarte

Echte Karte im Kartenleser (oder Kamera per USB als Massenspeicher). Die Karte ist **nur lesend** eingehängt
(so stellt der Nutzer sie bereit) – **nicht** schreibbar neu einhängen, auch nicht für einen Test. Prüfen:

```bash
findmnt -no OPTIONS --target /media/$USER/KARTE   # muss „ro“ enthalten
```

Wird die Karte über `DP_KARTEN` statt über die automatische Erkennung gefunden, im Bericht vermerken.
**Bibliothek-Ziel unter `/tmp`** wählen. Vorher und nachher den Kartenzustand festhalten und vergleichen – es darf
sich **nichts** ändern:

```bash
find /media/$USER/KARTE -type f -printf '%P %s %T@\n' | sort > /tmp/karte-vorher.txt
# … Import im Player …
find /media/$USER/KARTE -type f -printf '%P %s %T@\n' | sort > /tmp/karte-nachher.txt
diff /tmp/karte-vorher.txt /tmp/karte-nachher.txt && echo unverändert
```

- [ ] Karte wird nach dem Einstecken in der Kopfzeile angezeigt (Einstellung „Speicherkarten erkennen“ aus → nicht)
- [ ] „Prüfen, was zu kopieren ist“: Anzahl gesicherter Videos plausibel (RO/Event/Parken bzw. `SavedClips`/`SentryClips`)
- [ ] Import mit Fortschritt; Abbrechen mittendrin → keine `*.teil`-Dateien übrig; erneut prüfen → setzt fort
- [ ] zweiter Import → alles „schon in der Bibliothek“
- [ ] von ungesicherten Aufnahmen liegen nur `.gps.json` in der Bibliothek (wenige KB); in der Zeitleiste
      erscheinen sie gestreift („nur GPS“), die Karte zeigt die ganze Fahrt
- [ ] „Karte durchsehen“ spielt ungesicherte Aufnahmen direkt von der Karte
- [ ] Nachsichern: Karte durchsehen → In/Out → Zuschnitt mit Ziel in der Bibliothek
- [ ] Dauer und Datenrate des Imports (MB/s) für den Bericht

## 4. Bericht

Datei `berichte/JJJJ-MM-TT-debian.md` im DashcamPlayer-Repo, Zweig `test/debian-JJJJ-MM-TT`:

```markdown
# Desktop-Test Debian – JJJJ-MM-TT
## Rechner
(OS, Kernel, CPU, RAM, GPU/Treiber, Sitzung Wayland/X11, FFmpeg-Version, Commit-Stände beider Repos)
## Ergebnisse
| Schritt | Ergebnis | Bemerkung |
## Spike S1
| Name | flüssig | Sprung < 300 ms | verworfen | Hänger | erstes Bild | Sprung median/max |
## Oberfläche
(Checkliste mit [x]/[ ], Auffälligkeiten)
## Fehler
(Befehl, gekürzte Ausgabe, Erwartung)
```

Demo-Bildschirmfotos dürfen nach `berichte/JJJJ-MM-TT-debian/` mitkommen.

---

## Windows

Gleiche Regeln (Abschnitt 0), anderer Ablauf. Schwerpunkt: die **portablen Ausgaben** (L-0.1a) und die
**Hardware-Dekodierung (D3D11VA)** auf echter Grafik. Befehle für PowerShell.

### W.1 Vorbereitung

- Git, Rust (`rustup-init.exe`, MSVC-Toolchain; Visual Studio Build Tools mit „Desktopentwicklung mit C++“),
  LLVM/Clang (`winget install LLVM.LLVM`), optional GitHub CLI (`winget install GitHub.cli`, `gh auth login`).
- Repository klonen, Zweig `claude/sharp-cannon-pkzaun`, immer erst `git pull`.
- Speicherkarte (falls eingesteckt): Laufwerksbuchstabe mit `Get-Volume | Where-Object DriveType -eq Removable`.
  **Nur lesen** – kein Import mit Ziel auf der Karte, keine Dateien dort anlegen.

### W.2 Portable Ausgaben testen (D-9)

Die Dateien kommen aus dem letzten Lauf des Workflows „Release“ (Actions → Release → Artefakte), mit GitHub CLI:

```powershell
$id = gh run list -R DasPoseidon/DashcamPlayer --workflow release.yml --branch claude/sharp-cannon-pkzaun --status success --limit 1 --json databaseId --jq '.[0].databaseId'
gh run download $id -R DasPoseidon/DashcamPlayer -n windows-zip -n windows-exe -D $env:TEMP\dp-release
```

Ohne GitHub CLI: im Browser herunterladen lassen (den Nutzer fragen) oder selbst bauen (W.4).

1. **ZIP** nach `%TEMP%\dp-zip` entpacken, `DashcamPlayer.exe --demo` starten: Fenster ohne Konsole? Symbol in
   Taskleiste/Titel? Demo spielt? Danach muss `DashcamPlayer-Daten\` neben der EXE entstehen (portabel, weil
   `portable.txt` daneben liegt) – und **kein** `%APPDATA%\dashcam-player`.
2. **Einzel-EXE** nach `%TEMP%\dp-exe` kopieren und starten: dasselbe, aber ohne `portable.txt` → Einstellungen
   unter `%APPDATA%\dashcam-player`. Danach `portable.txt` neben die EXE legen → `DashcamPlayer-Daten\` entsteht.
3. Mit beiden: echte Fahrt öffnen (Ordner der Karte, nur lesend), abspielen, Zuschnitt nach `%TEMP%\dp-zuschnitt`,
   Hardware-Dekodierung an/aus (Einstellungen → Wiedergabe). Notieren: startet / Fehlermeldung, Startzeit,
   flüssig ja/nein, Speicher im Task-Manager nach 5 min Wiedergabe.
4. Bildschirmfoto für den Bericht nur mit der Demo:
   `.\DashcamPlayer.exe --demo --abspielen --ohne-einstellungen --zeit 30 --bildschirmfoto $env:TEMP\demo.png`
   (läuft direkt auf dem Desktop, kein Xvfb).

### W.3 Leistung mit D3D11VA (D-1, Windows-Teil)

`dp-messung` aus dem Quelltext bauen (W.4), FFmpeg-DLLs neben `target\release\dp-messung.exe` legen, dann die
Zeilen aus §3.1 jeweils ohne und mit `--hw` messen. Erwartung: `dekodierung` = `d3d11va` mit `--hw`. Zusätzlich
GPU-Modell und Treiberversion (`Get-CimInstance Win32_VideoController`) notieren.

### W.4 Aus dem Quelltext bauen

Wie die CI (`.github/workflows/release.yml`, Job „Windows portabel“): FFmpeg „shared“ LGPL von BtbN (höchste
Version bis 8.x, `ffmpeg-n8.*-latest-win64-lgpl-shared-*.zip`) entpacken, dann

```powershell
$env:FFMPEG_DIR = "C:\pfad\zu\ffmpeg-n8.1-latest-win64-lgpl-shared-8.1"
$env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
cargo test --workspace
cargo build --release
Copy-Item "$env:FFMPEG_DIR\bin\*.dll" target\release\
```

Gelingt das Bauen nicht: Fehler genau berichten und mit den fertigen Ausgaben (W.2) weitermachen.

### W.5 Bericht

`berichte/JJJJ-MM-TT-windows.md` mit Windows-Version, CPU, GPU/Treiber, Ergebnissen je Schritt (Tabelle wie §4),
auf den Zweig `test/windows-JJJJ-MM-TT` committen und pushen; keinen Pull Request. Danach die Windows-Aufgaben
aus dem Backlog.
