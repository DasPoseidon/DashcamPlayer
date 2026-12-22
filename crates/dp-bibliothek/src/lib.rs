//! Bibliothek: Dashcam-Ordner einlesen und zu Fahrten zusammensetzen.
//!
//! Jede Datei wird **einmal** ausgewertet (Medieninfo, Telemetrie, GPS-Spur, Ereignisse); das Ergebnis landet in
//! einem Zwischenspeicher, dessen Schlüssel der Dateiinhalt ist (Größe, Änderungszeit, Anfang und Ende der Datei) –
//! Umbenennen oder Verschieben kostet kein erneutes Einlesen. In den eingelesenen Ordner wird **nie** geschrieben
//! (er kann eine Speicherkarte sein).

mod analyse;
mod demo;
pub mod export;
mod fahrt;
pub mod filter;
pub mod import_ablage;
pub mod import_merk;
pub mod nachsichern;
pub mod orte;
mod speicher;
pub mod vergleich;
pub mod zeit;
pub mod zuschnitt;

pub use analyse::{
    AUSWERTER_VERSION, DateiAnalyse, ERFASSEN_AB_G, FELD_EINBLENDUNG_START, HudPunkt, Schritt, Schwellen, analysieren,
    analysieren_begleitdatei, analysieren_mit, telemetrie_lesen,
};
pub use demo::demo;
pub use fahrt::{FahrtEreignis, FahrtEreignisArt, GpsPunkt, PerspektivenSpur, Teil};
pub use speicher::{Fingerabdruecke, Speicher, fingerabdruecke, inhalt, schluessel};

pub use dc_analyse::fahrten::Eingriffe;
use dc_format::ereignis::{self, Einordnung, Sicherung};
use dc_heuristik::{Rolle, aufnahme_schluessel, aufnahme_zeit, erkenne_rolle};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Woher die Bilder eines Clips kommen.
#[derive(Debug, Clone, PartialEq)]
pub enum Quelle {
    Datei(PathBuf),
    /// Erzeugtes Testbild (Demo, Tests).
    Testbild {
        farbe: [u8; 3],
        breite: u32,
        hoehe: u32,
        bilder_je_s: f64,
    },
    /// Nur Telemetrie, kein Video: Begleitdatei, deren Video nicht in der Bibliothek liegt (L-2.3).
    NurTelemetrie(PathBuf),
}

/// Eine Datei (eine Perspektive einer Aufnahme).
#[derive(Debug, Clone)]
pub struct Clip {
    pub quelle: Quelle,
    pub name: String,
    pub rolle: Rolle,
    pub aufnahme: Option<String>,
    /// Beginn in Sekunden (Kamerazeit, als wäre sie UTC); `None`, wenn unbekannt.
    pub start_s: Option<f64>,
    pub einordnung: Einordnung,
    pub analyse: DateiAnalyse,
    /// Gleicher Inhalt wie dieser Clip (Index) – eine Kopie derselben Aufnahme an anderem Ort (L-1.4). Duplikate
    /// zählen nicht zu den Fahrten.
    pub duplikat_von: Option<usize>,
    /// Inhalts-Fingerabdruck ([`speicher::inhalt`]) – Schlüssel für Korrekturen von Hand.
    pub inhalt: Option<u64>,
}

/// Eine Fahrt.
#[derive(Debug, Clone)]
pub struct Fahrt {
    /// Beginn (Kamerazeit, s seit 1970).
    pub start_s: f64,
    pub dauer_s: f64,
    pub spuren: Vec<PerspektivenSpur>,
    /// Aufnahmelücken (s ab Fahrtbeginn).
    pub luecken: Vec<(f64, f64)>,
    pub gps: Vec<GpsPunkt>,
    pub hud: Vec<HudPunkt>,
    pub ereignisse: Vec<FahrtEreignis>,
    /// Stammt aus dem Zielordner der Zuschnitte (L-13) – ein eigener Eintrag neben der Originalfahrt.
    pub zuschnitt: bool,
}

impl Fahrt {
    pub fn gesichert(&self) -> bool {
        self.ereignisse.iter().any(|e| matches!(e.art, FahrtEreignisArt::Gesichert(_)))
    }

    /// Die Aufnahme (Gruppe der Dateien aller Perspektiven, L-1.2) zur Zeit `t_s` ab Fahrtbeginn: Beginn und Ende
    /// ab Fahrtbeginn – vom frühesten Beginn bis zum spätesten Ende der Dateien, die `t_s` zeigen. `None` in Lücken.
    pub fn aufnahme_bei(&self, t_s: f64) -> Option<(f64, f64)> {
        self.spuren
            .iter()
            .flat_map(|s| &s.teile)
            .filter(|t| t_s >= t.start_s && t_s < t.start_s + t.dauer_s)
            .map(|t| (t.start_s, t.start_s + t.dauer_s))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// Wohin „Voriger Clip“ bzw. „Nächster Clip“ (`vor`) von `t_s` aus springt: an den Beginn der nächsten Aufnahme
    /// bzw. – wie bei einem Player üblich – an den Beginn der laufenden, wenn sie schon über 2 s läuft, sonst an den
    /// der vorigen. `None` am Ende bzw. Anfang der Fahrt.
    pub fn clip_sprung(&self, t_s: f64, vor: bool) -> Option<f64> {
        let mut anfaenge: Vec<f64> = self.spuren.iter().flat_map(|s| &s.teile).map(|t| t.start_s).collect();
        anfaenge.sort_by(f64::total_cmp);
        // Perspektiven derselben Aufnahme beginnen nicht aufs Bild genau gleich
        anfaenge.dedup_by(|b, a| *b - *a <= 1.5);
        if vor {
            anfaenge.into_iter().find(|&a| a > t_s + 0.5)
        } else {
            anfaenge.into_iter().rev().find(|&a| a < t_s - 2.0)
        }
    }
}

/// Zähler des Einlesens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Einlesestatistik {
    pub dateien: usize,
    pub neu_ausgewertet: usize,
    pub aus_speicher: usize,
    /// Dateien, deren Inhalt schon unter einem anderen Pfad eingelesen ist.
    pub duplikate: usize,
}

/// Inhalt einer Bibliothek.
#[derive(Debug, Clone, Default)]
pub struct Bibliothek {
    pub clips: Vec<Clip>,
    pub fahrten: Vec<Fahrt>,
    pub statistik: Einlesestatistik,
    /// Zeiten der Fotos der Kamera (s, Uhr wie Dateinamen, sortiert) – Zeitpunkt einer manuellen Sicherung.
    pub fotos: Vec<i64>,
}

fn ist_video(p: &Path) -> bool {
    p.extension().is_some_and(|e| {
        matches!(
            e.to_string_lossy().to_lowercase().as_str(),
            "mp4" | "mov" | "m4v" | "mkv" | "ts" | "mts" | "m2ts" | "avi"
        )
    })
}

/// Dateien eines Ordners; `tief`: auch in Unterordnern.
fn dateien_finden(
    ordner: &Path,
    tief: bool,
    auslassen: &[PathBuf],
    aus: &mut Vec<PathBuf>,
    begleit: &mut Vec<PathBuf>,
    fotos: &mut Vec<i64>,
) {
    let Ok(lesen) = std::fs::read_dir(ordner) else { return };
    let mut eintraege: Vec<PathBuf> = lesen.filter_map(Result::ok).map(|e| e.path()).collect();
    eintraege.sort();
    for p in eintraege {
        let versteckt = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if p.is_dir() {
            if tief && !versteckt && !auslassen.contains(&p) {
                dateien_finden(&p, tief, auslassen, aus, begleit, fotos);
            }
        } else if ist_video(&p) && !versteckt {
            aus.push(p);
        } else if !versteckt
            && ereignis::ist_foto(&p)
            && let Some(t) = p.file_name().and_then(|n| aufnahme_zeit(&n.to_string_lossy()))
        {
            fotos.push(t);
        } else if !versteckt && p.to_string_lossy().ends_with(dc_begleit::ENDUNG) {
            begleit.push(p);
        }
    }
}

/// Wie eingelesen wird.
#[derive(Debug, Clone, PartialEq)]
pub struct Optionen {
    /// Größte Lücke zwischen Clips, die noch zur selben Fahrt zählt (s).
    pub max_luecke_s: f64,
    /// Telemetrie (GPS, Tesla-Daten, Ereignisse) auswerten; sonst nur Medieninfo.
    pub telemetrie: bool,
    /// Ab welcher Stärke Ereignisse gezeigt werden.
    pub schwellen: Schwellen,
    /// Ordner mit per OCR gelesenen Spuren (Zwischenspeicher), siehe [`ocr_pfad`].
    pub ocr_ordner: Option<PathBuf>,
    /// GPS-Korrekturen von Hand je Datei ([`korrektur_schluessel`]).
    pub korrekturen: BTreeMap<String, dc_spur::spur::Korrektur>,
    /// Fahrten von Hand getrennt oder zusammengeführt (L-8.1).
    pub eingriffe: Eingriffe,
    /// Ordner, deren Unterordner nicht mit eingelesen werden.
    pub ohne_unterordner: Vec<PathBuf>,
    /// Ordner mit einzelnen Aufnahmen (z. B. „Ungesichtet“ oder Zuschnitte): Ihre Dateien werden nicht über Pausen zu
    /// Fahrten verbunden – nur Perspektiven derselben Aufnahme und lückenlos folgende Dateien gehören zusammen.
    pub einzeln: Vec<PathBuf>,
    /// Ordner, die die Fahrten der übrigen nur **ergänzen** – etwa die eingesteckte Speicherkarte zur Bibliothek oder
    /// die Bibliothek samt „Ungesichtet“ zur Karte: Gelesen werden nur ihre Dateien, die zeitlich nahe an denen der
    /// übrigen Ordner liegen ([`ERGAENZUNG_NAEHE_S`] plus Pause); Fahrten nur aus ihnen entfallen. Einzelne Aufnahmen
    /// ([`Self::einzeln`]), an die ergänzte Dateien anschließen, gehören dann zur ganzen Fahrt.
    pub ergaenzung: Vec<PathBuf>,
    /// Ergänzende Ordner ganz einlesen (z. B. „nur Speicherkarte“): alle ihre Dateien, und Fahrten nur aus ihnen
    /// bleiben.
    pub ergaenzung_ganz: bool,
    /// Unterordner, die beim Durchsuchen ausgelassen werden (z. B. der Ordner der Zuschnitte, wenn er in einem
    /// eingelesenen Ordner liegt – er wird für sich eingelesen).
    pub auslassen: Vec<PathBuf>,
    /// Ablage des Imports im Zwischenspeicher ([`import_ablage`]): Einordnung von der Karte, Zeiten der Fotos und GPS
    /// kopierter Videos.
    pub import_ablage: Option<PathBuf>,
    /// Auch die Telemetrie nicht kopierter Aufnahmen aus der Ablage zeigen (beim Einlesen der Bibliothek).
    pub import_telemetrie: bool,
}

/// So weit (s, zusätzlich zur längsten Pause einer Fahrt) darf eine ergänzende Datei laut Name von einer Datei der
/// übrigen Ordner entfernt beginnen – deckt die Länge einer Aufnahme ab.
pub const ERGAENZUNG_NAEHE_S: f64 = 900.0;

impl Default for Optionen {
    fn default() -> Self {
        Self {
            max_luecke_s: 300.0,
            telemetrie: true,
            schwellen: Schwellen::default(),
            ocr_ordner: None,
            korrekturen: BTreeMap::new(),
            eingriffe: Eingriffe::default(),
            ohne_unterordner: Vec::new(),
            einzeln: Vec::new(),
            ergaenzung: Vec::new(),
            ergaenzung_ganz: false,
            auslassen: Vec::new(),
            import_ablage: None,
            import_telemetrie: false,
        }
    }
}

/// Ordner (rekursiv) einlesen. `speicher` = Zwischenspeicher (sonst wird alles neu ausgewertet).
/// `fortschritt(fertig, gesamt)` wird nach jeder Datei aufgerufen.
pub fn einlesen(
    ordner: &Path,
    speicher: Option<&Speicher>,
    optionen: &Optionen,
    fortschritt: &mut dyn FnMut(usize, usize),
) -> Bibliothek {
    einlesen_ordner(&[ordner.to_path_buf()], speicher, optionen, fortschritt)
}

/// Videodateien aller Ordner, ohne doppelte Pfade (ein Ordner kann in einem anderen liegen).
fn alle_dateien(ordner: &[PathBuf]) -> Vec<PathBuf> {
    alle_dateien_und_telemetrie(ordner, &[], &[]).0
}

/// Videos und Begleitdateien ohne Video („nur Telemetrie“) aller Ordner, ohne doppelte Pfade, dazu die Zeiten der
/// Fotos (sortiert, aus dem Dateinamen; [`ereignis::foto_spricht_fuer_manuell`]). Ordner in `flach` ohne ihre
/// Unterordner, Unterordner in `auslassen` gar nicht.
fn alle_dateien_und_telemetrie(
    ordner: &[PathBuf],
    flach: &[PathBuf],
    auslassen: &[PathBuf],
) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<i64>) {
    let (mut pfade, mut begleit, mut fotos) = (Vec::new(), Vec::new(), Vec::new());
    for o in ordner {
        dateien_finden(o, !flach.contains(o), auslassen, &mut pfade, &mut begleit, &mut fotos);
    }
    fotos.sort_unstable();
    fotos.dedup();
    let mut gesehen = HashSet::new();
    pfade.retain(|p| gesehen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())));
    begleit.retain(|b| {
        let video = PathBuf::from(b.to_string_lossy().trim_end_matches(dc_begleit::ENDUNG));
        !video.exists() && gesehen.insert(std::fs::canonicalize(b).unwrap_or_else(|_| b.clone()))
    });
    (pfade, begleit, fotos)
}

/// Fingerabdruck des Ordnerinhalts (Pfade, Größen, Änderungszeiten) – ändert er sich, lohnt neues Einlesen.
/// Liest nur Verzeichnisse und Metadaten, keine Dateiinhalte.
pub fn stand(ordner: &[PathBuf]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mischen = |b: &[u8]| {
        for x in b {
            h = (h ^ u64::from(*x)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for p in alle_dateien(ordner) {
        mischen(p.to_string_lossy().as_bytes());
        if let Ok(m) = std::fs::metadata(&p) {
            mischen(&m.len().to_le_bytes());
            let t =
                m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            mischen(&t.to_le_bytes());
        }
    }
    h
}

/// Ablage einer per OCR gelesenen Spur für `video` im Ordner `ocr` (Name nach dem Dateiinhalt, wie der
/// Analyse-Zwischenspeicher – ein umbenanntes Video behält seine Spur).
pub fn ocr_pfad(ocr: &Path, video: &Path) -> Option<PathBuf> {
    speicher::schluessel(video).map(|k| ocr.join(format!("{k:016x}{}", dc_begleit::ENDUNG)))
}

/// Begleitdatei neben dem Video (`clip.mp4.gps.json`, z. B. von einem Zuschnitt): Liefert das Video selbst keine
/// GPS-Spur (beim verlustfreien Schneiden gehen herstellereigene Telemetrie-Blöcke verloren), kommen Spur, HUD und
/// Ereignisse aus der Begleitdatei.
///
/// Rangfolge (L-5.4): Begleitdatei neben dem Video → eingebettete Herstellerdaten → OCR der Einblendung. Fahrzeugdaten
/// von Tesla (HUD, G-Kräfte) bleiben auch neben einer Begleitdatei, sie sind bildgenau.
///
/// `importiert`: Begleitdatei aus der Ablage des Imports ([`import_ablage::begleit_pfad`]); gilt wie eine neben dem
/// Video.
pub fn begleitdatei_ergaenzen(a: &mut DateiAnalyse, video: &Path, ocr: Option<&Path>, importiert: Option<&Path>) {
    let neben = PathBuf::from(format!("{}{}", video.to_string_lossy(), dc_begleit::ENDUNG));
    let (datei, quelle) = if neben.is_file() {
        (neben, "begleitdatei")
    } else if let Some(p) = importiert.filter(|p| p.is_file()) {
        (p.to_path_buf(), "begleitdatei")
    } else if a.spur.is_none() {
        // per OCR aus der Einblendung gelesen (im Zwischenspeicher, nie neben dem Video)
        match ocr.and_then(|o| ocr_pfad(o, video)).filter(|p| p.is_file()) {
            Some(p) => (p, "ocr"),
            None => return,
        }
    } else {
        return;
    };
    let b = analysieren_begleitdatei(&datei);
    if b.spur.is_none() {
        return;
    }
    let tesla = a.telemetrie_quelle.as_deref() == Some("tesla-sei");
    a.einblendung_start_s = b.einblendung_start_s;
    a.spur = b.spur;
    if !tesla || a.hud.is_empty() {
        a.hud = b.hud;
        a.ereignisse = b.ereignisse;
    } else {
        a.ereignisse.extend(b.ereignisse);
    }
    a.ereignisse.sort_by(|x, y| x.t_s.total_cmp(&y.t_s));
    a.telemetrie_quelle = Some(if tesla { "tesla-sei".into() } else { quelle.into() });
    if let Some(s) = &mut a.spur
        && quelle == "begleitdatei"
    {
        s.quelle = "begleitdatei".into();
    }
}

/// Schlüssel einer Korrektur von Hand: Inhalts-Fingerabdruck der Datei ([`speicher::inhalt`]) – passt auch nach
/// Umbenennen, Verschieben oder Kopieren.
pub fn korrektur_schluessel(inhalt: u64) -> String {
    format!("{inhalt:016x}")
}

/// GPS-Korrektur von Hand anwenden (L-5.6). Ohne Fahrzeugdaten folgt das Tempo im HUD der korrigierten Spur.
pub fn korrektur_auf(a: &mut DateiAnalyse, k: &dc_spur::spur::Korrektur) {
    if k.ist_leer() || a.spur.is_none() {
        return;
    }
    a.spur = dc_spur::spur::korrektur_anwenden(a.spur.as_ref(), k);
    if a.telemetrie_quelle.as_deref() != Some("tesla-sei")
        && let Some(s) = &a.spur
    {
        a.hud = analyse::hud_aus_spur(s);
    }
}

/// Mehrere Ordner zu einer Bibliothek einlesen (Lastenheft L-1.1).
pub fn einlesen_ordner(
    ordner: &[PathBuf],
    speicher: Option<&Speicher>,
    optionen: &Optionen,
    fortschritt: &mut dyn FnMut(usize, usize),
) -> Bibliothek {
    let nie = std::sync::atomic::AtomicBool::new(false);
    einlesen_abbrechbar(ordner, speicher, optionen, &nie, fortschritt).expect("nicht abgebrochen")
}

/// Wie [`einlesen_ordner`], aber abbrechbar: Ist `abbrechen` gesetzt, fängt kein Faden eine neue Datei an und es
/// kommt `None` zurück. Was schon ausgewertet ist, liegt im Zwischenspeicher – das nächste Einlesen setzt dort fort.
pub fn einlesen_abbrechbar(
    ordner: &[PathBuf],
    speicher: Option<&Speicher>,
    optionen: &Optionen,
    abbrechen: &std::sync::atomic::AtomicBool,
    fortschritt: &mut dyn FnMut(usize, usize),
) -> Option<Bibliothek> {
    let mut zuletzt = 0;
    einlesen_melden(ordner, speicher, optionen, abbrechen, &mut |m| {
        if let Meldung::Stand { fertig, gesamt, .. } = m
            && fertig > zuletzt
        {
            zuletzt = fertig;
            fortschritt(fertig, gesamt);
        }
    })
}

/// Was das Einlesen gerade tut – für eine Statuszeile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taetigkeit {
    /// Videos und Begleitdateien in den Ordnern suchen.
    Suchen,
    /// In den ergänzenden Ordnern (z. B. der eingesteckten Karte, [`Optionen::ergaenzung`]) nach dazugehörigen
    /// Aufnahmen suchen.
    Ergaenzen(Vec<PathBuf>),
    /// Im Zwischenspeicher nachsehen, was schon ausgewertet ist.
    Zwischenspeicher,
    /// Eine Datei auswerten (Dateiname, Schritt).
    Auswerten(String, analyse::Schritt),
    /// Begleitdateien, Einblendungen und Sicherungen den Dateien zuordnen.
    Zuordnen,
    /// Fahrten bilden.
    Fahrten,
}

/// Rückmeldung beim Einlesen ([`einlesen_melden`]).
#[derive(Debug)]
pub enum Meldung {
    /// Fertige und alle Dateien, dazu was gerade geschieht.
    Stand { fertig: usize, gesamt: usize, taetigkeit: Taetigkeit },
    /// Fahrten aus dem, was schon ausgewertet ist – zuerst aus dem Zwischenspeicher (auch von einem älteren
    /// Auswerter), dann alle paar Sekunden mit den neu ausgewerteten Dateien, damit sie gleich gezeigt werden können.
    /// Nur solange noch Dateien offen sind; das Ergebnis am Ende ersetzt sie.
    Vorschau(Bibliothek),
}

/// Wie [`einlesen_abbrechbar`], meldet aber genauer, was geschieht, und schickt eine Vorschau ([`Meldung`]).
pub fn einlesen_melden(
    ordner: &[PathBuf],
    speicher: Option<&Speicher>,
    optionen: &Optionen,
    abbrechen: &std::sync::atomic::AtomicBool,
    melden: &mut dyn FnMut(Meldung),
) -> Option<Bibliothek> {
    melden(Meldung::Stand { fertig: 0, gesamt: 0, taetigkeit: Taetigkeit::Suchen });
    let (mut pfade, mut nur_telemetrie, mut fotos) =
        alle_dateien_und_telemetrie(ordner, &optionen.ohne_unterordner, &optionen.auslassen);
    // Ablage des Imports: Fotos beim Sichern; Telemetrie nicht kopierter Aufnahmen (außer das Video kam später doch)
    if let Some(ablage) = &optionen.import_ablage {
        fotos.extend(import_ablage::fotos(ablage));
        fotos.sort_unstable();
        fotos.dedup();
        if optionen.import_telemetrie {
            let videos: HashSet<String> =
                pfade.iter().filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned())).collect();
            nur_telemetrie.extend(import_ablage::telemetrie_dateien(ablage).into_iter().filter(|b| {
                b.file_name()
                    .is_some_and(|n| !videos.contains(n.to_string_lossy().trim_end_matches(dc_begleit::ENDUNG)))
            }));
        }
    }
    // Ergänzende Ordner: nur Dateien nahe an den übrigen (Zeit aus dem Namen, ohne Auswertung)
    let mut ergaenzt: HashSet<PathBuf> = HashSet::new();
    if !optionen.ergaenzung.is_empty() {
        let zeit = |p: &Path| {
            let n = p.file_name()?.to_string_lossy();
            aufnahme_zeit(n.trim_end_matches(dc_begleit::ENDUNG)).map(|t| t as f64)
        };
        let mut zeiten: Vec<f64> = pfade.iter().chain(&nur_telemetrie).filter_map(|p| zeit(p)).collect();
        zeiten.sort_by(f64::total_cmp);
        let naehe = optionen.max_luecke_s + ERGAENZUNG_NAEHE_S;
        let nah = |p: &Path| {
            optionen.ergaenzung_ganz
                || zeit(p).is_some_and(|t| {
                    let i = zeiten.partition_point(|z| *z < t - naehe);
                    zeiten.get(i).is_some_and(|z| *z <= t + naehe)
                })
        };
        let eigene: HashSet<PathBuf> = pfade
            .iter()
            .chain(&nur_telemetrie)
            .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
            .collect();
        let neu = |p: &PathBuf| !eigene.contains(&std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()));
        melden(Meldung::Stand { fertig: 0, gesamt: 0, taetigkeit: Taetigkeit::Ergaenzen(optionen.ergaenzung.clone()) });
        let (e_pfade, e_begleit, e_fotos) =
            alle_dateien_und_telemetrie(&optionen.ergaenzung, &optionen.ohne_unterordner, &optionen.auslassen);
        for p in e_pfade.into_iter().filter(|p| nah(p) && neu(p)) {
            ergaenzt.insert(p.clone());
            pfade.push(p);
        }
        for p in e_begleit.into_iter().filter(|p| nah(p) && neu(p)) {
            ergaenzt.insert(p.clone());
            nur_telemetrie.push(p);
        }
        fotos.extend(e_fotos);
        fotos.sort_unstable();
        fotos.dedup();
    }
    let namen: Vec<String> =
        pfade.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
    // Telemetrie nur aus einer Perspektive je Aufnahme lesen (Front, sonst die erste) – spart Zeit bei Tesla (4–6 Kameras)
    let mut mit_front: HashSet<String> = HashSet::new();
    for n in &namen {
        if let (Some(k), Some(Rolle::Front)) = (aufnahme_schluessel(n), erkenne_rolle(n)) {
            mit_front.insert(k);
        }
    }
    // 1) Wer liest Telemetrie? (der Reihe nach – hängt von den Dateien davor ab)
    let mut schon: HashSet<String> = HashSet::new();
    let mit_telemetrie: Vec<bool> = namen
        .iter()
        .map(|name| {
            let rolle = erkenne_rolle(name).unwrap_or(Rolle::Front);
            optionen.telemetrie
                && match aufnahme_schluessel(name) {
                    Some(k) if mit_front.contains(&k) => rolle == Rolle::Front,
                    Some(k) => schon.insert(k),
                    None => true,
                }
        })
        .collect();
    // 2) Auswerten auf allen Kernen – jede Datei für sich. Erst was im Zwischenspeicher liegt (daraus eine Vorschau),
    //    dann die übrigen.
    let gesamt = pfade.len();
    let analysen: std::cell::RefCell<Vec<Option<Ergebnis>>> = std::cell::RefCell::new(vec![None; gesamt]);
    // Auswertungen eines älteren Auswerters – nur für die Vorschau, bis die neue Auswertung da ist
    let mut alt: Vec<Option<DateiAnalyse>> = vec![None; gesamt];
    // in zwei Rückrufen gebraucht
    let fertig = std::cell::Cell::new(0);
    let mut letzte: Option<(usize, Taetigkeit)> = None;
    let mut stand = |fertig: usize, t: Taetigkeit, melden: &mut dyn FnMut(Meldung)| {
        if letzte.as_ref() != Some(&(fertig, t.clone())) {
            letzte = Some((fertig, t.clone()));
            melden(Meldung::Stand { fertig, gesamt, taetigkeit: t });
        }
    };
    let abdruecke: Vec<Option<speicher::Fingerabdruecke>>;
    {
        stand(0, Taetigkeit::Zwischenspeicher, melden);
        let alle: Vec<usize> = (0..gesamt).collect();
        let mut abd: Vec<Option<speicher::Fingerabdruecke>> = vec![None; gesamt];
        parallel(
            &alle,
            abbrechen,
            |i, _| {
                let f = speicher::fingerabdruecke(&pfade[i]);
                let a = speicher.zip(f).and_then(|(s, f)| s.lesen(f.schluessel, mit_telemetrie[i]));
                let frueher =
                    if a.is_none() { speicher.zip(f).and_then(|(s, f)| s.lesen_alt(f.schluessel)) } else { None };
                (f, a, frueher)
            },
            |i, (f, a, frueher)| {
                abd[i] = f;
                alt[i] = frueher;
                if let Some(a) = a {
                    analysen.borrow_mut()[i] = Some(((a, true), f.map(|f| f.inhalt)));
                    fertig.set(fertig.get() + 1);
                }
            },
            |_| stand(fertig.get(), Taetigkeit::Zwischenspeicher, melden),
        );
        abdruecke = abd;
    }
    let offen: Vec<usize> = (0..gesamt).filter(|&i| analysen.borrow()[i].is_none()).collect();
    // Vorschau: was fertig ist, sonst die ältere Auswertung
    let vorschau = |analysen: &[Option<Ergebnis>]| {
        let v: Vec<Option<Ergebnis>> = analysen
            .iter()
            .zip(&alt)
            .map(|(a, f)| a.clone().or_else(|| f.clone().map(|f| ((f, true), None))))
            .collect();
        let gezeigt = v.iter().filter(|a| a.is_some()).count();
        (gezeigt > 0).then(|| {
            zusammensetzen(&pfade, &namen, v, &nur_telemetrie, fotos.clone(), &ergaenzt, optionen, &mut |_| {})
        })
    };
    // (Zeitpunkt, fertige Dateien) der letzten Vorschau und der Abstand bis zur nächsten
    let mut letzte_vorschau: Option<(std::time::Instant, usize)> = None;
    let mut abstand = VORSCHAU_ABSTAND;
    // `immer`: gleich, sonst nur wenn Neues fertig ist und der Abstand um ist
    let mut vorschau_senden = |melden: &mut dyn FnMut(Meldung), immer: bool| {
        let n = fertig.get();
        if !immer && (n >= gesamt || letzte_vorschau.is_none_or(|(t, m)| n <= m || t.elapsed() < abstand)) {
            return;
        }
        let beginn = std::time::Instant::now();
        if let Some(b) = vorschau(&analysen.borrow()) {
            melden(Meldung::Vorschau(b));
            // nie mehr als ein Zehntel der Zeit mit Vorschauen verbringen
            abstand = VORSCHAU_ABSTAND.max(beginn.elapsed() * 10);
        }
        letzte_vorschau = Some((std::time::Instant::now(), n));
    };
    if !offen.is_empty() && !abbrechen.load(std::sync::atomic::Ordering::Relaxed) {
        stand(fertig.get(), Taetigkeit::Fahrten, melden);
        vorschau_senden(melden, true);
    }
    parallel(
        &offen,
        abbrechen,
        |i, schritt| {
            let k = speicher.zip(abdruecke[i].map(|f| f.schluessel));
            let a = speicher::auswerten_mit(k, &pfade[i], mit_telemetrie[i], schritt);
            (a, abdruecke[i].map(|f| f.inhalt))
        },
        |i, a| {
            analysen.borrow_mut()[i] = Some(a);
            fertig.set(fertig.get() + 1);
        },
        |laufend| {
            // die am längsten laufende Datei zeigen
            let t = laufend
                .iter()
                .min_by_key(|(i, _)| *i)
                .map_or(Taetigkeit::Fahrten, |&(i, s)| Taetigkeit::Auswerten(namen[i].clone(), s));
            stand(fertig.get(), t, melden);
            // neu Ausgewertetes alle paar Sekunden dazu zeigen
            vorschau_senden(melden, false);
        },
    );
    if abbrechen.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    // 3) Einordnen und zusammensetzen
    let bib =
        zusammensetzen(&pfade, &namen, analysen.into_inner(), &nur_telemetrie, fotos, &ergaenzt, optionen, &mut |t| {
            stand(gesamt, t, melden)
        });
    Some(bib)
}

type Ergebnis = ((DateiAnalyse, bool), Option<u64>);

/// Kleinster Abstand zwischen zwei Vorschauen beim Einlesen.
const VORSCHAU_ABSTAND: std::time::Duration = std::time::Duration::from_secs(4);

/// `arbeit(i, schritt)` für jeden Index auf allen Kernen; `fertig(i, ergebnis)` im aufrufenden Faden, dazwischen
/// (nach jedem Ergebnis und spätestens alle 0,2 s) `zwischendurch` mit den laufenden Dateien und ihrem Schritt.
fn parallel<T: Send>(
    indizes: &[usize],
    abbrechen: &std::sync::atomic::AtomicBool,
    arbeit: impl Fn(usize, &dyn Fn(analyse::Schritt)) -> T + Sync,
    mut fertig: impl FnMut(usize, T),
    mut zwischendurch: impl FnMut(&[(usize, analyse::Schritt)]),
) {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    if indizes.is_empty() {
        return;
    }
    let faeden = std::thread::available_parallelism().map_or(4, |n| n.get()).min(indizes.len());
    let laufend: Vec<Mutex<Option<(usize, analyse::Schritt)>>> = (0..faeden).map(|_| Mutex::new(None)).collect();
    let naechste = AtomicUsize::new(0);
    std::thread::scope(|bereich| {
        let (tx, rx) = std::sync::mpsc::channel();
        for platz in &laufend {
            let (tx, naechste, arbeit) = (tx.clone(), &naechste, &arbeit);
            bereich.spawn(move || {
                loop {
                    if abbrechen.load(Ordering::Relaxed) {
                        break;
                    }
                    let n = naechste.fetch_add(1, Ordering::Relaxed);
                    let Some(&i) = indizes.get(n) else { break };
                    let setzen = |s: analyse::Schritt| {
                        if let Ok(mut p) = platz.lock() {
                            *p = Some((i, s));
                        }
                    };
                    setzen(analyse::Schritt::Zwischenspeicher);
                    let t = arbeit(i, &setzen);
                    if let Ok(mut p) = platz.lock() {
                        *p = None;
                    }
                    if tx.send((i, t)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        loop {
            match rx.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok((i, t)) => fertig(i, t),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
            let jetzt: Vec<(usize, analyse::Schritt)> = laufend.iter().filter_map(|p| *p.lock().ok()?).collect();
            zwischendurch(&jetzt);
        }
    });
}

/// Schritt 3 des Einlesens: Dateien einordnen (Begleitdateien, Sicherung, Zeit) und Fahrten bilden. Dateien ohne
/// Auswertung (`None`, etwa für die Vorschau) fehlen.
#[allow(clippy::too_many_arguments)]
fn zusammensetzen(
    pfade: &[PathBuf],
    namen: &[String],
    analysen: Vec<Option<Ergebnis>>,
    nur_telemetrie: &[PathBuf],
    fotos: Vec<i64>,
    ergaenzt: &HashSet<PathBuf>,
    optionen: &Optionen,
    melden: &mut dyn FnMut(Taetigkeit),
) -> Bibliothek {
    melden(Taetigkeit::Zuordnen);
    let mut tesla_events: HashMap<PathBuf, Option<ereignis::TeslaEreignis>> = HashMap::new();
    let mut merkzettel: HashMap<PathBuf, HashMap<String, Einordnung>> = HashMap::new();
    let abgelegt = optionen.import_ablage.as_deref().map(import_ablage::einordnungen).unwrap_or_default();
    let mut bib = Bibliothek::default();
    // (Name, Inhalt) → erster Clip damit: eine Kopie derselben Aufnahme behält ihren Namen, bekommt aber oft eine
    // neue Änderungszeit
    let mut erster: HashMap<(&str, u64), usize> = HashMap::new();
    for ((pfad, name), a) in pfade.iter().zip(namen).zip(analysen) {
        let Some(((mut analyse, aus_speicher), inhalt)) = a else { continue };
        let schluessel = aufnahme_schluessel(name);
        let rolle = erkenne_rolle(name).unwrap_or(Rolle::Front);
        let duplikat_von = inhalt.and_then(|k| match erster.entry((name.as_str(), k)) {
            std::collections::hash_map::Entry::Occupied(e) => Some(*e.get()),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(bib.clips.len());
                None
            }
        });
        bib.statistik.duplikate += usize::from(duplikat_von.is_some());
        if optionen.telemetrie {
            let importiert =
                optionen.import_ablage.as_deref().zip(inhalt).map(|(o, k)| import_ablage::begleit_pfad(o, k));
            begleitdatei_ergaenzen(&mut analyse, pfad, optionen.ocr_ordner.as_deref(), importiert.as_deref());
            if let Some(k) = inhalt.and_then(|i| optionen.korrekturen.get(&korrektur_schluessel(i))) {
                korrektur_auf(&mut analyse, k);
            }
        }
        if aus_speicher {
            bib.statistik.aus_speicher += 1;
        } else {
            bib.statistik.neu_ausgewertet += 1;
        }
        let schreibschutz = std::fs::metadata(pfad).map(|m| m.permissions().readonly()).unwrap_or(false);
        let mut einordnung = ereignis::einordnen(pfad, schreibschutz);
        // Flach importiert: die Einordnung von der Karte steht im Merkzettel des Ordners
        if einordnung.sicherung == Sicherung::Ungesichert
            && let Some(ordner) = pfad.parent()
            && let Some(e) =
                merkzettel.entry(ordner.to_path_buf()).or_insert_with(|| import_merk::lesen(ordner)).get(name.as_str())
        {
            einordnung = e.clone();
        }
        // Einordnung von der Karte aus der Ablage des Imports (nach dem Inhalt – auch umbenannt oder verschoben)
        if einordnung.sicherung == Sicherung::Ungesichert
            && let Some(e) = inhalt.and_then(|k| abgelegt.get(&k))
        {
            einordnung = e.clone();
        }
        if einordnung.sicherung == Sicherung::Ungesichert
            && let Some(n) = zuschnitt::Nachsicherung::neben(pfad)
        {
            let text = if n.grund.is_empty() { n.notiz } else { n.grund };
            einordnung = Einordnung {
                sicherung: Sicherung::Gesichert,
                grund: Some(ereignis::Grund::Nachgesichert(text)),
                merkmal: "nachgesichert".into(),
            };
        }
        if einordnung.sicherung == Sicherung::Gesichert
            && let Some(ordner) = pfad.parent()
        {
            let ev = tesla_events.entry(ordner.to_path_buf()).or_insert_with(|| {
                std::fs::read_to_string(ordner.join("event.json")).ok().and_then(|t| ereignis::tesla_event_lesen(&t))
            });
            if let Some(ev) = ev {
                einordnung.grund = Some(ev.grund.clone());
            }
        }
        // Zeit aus dem Dateinamen, sonst aus der Einblendung (OCR), sonst Änderungszeit minus Dauer
        let start_s = aufnahme_zeit(name)
            .map(|s| s as f64)
            .or(analyse.einblendung_start_s)
            .or_else(|| aenderungszeit(pfad).map(|m| m - analyse.dauer_s.unwrap_or(0.0)));
        bib.clips.push(Clip {
            quelle: Quelle::Datei(pfad.clone()),
            name: name.clone(),
            rolle,
            aufnahme: schluessel,
            start_s,
            einordnung,
            analyse,
            duplikat_von,
            inhalt,
        });
    }
    // Begleitdateien ohne Video: Telemetrie ungesicherter Aufnahmen (L-2.3)
    for b in nur_telemetrie {
        let name = b
            .file_name()
            .map(|n| n.to_string_lossy().trim_end_matches(dc_begleit::ENDUNG).to_owned())
            .unwrap_or_default();
        let mut analyse = if optionen.telemetrie { analysieren_begleitdatei(b) } else { DateiAnalyse::default() };
        let inhalt = speicher::inhalt(b);
        if let Some(k) = inhalt.and_then(|i| optionen.korrekturen.get(&korrektur_schluessel(i))) {
            korrektur_auf(&mut analyse, k);
        }
        let start_s = aufnahme_zeit(&name)
            .map(|s| s as f64)
            .or_else(|| aenderungszeit(b).map(|m| m - analyse.dauer_s.unwrap_or(0.0)));
        bib.clips.push(Clip {
            quelle: Quelle::NurTelemetrie(b.clone()),
            rolle: erkenne_rolle(&name).unwrap_or(Rolle::Front),
            aufnahme: aufnahme_schluessel(&name),
            start_s,
            einordnung: Einordnung { sicherung: Sicherung::Ungesichert, grund: None, merkmal: "nur-telemetrie".into() },
            analyse,
            name,
            duplikat_von: None,
            inhalt,
        });
    }
    bib.statistik.dateien = bib.clips.len();
    // Foto beim Sichern (meist der Knopf an der Kamera) – gilt für alle Dateien derselben Sicherung
    fahrt::fotos_auswerten(&mut bib.clips, &fotos);
    bib.fotos = fotos;
    let ist_ergaenzt = |c: &Clip| match &c.quelle {
        Quelle::Datei(p) | Quelle::NurTelemetrie(p) => ergaenzt.contains(p),
        Quelle::Testbild { .. } => false,
    };
    // einzelne Aufnahmen, an die Dateien der anderen Seite (übrige ↔ ergänzende Ordner) anschließen: ganze Fahrt
    let mut verbinden: HashSet<usize> = HashSet::new();
    if !ergaenzt.is_empty() {
        let spanne = |c: &Clip| c.start_s.map(|s| (s, s + c.analyse.dauer_s.unwrap_or(0.0)));
        for (i, c) in bib.clips.iter().enumerate() {
            let Some((a, e)) = spanne(c).filter(|_| fahrt::ist_einzeln(c, &optionen.einzeln)) else { continue };
            let seite = ist_ergaenzt(c);
            let nah = bib.clips.iter().any(|d| {
                d.duplikat_von.is_none()
                    && ist_ergaenzt(d) != seite
                    && spanne(d)
                        .is_some_and(|(da, de)| da <= e + optionen.max_luecke_s && de >= a - optionen.max_luecke_s)
            });
            if nah {
                verbinden.insert(i);
            }
        }
    }
    melden(Taetigkeit::Fahrten);
    bib.fahrten = fahrt::bilden(&bib.clips, &bib.fotos, optionen, &verbinden, |c| {
        c.einordnung.merkmal.starts_with("tesla:").then(|| tesla_events.get(&c.ordner()?).cloned().flatten()).flatten()
    });
    // Fahrten nur aus ergänzten Dateien gehören nicht hierher
    if !ergaenzt.is_empty() && !optionen.ergaenzung_ganz {
        bib.fahrten.retain(|f| f.spuren.iter().flat_map(|s| &s.teile).any(|t| !ist_ergaenzt(&bib.clips[t.clip])));
    }
    bib
}

impl Bibliothek {
    /// Eine zweite Bibliothek anhängen (Clip-Nummern werden verschoben). `zuschnitt`: ihre Fahrten als Zuschnitte
    /// markieren – sie werden **nicht** mit Fahrten derselben Zeit zusammengelegt.
    pub fn anhaengen(&mut self, andere: Bibliothek, zuschnitt: bool) {
        let versatz = self.clips.len();
        self.clips.extend(andere.clips.into_iter().map(|mut c| {
            c.duplikat_von = c.duplikat_von.map(|d| d + versatz);
            c
        }));
        for mut f in andere.fahrten {
            for s in &mut f.spuren {
                for t in &mut s.teile {
                    t.clip += versatz;
                }
            }
            f.zuschnitt |= zuschnitt;
            self.fahrten.push(f);
        }
        self.fahrten.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
        self.fotos.extend(andere.fotos);
        self.fotos.sort_unstable();
        self.fotos.dedup();
        self.statistik.dateien += andere.statistik.dateien;
        self.statistik.aus_speicher += andere.statistik.aus_speicher;
        self.statistik.neu_ausgewertet += andere.statistik.neu_ausgewertet;
    }
}

impl Clip {
    fn ordner(&self) -> Option<PathBuf> {
        match &self.quelle {
            Quelle::Datei(p) | Quelle::NurTelemetrie(p) => p.parent().map(Path::to_path_buf),
            Quelle::Testbild { .. } => None,
        }
    }
}

/// Änderungszeit als s seit 1970 (Ortszeit-Annahme wie bei Dateinamen ist hier nicht möglich – Systemzeit).
fn aenderungszeit(p: &Path) -> Option<f64> {
    let m = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(m.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64())
}
