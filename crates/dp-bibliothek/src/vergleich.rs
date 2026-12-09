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
/// Halbe Breite der Glättung (s): Die Zeit von B wird zweimal über ±`GLAETTEN_S` gemittelt (Dreieck über
/// ±2·`GLAETTEN_S`). Das Video wird so gleitend schneller und langsamer, und an Ampeln und Kreiseln springt das
/// Tempo nicht im Takt der GPS-Punkte hin und her.
const GLAETTEN_S: f64 = 3.0;
/// Teile der Simpson-Regel für die zweite Mittelung (gerade).
const GLAETTEN_TEILE: usize = 24;
/// Abgeglichene Stücke, auf denen A weniger als so viel fährt (m), gelten als zufällige Berührung zweier
/// verschiedener Wege (Kreuzung, kurz nebeneinander) und werden verworfen.
const MIN_STUECK_M: f64 = 150.0;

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
    /// Ohne GPS in einer der Fahrten: B ist vom Bezugspunkt bis zum Ende gleichmäßig auf A gestreckt.
    pub ohne_gps: bool,
    /// Zeiten der GPS-Punkte von A und B, die für den Abgleich zählen (ohne eingefrorene) – zeigt, ob zwischen zwei
    /// gemeinsamen Stellen GPS fehlt (Tunnel) oder die Wege getrennt sind.
    zeiten_a: Vec<f64>,
    zeiten_b: Vec<f64>,
}

/// Wie die zweite Fahrt der ersten folgt (L-10.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lauf {
    /// An derselben Stelle wie A.
    Ortsgleich,
    /// Die Wege sind getrennt: B läuft gleichmäßig so, dass beide zugleich an der nächsten gemeinsamen Stelle
    /// ankommen.
    Ueberbrueckt,
    /// Wie [`Lauf::Ueberbrueckt`], aber hier fehlt GPS in einer der Fahrten (Tunnel, kein Empfang) – ob die Wege
    /// gleich sind, ist nicht bekannt.
    Luecke,
    /// Keine GPS-Daten: B ist vom Bezugspunkt bis zum Ende gleichmäßig auf A gestreckt.
    Gestreckt,
    /// Vor der ersten oder nach der letzten gemeinsamen Stelle: B läuft im selben Tempo wie A.
    Frei,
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

/// Ein Punkt gilt als eingefroren, wenn er sich laut Kamera-Tempo um mehr als so viele Meter hätte bewegen müssen …
const EINGEFROREN_ERWARTET_M: f64 = 8.0;
/// … aber höchstens um diesen Anteil davon vom vorigen Punkt entfernt liegt.
const EINGEFROREN_ANTEIL: f64 = 0.1;

/// Spur ohne eingefrorene Punkte: Ohne Fix (Tunnel) melden manche Kameras (Viofo/Novatek) weiter die letzte
/// Position mit dem alten Tempo, bis die Position nach der Ausfahrt springt. Für den Abgleich sind das keine Orte –
/// fuhren beide Fahrten durch denselben Tunnel, lägen ihre eingefrorenen Punkte genau aufeinander, B bliebe im
/// Tunnel stehen und raste danach hinterher. Ohne sie entsteht eine Lücke, die [`Lauf::Ueberbrueckt`] gleichmäßig
/// überbrückt. Ohne Tempo der Kamera bleibt alles (Stillstand ist dann nicht von Einfrieren zu unterscheiden).
fn ohne_eingefrorene(gps: &[GpsPunkt]) -> Vec<GpsPunkt> {
    let mut aus: Vec<GpsPunkt> = Vec::with_capacity(gps.len());
    for (i, p) in gps.iter().enumerate() {
        if i > 0
            && let Some(kmh) = p.kmh
        {
            let vorher = &gps[i - 1];
            let erwartet = kmh / 3.6 * (p.t_s - vorher.t_s);
            if erwartet > EINGEFROREN_ERWARTET_M && abstand_m(vorher, p) < EINGEFROREN_ANTEIL * erwartet {
                continue;
            }
        }
        aus.push(*p);
    }
    aus
}

/// Fehlt zwischen `von` und `bis` GPS länger als [`LUECKE_S`]? (`zeiten` steigend)
fn gps_fehlt(zeiten: &[f64], von: f64, bis: f64) -> bool {
    let mut vorher = von;
    for &t in &zeiten[zeiten.partition_point(|t| *t <= von)..] {
        if t >= bis {
            break;
        }
        if t - vorher > LUECKE_S {
            return true;
        }
        vorher = t;
    }
    bis - vorher > LUECKE_S
}

/// Ein Ausreißer ist höchstens so lang (s, in A) …
const AUSREISSER_S: f64 = 20.0;
/// … und weicht um mindestens so viele Sekunden von der Geraden zwischen seinen Nachbarn ab.
const AUSREISSER_ABWEICHUNG_S: f64 = 1.0;

/// Einzelne falsche oder verzögerte GPS-Punkte (oft an Tunnelausfahrten: die ersten Positionen nach dem Fix liegen
/// daneben oder hinken einige Sekunden hinterher) ergeben abgeglichene Paare, bei denen B kurz vor- oder
/// zurückspränge. Die Zuordnung (Zeit in B über Zeit in A) verläuft vor und nach so einem Stück gleich steil und
/// kehrt danach auf ihre Gerade zurück – anders als echte Tempounterschiede, nach denen der Abstand bleibt. Solche
/// Stücke (bis [`AUSREISSER_S`], mindestens [`AUSREISSER_ABWEICHUNG_S`] neben der Geraden) fallen weg; dazwischen wird
/// gleichmäßig gerechnet. Halte (verbundene Paare) und der Bezugspunkt bleiben.
fn ausreisser_entfernen(paare: Vec<Paar>, a0: f64) -> Vec<Paar> {
    let steigung = |x: &Paar, y: &Paar| (y.b - x.b) / (y.a - x.a);
    let aehnlich = |x: f64, y: f64| x > 0.0 && y > 0.0 && (x / y).max(y / x) <= 1.3;
    let mut aus: Vec<Paar> = Vec::with_capacity(paare.len());
    let mut i = 0;
    while i < paare.len() {
        // Ende eines Ausreißer-Stücks ab i
        let mut weg = None;
        if let Some(p) = aus.last().copied()
            && !paare[i].verbunden
        {
            let davor = aus.len().checked_sub(2).map(|n| aus[n]).filter(|d| !p.verbunden && p.a - d.a <= LUECKE_S);
            for k in i..paare.len() {
                let x = &paare[k];
                if x.a - paare[i].a > AUSREISSER_S || x.a == a0 || x.verbunden {
                    break;
                }
                let Some(q) = paare.get(k + 1) else { break };
                if q.verbunden || q.a - p.a > AUSREISSER_S + 2.0 * LUECKE_S {
                    break;
                }
                let danach = paare.get(k + 2).filter(|d| !d.verbunden && d.a - q.a <= LUECKE_S);
                // vor und nach dem Stück gleich steil, und q liegt auf der Verlängerung von davor–p: Die Zuordnung
                // kehrt auf ihre Gerade zurück
                let m = match (davor.map(|d| steigung(&d, &p)), danach.map(|d| steigung(q, d))) {
                    (Some(v), Some(n)) if aehnlich(v, n) => (v + n) / 2.0,
                    (Some(e), None) | (None, Some(e)) => e,
                    _ => continue,
                };
                let erwartet = p.b + m * (q.a - p.a);
                if !(0.33..=3.0).contains(&m) || (q.b - erwartet).abs() > 0.5 + 0.05 * (q.a - p.a) {
                    continue;
                }
                let bruecke = steigung(&p, q);
                // das Stück beginnt und endet neben der Geraden (sonst gehörten Paare auf der Geraden dazu)
                let neben = |y: &Paar| (y.b - (p.b + bruecke * (y.a - p.a))).abs();
                let abweichung = paare[i..=k].iter().map(neben).fold(0.0, f64::max);
                let rand = AUSREISSER_ABWEICHUNG_S / 2.0;
                if abweichung >= AUSREISSER_ABWEICHUNG_S && neben(&paare[i]) >= rand && neben(x) >= rand {
                    weg = Some(k);
                    break;
                }
            }
        }
        if let Some(k) = weg {
            i = k + 1;
            continue;
        }
        aus.push(paare[i]);
        i += 1;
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
            let passt = d <= GLEICHE_STELLE_M && gleiche_richtung(ra, richtung(&pb, k));
            // die erste passende Stelle entlang B gilt (am nächsten innerhalb dieses Stücks), nicht die nächste im
            // ganzen Suchfenster: Wo sich die Strecke selbst nahe kommt (Kleeblatt, Kehre), läge ein späteres Stück
            // von B sonst manchmal näher, und B spränge vor
            if !passt && beste.is_some() {
                break;
            }
            if passt && beste.is_none_or(|(bd, ..)| d < bd) {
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
        let (ga, gb) = (ohne_eingefrorene(gps_a), ohne_eingefrorene(gps_b));
        let (ka, kb) = (knoten(&ga), knoten(&gb));
        let i0 = ka.partition_point(|k| k.ab < a0).min(ka.len() - 1);
        let j0 = kb.partition_point(|k| k.ab < b0).min(kb.len() - 1);
        let mut paare = abgleichen(&ka, &kb, i0, j0, false);
        // der Bezugspunkt selbst gilt als gleich
        paare.retain(|p| p.a < a0 && p.b <= b0);
        paare.push(Paar { a: a0, b: b0, verbunden: false });
        paare.extend(abgleichen(&ka, &kb, i0, j0, true).into_iter().filter(|p| p.a > a0 && p.b >= b0));
        let paare = ausreisser_entfernen(paare, a0);
        // kurze Stücke weg: Wo sich zwei verschiedene Wege nur berühren, spränge B sonst hin und her
        let mut stuecke: Vec<Vec<Paar>> = Vec::new();
        for p in paare {
            match stuecke.last_mut() {
                Some(s) if p.verbunden || s.last().is_some_and(|l| p.a - l.a <= LUECKE_S) => s.push(p),
                _ => stuecke.push(vec![p]),
            }
        }
        let paare = stuecke
            .into_iter()
            .filter(|s| {
                let laenge = match (s.first(), s.last()) {
                    (Some(x), Some(y)) => a.strecke(y.a).zip(a.strecke(x.a)).map_or(0.0, |(y, x)| y - x),
                    _ => 0.0,
                };
                laenge >= MIN_STUECK_M || s.iter().any(|p| p.a == a0)
            })
            .flatten()
            .collect();
        let zeiten = |g: &[GpsPunkt]| g.iter().map(|p| p.t_s).collect();
        Some(Self { a, a0, b0, sa0, paare, ohne_gps: false, zeiten_a: zeiten(&ga), zeiten_b: zeiten(&gb) })
    }

    /// Vergleich ohne GPS (L-10.7): A ab `a0` bis `ende_a` und B ab `b0` bis `ende_b` laufen gleichmäßig gestreckt
    /// nebeneinander, so dass beide zugleich am Ende ankommen. Hat A GPS, zählt die Strecke trotzdem.
    pub fn gestreckt(gps_a: &[GpsPunkt], a0: f64, ende_a: f64, b0: f64, ende_b: f64) -> Option<Self> {
        if ende_a <= a0 || ende_b <= b0 {
            return None;
        }
        let a = Streckenzeit::neu(gps_a);
        let sa0 = a.strecke(a0).unwrap_or(0.0);
        let paare = vec![Paar { a: a0, b: b0, verbunden: false }, Paar { a: ende_a, b: ende_b, verbunden: true }];
        Some(Self { a, a0, b0, sa0, paare, ohne_gps: true, zeiten_a: Vec::new(), zeiten_b: Vec::new() })
    }

    /// Zeit in B zur Zeit `t_a` in A und wie B folgt – anders als [`Self::zeit_b`] auch dort, wo die Wege getrennt
    /// sind: Dann läuft B gleichmäßig, so dass beide zugleich an der nächsten gemeinsamen Stelle ankommen; vor der
    /// ersten und nach der letzten gemeinsamen Stelle im Tempo von A. `None` nur vor dem Anfang von B.
    pub fn folgen(&self, t_a: f64) -> Option<(f64, Lauf)> {
        let (roh, lauf) = self.folgen_roh(t_a)?;
        Some((self.zweimal_geglaettet(t_a).unwrap_or(roh), lauf))
    }

    /// Zweite Mittelung über ±[`GLAETTEN_S`] (Simpson; die einfach geglättete Zuordnung ist stückweise quadratisch und
    /// glatt): Ihre Steigung ist genau [`Self::tempo_b`].
    fn zweimal_geglaettet(&self, t_a: f64) -> Option<f64> {
        let h = 2.0 * GLAETTEN_S / GLAETTEN_TEILE as f64;
        let mut summe = 0.0;
        for k in 0..=GLAETTEN_TEILE {
            let gewicht = if k == 0 || k == GLAETTEN_TEILE {
                1.0
            } else if k % 2 == 1 {
                4.0
            } else {
                2.0
            };
            summe += gewicht * self.geglaettet(t_a - GLAETTEN_S + k as f64 * h)?;
        }
        Some(summe * h / 3.0 / (2.0 * GLAETTEN_S))
    }

    /// Mittel von [`Self::folgen_roh`] über ±[`GLAETTEN_S`] – genau (die Zuordnung ist stückweise linear mit Knicken
    /// an den abgeglichenen Paaren).
    fn geglaettet(&self, t_a: f64) -> Option<f64> {
        let (von, bis) = (t_a - GLAETTEN_S, t_a + GLAETTEN_S);
        let i = self.paare.partition_point(|p| p.a <= von);
        let mut stellen = vec![von];
        stellen.extend(self.paare[i..].iter().map(|p| p.a).take_while(|a| *a < bis));
        stellen.push(bis);
        let mut flaeche = 0.0;
        let mut vorher = (von, self.folgen_roh(von)?.0);
        for &x in &stellen[1..] {
            let y = self.folgen_roh(x)?.0;
            flaeche += (vorher.1 + y) / 2.0 * (x - vorher.0);
            vorher = (x, y);
        }
        Some(flaeche / (bis - von))
    }

    /// Ungeglättet: Zeit in B zur Zeit `t_a` in A und wie B folgt (siehe [`Self::folgen`]).
    fn folgen_roh(&self, t_a: f64) -> Option<(f64, Lauf)> {
        let ortsgleich = if self.ohne_gps { Lauf::Gestreckt } else { Lauf::Ortsgleich };
        if let Some(t) = self.zeit_b(t_a) {
            return Some((t, ortsgleich));
        }
        let i = self.paare.partition_point(|p| p.a <= t_a);
        let (t, lauf) = match (i.checked_sub(1).map(|j| self.paare[j]), self.paare.get(i)) {
            (Some(x), Some(y)) => {
                let luecke = gps_fehlt(&self.zeiten_a, x.a, y.a) || gps_fehlt(&self.zeiten_b, x.b, y.b);
                (x.b + (y.b - x.b) * (t_a - x.a) / (y.a - x.a), if luecke { Lauf::Luecke } else { Lauf::Ueberbrueckt })
            }
            (Some(x), None) => (x.b + (t_a - x.a), Lauf::Frei),
            (None, Some(y)) => (y.b + (t_a - y.a), Lauf::Frei),
            (None, None) => return None,
        };
        (t >= 0.0).then_some((t, lauf))
    }

    /// Abspieltempo von B im Verhältnis zu A an der Stelle `t_a` (1 = gleich schnell, 0 = B steht): die Steigung
    /// der geglätteten Zuordnung [`Self::folgen`] – genau das Tempo, mit dem B abgespielt wird.
    pub fn tempo_b(&self, t_a: f64) -> Option<f64> {
        let (_, lauf) = self.folgen_roh(t_a)?;
        let g = |x: f64| self.geglaettet(x);
        if let (Some(a), Some(b)) = (g(t_a - GLAETTEN_S), g(t_a + GLAETTEN_S)) {
            return Some(((b - a) / (2.0 * GLAETTEN_S)).max(0.0));
        }
        let t = |x: f64| self.folgen_roh(x).map(|(t, _)| t);
        match (t(t_a - GLAETTEN_S), t(t_a + GLAETTEN_S)) {
            (Some(a), Some(b)) => Some(((b - a) / (2.0 * GLAETTEN_S)).max(0.0)),
            // am Anfang von B (ungeglättet): Steigung über ein kurzes Stück
            _ => {
                let (a, b) = (t(t_a)?, t(t_a + 0.5));
                Some(b.map_or(if lauf == Lauf::Frei { 1.0 } else { 0.0 }, |b| ((b - a) / 0.5).max(0.0)))
            }
        }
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

    /// Wie [`Self::unterschied`], aber auch auf getrennten Wegen: Dort zählt die Differenz gleichmäßig vom Wert an der
    /// letzten zum Wert an der nächsten gemeinsamen Stelle (L-10.7). Vor und nach der gemeinsamen Strecke `None`.
    pub fn unterschied_folgend(&self, t_a: f64) -> Option<f64> {
        let (t, lauf) = self.folgen_roh(t_a)?;
        (lauf != Lauf::Frei).then_some((t - self.b0) - (t_a - self.a0))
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

/// Wie viel Strecke zwei Fahrten in gleicher Richtung gemeinsam haben (L-10.8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gemeinsam {
    /// Gemeinsame Strecke (m), gemessen an der ersten Fahrt.
    pub meter: f64,
    /// Gefahrene Strecke beider Fahrten (m, ohne GPS-Sprünge).
    pub laenge_a: f64,
    pub laenge_b: f64,
}

impl Gemeinsam {
    /// Anteil der gemeinsamen Strecke an der kürzeren Fahrt (0…1).
    pub fn anteil(&self) -> f64 {
        (self.meter / self.laenge_a.min(self.laenge_b).max(1.0)).min(1.0)
    }
}

/// Abstand der Stichproben entlang der Spur (m).
const STICHPROBE_M: f64 = 20.0;
/// Größere Sprünge zwischen zwei GPS-Punkten sind Lücken und zählen nicht als Strecke (m).
const SPRUNG_M: f64 = 500.0;

/// Punkte alle [`STICHPROBE_M`] entlang der Spur: (x, y in m um `bezug`, Richtung in Grad, Schrittlänge m).
fn stichproben(gps: &[GpsPunkt], bezug: &GpsPunkt) -> Vec<(f64, f64, f64, f64)> {
    let k = bezug.lat.to_radians().cos();
    let xy = |p: &GpsPunkt| {
        ((p.lon - bezug.lon).to_radians() * k * ERDRADIUS_M, (p.lat - bezug.lat).to_radians() * ERDRADIUS_M)
    };
    let mut aus = Vec::new();
    let mut rest = 0.0;
    for w in gps.windows(2) {
        let ((x0, y0), (x1, y1)) = (xy(&w[0]), xy(&w[1]));
        let l = (x1 - x0).hypot(y1 - y0);
        if l < 0.5 || l > SPRUNG_M {
            continue;
        }
        let richtung = (x1 - x0).atan2(y1 - y0).to_degrees().rem_euclid(360.0);
        let mut d = rest;
        while d < l {
            let u = d / l;
            aus.push((x0 + (x1 - x0) * u, y0 + (y1 - y0) * u, richtung, STICHPROBE_M));
            d += STICHPROBE_M;
        }
        rest = d - l;
    }
    aus
}

/// Gemeinsame Strecke zweier Fahrten: Stellen von A, an denen B höchstens `max_m` entfernt in gleicher Richtung
/// vorbeikommt, zu welcher Zeit auch immer.
pub fn gemeinsame_strecke(a: &[GpsPunkt], b: &[GpsPunkt], max_m: f64) -> Gemeinsam {
    let leer = Gemeinsam { meter: 0.0, laenge_a: 0.0, laenge_b: 0.0 };
    let Some(bezug) = a.first() else { return leer };
    let (pa, pb) = (stichproben(a, bezug), stichproben(b, bezug));
    let laenge = |p: &[(f64, f64, f64, f64)]| p.iter().map(|s| s.3).sum::<f64>();
    let (laenge_a, laenge_b) = (laenge(&pa), laenge(&pb));
    // Raster über B mit Zellen von `max_m`: je Stichprobe von A nur die Nachbarzellen absuchen
    let zelle = max_m.max(1.0);
    let schluessel = |x: f64, y: f64| ((x / zelle).floor() as i64, (y / zelle).floor() as i64);
    let mut raster: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    for (j, q) in pb.iter().enumerate() {
        raster.entry(schluessel(q.0, q.1)).or_default().push(j);
    }
    let meter = pa
        .iter()
        .filter(|p| {
            let (zx, zy) = schluessel(p.0, p.1);
            (-1..=1).any(|dx| {
                (-1..=1).any(|dy| {
                    raster.get(&(zx + dx, zy + dy)).is_some_and(|v| {
                        v.iter().any(|&j| {
                            let q = pb[j];
                            (q.0 - p.0).hypot(q.1 - p.1) <= max_m && gleiche_richtung(Some(p.2), Some(q.2))
                        })
                    })
                })
            })
        })
        .map(|p| p.3)
        .sum();
    Gemeinsam { meter, laenge_a, laenge_b }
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
        // nach der Trennung läuft B im Tempo von A weiter
        let (tb, lauf) = v.folgen(60.0).unwrap();
        assert_eq!(lauf, Lauf::Frei);
        assert!((tb - 60.0).abs() < 3.0, "{tb}");
        assert!((v.tempo_b(60.0).unwrap() - 1.0).abs() < 0.01);
    }

    #[test]
    fn umweg_wird_ueberbrueckt() {
        // B verlässt nach 30 s die Strecke, fährt 60 s Umweg und kommt bei 600 m wieder dazu (A dort bei 30 s + 30 s)
        let a = fahrt(20.0, 100);
        let mut b: Vec<GpsPunkt> = fahrt(20.0, 31);
        let ab = b[30];
        for k in 1..60 {
            let x = if k < 30 { k } else { 60 - k } as f64;
            b.push(GpsPunkt { t_s: 30.0 + k as f64, lon: ab.lon + x * 0.0003, lat: ab.lat + k as f64 * 0.00018, ..ab });
        }
        let wieder = 30.0 + 60.0;
        for p in fahrt(20.0, 100).into_iter().skip(61) {
            b.push(GpsPunkt { t_s: p.t_s - 60.0 + wieder, ..p });
        }
        let v = Vergleich::neu(&a, 0.0, &b, 0.0).unwrap();
        assert!(v.zeit_b(45.0).is_none(), "auf dem Umweg keine gemeinsame Stelle");
        let (tb, lauf) = v.folgen(45.0).unwrap();
        assert_eq!(lauf, Lauf::Ueberbrueckt);
        // A braucht für die Lücke gut 30 s, B gut 60 s: B läuft mehr als doppelt so schnell und ist mittendrin
        assert!(tb > 40.0 && tb < 80.0, "{tb}");
        let tempo = v.tempo_b(45.0).unwrap();
        assert!((1.8..3.0).contains(&tempo), "{tempo}");
        // der Zeitabstand zählt auf dem Umweg gleichmäßig hoch
        let (d40, d45, d50) = (
            v.unterschied_folgend(40.0).unwrap(),
            v.unterschied_folgend(45.0).unwrap(),
            v.unterschied_folgend(50.0).unwrap(),
        );
        assert!(d40 < d45 && d45 < d50, "{d40} {d45} {d50}");
        // danach wieder ortsgleich, ohne Sprung
        let (t70, lauf) = v.folgen(70.0).unwrap();
        assert_eq!(lauf, Lauf::Ortsgleich);
        assert!((t70 - 100.0).abs() < 1.5, "{t70}");
        let mut vorher = 0.0;
        for k in 0..900 {
            let t = k as f64 * 0.1;
            let (tb, _) = v.folgen(t).unwrap();
            assert!(tb >= vorher - 1e-9 && tb - vorher < 1.0, "Sprung bei {t}: {vorher} → {tb}");
            vorher = tb;
        }
    }

    #[test]
    fn gemeinsame_strecke_messen() {
        // A 2 km nach Norden; B dieselben ersten 1000 m, dann nach Osten; C dieselbe Strecke in Gegenrichtung
        let a = fahrt(20.0, 101);
        let mut b: Vec<GpsPunkt> = fahrt(10.0, 101);
        let ab = b[100];
        for k in 1..100 {
            b.push(GpsPunkt { t_s: 100.0 + k as f64, lon: ab.lon + k as f64 * 0.00015, ..ab });
        }
        let g = gemeinsame_strecke(&a, &b, 30.0);
        assert!((g.laenge_a - 2000.0).abs() < 25.0, "{g:?}");
        assert!((g.meter - 1000.0).abs() < 60.0, "{g:?}");
        assert!((g.anteil() - 0.5).abs() < 0.05, "{g:?}");
        let gegen: Vec<GpsPunkt> = a.iter().rev().enumerate().map(|(i, p)| GpsPunkt { t_s: i as f64, ..*p }).collect();
        assert!(gemeinsame_strecke(&a, &gegen, 30.0).meter < 50.0, "Gegenrichtung zählt nicht");
        // daneben (200 m östlich): nichts gemeinsam
        let daneben: Vec<GpsPunkt> = a.iter().map(|p| GpsPunkt { lon: p.lon + 0.003, ..*p }).collect();
        assert_eq!(gemeinsame_strecke(&a, &daneben, 30.0).meter, 0.0);
        assert_eq!(gemeinsame_strecke(&[], &a, 30.0).meter, 0.0);
    }

    /// Spur entlang eines Linienzugs (x Ost, y Nord in m) mit `v` m/s, ein Punkt je Sekunde; `versatz_x` verschiebt
    /// alles nach Osten, Punkte mit Strecke in `luecke` fehlen (Tunnel).
    fn linienzug(zug: &[(f64, f64)], v: f64, versatz_x: f64, luecke: (f64, f64)) -> Vec<GpsPunkt> {
        let grad_je_m = 1.0 / (ERDRADIUS_M.to_radians());
        let k = 51f64.to_radians().cos();
        let laenge: f64 = zug.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
        let mut aus = Vec::new();
        let mut t = 0.0;
        while v * t <= laenge {
            let mut s = v * t;
            let mut p = zug[0];
            for w in zug.windows(2) {
                let l = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
                if s <= l {
                    p = (w[0].0 + (w[1].0 - w[0].0) * s / l, w[0].1 + (w[1].1 - w[0].1) * s / l);
                    break;
                }
                s -= l;
                p = w[1];
            }
            if !(luecke.0..luecke.1).contains(&(v * t)) {
                aus.push(GpsPunkt {
                    t_s: t,
                    lat: 51.0 + p.1 * grad_je_m,
                    lon: 7.0 + (p.0 + versatz_x) * grad_je_m / k,
                    kmh: Some(v * 3.6),
                    kurs: None,
                });
            }
            t += 1.0;
        }
        aus
    }

    /// Wie [`linienzug`] ohne Lücke, aber im Tunnel (Strecke in `tunnel`) meldet die Kamera weiter die letzte Position
    /// vor der Einfahrt mit dem alten Tempo (Viofo/Novatek ohne Fix).
    fn eingefroren(zug: &[(f64, f64)], v: f64, tunnel: (f64, f64)) -> Vec<GpsPunkt> {
        let mut spur = linienzug(zug, v, 0.0, (f64::MAX, f64::MAX));
        let mut fest: Option<GpsPunkt> = None;
        for p in &mut spur {
            if (tunnel.0..tunnel.1).contains(&(v * p.t_s)) {
                let f = *fest.get_or_insert(*p);
                *p = GpsPunkt { t_s: p.t_s, ..f };
            }
        }
        spur
    }

    #[test]
    fn tunnel_mit_eingefrorener_position() {
        // Beide frieren an der Tunneleinfahrt ein (D-16.47): Der Abgleich darf die eingefrorenen Punkte nicht
        // einander zuordnen – sonst wartet B im Tunnel und rast danach hinterher. B (halb so schnell) bleibt bei der
        // doppelten Zeit, das Tempo von B bleibt nahe 2.
        let zug = [(0.0, 0.0), (0.0, 3000.0)];
        let a = eingefroren(&zug, 25.0, (1000.0, 2300.0));
        let b = eingefroren(&zug, 12.5, (1000.0, 2300.0));
        let v = Vergleich::neu(&a, 0.0, &b, 0.0).unwrap();
        let mut t = 0.0;
        while t < 110.0 {
            let (tb, _) = v.folgen(t).unwrap();
            assert!((tb - 2.0 * t).abs() < 4.0, "bei {t}: B bei {tb} statt {}", 2.0 * t);
            let tempo = v.tempo_b(t).unwrap();
            assert!((1.5..2.6).contains(&tempo), "bei {t}: Tempo von B {tempo}");
            t += 0.5;
        }
        assert_eq!(v.folgen(60.0).unwrap().1, Lauf::Luecke, "im Tunnel überbrückt, als GPS-Lücke");
    }

    #[test]
    fn falsche_und_verzoegerte_punkte() {
        // Gerade Strecke, B halb so schnell (B bei der doppelten Zeit). Bei B liegt ein Punkt 200 m daneben voraus,
        // fünf Punkte hinken 4 s hinterher (Tunnelausfahrt); bei A liegt ein Punkt 150 m zurück. Das darf B nicht
        // kurz vor- und zurückspringen lassen.
        let zug = [(0.0, 0.0), (0.0, 4000.0)];
        let mut a = linienzug(&zug, 20.0, 0.0, (f64::MAX, f64::MAX));
        let mut b = linienzug(&zug, 10.0, 0.0, (f64::MAX, f64::MAX));
        let grad_je_m = 1.0 / ERDRADIUS_M.to_radians();
        b[60].lat += 200.0 * grad_je_m;
        for i in 200..205 {
            b[i].lat = b[i - 4].lat;
        }
        a[150].lat -= 150.0 * grad_je_m;
        let v = Vergleich::neu(&a, 0.0, &b, 0.0).unwrap();
        let mut t = 0.0;
        while t < 190.0 {
            let (tb, lauf) = v.folgen(t).unwrap();
            assert!((tb - 2.0 * t).abs() < 1.0, "bei {t}: B bei {tb} statt {}", 2.0 * t);
            assert_eq!(lauf, Lauf::Ortsgleich, "bei {t}");
            t += 0.5;
        }
    }

    #[test]
    fn kleeblatt_nach_tunnel() {
        // Nach Norden, Tunnel (keine Punkte), dann eine Schleife: Die Strecke kommt danach 15 m neben sich selbst in
        // gleicher Richtung zurück. A liegt 8 m östlich versetzt – das spätere Stück von B ist A dort näher als das
        // richtige. B darf trotzdem nicht vorspringen: B (halb so schnell) ist immer bei der doppelten Zeit.
        let zug = [(0.0, 0.0), (0.0, 600.0), (60.0, 600.0), (60.0, 250.0), (15.0, 250.0), (15.0, 1200.0)];
        let a = linienzug(&zug, 20.0, 8.0, (150.0, 450.0));
        let b = linienzug(&zug, 10.0, 0.0, (150.0, 450.0));
        let v = Vergleich::neu(&a, 0.0, &b, 0.0).unwrap();
        let ende = a.last().unwrap().t_s;
        let mut vorher = 0.0;
        let mut t = 0.0;
        while t < ende - 4.0 {
            let (tb, _) = v.folgen(t).unwrap();
            assert!((tb - 2.0 * t).abs() < 4.0, "bei {t}: B bei {tb} statt {}", 2.0 * t);
            assert!(tb >= vorher - 1e-9, "rückwärts bei {t}");
            // das angezeigte Tempo ist die Steigung der Zeit von B
            let tempo = v.tempo_b(t).unwrap();
            let steigung = (v.folgen(t + 0.01).unwrap().0 - tb) / 0.01;
            assert!((tempo - steigung).abs() < 0.05, "bei {t}: Tempo {tempo}, Steigung {steigung}");
            vorher = tb;
            t += 0.25;
        }
    }

    #[test]
    fn kurze_beruehrung_verschiedener_wege() {
        // A geradeaus nach Norden. B biegt nach 400 m ab, fährt einen anderen Weg, berührt A's Strecke unterwegs nur
        // kurz (60 m in gleicher Richtung) und kommt bei 1600 m wieder dazu. Die Berührung darf B nicht einrasten
        // lassen (sonst springt es hin und her); das Tempo von B ändert sich gleitend.
        let a = linienzug(&[(0.0, 0.0), (0.0, 2000.0)], 20.0, 0.0, (f64::MAX, f64::MAX));
        let zug_b = [
            (0.0, 0.0),
            (0.0, 400.0),
            (300.0, 400.0),
            (300.0, 950.0),
            (0.0, 950.0),
            (0.0, 1010.0),
            (300.0, 1010.0),
            (300.0, 1600.0),
            (0.0, 1600.0),
            (0.0, 2000.0),
        ];
        let b = linienzug(&zug_b, 15.0, 0.0, (f64::MAX, f64::MAX));
        let v = Vergleich::neu(&a, 0.0, &b, 0.0).unwrap();
        for k in 0..=200 {
            let t = 25.0 + k as f64 * 0.25;
            assert_ne!(v.folgen(t).unwrap().1, Lauf::Ortsgleich, "bei {t} ortsgleich – die Berührung zählt");
        }
        let mut vorher: Option<f64> = None;
        let mut k = 0;
        while (k as f64) * 0.25 < 95.0 {
            let t = k as f64 * 0.25;
            let tempo = v.tempo_b(t).unwrap();
            if let Some(p) = vorher {
                assert!((tempo - p).abs() < 0.15, "Tempo springt bei {t}: {p} → {tempo}");
            }
            vorher = Some(tempo);
            k += 1;
        }
    }

    #[test]
    fn ohne_gps_gestreckt() {
        // A 100 s ab 10 s, B 50 s ab 0 s: B läuft halb so schnell und kommt zugleich am Ende an
        let v = Vergleich::gestreckt(&[], 10.0, 110.0, 0.0, 50.0).unwrap();
        assert!(v.ohne_gps);
        let (t, lauf) = v.folgen(60.0).unwrap();
        assert!((t - 25.0).abs() < 1e-9 && lauf == Lauf::Gestreckt);
        assert!((v.tempo_b(60.0).unwrap() - 0.5).abs() < 1e-6);
        // am Ende knickt die Zuordnung (danach Tempo 1): geglättet bis zu einer Sekunde daneben
        assert!((v.folgen(110.0).unwrap().0 - 50.0).abs() < 1.0);
        // davor im Tempo von A, aber nicht vor den Anfang von B
        assert_eq!(v.folgen(8.0), None);
        assert!(v.strecke(60.0).is_none() && v.unterschied(60.0).is_some());
        assert!(Vergleich::gestreckt(&[], 10.0, 5.0, 0.0, 50.0).is_none());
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
        // das Tempo von B geht an der Ampel gleitend auf 0 und wieder hoch – kein Hin- und Herspringen
        let mut vorher = v.tempo_b(0.0).unwrap();
        for k in 1..500 {
            let t = k as f64 * 0.25;
            let tempo = v.tempo_b(t).unwrap();
            assert!((tempo - vorher).abs() < 0.1, "Tempo springt bei {t}: {vorher} → {tempo}");
            vorher = tempo;
        }
        assert!(v.tempo_b(50.0).unwrap() < 0.05, "B steht, solange A wartet");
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
