//! Auswertung einer einzelnen Datei – das, was einmal gerechnet und dann zwischengespeichert wird.

use dc_analyse::ereignisse::{self, Ereignis};
use dc_format::{novatek, siebzigmai, tesla};
use dc_io::Datei;
use dc_mp4::SpurArt;
use dc_spur::Spur;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Steigt, wenn sich die Auswertung verbessert – ältere Einträge im Zwischenspeicher werden dann neu gerechnet.
pub const AUSWERTER_VERSION: u32 = 11;

/// Werte für die Einblendung über dem Video (HUD), höchstens 5 je Sekunde.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HudPunkt {
    /// s ab Clipanfang (in der Fahrt: ab Fahrtbeginn).
    pub t_s: f64,
    pub kmh: Option<f64>,
    pub gang: Option<String>,
    pub lenkwinkel: Option<f64>,
    pub blinker_links: bool,
    pub blinker_rechts: bool,
    pub bremse: bool,
    pub autopilot: Option<String>,
    /// Gaspedal in Prozent (Tesla) – für das Diagramm (L-4.4).
    #[serde(default)]
    pub gaspedal: Option<f64>,
    /// Beschleunigung in g: Abweichung vom Mittel der Datei (ohne Erdanziehung und Einbaulage), für das Diagramm.
    #[serde(default)]
    pub g: Option<f64>,
}

/// Ergebnis der Auswertung einer Datei.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DateiAnalyse {
    pub dauer_s: Option<f64>,
    pub breite: u16,
    pub hoehe: u16,
    pub codec: String,
    pub bilder_je_s: Option<f64>,
    /// `tesla-sei`, `novatek` oder leer.
    pub telemetrie_quelle: Option<String>,
    pub spur: Option<Spur>,
    pub hud: Vec<HudPunkt>,
    /// G-Spitzen, starkes Bremsen (Zeiten ab Clipanfang).
    pub ereignisse: Vec<Ereignis>,
    pub fehler: Option<String>,
    /// Uhrzeit laut GPS (UTC, s seit 1970) am Anfang der Datei – zum Vergleich mit der Kamerauhr (L-19).
    #[serde(default)]
    pub gps_utc_s: Option<f64>,
    /// Uhrzeit der Einblendung am Dateianfang (s seit 1970, Kamerazeit), per OCR gelesen (L-6) – nur aus der
    /// Begleitdatei im OCR-Ordner, nicht zwischengespeichert.
    #[serde(skip)]
    pub einblendung_start_s: Option<f64>,
}

/// Datei auswerten. `telemetrie = false` liest nur die Medieninfo (Nebenperspektiven einer Aufnahme).
pub fn analysieren(pfad: &Path, telemetrie: bool) -> DateiAnalyse {
    analysieren_mit(pfad, telemetrie, &|_| {})
}

/// Schritt beim Auswerten einer Datei (für die Statuszeile).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schritt {
    /// Im Zwischenspeicher nachsehen.
    Zwischenspeicher,
    /// Aufbau der Videodatei lesen (Spuren, Dauer, Auflösung).
    Oeffnen,
    /// GPS und Sensoren aus Video, Begleit- oder Protokolldatei lesen.
    Telemetrie,
}

/// Wie [`analysieren`]; `schritt` erfährt, woran gerade gearbeitet wird.
pub fn analysieren_mit(pfad: &Path, telemetrie: bool, schritt: &dyn Fn(Schritt)) -> DateiAnalyse {
    let mut a = DateiAnalyse::default();
    schritt(Schritt::Oeffnen);
    let r = match Datei::oeffnen(pfad) {
        Ok(r) => r,
        Err(e) => {
            a.fehler = Some(e.to_string());
            return a;
        }
    };
    let film = match dc_mp4::lesen(&r) {
        Ok(f) => f,
        Err(e) => {
            a.fehler = Some(e.to_string());
            return a;
        }
    };
    if let Some(v) = film.spuren.iter().find(|s| s.art == SpurArt::Video) {
        a.dauer_s = Some(if v.dauer > 0 { v.dauer_s() } else { film.dauer_s() });
        (a.breite, a.hoehe, a.codec) = (v.breite, v.hoehe, v.codec_text());
        let d = v.dauer_s();
        a.bilder_je_s = (d > 0.0).then(|| v.proben.len() as f64 / d);
    } else {
        a.dauer_s = Some(film.dauer_s());
    }
    if !telemetrie {
        return a;
    }
    schritt(Schritt::Telemetrie);
    let mut beschleunigung = Vec::new();
    if let Some(b) = telemetrie_aus(pfad, &r, &film, &mut a, &mut beschleunigung) {
        aus_begleitung(&mut a, &b);
        if let Some(ms2) = in_ms2(&beschleunigung) {
            g_ins_hud(&mut a.hud, &ms2);
            // wie bei Tesla: G-Spitzen auch aus dem G-Sensor der Kamera (vorher nur die Kurve, nie ein Vorschlag)
            a.ereignisse.extend(ereignisse::g_spitzen(&ms2, ERFASSEN_AB_G.0));
        }
    }
    a.ereignisse.sort_by(|x, y| x.t_s.total_cmp(&y.t_s));
    a
}

/// Telemetrie aus dem Video als Begleitdatei (Tesla-SEI oder Novatek, bei 70mai aus dem GPS-Protokoll der Karte);
/// füllt bei Tesla das HUD und G-Spitzen. Novatek und 70mai: `beschleunigung` bekommt den G-Sensor (s ab dem ersten
/// Punkt bzw. ab Clipanfang, Rohwerte), falls die Kamera ihn mitschreibt.
fn telemetrie_aus(
    pfad: &Path,
    r: &Datei,
    film: &dc_mp4::Film,
    a: &mut DateiAnalyse,
    beschleunigung: &mut Vec<(f64, [f64; 3])>,
) -> Option<dc_begleit::Begleitdatei> {
    // Tesla: nur so viele Bilder lesen, wie für 5 Punkte je Sekunde nötig
    let schritt = a.bilder_je_s.map_or(1, |f| (f / 5.0).round().max(1.0) as usize);
    let bilder = tesla::telemetrie(r, film, tesla::Optionen { schritt, ..Default::default() }).unwrap_or_default();
    if !bilder.is_empty() {
        a.telemetrie_quelle = Some("tesla-sei".into());
        let g = g_betraege(&bilder.iter().map(|b| b.daten.beschleunigung).collect::<Vec<_>>());
        a.hud = bilder
            .iter()
            .zip(g)
            .map(|(b, g)| HudPunkt {
                t_s: b.zeit_s,
                kmh: Some(b.daten.tempo_kmh()),
                gang: Some(b.daten.gang.zeichen().into()),
                lenkwinkel: Some(f64::from(b.daten.lenkwinkel)),
                blinker_links: b.daten.blinker_links,
                blinker_rechts: b.daten.blinker_rechts,
                bremse: b.daten.bremse,
                autopilot: Some(autopilot_text(&b.daten.autopilot).into()),
                gaspedal: Some(f64::from(b.daten.gaspedal) * 100.0),
                g: Some(g),
            })
            .collect();
        let g: Vec<(f64, [f64; 3])> = bilder.iter().map(|b| (b.zeit_s, b.daten.beschleunigung)).collect();
        a.ereignisse.extend(ereignisse::g_spitzen(&g, ERFASSEN_AB_G.0));
        return Some(tesla::begleitdatei(&bilder, None));
    }
    let p = novatek::lesen(r, film, novatek::Optionen::default()).unwrap_or_default();
    let sek = |z: &novatek::Zeit| f64::from(z.stunde * 3600 + z.minute * 60 + z.sekunde);
    if let Some(erster) = p.first().map(|q| sek(&q.zeit)) {
        *beschleunigung =
            p.iter().filter_map(|q| Some(((sek(&q.zeit) - erster).rem_euclid(86_400.0), q.beschleunigung?))).collect();
    }
    if !p.is_empty() {
        a.telemetrie_quelle = Some("novatek".into());
        return Some(novatek::begleitdatei(&p, None));
    }
    // 70mai: Protokoll im Wurzelordner der Karte
    let name = pfad.file_name()?.to_string_lossy();
    let schluessel = siebzigmai::schluessel(&name)?;
    let protokoll = siebzigmai_protokoll(pfad)?;
    let messungen = protokoll.get(&schluessel)?;
    let (b, g) = siebzigmai::begleitdatei(messungen, a.dauer_s, None);
    *beschleunigung = g;
    (!b.points.is_empty()).then(|| {
        a.telemetrie_quelle = Some("70mai".into());
        b
    })
}

type Protokoll = Arc<HashMap<String, Vec<siebzigmai::Messung>>>;

/// Zwischenspeicher der gelesenen 70mai-Protokolle: Ordner → (Fingerabdruck der Dateien, Inhalt). Das Protokoll
/// gilt für die ganze Karte und wäre sonst für jedes Video neu zu lesen.
static PROTOKOLLE: Mutex<Vec<(PathBuf, u64, Protokoll)>> = Mutex::new(Vec::new());

/// GPS-Protokoll einer 70mai-Karte zum Video `pfad`: `GPSData*.txt` im Ordner des Videos oder bis zu zwei Ebenen
/// darüber (`Karte/Normal/Front/NO….MP4`). Mehrere Protokolldateien werden zusammengelegt.
fn siebzigmai_protokoll(pfad: &Path) -> Option<Protokoll> {
    for ordner in pfad.ancestors().skip(1).take(3) {
        let Ok(rd) = std::fs::read_dir(ordner) else { continue };
        let mut dateien: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.file_name().is_some_and(|n| siebzigmai::ist_protokoll(&n.to_string_lossy())))
            .collect();
        if dateien.is_empty() {
            continue;
        }
        dateien.sort();
        let mut stand: u64 = 0;
        for d in &dateien {
            if let Ok(m) = std::fs::metadata(d) {
                let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                stand = stand.wrapping_mul(31).wrapping_add(m.len() ^ t.map_or(0, |d| d.as_secs()));
            }
        }
        let mut speicher = PROTOKOLLE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, _, p)) = speicher.iter().find(|(o, s, _)| o == ordner && *s == stand) {
            return Some(p.clone());
        }
        let mut alle: HashMap<String, Vec<siebzigmai::Messung>> = HashMap::new();
        for d in &dateien {
            let Some(p) = std::fs::read_to_string(d).ok().and_then(|t| siebzigmai::lesen(&t)) else { continue };
            for (k, mut m) in p {
                alle.entry(k).or_default().append(&mut m);
            }
        }
        let p = Arc::new(alle);
        speicher.retain(|(o, ..)| o != ordner);
        speicher.push((ordner.to_path_buf(), stand, p.clone()));
        return Some(p);
    }
    None
}

/// HUD nur mit dem Tempo der Spur (Kameras ohne eigene Fahrzeugdaten).
pub(crate) fn hud_aus_spur(s: &Spur) -> Vec<HudPunkt> {
    s.punkte
        .iter()
        .map(|p| HudPunkt {
            t_s: p.t_ms as f64 / 1000.0,
            kmh: p.kmh,
            gang: None,
            lenkwinkel: None,
            blinker_links: false,
            blinker_rechts: false,
            ..Default::default()
        })
        .collect()
}

/// Rohwerte des G-Sensors einer Kamera ohne Fahrzeugdaten (Novatek) in m/s². Die Einheit unterscheidet sich je
/// Kamera – sie wird am Median erkannt (Erdanziehung ≈ 1 g bzw. ≈ 9,8 m/s²); passt keine, `None`.
fn in_ms2(beschleunigung: &[(f64, [f64; 3])]) -> Option<Vec<(f64, [f64; 3])>> {
    if beschleunigung.len() < 3 {
        return None;
    }
    let mut betraege: Vec<f64> =
        beschleunigung.iter().map(|(_, a)| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()).collect();
    betraege.sort_by(f64::total_cmp);
    let schwere = betraege[betraege.len() / 2];
    let faktor = if (0.6..=1.6).contains(&schwere) {
        9.806_65
    } else if (6.0..=14.0).contains(&schwere) {
        1.0
    } else {
        return None;
    };
    Some(beschleunigung.iter().map(|(t, a)| (*t, a.map(|w| w * faktor))).collect())
}

/// G-Sensor der Kamera (in m/s², s. [`in_ms2`]) ins HUD: Betrag der Abweichung vom Median in g, zum nächsten Punkt
/// (höchstens 0,6 s entfernt).
fn g_ins_hud(hud: &mut [HudPunkt], beschleunigung: &[(f64, [f64; 3])]) {
    if beschleunigung.len() < 3 || hud.iter().any(|h| h.g.is_some()) {
        return;
    }
    let werte: Vec<[f64; 3]> = beschleunigung.iter().map(|(_, a)| *a).collect();
    let g: Vec<(f64, f64)> = beschleunigung.iter().map(|(t, _)| *t).zip(g_betraege(&werte)).collect();
    for h in hud.iter_mut() {
        let i = g.partition_point(|(t, _)| *t < h.t_s);
        let naechster = [i.checked_sub(1), Some(i)]
            .into_iter()
            .flatten()
            .filter_map(|j| g.get(j))
            .min_by(|a, b| (a.0 - h.t_s).abs().total_cmp(&(b.0 - h.t_s).abs()));
        h.g = naechster.filter(|(t, _)| (t - h.t_s).abs() <= 0.6).map(|(_, g)| *g);
    }
}

/// Betrag der Beschleunigung (m/s²) gegenüber dem Median-Vektor der Datei in g – so fallen Erdanziehung und
/// Einbaulage heraus (wie bei den G-Spitzen im Kern).
fn g_betraege(werte: &[[f64; 3]]) -> Vec<f64> {
    let median = |k: usize| {
        let mut v: Vec<f64> = werte.iter().map(|a| a[k]).collect();
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };
    let m = [median(0), median(1), median(2)];
    werte
        .iter()
        .map(|a| ((a[0] - m[0]).powi(2) + (a[1] - m[1]).powi(2) + (a[2] - m[2]).powi(2)).sqrt() / 9.806_65)
        .collect()
}

/// Begleitdatei → bereinigte Spur, HUD (falls noch leer) und Ereignisse aus dem Tempo.
fn aus_begleitung(a: &mut DateiAnalyse, b: &dc_begleit::Begleitdatei) {
    a.gps_utc_s = gps_utc(b);
    let Some(mut s) = dc_spur::aus_begleitdatei(b, 0, false) else { return };
    dc_spur::position::im_meer_verwerfen(&mut s);
    dc_spur::position::spruenge_verwerfen(&mut s, 2);
    if a.hud.is_empty() {
        a.hud = hud_aus_spur(&s);
    }
    let tempo: Vec<(f64, f64)> = a.hud.iter().filter_map(|h| Some((h.t_s, h.kmh?))).collect();
    a.ereignisse.extend(ereignisse::starkes_bremsen(&tempo, ERFASSEN_AB_G.1, 1.0));
    // Ausweichbewegung: aus dem Lenkwinkel (Tesla), sonst aus dem Kurs – nur bei dichter Spur (≥ 2 Punkte/s)
    let lenkung: Vec<(f64, f64, f64)> = a.hud.iter().filter_map(|h| Some((h.t_s, h.lenkwinkel?, h.kmh?))).collect();
    let quer = if !lenkung.is_empty() {
        ereignisse::quer_aus_lenkung(&lenkung)
    } else {
        let kurs: Vec<(f64, f64, f64)> =
            s.punkte.iter().filter_map(|p| Some((p.t_ms as f64 / 1000.0, p.kurs?, p.kmh?))).collect();
        let dicht = kurs.len() >= 2 && (kurs[kurs.len() - 1].0 - kurs[0].0) / (kurs.len() - 1) as f64 <= 0.5;
        if dicht { ereignisse::quer_aus_kurs(&kurs) } else { Vec::new() }
    };
    a.ereignisse.extend(ereignisse::ausweichen(&quer, ERFASSEN_AB_G.2, 2.0));
    a.spur = Some(s);
}

/// UTC-Zeit des ersten Punkts mit echter Uhrzeit (mit „Z“) – die Spur beginnt bei ihm, also etwa am Dateianfang.
/// `None` bei Zeiten ab Clipanfang oder Ortszeit.
fn gps_utc(b: &dc_begleit::Begleitdatei) -> Option<f64> {
    if b.zeitbezug.as_deref() == Some("clip") {
        return None;
    }
    let t = b.points.iter().filter_map(|p| p.time.as_deref()).find(|t| !t.is_empty())?;
    if !t.trim_end().ends_with('Z') {
        return None;
    }
    dc_spur::spur::zeit_s(t).filter(|s| *s > 946_684_800.0) // nach 2000: kein leerer GPS-Zeitstempel
}

/// Ab dieser Stärke (g) werden Ereignisse erfasst und zwischengespeichert: (G-Spitze, Bremsen, Ausweichen). Welche
/// davon gezeigt werden, entscheiden die einstellbaren [`Schwellen`] beim Bilden der Fahrten – so muss beim Ändern
/// einer Schwelle nichts neu ausgewertet werden.
pub const ERFASSEN_AB_G: (f64, f64, f64) = (0.25, 0.25, 0.25);

/// Ab welcher Stärke (g) Ereignisse gezeigt werden (Lastenheft L-7, einstellbar).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Schwellen {
    pub g_spitze: f64,
    pub bremsen: f64,
    /// Querbeschleunigung in beide Richtungen.
    pub ausweichen: f64,
}

impl Default for Schwellen {
    fn default() -> Self {
        // Bremsen 0,35 g: echte Bremsungen lagen im Desktop-Test bei 0,31–0,40 g; darunter meldeten sich zu viele
        // gewöhnliche Bremsungen. GPS-Fehler filtert der Kern
        Self { g_spitze: 0.4, bremsen: 0.35, ausweichen: 0.35 }
    }
}

impl Schwellen {
    /// Wird ein Ereignis dieser Art und Stärke gezeigt?
    pub fn zeigen(&self, art: &dc_analyse::ereignisse::Art, g: f64) -> bool {
        use dc_analyse::ereignisse::Art;
        g >= match art {
            Art::GSpitze => self.g_spitze,
            Art::StarkesBremsen => self.bremsen,
            Art::Ausweichen => self.ausweichen,
        }
    }
}

/// Feld in der Begleitdatei: Dauer des Videos, zu dem sie gehört (s) – nötig, wenn das Video fehlt.
pub const FELD_DAUER: &str = "video_dauer_s";

/// Feld in der OCR-Begleitdatei: Uhrzeit der Einblendung am Anfang des Videos (`2026-03-14T09:26:50`, Kamerazeit).
pub const FELD_EINBLENDUNG_START: &str = "einblendung_start";

/// Nur die Telemetrie eines Videos lesen und als Begleitdatei liefern (mit Videodauer) – für Aufnahmen, deren
/// Video nicht in die Bibliothek kommt (Lastenheft L-2.3). `None` ohne Telemetrie.
pub fn telemetrie_lesen(pfad: &Path) -> Option<dc_begleit::Begleitdatei> {
    let r = Datei::oeffnen(pfad).ok()?;
    let film = dc_mp4::lesen(&r).ok()?;
    let mut a = DateiAnalyse::default();
    if let Some(v) = film.spuren.iter().find(|s| s.art == SpurArt::Video) {
        let d = v.dauer_s();
        a.bilder_je_s = (d > 0.0).then(|| v.proben.len() as f64 / d);
    }
    a.dauer_s = Some(film.dauer_s());
    let mut b = telemetrie_aus(pfad, &r, &film, &mut a, &mut Vec::new())?;
    b.source = pfad.file_name().map(|n| n.to_string_lossy().into_owned());
    b.weitere.insert(FELD_DAUER.into(), serde_json::json!(film.dauer_s()));
    Some(b)
}

/// Auswertung aus einer Begleitdatei ohne Video („nur GPS“).
pub fn analysieren_begleitdatei(pfad: &Path) -> DateiAnalyse {
    let mut a = DateiAnalyse::default();
    let b = match std::fs::read_to_string(pfad)
        .map_err(|e| e.to_string())
        .and_then(|t| dc_begleit::Begleitdatei::lesen(&t).map_err(|e| e.to_string()))
    {
        Ok(b) => b,
        Err(e) => {
            a.fehler = Some(e);
            return a;
        }
    };
    a.telemetrie_quelle = b.quelle.clone();
    a.einblendung_start_s =
        b.weitere.get(FELD_EINBLENDUNG_START).and_then(|v| v.as_str()).and_then(dc_spur::spur::zeit_s);
    aus_begleitung(&mut a, &b);
    let letzter = a.hud.last().map(|h| h.t_s);
    a.dauer_s = b.weitere.get(FELD_DAUER).and_then(|v| v.as_f64()).or(letzter);
    a.ereignisse.sort_by(|x, y| x.t_s.total_cmp(&y.t_s));
    a
}

/// Deutscher Quelltext des Autopilot-Zustands; die Oberfläche übersetzt ihn über den Katalog.
fn autopilot_text(a: &dc_format::tesla::Autopilot) -> &'static str {
    use dc_format::tesla::Autopilot as A;
    match a {
        A::Aus => "Aus",
        A::SelbstFahrend => "FSD (beaufsichtigt)",
        A::Autosteer => "Autosteer",
        A::Tacc => "Abstandstempomat",
        A::Unbekannt(_) => "Unbekannt",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_analyse::ereignisse::Art;

    #[test]
    fn schwellen_entscheiden_was_gezeigt_wird() {
        let s = Schwellen::default();
        assert!(s.zeigen(&Art::GSpitze, 0.4) && !s.zeigen(&Art::GSpitze, 0.39));
        assert!(!s.zeigen(&Art::StarkesBremsen, 0.34) && s.zeigen(&Art::StarkesBremsen, 0.35));
        let empfindlich = Schwellen { ausweichen: 0.25, ..s };
        assert!(empfindlich.zeigen(&Art::Ausweichen, 0.3) && !s.zeigen(&Art::Ausweichen, 0.3));
        // erfasst wird mindestens so empfindlich wie gezeigt
        assert!(ERFASSEN_AB_G.0 <= s.g_spitze && ERFASSEN_AB_G.1 <= s.bremsen && ERFASSEN_AB_G.2 <= s.ausweichen);
        // ältere Einstellungsdateien ohne Feld bekommen die Standardwerte
        let alt: Schwellen = serde_json::from_str(r#"{"g_spitze":0.5}"#).unwrap();
        assert_eq!(alt, Schwellen { g_spitze: 0.5, ..s });
    }

    #[test]
    fn g_sensor_der_kamera_ins_hud() {
        let mut hud: Vec<HudPunkt> = (0..5).map(|i| HudPunkt { t_s: f64::from(i), ..Default::default() }).collect();
        // Rohwerte in g, schräg eingebaut; bei 2 s ein Stoß von 0,5 g nach vorn
        let roh: Vec<(f64, [f64; 3])> =
            (0..5).map(|i| (f64::from(i), [0.1 + if i == 2 { 0.5 } else { 0.0 }, 0.0, 0.99])).collect();
        g_ins_hud(&mut hud, &in_ms2(&roh).unwrap());
        let g: Vec<f64> = hud.iter().map(|h| h.g.unwrap()).collect();
        assert!((g[2] - 0.5).abs() < 1e-9 && g[0] < 1e-9, "{g:?}");
        // dieselben Werte in m/s²: gleiches Ergebnis
        let ms2: Vec<(f64, [f64; 3])> = roh.iter().map(|(t, a)| (*t, a.map(|w| w * 9.806_65))).collect();
        let mut hud3: Vec<HudPunkt> = (0..5).map(|i| HudPunkt { t_s: f64::from(i), ..Default::default() }).collect();
        g_ins_hud(&mut hud3, &in_ms2(&ms2).unwrap());
        assert!((hud3[2].g.unwrap() - 0.5).abs() < 1e-9);
        // unbekannte Einheit: nichts
        let roh: Vec<(f64, [f64; 3])> = (0..5).map(|i| (f64::from(i), [0.0, 0.0, 250.0])).collect();
        assert!(in_ms2(&roh).is_none());
    }

    #[test]
    fn g_spitze_aus_dem_g_sensor_der_kamera() {
        // Novatek-Rohwerte in g, 10 Punkte je s über 20 s; bei 12 s ein Stoß von 0,5 g quer (Schlagloch, Ausweichen)
        let roh: Vec<(f64, [f64; 3])> = (0..200)
            .map(|i| {
                let t = f64::from(i) / 10.0;
                (t, [0.02, if (12.0..12.3).contains(&t) { 0.5 } else { 0.0 }, 1.0])
            })
            .collect();
        let ms2 = in_ms2(&roh).unwrap();
        let e = ereignisse::g_spitzen(&ms2, ERFASSEN_AB_G.0);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!((e[0].t_s - 12.1).abs() < 0.3 && (e[0].staerke_g - 0.5).abs() < 0.01, "{e:?}");
        assert!(Schwellen::default().zeigen(&e[0].art, e[0].staerke_g));
    }
}
