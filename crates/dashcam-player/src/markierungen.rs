//! Markierungen im Bild (Lastenheft L-15.2): ein Kreis um ein Kennzeichen oder eine Gefahr an einem Zeitpunkt,
//! je Perspektive, mit Notiz. Gespeichert im Datenordner (`markierungen.json`), Schlüssel ist die Kamerazeit wie
//! bei den Lesezeichen. Lage und Größe sind Anteile des gezeigten Bildes (unabhängig von Fenstergröße und Zoom).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// So lange vor und nach ihrem Zeitpunkt ist eine Markierung zu sehen (s).
pub const SICHTBAR_S: f64 = 2.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Markierung {
    /// Kamerazeit (s seit 1970).
    pub zeit_s: f64,
    /// Perspektive (Rollenname, z. B. „Front“).
    pub rolle: String,
    /// Mittelpunkt als Anteil von Breite und Höhe des Bildes (0–1).
    pub x: f32,
    pub y: f32,
    /// Halbmesser als Anteil der Bildbreite.
    pub r: f32,
    #[serde(default)]
    pub notiz: String,
}

#[derive(Debug, Default)]
pub struct Markierungen {
    pub alle: Vec<Markierung>,
    pfad: Option<PathBuf>,
}

impl Markierungen {
    pub fn pfad() -> Option<PathBuf> {
        crate::pfade::daten().map(|d| d.join("markierungen.json"))
    }

    /// Lesen; ohne Datei leer. `pfad = None`: nur im Speicher (z. B. `--ohne-einstellungen`).
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let alle = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { alle, pfad }
    }

    fn speichern(&self) -> Result<(), String> {
        let Some(p) = &self.pfad else { return Ok(()) };
        let schreiben = || -> std::io::Result<()> {
            if let Some(o) = p.parent() {
                std::fs::create_dir_all(o)?;
            }
            let tmp = p.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_string_pretty(&self.alle).expect("serialisierbar"))?;
            std::fs::rename(tmp, p)
        };
        schreiben().map_err(|e| format!("{}: {e}", p.display()))
    }

    pub fn setzen(&mut self, m: Markierung) -> Result<(), String> {
        let i = self.alle.partition_point(|a| a.zeit_s < m.zeit_s);
        self.alle.insert(i, m);
        self.speichern()
    }

    /// Markierungen einer Perspektive, die zur Kamerazeit `zeit_s` zu sehen sind.
    pub fn bei<'a>(&'a self, rolle: &'a str, zeit_s: f64) -> impl Iterator<Item = &'a Markierung> {
        self.alle.iter().filter(move |m| m.rolle == rolle && (m.zeit_s - zeit_s).abs() <= SICHTBAR_S)
    }

    /// Alle jetzt sichtbaren Markierungen einer Perspektive entfernen.
    pub fn entfernen_bei(&mut self, rolle: &str, zeit_s: f64) -> Result<(), String> {
        self.alle.retain(|m| !(m.rolle == rolle && (m.zeit_s - zeit_s).abs() <= SICHTBAR_S));
        self.speichern()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(zeit_s: f64, rolle: &str) -> Markierung {
        Markierung { zeit_s, rolle: rolle.into(), x: 0.5, y: 0.5, r: 0.1, notiz: "Kennzeichen".into() }
    }

    #[test]
    fn setzen_sehen_entfernen() {
        let d = std::env::temp_dir().join(format!("dp-markierungen-{}", std::process::id()));
        let p = d.join("m.json");
        let mut l = Markierungen::laden(Some(p.clone()));
        l.setzen(m(100.0, "Front")).unwrap();
        l.setzen(m(50.0, "Front")).unwrap();
        l.setzen(m(100.0, "Heck")).unwrap();
        let l2 = Markierungen::laden(Some(p.clone()));
        assert_eq!(l2.alle[0].zeit_s, 50.0);
        assert_eq!(l2.bei("Front", 101.5).count(), 1);
        assert_eq!(l2.bei("Front", 103.0).count(), 0);
        l.entfernen_bei("Front", 100.0).unwrap();
        let l3 = Markierungen::laden(Some(p));
        assert_eq!((l3.alle.len(), l3.bei("Heck", 100.0).count()), (2, 1));
        std::fs::remove_dir_all(d).unwrap();
    }
}
