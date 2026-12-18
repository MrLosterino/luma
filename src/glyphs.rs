//! Symbole: die Symbol-Familie „Phosphor“ (Bibliothek egui-phosphor, MIT) als Schrift –
//! einheitlich, in jeder Farbe und Größe scharf. Aktiv (Signalfarbe) = gefüllte Fassung,
//! sonst Umriss. `h` (0..1) ist Überfahren: das Symbol wird dann etwas größer.

use super::*;
use eframe::egui::{Color32, Pos2};
use std::sync::atomic::Ordering;

pub use egui_phosphor::regular as ic;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Live,
    Search,
    Profile,
    Build,
    PickBan,
    Tier,
    Augment,
    Tft,
    News,
    Settings,
    Log,
    Sidebar,
    Language,
    /// Werte: KDA, Vasallen (CS), Schaden, Gold
    Sword,
    Minion,
    Bolt,
    Coin,
}

/// Schriftfamilien der Symbole (siehe `theme::fonts`).
pub const OUTLINE: &str = "icons";
pub const FILLED: &str = "icons-fill";

/// Wie oft ein Symbol gezeichnet wurde (Selbsttest).
pub static DRAWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn code(icon: Icon) -> &'static str {
    match icon {
        Icon::Live => ic::BROADCAST,
        Icon::Search => ic::MAGNIFYING_GLASS,
        Icon::Profile => ic::USER,
        Icon::Build => ic::SHIELD,
        Icon::PickBan => ic::PROHIBIT,
        Icon::Tier => ic::RANKING,
        Icon::Augment => ic::SKETCH_LOGO,
        Icon::Tft => ic::HEXAGON,
        Icon::News => ic::NEWSPAPER,
        Icon::Settings => ic::GEAR_SIX,
        Icon::Log => ic::LIST_BULLETS,
        Icon::Sidebar => ic::SIDEBAR_SIMPLE,
        Icon::Language => ic::TRANSLATE,
        Icon::Sword => ic::SWORD,
        Icon::Minion => ic::GHOST,
        Icon::Bolt => ic::LIGHTNING,
        Icon::Coin => ic::COINS,
    }
}

/// Symbol mittig auf `c`, etwa `s` Punkte groß.
pub fn draw(p: &egui::Painter, c: Pos2, s: f32, icon: Icon, col: Color32, h: f32) {
    draw_code(p, c, s * (1.0 + 0.08 * h.clamp(0.0, 1.0)), code(icon), col, col == ACCENT);
}

/// Beliebiges Zeichen aus der Symbol-Familie (`ic::…`), genau auf der Bildmitte.
pub fn draw_code(p: &egui::Painter, c: Pos2, s: f32, code: &str, col: Color32, filled: bool) {
    DRAWN.fetch_add(1, Ordering::Relaxed);
    let font = FontId::new(s * 1.22, egui::FontFamily::Name(if filled { FILLED } else { OUTLINE }.into()));
    let g = p.layout_no_wrap(code.to_string(), font, col);
    p.galley(c - g.mesh_bounds.center().to_vec2(), g, col);
}
