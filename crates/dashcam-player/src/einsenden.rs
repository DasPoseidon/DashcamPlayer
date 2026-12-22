//! Einsenden eines Zuschnitts an einen Kanal (Lastenheft L-14). Kanäle sind JSON-Dateien im Ordner
//! `kanaele/` der Einstellungen (siehe `docs/08-Einsendung.md`); nichts wird ohne Klick auf „Senden“ übertragen.

use dc_heuristik::Rolle;
use dp_bibliothek::{Bibliothek, Fahrt, zeit};
use dp_einsendung::gemerkt::{Gemerkt, JeKanal, jetzt};
use dp_einsendung::{AngabeArt, Einsendung, Historie, Kanal, Problem, Status, pruefen};
use dp_l10n::Uebersetzer;
use egui::RichText;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Ordner der Kanalbeschreibungen.
pub fn kanal_ordner() -> Option<PathBuf> {
    crate::pfade::konfig().map(|d| d.join("kanaele"))
}

/// Beispiel für `docs/08-Einsendung.md` und den Knopf „Beispiel anlegen“ – sendet an eine Testadresse.
pub const BEISPIEL: &str = r#"{
  "name": "Beispielkanal (Test)",
  "beschreibung": "Vorlage für eigene Kanäle – sendet an eine Testadresse.",
  "bedingungen": {
    "version": "1",
    "text": "Ich habe das Video selbst aufgenommen und darf es weitergeben.",
    "url": "https://example.org/bedingungen"
  },
  "vorgaben": { "max_dauer_s": 120, "max_mb": 500, "endungen": ["mp4"] },
  "angaben": [
    { "schluessel": "name", "bezeichnung": "Name" },
    { "schluessel": "email", "bezeichnung": "E-Mail", "art": "email", "pflicht": true },
    { "schluessel": "anonym", "bezeichnung": "Anonym veröffentlichen", "art": "ja_nein" },
    { "schluessel": "wuensche", "bezeichnung": "Wünsche", "art": "mehrzeilig" }
  ],
  "ziel": {
    "art": "http",
    "url": "https://example.org/upload",
    "datei_feld": "video",
    "begleitdatei_feld": "telemetrie",
    "felder": {
      "name": "{name}", "email": "{email}", "anonym": "{anonym}", "nachricht": "{wuensche}",
      "ort": "{ort}", "lat": "{lat}", "lon": "{lon}", "datum": "{datum}", "uhrzeit": "{uhrzeit}",
      "perspektive": "{rolle}", "versatz_s": "{versatz_s}"
    }
  }
}
"#;

/// Stand eines Sendevorgangs: gesendete Bytes der laufenden Datei, deren Größe, ihre Nummer, Ergebnisse (wenn
/// fertig; je Datei, beim ersten Fehler endet es).
#[cfg(feature = "online-karte")]
type Sendestand = (u64, u64, usize, Option<Vec<Result<dp_einsendung::Quittung, String>>>);

/// Laufender Sendevorgang (eine oder mehrere Perspektiven nacheinander).
#[cfg(feature = "online-karte")]
struct Senden {
    stand: std::sync::Arc<std::sync::Mutex<Sendestand>>,
    abbrechen: std::sync::Arc<std::sync::atomic::AtomicBool>,
    kanal: String,
    /// Kennung der Einsendung (`{einsendung}`).
    einsendung: String,
    /// Gesendete Dateien in Reihenfolge.
    dateien: Vec<PathBuf>,
    /// Neu angelegte wiederaufnehmbare Uploads (Nummer der Datei, Adresse), noch nicht gemerkt.
    angelegt: std::sync::Arc<std::sync::Mutex<Vec<(usize, String)>>>,
}

/// Ergebnis von „Kanal von Adresse hinzufügen“ (läuft im Hintergrund).
#[cfg(feature = "online-karte")]
type Abruf = std::sync::Arc<std::sync::Mutex<Option<Result<(Kanal, String), String>>>>;

pub struct Dialog {
    pub offen: bool,
    kanaele: Vec<Kanal>,
    ladefehler: Vec<String>,
    gewaehlt: usize,
    /// Gewählte Perspektiven; `None`: alle.
    rollen: Option<Vec<Rolle>>,
    angaben: BTreeMap<String, String>,
    angaben_fuer: Option<String>,
    meldung: Option<(String, bool)>,
    /// Werte des aktiven Profils für die Vorlagen (`{profil}`, `{kamera}`, `{zeitzone}`, `{zeit_utc}`).
    pub profilwerte: BTreeMap<String, String>,
    /// Kennung der Einsendung für genau diese Dateien – bleibt bis zum vollständigen Senden, damit ein Fortsetzen
    /// dieselbe Einsendung ergänzt.
    einsendung: Option<(String, Vec<PathBuf>)>,
    /// Adresse für „Kanal von Adresse hinzufügen“.
    abruf_url: String,
    #[cfg(feature = "online-karte")]
    abruf: Option<Abruf>,
    #[cfg(feature = "online-karte")]
    senden: Option<Senden>,
}

/// Neue Kennung für eine Einsendung (16 Hexziffern, zufällig).
fn neue_kennung() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.write_u32(std::process::id());
    format!("{:016x}", h.finish())
}

/// Problem für die Oberfläche.
fn problem_text(tr: &Uebersetzer, p: &Problem) -> String {
    match p {
        Problem::ZuLang { dauer_s, max_s } => {
            tr.tf("Zu lang: {d} (höchstens {m})", &[("d", tr.dauer(*dauer_s)), ("m", tr.dauer(*max_s))])
        }
        Problem::ZuKurz { dauer_s, min_s } => {
            tr.tf("Zu kurz: {d} (mindestens {m})", &[("d", tr.dauer(*dauer_s)), ("m", tr.dauer(*min_s))])
        }
        Problem::ZuGross { mb, max_mb } => {
            tr.tf("Zu groß: {g} MB (höchstens {m} MB)", &[("g", tr.zahl(*mb, 1)), ("m", tr.zahl(*max_mb, 0))])
        }
        Problem::Format { endung, erlaubt } => tr.tf(
            "Format .{e} wird nicht angenommen (erlaubt: {l})",
            &[("e", endung.clone()), ("l", erlaubt.join(", "))],
        ),
        Problem::Fehlt(a) => tr.tf("Angabe fehlt: {a}", &[("a", a.clone())]),
        Problem::EmailUngueltig(a) => tr.tf("Keine gültige E-Mail-Adresse: {a}", &[("a", a.clone())]),
        Problem::BedingungenOffen => tr.t("Bedingungen noch nicht bestätigt").to_owned(),
        Problem::DateiFehlt(p) => tr.tf("Datei fehlt: {p}", &[("p", p.display().to_string())]),
    }
}

/// Automatische Werte für die Vorlagen.
fn werte(fahrt: &Fahrt, bib: &Bibliothek, rolle: Rolle, ort: Option<String>) -> BTreeMap<String, String> {
    let (j, mo, t, h, mi, s) = zeit::zerlegen(fahrt.start_s);
    let mut w = BTreeMap::new();
    w.insert("datum".into(), format!("{j:04}-{mo:02}-{t:02}"));
    w.insert("uhrzeit".into(), format!("{h:02}:{mi:02}:{s:02}"));
    w.insert("dauer_s".into(), format!("{:.1}", fahrt.dauer_s));
    w.insert("rolle".into(), rolle.name().to_owned());
    w.insert("ort".into(), ort.unwrap_or_default());
    if let Some(p) = fahrt.gps.first() {
        w.insert("lat".into(), format!("{:.6}", p.lat));
        w.insert("lon".into(), format!("{:.6}", p.lon));
    }
    // Versatz des Zuschnitts in der Originalfahrt (s)
    if let Some(o) =
        bib.fahrten.iter().find(|o| !o.zuschnitt && o.start_s <= fahrt.start_s && fahrt.start_s < o.start_s + o.dauer_s)
    {
        w.insert("versatz_s".into(), format!("{:.1}", fahrt.start_s - o.start_s));
    }
    w
}

impl Dialog {
    pub fn neu() -> Self {
        let (kanaele, ladefehler) = kanal_ordner().map(|o| dp_einsendung::kanaele_laden(&o)).unwrap_or_default();
        Self {
            offen: true,
            kanaele,
            ladefehler,
            gewaehlt: 0,
            rollen: None,
            angaben: BTreeMap::new(),
            angaben_fuer: None,
            meldung: None,
            profilwerte: BTreeMap::new(),
            einsendung: None,
            abruf_url: String::new(),
            #[cfg(feature = "online-karte")]
            abruf: None,
            #[cfg(feature = "online-karte")]
            senden: None,
        }
    }

    fn neu_laden(&mut self) {
        let (k, f) = kanal_ordner().map(|o| dp_einsendung::kanaele_laden(&o)).unwrap_or_default();
        (self.kanaele, self.ladefehler) = (k, f);
        self.gewaehlt = self.gewaehlt.min(self.kanaele.len().saturating_sub(1));
        self.angaben_fuer = None;
    }

    /// Zeigt den Dialog für den Zuschnitt `fahrt`. `ort`: Ortsangabe (aus der Offline-Karte).
    #[allow(clippy::too_many_arguments)]
    pub fn zeigen(
        &mut self,
        ctx: &egui::Context,
        tr: &Uebersetzer,
        fahrt: &Fahrt,
        bib: &Bibliothek,
        ort: Option<String>,
        gemerkt: &mut Gemerkt,
        historie: &mut Historie,
    ) {
        let mut offen = self.offen;
        egui::Window::new(tr.t("Einsenden"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .default_width(520.0)
            .vscroll(true)
            .max_height((ctx.content_rect().height() - 80.0).max(200.0))
            .show(ctx, |ui| self.inhalt(ui, tr, fahrt, bib, ort, gemerkt, historie));
        self.offen = offen;
    }

    #[allow(clippy::too_many_arguments)]
    fn inhalt(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        fahrt: &Fahrt,
        bib: &Bibliothek,
        ort: Option<String>,
        gemerkt: &mut Gemerkt,
        historie: &mut Historie,
    ) {
        let fb = |ui: &egui::Ui, c| crate::farben::fb(ui, c);
        for f in &self.ladefehler {
            ui.label(RichText::new(f).color(fb(ui, crate::zeitleiste::ROT)).small());
        }
        if self.kanaele.is_empty() {
            ui.label(
                tr.t("Noch keine Kanäle eingerichtet. Ein Kanal ist eine Beschreibungsdatei (JSON) in diesem Ordner:"),
            );
            if let Some(o) = kanal_ordner() {
                ui.label(RichText::new(o.display().to_string()).monospace());
                ui.horizontal(|ui| {
                    if ui.button(tr.t("Beispiel anlegen")).clicked() {
                        let ergebnis = std::fs::create_dir_all(&o)
                            .and_then(|()| std::fs::write(o.join("beispiel.json"), BEISPIEL));
                        self.meldung = ergebnis.err().map(|e| (e.to_string(), true));
                        self.neu_laden();
                    }
                    if ui.button(tr.t("Neu laden")).clicked() {
                        self.neu_laden();
                    }
                });
            }
            self.abruf_zeigen(ui, tr);
            self.meldung_zeigen(ui);
            return;
        }
        // Kanal und Perspektiven
        ui.horizontal(|ui| {
            ui.label(tr.t("Kanal"));
            egui::ComboBox::from_id_salt("kanal").selected_text(&self.kanaele[self.gewaehlt].name).show_ui(ui, |ui| {
                for (i, k) in self.kanaele.iter().enumerate() {
                    ui.selectable_value(&mut self.gewaehlt, i, &k.name);
                }
            });
            if ui.small_button(tr.t("Neu laden")).clicked() {
                self.neu_laden();
            }
            #[cfg(feature = "online-karte")]
            if let Some(q) = self.kanaele[self.gewaehlt].quelle.clone()
                && self.abruf.is_none()
                && ui
                    .small_button(tr.t("Aktualisieren"))
                    .on_hover_text(tr.tf("Beschreibung neu holen von {url}", &[("url", q.clone())]))
                    .clicked()
            {
                self.abruf_starten(ui.ctx(), q);
            }
        });
        let alle: Vec<Rolle> = fahrt.spuren.iter().map(|s| s.rolle).collect();
        let mut wahl: Vec<Rolle> = match &self.rollen {
            Some(v) => alle.iter().copied().filter(|r| v.contains(r)).collect(),
            None => alle.clone(),
        };
        if alle.len() > 1 {
            ui.horizontal(|ui| {
                ui.label(tr.t("Perspektiven"));
                for r in &alle {
                    let mut an = wahl.contains(r);
                    if ui.checkbox(&mut an, tr.t(r.name())).changed() {
                        wahl = alle.iter().copied().filter(|x| if x == r { an } else { wahl.contains(x) }).collect();
                        self.rollen = Some(wahl.clone());
                    }
                }
            });
        }
        let k = self.kanaele[self.gewaehlt].clone();
        if !k.beschreibung.is_empty() {
            ui.label(RichText::new(&k.beschreibung).weak());
        }
        // Gemerkte Angaben übernehmen, wenn der Kanal gewechselt hat
        if self.angaben_fuer.as_deref() != Some(&k.name) {
            self.angaben = gemerkt.kanal(&k.name).angaben;
            self.angaben_fuer = Some(k.name.clone());
        }
        let mut je = gemerkt.kanal(&k.name);
        // Bedingungen (L-14.4)
        if let Some(b) = &k.bedingungen {
            ui.separator();
            ui.label(RichText::new(tr.t("Bedingungen des Kanals")).strong());
            if !b.text.is_empty() {
                ui.label(&b.text);
            }
            if let Some(u) = &b.url {
                ui.hyperlink_to(tr.t("Vollständige Bedingungen"), u);
            }
            let mut ok = je.bestaetigt.as_ref().is_some_and(|(v, _)| *v == b.version);
            if ui
                .checkbox(&mut ok, tr.tf("Gelesen und einverstanden (Fassung {v})", &[("v", b.version.clone())]))
                .changed()
            {
                je.bestaetigt = ok.then(|| (b.version.clone(), jetzt()));
                gemerkt.setzen(&k.name, je.clone());
                self.meldung = gemerkt.speichern().err().map(|e| (e, true));
            }
        }
        // Angaben (L-14.6)
        if !k.angaben.is_empty() {
            ui.separator();
            egui::Grid::new("angaben").num_columns(2).show(ui, |ui| {
                for a in &k.angaben {
                    ui.label(if a.pflicht { format!("{} *", a.bezeichnung) } else { a.bezeichnung.clone() });
                    let w = self.angaben.entry(a.schluessel.clone()).or_default();
                    match a.art {
                        AngabeArt::Text | AngabeArt::Email => {
                            ui.add(egui::TextEdit::singleline(w).desired_width(300.0));
                        }
                        AngabeArt::Mehrzeilig => {
                            ui.add(egui::TextEdit::multiline(w).desired_rows(3).desired_width(300.0));
                        }
                        AngabeArt::JaNein => {
                            let mut an = w == "ja";
                            if ui.checkbox(&mut an, "").changed() {
                                *w = if an { "ja" } else { "nein" }.into();
                            }
                        }
                        AngabeArt::Auswahl => {
                            egui::ComboBox::from_id_salt(&a.schluessel).selected_text(w.clone()).show_ui(ui, |ui| {
                                for v in &a.werte {
                                    ui.selectable_value(w, v.clone(), v);
                                }
                            });
                        }
                    }
                    ui.end_row();
                }
            });
        }
        // Was gesendet wird: je gewählte Perspektive die Videodatei
        let mut teile: Vec<(Rolle, PathBuf, f64)> = Vec::new();
        for r in &wahl {
            let Some(spur) = fahrt.spuren.iter().find(|s| s.rolle == *r) else { continue };
            let Some(teil) = spur.teile.first() else { continue };
            if let dp_bibliothek::Quelle::Datei(video) = &bib.clips[teil.clip].quelle {
                teile.push((*r, video.clone(), teil.dauer_s));
            }
        }
        ui.separator();
        if teile.is_empty() {
            ui.label(tr.t("Keine Perspektive mit Videodatei gewählt."));
            self.meldung_zeigen(ui);
            self.abruf_zeigen(ui, tr);
            return;
        }
        let videos: Vec<PathBuf> = teile.iter().map(|t| t.1.clone()).collect();
        // Kennung: die eines angefangenen Uploads dieser Dateien, sonst die gemerkte, sonst neu
        let mut kennung = videos
            .iter()
            .find_map(|v| historie.offen_fuer(&k.name, v).and_then(|o| o.einsendung.clone()))
            .or_else(|| self.einsendung.as_ref().filter(|(_, v)| *v == videos).map(|(i, _)| i.clone()))
            .unwrap_or_else(neue_kennung);
        let mut schon = historie.gesendet_in(&k.name, &kennung);
        if videos.iter().all(|v| schon.contains(v)) {
            // alles schon angekommen: ein neues Senden ist eine neue Einsendung
            kennung = neue_kennung();
            schon.clear();
        }
        self.einsendung = Some((kennung.clone(), videos.clone()));
        let anzahl = teile.len();
        let mut einsendungen: Vec<Einsendung> = Vec::new();
        for (n, (rolle, video, dauer_s)) in teile.iter().enumerate() {
            let begleit = dc_begleit::pfad_fuer(video);
            let mut werte = werte(fahrt, bib, *rolle, ort.clone());
            werte.extend(self.profilwerte.clone());
            werte.extend(self.angaben.clone());
            werte.insert(
                "datei".into(),
                video.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            );
            werte.insert("kanal".into(), k.name.clone());
            werte.insert("einsendung".into(), kennung.clone());
            werte.insert("nummer".into(), (n + 1).to_string());
            werte.insert("anzahl".into(), anzahl.to_string());
            if let Some(b) = &k.bedingungen {
                werte.insert("bedingungen_version".into(), b.version.clone());
            }
            einsendungen.push(Einsendung {
                video: video.clone(),
                begleitdatei: begleit.is_file().then_some(begleit),
                dauer_s: *dauer_s,
                werte,
            });
        }
        for e in &einsendungen {
            let fertig = schon.contains(&e.video);
            let text = RichText::new(e.video.display().to_string()).monospace().small();
            ui.label(if fertig { text.weak().strikethrough() } else { text });
        }
        if !schon.is_empty() {
            ui.label(
                RichText::new(tr.tf(
                    "{n} von {m} Dateien sind schon angekommen – es geht mit den übrigen weiter.",
                    &[("n", schon.len().to_string()), ("m", anzahl.to_string())],
                ))
                .weak()
                .small(),
            );
        }
        if k.telemetrie && einsendungen.iter().any(|e| e.begleitdatei.is_some()) {
            ui.label(RichText::new(tr.t("Telemetrie (Begleitdatei) wird mitgesendet.")).weak().small());
        }
        let mut probleme: Vec<Problem> = Vec::new();
        for e in &einsendungen {
            for p in pruefen(&k, e, je.bestaetigt.as_ref().map(|(v, _)| v.as_str())) {
                if !probleme.contains(&p) {
                    probleme.push(p);
                }
            }
        }
        for p in &probleme {
            ui.label(RichText::new(problem_text(tr, p)).color(fb(ui, crate::zeitleiste::ORANGE)));
        }
        if schon.is_empty() && videos.iter().any(|v| historie.schon_gesendet(&k.name, v)) {
            ui.label(
                RichText::new(tr.t("Schon einmal an diesen Kanal gesendet.")).color(fb(ui, crate::zeitleiste::ORANGE)),
            );
        }
        // Senden (L-14.8: nur auf Klick)
        if let Some(adresse) = k.mailto(&einsendungen[0].werte) {
            if ui.add_enabled(probleme.is_empty(), egui::Button::new(tr.t("E-Mail-Programm öffnen"))).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(adresse));
                je.angaben = self.angaben.clone();
                gemerkt.setzen(&k.name, je.clone());
                let mut f = gemerkt.speichern().err();
                for v in &videos {
                    let h = historie.hinzufuegen(dp_einsendung::Eintrag {
                        zeit: jetzt(),
                        kanal: k.name.clone(),
                        datei: v.clone(),
                        status: Status::EmailGeoeffnet,
                        quittung: String::new(),
                        einsendung: Some(kennung.clone()),
                    });
                    f = f.or(h.err());
                }
                let liste = videos.iter().map(|v| v.display().to_string()).collect::<Vec<_>>().join(", ");
                self.meldung = f.map(|x| (x, true)).or_else(|| {
                    Some((tr.t("Bitte das Video im E-Mail-Programm anhängen:").to_owned() + " " + &liste, false))
                });
                self.einsendung = None;
            }
        } else {
            let rest: Vec<Einsendung> = einsendungen.into_iter().filter(|e| !schon.contains(&e.video)).collect();
            self.http_senden(ui, tr, &k, rest, &kennung, !schon.is_empty(), &probleme, gemerkt, &mut je, historie);
        }
        self.meldung_zeigen(ui);
        self.abruf_zeigen(ui, tr);
        // Historie (L-14.7)
        egui::CollapsingHeader::new(tr.t("Bisherige Einsendungen")).id_salt("historie").show(ui, |ui| {
            if historie.eintraege.is_empty() {
                ui.label(RichText::new(tr.t("Noch keine.")).weak());
            }
            for e in historie.eintraege.iter().rev().take(30) {
                let status = match e.status {
                    Status::Gesendet => tr.t("gesendet"),
                    Status::Fehler => tr.t("Fehler"),
                    Status::Abgebrochen => tr.t("abgebrochen"),
                    Status::EmailGeoeffnet => tr.t("E-Mail geöffnet"),
                };
                let datei = e.datei.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(format!("{} · {} · {datei} · {status}", crate::texte::uhrzeit(e.zeit as f64), e.kanal));
                if !e.quittung.is_empty() {
                    ui.label(RichText::new(&e.quittung).weak().small());
                }
            }
        });
    }

    /// „Kanal von Adresse hinzufügen“: Beschreibung (JSON) holen und im Kanalordner ablegen – nur auf Klick.
    #[cfg(feature = "online-karte")]
    fn abruf_zeigen(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        // Ergebnis eines laufenden Abrufs übernehmen
        let fertig = self.abruf.as_ref().and_then(|a| a.lock().ok().and_then(|mut x| x.take()));
        if let Some(r) = fertig {
            self.abruf = None;
            self.meldung = Some(match r {
                Ok((k, json)) => match kanal_ordner() {
                    Some(o) => {
                        let ergebnis = std::fs::create_dir_all(&o)
                            .and_then(|()| std::fs::write(o.join(dp_einsendung::kanal_dateiname(&k.name)), json));
                        match ergebnis {
                            Ok(()) => {
                                self.neu_laden();
                                if let Some(i) = self.kanaele.iter().position(|x| x.name == k.name) {
                                    self.gewaehlt = i;
                                }
                                self.abruf_url.clear();
                                (tr.tf("Kanal „{name}“ übernommen.", &[("name", k.name.clone())]), false)
                            }
                            Err(f) => (f.to_string(), true),
                        }
                    }
                    None => (tr.t("Kein Ordner für Kanäle gefunden.").to_owned(), true),
                },
                Err(f) => (f, true),
            });
        }
        egui::CollapsingHeader::new(tr.t("Kanal von Adresse hinzufügen")).id_salt("kanal_abruf").show(ui, |ui| {
            ui.label(
                RichText::new(tr.t(
                    "Manche Kanäle stellen ihre Beschreibung unter einer Adresse bereit. Sie wird nur auf Klick geholt \
                     und im Kanalordner abgelegt.",
                ))
                .weak()
                .small(),
            );
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.abruf_url).hint_text("https://…").desired_width(300.0));
                let geht = self.abruf.is_none() && self.abruf_url.trim().starts_with("http");
                if ui.add_enabled(geht, egui::Button::new(tr.t("Abrufen"))).clicked() {
                    let url = self.abruf_url.trim().to_owned();
                    self.abruf_starten(ui.ctx(), url);
                }
                if self.abruf.is_some() {
                    ui.spinner();
                }
            });
        });
    }

    #[cfg(feature = "online-karte")]
    fn abruf_starten(&mut self, ctx: &egui::Context, url: String) {
        let ergebnis: Abruf = Default::default();
        let (e, ctx) = (ergebnis.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = dp_einsendung::kanal_abrufen(&url, crate::karte::USER_AGENT);
            if let Ok(mut x) = e.lock() {
                *x = Some(r);
            }
            ctx.request_repaint();
        });
        self.abruf = Some(ergebnis);
    }

    #[cfg(not(feature = "online-karte"))]
    fn abruf_zeigen(&mut self, _: &mut egui::Ui, _: &Uebersetzer) {
        let _ = &self.abruf_url;
    }

    fn meldung_zeigen(&self, ui: &mut egui::Ui) {
        if let Some((m, fehler)) = &self.meldung {
            let c = if *fehler { crate::zeitleiste::ROT } else { crate::zeitleiste::GRUEN };
            ui.label(RichText::new(m).color(crate::farben::fb(ui, c)));
        }
    }

    #[cfg(feature = "online-karte")]
    #[allow(clippy::too_many_arguments)]
    fn http_senden(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        k: &Kanal,
        rest: Vec<Einsendung>,
        kennung: &str,
        teilweise: bool,
        probleme: &[Problem],
        gemerkt: &mut Gemerkt,
        je: &mut JeKanal,
        historie: &mut Historie,
    ) {
        use std::sync::atomic::Ordering;
        let tus = matches!(k.ziel, dp_einsendung::Ziel::Tus { .. });
        match &self.senden {
            None => {
                // angefangene Uploads dieser Dateien an diesen Kanal (L-14.8)
                let offen: Vec<Option<(String, u64)>> = rest
                    .iter()
                    .map(|e| historie.offen_fuer(&k.name, &e.video).filter(|_| tus).map(|o| (o.url.clone(), o.zeit)))
                    .collect();
                let seit = offen.iter().flatten().map(|o| o.1).min();
                let mut los = false;
                ui.horizontal(|ui| {
                    let weiter = seit.is_some() || teilweise;
                    let text = if weiter { tr.t("Fortsetzen") } else { tr.t("Senden") };
                    let text = if rest.len() > 1 && !weiter {
                        tr.tf("{n} Dateien senden", &[("n", rest.len().to_string())])
                    } else {
                        text.to_owned()
                    };
                    if ui.add_enabled(probleme.is_empty(), egui::Button::new(RichText::new(text).strong())).clicked() {
                        los = true;
                    }
                    if weiter {
                        if let Some(zeit) = seit {
                            ui.label(
                                RichText::new(tr.tf(
                                    "Angefangen {zeit} – geht an der abgebrochenen Stelle weiter.",
                                    &[("zeit", crate::texte::uhrzeit(zeit as f64))],
                                ))
                                .weak()
                                .small(),
                            );
                        }
                        if ui.small_button(tr.t("Neu beginnen")).clicked() {
                            for e in &rest {
                                if let Err(f) = historie.offen_entfernen(&k.name, &e.video) {
                                    self.meldung = Some((f, true));
                                }
                            }
                            self.einsendung = None;
                        }
                    }
                });
                if los {
                    je.angaben = self.angaben.clone();
                    gemerkt.setzen(&k.name, je.clone());
                    self.meldung = gemerkt.speichern().err().map(|x| (x, true));
                    let stand = std::sync::Arc::new(std::sync::Mutex::new((0, 0, 0, None)));
                    let abbrechen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let angelegt = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
                    let dateien: Vec<PathBuf> = rest.iter().map(|e| e.video.clone()).collect();
                    let fortsetzen: Vec<Option<String>> = offen.into_iter().map(|o| o.map(|o| o.0)).collect();
                    let (st, ab, an, kanal, ctx) =
                        (stand.clone(), abbrechen.clone(), angelegt.clone(), k.clone(), ui.ctx().clone());
                    std::thread::spawn(move || {
                        let mut ergebnisse = Vec::new();
                        for (i, e) in rest.iter().enumerate() {
                            if let Ok(mut s) = st.lock() {
                                (s.0, s.1, s.2) = (0, 0, i);
                            }
                            let mut melden = |f: dp_einsendung::Fortschritt| {
                                if let Ok(mut s) = st.lock() {
                                    (s.0, s.1) = (f.bytes, f.gesamt);
                                }
                                ctx.request_repaint();
                            };
                            let mut merken = |o: &str| {
                                if let Ok(mut a) = an.lock() {
                                    a.push((i, o.to_owned()));
                                }
                                ctx.request_repaint();
                            };
                            let r = dp_einsendung::senden_mit(
                                &kanal,
                                e,
                                crate::karte::USER_AGENT,
                                &ab,
                                &mut melden,
                                fortsetzen[i].as_deref(),
                                &mut merken,
                            );
                            let fehler = r.is_err();
                            ergebnisse.push(r);
                            if fehler {
                                break;
                            }
                        }
                        if let Ok(mut s) = st.lock() {
                            s.3 = Some(ergebnisse);
                        }
                        ctx.request_repaint();
                    });
                    self.senden = Some(Senden {
                        stand,
                        abbrechen,
                        kanal: k.name.clone(),
                        einsendung: kennung.to_owned(),
                        dateien,
                        angelegt,
                    });
                }
            }
            Some(s) => {
                // neu angelegte Uploads sofort merken, damit ein Abbruch (auch ein Absturz) fortgesetzt werden kann
                let neu: Vec<(usize, String)> =
                    s.angelegt.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
                for (i, o) in neu {
                    if let Some(d) = s.dateien.get(i)
                        && let Err(f) = historie.offen_merken(&s.kanal, d, &o, Some(&s.einsendung))
                    {
                        self.meldung = Some((f, true));
                    }
                }
                let (bytes, gesamt, nr, ergebnis) =
                    s.stand.lock().map(|x| (x.0, x.1, x.2, x.3.clone())).unwrap_or_default();
                match ergebnis {
                    None => {
                        ui.horizontal(|ui| {
                            let anteil = if gesamt > 0 { bytes as f32 / gesamt as f32 } else { 0.0 };
                            let mb =
                                format!("{} / {} MB", tr.zahl(bytes as f64 / 1e6, 1), tr.zahl(gesamt as f64 / 1e6, 1));
                            let text = if s.dateien.len() > 1 {
                                tr.tf(
                                    "Datei {i} von {n}: {mb}",
                                    &[("i", (nr + 1).to_string()), ("n", s.dateien.len().to_string()), ("mb", mb)],
                                )
                            } else {
                                mb
                            };
                            ui.add(egui::ProgressBar::new(anteil).desired_width(300.0).text(text));
                            if ui.button(tr.t("Abbrechen")).clicked() {
                                s.abbrechen.store(true, Ordering::Relaxed);
                            }
                        });
                    }
                    Some(ergebnisse) => {
                        let abgebrochen = s.abbrechen.load(Ordering::Relaxed);
                        let mut fehler: Option<String> = None;
                        let mut status_letzt = Status::Gesendet;
                        let mut quittungen = Vec::new();
                        for (i, r) in ergebnisse.iter().enumerate() {
                            let (status, quittung) = match r {
                                Ok(q) => (Status::Gesendet, q.text.clone()),
                                Err(_) if abgebrochen => (Status::Abgebrochen, String::new()),
                                Err(f) => (Status::Fehler, f.clone()),
                            };
                            let eintrag = dp_einsendung::Eintrag {
                                zeit: jetzt(),
                                kanal: s.kanal.clone(),
                                datei: s.dateien[i].clone(),
                                status,
                                quittung: quittung.clone(),
                                einsendung: Some(s.einsendung.clone()),
                            };
                            fehler = fehler.or(historie.hinzufuegen(eintrag).err());
                            if status == Status::Gesendet {
                                fehler = fehler.or(historie.offen_entfernen(&s.kanal, &s.dateien[i]).err());
                                if !quittung.is_empty() && !quittungen.contains(&quittung) {
                                    quittungen.push(quittung);
                                }
                            } else {
                                quittungen = vec![quittung];
                            }
                            status_letzt = status;
                        }
                        let alle = status_letzt == Status::Gesendet && ergebnisse.len() == s.dateien.len();
                        if alle {
                            self.einsendung = None;
                        }
                        let fortsetzbar = tus || ergebnisse.len() > 1;
                        let quittung = quittungen.join(" · ");
                        self.meldung = Some(match (status_letzt, fehler) {
                            (_, Some(f)) => (f, true),
                            (Status::Gesendet, None) => (format!("{} {quittung}", tr.t("Gesendet.")), false),
                            (Status::Abgebrochen, None) if fortsetzbar => {
                                (tr.t("Abgebrochen – „Fortsetzen“ macht an dieser Stelle weiter.").to_owned(), true)
                            }
                            (Status::Abgebrochen, None) => {
                                (tr.t("Abgebrochen – erneut senden ist jederzeit möglich.").to_owned(), true)
                            }
                            (_, None) => (quittung, true),
                        });
                        self.senden = None;
                    }
                }
            }
        }
    }

    #[cfg(not(feature = "online-karte"))]
    #[allow(clippy::too_many_arguments)]
    fn http_senden(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        _: &Kanal,
        _: Vec<Einsendung>,
        _: &str,
        _: bool,
        _: &[Problem],
        _: &mut Gemerkt,
        _: &mut JeKanal,
        _: &mut Historie,
    ) {
        ui.label(RichText::new(tr.t("Senden ist in dieser Ausgabe nicht enthalten.")).weak());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn beispiel_ist_gueltig() {
        let k: dp_einsendung::Kanal = serde_json::from_str(super::BEISPIEL).unwrap();
        assert!(k.bedingungen.is_some() && k.angaben.len() == 4);
    }
}
