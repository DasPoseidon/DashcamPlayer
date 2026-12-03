//! Bilder der Leinwand kodieren und als MP4 schreiben. Der Kodierer wird der Reihe nach gesucht: H.264 in Software
//! (libx264), dann die H.264-Kodierer der Grafikkarten bzw. des Systems, zuletzt das immer vorhandene MPEG-4 Part 2.

use crate::Fehler;
use crate::leinwand::Leinwand;
use ff::format::Pixel;
use ffmpeg_next as ff;
use std::path::Path;

/// Kodierer in der Reihenfolge, in der sie versucht werden.
pub const KANDIDATEN: &[&str] =
    &["libx264", "h264_nvenc", "h264_amf", "h264_qsv", "h264_mf", "h264_videotoolbox", "libopenh264", "mpeg4"];

/// Abtastrate und Kanäle der Tonspur.
pub const TON_RATE: u32 = 48_000;
pub const TON_KANAELE: u16 = 2;

/// AAC-Tonspur des Kodierers.
struct TonSpur {
    enc: ff::encoder::Audio,
    strom: usize,
    /// Noch nicht kodierte Proben (verschränkt).
    puffer: Vec<f32>,
    pts: i64,
    /// Proben je Rahmen (je Kanal).
    groesse: usize,
}

fn ton_anlegen(aus: &mut ff::format::context::Output, global: bool) -> Result<TonSpur, Fehler> {
    let codec = ff::encoder::find(ff::codec::Id::AAC).ok_or_else(|| Fehler("kein AAC-Kodierer".into()))?;
    let mut ctx = ff::codec::context::Context::new_with_codec(codec).encoder().audio().map_err(fehler("Ton"))?;
    ctx.set_rate(TON_RATE as i32);
    ctx.set_channel_layout(ff::ChannelLayout::default(i32::from(TON_KANAELE)));
    ctx.set_format(ff::format::Sample::F32(ff::format::sample::Type::Planar));
    ctx.set_bit_rate(160_000);
    ctx.set_time_base((1, TON_RATE as i32));
    if global {
        ctx.set_flags(ff::codec::Flags::GLOBAL_HEADER);
    }
    let enc = ctx.open_as(codec).map_err(fehler("Ton"))?;
    let mut strom = aus.add_stream(codec).map_err(fehler("Tonspur"))?;
    strom.set_parameters(&enc);
    strom.set_time_base((1, TON_RATE as i32));
    let groesse = match enc.frame_size() {
        0 => 1024,
        n => n as usize,
    };
    Ok(TonSpur { strom: strom.index(), enc, puffer: Vec::new(), pts: 0, groesse })
}

fn fehler(was: &str) -> impl Fn(ff::Error) -> Fehler + '_ {
    move |e| Fehler(format!("{was}: {e}"))
}

/// Schreibt eine MP4-Datei Bild für Bild.
pub struct Kodierer {
    aus: ff::format::context::Output,
    enc: ff::encoder::Video,
    skalierer: ff::software::scaling::Context,
    rgba: ff::frame::Video,
    yuv: ff::frame::Video,
    strom: usize,
    zeitbasis: ff::Rational,
    nr: i64,
    naechster_pts: i64,
    ton: Option<TonSpur>,
    name: &'static str,
}

impl Kodierer {
    /// Datei `pfad` (MP4) anlegen. `qualitaet` 0–100 (höher = größere Datei, weniger Artefakte).
    pub fn neu(pfad: &Path, breite: u32, hoehe: u32, bilder_je_s: f64, qualitaet: u8) -> Result<Self, Fehler> {
        Self::neu_mit(pfad, breite, hoehe, bilder_je_s, qualitaet, KANDIDATEN, false)
    }

    /// Wie [`Kodierer::neu`], dazu eine AAC-Tonspur (48 kHz, Stereo), gefüllt über [`Kodierer::ton`].
    pub fn mit_ton(pfad: &Path, breite: u32, hoehe: u32, bilder_je_s: f64, qualitaet: u8) -> Result<Self, Fehler> {
        Self::neu_mit(pfad, breite, hoehe, bilder_je_s, qualitaet, KANDIDATEN, true)
    }

    /// Wie [`Kodierer::neu`], aber nur mit den genannten Kodierern (in dieser Reihenfolge).
    pub fn neu_mit(
        pfad: &Path,
        breite: u32,
        hoehe: u32,
        bilder_je_s: f64,
        qualitaet: u8,
        kandidaten: &[&'static str],
        mit_ton: bool,
    ) -> Result<Self, Fehler> {
        ff::init().map_err(fehler("FFmpeg"))?;
        ff::util::log::set_level(ff::util::log::Level::Error);
        let mut aus = ff::format::output_as(&pfad, "mp4").map_err(fehler("Ausgabedatei"))?;
        let global = aus.format().flags().contains(ff::format::Flags::GLOBAL_HEADER);
        let rate = ff::Rational::from(bilder_je_s.clamp(1.0, 240.0));
        let zeitbasis = rate.invert();
        let q = f64::from(qualitaet.min(100)) / 100.0;
        for &name in kandidaten {
            let Some(codec) = ff::encoder::find_by_name(name) else { continue };
            let Ok(v) = codec.video() else { continue };
            let formate: Vec<Pixel> = v.formats().map(|f| f.collect()).unwrap_or_default();
            let format = if formate.is_empty() || formate.contains(&Pixel::YUV420P) {
                Pixel::YUV420P
            } else if formate.contains(&Pixel::NV12) {
                Pixel::NV12
            } else {
                continue;
            };
            let Ok(mut ctx) = ff::codec::context::Context::new_with_codec(codec).encoder().video() else { continue };
            ctx.set_width(breite);
            ctx.set_height(hoehe);
            ctx.set_format(format);
            ctx.set_time_base(zeitbasis);
            ctx.set_frame_rate(Some(rate));
            ctx.set_gop((bilder_je_s * 2.0).round().max(1.0) as u32);
            // Bits je Bildpunkt: H.264 kommt mit weniger aus als MPEG-4 Part 2
            let bpp = if name == "mpeg4" { 0.08 + 0.32 * q } else { 0.03 + 0.17 * q };
            ctx.set_bit_rate((f64::from(breite) * f64::from(hoehe) * bilder_je_s * bpp) as usize);
            if global {
                ctx.set_flags(ff::codec::Flags::GLOBAL_HEADER);
            }
            let mut optionen = ff::Dictionary::new();
            if name == "libx264" {
                optionen.set("preset", "veryfast");
                optionen.set("crf", &format!("{}", (30.0 - 12.0 * q).round()));
            }
            let Ok(enc) = ctx.open_as_with(codec, optionen) else { continue };
            let mut strom = aus.add_stream(codec).map_err(fehler("Videostrom"))?;
            strom.set_parameters(&enc);
            strom.set_time_base(zeitbasis);
            let strom = strom.index();
            let ton = if mit_ton { Some(ton_anlegen(&mut aus, global)?) } else { None };
            aus.write_header().map_err(fehler("Dateikopf"))?;
            let skalierer = ff::software::scaling::Context::get(
                Pixel::RGBA,
                breite,
                hoehe,
                format,
                breite,
                hoehe,
                ff::software::scaling::Flags::BILINEAR,
            )
            .map_err(fehler("Farbumwandlung"))?;
            return Ok(Self {
                aus,
                enc,
                skalierer,
                rgba: ff::frame::Video::new(Pixel::RGBA, breite, hoehe),
                yuv: ff::frame::Video::new(format, breite, hoehe),
                strom,
                zeitbasis,
                nr: 0,
                naechster_pts: 0,
                ton,
                name,
            });
        }
        Err(Fehler("kein Videokodierer verfügbar".into()))
    }

    /// Name des genutzten Kodierers (z. B. `libx264`).
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Ein Bild anhängen (Größe wie beim Anlegen), eine Bilddauer nach dem vorigen.
    pub fn bild(&mut self, l: &Leinwand) -> Result<(), Fehler> {
        self.bild_zu(l, None)
    }

    /// Ein Bild zur Zeit `zeit_s` (ab Beginn der Datei) anhängen – so bleibt die Zeitachse einer Vorlage mit
    /// schwankender Bildrate erhalten. Zeiten vor dem vorigen Bild rücken eine Bilddauer dahinter.
    pub fn bild_zu(&mut self, l: &Leinwand, zeit_s: Option<f64>) -> Result<(), Fehler> {
        let (b, h) = (self.rgba.width() as usize, self.rgba.height() as usize);
        if (l.breite() as usize, l.hoehe() as usize) != (b, h) {
            return Err(Fehler("Bildgröße passt nicht zum Kodierer".into()));
        }
        let schritt = self.rgba.stride(0);
        let ziel = self.rgba.data_mut(0);
        for (y, zeile) in l.rgba().chunks_exact(b * 4).enumerate() {
            ziel[y * schritt..y * schritt + b * 4].copy_from_slice(zeile);
        }
        self.skalierer.run(&self.rgba, &mut self.yuv).map_err(fehler("Farbumwandlung"))?;
        let basis = f64::from(self.zeitbasis.numerator()) / f64::from(self.zeitbasis.denominator().max(1));
        let pts = zeit_s.map_or(self.naechster_pts, |z| ((z / basis).round() as i64).max(self.naechster_pts));
        self.yuv.set_pts(Some(pts));
        self.naechster_pts = pts + 1;
        self.nr += 1;
        self.enc.send_frame(&self.yuv).map_err(fehler("Kodieren"))?;
        self.pakete()
    }

    /// Ton anhängen: Proben mit [`TON_RATE`] und [`TON_KANAELE`] Kanälen (verschränkt), lückenlos fortlaufend ab dem
    /// Beginn der Datei. Ohne Tonspur wirkungslos.
    pub fn ton(&mut self, proben: &[f32]) -> Result<(), Fehler> {
        let Some(t) = self.ton.as_mut() else { return Ok(()) };
        t.puffer.extend_from_slice(proben);
        let k = usize::from(TON_KANAELE);
        // nach jedem Rahmen die Pakete abholen – sonst nimmt der Kodierer keine weiteren an
        while let Some(t) = self.ton.as_mut().filter(|t| t.puffer.len() >= t.groesse * k) {
            let n = t.groesse;
            Self::ton_rahmen(t, n)?;
            self.ton_pakete()?;
        }
        Ok(())
    }

    /// Einen Rahmen aus `n` Proben je Kanal vom Anfang des Puffers kodieren.
    fn ton_rahmen(t: &mut TonSpur, n: usize) -> Result<(), Fehler> {
        let k = usize::from(TON_KANAELE);
        let mut rahmen = ff::frame::Audio::new(
            ff::format::Sample::F32(ff::format::sample::Type::Planar),
            n,
            ff::ChannelLayout::default(i32::from(TON_KANAELE)),
        );
        rahmen.set_rate(TON_RATE);
        for kanal in 0..k {
            let ebene = rahmen.plane_mut::<f32>(kanal);
            for (i, wert) in ebene.iter_mut().enumerate().take(n) {
                *wert = t.puffer[i * k + kanal];
            }
        }
        t.puffer.drain(..n * k);
        rahmen.set_pts(Some(t.pts));
        t.pts += n as i64;
        t.enc.send_frame(&rahmen).map_err(fehler("Ton kodieren"))
    }

    fn ton_pakete(&mut self) -> Result<(), Fehler> {
        let Some(t) = self.ton.as_mut() else { return Ok(()) };
        let quelle = ff::Rational::new(1, TON_RATE as i32);
        let ziel = self.aus.stream(t.strom).map(|s| s.time_base()).unwrap_or(quelle);
        let mut paket = ff::Packet::empty();
        while t.enc.receive_packet(&mut paket).is_ok() {
            paket.set_stream(t.strom);
            paket.rescale_ts(quelle, ziel);
            paket.write_interleaved(&mut self.aus).map_err(fehler("Schreiben"))?;
        }
        Ok(())
    }

    fn pakete(&mut self) -> Result<(), Fehler> {
        let ziel_basis = self.aus.stream(self.strom).map(|s| s.time_base()).unwrap_or(self.zeitbasis);
        let mut paket = ff::Packet::empty();
        while self.enc.receive_packet(&mut paket).is_ok() {
            paket.set_stream(self.strom);
            // ohne Dauer schneidet die Bearbeitungsliste der MP4 das letzte Bild ab
            if paket.duration() <= 0 {
                paket.set_duration(1);
            }
            paket.rescale_ts(self.zeitbasis, ziel_basis);
            paket.write_interleaved(&mut self.aus).map_err(fehler("Schreiben"))?;
        }
        Ok(())
    }

    /// Restliche Bilder ausgeben und die Datei abschließen; liefert die Zahl der Bilder.
    pub fn abschliessen(mut self) -> Result<u64, Fehler> {
        self.enc.send_eof().map_err(fehler("Kodieren"))?;
        self.pakete()?;
        if let Some(t) = self.ton.as_mut() {
            let rest = t.puffer.len() / usize::from(TON_KANAELE);
            if rest > 0 {
                Self::ton_rahmen(t, rest)?;
            }
        }
        self.ton_pakete()?;
        if let Some(t) = self.ton.as_mut() {
            t.enc.send_eof().map_err(fehler("Ton kodieren"))?;
        }
        self.ton_pakete()?;
        self.aus.write_trailer().map_err(fehler("Dateiende"))?;
        Ok(self.nr as u64)
    }
}
