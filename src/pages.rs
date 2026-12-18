//! Meta-Seiten: Tier-Liste, Augmente (ARAM: Mayhem), TFT-Items, News
//! (Patchnotizen) und Pick & Ban.

use super::*;
use crate::champselect::ROLES;
use crate::gamedata::{self, LoadState, TftKind};
use crate::builds;
use crate::meta;
use crate::news::{self, Article, Block, NewsItem};
use std::rc::Rc;

/// Farben der Stufen S+, S, A, B, C, D.
pub const TIER_COLORS: [Color32; 6] = [
    Color32::from_rgb(0xf0, 0x79, 0x7a),
    Color32::from_rgb(0xec, 0xc2, 0x5e),
    Color32::from_rgb(0x62, 0xd0, 0x8d),
    Color32::from_rgb(0x5c, 0xc2, 0xff),
    Color32::from_rgb(0x93, 0xa0, 0xb8),
    Color32::from_rgb(0x66, 0x75, 0x8f),
];
const RARITY: [(&str, Color32); 3] = [
    ("Prismatisch", Color32::from_rgb(0xd6, 0xa0, 0xe6)),
    ("Gold", Color32::from_rgb(0xec, 0xc2, 0x5e)),
    ("Silber", Color32::from_rgb(0xb9, 0xc5, 0xd8)),
];
/// Augmente je Seltenheit auf der Augment-Seite.
pub const AUGMENTS_PER_RARITY: usize = 8;
/// Champions im Auswahlstreifen ohne Suche.
pub const AUGMENT_CHAMPS_SHOWN: usize = 36;

/// Name und Farbe einer Seltenheit (0 Prismatisch, 1 Gold, 2 Silber).
pub(super) fn rarity(i: usize) -> (&'static str, Color32) {
    RARITY[i.min(2)]
}

pub(super) type Augs = (Vec<meta::AugmentPick>, u32, String);

#[derive(Default)]
pub struct NewsData {
    list: Option<Result<Arc<Vec<NewsItem>>, String>>,
    articles: HashMap<String, Result<Arc<Article>, String>>,
    loading: HashSet<String>,
}

#[derive(Default)]
pub struct MetaUi {
    pub tier_mode: usize,
    pub tier_role: Option<u8>,
    tier_search: String,
    /// Tier-Liste als Tabelle statt nach Stufen, und deren Sortierung.
    pub tier_table: bool,
    pub tier_sort: super::boards::Sort,
    pub tier_sel: Option<i64>,
    /// Champion-Seite: gewählter Champion und Modus, Suchtext, zwischengespeicherte Zahlen.
    pub champ_sel: Option<i64>,
    pub champ_mode: Option<usize>,
    pub champ_search: String,
    /// Champion-Liste: Modus-Filter (0 = alle Modi, sonst Modus + 1).
    pub champ_list_mode: usize,
    /// Sortierung der Champion-Liste: 0 Stufe, 1 Siegquote, 2 Spiele, 3 Name.
    pub champ_sort: usize,
    /// Rollen-Filter der Champion-Liste auf der Kluft (0 Top … 4 Support).
    pub champ_role: Option<u8>,
    /// Modus-Filter schon einmal gesetzt (beim ersten Öffnen: Modus des Spiels bzw. mit den meisten Daten).
    pub champ_list_init: bool,
    pub champ_counts: Option<((usize, usize), Rc<super::champs::ChampCounts>)>,
    pub champ_plans: Option<((i64, usize, usize, usize, Option<u8>), Rc<Vec<builds::ItemPlan>>)>,
    /// Rolle auf der Champion-Seite (nur Kluft); ohne Wahl die Hauptrolle.
    pub champ_lane: Option<u8>,
    tier_cache: Option<((usize, Option<u8>, usize, usize), Rc<meta::TierList>)>,
    pub aug_champ: Option<i64>,
    aug_search: String,
    aug_cache: Option<((i64, usize, usize), Rc<Augs>)>,
    aug_champs: Option<((usize, usize), Rc<Vec<(i64, u32)>>)>,
    pub tft_tab: usize,
    news: Arc<Mutex<NewsData>>,
    news_open: Option<String>,
    pub pb_role: usize,
    pb_search: String,
    ban_search: String,
}

impl MetaUi {
    /// Nach einem Sprachwechsel: News und zwischengespeicherte Listen neu aufbauen.
    pub fn reset_language(&mut self) {
        if let Ok(mut n) = self.news.lock() {
            n.list = None;
            n.articles.clear();
        }
        self.news_open = None;
        self.tier_cache = None;
        self.aug_cache = None;
        self.aug_champs = None;
    }
}

fn db_key(db: &builds::ItemDb) -> (usize, usize) {
    (db.samples.len(), db.community.len() + db.luma_augments.len() + crate::webbuilds::generation() * 1_000_000)
}

/// Reiter; gibt true zurück, wenn gewechselt wurde.
fn pill_tabs(ui: &mut Ui, key: &str, labels: &[&str], sel: &mut usize) -> bool {
    let names: Vec<String> = labels.iter().map(|l| tr(*l)).collect();
    match tabs(ui, key, &names, *sel) {
        Some(i) => {
            *sel = i;
            true
        }
        None => false,
    }
}

/// Kleine Stufen-Plakette (S, A, …).
pub(super) fn tier_badge(p: &egui::Painter, rect: Rect, tier: usize) {
    let t = tier.min(meta::TIERS.len() - 1);
    p.rect_filled(rect, CornerRadius::same(5), TIER_COLORS[t]);
    let size = if meta::TIERS[t].len() > 1 { 0.54 } else { 0.64 };
    p.text(rect.center(), Align2::CENTER_CENTER, meta::TIERS[t], bold(rect.height() * size), INK);
}

fn wr_col(wr: f64) -> Color32 {
    wr_color(wr as f32)
}

impl App {
    // ------------------------------------------------------------ Tier-Liste ----

    fn tier_data(&mut self, s: &Shared, mode: usize, role: Option<u8>) -> Rc<meta::TierList> {
        let db = s.db.lock().unwrap();
        let (a, b) = db_key(&db);
        let key = (mode, role, a, b);
        if let Some((k, v)) = &self.meta.tier_cache {
            if *k == key {
                return v.clone();
            }
        }
        let list = Rc::new(meta::tier_list(&db, meta::MODES[mode].0, role));
        self.meta.tier_cache = Some((key, list.clone()));
        list
    }

    pub(super) fn page_tierlist(&mut self, ui: &mut Ui, s: &Shared) {
        self.drawn.meta_page = true;
        page_title(ui, "Tier-Liste", "Die stärksten Champions je Modus – von OP.GG und aus den Spielen, die LUMA gesehen hat");
        let labels: Vec<&str> = meta::MODES.iter().map(|m| m.1).collect();
        let mut mode = self.meta.tier_mode.min(meta::MODES.len() - 1);
        if pill_tabs(ui, "tiermode", &labels, &mut mode) {
            self.meta.tier_mode = mode;
            self.meta.tier_sel = None;
            self.meta.tier_role = None;
        }
        let group = meta::MODES[mode].0;
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.meta.tier_search).hint_text(tr("Champion suchen …")).desired_width(if ui.available_width() < 760.0 { 150.0 } else { 220.0 }));
            ui.add_space(8.0);
            let view = [tr("Nach Stufe"), tr("Tabelle")];
            ui.allocate_ui_with_layout(vec2(190.0, 28.0), Layout::left_to_right(Align::Min), |ui| {
                if let Some(v) = tabs(ui, "tierview", &view, self.meta.tier_table as usize) {
                    self.meta.tier_table = v == 1;
                }
            });
            if group == "SR" {
                ui.add_space(8.0);
                let roles = ["Alle Rollen", "Top", "Jungle", "Mid", "ADC", "Support"];
                let mut r = self.meta.tier_role.map(|x| x as usize + 1).unwrap_or(0);
                if pill_tabs(ui, "tierrole", &roles, &mut r) {
                    self.meta.tier_role = if r == 0 { None } else { Some(r as u8 - 1) };
                }
            }
        });
        let role = if group == "SR" { self.meta.tier_role } else { None };
        let list = self.tier_data(s, mode, role);
        ui.add_space(4.0);
        let line = if list.samples > 0 { format!("{} · Ø {:.1} % Siegquote · ab {} Spielen", list.source, list.mean, meta::MIN_TIER_GAMES) } else { list.source.clone() };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(rt(line).size(12.0).color(MUTED));
            if let Some(o) = crate::webbuilds::overview(group) {
                ui.label(RichText::new(format!("· {} {}", tr("aktualisiert"), tr(ago(o.at)))).size(12.0).color(MUTED));
            }
        });
        if mode >= meta::MAIN_MODES {
            ui.label(rt("Sondermodus: gibt es nur zeitweise – die Zahlen stammen vom genannten Patch.").size(11.5).color(MUTED));
        }
        ui.label(rt(if group == "SR" && role.is_none() {
            "Stufe nach Platz: etwa 5 % S+, 12 % S, 23 % A, 25 % B, 20 % C, 15 % D – jeder Champion in seiner Hauptrolle"
        } else {
            "Stufe nach Platz: etwa 5 % S+, 12 % S, 23 % A, 25 % B, 20 % C, 15 % D"
        }).size(11.5).color(MUTED))
        .on_hover_text(tr("Wertung: Siegquote (bei wenigen Spielen zum Schnitt hin geglättet) plus etwas Beliebtheit. Die Stufe kommt vom Platz in der Liste, nicht von festen Grenzen."));
        ui.add_space(20.0);
        if let Some(c) = self.meta.tier_sel {
            let row = list.rows.iter().find(|r| r.champion == c).cloned();
            self.tier_detail(ui, s, group, c, row);
            ui.add_space(10.0);
        }
        if list.rows.is_empty() {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(rt("Noch zu wenige Spiele in diesem Modus.").size(15.0).color(TEXT));
                ui.label(rt("Die Liste füllt sich mit jedem Spiel – auch mit den Spielen deiner Mitspieler und gesuchter Spieler.").size(12.5).color(MUTED));
            });
            return;
        }
        let names: Vec<String> = list.rows.iter().map(|r| ddragon::champion_name(r.champion)).collect();
        let finder = crate::find::Finder::new(&self.meta.tier_search, names.iter().map(|n| n.as_str()));
        if self.meta.tier_table {
            let rows: Vec<(usize, meta::TierRow)> = list.rows.iter().cloned().enumerate().filter(|(i, _)| finder.hit(&names[*i]).is_some()).collect();
            self.drawn.tier_rows = rows.len();
            if let Some(c) = self.tier_table(ui, &rows, list.samples, group == "SR" && role.is_none()) {
                self.meta.tier_sel = if self.meta.tier_sel == Some(c) { None } else { Some(c) };
            }
            return;
        }
        let mut shown = 0;
        for tier in 0..meta::TIERS.len() {
            let rows: Vec<meta::TierRow> = list
                .rows
                .iter()
                .filter(|r| r.tier == tier && finder.hit(&ddragon::champion_name(r.champion)).is_some())
                .cloned()
                .collect();
            if rows.is_empty() {
                continue;
            }
            self.tier_band(ui, tier, &rows, &mut shown);
            ui.add_space(18.0);
        }
        self.drawn.tier_rows = shown;
    }

    fn tier_band(&mut self, ui: &mut Ui, tier: usize, rows: &[meta::TierRow], shown: &mut usize) {
        let bg = ui.painter().add(egui::Shape::Noop);
        let full = ui.available_width();
        let resp = ui.horizontal_top(|ui| {
            ui.add_space(74.0);
            let w = ui.available_width() - 10.0;
            ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for r in rows {
                    self.tier_tile(ui, r, *shown);
                    *shown += 1;
                }
            });
        });
        let mut r = resp.response.rect.expand2(vec2(0.0, 10.0));
        r.set_width(full);
        let block = Rect::from_min_size(r.min, vec2(62.0, r.height()));
        let badge = Rect::from_center_size(pos2(block.center().x, r.top() + 34.0), vec2(36.0, 36.0));
        // Reihe: deckende Fläche, links durch eine Linie getrennt die Stufe
        let shapes = vec![
            egui::Shape::rect_filled(r, CornerRadius::same(R_CARD), SURFACE),
            egui::Shape::rect_stroke(r, CornerRadius::same(R_CARD), Stroke::new(1.0, HAIRLINE), egui::StrokeKind::Inside),
            egui::Shape::line_segment([pos2(block.right(), r.top() + 1.0), pos2(block.right(), r.bottom() - 1.0)], Stroke::new(1.0, HAIRLINE)),
        ];
        ui.painter().set(bg, egui::Shape::Vec(shapes));
        tier_badge(ui.painter(), badge, tier);
        ui.add_space(6.0);
    }

    fn tier_tile(&mut self, ui: &mut Ui, r: &meta::TierRow, idx: usize) {
        let t = self.appear_late(ui, ("tiertile", r.champion, self.meta.tier_mode, self.meta.tier_role), (idx.min(30)) as f64 * 0.012, 0.3);
        let (rect, resp) = ui.allocate_exact_size(vec2(186.0, 50.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let sel = self.meta.tier_sel == Some(r.champion);
        let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() || sel, 0.12);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        c.multiply_opacity(t);
        c.painter().rect_filled(rect, CornerRadius::same(R), alpha(CARD2, (h * 255.0) as u8));
        c.add_space(4.0);
        self.champ_icon(&mut c, r.champion, 40.0);
        c.add_space(4.0);
        c.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(5.0);
            ui.add(egui::Label::new(rt(ddragon::champion_name(r.champion)).size(13.0).bold().color(TEXT)).truncate());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if r.games > 0 {
                    ui.label(rt(format!("{:.1} %", r.winrate())).size(11.5).color(wr_color_n(r.winrate() as f32, r.games)));
                    ui.label(rt(format!("· {} Sp.", short_count(r.games))).size(11.0).color(MUTED));
                } else if r.place > 0 {
                    ui.label(rt(format!("Platz {}", r.place)).size(11.0).color(MUTED));
                } else {
                    ui.label(rt("noch keine Spiele").size(11.0).color(MUTED));
                }
                if let Some(ro) = r.role.filter(|_| self.meta.tier_role.is_none()) {
                    ui.label(rt(format!("· {}", tr(meta::ROLE_NAMES[ro as usize % 5]))).size(11.0).color(MUTED));
                }
            });
        });
        if resp.clicked() {
            self.meta.tier_sel = if sel { None } else { Some(r.champion) };
        }
    }

    fn tier_detail(&mut self, ui: &mut Ui, s: &Shared, group: &str, champ: i64, row: Option<meta::TierRow>) {
        // Build im gemerkten Stil des Champions (wählbar wie im Spiel; gilt dann auch dort)
        let want = self.settings.build_styles.get(&champ.to_string()).and_then(|k| builds::BuildStyle::from_key(k));
        let plan = s.db.lock().unwrap().recommend_role(champ, group, self.meta.tier_role, want);
        let augs = if matches!(group, "KIWI" | "KIWIC") { Some(self.aug_data(&s.db, champ)) } else { None };
        let t = self.appear(ui, ("tierdetail", champ), 0.0, 0.3);
        let mut close = false;
        let mut to_aug = false;
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let ir = self.champ_icon(ui, champ, 60.0);
                    if let Some(r) = &row {
                        tier_badge(ui.painter(), Rect::from_center_size(ir.rect.right_bottom() - vec2(4.0, 4.0), vec2(22.0, 22.0)), r.tier);
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(rt(ddragon::champion_name(champ)).size(20.0).head().color(TEXT));
                        if let Some(r) = &row {
                            if r.games > 0 {
                                ui.label(rt(format!("Stufe {} · {:.1} % Siegquote · {} Spiele", meta::TIERS[r.tier], r.winrate(), thousands(r.games as i64))).size(12.5).color(wr_col(r.winrate())));
                            }
                        }
                        ui.label(rt(format!("Items: {}", tr(&plan.source))).size(11.5).color(MUTED));
                        if let Some(st) = plan.standard.filter(|_| plan.styles.len() < 2) {
                            let others: Vec<String> = plan.styles.iter().filter(|o| o.style != st).map(|o| tr(o.style.label())).collect();
                            let mut t = tr(format!("Build-Stil: {}", tr(st.label())));
                            if !others.is_empty() {
                                t += &format!(" · {} {}", tr("auch möglich:"), others.join(", "));
                            }
                            ui.label(rt(t).size(11.5).color(SUB));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if btn(ui, rt(glyphs::ic::X).size(13.0), false).on_hover_text(tr("Schließen")).clicked() {
                            close = true;
                        }
                        if augs.is_some() && btn(ui, rt("Alle Augmente ›").size(12.5), false).clicked() {
                            to_aug = true;
                        }
                    });
                });
                ui.add_space(8.0);
                if plan.styles.len() >= 2 {
                    self.style_chips(ui, champ, &plan);
                    ui.add_space(6.0);
                }
                ui.horizontal_wrapped(|ui| {
                    if !plan.core.is_empty() {
                        ui.label(rt("Kern").size(12.0).color(MUTED));
                        for p in plan.core.clone() {
                            self.item_icon(ui, p.id, 34.0);
                        }
                        ui.add_space(10.0);
                    }
                    if let Some(b) = plan.boots.clone() {
                        ui.label(rt("Stiefel").size(12.0).color(MUTED));
                        self.item_icon(ui, b.id, 34.0);
                        ui.add_space(10.0);
                    }
                    if !plan.situational.is_empty() {
                        ui.label(rt("Je nach Spiel").size(12.0).color(MUTED));
                        for p in plan.situational.clone() {
                            self.item_icon(ui, p.id, 30.0);
                        }
                    }
                });
                if let Some(a) = &augs {
                    if !a.0.is_empty() {
                        ui.add_space(8.0);
                        ui.label(rt("Beste Augmente").size(12.0).color(MUTED));
                        ui.horizontal_wrapped(|ui| {
                            for p in a.0.iter().take(6) {
                                self.augment_chip(ui, p);
                            }
                        });
                    }
                }
            });
        });
        if close {
            self.meta.tier_sel = None;
        }
        if to_aug {
            self.meta.aug_champ = Some(champ);
            self.page = Page::Augments;
        }
    }

    // ------------------------------------------------------------- Augmente ----

    pub(super) fn aug_data(&mut self, db: &Mutex<builds::ItemDb>, champ: i64) -> Rc<Augs> {
        let db = db.lock().unwrap();
        let (a, b) = db_key(&db);
        let key = (champ, a, b);
        if let Some((k, v)) = &self.meta.aug_cache {
            if *k == key {
                return v.clone();
            }
        }
        let v = Rc::new(meta::augments_for(&db, champ));
        self.meta.aug_cache = Some((key, v.clone()));
        v
    }

    pub(super) fn augment_icon(&mut self, ui: &mut Ui, id: i64, size: f32) -> egui::Response {
        let a = gamedata::augment(id);
        let url = a.as_ref().map(|a| a.icon.clone()).filter(|u| !u.is_empty());
        let short: String = a.as_ref().map(|a| a.name.chars().take(2).collect()).unwrap_or_default();
        self.icon(ui, &format!("aug_{id}"), url, size, &short)
    }

    /// Kleines Augment mit Name (für Live-Build und Tier-Liste).
    /// (Zahlen-Text: siehe `augment_games_text`.)
    pub(super) fn augment_chip(&mut self, ui: &mut Ui, p: &meta::AugmentPick) {
        let rar = gamedata::augment(p.id).map(|a| a.rarity).unwrap_or(3);
        let col = RARITY.get(rar as usize).map(|r| r.1).unwrap_or(SUB);
        // feste Breite: Namen werden abgekürzt (…) statt Buchstabe für Buchstabe umbrochen
        let w = 176.0_f32.min(ui.available_width().max(120.0));
        Frame::NONE.fill(CARD2).corner_radius(R).inner_margin(Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.set_width(w - 12.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let r = self.augment_icon(ui, p.id, 26.0);
                ui.painter().rect_stroke(r.rect, CornerRadius::same(5), Stroke::new(1.0, alpha(col, 170)), egui::StrokeKind::Outside);
                let name_w = ui.available_width();
                ui.allocate_ui_with_layout(vec2(name_w, 28.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add(egui::Label::new(rt(gamedata::augment_name(p.id)).size(12.0).color(TEXT)).truncate());
                    ui.add(egui::Label::new(rt(augment_games_text(p)).size(10.5).color(if p.from_similar() { TEAL } else { wr_col(p.winrate()) })).truncate());
                });
            });
        })
        .response
        .on_hover_text(augment_tooltip(p));
    }

    pub(super) fn page_augments(&mut self, ui: &mut Ui, s: &Shared) {
        let harvested = (s.counters.harvested_games, s.counters.harvested_samples);
        self.drawn.meta_page = true;
        page_title(ui, "Augmente", "ARAM: Mayhem – welche Augmente zu deinem Champion passen");
        if harvested.0 > 0 {
            ui.label(rt(tr(format!("+{} ganze Mayhem-Spiele ausgewertet ({} Spieler-Builds mit Augmenten dazu)", harvested.0, harvested.1))).size(11.5).color(TEAL));
            ui.add_space(4.0);
        }
        let champs = {
            let db = s.db.lock().unwrap();
            let key = db_key(&db);
            match &self.meta.aug_champs {
                Some((k, v)) if *k == key => v.clone(),
                _ => {
                    let v = Rc::new(meta::augment_champions(&db));
                    self.meta.aug_champs = Some((key, v.clone()));
                    v
                }
            }
        };
        // Vorauswahl: dein Champion im laufenden Mayhem-Spiel, sonst der meistgespielte
        if self.meta.aug_champ.is_none() {
            let mine = s.team.iter().find(|t| t.is_me).map(|t| t.champion).filter(|c| *c > 0 && builds::mode_group(s.queue_id, &s.game_mode).starts_with("KIWI"));
            self.meta.aug_champ = mine.or_else(|| champs.first().map(|c| c.0));
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.meta.aug_search).hint_text(tr("Champion suchen …")).desired_width(240.0));
            ui.label(rt(format!("{} Champions mit Daten", champs.len())).size(12.0).color(MUTED));
        });
        ui.add_space(6.0);
        let q = self.meta.aug_search.trim().to_lowercase();
        let list: Vec<(i64, u32)> = if q.is_empty() {
            champs.iter().take(AUGMENT_CHAMPS_SHOWN).copied().collect()
        } else {
            crate::find::champions(&self.meta.aug_search).into_iter().map(|c| (c.0, 0)).collect()
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (c, _) in &list {
                let r = self.champ_icon(ui, *c, 38.0);
                let click = ui.interact(r.rect, ui.scope_id().with(("augc", *c)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let sel = self.meta.aug_champ == Some(*c);
                if sel {
                    ui.painter().rect_stroke(r.rect.expand(1.5), CornerRadius::same(R), Stroke::new(2.0, ACCENT), egui::StrokeKind::Outside);
                } else if click.hovered() {
                    ui.painter().rect_stroke(r.rect.expand(1.0), CornerRadius::same(R), Stroke::new(1.0, BORDER), egui::StrokeKind::Outside);
                }
                if click.clicked() {
                    self.meta.aug_champ = Some(*c);
                }
            }
        });
        ui.add_space(12.0);
        let Some(champ) = self.meta.aug_champ else {
            ui.label(rt("Noch keine Mayhem-Spiele mit Augmenten gesehen.").color(MUTED));
            return;
        };
        let data = self.aug_data(&s.db, champ);
        ui.horizontal(|ui| {
            self.champ_icon(ui, champ, 48.0);
            ui.vertical(|ui| {
                ui.label(rt(ddragon::champion_name(champ)).size(19.0).head().color(TEXT));
                ui.label(rt(format!("{} Spiele · {} Augment-Wahlen · Quelle: {}", data.1, data.0.iter().map(|p| p.games).sum::<u32>(), data.2)).size(12.0).color(MUTED));
            });
        });
        if gamedata::with(|g| g.augments_state) == LoadState::Loading {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(MUTED));
                ui.label(rt("Lade Augment-Namen …").size(12.0).color(MUTED));
            });
        }
        ui.add_space(8.0);
        if data.0.is_empty() {
            ui.label(rt("Für diesen Champion gibt es noch keine Augment-Daten.").color(MUTED));
            return;
        }
        let mut by_rarity: [Vec<meta::AugmentPick>; 3] = Default::default();
        for p in data.0.iter() {
            let r = gamedata::augment(p.id).map(|a| a.rarity).unwrap_or(0).min(2) as usize;
            let col = 2 - r; // Prismatisch zuerst
            if by_rarity[col].len() < AUGMENTS_PER_RARITY {
                by_rarity[col].push(p.clone());
            }
        }
        let base = if data.1 > 0 { None } else { Some(()) };
        let _ = base;
        ui.columns(3, |cols| {
            for (i, col_ui) in cols.iter_mut().enumerate() {
                let (label, color) = RARITY[i];
                col_ui.label(rt(label).size(17.0).head().color(color));
                col_ui.add_space(4.0);
                for (k, p) in by_rarity[i].iter().enumerate() {
                    self.augment_card(col_ui, p, color, k);
                }
                if by_rarity[i].is_empty() {
                    col_ui.label(rt("–").color(MUTED));
                }
            }
        });
    }

    fn augment_card(&mut self, ui: &mut Ui, p: &meta::AugmentPick, color: Color32, k: usize) {
        self.drawn.augment_cards += 1;
        let t = self.appear(ui, ("augcard", self.meta.aug_champ, p.id), k as f64 * 0.04, 0.3);
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            Frame::NONE.fill(SURFACE).corner_radius(R).inner_margin(Margin::same(10)).stroke(Stroke::new(1.0, HAIRLINE)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let r = self.augment_icon(ui, p.id, 36.0);
                    ui.painter().rect_stroke(r.rect, CornerRadius::same(R), Stroke::new(1.0, alpha(color, 170)), egui::StrokeKind::Outside);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(egui::Label::new(rt(gamedata::augment_name(p.id)).size(13.5).bold().color(TEXT)).truncate());
                        if p.from_similar() {
                            ui.label(rt(format!("{} {} {}", tr("ähnliche Champions:"), p.similar_games, tr(&format!("Sp. · {:.0} % Siege", p.similar_winrate())))).size(11.5).color(TEAL));
                        } else {
                            ui.label(rt(format!("{} {} · {:.0} % Siege", p.games, if p.games == 1 { "Spiel" } else { "Spiele" }, p.winrate())).size(11.5).color(wr_col(p.winrate())));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let score = p.score.round() as i64;
                        ui.label(rt(score.to_string()).size(18.0).head().color(wr_col(p.score)));
                    });
                });
                ui.add_space(4.0);
                let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                ui.painter().rect_filled(track, CornerRadius::same(3), CARD2);
                let f = ((p.score - 35.0) / 35.0).clamp(0.05, 1.0) as f32 * t;
                ui.painter().rect_filled(Rect::from_min_size(track.min, vec2(track.width() * f, 4.0)), CornerRadius::same(3), alpha(color, 200));
            })
            .response
            .on_hover_text(format!("{}\n\n{}", augment_tooltip(p), tr("Zahl rechts: geglättete Siegquote in Prozent (wenige Spiele zählen weniger)")));
        });
        ui.add_space(6.0);
    }

    // ------------------------------------------------------------------ TFT ----

    pub(super) fn page_tft(&mut self, ui: &mut Ui) {
        self.drawn.meta_page = true;
        let (state, data) = gamedata::with(|g| (g.tft_state, g.tft.clone()));
        let sub = data.as_ref().map(|d| format!("Items aus Set {} – Rezepte, Embleme, Artefakte und strahlende Items", d.set_number)).unwrap_or_default();
        page_title(ui, "TFT-Items", &sub);
        let Some(data) = data else {
            ui.horizontal(|ui| {
                if state == LoadState::Loading {
                    ui.add(egui::Spinner::new().size(16.0).color(MUTED));
                    ui.label(rt("Lade TFT-Daten …").color(MUTED));
                } else {
                    ui.label(rt("TFT-Daten konnten nicht geladen werden (Internet?).").color(LOSS));
                }
            });
            return;
        };
        let tabs = ["Rezepte", "Kombinierte Items", "Embleme", "Artefakte", "Strahlend"];
        let mut tab = self.meta.tft_tab.min(tabs.len() - 1);
        if pill_tabs(ui, "tfttab", &tabs, &mut tab) {
            self.meta.tft_tab = tab;
        }
        ui.add_space(10.0);
        if tab == 0 {
            self.tft_grid(ui, &data);
            return;
        }
        let kind = [TftKind::Combined, TftKind::Combined, TftKind::Emblem, TftKind::Artifact, TftKind::Radiant][tab];
        let mut items: Vec<gamedata::TftItem> = data.items.iter().filter(|i| i.kind == kind).cloned().collect();
        items.sort_by(|a, b| a.name.cmp(&b.name));
        let w = ui.available_width();
        let per_row = ((w + 10.0) / 330.0).floor().max(1.0) as usize;
        let card_w = (w - (per_row as f32 - 1.0) * 10.0) / per_row as f32;
        for chunk in items.chunks(per_row) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for it in chunk {
                    ui.allocate_ui_with_layout(vec2(card_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(card_w);
                        self.tft_card(ui, it, &data);
                    });
                }
            });
            ui.add_space(10.0);
        }
    }

    fn tft_icon(&mut self, ui: &mut Ui, it: &gamedata::TftItem, size: f32) -> egui::Response {
        self.drawn.tft_items += 1;
        let short: String = it.name.chars().take(2).collect();
        let r = self.icon(ui, &format!("tft_{}", it.api), Some(it.icon.clone()), size, &short);
        let (name, desc) = (it.name.clone(), it.desc.clone());
        r.on_hover_ui(move |ui| {
            ui.set_max_width(300.0);
            ui.label(rt(&name).bold().color(TEXT));
            if !desc.is_empty() {
                ui.label(rt(&desc).size(12.0).color(SUB));
            }
        })
    }

    fn tft_grid(&mut self, ui: &mut Ui, data: &gamedata::TftData) {
        let comps: Vec<gamedata::TftItem> = gamedata::TFT_COMPONENTS.iter().filter_map(|a| data.by_api(a).cloned()).collect();
        ui.label(rt("Zeile × Spalte = kombiniertes Item. Maus darauf zeigt, was es kann.").size(12.0).color(MUTED));
        ui.add_space(6.0);
        let cell = 40.0;
        card(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(cell, cell), Sense::hover());
                ui.add_space(6.0);
                for c in &comps {
                    self.tft_icon(ui, c, cell);
                }
            });
            ui.add_space(4.0);
            for (ri, a) in comps.iter().enumerate() {
                let t = self.appear(ui, ("tftrow", ri), ri as f64 * 0.03, 0.3);
                ui.scope(|ui| {
                    ui.multiply_opacity(t);
                    ui.horizontal(|ui| {
                        self.tft_icon(ui, a, cell);
                        ui.add_space(6.0);
                        for b in &comps {
                            match data.combine(&a.api, &b.api).cloned() {
                                Some(it) => {
                                    self.tft_icon(ui, &it, cell);
                                }
                                None => {
                                    let (r, _) = ui.allocate_exact_size(vec2(cell, cell), Sense::hover());
                                    ui.painter().rect_filled(r, CornerRadius::same(7), alpha(CARD2, 120));
                                }
                            }
                        }
                    });
                });
            }
        });
    }

    fn tft_card(&mut self, ui: &mut Ui, it: &gamedata::TftItem, data: &gamedata::TftData) {
        Frame::NONE.fill(SURFACE).corner_radius(R).inner_margin(Margin::same(10)).stroke(Stroke::new(1.0, HAIRLINE)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                self.tft_icon(ui, it, 40.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(rt(&it.name).size(14.0).bold().color(TEXT)).truncate());
                    if it.from.is_empty() && it.kind == TftKind::Emblem {
                        ui.label(rt("nicht herstellbar").size(11.0).color(MUTED));
                    }
                    if it.from.len() == 2 {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            for c in &it.from {
                                if let Some(ci) = data.by_api(c).cloned() {
                                    self.tft_icon(ui, &ci, 20.0);
                                }
                            }
                        });
                    }
                });
            });
            if !it.desc.is_empty() {
                ui.add_space(4.0);
                ui.add(egui::Label::new(rt(&it.desc).size(11.5).color(SUB)).wrap());
            }
        });
    }

    // ------------------------------------------------------------------ News ----

    fn news_request_list(&self, ctx: &egui::Context) {
        let data = self.meta.news.clone();
        {
            let mut d = data.lock().unwrap();
            if d.list.is_some() || !d.loading.insert("__list".into()) {
                return;
            }
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = news::fetch_list();
            let mut d = data.lock().unwrap();
            d.list = Some(res.map(Arc::new));
            d.loading.remove("__list");
            ctx.request_repaint();
        });
    }

    fn news_request_article(&self, ctx: &egui::Context, url: &str) {
        let data = self.meta.news.clone();
        {
            let mut d = data.lock().unwrap();
            if d.articles.contains_key(url) || !d.loading.insert(url.to_string()) {
                return;
            }
        }
        let ctx = ctx.clone();
        let url = url.to_string();
        std::thread::spawn(move || {
            let res = news::fetch_article(&url);
            let mut d = data.lock().unwrap();
            d.articles.insert(url.clone(), res.map(Arc::new));
            d.loading.remove(&url);
            ctx.request_repaint();
        });
    }

    pub(super) fn page_news(&mut self, ui: &mut Ui) {
        self.drawn.meta_page = true;
        page_title(ui, "News", "Patchnotizen von leagueoflegends.com");
        self.news_request_list(ui.ctx());
        let list = self.meta.news.lock().unwrap().list.clone();
        let items = match list {
            None => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.0).color(MUTED));
                    ui.label(rt("Lade Patchnotizen …").color(MUTED));
                });
                return;
            }
            Some(Err(e)) => {
                ui.label(rt(e).color(LOSS));
                if btn(ui, rt("Erneut versuchen").size(13.5), true).clicked() {
                    self.meta.news.lock().unwrap().list = None;
                }
                return;
            }
            Some(Ok(v)) => v,
        };
        if self.meta.news_open.is_none() {
            self.meta.news_open = items.first().map(|n| n.url.clone());
        }
        let open = self.meta.news_open.clone();
        if let Some(u) = &open {
            self.news_request_article(ui.ctx(), u);
        }
        let wide = ui.available_width() >= 900.0;
        let list_w = if wide { 300.0 } else { ui.available_width() };
        let draw_list = |me: &mut Self, ui: &mut Ui| {
            for (i, n) in items.iter().enumerate() {
                let sel = open.as_deref() == Some(n.url.as_str());
                let t = me.appear(ui, ("newsitem", i), i as f64 * 0.04, 0.3);
                ui.scope(|ui| {
                    ui.multiply_opacity(t);
                    let resp = Frame::NONE
                        .fill(if sel { CARD2 } else { CARD })
                        .corner_radius(R)
                        .inner_margin(Margin::same(10))
                        .stroke(Stroke::new(1.0, if sel { ACCENT } else { HAIRLINE }))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(rt(date_de(&n.date)).size(11.0).color(if i == 0 { TEXT } else { MUTED }));
                            ui.label(rt(&n.title).size(14.0).bold().color(TEXT));
                            if !n.summary.is_empty() && (sel || !wide) {
                                ui.label(rt(&n.summary).size(12.0).color(SUB));
                            }
                        })
                        .response;
                    let click = ui.interact(resp.rect, ui.scope_id().with(("news", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if click.clicked() {
                        me.meta.news_open = Some(n.url.clone());
                    }
                });
                ui.add_space(6.0);
            }
        };
        if wide {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(list_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(list_w);
                    draw_list(self, ui);
                });
                ui.add_space(12.0);
                let w = ui.available_width();
                ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w);
                    self.news_article(ui, open.as_deref(), &items);
                });
            });
        } else {
            self.news_article(ui, open.as_deref(), &items);
            ui.add_space(10.0);
            draw_list(self, ui);
        }
    }

    fn news_article(&mut self, ui: &mut Ui, url: Option<&str>, items: &[NewsItem]) {
        let Some(url) = url else { return };
        let item = items.iter().find(|n| n.url == url);
        let art = self.meta.news.lock().unwrap().articles.get(url).cloned();
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if let Some(n) = item {
                    ui.vertical(|ui| {
                        ui.label(rt(date_de(&n.date)).size(11.5).color(MUTED));
                        ui.label(rt(&n.title).size(20.0).head().color(TEXT));
                    });
                }
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if btn(ui, rt("Im Browser öffnen").size(12.5), false).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                });
            });
            ui.add_space(8.0);
            match art {
                None => {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0).color(MUTED));
                        ui.label(rt("Lade Patchnotizen …").color(MUTED));
                    });
                }
                Some(Err(e)) => {
                    ui.label(rt(e).color(LOSS));
                }
                Some(Ok(a)) => self.news_blocks(ui, &a.blocks),
            }
        });
    }

    fn news_blocks(&mut self, ui: &mut Ui, blocks: &[Block]) {
        self.drawn.news_blocks = blocks.len();
        for b in blocks {
            match b {
                Block::Section(t) => {
                    ui.add_space(12.0);
                    rule(ui);
                    ui.add_space(8.0);
                    ui.label(rt(t).size(21.0).head().color(TEXT));
                    ui.add_space(4.0);
                }
                Block::Title(t) => {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if let Some(c) = ddragon::champion_by_name(t) {
                            self.champ_icon(ui, c.key, 30.0);
                        }
                        ui.label(rt(t).size(16.0).bold().color(TEXT));
                    });
                }
                Block::Detail(t) => {
                    ui.add_space(3.0);
                    ui.label(rt(t).size(13.5).bold().color(SUB));
                }
                Block::Bullet(t) => {
                    ui.horizontal_top(|ui| {
                        ui.add_space(6.0);
                        ui.label(rt("•").size(13.0).color(MUTED));
                        ui.add(egui::Label::new(rt(t).size(13.0).color(SUB)).wrap());
                    });
                }
                Block::Quote(t) => {
                    Frame::NONE.fill(CARD2).corner_radius(R).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(rt(t).size(12.5).italics().color(SUB)).wrap());
                    });
                }
                Block::Text(t) => {
                    ui.add(egui::Label::new(rt(t).size(13.0).color(SUB)).wrap());
                }
            }
        }
    }

    // ------------------------------------------------------------ Pick & Ban ----

    pub(super) fn page_pickban(&mut self, ui: &mut Ui, s: &Shared) {
        self.drawn.meta_page = true;
        page_title(ui, "Pick & Ban", "LUMA bannt und wählt für dich, sobald du in der Championauswahl dran bist");
        let mut changed = false;
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            changed |= setting_toggle(ui, "Automatisch bannen", &mut self.settings.auto_ban);
            ui.label(rt("Erster freie Champion der Liste. Nie, was ein Mitspieler vorgemerkt hat.").size(11.5).color(MUTED));
            ui.add_space(8.0);
            let mut list = self.settings.ban_list.clone();
            let mut q = std::mem::take(&mut self.meta.ban_search);
            if self.champ_list_editor(ui, "ban", &mut list, &mut q, LOSS) {
                self.settings.ban_list = list;
                changed = true;
            }
            self.meta.ban_search = q;
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            changed |= setting_toggle(ui, "Automatisch wählen", &mut self.settings.auto_pick);
            changed |= setting_toggle(ui, "Champion auch festlegen", &mut self.settings.pick_lock);
            row(ui, 32.0, |ui| {
                ui.label(rt("Festlegen nach").color(SUB));
                changed |= slider(ui, &mut self.settings.pick_lock_delay, 0.0..=10.0, 0.5, " s");
            });
            ui.label(rt("Bis dahin kannst du selbst umentscheiden – dann lässt LUMA deine Wahl stehen.").size(11.5).color(MUTED));
            ui.add_space(8.0);
            let labels: Vec<&str> = ROLES.iter().map(|r| r.1).collect();
            let mut role = self.meta.pb_role.min(ROLES.len() - 1);
            if pill_tabs(ui, "pbrole", &labels, &mut role) {
                self.meta.pb_role = role;
            }
            ui.add_space(6.0);
            let key = ROLES[role].0.to_string();
            let mut list = self.settings.pick_lists.get(&key).cloned().unwrap_or_default();
            let mut q = std::mem::take(&mut self.meta.pb_search);
            if self.champ_list_editor(ui, &format!("pick-{key}"), &mut list, &mut q, GOOD) {
                if list.is_empty() {
                    self.settings.pick_lists.remove(&key);
                } else {
                    self.settings.pick_lists.insert(key.clone(), list);
                }
                changed = true;
            }
            self.meta.pb_search = q;
            if role != 0 {
                ui.label(rt("Ist hier niemand frei, nimmt LUMA die Liste „Alle Rollen“.").size(11.5).color(MUTED));
            }
        });
        ui.add_space(8.0);
        ui.label(rt(format!("Diese Sitzung: {} Banns, {} Picks", s.counters.auto_bans, s.counters.auto_picks)).size(12.0).color(MUTED));
        if changed {
            self.save_settings();
        }
    }

    /// Liste von Champions bearbeiten: Reihenfolge, Entfernen, Hinzufügen per Suche.
    fn champ_list_editor(&mut self, ui: &mut Ui, key: &str, list: &mut Vec<i64>, query: &mut String, color: Color32) -> bool {
        self.drawn.pickban_lists += 1;
        let mut changed = false;
        let mut seen = HashSet::new();
        list.retain(|c| seen.insert(*c));
        let wrapped = Layout::left_to_right(Align::Min).with_main_wrap(true);
        if list.is_empty() {
            ui.label(rt("Noch leer – unten einen Champion hinzufügen.").size(12.0).color(MUTED));
        }
        // Ziehen und Ablegen (Bibliothek egui_dnd): ganz vorne = zuerst versucht
        let before = list.clone();
        let mut remove = None;
        let size = vec2(206.0, 40.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), size.y), wrapped, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let id = ui.make_persistent_id(("cledit", key));
            let time = if reduced_motion() { 0.0 } else { 0.18 };
            egui_dnd::dnd(ui, id).with_animation_time(time).show_vec_sized(list.as_mut_slice(), size, |ui, c, handle, state| {
                let champ = *c;
                let first = state.index == 0;
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                self.drawn.drag_chips.push(rect.center());
                ui.painter().rect_filled(rect, CornerRadius::same(R), if state.dragged { HOVER } else { CARD2 });
                ui.painter().rect_stroke(rect, CornerRadius::same(R), Stroke::new(1.0, if state.dragged { ACCENT_LIGHT } else if first { color } else { BORDER }), egui::StrokeKind::Inside);
                let grab = Rect::from_min_max(rect.min, pos2(rect.right() - 34.0, rect.bottom()));
                let mut g = ui.new_child(egui::UiBuilder::new().max_rect(grab).layout(Layout::left_to_right(Align::Center)));
                handle.ui_sized(&mut g, grab.size(), |ui| {
                    ui.set_min_size(grab.size());
                    let p = ui.painter().clone();
                    glyphs::draw_code(&p, pos2(rect.left() + 13.0, rect.center().y), 14.0, glyphs::ic::DOTS_SIX_VERTICAL, MUTED, false);
                    p.text(pos2(rect.left() + 25.0, rect.center().y), Align2::LEFT_CENTER, (state.index + 1).to_string(), bold(12.5), if first { TEXT } else { MUTED });
                    let mut i = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(rect.left() + 42.0, rect.center().y - 14.0), vec2(28.0, 28.0))));
                    self.champ_icon(&mut i, champ, 28.0);
                    let name = ddragon::champion_name(champ);
                    let mut n = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left() + 79.0, rect.top()), grab.max)).layout(Layout::left_to_right(Align::Center)));
                    n.add(egui::Label::new(rt(name).size(13.0).color(TEXT)).truncate().selectable(false));
                });
                let x = Rect::from_center_size(pos2(rect.right() - 19.0, rect.center().y), vec2(26.0, 26.0));
                let resp = ui.interact(x, ui.make_persistent_id(("clex", champ)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr("Entfernen"));
                if resp.hovered() {
                    ui.painter().rect_filled(x, CornerRadius::same(R), HOVER);
                }
                glyphs::draw_code(ui.painter(), x.center(), 11.0, glyphs::ic::X, if resp.hovered() { TEXT } else { MUTED }, false);
                if resp.clicked() {
                    remove = Some(champ);
                }
            });
        });
        if let Some(c) = remove {
            list.retain(|x| *x != c);
        }
        if *list != before {
            changed = true;
        }
        if list.len() > 1 {
            ui.label(rt("Reihenfolge ändern: Champion mit der Maus ziehen. Der erste wird zuerst versucht.").size(11.5).color(MUTED));
        }
        ui.add_space(6.0);
        let r = ui.add(egui::TextEdit::singleline(query).hint_text(tr("Champion hinzufügen …")).desired_width(240.0).id_salt(("cle", key)));
        let q = query.trim().to_lowercase();
        if !q.is_empty() {
            let mut hits: Vec<(i64, String)> = crate::find::champions(query).into_iter().filter(|h| !list.contains(&h.0)).map(|h| (h.0, h.1)).collect();
            hits.truncate(8);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let mut add = if enter { hits.first().map(|h| h.0) } else { None };
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 26.0), wrapped, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (c, name) in &hits {
                    let resp = Frame::NONE.fill(SURFACE).corner_radius(R).inner_margin(Margin::symmetric(6, 3)).show(ui, |ui| {
                        ui.spacing_mut().interact_size.y = 22.0;
                        ui.horizontal(|ui| {
                            self.champ_icon(ui, *c, 22.0);
                            ui.label(rt(format!("+ {name}")).size(12.0).color(SUB));
                        });
                    });
                    if ui.interact(resp.response.rect, ui.scope_id().with(("cleadd", key, *c)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        add = Some(*c);
                    }
                }
            });
            if let Some(c) = add {
                list.push(c);
                query.clear();
                changed = true;
            }
        }
        changed
    }
}

/// `2026-11-17` → `17.11.2026`
fn date_de(iso: &str) -> String {
    let p: Vec<&str> = iso.split('-').collect();
    if p.len() == 3 {
        format!("{}.{}.{}", p[2], p[1], p[0])
    } else {
        iso.to_string()
    }
}

/// Kurzer Zahlen-Text eines Augments: „3 Sp. · 67 %“ oder „≈ 12 Sp. · 58 %“ (≈ = Zahlen
/// ähnlicher Champions; der Hinweis beim Überfahren sagt es ausführlich).
pub(super) fn augment_games_text(p: &meta::AugmentPick) -> String {
    if p.from_similar() {
        format!("≈ {} Sp. · {:.0} %", p.similar_games, p.similar_winrate())
    } else {
        format!("{} Sp. · {:.0} %", p.games, p.winrate())
    }
}

/// Hinweis beim Überfahren: Zahlen auf dem Champion und auf ähnlichen Champions.
pub(super) fn augment_tooltip(p: &meta::AugmentPick) -> String {
    let mut t = gamedata::augment_name(p.id);
    if p.games > 0 {
        t += &format!("\n{}", tr(format!("Auf diesem Champion: {} Spiele · {:.0} % Siege", p.games, p.winrate())));
    } else {
        t += &format!("\n{}", tr("Auf diesem Champion noch nicht gesehen"));
    }
    if p.similar_games > 0 {
        t += &format!("\n{}", tr(format!("Ähnliche Champions: {} Spiele · {:.0} % Siege", p.similar_games, p.similar_winrate())));
    }
    t
}
