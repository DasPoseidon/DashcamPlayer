//! Offline-Karte: ein Streifen um alle Fahrten aus dem neuesten Protomaps-Build (OpenStreetMap-Daten) – nur auf
//! ausdrücklichen Wunsch, erst Größe ermitteln, dann laden (Lastenheft L-0.4, L-5).

use std::path::{Path, PathBuf};

/// Ort der Offline-Karte im Zwischenspeicher.
pub fn pfad() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("dashcam-player").join("karten").join("gebiet.pmtiles"))
}

/// Angaben zu einer geladenen Karte.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub bytes: u64,
    pub build: Option<String>,
    pub fahrten: Option<u64>,
    pub radius_m: Option<f64>,
}

/// Angaben aus Datei und Metadaten lesen.
pub fn info(p: &Path) -> Option<Info> {
    let bytes = std::fs::metadata(p).ok()?.len();
    let a = dp_vektorkarte::pmtiles::Archiv::oeffnen(dp_vektorkarte::pmtiles::Datei::oeffnen(p).ok()?).ok()?;
    let m: serde_json::Value = serde_json::from_str(&a.metadaten().unwrap_or_default()).unwrap_or_default();
    Some(Info {
        bytes,
        build: m.get("build").and_then(|v| v.as_str()).map(str::to_owned),
        fahrten: m.get("fahrten").and_then(serde_json::Value::as_u64),
        radius_m: m.get("radius_m").and_then(serde_json::Value::as_f64),
    })
}

/// Streckenpunkte aller Fahrten, ausgedünnt (ein Punkt je ~50 m).
#[cfg(feature = "online-karte")]
pub fn streckenpunkte(fahrten: &[dp_bibliothek::Fahrt]) -> Vec<(f64, f64)> {
    let mut aus: Vec<(f64, f64)> = Vec::new();
    for f in fahrten {
        let mut letzter: Option<(f64, f64)> = None;
        for g in &f.gps {
            let weit = letzter.is_none_or(|(la, lo)| {
                let dy = (g.lat - la) * 111_000.0;
                let dx = (g.lon - lo) * 111_000.0 * la.to_radians().cos();
                dx * dx + dy * dy > 50.0 * 50.0
            });
            if weit {
                aus.push((g.lat, g.lon));
                letzter = Some((g.lat, g.lon));
            }
        }
    }
    aus
}

/// Stand eines Ladeauftrags.
#[cfg(feature = "online-karte")]
#[derive(Debug, Clone, PartialEq)]
pub enum Zustand {
    Ermitteln,
    Bereit { kacheln: usize, bytes: u64 },
    Laden { bytes: u64, gesamt: u64 },
    Fertig,
    Fehler(String),
}

/// Läuft im Hintergrund: Build suchen, Größe ermitteln, nach Bestätigung laden.
#[cfg(feature = "online-karte")]
pub struct Auftrag {
    zustand: std::sync::Arc<std::sync::Mutex<Zustand>>,
    weiter: std::sync::mpsc::Sender<bool>,
    abbrechen: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(feature = "online-karte")]
impl Auftrag {
    pub fn starten(punkte: Vec<(f64, f64)>, radius_m: f64, fahrten: usize, ziel: PathBuf, ctx: &egui::Context) -> Self {
        use dp_vektorkarte::gebiet;
        use std::sync::atomic::Ordering;
        let zustand = std::sync::Arc::new(std::sync::Mutex::new(Zustand::Ermitteln));
        let abbrechen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (weiter, warten) = std::sync::mpsc::channel::<bool>();
        // Reste eines abgebrochenen Laufs (z. B. Programm beendet) entfernen
        for endung in ["pmtiles.teil", "pmtiles.daten"] {
            let _ = std::fs::remove_file(ziel.with_extension(endung));
        }
        let (z, ab, ctx) = (zustand.clone(), abbrechen.clone(), ctx.clone());
        std::thread::spawn(move || {
            let setzen = |neu: Zustand| {
                if let Ok(mut z) = z.lock() {
                    *z = neu;
                }
                ctx.request_repaint();
            };
            let lauf = || -> Result<bool, String> {
                let (tag, quelle) = gebiet::neuester_build(crate::karte::USER_AGENT).map_err(|e| e.0)?;
                let kacheln = gebiet::streifen(&punkte, radius_m, quelle.kopf.max_zoom);
                let orte = gebiet::orte(&quelle, &kacheln).map_err(|e| e.0)?;
                setzen(Zustand::Bereit { kacheln: orte.len(), bytes: gebiet::groesse(&orte) });
                if !warten.recv().unwrap_or(false) || ab.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                if let Some(o) = ziel.parent() {
                    std::fs::create_dir_all(o).map_err(|e| e.to_string())?;
                }
                let meta = serde_json::json!({
                    "name": "DashcamPlayer Offline-Karte",
                    "attribution": "© OpenStreetMap contributors, Protomaps",
                    "build": tag,
                    "fahrten": fahrten,
                    "radius_m": radius_m,
                })
                .to_string();
                gebiet::uebernehmen(&quelle, &orte, &ziel, &meta, &ab, &mut |s| {
                    setzen(Zustand::Laden { bytes: s.bytes, gesamt: s.bytes_gesamt });
                })
                .map_err(|e| e.0)?;
                Ok(true)
            };
            match lauf() {
                Ok(true) => setzen(Zustand::Fertig),
                Ok(false) => {}
                Err(e) if ab.load(Ordering::Relaxed) => drop(e),
                Err(e) => setzen(Zustand::Fehler(e)),
            }
        });
        Self { zustand, weiter, abbrechen }
    }

    pub fn zustand(&self) -> Zustand {
        self.zustand.lock().map(|z| z.clone()).unwrap_or(Zustand::Fehler(String::new()))
    }

    /// Nach „Bereit“: laden.
    pub fn bestaetigen(&self) {
        let _ = self.weiter.send(true);
    }
}

#[cfg(feature = "online-karte")]
impl Drop for Auftrag {
    /// Verwerfen bricht ab (auch mitten im Laden; die halbe Datei wird entfernt).
    fn drop(&mut self) {
        self.abbrechen.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = self.weiter.send(false);
    }
}

#[cfg(all(test, feature = "online-karte"))]
mod tests {
    use super::*;

    #[test]
    fn punkte_werden_ausgeduennt() {
        let d = dp_bibliothek::demo();
        let p = streckenpunkte(&d.fahrten);
        let alle = d.fahrten[0].gps.len();
        assert!(p.len() > 10 && p.len() < alle, "{} von {alle}", p.len());
    }
}
