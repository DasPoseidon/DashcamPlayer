//! Zuschnitt planen: Ausschnitt einer Fahrt → je Perspektive die betroffenen Dateien mit In/Out-Punkten, dazu
//! Dateinamen und Begleitdatei. Das eigentliche Schneiden macht `dp-schnitt` (libav).

use crate::{Bibliothek, Fahrt, Quelle, zeit};
use dc_begleit::{Begleitdatei, Punkt, clipzeit};
use dc_heuristik::Rolle;
use std::path::PathBuf;

/// Unterhalb dieser Länge zählt ein Stück nicht; bis hierhin gilt ein Rand als „ganz“ (s).
pub const TOLERANZ_S: f64 = 0.05;

/// Ein Stück einer Quelldatei.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanTeil {
    pub pfad: PathBuf,
    pub in_s: f64,
    pub out_s: f64,
    pub dauer_s: f64,
    pub ganz: bool,
    /// Wo die Datei in der Fahrt beginnt (s ab Fahrtbeginn).
    pub datei_start_s: f64,
}

/// Was für eine Perspektive geschnitten wird.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanSpur {
    pub rolle: Rolle,
    pub teile: Vec<PlanTeil>,
    /// Zwischen den Dateien fehlt Material – das Ergebnis ist dort kürzer als der Ausschnitt.
    pub luecke: bool,
}

/// Ausschnitt `[von_s, bis_s]` (ab Fahrtbeginn) je Perspektive. Perspektiven ohne Material im Ausschnitt und
/// erzeugte Testbilder fallen weg.
pub fn planen(bib: &Bibliothek, fahrt: &Fahrt, von_s: f64, bis_s: f64) -> Vec<PlanSpur> {
    fahrt
        .spuren
        .iter()
        .filter_map(|s| {
            let mut teile = Vec::new();
            for t in &s.teile {
                let Quelle::Datei(pfad) = &bib.clips[t.clip].quelle else { continue };
                let in_s = (von_s - t.start_s).max(0.0);
                let out_s = t.dauer_s.min(bis_s - t.start_s);
                if out_s - in_s > TOLERANZ_S {
                    teile.push(PlanTeil {
                        pfad: pfad.clone(),
                        in_s,
                        out_s,
                        dauer_s: t.dauer_s,
                        ganz: in_s <= TOLERANZ_S && out_s >= t.dauer_s - TOLERANZ_S,
                        datei_start_s: t.start_s,
                    });
                }
            }
            let luecke = teile.windows(2).any(|w| w[1].datei_start_s - (w[0].datei_start_s + w[0].dauer_s) > 1.0);
            (!teile.is_empty()).then_some(PlanSpur { rolle: s.rolle, teile, luecke })
        })
        .collect()
}

/// Dateiname des Ergebnisses mit der Standard-Vorlage: `JJJJ-MM-TT_hh-mm-ss_Rolle.mp4` (Beginn des Ausschnitts,
/// Kamerazeit).
pub fn dateiname(fahrt: &Fahrt, von_s: f64, rolle: Rolle) -> String {
    dateiname_aus(
        VORLAGE,
        &Namensfelder {
            beginn_s: fahrt.start_s + von_s,
            rolle,
            ort: None,
            ort_unbekannt: None,
            text: None,
            original: None,
        },
    )
}

/// Standard-Vorlage für Dateinamen von Zuschnitten (L-13.4).
pub const VORLAGE: &str = "{datum}_{zeit}_{perspektive}";

/// Platzhalter der Vorlage.
pub const PLATZHALTER: [&str; 6] = ["{datum}", "{zeit}", "{perspektive}", "{ort}", "{text}", "{original}"];

/// Standard für einen unbekannten Ort.
pub const ORT_UNBEKANNT: &str = "?";

/// Andere Schreibweisen von `{original}`.
const ORIGINAL_AUCH: [&str; 2] = ["{Original Dateiname}", "{original dateiname}"];

/// Werte für die Platzhalter.
pub struct Namensfelder<'a> {
    /// Beginn des Ausschnitts (Kamerazeit, s seit 1970).
    pub beginn_s: f64,
    pub rolle: Rolle,
    /// Ort am Beginn (aus der Offline-Karte), falls bekannt.
    pub ort: Option<&'a str>,
    /// Statt eines unbekannten Orts (z. B. „?“); `None`: der Platzhalter fällt weg.
    pub ort_unbekannt: Option<&'a str>,
    /// Freier Text (z. B. was im Clip passiert); behält Leerzeichen.
    pub text: Option<&'a str>,
    /// Name der ersten Originaldatei der Perspektive im Ausschnitt, ohne Endung.
    pub original: Option<&'a str>,
}

/// Dateiname aus einer Vorlage (L-13.4). Platzhalter: `{datum}` (JJJJ-MM-TT), `{zeit}` (hh-mm-ss),
/// `{perspektive}`, `{ort}`, `{text}` (freier Text, behält Leerzeichen), `{original}` (Name der ersten
/// Originaldatei ohne Endung, auch `{Original Dateiname}`). Ist der Ort unbekannt, steht dort `ort_unbekannt`
/// (Standard „?“; unter Windows als „？“, weil „?“ dort nicht erlaubt ist). Werte bestehen nur aus Buchstaben, Ziffern und „-“; was in Dateinamen stört
/// (`/ \ : * ? " < > |`, Steuerzeichen), wird zu „-“. Fehlt ein Wert, fällt der Platzhalter samt doppeltem Trenner
/// weg. Immer mit Endung `.mp4`.
pub fn dateiname_aus(vorlage: &str, f: &Namensfelder) -> String {
    let wert = |t: &str| {
        let mut w = String::new();
        for c in t.chars() {
            let c = if c.is_alphanumeric() { c } else { '-' };
            if !(c == '-' && (w.is_empty() || w.ends_with('-'))) {
                w.push(c);
            }
        }
        w.trim_end_matches('-').to_owned()
    };
    let (datum, uhr) =
        zeit::dateiname(f.beginn_s).split_once('_').map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or_default();
    let mut name = vorlage.trim().to_owned();
    for p in ORIGINAL_AUCH {
        name = name.replace(p, "{original}");
    }
    for (p, w) in [
        ("{datum}", datum),
        ("{zeit}", uhr),
        ("{perspektive}", wert(f.rolle.name())),
        ("{ort}", f.ort.map(wert).or_else(|| f.ort_unbekannt.map(|t| t.trim().to_owned())).unwrap_or_default()),
        // aus älteren Vorlagen (Nachsichern gibt es nicht mehr)
        ("{grund}", String::new()),
        ("{text}", f.text.map(|t| t.trim().to_owned()).unwrap_or_default()),
        ("{original}", f.original.map(|t| t.trim().to_owned()).unwrap_or_default()),
    ] {
        name = name.replace(p, &w);
    }
    // störende Zeichen, dann doppelte Trenner und Trenner am Rand weg
    let name: String = name
        .chars()
        .map(|c| match c {
            // „?“ ist nur unter Windows verboten – dort das gleich aussehende breite Fragezeichen
            '?' if cfg!(windows) => '？',
            '?' => '?',
            c if c.is_control() || "/\\:*\"<>|".contains(c) => '-',
            c => c,
        })
        .collect();
    let mut sauber = String::new();
    for c in name.chars() {
        let trenner = |c: char| c == '_' || c == '-' || c == ' ';
        if trenner(c) && sauber.chars().next_back().is_none_or(trenner) {
            continue;
        }
        sauber.push(c);
    }
    let sauber = sauber.trim_end_matches(['_', '-', ' ', '.']);
    let sauber = sauber.strip_suffix(".mp4").or_else(|| sauber.strip_suffix(".MP4")).unwrap_or(sauber);
    if sauber.is_empty() { "Zuschnitt.mp4".to_owned() } else { format!("{sauber}.mp4") }
}

/// Vom Nutzer nachgesichert: Grund und Notiz, gespeichert in der Begleitdatei unter `nachgesichert`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Nachsicherung {
    pub grund: String,
    pub notiz: String,
}

const FELD: &str = "nachgesichert";

impl Nachsicherung {
    pub fn leer(&self) -> bool {
        self.grund.trim().is_empty() && self.notiz.trim().is_empty()
    }

    /// In eine Begleitdatei eintragen.
    pub fn eintragen(&self, b: &mut Begleitdatei) {
        b.weitere.insert(FELD.into(), serde_json::json!({ "grund": self.grund.trim(), "notiz": self.notiz.trim() }));
    }

    /// Aus einer Begleitdatei lesen.
    pub fn aus(b: &Begleitdatei) -> Option<Self> {
        let v = b.weitere.get(FELD)?;
        let feld = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
        Some(Self { grund: feld("grund"), notiz: feld("notiz") })
    }

    /// Aus der Begleitdatei neben `video`, falls vorhanden.
    pub fn neben(video: &std::path::Path) -> Option<Self> {
        let t = std::fs::read_to_string(dc_begleit::pfad_fuer(video)).ok()?;
        Self::aus(&Begleitdatei::lesen(&t).ok()?)
    }
}

/// Leere Begleitdatei (ohne GPS-Punkte), z. B. nur für die Nachsicherung.
pub fn begleitdatei_leer(name: &str) -> Begleitdatei {
    let mut b = Begleitdatei::neu(Some(name.into()), "dashcam-player", Vec::new());
    b.app = Some("DashcamPlayer".into());
    b
}

/// Begleitdatei für ein Ergebnis, das in der Fahrt bei `beginn_s` beginnt und `laenge_s` lang ist: die
/// GPS-Punkte der Fahrt in diesem Bereich, Zeiten ab Anfang des Ergebnisses. `None` ohne Punkte.
pub fn begleitdatei(fahrt: &Fahrt, beginn_s: f64, laenge_s: f64, name: &str) -> Option<Begleitdatei> {
    let punkte: Vec<Punkt> = fahrt
        .gps
        .iter()
        .filter(|p| p.t_s >= beginn_s && p.t_s <= beginn_s + laenge_s)
        .map(|p| Punkt {
            time: Some(clipzeit(((p.t_s - beginn_s) * 1000.0).round() as u64)),
            lat: Some(p.lat),
            lon: Some(p.lon),
            speed: p.kmh,
            speed_ref: p.kmh.map(|_| "K".into()),
            track: p.kurs,
            ..Default::default()
        })
        .collect();
    if punkte.is_empty() {
        return None;
    }
    let mut b = Begleitdatei::neu(Some(name.into()), "dashcam-player", punkte);
    b.app = Some("DashcamPlayer".into());
    b.zeitbezug = Some("clip".into());
    b.speed_unit = Some("km/h".into());
    Some(b)
}

/// Größte Lücke zwischen zwei GPS-Punkten der Fahrt, über die beim Einbetten noch eingepasst wird (s).
const EINBETTEN_LUECKE_S: f64 = 5.0;

/// GPS-Punkte zum Einbetten in ein Ergebnis, das in der Fahrt bei `beginn_s` beginnt und `laenge_s` lang ist: einer je
/// Sekunde ab dem Anfang des Ergebnisses (Novatek-Blöcke tragen nur ganze Sekunden, die Leser zählen ab dem ersten
/// Punkt), zwischen den Punkten der Fahrt eingepasst; in längeren Lücken keiner. Zeit ist die Kamerazeit (als
/// Ortszeit). Leer, wenn GPS am Anfang fehlt – die Spur ließe sich sonst nicht mehr dem Bild zuordnen.
pub fn gps_zum_einbetten(fahrt: &Fahrt, beginn_s: f64, laenge_s: f64) -> Vec<dc_format::novatek::NovatekPunkt> {
    use dc_format::novatek::{NovatekPunkt, Variante, Zeit};
    let g = &fahrt.gps;
    let bei = |t: f64| -> Option<(f64, f64, Option<f64>, Option<f64>)> {
        let i = g.partition_point(|p| p.t_s < t);
        match (i.checked_sub(1).and_then(|j| g.get(j)), g.get(i)) {
            (_, Some(b)) if (b.t_s - t).abs() < 1e-6 => Some((b.lat, b.lon, b.kmh, b.kurs)),
            (Some(a), Some(b)) if b.t_s - a.t_s <= EINBETTEN_LUECKE_S => {
                let f = (t - a.t_s) / (b.t_s - a.t_s);
                let mix = |x: f64, y: f64| x + (y - x) * f;
                let kmh = match (a.kmh, b.kmh) {
                    (Some(x), Some(y)) => Some(mix(x, y)),
                    (x, y) => x.or(y),
                };
                Some((mix(a.lat, b.lat), mix(a.lon, b.lon), kmh, if f < 0.5 { a.kurs } else { b.kurs }))
            }
            // knapp vor dem ersten bzw. hinter dem letzten Punkt
            (Some(a), None) if t - a.t_s <= 1.0 => Some((a.lat, a.lon, a.kmh, a.kurs)),
            (None, Some(b)) if b.t_s - t <= 1.0 => Some((b.lat, b.lon, b.kmh, b.kurs)),
            _ => None,
        }
    };
    let erste = (fahrt.start_s + beginn_s).floor();
    let n = laenge_s.max(0.0).floor() as usize + 1;
    let punkte: Vec<(usize, NovatekPunkt)> = (0..n)
        .filter_map(|k| {
            let (lat, lon, kmh, kurs) = bei(beginn_s + k as f64)?;
            let (jahr, monat, tag, stunde, minute, sekunde) = zeit::zerlegen(erste + k as f64);
            let u = |v: i64| u32::try_from(v).unwrap_or(0);
            Some((
                k,
                NovatekPunkt {
                    zeit: Zeit {
                        jahr: u(jahr),
                        monat: u(monat),
                        tag: u(tag),
                        stunde: u(stunde),
                        minute: u(minute),
                        sekunde: u(sekunde),
                        ortszeit: true,
                    },
                    lat,
                    lon,
                    kmh: kmh.unwrap_or(0.0),
                    kurs: kurs.unwrap_or(0.0),
                    beschleunigung: None,
                    variante: Variante::A119v3,
                },
            ))
        })
        .collect();
    if punkte.first().is_none_or(|(k, _)| *k > 0) {
        return Vec::new();
    }
    punkte.into_iter().map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clip, Einlesestatistik, GpsPunkt, PerspektivenSpur, Teil};
    use dc_format::ereignis::{Einordnung, Sicherung};

    fn clip(p: &str) -> Clip {
        Clip {
            quelle: Quelle::Datei(p.into()),
            name: p.into(),
            rolle: Rolle::Front,
            aufnahme: None,
            start_s: Some(0.0),
            einordnung: Einordnung { sicherung: Sicherung::Ungesichert, grund: None, merkmal: String::new() },
            analyse: Default::default(),
            duplikat_von: None,
            inhalt: None,
        }
    }

    fn fahrt() -> (Bibliothek, Fahrt) {
        let bib = Bibliothek {
            clips: vec![clip("a.mp4"), clip("b.mp4"), clip("c.mp4")],
            fahrten: vec![],
            statistik: Einlesestatistik::default(),
            fotos: vec![],
        };
        let f = Fahrt {
            start_s: 1_795_887_663.0,
            dauer_s: 190.0,
            spuren: vec![PerspektivenSpur {
                rolle: Rolle::Front,
                teile: vec![
                    Teil { clip: 0, start_s: 0.0, dauer_s: 60.0, nur_telemetrie: false },
                    Teil { clip: 1, start_s: 60.0, dauer_s: 60.0, nur_telemetrie: false },
                    Teil { clip: 2, start_s: 130.0, dauer_s: 60.0, nur_telemetrie: false },
                ],
            }],
            luecken: vec![],
            gps: (0..190)
                .map(|i| GpsPunkt { t_s: i as f64, lat: 51.0, lon: 7.0, kmh: Some(50.0), kurs: None })
                .collect(),
            hud: vec![],
            ereignisse: vec![],
            zuschnitt: false,
        };
        (bib, f)
    }

    /// Einbetten: ein Punkt je Sekunde ab dem Anfang, eingepasst, mit Kamerazeit; ohne GPS am Anfang keiner.
    #[test]
    fn gps_je_sekunde_zum_einbetten() {
        let (_, mut f) = fahrt();
        // Breite steigt je Sekunde um 0,001°
        for p in &mut f.gps {
            p.lat = 51.0 + p.t_s * 0.001;
        }
        let p = gps_zum_einbetten(&f, 10.5, 3.2);
        assert_eq!(p.len(), 4, "0, 1, 2, 3 s");
        assert!((p[0].lat - 51.0105).abs() < 1e-9, "zwischen 10 s und 11 s: {}", p[0].lat);
        assert!((p[3].lat - 51.0135).abs() < 1e-9);
        assert_eq!(p[0].kmh, 50.0);
        // Kamerazeit des Beginns (1_795_887_663 + 10,5 → ganze Sekunde) als Ortszeit
        let z = &p[0].zeit;
        assert!(z.ortszeit);
        assert_eq!((z.jahr, z.monat, z.tag), (2026, 11, 28));
        assert_eq!(p[1].zeit.sekunde, (z.sekunde + 1) % 60);
        // GPS fehlt am Anfang: nichts
        f.gps.retain(|g| g.t_s >= 20.0);
        assert!(gps_zum_einbetten(&f, 15.0, 10.0).is_empty());
        // Lücke in der Mitte: dort kein Punkt, danach weiter
        let (_, mut f) = fahrt();
        f.gps.retain(|g| !(31.0..=39.0).contains(&g.t_s));
        assert_eq!(gps_zum_einbetten(&f, 28.0, 14.0).len(), 15 - 9, "28–30 und 40–42 s");
    }

    #[test]
    fn ueber_dateigrenze() {
        let (bib, f) = fahrt();
        let p = planen(&bib, &f, 50.0, 70.0);
        assert_eq!(p.len(), 1);
        let t = &p[0].teile;
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].in_s, t[0].out_s, t[0].ganz), (50.0, 60.0, false));
        assert_eq!((t[1].in_s, t[1].out_s, t[1].ganz), (0.0, 10.0, false));
        assert!(!p[0].luecke);
    }

    #[test]
    fn ganze_dateien_und_luecke() {
        let (bib, f) = fahrt();
        let p = planen(&bib, &f, 0.0, 190.0);
        assert!(p[0].teile.iter().all(|t| t.ganz));
        assert!(p[0].luecke, "zwischen b (bis 120 s) und c (ab 130 s) fehlt Material");
        assert!(planen(&bib, &f, 121.0, 129.0).is_empty());
    }

    #[test]
    fn nachsicherung_hin_und_zurueck() {
        let n = Nachsicherung { grund: "Beinahe-Unfall".into(), notiz: " Radfahrer von rechts ".into() };
        let mut b = begleitdatei_leer("x.mp4");
        assert!(Nachsicherung::aus(&b).is_none());
        n.eintragen(&mut b);
        let zurueck = Begleitdatei::lesen(&b.schreiben()).unwrap();
        assert_eq!(
            Nachsicherung::aus(&zurueck),
            Some(Nachsicherung { grund: "Beinahe-Unfall".into(), notiz: "Radfahrer von rechts".into() })
        );
        assert!(Nachsicherung::default().leer());
    }

    #[test]
    fn name_und_begleitdatei() {
        let (_, f) = fahrt();
        assert_eq!(dateiname(&f, 10.0, Rolle::SaeuleLinks), "2026-11-28_17-41-13_Säule-links.mp4");
        // Vorlagen
        let felder = |ort| Namensfelder {
            beginn_s: f.start_s + 10.0,
            rolle: Rolle::Front,
            ort,
            ort_unbekannt: None,
            text: None,
            original: None,
        };
        assert_eq!(
            dateiname_aus("{datum}_{ort}_{perspektive}", &felder(Some("Söflingen, Ulm"))),
            "2026-11-28_Söflingen-Ulm_Front.mp4"
        );
        // fehlender Ort: kein doppelter Trenner, kein Trenner am Ende
        assert_eq!(dateiname_aus("{datum}_{ort}_{perspektive}", &felder(None)), "2026-11-28_Front.mp4");
        // {grund} aus älteren Vorlagen fällt weg
        assert_eq!(dateiname_aus("{grund} {zeit}_{ort}", &felder(None)), "17-41-13.mp4");
        // störende Zeichen, Endung schon in der Vorlage, leer
        let frage = if cfg!(windows) { "？" } else { "?" };
        assert_eq!(dateiname_aus("a/b:c*{zeit}.mp4", &felder(None)), "a-b-c-17-41-13.mp4");
        assert_eq!(dateiname_aus("a?{zeit}", &felder(None)), format!("a{frage}17-41-13.mp4"));
        // unbekannter Ort: Ersatz (Standard „?“) statt Weglassen; ein bekannter Ort bleibt
        let unbekannt = Namensfelder { ort_unbekannt: Some(ORT_UNBEKANNT), ..felder(None) };
        assert_eq!(dateiname_aus("{datum}_{ort}_{perspektive}", &unbekannt), format!("2026-11-28_{frage}_Front.mp4"));
        let eigener = Namensfelder { ort_unbekannt: Some("Ort unbekannt"), ..felder(None) };
        assert_eq!(dateiname_aus("{ort}_{zeit}", &eigener), "Ort unbekannt_17-41-13.mp4");
        let bekannt = Namensfelder { ort: Some("Ulm"), ..unbekannt };
        assert_eq!(dateiname_aus("{ort}", &bekannt), "Ulm.mp4");
        assert_eq!(dateiname_aus("{ort}", &felder(None)), "Zuschnitt.mp4");
        let mit_text = Namensfelder { text: Some(" Rot über Kreuzung: A7 "), ..felder(None) };
        assert_eq!(
            dateiname_aus("{datum}_{text}_{perspektive}", &mit_text),
            "2026-11-28_Rot über Kreuzung-A7_Front.mp4"
        );
        assert_eq!(dateiname_aus(VORLAGE, &felder(None)), dateiname(&f, 10.0, Rolle::Front));
        // Name der Originaldatei, auch in der langen Schreibweise; fehlt er, fällt er weg
        let mit_original = Namensfelder { original: Some("20261128174103_000123A"), ..felder(None) };
        assert_eq!(dateiname_aus("{original}_{perspektive}", &mit_original), "20261128174103_000123A_Front.mp4");
        assert_eq!(dateiname_aus("{Original Dateiname}", &mit_original), "20261128174103_000123A.mp4");
        assert_eq!(dateiname_aus("{datum}_{original}", &felder(None)), "2026-11-28.mp4");
        let b = begleitdatei(&f, 10.0, 5.0, "x.mp4").unwrap();
        assert_eq!(b.points.len(), 6);
        assert_eq!(b.points[0].time.as_deref(), Some("2000-01-01T00:00:00.000"));
        assert_eq!(b.points[5].time.as_deref(), Some("2000-01-01T00:00:05.000"));
        assert!(begleitdatei(&f, 500.0, 5.0, "x.mp4").is_none());
    }
}
