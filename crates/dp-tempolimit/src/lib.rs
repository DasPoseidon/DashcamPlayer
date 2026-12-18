//! Gefahren vs. erlaubt (Lastenheft L-11): Tempolimits aus OpenStreetMap.
//!
//! - [`limit_lesen`]: OSM-Wert `maxspeed` → km/h (Zahlen, `mph`, Länderkürzel wie `DE:urban`, `none`).
//! - [`aus_overpass`]: Antwort der Overpass-API → Straßenstücke mit Limit je Richtung.
//! - [`zuordnen`]: jedem GPS-Punkt das Limit der nächsten Straße in Fahrtrichtung.
//! - [`ueberschreitungen`]: Abschnitte über dem Limit (mit Toleranz und Mindestdauer).
//! - [`Abruf`] (Feature `netz`): Abruf je Kartenzelle mit Zwischenspeicher – nur nach Zustimmung (L-0.4).
//!
//! Die Daten sind so gut wie OpenStreetMap: lückenhaft, mitunter veraltet; an Kreuzungen und Parallelstraßen kann
//! die Zuordnung danebenliegen. Die Oberfläche weist darauf hin.

use dp_bibliothek::GpsPunkt;
use serde_json::Value;
use std::collections::HashMap;

#[cfg(feature = "netz")]
mod abruf;
#[cfg(feature = "netz")]
pub use abruf::{Abruf, Meldung, speicherstand};

/// Ein Tempolimit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Limit {
    Kmh(f64),
    /// Kein Limit (z. B. Autobahn in Deutschland, `maxspeed=none`).
    Unbegrenzt,
}

impl Limit {
    /// Wert zum Vergleichen; unbegrenzt = ∞.
    pub fn kmh(&self) -> f64 {
        match self {
            Limit::Kmh(v) => *v,
            Limit::Unbegrenzt => f64::INFINITY,
        }
    }
}

/// OSM-Schlüssel, aus denen ein Limit kommt: das beschilderte (`maxspeed`, je Richtung) und – wo es fehlt – das
/// generische nach Straßenart (`maxspeed:type`, `source:maxspeed`, `zone:maxspeed`, `zone:traffic`, z. B.
/// `DE:rural` = 100 außerorts). Viele Landstraßen tragen nur eines davon.
pub const LIMIT_SCHLUESSEL: [&str; 7] = [
    "maxspeed",
    "maxspeed:forward",
    "maxspeed:backward",
    "maxspeed:type",
    "source:maxspeed",
    "zone:maxspeed",
    "zone:traffic",
];

/// OSM-`maxspeed` lesen. Unbekannt (`signals`, `variable`, Unsinn) → `None`.
pub fn limit_lesen(wert: &str) -> Option<Limit> {
    let w = wert.trim();
    // mehrere Werte (`50;30`): den ersten nehmen
    let w = w.split(';').next()?.trim();
    let klein = w.to_ascii_lowercase();
    let impliziert = match klein.as_str() {
        "none" | "de:motorway" => Some(Limit::Unbegrenzt),
        "walk" | "de:living_street" | "at:living_street" | "ch:living_street" => Some(Limit::Kmh(7.0)),
        "de:urban" | "at:urban" | "ch:urban" | "fr:urban" | "nl:urban" | "be:urban" | "it:urban" => {
            Some(Limit::Kmh(50.0))
        }
        "de:rural" | "at:rural" => Some(Limit::Kmh(100.0)),
        "ch:rural" | "nl:rural" | "fr:rural" => Some(Limit::Kmh(80.0)),
        "at:motorway" | "fr:motorway" | "it:motorway" | "nl:motorway" => Some(Limit::Kmh(130.0)),
        "ch:motorway" | "be:motorway" => Some(Limit::Kmh(120.0)),
        "de:bicycle_road" => Some(Limit::Kmh(30.0)),
        "de:zone30" | "de:zone:30" => Some(Limit::Kmh(30.0)),
        _ => None,
    };
    if impliziert.is_some() {
        return impliziert;
    }
    let (zahl, mph) = match klein.strip_suffix("mph") {
        Some(z) => (z.trim(), true),
        None => (klein.strip_suffix("km/h").unwrap_or(&klein).trim(), false),
    };
    let v: f64 = zahl.parse().ok().filter(|v: &f64| *v > 0.0 && *v < 400.0)?;
    Some(Limit::Kmh(if mph { v * 1.609_344 } else { v }))
}

/// Ein Straßenstück aus OSM mit Limit je Richtung (vorwärts = Reihenfolge der Punkte).
#[derive(Debug, Clone, PartialEq)]
pub struct Strasse {
    pub punkte: Vec<(f64, f64)>,
    pub vor: Option<Limit>,
    pub zurueck: Option<Limit>,
}

/// Antwort der Overpass-API (`out tags geom`) lesen.
pub fn aus_overpass(json: &str) -> Result<Vec<Strasse>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let elemente = v.get("elements").and_then(Value::as_array).ok_or("keine „elements“")?;
    Ok(elemente
        .iter()
        .filter(|e| e.get("type").and_then(Value::as_str) == Some("way"))
        .filter_map(|e| {
            let tags = e.get("tags")?;
            let tag = |k: &str| tags.get(k).and_then(Value::as_str).and_then(limit_lesen);
            // beschildert, sonst das generische Limit der Straßenart
            let beide = tag("maxspeed").or_else(|| {
                ["maxspeed:type", "source:maxspeed", "zone:maxspeed", "zone:traffic"].into_iter().find_map(tag)
            });
            let punkte: Vec<(f64, f64)> = e
                .get("geometry")?
                .as_array()?
                .iter()
                .filter_map(|p| Some((p.get("lat")?.as_f64()?, p.get("lon")?.as_f64()?)))
                .collect();
            let s =
                Strasse { vor: tag("maxspeed:forward").or(beide), zurueck: tag("maxspeed:backward").or(beide), punkte };
            (s.punkte.len() >= 2 && (s.vor.is_some() || s.zurueck.is_some())).then_some(s)
        })
        .collect())
}

const ERDRADIUS_M: f64 = 6_371_000.0;
/// So weit darf eine Straße vom GPS-Punkt entfernt sein (m).
pub const SUCHRADIUS_M: f64 = 20.0;
/// Rasterweite des Suchindex (Grad).
const ZELLE: f64 = 0.002;

fn zelle(lat: f64, lon: f64) -> (i64, i64) {
    ((lat / ZELLE).floor() as i64, (lon / ZELLE).floor() as i64)
}

/// Punkt → Meter relativ zu (`lat0`, `lon0`).
fn lokal(lat0: f64, lon0: f64, lat: f64, lon: f64) -> (f64, f64) {
    ((lon - lon0).to_radians() * lat0.to_radians().cos() * ERDRADIUS_M, (lat - lat0).to_radians() * ERDRADIUS_M)
}

/// Jedem GPS-Punkt das Limit der nächsten passenden Straße zuordnen (`None` = unbekannt). Fahrtrichtung aus den
/// Nachbarpunkten; quer zur Fahrt liegende Straßen (Kreuzungen) werden gemieden.
pub fn zuordnen(gps: &[GpsPunkt], strassen: &[Strasse]) -> Vec<Option<Limit>> {
    // Index: Zelle → (Straße, Abschnitt)
    let mut index: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
    for (si, s) in strassen.iter().enumerate() {
        for ai in 0..s.punkte.len() - 1 {
            let (a, b) = (s.punkte[ai], s.punkte[ai + 1]);
            let (z1, z2) = (zelle(a.0.min(b.0), a.1.min(b.1)), zelle(a.0.max(b.0), a.1.max(b.1)));
            for la in z1.0 - 1..=z2.0 + 1 {
                for lo in z1.1 - 1..=z2.1 + 1 {
                    index.entry((la, lo)).or_default().push((si, ai));
                }
            }
        }
    }
    (0..gps.len())
        .map(|i| {
            let p = gps[i];
            let (va, nb) = (gps[i.saturating_sub(1)], gps[(i + 1).min(gps.len() - 1)]);
            let fahrt = lokal(p.lat, p.lon, nb.lat, nb.lon);
            let fahrt =
                (fahrt.0 - lokal(p.lat, p.lon, va.lat, va.lon).0, fahrt.1 - lokal(p.lat, p.lon, va.lat, va.lon).1);
            let fahrt_len = fahrt.0.hypot(fahrt.1);
            let mut beste: Option<(f64, Option<Limit>)> = None;
            for &(si, ai) in index.get(&zelle(p.lat, p.lon)).map(Vec::as_slice).unwrap_or_default() {
                let s = &strassen[si];
                let a = lokal(p.lat, p.lon, s.punkte[ai].0, s.punkte[ai].1);
                let b = lokal(p.lat, p.lon, s.punkte[ai + 1].0, s.punkte[ai + 1].1);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let l2 = dx * dx + dy * dy;
                if l2 <= 0.0 {
                    continue;
                }
                let f = (-(a.0 * dx + a.1 * dy) / l2).clamp(0.0, 1.0);
                let abstand = (a.0 + f * dx).hypot(a.1 + f * dy);
                if abstand > SUCHRADIUS_M {
                    continue;
                }
                // Richtung: cos zwischen Fahrt und Abschnitt; quer (|cos| < 0,7) nur, wenn nichts Besseres da ist
                let cos = if fahrt_len > 0.5 { (fahrt.0 * dx + fahrt.1 * dy) / (fahrt_len * l2.sqrt()) } else { 1.0 };
                let strafe = if cos.abs() < 0.7 { 15.0 } else { 0.0 };
                let limit = if cos >= 0.0 { s.vor } else { s.zurueck };
                let wert = abstand + strafe;
                if limit.is_some() && beste.is_none_or(|(w, _)| wert < w) {
                    beste = Some((wert, limit));
                }
            }
            beste.and_then(|(_, l)| l)
        })
        .collect()
}

/// Ein Abschnitt über dem Limit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ueberschreitung {
    pub von_s: f64,
    pub bis_s: f64,
    /// Größte Überschreitung (km/h über dem Limit).
    pub um_kmh: f64,
    pub limit_kmh: f64,
}

/// Abschnitte, in denen das Tempo länger als `min_dauer_s` mehr als `toleranz_kmh` über dem Limit liegt.
pub fn ueberschreitungen(
    gps: &[GpsPunkt],
    limits: &[Option<Limit>],
    toleranz_kmh: f64,
    min_dauer_s: f64,
) -> Vec<Ueberschreitung> {
    let mut aus = Vec::new();
    let mut laufend: Option<Ueberschreitung> = None;
    for (p, l) in gps.iter().zip(limits) {
        let ueber = match (p.kmh, l) {
            (Some(v), Some(Limit::Kmh(g))) if v > g + toleranz_kmh => Some((v - g, *g)),
            _ => None,
        };
        match (ueber, &mut laufend) {
            (Some((um, g)), Some(u)) => {
                u.bis_s = p.t_s;
                u.um_kmh = u.um_kmh.max(um);
                u.limit_kmh = g;
            }
            (Some((um, g)), None) => {
                laufend = Some(Ueberschreitung { von_s: p.t_s, bis_s: p.t_s, um_kmh: um, limit_kmh: g })
            }
            (None, _) => {
                if let Some(u) = laufend.take().filter(|u| u.bis_s - u.von_s >= min_dauer_s) {
                    aus.push(u);
                }
            }
        }
    }
    aus.extend(laufend.filter(|u| u.bis_s - u.von_s >= min_dauer_s));
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_lesen() {
        assert_eq!(limit_lesen("50"), Some(Limit::Kmh(50.0)));
        assert_eq!(limit_lesen(" 30 "), Some(Limit::Kmh(30.0)));
        assert_eq!(limit_lesen("DE:urban"), Some(Limit::Kmh(50.0)));
        assert_eq!(limit_lesen("DE:rural"), Some(Limit::Kmh(100.0)));
        assert_eq!(limit_lesen("none"), Some(Limit::Unbegrenzt));
        assert_eq!(limit_lesen("DE:motorway"), Some(Limit::Unbegrenzt));
        assert_eq!(limit_lesen("walk"), Some(Limit::Kmh(7.0)));
        assert!(matches!(limit_lesen("30 mph"), Some(Limit::Kmh(v)) if (v - 48.28).abs() < 0.01));
        assert_eq!(limit_lesen("80;60"), Some(Limit::Kmh(80.0)));
        assert_eq!(limit_lesen("signals"), None);
        assert_eq!(limit_lesen("0"), None);
        assert_eq!(limit_lesen("DE:trunk"), None);
    }

    /// Nachgebaute Overpass-Antwort: eine Straße nach Norden (50, rückwärts 30), eine quer (70).
    const ANTWORT: &str = r#"{"elements":[
      {"type":"way","id":1,"tags":{"highway":"primary","maxspeed":"50","maxspeed:backward":"30"},
       "geometry":[{"lat":51.0,"lon":7.0},{"lat":51.01,"lon":7.0}]},
      {"type":"way","id":2,"tags":{"highway":"secondary","maxspeed":"70"},
       "geometry":[{"lat":51.005,"lon":6.99},{"lat":51.005,"lon":7.01}]},
      {"type":"way","id":3,"tags":{"highway":"residential"},
       "geometry":[{"lat":51.0,"lon":7.0},{"lat":51.0,"lon":7.001}]},
      {"type":"node","id":4,"lat":51.0,"lon":7.0}
    ]}"#;

    fn spur(nach_norden: bool, kmh: f64) -> Vec<GpsPunkt> {
        (0..=100)
            .map(|i| {
                let f = if nach_norden { i as f64 } else { (100 - i) as f64 };
                GpsPunkt { t_s: i as f64, lat: 51.0 + f * 0.0001, lon: 7.0 + 0.00005, kmh: Some(kmh), kurs: None }
            })
            .collect()
    }

    #[test]
    fn generisches_limit_ohne_maxspeed() {
        let json = r#"{"elements":[
          {"type":"way","id":1,"tags":{"highway":"secondary","maxspeed:type":"DE:rural"},
           "geometry":[{"lat":51.0,"lon":7.0},{"lat":51.01,"lon":7.0}]},
          {"type":"way","id":2,"tags":{"highway":"tertiary","source:maxspeed":"DE:urban"},
           "geometry":[{"lat":51.0,"lon":7.0},{"lat":51.0,"lon":7.01}]},
          {"type":"way","id":3,"tags":{"highway":"unclassified","zone:traffic":"DE:rural"},
           "geometry":[{"lat":51.0,"lon":7.0},{"lat":51.01,"lon":7.01}]},
          {"type":"way","id":4,"tags":{"highway":"primary","maxspeed":"70","maxspeed:type":"DE:rural"},
           "geometry":[{"lat":51.0,"lon":7.0},{"lat":51.01,"lon":6.99}]},
          {"type":"way","id":5,"tags":{"highway":"primary","source:maxspeed":"sign"},
           "geometry":[{"lat":51.0,"lon":7.0},{"lat":50.99,"lon":7.0}]}
        ]}"#;
        let s = aus_overpass(json).unwrap();
        let limits: Vec<Option<Limit>> = s.iter().map(|s| s.vor).collect();
        // das Schild geht vor; „sign“ ohne Wert sagt nichts
        assert_eq!(
            limits,
            vec![Some(Limit::Kmh(100.0)), Some(Limit::Kmh(50.0)), Some(Limit::Kmh(100.0)), Some(Limit::Kmh(70.0))]
        );
    }

    #[test]
    fn overpass_und_zuordnung() {
        let s = aus_overpass(ANTWORT).unwrap();
        assert_eq!(s.len(), 2, "Straße ohne Limit und Knoten fallen weg");
        // nach Norden: 50; auch an der Kreuzung mit der 70er-Querstraße (Mitte) bleibt es 50
        let l = zuordnen(&spur(true, 60.0), &s);
        assert!(l.iter().all(|x| *x == Some(Limit::Kmh(50.0))), "{l:?}");
        // nach Süden: maxspeed:backward = 30
        let l = zuordnen(&spur(false, 60.0), &s);
        assert!(l.iter().all(|x| *x == Some(Limit::Kmh(30.0))));
        // weit weg: unbekannt
        let fern: Vec<GpsPunkt> = spur(true, 50.0).into_iter().map(|p| GpsPunkt { lon: p.lon + 0.03, ..p }).collect();
        assert!(zuordnen(&fern, &s).iter().all(Option::is_none));
    }

    #[test]
    fn ueberschreitung_mit_toleranz_und_dauer() {
        let mut g = spur(true, 50.0);
        for p in &mut g[10..20] {
            p.kmh = Some(62.0);
        }
        for p in &mut g[40..42] {
            p.kmh = Some(70.0); // zu kurz
        }
        g[60].kmh = Some(54.0); // innerhalb der Toleranz
        let limits = vec![Some(Limit::Kmh(50.0)); g.len()];
        let u = ueberschreitungen(&g, &limits, 5.0, 3.0);
        assert_eq!(u.len(), 1);
        assert_eq!((u[0].von_s, u[0].bis_s, u[0].um_kmh, u[0].limit_kmh), (10.0, 19.0, 12.0, 50.0));
        // unbegrenzt: nie zu schnell
        let frei = vec![Some(Limit::Unbegrenzt); g.len()];
        assert!(ueberschreitungen(&g, &frei, 0.0, 0.0).is_empty());
    }
}
