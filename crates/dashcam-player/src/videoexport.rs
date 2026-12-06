//! Videoexport (Lastenheft L-16.3): Ausschnitt [In, Out] mit mehreren Perspektiven in einem Bild, darüber Tempo,
//! Uhrzeit und Strecke, auf Wunsch mit verpixelten Markierungen (Kennzeichen …). Anders als der Zuschnitt wird jedes
//! Bild neu kodiert. Die Vorschau im Dialog zeichnet mit demselben Code wie der Export.

use crate::ansicht::Ausrichtung;
use crate::markierungen::{Markierung, SICHTBAR_S};
use crate::texte;
use dc_heuristik::Rolle;
use dp_bibliothek::{Bibliothek, Fahrt, GpsPunkt, HudPunkt, Quelle};
use dp_export::{Farbe, Lage, Leinwand, Rechteck};
use dp_l10n::Uebersetzer;
use egui::{Color32, RichText};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Wie die Perspektiven im Bild liegen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Anordnung {
    /// Gleich groß nebeneinander.
    #[default]
    Raster,
    /// Die erste groß, die anderen klein oben darin.
    Hauptbild,
}

/// Was der Nutzer zuletzt gewählt hat (in den Einstellungen gemerkt).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wahl {
    pub anordnung: Anordnung,
    /// Höhe des Ausgabebilds in Bildpunkten.
    pub hoehe: u32,
    /// 0–100.
    pub qualitaet: u8,
    pub tempo: bool,
    pub uhrzeit: bool,
    pub strecke: bool,
    /// Markierungen (L-15.2) im Ausschnitt verpixeln.
    pub verpixeln: bool,
    /// Ton der Perspektive, die auch in der Wiedergabe zu hören ist.
    pub ton: bool,
    /// Offline-Karte unter der Strecke.
    pub karte: bool,
    /// Ordner der letzten Zieldatei.
    pub ordner: Option<PathBuf>,
}

impl Default for Wahl {
    fn default() -> Self {
        Self {
            anordnung: Anordnung::Raster,
            hoehe: 720,
            qualitaet: 60,
            tempo: true,
            uhrzeit: true,
            strecke: true,
            verpixeln: true,
            ton: true,
            karte: true,
            ordner: None,
        }
    }
}

const HOEHEN: [u32; 3] = [480, 720, 1080];
const GROESSTE_BREITE: f32 = 3840.0;

/// Eine Perspektive mit Video im Ausschnitt.
#[derive(Clone)]
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
struct Spur {
    rolle: Rolle,
    quellen: Vec<Quelle>,
    /// Beginn und Dauer der Teile in der Fahrt (s).
    teile: Vec<(f64, f64)>,
    breite: u32,
    hoehe: u32,
    bilder_je_s: f64,
    ausrichtung: Ausrichtung,
    /// Markierungen dieser Perspektive rund um den Ausschnitt.
    markierungen: Vec<Markierung>,
    /// Dateien mit Ton: Pfad, Beginn und Dauer in der Fahrt (s).
    ton: Vec<(PathBuf, f64, f64)>,
}

impl Spur {
    /// Seitenverhältnis des gezeigten (gedrehten) Bildes.
    fn aspekt(&self) -> f32 {
        let a = self.breite as f32 / self.hoehe.max(1) as f32;
        self.ausrichtung.aspekt(a)
    }

    fn lage(&self) -> Lage {
        Lage { spiegeln: self.ausrichtung.spiegeln, drehung: self.ausrichtung.drehung }
    }
}

/// Zu verpixelnde Bereiche (Anteile des gezeigten Bildes) zur Fahrtzeit `t`.
fn bereiche(markierungen: &[Markierung], start_s: f64, aspekt: f32, t: f64) -> Vec<Rechteck> {
    markierungen
        .iter()
        .filter(|m| (m.zeit_s - (start_s + t)).abs() <= SICHTBAR_S)
        .map(|m| {
            // Halbmesser ist ein Anteil der Breite; in der Höhe entsprechend mehr
            let ry = m.r * aspekt;
            Rechteck::neu(m.x - m.r, m.y - ry, 2.0 * m.r, 2.0 * ry)
        })
        .collect()
}

/// Größe des Ausgabebilds: Höhe wie gewählt, Breite aus Anordnung und Seitenverhältnis (gerade, höchstens 4K).
fn groesse(anordnung: Anordnung, n: usize, aspekt: f32, hoehe: u32) -> (u32, u32) {
    let h = hoehe as f32;
    let b = match anordnung {
        Anordnung::Raster if n > 1 => {
            let spalten = (n as f64).sqrt().ceil() as usize;
            let zeilen = n.div_ceil(spalten);
            h * aspekt * spalten as f32 / zeilen as f32
        }
        _ => h * aspekt,
    };
    let b = b.min(GROESSTE_BREITE);
    let h = if b >= GROESSTE_BREITE { (h * GROESSTE_BREITE / b.max(1.0)).min(h) } else { h };
    let gerade = |v: f32| ((v.round() as u32).max(2) + 1) & !1;
    (gerade(b), gerade(h))
}

/// Plätze der Perspektiven auf der Leinwand.
fn plaetze(anordnung: Anordnung, n: usize, breite: u32, hoehe: u32) -> Vec<Rechteck> {
    match anordnung {
        Anordnung::Raster => dp_export::raster(n, breite, hoehe, 0.0),
        Anordnung::Hauptbild => {
            let (b, h) = (breite as f32, hoehe as f32);
            let rand = h * 0.025;
            let (kb, kh) = (b * 0.26, h * 0.26);
            let mut v = vec![Rechteck::neu(0.0, 0.0, b, h)];
            for i in 1..n {
                let (spalte, zeile) = ((i - 1) % 3, (i - 1) / 3);
                let x = b - rand - (spalte as f32 + 1.0) * (kb + rand);
                v.push(Rechteck::neu(x.max(0.0), rand + zeile as f32 * (kh + rand), kb, kh));
            }
            v
        }
    }
}

/// Freies Feld des Rasters (z. B. das vierte bei drei Perspektiven): Dort liegen die Einblendungen, statt ein Bild
/// zu verdecken.
fn freies_feld(anordnung: Anordnung, n: usize, breite: u32, hoehe: u32) -> Option<Rechteck> {
    if anordnung != Anordnung::Raster || n < 2 {
        return None;
    }
    let spalten = (n as f64).sqrt().ceil() as usize;
    let zeilen = n.div_ceil(spalten);
    if spalten * zeilen <= n {
        return None;
    }
    let (zb, zh) = (breite as f32 / spalten as f32, hoehe as f32 / zeilen as f32);
    Some(Rechteck::neu(zb * (spalten - 1) as f32, zh * (zeilen - 1) as f32, zb, zh))
}

fn rgba(c: Color32) -> Farbe {
    [c.r(), c.g(), c.b(), 255]
}

/// Einblendungen: Tempo und Uhrzeit unten links, Strecke unten rechts. Läuft im Export-Thread.
#[derive(Clone)]
pub struct Einblendung {
    start_s: f64,
    /// GPS rund um den Ausschnitt: Punkt und Lage in Weltkoordinaten (Zoomstufe 0).
    gps: Vec<GpsPunkt>,
    welt: Vec<(f64, f64)>,
    /// Ausdehnung der Strecke in Weltkoordinaten: links, oben, Kantenlänge.
    rahmen: (f64, f64, f64),
    hud: Vec<HudPunkt>,
    meilen: bool,
    tempo: bool,
    uhrzeit: bool,
    strecke: bool,
    /// Kartenbild genau für `rahmen` (aus der Offline-Karte), und ob es gezeigt wird.
    karte: Option<dp_wiedergabe::Bild>,
    karte_an: bool,
}

/// Seitenlänge des Kartenbilds unter der Strecke (Bildpunkte).
const KARTE_PX: u32 = 512;

/// Kartenbild für den Rahmen der Strecke (Weltkoordinaten der Zoomstufe 0) aus der Offline-Karte zeichnen.
fn kartenbild(pfad: &Path, (rx, ry, kante): (f64, f64, f64)) -> Option<dp_wiedergabe::Bild> {
    use dp_vektorkarte::pmtiles::{Archiv, Datei};
    let archiv = Archiv::oeffnen(Datei::oeffnen(pfad).ok()?).ok()?;
    let z = (f64::from(KARTE_PX) / kante).log2().floor().clamp(0.0, 18.0);
    let f = 2f64.powf(z);
    let stil = dp_vektorkarte::zeichnen::Stil::DUNKEL;
    let rgba = dp_vektorkarte::zeichner::ausschnitt(&archiv, z as u8, (rx * f, ry * f, kante * f), KARTE_PX, &stil);
    Some(dp_wiedergabe::Bild { zeit_s: 0.0, breite: KARTE_PX, hoehe: KARTE_PX, rgba: std::sync::Arc::new(rgba) })
}

impl Einblendung {
    fn neu(fahrt: &Fahrt, von_s: f64, bis_s: f64, wahl: &Wahl, meilen: bool, karte: Option<&Path>) -> Self {
        let gps: Vec<GpsPunkt> =
            fahrt.gps.iter().filter(|p| p.t_s >= von_s - 60.0 && p.t_s <= bis_s + 60.0).copied().collect();
        let welt: Vec<(f64, f64)> = gps.iter().map(|p| dp_kacheln::welt(p.lat, p.lon, 0.0)).collect();
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in &welt {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        // mindestens etwa 200 m Kantenlänge, damit Stillstand kein Punkt-Gewimmel wird
        let kante = (x1 - x0).max(y1 - y0).max(1.2e-3);
        let rahmen = ((x0 + x1) / 2.0 - kante / 2.0, (y0 + y1) / 2.0 - kante / 2.0, kante);
        let karte = karte.filter(|_| welt.len() >= 2).and_then(|p| kartenbild(p, rahmen));
        Self {
            start_s: fahrt.start_s,
            gps,
            welt,
            rahmen,
            hud: fahrt.hud.clone(),
            meilen,
            tempo: wahl.tempo,
            uhrzeit: wahl.uhrzeit,
            strecke: wahl.strecke,
            karte,
            karte_an: wahl.karte,
        }
    }

    /// Tempo zur Fahrtzeit `t`: aus den Fahrzeugdaten, sonst aus dem GPS.
    fn kmh(&self, t: f64) -> Option<f64> {
        let i = self.hud.partition_point(|h| h.t_s <= t);
        if let Some(v) = i.checked_sub(1).map(|j| &self.hud[j]).filter(|h| t - h.t_s < 1.5).and_then(|h| h.kmh) {
            return Some(v);
        }
        let i = self.gps.partition_point(|p| p.t_s <= t);
        i.checked_sub(1).map(|j| &self.gps[j]).filter(|p| t - p.t_s < 2.0).and_then(|p| p.kmh)
    }

    /// `feld`: freies Feld des Rasters ([`freies_feld`]) – sonst über das ganze Bild (unten links und rechts).
    pub fn zeichnen(&self, l: &mut Leinwand, t: f64, feld: Option<Rechteck>) {
        let (h_bild, s) = (l.hoehe() as f32, l.hoehe() as f32 / 720.0);
        let f = feld.unwrap_or(Rechteck::neu(0.0, 0.0, l.breite() as f32, h_bild));
        let (fx, fy, w, h) = (f.x, f.y, f.x + f.breite, f.y + f.hoehe);
        let rand = 18.0 * s;
        let seite = 210.0 * s;
        let weiss = [255, 255, 255, 255];

        // unten links: Tempo und Uhrzeit
        let tempo =
            self.tempo.then(|| self.kmh(t)).flatten().map(|v| {
                if self.meilen { (format!("{:.0}", v * 0.621_371), "mph") } else { (format!("{v:.0}"), "km/h") }
            });
        let zeit = self.uhrzeit.then(|| texte::uhrzeit(self.start_s + t));
        if tempo.is_some() || zeit.is_some() {
            let (gross, klein, mittel) = (42.0 * s, 18.0 * s, 24.0 * s);
            let innen = 16.0 * s;
            let kh = 64.0 * s;
            let mut breite = 2.0 * innen;
            if let Some((zahl, einheit)) = &tempo {
                breite += Leinwand::text_breite(zahl, gross) + 6.0 * s + Leinwand::text_breite(einheit, klein);
            }
            if let Some(z) = &zeit {
                breite += Leinwand::text_breite(z, mittel) + if tempo.is_some() { 22.0 * s } else { 0.0 };
            }
            let (x0, mut y0) = (fx + rand, h - rand - kh);
            // passt es im freien Feld nicht neben die Strecke: darüber
            if self.strecke && self.welt.len() >= 2 && x0 + breite > w - rand - seite - rand {
                y0 = (h - rand - seite - rand - kh).max(fy + rand);
            }
            l.rechteck_rund(Rechteck::neu(x0, y0, breite, kh), 12.0 * s, [0, 0, 0, 170]);
            let mitte = y0 + kh / 2.0;
            let mut x = x0 + innen;
            if let Some((zahl, einheit)) = &tempo {
                x += l.text(x, mitte - gross * 0.62, zahl, gross, weiss) + 6.0 * s;
                x += l.text(x, mitte - klein * 0.2, einheit, klein, [205, 205, 205, 255]) + 22.0 * s;
            }
            if let Some(z) = &zeit {
                l.text(x, mitte - mittel * 0.6, z, mittel, weiss);
            }
        }

        // unten rechts: Strecke mit Tempo-Farben und Position
        if self.strecke && self.welt.len() >= 2 {
            let (bx, by) = (w - rand - seite, h - rand - seite);
            l.rechteck_rund(Rechteck::neu(bx, by, seite, seite), 12.0 * s, [0, 0, 0, 150]);
            let innen = 16.0 * s;
            if let Some(k) = self.karte.as_ref().filter(|_| self.karte_an) {
                let r = Rechteck::neu(bx + innen, by + innen, seite - 2.0 * innen, seite - 2.0 * innen);
                l.bild(k, r, Lage::default());
            }
            let (rx, ry, kante) = self.rahmen;
            let f = f64::from(seite - 2.0 * innen) / kante;
            let punkt = |(x, y): (f64, f64)| (bx + innen + ((x - rx) * f) as f32, by + innen + ((y - ry) * f) as f32);
            for (i, paar) in self.welt.windows(2).enumerate() {
                let kmh = match (self.gps[i].kmh, self.gps[i + 1].kmh) {
                    (Some(a), Some(b)) => Some((a + b) / 2.0),
                    (a, b) => a.or(b),
                };
                l.linie(&[punkt(paar[0]), punkt(paar[1])], 4.0 * s, rgba(crate::karte::farbe_dunkel(kmh)));
            }
            if let Some((lat, lon)) = crate::karte::position(&self.gps, t) {
                let (x, y) = punkt(dp_kacheln::welt(lat, lon, 0.0));
                l.kreis(x, y, 8.0 * s, weiss);
                l.kreis(x, y, 5.5 * s, rgba(crate::karte::BLAU));
            }
        }
    }
}

/// Perspektiven mit Video im Ausschnitt [`von_s`, `bis_s`] (Fahrtzeit).
fn spuren(
    bib: &Bibliothek,
    fahrt: &Fahrt,
    von_s: f64,
    bis_s: f64,
    ausrichtung: &BTreeMap<String, Ausrichtung>,
    markierungen: &[Markierung],
) -> Vec<Spur> {
    fahrt
        .spuren
        .iter()
        .filter_map(|s| {
            let mit_video: Vec<&dp_bibliothek::Teil> = s.teile.iter().filter(|t| !t.nur_telemetrie).collect();
            let im_ausschnitt = mit_video.iter().any(|t| t.start_s < bis_s && t.start_s + t.dauer_s > von_s);
            let erster = mit_video.first().filter(|_| im_ausschnitt)?;
            let a = &bib.clips[erster.clip].analyse;
            let (von_k, bis_k) = (fahrt.start_s + von_s - SICHTBAR_S, fahrt.start_s + bis_s + SICHTBAR_S);
            Some(Spur {
                rolle: s.rolle,
                quellen: mit_video.iter().map(|t| bib.clips[t.clip].quelle.clone()).collect(),
                teile: mit_video.iter().map(|t| (t.start_s, t.dauer_s)).collect(),
                breite: u32::from(a.breite).max(2),
                hoehe: u32::from(a.hoehe).max(2),
                bilder_je_s: a.bilder_je_s.unwrap_or(30.0),
                ausrichtung: ausrichtung.get(s.rolle.name()).copied().unwrap_or_default(),
                markierungen: markierungen
                    .iter()
                    .filter(|m| m.rolle == s.rolle.name() && (von_k..=bis_k).contains(&m.zeit_s))
                    .cloned()
                    .collect(),
                ton: mit_video
                    .iter()
                    .filter(|t| t.start_s < bis_s && t.start_s + t.dauer_s > von_s)
                    .filter_map(|t| match &bib.clips[t.clip].quelle {
                        Quelle::Datei(p) => Some((p.clone(), t.start_s, t.dauer_s)),
                        _ => None,
                    })
                    .collect(),
            })
        })
        .collect()
}

/// Eine Perspektive als Quelle des Exports an `platz`. Ohne `mit_versatz` läuft sie auf ihrer eigenen Zeit (eine
/// einzelne Perspektive braucht keinen Abgleich); die Markierungen rücken dann entsprechend mit.
#[cfg(feature = "ffmpeg")]
fn quellen_auftrag(
    s: Spur,
    platz: Rechteck,
    start_s: f64,
    verpixeln: bool,
    mit_versatz: bool,
) -> dp_export::QuellenAuftrag {
    // nicht größer dekodieren als nötig
    let max = platz.breite.max(platz.hoehe).ceil().max(320.0) as u32;
    let (lage, aspekt) = (s.lage(), s.aspekt());
    let versatz = f64::from(s.ausrichtung.versatz_ms) / 1000.0;
    // Bild zur Uhrzeit t ist das der Quelle bei t − Versatz; die Markierungen gelten zur Uhrzeit
    let (versatz_s, start_s) = if mit_versatz { (versatz, start_s) } else { (0.0, start_s + versatz) };
    let markierungen = s.markierungen.clone();
    let verpixeln: Option<(dp_export::Bereiche, f32)> = (verpixeln && !markierungen.is_empty()).then(|| {
        let f: dp_export::Bereiche = Box::new(move |t| bereiche(&markierungen, start_s, aspekt, t));
        (f, 1.0 / 40.0)
    });
    let Spur { quellen, teile, breite, hoehe, bilder_je_s, .. } = s;
    dp_export::QuellenAuftrag {
        fabrik: Box::new(move || {
            let k = dp_wiedergabe::Kette::neu(
                &teile,
                (breite, hoehe, bilder_je_s),
                Box::new(move |i| crate::wiedergabe::oeffnen(&quellen[i], false, Some(max))),
            );
            Ok(Box::new(k) as Box<dyn dp_wiedergabe::Dekoder>)
        }),
        platz,
        lage,
        versatz_s,
        verpixeln,
    }
}

/// Anzahl der Markierungen der Perspektive `rolle` im Ausschnitt [`von_s`, `bis_s`] (Fahrtzeit).
pub fn markierungen_im_ausschnitt(
    fahrt: &Fahrt,
    rolle: Rolle,
    von_s: f64,
    bis_s: f64,
    markierungen: &[Markierung],
) -> usize {
    let (von_k, bis_k) = (fahrt.start_s + von_s - SICHTBAR_S, fahrt.start_s + bis_s + SICHTBAR_S);
    markierungen.iter().filter(|m| m.rolle == rolle.name() && (von_k..=bis_k).contains(&m.zeit_s)).count()
}

/// Anonymisierte Fassung einer Perspektive (L-14.9): Ausschnitt [`von_s`, `bis_s`] in Originalgröße und mit Ton,
/// Markierungen verpixelt, ohne Einblendungen. `None`, wenn die Perspektive dort kein Video hat.
#[cfg(feature = "ffmpeg")]
pub fn anonym_auftrag(
    bib: &Bibliothek,
    fahrt: &Fahrt,
    rolle: Rolle,
    (von_s, bis_s): (f64, f64),
    ausrichtung: &BTreeMap<String, Ausrichtung>,
    markierungen: &[Markierung],
    ziel: PathBuf,
) -> Option<dp_export::Auftrag> {
    let s = spuren(bib, fahrt, von_s, bis_s, ausrichtung, markierungen).into_iter().find(|s| s.rolle == rolle)?;
    // Bildhöhe des gezeigten (gedrehten) Bildes
    let gedreht = s.ausrichtung.drehung % 2 == 1;
    let hoehe = if gedreht { s.breite } else { s.hoehe };
    let (b, h) = groesse(Anordnung::Hauptbild, 1, s.aspekt(), hoehe);
    let bilder_je_s = s.bilder_je_s.clamp(5.0, 60.0);
    // Ton nur, wenn das Original welchen hat (sonst keine stille Spur anhängen)
    let ton: Vec<(PathBuf, f64, f64)> = s
        .ton
        .iter()
        .filter(|(p, _, _)| {
            dp_wiedergabe::tondatei::TonDatei::oeffnen(p, dp_export::TON_RATE, dp_export::TON_KANAELE)
                .is_ok_and(|d| d.is_some())
        })
        .cloned()
        .collect();
    let platz = Rechteck::neu(0.0, 0.0, b as f32, h as f32);
    Some(dp_export::Auftrag {
        ziel,
        breite: b,
        hoehe: h,
        bilder_je_s,
        von_s,
        bis_s,
        qualitaet: 75,
        quellen: vec![quellen_auftrag(s, platz, fahrt.start_s, true, false)],
        einblendung: None,
        ton,
    })
}

/// Was der Dialog aus Bibliothek und Einstellungen übernimmt.
pub struct Vorgaben<'a> {
    pub wahl: Wahl,
    pub ausrichtung: &'a BTreeMap<String, Ausrichtung>,
    pub markierungen: &'a [Markierung],
    pub perspektiven: BTreeMap<String, String>,
    pub meilen: bool,
    /// Offline-Karte (PMTiles) für den Hintergrund der Strecke.
    pub karte: Option<PathBuf>,
    /// Perspektive, deren Ton in der Wiedergabe gewählt ist.
    pub ton_rolle: Option<Rolle>,
}

pub struct Dialog {
    pub offen: bool,
    von_s: f64,
    bis_s: f64,
    start_s: f64,
    spuren: Vec<Spur>,
    auswahl: Vec<bool>,
    wahl: Wahl,
    ziel: Option<PathBuf>,
    einblendung: Einblendung,
    perspektiven: BTreeMap<String, String>,
    /// Index in `spuren` der Perspektive, deren Ton exportiert wird.
    ton_spur: Option<usize>,
    vorschau: Option<egui::TextureHandle>,
    /// Wofür die Vorschau zuletzt gezeichnet wurde (Zeit, Wahl, Auswahl).
    vorschau_fuer: Option<(i64, Wahl, Vec<bool>)>,
    #[cfg(feature = "ffmpeg")]
    lauf: Option<dp_export::Lauf>,
    fortschritt: f32,
    /// Ergebnis des letzten Laufs: Text und ob es ein Fehler war.
    ergebnis: Option<(String, bool)>,
}

impl Dialog {
    pub fn neu(bib: &Bibliothek, fahrt: &Fahrt, von_s: f64, bis_s: f64, vorgaben: Vorgaben) -> Self {
        let Vorgaben { wahl, ausrichtung, markierungen, perspektiven, meilen, karte, ton_rolle } = vorgaben;
        let spuren = spuren(bib, fahrt, von_s, bis_s, ausrichtung, markierungen);
        let mit_ton = |r: Rolle| spuren.iter().position(|s| s.rolle == r && !s.ton.is_empty());
        let ton_spur = ton_rolle
            .and_then(mit_ton)
            .or_else(|| mit_ton(Rolle::Front))
            .or_else(|| spuren.iter().position(|s| !s.ton.is_empty()));
        let einblendung = Einblendung::neu(fahrt, von_s, bis_s, &wahl, meilen, karte.as_deref());
        Self {
            offen: true,
            von_s,
            bis_s,
            start_s: fahrt.start_s,
            auswahl: vec![true; spuren.len()],
            spuren,
            wahl,
            ziel: None,
            einblendung,
            perspektiven,
            ton_spur,
            vorschau: None,
            vorschau_fuer: None,
            #[cfg(feature = "ffmpeg")]
            lauf: None,
            fortschritt: 0.0,
            ergebnis: None,
        }
    }

    /// Die Wahl zum Merken in den Einstellungen.
    pub fn wahl(&self) -> &Wahl {
        &self.wahl
    }

    pub fn laeuft(&self) -> bool {
        #[cfg(feature = "ffmpeg")]
        return self.lauf.is_some();
        #[cfg(not(feature = "ffmpeg"))]
        false
    }

    fn gewaehlt(&self) -> Vec<&Spur> {
        self.spuren.iter().zip(&self.auswahl).filter(|(_, a)| **a).map(|(s, _)| s).collect()
    }

    /// Ausgabegröße bei Bildhöhe `hoehe`.
    fn groesse_bei(&self, hoehe: u32) -> (u32, u32) {
        let g = self.gewaehlt();
        let aspekt = g.first().map_or(16.0 / 9.0, |s| s.aspekt());
        groesse(self.wahl.anordnung, g.len(), aspekt, hoehe)
    }

    fn vorschlag(&self) -> String {
        let (j, mo, t, h, mi, s) = dp_bibliothek::zeit::zerlegen(self.start_s + self.von_s);
        format!("{j:04}-{mo:02}-{t:02}_{h:02}{mi:02}{s:02}_export.mp4")
    }

    /// Vorschau aus den zuletzt gezeigten Bildern der Wiedergabe neu zeichnen, wenn sich etwas geändert hat.
    fn vorschau_zeichnen(&mut self, ctx: &egui::Context, bilder: &[(Rolle, &dp_wiedergabe::Bild)], t: f64) {
        let schluessel = ((t * 10.0).round() as i64, self.wahl.clone(), self.auswahl.clone());
        if self.vorschau.is_some() && self.vorschau_fuer.as_ref() == Some(&schluessel) {
            return;
        }
        self.vorschau_fuer = Some(schluessel);
        let (b, h) = self.groesse_bei(270);
        let mut l = Leinwand::neu(b, h);
        let g = self.gewaehlt();
        for (s, platz) in g.iter().zip(plaetze(self.wahl.anordnung, g.len(), l.breite(), l.hoehe())) {
            let Some((_, bild)) = bilder.iter().find(|(r, _)| *r == s.rolle) else { continue };
            let Some(flaeche) = l.bild(bild, platz, s.lage()) else { continue };
            if self.wahl.verpixeln {
                for a in bereiche(&s.markierungen, self.start_s, s.aspekt(), t) {
                    let r = Rechteck::neu(
                        flaeche.x + a.x * flaeche.breite,
                        flaeche.y + a.y * flaeche.hoehe,
                        a.breite * flaeche.breite,
                        a.hoehe * flaeche.hoehe,
                    );
                    l.verpixeln(r, (flaeche.breite / 40.0).max(3.0) as u32);
                }
            }
        }
        let feld = freies_feld(self.wahl.anordnung, g.len(), l.breite(), l.hoehe());
        self.einblendung.zeichnen(&mut l, t, feld);
        let bild = egui::ColorImage::from_rgba_premultiplied([l.breite() as usize, l.hoehe() as usize], l.rgba());
        match &mut self.vorschau {
            Some(tex) => tex.set(bild, egui::TextureOptions::LINEAR),
            None => self.vorschau = Some(ctx.load_texture("videoexport_vorschau", bild, egui::TextureOptions::LINEAR)),
        }
    }

    #[cfg(feature = "ffmpeg")]
    fn pruefen(&mut self, tr: &Uebersetzer) {
        let Some(l) = &self.lauf else { return };
        let (anteil, stand) = l.stand();
        self.fortschritt = anteil;
        let ergebnis = match stand {
            dp_export::Stand::Laeuft => return,
            dp_export::Stand::Fertig(e) => (
                tr.tf(
                    "Gespeichert: {datei} ({n} Bilder, {kodierer})",
                    &[
                        ("datei", e.ziel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                        ("n", e.bilder.to_string()),
                        ("kodierer", e.kodierer.to_owned()),
                    ],
                ),
                false,
            ),
            dp_export::Stand::Fehler(f) => (f, true),
            dp_export::Stand::Abgebrochen => (tr.t("Abgebrochen.").to_owned(), true),
        };
        self.ergebnis = Some(ergebnis);
        self.lauf = None;
    }

    #[cfg(feature = "ffmpeg")]
    fn starten(&mut self) {
        use dp_export::Auftrag;
        let Some(ziel) = self.ziel.clone() else { return };
        let (b, h) = self.groesse_bei(self.wahl.hoehe);
        let g: Vec<Spur> = self.gewaehlt().into_iter().cloned().collect();
        let bilder_je_s = g.first().map_or(30.0, |s| s.bilder_je_s).clamp(5.0, 60.0);
        let plaetze = plaetze(self.wahl.anordnung, g.len(), b, h);
        let feld = freies_feld(self.wahl.anordnung, g.len(), b, h);
        let (start_s, verpixeln) = (self.start_s, self.wahl.verpixeln);
        let quellen =
            g.into_iter().zip(plaetze).map(|(s, platz)| quellen_auftrag(s, platz, start_s, verpixeln, true)).collect();
        let einblendung = self.einblendung.clone();
        let ton = match self.ton_spur {
            Some(i) if self.wahl.ton => self.spuren[i].ton.clone(),
            _ => Vec::new(),
        };
        let auftrag = Auftrag {
            ziel,
            breite: b,
            hoehe: h,
            bilder_je_s,
            von_s: self.von_s,
            bis_s: self.bis_s,
            qualitaet: self.wahl.qualitaet,
            quellen,
            einblendung: Some(Box::new(move |l, t| einblendung.zeichnen(l, t, feld))),
            ton,
        };
        self.ergebnis = None;
        self.fortschritt = 0.0;
        self.lauf = Some(dp_export::Lauf::starten(auftrag));
    }

    /// Zeichnet das Fenster. `bilder`: zuletzt gezeigte Bilder je Perspektive, `t`: aktuelle Fahrtzeit (für die
    /// Vorschau); `quelle`: der eingelesene Ordner (dort nicht ohne Hinweis schreiben).
    pub fn zeigen(
        &mut self,
        ctx: &egui::Context,
        tr: &Uebersetzer,
        bilder: &[(Rolle, &dp_wiedergabe::Bild)],
        t: f64,
        quelle: Option<&Path>,
    ) {
        #[cfg(feature = "ffmpeg")]
        self.pruefen(tr);
        if self.laeuft() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // Vorschau innerhalb des Ausschnitts
        let t_vorschau = t.clamp(self.von_s, self.bis_s);
        self.einblendung.tempo = self.wahl.tempo;
        self.einblendung.uhrzeit = self.wahl.uhrzeit;
        self.einblendung.strecke = self.wahl.strecke;
        self.einblendung.karte_an = self.wahl.karte;
        self.vorschau_zeichnen(ctx, bilder, t_vorschau);
        let laeuft = self.laeuft();
        let mut offen = self.offen;
        egui::Window::new(tr.t("Video exportieren"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .default_width(500.0)
            .show(ctx, |ui| {
                ui.label(format!(
                    "{}: {} – {} ({})",
                    tr.t("Ausschnitt"),
                    texte::uhrzeit(self.start_s + self.von_s),
                    texte::uhrzeit(self.start_s + self.bis_s),
                    tr.dauer(self.bis_s - self.von_s)
                ));
                ui.label(
                    RichText::new(tr.t(
                        "Neu kodiert, Bild für Bild mit Einblendungen – dauert länger als der verlustfreie Zuschnitt.",
                    ))
                    .weak()
                    .small(),
                );
                ui.separator();
                if self.spuren.is_empty() {
                    ui.label(
                        RichText::new(tr.t("Im Ausschnitt liegt kein Videomaterial."))
                            .color(crate::farben::fb(ui, Color32::from_rgb(255, 107, 92))),
                    );
                    return;
                }
                if let Some(tex) = &self.vorschau {
                    let g = tex.resolution_vec2();
                    let f = (480.0 / g.x).min(220.0 / g.y);
                    ui.image((tex.id(), g * f));
                }
                ui.add_enabled_ui(!laeuft, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr.t("Perspektiven")).strong());
                        for (s, an) in self.spuren.iter().zip(self.auswahl.iter_mut()) {
                            ui.checkbox(an, texte::rolle(tr, s.rolle, &self.perspektiven));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr.t("Anordnung"));
                        ui.selectable_value(&mut self.wahl.anordnung, Anordnung::Raster, tr.t("nebeneinander"));
                        ui.selectable_value(&mut self.wahl.anordnung, Anordnung::Hauptbild, tr.t("Hauptbild"))
                            .on_hover_text(tr.t("Die erste Perspektive groß, die anderen klein darin."));
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr.t("Größe"));
                        for h in HOEHEN {
                            ui.selectable_value(&mut self.wahl.hoehe, h, format!("{h}p"));
                        }
                        let (b, h) = self.groesse_bei(self.wahl.hoehe);
                        ui.label(RichText::new(format!("{b} × {h}")).weak());
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr.t("Qualität"));
                        ui.add(egui::Slider::new(&mut self.wahl.qualitaet, 10..=100));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr.t("Einblenden")).strong());
                        ui.checkbox(&mut self.wahl.tempo, tr.t("Tempo"));
                        ui.checkbox(&mut self.wahl.uhrzeit, tr.t("Uhrzeit"));
                        ui.checkbox(&mut self.wahl.strecke, tr.t("Strecke"));
                        let karte = self.einblendung.karte.is_some();
                        ui.add_enabled(
                            karte && self.wahl.strecke,
                            egui::Checkbox::new(&mut self.wahl.karte, tr.t("Karte darunter")),
                        )
                        .on_disabled_hover_text(tr.t("Braucht die Offline-Karte (Einstellungen) und GPS."));
                    });
                    ui.horizontal(|ui| match self.ton_spur {
                        Some(i) => {
                            let r = texte::rolle(tr, self.spuren[i].rolle, &self.perspektiven);
                            ui.checkbox(&mut self.wahl.ton, tr.tf("Ton ({perspektive})", &[("perspektive", r)]))
                                .on_hover_text(tr.t("Wie in der Wiedergabe gewählt; Lücken bleiben still."));
                        }
                        None => {
                            ui.add_enabled(false, egui::Checkbox::new(&mut false, tr.t("Ton")))
                                .on_disabled_hover_text(tr.t("Im Ausschnitt gibt es keine Datei mit Ton."));
                        }
                    });
                    let n: usize = self.gewaehlt().iter().map(|s| s.markierungen.len()).sum();
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.wahl.verpixeln, tr.t("Markierungen verpixeln (z. B. Kennzeichen)"));
                        ui.label(
                            RichText::new(tr.tn("{n} Markierung im Ausschnitt", "{n} Markierungen im Ausschnitt", n))
                                .weak(),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr.t("Zieldatei")).strong());
                        ui.label(
                            self.ziel
                                .as_ref()
                                .map_or_else(|| tr.t("nicht gewählt").to_owned(), |p| p.display().to_string()),
                        );
                        if ui.button(tr.t("Wählen …")).clicked()
                            && let Some(p) = crate::dialog::speichern("MP4", "mp4", &self.vorschlag())
                        {
                            let p = if p.extension().is_none() { p.with_extension("mp4") } else { p };
                            self.wahl.ordner = p.parent().map(Path::to_path_buf);
                            self.ziel = Some(p);
                        }
                    });
                });
                if let (Some(z), Some(q)) = (&self.ziel, quelle)
                    && z.starts_with(q)
                {
                    ui.label(
                        RichText::new(
                            tr.t("Achtung: Das Ziel liegt im eingelesenen Ordner (evtl. der Speicherkarte)."),
                        )
                        .color(crate::farben::fb(ui, Color32::from_rgb(255, 138, 0))),
                    );
                }
                ui.add_space(6.0);
                let bereit = self.ziel.is_some() && self.auswahl.iter().any(|a| *a) && !laeuft;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            bereit && cfg!(feature = "ffmpeg"),
                            egui::Button::new(RichText::new(tr.t("Exportieren")).strong()),
                        )
                        .clicked()
                    {
                        #[cfg(feature = "ffmpeg")]
                        self.starten();
                    }
                    #[cfg(feature = "ffmpeg")]
                    if let Some(l) = &self.lauf
                        && ui.button(tr.t("Abbrechen")).clicked()
                    {
                        l.abbrechen();
                    }
                    if !cfg!(feature = "ffmpeg") {
                        ui.label(
                            RichText::new(tr.t("Videoexport braucht FFmpeg – in diesem Build nicht enthalten.")).weak(),
                        );
                    }
                });
                if laeuft {
                    ui.add(egui::ProgressBar::new(self.fortschritt).show_percentage());
                }
                if let Some((text, fehler)) = &self.ergebnis {
                    let farbe = if *fehler { Color32::from_rgb(255, 107, 92) } else { Color32::from_rgb(61, 220, 132) };
                    ui.label(RichText::new(text).color(crate::farben::fb(ui, farbe)));
                }
            });
        if self.laeuft() {
            offen = true;
        }
        self.offen = offen;
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn freies_feld_im_raster() {
        // drei Perspektiven: das vierte Feld (unten rechts) ist frei
        assert_eq!(freies_feld(Anordnung::Raster, 3, 1280, 720), Some(Rechteck::neu(640.0, 360.0, 640.0, 360.0)));
        assert_eq!(freies_feld(Anordnung::Raster, 4, 1280, 720), None);
        assert_eq!(freies_feld(Anordnung::Raster, 1, 1280, 720), None);
        assert_eq!(freies_feld(Anordnung::Hauptbild, 3, 1280, 720), None);
    }
    use super::*;

    #[test]
    fn groessen() {
        assert_eq!(groesse(Anordnung::Raster, 1, 16.0 / 9.0, 720), (1280, 720));
        assert_eq!(groesse(Anordnung::Raster, 2, 16.0 / 9.0, 720), (2560, 720));
        assert_eq!(groesse(Anordnung::Raster, 4, 16.0 / 9.0, 720), (1280, 720));
        assert_eq!(groesse(Anordnung::Hauptbild, 4, 16.0 / 9.0, 1080), (1920, 1080));
        // zu breit: auf 4K-Breite begrenzt, Höhe passend kleiner
        assert_eq!(groesse(Anordnung::Raster, 2, 16.0 / 9.0, 1080), (3840, 1080));
        assert_eq!(groesse(Anordnung::Raster, 3, 16.0 / 9.0, 1080), (1920, 1080));
    }

    #[test]
    fn hauptbild_plaetze() {
        let p = plaetze(Anordnung::Hauptbild, 3, 1000, 500);
        assert_eq!(p[0], Rechteck::neu(0.0, 0.0, 1000.0, 500.0));
        assert!(p[1].x > p[2].x && p[1].y == p[2].y && p[1].breite < 300.0);
    }

    /// Ende zu Ende: Demo-Fahrt (Testbilder), zwei Perspektiven als Hauptbild, mit Markierung – die Datei wird
    /// geschrieben und hat die erwartete Größe und Länge.
    #[cfg(feature = "ffmpeg")]
    #[test]
    fn demo_exportieren() {
        use dp_wiedergabe::Dekoder;
        let bib = dp_bibliothek::demo();
        let fahrt = &bib.fahrten[0];
        let m = Markierung {
            zeit_s: fahrt.start_s + 41.0,
            rolle: "Front".into(),
            x: 0.5,
            y: 0.7,
            r: 0.1,
            notiz: String::new(),
        };
        let wahl = Wahl { anordnung: Anordnung::Hauptbild, hoehe: 480, qualitaet: 30, ..Wahl::default() };
        let mut d = Dialog::neu(
            &bib,
            fahrt,
            40.0,
            42.0,
            Vorgaben {
                wahl,
                ausrichtung: &BTreeMap::new(),
                markierungen: std::slice::from_ref(&m),
                perspektiven: BTreeMap::new(),
                meilen: false,
                karte: None,
                ton_rolle: None,
            },
        );
        assert!(d.spuren.len() >= 2);
        assert_eq!(d.spuren[0].markierungen.len(), 1);
        d.auswahl.iter_mut().skip(2).for_each(|a| *a = false);
        let ordner = std::env::temp_dir().join(format!("dp-videoexport-{}", std::process::id()));
        std::fs::create_dir_all(&ordner).unwrap();
        let ziel = ordner.join("demo.mp4");
        d.ziel = Some(ziel.clone());
        d.starten();
        let lauf = d.lauf.take().unwrap();
        let beginn = std::time::Instant::now();
        let e = loop {
            match lauf.stand().1 {
                dp_export::Stand::Laeuft => {
                    assert!(beginn.elapsed().as_secs() < 120);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                dp_export::Stand::Fertig(e) => break e,
                s => panic!("{s:?}"),
            }
        };
        let fps = d.spuren[0].bilder_je_s.clamp(5.0, 60.0);
        assert_eq!(e.bilder, (2.0 * fps).round() as u64);
        let mut dek = dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen(&ziel, None).unwrap();
        let info = dek.info();
        assert_eq!(info.hoehe, 480);
        assert!(info.breite >= 640, "{info:?}");
        assert!(dek.naechstes().unwrap().is_some());
        let _ = std::fs::remove_dir_all(&ordner);
    }

    /// Verpixelte Fassung zum Einsenden: eine Perspektive, gedreht wie eingestellt, in voller Größe.
    #[cfg(feature = "ffmpeg")]
    #[test]
    fn anonym_gedreht() {
        use dp_wiedergabe::Dekoder;
        let bib = dp_bibliothek::demo();
        let fahrt = &bib.fahrten[0];
        let m = Markierung {
            zeit_s: fahrt.start_s + 40.5,
            rolle: "Front".into(),
            x: 0.5,
            y: 0.5,
            r: 0.2,
            notiz: String::new(),
        };
        assert_eq!(markierungen_im_ausschnitt(fahrt, Rolle::Front, 40.0, 41.0, std::slice::from_ref(&m)), 1);
        assert_eq!(markierungen_im_ausschnitt(fahrt, Rolle::Front, 10.0, 11.0, std::slice::from_ref(&m)), 0);
        let mut ausrichtung = BTreeMap::new();
        ausrichtung.insert("Front".to_owned(), Ausrichtung { drehung: 1, ..Ausrichtung::default() });
        let ordner = std::env::temp_dir().join(format!("dp-anonym-{}", std::process::id()));
        std::fs::create_dir_all(&ordner).unwrap();
        let ziel = ordner.join("front_anonym.mp4");
        let a = anonym_auftrag(
            &bib,
            fahrt,
            Rolle::Front,
            (40.0, 41.0),
            &ausrichtung,
            std::slice::from_ref(&m),
            ziel.clone(),
        )
        .unwrap();
        assert!(a.einblendung.is_none() && a.quellen.len() == 1 && a.quellen[0].verpixeln.is_some());
        let (b, h) = (a.breite, a.hoehe);
        assert!(h > b, "gedreht: {b}×{h}");
        let e = dp_export::exportieren(a, &mut |_| true).unwrap();
        assert!(e.bilder > 0);
        let mut dek = dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen(&ziel, None).unwrap();
        assert_eq!((dek.info().breite, dek.info().hoehe), (b, h));
        // Mitte verpixelt: innerhalb eines Blocks (1/40 der Breite) gleiche Farbe
        let bild = dek.naechstes().unwrap().unwrap();
        let px = |x: u32, y: u32| {
            let i = ((y * bild.breite + x) * 4) as usize;
            bild.rgba[i..i + 3].to_vec()
        };
        let block = (b as f32 / 40.0).round().max(4.0) as u32;
        // Raster der Blöcke beginnt an der Ecke des Bereichs (Halbmesser 0,2 der Breite)
        let (rx, ry) = ((0.3 * b as f32).floor() as u32, ((0.5 - 0.2 * b as f32 / h as f32) * h as f32).floor() as u32);
        let (x0, y0) = (rx + 3 * block, ry + 3 * block);
        let farbe = px(x0 + 1, y0 + 1);
        let abweichung = farbe
            .iter()
            .zip(px(x0 + block - 2, y0 + block - 2))
            .map(|(a, b)| (i32::from(*a) - i32::from(b)).abs())
            .max()
            .unwrap();
        assert!(abweichung < 24, "{abweichung}");
        let _ = std::fs::remove_dir_all(&ordner);
    }

    #[test]
    fn markierung_als_bereich() {
        let m = Markierung { zeit_s: 100.0, rolle: "Front".into(), x: 0.5, y: 0.5, r: 0.1, notiz: String::new() };
        let b = bereiche(std::slice::from_ref(&m), 90.0, 2.0, 10.5);
        assert_eq!(b, [Rechteck::neu(0.4, 0.3, 0.2, 0.4)]);
        assert!(bereiche(&[m], 90.0, 2.0, 20.0).is_empty());
    }
}
