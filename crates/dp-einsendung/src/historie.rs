//! Einsendehistorie (L-14.7): was wann wohin, mit Status und Quittung.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Gesendet,
    Fehler,
    Abgebrochen,
    /// An das E-Mail-Programm übergeben (ob gesendet, weiß der Player nicht).
    EmailGeoeffnet,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Eintrag {
    /// s seit 1970.
    pub zeit: u64,
    pub kanal: String,
    pub datei: PathBuf,
    pub status: Status,
    /// Antwort des Kanals (gekürzt) oder Fehlermeldung.
    #[serde(default)]
    pub quittung: String,
}

#[derive(Debug, Default)]
pub struct Historie {
    pub eintraege: Vec<Eintrag>,
    pfad: Option<PathBuf>,
}

impl Historie {
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let eintraege = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { eintraege, pfad }
    }

    pub fn hinzufuegen(&mut self, e: Eintrag) -> Result<(), String> {
        self.eintraege.push(e);
        let Some(p) = &self.pfad else { return Ok(()) };
        crate::gemerkt::schreiben(p, &serde_json::to_string_pretty(&self.eintraege).expect("serialisierbar"))
    }

    /// Wurde diese Datei schon erfolgreich an den Kanal gesendet?
    pub fn schon_gesendet(&self, kanal: &str, datei: &std::path::Path) -> bool {
        self.eintraege.iter().any(|e| e.kanal == kanal && e.datei == datei && e.status == Status::Gesendet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hinzufuegen_und_laden() {
        let p = std::env::temp_dir().join(format!("dp-historie-{}/h.json", std::process::id()));
        let mut h = Historie::laden(Some(p.clone()));
        let e = Eintrag {
            zeit: 1,
            kanal: "K".into(),
            datei: "a.mp4".into(),
            status: Status::Gesendet,
            quittung: "ok".into(),
        };
        h.hinzufuegen(e.clone()).unwrap();
        let h2 = Historie::laden(Some(p.clone()));
        assert_eq!(h2.eintraege, [e]);
        assert!(h2.schon_gesendet("K", std::path::Path::new("a.mp4")));
        assert!(!h2.schon_gesendet("L", std::path::Path::new("a.mp4")));
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}
