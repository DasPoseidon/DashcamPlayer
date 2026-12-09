//! Übersetzung der Oberfläche.
//!
//! Quellsprache ist Deutsch: Texte stehen im Code auf Deutsch und sind zugleich der Schlüssel (gettext-Konvention).
//! Kataloge weiterer Sprachen liegen als `po/<sprache>.po` bei; fehlt eine Übersetzung, erscheint der deutsche Text.
//! Neue Sprachen brauchen nur eine weitere `.po`-Datei (Weblate/Poedit-tauglich) und einen Eintrag in [`Sprache`].

use std::collections::HashMap;

/// Unterstützte Sprachen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sprache {
    De,
    En,
}

impl Sprache {
    pub const ALLE: [Sprache; 2] = [Sprache::De, Sprache::En];

    pub fn kuerzel(self) -> &'static str {
        match self {
            Sprache::De => "de",
            Sprache::En => "en",
        }
    }

    /// Name der Sprache in ihr selbst.
    pub fn name(self) -> &'static str {
        match self {
            Sprache::De => "Deutsch",
            Sprache::En => "English",
        }
    }

    pub fn aus_kuerzel(s: &str) -> Option<Sprache> {
        let k = s.trim().to_lowercase();
        Sprache::ALLE.into_iter().find(|x| k.starts_with(x.kuerzel()))
    }

    /// Sprache des Systems: `LC_ALL`, `LC_MESSAGES`, `LANG` (Linux), sonst die Einstellung des Systems (Windows,
    /// macOS, Android – dort fehlen diese Variablen meist). Unbekannte Sprachen: Englisch; gar nichts: Deutsch.
    pub fn system() -> Sprache {
        let variable = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty() && v != "C" && v != "POSIX");
        Sprache::aus_angabe(variable.or_else(sys_locale::get_locale).as_deref())
    }

    /// Sprache aus einer Angabe wie `de_DE.UTF-8` oder `en-US`.
    fn aus_angabe(angabe: Option<&str>) -> Sprache {
        match angabe {
            Some(v) => Sprache::aus_kuerzel(v).unwrap_or(Sprache::En),
            None => Sprache::De,
        }
    }

    fn katalog(self) -> &'static str {
        match self {
            Sprache::De => "",
            Sprache::En => include_str!("../po/en.po"),
        }
    }
}

/// Liest `msgid`/`msgstr`-Paare (einzeilig oder fortgesetzt) aus einer PO-Datei.
pub fn po_lesen(text: &str) -> HashMap<String, String> {
    fn zeichenkette(z: &str) -> Option<String> {
        let z = z.trim().strip_prefix('"')?.strip_suffix('"')?;
        let mut aus = String::new();
        let mut zeichen = z.chars();
        while let Some(c) = zeichen.next() {
            if c == '\\' {
                match zeichen.next() {
                    Some('n') => aus.push('\n'),
                    Some('t') => aus.push('\t'),
                    Some(x) => aus.push(x),
                    None => {}
                }
            } else {
                aus.push(c);
            }
        }
        Some(aus)
    }
    let mut aus = HashMap::new();
    let (mut id, mut str_) = (None::<String>, None::<String>);
    let mut feld = 0; // 1 = msgid, 2 = msgstr
    let mut abschliessen = |id: &mut Option<String>, s: &mut Option<String>| {
        if let (Some(i), Some(t)) = (id.take(), s.take())
            && !i.is_empty()
            && !t.is_empty()
        {
            aus.insert(i, t);
        }
    };
    for zeile in text.lines() {
        let z = zeile.trim();
        if let Some(rest) = z.strip_prefix("msgid ") {
            abschliessen(&mut id, &mut str_);
            id = zeichenkette(rest);
            feld = 1;
        } else if let Some(rest) = z.strip_prefix("msgstr ") {
            str_ = zeichenkette(rest);
            feld = 2;
        } else if z.starts_with('"') {
            let teil = zeichenkette(z).unwrap_or_default();
            match feld {
                1 => id.get_or_insert_with(String::new).push_str(&teil),
                2 => str_.get_or_insert_with(String::new).push_str(&teil),
                _ => {}
            }
        }
    }
    abschliessen(&mut id, &mut str_);
    aus
}

/// Übersetzt Texte und formatiert Zahlen für eine Sprache.
#[derive(Debug, Clone)]
pub struct Uebersetzer {
    pub sprache: Sprache,
    katalog: HashMap<String, String>,
}

impl Uebersetzer {
    pub fn neu(sprache: Sprache) -> Self {
        Self { sprache, katalog: po_lesen(sprache.katalog()) }
    }

    /// Text übersetzen; ohne Übersetzung bleibt er deutsch.
    pub fn t<'a>(&'a self, text: &'a str) -> &'a str {
        self.katalog.get(text).map_or(text, String::as_str)
    }

    /// Text mit Platzhaltern `{name}` übersetzen und füllen.
    pub fn tf(&self, text: &str, werte: &[(&str, String)]) -> String {
        let mut s = self.t(text).to_owned();
        for (k, v) in werte {
            s = s.replace(&format!("{{{k}}}"), v);
        }
        s
    }

    /// Mengenangabe mit Einzahl/Mehrzahl: `tn("{n} Fahrt", "{n} Fahrten", n)`.
    /// Deutsch und Englisch unterscheiden nur „genau eins“ und „sonst“.
    pub fn tn(&self, einzahl: &str, mehrzahl: &str, n: usize) -> String {
        self.tf(if n == 1 { einzahl } else { mehrzahl }, &[("n", n.to_string())])
    }

    /// Zahl mit Nachkommastellen und Tausendertrennung der Sprache (`1.234,5` bzw. `1,234.5`).
    pub fn zahl(&self, x: f64, stellen: usize) -> String {
        let (tausend, komma) = match self.sprache {
            Sprache::De => ('.', ','),
            Sprache::En => (',', '.'),
        };
        let s = format!("{:.*}", stellen, x.abs());
        let (ganz, rest) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
        let mut g = String::new();
        for (i, c) in ganz.chars().enumerate() {
            if i > 0 && (ganz.len() - i) % 3 == 0 {
                g.push(tausend);
            }
            g.push(c);
        }
        let vorzeichen = if x < 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0') { "-" } else { "" };
        match rest {
            Some(r) => format!("{vorzeichen}{g}{komma}{r}"),
            None => format!("{vorzeichen}{g}"),
        }
    }

    /// Dauer als `m:ss` bzw. `h:mm:ss`.
    /// Datenmenge: `850 KB`, `12,3 MB`, `1,52 GB` (Zehnerpotenzen wie Dateimanager und Kartenaufdrucke).
    pub fn groesse(&self, bytes: u64) -> String {
        let b = bytes as f64;
        match bytes {
            0..1_000_000 => format!("{} KB", self.zahl(b / 1e3, 0)),
            1_000_000..1_000_000_000 => format!("{} MB", self.zahl(b / 1e6, 1)),
            _ => format!("{} GB", self.zahl(b / 1e9, 2)),
        }
    }

    /// Grobe Dauer für Schätzungen: `45 min`, `3 h 20 min`, ab einem Tag ganze Stunden (`52 h`).
    pub fn ungefaehr(&self, s: f64) -> String {
        let min = (s.max(0.0) / 60.0).round() as u64;
        match min {
            0..60 => format!("{min} min"),
            60..1440 => format!("{} h {:02} min", min / 60, min % 60),
            _ => format!("{} h", min / 60),
        }
    }

    pub fn dauer(&self, s: f64) -> String {
        let s = s.max(0.0) as u64;
        if s >= 3600 {
            format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        } else {
            format!("{}:{:02}", s / 60, s % 60)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprache_aus_angabe() {
        // Linux (LANG), Windows/macOS (sys-locale liefert BCP-47)
        assert_eq!(Sprache::aus_angabe(Some("de_DE.UTF-8")), Sprache::De);
        assert_eq!(Sprache::aus_angabe(Some("en-US")), Sprache::En);
        assert_eq!(Sprache::aus_angabe(Some("de-AT")), Sprache::De);
        // nicht übersetzte Sprachen: Englisch; gar keine Angabe: Deutsch
        assert_eq!(Sprache::aus_angabe(Some("fr-FR")), Sprache::En);
        assert_eq!(Sprache::aus_angabe(None), Sprache::De);
    }

    #[test]
    fn ungefaehre_dauer() {
        let de = Uebersetzer::neu(Sprache::De);
        assert_eq!(de.ungefaehr(2700.0), "45 min");
        assert_eq!(de.ungefaehr(12_000.0), "3 h 20 min");
        assert_eq!(de.ungefaehr(187_200.0), "52 h");
    }

    #[test]
    fn groessen() {
        let de = Uebersetzer::neu(Sprache::De);
        assert_eq!(de.groesse(850_000), "850 KB");
        assert_eq!(de.groesse(12_345_678), "12,3 MB");
        assert_eq!(Uebersetzer::neu(Sprache::En).groesse(1_520_000_000), "1.52 GB");
    }

    #[test]
    fn uebersetzen_und_rueckfall() {
        let en = Uebersetzer::neu(Sprache::En);
        assert_eq!(en.t("Bibliothek"), "Library");
        assert_eq!(en.t("Noch nicht übersetzt"), "Noch nicht übersetzt");
        assert_eq!(Uebersetzer::neu(Sprache::De).t("Bibliothek"), "Bibliothek");
        assert_eq!(en.tf("{n} Fahrten", &[("n", "3".into())]), "3 trips");
    }

    #[test]
    fn zahlen() {
        let de = Uebersetzer::neu(Sprache::De);
        let en = Uebersetzer::neu(Sprache::En);
        assert_eq!(de.zahl(1234.56, 1), "1.234,6");
        assert_eq!(en.zahl(1234.56, 1), "1,234.6");
        assert_eq!(de.zahl(-0.41, 2), "-0,41");
        assert_eq!(de.zahl(87.0, 0), "87");
        assert_eq!(de.dauer(3725.0), "1:02:05");
        assert_eq!(de.dauer(65.0), "1:05");
    }

    #[test]
    fn katalog_vollstaendig_lesbar() {
        let k = po_lesen(Sprache::En.katalog());
        assert!(k.len() > 20);
        assert!(k.values().all(|v| !v.is_empty()));
        // Platzhalter müssen in beiden Sprachen gleich sein
        for (id, s) in &k {
            let p = |t: &str| t.matches('{').count();
            assert_eq!(p(id), p(s), "{id}");
        }
    }

    #[test]
    fn sprache_aus_umgebung() {
        assert_eq!(Sprache::aus_kuerzel("en_US.UTF-8"), Some(Sprache::En));
        assert_eq!(Sprache::aus_kuerzel("de_DE.UTF-8"), Some(Sprache::De));
        assert_eq!(Sprache::aus_kuerzel("fr_FR"), None);
    }
}
