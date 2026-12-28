//! OCR-Rückfall (Lastenheft L-6.5, Meilenstein M5): Kameras ohne eingebettete Telemetrie blenden Tempo und
//! Koordinaten oft ins Bild ein. Der Player liest diese Einblendung mit `dc_ocr::schrift`.
//!
//! Ablauf: Der Nutzer tippt eine erkannte Zeile einmal richtig ein; daraus lernt der Player die Schrift dieser
//! Kamera (gespeichert je Bildgröße im Datenordner). Danach liest er die ganze Fahrt im Hintergrund, ein Bild je
//! Sekunde, und legt das Ergebnis als Begleitdatei in den Zwischenspeicher (`ocr/`) – nie neben die Videos. Beim
//! nächsten Einlesen erscheint es wie eingebettete Telemetrie.

use crate::tesseract::{Textleser, Variante};
use dc_ocr::schrift::{Kasten, Schrift, Zeile, einblendung_in};
use dc_ocr::{Aufbereitung, Bereich, Lesung, Region};
use dp_l10n::Uebersetzer;
use egui::RichText;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Ordner für per OCR gelesene Spuren (Zwischenspeicher).
pub fn ordner() -> Option<PathBuf> {
    crate::pfade::cache().map(|d| d.join("ocr"))
}

/// Gelernte Schriften je Bildgröße (eine Kamera blendet in jeder Auflösung anders groß ein), dazu Lesebereiche von
/// Hand (`lesebereiche.json` daneben). Gesucht wird nach genauer Größe, sonst nach gleicher Form ([`passend`]).
#[derive(Debug, Default, Clone)]
pub struct Schriften {
    pub alle: BTreeMap<String, Schrift>,
    /// Lesebereich von Hand je Bildgröße; ohne Eintrag oberer und unterer Rand ([`dc_ocr::BEREICHE`]).
    pub bereiche: BTreeMap<String, Bereich>,
    /// Übernommene Vorlagen eines anderen Programms (`vorlagen.json` daneben): nur für geratene Vorschläge beim
    /// Lernen, gelesen wird mit ihnen nicht.
    pub vorlagen: Schrift,
    /// ocrs oder Tesseract für gewöhnliche Schriften (nicht gespeichert; setzt die App nach den Einstellungen).
    pub textleser: Option<Textleser>,
    pfad: Option<PathBuf>,
}

/// Ablage übernommener Vorlagen neben den Schriften.
fn vorlagen_pfad(schriften: &Path) -> PathBuf {
    schriften.with_file_name("vorlagen.json")
}

/// Rastergröße fremder Vorlagen nach der Zahl der Werte je Probe (Raster plus Seitenverhältnis).
fn fremdes_raster(werte: usize) -> Option<(usize, usize)> {
    // Pixelvorlagen der udcc-App: 10 × 16
    (werte == 10 * 16 + 1).then_some((10, 16))
}

/// Ablage der Lesebereiche neben den Schriften.
fn bereiche_pfad(schriften: &Path) -> PathBuf {
    schriften.with_file_name("lesebereiche.json")
}

/// Breite und Höhe aus einem Schlüssel wie `1280x720`.
fn masse(k: &str) -> Option<(u32, u32)> {
    let (b, h) = k.split_once('x')?;
    Some((b.parse().ok()?, h.parse().ok()?))
}

/// Größe, unter der in `karte` etwas für Bilder `b`×`h` steht: genau diese, sonst ein Bild derselben Form
/// (Seitenverhältnis auf 1 % gleich), das größte. Merkmale der Schrift sind auf die Zeilenhöhe bezogen, Lesebereiche
/// auf das Bild – so passt, was an verkleinerten Wiedergabebildern (oder Proxies) gelernt wurde, auch zum Original.
fn passend<T>(karte: &BTreeMap<String, T>, b: u32, h: u32, brauchbar: impl Fn(&T) -> bool) -> Option<(u32, u32)> {
    if karte.get(&Schriften::schluessel(b, h)).is_some_and(&brauchbar) {
        return Some((b, h));
    }
    let form = f64::from(b) / f64::from(h.max(1));
    karte
        .iter()
        .filter(|(_, v)| brauchbar(v))
        .filter_map(|(k, _)| masse(k))
        .filter(|(kb, kh)| (f64::from(*kb) / f64::from((*kh).max(1)) / form - 1.0).abs() < 0.01)
        .max_by_key(|(kb, _)| *kb)
}

fn json_lesen<T: serde::de::DeserializeOwned + Default>(p: Option<&Path>) -> T {
    p.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

impl Schriften {
    pub fn pfad() -> Option<PathBuf> {
        crate::pfade::daten().map(|d| d.join("schriften.json"))
    }

    /// Lesen; ohne Datei leer. `pfad = None`: nur im Speicher.
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let alle = json_lesen(pfad.as_deref());
        let bereiche = json_lesen(pfad.as_deref().map(bereiche_pfad).as_deref());
        let vorlagen = json_lesen(pfad.as_deref().map(vorlagen_pfad).as_deref());
        Self { alle, bereiche, vorlagen, textleser: None, pfad }
    }

    pub fn speichern(&self) -> Result<(), String> {
        let Some(p) = &self.pfad else { return Ok(()) };
        let schreiben = |p: &Path, text: String| {
            let f = |e: std::io::Error| format!("{}: {e}", p.display());
            if let Some(o) = p.parent() {
                std::fs::create_dir_all(o).map_err(f)?;
            }
            let tmp = p.with_extension("json.tmp");
            std::fs::write(&tmp, text).map_err(f)?;
            std::fs::rename(tmp, p).map_err(f)
        };
        schreiben(p, serde_json::to_string(&self.alle).expect("serialisierbar"))?;
        schreiben(&bereiche_pfad(p), serde_json::to_string(&self.bereiche).expect("serialisierbar"))?;
        let v = vorlagen_pfad(p);
        if self.vorlagen.muster.is_empty() {
            match std::fs::remove_file(&v) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", v.display())),
                _ => Ok(()),
            }
        } else {
            schreiben(&v, serde_json::to_string(&self.vorlagen).expect("serialisierbar"))
        }
    }

    /// Vorlagen eines anderen Programms übernehmen (JSON: Zeichen → Proben, je Probe Rasterwerte 0…1 und das
    /// Seitenverhältnis, z. B. die Pixelvorlagen der udcc-App). Liefert die Zahl der Zeichen; der Fehler ist ein
    /// Text zum Übersetzen.
    pub fn vorlagen_uebernehmen(&mut self, json: &str) -> Result<usize, &'static str> {
        const FALSCH: &str = "Die Datei enthält keine Vorlagen in einem bekannten Format.";
        let roh: BTreeMap<String, Vec<Vec<f32>>> = serde_json::from_str(json).map_err(|_| FALSCH)?;
        let laenge = roh.values().flatten().map(Vec::len).next().ok_or(FALSCH)?;
        let (rb, rh) = fremdes_raster(laenge).ok_or(FALSCH)?;
        let vorlagen: BTreeMap<char, Vec<Vec<f32>>> = roh
            .into_iter()
            .filter_map(|(k, v)| {
                let mut z = k.chars();
                let c = z.next().filter(|c| !c.is_whitespace() && *c != '?')?;
                z.next().is_none().then_some((c, v))
            })
            .collect();
        let s = Schrift::aus_rastern(&vorlagen, rb, rh);
        if s.muster.is_empty() {
            return Err(FALSCH);
        }
        let n = s.muster.len();
        self.vorlagen = s;
        Ok(n)
    }

    /// Lesebereich von Hand für Bilder dieser Größe (oder Form).
    pub fn bereich(&self, b: u32, h: u32) -> Option<Bereich> {
        let (b, h) = passend(&self.bereiche, b, h, |_| true)?;
        self.bereiche.get(&Self::schluessel(b, h)).copied()
    }

    /// Größe, an der für Bilder `b`×`h` eine Schrift gelernt wurde (genau diese oder gleiche Form).
    #[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
    pub fn gelernt_bei(&self, b: u32, h: u32) -> Option<(u32, u32)> {
        passend(&self.alle, b, h, |s| !s.muster.is_empty())
    }

    /// Kennung des gelernten Stands (Schriften und Lesebereiche): Ändert er sich, werden Dateien, in denen bisher
    /// nichts erkannt wurde, beim nächsten Lauf noch einmal gelesen.
    pub fn stand(&self) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(&self.alle).unwrap_or_default().hash(&mut h);
        serde_json::to_string(&self.bereiche).unwrap_or_default().hash(&mut h);
        self.textleser.is_some().hash(&mut h);
        format!("{:016x}", h.finish())
    }

    pub fn bereich_setzen(&mut self, b: u32, h: u32, bereich: Option<Bereich>) {
        match bereich {
            Some(x) => self.bereiche.insert(Self::schluessel(b, h), x),
            None => self.bereiche.remove(&Self::schluessel(b, h)),
        };
    }

    pub fn schluessel(b: u32, h: u32) -> String {
        format!("{b}x{h}")
    }

    /// Schrift für Bilder dieser Größe oder Form (leer, wenn noch nichts gelernt wurde).
    pub fn fuer(&self, b: u32, h: u32) -> Schrift {
        passend(&self.alle, b, h, |s| !s.muster.is_empty())
            .and_then(|(b, h)| self.alle.get(&Self::schluessel(b, h)))
            .cloned()
            .unwrap_or_default()
    }

    pub fn setzen(&mut self, b: u32, h: u32, s: Schrift) {
        self.alle.insert(Self::schluessel(b, h), s);
    }
}

/// Was in einem Bild gelesen wurde.
#[derive(Debug, Clone)]
pub struct Gelesen {
    /// Gewählte Aufbereitung (für den Lauf über die ganze Fahrt).
    #[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
    pub art: Aufbereitung,
    /// Zeilen mit erkanntem Text (`?` = unbekanntes Zeichen).
    pub zeilen: Vec<(Zeile, String)>,
    pub lesung: Lesung,
    /// Lesarten von Datum und Uhrzeit der Einblendung (zwei, wenn Tag und Monat vertauscht sein können).
    pub zeiten: Vec<f64>,
    /// Was Tesseract je Zeile gelesen hat (nur wenn die Werte daher stammen).
    pub tess: Vec<Option<String>>,
    /// Damit hat Tesseract gelesen – im nächsten Bild zuerst versuchen.
    #[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
    pub tess_variante: Option<Variante>,
}

/// Zeilen mit so vielen Zeichen gibt der Player Tesseract (kürzere sind Logos, Störungen).
const TESS_AB_ZEICHEN: usize = 6;

/// Ein Bild (RGBA) lesen: Einblendung finden (im Lesebereich `bereich`, sonst am oberen und unteren Rand), Zeilen
/// erkennen, Tempo, Koordinaten und Uhrzeit auswerten. Fehlen Tempo oder Position, liest – wenn vorhanden – Tesseract
/// die Zeilen (`tess`: Programm und die Aufbereitung, die zuerst versucht wird); das bessere Ergebnis zählt.
#[allow(clippy::too_many_arguments)]
pub fn bild_lesen(
    rgba: &[u8],
    b: usize,
    h: usize,
    schrift: &Schrift,
    art: Option<Aufbereitung>,
    region: &Region,
    bereich: Option<Bereich>,
    tess: Option<(&Textleser, Option<Variante>)>,
) -> Gelesen {
    let bereiche = bereich.map_or_else(|| dc_ocr::BEREICHE.to_vec(), |x| vec![x]);
    let (art, zeilen) = einblendung_in(rgba, b, h, art, &bereiche);
    let zeilen: Vec<(Zeile, String)> = zeilen
        .into_iter()
        .map(|z| {
            let t = schrift.erkennen(&z);
            (z, t)
        })
        .collect();
    let alles: Vec<&str> = zeilen.iter().map(|(_, t)| t.as_str()).collect();
    let text = alles.join(" ");
    let mut lesung = dc_ocr::auswerten(&text, region);
    let mut zeiten = dc_ocr::zeit_kandidaten(&text);
    let mut tess_texte = Vec::new();
    let mut tess_variante = None;
    if let Some((t, zuerst)) = tess
        && (lesung.kmh.is_none() || lesung.lat.is_none())
    {
        // farbige Schrift zuerst farbig, weiße zuerst hell; zuletzt bewährt vor allem anderen
        let mut reihe: Vec<Variante> = t.varianten().to_vec();
        if art == Aufbereitung::Farbig
            && let Some(i) = reihe.iter().position(|v| *v == Variante::Farbig)
        {
            reihe[..=i].rotate_right(1);
        }
        if let Some(z) = zuerst {
            reihe.retain(|v| *v != z);
            reihe.insert(0, z);
        }
        // ohne brauchbare Zeile: die Streifen des Lesebereichs ganz
        let ohne_zeilen = zeilen.iter().all(|(z, _)| z.glyphen.len() < TESS_AB_ZEICHEN);
        for v in reihe {
            let texte: Vec<Option<String>> = zeilen
                .iter()
                .map(|(z, _)| (z.glyphen.len() >= TESS_AB_ZEICHEN).then(|| t.zeile(rgba, b, h, &z.kasten, v)).flatten())
                .collect();
            let mut text = texte.iter().flatten().cloned().collect::<Vec<_>>().join(" ");
            if ohne_zeilen {
                let streifen: Vec<String> = bereiche
                    .iter()
                    .filter_map(|x| {
                        let k = Kasten {
                            x0: (x.x * b as f64) as usize,
                            y0: (x.y * h as f64) as usize,
                            x1: ((x.x + x.b) * b as f64) as usize,
                            y1: ((x.y + x.h) * h as f64) as usize,
                        };
                        t.streifen(rgba, b, h, &k, v)
                    })
                    .collect();
                text = streifen.join(" ");
            }
            let l = dc_ocr::auswerten(&text, region);
            if l.treffer() > lesung.treffer() {
                lesung = l;
                zeiten = dc_ocr::zeit_kandidaten(&text);
                tess_texte = texte;
                tess_variante = Some(v);
            }
            if lesung.kmh.is_some() && lesung.lat.is_some() {
                break;
            }
        }
    }
    Gelesen { art, zeilen, lesung, zeiten, tess: tess_texte, tess_variante }
}

/// Wo Koordinaten plausibel sind: um die GPS-Spuren der Bibliothek (±3°), sonst Mitteleuropa. Hilft der
/// Auswertung, verlesene Dezimalpunkte richtig zu setzen.
pub fn region(fahrten: &[dp_bibliothek::Fahrt]) -> Region {
    let punkte = fahrten.iter().flat_map(|f| &f.gps);
    let (mut la0, mut la1, mut lo0, mut lo1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    let mut n = 0;
    for p in punkte {
        (la0, la1, lo0, lo1) = (la0.min(p.lat), la1.max(p.lat), lo0.min(p.lon), lo1.max(p.lon));
        n += 1;
    }
    if n == 0 {
        return dc_ocr::OCR_REGION;
    }
    Region {
        lat_min: (la0 - 3.0).max(-90.0),
        lat_max: (la1 + 3.0).min(90.0),
        lon_min: (lo0 - 3.0).max(-180.0),
        lon_max: (lo1 + 3.0).min(180.0),
    }
}

/// Dateien der anderen Perspektiven derselben Aufnahme wie Clip `i` (gleiche Aufnahme-Kennung, sonst gleicher
/// Beginn) – dort steht die Einblendung oft auch, wenn sie in der Front nicht lesbar ist.
pub fn geschwister(bib: &dp_bibliothek::Bibliothek, i: usize) -> Vec<PathBuf> {
    let c = &bib.clips[i];
    bib.clips
        .iter()
        .enumerate()
        .filter(|(j, d)| *j != i && d.rolle != c.rolle && d.duplikat_von.is_none())
        .filter(|(_, d)| match (&c.aufnahme, &d.aufnahme) {
            (Some(a), Some(b)) => a == b,
            _ => c.start_s.is_some() && c.start_s == d.start_s,
        })
        .filter_map(|(_, d)| match &d.quelle {
            dp_bibliothek::Quelle::Datei(p) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

/// Feld in der OCR-Ergebnisdatei: [`Schriften::stand`] beim Lesen.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
const FELD_STAND: &str = "ocr_schriftstand";

/// Schon gelesen? Eine Ergebnisdatei mit Werten zählt immer; eine ohne nur, wenn seitdem nichts dazugelernt wurde.
fn schon_gelesen(ablage: &Path, stand: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(ablage) else { return false };
    match dc_begleit::Begleitdatei::lesen(&text) {
        Ok(b) => !b.points.is_empty() || b.weitere.get(FELD_STAND).and_then(|v| v.as_str()) == Some(stand),
        Err(_) => false,
    }
}

/// Dateien für den automatischen Lauf beim Einlesen (L-6, Automatik `ocr_beim_einlesen`) und für „Alle Fahrten
/// lesen“: Videos der Hauptperspektive ohne eigene Telemetrie, für deren Bildgröße (oder die einer anderen
/// Perspektive derselben Aufnahme) eine Schrift gelernt ist – mit Tesseract alle – und die noch nicht gelesen wurden
/// ([`schon_gelesen`]).
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
pub fn kandidaten(bib: &dp_bibliothek::Bibliothek, schriften: &Schriften, ocr: &Path) -> Vec<OcrClip> {
    let stand = schriften.stand();
    let gelernt = |c: &dp_bibliothek::Clip| {
        !schriften.fuer(u32::from(c.analyse.breite), u32::from(c.analyse.hoehe)).muster.is_empty()
    };
    bib.clips
        .iter()
        .enumerate()
        .filter(|(_, c)| c.duplikat_von.is_none() && c.rolle == dc_heuristik::Rolle::Front)
        .filter(|(_, c)| c.analyse.spur.is_none() && c.analyse.telemetrie_quelle.is_none())
        .filter_map(|(i, c)| {
            let dp_bibliothek::Quelle::Datei(p) = &c.quelle else { return None };
            let andere = geschwister(bib, i);
            let andere_gelernt = bib
                .clips
                .iter()
                .any(|d| matches!(&d.quelle, dp_bibliothek::Quelle::Datei(q) if andere.contains(q)) && gelernt(d));
            if !gelernt(c) && !andere_gelernt && schriften.textleser.is_none() {
                return None;
            }
            let ablage = dp_bibliothek::ocr_pfad(ocr, p)?;
            if schon_gelesen(&ablage, &stand) {
                return None;
            }
            Some(OcrClip { pfad: p.clone(), dauer_s: c.analyse.dauer_s?, bezug_s: c.start_s, andere })
        })
        .collect()
}

/// Eine Datei für den Lauf über eine Fahrt.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrClip {
    pub pfad: PathBuf,
    pub dauer_s: f64,
    /// Beginn laut Bibliothek (Dateiname oder Änderungszeit) – entscheidet, ob ein Datum wie `04/05/2022` Tag/Monat
    /// oder Monat/Tag meint.
    pub bezug_s: Option<f64>,
    /// Dateien der anderen Perspektiven derselben Aufnahme ([`geschwister`]): gelesen, wo die Hauptdatei nichts liefert.
    pub andere: Vec<PathBuf>,
}

/// Uhrzeit der Einblendung am Anfang einer Datei aus den Lesungen `(Zeit im Video, Lesarten)`: je Bild die
/// eindeutige Lesart oder die zum Bezug nächste, minus die Zeit im Video; davon der Median, auf Sekunden gerundet.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
pub fn startzeit(lesungen: &[(f64, Vec<f64>)], bezug_s: Option<f64>) -> Option<f64> {
    let mut starts: Vec<f64> = lesungen
        .iter()
        .filter_map(|(t, zeiten)| {
            let z = match (zeiten.as_slice(), bezug_s) {
                ([z], _) => *z,
                ([], _) | (_, None) => return None,
                (alle, Some(b)) => *alle.iter().min_by(|x, y| (*x - b - t).abs().total_cmp(&(*y - b - t).abs()))?,
            };
            Some((z - t).round())
        })
        .collect();
    starts.sort_by(f64::total_cmp);
    starts.get(starts.len() / 2).copied()
}

/// Stand eines Laufs über eine Fahrt.
#[cfg(feature = "ffmpeg")]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaufStand {
    pub fertig_s: f64,
    pub gesamt_s: f64,
    /// Sekunden mit erkanntem Tempo oder erkannter Position.
    pub treffer: usize,
    pub dateien: usize,
    pub fehler: Option<String>,
    pub ende: bool,
}

/// Eine Videodatei zum Lesen: dekodiert in der Größe, an der die Schrift gelernt wurde (sonst im Original), mit der
/// passenden Schrift und dem Lesebereich.
#[cfg(feature = "ffmpeg")]
struct Leser {
    dekoder: dp_wiedergabe::ffmpeg::FfmpegDekoder,
    schrift: Schrift,
    bereich: Option<Bereich>,
    tesseract: Option<Textleser>,
    /// Aufbereitung, mit der Tesseract zuletzt gelesen hat.
    variante: Option<Variante>,
    /// Bilder in Folge, in denen Tesseract nichts fand.
    leer_in_folge: usize,
    /// Gelesene Bilder.
    bilder: usize,
    /// Bildgröße beim Lesen.
    masse: (u32, u32),
    /// Zeilen, die der Lauf aus stimmigen Tesseract-Lesungen oder der Uhrzeit in die Schrift übernommen hat
    /// ([`TESS_LERNEN_BIS`]).
    dazugelernt: usize,
    /// Beginn der Datei laut Bibliothek: Uhrzeit, die die Einblendung ungefähr zeigt ([`Leser::zeit_lernen`]).
    bezug_s: Option<f64>,
}

/// So viele Zeilen übernimmt ein Lauf aus Tesseract in die (nicht gespeicherte) Schrift: Danach liest er die
/// meisten Bilder ohne Tesseract – viel schneller.
#[cfg(feature = "ffmpeg")]
const TESS_LERNEN_BIS: usize = 20;

/// So viele Zeichen von Datum und Uhrzeit muss die Schrift schon richtig lesen, bevor der Lauf die übrigen aus der
/// Zeit der Datei dazulernt.
#[cfg(feature = "ffmpeg")]
const ZEIT_LERNEN_AB: usize = 6;

/// Findet Tesseract in so vielen Bildern einer Datei in Folge nichts, versucht der Lauf es nur noch in jedem
/// [`TESS_SELTEN`]-ten Bild (Perspektive ohne Einblendung, Nachtbild) – spart den Großteil der Rechenzeit.
#[cfg(feature = "ffmpeg")]
const TESS_AUFGEBEN_NACH: usize = 10;
#[cfg(feature = "ffmpeg")]
const TESS_SELTEN: usize = 10;

#[cfg(feature = "ffmpeg")]
impl Leser {
    fn oeffnen(pfad: &Path, schriften: &Schriften) -> Result<Self, String> {
        use dp_wiedergabe::Dekoder;
        use dp_wiedergabe::ffmpeg::FfmpegDekoder;
        let d = FfmpegDekoder::oeffnen(pfad, None).map_err(|e| e.0)?;
        let i = d.info();
        let d = match schriften.gelernt_bei(i.breite, i.hoehe) {
            Some((b, _)) if b < i.breite => FfmpegDekoder::oeffnen(pfad, Some(b)).map_err(|e| e.0)?,
            _ => d,
        };
        let i = d.info();
        Ok(Self {
            schrift: schriften.fuer(i.breite, i.hoehe),
            bereich: schriften.bereich(i.breite, i.hoehe),
            tesseract: schriften.textleser.clone(),
            variante: None,
            leer_in_folge: 0,
            bilder: 0,
            masse: (i.breite, i.hoehe),
            dazugelernt: 0,
            bezug_s: None,
            dekoder: d,
        })
    }

    /// Fehlen der gelernten Schrift noch Ziffern, Datum und Uhrzeit am Zeilenanfang aus der Zeit der Datei
    /// dazulernen ([`zeit_vorschlag`]) – die Sekunden laufen in einer Minute alle Ziffern durch. Nur, wenn alle
    /// Zeichen, die die Schrift schon kennt (mindestens [`ZEIT_LERNEN_AB`]), richtig gelesen sind; sonst zeigt die
    /// Kamera eine andere Zeit (Zeitzone). Unbekannte Ziffern liest die Schrift als „?“ oder als ähnliche bekannte
    /// („3“ als „8“) – das ist dort kein Widerspruch. `true`, wenn etwas gelernt wurde.
    fn zeit_lernen(&mut self, g: &Gelesen, zeit_s: f64) -> bool {
        let Some(bezug) = self.bezug_s else { return false };
        if self.schrift.muster.is_empty() || self.dazugelernt >= TESS_LERNEN_BIS {
            return false;
        }
        // schnell: kennt die Schrift schon alle Zeichen der erwarteten Zeit, gibt es nichts zu lernen
        let kennt = |c: char| c.is_whitespace() || self.schrift.muster.contains_key(&c);
        if zeit_texte(bezug + zeit_s).iter().all(|t| t.chars().all(kennt)) {
            return false;
        }
        let mut gelernt = false;
        for (z, _) in &g.zeilen {
            let Some((n, vorschlag)) = zeit_vorschlag(z, bezug + zeit_s) else { continue };
            let Some(teil) = z.teil(0, n) else { continue };
            let gelesen: Vec<char> = self.schrift.lesen(&teil).0.chars().filter(|c| !c.is_whitespace()).collect();
            let soll: Vec<char> = vorschlag.chars().filter(|c| !c.is_whitespace()).collect();
            let richtig = gelesen.iter().zip(&soll).filter(|(g, s)| g == s).count();
            let neu = soll.iter().filter(|c| !self.schrift.muster.contains_key(c)).count();
            if gelesen.len() != soll.len()
                || richtig < ZEIT_LERNEN_AB
                || neu == 0
                || gelesen.iter().zip(&soll).any(|(g, s)| g != s && self.schrift.muster.contains_key(s))
            {
                continue;
            }
            // die Stunde nie: eine andere Zeitzone verschiebt nur sie (Minuten und Sekunden passen trotzdem)
            let stunde = vorschlag.len() - 8;
            let lern: String =
                vorschlag.char_indices().map(|(i, c)| if i == stunde || i == stunde + 1 { '?' } else { c }).collect();
            if self.schrift.lernen(&teil, &lern).is_ok() {
                self.dazugelernt += 1;
                gelernt = true;
            }
        }
        gelernt
    }

    /// Bild bei `t` lesen: (Zeit des Bildes, Ergebnis).
    fn lesen(&mut self, t: f64, art: Option<Aufbereitung>, region: &Region) -> Option<(f64, Gelesen)> {
        use dp_wiedergabe::Dekoder;
        self.dekoder.suchen(t).ok()?;
        let bild = self.dekoder.naechstes().ok()??;
        self.bilder += 1;
        let selten = self.leer_in_folge >= TESS_AUFGEBEN_NACH && !self.bilder.is_multiple_of(TESS_SELTEN);
        let tess = self.tesseract.as_ref().filter(|_| !selten).map(|t| (t, self.variante));
        let (b, h) = (bild.breite as usize, bild.hoehe as usize);
        let versucht = tess.is_some();
        let mut g = bild_lesen(&bild.rgba, b, h, &self.schrift, art, region, self.bereich, tess);
        if self.zeit_lernen(&g, bild.zeit_s) {
            g = bild_lesen(&bild.rgba, b, h, &self.schrift, art, region, self.bereich, None);
        }
        if g.tess_variante.is_some() {
            self.variante = g.tess_variante;
            self.leer_in_folge = 0;
            // vollständig und in sich stimmig gelesen (gleiche Zeichen sehen gleich aus): in die Schrift des Laufs
            // (nur die Position: manche Kameras zeigen das Tempo in einer Form, die die Auswertung nicht kennt)
            if g.lesung.lat.is_some() {
                for ((z, _), t) in g.zeilen.iter().zip(&g.tess) {
                    let Some(t) = t else { continue };
                    if self.dazugelernt >= TESS_LERNEN_BIS {
                        break;
                    }
                    if z.stimmigkeit(t).is_some_and(|(_, nein)| nein == 0)
                        && !widerspricht(&self.schrift, z, t)
                        && self.schrift.lernen(z, t).is_ok()
                    {
                        self.dazugelernt += 1;
                        continue;
                    }
                    // sonst Wort für Wort (ein Bruchstück verdirbt nur sein Wort)
                    for (von, bis, wort) in wortweise(z, t) {
                        if let Some(teil) = z.teil(von, bis)
                            && teil.stimmigkeit(&wort).is_some_and(|(_, nein)| nein == 0)
                            && !widerspricht(&self.schrift, &teil, &wort)
                            && self.schrift.lernen(&teil, &wort).is_ok()
                        {
                            self.dazugelernt += 1;
                        }
                    }
                }
            }
        } else if versucht && g.lesung.treffer() == 0 {
            self.leer_in_folge += 1;
        }
        Some((bild.zeit_s, g))
    }
}

/// Liest alle Dateien einer Fahrt im Hintergrund (ein Bild je Sekunde).
#[cfg(feature = "ffmpeg")]
pub struct Lauf {
    stand: std::sync::Arc<std::sync::Mutex<LaufStand>>,
    abbrechen: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(feature = "ffmpeg")]
impl Lauf {
    /// Ergebnisse je Video nach [`dp_bibliothek::ocr_pfad`] in `ziel` – auch ohne Treffer (eine Datei ohne Werte
    /// merkt, dass die Datei mit diesem Stand der Schriften schon gelesen ist). `art`: `None` = je Bild die beste
    /// Aufbereitung (für die anderen Perspektiven immer). Liefert ein Bild der Hauptdatei nichts, werden die anderen
    /// Perspektiven derselben Aufnahme zur selben Zeit gelesen.
    pub fn starten(
        clips: Vec<OcrClip>,
        schriften: Schriften,
        art: Option<Aufbereitung>,
        region: Region,
        ziel: PathBuf,
        ctx: &egui::Context,
    ) -> Self {
        use std::sync::atomic::Ordering;
        let gesamt_s = clips.iter().map(|c| c.dauer_s).sum();
        let stand = std::sync::Arc::new(std::sync::Mutex::new(LaufStand { gesamt_s, ..Default::default() }));
        let abbrechen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (st, ab, ctx) = (stand.clone(), abbrechen.clone(), ctx.clone());
        let schriftstand = schriften.stand();
        std::thread::spawn(move || {
            let mut schriften = schriften;
            let melden = |f: &dyn Fn(&mut LaufStand)| {
                if let Ok(mut s) = st.lock() {
                    f(&mut s);
                }
                ctx.request_repaint();
            };
            let werte = |g: &Gelesen| g.lesung.kmh.is_some() || g.lesung.lat.is_some();
            let (mut bisher, mut treffer_bisher) = (0.0, 0);
            for OcrClip { pfad, dauer_s: dauer, bezug_s, andere } in clips {
                let mut punkte = Vec::new();
                let mut punkt_zeiten = Vec::new();
                let mut zeiten = Vec::new();
                match Leser::oeffnen(&pfad, &schriften) {
                    Ok(mut haupt) => {
                        haupt.bezug_s = bezug_s;
                        // andere Perspektiven erst bei Bedarf öffnen (None = noch nicht versucht)
                        let mut weitere: Vec<Option<Option<Leser>>> = andere.iter().map(|_| None).collect();
                        let mut t = 0.0;
                        while t < dauer {
                            if ab.load(Ordering::Relaxed) {
                                return;
                            }
                            let mut g = haupt.lesen(t, art, &region);
                            if !g.as_ref().is_some_and(|(_, g)| werte(g)) {
                                for (k, p) in andere.iter().enumerate() {
                                    let l = weitere[k].get_or_insert_with(|| {
                                        Leser::oeffnen(p, &schriften)
                                            .ok()
                                            .filter(|l| !l.schrift.muster.is_empty() || l.tesseract.is_some())
                                            .map(|l| Leser { bezug_s, ..l })
                                    });
                                    if let Some(l) = l
                                        && let Some(g2) = l.lesen(t, None, &region).filter(|(_, g)| werte(g))
                                    {
                                        g = Some(g2);
                                        break;
                                    }
                                }
                            }
                            if let Some((zeit_s, g)) = g {
                                if !g.zeiten.is_empty() {
                                    zeiten.push((zeit_s, g.zeiten));
                                }
                                let l = g.lesung;
                                if l.kmh.is_some() || l.lat.is_some() {
                                    punkt_zeiten.push(zeit_s);
                                    punkte.push(dc_begleit::Punkt {
                                        time: Some(dc_begleit::clipzeit((zeit_s.max(0.0) * 1000.0) as u64)),
                                        lat: l.lat,
                                        lon: l.lon,
                                        speed: l.kmh,
                                        speed_ref: l.kmh.map(|_| "K".into()),
                                        ..Default::default()
                                    });
                                }
                            }
                            t += 1.0;
                            let (f, n) = (bisher + t.min(dauer), treffer_bisher + punkte.len());
                            melden(&|s| {
                                s.fertig_s = f;
                                s.treffer = n;
                            });
                        }
                        // aus Tesseract Gelerntes gilt für die weiteren Dateien des Laufs (gespeichert wird es nicht)
                        if haupt.dazugelernt > 0 {
                            schriften.setzen(haupt.masse.0, haupt.masse.1, haupt.schrift.clone());
                        }
                    }
                    Err(e) => {
                        let text = format!("{}: {e}", pfad.display());
                        melden(&|s| s.fehler = Some(text.clone()));
                    }
                }
                bisher += dauer;
                treffer_bisher += punkte.len();
                treppe_glaetten(&mut punkte, &punkt_zeiten);
                // ein Ergebnis mit Werten nie durch eines ohne ersetzen (z. B. neu gelesen ohne Tesseract)
                let ablage = dp_bibliothek::ocr_pfad(&ziel, &pfad).filter(|a| {
                    !punkte.is_empty()
                        || !std::fs::read_to_string(a)
                            .ok()
                            .and_then(|t| dc_begleit::Begleitdatei::lesen(&t).ok())
                            .is_some_and(|b| !b.points.is_empty())
                });
                if let Some(ablage) = ablage {
                    let name = pfad.file_name().map(|n| n.to_string_lossy().into_owned());
                    let mut b = dc_begleit::Begleitdatei::neu(name, "ocr", punkte);
                    b.app = Some("DashcamPlayer".into());
                    b.zeitbezug = Some("clip".into());
                    b.speed_unit = Some("km/h".into());
                    b.weitere.insert(FELD_STAND.into(), schriftstand.clone().into());
                    if let Some(z) = startzeit(&zeiten, bezug_s) {
                        b.weitere.insert(dp_bibliothek::FELD_EINBLENDUNG_START.into(), dc_ocr::zeit_iso(z).into());
                    }
                    let geschrieben =
                        std::fs::create_dir_all(&ziel).and_then(|()| std::fs::write(&ablage, b.schreiben()));
                    if let Err(e) = geschrieben {
                        let text = format!("{}: {e}", ablage.display());
                        melden(&|s| s.fehler = Some(text.clone()));
                    }
                }
                melden(&|s| s.dateien += 1);
            }
            melden(&|s| s.ende = true);
        });
        Self { stand, abbrechen }
    }

    pub fn stand(&self) -> LaufStand {
        self.stand.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

#[cfg(feature = "ffmpeg")]
impl Drop for Lauf {
    fn drop(&mut self) {
        self.abbrechen.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Was der Dialog vom Hauptfenster möchte.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
pub enum Wunsch {
    /// Ein Lauf ist fertig: Bibliothek neu einlesen (aus dem Zwischenspeicher), damit die Spur erscheint.
    Auffrischen,
}

/// Eine Perspektive für den Dialog: das gezeigte Bild und – zum Lesen in voller Auflösung – Datei und Zeit darin.
pub struct OcrQuelle {
    pub rolle: dc_heuristik::Rolle,
    pub bild: Option<dp_wiedergabe::Bild>,
    #[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
    pub datei: Option<(PathBuf, f64)>,
    /// Uhrzeit, die die Einblendung ungefähr zeigen sollte (Dateizeit plus Zeit im Video, s seit 1970).
    pub erwartet_s: Option<f64>,
}

/// Widerspricht `text` (von Tesseract) dem, was die gelernte Schrift in der Zeile sicher liest? Tesseract liest
/// gelegentlich „1“ als „7“ – gelernt, würde die Schrift das danach überall so lesen (Desktop-Test D-15). Lässt sich
/// nicht Zeichen für Zeichen vergleichen (andere Zahl der Zeichen) und kennt die Schrift schon etwas: lieber nicht
/// lernen.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
fn widerspricht(schrift: &Schrift, zeile: &Zeile, text: &str) -> bool {
    if schrift.muster.is_empty() {
        return false;
    }
    let gelesen: Vec<char> = schrift.lesen(zeile).0.chars().filter(|c| !c.is_whitespace()).collect();
    let soll: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    gelesen.len() != soll.len() || gelesen.iter().zip(&soll).any(|(g, s)| *g != '?' && g != s)
}

/// Manche Kameras erneuern die Position in der Einblendung nur alle paar Sekunden (die Uhrzeit jede Sekunde): Die
/// Spur wird eine Treppe mit großen Sprüngen. Bleibt die Position typischerweise 3 Bilder und länger gleich, gilt
/// jeweils der erste Punkt einer Stufe; die Punkte dazwischen werden linear zum Anfang der nächsten Stufe
/// verschoben (nicht über Lücken von mehr als [`TREPPE_LUECKE_BIS`] s, die letzte Stufe bleibt).
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
fn treppe_glaetten(punkte: &mut [dc_begleit::Punkt], zeiten: &[f64]) {
    let stufen_von = |punkte: &[dc_begleit::Punkt]| {
        let mit_pos: Vec<usize> =
            (0..punkte.len()).filter(|i| punkte[*i].lat.is_some() && punkte[*i].lon.is_some()).collect();
        // Stufen: Anfang (Index in mit_pos) gleicher Positionen in Folge
        let mut stufen: Vec<usize> = Vec::new();
        for (k, &i) in mit_pos.iter().enumerate() {
            if k == 0 || (punkte[i].lat, punkte[i].lon) != (punkte[mit_pos[k - 1]].lat, punkte[mit_pos[k - 1]].lon) {
                stufen.push(k);
            }
        }
        (mit_pos, stufen)
    };
    let (mit_pos, stufen) = stufen_von(punkte);
    if stufen.len() < 3 {
        return;
    }
    let mut laengen: Vec<usize> = stufen.windows(2).map(|w| w[1] - w[0]).collect();
    laengen.sort_unstable();
    let ueblich = laengen[laengen.len() / 2];
    if ueblich < 3 {
        return;
    }
    // eine einzelne abweichende Sekunde mitten in einer Treppe ist eine Fehllesung („1“ als „7“): verwerfen, statt sie
    // auf die Nachbarsekunden zu verteilen
    let mut grenzen = stufen.clone();
    grenzen.push(mit_pos.len());
    for w in grenzen.windows(2).skip(1) {
        if w[1] - w[0] == 1 && w[1] < mit_pos.len() {
            let i = mit_pos[w[0]];
            punkte[i].lat = None;
            punkte[i].lon = None;
        }
    }
    let (mit_pos, stufen) = stufen_von(punkte);
    for (n, w) in stufen.windows(2).enumerate() {
        let (a, b) = (mit_pos[w[0]], mit_pos[w[1]]);
        let tb = zeiten[b];
        // die erste Stufe ist am Dateianfang meist angeschnitten: mit der üblichen Länge rechnen
        let ta = if n == 0 { zeiten[a].min(tb - ueblich as f64) } else { zeiten[a] };
        if tb - ta > TREPPE_LUECKE_BIS || tb <= ta {
            continue;
        }
        let (Some(la0), Some(lo0), Some(la1), Some(lo1)) = (punkte[a].lat, punkte[a].lon, punkte[b].lat, punkte[b].lon)
        else {
            continue;
        };
        for &i in &mit_pos[w[0]..w[1]] {
            let f = (zeiten[i] - ta) / (tb - ta);
            punkte[i].lat = Some(((la0 + (la1 - la0) * f) * 1e6).round() / 1e6);
            punkte[i].lon = Some(((lo0 + (lo1 - lo0) * f) * 1e6).round() / 1e6);
        }
    }
}

#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
/// Größte Lücke zwischen zwei Stufen, über die [`treppe_glaetten`] verschiebt.
const TREPPE_LUECKE_BIS: f64 = 15.0;

/// Text einer anderen Erkennung Wort für Wort den Wörtern der Zeile zuordnen (Wörter durch Leerzeichen getrennt):
/// (erster Teil, Ende, Wort) – nur wenn die Zahl der Wörter übereinstimmt. So schadet ein Bruchstück oder eine
/// Störung nur dem eigenen Wort.
fn wortweise(zeile: &Zeile, text: &str) -> Vec<(usize, usize, String)> {
    let mut grenzen: Vec<usize> = (1..zeile.glyphen.len()).filter(|i| zeile.leer_vor[*i]).collect();
    grenzen.insert(0, 0);
    grenzen.push(zeile.glyphen.len());
    let woerter: Vec<&str> = text.split_whitespace().collect();
    if woerter.len() + 1 != grenzen.len() {
        return Vec::new();
    }
    grenzen.windows(2).zip(woerter).map(|(g, w)| (g[0], g[1], w.to_string())).collect()
}

/// Datum und Uhrzeit `t` (s seit 1970) in den üblichen Schreibweisen von Dashcams.
fn zeit_texte(t: f64) -> Vec<String> {
    let iso = dc_ocr::zeit_iso(t);
    let (j, m, d, uhr) = (&iso[0..4], &iso[5..7], &iso[8..10], &iso[11..19]);
    [
        format!("{d}/{m}/{j}"),
        format!("{m}/{d}/{j}"),
        format!("{j}/{m}/{d}"),
        format!("{j}-{m}-{d}"),
        format!("{d}.{m}.{j}"),
        format!("{d}-{m}-{j}"),
        format!("{j}.{m}.{d}"),
    ]
    .into_iter()
    .map(|datum| format!("{datum} {uhr}"))
    .collect()
}

/// Datum und Uhrzeit am Anfang der Zeile vorschlagen, ohne gelernte Schrift: Die Einblendung zeigt ungefähr
/// `erwartet_s` (wenige Sekunden Abweichung). Probiert die üblichen Schreibweisen und nimmt die, bei der gleiche
/// Ziffern gleich und verschiedene verschieden aussehen ([`Zeile::stimmigkeit`]). Liefert die Zahl der Teile der
/// Zeile und den Text.
fn zeit_vorschlag(zeile: &Zeile, erwartet_s: f64) -> Option<(usize, String)> {
    let n_alle = zeile.glyphen.len();
    let mut beste: Option<(i64, usize, String)> = None;
    for dt in [0i64, -1, 1, -2, 2, -3, 3] {
        for text in zeit_texte(erwartet_s + dt as f64) {
            let k = text.chars().filter(|c| !c.is_whitespace()).count();
            for n in k..=(k + 8).min(n_alle) {
                // endet an einem Leerzeichen oder am Ende der Zeile
                if n < n_alle && !zeile.leer_vor[n] {
                    continue;
                }
                let Some((ja, nein)) = zeile.teil(0, n).and_then(|t| t.stimmigkeit(&text)) else { continue };
                if nein > 0 || ja < 4 {
                    continue;
                }
                let wert = ja as i64 * 10 - dt.abs();
                if beste.as_ref().is_none_or(|(w, _, _)| wert > *w) {
                    beste = Some((wert, n, text.clone()));
                }
            }
        }
    }
    beste.map(|(_, n, t)| (n, t))
}

impl OcrQuelle {
    /// Bild zum Lesen: aus der Datei in voller Auflösung (mit FFmpeg), sonst das gezeigte (oft verkleinert).
    fn holen(&self) -> Option<(std::sync::Arc<Vec<u8>>, u32, u32)> {
        #[cfg(feature = "ffmpeg")]
        if let Some((pfad, t)) = &self.datei {
            use dp_wiedergabe::Dekoder;
            let bild = dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen(pfad, None)
                .ok()
                .and_then(|mut d| d.suchen(*t).ok().and_then(|()| d.naechstes().ok().flatten()));
            if let Some(b) = bild {
                return Some((b.rgba, b.breite, b.hoehe));
            }
        }
        self.bild.as_ref().map(|b| (b.rgba.clone(), b.breite, b.hoehe))
    }
}

/// Fenster „GPS aus der Einblendung lesen“.
pub struct Dialog {
    pub offen: bool,
    /// Perspektive, aus der gelesen wird: `None` = automatisch (Front, sonst die erste mit Einblendung).
    rolle: Option<dc_heuristik::Rolle>,
    /// Perspektive des gelesenen Bildes.
    gelesen_von: Option<dc_heuristik::Rolle>,
    /// Uhrzeit, die das gelesene Bild ungefähr zeigen sollte ([`OcrQuelle::erwartet_s`]).
    erwartet_s: Option<f64>,
    /// Aufbereitung: `None` = automatisch.
    art: Option<Aufbereitung>,
    gelesen: Option<Gelesen>,
    /// Bild, aus dem gelesen wurde (RGBA, Breite, Höhe).
    bild: Option<(std::sync::Arc<Vec<u8>>, u32, u32)>,
    /// Je Zeile die Eingabe Zeichen für Zeichen.
    eingaben: Vec<Eingabe>,
    texturen: Vec<Option<egui::TextureHandle>>,
    /// Ganzes Bild verkleinert, zum Aufziehen des Lesebereichs.
    vorschau: Option<egui::TextureHandle>,
    meldung: Option<(String, bool)>,
    /// Laufender Lauf und Zahl seiner Dateien.
    #[cfg(feature = "ffmpeg")]
    lauf: Option<(Lauf, usize)>,
    /// Dateien aller Fahrten, die sich lesen lassen ([`kandidaten`]); `None` = neu bestimmen (das Hauptfenster
    /// füllt es).
    pub alle: Option<Vec<OcrClip>>,
}

/// Ein Teil der Zeile in der Eingabe.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Zelle {
    /// Noch unbekannt („?“).
    Offen,
    /// Vom Player erkannt – aus der gelernten Schrift oder weil es wie ein schon getipptes Zeichen aussieht.
    Vorschlag(char),
    /// Geraten aus übernommenen Vorlagen ([`Schriften::vorlagen`]) – zu prüfen, wird aber wie ein Vorschlag gelernt.
    Geraten(char),
    /// Vom Nutzer getippt.
    Getippt(char),
    /// Bruchstück: gehört zum Zeichen davor.
    Dazu,
    /// Kein Zeichen (Störung), wird nicht gelernt.
    Weg,
}

/// Bis zu diesem Abstand ([`Schrift::bestes`]) schlägt der Player ein gerade getipptes Zeichen für eine andere
/// Stelle vor.
const VORSCHLAG_BIS: f32 = 0.1;

/// Bis zu diesem Abstand rät der Player ein Zeichen aus übernommenen Vorlagen (anders ausgeschnitten als die eigenen
/// Muster, daher großzügiger als [`dc_ocr::ERKANNT_BIS`]).
const GERATEN_BIS: f32 = 0.25;

/// Eingabe einer Zeile: je Teil der Zeile eine Zelle; getippt wird in die ausgewählte.
#[derive(Clone, Debug, PartialEq)]
struct Eingabe {
    zellen: Vec<Zelle>,
    auswahl: usize,
}

impl Eingabe {
    /// Aus der Erkennung: erkannte Zeichen als Vorschlag, Bruchstücke eines Zeichens als „Dazu“; Unbekanntes aus den
    /// übernommenen Vorlagen geraten.
    fn aus(schrift: &Schrift, vorlagen: &Schrift, zeile: &Zeile) -> Self {
        let (t, laeufe) = schrift.lesen(zeile);
        let mut zellen = Vec::with_capacity(zeile.glyphen.len());
        for (c, l) in t.chars().filter(|c| !c.is_whitespace()).zip(laeufe) {
            zellen.push(match c {
                '?' => geraten(vorlagen, &zeile.glyphen[zellen.len()]).map_or(Zelle::Offen, Zelle::Geraten),
                c => Zelle::Vorschlag(c),
            });
            zellen.extend(std::iter::repeat_n(Zelle::Dazu, l.saturating_sub(1)));
        }
        Self { zellen, auswahl: 0 }
    }

    /// Text einer anderen Erkennung (Tesseract) übernehmen: den Teilen der Zeile zuordnen ([`Schrift::zuordnen`])
    /// und Unbekanntes als geraten vorbelegen – geht die Zuordnung nicht auf, bleibt alles, wie es ist.
    fn uebernehmen(&mut self, schrift: &Schrift, zeile: &Zeile, text: &str) {
        if !self.bereich_uebernehmen(schrift, zeile, 0, zeile.glyphen.len(), text) {
            for (von, bis, wort) in wortweise(zeile, text) {
                self.bereich_uebernehmen(schrift, zeile, von, bis, &wort);
            }
        }
    }

    /// Wie [`Eingabe::uebernehmen`], aber nur für die ersten `n` Teile der Zeile.
    fn uebernehmen_bis(&mut self, schrift: &Schrift, zeile: &Zeile, n: usize, text: &str) {
        self.bereich_uebernehmen(schrift, zeile, 0, n, text);
    }

    /// Text für die Teile `von..bis` übernehmen; `false`, wenn er nicht aufgeht.
    fn bereich_uebernehmen(&mut self, schrift: &Schrift, zeile: &Zeile, von: usize, bis: usize, text: &str) -> bool {
        if bis > self.zellen.len()
            || von >= bis
            || self.zellen[von..bis].iter().any(|z| matches!(z, Zelle::Getippt(_) | Zelle::Weg))
            || self.zellen[von] == Zelle::Dazu
            || self.zellen.get(bis) == Some(&Zelle::Dazu)
        {
            return false;
        }
        let Some(teil) = zeile.teil(von, bis) else { return false };
        let Some(laeufe) = schrift.zuordnen(&teil, text) else { return false };
        let zeichen: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        if laeufe.len() != zeichen.len() || laeufe.iter().sum::<usize>() != bis - von {
            return false;
        }
        let mut zellen = self.zellen[..von].to_vec();
        for (c, l) in zeichen.into_iter().zip(laeufe) {
            // was die gelernte Schrift genauso liest, bleibt ein sicherer Vorschlag
            let start = zellen.len();
            zellen.push(match self.zellen[start] {
                Zelle::Vorschlag(v) if v == c => Zelle::Vorschlag(c),
                _ => Zelle::Geraten(c),
            });
            zellen.extend(std::iter::repeat_n(Zelle::Dazu, l - 1));
        }
        zellen.extend_from_slice(&self.zellen[bis..]);
        self.zellen = zellen;
        true
    }

    /// Nach neuem Lesen: Was der Nutzer getippt oder markiert hat, bleibt (gleiche Zeile vorausgesetzt); nur noch
    /// unbekannte Zeichen übernehmen die neuen Vorschläge. Ohne Getipptes gilt die neue Eingabe.
    fn mischen(&self, neu: Eingabe) -> Eingabe {
        if neu.zellen.len() != self.zellen.len() {
            return neu;
        }
        if !self.zellen.iter().any(|z| matches!(z, Zelle::Getippt(_) | Zelle::Weg)) {
            return Eingabe { auswahl: self.auswahl, ..neu };
        }
        let mut zellen = self.zellen.clone();
        for i in 0..zellen.len() {
            let einzeln = |zs: &[Zelle]| zs.get(i + 1) != Some(&Zelle::Dazu);
            if matches!(zellen[i], Zelle::Offen | Zelle::Geraten(_))
                && matches!(neu.zellen[i], Zelle::Vorschlag(_) | Zelle::Geraten(_))
                && einzeln(&zellen)
                && einzeln(&neu.zellen)
            {
                zellen[i] = neu.zellen[i];
            }
        }
        Eingabe { zellen, auswahl: self.auswahl }
    }

    /// Je Zeichen: erste Zelle und Zahl der Zellen.
    fn laeufe(&self) -> Vec<(usize, usize)> {
        let mut aus: Vec<(usize, usize)> = Vec::new();
        for (i, z) in self.zellen.iter().enumerate() {
            match (z, aus.last_mut()) {
                (Zelle::Dazu, Some(l)) => l.1 += 1,
                _ => aus.push((i, 1)),
            }
        }
        aus
    }

    /// Erste Zelle des Zeichens, zu dem Zelle `i` gehört.
    fn anfang(&self, mut i: usize) -> usize {
        while i > 0 && self.zellen[i] == Zelle::Dazu {
            i -= 1;
        }
        i
    }

    /// Zeichen der Zelle `i` (für Text und Lernen); `None` = unbekannt, kein Zeichen oder Bruchstück.
    fn zeichen(&self, i: usize) -> Option<char> {
        match self.zellen[i] {
            Zelle::Getippt(c) | Zelle::Vorschlag(c) | Zelle::Geraten(c) => Some(c),
            _ => None,
        }
    }

    /// Nächstes Zeichen nach Zelle `i` (Bruchstücke übersprungen); am Ende bleibt es bei `i`.
    fn naechstes(&self, i: usize) -> usize {
        (i + 1..self.zellen.len()).find(|j| self.zellen[*j] != Zelle::Dazu).unwrap_or(i)
    }

    /// Zeichen eintippen: ersetzt das ausgewählte und geht weiter.
    fn tippen(&mut self, c: char) {
        if let Some(z) = self.zellen.get_mut(self.auswahl) {
            *z = if c == '?' { Zelle::Offen } else { Zelle::Getippt(c) };
            self.auswahl = self.naechstes(self.auswahl);
        }
    }

    /// Rücktaste: das Zeichen davor wieder „?“ (am Ende der Zeile, wo die Auswahl nach dem Tippen stehen bleibt,
    /// das letzte).
    fn zurueck(&mut self) {
        let a = self.anfang(self.auswahl);
        let am_ende = self.naechstes(a) == a && matches!(self.zellen.get(a), Some(Zelle::Getippt(_)));
        let ziel = if am_ende || a == 0 { a } else { self.anfang(a - 1) };
        if let Some(z) = self.zellen.get_mut(ziel) {
            *z = Zelle::Offen;
            self.auswahl = ziel;
        }
    }

    /// Ausgewählten Teil als kein Zeichen bzw. als Bruchstück des Zeichens davor markieren, dann weiter.
    fn markieren(&mut self, z: Zelle) {
        if self.auswahl < self.zellen.len() && (z != Zelle::Dazu || self.auswahl > 0) {
            self.zellen[self.auswahl] = z;
            self.auswahl = self.naechstes(self.auswahl);
        }
    }

    /// Die Zeile mit vereinten Bruchstücken und der Text zum Lernen („?“ = nicht lernen).
    fn zum_lernen(&self, zeile: &Zeile) -> Option<(Zeile, String)> {
        let l = self.laeufe();
        let v = zeile.vereint(&l.iter().map(|(_, n)| *n).collect::<Vec<_>>())?;
        Some((v, l.iter().map(|(i, _)| self.zeichen(*i).unwrap_or('?')).collect()))
    }

    /// Vorschläge erneuern: Was getippt ist, auf gleich aussehende Stellen übertragen (dazu die gelernte Schrift).
    fn vorschlagen(&mut self, schrift: &Schrift, zeile: &Zeile) {
        let l = self.laeufe();
        let Some(v) = zeile.vereint(&l.iter().map(|(_, n)| *n).collect::<Vec<_>>()) else { return };
        let getippt: String = l
            .iter()
            .map(|(i, _)| match self.zellen[*i] {
                Zelle::Getippt(c) => c,
                _ => '?',
            })
            .collect();
        let mut s = schrift.clone();
        if s.lernen(&v, &getippt).is_err() {
            return;
        }
        // Vorschlag aus der gelernten Schrift wie beim Lesen; aus gerade Getipptem nur, wenn es fast gleich aussieht
        // (mit nur einem Muster je Zeichen läge sonst z. B. eine „6“ nah genug an einer „8“)
        for ((i, _), g) in l.iter().zip(&v.glyphen) {
            let alt = self.zellen[*i];
            if matches!(alt, Zelle::Offen | Zelle::Vorschlag(_) | Zelle::Geraten(_)) {
                let neu = match (schrift.zeichen(g), s.bestes(g)) {
                    (Some(c), _) => Some(c),
                    (None, Some((c, d))) if d <= VORSCHLAG_BIS => Some(c),
                    _ => None,
                };
                self.zellen[*i] = match (neu, alt) {
                    (Some(c), _) => Zelle::Vorschlag(c),
                    (None, Zelle::Geraten(c)) => Zelle::Geraten(c),
                    (None, _) => Zelle::Offen,
                };
            }
        }
    }

    /// Geratenes (Uhrzeit aus der Datei, Tesseract) auf unbekannte Stellen übertragen, die fast gleich aussehen –
    /// z. B. die Ziffern der Uhrzeit auf Position und Tempo. Bleibt geraten (orange), bis es gelernt ist.
    fn geraten_uebertragen(&mut self, zeile: &Zeile) {
        let l = self.laeufe();
        let Some(v) = zeile.vereint(&l.iter().map(|(_, n)| *n).collect::<Vec<_>>()) else { return };
        let text: String = l
            .iter()
            .map(|(i, _)| match self.zellen[*i] {
                Zelle::Geraten(c) => c,
                _ => '?',
            })
            .collect();
        let mut s = Schrift::default();
        if !text.chars().any(|c| c != '?') || s.lernen(&v, &text).is_err() {
            return;
        }
        for ((i, _), g) in l.iter().zip(&v.glyphen) {
            if self.zellen[*i] == Zelle::Offen
                && let Some((c, d)) = s.bestes(g)
                && d <= VORSCHLAG_BIS
            {
                self.zellen[*i] = Zelle::Geraten(c);
            }
        }
    }

    /// Text der Eingabe (unbekannt = „?“, mit den Leerzeichen der Zeile).
    fn text(&self, zeile: &Zeile) -> String {
        let mut t = String::new();
        // Leerzeichen vor einem weggelassenen Teil (Störung in der Lücke) gilt für das nächste Zeichen
        let mut leer = false;
        for (i, _) in self.laeufe() {
            leer |= zeile.leer_vor.get(i).copied().unwrap_or(false);
            if self.zellen[i] == Zelle::Weg {
                continue;
            }
            if std::mem::take(&mut leer) && !t.is_empty() {
                t.push(' ');
            }
            t.push(self.zeichen(i).unwrap_or('?'));
        }
        t
    }
}

/// Zeichen aus übernommenen Vorlagen raten (bis [`GERATEN_BIS`]).
fn geraten(vorlagen: &Schrift, g: &dc_ocr::schrift::Glyph) -> Option<char> {
    vorlagen.bestes(g).filter(|(_, d)| *d <= GERATEN_BIS).map(|(c, _)| c)
}

/// Linke obere Ecke des Ausschnitts, den der Dialog von einer Zeile zeigt (Kasten mit etwas Rand).
const RAND: usize = 4;
fn ursprung(k: &Kasten) -> (usize, usize) {
    (k.x0.saturating_sub(RAND), k.y0.saturating_sub(RAND))
}

/// Name einer Aufbereitung für die Oberfläche (deutscher Quelltext, übersetzt über den Katalog).
fn art_name(a: Option<Aufbereitung>) -> &'static str {
    match a {
        None => "automatisch",
        Some(Aufbereitung::Weiss) => "weiße Schrift",
        Some(Aufbereitung::WeissHell) => "weiße Schrift, heller Grund",
        Some(Aufbereitung::WeissMax) => "weiße Schrift, sehr heller Grund",
        Some(Aufbereitung::Farbig) => "farbige Schrift",
        Some(Aufbereitung::Grau) => "grau",
        Some(Aufbereitung::WeissBreit) => "weiße Schrift, gestreckt",
    }
}

impl Dialog {
    pub fn neu() -> Self {
        Self {
            offen: true,
            rolle: None,
            gelesen_von: None,
            erwartet_s: None,
            art: None,
            gelesen: None,
            bild: None,
            eingaben: Vec::new(),
            texturen: Vec::new(),
            vorschau: None,
            meldung: None,
            #[cfg(feature = "ffmpeg")]
            lauf: None,
            alle: None,
        }
    }

    /// Bild (neu) lesen.
    fn lesen(&mut self, schriften: &Schriften, region: &Region) {
        let Some((rgba, b, h)) = &self.bild else { return };
        let schrift = schriften.fuer(*b, *h);
        let tess = schriften.textleser.as_ref().map(|t| (t, None));
        let g = bild_lesen(rgba, *b as usize, *h as usize, &schrift, self.art, region, schriften.bereich(*b, *h), tess);
        // Eingabe aus der Erkennung; die Auswahl bleibt, wenn die Zeilen gleich geblieben sind
        let neu: Vec<Eingabe> = g
            .zeilen
            .iter()
            .enumerate()
            .map(|(i, (z, _))| {
                let mut e = Eingabe::aus(&schrift, &schriften.vorlagen, z);
                if let Some(Some(t)) = g.tess.get(i) {
                    e.uebernehmen(&schrift, z, t);
                }
                // Datum und Uhrzeit aus der Dateizeit, wo noch Zeichen unbekannt sind
                if let Some(t) = self.erwartet_s
                    && e.zellen.iter().any(|z| matches!(z, Zelle::Offen | Zelle::Geraten(_)))
                    && let Some((n, text)) = zeit_vorschlag(z, t)
                {
                    e.uebernehmen_bis(&schrift, z, n, &text);
                }
                e.geraten_uebertragen(z);
                e
            })
            .collect();
        if self.eingaben.len() != neu.len() {
            self.texturen = vec![None; g.zeilen.len()];
            self.eingaben = neu;
        } else {
            for (e, n) in self.eingaben.iter_mut().zip(neu) {
                *e = e.mischen(n);
            }
        }
        self.gelesen = Some(g);
    }

    /// Ausschnitt einer Zeile als Textur (mit etwas Rand).
    fn textur(&mut self, ctx: &egui::Context, i: usize) -> Option<egui::TextureHandle> {
        if let Some(Some(t)) = self.texturen.get(i) {
            return Some(t.clone());
        }
        let (rgba, b, h) = self.bild.as_ref()?;
        let k = self.gelesen.as_ref()?.zeilen.get(i)?.0.kasten;
        let (b, h) = (*b as usize, *h as usize);
        let (x0, y0) = ursprung(&k);
        let (x1, y1) = ((k.x1 + RAND).min(b), (k.y1 + RAND).min(h));
        let mut px = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
        for y in y0..y1 {
            px.extend_from_slice(&rgba[(y * b + x0) * 4..(y * b + x1) * 4]);
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([x1 - x0, y1 - y0], &px);
        let t = ctx.load_texture(format!("ocr-zeile-{i}"), img, egui::TextureOptions::NEAREST);
        if let Some(slot) = self.texturen.get_mut(i) {
            *slot = Some(t.clone());
        }
        Some(t)
    }

    /// Ganzes Bild mit Lesebereich und gefundenen Zeilen; ein Rechteck aufziehen setzt den Lesebereich.
    /// Rückgabe: neuer Bereich (`Some(None)` = zurück zum Standard).
    fn vorschau_zeigen(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        g: &Gelesen,
        bereich: Option<Bereich>,
    ) -> Option<Option<Bereich>> {
        let (rgba, b, h) = self.bild.clone()?;
        let tex = self
            .vorschau
            .get_or_insert_with(|| {
                let img = egui::ColorImage::from_rgba_unmultiplied([b as usize, h as usize], &rgba);
                ui.ctx().load_texture("ocr-vorschau", img, egui::TextureOptions::LINEAR)
            })
            .clone();
        let mut neu = None;
        let titel = format!(
            "{}: {}",
            tr.t("Lesebereich"),
            if bereich.is_some() { tr.t("von Hand") } else { tr.t("oberer und unterer Rand") }
        );
        egui::CollapsingHeader::new(titel).id_salt("ocr-lesebereich").default_open(bereich.is_some()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(
                        tr.t("Im Bild ein Rechteck um die Einblendung ziehen – gilt für alle Bilder dieser Größe."),
                    )
                    .weak()
                    .small(),
                );
                if bereich.is_some() && ui.small_button(tr.t("Standard")).clicked() {
                    neu = Some(None);
                }
            });
            if let Some(n) = self.vorschau_bild(ui, &tex, (b, h), g, bereich) {
                neu = Some(n);
            }
        });
        neu
    }

    /// Das verkleinerte Bild mit Bereichen und Zeilen; Ziehen liefert einen neuen Lesebereich.
    fn vorschau_bild(
        &self,
        ui: &mut egui::Ui,
        tex: &egui::TextureHandle,
        (b, h): (u32, u32),
        g: &Gelesen,
        bereich: Option<Bereich>,
    ) -> Option<Option<Bereich>> {
        let mut neu = None;
        let breite = ui.available_width().min(420.0);
        let (rect, antwort) =
            ui.allocate_exact_size(egui::vec2(breite, breite * h as f32 / b as f32), egui::Sense::drag());
        let p = ui.painter_at(rect);
        p.image(
            tex.id(),
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        let anteil = |x: f64, y: f64| rect.min + egui::vec2(x as f32 * rect.width(), y as f32 * rect.height());
        let gruen = crate::farben::fb(ui, crate::zeitleiste::GRUEN);
        let orange = crate::farben::fb(ui, crate::zeitleiste::ORANGE);
        for (z, _) in &g.zeilen {
            let k = z.kasten;
            let r = egui::Rect::from_min_max(
                anteil(k.x0 as f64 / f64::from(b), k.y0 as f64 / f64::from(h)),
                anteil(k.x1 as f64 / f64::from(b), k.y1 as f64 / f64::from(h)),
            );
            p.rect_stroke(r, 0.0, egui::Stroke::new(1.5, gruen), egui::StrokeKind::Outside);
        }
        let bereiche = bereich.map_or_else(|| dc_ocr::BEREICHE.to_vec(), |x| vec![x]);
        for x in bereiche {
            let r = egui::Rect::from_min_max(anteil(x.x, x.y), anteil(x.x + x.b, x.y + x.h));
            let s = if bereich.is_some() { egui::Stroke::new(2.0, orange) } else { egui::Stroke::new(1.0, orange) };
            p.rect_stroke(r, 0.0, s, egui::StrokeKind::Inside);
        }
        // Ziehen: Anfang merken (beim Loslassen ist der Ursprung nicht mehr bekannt)
        let id = egui::Id::unique("ocr-lesebereich");
        if antwort.drag_started()
            && let Some(a) = antwort.interact_pointer_pos()
        {
            ui.data_mut(|d| d.insert_temp(id, a));
        }
        let anfang: Option<egui::Pos2> = ui.data(|d| d.get_temp(id));
        if let (Some(a), Some(z)) = (anfang, ui.ctx().pointer_latest_pos()) {
            let r = egui::Rect::from_two_pos(a, rect.clamp(z));
            if antwort.dragged() {
                p.rect_stroke(r, 0.0, egui::Stroke::new(2.0, orange), egui::StrokeKind::Inside);
            }
            if antwort.drag_stopped() {
                ui.data_mut(|d| d.remove::<egui::Pos2>(id));
                let x = f64::from((r.min.x - rect.min.x) / rect.width());
                let y = f64::from((r.min.y - rect.min.y) / rect.height());
                let (bb, hh) = (f64::from(r.width() / rect.width()), f64::from(r.height() / rect.height()));
                // ein Klick oder ein winziges Rechteck setzt nichts
                if bb > 0.02 && hh > 0.01 {
                    neu = Some(Some(Bereich { x, y, b: bb, h: hh }));
                }
            }
        }
        neu
    }

    /// Aktuelles Bild der gewählten Perspektive lesen; automatisch: die Front, und wenn dort keine Einblendung
    /// gefunden wird, die übrigen Perspektiven der Reihe nach.
    fn neu_lesen(&mut self, quellen: &[OcrQuelle], schriften: &Schriften, region: &Region) {
        let mut reihe: Vec<&OcrQuelle> = quellen.iter().filter(|q| self.rolle.is_none_or(|r| q.rolle == r)).collect();
        reihe.sort_by_key(|q| q.rolle != dc_heuristik::Rolle::Front);
        let mut erstes = None;
        for q in reihe {
            let Some(b) = q.holen() else { continue };
            erstes.get_or_insert((b.clone(), q.rolle, q.erwartet_s));
            self.erwartet_s = q.erwartet_s;
            self.bild_setzen(b, q.rolle, schriften, region);
            if self.gelesen.as_ref().is_some_and(|g| !g.zeilen.is_empty()) {
                return;
            }
        }
        if let Some((b, r, e)) = erstes {
            self.erwartet_s = e;
            self.bild_setzen(b, r, schriften, region);
        }
    }

    fn bild_setzen(
        &mut self,
        b: (std::sync::Arc<Vec<u8>>, u32, u32),
        rolle: dc_heuristik::Rolle,
        schriften: &Schriften,
        region: &Region,
    ) {
        self.bild = Some(b);
        self.gelesen_von = Some(rolle);
        self.texturen.clear();
        self.eingaben.clear();
        self.vorschau = None;
        self.lesen(schriften, region);
    }

    /// Zeigt das Fenster. `quellen`: die Perspektiven mit aktuellem Bild; `clips`: Dateien der Fahrt.
    pub fn zeigen(
        &mut self,
        ctx: &egui::Context,
        tr: &Uebersetzer,
        quellen: &[OcrQuelle],
        schriften: &mut Schriften,
        region: &Region,
        clips: &[OcrClip],
    ) -> Option<Wunsch> {
        #[cfg_attr(not(feature = "ffmpeg"), allow(unused_mut))]
        let mut wunsch = None;
        let mut lernen: Option<usize> = None;
        let mut alle_lernen = false;
        let mut neuer_bereich: Option<Option<Bereich>> = None;
        if self.bild.is_none() && !quellen.is_empty() {
            self.neu_lesen(quellen, schriften, region);
        }
        let mut offen = self.offen;
        egui::Window::new(tr.t("GPS aus der Einblendung lesen"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .default_width(640.0)
            .default_height((ctx.content_rect().height() - 120.0).clamp(200.0, 760.0))
            .vscroll(true)
            .max_height((ctx.content_rect().height() - 80.0).max(200.0))
            .show(ctx, |ui| {
                ui.label(RichText::new(tr.t("Manche Kameras speichern Position und Tempo nur als Text im Bild. Der Player lernt dafür die Schrift der Kamera: Unter der Zeile steht für jedes Zeichen, das er noch nicht kennt, ein „?“ – einfach lostippen. Jedes getippte Zeichen ersetzt das ausgewählte (darunter groß zu sehen) und springt weiter; gleich aussehende Stellen füllt der Player dabei selbst aus (grün). Orange hat er geraten (Tesseract, Uhrzeit aus der Datei, übernommene Vorlagen) – prüfen, falsche überschreiben. Dann „Lernen“. Sobald Tempo oder Position erkannt werden, die Fahrt oder alle Fahrten lesen – daraus wird die GPS-Spur.")).weak());
                ui.horizontal_wrapped(|ui| {
                    let n = schriften.vorlagen.muster.len();
                    let mut neu = false;
                    if n == 0 {
                        let knopf = ui.button(tr.t("Vorlagen übernehmen …")).on_hover_text(tr.t("Zeichenvorlagen eines anderen Programms (z. B. die Pixelvorlagen der udcc-App, ocr_pixel.json) laden: Der Player rät damit unbekannte Zeichen vor (orange) – prüfen, falsche überschreiben, dann „Lernen“. Die Datei bleibt bei dir."));
                        if knopf.clicked()
                            && let Some(pfad) = crate::dialog::oeffnen("JSON", "json")
                        {
                            let ergebnis = std::fs::read_to_string(&pfad)
                                .map_err(|e| format!("{}: {e}", pfad.display()))
                                .and_then(|t| schriften.vorlagen_uebernehmen(&t).map_err(|e| tr.t(e).to_string()));
                            self.meldung = Some(match ergebnis.and_then(|n| schriften.speichern().map(|()| n)) {
                                Ok(n) => (tr.tn("Vorlage für {n} Zeichen übernommen", "Vorlagen für {n} Zeichen übernommen", n), false),
                                Err(e) => (e, true),
                            });
                            neu = true;
                        }
                    } else {
                        ui.label(RichText::new(tr.tn("Übernommene Vorlage: {n} Zeichen (orange = geraten, bitte prüfen)", "Übernommene Vorlagen: {n} Zeichen (orange = geraten, bitte prüfen)", n)).weak());
                        if ui.small_button(tr.t("Entfernen")).clicked() {
                            schriften.vorlagen = Schrift::default();
                            self.meldung = schriften.speichern().err().map(|e| (e, true));
                            neu = true;
                        }
                    }
                    if neu {
                        self.eingaben.clear();
                        self.texturen.clear();
                        self.lesen(schriften, region);
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(!quellen.is_empty(), egui::Button::new(tr.t("Aktuelles Bild lesen"))).clicked() {
                        self.neu_lesen(quellen, schriften, region);
                    }
                    if quellen.len() > 1 {
                        let name = |r: Option<dc_heuristik::Rolle>| match r {
                            None => tr.t("Perspektive automatisch").to_string(),
                            Some(r) => crate::texte::rolle(tr, r, &BTreeMap::new()),
                        };
                        let vorher = self.rolle;
                        let gezeigt = match (self.rolle, self.gelesen_von) {
                            (None, Some(r)) => format!("{} ({})", name(None), name(Some(r))),
                            _ => name(self.rolle),
                        };
                        egui::ComboBox::from_id_salt("ocr-perspektive").selected_text(gezeigt).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.rolle, None, name(None));
                            for q in quellen {
                                ui.selectable_value(&mut self.rolle, Some(q.rolle), name(Some(q.rolle)));
                            }
                        });
                        if self.rolle != vorher {
                            self.neu_lesen(quellen, schriften, region);
                        }
                    }
                    let vorher = self.art;
                    egui::ComboBox::from_id_salt("ocr-art").selected_text(tr.t(art_name(self.art))).show_ui(ui, |ui| {
                        for a in [
                            None,
                            Some(Aufbereitung::WeissHell),
                            Some(Aufbereitung::Weiss),
                            Some(Aufbereitung::WeissMax),
                            Some(Aufbereitung::Farbig),
                        ] {
                            ui.selectable_value(&mut self.art, a, tr.t(art_name(a)));
                        }
                    });
                    if self.art != vorher {
                        self.eingaben.clear();
                        self.texturen.clear();
                        self.lesen(schriften, region);
                    }
                });
                let Some(g) = self.gelesen.clone() else {
                    ui.label(tr.t("Kein Bild – erst eine Fahrt abspielen."));
                    return;
                };
                if g.zeilen.is_empty() {
                    ui.label(
                        RichText::new(
                            tr.t("Keine Einblendung gefunden. Eine andere Schrift-Art wählen oder ein anderes Bild."),
                        )
                        .color(crate::farben::fb(ui, crate::zeitleiste::ORANGE)),
                    );
                }
                let l = g.lesung;
                let mut teile = Vec::new();
                if let Some(v) = l.kmh {
                    teile.push(format!("{} {} km/h", tr.t("Tempo"), tr.zahl(v, 0)));
                }
                if let (Some(la), Some(lo)) = (l.lat, l.lon) {
                    teile.push(format!("{} {la:.5}, {lo:.5}", tr.t("Position")));
                }
                match g.zeiten.as_slice() {
                    [z] => teile.push(format!("{} {}", tr.t("Uhrzeit"), crate::texte::uhrzeit(*z))),
                    [a, b, ..] => teile.push(tr.tf(
                        "Datum mehrdeutig: {a} oder {b}",
                        &[("a", crate::texte::uhrzeit(*a)), ("b", crate::texte::uhrzeit(*b))],
                    )),
                    [] => {}
                }
                if teile.is_empty() {
                    ui.label(RichText::new(tr.t("Noch keine Werte erkannt.")).weak());
                } else {
                    ui.label(RichText::new(teile.join(" · ")).strong());
                }
                #[cfg(feature = "ffmpeg")]
                {
                    let erkannt = l.kmh.is_some() || l.lat.is_some();
                    let mut starten: Option<(Vec<OcrClip>, Option<Aufbereitung>)> = None;
                    match &self.lauf {
                        None => {
                            ui.horizontal_wrapped(|ui| {
                                let knopf = egui::Button::new(tr.tn(
                                    "Ganze Fahrt lesen ({n} Datei, 1 Bild je Sekunde)",
                                    "Ganze Fahrt lesen ({n} Dateien, 1 Bild je Sekunde)",
                                    clips.len(),
                                ));
                                let lesbar = erkannt
                                    || schriften.textleser.is_some()
                                    || self.bild.as_ref().is_some_and(|(_, b, h)| schriften.gelernt_bei(*b, *h).is_some());
                                if ui
                                    .add_enabled(lesbar && !clips.is_empty(), knopf)
                                    .on_disabled_hover_text(tr.t("Erst Zeichen lernen (oder in den Einstellungen ocrs einrichten), bis der Player Tempo oder Position erkennt."))
                                    .clicked()
                                {
                                    let front = self.gelesen_von == Some(dc_heuristik::Rolle::Front);
                                    starten = Some((clips.to_vec(), front.then_some(g.art)));
                                }
                                let alle = self.alle.as_deref().unwrap_or(&[]);
                                let knopf = egui::Button::new(tr.tn(
                                    "Alle Fahrten lesen ({n} Datei ohne GPS)",
                                    "Alle Fahrten lesen ({n} Dateien ohne GPS)",
                                    alle.len(),
                                ));
                                if ui
                                    .add_enabled(!alle.is_empty(), knopf)
                                    .on_hover_text(tr.t("Alle Aufnahmen der Bibliothek ohne GPS, für deren Bildgröße eine Schrift gelernt ist (mit ocrs oder Tesseract alle); schon gelesene werden übersprungen."))
                                    .clicked()
                                {
                                    starten = Some((alle.to_vec(), None));
                                }
                            });
                        }
                        Some((lauf, n)) => {
                            let s = lauf.stand();
                            let anteil = if s.gesamt_s > 0.0 { (s.fertig_s / s.gesamt_s) as f32 } else { 0.0 };
                            ui.add(egui::ProgressBar::new(anteil).text(tr.tf(
                                "{n} von {m} Dateien",
                                &[("n", s.dateien.to_string()), ("m", n.to_string())],
                            )));
                            if let Some(f) = &s.fehler {
                                ui.label(RichText::new(f).color(crate::farben::fb(ui, crate::zeitleiste::ROT)).small());
                            }
                            if s.ende {
                                self.meldung = Some((
                                    tr.tn(
                                        "{n} Sekunde mit Werten gelesen",
                                        "{n} Sekunden mit Werten gelesen",
                                        s.treffer,
                                    ),
                                    false,
                                ));
                                self.lauf = None;
                                self.alle = None;
                                wunsch = Some(Wunsch::Auffrischen);
                            } else if ui.button(tr.t("Abbrechen")).clicked() {
                                self.lauf = None;
                                self.alle = None;
                                // schon gelesene Dateien gelten trotzdem
                                if s.dateien > 0 {
                                    wunsch = Some(Wunsch::Auffrischen);
                                }
                            }
                        }
                    }
                    if let (Some((dateien, art)), Some(ziel)) = (starten, ordner()) {
                        let n = dateien.len();
                        let lauf = Lauf::starten(dateien, schriften.clone(), art, *region, ziel, ui.ctx());
                        self.lauf = Some((lauf, n));
                    }
                }
                #[cfg(not(feature = "ffmpeg"))]
                {
                    let _ = clips;
                    ui.label(RichText::new(tr.t("Das Lesen ganzer Fahrten braucht FFmpeg.")).weak());
                }
                ui.separator();
                let bereich = self.bild.as_ref().and_then(|(_, b, h)| schriften.bereich(*b, *h));
                neuer_bereich = self.vorschau_zeigen(ui, tr, &g, bereich);
                let bh = self.bild.as_ref().map(|(_, b, h)| (*b, *h));
                // getippt wird zuerst in die Zeile mit den meisten Zeichen (nicht in ein Logo darüber)
                let laengste = (0..g.zeilen.len()).max_by_key(|&i| (g.zeilen[i].0.glyphen.len(), usize::MAX - i));
                for (i, (zeile, _)) in g.zeilen.iter().enumerate() {
                    ui.separator();
                    let Some(t) = self.textur(ui.ctx(), i) else { continue };
                    let Some(e) = self.eingaben.get_mut(i) else { continue };
                    let id = ui.make_persistent_id(("ocr-eingabe", i));
                    let (geaendert, lernen_jetzt) = zeile_bearbeiten(ui, tr, &t, zeile, e, id, Some(i) == laengste);
                    if geaendert && let Some((b, h)) = bh {
                        e.vorschlagen(&schriften.fuer(b, h), zeile);
                    }
                    if lernen_jetzt {
                        lernen = Some(i);
                    }
                }
                if self.eingaben.len() > 1 && ui.button(tr.t("Alle Zeilen lernen")).on_hover_text(tr.t("Lernt alle Zeilen mit dem, was getippt, grün oder orange darunter steht.")).clicked() {
                    alle_lernen = true;
                }
                if let Some((m, fehler)) = &self.meldung {
                    let farbe = if *fehler { crate::zeitleiste::ROT } else { crate::zeitleiste::GRUEN };
                    ui.label(RichText::new(m).color(crate::farben::fb(ui, farbe)));
                }
            });
        self.offen = offen;
        if let Some(i) = lernen {
            self.lernen(&[i], tr, schriften, region);
        }
        if alle_lernen {
            let alle: Vec<usize> = (0..self.eingaben.len()).collect();
            self.lernen(&alle, tr, schriften, region);
        }
        if let (Some(neu), Some((_, b, h))) = (neuer_bereich, &self.bild) {
            schriften.bereich_setzen(*b, *h, neu);
            self.meldung = schriften.speichern().err().map(|e| (e, true));
            self.eingaben.clear();
            self.texturen.clear();
            self.lesen(schriften, region);
        }
        wunsch
    }

    /// Zeile `i` mit der Eingabe lernen, speichern und das Bild neu lesen.
    fn lernen(&mut self, zeilen: &[usize], tr: &Uebersetzer, schriften: &mut Schriften, region: &Region) {
        let (Some(g), Some((_, b, h))) = (&self.gelesen, &self.bild) else { return };
        let (b, h) = (*b, *h);
        let mut s = schriften.fuer(b, h);
        let mut neu = 0;
        let mut etwas = false;
        for &i in zeilen {
            let (Some(eingabe), Some((zeile, _))) = (self.eingaben.get(i), g.zeilen.get(i)) else { continue };
            let Some((v, text)) = eingabe.zum_lernen(zeile) else { continue };
            if text.chars().all(|c| c == '?') {
                continue;
            }
            etwas = true;
            match s.lernen(&v, &text) {
                Ok(n) => neu += n,
                Err(e) => {
                    self.meldung = Some((e, true));
                    return;
                }
            }
        }
        if !etwas {
            self.meldung = Some((tr.t("Noch nichts eingetippt – erst die Zeichen der Zeile eintippen.").into(), true));
            return;
        }
        schriften.setzen(b, h, s);
        self.meldung = Some(match schriften.speichern() {
            Ok(()) => (tr.tn("{n} Muster gelernt", "{n} Muster gelernt", neu), false),
            Err(e) => (e, true),
        });
        self.alle = None;
        self.lesen(schriften, region);
    }
}

/// Farbe und Text, mit denen eine Zelle gezeigt wird.
fn zelle_text(ui: &egui::Ui, z: Zelle) -> (String, egui::Color32) {
    let v = ui.visuals();
    match z {
        Zelle::Getippt(c) => (c.to_string(), v.strong_text_color()),
        Zelle::Vorschlag(c) => (c.to_string(), crate::farben::fb(ui, crate::zeitleiste::GRUEN)),
        Zelle::Geraten(c) => (c.to_string(), crate::farben::fb(ui, crate::zeitleiste::ORANGE)),
        Zelle::Offen | Zelle::Dazu => ("?".into(), v.weak_text_color()),
        Zelle::Weg => ("-".into(), v.weak_text_color()),
    }
}

/// Eine Zeile bearbeiten: Ausschnitt aus dem Bild, darunter je Zeichen das getippte, erkannte oder „?“; das
/// ausgewählte ist markiert und darunter groß zu sehen. Tippen ersetzt es, Pfeiltasten wählen, Rücktaste löscht;
/// ein Klick in die Zeile wählt das Zeichen dort. Rückgabe: (Eingabe geändert, „Lernen“ gedrückt).
/// So hoch (Punkte) zeigt der Dialog eine Zeile der Einblendung höchstens.
const ZEILE_HOCH: f32 = 64.0;

fn zeile_bearbeiten(
    ui: &mut egui::Ui,
    tr: &Uebersetzer,
    t: &egui::TextureHandle,
    zeile: &Zeile,
    e: &mut Eingabe,
    id: egui::Id,
    erste: bool,
) -> (bool, bool) {
    let n = e.zellen.len().min(zeile.zeichen.len());
    if n == 0 {
        return (false, false);
    }
    e.auswahl = e.auswahl.min(n - 1);
    let (tw, th) = (t.resolution()[0] as f32, t.resolution()[1] as f32);
    // höchstens so hoch wie zwei Textzeilen: ein großes Logo (etwa der Kameraname) soll den Dialog nicht füllen
    let f = (ui.available_width() / tw).min(3.0).min(ZEILE_HOCH / th.max(1.0));
    let schrift = egui::FontId::monospace(14.0);
    let reihe = ui.fonts_mut(|fo| fo.row_height(&schrift)) + 4.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(tw * f, th * f + reihe), egui::Sense::hover());
    let antwort = ui.interact(rect, id, egui::Sense::click());
    let bild = egui::Rect::from_min_size(rect.min, egui::vec2(tw * f, th * f));
    let (ox, oy) = ursprung(&zeile.kasten);
    let x_bild = |x: usize| bild.min.x + x.saturating_sub(ox) as f32 * f;
    let mut geaendert = false;
    if antwort.clicked() {
        antwort.request_focus();
        if let Some(pos) = antwort.interact_pointer_pos() {
            let abstand = |i: usize| ((x_bild(zeile.zeichen[i].x0) + x_bild(zeile.zeichen[i].x1)) / 2.0 - pos.x).abs();
            e.auswahl = (0..n).min_by(|a, b| abstand(*a).total_cmp(&abstand(*b))).unwrap_or(0);
        }
    }
    if erste && ui.memory(|m| m.focused().is_none()) {
        antwort.request_focus();
    }
    let fokus = antwort.has_focus();
    if fokus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter { horizontal_arrows: true, vertical_arrows: false, tab: false, escape: false },
            )
        });
        for ev in ui.input(|i| i.events.clone()) {
            match ev {
                egui::Event::Text(s) => {
                    for c in s.chars().filter(|c| !c.is_whitespace()) {
                        e.tippen(c);
                        geaendert = true;
                    }
                }
                egui::Event::Key { key, pressed: true, .. } => match key {
                    egui::Key::ArrowLeft => e.auswahl = e.auswahl.saturating_sub(1),
                    egui::Key::ArrowRight => e.auswahl = (e.auswahl + 1).min(n - 1),
                    egui::Key::Home => e.auswahl = 0,
                    egui::Key::End => e.auswahl = n - 1,
                    egui::Key::Backspace => {
                        e.zurueck();
                        geaendert = true;
                    }
                    egui::Key::Delete => {
                        e.zellen[e.auswahl] = Zelle::Offen;
                        geaendert = true;
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
    let auswahl_farbe = ui.visuals().selection.stroke.color;
    let p = ui.painter_at(rect);
    p.image(t.id(), bild, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    // Auswahl: Hintergrund unter dem Zeichen und ein schmaler Strich am unteren Bildrand – nichts über der Schrift
    let k = zeile.zeichen[e.auswahl];
    let (a, b) = (x_bild(k.x0), x_bild(k.x1).max(x_bild(k.x0) + 6.0));
    let mitte = (a + b) / 2.0;
    let halb = (b - a).max(reihe * 0.6) / 2.0;
    p.rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(mitte - halb, bild.bottom() + 1.0),
            egui::pos2(mitte + halb, rect.bottom()),
        ),
        2.0,
        ui.visuals().selection.bg_fill,
    );
    p.rect_filled(
        egui::Rect::from_min_max(egui::pos2(a, bild.bottom() - 2.0), egui::pos2(b, bild.bottom())),
        0.0,
        auswahl_farbe,
    );
    for (i, l) in e.laeufe() {
        if i >= n {
            break;
        }
        let k = zeile.zeichen[i..(i + l).min(n)].iter().fold(zeile.zeichen[i], |a, k| Kasten {
            x0: a.x0.min(k.x0),
            y0: a.y0.min(k.y0),
            x1: a.x1.max(k.x1),
            y1: a.y1.max(k.y1),
        });
        let (text, farbe) = zelle_text(ui, e.zellen[i]);
        p.text(
            egui::pos2((x_bild(k.x0) + x_bild(k.x1)) / 2.0, bild.bottom() + 2.0),
            egui::Align2::CENTER_TOP,
            text,
            schrift.clone(),
            farbe,
        );
    }
    if fokus {
        p.rect_stroke(rect, 2.0, egui::Stroke::new(1.0, auswahl_farbe), egui::StrokeKind::Outside);
    }
    let _ = oy;
    ui.label(RichText::new(e.text(zeile)).monospace().weak());
    // Großansicht: das ausgewählte Zeichen mit etwas Umgebung
    let mut lernen = false;
    ui.horizontal(|ui| {
        let a = e.anfang(e.auswahl);
        let l = e.laeufe().into_iter().find(|(i, _)| *i == a).map_or(1, |(_, l)| l);
        let k = zeile.zeichen[a..(a + l).min(n)].iter().fold(zeile.zeichen[a], |s, k| Kasten {
            x0: s.x0.min(k.x0),
            y0: s.y0.min(k.y0),
            x1: s.x1.max(k.x1),
            y1: s.y1.max(k.y1),
        });
        let rand = (zeile.kasten.y1 - zeile.kasten.y0) * 3 / 4;
        let (x0, x1) = (k.x0.saturating_sub(rand).max(ox), (k.x1 + rand).min(ox + tw as usize));
        let hoehe = 110.0;
        let s = hoehe / th;
        let breite = x1.saturating_sub(x0).max(1) as f32 * s;
        let (r, _) = ui.allocate_exact_size(egui::vec2(breite, hoehe + 6.0), egui::Sense::hover());
        let uv = egui::Rect::from_min_max(
            egui::pos2((x0 - ox) as f32 / tw, 0.0),
            egui::pos2((x1 - ox) as f32 / tw, 1.0),
        );
        let p = ui.painter();
        p.image(t.id(), egui::Rect::from_min_size(r.min, egui::vec2(breite, hoehe)), uv, egui::Color32::WHITE);
        let gewaehlt = zeile.zeichen[e.auswahl];
        let (ga, gb) = (
            r.min.x + gewaehlt.x0.saturating_sub(x0) as f32 * s,
            r.min.x + gewaehlt.x1.saturating_sub(x0) as f32 * s,
        );
        p.rect_filled(
            egui::Rect::from_min_max(egui::pos2(ga, r.min.y + hoehe + 2.0), egui::pos2(gb, r.min.y + hoehe + 6.0)),
            0.0,
            auswahl_farbe,
        );
        ui.vertical(|ui| {
            let (text, farbe) = zelle_text(ui, e.zellen[a]);
            ui.horizontal(|ui| {
                ui.label(RichText::new(text).monospace().size(40.0).color(farbe));
                ui.label(tr.tf(
                    "Zeichen {n} von {m}",
                    &[("n", (e.auswahl + 1).to_string()), ("m", n.to_string())],
                ));
            });
            let mut zurueck_fokus = false;
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr.t("Zurück")).clicked() {
                    e.auswahl = e.auswahl.saturating_sub(1);
                    zurueck_fokus = true;
                }
                if ui.button(tr.t("Weiter")).clicked() {
                    e.auswahl = (e.auswahl + 1).min(n - 1);
                    zurueck_fokus = true;
                }
                if ui
                    .button(tr.t("Kein Zeichen"))
                    .on_hover_text(tr.t("Dieser Teil ist kein Zeichen (Störung) und wird nicht gelernt."))
                    .clicked()
                {
                    e.markieren(Zelle::Weg);
                    geaendert = true;
                    zurueck_fokus = true;
                }
                if ui
                    .add_enabled(e.auswahl > 0, egui::Button::new(tr.t("Gehört zum Zeichen davor")))
                    .on_hover_text(tr.t("Ein Zeichen ist in mehrere Teile zerfallen (z. B. ein „:“): diesen Teil mit dem Zeichen davor verbinden."))
                    .clicked()
                {
                    e.markieren(Zelle::Dazu);
                    geaendert = true;
                    zurueck_fokus = true;
                }
                if ui.button(tr.t("Lernen")).clicked() {
                    lernen = true;
                }
            });
            if zurueck_fokus {
                ui.memory_mut(|m| m.request_focus(id));
            }
            ui.label(RichText::new(tr.t("Tippen ersetzt das ausgewählte Zeichen, Pfeiltasten wählen, Rücktaste löscht.")).weak().small());
        });
    });
    (geaendert, lernen)
}

/// Für Bildschirmfotos (`--fenster ocr`): ein synthetisches Bild mit Einblendung (Beispielschrift).
pub fn beispielbild() -> dp_wiedergabe::Bild {
    let (b, h) = (1280usize, 720usize);
    let rgba = dc_ocr::schrift::beispiel::bild(&["28/11/2026 17:41:33", "N51300000E007300000 043KM/H"], b, h, 7);
    dp_wiedergabe::Bild { zeit_s: 0.0, breite: b as u32, hoehe: h as u32, rgba: std::sync::Arc::new(rgba) }
}

/// Weg zur Begleitdatei eines Videos – nur für Tests und Anzeige.
#[allow(dead_code)]
pub fn ablage(video: &Path) -> Option<PathBuf> {
    dp_bibliothek::ocr_pfad(&ordner()?, video)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tesseract::Tesseract;
    use dc_ocr::schrift::beispiel;

    /// Leser für Tests: Tesseract, wenn installiert, ocrs mit `DP_OCRS_MODELLE`.
    fn textleser() -> Vec<Textleser> {
        #[cfg_attr(not(feature = "ocrs"), allow(unused_mut))]
        let mut alle: Vec<Textleser> = Tesseract::finden("").map(Textleser::Tesseract).into_iter().collect();
        #[cfg(feature = "ocrs")]
        if let Some(o) = crate::ocrs_leser::tests::test_ocrs() {
            alle.push(Textleser::Ocrs(std::sync::Arc::new(o)));
        }
        if alle.is_empty() {
            eprintln!("weder Tesseract noch ocrs-Modelle – übersprungen");
        }
        alle
    }

    /// Video aus einem Standbild (`n` Bilder, 5 je Sekunde).
    #[cfg(feature = "ffmpeg")]
    fn standvideo(pfad: &Path, rgba: Vec<u8>, b: u32, h: u32, n: usize) {
        let bild = dp_wiedergabe::Bild { zeit_s: 0.0, breite: b, hoehe: h, rgba: std::sync::Arc::new(rgba) };
        let mut l = dp_export::Leinwand::neu(b, h);
        l.bild(&bild, dp_export::Rechteck::neu(0.0, 0.0, b as f32, h as f32), dp_export::Lage::default());
        let mut k = dp_export::Kodierer::neu(pfad, b, h, 5.0, 95).unwrap();
        for _ in 0..n {
            k.bild(&l).unwrap();
        }
        k.abschliessen().unwrap();
    }

    #[cfg(feature = "ffmpeg")]
    #[test]
    fn fehlende_ziffern_aus_der_uhrzeit_dazulernen() {
        let d = std::env::temp_dir().join(format!("dp-ocr-zeit-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (b, h) = (1280u32, 720u32);
        // die „6“ kommt auch in den Minuten vor (die Stunde lernt der Lauf nicht)
        let rgba = beispiel::bild(&["09/01/2022 16:36:13", "N51300000E007300000 043KM/H"], b as usize, h as usize, 5);
        // gelernt ohne „3“ und „6“: Position und Tempo bleiben unvollständig
        let g = bild_lesen(&rgba, b as usize, h as usize, &Schrift::default(), None, &dc_ocr::OCR_REGION, None, None);
        let mut sch = Schrift::default();
        for ((z, _), t) in g.zeilen.iter().zip(["09/01/2022 1?:??:1?", "N51?00000E007?00000 04?KM/H"]) {
            sch.lernen(z, t).unwrap();
        }
        let video = d.join("clip.mp4");
        standvideo(&video, rgba, b, h, 5);
        let mut schriften = Schriften::default();
        schriften.setzen(b, h, sch);
        let mut l = Leser::oeffnen(&video, &schriften).unwrap();
        let (_, g) = l.lesen(0.0, None, &dc_ocr::OCR_REGION).unwrap();
        assert_eq!((g.lesung.lat, l.dazugelernt), (None, 0), "ohne Zeit der Datei nichts dazugelernt");
        // eine andere Uhrzeit (Zeitzone): die bekannten Zeichen passen nicht – nichts lernen
        l.bezug_s = Some(1_641_746_173.0 + 3600.0);
        let (_, g) = l.lesen(0.0, None, &dc_ocr::OCR_REGION).unwrap();
        assert_eq!((g.lesung.lat, l.dazugelernt), (None, 0));
        // die Einblendung zeigt die Zeit der Datei: „3“ und „6“ aus der Uhrzeit, danach ist alles lesbar
        l.bezug_s = Some(1_641_746_173.0);
        let (_, g) = l.lesen(0.0, None, &dc_ocr::OCR_REGION).unwrap();
        assert_eq!(l.dazugelernt, 1);
        assert_eq!(l.schrift.muster.len(), 16, "„3“ und „6“ dazu");
        assert_eq!((g.lesung.lat, g.lesung.lon, g.lesung.kmh), (Some(51.5), Some(7.5), Some(43.0)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(feature = "ffmpeg")]
    #[test]
    fn lauf_mit_textleser_ohne_gelernte_schrift() {
        for (i, t) in textleser().into_iter().enumerate() {
            lauf_mit(t, i);
        }
    }

    #[cfg(feature = "ffmpeg")]
    fn lauf_mit(t: Textleser, i: usize) {
        let d = std::env::temp_dir().join(format!("dp-ocr-tess-{}-{i}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (b, h) = (1280u32, 720u32);
        let rgba = crate::tesseract::tests::einblendung(
            "10/04/2023 17:47:34 N 51.500000 E 7.500000 43KM/H",
            [240, 220, 30, 255],
            b,
            h,
        );
        let front = d.join("front.mp4");
        standvideo(&front, rgba, b, h, 15);
        let schriften = Schriften { textleser: Some(t), ..Default::default() };
        // Lernt der Leser aus der stimmigen Tesseract-Lesung, liest er das nächste Bild ohne Tesseract
        let mut l = Leser::oeffnen(&front, &schriften).unwrap();
        let (_, g) = l.lesen(0.0, None, &dc_ocr::OCR_REGION).unwrap();
        assert!(g.tess_variante.is_some() && l.dazugelernt > 0, "{}", l.dazugelernt);
        let (_, g) = l.lesen(1.0, None, &dc_ocr::OCR_REGION).unwrap();
        assert_eq!(g.tess_variante, None, "mit der gelernten Schrift gelesen");
        assert_eq!((g.lesung.lat, g.lesung.lon, g.lesung.kmh), (Some(51.5), Some(7.5), Some(43.0)));
        let ziel = d.join("ocr");
        let clip = OcrClip { pfad: front.clone(), dauer_s: 3.0, bezug_s: None, andere: vec![] };
        let lauf =
            Lauf::starten(vec![clip], schriften, None, dc_ocr::OCR_REGION, ziel.clone(), &egui::Context::default());
        let anfang = std::time::Instant::now();
        while !lauf.stand().ende {
            assert!(anfang.elapsed().as_secs() < 120, "Lauf hängt");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let text = std::fs::read_to_string(dp_bibliothek::ocr_pfad(&ziel, &front).unwrap()).unwrap();
        let ergebnis = dc_begleit::Begleitdatei::lesen(&text).unwrap();
        assert!(ergebnis.points.len() >= 2, "{}", ergebnis.points.len());
        assert!(ergebnis.points.iter().all(|p| p.speed == Some(43.0)));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[cfg(feature = "ffmpeg")]
    #[test]
    fn lauf_in_lerngroesse_und_aus_anderer_perspektive() {
        use dp_wiedergabe::Dekoder;
        let d = std::env::temp_dir().join(format!("dp-ocr-lauf-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // Full HD; die Einblendung steht nur im Heckvideo
        let (b, h) = (1920u32, 1080u32);
        let text = ["28/11/2026 17:41:33", "N51300000E007300000 043KM/H"];
        let (front, heck) = (d.join("front.mp4"), d.join("heck.mp4"));
        standvideo(&front, beispiel::bild(&[], b as usize, h as usize, 3), b, h, 15);
        standvideo(&heck, beispiel::bild(&text, b as usize, h as usize, 3), b, h, 15);
        // gelernt wie früher im Dialog: am verkleinerten Wiedergabebild (1280 breit)
        let mut dek = dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen(&heck, Some(1280)).unwrap();
        dek.suchen(0.0).unwrap();
        let bild = dek.naechstes().unwrap().unwrap();
        assert_eq!((bild.breite, bild.hoehe), (1280, 720));
        let g = bild_lesen(&bild.rgba, 1280, 720, &Schrift::default(), None, &dc_ocr::OCR_REGION, None, None);
        // Dekoder schließen – Windows löscht keine offenen Dateien
        drop(dek);
        assert_eq!(g.zeilen.len(), 2);
        let mut sch = Schrift::default();
        for ((z, _), t) in g.zeilen.iter().zip(text) {
            sch.lernen(z, t).unwrap();
        }
        let mut schriften = Schriften::default();
        schriften.setzen(1280, 720, sch);
        // Lauf über die Front (Original 1920 breit): liest das Heck in der Lerngröße
        let ziel = d.join("ocr");
        let clip = OcrClip { pfad: front.clone(), dauer_s: 3.0, bezug_s: None, andere: vec![heck] };
        let lauf =
            Lauf::starten(vec![clip], schriften, None, dc_ocr::OCR_REGION, ziel.clone(), &egui::Context::default());
        let anfang = std::time::Instant::now();
        while !lauf.stand().ende {
            assert!(anfang.elapsed().as_secs() < 120, "Lauf hängt");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(lauf.stand().fehler, None);
        let text = std::fs::read_to_string(dp_bibliothek::ocr_pfad(&ziel, &front).unwrap()).unwrap();
        let ergebnis = dc_begleit::Begleitdatei::lesen(&text).unwrap();
        assert_eq!(ergebnis.points.len(), 3, "je Sekunde ein Punkt");
        let p = &ergebnis.points[0];
        assert_eq!(p.speed, Some(43.0));
        assert!((p.lat.unwrap() - 51.5).abs() < 1e-6 && (p.lon.unwrap() - 7.5).abs() < 1e-6, "{p:?}");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn lernen_und_lesen_ueber_den_player() {
        let (b, h) = (1280, 720);
        let lern = beispiel::bild(&["09/01/2022 16:59:15", "N49150273E008579642 073KM/H"], b, h, 1);
        let g = bild_lesen(&lern, b, h, &Schrift::default(), None, &dc_ocr::OCR_REGION, None, None);
        assert_eq!(g.zeilen.len(), 2);
        assert!(g.lesung.kmh.is_none(), "ohne Schrift nichts");
        let mut s = Schrift::default();
        s.lernen(&g.zeilen[0].0, "09/01/2022 16:59:15").unwrap();
        s.lernen(&g.zeilen[1].0, "N49150273E008579642 073KM/H").unwrap();
        // anderes Bild, andere Werte
        // (Minuten unter 60 – sonst ist es keine gültige Koordinate)
        let neu = beispiel::bild(&["12/12/2021 09:45:57", "N51234567E007354321 120KM/H"], b, h, 9);
        let g2 = bild_lesen(&neu, b, h, &s, Some(g.art), &dc_ocr::OCR_REGION, None, None);
        assert_eq!(g2.lesung.kmh, Some(120.0));
        assert!((g2.lesung.lat.unwrap() - (51.0 + 23.4567 / 60.0)).abs() < 1e-4, "{:?}", g2.lesung);
        assert!((g2.lesung.lon.unwrap() - (7.0 + 35.4321 / 60.0)).abs() < 1e-4, "{:?}", g2.lesung);
    }

    #[test]
    fn textleser_liest_ohne_gelernte_schrift() {
        for t in textleser() {
            textleser_liest(&t);
        }
    }

    fn textleser_liest(t: &Textleser) {
        let (b, h) = (1280, 720);
        let rgba = crate::tesseract::tests::einblendung(
            "10/04/2023 17:47:34 N 51.500000 E 7.500000 43KM/H",
            [240, 220, 30, 255],
            b,
            h,
        );
        let (b, h) = (b as usize, h as usize);
        let leer = Schrift::default();
        let ohne = bild_lesen(&rgba, b, h, &leer, None, &dc_ocr::OCR_REGION, None, None);
        assert_eq!(ohne.lesung.lat, None);
        let g = bild_lesen(&rgba, b, h, &leer, None, &dc_ocr::OCR_REGION, None, Some((t, None)));
        assert_eq!(
            (g.lesung.lat, g.lesung.lon, g.lesung.kmh),
            (Some(51.5), Some(7.5), Some(43.0)),
            "{t:?} {:?}",
            g.tess
        );
        assert!(g.tess_variante.is_some());
        assert!(!g.zeiten.is_empty(), "Uhrzeit auch");
        // auch wenn die Zeilensuche nichts findet (nur der Streifen unten): Rückfall auf den ganzen Streifen
        let unten = Bereich { x: 0.0, y: 0.85, b: 1.0, h: 0.15 };
        let g = bild_lesen(
            &rgba,
            b,
            h,
            &leer,
            Some(Aufbereitung::WeissMax),
            &dc_ocr::OCR_REGION,
            Some(unten),
            Some((t, None)),
        );
        assert_eq!(g.lesung.kmh, Some(43.0), "{:?}", g.zeilen.iter().map(|(_, t)| t).collect::<Vec<_>>());
        // Vorbelegen im Dialog: Zeichen der Zeile orange
        if let Some((z, _)) = g.zeilen.iter().find(|(z, _)| z.glyphen.len() >= 20)
            && let Some(Some(text)) = g.zeilen.iter().position(|(y, _)| y == z).and_then(|i| g.tess.get(i))
        {
            let mut e = Eingabe::aus(&leer, &leer, z);
            e.uebernehmen(&leer, z, text);
            assert!(e.zellen.iter().any(|c| matches!(c, Zelle::Geraten(_))));
        }
    }

    #[test]
    fn getipptes_bleibt_beim_neuen_lesen() {
        use Zelle::*;
        let alt = Eingabe { zellen: vec![Getippt('1'), Offen, Offen, Dazu, Weg], auswahl: 2 };
        let neu =
            Eingabe { zellen: vec![Vorschlag('7'), Vorschlag('2'), Vorschlag('3'), Vorschlag('4'), Offen], auswahl: 0 };
        let m = alt.mischen(neu.clone());
        // Getipptes und Markiertes bleibt; „?“ übernimmt den Vorschlag, außer das Zeichen besteht aus mehreren Teilen
        assert_eq!(m.zellen, vec![Getippt('1'), Vorschlag('2'), Offen, Dazu, Weg]);
        assert_eq!(m.auswahl, 2);
        // ohne Getipptes gilt das Neue
        let m = Eingabe { zellen: vec![Offen; 5], auswahl: 3 }.mischen(neu.clone());
        assert_eq!((m.zellen, m.auswahl), (neu.zellen.clone(), 3));
        // andere Zeile (andere Länge): das Neue
        assert_eq!(Eingabe { zellen: vec![Getippt('1')], auswahl: 0 }.mischen(neu.clone()), neu);
    }

    #[test]
    fn treppe_wird_geglaettet() {
        let p = |lat: f64| dc_begleit::Punkt { lat: Some(lat), lon: Some(8.0), ..Default::default() };
        // Position nur alle 5 s neu
        let roh: Vec<f64> = (0..15).map(|i| 50.0 + (i / 5) as f64 * 0.01).collect();
        let zeiten: Vec<f64> = (0..15).map(f64::from).collect();
        let mut punkte: Vec<_> = roh.iter().map(|l| p(*l)).collect();
        treppe_glaetten(&mut punkte, &zeiten);
        let lat: Vec<f64> = punkte.iter().map(|p| p.lat.unwrap()).collect();
        assert_eq!(lat[0..6], [50.0, 50.002, 50.004, 50.006, 50.008, 50.01]);
        assert_eq!(lat[10..15], [50.02; 5], "letzte Stufe bleibt");
        // angeschnittene erste Stufe (2 s) und eine einzelne Fehllesung in der zweiten Stufe
        let roh: Vec<f64> = (3..33).map(|i| if i == 7 { 57.0 } else { 50.0 + (i / 5) as f64 * 0.01 }).collect();
        let zeiten: Vec<f64> = (0..30).map(f64::from).collect();
        let mut punkte: Vec<_> = roh.iter().map(|l| p(*l)).collect();
        treppe_glaetten(&mut punkte, &zeiten);
        let lat: Vec<Option<f64>> = punkte.iter().map(|p| p.lat).collect();
        assert_eq!(lat[0..3], [Some(50.006), Some(50.008), Some(50.01)], "Anfang mit üblicher Stufenlänge");
        assert_eq!(lat[4], None, "Fehllesung verworfen");
        let werte: Vec<f64> = lat.iter().flatten().copied().collect();
        assert!(werte.windows(2).all(|w| w[1] >= w[0]) && werte.iter().all(|l| *l < 50.1), "{werte:?}");
        // Position jede Sekunde neu: unverändert
        let mut fein: Vec<_> = (0..15).map(|i| p(50.0 + f64::from(i) * 0.001)).collect();
        let vorher = fein.clone();
        treppe_glaetten(&mut fein, &zeiten);
        assert_eq!(fein, vorher);
    }

    #[test]
    fn datum_und_uhrzeit_aus_der_dateizeit() {
        // 2022-01-09 16:59:15 – die Einblendung zeigt eine Sekunde später als erwartet, danach noch Text
        let erwartet = 1_641_747_554.0;
        assert!(zeit_texte(erwartet + 1.0).contains(&"09/01/2022 16:59:15".to_string()));
        let (b, h) = (1280, 720);
        let bild = beispiel::bild(&["09/01/2022 16:59:15 N49"], b, h, 1);
        let g = bild_lesen(&bild, b, h, &Schrift::default(), None, &dc_ocr::OCR_REGION, None, None);
        let zeile = &g.zeilen[0].0;
        let (n, text) = zeit_vorschlag(zeile, erwartet).expect("Schreibweise gefunden");
        assert_eq!(text, "09/01/2022 16:59:15");
        let leer = Schrift::default();
        let mut e = Eingabe::aus(&leer, &leer, zeile);
        e.uebernehmen_bis(&leer, zeile, n, &text);
        assert_eq!(e.text(zeile), "09/01/2022 16:59:15 ???");
        // die Ziffern der Uhrzeit gelten auch hinter ihr (gleich aussehend); „N“ und „4“ kommen in ihr nicht vor
        e.geraten_uebertragen(zeile);
        assert_eq!(e.text(zeile), "09/01/2022 16:59:15 ??9");
        assert_eq!(e.zellen.last(), Some(&Zelle::Geraten('9')));
        // ganz andere Zeit: kein Vorschlag
        assert!(zeit_vorschlag(zeile, erwartet + 86_400.0 * 400.0).is_none());
    }

    #[test]
    fn vorlagen_uebernehmen_und_raten() {
        // Vorlagen wie aus einem anderen Programm (Zelle 10×16 mit Rand, Seitenverhältnis dahinter)
        let mut roh = BTreeMap::new();
        for c in "0123456789/:".chars() {
            let mut v = vec![0.0f32; 160];
            for (ry, reihe) in beispiel::zeichen_5x7(c).iter().enumerate() {
                for (rx, b) in reihe.bytes().enumerate() {
                    if b == b'#' {
                        for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                            v[(1 + ry * 2 + dy) * 10 + rx * 2 + dx] = 1.0;
                        }
                    }
                }
            }
            v.push(10.0 / 16.0);
            roh.insert(c.to_string(), vec![v]);
        }
        let d = std::env::temp_dir().join(format!("dp-vorlagen-{}", std::process::id()));
        let p = d.join("schriften.json");
        let mut s = Schriften::laden(Some(p.clone()));
        assert!(s.vorlagen_uebernehmen("{\"0\": [[0.5, 0.5]]}").is_err(), "unbekannte Rastergröße");
        assert!(s.vorlagen_uebernehmen("[1, 2]").is_err());
        assert_eq!(s.vorlagen_uebernehmen(&serde_json::to_string(&roh).unwrap()), Ok(12));
        s.speichern().unwrap();
        let s = Schriften::laden(Some(p.clone()));
        assert_eq!(s.vorlagen.muster.len(), 12, "neben den Schriften gespeichert");
        // Ohne gelernte Schrift rät der Player aus den Vorlagen (orange); Getipptes geht vor, Lernen nimmt beides
        let (b, h) = (1280, 720);
        let bild = beispiel::bild(&["09/01/2022 16:59:15"], b, h, 1);
        let g = bild_lesen(&bild, b, h, &Schrift::default(), None, &dc_ocr::OCR_REGION, None, None);
        let zeile = &g.zeilen[0].0;
        let leer = Schrift::default();
        let mut e = Eingabe::aus(&leer, &s.vorlagen, zeile);
        let geraten = e.zellen.iter().filter(|z| matches!(z, Zelle::Geraten(_))).count();
        assert!(geraten >= 15, "{:?}", e.zellen);
        assert_eq!(e.text(zeile), "09/01/2022 16:59:15");
        e.tippen('0');
        e.vorschlagen(&leer, zeile);
        assert_eq!(e.zellen[0], Zelle::Getippt('0'));
        assert!(matches!(e.zellen[3], Zelle::Vorschlag('0') | Zelle::Geraten('0')));
        let (_, text) = e.zum_lernen(zeile).unwrap();
        assert!(text.starts_with("09/01/2022"), "{text}");
        // Entfernen löscht auch die Datei
        let mut s = Schriften::laden(Some(p.clone()));
        s.vorlagen = Schrift::default();
        s.speichern().unwrap();
        assert!(Schriften::laden(Some(p)).vorlagen.muster.is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn eingabe_zeichen_fuer_zeichen() {
        let (b, h) = (1280, 720);
        let bild = beispiel::bild(&["09/01/2022 16:59:15"], b, h, 1);
        let g = bild_lesen(&bild, b, h, &Schrift::default(), None, &dc_ocr::OCR_REGION, None, None);
        let zeile = &g.zeilen[0].0;
        let s = Schrift::default();
        // ohne Schrift: lauter „?“
        let mut e = Eingabe::aus(&s, &s, zeile);
        assert_eq!(e.zellen.len(), 18);
        assert_eq!(e.text(zeile), "?????????? ????????");
        // Datum tippen: gleich aussehende Zeichen der Uhrzeit füllt der Player selbst
        for c in "09/01/2022".chars() {
            e.tippen(c);
            e.vorschlagen(&s, zeile);
        }
        assert_eq!(e.auswahl, 10);
        assert_eq!(e.text(zeile), "09/01/2022 1???9?1?", "„6“, „:“ und „5“ kommen im Datum nicht vor");
        assert_eq!(e.zellen[10], Zelle::Vorschlag('1'));
        // Rücktaste: das letzte getippte Zeichen wieder „?“ – es sieht aber aus wie die übrigen „2“ (Vorschlag)
        e.zurueck();
        e.vorschlagen(&s, zeile);
        assert_eq!(e.auswahl, 9);
        assert_eq!(e.zellen[9], Zelle::Vorschlag('2'));
        // Bruchstück und Störung: Teil 3 zum Zeichen davor, Teil 4 kein Zeichen
        e.auswahl = 3;
        e.markieren(Zelle::Dazu);
        assert_eq!(e.auswahl, 4);
        e.markieren(Zelle::Weg);
        assert_eq!(e.laeufe().len(), 17);
        let (v, text) = e.zum_lernen(zeile).unwrap();
        assert_eq!(v.glyphen.len(), 17);
        assert_eq!(text, "09/?/20221???9?1?");
        // eine Störung direkt nach dem Leerzeichen weglassen: das Leerzeichen bleibt
        let a = e.laeufe().iter().position(|(i, _)| zeile.leer_vor[*i]).unwrap();
        let i = e.laeufe()[a].0;
        e.auswahl = i;
        e.markieren(Zelle::Weg);
        let t = e.text(zeile);
        assert_eq!(t, "09//2022 ???9?1?", "die „1“ nach dem Leerzeichen fehlt, das Leerzeichen nicht");
    }

    #[test]
    fn schriften_speichern_und_region() {
        let d = std::env::temp_dir().join(format!("dp-schriften-{}", std::process::id()));
        let p = d.join("schriften.json");
        let mut s = Schriften::laden(Some(p.clone()));
        let mut sch = Schrift::default();
        sch.muster.insert('7', Vec::new());
        s.setzen(1920, 1080, sch.clone());
        s.speichern().unwrap();
        let s2 = Schriften::laden(Some(p));
        assert_eq!(s2.fuer(1920, 1080), sch);
        // gleiche Form (verkleinertes Wiedergabebild, Proxy): dieselbe Schrift; andere Form: keine
        assert_eq!(s2.fuer(1280, 720), sch);
        assert_eq!(s2.gelernt_bei(1280, 720), Some((1920, 1080)));
        assert_eq!(s2.fuer(1024, 768), Schrift::default());
        // Lesebereich von Hand, daneben gespeichert
        let mut s3 = Schriften::laden(Some(d.join("schriften.json")));
        let x = Bereich { x: 0.1, y: 0.8, b: 0.5, h: 0.1 };
        s3.bereich_setzen(1920, 1080, Some(x));
        s3.speichern().unwrap();
        let mut s4 = Schriften::laden(Some(d.join("schriften.json")));
        assert_eq!((s4.bereich(1920, 1080), s4.bereich(1280, 720), s4.bereich(640, 480)), (Some(x), Some(x), None));
        s4.bereich_setzen(1920, 1080, None);
        assert_eq!(s4.bereich(1920, 1080), None);
        std::fs::remove_dir_all(d).unwrap();
        // Region um die Demo-Runde
        let r = region(&dp_bibliothek::demo().fahrten);
        assert!(r.lat_min < 51.5 && r.lat_max > 51.5 && r.lon_min < 7.5 && r.lon_max > 7.5);
        assert_eq!(region(&[]), dc_ocr::OCR_REGION);
    }

    #[test]
    fn startzeit_aus_den_lesungen() {
        // eindeutig: Uhrzeit minus Zeit im Video, Median
        let l = vec![(0.0, vec![1000.0]), (1.0, vec![1001.0]), (2.0, vec![1005.0])];
        assert_eq!(startzeit(&l, None), Some(1000.0));
        // mehrdeutig: ohne Bezug nichts, mit Bezug die nähere Lesart
        let tag = 86_400.0 * 30.0;
        let m = vec![(10.0, vec![5010.0, 5010.0 + tag])];
        assert_eq!(startzeit(&m, None), None);
        assert_eq!(startzeit(&m, Some(5000.0 + tag - 300.0)), Some(5000.0 + tag));
        assert_eq!(startzeit(&[], Some(1.0)), None);
    }

    #[test]
    fn kandidaten_fuer_den_automatischen_lauf() {
        let d = std::env::temp_dir().join(format!("dp-ocr-kandidaten-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let video = d.join("FILE0001.MOV");
        std::fs::write(&video, b"Video ohne Telemetrie").unwrap();
        let mut bib = dp_bibliothek::demo();
        let c = &mut bib.clips[0];
        (c.quelle, c.analyse.breite, c.analyse.hoehe) = (dp_bibliothek::Quelle::Datei(video.clone()), 1280, 720);
        let mut schriften = Schriften::default();
        let ocr = d.join("ocr");
        // ohne gelernte Schrift nichts
        assert!(kandidaten(&bib, &schriften, &ocr).is_empty());
        let mut sch = Schrift::default();
        sch.muster.insert('7', Vec::new());
        schriften.setzen(1280, 720, sch);
        let k = kandidaten(&bib, &schriften, &ocr);
        assert_eq!(k.len(), 1);
        assert_eq!((k[0].pfad.clone(), k[0].bezug_s), (video.clone(), bib.clips[0].start_s));
        // schon gelesen ohne Treffer: nicht noch einmal – außer es wurde seitdem dazugelernt
        std::fs::create_dir_all(&ocr).unwrap();
        let ablage = dp_bibliothek::ocr_pfad(&ocr, &video).unwrap();
        let mut b = dc_begleit::Begleitdatei::neu(None, "ocr", Vec::new());
        b.weitere.insert(FELD_STAND.into(), schriften.stand().into());
        std::fs::write(&ablage, b.schreiben()).unwrap();
        assert!(kandidaten(&bib, &schriften, &ocr).is_empty());
        let mut sch = Schrift::default();
        sch.muster.insert('8', Vec::new());
        schriften.setzen(1280, 720, sch);
        assert_eq!(kandidaten(&bib, &schriften, &ocr).len(), 1, "dazugelernt");
        // mit Treffern: nie noch einmal
        let punkt = dc_begleit::Punkt { lat: Some(50.0), lon: Some(8.0), ..Default::default() };
        std::fs::write(&ablage, dc_begleit::Begleitdatei::neu(None, "ocr", vec![punkt]).schreiben()).unwrap();
        assert!(kandidaten(&bib, &schriften, &ocr).is_empty());
        // mit eigener Telemetrie nicht
        std::fs::remove_dir_all(&ocr).unwrap();
        bib.clips[0].analyse.telemetrie_quelle = Some("novatek".into());
        assert!(kandidaten(&bib, &schriften, &ocr).is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }
}
