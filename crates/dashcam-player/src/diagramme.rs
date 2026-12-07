//! Zuschaltbare Diagramme unter der Zeitleiste (Lastenheft L-4.4): Tempo (mit erlaubtem Tempo, L-11.1),
//! G-Kraft, Gaspedal und Lenkung (Tesla). Gleiche Zeitachse wie die Zeitleiste; Klicken/Ziehen springt. Die Höhe
//! jedes Diagramms lässt sich am Griff über ihm ziehen (nach oben: größer – der Bereich wächst nach oben).

use dp_bibliothek::Fahrt;
use dp_l10n::Uebersetzer;
use egui::{Color32, Sense, Stroke, pos2, vec2};
use serde::{Deserialize, Serialize};

/// Welche Diagramme gezeigt werden (alle aus: nichts zusätzlich) und wie hoch.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diagramme {
    pub tempo: bool,
    pub g: bool,
    pub gaspedal: bool,
    pub lenkung: bool,
    /// Höhe je Diagramm in Punkten (Tempo, G-Kraft, Gaspedal, Lenkung).
    pub hoehen: [f32; 4],
}

impl Default for Diagramme {
    fn default() -> Self {
        Self { tempo: false, g: false, gaspedal: false, lenkung: false, hoehen: [HOEHE; 4] }
    }
}

/// Anfangshöhe eines Diagramms (Punkte).
const HOEHE: f32 = 46.0;
/// Kleinste und größte Höhe beim Ziehen.
const HOEHE_MIN: f32 = 30.0;
const HOEHE_MAX: f32 = 400.0;
/// Höhe des Griffs über jedem Diagramm.
const GRIFF: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Art {
    Tempo,
    G,
    Gaspedal,
    Lenkung,
}

impl Art {
    const ALLE: [Art; 4] = [Art::Tempo, Art::G, Art::Gaspedal, Art::Lenkung];

    fn name(self) -> &'static str {
        match self {
            Art::Tempo => "Tempo",
            Art::G => "G-Kraft",
            Art::Gaspedal => "Gaspedal",
            Art::Lenkung => "Lenkung",
        }
    }

    fn an(self, d: &mut Diagramme) -> &mut bool {
        match self {
            Art::Tempo => &mut d.tempo,
            Art::G => &mut d.g,
            Art::Gaspedal => &mut d.gaspedal,
            Art::Lenkung => &mut d.lenkung,
        }
    }

    fn index(self) -> usize {
        match self {
            Art::Tempo => 0,
            Art::G => 1,
            Art::Gaspedal => 2,
            Art::Lenkung => 3,
        }
    }

    fn farbe(self) -> Color32 {
        match self {
            Art::Tempo => Color32::from_rgb(0, 118, 222),
            Art::G => Color32::from_rgb(142, 36, 170),
            Art::Gaspedal => Color32::from_rgb(46, 160, 67),
            Art::Lenkung => Color32::from_rgb(245, 124, 0),
        }
    }

    /// Werte (s ab Fahrtbeginn, Wert) der Fahrt; leer, wenn die Kamera sie nicht liefert.
    fn werte(self, fahrt: &Fahrt) -> Vec<(f64, f64)> {
        match self {
            Art::Tempo => {
                let gps: Vec<(f64, f64)> = fahrt.gps.iter().filter_map(|p| Some((p.t_s, p.kmh?))).collect();
                if gps.is_empty() { fahrt.hud.iter().filter_map(|h| Some((h.t_s, h.kmh?))).collect() } else { gps }
            }
            Art::G => fahrt.hud.iter().filter_map(|h| Some((h.t_s, h.g?))).collect(),
            Art::Gaspedal => fahrt.hud.iter().filter_map(|h| Some((h.t_s, h.gaspedal?))).collect(),
            Art::Lenkung => fahrt.hud.iter().filter_map(|h| Some((h.t_s, h.lenkwinkel?))).collect(),
        }
    }
}

/// Knöpfe zum Zu- und Abschalten – nur für Werte, die die Fahrt hat. `true`, wenn sich etwas geändert hat.
pub fn auswahl(ui: &mut egui::Ui, tr: &Uebersetzer, d: &mut Diagramme, fahrt: &Fahrt) -> bool {
    let vorhanden: Vec<Art> = Art::ALLE.into_iter().filter(|a| !a.werte(fahrt).is_empty()).collect();
    if vorhanden.is_empty() {
        return false;
    }
    let vorher = *d;
    ui.label(tr.t("Diagramme"));
    for a in vorhanden {
        ui.toggle_value(a.an(d), tr.t(a.name()));
    }
    *d != vorher
}

/// Was beim Zeichnen geschah.
#[derive(Debug, Default)]
pub struct Ergebnis {
    /// Gewünschte Zeit nach Klick/Ziehen ins Diagramm.
    pub sprung: Option<f64>,
    /// Eine Höhe wurde fertig gezogen (Einstellungen speichern).
    pub hoehe_geaendert: bool,
}

/// Die eingeschalteten Diagramme zeichnen, je mit einem Griff darüber zum Ändern der Höhe.
#[allow(clippy::too_many_arguments)]
pub fn zeichnen(
    ui: &mut egui::Ui,
    tr: &Uebersetzer,
    d: &mut Diagramme,
    fahrt: &Fahrt,
    t: f64,
    erlaubt: &[(f64, Option<f64>)],
    meilen: bool,
    aus: &mut crate::zeitleiste::Ausschnitt,
) -> Ergebnis {
    let mut ergebnis = Ergebnis::default();
    for a in Art::ALLE {
        if !*a.an(d) {
            continue;
        }
        let werte = a.werte(fahrt);
        if werte.is_empty() {
            continue;
        }
        let erlaubt = if a == Art::Tempo { erlaubt } else { &[] };
        let h = &mut d.hoehen[a.index()];
        *h = h.clamp(HOEHE_MIN, HOEHE_MAX);
        ergebnis.hoehe_geaendert |= griff(ui, tr, h);
        if let Some(z) = streifen(ui, tr, a, fahrt, &werte, t, erlaubt, meilen, aus, *h) {
            ergebnis.sprung = Some(z);
        }
    }
    ergebnis
}

/// Griff über einem Diagramm: nach oben ziehen vergrößert, nach unten verkleinert; Doppelklick setzt die Höhe zurück.
/// `true`, wenn fertig geändert.
fn griff(ui: &mut egui::Ui, tr: &Uebersetzer, h: &mut f32) -> bool {
    let (rect, antwort) = ui.allocate_exact_size(vec2(ui.available_width(), GRIFF), Sense::click_and_drag());
    let antwort = antwort
        .on_hover_cursor(egui::CursorIcon::ResizeVertical)
        .on_hover_text(tr.t("Ziehen ändert die Höhe, Doppelklick setzt sie zurück."));
    let aktiv = antwort.hovered() || antwort.dragged();
    let v = ui.visuals();
    let farbe = if aktiv { v.strong_text_color() } else { v.weak_text_color().gamma_multiply(0.5) };
    let c = rect.center();
    ui.painter().line_segment([pos2(c.x - 16.0, c.y), pos2(c.x + 16.0, c.y)], Stroke::new(2.0, farbe));
    if antwort.dragged() {
        *h = (*h - antwort.drag_delta().y).clamp(HOEHE_MIN, HOEHE_MAX);
    }
    if antwort.double_clicked() {
        *h = HOEHE;
        return true;
    }
    antwort.drag_stopped()
}

/// Einheit und Umrechnung der Anzeige.
fn einheit(a: Art, meilen: bool) -> (&'static str, f64) {
    match a {
        Art::Tempo if meilen => ("mph", 0.621_371),
        Art::Tempo => ("km/h", 1.0),
        Art::G => ("g", 1.0),
        Art::Gaspedal => ("%", 1.0),
        Art::Lenkung => ("°", 1.0),
    }
}

#[allow(clippy::too_many_arguments)]
fn streifen(
    ui: &mut egui::Ui,
    tr: &Uebersetzer,
    a: Art,
    fahrt: &Fahrt,
    werte: &[(f64, f64)],
    t: f64,
    erlaubt: &[(f64, Option<f64>)],
    meilen: bool,
    aus: &mut crate::zeitleiste::Ausschnitt,
    hoehe: f32,
) -> Option<f64> {
    let (rect, antwort) = ui.allocate_exact_size(vec2(ui.available_width(), hoehe), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    let v = ui.visuals();
    let dunkel = v.dark_mode;
    p.rect_filled(rect, 4.0, v.extreme_bg_color);
    let dauer = fahrt.dauer_s.max(0.001);
    aus.eingabe(ui, rect, &antwort, dauer);
    let aus = *aus;
    let x = |s: f64| aus.x(rect, s);
    let (einh, faktor) = einheit(a, meilen);
    // Wertebereich: Lenkung um null, sonst ab null
    let groesstes = werte.iter().map(|w| w.1.abs()).fold(0.0_f64, f64::max).max(match a {
        Art::G => 0.5,
        Art::Gaspedal => 100.0,
        Art::Lenkung => 30.0,
        Art::Tempo => 30.0,
    });
    let groesstes = groesstes.max(erlaubt.iter().filter_map(|e| e.1).fold(0.0, f64::max));
    let (unten, oben) = if a == Art::Lenkung { (-groesstes, groesstes) } else { (0.0, groesstes) };
    let innen = rect.shrink2(vec2(0.0, 5.0));
    let y = |w: f64| innen.bottom() - ((w - unten) / (oben - unten)) as f32 * innen.height();
    let schwach = v.weak_text_color();
    if a == Art::Lenkung {
        p.line_segment([pos2(rect.left(), y(0.0)), pos2(rect.right(), y(0.0))], Stroke::new(0.5, schwach));
    }
    // erlaubtes Tempo als Stufenlinie
    let rot = crate::farben::passend(dunkel, Color32::from_rgb(229, 57, 53));
    for w in erlaubt.windows(2) {
        if let (Some(l), true) = (w[0].1, w[1].0 > w[0].0) {
            p.line_segment([pos2(x(w[0].0), y(l)), pos2(x(w[1].0), y(l))], Stroke::new(1.5, rot.gamma_multiply(0.8)));
        }
    }
    // nur der Ausschnitt (je ein Punkt davor und dahinter), ausgedünnt auf etwa einen Punkt je Bildpunkt
    let i0 = werte.partition_point(|w| w.0 < aus.von).saturating_sub(1);
    let i1 = (werte.partition_point(|w| w.0 <= aus.bis) + 1).min(werte.len()).max(i0);
    let schritt = ((i1 - i0) / (rect.width() as usize).max(1)).max(1);
    let punkte: Vec<(f64, egui::Pos2)> =
        werte[i0..i1].iter().step_by(schritt).map(|&(s, w)| (s, pos2(x(s), y(w)))).collect();
    crate::zeitleiste::kurve(&p, &punkte, Stroke::new(1.5, crate::farben::passend(dunkel, a.farbe())));
    // Beschriftung: Name, jetziger Wert, Höchstwert
    let i = werte.partition_point(|w| w.0 <= t).saturating_sub(1);
    let jetzt = werte.get(i).map(|w| w.1 * faktor);
    let zahl = |w: f64| tr.zahl(w, if a == Art::G { 2 } else { 0 });
    let mut text = tr.t(a.name()).to_owned();
    if let Some(j) = jetzt {
        text.push_str(&format!("  {} {einh}", zahl(j)));
    }
    // größere Diagramme: etwas größere Schrift
    let font = egui::FontId::proportional(if hoehe >= 100.0 { 12.0 } else { 10.0 });
    p.text(rect.left_top() + vec2(4.0, 2.0), egui::Align2::LEFT_TOP, text, font.clone(), v.text_color());
    p.text(
        rect.right_top() + vec2(-4.0, 2.0),
        egui::Align2::RIGHT_TOP,
        format!("{} {einh}", zahl(oben * faktor)),
        font,
        schwach,
    );
    if (aus.von..=aus.bis).contains(&t) {
        let kopf = x(t);
        p.line_segment([pos2(kopf, rect.top()), pos2(kopf, rect.bottom())], Stroke::new(1.5, v.strong_text_color()));
    }
    if (antwort.clicked() || antwort.dragged())
        && let Some(z) = antwort.interact_pointer_pos()
    {
        return Some(aus.zeit(rect, z.x));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn werte_der_demo() {
        let f = dp_bibliothek::demo().fahrten.remove(0);
        for a in Art::ALLE {
            assert!(!a.werte(&f).is_empty(), "{a:?}");
        }
        // ohne HUD: nur das Tempo aus dem GPS
        let ohne = Fahrt { hud: Vec::new(), ..f };
        let da: Vec<Art> = Art::ALLE.into_iter().filter(|a| !a.werte(&ohne).is_empty()).collect();
        assert_eq!(da, [Art::Tempo]);
        // Namen laufen über `tr.t(a.name())` – der Katalogtest sieht sie nicht
        let en = dp_l10n::Uebersetzer::neu(dp_l10n::Sprache::En);
        for a in Art::ALLE.into_iter().filter(|a| *a != Art::Tempo) {
            assert_ne!(en.t(a.name()), a.name());
        }
        let mut d = Diagramme::default();
        *Art::G.an(&mut d) = true;
        assert!(d.g && !d.tempo);
        assert_eq!(d.hoehen, [HOEHE; 4]);
        assert_eq!(Art::ALLE.map(Art::index), [0, 1, 2, 3]);
        // ältere Einstellungen ohne Höhen
        let alt: Diagramme = serde_json::from_str(r#"{"tempo":true}"#).unwrap();
        assert!(alt.tempo && alt.hoehen == [HOEHE; 4]);
    }
}
