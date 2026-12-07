//! LUMAs eigene Linien-Symbole (gezeichnet, keine Schrift-Emoji und keine fremden Logos):
//! einheitlich dünn wie im alten LUMA (Bild 6), in jeder Farbe und Größe scharf. `h` (0..1)
//! ist Überfahren/aktiv: dann bewegt sich jedes Symbol ein wenig (Lupe kippt, Zahnrad dreht,
//! Wellen gehen auf …).

use super::*;
use eframe::egui::{Color32, Pos2, Vec2};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::Ordering;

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
    /// Werte: KDA, Vasallen (CS), Schaden, Gold
    Sword,
    Minion,
    Bolt,
    Coin,
}

/// Wie oft ein Symbol gezeichnet wurde (Selbsttest).
pub static DRAWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Symbol mittig auf `c`, etwa `s` Punkte groß.
pub fn draw(p: &egui::Painter, c: Pos2, s: f32, icon: Icon, col: Color32, h: f32) {
    DRAWN.fetch_add(1, Ordering::Relaxed);
    let u = s / 16.0;
    let h = h.clamp(0.0, 1.0);
    let st = Stroke::new(1.5 * u.max(0.8), col);
    // Punkt in Symbol-Einheiten (−8..8), gedreht um `ang` und verschoben um `off`
    let at = |x: f32, y: f32, ang: f32, off: Vec2| {
        let (sn, cs) = ang.sin_cos();
        c + (vec2(x * cs - y * sn, x * sn + y * cs) + off) * u
    };
    let poly = |pts: &[(f32, f32)], ang: f32, off: Vec2, closed: bool| {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| at(x, y, ang, off)).collect();
        if closed {
            p.add(egui::Shape::closed_line(v, st));
        } else {
            p.add(egui::Shape::line(v, st));
        }
    };
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32, stroke: Stroke| {
        let n = 14;
        let v: Vec<Pos2> = (0..=n).map(|i| a0 + (a1 - a0) * i as f32 / n as f32).map(|a| c + vec2(cx + r * a.cos(), cy + r * a.sin()) * u).collect();
        p.add(egui::Shape::line(v, stroke));
    };
    match icon {
        Icon::Live => {
            // Sendepunkt mit zwei Wellen je Seite; überfahren gehen die Wellen auf
            p.circle_filled(c, 2.4 * u, col);
            let q = PI / 4.0;
            for (k, r) in [(0, 5.0), (1, 8.0)] {
                let r = r + h * 0.8 * (k + 1) as f32;
                let s2 = Stroke::new(st.width, alpha(col, if k == 0 { 255 } else { (150.0 + 105.0 * h) as u8 }));
                arc(0.0, 0.0, r, -q, q, s2);
                arc(0.0, 0.0, r, PI - q, PI + q, s2);
            }
        }
        Icon::Search => {
            let ang = -h * 0.3;
            let o = vec2(0.0, 0.0);
            let m = at(-1.5, -1.5, ang, o);
            p.circle_stroke(m, 5.0 * u, st);
            poly(&[(2.2, 2.2), (6.5, 6.5)], ang, o, false);
        }
        Icon::Profile => {
            let up = vec2(0.0, -h * 1.0);
            p.circle_stroke(at(0.0, -3.6, 0.0, up), 3.2 * u, st);
            arc(0.0, 8.5, 6.5, PI * 1.08, PI * 1.92, st);
        }
        Icon::Build => {
            // Schild, überfahren leicht größer
            let k = 1.0 + 0.1 * h;
            let pts: Vec<(f32, f32)> = [(0.0, -7.0), (6.0, -4.8), (5.4, 1.0), (0.0, 7.0), (-5.4, 1.0), (-6.0, -4.8)].iter().map(|&(x, y)| (x * k, y * k)).collect();
            poly(&pts, 0.0, Vec2::ZERO, true);
            poly(&[(0.0, -3.6 * k), (0.0, 3.6 * k)], 0.0, Vec2::ZERO, false);
        }
        Icon::PickBan => {
            p.circle_stroke(c, 6.4 * u, st);
            let ang = PI / 4.0 + h * PI / 2.0;
            poly(&[(-4.5, 0.0), (4.5, 0.0)], ang, Vec2::ZERO, false);
        }
        Icon::Tier => {
            // drei Säulen, überfahren wachsen sie nacheinander
            for (i, base) in [5.0f32, 9.0, 13.0].into_iter().enumerate() {
                let grow = (h * 3.0 - i as f32).clamp(0.0, 1.0) * 1.5;
                let x = -6.0 + i as f32 * 4.6;
                let r = Rect::from_min_max(c + vec2(x - 1.6, 6.5 - base - grow) * u, c + vec2(x + 1.6, 6.5) * u);
                p.rect_stroke(r, CornerRadius::same(1), st, egui::StrokeKind::Middle);
            }
        }
        Icon::Augment => {
            poly(&[(0.0, -6.5), (6.0, -1.8), (0.0, 7.0), (-6.0, -1.8)], 0.0, Vec2::ZERO, true);
            poly(&[(-6.0, -1.8), (6.0, -1.8)], 0.0, Vec2::ZERO, false);
            if h > 0.0 {
                let sp = Stroke::new(st.width * 0.9, alpha(col, (255.0 * h) as u8));
                let sc = c + vec2(6.5, -6.5) * u;
                let l = 2.2 * u * h;
                p.line_segment([sc - vec2(l, 0.0), sc + vec2(l, 0.0)], sp);
                p.line_segment([sc - vec2(0.0, l), sc + vec2(0.0, l)], sp);
            }
        }
        Icon::Tft => {
            let ang = h * PI / 6.0;
            let pts: Vec<(f32, f32)> = (0..6).map(|i| (i as f32 * TAU / 6.0 + PI / 6.0)).map(|a| (6.6 * a.cos(), 6.6 * a.sin())).collect();
            poly(&pts, ang, Vec2::ZERO, true);
            p.circle_filled(c, 1.8 * u, col);
        }
        Icon::News => {
            let r = Rect::from_center_size(c, vec2(11.0, 14.0) * u);
            p.rect_stroke(r, CornerRadius::same((2.0 * u) as u8), st, egui::StrokeKind::Middle);
            for (i, w) in [6.0f32, 6.0, 3.8].into_iter().enumerate() {
                let y = -3.4 + i as f32 * 3.4;
                let w = w + if i == 2 { h * 2.2 } else { 0.0 };
                poly(&[(-3.0, y), (-3.0 + w, y)], 0.0, Vec2::ZERO, false);
            }
        }
        Icon::Settings => {
            // Zahnrad, dreht sich beim Überfahren
            let rot = h * PI / 4.0;
            p.circle_stroke(c, 4.6 * u, st);
            p.circle_stroke(c, 1.8 * u, st);
            for i in 0..8 {
                let a = rot + i as f32 * TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 4.6 * u, c + d * 7.0 * u], Stroke::new(st.width * 1.5, col));
            }
        }
        Icon::Log => {
            let r = Rect::from_center_size(c + vec2(0.0, 0.8) * u, vec2(11.0, 13.0) * u);
            p.rect_stroke(r, CornerRadius::same((2.0 * u) as u8), st, egui::StrokeKind::Middle);
            let clip = Rect::from_center_size(c + vec2(0.0, -5.6 - h) * u, vec2(5.0, 2.6) * u);
            p.rect_filled(clip, CornerRadius::same(1), col);
            for i in 0..3 {
                let y = -1.6 + i as f32 * 3.0;
                poly(&[(-3.0, y), (3.0, y)], 0.0, Vec2::ZERO, false);
            }
        }
        Icon::Sword => {
            poly(&[(-5.5, 5.5), (5.5, -5.5), (6.2, -6.2)], 0.0, Vec2::ZERO, false);
            poly(&[(-4.6, 0.8), (-0.8, 4.6)], 0.0, Vec2::ZERO, false);
            poly(&[(-4.0, 4.0), (-6.4, 6.4)], 0.0, Vec2::ZERO, false);
        }
        Icon::Minion => {
            // Helm eines Vasallen
            arc(0.0, 1.5, 6.0, PI, TAU, st);
            poly(&[(-7.0, 1.5), (7.0, 1.5)], 0.0, Vec2::ZERO, false);
            poly(&[(-3.5, 1.5), (-3.5, 6.0), (3.5, 6.0), (3.5, 1.5)], 0.0, Vec2::ZERO, false);
            poly(&[(0.0, -4.5), (0.0, -7.0)], 0.0, Vec2::ZERO, false);
        }
        Icon::Bolt => {
            poly(&[(1.8, -7.0), (-4.0, 1.2), (0.2, 1.2), (-1.8, 7.0), (4.0, -1.2), (-0.2, -1.2)], 0.0, Vec2::ZERO, true);
        }
        Icon::Coin => {
            p.circle_stroke(c, 6.0 * u, st);
            p.circle_stroke(c, 3.2 * u, Stroke::new(st.width * 0.8, alpha(col, 170)));
        }
    }
}

/// Symbol in einer Zeile reservieren und zeichnen.
pub fn icon(ui: &mut Ui, s: f32, icon: Icon, col: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(s, s), Sense::hover());
    draw(ui.painter(), r.center(), s, icon, col, 0.0);
}
