//! Zeitleiste einer Fahrt: Videobereiche, Lücken, Ereignismarker, Abspielposition; Klicken/Ziehen springt.
//! Bei langen Fahrten lässt sie sich zoomen (Mausrad, Strg+Rad, zwei Finger) und verschieben (Umschalt+Rad, waagrecht
//! wischen, Übersichtsleiste darunter); die Diagramme darunter folgen demselben [`Ausschnitt`].

use dp_bibliothek::{Fahrt, FahrtEreignisArt};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

pub const BLAU: Color32 = Color32::from_rgb(0, 118, 222);
pub const ORANGE: Color32 = Color32::from_rgb(255, 138, 0);
pub const ROT: Color32 = Color32::from_rgb(255, 107, 92);
pub const LESEZEICHEN: Color32 = Color32::from_rgb(140, 198, 255);
pub const GRUEN: Color32 = Color32::from_rgb(61, 220, 132);

/// So kurz (s) wird der Ausschnitt höchstens.
const KLEINSTER_S: f64 = 10.0;

/// Sichtbarer Zeitbereich der Zeitleiste und der Diagramme (s ab Fahrtbeginn).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ausschnitt {
    pub von: f64,
    pub bis: f64,
    /// Abspielposition im letzten Bild – zum Mitlaufen.
    letzte_t: Option<f64>,
}

impl Ausschnitt {
    /// Die ganze Fahrt.
    pub fn ganz(dauer: f64) -> Self {
        Self { von: 0.0, bis: dauer.max(0.001), letzte_t: None }
    }

    /// Bereich `von`–`bis` (in die Fahrt geklemmt).
    pub fn bereich(von: f64, bis: f64, dauer: f64) -> Self {
        let mut a = Self { von, bis: bis.max(von + 0.001), letzte_t: None };
        a.begrenzen(dauer);
        a
    }

    pub fn breite(&self) -> f64 {
        (self.bis - self.von).max(0.001)
    }

    /// Ist nur ein Teil der Fahrt zu sehen?
    pub fn gezoomt(&self, dauer: f64) -> bool {
        self.breite() < dauer - 1e-6
    }

    /// Bildschirm-x der Zeit `s` (außerhalb an den Rand geklemmt).
    pub fn x(&self, rect: Rect, s: f64) -> f32 {
        rect.left() + ((s - self.von) / self.breite()).clamp(0.0, 1.0) as f32 * rect.width()
    }

    /// Zeit an der Bildschirm-x `x`.
    pub fn zeit(&self, rect: Rect, x: f32) -> f64 {
        self.von + f64::from(((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0)) * self.breite()
    }

    /// Um die Zeit `um` zoomen: `stufen` > 0 näher heran (1 = doppelt so genau).
    pub fn zoomen(&mut self, um: f64, stufen: f64, dauer: f64) {
        let neu = (self.breite() / 2f64.powf(stufen)).clamp(KLEINSTER_S.min(dauer), dauer.max(0.001));
        let anteil = ((um - self.von) / self.breite()).clamp(0.0, 1.0);
        self.von = um - anteil * neu;
        self.bis = self.von + neu;
        self.begrenzen(dauer);
    }

    /// Um `ds` Sekunden verschieben.
    pub fn schieben(&mut self, ds: f64, dauer: f64) {
        self.von += ds;
        self.bis += ds;
        self.begrenzen(dauer);
    }

    fn begrenzen(&mut self, dauer: f64) {
        let b = self.breite().min(dauer.max(0.001));
        self.von = self.von.clamp(0.0, (dauer - b).max(0.0));
        self.bis = self.von + b;
    }

    /// Mitlaufen: Verlässt die Abspielposition den Ausschnitt (Abspielen über den Rand, Sprung), rückt er nach –
    /// nicht aber, wenn der Nutzer den Ausschnitt selbst von der Position weggeschoben hat.
    pub fn folgen(&mut self, t: f64, dauer: f64) {
        let drin = |a: &Self, t: f64| (a.von..=a.bis).contains(&t);
        let sprung = self.letzte_t.is_some_and(|l| (t - l).abs() > 1.0);
        if !drin(self, t) && (self.letzte_t.is_some_and(|l| drin(self, l)) || sprung) {
            let b = self.breite();
            // vorwärts: Position an den linken Rand (wie Umblättern), sonst in die Mitte
            let von = if self.letzte_t.is_some_and(|l| t > l && !sprung) { t - 0.05 * b } else { t - 0.5 * b };
            self.schieben(von - self.von, dauer);
        }
        self.letzte_t = Some(t);
    }

    /// Zoom- und Verschiebe-Eingaben über `rect` auswerten.
    pub fn eingabe(&mut self, ui: &egui::Ui, rect: Rect, antwort: &egui::Response, dauer: f64) {
        let quer = ui.input(|i| i.smooth_scroll_delta.x);
        if antwort.hovered() && quer.abs() > 0.0 {
            self.schieben(-f64::from(quer / rect.width().max(1.0)) * self.breite(), dauer);
        } else if let Some((m, stufen)) = crate::zoom_eingabe(ui, rect, antwort) {
            self.zoomen(self.zeit(rect, m.x), stufen, dauer);
        }
        // beim Ziehen über den Rand hinaus mitschieben
        if antwort.dragged()
            && let Some(z) = antwort.interact_pointer_pos()
        {
            let raus = if z.x < rect.left() { z.x - rect.left() } else { (z.x - rect.right()).max(0.0) };
            if raus != 0.0 {
                self.schieben(f64::from(raus / rect.width().max(1.0)) * self.breite() * 0.2, dauer);
            }
        }
    }
}

/// Kurve aus (Zeit, Punkt) zeichnen, ohne Lücken in den Daten (z. B. zwischen einzelnen Dateien) zu überbrücken:
/// Liegen zwei Punkte weiter auseinander als 15 s bzw. das Dreifache des mittleren Abstands, beginnt eine neue Linie.
pub fn kurve(p: &egui::Painter, punkte: &[(f64, egui::Pos2)], strich: Stroke) {
    let (Some(a), Some(b)) = (punkte.first(), punkte.last()) else { return };
    let luecke = 15.0f64.max(3.0 * (b.0 - a.0) / punkte.len().max(1) as f64);
    let mut stueck: Vec<egui::Pos2> = Vec::new();
    for (i, &(t, q)) in punkte.iter().enumerate() {
        if i > 0 && t - punkte[i - 1].0 > luecke {
            p.add(egui::Shape::line(std::mem::take(&mut stueck), strich));
        }
        stueck.push(q);
    }
    p.add(egui::Shape::line(stueck, strich));
}

/// Übersicht unter der Zeitleiste, solange gezoomt ist: die ganze Fahrt mit dem sichtbaren Bereich, Klicken/Ziehen
/// verschiebt ihn, daneben „Ganze Fahrt“.
pub fn uebersicht(ui: &mut egui::Ui, tr: &dp_l10n::Uebersetzer, a: &mut Ausschnitt, dauer: f64, t: f64) {
    if !a.gezoomt(dauer) {
        return;
    }
    ui.horizontal(|ui| {
        let knopf = 110.0;
        let (rect, antwort) =
            ui.allocate_exact_size(vec2((ui.available_width() - knopf).max(60.0), 14.0), Sense::click_and_drag());
        let p = ui.painter_at(rect);
        let v = ui.visuals();
        p.rect_filled(rect, 3.0, v.extreme_bg_color);
        let ganz = Ausschnitt::ganz(dauer);
        let fenster = Rect::from_x_y_ranges(
            ganz.x(rect, a.von)..=ganz.x(rect, a.bis).max(ganz.x(rect, a.von) + 3.0),
            rect.y_range(),
        );
        p.rect_filled(fenster, 3.0, v.selection.bg_fill.gamma_multiply(0.6));
        p.rect_stroke(fenster, 3.0, Stroke::new(1.0, v.selection.stroke.color), StrokeKind::Inside);
        let kopf = ganz.x(rect, t);
        p.line_segment([pos2(kopf, rect.top()), pos2(kopf, rect.bottom())], Stroke::new(1.5, v.strong_text_color()));
        let schrift = egui::FontId::proportional(10.0);
        let schwach = v.weak_text_color();
        p.text(
            fenster.left_center() - vec2(4.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            tr.dauer(a.von),
            schrift.clone(),
            schwach,
        );
        p.text(fenster.right_center() + vec2(4.0, 0.0), egui::Align2::LEFT_CENTER, tr.dauer(a.bis), schrift, schwach);
        if (antwort.clicked() || antwort.dragged())
            && let Some(z) = antwort.interact_pointer_pos()
        {
            let mitte = ganz.zeit(rect, z.x);
            a.schieben(mitte - (a.von + a.bis) / 2.0, dauer);
        }
        if let Some((m, stufen)) = crate::zoom_eingabe(ui, rect, &antwort) {
            a.zoomen(ganz.zeit(rect, m.x), stufen, dauer);
        }
        antwort.on_hover_text(tr.t("Ziehen verschiebt den sichtbaren Bereich"));
        if ui.small_button(tr.t("Ganze Fahrt")).clicked() {
            *a = Ausschnitt { letzte_t: a.letzte_t, ..Ausschnitt::ganz(dauer) };
        }
    });
}

/// Zeichnet die Zeitleiste mit In/Out-Marken im Ausschnitt `a`; liefert die gewünschte Zeit, wenn geklickt/gezogen
/// wurde. Ein Ziehen, das an einer Marke beginnt, verschiebt diese Marke (und zeigt das Bild dort).
#[allow(clippy::too_many_arguments)]
pub fn zeichnen(
    ui: &mut egui::Ui,
    tr: &dp_l10n::Uebersetzer,
    fahrt: &Fahrt,
    t: f64,
    marken: &mut (Option<f64>, Option<f64>),
    lesezeichen: &[f64],
    ueberschreitungen: &[(f64, f64)],
    a: &mut Ausschnitt,
) -> Option<f64> {
    let hoehe = 34.0;
    let (rect, antwort) = ui.allocate_exact_size(vec2(ui.available_width(), hoehe), Sense::click_and_drag());
    let dauer = fahrt.dauer_s.max(0.001);
    a.eingabe(ui, rect, &antwort, dauer);
    if !antwort.dragged() {
        a.folgen(t, dauer);
    }
    let a = *a;
    let x = |s: f64| a.x(rect, s);
    // In/Out mit der Maus: Ziehen, das an einer Marke beginnt, verschiebt sie
    let griff_id = antwort.id.with("marke");
    if antwort.drag_started() {
        let start = ui.input(|i| i.pointer.press_origin()).or(antwort.interact_pointer_pos());
        let griff = start.and_then(|z| marke_bei(*marken, &a, rect, z.x));
        ui.data_mut(|d| d.insert_temp(griff_id, griff));
    }
    let griff: Option<bool> = if antwort.dragged() { ui.data(|d| d.get_temp(griff_id)).flatten() } else { None };
    if griff.is_some()
        || antwort.hover_pos().is_some_and(|z| !antwort.dragged() && marke_bei(*marken, &a, rect, z.x).is_some())
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    let mut marke_gezogen = None;
    if let Some(links) = griff
        && let Some(z) = antwort.interact_pointer_pos()
    {
        let s = a.zeit(rect, z.x).clamp(0.0, dauer);
        let s = if links {
            let s = marken.1.map_or(s, |b| s.min(b));
            marken.0 = Some(s);
            s
        } else {
            let s = marken.0.map_or(s, |a| s.max(a));
            marken.1 = Some(s);
            s
        };
        marke_gezogen = Some(s);
    }
    let marken = *marken;
    let antwort = antwort.on_hover_text(
        tr.t("Mausrad oder zwei Finger: zoomen · Umschalt+Mausrad: verschieben · In/Out-Marken lassen sich ziehen"),
    );
    let p = ui.painter_at(rect);
    // nur die Punkte im Ausschnitt (und je einen davor/dahinter) zeichnen
    let sichtbar = |ts: &[f64]| {
        let i0 = ts.partition_point(|s| *s < a.von).saturating_sub(1);
        let i1 = (ts.partition_point(|s| *s <= a.bis) + 1).min(ts.len());
        i0..i1.max(i0)
    };
    // Farben je Erscheinungsbild: (dunkel, hell)
    let d = ui.visuals().dark_mode;
    let je = |a: (u8, u8, u8), b: (u8, u8, u8)| {
        crate::farben::je(d, Color32::from_rgb(a.0, a.1, a.2), Color32::from_rgb(b.0, b.1, b.2))
    };
    let akzent = |c: Color32| crate::farben::passend(d, c);
    let vorn = je((255, 255, 255), (25, 30, 36));
    p.rect_filled(rect, 6.0, je((20, 23, 27), (226, 230, 235)));
    p.line_segment(
        [pos2(rect.left(), rect.center().y), pos2(rect.right(), rect.center().y)],
        Stroke::new(3.0, je((58, 69, 82), (190, 198, 208))),
    );
    // Videobereiche (blau) und Abschnitte nur mit GPS (grau gestreift), über alle Perspektiven
    for s in &fahrt.spuren {
        for teil in &s.teile {
            let r = Rect::from_x_y_ranges(x(teil.start_s)..=x(teil.start_s + teil.dauer_s), rect.y_range());
            if teil.nur_telemetrie {
                p.rect_filled(r, 0.0, je((36, 42, 50), (214, 219, 225)));
                let streifen = p.with_clip_rect(r);
                let mut sx = r.left() - r.height();
                while sx < r.right() {
                    streifen.line_segment(
                        [pos2(sx, r.bottom()), pos2(sx + r.height(), r.top())],
                        Stroke::new(1.0, je((58, 66, 78), (186, 194, 204))),
                    );
                    sx += 7.0;
                }
            } else {
                p.rect_filled(r, 0.0, je((30, 58, 92), (178, 208, 240)));
            }
        }
    }
    // Tempoverlauf als dünne Kurve (oben = schnellstes Tempo der Fahrt)
    let hoechstes = fahrt.gps.iter().filter_map(|g| g.kmh).fold(0.0f64, f64::max);
    if hoechstes > 1.0 {
        let zeiten: Vec<f64> = fahrt.gps.iter().map(|g| g.t_s).collect();
        let bereich = sichtbar(&zeiten);
        let schritt = (bereich.len() / (rect.width() as usize).max(1)).max(1);
        let punkte: Vec<(f64, egui::Pos2)> = fahrt.gps[bereich]
            .iter()
            .step_by(schritt)
            .filter_map(|g| {
                Some((g.t_s, pos2(x(g.t_s), rect.bottom() - 3.0 - (g.kmh? / hoechstes) as f32 * (rect.height() - 8.0))))
            })
            .collect();
        kurve(
            &p,
            &punkte,
            Stroke::new(
                1.2,
                crate::farben::je(
                    d,
                    Color32::from_rgba_unmultiplied(160, 200, 255, 140),
                    Color32::from_rgba_unmultiplied(20, 70, 140, 160),
                ),
            ),
        );
    }
    // G-Sensor als zweite dünne Kurve (oben = stärkste Spitze, mindestens 0,5 g), wenn die Kamera ihn liefert
    let g_hoechstes = fahrt.hud.iter().filter_map(|h| h.g).fold(0.0f64, f64::max);
    if g_hoechstes > 0.0 {
        let oben = g_hoechstes.max(0.5);
        let zeiten: Vec<f64> = fahrt.hud.iter().map(|h| h.t_s).collect();
        let bereich = sichtbar(&zeiten);
        let schritt = (bereich.len() / (rect.width() as usize).max(1)).max(1);
        // je Abschnitt die Spitze, damit kurze Stöße nicht durchs Raster fallen
        let punkte: Vec<(f64, egui::Pos2)> = fahrt.hud[bereich]
            .chunks(schritt)
            .filter_map(|c| {
                c.iter().filter(|h| h.g.is_some()).max_by(|a, b| a.g.unwrap_or(0.0).total_cmp(&b.g.unwrap_or(0.0)))
            })
            .filter_map(|h| {
                Some((h.t_s, pos2(x(h.t_s), rect.bottom() - 3.0 - (h.g? / oben) as f32 * (rect.height() - 8.0))))
            })
            .collect();
        kurve(
            &p,
            &punkte,
            Stroke::new(
                1.2,
                crate::farben::je(
                    d,
                    Color32::from_rgba_unmultiplied(214, 150, 255, 170),
                    Color32::from_rgba_unmultiplied(120, 30, 160, 170),
                ),
            ),
        );
    }
    for (a, b) in &fahrt.luecken {
        let r = Rect::from_x_y_ranges(x(*a)..=x(*b), rect.y_range());
        p.rect_filled(r, 0.0, je((42, 47, 55), (205, 210, 216)));
    }
    let im = |s: f64| (a.von..=a.bis).contains(&s);
    // Sicherung ohne bekannten Zeitpunkt: ein Band über die gesicherten Dateien statt eines geratenen Punkts
    for (von, bis) in fahrt.ereignisse.iter().filter_map(|e| e.bereich) {
        if bis >= a.von && von <= a.bis {
            let r = Rect::from_x_y_ranges(x(von.max(a.von))..=x(bis.min(a.bis)), rect.top() + 2.0..=rect.top() + 6.0);
            p.rect_filled(r, 2.0, ORANGE.gamma_multiply(0.75));
        }
    }
    for e in fahrt.ereignisse.iter().filter(|e| e.bereich.is_none() && im(e.t_s)) {
        let mx = x(e.t_s);
        let mitte = pos2(mx, rect.top() + 11.0);
        match e.art {
            FahrtEreignisArt::Gesichert(_) | FahrtEreignisArt::Parkmodus => {
                p.circle(mitte, 6.0, ORANGE, Stroke::new(2.0, je((15, 17, 20), (255, 255, 255))));
            }
            FahrtEreignisArt::GSpitze { .. }
            | FahrtEreignisArt::StarkesBremsen { .. }
            | FahrtEreignisArt::Ausweichen { .. } => {
                p.rect_stroke(
                    Rect::from_center_size(mitte, vec2(10.0, 10.0)),
                    2.0,
                    Stroke::new(2.0, vorn),
                    StrokeKind::Inside,
                );
            }
        }
    }
    // In/Out: Bereich hell hinterlegt, Marken als gelbe Klammern
    let gelb = akzent(Color32::from_rgb(255, 213, 79));
    // fehlt eine Marke, reicht der Ausschnitt bis zum Anfang bzw. Ende der Fahrt
    if marken != (None, None)
        && let (a, b) = (marken.0.unwrap_or(0.0), marken.1.unwrap_or(fahrt.dauer_s))
        && b > a
    {
        p.rect_filled(
            Rect::from_x_y_ranges(x(a)..=x(b), rect.y_range()),
            0.0,
            Color32::from_rgba_unmultiplied(255, 213, 79, 40),
        );
    }
    for (m, links) in [(marken.0, true), (marken.1, false)] {
        if let Some(m) = m.filter(|m| im(*m)) {
            let mx = x(m);
            let fuss = if links { 6.0 } else { -6.0 };
            p.line_segment([pos2(mx, rect.top()), pos2(mx, rect.bottom())], Stroke::new(2.0, gelb));
            p.line_segment([pos2(mx, rect.top()), pos2(mx + fuss, rect.top())], Stroke::new(2.0, gelb));
            p.line_segment([pos2(mx, rect.bottom()), pos2(mx + fuss, rect.bottom())], Stroke::new(2.0, gelb));
        }
    }
    // Tempoüberschreitungen: rote Balken am oberen Rand (L-11.2)
    for &(u0, u1) in ueberschreitungen.iter().filter(|(von, bis)| *bis >= a.von && *von <= a.bis) {
        let r = Rect::from_x_y_ranges(x(u0)..=x(u1).max(x(u0) + 2.0), rect.top()..=rect.top() + 4.0);
        p.rect_filled(r, 1.0, akzent(ROT));
    }
    // Lesezeichen: kleine Fähnchen unten
    for &l in lesezeichen.iter().filter(|l| im(**l)) {
        let lx = x(l);
        p.add(egui::Shape::convex_polygon(
            vec![
                pos2(lx, rect.bottom() - 2.0),
                pos2(lx - 5.0, rect.bottom() - 11.0),
                pos2(lx + 5.0, rect.bottom() - 11.0),
            ],
            akzent(LESEZEICHEN),
            Stroke::NONE,
        ));
    }
    if (a.von..=a.bis).contains(&t) {
        let kopf = x(t);
        p.line_segment([pos2(kopf, rect.top() - 2.0), pos2(kopf, rect.bottom() + 2.0)], Stroke::new(2.0, vorn));
    }
    if marke_gezogen.is_some() {
        return marke_gezogen;
    }
    if (antwort.clicked() || antwort.dragged())
        && let Some(z) = antwort.interact_pointer_pos()
    {
        return Some(a.zeit(rect, z.x));
    }
    None
}

/// Liegt eine sichtbare In/Out-Marke höchstens 6 Punkte neben `px`? `Some(true)` = In, `Some(false)` = Out (die
/// nähere).
fn marke_bei(marken: (Option<f64>, Option<f64>), a: &Ausschnitt, rect: Rect, px: f32) -> Option<bool> {
    [(marken.0, true), (marken.1, false)]
        .into_iter()
        .filter_map(|(m, links)| m.filter(|m| (a.von..=a.bis).contains(m)).map(|m| ((a.x(rect, m) - px).abs(), links)))
        .filter(|(d, _)| *d <= 6.0)
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, links)| links)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoomen_und_verschieben() {
        let dauer = 3600.0;
        let mut a = Ausschnitt::ganz(dauer);
        assert!(!a.gezoomt(dauer));
        // um die Mitte auf ein Viertel
        a.zoomen(1800.0, 2.0, dauer);
        assert!((a.von - 1350.0).abs() < 1e-6 && (a.bis - 2250.0).abs() < 1e-6, "{a:?}");
        assert!(a.gezoomt(dauer));
        // der Punkt unter dem Zeiger bleibt stehen
        a.zoomen(1500.0, 1.0, dauer);
        assert!(((1500.0 - a.von) / a.breite() - (150.0 / 900.0)).abs() < 1e-9, "{a:?}");
        // nicht über die Ränder, nicht kleiner als 10 s
        a.schieben(-10_000.0, dauer);
        assert_eq!(a.von, 0.0);
        a.zoomen(0.0, 20.0, dauer);
        assert!((a.breite() - KLEINSTER_S).abs() < 1e-9);
        a.zoomen(0.0, -40.0, dauer);
        assert_eq!((a.von, a.bis), (0.0, dauer));
    }

    #[test]
    fn marke_greifen() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 30.0));
        let a = Ausschnitt::ganz(100.0);
        // In bei 20 s (x = 200), Out bei 21 s (x = 210): die nähere gewinnt
        let m = (Some(20.0), Some(21.0));
        assert_eq!(marke_bei(m, &a, rect, 196.0), Some(true));
        assert_eq!(marke_bei(m, &a, rect, 212.0), Some(false));
        assert_eq!(marke_bei(m, &a, rect, 300.0), None);
        // außerhalb des Ausschnitts nicht greifbar
        let z = Ausschnitt::bereich(50.0, 60.0, 100.0);
        assert_eq!(marke_bei(m, &z, rect, 0.0), None);
    }

    #[test]
    fn laeuft_mit() {
        let dauer = 3600.0;
        let mut a = Ausschnitt { von: 0.0, bis: 100.0, letzte_t: None };
        a.folgen(99.9, dauer);
        // über den rechten Rand: umblättern, Position nahe am linken Rand
        a.folgen(100.1, dauer);
        assert!(a.von > 90.0 && a.von < 100.1 && (a.breite() - 100.0).abs() < 1e-9, "{a:?}");
        // vom Nutzer weggeschoben: bleibt, solange abgespielt wird
        a.schieben(1000.0, dauer);
        let v = a.von;
        a.folgen(100.2, dauer);
        a.folgen(100.3, dauer);
        assert_eq!(a.von, v);
        // Sprung (z. B. Klick auf ein Ereignis): mittig hin
        a.folgen(3000.0, dauer);
        assert!((a.von + a.bis) / 2.0 - 3000.0 < 1e-9 && a.von <= 3000.0 && a.bis >= 3000.0, "{a:?}");
    }
}
