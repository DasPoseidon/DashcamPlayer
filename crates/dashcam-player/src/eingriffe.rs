//! Fahrten von Hand trennen und zusammenführen (L-8.1). Gespeichert als Kamerazeiten in `fahrten-eingriffe.json`
//! im Datenordner – gilt nach neuem Einlesen weiter, auch wenn Ordner umziehen.

use dp_bibliothek::{Eingriffe, Fahrt};
use std::path::PathBuf;

#[derive(Debug, Default)]
pub struct Gespeichert {
    pub e: Eingriffe,
    pfad: Option<PathBuf>,
}

impl Gespeichert {
    pub fn pfad() -> Option<PathBuf> {
        crate::pfade::daten().map(|d| d.join("fahrten-eingriffe.json"))
    }

    /// Lesen; ohne Datei leer. `pfad = None`: nur im Speicher.
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let e = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { e, pfad }
    }

    pub fn speichern(&self) -> Result<(), String> {
        let Some(p) = &self.pfad else { return Ok(()) };
        let fehler = |e: std::io::Error| format!("{}: {e}", p.display());
        if let Some(o) = p.parent() {
            std::fs::create_dir_all(o).map_err(fehler)?;
        }
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&self.e).expect("serialisierbar")).map_err(fehler)?;
        std::fs::rename(tmp, p).map_err(fehler)
    }
}

/// Wo sich die Fahrt bei Wiedergabezeit `t` trennen lässt: am Beginn der Datei, die gerade läuft (s ab
/// Fahrtbeginn). In der ersten Datei geht es nicht.
pub fn trennstelle(f: &Fahrt, t: f64) -> Option<f64> {
    f.spuren
        .iter()
        .flat_map(|s| &s.teile)
        .map(|t| t.start_s)
        .filter(|s| *s >= 1.0 && *s <= t + 0.5)
        .max_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trennstelle_am_dateibeginn() {
        let mut f = dp_bibliothek::demo().fahrten[0].clone();
        // zwei Dateien zu je 60 s in der ersten Perspektive
        let erster = f.spuren[0].teile[0].clone();
        f.spuren[0].teile = vec![
            dp_bibliothek::Teil { start_s: 0.0, dauer_s: 60.0, ..erster.clone() },
            dp_bibliothek::Teil { start_s: 60.0, dauer_s: 60.0, ..erster },
        ];
        f.spuren.truncate(1);
        assert_eq!(trennstelle(&f, 30.0), None, "erste Datei");
        assert_eq!(trennstelle(&f, 63.0), Some(60.0));
        assert_eq!(trennstelle(&f, 59.7), Some(60.0), "kurz davor zählt schon");
    }

    #[test]
    fn speichern_und_laden() {
        let p = std::env::temp_dir().join(format!("dp-eingriffe-{}.json", std::process::id()));
        let mut g = Gespeichert::laden(Some(p.clone()));
        g.e.trennen_bei(100.0);
        g.speichern().unwrap();
        assert_eq!(Gespeichert::laden(Some(p.clone())).e.trennen, [100.0]);
        std::fs::remove_file(p).unwrap();
    }
}
