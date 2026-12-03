use crate::{Clip, Fahrt, HudPunkt};
use dc_analyse::ereignisse::Art;
use dc_analyse::fahrten;
use dc_format::ereignis::{Grund, Sicherung, TeslaEreignis};
use dc_heuristik::Rolle;
use dc_heuristik::natuerlich::vergleichen;

/// Eine Datei auf der Zeitleiste einer Perspektive.
#[derive(Debug, Clone, PartialEq)]
pub struct Teil {
    /// Index in `Bibliothek::clips`.
    pub clip: usize,
    /// Beginn ab Fahrtbeginn (s).
    pub start_s: f64,
    pub dauer_s: f64,
    /// Nur Telemetrie, kein Video (L-2.3) – die Wiedergabe überspringt den Teil, Karte und Zeitleiste nicht.
    pub nur_telemetrie: bool,
}

/// Alle Dateien einer Perspektive in einer Fahrt.
#[derive(Debug, Clone, PartialEq)]
pub struct PerspektivenSpur {
    pub rolle: Rolle,
    pub teile: Vec<Teil>,
}

/// GPS-Punkt einer Fahrt.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GpsPunkt {
    pub t_s: f64,
    pub lat: f64,
    pub lon: f64,
    pub kmh: Option<f64>,
    /// Fahrtrichtung in Grad (0 = Nord), falls die Kamera sie liefert.
    pub kurs: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FahrtEreignisArt {
    Gesichert(Option<Grund>),
    Parkmodus,
    GSpitze {
        g: f64,
    },
    StarkesBremsen {
        g: f64,
    },
    /// Ausweichbewegung (Querbeschleunigung in g).
    Ausweichen {
        g: f64,
    },
}

/// Ereignis auf der Zeitleiste einer Fahrt.
#[derive(Debug, Clone, PartialEq)]
pub struct FahrtEreignis {
    pub t_s: f64,
    pub art: FahrtEreignisArt,
}

fn tesla_zeit(z: &str) -> Option<f64> {
    // „2026-11-28T17:42:09“ → s seit 1970 (Kamerazeit, wie Dateinamen)
    let ziffern: String = z.chars().filter(char::is_ascii_digit).take(14).collect();
    dc_heuristik::aufnahme_zeit(&format!("{ziffern}.mp4")).map(|s| s as f64)
}

pub(crate) fn bilden(
    clips: &[Clip],
    max_luecke_s: f64,
    eingriffe: &fahrten::Eingriffe,
    schwellen: &crate::Schwellen,
    tesla_event: impl Fn(&Clip) -> Option<TeslaEreignis>,
) -> Vec<Fahrt> {
    let eingabe: Vec<fahrten::Clip<usize>> = clips
        .iter()
        .enumerate()
        // Duplikate (dieselbe Aufnahme an anderem Ort) nicht doppelt in die Fahrten
        .filter(|(_, c)| c.duplikat_von.is_none())
        .filter_map(|(i, c)| {
            Some(fahrten::Clip { id: i, start_s: c.start_s?, dauer_s: c.analyse.dauer_s.unwrap_or(0.0) })
        })
        .collect();
    fahrten::bilden_mit(&eingabe, max_luecke_s, eingriffe)
        .into_iter()
        .map(|f| {
            let mut spuren: Vec<PerspektivenSpur> = Vec::new();
            for &i in &f.clips {
                let c = &clips[i];
                let teil = Teil {
                    clip: i,
                    start_s: c.start_s.unwrap_or(f.start_s) - f.start_s,
                    dauer_s: c.analyse.dauer_s.unwrap_or(0.0),
                    nur_telemetrie: matches!(c.quelle, crate::Quelle::NurTelemetrie(_)),
                };
                match spuren.iter_mut().find(|s| s.rolle == c.rolle) {
                    Some(s) => s.teile.push(teil),
                    None => spuren.push(PerspektivenSpur { rolle: c.rolle, teile: vec![teil] }),
                }
            }
            for s in &mut spuren {
                s.teile.sort_by(|a, b| {
                    a.start_s.total_cmp(&b.start_s).then_with(|| vergleichen(&clips[a.clip].name, &clips[b.clip].name))
                });
            }
            spuren.sort_by_key(|s| Rolle::ALLE.iter().position(|r| *r == s.rolle));
            let mut gps = Vec::new();
            let mut hud: Vec<HudPunkt> = Vec::new();
            let mut ereignisse = Vec::new();
            let mut gesichert_gemeldet = std::collections::HashSet::new();
            for &i in &f.clips {
                let c = &clips[i];
                let versatz = c.start_s.unwrap_or(f.start_s) - f.start_s;
                if let Some(s) = &c.analyse.spur {
                    gps.extend(s.punkte.iter().filter_map(|p| {
                        Some(GpsPunkt {
                            t_s: versatz + p.t_ms as f64 / 1000.0,
                            lat: p.lat?,
                            lon: p.lon?,
                            kmh: p.kmh,
                            kurs: p.kurs,
                        })
                    }));
                }
                hud.extend(c.analyse.hud.iter().map(|h| HudPunkt { t_s: h.t_s + versatz, ..h.clone() }));
                for e in c.analyse.ereignisse.iter().filter(|e| schwellen.zeigen(&e.art, e.staerke_g)) {
                    let art = match e.art {
                        Art::GSpitze => FahrtEreignisArt::GSpitze { g: e.staerke_g },
                        Art::StarkesBremsen => FahrtEreignisArt::StarkesBremsen { g: e.staerke_g },
                        Art::Ausweichen => FahrtEreignisArt::Ausweichen { g: e.staerke_g },
                    };
                    ereignisse.push(crate::FahrtEreignis { t_s: versatz + e.t_s, art });
                }
                match c.einordnung.sicherung {
                    Sicherung::Gesichert => {
                        let ev = tesla_event(c);
                        // Tesla: ein Ereignis je Ordner, zur Auslösezeit; sonst je Aufnahme am Clipende
                        let schluessel = ev
                            .as_ref()
                            .and_then(|e| e.zeit.clone())
                            .or_else(|| c.aufnahme.clone())
                            .unwrap_or_else(|| c.name.clone());
                        if gesichert_gemeldet.insert(schluessel) {
                            let t = ev
                                .as_ref()
                                .and_then(|e| tesla_zeit(e.zeit.as_deref()?))
                                .map(|z| z - f.start_s)
                                .unwrap_or(versatz + c.analyse.dauer_s.unwrap_or(0.0));
                            ereignisse.push(crate::FahrtEreignis {
                                t_s: t,
                                art: FahrtEreignisArt::Gesichert(c.einordnung.grund.clone()),
                            });
                        }
                    }
                    Sicherung::Parkmodus => {
                        ereignisse.push(crate::FahrtEreignis { t_s: versatz, art: FahrtEreignisArt::Parkmodus })
                    }
                    Sicherung::Ungesichert => {}
                }
            }
            gps.sort_by(|a, b| a.t_s.total_cmp(&b.t_s));
            hud.sort_by(|a, b| a.t_s.total_cmp(&b.t_s));
            ereignisse.sort_by(|a, b| a.t_s.total_cmp(&b.t_s));
            Fahrt {
                start_s: f.start_s,
                dauer_s: f.dauer_s(),
                spuren,
                luecken: f.luecken.iter().map(|(a, b)| (a - f.start_s, b - f.start_s)).collect(),
                gps,
                hud,
                ereignisse,
                zuschnitt: false,
            }
        })
        .collect()
}
