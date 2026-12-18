//! Champion-Builds (ersetzt „Runen & Items“, das im Spiel dasselbe zeigte wie „Live“):
//! einen Champion suchen und seinen besten Build sehen – mit Statistik je Modus
//! (Stufe, Siegquote, Pickrate, Spiele), dem Meta-Build (häufigster Stil) und den
//! Off-Meta-Builds (andere Stile mit genug Spielen). Aufbau nach dem Vorbild der
//! Build-Seiten von metasrc (Statistikstreifen, Modus-Reiter, Start-Items, Kern,
//! Stiefel, kompletter Build, situative Items) – nur Funktionen, nicht Aussehen.
//! Zahlen und Builds kommen von OP.GG (`webbuilds`) und aus LUMAs eigenen Spieldaten.

use super::*;
use crate::builds::{BuildStyle, ItemPlan};
use crate::meta;
use crate::webbuilds;
use std::rc::Rc;

/// Kurze Namen der Modi (Reihenfolge wie `meta::MODES`).
const MODE_SHORT: [&str; N] = ["Kluft", "ARAM", "ARAM: Mayhem", "Arena", "URF", "Mayhem Classic", "Nexus Blitz", "Doom-Bots"];
const N: usize = meta::MODES.len();
const MAIN: usize = meta::MAIN_MODES;
/// Sortierungen der Champion-Liste.
const SORTS: [&str; 4] = ["Stufe", "Siegquote", "Spiele", "Name"];
/// Ab so vielen Spielen zählt eine Siegquote beim Sortieren voll (darunter kommen sie danach).
const SORT_MIN_GAMES: u32 = 3;

/// Spiele/Siege und Stufe je Champion und Modus, dazu die Spieler-Spiele je Modus.
#[derive(Default)]
pub struct ChampCounts {
    pub counts: [HashMap<i64, (u32, u32)>; N],
    pub tiers: [HashMap<i64, usize>; N],
    pub samples: [u32; N],
    /// Kluft je Rolle (Top … Support): Spiele/Siege, Stufe und Spieler-Spiele mit dieser Rolle.
    pub roles: [HashMap<i64, (u32, u32)>; 5],
    pub role_tiers: [HashMap<i64, usize>; 5],
    pub role_samples: [u32; 5],
    /// Hauptrolle je Champion auf der Kluft (aus der die Stufe in „alle Rollen“ stammt).
    pub main_role: HashMap<i64, u8>,
}

fn db_key(db: &crate::builds::ItemDb) -> (usize, usize) {
    (db.samples.len(), db.community.len() + db.luma_augments.len() + crate::webbuilds::generation() * 1_000_000)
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
            let list = meta::tier_list(&db, g, None);
            if *g == "SR" {
                d.main_role = list.rows.iter().filter_map(|r| r.role.map(|x| (r.champion, x))).collect();
            }
            d.tiers[i] = list.rows.into_iter().map(|r| (r.champion, r.tier)).collect();
        }
        for r in 0..5u8 {
            let (counts, _) = meta::champion_counts(&db, "SR", Some(r));
            d.role_samples[r as usize] = counts.values().map(|v| v.0).sum();
            d.roles[r as usize] = counts;
            d.role_tiers[r as usize] = meta::tier_list(&db, "SR", Some(r)).rows.into_iter().map(|x| (x.champion, x.tier)).collect();
        }
        let d = Rc::new(d);
        self.meta.champ_counts = Some((key, d.clone()));
        d
    }

    /// Meta-Build (Standard-Stil) und die Off-Meta-Builds (andere Stile) für Champion und Modus.
    fn champ_plans(&mut self, s: &Shared, champ: i64, mode: usize, role: Option<u8>) -> Rc<Vec<ItemPlan>> {
        let db = s.db.lock().unwrap();
        let (a, b) = db_key(&db);
        let key = (champ, mode, a, b, role);
        if let Some((k, v)) = &self.meta.champ_plans {
            if *k == key {
                return v.clone();
            }
        }
        let group = meta::MODES[mode].0;
        let first = db.recommend_role(champ, group, role, None);
        let mut plans = Vec::new();
        let others: Vec<BuildStyle> = first.styles.iter().map(|o| o.style).filter(|st| Some(*st) != first.standard).collect();
        if !first.is_empty() {
            plans.push(first);
        }
        for st in others {
            let p = db.recommend_role(champ, group, role, Some(st));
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

    /// Startansicht: Suchfeld und Filter, darunter alle Champions (beste Stufe zuerst).
    fn champ_home(&mut self, ui: &mut Ui, s: &Shared, data: &ChampCounts) {
        let avail = ui.available_width();
        // erster Besuch: Modus des laufenden Spiels (wenn es dazu Daten gibt), sonst der mit den meisten Spielen
        if !self.meta.champ_list_init {
            self.meta.champ_list_init = true;
            let cur = meta::MODES.iter().position(|m| crate::builds::mode_group(s.queue_id, &s.game_mode) == m.0).filter(|i| data.samples[*i] > 0 && !s.game_mode.is_empty());
            let most = (0..MAIN).max_by_key(|i| data.samples[*i]).filter(|i| data.samples[*i] > 0);
            if let Some(m) = cur.or(most) {
                self.meta.champ_list_mode = m + 1;
            }
        }
        page_title(ui, "Champion-Builds", "Champion suchen – bester Build je Modus, Meta und Off-Meta, von OP.GG und aus deinen eigenen Spielen.");
        let mut enter = false;
        let mine = s.team.iter().find(|t| t.is_me && t.champion > 0).map(|t| t.champion);
        let mut go_mine = false;
        ui.horizontal(|ui| {
            let (row, _) = ui.allocate_exact_size(vec2(avail.min(420.0), 38.0), Sense::hover());
            let focused = ui.memory(|m| m.focused()) == Some(egui::Id::new("luma_champ_search"));
            let f = ui.ctx().animate_bool_with_time(egui::Id::new("luma_champ_focus"), focused, 0.1);
            field(ui.painter(), row, f);
            let inner = Rect::from_min_max(pos2(row.left() + 38.0, row.top()), pos2(row.right() - 10.0, row.bottom()));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
            let r = c.add(
                egui::TextEdit::singleline(&mut self.meta.champ_search)
                    .id(egui::Id::new("luma_champ_search"))
                    .hint_text(tr("Champion suchen … (z. B. Brand)"))
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(15.0))
                    .text_color(TEXT)
                    .desired_width(inner.width()),
            );
            enter = r.lost_focus() && c.input(|i| i.key_pressed(egui::Key::Enter));
            // Dein Champion im laufenden Spiel
            if let Some(me) = mine {
                ui.add_space(6.0);
                go_mine = btn(ui, RichText::new(format!("{} {} ›", tr("Dein Champion:"), ddragon::champion_name(me))).size(13.0), false).clicked();
            }
        });
        if let Some(me) = mine.filter(|_| go_mine) {
            self.open_champ(me);
            return;
        }
        ui.add_space(12.0);
        // Filter als Zeilen mit gleicher Beschriftungsspalte: Modus, Rolle, Sortierung
        let lead = |ui: &mut Ui, t: &str| {
            let (r, _) = ui.allocate_exact_size(vec2(84.0, 28.0), Sense::hover());
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, tr(t), FontId::proportional(13.0), MUTED);
        };
        let lm = self.meta.champ_list_mode.min(N);
        let mut new_lm = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            lead(ui, "Modus");
            let names: Vec<String> = std::iter::once("Alle Modi").chain(MODE_SHORT).map(|l| tr(l)).collect();
            self.drawn.champ_pills += names.len();
            new_lm = tabs(ui, "champmodes", &names, lm);
        });
        if let Some(m) = new_lm {
            self.meta.champ_list_mode = m;
        }
        // Kluft: Rollen-Filter (Top, Jungle, Mid, ADC, Support) – jede Rolle mit eigener Tier-Liste
        let role = if self.meta.champ_list_mode.min(N) == 1 { self.meta.champ_role.filter(|r| *r < 5) } else { None };
        if lm == 1 {
            let cur = role.map_or(0, |r| r as usize + 1);
            let mut new_role = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                lead(ui, "Rolle");
                let names: Vec<String> = std::iter::once("Alle Rollen").chain(meta::ROLE_NAMES).map(|l| tr(l)).collect();
                self.drawn.champ_roles += names.len();
                new_role = tabs(ui, "champroles", &names, cur);
            });
            if let Some(r) = new_role {
                self.meta.champ_role = if r == 0 { None } else { Some(r as u8 - 1) };
            }
        }
        // Sortierung: Stufe (Rang), Siegquote, Spiele, Name
        let so = self.meta.champ_sort.min(3);
        let mut new_so = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            lead(ui, "Sortieren");
            let names: Vec<String> = SORTS.iter().map(|l| tr(*l)).collect();
            self.drawn.champ_sorts += names.len();
            new_so = tabs(ui, "champsort", &names, so);
        });
        if let Some(x) = new_so {
            self.meta.champ_sort = x;
        }
        // wie viele Spieler-Spiele LUMA je Modus kennt
        ui.add_space(6.0);
        let known: Vec<String> = (0..MAIN).map(|i| format!("{} {}", tr(MODE_SHORT[i]), short_count(data.samples[i]))).collect();
        let role_line = (lm == 1).then(|| {
            let per: Vec<String> = (0..5).map(|r| format!("{} {}", tr(meta::ROLE_NAMES[r]), short_count(data.role_samples[r]))).collect();
            tr(format!("Kluft-Spiele mit bekannter Rolle: {}", per.join(" · ")))
        });
        let fresh = if s.counters.crawl_rounds > 0 {
            let mins = ((crate::history::now_ms() - s.counters.last_crawl_ms).max(0) / 60_000) as u64;
            let when = if mins == 0 { tr("gerade eben") } else { tr(format!("vor {mins} min")) };
            tr(format!("Wird laufend aktualisiert (zuletzt {when}) · Spiele der letzten {} Tage", crate::builds::MAX_AGE_DAYS))
        } else {
            tr("Sammelt gleich neue Spiele …")
        };
        ui.label(rt(format!("{fresh} · {} {}", tr("Spieler-Spiele je Modus:"), known.join(" · "))).size(12.0).color(MUTED))
            .on_hover_text(tr("Kluft, ARAM und Arena kommen von OP.GG. Für ARAM: Mayhem (und ohne Internet) zählen die Spiele, die LUMA selbst gesehen hat – von dir, Mit- und Gegenspielern und gesuchten Spielern."));
        if let Some(l) = &role_line {
            ui.label(rt(l.clone()).size(12.0).color(MUTED)).on_hover_text(tr(
                "Stufen gehen nach Platz in der Liste (etwa 5 % S+, 12 % S, 23 % A, 25 % B, 20 % C, 15 % D). Unter „Alle Rollen“ steht jeder Champion mit der Stufe seiner Hauptrolle.",
            ));
        }
        // Champions: gefiltert, meistgespielte (im gewählten Modus, sonst in allen) zuerst
        let q = ddragon::normalize(&self.meta.champ_search);
        let names: Vec<(i64, String)> = ddragon::with(|d| d.champions.values().map(|c| (c.key, c.name.clone())).collect());
        let finder = crate::find::Finder::new(&self.meta.champ_search, names.iter().map(|n| n.1.as_str()));
        let mut champs: Vec<(i64, String, u32, u32, Option<usize>)> = names
            .clone()
            .into_iter()
            .filter(|(_, n)| finder.hit(n).is_some())
            .filter(|(k, _)| role.is_none_or(|r| data.roles[r as usize].contains_key(k)))
            .map(|(k, n)| {
                if let Some(r) = role {
                    let (g, w) = data.roles[r as usize].get(&k).copied().unwrap_or((0, 0));
                    (k, n, g, w, data.role_tiers[r as usize].get(&k).copied())
                } else if lm == 0 {
                    // alle Modi: Spiele zusammen, Stufe aus dem Modus, in dem er am meisten gespielt wird
                    let (g, w) = data.counts[..MAIN].iter().filter_map(|m| m.get(&k)).fold((0, 0), |a, v| (a.0 + v.0, a.1 + v.1));
                    let main = (0..MAIN).max_by_key(|i| data.counts[*i].get(&k).map_or(0, |v| v.0)).filter(|i| data.counts[*i].contains_key(&k));
                    (k, n, g, w, main.and_then(|i| data.tiers[i].get(&k).copied()))
                } else {
                    let (g, w) = data.counts[lm - 1].get(&k).copied().unwrap_or((0, 0));
                    (k, n, g, w, data.tiers[lm - 1].get(&k).copied())
                }
            })
            .collect();
        // Sortierung nach Wahl
        let wr = |c: &(i64, String, u32, u32, Option<usize>)| if c.2 > 0 { c.3 as f32 / c.2 as f32 } else { -1.0 };
        match so {
            0 => champs.sort_by(|a, b| {
                a.4.unwrap_or(9).cmp(&b.4.unwrap_or(9)).then(wr(b).total_cmp(&wr(a))).then(b.2.cmp(&a.2)).then(a.1.cmp(&b.1))
            }),
            1 => champs.sort_by(|a, b| {
                (a.2 < SORT_MIN_GAMES).cmp(&(b.2 < SORT_MIN_GAMES)).then(wr(b).total_cmp(&wr(a))).then(b.2.cmp(&a.2)).then(a.1.cmp(&b.1))
            }),
            2 => champs.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(&b.1))),
            _ => champs.sort_by(|a, b| a.1.cmp(&b.1)),
        }
        if so == 0 {
            let head: Vec<usize> = champs.iter().take(20).map(|c| c.4.unwrap_or(9)).collect();
            self.drawn.champ_sorted = head.first().is_some_and(|t| *t < 9) && head.windows(2).all(|w| w[0] <= w[1]);
        }
        if enter {
            if let Some(c) = champs.first() {
                self.open_champ(c.0);
                return;
            }
        }
        let mut open = None;
        ui.add_space(12.0);
        if so == 0 {
            // wie eine Tier-Liste: je Stufe ein Abschnitt mit Bild-Raster, Siegquote darunter
            let mut idx = 0;
            for tier in (0..meta::TIERS.len()).map(Some).chain(std::iter::once(None)) {
                let members: Vec<&(i64, String, u32, u32, Option<usize>)> = champs.iter().filter(|c| c.4 == tier).collect();
                if members.is_empty() {
                    continue;
                }
                // Spanne nur, wenn jede Siegquote darin auf genug Spielen beruht
                let sure = members.iter().all(|c| c.2 >= SURE_GAMES);
                let rates: Vec<f32> = members.iter().filter(|_| sure).map(|c| c.3 as f32 * 100.0 / c.2 as f32).collect();
                let (lo, hi) = rates.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        match tier {
                            Some(t) => {
                                ui.label(RichText::new(format!("{}-{}", meta::TIERS[t], tr("Stufe"))).size(20.0).head().color(super::pages::TIER_COLORS[t]));
                                if !rates.is_empty() {
                                    let range = if (hi - lo).abs() < 0.05 { format!("{lo:.1}") } else { format!("{lo:.1}–{hi:.1}") };
                                    ui.label(rt(format!("({range} % Siegquote)")).size(12.5).color(MUTED));
                                }
                            }
                            None => {
                                ui.label(rt("Noch ohne Stufe").size(18.0).head().color(SUB));
                                ui.label(rt(if role.is_some() { "zu wenige Spiele in dieser Rolle" } else { "zu wenige Spiele in diesem Modus" }).size(12.5).color(MUTED));
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(rt(if members.len() == 1 { "1 Champion".to_string() } else { format!("{} Champions", members.len()) }).size(12.0).color(MUTED));
                        });
                    });
                    ui.add_space(6.0);
                    let w = ui.available_width();
                    ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
                        for (k, _, g, wins, t) in members {
                            let main = if lm == 1 && role.is_none() { data.main_role.get(k).copied() } else { None };
                            if self.champ_cell(ui, *k, *g, *wins, *t, main, idx) {
                                open = Some(*k);
                            }
                            idx += 1;
                        }
                    });
                });
                self.drawn.champ_tier_sections += 1;
                ui.add_space(10.0);
            }
        } else {
            ui.allocate_ui_with_layout(vec2(avail, 0.0), Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
                ui.set_width(avail);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for (i, (k, n, g, w, tier)) in champs.iter().enumerate() {
                    if self.champ_tile(ui, *k, n, *g, *w, *tier, i) {
                        open = Some(*k);
                    }
                }
            });
        }
        if champs.is_empty() {
            let msg = if role.is_some() && q.is_empty() { "Noch keine Spiele mit dieser Rolle – die Liste füllt sich mit jedem Kluft-Spiel." } else { "Kein Champion gefunden." };
            ui.label(rt(msg).color(MUTED));
        }
        if let Some(c) = open {
            self.open_champ(c);
        }
        // Woher die Zahlen kommen
        ui.add_space(18.0);
        section_title(ui, "So entsteht dein Build");
        self.build_sources(ui, s);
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
        // Liste nach Rolle gefiltert: auch den Build dieser Rolle zeigen
        self.meta.champ_lane = self.meta.champ_role.filter(|_| self.meta.champ_list_mode == 1);
        let lm = self.meta.champ_list_mode.min(N);
        self.meta.champ_mode = if lm > 0 { Some(lm - 1) } else { None };
    }

    /// Kompakte Zelle der Stufen-Ansicht: Bild, Name, Siegquote (die Stufe steht am Abschnitt).
    #[allow(clippy::too_many_arguments)]
    fn champ_cell(&mut self, ui: &mut Ui, champ: i64, games: u32, wins: u32, tier: Option<usize>, main_role: Option<u8>, idx: usize) -> bool {
        let name = ddragon::champion_name(champ);
        let wr = if games > 0 { wins as f32 * 100.0 / games as f32 } else { 0.0 };
        let t = self.appear_late(ui, ("champcell", champ), idx.min(40) as f64 * 0.008, 0.3);
        let (rect, resp) = ui.allocate_exact_size(vec2(70.0, 98.0), Sense::click());
        let mut tip = if games > 0 { format!("{name}\n{wr:.1} % {} · {}", tr("Siegquote"), tr(format!("{} Spiele", thousands(games as i64)))) } else { format!("{name}\n{}", tr("noch keine Spiele")) };
        if let Some(r) = main_role {
            tip += &format!("\n{}", tr(format!("Stufe in der Hauptrolle {}", tr(meta::ROLE_NAMES[r as usize % 5]))));
        }
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
        let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
        let r = rect;
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Center)));
        c.multiply_opacity(if games == 0 && tier.is_none() { t * 0.5 } else { t });
        if h > 0.01 {
            c.painter().rect_filled(r, CornerRadius::same(R), alpha(CARD2, (h * 255.0) as u8));
        }
        c.spacing_mut().item_spacing.y = 1.0;
        c.add_space(5.0);
        let initials: String = name.chars().filter(|x| x.is_alphabetic()).take(2).collect();
        self.icon(&mut c, &format!("champ_{champ}"), ddragon::champion_icon_url(champ), 50.0, &initials);
        c.add_space(3.0);
        c.add(egui::Label::new(RichText::new(name).size(11.0).color(SUB)).truncate());
        if games > 0 {
            c.label(RichText::new(format!("{wr:.1} %")).size(12.0).bold().color(wr_color_n(wr, games)));
        } else {
            c.label(RichText::new("–").size(12.0).color(MUTED));
        }
        if tier.is_some() {
            self.drawn.champ_tier_tags += 1;
        }
        self.drawn.champ_tiles += 1;
        resp.clicked()
    }

    #[allow(clippy::too_many_arguments)]
    fn champ_tile(&mut self, ui: &mut Ui, champ: i64, name: &str, games: u32, wins: u32, tier: Option<usize>, idx: usize) -> bool {
        let t = self.appear_late(ui, ("champtile", champ), idx.min(30) as f64 * 0.012, 0.3);
        let (rect, resp) = ui.allocate_exact_size(vec2(164.0, 52.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
        let r = rect;
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
        c.multiply_opacity(if games == 0 && tier.is_none() { t * 0.55 } else { t });
        c.painter().rect_filled(r, CornerRadius::same(R), lerp_color(CARD, CARD2, h));
        c.painter().rect_stroke(r, CornerRadius::same(R), Stroke::new(1.0, HAIRLINE), egui::StrokeKind::Inside);
        c.spacing_mut().item_spacing.x = 6.0;
        self.champ_icon(&mut c, champ, 40.0);
        c.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(name).size(13.0).bold().color(TEXT)).truncate());
            if games > 0 {
                let wr = wins as f32 * 100.0 / games as f32;
                ui.label(rt(format!("{:.0} % · {} Sp.", wr, short_count(games))).size(11.0).color(wr_color_n(wr, games)));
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
            // läuft gerade ein Sondermodus, dann dessen Build
            if cur >= MAIN {
                return cur;
            }
            (0..MAIN).max_by_key(|&i| (data.counts[i].get(&champ).map_or(0, |v| v.0), (i == cur) as u8)).unwrap_or(cur)
        });
        // Kluft: gewählte Rolle, sonst die Hauptrolle
        let lane = if mode == 0 { self.meta.champ_lane.or_else(|| data.main_role.get(&champ).copied()) } else { None };
        let mut back = false;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if btn(ui, rt("‹ Alle Champions").size(12.5), false).on_hover_text(tr("Zurück (Esc)")).clicked() {
                back = true;
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && ui.memory(|m| m.focused().is_none()) {
            back = true;
        }
        ui.add_space(10.0);
        // Kopf: Bild, Name, Klassen und Statistikstreifen des gewählten Modus
        let by_lane = self.meta.champ_lane.filter(|_| mode == 0).map(|r| r as usize % 5);
        let (g, w) = by_lane.map_or(&data.counts[mode], |r| &data.roles[r]).get(&champ).copied().unwrap_or((0, 0));
        let tier = by_lane.map_or(&data.tiers[mode], |r| &data.role_tiers[r]).get(&champ).copied();
        let t = self.appear(ui, ("champhead", champ), 0.0, 0.3);
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                let full = header_rect(ui, "chead", 16.0, 92.0).shrink(1.0);
                ui.painter().rect_filled(full, CornerRadius::same(R_CARD), CARD);
                // das Bild steht zwischen Name und Zahlen und läuft nach beiden Seiten aus
                self.splash(ui, full.with_max_x(full.right() - 400.0), champ, 270.0, 1.0);
                ui.horizontal(|ui| {
                    let ir = self.champ_icon(ui, champ, 92.0);
                    if let Some(tr_) = tier {
                        tier_badge_at(ui.painter(), Rect::from_center_size(ir.rect.right_bottom() - vec2(4.0, 4.0), vec2(26.0, 26.0)), tr_);
                    }
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(rt(ddragon::champion_name(champ)).size(34.0).head().color(TEXT));
                        if let Some(c) = &info {
                            let mut tags: Vec<String> = c.tags.iter().map(|x| tr(class_de(x))).collect();
                            if let Some(r) = data.main_role.get(&champ).filter(|_| mode == 0) {
                                tags.push(tr(format!("Hauptrolle {}", tr(meta::ROLE_NAMES[*r as usize % 5]))));
                            }
                            ui.label(RichText::new(tags.join(" · ")).size(12.5).color(MUTED));
                        }
                        ui.label(rt(format!("Build für {}", tr(MODE_SHORT[mode]))).size(12.5).color(SUB));
                    });
                    // Statistikstreifen wie bei metasrc: Stufe, Siegquote, Pickrate, Spiele
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let pick = if data.samples[mode] > 0 { g as f32 * 100.0 * meta::players(meta::MODES[mode].0) / data.samples[mode] as f32 } else { 0.0 };
                        let wr = if g > 0 { w as f32 * 100.0 / g as f32 } else { 0.0 };
                        let stats: [(&str, String, Color32); 4] = [
                            ("Spiele", short_count(g), TEXT),
                            ("Pickrate", if g > 0 { format!("{pick:.1} %") } else { "–".into() }, TEXT),
                            ("Siegquote", if g > 0 { format!("{wr:.1} %") } else { "–".into() }, if g > 0 { wr_color_n(wr, g) } else { MUTED }),
                            ("Stufe", tier.map_or("–".to_string(), |x| meta::TIERS[x].to_string()), tier.map_or(MUTED, |x| super::pages::TIER_COLORS[x])),
                        ];
                        for (label, val, col) in stats {
                            let (rect, _) = ui.allocate_exact_size(vec2(92.0, 58.0), Sense::hover());
                            ui.painter().text(pos2(rect.right(), rect.top() + 4.0), Align2::RIGHT_TOP, &val, head(26.0), col);
                            ui.painter().text(pos2(rect.right(), rect.bottom() - 4.0), Align2::RIGHT_BOTTOM, tr(label), FontId::proportional(12.0), MUTED);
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
        // oben die ständigen Modi, darunter flacher die Sondermodi
        let (row, _) = ui.allocate_exact_size(vec2(wfull, 84.0 + gap + 40.0), Sense::hover());
        for i in 0..N {
            let small = i >= MAIN;
            let x = row.left() + (i % MAIN) as f32 * (tw + gap);
            let rect = if small { Rect::from_min_size(pos2(x, row.top() + 84.0 + gap), vec2(tw, 40.0)) } else { Rect::from_min_size(pos2(x, row.top()), vec2(tw, 84.0)) };
            let resp = ui.interact(rect, egui::Id::new(("champmode", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
            let sel = ui.ctx().animate_bool_with_time(resp.id.with("s"), i == mode, 0.18);
            let p = ui.painter();
            let rect = lift(p, rect, R_CARD, hv * (1.0 - sel));
            p.rect_filled(rect, CornerRadius::same(R_CARD), lerp_color(SURFACE, CARD2, hv.max(sel)));
            p.rect_stroke(rect, CornerRadius::same(R_CARD), Stroke::new(1.0 + 0.5 * sel, lerp_color(HAIRLINE, ACCENT, sel)), egui::StrokeKind::Inside);
            let (mg, mw) = data.counts[i].get(&champ).copied().unwrap_or((0, 0));
            if small {
                let mid = rect.center().y;
                let name = p.text(pos2(rect.left() + 14.0, mid), Align2::LEFT_CENTER, tr(MODE_SHORT[i]), bold(13.0), lerp_color(SUB, TEXT, sel));
                let mut right = rect.right() - 12.0;
                if let Some(ti) = data.tiers[i].get(&champ) {
                    tier_badge_at(p, Rect::from_min_size(pos2(right - 22.0, mid - 11.0), vec2(22.0, 22.0)), *ti);
                    right -= 30.0;
                }
                if mg > 0 && right - name.right() > 62.0 {
                    let wr = mw as f32 * 100.0 / mg as f32;
                    p.text(pos2(right, mid), Align2::RIGHT_CENTER, format!("{wr:.1} %"), bold(13.0), wr_color_n(wr, mg));
                }
                self.drawn.champ_modes += 1;
                if resp.clicked() && i != mode {
                    new_mode = Some(i);
                }
                continue;
            }
            p.text(pos2(rect.left() + 14.0, rect.top() + 9.0), Align2::LEFT_TOP, tr(MODE_SHORT[i]), bold(13.0), lerp_color(SUB, TEXT, sel));
            if mg > 0 {
                let wr = mw as f32 * 100.0 / mg as f32;
                p.text(pos2(rect.left() + 14.0, rect.top() + 26.0), Align2::LEFT_TOP, format!("{wr:.1} %"), head(22.0), wr_color_n(wr, mg));
                p.text(pos2(rect.left() + 14.0, rect.bottom() - 8.0), Align2::LEFT_BOTTOM, if mg == 1 { tr("1 Spiel") } else { tr(format!("{} Spiele", thousands(mg as i64))) }, FontId::proportional(11.5), MUTED);
            } else {
                p.text(pos2(rect.left() + 14.0, rect.top() + 26.0), Align2::LEFT_TOP, "–", head(22.0), MUTED);
                p.text(pos2(rect.left() + 14.0, rect.bottom() - 8.0), Align2::LEFT_BOTTOM, tr("keine Spiele"), FontId::proportional(11.5), MUTED);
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
        let group = meta::MODES[mode].0;
        // Kluft: Build je Rolle, die auf dem Champion wirklich gespielt wird
        if mode == 0 {
            let total: u32 = data.roles.iter().filter_map(|m| m.get(&champ)).map(|v| v.0).sum();
            let mut lanes: Vec<(u8, u32)> = (0..5u8).filter_map(|r| data.roles[r as usize].get(&champ).map(|v| (r, v.0))).collect();
            lanes.sort_by(|a, b| b.1.cmp(&a.1));
            if lanes.len() >= 2 && total > 0 {
                let names: Vec<String> = lanes.iter().map(|(r, n)| format!("{} {:.0} %", tr(meta::ROLE_NAMES[*r as usize]), *n as f32 * 100.0 / total as f32)).collect();
                let cur = lanes.iter().position(|l| Some(l.0) == lane).unwrap_or(0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some(i) = tabs(ui, "champlane", &names, cur) {
                        self.meta.champ_lane = Some(lanes[i].0);
                    }
                });
                self.drawn.champ_lanes = lanes.len();
                ui.add_space(12.0);
            }
        }
        // Builds
        let plans = self.champ_plans(s, champ, mode, lane);
        if webbuilds::pending(champ, group, lane) {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(16.0).color(ACCENT_LIGHT));
                ui.label(rt("Builds werden von OP.GG geladen …").size(13.0).color(SUB));
            });
            ui.add_space(10.0);
        } else if webbuilds::unreachable(champ, group, lane) {
            ui.horizontal(|ui| {
                ui.label(rt("OP.GG ist gerade nicht erreichbar – LUMA zeigt, was es selbst gesammelt hat.").size(13.0).color(SUB));
                if btn(ui, rt("Nochmal versuchen").size(12.5), false).clicked() {
                    webbuilds::retry();
                }
            });
            ui.add_space(10.0);
        }
        if plans.is_empty() {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(rt(format!("Noch keine Spiele mit {} in diesem Modus.", ddragon::champion_name(champ))).size(15.0).color(TEXT));
                ui.label(rt("Die Builds füllen sich mit jedem Spiel – auch mit den Spielen deiner Mitspieler und gesuchter Spieler.").size(12.5).color(MUTED));
            });
        } else {
            let total: f64 = plans[0].styles.iter().map(|o| o.games).sum();
            // keine Spiele in diesem Modus: sagen, woher der Build stammt
            if plans[0].data_group != group && !webbuilds::pending(champ, group, lane) {
                self.drawn.champ_borrowed = true;
                let from = meta::MODES.iter().position(|m| m.0 == plans[0].data_group).map_or(String::new(), |i| tr(MODE_SHORT[i]));
                Frame::NONE.fill(CARD).stroke(Stroke::new(1.0, TEAL)).corner_radius(R).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(rt(format!("Noch keine Spiele mit {} in {} – der Build unten stammt aus {}.", ddragon::champion_name(champ), tr(MODE_SHORT[mode]), from)).size(13.0).bold().color(TEXT));
                    ui.label(rt(if mode >= MAIN { "Für diesen Champion gibt es in diesem Modus keine Daten – vielleicht ist er dort nicht spielbar." } else { "LUMA lädt ab 3.4.1 ganze Spiele aller Modi aus den Verläufen der Spieler, die es sieht. Sobald Spiele in diesem Modus da sind, stehen hier eigene Zahlen und Builds." }).size(12.0).color(SUB));
                });
                ui.add_space(10.0);
            }
            section_title(ui, "Meta-Build");
            self.build_card(ui, champ, &plans[0], true, None, 0);
            ui.add_space(14.0);
            section_title(ui, "Off-Meta-Builds");
            if plans.len() == 1 && plans[0].web {
                ui.label(rt("Fast alle spielen diesen Champion hier im selben Stil – andere Zusammenstellungen stehen darunter.").size(12.5).color(MUTED));
            } else if plans.len() == 1 {
                ui.label(rt("Keine Off-Meta-Builds mit genug Spielen in diesem Modus (mind. 3 Spiele und 8 % der Builds).").size(12.5).color(MUTED));
            }
            for (k, p) in plans.iter().enumerate().skip(1) {
                let share = p.styles.iter().find(|o| Some(o.style) == p.style).map(|o| if total > 0.0 { o.games * 100.0 / total } else { 0.0 });
                self.build_card(ui, champ, p, false, share.filter(|s| *s > 0.0), k);
                ui.add_space(10.0);
            }
            if !plans[0].variants.is_empty() {
                ui.add_space(6.0);
                section_title(ui, "Weitere beliebte Builds");
                self.variant_list(ui, champ, &plans[0]);
            }
        }
        // ARAM: Mayhem: die besten Augmente
        if matches!(group, "KIWI" | "KIWIC") {
            let augs = self.aug_data(&s.db, champ);
            if !augs.0.is_empty() {
                ui.add_space(12.0);
                section_title(ui, "Beste Augmente");
                let mut to_aug = false;
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // feste Reihen (die Chips haben feste Breite und brechen sonst nicht um)
                    let per_row = (((ui.available_width() + 8.0) / 184.0).floor() as usize).max(1);
                    for row in augs.0.iter().take(8).collect::<Vec<_>>().chunks(per_row) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for p in row {
                                self.augment_chip(ui, p);
                            }
                        });
                    }
                    ui.add_space(6.0);
                    to_aug = btn(ui, rt("Alle Augmente ›").size(12.5), false).clicked();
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
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                row(ui, 30.0, |ui| {
                    let (tag, col) = if meta_build { ("Meta", GOLD) } else { ("Off-Meta", TEAL) };
                    let g = ui.painter().layout_no_wrap(tr(tag), bold(12.0), INK);
                    let (r, _) = ui.allocate_exact_size(g.size() + vec2(14.0, 4.0), Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(5), col);
                    ui.painter().galley(r.min + vec2(7.0, 2.0), g, INK);
                    ui.label(rt(st.map_or("Build", |s| s.label())).size(18.0).head().color(TEXT));
                    if let Some(s) = st {
                        ui.label(rt(s.hint()).size(12.0).color(MUTED));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if in_use {
                            ui.label(rt("Im Spiel genutzt").size(12.0).color(GOOD));
                        } else if btn(ui, rt("Im Spiel nutzen").size(12.5), false).clicked() {
                            use_it = true;
                        }
                    });
                });
                let games = opt.as_ref().map_or(plan.games as f64, |o| o.games);
                let wr = opt.as_ref().map(|o| o.winrate() as f32);
                if games > 0.0 {
                    let mut line = String::new();
                    if let Some(w) = wr {
                        line += &format!("{w:.1} % {} · ", tr("Siegquote"));
                    }
                    line += &tr(format!("≈ {} Spiele", thousands(games.round() as i64)));
                    if let Some(sh) = share {
                        line += &format!(" · {sh:.0} % {}", tr("der Builds"));
                    }
                    ui.label(RichText::new(line).size(12.5).color(wr.map_or(SUB, wr_color)));
                } else {
                    ui.label(rt("Am häufigsten gespielt – Siegquoten nennt OP.GG für diesen Modus nicht").size(12.5).color(SUB));
                }
                ui.label(rt(format!("Items: {}", tr(&plan.source))).size(11.0).color(MUTED));
                ui.add_space(8.0);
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
                // auf breiten Fenstern steht er rechts in derselben Reihe
                let wide = ui.available_width() >= 900.0;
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
                                ui.label(rt(glyphs::ic::CARET_RIGHT).size(13.0).color(MUTED));
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let r = self.stat_item(ui, p.id, 42.0, p.games, p.winrate());
                                step_number(ui.painter(), r.rect, i + 1);
                                item_rate(ui, p, 11.0);
                            });
                        }
                    });
                    if let Some(b) = &plan.boots {
                        item_group(ui, "Stiefel", |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                self.stat_item(ui, b.id, 42.0, b.games, b.winrate());
                                item_rate(ui, b, 11.0);
                            });
                        });
                    }
                    if !plan.situational.is_empty() {
                        item_group(ui, "Situativ", |ui| {
                            for p in &plan.situational {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    self.stat_item(ui, p.id, 34.0, p.games, p.winrate());
                                    item_rate(ui, p, 10.5);
                                });
                            }
                        });
                    }
                    if !plan.prism.is_empty() {
                        item_group(ui, "Prismatisch", |ui| {
                            for p in &plan.prism {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    self.stat_item(ui, p.id, 34.0, p.games, p.winrate());
                                    item_rate(ui, p, 10.5);
                                });
                            }
                        });
                    }
                    if wide && full.len() >= 4 {
                        item_group(ui, "Kompletter Build", |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for id in &full {
                                self.item_icon(ui, *id, 34.0);
                            }
                        });
                    }
                });
                if full.len() >= 4 && !wide {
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
                if meta_build && plan.web {
                    self.web_runes(ui, champ, plan);
                }
            });
        });
        if use_it {
            let key = if meta_build { None } else { st.map(|s| s.key().to_string()) };
            self.choose_style(champ, key);
        }
    }

    /// Runen und Reihenfolge der Fähigkeiten zum Build, laut OP.GG.
    fn web_runes(&mut self, ui: &mut Ui, champ: i64, plan: &ItemPlan) {
        let Some(w) = webbuilds::build(champ, &plan.group, plan.role) else { return };
        if w.runes.is_empty() && w.skills.is_empty() {
            return;
        }
        ui.add_space(10.0);
        rule(ui);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(24.0, 10.0);
            for (i, r) in w.runes.iter().take(2).enumerate() {
                let wr = r.win as f32 * 100.0 / r.play.max(1) as f32;
                item_group(ui, if i == 0 { "Runen" } else { "Runen, zweite Wahl" }, |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (k, id) in r.perks.iter().take(6).enumerate() {
                        self.rune_icon(ui, *id, if k == 0 { 34.0 } else { 26.0 }).on_hover_text(tr(ddragon::rune_name(*id)));
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("{wr:.1} %")).size(12.5).color(wr_color(wr))).on_hover_text(tr(format!("{} Spiele", thousands(r.play as i64))));
                });
                self.drawn.champ_runes += 1;
            }
            if !w.skills.is_empty() {
                item_group(ui, "Fähigkeiten ausbauen", |ui| {
                    for (i, k) in w.skills.iter().enumerate() {
                        if i > 0 {
                            ui.label(rt(glyphs::ic::CARET_RIGHT).size(13.0).color(MUTED));
                        }
                        let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                        ui.painter().rect_filled(r, CornerRadius::same(6), if i == 0 { ACCENT } else { CARD2 });
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, k, bold(13.5), if i == 0 { ON_ACCENT } else { TEXT });
                    }
                });
            }
        });
    }

    /// Andere Kern-Builds: je Zeile drei Items in Kaufreihenfolge, Siegquote, Spiele, Anteil.
    fn variant_list(&mut self, ui: &mut Ui, champ: i64, plan: &ItemPlan) {
        let t = self.appear(ui, ("champvariants", champ), 0.1, 0.3);
        let all: u32 = plan.variants.iter().map(|v| v.play).max().unwrap_or(0);
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                for (i, v) in plan.variants.iter().enumerate() {
                    if i > 0 {
                        rule(ui);
                    }
                    self.drawn.champ_variants += 1;
                    row(ui, 42.0, |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (k, id) in v.ids.iter().enumerate() {
                            if k > 0 {
                                ui.label(rt(glyphs::ic::CARET_RIGHT).size(12.0).color(MUTED));
                            }
                            self.item_icon(ui, *id, 34.0);
                        }
                        ui.add_space(8.0);
                        let names: Vec<String> = v.ids.iter().map(|id| ddragon::item_name(*id)).collect();
                        let numbers = if v.play > 0 { 220.0 } else { 0.0 };
                        let w = (ui.available_width() - numbers).max(40.0);
                        ui.allocate_ui_with_layout(vec2(w, 34.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_width(w);
                            ui.add(egui::Label::new(RichText::new(names.join(" · ")).size(12.5).color(SUB)).truncate());
                        });
                        if v.play > 0 {
                            let wr = v.win as f32 * 100.0 / v.play as f32;
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (bar, _) = ui.allocate_exact_size(vec2(60.0, 5.0), Sense::hover());
                                ui.painter().rect_filled(bar, CornerRadius::same(2), CARD2);
                                ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * v.play as f32 / all.max(1) as f32), CornerRadius::same(2), ACCENT_LIGHT);
                                ui.label(rt(format!("{} Spiele", thousands(v.play as i64))).size(12.0).color(MUTED));
                                ui.label(RichText::new(format!("{wr:.1} %")).size(14.0).bold().color(wr_color(wr)));
                            });
                        }
                    });
                }
            });
        });
    }

    /// Item-Bild mit Name, Siegquote und Spielen beim Überfahren.
    fn stat_item(&mut self, ui: &mut Ui, id: i64, size: f32, games: f64, wr: f64) -> egui::Response {
        let r = self.icon(ui, &format!("item_{id}"), Some(ddragon::item_icon_url(id)), size, "");
        if games <= 0.0 {
            return r.on_hover_text(ddragon::item_name(id));
        }
        r.on_hover_text(format!("{}\n{wr:.0} % {} · {}", ddragon::item_name(id), tr("Siegquote"), tr(format!("≈ {} Spiele", thousands(games.round() as i64)))))
    }
}

/// Siegquote unter einem Item (nichts, wenn es keine Zahlen gibt).
fn item_rate(ui: &mut Ui, p: &crate::builds::ItemPick, size: f32) {
    if p.games > 0.0 {
        ui.label(rt(format!("{:.0} %", p.winrate())).size(size).color(wr_color_n(p.winrate() as f32, p.games as u32)));
    }
}

/// Beschriftete Item-Gruppe (Start, Kern-Build, Stiefel, Situativ).
fn item_group(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(rt(label).size(11.0).bold().color(MUTED));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            add(ui);
        });
    });
}

/// Stufen-Plakette (S, A, …) in der Stufenfarbe.
fn tier_badge_at(p: &egui::Painter, rect: Rect, tier: usize) {
    let tier = tier.min(meta::TIERS.len() - 1);
    let col = super::pages::TIER_COLORS[tier];
    p.rect_filled(rect, CornerRadius::same(5), col);
    p.text(rect.center(), Align2::CENTER_CENTER, meta::TIERS[tier], bold(rect.height() * if meta::TIERS[tier].len() > 1 { 0.54 } else { 0.64 }), INK);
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
