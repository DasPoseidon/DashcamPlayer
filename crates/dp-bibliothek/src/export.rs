//! Telemetrie einer Fahrt als GPX, KML oder CSV (Lastenheft L-16.1).
//!
//! Zeiten sind **Kamerazeit ohne Zeitzone** (wie die Dateinamen der Kameras); GPX und KML erlauben das
//! (`xsd:dateTime` ohne Zonenangabe).

use crate::{Fahrt, GpsPunkt, zeit};

/// Zeitpunkt als `JJJJ-MM-TTThh:mm:ss.mmm`.
fn zeitstempel(s: f64) -> String {
    let (j, mo, t, h, mi, se) = zeit::zerlegen(s);
    let ms = ((s - s.floor()) * 1000.0).round().min(999.0) as u32;
    format!("{j:04}-{mo:02}-{t:02}T{h:02}:{mi:02}:{se:02}.{ms:03}")
}

/// Für XML maskieren.
fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn punkte(fahrt: &Fahrt, von_s: f64, bis_s: f64) -> impl Iterator<Item = &GpsPunkt> {
    fahrt.gps.iter().filter(move |p| p.t_s >= von_s && p.t_s <= bis_s)
}

/// GPX 1.1 mit einer Spur; Tempo (km/h) als Erweiterung `dp:kmh`.
pub fn gpx(fahrt: &Fahrt, von_s: f64, bis_s: f64, name: &str) -> String {
    let mut s = String::from(concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<gpx version=\"1.1\" creator=\"DashcamPlayer\" xmlns=\"http://www.topografix.com/GPX/1/1\" ",
        "xmlns:dp=\"https://github.com/DasPoseidon/DashcamPlayer\">\n"
    ));
    s.push_str(&format!("  <trk>\n    <name>{}</name>\n    <trkseg>\n", xml(name)));
    for p in punkte(fahrt, von_s, bis_s) {
        s.push_str(&format!(
            "      <trkpt lat=\"{:.7}\" lon=\"{:.7}\"><time>{}</time>",
            p.lat,
            p.lon,
            zeitstempel(fahrt.start_s + p.t_s)
        ));
        if let Some(v) = p.kmh {
            s.push_str(&format!("<extensions><dp:kmh>{v:.1}</dp:kmh></extensions>"));
        }
        s.push_str("</trkpt>\n");
    }
    s.push_str("    </trkseg>\n  </trk>\n</gpx>\n");
    s
}

/// KML 2.2 mit der Strecke als Linie.
pub fn kml(fahrt: &Fahrt, von_s: f64, bis_s: f64, name: &str) -> String {
    let koordinaten: Vec<String> =
        punkte(fahrt, von_s, bis_s).map(|p| format!("{:.7},{:.7},0", p.lon, p.lat)).collect();
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n<Document>\n<name>{name}</name>\n",
            "<Style id=\"strecke\"><LineStyle><color>ffde7600</color><width>4</width></LineStyle></Style>\n",
            "<Placemark><name>{name}</name><description>{beginn}</description><styleUrl>#strecke</styleUrl>\n",
            "<LineString><tessellate>1</tessellate><coordinates>{koord}</coordinates></LineString></Placemark>\n",
            "</Document>\n</kml>\n"
        ),
        name = xml(name),
        beginn = zeitstempel(fahrt.start_s + von_s.max(0.0)),
        koord = koordinaten.join(" "),
    )
}

/// CSV (Komma, Dezimalpunkt): `zeit,sekunde,breite,laenge,kmh`.
pub fn csv(fahrt: &Fahrt, von_s: f64, bis_s: f64) -> String {
    let mut s = String::from("zeit,sekunde,breite,laenge,kmh\n");
    for p in punkte(fahrt, von_s, bis_s) {
        s.push_str(&format!(
            "{},{:.3},{:.7},{:.7},{}\n",
            zeitstempel(fahrt.start_s + p.t_s),
            p.t_s - von_s.max(0.0),
            p.lat,
            p.lon,
            p.kmh.map_or(String::new(), |v| format!("{v:.1}"))
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fahrt() -> Fahrt {
        let mut f = crate::demo().fahrten.remove(0);
        f.gps.truncate(5);
        f
    }

    #[test]
    fn gpx_kml_csv() {
        let f = fahrt();
        let g = gpx(&f, 0.0, 1e9, "Fahrt <1> & mehr");
        assert!(g.contains("<name>Fahrt &lt;1&gt; &amp; mehr</name>"));
        assert_eq!(g.matches("<trkpt ").count(), 5);
        assert!(g.contains("<time>2026-11-28T17:41:03.000</time>"), "{g}");
        let k = kml(&f, 0.0, 1e9, "x");
        assert_eq!(
            k.split("<coordinates>").nth(1).unwrap().split("</coordinates>").next().unwrap().split(' ').count(),
            5
        );
        let (von, bis) = (f.gps[1].t_s, f.gps[3].t_s);
        let c = csv(&f, von, bis);
        let zeilen: Vec<&str> = c.lines().collect();
        assert_eq!(zeilen[0], "zeit,sekunde,breite,laenge,kmh");
        assert_eq!(zeilen.len(), 4, "{c}");
        assert!(zeilen[1].contains(",0.000,"), "{c}");
    }

    #[test]
    fn zeitstempel_mit_millisekunden() {
        assert_eq!(zeitstempel(1_795_887_663.25), "2026-11-28T17:41:03.250");
    }
}
