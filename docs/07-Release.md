# Release und portable Ausgaben

Lastenheft L-0.1a. Gebaut von `.github/workflows/release.yml`.

| Datei | Inhalt | Läuft auf |
|---|---|---|
| `DashcamPlayer-<v>-x86_64.AppImage` | eine Datei; FFmpeg und weitere Bibliotheken eingebunden (linuxdeploy) | Linux x86_64 mit glibc ≥ 2.39 (gebaut auf Ubuntu 24.04) |
| `DashcamPlayer-<v>-windows-x64-portable.zip` | `DashcamPlayer.exe` (C-Laufzeit statisch), FFmpeg-DLLs (BtbN, LGPL, höchste Version bis 8.x), `portable.txt`, Lizenzen | Windows 10/11 x64 |
| `DashcamPlayer-<v>-windows-x64.exe` | eine Datei; FFmpeg und C-Laufzeit statisch (vcpkg `x64-windows-static`, `+crt-static`, Feature `ffmpeg-statisch`) | Windows 10/11 x64 |

Die Einzel-EXE dauert im Bau sehr lange und wird vorerst nur auf Wunsch gebaut: im Workflow „Release“ über
„Run workflow“ mit dem Haken `einzel_exe`. Ohne sie enthält der Release-Entwurf AppImage und ZIP.

## Ablauf

1. Version in `Cargo.toml` (`[workspace.package] version`) setzen, committen.
2. Tag setzen und pushen: `git tag v0.2.0 && git push origin v0.2.0`. **Oder im Webinterface:** Releases → „Draft a
   new release“ → bei „Choose a tag“ `v0.2.0` eintippen und „Create new tag … on publish“ wählen, „Target“ auf den
   Zweig stellen, „Publish release“. Der neue Tag startet den Workflow; er hängt AppImage und ZIP nach etwa
   20–30 Minuten an den schon veröffentlichten Release an.
3. Der Workflow baut AppImage und ZIP (die Einzel-EXE nur auf Wunsch, s. o.), startet das AppImage einmal unter Xvfb (Demo, Bildschirmfoto), prüft, dass
   die Einzel-EXE keine FFmpeg-DLL und keine der EXEs die VC-Laufzeit (`VCRUNTIME140.dll`) braucht, und legt einen **Release-Entwurf** an. Veröffentlichen von Hand.

Änderungen an `packaging/`, `assets/` oder dem Workflow auf einem Arbeitszweig bauen die Dateien ebenfalls – nur als
Artefakte, ohne Release (zum Prüfen).

## Portabler Betrieb

`crates/dashcam-player/src/pfade.rs`: Liegt `portable.txt` neben dem Programm (beim AppImage neben der
AppImage-Datei), landen Einstellungen, Zwischenspeicher und Daten in `DashcamPlayer-Daten/` daneben. Die ZIP-Ausgabe
bringt die Datei mit; bei der Einzel-EXE und dem AppImage legt man sie bei Bedarf selbst an. Videos und
Speicherkarten werden wie immer nie verändert.

## Lizenzen

DashcamPlayer: AGPL-3.0-or-later. FFmpeg: LGPL-2.1-or-later (die Windows-Ausgaben nutzen LGPL-Builds; das AppImage
die Bibliotheken von Ubuntu). AGPL und LGPL vertragen sich; die Lizenztexte liegen der ZIP-Ausgabe bei, Quelltexte
unter github.com/DasPoseidon/DashcamPlayer bzw. ffmpeg.org.

## Bekannte Grenzen

- AppImage: Grafiktreiber (OpenGL), Wayland/X11-Bibliotheken kommen vom System (wie üblich nicht eingebunden).
- Windows ohne OpenGL-2-Treiber (z. B. manche VMs) startet die Oberfläche nicht.
- macOS und Android: noch keine Release-Ausgabe (Android-APK nur als CI-Artefakt).
