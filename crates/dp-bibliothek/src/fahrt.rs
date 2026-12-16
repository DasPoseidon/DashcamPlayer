use crate::{Clip, Fahrt, HudPunkt};
use dc_analyse::ereignisse::Art;
use dc_analyse::fahrten;
use dc_format::ereignis::{self, Grund, Sicherung, TeslaEreignis};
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
    /// Nur bei einer Sicherung ohne bekannten Zeitpunkt (keine Auslösezeit, kein Foto): die gesicherten Dateien
    /// (von, bis) relativ zur Fahrt. Der Zeitpunkt liegt irgendwo darin; `t_s` ist dann deren Anfang.
    pub bereich: Option<(f64, f64)>,
}

impl FahrtEreignis {
    pub fn neu(t_s: f64, art: FahrtEreignisArt) -> Self {
        FahrtEreignis { t_s, art, bereich: None }
    }
}

fn tesla_zeit(z: &str) -> Option<f64> {
    // „2026-11-28T17:42:09“ → s seit 1970 (Kamerazeit, wie Dateinamen)
    let ziffern: String = z.chars().filter(char::is_ascii_digit).take(14).collect();
    dc_heuristik::aufnahme_zeit(&format!("{ziffern}.mp4")).map(|s| s as f64)
}

/// Gesicherte Dateien, die ohne Lücke aufeinander folgen (höchstens so viele Sekunden dazwischen), gehören zu einer
/// Sicherung – Kameras legen beim Sichern oft mehrere Dateien ab (vor und nach dem Auslösen, je Perspektive).
const LAUF_LUECKE_S: f64 = 3.0;

/// Sicherungen: je eine Liste von Clip-Indizes (aus `ids`) mit gemeinsamem Zeitraum (Beginn, Ende).
fn sicherungen(clips: &[Clip], ids: impl Iterator<Item = usize>) -> Vec<(Vec<usize>, f64, f64)> {
    let mut gesichert: Vec<(usize, f64, f64)> = ids
        .filter(|&i| clips[i].einordnung.sicherung == Sicherung::Gesichert && clips[i].duplikat_von.is_none())
        .filter_map(|i| {
            let c = &clips[i];
            let s = c.start_s?;
            Some((i, s, s + c.analyse.dauer_s.unwrap_or(0.0)))
        })
        .collect();
    gesichert.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut aus: Vec<(Vec<usize>, f64, f64)> = Vec::new();
    for (i, von, bis) in gesichert {
        match aus.last_mut() {
            Some((l, _, ende)) if von <= *ende + LAUF_LUECKE_S => {
                l.push(i);
                *ende = ende.max(bis);
            }
            _ => aus.push((vec![i], von, bis)),
        }
    }
    aus
}

/// Foto beim Sichern: Liegt eines im Zeitraum einer Sicherung, gelten alle ihre Dateien mit offenem Grund als manuell
/// gesichert (nicht nur die, in deren Zeit das Foto fällt).
pub(crate) fn fotos_auswerten(clips: &mut [Clip], fotos: &[i64]) {
    for (laeufe, von, bis) in sicherungen(clips, 0..clips.len()) {
        for i in laeufe {
            ereignis::foto_spricht_fuer_manuell(&mut clips[i].einordnung, von, bis - von, fotos);
        }
    }
}

/// Erstes Foto im Zeitraum (mit Spiel).
fn foto_in(fotos: &[i64], von: f64, bis: f64) -> Option<f64> {
    let (von, bis) = (von - ereignis::FOTO_SPIEL_S, bis + ereignis::FOTO_SPIEL_S);
    let i = fotos.partition_point(|&f| (f as f64) < von);
    fotos.get(i).map(|&f| f as f64).filter(|f| *f <= bis)
}

/// Liegt der Clip in einem Ordner mit einzelnen Aufnahmen ([`crate::Optionen::einzeln`])?
pub(crate) fn ist_einzeln(c: &Clip, einzeln: &[std::path::PathBuf]) -> bool {
    match &c.quelle {
        crate::Quelle::Datei(p) | crate::Quelle::NurTelemetrie(p) => einzeln.iter().any(|o| p.starts_with(o)),
        crate::Quelle::Testbild { .. } => false,
    }
}

pub(crate) fn bilden(
    clips: &[Clip],
    fotos: &[i64],
    optionen: &crate::Optionen,
    verbinden: &std::collections::HashSet<usize>,
    tesla_event: impl Fn(&Clip) -> Option<TeslaEreignis>,
) -> Vec<Fahrt> {
    let (schwellen, eingriffe) = (&optionen.schwellen, &optionen.eingriffe);
    let (mut einzeln, mut verbunden): (Vec<fahrten::Clip<usize>>, Vec<fahrten::Clip<usize>>) = (Vec::new(), Vec::new());
    for (i, c) in clips.iter().enumerate() {
        // Duplikate (dieselbe Aufnahme an anderem Ort) nicht doppelt in die Fahrten
        let Some(start_s) = c.start_s.filter(|_| c.duplikat_von.is_none()) else { continue };
        let clip = fahrten::Clip { id: i, start_s, dauer_s: c.analyse.dauer_s.unwrap_or(0.0) };
        // `verbinden`: einzelne Aufnahme, an die ergänzte Dateien anschließen – gehört zur ganzen Fahrt
        if ist_einzeln(c, &optionen.einzeln) && !verbinden.contains(&i) {
            einzeln.push(clip)
        } else {
            verbunden.push(clip)
        }
    }
    let mut gruppen = fahrten::bilden_mit(&verbunden, optionen.max_luecke_s, eingriffe);
    // Einzelne Aufnahmen: nur was lückenlos folgt (eine Sicherung über mehrere Dateien), nicht über Pausen
    gruppen.extend(fahrten::bilden_mit(&einzeln, LAUF_LUECKE_S, eingriffe));
    gruppen.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    gruppen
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
                    ereignisse.push(crate::FahrtEreignis::neu(versatz + e.t_s, art));
                }
                if c.einordnung.sicherung == Sicherung::Parkmodus {
                    ereignisse.push(crate::FahrtEreignis::neu(versatz, FahrtEreignisArt::Parkmodus))
                }
            }
            // Ein Ereignis je Sicherung (mehrere Dateien ohne Lücke): zur Auslösezeit laut Tesla, sonst zur Zeit des
            // Fotos beim Sichern. Sonst ist der Zeitpunkt unbekannt: dann gilt der ganze gesicherte Bereich, statt
            // eine Stelle zu raten.
            for (laeufe, von, bis) in sicherungen(clips, f.clips.iter().copied()) {
                let tesla = laeufe.iter().find_map(|&i| tesla_zeit(tesla_event(&clips[i])?.zeit.as_deref()?));
                let bekannt = tesla.or_else(|| foto_in(fotos, von, bis));
                let gruende: Vec<&Grund> = laeufe.iter().filter_map(|&i| clips[i].einordnung.grund.as_ref()).collect();
                let grund = gruende.iter().find(|g| ***g == Grund::Manuell).or(gruende.first()).map(|g| (*g).clone());
                ereignisse.push(crate::FahrtEreignis {
                    t_s: bekannt.unwrap_or(von) - f.start_s,
                    art: FahrtEreignisArt::Gesichert(grund),
                    bereich: bekannt.is_none().then_some((von - f.start_s, bis - f.start_s)),
                });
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
