//! Strecke der Fahrt ohne Kartenkacheln (die folgen mit Spike S4): Linie nach Tempo gefärbt, Marker an der
//! aktuellen Position; Klick auf die Strecke springt dorthin.

use dp_bibliothek::GpsPunkt;
use egui::{Color32, Sense, Stroke, pos2, vec2};

fn farbe(kmh: Option<f64>) -> Color32 {
    match kmh {
        Some(v) if v > 90.0 => Color32::from_rgb(255, 107, 92),
        Some(v) if v >= 60.0 => Color32::from_rgb(245, 196, 0),
        _ => Color32::from_rgb(95, 176, 255),
    }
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

/// Zeichnet die Strecke; liefert die Zeit des angeklickten Punkts.
pub fn zeichnen(ui: &mut egui::Ui, gps: &[GpsPunkt], t: f64, keine_daten: &str) -> Option<f64> {
    let groesse = vec2(ui.available_width(), (ui.available_width() * 0.62).min(260.0));
    let (rect, antwort) = ui.allocate_exact_size(groesse, Sense::click());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8.0, Color32::from_rgb(22, 27, 34));
    if gps.len() < 2 {
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            keine_daten,
            egui::FontId::proportional(14.0),
            Color32::GRAY,
        );
        return None;
    }
    let (mut la0, mut la1, mut lo0, mut lo1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for g in gps {
        (la0, la1, lo0, lo1) = (la0.min(g.lat), la1.max(g.lat), lo0.min(g.lon), lo1.max(g.lon));
    }
    let k = ((la0 + la1) / 2.0).to_radians().cos();
    let (bx, by) = (((lo1 - lo0) * k).max(1e-6), (la1 - la0).max(1e-6));
    let innen = rect.shrink(14.0);
    let s = (f64::from(innen.width()) / bx).min(f64::from(innen.height()) / by);
    let mitte = innen.center();
    let punkt = |lat: f64, lon: f64| {
        pos2(mitte.x + (((lon - (lo0 + lo1) / 2.0) * k) * s) as f32, mitte.y - ((lat - (la0 + la1) / 2.0) * s) as f32)
    };
    for w in gps.windows(2) {
        p.line_segment([punkt(w[0].lat, w[0].lon), punkt(w[1].lat, w[1].lon)], Stroke::new(3.5, farbe(w[0].kmh)));
    }
    if let Some((la, lo)) = position(gps, t) {
        p.circle(punkt(la, lo), 7.0, Color32::from_rgb(0, 118, 222), Stroke::new(2.5, Color32::WHITE));
    }
    if antwort.clicked()
        && let Some(z) = antwort.interact_pointer_pos()
    {
        return gps
            .iter()
            .min_by(|a, b| punkt(a.lat, a.lon).distance(z).total_cmp(&punkt(b.lat, b.lon).distance(z)))
            .map(|g| g.t_s);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_interpoliert() {
        let g = [
            GpsPunkt { t_s: 0.0, lat: 50.0, lon: 7.0, kmh: None },
            GpsPunkt { t_s: 2.0, lat: 51.0, lon: 8.0, kmh: None },
        ];
        assert_eq!(position(&g, 1.0), Some((50.5, 7.5)));
        assert_eq!(position(&g, 5.0), Some((51.0, 8.0)));
        assert_eq!(position(&g, -1.0), Some((50.0, 7.0)));
        assert_eq!(position(&[], 1.0), None);
    }
}
