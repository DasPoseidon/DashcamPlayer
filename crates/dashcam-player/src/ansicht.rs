//! Darstellung einer Perspektive: Spiegeln und Drehen (Lastenheft L-3.4) und Zeitversatz (L-3.9), je Rolle gemerkt.

use egui::{Color32, Pos2, Rect, TextureId, pos2};
use serde::{Deserialize, Serialize};

/// Eigenes Layout (L-3.3): je Perspektiven-Rolle die Lage des Bildes relativ zur Fläche (x, y, Breite, Höhe als
/// Anteile 0–1). So passt es auch bei anderer Fenstergröße.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EigenesLayout {
    pub name: String,
    pub fenster: std::collections::BTreeMap<String, [f32; 4]>,
}

impl EigenesLayout {
    /// Aus den Bildflächen der Perspektiven (absolute Rechtecke) in der Fläche `flaeche`.
    pub fn aus(name: &str, bilder: &[(&str, Rect)], flaeche: Rect) -> Self {
        let (o, g) = (flaeche.min, flaeche.size().max(egui::vec2(1.0, 1.0)));
        let fenster = bilder
            .iter()
            .map(|(rolle, r)| {
                let rel = [(r.min.x - o.x) / g.x, (r.min.y - o.y) / g.y, r.width() / g.x, r.height() / g.y];
                ((*rolle).to_owned(), rel.map(|v| v.clamp(0.0, 1.0)))
            })
            .collect();
        Self { name: name.trim().to_owned(), fenster }
    }

    /// Bildfläche der Rolle in `flaeche`, wenn das Layout sie kennt.
    pub fn bild(&self, rolle: &str, flaeche: Rect) -> Option<Rect> {
        let [x, y, b, h] = *self.fenster.get(rolle)?;
        let (o, g) = (flaeche.min, flaeche.size());
        Some(Rect::from_min_size(pos2(o.x + x * g.x, o.y + y * g.y), egui::vec2(b * g.x, h * g.y)))
    }
}

/// Wie eine Perspektive gezeigt wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Ausrichtung {
    /// Waagrecht spiegeln (z. B. Heckkamera wie im Rückspiegel).
    #[serde(default)]
    pub spiegeln: bool,
    /// Drehung im Uhrzeigersinn in Vierteln (0–3).
    #[serde(default)]
    pub drehung: u8,
    /// Zeitversatz gegenüber der Uhr in Millisekunden (L-3.9): positiv = Bild und Ton kommen später.
    #[serde(default)]
    pub versatz_ms: i32,
}

/// Layout „Rückspiegel“: von der Heckkamera die volle Breite, aber nur ein Drittel der Höhe – ein breiter Streifen wie
/// im Innenspiegel. `oben` ist der obere Rand (Anteil der Bildhöhe, 0 bis 2/3), standardmäßig das mittlere Drittel.
pub fn rueckspiegel(oben: f32) -> Rect {
    let oben = oben.clamp(0.0, 2.0 / 3.0);
    Rect { min: pos2(0.0, oben), max: pos2(1.0, oben + 1.0 / 3.0) }
}

/// Oberer Rand des Rückspiegel-Ausschnitts ohne eigene Einstellung: das mittlere Drittel.
pub const RUECKSPIEGEL_OBEN: f32 = 1.0 / 3.0;

impl Ausrichtung {
    /// Seitenverhältnis nach dem Drehen.
    pub fn aspekt(&self, a: f32) -> f32 {
        if self.drehung % 2 == 1 { 1.0 / a } else { a }
    }

    /// Texturkoordinaten für die Ecken links oben, rechts oben, rechts unten, links unten der Anzeige.
    fn uv(&self) -> [Pos2; 4] {
        let quelle = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
        let k = usize::from(self.drehung % 4);
        let mut e: [Pos2; 4] = std::array::from_fn(|i| quelle[(i + 4 - k) % 4]);
        if self.spiegeln {
            e.swap(0, 1);
            e.swap(2, 3);
        }
        e
    }

    /// Texturkoordinaten der Ecken (wie [`Self::uv`]) für den angezeigten Ausschnitt `aus`.
    fn uv_ausschnitt(&self, aus: Rect) -> [Pos2; 4] {
        let uv = self.uv();
        // Anzeigepunkt (Anteile) → Texturkoordinate, wie in `anwenden`
        let auf = |f: Pos2| {
            let oben = uv[0] + (uv[1] - uv[0]) * f.x;
            let unten = uv[3] + (uv[2] - uv[3]) * f.x;
            oben + (unten - oben) * f.y
        };
        [aus.left_top(), aus.right_top(), aus.right_bottom(), aus.left_bottom()].map(auf)
    }

    /// Textur in `ziel` zeichnen, davon nur den Ausschnitt `aus` (Anteile 0–1 des gedrehten und gespiegelten Bildes, wie angezeigt) in `ziel` zeichnen.
    pub fn zeichnen_ausschnitt(&self, p: &egui::Painter, textur: TextureId, ziel: Rect, aus: Rect) {
        let ecken = [ziel.left_top(), ziel.right_top(), ziel.right_bottom(), ziel.left_bottom()];
        let mut netz = egui::Mesh::with_texture(textur);
        for (e, uv) in ecken.into_iter().zip(self.uv_ausschnitt(aus)) {
            netz.vertices.push(egui::epaint::Vertex { pos: e, uv, color: Color32::WHITE });
        }
        netz.indices.extend([0, 1, 2, 0, 2, 3]);
        p.add(egui::Shape::mesh(netz));
    }

    /// Wie breit die ganze Textur (alle Bildpunkte einer Zeile) beim Zeichnen mit
    /// [`Self::zeichnen_ausschnitt`] auf dem Bildschirm wäre, in Pixeln – berücksichtigt Zoom, Ausschnitt und Drehung.
    pub fn texturbreite_px(&self, ziel: Rect, aus: Rect, pixel_je_punkt: f32) -> f32 {
        let uv = self.uv_ausschnitt(aus);
        // Änderung der Texturkoordinate u je Bildschirmpunkt waagerecht und senkrecht
        let du_x = (uv[1].x - uv[0].x) / ziel.width().max(1e-3);
        let du_y = (uv[3].x - uv[0].x) / ziel.height().max(1e-3);
        let je_punkt = (du_x * du_x + du_y * du_y).sqrt();
        if je_punkt > 0.0 { pixel_je_punkt / je_punkt } else { 0.0 }
    }

    /// Bildpunkte (RGBA) so umstellen, wie sie angezeigt werden – für Standbilder.
    pub fn anwenden(&self, b: usize, h: usize, rgba: &[u8]) -> (usize, usize, Vec<u8>) {
        let (nb, nh) = if self.drehung % 2 == 1 { (h, b) } else { (b, h) };
        let uv = self.uv();
        let mut aus = vec![0u8; nb * nh * 4];
        for y in 0..nh {
            for x in 0..nb {
                // Anzeigepunkt (Mitte) → Texturkoordinate über die Ecken (bilinear, hier exakt affin)
                let (fx, fy) = ((x as f32 + 0.5) / nb as f32, (y as f32 + 0.5) / nh as f32);
                let oben = uv[0] + (uv[1] - uv[0]) * fx;
                let unten = uv[3] + (uv[2] - uv[3]) * fx;
                let q = oben + (unten - oben) * fy;
                let (qx, qy) = (((q.x * b as f32) as usize).min(b - 1), ((q.y * h as f32) as usize).min(h - 1));
                let (i, j) = ((y * nb + x) * 4, (qy * b + qx) * 4);
                aus[i..i + 4].copy_from_slice(&rgba[j..j + 4]);
            }
        }
        (nb, nh, aus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eigenes_layout_relativ() {
        let f = Rect::from_min_size(pos2(100.0, 50.0), egui::vec2(800.0, 400.0));
        let front = Rect::from_min_size(pos2(100.0, 50.0), egui::vec2(400.0, 200.0));
        let heck = Rect::from_min_size(pos2(700.0, 250.0), egui::vec2(200.0, 200.0));
        let l = EigenesLayout::aus(" Mein ", &[("Front", front), ("Heck", heck)], f);
        assert_eq!(l.name, "Mein");
        assert_eq!(l.fenster["Heck"], [0.75, 0.5, 0.25, 0.5]);
        // doppelte Fläche: alles doppelt so groß
        let f2 = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(1600.0, 800.0));
        assert_eq!(l.bild("Heck", f2), Some(Rect::from_min_size(pos2(1200.0, 400.0), egui::vec2(400.0, 400.0))));
        assert_eq!(l.bild("Innen", f2), None);
    }

    #[test]
    fn ausschnitt_gespiegelt() {
        // gespiegelt: der linke Rand der Anzeige ist der rechte der Textur; Ausschnitt mittleres Drittel der Höhe
        let a = Ausrichtung { spiegeln: true, ..Default::default() };
        let uv = a.uv_ausschnitt(rueckspiegel(RUECKSPIEGEL_OBEN));
        let nah = |a: Pos2, b: Pos2| (a - b).length() < 1e-5;
        assert!(nah(uv[0], pos2(1.0, 1.0 / 3.0)), "{uv:?}");
        assert!(nah(uv[1], pos2(0.0, 1.0 / 3.0)), "{uv:?}");
        assert!(nah(uv[2], pos2(0.0, 2.0 / 3.0)), "{uv:?}");
        // verschoben und begrenzt: ganz nach unten höchstens bis zum unteren Rand
        assert_eq!(rueckspiegel(0.0).min.y, 0.0);
        assert!(nah(rueckspiegel(5.0).max, pos2(1.0, 1.0)));
        // ganzes Bild wie bisher
        assert_eq!(a.uv_ausschnitt(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))), a.uv());
    }

    /// 2×1-Bild: links rot, rechts blau.
    const BILD: [u8; 8] = [255, 0, 0, 255, 0, 0, 255, 255];

    #[test]
    fn unveraendert_gespiegelt_gedreht() {
        let id = Ausrichtung::default();
        assert_eq!(id.anwenden(2, 1, &BILD), (2, 1, BILD.to_vec()));
        let sp = Ausrichtung { spiegeln: true, drehung: 0, versatz_ms: 0 };
        assert_eq!(sp.anwenden(2, 1, &BILD).2, [0, 0, 255, 255, 255, 0, 0, 255]);
        // 90° im Uhrzeigersinn: links (rot) wandert nach oben
        let d = Ausrichtung { spiegeln: false, drehung: 1, versatz_ms: 0 };
        let (b, h, px) = d.anwenden(2, 1, &BILD);
        assert_eq!((b, h), (1, 2));
        assert_eq!(&px[..4], &[255, 0, 0, 255]);
        assert_eq!(d.aspekt(16.0 / 9.0), 9.0 / 16.0);
        // 180° = links und rechts getauscht wie Spiegeln (bei einer Zeile)
        assert_eq!(
            Ausrichtung { spiegeln: false, drehung: 2, versatz_ms: 0 }.anwenden(2, 1, &BILD).2,
            sp.anwenden(2, 1, &BILD).2
        );
    }

    #[test]
    fn texturbreite_mit_zoom_und_drehung() {
        let ziel = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(400.0, 225.0));
        let ganz = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let a = Ausrichtung::default();
        assert!((a.texturbreite_px(ziel, ganz, 2.0) - 800.0).abs() < 0.5);
        // halber Ausschnitt (Zoom): die ganze Textur wäre doppelt so breit
        let halb = Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75));
        assert!((a.texturbreite_px(ziel, halb, 1.0) - 800.0).abs() < 0.5);
        // um 90° gedreht: die Texturbreite liegt senkrecht
        let d = Ausrichtung { drehung: 1, ..Ausrichtung::default() };
        assert!((d.texturbreite_px(ziel, ganz, 1.0) - 225.0).abs() < 0.5);
    }
}
