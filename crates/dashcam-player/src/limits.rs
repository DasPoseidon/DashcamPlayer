//! Gefahren vs. erlaubt im Player (L-11): Tempolimits für die gewählte Fahrt laden (Netz nur nach Zustimmung,
//! oder aus einer Datei), der Strecke zuordnen, Überschreitungen finden.

use dc_tempolimit::{Limit, Strasse, Ueberschreitung, aus_overpass, ueberschreitungen, zuordnen};
use dp_bibliothek::Fahrt;
use std::path::Path;

/// Kürzere Überschreitungen zählen nicht (s) – GPS-Rauschen, kurzes Überholen.
pub const MIN_DAUER_S: f64 = 3.0;

pub enum Zustand {
    Laedt(usize, usize),
    /// `fehlend`: Kartenzellen, die nicht geladen werden konnten (Overpass überlastet).
    Fertig {
        limits: Vec<Option<Limit>>,
        ueber: Vec<Ueberschreitung>,
        toleranz: f64,
        fehlend: usize,
        /// Der Dienst antwortete gar nicht (keine Verbindung) – nicht „überlastet“.
        ohne_antwort: bool,
    },
    Fehler(String),
}

pub struct Limits {
    /// Für welche Fahrt (Beginn, Kamerazeit).
    pub fahrt_start: f64,
    pub zustand: Zustand,
    #[cfg(feature = "online-karte")]
    abruf: Option<dc_tempolimit::Abruf>,
    strassen: Vec<Strasse>,
}

fn fertig(fahrt: &Fahrt, strassen: &[Strasse], toleranz: f64, fehlend: usize, ohne_antwort: bool) -> Zustand {
    let gps = punkte(&fahrt.gps);
    let limits = zuordnen(&gps, strassen);
    let ueber = ueberschreitungen(&gps, &limits, toleranz, MIN_DAUER_S);
    Zustand::Fertig { limits, ueber, toleranz, fehlend, ohne_antwort }
}

impl Limits {
    /// Aus einer gespeicherten Overpass-Antwort (Tests, Desktop-Agent ohne Netz).
    pub fn aus_datei(fahrt: &Fahrt, pfad: &Path, toleranz: f64) -> Self {
        let mut l = Self::leer(fahrt);
        match std::fs::read_to_string(pfad).map_err(|e| e.to_string()).and_then(|t| aus_overpass(&t)) {
            Ok(s) => {
                l.zustand = fertig(fahrt, &s, toleranz, 0, false);
                l.strassen = s;
            }
            Err(e) => l.zustand = Zustand::Fehler(format!("{}: {e}", pfad.display())),
        }
        l
    }

    fn leer(fahrt: &Fahrt) -> Self {
        Self {
            fahrt_start: fahrt.start_s,
            zustand: Zustand::Laedt(0, 0),
            #[cfg(feature = "online-karte")]
            abruf: None,
            strassen: Vec::new(),
        }
    }

    /// Aus dem Netz (Overpass), im Hintergrund – nur aufrufen, wenn der Nutzer zugestimmt hat.
    #[cfg(feature = "online-karte")]
    pub fn abrufen(fahrt: &Fahrt, ctx: &egui::Context) -> Self {
        let mut l = Self::leer(fahrt);
        let speicher = crate::pfade::cache().map(|d| d.join("tempolimits"));
        let ctx = ctx.clone();
        let ua =
            concat!("DashcamPlayer/", env!("CARGO_PKG_VERSION"), " (+https://github.com/DasPoseidon/DashcamPlayer)");
        l.abruf = Some(dc_tempolimit::Abruf::starten(&punkte(&fahrt.gps), speicher, ua, move || ctx.request_repaint()));
        l
    }

    /// Rückmeldungen abholen; bei geänderter Toleranz neu auswerten.
    pub fn pruefen(&mut self, fahrt: &Fahrt, toleranz: f64) {
        #[cfg(feature = "online-karte")]
        if let Some(a) = &self.abruf {
            while let Ok(m) = a.rx.try_recv() {
                match m {
                    dc_tempolimit::Meldung::Fortschritt(n, g) => self.zustand = Zustand::Laedt(n, g),
                    dc_tempolimit::Meldung::Fertig(s, fehlend, ohne_antwort) => {
                        self.zustand = fertig(fahrt, &s, toleranz, fehlend, ohne_antwort);
                        self.strassen = s;
                    }
                    dc_tempolimit::Meldung::Fehler(e) => self.zustand = Zustand::Fehler(e),
                }
            }
        }
        if let Zustand::Fertig { toleranz: t, fehlend, ohne_antwort, .. } = &self.zustand
            && *t != toleranz
        {
            self.zustand = fertig(fahrt, &self.strassen, toleranz, *fehlend, *ohne_antwort);
        }
    }

    /// Limit zur Zeit `t` (am nächsten GPS-Punkt davor).
    pub fn bei(&self, fahrt: &Fahrt, t: f64) -> Option<Limit> {
        let Zustand::Fertig { limits, .. } = &self.zustand else { return None };
        let i = fahrt.gps.partition_point(|p| p.t_s <= t).checked_sub(1)?;
        limits.get(i).copied().flatten()
    }

    /// Erlaubtes Tempo je GPS-Punkt (s ab Fahrtbeginn, km/h; unbekannt oder unbegrenzt: `None`) – Linie im
    /// Tempodiagramm (L-11.1).
    pub fn verlauf(&self, fahrt: &Fahrt) -> Vec<(f64, Option<f64>)> {
        let Zustand::Fertig { limits, .. } = &self.zustand else { return Vec::new() };
        fahrt.gps.iter().zip(limits).map(|(p, l)| (p.t_s, l.map(|l| l.kmh()).filter(|v| v.is_finite()))).collect()
    }

    pub fn ueber(&self) -> &[Ueberschreitung] {
        match &self.zustand {
            Zustand::Fertig { ueber, .. } => ueber,
            _ => &[],
        }
    }

    /// Anteil der GPS-Punkte mit bekanntem Limit (0–1).
    pub fn abdeckung(&self) -> Option<f64> {
        let Zustand::Fertig { limits, .. } = &self.zustand else { return None };
        (!limits.is_empty()).then(|| limits.iter().filter(|l| l.is_some()).count() as f64 / limits.len() as f64)
    }
}

/// GPS-Punkte der Fahrt für dc-tempolimit (Zeit, Position, Tempo).
pub fn punkte(gps: &[dp_bibliothek::GpsPunkt]) -> Vec<dc_tempolimit::GpsPunkt> {
    gps.iter().map(|p| dc_tempolimit::GpsPunkt { t_s: p.t_s, lat: p.lat, lon: p.lon, kmh: p.kmh }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_mit_testdatei() {
        let f = dp_bibliothek::demo().fahrten.remove(0);
        let pfad = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/tempolimits_demo.json");
        let l = Limits::aus_datei(&f, &pfad, 5.0);
        assert!(l.abdeckung().unwrap() > 0.95, "{:?}", l.abdeckung());
        // erste Hälfte 50, zweite Hälfte Landstraße (100)
        assert_eq!(l.bei(&f, 10.0), Some(Limit::Kmh(50.0)));
        assert_eq!(l.bei(&f, f.dauer_s * 0.75), Some(Limit::Kmh(100.0)));
        // Demo fährt bis 80 km/h: in der 50er-Hälfte zu schnell, auf der Landstraße nicht
        assert!(!l.ueber().is_empty());
        assert!(l.ueber().iter().all(|u| u.limit_kmh == 50.0 && u.bis_s <= f.dauer_s / 2.0 + 1.0));
    }
}
