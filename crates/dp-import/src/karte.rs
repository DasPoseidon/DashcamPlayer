//! Speicherkarten erkennen: Einhängepunkte von Wechseldatenträgern suchen und prüfen, ob darauf
//! Dashcam-Aufnahmen liegen.

use crate::ist_video;
use dc_format::ereignis::{Sicherung, einordnen};
use dc_heuristik::{aufnahme_schluessel, erkenne_rolle};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kartenart {
    /// `TeslaCam`-Ordner (USB-Stick/SSD im Tesla).
    Tesla,
    /// Andere Dashcam (Novatek/Viofo, Vantrue, …).
    Dashcam,
}

/// Eine erkannte Karte.
#[derive(Debug, Clone, PartialEq)]
pub struct Karte {
    pub pfad: PathBuf,
    pub art: Kartenart,
    pub videos: usize,
    /// Davon gesichert (inkl. Parkmodus).
    pub gesicherte: usize,
}

/// Höchstens so tief und so viele Einträge durchsuchen – eine Karte mit Dashcam-Aufnahmen hat sie flach.
const MAX_TIEFE: usize = 5;
const MAX_EINTRAEGE: usize = 50_000;

/// Prüft einen Ordner: liegen Dashcam-Aufnahmen darin? Nur lesend.
pub fn untersuchen(pfad: &Path) -> Option<Karte> {
    let mut k = Karte { pfad: pfad.to_path_buf(), art: Kartenart::Dashcam, videos: 0, gesicherte: 0 };
    let mut dashcam_namen = 0;
    let mut eintraege = 0;
    let mut stapel = vec![(pfad.to_path_buf(), 0usize)];
    while let Some((ordner, tiefe)) = stapel.pop() {
        let Ok(rd) = std::fs::read_dir(&ordner) else { continue };
        for e in rd.flatten() {
            eintraege += 1;
            if eintraege > MAX_EINTRAEGE {
                break;
            }
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(typ) = e.file_type() else { continue };
            if typ.is_dir() {
                if name.starts_with('.') || name.eq_ignore_ascii_case("System Volume Information") {
                    continue;
                }
                if name.eq_ignore_ascii_case("TeslaCam") {
                    k.art = Kartenart::Tesla;
                }
                if tiefe < MAX_TIEFE {
                    stapel.push((p, tiefe + 1));
                }
            } else if typ.is_file() && ist_video(&p) {
                k.videos += 1;
                if aufnahme_schluessel(&name).is_some() || erkenne_rolle(&name).is_some() {
                    dashcam_namen += 1;
                }
                let ro = e.metadata().map(|m| m.permissions().readonly()).unwrap_or(false);
                if einordnen(&p, ro).sicherung != Sicherung::Ungesichert {
                    k.gesicherte += 1;
                }
            }
        }
    }
    (k.art == Kartenart::Tesla && k.videos > 0 || dashcam_namen > 0).then_some(k)
}

/// Einhängepunkte von Wechseldatenträgern (ohne Prüfung auf Dashcam-Inhalt).
pub fn einhaengepunkte() -> Vec<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/mounts").map(|t| linux_einhaengepunkte(&t)).unwrap_or_default()
    }
    #[cfg(target_os = "macos")]
    {
        std::fs::read_dir("/Volumes")
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| !p.is_symlink()).collect())
            .unwrap_or_default()
    }
    #[cfg(windows)]
    {
        // nur Wechseldatenträger (Kartenleser, USB-Sticks) – keine festen Platten, auch nicht per USB (Bericht
        // 2026-12-16: zweite Festplatte mit der Bibliothek wurde als Karte erkannt)
        ('D'..='Z')
            .map(|b| PathBuf::from(format!("{b}:\\")))
            .filter(|p| crate::roh::wechseldatentraeger(p) && p.is_dir())
            .collect()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        Vec::new()
    }
}

/// `/proc/mounts` → Einhängepunkte mit Karten-Dateisystem unter `/media`, `/run/media` oder `/mnt`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn linux_einhaengepunkte(mounts: &str) -> Vec<PathBuf> {
    const SYSTEME: &[&str] = &["vfat", "exfat", "msdos", "fuseblk", "ntfs", "ntfs3", "fuse.exfat"];
    mounts
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (_, punkt, typ) = (f.next()?, f.next()?, f.next()?);
            let punkt = oktal_entschluesseln(punkt);
            // auch direkt auf /mnt eingehängt (Bericht 2026-12-02)
            let ort = punkt == "/mnt" || ["/media/", "/run/media/", "/mnt/"].iter().any(|v| punkt.starts_with(v));
            (ort && SYSTEME.contains(&typ)).then(|| PathBuf::from(punkt))
        })
        .collect()
}

/// `/proc/mounts` schreibt Leerzeichen usw. als `\040`.
fn oktal_entschluesseln(s: &str) -> String {
    let b = s.as_bytes();
    let mut aus = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..=i + 3].iter().all(|c| (b'0'..=b'7').contains(c)) {
            aus.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            aus.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&aus).into_owned()
}

/// Alle erkannten Dashcam-Karten: Einhängepunkte plus `zusaetzlich` (z. B. für Tests oder von Hand gewählt).
pub fn finden(zusaetzlich: &[PathBuf]) -> Vec<Karte> {
    einhaengepunkte().iter().chain(zusaetzlich).filter_map(|p| untersuchen(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_mounts() {
        let t = "/dev/sda1 / ext4 rw 0 0\n\
                 /dev/sdb1 /media/nutzer/A229\\040PRO vfat rw,nosuid 0 0\n\
                 /dev/sdc1 /run/media/nutzer/TESLA exfat rw 0 0\n\
                 tmpfs /run/user/1000 tmpfs rw 0 0\n\
                 /dev/sdd1 /media/nutzer/daten ext4 rw 0 0\n\
                 /dev/sde1 /mnt vfat ro 0 0\n\
                 /dev/sdf1 /mnt2 vfat ro 0 0\n";
        assert_eq!(
            linux_einhaengepunkte(t),
            vec![
                PathBuf::from("/media/nutzer/A229 PRO"),
                PathBuf::from("/run/media/nutzer/TESLA"),
                PathBuf::from("/mnt")
            ]
        );
    }
}
