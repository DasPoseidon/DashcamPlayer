//! Kalender aus Sekunden seit 1970 (Kamerazeit, ohne Zeitzone – wie die Dateinamen der Kameras).

/// Datum und Uhrzeit: (Jahr, Monat, Tag, Stunde, Minute, Sekunde).
pub fn zerlegen(s: f64) -> (i64, i64, i64, i64, i64, i64) {
    let s = s.max(0.0) as i64;
    let (tage, rest) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let z = tage + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let tag = doy - (153 * mp + 2) / 5 + 1;
    let monat = if mp < 10 { mp + 3 } else { mp - 9 };
    let jahr = yoe + era * 400 + i64::from(monat <= 2);
    (jahr, monat, tag, rest / 3600, rest / 60 % 60, rest % 60)
}

/// Tag (Tage seit 1970) – zum Gruppieren und Filtern.
pub fn tag(s: f64) -> i64 {
    (s.max(0.0) as i64).div_euclid(86_400)
}

/// Tag (Tage seit 1970) eines Datums – Umkehrung von [`zerlegen`].
pub fn tag_aus_datum(jahr: i64, monat: i64, tag: i64) -> i64 {
    let j = if monat <= 2 { jahr - 1 } else { jahr };
    let era = j.div_euclid(400);
    let yoe = j - era * 400;
    let mp = (monat + 9) % 12;
    let doy = (153 * mp + 2) / 5 + tag - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Wochentag eines Tages (0 = Montag … 6 = Sonntag).
pub fn wochentag(tag: i64) -> i64 {
    (tag + 3).rem_euclid(7)
}

/// Tage im Monat.
pub fn tage_im_monat(jahr: i64, monat: i64) -> i64 {
    let (j, m) = if monat == 12 { (jahr + 1, 1) } else { (jahr, monat + 1) };
    tag_aus_datum(j, m, 1) - tag_aus_datum(jahr, monat, 1)
}

/// `JJJJ-MM-TT_hh-mm-ss` – für Dateinamen.
pub fn dateiname(s: f64) -> String {
    let (j, mo, t, h, mi, se) = zerlegen(s);
    format!("{j:04}-{mo:02}-{t:02}_{h:02}-{mi:02}-{se:02}")
}

/// Kamerauhr gegenüber der GPS-Zeit (L-19): Zeitzone und Abweichung.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Uhrvergleich {
    /// Zeitzone der Kamerauhr in Minuten zu UTC (Viertelstunden).
    pub zeitzone_min: i32,
    /// Rest nach der Zeitzone (s, Median): positiv = Kamerauhr geht vor.
    pub abweichung_s: f64,
    /// Zahl der verglichenen Dateien.
    pub dateien: usize,
}

/// Zeitzone und Gang der Kamerauhr aus Dateien mit GPS-Zeit: Kamerazeit (Dateiname) minus GPS-Zeit, auf
/// Viertelstunden gerundet; gewählt wird die häufigste Zeitzone. `None` ohne Dateien mit GPS-Zeit.
pub fn uhrvergleich(bib: &crate::Bibliothek) -> Option<Uhrvergleich> {
    let unterschiede: Vec<f64> = bib
        .clips
        .iter()
        .filter(|c| c.duplikat_von.is_none())
        .filter_map(|c| Some(c.start_s? - c.analyse.gps_utc_s?))
        .filter(|d| d.abs() <= 15.0 * 3600.0)
        .collect();
    let zone = |d: f64| ((d / 900.0).round() * 15.0) as i32;
    let mut zahl: std::collections::BTreeMap<i32, usize> = std::collections::BTreeMap::new();
    for d in &unterschiede {
        *zahl.entry(zone(*d)).or_default() += 1;
    }
    let (&zeitzone_min, _) = zahl.iter().max_by_key(|(_, n)| **n)?;
    let mut rest: Vec<f64> =
        unterschiede.iter().filter(|d| zone(**d) == zeitzone_min).map(|d| d - f64::from(zeitzone_min) * 60.0).collect();
    rest.sort_by(f64::total_cmp);
    Some(Uhrvergleich { zeitzone_min, abweichung_s: rest[rest.len() / 2], dateien: rest.len() })
}

#[cfg(test)]
mod tests {
    #[test]
    fn kalender() {
        assert_eq!(super::zerlegen(1_795_887_663.0), (2026, 11, 28, 17, 41, 3));
        assert_eq!(super::dateiname(0.0), "1970-01-01_00-00-00");
        assert_eq!(super::tag(86_399.0), 0);
        assert_eq!(super::tag(86_400.0), 1);
        for t in [0, 59, 60, 365, 11_016, 20_420, 20_785, -1] {
            let (j, m, d, ..) = super::zerlegen(t.max(0) as f64 * 86_400.0);
            assert_eq!(super::tag_aus_datum(j, m, d), t.max(0));
        }
        assert_eq!(super::wochentag(0), 3, "1.1.1970 war ein Donnerstag");
        assert_eq!(super::wochentag(super::tag_aus_datum(2026, 12, 2)), 2, "2.12.2026 ist ein Mittwoch");
        assert_eq!(super::tage_im_monat(2024, 2), 29);
        assert_eq!(super::tage_im_monat(2026, 12), 31);
    }

    #[test]
    fn uhr_gegen_gps() {
        let mut b = crate::demo();
        assert_eq!(super::uhrvergleich(&b), None);
        // Kamera in MEZ, geht 40 s vor; eine Datei mit Unsinn (12 h daneben) zählt weniger
        for (i, c) in b.clips.iter_mut().enumerate() {
            let start = c.start_s.unwrap();
            c.analyse.gps_utc_s = Some(start - 3600.0 - 40.0 + if i == 2 { 43_200.0 } else { 0.0 });
        }
        let u = super::uhrvergleich(&b).unwrap();
        assert_eq!((u.zeitzone_min, u.abweichung_s, u.dateien), (60, 40.0, 2));
    }
}
