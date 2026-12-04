//! Zwei Durchfahrten derselben Strecke **ortsgleich** abgleichen (Lastenheft L-10): Ab einem gemeinsamen
//! Bezugspunkt sucht der Abgleich zu jedem Punkt der ersten Fahrt die nächstgelegene Stelle der zweiten (gleiche
//! Richtung, nur vorwärts). So laufen Fehler der aufsummierten Strecke (GPS-Rauschen, Sprünge, Zittern im Stand)
//! nicht auf; wo sich die Wege trennen, gibt es keine Zeit der zweiten Fahrt. Zu jeder Zeit der ersten Fahrt gibt es
//! so die Zeit der zweiten, zu der sie an derselben Stelle war, und die Zeitdifferenz.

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

/// So weit (m) darf B neben A liegen, damit die Stelle als dieselbe gilt.
const GLEICHE_STELLE_M: f64 = 60.0;
/// Zwischen zwei abgeglichenen Punkten von A höchstens so viele Sekunden – größere Abstände sind Trennungen.
const LUECKE_S: f64 = 15.0;
/// So viele Punkte von B prüft der Abgleich je Punkt von A höchstens (lange Halte mit vielen Punkten).
const MAX_SUCHE: usize = 20_000;

/// Abgleich zweier Fahrten an einem gemeinsamen Bezugspunkt (Zeit `a0` in A, `b0` in B – z. B. die größte
/// Annäherung beider an einen Ort aus „Was war hier?“).
#[derive(Debug, Clone, PartialEq)]
pub struct Vergleich {
    a: Streckenzeit,
    pub a0: f64,
    pub b0: f64,
    sa0: f64,
    /// Abgeglichene Zeiten (A, B), in beiden steigend.
    paare: Vec<(f64, f64)>,
}

/// Punkt `q` auf die Strecke `a`–`b` projizieren: (Abstand m, Anteil 0…1).
fn projektion(q: &GpsPunkt, a: &GpsPunkt, b: &GpsPunkt) -> (f64, f64) {
    let k = q.lat.to_radians().cos();
    let xy =
        |p: &GpsPunkt| ((p.lon - q.lon).to_radians() * k * ERDRADIUS_M, (p.lat - q.lat).to_radians() * ERDRADIUS_M);
    let ((ax, ay), (bx, by)) = (xy(a), xy(b));
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let u = if l2 > 1e-9 { (-(ax * dx + ay * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    ((ax + u * dx).hypot(ay + u * dy), u)
}

/// Ortsgleicher Abgleich ab (i0, j0) in eine Richtung (`vor`: vorwärts, sonst rückwärts): Zeitpaare (A, B).
fn abgleichen(a: &[GpsPunkt], b: &[GpsPunkt], i0: usize, j0: usize, vor: bool) -> Vec<(f64, f64)> {
    let mut paare = Vec::new();
    let mut j = j0;
    let mut seit_treffer_m = 0.0;
    let schritte: Box<dyn Iterator<Item = usize>> = if vor { Box::new(i0..a.len()) } else { Box::new((0..=i0).rev()) };
    let mut vorher: Option<usize> = None;
    for i in schritte {
        if let Some(v) = vorher {
            seit_treffer_m += abstand_m(&a[v], &a[i]);
        }
        vorher = Some(i);
        // Suchfenster in B: Luftlinie vom letzten Treffer, so weit wie A seither gefahren ist, mindestens 300 m (die
        // aufsummierte Strecke taugt nicht – Zittern im Stand bläht sie auf); höchstens MAX_SUCHE Punkte
        let fenster = 300.0 + 2.0 * seit_treffer_m;
        let start = b[j];
        let ra = richtung(a, i);
        let mut beste: Option<(f64, f64)> = None;
        let mut k = j;
        for _ in 0..MAX_SUCHE {
            // Strecke k–(k±1) von B
            let n = if vor { k + 1 } else { k.wrapping_sub(1) };
            let Some(q) = b.get(n) else { break };
            if abstand_m(&start, q) > fenster {
                break;
            }
            let (d, u) = projektion(&a[i], &b[k], q);
            if d <= GLEICHE_STELLE_M && gleiche_richtung(ra, richtung(b, k)) && beste.is_none_or(|(bd, _)| d < bd) {
                let t = b[k].t_s + (q.t_s - b[k].t_s) * u;
                beste = Some((d, t));
                j = if u > 0.5 { n } else { k };
            }
            k = n;
        }
        if let Some((_, t)) = beste {
            // B darf nicht zurücklaufen
            if paare.last().is_none_or(|&(_, tb): &(f64, f64)| if vor { t >= tb } else { t <= tb }) {
                paare.push((a[i].t_s, t));
                seit_treffer_m = 0.0;
            }
        }
    }
    if !vor {
        paare.reverse();
    }
    paare
}

impl Vergleich {
    pub fn neu(gps_a: &[GpsPunkt], a0: f64, gps_b: &[GpsPunkt], b0: f64) -> Option<Self> {
        let a = Streckenzeit::neu(gps_a);
        let sa0 = a.strecke(a0)?;
        Streckenzeit::neu(gps_b).strecke(b0)?;
        let i0 = gps_a.partition_point(|p| p.t_s < a0).min(gps_a.len() - 1);
        let j0 = gps_b.partition_point(|p| p.t_s < b0).min(gps_b.len() - 1);
        let mut paare = abgleichen(gps_a, gps_b, i0, j0, false);
        // der Bezugspunkt selbst gilt als gleich
        paare.retain(|p| p.0 < a0);
        paare.push((a0, b0));
        paare.extend(abgleichen(gps_a, gps_b, i0, j0, true).into_iter().filter(|p| p.0 > a0 && p.1 > b0));
        Some(Self { a, a0, b0, sa0, paare })
    }

    /// Zeit in B, zu der B dort war, wo A zur Zeit `t_a` ist; `None`, wo die Wege getrennt sind.
    pub fn zeit_b(&self, t_a: f64) -> Option<f64> {
        let i = self.paare.partition_point(|p| p.0 <= t_a);
        let x = *self.paare.get(i.checked_sub(1)?)?;
        if (t_a - x.0).abs() < 1e-9 {
            return Some(x.1);
        }
        let y = *self.paare.get(i)?;
        (y.0 - x.0 <= LUECKE_S).then(|| x.1 + (y.1 - x.1) * (t_a - x.0) / (y.0 - x.0))
    }

    /// Zeit in A zur Zeit `t_b` in B (Umkehrung von [`Self::zeit_b`]).
    pub fn zeit_a_zu_b(&self, t_b: f64) -> Option<f64> {
        let i = self.paare.partition_point(|p| p.1 <= t_b);
        let x = *self.paare.get(i.checked_sub(1)?)?;
        if (t_b - x.1).abs() < 1e-9 {
            return Some(x.0);
        }
        let y = *self.paare.get(i)?;
        (y.0 - x.0 <= LUECKE_S && y.1 > x.1).then(|| x.0 + (y.0 - x.0) * (t_b - x.1) / (y.1 - x.1))
    }

    /// Tempo von B über der Strecke von A (m ab dem Bezugspunkt, km/h) – nur wo beide dieselbe Stelle haben.
    pub fn kurve_b(&self, gps_b: &[GpsPunkt]) -> Vec<(f64, f64)> {
        let st = Streckenzeit::neu(gps_b);
        let schritt = gps_b.len().div_ceil(DIAGRAMM_PUNKTE).max(1);
        (0..gps_b.len())
            .step_by(schritt)
            .filter_map(|i| {
                let kmh = gps_b[i].kmh.or_else(|| {
                    let (a, b) = (st.punkte[i.saturating_sub(1)], st.punkte[(i + 1).min(gps_b.len() - 1)]);
                    (b.0 > a.0).then(|| (b.1 - a.1) / (b.0 - a.0) * 3.6)
                })?;
                Some((self.strecke(self.zeit_a_zu_b(gps_b[i].t_s)?)?, kmh))
            })
            .collect()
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

    #[test]
    fn zittern_verschiebt_den_abgleich_nicht() {
        // B fährt dieselbe Strecke, steht aber 60 s mit zitterndem GPS (±15 m) – die aufsummierte Strecke wächst um
        // mehrere hundert Meter; der ortsgleiche Abgleich bleibt an der richtigen Stelle
        let a = fahrt(20.0, 100);
        let grad_je_m = 1.0 / (ERDRADIUS_M.to_radians());
        let mut b: Vec<GpsPunkt> = fahrt(20.0, 20);
        let halt = b[19];
        for k in 0..60 {
            let z = if k % 2 == 0 { 15.0 } else { -15.0 };
            b.push(GpsPunkt {
                t_s: 20.0 + k as f64,
                lat: halt.lat + z * grad_je_m * 0.3,
                lon: halt.lon + z * grad_je_m,
                ..halt
            });
        }
        for p in fahrt(20.0, 100).into_iter().skip(20) {
            b.push(GpsPunkt { t_s: p.t_s + 60.0, ..p });
        }
        let v = Vergleich::neu(&a, 0.0, &b, 0.0).unwrap();
        // A bei 50 s (1000 m): B war dort bei 110 s
        let tb = v.zeit_b(50.0).unwrap();
        assert!((tb - 110.0).abs() < 1.5, "{tb}");
        assert!((v.unterschied(50.0).unwrap() - 60.0).abs() < 1.5);
        // Kurve von B über der Strecke von A
        let k = v.kurve_b(&b);
        assert!(k.iter().any(|(s, _)| (s - 1000.0).abs() < 30.0));
    }

    #[test]
    fn getrennte_wege() {
        // B biegt nach 30 s nach Osten ab
        let a = fahrt(20.0, 100);
        let mut b: Vec<GpsPunkt> = fahrt(20.0, 31);
        let ab = b[30];
        for k in 1..70 {
            b.push(GpsPunkt { t_s: 30.0 + k as f64, lon: ab.lon + k as f64 * 0.0003, ..ab });
        }
        let v = Vergleich::neu(&a, 0.0, &b, 0.0).unwrap();
        assert!((v.zeit_b(20.0).unwrap() - 20.0).abs() < 1.0);
        assert!(v.zeit_b(60.0).is_none(), "nach der Trennung keine Stelle in B");
    }
}
