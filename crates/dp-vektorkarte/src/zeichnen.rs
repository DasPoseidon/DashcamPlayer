//! Eine Vektorkachel als Bild zeichnen – heller oder dunkler Stil passend zum Erscheinungsbild des Players, Ebenen des Protomaps-Basiskartenschemas
//! (`earth`, `landcover`, `landuse`, `water`, `buildings`, `roads`, `transit`, `boundaries`, `places`).
//! Ortsnamen werden nicht ins Bild gemalt, sondern als [`Beschriftung`] zurückgegeben (die Oberfläche schreibt sie
//! mit ihrer eigenen Schrift).

use crate::mvt::{Ebene, Objekt, Typ, Wert};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Ortsname an einer Stelle der Kachel (0..1).
#[derive(Debug, Clone, PartialEq)]
pub struct Beschriftung {
    pub x: f32,
    pub y: f32,
    pub text: String,
    /// Andere Namen desselben Orts (deutsch, englisch, lateinische Umschrift) – falls die Schrift der Oberfläche
    /// die Zeichen von `text` nicht hat.
    pub alternativen: Vec<String>,
    /// 0 = Land, 1 = Region, 2 = Stadt/Ort, 3 = Ortsteil
    pub rang: u8,
}

/// Gezeichnete Kachel (RGBA, vormultipliziert).
pub struct Gezeichnet {
    pub groesse: u32,
    pub rgba: Vec<u8>,
    pub beschriftungen: Vec<Beschriftung>,
}

fn farbe(rgb: u32) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
}

/// Farben eines Kartenstils (0xRRGGBB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stil {
    pub land: u32,
    pub wasser: u32,
    pub wald: u32,
    pub wiese: u32,
    pub stadtgebiet: u32,
    pub park: u32,
    pub friedhof: u32,
    pub wohnen: u32,
    pub gewerbe: u32,
    pub einrichtung: u32,
    pub fussgaenger: u32,
    pub gebaeude: u32,
    pub autobahn: u32,
    pub hauptstrasse: u32,
    pub strasse: u32,
    pub nebenstrasse: u32,
    pub weg: u32,
    pub bahn: u32,
    pub grenze: u32,
    /// Dunkler Stil (für die Beschriftung: helle Schrift mit dunklem Rand).
    pub dunkel: bool,
}

impl Stil {
    pub const DUNKEL: Stil = Stil {
        land: 0x1b2027,
        wasser: 0x17324a,
        wald: 0x1d2a21,
        wiese: 0x1e241f,
        stadtgebiet: 0x1f2329,
        park: 0x1f3226,
        friedhof: 0x222c25,
        wohnen: 0x20242b,
        gewerbe: 0x23252b,
        einrichtung: 0x262a31,
        fussgaenger: 0x24282f,
        gebaeude: 0x2b3038,
        autobahn: 0x8a7640,
        hauptstrasse: 0x66707c,
        strasse: 0x535b66,
        nebenstrasse: 0x434a54,
        weg: 0x3a4048,
        bahn: 0x3f3f46,
        grenze: 0x5a5466,
        dunkel: true,
    };
    pub const HELL: Stil = Stil {
        land: 0xf2efe9,
        wasser: 0xaad3df,
        wald: 0xd3e5c4,
        wiese: 0xe6edd8,
        stadtgebiet: 0xebe8e3,
        park: 0xc9e4b8,
        friedhof: 0xd3e1cc,
        wohnen: 0xe9e6e1,
        gewerbe: 0xe6e0e4,
        einrichtung: 0xf0e4dc,
        fussgaenger: 0xeeeae4,
        gebaeude: 0xd9d2ca,
        autobahn: 0xe3a24a,
        hauptstrasse: 0xb3aa9c,
        strasse: 0xc4bdb2,
        nebenstrasse: 0xd2ccc2,
        weg: 0xc9c0b3,
        bahn: 0xaaa4aa,
        grenze: 0xa494b4,
        dunkel: false,
    };
}

fn flaeche(o: &Objekt, ebene: &str, st: &Stil) -> Option<u32> {
    let art = o.eigenschaft("kind").and_then(Wert::text).unwrap_or("");
    Some(match ebene {
        "earth" => st.land,
        "water" => st.wasser,
        "landcover" => match art {
            "forest" => st.wald,
            "grassland" | "farmland" | "scrub" => st.wiese,
            "urban_area" => st.stadtgebiet,
            _ => return None,
        },
        "landuse" => match art {
            "park" | "forest" | "wood" | "nature_reserve" | "garden" | "golf_course" | "grass" | "meadow" => st.park,
            "cemetery" => st.friedhof,
            "residential" | "neighbourhood" => st.wohnen,
            "industrial" | "commercial" | "retail" | "railway" => st.gewerbe,
            "hospital" | "school" | "university" | "college" => st.einrichtung,
            "pedestrian" | "platform" => st.fussgaenger,
            _ => return None,
        },
        "buildings" => st.gebaeude,
        _ => return None,
    })
}

/// Linienstil (Farbe, Breite in px bei 512 px je Kachel).
fn linie(o: &Objekt, ebene: &str, zoom: u8, st: &Stil) -> Option<(u32, f32)> {
    let art = o.eigenschaft("kind").and_then(Wert::text).unwrap_or("");
    let f = (f32::from(zoom) - 8.0).clamp(0.6, 8.0) / 3.0;
    Some(match ebene {
        "water" => (st.wasser, 1.2 * f),
        "roads" => match art {
            "highway" => (st.autobahn, 3.0 * f),
            "major_road" => (st.hauptstrasse, 2.4 * f),
            "medium_road" => (st.strasse, 1.8 * f),
            "minor_road" => (st.nebenstrasse, 1.3 * f),
            "path" => (st.weg, 0.7 * f),
            _ => (st.weg, 0.8 * f),
        },
        "transit" => (st.bahn, 1.0 * f),
        "boundaries" => (st.grenze, 1.0),
        _ => return None,
    })
}

fn pfad(o: &Objekt, s: f32, schliessen: bool) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for t in &o.teile {
        let mut it = t.iter();
        let &(x, y) = it.next()?;
        pb.move_to(x as f32 * s, y as f32 * s);
        for &(x, y) in it {
            pb.line_to(x as f32 * s, y as f32 * s);
        }
        if schliessen {
            pb.close();
        }
    }
    pb.finish()
}

/// Kachel zeichnen. `groesse` in Pixeln (z. B. 512), `zoom` steuert Linienbreiten und welche Namen erscheinen.
pub fn zeichnen(ebenen: &[Ebene], groesse: u32, zoom: u8, stil: &Stil) -> Gezeichnet {
    zeichnen_ausschnitt(ebenen, groesse, zoom, stil, (0.0, 0.0, 1.0))
}

/// Nur einen Ausschnitt der Kachel zeichnen, vergrößert auf `groesse`: `(x, y, teil)` in Bruchteilen der Kachel
/// (linke obere Ecke, Kantenlänge). So entstehen scharfe Kacheln über der höchsten Zoomstufe der Karte
/// („Überzoomen“) – die Vektordaten werden neu gezeichnet statt ein Bild hochzuskalieren. `zoom` ist die Stufe des
/// Ergebnisses (Linienbreiten, welche Namen erscheinen).
pub fn zeichnen_ausschnitt(
    ebenen: &[Ebene],
    groesse: u32,
    zoom: u8,
    stil: &Stil,
    (ax, ay, teil): (f32, f32, f32),
) -> Gezeichnet {
    let g = groesse as f32;
    let tf = Transform::from_row(1.0 / teil, 0.0, 0.0, 1.0 / teil, -ax * g / teil, -ay * g / teil);
    let mut bild = Pixmap::new(groesse, groesse).expect("Größe > 0");
    bild.fill(farbe(stil.land));
    let mut beschriftungen = Vec::new();
    // Reihenfolge: Flächen von unten nach oben, dann Linien, dann Gebäude obenauf
    let reihenfolge = ["earth", "landcover", "landuse", "water", "transit", "roads", "buildings", "boundaries"];
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    for name in reihenfolge {
        for e in ebenen.iter().filter(|e| e.name == name) {
            let s = groesse as f32 / e.extent as f32;
            for o in &e.objekte {
                match o.typ {
                    Typ::Flaeche => {
                        if let (Some(rgb), Some(p)) = (flaeche(o, name, stil), pfad(o, s, true)) {
                            paint.set_color(farbe(rgb));
                            bild.fill_path(&p, &paint, FillRule::EvenOdd, tf, None);
                        }
                    }
                    Typ::Linie => {
                        if let (Some((rgb, breite)), Some(p)) = (linie(o, name, zoom, stil), pfad(o, s, false)) {
                            paint.set_color(farbe(rgb));
                            let st = Stroke {
                                // die Umrechnung vergrößert auch die Linienbreite – ausgleichen
                                width: breite * teil,
                                line_cap: LineCap::Round,
                                line_join: LineJoin::Round,
                                ..Stroke::default()
                            };
                            bild.stroke_path(&p, &paint, &st, tf, None);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    for e in ebenen.iter().filter(|e| e.name == "places") {
        for o in e.objekte.iter().filter(|o| o.typ == Typ::Punkt) {
            let mut namen = o.namen();
            let Some(&(x, y)) = o.teile.first().and_then(|t| t.first()) else { continue };
            if namen.is_empty() {
                continue;
            }
            let name = namen.remove(0);
            let rang = match o.eigenschaft("kind").and_then(Wert::text).unwrap_or("") {
                "country" => 0,
                "region" => 1,
                "locality" => 2,
                _ => 3,
            };
            // Protomaps gibt an, ab welcher Stufe ein Name sinnvoll ist
            if o.eigenschaft("min_zoom").and_then(Wert::zahl).is_some_and(|m| m > f64::from(zoom) + 0.5) {
                continue;
            }
            let ext = e.extent as f32;
            let (bx, by) = ((x as f32 / ext - ax) / teil, (y as f32 / ext - ay) / teil);
            if (0.0..ext).contains(&(x as f32))
                && (0.0..ext).contains(&(y as f32))
                && (0.0..1.0).contains(&bx)
                && (0.0..1.0).contains(&by)
            {
                beschriftungen.push(Beschriftung { x: bx, y: by, text: name, alternativen: namen, rang });
            }
        }
    }
    Gezeichnet { groesse, rgba: bild.take(), beschriftungen }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvt::kodieren::{Obj, ebene, kachel};
    use crate::mvt::lesen;

    fn pixel(g: &Gezeichnet, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * g.groesse + x) * 4) as usize;
        [g.rgba[i], g.rgba[i + 1], g.rgba[i + 2]]
    }

    /// Ortsname mit anderen Namen (deutsch, englisch) als Ausweich für die Oberfläche.
    #[test]
    fn ortsname_mit_alternativen() {
        let orte = ebene(
            "places",
            &["kind", "name", "name:de", "name:en"],
            &["locality", "Αθήνα", "Athen", "Athens"],
            &[Obj { typ: 1, tags: vec![(0, 0), (1, 1), (2, 2), (3, 3)], teile: vec![vec![(3000, 1000)]] }],
        );
        let g = zeichnen(&lesen(&kachel(&[orte])), 64, 12, &Stil::HELL);
        assert_eq!(g.beschriftungen.len(), 1);
        assert_eq!(g.beschriftungen[0].text, "Αθήνα");
        assert_eq!(g.beschriftungen[0].alternativen, vec!["Athen".to_owned(), "Athens".to_owned()]);
    }

    #[test]
    fn wasser_strasse_und_ortsname() {
        let k = kachel(&[
            ebene(
                "water",
                &["kind"],
                &["lake"],
                &[Obj { typ: 3, tags: vec![(0, 0)], teile: vec![vec![(0, 0), (2048, 0), (2048, 2048), (0, 2048)]] }],
            ),
            ebene(
                "roads",
                &["kind"],
                &["highway"],
                &[Obj { typ: 2, tags: vec![(0, 0)], teile: vec![vec![(0, 3072), (4096, 3072)]] }],
            ),
            ebene(
                "places",
                &["kind", "name"],
                &["locality", "Musterstadt"],
                &[Obj { typ: 1, tags: vec![(0, 0), (1, 1)], teile: vec![vec![(3000, 1000)]] }],
            ),
        ]);
        let g = zeichnen(&lesen(&k), 256, 14, &Stil::DUNKEL);
        assert_eq!(pixel(&g, 32, 32), [0x17, 0x32, 0x4a], "Wasser");
        assert_eq!(pixel(&g, 200, 64), [0x1b, 0x20, 0x27], "Land");
        assert_eq!(pixel(&g, 128, 192), [0x8a, 0x76, 0x40], "Autobahn");
        assert_eq!(g.beschriftungen.len(), 1);
        assert_eq!(g.beschriftungen[0].text, "Musterstadt");
        assert!((g.beschriftungen[0].x - 3000.0 / 4096.0).abs() < 1e-6);
        // heller Stil: gleiche Kachel, helle Farben
        // Ausschnitt: rechte untere Viertelkachel (Überzoomen) – dort liegt die Autobahn bei 3/4 der Höhe, also
        // nach der Vergrößerung in der Mitte; Wasser (links oben) liegt nicht darin
        let a = zeichnen_ausschnitt(&lesen(&k), 256, 15, &Stil::DUNKEL, (0.5, 0.5, 0.5));
        assert_eq!(pixel(&a, 128, 128), [0x8a, 0x76, 0x40], "Autobahn im Ausschnitt");
        assert_eq!(pixel(&a, 32, 32), [0x1b, 0x20, 0x27], "Land im Ausschnitt");
        assert!(a.beschriftungen.is_empty(), "Musterstadt liegt oben rechts, nicht im Ausschnitt");
        let o = zeichnen_ausschnitt(&lesen(&k), 256, 15, &Stil::DUNKEL, (0.5, 0.0, 0.5));
        assert_eq!(o.beschriftungen.len(), 1);
        assert!((o.beschriftungen[0].x - (3000.0 / 4096.0 - 0.5) / 0.5).abs() < 1e-5);
        let h = zeichnen(&lesen(&k), 256, 14, &Stil::HELL);
        assert_eq!(pixel(&h, 32, 32), [0xaa, 0xd3, 0xdf], "Wasser hell");
        assert_eq!(pixel(&h, 200, 64), [0xf2, 0xef, 0xe9], "Land hell");
        assert_eq!(h.beschriftungen, g.beschriftungen);
    }
}

#[cfg(all(test, feature = "netz"))]
mod echt {
    /// Echte Kachel zeichnen und als RGBA-Rohdaten ablegen – nur mit `DP_NETZTEST=1` und `DP_BILD=pfad`.
    #[test]
    fn echte_kachel_zeichnen() {
        let (Some(_), Some(ziel)) = (std::env::var_os("DP_NETZTEST"), std::env::var_os("DP_BILD")) else { return };
        let tag = std::env::var("DP_BUILD").unwrap_or_else(|_| "20261201".into());
        let a = crate::pmtiles::Archiv::oeffnen(crate::pmtiles::Http::neu(
            &format!("https://build.protomaps.com/{tag}.pmtiles"),
            "DashcamPlayer-Test/0.1",
        ))
        .unwrap();
        let (z, x, y): (u8, u32, u32) = std::env::var("DP_KACHEL")
            .ok()
            .and_then(|s| {
                let t: Vec<u32> = s.split('/').filter_map(|v| v.parse().ok()).collect();
                (t.len() == 3).then(|| (t[0] as u8, t[1], t[2]))
            })
            .unwrap_or((14, 8532, 5447));
        let roh = a.kachel(z, x, y).unwrap().expect("Kachel vorhanden");
        let t0 = std::time::Instant::now();
        let ebenen = crate::mvt::lesen(&roh);
        let g = super::zeichnen(&ebenen, 512, z, &super::Stil::DUNKEL);
        eprintln!(
            "{} Bytes, {} Ebenen ({:?}), {} Namen, gezeichnet in {:?}",
            roh.len(),
            ebenen.len(),
            ebenen.iter().map(|e| (e.name.as_str(), e.objekte.len())).collect::<Vec<_>>(),
            g.beschriftungen.len(),
            t0.elapsed()
        );
        std::fs::write(ziel, &g.rgba).unwrap();
    }
}
