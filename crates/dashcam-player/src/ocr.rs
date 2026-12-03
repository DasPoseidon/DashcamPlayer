//! OCR-Rückfall (Lastenheft L-6.5, Meilenstein M5): Kameras ohne eingebettete Telemetrie blenden Tempo und
//! Koordinaten oft ins Bild ein. Der Player liest diese Einblendung mit `dc_ocr::schrift`.
//!
//! Ablauf: Der Nutzer tippt eine erkannte Zeile einmal richtig ein; daraus lernt der Player die Schrift dieser
//! Kamera (gespeichert je Bildgröße im Datenordner). Danach liest er die ganze Fahrt im Hintergrund, ein Bild je
//! Sekunde, und legt das Ergebnis als Begleitdatei in den Zwischenspeicher (`ocr/`) – nie neben die Videos. Beim
//! nächsten Einlesen erscheint es wie eingebettete Telemetrie.

use dc_ocr::schrift::{Kasten, Schrift, Zeile, einblendung_in};
use dc_ocr::{Aufbereitung, Bereich, Lesung, Region};
use dp_l10n::Uebersetzer;
use egui::RichText;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Ordner für per OCR gelesene Spuren (Zwischenspeicher).
pub fn ordner() -> Option<PathBuf> {
    crate::pfade::cache().map(|d| d.join("ocr"))
}

/// Gelernte Schriften je Bildgröße (eine Kamera blendet in jeder Auflösung anders groß ein), dazu Lesebereiche von
/// Hand (`lesebereiche.json` daneben).
#[derive(Debug, Default)]
pub struct Schriften {
    pub alle: BTreeMap<String, Schrift>,
    /// Lesebereich von Hand je Bildgröße; ohne Eintrag oberer und unterer Rand ([`dc_ocr::BEREICHE`]).
    pub bereiche: BTreeMap<String, Bereich>,
    pfad: Option<PathBuf>,
}

/// Ablage der Lesebereiche neben den Schriften.
fn bereiche_pfad(schriften: &Path) -> PathBuf {
    schriften.with_file_name("lesebereiche.json")
}

fn json_lesen<T: serde::de::DeserializeOwned + Default>(p: Option<&Path>) -> T {
    p.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

impl Schriften {
    pub fn pfad() -> Option<PathBuf> {
        crate::pfade::daten().map(|d| d.join("schriften.json"))
    }

    /// Lesen; ohne Datei leer. `pfad = None`: nur im Speicher.
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let alle = json_lesen(pfad.as_deref());
        let bereiche = json_lesen(pfad.as_deref().map(bereiche_pfad).as_deref());
        Self { alle, bereiche, pfad }
    }

    pub fn speichern(&self) -> Result<(), String> {
        let Some(p) = &self.pfad else { return Ok(()) };
        let schreiben = |p: &Path, text: String| {
            let f = |e: std::io::Error| format!("{}: {e}", p.display());
            if let Some(o) = p.parent() {
                std::fs::create_dir_all(o).map_err(f)?;
            }
            let tmp = p.with_extension("json.tmp");
            std::fs::write(&tmp, text).map_err(f)?;
            std::fs::rename(tmp, p).map_err(f)
        };
        schreiben(p, serde_json::to_string(&self.alle).expect("serialisierbar"))?;
        schreiben(&bereiche_pfad(p), serde_json::to_string(&self.bereiche).expect("serialisierbar"))
    }

    /// Lesebereich von Hand für Bilder dieser Größe.
    pub fn bereich(&self, b: u32, h: u32) -> Option<Bereich> {
        self.bereiche.get(&Self::schluessel(b, h)).copied()
    }

    pub fn bereich_setzen(&mut self, b: u32, h: u32, bereich: Option<Bereich>) {
        match bereich {
            Some(x) => self.bereiche.insert(Self::schluessel(b, h), x),
            None => self.bereiche.remove(&Self::schluessel(b, h)),
        };
    }

    pub fn schluessel(b: u32, h: u32) -> String {
        format!("{b}x{h}")
    }

    /// Schrift für Bilder dieser Größe (leer, wenn noch nichts gelernt wurde).
    pub fn fuer(&self, b: u32, h: u32) -> Schrift {
        self.alle.get(&Self::schluessel(b, h)).cloned().unwrap_or_default()
    }

    pub fn setzen(&mut self, b: u32, h: u32, s: Schrift) {
        self.alle.insert(Self::schluessel(b, h), s);
    }
}

/// Was in einem Bild gelesen wurde.
#[derive(Debug, Clone)]
pub struct Gelesen {
    /// Gewählte Aufbereitung (für den Lauf über die ganze Fahrt).
    #[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
    pub art: Aufbereitung,
    /// Zeilen mit erkanntem Text (`?` = unbekanntes Zeichen).
    pub zeilen: Vec<(Zeile, String)>,
    pub lesung: Lesung,
    /// Lesarten von Datum und Uhrzeit der Einblendung (zwei, wenn Tag und Monat vertauscht sein können).
    pub zeiten: Vec<f64>,
}

/// Ein Bild (RGBA) lesen: Einblendung finden (im Lesebereich `bereich`, sonst am oberen und unteren Rand), Zeilen
/// erkennen, Tempo, Koordinaten und Uhrzeit auswerten.
pub fn bild_lesen(
    rgba: &[u8],
    b: usize,
    h: usize,
    schrift: &Schrift,
    art: Option<Aufbereitung>,
    region: &Region,
    bereich: Option<Bereich>,
) -> Gelesen {
    let bereiche = bereich.map_or_else(|| dc_ocr::BEREICHE.to_vec(), |x| vec![x]);
    let (art, zeilen) = einblendung_in(rgba, b, h, art, &bereiche);
    let zeilen: Vec<(Zeile, String)> = zeilen
        .into_iter()
        .map(|z| {
            let t = schrift.erkennen(&z);
            (z, t)
        })
        .collect();
    let alles: Vec<&str> = zeilen.iter().map(|(_, t)| t.as_str()).collect();
    let text = alles.join(" ");
    let lesung = dc_ocr::auswerten(&text, region);
    let zeiten = dc_ocr::zeit_kandidaten(&text);
    Gelesen { art, zeilen, lesung, zeiten }
}

/// Wo Koordinaten plausibel sind: um die GPS-Spuren der Bibliothek (±3°), sonst Mitteleuropa. Hilft der
/// Auswertung, verlesene Dezimalpunkte richtig zu setzen.
pub fn region(fahrten: &[dp_bibliothek::Fahrt]) -> Region {
    let punkte = fahrten.iter().flat_map(|f| &f.gps);
    let (mut la0, mut la1, mut lo0, mut lo1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    let mut n = 0;
    for p in punkte {
        (la0, la1, lo0, lo1) = (la0.min(p.lat), la1.max(p.lat), lo0.min(p.lon), lo1.max(p.lon));
        n += 1;
    }
    if n == 0 {
        return dc_ocr::OCR_REGION;
    }
    Region {
        lat_min: (la0 - 3.0).max(-90.0),
        lat_max: (la1 + 3.0).min(90.0),
        lon_min: (lo0 - 3.0).max(-180.0),
        lon_max: (lo1 + 3.0).min(180.0),
    }
}

/// Dateien für den automatischen Lauf beim Einlesen (L-6, Automatik `ocr_beim_einlesen`): Videos der
/// Hauptperspektive ohne eigene Telemetrie, für deren Bildgröße eine Schrift gelernt ist und die noch nicht gelesen
/// wurden (keine Datei im OCR-Ordner `ocr`, auch keine leere).
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
pub fn kandidaten(bib: &dp_bibliothek::Bibliothek, schriften: &Schriften, ocr: &Path) -> Vec<OcrClip> {
    bib.clips
        .iter()
        .filter(|c| c.duplikat_von.is_none() && c.rolle == dc_heuristik::Rolle::Front)
        .filter(|c| c.analyse.spur.is_none() && c.analyse.telemetrie_quelle.is_none())
        .filter(|c| {
            let s = schriften.fuer(u32::from(c.analyse.breite), u32::from(c.analyse.hoehe));
            !s.muster.is_empty()
        })
        .filter_map(|c| match &c.quelle {
            dp_bibliothek::Quelle::Datei(p) => {
                let schon = dp_bibliothek::ocr_pfad(ocr, p).is_none_or(|o| o.exists());
                let dauer_s = c.analyse.dauer_s.filter(|_| !schon)?;
                Some(OcrClip { pfad: p.clone(), dauer_s, bezug_s: c.start_s })
            }
            _ => None,
        })
        .collect()
}

/// Eine Datei für den Lauf über eine Fahrt.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrClip {
    pub pfad: PathBuf,
    pub dauer_s: f64,
    /// Beginn laut Bibliothek (Dateiname oder Änderungszeit) – entscheidet, ob ein Datum wie `04/05/2022` Tag/Monat
    /// oder Monat/Tag meint.
    pub bezug_s: Option<f64>,
}

/// Uhrzeit der Einblendung am Anfang einer Datei aus den Lesungen `(Zeit im Video, Lesarten)`: je Bild die
/// eindeutige Lesart oder die zum Bezug nächste, minus die Zeit im Video; davon der Median, auf Sekunden gerundet.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
pub fn startzeit(lesungen: &[(f64, Vec<f64>)], bezug_s: Option<f64>) -> Option<f64> {
    let mut starts: Vec<f64> = lesungen
        .iter()
        .filter_map(|(t, zeiten)| {
            let z = match (zeiten.as_slice(), bezug_s) {
                ([z], _) => *z,
                ([], _) | (_, None) => return None,
                (alle, Some(b)) => *alle.iter().min_by(|x, y| (*x - b - t).abs().total_cmp(&(*y - b - t).abs()))?,
            };
            Some((z - t).round())
        })
        .collect();
    starts.sort_by(f64::total_cmp);
    starts.get(starts.len() / 2).copied()
}

/// Stand eines Laufs über eine Fahrt.
#[cfg(feature = "ffmpeg")]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaufStand {
    pub fertig_s: f64,
    pub gesamt_s: f64,
    /// Sekunden mit erkanntem Tempo oder erkannter Position.
    pub treffer: usize,
    pub dateien: usize,
    pub fehler: Option<String>,
    pub ende: bool,
}

/// Liest alle Dateien einer Fahrt im Hintergrund (ein Bild je Sekunde).
#[cfg(feature = "ffmpeg")]
pub struct Lauf {
    stand: std::sync::Arc<std::sync::Mutex<LaufStand>>,
    abbrechen: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(feature = "ffmpeg")]
impl Lauf {
    /// Ergebnisse je Video nach [`dp_bibliothek::ocr_pfad`] in `ziel` – auch ohne Treffer (eine leere Datei merkt,
    /// dass die Datei schon gelesen ist). `schrift`: je Bildgröße; `art`: `None` = je Bild die beste Aufbereitung.
    pub fn starten(
        clips: Vec<OcrClip>,
        schriften: BTreeMap<String, Schrift>,
        art: Option<Aufbereitung>,
        region: Region,
        bereiche: BTreeMap<String, Bereich>,
        ziel: PathBuf,
        ctx: &egui::Context,
    ) -> Self {
        use dp_wiedergabe::Dekoder;
        use std::sync::atomic::Ordering;
        let gesamt_s = clips.iter().map(|c| c.dauer_s).sum();
        let stand = std::sync::Arc::new(std::sync::Mutex::new(LaufStand { gesamt_s, ..Default::default() }));
        let abbrechen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (st, ab, ctx) = (stand.clone(), abbrechen.clone(), ctx.clone());
        std::thread::spawn(move || {
            let melden = |f: &dyn Fn(&mut LaufStand)| {
                if let Ok(mut s) = st.lock() {
                    f(&mut s);
                }
                ctx.request_repaint();
            };
            let (mut bisher, mut treffer_bisher) = (0.0, 0);
            for OcrClip { pfad, dauer_s: dauer, bezug_s } in clips {
                let mut punkte = Vec::new();
                let mut zeiten = Vec::new();
                match dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen(&pfad, None) {
                    Ok(mut d) => {
                        let mut t = 0.0;
                        while t < dauer {
                            if ab.load(Ordering::Relaxed) {
                                return;
                            }
                            if d.suchen(t).is_ok()
                                && let Ok(Some(bild)) = d.naechstes()
                            {
                                let groesse = Schriften::schluessel(bild.breite, bild.hoehe);
                                let schrift = schriften.get(&groesse).cloned().unwrap_or_default();
                                let bereich = bereiche.get(&groesse).copied();
                                let g = bild_lesen(
                                    &bild.rgba,
                                    bild.breite as usize,
                                    bild.hoehe as usize,
                                    &schrift,
                                    art,
                                    &region,
                                    bereich,
                                );
                                if !g.zeiten.is_empty() {
                                    zeiten.push((bild.zeit_s, g.zeiten));
                                }
                                let l = g.lesung;
                                if l.kmh.is_some() || l.lat.is_some() {
                                    punkte.push(dc_begleit::Punkt {
                                        time: Some(dc_begleit::clipzeit((bild.zeit_s.max(0.0) * 1000.0) as u64)),
                                        lat: l.lat,
                                        lon: l.lon,
                                        speed: l.kmh,
                                        speed_ref: l.kmh.map(|_| "K".into()),
                                        ..Default::default()
                                    });
                                }
                            }
                            t += 1.0;
                            let (f, n) = (bisher + t.min(dauer), treffer_bisher + punkte.len());
                            melden(&|s| {
                                s.fertig_s = f;
                                s.treffer = n;
                            });
                        }
                    }
                    Err(e) => {
                        let text = format!("{}: {e}", pfad.display());
                        melden(&|s| s.fehler = Some(text.clone()));
                    }
                }
                bisher += dauer;
                treffer_bisher += punkte.len();
                if let Some(ablage) = dp_bibliothek::ocr_pfad(&ziel, &pfad) {
                    let name = pfad.file_name().map(|n| n.to_string_lossy().into_owned());
                    let mut b = dc_begleit::Begleitdatei::neu(name, "ocr", punkte);
                    b.app = Some("DashcamPlayer".into());
                    b.zeitbezug = Some("clip".into());
                    b.speed_unit = Some("km/h".into());
                    if let Some(z) = startzeit(&zeiten, bezug_s) {
                        b.weitere.insert(dp_bibliothek::FELD_EINBLENDUNG_START.into(), dc_ocr::zeit_iso(z).into());
                    }
                    let geschrieben =
                        std::fs::create_dir_all(&ziel).and_then(|()| std::fs::write(&ablage, b.schreiben()));
                    if let Err(e) = geschrieben {
                        let text = format!("{}: {e}", ablage.display());
                        melden(&|s| s.fehler = Some(text.clone()));
                    }
                }
                melden(&|s| s.dateien += 1);
            }
            melden(&|s| s.ende = true);
        });
        Self { stand, abbrechen }
    }

    pub fn stand(&self) -> LaufStand {
        self.stand.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

#[cfg(feature = "ffmpeg")]
impl Drop for Lauf {
    fn drop(&mut self) {
        self.abbrechen.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Was der Dialog vom Hauptfenster möchte.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
pub enum Wunsch {
    /// Ein Lauf ist fertig: Bibliothek neu einlesen (aus dem Zwischenspeicher), damit die Spur erscheint.
    Auffrischen,
}

/// Fenster „GPS aus der Einblendung lesen“.
pub struct Dialog {
    pub offen: bool,
    /// Aufbereitung: `None` = automatisch.
    art: Option<Aufbereitung>,
    gelesen: Option<Gelesen>,
    /// Bild, aus dem gelesen wurde (RGBA, Breite, Höhe).
    bild: Option<(std::sync::Arc<Vec<u8>>, u32, u32)>,
    eingaben: Vec<String>,
    /// Je Zeile: welche Kästen zu welchen Zeichen werden (für die aktuelle Eingabe).
    zuordnungen: Vec<Option<Zuordnung>>,
    texturen: Vec<Option<egui::TextureHandle>>,
    /// Ganzes Bild verkleinert, zum Aufziehen des Lesebereichs.
    vorschau: Option<egui::TextureHandle>,
    meldung: Option<(String, bool)>,
    #[cfg(feature = "ffmpeg")]
    lauf: Option<Lauf>,
}

/// Vorschau für eine Zeile: Kästen (im Bild) mit dem Zeichen, das ihnen zugeordnet wird – aus der Eingabe `text`,
/// ohne Eingabe aus der Erkennung. `passt = false`: Die Eingabe lässt sich den Kästen nicht zuordnen.
#[derive(Clone)]
struct Zuordnung {
    text: String,
    kaesten: Vec<(Kasten, char)>,
    passt: bool,
}

impl Zuordnung {
    fn neu(schrift: &Schrift, zeile: &Zeile, text: &str) -> Self {
        let (z, zeichen, passt) = if text.trim().is_empty() {
            let (t, laeufe) = schrift.lesen(zeile);
            (zeile.vereint(&laeufe), t, true)
        } else {
            match schrift.zuordnen(zeile, text).and_then(|l| zeile.vereint(&l)) {
                Some(z) => (Some(z), text.to_string(), true),
                None => (None, String::new(), false),
            }
        };
        let kaesten = match z {
            Some(z) => z.zeichen.into_iter().zip(zeichen.chars().filter(|c| !c.is_whitespace())).collect(),
            None => zeile.zeichen.iter().map(|k| (*k, ' ')).collect(),
        };
        Self { text: text.to_string(), kaesten, passt }
    }
}

/// Meldung, wenn die Eingabe nicht zu den Kästen einer Zeile passt.
fn passt_nicht(tr: &Uebersetzer, eingabe: &str, zeile: &Zeile) -> String {
    let t = eingabe.chars().filter(|c| !c.is_whitespace()).count();
    let b = zeile.glyphen.len();
    let werte = [("t", t.to_string()), ("b", b.to_string())];
    if t > b {
        tr.tf("{t} Zeichen eingegeben, aber nur {b} Kästen im Bild – hier laufen Zeichen zusammen. Eine andere Schrift-Art wählen oder ein anderes Bild lesen.", &werte)
    } else {
        tr.tf("{t} Zeichen eingegeben, {b} Kästen im Bild – das geht nicht auf. Fehlt ein Zeichen? Ist ein Kasten kein Zeichen (Störung), dafür „?“ eingeben.", &werte)
    }
}

/// Linke obere Ecke des Ausschnitts, den der Dialog von einer Zeile zeigt (Kasten mit etwas Rand).
const RAND: usize = 4;
fn ursprung(k: &Kasten) -> (usize, usize) {
    (k.x0.saturating_sub(RAND), k.y0.saturating_sub(RAND))
}

/// Name einer Aufbereitung für die Oberfläche (deutscher Quelltext, übersetzt über den Katalog).
fn art_name(a: Option<Aufbereitung>) -> &'static str {
    match a {
        None => "automatisch",
        Some(Aufbereitung::Weiss) => "weiße Schrift",
        Some(Aufbereitung::WeissHell) => "weiße Schrift, heller Grund",
        Some(Aufbereitung::WeissMax) => "weiße Schrift, sehr heller Grund",
        Some(Aufbereitung::Farbig) => "farbige Schrift",
        Some(Aufbereitung::Grau) => "grau",
    }
}

impl Dialog {
    pub fn neu() -> Self {
        Self {
            offen: true,
            art: None,
            gelesen: None,
            bild: None,
            eingaben: Vec::new(),
            zuordnungen: Vec::new(),
            texturen: Vec::new(),
            vorschau: None,
            meldung: None,
            #[cfg(feature = "ffmpeg")]
            lauf: None,
        }
    }

    /// Bild (neu) lesen.
    fn lesen(&mut self, schriften: &Schriften, region: &Region) {
        let Some((rgba, b, h)) = &self.bild else { return };
        let schrift = schriften.fuer(*b, *h);
        let g = bild_lesen(rgba, *b as usize, *h as usize, &schrift, self.art, region, schriften.bereich(*b, *h));
        // Eingaben nur dort neu vorbelegen, wo sich die Zeilen geändert haben
        // noch nichts erkannt → leeres Feld statt lauter „?“ (der Nutzer tippt die Zeile ab)
        let neu: Vec<String> = g
            .zeilen
            .iter()
            .map(|(_, t)| if t.chars().all(|c| c == '?' || c.is_whitespace()) { String::new() } else { t.clone() })
            .collect();
        if self.eingaben.len() != neu.len() {
            self.eingaben = neu;
            self.texturen = vec![None; g.zeilen.len()];
        } else {
            for (e, n) in self.eingaben.iter_mut().zip(neu) {
                if e.contains('?') || e.is_empty() {
                    *e = n;
                }
            }
        }
        self.gelesen = Some(g);
        self.zuordnungen.clear();
    }

    /// Vorschau der Zuordnung für Zeile `i` (neu berechnet, wenn sich die Eingabe geändert hat).
    fn zuordnung(&mut self, i: usize, schriften: &Schriften) -> Option<Zuordnung> {
        let (Some(g), Some((_, b, h))) = (&self.gelesen, &self.bild) else { return None };
        let (zeile, _) = g.zeilen.get(i)?;
        let eingabe = self.eingaben.get(i)?;
        self.zuordnungen.resize(g.zeilen.len(), None);
        if self.zuordnungen[i].as_ref().is_none_or(|z| z.text != *eingabe) {
            self.zuordnungen[i] = Some(Zuordnung::neu(&schriften.fuer(*b, *h), zeile, eingabe));
        }
        self.zuordnungen[i].clone()
    }

    /// Ausschnitt einer Zeile als Textur (mit etwas Rand).
    fn textur(&mut self, ctx: &egui::Context, i: usize) -> Option<egui::TextureHandle> {
        if let Some(Some(t)) = self.texturen.get(i) {
            return Some(t.clone());
        }
        let (rgba, b, h) = self.bild.as_ref()?;
        let k = self.gelesen.as_ref()?.zeilen.get(i)?.0.kasten;
        let (b, h) = (*b as usize, *h as usize);
        let (x0, y0) = ursprung(&k);
        let (x1, y1) = ((k.x1 + RAND).min(b), (k.y1 + RAND).min(h));
        let mut px = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
        for y in y0..y1 {
            px.extend_from_slice(&rgba[(y * b + x0) * 4..(y * b + x1) * 4]);
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([x1 - x0, y1 - y0], &px);
        let t = ctx.load_texture(format!("ocr-zeile-{i}"), img, egui::TextureOptions::NEAREST);
        if let Some(slot) = self.texturen.get_mut(i) {
            *slot = Some(t.clone());
        }
        Some(t)
    }

    /// Ganzes Bild mit Lesebereich und gefundenen Zeilen; ein Rechteck aufziehen setzt den Lesebereich.
    /// Rückgabe: neuer Bereich (`Some(None)` = zurück zum Standard).
    fn vorschau_zeigen(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        g: &Gelesen,
        bereich: Option<Bereich>,
    ) -> Option<Option<Bereich>> {
        let (rgba, b, h) = self.bild.clone()?;
        let tex = self
            .vorschau
            .get_or_insert_with(|| {
                let img = egui::ColorImage::from_rgba_unmultiplied([b as usize, h as usize], &rgba);
                ui.ctx().load_texture("ocr-vorschau", img, egui::TextureOptions::LINEAR)
            })
            .clone();
        let mut neu = None;
        let titel = format!(
            "{}: {}",
            tr.t("Lesebereich"),
            if bereich.is_some() { tr.t("von Hand") } else { tr.t("oberer und unterer Rand") }
        );
        egui::CollapsingHeader::new(titel).id_salt("ocr-lesebereich").default_open(bereich.is_some()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(
                        tr.t("Im Bild ein Rechteck um die Einblendung ziehen – gilt für alle Bilder dieser Größe."),
                    )
                    .weak()
                    .small(),
                );
                if bereich.is_some() && ui.small_button(tr.t("Standard")).clicked() {
                    neu = Some(None);
                }
            });
            if let Some(n) = self.vorschau_bild(ui, &tex, (b, h), g, bereich) {
                neu = Some(n);
            }
        });
        neu
    }

    /// Das verkleinerte Bild mit Bereichen und Zeilen; Ziehen liefert einen neuen Lesebereich.
    fn vorschau_bild(
        &self,
        ui: &mut egui::Ui,
        tex: &egui::TextureHandle,
        (b, h): (u32, u32),
        g: &Gelesen,
        bereich: Option<Bereich>,
    ) -> Option<Option<Bereich>> {
        let mut neu = None;
        let breite = ui.available_width().min(420.0);
        let (rect, antwort) =
            ui.allocate_exact_size(egui::vec2(breite, breite * h as f32 / b as f32), egui::Sense::drag());
        let p = ui.painter_at(rect);
        p.image(
            tex.id(),
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        let anteil = |x: f64, y: f64| rect.min + egui::vec2(x as f32 * rect.width(), y as f32 * rect.height());
        let gruen = crate::farben::fb(ui, crate::zeitleiste::GRUEN);
        let orange = crate::farben::fb(ui, crate::zeitleiste::ORANGE);
        for (z, _) in &g.zeilen {
            let k = z.kasten;
            let r = egui::Rect::from_min_max(
                anteil(k.x0 as f64 / f64::from(b), k.y0 as f64 / f64::from(h)),
                anteil(k.x1 as f64 / f64::from(b), k.y1 as f64 / f64::from(h)),
            );
            p.rect_stroke(r, 0.0, egui::Stroke::new(1.5, gruen), egui::StrokeKind::Outside);
        }
        let bereiche = bereich.map_or_else(|| dc_ocr::BEREICHE.to_vec(), |x| vec![x]);
        for x in bereiche {
            let r = egui::Rect::from_min_max(anteil(x.x, x.y), anteil(x.x + x.b, x.y + x.h));
            let s = if bereich.is_some() { egui::Stroke::new(2.0, orange) } else { egui::Stroke::new(1.0, orange) };
            p.rect_stroke(r, 0.0, s, egui::StrokeKind::Inside);
        }
        // Ziehen: Anfang merken (beim Loslassen ist der Ursprung nicht mehr bekannt)
        let id = egui::Id::unique("ocr-lesebereich");
        if antwort.drag_started()
            && let Some(a) = antwort.interact_pointer_pos()
        {
            ui.data_mut(|d| d.insert_temp(id, a));
        }
        let anfang: Option<egui::Pos2> = ui.data(|d| d.get_temp(id));
        if let (Some(a), Some(z)) = (anfang, ui.ctx().pointer_latest_pos()) {
            let r = egui::Rect::from_two_pos(a, rect.clamp(z));
            if antwort.dragged() {
                p.rect_stroke(r, 0.0, egui::Stroke::new(2.0, orange), egui::StrokeKind::Inside);
            }
            if antwort.drag_stopped() {
                ui.data_mut(|d| d.remove::<egui::Pos2>(id));
                let x = f64::from((r.min.x - rect.min.x) / rect.width());
                let y = f64::from((r.min.y - rect.min.y) / rect.height());
                let (bb, hh) = (f64::from(r.width() / rect.width()), f64::from(r.height() / rect.height()));
                // ein Klick oder ein winziges Rechteck setzt nichts
                if bb > 0.02 && hh > 0.01 {
                    neu = Some(Some(Bereich { x, y, b: bb, h: hh }));
                }
            }
        }
        neu
    }

    /// Zeigt das Fenster. `bild`: aktuelles Bild der Hauptperspektive; `clips`: Dateien der Fahrt.
    pub fn zeigen(
        &mut self,
        ctx: &egui::Context,
        tr: &Uebersetzer,
        bild: Option<&dp_wiedergabe::Bild>,
        schriften: &mut Schriften,
        region: &Region,
        clips: &[OcrClip],
    ) -> Option<Wunsch> {
        #[cfg_attr(not(feature = "ffmpeg"), allow(unused_mut))]
        let mut wunsch = None;
        let mut lernen: Option<usize> = None;
        let mut neuer_bereich: Option<Option<Bereich>> = None;
        if self.bild.is_none()
            && let Some(b) = bild
        {
            self.bild = Some((b.rgba.clone(), b.breite, b.hoehe));
            self.lesen(schriften, region);
        }
        let mut offen = self.offen;
        egui::Window::new(tr.t("GPS aus der Einblendung lesen"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .default_width(640.0)
            .default_height((ctx.content_rect().height() - 120.0).clamp(200.0, 760.0))
            .vscroll(true)
            .max_height((ctx.content_rect().height() - 80.0).max(200.0))
            .show(ctx, |ui| {
                ui.label(RichText::new(tr.t("Manche Kameras speichern Position und Tempo nur als Text im Bild. Der Player lernt dafür die Schrift der Kamera: Eine Zeile genau so abtippen, wie sie im Bild steht (Leerzeichen sind egal), und „Lernen“ drücken. Die Zeichen unter den Kästen zeigen vorher, was wohin gehört; ist ein Kasten kein Zeichen, dafür „?“ tippen. Sobald Tempo oder Position erkannt werden, „Ganze Fahrt lesen“ – daraus wird die GPS-Spur.")).weak());
                ui.horizontal(|ui| {
                    if ui.add_enabled(bild.is_some(), egui::Button::new(tr.t("Aktuelles Bild lesen"))).clicked()
                        && let Some(b) = bild
                    {
                        self.bild = Some((b.rgba.clone(), b.breite, b.hoehe));
                        self.texturen.iter_mut().for_each(|t| *t = None);
                        self.vorschau = None;
                        self.lesen(schriften, region);
                    }
                    let vorher = self.art;
                    egui::ComboBox::from_id_salt("ocr-art").selected_text(tr.t(art_name(self.art))).show_ui(ui, |ui| {
                        for a in [
                            None,
                            Some(Aufbereitung::WeissHell),
                            Some(Aufbereitung::Weiss),
                            Some(Aufbereitung::WeissMax),
                            Some(Aufbereitung::Farbig),
                        ] {
                            ui.selectable_value(&mut self.art, a, tr.t(art_name(a)));
                        }
                    });
                    if self.art != vorher {
                        self.eingaben.clear();
                        self.lesen(schriften, region);
                    }
                });
                let Some(g) = self.gelesen.clone() else {
                    ui.label(tr.t("Kein Bild – erst eine Fahrt abspielen."));
                    return;
                };
                if g.zeilen.is_empty() {
                    ui.label(
                        RichText::new(
                            tr.t("Keine Einblendung gefunden. Eine andere Schrift-Art wählen oder ein anderes Bild."),
                        )
                        .color(crate::farben::fb(ui, crate::zeitleiste::ORANGE)),
                    );
                }
                let bereich = self.bild.as_ref().and_then(|(_, b, h)| schriften.bereich(*b, *h));
                neuer_bereich = self.vorschau_zeigen(ui, tr, &g, bereich);
                for (i, (zeile, erkannt)) in g.zeilen.iter().enumerate() {
                    ui.separator();
                    let zuordnung = self.zuordnung(i, schriften);
                    if let Some(t) = self.textur(ui.ctx(), i) {
                        zeile_zeichnen(ui, &t, zeile, zuordnung.as_ref());
                    }
                    ui.label(RichText::new(format!("{}: {erkannt}", tr.t("Erkannt"))).monospace());
                    ui.horizontal(|ui| {
                        let eingabe = &mut self.eingaben[i];
                        ui.add(
                            egui::TextEdit::singleline(eingabe)
                                .font(egui::TextStyle::Monospace)
                                .hint_text(tr.t("Text der Zeile eintippen"))
                                .desired_width((ui.available_width() - 90.0).max(200.0)),
                        );
                        if ui.button(tr.t("Lernen")).clicked() {
                            lernen = Some(i);
                        }
                    });
                    match zuordnung {
                        Some(z) if !z.passt => {
                            ui.label(
                                RichText::new(passt_nicht(tr, &z.text, zeile))
                                    .color(crate::farben::fb(ui, crate::zeitleiste::ORANGE)),
                            );
                        }
                        Some(z) if !z.text.trim().is_empty() => {
                            ui.label(RichText::new(tr.t("Passt – die Zeichen unter den Kästen zeigen, was „Lernen“ übernimmt.")).weak());
                        }
                        _ => {}
                    }
                }
                if let Some((m, fehler)) = &self.meldung {
                    let farbe = if *fehler { crate::zeitleiste::ROT } else { crate::zeitleiste::GRUEN };
                    ui.label(RichText::new(m).color(crate::farben::fb(ui, farbe)));
                }
                ui.separator();
                let l = g.lesung;
                let mut teile = Vec::new();
                if let Some(v) = l.kmh {
                    teile.push(format!("{} {} km/h", tr.t("Tempo"), tr.zahl(v, 0)));
                }
                if let (Some(la), Some(lo)) = (l.lat, l.lon) {
                    teile.push(format!("{} {la:.5}, {lo:.5}", tr.t("Position")));
                }
                match g.zeiten.as_slice() {
                    [z] => teile.push(format!("{} {}", tr.t("Uhrzeit"), crate::texte::uhrzeit(*z))),
                    [a, b, ..] => teile.push(tr.tf(
                        "Datum mehrdeutig: {a} oder {b}",
                        &[("a", crate::texte::uhrzeit(*a)), ("b", crate::texte::uhrzeit(*b))],
                    )),
                    [] => {}
                }
                if teile.is_empty() {
                    ui.label(RichText::new(tr.t("Noch keine Werte erkannt.")).weak());
                } else {
                    ui.label(RichText::new(teile.join(" · ")).strong());
                }
                #[cfg(feature = "ffmpeg")]
                {
                    let erkannt = l.kmh.is_some() || l.lat.is_some();
                    match &self.lauf {
                        None => {
                            let knopf = egui::Button::new(tr.tn(
                                "Ganze Fahrt lesen ({n} Datei, 1 Bild je Sekunde)",
                                "Ganze Fahrt lesen ({n} Dateien, 1 Bild je Sekunde)",
                                clips.len(),
                            ));
                            if ui.add_enabled(erkannt && !clips.is_empty(), knopf).clicked()
                                && let (Some(_), Some(ziel)) = (&self.bild, ordner())
                            {
                                self.lauf = Some(Lauf::starten(
                                    clips.to_vec(),
                                    schriften.alle.clone(),
                                    Some(g.art),
                                    *region,
                                    schriften.bereiche.clone(),
                                    ziel,
                                    ui.ctx(),
                                ));
                            }
                        }
                        Some(lauf) => {
                            let s = lauf.stand();
                            let anteil = if s.gesamt_s > 0.0 { (s.fertig_s / s.gesamt_s) as f32 } else { 0.0 };
                            ui.add(egui::ProgressBar::new(anteil).text(tr.tf(
                                "{n} von {m} Dateien",
                                &[("n", s.dateien.to_string()), ("m", clips.len().to_string())],
                            )));
                            if let Some(f) = &s.fehler {
                                ui.label(RichText::new(f).color(crate::farben::fb(ui, crate::zeitleiste::ROT)).small());
                            }
                            if s.ende {
                                self.meldung = Some((
                                    tr.tn(
                                        "{n} Sekunde mit Werten gelesen",
                                        "{n} Sekunden mit Werten gelesen",
                                        s.treffer,
                                    ),
                                    false,
                                ));
                                self.lauf = None;
                                wunsch = Some(Wunsch::Auffrischen);
                            } else if ui.button(tr.t("Abbrechen")).clicked() {
                                self.lauf = None;
                            }
                        }
                    }
                }
                #[cfg(not(feature = "ffmpeg"))]
                {
                    let _ = clips;
                    ui.label(RichText::new(tr.t("Das Lesen ganzer Fahrten braucht FFmpeg.")).weak());
                }
            });
        self.offen = offen;
        if let Some(i) = lernen {
            self.lernen(i, tr, schriften, region);
        }
        if let (Some(neu), Some((_, b, h))) = (neuer_bereich, &self.bild) {
            schriften.bereich_setzen(*b, *h, neu);
            self.meldung = schriften.speichern().err().map(|e| (e, true));
            self.eingaben.clear();
            self.texturen.clear();
            self.lesen(schriften, region);
        }
        wunsch
    }

    /// Zeile `i` mit der Eingabe lernen, speichern und das Bild neu lesen.
    fn lernen(&mut self, i: usize, tr: &Uebersetzer, schriften: &mut Schriften, region: &Region) {
        let (Some(g), Some((_, b, h)), Some(eingabe)) = (&self.gelesen, &self.bild, self.eingaben.get(i)) else {
            return;
        };
        let Some((zeile, _)) = g.zeilen.get(i) else { return };
        let (b, h) = (*b, *h);
        let mut s = schriften.fuer(b, h);
        let neu = match s.lernen(zeile, eingabe) {
            Ok(n) => n,
            Err(_) => {
                self.meldung = Some((passt_nicht(tr, eingabe, zeile), true));
                return;
            }
        };
        schriften.setzen(b, h, s);
        self.meldung = Some(match schriften.speichern() {
            Ok(()) => (tr.tn("{n} Muster gelernt", "{n} Muster gelernt", neu), false),
            Err(e) => (e, true),
        });
        self.lesen(schriften, region);
    }
}

/// Ausschnitt einer Zeile zeigen, darüber die Kästen der Zeichen (abwechselnd gefärbt, damit man Nachbarn
/// unterscheidet) und darunter das zugeordnete Zeichen.
fn zeile_zeichnen(ui: &mut egui::Ui, t: &egui::TextureHandle, zeile: &Zeile, zuordnung: Option<&Zuordnung>) {
    let groesse = egui::vec2(t.resolution()[0] as f32, t.resolution()[1] as f32);
    let f = (ui.available_width() / groesse.x).min(3.0);
    let schrift = egui::FontId::monospace(12.0);
    let unten = ui.fonts_mut(|fo| fo.row_height(&schrift)) + 2.0;
    let (rect, _) = ui.allocate_exact_size(groesse * f + egui::vec2(0.0, unten), egui::Sense::hover());
    let bild = egui::Rect::from_min_size(rect.min, groesse * f);
    let p = ui.painter_at(rect);
    p.image(t.id(), bild, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    let Some(z) = zuordnung else { return };
    let (x0, y0) = ursprung(&zeile.kasten);
    let punkt = |x: usize, y: usize| bild.min + egui::vec2((x - x0) as f32 * f, (y - y0) as f32 * f);
    // auf dem Videobild: kräftige Farben; darunter die Zeichen in der Farbe des Kastens, passend zum Thema
    let farben = if z.passt {
        [crate::zeitleiste::GRUEN, egui::Color32::from_rgb(80, 170, 255)]
    } else {
        [crate::zeitleiste::ORANGE; 2]
    };
    for (n, (k, c)) in z.kaesten.iter().enumerate() {
        let farbe = farben[n % 2];
        let r = egui::Rect::from_min_max(punkt(k.x0, k.y0), punkt(k.x1, k.y1));
        p.rect_stroke(r, 0.0, egui::Stroke::new(1.0, farbe), egui::StrokeKind::Outside);
        if *c != ' ' {
            p.text(
                egui::pos2(r.center().x, bild.bottom() + 1.0),
                egui::Align2::CENTER_TOP,
                c,
                schrift.clone(),
                crate::farben::fb(ui, farbe),
            );
        }
    }
}

/// Für Bildschirmfotos (`--fenster ocr`): ein synthetisches Bild mit Einblendung (Beispielschrift).
pub fn beispielbild() -> dp_wiedergabe::Bild {
    let (b, h) = (1280usize, 720usize);
    let rgba = dc_ocr::schrift::beispiel::bild(&["28/11/2026 17:41:33", "N51300000E007300000 043KM/H"], b, h, 7);
    dp_wiedergabe::Bild { zeit_s: 0.0, breite: b as u32, hoehe: h as u32, rgba: std::sync::Arc::new(rgba) }
}

/// Weg zur Begleitdatei eines Videos – nur für Tests und Anzeige.
#[allow(dead_code)]
pub fn ablage(video: &Path) -> Option<PathBuf> {
    dp_bibliothek::ocr_pfad(&ordner()?, video)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_ocr::schrift::beispiel;

    #[test]
    fn lernen_und_lesen_ueber_den_player() {
        let (b, h) = (1280, 720);
        let lern = beispiel::bild(&["08/01/2022 16:38:13", "N48200222E009579422 073KM/H"], b, h, 1);
        let g = bild_lesen(&lern, b, h, &Schrift::default(), None, &dc_ocr::OCR_REGION, None);
        assert_eq!(g.zeilen.len(), 2);
        assert!(g.lesung.kmh.is_none(), "ohne Schrift nichts");
        let mut s = Schrift::default();
        s.lernen(&g.zeilen[0].0, "08/01/2022 16:38:13").unwrap();
        s.lernen(&g.zeilen[1].0, "N48200222E009579422 073KM/H").unwrap();
        // anderes Bild, andere Werte
        // (Minuten unter 60 – sonst ist es keine gültige Koordinate)
        let neu = beispiel::bild(&["12/12/2021 09:45:57", "N51234567E007354321 120KM/H"], b, h, 9);
        let g2 = bild_lesen(&neu, b, h, &s, Some(g.art), &dc_ocr::OCR_REGION, None);
        assert_eq!(g2.lesung.kmh, Some(120.0));
        assert!((g2.lesung.lat.unwrap() - (51.0 + 23.4567 / 60.0)).abs() < 1e-4, "{:?}", g2.lesung);
        assert!((g2.lesung.lon.unwrap() - (7.0 + 35.4321 / 60.0)).abs() < 1e-4, "{:?}", g2.lesung);
    }

    #[test]
    fn zuordnung_fuer_die_vorschau() {
        let (b, h) = (1280, 720);
        let bild = beispiel::bild(&["08/01/2022 16:38:13"], b, h, 1);
        let g = bild_lesen(&bild, b, h, &Schrift::default(), None, &dc_ocr::OCR_REGION, None);
        let zeile = &g.zeilen[0].0;
        let s = Schrift::default();
        // passender Text: je Kasten ein Zeichen
        let z = Zuordnung::neu(&s, zeile, "08/01/2022 16:38:13");
        assert!(z.passt);
        let zeichen: String = z.kaesten.iter().map(|(_, c)| *c).collect();
        assert_eq!(zeichen, "08/01/202216:38:13");
        // ein Zeichen zu viel: passt nicht, die Kästen bleiben ohne Zeichen
        let z = Zuordnung::neu(&s, zeile, "08/01/2022 16:38:134");
        assert!(!z.passt && z.kaesten.len() == 18 && z.kaesten.iter().all(|(_, c)| *c == ' '));
        let tr = Uebersetzer::neu(dp_l10n::Sprache::De);
        assert!(passt_nicht(&tr, "08/01/2022 16:38:134", zeile).contains("nur 18 Kästen"));
        // ohne Eingabe: die Erkennung (noch nichts gelernt → „?“)
        let z = Zuordnung::neu(&s, zeile, "");
        assert!(z.passt && z.kaesten.iter().all(|(_, c)| *c == '?'));
    }

    #[test]
    fn schriften_speichern_und_region() {
        let d = std::env::temp_dir().join(format!("dp-schriften-{}", std::process::id()));
        let p = d.join("schriften.json");
        let mut s = Schriften::laden(Some(p.clone()));
        let mut sch = Schrift::default();
        sch.muster.insert('7', Vec::new());
        s.setzen(1920, 1080, sch.clone());
        s.speichern().unwrap();
        let s2 = Schriften::laden(Some(p));
        assert_eq!(s2.fuer(1920, 1080), sch);
        assert_eq!(s2.fuer(1280, 720), Schrift::default());
        // Lesebereich von Hand, daneben gespeichert
        let mut s3 = Schriften::laden(Some(d.join("schriften.json")));
        let x = Bereich { x: 0.1, y: 0.8, b: 0.5, h: 0.1 };
        s3.bereich_setzen(1920, 1080, Some(x));
        s3.speichern().unwrap();
        let mut s4 = Schriften::laden(Some(d.join("schriften.json")));
        assert_eq!((s4.bereich(1920, 1080), s4.bereich(1280, 720)), (Some(x), None));
        s4.bereich_setzen(1920, 1080, None);
        assert_eq!(s4.bereich(1920, 1080), None);
        std::fs::remove_dir_all(d).unwrap();
        // Region um die Demo-Runde
        let r = region(&dp_bibliothek::demo().fahrten);
        assert!(r.lat_min < 51.5 && r.lat_max > 51.5 && r.lon_min < 7.5 && r.lon_max > 7.5);
        assert_eq!(region(&[]), dc_ocr::OCR_REGION);
    }

    #[test]
    fn startzeit_aus_den_lesungen() {
        // eindeutig: Uhrzeit minus Zeit im Video, Median
        let l = vec![(0.0, vec![1000.0]), (1.0, vec![1001.0]), (2.0, vec![1005.0])];
        assert_eq!(startzeit(&l, None), Some(1000.0));
        // mehrdeutig: ohne Bezug nichts, mit Bezug die nähere Lesart
        let tag = 86_400.0 * 30.0;
        let m = vec![(10.0, vec![5010.0, 5010.0 + tag])];
        assert_eq!(startzeit(&m, None), None);
        assert_eq!(startzeit(&m, Some(5000.0 + tag - 300.0)), Some(5000.0 + tag));
        assert_eq!(startzeit(&[], Some(1.0)), None);
    }

    #[test]
    fn kandidaten_fuer_den_automatischen_lauf() {
        let d = std::env::temp_dir().join(format!("dp-ocr-kandidaten-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let video = d.join("FILE0001.MOV");
        std::fs::write(&video, b"Video ohne Telemetrie").unwrap();
        let mut bib = dp_bibliothek::demo();
        let c = &mut bib.clips[0];
        (c.quelle, c.analyse.breite, c.analyse.hoehe) = (dp_bibliothek::Quelle::Datei(video.clone()), 1280, 720);
        let mut schriften = Schriften::default();
        let ocr = d.join("ocr");
        // ohne gelernte Schrift nichts
        assert!(kandidaten(&bib, &schriften, &ocr).is_empty());
        let mut sch = Schrift::default();
        sch.muster.insert('7', Vec::new());
        schriften.setzen(1280, 720, sch);
        let k = kandidaten(&bib, &schriften, &ocr);
        assert_eq!(k.len(), 1);
        assert_eq!((k[0].pfad.clone(), k[0].bezug_s), (video.clone(), bib.clips[0].start_s));
        // schon gelesen (auch ohne Treffer): nicht noch einmal
        std::fs::create_dir_all(&ocr).unwrap();
        std::fs::write(dp_bibliothek::ocr_pfad(&ocr, &video).unwrap(), "{}").unwrap();
        assert!(kandidaten(&bib, &schriften, &ocr).is_empty());
        // mit eigener Telemetrie nicht
        std::fs::remove_dir_all(&ocr).unwrap();
        bib.clips[0].analyse.telemetrie_quelle = Some("novatek".into());
        assert!(kandidaten(&bib, &schriften, &ocr).is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }
}
