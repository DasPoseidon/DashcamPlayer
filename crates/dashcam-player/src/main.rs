//! DashcamPlayer – Videoplayer für Dashcam-Material.
//!
//! Aufruf:
//! ```text
//! dashcam-player [ORDNER] [--demo] [--sprache de|en] [--bildschirmfoto DATEI.png] [--nach-sekunden S] [--abspielen]
//!                [--layout front|raster|bib] [--zeit S] [--marken IN,OUT] [--ohne-einstellungen]
//!                [--fenster einstellungen|zuschnitt|import|hier|ereignisse|vergleich] [--online-karte]
//! ```
//! `--bildschirmfoto` speichert nach `--nach-sekunden` (Standard 3) ein Bild des Fensters und beendet das Programm –
//! für automatische Tests auf einem Desktop.

mod ansicht;
mod app;
mod einstellungen;
mod import;
mod karte;
mod lesezeichen;
mod texte;
mod wiedergabe;
mod zeitleiste;
mod zuschnitt;

use std::path::PathBuf;

/// Startargumente.
#[derive(Debug, Clone, Default)]
pub struct Start {
    pub ordner: Option<PathBuf>,
    pub demo: bool,
    pub sprache: Option<String>,
    pub bildschirmfoto: Option<PathBuf>,
    pub nach_sekunden: f64,
    pub abspielen: bool,
    /// `front`, `raster` oder `bib` (Bild im Bild).
    pub layout: Option<String>,
    /// Startposition in Sekunden ab Fahrtbeginn.
    pub zeit: Option<f64>,
    /// Einstellungen weder lesen noch schreiben (reproduzierbare Tests).
    pub ohne_einstellungen: bool,
    /// In- und Out-Punkt vorbelegen (s ab Fahrtbeginn), z. B. für Bildschirmfotos.
    pub marken: Option<(f64, f64)>,
    /// Fenster beim Start öffnen: `einstellungen`, `zuschnitt` (braucht `--marken`) `import` (ORDNER als Karte) oder `hier` („Was war hier?“ am 20. GPS-Punkt).
    pub fenster: Option<String>,
    /// Online-Karte für diesen Lauf einschalten (Zustimmung per Kommandozeile).
    pub online_karte: bool,
}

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
                s.layout = Some(
                    a.next()
                        .filter(|l| ["front", "raster", "bib"].contains(&l.as_str()))
                        .ok_or("--layout braucht front, raster oder bib")?,
                )
            }
            "--fenster" => {
                s.fenster = Some(
                    a.next()
                        .filter(|f| {
                            ["einstellungen", "zuschnitt", "import", "hier", "ereignisse", "vergleich"]
                                .contains(&f.as_str())
                        })
                        .ok_or("--fenster braucht einstellungen, zuschnitt, import, hier, ereignisse oder vergleich")?,
                )
            }
            "--online-karte" => s.online_karte = true,
            "--ohne-einstellungen" => s.ohne_einstellungen = true,
            "--marken" => {
                let v = a.next().ok_or("--marken braucht IN,OUT")?;
                let (i, o) = v.split_once(',').ok_or("--marken braucht IN,OUT")?;
                s.marken = Some((
                    i.parse().map_err(|_| "--marken: Zahl erwartet")?,
                    o.parse().map_err(|_| "--marken: Zahl erwartet")?,
                ));
            }
            "--zeit" => s.zeit = Some(a.next().and_then(|v| v.parse().ok()).ok_or("--zeit braucht eine Zahl")?),
            "-h" | "--hilfe" | "--help" => {
                println!(
                    "dashcam-player [ORDNER] [--demo] [--sprache de|en] [--abspielen] [--layout front|raster|bib] [--zeit S] [--marken IN,OUT]\n               [--ohne-einstellungen] [--fenster einstellungen|zuschnitt|import|hier|ereignisse|vergleich] [--online-karte]\n               [--bildschirmfoto DATEI.png] [--nach-sekunden S]"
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
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native("DashcamPlayer", optionen, Box::new(move |cc| Ok(Box::new(app::App::neu(cc, start)))))
}
