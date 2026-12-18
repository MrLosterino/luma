//! Kurzmeldungen unten rechts als Stapel: die neueste liegt vorne, ältere schauen dahinter
//! hervor. Zeigt die Maus darauf, klappt der Stapel auf, jede Meldung ist lesbar und die Zeit
//! bleibt stehen.

use super::*;

/// Kurzmeldung: seit wann (egui-Zeit), Text, geklappt.
pub(super) struct Toast {
    at: f64,
    text: String,
    ok: bool,
}

/// So lange bleibt eine Kurzmeldung stehen (Sekunden), höchstens so viele auf einmal.
const TOAST_LIFE: f64 = 4.2;
const TOAST_MAX: usize = 4;
/// Breite, Abstand zum Fensterrand und wie weit ältere Meldungen hervorschauen.
const WIDTH: f32 = 330.0;
const EDGE: f32 = 18.0;
const PEEK: f32 = 9.0;

impl App {
    /// Neue Erfolgs- und Fehlermeldungen aus dem Protokoll als Stapel zeigen.
    pub(super) fn draw_toasts(&mut self, ctx: &egui::Context, s: &Shared, now: f64) {
        let shot = self.screenshot.is_some();
        let shot_toasts = shot && std::env::var("LUMA_SHOT_TOAST").as_deref() == Ok("1");
        let newest = s.log.front().map(|e| e.0);
        let fresh: Vec<(String, bool)> = s
            .log
            .iter()
            .take_while(|(at, _)| *at > self.toast_seen)
            .filter_map(|(_, m)| {
                if let Some(r) = m.strip_prefix("✓ ") {
                    Some((r.to_string(), true))
                } else if let Some(r) = m.strip_prefix("✗ ") {
                    Some((r.to_string(), false))
                } else if m == "Spiel automatisch angenommen." {
                    Some((m.clone(), true))
                } else {
                    None
                }
            })
            .collect();
        if let Some(n) = newest {
            self.toast_seen = self.toast_seen.max(n);
        }
        // Prüfbild: das Demo-Spiel läuft dort schon, die Meldungen aus der Champion-Auswahl
        // fehlen also – drei Beispiele zeigen, wie der Stapel aussieht.
        let fresh = if shot_toasts && fresh.is_empty() && self.toasts.is_empty() && self.frame <= 2 {
            vec![
                ("Item-Set „LUMA Lux“ gesetzt.".to_string(), true),
                ("Zauber gesetzt: Blitz + Zünden".to_string(), true),
                ("Spiel automatisch angenommen.".to_string(), true),
            ]
        } else {
            fresh
        };
        if !shot || shot_toasts {
            for (text, ok) in fresh.into_iter().rev() {
                self.toasts.push(Toast { at: now, text, ok });
            }
        }
        if self.toasts.is_empty() {
            self.toast_area = Rect::NOTHING;
            return;
        }
        // Maus über dem Stapel: aufklappen und die Zeit anhalten
        let open = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| self.toast_area.contains(p));
        if open {
            let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
            for t in &mut self.toasts {
                t.at += dt;
            }
        }
        // Prüfbild: Meldungen stehen bleiben lassen
        let age = |t: &Toast| if shot_toasts { (now - t.at).min(1.0) } else { (now - t.at).max(0.0) };
        self.toasts.retain(|t| age(t) < TOAST_LIFE);
        let extra = self.toasts.len().saturating_sub(TOAST_MAX);
        self.toasts.drain(..extra);
        if self.toasts.is_empty() {
            self.toast_area = Rect::NOTHING;
            return;
        }
        let still = reduced_motion();
        let e = ctx.animate_bool_with_time(egui::Id::new("toast_open"), open, if still { 0.0 } else { 0.18 });
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("luma_toasts")));
        let n = self.toasts.len();
        // vorne = neueste; Höhe je Meldung nach ihrem Text
        let galleys: Vec<_> = self.toasts.iter().rev().map(|t| p.layout(tr(&t.text), FontId::proportional(13.5), TEXT, WIDTH - 62.0)).collect();
        let heights: Vec<f32> = galleys.iter().map(|g| (g.size().y + 22.0).max(44.0)).collect();
        let bottom = screen.bottom() - EDGE;
        let front = Rect::from_min_max(pos2(screen.right() - EDGE - WIDTH, bottom - heights[0]), pos2(screen.right() - EDGE, bottom));
        let mut area = front;
        let mut moving = e > 0.0 && e < 1.0;
        let mut next_change = TOAST_LIFE;
        let mut places = Vec::with_capacity(n);
        let mut y = bottom;
        for (i, t) in self.toasts.iter().rev().enumerate() {
            let a = age(t);
            let slide = if still { 1.0 } else { ease_out((a / 0.2).clamp(0.0, 1.0) as f32) };
            let fade = if still { 1.0 } else { ((TOAST_LIFE - a) / 0.3).clamp(0.0, 1.0) as f32 };
            if slide < 1.0 || fade < 1.0 {
                moving = true;
            }
            next_change = next_change.min(if fade < 1.0 { 0.02 } else { TOAST_LIFE - 0.3 - a });
            let list = Rect::from_min_max(pos2(front.left(), y - heights[i]), pos2(front.right(), y));
            y = list.top() - 8.0;
            let k = i as f32;
            let stacked = Rect::from_min_max(pos2(front.left() + 8.0 * k, front.top() - PEEK * k), pos2(front.right() - 8.0 * k, front.bottom() - PEEK * k));
            let mix = |a: f32, b: f32| a + (b - a) * e;
            let rect = Rect::from_min_max(pos2(mix(stacked.left(), list.left()), mix(stacked.top(), list.top())), pos2(mix(stacked.right(), list.right()), mix(stacked.bottom(), list.bottom())));
            let rect = rect.translate(vec2(0.0, (1.0 - slide) * 14.0));
            area = area.union(rect);
            places.push((rect, slide.min(fade)));
        }
        // von hinten nach vorne zeichnen
        for (i, t) in self.toasts.iter().rev().enumerate().rev() {
            let (rect, o) = places[i];
            let op = |c: Color32| c.gamma_multiply(o);
            let rad = CornerRadius::same(R_CARD);
            p.rect_filled(rect, rad, op(CARD2));
            p.rect_stroke(rect, rad, Stroke::new(1.0, op(BORDER)), egui::StrokeKind::Inside);
            // Inhalt der hinteren Meldungen erst beim Aufklappen
            let c = if i == 0 { o } else { o * e };
            if c <= 0.01 {
                continue;
            }
            let col = if t.ok { GOOD } else { LOSS };
            let sq = Rect::from_center_size(pos2(rect.left() + 23.0, rect.center().y), vec2(20.0, 20.0));
            p.rect_filled(sq, CornerRadius::same(5), col.gamma_multiply(c));
            let ink = Stroke::new(2.0, INK.gamma_multiply(c));
            let m = sq.center();
            if t.ok {
                p.add(egui::Shape::line(vec![m + vec2(-4.5, 0.5), m + vec2(-1.2, 3.8), m + vec2(4.8, -3.4)], ink));
            } else {
                p.line_segment([m + vec2(-3.6, -3.6), m + vec2(3.6, 3.6)], ink);
                p.line_segment([m + vec2(-3.6, 3.6), m + vec2(3.6, -3.6)], ink);
            }
            let g = galleys[i].clone();
            p.galley_with_override_text_color(pos2(rect.left() + 44.0, rect.center().y - g.size().y / 2.0), g, TEXT.gamma_multiply(c));
        }
        self.toast_area = area;
        self.drawn.toasts = n;
        if shot_toasts {
            return;
        }
        if moving || open {
            ctx.request_repaint_after(std::time::Duration::from_millis(AMBIENT_MS));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(next_change.max(0.02)));
        }
    }
}
