//! Kartenkacheln („Slippy Map“, Web-Mercator) für die Streckenkarte.
//!
//! - [`welt`]/[`geo`]: Umrechnung Breite/Länge ↔ Weltpixel einer Zoomstufe (256 px je Kachel).
//! - [`Lader`]: lädt Kacheln in Hintergrundfäden, erst aus dem Zwischenspeicher auf der Platte, sonst vom Server
//!   (mit eigenem User-Agent, wie es die Nutzungsregeln von OpenStreetMap verlangen), und liefert RGBA-Bilder.
//!
//! Netzzugriff nur, wenn der Nutzer die Online-Karte eingeschaltet hat (Lastenheft L-0.4) – das entscheidet der
//! Aufrufer; dieser Baustein lädt nur, was angefragt wird.

#[cfg(feature = "netz")]
use std::collections::HashSet;
#[cfg(feature = "netz")]
use std::path::{Path, PathBuf};
#[cfg(feature = "netz")]
use std::sync::mpsc::{Receiver, Sender, channel};
#[cfg(feature = "netz")]
use std::sync::{Arc, Mutex};
#[cfg(feature = "netz")]
use std::time::{Duration, SystemTime};

pub const KACHEL_PX: f64 = 256.0;
pub const MAX_ZOOM: u8 = 19;

/// Breite/Länge → Weltpixel bei Zoomstufe `z` (auch gebrochen).
pub fn welt(lat: f64, lon: f64, z: f64) -> (f64, f64) {
    let n = KACHEL_PX * 2f64.powf(z);
    let lat = lat.clamp(-85.051_128_78, 85.051_128_78).to_radians();
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
    (x, y)
}

/// Weltpixel bei Zoomstufe `z` → Breite/Länge.
pub fn geo(x: f64, y: f64, z: f64) -> (f64, f64) {
    let n = KACHEL_PX * 2f64.powf(z);
    let lon = x / n * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y / n)).sinh().atan().to_degrees();
    (lat, lon)
}

/// Eine Kachel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Kachel {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl Kachel {
    /// Gültig (innerhalb der Welt)?
    pub fn gueltig(&self) -> bool {
        self.z <= MAX_ZOOM && self.x < (1u32 << self.z) && self.y < (1u32 << self.z)
    }

    /// Die Kachel eine Stufe gröber, die diese enthält.
    pub fn eltern(&self) -> Option<Kachel> {
        (self.z > 0).then(|| Kachel { z: self.z - 1, x: self.x / 2, y: self.y / 2 })
    }

    /// Die Kachel der gröberen Stufe `z`, in der diese liegt (bei `z` ≥ eigener Stufe: sie selbst).
    pub fn vorfahr(&self, z: u8) -> Kachel {
        let d = self.z.saturating_sub(z);
        Kachel { z: self.z - d, x: self.x >> d, y: self.y >> d }
    }
}

/// Woher die Kacheln kommen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quelle {
    /// z. B. `https://tile.openstreetmap.org/{z}/{x}/{y}.png`
    pub vorlage: String,
    /// Pflichtangabe auf der Karte, z. B. „© OpenStreetMap-Mitwirkende“.
    pub namensnennung: String,
}

impl Quelle {
    pub fn openstreetmap() -> Self {
        Self {
            vorlage: "https://tile.openstreetmap.org/{z}/{x}/{y}.png".into(),
            namensnennung: "© OpenStreetMap".into(),
        }
    }

    pub fn url(&self, k: Kachel) -> String {
        self.vorlage.replace("{z}", &k.z.to_string()).replace("{x}", &k.x.to_string()).replace("{y}", &k.y.to_string())
    }

    /// Unterordner im Zwischenspeicher je Quelle (FNV-1a der Vorlage).
    #[cfg(feature = "netz")]
    fn ordner(&self) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in self.vorlage.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        format!("{h:016x}")
    }
}

/// Fertig geladene Kachel.
pub struct Bild {
    pub kachel: Kachel,
    pub breite: u32,
    pub hoehe: u32,
    pub rgba: Vec<u8>,
}

/// Ergebnis einer Anfrage.
pub enum Antwort {
    Fertig(Bild),
    Fehler(Kachel, String),
}

#[cfg(feature = "netz")]
/// Kacheln im Speicher dürfen so alt werden, bevor sie neu geladen werden.
const MAX_ALTER: Duration = Duration::from_secs(30 * 24 * 3600);
#[cfg(feature = "netz")]
const FAEDEN: usize = 2;

#[cfg(feature = "netz")]
/// Lädt Kacheln im Hintergrund. Anfragen werden zusammengefasst; die neuesten zuerst (was gerade sichtbar ist).
pub struct Lader {
    auftraege: Arc<Mutex<Vec<Kachel>>>,
    offen: Arc<Mutex<HashSet<Kachel>>>,
    wecker: Vec<Sender<()>>,
    antworten: Receiver<Antwort>,
}

#[cfg(feature = "netz")]
impl Lader {
    /// `speicher`: Ordner für den Zwischenspeicher (`None` = nur im Speicher). `user_agent`: Kennung der Anwendung.
    /// `nachricht`: wird nach jeder fertigen Kachel aufgerufen (z. B. Neuzeichnen anstoßen).
    pub fn neu(
        quelle: Quelle,
        speicher: Option<PathBuf>,
        user_agent: &str,
        nachricht: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let auftraege: Arc<Mutex<Vec<Kachel>>> = Arc::default();
        let offen: Arc<Mutex<HashSet<Kachel>>> = Arc::default();
        let (tx, antworten) = channel();
        let nachricht = Arc::new(nachricht);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .user_agent(user_agent)
            .timeout_global(Some(Duration::from_secs(20)))
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build()
            .into();
        let mut wecker = Vec::new();
        for _ in 0..FAEDEN {
            let (wtx, wrx) = channel::<()>();
            wecker.push(wtx);
            let (auftraege, offen, tx, nachricht, agent, quelle, speicher) = (
                auftraege.clone(),
                offen.clone(),
                tx.clone(),
                nachricht.clone(),
                agent.clone(),
                quelle.clone(),
                speicher.clone(),
            );
            std::thread::spawn(move || {
                while wrx.recv().is_ok() {
                    // Sperre nur für das Herausnehmen halten, nicht während des Ladens
                    let naechste = || auftraege.lock().ok().and_then(|mut a| a.pop());
                    while let Some(k) = naechste() {
                        let antwort = match laden(&agent, &quelle, speicher.as_deref(), k) {
                            Ok(b) => Antwort::Fertig(b),
                            Err(e) => Antwort::Fehler(k, e),
                        };
                        if let Ok(mut o) = offen.lock() {
                            o.remove(&k);
                        }
                        if tx.send(antwort).is_err() {
                            return;
                        }
                        nachricht();
                    }
                }
            });
        }
        Self { auftraege, offen, wecker, antworten }
    }

    /// Kachel anfragen (doppelte Anfragen werden ignoriert).
    pub fn anfragen(&self, k: Kachel) {
        if !k.gueltig() {
            return;
        }
        let neu = self.offen.lock().map(|mut o| o.insert(k)).unwrap_or(false);
        if neu {
            if let Ok(mut a) = self.auftraege.lock() {
                a.push(k);
            }
            for w in &self.wecker {
                let _ = w.send(());
            }
        }
    }

    /// Nicht mehr gebrauchte Anfragen verwerfen (z. B. nach starkem Verschieben), bis auf `behalten`.
    pub fn ausduennen(&self, behalten: &HashSet<Kachel>) {
        if let (Ok(mut a), Ok(mut o)) = (self.auftraege.lock(), self.offen.lock()) {
            a.retain(|k| {
                let bleibt = behalten.contains(k);
                if !bleibt {
                    o.remove(k);
                }
                bleibt
            });
        }
    }

    /// Fertige Antworten abholen.
    pub fn abholen(&self) -> Vec<Antwort> {
        self.antworten.try_iter().collect()
    }
}

#[cfg(feature = "netz")]
fn speicherpfad(speicher: &Path, quelle: &Quelle, k: Kachel) -> PathBuf {
    speicher.join(quelle.ordner()).join(k.z.to_string()).join(k.x.to_string()).join(format!("{}.png", k.y))
}

#[cfg(feature = "netz")]
fn laden(agent: &ureq::Agent, quelle: &Quelle, speicher: Option<&Path>, k: Kachel) -> Result<Bild, String> {
    let pfad = speicher.map(|s| speicherpfad(s, quelle, k));
    if let Some(p) = &pfad
        && let Ok(m) = std::fs::metadata(p)
        && m.modified().ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|a| a < MAX_ALTER)
        && let Ok(daten) = std::fs::read(p)
        && let Ok(b) = dekodieren(k, &daten)
    {
        return Ok(b);
    }
    let mut antwort = agent.get(&quelle.url(k)).call().map_err(|e| e.to_string())?;
    let daten = antwort.body_mut().with_config().limit(2_000_000).read_to_vec().map_err(|e| e.to_string())?;
    let b = dekodieren(k, &daten)?;
    if let Some(p) = pfad
        && let Some(o) = p.parent()
        && std::fs::create_dir_all(o).is_ok()
    {
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, &daten).is_ok() {
            let _ = std::fs::rename(tmp, p);
        }
    }
    Ok(b)
}

/// PNG → RGBA (8 bit), auch aus Paletten-, Grau- und RGB-Bildern.
pub fn dekodieren(k: Kachel, daten: &[u8]) -> Result<Bild, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(daten));
    dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut puffer = vec![0; r.output_buffer_size().ok_or("PNG zu groß")?];
    let info = r.next_frame(&mut puffer).map_err(|e| e.to_string())?;
    puffer.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => puffer,
        png::ColorType::GrayscaleAlpha => puffer.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect(),
        t => return Err(format!("PNG-Farbtyp {t:?} nicht erwartet")),
    };
    Ok(Bild { kachel: k, breite: info.width, hoehe: info.height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vorfahr_groeber() {
        let k = Kachel { z: 14, x: 8531, y: 5443 };
        assert_eq!(k.vorfahr(12), Kachel { z: 12, x: 2132, y: 1360 });
        assert_eq!(k.vorfahr(13), k.eltern().unwrap());
        assert_eq!(k.vorfahr(14), k);
        assert_eq!(k.vorfahr(16), k);
    }

    #[test]
    fn mercator_hin_und_zurueck() {
        // Zoom 10 bei 51,51° N / 7,47° O → Kachel x 533, y 340 (von Hand nachgerechnet)
        let (x, y) = welt(51.51, 7.47, 10.0);
        assert_eq!(((x / KACHEL_PX) as u32, (y / KACHEL_PX) as u32), (533, 340));
        let (lat, lon) = geo(x, y, 10.0);
        assert!((lat - 51.51).abs() < 1e-9 && (lon - 7.47).abs() < 1e-9);
        assert_eq!(welt(0.0, -180.0, 0.0), (0.0, 128.0));
    }

    #[test]
    fn kacheln() {
        let k = Kachel { z: 3, x: 7, y: 5 };
        assert!(k.gueltig());
        assert!(!Kachel { z: 3, x: 8, y: 0 }.gueltig());
        assert_eq!(k.eltern(), Some(Kachel { z: 2, x: 3, y: 2 }));
        assert_eq!(Quelle::openstreetmap().url(k), "https://tile.openstreetmap.org/3/7/5.png");
    }

    #[test]
    fn png_dekodieren() {
        // 2×1-RGB-Bild erzeugen und lesen
        let mut daten = Vec::new();
        {
            let mut e = png::Encoder::new(&mut daten, 2, 1);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header().unwrap().write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        }
        let b = dekodieren(Kachel { z: 0, x: 0, y: 0 }, &daten).unwrap();
        assert_eq!((b.breite, b.hoehe), (2, 1));
        assert_eq!(b.rgba, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    }

    /// Echter Abruf – nur mit `DP_NETZTEST=1`.
    #[cfg(feature = "netz")]
    #[test]
    fn echter_abruf() {
        if std::env::var_os("DP_NETZTEST").is_none() {
            return;
        }
        let d = std::env::temp_dir().join(format!("dp-kacheln-{}", std::process::id()));
        let l = Lader::neu(
            Quelle::openstreetmap(),
            Some(d.clone()),
            "DashcamPlayer-Test/0.1 (+https://github.com/DasPoseidon/DashcamPlayer)",
            || {},
        );
        let k = Kachel { z: 10, x: 533, y: 343 };
        l.anfragen(k);
        let ende = std::time::Instant::now() + Duration::from_secs(30);
        let mut fertig = None;
        while fertig.is_none() && std::time::Instant::now() < ende {
            for a in l.abholen() {
                match a {
                    Antwort::Fertig(b) => fertig = Some(b),
                    Antwort::Fehler(_, e) => panic!("{e}"),
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let b = fertig.expect("Kachel kam nicht");
        assert_eq!((b.breite, b.hoehe), (256, 256));
        assert!(speicherpfad(&d, &Quelle::openstreetmap(), k).exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
