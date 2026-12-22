//! Verlustfreier Zuschnitt über die FFmpeg-Bibliotheken – ohne Neukodierung, ohne ffmpeg-Programm.
//!
//! Vorbild ist der erprobte Ablauf mit der Kommandozeile:
//!
//! ```text
//! je Datei:  ffmpeg [-ss SS] -i DATEI [-t T] -c copy -avoid_negative_ts make_zero teilN.mp4
//! danach:    ffmpeg -f concat -safe 0 -i liste.txt -c copy ziel.mp4
//! ```
//!
//! Die Zeiten (`SS`, `T`, „im Zweifel länger“) kommen aus `dc-schnitt`. Muxer und concat-Demuxer sind die von
//! libav selbst; nachgebaut ist nur, was die Kommandozeile beim Stromkopieren dazwischen tut (Stromauswahl,
//! Suchen, Zeitversatz, Ende nach `-t`, Beginn am Schlüsselbild). Der Test `vergleich` prüft das Ergebnis
//! paketgenau (`framecrc`) gegen die Kommandozeile.
//!
//! Eingebettete Telemetrie (Novatek-`freeGPS`, Tesla-SEI liegt im Video und bleibt) wird – wie bei der
//! Kommandozeile – nicht mitgenommen; dafür gibt es die Begleitdatei.

mod roh;

use dc_schnitt::{Fehlt, schnitt_zeiten, zu_kurz};
use ff::{Dictionary, Rational, Rescale, media};
use ffmpeg_next as ff;
use std::path::{Path, PathBuf};

const MIKRO: Rational = Rational(1, 1_000_000);

/// Ein Stück einer Quelldatei.
#[derive(Debug, Clone, PartialEq)]
pub struct Teil {
    pub pfad: PathBuf,
    /// Gewünschter Beginn und gewünschtes Ende in der Datei (s).
    pub in_s: f64,
    pub out_s: f64,
    /// Dauer der Datei (s), falls bekannt – entscheidet „bis zum Ende“.
    pub dauer_s: Option<f64>,
    /// Datei ganz übernehmen (siehe `dc_schnitt::sequenz::ausschnitte`): MP4/MOV gehen dann unverändert in das
    /// Zusammenfügen, andere Container werden nur umgepackt.
    pub ganz: bool,
}

impl Teil {
    fn endung(&self) -> String {
        self.pfad.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fehler(pub String);

impl std::fmt::Display for Fehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Fehler {}

fn fehler(was: impl std::fmt::Display, e: impl std::fmt::Display) -> Fehler {
    Fehler(format!("{was}: {e}"))
}

/// Was beim Schneiden herauskam.
#[derive(Debug, Clone, PartialEq)]
pub struct Ergebnis {
    /// Wo das Ergebnis in der ersten Datei tatsächlich beginnt (Schlüsselbild vor dem In-Punkt), s.
    pub start_s: f64,
    /// Länge der Videospur des Ergebnisses (s).
    pub laenge_s: f64,
    /// Teile, deren Ergebnis vor dem gewünschten Ende aufhört (Quelle nicht vollständig lesbar).
    pub zu_kurz: Vec<(usize, Fehlt)>,
    /// Beschädigte Pakete, die ausgelassen wurden (das Ergebnis ist sonst vollständig).
    pub ausgelassen: usize,
}

/// Schneidet `teile` verlustfrei und fügt sie zu **einer** Datei `ziel` zusammen (alle aus derselben Kamera,
/// gleiche Codec-Parameter). `ziel` darf noch nicht existieren. Zwischendateien liegen versteckt neben `ziel`
/// und werden entfernt. `fortschritt` bekommt Werte von 0 bis 1.
pub fn schneiden(teile: &[Teil], ziel: &Path, fortschritt: &mut dyn FnMut(f64)) -> Result<Ergebnis, Fehler> {
    ff::init().map_err(|e| fehler("FFmpeg", e))?;
    if teile.is_empty() {
        return Err(Fehler("nichts zu schneiden".into()));
    }
    if ziel.exists() {
        return Err(Fehler(format!("{} gibt es schon", ziel.display())));
    }
    let ordner = ziel.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = ziel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    let mut zwischen: Vec<PathBuf> = Vec::new();
    let aufraeumen = |v: &[PathBuf]| v.iter().for_each(|p| drop(std::fs::remove_file(p)));
    let ergebnis = (|| {
        let mut start_s = 0.0;
        let mut fehlend = Vec::new();
        let mut ausgelassen = 0;
        let n = teile.len();
        // Nur ein Teil: direkt ins Ziel. Sonst: Teile einzeln, dann zusammenfügen.
        let mut eingaben = Vec::new();
        for (i, t) in teile.iter().enumerate() {
            if n > 1 && t.ganz && ["mp4", "m4v", "mov"].contains(&t.endung().as_str()) {
                if i == 0 {
                    start_s = 0.0;
                }
                eingaben.push(t.pfad.clone());
                fortschritt(0.6 * (i + 1) as f64 / n as f64);
                continue;
            }
            let aus = if n == 1 { ziel.to_path_buf() } else { ordner.join(format!(".{name}.teil{i}.mp4")) };
            if n > 1 {
                zwischen.push(aus.clone());
            }
            let z = if t.ganz {
                dc_schnitt::SchnittZeiten { ss: 0.0, t: None }
            } else {
                schnitt_zeiten(t.in_s, t.out_s, t.dauer_s, &t.endung())
            };
            let info = umpacken(&Quelle::Datei(&t.pfad), &aus, z.ss, z.t, true)?;
            ausgelassen += info.ausgelassen;
            if i == 0 {
                start_s = info.erstes_bild_s.unwrap_or(t.in_s);
            }
            if let Some(f) = zu_kurz(
                t.in_s,
                t.out_s,
                t.dauer_s,
                &t.endung(),
                info.erstes_bild_s.unwrap_or(z.ss),
                info.video_laenge_s,
            ) {
                fehlend.push((i, f));
            }
            eingaben.push(aus);
            fortschritt(if n == 1 { 1.0 } else { 0.6 * (i + 1) as f64 / n as f64 });
        }
        let laenge_s = if n == 1 {
            dauer_der_videospur(ziel)?
        } else {
            let liste = ordner.join(format!(".{name}.liste.txt"));
            zwischen.push(liste.clone());
            let text: String = eingaben.iter().map(|p| format!("file '{}'\n", concat_pfad(p))).collect();
            std::fs::write(&liste, text).map_err(|e| fehler(liste.display(), e))?;
            let info = umpacken(&Quelle::Liste(&liste), ziel, 0.0, None, false)?;
            ausgelassen += info.ausgelassen;
            fortschritt(1.0);
            info.video_laenge_s.unwrap_or(0.0)
        };
        Ok(Ergebnis { start_s, laenge_s, zu_kurz: fehlend, ausgelassen })
    })();
    aufraeumen(&zwischen);
    if ergebnis.is_err() {
        let _ = std::fs::remove_file(ziel);
    }
    ergebnis
}

/// Pfad für die concat-Liste: absolut, einfache Anführungszeichen maskiert (`'` → `'\''`).
fn concat_pfad(p: &Path) -> String {
    let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    p.to_string_lossy().replace('\'', "'\\''")
}

enum Quelle<'a> {
    Datei(&'a Path),
    Liste(&'a Path),
}

struct Umgepackt {
    /// Pakete, die der Muxer ablehnte (beschädigt) und die deshalb fehlen.
    ausgelassen: usize,
    erstes_bild_s: Option<f64>,
    video_laenge_s: Option<f64>,
}

/// Ein Strom, der kopiert wird.
struct Zuordnung {
    aus: usize,
    tb_ein: Rational,
    audio: bool,
    video: bool,
    gestartet: bool,
    fertig: bool,
}

/// Ströme wie die Kommandozeile ohne `-map`: das Video mit der größten Fläche (Standard-Kennzeichnung zuerst)
/// und den Ton mit den meisten Kanälen; jeweils der erste bei Gleichstand.
fn stroeme_waehlen(ictx: &ff::format::context::Input) -> Vec<usize> {
    let mut video: Option<(i64, usize)> = None;
    let mut ton: Option<(i64, usize)> = None;
    for st in ictx.streams() {
        let p = st.parameters();
        let (_, disposition) = roh::strom_kennung(&st);
        let standard = i64::from(disposition & ff::ffi::AV_DISPOSITION_DEFAULT != 0);
        match p.medium() {
            media::Type::Video if disposition & ff::ffi::AV_DISPOSITION_ATTACHED_PIC == 0 => {
                let w = ff::codec::Context::from_parameters(p)
                    .ok()
                    .and_then(|c| c.decoder().video().ok())
                    .map(|v| i64::from(v.width()) * i64::from(v.height()))
                    .unwrap_or(0);
                let wert = w + 100_000_000 * standard;
                if video.is_none_or(|(b, _)| wert > b) {
                    video = Some((wert, st.index()));
                }
            }
            media::Type::Audio => {
                let k = ff::codec::Context::from_parameters(p)
                    .ok()
                    .and_then(|c| c.decoder().audio().ok())
                    .map(|a| i64::from(a.channels()))
                    .unwrap_or(0);
                let wert = k + 100_000_000 * standard;
                if ton.is_none_or(|(b, _)| wert > b) {
                    ton = Some((wert, st.index()));
                }
            }
            _ => {}
        }
    }
    video.into_iter().chain(ton).map(|(_, i)| i).collect()
}

/// Wo ein Schnitt ab `in_s` in dieser Datei tatsächlich beginnt: Zeit (s ab Dateianfang) des Schlüsselbilds, bei
/// dem [`schneiden`] mit diesem In-Punkt anfangen würde. Damit lassen sich mehrere Perspektiven auf denselben Beginn
/// bringen, auch wenn ihre Kameras Schlüsselbilder in verschiedenen Abständen setzen.
pub fn schluesselbild_vor(pfad: &Path, in_s: f64) -> Result<f64, Fehler> {
    ff::init().map_err(|e| fehler("FFmpeg", e))?;
    let ext = pfad.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let ss = schnitt_zeiten(in_s, in_s + 1.0, None, &ext).ss;
    if ss <= 0.0 {
        return Ok(0.0);
    }
    let mut ictx = ff::format::input(pfad).map_err(|e| fehler(pfad.display(), e))?;
    let video =
        ictx.streams().best(media::Type::Video).map(|s| s.index()).ok_or_else(|| Fehler("keine Videospur".into()))?;
    let start = roh::startzeit(&ictx).unwrap_or(0);
    let mut such = (ss * 1e6).round() as i64 + start;
    if !roh::sucht_nach_pts(&ictx) && ictx.streams().any(|s| roh::video_verzug(&s) > 0) {
        such -= 3 * 1_000_000 / 23;
    }
    ictx.seek(such, ..such).map_err(|e| fehler("Suchen", e))?;
    let datei_beginn_s = start as f64 / 1e6;
    for (st, pkt) in ictx.packets() {
        if st.index() == video && pkt.is_key() {
            let tb = f64::from(st.time_base());
            return Ok(pkt.pts().or(pkt.dts()).map_or(in_s, |p| p as f64 * tb - datei_beginn_s));
        }
    }
    Err(Fehler("kein Schlüsselbild".into()))
}

/// So viele abgelehnte Pakete werden ausgelassen, danach gilt der Schnitt als gescheitert.
const MAX_AUSGELASSEN: usize = 20;

fn umpacken(quelle: &Quelle, ziel: &Path, ss: f64, t: Option<f64>, null_beginn: bool) -> Result<Umgepackt, Fehler> {
    let mut ictx = match quelle {
        Quelle::Datei(p) => ff::format::input(p).map_err(|e| fehler(p.display(), e))?,
        Quelle::Liste(p) => {
            let fmt = roh::eingabeformat(c"concat").ok_or_else(|| Fehler("libav ohne concat-Demuxer".into()))?;
            let mut o = Dictionary::new();
            o.set("safe", "0");
            match ff::format::open_with(p, &ff::Format::Input(fmt), o).map_err(|e| fehler(p.display(), e))? {
                ff::format::context::Context::Input(i) => i,
                ff::format::context::Context::Output(_) => return Err(Fehler("concat: falscher Kontext".into())),
            }
        }
    };
    let gewaehlt = stroeme_waehlen(&ictx);
    if gewaehlt.is_empty() {
        return Err(Fehler("keine Video- oder Tonspur".into()));
    }

    // Suchen und Zeitversatz wie `-ss` vor `-i`: Versatz = −(ss + Startzeit der Datei).
    let ss_us = (ss * 1e6).round() as i64;
    let zeitpunkt = ss_us + roh::startzeit(&ictx).unwrap_or(0);
    if ss_us > 0 {
        let mut such = zeitpunkt;
        if !roh::sucht_nach_pts(&ictx) && ictx.streams().any(|s| roh::video_verzug(&s) > 0) {
            such -= 3 * 1_000_000 / 23;
        }
        ictx.seek(such, ..such).map_err(|e| fehler("Suchen", e))?;
    }
    let versatz_us = -zeitpunkt;
    let datei_beginn_s = roh::startzeit(&ictx).unwrap_or(0) as f64 / 1e6;
    let ende_us = t.map(|t| (t * 1e6).round() as i64);

    let mut octx = ff::format::output_as(ziel, "mp4").map_err(|e| fehler(ziel.display(), e))?;
    let mut zuordnung: Vec<Option<Zuordnung>> = (0..ictx.nb_streams()).map(|_| None).collect();
    for (k, &i) in gewaehlt.iter().enumerate() {
        let ist = ictx.stream(i).expect("Strom");
        let (tag, disposition) = roh::strom_kennung(&ist);
        let codec = ist.parameters().id();
        let behalten = roh::kennung_behalten(&octx, codec, tag);
        let mut ost = octx.add_stream(ff::encoder::find(ff::codec::Id::None)).map_err(|e| fehler("Ausgabestrom", e))?;
        ost.set_parameters(ist.parameters());
        roh::strom_feinheiten(&mut ost, if behalten { tag } else { 0 }, disposition);
        ost.set_time_base(ist.time_base());
        ost.set_avg_frame_rate(ist.avg_frame_rate());
        ost.set_rate(ist.rate());
        ost.set_metadata(ist.metadata().to_owned());
        let medium = ist.parameters().medium();
        zuordnung[i] = Some(Zuordnung {
            aus: k,
            tb_ein: ist.time_base(),
            audio: medium == media::Type::Audio,
            video: medium == media::Type::Video,
            gestartet: false,
            fertig: false,
        });
    }
    octx.set_metadata(ictx.metadata().to_owned());
    // Ton mit AAC-Beschreibung liegt schon ohne ADTS vor: kein automatischer Umwandler (siehe `ohne_auto_filter`)
    let ton_ohne_adts = gewaehlt
        .iter()
        .filter_map(|&i| ictx.stream(i))
        .all(|s| s.parameters().id() != ff::codec::Id::AAC || roh::beschreibung_groesse(&s) > 0);
    if ton_ohne_adts {
        roh::ohne_auto_filter(&mut octx);
    }
    let mut optionen = Dictionary::new();
    if null_beginn {
        optionen.set("avoid_negative_ts", "make_zero");
    }
    octx.write_header_with(optionen).map_err(|e| fehler("Kopf schreiben", e))?;
    let tb_aus: Vec<Rational> =
        (0..octx.nb_streams()).map(|i| octx.stream(i as usize).expect("Strom").time_base()).collect();

    let streng = roh::strenge_zeitstempel(&octx);
    let mut ausgelassen = 0usize;
    let mut letzte_dts: Vec<Option<i64>> = vec![None; tb_aus.len()];
    let mut erstes_bild = None;
    let mut video_von_bis: Option<(i64, i64, Rational)> = None;
    for (st, mut pkt) in ictx.packets() {
        let Some(z) = zuordnung.get_mut(st.index()).and_then(Option::as_mut) else { continue };
        if z.fertig {
            continue;
        }
        let versatz = versatz_us.rescale(MIKRO, z.tb_ein);
        let pts_orig = pkt.pts();
        if let Some(p) = pkt.pts() {
            pkt.set_pts(Some(p + versatz));
        }
        if let Some(d) = pkt.dts() {
            pkt.set_dts(Some(d + versatz));
        }
        // Ende nach `-t`: Zeitstempel (nach Versatz) ≥ t → Strom ist fertig.
        if let (Some(e), Some(d)) = (ende_us, pkt.dts())
            && d.rescale(z.tb_ein, MIKRO) >= e
        {
            z.fertig = true;
            if zuordnung.iter().flatten().all(|z| z.fertig) {
                break;
            }
            continue;
        }
        // leere Pakete (70mai legt am Anfang von Ereignisaufnahmen leere Tonpakete ab) lehnt der MP4-Muxer mit
        // „Invalid data found“ ab; sie enthalten nichts
        if pkt.size() == 0 {
            continue;
        }
        // Beginn am Schlüsselbild.
        if !z.gestartet && !pkt.is_key() {
            continue;
        }
        z.gestartet = true;
        if z.audio
            && let Some(d) = pkt.dts()
        {
            pkt.set_pts(Some(d));
        }
        if z.video {
            if erstes_bild.is_none() {
                erstes_bild = pts_orig.map(|p| p as f64 * f64::from(z.tb_ein) - datei_beginn_s);
            }
            if let Some(p) = pkt.pts() {
                let bis = p + pkt.duration();
                video_von_bis = Some(match video_von_bis {
                    None => (p, bis, z.tb_ein),
                    Some((a, b, tb)) => (a.min(p), b.max(bis), tb),
                });
            }
        }
        let aus = z.aus;
        let tb_ein = z.tb_ein;
        pkt.set_stream(aus);
        pkt.set_position(-1);
        pkt.rescale_ts(tb_ein, tb_aus[aus]);
        zeitstempel_richten(&mut pkt, &mut letzte_dts[aus], streng);
        // ein einzelnes beschädigtes Paket (etwa am abgebrochenen Ende einer Ereignisaufnahme) auslassen statt den
        // ganzen Schnitt zu verwerfen; scheitern viele, liegt es nicht am Paket
        if let Err(e) = pkt.write_interleaved(&mut octx) {
            ausgelassen += 1;
            if ausgelassen > MAX_AUSGELASSEN {
                return Err(fehler("Schreiben", e));
            }
        }
    }
    octx.write_trailer().map_err(|e| fehler("Abschluss schreiben", e))?;
    Ok(Umgepackt {
        ausgelassen,
        erstes_bild_s: erstes_bild,
        video_laenge_s: video_von_bis.map(|(a, b, tb)| (b - a) as f64 * f64::from(tb)),
    })
}

/// Korrektur der Kommandozeile vor dem Muxer (`mux_fixup_ts`), in der Zeitbasis des Ausgangsstroms:
/// DTS hinter PTS wird geschätzt, nicht monoton steigende DTS werden auf den kleinsten erlaubten Wert gehoben.
/// Kommt an Dateigrenzen beim Zusammenfügen vor (Ton-Vorlauf der zweiten Datei).
fn zeitstempel_richten(pkt: &mut ff::Packet, letzte: &mut Option<i64>, streng: bool) {
    if let (Some(p), Some(d)) = (pkt.pts(), pkt.dts())
        && d > p
    {
        let l = letzte.map_or(i64::MIN, |l| l.saturating_add(1));
        let neu = p + d + l - p.min(d).min(l) - p.max(d).max(l);
        pkt.set_pts(Some(neu));
        pkt.set_dts(Some(neu));
    }
    if let (Some(d), Some(l)) = (pkt.dts(), *letzte) {
        let max = l + i64::from(streng);
        if d < max {
            if let Some(p) = pkt.pts()
                && p >= d
            {
                pkt.set_pts(Some(p.max(max)));
            }
            pkt.set_dts(Some(max));
        }
    }
    if pkt.dts().is_some() {
        *letzte = pkt.dts();
    }
}

/// Länge der ersten Videospur einer Datei (s), aus den Paketen.
fn dauer_der_videospur(pfad: &Path) -> Result<f64, Fehler> {
    let mut ictx = ff::format::input(pfad).map_err(|e| fehler(pfad.display(), e))?;
    let Some(v) = ictx.streams().best(media::Type::Video).map(|s| (s.index(), s.time_base())) else { return Ok(0.0) };
    let (mut a, mut b) = (i64::MAX, i64::MIN);
    for (st, pkt) in ictx.packets() {
        if st.index() == v.0
            && let Some(p) = pkt.pts()
        {
            a = a.min(p);
            b = b.max(p + pkt.duration());
        }
    }
    Ok(if b > a { (b - a) as f64 * f64::from(v.1) } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concat_pfad_maskiert() {
        assert!(concat_pfad(Path::new("/gibt/es/nicht/o'k.mp4")).ends_with("o'\\''k.mp4"));
    }
}
