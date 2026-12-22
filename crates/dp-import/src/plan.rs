//! Was kopiert wird und wohin.

use crate::ist_video;
use dc_format::ereignis::{Einordnung, Sicherung, einordnen, ist_foto};
use dc_heuristik::aufnahme_zeit;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Optionen {
    /// Nur gesicherte Aufnahmen (inkl. Parkmodus); sonst alles.
    pub nur_gesicherte: bool,
    /// Ablage im Zwischenspeicher ([`dp_bibliothek::import_ablage`]): Einordnung von der Karte, Zeiten der Fotos beim
    /// Sichern, GPS-Begleitdateien. In den Zielordner kommen nur die Videos – ohne Ablage geht das übrige verloren.
    pub ablage: Option<PathBuf>,
    /// Von ungesicherten Aufnahmen nur die Telemetrie als Begleitdatei übernehmen (L-2.3).
    pub telemetrie_ungesichert: bool,
    /// Merkliste der Aufnahmen ohne Telemetrie (im Zwischenspeicher): sie werden nicht bei jedem Import erneut
    /// angekündigt.
    pub ohne_telemetrie: Option<PathBuf>,
}

impl Default for Optionen {
    fn default() -> Self {
        Self { nur_gesicherte: true, ablage: None, telemetrie_ungesichert: true, ohne_telemetrie: None }
    }
}

/// Eine Datei, die kopiert wird.
#[derive(Debug, Clone, PartialEq)]
pub struct Kopie {
    pub quelle: PathBuf,
    /// Ziel (absolut, in der Bibliothek).
    pub ziel: PathBuf,
    pub groesse: u64,
    pub geaendert: Option<SystemTime>,
    /// Video oder Beifang (beim Löschen von der Karte: Tesla `event.json`, Fotos u. ä. aus früheren Importen); der
    /// Import kopiert nur Videos.
    pub video: bool,
    pub sicherung: Sicherung,
    /// Auf der Karte nur am Schreibschutz als gesichert erkennbar: die Kopie bekommt ihn auch, damit sie in der
    /// Bibliothek gesichert bleibt.
    pub schreibschutz: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub kopien: Vec<Kopie>,
    /// Schon in der Bibliothek (gleiche Größe und Änderungszeit am Ziel).
    pub schon_da: Vec<Kopie>,
    /// Ungesicherte Videos, die nicht kopiert werden.
    pub ungesichert: usize,
    /// Telemetrie als Begleitdatei in der Ablage: (Video auf der Karte, Begleitdatei) – ungesicherte Aufnahmen ohne
    /// ihr Video und kopierte Videos, deren GPS nur auf der Karte steht (70mai).
    pub telemetrie: Vec<(PathBuf, PathBuf)>,
    /// Merkliste für Aufnahmen ohne Telemetrie (siehe [`Optionen::ohne_telemetrie`]).
    pub ohne_telemetrie: Option<PathBuf>,
    /// Kopierte Videos, deren Einordnung ohne die Ordner der Karte verloren ginge: (Ziel, Inhalts-Fingerabdruck, Name
    /// auf der Karte, Einordnung) – nach dem Kopieren in die Ablage geschrieben.
    pub merken: Vec<(PathBuf, u64, String, Einordnung)>,
    /// Zeiten der Fotos aus gesicherten Aufnahmen (Knopfdruck) – für die Ablage; die Fotos selbst werden nicht kopiert.
    pub fotos: Vec<i64>,
    /// Ablage, in die [`Self::merken`] und [`Self::fotos`] geschrieben werden.
    pub ablage: Option<PathBuf>,
}

impl Plan {
    pub fn bytes(&self) -> u64 {
        self.kopien.iter().map(|k| k.groesse).sum()
    }
}

fn dc_begleit_pfad(video: &Path) -> PathBuf {
    let mut s = video.as_os_str().to_owned();
    s.push(".gps.json");
    PathBuf::from(s)
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Fotos so viele Sekunden vor Beginn bis nach Beginn einer gesicherten Aufnahme gehören zu ihr (die Länge ist
/// beim Planen nicht bekannt; Dashcams teilen nach höchstens 5 Minuten).
const FOTO_VOR_S: i64 = 3;
const FOTO_NACH_S: i64 = 303;

/// Alle Dateien unter `karte` (ohne versteckte Ordner).
fn dateien(karte: &Path) -> Vec<PathBuf> {
    let mut aus = Vec::new();
    let mut stapel = vec![karte.to_path_buf()];
    while let Some(o) = stapel.pop() {
        let Ok(rd) = std::fs::read_dir(&o) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && !name.starts_with('.') && !name.eq_ignore_ascii_case("System Volume Information") {
                stapel.push(e.path());
            } else if t.is_file() && !name.starts_with('.') {
                aus.push(e.path());
            }
        }
    }
    aus.sort();
    aus
}

/// Ziel ohne eine fremde Datei zu überschreiben: Liegt dort schon eine andere Datei gleichen Namens (oder ist das
/// Ziel in diesem Plan schon vergeben), wird `_2`, `_3` … angehängt. Liefert das Ziel und ob dort schon dieselbe
/// Datei liegt.
fn freies_ziel(
    ziel: PathBuf,
    groesse: u64,
    geaendert: Option<SystemTime>,
    vergeben: &mut HashSet<PathBuf>,
) -> (PathBuf, bool) {
    let (stamm, endung) = (
        ziel.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        ziel.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default(),
    );
    let mut kandidat = ziel.clone();
    for n in 2.. {
        if !vergeben.contains(&kandidat) {
            if schon_kopiert(&kandidat, groesse, geaendert) {
                vergeben.insert(kandidat.clone());
                return (kandidat, true);
            }
            if !kandidat.exists() {
                vergeben.insert(kandidat.clone());
                return (kandidat, false);
            }
        }
        kandidat = ziel.with_file_name(format!("{stamm}_{n}{endung}"));
    }
    unreachable!()
}

/// Stimmt eine vorhandene Zieldatei mit der Quelle überein (Größe und Änderungszeit auf die Sekunde)?
fn schon_kopiert(ziel: &Path, groesse: u64, geaendert: Option<SystemTime>) -> bool {
    let Ok(m) = std::fs::metadata(ziel) else { return false };
    let sek = |t: SystemTime| t.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).ok();
    m.len() == groesse && geaendert.and_then(sek).is_some_and(|q| m.modified().ok().and_then(sek) == Some(q))
}

/// Schlüssel einer Datei für die Merkliste ohne Telemetrie: Name, Größe, Änderungszeit.
pub fn merk_schluessel(p: &Path) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}\t{}\t{t}", p.file_name()?.to_string_lossy(), m.len()))
}

/// Importplan für die Karte `karte` in den Ordner `bibliothek`. Liest nur.
///
/// Die Videos kommen flach, ohne Unterordner, in den Zielordner; liegt dort schon eine andere Datei gleichen Namens,
/// bekommt die Kopie `_2`, `_3` …. Was die Ordner der Karte sonst sagten (gesichert, Parkmodus, Tesla-Ereignis), die
/// Zeiten der Fotos beim Sichern und GPS, das nur auf der Karte steht, kommen in die Ablage ([`Optionen::ablage`]).
pub fn planen(karte: &Path, bibliothek: &Path, optionen: &Optionen) -> Plan {
    let alle = dateien(karte);
    let ablage = optionen.ablage.as_deref();
    let siebzigmai =
        alle.iter().any(|p| p.file_name().is_some_and(|n| dc_format::siebzigmai::ist_protokoll(&n.to_string_lossy())));
    let mut plan =
        Plan { ohne_telemetrie: optionen.ohne_telemetrie.clone(), ablage: optionen.ablage.clone(), ..Plan::default() };
    let ohne: HashSet<String> = optionen
        .ohne_telemetrie
        .as_deref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| t.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    // Telemetrie steckt nur in der Front (bzw. in Dateien ohne erkennbare Perspektive)
    let front = |n: &str| matches!(dc_heuristik::erkenne_rolle(n), None | Some(dc_heuristik::Rolle::Front));
    // 1. Videos auswählen
    let mut gewaehlt: Vec<(PathBuf, Einordnung)> = Vec::new();
    for p in alle.iter().filter(|p| ist_video(p)) {
        let ro = std::fs::metadata(p).map(|m| m.permissions().readonly()).unwrap_or(false);
        let e = einordnen(p.strip_prefix(karte).unwrap_or(p), ro);
        if optionen.nur_gesicherte && e.sicherung == Sicherung::Ungesichert {
            plan.ungesichert += 1;
            if let Some(a) = ablage
                && optionen.telemetrie_ungesichert
                && front(&name(p))
            {
                let ziel = dp_bibliothek::import_ablage::telemetrie_pfad(a, &name(p));
                if !ziel.exists() && !merk_schluessel(p).is_some_and(|k| ohne.contains(&k)) {
                    plan.telemetrie.push((p.clone(), ziel));
                }
            }
        } else {
            gewaehlt.push((p.clone(), e));
        }
    }
    // 2. Was sonst neben den Videos liegt, bleibt auf der Karte; gemerkt werden die Zeiten der Fotos aus gesicherten
    //    Aufnahmen (viele Kameras machen beim Druck auf den Sicherungsknopf ein Foto – daran erkennt die Bibliothek eine
    //    manuelle Sicherung) und der Grund aus Teslas `event.json`
    let mut gesichert_ab: Vec<i64> = gewaehlt
        .iter()
        .filter(|(_, e)| e.sicherung == Sicherung::Gesichert)
        .filter_map(|(p, _)| aufnahme_zeit(&p.file_name()?.to_string_lossy()))
        .collect();
    gesichert_ab.sort_unstable();
    if ablage.is_some() {
        for p in alle.iter().filter(|p| !ist_video(p) && ist_foto(p)) {
            let Some(t) = p.file_name().and_then(|n| aufnahme_zeit(&n.to_string_lossy())) else { continue };
            let i = gesichert_ab.partition_point(|&a| a <= t + FOTO_VOR_S);
            if i > 0 && t - gesichert_ab[i - 1] <= FOTO_NACH_S {
                plan.fotos.push(t);
            }
        }
    }
    let mut tesla: std::collections::HashMap<PathBuf, Option<dc_format::ereignis::TeslaEreignis>> =
        std::collections::HashMap::new();
    // 3. Ziele
    let mut vergeben = HashSet::new();
    for (p, mut e) in gewaehlt {
        let Ok(m) = std::fs::metadata(&p) else { continue };
        let geaendert = m.modified().ok();
        let (ziel, da) = freies_ziel(bibliothek.join(name(&p)), m.len(), geaendert, &mut vergeben);
        let schreibschutz = e.merkmal == "schreibschutz";
        // Ohne die Ordner der Karte ginge die Einordnung verloren: in die Ablage, wenn die Kopie allein am Namen nicht
        // mehr so gälte (bzw. mit dem Grund aus Teslas `event.json`)
        if let Some(o) = p.parent()
            && e.sicherung == Sicherung::Gesichert
            && let Some(ev) = tesla
                .entry(o.to_path_buf())
                .or_insert_with(|| {
                    std::fs::read_to_string(o.join("event.json"))
                        .ok()
                        .and_then(|t| dc_format::ereignis::tesla_event_lesen(&t))
                })
                .as_ref()
        {
            e.grund = Some(ev.grund.clone());
        }
        let mit_grund = e.grund.is_some() && einordnen(&ziel, schreibschutz).grund != e.grund;
        if !da
            && ablage.is_some()
            && e.sicherung != Sicherung::Ungesichert
            && (einordnen(&ziel, schreibschutz).sicherung != e.sicherung || mit_grund)
            && let Some(k) = dp_bibliothek::inhalt(&p)
        {
            plan.merken.push((ziel.clone(), k, name(&p), e.clone()));
        }
        // 70mai: Die Videos tragen keine Telemetrie, sie steht im Protokoll der Karte – als Begleitdatei in die Ablage
        if let Some(a) = ablage
            && siebzigmai
            && dc_format::siebzigmai::schluessel(&name(&p)).is_some()
            && front(&name(&p))
            && !dc_begleit_pfad(&ziel).exists()
            && let Some(k) = dp_bibliothek::inhalt(&p)
        {
            let begleit = dp_bibliothek::import_ablage::begleit_pfad(a, k);
            if !begleit.exists() {
                plan.telemetrie.push((p.clone(), begleit));
            }
        }
        let k =
            Kopie { quelle: p, ziel, groesse: m.len(), geaendert, video: true, sicherung: e.sicherung, schreibschutz };
        if da {
            plan.schon_da.push(k);
        } else {
            plan.kopien.push(k);
        }
    }
    plan
}
