//! Einstellungen – eine JSON-Datei im Konfigurationsordner (`~/.config/dashcam-player/einstellungen.json`).
//! Jede Automatik hat einen eigenen Schalter (Lastenheft L-17). Unbekannte oder fehlende Felder bekommen den
//! Standardwert, damit ältere Dateien lesbar bleiben.

use crate::ansicht::Ausrichtung;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Einstellungen {
    /// `de`, `en` oder leer (Systemsprache).
    pub sprache: Option<String>,
    pub letzter_ordner: Option<PathBuf>,
    /// Ordner der Bibliothek (L-1.1); zusammen eingelesen und auf Wunsch beobachtet.
    pub bibliotheksordner: Vec<PathBuf>,
    /// Telemetrie als Begleitdatei (`.gps.json`) neben die Clips in den Bibliotheksordnern schreiben (L-1.6) –
    /// nur nach ausdrücklichem Einschalten.
    pub begleitdateien_bibliothek: bool,
    pub zuschnitt_ziel: Option<PathBuf>,
    /// Zuschnitte aus dem Zielordner als eigene Einträge in der Fahrtenliste zeigen (L-13).
    pub zuschnitte_zeigen: bool,
    pub zuschnitt_begleitdatei: bool,
    /// Vorlage für die Dateinamen von Zuschnitten (L-13.4), z. B. `{datum}_{ort}_{perspektive}`.
    pub zuschnitt_vorlage: String,
    /// Steht im Dateinamen statt eines unbekannten Orts (`{ort}`); leer: der Platzhalter fällt weg.
    pub ort_unbekannt: String,
    /// Ziel des Imports von der Speicherkarte.
    pub bibliothek_ordner: Option<PathBuf>,
    /// Beim Import nur gesicherte Aufnahmen kopieren (L-2.2).
    pub import_nur_gesicherte: bool,
    /// Von ungesicherten Aufnahmen die Telemetrie übernehmen (L-2.3).
    pub import_telemetrie: bool,
    /// Ordnerstruktur beim Import (L-2.8): `tag`, `monat` oder `karte`.
    pub import_struktur: String,
    /// Ausdrücklich erlaubt: Begleitdateien (`.gps.json`) neben die Videos auf der Karte schreiben.
    pub karte_begleitdateien_erlaubt: bool,
    /// Kartenkacheln aus dem Internet laden – nur nach Zustimmung (L-0.4).
    pub online_karte: bool,
    /// Geladene Offline-Karte verwenden (statt der Online-Karte).
    pub offline_karte: bool,
    /// Breite des Streifens um die Fahrten beim Laden der Offline-Karte (m).
    pub offline_radius_m: f64,
    /// Tempolimits aus OpenStreetMap abrufen – nur nach Zustimmung (L-11.3).
    pub tempolimits: bool,
    /// Toleranz für Überschreitungen (km/h).
    pub toleranz_kmh: f64,
    /// Welche Signale Vorschläge liefern (L-12.3).
    pub signale: crate::vorschlaege::Signale,
    /// Videos über die Grafikhardware dekodieren (Rückfall auf Software).
    pub hardware_dekodierung: bool,
    /// Auflösung der Wiedergabe (Standard: wie aufgenommen).
    pub aufloesung: crate::wiedergabe::Aufloesung,
    /// Höchstens diese Auflösung, solange Durchfahrten verglichen werden (mehrere Fahrten gleichzeitig dekodiert).
    pub aufloesung_vergleich: crate::wiedergabe::Aufloesung,
    /// Auflösung nach der gezeigten Größe richten, ungezeigte Perspektiven ruhen lassen (L-3.6).
    pub aufloesung_anpassen: bool,
    /// Im Vergleich außer dem Frontbild gezeigte Perspektiven (Namen der Rollen, z. B. „Heck“); leer: nur Front.
    pub vergleich_perspektiven: Vec<String>,
    /// Proxies statt der Originale zeigen: Auto (bei großer Last), immer oder nie (L-3.6).
    pub proxy_modus: crate::proxies::Modus,
    /// Ton der Hauptperspektive abspielen (L-3) und Lautstärke 0–1.
    pub ton: bool,
    pub lautstaerke: f32,
    /// Ton auch bei Zeitlupe und schnellem Vorlauf (gedehnt, gleiche Tonhöhe).
    pub ton_bei_tempo: bool,
    /// Verschobene oder vergrößerte Perspektiven-Fenster am Raster einrasten (L-3.2).
    pub einrasten: bool,
    /// Hell, dunkel oder wie das System (Standard).
    pub erscheinungsbild: crate::farben::Erscheinungsbild,
    /// Tempo in Meilen je Stunde statt km/h (unabhängig von der Sprache, L-6.4).
    pub meilen: bool,
    /// Spiegeln/Drehen je Perspektiven-Rolle (z. B. „Heck“).
    pub ausrichtung: BTreeMap<String, Ausrichtung>,
    /// Layout „Rückspiegel“: oberer Rand des gezeigten Streifens der Heckkamera (Anteil der Bildhöhe, 0 bis 2/3).
    pub rueckspiegel_oben: f32,
    /// Zuletzt gewähltes Layout (Kennung wie beim Standardlayout eines Profils); gilt beim nächsten Start.
    pub letztes_layout: String,
    /// Eigene Namen der Perspektiven (Rolle → Name, L-19.1).
    pub perspektiven: BTreeMap<String, String>,
    /// Profile der Fahrzeuge bzw. Kamerasets (L-19) und das aktive (Name).
    pub profile: Vec<crate::profile::Profil>,
    pub profil: Option<String>,
    /// Zugeschaltete Diagramme unter der Zeitleiste (L-4.4).
    pub diagramme: crate::diagramme::Diagramme,
    /// Eigene Layouts der Perspektiven (L-3.3).
    pub eigene_layouts: Vec<crate::ansicht::EigenesLayout>,
    /// Größte Lücke zwischen Clips, die noch zur selben Fahrt zählt (s).
    pub max_luecke_s: f64,
    /// Ab welcher Stärke G-Spitzen, starkes Bremsen und Ausweichen als Ereignis gelten (L-7).
    pub schwellen: dp_bibliothek::Schwellen,
    pub automatik: Automatik,
    /// Zuletzt gewählte Einstellungen des Videoexports (L-16.3).
    pub videoexport: crate::videoexport::Wahl,
    /// Tesseract für Einblendungen in gewöhnlicher Schrift nutzen, wenn installiert (L-6).
    pub ocr_tesseract: bool,
    /// Pfad zu Tesseract (leer = im Suchpfad suchen).
    pub ocr_tesseract_pfad: String,
    /// ocrs für Einblendungen in gewöhnlicher Schrift nutzen, wenn seine Modelle geladen sind (vor Tesseract).
    pub ocr_ocrs: bool,
    /// Ordner-Ablauf: gesicherte Aufnahmen → Clips → Eingesendet.
    pub ablauf: Ablauf,
    /// Stand des Einrichtungsassistenten: kleiner als `ASSISTENT_STAND` → beim Start durch die neuen Bereiche führen.
    pub assistent_stand: u32,
}

/// Ordner-Ablauf mit frei wählbaren Pfaden: gesicherte Aufnahmen von der Kamera liegen in „Ungesichtet“, daraus
/// geschnittene Clips im Ziel der Zuschnitte („Clips“), eingesendete Clips in „Eingesendet“ (je Kanal ein
/// Unterordner). Dateien in diesen Ordnern bleiben für sich (keine Fahrten über Pausen).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ablauf {
    /// Gesicherte Aufnahmen, die noch gesichtet und geschnitten werden.
    /// (Früher „ungesichert“ genannt – ältere Einstellungsdateien bleiben lesbar.)
    #[serde(alias = "ungesichert")]
    pub ungesichtet: Option<PathBuf>,
    #[serde(alias = "ungesichert_unterordner")]
    pub ungesichtet_unterordner: bool,
    /// Unterordner des Clips-Ordners (Ziel der Zuschnitte) einbeziehen.
    pub clips_unterordner: bool,
    /// Eingesendete Clips, je Kanal ein Unterordner.
    pub eingesendet: Option<PathBuf>,
    pub eingesendet_unterordner: bool,
    /// Ausdrücklich erlaubt: Dateien dieser Ordner verschieben und in den Papierkorb legen – nur auf Klick, mit
    /// Rückfrage.
    pub dateien_bewegen: bool,
}

impl Default for Ablauf {
    fn default() -> Self {
        Self {
            ungesichtet: None,
            ungesichtet_unterordner: false,
            clips_unterordner: false,
            eingesendet: None,
            eingesendet_unterordner: true,
            dateien_bewegen: false,
        }
    }
}

/// Was der Player von sich aus tut – jedes einzeln abschaltbar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Automatik {
    /// Beim Start den zuletzt geöffneten Ordner wieder einlesen.
    pub letzten_ordner_oeffnen: bool,
    /// Ergebnisse des Einlesens zwischenspeichern (sonst jedes Mal neu auswerten).
    pub zwischenspeicher: bool,
    /// Telemetrie (GPS, Tesla-Daten) beim Einlesen auswerten.
    pub telemetrie_lesen: bool,
    /// Nach Auswahl einer Fahrt sofort abspielen.
    pub sofort_abspielen: bool,
    /// Eingesteckte Speicherkarten erkennen und den Import anbieten (L-2.1).
    pub karten_erkennen: bool,
    /// Bibliotheksordner beobachten und neue Dateien einlesen (L-1.1).
    pub ordner_beobachten: bool,
    /// Interessante Stellen vorschlagen (L-12) – Standard aus.
    pub vorschlaege: bool,
    /// Start- und Zielort der Fahrten aus der Offline-Karte bestimmen (ohne Netz).
    pub ortsnamen: bool,
    /// Profil beim Einlesen und beim Import erkennen (Kartenkennung, Kameraart) und wechseln (L-19.2).
    pub profil_erkennen: bool,
    /// Beim Durchsehen einer Speicherkarte Stellen zum Nachsichern vorschlagen (L-2.6).
    pub nachsichern_vorschlagen: bool,
    /// Fahrten ergänzen: beim Durchsehen einer Karte mit Aufnahmen aus Bibliothek und „Ungesichtet“, in der Bibliothek
    /// mit Aufnahmen, die noch auf einer eingesteckten Karte liegen.
    pub fahrten_ergaenzen: bool,
    /// Nach dem Einlesen die Einblendung neuer Aufnahmen ohne Telemetrie per OCR lesen, wenn die Schrift der Kamera
    /// gelernt ist (L-6) – Standard aus, braucht Rechenzeit.
    pub ocr_beim_einlesen: bool,
    /// Für geöffnete Fahrten Proxies im Hintergrund erstellen (L-3.6) – Standard aus, braucht Rechenzeit und Platz.
    pub proxies_erstellen: bool,
}

impl Default for Einstellungen {
    fn default() -> Self {
        Self {
            sprache: None,
            letzter_ordner: None,
            bibliotheksordner: Vec::new(),
            begleitdateien_bibliothek: false,
            zuschnitt_ziel: dirs::video_dir().map(|d| d.join("DashcamPlayer")),
            zuschnitt_begleitdatei: true,
            zuschnitt_vorlage: dp_bibliothek::zuschnitt::VORLAGE.to_owned(),
            ort_unbekannt: dp_bibliothek::zuschnitt::ORT_UNBEKANNT.to_owned(),
            zuschnitte_zeigen: true,
            bibliothek_ordner: dirs::video_dir().map(|d| d.join("Dashcam")),
            import_nur_gesicherte: true,
            import_telemetrie: true,
            import_struktur: "tag".into(),
            karte_begleitdateien_erlaubt: false,
            online_karte: false,
            offline_karte: true,
            offline_radius_m: 2000.0,
            tempolimits: false,
            toleranz_kmh: 5.0,
            signale: crate::vorschlaege::Signale::default(),
            hardware_dekodierung: true,
            aufloesung: crate::wiedergabe::Aufloesung::Original,
            aufloesung_vergleich: crate::wiedergabe::Aufloesung::Hoechstens1280,
            aufloesung_anpassen: true,
            vergleich_perspektiven: Vec::new(),
            proxy_modus: crate::proxies::Modus::Auto,
            ton: true,
            lautstaerke: 0.8,
            ton_bei_tempo: true,
            einrasten: true,
            erscheinungsbild: Default::default(),
            meilen: false,
            ausrichtung: BTreeMap::new(),
            rueckspiegel_oben: crate::ansicht::RUECKSPIEGEL_OBEN,
            letztes_layout: String::new(),
            perspektiven: BTreeMap::new(),
            profile: Vec::new(),
            profil: None,
            diagramme: Default::default(),
            eigene_layouts: Vec::new(),
            max_luecke_s: 300.0,
            schwellen: dp_bibliothek::Schwellen::default(),
            automatik: Automatik::default(),
            videoexport: crate::videoexport::Wahl::default(),
            ocr_tesseract: true,
            ocr_tesseract_pfad: String::new(),
            ocr_ocrs: true,
            ablauf: Ablauf::default(),
            assistent_stand: 0,
        }
    }
}

impl Default for Automatik {
    fn default() -> Self {
        Self {
            letzten_ordner_oeffnen: true,
            zwischenspeicher: true,
            telemetrie_lesen: true,
            sofort_abspielen: false,
            karten_erkennen: true,
            ordner_beobachten: true,
            vorschlaege: false,
            ortsnamen: true,
            profil_erkennen: true,
            nachsichern_vorschlagen: true,
            fahrten_ergaenzen: true,
            ocr_beim_einlesen: false,
            proxies_erstellen: false,
        }
    }
}

impl Einstellungen {
    /// Ordner des Ablaufs, deren Dateien für sich bleiben, und die davon ohne Unterordner (für
    /// [`dp_bibliothek::Optionen`]).
    pub fn ablauf_regeln(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let a = &self.ablauf;
        let ordner = [
            (a.ungesichtet.as_ref(), a.ungesichtet_unterordner),
            (self.zuschnitt_ziel.as_ref(), a.clips_unterordner),
            (a.eingesendet.as_ref(), a.eingesendet_unterordner),
        ];
        let einzeln = ordner.iter().filter_map(|(o, _)| o.cloned()).collect();
        let flach = ordner.iter().filter(|(_, u)| !u).filter_map(|(o, _)| o.cloned()).collect();
        (einzeln, flach)
    }

    pub fn pfad() -> Option<PathBuf> {
        crate::pfade::konfig().map(|d| d.join("einstellungen.json"))
    }

    /// Lesen; bei fehlender oder kaputter Datei die Standardwerte.
    pub fn laden(pfad: Option<&Path>) -> Self {
        pfad.and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Ältere Standardwerte anheben, die der Nutzer nicht geändert hat (einmal je Stand des Assistenten).
    pub fn anheben(&mut self) {
        if self.assistent_stand < 1 && (self.schwellen.bremsen - 0.30).abs() < 1e-9 {
            // Stand 1: starkes Bremsen erst ab 0,35 g (0,30 meldete zu viel)
            self.schwellen.bremsen = 0.35;
        }
    }

    /// Atomar schreiben (erst Hilfsdatei, dann umbenennen).
    pub fn speichern(&self, pfad: &Path) -> std::io::Result<()> {
        if let Some(o) = pfad.parent() {
            std::fs::create_dir_all(o)?;
        }
        let tmp = pfad.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self).expect("serialisierbar"))?;
        std::fs::rename(tmp, pfad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alter_name_des_ordners_ungesichtet() {
        let e: Einstellungen =
            serde_json::from_str(r#"{"ablauf":{"ungesichert":"/a/b","ungesichert_unterordner":true}}"#).unwrap();
        assert_eq!(e.ablauf.ungesichtet.as_deref(), Some(Path::new("/a/b")));
        assert!(e.ablauf.ungesichtet_unterordner);
        assert!(serde_json::to_string(&e).unwrap().contains("\"ungesichtet\""));
    }

    #[test]
    fn alte_bremsschwelle_wird_angehoben() {
        let mut e: Einstellungen = serde_json::from_str(r#"{"schwellen":{"bremsen":0.30}}"#).unwrap();
        e.anheben();
        assert_eq!(e.schwellen.bremsen, 0.35);
        // selbst gewählte Werte bleiben, ebenso alles nach dem Assistenten
        let mut e: Einstellungen = serde_json::from_str(r#"{"schwellen":{"bremsen":0.42}}"#).unwrap();
        e.anheben();
        assert_eq!(e.schwellen.bremsen, 0.42);
        let mut e: Einstellungen =
            serde_json::from_str(r#"{"schwellen":{"bremsen":0.30},"assistent_stand":1}"#).unwrap();
        e.anheben();
        assert_eq!(e.schwellen.bremsen, 0.30);
    }

    #[test]
    fn hin_und_zurueck_und_alte_dateien() {
        let d = std::env::temp_dir().join(format!("dp-einst-{}", std::process::id()));
        let p = d.join("e.json");
        let mut e = Einstellungen::default();
        e.automatik.sofort_abspielen = true;
        e.sprache = Some("en".into());
        e.speichern(&p).unwrap();
        assert_eq!(Einstellungen::laden(Some(&p)), e);
        // ältere Datei mit weniger Feldern
        std::fs::write(&p, r#"{"sprache":"de","automatik":{"zwischenspeicher":false}}"#).unwrap();
        let a = Einstellungen::laden(Some(&p));
        assert_eq!(a.sprache.as_deref(), Some("de"));
        assert!(!a.automatik.zwischenspeicher);
        assert!(a.automatik.telemetrie_lesen);
        // kaputte Datei → Standard
        std::fs::write(&p, "{kaputt").unwrap();
        assert_eq!(Einstellungen::laden(Some(&p)), Einstellungen::default());
        std::fs::remove_dir_all(d).unwrap();
    }
}
