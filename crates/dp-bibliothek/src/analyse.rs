//! Auswertung einer einzelnen Datei – das, was einmal gerechnet und dann zwischengespeichert wird.

use dc_analyse::ereignisse::{self, Ereignis};
use dc_format::{novatek, tesla};
use dc_io::Datei;
use dc_mp4::SpurArt;
use dc_spur::Spur;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Steigt, wenn sich die Auswertung verbessert – ältere Einträge im Zwischenspeicher werden dann neu gerechnet.
pub const AUSWERTER_VERSION: u32 = 3;

/// Werte für die Einblendung über dem Video (HUD), höchstens 5 je Sekunde.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
}

/// Datei auswerten. `telemetrie = false` liest nur die Medieninfo (Nebenperspektiven einer Aufnahme).
pub fn analysieren(pfad: &Path, telemetrie: bool) -> DateiAnalyse {
    let mut a = DateiAnalyse::default();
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
    if let Some(b) = telemetrie_aus(&r, &film, &mut a) {
        aus_begleitung(&mut a, &b);
    }
    a.ereignisse.sort_by(|x, y| x.t_s.total_cmp(&y.t_s));
    a
}

/// Telemetrie aus dem Video als Begleitdatei (Tesla-SEI oder Novatek); füllt bei Tesla das HUD und G-Spitzen.
fn telemetrie_aus(r: &Datei, film: &dc_mp4::Film, a: &mut DateiAnalyse) -> Option<dc_begleit::Begleitdatei> {
    // Tesla: nur so viele Bilder lesen, wie für 5 Punkte je Sekunde nötig
    let schritt = a.bilder_je_s.map_or(1, |f| (f / 5.0).round().max(1.0) as usize);
    let bilder = tesla::telemetrie(r, film, tesla::Optionen { schritt, ..Default::default() }).unwrap_or_default();
    if !bilder.is_empty() {
        a.telemetrie_quelle = Some("tesla-sei".into());
        a.hud = bilder
            .iter()
            .map(|b| HudPunkt {
                t_s: b.zeit_s,
                kmh: Some(b.daten.tempo_kmh()),
                gang: Some(b.daten.gang.zeichen().into()),
                lenkwinkel: Some(f64::from(b.daten.lenkwinkel)),
                blinker_links: b.daten.blinker_links,
                blinker_rechts: b.daten.blinker_rechts,
                bremse: b.daten.bremse,
                autopilot: Some(autopilot_text(&b.daten.autopilot).into()),
            })
            .collect();
        let g: Vec<(f64, [f64; 3])> = bilder.iter().map(|b| (b.zeit_s, b.daten.beschleunigung)).collect();
        a.ereignisse.extend(ereignisse::g_spitzen(&g, 0.4));
        return Some(tesla::begleitdatei(&bilder, None));
    }
    let p = novatek::lesen(r, film, novatek::Optionen::default()).unwrap_or_default();
    (!p.is_empty()).then(|| {
        a.telemetrie_quelle = Some("novatek".into());
        novatek::begleitdatei(&p, None)
    })
}

/// Begleitdatei → bereinigte Spur, HUD (falls noch leer) und Ereignisse aus dem Tempo.
fn aus_begleitung(a: &mut DateiAnalyse, b: &dc_begleit::Begleitdatei) {
    let Some(mut s) = dc_spur::aus_begleitdatei(b, 0, false) else { return };
    dc_spur::position::im_meer_verwerfen(&mut s);
    dc_spur::position::spruenge_verwerfen(&mut s, 2);
    if a.hud.is_empty() {
        a.hud = s
            .punkte
            .iter()
            .map(|p| HudPunkt {
                t_s: p.t_ms as f64 / 1000.0,
                kmh: p.kmh,
                gang: None,
                lenkwinkel: None,
                blinker_links: false,
                blinker_rechts: false,
                bremse: false,
                autopilot: None,
            })
            .collect();
    }
    let tempo: Vec<(f64, f64)> = a.hud.iter().filter_map(|h| Some((h.t_s, h.kmh?))).collect();
    a.ereignisse.extend(ereignisse::starkes_bremsen(&tempo, 0.45, 1.0));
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
    a.ereignisse.extend(ereignisse::ausweichen(&quer, AUSWEICHEN_G, 2.0));
    a.spur = Some(s);
}

/// Schwelle für Ausweichbewegungen (Querbeschleunigung in g, in beide Richtungen).
pub const AUSWEICHEN_G: f64 = 0.35;

/// Feld in der Begleitdatei: Dauer des Videos, zu dem sie gehört (s) – nötig, wenn das Video fehlt.
pub const FELD_DAUER: &str = "video_dauer_s";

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
    let mut b = telemetrie_aus(&r, &film, &mut a)?;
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
