//! Benannte Orte (Punkt + Radius) zum Filtern der Fahrten (Lastenheft L-8.3), gespeichert im Datenordner
//! (`~/.local/share/dashcam-player/orte.json`).

use dp_bibliothek::filter::Ort;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct Ortsliste {
    pub alle: Vec<Ort>,
    pfad: Option<PathBuf>,
}

impl Ortsliste {
    pub fn pfad() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join("dashcam-player").join("orte.json"))
    }

    /// Lesen; ohne Datei leer. `pfad = None`: nur im Speicher.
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
        schreiben(p, &self.alle).map_err(|e| format!("{}: {e}", p.display()))
    }

    /// Ort anlegen; ein Ort gleichen Namens wird ersetzt.
    pub fn anlegen(&mut self, ort: Ort) -> Result<(), String> {
        let name = ort.name.trim().to_owned();
        self.alle.retain(|o| o.name != name);
        self.alle.push(Ort { name, ..ort });
        self.alle.sort_by_key(|o| o.name.to_lowercase());
        self.speichern()
    }

    pub fn entfernen(&mut self, name: &str) -> Result<(), String> {
        self.alle.retain(|o| o.name != name);
        self.speichern()
    }
}

fn schreiben(p: &Path, alle: &[Ort]) -> std::io::Result<()> {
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
    fn anlegen_ersetzen_entfernen() {
        let d = std::env::temp_dir().join(format!("dp-orte-{}", std::process::id()));
        let p = d.join("orte.json");
        let mut l = Ortsliste::laden(Some(p.clone()));
        let ort = |n: &str, r: f64| Ort { name: n.into(), lat: 51.5, lon: 7.5, radius_m: r };
        l.anlegen(ort(" Zuhause ", 100.0)).unwrap();
        l.anlegen(ort("Arbeit", 50.0)).unwrap();
        l.anlegen(ort("Zuhause", 200.0)).unwrap();
        let l2 = Ortsliste::laden(Some(p.clone()));
        assert_eq!(
            l2.alle.iter().map(|o| (o.name.as_str(), o.radius_m)).collect::<Vec<_>>(),
            [("Arbeit", 50.0), ("Zuhause", 200.0)]
        );
        l.entfernen("Arbeit").unwrap();
        assert_eq!(Ortsliste::laden(Some(p)).alle.len(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }
}
