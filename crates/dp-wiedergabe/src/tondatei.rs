//! Tonspur einer Datei dekodieren und umrechnen (für die Ausgabe in [`crate::ton`] und für Auswertungen).

use crate::dekoder::Fehler;
use ffmpeg_next as ff;
use std::path::Path;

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
