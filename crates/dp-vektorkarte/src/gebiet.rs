//! Ein Gebiet für die Offline-Karte bestimmen und aus einem (entfernten) Archiv in eine eigene Datei übernehmen.
//!
//! Gebiete: ein Rechteck oder ein **Streifen um Strecken** (Standard: ±2 km um alle Fahrten). In niedrigen
//! Zoomstufen wird immer das ganze umgebende Rechteck genommen, damit die Übersicht nicht löchrig ist.

use crate::pmtiles::{Archiv, Fehler, Kopf, Quelle, kachel_id};
use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Seek, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const ERDUMFANG_M: f64 = 40_075_016.686;
/// Bis zu dieser Zoomstufe nimmt der Streifen das ganze umgebende Rechteck.
pub const UEBERSICHT_BIS: u8 = 10;

/// Kachel (x, y) bei Zoom `z` für einen Ort.
pub fn kachel_bei(lat: f64, lon: f64, z: u8) -> (u32, u32) {
    let (x, y) = kachel_genau(lat, lon, z);
    let n = f64::from(1u32 << z);
    (x.floor().clamp(0.0, n - 1.0) as u32, y.floor().clamp(0.0, n - 1.0) as u32)
}

/// Kachelkoordinaten mit Nachkommastellen.
fn kachel_genau(lat: f64, lon: f64, z: u8) -> (f64, f64) {
    let n = f64::from(1u32 << z);
    let lat = lat.clamp(-85.05, 85.05).to_radians();
    ((lon + 180.0) / 360.0 * n, (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n)
}

/// Alle Kacheln eines Rechtecks bis `max_zoom`.
pub fn rechteck(min_lat: f64, min_lon: f64, max_lat: f64, max_lon: f64, max_zoom: u8) -> BTreeSet<(u8, u32, u32)> {
    let mut aus = BTreeSet::new();
    for z in 0..=max_zoom {
        let (x0, y0) = kachel_bei(max_lat, min_lon, z);
        let (x1, y1) = kachel_bei(min_lat, max_lon, z);
        for x in x0..=x1 {
            for y in y0..=y1 {
                aus.insert((z, x, y));
            }
        }
    }
    aus
}

/// Kacheln im Streifen von `radius_m` um die Punkte (Breite, Länge) bis `max_zoom`; bis [`UEBERSICHT_BIS`] das
/// umgebende Rechteck.
pub fn streifen(punkte: &[(f64, f64)], radius_m: f64, max_zoom: u8) -> BTreeSet<(u8, u32, u32)> {
    let mut aus = BTreeSet::new();
    if punkte.is_empty() {
        return aus;
    }
    let (mut la0, mut la1, mut lo0, mut lo1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for &(la, lo) in punkte {
        (la0, la1, lo0, lo1) = (la0.min(la), la1.max(la), lo0.min(lo), lo1.max(lo));
    }
    let rand = radius_m / 111_000.0;
    aus.extend(rechteck(la0 - rand, lo0 - rand, la1 + rand, lo1 + rand, UEBERSICHT_BIS.min(max_zoom)));
    for z in UEBERSICHT_BIS + 1..=max_zoom {
        let n = 1i64 << z;
        for &(la, lo) in punkte {
            let (px, py) = kachel_genau(la, lo, z);
            let r = radius_m / (ERDUMFANG_M * la.to_radians().cos() / n as f64);
            let (x0, x1) = (((px - r).floor() as i64).max(0), ((px + r).floor() as i64).min(n - 1));
            let (y0, y1) = (((py - r).floor() as i64).max(0), ((py + r).floor() as i64).min(n - 1));
            for x in x0..=x1 {
                for y in y0..=y1 {
                    aus.insert((z, x as u32, y as u32));
                }
            }
        }
    }
    aus
}

/// Ort der Kacheldaten in der Quelle: (Kachel-ID, Offset, Länge).
pub fn orte<Q: Quelle>(quelle: &Archiv<Q>, kacheln: &BTreeSet<(u8, u32, u32)>) -> Result<Vec<(u64, u64, u32)>, Fehler> {
    let mut v = Vec::with_capacity(kacheln.len());
    for &(z, x, y) in kacheln {
        let id = kachel_id(z, x, y);
        if let Some((o, l)) = quelle.finden(id)? {
            v.push((id, o, l));
        }
    }
    Ok(v)
}

/// Fortschritt beim Übernehmen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stand {
    pub bytes: u64,
    pub bytes_gesamt: u64,
}

/// Kacheln aus `quelle` in eine neue Datei `ziel` übernehmen (Daten bleiben gepackt wie in der Quelle).
/// Benachbarte Kacheln werden zu großen Teilabrufen zusammengefasst. Die Datei entsteht erst als `*.teil` und
/// wird am Ende umbenannt.
pub fn uebernehmen<Q: Quelle>(
    quelle: &Archiv<Q>,
    orte: &[(u64, u64, u32)],
    ziel: &Path,
    metadaten: &str,
    abbrechen: &AtomicBool,
    fortschritt: &mut dyn FnMut(Stand),
) -> Result<(), Fehler> {
    let f = |e: std::io::Error| Fehler(e.to_string());
    let teil = ziel.with_extension("pmtiles.teil");
    let daten_pfad = ziel.with_extension("pmtiles.daten");
    let ergebnis = (|| {
        // 1) Daten nach Offset in der Quelle sortiert in eine Zwischendatei, gleiche Inhalte nur einmal
        let mut nach_offset: Vec<(u64, u64, u32)> = orte.to_vec();
        nach_offset.sort_by_key(|&(_, o, _)| o);
        let gesamt: u64 = {
            let mut schon = BTreeSet::new();
            nach_offset.iter().filter(|(_, o, _)| schon.insert(*o)).map(|(_, _, l)| u64::from(*l)).sum()
        };
        let mut daten = std::fs::File::create(&daten_pfad).map_err(f)?;
        let mut ort_im_ziel: HashMap<u64, (u64, u32)> = HashMap::new(); // Quell-Offset → Ziel
        let mut geschrieben = 0u64;
        let mut i = 0;
        while i < nach_offset.len() {
            if abbrechen.load(Ordering::Relaxed) {
                return Err(Fehler("abgebrochen".into()));
            }
            // Block: aufeinanderfolgende Kacheln mit kleinen Lücken, höchstens 8 MiB
            let start = nach_offset[i].1;
            let mut ende = start + u64::from(nach_offset[i].2);
            let mut j = i + 1;
            while j < nach_offset.len() {
                let (_, o, l) = nach_offset[j];
                let neues_ende = ende.max(o + u64::from(l));
                if o > ende + 256 * 1024 || neues_ende - start > 8 * 1024 * 1024 {
                    break;
                }
                ende = neues_ende;
                j += 1;
            }
            let block = quelle.quelle.lesen(start, ende - start)?;
            for &(_, o, l) in &nach_offset[i..j] {
                if let std::collections::hash_map::Entry::Vacant(e) = ort_im_ziel.entry(o) {
                    let a = (o - start) as usize;
                    daten.write_all(&block[a..a + l as usize]).map_err(f)?;
                    e.insert((geschrieben, l));
                    geschrieben += u64::from(l);
                }
            }
            fortschritt(Stand { bytes: geschrieben, bytes_gesamt: gesamt });
            i = j;
        }
        daten.flush().map_err(f)?;
        drop(daten);
        // 2) Verzeichnis (nach Kachel-ID) und Datei zusammensetzen
        let mut eintraege: Vec<(u64, u64, u32)> =
            orte.iter().map(|&(id, o, _)| (id, ort_im_ziel[&o].0, ort_im_ziel[&o].1)).collect();
        eintraege.sort_by_key(|e| e.0);
        let zooms: Vec<u8> = eintraege.iter().map(|e| crate::pmtiles::kachel_zxy(e.0).0).collect();
        let mut kopf = Kopf { ..quelle.kopf };
        kopf.min_zoom = zooms.iter().copied().min().unwrap_or(0);
        kopf.max_zoom = zooms.iter().copied().max().unwrap_or(0);
        let (wurzel, blaetter, eintraege_n) = crate::pmtiles::verzeichnisse(&eintraege);
        kopf.kompression_intern = 2;
        kopf.geclustert = false;
        kopf.wurzel = (crate::pmtiles::KOPF_LAENGE as u64, wurzel.len() as u64);
        kopf.metadaten = (kopf.wurzel.0 + kopf.wurzel.1, metadaten.len() as u64);
        kopf.blaetter = (kopf.metadaten.0 + kopf.metadaten.1, blaetter.len() as u64);
        kopf.daten = (kopf.blaetter.0 + kopf.blaetter.1, geschrieben);
        kopf.adressiert = eintraege.len() as u64;
        kopf.eintraege = eintraege_n as u64;
        kopf.inhalte = ort_im_ziel.len() as u64;
        let mut aus = std::io::BufWriter::new(std::fs::File::create(&teil).map_err(f)?);
        aus.write_all(&kopf.schreiben()).map_err(f)?;
        aus.write_all(&wurzel).map_err(f)?;
        aus.write_all(metadaten.as_bytes()).map_err(f)?;
        aus.write_all(&blaetter).map_err(f)?;
        let mut d = std::fs::File::open(&daten_pfad).map_err(f)?;
        d.rewind().map_err(f)?;
        let mut puffer = vec![0u8; 1 << 20];
        loop {
            let n = d.read(&mut puffer).map_err(f)?;
            if n == 0 {
                break;
            }
            aus.write_all(&puffer[..n]).map_err(f)?;
        }
        aus.flush().map_err(f)?;
        drop(aus);
        std::fs::rename(&teil, ziel).map_err(f)
    })();
    let _ = std::fs::remove_file(&daten_pfad);
    if ergebnis.is_err() {
        let _ = std::fs::remove_file(&teil);
    }
    ergebnis
}

/// Tag (JJJJMMTT) `tage_zurueck` Tage vor heute (UTC).
pub fn datum_vor(tage_zurueck: i64) -> String {
    let jetzt = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    // Tage seit 1970 → Kalenderdatum (Verfahren nach H. Hinnant)
    let z = jetzt.div_euclid(86_400) - tage_zurueck + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let tag = doy - (153 * mp + 2) / 5 + 1;
    let monat = if mp < 10 { mp + 3 } else { mp - 9 };
    let jahr = yoe + era * 400 + i64::from(monat <= 2);
    format!("{jahr:04}{monat:02}{tag:02}")
}

/// Adresse der täglichen Protomaps-Builds (OpenStreetMap-Daten, ODbL).
pub const BUILD_ADRESSE: &str = "https://build.protomaps.com/";

/// Neuesten verfügbaren Build suchen (heute bis 14 Tage zurück) und öffnen.
#[cfg(feature = "netz")]
pub fn neuester_build(user_agent: &str) -> Result<(String, Archiv<crate::pmtiles::Http>), Fehler> {
    for zurueck in 0..15 {
        let tag = datum_vor(zurueck);
        let q = crate::pmtiles::Http::neu(&format!("{BUILD_ADRESSE}{tag}.pmtiles"), user_agent);
        if q.vorhanden() {
            return Ok((tag, Archiv::oeffnen(q)?));
        }
    }
    Err(Fehler("kein Kartenbuild gefunden".into()))
}

/// Größe der Kacheldaten (gleiche Inhalte einmal gezählt).
pub fn groesse(orte: &[(u64, u64, u32)]) -> u64 {
    let mut schon = BTreeSet::new();
    orte.iter().filter(|(_, o, _)| schon.insert(*o)).map(|(_, _, l)| u64::from(*l)).sum()
}

#[cfg(all(test, feature = "netz"))]
mod messung {
    use super::*;

    /// Größen echter Gebiete – nur mit `DP_NETZTEST=1`; lädt nur Verzeichnisse, keine Kacheldaten.
    #[test]
    fn groessen_echter_gebiete() {
        if std::env::var_os("DP_NETZTEST").is_none() {
            return;
        }
        let (tag, a) = neuester_build("DashcamPlayer-Test/0.1").unwrap();
        eprintln!("Build {tag}, Zoom {}..{}", a.kopf.min_zoom, a.kopf.max_zoom);
        let mb = |o: &[(u64, u64, u32)]| groesse(o) as f64 / 1e6;
        let zeile = |name: &str, k: BTreeSet<(u8, u32, u32)>| {
            let t = std::time::Instant::now();
            let o = orte(&a, &k).unwrap();
            eprintln!("{name}: {} Kacheln, {:.1} MB ({:.1?})", o.len(), mb(&o), t.elapsed());
        };
        zeile("Welt z0–6", rechteck(-85.0, -180.0, 85.0, 180.0, 6));
        for z in [8, 10, 12, 13] {
            zeile(&format!("Deutschland z0–{z}"), rechteck(47.2, 5.8, 55.1, 15.1, z));
        }
        zeile("Stadt 20×20 km z0–15", rechteck(51.42, 7.35, 51.60, 7.64, 15));
        let strecke: Vec<(f64, f64)> =
            (0..=1000).map(|i| (51.5 + 0.9 * f64::from(i) / 1000.0, 7.5 + 2.2 * f64::from(i) / 1000.0)).collect();
        for r in [500.0, 2000.0] {
            zeile(&format!("Strecke ~200 km ±{r} m z0–15"), streifen(&strecke, r, 15));
        }
        // Auf Wunsch den Streifen um die Demo-Runde (51,5° N / 7,5° O) als Datei ablegen – für Bildschirmfotos
        if let Some(ziel) = std::env::var_os("DP_GEBIET_ZIEL") {
            let runde: Vec<(f64, f64)> = (0..360)
                .map(|i| {
                    let w = f64::from(i).to_radians();
                    (51.5 + 0.01 * w.sin(), 7.5 + 0.016 * w.cos())
                })
                .collect();
            let o = orte(&a, &streifen(&runde, 2000.0, 15)).unwrap();
            let t = std::time::Instant::now();
            uebernehmen(&a, &o, Path::new(&ziel), "{\"build\":\"test\"}", &AtomicBool::new(false), &mut |_| {})
                .unwrap();
            eprintln!("Demo-Runde: {} Kacheln, {:.1} MB in {:.1?}", o.len(), mb(&o), t.elapsed());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pmtiles::{Archiv, Datei, schreiben};

    #[test]
    fn kacheln_fuer_orte() {
        // Zoom 10 bei 51,51° N / 7,47° O → 533/340 (nachgerechnet)
        assert_eq!(kachel_bei(51.51, 7.47, 10), (533, 340));
        assert_eq!(kachel_bei(0.0, 0.0, 0), (0, 0));
        let r = rechteck(51.4, 7.3, 51.6, 7.6, 12);
        assert!(r.contains(&(0, 0, 0)) && r.iter().all(|k| k.0 <= 12));
        // Streifen: hohe Zoomstufen nur nahe der Strecke
        let strecke: Vec<(f64, f64)> = (0..200).map(|i| (51.5, 7.3 + i as f64 * 0.001)).collect();
        let s = streifen(&strecke, 500.0, 15);
        let z15: Vec<_> = s.iter().filter(|k| k.0 == 15).collect();
        let (_, y_strecke) = kachel_bei(51.5, 7.4, 15);
        assert!(!z15.is_empty());
        assert!(z15.iter().all(|k| (i64::from(k.2) - i64::from(y_strecke)).abs() <= 2), "Streifen bleibt schmal");
        assert!(s.len() < rechteck(51.45, 7.25, 51.55, 7.55, 15).len());
    }

    #[test]
    fn gebiet_uebernehmen() {
        // Quelle: alle Kacheln eines kleinen Rechtecks bis Zoom 12, gzip-gepackt
        let gebiet = rechteck(51.45, 7.40, 51.55, 7.55, 12);
        let kacheln: Vec<(u64, Vec<u8>)> = gebiet
            .iter()
            .map(|&(z, x, y)| {
                let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
                e.write_all(format!("{z}/{x}/{y}").as_bytes()).unwrap();
                (kachel_id(z, x, y), e.finish().unwrap())
            })
            .collect();
        let vorlage = Kopf { kompression_kacheln: 2, kacheltyp: 1, max_zoom: 12, ..Kopf::default() };
        let quelle = Archiv::oeffnen(schreiben(&kacheln, &vorlage, b"{}")).unwrap();
        // Ziel: Streifen um eine kurze Strecke bis Zoom 12
        let auswahl = streifen(&[(51.5, 7.45), (51.5, 7.46)], 300.0, 12);
        let o = orte(&quelle, &auswahl).unwrap();
        assert_eq!(o.len(), auswahl.iter().filter(|k| gebiet.contains(k)).count());
        let d = std::env::temp_dir().join(format!("dp-gebiet-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ziel = d.join("karte.pmtiles");
        let mut meldungen = 0;
        uebernehmen(&quelle, &o, &ziel, "{\"name\":\"Test\"}", &AtomicBool::new(false), &mut |_| meldungen += 1)
            .unwrap();
        assert!(meldungen > 0);
        let neu = Archiv::oeffnen(Datei::oeffnen(&ziel).unwrap()).unwrap();
        for &(z, x, y) in auswahl.iter().filter(|k| gebiet.contains(k)) {
            assert_eq!(neu.kachel(z, x, y).unwrap().unwrap(), format!("{z}/{x}/{y}").into_bytes());
        }
        // nicht ausgewählt → nicht drin
        let fremd = gebiet.iter().find(|k| !auswahl.contains(k)).unwrap();
        assert!(neu.kachel(fremd.0, fremd.1, fremd.2).unwrap().is_none());
        assert!(!d.join("karte.pmtiles.teil").exists() && !d.join("karte.pmtiles.daten").exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
