//! Einstellungsfenster (Aufbau nach dem Mockup): Bereiche links, rechts Gruppen mit Schaltern und kurzer Erklärung.
//! Derselbe Aufbau dient als Einrichtungsassistent – beim ersten Start durch alle Bereiche, nach einem Update durch
//! die Bereiche mit neuen Einstellungen ([`ASSISTENT_STAND`]).

use super::*;

/// Stand der Einstellungen für den Assistenten: erhöhen, wenn neue Einstellungen dazukommen, und bei den
/// betroffenen Bereichen in [`Bereich::seit`] eintragen.
pub const ASSISTENT_STAND: u32 = 6;

/// Bereiche des Einstellungsfensters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bereich {
    Automatiken,
    Darstellung,
    Wiedergabe,
    Bibliothek,
    Speicherkarte,
    Ereignisse,
    KarteNetz,
    Texterkennung,
    Ueber,
}

impl Bereich {
    pub const ALLE: [Bereich; 9] = [
        Bereich::Automatiken,
        Bereich::Darstellung,
        Bereich::Wiedergabe,
        Bereich::Bibliothek,
        Bereich::Speicherkarte,
        Bereich::Ereignisse,
        Bereich::KarteNetz,
        Bereich::Texterkennung,
        Bereich::Ueber,
    ];

    /// Bereich zu einer Kennung für `--fenster einstellungen:KENNUNG` (unbekannt: Automatiken).
    pub fn aus_kennung(k: &str) -> Bereich {
        match k {
            "darstellung" | "sprache" => Bereich::Darstellung,
            "wiedergabe" => Bereich::Wiedergabe,
            "bibliothek" | "ablage" => Bereich::Bibliothek,
            "speicherkarte" => Bereich::Speicherkarte,
            "ereignisse" | "fahrten" => Bereich::Ereignisse,
            "karte" | "netz" => Bereich::KarteNetz,
            "ocr" | "texterkennung" => Bereich::Texterkennung,
            "ueber" => Bereich::Ueber,
            _ => Bereich::Automatiken,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Bereich::Automatiken => "Automatiken",
            Bereich::Darstellung => "Sprache & Darstellung",
            Bereich::Wiedergabe => "Wiedergabe",
            Bereich::Bibliothek => "Bibliothek & Ablage",
            Bereich::Speicherkarte => "Speicherkarte",
            Bereich::Ereignisse => "Fahrten & Ereignisse",
            Bereich::KarteNetz => "Karte & Netz",
            Bereich::Texterkennung => "Texterkennung (OCR)",
            Bereich::Ueber => "Über",
        }
    }

    fn einleitung(self) -> &'static str {
        match self {
            Bereich::Automatiken => {
                "Alles, was der Player ohne deinen Klick tut, lässt sich hier einzeln abschalten. Laufende Automatiken zeigt die Statusleiste; dort lassen sie sich auch pausieren."
            }
            Bereich::Darstellung => {
                "Sprache, helles oder dunkles Erscheinungsbild und Einheiten – unabhängig voneinander."
            }
            Bereich::Wiedergabe => "Wie Videos dekodiert und die Perspektiven angeordnet werden.",
            Bereich::Bibliothek => {
                "Wo deine Aufnahmen liegen und wie sie von „Ungesichtet“ über „Clips“ nach „Eingesendet“ wandern."
            }
            Bereich::Speicherkarte => {
                "Was beim Import von der Speicherkarte geschieht. Auf die Karte geschrieben wird nur, was du hier ausdrücklich erlaubst."
            }
            Bereich::Ereignisse => "Wann Aufnahmen zu einer Fahrt gehören und ab welcher Stärke Ereignisse erscheinen.",
            Bereich::KarteNetz => {
                "Karten und Daten aus dem Netz – nur nach deiner Zustimmung. Ohne Netz hilft die Offline-Karte."
            }
            Bereich::Texterkennung => {
                "Manche Kameras zeigen Tempo und Position nur im Bild. Die Texterkennung liest sie daraus, wenn die Datei keine Daten enthält."
            }
            Bereich::Ueber => "Wo der Player seine Daten ablegt.",
        }
    }

    /// Stand, mit dem der Bereich zuletzt neue Einstellungen bekam (für den Assistenten).
    /// Beispiel für Stand 2: `Bereich::Wiedergabe => 2, _ => 1`.
    fn seit(self) -> u32 {
        match self {
            // Ton bei anderem Tempo (2), Auflösung der Wiedergabe (4)
            Bereich::Wiedergabe => 6,
            // Fahrten mit Aufnahmen von Karte bzw. Bibliothek ergänzen
            Bereich::Automatiken => 3,
            // Begleitdateien neben die Clips der Bibliothek (Opt-in)
            Bereich::Bibliothek => 5,
            _ => 1,
        }
    }

    /// Bereiche, durch die der Assistent bei Stand `stand` führt (beim ersten Start alle außer „Über“).
    /// Sprache & Darstellung zuerst: wer die Sprache wechselt, liest den Rest schon in der neuen.
    pub fn neu_seit(stand: u32) -> Vec<Bereich> {
        let mut v: Vec<Bereich> =
            Bereich::ALLE.into_iter().filter(|b| *b != Bereich::Ueber && b.seit() > stand).collect();
        v.sort_by_key(|b| *b != Bereich::Darstellung);
        v
    }
}

/// Zustand des Assistenten: die Bereiche der Reihe nach und der jetzige.
#[derive(Debug, Clone)]
pub struct Assistent {
    pub schritte: Vec<Bereich>,
    pub schritt: usize,
    /// Erster Start (sonst: nach einem Update).
    pub erster_start: bool,
}

/// Schalter wie auf Mobilgeräten (Spur mit Knopf).
fn schalter_knopf(ui: &mut egui::Ui, an: &mut bool) -> egui::Response {
    let groesse = ui.spacing().interact_size.y * vec2(1.9, 1.0);
    let (rect, mut antwort) = ui.allocate_exact_size(groesse, egui::Sense::click());
    if antwort.clicked() {
        *an = !*an;
        antwort.mark_changed();
    }
    antwort.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *an, ""));
    if ui.is_rect_visible(rect) {
        let wie_an = ui.ctx().animate_bool_responsive(antwort.id, *an);
        let v = ui.style().interact_selectable(&antwort, *an);
        let r = rect.height() / 2.0;
        let spur = if *an { ui.visuals().selection.bg_fill } else { ui.visuals().widgets.inactive.bg_fill };
        ui.painter().rect(rect, r, spur, v.bg_stroke, egui::StrokeKind::Inside);
        let x = egui::lerp((rect.left() + r)..=(rect.right() - r), wie_an);
        ui.painter().circle(pos2(x, rect.center().y), 0.75 * r, Color32::WHITE, egui::Stroke::NONE);
    }
    antwort
}

/// Eine Einstellung zum Ein- und Ausschalten: Schalter, Titel und darunter die Erklärung.
fn schalter(ui: &mut egui::Ui, an: &mut bool, titel: &str, text: &str) -> bool {
    let mut geaendert = false;
    ui.horizontal_top(|ui| {
        geaendert |= schalter_knopf(ui, an).changed();
        ui.vertical(|ui| {
            if ui.add(egui::Label::new(RichText::new(titel).strong()).sense(egui::Sense::click())).clicked() {
                *an = !*an;
                geaendert = true;
            }
            if !text.is_empty() {
                ui.label(RichText::new(text).weak().size(12.0));
            }
        });
    });
    ui.add_space(6.0);
    geaendert
}

/// Gruppe als Karte mit Überschrift.
fn gruppe(ui: &mut egui::Ui, titel: &str, inhalt: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style()).fill(ui.visuals().faint_bg_color).corner_radius(8.0).inner_margin(12.0).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(titel).strong().size(15.0));
            ui.add_space(6.0);
            inhalt(ui);
        },
    );
    ui.add_space(10.0);
}

/// Hinweis unter einer Einstellung.
fn hinweis(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).weak().size(12.0));
}

impl App {
    pub(super) fn fenster_einstellungen(&mut self, ctx: &egui::Context) {
        if !self.einstellungen_offen && self.assistent.is_none() {
            return;
        }
        let tr = self.tr.clone();
        let vorher = self.einstellungen.clone();
        let mut offen = true;
        let platz = ctx.content_rect();
        let groesse = vec2((platz.width() * 0.8).clamp(320.0, 1100.0), (platz.height() * 0.85).clamp(300.0, 820.0));
        let schmal = groesse.x < 640.0;
        let mut aktion = Aktion::default();
        let titel = if self.assistent.is_some() { tr.t("Einrichtung") } else { tr.t("Einstellungen") };
        egui::Window::new(titel)
            .open(&mut offen)
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(platz.center())
            .collapsible(false)
            .fixed_size(groesse)
            .show(ctx, |ui| {
                let unten = if self.assistent.is_some() { 44.0 } else { 0.0 };
                let hoehe = (ui.available_height().max(groesse.y) - unten).max(200.0);
                ui.horizontal_top(|ui| {
                    // Bereiche (im Assistenten: die Schritte)
                    if !schmal {
                        ui.vertical(|ui| {
                            ui.set_width(200.0);
                            self.einstellungen_navigation(ui, &tr);
                        });
                        ui.separator();
                    }
                    ui.vertical(|ui| {
                        if schmal {
                            self.einstellungen_auswahl(ui, &tr);
                            ui.separator();
                        }
                        let bereich = self.einstellungen_bereich_jetzt();
                        egui::ScrollArea::vertical()
                            .id_salt(("einstellungen_seite", bereich as u8))
                            .max_height(hoehe)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if let Some(a) = &self.assistent
                                    && a.erster_start
                                    && a.schritt == 0
                                {
                                    ui.heading(tr.t("Willkommen beim DashcamPlayer"));
                                    ui.label(tr.t("Der Assistent geht einmal mit dir durch die Einstellungen. Alles lässt sich später unter „Einstellungen“ ändern."));
                                    ui.add_space(10.0);
                                } else if self.assistent.as_ref().is_some_and(|a| !a.erster_start && a.schritt == 0) {
                                    ui.heading(tr.t("Neue Einstellungen"));
                                    ui.label(tr.t("Seit dem letzten Start sind Einstellungen dazugekommen. Der Assistent zeigt die Bereiche, in denen sich etwas geändert hat."));
                                    ui.add_space(10.0);
                                }
                                ui.heading(tr.t(bereich.name()));
                                ui.label(RichText::new(tr.t(bereich.einleitung())).weak());
                                ui.add_space(10.0);
                                self.einstellungen_seite(ui, &tr, bereich, &mut aktion);
                            });
                    });
                });
                if self.assistent.is_some() {
                    ui.separator();
                    self.assistent_leiste(ui, &tr);
                }
            });
        if self.assistent.is_some() && !offen {
            // Schließen = später: beim nächsten Start wieder
            self.assistent = None;
        } else if self.assistent.is_none() {
            self.einstellungen_offen = offen;
        }
        #[cfg(feature = "ffmpeg")]
        if let Some(alle) = aktion.proxies {
            self.proxies_starten(alle, false, ctx);
        }
        if aktion.proxies_loeschen
            && let Some(o) = crate::proxies::ordner()
        {
            if let Err(e) = crate::proxies::loeschen(&o) {
                self.meldung = Some(format!("{}: {e}", o.display()));
            }
            self.proxy_belegt = None;
            if let (Some(w), Some(b)) = (&mut self.wiedergabe, &self.bibliothek) {
                w.proxies_auffrischen(b, Some(&o));
            }
        }
        if let Some(s) = aktion.sprache
            && s != self.tr.sprache
        {
            self.tr = Uebersetzer::neu(s);
            self.einstellungen.sprache = Some(s.kuerzel().to_owned());
        }
        if !self.einstellungen_offen {
            self.proxy_belegt = None;
        }
        if self.einstellungen.erscheinungsbild != vorher.erscheinungsbild {
            self.thema_lauf = self.einstellungen.erscheinungsbild;
            if self.thema_lauf == crate::farben::Erscheinungsbild::System && self.systemthema.dunkel().is_none() {
                self.systemthema = crate::systemthema::Systemthema::starten(ctx);
            }
        }
        self.karte_quelle(ctx);
        if self.einstellungen != vorher {
            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
        }
        // anderer Ordner-Ablauf: die Bibliothek neu einlesen (Ordner dazu oder weg, einzeln oder nicht)
        let e = &self.einstellungen;
        if self.ist_bibliothek && (e.ablauf != vorher.ablauf || e.zuschnitt_ziel != vorher.zuschnitt_ziel) {
            self.neu_einlesen = true;
        }
        if e.bibliotheksordner != vorher.bibliotheksordner
            && !e.bibliotheksordner.is_empty()
            && self.assistent.is_none()
        {
            // erster Bibliotheksordner im Assistenten: nach dem Abschluss einlesen
            self.neu_einlesen |= self.ist_bibliothek;
        }
    }

    /// Bereich, der gerade gezeigt wird (im Assistenten der Schritt).
    fn einstellungen_bereich_jetzt(&self) -> Bereich {
        match &self.assistent {
            Some(a) => a.schritte.get(a.schritt).copied().unwrap_or(Bereich::Automatiken),
            None => self.einstellungen_bereich,
        }
    }

    /// Schmale Ansicht: Bereich als Auswahlliste (im Assistenten nur der Schritt).
    fn einstellungen_auswahl(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        if let Some(a) = &self.assistent {
            let text = tr
                .tf("Schritt {n} von {m}", &[("n", (a.schritt + 1).to_string()), ("m", a.schritte.len().to_string())]);
            ui.label(RichText::new(text).weak());
            return;
        }
        let mut b = self.einstellungen_bereich;
        egui::ComboBox::from_id_salt("einstellungen_bereich")
            .selected_text(tr.t(b.name()))
            .width(ui.available_width() - 8.0)
            .show_ui(ui, |ui| {
                for x in Bereich::ALLE {
                    ui.selectable_value(&mut b, x, tr.t(x.name()));
                }
            });
        self.einstellungen_bereich = b;
    }

    fn einstellungen_navigation(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        if let Some(a) = &mut self.assistent {
            ui.label(
                RichText::new(tr.tf(
                    "Schritt {n} von {m}",
                    &[("n", (a.schritt + 1).to_string()), ("m", a.schritte.len().to_string())],
                ))
                .weak(),
            );
            ui.add_space(4.0);
            for (i, b) in a.schritte.clone().into_iter().enumerate() {
                let text = RichText::new(tr.t(b.name())).size(14.0);
                if ui
                    .add(egui::Button::selectable(i == a.schritt, text).min_size(vec2(ui.available_width(), 28.0)))
                    .clicked()
                {
                    a.schritt = i;
                }
            }
            return;
        }
        for b in Bereich::ALLE {
            let text = RichText::new(tr.t(b.name())).size(14.0);
            if ui
                .add(
                    egui::Button::selectable(self.einstellungen_bereich == b, text)
                        .min_size(vec2(ui.available_width(), 28.0)),
                )
                .clicked()
            {
                self.einstellungen_bereich = b;
            }
        }
        ui.add_space(12.0);
        if ui
            .small_button(tr.t("Assistent starten"))
            .on_hover_text(tr.t("Noch einmal Schritt für Schritt durch alle Bereiche"))
            .clicked()
        {
            self.assistent = Some(Assistent { schritte: Bereich::neu_seit(0), schritt: 0, erster_start: false });
        }
    }

    /// Knöpfe unten im Assistenten.
    fn assistent_leiste(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        let Some(a) = &mut self.assistent else { return };
        let letzter = a.schritt + 1 >= a.schritte.len();
        let mut fertig = false;
        ui.horizontal(|ui| {
            if ui.add_enabled(a.schritt > 0, egui::Button::new(tr.t("Zurück"))).clicked() {
                a.schritt -= 1;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let weiter = if letzter { tr.t("Fertig") } else { tr.t("Weiter") };
                if ui.add(egui::Button::new(RichText::new(weiter).strong()).min_size(vec2(110.0, 30.0))).clicked() {
                    if letzter {
                        fertig = true;
                    } else {
                        a.schritt += 1;
                    }
                }
                if !letzter
                    && ui
                        .button(tr.t("Rest überspringen"))
                        .on_hover_text(tr.t("Die übrigen Bereiche behalten ihre Standardwerte"))
                        .clicked()
                {
                    fertig = true;
                }
            });
        });
        if fertig {
            self.assistent = None;
            self.einstellungen.assistent_stand = ASSISTENT_STAND;
            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
            if !self.bibliotheks_ordner().is_empty() && self.bibliothek.is_none() {
                self.neu_einlesen = false;
                self.bibliothek_einlesen(ui.ctx().clone(), false);
            }
        }
    }

    fn einstellungen_seite(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer, bereich: Bereich, aktion: &mut Aktion) {
        match bereich {
            Bereich::Automatiken => self.seite_automatiken(ui, tr),
            Bereich::Darstellung => self.seite_darstellung(ui, tr, aktion),
            Bereich::Wiedergabe => self.seite_wiedergabe(ui, tr, aktion),
            Bereich::Bibliothek => self.seite_bibliothek(ui, tr),
            Bereich::Speicherkarte => self.seite_speicherkarte(ui, tr),
            Bereich::Ereignisse => self.seite_ereignisse(ui, tr),
            Bereich::KarteNetz => self.seite_karte(ui, tr),
            Bereich::Texterkennung => self.seite_ocr(ui, tr),
            Bereich::Ueber => self.seite_ueber(ui, tr),
        }
    }

    fn seite_automatiken(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        let e = &mut self.einstellungen;
        let a = &mut e.automatik;
        gruppe(ui, tr.t("Einlesen"), |ui| {
            schalter(
                ui,
                &mut a.letzten_ordner_oeffnen,
                tr.t("Beim Start den zuletzt geöffneten Ordner einlesen"),
                tr.t("Bzw. die Bibliothek, wenn Bibliotheksordner festgelegt sind."),
            );
            schalter(
                ui,
                &mut a.ordner_beobachten,
                tr.t("Bibliotheksordner beobachten und neue Dateien einlesen"),
                tr.t("Prüft die Ordner regelmäßig auf neue oder geänderte Dateien."),
            );
            schalter(
                ui,
                &mut a.zwischenspeicher,
                tr.t("Ergebnisse des Einlesens zwischenspeichern"),
                tr.t("Jede Datei wird nur einmal ausgewertet – auch wenn sie umbenannt oder verschoben wird."),
            );
            schalter(
                ui,
                &mut a.telemetrie_lesen,
                tr.t("Telemetrie beim Einlesen auswerten (GPS, Tesla-Daten)"),
                tr.t("GPS, Tempo, G-Kräfte und Fahrzeugdaten aus den Dateien. Ohne: nur Videos."),
            );
            schalter(
                ui,
                &mut a.profil_erkennen,
                tr.t("Profil beim Einlesen und Import erkennen (Speicherkarte, Kameraart)"),
                tr.t("Wechselt zum passenden Fahrzeug bzw. Kameraset."),
            );
            schalter(
                ui,
                &mut a.ortsnamen,
                tr.t("Start- und Zielort der Fahrten aus der Offline-Karte bestimmen"),
                tr.t("Ohne Netz, nur mit geladener Offline-Karte."),
            );
            #[cfg(feature = "ffmpeg")]
            schalter(
                ui,
                &mut a.ocr_beim_einlesen,
                tr.t("Einblendung neuer Aufnahmen per OCR lesen (gelernte Schrift, ocrs oder Tesseract)"),
                tr.t("Braucht Rechenzeit; per Knopf je Fahrt jederzeit möglich."),
            );
        });
        gruppe(ui, tr.t("Speicherkarte"), |ui| {
            schalter(
                ui,
                &mut a.karten_erkennen,
                tr.t("Eingesteckte Speicherkarten erkennen und Import anbieten"),
                tr.t("Meldet sich, sobald eine Dashcam-Karte eingesteckt wird."),
            );
            schalter(
                ui,
                &mut a.nachsichern_vorschlagen,
                tr.t("Beim Durchsehen einer Speicherkarte auffällige Stellen vorschlagen"),
                tr.t("Sucht in der Telemetrie der Karte nach starkem Bremsen, Ausweichen und G-Spitzen."),
            );
            schalter(
                ui,
                &mut a.fahrten_ergaenzen,
                tr.t("Fahrten über Karte und Bibliothek hinweg ganz abspielen"),
                tr.t("Beim Durchsehen der Karte kommen Aufnahmen aus Bibliothek und „Ungesichtet“ dazu, die nicht mehr auf der Karte liegen; in der Bibliothek die Aufnahmen, die noch auf einer eingesteckten Karte liegen. Es wird nur gelesen."),
            );
        });
        gruppe(ui, tr.t("Wiedergabe"), |ui| {
            schalter(ui, &mut a.sofort_abspielen, tr.t("Fahrt nach Auswahl sofort abspielen"), "");
            #[cfg(feature = "ffmpeg")]
            schalter(
                ui,
                &mut a.proxies_erstellen,
                tr.t("Proxies für geöffnete Fahrten im Hintergrund erstellen"),
                tr.t("Kleine Fassungen für flüssiges Abspielen mehrerer Perspektiven; braucht Rechenzeit und Platz."),
            );
        });
        gruppe(ui, tr.t("Vorschläge"), |ui| {
            schalter(
                ui,
                &mut a.vorschlaege,
                tr.t("Interessante Stellen vorschlagen"),
                tr.t("Bremsen, Ausweichen, G-Spitzen, Tempoüberschreitung, Hupe und Piepton der Dashcam – einzeln wählbar."),
            );
            if a.vorschlaege {
                let s = &mut e.signale;
                ui.indent("signale", |ui| {
                    ui.checkbox(&mut s.g_spitze, tr.t("G-Kraft-Spitze"));
                    ui.checkbox(&mut s.bremsen, tr.t("starkes Bremsen"));
                    ui.checkbox(&mut s.ausweichen, tr.t("Ausweichbewegung"));
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut s.ueberschreitung, tr.t("Tempoüberschreitung ab"));
                        ui.add(egui::DragValue::new(&mut s.ueber_ab_kmh).range(5.0..=60.0).speed(1.0).suffix(" km/h"));
                    });
                    let h = tr.t("Wertet den Ton der gewählten Fahrt im Hintergrund aus (einmal je Datei).");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut s.piep, tr.t("Piepton der Dashcam (Zeitpunkt der Sicherung), Spitze ab"))
                            .on_hover_text(h);
                        ui.add(
                            egui::DragValue::new(&mut s.ton_schwellen.piep_spitze_dbfs)
                                .range(-20.0..=0.0)
                                .speed(0.5)
                                .suffix(" dBFS"),
                        )
                        .on_hover_text(tr.t(
                            "Der Piepton der Kamera ist meist so laut, dass er übersteuert (nahe 0 dBFS). Blinker, Scheibenwischer und andere Töne im Auto bleiben darunter. Niedriger: findet auch leisere Pieptöne, aber mehr Fehlalarme.",
                        ));
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut s.hupe, tr.t("Hupe oder Signalton ab")).on_hover_text(h);
                        ui.add(
                            egui::DragValue::new(&mut s.ton_schwellen.hupe_ab_s)
                                .range(0.1..=3.0)
                                .speed(0.05)
                                .suffix(" s"),
                        );
                    });
                });
            }
        });
    }

    fn seite_darstellung(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer, aktion: &mut Aktion) {
        let e = &mut self.einstellungen;
        gruppe(ui, tr.t("Sprache"), |ui| {
            let mut s = self.tr.sprache;
            egui::ComboBox::from_id_salt("einstellungen_sprache").selected_text(s.name()).show_ui(ui, |ui| {
                for x in Sprache::ALLE {
                    ui.selectable_value(&mut s, x, x.name());
                }
            });
            if s != self.tr.sprache {
                aktion.sprache = Some(s);
            }
        });
        gruppe(ui, tr.t("Erscheinungsbild"), |ui| {
            ui.horizontal(|ui| {
                for x in crate::farben::Erscheinungsbild::ALLE {
                    ui.selectable_value(&mut e.erscheinungsbild, x, tr.t(x.name()));
                }
            });
            hinweis(ui, tr.t("„System“ folgt dem hellen oder dunklen Modus des Systems, auch beim Umschalten."));
        });
        gruppe(ui, tr.t("Einheiten"), |ui| {
            ui.horizontal(|ui| {
                ui.label(tr.t("Tempo in"));
                ui.selectable_value(&mut e.meilen, false, "km/h");
                ui.selectable_value(&mut e.meilen, true, "mph");
            });
            hinweis(ui, tr.t("Unabhängig von der Sprache."));
        });
    }

    #[cfg_attr(not(feature = "ffmpeg"), allow(unused_variables))]
    fn seite_wiedergabe(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer, aktion: &mut Aktion) {
        let e = &mut self.einstellungen;
        gruppe(ui, tr.t("Video"), |ui| {
            schalter(
                ui,
                &mut e.hardware_dekodierung,
                tr.t("Hardware-Dekodierung (Grafikkarte)"),
                tr.t("Wirkt beim nächsten Öffnen einer Fahrt. Bei Bildfehlern abschalten."),
            );
            for (titel, wert) in
                [(tr.t("Auflösung"), &mut e.aufloesung), (tr.t("Im Vergleich"), &mut e.aufloesung_vergleich)]
            {
                ui.horizontal_wrapped(|ui| {
                    use crate::wiedergabe::Aufloesung;
                    ui.label(titel);
                    for a in Aufloesung::ALLE {
                        let name = match a.max_breite() {
                            None => tr.t("wie aufgenommen").to_owned(),
                            Some(b) => tr.tf("höchstens {b} Pixel breit", &[("b", b.to_string())]),
                        };
                        ui.selectable_value(wert, a, name);
                    }
                });
            }
            hinweis(
                ui,
                tr.t("Kleiner entlastet schwache Rechner bei mehreren hochauflösenden Perspektiven; Proxies bleiben davon unberührt. Beim Vergleich von Durchfahrten laufen mehrere Fahrten gleichzeitig – dort gilt die kleinere der beiden Angaben."),
            );
            ui.add_space(6.0);
            schalter(
                ui,
                &mut e.aufloesung_anpassen,
                tr.t("Auflösung an die Größe anpassen"),
                tr.t("Klein gezeigte Perspektiven werden kleiner dekodiert, vergrößerte (Zoom) und angehaltene in voller Auflösung; nicht sichtbare ruhen. Spart viel Rechenzeit, klein gezeigte Bilder können etwas weicher wirken."),
            );
            ui.add_space(6.0);
            schalter(
                ui,
                &mut e.einrasten,
                tr.t("Perspektiven am Raster einrasten"),
                tr.t(
                    "Nach dem Verschieben oder Vergrößern springt das Fenster ans nächste Raster (24 × 24 der Fläche).",
                ),
            );
        });
        gruppe(ui, tr.t("Ton"), |ui| {
            schalter(
                ui,
                &mut e.ton,
                tr.t("Ton abspielen"),
                tr.t("Ton der gewählten Perspektive; unten in der Leiste schnell ein- und ausschaltbar (Taste M)."),
            );
            schalter(
                ui,
                &mut e.ton_bei_tempo,
                tr.t("Ton auch bei Zeitlupe und schnellem Vorlauf"),
                tr.t("Schneller oder langsamer, aber in gleicher Tonhöhe (bis 16×)."),
            );
            ui.horizontal(|ui| {
                ui.label(tr.t("Lautstärke"));
                ui.add(egui::Slider::new(&mut e.lautstaerke, 0.0..=1.0).show_value(false));
            });
        });
        gruppe(ui, tr.t("Proxies"), |ui| {
            use crate::proxies::Modus;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut e.proxy_modus, Modus::Auto, tr.t("Auto")).on_hover_text(tr.t(
                    "Bei großer Last verkleinerte Fassungen; die maximierte und jede angehaltene Ansicht zeigt das Original.",
                ));
                ui.selectable_value(&mut e.proxy_modus, Modus::Proxy, tr.t("Proxy"))
                    .on_hover_text(tr.t("Immer die verkleinerten Fassungen, wo es welche gibt."));
                ui.selectable_value(&mut e.proxy_modus, Modus::Original, tr.t("Original"));
            });
            hinweis(ui, tr.t("Bei großer Last verkleinerte Fassungen; die maximierte und jede angehaltene Ansicht zeigt das Original."));
            #[cfg(feature = "ffmpeg")]
            {
                let (bytes, n) = *self
                    .proxy_belegt
                    .get_or_insert_with(|| crate::proxies::ordner().map_or((0, 0), |o| crate::proxies::belegt(&o)));
                let frei = self.proxy_lauf.is_none();
                ui.label(
                    RichText::new(tr.tf(
                        "{n} Proxies, {mb} MB im Zwischenspeicher",
                        &[("n", n.to_string()), ("mb", tr.zahl(bytes as f64 / 1e6, 0))],
                    ))
                    .weak(),
                );
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            frei && self.wiedergabe.is_some(),
                            egui::Button::new(tr.t("Für diese Fahrt erstellen")),
                        )
                        .clicked()
                    {
                        aktion.proxies = Some(false);
                    }
                    if ui.add_enabled(frei, egui::Button::new(tr.t("Für alle Fahrten erstellen"))).clicked() {
                        aktion.proxies = Some(true);
                    }
                    if ui.add_enabled(frei && n > 0, egui::Button::new(tr.t("Proxies löschen"))).clicked() {
                        aktion.proxies_loeschen = true;
                    }
                });
            }
        });
    }

    fn seite_bibliothek(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        let e = &mut self.einstellungen;
        gruppe(ui, tr.t("Bibliotheksordner"), |ui| {
            let mut weg = None;
            for (i, o) in e.bibliotheksordner.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button(tr.t("Entfernen")).clicked() {
                        weg = Some(i);
                    }
                    ui.label(o.display().to_string());
                });
            }
            if let Some(i) = weg {
                e.bibliotheksordner.remove(i);
            }
            if e.bibliotheksordner.is_empty() {
                ui.label(RichText::new(tr.t("Noch keine Bibliotheksordner.")).weak());
            }
            if ui.button(tr.t("Ordner hinzufügen …")).clicked()
                && let Some(o) = crate::dialog::ordner()
                && !e.bibliotheksordner.contains(&o)
            {
                e.bibliotheksordner.push(o);
            }
            hinweis(ui, tr.t("Alle Ordner werden zusammen als Bibliothek eingelesen; der Player schreibt nie hinein."));
            ui.add_space(6.0);
            schalter(
                ui,
                &mut e.zuschnitte_zeigen,
                tr.t("Zuschnitte (Zielordner) als eigene Einträge zeigen"),
                tr.t("Clips erscheinen in der Fahrtenliste neben der Originalfahrt."),
            );
            schalter(
                ui,
                &mut e.begleitdateien_bibliothek,
                tr.t("Begleitdateien (.gps.json) neben die Clips schreiben"),
                tr.t("Schreibt in die Bibliotheksordner: GPS und Tempo aus dem Video als Datei daneben, nur wo noch keine liegt. So bleiben sie erhalten, wenn ein anderes Programm das Video neu verpackt oder schneidet."),
            );
        });
        gruppe(ui, tr.t("Ordner-Ablauf"), |ui| {
            hinweis(ui, tr.t("Gesicherte Aufnahmen in „Ungesichtet“ sichten und schneiden, Clips herausziehen und nach dem Einsenden je Kanal ablegen. Dateien dieser Ordner bleiben für sich (keine Fahrten über Pausen)."));
            ui.add_space(4.0);
            let a = &mut e.ablauf;
            egui::Grid::new("ablauf_ordner").num_columns(3).spacing([10.0, 8.0]).show(ui, |ui| {
                for (titel, pfad, unter) in [
                    (tr.t("Ungesichtet"), &mut a.ungesichtet, &mut a.ungesichtet_unterordner),
                    (tr.t("Clips"), &mut e.zuschnitt_ziel, &mut a.clips_unterordner),
                    (tr.t("Eingesendet"), &mut a.eingesendet, &mut a.eingesendet_unterordner),
                ] {
                    ui.label(RichText::new(titel).strong());
                    ui.horizontal(|ui| {
                        if ui.small_button(tr.t("Wählen …")).clicked()
                            && let Some(o) = crate::dialog::ordner()
                        {
                            *pfad = Some(o);
                        }
                        if pfad.is_some() && ui.small_button(tr.t("Entfernen")).clicked() {
                            *pfad = None;
                        }
                        ui.label(
                            pfad.as_ref().map_or_else(|| tr.t("nicht gewählt").to_owned(), |p| p.display().to_string()),
                        );
                    });
                    ui.checkbox(unter, tr.t("Unterordner einbeziehen"));
                    ui.end_row();
                }
            });
            hinweis(
                ui,
                tr.t("„Clips“ ist zugleich das Ziel der Zuschnitte; in „Eingesendet“ je Kanal ein Unterordner."),
            );
            ui.add_space(6.0);
            schalter(ui, &mut e.ablauf.dateien_bewegen, tr.t("Verschieben und Papierkorb in diesen Ordnern erlauben"), tr.t("Nur auf Klick und nach Rückfrage: Clips nach „Eingesendet“ verschieben, Originale nach dem Schneiden und verworfene Aufnahmen in den Papierkorb legen."));
        });
        gruppe(ui, tr.t("Zuschnitt"), |ui| {
            schalter(ui, &mut e.zuschnitt_begleitdatei, tr.t("GPS-Begleitdatei mitschreiben (.gps.json)"), tr.t("Beim verlustfreien Schneiden gehen herstellereigene Telemetrie-Blöcke verloren – die Begleitdatei bewahrt GPS und Tempo."));
            ui.horizontal(|ui| {
                ui.label(tr.t("Dateiname"));
                ui.add(egui::TextEdit::singleline(&mut e.zuschnitt_vorlage).desired_width(260.0));
            });
            hinweis(ui, &format!("{}: {}", tr.t("Platzhalter"), dp_bibliothek::zuschnitt::PLATZHALTER.join(" ")));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tr.t("Unbekannter Ort"));
                ui.add(egui::TextEdit::singleline(&mut e.ort_unbekannt).desired_width(120.0));
            });
            hinweis(
                ui,
                tr.t("Steht für {ort}, wenn der Ort nicht bekannt ist (ohne GPS oder Offline-Karte); leer: der Platzhalter fällt weg."),
            );
        });
    }

    fn seite_speicherkarte(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        let e = &mut self.einstellungen;
        gruppe(ui, tr.t("Import"), |ui| {
            ui.horizontal(|ui| {
                ui.label(tr.t("Ziel"));
                if ui.small_button(tr.t("Wählen …")).clicked()
                    && let Some(o) = crate::dialog::ordner()
                {
                    e.bibliothek_ordner = Some(o);
                }
                ui.label(
                    e.bibliothek_ordner
                        .as_ref()
                        .map_or_else(|| tr.t("nicht gewählt").to_owned(), |p| p.display().to_string()),
                );
            });
            ui.add_space(4.0);
            schalter(
                ui,
                &mut e.import_nur_gesicherte,
                tr.t("Nur gesicherte Aufnahmen kopieren"),
                tr.t("Ungesichertes bleibt auf der Karte und lässt sich dort durchsehen und schneiden."),
            );
            schalter(
                ui,
                &mut e.import_telemetrie,
                tr.t("Telemetrie ungesicherter Aufnahmen übernehmen"),
                tr.t("GPS, Tempo und G-Kräfte ohne Video – Karte und Fahrten bleiben vollständig."),
            );
        });
        gruppe(ui, tr.t("Auf die Speicherkarte schreiben"), |ui| {
            hinweis(
                ui,
                tr.t("Sonst wird die Karte nur gelesen. Geschrieben wird nur auf Klick im Fenster „Speicherkarte“. Gesicherte Videos löschen geht dort immer, aber erst nach einer Warnung."),
            );
            ui.add_space(4.0);
            schalter(
                ui,
                &mut e.karte_begleitdateien_erlaubt,
                tr.t("Begleitdateien mit der Telemetrie auf die Karte schreiben erlauben"),
                tr.t("Kleine .gps.json-Dateien neben den Videos, nur wo noch keine liegt."),
            );
        });
    }

    fn seite_ereignisse(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        let e = &mut self.einstellungen;
        gruppe(ui, tr.t("Fahrten"), |ui| {
            ui.horizontal(|ui| {
                ui.label(tr.t("Neue Fahrt nach einer Pause von mehr als"));
                let mut min = e.max_luecke_s / 60.0;
                if ui.add(egui::DragValue::new(&mut min).range(1.0..=240.0).speed(1.0).suffix(" min")).changed() {
                    e.max_luecke_s = min * 60.0;
                }
            });
            hinweis(ui, tr.t("Gilt nicht für die Ordner des Ablaufs – dort bleibt jede Aufnahme für sich."));
        });
        gruppe(ui, tr.t("Ereignisse ab"), |ui| {
            egui::Grid::new("schwellen").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                let ab = dp_bibliothek::ERFASSEN_AB_G;
                for (text, wert, min) in [
                    (tr.t("G-Kraft-Spitze"), &mut e.schwellen.g_spitze, ab.0),
                    (tr.t("starkes Bremsen"), &mut e.schwellen.bremsen, ab.1),
                    (tr.t("Ausweichbewegung"), &mut e.schwellen.ausweichen, ab.2),
                ] {
                    ui.label(text);
                    ui.add(egui::DragValue::new(wert).range(min..=2.0).speed(0.01).fixed_decimals(2).suffix(" g"));
                    ui.end_row();
                }
            });
            if ui.small_button(tr.t("Standard")).clicked() {
                e.schwellen = dp_bibliothek::Schwellen::default();
            }
            hinweis(ui, tr.t("Wirkt beim nächsten Einlesen."));
        });
    }

    fn seite_karte(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        if karte::ONLINE {
            gruppe(ui, tr.t("Netz"), |ui| {
                let e = &mut self.einstellungen;
                schalter(
                    ui,
                    &mut e.online_karte,
                    tr.t("Online-Karte: Kartenkacheln von OpenStreetMap laden"),
                    tr.t("Ohne Netz: Offline-Karte oder die Strecke auf neutralem Grund."),
                );
                schalter(ui, &mut e.tempolimits, tr.t("Tempolimits aus OpenStreetMap abrufen (gefahren vs. erlaubt)"), tr.t("Sendet den Kartenausschnitt der Fahrt an die Overpass-API. Die Daten können unvollständig oder veraltet sein."));
                ui.horizontal(|ui| {
                    ui.label(tr.t("Toleranz für Überschreitungen"));
                    ui.add(egui::DragValue::new(&mut e.toleranz_kmh).range(0.0..=30.0).speed(1.0).suffix(" km/h"));
                });
                #[cfg(feature = "online-karte")]
                self.tempolimits_vorab(ui);
            });
        }
        gruppe(ui, tr.t("Offline-Karte"), |ui| self.einstellungen_offline(ui));
    }

    fn seite_ocr(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        #[cfg(feature = "ocrs")]
        gruppe(ui, "ocrs", |ui| {
            let e = &mut self.einstellungen;
            schalter(ui, &mut e.ocr_ocrs, tr.t("ocrs für Einblendungen in gewöhnlicher Schrift verwenden (eingebaut, liest meist besser als Tesseract)"), "");
            if e.ocr_ocrs {
                let ordner = crate::ocrs_leser::ordner();
                let da = ordner.as_deref().is_some_and(crate::ocrs_leser::vorhanden);
                if matches!(self.schriften.textleser, Some(crate::tesseract::Textleser::Ocrs(_))) {
                    hinweis(ui, tr.t("Modelle geladen – ocrs liest."));
                } else if self.ocrs_laden.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr.t("Modelle werden geladen …"));
                    });
                } else if !da {
                    hinweis(ui, tr.t("ocrs braucht zwei Modelle (zusammen etwa 12 MB). Sie werden nur auf Klick aus dem Netz geladen und geprüft; alternativ die Dateien text-detection.onnx und text-recognition.onnx selbst in diesen Ordner legen:"));
                    if let Some(d) = &ordner {
                        ui.label(RichText::new(d.display().to_string()).monospace().small());
                    }
                    ui.horizontal(|ui| {
                        #[cfg(feature = "online-karte")]
                        if let Some(d) = ordner.clone()
                            && ui.button(tr.t("Modelle laden (etwa 12 MB)")).clicked()
                        {
                            let (tx, rx) = std::sync::mpsc::channel();
                            let ctx = ui.ctx().clone();
                            std::thread::spawn(move || {
                                let _ = tx.send(crate::ocrs_leser::herunterladen(&d));
                                ctx.request_repaint();
                            });
                            self.ocrs_laden = Some(rx);
                            self.ocrs_meldung = None;
                        }
                        if ui.button(tr.t("Erneut nachsehen")).clicked() {
                            self.ocrs_stand += 1;
                        }
                    });
                }
                if let Some(m) = &self.ocrs_meldung {
                    ui.label(RichText::new(m.as_str()).color(crate::farben::fb(ui, crate::zeitleiste::ORANGE)).small());
                }
            }
        });
        gruppe(ui, "Tesseract", |ui| {
            let e = &mut self.einstellungen;
            schalter(
                ui,
                &mut e.ocr_tesseract,
                tr.t("Tesseract für Einblendungen in gewöhnlicher Schrift verwenden (falls installiert)"),
                "",
            );
            if e.ocr_tesseract {
                ui.horizontal(|ui| {
                    ui.label(tr.t("Pfad (leer = automatisch suchen)"));
                    ui.text_edit_singleline(&mut e.ocr_tesseract_pfad);
                });
                match &self.schriften.textleser {
                    Some(crate::tesseract::Textleser::Tesseract(t)) => {
                        hinweis(ui, &tr.tf("Gefunden: {pfad}", &[("pfad", t.pfad().display().to_string())]))
                    }
                    #[cfg(feature = "ocrs")]
                    Some(crate::tesseract::Textleser::Ocrs(_)) => {
                        hinweis(ui, tr.t("Nur, wenn ocrs aus ist oder seine Modelle fehlen."))
                    }
                    None => {
                        ui.label(RichText::new(tr.t("Nicht gefunden – unter Linux z. B. „sudo apt install tesseract-ocr“, unter macOS „brew install tesseract“, unter Windows das Installationsprogramm der UB Mannheim; oder den Pfad angeben.")).color(crate::farben::fb(ui, crate::zeitleiste::ORANGE)).small());
                    }
                }
            }
        });
    }

    fn seite_ueber(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        gruppe(ui, tr.t("Speicherorte"), |ui| {
            if let Some(p) = &self.einstellungen_pfad {
                ui.label(format!("{}: {}", tr.t("Einstellungen"), p.display()));
            }
            if let Some(d) = crate::pfade::cache() {
                ui.label(format!("{}: {}", tr.t("Zwischenspeicher"), d.display()));
            }
            if let Some(d) = crate::pfade::daten() {
                ui.label(format!("{}: {}", tr.t("Daten"), d.display()));
            }
            if crate::pfade::portabel().is_some() {
                hinweis(ui, tr.t("Portabler Betrieb: alles liegt neben dem Programm."));
            }
        });
        gruppe(ui, "DashcamPlayer", |ui| {
            ui.label(format!("{} {}", tr.t("Version"), env!("CARGO_PKG_VERSION")));
            hinweis(ui, "AGPL-3.0-or-later · github.com/DasPoseidon/DashcamPlayer");
        });
    }
}

/// Was nach dem Zeichnen ausgeführt wird.
#[derive(Default)]
struct Aktion {
    /// Proxies erstellen: für diese Fahrt (`false`) oder alle (`true`).
    #[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
    proxies: Option<bool>,
    proxies_loeschen: bool,
    sprache: Option<Sprache>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bereiche_uebersetzt() {
        let katalog = dp_l10n::po_lesen(include_str!("../../../dp-l10n/po/en.po"));
        for b in Bereich::ALLE {
            for t in [b.name(), b.einleitung()] {
                assert!(katalog.contains_key(t), "fehlt in en.po: {t}");
            }
        }
    }

    #[test]
    fn assistent_beginnt_mit_der_sprache() {
        let s = Bereich::neu_seit(0);
        assert_eq!(s[0], Bereich::Darstellung);
        assert!(!s.contains(&Bereich::Ueber));
        assert!(Bereich::neu_seit(ASSISTENT_STAND).is_empty());
    }
}
