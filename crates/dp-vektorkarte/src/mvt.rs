//! Mapbox Vector Tile 2.1 dekodieren (Protobuf ohne Bibliothek – das Format ist klein).
//! Spezifikation: <https://github.com/mapbox/vector-tile-spec/tree/master/2.1>

/// Geometrieart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typ {
    Unbekannt,
    Punkt,
    Linie,
    Flaeche,
}

/// Eigenschaftswert.
#[derive(Debug, Clone, PartialEq)]
pub enum Wert {
    Text(String),
    Zahl(f64),
    Wahr(bool),
}

impl Wert {
    pub fn text(&self) -> Option<&str> {
        match self {
            Wert::Text(t) => Some(t),
            _ => None,
        }
    }

    pub fn zahl(&self) -> Option<f64> {
        match self {
            Wert::Zahl(z) => Some(*z),
            _ => None,
        }
    }
}

/// Ein Objekt einer Ebene: Geometrie in Kachelkoordinaten (0..extent), Linienzüge bzw. Ringe.
#[derive(Debug, Clone, PartialEq)]
pub struct Objekt {
    pub typ: Typ,
    pub eigenschaften: Vec<(String, Wert)>,
    pub teile: Vec<Vec<(i32, i32)>>,
}

impl Objekt {
    pub fn eigenschaft(&self, name: &str) -> Option<&Wert> {
        self.eigenschaften.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    /// Mögliche Namen eines Orts, bevorzugte zuerst: der Name vor Ort (`name`), dann deutsch, englisch und in
    /// lateinischer Umschrift – ohne doppelte. Wer in einer Schrift ohne passende Zeichen schreiben müsste, nimmt
    /// den ersten darstellbaren.
    pub fn namen(&self) -> Vec<String> {
        let mut aus: Vec<String> = Vec::new();
        for k in ["name", "name:de", "name:en", "name:latin", "pgf:name"] {
            if let Some(t) = self.eigenschaft(k).and_then(Wert::text).map(str::trim)
                && !t.is_empty()
                && !aus.iter().any(|a| a == t)
            {
                aus.push(t.to_owned());
            }
        }
        aus
    }
}

/// Nur lateinische Schrift (mit Akzenten), Ziffern, Leer- und Satzzeichen – darstellbar mit jeder üblichen Schrift
/// und als Teil eines Dateinamens lesbar.
pub fn lateinisch(s: &str) -> bool {
    s.chars().all(|c| c.is_ascii() || matches!(c as u32, 0x00A0..=0x024F | 0x1E00..=0x1EFF | 0x2010..=0x2027))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ebene {
    pub name: String,
    pub extent: u32,
    pub objekte: Vec<Objekt>,
}

struct Leser<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Leser<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut n = 0u64;
        for s in (0..64).step_by(7) {
            let b = *self.d.get(self.p)?;
            self.p += 1;
            n |= u64::from(b & 0x7f) << s;
            if b & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }

    /// (Feldnummer, Drahttyp)
    fn feld(&mut self) -> Option<(u32, u8)> {
        let k = self.varint()?;
        Some(((k >> 3) as u32, (k & 7) as u8))
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = self.varint()? as usize;
        let b = self.d.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(b)
    }

    fn ueberspringen(&mut self, typ: u8) -> Option<()> {
        match typ {
            0 => drop(self.varint()?),
            1 => self.p += 8,
            2 => drop(self.bytes()?),
            5 => self.p += 4,
            _ => return None,
        }
        (self.p <= self.d.len()).then_some(())
    }

    fn fertig(&self) -> bool {
        self.p >= self.d.len()
    }
}

fn gepackt(b: &[u8]) -> Option<Vec<u32>> {
    let mut l = Leser { d: b, p: 0 };
    let mut v = Vec::new();
    while !l.fertig() {
        v.push(l.varint()? as u32);
    }
    Some(v)
}

fn zickzack(n: u32) -> i32 {
    ((n >> 1) as i32) ^ -((n & 1) as i32)
}

fn wert_lesen(b: &[u8]) -> Option<Wert> {
    let mut l = Leser { d: b, p: 0 };
    let mut w = None;
    while !l.fertig() {
        let (f, t) = l.feld()?;
        w = Some(match (f, t) {
            (1, 2) => Wert::Text(String::from_utf8_lossy(l.bytes()?).into_owned()),
            (2, 5) => {
                let v = f32::from_le_bytes(l.d.get(l.p..l.p + 4)?.try_into().ok()?);
                l.p += 4;
                Wert::Zahl(f64::from(v))
            }
            (3, 1) => {
                let v = f64::from_le_bytes(l.d.get(l.p..l.p + 8)?.try_into().ok()?);
                l.p += 8;
                Wert::Zahl(v)
            }
            (4, 0) => Wert::Zahl(l.varint()? as i64 as f64),
            (5, 0) => Wert::Zahl(l.varint()? as f64),
            (6, 0) => Wert::Zahl(f64::from(zickzack(l.varint()? as u32))),
            (7, 0) => Wert::Wahr(l.varint()? != 0),
            (_, t) => {
                l.ueberspringen(t)?;
                continue;
            }
        });
    }
    w
}

/// Geometriebefehle → Linienzüge/Ringe (Ringe ohne doppelten Schlusspunkt).
fn geometrie(befehle: &[u32]) -> Vec<Vec<(i32, i32)>> {
    let (mut x, mut y) = (0i32, 0i32);
    let mut teile: Vec<Vec<(i32, i32)>> = Vec::new();
    let mut i = 0;
    while i < befehle.len() {
        let (id, anzahl) = (befehle[i] & 7, (befehle[i] >> 3) as usize);
        i += 1;
        match id {
            1 | 2 => {
                for _ in 0..anzahl {
                    let (Some(&dx), Some(&dy)) = (befehle.get(i), befehle.get(i + 1)) else { return teile };
                    i += 2;
                    x = x.wrapping_add(zickzack(dx));
                    y = y.wrapping_add(zickzack(dy));
                    if id == 1 {
                        teile.push(vec![(x, y)]);
                    } else if let Some(t) = teile.last_mut() {
                        t.push((x, y));
                    }
                }
            }
            7 => {} // ClosePath: Ring ist geschlossen
            _ => return teile,
        }
    }
    teile
}

fn objekt_lesen(b: &[u8], schluessel: &[String], werte: &[Wert]) -> Option<Objekt> {
    let mut l = Leser { d: b, p: 0 };
    let (mut tags, mut typ, mut geo) = (Vec::new(), Typ::Unbekannt, Vec::new());
    while !l.fertig() {
        match l.feld()? {
            (2, 2) => tags = gepackt(l.bytes()?)?,
            (3, 0) => {
                typ = match l.varint()? {
                    1 => Typ::Punkt,
                    2 => Typ::Linie,
                    3 => Typ::Flaeche,
                    _ => Typ::Unbekannt,
                }
            }
            (4, 2) => geo = gepackt(l.bytes()?)?,
            (_, t) => l.ueberspringen(t)?,
        }
    }
    let eigenschaften = tags
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|&[k, v]| Some((schluessel.get(k as usize)?.clone(), werte.get(v as usize)?.clone())))
        .collect();
    Some(Objekt { typ, eigenschaften, teile: geometrie(&geo) })
}

fn ebene_lesen(b: &[u8]) -> Option<Ebene> {
    let mut l = Leser { d: b, p: 0 };
    let (mut name, mut extent) = (String::new(), 4096u32);
    let (mut roh_objekte, mut schluessel, mut werte) = (Vec::new(), Vec::new(), Vec::new());
    while !l.fertig() {
        match l.feld()? {
            (1, 2) => name = String::from_utf8_lossy(l.bytes()?).into_owned(),
            (2, 2) => roh_objekte.push(l.bytes()?),
            (3, 2) => schluessel.push(String::from_utf8_lossy(l.bytes()?).into_owned()),
            (4, 2) => werte.push(wert_lesen(l.bytes()?).unwrap_or(Wert::Wahr(false))),
            (5, 0) => extent = l.varint()? as u32,
            (_, t) => l.ueberspringen(t)?,
        }
    }
    let objekte = roh_objekte.into_iter().filter_map(|o| objekt_lesen(o, &schluessel, &werte)).collect();
    Some(Ebene { name, extent: extent.max(1), objekte })
}

/// Eine Kachel (entpackt) dekodieren. Kaputte Ebenen werden übersprungen.
pub fn lesen(b: &[u8]) -> Vec<Ebene> {
    let mut l = Leser { d: b, p: 0 };
    let mut aus = Vec::new();
    while !l.fertig() {
        let Some((f, t)) = l.feld() else { break };
        if (f, t) == (3, 2) {
            let Some(e) = l.bytes() else { break };
            aus.extend(ebene_lesen(e));
        } else if l.ueberspringen(t).is_none() {
            break;
        }
    }
    aus
}

/// Minimaler Kodierer – nur für Tests (Kacheln mit bekanntem Inhalt bauen).
#[cfg(test)]
pub mod kodieren {
    fn varint(v: &mut Vec<u8>, mut n: u64) {
        loop {
            let b = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                v.push(b);
                return;
            }
            v.push(b | 0x80);
        }
    }

    fn feld_bytes(v: &mut Vec<u8>, f: u32, b: &[u8]) {
        varint(v, u64::from(f << 3 | 2));
        varint(v, b.len() as u64);
        v.extend_from_slice(b);
    }

    fn zz(n: i32) -> u32 {
        ((n << 1) ^ (n >> 31)) as u32
    }

    /// Objekt: Typ (1–3), Tags als (Schlüsselindex, Wertindex), Teile (absolute Koordinaten).
    pub struct Obj {
        pub typ: u32,
        pub tags: Vec<(u32, u32)>,
        pub teile: Vec<Vec<(i32, i32)>>,
    }

    /// Ebene mit Text-Werten.
    pub fn ebene(name: &str, schluessel: &[&str], werte: &[&str], objekte: &[Obj]) -> Vec<u8> {
        let mut e = Vec::new();
        varint(&mut e, 15 << 3);
        varint(&mut e, 2);
        feld_bytes(&mut e, 1, name.as_bytes());
        for o in objekte {
            let mut f = Vec::new();
            let mut tags = Vec::new();
            for (k, w) in &o.tags {
                varint(&mut tags, u64::from(*k));
                varint(&mut tags, u64::from(*w));
            }
            feld_bytes(&mut f, 2, &tags);
            varint(&mut f, 3 << 3);
            varint(&mut f, u64::from(o.typ));
            let mut g = Vec::new();
            let (mut x, mut y) = (0, 0);
            for t in &o.teile {
                varint(&mut g, 1 | (1 << 3));
                varint(&mut g, u64::from(zz(t[0].0 - x)));
                varint(&mut g, u64::from(zz(t[0].1 - y)));
                (x, y) = t[0];
                if t.len() > 1 {
                    varint(&mut g, u64::from(2 | ((t.len() as u32 - 1) << 3)));
                    for p in &t[1..] {
                        varint(&mut g, u64::from(zz(p.0 - x)));
                        varint(&mut g, u64::from(zz(p.1 - y)));
                        (x, y) = *p;
                    }
                }
                if o.typ == 3 {
                    varint(&mut g, 7 | (1 << 3));
                }
            }
            feld_bytes(&mut f, 4, &g);
            feld_bytes(&mut e, 2, &f);
        }
        for k in schluessel {
            feld_bytes(&mut e, 3, k.as_bytes());
        }
        for w in werte {
            let mut v = Vec::new();
            feld_bytes(&mut v, 1, w.as_bytes());
            feld_bytes(&mut e, 4, &v);
        }
        varint(&mut e, 5 << 3);
        varint(&mut e, 4096);
        e
    }

    /// Kachel aus Ebenen.
    pub fn kachel(ebenen: &[Vec<u8>]) -> Vec<u8> {
        let mut k = Vec::new();
        for e in ebenen {
            feld_bytes(&mut k, 3, e);
        }
        k
    }
}

#[cfg(test)]
mod tests {
    use super::kodieren::{Obj, ebene, kachel};
    use super::*;

    #[test]
    fn kachel_hin_und_zurueck() {
        let wasser = ebene(
            "water",
            &["kind"],
            &["lake"],
            &[Obj { typ: 3, tags: vec![(0, 0)], teile: vec![vec![(100, 100), (400, 100), (400, 400), (100, 400)]] }],
        );
        let strassen = ebene(
            "roads",
            &["kind", "name"],
            &["major_road", "Hauptstraße"],
            &[Obj { typ: 2, tags: vec![(0, 0), (1, 1)], teile: vec![vec![(0, 2048), (4096, 2048)]] }],
        );
        let e = lesen(&kachel(&[wasser, strassen]));
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].name.as_str(), e[0].extent), ("water", 4096));
        let o = &e[0].objekte[0];
        assert_eq!(o.typ, Typ::Flaeche);
        assert_eq!(o.teile, vec![vec![(100, 100), (400, 100), (400, 400), (100, 400)]]);
        assert_eq!(o.eigenschaft("kind").and_then(Wert::text), Some("lake"));
        let s = &e[1].objekte[0];
        assert_eq!((s.typ, s.eigenschaft("name").and_then(Wert::text)), (Typ::Linie, Some("Hauptstraße")));
        assert_eq!(s.teile[0], vec![(0, 2048), (4096, 2048)]);
    }

    #[test]
    fn kaputte_daten_brechen_nicht() {
        assert!(lesen(&[0xff, 0xff, 0xff]).is_empty());
        assert!(lesen(&[0x1a, 0x05, 0x0a]).is_empty());
    }
}
