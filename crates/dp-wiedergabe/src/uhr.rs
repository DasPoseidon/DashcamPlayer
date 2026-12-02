/// Hauptuhr der Wiedergabe. Alle Zeiten in Sekunden; die Wanduhr wird hereingereicht (testbar, kein globaler Zustand).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Uhr {
    /// Medienzeit am Anker.
    basis: f64,
    /// Wanduhrzeit am Anker.
    anker: f64,
    tempo: f64,
    laeuft: bool,
    /// Ende der Medienzeit (Uhr bleibt dort stehen).
    ende: f64,
}

impl Uhr {
    pub fn neu(ende: f64) -> Self {
        Self { basis: 0.0, anker: 0.0, tempo: 1.0, laeuft: false, ende: ende.max(0.0) }
    }

    /// Medienzeit jetzt.
    pub fn zeit(&self, wand: f64) -> f64 {
        let t = if self.laeuft { self.basis + (wand - self.anker) * self.tempo } else { self.basis };
        t.clamp(0.0, self.ende)
    }

    pub fn laeuft(&self) -> bool {
        self.laeuft
    }

    pub fn tempo(&self) -> f64 {
        self.tempo
    }

    pub fn ende(&self) -> f64 {
        self.ende
    }

    pub fn am_ende(&self, wand: f64) -> bool {
        self.zeit(wand) >= self.ende
    }

    fn neu_ankern(&mut self, wand: f64) {
        self.basis = self.zeit(wand);
        self.anker = wand;
    }

    pub fn abspielen(&mut self, wand: f64) {
        self.neu_ankern(wand);
        if self.basis >= self.ende {
            self.basis = 0.0;
        }
        self.laeuft = true;
    }

    pub fn anhalten(&mut self, wand: f64) {
        self.neu_ankern(wand);
        self.laeuft = false;
    }

    pub fn umschalten(&mut self, wand: f64) {
        if self.laeuft { self.anhalten(wand) } else { self.abspielen(wand) }
    }

    pub fn suchen(&mut self, t: f64, wand: f64) {
        self.basis = t.clamp(0.0, self.ende);
        self.anker = wand;
    }

    /// Tempo (0,1×–16×; negativ wird nicht unterstützt – rückwärts geht nur bildweise).
    pub fn tempo_setzen(&mut self, tempo: f64, wand: f64) {
        self.neu_ankern(wand);
        self.tempo = tempo.clamp(0.1, 16.0);
    }

    pub fn ende_setzen(&mut self, ende: f64) {
        self.ende = ende.max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lauf_pause_tempo_suchen() {
        let mut u = Uhr::neu(60.0);
        assert_eq!(u.zeit(100.0), 0.0);
        u.abspielen(100.0);
        assert_eq!(u.zeit(102.5), 2.5);
        u.tempo_setzen(2.0, 102.5);
        assert_eq!(u.zeit(103.5), 4.5);
        u.anhalten(103.5);
        assert_eq!(u.zeit(200.0), 4.5);
        u.suchen(30.0, 200.0);
        assert_eq!(u.zeit(300.0), 30.0);
        u.abspielen(300.0);
        assert_eq!(u.zeit(400.0), 60.0); // bleibt am Ende stehen
        assert!(u.am_ende(400.0));
        u.anhalten(400.0);
        u.abspielen(401.0); // am Ende: von vorn
        assert_eq!(u.zeit(401.0), 0.0);
    }
}
