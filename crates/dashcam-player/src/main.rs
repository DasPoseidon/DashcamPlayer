//! DashcamPlayer – Videoplayer für Dashcam-Material.
//!
//! Aufruf:
//! ```text
//! dashcam-player [ORDNER] [--demo] [--sprache de|en] [--bildschirmfoto DATEI.png] [--nach-sekunden S] [--fenstergroesse BxH] [--bereich fahrten|video|karte] [--thema system|hell|dunkel] [--abspielen]
//!                [--layout front|raster|bib|rueckspiegel|NAME] [--zeit S] [--marken IN,OUT] [--zeitleiste VON,BIS] [--ohne-einstellungen]
//!                [--fenster einstellungen|zuschnitt|import|hier|ereignisse|vergleich|aehnliche|vorgemerkt|kalender|ocr|einsenden|gps|profile|videoexport|karte|ablage|assistent|einstellungen:BEREICH] [--online-karte] [--alle-fahrten] [--nur-front] [--offline-karte DATEI.pmtiles] [--tempolimits DATEI.json]
//! ```
//! `--bildschirmfoto` speichert nach `--nach-sekunden` (Standard 3) ein Bild des Fensters und beendet das Programm –
//! für automatische Tests auf einem Desktop.

// Unter Windows ohne Konsolenfenster starten (im Release-Build)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use dashcam_player::{Start, starten};
use std::path::PathBuf;

fn start() -> Result<Start, String> {
    let mut s = Start { nach_sekunden: 3.0, ..Default::default() };
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        match x.as_str() {
            "--demo" => s.demo = true,
            "--abspielen" => s.abspielen = true,
            "--sprache" => s.sprache = Some(a.next().ok_or("--sprache braucht de oder en")?),
            "--bildschirmfoto" => {
                s.bildschirmfoto = Some(PathBuf::from(a.next().ok_or("--bildschirmfoto braucht eine Datei")?))
            }
            "--nach-sekunden" => {
                s.nach_sekunden = a.next().and_then(|v| v.parse().ok()).ok_or("--nach-sekunden braucht eine Zahl")?
            }
            "--layout" => {
                // front, raster, bib, rueckspiegel oder der Name eines eigenen Layouts
                s.layout = Some(a.next().ok_or("--layout braucht front, raster, bib, rueckspiegel oder den Namen eines eigenen Layouts")?)
            }
            "--fenster" => s.fenster = Some(
                a.next()
                    .filter(|f| {
                        // einstellungen:BEREICH öffnet einen Bereich (automatiken, darstellung, wiedergabe, …)
                        f.starts_with("einstellungen:") || ["einstellungen", "assistent", "zuschnitt", "import", "hier", "ereignisse", "vergleich", "aehnliche", "vorgemerkt", "kalender", "ocr", "einsenden", "gps", "profile", "videoexport", "karte", "ablage"]
                            .contains(&f.as_str())
                    })
                    .ok_or(
                        "--fenster braucht einstellungen, zuschnitt, import, hier, ereignisse, vergleich, aehnliche, vorgemerkt, kalender, ocr, einsenden, gps, profile, videoexport, karte, ablage, assistent oder einstellungen:BEREICH",
                    )?,
            ),
            "--eigenes-fenster" => {
                s.eigenes_fenster = Some(a.next().ok_or("--eigenes-fenster braucht eine Perspektive (z. B. Heck) oder vergleich")?)
            }
            "--online-karte" => s.online_karte = true,
            "--alle-fahrten" => s.alle_fahrten = true,
            "--nur-front" => s.nur_front = true,
            "--offline-karte" => {
                s.offline_karte = Some(PathBuf::from(a.next().ok_or("--offline-karte braucht eine PMTiles-Datei")?))
            }
            "--tempolimits" => {
                s.tempolimits = Some(PathBuf::from(a.next().ok_or("--tempolimits braucht eine Overpass-JSON-Datei")?))
            }
            "--ohne-einstellungen" => s.ohne_einstellungen = true,
            "--diagramme" => s.diagramme = Some(a.next().ok_or("--diagramme braucht z. B. tempo,g,gaspedal,lenkung")?),
            "--ziehen" => {
                let v = a.next().ok_or("--ziehen braucht X,Y,DX,DY")?;
                let z: Vec<f32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                s.ziehen = Some(z.try_into().map_err(|_| "--ziehen braucht X,Y,DX,DY")?);
            }
            "--marken" => {
                let v = a.next().ok_or("--marken braucht IN,OUT")?;
                let (i, o) = v.split_once(',').ok_or("--marken braucht IN,OUT")?;
                s.marken = Some((
                    i.parse().map_err(|_| "--marken: Zahl erwartet")?,
                    o.parse().map_err(|_| "--marken: Zahl erwartet")?,
                ));
            }
            "--zeitleiste" => {
                let v = a.next().ok_or("--zeitleiste braucht VON,BIS")?;
                let (i, o) = v.split_once(',').ok_or("--zeitleiste braucht VON,BIS")?;
                s.zeitleiste = Some((
                    i.parse().map_err(|_| "--zeitleiste: Zahl erwartet")?,
                    o.parse().map_err(|_| "--zeitleiste: Zahl erwartet")?,
                ));
            }
            "--thema" => {
                s.thema = Some(
                    a.next()
                        .filter(|t| ["system", "hell", "dunkel"].contains(&t.as_str()))
                        .ok_or("--thema braucht system, hell oder dunkel")?,
                )
            }
            "--bereich" => {
                s.bereich = Some(
                    a.next()
                        .filter(|b| ["fahrten", "video", "karte"].contains(&b.as_str()))
                        .ok_or("--bereich braucht fahrten, video oder karte")?,
                )
            }
            "--fenstergroesse" => {
                let v = a.next().ok_or("--fenstergroesse braucht BREITExHÖHE")?;
                let (b, h) = v.split_once('x').ok_or("--fenstergroesse braucht BREITExHÖHE")?;
                s.fenstergroesse = Some((
                    b.parse().map_err(|_| "--fenstergroesse: Zahl erwartet")?,
                    h.parse().map_err(|_| "--fenstergroesse: Zahl erwartet")?,
                ));
            }
            "--zeit" => s.zeit = Some(a.next().and_then(|v| v.parse().ok()).ok_or("--zeit braucht eine Zahl")?),
            "-h" | "--hilfe" | "--help" => {
                println!(
                    "dashcam-player [ORDNER] [--demo] [--sprache de|en] [--abspielen] [--layout front|raster|bib|rueckspiegel|NAME] [--zeit S] [--marken IN,OUT] [--zeitleiste VON,BIS]\n               [--ohne-einstellungen] [--fenster einstellungen|zuschnitt|import|hier|ereignisse|vergleich|aehnliche|vorgemerkt|kalender|ocr|einsenden|gps|profile|videoexport|karte|ablage|assistent|einstellungen:BEREICH] [--online-karte] [--offline-karte DATEI.pmtiles] [--tempolimits DATEI.json] [--diagramme tempo,g,gaspedal,lenkung]\n               [--bildschirmfoto DATEI.png] [--nach-sekunden S] [--fenstergroesse BxH] [--bereich fahrten|video|karte] [--thema system|hell|dunkel] [--eigenes-fenster PERSPEKTIVE|vergleich]"
                );
                std::process::exit(0);
            }
            o if o.starts_with("--") => return Err(format!("unbekannte Option {o}")),
            _ => s.ordner = Some(PathBuf::from(x)),
        }
    }
    Ok(s)
}

fn main() -> eframe::Result {
    let start = match start() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Fehler: {e}");
            std::process::exit(2);
        }
    };
    let optionen = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("DashcamPlayer")
            .with_inner_size(start.fenstergroesse.map_or([1440.0, 900.0], |(b, h)| [b, h]))
            .with_min_inner_size([320.0, 480.0])
            .with_app_id("dashcam-player")
            .with_icon(symbol()),
        ..Default::default()
    };
    starten(start, optionen)
}

/// Programmsymbol (eigene Zeichnung, `assets/icon-256.png`).
fn symbol() -> egui::IconData {
    let mut leser = png::Decoder::new(std::io::Cursor::new(&include_bytes!("../../../assets/icon-256.png")[..]))
        .read_info()
        .expect("eingebautes Symbol lesbar");
    let mut rgba = vec![0; leser.output_buffer_size().expect("Größe bekannt")];
    let info = leser.next_frame(&mut rgba).expect("eingebautes Symbol lesbar");
    rgba.truncate(info.buffer_size());
    egui::IconData { rgba, width: info.width, height: info.height }
}
