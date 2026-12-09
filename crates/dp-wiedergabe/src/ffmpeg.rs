//! Dekoder über die FFmpeg-Bibliotheken (libavformat/libavcodec/libswscale).
//!
//! Auf Wunsch mit Hardware-Dekodierung (VA-API/CUDA unter Linux, D3D11VA/DXVA2 unter Windows, VideoToolbox unter
//! macOS): Die Bilder werden dann aus dem Grafikspeicher geholt (meist NV12) und wie sonst in RGBA umgerechnet.
//! Gibt es kein passendes Gerät, wird in Software dekodiert; scheitert die Hardware erst beim Dekodieren, meldet der
//! Dekoder einen Fehler (Einstellung „Hardware-Dekodierung“ abschalten). Zero-Copy auf die GPU folgt später. Ausgabe auf Wunsch
//! verkleinert (`max_breite` – entspricht einer Proxy-Wiedergabe).

use crate::dekoder::{Bild, Dekoder, Fehler, StromInfo};
use crate::roh;
use ffmpeg_next as ff;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Once};

fn f(e: ff::Error) -> Fehler {
    Fehler(e.to_string())
}

static INIT: Once = Once::new();

/// Videodatei über FFmpeg.
pub struct FfmpegDekoder {
    eingabe: ff::format::context::Input,
    dekoder: ff::decoder::Video,
    /// Wird beim ersten Bild angelegt – erst dann ist das tatsächliche Pixelformat bekannt.
    skalierer: Option<ff::software::scaling::Context>,
    /// Gerät der Hardware-Dekodierung; muss den Dekoder überleben.
    geraet: Option<roh::Geraet>,
    /// Kamen die Bilder tatsächlich aus der Hardware? (`None` bis zum ersten Bild) – libav dekodiert in Software
    /// weiter, wenn sich das Gerät zwar anlegen, aber nicht für diesen Strom einrichten lässt.
    hw_bilder: Option<bool>,
    spur: usize,
    zeitbasis: f64,
    start_s: f64,
    info: StromInfo,
    ausstehend: VecDeque<Bild>,
    ziel_s: Option<f64>,
    eingabe_zu_ende: bool,
    dekoder_zu_ende: bool,
}

impl FfmpegDekoder {
    /// Öffnet eine Datei (Software-Dekodierung). `max_breite` verkleinert die Ausgabe (Seitenverhältnis bleibt,
    /// gerade Maße).
    pub fn oeffnen(pfad: &Path, max_breite: Option<u32>) -> Result<Self, Fehler> {
        Self::oeffnen_mit(pfad, max_breite, false)
    }

    /// Wie [`Self::oeffnen`], mit `hardware` zuerst über die Grafikhardware.
    pub fn oeffnen_mit(pfad: &Path, max_breite: Option<u32>, hardware: bool) -> Result<Self, Fehler> {
        Self::oeffnen_schnell(pfad, max_breite, hardware, false)
    }

    /// Wie [`Self::oeffnen_mit`]; `schnell` lässt beim Software-Dekodieren den Deblocking-Filter weg (wie
    /// `ffplay -skiploop`): spürbar weniger Rechenzeit, dafür leichte Blockkanten – nur für klein gezeigte Bilder.
    pub fn oeffnen_schnell(
        pfad: &Path,
        max_breite: Option<u32>,
        hardware: bool,
        schnell: bool,
    ) -> Result<Self, Fehler> {
        INIT.call_once(|| {
            let _ = ff::init();
            ff::util::log::set_level(ff::util::log::Level::Error);
        });
        let eingabe = ff::format::input(pfad).map_err(|e| Fehler(format!("{}: {e}", pfad.display())))?;
        let strom = eingabe.streams().best(ff::media::Type::Video).ok_or_else(|| Fehler("keine Videospur".into()))?;
        let spur = strom.index();
        let zeitbasis = f64::from(strom.time_base());
        let start_s =
            if strom.start_time() == ff::ffi::AV_NOPTS_VALUE { 0.0 } else { strom.start_time() as f64 * zeitbasis };
        let dauer_s = if strom.duration() > 0 {
            strom.duration() as f64 * zeitbasis
        } else {
            eingabe.duration() as f64 / f64::from(ff::ffi::AV_TIME_BASE)
        };
        let rate = strom.avg_frame_rate();
        let bilder_je_s = if rate.denominator() > 0 && rate.numerator() > 0 { f64::from(rate) } else { 30.0 };
        let mut kontext = ff::codec::context::Context::from_parameters(strom.parameters()).map_err(f)?;
        let geraet = if hardware { roh::geraet_fuer(strom.parameters().id()) } else { None };
        if let Some(g) = &geraet {
            roh::anhaengen(&mut kontext, g);
        } else {
            kontext.set_threading(ff::threading::Config { kind: ff::threading::Type::Frame, count: 0 });
        }
        let mut dekoder = kontext.decoder().video().map_err(f)?;
        if schnell && geraet.is_none() {
            dekoder.skip_loop_filter(ff::codec::discard::Discard::All);
        }
        let (b, h) = (dekoder.width(), dekoder.height());
        let (zb, zh) = match max_breite {
            Some(m) if m < b && m > 0 => (m & !1, ((u64::from(h) * u64::from(m) / u64::from(b)) as u32).max(2) & !1),
            _ => (b, h),
        };
        Ok(Self {
            eingabe,
            dekoder,
            skalierer: None,
            geraet,
            hw_bilder: None,
            spur,
            zeitbasis,
            start_s,
            info: StromInfo { dauer_s, breite: zb, hoehe: zh, bilder_je_s },
            ausstehend: VecDeque::new(),
            ziel_s: None,
            eingabe_zu_ende: false,
            dekoder_zu_ende: false,
        })
    }

    fn bilder_abholen(&mut self) -> Result<(), Fehler> {
        let mut roh = ff::util::frame::Video::empty();
        loop {
            match self.dekoder.receive_frame(&mut roh) {
                Ok(()) => {}
                Err(ff::Error::Eof) => {
                    self.dekoder_zu_ende = true;
                    return Ok(());
                }
                Err(_) => return Ok(()), // EAGAIN: mehr Pakete nötig
            }
            let Some(ts) = roh.timestamp().or(roh.pts()) else { continue };
            let zeit_s = ts as f64 * self.zeitbasis - self.start_s;
            if self.ziel_s.is_some_and(|z| zeit_s + 0.5 / self.info.bilder_je_s < z) {
                continue; // nach dem Sprung: Bilder vor dem Ziel nur dekodieren, nicht ausgeben
            }
            self.ziel_s = None;
            // Aus dem Grafikspeicher holen
            let mut geladen = ff::util::frame::Video::empty();
            let aus_hardware = roh::ist_hardware_bild(&roh);
            self.hw_bilder.get_or_insert(aus_hardware);
            let quelle = if aus_hardware {
                roh::herunterladen(&roh, &mut geladen).map_err(|e| Fehler(format!("Hardware-Dekodierung: {e}")))?;
                &geladen
            } else {
                &roh
            };
            if self.skalierer.is_none() {
                self.skalierer = Some(
                    ff::software::scaling::Context::get(
                        quelle.format(),
                        quelle.width(),
                        quelle.height(),
                        ff::format::Pixel::RGBA,
                        self.info.breite,
                        self.info.hoehe,
                        ff::software::scaling::Flags::BILINEAR,
                    )
                    .map_err(f)?,
                );
            }
            let mut rgba = ff::util::frame::Video::empty();
            self.skalierer.as_mut().expect("angelegt").run(quelle, &mut rgba).map_err(f)?;
            let (b, h) = (self.info.breite as usize, self.info.hoehe as usize);
            let zeile = rgba.stride(0);
            let daten = rgba.data(0);
            let mut px = Vec::with_capacity(b * h * 4);
            for y in 0..h {
                px.extend_from_slice(&daten[y * zeile..y * zeile + b * 4]);
            }
            self.ausstehend.push_back(Bild { zeit_s, breite: b as u32, hoehe: h as u32, rgba: Arc::new(px) });
        }
    }
}

impl Dekoder for FfmpegDekoder {
    fn info(&self) -> StromInfo {
        self.info
    }

    fn art(&self) -> &'static str {
        match (&self.geraet, self.hw_bilder) {
            (Some(g), None | Some(true)) => g.name,
            _ => "software",
        }
    }

    fn suchen(&mut self, t_s: f64) -> Result<(), Fehler> {
        let ziel = ((t_s + self.start_s) * f64::from(ff::ffi::AV_TIME_BASE)) as i64;
        self.eingabe.seek(ziel, ..ziel).map_err(f)?;
        self.dekoder.flush();
        self.ausstehend.clear();
        self.ziel_s = Some(t_s);
        self.eingabe_zu_ende = false;
        self.dekoder_zu_ende = false;
        Ok(())
    }

    fn naechstes(&mut self) -> Result<Option<Bild>, Fehler> {
        loop {
            if let Some(b) = self.ausstehend.pop_front() {
                return Ok(Some(b));
            }
            if self.dekoder_zu_ende {
                return Ok(None);
            }
            if self.eingabe_zu_ende {
                self.bilder_abholen()?;
                if self.ausstehend.is_empty() && !self.dekoder_zu_ende {
                    self.dekoder_zu_ende = true;
                }
                continue;
            }
            let mut paket = ff::Packet::empty();
            match paket.read(&mut self.eingabe) {
                Ok(()) => {
                    if paket.stream() == self.spur {
                        self.dekoder.send_packet(&paket).map_err(f)?;
                        self.bilder_abholen()?;
                    }
                }
                Err(ff::Error::Eof) => {
                    self.eingabe_zu_ende = true;
                    self.dekoder.send_eof().map_err(f)?;
                }
                Err(e) => return Err(f(e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn testdatei() -> std::path::PathBuf {
        std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdaten/tesla_h264.mp4"))
    }

    #[test]
    fn dekodiert_alle_bilder_und_springt() {
        let mut d = FfmpegDekoder::oeffnen(&testdatei(), Some(80)).unwrap();
        let i = d.info();
        assert_eq!((i.breite, i.hoehe), (80, 60));
        assert!((i.bilder_je_s - 36.0).abs() < 0.01);
        let mut n = 0;
        while let Some(b) = d.naechstes().unwrap() {
            assert_eq!(b.rgba.len(), 80 * 60 * 4);
            n += 1;
        }
        assert_eq!(n, 108);
        d.suchen(2.0).unwrap();
        let b = d.naechstes().unwrap().unwrap();
        assert!((b.zeit_s - 2.0).abs() < 0.03, "{}", b.zeit_s);
        assert_eq!(d.art(), "software");
    }

    /// Mit Hardware-Wunsch: ohne passende Hardware (z. B. in der CI) wird in Software dekodiert; mit Hardware
    /// müssen dieselben Bilder herauskommen.
    #[test]
    fn hardware_wunsch_liefert_bilder() {
        let mut d = FfmpegDekoder::oeffnen_mit(&testdatei(), Some(80), true).unwrap();
        let mut n = 0;
        while let Some(b) = d.naechstes().unwrap() {
            assert_eq!(b.rgba.len(), 80 * 60 * 4);
            n += 1;
        }
        assert_eq!(n, 108, "Dekodierung über {}", d.art());
        eprintln!("Dekodierung: {}", d.art());
    }

    /// Ohne Deblocking-Filter: alle Bilder kommen, sie weichen nur leicht vom vollständig dekodierten ab.
    #[test]
    fn schnell_ohne_schleifenfilter() {
        let mut voll = FfmpegDekoder::oeffnen(&testdatei(), Some(80)).unwrap();
        let mut schnell = FfmpegDekoder::oeffnen_schnell(&testdatei(), Some(80), false, true).unwrap();
        let mut n = 0;
        while let (Some(a), Some(b)) = (voll.naechstes().unwrap(), schnell.naechstes().unwrap()) {
            assert!((a.zeit_s - b.zeit_s).abs() < 1e-9);
            let abw: u64 = a.rgba.iter().zip(b.rgba.iter()).map(|(x, y)| u64::from(x.abs_diff(*y))).sum();
            assert!(abw / (a.rgba.len() as u64) < 8, "mittlere Abweichung {}", abw / a.rgba.len() as u64);
            n += 1;
        }
        assert_eq!(n, 108);
    }
}
