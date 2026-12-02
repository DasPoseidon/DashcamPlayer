//! Ortsabfragen über alle Fahrten: „Was war hier?“ (Lastenheft L-9).

use crate::{Bibliothek, GpsPunkt};

const ERDRADIUS_M: f64 = 6_371_000.0;

/// Eine Durchfahrt an einem Ort.
#[derive(Debug, Clone, PartialEq)]
pub struct Durchfahrt {
    /// Index der Fahrt in `Bibliothek::fahrten`.
    pub fahrt: usize,
    /// Zeitpunkt der größten Annäherung (s ab Fahrtbeginn).
    pub t_s: f64,
    /// Kamerazeit dieses Zeitpunkts (s seit 1970).
    pub zeit_s: f64,
    /// Kleinster Abstand zum Ort (m).
    pub abstand_m: f64,
    /// Fahrtrichtung in Grad (0 = Nord, 90 = Ost).
    pub richtung: Option<f64>,
    pub kmh: Option<f64>,
}

/// Punkt in Metern relativ zu (`lat0`, `lon0`) – genau genug für Abstände bis einige Kilometer.
fn lokal(lat0: f64, lon0: f64, lat: f64, lon: f64) -> (f64, f64) {
    let x = (lon - lon0).to_radians() * lat0.to_radians().cos() * ERDRADIUS_M;
    let y = (lat - lat0).to_radians() * ERDRADIUS_M;
    (x, y)
}

/// Richtung von `a` nach `b` in Grad (0 = Nord, im Uhrzeigersinn).
pub fn richtung(a: (f64, f64), b: (f64, f64)) -> Option<f64> {
    let (x, y) = lokal(a.0, a.1, b.0, b.1);
    (x.hypot(y) > 0.5).then(|| x.atan2(y).to_degrees().rem_euclid(360.0))
}

/// Größte Annäherung eines Abschnitts `a`–`b` an den Ursprung: (Anteil 0..1 auf dem Abschnitt, Abstand in m).
fn naechster(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let f = if l2 > 0.0 { (-(a.0 * dx + a.1 * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (x, y) = (a.0 + f * dx, a.1 + f * dy);
    (f, x.hypot(y))
}

/// Durchfahrten einer Spur im Radius um (`lat`, `lon`): je zusammenhängender Annäherung eine.
pub fn durchfahrten_spur(
    gps: &[GpsPunkt],
    lat: f64,
    lon: f64,
    radius_m: f64,
) -> Vec<(f64, f64, Option<f64>, Option<f64>)> {
    let mut aus = Vec::new();
    // aktuelle Annäherung: (t, abstand, richtung, kmh)
    let mut beste: Option<(f64, f64, Option<f64>, Option<f64>)> = None;
    for w in gps.windows(2) {
        let (a, b) = (lokal(lat, lon, w[0].lat, w[0].lon), lokal(lat, lon, w[1].lat, w[1].lon));
        let (f, d) = naechster(a, b);
        if d <= radius_m {
            let t = w[0].t_s + f * (w[1].t_s - w[0].t_s);
            let kmh = match (w[0].kmh, w[1].kmh) {
                (Some(x), Some(y)) => Some(x + f * (y - x)),
                (x, y) => x.or(y),
            };
            let r = richtung((w[0].lat, w[0].lon), (w[1].lat, w[1].lon));
            if beste.is_none_or(|(_, bd, ..)| d < bd) {
                beste = Some((t, d, r, kmh));
            }
        } else if let Some(b) = beste.take() {
            aus.push(b);
        }
    }
    aus.extend(beste);
    aus
}

/// Alle Durchfahrten aller Fahrten im Radius, neueste zuerst.
pub fn was_war_hier(bib: &Bibliothek, lat: f64, lon: f64, radius_m: f64) -> Vec<Durchfahrt> {
    let mut v: Vec<Durchfahrt> = bib
        .fahrten
        .iter()
        .enumerate()
        .flat_map(|(i, f)| {
            durchfahrten_spur(&f.gps, lat, lon, radius_m).into_iter().map(move |(t, d, r, kmh)| Durchfahrt {
                fahrt: i,
                t_s: t,
                zeit_s: f.start_s + t,
                abstand_m: d,
                richtung: r,
                kmh,
            })
        })
        .collect();
    v.sort_by(|a, b| b.zeit_s.total_cmp(&a.zeit_s));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spur entlang einer Linie, 1 Punkt je Sekunde; Schritt in Grad.
    fn linie(lat: f64, lon: f64, dlat: f64, dlon: f64, n: usize) -> Vec<GpsPunkt> {
        (0..n)
            .map(|i| GpsPunkt {
                t_s: i as f64,
                lat: lat + dlat * i as f64,
                lon: lon + dlon * i as f64,
                kmh: Some(50.0),
                kurs: None,
            })
            .collect()
    }

    #[test]
    fn richtungen() {
        let r = |b: (f64, f64)| richtung((51.0, 7.0), b).unwrap().round();
        assert_eq!(r((51.001, 7.0)), 0.0);
        assert_eq!(r((51.0, 7.001)), 90.0);
        assert_eq!(r((50.999, 7.0)), 180.0);
        assert_eq!(r((51.0, 6.999)), 270.0);
        assert!(richtung((51.0, 7.0), (51.0, 7.0)).is_none());
    }

    #[test]
    fn eine_durchfahrt_nach_norden() {
        // nach Norden, ~14 m je Sekunde, durch den Ort bei Sekunde 10
        let g = linie(51.0 - 10.0 * 0.000125, 7.0, 0.000125, 0.0, 21);
        let d = durchfahrten_spur(&g, 51.0, 7.0, 50.0);
        assert_eq!(d.len(), 1);
        let (t, abstand, r, kmh) = d[0];
        assert!((t - 10.0).abs() < 1e-6 && abstand < 0.01, "{t} {abstand}");
        assert_eq!(r.map(f64::round), Some(0.0));
        assert_eq!(kmh, Some(50.0));
        // Ort 40 m östlich der Spur: noch im Radius 50 m, nicht in 30 m
        let ost = 7.0 + 40.0 / (ERDRADIUS_M * 51f64.to_radians().cos()) * 180.0 / std::f64::consts::PI;
        assert_eq!(durchfahrten_spur(&g, 51.0, ost, 50.0).len(), 1);
        assert!(durchfahrten_spur(&g, 51.0, ost, 30.0).is_empty());
    }

    #[test]
    fn hin_und_zurueck_sind_zwei() {
        let mut g = linie(50.999, 7.0, 0.0001, 0.0, 21);
        let zurueck = linie(51.001, 7.0, -0.0001, 0.0, 21);
        g.extend(zurueck.into_iter().map(|p| GpsPunkt { t_s: p.t_s + 100.0, ..p }));
        let d = durchfahrten_spur(&g, 51.0, 7.0, 30.0);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].2.map(f64::round), Some(0.0));
        assert_eq!(d[1].2.map(f64::round), Some(180.0));
    }

    #[test]
    fn ueber_alle_fahrten_neueste_zuerst() {
        let mut bib = crate::demo();
        let mut zweite = bib.fahrten[0].clone();
        zweite.start_s += 86_400.0;
        bib.fahrten.push(zweite);
        let p = bib.fahrten[0].gps[10];
        let d = was_war_hier(&bib, p.lat, p.lon, 20.0);
        assert!(d.len() >= 2);
        assert_eq!(d[0].fahrt, 1, "neueste zuerst");
        assert!(d.iter().all(|x| x.abstand_m <= 20.0));
        assert!(was_war_hier(&bib, 0.0, 0.0, 100.0).is_empty());
    }
}
