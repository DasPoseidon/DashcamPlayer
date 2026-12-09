//! Ortsnamen ohne Netz: der nächste Ort (Stadt, Dorf, Stadtteil) zu einem Punkt aus den Beschriftungen der
//! Offline-Karte – „umgekehrtes Geocoding“ ohne Dienst im Internet.

use crate::mvt::{self, Typ, Wert};
use crate::pmtiles::{Archiv, Quelle};
use std::collections::HashMap;
use std::sync::Mutex;

/// In dieser Zoomstufe wird gesucht (eine Kachel ist in Mitteleuropa rund 6 km breit).
const ZOOM: u8 = 12;

/// Ein Ort aus der Karte.
#[derive(Debug, Clone, PartialEq)]
pub struct Ort {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// `locality` (Stadt/Dorf) oder `neighbourhood`/`macrohood` (Stadtteil).
    pub art: String,
}

/// Sucht Ortsnamen; gelesene Kacheln werden gemerkt.
pub struct Ortssuche<Q: Quelle> {
    archiv: Archiv<Q>,
    zoom: u8,
    kacheln: Mutex<HashMap<(u32, u32), Vec<Ort>>>,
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

fn abstand_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let dy = (b.0 - a.0) * 111_195.0;
    let dx = (b.1 - a.1) * 111_195.0 * ((a.0 + b.0) / 2.0).to_radians().cos();
    dx.hypot(dy)
}

impl<Q: Quelle> Ortssuche<Q> {
    pub fn neu(archiv: Archiv<Q>) -> Self {
        let zoom = ZOOM.clamp(archiv.kopf.min_zoom, archiv.kopf.max_zoom.max(archiv.kopf.min_zoom));
        Self { archiv, zoom, kacheln: Mutex::default() }
    }

    fn orte_in(&self, x: u32, y: u32) -> Vec<Ort> {
        if let Some(o) = self.kacheln.lock().ok().and_then(|k| k.get(&(x, y)).cloned()) {
            return o;
        }
        let mut orte = Vec::new();
        if let Ok(Some(d)) = self.archiv.kachel(self.zoom, x, y) {
            for e in mvt::lesen(&d).into_iter().filter(|e| e.name == "places") {
                let ext = f64::from(e.extent);
                for o in e.objekte.iter().filter(|o| o.typ == Typ::Punkt) {
                    let art = o.eigenschaft("kind").and_then(Wert::text).unwrap_or("");
                    if !matches!(art, "locality" | "neighbourhood" | "macrohood") {
                        continue;
                    }
                    // in lateinischer Schrift, wo es einen solchen Namen gibt (Fahrtnamen, Dateinamen)
                    let namen = o.namen();
                    let name = namen.iter().find(|n| mvt::lateinisch(n)).or(namen.first());
                    let (Some(name), Some(&(px, py))) = (name, o.teile.first().and_then(|t| t.first())) else {
                        continue;
                    };
                    if !(0.0..ext).contains(&f64::from(px)) || !(0.0..ext).contains(&f64::from(py)) {
                        continue; // liegt im Rand der Nachbarkachel – dort wird er gefunden
                    }
                    let (lat, lon) =
                        geo(f64::from(x) + f64::from(px) / ext, f64::from(y) + f64::from(py) / ext, self.zoom);
                    orte.push(Ort { name: name.to_owned(), lat, lon, art: art.to_owned() });
                }
            }
        }
        if let Ok(mut k) = self.kacheln.lock() {
            k.insert((x, y), orte.clone());
        }
        orte
    }

    /// Nächster Ort zu (Breite, Länge): Stadtteile zählen innerhalb von 1,5 km, sonst die nächste Stadt bzw. das
    /// nächste Dorf (höchstens etwa eine Kachel entfernt). `None` außerhalb der Karte.
    pub fn naechster(&self, lat: f64, lon: f64) -> Option<Ort> {
        let (px, py) = kachel_genau(lat, lon, self.zoom);
        let n = 1i64 << self.zoom;
        let mut kandidaten = Vec::new();
        for dx in -1..=1i64 {
            for dy in -1..=1i64 {
                let (x, y) = (px.floor() as i64 + dx, py.floor() as i64 + dy);
                if (0..n).contains(&x) && (0..n).contains(&y) {
                    kandidaten.extend(self.orte_in(x as u32, y as u32));
                }
            }
        }
        let mit_abstand = |o: &Ort| (abstand_m((lat, lon), (o.lat, o.lon)), o.clone());
        let naechst = |art: &dyn Fn(&str) -> bool| {
            kandidaten.iter().filter(|o| art(&o.art)).map(mit_abstand).min_by(|a, b| a.0.total_cmp(&b.0))
        };
        match naechst(&|a| a != "locality") {
            Some((d, o)) if d <= 1500.0 => Some(o),
            _ => naechst(&|a| a == "locality").map(|(_, o)| o),
        }
    }

    /// Kurze Ortsangabe: „Stadtteil, Stadt“, nur die Stadt oder nur der Stadtteil.
    pub fn beschreibung(&self, lat: f64, lon: f64) -> Option<String> {
        let teil = self.naechster(lat, lon);
        let stadt = self.naechste_stadt(lat, lon);
        match (teil, stadt) {
            (Some(t), Some(s)) if t.art != "locality" && t.name != s.name => Some(format!("{}, {}", t.name, s.name)),
            (Some(t), _) => Some(t.name),
            (None, s) => s.map(|s| s.name),
        }
    }

    /// Nächste Stadt bzw. nächstes Dorf.
    pub fn naechste_stadt(&self, lat: f64, lon: f64) -> Option<Ort> {
        let (px, py) = kachel_genau(lat, lon, self.zoom);
        let n = 1i64 << self.zoom;
        let mut beste: Option<(f64, Ort)> = None;
        for dx in -1..=1i64 {
            for dy in -1..=1i64 {
                let (x, y) = (px.floor() as i64 + dx, py.floor() as i64 + dy);
                if !(0..n).contains(&x) || !(0..n).contains(&y) {
                    continue;
                }
                for o in self.orte_in(x as u32, y as u32).into_iter().filter(|o| o.art == "locality") {
                    let d = abstand_m((lat, lon), (o.lat, o.lon));
                    if beste.as_ref().is_none_or(|(b, _)| d < *b) {
                        beste = Some((d, o));
                    }
                }
            }
        }
        beste.map(|(_, o)| o)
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

    #[test]
    fn naechster_ort() {
        // Kachel 12/2133/1361 (Ruhrgebiet): Stadt in der Mitte, Stadtteil oben links
        let (x, y) = (2133, 1361);
        let orte = ebene(
            "places",
            &["kind", "name"],
            &["locality", "Großstadt", "neighbourhood", "Altstadt"],
            &[
                Obj { typ: 1, tags: vec![(0, 0), (1, 1)], teile: vec![vec![(2048, 2048)]] },
                Obj { typ: 1, tags: vec![(0, 2), (1, 3)], teile: vec![vec![(400, 400)]] },
            ],
        );
        let archiv = Archiv::oeffnen(schreiben(
            &[(kachel_id(12, x, y), gz(&kachel(&[orte])))],
            &Kopf { kompression_kacheln: 2, kacheltyp: 1, min_zoom: 12, max_zoom: 12, ..Kopf::default() },
            b"{}",
        ))
        .unwrap();
        let s = Ortssuche::neu(archiv);
        let mitte = geo(f64::from(x) + 0.5, f64::from(y) + 0.5, 12);
        let oben_links = geo(f64::from(x) + 0.1, f64::from(y) + 0.1, 12);
        assert_eq!(s.naechster(mitte.0, mitte.1).unwrap().name, "Großstadt");
        assert_eq!(s.naechster(oben_links.0, oben_links.1).unwrap().name, "Altstadt");
        assert_eq!(s.beschreibung(oben_links.0, oben_links.1).unwrap(), "Altstadt, Großstadt");
        assert_eq!(s.beschreibung(mitte.0, mitte.1).unwrap(), "Großstadt");
        // weit weg: keine Kachel → nichts
        assert!(s.naechster(10.0, 10.0).is_none());
    }
    /// Ein Ort in fremder Schrift: für Fahrt- und Dateinamen der lateinische Name, sonst der vor Ort.
    #[test]
    fn lateinischer_name_bevorzugt() {
        let (x, y) = (2133, 1361);
        let orte = ebene(
            "places",
            &["kind", "name", "name:de"],
            &["locality", "Αθήνα", "Athen", "ქუთაისი"],
            &[
                Obj { typ: 1, tags: vec![(0, 0), (1, 1), (2, 2)], teile: vec![vec![(2048, 2048)]] },
                Obj { typ: 1, tags: vec![(0, 0), (1, 3)], teile: vec![vec![(400, 400)]] },
            ],
        );
        let archiv = Archiv::oeffnen(schreiben(
            &[(kachel_id(12, x, y), gz(&kachel(&[orte])))],
            &Kopf { kompression_kacheln: 2, kacheltyp: 1, min_zoom: 12, max_zoom: 12, ..Kopf::default() },
            b"{}",
        ))
        .unwrap();
        let s = Ortssuche::neu(archiv);
        let mitte = geo(f64::from(x) + 0.5, f64::from(y) + 0.5, 12);
        let oben_links = geo(f64::from(x) + 0.1, f64::from(y) + 0.1, 12);
        assert_eq!(s.naechster(mitte.0, mitte.1).unwrap().name, "Athen");
        // ohne lateinischen Namen bleibt der Name vor Ort
        assert_eq!(s.naechster(oben_links.0, oben_links.1).unwrap().name, "ქუთაისი");
        assert!(mvt::lateinisch("Köln-Mülheim (Süd)") && mvt::lateinisch("Łódź") && !mvt::lateinisch("Αθήνα"));
    }
}

#[cfg(test)]
mod echt {
    /// Mit einer echten Offline-Karte: `DP_ORTSKARTE=/pfad.pmtiles` – gibt die Orte entlang der Demo-Runde aus.
    #[test]
    fn orte_der_demo_runde() {
        let Some(p) = std::env::var_os("DP_ORTSKARTE") else { return };
        let a =
            crate::pmtiles::Archiv::oeffnen(crate::pmtiles::Datei::oeffnen(std::path::Path::new(&p)).unwrap()).unwrap();
        let s = super::Ortssuche::neu(a);
        for i in (0..360).step_by(45) {
            let w = f64::from(i).to_radians();
            let (la, lo) = (51.5 + 0.01 * w.sin(), 7.5 + 0.016 * w.cos());
            eprintln!("{i:3}°: {:?}", s.beschreibung(la, lo));
        }
    }
}
