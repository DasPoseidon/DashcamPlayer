//! Wiedergabe einer Fahrt: je Perspektive ein Strom (Kette über ihre Dateien), gemeinsame Uhr, Texturen.

use dc_heuristik::Rolle;
use dp_bibliothek::{Bibliothek, Quelle};
use dp_wiedergabe::{Dekoder, Fehler, Kette, Strom, Testbild, Uhr};
use std::path::PathBuf;
use std::time::Instant;

/// Größte Bildbreite für die Wiedergabe (Proxy-Gedanke: mehrere Perspektiven gleichzeitig flüssig).
#[cfg(feature = "ffmpeg")]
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

fn oeffnen(q: &Quelle, hardware: bool) -> Result<Box<dyn Dekoder>, Fehler> {
    match q {
        Quelle::Testbild { farbe, breite, hoehe, bilder_je_s } => {
            Ok(Box::new(Testbild::neu(*breite, *hoehe, *bilder_je_s, 1e9, *farbe)))
        }
        Quelle::NurTelemetrie(p) => Err(Fehler(format!("{}: nur Telemetrie", p.display()))),
        #[cfg(feature = "ffmpeg")]
        Quelle::Datei(p) => {
            Ok(Box::new(dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen_mit(p, Some(MAX_BREITE), hardware)?))
        }
        #[cfg(not(feature = "ffmpeg"))]
        Quelle::Datei(p) => {
            let _ = hardware;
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
                    let k = Kette::neu(&teile, (b, h, fps), Box::new(move |i| oeffnen(&quellen[i], hardware)));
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

    /// Hat die Fahrt Dateien, aus denen Ton kommen kann?
    pub fn ton_moeglich(&self) -> bool {
        cfg!(feature = "ton") && !self.ton_quellen.is_empty()
    }

    /// Perspektiven, deren Ton wählbar ist, und die gewählte.
    pub fn ton_rollen(&self) -> (Vec<Rolle>, usize) {
        (self.ton_quellen.iter().map(|(r, _)| *r).collect(), self.ton_wahl)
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
            let (t, laeuft, tempo) = (self.zeit(), self.uhr.laeuft(), self.uhr.tempo());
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
                s.suchen(t);
            }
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
            let Some(b) = s.bild_fuer(t) else { continue };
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
