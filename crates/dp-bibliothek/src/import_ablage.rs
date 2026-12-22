//! Ablage des Imports im Zwischenspeicher: Was beim Kopieren von der Speicherkarte sonst verloren ginge, liegt hier
//! statt neben den Videos – in den Ordner der Kopien kommen nur die Videodateien.
//!
//! - `einordnung.jsonl`: Einordnung von der Karte (gesichert über `RO`, `Event`, `Parking`, Tesla `event.json` …) je
//!   Video, nach seinem Inhalts-Fingerabdruck ([`crate::speicher::inhalt`]) – passt auch nach Umbenennen oder
//!   Verschieben.
//! - `fotos.txt`: Zeiten der Fotos, die die Kamera beim Sichern gemacht hat (je Zeile Sekunden seit 1970,
//!   Kamerazeit) – sie sagen, wann gesichert wurde ([`dc_format::ereignis::foto_spricht_fuer_manuell`]).
//! - `begleit/<Fingerabdruck>.gps.json`: GPS kopierter Videos, die es nicht selbst tragen (70mai: Protokoll der
//!   Karte).
//! - `telemetrie/<Videoname>.gps.json`: Telemetrie ungesicherter Aufnahmen, deren Video nicht kopiert wird (L-2.3).

use dc_format::ereignis::Einordnung;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

const EINORDNUNG: &str = "einordnung.jsonl";
const FOTOS: &str = "fotos.txt";

#[derive(Serialize, Deserialize)]
struct Eintrag {
    /// Inhalts-Fingerabdruck, hexadezimal.
    inhalt: String,
    /// Name auf der Karte (nur zur Übersicht).
    datei: String,
    einordnung: Einordnung,
}

/// Einordnungen nach Inhalts-Fingerabdruck. Leer ohne Ablage.
pub fn einordnungen(ablage: &Path) -> HashMap<u64, Einordnung> {
    let Ok(t) = std::fs::read_to_string(ablage.join(EINORDNUNG)) else { return HashMap::new() };
    t.lines()
        .filter_map(|z| serde_json::from_str::<Eintrag>(z).ok())
        .filter_map(|e| Some((u64::from_str_radix(&e.inhalt, 16).ok()?, e.einordnung)))
        .collect()
}

/// Ergänzt die Einordnungen um `eintraege` (Fingerabdruck, Name auf der Karte, Einordnung); vorhandene werden
/// ersetzt.
pub fn einordnungen_ergaenzen(ablage: &Path, eintraege: &[(u64, String, Einordnung)]) -> std::io::Result<()> {
    if eintraege.is_empty() {
        return Ok(());
    }
    let mut alle: std::collections::BTreeMap<String, Eintrag> = std::fs::read_to_string(ablage.join(EINORDNUNG))
        .unwrap_or_default()
        .lines()
        .filter_map(|z| serde_json::from_str::<Eintrag>(z).ok())
        .map(|e| (e.inhalt.clone(), e))
        .collect();
    for (k, datei, e) in eintraege {
        let inhalt = format!("{k:016x}");
        alle.insert(inhalt.clone(), Eintrag { inhalt, datei: datei.clone(), einordnung: e.clone() });
    }
    let mut text = Vec::new();
    for e in alle.values() {
        serde_json::to_writer(&mut text, e).map_err(std::io::Error::other)?;
        writeln!(text)?;
    }
    schreiben(&ablage.join(EINORDNUNG), &text)
}

/// Zeiten der Fotos (sortiert, ohne doppelte).
pub fn fotos(ablage: &Path) -> Vec<i64> {
    let t = std::fs::read_to_string(ablage.join(FOTOS)).unwrap_or_default();
    t.lines().filter_map(|z| z.trim().parse().ok()).collect::<BTreeSet<i64>>().into_iter().collect()
}

/// Ergänzt die Zeiten der Fotos.
pub fn fotos_ergaenzen(ablage: &Path, neu: &[i64]) -> std::io::Result<()> {
    if neu.is_empty() {
        return Ok(());
    }
    let alle: BTreeSet<i64> = fotos(ablage).into_iter().chain(neu.iter().copied()).collect();
    let text: String = alle.iter().map(|t| format!("{t}\n")).collect();
    schreiben(&ablage.join(FOTOS), text.as_bytes())
}

/// Begleitdatei für das Video mit dem Inhalts-Fingerabdruck `inhalt`.
pub fn begleit_pfad(ablage: &Path, inhalt: u64) -> PathBuf {
    ablage.join("begleit").join(format!("{inhalt:016x}{}", dc_begleit::ENDUNG))
}

/// Ordner für die Telemetrie nicht kopierter Aufnahmen.
pub fn telemetrie_ordner(ablage: &Path) -> PathBuf {
    ablage.join("telemetrie")
}

/// Telemetrie der nicht kopierten Aufnahme mit dem Namen `video` (Name auf der Karte).
pub fn telemetrie_pfad(ablage: &Path, video: &str) -> PathBuf {
    telemetrie_ordner(ablage).join(format!("{video}{}", dc_begleit::ENDUNG))
}

/// Alle Begleitdateien nicht kopierter Aufnahmen.
pub fn telemetrie_dateien(ablage: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(telemetrie_ordner(ablage)) else { return Vec::new() };
    let mut aus: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(dc_begleit::ENDUNG)).collect();
    aus.sort();
    aus
}

/// Schreibt über eine Teil-Datei, damit nie eine halbe Datei liegen bleibt.
fn schreiben(ziel: &Path, inhalt: &[u8]) -> std::io::Result<()> {
    if let Some(o) = ziel.parent() {
        std::fs::create_dir_all(o)?;
    }
    let mut teil = ziel.as_os_str().to_owned();
    teil.push(".teil");
    std::fs::write(&teil, inhalt)?;
    std::fs::rename(teil, ziel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_format::ereignis::{Sicherung, einordnen};

    #[test]
    fn einordnung_und_fotos() {
        let d = std::env::temp_dir().join(format!("dp-import-ablage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(einordnungen(&d).is_empty() && fotos(&d).is_empty());
        let ro = einordnen(Path::new("DCIM/Movie/RO/2026_0314_092650_0001F.MP4"), false);
        assert_eq!(ro.sicherung, Sicherung::Gesichert);
        einordnungen_ergaenzen(&d, &[(0xabc, "2026_0314_092650_0001F.MP4".into(), ro.clone())]).unwrap();
        let park = einordnen(Path::new("Parking/Front/PA20261011-144610-000001F.MP4"), false);
        einordnungen_ergaenzen(&d, &[(7, "PA20261011-144610-000001F.MP4".into(), park.clone())]).unwrap();
        let m = einordnungen(&d);
        assert_eq!((m.len(), &m[&0xabc], &m[&7]), (2, &ro, &park));
        fotos_ergaenzen(&d, &[30, 10]).unwrap();
        fotos_ergaenzen(&d, &[20, 10]).unwrap();
        assert_eq!(fotos(&d), [10, 20, 30]);
        assert!(begleit_pfad(&d, 1).ends_with("begleit/0000000000000001.gps.json"));
        assert!(telemetrie_pfad(&d, "a.MP4").ends_with("telemetrie/a.MP4.gps.json"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
