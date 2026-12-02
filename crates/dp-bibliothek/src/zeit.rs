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

/// `JJJJ-MM-TT_hh-mm-ss` – für Dateinamen.
pub fn dateiname(s: f64) -> String {
    let (j, mo, t, h, mi, se) = zerlegen(s);
    format!("{j:04}-{mo:02}-{t:02}_{h:02}-{mi:02}-{se:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn kalender() {
        assert_eq!(super::zerlegen(1_795_887_663.0), (2026, 11, 28, 17, 41, 3));
        assert_eq!(super::dateiname(0.0), "1970-01-01_00-00-00");
        assert_eq!(super::tag(86_399.0), 0);
        assert_eq!(super::tag(86_400.0), 1);
    }
}
