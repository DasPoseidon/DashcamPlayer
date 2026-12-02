//! Lesezeichen: markierte Stellen mit Notiz, gespeichert im Datenordner (`~/.local/share/dashcam-player/`).
//! Schlüssel ist die Kamerazeit (s seit 1970) – so passen Lesezeichen auch nach neuem Einlesen oder in einer
//! anderen Zusammenstellung der Ordner.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lesezeichen {
    /// Kamerazeit (s seit 1970).
    pub zeit_s: f64,
    #[serde(default)]
    pub notiz: String,
}

#[derive(Debug, Default)]
pub struct Lesezeichenliste {
    pub alle: Vec<Lesezeichen>,
    pfad: Option<PathBuf>,
}

impl Lesezeichenliste {
    pub fn pfad() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join("dashcam-player").join("lesezeichen.json"))
    }

    /// Lesen; ohne Datei leer. `pfad = None`: nur im Speicher (z. B. `--ohne-einstellungen`).
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let mut alle: Vec<Lesezeichen> = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        alle.sort_by(|a, b| a.zeit_s.total_cmp(&b.zeit_s));
        Self { alle, pfad }
    }

    fn speichern(&self) -> Result<(), String> {
        let Some(p) = &self.pfad else { return Ok(()) };
        schreiben(p, &self.alle).map_err(|e| format!("{}: {e}", p.display()))
    }

    /// Lesezeichen hinzufügen (an derselben Sekunde nicht doppelt).
    pub fn setzen(&mut self, zeit_s: f64, notiz: &str) -> Result<(), String> {
        if self.alle.iter().any(|l| (l.zeit_s - zeit_s).abs() < 1.0) {
            return Ok(());
        }
        let i = self.alle.partition_point(|l| l.zeit_s < zeit_s);
        self.alle.insert(i, Lesezeichen { zeit_s, notiz: notiz.trim().to_owned() });
        self.speichern()
    }

    pub fn entfernen(&mut self, zeit_s: f64) -> Result<(), String> {
        self.alle.retain(|l| l.zeit_s != zeit_s);
        self.speichern()
    }

    /// Lesezeichen im Zeitraum [von, bis] (Kamerazeit).
    pub fn zwischen(&self, von: f64, bis: f64) -> impl Iterator<Item = &Lesezeichen> {
        self.alle.iter().filter(move |l| l.zeit_s >= von && l.zeit_s <= bis)
    }
}

fn schreiben(p: &Path, alle: &[Lesezeichen]) -> std::io::Result<()> {
    if let Some(o) = p.parent() {
        std::fs::create_dir_all(o)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(alle).expect("serialisierbar"))?;
    std::fs::rename(tmp, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setzen_laden_entfernen() {
        let d = std::env::temp_dir().join(format!("dp-lesezeichen-{}", std::process::id()));
        let p = d.join("l.json");
        let mut l = Lesezeichenliste::laden(Some(p.clone()));
        assert!(l.alle.is_empty());
        l.setzen(200.0, " Reh ").unwrap();
        l.setzen(100.0, "").unwrap();
        l.setzen(100.4, "doppelt").unwrap();
        let l2 = Lesezeichenliste::laden(Some(p.clone()));
        assert_eq!(l2.alle.iter().map(|x| x.zeit_s).collect::<Vec<_>>(), [100.0, 200.0]);
        assert_eq!(l2.alle[1].notiz, "Reh");
        assert_eq!(l2.zwischen(150.0, 300.0).count(), 1);
        l.entfernen(100.0).unwrap();
        assert_eq!(Lesezeichenliste::laden(Some(p)).alle.len(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }
}
