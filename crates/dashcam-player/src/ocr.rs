//! OCR-Rückfall (Lastenheft L-6.5, Meilenstein M5): Kameras ohne eingebettete Telemetrie blenden Tempo und
//! Koordinaten oft ins Bild ein. Der Player liest diese Einblendung mit `dc_ocr::schrift`.
//!
//! Ablauf: Der Nutzer tippt eine erkannte Zeile einmal richtig ein; daraus lernt der Player die Schrift dieser
//! Kamera (gespeichert je Bildgröße im Datenordner). Danach liest er die ganze Fahrt im Hintergrund, ein Bild je
//! Sekunde, und legt das Ergebnis als Begleitdatei in den Zwischenspeicher (`ocr/`) – nie neben die Videos. Beim
//! nächsten Einlesen erscheint es wie eingebettete Telemetrie.

use dc_ocr::schrift::{Schrift, Zeile, einblendung};
use dc_ocr::{Aufbereitung, Lesung, Region};
use dp_l10n::Uebersetzer;
use egui::RichText;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Ordner für per OCR gelesene Spuren (Zwischenspeicher).
pub fn ordner() -> Option<PathBuf> {
    crate::pfade::cache().map(|d| d.join("ocr"))
}

/// Gelernte Schriften je Bildgröße (eine Kamera blendet in jeder Auflösung anders groß ein).
#[derive(Debug, Default)]
pub struct Schriften {
    pub alle: BTreeMap<String, Schrift>,
    pfad: Option<PathBuf>,
}

impl Schriften {
    pub fn pfad() -> Option<PathBuf> {
        crate::pfade::daten().map(|d| d.join("schriften.json"))
    }

    /// Lesen; ohne Datei leer. `pfad = None`: nur im Speicher.
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let alle = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { alle, pfad }
    }

    pub fn speichern(&self) -> Result<(), String> {
        let Some(p) = &self.pfad else { return Ok(()) };
        let f = |e: std::io::Error| format!("{}: {e}", p.display());
        if let Some(o) = p.parent() {
            std::fs::create_dir_all(o).map_err(f)?;
        }
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string(&self.alle).expect("serialisierbar")).map_err(f)?;
        std::fs::rename(tmp, p).map_err(f)
    }

    fn schluessel(b: u32, h: u32) -> String {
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
}

/// Ein Bild (RGBA) lesen: Einblendung finden, Zeilen erkennen, Tempo und Koordinaten auswerten.
pub fn bild_lesen(
    rgba: &[u8],
    b: usize,
    h: usize,
    schrift: &Schrift,
    art: Option<Aufbereitung>,
    region: &Region,
) -> Gelesen {
    let (art, zeilen) = einblendung(rgba, b, h, art);
    let zeilen: Vec<(Zeile, String)> = zeilen
        .into_iter()
        .map(|z| {
            let t = schrift.erkennen(&z);
            (z, t)
        })
        .collect();
    let alles: Vec<&str> = zeilen.iter().map(|(_, t)| t.as_str()).collect();
    let lesung = dc_ocr::auswerten(&alles.join(" "), region);
    Gelesen { art, zeilen, lesung }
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
    /// `clips`: (Video, Dauer in s). Ergebnisse je Video nach [`dp_bibliothek::ocr_pfad`] in `ziel`.
    pub fn starten(
        clips: Vec<(PathBuf, f64)>,
        schrift: Schrift,
        art: Aufbereitung,
        region: Region,
        ziel: PathBuf,
        ctx: &egui::Context,
    ) -> Self {
        use dp_wiedergabe::Dekoder;
        use std::sync::atomic::Ordering;
        let gesamt_s = clips.iter().map(|c| c.1).sum();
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
            for (pfad, dauer) in clips {
                let mut punkte = Vec::new();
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
                                let g = bild_lesen(
                                    &bild.rgba,
                                    bild.breite as usize,
                                    bild.hoehe as usize,
                                    &schrift,
                                    Some(art),
                                    &region,
                                );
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
                if !punkte.is_empty()
                    && let Some(ablage) = dp_bibliothek::ocr_pfad(&ziel, &pfad)
                {
                    let name = pfad.file_name().map(|n| n.to_string_lossy().into_owned());
                    let mut b = dc_begleit::Begleitdatei::neu(name, "ocr", punkte);
                    b.app = Some("DashcamPlayer".into());
                    b.zeitbezug = Some("clip".into());
                    b.speed_unit = Some("km/h".into());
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
    texturen: Vec<Option<egui::TextureHandle>>,
    meldung: Option<(String, bool)>,
    #[cfg(feature = "ffmpeg")]
    lauf: Option<Lauf>,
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
            texturen: Vec::new(),
            meldung: None,
            #[cfg(feature = "ffmpeg")]
            lauf: None,
        }
    }

    /// Bild (neu) lesen.
    fn lesen(&mut self, schriften: &Schriften, region: &Region) {
        let Some((rgba, b, h)) = &self.bild else { return };
        let schrift = schriften.fuer(*b, *h);
        let g = bild_lesen(rgba, *b as usize, *h as usize, &schrift, self.art, region);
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
    }

    /// Ausschnitt einer Zeile als Textur (mit etwas Rand).
    fn textur(&mut self, ctx: &egui::Context, i: usize) -> Option<egui::TextureHandle> {
        if let Some(Some(t)) = self.texturen.get(i) {
            return Some(t.clone());
        }
        let (rgba, b, h) = self.bild.as_ref()?;
        let k = self.gelesen.as_ref()?.zeilen.get(i)?.0.kasten;
        let (b, h) = (*b as usize, *h as usize);
        let rand = 4;
        let (x0, y0) = (k.x0.saturating_sub(rand), k.y0.saturating_sub(rand));
        let (x1, y1) = ((k.x1 + rand).min(b), (k.y1 + rand).min(h));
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

    /// Zeigt das Fenster. `bild`: aktuelles Bild der Hauptperspektive; `clips`: Dateien der Fahrt (Video, Dauer).
    pub fn zeigen(
        &mut self,
        ctx: &egui::Context,
        tr: &Uebersetzer,
        bild: Option<&dp_wiedergabe::Bild>,
        schriften: &mut Schriften,
        region: &Region,
        clips: &[(PathBuf, f64)],
    ) -> Option<Wunsch> {
        #[cfg_attr(not(feature = "ffmpeg"), allow(unused_mut))]
        let mut wunsch = None;
        let mut lernen: Option<usize> = None;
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
            .vscroll(true)
            .max_height((ctx.content_rect().height() - 80.0).max(200.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(tr.t(
                        "Der Player lernt die Schrift der Kamera: Eine Zeile einmal richtig eintippen und „Lernen“ \
                         drücken – für Zeichen, die nicht dazugehören, „?“ eingeben. Danach die ganze Fahrt lesen.",
                    ))
                    .weak(),
                );
                ui.horizontal(|ui| {
                    if ui.add_enabled(bild.is_some(), egui::Button::new(tr.t("Aktuelles Bild lesen"))).clicked()
                        && let Some(b) = bild
                    {
                        self.bild = Some((b.rgba.clone(), b.breite, b.hoehe));
                        self.texturen.iter_mut().for_each(|t| *t = None);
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
                for (i, (zeile, erkannt)) in g.zeilen.iter().enumerate() {
                    ui.separator();
                    if let Some(t) = self.textur(ui.ctx(), i) {
                        let groesse = egui::vec2(t.resolution()[0] as f32, t.resolution()[1] as f32);
                        let f = (ui.available_width() / groesse.x).min(2.0);
                        ui.image((t.id(), groesse * f));
                    }
                    ui.label(
                        RichText::new(format!(
                            "{}: {erkannt}   ({})",
                            tr.t("Erkannt"),
                            tr.tn("{n} Zeichen", "{n} Zeichen", zeile.glyphen.len())
                        ))
                        .monospace(),
                    );
                    ui.horizontal(|ui| {
                        let eingabe = &mut self.eingaben[i];
                        ui.add(
                            egui::TextEdit::singleline(eingabe).font(egui::TextStyle::Monospace).desired_width(420.0),
                        );
                        if ui.button(tr.t("Lernen")).clicked() {
                            lernen = Some(i);
                        }
                    });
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
                                && let (Some((_, b, h)), Some(ziel)) = (&self.bild, ordner())
                            {
                                self.lauf = Some(Lauf::starten(
                                    clips.to_vec(),
                                    schriften.fuer(*b, *h),
                                    g.art,
                                    *region,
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
        wunsch
    }

    /// Zeile `i` mit der Eingabe lernen, speichern und das Bild neu lesen.
    fn lernen(&mut self, i: usize, tr: &Uebersetzer, schriften: &mut Schriften, region: &Region) {
        let (Some(g), Some((_, b, h)), Some(eingabe)) = (&self.gelesen, &self.bild, self.eingaben.get(i)) else {
            return;
        };
        let Some((zeile, _)) = g.zeilen.get(i) else { return };
        let n_text = eingabe.chars().filter(|c| !c.is_whitespace()).count();
        if n_text != zeile.glyphen.len() {
            self.meldung = Some((
                tr.tf(
                    "{t} Zeichen eingegeben, {b} im Bild – für Zeichen, die nicht dazugehören, „?“ eingeben.",
                    &[("t", n_text.to_string()), ("b", zeile.glyphen.len().to_string())],
                ),
                true,
            ));
            return;
        }
        let (b, h) = (*b, *h);
        let mut s = schriften.fuer(b, h);
        let neu = s.lernen(zeile, eingabe).unwrap_or(0);
        schriften.setzen(b, h, s);
        self.meldung = Some(match schriften.speichern() {
            Ok(()) => (tr.tn("{n} Muster gelernt", "{n} Muster gelernt", neu), false),
            Err(e) => (e, true),
        });
        self.lesen(schriften, region);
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
        let g = bild_lesen(&lern, b, h, &Schrift::default(), None, &dc_ocr::OCR_REGION);
        assert_eq!(g.zeilen.len(), 2);
        assert!(g.lesung.kmh.is_none(), "ohne Schrift nichts");
        let mut s = Schrift::default();
        s.lernen(&g.zeilen[0].0, "08/01/2022 16:38:13").unwrap();
        s.lernen(&g.zeilen[1].0, "N48200222E009579422 073KM/H").unwrap();
        // anderes Bild, andere Werte
        // (Minuten unter 60 – sonst ist es keine gültige Koordinate)
        let neu = beispiel::bild(&["12/12/2021 09:45:57", "N51234567E007354321 120KM/H"], b, h, 9);
        let g2 = bild_lesen(&neu, b, h, &s, Some(g.art), &dc_ocr::OCR_REGION);
        assert_eq!(g2.lesung.kmh, Some(120.0));
        assert!((g2.lesung.lat.unwrap() - (51.0 + 23.4567 / 60.0)).abs() < 1e-4, "{:?}", g2.lesung);
        assert!((g2.lesung.lon.unwrap() - (7.0 + 35.4321 / 60.0)).abs() < 1e-4, "{:?}", g2.lesung);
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
        std::fs::remove_dir_all(d).unwrap();
        // Region um die Demo-Runde
        let r = region(&dp_bibliothek::demo().fahrten);
        assert!(r.lat_min < 51.5 && r.lat_max > 51.5 && r.lon_min < 7.5 && r.lon_max > 7.5);
        assert_eq!(region(&[]), dc_ocr::OCR_REGION);
    }
}
