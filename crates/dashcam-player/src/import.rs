//! Import-Fenster: Speicherkarte durchsehen oder gesicherte Aufnahmen in die Bibliothek kopieren (L-2).
//! Kartensuche im Hintergrund (abschaltbar). Auf die Karte wird nie automatisch geschrieben, nur auf Klick:
//! gesicherte Videos löschen (L-2.12, erst nach einer Warnung, die bestätigt werden muss) und – wenn in den
//! Einstellungen erlaubt – Begleitdateien schreiben.

use dp_import::{
    Bericht, Fortschritt, Karte, KartenBericht, Kartenart, Kopie, Optionen, Plan, Schaetzung, Schritt as ImportSchritt,
    Struktur,
};
use dp_l10n::Uebersetzer;
use egui::{Color32, RichText};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::farben::fb;

const GRUEN: Color32 = Color32::from_rgb(61, 220, 132);
const ROT: Color32 = Color32::from_rgb(255, 107, 92);
const ORANGE: Color32 = Color32::from_rgb(255, 138, 0);

/// Sucht alle paar Sekunden nach eingesteckten Karten (nur neue Einhängepunkte werden untersucht).
pub struct Kartensuche {
    pub karten: Vec<Karte>,
    lauf: Option<Receiver<Vec<Karte>>>,
    zuletzt: Option<Instant>,
}

impl Kartensuche {
    pub fn neu() -> Self {
        Self { karten: Vec::new(), lauf: None, zuletzt: None }
    }

    /// Zusätzliche Orte aus `DP_KARTEN` (durch `:` bzw. `;` getrennt) – für Tests ohne echte Karte.
    fn zusaetzlich() -> Vec<PathBuf> {
        std::env::var_os("DP_KARTEN").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default()
    }

    /// `bibliothek`: Bibliotheksordner – ein Datenträger, auf dem einer liegt, ist keine Karte.
    pub fn aktualisieren(&mut self, ctx: &egui::Context, an: bool, bibliothek: &[PathBuf]) {
        if !an {
            self.karten.clear();
            return;
        }
        if let Some(rx) = &self.lauf
            && let Ok(k) = rx.try_recv()
        {
            self.karten = k;
            self.lauf = None;
        }
        if self.lauf.is_none() && self.zuletzt.is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
            self.zuletzt = Some(Instant::now());
            let bekannt = self.karten.clone();
            let bibliothek = bibliothek.to_vec();
            let (tx, rx) = channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let punkte: Vec<PathBuf> =
                    dp_import::einhaengepunkte().into_iter().chain(Self::zusaetzlich()).collect();
                let k: Vec<Karte> = punkte
                    .iter()
                    .filter(|p| !bibliothek.iter().any(|b| b.starts_with(p)))
                    .filter_map(|p| {
                        bekannt.iter().find(|k| &k.pfad == p).cloned().or_else(|| dp_import::untersuchen(p))
                    })
                    .collect();
                let geaendert = k != bekannt;
                let _ = tx.send(k);
                if geaendert {
                    ctx.request_repaint();
                }
            });
            self.lauf = Some(rx);
        }
        ctx.request_repaint_after(Duration::from_secs(5));
    }
}

enum Schritt {
    Plan(Plan),
    Stand(Fortschritt),
    Fertig(Bericht),
}

/// Schreiben auf die Karte (nur auf Klick).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aktion {
    Leeren,
    Begleitdateien,
}

enum KartenSchritt {
    Stand(usize, usize),
    Fertig(KartenBericht),
}

enum Schreiben {
    /// Was gelöscht würde, wird gesucht (liest nur).
    Suchen(Receiver<Vec<Kopie>>),
    /// Warnung vor dem Löschen: was gelöscht würde und ob der Nutzer bestätigt hat, dass er es verstanden hat.
    Rueckfrage(Vec<Kopie>, bool),
    Laeuft {
        aktion: Aktion,
        rx: Receiver<KartenSchritt>,
        stand: (usize, usize),
    },
    Fertig {
        aktion: Aktion,
        bericht: KartenBericht,
    },
}

/// Was das Fenster von der App möchte.
pub enum Wunsch {
    /// Ordner (Karte oder Bibliothek) im Player öffnen.
    Oeffnen(PathBuf),
    /// Karte durchsehen und an diese Stelle springen (Kamerazeit, s) – Vorschlag zum Nachsichern.
    Ansehen(PathBuf, f64),
}

/// Suche nach Vorschlägen zum Nachsichern (L-2.6): wie eingelesen wird, Zwischenspeicher und gewählte Signale
/// (G-Kraft-Spitze, Bremsen, Ausweichen).
pub struct VorschlagSuche {
    pub optionen: dp_bibliothek::Optionen,
    pub speicher: Option<PathBuf>,
    pub signale: [bool; 3],
}

/// Höchstens so viele Vorschläge in der Liste.
const VORSCHLAEGE_MAX: usize = 8;

pub struct Dialog {
    pub offen: bool,
    karte: Karte,
    pub ziel: Option<PathBuf>,
    pub nur_gesicherte: bool,
    pub telemetrie: bool,
    pub struktur: Struktur,
    /// Was die Kamera als Nächstes überschreibt (L-2.7) – im Hintergrund geschätzt.
    schaetzung: Option<Schaetzung>,
    schaetzung_rx: Option<Receiver<Schaetzung>>,
    plan: Option<Plan>,
    stand: Option<Fortschritt>,
    bericht: Option<Bericht>,
    lauf: Option<Receiver<Schritt>>,
    abbrechen: Arc<AtomicBool>,
    /// Profile (Namen) und das gewählte (L-19.2); leer = keine Profile angelegt.
    pub profile: Vec<String>,
    pub profil: Option<String>,
    /// Stand beim letzten Bild – ändert sich `profil`, hat der Nutzer gewählt.
    pub profil_vorher: Option<String>,
    /// Name des Datenträgers – die Karte künftig am gewählten Profil erkennen?
    pub kennung: Option<String>,
    pub karte_merken: bool,
    /// Vorschläge zum Nachsichern: Suche (abgeschaltet: `None`), Ergebnis, laufende Suche.
    pub suche: Option<VorschlagSuche>,
    vorschlaege: Option<Vec<dp_bibliothek::nachsichern::Vorschlag>>,
    vorschlaege_rx: Option<Receiver<Vec<dp_bibliothek::nachsichern::Vorschlag>>>,
    vorschlaege_halt: Arc<AtomicBool>,
    /// Bibliotheksordner (und Importziel): dort wird nach den Kopien gesucht, bevor gesicherte Videos von der
    /// Karte gelöscht werden.
    pub bibliothek: Vec<PathBuf>,
    /// Begleitdateien auf die Karte schreiben – in den Einstellungen ausdrücklich erlaubt.
    pub begleit_erlaubt: bool,
    schreiben: Option<Schreiben>,
    schreiben_halt: Arc<AtomicBool>,
}

impl Drop for Dialog {
    fn drop(&mut self) {
        // Suche im Hintergrund beenden, wenn das Fenster zugeht
        self.vorschlaege_halt.store(true, Ordering::Relaxed);
        self.schreiben_halt.store(true, Ordering::Relaxed);
    }
}

impl Dialog {
    /// Ort der Karte.
    pub fn karte_pfad(&self) -> &std::path::Path {
        &self.karte.pfad
    }

    pub fn neu(
        karte: Karte,
        ziel: Option<PathBuf>,
        nur_gesicherte: bool,
        telemetrie: bool,
        struktur: Struktur,
    ) -> Self {
        let karte_pfad = karte.pfad.clone();
        Self {
            offen: true,
            karte,
            ziel,
            nur_gesicherte,
            telemetrie,
            struktur,
            schaetzung: None,
            schaetzung_rx: None,
            plan: None,
            stand: None,
            bericht: None,
            lauf: None,
            abbrechen: Arc::new(AtomicBool::new(false)),
            profile: Vec::new(),
            profil: None,
            profil_vorher: None,
            kennung: crate::profile::kartenkennung(&karte_pfad),
            karte_merken: false,
            suche: None,
            vorschlaege: None,
            vorschlaege_rx: None,
            vorschlaege_halt: Arc::new(AtomicBool::new(false)),
            bibliothek: Vec::new(),
            begleit_erlaubt: false,
            schreiben: None,
            schreiben_halt: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Läuft gerade etwas auf der Karte (Suche oder Schreiben)?
    fn schreiben_laeuft(&self) -> bool {
        matches!(self.schreiben, Some(Schreiben::Suchen(_) | Schreiben::Laeuft { .. }))
    }

    fn schreiben_pruefen(&mut self) {
        match &mut self.schreiben {
            Some(Schreiben::Suchen(rx)) => {
                if let Ok(v) = rx.try_recv() {
                    self.schreiben = Some(Schreiben::Rueckfrage(v, false));
                }
            }
            Some(Schreiben::Laeuft { aktion, rx, stand }) => {
                let aktion = *aktion;
                while let Ok(s) = rx.try_recv() {
                    match s {
                        KartenSchritt::Stand(i, n) => *stand = (i, n),
                        KartenSchritt::Fertig(bericht) => {
                            self.schreiben = Some(Schreiben::Fertig { aktion, bericht });
                            return;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Löschbare suchen: Videos aus den Gesichert-Ordnern der Karte, die schon in der Bibliothek liegen (liest nur).
    fn loeschbare_suchen(&mut self, ctx: &egui::Context) {
        let mut bibliothek = self.bibliothek.clone();
        bibliothek.extend(self.ziel.clone());
        bibliothek.sort();
        // Ordner in anderen Ordnern der Liste nur einmal durchsuchen
        let mut ohne_doppelte: Vec<PathBuf> = Vec::new();
        for o in bibliothek {
            if !ohne_doppelte.iter().any(|b| o.starts_with(b)) {
                ohne_doppelte.push(o);
            }
        }
        let bibliothek = ohne_doppelte;
        let (karte, ctx) = (self.karte.pfad.clone(), ctx.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(dp_import::loeschbare(&karte, &bibliothek));
            ctx.request_repaint();
        });
        self.schreiben = Some(Schreiben::Suchen(rx));
    }

    fn schreiben_starten(&mut self, ctx: &egui::Context, aktion: Aktion, loeschen: Vec<Kopie>) {
        let (tx, rx) = channel();
        self.schreiben_halt.store(false, Ordering::Relaxed);
        let (halt, karte, ctx) = (self.schreiben_halt.clone(), self.karte.pfad.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut melden = |i, n| {
                let _ = tx.send(KartenSchritt::Stand(i, n));
                ctx.request_repaint();
            };
            let b = match aktion {
                Aktion::Leeren => dp_import::leeren(&karte, &loeschen, &halt, &mut melden),
                Aktion::Begleitdateien => {
                    let videos = dp_import::ohne_begleitdatei(&karte);
                    dp_import::begleitdateien_schreiben(&videos, &halt, &mut melden)
                }
            };
            let _ = tx.send(KartenSchritt::Fertig(b));
            ctx.request_repaint();
        });
        self.schreiben = Some(Schreiben::Laeuft { aktion, rx, stand: (0, 0) });
    }

    /// Abschnitt „Speicherkarte“: gesicherte Videos löschen (immer da), Begleitdateien schreiben (nur, wenn in den
    /// Einstellungen erlaubt). Beides nur auf Klick.
    fn schreiben_zeigen(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer, import_laeuft: bool) {
        ui.separator();
        let frei =
            !import_laeuft && !self.schreiben_laeuft() && !matches!(self.schreiben, Some(Schreiben::Rueckfrage(..)));
        let mut aktion = None;
        let bibliothek_da = self.ziel.is_some() || !self.bibliothek.is_empty();
        ui.horizontal(|ui| {
            let knopf = ui
                .add_enabled(frei && bibliothek_da, egui::Button::new(tr.t("Gesicherte Videos löschen …")))
                .on_hover_text(tr.t(
                    "Löscht Videos aus den Gesichert-Ordnern der Karte, die schon in der Bibliothek liegen – erst nach einer Warnung, die du bestätigen musst.",
                ))
                .on_disabled_hover_text(tr.t("Erst den Ordner „Ungesichtet“ der Bibliothek wählen."));
            if knopf.clicked() {
                aktion = Some(Aktion::Leeren);
            }
            if self.begleit_erlaubt
                && ui
                    .add_enabled(frei, egui::Button::new(tr.t("Begleitdateien schreiben")))
                    .on_hover_text(tr.t("Telemetrie als .gps.json neben die Videos, nur wo noch keine liegt."))
                    .clicked()
            {
                aktion = Some(Aktion::Begleitdateien);
            }
        });
        match aktion {
            Some(Aktion::Leeren) => self.loeschbare_suchen(ui.ctx()),
            Some(Aktion::Begleitdateien) => self.schreiben_starten(ui.ctx(), Aktion::Begleitdateien, Vec::new()),
            None => {}
        }
        let mut weiter = None;
        match &mut self.schreiben {
            None => {}
            // Warnung: eigenes Fenster über allem, das bestätigt werden muss
            Some(Schreiben::Suchen(_)) => {
                let _ = egui::Modal::new(egui::Id::unique("gesicherte_loeschen")).show(ui.ctx(), |ui| {
                    warnung_kopf(ui, tr);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(tr.t("Prüft, was schon in der Bibliothek liegt …")).weak());
                    });
                    if ui.button(tr.t("Abbrechen")).clicked() {
                        weiter = Some(false);
                    }
                });
            }
            Some(Schreiben::Rueckfrage(v, verstanden)) => {
                let antwort = egui::Modal::new(egui::Id::unique("gesicherte_loeschen")).show(ui.ctx(), |ui| {
                    warnung_kopf(ui, tr);
                    if v.is_empty() {
                        ui.label(tr.t(
                            "Nichts zu löschen – kein Video aus einem Gesichert-Ordner der Karte liegt schon in der Bibliothek.",
                        ));
                        if ui.button(tr.t("Schließen")).clicked() {
                            weiter = Some(false);
                        }
                        return;
                    }
                    let bytes: u64 = v.iter().map(|k| k.groesse).sum();
                    ui.label(
                        RichText::new(
                            tr.tn(
                                "{n} Datei ({g}) wird von der Karte gelöscht.",
                                "{n} Dateien ({g}) werden von der Karte gelöscht.",
                                v.len(),
                            )
                            .replace("{g}", &tr.groesse(bytes)),
                        )
                        .strong(),
                    );
                    ui.add_space(4.0);
                    ui.checkbox(verstanden, tr.t("Ich habe verstanden, dass diese Dateien endgültig von der Karte gelöscht werden."));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let loeschen = egui::Button::new(
                            RichText::new(tr.t("Endgültig löschen")).strong().color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(198, 40, 40));
                        if ui.add_enabled(*verstanden, loeschen).clicked() {
                            weiter = Some(true);
                        }
                        if ui.button(tr.t("Abbrechen")).clicked() {
                            weiter = Some(false);
                        }
                    });
                });
                if antwort.should_close() && weiter.is_none() {
                    weiter = Some(false);
                }
            }
            Some(Schreiben::Laeuft { stand: (i, n), .. }) => {
                ui.horizontal(|ui| {
                    let anteil = if *n > 0 { *i as f32 / *n as f32 } else { 0.0 };
                    ui.add(egui::ProgressBar::new(anteil).desired_width(300.0).text(format!("{i} / {n}")));
                    if ui.button(tr.t("Abbrechen")).clicked() {
                        self.schreiben_halt.store(true, Ordering::Relaxed);
                    }
                });
            }
            Some(Schreiben::Fertig { aktion, bericht: b }) => {
                let farbe = fb(ui, if b.fehler.is_empty() && !b.abgebrochen { GRUEN } else { ORANGE });
                let text = match aktion {
                    Aktion::Leeren => tr
                        .tn("{n} Datei gelöscht ({g} frei).", "{n} Dateien gelöscht ({g} frei).", b.dateien.len())
                        .replace("{g}", &tr.groesse(b.bytes)),
                    Aktion::Begleitdateien => {
                        tr.tn("{n} Begleitdatei geschrieben", "{n} Begleitdateien geschrieben", b.dateien.len())
                            + ", "
                            + &tr.tn("{n} Video ohne Telemetrie.", "{n} Videos ohne Telemetrie.", b.uebersprungen)
                    }
                };
                ui.label(RichText::new(text).color(farbe));
                if b.abgebrochen {
                    ui.label(RichText::new(tr.t("Abgebrochen.")).color(fb(ui, ORANGE)));
                }
                for (p, e) in b.fehler.iter().take(8) {
                    ui.label(RichText::new(format!("{}: {e}", p.display())).color(fb(ui, ROT)).small());
                }
            }
        }
        match weiter {
            Some(true) => {
                if let Some(Schreiben::Rueckfrage(v, true)) = self.schreiben.take() {
                    self.schreiben_starten(ui.ctx(), Aktion::Leeren, v);
                }
            }
            // abbrechen; eine laufende Suche liest nur und darf zu Ende laufen
            Some(false) => self.schreiben = None,
            None => {}
        }
    }

    /// Einmal im Hintergrund die Karte einlesen (nur lesend, mit Zwischenspeicher) und Vorschläge sammeln.
    fn vorschlaege_suchen(&mut self, ctx: &egui::Context) {
        if let Some(v) = self.vorschlaege_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.vorschlaege = Some(v);
            self.vorschlaege_rx = None;
        }
        // nicht neben dem Kopieren: beide lesen von derselben Karte, das Kopieren würde um ein Vielfaches langsamer
        // (Desktop-Test: 2 statt 32 MB/s). Eine laufende Suche abbrechen; nach dem Kopieren beginnt sie neu.
        if self.lauf.is_some() {
            if self.vorschlaege_rx.take().is_some() {
                self.vorschlaege_halt.store(true, Ordering::Relaxed);
                self.vorschlaege_halt = Arc::new(AtomicBool::new(false));
            }
            return;
        }
        let Some(s) = &self.suche else { return };
        if self.vorschlaege.is_some() || self.vorschlaege_rx.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let (karte, optionen, speicher, [g, b, a]) =
            (self.karte.pfad.clone(), s.optionen.clone(), s.speicher.clone(), s.signale);
        let (halt, ctx) = (self.vorschlaege_halt.clone(), ctx.clone());
        std::thread::spawn(move || {
            let speicher = speicher.and_then(|d| dp_bibliothek::Speicher::neu(d).ok());
            let Some(bib) =
                dp_bibliothek::einlesen_abbrechbar(&[karte], speicher.as_ref(), &optionen, &halt, &mut |_, _| {})
            else {
                return;
            };
            let v = dp_bibliothek::nachsichern::vorschlaege(&bib, |art| match art {
                dp_bibliothek::FahrtEreignisArt::GSpitze { .. } => g,
                dp_bibliothek::FahrtEreignisArt::StarkesBremsen { .. } => b,
                dp_bibliothek::FahrtEreignisArt::Ausweichen { .. } => a,
                _ => false,
            });
            let _ = tx.send(v);
            ctx.request_repaint();
        });
        self.vorschlaege_rx = Some(rx);
    }

    /// Liste der Vorschläge zum Nachsichern.
    fn vorschlaege_zeigen(&self, ui: &mut egui::Ui, tr: &Uebersetzer) -> Option<Wunsch> {
        self.suche.as_ref()?;
        let mut wunsch = None;
        ui.add_space(4.0);
        ui.label(RichText::new(tr.t("Auffällige Stellen")).strong()).on_hover_text(tr.t(
            "Auffällige Stellen der Telemetrie in ungesicherten Aufnahmen – die überschreibt die Kamera irgendwann.",
        ));
        let Some(liste) = &self.vorschlaege else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr.t("Sucht in den ungesicherten Aufnahmen …")).weak());
            });
            return None;
        };
        if liste.is_empty() {
            ui.label(RichText::new(tr.t("Keine auffälligen Stellen in ungesicherten Aufnahmen.")).weak());
        }
        for v in liste.iter().take(VORSCHLAEGE_MAX) {
            ui.horizontal(|ui| {
                if ui
                    .small_button(tr.t("Ansehen"))
                    .on_hover_text(
                        tr.t("Karte durchsehen, an die Stelle springen und In/Out setzen – dann „Zuschnitt …“."),
                    )
                    .clicked()
                {
                    wunsch = Some(Wunsch::Ansehen(self.karte.pfad.clone(), v.zeit_s));
                }
                let text = format!("{}  {}", crate::texte::uhrzeit(v.zeit_s), crate::texte::ereignis(tr, &v.art));
                if ui.add(egui::Button::new(text).frame(false)).on_hover_text(tr.t("An die Stelle springen")).clicked()
                {
                    wunsch = Some(Wunsch::Ansehen(self.karte.pfad.clone(), v.zeit_s));
                }
            });
        }
        if liste.len() > VORSCHLAEGE_MAX {
            ui.label(
                RichText::new(tr.tn("… und {n} weiterer", "… und {n} weitere", liste.len() - VORSCHLAEGE_MAX)).weak(),
            );
        }
        wunsch
    }

    /// Profil der Karte wählen (L-19.2) und die Karte daran künftig erkennen.
    fn profil_zeigen(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer, laeuft: bool) {
        if self.profile.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            ui.label(tr.t("Profil"));
            ui.add_enabled_ui(!laeuft, |ui| {
                egui::ComboBox::from_id_salt("import_profil")
                    .selected_text(self.profil.clone().unwrap_or_else(|| tr.t("ohne Profil").to_owned()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.profil, None, tr.t("ohne Profil"));
                        for n in &self.profile {
                            ui.selectable_value(&mut self.profil, Some(n.clone()), n);
                        }
                    });
            });
        });
        if let (Some(k), Some(p)) = (&self.kennung, &self.profil) {
            ui.checkbox(
                &mut self.karte_merken,
                tr.tf("Karte „{k}“ künftig an diesem Profil erkennen", &[("k", k.clone())]),
            )
            .on_hover_text(tr.tf("Profil „{p}“ wird gewählt, sobald diese Karte steckt.", &[("p", p.clone())]));
        }
    }

    pub fn karte(&self) -> &Path {
        &self.karte.pfad
    }

    fn pruefen(&mut self) {
        let Some(rx) = &self.lauf else { return };
        let mut ende = false;
        while let Ok(s) = rx.try_recv() {
            match s {
                Schritt::Plan(p) => {
                    self.plan = Some(p);
                    ende = true;
                }
                Schritt::Stand(f) => self.stand = Some(f),
                Schritt::Fertig(b) => {
                    self.bericht = Some(b);
                    ende = true;
                }
            }
        }
        if ende {
            self.lauf = None;
        }
    }

    fn planen(&mut self, ctx: &egui::Context) {
        let Some(ziel) = self.ziel.clone() else { return };
        let (karte, optionen) = (
            self.karte.pfad.clone(),
            Optionen {
                nur_gesicherte: self.nur_gesicherte,
                telemetrie_ungesichert: self.telemetrie,
                struktur: self.struktur,
                ohne_telemetrie: crate::pfade::cache().map(|d| d.join("import-ohne-telemetrie.txt")),
            },
        );
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        self.plan = None;
        self.bericht = None;
        std::thread::spawn(move || {
            let _ = tx.send(Schritt::Plan(dp_import::planen(&karte, &ziel, &optionen)));
            ctx.request_repaint();
        });
        self.lauf = Some(rx);
    }

    fn importieren(&mut self, ctx: &egui::Context) {
        let Some(plan) = self.plan.clone() else { return };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        self.abbrechen.store(false, Ordering::Relaxed);
        let stopp = self.abbrechen.clone();
        std::thread::spawn(move || {
            let mut zuletzt = Instant::now();
            let mut schritt_vorher = None;
            let b = dp_import::ausfuehren(&plan, &stopp, &mut |f| {
                // höchstens zehnmal je Sekunde, aber jeden Wechsel des Schritts (Kopieren → GPS → fertig)
                if zuletzt.elapsed() > Duration::from_millis(100) || schritt_vorher != Some(f.schritt) {
                    zuletzt = Instant::now();
                    schritt_vorher = Some(f.schritt);
                    let _ = tx.send(Schritt::Stand(f));
                    ctx.request_repaint();
                }
            });
            let _ = tx.send(Schritt::Fertig(b));
            ctx.request_repaint();
        });
        self.lauf = Some(rx);
    }

    pub fn zeigen(&mut self, ctx: &egui::Context, tr: &Uebersetzer) -> Option<Wunsch> {
        self.pruefen();
        self.schreiben_pruefen();
        // Schätzung einmal im Hintergrund (liest nur Verzeichnisse)
        if self.schaetzung.is_none() && self.schaetzung_rx.is_none() {
            let (tx, rx) = channel();
            let (pfad, ctx2) = (self.karte.pfad.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(dp_import::schaetzen(&pfad));
                ctx2.request_repaint();
            });
            self.schaetzung_rx = Some(rx);
        }
        if let Some(s) = self.schaetzung_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.schaetzung = Some(s);
            self.schaetzung_rx = None;
        }
        self.vorschlaege_suchen(ctx);
        if self.lauf.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let mut wunsch = None;
        let mut offen = self.offen;
        let laeuft = self.lauf.is_some() || self.schreiben_laeuft();
        let mut starten = false;
        let mut loeschen_nach_import = None;
        egui::Window::new(tr.t("Speicherkarte"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            // oben verankert: wächst der Inhalt (Ergebniszeilen), springen die Knöpfe nicht nach oben
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(crate::farben::oben_mittig(ctx))
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .show(ctx, |ui| {
                let art = match self.karte.art {
                    Kartenart::Tesla => "Tesla",
                    Kartenart::Dashcam => "Dashcam",
                };
                ui.label(RichText::new(format!("{art} · {}", self.karte.pfad.display())).strong());
                ui.label(tr.tf(
                    "{n} Videos, davon {g} gesichert",
                    &[("n", self.karte.videos.to_string()), ("g", self.karte.gesicherte.to_string())],
                ));
                if let Some(s) = &self.schaetzung {
                    schaetzung_zeigen(ui, tr, s);
                }
                if let Some(w) = self.vorschlaege_zeigen(ui, tr) {
                    wunsch = Some(w);
                }
                self.profil_zeigen(ui, tr, laeuft);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!laeuft, egui::Button::new(tr.t("Karte durchsehen")))
                        .on_hover_text(tr.t("Direkt von der Karte abspielen, ohne zu kopieren – nur lesend."))
                        .clicked()
                    {
                        wunsch = Some(Wunsch::Oeffnen(self.karte.pfad.clone()));
                    }
                });
                ui.separator();
                ui.label(RichText::new(tr.t("In die Bibliothek importieren")).strong());
                ui.horizontal(|ui| {
                    ui.label(tr.t("Ungesichtet"));
                    ui.label(
                        self.ziel
                            .as_ref()
                            .map_or_else(|| tr.t("nicht gewählt").to_owned(), |p| p.display().to_string()),
                    );
                    if ui.add_enabled(!laeuft, egui::Button::new(tr.t("Wählen …"))).clicked()
                        && let Some(p) = crate::dialog::ordner()
                    {
                        self.ziel = Some(p);
                        self.plan = None;
                    }
                });
                if self.ziel.as_ref().is_some_and(|z| z.starts_with(&self.karte.pfad)) {
                    ui.label(RichText::new(tr.t("Die Bibliothek darf nicht auf der Karte liegen.")).color(fb(ui, ROT)));
                }
                if ui
                    .add_enabled(
                        !laeuft,
                        egui::Checkbox::new(&mut self.nur_gesicherte, tr.t("nur gesicherte Aufnahmen")),
                    )
                    .changed()
                {
                    self.plan = None;
                }
                if self.nur_gesicherte
                    && ui
                        .add_enabled(
                            !laeuft,
                            egui::Checkbox::new(&mut self.telemetrie, tr.t("von ungesicherten nur die Telemetrie übernehmen")),
                        )
                        .on_hover_text(tr.t(
                            "GPS und Tempo als kleine Begleitdatei – Karte und Fahrten bleiben vollständig, ohne das Video zu kopieren.",
                        ))
                        .changed()
                {
                    self.plan = None;
                }
                ui.horizontal(|ui| {
                    ui.label(tr.t("Ordner in der Bibliothek"));
                    let vorher = self.struktur;
                    ui.add_enabled_ui(!laeuft, |ui| {
                        egui::ComboBox::from_id_salt("import_struktur")
                            .selected_text(struktur_text(tr, self.struktur))
                            .show_ui(ui, |ui| {
                                for s in Struktur::ALLE {
                                    ui.selectable_value(&mut self.struktur, s, struktur_text(tr, s));
                                }
                            });
                    });
                    if self.struktur != vorher {
                        self.plan = None;
                    }
                });
                let ziel_ok = self.ziel.as_ref().is_some_and(|z| !z.starts_with(&self.karte.pfad));
                if self.plan.is_none()
                    && ui
                        .add_enabled(ziel_ok && !laeuft, egui::Button::new(tr.t("Prüfen, was zu kopieren ist")))
                        .clicked()
                {
                    self.planen(ctx);
                }
                if self.lauf.is_some() && self.plan.is_none() {
                    ui.spinner();
                }
                if let Some(p) = &self.plan {
                    ui.label(tr.tf(
                        "{n} Dateien ({g}) zu kopieren",
                        &[("n", p.kopien.len().to_string()), ("g", tr.groesse(p.bytes()))],
                    ));
                    if !p.schon_da.is_empty() {
                        ui.label(
                            RichText::new(tr.tn(
                                "{n} Datei schon in der Bibliothek",
                                "{n} Dateien schon in der Bibliothek",
                                p.schon_da.len(),
                            ))
                            .weak(),
                        );
                    }
                    if !p.telemetrie.is_empty() {
                        ui.label(
                            RichText::new(tr.tn(
                                "Telemetrie von {n} ungesicherten Aufnahme wird übernommen",
                                "Telemetrie von {n} ungesicherten Aufnahmen wird übernommen",
                                p.telemetrie.len(),
                            ))
                            .weak(),
                        );
                    }
                    if p.ungesichert > 0 {
                        ui.label(
                            RichText::new(tr.tn(
                                "{n} ungesichertes Video bleibt auf der Karte",
                                "{n} ungesicherte Videos bleiben auf der Karte",
                                p.ungesichert,
                            ))
                            .weak(),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !laeuft && !p.kopien.is_empty() && self.bericht.is_none(),
                                egui::Button::new(RichText::new(tr.t("Importieren")).strong()),
                            )
                            .clicked()
                        {
                            starten = true;
                        }
                        if self.lauf.is_some() && ui.button(tr.t("Abbrechen")).clicked() {
                            self.abbrechen.store(true, Ordering::Relaxed);
                        }
                    });
                }
                if let Some(f) = self.stand.as_ref().filter(|_| laeuft || self.bericht.is_some()) {
                    ui.add(egui::ProgressBar::new(f.anteil()).text(fortschritt_text(tr, f)));
                    if f.schritt != ImportSchritt::Fertig && !f.name.is_empty() {
                        let was = match f.schritt {
                            ImportSchritt::Gps => tr.t("GPS-Daten werden ausgelesen und gespeichert"),
                            _ => tr.t("wird kopiert und geprüft"),
                        };
                        ui.label(RichText::new(format!("{}: {was}", f.name)).weak().small());
                    }
                }
                if let Some(b) = &self.bericht {
                    let farbe = fb(ui, if b.fehler.is_empty() && !b.abgebrochen { GRUEN } else { ORANGE });
                    ui.label(
                        RichText::new(tr.tf("{n} Dateien kopiert und geprüft", &[("n", b.kopiert.len().to_string())]))
                            .color(farbe),
                    );
                    if b.telemetrie > 0 {
                        ui.label(
                            RichText::new(tr.tn(
                                "{n} Begleitdatei mit Telemetrie geschrieben",
                                "{n} Begleitdateien mit Telemetrie geschrieben",
                                b.telemetrie,
                            ))
                            .color(fb(ui, GRUEN)),
                        );
                    }
                    if b.ohne_telemetrie > 0 {
                        ui.label(
                            RichText::new(tr.tn(
                                "{n} Aufnahme ohne GPS – wird nicht mehr angeboten",
                                "{n} Aufnahmen ohne GPS – werden nicht mehr angeboten",
                                b.ohne_telemetrie,
                            ))
                            .weak(),
                        );
                    }
                    if b.abgebrochen {
                        ui.label(
                            RichText::new(tr.t("Abgebrochen – erneut prüfen und importieren setzt fort."))
                                .color(fb(ui, ORANGE)),
                        );
                    }
                    for (p, e) in b.fehler.iter().take(8) {
                        ui.label(RichText::new(format!("{}: {e}", p.display())).color(fb(ui, ROT)));
                    }
                    let importierte = self.plan.as_ref().map(|p| importierte(p, b)).unwrap_or_default();
                    ui.horizontal(|ui| {
                        if let Some(z) = &self.ziel
                            && ui.button(tr.t("Bibliothek öffnen")).clicked()
                        {
                            wunsch = Some(Wunsch::Oeffnen(z.clone()));
                        }
                        if ui.button(tr.t("Erneut prüfen")).clicked() {
                            self.planen(ctx);
                        }
                        let frei = !laeuft && !matches!(self.schreiben, Some(Schreiben::Rueckfrage(..)));
                        if !importierte.is_empty()
                            && ui
                                .add_enabled(frei, egui::Button::new(tr.t("Von der Karte löschen …")))
                                .on_hover_text(tr.t(
                                    "Löscht die eben importierten Dateien von der Karte – jede wird vorher mit ihrer Kopie verglichen, und erst nach einer Warnung, die du bestätigen musst.",
                                ))
                                .clicked()
                        {
                            loeschen_nach_import = Some(importierte);
                        }
                    });
                }
                self.schreiben_zeigen(ui, tr, laeuft);
            });
        if starten {
            self.importieren(ctx);
        }
        if let Some(v) = loeschen_nach_import {
            self.schreiben = Some(Schreiben::Rueckfrage(v, false));
        }
        if laeuft || starten || self.schreiben_laeuft() {
            offen = true;
        }
        self.offen = offen;
        wunsch
    }
}

/// Was nach dem Import von der Karte gelöscht werden darf: was jetzt kopiert und geprüft ist und was schon in der
/// Bibliothek lag. Vor dem Löschen vergleicht [`dp_import::leeren`] jede Datei noch einmal mit ihrer Kopie.
fn importierte(plan: &Plan, b: &Bericht) -> Vec<Kopie> {
    let kopiert: std::collections::HashSet<&PathBuf> = b.kopiert.iter().collect();
    plan.kopien.iter().filter(|k| kopiert.contains(&k.ziel)).chain(&plan.schon_da).cloned().collect()
}

/// Text im Fortschrittsbalken des Imports.
fn fortschritt_text(tr: &Uebersetzer, f: &Fortschritt) -> String {
    match f.schritt {
        ImportSchritt::Kopieren => tr.tf(
            "Kopieren: Datei {i} von {n} – {b} / {g}",
            &[
                ("i", (f.datei + 1).to_string()),
                ("n", f.dateien.to_string()),
                ("b", tr.groesse(f.bytes)),
                ("g", tr.groesse(f.bytes_gesamt)),
            ],
        ),
        ImportSchritt::Gps => tr.tf(
            "GPS-Daten speichern: {i} von {n}",
            &[("i", (f.telemetrie + 1).to_string()), ("n", f.telemetrie_gesamt.to_string())],
        ),
        ImportSchritt::Fertig => tr.t("Fertig").to_owned(),
    }
}

fn struktur_text(tr: &Uebersetzer, s: Struktur) -> String {
    match s {
        Struktur::Flach => tr.t("nur die Dateien, ohne Unterordner"),
        Struktur::Datum => tr.t("Jahr/Monat/Tag"),
        Struktur::Monat => tr.t("Jahr/Monat"),
        Struktur::WieKarte => tr.t("wie auf der Karte"),
    }
    .to_owned()
}

/// Was die Kamera als Nächstes überschreibt und wie lange es noch dauert (L-2.7).
fn schaetzung_zeigen(ui: &mut egui::Ui, tr: &Uebersetzer, s: &Schaetzung) {
    let Some((t, _)) = &s.naechste else { return };
    ui.label(tr.tf("Als Nächstes überschreibt die Kamera die Aufnahme von {t}.", &[("t", crate::texte::uhrzeit(*t))]));
    let text = match (s.bis_ueberschreiben_s(), s.ring_s()) {
        (Some(b), _) if b < 60.0 => {
            tr.t("Die Karte ist voll – die Kamera überschreibt schon jetzt bei jeder Fahrt.").to_owned()
        }
        (Some(b), Some(r)) => tr.tf(
            "Frei: {g}, reicht für etwa {d} Fahrt. Nach etwa {r} ist alles Ungesicherte ersetzt.",
            &[("g", tr.groesse(s.frei.unwrap_or(0))), ("d", tr.ungefaehr(b)), ("r", tr.ungefaehr(r))],
        ),
        _ => tr.t("Zu wenige Aufnahmen, um die Restzeit zu schätzen.").to_owned(),
    };
    ui.label(RichText::new(text).weak());
}

/// Kopf der Warnung vor dem Löschen von der Karte.
fn warnung_kopf(ui: &mut egui::Ui, tr: &Uebersetzer) {
    ui.set_max_width(520.0);
    ui.label(RichText::new(tr.t("Gesicherte Videos von der Karte löschen")).heading().color(fb(ui, ROT)));
    ui.add_space(4.0);
    ui.label(tr.t(
        "Gelöscht werden nur Videos aus den Gesichert-Ordnern der Karte (z. B. RO, Event, SavedClips), deren Kopie schon in der Bibliothek liegt – auch wenn sie dort inzwischen verschoben wurde. Jede Datei wird unmittelbar vorher mit ihrer Kopie verglichen; weicht sie ab, bleibt sie auf der Karte. Daueraufnahmen, Parkmodus und Fotos bleiben immer.",
    ));
    ui.label(
        RichText::new(tr.t("Gelöschte Dateien lassen sich nicht wiederherstellen.")).strong().color(fb(ui, ORANGE)),
    );
    ui.add_space(6.0);
}
