//! Zwei Durchfahrten derselben Strecke **ortsgleich** abgleichen (Lastenheft L-10): Statt der Uhrzeit zählt die
//! zurückgelegte Strecke ab einem gemeinsamen Bezugspunkt. Zu jeder Zeit der ersten Fahrt gibt es die Zeit der
//! zweiten, zu der sie an derselben Stelle war, und die Zeitdifferenz.

use crate::GpsPunkt;

const ERDRADIUS_M: f64 = 6_371_000.0;

fn abstand_m(a: &GpsPunkt, b: &GpsPunkt) -> f64 {
    let k = ((a.lat + b.lat) / 2.0).to_radians().cos();
    let dx = (b.lon - a.lon).to_radians() * k * ERDRADIUS_M;
    let dy = (b.lat - a.lat).to_radians() * ERDRADIUS_M;
    dx.hypot(dy)
}

/// Zurückgelegte Strecke über der Zeit einer Spur.
#[derive(Debug, Clone, PartialEq)]
pub struct Streckenzeit {
    /// (Zeit s, Strecke m), Strecke nicht fallend.
    punkte: Vec<(f64, f64)>,
}

impl Streckenzeit {
    pub fn neu(gps: &[GpsPunkt]) -> Self {
        let mut s = 0.0;
        let mut punkte = Vec::with_capacity(gps.len());
        for (i, p) in gps.iter().enumerate() {
            if i > 0 {
                s += abstand_m(&gps[i - 1], p);
            }
            punkte.push((p.t_s, s));
        }
        Self { punkte }
    }

    /// Strecke zur Zeit `t` (linear zwischen Punkten); außerhalb der Spur `None`.
    pub fn strecke(&self, t: f64) -> Option<f64> {
        let i = self.punkte.partition_point(|p| p.0 <= t);
        match (i.checked_sub(1).map(|j| self.punkte[j]), self.punkte.get(i)) {
            (Some(a), Some(b)) if b.0 > a.0 => Some(a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0)),
            (Some(a), None) if (t - a.0).abs() < 1e-9 => Some(a.1),
            (Some(a), _) if i < self.punkte.len() => Some(a.1),
            _ => None,
        }
    }

    /// Erste Zeit, zu der die Strecke `s` erreicht ist; hinter dem Ende `None`.
    pub fn zeit(&self, s: f64) -> Option<f64> {
        let i = self.punkte.partition_point(|p| p.1 < s);
        let b = *self.punkte.get(i)?;
        match i.checked_sub(1).map(|j| self.punkte[j]) {
            Some(a) if b.1 > a.1 => Some(a.0 + (b.0 - a.0) * (s - a.1) / (b.1 - a.1)),
            _ => Some(b.0),
        }
    }
}

/// Abgleich zweier Fahrten an einem gemeinsamen Bezugspunkt (Zeit `a0` in A, `b0` in B – z. B. die größte
/// Annäherung beider an einen Ort aus „Was war hier?“).
#[derive(Debug, Clone, PartialEq)]
pub struct Vergleich {
    a: Streckenzeit,
    b: Streckenzeit,
    pub a0: f64,
    pub b0: f64,
    sa0: f64,
    sb0: f64,
}

impl Vergleich {
    pub fn neu(gps_a: &[GpsPunkt], a0: f64, gps_b: &[GpsPunkt], b0: f64) -> Option<Self> {
        let (a, b) = (Streckenzeit::neu(gps_a), Streckenzeit::neu(gps_b));
        let (sa0, sb0) = (a.strecke(a0)?, b.strecke(b0)?);
        Some(Self { a, b, a0, b0, sa0, sb0 })
    }

    /// Zeit in B, zu der B dort war, wo A zur Zeit `t_a` ist.
    pub fn zeit_b(&self, t_a: f64) -> Option<f64> {
        let s = self.a.strecke(t_a)? - self.sa0;
        self.b.zeit(self.sb0 + s)
    }

    /// Strecke von A seit dem Bezugspunkt (m, vorher negativ).
    pub fn strecke(&self, t_a: f64) -> Option<f64> {
        Some(self.a.strecke(t_a)? - self.sa0)
    }

    /// Zeit in A, zu der A die Strecke `s` (m ab dem Bezugspunkt) erreicht – für Klicks ins Diagramm.
    pub fn zeit_a(&self, s: f64) -> Option<f64> {
        self.a.zeit(self.sa0 + s)
    }

    /// Zeitdifferenz an der Stelle von A zur Zeit `t_a`: positiv = B hat für dieselbe Strecke länger gebraucht.
    pub fn unterschied(&self, t_a: f64) -> Option<f64> {
        Some((self.zeit_b(t_a)? - self.b0) - (t_a - self.a0))
    }
}

/// Höchstens so viele Punkte je Kurve im Tempo-Diagramm.
const DIAGRAMM_PUNKTE: usize = 1500;

/// Tempo über der Strecke ab dem Bezugspunkt zur Zeit `t0`: (m, km/h), m vor dem Bezugspunkt negativ (L-10.2).
/// Tempo aus der Spur, sonst aus Strecke und Zeit der Nachbarpunkte; ausgedünnt auf höchstens 1500 Punkte.
pub fn tempo_ueber_strecke(gps: &[GpsPunkt], t0: f64) -> Vec<(f64, f64)> {
    let st = Streckenzeit::neu(gps);
    let Some(s0) = st.strecke(t0) else { return Vec::new() };
    let schritt = gps.len().div_ceil(DIAGRAMM_PUNKTE).max(1);
    (0..gps.len())
        .step_by(schritt)
        .filter_map(|i| {
            let (_, s) = st.punkte[i];
            let kmh = gps[i].kmh.or_else(|| {
                let (a, b) = (st.punkte[i.saturating_sub(1)], st.punkte[(i + 1).min(gps.len() - 1)]);
                (b.0 > a.0).then(|| (b.1 - a.1) / (b.0 - a.0) * 3.6)
            })?;
            Some((s - s0, kmh))
        })
        .collect()
}

/// Fahrtrichtung am Punkt `i` in Grad (0 = Nord, 90 = Ost) aus den Nachbarpunkten; ohne Bewegung `None`.
fn richtung(gps: &[GpsPunkt], i: usize) -> Option<f64> {
    let (a, b) = (&gps[i.saturating_sub(1)], &gps[(i + 1).min(gps.len() - 1)]);
    let k = ((a.lat + b.lat) / 2.0).to_radians().cos();
    let (dx, dy) = ((b.lon - a.lon) * k, b.lat - a.lat);
    if dx.hypot(dy) < 1e-7 {
        return None;
    }
    Some(dx.atan2(dy).to_degrees().rem_euclid(360.0))
}

/// Richtungen gelten als gleich, wenn sie weniger als 60° auseinander liegen; unbekannt zählt als gleich.
fn gleiche_richtung(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let d = (a - b).rem_euclid(360.0);
            d.min(360.0 - d) < 60.0
        }
        _ => true,
    }
}

/// Erste Stelle von A, an der B in gleicher Richtung höchstens `max_m` entfernt vorbeifährt – der Bezugspunkt für
/// zwei markierte Fahrten (L-10.3). Ergebnis: (Zeit in A, Zeit in B), jeweils s ab Fahrtbeginn.
pub fn gemeinsamer_punkt(a: &[GpsPunkt], b: &[GpsPunkt], max_m: f64) -> Option<(f64, f64)> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    // Raster mit Zellen von etwa `max_m`: nur die Nachbarzellen absuchen
    let zelle_lat = max_m / ERDRADIUS_M.to_radians();
    let zelle_lon = zelle_lat / a[0].lat.to_radians().cos().max(0.01);
    let schluessel = |p: &GpsPunkt| ((p.lat / zelle_lat).floor() as i64, (p.lon / zelle_lon).floor() as i64);
    let mut raster: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    for (j, p) in b.iter().enumerate() {
        raster.entry(schluessel(p)).or_default().push(j);
    }
    for (i, p) in a.iter().enumerate() {
        let (zy, zx) = schluessel(p);
        let ra = richtung(a, i);
        let mut beste: Option<(f64, usize)> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                for &j in raster.get(&(zy + dy, zx + dx)).into_iter().flatten() {
                    let d = abstand_m(p, &b[j]);
                    if d <= max_m && gleiche_richtung(ra, richtung(b, j)) && beste.is_none_or(|(bd, _)| d < bd) {
                        beste = Some((d, j));
                    }
                }
            }
        }
        if let Some((_, j)) = beste {
            return Some((p.t_s, b[j].t_s));
        }
    }
    None
}

/// Stelle von B, die dem Punkt `t_a` von A am nächsten kommt (in gleicher Richtung, höchstens `max_m`): Zeit in B.
pub fn naechste_stelle(a: &[GpsPunkt], t_a: f64, b: &[GpsPunkt], max_m: f64) -> Option<f64> {
    let i = a.partition_point(|p| p.t_s < t_a).min(a.len().checked_sub(1)?);
    let ra = richtung(a, i);
    b.iter()
        .enumerate()
        .map(|(j, q)| (abstand_m(&a[i], q), j))
        .filter(|&(d, j)| d <= max_m && gleiche_richtung(ra, richtung(b, j)))
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, j)| b[j].t_s)
}

/// Bezugspunkte für mehrere Fahrten über dieselbe Strecke (L-10.3): Die erste ist der Maßstab; je weitere die
/// Stelle, an der sie dort war, wo die erste am spätesten gemeinsamen Anfang ist. Ergebnis je Fahrt die Zeit (s ab
/// Fahrtbeginn) oder `None`, wenn sie die Strecke der ersten nicht fährt.
pub fn bezugspunkte(fahrten: &[&[GpsPunkt]], max_m: f64) -> Vec<Option<f64>> {
    let Some((a, rest)) = fahrten.split_first() else { return Vec::new() };
    let anfaenge: Vec<Option<f64>> = rest.iter().map(|b| gemeinsamer_punkt(a, b, max_m).map(|(ta, _)| ta)).collect();
    let Some(t_a) = anfaenge.iter().flatten().copied().reduce(f64::max) else {
        return std::iter::once(None).chain(rest.iter().map(|_| None)).collect();
    };
    std::iter::once(Some(t_a))
        .chain(rest.iter().zip(&anfaenge).map(|(b, an)| an.and(naechste_stelle(a, t_a, b, max_m))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nach Norden mit `v` m/s, 1 Punkt je Sekunde, `n` Punkte.
    fn fahrt(v: f64, n: usize) -> Vec<GpsPunkt> {
        let grad_je_m = 1.0 / (ERDRADIUS_M.to_radians());
        (0..n)
            .map(|i| GpsPunkt {
                t_s: i as f64,
                lat: 51.0 + i as f64 * v * grad_je_m,
                lon: 7.0,
                kmh: Some(v * 3.6),
                kurs: None,
            })
            .collect()
    }

    /// Wie [`fahrt`], aber erst `vorlauf` s Anfahrt von Westen (eigener Weg), dann die gemeinsame Strecke.
    fn mit_anfahrt(v: f64, n: usize, vorlauf: usize) -> Vec<GpsPunkt> {
        let anfahrt = (0..vorlauf).map(|i| GpsPunkt {
            t_s: i as f64,
            lat: 51.0,
            lon: 7.0 - (vorlauf - i) as f64 * 0.0003,
            kmh: None,
            kurs: None,
        });
        anfahrt.chain(fahrt(v, n).into_iter().map(|p| GpsPunkt { t_s: p.t_s + vorlauf as f64, ..p })).collect()
    }

    #[test]
    fn bezugspunkt_markierter_fahrten() {
        // A fährt gleich auf der Strecke; B kommt nach 30 s Anfahrt von woanders dazu; C fährt die Gegenrichtung
        let a = fahrt(20.0, 60);
        let b = mit_anfahrt(10.0, 60, 30);
        let gegen: Vec<GpsPunkt> =
            fahrt(20.0, 60).into_iter().rev().enumerate().map(|(i, p)| GpsPunkt { t_s: i as f64, ..p }).collect();
        let (ta, tb) = gemeinsamer_punkt(&a, &b, 30.0).unwrap();
        assert!(ta <= 1.0, "A ist von Anfang an auf der Strecke: {ta}");
        assert!((tb - 30.0).abs() <= 1.0, "B ab dem Ende der Anfahrt: {tb}");
        assert!(gemeinsamer_punkt(&a, &gegen, 30.0).is_none(), "Gegenrichtung zählt nicht");
        let r = bezugspunkte(&[&a, &b, &gegen], 30.0);
        assert_eq!(r.len(), 3);
        assert!(r[2].is_none());
        let (ra, rb) = (r[0].unwrap(), r[1].unwrap());
        assert!((rb - 30.0 - ra * 2.0).abs() <= 1.5, "B dort, wo A ist: {ra} {rb}");
        // weit weg: nichts gemeinsam
        let fern: Vec<GpsPunkt> = fahrt(20.0, 10).into_iter().map(|p| GpsPunkt { lon: 9.0, ..p }).collect();
        assert_eq!(bezugspunkte(&[&a, &fern], 30.0), [None, None]);
    }

    #[test]
    fn strecke_und_zeit() {
        let s = Streckenzeit::neu(&fahrt(20.0, 11));
        assert!((s.strecke(5.0).unwrap() - 100.0).abs() < 0.01);
        assert!((s.strecke(5.5).unwrap() - 110.0).abs() < 0.01);
        assert!((s.zeit(150.0).unwrap() - 7.5).abs() < 0.001);
        assert!(s.zeit(10_000.0).is_none());
        assert!(s.strecke(-1.0).is_none() && s.strecke(20.0).is_none());
    }

    #[test]
    fn langsamere_zweite_fahrt() {
        // A mit 20 m/s, B mit 10 m/s; Bezugspunkt: A bei 2 s (40 m), B bei 4 s (40 m)
        let v = Vergleich::neu(&fahrt(20.0, 21), 2.0, &fahrt(10.0, 41), 4.0).unwrap();
        // A 5 s später (100 m weiter) → B 10 s später
        assert!((v.zeit_b(7.0).unwrap() - 14.0).abs() < 0.01);
        assert!((v.unterschied(7.0).unwrap() - 5.0).abs() < 0.01);
        assert!(v.unterschied(2.0).unwrap().abs() < 0.01);
        // vor dem Bezugspunkt: B war früher dort
        assert!((v.zeit_b(1.0).unwrap() - 2.0).abs() < 0.01);
    }

    #[test]
    fn tempo_ueber_der_strecke() {
        // 10 m/s geradeaus nach Norden, Tempo nicht in der Spur
        let gps: Vec<GpsPunkt> = (0..21)
            .map(|i| GpsPunkt {
                t_s: i as f64,
                lat: 48.0 + i as f64 * 10.0 / 111_195.0,
                lon: 9.0,
                ..Default::default()
            })
            .collect();
        let v = tempo_ueber_strecke(&gps, 5.0);
        assert_eq!(v.len(), 21);
        assert!((v[0].0 + 50.0).abs() < 0.5 && (v[20].0 - 150.0).abs() < 0.5);
        assert!(v.iter().all(|(_, kmh)| (kmh - 36.0).abs() < 0.2));
        // Tempo aus der Spur geht vor
        let mit: Vec<GpsPunkt> = gps.iter().map(|p| GpsPunkt { kmh: Some(30.0), ..*p }).collect();
        assert_eq!(tempo_ueber_strecke(&mit, 0.0)[3].1, 30.0);
        let v = Vergleich::neu(&gps, 5.0, &gps, 2.0).unwrap();
        assert!((v.zeit_a(100.0).unwrap() - 15.0).abs() < 0.01);
    }
}
