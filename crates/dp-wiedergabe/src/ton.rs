//! Ton der Hauptperspektive (Lastenheft L-3): Dekodieren über FFmpeg, Ausgabe über `cpal`.
//!
//! Taktgeber bleibt die [`crate::Uhr`]: Der Ton startet an ihrer Zeit, wird bei Sprüngen neu angesetzt und schweigt
//! bei Pause, bei Tempo ≠ 1× und beim Einzelbild-Schritt. Ein eigener Faden dekodiert voraus (≈ 0,5 s); der
//! Ausgabe-Callback liest aus dem Puffer und richtet sich dabei selbst an der Uhr aus (mit der vom Gerät gemeldeten
//! Verzögerung bis zum Hören): Liegt der Ton zurück, überspringt er Proben, liegt er voraus, kommt erst Stille.

use crate::dekoder::Fehler;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ffmpeg_next as ff;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn f(e: ff::Error) -> Fehler {
    Fehler(e.to_string())
}

/// Ton einer Datei, umgerechnet auf `rate` Hz und `kanaele` Kanäle (f32, verschränkt).
pub struct TonDatei {
    eingabe: ff::format::context::Input,
    dekoder: ff::decoder::Audio,
    umrechner: Option<ff::software::resampling::Context>,
    spur: usize,
    zeitbasis: f64,
    start_s: f64,
    rate: u32,
    kanaele: u16,
    /// Proben vor dieser Zeit (s ab Dateianfang) nach einem Sprung verwerfen.
    ab_s: Option<f64>,
    zu_ende: bool,
}

impl TonDatei {
    /// `Ok(None)`, wenn die Datei keine Tonspur hat.
    pub fn oeffnen(pfad: &Path, rate: u32, kanaele: u16) -> Result<Option<Self>, Fehler> {
        let _ = ff::init();
        let eingabe = ff::format::input(pfad).map_err(|e| Fehler(format!("{}: {e}", pfad.display())))?;
        let Some(strom) = eingabe.streams().best(ff::media::Type::Audio) else { return Ok(None) };
        let spur = strom.index();
        let zeitbasis = f64::from(strom.time_base());
        let start_s =
            if strom.start_time() == ff::ffi::AV_NOPTS_VALUE { 0.0 } else { strom.start_time() as f64 * zeitbasis };
        let ctx = ff::codec::context::Context::from_parameters(strom.parameters()).map_err(f)?;
        let dekoder = ctx.decoder().audio().map_err(f)?;
        Ok(Some(Self {
            eingabe,
            dekoder,
            umrechner: None,
            spur,
            zeitbasis,
            start_s,
            rate,
            kanaele,
            ab_s: None,
            zu_ende: false,
        }))
    }

    /// Zu `t_s` (ab Dateianfang) springen.
    pub fn suchen(&mut self, t_s: f64) -> Result<(), Fehler> {
        let ziel = ((t_s + self.start_s).max(0.0) * 1e6) as i64;
        self.eingabe.seek(ziel, ..ziel).map_err(f)?;
        self.dekoder.flush();
        self.ab_s = Some(t_s);
        self.zu_ende = false;
        Ok(())
    }

    /// Nächster Block: (Zeit des ersten Werts in s ab Dateianfang, Proben verschränkt). `None` am Ende.
    pub fn naechstes(&mut self) -> Result<Option<(f64, Vec<f32>)>, Fehler> {
        let mut rahmen = ff::frame::Audio::empty();
        loop {
            if self.dekoder.receive_frame(&mut rahmen).is_ok() {
                let t = rahmen.pts().map_or(0.0, |p| p as f64 * self.zeitbasis - self.start_s);
                let mut proben = self.umrechnen(&rahmen)?;
                // nach einem Sprung: was vor dem Ziel liegt, verwerfen
                if let Some(ab) = self.ab_s {
                    let weg = (((ab - t) * f64::from(self.rate)).round().max(0.0) as usize) * usize::from(self.kanaele);
                    if weg >= proben.len() {
                        continue;
                    }
                    proben.drain(..weg);
                    self.ab_s = None;
                    return Ok(Some((t.max(ab), proben)));
                }
                return Ok(Some((t, proben)));
            }
            if self.zu_ende {
                return Ok(None);
            }
            match self.eingabe.packets().next() {
                Some((st, pkt)) => {
                    if st.index() == self.spur {
                        let _ = self.dekoder.send_packet(&pkt);
                    }
                }
                None => {
                    let _ = self.dekoder.send_eof();
                    self.zu_ende = true;
                }
            }
        }
    }

    fn umrechnen(&mut self, rahmen: &ff::frame::Audio) -> Result<Vec<f32>, Fehler> {
        if self.umrechner.is_none() {
            self.umrechner = Some(
                ff::software::resampling::Context::get(
                    rahmen.format(),
                    rahmen.channel_layout(),
                    rahmen.rate(),
                    ff::format::Sample::F32(ff::format::sample::Type::Packed),
                    ff::ChannelLayout::default(i32::from(self.kanaele)),
                    self.rate,
                )
                .map_err(f)?,
            );
        }
        // Platz für alle umgerechneten Proben (sonst kürzt ffmpeg-next auf die Eingangslänge und behält den Rest)
        let platz = rahmen.samples() * self.rate as usize / rahmen.rate().max(1) as usize + 256;
        let mut aus = ff::frame::Audio::new(
            ff::format::Sample::F32(ff::format::sample::Type::Packed),
            platz,
            ff::ChannelLayout::default(i32::from(self.kanaele)),
        );
        self.umrechner.as_mut().expect("eben angelegt").run(rahmen, &mut aus).map_err(f)?;
        let n = aus.samples() * usize::from(self.kanaele);
        Ok(aus.data(0)[..n * 4].as_chunks::<4>().0.iter().map(|b| f32::from_ne_bytes(*b)).collect())
    }
}

/// Mehrere Dateien einer Perspektive hintereinander (wie [`crate::Kette`] für das Bild).
struct TonKette {
    teile: Vec<(PathBuf, f64, f64)>,
    rate: u32,
    kanaele: u16,
    aktuell: Option<(usize, TonDatei)>,
}

impl TonKette {
    fn suchen(&mut self, t: f64) {
        self.aktuell = None;
        let Some(i) = self.teile.iter().position(|(_, s, d)| t < s + d) else { return };
        self.oeffnen(i, (t - self.teile[i].1).max(0.0));
    }

    fn oeffnen(&mut self, i: usize, lokal: f64) {
        let (pfad, ..) = &self.teile[i];
        if let Ok(Some(mut d)) = TonDatei::oeffnen(pfad, self.rate, self.kanaele)
            && d.suchen(lokal).is_ok()
        {
            self.aktuell = Some((i, d));
        } else if i + 1 < self.teile.len() {
            self.oeffnen(i + 1, 0.0);
        }
    }

    /// Nächster Block mit Zeit ab Anfang der Kette.
    fn naechstes(&mut self) -> Option<(f64, Vec<f32>)> {
        loop {
            let (i, d) = self.aktuell.as_mut()?;
            let i = *i;
            match d.naechstes() {
                Ok(Some((t, p))) => return Some((t + self.teile[i].1, p)),
                _ if i + 1 < self.teile.len() => self.oeffnen(i + 1, 0.0),
                _ => {
                    self.aktuell = None;
                    return None;
                }
            }
        }
    }
}

/// Gemeinsamer Puffer zwischen Dekoder-Faden und Ausgabe.
#[derive(Default)]
struct Puffer {
    /// Proben (verschränkt); der erste Wert gehört zur Zeit `vorn_t` (s in der Fahrt).
    proben: VecDeque<f32>,
    vorn_t: f64,
    generation: u64,
    /// Zuordnung Uhr ↔ Wanduhr: zur Wandzeit `.1` stand die Uhr auf `.0`. `None` = schweigt.
    start: Option<(f64, Instant)>,
    /// Seit dem Start gelesene Bildpunkte (Proben je Kanal).
    gelesen: u64,
}

/// Kleinere Abweichungen zwischen Ton und Uhr bleiben stehen (s).
const TOLERANZ_S: f64 = 0.02;

impl Puffer {
    /// `n` Bildpunkte ausgeben, deren erster zur Wandzeit `hoerbar` zu hören ist. Vorher an der Uhr ausrichten:
    /// Liegt der Ton zurück (Anlauf nach dem Start, Aussetzer), werden Proben übersprungen; liegt er voraus (das
    /// Gerät holt schneller ab, als es spielt), kommt erst Stille.
    fn lesen(&mut self, rate: u32, kanaele: usize, n: usize, hoerbar: Instant, mut aus: impl FnMut(usize, f32)) {
        let r = f64::from(rate);
        let mut stille = n;
        if let Some((t0, w0)) = self.start {
            let soll =
                if hoerbar >= w0 { t0 + (hoerbar - w0).as_secs_f64() } else { t0 - (w0 - hoerbar).as_secs_f64() };
            let vorhanden = self.proben.len() / kanaele;
            let abw = self.vorn_t - soll;
            stille = 0;
            if vorhanden > 0 && abw < -TOLERANZ_S {
                let weg = ((-abw * r).round() as usize).min(vorhanden);
                self.proben.drain(..weg * kanaele);
                self.vorn_t += weg as f64 / r;
            } else if vorhanden > 0 && abw > TOLERANZ_S {
                stille = ((abw * r).round() as usize).min(n);
            }
        }
        for i in 0..n {
            let leer = i < stille || self.proben.len() < kanaele;
            for k in 0..kanaele {
                let x = if leer { 0.0 } else { self.proben.pop_front().unwrap_or(0.0) };
                aus(i * kanaele + k, x);
            }
            if !leer {
                self.vorn_t += 1.0 / r;
                self.gelesen += 1;
            }
        }
    }
}

enum Befehl {
    Ab { t: f64, generation: u64 },
    Halt,
}

/// Tonausgabe einer Fahrt.
pub struct Ton {
    _strom: cpal::Stream,
    puffer: Arc<Mutex<Puffer>>,
    befehle: Sender<Befehl>,
    #[cfg_attr(not(test), allow(dead_code))]
    rate: u32,
    lautstaerke: Arc<AtomicU32>,
    stumm: Arc<AtomicBool>,
    /// Zuordnung Uhr ↔ Wanduhr des laufenden Abschnitts; `None` = schweigt.
    start: Option<(f64, Instant)>,
}

/// Wie weit der Faden vorausdekodiert (s).
const VORRAT_S: f64 = 0.5;
/// Weicht die Uhr um mehr als das von der erwarteten Zeit ab (Sprung), wird neu angesetzt (s).
const SPRUNG_S: f64 = 0.25;

impl Ton {
    /// Ausgabe für die Dateien `teile` (Pfad, Beginn in der Fahrt, Dauer). Fehler, wenn es kein Ausgabegerät gibt.
    pub fn neu(teile: Vec<(PathBuf, f64, f64)>) -> Result<Self, Fehler> {
        let geraet = cpal::default_host().default_output_device().ok_or_else(|| Fehler("kein Ausgabegerät".into()))?;
        let vorgabe = geraet.default_output_config().map_err(|e| Fehler(e.to_string()))?;
        let format = vorgabe.sample_format();
        let config = vorgabe.config();
        let (rate, kanaele) = (config.sample_rate, config.channels.max(1));
        let puffer: Arc<Mutex<Puffer>> = Arc::default();
        let lautstaerke = Arc::new(AtomicU32::new(0.8f32.to_bits()));
        let stumm = Arc::new(AtomicBool::new(false));
        let (p, l, s) = (puffer.clone(), lautstaerke.clone(), stumm.clone());
        let k = usize::from(kanaele);
        let fuellen = move |info: &cpal::OutputCallbackInfo, n: usize, aus: &mut dyn FnMut(usize, f32)| {
            let v = if s.load(Ordering::Relaxed) { 0.0 } else { f32::from_bits(l.load(Ordering::Relaxed)) };
            let ts = info.timestamp();
            let hoerbar = Instant::now() + ts.playback.duration_since(ts.callback);
            match p.lock() {
                Ok(mut pu) => pu.lesen(rate, k, n / k, hoerbar, |i, x| aus(i, x * v)),
                Err(_) => (0..n).for_each(|i| aus(i, 0.0)),
            }
        };
        let fehler = |e: cpal::Error| eprintln!("Tonausgabe: {e}");
        let strom = match format {
            cpal::SampleFormat::F32 => geraet.build_output_stream(
                config,
                move |d: &mut [f32], info: &cpal::OutputCallbackInfo| {
                    let n = d.len();
                    fuellen(info, n, &mut |i, x| d[i] = x);
                },
                fehler,
                None,
            ),
            cpal::SampleFormat::I16 => geraet.build_output_stream(
                config,
                move |d: &mut [i16], info: &cpal::OutputCallbackInfo| {
                    let n = d.len();
                    fuellen(info, n, &mut |i, x| d[i] = (x.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16);
                },
                fehler,
                None,
            ),
            andere => return Err(Fehler(format!("Probenformat {andere:?} wird nicht unterstützt"))),
        }
        .map_err(|e| Fehler(e.to_string()))?;
        strom.play().map_err(|e| Fehler(e.to_string()))?;
        let (befehle, empfang) = channel();
        let pu = puffer.clone();
        std::thread::Builder::new()
            .name("ton".into())
            .spawn(move || dekodieren(TonKette { teile, rate, kanaele, aktuell: None }, empfang, pu))
            .map_err(|e| Fehler(e.to_string()))?;
        Ok(Self { _strom: strom, puffer, befehle, rate, lautstaerke, stumm, start: None })
    }

    /// Lautstärke 0–1 und Stummschaltung.
    pub fn lautstaerke_setzen(&self, v: f32, stumm: bool) {
        self.lautstaerke.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.stumm.store(stumm, Ordering::Relaxed);
    }

    /// Jedes Bild aufrufen: Uhrzeit `t`, läuft die Wiedergabe, mit welchem Tempo.
    pub fn aktualisieren(&mut self, t: f64, laeuft: bool, tempo: f64) {
        let aktiv = laeuft && (tempo - 1.0).abs() < 0.01;
        let jetzt = Instant::now();
        match (aktiv, self.start) {
            (false, Some(_)) => {
                self.start = None;
                if let Ok(mut p) = self.puffer.lock() {
                    p.start = None;
                    p.proben.clear();
                }
                let _ = self.befehle.send(Befehl::Halt);
            }
            (true, None) => self.starten(t, jetzt),
            (true, Some((t0, w0))) => {
                if (t0 + (jetzt - w0).as_secs_f64() - t).abs() > SPRUNG_S {
                    self.starten(t, jetzt);
                }
            }
            (false, None) => {}
        }
    }

    fn starten(&mut self, t: f64, jetzt: Instant) {
        let generation = match self.puffer.lock() {
            Ok(mut p) => {
                p.generation += 1;
                p.proben.clear();
                p.gelesen = 0;
                p.start = Some((t, jetzt));
                p.generation
            }
            Err(_) => return,
        };
        self.start = Some((t, jetzt));
        let _ = self.befehle.send(Befehl::Ab { t, generation });
    }
}

/// Dekoder-Faden: auf Befehle hören, den Puffer ≈ [`VORRAT_S`] voraus füllen.
fn dekodieren(mut kette: TonKette, befehle: Receiver<Befehl>, puffer: Arc<Mutex<Puffer>>) {
    let vorrat = (VORRAT_S * f64::from(kette.rate)) as usize * usize::from(kette.kanaele);
    let mut generation = None;
    loop {
        // ohne laufenden Abschnitt blockierend warten, sonst nur nachsehen
        let befehl = if generation.is_none() {
            match befehle.recv() {
                Ok(b) => Some(b),
                Err(_) => return,
            }
        } else {
            match befehle.try_recv() {
                Ok(b) => Some(b),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        };
        match befehl {
            Some(Befehl::Halt) => {
                generation = None;
                continue;
            }
            Some(Befehl::Ab { t, generation: g }) => {
                kette.suchen(t);
                generation = Some(g);
            }
            None => {}
        }
        let Some(g) = generation else { continue };
        let voll = puffer.lock().map_or(true, |p| p.generation != g || p.proben.len() >= vorrat);
        if voll {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        match kette.naechstes() {
            Some((t, proben)) => {
                if let Ok(mut p) = puffer.lock()
                    && p.generation == g
                {
                    if p.proben.is_empty() {
                        p.vorn_t = t;
                    }
                    p.proben.extend(proben);
                }
            }
            None => generation = None, // Ende der Fahrt
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn ton_lesen_und_springen() {
        // Testclip mit 440-Hz-Ton erzeugen (braucht das Programm ffmpeg; fehlt es, überspringen)
        let d = std::env::temp_dir().join(format!("dp-ton-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("ton.mp4");
        let ok = Command::new("ffmpeg")
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100"])
            .args(["-t", "2", "-c:a", "aac"])
            .arg(&p)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("ffmpeg fehlt – Tontest übersprungen");
            return;
        }
        let mut t = TonDatei::oeffnen(&p, 48_000, 2).unwrap().expect("Tonspur");
        let mut n = 0;
        let mut energie = 0.0f64;
        while let Some((_, proben)) = t.naechstes().unwrap() {
            n += proben.len();
            energie += proben.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
        }
        let sekunden = n as f64 / 2.0 / 48_000.0;
        assert!((sekunden - 2.0).abs() < 0.1, "{sekunden} s");
        let rms = (energie / n as f64).sqrt();
        assert!(rms > 0.05, "hörbar: {rms}");
        // Sprung: erster Block beginnt am Ziel
        t.suchen(1.0).unwrap();
        let (t0, _) = t.naechstes().unwrap().unwrap();
        assert!((t0 - 1.0).abs() < 0.03, "{t0}");
        // Datei ohne Ton
        let ohne = d.join("ohne.mp4");
        Command::new("ffmpeg")
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=64x64:rate=10", "-t", "1"])
            .arg(&ohne)
            .status()
            .unwrap();
        assert!(TonDatei::oeffnen(&ohne, 48_000, 2).unwrap().is_none());

        // Ausgabe über das Standardgerät (ohne Gerät, z. B. in der CI, überspringen)
        let Ok(mut ton) = Ton::neu(vec![(p.clone(), 0.0, 2.0), (p.clone(), 2.0, 2.0)]) else {
            eprintln!("kein Ausgabegerät – Ausgabetest übersprungen");
            std::fs::remove_dir_all(d).unwrap();
            return;
        };
        let beginn = Instant::now();
        let mut neustarts = 0;
        while beginn.elapsed().as_secs_f64() < 1.5 {
            let t = 1.0 + beginn.elapsed().as_secs_f64();
            let vorher = ton.puffer.lock().unwrap().generation;
            ton.aktualisieren(t, true, 1.0);
            neustarts += usize::from(ton.puffer.lock().unwrap().generation != vorher);
            std::thread::sleep(Duration::from_millis(16));
        }
        // einmal gestartet, danach kein Neuansetzen, über die Dateigrenze bei 2 s hinweg; im Takt der Wanduhr
        // (auch wenn das Gerät schneller abholt, als es spielt)
        assert_eq!(neustarts, 1);
        let gelesen = ton.puffer.lock().unwrap().gelesen as f64 / f64::from(ton.rate);
        assert!((0.8..1.8).contains(&gelesen), "{gelesen} s gelesen");
        // Sprung: neu ansetzen
        ton.aktualisieren(0.2, true, 1.0);
        assert_eq!(ton.puffer.lock().unwrap().start.map(|s| s.0), Some(0.2));
        // Pause: schweigt und leert den Puffer
        ton.aktualisieren(2.5, false, 1.0);
        assert!(ton.puffer.lock().unwrap().start.is_none());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn puffer_richtet_sich_nach_der_uhr() {
        let w0 = Instant::now();
        let mono = |von: f64| Puffer {
            proben: (0..1000).map(|i| i as f32).collect(),
            vorn_t: von,
            start: Some((10.0, w0)),
            ..Default::default()
        };
        // Ton liegt 0,1 s zurück (Anlauf): die ersten 100 Proben fallen weg
        let mut p = mono(9.9);
        let mut aus = [-1.0; 10];
        p.lesen(1000, 1, 10, w0, |i, x| aus[i] = x);
        assert_eq!(aus[0], 100.0);
        assert!((p.vorn_t - 10.01).abs() < 1e-9);
        // Ton liegt 0,005 s voraus: innerhalb der Toleranz, direkt weiter
        let mut p = mono(10.005);
        p.lesen(1000, 1, 10, w0, |i, x| aus[i] = x);
        assert_eq!(aus[0], 0.0);
        assert_eq!(aus[1], 1.0);
        assert_eq!(p.gelesen, 10);
        // Ton liegt 0,05 s voraus (Gerät holt zu früh ab): erst 50 Bildpunkte Stille
        let mut p = mono(10.05);
        let mut aus = [-1.0; 60];
        p.lesen(1000, 1, 60, w0, |i, x| aus[i] = x);
        assert!(aus[..50].iter().all(|x| *x == 0.0));
        assert_eq!(aus[50], 0.0);
        assert_eq!(aus[51], 1.0);
        // Stereo: Bildpunkte bleiben zusammen; ohne Start nur Stille
        let mut p = Puffer { proben: [1.0, 2.0, 3.0, 4.0].into(), vorn_t: 10.0, ..Default::default() };
        let mut aus = [-1.0; 4];
        p.lesen(1000, 2, 2, w0, |i, x| aus[i] = x);
        assert_eq!(aus, [0.0; 4]);
        p.start = Some((10.0, w0));
        p.lesen(1000, 2, 2, w0, |i, x| aus[i] = x);
        assert_eq!(aus, [1.0, 2.0, 3.0, 4.0]);
    }
}
