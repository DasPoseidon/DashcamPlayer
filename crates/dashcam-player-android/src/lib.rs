//! Android-Hülle des DashcamPlayers (Spike S2): startet die egui-Oberfläche als NativeActivity.
//!
//! Vorerst die Demo ohne FFmpeg und ohne Dateizugriff – genug, um Darstellung, Touch-Bedienung und Leistung von
//! egui auf dem Handy zu beurteilen. Dekodierung über MediaCodec und Speicherzugriff folgen mit M8.
#![cfg(target_os = "android")]

use winit::platform::android::activity::AndroidApp;

/// Einstiegspunkt, den die NativeActivity aufruft.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let optionen = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    let start = dashcam_player::Start { demo: true, abspielen: true, ..Default::default() };
    if let Err(e) = dashcam_player::starten(start, optionen) {
        eprintln!("DashcamPlayer: {e}");
    }
}
