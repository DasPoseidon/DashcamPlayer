//! Streckenkarte: Linie nach Tempo gefärbt, Marker an der aktuellen Position, Klick springt dorthin.
//! Darunter auf Wunsch Kartenkacheln (OpenStreetMap) – erst nach Zustimmung (Lastenheft L-0.4). Verschieben mit
//! der Maus, Zoomen mit dem Mausrad, „Folgen“ hält die aktuelle Position in der Mitte.

use dp_bibliothek::GpsPunkt;
#[cfg(feature = "online-karte")]
use dp_kacheln::Antwort;
#[cfg(feature = "online-karte")]
use dp_kacheln::Lader;
use dp_kacheln::{KACHEL_PX, Kachel, geo, welt};
use dp_l10n::Uebersetzer;
use dp_vektorkarte::zeichnen::Beschriftung;
use egui::{Color32, Pos2, Rect, Sense, Stroke, TextureHandle, pos2, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

fn farbe(kmh: Option<f64>, dunkel: bool) -> Color32 {
    crate::farben::passend(dunkel, farbe_dunkel(kmh))
}

/// Farbverlauf über das Tempo (für dunklen Grund): langsam blau, über grün und gelb bis rot bei hohem Tempo – ohne
/// harte Stufen. Ohne Tempo die Farbe des Stillstands.
const VERLAUF: [(f64, [u8; 3]); 5] = [
    (0.0, [95, 176, 255]),
    (30.0, [95, 176, 255]),
    (55.0, [70, 200, 130]),
    (85.0, [245, 196, 0]),
    (120.0, [255, 107, 92]),
];

pub fn farbe_dunkel(kmh: Option<f64>) -> Color32 {
    let v = kmh.unwrap_or(0.0).max(0.0);
    let i = VERLAUF.partition_point(|(ab, _)| *ab <= v);
    let rgb = match (VERLAUF.get(i.wrapping_sub(1)), VERLAUF.get(i)) {
        (Some((a, ca)), Some((b, cb))) => {
            let f = ((v - a) / (b - a)) as f32;
            let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round() as u8;
            [m(ca[0], cb[0]), m(ca[1], cb[1]), m(ca[2], cb[2])]
        }
        (Some((_, c)), None) | (None, Some((_, c))) => *c,
        (None, None) => VERLAUF[0].1,
    };
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// Ein Stück der Strecke in Teilstücke mit gleitendem Tempo zerlegen, damit der Farbverlauf auch bei weit
/// auseinanderliegenden Punkten weich ist: (Anteil von, Anteil bis, Tempo in der Mitte).
fn teilstuecke(a: Option<f64>, b: Option<f64>) -> Vec<(f32, f32, Option<f64>)> {
    let (a, b) = match (a, b) {
        (Some(a), Some(b)) => (a, b),
        (a, b) => return vec![(0.0, 1.0, a.or(b))],
    };
    let n = ((b - a).abs() / 3.0).ceil().clamp(1.0, 12.0) as usize;
    (0..n)
        .map(|i| {
            let (von, bis) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
            (von, bis, Some(a + (b - a) * f64::from((von + bis) / 2.0)))
        })
        .collect()
}

/// Position zur Zeit `t` (linear zwischen den Nachbarn).
pub fn position(gps: &[GpsPunkt], t: f64) -> Option<(f64, f64)> {
    let i = gps.partition_point(|p| p.t_s <= t);
    match (i.checked_sub(1).map(|j| gps[j]), gps.get(i)) {
        (Some(a), Some(b)) if b.t_s > a.t_s => {
            let f = (t - a.t_s) / (b.t_s - a.t_s);
            Some((a.lat + (b.lat - a.lat) * f, a.lon + (b.lon - a.lon) * f))
        }
        (Some(a), _) => Some((a.lat, a.lon)),
        (None, Some(b)) => Some((b.lat, b.lon)),
        (None, None) => None,
    }
}

/// Fahrtrichtung zur Zeit `t` als Einheitsvektor in Weltkoordinaten (x nach Osten, y nach **unten** wie auf dem
/// Bildschirm): aus der Bewegung zwischen `t − 1 s` und `t + 1 s`; bei Stillstand aus dem Kurs der Kamera.
/// `None`, wenn beides fehlt.
pub fn richtung(gps: &[GpsPunkt], t: f64) -> Option<(f64, f64)> {
    let (a, b) = (position(gps, t - 1.0)?, position(gps, t + 1.0)?);
    if dp_bibliothek::filter::abstand_m(a, b) > 2.0 {
        let (wa, wb) = (welt(a.0, a.1, 0.0), welt(b.0, b.1, 0.0));
        let (dx, dy) = (wb.0 - wa.0, wb.1 - wa.1);
        let l = dx.hypot(dy);
        return (l > 0.0).then(|| (dx / l, dy / l));
    }
    let i = gps.partition_point(|p| p.t_s <= t).min(gps.len() - 1);
    let k = gps[i].kurs.or_else(|| gps[..i].iter().rev().find_map(|p| p.kurs))?.to_radians();
    Some((k.sin(), -k.cos()))
}

/// Farbe des eigenen Positionspfeils.
pub const BLAU: Color32 = Color32::from_rgb(0, 118, 222);

/// Positionspfeil: Spitze in Fahrtrichtung `r` (Bildschirm-Einheitsvektor), farbig mit weißem Rand.
fn pfeil(p: &egui::Painter, mitte: Pos2, r: egui::Vec2, blau: Color32) {
    let n = vec2(-r.y, r.x);
    let l = 15.0;
    let spitze = mitte + r * l;
    let links = mitte - r * (l * 0.7) + n * (l * 0.75);
    let rechts = mitte - r * (l * 0.7) - n * (l * 0.75);
    let kerbe = mitte - r * (l * 0.3);
    // zwei konvexe Hälften (die Kerbe macht den Pfeil konkav)
    p.add(egui::Shape::convex_polygon(vec![spitze, links, kerbe], blau, Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![spitze, kerbe, rechts], blau, Stroke::NONE));
    p.add(egui::Shape::closed_line(vec![spitze, links, kerbe, rechts], Stroke::new(2.0, Color32::WHITE)));
}

/// Mit Online-Karte gebaut?
pub const ONLINE: bool = cfg!(feature = "online-karte");

/// Kennung der Anwendung für den Kachelserver (keine persönlichen Daten).
#[cfg(feature = "online-karte")]
pub const USER_AGENT: &str =
    concat!("DashcamPlayer/", env!("CARGO_PKG_VERSION"), " (+https://github.com/DasPoseidon/DashcamPlayer)");
/// Höchstzahl Texturen bei 256 px; bei größeren Kacheln entsprechend weniger.
const MAX_TEXTUREN: usize = 400;
/// Namensnennung der Offline-Karte (Protomaps-Build aus OpenStreetMap-Daten).
const NAMENSNENNUNG_OFFLINE: &str = "© OpenStreetMap · Protomaps";

/// Woher die Kacheln kommen.
enum Lieferant {
    #[cfg(feature = "online-karte")]
    Online(Lader),
    Offline(dp_vektorkarte::zeichner::Zeichner),
}

/// Welche Quelle gerade aktiv ist.
#[derive(Debug, Clone, PartialEq)]
enum Modus {
    Online,
    /// Pfad und Änderungszeit der Datei (eine neu geladene Karte wird neu geöffnet).
    /// Pfad, Änderungszeit der Datei (eine neu geladene Karte wird neu geöffnet) und dunkler Stil.
    Offline(PathBuf, Option<std::time::SystemTime>, bool),
}

/// Eine fertige Kachel: Bild, zuletzt gebraucht (Bildnummer), Ortsnamen.
struct Textur {
    tex: TextureHandle,
    bild: u64,
    namen: Vec<Beschriftung>,
}

/// Geladene Kacheln und der Lieferant.
struct Kacheln {
    lader: Lieferant,
    modus: Modus,
    namensnennung: String,
    max_zoom: u8,
    max_texturen: usize,
    texturen: HashMap<Kachel, Textur>,
    /// Kacheln, die es in der Offline-Karte nicht gibt.
    fehlt: HashSet<Kachel>,
    fehler: usize,
}

/// Was der Nutzer in der Karte ausgelöst hat.
#[derive(Debug, Default)]
pub struct Aktion {
    /// Zu dieser Zeit springen (Klick auf die Strecke).
    pub sprung: Option<f64>,
    /// Online-Karte einschalten.
    pub zustimmen: bool,
    /// „Was war hier?“ für (Breite, Länge, Radius in m).
    pub was_war_hier: Option<(f64, f64, f64)>,
    /// Benannten Ort anlegen bei (Breite, Länge, Radius in m).
    pub ort_anlegen: Option<(f64, f64, f64)>,
    /// Zu einer anderen Fahrt wechseln (Fahrt, s ab ihrem Beginn) – Klick auf ihre Strecke bei „Alle Fahrten“.
    pub fahrt: Option<(usize, f64)>,
}

/// Unmöglicher Sprung zwischen zwei GPS-Punkten: schneller als 250 km/h über mehr als 200 m (Ausreißer, falsch
/// gelesene Einblendung) oder über 2 km nach mehr als fünf Minuten ohne Punkte – dort keine Linie ziehen.
pub fn sprung(a: &GpsPunkt, b: &GpsPunkt) -> bool {
    let d = dp_bibliothek::filter::abstand_m((a.lat, a.lon), (b.lat, b.lon));
    let dt = (b.t_s - a.t_s).abs();
    // zu schnell (Ausreißer) – oder eine Lücke ohne Punkte (zwischen zwei Clips), in der das Auto weiterfuhr: dort
    // ist der Weg unbekannt, ein gerader Strich verliefe quer über die Karte
    (d > 200.0 && d / dt.max(1.0) > 70.0) || (d > 300.0 && dt > 30.0)
}

/// Zusammenhängende Stücke der Spur ohne Ausreißer: an jedem [`sprung`] wird getrennt, Stücke
/// mit weniger als fünf Punkten fallen als Ausreißer weg, und was danach wieder ohne Sprung anschließt, wird
/// verbunden. So zieht ein einzelner falscher Punkt keinen Strich quer über die Karte.
pub fn stuecke(gps: &[GpsPunkt]) -> Vec<Vec<&GpsPunkt>> {
    const MIN: usize = 5;
    let mut roh: Vec<std::ops::Range<usize>> = Vec::new();
    let mut a = 0;
    for i in 1..=gps.len() {
        if i == gps.len() || sprung(&gps[i - 1], &gps[i]) {
            roh.push(a..i);
            a = i;
        }
    }
    let gross: Vec<_> = roh.iter().filter(|r| r.len() >= MIN).cloned().collect();
    // eine Spur aus lauter kurzen Stücken (wenige Punkte) nicht ganz verwerfen
    let gross = if gross.is_empty() { roh.into_iter().max_by_key(|r| r.len()).into_iter().collect() } else { gross };
    let mut aus: Vec<Vec<&GpsPunkt>> = Vec::new();
    for r in gross {
        match aus.last_mut() {
            Some(l) if l.last().is_some_and(|a| !sprung(a, &gps[r.start])) => l.extend(&gps[r]),
            _ => aus.push(gps[r].iter().collect()),
        }
    }
    aus
}

/// Wegsuche auf der Offline-Karte (für Lücken im Tunnel).
pub type Wege = dp_vektorkarte::wege::Wegsuche<dp_vektorkarte::pmtiles::Datei>;

/// Wegsuche aus der Offline-Karte öffnen.
pub fn wege_oeffnen(pfad: &Path) -> Option<Wege> {
    let d = dp_vektorkarte::pmtiles::Datei::oeffnen(pfad).ok()?;
    Some(dp_vektorkarte::wege::Wegsuche::neu(dp_vektorkarte::pmtiles::Archiv::oeffnen(d).ok()?))
}

/// Die Spur ohne Ausreißer, Lücken ohne GPS (Tunnel) mit dem gefahrenen Weg gefüllt: Gibt es auf der Offline-Karte
/// zwischen dem letzten Punkt davor und dem ersten danach genau einen sinnvollen Weg, der in der Zeit zu schaffen
/// war, gilt er als gefahren. Ohne Offline-Karte nur, wenn das Tempo vorher und nachher zur Luftlinie passt (dann
/// führt die Straße fast gerade hindurch). Nicht gefüllt wird zwischen zwei Clips (`luecken`: Zeiten ohne Video).
/// Eine eingefrorene Position am Ende vor der Lücke (manche Kameras behalten die letzte) fällt beim Füllen weg.
pub fn mit_wegen(gps: &[GpsPunkt], luecken: &[(f64, f64)], wege: Option<&Wege>) -> Vec<GpsPunkt> {
    let abstand = |a: &GpsPunkt, b: &GpsPunkt| dp_bibliothek::filter::abstand_m((a.lat, a.lon), (b.lat, b.lon));
    // ohne Ausreißer
    let mut rein: Vec<GpsPunkt> = stuecke(gps).into_iter().flatten().copied().collect();
    // eingefrorene Läufe (mindestens drei Punkte am selben Ort nach Fahrt, danach ein Sprung): nur der erste bleibt
    let mut i = 1;
    while i < rein.len() {
        let mut j = i;
        while j + 1 < rein.len() && abstand(&rein[j], &rein[j + 1]) < 3.0 {
            j += 1;
        }
        let fuhr = abstand(&rein[i - 1], &rein[i]) / (rein[i].t_s - rein[i - 1].t_s).max(0.1) > 5.0;
        if j >= i + 2 && fuhr && rein.get(j + 1).is_some_and(|n| abstand(&rein[j], n) > 100.0) {
            rein.drain(i + 1..=j);
        }
        i += 1;
    }
    let mut aus: Vec<GpsPunkt> = Vec::with_capacity(rein.len());
    for (k, b) in rein.iter().enumerate() {
        if let Some(a) = aus.last().copied()
            && b.t_s - a.t_s > 5.0
            && abstand(&a, b) > 100.0
            && let Some(weg) = fuellung(&aus, &a, b, &rein[k..], luecken, wege)
        {
            aus.extend(weg);
        }
        aus.push(*b);
    }
    aus
}

/// Punkte für die Lücke zwischen `a` (Ende von `davor`) und `b` (Anfang von `danach`) – ohne `a` und `b`.
fn fuellung(
    davor: &[GpsPunkt],
    a: &GpsPunkt,
    b: &GpsPunkt,
    danach: &[GpsPunkt],
    luecken: &[(f64, f64)],
    wege: Option<&Wege>,
) -> Option<Vec<GpsPunkt>> {
    let dt = b.t_s - a.t_s;
    if dt <= 0.0 || luecken.iter().any(|&(von, bis)| von < b.t_s && bis > a.t_s) {
        return None;
    }
    // Tempo rund um die Lücke (die letzten bzw. ersten zehn Punkte mit Tempo)
    let tempo: Vec<f64> = davor.iter().rev().take(10).chain(danach.iter().take(10)).filter_map(|g| g.kmh).collect();
    let vmax = tempo.iter().copied().fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))));
    let hoechstens = dt * vmax.map_or(42.0, |v| v / 3.6 * 1.4 + 5.0).min(70.0);
    let d = dp_bibliothek::filter::abstand_m((a.lat, a.lon), (b.lat, b.lon));
    if d > hoechstens {
        return None;
    }
    let weg: Vec<(f64, f64)> = match wege {
        Some(w) => w.eindeutiger_weg((a.lat, a.lon), (b.lat, b.lon), hoechstens)?,
        None => {
            // ohne Karte: nur wenn die Luftlinie zum Tempo passt (fast gerade Straße)
            let v = tempo.iter().sum::<f64>() / tempo.len().max(1) as f64 / 3.6;
            if tempo.is_empty() || v < 8.0 || !(0.85..=1.15).contains(&(d / (dt * v))) {
                return None;
            }
            Vec::new()
        }
    };
    // dicht genug (alle 50 m), Zeit und Tempo anteilig nach der Länge
    let mut punkte: Vec<(f64, f64)> = vec![(a.lat, a.lon)];
    punkte.extend(weg);
    punkte.push((b.lat, b.lon));
    let mut dicht: Vec<((f64, f64), f64)> = vec![(punkte[0], 0.0)];
    let mut s = 0.0;
    for w in punkte.windows(2) {
        let l = dp_bibliothek::filter::abstand_m(w[0], w[1]);
        if l < 0.5 {
            continue;
        }
        let n = (l / 50.0).ceil().max(1.0) as usize;
        for i in 1..=n {
            let f = i as f64 / n as f64;
            dicht.push(((w[0].0 + (w[1].0 - w[0].0) * f, w[0].1 + (w[1].1 - w[0].1) * f), s + l * f));
        }
        s += l;
    }
    if s <= 0.0 {
        return None;
    }
    let n = dicht.len();
    Some(
        dicht[1..n - 1]
            .iter()
            .map(|&((lat, lon), si)| {
                let f = si / s;
                let kmh = match (a.kmh, b.kmh) {
                    (Some(x), Some(y)) => Some(x + (y - x) * f),
                    (x, y) => x.or(y),
                };
                GpsPunkt { t_s: a.t_s + dt * f, lat, lon, kmh, kurs: None }
            })
            .collect(),
    )
}

/// Abstand (Bildschirmpunkte) vom Zeiger `z` zur Strecke der gewählten Fahrt: zu den Punkten und zu den Strichen
/// dazwischen – ein langer Strich zwischen zwei weit auseinander liegenden Punkten zählt auf ganzer Länge.
fn eigener_abstand(gps: &[GpsPunkt], bildschirm: &dyn Fn(f64, f64) -> Pos2, z: Pos2) -> f32 {
    let mut bester = f32::INFINITY;
    for st in stuecke(gps) {
        let punkte: Vec<Pos2> = st.iter().map(|g| bildschirm(g.lat, g.lon)).collect();
        for w in punkte.windows(2) {
            bester = bester.min(strecke_abstand(w[0], w[1], z));
        }
        if let [p] = punkte[..] {
            bester = bester.min(p.distance(z));
        }
    }
    bester
}

/// Abstand von `z` zur Strecke `a`–`b`.
fn strecke_abstand(a: Pos2, b: Pos2, z: Pos2) -> f32 {
    let ab = b - a;
    let l = ab.length_sq();
    let t = if l > 0.0 { ((z - a).dot(ab) / l).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t).distance(z)
}

/// Strecke einer Fahrt für „Alle Fahrten“: ausgedünnte Punkte in Weltkoordinaten der Stufe 0 mit Zeit.
#[derive(Debug, Clone)]
pub struct Uebersicht {
    pub fahrt: usize,
    /// Beginn der Fahrt (Kamerazeit) – für den Hinweis beim Überfahren.
    pub start_s: f64,
    /// Stücke ohne Ausreißer ([`stuecke`]), je (x, y in Weltpixeln der Stufe 0, s ab Fahrtbeginn).
    punkte: Vec<Vec<(f64, f64, f64)>>,
    /// Rahmen (x0, y0, x1, y1) in Weltpixeln der Stufe 0.
    rahmen: (f64, f64, f64, f64),
}

impl Uebersicht {
    /// Aus der GPS-Spur; Punkte näher als etwa 10 m am vorigen fallen weg. `None` ohne Strecke.
    pub fn neu(fahrt: usize, start_s: f64, gps: &[GpsPunkt]) -> Option<Self> {
        const ABSTAND: f64 = 6e-5;
        let mut punkte: Vec<Vec<(f64, f64, f64)>> = Vec::new();
        for st in stuecke(gps) {
            let mut stueck: Vec<(f64, f64, f64)> = Vec::new();
            for g in st {
                let (x, y) = welt(g.lat, g.lon, 0.0);
                if stueck.last().is_none_or(|l| (l.0 - x).hypot(l.1 - y) > ABSTAND) {
                    stueck.push((x, y, g.t_s));
                }
            }
            if stueck.len() >= 2 {
                punkte.push(stueck);
            }
        }
        if punkte.is_empty() {
            return None;
        }
        let mut r = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y, _) in punkte.iter().flatten() {
            r = (r.0.min(x), r.1.min(y), r.2.max(x), r.3.max(y));
        }
        Some(Self { fahrt, start_s, punkte, rahmen: r })
    }
}

/// Zustand der Karte (bleibt zwischen den Bildern erhalten).
pub struct Karte {
    /// Ort des Kontextmenüs (Rechtsklick).
    kontext: Option<(f64, f64)>,
    /// Radius für „Was war hier?“ (m).
    pub radius_m: f64,
    /// Zuletzt abgefragter Ort mit Radius – wird als Kreis gezeigt.
    pub abfrage: Option<(f64, f64, f64)>,
    /// Zoomstufe (gebrochen) und Mitte in Weltpixeln dieser Stufe.
    zoom: f64,
    mitte: (f64, f64),
    pub folgen: bool,
    /// Zuletzt gezeigte Fahrtrichtung (Bildschirm) – für den Pfeil im Stillstand.
    richtung: Option<egui::Vec2>,
    /// Weitere Positionen (verglichene Fahrten, L-10) – je Bild neu gesetzt.
    pub weitere: Vec<Weitere>,
    /// Tempoüberschreitungen (s ab Fahrtbeginn, von–bis, L-11) – rot unterlegt, Marke am Beginn; je Bild neu gesetzt.
    pub ueber: Vec<(f64, f64)>,
    /// Zuletzt gezeigter Ausschnitt (Süd, West, Nord, Ost) – für den Filter „im Kartenausschnitt“.
    pub ausschnitt: Option<dp_bibliothek::filter::Rechteck>,
    /// Für welche Spur die Ansicht zuletzt eingepasst wurde.
    eingepasst: Option<(usize, u64)>,
    /// „Alle Fahrten“: die Strecken der Fahrtenliste dünn unter der gewählten zeigen.
    pub alle: bool,
    /// In einem eigenen, großen Fenster zeigen statt in der Seitenleiste.
    pub gross: bool,
    uebersicht: Vec<Uebersicht>,
    /// Kennung der Fahrtenliste, aus der [`Self::uebersicht`] stammt.
    uebersicht_fuer: Option<u64>,
    /// Ansicht bei „Alle Fahrten“ schon auf alle Strecken eingepasst?
    alle_eingepasst: bool,
    kacheln: Option<Kacheln>,
    /// Online-Kacheln unter der Offline-Karte – nur außerhalb ihres Gebiets (wenn die Online-Karte erlaubt ist).
    rueckfall: Option<Kacheln>,
    bild: u64,
    /// Zeiten ohne Video der gewählten Fahrt (s ab Beginn) – dort wird die Spur nicht gefüllt; je Bild neu gesetzt.
    pub luecken: Vec<(f64, f64)>,
    /// Wegsuche der Offline-Karte (Pfad und Änderungszeit, aus denen sie stammt).
    wege: Option<(PathBuf, Option<std::time::SystemTime>, std::sync::Arc<Wege>)>,
    /// Gefüllte Spur ([`mit_wegen`]) zur Kennung aus Spur, Lücken und Karte – und die, die gerade berechnet wird.
    spur: Option<(u64, std::sync::Arc<Vec<GpsPunkt>>)>,
    spur_rechnet: Option<(u64, std::sync::mpsc::Receiver<Vec<GpsPunkt>>)>,
}

/// Position einer anderen Fahrt auf der Karte (Vergleich).
#[derive(Debug, Clone)]
pub struct Weitere {
    pub lat: f64,
    pub lon: f64,
    /// Fahrtrichtung als Bildschirmvektor wie [`richtung`].
    pub richtung: Option<(f64, f64)>,
    pub farbe: Color32,
}

/// Fingerabdruck einer Spur (Länge, erster und letzter Punkt).
fn spur_kennung(gps: &[GpsPunkt]) -> (usize, u64) {
    let a = gps.first().map_or(0.0, |p| p.lat + p.lon * 3.0 + p.t_s);
    let b = gps.last().map_or(0.0, |p| p.lat * 7.0 + p.lon + p.t_s);
    (gps.len(), (a + b).to_bits())
}

impl Karte {
    pub fn neu() -> Self {
        Self {
            kontext: None,
            radius_m: 50.0,
            abfrage: None,
            zoom: 12.0,
            mitte: (0.0, 0.0),
            folgen: true,
            richtung: None,
            weitere: Vec::new(),
            ueber: Vec::new(),
            ausschnitt: None,
            eingepasst: None,
            alle: false,
            gross: false,
            uebersicht: Vec::new(),
            uebersicht_fuer: None,
            alle_eingepasst: false,
            kacheln: None,
            rueckfall: None,
            bild: 0,
            luecken: Vec::new(),
            wege: None,
            spur: None,
            spur_rechnet: None,
        }
    }

    /// Offline-Karte für die Wegsuche in GPS-Lücken (unabhängig davon, welche Karte gezeigt wird).
    pub fn wege_setzen(&mut self, offline: Option<&Path>) {
        let datei = offline.filter(|p| p.is_file()).map(|p| (p, std::fs::metadata(p).and_then(|m| m.modified()).ok()));
        if datei.map(|(p, z)| (p.to_path_buf(), z)) != self.wege.as_ref().map(|w| (w.0.clone(), w.1)) {
            self.wege = datei.and_then(|(p, z)| Some((p.to_path_buf(), z, std::sync::Arc::new(wege_oeffnen(p)?))));
        }
    }

    /// Die Spur der gewählten Fahrt mit gefüllten Lücken; die Wegsuche läuft im Hintergrund, bis dahin die Spur so,
    /// wie sie ist.
    fn gefuellt(&mut self, gps: &[GpsPunkt], ctx: &egui::Context) -> std::sync::Arc<Vec<GpsPunkt>> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        spur_kennung(gps).hash(&mut h);
        for (a, b) in &self.luecken {
            (a.to_bits(), b.to_bits()).hash(&mut h);
        }
        self.wege.as_ref().map(|w| (&w.0, w.1)).hash(&mut h);
        let kennung = h.finish();
        if let Some((k, s)) = &self.spur
            && *k == kennung
        {
            return s.clone();
        }
        if let Some((k, rx)) = &self.spur_rechnet
            && *k == kennung
        {
            if let Ok(s) = rx.try_recv() {
                let s = std::sync::Arc::new(s);
                self.spur = Some((kennung, s.clone()));
                self.spur_rechnet = None;
                return s;
            }
            return std::sync::Arc::new(gps.to_vec());
        }
        match self.wege.as_ref().map(|w| w.2.clone()) {
            None => {
                let s = std::sync::Arc::new(mit_wegen(gps, &self.luecken, None));
                self.spur = Some((kennung, s.clone()));
                s
            }
            Some(w) => {
                let (tx, rx) = std::sync::mpsc::channel();
                let (g, l, ctx) = (gps.to_vec(), self.luecken.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(mit_wegen(&g, &l, Some(&w)));
                    ctx.request_repaint();
                });
                self.spur_rechnet = Some((kennung, rx));
                std::sync::Arc::new(gps.to_vec())
            }
        }
    }

    /// Kachelquelle wählen: die Offline-Karte, wenn eine Datei angegeben ist und sich öffnen lässt, sonst online
    /// (nur nach Zustimmung), sonst keine.
    /// Wechselt das Erscheinungsbild, wird die Offline-Karte im passenden Stil neu gezeichnet.
    pub fn quelle(&mut self, online: bool, offline: Option<&Path>, ctx: &egui::Context) {
        let dunkel = ctx.theme() == egui::Theme::Dark;
        let offline = offline
            .filter(|p| p.is_file())
            .map(|p| Modus::Offline(p.to_path_buf(), std::fs::metadata(p).and_then(|m| m.modified()).ok(), dunkel));
        // außerhalb des Gebiets der Offline-Karte die Online-Karte (falls erlaubt)
        let rueckfall = offline.is_some() && online && ONLINE;
        if rueckfall != self.rueckfall.is_some() {
            self.rueckfall = if rueckfall { Self::online_kacheln(ctx) } else { None };
        }
        let gewuenscht = offline.or((online && ONLINE).then_some(Modus::Online));
        if self.kacheln.as_ref().map(|k| &k.modus) == gewuenscht.as_ref() {
            return;
        }
        let ppp = ctx.pixels_per_point().clamp(1.0, 2.0);
        let max_texturen = (MAX_TEXTUREN as f32 / (ppp * ppp)) as usize;
        let wecker = {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        self.kacheln = match gewuenscht {
            None => None,
            Some(Modus::Online) => Self::online_kacheln(ctx),
            Some(Modus::Offline(pfad, zeit, dunkel)) => {
                let stil =
                    if dunkel { dp_vektorkarte::zeichnen::Stil::DUNKEL } else { dp_vektorkarte::zeichnen::Stil::HELL };
                let groesse = (KACHEL_PX as f32 * ppp).round() as u32;
                match dp_vektorkarte::zeichner::Zeichner::neu(&pfad, groesse, stil, wecker) {
                    Ok(z) => Some(Kacheln {
                        namensnennung: NAMENSNENNUNG_OFFLINE.into(),
                        // darüber zeichnet der Zeichner Ausschnitte der Vektordaten (scharf, mit Namen)
                        max_zoom: (z.max_zoom + 4).min(dp_kacheln::MAX_ZOOM),
                        lader: Lieferant::Offline(z),
                        modus: Modus::Offline(pfad, zeit, dunkel),
                        max_texturen,
                        texturen: HashMap::new(),
                        fehlt: HashSet::new(),
                        fehler: 0,
                    }),
                    Err(_) => None,
                }
            }
        };
    }

    /// Kacheln der Online-Karte (OpenStreetMap); ohne eingebaute Online-Karte keine.
    #[cfg_attr(not(feature = "online-karte"), allow(unused_variables))]
    fn online_kacheln(ctx: &egui::Context) -> Option<Kacheln> {
        #[cfg(feature = "online-karte")]
        {
            let wecker = {
                let ctx = ctx.clone();
                move || ctx.request_repaint()
            };
            let speicher = crate::pfade::cache().map(|d| d.join("kacheln"));
            let quelle = dp_kacheln::Quelle::openstreetmap();
            Some(Kacheln {
                namensnennung: quelle.namensnennung.clone(),
                lader: Lieferant::Online(Lader::neu(quelle, speicher, USER_AGENT, wecker)),
                modus: Modus::Online,
                max_zoom: dp_kacheln::MAX_ZOOM,
                max_texturen: MAX_TEXTUREN,
                texturen: HashMap::new(),
                fehlt: HashSet::new(),
                fehler: 0,
            })
        }
        #[cfg(not(feature = "online-karte"))]
        None
    }

    /// Braucht die Übersicht neue Strecken (andere Fahrtenliste mit Kennung `kennung`)?
    pub fn uebersicht_veraltet(&self, kennung: u64) -> bool {
        self.uebersicht_fuer != Some(kennung)
    }

    /// Strecken für „Alle Fahrten“ setzen.
    pub fn uebersicht_setzen(&mut self, kennung: u64, strecken: Vec<Uebersicht>) {
        self.uebersicht = strecken;
        self.uebersicht_fuer = Some(kennung);
    }

    fn einpassen(&mut self, gps: &[GpsPunkt], groesse: egui::Vec2) {
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for g in stuecke(gps).into_iter().flatten() {
            let (x, y) = welt(g.lat, g.lon, 0.0);
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
        }
        self.rahmen_einpassen((x0, y0, x1, y1), groesse);
    }

    /// Ansicht auf einen Rahmen (x0, y0, x1, y1 in Weltpixeln der Stufe 0) einpassen.
    fn rahmen_einpassen(&mut self, (x0, y0, x1, y1): (f64, f64, f64, f64), groesse: egui::Vec2) {
        let (bx, by) = ((x1 - x0).max(1e-9), (y1 - y0).max(1e-9));
        let rand = 0.8;
        let z = (f64::from(groesse.x) * rand / bx).min(f64::from(groesse.y) * rand / by).log2();
        self.zoom = z.clamp(2.0, 17.0);
        let f = 2f64.powf(self.zoom);
        self.mitte = ((x0 + x1) / 2.0 * f, (y0 + y1) / 2.0 * f);
    }

    /// Zoom ändern, sodass der Punkt unter `um` (Bildschirm) stehen bleibt.
    fn zoomen(&mut self, um: (f64, f64), delta: f64) {
        let neu = (self.zoom + delta).clamp(1.0, f64::from(dp_kacheln::MAX_ZOOM));
        let f = 2f64.powf(neu - self.zoom);
        let (wx, wy) = (self.mitte.0 + um.0, self.mitte.1 + um.1);
        self.mitte = (wx * f - um.0, wy * f - um.1);
        self.zoom = neu;
    }

    /// Zeichnet die Karte; liefert die Zeit des angeklickten Punkts. `zustimmen` wird gesetzt, wenn der Nutzer die
    /// Online-Karte einschalten möchte.
    pub fn zeichnen(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer, gps: &[GpsPunkt], t: f64) -> Aktion {
        let mut aktion = Aktion::default();
        self.bild += 1;
        // im eigenen Fenster den ganzen Platz, in der Seitenleiste ein festes Seitenverhältnis
        let groesse = if self.gross {
            ui.available_size().max(vec2(300.0, 200.0))
        } else {
            vec2(ui.available_width(), (ui.available_width() * 0.75).clamp(180.0, 320.0))
        };
        let (rect, antwort) = ui.allocate_exact_size(groesse, Sense::click_and_drag());
        let p = ui.painter_at(rect);
        let dunkel = ui.visuals().dark_mode;
        p.rect_filled(
            rect,
            8.0,
            crate::farben::je(dunkel, Color32::from_rgb(22, 27, 34), Color32::from_rgb(232, 236, 240)),
        );
        let uebersicht = self.alle && !self.uebersicht.is_empty();
        if gps.len() < 2 && !uebersicht {
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                tr.t("Keine GPS-Daten"),
                egui::FontId::proportional(14.0),
                Color32::GRAY,
            );
            return aktion;
        }
        let kennung = spur_kennung(gps);
        let spur = self.gefuellt(gps, ui.ctx());
        let gps: &[GpsPunkt] = &spur;
        if uebersicht {
            if !self.alle_eingepasst {
                let r = self.uebersicht.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, u| {
                    (a.0.min(u.rahmen.0), a.1.min(u.rahmen.1), a.2.max(u.rahmen.2), a.3.max(u.rahmen.3))
                });
                self.rahmen_einpassen(r, rect.size());
                self.alle_eingepasst = true;
                self.eingepasst = Some(kennung);
                self.folgen = false;
            }
        } else if self.eingepasst != Some(kennung) {
            self.einpassen(gps, rect.size());
            self.eingepasst = Some(kennung);
            self.folgen = false;
        }
        if !self.alle {
            self.alle_eingepasst = false;
        }
        // Bedienung
        if antwort.dragged() {
            let d = antwort.drag_delta();
            self.mitte.0 -= f64::from(d.x);
            self.mitte.1 -= f64::from(d.y);
            self.folgen = false;
        }
        // Mausrad, Zwei-Finger-Geste (Touchscreen, Touchpad) und Strg+Rad zoomen um den Zeiger bzw. die Mitte der Finger
        if let Some((m, stufen)) = crate::zoom_eingabe(ui, rect, &antwort) {
            let um = (f64::from(m.x - rect.center().x), f64::from(m.y - rect.center().y));
            self.zoomen(um, stufen);
        }
        if self.folgen
            && let Some((la, lo)) = position(gps, t)
        {
            self.mitte = welt(la, lo, self.zoom);
        }
        let mitte = rect.center();
        let (zoom, m) = (self.zoom, self.mitte);
        let (nord, west) = unter(rect, zoom, m, rect.left_top());
        let (sued, ost) = unter(rect, zoom, m, rect.right_bottom());
        self.ausschnitt = Some((sued, west, nord, ost));
        let bildschirm = |lat: f64, lon: f64| {
            let (x, y) = welt(lat, lon, zoom);
            pos2(mitte.x + (x - m.0) as f32, mitte.y + (y - m.1) as f32)
        };

        // Kacheln
        let mut rueckfall_gezeigt = false;
        if let Some(k) = &mut self.kacheln {
            k.einsammeln(ui.ctx(), self.bild);
            // außerhalb des Gebiets der Offline-Karte zuerst die Online-Kacheln (nur dort)
            if let Some(r) = &mut self.rueckfall {
                r.einsammeln(ui.ctx(), self.bild);
                let z_off = k.stufe(zoom);
                let fehlt = &k.fehlt;
                let nur = |o: Kachel| fehlt.contains(&o.vorfahr(z_off));
                rueckfall_gezeigt = r.zeichnen(&p, rect, zoom, m, self.bild, Some(&nur), false);
            }
            let ersatz = self.rueckfall.is_none();
            k.zeichnen(&p, rect, zoom, m, self.bild, None, ersatz);
        }

        // Alle Fahrten: dünn unter der gewählten; die Strecke unter dem Zeiger hervorgehoben – aber nur, wenn sie näher
        // am Zeiger liegt als die gewählte Fahrt: hervorgehoben ist genau, was ein Klick öffnet
        let mut unter_zeiger: Option<(usize, f64, f64)> = None;
        if uebersicht {
            let f = 2f64.powf(zoom);
            let auf = |x: f64, y: f64| pos2(mitte.x + (x * f - m.0) as f32, mitte.y + (y * f - m.1) as f32);
            let zeiger = antwort.hover_pos();
            let eigen = zeiger.map_or(f32::INFINITY, |z| eigener_abstand(gps, &bildschirm, z));
            let mut bester = 12.0f32.min(eigen);
            let sichtbar: Vec<&Uebersicht> = self
                .uebersicht
                .iter()
                .filter(|u| {
                    let (a, b) = (auf(u.rahmen.0, u.rahmen.1), auf(u.rahmen.2, u.rahmen.3));
                    Rect::from_two_pos(a, b).expand(4.0).intersects(rect)
                })
                .collect();
            for u in &sichtbar {
                if let Some(z) = zeiger {
                    // Abstand zu den Strichen (die Punkte sind ausgedünnt); die Zeit dazwischen anteilig
                    for st in &u.punkte {
                        let einzeln = st.len() == 1;
                        for w in st.windows(2).chain(einzeln.then_some(&st[..])) {
                            let (a, b) = (w[0], w[w.len() - 1]);
                            let (pa, pb) = (auf(a.0, a.1), auf(b.0, b.1));
                            let ab = pb - pa;
                            let l = ab.length_sq();
                            let anteil = if l > 0.0 { ((z - pa).dot(ab) / l).clamp(0.0, 1.0) } else { 0.0 };
                            let d = (pa + ab * anteil).distance(z);
                            if d < bester {
                                bester = d;
                                unter_zeiger = Some((u.fahrt, a.2 + (b.2 - a.2) * f64::from(anteil), u.start_s));
                            }
                        }
                    }
                }
            }
            // Kräftiges Magenta mit hellem Saum: auf hellen Kacheln wie auf dunklem Grund gut zu sehen und anders als
            // der Tempo-Verlauf der gewählten Fahrt (blau–grün–gelb–rot)
            let saum = Color32::from_white_alpha(170);
            let linie = Color32::from_rgb(216, 27, 96);
            let hervor = Color32::from_rgb(255, 138, 0);
            let linien: Vec<(bool, Vec<Pos2>)> = sichtbar
                .iter()
                .flat_map(|u| {
                    let markiert = unter_zeiger.is_some_and(|(j, ..)| j == u.fahrt);
                    u.punkte.iter().map(move |st| (markiert, st.iter().map(|&(x, y, _)| auf(x, y)).collect()))
                })
                .collect();
            for (markiert, punkte) in &linien {
                p.add(egui::Shape::line(punkte.clone(), Stroke::new(if *markiert { 6.5 } else { 4.5 }, saum)));
            }
            // die hervorgehobene zuletzt, damit sie oben liegt
            for (markiert, punkte) in linien.iter().filter(|l| !l.0).chain(linien.iter().filter(|l| l.0)) {
                p.add(egui::Shape::line(
                    punkte.clone(),
                    Stroke::new(if *markiert { 3.5 } else { 2.5 }, if *markiert { hervor } else { linie }),
                ));
            }
        }

        // Strecke und Position; Überschreitungen darunter breit rot
        let rot = crate::farben::passend(dunkel, Color32::from_rgb(229, 57, 53));
        let drin = |t: f64| self.ueber.iter().any(|&(a, b)| (a..=b).contains(&t));
        // nur die Stücke ohne Ausreißer – ein falscher Punkt zöge sonst einen Strich quer über die Karte
        let teile = stuecke(gps);
        let paare = || teile.iter().flat_map(|st| st.windows(2));
        for w in paare().filter(|w| drin(w[0].t_s) && drin(w[1].t_s)) {
            p.line_segment([bildschirm(w[0].lat, w[0].lon), bildschirm(w[1].lat, w[1].lon)], Stroke::new(9.0, rot));
        }
        // Farbverlauf nach Tempo; runde Punkte an den Ecken schließen die Lücken zwischen den Stücken
        for w in paare() {
            let (a, b) = (bildschirm(w[0].lat, w[0].lon), bildschirm(w[1].lat, w[1].lon));
            for (von, bis, kmh) in teilstuecke(w[0].kmh, w[1].kmh) {
                p.line_segment([a.lerp(b, von), a.lerp(b, bis)], Stroke::new(4.0, farbe(kmh, dunkel)));
            }
            p.circle_filled(b, 2.0, farbe(w[1].kmh, dunkel));
        }
        if let Some((la, lo, r)) = self.abfrage {
            let m_je_px = 156_543.033_92 * la.to_radians().cos() / 2f64.powf(zoom);
            let ort = bildschirm(la, lo);
            p.circle(
                ort,
                (r / m_je_px) as f32,
                Color32::from_rgba_unmultiplied(255, 213, 79, 40),
                Stroke::new(2.0, crate::farben::passend(dunkel, Color32::from_rgb(255, 213, 79))),
            );
            p.circle_filled(ort, 3.0, crate::farben::passend(dunkel, Color32::from_rgb(255, 213, 79)));
        }
        for &(a, _) in &self.ueber {
            if let Some((la, lo)) = position(gps, a) {
                p.circle(bildschirm(la, lo), 5.0, rot, Stroke::new(2.0, Color32::WHITE));
            }
        }
        for w in &self.weitere {
            let ort = bildschirm(w.lat, w.lon);
            match w.richtung {
                Some((dx, dy)) => pfeil(&p, ort, vec2(dx as f32, dy as f32), w.farbe),
                None => {
                    p.circle(ort, 7.0, w.farbe, Stroke::new(2.5, Color32::WHITE));
                }
            }
        }
        if let Some((la, lo)) = position(gps, t) {
            // Pfeil in Fahrtrichtung; ohne bekannte Richtung (Stillstand, kein Kurs) die zuletzt gezeigte
            if let Some((dx, dy)) = richtung(gps, t) {
                self.richtung = Some(vec2(dx as f32, dy as f32));
            }
            match self.richtung {
                Some(r) => pfeil(&p, bildschirm(la, lo), r, BLAU),
                None => {
                    p.circle(bildschirm(la, lo), 7.0, BLAU, Stroke::new(2.5, Color32::WHITE));
                }
            }
        }

        // Knöpfe und Hinweise über der Karte
        // Eigene Kind-Ebene: `put` verschiebt sonst den Layout-Cursor der Seitenleiste.
        let mut ebene = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let ui = &mut ebene;
        let knopf = |ui: &mut egui::Ui, r: Rect, text: &str, hinweis: &str, an: bool| {
            let grund = crate::farben::je(
                ui.visuals().dark_mode,
                Color32::from_black_alpha(170),
                Color32::from_white_alpha(215),
            );
            // eingeschaltet: ganz in der Auswahlfarbe, damit es auf der Karte auffällt
            let (grund, text) = if an {
                let v = &ui.visuals().selection;
                (v.bg_fill, egui::RichText::new(text).color(v.stroke.color).strong())
            } else {
                (grund, egui::RichText::new(text))
            };
            ui.put(r, egui::Button::new(text).fill(grund)).on_hover_text(hinweis).clicked()
        };
        let oben_rechts = pos2(rect.right() - 6.0, rect.top() + 6.0);
        if knopf(
            ui,
            Rect::from_min_size(oben_rechts - vec2(26.0, 0.0), vec2(26.0, 24.0)),
            "+",
            tr.t("Hineinzoomen"),
            false,
        ) {
            self.zoomen((0.0, 0.0), 1.0);
        }
        if knopf(
            ui,
            Rect::from_min_size(oben_rechts - vec2(26.0, -28.0), vec2(26.0, 24.0)),
            "−",
            tr.t("Herauszoomen"),
            false,
        ) {
            self.zoomen((0.0, 0.0), -1.0);
        }
        // Vergrößern: eigenes, frei aufziehbares Fenster (Symbol: vier Ecken nach außen bzw. innen)
        let gross_r = Rect::from_min_size(oben_rechts - vec2(26.0, -56.0), vec2(26.0, 24.0));
        let hinweis =
            if self.gross { tr.t("Zurück in die Seitenleiste") } else { tr.t("Karte in einem großen Fenster") };
        if knopf(ui, gross_r, "", hinweis, self.gross) {
            self.gross = !self.gross;
        }
        let strich =
            Stroke::new(1.5, if self.gross { ui.visuals().selection.stroke.color } else { ui.visuals().text_color() });
        let mi = gross_r.center();
        for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            // Ecken nach außen (vergrößern) bzw. nach innen (verkleinern)
            let (c, rx, ry) = if self.gross {
                (mi + vec2(sx, sy) * 2.0, vec2(sx * 4.0, 0.0), vec2(0.0, sy * 4.0))
            } else {
                (mi + vec2(sx, sy) * 6.0, vec2(-sx * 4.0, 0.0), vec2(0.0, -sy * 4.0))
            };
            ui.painter().line_segment([c, c + rx], strich);
            ui.painter().line_segment([c, c + ry], strich);
        }
        let folgen_r = Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + 6.0), vec2(70.0, 24.0));
        if knopf(ui, folgen_r, tr.t("Folgen"), tr.t("Aktuelle Position in der Mitte halten"), self.folgen) {
            self.folgen = !self.folgen;
        }
        let alle_r = Rect::from_min_size(folgen_r.right_top() + vec2(6.0, 0.0), vec2(96.0, 24.0));
        if knopf(
            ui,
            alle_r,
            tr.t("Alle Fahrten"),
            tr.t("Strecken aller Fahrten der Liste zeigen (mit ihren Filtern); Klick auf eine Strecke öffnet die Fahrt an dieser Stelle"),
            self.alle,
        ) {
            self.alle = !self.alle;
            if !self.alle {
                self.eingepasst = None;
            }
        }
        match &self.kacheln {
            Some(k) => {
                // mit Rückfall außerhalb des Gebiets: beide Quellen nennen
                let nennung = match &self.rueckfall {
                    Some(r) if rueckfall_gezeigt && !k.namensnennung.contains(&r.namensnennung) => {
                        format!("{} · {}", k.namensnennung, r.namensnennung)
                    }
                    _ => k.namensnennung.clone(),
                };
                let text = p.layout_no_wrap(nennung, egui::FontId::proportional(10.0), Color32::from_gray(30));
                let r =
                    egui::Align2::RIGHT_BOTTOM.anchor_size(pos2(rect.right() - 4.0, rect.bottom() - 3.0), text.size());
                p.rect_filled(r.expand(2.0), 2.0, Color32::from_white_alpha(190));
                p.galley(r.min, text, Color32::from_gray(30));
                if k.fehler > 0 && k.texturen.is_empty() {
                    p.text(
                        rect.center_bottom() - vec2(0.0, 18.0),
                        egui::Align2::CENTER_BOTTOM,
                        tr.t("Kartenkacheln nicht erreichbar"),
                        egui::FontId::proportional(12.0),
                        Color32::GRAY,
                    );
                }
            }
            None if ONLINE => {
                let r =
                    Rect::from_min_size(pos2(rect.left() + 6.0, rect.bottom() - 30.0), vec2(rect.width() - 12.0, 24.0));
                if knopf(
                    ui,
                    r,
                    tr.t("Online-Karte einschalten (OpenStreetMap)"),
                    tr.t("Lädt Kartenkacheln aus dem Internet; die Strecke selbst bleibt auf diesem Rechner."),
                    false,
                ) {
                    aktion.zustimmen = true;
                }
            }
            None => {}
        }

        if let Some((_, t, start)) = unter_zeiger {
            antwort.clone().on_hover_text(format!(
                "{} · {}",
                crate::texte::uhrzeit(start),
                crate::texte::uhrzeit(start + t)
            ));
        }
        if antwort.clicked()
            && let Some(z) = antwort.interact_pointer_pos()
        {
            // die hervorgehobene andere Fahrt liegt näher als die gewählte: sie öffnen, sonst auf der gewählten springen
            if let Some((j, t, _)) = unter_zeiger {
                aktion.fahrt = Some((j, t));
            } else {
                aktion.sprung = gps
                    .iter()
                    .min_by(|a, b| {
                        bildschirm(a.lat, a.lon).distance(z).total_cmp(&bildschirm(b.lat, b.lon).distance(z))
                    })
                    .filter(|g| bildschirm(g.lat, g.lon).distance(z) < 30.0)
                    .map(|g| g.t_s);
            }
        }
        // Rechtsklick: „Was war hier?“
        if antwort.secondary_clicked()
            && let Some(z) = antwort.interact_pointer_pos()
        {
            self.kontext = Some(unter(rect, zoom, m, z));
        }
        antwort.context_menu(|ui| {
            ui.horizontal(|ui| {
                ui.label(tr.t("Radius"));
                for r in [25.0, 50.0, 100.0, 250.0] {
                    ui.selectable_value(&mut self.radius_m, r, format!("{r} m"));
                }
            });
            if ui.button(tr.t("Was war hier?")).clicked()
                && let Some((la, lo)) = self.kontext
            {
                aktion.was_war_hier = Some((la, lo, self.radius_m));
                self.abfrage = Some((la, lo, self.radius_m));
                ui.close();
            }
            if ui.button(tr.t("Als Ort speichern …")).clicked()
                && let Some((la, lo)) = self.kontext
            {
                aktion.ort_anlegen = Some((la, lo, self.radius_m.max(100.0)));
                ui.close();
            }
        });
        aktion
    }
}

impl Lieferant {
    fn anfragen(&self, k: Kachel) {
        match self {
            #[cfg(feature = "online-karte")]
            Self::Online(l) => l.anfragen(k),
            Self::Offline(z) => z.anfragen((k.z, k.x, k.y)),
        }
    }

    fn ausduennen(&self, behalten: &HashSet<Kachel>) {
        match self {
            #[cfg(feature = "online-karte")]
            Self::Online(l) => l.ausduennen(behalten),
            Self::Offline(z) => z.ausduennen(&behalten.iter().map(|k| (k.z, k.x, k.y)).collect()),
        }
    }
}

/// Bild einer Kachel (RGBA, nicht vormultipliziert oder vormultipliziert), ihre Ortsnamen.
enum Fertig {
    Bild(Kachel, egui::ColorImage, Vec<Beschriftung>),
    Fehlt(Kachel),
    Fehler,
}

impl Kacheln {
    fn abholen(&self) -> Vec<Fertig> {
        match &self.lader {
            #[cfg(feature = "online-karte")]
            Lieferant::Online(l) => l
                .abholen()
                .into_iter()
                .map(|a| match a {
                    Antwort::Fertig(b) => Fertig::Bild(
                        b.kachel,
                        egui::ColorImage::from_rgba_unmultiplied([b.breite as usize, b.hoehe as usize], &b.rgba),
                        Vec::new(),
                    ),
                    Antwort::Fehler(..) => Fertig::Fehler,
                })
                .collect(),
            Lieferant::Offline(z) => z
                .abholen()
                .into_iter()
                .map(|a| {
                    use dp_vektorkarte::zeichner::Antwort as A;
                    match a {
                        A::Fertig((z, x, y), g) => {
                            let n = g.groesse as usize;
                            Fertig::Bild(
                                Kachel { z, x, y },
                                egui::ColorImage::from_rgba_premultiplied([n, n], &g.rgba),
                                g.beschriftungen,
                            )
                        }
                        A::Fehlt((z, x, y)) => Fertig::Fehlt(Kachel { z, x, y }),
                        A::Fehler(..) => Fertig::Fehler,
                    }
                })
                .collect(),
        }
    }

    fn einsammeln(&mut self, ctx: &egui::Context, bild: u64) {
        for a in self.abholen() {
            match a {
                Fertig::Bild(k, img, namen) => {
                    let tex =
                        ctx.load_texture(format!("kachel-{}-{}-{}", k.z, k.x, k.y), img, egui::TextureOptions::LINEAR);
                    self.texturen.insert(k, Textur { tex, bild, namen });
                }
                Fertig::Fehlt(k) => {
                    self.fehlt.insert(k);
                }
                Fertig::Fehler => self.fehler += 1,
            }
        }
        if self.texturen.len() > self.max_texturen {
            let mut alle: Vec<(Kachel, u64)> = self.texturen.iter().map(|(k, t)| (*k, t.bild)).collect();
            alle.sort_by_key(|(_, b)| *b);
            for (k, _) in alle.iter().take(self.texturen.len() - self.max_texturen) {
                self.texturen.remove(k);
            }
        }
    }

    /// Kachelstufe für die (gebrochene) Zoomstufe.
    fn stufe(&self, zoom: f64) -> u8 {
        zoom.floor().clamp(0.0, f64::from(self.max_zoom)) as u8
    }

    /// Sichtbare Kacheln zeichnen (fehlende anfragen). `nur`: nur diese Kacheln (Rückfall unter der Offline-Karte).
    /// `ersatz_fuer_fehlende`: wo die Quelle keine Kachel hat, die gröbere strecken (sonst bleibt die Stelle frei für
    /// den Rückfall darunter). Gibt zurück, ob etwas gezeichnet wurde.
    #[allow(clippy::too_many_arguments)]
    fn zeichnen(
        &mut self,
        p: &egui::Painter,
        rect: Rect,
        zoom: f64,
        mitte: (f64, f64),
        bild: u64,
        nur: Option<&dyn Fn(Kachel) -> bool>,
        ersatz_fuer_fehlende: bool,
    ) -> bool {
        let z = self.stufe(zoom);
        let mut gezeichnet = false;
        let skala = 2f64.powf(zoom - f64::from(z));
        let kante = KACHEL_PX * skala;
        let n = 1i64 << z;
        // Weltpixel (Stufe z) der linken oberen Ecke
        let lo =
            ((mitte.0 - f64::from(rect.width()) / 2.0) / skala, (mitte.1 - f64::from(rect.height()) / 2.0) / skala);
        let ru =
            ((mitte.0 + f64::from(rect.width()) / 2.0) / skala, (mitte.1 + f64::from(rect.height()) / 2.0) / skala);
        let mut sichtbar = HashSet::new();
        let mut namen: Vec<(Pos2, Beschriftung)> = Vec::new();
        for ty in (lo.1 / KACHEL_PX).floor() as i64..=(ru.1 / KACHEL_PX).floor() as i64 {
            if !(0..n).contains(&ty) {
                continue;
            }
            for tx in (lo.0 / KACHEL_PX).floor() as i64..=(ru.0 / KACHEL_PX).floor() as i64 {
                let k = Kachel { z, x: tx.rem_euclid(n) as u32, y: ty as u32 };
                if nur.is_some_and(|f| !f(k)) {
                    continue;
                }
                let min = pos2(
                    rect.center().x + (tx as f64 * kante - mitte.0) as f32,
                    rect.center().y + (ty as f64 * kante - mitte.1) as f32,
                );
                let ziel = Rect::from_min_size(min, vec2(kante as f32, kante as f32));
                if let Some(t) = self.texturen.get_mut(&k) {
                    sichtbar.insert(k);
                    t.bild = bild;
                    p.image(t.tex.id(), ziel, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                    gezeichnet = true;
                    namen.extend(t.namen.iter().map(|b| (ziel.min + vec2(b.x, b.y) * ziel.width(), b.clone())));
                    continue;
                }
                if !self.fehlt.contains(&k) {
                    sichtbar.insert(k);
                    self.lader.anfragen(k);
                } else if !ersatz_fuer_fehlende {
                    continue;
                }
                // Solange (oder außerhalb des Offline-Gebiets) die nächste gröbere Kachel strecken
                let (mut e, mut stufe) = (k.eltern(), 1);
                while let Some(v) = e {
                    if let Some(t) = self.texturen.get_mut(&v) {
                        t.bild = bild;
                        let teil = 1.0 / (1u32 << stufe) as f32;
                        let (ux, uy) = ((k.x % (1 << stufe)) as f32 * teil, (k.y % (1 << stufe)) as f32 * teil);
                        p.image(t.tex.id(), ziel, Rect::from_min_size(pos2(ux, uy), vec2(teil, teil)), Color32::WHITE);
                        gezeichnet = true;
                        break;
                    }
                    (e, stufe) = (v.eltern(), stufe + 1);
                }
            }
        }
        self.lader.ausduennen(&sichtbar);
        let dunkel = match self.modus {
            Modus::Offline(_, _, d) => d,
            Modus::Online => p.ctx().theme() == egui::Theme::Dark,
        };
        match self.lader {
            // Rasterkacheln im dunklen Thema abdunkeln, damit die Strecke hervortritt (die Offline-Karte hat ihren
            // eigenen Stil)
            #[cfg(feature = "online-karte")]
            Lieferant::Online(_) => {
                if dunkel && gezeichnet {
                    p.rect_filled(rect, 0.0, Color32::from_black_alpha(60));
                }
            }
            Lieferant::Offline(_) => ortsnamen(p, &mut namen, dunkel),
        }
        gezeichnet
    }
}

/// Ortsnamen ohne Überlappung zeichnen, wichtigere zuerst.
fn ortsnamen(p: &egui::Painter, namen: &mut [(Pos2, Beschriftung)], dunkel: bool) {
    // dunkler Stil: helle Schrift mit dunklem Rand; heller Stil umgekehrt
    let (schrift, rand) = if dunkel {
        (Color32::from_gray(215), Color32::from_black_alpha(200))
    } else {
        (Color32::from_gray(45), Color32::from_white_alpha(220))
    };
    namen.sort_by_key(|(_, b)| b.rang);
    let mut belegt: Vec<Rect> = Vec::new();
    for (ort, b) in namen.iter() {
        let groesse = match b.rang {
            0 => 14.0,
            1 => 13.0,
            2 => 12.5,
            _ => 11.0,
        };
        // Name in einer Schrift, deren Zeichen die Oberfläche hat (sonst Kästchen) – sonst weglassen
        let font = egui::FontId::proportional(groesse);
        let Some(name) = std::iter::once(&b.text)
            .chain(&b.alternativen)
            .find(|n| p.ctx().fonts_mut(|f| f.has_glyphs(&font, n)))
            .cloned()
        else {
            continue;
        };
        let text = p.layout_no_wrap(name.clone(), font.clone(), schrift);
        let r = Rect::from_center_size(*ort, text.size());
        if !p.clip_rect().contains_rect(r) || belegt.iter().any(|o| o.expand(4.0).intersects(r)) {
            continue;
        }
        belegt.push(r);
        let schatten = p.layout_no_wrap(name, font, rand);
        for d in [vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0)] {
            p.galley(r.min + d, schatten.clone(), Color32::BLACK);
        }
        p.galley(r.min, text, Color32::WHITE);
    }
}

/// Breite/Länge unter einem Bildschirmpunkt.
pub fn unter(rect: Rect, zoom: f64, mitte: (f64, f64), punkt: Pos2) -> (f64, f64) {
    geo(mitte.0 + f64::from(punkt.x - rect.center().x), mitte.1 + f64::from(punkt.y - rect.center().y), zoom)
}

#[cfg(test)]
mod tests {

    #[test]
    fn farbverlauf_ohne_stufen() {
        // gleitend: kleine Tempoänderung, kleine Farbänderung
        let abstand = |a: Color32, b: Color32| {
            (i32::from(a.r()) - i32::from(b.r())).abs()
                + (i32::from(a.g()) - i32::from(b.g())).abs()
                + (i32::from(a.b()) - i32::from(b.b())).abs()
        };
        for v in 0..150 {
            let (a, b) = (farbe_dunkel(Some(f64::from(v))), farbe_dunkel(Some(f64::from(v) + 1.0)));
            assert!(abstand(a, b) <= 20, "{v} km/h: {a:?} → {b:?}");
        }
        assert_eq!(farbe_dunkel(None), farbe_dunkel(Some(0.0)));
        assert_eq!(farbe_dunkel(Some(200.0)), Color32::from_rgb(255, 107, 92));
        assert_eq!(farbe_dunkel(Some(85.0)), Color32::from_rgb(245, 196, 0));
        // Teilstücke: weit auseinander mehr, gleich eins
        assert_eq!(teilstuecke(Some(50.0), Some(50.0)).len(), 1);
        let t = teilstuecke(Some(30.0), Some(90.0));
        assert_eq!(t.len(), 12);
        assert!((t[0].2.unwrap() - 32.5).abs() < 1e-4 && t[11].1 == 1.0);
        assert_eq!(teilstuecke(None, Some(70.0)), vec![(0.0, 1.0, Some(70.0))]);
    }

    use super::*;

    #[test]
    fn abstand_zur_strecke() {
        let (a, b) = (pos2(0.0, 0.0), pos2(100.0, 0.0));
        assert_eq!(strecke_abstand(a, b, pos2(50.0, 7.0)), 7.0, "mitten über dem Strich, nicht zum nächsten Punkt");
        assert_eq!(strecke_abstand(a, b, pos2(-3.0, 4.0)), 5.0, "vor dem Anfang: zum Anfangspunkt");
        assert_eq!(strecke_abstand(a, a, pos2(3.0, 4.0)), 5.0);
    }

    #[test]
    fn position_interpoliert() {
        let g = [
            GpsPunkt { t_s: 0.0, lat: 50.0, lon: 7.0, kmh: None, kurs: None },
            GpsPunkt { t_s: 2.0, lat: 51.0, lon: 8.0, kmh: None, kurs: None },
        ];
        assert_eq!(position(&g, 1.0), Some((50.5, 7.5)));
        assert_eq!(position(&g, 5.0), Some((51.0, 8.0)));
        assert_eq!(position(&g, -1.0), Some((50.0, 7.0)));
        assert_eq!(position(&[], 1.0), None);
    }

    #[test]
    fn richtung_aus_bewegung_und_kurs() {
        let p = |t: f64, lat: f64, lon: f64, kurs: Option<f64>| GpsPunkt { t_s: t, lat, lon, kmh: None, kurs };
        // nach Norden: auf dem Bildschirm nach oben (y negativ)
        let nord: Vec<GpsPunkt> = (0..10).map(|i| p(f64::from(i), 51.0 + f64::from(i) * 0.0001, 7.0, None)).collect();
        let (dx, dy) = richtung(&nord, 5.0).unwrap();
        assert!(dx.abs() < 1e-6 && (dy + 1.0).abs() < 1e-6, "{dx} {dy}");
        // nach Osten
        let ost: Vec<GpsPunkt> = (0..10).map(|i| p(f64::from(i), 51.0, 7.0 + f64::from(i) * 0.0002, None)).collect();
        let (dx, dy) = richtung(&ost, 5.0).unwrap();
        assert!((dx - 1.0).abs() < 1e-6 && dy.abs() < 1e-6);
        // Stillstand mit Kurs 180° (Süden) → nach unten; ohne Kurs → keine Richtung
        let steht: Vec<GpsPunkt> = (0..10).map(|i| p(f64::from(i), 51.0, 7.0, Some(180.0))).collect();
        let (dx, dy) = richtung(&steht, 5.0).unwrap();
        assert!(dx.abs() < 1e-6 && (dy - 1.0).abs() < 1e-6);
        let ohne: Vec<GpsPunkt> = (0..10).map(|i| p(f64::from(i), 51.0, 7.0, None)).collect();
        assert!(richtung(&ohne, 5.0).is_none());
    }

    #[test]
    fn uebersicht_duennt_aus() {
        use super::*;
        let gps: Vec<GpsPunkt> = (0..100)
            .map(|i| GpsPunkt {
                t_s: f64::from(i),
                lat: 50.0 + f64::from(i / 10) * 0.001,
                lon: 8.0,
                ..Default::default()
            })
            .collect();
        let u = Uebersicht::neu(3, 0.0, &gps).unwrap();
        // je zehn Punkte am selben Ort: einer bleibt
        assert_eq!((u.fahrt, u.punkte.len(), u.punkte[0].len()), (3, 1, 10));
        assert!(u.rahmen.1 < u.rahmen.3);
        assert!(Uebersicht::neu(0, 0.0, &gps[..5]).is_none(), "ohne Strecke");
    }

    /// Tunnel: Lücke ohne Punkte mitten in der Aufnahme – gefüllt, wenn die Luftlinie zum Tempo passt (ohne Karte);
    /// nicht zwischen zwei Clips und nicht, wenn die Strecke nicht passt. Eine eingefrorene Position fällt weg.
    #[test]
    fn tunnel_wird_gefuellt() {
        use super::*;
        // 20 m/s (72 km/h) nach Norden, 0,00018° je Sekunde
        let punkt = |t: f64| GpsPunkt { t_s: t, lat: 50.0 + t * 0.00018, lon: 8.0, kmh: Some(72.0), kurs: None };
        let mit_luecke = |von: f64, bis: f64| -> Vec<GpsPunkt> {
            (0..60).map(|i| punkt(f64::from(i))).filter(|g| g.t_s < von || g.t_s > bis).collect()
        };
        let gps = mit_luecke(20.0, 50.0);
        assert_eq!(stuecke(&gps).len(), 2, "ohne Füllen getrennt");
        let g = mit_wegen(&gps, &[], None);
        assert_eq!(stuecke(&g).len(), 1, "gefüllt");
        assert!(g.len() > gps.len() && g.windows(2).all(|w| w[1].t_s > w[0].t_s));
        // zwischen zwei Clips (Zeit ohne Video): nicht
        assert_eq!(stuecke(&mit_wegen(&gps, &[(20.5, 49.5)], None)).len(), 2);
        // Luftlinie viel kürzer als das Tempo verlangt (Umweg unbekannt): nicht
        let mut umweg = gps.clone();
        for p in umweg.iter_mut().filter(|p| p.t_s > 50.0) {
            p.lat -= 0.003;
        }
        assert_eq!(stuecke(&mit_wegen(&umweg, &[], None)).len(), 2);
        // eingefroren: die Kamera behält die letzte Position im Tunnel (t 20–30), danach die Lücke
        let mut frieren: Vec<GpsPunkt> = (0..20).map(|i| punkt(f64::from(i))).collect();
        frieren.extend((20..31).map(|i| GpsPunkt { t_s: f64::from(i), kmh: Some(0.0), ..punkt(19.0) }));
        frieren.extend((51..60).map(|i| punkt(f64::from(i))));
        let g = mit_wegen(&frieren, &[], None);
        assert_eq!(stuecke(&g).len(), 1);
        assert!(!g.iter().any(|p| p.t_s > 19.0 && p.t_s < 31.0 && p.kmh == Some(0.0)), "eingefrorene Punkte weg");
    }

    #[test]
    fn ausreisser_ziehen_keine_striche() {
        use super::*;
        // 60 s Fahrt mit ~20 m/s nach Norden
        let mut gps: Vec<GpsPunkt> = (0..60)
            .map(|i| GpsPunkt { t_s: f64::from(i), lat: 50.0 + f64::from(i) * 0.00018, lon: 8.0, ..Default::default() })
            .collect();
        let laengen = |g: &[GpsPunkt]| stuecke(g).iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(laengen(&gps), [60]);
        // ein einzelner Ausreißer weit weg, zwei kurz hintereinander: fallen weg, die Spur bleibt ein Stück
        gps[20].lat = 10.0;
        gps[40].lon = 30.0;
        gps[41].lon = 30.0;
        assert_eq!(laengen(&gps), [57]);
        assert!(stuecke(&gps)[0].iter().all(|g| g.lat > 49.0 && g.lon < 9.0));
        let u = Uebersicht::neu(0, 0.0, &gps).unwrap();
        assert!(u.rahmen.0 > welt(51.0, 7.9, 0.0).0 && u.rahmen.2 < welt(51.0, 8.1, 0.0).0, "Rahmen ohne Ausreißer");
        // Lücke von zehn Minuten mit 5 km Versatz: getrennt
        let mut zwei: Vec<GpsPunkt> = gps[..10].to_vec();
        for g in &gps[..10] {
            zwei.push(GpsPunkt { t_s: g.t_s + 600.0, lat: g.lat + 0.05, ..*g });
        }
        assert_eq!(laengen(&zwei), [10, 10]);
        // zwei Clips mit zwei Minuten dazwischen, 3 km weiter (Bericht 2026-12-22): kein Strich quer hinüber
        let mut clips: Vec<GpsPunkt> = gps[..10].to_vec();
        for g in &gps[..10] {
            clips.push(GpsPunkt { t_s: g.t_s + 130.0, lat: g.lat + 0.027, ..*g });
        }
        assert_eq!(laengen(&clips), [10, 10]);
        // kurze Funklücke ohne nennenswerte Strecke bleibt ein Stück
        let mut kurz: Vec<GpsPunkt> = gps[..10].to_vec();
        kurz.extend(gps[10..20].iter().map(|g| GpsPunkt { t_s: g.t_s + 40.0, lat: gps[9].lat, ..*g }));
        assert_eq!(laengen(&kurz), [20]);
    }
}
