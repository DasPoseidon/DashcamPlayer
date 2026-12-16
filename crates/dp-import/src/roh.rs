//! Der einzige `unsafe`-Zugriff von dp-import: die Laufwerksart unter Windows erfragen.
#![allow(unsafe_code)]

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

/// Ist `wurzel` (z. B. `E:\`) ein Wechseldatenträger (Kartenleser, USB-Stick)? Feste Platten – auch per USB
/// angeschlossene –, Netz- und optische Laufwerke nicht.
pub fn wechseldatentraeger(wurzel: &Path) -> bool {
    let breit: Vec<u16> = wurzel.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: `breit` ist eine mit 0 abgeschlossene UTF-16-Zeichenkette, die während des Aufrufs lebt.
    let art = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(breit.as_ptr()) };
    art == DRIVE_REMOVABLE
}

/// `DRIVE_REMOVABLE` aus `WinBase.h` (in windows-sys unter `Win32_System_WindowsProgramming`).
const DRIVE_REMOVABLE: u32 = 2;
