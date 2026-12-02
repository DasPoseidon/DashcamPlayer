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

    /// Zeitdifferenz an der Stelle von A zur Zeit `t_a`: positiv = B hat für dieselbe Strecke länger gebraucht.
    pub fn unterschied(&self, t_a: f64) -> Option<f64> {
        Some((self.zeit_b(t_a)? - self.b0) - (t_a - self.a0))
    }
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
}
