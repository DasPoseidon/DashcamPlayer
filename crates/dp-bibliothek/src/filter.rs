//! Fahrten filtern und suchen (Lastenheft L-8): Tag, gesichert, benannter Ort, Kartenausschnitt, Ereignisse,
//! Tempo, Dauer, Kamera und Freitext.

use crate::{Bibliothek, Clip, Fahrt, FahrtEreignisArt, Quelle, zeit};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Ein benannter Ort: Punkt und Radius (L-8.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ort {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub radius_m: f64,
}

/// Rechteck (Breite/Länge): (Süd, West, Nord, Ost).
pub type Rechteck = (f64, f64, f64, f64);

/// Alle Bedingungen; was `None`/`false`/leer ist, filtert nicht.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    /// Tag (Tage seit 1970).
    pub tag: Option<i64>,
    pub nur_gesicherte: bool,
    /// Nur Zuschnitte (L-13) – z. B. zum Einsenden.
    pub nur_zuschnitte: bool,
    /// Nur die ungeschnittenen Fahrten (keine Zuschnitte).
    pub nur_ungeschnittene: bool,
    /// Nur Fahrten mit Aufnahmen aus dem Parkmodus.
    pub nur_parkmodus: bool,
    /// Fahrt führt durch diesen Ort.
    pub ort: Option<Ort>,
    /// Fahrt hat einen Punkt in diesem Ausschnitt.
    pub ausschnitt: Option<Rechteck>,
    /// Fahrt hat ein Ereignis (G-Spitze, Bremsen, Ausweichen, Sicherung, Parkmodus).
    pub mit_ereignis: bool,
    /// Höchsttempo mindestens so hoch (km/h).
    pub tempo_ab_kmh: Option<f64>,
    /// Dauer mindestens (s).
    pub dauer_ab_s: Option<f64>,
    /// Alle Wörter müssen in den Texten der Fahrt vorkommen (Groß-/Kleinschreibung egal).
    pub text: String,
    /// Schlagwort (ohne „#“, klein): eine Notiz der Fahrt oder eines ihrer Lesezeichen trägt „#schlagwort“ (L-15).
    pub schlagwort: Option<String>,
    /// Kameraart (ein Wert aus [`KAMERAARTEN`] oder [`ANDERE`]); prüft nur [`Filter::passt_in`].
    pub kamera: Option<String>,
    /// Nur Fahrten mit Dateien unter diesen Ordnern (z. B. „nur Speicherkarte“); prüft nur [`Filter::passt_in`].
    pub nur_unter: Vec<std::path::PathBuf>,
}

/// Kameraarten, die an den Aufnahmen erkannt werden (L-8.4, L-19).
pub const KAMERAARTEN: [&str; 3] = ["tesla", "novatek", "blackvue"];
/// Für den Filter: keine erkannte Kameraart.
pub const ANDERE: &str = "andere";

/// Kameraart eines Clips: Tesla (Telemetrie, Merkmal oder Ordner „TeslaCam“), Novatek (eingebettetes GPS), BlackVue
/// (Dateiname `JJJJMMTT_hhmmss_<Art><Perspektive>`).
pub fn kameraart_clip(c: &Clip) -> Option<&'static str> {
    let pfad = match &c.quelle {
        Quelle::Datei(p) | Quelle::NurTelemetrie(p) => Some(p.as_path()),
        Quelle::Testbild { .. } => None,
    };
    let tesla = c.analyse.telemetrie_quelle.as_deref() == Some("tesla-sei")
        || c.einordnung.merkmal.starts_with("tesla:")
        || pfad.is_some_and(|p| p.components().any(|k| k.as_os_str().eq_ignore_ascii_case("TeslaCam")));
    if tesla {
        Some(KAMERAARTEN[0])
    } else if c.analyse.telemetrie_quelle.as_deref() == Some("novatek") {
        Some(KAMERAARTEN[1])
    } else if pfad
        .and_then(|p| p.file_stem())
        .is_some_and(|n| dc_format::ereignis::blackvue_art(&n.to_string_lossy()).is_some())
    {
        Some(KAMERAARTEN[2])
    } else {
        None
    }
}

/// Häufigste erkannte Kameraart unter Clips (ohne Duplikate); `None`, wenn keine erkannt ist.
pub fn kameraart_von<'a>(clips: impl Iterator<Item = &'a Clip>) -> Option<&'static str> {
    let mut zahl = [0usize; KAMERAARTEN.len()];
    for c in clips.filter(|c| c.duplikat_von.is_none()) {
        if let Some(i) = kameraart_clip(c).and_then(|a| KAMERAARTEN.iter().position(|k| *k == a)) {
            zahl[i] += 1;
        }
    }
    let (i, n) = zahl.iter().enumerate().max_by_key(|(_, n)| **n)?;
    (*n > 0).then_some(KAMERAARTEN[i])
}

/// Kameraart einer Fahrt für den Filter: die häufigste ihrer Dateien, sonst [`ANDERE`].
pub fn kameraart_fahrt(bib: &Bibliothek, f: &Fahrt) -> &'static str {
    kameraart_von(f.spuren.iter().flat_map(|s| &s.teile).filter_map(|t| bib.clips.get(t.clip))).unwrap_or(ANDERE)
}

/// Abstand zweier Punkte in m (für kurze Strecken genau genug).
pub fn abstand_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let dy = (b.0 - a.0) * 111_195.0;
    let dx = (b.1 - a.1) * 111_195.0 * ((a.0 + b.0) / 2.0).to_radians().cos();
    dx.hypot(dy)
}

/// Führt die Fahrt durch den Ort (ein GPS-Punkt im Radius)?
pub fn durch_ort(f: &Fahrt, o: &Ort) -> bool {
    f.gps.iter().any(|p| abstand_m((p.lat, p.lon), (o.lat, o.lon)) <= o.radius_m)
}

/// Hat die Fahrt einen GPS-Punkt im Rechteck?
pub fn im_ausschnitt(f: &Fahrt, r: Rechteck) -> bool {
    f.gps.iter().any(|p| p.lat >= r.0 && p.lat <= r.2 && p.lon >= r.1 && p.lon <= r.3)
}

/// Höchsttempo (GPS oder Fahrzeug).
pub fn hoechsttempo(f: &Fahrt) -> Option<f64> {
    f.gps.iter().filter_map(|p| p.kmh).chain(f.hud.iter().filter_map(|h| h.kmh)).reduce(f64::max)
}

fn hat_ereignis(f: &Fahrt) -> bool {
    f.ereignisse.iter().any(|e| {
        matches!(
            e.art,
            FahrtEreignisArt::Gesichert(_)
                | FahrtEreignisArt::Parkmodus
                | FahrtEreignisArt::GSpitze { .. }
                | FahrtEreignisArt::StarkesBremsen { .. }
                | FahrtEreignisArt::Ausweichen { .. }
        )
    })
}

/// Hat die Fahrt Aufnahmen aus dem Parkmodus?
pub fn hat_parkmodus(f: &Fahrt) -> bool {
    f.ereignisse.iter().any(|e| e.art == FahrtEreignisArt::Parkmodus)
}

impl Filter {
    /// Filtert irgendetwas?
    pub fn aktiv(&self) -> bool {
        !self.text.trim().is_empty() || Self { text: String::new(), ..self.clone() } != Self::default()
    }

    /// Passt die Fahrt? `texte`: durchsuchbare Texte der Fahrt (Datum, Notizen, Ortsnamen, Gründe …).
    pub fn passt(&self, f: &Fahrt, texte: &[String]) -> bool {
        self.tag.is_none_or(|t| zeit::tag(f.start_s) == t)
            && (!self.nur_gesicherte || f.gesichert())
            && (!self.nur_zuschnitte || f.zuschnitt)
            && (!self.nur_ungeschnittene || !f.zuschnitt)
            && (!self.nur_parkmodus || hat_parkmodus(f))
            && self.ort.as_ref().is_none_or(|o| durch_ort(f, o))
            && self.ausschnitt.is_none_or(|r| im_ausschnitt(f, r))
            && (!self.mit_ereignis || hat_ereignis(f))
            && self.tempo_ab_kmh.is_none_or(|v| hoechsttempo(f).is_some_and(|h| h >= v))
            && self.dauer_ab_s.is_none_or(|d| f.dauer_s >= d)
            && text_passt(&self.text, texte)
            && self.schlagwort.as_ref().is_none_or(|s| texte.iter().any(|t| schlagwoerter(t).contains(s)))
    }

    /// Wie [`Filter::passt`], dazu die Bedingungen, die die Bibliothek brauchen (Kamera).
    pub fn passt_in(&self, bib: &Bibliothek, f: &Fahrt, texte: &[String]) -> bool {
        self.passt(f, texte)
            && self.kamera.as_deref().is_none_or(|k| kameraart_fahrt(bib, f) == k)
            && (self.nur_unter.is_empty()
                || f.spuren.iter().flat_map(|s| &s.teile).any(|t| match &bib.clips[t.clip].quelle {
                    crate::Quelle::Datei(p) | crate::Quelle::NurTelemetrie(p) => {
                        self.nur_unter.iter().any(|o| p.starts_with(o))
                    }
                    crate::Quelle::Testbild { .. } => false,
                }))
    }
}

/// Schlagwörter in einem Text: Wörter mit „#“ davor (Buchstaben, Ziffern, „-“ und „_“), klein geschrieben, ohne
/// Doppelte, in der Reihenfolge des Auftretens. „#“ allein oder vor einer Zahl allein („#3“) zählt nicht.
pub fn schlagwoerter(text: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for (i, _) in text.match_indices('#') {
        // nur am Wortanfang
        if text[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric()) {
            continue;
        }
        let wort: String =
            text[i + 1..].chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
        let wort = wort.trim_end_matches(['-', '_']).to_lowercase();
        if wort.chars().any(char::is_alphabetic) && !v.contains(&wort) {
            v.push(wort);
        }
    }
    v
}

/// Alle Wörter der Suche kommen in einem der Texte vor (ohne Groß-/Kleinschreibung).
pub fn text_passt(suche: &str, texte: &[String]) -> bool {
    let klein: Vec<String> = texte.iter().map(|t| t.to_lowercase()).collect();
    suche.split_whitespace().all(|w| {
        let w = w.to_lowercase();
        klein.iter().any(|t| t.contains(&w))
    })
}

/// Fahrten je Tag (Tage seit 1970) – für den Kalender.
pub fn je_tag(fahrten: &[Fahrt]) -> BTreeMap<i64, usize> {
    let mut m = BTreeMap::new();
    for f in fahrten {
        *m.entry(zeit::tag(f.start_s)).or_insert(0) += 1;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fahrt(start: f64) -> Fahrt {
        crate::demo().fahrten[0].clone().mit_start(start)
    }

    impl Fahrt {
        fn mit_start(mut self, s: f64) -> Self {
            self.start_s = s;
            self
        }
    }

    #[test]
    fn bedingungen() {
        let f = fahrt(1_795_887_663.0);
        let leer = Filter::default();
        assert!(!leer.aktiv());
        assert!(leer.passt(&f, &[]));
        let tag = zeit::tag(f.start_s);
        assert!(Filter { tag: Some(tag), ..Default::default() }.passt(&f, &[]));
        assert!(!Filter { tag: Some(tag + 1), ..Default::default() }.passt(&f, &[]));
        // Demo-Runde um 51,5° N / 7,5° O mit Radius ~1,1 km
        let mitte = Ort { name: "Mitte".into(), lat: 51.5, lon: 7.5, radius_m: 300.0 };
        let rand = Ort { name: "Rand".into(), lat: 51.51, lon: 7.5, radius_m: 100.0 };
        assert!(!Filter { ort: Some(mitte), ..Default::default() }.passt(&f, &[]));
        assert!(Filter { ort: Some(rand), ..Default::default() }.passt(&f, &[]));
        assert!(Filter { ausschnitt: Some((51.505, 7.49, 51.52, 7.51)), ..Default::default() }.passt(&f, &[]));
        assert!(!Filter { ausschnitt: Some((52.0, 7.0, 52.1, 7.1)), ..Default::default() }.passt(&f, &[]));
        assert!(Filter { mit_ereignis: true, ..Default::default() }.passt(&f, &[]));
        assert!(!Filter { nur_zuschnitte: true, ..Default::default() }.passt(&f, &[]));
        let park = Fahrt { ereignisse: vec![crate::FahrtEreignis::neu(0.0, FahrtEreignisArt::Parkmodus)], ..f.clone() };
        assert!(!Filter { nur_parkmodus: true, ..Default::default() }.passt(&f, &[]));
        assert!(Filter { nur_parkmodus: true, ..Default::default() }.passt(&park, &[]));
        // Kamera: die Demo hat Testbilder ohne erkannte Kamera
        let mut b = crate::demo();
        let k = |k: &str| Filter { kamera: Some(k.into()), ..Default::default() };
        assert!(k(ANDERE).passt_in(&b, &b.fahrten[0], &[]) && k(ANDERE).aktiv());
        assert!(!k("tesla").passt_in(&b, &b.fahrten[0], &[]));
        for c in &mut b.clips {
            c.analyse.telemetrie_quelle = Some("tesla-sei".into());
        }
        assert!(k("tesla").passt_in(&b, &b.fahrten[0], &[]));
        assert!(
            Filter { nur_zuschnitte: true, ..Default::default() }.passt(&Fahrt { zuschnitt: true, ..f.clone() }, &[])
        );
        assert!(Filter { nur_ungeschnittene: true, ..Default::default() }.passt(&f, &[]));
        assert!(
            !Filter { nur_ungeschnittene: true, ..Default::default() }
                .passt(&Fahrt { zuschnitt: true, ..f.clone() }, &[])
        );
        assert!(Filter { tempo_ab_kmh: Some(75.0), ..Default::default() }.passt(&f, &[]));
        assert!(!Filter { tempo_ab_kmh: Some(90.0), ..Default::default() }.passt(&f, &[]));
        assert!(!Filter { dauer_ab_s: Some(600.0), ..Default::default() }.passt(&f, &[]));
        let texte = vec!["28.11.2026".to_owned(), "Baustelle an der Brücke".to_owned()];
        let suche = |t: &str| Filter { text: t.into(), ..Default::default() };
        assert!(suche("brücke").passt(&f, &texte));
        assert!(suche("  baustelle 28.11 ").passt(&f, &texte));
        assert!(!suche("baustelle tunnel").passt(&f, &texte));
        // Schlagwörter
        let texte = vec!["Lkw schneidet #Gefahr #lkw-überholer, Video #2".to_owned(), "x#nicht".to_owned()];
        assert_eq!(schlagwoerter(&texte[0]), ["gefahr", "lkw-überholer"]);
        assert!(schlagwoerter(&texte[1]).is_empty());
        let mit = |s: &str| Filter { schlagwort: Some(s.into()), ..Default::default() };
        assert!(mit("gefahr").passt(&f, &texte));
        assert!(!mit("gefah").passt(&f, &texte));
        assert!(mit("gefahr").aktiv());
        assert!(!suche("   ").aktiv());
        assert!(suche("x").aktiv());
    }

    #[test]
    fn abstand_und_tage() {
        assert!((abstand_m((51.5, 7.5), (51.501, 7.5)) - 111.2).abs() < 0.5);
        let f = [fahrt(0.0), fahrt(3600.0), fahrt(86_400.0 * 3.0)];
        let m = je_tag(&f);
        assert_eq!(m.get(&0), Some(&2));
        assert_eq!(m.get(&3), Some(&1));
    }
}
