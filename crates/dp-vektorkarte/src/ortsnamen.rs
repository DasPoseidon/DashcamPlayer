//! Ortsnamen ohne Netz: der nächste Ort (Stadt, Dorf, Stadtteil) zu einem Punkt aus den Beschriftungen der
//! Offline-Karte – „umgekehrtes Geocoding“ ohne Dienst im Internet.

use crate::mvt::{self, Typ, Wert};
use crate::pmtiles::{Archiv, Quelle};
use std::collections::HashMap;
use std::sync::Mutex;

/// In diesen Zoomstufen wird zuerst gesucht, zusammen (in Stufe 12 ist eine Kachel in Mitteleuropa rund 6 km breit).
/// Kleine Dörfer stehen erst in den feineren Kacheln; dort ist der Streifen der Offline-Karte aber schmaler – die
/// gröbere Stufe 12 findet das Ortsschild auch etwas abseits der Strecke.
const ZOOM: u8 = 12;
const ZOOM_FEIN: u8 = 14;
/// Findet sich dort nichts – die Offline-Karte hat feine Kacheln nur im Streifen um die Fahrten, das Ortsschild kann
/// daneben liegen –, wird in gröberen Stufen bis hierhin gesucht (dort stehen nur größere Orte).
const ZOOM_GROB: u8 = 8;
/// In den gröberen Stufen zählt ein Ort nur bis zu diesem Abstand.
const GROB_HOECHSTENS_M: f64 = 10_000.0;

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
    kacheln: Mutex<HashMap<(u8, u32, u32), Vec<Ort>>>,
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
        Self { archiv, kacheln: Mutex::default() }
    }

    fn orte_in(&self, z: u8, x: u32, y: u32) -> Vec<Ort> {
        if let Some(o) = self.kacheln.lock().ok().and_then(|k| k.get(&(z, x, y)).cloned()) {
            return o;
        }
        let mut orte = Vec::new();
        if let Ok(Some(d)) = self.archiv.kachel(z, x, y) {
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
                    let (lat, lon) = geo(f64::from(x) + f64::from(px) / ext, f64::from(y) + f64::from(py) / ext, z);
                    orte.push(Ort { name: name.to_owned(), lat, lon, art: art.to_owned() });
                }
            }
        }
        if let Ok(mut k) = self.kacheln.lock() {
            k.insert((z, x, y), orte.clone());
        }
        orte
    }

    /// Orte in der Kachel des Punkts und ihren acht Nachbarn in Stufe `z`.
    fn orte_um(&self, z: u8, lat: f64, lon: f64) -> Vec<Ort> {
        let (px, py) = kachel_genau(lat, lon, z);
        let n = 1i64 << z;
        let mut orte = Vec::new();
        for dx in -1..=1i64 {
            for dy in -1..=1i64 {
                let (x, y) = (px.floor() as i64 + dx, py.floor() as i64 + dy);
                if (0..n).contains(&x) && (0..n).contains(&y) {
                    orte.extend(self.orte_in(z, x as u32, y as u32));
                }
            }
        }
        orte
    }

    /// Die Schritte der Suche: erst die feinen Stufen zusammen, dann einzeln die gröberen (mit Höchstabstand) – je die
    /// Orte um den Punkt.
    fn stufen(&self, lat: f64, lon: f64) -> impl Iterator<Item = (Vec<Ort>, f64)> + '_ {
        let (min, max) = (self.archiv.kopf.min_zoom, self.archiv.kopf.max_zoom.max(self.archiv.kopf.min_zoom));
        let fein_bis = ZOOM_FEIN.clamp(min, max);
        let fein_ab = ZOOM.clamp(min, fein_bis);
        let grob = ZOOM_GROB.max(min).min(fein_ab);
        let fein = std::iter::once((fein_ab..=fein_bis).collect::<Vec<u8>>()).map(move |zs| {
            (zs.into_iter().flat_map(|z| self.orte_um(z, lat, lon)).collect::<Vec<Ort>>(), f64::INFINITY)
        });
        let grob = (grob..fein_ab).rev().map(move |z| (self.orte_um(z, lat, lon), GROB_HOECHSTENS_M));
        fein.chain(grob)
    }

    /// Nächster Ort zu (Breite, Länge): Stadtteile zählen innerhalb von 1,5 km, sonst die nächste Stadt bzw. das
    /// nächste Dorf (höchstens etwa eine Kachel entfernt). `None` außerhalb der Karte.
    pub fn naechster(&self, lat: f64, lon: f64) -> Option<Ort> {
        self.stufen(lat, lon).find_map(|(kandidaten, hoechstens)| {
            let naechst = |art: &dyn Fn(&str) -> bool| {
                kandidaten
                    .iter()
                    .filter(|o| art(&o.art))
                    .map(|o| (abstand_m((lat, lon), (o.lat, o.lon)), o.clone()))
                    .filter(|(d, _)| *d <= hoechstens)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            };
            match naechst(&|a| a != "locality") {
                Some((d, o)) if d <= 1500.0 => Some(o),
                _ => naechst(&|a| a == "locality").map(|(_, o)| o),
            }
        })
    }

    /// Hat die Karte an diesem Punkt feine Kacheln (Stufe 12)? Sonst liegt er außerhalb des geladenen Streifens –
    /// dort stehen nur größere Orte.
    pub fn abgedeckt(&self, lat: f64, lon: f64) -> bool {
        let (min, max) = (self.archiv.kopf.min_zoom, self.archiv.kopf.max_zoom.max(self.archiv.kopf.min_zoom));
        let z = ZOOM.clamp(min, max);
        let (x, y) = kachel_genau(lat, lon, z);
        matches!(self.archiv.kachel(z, x.floor() as u32, y.floor() as u32), Ok(Some(_)))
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
        self.stufen(lat, lon).find_map(|(kandidaten, hoechstens)| {
            kandidaten
                .into_iter()
                .filter(|o| o.art == "locality")
                .map(|o| (abstand_m((lat, lon), (o.lat, o.lon)), o))
                .filter(|(d, _)| *d <= hoechstens)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, o)| o)
        })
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
    /// Liegt das Ortsschild außerhalb der feinen Kacheln (Streifen um die Fahrt), hilft die gröbere Stufe.
    #[test]
    fn ort_aus_groeberer_stufe() {
        let (x, y) = (2133, 1361);
        let leer = ebene("places", &["kind", "name"], &["locality", "x"], &[]);
        // Stufe 10: Kachel (533, 340) enthält 12/(2133, 1361); der Ort liegt in der Nachbarkachel (Stufe 12), die fehlt
        let ort = |px: i32, py: i32| {
            ebene(
                "places",
                &["kind", "name"],
                &["locality", "Nachbarstadt"],
                &[Obj { typ: 1, tags: vec![(0, 0), (1, 1)], teile: vec![vec![(px, py)]] }],
            )
        };
        let (x10, y10) = (x / 4, y / 4);
        let archiv = Archiv::oeffnen(schreiben(
            &[(kachel_id(10, x10, y10), gz(&kachel(&[ort(1000, 1000)]))), (kachel_id(12, x, y), gz(&kachel(&[leer])))],
            &Kopf { kompression_kacheln: 2, kacheltyp: 1, min_zoom: 0, max_zoom: 12, ..Kopf::default() },
            b"{}",
        ))
        .unwrap();
        let s = Ortssuche::neu(archiv);
        let mitte = geo(f64::from(x) + 0.5, f64::from(y) + 0.5, 12);
        assert_eq!(s.beschreibung(mitte.0, mitte.1).as_deref(), Some("Nachbarstadt"));
        // zu weit weg zählt die grobe Stufe nicht
        let fern = geo(f64::from(x10) + 2.9, f64::from(y10) + 2.9, 10);
        assert!(s.beschreibung(fern.0, fern.1).is_none());
    }

    /// Kleine Dörfer stehen erst in den feineren Kacheln (Bericht 2026-12-22: GPS und Offline-Karte da, kein Ort).
    #[test]
    fn dorf_nur_in_feiner_stufe() {
        let (x, y) = (2133, 1361);
        let leer = || ebene("places", &["kind", "name"], &["locality", "x"], &[]);
        let dorf = ebene(
            "places",
            &["kind", "name"],
            &["locality", "Kleindorf"],
            &[Obj { typ: 1, tags: vec![(0, 0), (1, 1)], teile: vec![vec![(2048, 2048)]] }],
        );
        let (x14, y14) = (x * 4 + 1, y * 4 + 1);
        let archiv = Archiv::oeffnen(schreiben(
            &[
                (kachel_id(12, x, y), gz(&kachel(&[leer()]))),
                (kachel_id(13, x * 2, y * 2), gz(&kachel(&[leer()]))),
                (kachel_id(14, x14, y14), gz(&kachel(&[dorf]))),
            ],
            &Kopf { kompression_kacheln: 2, kacheltyp: 1, min_zoom: 12, max_zoom: 15, ..Kopf::default() },
            b"{}",
        ))
        .unwrap();
        let s = Ortssuche::neu(archiv);
        let nah = geo(f64::from(x14) + 0.4, f64::from(y14) + 0.6, 14);
        assert_eq!(s.beschreibung(nah.0, nah.1).as_deref(), Some("Kleindorf"));
        assert!(s.abgedeckt(nah.0, nah.1));
        let fern = geo(f64::from(x) + 5.5, f64::from(y) + 0.5, 12);
        assert!(!s.abgedeckt(fern.0, fern.1), "außerhalb des Streifens");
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
