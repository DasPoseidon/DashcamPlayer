//! Die Leinwand eines Ausgabebilds: Perspektiven hineinzeichnen, Einblendungen (Flächen, Text, Linien, Kreise)
//! darüber legen, Bereiche verpixeln. Gezeichnet wird mit tiny-skia, Text mit ab_glyph und der Schrift, die auch die
//! Oberfläche nutzt.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use dp_wiedergabe::Bild;
use std::sync::LazyLock;
use tiny_skia::{FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapPaint, PixmapRef, Rect, Stroke, Transform};

static SCHRIFT: LazyLock<FontRef<'static>> = LazyLock::new(|| {
    FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).expect("eingebaute Schrift ist gültig")
});

/// Farbe als RGBA, 8 Bit je Kanal (nicht vormultipliziert).
pub type Farbe = [u8; 4];

/// Ein Rechteck in Bildpunkten.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rechteck {
    pub x: f32,
    pub y: f32,
    pub breite: f32,
    pub hoehe: f32,
}

impl Rechteck {
    pub fn neu(x: f32, y: f32, breite: f32, hoehe: f32) -> Self {
        Self { x, y, breite, hoehe }
    }

    fn skia(&self) -> Option<Rect> {
        Rect::from_xywh(self.x, self.y, self.breite, self.hoehe)
    }
}

/// Wie ein Bild in seinen Platz gelegt wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lage {
    /// Waagrecht spiegeln (nach dem Drehen, wie in der Anzeige).
    pub spiegeln: bool,
    /// Drehung im Uhrzeigersinn in Vierteln (0–3).
    pub drehung: u8,
}

fn farbe(f: Farbe) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(f[0], f[1], f[2], f[3])
}

fn malfarbe(f: Farbe) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(farbe(f));
    p.anti_alias = true;
    p
}

/// Ein Ausgabebild.
pub struct Leinwand {
    bild: Pixmap,
}

impl Leinwand {
    /// Neue, schwarze Leinwand. Breite und Höhe werden auf mindestens 2 und gerade Zahlen gebracht (YUV 4:2:0).
    pub fn neu(breite: u32, hoehe: u32) -> Self {
        let gerade = |v: u32| (v.max(2) + 1) & !1;
        let mut bild = Pixmap::new(gerade(breite), gerade(hoehe)).expect("Größe > 0");
        bild.fill(tiny_skia::Color::BLACK);
        Self { bild }
    }

    pub fn breite(&self) -> u32 {
        self.bild.width()
    }

    pub fn hoehe(&self) -> u32 {
        self.bild.height()
    }

    /// Bildpunkte als RGBA (vormultipliziert; bei deckendem Hintergrund gleich den gewöhnlichen Werten).
    pub fn rgba(&self) -> &[u8] {
        self.bild.data()
    }

    /// Ganz mit einer Farbe füllen.
    pub fn fuellen(&mut self, f: Farbe) {
        self.bild.fill(farbe(f));
    }

    /// Ein dekodiertes Bild seitenrichtig und unverzerrt in `ziel` legen (zentriert, Rand bleibt frei); liefert die
    /// Fläche, die das Bild einnimmt.
    pub fn bild(&mut self, b: &Bild, ziel: Rechteck, lage: Lage) -> Option<Rechteck> {
        let quelle = PixmapRef::from_bytes(&b.rgba, b.breite, b.hoehe)?;
        let (w, h) = (b.breite as f32, b.hoehe as f32);
        let (gw, gh) = if lage.drehung % 2 == 1 { (h, w) } else { (w, h) };
        let s = (ziel.breite / gw).min(ziel.hoehe / gh);
        if !s.is_finite() || s <= 0.0 {
            return None;
        }
        let t = Transform::from_translate(-w / 2.0, -h / 2.0)
            .post_rotate(90.0 * f32::from(lage.drehung % 4))
            .post_scale(if lage.spiegeln { -s } else { s }, s)
            .post_translate(ziel.x + ziel.breite / 2.0, ziel.y + ziel.hoehe / 2.0);
        let malen = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        self.bild.draw_pixmap(0, 0, quelle, &malen, t, None);
        let (bb, bh) = (gw * s, gh * s);
        Some(Rechteck::neu(ziel.x + (ziel.breite - bb) / 2.0, ziel.y + (ziel.hoehe - bh) / 2.0, bb, bh))
    }

    /// Fläche füllen (mit Deckkraft aus `f[3]`).
    pub fn rechteck(&mut self, r: Rechteck, f: Farbe) {
        if let Some(r) = r.skia() {
            self.bild.fill_rect(r, &malfarbe(f), Transform::identity(), None);
        }
    }

    /// Fläche mit runden Ecken.
    pub fn rechteck_rund(&mut self, r: Rechteck, radius: f32, f: Farbe) {
        let rad = radius.min(r.breite / 2.0).min(r.hoehe / 2.0).max(0.0);
        let mut pb = PathBuilder::new();
        let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.breite, r.y + r.hoehe);
        pb.move_to(x0 + rad, y0);
        pb.line_to(x1 - rad, y0);
        pb.quad_to(x1, y0, x1, y0 + rad);
        pb.line_to(x1, y1 - rad);
        pb.quad_to(x1, y1, x1 - rad, y1);
        pb.line_to(x0 + rad, y1);
        pb.quad_to(x0, y1, x0, y1 - rad);
        pb.line_to(x0, y0 + rad);
        pb.quad_to(x0, y0, x0 + rad, y0);
        pb.close();
        if let Some(p) = pb.finish() {
            self.bild.fill_path(&p, &malfarbe(f), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Linienzug.
    pub fn linie(&mut self, punkte: &[(f32, f32)], breite: f32, f: Farbe) {
        let [(x, y), rest @ ..] = punkte else { return };
        let mut pb = PathBuilder::new();
        pb.move_to(*x, *y);
        for (x, y) in rest {
            pb.line_to(*x, *y);
        }
        let Some(p) = pb.finish() else { return };
        let strich = Stroke {
            width: breite,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Stroke::default()
        };
        self.bild.stroke_path(&p, &malfarbe(f), &strich, Transform::identity(), None);
    }

    /// Gefüllter Kreis.
    pub fn kreis(&mut self, x: f32, y: f32, radius: f32, f: Farbe) {
        if let Some(p) = PathBuilder::from_circle(x, y, radius) {
            self.bild.fill_path(&p, &malfarbe(f), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Breite eines Texts in Bildpunkten bei Schriftgröße `groesse` (Höhe in Bildpunkten).
    pub fn text_breite(text: &str, groesse: f32) -> f32 {
        let s = SCHRIFT.as_scaled(PxScale::from(groesse));
        let mut x = 0.0;
        let mut vorher = None;
        for c in text.chars() {
            let id = s.glyph_id(c);
            if let Some(v) = vorher {
                x += s.kern(v, id);
            }
            x += s.h_advance(id);
            vorher = Some(id);
        }
        x
    }

    /// Text mit der linken oberen Ecke bei (`x`, `y`) schreiben; liefert die Breite.
    pub fn text(&mut self, x: f32, y: f32, text: &str, groesse: f32, f: Farbe) -> f32 {
        let s = SCHRIFT.as_scaled(PxScale::from(groesse));
        let grundlinie = y + s.ascent();
        let (bw, bh) = (self.bild.width() as i32, self.bild.height() as i32);
        let daten = self.bild.data_mut();
        let mut lauf = x;
        let mut vorher = None;
        for c in text.chars() {
            let id = s.glyph_id(c);
            if let Some(v) = vorher {
                lauf += s.kern(v, id);
            }
            let glyphe = id.with_scale_and_position(s.scale(), point(lauf, grundlinie));
            lauf += s.h_advance(id);
            vorher = Some(id);
            let Some(umriss) = SCHRIFT.outline_glyph(glyphe) else { continue };
            let grenzen = umriss.px_bounds();
            umriss.draw(|gx, gy, deckung| {
                let px = grenzen.min.x as i32 + gx as i32;
                let py = grenzen.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= bw || py >= bh {
                    return;
                }
                let a = deckung.clamp(0.0, 1.0) * f32::from(f[3]) / 255.0;
                let i = (py as usize * bw as usize + px as usize) * 4;
                for k in 0..3 {
                    let alt = f32::from(daten[i + k]);
                    daten[i + k] = (f32::from(f[k]) * a + alt * (1.0 - a)).round() as u8;
                }
                let alt = f32::from(daten[i + 3]);
                daten[i + 3] = (255.0 * a + alt * (1.0 - a)).round() as u8;
            });
        }
        lauf - x
    }

    /// Text mit dunklem Schatten – auf wechselndem Videohintergrund lesbar.
    pub fn text_mit_schatten(&mut self, x: f32, y: f32, text: &str, groesse: f32, f: Farbe) -> f32 {
        let d = (groesse / 16.0).max(1.0);
        let schatten = [0, 0, 0, (u16::from(f[3]) * 3 / 4) as u8];
        for (dx, dy) in [(d, d), (-d, d), (d, -d), (-d, -d)] {
            self.text(x + dx, y + dy, text, groesse, schatten);
        }
        self.text(x, y, text, groesse, f)
    }

    /// Bereich verpixeln: Blöcke von `block` Bildpunkten nehmen ihre Durchschnittsfarbe an (Anonymisieren).
    pub fn verpixeln(&mut self, r: Rechteck, block: u32) {
        let block = block.max(2) as usize;
        let (bw, bh) = (self.bild.width() as usize, self.bild.height() as usize);
        let x0 = r.x.max(0.0).floor() as usize;
        let y0 = r.y.max(0.0).floor() as usize;
        let x1 = ((r.x + r.breite).ceil().max(0.0) as usize).min(bw);
        let y1 = ((r.y + r.hoehe).ceil().max(0.0) as usize).min(bh);
        let daten = self.bild.data_mut();
        for by in (y0..y1).step_by(block) {
            for bx in (x0..x1).step_by(block) {
                let (ex, ey) = ((bx + block).min(x1), (by + block).min(y1));
                let mut summe = [0u64; 4];
                for y in by..ey {
                    for x in bx..ex {
                        let i = (y * bw + x) * 4;
                        for k in 0..4 {
                            summe[k] += u64::from(daten[i + k]);
                        }
                    }
                }
                let n = ((ex - bx) * (ey - by)).max(1) as u64;
                let mittel = summe.map(|s| (s / n) as u8);
                for y in by..ey {
                    for x in bx..ex {
                        let i = (y * bw + x) * 4;
                        daten[i..i + 4].copy_from_slice(&mittel);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn punkt(l: &Leinwand, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * l.breite() + x) * 4) as usize;
        l.rgba()[i..i + 4].try_into().unwrap()
    }

    fn zweifarbig() -> Bild {
        // links rot, rechts blau, 4×2
        let mut px = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                px.extend_from_slice(if x < 2 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
            }
        }
        Bild { zeit_s: 0.0, breite: 4, hoehe: 2, rgba: Arc::new(px) }
    }

    #[test]
    fn groesse_gerade() {
        let l = Leinwand::neu(101, 1);
        assert_eq!((l.breite(), l.hoehe()), (102, 2));
        assert_eq!(punkt(&l, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn bild_einpassen_spiegeln_drehen() {
        let b = zweifarbig();
        let mut l = Leinwand::neu(80, 40);
        l.bild(&b, Rechteck::neu(0.0, 0.0, 80.0, 40.0), Lage::default());
        assert_eq!(punkt(&l, 5, 20), [255, 0, 0, 255]);
        assert_eq!(punkt(&l, 75, 20), [0, 0, 255, 255]);

        let mut l = Leinwand::neu(80, 40);
        l.bild(&b, Rechteck::neu(0.0, 0.0, 80.0, 40.0), Lage { spiegeln: true, drehung: 0 });
        assert_eq!(punkt(&l, 5, 20), [0, 0, 255, 255]);

        // um 90° gedreht: oben rot, unten blau, schmal in der Mitte (20 breit, 40 hoch), Ränder schwarz
        let mut l = Leinwand::neu(80, 40);
        let f = l.bild(&b, Rechteck::neu(0.0, 0.0, 80.0, 40.0), Lage { spiegeln: false, drehung: 1 });
        assert_eq!(f, Some(Rechteck::neu(30.0, 0.0, 20.0, 40.0)));
        assert_eq!(punkt(&l, 40, 3), [255, 0, 0, 255]);
        assert_eq!(punkt(&l, 40, 37), [0, 0, 255, 255]);
        assert_eq!(punkt(&l, 5, 20), [0, 0, 0, 255]);
    }

    #[test]
    fn text_zeichnet_und_misst() {
        let mut l = Leinwand::neu(200, 40);
        let w = l.text(4.0, 4.0, "88 km/h", 24.0, [255, 255, 255, 255]);
        assert!((w - Leinwand::text_breite("88 km/h", 24.0)).abs() < 0.01);
        assert!(w > 40.0 && w < 150.0, "{w}");
        let hell = (0..200).flat_map(|x| (0..40).map(move |y| (x, y))).filter(|&(x, y)| punkt(&l, x, y)[0] > 128);
        assert!(hell.count() > 30);
        assert_eq!(punkt(&l, 190, 35), [0, 0, 0, 255]);
    }

    #[test]
    fn verpixeln_mittelt() {
        let mut l = Leinwand::neu(8, 8);
        l.rechteck(Rechteck::neu(0.0, 0.0, 2.0, 4.0), [255, 255, 255, 255]);
        l.verpixeln(Rechteck::neu(0.0, 0.0, 4.0, 4.0), 4);
        // halb weiß, halb schwarz → grau, überall im Block gleich
        let p = punkt(&l, 3, 3);
        assert!((120..=135).contains(&p[0]), "{p:?}");
        assert_eq!(punkt(&l, 0, 0), p);
        // außerhalb unverändert
        assert_eq!(punkt(&l, 6, 6), [0, 0, 0, 255]);
    }

    #[test]
    fn halbdurchsichtige_flaeche() {
        let mut l = Leinwand::neu(4, 4);
        l.fuellen([200, 200, 200, 255]);
        l.rechteck(Rechteck::neu(0.0, 0.0, 4.0, 4.0), [0, 0, 0, 128]);
        let p = punkt(&l, 1, 1);
        assert!((95..=105).contains(&p[0]), "{p:?}");
        assert_eq!(p[3], 255);
        l.kreis(2.0, 2.0, 1.5, [255, 0, 0, 255]);
        l.linie(&[(0.0, 0.0), (4.0, 4.0)], 1.0, [0, 255, 0, 255]);
        l.rechteck_rund(Rechteck::neu(0.0, 0.0, 4.0, 4.0), 1.0, [0, 0, 255, 60]);
    }
}
