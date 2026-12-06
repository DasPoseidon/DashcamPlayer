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
    /// Abgeglichene Zeiten, in A steigend, in B nicht fallend.
    paare: Vec<Paar>,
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

/// Unter diesem Tempo (km/h, gemittelt über [`HALT_FENSTER_S`]) gilt ein Punkt als Halt: Dort ist GPS so ungenau,
/// dass der Ort zittert – einzelne Punkte abzugleichen würde die andere Fahrt hin und her spulen.
const HALT_KMH: f64 = 6.0;
/// Halbe Breite des Zeitfensters, über das das Tempo für Halte gemittelt wird (s).
const HALT_FENSTER_S: f64 = 4.0;
/// So weit (m) darf GPS im Stand zittern, wenn die Kamera kein Tempo liefert.
const HALT_ZITTERN_M: f64 = 15.0;

/// Ein Knoten der vereinfachten Spur: ein Punkt in Fahrt oder ein ganzer Halt (gemittelter Ort, Ankunft und
/// Abfahrt).
#[derive(Debug, Clone, Copy)]
struct Knoten {
    p: GpsPunkt,
    /// Ankunft (= `p.t_s`) und Abfahrt; in Fahrt gleich.
    an: f64,
    ab: f64,
}

impl Knoten {
    fn halt(&self) -> bool {
        self.ab > self.an
    }
}

/// Spur ohne Zittern: Halte und sehr langsame Abschnitte (Kreuzung, Stau) werden zu je einem Knoten.
fn knoten(gps: &[GpsPunkt]) -> Vec<Knoten> {
    let n = gps.len();
    let steht: Vec<bool> = (0..n)
        .map(|i| {
            // Tempo laut Kamera (meist aus dem Doppler-Effekt, auch im Stand verlässlich)
            if let Some(v) = gps[i].kmh {
                return v < HALT_KMH;
            }
            // sonst: Bleiben alle Punkte im Zeitfenster nah beieinander? (Zittern summiert sich so nicht auf)
            let t = gps[i].t_s;
            let a = gps.partition_point(|p| p.t_s < t - HALT_FENSTER_S);
            let b = gps.partition_point(|p| p.t_s <= t + HALT_FENSTER_S);
            if b < a + 2 {
                return false;
            }
            let mittel = |f: fn(&GpsPunkt) -> f64| {
                let mut w: Vec<f64> = gps[a..b].iter().map(f).collect();
                w.sort_by(f64::total_cmp);
                w[w.len() / 2]
            };
            let mitte = GpsPunkt { lat: mittel(|p| p.lat), lon: mittel(|p| p.lon), ..gps[i] };
            let radius = HALT_KMH / 3.6 * HALT_FENSTER_S + HALT_ZITTERN_M;
            gps[a..b].iter().all(|p| abstand_m(&mitte, p) < radius)
        })
        .collect();
    let mut aus: Vec<Knoten> = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        if !steht[i] {
            aus.push(Knoten { p: gps[i], an: gps[i].t_s, ab: gps[i].t_s });
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < n && steht[j + 1] && gps[j + 1].t_s - gps[j].t_s <= LUECKE_S {
            j += 1;
        }
        let teil = &gps[i..=j];
        let mittel = |f: fn(&GpsPunkt) -> f64| {
            let mut w: Vec<f64> = teil.iter().map(f).collect();
            w.sort_by(f64::total_cmp);
            w[w.len() / 2]
        };
        let mitte =
            GpsPunkt { t_s: gps[i].t_s, lat: mittel(|p| p.lat), lon: mittel(|p| p.lon), kmh: Some(0.0), kurs: None };
        // Ränder: Punkte, die noch im Zittern um den Halt liegen, gehören dazu
        let mut an = gps[i].t_s;
        while let Some(l) = aus.last()
            && !l.halt()
            && abstand_m(&l.p, &mitte) < HALT_ZITTERN_M
        {
            an = l.an;
            aus.pop();
        }
        while j + 1 < n && abstand_m(&gps[j + 1], &mitte) < HALT_ZITTERN_M && gps[j + 1].t_s - gps[j].t_s <= LUECKE_S {
            j += 1;
        }
        aus.push(Knoten { p: GpsPunkt { t_s: an, ..mitte }, an, ab: gps[j].t_s });
        i = j + 1;
    }
    aus
}

/// Abgeglichenes Zeitpaar (A, B); `verbunden`: gehört mit dem vorigen zusammen, auch über eine längere Zeit (ein
/// Halt von A).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Paar {
    a: f64,
    b: f64,
    verbunden: bool,
}

/// Ortsgleicher Abgleich ab (i0, j0) in eine Richtung (`vor`: vorwärts, sonst rückwärts).
fn abgleichen(a: &[Knoten], b: &[Knoten], i0: usize, j0: usize, vor: bool) -> Vec<Paar> {
    let mut paare: Vec<Paar> = Vec::new();
    let mut j = j0;
    let mut seit_treffer_m = 0.0;
    let schritte: Box<dyn Iterator<Item = usize>> = if vor { Box::new(i0..a.len()) } else { Box::new((0..=i0).rev()) };
    let mut vorher: Option<usize> = None;
    let pa: Vec<GpsPunkt> = a.iter().map(|k| k.p).collect();
    let pb: Vec<GpsPunkt> = b.iter().map(|k| k.p).collect();
    for i in schritte {
        if let Some(v) = vorher {
            seit_treffer_m += abstand_m(&pa[v], &pa[i]);
        }
        vorher = Some(i);
        // Suchfenster in B: Luftlinie vom letzten Treffer, so weit wie A seither gefahren ist, mindestens 300 m;
        // höchstens MAX_SUCHE Punkte
        let fenster = 300.0 + 2.0 * seit_treffer_m;
        let start = pb[j];
        let ra = richtung(&pa, i);
        // (Abstand, Zeit in B, Halt von B an der Stelle)
        let mut beste: Option<(f64, f64, Option<Knoten>)> = None;
        let mut k = j;
        for _ in 0..MAX_SUCHE {
            // Strecke k–(k±1) von B
            let n = if vor { k + 1 } else { k.wrapping_sub(1) };
            let Some(q) = b.get(n) else { break };
            if abstand_m(&start, &q.p) > fenster {
                break;
            }
            let (d, u) = projektion(&pa[i], &pb[k], &q.p);
            if d <= GLEICHE_STELLE_M && gleiche_richtung(ra, richtung(&pb, k)) && beste.is_none_or(|(bd, ..)| d < bd) {
                // Zeit auf der Strecke: ab der Abfahrt des einen Knotens bis zur Ankunft am anderen
                let (von, bis) = if vor { (b[k].ab, q.an) } else { (b[k].an, q.ab) };
                let t = von + (bis - von) * u;
                let naechster = if u > 0.5 { q } else { &b[k] };
                beste = Some((d, t, naechster.halt().then_some(*naechster)));
                j = if u > 0.5 { n } else { k };
            }
            k = n;
        }
        let Some((_, t, halt_b)) = beste else { continue };
        let ki = &a[i];
        let neue: Vec<Paar> = match (ki.halt(), halt_b) {
            // beide halten an derselben Stelle: beide Halte laufen nebeneinander
            (true, Some(hb)) => {
                vec![Paar { a: ki.an, b: hb.an, verbunden: false }, Paar { a: ki.ab, b: hb.ab, verbunden: true }]
            }
            // nur A hält: B bleibt an der Stelle stehen
            (true, None) => {
                vec![Paar { a: ki.an, b: t, verbunden: false }, Paar { a: ki.ab, b: t, verbunden: true }]
            }
            (false, _) => vec![Paar { a: ki.an, b: t, verbunden: false }],
        };
        let anzahl = neue.len();
        let neue: Box<dyn Iterator<Item = Paar>> =
            if vor { Box::new(neue.into_iter()) } else { Box::new(neue.into_iter().rev()) };
        let vorher_n = paare.len();
        for p in neue {
            // B darf nicht zurücklaufen; rückwärts gesammelt steht „verbunden“ nach dem Umdrehen am späteren Paar
            if paare.last().is_none_or(|l| if vor { p.b >= l.b && p.a > l.a } else { p.b <= l.b && p.a < l.a }) {
                paare.push(p);
                seit_treffer_m = 0.0;
            }
        }
        if paare.len() - vorher_n < anzahl {
            // fehlt das Gegenstück eines Halts, ist auch nichts verbunden
            for p in &mut paare[vorher_n..] {
                p.verbunden = false;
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
        let (ka, kb) = (knoten(gps_a), knoten(gps_b));
        let i0 = ka.partition_point(|k| k.ab < a0).min(ka.len() - 1);
        let j0 = kb.partition_point(|k| k.ab < b0).min(kb.len() - 1);
        let mut paare = abgleichen(&ka, &kb, i0, j0, false);
        // der Bezugspunkt selbst gilt als gleich
        paare.retain(|p| p.a < a0 && p.b <= b0);
        paare.push(Paar { a: a0, b: b0, verbunden: false });
        paare.extend(abgleichen(&ka, &kb, i0, j0, true).into_iter().filter(|p| p.a > a0 && p.b >= b0));
        Some(Self { a, a0, b0, sa0, paare })
    }

    /// Zeit in B, zu der B dort war, wo A zur Zeit `t_a` ist; `None`, wo die Wege getrennt sind.
    pub fn zeit_b(&self, t_a: f64) -> Option<f64> {
        let i = self.paare.partition_point(|p| p.a <= t_a);
        let x = *self.paare.get(i.checked_sub(1)?)?;
        if (t_a - x.a).abs() < 1e-9 {
            return Some(x.b);
        }
        let y = *self.paare.get(i)?;
        (y.verbunden || y.a - x.a <= LUECKE_S).then(|| x.b + (y.b - x.b) * (t_a - x.a) / (y.a - x.a))
    }

    /// Zeit in A zur Zeit `t_b` in B (Umkehrung von [`Self::zeit_b`]).
    pub fn zeit_a_zu_b(&self, t_b: f64) -> Option<f64> {
        let i = self.paare.partition_point(|p| p.b <= t_b);
        let x = *self.paare.get(i.checked_sub(1)?)?;
        if (t_b - x.b).abs() < 1e-9 {
            return Some(x.a);
        }
        let y = *self.paare.get(i)?;
        ((y.verbunden || y.a - x.a <= LUECKE_S) && y.b > x.b).then(|| x.a + (y.a - x.a) * (t_b - x.b) / (y.b - x.b))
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

    /// Wie [`fahrt`] mit 10 m/s, aber nach `bis_halt` s ein Halt von `halt_s` s mit zitterndem GPS (±8 m, Tempo
    /// laut Kamera 0–4 km/h).
    fn mit_halt(bis_halt: usize, halt_s: usize, n: usize, phase: usize) -> Vec<GpsPunkt> {
        let grad_je_m = 1.0 / (ERDRADIUS_M.to_radians());
        let mut aus: Vec<GpsPunkt> = fahrt(10.0, bis_halt + 1);
        let h = *aus.last().unwrap();
        for k in 1..=halt_s {
            let z = [8.0, -5.0, 3.0, -8.0, 6.0][(k + phase) % 5];
            aus.push(GpsPunkt {
                t_s: h.t_s + k as f64,
                lat: h.lat + z * grad_je_m,
                lon: h.lon + z * 0.7 * grad_je_m / 0.63,
                kmh: Some((k % 4) as f64),
                kurs: None,
            });
        }
        for p in fahrt(10.0, n).into_iter().skip(bis_halt + 1) {
            aus.push(GpsPunkt { t_s: p.t_s + halt_s as f64, ..p });
        }
        aus
    }

    #[test]
    fn halte_spulen_nicht() {
        // A hält 40 s an einer Ampel (GPS zittert), B fährt durch: B bleibt dort stehen, solange A wartet, und läuft
        // nie rückwärts oder in Sprüngen
        let a = mit_halt(30, 40, 100, 0);
        let b = fahrt(10.0, 100);
        let v = Vergleich::neu(&a, 0.0, &b, 0.0).unwrap();
        let mut vorher = v.zeit_b(0.0).unwrap();
        for k in 1..1300 {
            let t = k as f64 * 0.1;
            let tb = v.zeit_b(t).unwrap_or_else(|| panic!("keine Stelle bei {t}"));
            assert!(tb >= vorher - 1e-9 && tb - vorher < 1.0, "Sprung bei {t}: {vorher} → {tb}");
            vorher = tb;
        }
        assert!((v.zeit_b(50.0).unwrap() - 30.0).abs() < 1.5, "B wartet an der Ampel: {:?}", v.zeit_b(50.0));
        assert!((v.zeit_b(90.0).unwrap() - 50.0).abs() < 1.5);
        // beide halten (unterschiedlich lang, anderes Zittern): die Halte laufen nebeneinander
        let b = mit_halt(30, 20, 100, 2);
        let v = Vergleich::neu(&a, 0.0, &b, 0.0).unwrap();
        let mut vorher = 0.0;
        for k in 1..1300 {
            let t = k as f64 * 0.1;
            let tb = v.zeit_b(t).unwrap_or_else(|| panic!("keine Stelle bei {t}"));
            assert!(tb >= vorher - 1e-9 && tb - vorher < 1.0, "Sprung bei {t}: {vorher} → {tb}");
            vorher = tb;
        }
        assert!((v.zeit_b(90.0).unwrap() - 70.0).abs() < 1.5, "{:?}", v.zeit_b(90.0));
        // ohne Tempo von der Kamera: Halt am Ort erkannt
        let ohne: Vec<GpsPunkt> = a.iter().map(|p| GpsPunkt { kmh: None, ..*p }).collect();
        let v = Vergleich::neu(&ohne, 0.0, &fahrt(10.0, 100), 0.0).unwrap();
        let mut vorher = 0.0;
        for k in 1..1300 {
            let t = k as f64 * 0.1;
            let tb = v.zeit_b(t).unwrap_or_else(|| panic!("keine Stelle bei {t}"));
            assert!(tb >= vorher - 1e-9 && tb - vorher < 1.0, "Sprung bei {t}: {vorher} → {tb}");
            vorher = tb;
        }
    }
}
