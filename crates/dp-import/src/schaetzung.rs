//! Was die Kamera als Nächstes überschreibt und wie viel Fahrzeit bis dahin bleibt (Lastenheft L-2.7).
//!
//! Dashcams nehmen im Ring auf: Ist die Karte voll, ersetzen sie die älteste **ungesicherte** Aufnahme. Die
//! Schätzung nimmt den freien Platz und die Aufnahmerate (Bytes je Sekunde Fahrt über alle Perspektiven, aus
//! aufeinanderfolgenden ungesicherten Aufnahmen). Nur lesend.

use crate::ist_video;
use dc_format::ereignis::{Sicherung, einordnen};
use dc_heuristik::aufnahme_zeit;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Schaetzung {
    /// Älteste ungesicherte Aufnahme: Beginn (Kamerazeit, s seit 1970) und eine ihrer Dateien.
    pub naechste: Option<(f64, PathBuf)>,
    /// Freier Platz auf der Karte (Bytes); `None`, wenn das System ihn nicht nennt.
    pub frei: Option<u64>,
    /// Platz der ungesicherten Aufnahmen (Bytes) – der Ring, den die Kamera überschreibt.
    pub ungesichert_bytes: u64,
    /// Aufnahmerate in Bytes je Sekunde Fahrt (alle Perspektiven zusammen).
    pub rate: Option<f64>,
}

/// Abstand zwischen zwei Aufnahmen, bis zu dem sie als durchgehend gelten (s): längere Pausen sind Fahrtende.
const DURCHGEHEND_S: f64 = 600.0;

impl Schaetzung {
    /// Fahrzeit, bis die Kamera anfängt zu überschreiben (s): freier Platz durch Rate.
    pub fn bis_ueberschreiben_s(&self) -> Option<f64> {
        Some(self.frei? as f64 / self.rate?)
    }

    /// Fahrzeit, bis alles Ungesicherte, das jetzt auf der Karte liegt, ersetzt ist (s).
    pub fn ring_s(&self) -> Option<f64> {
        Some((self.frei.unwrap_or(0) + self.ungesichert_bytes) as f64 / self.rate?)
    }
}

pub fn schaetzen(karte: &Path) -> Schaetzung {
    // Aufnahmen (Beginn → Bytes aller Perspektiven, eine Datei)
    let mut aufnahmen: BTreeMap<i64, (u64, PathBuf)> = BTreeMap::new();
    let mut ungesichert_bytes = 0;
    let mut stapel = vec![(karte.to_path_buf(), 0usize)];
    while let Some((ordner, tiefe)) = stapel.pop() {
        let Ok(rd) = std::fs::read_dir(&ordner) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(typ) = e.file_type() else { continue };
            if typ.is_dir() {
                let name = e.file_name().to_string_lossy().into_owned();
                if tiefe < 5 && !name.starts_with('.') && !name.eq_ignore_ascii_case("System Volume Information") {
                    stapel.push((p, tiefe + 1));
                }
                continue;
            }
            if !typ.is_file() || !ist_video(&p) {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            if einordnen(&p, m.permissions().readonly()).sicherung != Sicherung::Ungesichert {
                continue;
            }
            ungesichert_bytes += m.len();
            let name = e.file_name().to_string_lossy().into_owned();
            // Beginn aus dem Namen (Tesla: aus dem Ordner), sonst Änderungszeit
            let beginn = aufnahme_zeit(&name)
                .map(|s| s as f64)
                .or_else(|| m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs_f64()));
            let Some(b) = beginn else { continue };
            let a = aufnahmen.entry(b.round() as i64).or_insert((0, p));
            a.0 += m.len();
        }
    }
    let liste: Vec<(i64, u64)> = aufnahmen.iter().map(|(t, (b, _))| (*t, *b)).collect();
    let mut raten: Vec<f64> = liste
        .windows(2)
        .filter_map(|w| {
            let dauer = (w[1].0 - w[0].0) as f64;
            (5.0..=DURCHGEHEND_S).contains(&dauer).then(|| w[0].1 as f64 / dauer)
        })
        .collect();
    raten.sort_by(f64::total_cmp);
    Schaetzung {
        naechste: aufnahmen.iter().next().map(|(t, (_, p))| (*t as f64, p.clone())),
        frei: fs4::available_space(karte).ok(),
        ungesichert_bytes,
        rate: raten.get(raten.len() / 2).copied(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_und_naechste() {
        let k = std::env::temp_dir().join(format!("dp-schaetzung-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&k);
        let movie = k.join("DCIM/Movie");
        std::fs::create_dir_all(movie.join("RO")).unwrap();
        // 3-Minuten-Aufnahmen, vorn 3 MB und hinten 1,5 MB je Aufnahme → 25 000 B/s
        for (min, teil) in [(0, "0001"), (3, "0002"), (6, "0003")] {
            for (seite, groesse) in [("F", 3_000_000), ("R", 1_500_000)] {
                let n = movie.join(format!("2026_0314_09{:02}00_{teil}{seite}.MP4", 20 + min));
                std::fs::write(n, vec![0u8; groesse]).unwrap();
            }
        }
        // gesichert: zählt nicht
        std::fs::write(movie.join("RO/2026_0314_080000_0000F.MP4"), vec![0u8; 10]).unwrap();
        let s = schaetzen(&k);
        assert_eq!(s.ungesichert_bytes, 13_500_000);
        assert_eq!(s.rate, Some(25_000.0));
        let (t, p) = s.naechste.clone().unwrap();
        assert_eq!(dp_bibliothek::zeit::zerlegen(t), (2026, 3, 14, 9, 20, 0));
        assert!(p.to_string_lossy().contains("092000_0001"));
        assert!(s.frei.is_some());
        let ring = s.ring_s().unwrap();
        assert!(ring >= 13_500_000.0 / 25_000.0);
        std::fs::remove_dir_all(k).unwrap();
    }
}
