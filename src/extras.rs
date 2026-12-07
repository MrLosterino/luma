//! Zusammenfassung des letzten Spiels, „Kennst du schon“ (Spieler aus deinen letzten
//! Spielen) und die Form (gleitende Siegquote, letzte 20 Ergebnisse).

use super::*;
use crate::stats::GameRow;

/// Fenster der Formkurve: jeder Punkt ist die Siegquote der 10 Spiele davor (wie die alte LUMA).
pub const FORM_WINDOW: usize = 10;
/// So viele Ergebnisse zeigt „Letzte 20“.
pub const LAST_RESULTS: usize = 20;

/// Wie oft ein Spieler in deinen letzten Spielen mit dir oder gegen dich war (Siege = deine Siege).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Known {
    pub with: u32,
    pub with_wins: u32,
    pub against: u32,
    pub against_wins: u32,
}

impl Known {
    /// Kurz für die Spielerzeile: „3× mit dir“, „2× gegen dich“ oder beides.
    pub fn short(&self) -> String {
        match (self.with, self.against) {
            (w, 0) => tr(format!("{w}× mit dir")),
            (0, a) => tr(format!("{a}× gegen dich")),
            (w, a) => tr(format!("{w}× mit, {a}× gegen dich")),
        }
    }
    /// Ausführlich für den Hinweis beim Überfahren.
    pub fn long(&self) -> String {
        let mut parts = Vec::new();
        if self.with > 0 {
            parts.push(tr(format!("{}× in deinem Team ({} davon gewonnen)", self.with, self.with_wins)));
        }
        if self.against > 0 {
            parts.push(tr(format!("{}× gegen dich ({} davon hast du gewonnen)", self.against, self.against_wins)));
        }
        format!("{}\n{}", tr("Kennst du schon – aus deinen letzten Spielen:"), parts.join("\n"))
    }
}

/// Spieler aus deinen geladenen ganzen Spielen (nach puuid).
pub fn known_players(s: &Shared) -> HashMap<String, Known> {
    let mut out: HashMap<String, Known> = HashMap::new();
    let Some(StatsState::Ready(me)) = s.stats.get(&s.me_puuid) else { return out };
    for g in me.counted().take(monitor::PROFILE_DETAIL_GAMES) {
        let Some(GameState::Ready(d)) = s.games.get(&g.game_id) else { continue };
        let Some(mine) = d.teams.iter().find(|t| t.players.iter().any(|x| x.puuid == me.puuid)) else { continue };
        for t in &d.teams {
            let same = t.team_id == mine.team_id;
            for x in &t.players {
                if x.puuid.is_empty() || x.puuid == me.puuid {
                    continue;
                }
                let k = out.entry(x.puuid.clone()).or_default();
                if same {
                    k.with += 1;
                    k.with_wins += mine.win as u32;
                } else {
                    k.against += 1;
                    k.against_wins += mine.win as u32;
                }
            }
        }
    }
    out
}

/// LP-Änderung durch ein Solo/Duo-Spiel aus dem eigenen LP-Verlauf: letzter Punkt vor dem
/// Spiel und erster Punkt danach (höchstens 3 h nach dem Ende, sonst unbekannt).
fn lp_change(p: &PlayerStats, g: &GameRow) -> Option<i64> {
    if g.queue_id != 420 {
        return None;
    }
    let end = g.created_ms + g.duration_s * 1000;
    let before = p.lp_history.iter().filter(|x| x.t_ms <= g.created_ms).max_by_key(|x| x.t_ms)?;
    let after = p.lp_history.iter().filter(|x| x.t_ms >= end && x.t_ms <= end + 3 * 3_600_000).min_by_key(|x| x.t_ms)?;
    Some(after.score() - before.score())
}

fn ago(ms: i64) -> String {
    let min = (crate::history::now_ms() - ms).max(0) / 60_000;
    if min < 60 {
        tr(format!("vor {min} Min"))
    } else if min < 48 * 60 {
        tr(format!("vor {} Std", min / 60))
    } else {
        tr(format!("vor {} Tagen", min / 1440))
    }
}

/// Wert mit Vergleich zum eigenen Schnitt: groß der Wert, klein „Ø x ▲/▼“.
fn compare_col(ui: &mut Ui, icon: super::Icon, big: &str, label: &str, value: f32, avg: Option<f32>, w: f32) -> Option<bool> {
    let better = avg.filter(|a| *a > 0.0).map(|a| value >= a);
    ui.allocate_ui_with_layout(vec2(w, 50.0), Layout::top_down(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let col = match better {
            Some(true) => GOOD,
            Some(false) => LOSS,
            None => TEXT,
        };
        ui.label(rt(big).size(18.0).strong().color(col));
        let r = ui.label(rt(label).size(11.0).color(SUB)).rect;
        super::glyphs::draw(ui.painter(), pos2(r.left() - 8.0, r.center().y), 11.0, icon, alpha(col, 200), 0.0);
        if let Some(a) = avg.filter(|a| *a > 0.0) {
            let arrow = if value >= a { "▲" } else { "▼" };
            ui.label(rt(format!("Ø {} {arrow}", fmt_num(a))).size(10.5).color(MUTED));
        }
    });
    better
}

fn fmt_num(v: f32) -> String {
    if v >= 100.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

impl App {
    /// „Letztes Spiel“: Ergebnis, KDA, CS, Schaden und Gold je Minute im Vergleich zu deinem
    /// Schnitt der anderen letzten Spiele, dazu die LP (Solo/Duo).
    pub(super) fn last_game_card(&mut self, ui: &mut Ui, p: &PlayerStats) -> bool {
        let Some(g) = p.counted().max_by_key(|g| g.created_ms).cloned() else { return false };
        let others: Vec<&GameRow> = p.counted().filter(|x| x.game_id != g.game_id).take(30).collect();
        let avg = |f: &dyn Fn(&GameRow) -> f32| (!others.is_empty()).then(|| others.iter().map(|x| f(x)).sum::<f32>() / others.len() as f32);
        let kda_avg = avg(&|x| x.kda());
        let cs_avg = avg(&|x| x.cs_per_min());
        let dmg_avg = avg(&|x| x.dmg_per_min());
        let gold_avg = avg(&|x| x.gold_per_min());
        let lp = lp_change(p, &g);
        self.drawn.last_game_card = true;
        let t = self.appear(ui, ("lastgame", p.puuid.clone(), g.game_id), 0.0, 0.4);
        let col = if g.win { WIN } else { LOSS };
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            ui.add_space((1.0 - t) * 12.0);
            let bg = ui.painter().add(egui::Shape::Noop);
            let resp = card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut better = 0;
                let mut compared = 0;
                ui.horizontal(|ui| {
                    let icon = self.champ_icon(ui, g.champion, 56.0);
                    ui.painter().rect_stroke(icon.rect, CornerRadius::same(11), Stroke::new(2.0, col), egui::StrokeKind::Outside);
                    ui.add_space(6.0);
                    ui.allocate_ui_with_layout(vec2(190.0, 58.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(rt(format!("{} · {}", tr("LETZTES SPIEL"), ago(g.created_ms + g.duration_s * 1000))).size(11.0).strong().color(MUTED));
                        ui.label(rt(if g.win { "Sieg" } else { "Niederlage" }).size(21.0).strong().color(col));
                        ui.add(egui::Label::new(rt(format!("{} · {} · {} Min", ddragon::champion_name(g.champion), stats::queue_name(g.queue_id, &g.mode), g.duration_s / 60)).size(11.5).color(SUB)).truncate());
                    });
                    // Werte zählen beim Erscheinen hoch
                    let cs_v = self.count(ui, ("lg-cs", g.game_id), g.cs_per_min());
                    let dmg_v = self.count(ui, ("lg-dmg", g.game_id), g.dmg_per_min());
                    let gold_v = self.count(ui, ("lg-gold", g.game_id), g.gold_per_min());
                    self.drawn.stat_icons += 4;
                    let mut add = |b: Option<bool>| {
                        if let Some(b) = b {
                            compared += 1;
                            better += b as usize;
                        }
                    };
                    add(compare_col(ui, super::Icon::Sword, &format!("{}/{}/{}", g.kills, g.deaths, g.assists), &format!("KDA {:.2}", g.kda()), g.kda(), kda_avg, 84.0));
                    add(compare_col(ui, super::Icon::Minion, &format!("{cs_v:.1}"), "CS/Min", g.cs_per_min(), cs_avg, 62.0));
                    add(compare_col(ui, super::Icon::Bolt, &format!("{dmg_v:.0}"), "Schaden/Min", g.dmg_per_min(), dmg_avg, 78.0));
                    add(compare_col(ui, super::Icon::Coin, &format!("{gold_v:.0}"), "Gold/Min", g.gold_per_min(), gold_avg, 66.0));
                    if let Some(lp) = lp {
                        let c = if lp > 0 { GOOD } else if lp < 0 { LOSS } else { SUB };
                        stat_col(ui, &format!("{lp:+} LP"), "Solo/Duo", c, 72.0);
                    }
                });
                if compared > 0 {
                    ui.add_space(6.0);
                    let (txt, c) = if better * 2 > compared {
                        (tr(format!("Besser als dein Schnitt in {better} von {compared} Werten – weiter so!")), GOOD)
                    } else if better * 2 == compared {
                        (tr(format!("Wie dein Schnitt: {better} von {compared} Werten besser.")), SUB)
                    } else {
                        (tr(format!("Unter deinem Schnitt in {} von {compared} Werten.", compared - better)), GOLD)
                    };
                    ui.label(rt(txt).size(12.0).color(c));
                }
            });
            // Farbschein von links in der Farbe des Ergebnisses
            let r = resp.response.rect;
            let mut m = egui::Mesh::default();
            let (l, rc) = (alpha(col, 34), alpha(col, 0));
            let mid = pos2(r.left() + r.width() * 0.45, r.bottom());
            for (pos, c) in [(r.left_top(), l), (pos2(mid.x, r.top()), rc), (mid, rc), (r.left_bottom(), l)] {
                m.vertices.push(egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color: c });
            }
            m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
            ui.painter().set(bg, egui::Shape::mesh(m));
        });
        ui.add_space(10.0);
        true
    }

    /// Formkurve (gleitende Siegquote über 10 Spiele) und die letzten 20 Ergebnisse.
    pub(super) fn form_section(&mut self, ui: &mut Ui, p: &PlayerStats, order: usize) {
        let id = p.puuid.clone();
        // älteste zuerst
        let mut games: Vec<GameRow> = p.counted().cloned().collect();
        games.sort_by_key(|g| g.created_ms);
        if games.is_empty() {
            return;
        }
        let n = games.len();
        let total_wr = games.iter().filter(|g| g.win).count() as f32 * 100.0 / n as f32;
        let last = &games[n.saturating_sub(FORM_WINDOW)..];
        let form = last.iter().filter(|g| g.win).count() as f32 * 100.0 / last.len() as f32;
        let curve: Vec<f32> = (FORM_WINDOW.min(n)..=n)
            .map(|end| {
                let w = &games[end.saturating_sub(FORM_WINDOW)..end];
                w.iter().filter(|g| g.win).count() as f32 * 100.0 / w.len().max(1) as f32
            })
            .collect();
        self.drawn.form_section = true;
        self.psection(ui, format!("form-{id}"), order, "Form", None, |me, ui| {
            let d = form - total_wr;
            ui.horizontal(|ui| {
                ui.label(rt(format!("{} {}: {form:.0}%", tr("Letzte"), last.len())).size(13.0).strong().color(wr_color(form)));
                let (arrow, c) = if d >= 0.0 { ("▲", GOOD) } else { ("▼", LOSS) };
                ui.label(rt(format!("{arrow} {:+.0} {}", d, tr("Pkt. vs. Schnitt"))).size(12.0).color(c));
            });
            ui.label(rt(format!("{} {FORM_WINDOW} {}", tr("Jeder Punkt = Siegquote der"), tr("Spiele davor · gestrichelt = 50 %"))).size(11.0).color(MUTED));
            ui.add_space(4.0);
            let t = me.appear(ui, ("formcurve", id.clone()), 0.2, 1.0);
            form_chart(ui, &curve, 92.0, t);
            ui.add_space(8.0);
            ui.label(rt(format!("{} {}", tr("LETZTE"), LAST_RESULTS.min(n))).size(11.0).strong().color(MUTED));
            ui.add_space(2.0);
            let recent: Vec<GameRow> = games[n.saturating_sub(LAST_RESULTS)..].to_vec();
            let t2 = me.appear(ui, ("formgrid", id.clone()), 0.3, 0.6);
            results_grid(ui, &recent, t2);
        });
    }
}

/// Linie mit Fläche, 0–100 %, gestrichelte 50-%-Linie, wächst von links mit `t`.
fn form_chart(ui: &mut Ui, pts: &[f32], h: f32, t: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let p = ui.painter().with_clip_rect(rect.expand(4.0));
    let plot = rect.shrink2(vec2(2.0, 6.0));
    let y = |v: f32| plot.bottom() - v.clamp(0.0, 100.0) / 100.0 * plot.height();
    for v in [0.0, 100.0] {
        p.line_segment([pos2(plot.left(), y(v)), pos2(plot.right(), y(v))], Stroke::new(1.0, alpha(BORDER, 70)));
    }
    // gestrichelt: 50 %
    let mut x = plot.left();
    while x < plot.right() {
        p.line_segment([pos2(x, y(50.0)), pos2((x + 5.0).min(plot.right()), y(50.0))], Stroke::new(1.0, alpha(MUTED, 140)));
        x += 9.0;
    }
    if pts.len() < 2 {
        return;
    }
    let shown = ((pts.len() as f32 - 1.0) * t).max(1.0);
    let step = plot.width() / (pts.len() - 1) as f32;
    let mut line: Vec<egui::Pos2> = Vec::new();
    for (i, v) in pts.iter().enumerate() {
        if i as f32 > shown {
            break;
        }
        line.push(pos2(plot.left() + i as f32 * step, y(*v)));
    }
    let col = WIN;
    let mut mesh = egui::Mesh::default();
    for w in line.windows(2) {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(w[0], alpha(col, 60));
        mesh.colored_vertex(w[1], alpha(col, 60));
        mesh.colored_vertex(pos2(w[1].x, plot.bottom()), alpha(col, 0));
        mesh.colored_vertex(pos2(w[0].x, plot.bottom()), alpha(col, 0));
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    p.add(egui::Shape::mesh(mesh));
    p.add(egui::Shape::line(line.clone(), Stroke::new(2.2, col)));
    if t >= 1.0 {
        let end = *line.last().unwrap();
        let v = *pts.last().unwrap();
        p.circle_filled(end, 3.8, col);
        let anchor = if end.y < plot.top() + 16.0 { Align2::RIGHT_TOP } else { Align2::RIGHT_BOTTOM };
        let off = if end.y < plot.top() + 16.0 { vec2(-6.0, 4.0) } else { vec2(-6.0, -4.0) };
        p.text(end + off, anchor, format!("{v:.0} %"), FontId::proportional(11.5), TEXT);
    }
}

/// Kästchen S/N, älteste links oben, neueste rechts unten (10 je Reihe).
fn results_grid(ui: &mut Ui, games: &[GameRow], t: f32) {
    let per_row = 10usize;
    let gap = 4.0;
    let size = ((ui.available_width() - gap * (per_row as f32 - 1.0)) / per_row as f32).clamp(14.0, 30.0);
    let rows = games.len().div_ceil(per_row);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows as f32 * (size + gap)), Sense::hover());
    let win_l = tr("S");
    let loss_l = tr("N");
    for (i, g) in games.iter().enumerate() {
        let k = (t * games.len() as f32 * 1.6 - i as f32).clamp(0.0, 1.0);
        if k <= 0.0 {
            continue;
        }
        let (r, c) = (i / per_row, i % per_row);
        let cell = Rect::from_min_size(pos2(rect.left() + c as f32 * (size + gap), rect.top() + r as f32 * (size + gap)), vec2(size, size));
        let cell = Rect::from_center_size(cell.center(), cell.size() * (0.6 + 0.4 * k));
        let col = if g.win { WIN } else { LOSS };
        ui.painter().rect_filled(cell, CornerRadius::same(5), alpha(col, (200.0 * k) as u8));
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, if g.win { &win_l } else { &loss_l }, FontId::proportional(size * 0.42), Color32::WHITE.gamma_multiply(k));
        let resp = ui.interact(cell, ui.id().with(("res", g.game_id)), Sense::hover());
        resp.on_hover_text(tr(format!(
            "{} · {} · {}/{}/{} · {}",
            ddragon::champion_name(g.champion),
            if g.win { "Sieg" } else { "Niederlage" },
            g.kills,
            g.deaths,
            g.assists,
            stats::queue_name(g.queue_id, &g.mode)
        )));
    }
}
