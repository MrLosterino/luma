//! Bewegung und Stimmung: Federn für alles, was wandert oder gedrückt wird, gestaffeltes
//! Auftauchen der Karten, Anheben beim Zeigen und die Farbstimmung aus dem Champion-Bild
//! hinter der Seite. Alles hier steht still, wenn in Windows „Animationseffekte“ aus sind.

use super::*;
use std::sync::atomic::AtomicU64;

/// Zeitpunkt (Sekunden, als Bits), ab dem die sichtbare Ansicht auftaucht.
static VIEW_AT: AtomicU64 = AtomicU64::new(0);
/// Dauer, bis eine Karte steht, und größter Versatz zwischen oberster und unterster.
const REVEAL: f64 = 0.42;
const REVEAL_SPREAD: f64 = 0.18;
/// Überblenden der Farbstimmung beim Wechsel des Champions.
const MOOD_FADE: f64 = 0.7;

/// Ansicht gewechselt (Seite, Reiter, Filter): ihre Karten tauchen neu auf.
pub(crate) fn view_changed(now: f64) {
    VIEW_AT.store(now.to_bits(), Ordering::Relaxed);
}

/// Schnell los, lang auslaufend (exponentiell).
pub(crate) fn ease_expo(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 { 1.0 } else { 1.0 - 2f32.powf(-10.0 * t) }
}

/// Schwingt kurz über das Ziel hinaus.
pub(crate) fn ease_back(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.4 * u * u * u + 1.4 * u * u
}

/// Feder: folgt `target` mit Schwung. `k` = Härte, `z` = Dämpfung (1 = kein Überschwingen).
/// Beim ersten Mal steht der Wert sofort; neue Bilder nur, solange sich etwas bewegt.
pub(crate) fn spring(ctx: &egui::Context, id: egui::Id, target: f32, k: f32, z: f32) -> f32 {
    if reduced_motion() {
        ctx.data_mut(|d| d.insert_temp(id, (target, 0.0f32, 0.0f64)));
        return target;
    }
    let now = ctx.input(|i| i.time);
    let (mut x, mut v, last) = ctx.data(|d| d.get_temp::<(f32, f32, f64)>(id)).unwrap_or((target, 0.0, now));
    // nach einer Pause ohne Zeichnen mit einem normalen Schritt loslaufen, nicht mit einem Sprung
    let gap = now - last;
    let dt = if gap > 0.1 { 1.0 / 60.0 } else { gap.max(0.0) } as f32;
    let steps = (dt * 240.0).ceil().max(1.0);
    let h = dt / steps;
    for _ in 0..steps as usize {
        v += (k * (target - x) - 2.0 * z * k.sqrt() * v) * h;
        x += v * h;
    }
    let size = target.abs().max(1.0) * 0.002;
    if (x - target).abs() < size && v.abs() < size * 20.0 {
        (x, v) = (target, 0.0);
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, (x, v, now)));
    x
}

/// Strecke von `a` bis `b`, deren vordere Kante schneller läuft als die hintere: die Markierung
/// dehnt sich beim Wandern und zieht sich am Ziel wieder zusammen.
pub(crate) fn elastic(ctx: &egui::Context, id: egui::Id, a: f32, b: f32) -> (f32, f32) {
    let was = ctx.data(|d| d.get_temp::<(f32, f32, f64)>(id.with("a"))).map_or(a, |s| s.0);
    let (ka, kb) = if a >= was { (260.0, 620.0) } else { (620.0, 260.0) };
    (spring(ctx, id.with("a"), a, ka, 0.82), spring(ctx, id.with("b"), b, kb, 0.82))
}

/// Inhalt taucht nach einem Wechsel der Ansicht auf: von oben nach unten leicht versetzt,
/// jeder Teil steigt ein Stück und wird sichtbar.
pub(crate) fn reveal<T>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> T) -> T {
    let t = if reduced_motion() {
        1.0
    } else {
        let now = ui.input(|i| i.time);
        let clip = ui.clip_rect();
        let at = ui.cursor().min;
        let place = ((at.y - clip.top()) / 900.0).clamp(0.0, 1.0) as f64 + ((at.x - clip.left()) / clip.width().max(1.0)).clamp(0.0, 1.0) as f64 * 0.35;
        let since = now - f64::from_bits(VIEW_AT.load(Ordering::Relaxed)) - place * REVEAL_SPREAD;
        ease_expo((since / REVEAL) as f32)
    };
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    ui.scope(|ui| {
        ui.multiply_opacity(t);
        ui.with_visual_transform(egui::emath::TSTransform::from_translation(vec2(0.0, (1.0 - t) * 26.0)), add).inner
    })
    .inner
}

/// Anklickbare Fläche hebt sich beim Zeigen leicht an und wirft dann einen weichen Schatten.
/// Gibt die verschobene Fläche zurück, in die gezeichnet wird.
pub(crate) fn lift(p: &egui::Painter, rect: Rect, radius: u8, h: f32) -> Rect {
    if h <= 0.0 || reduced_motion() {
        return rect;
    }
    let r = rect.translate(vec2(0.0, -2.0 * h));
    let shadow = egui::Shadow { offset: [0, (7.0 * h) as i8], blur: (20.0 * h) as u8, spread: 0, color: Color32::from_black_alpha((130.0 * h) as u8) };
    p.add(shadow.as_shape(r, CornerRadius::same(radius)));
    r
}

/// Ringe, die sich von `c` ausbreiten und dabei verblassen.
pub(crate) fn ripples(ui: &Ui, clip: Rect, c: egui::Pos2, from: f32, to: f32, col: Color32, secs: f32) {
    let p = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
    let time = if reduced_motion() { 0.4 } else { ui.input(|i| i.time) as f32 / secs };
    for k in 0..4 {
        let f = (time + k as f32 / 4.0).rem_euclid(1.0);
        let a = (1.0 - f).powf(1.5) * (f * 6.0).min(1.0);
        p.circle_stroke(c, from + (to - from) * f, Stroke::new(1.5, alpha(col, (a * 150.0) as u8)));
    }
    if !reduced_motion() {
        ambient(ui);
    }
}

/// Lage des Mauszeigers im Fenster (−1 … 1), weich nachgezogen; 0, wenn LUMA nicht vorne ist.
fn drift(ui: &Ui) -> egui::Vec2 {
    let ctx = ui.ctx();
    let size = ctx.content_rect();
    let goal = match ctx.pointer_latest_pos().filter(|_| WINDOW_ACTIVE.load(Ordering::Relaxed)) {
        Some(p) => ((p - size.center()) / (size.size() * 0.5)).clamp(vec2(-1.0, -1.0), vec2(1.0, 1.0)),
        None => egui::Vec2::ZERO,
    };
    let id = egui::Id::new("luma_drift");
    vec2(spring(ctx, id.with("x"), goal.x, 40.0, 1.0), spring(ctx, id.with("y"), goal.y, 40.0, 1.0))
}

/// Fläche mit Deckkraft je Stelle. `stops` = (Anteil 0..1, Deckkraft 0..1), `down` = von oben nach unten.
fn shade(rect: Rect, col: Color32, stops: &[(f32, f32)], down: bool) -> egui::Mesh {
    let mut m = egui::Mesh::default();
    for (i, (f, a)) in stops.iter().enumerate() {
        let c = col.gamma_multiply(*a);
        let (p, q) = if down {
            let y = rect.top() + rect.height() * f;
            (pos2(rect.left(), y), pos2(rect.right(), y))
        } else {
            let x = rect.left() + rect.width() * f;
            (pos2(x, rect.top()), pos2(x, rect.bottom()))
        };
        m.colored_vertex(p, c);
        m.colored_vertex(q, c);
        if i > 0 {
            let n = i as u32 * 2;
            m.add_triangle(n - 2, n - 1, n);
            m.add_triangle(n - 1, n, n + 1);
        }
    }
    m
}

/// Farbstimmung hinter der Seite: Champion jetzt und davor, Beginn des Überblendens.
#[derive(Default)]
pub struct Mood {
    want: i64,
    now: i64,
    old: i64,
    at: f64,
}

impl Mood {
    pub(super) fn unset(&self) -> bool {
        self.want == 0
    }
    pub(super) fn start(&mut self, champ: Option<i64>) {
        self.want = champ.unwrap_or(0);
    }
}

impl App {
    /// Wie `appear`, aber mit der vollen Dauer: für Diagramme, Ringe und Balken, die sich aufbauen.
    pub(super) fn grow(&mut self, ui: &Ui, key: impl std::hash::Hash + std::fmt::Debug, delay: f64, dur: f64) -> f32 {
        if reduced_motion() {
            return 1.0;
        }
        let now = ui.input(|i| i.time);
        let e = self.anim.entry(egui::Id::new(key)).or_insert((now, self.frame));
        e.1 = self.frame;
        let t = ((now - e.0 - delay) / dur).clamp(0.0, 1.0) as f32;
        if t < 1.0 {
            self.drawn.animating += 1;
            ui.ctx().request_repaint();
        }
        // sanft los und sanft an
        t * t * (3.0 - 2.0 * t)
    }

    fn splash_tex(&mut self, champ: i64, kind: &str) -> Option<egui::TextureHandle> {
        let id = ddragon::champion(champ).map(|c| c.id).filter(|i| !i.is_empty())?;
        self.icons.get(&format!("{kind}_{champ}"), Some(ddragon::champion_splash_url(&id)))
    }

    /// Großes Champion-Bild rechts in einer Karte, das nach links in die Kartenfarbe übergeht.
    /// Es fährt beim Erscheinen ein Stück heran und folgt der Maus kaum merklich. `right` =
    /// wie stark es ganz rechts abgedunkelt ist (für Schrift darauf; 1 = läuft auch dort ganz aus).
    /// Setzt auch die Farbstimmung.
    pub(super) fn splash(&mut self, ui: &Ui, rect: Rect, champ: i64, from: f32, right: f32) {
        if champ <= 0 {
            return;
        }
        self.mood.want = champ;
        let Some(tex) = self.splash_tex(champ, "splash") else { return };
        let area = Rect::from_min_max(pos2(rect.left() + from, rect.top()), rect.max);
        if area.width() < 150.0 {
            return;
        }
        let t = self.grow(ui, ("splash", champ, self.page as u8), 0.0, 0.8);
        let d = drift(ui);
        let img = tex.size_vec2();
        let zoom = 1.06 + (1.0 - t) * 0.14;
        let scale = (area.width() / img.x).max(area.height() / img.y) * zoom;
        let (uw, vh) = (area.width() / scale / img.x, area.height() / scale / img.y);
        // Gesichter sitzen meist im oberen Drittel
        let (u0, v0) = ((1.0 - uw) * (0.5 + d.x * 0.4), (1.0 - vh) * (0.24 + d.y * 0.03));
        let uv = Rect::from_min_size(pos2(u0.clamp(0.0, 1.0 - uw), v0.clamp(0.0, 1.0 - vh)), vec2(uw, vh));
        let round = if right >= 1.0 { 0 } else { R_CARD };
        let cr = CornerRadius { nw: 0, sw: 0, ne: round, se: round };
        let p = ui.painter();
        p.add(egui::epaint::RectShape::filled(area, cr, Color32::from_gray((235.0 * t) as u8)).with_texture(tex.id(), uv));
        if right >= 1.0 {
            p.add(shade(area, CARD, &[(0.0, 1.0), (0.12, 0.9), (0.32, 0.3), (0.5, 0.0), (0.68, 0.3), (0.88, 0.9), (1.0, 1.0)], false));
            self.drawn.splashes += 1;
            return;
        }
        p.add(shade(area.with_max_x(area.right() - R_CARD as f32), CARD, &[(0.0, 1.0), (0.14, 0.94), (0.34, 0.66), (0.58, 0.26), (0.8, right * 0.8), (1.0, right)], false));
        if right > 0.0 {
            p.rect_filled(area.with_min_x(area.right() - R_CARD as f32), cr, CARD.gamma_multiply(right));
        }
        self.drawn.splashes += 1;
    }

    /// Farbstimmung oben hinter der Seite: das stark weichgezeichnete Bild des Champions, um den
    /// es gerade geht. Wechselt er, blendet die alte Stimmung in die neue über.
    pub(super) fn backdrop(&mut self, ui: &Ui, rect: Rect, now: f64) {
        if !self.settings.mood {
            return;
        }
        let want = self.mood.want;
        if want > 0 && want != self.mood.now && self.splash_tex(want, "mood").is_some() {
            self.mood = Mood { want, now: want, old: self.mood.now, at: now };
        }
        let t = if reduced_motion() { 1.0 } else { ((now - self.mood.at) / MOOD_FADE).clamp(0.0, 1.0) as f32 };
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
        let d = drift(ui);
        let area = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height().min(760.0)));
        for (champ, a) in [(self.mood.old, 1.0 - t), (self.mood.now, t)] {
            let Some(tex) = (champ > 0 && a > 0.0).then(|| self.splash_tex(champ, "mood")).flatten() else { continue };
            let mut m = shade(area, Color32::from_gray(255), &[(0.0, 0.34 * a), (0.2, 0.28 * a), (0.45, 0.17 * a), (0.7, 0.07 * a), (1.0, 0.0)], true);
            m.texture_id = tex.id();
            for v in &mut m.vertices {
                v.uv = pos2(0.08 + 0.84 * (v.pos.x - area.left()) / area.width() + d.x * 0.05, 0.05 + 0.8 * (v.pos.y - area.top()) / area.height() + d.y * 0.04);
            }
            ui.painter().add(m);
            self.drawn.mood = true;
        }
    }
}

/// Fläche einer Kopfkarte mit Innenabstand `pad`, bevor ihr Inhalt gezeichnet ist: Höhe vom
/// letzten Bild (beim ersten Mal geschätzt), damit das Bild dahinter genau bis zum Rand reicht.
pub(super) fn header_rect(ui: &Ui, key: &str, pad: f32, guess: f32) -> Rect {
    let m = ui.max_rect();
    let h = ui.data(|d| d.get_temp::<f32>(egui::Id::new(("header_h", key)))).unwrap_or(guess + 2.0 * pad);
    Rect::from_min_size(m.min - vec2(pad, pad), vec2(m.width() + 2.0 * pad, h))
}

pub(super) fn header_done(ui: &Ui, key: &str, rect: Rect) {
    let id = egui::Id::new(("header_h", key));
    if ui.data(|d| d.get_temp::<f32>(id)) != Some(rect.height()) {
        ui.data_mut(|d| d.insert_temp(id, rect.height()));
        ui.ctx().request_repaint();
    }
}

/// Meistgespielter Champion der geladenen Spiele (bei Gleichstand der zuletzt gespielte).
pub(super) fn favourite(p: &PlayerStats) -> Option<i64> {
    let mut n: Vec<(i64, usize)> = Vec::new();
    for g in p.counted() {
        match n.iter_mut().find(|e| e.0 == g.champion) {
            Some(e) => e.1 += 1,
            None => n.push((g.champion, 1)),
        }
    }
    n.into_iter().rev().max_by_key(|e| e.1).map(|e| e.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Federn stehen beim ersten Bild, schwingen nur wenig über und kommen genau an.
    #[test]
    fn spring_settles() {
        let ctx = egui::Context::default();
        let mut seen = Vec::new();
        for i in 0..90 {
            let raw = egui::RawInput { time: Some(i as f64 / 60.0), ..Default::default() };
            let goal = if i == 0 { 0.0 } else { 100.0 };
            ctx.run_ui(raw, |ui| seen.push(spring(ui.ctx(), egui::Id::new("t"), goal, 420.0, 0.62))).textures_delta.clear();
        }
        assert_eq!(seen[0], 0.0);
        assert_eq!(*seen.last().unwrap(), 100.0);
        let top = seen.iter().cloned().fold(0.0, f32::max);
        assert!(top > 101.0 && top < 115.0, "{top}");
        assert!((ease_back(1.0) - 1.0).abs() < 1e-6 && ease_back(0.0).abs() < 1e-6 && ease_expo(1.0) == 1.0);
    }
}
