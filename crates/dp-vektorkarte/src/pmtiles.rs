//! PMTiles Version 3: ein Archiv für Kacheln mit Verzeichnis, adressiert über die Hilbert-Kurve.
//! Spezifikation: <https://github.com/protomaps/PMTiles/blob/main/spec/v3/spec.md>

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use std::collections::HashMap;
use std::io::{Read, Write};

pub const KOPF_LAENGE: usize = 127;
/// Kopf und Wurzelverzeichnis müssen in die ersten 16 KiB passen.
const WURZEL_MAX: usize = 16_384 - KOPF_LAENGE;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fehler(pub String);

impl std::fmt::Display for Fehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn fehler(e: impl std::fmt::Display) -> Fehler {
    Fehler(e.to_string())
}

/// Kachel (z, x, y) → Kachel-ID: Anzahl aller Kacheln der Stufen darunter plus Hilbert-Index.
pub fn kachel_id(z: u8, x: u32, y: u32) -> u64 {
    let basis: u64 = (0..z).map(|i| 1u64 << (2 * i)).sum();
    let n = 1u64 << z;
    let (mut x, mut y) = (u64::from(x), u64::from(y));
    let mut d = 0u64;
    let mut s = n / 2;
    while s > 0 {
        let rx = u64::from(x & s > 0);
        let ry = u64::from(y & s > 0);
        d += s * s * ((3 * rx) ^ ry);
        // drehen
        if ry == 0 {
            if rx == 1 {
                // nur die unteren Bits zählen für die folgenden Stufen
                x = s - 1 - (x & (s - 1));
                y = s - 1 - (y & (s - 1));
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    basis + d
}

/// Kachel-ID → (z, x, y).
pub fn kachel_zxy(id: u64) -> (u8, u32, u32) {
    let mut basis = 0u64;
    let mut z = 0u8;
    loop {
        let anzahl = 1u64 << (2 * z);
        if id < basis + anzahl {
            break;
        }
        basis += anzahl;
        z += 1;
    }
    let mut t = id - basis;
    let n = 1u64 << z;
    let (mut x, mut y) = (0u64, 0u64);
    let mut s = 1u64;
    while s < n {
        let rx = 1 & (t / 2);
        let ry = 1 & (t ^ rx);
        if ry == 0 {
            if rx == 1 {
                x = s - 1 - x;
                y = s - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        x += s * rx;
        y += s * ry;
        t /= 4;
        s *= 2;
    }
    (z, x as u32, y as u32)
}

/// Verzeichniseintrag. `lauf == 0`: Verweis auf ein Unterverzeichnis (Offset relativ zu den Blattverzeichnissen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Eintrag {
    pub id: u64,
    pub offset: u64,
    pub laenge: u32,
    pub lauf: u32,
}

fn varint_schreiben(v: &mut Vec<u8>, mut n: u64) {
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            v.push(b);
            return;
        }
        v.push(b | 0x80);
    }
}

fn varint_lesen(d: &[u8], pos: &mut usize) -> Result<u64, Fehler> {
    let mut n = 0u64;
    for verschiebung in (0..64).step_by(7) {
        let b = *d.get(*pos).ok_or_else(|| Fehler("Verzeichnis zu kurz".into()))?;
        *pos += 1;
        n |= u64::from(b & 0x7f) << verschiebung;
        if b & 0x80 == 0 {
            return Ok(n);
        }
    }
    Err(Fehler("Varint zu lang".into()))
}

fn gz_entpacken(d: &[u8]) -> Result<Vec<u8>, Fehler> {
    let mut aus = Vec::new();
    GzDecoder::new(d).read_to_end(&mut aus).map_err(fehler)?;
    Ok(aus)
}

fn gz_packen(d: &[u8]) -> Vec<u8> {
    let mut e = GzEncoder::new(Vec::new(), Compression::default());
    e.write_all(d).expect("Speicher");
    e.finish().expect("Speicher")
}

/// Verzeichnis lesen (bereits entpackt).
pub fn verzeichnis_lesen(d: &[u8]) -> Result<Vec<Eintrag>, Fehler> {
    let mut p = 0;
    let n = varint_lesen(d, &mut p)? as usize;
    if n > 10_000_000 {
        return Err(Fehler("Verzeichnis unplausibel groß".into()));
    }
    let mut e = vec![Eintrag { id: 0, offset: 0, laenge: 0, lauf: 0 }; n];
    let mut id = 0u64;
    for x in &mut e {
        id += varint_lesen(d, &mut p)?;
        x.id = id;
    }
    for x in &mut e {
        x.lauf = varint_lesen(d, &mut p)? as u32;
    }
    for x in &mut e {
        x.laenge = varint_lesen(d, &mut p)? as u32;
    }
    for i in 0..n {
        let v = varint_lesen(d, &mut p)?;
        e[i].offset = if v == 0 && i > 0 { e[i - 1].offset + u64::from(e[i - 1].laenge) } else { v.saturating_sub(1) };
    }
    Ok(e)
}

/// Verzeichnis schreiben (noch nicht gepackt).
pub fn verzeichnis_schreiben(e: &[Eintrag]) -> Vec<u8> {
    let mut v = Vec::new();
    varint_schreiben(&mut v, e.len() as u64);
    let mut letzte = 0;
    for x in e {
        varint_schreiben(&mut v, x.id - letzte);
        letzte = x.id;
    }
    for x in e {
        varint_schreiben(&mut v, u64::from(x.lauf));
    }
    for x in e {
        varint_schreiben(&mut v, u64::from(x.laenge));
    }
    for (i, x) in e.iter().enumerate() {
        if i > 0 && x.offset == e[i - 1].offset + u64::from(e[i - 1].laenge) {
            varint_schreiben(&mut v, 0);
        } else {
            varint_schreiben(&mut v, x.offset + 1);
        }
    }
    v
}

/// Kopf eines Archivs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Kopf {
    pub wurzel: (u64, u64),
    pub metadaten: (u64, u64),
    pub blaetter: (u64, u64),
    pub daten: (u64, u64),
    pub adressiert: u64,
    pub eintraege: u64,
    pub inhalte: u64,
    pub geclustert: bool,
    /// 1 = keine, 2 = gzip
    pub kompression_intern: u8,
    pub kompression_kacheln: u8,
    /// 1 = MVT
    pub kacheltyp: u8,
    pub min_zoom: u8,
    pub max_zoom: u8,
    /// min_lon, min_lat, max_lon, max_lat in 1e-7 Grad
    pub grenzen: [i32; 4],
    pub mitte_zoom: u8,
    pub mitte: [i32; 2],
}

impl Kopf {
    pub fn lesen(b: &[u8]) -> Result<Self, Fehler> {
        if b.len() < KOPF_LAENGE || &b[..7] != b"PMTiles" {
            return Err(Fehler("kein PMTiles-Archiv".into()));
        }
        if b[7] != 3 {
            return Err(Fehler(format!("PMTiles-Version {} nicht unterstützt", b[7])));
        }
        let u = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().expect("8 Bytes"));
        let i32_ = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().expect("4 Bytes"));
        Ok(Self {
            wurzel: (u(8), u(16)),
            metadaten: (u(24), u(32)),
            blaetter: (u(40), u(48)),
            daten: (u(56), u(64)),
            adressiert: u(72),
            eintraege: u(80),
            inhalte: u(88),
            geclustert: b[96] == 1,
            kompression_intern: b[97],
            kompression_kacheln: b[98],
            kacheltyp: b[99],
            min_zoom: b[100],
            max_zoom: b[101],
            grenzen: [i32_(102), i32_(106), i32_(110), i32_(114)],
            mitte_zoom: b[118],
            mitte: [i32_(119), i32_(123)],
        })
    }

    pub fn schreiben(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(KOPF_LAENGE);
        b.extend_from_slice(b"PMTiles");
        b.push(3);
        for v in [
            self.wurzel.0,
            self.wurzel.1,
            self.metadaten.0,
            self.metadaten.1,
            self.blaetter.0,
            self.blaetter.1,
            self.daten.0,
            self.daten.1,
            self.adressiert,
            self.eintraege,
            self.inhalte,
        ] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&[
            u8::from(self.geclustert),
            self.kompression_intern,
            self.kompression_kacheln,
            self.kacheltyp,
            self.min_zoom,
            self.max_zoom,
        ]);
        for g in self.grenzen {
            b.extend_from_slice(&g.to_le_bytes());
        }
        b.push(self.mitte_zoom);
        for m in self.mitte {
            b.extend_from_slice(&m.to_le_bytes());
        }
        debug_assert_eq!(b.len(), KOPF_LAENGE);
        b
    }
}

/// Woher die Bytes kommen: Datei, Speicher oder HTTP-Teilabruf.
pub trait Quelle {
    fn lesen(&self, offset: u64, laenge: u64) -> Result<Vec<u8>, Fehler>;
}

impl Quelle for Vec<u8> {
    fn lesen(&self, offset: u64, laenge: u64) -> Result<Vec<u8>, Fehler> {
        let (a, b) = (offset as usize, (offset + laenge) as usize);
        self.get(a..b).map(<[u8]>::to_vec).ok_or_else(|| Fehler("außerhalb des Archivs".into()))
    }
}

/// Lokale Datei.
pub struct Datei(std::sync::Mutex<std::fs::File>);

impl Datei {
    pub fn oeffnen(p: &std::path::Path) -> Result<Self, Fehler> {
        Ok(Self(std::sync::Mutex::new(std::fs::File::open(p).map_err(|e| Fehler(format!("{}: {e}", p.display())))?)))
    }
}

impl Quelle for Datei {
    fn lesen(&self, offset: u64, laenge: u64) -> Result<Vec<u8>, Fehler> {
        use std::io::Seek;
        let mut f = self.0.lock().map_err(fehler)?;
        f.seek(std::io::SeekFrom::Start(offset)).map_err(fehler)?;
        let mut b = vec![0; laenge as usize];
        f.read_exact(&mut b).map_err(fehler)?;
        Ok(b)
    }
}

/// Entferntes Archiv über HTTP-Teilabrufe (`Range`).
#[cfg(feature = "netz")]
pub struct Http {
    agent: ureq::Agent,
    pub url: String,
}

#[cfg(feature = "netz")]
impl Http {
    pub fn neu(url: &str, user_agent: &str) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .user_agent(user_agent)
            .timeout_global(Some(std::time::Duration::from_secs(120)))
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build()
            .into();
        Self { agent, url: url.to_owned() }
    }

    /// Gibt es das Archiv? (Kopf lesbar)
    pub fn vorhanden(&self) -> bool {
        self.lesen(0, KOPF_LAENGE as u64).is_ok_and(|k| Kopf::lesen(&k).is_ok())
    }
}

#[cfg(feature = "netz")]
impl Quelle for Http {
    fn lesen(&self, offset: u64, laenge: u64) -> Result<Vec<u8>, Fehler> {
        if laenge == 0 {
            return Ok(Vec::new());
        }
        let mut antwort = self
            .agent
            .get(&self.url)
            .header("Range", &format!("bytes={offset}-{}", offset + laenge - 1))
            .call()
            .map_err(fehler)?;
        if antwort.status().as_u16() != 206 {
            return Err(Fehler(format!("Server liefert keine Teilabrufe (HTTP {})", antwort.status())));
        }
        let b = antwort.body_mut().with_config().limit(laenge + 1024).read_to_vec().map_err(fehler)?;
        if b.len() as u64 != laenge {
            return Err(Fehler(format!("{} statt {laenge} Bytes erhalten", b.len())));
        }
        Ok(b)
    }
}

/// Gemerkte Blattverzeichnisse nach (Offset, Länge).
type Blaetter = HashMap<(u64, u64), std::sync::Arc<Vec<Eintrag>>>;

/// Ein geöffnetes Archiv. Blattverzeichnisse werden gemerkt.
pub struct Archiv<Q: Quelle> {
    pub quelle: Q,
    pub kopf: Kopf,
    wurzel: Vec<Eintrag>,
    blaetter: std::sync::Mutex<Blaetter>,
}

impl<Q: Quelle> Archiv<Q> {
    pub fn oeffnen(quelle: Q) -> Result<Self, Fehler> {
        // Kopf und Wurzel liegen in den ersten 16 KiB
        let anfang = quelle.lesen(0, KOPF_LAENGE as u64)?;
        let kopf = Kopf::lesen(&anfang)?;
        let roh = quelle.lesen(kopf.wurzel.0, kopf.wurzel.1)?;
        let wurzel = verzeichnis_lesen(&Self::entpacken_intern(&kopf, &roh)?)?;
        Ok(Self { quelle, kopf, wurzel, blaetter: Default::default() })
    }

    fn entpacken_intern(kopf: &Kopf, d: &[u8]) -> Result<Vec<u8>, Fehler> {
        match kopf.kompression_intern {
            1 => Ok(d.to_vec()),
            2 => gz_entpacken(d),
            k => Err(Fehler(format!("Kompression {k} nicht unterstützt"))),
        }
    }

    fn blatt(&self, offset: u64, laenge: u64) -> Result<std::sync::Arc<Vec<Eintrag>>, Fehler> {
        if let Some(b) = self.blaetter.lock().map_err(fehler)?.get(&(offset, laenge)) {
            return Ok(b.clone());
        }
        let roh = self.quelle.lesen(self.kopf.blaetter.0 + offset, laenge)?;
        let e = std::sync::Arc::new(verzeichnis_lesen(&Self::entpacken_intern(&self.kopf, &roh)?)?);
        self.blaetter.lock().map_err(fehler)?.insert((offset, laenge), e.clone());
        Ok(e)
    }

    /// Wo liegen die Daten der Kachel (Offset im Archiv, Länge)? `None`, wenn es sie nicht gibt.
    pub fn finden(&self, id: u64) -> Result<Option<(u64, u32)>, Fehler> {
        let mut dir: std::sync::Arc<Vec<Eintrag>> = std::sync::Arc::new(self.wurzel.clone());
        for _ in 0..4 {
            let i = dir.partition_point(|e| e.id <= id);
            let Some(e) = i.checked_sub(1).map(|j| dir[j]) else { return Ok(None) };
            if e.lauf == 0 {
                dir = self.blatt(e.offset, u64::from(e.laenge))?;
                continue;
            }
            return Ok((id < e.id + u64::from(e.lauf)).then_some((self.kopf.daten.0 + e.offset, e.laenge)));
        }
        Err(Fehler("Verzeichnisse zu tief verschachtelt".into()))
    }

    /// Metadaten (JSON) des Archivs.
    pub fn metadaten(&self) -> Result<String, Fehler> {
        let roh = self.quelle.lesen(self.kopf.metadaten.0, self.kopf.metadaten.1)?;
        let d = Self::entpacken_intern(&self.kopf, &roh).unwrap_or(roh);
        String::from_utf8(d).map_err(fehler)
    }

    /// Daten einer Kachel, entpackt.
    pub fn kachel(&self, z: u8, x: u32, y: u32) -> Result<Option<Vec<u8>>, Fehler> {
        let Some((o, l)) = self.finden(kachel_id(z, x, y))? else { return Ok(None) };
        let roh = self.quelle.lesen(o, u64::from(l))?;
        match self.kopf.kompression_kacheln {
            1 => Ok(Some(roh)),
            2 => gz_entpacken(&roh).map(Some),
            k => Err(Fehler(format!("Kachel-Kompression {k} nicht unterstützt"))),
        }
    }
}

/// Wurzel- und Blattverzeichnisse (gepackt) für sortierte Einträge: passt alles in die Wurzel, gibt es keine
/// Blätter; sonst werden immer größere Blätter gebildet, bis die Wurzel passt.
fn verzeichnis_mit_blaettern(eintraege: &[Eintrag]) -> (Vec<u8>, Vec<u8>) {
    let ganz = gz_packen(&verzeichnis_schreiben(eintraege));
    if ganz.len() <= WURZEL_MAX {
        return (ganz, Vec::new());
    }
    let mut groesse = 4096;
    loop {
        let mut blaetter = Vec::new();
        let mut wurzel_e = Vec::new();
        for teil in eintraege.chunks(groesse) {
            let b = gz_packen(&verzeichnis_schreiben(teil));
            wurzel_e.push(Eintrag { id: teil[0].id, offset: blaetter.len() as u64, laenge: b.len() as u32, lauf: 0 });
            blaetter.extend_from_slice(&b);
        }
        let w = gz_packen(&verzeichnis_schreiben(&wurzel_e));
        if w.len() <= WURZEL_MAX {
            return (w, blaetter);
        }
        groesse *= 2;
    }
}

/// Verzeichnisse für (Kachel-ID, Offset, Länge), sortiert nach ID; gleiche Kacheln hintereinander werden Läufe.
/// Liefert (Wurzel, Blätter, Anzahl Einträge).
pub fn verzeichnisse(kacheln: &[(u64, u64, u32)]) -> (Vec<u8>, Vec<u8>, usize) {
    let mut eintraege: Vec<Eintrag> = Vec::new();
    for &(id, offset, laenge) in kacheln {
        match eintraege.last_mut() {
            Some(l) if l.offset == offset && l.laenge == laenge && l.id + u64::from(l.lauf) == id => l.lauf += 1,
            _ => eintraege.push(Eintrag { id, offset, laenge, lauf: 1 }),
        }
    }
    let (w, b) = verzeichnis_mit_blaettern(&eintraege);
    (w, b, eintraege.len())
}

/// Neues Archiv aus Kacheln (ID → Inhalt, so wie sie im Archiv liegen sollen, also schon gepackt).
/// Gleiche Inhalte werden nur einmal gespeichert, aufeinanderfolgende gleiche als Lauf.
pub fn schreiben(kacheln: &[(u64, Vec<u8>)], vorlage: &Kopf, metadaten: &[u8]) -> Vec<u8> {
    let mut sortiert: Vec<&(u64, Vec<u8>)> = kacheln.iter().collect();
    sortiert.sort_by_key(|(id, _)| *id);
    let mut daten = Vec::new();
    let mut schon: HashMap<&[u8], (u64, u32)> = HashMap::new();
    let mut eintraege: Vec<Eintrag> = Vec::new();
    for (id, inhalt) in sortiert {
        let (offset, laenge) = *schon.entry(inhalt.as_slice()).or_insert_with(|| {
            let o = daten.len() as u64;
            daten.extend_from_slice(inhalt);
            (o, inhalt.len() as u32)
        });
        match eintraege.last_mut() {
            Some(l) if l.offset == offset && l.laenge == laenge && l.id + u64::from(l.lauf) == *id => l.lauf += 1,
            _ => eintraege.push(Eintrag { id: *id, offset, laenge, lauf: 1 }),
        }
    }
    let (wurzel, blaetter) = verzeichnis_mit_blaettern(&eintraege);
    let mut kopf = *vorlage;
    kopf.kompression_intern = 2;
    kopf.geclustert = true;
    kopf.wurzel = (KOPF_LAENGE as u64, wurzel.len() as u64);
    kopf.metadaten = (kopf.wurzel.0 + kopf.wurzel.1, metadaten.len() as u64);
    kopf.blaetter = (kopf.metadaten.0 + kopf.metadaten.1, blaetter.len() as u64);
    kopf.daten = (kopf.blaetter.0 + kopf.blaetter.1, daten.len() as u64);
    kopf.adressiert = kacheln.len() as u64;
    kopf.eintraege = eintraege.len() as u64;
    kopf.inhalte = schon.len() as u64;
    let mut aus = kopf.schreiben();
    aus.extend_from_slice(&wurzel);
    aus.extend_from_slice(metadaten);
    aus.extend_from_slice(&blaetter);
    aus.extend_from_slice(&daten);
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Echter Abruf aus einem Protomaps-Build – nur mit `DP_NETZTEST=1`.
    #[cfg(feature = "netz")]
    #[test]
    fn echter_build() {
        if std::env::var_os("DP_NETZTEST").is_none() {
            return;
        }
        let tag = std::env::var("DP_BUILD").unwrap_or_else(|_| "20261201".into());
        let q = Http::neu(&format!("https://build.protomaps.com/{tag}.pmtiles"), "DashcamPlayer-Test/0.1");
        let a = Archiv::oeffnen(q).unwrap();
        assert_eq!((a.kopf.kacheltyp, a.kopf.kompression_kacheln), (1, 2));
        let welt = a.kachel(0, 0, 0).unwrap().unwrap();
        assert!(welt.len() > 1000);
        let ort = a.kachel(10, 533, 340).unwrap().unwrap();
        eprintln!("z0: {} Bytes, z10: {} Bytes", welt.len(), ort.len());
        assert!(ort.len() > 1000);
    }

    #[test]
    fn kachel_ids_wie_in_der_spezifikation() {
        assert_eq!(kachel_id(0, 0, 0), 0);
        assert_eq!(kachel_id(1, 0, 0), 1);
        assert_eq!(kachel_id(1, 0, 1), 2);
        assert_eq!(kachel_id(1, 1, 1), 3);
        assert_eq!(kachel_id(1, 1, 0), 4);
        assert_eq!(kachel_id(2, 0, 0), 5);
        assert_eq!(kachel_id(3, 7, 0), 21 + 63); // 1 + 4 + 16 Kacheln darunter
        // hin und zurück für viele Kacheln
        for z in 0..12u8 {
            let n = 1u32 << z;
            for (x, y) in [(0, 0), (n - 1, 0), (0, n - 1), (n - 1, n - 1), (n / 3, n / 5), (n / 2, n / 2)] {
                assert_eq!(kachel_zxy(kachel_id(z, x, y)), (z, x, y), "z{z} {x} {y}");
            }
        }
    }

    #[test]
    fn verzeichnis_hin_und_zurueck() {
        let e = vec![
            Eintrag { id: 5, offset: 0, laenge: 10, lauf: 1 },
            Eintrag { id: 6, offset: 10, laenge: 20, lauf: 3 },
            Eintrag { id: 100, offset: 0, laenge: 10, lauf: 1 },
        ];
        assert_eq!(verzeichnis_lesen(&verzeichnis_schreiben(&e)).unwrap(), e);
    }

    #[test]
    fn archiv_schreiben_und_lesen_auch_mit_blaettern() {
        for anzahl in [20u32, 40_000] {
            // Zoom 10: viele Kacheln, jede vierte gleich (wie Meer), gzip-gepackt
            let kacheln: Vec<(u64, Vec<u8>)> = (0..anzahl)
                .map(|i| {
                    let inhalt = if i % 4 == 0 { b"meer".to_vec() } else { format!("kachel {i}").into_bytes() };
                    (kachel_id(10, i % 1024, i / 1024), gz_packen(&inhalt))
                })
                .collect();
            let vorlage = Kopf { kompression_kacheln: 2, kacheltyp: 1, max_zoom: 10, min_zoom: 10, ..Kopf::default() };
            let roh = schreiben(&kacheln, &vorlage, b"{}");
            let a = Archiv::oeffnen(roh).unwrap();
            assert_eq!(a.kopf.adressiert, u64::from(anzahl));
            if anzahl > 1000 {
                assert!(a.kopf.blaetter.1 > 0, "großes Archiv braucht Blattverzeichnisse");
            }
            for i in [0, 1, 2, 3, anzahl / 2, anzahl - 1] {
                let erwartet = if i % 4 == 0 { "meer".to_owned() } else { format!("kachel {i}") };
                assert_eq!(a.kachel(10, i % 1024, i / 1024).unwrap().unwrap(), erwartet.into_bytes(), "{anzahl} {i}");
            }
            assert!(a.kachel(10, 1023, 1023).unwrap().is_none());
            assert!(a.kachel(9, 0, 0).unwrap().is_none());
        }
    }
}
