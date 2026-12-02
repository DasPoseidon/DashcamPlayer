//! Eine Vektorkachel als Bild zeichnen – dunkler Stil passend zum Player, Ebenen des Protomaps-Basiskartenschemas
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

const LAND: u32 = 0x1b2027;
const WASSER: u32 = 0x17324a;

fn flaeche(o: &Objekt, ebene: &str) -> Option<u32> {
    let art = o.eigenschaft("kind").and_then(Wert::text).unwrap_or("");
    Some(match ebene {
        "earth" => LAND,
        "water" => WASSER,
        "landcover" => match art {
            "forest" => 0x1d2a21,
            "grassland" | "farmland" | "scrub" => 0x1e241f,
            "urban_area" => 0x1f2329,
            _ => return None,
        },
        "landuse" => match art {
            "park" | "forest" | "wood" | "nature_reserve" | "garden" | "golf_course" | "grass" | "meadow" => 0x1f3226,
            "cemetery" => 0x222c25,
            "residential" | "neighbourhood" => 0x20242b,
            "industrial" | "commercial" | "retail" | "railway" => 0x23252b,
            "hospital" | "school" | "university" | "college" => 0x262a31,
            "pedestrian" | "platform" => 0x24282f,
            _ => return None,
        },
        "buildings" => 0x2b3038,
        _ => return None,
    })
}

/// Linienstil (Farbe, Breite in px bei 512 px je Kachel).
fn linie(o: &Objekt, ebene: &str, zoom: u8) -> Option<(u32, f32)> {
    let art = o.eigenschaft("kind").and_then(Wert::text).unwrap_or("");
    let f = (f32::from(zoom) - 8.0).clamp(0.6, 8.0) / 3.0;
    Some(match ebene {
        "water" => (WASSER, 1.2 * f),
        "roads" => match art {
            "highway" => (0x8a7640, 3.0 * f),
            "major_road" => (0x66707c, 2.4 * f),
            "medium_road" => (0x535b66, 1.8 * f),
            "minor_road" => (0x434a54, 1.3 * f),
            "path" => (0x3a4048, 0.7 * f),
            _ => (0x3a4048, 0.8 * f),
        },
        "transit" => (0x3f3f46, 1.0 * f),
        "boundaries" => (0x5a5466, 1.0),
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
pub fn zeichnen(ebenen: &[Ebene], groesse: u32, zoom: u8) -> Gezeichnet {
    let mut bild = Pixmap::new(groesse, groesse).expect("Größe > 0");
    bild.fill(farbe(LAND));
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
                        if let (Some(rgb), Some(p)) = (flaeche(o, name), pfad(o, s, true)) {
                            paint.set_color(farbe(rgb));
                            bild.fill_path(&p, &paint, FillRule::EvenOdd, Transform::identity(), None);
                        }
                    }
                    Typ::Linie => {
                        if let (Some((rgb, breite)), Some(p)) = (linie(o, name, zoom), pfad(o, s, false)) {
                            paint.set_color(farbe(rgb));
                            let st = Stroke {
                                width: breite,
                                line_cap: LineCap::Round,
                                line_join: LineJoin::Round,
                                ..Stroke::default()
                            };
                            bild.stroke_path(&p, &paint, &st, Transform::identity(), None);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    for e in ebenen.iter().filter(|e| e.name == "places") {
        for o in e.objekte.iter().filter(|o| o.typ == Typ::Punkt) {
            let (Some(name), Some(&(x, y))) =
                (o.eigenschaft("name").and_then(Wert::text), o.teile.first().and_then(|t| t.first()))
            else {
                continue;
            };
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
            if (0.0..ext).contains(&(x as f32)) && (0.0..ext).contains(&(y as f32)) {
                beschriftungen.push(Beschriftung { x: x as f32 / ext, y: y as f32 / ext, text: name.to_owned(), rang });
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
        let g = zeichnen(&lesen(&k), 256, 14);
        assert_eq!(pixel(&g, 32, 32), [0x17, 0x32, 0x4a], "Wasser");
        assert_eq!(pixel(&g, 200, 64), [0x1b, 0x20, 0x27], "Land");
        assert_eq!(pixel(&g, 128, 192), [0x8a, 0x76, 0x40], "Autobahn");
        assert_eq!(g.beschriftungen.len(), 1);
        assert_eq!(g.beschriftungen[0].text, "Musterstadt");
        assert!((g.beschriftungen[0].x - 3000.0 / 4096.0).abs() < 1e-6);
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
        let g = super::zeichnen(&ebenen, 512, z);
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
