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
    /// Früher: eigene Bibliotheksordner. Die Bibliothek besteht jetzt aus den Ordnern des Ablaufs ([`Ablauf`]);
    /// nur noch gelesen, um ältere Einstellungen zu übernehmen ([`Einstellungen::anheben`]).
    #[serde(skip_serializing)]
    pub bibliotheksordner: Vec<PathBuf>,
    /// Ordner aus früheren Einstellungen, die außerhalb des Ablaufs lagen – werden weiter mit eingelesen, bis der
    /// Nutzer sie entfernt.
    pub weitere_ordner: Vec<PathBuf>,
    /// Telemetrie als Begleitdatei (`.gps.json`) neben die Clips in den Bibliotheksordnern schreiben (L-1.6) –
    /// nur nach ausdrücklichem Einschalten.
    pub begleitdateien_bibliothek: bool,
    pub zuschnitt_ziel: Option<PathBuf>,
    /// Zuschnitte aus dem Zielordner als eigene Einträge in der Fahrtenliste zeigen (L-13).
    pub zuschnitte_zeigen: bool,
    pub zuschnitt_begleitdatei: bool,
    /// GPS als Novatek-Blöcke in die Zuschnitte einbetten (lesbar für dashcam-core und exiftool).
    pub zuschnitt_gps_einbetten: bool,
    /// Vorlage für die Dateinamen von Zuschnitten (L-13.4), z. B. `{datum}_{ort}_{perspektive}`.
    pub zuschnitt_vorlage: String,
    /// Beim letzten Zuschnitt abgewählte Perspektiven (Rollen-Namen) – beim nächsten wieder abgewählt.
    pub zuschnitt_ohne: Vec<String>,
    /// Steht im Dateinamen statt eines unbekannten Orts (`{ort}`); leer: der Platzhalter fällt weg.
    pub ort_unbekannt: String,
    /// Früher: Ziel des Imports (jetzt immer „Ungesichtet“); nur noch gelesen, um es zu übernehmen.
    #[serde(skip_serializing)]
    pub bibliothek_ordner: Option<PathBuf>,
    /// Beim Import nur gesicherte Aufnahmen kopieren (L-2.2).
    pub import_nur_gesicherte: bool,
    /// Von ungesicherten Aufnahmen die Telemetrie übernehmen (L-2.3).
    pub import_telemetrie: bool,
    /// Ordnerstruktur beim Import (L-2.8): `flach`, `tag`, `monat` oder `karte`.
    pub import_struktur: String,
    /// Stand der Vorgabe für `import_struktur`: 0 = noch „tag“ als Vorgabe (vor „flach“). Fehlt er in älteren
    /// Einstellungen, ist er 0 (nicht der Stand eines neuen Programms).
    #[serde(default)]
    pub import_struktur_stand: u32,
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
    /// Eine Fahrt zuerst nur mit der Frontkamera zeigen; die übrigen Perspektiven per Knopf „Nur Front“ dazu.
    pub nur_front: bool,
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
    /// Früher abschaltbar; „Ungesichtet“ wird jetzt immer mit Unterordnern gelesen (Ziel des Imports).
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
            ungesichtet: dirs::video_dir().map(|d| d.join("Dashcam").join("Ungesichtet")),
            ungesichtet_unterordner: true,
            clips_unterordner: false,
            eingesendet: dirs::video_dir().map(|d| d.join("Dashcam").join("Eingesendet")),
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
            weitere_ordner: Vec::new(),
            begleitdateien_bibliothek: false,
            zuschnitt_ziel: dirs::video_dir().map(|d| d.join("Dashcam").join("Clips")),
            zuschnitt_begleitdatei: true,
            zuschnitt_gps_einbetten: true,
            zuschnitt_vorlage: dp_bibliothek::zuschnitt::VORLAGE.to_owned(),
            zuschnitt_ohne: Vec::new(),
            ort_unbekannt: dp_bibliothek::zuschnitt::ORT_UNBEKANNT.to_owned(),
            zuschnitte_zeigen: true,
            bibliothek_ordner: None,
            import_nur_gesicherte: true,
            import_telemetrie: true,
            import_struktur: "flach".into(),
            import_struktur_stand: 1,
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
            nur_front: false,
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
        // „Ungesichtet“ ist das Archiv: dort normale Fahrten, immer mit Unterordnern (der Import legt nach Datum ab)
        let a = &self.ablauf;
        let ordner =
            [(self.zuschnitt_ziel.as_ref(), a.clips_unterordner), (a.eingesendet.as_ref(), a.eingesendet_unterordner)];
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
        if self.import_struktur_stand < 1 {
            // „flach“ ist neue Vorgabe: Videos liegen ohne Unterordner in „Ungesichtet“
            if self.import_struktur == "tag" {
                self.import_struktur = "flach".into();
            }
            self.import_struktur_stand = 1;
        }
        self.ordner_uebernehmen();
    }

    /// Ältere Einstellungen mit eigenen Bibliotheksordnern und Importziel übernehmen: Das Importziel (bzw. der erste
    /// Bibliotheksordner) wird „Ungesichtet“, sofern dort noch nichts Bestehendes gewählt ist; die übrigen Ordner
    /// bleiben als „weitere Ordner“ in der Bibliothek. Es geht nichts verloren.
    fn ordner_uebernehmen(&mut self) {
        let alt = std::mem::take(&mut self.bibliotheksordner);
        let ziel = self.bibliothek_ordner.take();
        if alt.is_empty() {
            return;
        }
        let kandidat = ziel.filter(|z| alt.contains(z)).or_else(|| alt.first().cloned());
        let a = &mut self.ablauf;
        if a.ungesichtet.as_ref().is_none_or(|u| !u.is_dir()) {
            a.ungesichtet = kandidat;
            // der Import legt in Unterordnern ab (Jahr/Monat/Tag)
            a.ungesichtet_unterordner = true;
        }
        let ablauf: Vec<PathBuf> =
            [&a.ungesichtet, &self.zuschnitt_ziel, &a.eingesendet].into_iter().flatten().cloned().collect();
        for o in alt {
            let drin = ablauf.iter().any(|b| o.starts_with(b));
            if !drin && !self.weitere_ordner.contains(&o) {
                self.weitere_ordner.push(o);
            }
        }
    }

    /// Alle Ordner der Bibliothek, wie gewählt (ohne Prüfung, ob es sie gibt): „Ungesichtet“, „Clips“,
    /// „Eingesendet“ und die weiteren Ordner.
    pub fn bibliothek_alle(&self) -> Vec<PathBuf> {
        let a = &self.ablauf;
        [&a.ungesichtet, &self.zuschnitt_ziel, &a.eingesendet]
            .into_iter()
            .flatten()
            .chain(&self.weitere_ordner)
            .cloned()
            .collect()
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
    fn alte_bibliotheksordner_werden_uebernommen() {
        let d = std::env::temp_dir().join(format!("dp-einst-ordner-{}", std::process::id()));
        let (archiv, import) = (d.join("archiv"), d.join("import"));
        // Importziel war einer der Bibliotheksordner, „Ungesichtet“ nicht gewählt
        let mut e: Einstellungen = serde_json::from_str(&format!(
            r#"{{"bibliotheksordner":[{a:?},{i:?}],"bibliothek_ordner":{i:?},"ablauf":{{"ungesichtet":null}},"zuschnitt_ziel":"/clips"}}"#,
            a = archiv,
            i = import
        ))
        .unwrap();
        e.anheben();
        assert_eq!(e.ablauf.ungesichtet.as_deref(), Some(import.as_path()));
        assert!(e.ablauf.ungesichtet_unterordner);
        assert_eq!(e.weitere_ordner, vec![archiv.clone()]);
        assert!(e.bibliotheksordner.is_empty() && e.bibliothek_ordner.is_none());
        // die alten Felder werden nicht mehr geschrieben
        let text = serde_json::to_string(&e).unwrap();
        assert!(!text.contains("bibliotheksordner") && !text.contains("bibliothek_ordner"));
        // ein bestehendes „Ungesichtet“ bleibt; alle alten Ordner werden weitere
        std::fs::create_dir_all(&d).unwrap();
        let mut e: Einstellungen = serde_json::from_str(&format!(
            r#"{{"bibliotheksordner":[{a:?}],"ablauf":{{"ungesichtet":{u:?}}}}}"#,
            a = archiv,
            u = d
        ))
        .unwrap();
        e.anheben();
        assert_eq!(e.ablauf.ungesichtet.as_deref(), Some(d.as_path()));
        // „archiv“ liegt in „Ungesichtet“ (mit Unterordnern) – nicht doppelt
        assert!(e.weitere_ordner.is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn import_wird_flach() {
        // alte Vorgabe „tag“ → „flach“; selbst gewählte Struktur bleibt; danach nie wieder
        let mut e: Einstellungen = serde_json::from_str(r#"{"import_struktur":"tag"}"#).unwrap();
        e.anheben();
        assert_eq!(e.import_struktur, "flach");
        let mut e: Einstellungen = serde_json::from_str(r#"{"import_struktur":"monat"}"#).unwrap();
        e.anheben();
        assert_eq!(e.import_struktur, "monat");
        let mut e: Einstellungen =
            serde_json::from_str(r#"{"import_struktur":"tag","import_struktur_stand":1}"#).unwrap();
        e.anheben();
        assert_eq!(e.import_struktur, "tag");
        assert_eq!(Einstellungen::default().import_struktur, "flach");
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
