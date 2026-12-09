//! Farben je Erscheinungsbild. Der Player folgt dem hellen oder dunklen Thema des Systems (oder der Einstellung);
//! die Akzentfarben sind für dunklen Grund gewählt und werden auf hellem Grund abgedunkelt, damit Text und Linien
//! lesbar bleiben. Was über dem Video liegt (HUD, Schilder), bleibt unverändert.

use egui::Color32;
use serde::{Deserialize, Serialize};

/// Erscheinungsbild: dem System folgen oder fest hell/dunkel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Erscheinungsbild {
    #[default]
    System,
    Hell,
    Dunkel,
}

impl Erscheinungsbild {
    pub const ALLE: [Erscheinungsbild; 3] = [Self::System, Self::Hell, Self::Dunkel];

    pub fn aus_text(t: &str) -> Option<Self> {
        match t {
            "system" => Some(Self::System),
            "hell" | "light" => Some(Self::Hell),
            "dunkel" | "dark" => Some(Self::Dunkel),
            _ => None,
        }
    }

    /// Deutscher Quelltext für die Oberfläche (über den Katalog übersetzt).
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "wie das System",
            Self::Hell => "hell",
            Self::Dunkel => "dunkel",
        }
    }

    /// Thema setzen; bei „wie das System“ das selbst erkannte Thema des Systems (`system`, siehe
    /// [`crate::systemthema`]), sonst das, was egui erkennt.
    pub fn anwenden(self, ctx: &egui::Context, system: Option<bool>) {
        ctx.set_theme(match self {
            Self::System => match system {
                Some(true) => egui::ThemePreference::Dark,
                Some(false) => egui::ThemePreference::Light,
                None => egui::ThemePreference::System,
            },
            Self::Hell => egui::ThemePreference::Light,
            Self::Dunkel => egui::ThemePreference::Dark,
        });
    }
}

/// Akzentfarbe passend zum Grund: auf hellem Grund abgedunkelt.
pub fn passend(dunkel: bool, c: Color32) -> Color32 {
    if dunkel {
        return c;
    }
    let f = |v: u8| (f32::from(v) * 0.7) as u8;
    Color32::from_rgba_unmultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

/// Wie [`passend`], mit dem Thema der Oberfläche `ui`.
pub fn fb(ui: &egui::Ui, c: Color32) -> Color32 {
    passend(ui.visuals().dark_mode, c)
}

/// Zwei Farben je Thema: (dunkel, hell).
pub fn je(dunkel: bool, d: Color32, h: Color32) -> Color32 {
    if dunkel { d } else { h }
}

/// Anfangsort für Dialoge, die beim Arbeiten wachsen: waagerecht mittig, oben mit etwas Abstand (Pivot
/// `CENTER_TOP`) – mittig verankert sprängen ihre Knöpfe nach oben, sobald Ergebniszeilen dazukommen.
pub fn oben_mittig(ctx: &egui::Context) -> egui::Pos2 {
    let r = ctx.content_rect();
    egui::pos2(r.center().x, r.top() + (r.height() * 0.08).clamp(24.0, 80.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abdunkeln_und_einstellung() {
        let rot = Color32::from_rgb(255, 107, 92);
        assert_eq!(passend(true, rot), rot);
        assert_eq!(passend(false, rot), Color32::from_rgb(178, 74, 64));
        assert_eq!(Erscheinungsbild::aus_text("light"), Some(Erscheinungsbild::Hell));
        let json = serde_json::to_string(&Erscheinungsbild::Dunkel).unwrap();
        assert_eq!(json, "\"dunkel\"");
        assert_eq!(serde_json::from_str::<Erscheinungsbild>("\"system\"").unwrap(), Erscheinungsbild::System);
    }
}
