//! Notizen zu Fahrten (L-15.1), gespeichert im Datenordner (`fahrtnotizen.json`). Schlüssel ist der Fahrtbeginn
//! in Kamerazeit – wie bei den Lesezeichen passt das auch nach neuem Einlesen. Schlagwörter stehen als „#wort“ in
//! der Notiz ([`dp_bibliothek::filter::schlagwoerter`]). Notizen zu einer Aufnahme (Gruppe der Dateien aller
//! Perspektiven) liegen genauso in `aufnahmenotizen.json`, Schlüssel ist der Beginn der Aufnahme.

use crate::lesezeichen::Lesezeichen;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FahrtNotiz {
    /// Fahrtbeginn (Kamerazeit, s seit 1970).
    pub start_s: f64,
    pub notiz: String,
}

#[derive(Debug, Default)]
pub struct Fahrtnotizen {
    pub alle: Vec<FahrtNotiz>,
    pfad: Option<PathBuf>,
}

/// So nah müssen zwei Fahrtanfänge beieinander liegen, um als dieselbe Fahrt zu gelten (s).
const GLEICH_S: f64 = 1.0;

impl Fahrtnotizen {
    pub fn pfad() -> Option<PathBuf> {
        crate::pfade::daten().map(|d| d.join("fahrtnotizen.json"))
    }

    /// Ablage der Notizen zu Aufnahmen (Gruppen, L-15.1).
    pub fn pfad_aufnahmen() -> Option<PathBuf> {
        crate::pfade::daten().map(|d| d.join("aufnahmenotizen.json"))
    }

    /// Notizen, deren Schlüssel zwischen `von` und `bis` liegt (z. B. die Aufnahmen einer Fahrt).
    pub fn zwischen(&self, von: f64, bis: f64) -> impl Iterator<Item = &FahrtNotiz> {
        self.alle.iter().filter(move |n| n.start_s >= von - GLEICH_S && n.start_s <= bis)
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

    /// Notiz der Fahrt, die bei `start_s` beginnt (leer, wenn keine).
    pub fn bei(&self, start_s: f64) -> &str {
        self.alle.iter().find(|n| (n.start_s - start_s).abs() < GLEICH_S).map_or("", |n| &n.notiz)
    }

    /// Notiz setzen; leer entfernt sie.
    pub fn setzen(&mut self, start_s: f64, notiz: &str) -> Result<(), String> {
        let notiz = notiz.trim();
        self.alle.retain(|n| (n.start_s - start_s).abs() >= GLEICH_S);
        if !notiz.is_empty() {
            self.alle.push(FahrtNotiz { start_s, notiz: notiz.to_owned() });
            self.alle.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
        }
        let Some(p) = &self.pfad else { return Ok(()) };
        schreiben(p, &self.alle).map_err(|e| format!("{}: {e}", p.display()))
    }
}

fn schreiben(p: &Path, alle: &[FahrtNotiz]) -> std::io::Result<()> {
    if let Some(o) = p.parent() {
        std::fs::create_dir_all(o)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(alle).expect("serialisierbar"))?;
    std::fs::rename(tmp, p)
}

/// Alle Notizen (zu Fahrten und Aufnahmen), Lesezeichen und Markierungen im Bild als CSV (L-15.3): `art,zeit,notiz,schlagwoerter` – Komma, Texte in Anführungszeichen,
/// Zeit als ISO-Zeitstempel (Kamerazeit), Schlagwörter mit Leerzeichen getrennt. Zeitlich sortiert.
pub fn csv(
    notizen: &[FahrtNotiz],
    aufnahmen: &[FahrtNotiz],
    lesezeichen: &[Lesezeichen],
    markierungen: &[crate::markierungen::Markierung],
) -> String {
    let mut zeilen: Vec<(f64, &str, &str)> = notizen
        .iter()
        .map(|n| (n.start_s, "fahrt", n.notiz.as_str()))
        .chain(aufnahmen.iter().map(|n| (n.start_s, "aufnahme", n.notiz.as_str())))
        .chain(lesezeichen.iter().map(|l| (l.zeit_s, "lesezeichen", l.notiz.as_str())))
        .chain(markierungen.iter().map(|m| (m.zeit_s, "markierung", m.notiz.as_str())))
        .collect();
    zeilen.sort_by(|a, b| a.0.total_cmp(&b.0));
    let feld = |t: &str| format!("\"{}\"", t.replace('"', "\"\"").replace(['\n', '\r'], " "));
    let mut s = String::from("art,zeit,notiz,schlagwoerter\n");
    for (t, art, notiz) in zeilen {
        let (j, mo, d, h, mi, se) = dp_bibliothek::zeit::zerlegen(t);
        s.push_str(&format!(
            "{art},{j:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{se:02},{},{}\n",
            feld(notiz),
            feld(&dp_bibliothek::filter::schlagwoerter(notiz).join(" "))
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setzen_laden_exportieren() {
        let d = std::env::temp_dir().join(format!("dp-fahrtnotizen-{}", std::process::id()));
        let p = d.join("n.json");
        let mut n = Fahrtnotizen::laden(Some(p.clone()));
        n.setzen(1_795_887_663.0, " Urlaub #Italien ").unwrap();
        n.setzen(100.0, "x").unwrap();
        n.setzen(100.3, "").unwrap(); // dieselbe Fahrt: entfernt
        let n2 = Fahrtnotizen::laden(Some(p));
        assert_eq!(n2.alle.len(), 1);
        assert_eq!(n2.bei(1_795_887_663.4), "Urlaub #Italien");
        assert_eq!(n2.bei(5.0), "");
        let l = [Lesezeichen { zeit_s: 1_795_887_700.0, notiz: "Lkw \"schneidet\" #gefahr".into() }];
        let m = [crate::markierungen::Markierung {
            zeit_s: 1_795_887_701.0,
            rolle: "Heck".into(),
            x: 0.5,
            y: 0.5,
            r: 0.1,
            notiz: "Kennzeichen".into(),
        }];
        let a = [FahrtNotiz { start_s: 1_795_887_723.0, notiz: "Baustelle #a8".into() }];
        let c = csv(&n2.alle, &a, &l, &m);
        assert_eq!(
            c,
            "art,zeit,notiz,schlagwoerter\n\
             fahrt,2026-11-28T17:41:03,\"Urlaub #Italien\",\"italien\"\n\
             lesezeichen,2026-11-28T17:41:40,\"Lkw \"\"schneidet\"\" #gefahr\",\"gefahr\"\n\
             markierung,2026-11-28T17:41:41,\"Kennzeichen\",\"\"\n\
             aufnahme,2026-11-28T17:42:03,\"Baustelle #a8\",\"a8\"\n"
        );
        std::fs::remove_dir_all(d).unwrap();
    }
}
