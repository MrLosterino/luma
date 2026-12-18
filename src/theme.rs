//! LUMAs Design-System: Farben, Schrift, Formen und Grundbausteine (siehe DESIGN.md).
//! Regeln: Nachtblau, eine einzige Signalfarbe (Blau), ruhige runde Flächen; Farbe im
//! Hintergrund kommt nur aus dem Bild des Champions, um den es gerade geht (siehe motion.rs).

use super::*;
use std::sync::OnceLock;

// ------------------------------------------------------------------ Farben ----

pub const BG: Color32 = Color32::from_rgb(0x0a, 0x0e, 0x17);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x07, 0x0a, 0x11);
pub const CARD: Color32 = Color32::from_rgb(0x12, 0x19, 0x26);
pub const CARD2: Color32 = Color32::from_rgb(0x1c, 0x26, 0x38);
pub const HOVER: Color32 = Color32::from_rgb(0x26, 0x33, 0x4b);
pub const BORDER: Color32 = Color32::from_rgb(0x34, 0x44, 0x5f);
/// Ränder von Karten und Kacheln.
pub const HAIRLINE: Color32 = Color32::from_rgb(0x20, 0x2b, 0x3f);
pub const TEXT: Color32 = Color32::from_rgb(0xee, 0xf4, 0xff);
pub const SUB: Color32 = Color32::from_rgb(0xba, 0xc7, 0xdc);
pub const MUTED: Color32 = Color32::from_rgb(0x83, 0x92, 0xad);
/// Die Signalfarbe: nur für die wichtigste Aktion, die aktive Seite und „Spiel gefunden“.
pub const ACCENT: Color32 = Color32::from_rgb(0x2b, 0x6b, 0xf3);
pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(0x7f, 0xab, 0xff);
/// Schrift auf der Signalfarbe.
pub const ON_ACCENT: Color32 = Color32::WHITE;
/// Schrift auf hellen Flächen.
pub const INK: Color32 = Color32::from_rgb(0x08, 0x0d, 0x18);
pub const TEAL: Color32 = Color32::from_rgb(0x6c, 0xc9, 0xc4);
pub const WIN: Color32 = Color32::from_rgb(0x5c, 0xc2, 0xff);
pub const LOSS: Color32 = Color32::from_rgb(0xf0, 0x62, 0x6b);
pub const GOOD: Color32 = Color32::from_rgb(0x62, 0xd0, 0x8d);
pub const GOLD: Color32 = Color32::from_rgb(0xec, 0xc2, 0x5e);

/// Radius von Karten und von kleinen Teilen (Knöpfe, Felder, Bilder).
pub const R_CARD: u8 = 14;
pub const R: u8 = 8;
/// Kartenfläche: lässt die Farbstimmung dahinter leicht durch, ohne sie wie `CARD`.
pub const SURFACE: Color32 = Color32::from_rgba_premultiplied(16, 22, 34, 206);

// ------------------------------------------------------------------ Schrift ----

/// Schrift um diesen Faktor größer als egui-Standard (Person: besser lesbar).
pub const FONT_SCALE: f32 = 1.14;

fn family(name: &'static str, cell: &'static OnceLock<Arc<str>>) -> egui::FontFamily {
    egui::FontFamily::Name(cell.get_or_init(|| name.into()).clone())
}

/// Halbfette Textschrift (Barlow SemiBold).
pub fn bold(size: f32) -> FontId {
    static C: OnceLock<Arc<str>> = OnceLock::new();
    FontId::new(size, family("bold", &C))
}

/// Schmale Überschrift- und Zahlenschrift (Barlow Condensed SemiBold).
pub fn head(size: f32) -> FontId {
    static C: OnceLock<Arc<str>> = OnceLock::new();
    FontId::new(size, family("head", &C))
}

/// `.bold()` und `.head()` für Texte (egui kennt von sich aus nur eine Strichstärke).
pub trait Weight {
    fn bold(self) -> Self;
    fn head(self) -> Self;
}

impl Weight for RichText {
    fn bold(self) -> Self {
        self.family(bold(1.0).family)
    }
    fn head(self) -> Self {
        self.family(head(1.0).family)
    }
}

pub fn fonts() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    let fallback = f.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    let scaled = |bytes: &'static [u8], scale: f32| {
        let mut d = egui::FontData::from_static(bytes);
        d.tweak.scale *= scale;
        Arc::new(d)
    };
    f.font_data.insert("barlow".into(), scaled(include_bytes!("../assets/fonts/Barlow-Regular.ttf"), FONT_SCALE));
    f.font_data.insert("barlow-bold".into(), scaled(include_bytes!("../assets/fonts/Barlow-SemiBold.ttf"), FONT_SCALE));
    f.font_data.insert("barlow-head".into(), scaled(include_bytes!("../assets/fonts/BarlowCondensed-SemiBold.ttf"), FONT_SCALE * 1.06));
    // Symbole: eigene Familien (Umriss, gefüllt) und als Ersatz mitten im Text
    f.font_data.insert("icons".into(), Arc::new(egui::FontData::from_static(egui_phosphor::Variant::Regular.font_bytes())));
    f.font_data.insert("icons-fill".into(), Arc::new(egui::FontData::from_static(egui_phosphor::Variant::Fill.font_bytes())));
    let mut inline = egui::FontData::from_static(egui_phosphor::Variant::Regular.font_bytes());
    inline.tweak.scale = FONT_SCALE;
    inline.tweak.y_offset_factor = 0.1;
    f.font_data.insert("icons-text".into(), Arc::new(inline));
    f.families.insert(egui::FontFamily::Name(glyphs::OUTLINE.into()), vec!["icons".into()]);
    f.families.insert(egui::FontFamily::Name(glyphs::FILLED.into()), vec!["icons-fill".into()]);
    for (fam, first) in [(egui::FontFamily::Proportional, "barlow"), (bold(1.0).family, "barlow-bold"), (head(1.0).family, "barlow-head")] {
        let mut list = vec![first.to_string(), "icons-text".to_string()];
        list.extend(fallback.iter().cloned());
        f.families.insert(fam, list);
    }
    f
}

// ----------------------------------------------------------------- Bewegung ----

/// „Animationseffekte“ in Windows ausgeschaltet? Dann steht auch LUMA still.
pub static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);

pub fn reduced_motion() -> bool {
    REDUCED_MOTION.load(Ordering::Relaxed)
}

/// Windows-Einstellung lesen (Bedienungshilfen → Visuelle Effekte → Animationseffekte).
pub fn read_motion_setting() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, out: *mut i32, flags: u32) -> i32;
        }
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut on: i32 = 1;
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on, 0) } != 0;
        REDUCED_MOTION.store(ok && on == 0, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------- Bausteine ----

pub fn setup_style(ctx: &egui::Context) {
    read_motion_setting();
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_fonts(fonts());
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_corner_radius = CornerRadius::same(R_CARD);
    v.menu_corner_radius = CornerRadius::same(R_CARD);
    v.extreme_bg_color = SIDEBAR;
    v.faint_bg_color = CARD;
    v.widgets.inactive.bg_fill = CARD2;
    v.widgets.inactive.weak_bg_fill = CARD2;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, HAIRLINE);
    v.widgets.hovered.bg_fill = HOVER;
    v.widgets.hovered.weak_bg_fill = HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, MUTED);
    v.widgets.active.bg_fill = ACCENT;
    v.widgets.active.weak_bg_fill = BORDER;
    v.selection.bg_fill = Color32::from_rgb(0x1d, 0x48, 0xa6);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.slider_trailing_fill = true;
    v.override_text_color = Some(SUB);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.animation_time = if reduced_motion() { 0.0 } else { 0.14 };
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active, &mut s.visuals.widgets.noninteractive, &mut s.visuals.widgets.open] {
            w.corner_radius = CornerRadius::same(R);
            w.expansion = 0.0;
        }
        s.visuals.popup_shadow = egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(120) };
    });
}

/// Karte: ruhige Fläche mit feiner Kante; taucht beim Wechsel der Ansicht auf.
pub(crate) fn card<R2>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R2) -> egui::InnerResponse<R2> {
    reveal(ui, |ui| Frame::NONE.fill(SURFACE).corner_radius(R_CARD).inner_margin(Margin::same(16)).stroke(Stroke::new(1.0, HAIRLINE)).show(ui, add))
}

/// Knopf: `primary` = Signalfarbe mit weißer Schrift (höchstens einer je Ansicht), sonst schlicht.
pub(crate) fn btn(ui: &mut Ui, text: RichText, primary: bool) -> egui::Response {
    let fg = if primary { ON_ACCENT } else { TEXT };
    let text = if primary { text.bold() } else { text };
    let galley = egui::WidgetText::from(text.color(fg)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button);
    let size = vec2(galley.size().x + 24.0, (galley.size().y + 12.0).max(30.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hv = ui.ctx().animate_bool_with_time(resp.id.with("btn_h"), resp.hovered() || resp.has_focus(), 0.1);
        let down = resp.is_pointer_button_down_on();
        let (fill, edge) = if primary { (lerp_color(ACCENT, ACCENT_LIGHT, hv * 0.35), lerp_color(ACCENT, ACCENT_LIGHT, 0.4)) } else { (lerp_color(CARD2, HOVER, hv), lerp_color(BORDER, MUTED, hv)) };
        let fill = if down { lerp_color(fill, INK, 0.2) } else { fill };
        // gibt beim Drücken nach und federt zurück
        let d = spring(ui.ctx(), resp.id.with("btn_d"), if down { 1.0 } else { 0.0 }, 900.0, 0.5);
        let rect = rect.expand2(vec2(1.5, 0.8) * (hv - d * 2.2));
        ui.painter().rect_filled(rect, CornerRadius::same(R), fill);
        ui.painter().rect_stroke(rect, CornerRadius::same(R), Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Auswahl-Reiter (Modus, Rolle, Sortierung): gewählt = Fläche in der Signalfarbe mit weißer Schrift.
pub(crate) fn tab(ui: &mut Ui, label: &str, sel: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), bold(13.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 22.0, 28.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("tab_h"), resp.hovered(), 0.1);
    let p = ui.painter();
    if sel {
        p.rect_filled(rect, CornerRadius::same(R), ACCENT);
    } else {
        p.rect_filled(rect, CornerRadius::same(R), lerp_color(CARD, HOVER, h));
        p.rect_stroke(rect, CornerRadius::same(R), Stroke::new(1.0, HAIRLINE), egui::StrokeKind::Inside);
    }
    p.galley(rect.center() - galley.size() / 2.0, galley, if sel { ON_ACCENT } else { lerp_color(SUB, TEXT, h) });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Reiter-Gruppe: die blaue Fläche federt zum gewählten Reiter.
/// Gibt den neu angeklickten Reiter zurück.
pub(crate) fn tabs(ui: &mut Ui, key: &str, labels: &[String], sel: usize) -> Option<usize> {
    let mut new = None;
    let id = ui.make_persistent_id(("tabs", key));
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true), |ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let origin = ui.max_rect().min.to_vec2();
        // Plätze für Flächen und wandernde Markierung, damit die Schrift immer oben liegt
        let slots: Vec<_> = labels.iter().map(|_| ui.painter().add(egui::Shape::Noop)).collect();
        let marker = ui.painter().add(egui::Shape::Noop);
        for (i, label) in labels.iter().enumerate() {
            let galley = ui.painter().layout_no_wrap(label.clone(), bold(13.0), Color32::PLACEHOLDER);
            let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 22.0, 28.0), Sense::click());
            let h = ui.ctx().animate_bool_with_time(resp.id.with("tab_h"), resp.hovered(), 0.1);
            let on = ui.ctx().animate_bool_with_time(resp.id.with("tab_on"), i == sel, if reduced_motion() { 0.0 } else { 0.16 });
            let p = ui.painter();
            p.set(slots[i], egui::Shape::Vec(vec![
                egui::Shape::rect_filled(rect, CornerRadius::same(R), lerp_color(CARD, HOVER, h)),
                egui::Shape::rect_stroke(rect, CornerRadius::same(R), Stroke::new(1.0, HAIRLINE), egui::StrokeKind::Inside),
            ]));
            p.galley(rect.center() - galley.size() / 2.0, galley, lerp_color(lerp_color(SUB, TEXT, h), ON_ACCENT, on));
            if i == sel {
                let (a, b) = elastic(ui.ctx(), id.with("x"), rect.left() - origin.x, rect.right() - origin.x);
                let y = spring(ui.ctx(), id.with("y"), rect.top() - origin.y, 500.0, 0.9);
                p.set(marker, egui::Shape::rect_filled(Rect::from_min_max(pos2(a, y) + origin, pos2(b, y + 28.0) + origin), CornerRadius::same(R), ACCENT));
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && i != sel {
                new = Some(i);
            }
        }
    });
    new
}

/// Inhalt weich auf- und zuklappen (egui_animation). Zu gezeichnet wird nichts.
pub(crate) fn fold(ui: &mut Ui, id: egui::Id, open: bool, add: impl FnOnce(&mut Ui)) {
    let time = if reduced_motion() { 0.0 } else { 0.2 };
    let k = ui.ctx().animate_bool_with_time(id.with("fold"), open, time);
    if open || k > 0.0 {
        egui_animation::Collapse::vertical(id.with("collapse"), open).with_animation_time(time).ui(ui, add);
    }
}

/// Text mit hervorgehobenen Treffern einer Suche.
pub(crate) fn marked(p: &egui::Painter, text: &str, at: &[usize], size: f32, col: Color32, strong: bool) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    for (i, c) in text.chars().enumerate() {
        let hit = at.contains(&i);
        let font = if hit || strong { bold(size) } else { FontId::proportional(size) };
        job.append(&c.to_string(), 0.0, egui::TextFormat { font_id: font, color: if hit { ACCENT_LIGHT } else { col }, ..Default::default() });
    }
    p.layout_job(job)
}

/// Eingabefeld-Hintergrund mit Lupe; `f` 0..1 = Eingabe aktiv (blaue Kante).
pub(crate) fn field(p: &egui::Painter, rect: Rect, f: f32) {
    p.rect_filled(rect, CornerRadius::same(R), SIDEBAR);
    p.rect_stroke(rect, CornerRadius::same(R), Stroke::new(1.0 + f * 0.5, lerp_color(BORDER, ACCENT, f)), egui::StrokeKind::Inside);
    glyphs::draw(p, pos2(rect.left() + 20.0, rect.center().y), 15.0, Icon::Search, lerp_color(MUTED, TEXT, f), 0.0);
}

/// Wie oft Zahlen als rollende Ziffern gezeichnet wurden (Selbsttest).
pub static ROLLED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Rollende Zahl: ändert sich der Wert, rollen nur die geänderten Ziffern weiter; beim ersten
/// Zeichnen steht sie sofort da. Alle Ziffern sind gleich breit, damit nichts wackelt.
pub(crate) fn roll(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug, text: &str, font: FontId, col: Color32) -> egui::Response {
    ROLLED.fetch_add(1, Ordering::Relaxed);
    digits(ui, key, text, font, col, if reduced_motion() { 0.0 } else { 0.35 })
}

/// Zeile mit fester Höhe, in der alles mittig sitzt (egui richtet sonst an der wachsenden
/// Zeile aus und spätere Teile rutschen tiefer als die ersten).
pub(crate) fn row<R2>(ui: &mut Ui, h: f32, add: impl FnOnce(&mut Ui) -> R2) -> R2 {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(h);
        add(ui)
    })
    .inner
}

/// Schieberegler mit Zahlenfeld daneben, beide auf einer Höhe.
pub(crate) fn slider<N: egui::emath::Numeric>(ui: &mut Ui, value: &mut N, range: std::ops::RangeInclusive<N>, step: f64, suffix: &str) -> bool {
    let a = ui.add(egui::Slider::new(value, range.clone()).step_by(step).show_value(false)).changed();
    let b = ui.add(egui::DragValue::new(value).range(range).speed(step * 0.2).suffix(suffix)).changed();
    a || b
}

/// Zahl mit gleich breiten Ziffern; `time` = Dauer des Weiterrollens (0 = springt sofort).
pub(crate) fn digits(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug, text: &str, font: FontId, col: Color32, time: f32) -> egui::Response {
    let id = egui::Id::new(("roll", key));
    let p = ui.painter().clone();
    let cell = |c: char| p.layout_no_wrap(c.to_string(), font.clone(), col);
    let dw = ('0'..='9').map(|c| cell(c).size().x).fold(0.0, f32::max);
    let h = cell('0').size().y;
    let n = text.chars().count();
    let glyphs: Vec<(char, f32)> = text.chars().map(|c| (c, if c.is_ascii_digit() { dw } else { cell(c).size().x })).collect();
    let (rect, resp) = ui.allocate_exact_size(vec2(glyphs.iter().map(|g| g.1).sum(), h), Sense::hover());
    let mut x = rect.left();
    for (i, (c, w)) in glyphs.into_iter().enumerate() {
        match c.to_digit(10) {
            Some(d) => {
                // Stelle von rechts gezählt: aus 99 wird 100, ohne dass alles springt. Gerollt wird
                // auf dem kürzesten Weg (9 → 0 geht eins weiter, nicht neun zurück).
                let key = id.with(n - i);
                let was = ui.data(|m| m.get_temp::<f32>(key)).unwrap_or(d as f32);
                let goal = was + (d as f32 - was + 5.0).rem_euclid(10.0) - 5.0;
                ui.data_mut(|m| m.insert_temp(key, goal));
                let v = ui.ctx().animate_value_with_time(key.with("v"), goal, time);
                let (a, f) = (v.floor(), v - v.floor());
                let clip = p.with_clip_rect(Rect::from_min_size(pos2(x, rect.top()), vec2(w, h)).intersect(p.clip_rect()));
                for (digit, dy) in [(a, -f * h), (a + 1.0, (1.0 - f) * h)] {
                    if dy < h - 0.5 {
                        let g = cell(char::from_digit(digit.rem_euclid(10.0) as u32, 10).unwrap_or('0'));
                        clip.galley(pos2(x + (w - g.size().x) / 2.0, rect.top() + dy), g, col);
                    }
                }
            }
            None => p.galley(pos2(x, rect.top()), cell(c), col),
        }
        x += w;
    }
    resp
}
