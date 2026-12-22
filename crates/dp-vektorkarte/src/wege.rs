//! Wegsuche auf dem Straßennetz der Offline-Karte: Fehlen GPS-Punkte (Tunnel), wird geprüft, ob zwischen dem letzten
//! Punkt davor und dem ersten danach **genau ein sinnvoller Weg** liegt – dann gilt er als gefahren.
//!
//! Vorgehen: Straßen (Ebene `roads`, ohne Fußwege) der Kacheln um beide Punkte lesen, an der Kachelkante exakt
//! zuschneiden (so treffen sich die Stücke benachbarter Kacheln), Knoten näher als [`VERSCHMELZEN_M`] verbinden,
//! kürzesten Weg suchen. Danach einen zweiten Weg, der den ersten meidet: Ist er kaum länger und verläuft er
//! deutlich woanders, ist der Weg nicht eindeutig. Zwei Richtungsfahrbahnen derselben Straße zählen als ein Weg.

use crate::mvt::{self, Typ, Wert};
use crate::pmtiles::{Archiv, Quelle};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// In dieser Stufe wird gesucht (alle Straßen; eine Kachel ist in Mitteleuropa rund 1,5 km breit).
const ZOOM: u8 = 14;
/// Knoten so nah beieinander gelten als derselbe (Rundung der Kachelkoordinaten, Kachelkanten).
const VERSCHMELZEN_M: f64 = 2.0;
/// So weit darf ein Punkt höchstens von einer Straße entfernt liegen.
const ANDOCKEN_M: f64 = 60.0;
/// Ein anderer Weg zählt, wenn er höchstens so viel länger ist …
const ANDERER_LAENGER: f64 = 1.3;
/// … und irgendwo so weit vom ersten abweicht (Richtungsfahrbahnen liegen enger beieinander).
const ANDERER_ABSTAND_M: f64 = 150.0;
/// Höchstens so viele Kacheln je Suche (sonst ist die Lücke zu groß für eine sichere Annahme).
const MAX_KACHELN: usize = 64;

/// Punkt in Metern (Ost, Nord) relativ zum Bezugspunkt.
type Xy = (f64, f64);

/// Straßenlinien einer Kachel (Breite, Länge).
type Linien = std::sync::Arc<Vec<Vec<(f64, f64)>>>;

/// Sucht eindeutige Wege; gelesene Straßen werden je Kachel gemerkt.
pub struct Wegsuche<Q: Quelle> {
    archiv: Archiv<Q>,
    kacheln: std::sync::Mutex<HashMap<(u32, u32), Linien>>,
}

fn kachel_genau(lat: f64, lon: f64, z: u8) -> (f64, f64) {
    let n = f64::from(1u32 << z);
    let lat = lat.clamp(-85.05, 85.05).to_radians();
    ((lon + 180.0) / 360.0 * n, (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n)
}

fn geo(x: f64, y: f64, z: u8) -> (f64, f64) {
    let n = f64::from(1u32 << z);
    let lon = x / n * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y / n)).sinh().atan().to_degrees();
    (lat, lon)
}

/// Linienzug auf das Quadrat [0, ext]² zuschneiden (Liang–Barsky je Strecke); ergibt die Stücke darin.
fn zuschneiden(linie: &[(f64, f64)], ext: f64) -> Vec<Vec<(f64, f64)>> {
    let mut aus: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut offen = false;
    for w in linie.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        let mut drin = true;
        for (p, q) in [(-dx, x0), (dx, ext - x0), (-dy, y0), (dy, ext - y0)] {
            if p == 0.0 {
                if q < 0.0 {
                    drin = false;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            }
        }
        if !drin || t0 > t1 {
            offen = false;
            continue;
        }
        let a = (x0 + t0 * dx, y0 + t0 * dy);
        let b = (x0 + t1 * dx, y0 + t1 * dy);
        if !offen || t0 > 0.0 {
            aus.push(vec![a]);
        }
        if let Some(l) = aus.last_mut() {
            l.push(b);
        }
        offen = t1 >= 1.0;
    }
    aus.retain(|l| l.len() >= 2);
    aus
}

/// Abstand von `p` zur Strecke `a`–`b` und der Anteil (0..1) des nächsten Punkts darauf.
fn zur_strecke(p: Xy, a: Xy, b: Xy) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
    ((p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy), t)
}

fn laenge(weg: &[Xy]) -> f64 {
    weg.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()
}

/// Größter Abstand der Punkte von `b` (alle 20 m) zum Linienzug `a`.
fn abweichung(a: &[Xy], b: &[Xy]) -> f64 {
    let mut groesste = 0.0f64;
    for w in b.windows(2) {
        let n = ((w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) / 20.0).ceil().max(1.0) as usize;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let p = (w[0].0 + t * (w[1].0 - w[0].0), w[0].1 + t * (w[1].1 - w[0].1));
            let d = a.windows(2).map(|s| zur_strecke(p, s[0], s[1]).0).fold(f64::INFINITY, f64::min);
            groesste = groesste.max(d);
        }
    }
    groesste
}

/// Straßennetz als Graph (Knoten in Metern).
#[derive(Default)]
struct Netz {
    knoten: Vec<Xy>,
    nachbarn: Vec<Vec<(usize, f64)>>,
    kanten: Vec<(usize, usize)>,
    raster: HashMap<(i64, i64), Vec<usize>>,
}

impl Netz {
    fn knoten(&mut self, p: Xy) -> usize {
        let zelle = ((p.0 / VERSCHMELZEN_M).floor() as i64, (p.1 / VERSCHMELZEN_M).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(v) = self.raster.get(&(zelle.0 + dx, zelle.1 + dy)) {
                    for &i in v {
                        let q = self.knoten[i];
                        if (q.0 - p.0).hypot(q.1 - p.1) <= VERSCHMELZEN_M {
                            return i;
                        }
                    }
                }
            }
        }
        self.knoten.push(p);
        self.nachbarn.push(Vec::new());
        self.raster.entry(zelle).or_default().push(self.knoten.len() - 1);
        self.knoten.len() - 1
    }

    fn kante(&mut self, a: usize, b: usize) {
        if a == b {
            return;
        }
        let (p, q) = (self.knoten[a], self.knoten[b]);
        let l = (p.0 - q.0).hypot(p.1 - q.1);
        self.nachbarn[a].push((b, l));
        self.nachbarn[b].push((a, l));
        self.kanten.push((a, b));
    }

    /// Punkt an die nächste Straße andocken (neuer Knoten auf der Kante); `None`, wenn keine nah genug ist.
    fn andocken(&mut self, p: Xy) -> Option<usize> {
        let mut bester: Option<(f64, usize, usize, f64)> = None;
        for &(a, b) in &self.kanten {
            let (d, t) = zur_strecke(p, self.knoten[a], self.knoten[b]);
            if d <= ANDOCKEN_M && bester.is_none_or(|x| d < x.0) {
                bester = Some((d, a, b, t));
            }
        }
        let (_, a, b, t) = bester?;
        let (pa, pb) = (self.knoten[a], self.knoten[b]);
        let neu = self.knoten((pa.0 + t * (pb.0 - pa.0), pa.1 + t * (pb.1 - pa.1)));
        if neu != a && neu != b {
            // die Kante a–b durch a–neu–b ersetzen (sonst gälte sie als zweiter, gleich langer Weg)
            self.nachbarn[a].retain(|&(j, _)| j != b);
            self.nachbarn[b].retain(|&(j, _)| j != a);
            self.kanten.retain(|&(x, y)| (x, y) != (a, b) && (x, y) != (b, a));
            self.kante(neu, a);
            self.kante(neu, b);
        }
        Some(neu)
    }

    /// Kürzester Weg (Dijkstra); Kanten in `meiden` kosten etwas mehr als [`ANDERER_LAENGER`]-mal so viel – so findet
    /// die zweite Suche einen Weg, der höchstens so viel länger ist, auch wenn er teils mit dem ersten übereinstimmt;
    /// gibt es keinen, kommt der erste wieder heraus.
    fn kuerzester(
        &self,
        von: usize,
        nach: usize,
        meiden: &std::collections::HashSet<(usize, usize)>,
    ) -> Option<Vec<usize>> {
        let mut dist = vec![f64::INFINITY; self.knoten.len()];
        let mut vor = vec![usize::MAX; self.knoten.len()];
        let mut heap = BinaryHeap::new();
        dist[von] = 0.0;
        heap.push(Reverse((0u64, von)));
        while let Some(Reverse((d, i))) = heap.pop() {
            let d = f64::from_bits(d);
            if d > dist[i] {
                continue;
            }
            if i == nach {
                break;
            }
            for &(j, l) in &self.nachbarn[i] {
                let teuer = meiden.contains(&(i.min(j), i.max(j)));
                let nd = d + if teuer { l * (ANDERER_LAENGER + 0.01) } else { l };
                if nd < dist[j] {
                    dist[j] = nd;
                    vor[j] = i;
                    heap.push(Reverse((nd.to_bits(), j)));
                }
            }
        }
        if !dist[nach].is_finite() {
            return None;
        }
        let mut weg = vec![nach];
        while let Some(&l) = weg.last()
            && l != von
        {
            weg.push(vor[l]);
        }
        weg.reverse();
        Some(weg)
    }
}

impl<Q: Quelle> Wegsuche<Q> {
    pub fn neu(archiv: Archiv<Q>) -> Self {
        Self { archiv, kacheln: std::sync::Mutex::default() }
    }

    fn zoom(&self) -> Option<u8> {
        let (min, max) = (self.archiv.kopf.min_zoom, self.archiv.kopf.max_zoom);
        // ohne feine Stufen fehlen die meisten Straßen – dann lieber keine Annahme
        (max >= 13).then(|| ZOOM.min(max).max(min))
    }

    /// Straßen einer Kachel als Linienzüge (Breite, Länge), auf die Kachel zugeschnitten.
    fn strassen(&self, z: u8, x: u32, y: u32) -> std::sync::Arc<Vec<Vec<(f64, f64)>>> {
        if let Some(s) = self.kacheln.lock().ok().and_then(|k| k.get(&(x, y)).cloned()) {
            return s;
        }
        let mut aus = Vec::new();
        if let Ok(Some(d)) = self.archiv.kachel(z, x, y) {
            for e in mvt::lesen(&d).into_iter().filter(|e| e.name == "roads") {
                let ext = f64::from(e.extent);
                for o in e.objekte.iter().filter(|o| o.typ == Typ::Linie) {
                    let art = o.eigenschaft("kind").and_then(Wert::text).unwrap_or("");
                    if matches!(art, "path" | "rail" | "ferry" | "aerialway") {
                        continue;
                    }
                    for t in &o.teile {
                        let roh: Vec<(f64, f64)> = t.iter().map(|&(px, py)| (f64::from(px), f64::from(py))).collect();
                        for stueck in zuschneiden(&roh, ext) {
                            aus.push(
                                stueck
                                    .iter()
                                    .map(|&(px, py)| geo(f64::from(x) + px / ext, f64::from(y) + py / ext, z))
                                    .collect(),
                            );
                        }
                    }
                }
            }
        }
        let aus = std::sync::Arc::new(aus);
        if let Ok(mut k) = self.kacheln.lock() {
            k.insert((x, y), aus.clone());
        }
        aus
    }

    /// Der eindeutige Weg (Breite, Länge) von `a` nach `b`, höchstens `hoechstens_m` lang – oder `None`, wenn die
    /// Karte hier keine Straßen hat, kein Weg passt oder es mehrere sinnvolle gibt.
    pub fn eindeutiger_weg(&self, a: (f64, f64), b: (f64, f64), hoechstens_m: f64) -> Option<Vec<(f64, f64)>> {
        let z = self.zoom()?;
        // in Meter um a (für die kurzen Strecken genau genug)
        let m_lat = 111_195.0;
        let m_lon = 111_195.0 * a.0.to_radians().cos();
        let xy = |(la, lo): (f64, f64)| ((lo - a.1) * m_lon, (la - a.0) * m_lat);
        let geo_von = |(x, y): Xy| (a.0 + y / m_lat, a.1 + x / m_lon);
        let d = {
            let p = xy(b);
            p.0.hypot(p.1)
        };
        if d > hoechstens_m {
            return None;
        }
        // Umgebung: Umwege bis etwa ANDERER_LAENGER müssen darin liegen
        let rand = (0.5 * d).max(500.0);
        let (la0, la1) = (a.0.min(b.0) - rand / m_lat, a.0.max(b.0) + rand / m_lat);
        let (lo0, lo1) = (a.1.min(b.1) - rand / m_lon, a.1.max(b.1) + rand / m_lon);
        let (x0, y0) = kachel_genau(la1, lo0, z);
        let (x1, y1) = kachel_genau(la0, lo1, z);
        let (x0, y0, x1, y1) = (x0.floor() as u32, y0.floor() as u32, x1.floor() as u32, y1.floor() as u32);
        if ((x1 - x0 + 1) * (y1 - y0 + 1)) as usize > MAX_KACHELN {
            return None;
        }
        let mut netz = Netz::default();
        for x in x0..=x1 {
            for y in y0..=y1 {
                for linie in self.strassen(z, x, y).iter() {
                    let mut vorig: Option<usize> = None;
                    for &p in linie {
                        let k = netz.knoten(xy(p));
                        if let Some(v) = vorig {
                            netz.kante(v, k);
                        }
                        vorig = Some(k);
                    }
                }
            }
        }
        let von = netz.andocken(xy(a))?;
        let nach = netz.andocken(xy(b))?;
        let erster = netz.kuerzester(von, nach, &std::collections::HashSet::new())?;
        let weg: Vec<Xy> = erster.iter().map(|&i| netz.knoten[i]).collect();
        let l = laenge(&weg);
        if l > hoechstens_m {
            return None;
        }
        // weitere Wege suchen, die die bisherigen meiden; nah daneben liegende (Gegenfahrbahn, Spuren) kommen mit
        // auf die Liste und verdecken so keine echte Alternative
        let kanten = |w: &[usize]| w.windows(2).map(|w| (w[0].min(w[1]), w[0].max(w[1]))).collect::<Vec<_>>();
        let mut meiden: std::collections::HashSet<(usize, usize)> = kanten(&erster).into_iter().collect();
        for _ in 0..6 {
            let Some(weiterer) = netz.kuerzester(von, nach, &meiden) else { break };
            let anderer: Vec<Xy> = weiterer.iter().map(|&i| netz.knoten[i]).collect();
            if laenge(&anderer) > l * ANDERER_LAENGER {
                break;
            }
            if abweichung(&weg, &anderer) > ANDERER_ABSTAND_M {
                return None;
            }
            let neu = kanten(&weiterer);
            if neu.iter().all(|k| meiden.contains(k)) {
                break;
            }
            meiden.extend(neu);
        }
        Some(weg.into_iter().map(geo_von).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvt::kodieren::{Obj, ebene, kachel};
    use crate::pmtiles::{Kopf, kachel_id, schreiben};
    use std::io::Write;

    fn gz(d: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(d).unwrap();
        e.finish().unwrap()
    }

    /// Archiv mit Straßen (Linienzüge in Kachelkoordinaten 0..4096) je Kachel (x, y) der Stufe 14.
    /// Kachel (x, y) mit Straßen in Kachel-Einheiten.
    type Kachel = ((u32, u32), Vec<Vec<(i32, i32)>>);

    fn archiv(kacheln: &[Kachel]) -> Archiv<Vec<u8>> {
        let eintraege: Vec<(u64, Vec<u8>)> = kacheln
            .iter()
            .map(|((x, y), linien)| {
                let objekte: Vec<Obj> =
                    linien.iter().map(|l| Obj { typ: 2, tags: vec![(0, 0)], teile: vec![l.clone()] }).collect();
                (kachel_id(14, *x, *y), gz(&kachel(&[ebene("roads", &["kind"], &["highway"], &objekte)])))
            })
            .collect();
        let mut sortiert = eintraege;
        sortiert.sort_by_key(|e| e.0);
        Archiv::oeffnen(schreiben(
            &sortiert,
            &Kopf { kompression_kacheln: 2, kacheltyp: 1, min_zoom: 14, max_zoom: 14, ..Kopf::default() },
            b"{}",
        ))
        .unwrap()
    }

    const X: u32 = 8580;
    const Y: u32 = 5530;

    fn punkt(x: u32, y: u32, px: i32, py: i32) -> (f64, f64) {
        geo(f64::from(x) + f64::from(px) / 4096.0, f64::from(y) + f64::from(py) / 4096.0, 14)
    }

    /// Eine Straße quer über zwei Kacheln (Tunnel dazwischen): eindeutig, und die Kachelkante trennt sie nicht.
    #[test]
    fn eine_strasse_ueber_die_kachelkante() {
        // eine Linie (200, 2000) – (2500, 2100) – (7896, 2600) im Rahmen der ersten Kachel; wie in echten Kacheln ragt
        // jedes Stück 256 Einheiten über den Rand (Puffer) und endet dort ohne gemeinsamen Punkt
        let a = archiv(&[
            ((X, Y), vec![vec![(200, 2000), (2500, 2100), (4352, 2272)]]),
            ((X + 1, Y), vec![vec![(-256, 2224), (3800, 2600)]]),
        ]);
        let s = Wegsuche::neu(a);
        let von = punkt(X, Y, 400, 2010);
        let nach = punkt(X + 1, Y, 3600, 2581);
        let weg = s.eindeutiger_weg(von, nach, 10_000.0).expect("eindeutiger Weg");
        // folgt dem Knick: ein Punkt nahe (X, 2500/2100)
        let knick = punkt(X, Y, 2500, 2100);
        assert!(weg.iter().any(|p| (p.0 - knick.0).abs() < 2e-5 && (p.1 - knick.1).abs() < 2e-5), "{weg:?}");
        // zu lang für die Zeit: keine Annahme
        assert!(s.eindeutiger_weg(von, nach, 1000.0).is_none());
        // weit weg von jeder Straße: keine Annahme
        assert!(s.eindeutiger_weg(punkt(X, Y, 400, 600), nach, 10_000.0).is_none());
    }

    /// Zwei gleich lange Straßen weit auseinander: nicht eindeutig. Richtungsfahrbahnen nah beieinander: eindeutig.
    #[test]
    fn zwei_wege_sind_nicht_eindeutig() {
        // Raute: oben und unten herum, je 1,3 km auseinander
        let raute = archiv(&[(
            (X, Y),
            vec![vec![(200, 2000), (2000, 800), (3800, 2000)], vec![(200, 2000), (2000, 3200), (3800, 2000)]],
        )]);
        let s = Wegsuche::neu(raute);
        assert!(s.eindeutiger_weg(punkt(X, Y, 250, 2000), punkt(X, Y, 3750, 2000), 10_000.0).is_none());
        // Richtungsfahrbahnen: zwei Linien 40 Einheiten (rund 15 m) auseinander, an den Enden verbunden
        let doppelt = archiv(&[(
            (X, Y),
            vec![vec![(200, 2000), (3800, 2000)], vec![(200, 2000), (400, 2040), (3600, 2040), (3800, 2000)]],
        )]);
        let s = Wegsuche::neu(doppelt);
        assert!(s.eindeutiger_weg(punkt(X, Y, 250, 2000), punkt(X, Y, 3750, 2000), 10_000.0).is_some());
    }

    #[test]
    fn zuschneiden_an_der_kante() {
        let st = zuschneiden(&[(-100.0, 0.0), (100.0, 0.0), (100.0, 5000.0)], 4096.0);
        assert_eq!(st, vec![vec![(0.0, 0.0), (100.0, 0.0), (100.0, 4096.0)]]);
        let raus_rein = zuschneiden(&[(10.0, 10.0), (5000.0, 10.0), (5000.0, 20.0), (10.0, 20.0)], 4096.0);
        assert_eq!(raus_rein.len(), 2);
    }
}

#[cfg(test)]
mod echt {
    /// Mit einer echten Offline-Karte: `DP_ORTSKARTE=/pfad.pmtiles` – sucht Wege zwischen Punkten auf Straßen nahe der
    /// Demo-Runde (51,5° N / 7,5° O) und gibt Ergebnis und Dauer aus.
    #[test]
    fn wege_um_die_demo_runde() {
        let Some(p) = std::env::var_os("DP_ORTSKARTE") else { return };
        let a =
            crate::pmtiles::Archiv::oeffnen(crate::pmtiles::Datei::oeffnen(std::path::Path::new(&p)).unwrap()).unwrap();
        let s = super::Wegsuche::neu(a);
        // Punkte auf Straßen: jeweils der erste Punkt einer Autobahn- bzw. Hauptstraßen-Linie der Kacheln um die Mitte
        let z = 14;
        let (cx, cy) = super::kachel_genau(51.5, 7.5, z);
        let mut punkte: Vec<(String, (f64, f64))> = Vec::new();
        for dx in -1..=1i32 {
            for dy in -1..=1i32 {
                let (x, y) = ((cx as i32 + dx) as u32, (cy as i32 + dy) as u32);
                let Ok(Some(d)) = s.archiv.kachel(z, x, y) else { continue };
                for e in crate::mvt::lesen(&d).into_iter().filter(|e| e.name == "roads") {
                    for o in &e.objekte {
                        let art = o.eigenschaft("kind").and_then(crate::mvt::Wert::text).unwrap_or("").to_owned();
                        if !matches!(art.as_str(), "highway" | "major_road") {
                            continue;
                        }
                        if let Some(&(px, py)) = o.teile.first().and_then(|t| t.get(t.len() / 2)) {
                            let ext = f64::from(e.extent);
                            if (0.0..ext).contains(&f64::from(px)) && (0.0..ext).contains(&f64::from(py)) {
                                let g = super::geo(
                                    f64::from(x) + f64::from(px) / ext,
                                    f64::from(y) + f64::from(py) / ext,
                                    z,
                                );
                                punkte.push((art, g));
                            }
                        }
                    }
                }
            }
        }
        eprintln!("{} Punkte", punkte.len());
        let mut ja = 0;
        for (i, (art_a, a)) in punkte.iter().enumerate().step_by(7).take(12) {
            let (art_b, b) = &punkte[(i * 5 + 3) % punkte.len()];
            let t = std::time::Instant::now();
            let w = s.eindeutiger_weg(*a, *b, 6000.0);
            ja += usize::from(w.is_some());
            eprintln!("{art_a} → {art_b}: {:?} Punkte in {:.1?}", w.map(|w| w.len()), t.elapsed());
        }
        eprintln!("eindeutig: {ja}");
    }
}
