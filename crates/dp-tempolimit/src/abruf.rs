//! Abruf der Tempolimits über die Overpass-API, je Kartenzelle zwischengespeichert. Nur nach Zustimmung.

use crate::{Strasse, aus_overpass};
use dp_bibliothek::GpsPunkt;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime};

/// Größe einer Abrufzelle (Grad, ~5 km).
const ZELLE: f64 = 0.05;
/// Zwischengespeicherte Zellen so lange nutzen.
const MAX_ALTER: Duration = Duration::from_secs(30 * 24 * 3600);
const DIENST: &str = "https://overpass-api.de/api/interpreter";
/// Wartezeiten vor erneuten Versuchen einer Zelle (Overpass ist oft kurz überlastet: 429/502/504).
const WIEDERHOLEN_NACH: [Duration; 3] = [Duration::from_secs(3), Duration::from_secs(10), Duration::from_secs(30)];

/// Rückmeldung eines laufenden Abrufs.
pub enum Meldung {
    Fortschritt(usize, usize),
    /// Straßen und Zahl der Zellen, die trotz Wiederholung nicht geladen werden konnten.
    Fertig(Vec<Strasse>, usize),
    /// Keine einzige Zelle geladen.
    Fehler(String),
}

/// Abruf für eine Spur im Hintergrund.
pub struct Abruf {
    pub rx: Receiver<Meldung>,
}

/// Zellen, die die Spur berührt.
fn zellen(gps: &[GpsPunkt]) -> BTreeSet<(i64, i64)> {
    gps.iter().map(|p| ((p.lat / ZELLE).floor() as i64, (p.lon / ZELLE).floor() as i64)).collect()
}

fn datei(speicher: &Path, z: (i64, i64)) -> PathBuf {
    speicher.join(format!("{}_{}.json", z.0, z.1))
}

/// Inhalt einer zwischengespeicherten Zelle und ob sie noch frisch ist (jünger als [`MAX_ALTER`]).
fn gespeichert(d: &Path) -> Option<(String, bool)> {
    let alt = std::fs::metadata(d).ok()?.modified().ok()?;
    let frisch = SystemTime::now().duration_since(alt).is_ok_and(|a| a < MAX_ALTER);
    Some((std::fs::read_to_string(d).ok()?, frisch))
}

/// Wie viele Zellen der Spuren schon frisch im Zwischenspeicher liegen: (gespeichert, alle) – für „offline vorab
/// laden“ (L-11.3).
pub fn speicherstand(gps: &[GpsPunkt], speicher: &Path) -> (usize, usize) {
    let z = zellen(gps);
    let da = z.iter().filter(|z| gespeichert(&datei(speicher, **z)).is_some_and(|(_, frisch)| frisch)).count();
    (da, z.len())
}

fn abfrage(z: (i64, i64)) -> String {
    let (s, w) = (z.0 as f64 * ZELLE, z.1 as f64 * ZELLE);
    let (n, o) = (s + ZELLE, w + ZELLE);
    let bbox = format!("({s:.4},{w:.4},{n:.4},{o:.4})");
    format!(
        "[out:json][timeout:60];(way[\"highway\"][\"maxspeed\"]{bbox};way[\"highway\"][\"maxspeed:forward\"]{bbox};\
         way[\"highway\"][\"maxspeed:backward\"]{bbox};);out tags geom;"
    )
}

impl Abruf {
    /// Startet den Abruf. `speicher`: Ordner für den Zwischenspeicher; `user_agent`: Kennung der Anwendung.
    /// `nachricht` wird nach jeder Zelle aufgerufen (Neuzeichnen anstoßen).
    pub fn starten(
        gps: &[GpsPunkt],
        speicher: Option<PathBuf>,
        user_agent: &str,
        nachricht: impl Fn() + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let zellen: Vec<(i64, i64)> = zellen(gps).into_iter().collect();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .user_agent(user_agent)
            .timeout_global(Some(Duration::from_secs(90)))
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build()
            .into();
        std::thread::spawn(move || {
            let mut alle = Vec::new();
            let (mut fehlend, mut letzter_fehler) = (0, String::new());
            // antwortet der Dienst gar nicht (Zeitüberschreitung, keine Verbindung), die übrigen Zellen nicht auch
            // noch minutenlang versuchen – sonst stünde die Anzeige ohne Fehler lange auf „0 von n“
            let mut dienst_aus = false;
            let _ = tx.send(Meldung::Fortschritt(0, zellen.len()));
            nachricht();
            for (k, z) in zellen.iter().enumerate() {
                let datei = speicher.as_ref().map(|s| datei(s, *z));
                let alt = datei.as_deref().and_then(gespeichert);
                let text = match alt {
                    Some((t, true)) => t,
                    // Dienst aus: ältere Fassung nehmen, sonst auslassen
                    Some((t, false)) if dienst_aus => t,
                    None if dienst_aus => {
                        fehlend += 1;
                        String::new()
                    }
                    alt => {
                        let laden = || {
                            agent
                                .post(DIENST)
                                .send_form([("data", abfrage(*z).as_str())])
                                .and_then(|mut a| a.body_mut().with_config().limit(50_000_000).read_to_string())
                        };
                        // Einzelne Fehler nicht gleich aufgeben: bis zu dreimal mit wachsender Pause wiederholen – außer
                        // es gibt eine ältere Fassung (z. B. offline): dann gleich diese nehmen
                        let mut antwort = laden();
                        for (n, pause) in WIEDERHOLEN_NACH.into_iter().enumerate() {
                            if antwort.is_ok() || alt.is_some() || dienst_aus {
                                break;
                            }
                            // überlastet (429/5xx): mehrmals; keine Antwort: nur ein zweites Mal
                            let ueberlastet = matches!(antwort, Err(ureq::Error::StatusCode(_)));
                            if !ueberlastet && n >= 1 {
                                break;
                            }
                            std::thread::sleep(pause);
                            antwort = laden();
                        }
                        match antwort {
                            Ok(t) => {
                                if let Some(d) = &datei
                                    && let Some(o) = d.parent()
                                    && std::fs::create_dir_all(o).is_ok()
                                {
                                    let _ = std::fs::write(d, &t);
                                }
                                t
                            }
                            Err(_) if alt.is_some() => alt.map(|(t, _)| t).unwrap_or_default(),
                            Err(e) => {
                                // diese Zelle auslassen, mit den übrigen weitermachen
                                dienst_aus |= !matches!(e, ureq::Error::StatusCode(_));
                                (fehlend, letzter_fehler) = (fehlend + 1, e.to_string());
                                String::new()
                            }
                        }
                    }
                };
                if !text.is_empty() {
                    match aus_overpass(&text) {
                        Ok(s) => alle.extend(s),
                        Err(e) => (fehlend, letzter_fehler) = (fehlend + 1, e),
                    }
                }
                let _ = tx.send(Meldung::Fortschritt(k + 1, zellen.len()));
                nachricht();
            }
            let _ = tx.send(if fehlend > 0 && fehlend == zellen.len() {
                Meldung::Fehler(letzter_fehler)
            } else {
                Meldung::Fertig(alle, fehlend)
            });
            nachricht();
        });
        Self { rx }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zellen_und_abfrage() {
        let g: Vec<GpsPunkt> = (0..100)
            .map(|i| GpsPunkt { t_s: i as f64, lat: 51.49 + i as f64 * 0.0003, lon: 7.48, kmh: None, kurs: None })
            .collect();
        let z = zellen(&g);
        assert_eq!(z.len(), 2, "{z:?}");
        let q = abfrage(*z.iter().next().unwrap());
        assert!(q.contains("(51.4500,7.4500,51.5000,7.5000)"), "{q}");
        assert!(q.starts_with("[out:json]") && q.ends_with("out tags geom;"));
    }

    #[test]
    fn speicherstand_und_alte_zellen() {
        let d = std::env::temp_dir().join(format!("dp-tempolimit-speicher-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let g: Vec<GpsPunkt> = (0..100)
            .map(|i| GpsPunkt { t_s: i as f64, lat: 51.49 + i as f64 * 0.0003, lon: 7.48, kmh: None, kurs: None })
            .collect();
        assert_eq!(speicherstand(&g, &d), (0, 2));
        let z = *zellen(&g).iter().next().unwrap();
        std::fs::write(datei(&d, z), "{}").unwrap();
        assert_eq!(speicherstand(&g, &d), (1, 2));
        // zu alt: zählt nicht als gespeichert, wird aber noch gelesen
        let f = std::fs::File::options().write(true).open(datei(&d, z)).unwrap();
        f.set_modified(SystemTime::now() - MAX_ALTER - Duration::from_secs(60)).unwrap();
        assert_eq!(speicherstand(&g, &d), (0, 2));
        assert_eq!(gespeichert(&datei(&d, z)), Some(("{}".into(), false)));
        std::fs::remove_dir_all(d).unwrap();
    }
}
