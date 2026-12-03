//! Wiedergabe einer Fahrt: je Perspektive ein Strom (Kette über ihre Dateien), gemeinsame Uhr, Texturen.

use dc_heuristik::Rolle;
use dp_bibliothek::{Bibliothek, Quelle};
use dp_wiedergabe::{Dekoder, Fehler, Kette, Strom, Testbild, Uhr};
use std::path::PathBuf;
use std::time::Instant;

/// Größte Bildbreite für die Wiedergabe (Proxy-Gedanke: mehrere Perspektiven gleichzeitig flüssig).
pub const MAX_BREITE: u32 = 1280;

pub struct Perspektive {
    pub rolle: Rolle,
    pub strom: Result<Strom, Fehler>,
    pub textur: Option<egui::TextureHandle>,
    pub gezeigt: f64,
    pub seitenverhaeltnis: f32,
    /// Zuletzt gezeigtes Bild (für Standbilder).
    pub letztes: Option<dp_wiedergabe::Bild>,
    /// Zoom im Bild (1 = ganz) und Verschiebung des Bildmittelpunkts in Bildschirmpunkten.
    pub zoom: f32,
    pub versatz: egui::Vec2,
    /// Zeitversatz (s, L-3.9): gezeigt wird das Bild zur Uhrzeit minus diesem Wert.
    pub zeitversatz: f64,
}

pub struct Wiedergabe {
    pub fahrt: usize,
    pub uhr: Uhr,
    beginn: Instant,
    pub perspektiven: Vec<Perspektive>,
    /// Perspektiven mit Dateien, aus denen Ton kommen kann: Rolle und Dateien (Pfad, Beginn, Dauer).
    ton_quellen: Vec<(Rolle, TonDateien)>,
    /// Welche davon zu hören ist (L-3.7; Standard: Front, sonst die erste).
    ton_wahl: usize,
    ton: Ton,
}

/// Dateien einer Perspektive für den Ton: Pfad, Beginn in der Fahrt, Dauer.
type TonDateien = Vec<(PathBuf, f64, f64)>;

/// Zustand der Tonausgabe (L-3).
enum Ton {
    Aus,
    #[cfg(feature = "ton")]
    An(dp_wiedergabe::ton::Ton),
    /// Kein Ausgabegerät o. Ä. – nicht bei jedem Bild neu versuchen.
    #[cfg_attr(not(feature = "ton"), allow(dead_code))]
    Fehler(String),
}

/// Dekoder für eine Quelle; Bilder höchstens `max_breite` breit (ohne FFmpeg ungenutzt).
pub fn oeffnen(q: &Quelle, hardware: bool, max_breite: u32) -> Result<Box<dyn Dekoder>, Fehler> {
    match q {
        Quelle::Testbild { farbe, breite, hoehe, bilder_je_s } => {
            Ok(Box::new(Testbild::neu(*breite, *hoehe, *bilder_je_s, 1e9, *farbe)))
        }
        Quelle::NurTelemetrie(p) => Err(Fehler(format!("{}: nur Telemetrie", p.display()))),
        #[cfg(feature = "ffmpeg")]
        Quelle::Datei(p) => {
            Ok(Box::new(dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen_mit(p, Some(max_breite), hardware)?))
        }
        #[cfg(not(feature = "ffmpeg"))]
        Quelle::Datei(p) => {
            let _ = (hardware, max_breite);
            Err(Fehler(format!("{}: ohne FFmpeg gebaut", p.display())))
        }
    }
}

impl Wiedergabe {
    /// `hardware`: Hardware-Dekodierung versuchen (Rückfall auf Software ohne passendes Gerät).
    pub fn neu(bib: &Bibliothek, fahrt: usize, hardware: bool) -> Self {
        let f = &bib.fahrten[fahrt];
        let mut ton_quellen: Vec<(Rolle, TonDateien)> = Vec::new();
        let perspektiven = f
            .spuren
            .iter()
            .filter_map(|s| {
                // Teile ohne Video (nur Telemetrie) sind für die Wiedergabe Lücken
                let mit_video: Vec<&dp_bibliothek::Teil> = s.teile.iter().filter(|t| !t.nur_telemetrie).collect();
                let erster = mit_video.first()?;
                let dateien: Vec<(PathBuf, f64, f64)> = mit_video
                    .iter()
                    .filter_map(|t| match &bib.clips[t.clip].quelle {
                        Quelle::Datei(p) => Some((p.clone(), t.start_s, t.dauer_s)),
                        _ => None,
                    })
                    .collect();
                if !dateien.is_empty() {
                    ton_quellen.push((s.rolle, dateien));
                }
                let teile: Vec<(f64, f64)> = mit_video.iter().map(|t| (t.start_s, t.dauer_s)).collect();
                let quellen: Vec<Quelle> = mit_video.iter().map(|t| bib.clips[t.clip].quelle.clone()).collect();
                let a = &bib.clips[erster.clip].analyse;
                let (b, h) = (u32::from(a.breite).max(2), u32::from(a.hoehe).max(2));
                let fps = a.bilder_je_s.unwrap_or(30.0);
                let strom = Strom::starten(move || {
                    let k =
                        Kette::neu(&teile, (b, h, fps), Box::new(move |i| oeffnen(&quellen[i], hardware, MAX_BREITE)));
                    Ok(Box::new(k) as Box<dyn Dekoder>)
                });
                Some(Perspektive {
                    rolle: s.rolle,
                    strom,
                    textur: None,
                    gezeigt: -1.0,
                    // ohne Medieninfo: 16:9, das übliche Format von Dashcams
                    seitenverhaeltnis: if a.breite > 0 && a.hoehe > 0 { b as f32 / h as f32 } else { 16.0 / 9.0 },
                    letztes: None,
                    zoom: 1.0,
                    versatz: egui::Vec2::ZERO,
                    zeitversatz: 0.0,
                })
            })
            .collect();
        let ton_wahl = ton_quellen.iter().position(|(r, _)| *r == Rolle::Front).unwrap_or(0);
        Self {
            fahrt,
            uhr: Uhr::neu(f.dauer_s),
            beginn: Instant::now(),
            perspektiven,
            ton_quellen,
            ton_wahl,
            ton: Ton::Aus,
        }
    }

    /// Hat die Fahrt Dateien, aus denen Ton kommen kann (und ist die Ausgabe eingebaut)?
    pub fn ton_moeglich(&self) -> bool {
        cfg!(feature = "ton") && !self.ton_quellen.is_empty()
    }

    /// Perspektiven, deren Ton wählbar ist, und die gewählte.
    pub fn ton_rollen(&self) -> (Vec<Rolle>, usize) {
        (self.ton_quellen.iter().map(|(r, _)| *r).collect(), self.ton_wahl)
    }

    /// Dateien (Pfad, Beginn in der Fahrt) der Perspektive, deren Ton gewählt ist.
    pub fn ton_dateien(&self) -> Vec<(PathBuf, f64)> {
        self.ton_quellen
            .get(self.ton_wahl)
            .map(|(_, d)| d.iter().map(|(p, s, _)| (p.clone(), *s)).collect())
            .unwrap_or_default()
    }

    /// Ton einer anderen Perspektive hören.
    pub fn ton_waehlen(&mut self, i: usize) {
        if i < self.ton_quellen.len() && i != self.ton_wahl {
            self.ton_wahl = i;
            self.ton = Ton::Aus;
        }
    }

    /// Warum kein Ton läuft (z. B. kein Ausgabegerät).
    pub fn ton_fehler(&self) -> Option<&str> {
        match &self.ton {
            Ton::Fehler(e) => Some(e),
            _ => None,
        }
    }

    /// Jedes Bild aufrufen: Ton ein/aus, Lautstärke 0–1. Aus gibt das Ausgabegerät frei.
    pub fn ton_aktualisieren(&mut self, an: bool, lautstaerke: f32) {
        if !an || !self.ton_moeglich() {
            self.ton = Ton::Aus;
            return;
        }
        #[cfg(feature = "ton")]
        {
            if matches!(self.ton, Ton::Aus) {
                self.ton = match dp_wiedergabe::ton::Ton::neu(self.ton_quellen[self.ton_wahl].1.clone()) {
                    Ok(t) => Ton::An(t),
                    Err(e) => Ton::Fehler(e.0),
                };
            }
            // Zeitversatz der Perspektive, deren Ton läuft
            let rolle = self.ton_quellen[self.ton_wahl].0;
            let zv = self.perspektiven.iter().find(|p| p.rolle == rolle).map_or(0.0, |p| p.zeitversatz);
            let (t, laeuft, tempo) = (self.zeit() - zv, self.uhr.laeuft(), self.uhr.tempo());
            if let Ton::An(ton) = &mut self.ton {
                ton.lautstaerke_setzen(lautstaerke, false);
                ton.aktualisieren(t, laeuft, tempo);
            }
        }
        #[cfg(not(feature = "ton"))]
        let _ = lautstaerke;
    }

    pub fn wand(&self) -> f64 {
        self.beginn.elapsed().as_secs_f64()
    }

    pub fn zeit(&self) -> f64 {
        self.uhr.zeit(self.wand())
    }

    pub fn umschalten(&mut self) {
        let w = self.wand();
        self.uhr.umschalten(w);
    }

    pub fn suchen(&mut self, t: f64) {
        let w = self.wand();
        self.uhr.suchen(t, w);
        for p in &mut self.perspektiven {
            if let Ok(s) = &mut p.strom {
                s.suchen((t - p.zeitversatz).max(0.0));
            }
        }
    }

    /// Zeitversatz je Perspektive aus den Einstellungen (je Rolle); bei Änderung neu ansetzen.
    pub fn zeitversatz_setzen(
        &mut self,
        ausrichtung: &std::collections::BTreeMap<String, crate::ansicht::Ausrichtung>,
    ) {
        let mut geaendert = false;
        for p in &mut self.perspektiven {
            let v = ausrichtung.get(p.rolle.name()).map_or(0.0, |a| f64::from(a.versatz_ms) / 1000.0);
            if (v - p.zeitversatz).abs() > 1e-9 {
                p.zeitversatz = v;
                geaendert = true;
            }
        }
        if geaendert {
            let t = self.zeit();
            self.suchen(t);
        }
    }

    pub fn tempo(&mut self, tempo: f64) {
        let w = self.wand();
        self.uhr.tempo_setzen(tempo, w);
    }

    /// Bild zurück/vor (anhalten, dann um eine Bilddauer springen).
    pub fn bild(&mut self, schritte: f64) {
        let w = self.wand();
        self.uhr.anhalten(w);
        let fps = self
            .perspektiven
            .iter()
            .filter_map(|p| p.strom.as_ref().ok())
            .map(|s| s.info().bilder_je_s)
            .fold(30.0, f64::max);
        let t = (self.zeit() + schritte / fps).max(0.0);
        self.suchen(t);
    }

    /// Texturen auf den Stand der Uhr bringen.
    pub fn aktualisieren(&mut self, ctx: &egui::Context) {
        let t = self.zeit();
        self.aktualisieren_bei(ctx, t);
    }

    /// Texturen für die Zeit `t` statt der eigenen Uhr (z. B. die zweite Fahrt eines Vergleichs).
    pub fn aktualisieren_bei(&mut self, ctx: &egui::Context, t: f64) {
        for p in &mut self.perspektiven {
            let Ok(s) = &mut p.strom else { continue };
            let Some(b) = s.bild_fuer(t - p.zeitversatz) else { continue };
            if (b.zeit_s - p.gezeigt).abs() < 1e-9 {
                continue;
            }
            p.gezeigt = b.zeit_s;
            p.letztes = Some(b.clone());
            p.seitenverhaeltnis = b.breite as f32 / b.hoehe as f32;
            let bild = egui::ColorImage::from_rgba_unmultiplied([b.breite as usize, b.hoehe as usize], &b.rgba);
            match &mut p.textur {
                Some(tx) => tx.set(bild, egui::TextureOptions::LINEAR),
                None => {
                    p.textur =
                        Some(ctx.load_texture(format!("perspektive-{:?}", p.rolle), bild, egui::TextureOptions::LINEAR))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansicht::Ausrichtung;
    use std::collections::BTreeMap;

    /// Bis der Dekoder-Faden das Bild zu `t` geliefert hat, aktualisieren.
    fn warten(w: &mut Wiedergabe, ctx: &egui::Context, t: f64) {
        let beginn = Instant::now();
        while beginn.elapsed().as_secs() < 5 {
            w.aktualisieren_bei(ctx, t);
            // erst fertig, wenn jede Perspektive das Bild zu ihrer Zeit zeigt (vorher steht noch das alte)
            if w.perspektiven.iter().all(|p| (p.gezeigt - (t - p.zeitversatz)).abs() < 0.1) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn zeitversatz_je_perspektive() {
        let bib = dp_bibliothek::demo();
        let fahrt =
            (0..bib.fahrten.len()).find(|i| bib.fahrten[*i].spuren.len() > 1).expect("Demo mit mehreren Perspektiven");
        let mut w = Wiedergabe::neu(&bib, fahrt, false);
        let ctx = egui::Context::default();
        let rolle = w.perspektiven[0].rolle;
        let mut a = BTreeMap::new();
        a.insert(rolle.name().to_owned(), Ausrichtung { versatz_ms: 2000, ..Default::default() });
        w.zeitversatz_setzen(&a);
        w.suchen(10.0);
        warten(&mut w, &ctx, 10.0);
        // erste Perspektive zeigt das Bild von 8 s, die übrigen das von 10 s
        assert!((w.perspektiven[0].gezeigt - 8.0).abs() < 0.1, "{}", w.perspektiven[0].gezeigt);
        for p in &w.perspektiven[1..] {
            assert!((p.gezeigt - 10.0).abs() < 0.1, "{:?}: {}", p.rolle, p.gezeigt);
        }
        // zurück auf 0: wieder gleichauf (setzt neu an)
        w.zeitversatz_setzen(&BTreeMap::new());
        let t = w.zeit();
        warten(&mut w, &ctx, t);
        let (a0, a1) = (w.perspektiven[0].gezeigt, w.perspektiven[1].gezeigt);
        assert!((a0 - a1).abs() < 0.1, "{a0} {a1} t={t}");
        // Texturen des Tests verwerfen (egui verlangt, dass die Änderungen abgeholt werden)
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
    }
}
