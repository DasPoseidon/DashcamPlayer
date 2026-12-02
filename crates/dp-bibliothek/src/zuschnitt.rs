//! Zuschnitt planen: Ausschnitt einer Fahrt → je Perspektive die betroffenen Dateien mit In/Out-Punkten, dazu
//! Dateinamen und Begleitdatei. Das eigentliche Schneiden macht `dp-schnitt` (libav).

use crate::{Bibliothek, Fahrt, Quelle, zeit};
use dc_begleit::{Begleitdatei, Punkt, clipzeit};
use dc_heuristik::Rolle;
use std::path::PathBuf;

/// Unterhalb dieser Länge zählt ein Stück nicht; bis hierhin gilt ein Rand als „ganz“ (s).
pub const TOLERANZ_S: f64 = 0.05;

/// Ein Stück einer Quelldatei.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanTeil {
    pub pfad: PathBuf,
    pub in_s: f64,
    pub out_s: f64,
    pub dauer_s: f64,
    pub ganz: bool,
    /// Wo die Datei in der Fahrt beginnt (s ab Fahrtbeginn).
    pub datei_start_s: f64,
}

/// Was für eine Perspektive geschnitten wird.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanSpur {
    pub rolle: Rolle,
    pub teile: Vec<PlanTeil>,
    /// Zwischen den Dateien fehlt Material – das Ergebnis ist dort kürzer als der Ausschnitt.
    pub luecke: bool,
}

/// Ausschnitt `[von_s, bis_s]` (ab Fahrtbeginn) je Perspektive. Perspektiven ohne Material im Ausschnitt und
/// erzeugte Testbilder fallen weg.
pub fn planen(bib: &Bibliothek, fahrt: &Fahrt, von_s: f64, bis_s: f64) -> Vec<PlanSpur> {
    fahrt
        .spuren
        .iter()
        .filter_map(|s| {
            let mut teile = Vec::new();
            for t in &s.teile {
                let Quelle::Datei(pfad) = &bib.clips[t.clip].quelle else { continue };
                let in_s = (von_s - t.start_s).max(0.0);
                let out_s = t.dauer_s.min(bis_s - t.start_s);
                if out_s - in_s > TOLERANZ_S {
                    teile.push(PlanTeil {
                        pfad: pfad.clone(),
                        in_s,
                        out_s,
                        dauer_s: t.dauer_s,
                        ganz: in_s <= TOLERANZ_S && out_s >= t.dauer_s - TOLERANZ_S,
                        datei_start_s: t.start_s,
                    });
                }
            }
            let luecke = teile.windows(2).any(|w| w[1].datei_start_s - (w[0].datei_start_s + w[0].dauer_s) > 1.0);
            (!teile.is_empty()).then_some(PlanSpur { rolle: s.rolle, teile, luecke })
        })
        .collect()
}

/// Dateiname des Ergebnisses: `JJJJ-MM-TT_hh-mm-ss_Rolle.mp4` (Beginn des Ausschnitts, Kamerazeit).
pub fn dateiname(fahrt: &Fahrt, von_s: f64, rolle: Rolle) -> String {
    let r: String = rolle.name().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    format!("{}_{r}.mp4", zeit::dateiname(fahrt.start_s + von_s))
}

/// Vom Nutzer nachgesichert: Grund und Notiz, gespeichert in der Begleitdatei unter `nachgesichert`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Nachsicherung {
    pub grund: String,
    pub notiz: String,
}

const FELD: &str = "nachgesichert";

impl Nachsicherung {
    pub fn leer(&self) -> bool {
        self.grund.trim().is_empty() && self.notiz.trim().is_empty()
    }

    /// In eine Begleitdatei eintragen.
    pub fn eintragen(&self, b: &mut Begleitdatei) {
        b.weitere.insert(FELD.into(), serde_json::json!({ "grund": self.grund.trim(), "notiz": self.notiz.trim() }));
    }

    /// Aus einer Begleitdatei lesen.
    pub fn aus(b: &Begleitdatei) -> Option<Self> {
        let v = b.weitere.get(FELD)?;
        let feld = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
        Some(Self { grund: feld("grund"), notiz: feld("notiz") })
    }

    /// Aus der Begleitdatei neben `video`, falls vorhanden.
    pub fn neben(video: &std::path::Path) -> Option<Self> {
        let t = std::fs::read_to_string(dc_begleit::pfad_fuer(video)).ok()?;
        Self::aus(&Begleitdatei::lesen(&t).ok()?)
    }
}

/// Leere Begleitdatei (ohne GPS-Punkte), z. B. nur für die Nachsicherung.
pub fn begleitdatei_leer(name: &str) -> Begleitdatei {
    let mut b = Begleitdatei::neu(Some(name.into()), "dashcam-player", Vec::new());
    b.app = Some("DashcamPlayer".into());
    b
}

/// Begleitdatei für ein Ergebnis, das in der Fahrt bei `beginn_s` beginnt und `laenge_s` lang ist: die
/// GPS-Punkte der Fahrt in diesem Bereich, Zeiten ab Anfang des Ergebnisses. `None` ohne Punkte.
pub fn begleitdatei(fahrt: &Fahrt, beginn_s: f64, laenge_s: f64, name: &str) -> Option<Begleitdatei> {
    let punkte: Vec<Punkt> = fahrt
        .gps
        .iter()
        .filter(|p| p.t_s >= beginn_s && p.t_s <= beginn_s + laenge_s)
        .map(|p| Punkt {
            time: Some(clipzeit(((p.t_s - beginn_s) * 1000.0).round() as u64)),
            lat: Some(p.lat),
            lon: Some(p.lon),
            speed: p.kmh,
            speed_ref: p.kmh.map(|_| "K".into()),
            track: p.kurs,
            ..Default::default()
        })
        .collect();
    if punkte.is_empty() {
        return None;
    }
    let mut b = Begleitdatei::neu(Some(name.into()), "dashcam-player", punkte);
    b.app = Some("DashcamPlayer".into());
    b.zeitbezug = Some("clip".into());
    b.speed_unit = Some("km/h".into());
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clip, Einlesestatistik, GpsPunkt, PerspektivenSpur, Teil};
    use dc_format::ereignis::{Einordnung, Sicherung};

    fn clip(p: &str) -> Clip {
        Clip {
            quelle: Quelle::Datei(p.into()),
            name: p.into(),
            rolle: Rolle::Front,
            aufnahme: None,
            start_s: Some(0.0),
            einordnung: Einordnung { sicherung: Sicherung::Ungesichert, grund: None, merkmal: String::new() },
            analyse: Default::default(),
        }
    }

    fn fahrt() -> (Bibliothek, Fahrt) {
        let bib = Bibliothek {
            clips: vec![clip("a.mp4"), clip("b.mp4"), clip("c.mp4")],
            fahrten: vec![],
            statistik: Einlesestatistik::default(),
        };
        let f = Fahrt {
            start_s: 1_795_887_663.0,
            dauer_s: 190.0,
            spuren: vec![PerspektivenSpur {
                rolle: Rolle::Front,
                teile: vec![
                    Teil { clip: 0, start_s: 0.0, dauer_s: 60.0, nur_telemetrie: false },
                    Teil { clip: 1, start_s: 60.0, dauer_s: 60.0, nur_telemetrie: false },
                    Teil { clip: 2, start_s: 130.0, dauer_s: 60.0, nur_telemetrie: false },
                ],
            }],
            luecken: vec![],
            gps: (0..190)
                .map(|i| GpsPunkt { t_s: i as f64, lat: 51.0, lon: 7.0, kmh: Some(50.0), kurs: None })
                .collect(),
            hud: vec![],
            ereignisse: vec![],
            zuschnitt: false,
        };
        (bib, f)
    }

    #[test]
    fn ueber_dateigrenze() {
        let (bib, f) = fahrt();
        let p = planen(&bib, &f, 50.0, 70.0);
        assert_eq!(p.len(), 1);
        let t = &p[0].teile;
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].in_s, t[0].out_s, t[0].ganz), (50.0, 60.0, false));
        assert_eq!((t[1].in_s, t[1].out_s, t[1].ganz), (0.0, 10.0, false));
        assert!(!p[0].luecke);
    }

    #[test]
    fn ganze_dateien_und_luecke() {
        let (bib, f) = fahrt();
        let p = planen(&bib, &f, 0.0, 190.0);
        assert!(p[0].teile.iter().all(|t| t.ganz));
        assert!(p[0].luecke, "zwischen b (bis 120 s) und c (ab 130 s) fehlt Material");
        assert!(planen(&bib, &f, 121.0, 129.0).is_empty());
    }

    #[test]
    fn nachsicherung_hin_und_zurueck() {
        let n = Nachsicherung { grund: "Beinahe-Unfall".into(), notiz: " Radfahrer von rechts ".into() };
        let mut b = begleitdatei_leer("x.mp4");
        assert!(Nachsicherung::aus(&b).is_none());
        n.eintragen(&mut b);
        let zurueck = Begleitdatei::lesen(&b.schreiben()).unwrap();
        assert_eq!(
            Nachsicherung::aus(&zurueck),
            Some(Nachsicherung { grund: "Beinahe-Unfall".into(), notiz: "Radfahrer von rechts".into() })
        );
        assert!(Nachsicherung::default().leer());
    }

    #[test]
    fn name_und_begleitdatei() {
        let (_, f) = fahrt();
        assert_eq!(dateiname(&f, 10.0, Rolle::SaeuleLinks), "2026-11-28_17-41-13_Säule-links.mp4");
        let b = begleitdatei(&f, 10.0, 5.0, "x.mp4").unwrap();
        assert_eq!(b.points.len(), 6);
        assert_eq!(b.points[0].time.as_deref(), Some("2000-01-01T00:00:00.000"));
        assert_eq!(b.points[5].time.as_deref(), Some("2000-01-01T00:00:05.000"));
        assert!(begleitdatei(&f, 500.0, 5.0, "x.mp4").is_none());
    }
}
