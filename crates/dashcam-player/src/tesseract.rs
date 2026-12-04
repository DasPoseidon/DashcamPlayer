//! Tesseract als zweiter Leseweg für Einblendungen (L-6): Viele Kameras blenden in einer gewöhnlichen Schrift ein
//! (z. B. „10/04/2023 17:47:34 N 49.97… E 8.40… 65KM/H“), die Tesseract ohne Anlernen liest – anders als die
//! Pixelschriften, für die der Player die Schrift lernt. Tesseract ist ein eigenes Programm: Der Player nutzt es,
//! wenn es installiert ist (oder sein Pfad in den Einstellungen steht), und gibt ihm nur den Ausschnitt einer Zeile.

use dc_ocr::schrift::Kasten;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Erlaubte Zeichen: Ziffern, Großbuchstaben (Namen, Himmelsrichtungen, Kennungen wie „X4S“) und was in Datum,
/// Uhrzeit, Koordinaten und Tempo vorkommt. Engt Tesseract ein – aus einer „5“ wird so kein „$“.
const ZEICHEN: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZkmhp/.:,-°'";

/// So hoch (Pixel) bekommt Tesseract die Schrift – kleine Einblendungen werden vergrößert.
const ZIEL_HOEHE: f32 = 40.0;

/// Aufbereitung des Ausschnitts für Tesseract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variante {
    /// Helligkeit wie im Bild (Tesseract kehrt helle Schrift selbst um).
    Grau,
    /// Nur sehr helle Pixel als Schrift (weiße Einblendung über unruhigem Grund).
    Hell,
    /// Nur kräftig farbige Pixel als Schrift (gelbe, grüne, orange Einblendung).
    Farbig,
}

/// Ein gefundenes Tesseract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tesseract {
    exe: PathBuf,
}

/// Name des Programms auf diesem System.
fn programmname() -> &'static str {
    if cfg!(windows) { "tesseract.exe" } else { "tesseract" }
}

impl Tesseract {
    /// Tesseract suchen: der Pfad aus den Einstellungen (`eigener`, leer = keiner), sonst im Suchpfad, unter
    /// Windows auch an den üblichen Installationsorten.
    pub fn finden(eigener: &str) -> Option<Self> {
        let eigener = eigener.trim();
        if !eigener.is_empty() {
            let p = PathBuf::from(eigener);
            let p = if p.is_dir() { p.join(programmname()) } else { p };
            return p.is_file().then_some(Self { exe: p });
        }
        let mut orte: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).map(|d| d.join(programmname())).collect())
            .unwrap_or_default();
        if cfg!(windows) {
            for v in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
                if let Some(d) = std::env::var_os(v) {
                    let d = PathBuf::from(d);
                    orte.push(d.join("Tesseract-OCR").join(programmname()));
                    orte.push(d.join("Programs").join("Tesseract-OCR").join(programmname()));
                }
            }
        }
        // aus dem Finder bzw. einem Desktop-Menü gestartet fehlen Homebrew und /usr/local oft im PATH
        if cfg!(unix) {
            for d in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
                orte.push(Path::new(d).join(programmname()));
            }
        }
        orte.into_iter().find(|p| p.is_file()).map(|exe| Self { exe })
    }

    pub fn pfad(&self) -> &Path {
        &self.exe
    }

    /// Text der Zeile im Kasten `k` eines Bildes (RGBA `b`×`h`); `None`, wenn Tesseract nichts liefert oder nicht
    /// startet.
    pub fn zeile(&self, rgba: &[u8], b: usize, h: usize, k: &Kasten, v: Variante) -> Option<String> {
        self.lesen(rgba, b, h, k, v, "7")
    }

    /// Text eines ganzen Streifens (mehrere Zeilen möglich, ohne vorher gefundene Zeilen) – Rückfall, wenn die
    /// Zeilensuche nichts findet.
    pub fn streifen(&self, rgba: &[u8], b: usize, h: usize, k: &Kasten, v: Variante) -> Option<String> {
        self.lesen(rgba, b, h, k, v, "11")
    }

    fn lesen(&self, rgba: &[u8], b: usize, h: usize, k: &Kasten, v: Variante, psm: &str) -> Option<String> {
        let (grau, gb, gh) = if psm == "7" { ausschnitt(rgba, b, h, k, v)? } else { roh(rgba, b, h, k, v)? };
        let mut pgm = format!("P5\n{gb} {gh}\n255\n").into_bytes();
        pgm.extend_from_slice(&grau);
        let mut befehl = Command::new(&self.exe);
        befehl
            .args(["stdin", "stdout", "--psm", psm, "-l", "eng", "-c"])
            .arg(format!("tessedit_char_whitelist={ZEICHEN} "))
            // ein Faden je Aufruf: schneller für kleine Bilder und lässt den Rest des Rechners in Ruhe
            .env("OMP_THREAD_LIMIT", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const OHNE_FENSTER: u32 = 0x0800_0000;
            befehl.creation_flags(OHNE_FENSTER);
        }
        let mut kind = befehl.spawn().ok()?;
        kind.stdin.take()?.write_all(&pgm).ok()?;
        let aus = kind.wait_with_output().ok()?;
        if !aus.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&aus.stdout).split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty()).then_some(text)
    }
}

/// Leser für Einblendungen in gewöhnlicher Schrift: ocrs (eingebaut, Modelle nach Zustimmung geladen) oder
/// Tesseract (installiertes Programm).
#[derive(Debug, Clone)]
pub enum Textleser {
    Tesseract(Tesseract),
    #[cfg(feature = "ocrs")]
    Ocrs(std::sync::Arc<crate::ocrs_leser::Ocrs>),
}

impl Textleser {
    /// Text der Zeile im Kasten `k` ([`Tesseract::zeile`]).
    pub fn zeile(&self, rgba: &[u8], b: usize, h: usize, k: &Kasten, v: Variante) -> Option<String> {
        match self {
            Self::Tesseract(t) => t.zeile(rgba, b, h, k, v),
            #[cfg(feature = "ocrs")]
            Self::Ocrs(o) => {
                let (grau, gb, gh) = ausschnitt(rgba, b, h, k, v)?;
                o.lesen(&grau, gb, gh)
            }
        }
    }

    /// Text eines ganzen Streifens ([`Tesseract::streifen`]).
    pub fn streifen(&self, rgba: &[u8], b: usize, h: usize, k: &Kasten, v: Variante) -> Option<String> {
        match self {
            Self::Tesseract(t) => t.streifen(rgba, b, h, k, v),
            #[cfg(feature = "ocrs")]
            Self::Ocrs(o) => {
                let (grau, gb, gh) = roh(rgba, b, h, k, v)?;
                o.lesen(&grau, gb, gh)
            }
        }
    }

    /// Aufbereitungen in der Reihenfolge, in der sie sich meist lohnen: ocrs liest über unruhigem Grund mit
    /// getrennter Schrift deutlich sicherer als in Graustufen.
    pub fn varianten(&self) -> &'static [Variante] {
        match self {
            Self::Tesseract(_) => &[Variante::Hell, Variante::Grau, Variante::Farbig],
            #[cfg(feature = "ocrs")]
            Self::Ocrs(_) => &[Variante::Hell, Variante::Farbig, Variante::Grau],
        }
    }
}

/// Streifen ohne Rand und unvergrößert (Schrifthöhe unbekannt).
fn roh(rgba: &[u8], b: usize, h: usize, k: &Kasten, v: Variante) -> Option<(Vec<u8>, usize, usize)> {
    let (x1, y1) = (k.x1.min(b), k.y1.min(h));
    if x1 <= k.x0 || y1 <= k.y0 || rgba.len() < b * h * 4 {
        return None;
    }
    let mut aus = Vec::with_capacity((x1 - k.x0) * (y1 - k.y0));
    for y in k.y0..y1 {
        for x in k.x0..x1 {
            aus.push(wert(&rgba[(y * b + x) * 4..][..3], v));
        }
    }
    Some((aus, x1 - k.x0, y1 - k.y0))
}

/// Grauwert eines Pixels in der Aufbereitung `v`.
fn wert(p: &[u8], v: Variante) -> u8 {
    let (r, g, bl) = (p[0] as i32, p[1] as i32, p[2] as i32);
    let hell = ((r * 299 + g * 587 + bl * 114) / 1000) as u8;
    match v {
        Variante::Grau => hell,
        Variante::Hell => {
            if hell >= 190 {
                0
            } else {
                255
            }
        }
        Variante::Farbig => {
            let (max, min) = (r.max(g).max(bl), r.min(g).min(bl));
            if max >= 140 && max - min >= 70 { 0 } else { 255 }
        }
    }
}

/// Ausschnitt um die Zeile (mit Rand, damit abgeschnittene Zeichen am Ende dabei sind), als Graustufen, vergrößert
/// auf etwa [`ZIEL_HOEHE`]: (Pixel, Breite, Höhe). Bei [`Variante::Hell`] und [`Variante::Farbig`] dunkle Schrift
/// auf Weiß.
pub fn ausschnitt(rgba: &[u8], b: usize, h: usize, k: &Kasten, v: Variante) -> Option<(Vec<u8>, usize, usize)> {
    let zh = k.y1.checked_sub(k.y0).filter(|z| *z > 0)?;
    let (rx, ry) = (zh * 3 / 2, (zh * 2 / 5).max(2));
    let (x0, y0) = (k.x0.saturating_sub(rx), k.y0.saturating_sub(ry));
    let (x1, y1) = ((k.x1 + rx).min(b), (k.y1 + ry).min(h));
    if x1 <= x0 || y1 <= y0 || rgba.len() < b * h * 4 {
        return None;
    }
    let wert = |x: usize, y: usize| wert(&rgba[(y * b + x) * 4..][..3], v);
    let f = (ZIEL_HOEHE / zh as f32).clamp(1.0, 4.0);
    let (qb, qh) = (x1 - x0, y1 - y0);
    let (gb, gh) = (((qb as f32) * f).round() as usize, ((qh as f32) * f).round() as usize);
    // bilinear vergrößern
    let mut aus = Vec::with_capacity(gb * gh);
    for y in 0..gh {
        let sy = ((y as f32 + 0.5) / f - 0.5).clamp(0.0, (qh - 1) as f32);
        let (ya, wy) = (sy.floor() as usize, sy.fract());
        let yb = (ya + 1).min(qh - 1);
        for x in 0..gb {
            let sx = ((x as f32 + 0.5) / f - 0.5).clamp(0.0, (qb - 1) as f32);
            let (xa, wx) = (sx.floor() as usize, sx.fract());
            let xb = (xa + 1).min(qb - 1);
            let p = |xx: usize, yy: usize| wert(x0 + xx, y0 + yy) as f32;
            let oben = p(xa, ya) * (1.0 - wx) + p(xb, ya) * wx;
            let unten = p(xa, yb) * (1.0 - wx) + p(xb, yb) * wx;
            aus.push((oben * (1.0 - wy) + unten * wy).round() as u8);
        }
    }
    Some((aus, gb, gh))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Bild mit gelber und weißer Schrift über unruhigem Grund (wie eine Einblendung).
    pub(crate) fn einblendung(text: &str, farbe: [u8; 4], b: u32, h: u32) -> Vec<u8> {
        let mut l = dp_export::Leinwand::neu(b, h);
        l.fuellen([90, 110, 100, 255]);
        let mut z = 7u32;
        for i in 0..400 {
            z = z.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let x = (z >> 8) as f32 % b as f32;
            let grau = 60 + (z >> 24) as u8 % 120;
            l.linie(&[(x, 0.0), (x + 40.0, h as f32)], 1.0 + (i % 3) as f32, [grau, grau, grau, 255]);
        }
        l.text_mit_schatten(20.0, h as f32 - 50.0, text, 30.0, farbe);
        l.rgba().to_vec()
    }

    #[test]
    fn ausschnitt_vergroessert_und_trennt_die_schrift() {
        let (b, h) = (40, 20);
        let mut rgba = vec![0u8; b * h * 4];
        for (i, p) in rgba.chunks_mut(4).enumerate() {
            let (x, y) = (i % b, i / b);
            // links weiß, rechts orange, oben dunkel
            let f = if y < 5 {
                [20, 20, 20]
            } else if x < 20 {
                [250, 250, 250]
            } else {
                [240, 140, 20]
            };
            p.copy_from_slice(&[f[0], f[1], f[2], 255]);
        }
        let k = Kasten { x0: 10, y0: 5, x1: 30, y1: 15 };
        let (g, gb, gh) = ausschnitt(&rgba, b, h, &k, Variante::Grau).unwrap();
        assert_eq!(g.len(), gb * gh);
        assert!(gh >= 50, "auf etwa 40 Pixel Schrift vergrößert: {gh}");
        let (hell, _, _) = ausschnitt(&rgba, b, h, &k, Variante::Hell).unwrap();
        let (farbig, _, _) = ausschnitt(&rgba, b, h, &k, Variante::Farbig).unwrap();
        // unten links (weiß): nur „hell“ ist Schrift; unten rechts (orange): nur „farbig“
        let unten = gh - 3;
        assert_eq!((hell[unten * gb + 2], farbig[unten * gb + 2]), (0, 255));
        assert_eq!((hell[unten * gb + gb - 3], farbig[unten * gb + gb - 3]), (255, 0));
        assert!(ausschnitt(&rgba, b, h, &Kasten::default(), Variante::Grau).is_none());
    }

    #[test]
    fn eigener_pfad() {
        assert!(Tesseract::finden("/gibt/es/nicht/tesseract").is_none());
        let d = std::env::temp_dir().join(format!("dp-tess-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(programmname()), b"").unwrap();
        // ein Ordner reicht: das Programm darin
        assert_eq!(Tesseract::finden(&d.display().to_string()).unwrap().pfad(), d.join(programmname()));
        let _ = std::fs::remove_dir_all(d);
    }

    /// Mit installiertem Tesseract: eine gelbe Einblendung in gewöhnlicher Schrift ohne Anlernen lesen.
    #[test]
    fn liest_eine_gewoehnliche_schrift() {
        let Some(t) = Tesseract::finden("") else {
            eprintln!("Tesseract nicht installiert – übersprungen");
            return;
        };
        let (b, h) = (1280, 720);
        let rgba = einblendung("10/04/2023 17:47:34 N 51.500000 E 7.500000 43KM/H", [240, 220, 30, 255], b, h);
        let k = Kasten { x0: 20, y0: h as usize - 50, x1: 900, y1: h as usize - 20 };
        let text = [Variante::Grau, Variante::Hell, Variante::Farbig]
            .iter()
            .filter_map(|v| t.zeile(&rgba, b as usize, h as usize, &k, *v))
            .find(|t| {
                let l = dc_ocr::auswerten(t, &dc_ocr::OCR_REGION);
                l.lat.is_some() && l.kmh.is_some()
            });
        let text = text.expect("in einer der Varianten gelesen");
        let l = dc_ocr::auswerten(&text, &dc_ocr::OCR_REGION);
        assert_eq!((l.lat, l.lon, l.kmh), (Some(51.5), Some(7.5), Some(43.0)), "{text}");
    }
}
