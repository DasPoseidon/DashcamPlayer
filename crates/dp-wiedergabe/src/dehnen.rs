//! Ton schneller oder langsamer abspielen, ohne dass er höher oder tiefer klingt (WSOLA: überlappende Abschnitte,
//! je Abschnitt die Stelle mit der besten Ähnlichkeit zum Weiterlauf des vorigen gesucht).
//!
//! Strömend: [`Dehner::hinein`] nimmt verschränkte Proben, [`Dehner::heraus`] gibt die gedehnten bzw. gestauchten
//! zurück. Bei Tempo 1 werden die Proben unverändert durchgereicht.

/// Länge eines Abschnitts (s); die Hälfte davon ist der Abstand in der Ausgabe.
const ABSCHNITT_S: f64 = 0.04;
/// So weit wird um die erwartete Stelle nach der passendsten gesucht (s).
const SUCHE_S: f64 = 0.012;

/// Zeitdehnung für eine Folge verschränkter Proben.
pub struct Dehner {
    tempo: f64,
    kanaele: usize,
    /// Bildpunkte je Abschnitt (gerade) und Abstand in der Ausgabe (die Hälfte).
    n: usize,
    suche: usize,
    fenster: Vec<f32>,
    /// Noch nicht verbrauchte Eingabe (verschränkt); `ein_anfang` ist die Nummer ihres ersten Bildpunkts.
    ein: Vec<f32>,
    ein_anfang: usize,
    /// Nächste Leseposition in der Eingabe (Bildpunkte seit Beginn, nicht gerundet).
    pos: f64,
    /// Beginn des zuletzt genommenen Abschnitts (Bildpunkte seit Beginn).
    vorig: Option<usize>,
    /// Zweite Hälfte des vorigen Abschnitts, schon gefenstert (verschränkt).
    ueber: Vec<f32>,
    aus: Vec<f32>,
}

impl Dehner {
    /// `tempo` > 1 schneller, < 1 langsamer; `rate` in Hz.
    pub fn neu(tempo: f64, rate: u32, kanaele: usize) -> Self {
        let kanaele = kanaele.max(1);
        let n = (((ABSCHNITT_S * f64::from(rate)) as usize) / 2 * 2).max(16);
        // Hann-Fenster: bei halber Überlappung ergibt die Summe überall 1
        let fenster =
            (0..n).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32).collect();
        Self {
            tempo: tempo.clamp(0.1, 64.0),
            kanaele,
            n,
            suche: (SUCHE_S * f64::from(rate)) as usize,
            fenster,
            ein: Vec::new(),
            ein_anfang: 0,
            pos: 0.0,
            vorig: None,
            ueber: vec![0.0; n / 2 * kanaele],
            aus: Vec::new(),
        }
    }

    fn durchreichen(&self) -> bool {
        (self.tempo - 1.0).abs() < 1e-6
    }

    /// Eingabe anhängen.
    pub fn hinein(&mut self, proben: &[f32]) {
        if self.durchreichen() {
            self.aus.extend_from_slice(proben);
            return;
        }
        self.ein.extend_from_slice(proben);
        self.verarbeiten();
    }

    /// Fertige Ausgabe abholen.
    pub fn heraus(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.aus)
    }

    /// Bildpunkt `i` (seit Beginn), Mono-Summe.
    fn mono(&self, i: usize) -> f32 {
        let a = (i - self.ein_anfang) * self.kanaele;
        self.ein[a..a + self.kanaele].iter().sum()
    }

    fn verarbeiten(&mut self) {
        let (k, n, h) = (self.kanaele, self.n, self.n / 2);
        loop {
            let ende = self.ein_anfang + self.ein.len() / k;
            let mitte = self.pos.round() as usize;
            // Suchbereich um die erwartete Stelle; ganz am Anfang ohne Suche
            let (von, bis) = match self.vorig {
                None => (mitte, mitte),
                Some(_) => (mitte.saturating_sub(self.suche).max(self.ein_anfang), mitte + self.suche),
            };
            // der Weiterlauf des vorigen Abschnitts muss auch vorhanden sein
            let ziel = self.vorig.map(|v| v + h);
            if bis + n > ende || ziel.is_some_and(|z| z + h > ende) {
                break;
            }
            let start = match ziel {
                Some(z) if bis > von => {
                    // Kreuzkorrelation (normiert) mit dem natürlichen Weiterlauf
                    let schritt = (h / 64).max(1);
                    let mut best = (f32::MIN, mitte);
                    for s in von..=bis {
                        let (mut xy, mut yy) = (0.0f32, 1e-9f32);
                        for j in (0..h).step_by(schritt) {
                            let (x, y) = (self.mono(z + j), self.mono(s + j));
                            xy += x * y;
                            yy += y * y;
                        }
                        let wert = xy / yy.sqrt();
                        if wert > best.0 {
                            best = (wert, s);
                        }
                    }
                    best.1
                }
                _ => mitte,
            };
            // Abschnitt fenstern: erste Hälfte mit dem Überhang addieren und ausgeben, zweite Hälfte merken
            let a = (start - self.ein_anfang) * k;
            for i in 0..h {
                for c in 0..k {
                    let x = self.ein[a + i * k + c] * self.fenster[i] + self.ueber[i * k + c];
                    self.aus.push(x);
                }
            }
            for i in 0..h {
                for c in 0..k {
                    self.ueber[i * k + c] = self.ein[a + (h + i) * k + c] * self.fenster[h + i];
                }
            }
            self.vorig = Some(start);
            self.pos += h as f64 * self.tempo;
            // Verbrauchtes vorn wegwerfen (behalten: Suchbereich und Weiterlauf)
            let noch = (self.pos.round() as usize).saturating_sub(self.suche).min(start + h);
            if noch > self.ein_anfang {
                let weg = ((noch - self.ein_anfang) * k).min(self.ein.len());
                self.ein.drain(..weg);
                self.ein_anfang += weg / k;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sinus(hz: f64, rate: u32, s: f64, kanaele: usize) -> Vec<f32> {
        let n = (s * f64::from(rate)) as usize;
        (0..n)
            .flat_map(|i| {
                let x = (std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5;
                std::iter::repeat_n(x, kanaele)
            })
            .collect()
    }

    /// Nulldurchgänge je Sekunde (ergibt die doppelte Frequenz).
    fn frequenz(p: &[f32], rate: u32, kanaele: usize) -> f64 {
        let mono: Vec<f32> = p.chunks(kanaele).map(|c| c[0]).collect();
        let wechsel = mono.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        wechsel as f64 / 2.0 / (mono.len() as f64 / f64::from(rate))
    }

    #[test]
    fn laenge_folgt_dem_tempo_und_die_hoehe_bleibt() {
        let rate = 48_000;
        for (tempo, kanaele) in [(2.0, 2), (4.0, 1), (0.5, 2), (16.0, 2)] {
            let ein = sinus(440.0, rate, 4.0, kanaele);
            let mut d = Dehner::neu(tempo, rate, kanaele);
            // in unregelmäßigen Stücken hinein
            let mut aus = Vec::new();
            for stueck in ein.chunks(1234 * kanaele) {
                d.hinein(stueck);
                aus.extend(d.heraus());
            }
            let soll = ein.len() as f64 / tempo;
            let ist = aus.len() as f64;
            assert!((ist - soll).abs() / soll < 0.05, "Tempo {tempo}: {ist} statt {soll}");
            assert_eq!(aus.len() % kanaele, 0);
            // ohne Anlauf messen
            let f = frequenz(&aus[aus.len() / 4..], rate, kanaele);
            assert!((f - 440.0).abs() < 15.0, "Tempo {tempo}: {f} Hz");
        }
    }

    #[test]
    fn tempo_eins_reicht_durch() {
        let ein = sinus(300.0, 44_100, 0.3, 2);
        let mut d = Dehner::neu(1.0, 44_100, 2);
        d.hinein(&ein);
        assert_eq!(d.heraus(), ein);
    }

    #[test]
    fn ohne_knacken_an_den_naehten() {
        // gleichmäßiger Ton: kein Sprung zwischen zwei Proben größer als beim Original
        let rate = 48_000;
        let ein = sinus(220.0, rate, 2.0, 1);
        let max_ein = ein.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        let mut d = Dehner::neu(2.0, rate, 1);
        d.hinein(&ein);
        let aus = d.heraus();
        let max_aus = aus[1000..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(max_aus < max_ein * 1.5, "{max_aus} vs. {max_ein}");
    }
}
