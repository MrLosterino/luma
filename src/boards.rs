//! Diagramme und Tabellen (Bibliotheken egui_plot und egui_extras): Rang-Verlauf und Form
//! zum Überfahren und Verschieben, Tabellen mit Sortierung per Klick auf die Spalte.

use super::*;
use crate::meta;
use crate::stats::LpPoint;
use egui_extras::{Column, TableBuilder, TableRow};
use egui_plot::{GridInput, GridMark, HLine, Line, LineStyle, Plot, PlotPoints, Points, VLine};

const DAY_MS: f64 = 86_400_000.0;
const ROW_H: f32 = 44.0;

// ---------------------------------------------------------------- Diagramme ----

/// Nächster Messpunkt zum Mauszeiger.
fn nearest(xs: &[f64], x: f64) -> usize {
    (0..xs.len()).min_by(|a, b| (xs[*a] - x).abs().total_cmp(&(xs[*b] - x).abs())).unwrap_or(0)
}

/// Anfang der Linie bis zum Anteil `t`; das letzte Stück endet genau auf der Strecke.
fn partial(xs: &[f64], ys: &[f64], t: f32) -> Vec<[f64; 2]> {
    let at = ((xs.len() - 1) as f64 * t.clamp(0.0, 1.0) as f64).max(0.001);
    let i = (at.floor() as usize).min(xs.len() - 2);
    let f = at - i as f64;
    let mut out: Vec<[f64; 2]> = (0..=i).map(|k| [xs[k], ys[k]]).collect();
    out.push([xs[i] + (xs[i + 1] - xs[i]) * f, ys[i] + (ys[i + 1] - ys[i]) * f]);
    out
}

/// LP-Verlauf über die Zeit. `axes` = großes Diagramm mit Rängen, Datum, Verschieben (ziehen)
/// und Vergrößern (Strg + Mausrad); sonst die kleine Vorschau. `t` 0..1 zeichnet die Linie auf.
pub(super) fn lp_plot(ui: &mut Ui, key: &str, pts: &[LpPoint], h: f32, axes: bool, t: f32, off: i32) {
    if pts.len() < 2 {
        return;
    }
    let xs: Vec<f64> = pts.iter().map(|p| (p.t_ms as f64 + off as f64 * 60_000.0) / DAY_MS).collect();
    let ys: Vec<f64> = pts.iter().map(|p| p.score() as f64).collect();
    let (mn, mx) = ys.iter().fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
    let lo = ((mn - 15.0) / 100.0).floor() * 100.0;
    let hi = (((mx + 15.0) / 100.0).ceil() * 100.0).max(lo + 100.0);
    let last = pts.last().unwrap();
    let col = rgb(stats::tier_color(&last.tier));
    let line = partial(&xs, &ys, t);
    let end = line[line.len() - 1];
    let wide = hi - lo > 800.0;
    let mut plot = Plot::new(("lp_plot", key))
        .height(h)
        .show_x(false)
        .show_y(false)
        .show_background(false)
        .show_axes(axes)
        .show_grid(axes)
        .grid_color(BORDER)
        .cursor_color(Color32::TRANSPARENT)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .allow_zoom([axes, false])
        .allow_drag([axes, false])
        .allow_axis_zoom_drag(false)
        .set_margin_fraction(vec2(0.015, 0.04))
        .include_x(xs[0])
        .include_x(xs[xs.len() - 1])
        .include_y(lo)
        .include_y(hi)
        .y_axis_min_width(96.0)
        .label_formatter(|_| None)
        .y_grid_spacer(move |g: GridInput| {
            let mut out = Vec::new();
            let mut v = (g.bounds.0 / 100.0).ceil() as i64 * 100;
            while (v as f64) <= g.bounds.1 {
                if !wide || v % 400 == 0 {
                    out.push(GridMark { value: v as f64, step_size: if v % 400 == 0 { 400.0 } else { 100.0 } });
                }
                v += 100;
            }
            out
        })
        .x_grid_spacer(|g: GridInput| {
            let step = ((g.bounds.1 - g.bounds.0) / 8.0).ceil().max(1.0);
            let mut v = (g.bounds.0 / step).ceil() * step;
            let mut out = Vec::new();
            while v <= g.bounds.1 {
                out.push(GridMark { value: v, step_size: step });
                v += step;
            }
            out
        })
        .x_axis_formatter(|m, _| profile::date_short(m.value as i64))
        .y_axis_formatter(|m, _| {
            let (tier, div, _) = crate::history::from_score(m.value as i64);
            tr(profile::tier_full(&tier, &div))
        });
    if !axes {
        plot = plot.sense(Sense::hover());
    }
    let (xs2, ys2) = (xs.clone(), ys.clone());
    let res = plot.show(ui, move |pu| {
        pu.line(Line::new("LP", PlotPoints::from(line)).color(col).width(2.4).fill(lo as f32).fill_alpha(0.09).allow_hover(false));
        pu.points(Points::new("jetzt", PlotPoints::from(vec![end])).color(col).radius(4.0).allow_hover(false));
        let i = pu.response().hovered().then(|| pu.pointer_coordinate()).flatten().map(|p| nearest(&xs2, p.x));
        if let Some(i) = i {
            pu.vline(VLine::new("zeiger", xs2[i]).color(MUTED).width(1.0).allow_hover(false));
            pu.points(Points::new("punkt", PlotPoints::from(vec![[xs2[i], ys2[i]]])).color(TEXT).radius(5.0).allow_hover(false));
        }
        i
    });
    if let Some(i) = res.inner {
        let x = &pts[i];
        let (day, hour) = profile::local_day_hour(x.t_ms, off);
        let delta = if i > 0 { x.score() - pts[i - 1].score() } else { 0 };
        let d = if i == 0 { String::new() } else { format!(" ({delta:+})") };
        res.response.on_hover_text_at_pointer(tr(format!("{} · {} LP{d}\n{} {} Uhr · {}S {}N", profile::tier_full(&x.tier, &x.division), x.lp, profile::date_short(day), hour, x.wins, x.losses)));
    }
}

/// Formkurve: gleitende Siegquote 0–100 % mit gestrichelter 50-%-Linie; `window` Spiele je Punkt.
pub(super) fn form_plot(ui: &mut Ui, key: &str, pts: &[f32], window: usize, h: f32, t: f32) {
    if pts.len() < 2 {
        return;
    }
    let vals: Vec<f32> = pts.to_vec();
    let line = partial(&(0..pts.len()).map(|i| i as f64).collect::<Vec<_>>(), &pts.iter().map(|v| *v as f64).collect::<Vec<_>>(), t);
    let end = line[line.len() - 1];
    let res = Plot::new(("form_plot", key))
        .height(h)
        .show_x(false)
        .show_y(false)
        .show_background(false)
        .show_axes(false)
        .show_grid(false)
        .cursor_color(Color32::TRANSPARENT)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .allow_zoom(false)
        .allow_drag(false)
        .sense(Sense::hover())
        .set_margin_fraction(vec2(0.02, 0.05))
        .include_x(0.0)
        .include_x((pts.len() - 1) as f64)
        .include_y(0.0)
        .include_y(100.0)
        .label_formatter(|_| None)
        .show(ui, move |pu| {
            for y in [0.0, 100.0] {
                pu.hline(HLine::new("rand", y).color(HAIRLINE).width(1.0).allow_hover(false));
            }
            pu.hline(HLine::new("halb", 50.0).color(MUTED).width(1.0).style(LineStyle::Dashed { length: 5.0 }).allow_hover(false));
            pu.line(Line::new("form", PlotPoints::from(line)).color(WIN).width(2.2).fill(0.0).fill_alpha(0.09).allow_hover(false));
            pu.points(Points::new("jetzt", PlotPoints::from(vec![end])).color(WIN).radius(3.8).allow_hover(false));
            let i = pu.response().hovered().then(|| pu.pointer_coordinate()).flatten().map(|p| (p.x.round().max(0.0) as usize).min(vals.len() - 1));
            if let Some(i) = i {
                pu.vline(VLine::new("zeiger", i as f64).color(MUTED).width(1.0).allow_hover(false));
                pu.points(Points::new("punkt", PlotPoints::from(vec![[i as f64, vals[i] as f64]])).color(TEXT).radius(4.5).allow_hover(false));
            }
            i
        });
    if let Some(i) = res.inner {
        res.response.on_hover_text_at_pointer(tr(format!("{:.0} % Siege in den Spielen {} bis {}", pts[i], i + 1, i + window)));
    }
}

// ----------------------------------------------------------------- Tabellen ----

/// Gewählte Spalte und Richtung einer Tabelle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sort {
    pub col: usize,
    pub desc: bool,
}

impl Default for Sort {
    /// Beste Stufe zuerst.
    fn default() -> Self {
        Self { col: 1, desc: true }
    }
}

/// Kopfzelle: Klick sortiert, zweiter Klick dreht die Richtung um.
fn head_cell(row: &mut TableRow, sort: &mut Sort, i: usize, label: &str) {
    row.col(|ui| {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        let sel = sort.col == i;
        let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.1);
        let col = if sel { TEXT } else { lerp_color(MUTED, SUB, h) };
        let g = ui.painter().layout_no_wrap(tr(label), bold(12.5), col);
        let w = g.size().x;
        ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, col);
        if sel || h > 0.0 {
            let code = if sel && !sort.desc { glyphs::ic::CARET_UP } else { glyphs::ic::CARET_DOWN };
            glyphs::draw_code(ui.painter(), pos2(rect.left() + w + 10.0, rect.center().y), 9.0, code, alpha(col, if sel { 255 } else { (h * 255.0) as u8 }), false);
        }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            // Namen zuerst A–Z, Zahlen zuerst die größten
            *sort = if sel { Sort { col: i, desc: !sort.desc } } else { Sort { col: i, desc: i != 0 } };
        }
    });
}

/// Siegquote als Zahl mit Balken dahinter.
fn rate_cell(ui: &mut Ui, wr: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let p = ui.painter();
    p.text(rect.left_center(), Align2::LEFT_CENTER, format!("{wr:.1} %"), bold(13.5), wr_color(wr));
    // Balken läuft beim Umsortieren zum neuen Wert
    let wr_bar = spring(ui.ctx(), ui.scope_id().with("rate"), wr, 120.0, 1.0);
    let bar = Rect::from_min_size(pos2(rect.left() + 66.0, rect.center().y - 2.0), vec2((rect.width() - 82.0).clamp(0.0, 160.0), 4.0));
    if bar.width() > 20.0 {
        p.rect_filled(bar, CornerRadius::same(3), CARD2);
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * (wr_bar / 100.0).clamp(0.0, 1.0), 4.0)), CornerRadius::same(3), wr_color(wr));
        // Mitte = 50 %
        p.vline(bar.center().x, (bar.top() - 2.0)..=(bar.bottom() + 2.0), Stroke::new(1.0, MUTED));
    }
}

fn value_cell(ui: &mut Ui, text: String, col: Color32) {
    ui.add(egui::Label::new(rt(text).size(13.0).color(col)).truncate().selectable(false));
}

/// Eine Zeile der Champion-Pool-Tabelle.
pub(super) struct PoolRow {
    pub champion: i64,
    pub games: usize,
    pub wins: usize,
    pub kda: f32,
    pub avg: [f32; 3],
    pub cs: Option<f32>,
    pub mastery: Option<(i64, i64)>,
}

impl App {
    /// Champion-Pool als Tabelle; Klick auf eine Zeile öffnet die Builds des Champions.
    pub(super) fn pool_table(&mut self, ui: &mut Ui, mut rows: Vec<PoolRow>) {
        let mut sort = self.pool_sort;
        let wr = |r: &PoolRow| r.wins as f32 * 100.0 / r.games.max(1) as f32;
        rows.sort_by(|a, b| {
            let o = match sort.col {
                0 => ddragon::champion_name(a.champion).cmp(&ddragon::champion_name(b.champion)),
                1 => a.games.cmp(&b.games),
                2 => wr(a).total_cmp(&wr(b)),
                3 => a.kda.total_cmp(&b.kda),
                4 => a.cs.unwrap_or(-1.0).total_cmp(&b.cs.unwrap_or(-1.0)),
                _ => a.mastery.map_or(-1, |m| m.1).cmp(&b.mastery.map_or(-1, |m| m.1)),
            };
            (if sort.desc { o.reverse() } else { o }).then(b.games.cmp(&a.games)).then(a.champion.cmp(&b.champion))
        });
        let mut open = None;
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            let w = ui.available_width();
            let c = |k: f32, min: f32| Column::exact((w * k).max(min)).clip(true);
            TableBuilder::new(ui)
                .id_salt("pool_table")
                .vscroll(false)
                .sense(Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(c(0.20, 130.0))
                .column(c(0.10, 60.0))
                .column(c(0.24, 130.0))
                .column(c(0.20, 130.0))
                .column(c(0.10, 60.0))
                .column(Column::remainder().clip(true))
                .header(30.0, |mut h| {
                    for (i, l) in ["Champion", "Spiele", "Siegquote", "KDA", "CS/Min", "Mastery"].into_iter().enumerate() {
                        head_cell(&mut h, &mut sort, i, l);
                    }
                })
                .body(|mut body| {
                    for r in &rows {
                        self.drawn.pool_cards += 1;
                        body.row(ROW_H, |mut row| {
                            row.set_overline(true);
                            row.col(|ui| {
                                self.champ_icon(ui, r.champion, 32.0);
                                ui.add_space(2.0);
                                ui.add(egui::Label::new(rt(ddragon::champion_name(r.champion)).size(14.0).bold().color(TEXT)).truncate().selectable(false));
                            });
                            row.col(|ui| value_cell(ui, r.games.to_string(), SUB));
                            row.col(|ui| rate_cell(ui, wr(r)));
                            row.col(|ui| {
                                ui.add(egui::Label::new(rt(format!("{:.2}", r.kda)).size(13.5).bold().color(kda_color(r.kda))).selectable(false));
                                value_cell(ui, format!("{:.1} / {:.1} / {:.1}", r.avg[0], r.avg[1], r.avg[2]), MUTED);
                            });
                            row.col(|ui| value_cell(ui, r.cs.map_or("–".into(), |v| format!("{v:.1}")), SUB));
                            row.col(|ui| match r.mastery {
                                Some((l, pts)) => value_cell(ui, format!("M{l} · {}k", pts / 1000), if pts >= stats::MAIN_THRESHOLD { GOLD } else { MUTED }),
                                None => value_cell(ui, "–".into(), MUTED),
                            });
                            if row.response().on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                open = Some(r.champion);
                            }
                        });
                    }
                });
        });
        self.pool_sort = sort;
        if let Some(c) = open {
            self.open_champ(c);
            self.page = Page::Build;
        }
    }

    /// Tier-Liste als Tabelle. Gibt den angeklickten Champion zurück.
    pub(super) fn tier_table(&mut self, ui: &mut Ui, rows: &[(usize, meta::TierRow)], samples: u32, roles: bool) -> Option<i64> {
        let mut sort = self.meta.tier_sort;
        let mut rows: Vec<&(usize, meta::TierRow)> = rows.iter().collect();
        rows.sort_by(|(ia, a), (ib, b)| {
            let o = match sort.col {
                0 => ddragon::champion_name(a.champion).cmp(&ddragon::champion_name(b.champion)),
                // beste Stufe = „größter“ Wert
                1 => ib.cmp(ia),
                2 => a.winrate().total_cmp(&b.winrate()),
                3 | 4 => a.games.cmp(&b.games),
                _ => b.role.unwrap_or(9).cmp(&a.role.unwrap_or(9)),
            };
            (if sort.desc { o.reverse() } else { o }).then(ia.cmp(ib))
        });
        let mut click = None;
        let per_game = meta::players(meta::MODES[self.meta.tier_mode.min(meta::MODES.len() - 1)].0);
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            let w = ui.available_width();
            let c = |k: f32, min: f32| Column::exact((w * k).max(min)).clip(true);
            TableBuilder::new(ui)
                .id_salt("tier_table")
                .vscroll(false)
                .sense(Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(c(0.25, 160.0))
                .column(c(0.10, 60.0))
                .column(c(0.26, 130.0))
                .column(c(0.10, 60.0))
                .column(c(0.13, 80.0))
                .column(Column::remainder().clip(true))
                .header(30.0, |mut h| {
                    let names = ["Champion", "Stufe", "Siegquote", "Spiele", "Pickrate", if roles { "Rolle" } else { "" }];
                    for (i, l) in names.into_iter().enumerate() {
                        head_cell(&mut h, &mut sort, i, l);
                    }
                })
                .body(|mut body| {
                    for (place, r) in rows {
                        self.drawn.table_rows += 1;
                        body.row(ROW_H, |mut row| {
                            row.set_overline(true);
                            row.set_selected(self.meta.tier_sel == Some(r.champion));
                            row.col(|ui| {
                                let (n, _) = ui.allocate_exact_size(vec2(26.0, 20.0), Sense::hover());
                                ui.painter().text(n.left_center(), Align2::LEFT_CENTER, (place + 1).to_string(), FontId::proportional(12.5), MUTED);
                                self.champ_icon(ui, r.champion, 32.0);
                                ui.add_space(2.0);
                                ui.add(egui::Label::new(rt(ddragon::champion_name(r.champion)).size(14.0).bold().color(TEXT)).truncate().selectable(false));
                            });
                            row.col(|ui| {
                                let (b, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                                pages::tier_badge(ui.painter(), b, r.tier);
                            });
                            row.col(|ui| {
                                if r.games > 0 {
                                    rate_cell(ui, r.winrate() as f32);
                                } else {
                                    value_cell(ui, "–".into(), MUTED);
                                }
                            });
                            row.col(|ui| value_cell(ui, if r.games > 0 { thousands(r.games as i64) } else { "–".into() }, SUB));
                            row.col(|ui| value_cell(ui, if samples > 0 && r.games > 0 { format!("{:.1} %", r.games as f32 * 100.0 * per_game / samples as f32) } else { "–".into() }, SUB));
                            row.col(|ui| {
                                if let Some(ro) = r.role.filter(|_| roles) {
                                    value_cell(ui, tr(meta::ROLE_NAMES[ro as usize % 5]), MUTED);
                                }
                            });
                            if row.response().on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                click = Some(r.champion);
                            }
                        });
                    }
                });
        });
        self.meta.tier_sort = sort;
        click
    }
}
