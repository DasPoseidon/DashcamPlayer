//! Merkzettel des Imports: Werden Aufnahmen ohne die Ordner der Karte kopiert (flach in „Ungesichtet“), ginge ihre
//! Einordnung verloren – der Ordner `RO`, `Event` oder `Parking` sagte, dass sie gesichert sind. Der Import schreibt
//! sie deshalb in eine versteckte Datei im Zielordner; beim Einlesen gilt sie für Dateien, die dort liegen und sonst
//! als ungesichert gälten.

use dc_format::ereignis::Einordnung;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

/// Name der versteckten Datei im Ordner der Kopien.
pub const DATEI: &str = ".dashcam-import.jsonl";

#[derive(Serialize, Deserialize)]
struct Eintrag {
    datei: String,
    einordnung: Einordnung,
}

/// Einordnungen im Ordner `ordner`, nach Dateiname. Leer ohne Merkzettel.
pub fn lesen(ordner: &Path) -> HashMap<String, Einordnung> {
    let Ok(t) = std::fs::read_to_string(ordner.join(DATEI)) else { return HashMap::new() };
    t.lines().filter_map(|z| serde_json::from_str::<Eintrag>(z).ok()).map(|e| (e.datei, e.einordnung)).collect()
}

/// Ergänzt den Merkzettel in `ordner` um `eintraege` (Dateiname, Einordnung); vorhandene Namen werden ersetzt.
pub fn ergaenzen(ordner: &Path, eintraege: &[(String, Einordnung)]) -> std::io::Result<()> {
    if eintraege.is_empty() {
        return Ok(());
    }
    let mut alle = lesen(ordner);
    for (d, e) in eintraege {
        alle.insert(d.clone(), e.clone());
    }
    let mut namen: Vec<&String> = alle.keys().collect();
    namen.sort();
    let mut text = Vec::new();
    for d in namen {
        let e = Eintrag { datei: d.clone(), einordnung: alle[d].clone() };
        serde_json::to_writer(&mut text, &e).map_err(std::io::Error::other)?;
        writeln!(text)?;
    }
    std::fs::create_dir_all(ordner)?;
    let teil = ordner.join(format!("{DATEI}.teil"));
    std::fs::write(&teil, text)?;
    std::fs::rename(teil, ordner.join(DATEI))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_format::ereignis::{Sicherung, einordnen};

    #[test]
    fn schreiben_und_lesen() {
        let d = std::env::temp_dir().join(format!("dp-import-merk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let ro = einordnen(Path::new("DCIM/Movie/RO/2026_0314_092650_0001F.MP4"), false);
        assert_eq!(ro.sicherung, Sicherung::Gesichert);
        ergaenzen(d.as_path(), &[("2026_0314_092650_0001F.MP4".into(), ro.clone())]).unwrap();
        let park = einordnen(Path::new("Parking/Front/PA20261011-144610-000001F.MP4"), false);
        ergaenzen(d.as_path(), &[("PA20261011-144610-000001F.MP4".into(), park.clone())]).unwrap();
        let m = lesen(d.as_path());
        assert_eq!(m.len(), 2);
        assert_eq!(m["2026_0314_092650_0001F.MP4"], ro);
        assert_eq!(m["PA20261011-144610-000001F.MP4"], park);
        assert!(lesen(&d.join("fehlt")).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
