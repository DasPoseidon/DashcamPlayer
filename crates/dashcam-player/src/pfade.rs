//! Speicherorte des Players.
//!
//! Normal liegen Einstellungen, Zwischenspeicher und Daten in den Ordnern des Systems (Linux `~/.config`,
//! `~/.cache`, `~/.local/share`; Windows `%APPDATA%`, `%LOCALAPPDATA%`). **Portabel:** Liegt neben dem Programm
//! (bzw. neben der AppImage-Datei) eine Datei `portable.txt`, kommt alles in den Ordner `DashcamPlayer-Daten`
//! daneben – so läuft der Player z. B. vom USB-Stick, ohne Spuren auf dem Rechner. Die portable Windows-Ausgabe
//! bringt `portable.txt` mit.

use std::path::PathBuf;
use std::sync::OnceLock;

/// Name der Markierungsdatei für den portablen Betrieb.
pub const MARKE: &str = "portable.txt";
/// Ordner für die Daten im portablen Betrieb.
pub const ORDNER: &str = "DashcamPlayer-Daten";

/// Ordner, in dem das Programm liegt (bei einem AppImage: der Ordner der AppImage-Datei).
fn programmordner() -> Option<PathBuf> {
    if let Some(a) = std::env::var_os("APPIMAGE") {
        return PathBuf::from(a).parent().map(PathBuf::from);
    }
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

/// Wurzel des portablen Betriebs, falls die Marke neben dem Programm liegt.
pub fn portabel() -> Option<&'static PathBuf> {
    static WURZEL: OnceLock<Option<PathBuf>> = OnceLock::new();
    WURZEL.get_or_init(|| portabel_in(programmordner()?)).as_ref()
}

fn portabel_in(ordner: PathBuf) -> Option<PathBuf> {
    ordner.join(MARKE).is_file().then(|| ordner.join(ORDNER))
}

/// Einstellungen.
pub fn konfig() -> Option<PathBuf> {
    match portabel() {
        Some(p) => Some(p.join("einstellungen")),
        None => dirs::config_dir().map(|d| d.join("dashcam-player")),
    }
}

/// Zwischenspeicher (Analysen, Kacheln, Offline-Karte, Tempolimits) – darf jederzeit gelöscht werden.
pub fn cache() -> Option<PathBuf> {
    match portabel() {
        Some(p) => Some(p.join("zwischenspeicher")),
        None => dirs::cache_dir().map(|d| d.join("dashcam-player")),
    }
}

/// Ablage des Imports im Zwischenspeicher ([`dp_bibliothek::import_ablage`]): was beim Kopieren sonst neben die
/// Videos käme (Einordnung von der Karte, Fotozeiten, GPS-Begleitdateien).
pub fn import_ablage() -> Option<PathBuf> {
    cache().map(|d| d.join("import"))
}

/// Daten des Nutzers (Lesezeichen, Orte, verworfene Vorschläge).
pub fn daten() -> Option<PathBuf> {
    match portabel() {
        Some(p) => Some(p.join("daten")),
        None => dirs::data_dir().map(|d| d.join("dashcam-player")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marke_schaltet_portabel() {
        let d = std::env::temp_dir().join(format!("dp-portabel-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(portabel_in(d.clone()), None);
        std::fs::write(d.join(MARKE), "").unwrap();
        assert_eq!(portabel_in(d.clone()), Some(d.join(ORDNER)));
        std::fs::remove_dir_all(d).unwrap();
    }
}
