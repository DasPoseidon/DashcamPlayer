use crate::dekoder::{Bild, Dekoder, Fehler, StromInfo};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::thread::JoinHandle;
use std::time::Instant;

/// So viele Bilder dekodiert ein Strom voraus.
pub const VORRAT: usize = 6;

/// Liegt das gezeigte Bild so weit (Medienzeit) hinter der Uhr, weil der Dekoder nicht mitkommt, springt der Strom
/// nach vorn, statt immer weiter zurückzufallen.
pub const NACHHOLEN_AB_S: f64 = 0.5;
/// Nach einem Sprung frühestens so lange (Wandzeit) bis zum nächsten Nachholen – sonst zeigt ein überlasteter
/// Rechner nur noch Sprungziele.
const NACHHOLEN_PAUSE_S: f64 = 1.0;

enum Befehl {
    Suchen { t_s: f64, generation: u64 },
    Ende,
}

/// Zähler eines Stroms – Grundlage der Messungen (Spike S1).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Statistik {
    /// Bilder, die angezeigt wurden.
    pub gezeigt: u64,
    /// Bilder, die übersprungen wurden, weil sie zu spät kamen (Dekoder zu langsam).
    pub verworfen: u64,
    /// Hänger: Aufrufe, bei denen ein fälliges Bild fehlte (das gezeigte ist mehr als 1,5 Bilddauern alt).
    pub haenger: u64,
    /// Dauer des letzten Sprungs bis zum ersten passenden Bild (s).
    pub letzter_sprung_s: Option<f64>,
    /// Sprünge nach vorn, weil der Dekoder hinter der Uhr zurückgefallen war.
    pub nachgeholt: u64,
}

/// Eine Perspektive: Dekoder im eigenen Thread, Bildwarteschlange, Auswahl des Bildes zur Uhrzeit.
pub struct Strom {
    info: StromInfo,
    befehle: SyncSender<Befehl>,
    bilder: Receiver<(u64, Result<Option<Bild>, Fehler>)>,
    warteschlange: VecDeque<Bild>,
    aktuell: Option<Bild>,
    generation: u64,
    sprung_seit: Option<(Instant, f64)>,
    pub statistik: Statistik,
    pub fehler: Option<Fehler>,
    ende_erreicht: bool,
    faden: Option<JoinHandle<()>>,
    /// Fällt der Dekoder hinter die Uhr zurück, nach vorn springen (Standard). Aus nur zum Messen des reinen
    /// Durchsatzes (`dp-messung`).
    pub nachholen: bool,
    /// Letzter Aufruf von [`Self::bild_fuer`] (Wandzeit, Medienzeit) – daraus das Tempo der Uhr.
    letzter_aufruf: Option<(Instant, f64)>,
    /// Geglättetes Tempo der Uhr (Medienzeit je Wandzeit).
    uhr_tempo: f64,
    /// Ende des letzten Sprungs (Wandzeit).
    sprung_ende: Option<Instant>,
}

impl Strom {
    /// Startet den Dekoder-Thread; `fabrik` erzeugt den Dekoder dort. Wartet, bis er geöffnet ist.
    pub fn starten<F>(fabrik: F) -> Result<Self, Fehler>
    where
        F: FnOnce() -> Result<Box<dyn Dekoder>, Fehler> + Send + 'static,
    {
        let (befehle, befehle_rx) = sync_channel::<Befehl>(16);
        let (bilder_tx, bilder) = sync_channel(VORRAT);
        let (info_tx, info_rx) = sync_channel::<Result<StromInfo, Fehler>>(1);
        let faden = std::thread::Builder::new()
            .name("dekoder".into())
            .spawn(move || {
                let mut dekoder = match fabrik() {
                    Ok(d) => {
                        let _ = info_tx.send(Ok(d.info()));
                        d
                    }
                    Err(e) => {
                        let _ = info_tx.send(Err(e));
                        return;
                    }
                };
                let mut generation = 0u64;
                let mut am_ende = false;
                loop {
                    // Befehle zuerst; am Ende (oder ohne Bild) blockierend warten
                    let befehl = if am_ende { befehle_rx.recv().ok() } else { befehle_rx.try_recv().ok() };
                    match befehl {
                        Some(Befehl::Ende) => return,
                        Some(Befehl::Suchen { t_s, generation: g }) => {
                            generation = g;
                            am_ende = false;
                            if let Err(e) = dekoder.suchen(t_s) {
                                let _ = bilder_tx.send((generation, Err(e)));
                                am_ende = true;
                            }
                            continue;
                        }
                        None if am_ende => return, // Sender weg
                        None => {}
                    }
                    let r = dekoder.naechstes();
                    am_ende = !matches!(r, Ok(Some(_)));
                    if bilder_tx.send((generation, r)).is_err() {
                        return;
                    }
                }
            })
            .map_err(|e| Fehler(format!("Dekoder-Thread: {e}")))?;
        let info = info_rx.recv().map_err(|_| Fehler("Dekoder-Thread beendet".into()))??;
        let mut s = Self {
            info,
            befehle,
            bilder,
            warteschlange: VecDeque::new(),
            aktuell: None,
            generation: 0,
            sprung_seit: None,
            statistik: Statistik::default(),
            fehler: None,
            ende_erreicht: false,
            faden: Some(faden),
            nachholen: true,
            letzter_aufruf: None,
            uhr_tempo: 1.0,
            sprung_ende: None,
        };
        s.suchen(0.0);
        Ok(s)
    }

    pub fn info(&self) -> StromInfo {
        self.info
    }

    /// Zu `t_s` springen: Vorrat verwerfen, Dekoder neu positionieren.
    pub fn suchen(&mut self, t_s: f64) {
        self.generation += 1;
        self.warteschlange.clear();
        self.ende_erreicht = false;
        self.sprung_seit = Some((Instant::now(), t_s));
        let _ = self.befehle.send(Befehl::Suchen { t_s, generation: self.generation });
    }

    /// Fertige Bilder aus dem Kanal holen – höchstens bis der Vorrat voll ist. (Die Grenze muss **vor** dem
    /// Empfang geprüft werden: sonst nimmt jeder Aufruf ein Bild mehr, und die Warteschlange wächst ohne Ende.)
    fn einsammeln(&mut self) {
        while self.warteschlange.len() < VORRAT {
            match self.bilder.try_recv() {
                Ok((g, _)) if g != self.generation => {}
                Ok((_, Ok(Some(b)))) => self.warteschlange.push_back(b),
                Ok((_, Ok(None))) => self.ende_erreicht = true,
                Ok((_, Err(e))) => self.fehler = Some(e),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return,
            }
        }
    }

    /// Bild zur Medienzeit `t_s`: das mit dem größten Zeitstempel ≤ `t_s` (Toleranz eine halbe Bilddauer).
    /// Ältere werden übersprungen (gezählt als verworfen). Ohne passendes Bild bleibt das vorige stehen.
    ///
    /// Kommt der Dekoder nicht mit (stark ausgelasteter Rechner), läge das gezeigte Bild sonst immer weiter hinter
    /// der Uhr – im Vergleich laufen die Fahrten dann auseinander, bis eine Pause neu ansetzt. Ab
    /// [`NACHHOLEN_AB_S`] Rückstand springt der Strom deshalb nach vorn, um die Dauer eines Sprungs voraus.
    pub fn bild_fuer(&mut self, t_s: f64) -> Option<&Bild> {
        let jetzt = Instant::now();
        if let Some((w, t)) = self.letzter_aufruf {
            let dw = jetzt.duration_since(w).as_secs_f64();
            let dt = t_s - t;
            // Sprünge der Uhr zählen nicht
            if dw > 0.001 && (-0.001..=2.0).contains(&dt) {
                self.uhr_tempo = 0.9 * self.uhr_tempo + 0.1 * (dt / dw).clamp(0.0, 16.0);
            }
        }
        self.letzter_aufruf = Some((jetzt, t_s));
        self.einsammeln();
        let toleranz = 0.5 / self.info.bilder_je_s.max(1.0);
        let mut neu: Option<Bild> = None;
        while self.warteschlange.front().is_some_and(|b| b.zeit_s <= t_s + toleranz) {
            if neu.is_some() {
                self.statistik.verworfen += 1;
            }
            neu = self.warteschlange.pop_front();
            self.einsammeln();
        }
        match neu {
            Some(b) => {
                if let Some((seit, ziel)) = self.sprung_seit
                    && b.zeit_s + toleranz >= ziel
                {
                    self.statistik.letzter_sprung_s = Some(seit.elapsed().as_secs_f64());
                    self.sprung_seit = None;
                    self.sprung_ende = Some(jetzt);
                }
                self.statistik.gezeigt += 1;
                self.aktuell = Some(b);
            }
            None if !self.ende_erreicht => {
                let faellig =
                    self.aktuell.as_ref().is_none_or(|a| t_s - a.zeit_s > 1.5 / self.info.bilder_je_s.max(1.0));
                if faellig {
                    self.statistik.haenger += 1;
                }
            }
            None => {}
        }
        self.nachholen_bei(t_s, jetzt);
        self.aktuell.as_ref()
    }

    /// Ist der Dekoder hinter die Uhr zurückgefallen (nichts Passendes mehr vorrätig, das gezeigte Bild
    /// [`NACHHOLEN_AB_S`] alt), nach vorn springen: um so viel voraus, wie die Uhr während eines Sprungs weiterläuft.
    fn nachholen_bei(&mut self, t_s: f64, jetzt: Instant) {
        if !self.nachholen || self.ende_erreicht || self.fehler.is_some() || !self.warteschlange.is_empty() {
            return;
        }
        let Some(a) = &self.aktuell else { return };
        if t_s - a.zeit_s < NACHHOLEN_AB_S || t_s >= self.info.dauer_s {
            return;
        }
        // ein Sprung läuft noch (höchstens 3 s abwarten) oder der letzte ist eben erst fertig
        if self.sprung_seit.is_some_and(|(seit, _)| seit.elapsed().as_secs_f64() < 3.0)
            || self.sprung_ende.is_some_and(|e| jetzt.duration_since(e).as_secs_f64() < NACHHOLEN_PAUSE_S)
        {
            return;
        }
        let sprungdauer = self.statistik.letzter_sprung_s.unwrap_or(0.3).clamp(0.1, 2.0);
        let ziel = (t_s + 1.5 * sprungdauer * self.uhr_tempo).min(self.info.dauer_s);
        self.statistik.nachgeholt += 1;
        self.suchen(ziel);
    }

    /// Wartet der Strom nach einem Sprung noch auf das erste Bild an der Zielstelle?
    pub fn sprung_offen(&self) -> bool {
        self.sprung_seit.is_some()
    }

    /// Wartet der Strom seit einem Sprung vor höchstens `bis` noch auf das Zielbild (und kann es noch kommen)? Die
    /// Oberfläche zeichnet dann weiter neu, auch angehalten – sonst erschiene das Zielbild erst beim nächsten
    /// Neuzeichnen aus anderem Grund.
    pub fn sprung_wartet(&self, bis: std::time::Duration) -> bool {
        self.fehler.is_none() && !self.ende_erreicht && self.sprung_seit.is_some_and(|(seit, _)| seit.elapsed() < bis)
    }

    /// Ist das Ende des Stroms erreicht und alles gezeigt?
    pub fn am_ende(&self) -> bool {
        self.ende_erreicht && self.warteschlange.is_empty()
    }
}

impl Drop for Strom {
    fn drop(&mut self) {
        let _ = self.befehle.try_send(Befehl::Ende);
        // Den Thread nicht blockierend abwarten: er endet, sobald er das nächste Mal sendet oder liest.
        drop(self.faden.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Testbild;
    use std::time::Duration;

    #[test]
    fn fehler_beim_oeffnen() {
        assert!(Strom::starten(|| Err(Fehler("kaputt".into()))).is_err());
    }

    fn warten_bis(s: &mut Strom, t: f64) -> f64 {
        for _ in 0..200 {
            if let Some(b) = s.bild_fuer(t) {
                return b.zeit_s;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("kein Bild");
    }

    #[test]
    fn bild_zur_zeit_und_sprung() {
        let mut s =
            Strom::starten(|| Ok(Box::new(Testbild::neu(8, 4, 10.0, 5.0, [1, 2, 3])) as Box<dyn Dekoder>)).unwrap();
        assert_eq!(warten_bis(&mut s, 0.0), 0.0);
        s.suchen(3.0);
        let mut t = 0.0;
        for _ in 0..200 {
            t = s.bild_fuer(3.04).map(|b| b.zeit_s).unwrap_or(0.0);
            if t >= 3.0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!((t - 3.0).abs() < 1e-9, "{t}");
        assert!(s.statistik.letzter_sprung_s.is_some());
    }

    #[test]
    fn vorrat_bleibt_begrenzt() {
        // Schneller Dekoder, Uhr läuft normal: die Warteschlange darf nie über den Vorrat wachsen
        let mut s =
            Strom::starten(|| Ok(Box::new(Testbild::neu(8, 4, 30.0, 100.0, [1, 2, 3])) as Box<dyn Dekoder>)).unwrap();
        for i in 0..300 {
            s.bild_fuer(f64::from(i) / 60.0);
            assert!(s.warteschlange.len() <= VORRAT, "Warteschlange {} nach {i} Aufrufen", s.warteschlange.len());
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(s.statistik.gezeigt > 100);
    }

    #[test]
    fn zu_langsamer_dekoder_holt_auf() {
        // Dekoder schafft nur etwa die Hälfte der Bilder in Echtzeit: ohne Nachholen fiele das gezeigte Bild immer
        // weiter zurück (der Vergleich lief so auseinander), mit Nachholen bleibt der Rückstand begrenzt
        let rueckstand = |nachholen: bool| {
            let mut s = Strom::starten(|| {
                let mut d = Testbild::neu(8, 4, 30.0, 60.0, [1, 2, 3]);
                d.arbeit = Duration::from_millis(60);
                Ok(Box::new(d) as Box<dyn Dekoder>)
            })
            .unwrap();
            s.nachholen = nachholen;
            warten_bis(&mut s, 0.0);
            let beginn = Instant::now();
            let mut max = 0.0f64;
            while beginn.elapsed().as_secs_f64() < 4.0 {
                let t = beginn.elapsed().as_secs_f64();
                if let Some(b) = s.bild_fuer(t) {
                    // die erste Sekunde einschwingen lassen
                    if t > 1.0 {
                        max = max.max(t - b.zeit_s);
                    }
                }
                std::thread::sleep(Duration::from_millis(16));
            }
            (max, s.statistik.nachgeholt)
        };
        let (ohne, n) = rueckstand(false);
        assert!(ohne > 1.5 && n == 0, "ohne Nachholen wächst der Rückstand: {ohne} ({n})");
        let (mit, n) = rueckstand(true);
        assert!(mit < 1.2 && n > 0, "mit Nachholen begrenzt: {mit} ({n} Sprünge)");
    }

    #[test]
    fn langsamer_dekoder_verwirft() {
        // Uhr springt in großen Schritten: dazwischenliegende Bilder werden übersprungen
        let mut s =
            Strom::starten(|| Ok(Box::new(Testbild::neu(8, 4, 30.0, 2.0, [1, 2, 3])) as Box<dyn Dekoder>)).unwrap();
        warten_bis(&mut s, 0.0);
        std::thread::sleep(Duration::from_millis(30));
        let mut t = 0.0;
        while t < 1.9 {
            t += 0.2;
            for _ in 0..50 {
                if s.bild_fuer(t).is_some_and(|b| b.zeit_s + 0.02 >= t) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert!(s.statistik.verworfen > 20, "{:?}", s.statistik);
    }
}
