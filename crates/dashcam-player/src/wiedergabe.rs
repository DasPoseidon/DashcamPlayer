//! Wiedergabe einer Fahrt: je Perspektive ein Strom (Kette über ihre Dateien), gemeinsame Uhr, Texturen.

use dc_heuristik::Rolle;
use dp_bibliothek::{Bibliothek, Quelle};
use dp_wiedergabe::{Dekoder, Fehler, Kette, Strom, Testbild, Uhr};
use std::path::PathBuf;
use std::time::Instant;

/// Auflösung der Wiedergabe: Original oder verkleinert (weniger Last bei vielen hochauflösenden Perspektiven).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Aufloesung {
    #[default]
    Original,
    Hoechstens1920,
    Hoechstens1280,
}

impl Aufloesung {
    pub const ALLE: [Aufloesung; 3] = [Aufloesung::Original, Aufloesung::Hoechstens1920, Aufloesung::Hoechstens1280];

    /// Größte Bildbreite; `None` = wie aufgenommen.
    pub fn max_breite(self) -> Option<u32> {
        match self {
            Aufloesung::Original => None,
            Aufloesung::Hoechstens1920 => Some(1920),
            Aufloesung::Hoechstens1280 => Some(1280),
        }
    }

    /// Die kleinere von beiden.
    pub fn kleinere(self, o: Aufloesung) -> Aufloesung {
        match (self.max_breite(), o.max_breite()) {
            (None, _) => o,
            (_, None) => self,
            (Some(a), Some(b)) => {
                if a <= b {
                    self
                } else {
                    o
                }
            }
        }
    }
}

/// Darstellung der Videobilder: linear und mit Mipmaps, damit verkleinert gezeigte hohe Auflösungen nicht flimmern.
const TEXTUR: egui::TextureOptions = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
/// Ohne Mipmaps – für Bilder, die etwa in Bildschirmgröße oder vergrößert gezeigt werden (spart deren Erzeugung).
const TEXTUR_OHNE_MIPMAPS: egui::TextureOptions = egui::TextureOptions::LINEAR;

/// Dekodierbreiten, wenn sich die Auflösung nach der gezeigten Größe richtet; darüber: wie aufgenommen.
const STUFEN: [u32; 6] = [480, 640, 960, 1280, 1920, 2560];
/// Bis zu dieser Breite darf ein laufendes Bild ohne Deblocking-Filter dekodiert werden (klein gezeigt).
const SCHNELL_BIS: u32 = 640;
/// Wartezeit, bevor eine Perspektive in höherer bzw. niedrigerer Auflösung neu startet (s).
const HOCH_NACH_S: f64 = 0.25;
const RUNTER_NACH_S: f64 = 2.0;
/// So lange nicht gezeigt, ruht eine Perspektive (s).
const VERSTECKT_NACH_S: f64 = 1.0;

/// Kleinere von zwei Breitengrenzen (`None`: keine Grenze).
fn kleinere_grenze(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, None) => x,
        (None, y) => y,
    }
}

/// Dekodierbreite für ein Bild, das `px` Bildschirmpunkte breit gezeigt wird (ganze Bildbreite). `None`: wie
/// aufgenommen.
fn stufe_fuer(px: f32, quell_breite: u32) -> Option<u32> {
    STUFEN.iter().copied().find(|&s| s as f32 >= px).filter(|&s| s < quell_breite)
}

pub struct Perspektive {
    pub rolle: Rolle,
    pub strom: Result<Strom, Fehler>,
    pub textur: Option<egui::TextureHandle>,
    pub gezeigt: f64,
    pub seitenverhaeltnis: f32,
    /// Zuletzt gezeigtes Bild (für Standbilder).
    pub letztes: Option<dp_wiedergabe::Bild>,
    /// Zur gezeigten Zeit gibt es von dieser Perspektive keine Aufnahme (Lücke, vor dem ersten oder nach dem letzten
    /// Teil) – dann darf nicht das alte Bild stehen bleiben, als gehöre es zu dieser Zeit.
    pub luecke: bool,
    /// Zoom im Bild (1 = ganz) und Verschiebung des Bildmittelpunkts in Bildschirmpunkten.
    pub zoom: f32,
    pub versatz: egui::Vec2,
    /// Zeitversatz (s, L-3.9): gezeigt wird das Bild zur Uhrzeit minus diesem Wert.
    pub zeitversatz: f64,
    /// Zeigt gerade den Proxy statt des Originals (L-3.6).
    pub proxy: bool,
    /// Ruht: wird nicht gezeigt und nicht dekodiert (z. B. im Vergleich nicht gewählt).
    pub ruht: bool,
    /// Ruht, weil sie gerade nirgends gezeigt wird (das letzte Bild bleibt); nur bei angepasster Auflösung.
    pub versteckt: bool,
    /// Größte Breite des laufenden Stroms (`None`: wie aufgenommen) und ob er ohne Deblocking-Filter dekodiert.
    pub breite: Option<u32>,
    pub schnell: bool,
    /// In diesem Bild gemeldete Anzeigebreite in Bildschirmpixeln (größte Meldung) und die zuletzt gemeldete.
    anzeige: std::cell::Cell<f32>,
    anzeige_zuletzt: f32,
    /// Wann zuletzt gezeigt.
    gemeldet: Instant,
    /// Geplanter Wechsel der Breite: Ziel und seit wann es gilt.
    wechsel: Option<(Option<u32>, bool, Instant)>,
    quellen: Quellen,
}

impl Perspektive {
    /// Meldet, dass das Bild gerade `px` Bildschirmpixel breit gezeigt wird (ganze Bildbreite, also mit Zoom und
    /// Zuschnitt). Danach richtet sich die Dekodierbreite; was nicht gemeldet wird, ruht nach kurzer Zeit.
    pub fn anzeige_melden(&self, px: f32) {
        if px.is_finite() && px > self.anzeige.get() {
            self.anzeige.set(px);
        }
    }
}

/// Woraus der Strom einer Perspektive entsteht: Teile, Bildgröße, Originale und (falls erstellt) Proxies.
struct Quellen {
    teile: Vec<(f64, f64)>,
    bild: (u32, u32, f64),
    original: Vec<Quelle>,
    /// Je Teil der Proxy oder – wo keiner existiert – das Original; `None`, wenn es gar keinen Proxy gibt.
    proxy: Option<Vec<Quelle>>,
}

fn strom_starten(
    q: &Quellen,
    proxy: bool,
    hardware: bool,
    max_breite: Option<u32>,
    schnell: bool,
) -> Result<Strom, Fehler> {
    let quellen = if proxy { q.proxy.clone().unwrap_or_else(|| q.original.clone()) } else { q.original.clone() };
    let (teile, bild) = (q.teile.clone(), q.bild);
    // Proxies sind klein – Hardware-Dekodierung lohnt dort nicht
    let hw = hardware && !proxy;
    Strom::starten(move || {
        let k = Kette::neu(&teile, bild, Box::new(move |i| oeffnen_schnell(&quellen[i], hw, max_breite, schnell)));
        Ok(Box::new(k) as Box<dyn Dekoder>)
    })
}

fn proxy_quellen(bib: &Bibliothek, clips: &[usize], ordner: Option<&std::path::Path>) -> Option<Vec<Quelle>> {
    let v: Vec<Option<Quelle>> = clips.iter().map(|&c| crate::proxies::vorhanden(ordner, &bib.clips[c])).collect();
    v.iter()
        .any(Option::is_some)
        .then(|| v.into_iter().zip(clips).map(|(p, &c)| p.unwrap_or_else(|| bib.clips[c].quelle.clone())).collect())
}

pub struct Wiedergabe {
    pub fahrt: usize,
    pub uhr: Uhr,
    beginn: Instant,
    pub perspektiven: Vec<Perspektive>,
    /// Perspektiven mit Dateien, aus denen Ton kommen kann: Rolle und Dateien (Pfad, Beginn, Dauer).
    ton_quellen: Vec<(Rolle, TonDateien)>,
    /// Welche davon zu hören ist (L-3.7; Standard: Front, sonst die erste).
    ton_wahl: usize,
    ton: Ton,
    hardware: bool,
    /// Größte Bildbreite (`None`: Original).
    max_breite: Option<u32>,
    /// Auflösung nach der gezeigten Größe richten, Ungezeigtes ruhen lassen (abschaltbar).
    anpassen: bool,
    /// Lastmessung für die Proxy-Automatik: Zeitpunkt und Summe aus Hängern und verworfenen Bildern.
    messung: Option<(Instant, u64)>,
    /// Große Last gemessen (gilt bis zur nächsten Pause).
    pub last_hoch: bool,
}

/// Dateien einer Perspektive für den Ton: Pfad, Beginn in der Fahrt, Dauer.
type TonDateien = Vec<(PathBuf, f64, f64)>;

/// Zustand der Tonausgabe (L-3).
enum Ton {
    Aus,
    #[cfg(feature = "ton")]
    An(dp_wiedergabe::ton::Ton),
    /// Kein Ausgabegerät o. Ä. – nicht bei jedem Bild neu versuchen.
    #[cfg_attr(not(feature = "ton"), allow(dead_code))]
    Fehler(String),
}

/// Dekoder für eine Quelle; Bilder höchstens `max_breite` breit, `None`: wie aufgenommen (ohne FFmpeg ungenutzt).
pub fn oeffnen(q: &Quelle, hardware: bool, max_breite: Option<u32>) -> Result<Box<dyn Dekoder>, Fehler> {
    oeffnen_schnell(q, hardware, max_breite, false)
}

/// Wie [`oeffnen`]; `schnell`: ohne Deblocking-Filter (für klein gezeigte Bilder).
fn oeffnen_schnell(
    q: &Quelle,
    hardware: bool,
    max_breite: Option<u32>,
    schnell: bool,
) -> Result<Box<dyn Dekoder>, Fehler> {
    match q {
        Quelle::Testbild { farbe, breite, hoehe, bilder_je_s } => {
            Ok(Box::new(Testbild::neu(*breite, *hoehe, *bilder_je_s, 1e9, *farbe)))
        }
        Quelle::NurTelemetrie(p) => Err(Fehler(format!("{}: nur Telemetrie", p.display()))),
        #[cfg(feature = "ffmpeg")]
        Quelle::Datei(p) => {
            Ok(Box::new(dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen_schnell(p, max_breite, hardware, schnell)?))
        }
        #[cfg(not(feature = "ffmpeg"))]
        Quelle::Datei(p) => {
            let _ = (hardware, max_breite, schnell);
            Err(Fehler(format!("{}: ohne FFmpeg gebaut", p.display())))
        }
    }
}

impl Wiedergabe {
    /// `hardware`: Hardware-Dekodierung versuchen (Rückfall auf Software ohne passendes Gerät).
    /// `proxies`: Ordner der Proxies (L-3.6); vorhandene werden je nach Modus statt der Originale gezeigt.
    /// `aufloesung`: Größte Bildbreite der Originale.
    pub fn neu(
        bib: &Bibliothek,
        fahrt: usize,
        hardware: bool,
        proxies: Option<&std::path::Path>,
        aufloesung: Aufloesung,
    ) -> Self {
        let max_breite = aufloesung.max_breite();
        let f = &bib.fahrten[fahrt];
        let mut ton_quellen: Vec<(Rolle, TonDateien)> = Vec::new();
        let perspektiven = f
            .spuren
            .iter()
            .filter_map(|s| {
                // Teile ohne Video (nur Telemetrie) sind für die Wiedergabe Lücken
                let mit_video: Vec<&dp_bibliothek::Teil> = s.teile.iter().filter(|t| !t.nur_telemetrie).collect();
                let erster = mit_video.first()?;
                let dateien: Vec<(PathBuf, f64, f64)> = mit_video
                    .iter()
                    .filter_map(|t| match &bib.clips[t.clip].quelle {
                        Quelle::Datei(p) => Some((p.clone(), t.start_s, t.dauer_s)),
                        _ => None,
                    })
                    .collect();
                if !dateien.is_empty() {
                    ton_quellen.push((s.rolle, dateien));
                }
                let clips: Vec<usize> = mit_video.iter().map(|t| t.clip).collect();
                let a = &bib.clips[erster.clip].analyse;
                let (b, h) = (u32::from(a.breite).max(2), u32::from(a.hoehe).max(2));
                let quellen = Quellen {
                    teile: mit_video.iter().map(|t| (t.start_s, t.dauer_s)).collect(),
                    bild: (b, h, a.bilder_je_s.unwrap_or(30.0)),
                    original: clips.iter().map(|&c| bib.clips[c].quelle.clone()).collect(),
                    proxy: proxy_quellen(bib, &clips, proxies),
                };
                let strom = strom_starten(&quellen, false, hardware, max_breite, false);
                Some(Perspektive {
                    rolle: s.rolle,
                    strom,
                    textur: None,
                    gezeigt: -1.0,
                    // ohne Medieninfo: 16:9, das übliche Format von Dashcams
                    seitenverhaeltnis: if a.breite > 0 && a.hoehe > 0 { b as f32 / h as f32 } else { 16.0 / 9.0 },
                    letztes: None,
                    luecke: false,
                    zoom: 1.0,
                    versatz: egui::Vec2::ZERO,
                    zeitversatz: 0.0,
                    proxy: false,
                    ruht: false,
                    versteckt: false,
                    breite: max_breite,
                    schnell: false,
                    anzeige: std::cell::Cell::new(0.0),
                    anzeige_zuletzt: 0.0,
                    gemeldet: Instant::now(),
                    wechsel: None,
                    quellen,
                })
            })
            .collect();
        let ton_wahl = ton_quellen.iter().position(|(r, _)| *r == Rolle::Front).unwrap_or(0);
        Self {
            fahrt,
            uhr: Uhr::neu(f.dauer_s),
            beginn: Instant::now(),
            perspektiven,
            ton_quellen,
            ton_wahl,
            ton: Ton::Aus,
            hardware,
            max_breite,
            anpassen: false,
            messung: None,
            last_hoch: false,
        }
    }

    /// Nach dem Erstellen von Proxies: neu nachsehen, welche es gibt (der laufende Strom bleibt).
    pub fn proxies_auffrischen(&mut self, bib: &Bibliothek, ordner: Option<&std::path::Path>) {
        let Some(f) = bib.fahrten.get(self.fahrt) else { return };
        for p in &mut self.perspektiven {
            let Some(s) = f.spuren.iter().find(|s| s.rolle == p.rolle) else { continue };
            let clips: Vec<usize> = s.teile.iter().filter(|t| !t.nur_telemetrie).map(|t| t.clip).collect();
            p.quellen.proxy = proxy_quellen(bib, &clips, ordner);
        }
    }

    /// Last messen: wächst die Zahl der Hänger und verworfenen Bilder während der Wiedergabe deutlich, gilt die
    /// Last als groß – bis zur nächsten Pause.
    fn last_messen(&mut self) {
        if !self.uhr.laeuft() {
            self.last_hoch = false;
            self.messung = None;
            return;
        }
        let summe: u64 = self
            .perspektiven
            .iter()
            .filter_map(|p| p.strom.as_ref().ok())
            .map(|s| s.statistik.haenger + s.statistik.verworfen)
            .sum();
        let jetzt = Instant::now();
        match self.messung {
            Some((seit, alt)) if jetzt.duration_since(seit).as_secs_f64() >= 2.0 => {
                // nach einem Neustart eines Stroms beginnt die Zählung neu (dann kleiner als vorher)
                let zuwachs = summe.saturating_sub(alt);
                if zuwachs > 4 * self.perspektiven.len().max(1) as u64 {
                    self.last_hoch = true;
                }
                self.messung = Some((jetzt, summe));
            }
            None => self.messung = Some((jetzt, summe)),
            _ => {}
        }
    }

    /// Je Perspektive Proxy oder Original wählen (L-3.6). `fokus`: die fokussierte (maximierte) Perspektive – sie
    /// zeigt im Modus Auto immer das Original, ebenso jede Ansicht, solange angehalten ist.
    pub fn proxies_waehlen(&mut self, modus: crate::proxies::Modus, fokus: Option<usize>) {
        use crate::proxies::Modus;
        self.last_messen();
        let (laeuft, hoch, t) = (self.uhr.laeuft(), self.last_hoch, self.zeit());
        for (i, p) in self.perspektiven.iter_mut().enumerate() {
            let soll = p.quellen.proxy.is_some()
                && match modus {
                    Modus::Original => false,
                    Modus::Proxy => true,
                    Modus::Auto => laeuft && hoch && fokus != Some(i),
                };
            if soll == p.proxy || p.ruht || p.versteckt {
                continue;
            }
            p.proxy = soll;
            p.strom = strom_starten(&p.quellen, soll, self.hardware, p.breite, p.schnell);
            if let Ok(s) = &mut p.strom {
                s.suchen((t - p.zeitversatz).max(0.0));
            }
            p.gezeigt = -1.0;
        }
    }

    /// Nur diese Perspektiven dekodieren (`None`: alle) – das Frontbild (bzw. ohne Front das erste) immer. Die übrigen
    /// ruhen: ihr Strom endet, beim Wiederaufnehmen startet er an der jetzigen Stelle neu. Der Ton bleibt wählbar.
    pub fn nur_rollen(&mut self, rollen: Option<&[Rolle]>) {
        let haupt = self.perspektiven.iter().position(|p| p.rolle == Rolle::Front).unwrap_or(0);
        let t = self.zeit();
        for (i, p) in self.perspektiven.iter_mut().enumerate() {
            let an = i == haupt || rollen.is_none_or(|r| r.contains(&p.rolle));
            if an != p.ruht {
                continue;
            }
            p.ruht = !an;
            p.versteckt = false;
            p.gemeldet = Instant::now();
            if an {
                p.strom = strom_starten(&p.quellen, p.proxy, self.hardware, p.breite, p.schnell);
                if let Ok(s) = &mut p.strom {
                    s.suchen((t - p.zeitversatz).max(0.0));
                }
            } else {
                p.strom = Err(dp_wiedergabe::Fehler("ruht".into()));
                p.textur = None;
            }
            p.gezeigt = -1.0;
        }
    }

    /// Andere Auflösung: die Ströme der Originale neu starten (an derselben Stelle).
    pub fn aufloesung_setzen(&mut self, a: Aufloesung) {
        let max = a.max_breite();
        if max == self.max_breite {
            return;
        }
        self.max_breite = max;
        let t = self.zeit();
        let anpassen = self.anpassen;
        for p in &mut self.perspektiven {
            // angepasst: nur kappen, was über der neuen Grenze liegt (der Rest folgt der gezeigten Größe)
            let neu = if anpassen { kleinere_grenze(p.breite, max) } else { max };
            if neu == p.breite {
                continue;
            }
            p.breite = neu;
            p.wechsel = None;
            if p.proxy || p.ruht || p.versteckt {
                continue;
            }
            p.strom = strom_starten(&p.quellen, false, self.hardware, neu, p.schnell);
            if let Ok(s) = &mut p.strom {
                s.suchen((t - p.zeitversatz).max(0.0));
            }
            p.gezeigt = -1.0;
        }
    }

    /// Auflösung nach der gezeigten Größe richten und Ungezeigtes ruhen lassen (Einstellung, L-3.6). Aus: alle
    /// Perspektiven in der eingestellten Auflösung.
    pub fn anpassen_setzen(&mut self, an: bool) {
        if an == self.anpassen {
            return;
        }
        self.anpassen = an;
        if !an {
            let (t, max) = (self.zeit(), self.max_breite);
            for p in &mut self.perspektiven {
                p.wechsel = None;
                let neu_starten = p.versteckt || p.breite != max || p.schnell;
                p.versteckt = false;
                p.breite = max;
                p.schnell = false;
                if neu_starten && !p.ruht {
                    Self::neu_starten(p, self.hardware, t);
                }
            }
        }
    }

    fn neu_starten(p: &mut Perspektive, hardware: bool, t: f64) {
        p.strom = strom_starten(&p.quellen, p.proxy, hardware, p.breite, p.schnell);
        if let Ok(s) = &mut p.strom {
            s.suchen((t - p.zeitversatz).max(0.0));
        }
        p.gezeigt = -1.0;
    }

    /// Einmal je Bild, vor [`Self::aktualisieren`]: nach den im letzten Bild gemeldeten Anzeigegrößen
    /// ([`Perspektive::anzeige_melden`]) die Dekodierbreite wählen – kleiner gezeigte Perspektiven kleiner (bis
    /// [`SCHNELL_BIS`] auch ohne Deblocking-Filter), vergrößerte (Zoom) und angehaltene in voller Auflösung. Was
    /// eine Weile nirgends gezeigt wurde, ruht; das letzte Bild bleibt stehen.
    /// `laeuft`: ob die Bilder gerade laufen (im Vergleich die Uhr der ersten Fahrt).
    pub fn stroeme_anpassen(&mut self, laeuft: bool) {
        self.stroeme_anpassen_bei(laeuft, Instant::now());
    }

    fn stroeme_anpassen_bei(&mut self, laeuft: bool, jetzt: Instant) {
        if !self.anpassen {
            return;
        }
        let (t, max, hardware) = (self.zeit(), self.max_breite, self.hardware);
        for p in &mut self.perspektiven {
            let px = p.anzeige.replace(0.0);
            if px > 0.0 {
                p.gemeldet = jetzt;
                p.anzeige_zuletzt = px;
            }
            if p.ruht {
                continue;
            }
            if px <= 0.0 {
                if !p.versteckt && jetzt.duration_since(p.gemeldet).as_secs_f64() > VERSTECKT_NACH_S {
                    p.versteckt = true;
                    p.wechsel = None;
                    p.strom = Err(Fehler("versteckt".into()));
                }
                continue;
            }
            // voll: angehalten (Standbild) oder vergrößert – alles zeigen, was die Datei hergibt
            let voll = !laeuft || p.zoom > 1.0;
            let breite = if voll { max } else { kleinere_grenze(stufe_fuer(px, p.quellen.bild.0), max) };
            let schnell = !voll && breite.is_some_and(|b| b <= SCHNELL_BIS);
            if p.versteckt {
                p.versteckt = false;
                (p.breite, p.schnell, p.wechsel) = (breite, schnell, None);
                Self::neu_starten(p, hardware, t);
                continue;
            }
            if p.proxy || (breite, schnell) == (p.breite, p.schnell) {
                p.wechsel = None;
                continue;
            }
            let rang = |b: Option<u32>, s: bool| (b.unwrap_or(u32::MAX), !s);
            let warten = if rang(breite, schnell) > rang(p.breite, p.schnell) { HOCH_NACH_S } else { RUNTER_NACH_S };
            let seit = match p.wechsel {
                Some((b, s, seit)) if (b, s) == (breite, schnell) => seit,
                _ => {
                    p.wechsel = Some((breite, schnell, jetzt));
                    jetzt
                }
            };
            if jetzt.duration_since(seit).as_secs_f64() >= warten {
                (p.breite, p.schnell, p.wechsel) = (breite, schnell, None);
                Self::neu_starten(p, hardware, t);
            }
        }
    }

    /// Standbild der Perspektive `i` in voller Auflösung: das gezeigte Bild, bei verkleinerter Wiedergabe neu aus
    /// den Originalen dekodiert.
    pub fn standbild(&self, i: usize) -> Option<dp_wiedergabe::Bild> {
        let p = self.perspektiven.get(i)?;
        let b = p.letztes.clone()?;
        if b.breite >= p.quellen.bild.0 {
            return Some(b);
        }
        let quellen = p.quellen.original.clone();
        let mut k = Kette::neu(&p.quellen.teile, p.quellen.bild, Box::new(move |i| oeffnen(&quellen[i], false, None)));
        let voll = k.suchen(b.zeit_s).ok().and_then(|()| k.naechstes().ok().flatten());
        Some(voll.filter(|v| (v.zeit_s - b.zeit_s).abs() < 0.1).unwrap_or(b))
    }

    /// Hat die Fahrt Dateien, aus denen Ton kommen kann (und ist die Ausgabe eingebaut)?
    pub fn ton_moeglich(&self) -> bool {
        cfg!(feature = "ton") && !self.ton_quellen.is_empty()
    }

    /// Perspektiven, deren Ton wählbar ist, und die gewählte.
    pub fn ton_rollen(&self) -> (Vec<Rolle>, usize) {
        (self.ton_quellen.iter().map(|(r, _)| *r).collect(), self.ton_wahl)
    }

    /// Dateien (Pfad, Beginn in der Fahrt) der Perspektive, deren Ton gewählt ist.
    pub fn ton_dateien(&self) -> Vec<(PathBuf, f64)> {
        self.ton_quellen
            .get(self.ton_wahl)
            .map(|(_, d)| d.iter().map(|(p, s, _)| (p.clone(), *s)).collect())
            .unwrap_or_default()
    }

    /// Ton einer anderen Perspektive hören.
    pub fn ton_waehlen(&mut self, i: usize) {
        if i < self.ton_quellen.len() && i != self.ton_wahl {
            self.ton_wahl = i;
            self.ton = Ton::Aus;
        }
    }

    /// Warum kein Ton läuft (z. B. kein Ausgabegerät).
    pub fn ton_fehler(&self) -> Option<&str> {
        match &self.ton {
            Ton::Fehler(e) => Some(e),
            _ => None,
        }
    }

    /// Jedes Bild aufrufen: Ton ein/aus, Lautstärke 0–1. Aus gibt das Ausgabegerät frei.
    pub fn ton_aktualisieren(&mut self, an: bool, lautstaerke: f32) {
        let (t, laeuft, tempo) = (self.zeit(), self.uhr.laeuft(), self.uhr.tempo());
        self.ton_aktualisieren_bei(an, lautstaerke, t, laeuft, tempo);
    }

    /// Wie [`Self::ton_aktualisieren`], aber zur Fahrtzeit `t` von außen (z. B. ortsgleich im Vergleich).
    pub fn ton_aktualisieren_bei(&mut self, an: bool, lautstaerke: f32, t: f64, laeuft: bool, tempo: f64) {
        if !an || !self.ton_moeglich() {
            self.ton = Ton::Aus;
            return;
        }
        #[cfg(feature = "ton")]
        {
            if matches!(self.ton, Ton::Aus) {
                self.ton = match dp_wiedergabe::ton::Ton::neu(self.ton_quellen[self.ton_wahl].1.clone()) {
                    Ok(t) => Ton::An(t),
                    Err(e) => Ton::Fehler(e.0),
                };
            }
            // Zeitversatz der Perspektive, deren Ton läuft
            let rolle = self.ton_quellen[self.ton_wahl].0;
            let zv = self.perspektiven.iter().find(|p| p.rolle == rolle).map_or(0.0, |p| p.zeitversatz);
            if let Ton::An(ton) = &mut self.ton {
                ton.lautstaerke_setzen(lautstaerke, false);
                ton.aktualisieren(t - zv, laeuft, tempo);
            }
        }
        #[cfg(not(feature = "ton"))]
        let _ = (lautstaerke, t, laeuft, tempo);
    }

    pub fn wand(&self) -> f64 {
        self.beginn.elapsed().as_secs_f64()
    }

    /// Datei (Original, nicht Proxy) und Zeit darin, die Perspektive `i` zur Fahrtzeit `t` zeigt.
    pub fn datei_bei(&self, i: usize, t: f64) -> Option<(PathBuf, f64)> {
        let p = self.perspektiven.get(i)?;
        let tp = t - p.zeitversatz;
        let ((start, _), q) =
            p.quellen.teile.iter().zip(&p.quellen.original).find(|((s, d), _)| tp >= *s && tp < s + d)?;
        match q {
            Quelle::Datei(pfad) => Some((pfad.clone(), tp - start)),
            _ => None,
        }
    }

    pub fn zeit(&self) -> f64 {
        self.uhr.zeit(self.wand())
    }

    pub fn umschalten(&mut self) {
        let w = self.wand();
        // Am Ende beginnt „Abspielen“ von vorn: die Ströme gleich mit an den Anfang setzen – sonst stellte nur die
        // Uhr zurück, der Ton liefe sofort, und das Bild käme erst, wenn die Ströme den Rücksprung bemerken
        if !self.uhr.laeuft() && self.uhr.am_ende(w) {
            self.suchen(0.0);
        }
        self.uhr.umschalten(w);
    }

    pub fn suchen(&mut self, t: f64) {
        let w = self.wand();
        self.uhr.suchen(t, w);
        for p in &mut self.perspektiven {
            if let Ok(s) = &mut p.strom {
                s.suchen((t - p.zeitversatz).max(0.0));
            }
        }
    }

    /// Nur die Uhr auf `t` stellen, ohne die Ströme neu anzusetzen – für Wiedergaben, die von außen geführt werden
    /// (Vergleich): Ein später neu gestarteter Strom (zugeschaltete Perspektive) beginnt dann an der richtigen Stelle.
    pub fn uhr_stellen(&mut self, t: f64) {
        let w = self.wand();
        self.uhr.suchen(t, w);
    }

    /// Zeitversatz je Perspektive aus den Einstellungen (je Rolle); bei Änderung neu ansetzen.
    pub fn zeitversatz_setzen(
        &mut self,
        ausrichtung: &std::collections::BTreeMap<String, crate::ansicht::Ausrichtung>,
    ) {
        let mut geaendert = false;
        for p in &mut self.perspektiven {
            let v = ausrichtung.get(p.rolle.name()).map_or(0.0, |a| f64::from(a.versatz_ms) / 1000.0);
            if (v - p.zeitversatz).abs() > 1e-9 {
                p.zeitversatz = v;
                geaendert = true;
            }
        }
        if geaendert {
            let t = self.zeit();
            self.suchen(t);
        }
    }

    pub fn tempo(&mut self, tempo: f64) {
        let w = self.wand();
        self.uhr.tempo_setzen(tempo, w);
    }

    /// Bild zurück/vor (anhalten, dann um eine Bilddauer springen).
    pub fn bild(&mut self, schritte: f64) {
        let w = self.wand();
        self.uhr.anhalten(w);
        let fps = self
            .perspektiven
            .iter()
            .filter_map(|p| p.strom.as_ref().ok())
            .map(|s| s.info().bilder_je_s)
            .fold(30.0, f64::max);
        let t = (self.zeit() + schritte / fps).max(0.0);
        self.suchen(t);
    }

    /// Texturen auf den Stand der Uhr bringen.
    pub fn aktualisieren(&mut self, ctx: &egui::Context) {
        let t = self.zeit();
        self.aktualisieren_bei(ctx, t);
    }

    /// Texturen für die Zeit `t` statt der eigenen Uhr (z. B. die zweite Fahrt eines Vergleichs).
    pub fn aktualisieren_bei(&mut self, ctx: &egui::Context, t: f64) {
        // Nach einem Sprung (auch angehalten) neu zeichnen, bis das Zielbild da ist (D-16: sonst erst nach Sekunden)
        if self.perspektiven.iter().any(|p| p.strom.as_ref().is_ok_and(|s| s.sprung_wartet(SPRUNG_WARTEN))) {
            ctx.request_repaint_after(std::time::Duration::from_millis(15));
        }
        for p in &mut self.perspektiven {
            p.luecke = keine_aufnahme(&p.quellen.teile, t - p.zeitversatz);
            let Ok(s) = &mut p.strom else { continue };
            let Some(b) = s.bild_fuer(t - p.zeitversatz) else { continue };
            if (b.zeit_s - p.gezeigt).abs() < 1e-9 {
                continue;
            }
            p.gezeigt = b.zeit_s;
            p.letztes = Some(b.clone());
            p.seitenverhaeltnis = b.breite as f32 / b.hoehe as f32;
            // Videobilder sind deckend: vormultipliziert ist dasselbe, nur ohne Umrechnung je Bildpunkt
            let bild = egui::ColorImage::from_rgba_premultiplied([b.breite as usize, b.hoehe as usize], &b.rgba);
            // Mipmaps nur, wo deutlich verkleinert gezeigt wird (sonst unnötige Arbeit je Bild)
            let verkleinert = p.anzeige_zuletzt <= 0.0 || b.breite as f32 > 1.25 * p.anzeige_zuletzt;
            let art = if verkleinert { TEXTUR } else { TEXTUR_OHNE_MIPMAPS };
            match &mut p.textur {
                Some(tx) => tx.set(bild, art),
                None => p.textur = Some(ctx.load_texture(format!("perspektive-{:?}", p.rolle), bild, art)),
            }
        }
    }
}

/// Kein Teil (Start, Dauer) deckt die Zeit `t` ab. Etwas Spielraum an den Rändern, damit der Übergang zwischen zwei
/// Dateien und das letzte Bild nicht als Lücke gelten.
fn keine_aufnahme(teile: &[(f64, f64)], t: f64) -> bool {
    const RAND_S: f64 = 0.25;
    !teile.is_empty() && !teile.iter().any(|&(start, dauer)| t >= start - RAND_S && t <= start + dauer + RAND_S)
}

/// So lange nach einem Sprung wird höchstens auf das Zielbild gewartet (und dafür neu gezeichnet).
const SPRUNG_WARTEN: std::time::Duration = std::time::Duration::from_secs(3);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansicht::Ausrichtung;
    use std::collections::BTreeMap;

    /// Bis der Dekoder-Faden das Bild zu `t` geliefert hat, aktualisieren.
    fn warten(w: &mut Wiedergabe, ctx: &egui::Context, t: f64) {
        let beginn = Instant::now();
        while beginn.elapsed().as_secs() < 5 {
            w.aktualisieren_bei(ctx, t);
            // erst fertig, wenn jede Perspektive das Bild zu ihrer Zeit zeigt (vorher steht noch das alte)
            if w.perspektiven.iter().all(|p| (p.gezeigt - (t - p.zeitversatz)).abs() < 0.1) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn kleinere_aufloesung() {
        use Aufloesung::*;
        assert_eq!(Original.kleinere(Hoechstens1280), Hoechstens1280);
        assert_eq!(Hoechstens1280.kleinere(Original), Hoechstens1280);
        assert_eq!(Hoechstens1920.kleinere(Hoechstens1280), Hoechstens1280);
        assert_eq!(Original.kleinere(Original), Original);
    }

    #[test]
    fn luecke_zwischen_dateien() {
        // zwei 60-s-Dateien, dazwischen eine fehlende Minute
        let teile = [(0.0, 60.0), (120.0, 60.0)];
        assert!(!keine_aufnahme(&teile, 0.0) && !keine_aufnahme(&teile, 59.9) && !keine_aufnahme(&teile, 60.1));
        assert!(keine_aufnahme(&teile, 61.0) && keine_aufnahme(&teile, 90.0) && keine_aufnahme(&teile, 119.0));
        assert!(!keine_aufnahme(&teile, 119.9) && !keine_aufnahme(&teile, 180.0));
        // Heck beginnt später bzw. endet früher als die Fahrt
        assert!(keine_aufnahme(&teile, 200.0) && keine_aufnahme(&[(10.0, 50.0)], 5.0));
        assert!(!keine_aufnahme(&[], 5.0));
    }

    #[test]
    fn sprung_wartet_bis_zum_zielbild() {
        // Nach einem Sprung (auch angehalten) wartet der Strom auf das Zielbild – solange zeichnet die Oberfläche neu
        // (D-16: sonst blieb das alte Bild ≈ 5 s stehen); danach nicht mehr, und nach der Frist auch ohne Bild nicht
        let bib = dp_bibliothek::demo();
        let mut w = Wiedergabe::neu(&bib, 0, false, None, Aufloesung::Original);
        let ctx = egui::Context::default();
        warten(&mut w, &ctx, 0.0);
        let wartet =
            |w: &Wiedergabe, bis| w.perspektiven.iter().any(|p| p.strom.as_ref().is_ok_and(|s| s.sprung_wartet(bis)));
        assert!(!wartet(&w, SPRUNG_WARTEN), "ohne Sprung wartet nichts");
        w.suchen(20.0);
        assert!(wartet(&w, SPRUNG_WARTEN), "direkt nach dem Sprung");
        assert!(!wartet(&w, std::time::Duration::ZERO), "nach der Frist nicht mehr");
        warten(&mut w, &ctx, 20.0);
        assert!(!wartet(&w, SPRUNG_WARTEN), "Zielbild ist da");
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
    }

    #[test]
    fn abspielen_am_ende_setzt_die_stroeme_an_den_anfang() {
        // Am Ende „Abspielen“: Uhr und Ströme beginnen gemeinsam von vorn – das Bild wartet nicht (Bericht
        // 2026-12-18: Ton sofort, Bild erst nach etwa 1 s)
        let bib = dp_bibliothek::demo();
        let mut w = Wiedergabe::neu(&bib, 0, false, None, Aufloesung::Original);
        let ctx = egui::Context::default();
        let ende = w.uhr.ende();
        w.suchen(ende);
        warten(&mut w, &ctx, ende);
        assert!(w.uhr.am_ende(w.wand()));
        w.umschalten();
        assert!(w.uhr.laeuft() && w.zeit() < 0.5, "{}", w.zeit());
        let springt = w.perspektiven.iter().any(|p| p.strom.as_ref().is_ok_and(|s| s.sprung_wartet(SPRUNG_WARTEN)));
        assert!(springt, "Ströme setzen am Anfang neu an");
        w.umschalten();
        let t = w.zeit();
        warten(&mut w, &ctx, t);
        assert!(w.perspektiven.iter().all(|p| p.gezeigt < 1.0), "Bild vom Anfang");
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
    }

    #[test]
    fn zeitversatz_je_perspektive() {
        let bib = dp_bibliothek::demo();
        let fahrt =
            (0..bib.fahrten.len()).find(|i| bib.fahrten[*i].spuren.len() > 1).expect("Demo mit mehreren Perspektiven");
        let mut w = Wiedergabe::neu(&bib, fahrt, false, None, Aufloesung::Original);
        let ctx = egui::Context::default();
        let rolle = w.perspektiven[0].rolle;
        let mut a = BTreeMap::new();
        a.insert(rolle.name().to_owned(), Ausrichtung { versatz_ms: 2000, ..Default::default() });
        w.zeitversatz_setzen(&a);
        w.suchen(10.0);
        warten(&mut w, &ctx, 10.0);
        // erste Perspektive zeigt das Bild von 8 s, die übrigen das von 10 s
        assert!((w.perspektiven[0].gezeigt - 8.0).abs() < 0.1, "{}", w.perspektiven[0].gezeigt);
        for p in &w.perspektiven[1..] {
            assert!((p.gezeigt - 10.0).abs() < 0.1, "{:?}: {}", p.rolle, p.gezeigt);
        }
        // zurück auf 0: wieder gleichauf (setzt neu an)
        w.zeitversatz_setzen(&BTreeMap::new());
        let t = w.zeit();
        warten(&mut w, &ctx, t);
        let (a0, a1) = (w.perspektiven[0].gezeigt, w.perspektiven[1].gezeigt);
        assert!((a0 - a1).abs() < 0.1, "{a0} {a1} t={t}");
        // Texturen des Tests verwerfen (egui verlangt, dass die Änderungen abgeholt werden)
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
    }

    #[test]
    fn proxy_oder_original() {
        use crate::proxies::Modus;
        let bib = dp_bibliothek::demo();
        let mut w = Wiedergabe::neu(&bib, 0, false, None, Aufloesung::Original);
        assert!(w.perspektiven.iter().all(|p| !p.proxy && p.quellen.proxy.is_none()));
        // ohne Proxy ändert kein Modus etwas
        w.proxies_waehlen(Modus::Proxy, None);
        assert!(w.perspektiven.iter().all(|p| !p.proxy));
        // erste Perspektive bekommt einen (Testbild-)Proxy
        let n = w.perspektiven[0].quellen.original.len();
        w.perspektiven[0].quellen.proxy =
            Some(vec![Quelle::Testbild { farbe: [1, 2, 3], breite: 64, hoehe: 36, bilder_je_s: 30.0 }; n]);
        w.proxies_waehlen(Modus::Proxy, None);
        assert!(w.perspektiven[0].proxy && w.perspektiven[0].strom.is_ok());
        w.proxies_waehlen(Modus::Original, None);
        assert!(!w.perspektiven[0].proxy);
        // Auto: angehalten immer Original; laufend erst bei großer Last, und nie für die fokussierte
        w.proxies_waehlen(Modus::Auto, None);
        assert!(!w.perspektiven[0].proxy);
        w.umschalten();
        w.proxies_waehlen(Modus::Auto, None);
        assert!(!w.perspektiven[0].proxy);
        w.last_hoch = true;
        w.proxies_waehlen(Modus::Auto, Some(0));
        assert!(!w.perspektiven[0].proxy);
        w.proxies_waehlen(Modus::Auto, None);
        assert!(w.perspektiven[0].proxy);
        w.umschalten();
        w.proxies_waehlen(Modus::Auto, None);
        assert!(!w.perspektiven[0].proxy && !w.last_hoch);
    }

    /// Die Wiedergabe zeigt eine Full-HD-Aufnahme in voller Breite; verkleinert nur, wenn eingestellt.
    #[cfg(feature = "ffmpeg")]
    #[test]
    fn aufloesung_wie_aufgenommen() {
        use dp_export::{Kodierer, Leinwand};
        let ordner = std::env::temp_dir().join(format!("dp-aufloesung-test-{}", std::process::id()));
        std::fs::create_dir_all(&ordner).unwrap();
        let datei = ordner.join("voll.mp4");
        let mut k = Kodierer::neu(&datei, 1920, 1080, 25.0, 30).unwrap();
        let mut l = Leinwand::neu(1920, 1080);
        for i in 0..10u8 {
            l.fuellen([i * 20, 80, 160, 255]);
            k.bild(&l).unwrap();
        }
        k.abschliessen().unwrap();
        let q = Quelle::Datei(datei);
        for (a, breite) in
            [(Aufloesung::Original, 1920), (Aufloesung::Hoechstens1920, 1920), (Aufloesung::Hoechstens1280, 1280)]
        {
            let mut d = oeffnen(&q, false, a.max_breite()).unwrap();
            assert_eq!(d.info().breite, breite);
            let b = d.naechstes().unwrap().unwrap();
            assert_eq!((b.breite, b.hoehe), (breite, breite * 9 / 16));
        }
        let _ = std::fs::remove_dir_all(&ordner);
    }

    #[test]
    fn stufen_nach_anzeigebreite() {
        assert_eq!(stufe_fuer(300.0, 2560), Some(480));
        assert_eq!(stufe_fuer(641.0, 2560), Some(960));
        assert_eq!(stufe_fuer(1900.0, 2560), Some(1920));
        // so groß wie aufgenommen oder größer: wie aufgenommen
        assert_eq!(stufe_fuer(2000.0, 2560), None);
        assert_eq!(stufe_fuer(3000.0, 3840), None);
        assert_eq!(stufe_fuer(600.0, 640), None);
        assert_eq!(kleinere_grenze(Some(960), Some(1280)), Some(960));
        assert_eq!(kleinere_grenze(None, Some(1280)), Some(1280));
        assert_eq!(kleinere_grenze(None, None), None);
    }

    /// Klein gezeigt: nach der Wartezeit kleiner und ohne Deblocking; größer gezeigt, gezoomt oder angehalten:
    /// rasch wieder voll; nicht gezeigt: ruht, und kommt beim Zeigen zurück.
    #[test]
    fn aufloesung_folgt_der_anzeige() {
        use std::time::Duration;
        let bib = dp_bibliothek::demo();
        let mut w = Wiedergabe::neu(&bib, 0, false, None, Aufloesung::Original);
        for p in &mut w.perspektiven {
            p.quellen.bild.0 = 2560;
        }
        let s = |x: f64| Duration::from_secs_f64(x);
        let t0 = Instant::now();
        let melden = |w: &Wiedergabe, px: f32| w.perspektiven.iter().for_each(|p| p.anzeige_melden(px));
        // ausgeschaltet: nichts ändert sich
        melden(&w, 300.0);
        w.stroeme_anpassen_bei(true, t0);
        assert!(w.perspektiven.iter().all(|p| p.breite.is_none() && !p.schnell));
        w.anpassen_setzen(true);
        // kleiner erst nach der Wartezeit
        melden(&w, 300.0);
        w.stroeme_anpassen_bei(true, t0);
        assert!(w.perspektiven[0].breite.is_none());
        melden(&w, 300.0);
        w.stroeme_anpassen_bei(true, t0 + s(RUNTER_NACH_S + 0.1));
        assert!(w.perspektiven.iter().all(|p| p.breite == Some(480) && p.schnell && p.strom.is_ok()));
        // größer gezeigt: schnell wieder hoch
        melden(&w, 1500.0);
        w.stroeme_anpassen_bei(true, t0 + s(3.0));
        melden(&w, 1500.0);
        w.stroeme_anpassen_bei(true, t0 + s(3.0 + HOCH_NACH_S + 0.01));
        assert!(w.perspektiven.iter().all(|p| p.breite == Some(1920) && !p.schnell));
        // angehalten oder gezoomt: wie aufgenommen
        w.perspektiven[1].zoom = 2.0;
        for k in 0..2 {
            melden(&w, 1500.0);
            w.stroeme_anpassen_bei(k == 0, t0 + s(4.0 + f64::from(k) * HOCH_NACH_S * 1.1));
        }
        melden(&w, 1500.0);
        w.stroeme_anpassen_bei(true, t0 + s(4.0 + 3.0 * HOCH_NACH_S));
        assert_eq!(w.perspektiven[1].breite, None);
        assert_eq!(w.perspektiven[0].breite, Some(1920));
        // die eingestellte Grenze gilt auch dann
        w.aufloesung_setzen(Aufloesung::Hoechstens1280);
        assert!(w.perspektiven.iter().all(|p| p.breite == Some(1280)));
        // nur die erste gezeigt: die anderen ruhen nach einer Weile, behalten aber ihr letztes Bild
        let ctx = egui::Context::default();
        warten(&mut w, &ctx, 1.0);
        for k in 0..3 {
            w.perspektiven[0].anzeige_melden(800.0);
            w.stroeme_anpassen_bei(true, t0 + s(5.0 + f64::from(k)));
        }
        assert!(!w.perspektiven[0].versteckt && w.perspektiven[0].strom.is_ok());
        assert!(w.perspektiven[1..].iter().all(|p| p.versteckt && p.strom.is_err() && p.textur.is_some()));
        // wieder gezeigt: läuft sofort weiter
        melden(&w, 800.0);
        w.stroeme_anpassen_bei(true, t0 + s(8.5));
        assert!(w.perspektiven.iter().all(|p| !p.versteckt && p.strom.is_ok()));
        // ausgeschaltet: alles wieder wie eingestellt
        w.anpassen_setzen(false);
        assert!(w.perspektiven.iter().all(|p| p.breite == Some(1280) && !p.schnell && p.strom.is_ok()));
    }
}
