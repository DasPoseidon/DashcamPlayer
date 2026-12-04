//! Zeitleiste einer Fahrt: Videobereiche, Lücken, Ereignismarker, Abspielposition; Klicken/Ziehen springt.

use dp_bibliothek::{Fahrt, FahrtEreignisArt};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

pub const BLAU: Color32 = Color32::from_rgb(0, 118, 222);
pub const ORANGE: Color32 = Color32::from_rgb(255, 138, 0);
pub const ROT: Color32 = Color32::from_rgb(255, 107, 92);
pub const LESEZEICHEN: Color32 = Color32::from_rgb(140, 198, 255);
pub const GRUEN: Color32 = Color32::from_rgb(61, 220, 132);

/// Zeichnet die Zeitleiste mit In/Out-Marken; liefert die gewünschte Zeit, wenn geklickt/gezogen wurde.
pub fn zeichnen(
    ui: &mut egui::Ui,
    fahrt: &Fahrt,
    t: f64,
    marken: (Option<f64>, Option<f64>),
    lesezeichen: &[f64],
    ueberschreitungen: &[(f64, f64)],
) -> Option<f64> {
    let hoehe = 34.0;
    let (rect, antwort) = ui.allocate_exact_size(vec2(ui.available_width(), hoehe), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    let dauer = fahrt.dauer_s.max(0.001);
    let x = |s: f64| rect.left() + (s / dauer).clamp(0.0, 1.0) as f32 * rect.width();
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
        let schritt = (fahrt.gps.len() / (rect.width() as usize).max(1)).max(1);
        let punkte: Vec<egui::Pos2> = fahrt
            .gps
            .iter()
            .step_by(schritt)
            .filter_map(|g| {
                Some(pos2(x(g.t_s), rect.bottom() - 3.0 - (g.kmh? / hoechstes) as f32 * (rect.height() - 8.0)))
            })
            .collect();
        p.add(egui::Shape::line(
            punkte,
            Stroke::new(
                1.2,
                crate::farben::je(
                    d,
                    Color32::from_rgba_unmultiplied(160, 200, 255, 140),
                    Color32::from_rgba_unmultiplied(20, 70, 140, 160),
                ),
            ),
        ));
    }
    // G-Sensor als zweite dünne Kurve (oben = stärkste Spitze, mindestens 0,5 g), wenn die Kamera ihn liefert
    let g_hoechstes = fahrt.hud.iter().filter_map(|h| h.g).fold(0.0f64, f64::max);
    if g_hoechstes > 0.0 {
        let oben = g_hoechstes.max(0.5);
        let schritt = (fahrt.hud.len() / (rect.width() as usize).max(1)).max(1);
        // je Abschnitt die Spitze, damit kurze Stöße nicht durchs Raster fallen
        let punkte: Vec<egui::Pos2> = fahrt
            .hud
            .chunks(schritt)
            .filter_map(|c| {
                c.iter().filter(|h| h.g.is_some()).max_by(|a, b| a.g.unwrap_or(0.0).total_cmp(&b.g.unwrap_or(0.0)))
            })
            .filter_map(|h| Some(pos2(x(h.t_s), rect.bottom() - 3.0 - (h.g? / oben) as f32 * (rect.height() - 8.0))))
            .collect();
        p.add(egui::Shape::line(
            punkte,
            Stroke::new(
                1.2,
                crate::farben::je(
                    d,
                    Color32::from_rgba_unmultiplied(214, 150, 255, 170),
                    Color32::from_rgba_unmultiplied(120, 30, 160, 170),
                ),
            ),
        ));
    }
    for (a, b) in &fahrt.luecken {
        let r = Rect::from_x_y_ranges(x(*a)..=x(*b), rect.y_range());
        p.rect_filled(r, 0.0, je((42, 47, 55), (205, 210, 216)));
    }
    for e in &fahrt.ereignisse {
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
    if let (Some(a), Some(b)) = marken
        && b > a
    {
        p.rect_filled(
            Rect::from_x_y_ranges(x(a)..=x(b), rect.y_range()),
            0.0,
            Color32::from_rgba_unmultiplied(255, 213, 79, 40),
        );
    }
    for (m, links) in [(marken.0, true), (marken.1, false)] {
        if let Some(m) = m {
            let mx = x(m);
            let fuss = if links { 6.0 } else { -6.0 };
            p.line_segment([pos2(mx, rect.top()), pos2(mx, rect.bottom())], Stroke::new(2.0, gelb));
            p.line_segment([pos2(mx, rect.top()), pos2(mx + fuss, rect.top())], Stroke::new(2.0, gelb));
            p.line_segment([pos2(mx, rect.bottom()), pos2(mx + fuss, rect.bottom())], Stroke::new(2.0, gelb));
        }
    }
    // Tempoüberschreitungen: rote Balken am oberen Rand (L-11.2)
    for &(a, b) in ueberschreitungen {
        let r = Rect::from_x_y_ranges(x(a)..=x(b).max(x(a) + 2.0), rect.top()..=rect.top() + 4.0);
        p.rect_filled(r, 1.0, akzent(ROT));
    }
    // Lesezeichen: kleine Fähnchen unten
    for &l in lesezeichen {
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
    let kopf = x(t);
    p.line_segment([pos2(kopf, rect.top() - 2.0), pos2(kopf, rect.bottom() + 2.0)], Stroke::new(2.0, vorn));
    if (antwort.clicked() || antwort.dragged())
        && let Some(z) = antwort.interact_pointer_pos()
    {
        return Some(((z.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * dauer);
    }
    None
}
