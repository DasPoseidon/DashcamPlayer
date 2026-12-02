use std::fmt;
use std::sync::Arc;

/// Ein dekodiertes Bild (RGBA, 8 Bit je Kanal).
#[derive(Clone)]
pub struct Bild {
    /// Anzeigezeit in s, bezogen auf den Anfang des Stroms.
    pub zeit_s: f64,
    pub breite: u32,
    pub hoehe: u32,
    pub rgba: Arc<Vec<u8>>,
}

impl fmt::Debug for Bild {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bild({:.3} s, {}×{})", self.zeit_s, self.breite, self.hoehe)
    }
}

/// Eckdaten eines Stroms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StromInfo {
    pub dauer_s: f64,
    pub breite: u32,
    pub hoehe: u32,
    pub bilder_je_s: f64,
}

/// Fehler beim Dekodieren.
#[derive(Debug, Clone, PartialEq)]
pub struct Fehler(pub String);

impl fmt::Display for Fehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Fehler {}

/// Ein Videodekoder. Er lebt in dem Thread, der ihn erzeugt hat (FFmpeg-Objekte dürfen nicht wandern) – deshalb
/// übergibt man einem [`crate::Strom`] eine Fabrik statt eines fertigen Dekoders.
pub trait Dekoder {
    fn info(&self) -> StromInfo;
    /// Zur Zeit `t_s` springen; das nächste Bild ist das erste mit Zeit ≥ `t_s` (bzw. knapp davor).
    fn suchen(&mut self, t_s: f64) -> Result<(), Fehler>;
    /// Nächstes Bild in Anzeigereihenfolge; `None` am Ende.
    fn naechstes(&mut self) -> Result<Option<Bild>, Fehler>;
    /// Wie dekodiert wird, z. B. `software`, `vaapi`, `testbild` – für Messungen und Anzeige.
    fn art(&self) -> &'static str {
        ""
    }
}

/// Dekoder ohne Datei: erzeugt ein bewegtes Testbild (Balken, laufender Streifen). Für Tests, Demo und Messungen
/// ohne Videodateien.
pub struct Testbild {
    info: StromInfo,
    farbe: [u8; 3],
    naechstes_bild: u64,
    /// Künstliche Dekodierzeit je Bild (für Lasttests).
    pub arbeit: std::time::Duration,
}

impl Testbild {
    pub fn neu(breite: u32, hoehe: u32, bilder_je_s: f64, dauer_s: f64, farbe: [u8; 3]) -> Self {
        Self {
            info: StromInfo { dauer_s, breite, hoehe, bilder_je_s },
            farbe,
            naechstes_bild: 0,
            arbeit: std::time::Duration::ZERO,
        }
    }

    fn malen(&self, nr: u64) -> Vec<u8> {
        let (b, h) = (self.info.breite as usize, self.info.hoehe as usize);
        let mut px = vec![0u8; b * h * 4];
        let streifen = (nr as usize * 4) % b.max(1);
        for y in 0..h {
            for x in 0..b {
                let i = (y * b + x) * 4;
                let himmel = y < h / 2;
                let farbe = if x.abs_diff(streifen) < 3 {
                    [255, 255, 255]
                } else if himmel {
                    [self.farbe[0] / 3, self.farbe[1] / 3, self.farbe[2] / 2 + 40]
                } else {
                    self.farbe
                };
                px[i..i + 3].copy_from_slice(&farbe);
                px[i + 3] = 255;
            }
        }
        px
    }
}

impl Dekoder for Testbild {
    fn art(&self) -> &'static str {
        "testbild"
    }

    fn info(&self) -> StromInfo {
        self.info
    }

    fn suchen(&mut self, t_s: f64) -> Result<(), Fehler> {
        self.naechstes_bild = (t_s.max(0.0) * self.info.bilder_je_s).floor() as u64;
        Ok(())
    }

    fn naechstes(&mut self) -> Result<Option<Bild>, Fehler> {
        let zeit_s = self.naechstes_bild as f64 / self.info.bilder_je_s;
        if zeit_s >= self.info.dauer_s {
            return Ok(None);
        }
        if !self.arbeit.is_zero() {
            std::thread::sleep(self.arbeit);
        }
        let bild = Bild {
            zeit_s,
            breite: self.info.breite,
            hoehe: self.info.hoehe,
            rgba: Arc::new(self.malen(self.naechstes_bild)),
        };
        self.naechstes_bild += 1;
        Ok(Some(bild))
    }
}
