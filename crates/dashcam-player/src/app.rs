//! Hauptfenster: Bibliothek (links), Perspektiven (Mitte, frei verschiebbar), Karte/Telemetrie/Ereignisse (rechts),
//! Bedienung und Zeitleiste (unten).

use crate::wiedergabe::Wiedergabe;
use crate::zeitleiste::{BLAU, ORANGE, ROT};
use crate::{Start, karte, texte, zeitleiste};
use dc_heuristik::Rolle;
use dp_bibliothek::{Bibliothek, HudPunkt, Speicher};
use dp_l10n::{Sprache, Uebersetzer};
use egui::{Align2, Color32, FontId, Id, Rect, RichText, pos2, vec2};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    FrontGross,
    Raster,
    BildImBild,
}

enum Nachricht {
    Fortschritt(usize, usize),
    Fertig(Bibliothek),
}

pub struct App {
    tr: Uebersetzer,
    start: Start,
    beginn: Instant,
    bibliothek: Option<Bibliothek>,
    einlesen: Option<(Receiver<Nachricht>, (usize, usize))>,
    wiedergabe: Option<Wiedergabe>,
    layout: Layout,
    layout_stand: u32,
    tempo: f64,
    foto: Option<Arc<AtomicBool>>,
    meldung: Option<String>,
}

impl App {
    pub fn neu(cc: &eframe::CreationContext<'_>, start: Start) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let sprache = start.sprache.as_deref().and_then(Sprache::aus_kuerzel).unwrap_or_else(Sprache::system);
        let mut app = Self {
            tr: Uebersetzer::neu(sprache),
            start: start.clone(),
            beginn: Instant::now(),
            bibliothek: None,
            einlesen: None,
            wiedergabe: None,
            layout: match start.layout.as_deref() {
                Some("raster") => Layout::Raster,
                Some("bib") => Layout::BildImBild,
                _ => Layout::FrontGross,
            },
            layout_stand: 0,
            tempo: 1.0,
            foto: None,
            meldung: None,
        };
        if start.demo {
            app.bibliothek_setzen(dp_bibliothek::demo());
        } else if let Some(o) = start.ordner {
            app.ordner_einlesen(o, cc.egui_ctx.clone());
        }
        app
    }

    fn bibliothek_setzen(&mut self, b: Bibliothek) {
        self.wiedergabe = None;
        let leer = b.fahrten.is_empty();
        self.bibliothek = Some(b);
        if !leer {
            self.fahrt_waehlen(0);
        }
    }

    fn fahrt_waehlen(&mut self, i: usize) {
        let Some(b) = &self.bibliothek else { return };
        let mut w = Wiedergabe::neu(b, i);
        w.tempo(self.tempo);
        if let Some(z) = self.start.zeit {
            w.suchen(z);
        }
        if self.start.abspielen {
            w.umschalten();
        }
        self.wiedergabe = Some(w);
        self.layout_stand += 1;
    }

    fn ordner_einlesen(&mut self, ordner: PathBuf, ctx: egui::Context) {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let speicher =
                dirs::cache_dir().and_then(|d| Speicher::neu(d.join("dashcam-player").join("analysen")).ok());
            let tx2 = tx.clone();
            let ctx2 = ctx.clone();
            let b = dp_bibliothek::einlesen(&ordner, speicher.as_ref(), 300.0, &mut |n, m| {
                let _ = tx2.send(Nachricht::Fortschritt(n, m));
                ctx2.request_repaint();
            });
            let _ = tx.send(Nachricht::Fertig(b));
            ctx.request_repaint();
        });
        self.einlesen = Some((rx, (0, 0)));
    }

    fn einlesen_pruefen(&mut self) {
        let Some((rx, stand)) = &mut self.einlesen else { return };
        let mut fertig = None;
        while let Ok(n) = rx.try_recv() {
            match n {
                Nachricht::Fortschritt(a, b) => *stand = (a, b),
                Nachricht::Fertig(b) => fertig = Some(b),
            }
        }
        if let Some(b) = fertig {
            self.einlesen = None;
            self.bibliothek_setzen(b);
        }
    }

    fn bildschirmfoto(&mut self, ctx: &egui::Context) {
        let Some(ziel) = self.start.bildschirmfoto.clone() else { return };
        match &self.foto {
            None if self.beginn.elapsed().as_secs_f64() >= self.start.nach_sekunden && self.einlesen.is_none() => {
                let fertig = Arc::new(AtomicBool::new(false));
                let f2 = fertig.clone();
                ctx.request_screenshot(move |bild| {
                    if let Err(e) = png_speichern(&ziel, &bild) {
                        eprintln!("Bildschirmfoto: {e}");
                    }
                    f2.store(true, Ordering::SeqCst);
                });
                self.foto = Some(fertig);
            }
            Some(f) if f.load(Ordering::SeqCst) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
        ctx.request_repaint();
    }

    fn tasten(&mut self, ctx: &egui::Context) {
        let Some(w) = &mut self.wiedergabe else { return };
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let (leer, komma, punkt, links, rechts) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::Comma),
                i.key_pressed(egui::Key::Period),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
            )
        });
        if leer {
            w.umschalten();
        }
        if komma {
            w.bild(-1.0);
        }
        if punkt {
            w.bild(1.0);
        }
        if links || rechts {
            let t = w.zeit() + if rechts { 2.0 } else { -2.0 };
            w.suchen(t.max(0.0));
        }
    }
}

fn png_speichern(ziel: &std::path::Path, bild: &egui::ColorImage) -> Result<(), String> {
    let datei = std::fs::File::create(ziel).map_err(|e| format!("{}: {e}", ziel.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(datei), bild.width() as u32, bild.height() as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(bild.as_raw()).map_err(|e| e.to_string())
}

fn layout_name(tr: &Uebersetzer, l: Layout) -> String {
    match l {
        Layout::FrontGross => tr.t("Front groß").to_owned(),
        Layout::Raster => tr.t("Raster").to_owned(),
        Layout::BildImBild => tr.t("Bild im Bild").to_owned(),
    }
}

/// Lage der Perspektiven-Fenster je Layout.
fn layout_rects(layout: Layout, n: usize, flaeche: Rect) -> Vec<Rect> {
    let r = flaeche.shrink(6.0);
    let abstand = 6.0;
    match (layout, n) {
        (_, 0) => vec![],
        (Layout::FrontGross, 1) | (Layout::BildImBild, 1) => vec![r],
        (Layout::FrontGross, _) => {
            let b = r.width() * 0.66;
            let rest = n - 1;
            let h = (r.height() - abstand * (rest as f32 - 1.0)) / rest as f32;
            let mut v = vec![Rect::from_min_size(r.min, vec2(b - abstand, r.height()))];
            for i in 0..rest {
                v.push(Rect::from_min_size(
                    pos2(r.left() + b, r.top() + i as f32 * (h + abstand)),
                    vec2(r.width() - b, h),
                ));
            }
            v
        }
        (Layout::Raster, _) => {
            let spalten = (n as f32).sqrt().ceil() as usize;
            let zeilen = n.div_ceil(spalten);
            let (b, h) = (
                (r.width() - abstand * (spalten - 1) as f32) / spalten as f32,
                (r.height() - abstand * (zeilen - 1) as f32) / zeilen as f32,
            );
            (0..n)
                .map(|i| {
                    Rect::from_min_size(
                        pos2(
                            r.left() + (i % spalten) as f32 * (b + abstand),
                            r.top() + (i / spalten) as f32 * (h + abstand),
                        ),
                        vec2(b, h),
                    )
                })
                .collect()
        }
        (Layout::BildImBild, _) => {
            let klein = vec2(r.width() * 0.26, r.height() * 0.28);
            let ecken = [
                pos2(r.right() - klein.x - 10.0, r.top() + 10.0),
                pos2(r.left() + 10.0, r.top() + 10.0),
                pos2(r.right() - klein.x - 10.0, r.bottom() - klein.y - 10.0),
                pos2(r.left() + 10.0, r.bottom() - klein.y - 10.0),
            ];
            let mut v = vec![r];
            v.extend((0..n - 1).map(|i| Rect::from_min_size(ecken[i % 4], klein)));
            v
        }
    }
}

fn hud_bei(hud: &[HudPunkt], t: f64) -> Option<&HudPunkt> {
    let i = hud.partition_point(|h| h.t_s <= t);
    i.checked_sub(1).map(|j| &hud[j]).filter(|h| t - h.t_s < 1.5)
}

fn hud_zeichnen(ui: &egui::Ui, rect: Rect, h: &HudPunkt, tr: &Uebersetzer) {
    let p = ui.painter_at(rect);
    let kasten = Rect::from_min_size(
        pos2(rect.left() + 10.0, rect.bottom() - 58.0),
        vec2((rect.width() - 20.0).min(420.0), 48.0),
    );
    p.rect_filled(kasten, 10.0, Color32::from_black_alpha(190));
    let mut x = kasten.left() + 12.0;
    if let Some(v) = h.kmh {
        let g = p.text(
            pos2(x, kasten.center().y),
            Align2::LEFT_CENTER,
            tr.zahl(v, 0),
            FontId::proportional(28.0),
            Color32::WHITE,
        );
        x = g.right() + 4.0;
        let g = p.text(
            pos2(x, kasten.center().y + 6.0),
            Align2::LEFT_CENTER,
            "km/h",
            FontId::proportional(12.0),
            Color32::LIGHT_GRAY,
        );
        x = g.right() + 14.0;
    }
    let pfeil = |x: f32, links: bool, an: bool| {
        let c = if an { Color32::from_rgb(61, 220, 132) } else { Color32::from_rgb(57, 65, 75) };
        let y = kasten.center().y;
        let s = if links { -1.0 } else { 1.0 };
        p.add(egui::Shape::convex_polygon(
            vec![pos2(x + 9.0 + s * 9.0, y), pos2(x + 9.0 - s * 3.0, y - 9.0), pos2(x + 9.0 - s * 3.0, y + 9.0)],
            c,
            egui::Stroke::NONE,
        ));
    };
    if h.gang.is_some() {
        pfeil(x, true, h.blinker_links);
        pfeil(x + 22.0, false, h.blinker_rechts);
        x += 52.0;
    }
    let mut teile = Vec::new();
    if let Some(g) = &h.gang {
        teile.push(format!("{} {g}", tr.t("Gang")));
    }
    if let Some(l) = h.lenkwinkel {
        teile.push(format!("{} {}°", tr.t("Lenkung"), tr.zahl(l, 0)));
    }
    if h.bremse {
        teile.push(tr.t("Bremse").to_owned());
    }
    p.text(
        pos2(x, kasten.center().y),
        Align2::LEFT_CENTER,
        teile.join("  ·  "),
        FontId::proportional(13.0),
        Color32::LIGHT_GRAY,
    );
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.einlesen_pruefen();
        self.tasten(&ctx);
        if let Some(w) = &mut self.wiedergabe {
            w.aktualisieren(&ctx);
            if w.uhr.laeuft() {
                ctx.request_repaint();
            }
        }
        self.bildschirmfoto(&ctx);
        let tr = self.tr.clone();

        // ---- oben
        egui::Panel::top("oben").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("DashcamPlayer").strong().size(16.0).color(Color32::from_rgb(74, 163, 255)));
                ui.separator();
                if ui.button(tr.t("Ordner öffnen …")).clicked()
                    && let Some(o) = rfd::FileDialog::new().pick_folder()
                {
                    self.ordner_einlesen(o, ctx.clone());
                }
                if ui.button(tr.t("Demo")).clicked() {
                    self.bibliothek_setzen(dp_bibliothek::demo());
                }
                if let Some((_, (n, m))) = &self.einlesen {
                    ui.spinner();
                    ui.label(format!(
                        "{} {}",
                        tr.t("Lese ein …"),
                        tr.tf("{n} von {m} Dateien", &[("n", n.to_string()), ("m", m.to_string())])
                    ));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut s = self.tr.sprache;
                    egui::ComboBox::from_id_salt("sprache").selected_text(s.name()).show_ui(ui, |ui| {
                        for x in Sprache::ALLE {
                            ui.selectable_value(&mut s, x, x.name());
                        }
                    });
                    if s != self.tr.sprache {
                        self.tr = Uebersetzer::neu(s);
                    }
                    ui.label(tr.t("Sprache"));
                });
            });
        });

        // ---- links: Bibliothek
        let mut gewaehlt = None;
        egui::Panel::left("bibliothek").default_size(260.0).resizable(true).show(ui, |ui| {
            let n = self.bibliothek.as_ref().map_or(0, |b| b.fahrten.len());
            ui.heading(tr.t("Bibliothek"));
            ui.label(RichText::new(tr.tn("{n} Fahrt", "{n} Fahrten", n)).color(Color32::GRAY));
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                let Some(b) = &self.bibliothek else {
                    ui.label(tr.t("Keine Fahrten. Ordner mit Dashcam-Videos öffnen oder die Demo starten."));
                    return;
                };
                if b.fahrten.is_empty() {
                    ui.label(tr.t("Keine Fahrten. Ordner mit Dashcam-Videos öffnen oder die Demo starten."));
                }
                for (i, f) in b.fahrten.iter().enumerate() {
                    let aktiv = self.wiedergabe.as_ref().is_some_and(|w| w.fahrt == i);
                    let mut text = format!(
                        "{}\n{} · {}",
                        texte::uhrzeit(f.start_s),
                        tr.dauer(f.dauer_s),
                        tr.tn("{n} Perspektive", "{n} Perspektiven", f.spuren.len())
                    );
                    if f.gesichert() {
                        text.push_str(&format!(" · {}", tr.t("gesichert")));
                    }
                    if ui.selectable_label(aktiv, text).clicked() {
                        gewaehlt = Some(i);
                    }
                }
            });
        });
        if let Some(i) = gewaehlt {
            self.fahrt_waehlen(i);
        }

        let Some(bib) = &self.bibliothek else {
            egui::CentralPanel::default_margins().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label(tr.t("Keine Fahrten. Ordner mit Dashcam-Videos öffnen oder die Demo starten."))
                });
            });
            return;
        };
        let Some(w) = &mut self.wiedergabe else {
            egui::CentralPanel::default_margins().show(ui, |_| {});
            return;
        };
        let fahrt = &bib.fahrten[w.fahrt];
        let t = w.zeit();

        // ---- rechts: Karte, Telemetrie, Ereignisse
        let mut sprung = None;
        egui::Panel::right("seite").default_size(340.0).resizable(true).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading(tr.t("Strecke"));
                if let Some(z) = karte::zeichnen(ui, &fahrt.gps, t, tr.t("Keine GPS-Daten")) {
                    sprung = Some(z);
                }
                ui.add_space(8.0);
                ui.heading(tr.t("Telemetrie"));
                if let Some(h) = hud_bei(&fahrt.hud, t) {
                    egui::Grid::new("telemetrie").num_columns(2).show(ui, |ui| {
                        if let Some(v) = h.kmh {
                            ui.label(tr.t("Tempo"));
                            ui.label(format!("{} km/h", tr.zahl(v, 0)));
                            ui.end_row();
                        }
                        if let Some(g) = &h.gang {
                            ui.label(tr.t("Gang"));
                            ui.label(g);
                            ui.end_row();
                            ui.label(tr.t("Blinker"));
                            ui.label(match (h.blinker_links, h.blinker_rechts) {
                                (true, _) => "◀",
                                (_, true) => "▶",
                                _ => tr.t("aus"),
                            });
                            ui.end_row();
                            ui.label(tr.t("Bremse"));
                            ui.label(if h.bremse { tr.t("an") } else { tr.t("aus") });
                            ui.end_row();
                        }
                        if let Some(a) = &h.autopilot {
                            ui.label(tr.t("Autopilot"));
                            ui.label(tr.t(a));
                            ui.end_row();
                        }
                    });
                } else {
                    ui.label(RichText::new("–").color(Color32::GRAY));
                }
                ui.add_space(8.0);
                ui.heading(tr.t("Ereignisse"));
                if fahrt.ereignisse.is_empty() {
                    ui.label(RichText::new(tr.t("Keine Ereignisse")).color(Color32::GRAY));
                }
                for e in &fahrt.ereignisse {
                    let farbe = match e.art {
                        dp_bibliothek::FahrtEreignisArt::Gesichert(_) | dp_bibliothek::FahrtEreignisArt::Parkmodus => {
                            ORANGE
                        }
                        dp_bibliothek::FahrtEreignisArt::StarkesBremsen { .. } => ROT,
                        _ => Color32::WHITE,
                    };
                    let text = format!("{}  {}", tr.dauer(e.t_s), texte::ereignis(&tr, &e.art));
                    if ui.add(egui::Button::new(RichText::new(text).color(farbe)).frame(false)).clicked() {
                        sprung = Some((e.t_s - 3.0).max(0.0));
                    }
                }
            });
        });

        // ---- unten: Bedienung und Zeitleiste
        egui::Panel::bottom("unten").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("‹ 1").on_hover_text(tr.t("Ein Bild zurück")).clicked() {
                    w.bild(-1.0);
                }
                let spielt = w.uhr.laeuft();
                let knopf =
                    egui::Button::new(RichText::new(if spielt { tr.t("Pause") } else { tr.t("Abspielen") }).strong())
                        .fill(BLAU)
                        .min_size(vec2(96.0, 28.0));
                if ui.add(knopf).clicked() {
                    w.umschalten();
                }
                if ui.button("1 ›").on_hover_text(tr.t("Ein Bild vor")).clicked() {
                    w.bild(1.0);
                }
                ui.label(tr.t("Tempo"));
                egui::ComboBox::from_id_salt("tempo")
                    .selected_text(format!("{}×", tr.zahl(self.tempo, if self.tempo < 1.0 { 2 } else { 0 })))
                    .show_ui(ui, |ui| {
                        for x in [0.25, 0.5, 1.0, 2.0, 4.0, 16.0] {
                            if ui
                                .selectable_label(
                                    self.tempo == x,
                                    format!("{}×", tr.zahl(x, if x < 1.0 { 2 } else { 0 })),
                                )
                                .clicked()
                            {
                                self.tempo = x;
                                w.tempo(x);
                            }
                        }
                    });
                ui.separator();
                ui.label(RichText::new(texte::uhrzeit(fahrt.start_s + t)).strong());
                ui.label(
                    RichText::new(format!("{}  ·  {} / {}", tr.t("Kamerazeit"), tr.dauer(t), tr.dauer(fahrt.dauer_s)))
                        .color(Color32::GRAY),
                );
                ui.separator();
                ui.label(tr.t("Layout"));
                let vorher = self.layout;
                egui::ComboBox::from_id_salt("layout").selected_text(layout_name(&tr, self.layout)).show_ui(ui, |ui| {
                    for l in [Layout::FrontGross, Layout::Raster, Layout::BildImBild] {
                        ui.selectable_value(&mut self.layout, l, layout_name(&tr, l));
                    }
                });
                if self.layout != vorher {
                    self.layout_stand += 1;
                }
            });
            ui.add_space(4.0);
            if let Some(z) = zeitleiste::zeichnen(ui, fahrt, t) {
                sprung = Some(z);
            }
            ui.add_space(6.0);
        });
        if let Some(z) = sprung {
            w.suchen(z);
        }

        // ---- Mitte: Perspektiven
        egui::CentralPanel::default_margins().show(ui, |ui| {
            let flaeche = ui.max_rect();
            let rects = layout_rects(self.layout, w.perspektiven.len(), flaeche);
            for (i, (p, r)) in w.perspektiven.iter().zip(rects).enumerate() {
                let titel = texte::rolle(&tr, p.rolle);
                egui::Window::new(titel)
                    .id(Id::unique(("perspektive", i, self.layout_stand)))
                    .default_rect(r)
                    .constrain_to(flaeche)
                    .collapsible(false)
                    .resizable(true)
                    .show(&ctx, |ui| {
                        let platz = ui.available_size();
                        let (rect, _) = ui.allocate_exact_size(platz, egui::Sense::hover());
                        let painter = ui.painter_at(rect);
                        painter.rect_filled(rect, 4.0, Color32::BLACK);
                        match (&p.textur, &p.strom) {
                            (Some(tx), _) => {
                                let mut b = rect.width();
                                let mut h = b / p.seitenverhaeltnis;
                                if h > rect.height() {
                                    h = rect.height();
                                    b = h * p.seitenverhaeltnis;
                                }
                                let bild = Rect::from_center_size(rect.center(), vec2(b, h));
                                painter.image(
                                    tx.id(),
                                    bild,
                                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                                if p.rolle == Rolle::Front
                                    && let Some(h) = hud_bei(&fahrt.hud, t)
                                {
                                    hud_zeichnen(ui, bild, h, &tr);
                                }
                            }
                            (None, Err(e)) => {
                                painter.text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    format!("{}: {e}", tr.t("Fehler")),
                                    FontId::proportional(13.0),
                                    ROT,
                                );
                            }
                            (None, Ok(_)) => {
                                painter.text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    "…",
                                    FontId::proportional(20.0),
                                    Color32::GRAY,
                                );
                            }
                        }
                    });
            }
        });
        if let Some(m) = &self.meldung {
            egui::Window::new(tr.t("Fehler")).show(&ctx, |ui| ui.label(m));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_liegen_in_der_flaeche() {
        let f = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
        for l in [Layout::FrontGross, Layout::Raster, Layout::BildImBild] {
            for n in 1..=6 {
                let r = layout_rects(l, n, f);
                assert_eq!(r.len(), n);
                assert!(r.iter().all(|x| f.contains_rect(*x)), "{l:?} {n}");
            }
        }
    }
}

#[cfg(test)]
mod uebersetzung {
    /// Jeder Text, der im Player über `t("…")`/`tf("…")` übersetzt wird, braucht einen Eintrag in `en.po`.
    #[test]
    fn alle_texte_im_englischen_katalog() {
        let katalog = dp_l10n::po_lesen(include_str!("../../dp-l10n/po/en.po"));
        let quellen =
            [include_str!("app.rs"), include_str!("texte.rs"), include_str!("karte.rs"), include_str!("zeitleiste.rs")];
        let mut fehlend = Vec::new();
        for q in quellen {
            let mut texte = Vec::new();
            for muster in ["tr.t(\"", "tr.tf(\"", "tr.tn(\""] {
                for teil in q.split(muster).skip(1) {
                    let Some(ende) = teil.find('"') else { continue };
                    texte.push(&teil[..ende]);
                    // `tn` hat zwei Formen: ("{n} Fahrt", "{n} Fahrten", n)
                    if muster == "tr.tn(\""
                        && let Some(rest) = teil[ende..].strip_prefix("\", \"")
                        && let Some(e2) = rest.find('"')
                    {
                        texte.push(&rest[..e2]);
                    }
                }
            }
            for text in texte {
                if !text.is_empty() && !katalog.contains_key(text) && !fehlend.contains(&text) {
                    fehlend.push(text);
                }
            }
        }
        assert!(fehlend.is_empty(), "fehlt in en.po: {fehlend:?}");
    }
}
