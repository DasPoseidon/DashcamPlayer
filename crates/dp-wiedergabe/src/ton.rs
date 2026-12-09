//! Ton der Hauptperspektive (Lastenheft L-3): Dekodieren über FFmpeg, Ausgabe über `cpal`.
//!
//! Taktgeber bleibt die [`crate::Uhr`]: Der Ton startet an ihrer Zeit, wird bei Sprüngen und Tempowechseln neu
//! angesetzt und schweigt bei Pause und beim Einzelbild-Schritt. Bei Tempo ≠ 1× wird er ohne Änderung der Tonhöhe
//! gedehnt bzw. gestaucht ([`crate::dehnen`]). Ein eigener Faden dekodiert voraus (≈ 0,5 s); der
//! Ausgabe-Callback liest aus dem Puffer und richtet sich dabei selbst an der Uhr aus (mit der vom Gerät gemeldeten
//! Verzögerung bis zum Hören): Liegt der Ton zurück, überspringt er Proben, liegt er voraus, kommt erst Stille.

use crate::dekoder::Fehler;
pub use crate::tondatei::TonDatei;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
struct Puffer {
    /// Proben (verschränkt); der erste Wert gehört zur Zeit `vorn_t` (s in der Fahrt).
    proben: VecDeque<f32>,
    vorn_t: f64,
    generation: u64,
    /// Zuordnung Uhr ↔ Wanduhr: zur Wandzeit `.1` stand die Uhr auf `.0`. `None` = schweigt.
    start: Option<(f64, Instant)>,
    /// Seit dem Start gelesene Bildpunkte (Proben je Kanal).
    gelesen: u64,
    /// Tempo: so viele Sekunden der Fahrt je Sekunde Ausgabe.
    tempo: f64,
}

impl Default for Puffer {
    fn default() -> Self {
        Self { proben: VecDeque::new(), vorn_t: 0.0, generation: 0, start: None, gelesen: 0, tempo: 1.0 }
    }
}

/// Kleinere Abweichungen zwischen Ton und Uhr bleiben stehen (s).
const TOLERANZ_S: f64 = 0.02;

impl Puffer {
    /// `n` Bildpunkte ausgeben, deren erster zur Wandzeit `hoerbar` zu hören ist. Vorher an der Uhr ausrichten:
    /// Liegt der Ton zurück (Anlauf nach dem Start, Aussetzer), werden Proben übersprungen; liegt er voraus (das
    /// Gerät holt schneller ab, als es spielt), kommt erst Stille.
    fn lesen(&mut self, rate: u32, kanaele: usize, n: usize, hoerbar: Instant, mut aus: impl FnMut(usize, f32)) {
        let r = f64::from(rate);
        let tempo = self.tempo;
        let mut stille = n;
        if let Some((t0, w0)) = self.start {
            let soll = if hoerbar >= w0 {
                t0 + (hoerbar - w0).as_secs_f64() * tempo
            } else {
                t0 - (w0 - hoerbar).as_secs_f64() * tempo
            };
            let vorhanden = self.proben.len() / kanaele;
            // Abweichung in Sekunden der Ausgabe
            let abw = (self.vorn_t - soll) / tempo;
            stille = 0;
            if vorhanden > 0 && abw < -TOLERANZ_S {
                let weg = ((-abw * r).round() as usize).min(vorhanden);
                self.proben.drain(..weg * kanaele);
                self.vorn_t += weg as f64 * tempo / r;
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
                self.vorn_t += tempo / r;
                self.gelesen += 1;
            }
        }
    }
}

enum Befehl {
    Ab { t: f64, generation: u64, tempo: f64 },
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
    tempo: f64,
}

/// Wie weit der Faden vorausdekodiert (s).
const VORRAT_S: f64 = 0.5;
/// Weicht die Uhr um mehr als das von der erwarteten Zeit ab (Sprung), wird neu angesetzt (s).
const SPRUNG_S: f64 = 0.25;
/// Bei diesen Tempi gibt es Ton (darüber bzw. darunter schweigt er).
const TEMPO_MIN: f64 = 0.2;
const TEMPO_MAX: f64 = 16.0;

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
        Ok(Self { _strom: strom, puffer, befehle, rate, lautstaerke, stumm, start: None, tempo: 1.0 })
    }

    /// Lautstärke 0–1 und Stummschaltung.
    pub fn lautstaerke_setzen(&self, v: f32, stumm: bool) {
        self.lautstaerke.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.stumm.store(stumm, Ordering::Relaxed);
    }

    /// Jedes Bild aufrufen: Uhrzeit `t`, läuft die Wiedergabe, mit welchem Tempo.
    pub fn aktualisieren(&mut self, t: f64, laeuft: bool, tempo: f64) {
        let aktiv = laeuft && (TEMPO_MIN..=TEMPO_MAX + 1e-9).contains(&tempo);
        // anderes Tempo: neu ansetzen (der Dekoder-Faden dehnt ab dort mit dem neuen Tempo)
        let tempo = if (tempo - 1.0).abs() < 0.01 { 1.0 } else { tempo };
        if aktiv && self.start.is_some() && (tempo - self.tempo).abs() > 1e-9 {
            self.tempo = tempo;
            self.starten(t, Instant::now());
            return;
        }
        self.tempo = tempo;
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
                if (t0 + (jetzt - w0).as_secs_f64() * tempo - t).abs() > SPRUNG_S * tempo.max(1.0) {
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
                p.tempo = self.tempo;
                p.generation
            }
            Err(_) => return,
        };
        self.start = Some((t, jetzt));
        let _ = self.befehle.send(Befehl::Ab { t, generation, tempo: self.tempo });
    }
}

/// Dekoder-Faden: auf Befehle hören, den Puffer ≈ [`VORRAT_S`] voraus füllen.
fn dekodieren(mut kette: TonKette, befehle: Receiver<Befehl>, puffer: Arc<Mutex<Puffer>>) {
    let vorrat = (VORRAT_S * f64::from(kette.rate)) as usize * usize::from(kette.kanaele);
    let mut generation = None;
    let k = usize::from(kette.kanaele);
    let r = f64::from(kette.rate);
    // Dehnung des laufenden Abschnitts; Zeit (Fahrt) des ersten Ausgabe-Bildpunkts und Zahl der ausgegebenen
    let mut dehner = crate::dehnen::Dehner::neu(1.0, kette.rate, k);
    let mut basis: Option<f64> = None;
    let mut ausgegeben = 0u64;
    let mut tempo = 1.0;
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
            Some(Befehl::Ab { t, generation: g, tempo: neu }) => {
                kette.suchen(t);
                generation = Some(g);
                tempo = neu;
                dehner = crate::dehnen::Dehner::neu(tempo, kette.rate, k);
                basis = None;
                ausgegeben = 0;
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
                let t0 = *basis.get_or_insert(t);
                dehner.hinein(&proben);
                let aus = dehner.heraus();
                if let Ok(mut p) = puffer.lock()
                    && p.generation == g
                {
                    if p.proben.is_empty() {
                        p.vorn_t = t0 + ausgegeben as f64 * tempo / r;
                    }
                    p.proben.extend(aus.iter());
                }
                ausgegeben += (aus.len() / k) as u64;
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
        // Datei schließen – Windows löscht keine offenen Dateien
        drop(t);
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
        drop(ton);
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
        // Tempo 2: 0,1 s Ausgabe zurück = 0,2 s der Fahrt; jeder Bildpunkt rückt die Fahrtzeit um 2/1000 s vor
        let mut p = Puffer { tempo: 2.0, ..mono(9.8) };
        let mut aus = [-1.0; 10];
        p.lesen(1000, 1, 10, w0, |i, x| aus[i] = x);
        assert_eq!(aus[0], 100.0);
        assert!((p.vorn_t - 10.02).abs() < 1e-9, "{}", p.vorn_t);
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
