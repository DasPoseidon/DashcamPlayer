//! Dateidialoge des Systems. Auf dem Desktop über `rfd`; auf Android gibt es (noch) keine – dort folgt der
//! Speicherzugriff des Systems (Storage Access Framework) mit M8.

use std::path::PathBuf;

/// Ordner wählen.
pub fn ordner() -> Option<PathBuf> {
    #[cfg(not(target_os = "android"))]
    {
        rfd::FileDialog::new().pick_folder()
    }
    #[cfg(target_os = "android")]
    {
        None
    }
}

/// Zieldatei zum Speichern wählen; `filter` = Name des Dateityps, `endung` ohne Punkt.
pub fn speichern(filter: &str, endung: &str, vorschlag: &str) -> Option<PathBuf> {
    #[cfg(not(target_os = "android"))]
    {
        rfd::FileDialog::new().add_filter(filter, &[endung]).set_file_name(vorschlag).save_file()
    }
    #[cfg(target_os = "android")]
    {
        let _ = (filter, endung, vorschlag);
        None
    }
}
