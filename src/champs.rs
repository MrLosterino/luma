//! Champion-Builds (ersetzt „Runen & Items“, das im Spiel dasselbe zeigte wie „Live“):
//! einen Champion suchen und seinen besten Build sehen – mit Statistik je Modus
//! (Stufe, Siegquote, Pickrate, Spiele), dem Meta-Build (häufigster Stil) und den
//! Off-Meta-Builds (andere Stile mit genug Spielen). Aufbau nach dem Vorbild der
//! Build-Seiten von metasrc (Statistikstreifen, Modus-Reiter, Start-Items, Kern,
//! Stiefel, kompletter Build, situative Items) – nur Funktionen, nicht Aussehen.
//! Alle Zahlen kommen aus LUMAs eigenen Spieldaten.

use super::*;
use crate::builds::{BuildStyle, ItemPlan};
use crate::meta;
use std::rc::Rc;

/// Kurze Namen der Modi (Reihenfolge wie `meta::MODES`).
const MODE_SHORT: [&str; 4] = ["Kluft", "ARAM", "ARAM: Mayhem", "Arena"];

/// Spiele/Siege und Stufe je Champion und Modus, dazu die Spieler-Spiele je Modus.
#[derive(Default)]
pub struct ChampCounts {
    pub counts: [HashMap<i64, (u32, u32)>; 4],
    pub tiers: [HashMap<i64, usize>; 4],
    pub samples: [u32; 4],
}

fn db_key(db: &crate::builds::ItemDb) -> (usize, usize) {
    (db.samples.len(), db.community.len() + db.luma_augments.len())
}

impl App {
    fn champ_counts(&mut self, s: &Shared) -> Rc<ChampCounts> {
        let db = s.db.lock().unwrap();
        let key = db_key(&db);
        if let Some((k, v)) = &self.meta.champ_counts {
            if *k == key {
                return v.clone();
            }
        }
        let mut d = ChampCounts::default();
        for (i, (g, _)) in meta::MODES.iter().enumerate() {
            let (counts, _) = meta::champion_counts(&db, g, None);
            d.samples[i] = counts.values().map(|v| v.0).sum();
            d.counts[i] = counts;
            d.tiers[i] = meta::tier_list(&db, g, None).rows.into_iter().map(|r| (r.champion, r.tier)).collect();
        }
        let d = Rc::new(d);
        self.meta.champ_counts = Some((key, d.clone()));
        d
    }

    /// Meta-Build (Standard-Stil) und die Off-Meta-Builds (andere Stile) für Champion und Modus.
    fn champ_plans(&mut self, s: &Shared, champ: i64, mode: usize) -> Rc<Vec<ItemPlan>> {
        let db = s.db.lock().unwrap();
        let (a, b) = db_key(&db);
        let key = (champ, mode, a, b);
        if let Some((k, v)) = &self.meta.champ_plans {
            if *k == key {
                return v.clone();
            }
        }
        let group = meta::MODES[mode].0;
        let first = db.recommend_style(champ, group, None);
        let mut plans = Vec::new();
        let others: Vec<BuildStyle> = first.styles.iter().map(|o| o.style).filter(|st| Some(*st) != first.standard).collect();
        if !first.is_empty() {
            plans.push(first);
        }
        for st in others {
            let p = db.recommend_style(champ, group, Some(st));
            if p.style == Some(st) && !p.is_empty() {
                plans.push(p);
            }
        }
        let v = Rc::new(plans);
        self.meta.champ_plans = Some((key, v.clone()));
        v
    }

    pub(super) fn page_champs(&mut self, ui: &mut Ui, s: &Shared) {
        self.drawn.champ_page = true;
        let data = self.champ_counts(s);
        match self.meta.champ_sel {
            Some(c) => self.champ_detail(ui, s, c, &data),
            None => self.champ_home(ui, s, &data),
        }
    }

    /// Startansicht: Suchfeld in der Mitte, darunter alle Champions (meistgespielte zuerst).
    fn champ_home(&mut self, ui: &mut Ui, s: &Shared, data: &ChampCounts) {
        let avail = ui.available_width();
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            ui.label(rt("Champion-Builds").size(28.0).strong().color(TEXT));
            ui.add_space(2.0);
            ui.label(rt("Champion suchen – bester Build je Modus, Meta und Off-Meta, aus allen Spielen, die LUMA gesehen hat.").size(13.5).color(MUTED));
        });
        ui.add_space(14.0);
        // Suchfeld aus Glas
        let w = (avail - 40.0).clamp(260.0, 560.0);
        let h = 46.0;
        let mut enter = false;
        ui.horizontal(|ui| {
            ui.add_space(((avail - w) / 2.0).max(0.0));
            let (row, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let focused = ui.memory(|m| m.focused()) == Some(egui::Id::new("luma_champ_search"));
            let f = ui.ctx().animate_bool_with_time(egui::Id::new("luma_champ_focus"), focused, 0.15);
            liquid_glass(ui.painter(), row, h / 2.0, lerp_color(alpha(CARD2, 150), alpha(ACCENT, 70), f * 0.5), f, 0.0);
            if f > 0.0 {
                ui.painter().rect_stroke(row.expand(2.0), CornerRadius::same((h / 2.0 + 2.0) as u8), Stroke::new(1.5, alpha(ACCENT_LIGHT, (f * 120.0) as u8)), egui::StrokeKind::Outside);
            }
            glyphs::draw(ui.painter(), pos2(row.left() + h * 0.5 + 2.0, row.center().y), h * 0.4, Icon::Search, lerp_color(MUTED, ACCENT_LIGHT, f), 0.0);
            let inner = Rect::from_min_max(pos2(row.left() + h + 2.0, row.top()), pos2(row.right() - 14.0, row.bottom()));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
            let r = c.add(
                egui::TextEdit::singleline(&mut self.meta.champ_search)
                    .id(egui::Id::new("luma_champ_search"))
                    .hint_text(tr("Champion suchen … (z. B. Brand)"))
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(16.0))
                    .text_color(TEXT)
                    .desired_width(inner.width()),
            );
            enter = r.lost_focus() && c.input(|i| i.key_pressed(egui::Key::Enter));
        });
        // Modus-Filter: alle Modi oder einer (dann mit Stufe je Champion)
        ui.add_space(12.0);
        let lm = self.meta.champ_list_mode.min(4);
        let labels: Vec<String> = std::iter::once(tr("Alle Modi")).chain(MODE_SHORT.iter().map(|m| tr(*m))).collect();
        let widths: Vec<f32> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.clone(), FontId::proportional(12.5), TEXT).size().x + 28.0).collect();
        let total = widths.iter().sum::<f32>() + 8.0 * (widths.len() - 1) as f32;
        let mut new_lm = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(((avail - total) / 2.0).max(0.0));
            for (i, l) in labels.iter().enumerate() {
                if self.mode_pill(ui, l, widths[i], i == lm, i) {
                    new_lm = Some(i);
                }
            }
        });
        if let Some(m) = new_lm {
            self.meta.champ_list_mode = m;
        }
        // Champions: gefiltert, meistgespielte (im gewählten Modus, sonst in allen) zuerst
        let q = ddragon::normalize(&self.meta.champ_search);
        let mut champs: Vec<(i64, String, u32, u32, Option<usize>)> = ddragon::with(|d| d.champions.values().map(|c| (c.key, c.name.clone())).collect::<Vec<_>>())
            .into_iter()
            .filter(|(_, n)| q.is_empty() || ddragon::normalize(n).contains(&q))
            .map(|(k, n)| {
                if lm == 0 {
                    let (g, w) = data.counts.iter().filter_map(|m| m.get(&k)).fold((0, 0), |a, v| (a.0 + v.0, a.1 + v.1));
                    (k, n, g, w, None)
                } else {
                    let (g, w) = data.counts[lm - 1].get(&k).copied().unwrap_or((0, 0));
                    (k, n, g, w, data.tiers[lm - 1].get(&k).copied())
                }
            })
            .collect();
        // im Modus: beste Stufe zuerst, dann meiste Spiele; sonst meiste Spiele
        champs.sort_by(|a, b| a.4.unwrap_or(9).cmp(&b.4.unwrap_or(9)).then(b.2.cmp(&a.2)).then(a.1.cmp(&b.1)));
        if enter {
            if let Some(c) = champs.first() {
                self.open_champ(c.0);
                return;
            }
        }
        // Dein Champion im laufenden Spiel
        if let Some(me) = s.team.iter().find(|t| t.is_me && t.champion > 0).map(|t| t.champion) {
            ui.add_space(10.0);
            let label = format!("{} {} ›", tr("Dein Champion:"), ddragon::champion_name(me));
            let tw = ui.painter().layout_no_wrap(label.clone(), FontId::proportional(12.5), TEXT).size().x + 28.0;
            ui.horizontal(|ui| {
                ui.add_space(((avail - tw) / 2.0).max(0.0));
                if glass_button(ui, RichText::new(label).size(12.5).color(TEXT), ACCENT).clicked() {
                    self.open_champ(me);
                }
            });
        }
        let mut open = None;
        // Zuletzt angesehen (nur ohne Suchtext)
        let recent: Vec<i64> = self.meta.champ_recent.clone();
        if q.is_empty() && !recent.is_empty() {
            ui.add_space(14.0);
            ui.label(rt("ZULETZT ANGESEHEN").size(11.0).strong().color(MUTED));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for (i, c) in recent.iter().enumerate() {
                    if self.recent_chip(ui, *c, i) {
                        open = Some(*c);
                    }
                }
            });
        }
        ui.add_space(16.0);
        ui.allocate_ui_with_layout(vec2(avail, 0.0), Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
            ui.set_width(avail);
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (i, (k, n, g, w, tier)) in champs.iter().enumerate() {
                if self.champ_tile(ui, *k, n, *g, *w, *tier, i) {
                    open = Some(*k);
                }
            }
        });
        if champs.is_empty() {
            ui.vertical_centered(|ui| ui.label(rt("Kein Champion gefunden.").color(MUTED)));
        }
        if let Some(c) = open {
            self.open_champ(c);
        }
        // Woher die Zahlen kommen (Bento-Raster)
        ui.add_space(18.0);
        section_title(ui, "So entsteht dein Build");
        self.bento(ui, s);
        ui.add_space(8.0);
        if !self.settings.community_url.is_empty() {
            ui.label(rt("• ARAM: Mayhem: zusätzlich die Statistik deines Community-Servers (nur lesen).").size(12.5).color(SUB));
        }
        if let Some(d) = &s.league_dir {
            ui.label(rt(format!("League-Ordner: {d}")).size(11.5).color(MUTED));
        }
    }

    /// Öffnet einen Champion; ist die Liste auf einen Modus gefiltert, startet er in diesem Modus.
    pub fn open_champ(&mut self, champ: i64) {
        self.meta.champ_sel = Some(champ);
        let lm = self.meta.champ_list_mode.min(4);
        self.meta.champ_mode = if lm > 0 { Some(lm - 1) } else { None };
        self.meta.champ_recent.retain(|c| *c != champ);
        self.meta.champ_recent.insert(0, champ);
        self.meta.champ_recent.truncate(8);
    }

    /// Ein Knopf des Modus-Filters (Glas, gewählter leuchtet in der Akzentfarbe).
    fn mode_pill(&mut self, ui: &mut Ui, label: &str, w: f32, sel: bool, i: usize) -> bool {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
        let s = ui.ctx().animate_bool_with_time(egui::Id::new(("champpill", i)), sel, 0.18);
        let p = ui.painter();
        liquid_glass(p, rect, 15.0, lerp_color(alpha(CARD2, (90.0 + hv * 60.0) as u8), alpha(ACCENT, 110), s), hv.max(s * 0.5), 0.0);
        if s > 0.01 {
            p.rect_stroke(rect, CornerRadius::same(15), Stroke::new(1.2, alpha(ACCENT_LIGHT, (s * 170.0) as u8)), egui::StrokeKind::Inside);
        }
        p.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.5), lerp_color(SUB, TEXT, s.max(hv)));
        self.drawn.champ_pills += 1;
        resp.clicked() && !sel
    }

    /// Kleiner Glas-Chip eines zuletzt angesehenen Champions.
    fn recent_chip(&mut self, ui: &mut Ui, champ: i64, idx: usize) -> bool {
        let name = ddragon::champion_name(champ);
        let tw = ui.painter().layout_no_wrap(name.clone(), FontId::proportional(12.5), TEXT).size().x;
        let (rect, resp) = ui.allocate_exact_size(vec2(tw + 48.0, 34.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let t = self.appear(ui, ("champrecent", champ), idx as f64 * 0.03, 0.25);
        let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
        let r = rect.translate(vec2(0.0, -hv * 1.5));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(4.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
        c.multiply_opacity(t);
        liquid_glass(c.painter(), r, 17.0, alpha(CARD2, (100.0 + hv * 70.0) as u8), hv, 0.0);
        c.spacing_mut().item_spacing.x = 7.0;
        self.champ_icon(&mut c, champ, 26.0);
        c.label(RichText::new(name).size(12.5).color(TEXT));
        self.drawn.champ_recent += 1;
        resp.clicked()
    }

    #[allow(clippy::too_many_arguments)]
    fn champ_tile(&mut self, ui: &mut Ui, champ: i64, name: &str, games: u32, wins: u32, tier: Option<usize>, idx: usize) -> bool {
        let t = self.appear(ui, ("champtile", champ), idx.min(30) as f64 * 0.012, 0.3);
        let (rect, resp) = ui.allocate_exact_size(vec2(164.0, 52.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
        let r = rect.translate(vec2(0.0, (1.0 - t) * 8.0 - h * 1.5));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
        c.multiply_opacity(if games == 0 { t * 0.55 } else { t });
        liquid_glass(c.painter(), r, 12.0, alpha(CARD2, (90.0 + h * 70.0) as u8), h, 0.0);
        c.spacing_mut().item_spacing.x = 6.0;
        self.champ_icon(&mut c, champ, 40.0);
        c.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(name).size(13.0).strong().color(TEXT)).truncate());
            if games > 0 {
                let wr = wins as f32 * 100.0 / games as f32;
                ui.label(rt(format!("{:.0} % · {} Sp.", wr, games)).size(11.0).color(wr_color(wr)));
            } else {
                ui.label(rt("noch keine Spiele").size(11.0).color(MUTED));
            }
        });
        if let Some(ti) = tier {
            tier_badge_at(c.painter(),Rect::from_min_size(pos2(r.right() - 22.0, r.top() + 5.0), vec2(17.0, 17.0)), ti);
            self.drawn.champ_tier_tags += 1;
        }
        self.drawn.champ_tiles += 1;
        resp.clicked()
    }

    /// Ein Champion: Kopf mit Statistik je Modus, darunter Meta- und Off-Meta-Builds.
    fn champ_detail(&mut self, ui: &mut Ui, s: &Shared, champ: i64, data: &ChampCounts) {
        let info = ddragon::champion(champ);
        // gewählter Modus, sonst der mit den meisten Spielen (bei Gleichstand der laufende)
        let mode = self.meta.champ_mode.unwrap_or_else(|| {
            let cur = meta::MODES.iter().position(|m| crate::builds::mode_group(s.queue_id, &s.game_mode) == m.0).unwrap_or(2);
            (0..4).max_by_key(|&i| (data.counts[i].get(&champ).map_or(0, |v| v.0), (i == cur) as u8)).unwrap_or(cur)
        });
        let mut back = false;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if glass_button(ui, rt("‹ Alle Champions").size(12.5).color(SUB), MUTED).on_hover_text(tr("Zurück (Esc)")).clicked() {
                back = true;
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && ui.memory(|m| m.focused().is_none()) {
            back = true;
        }
        ui.add_space(10.0);
        // Kopf: Bild, Name, Klassen und Statistikstreifen des gewählten Modus
        let (g, w) = data.counts[mode].get(&champ).copied().unwrap_or((0, 0));
        let tier = data.tiers[mode].get(&champ).copied();
        let t = self.appear(ui, ("champhead", champ), 0.0, 0.3);
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let ir = self.champ_icon(ui, champ, 76.0);
                    if let Some(tr_) = tier {
                        tier_badge_at(ui.painter(), Rect::from_center_size(ir.rect.right_bottom() - vec2(4.0, 4.0), vec2(26.0, 26.0)), tr_);
                    }
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(rt(ddragon::champion_name(champ)).size(26.0).strong().color(TEXT));
                        if let Some(c) = &info {
                            let tags: Vec<String> = c.tags.iter().map(|x| tr(class_de(x))).collect();
                            ui.label(RichText::new(tags.join(" · ")).size(12.5).color(MUTED));
                        }
                        ui.label(rt(format!("Build für {}", tr(MODE_SHORT[mode]))).size(12.5).color(SUB));
                    });
                    // Statistikstreifen wie bei metasrc: Stufe, Siegquote, Pickrate, Spiele
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let pick = if data.samples[mode] > 0 { g as f32 * 1000.0 / data.samples[mode] as f32 } else { 0.0 };
                        let wr = if g > 0 { w as f32 * 100.0 / g as f32 } else { 0.0 };
                        let stats: [(&str, String, Color32); 4] = [
                            ("Spiele", g.to_string(), TEXT),
                            ("Pickrate", if g > 0 { format!("{pick:.1} %") } else { "–".into() }, TEXT),
                            ("Siegquote", if g > 0 { format!("{wr:.1} %") } else { "–".into() }, if g > 0 { wr_color(wr) } else { MUTED }),
                            ("Stufe", tier.map_or("–".to_string(), |x| meta::TIERS[x].to_string()), tier.map_or(MUTED, |x| super::pages::TIER_COLORS[x])),
                        ];
                        for (label, val, col) in stats {
                            let (rect, _) = ui.allocate_exact_size(vec2(92.0, 58.0), Sense::hover());
                            liquid_glass(ui.painter(), rect, 12.0, alpha(CARD2, 110), 0.0, 0.0);
                            ui.painter().text(pos2(rect.center().x, rect.top() + 9.0), Align2::CENTER_TOP, &val, FontId::proportional(20.0), col);
                            ui.painter().text(pos2(rect.center().x, rect.bottom() - 8.0), Align2::CENTER_BOTTOM, tr(label), FontId::proportional(11.0), MUTED);
                        }
                    });
                });
            });
        });
        ui.add_space(10.0);
        // Modus-Reiter mit eigener Statistik
        let mut new_mode = None;
        let wfull = ui.available_width();
        let gap = 10.0;
        let tw = (wfull - gap * 3.0) / 4.0;
        let (row, _) = ui.allocate_exact_size(vec2(wfull, 84.0), Sense::hover());
        for i in 0..4 {
            let rect = Rect::from_min_size(pos2(row.left() + i as f32 * (tw + gap), row.top()), vec2(tw, 84.0));
            let resp = ui.interact(rect, egui::Id::new(("champmode", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
            let sel = ui.ctx().animate_bool_with_time(resp.id.with("s"), i == mode, 0.18);
            let p = ui.painter();
            liquid_glass(p, rect, 14.0, lerp_color(alpha(CARD2, (100.0 + hv * 50.0) as u8), alpha(ACCENT, 80), sel), hv.max(sel * 0.6), 0.0);
            if sel > 0.01 {
                p.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.5, alpha(ACCENT_LIGHT, (sel * 170.0) as u8)), egui::StrokeKind::Inside);
            }
            let (mg, mw) = data.counts[i].get(&champ).copied().unwrap_or((0, 0));
            p.text(pos2(rect.left() + 14.0, rect.top() + 11.0), Align2::LEFT_TOP, tr(MODE_SHORT[i]), FontId::proportional(12.5), lerp_color(SUB, TEXT, sel));
            if mg > 0 {
                let wr = mw as f32 * 100.0 / mg as f32;
                p.text(pos2(rect.left() + 14.0, rect.top() + 30.0), Align2::LEFT_TOP, format!("{wr:.1} %"), FontId::proportional(22.0), wr_color(wr));
                p.text(pos2(rect.left() + 14.0, rect.bottom() - 10.0), Align2::LEFT_BOTTOM, tr(format!("{mg} Spiele")), FontId::proportional(11.5), MUTED);
            } else {
                p.text(pos2(rect.left() + 14.0, rect.top() + 30.0), Align2::LEFT_TOP, "–", FontId::proportional(22.0), MUTED);
                p.text(pos2(rect.left() + 14.0, rect.bottom() - 10.0), Align2::LEFT_BOTTOM, tr("keine Spiele"), FontId::proportional(11.5), MUTED);
            }
            if let Some(ti) = data.tiers[i].get(&champ) {
                tier_badge_at(p, Rect::from_min_size(pos2(rect.right() - 36.0, rect.top() + 10.0), vec2(24.0, 24.0)), *ti);
            }
            self.drawn.champ_modes += 1;
            if resp.clicked() && i != mode {
                new_mode = Some(i);
            }
        }
        ui.add_space(14.0);
        // Builds
        let plans = self.champ_plans(s, champ, mode);
        if plans.is_empty() {
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(rt(format!("Noch keine Spiele mit {} in diesem Modus.", ddragon::champion_name(champ))).size(15.0).color(TEXT));
                ui.label(rt("Die Builds füllen sich mit jedem Spiel – auch mit den Spielen deiner Mitspieler und gesuchter Spieler.").size(12.5).color(MUTED));
            });
        } else {
            let total: f64 = plans[0].styles.iter().map(|o| o.games).sum();
            section_title(ui, "Meta-Build");
            self.build_card(ui, champ, &plans[0], true, None, 0);
            ui.add_space(14.0);
            section_title(ui, "Off-Meta-Builds");
            if plans.len() == 1 {
                ui.label(rt("Keine Off-Meta-Builds mit genug Spielen in diesem Modus (mind. 3 Spiele und 8 % der Builds).").size(12.5).color(MUTED));
            }
            for (k, p) in plans.iter().enumerate().skip(1) {
                let share = p.styles.iter().find(|o| Some(o.style) == p.style).map(|o| if total > 0.0 { o.games * 100.0 / total } else { 0.0 });
                self.build_card(ui, champ, p, false, share, k);
                ui.add_space(10.0);
            }
        }
        // ARAM: Mayhem: die besten Augmente
        if meta::MODES[mode].0 == "KIWI" {
            let augs = self.aug_data(&s.db, champ);
            if !augs.0.is_empty() {
                ui.add_space(12.0);
                section_title(ui, "Beste Augmente");
                let mut to_aug = false;
                glass_card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // feste Reihen (die Chips haben feste Breite und brechen sonst nicht um)
                    let per_row = (((ui.available_width() + 8.0) / 184.0).floor() as usize).max(1);
                    for row in augs.0.iter().take(8).collect::<Vec<_>>().chunks(per_row) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for p in row {
                                self.augment_chip(ui, p);
                            }
                        });
                    }
                    ui.add_space(6.0);
                    to_aug = glass_button(ui, rt("Alle Augmente ›").size(12.5).color(ACCENT_LIGHT), MUTED).clicked();
                });
                if to_aug {
                    self.meta.aug_champ = Some(champ);
                    self.page = Page::Augments;
                }
            }
        }
        ui.add_space(10.0);
        ui.label(rt("Runen & Zauber setzt LUMA im Spiel nach Riots eigener Empfehlung für Champion, Rolle und Karte. Mit „Im Spiel nutzen“ gilt der gewählte Build-Stil auch dort.").size(12.0).color(MUTED));
        if let Some(m) = new_mode {
            self.meta.champ_mode = Some(m);
        }
        if back {
            self.meta.champ_sel = None;
            self.meta.champ_search.clear();
        }
    }

    /// Eine Build-Karte: Marke (Meta/Off-Meta), Stil, Siegquote, Spiele und Anteil, dann wie bei
    /// metasrc Start-Items, Kern in Kaufreihenfolge, Stiefel, kompletter Build und situative Items.
    fn build_card(&mut self, ui: &mut Ui, champ: i64, plan: &ItemPlan, meta_build: bool, share: Option<f64>, idx: usize) {
        let st = plan.style;
        let opt = plan.styles.iter().find(|o| Some(o.style) == st).cloned();
        let current = self.settings.build_styles.get(&champ.to_string()).and_then(|k| BuildStyle::from_key(k));
        let in_use = if meta_build { current.is_none() || current == plan.standard } else { current.is_some() && current == st };
        let t = self.appear(ui, ("champbuild", champ, idx), idx as f64 * 0.05, 0.3);
        let mut use_it = false;
        if meta_build {
            self.drawn.champ_meta = true;
        } else {
            self.drawn.champ_offmeta += 1;
        }
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            glass_card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (tag, col) = if meta_build { ("META", GOLD) } else { ("OFF-META", TEAL) };
                    Frame::NONE.fill(alpha(col, 36)).stroke(Stroke::new(1.0, alpha(col, 160))).corner_radius(10).inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
                        ui.label(rt(tag).size(11.0).strong().color(col));
                    });
                    ui.label(rt(st.map_or("Build", |s| s.label())).size(18.0).strong().color(TEXT));
                    if let Some(s) = st {
                        ui.label(rt(s.hint()).size(12.0).color(MUTED));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if in_use {
                            ui.label(rt("✓ im Spiel genutzt").size(12.0).color(GOOD));
                        } else if glass_button(ui, rt("Im Spiel nutzen").size(12.0).color(TEXT), if meta_build { ACCENT } else { TEAL }).clicked() {
                            use_it = true;
                        }
                    });
                });
                let games = opt.as_ref().map_or(plan.games as f64, |o| o.games);
                let wr = opt.as_ref().map(|o| o.winrate() as f32);
                let mut line = String::new();
                if let Some(w) = wr {
                    line += &format!("{w:.1} % {} · ", tr("Siegquote"));
                }
                line += &tr(format!("≈ {:.0} Spiele", games));
                if let Some(sh) = share {
                    line += &format!(" · {sh:.0} % {}", tr("der Builds"));
                }
                ui.label(RichText::new(line).size(12.5).color(wr.map_or(SUB, wr_color)));
                ui.label(rt(format!("Items: {}", plan.source)).size(11.0).color(MUTED));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(18.0, 10.0);
                    // Start-Items
                    let starters = plan.starters();
                    if !starters.is_empty() {
                        item_group(ui, "Start", |ui| {
                            for id in &starters {
                                self.item_icon(ui, *id, 34.0);
                            }
                        });
                    }
                    // Kern in Kaufreihenfolge mit Siegquote je Item
                    item_group(ui, "Kern-Build", |ui| {
                        for (i, p) in plan.core.iter().enumerate() {
                            if i > 0 {
                                ui.label(rt("›").size(16.0).color(MUTED));
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let r = self.stat_item(ui, p.id, 42.0, p.games, p.winrate());
                                let c = r.rect.left_top() + vec2(3.0, 3.0);
                                ui.painter().circle_filled(c, 8.0, ACCENT);
                                ui.painter().text(c, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(10.5), Color32::WHITE);
                                ui.label(rt(format!("{:.0} %", p.winrate())).size(11.0).color(wr_color(p.winrate() as f32)));
                            });
                        }
                    });
                    if let Some(b) = &plan.boots {
                        item_group(ui, "Stiefel", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                self.stat_item(ui, b.id, 42.0, b.games, b.winrate());
                                ui.label(rt(format!("{:.0} %", b.winrate())).size(11.0).color(wr_color(b.winrate() as f32)));
                            });
                        });
                    }
                    if !plan.situational.is_empty() {
                        item_group(ui, "Situativ", |ui| {
                            for p in &plan.situational {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    self.stat_item(ui, p.id, 34.0, p.games, p.winrate());
                                    ui.label(rt(format!("{:.0} %", p.winrate())).size(10.5).color(wr_color(p.winrate() as f32)));
                                });
                            }
                        });
                    }
                });
                // kompletter Build: Kern, Stiefel und die besten situativen Items bis 6
                let mut full: Vec<i64> = plan.core.iter().map(|p| p.id).collect();
                if let Some(b) = &plan.boots {
                    full.push(b.id);
                }
                for p in &plan.situational {
                    if full.len() >= 6 {
                        break;
                    }
                    full.push(p.id);
                }
                if full.len() >= 4 {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(rt("Kompletter Build").size(11.5).color(MUTED));
                        ui.add_space(6.0);
                        for id in &full {
                            self.item_icon(ui, *id, 28.0);
                        }
                    });
                }
            });
        });
        if use_it {
            let key = if meta_build { None } else { st.map(|s| s.key().to_string()) };
            self.choose_style(champ, key);
        }
    }

    /// Item-Bild mit Name, Siegquote und Spielen beim Überfahren.
    fn stat_item(&mut self, ui: &mut Ui, id: i64, size: f32, games: f64, wr: f64) -> egui::Response {
        let r = self.icon(ui, &format!("item_{id}"), Some(ddragon::item_icon_url(id)), size, "");
        r.on_hover_text(format!("{}\n{wr:.0} % {} · {}", ddragon::item_name(id), tr("Siegquote"), tr(format!("≈ {:.0} Spiele", games))))
    }
}

/// Beschriftete Item-Gruppe (Start, Kern-Build, Stiefel, Situativ).
fn item_group(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(rt(label).size(11.0).strong().color(MUTED));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            add(ui);
        });
    });
}

/// Stufen-Plakette (S, A, …) in der Stufenfarbe.
fn tier_badge_at(p: &egui::Painter, rect: Rect, tier: usize) {
    let col = super::pages::TIER_COLORS[tier.min(4)];
    p.rect_filled(rect, CornerRadius::same((rect.height() * 0.3) as u8), col);
    p.text(rect.center(), Align2::CENTER_CENTER, meta::TIERS[tier.min(4)], FontId::proportional(rect.height() * 0.62), BG);
}

/// Klassen aus Data Dragon auf Deutsch.
fn class_de(tag: &str) -> &str {
    match tag {
        "Mage" => "Magier",
        "Fighter" => "Kämpfer",
        "Tank" => "Tank",
        "Assassin" => "Assassine",
        "Marksman" => "Schütze",
        "Support" => "Unterstützer",
        other => other,
    }
}
