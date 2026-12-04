//! DashcamPlayer als Bibliothek: Oberfläche und Start – genutzt vom Desktop-Programm (`main.rs`) und von der
//! Android-Hülle (`dashcam-player-android`).

mod ansicht;
mod app;
mod benannte_orte;
mod diagramme;
mod dialog;
mod eingriffe;
mod einsenden;
mod einstellungen;
mod farben;
mod gps_korrektur;
mod import;
mod karte;
mod lesezeichen;
mod limits;
mod markierungen;
mod notizen;
mod ocr;
#[cfg(feature = "ocrs")]
mod ocrs_leser;
mod offline;
mod ortsnamen;
mod pfade;
mod profile;
mod proxies;
mod tesseract;
mod texte;
mod tonsignale;
mod videoexport;
mod vorschlaege;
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
    /// Tempolimits aus einer gespeicherten Overpass-Antwort statt aus dem Netz (Tests, Desktop-Agent).
    pub tempolimits: Option<PathBuf>,
    /// Online-Karte für diesen Lauf einschalten (Zustimmung per Kommandozeile).
    pub online_karte: bool,
    /// Diese Offline-Karte (PMTiles) statt der im Zwischenspeicher verwenden.
    pub offline_karte: Option<PathBuf>,
    /// Test: eine Sekunde nach dem Start die Maus von (x, y) um (dx, dy) ziehen – prüft Ziehen und Einrasten ohne
    /// echten Bildschirm.
    pub ziehen: Option<[f32; 4]>,
    /// Anfangsgröße des Fensters (Punkte), z. B. 400×800 für die schmale Ansicht.
    pub fenstergroesse: Option<(f32, f32)>,
    /// Bereich der schmalen Ansicht beim Start: `fahrten`, `video` oder `karte`.
    pub bereich: Option<String>,
    /// Diagramme unter der Zeitleiste für diesen Lauf, z. B. `tempo,g,gaspedal,lenkung`.
    pub diagramme: Option<String>,
    /// Erscheinungsbild für diesen Lauf: `system`, `hell` oder `dunkel` (sonst aus den Einstellungen).
    pub thema: Option<String>,
}

/// Startet die Oberfläche (blockiert bis zum Schließen).
pub fn starten(start: Start, optionen: eframe::NativeOptions) -> eframe::Result {
    eframe::run_native("DashcamPlayer", optionen, Box::new(move |cc| Ok(Box::new(app::App::neu(cc, start)))))
}
