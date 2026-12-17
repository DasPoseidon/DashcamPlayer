//! Was kopiert wird und wohin.

use crate::ist_video;
use dc_format::ereignis::{Einordnung, Sicherung, einordnen, ist_foto};
use dc_heuristik::aufnahme_zeit;
use dp_bibliothek::zeit;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Ordnerstruktur in der Bibliothek.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Struktur {
    /// Nur die Dateien, ohne Ordner. Die Einordnung von der Karte (RO, Event, Parking) steht im Merkzettel
    /// ([`dp_bibliothek::import_merk`]); Tesla-Aufnahmen behalten ihre Ordner, denn `event.json` gehört je
    /// Ereignisordner dazu.
    #[default]
    Flach,
    /// `JJJJ/MM/TT/<Pfad wie auf der Karte>` – der Pfad bleibt, damit die Einordnung (RO, Event, Tesla-Ordner)
    /// auch in der Bibliothek erkannt wird.
    Datum,
    /// `JJJJ/MM/<Pfad wie auf der Karte>`.
    Monat,
    /// `<Pfad wie auf der Karte>`.
    WieKarte,
}

impl Struktur {
    pub const ALLE: [Struktur; 4] = [Struktur::Flach, Struktur::Datum, Struktur::Monat, Struktur::WieKarte];

    /// Kurzname (Einstellungen).
    pub fn name(self) -> &'static str {
        match self {
            Struktur::Flach => "flach",
            Struktur::Datum => "tag",
            Struktur::Monat => "monat",
            Struktur::WieKarte => "karte",
        }
    }

    pub fn aus_name(s: &str) -> Option<Self> {
        Self::ALLE.into_iter().find(|x| x.name() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Optionen {
    /// Nur gesicherte Aufnahmen (inkl. Parkmodus); sonst alles.
    pub nur_gesicherte: bool,
    pub struktur: Struktur,
    /// Von ungesicherten Aufnahmen nur die Telemetrie als Begleitdatei übernehmen (L-2.3).
    pub telemetrie_ungesichert: bool,
    /// Merkliste der Aufnahmen ohne Telemetrie (im Zwischenspeicher): sie werden nicht bei jedem Import erneut
    /// angekündigt.
    pub ohne_telemetrie: Option<PathBuf>,
}

impl Default for Optionen {
    fn default() -> Self {
        Self { nur_gesicherte: true, struktur: Struktur::Flach, telemetrie_ungesichert: true, ohne_telemetrie: None }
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
    /// Video oder Beifang (Tesla `event.json`/`thumb.png`, gleichnamige Telemetrie wie `.NMEA`).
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
    /// Telemetrie ungesicherter Videos: (Video auf der Karte, Begleitdatei in der Bibliothek).
    pub telemetrie: Vec<(PathBuf, PathBuf)>,
    /// Merkliste für Aufnahmen ohne Telemetrie (siehe [`Optionen::ohne_telemetrie`]).
    pub ohne_telemetrie: Option<PathBuf>,
    /// Flach kopierte Videos, deren Einordnung sonst verloren ginge: (Ziel, Einordnung auf der Karte) – nach dem
    /// Kopieren in den Merkzettel ihres Ordners geschrieben.
    pub merken: Vec<(PathBuf, Einordnung)>,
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

/// Tag einer Datei: aus dem Ordnernamen (Tesla-Ereignisordner halten so über Mitternacht zusammen), sonst aus
/// dem Dateinamen, sonst aus der Änderungszeit.
fn tag_ordner(datei: &Path, geaendert: Option<SystemTime>) -> String {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let s = datei
        .parent()
        .and_then(|o| aufnahme_zeit(&format!("{}.mp4", name(o))))
        .or_else(|| aufnahme_zeit(&name(datei)))
        .map(|s| s as f64)
        .or_else(|| geaendert?.duration_since(SystemTime::UNIX_EPOCH).ok().map(|d| d.as_secs_f64()))
        .unwrap_or(0.0);
    let (j, m, t, ..) = zeit::zerlegen(s);
    format!("{j:04}/{m:02}/{t:02}")
}

/// Ziel einer Datei der Karte (`rel` relativ zur Karte).
fn ziel_fuer(
    struktur: Struktur,
    bibliothek: &Path,
    datei: &Path,
    rel: &Path,
    geaendert: Option<SystemTime>,
) -> PathBuf {
    match struktur {
        Struktur::Flach if ist_tesla(rel) => bibliothek.join(rel),
        Struktur::Flach => bibliothek.join(rel.file_name().unwrap_or(rel.as_os_str())),
        Struktur::Datum => bibliothek.join(tag_ordner(datei, geaendert)).join(rel),
        Struktur::Monat => bibliothek.join(monat(&tag_ordner(datei, geaendert))).join(rel),
        Struktur::WieKarte => bibliothek.join(rel),
    }
}

/// Liegt die Datei unter `TeslaCam`?
fn ist_tesla(rel: &Path) -> bool {
    rel.iter().any(|t| t.eq_ignore_ascii_case("TeslaCam"))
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

/// `JJJJ/MM/TT` → `JJJJ/MM`.
fn monat(tag: &str) -> &str {
    tag.rsplit_once('/').map_or(tag, |(m, _)| m)
}

/// Stamm ohne Endung, klein geschrieben – für „gleichnamige“ Beifang-Dateien.
fn stamm(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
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

/// Importplan für die Karte `karte` in die Bibliothek `bibliothek`. Liest nur.
pub fn planen(karte: &Path, bibliothek: &Path, optionen: &Optionen) -> Plan {
    let alle = dateien(karte);
    let siebzigmai =
        alle.iter().any(|p| p.file_name().is_some_and(|n| dc_format::siebzigmai::ist_protokoll(&n.to_string_lossy())));
    let mut plan = Plan { ohne_telemetrie: optionen.ohne_telemetrie.clone(), ..Plan::default() };
    let ohne: HashSet<String> = optionen
        .ohne_telemetrie
        .as_deref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| t.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    // 1. Videos auswählen
    let mut gewaehlt: Vec<(PathBuf, Sicherung, bool)> = Vec::new();
    let mut einordnungen: std::collections::HashMap<PathBuf, Einordnung> = std::collections::HashMap::new();
    for p in alle.iter().filter(|p| ist_video(p)) {
        let ro = std::fs::metadata(p).map(|m| m.permissions().readonly()).unwrap_or(false);
        let e = einordnen(p.strip_prefix(karte).unwrap_or(p), ro);
        let s = e.sicherung;
        if optionen.nur_gesicherte && s == Sicherung::Ungesichert {
            plan.ungesichert += 1;
            // Telemetrie steckt nur in der Front (bzw. in Dateien ohne erkennbare Perspektive)
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if optionen.telemetrie_ungesichert
                && matches!(dc_heuristik::erkenne_rolle(&name), None | Some(dc_heuristik::Rolle::Front))
            {
                let geaendert = std::fs::metadata(p).ok().and_then(|m| m.modified().ok());
                let rel = p.strip_prefix(karte).unwrap_or(p);
                let video_ziel = ziel_fuer(optionen.struktur, bibliothek, p, rel, geaendert);
                let ziel = dc_begleit_pfad(&video_ziel);
                if !ziel.exists() && !merk_schluessel(p).is_some_and(|k| ohne.contains(&k)) {
                    plan.telemetrie.push((p.clone(), ziel));
                }
            }
        } else {
            gewaehlt.push((p.clone(), s, e.merkmal == "schreibschutz"));
            einordnungen.insert(p.clone(), e);
        }
    }
    // 2. Beifang: Tesla-Ereignisdateien im selben Ordner, gleichnamige Nicht-Videos, Fotos aus der Zeit gesicherter
    //    Aufnahmen (viele Kameras machen beim Druck auf den Sicherungsknopf ein Foto – daran erkennt die Bibliothek
    //    eine manuelle Sicherung)
    let ordner: HashSet<PathBuf> = gewaehlt.iter().filter_map(|(p, ..)| p.parent().map(Path::to_path_buf)).collect();
    let mut gesichert_ab: Vec<i64> = gewaehlt
        .iter()
        .filter(|(_, s, _)| *s == Sicherung::Gesichert)
        .filter_map(|(p, ..)| aufnahme_zeit(&p.file_name()?.to_string_lossy()))
        .collect();
    gesichert_ab.sort_unstable();
    let foto_passt = |p: &Path| {
        let Some(t) = p.file_name().and_then(|n| aufnahme_zeit(&n.to_string_lossy())) else { return false };
        let i = gesichert_ab.partition_point(|&a| a <= t + FOTO_VOR_S);
        i > 0 && t - gesichert_ab[i - 1] <= FOTO_NACH_S
    };
    let staemme: HashSet<(PathBuf, String)> =
        gewaehlt.iter().filter_map(|(p, ..)| Some((p.parent()?.to_path_buf(), stamm(p)))).collect();
    let mut beifang = Vec::new();
    for p in alle.iter().filter(|p| !ist_video(p)) {
        let Some(o) = p.parent() else { continue };
        let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let tesla = ordner.contains(o) && matches!(name.as_str(), "event.json" | "thumb.png");
        if tesla || staemme.contains(&(o.to_path_buf(), stamm(p))) || (ist_foto(p) && foto_passt(p)) {
            beifang.push(p.clone());
        }
    }
    // 3. Ziele
    let mut vergeben = HashSet::new();
    for (p, video, sicherung, schreibschutz) in gewaehlt
        .into_iter()
        .map(|(p, s, ro)| (p, true, s, ro))
        .chain(beifang.into_iter().map(|p| (p, false, Sicherung::Ungesichert, false)))
    {
        let Ok(m) = std::fs::metadata(&p) else { continue };
        let geaendert = m.modified().ok();
        let rel = p.strip_prefix(karte).unwrap_or(&p);
        let (ziel, da) = freies_ziel(
            ziel_fuer(optionen.struktur, bibliothek, &p, rel, geaendert),
            m.len(),
            geaendert,
            &mut vergeben,
        );
        // Ohne die Ordner der Karte ginge die Einordnung verloren: merken, wenn die Kopie allein am Pfad nicht
        // mehr als gesichert gälte
        if video
            && sicherung != Sicherung::Ungesichert
            && let Some(e) = einordnungen.get(&p)
            && einordnen(&ziel, schreibschutz).sicherung != e.sicherung
        {
            plan.merken.push((ziel.clone(), e.clone()));
        }
        // 70mai: Die Videos tragen keine Telemetrie, sie steht im Protokoll der Karte – als Begleitdatei mitnehmen
        if video && siebzigmai {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let begleit = dc_begleit_pfad(&ziel);
            if dc_format::siebzigmai::schluessel(&name).is_some()
                && matches!(dc_heuristik::erkenne_rolle(&name), None | Some(dc_heuristik::Rolle::Front))
                && !begleit.exists()
            {
                plan.telemetrie.push((p.clone(), begleit));
            }
        }
        let k = Kopie { quelle: p, ziel, groesse: m.len(), geaendert, video, sicherung, schreibschutz };
        if da {
            plan.schon_da.push(k);
        } else {
            plan.kopien.push(k);
        }
    }
    plan
}

#[cfg(test)]
mod struktur_tests {
    use super::*;

    #[test]
    fn monat_und_namen() {
        assert_eq!(monat("2026/03/14"), "2026/03");
        for s in Struktur::ALLE {
            assert_eq!(Struktur::aus_name(s.name()), Some(s));
        }
        let p = Path::new("/karte/DCIM/Movie/2026_0314_092650_0001F.MP4");
        assert_eq!(monat(&tag_ordner(p, None)), "2026/03");
    }
}
