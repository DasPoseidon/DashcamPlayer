//! Streckenkarte: Linie nach Tempo gefärbt, Marker an der aktuellen Position, Klick springt dorthin.
//! Darunter auf Wunsch Kartenkacheln (OpenStreetMap) – erst nach Zustimmung (Lastenheft L-0.4). Verschieben mit
//! der Maus, Zoomen mit dem Mausrad, „Folgen“ hält die aktuelle Position in der Mitte.

use dp_bibliothek::GpsPunkt;
#[cfg(feature = "online-karte")]
use dp_kacheln::Lader;
use dp_kacheln::{Antwort, KACHEL_PX, Kachel, Quelle, geo, welt};
use dp_l10n::Uebersetzer;
use egui::{Color32, Pos2, Rect, Sense, Stroke, TextureHandle, pos2, vec2};
use std::collections::{HashMap, HashSet};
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

/// Mit Online-Karte gebaut?
pub const ONLINE: bool = cfg!(feature = "online-karte");

/// Kennung der Anwendung für den Kachelserver (keine persönlichen Daten).
#[cfg(feature = "online-karte")]
const USER_AGENT: &str =
    concat!("DashcamPlayer/", env!("CARGO_PKG_VERSION"), " (+https://github.com/DasPoseidon/DashcamPlayer)");
const MAX_TEXTUREN: usize = 400;

/// Ohne Online-Karte (z. B. Android vorerst): ein Lader, der nie etwas liefert.
#[cfg(not(feature = "online-karte"))]
struct Lader;

#[cfg(not(feature = "online-karte"))]
impl Lader {
    fn anfragen(&self, _: Kachel) {}
    fn ausduennen(&self, _: &HashSet<Kachel>) {}
    fn abholen(&self) -> Vec<Antwort> {
        Vec::new()
    }
}

/// Geladene Kacheln und der Lader.
struct Kacheln {
    lader: Lader,
    quelle: Quelle,
    texturen: HashMap<Kachel, (TextureHandle, u64)>,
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
    /// Für welche Spur die Ansicht zuletzt eingepasst wurde.
    eingepasst: Option<(usize, u64)>,
    kacheln: Option<Kacheln>,
    bild: u64,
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
            eingepasst: None,
            kacheln: None,
            bild: 0,
        }
    }

    /// Kacheln laden (nur nach Zustimmung) oder abschalten.
    pub fn online(&mut self, an: bool, ctx: &egui::Context) {
        #[cfg(not(feature = "online-karte"))]
        let _ = ctx;
        match (an && ONLINE, self.kacheln.is_some()) {
            #[cfg(feature = "online-karte")]
            (true, false) => {
                let speicher = dirs::cache_dir().map(|d| d.join("dashcam-player").join("kacheln"));
                let ctx = ctx.clone();
                let quelle = Quelle::openstreetmap();
                self.kacheln = Some(Kacheln {
                    lader: Lader::neu(quelle.clone(), speicher, USER_AGENT, move || ctx.request_repaint()),
                    quelle,
                    texturen: HashMap::new(),
                    fehler: 0,
                });
            }
            (false, true) => self.kacheln = None,
            _ => {}
        }
    }

    fn einpassen(&mut self, gps: &[GpsPunkt], groesse: egui::Vec2) {
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for g in gps {
            let (x, y) = welt(g.lat, g.lon, 0.0);
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
        }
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
        let groesse = vec2(ui.available_width(), (ui.available_width() * 0.75).clamp(180.0, 320.0));
        let (rect, antwort) = ui.allocate_exact_size(groesse, Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 8.0, Color32::from_rgb(22, 27, 34));
        if gps.len() < 2 {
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
        if self.eingepasst != Some(kennung) {
            self.einpassen(gps, rect.size());
            self.eingepasst = Some(kennung);
            self.folgen = false;
        }
        // Bedienung
        if antwort.dragged() {
            let d = antwort.drag_delta();
            self.mitte.0 -= f64::from(d.x);
            self.mitte.1 -= f64::from(d.y);
            self.folgen = false;
        }
        if antwort.hovered() {
            let rad = ui.input(|i| i.smooth_scroll_delta.y);
            if rad != 0.0
                && let Some(m) = antwort.hover_pos()
            {
                let um = (f64::from(m.x - rect.center().x), f64::from(m.y - rect.center().y));
                self.zoomen(um, f64::from(rad) / 200.0);
            }
        }
        if self.folgen
            && let Some((la, lo)) = position(gps, t)
        {
            self.mitte = welt(la, lo, self.zoom);
        }
        let mitte = rect.center();
        let (zoom, m) = (self.zoom, self.mitte);
        let bildschirm = |lat: f64, lon: f64| {
            let (x, y) = welt(lat, lon, zoom);
            pos2(mitte.x + (x - m.0) as f32, mitte.y + (y - m.1) as f32)
        };

        // Kacheln
        if let Some(k) = &mut self.kacheln {
            k.einsammeln(ui.ctx(), self.bild);
            k.zeichnen(&p, rect, zoom, m, self.bild);
        }

        // Strecke und Position
        for w in gps.windows(2) {
            p.line_segment(
                [bildschirm(w[0].lat, w[0].lon), bildschirm(w[1].lat, w[1].lon)],
                Stroke::new(4.0, farbe(w[0].kmh)),
            );
        }
        if let Some((la, lo, r)) = self.abfrage {
            let m_je_px = 156_543.033_92 * la.to_radians().cos() / 2f64.powf(zoom);
            let ort = bildschirm(la, lo);
            p.circle(
                ort,
                (r / m_je_px) as f32,
                Color32::from_rgba_unmultiplied(255, 213, 79, 40),
                Stroke::new(2.0, Color32::from_rgb(255, 213, 79)),
            );
            p.circle_filled(ort, 3.0, Color32::from_rgb(255, 213, 79));
        }
        if let Some((la, lo)) = position(gps, t) {
            p.circle(bildschirm(la, lo), 7.0, Color32::from_rgb(0, 118, 222), Stroke::new(2.5, Color32::WHITE));
        }

        // Knöpfe und Hinweise über der Karte
        // Eigene Kind-Ebene: `put` verschiebt sonst den Layout-Cursor der Seitenleiste.
        let mut ebene = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let ui = &mut ebene;
        let knopf = |ui: &mut egui::Ui, r: Rect, text: &str, hinweis: &str, an: bool| {
            ui.put(r, egui::Button::new(text).fill(Color32::from_black_alpha(170)).selected(an))
                .on_hover_text(hinweis)
                .clicked()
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
        let folgen_r = Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + 6.0), vec2(70.0, 24.0));
        if knopf(ui, folgen_r, tr.t("Folgen"), tr.t("Aktuelle Position in der Mitte halten"), self.folgen) {
            self.folgen = !self.folgen;
        }
        match &self.kacheln {
            Some(k) => {
                let text = p.layout_no_wrap(
                    k.quelle.namensnennung.clone(),
                    egui::FontId::proportional(10.0),
                    Color32::from_gray(30),
                );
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

        if antwort.clicked()
            && let Some(z) = antwort.interact_pointer_pos()
        {
            aktion.sprung = gps
                .iter()
                .min_by(|a, b| bildschirm(a.lat, a.lon).distance(z).total_cmp(&bildschirm(b.lat, b.lon).distance(z)))
                .filter(|g| bildschirm(g.lat, g.lon).distance(z) < 30.0)
                .map(|g| g.t_s);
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
        });
        aktion
    }
}

impl Kacheln {
    fn einsammeln(&mut self, ctx: &egui::Context, bild: u64) {
        for a in self.lader.abholen() {
            match a {
                Antwort::Fertig(b) => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([b.breite as usize, b.hoehe as usize], &b.rgba);
                    let k = b.kachel;
                    let tex =
                        ctx.load_texture(format!("kachel-{}-{}-{}", k.z, k.x, k.y), img, egui::TextureOptions::LINEAR);
                    self.texturen.insert(k, (tex, bild));
                }
                Antwort::Fehler(..) => self.fehler += 1,
            }
        }
        if self.texturen.len() > MAX_TEXTUREN {
            let mut alle: Vec<(Kachel, u64)> = self.texturen.iter().map(|(k, (_, b))| (*k, *b)).collect();
            alle.sort_by_key(|(_, b)| *b);
            for (k, _) in alle.iter().take(self.texturen.len() - MAX_TEXTUREN) {
                self.texturen.remove(k);
            }
        }
    }

    fn zeichnen(&mut self, p: &egui::Painter, rect: Rect, zoom: f64, mitte: (f64, f64), bild: u64) {
        let z = zoom.floor().clamp(0.0, f64::from(dp_kacheln::MAX_ZOOM)) as u8;
        let skala = 2f64.powf(zoom - f64::from(z));
        let kante = KACHEL_PX * skala;
        let n = 1i64 << z;
        // Weltpixel (Stufe z) der linken oberen Ecke
        let lo =
            ((mitte.0 - f64::from(rect.width()) / 2.0) / skala, (mitte.1 - f64::from(rect.height()) / 2.0) / skala);
        let ru =
            ((mitte.0 + f64::from(rect.width()) / 2.0) / skala, (mitte.1 + f64::from(rect.height()) / 2.0) / skala);
        let mut sichtbar = HashSet::new();
        for ty in (lo.1 / KACHEL_PX).floor() as i64..=(ru.1 / KACHEL_PX).floor() as i64 {
            if !(0..n).contains(&ty) {
                continue;
            }
            for tx in (lo.0 / KACHEL_PX).floor() as i64..=(ru.0 / KACHEL_PX).floor() as i64 {
                let k = Kachel { z, x: tx.rem_euclid(n) as u32, y: ty as u32 };
                let min = pos2(
                    rect.center().x + (tx as f64 * kante - mitte.0) as f32,
                    rect.center().y + (ty as f64 * kante - mitte.1) as f32,
                );
                let ziel = Rect::from_min_size(min, vec2(kante as f32, kante as f32));
                sichtbar.insert(k);
                if let Some((tex, b)) = self.texturen.get_mut(&k) {
                    *b = bild;
                    p.image(tex.id(), ziel, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                } else {
                    self.lader.anfragen(k);
                    // Solange gröbere Kachel strecken
                    if let Some(e) = k.eltern()
                        && let Some((tex, b)) = self.texturen.get_mut(&e)
                    {
                        *b = bild;
                        let (ux, uy) = ((k.x % 2) as f32 * 0.5, (k.y % 2) as f32 * 0.5);
                        p.image(tex.id(), ziel, Rect::from_min_size(pos2(ux, uy), vec2(0.5, 0.5)), Color32::WHITE);
                    }
                }
            }
        }
        self.lader.ausduennen(&sichtbar);
        // Kacheln etwas abdunkeln, damit die Strecke hervortritt
        p.rect_filled(rect, 0.0, Color32::from_black_alpha(60));
    }
}

/// Breite/Länge unter einem Bildschirmpunkt.
pub fn unter(rect: Rect, zoom: f64, mitte: (f64, f64), punkt: Pos2) -> (f64, f64) {
    geo(mitte.0 + f64::from(punkt.x - rect.center().x), mitte.1 + f64::from(punkt.y - rect.center().y), zoom)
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
