//! Profilseite: Rang mit LP-Balken, LP-Verlauf, Champion-Leistung, zuletzt
//! zusammen gespielt, Spielstil (Rollen und Klassen), Aktivitätszeiten und die
//! letzten Spiele nach Tagen – nach dem Vorbild der Profilseiten von Blitz und
//! OP.GG (Funktionen, nicht Aussehen), mit Daten direkt aus dem League-Client.

use super::*;
use crate::stats::{GameDetail, GameRow, LpPoint, RankInfo, POSITIONS};
use std::f32::consts::{FRAC_PI_2, TAU};

const WEEKDAYS: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
const POS_SHORT: [&str; 5] = ["TOP", "JGL", "MID", "ADC", "SUP"];
/// Breite der linken Spalte der Übersicht.
const LEFT_W: f32 = 330.0;
/// Ab dieser Breite zwei Spalten.
const TWO_COLUMNS_FROM: f32 = 860.0;
/// So viele Spiele zeigt die Liste zuerst; "Weitere" zeigt jeweils so viele mehr.
pub const MATCHES_STEP: usize = 15;

// ---------------------------------------------------------------- Zeit ----

/// Ortszeit: Tag seit 1970 und Stunde.
fn local_day_hour(ms: i64, off_min: i32) -> (i64, usize) {
    let secs = ms.div_euclid(1000) + off_min as i64 * 60;
    (secs.div_euclid(86_400), (secs.rem_euclid(86_400) / 3600) as usize)
}

/// Wochentag (0 = Montag); der 1.1.1970 war ein Donnerstag.
fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

/// Kalenderdatum zu einem Tag seit 1970 (Algorithmus von H. Hinnant).
fn civil(day: i64) -> (i64, u32, u32) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

fn date_short(day: i64) -> String {
    let (_, m, d) = civil(day);
    format!("{d:02}.{m:02}.")
}

fn day_label(day: i64, today: i64) -> String {
    match today - day {
        0 => "Heute".into(),
        1 => "Gestern".into(),
        _ => format!("{}, {}", WEEKDAYS[weekday(day)], date_short(day)),
    }
}

pub fn utc_offset() -> i32 {
    #[cfg(windows)]
    {
        crate::winproc::utc_offset_minutes()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

// ---------------------------------------------------------- Aktualisieren ----

/// Wird die Statistik dieses Spielers gerade neu geladen? (`LUMA_SHOT_BUSY`
/// zeigt den Zustand fürs Prüfbild.)
pub(super) fn refreshing(s: &Shared, puuid: &str) -> bool {
    s.refreshing.contains(puuid) || std::env::var_os("LUMA_SHOT_BUSY").is_some()
}

/// „Aktualisiert gerade eben“ / „vor 5 Min.“ …
pub(super) fn updated_text(s: &Shared, puuid: &str) -> Option<String> {
    let secs = s.updated.get(puuid)?.elapsed().as_secs();
    Some(match secs {
        0..=59 => "Aktualisiert: gerade eben".to_string(),
        60..=3599 => format!("Aktualisiert: vor {} Min.", secs / 60),
        _ => format!("Aktualisiert: vor {} Std.", secs / 3600),
    })
}

/// Aktualisieren-Knopf: der Pfeil dreht sich, solange im Hintergrund geladen
/// wird (die Seite bleibt stehen), danach kurz ein grünes Häkchen.
pub(super) fn refresh_button(ui: &mut Ui, s: &Shared, puuid: &str, filled: bool) -> bool {
    let busy = refreshing(s, puuid);
    let done = s.refreshed.get(puuid).map(|t| t.elapsed().as_secs_f32()).filter(|e| *e < 2.0 && !busy);
    let label = if busy {
        "Wird aktualisiert …"
    } else if done.is_some() {
        "Aktualisiert"
    } else {
        "Aktualisieren"
    };
    let font = FontId::proportional(13.0);
    let fg = if filled { Color32::WHITE } else { TEXT };
    let galley = ui.painter().layout_no_wrap(tr(&(label.to_string())), font, fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 46.0, 32.0), if busy { Sense::hover() } else { Sense::click() });
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && !busy, 0.15);
    let b = ui.ctx().animate_bool_with_time(resp.id.with("busy"), busy, 0.25);
    let ok = done.map(|e| 1.0 - ((e - 1.4) / 0.6).clamp(0.0, 1.0)).unwrap_or(0.0);
    let base = if filled { ACCENT } else { CARD2 };
    let mut fill = lerp_color(base, if filled { ACCENT_LIGHT } else { BORDER }, hv * 0.35);
    fill = lerp_color(fill, lerp_color(CARD2, ACCENT, 0.45), b);
    fill = lerp_color(fill, lerp_color(CARD2, GOOD, 0.55), ok);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(9), fill);
    let c = rect.left_center() + vec2(19.0, 0.0);
    if ok > 0.0 {
        let pts = vec![c + vec2(-5.0, 0.5), c + vec2(-1.5, 4.0), c + vec2(5.5, -4.0)];
        p.add(egui::Shape::line(pts, Stroke::new(2.2, alpha(fg, (255.0 * ok.max(0.3)) as u8))));
    } else {
        let time = ui.input(|i| i.time) as f32;
        let a0 = if busy { time * 6.0 } else { -0.6 + hv * 0.8 };
        let a1 = a0 + TAU * 0.72;
        arc(p, c, 6.5, a0, a1, Stroke::new(2.0, fg));
        let tip = c + vec2(a1.cos(), a1.sin()) * 6.5;
        let dir = vec2(-a1.sin(), a1.cos());
        let out = vec2(a1.cos(), a1.sin());
        p.add(egui::Shape::convex_polygon(vec![tip + dir * 3.5, tip + out * 3.0 - dir * 1.0, tip - out * 3.0 - dir * 1.0], fg, Stroke::NONE));
    }
    p.galley(pos2(c.x + 14.0, rect.center().y - galley.size().y / 2.0), galley, fg);
    if busy || done.is_some() || (b > 0.0 && b < 1.0) {
        ambient(ui);
    }
    let resp = if busy { resp } else { resp.on_hover_text(tr("Rang, Spiele und Mastery neu vom Client laden")).on_hover_cursor(egui::CursorIcon::PointingHand) };
    resp.clicked() && !busy
}

/// Schmaler laufender Balken (unten im Profilkopf), solange geladen wird.
fn loading_bar(ui: &Ui, track: Rect, color: Color32) {
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(1), alpha(color, 30));
    let time = ui.input(|i| i.time) as f32;
    let w = track.width() * 0.25;
    let x = track.left() - w + (track.width() + w) * ((time * 0.7) % 1.0);
    let seg = Rect::from_min_max(pos2(x.max(track.left()), track.top()), pos2((x + w).min(track.right()), track.bottom()));
    if seg.width() > 0.0 {
        p.rect_filled(seg, CornerRadius::same(1), color);
    }
    ambient(ui);
}

// ------------------------------------------------------------ Auswertung ----

fn detail<'a>(s: &'a Shared, id: i64) -> Option<&'a GameDetail> {
    match s.games.get(&id) {
        Some(GameState::Ready(d)) => Some(d),
        _ => None,
    }
}

/// Kill-Beteiligung: (Kills + Assists) / Kills des eigenen Teams.
fn kill_share(d: &GameDetail, puuid: &str) -> Option<f32> {
    let team = d.teams.iter().find(|t| t.players.iter().any(|p| p.puuid == puuid))?;
    let me = team.players.iter().find(|p| p.puuid == puuid)?;
    Some((me.kills + me.assists) as f32 / team.kills().max(1) as f32)
}

type Mates = (Vec<(String, String, usize, usize)>, usize, usize);

/// Zwischenspeicher der Profil-Auswertung. Schlüssel: Spieler, Zahl und erstes
/// Spiel der Liste, Zahl der fertig geladenen ganzen Spiele, Zeitzone.
pub struct ProfileCache {
    key: (String, usize, i64, usize, i32),
    summary: std::rc::Rc<Summary>,
    mates: std::rc::Rc<Mates>,
}

#[derive(Default)]
struct Summary {
    games: usize,
    wins: usize,
    kills: i64,
    deaths: i64,
    assists: i64,
    kp_sum: f32,
    kp_n: usize,
    cs_min_sum: f32,
    rift: usize,
    roles: [(usize, usize); 5],
    classes: Vec<(&'static str, usize, usize)>,
    hours: [[u32; 24]; 7],
}

fn summarize(p: &PlayerStats, s: &Shared, off: i32) -> Summary {
    let mut sm = Summary::default();
    let mut classes: HashMap<&'static str, (usize, usize)> = HashMap::new();
    for g in p.counted() {
        sm.games += 1;
        sm.wins += g.win as usize;
        sm.kills += g.kills;
        sm.deaths += g.deaths;
        sm.assists += g.assists;
        if let Some(kp) = detail(s, g.game_id).and_then(|d| kill_share(d, &p.puuid)) {
            sm.kp_sum += kp;
            sm.kp_n += 1;
        }
        if stats::is_rift(g.queue_id) {
            sm.rift += 1;
            sm.cs_min_sum += g.cs_per_min();
        }
        if let Some(pos) = g.position {
            sm.roles[pos].0 += 1;
            sm.roles[pos].1 += g.win as usize;
        }
        if let Some(tag) = ddragon::champion(g.champion).and_then(|c| c.tags.first().cloned()) {
            let e = classes.entry(stats::class_de(&tag)).or_default();
            e.0 += 1;
            e.1 += g.win as usize;
        }
        let (day, hour) = local_day_hour(g.created_ms, off);
        sm.hours[weekday(day)][hour] += 1;
    }
    sm.classes = classes.into_iter().map(|(k, (n, w))| (k, n, w)).collect();
    sm.classes.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    sm
}

/// Mitspieler im eigenen Team, die in mindestens zwei der geladenen Spiele dabei waren.
/// Rückgabe: (puuid, Name, Spiele, Siege), fertig geladene Spiele, gewünschte Spiele.
fn mates(p: &PlayerStats, s: &Shared) -> Mates {
    let mut m: HashMap<String, (String, usize, usize)> = HashMap::new();
    let (mut done, mut wanted) = (0, 0);
    for g in p.counted().take(monitor::PROFILE_DETAIL_GAMES) {
        wanted += 1;
        match s.games.get(&g.game_id) {
            Some(GameState::Failed) => done += 1,
            Some(GameState::Ready(d)) => {
                done += 1;
                let Some(team) = d.teams.iter().find(|t| t.players.iter().any(|x| x.puuid == p.puuid)) else { continue };
                for x in &team.players {
                    if x.puuid.is_empty() || x.puuid == p.puuid {
                        continue;
                    }
                    let e = m.entry(x.puuid.clone()).or_insert((x.name.clone(), 0, 0));
                    e.1 += 1;
                    e.2 += team.win as usize;
                }
            }
            _ => {}
        }
    }
    let mut v: Vec<_> = m.into_iter().filter(|(_, (_, n, _))| *n >= 2).map(|(pu, (na, n, w))| (pu, na, n, w)).collect();
    v.sort_by(|a, b| b.2.cmp(&a.2).then(b.3.cmp(&a.3)).then(a.1.cmp(&b.1)));
    v.truncate(5);
    (v, done, wanted)
}

fn tier_full(tier: &str, division: &str) -> String {
    if matches!(tier, "MASTER" | "GRANDMASTER" | "CHALLENGER") || division.is_empty() {
        stats::tier_de(tier)
    } else {
        format!("{} {}", stats::tier_de(tier), division)
    }
}

fn region_label(r: &str) -> String {
    let base = r.trim_end_matches(|c: char| c.is_ascii_digit()).to_uppercase();
    match base.as_str() {
        "EUN" => "EUNE".into(),
        "OC" => "OCE".into(),
        "" => "EUW".into(),
        _ => base,
    }
}

// ------------------------------------------------------------ Zeichnen ----

/// Kreisbogen von `a0` bis `a1` (Bogenmaß, 0 = rechts, im Uhrzeigersinn).
fn arc(p: &egui::Painter, c: egui::Pos2, r: f32, a0: f32, a1: f32, stroke: Stroke) {
    if a1 <= a0 + 0.001 {
        return;
    }
    let n = (((a1 - a0) * r / 3.0).ceil() as usize).clamp(4, 240);
    let pts: Vec<egui::Pos2> = (0..=n)
        .map(|k| {
            let a = a0 + (a1 - a0) * k as f32 / n as f32;
            c + vec2(a.cos() * r, a.sin() * r)
        })
        .collect();
    p.add(egui::Shape::line(pts, stroke));
}

/// Rang-Wappen: Sechseck in der Farbe der Stufe mit der Division in der Mitte
/// (eigene Zeichnung, keine Riot-Grafik). `t` 0..1 lässt es aufgehen.
fn tier_crest(p: &egui::Painter, rect: Rect, tier: &str, division: &str, t: f32) {
    let c = rect.center();
    let s = rect.width() * 0.5 * (0.7 + 0.3 * t);
    let col = if tier.is_empty() { MUTED } else { rgb(stats::tier_color(tier)) };
    p.circle_filled(c, s, alpha(col, (26.0 * t) as u8));
    let hex: Vec<egui::Pos2> = (0..6)
        .map(|k| {
            let a = -FRAC_PI_2 + k as f32 * TAU / 6.0;
            c + vec2(a.cos(), a.sin()) * s * 0.86
        })
        .collect();
    p.add(egui::Shape::convex_polygon(hex, lerp_color(CARD2, col, 0.22), Stroke::new(2.0, alpha(col, (255.0 * t) as u8))));
    let d = s * 0.5;
    let rot = (1.0 - t) * 1.2;
    let dia: Vec<egui::Pos2> = (0..4)
        .map(|k| {
            let a = -FRAC_PI_2 + rot + k as f32 * FRAC_PI_2;
            c + vec2(a.cos(), a.sin()) * d
        })
        .collect();
    p.add(egui::Shape::convex_polygon(dia, alpha(col, (230.0 * t) as u8), Stroke::NONE));
    let label = if tier.is_empty() {
        "–".to_string()
    } else if matches!(tier, "MASTER" | "GRANDMASTER" | "CHALLENGER") {
        "★".to_string()
    } else {
        division.to_string()
    };
    p.text(c, Align2::CENTER_CENTER, tr(&(label)), FontId::proportional((s * 0.36).max(9.0)), alpha(BG, (255.0 * t) as u8));
}

/// Ring mit Siegen (blau) und Niederlagen (rot), der sich beim Öffnen füllt.
fn donut(p: &egui::Painter, c: egui::Pos2, r: f32, th: f32, frac: f32, t: f32) {
    arc(p, c, r, 0.0, TAU, Stroke::new(th, CARD2));
    let start = -FRAC_PI_2;
    arc(p, c, r, start, start + TAU * frac * t, Stroke::new(th, WIN));
    let loss_start = start + TAU * frac;
    arc(p, c, r, loss_start, loss_start + TAU * (1.0 - frac) * t, Stroke::new(th, LOSS));
}

/// Hintergrund mit Farbschein von links (wie das Statusfeld).
fn glow_background(ui: &Ui, idx: egui::layers::ShapeIdx, r: Rect, color: Color32, strength: f32) {
    let left = alpha(color, (60.0 * strength) as u8);
    let right = alpha(color, 0);
    let inner = Rect::from_min_max(pos2(r.left() + 14.0, r.top()), pos2(r.right() - 14.0, r.bottom()));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(inner.left_top(), left);
    mesh.colored_vertex(inner.right_top(), right);
    mesh.colored_vertex(inner.right_bottom(), right);
    mesh.colored_vertex(inner.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    let shapes = vec![
        egui::Shape::rect_filled(r, CornerRadius::same(14), CARD),
        egui::Shape::rect_filled(Rect::from_min_max(r.left_top(), pos2(r.left() + 14.0, r.bottom())), CornerRadius { nw: 14, sw: 14, ne: 0, se: 0 }, left),
        egui::Shape::mesh(mesh),
        egui::Shape::rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0, alpha(color, (40.0 + 60.0 * strength) as u8)), egui::StrokeKind::Inside),
    ];
    ui.painter().set(idx, egui::Shape::Vec(shapes));
}

/// LP-Verlauf als Linie mit Fläche darunter. `axes` zeichnet Rang-Linien und
/// Datumsangaben; `t` 0..1 zeichnet die Linie von links nach rechts.
fn lp_chart(ui: &mut Ui, pts: &[LpPoint], h: f32, axes: bool, t: f32, off: i32) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if pts.len() < 2 {
        return;
    }
    let p = ui.painter().with_clip_rect(rect.expand(6.0));
    let left_pad = if axes { 96.0 } else { 0.0 };
    let bottom_pad = if axes { 22.0 } else { 0.0 };
    let plot = Rect::from_min_max(pos2(rect.left() + left_pad, rect.top() + 8.0), pos2(rect.right() - 8.0, rect.bottom() - bottom_pad - 4.0));
    let scores: Vec<f32> = pts.iter().map(|x| x.score() as f32).collect();
    let mn = scores.iter().cloned().fold(f32::MAX, f32::min);
    let mx = scores.iter().cloned().fold(f32::MIN, f32::max);
    let lo = ((mn - 25.0) / 100.0).floor() * 100.0;
    let hi = (((mx + 25.0) / 100.0).ceil() * 100.0).max(lo + 100.0);
    let n = pts.len();
    let at = |i: f32, sc: f32| pos2(plot.left() + plot.width() * i / (n - 1) as f32, plot.bottom() - plot.height() * ((sc - lo) / (hi - lo)));
    let last = pts.last().unwrap();
    let col = rgb(stats::tier_color(&last.tier));
    // Rang-Linien
    let span = hi - lo;
    let mut s = lo;
    while s <= hi + 0.1 {
        let y = at(0.0, s).y;
        let tier_line = (s as i64) % 400 == 0;
        p.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0, alpha(BORDER, if tier_line { 130 } else { 60 })));
        if axes && (span <= 1200.0 || tier_line) {
            let (tier, div, _) = crate::history::from_score(s as i64);
            p.text(pos2(rect.left(), y), Align2::LEFT_CENTER, tr(&(tier_full(&tier, &div))), FontId::proportional(11.0), alpha(rgb(stats::tier_color(&tier)), 220));
        }
        s += 100.0;
    }
    // sichtbarer Teil der Linie
    let reach = (n - 1) as f32 * t.clamp(0.0, 1.0);
    let mut line: Vec<egui::Pos2> = Vec::new();
    for i in 0..n {
        if i as f32 <= reach {
            line.push(at(i as f32, scores[i]));
        } else {
            let a = i - 1;
            let f = reach - a as f32;
            line.push(at(reach, scores[a] + (scores[i] - scores[a]) * f));
            break;
        }
    }
    if line.len() >= 2 {
        let mut mesh = egui::Mesh::default();
        for w2 in line.windows(2) {
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(w2[0], alpha(col, 70));
            mesh.colored_vertex(w2[1], alpha(col, 70));
            mesh.colored_vertex(pos2(w2[1].x, plot.bottom()), alpha(col, 0));
            mesh.colored_vertex(pos2(w2[0].x, plot.bottom()), alpha(col, 0));
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
        p.add(egui::Shape::mesh(mesh));
        p.add(egui::Shape::line(line.clone(), Stroke::new(2.5, col)));
        let end = *line.last().unwrap();
        p.circle_filled(end, 4.0, col);
        if t >= 1.0 && super::ambient_decor(ui) {
            let k = (ui.input(|i| i.time) % 1.8 / 1.8) as f32;
            p.circle_stroke(end, 4.0 + k * 7.0, Stroke::new(1.5, alpha(col, ((1.0 - k) * 180.0) as u8)));
        }
    }
    // Datum unten
    if axes {
        let labels = 6.min(n);
        for k in 0..labels {
            let i = if labels == 1 { 0 } else { k * (n - 1) / (labels - 1) };
            let x = at(i as f32, scores[i]).x;
            let (day, _) = local_day_hour(pts[i].t_ms, off);
            let align = if k == 0 { Align2::LEFT_TOP } else if k + 1 == labels { Align2::RIGHT_TOP } else { Align2::CENTER_TOP };
            p.text(pos2(x, plot.bottom() + 6.0), align, tr(&(date_short(day))), FontId::proportional(11.0), MUTED);
        }
    }
    // Zeiger: nächster Punkt
    if let Some(pos) = resp.hover_pos() {
        let i = (((pos.x - plot.left()) / plot.width() * (n - 1) as f32).round().max(0.0) as usize).min(n - 1);
        let q = at(i as f32, scores[i]);
        p.line_segment([pos2(q.x, plot.top()), pos2(q.x, plot.bottom())], Stroke::new(1.0, alpha(TEXT, 60)));
        p.circle_filled(q, 5.0, col);
        p.circle_stroke(q, 7.0, Stroke::new(1.5, alpha(col, 140)));
        let x = &pts[i];
        let (day, hour) = local_day_hour(x.t_ms, off);
        let delta = if i > 0 { x.score() - pts[i - 1].score() } else { 0 };
        let d = if i == 0 { String::new() } else if delta >= 0 { format!(" (+{delta})") } else { format!(" ({delta})") };
        resp.on_hover_text(tr(&(format!("{} · {} LP{d}\n{} {} Uhr · {}S {}N", tier_full(&x.tier, &x.division), x.lp, date_short(day), hour, x.wins, x.losses))));
    }
}

/// Spielzeiten als Raster: 7 Wochentage × 24 Stunden.
fn heatmap(ui: &mut Ui, hours: &[[u32; 24]; 7], t: f32) {
    let w = ui.available_width();
    let label_w = 24.0;
    let cell = ((w - label_w) / 24.0).floor().max(6.0);
    let ch = (cell * 0.8).clamp(8.0, 13.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 7.0 * (ch + 2.0) + 16.0), Sense::hover());
    let maxv = hours.iter().flatten().cloned().max().unwrap_or(0).max(1) as f32;
    let p = ui.painter();
    for (d, row) in hours.iter().enumerate() {
        let y = rect.top() + d as f32 * (ch + 2.0);
        p.text(pos2(rect.left(), y + ch / 2.0), Align2::LEFT_CENTER, tr(&(WEEKDAYS[d])), FontId::proportional(10.0), MUTED);
        for (h, v) in row.iter().enumerate() {
            let x = rect.left() + label_w + h as f32 * cell;
            let ti = ((t * 1.6) - h as f32 / 24.0 * 0.6).clamp(0.0, 1.0);
            let r = Rect::from_min_size(pos2(x, y), vec2(cell - 2.0, ch));
            let f = *v as f32 / maxv;
            let col = if *v == 0 { CARD2 } else { lerp_color(lerp_color(CARD2, ACCENT, 0.3), ACCENT_LIGHT, f) };
            p.rect_filled(r.shrink((1.0 - ti) * 3.0), CornerRadius::same(2), alpha(col, (255.0 * ti) as u8));
        }
    }
    for h in [0, 6, 12, 18, 23] {
        let x = rect.left() + label_w + h as f32 * cell + (cell - 2.0) / 2.0;
        p.text(pos2(x, rect.bottom() - 1.0), Align2::CENTER_BOTTOM, tr(&(format!("{h}"))), FontId::proportional(9.5), MUTED);
    }
    if let Some(pos) = resp.hover_pos() {
        let h = ((pos.x - rect.left() - label_w) / cell).floor();
        let d = ((pos.y - rect.top()) / (ch + 2.0)).floor();
        if (0.0..24.0).contains(&h) && (0.0..7.0).contains(&d) {
            let n = hours[d as usize][h as usize];
            resp.on_hover_text(tr(&(format!("{} {}–{} Uhr: {n} Spiele", WEEKDAYS[d as usize], h as u32, h as u32 + 1))));
        }
    }
    // Hauptzeit
    let mut blocks = [0u32; 4];
    for row in hours {
        for (h, v) in row.iter().enumerate() {
            blocks[h / 6] += v;
        }
    }
    let total: u32 = blocks.iter().sum();
    if total > 0 {
        let (bi, bv) = blocks.iter().enumerate().max_by_key(|(_, v)| **v).unwrap();
        let name = ["nachts (0–6 Uhr)", "morgens (6–12 Uhr)", "nachmittags (12–18 Uhr)", "abends (18–24 Uhr)"][bi];
        ui.label(rt(format!("Meistens {name} – {:.0}% der Spiele", *bv as f32 * 100.0 / total as f32)).size(11.5).color(SUB));
    }
}

// ------------------------------------------------------------ Seite ----

impl App {
    /// Ganzes Profil eines Spielers (eigenes Konto oder Suche).
    pub(super) fn profile_view(&mut self, ui: &mut Ui, s: &Shared, p: &PlayerStats, own: bool) {
        // ganze Spiele nachladen: Kill-Beteiligung, Mitspieler, Teilnehmer in der Liste
        if self.details_requested.insert(p.puuid.clone()) {
            let ids: Vec<i64> = p.counted().take(monitor::PROFILE_DETAIL_GAMES).map(|g| g.game_id).collect();
            if !ids.is_empty() {
                self.send(Cmd::LoadGames(ids));
            }
        }
        if self.profile_for != p.puuid {
            self.profile_for = p.puuid.clone();
            self.profile_games = MATCHES_STEP;
        }
        self.drawn.profile = true;
        self.profile_header(ui, s, p, own);
        ui.add_space(12.0);
        self.profile_tabs(ui);
        ui.add_space(12.0);
        let tab = self.profile_tab;
        let t = self.appear(ui, ("ptab", tab, p.puuid.clone()), 0.0, 0.3);
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            ui.add_space((1.0 - t) * 14.0);
            match tab {
                0 => self.profile_overview(ui, s, p, own),
                1 => self.champion_pool(ui, p),
                _ => self.lp_tab(ui, p, own),
            }
        });
    }

    /// Karte mit Titel, die gestaffelt einblendet; gibt zurück, ob der Link rechts angeklickt wurde.
    pub(crate) fn psection(&mut self, ui: &mut Ui, key: String, order: usize, title: &str, link: Option<&str>, add: impl FnOnce(&mut Self, &mut Ui)) -> bool {
        self.drawn.profile_sections += 1;
        let t = self.appear(ui, ("psec", key), order as f64 * 0.07, 0.4);
        let mut clicked = false;
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            ui.add_space((1.0 - t) * 16.0);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(rt(title).size(14.5).strong().color(TEXT));
                    if let Some(l) = link {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let r = ui.add(egui::Label::new(rt(l).size(12.0).color(ACCENT_LIGHT)).sense(Sense::click()));
                            clicked = r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
                        });
                    }
                });
                ui.add_space(8.0);
                add(self, ui);
            });
        });
        ui.add_space(10.0);
        clicked
    }

    pub(super) fn profile_header(&mut self, ui: &mut Ui, s: &Shared, p: &PlayerStats, own: bool) {
        self.drawn.profile_sections += 1;
        let busy = refreshing(s, &p.puuid);
        let t = self.appear(ui, ("phead", p.puuid.clone()), 0.0, 0.7);
        let col = p.main_rank().map(|r| rgb(stats::tier_color(&r.tier))).unwrap_or(ACCENT);
        let bg = ui.painter().add(egui::Shape::Noop);
        let resp = Frame::NONE.inner_margin(Margin::symmetric(20, 18)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(88.0, 92.0), Sense::hover());
                let c = r.center() - vec2(0.0, 2.0);
                ui.painter().circle_filled(c, 44.0, alpha(col, 26));
                arc(ui.painter(), c, 41.5, -FRAC_PI_2, -FRAC_PI_2 + TAU * t, Stroke::new(3.0, col));
                let inner = Rect::from_center_size(c, vec2(72.0, 72.0));
                let key = format!("profile_{}", p.profile_icon);
                match self.icons.get(&key, (p.profile_icon > 0).then(|| ddragon::profile_icon_url(p.profile_icon))) {
                    Some(tex) => {
                        egui::Image::from_texture((tex.id(), inner.size())).corner_radius(CornerRadius::same(36)).paint_at(ui, inner);
                    }
                    None => {
                        ui.painter().circle_filled(c, 36.0, CARD2);
                    }
                }
                let lv = p.level.to_string();
                let br = Rect::from_center_size(pos2(c.x, r.bottom() - 6.0), vec2(16.0 + lv.len() as f32 * 7.0, 19.0));
                ui.painter().rect_filled(br, CornerRadius::same(10), BG);
                ui.painter().rect_stroke(br, CornerRadius::same(10), Stroke::new(1.0, col), egui::StrokeKind::Inside);
                ui.painter().text(br.center(), Align2::CENTER_CENTER, tr(&(lv)), FontId::proportional(11.5), TEXT);
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(rt(if own { "MEIN PROFIL" } else { "SPIELERPROFIL" }).size(11.0).strong().color(alpha(col, 230)));
                    let (gn, tag) = p.name.split_once('#').unwrap_or((p.name.as_str(), ""));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(rt(gn).size(26.0).strong().color(TEXT));
                        if !tag.is_empty() {
                            ui.label(rt(format!("#{tag}")).size(18.0).color(MUTED));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        chip(ui, &region_label(&self.settings.region), SUB);
                        chip(ui, &format!("Stufe {}", p.level), SUB);
                        if let Some(r) = p.main_rank() {
                            chip(ui, &r.short(), rgb(stats::tier_color(&r.tier)));
                        }
                        let st = p.streak();
                        if st >= 2 {
                            chip(ui, &format!("{st} Siege in Folge"), WIN);
                        } else if st <= -2 {
                            chip(ui, &format!("{} Niederlagen in Folge", -st), LOSS);
                        }
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    ui.allocate_ui_with_layout(vec2(220.0, 60.0), Layout::top_down(Align::Max), |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if refresh_button(ui, s, &p.puuid, true) {
                            self.details_requested.remove(&p.puuid);
                            self.send(Cmd::LoadStats { puuid: p.puuid.clone(), name: p.name.clone(), force: true });
                        }
                        if let Some(txt) = updated_text(s, &p.puuid) {
                            ui.label(rt(txt).size(11.0).color(MUTED));
                        }
                    });
                });
            });
        });
        let r = resp.response.rect;
        glow_background(ui, bg, r, col, t);
        if busy {
            loading_bar(ui, Rect::from_min_max(pos2(r.left() + 16.0, r.bottom() - 4.0), pos2(r.right() - 16.0, r.bottom() - 2.0)), col);
        }
    }

    fn profile_tabs(&mut self, ui: &mut Ui) {
        let names = ["Übersicht", "Champion-Pool", "LP-Verlauf"];
        let mut rects = Vec::new();
        let font = FontId::proportional(14.5);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let mut x = row.left() + 4.0;
        for (i, n) in names.iter().enumerate() {
            let galley = ui.painter().layout_no_wrap(tr(&(n.to_string())), font.clone(), TEXT);
            let r = Rect::from_min_size(pos2(x, row.top()), vec2(galley.size().x + 8.0, 24.0));
            let resp = ui.interact(r, ui.scope_id().with(("ptab", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let sel = self.profile_tab == i as u8;
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() || sel, 0.15);
            ui.painter().text(r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, tr(&(*n)), font.clone(), lerp_color(MUTED, TEXT, hv));
            if resp.clicked() {
                self.profile_tab = i as u8;
            }
            rects.push(r);
            x += r.width() + 22.0;
        }
        ui.painter().line_segment([pos2(row.left(), row.bottom() - 1.0), pos2(row.right(), row.bottom() - 1.0)], Stroke::new(1.0, alpha(BORDER, 120)));
        let sel = rects[self.profile_tab.min(2) as usize];
        let lx = ui.ctx().animate_value_with_time(ui.scope_id().with("ptab_x"), sel.left(), 0.25);
        let lw = ui.ctx().animate_value_with_time(ui.scope_id().with("ptab_w"), sel.width(), 0.25);
        ui.painter().rect_filled(Rect::from_min_size(pos2(lx, row.bottom() - 3.0), vec2(lw, 3.0)), CornerRadius::same(2), ACCENT);
    }

    // ------------------------------------------------------- Übersicht ----

    /// Auswertung aus dem Zwischenspeicher (nur neu, wenn sich etwas geändert hat).
    fn profile_data(&mut self, p: &PlayerStats, s: &Shared) -> (std::rc::Rc<Summary>, std::rc::Rc<Mates>) {
        let loaded = p.counted().filter(|g| matches!(s.games.get(&g.game_id), Some(GameState::Ready(_) | GameState::Failed))).count();
        let first = p.games.first().map(|g| g.game_id).unwrap_or(0);
        let key = (p.puuid.clone(), p.games.len(), first, loaded, self.tz_offset);
        if let Some(c) = &self.profile_cache {
            if c.key == key {
                return (c.summary.clone(), c.mates.clone());
            }
        }
        let c = ProfileCache { key, summary: std::rc::Rc::new(summarize(p, s, self.tz_offset)), mates: std::rc::Rc::new(mates(p, s)) };
        let out = (c.summary.clone(), c.mates.clone());
        self.profile_cache = Some(c);
        out
    }

    fn profile_overview(&mut self, ui: &mut Ui, s: &Shared, p: &PlayerStats, own: bool) {
        let sm = self.profile_data(p, s).0;
        if own {
            self.last_game_card(ui, p);
            self.today_card(ui, p);
        }
        let w = ui.available_width();
        if w >= TWO_COLUMNS_FROM {
            // linke Spalte wächst mit dem Fenster
            let left_w = (w * 0.3).clamp(LEFT_W, 440.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left_w);
                    self.overview_left(ui, s, p, own, &sm);
                });
                ui.add_space(14.0);
                let rw = ui.available_width();
                ui.allocate_ui_with_layout(vec2(rw, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(rw);
                    self.overview_right(ui, s, p, &sm);
                });
            });
        } else {
            self.overview_left(ui, s, p, own, &sm);
            self.overview_right(ui, s, p, &sm);
        }
    }

    fn overview_left(&mut self, ui: &mut Ui, s: &Shared, p: &PlayerStats, own: bool, sm: &Summary) {
        let id = p.puuid.clone();
        // Rang
        let (solo, flex) = (p.solo.clone(), p.flex.clone());
        self.psection(ui, format!("rank-{id}"), 0, "Rangliste", None, |me, ui| {
            me.rank_block(ui, &format!("solo-{id}"), "Solo/Duo", solo.as_ref(), true);
            ui.add_space(8.0);
            let y = ui.cursor().top();
            let x0 = ui.cursor().left();
            ui.painter().line_segment([pos2(x0, y), pos2(x0 + ui.available_width(), y)], Stroke::new(1.0, alpha(BORDER, 90)));
            ui.add_space(8.0);
            me.rank_block(ui, &format!("flex-{id}"), "Flex 5v5", flex.as_ref(), false);
        });
        // LP-Verlauf (klein)
        if own {
            let pts = p.lp_history.clone();
            let go = self.psection(ui, format!("spark-{id}"), 1, "LP-Verlauf", Some("Ganzer Verlauf ›"), |me, ui| {
                if pts.len() >= 2 {
                    let d = pts.last().unwrap().score() - pts.first().unwrap().score();
                    let (day0, _) = local_day_hour(pts[0].t_ms, me.tz_offset);
                    ui.label(rt(format!("{}{d} LP seit {}", if d >= 0 { "+" } else { "" }, date_short(day0))).size(12.0).color(if d >= 0 { GOOD } else { LOSS }));
                    let t = me.appear(ui, ("sparkline", id.clone()), 0.2, 1.1);
                    lp_chart(ui, &pts, 86.0, false, t, me.tz_offset);
                } else {
                    ui.label(rt("Noch kein Verlauf – er wächst mit jedem Spiel.").size(12.0).color(MUTED));
                }
            });
            if go {
                self.profile_tab = 2;
            }
        }
        // Champion-Leistung
        let top = p.top_champs(5);
        let go = self.psection(ui, format!("perf-{id}"), 2, "Champion-Leistung", Some("Champion-Pool ›"), |me, ui| {
            if top.is_empty() {
                ui.label(rt("Noch keine Spiele.").color(MUTED));
            }
            for (i, c) in top.iter().enumerate() {
                me.champ_perf_row(ui, p, c, i);
            }
        });
        if go {
            self.profile_tab = 1;
        }
        // Form: gleitende Siegquote und die letzten 20 Ergebnisse (wie die alte LUMA)
        self.form_section(ui, p, 3);
        // Zuletzt zusammen gespielt
        let mt = self.profile_data(p, s).1;
        let (list, done, wanted) = (&mt.0, mt.1, mt.2);
        let mut open: Option<(String, String)> = None;
        self.psection(ui, format!("mates-{id}"), 3, "Zuletzt zusammen gespielt", None, |me, ui| {
            if done < wanted && list.is_empty() {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0).color(MUTED));
                    ui.label(rt(format!("Lade gemeinsame Spiele … {done}/{wanted}")).size(12.0).color(MUTED));
                });
            } else if list.is_empty() {
                ui.label(rt("Keine wiederkehrenden Mitspieler in den letzten Spielen.").size(12.0).color(MUTED));
            }
            for (i, (pu, na, n, w)) in list.iter().enumerate() {
                let t = me.appear(ui, ("mate", id.clone(), pu.clone()), 0.25 + i as f64 * 0.05, 0.35);
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr(&(format!("{na} – Profil öffnen"))));
                let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.15);
                let rect = rect.translate(vec2((1.0 - t) * 16.0 + hv * 3.0, 0.0));
                let mut pa = ui.painter().clone();
                pa.multiply_opacity(t);
                pa.rect_filled(rect, CornerRadius::same(8), alpha(CARD2, (hv * 255.0) as u8));
                let av = [ACCENT, TEAL, WIN, GOLD, GOOD, LOSS][(crate::mock::seed(pu) % 6) as usize];
                let c = pos2(rect.left() + 20.0, rect.center().y);
                pa.circle_filled(c, 14.0, alpha(av, 60));
                pa.circle_stroke(c, 14.0, Stroke::new(1.0, av));
                let initial = na.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                pa.text(c, Align2::CENTER_CENTER, tr(&(initial)), FontId::proportional(13.0), TEXT);
                let shown = na.split('#').next().unwrap_or(na);
                pa.text(pos2(rect.left() + 42.0, rect.center().y - 8.0), Align2::LEFT_CENTER, tr(&(shown)), FontId::proportional(13.0), TEXT);
                pa.text(pos2(rect.left() + 42.0, rect.center().y + 8.0), Align2::LEFT_CENTER, tr(&(format!("{n} Spiele zusammen"))), FontId::proportional(11.0), MUTED);
                let wr = *w as f32 * 100.0 / (*n).max(1) as f32;
                pa.text(pos2(rect.right() - 8.0, rect.center().y - 8.0), Align2::RIGHT_CENTER, tr(&(format!("{wr:.0}%"))), FontId::proportional(13.0), wr_color(wr));
                pa.text(pos2(rect.right() - 8.0, rect.center().y + 8.0), Align2::RIGHT_CENTER, tr(&(format!("{w}S {}N", n - w))), FontId::proportional(11.0), MUTED);
                if resp.clicked() {
                    open = Some((pu.clone(), na.clone()));
                }
            }
        });
        if let Some((pu, na)) = open {
            self.open_player(&pu, &na, None);
        }
        // Aktivität
        let hours = sm.hours;
        let games = sm.games;
        self.psection(ui, format!("act-{id}"), 4, "Aktivität", None, |me, ui| {
            ui.label(rt(format!("Wann gespielt wird (Ortszeit, letzte {games} Spiele)")).size(11.5).color(MUTED));
            ui.add_space(4.0);
            let t = me.appear(ui, ("heat", id.clone()), 0.3, 0.9);
            heatmap(ui, &hours, t);
        });
    }

    pub(super) fn rank_block(&mut self, ui: &mut Ui, key: &str, label: &str, r: Option<&RankInfo>, big: bool) {
        let t = self.appear(ui, ("rank", key.to_string()), 0.1, 0.8);
        let crest = if big { 64.0 } else { 46.0 };
        ui.horizontal(|ui| {
            let (cr, _) = ui.allocate_exact_size(vec2(crest, crest), Sense::hover());
            tier_crest(ui.painter(), cr, r.map(|r| r.tier.as_str()).unwrap_or(""), r.map(|r| r.division.as_str()).unwrap_or(""), t);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(rt(label).size(11.5).color(MUTED));
                match r {
                    Some(r) => {
                        ui.label(rt(tier_full(&r.tier, &r.division)).size(if big { 19.0 } else { 15.0 }).strong().color(rgb(stats::tier_color(&r.tier))));
                        ui.label(rt(format!("{} LP", r.lp)).size(12.5).color(SUB));
                    }
                    None => {
                        ui.label(rt("Ohne Rang").size(if big { 17.0 } else { 14.0 }).strong().color(MUTED));
                        ui.label(rt("Noch nicht platziert").size(11.5).color(MUTED));
                    }
                }
            });
            if let Some(r) = r {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.allocate_ui_with_layout(vec2(84.0, crest), Layout::top_down(Align::Max), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add_space(4.0);
                        ui.label(rt(format!("{:.0}%", r.winrate())).size(if big { 17.0 } else { 14.0 }).strong().color(wr_color(r.winrate())));
                        ui.label(rt(format!("{}S {}N", r.wins, r.losses)).size(11.5).color(MUTED));
                    });
                });
            }
        });
        if let Some(r) = r {
            let apex = matches!(r.tier.as_str(), "MASTER" | "GRANDMASTER" | "CHALLENGER");
            let col = rgb(stats::tier_color(&r.tier));
            let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), if big { 6.0 } else { 4.0 }), Sense::hover());
            ui.painter().rect_filled(track, CornerRadius::same(3), CARD2);
            let frac = if apex { 1.0 } else { r.lp.clamp(0, 100) as f32 / 100.0 };
            let fill = Rect::from_min_size(track.min, vec2(track.width() * frac * t, track.height()));
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(fill.left_top(), alpha(col, 110));
            mesh.colored_vertex(fill.right_top(), col);
            mesh.colored_vertex(fill.right_bottom(), col);
            mesh.colored_vertex(fill.left_bottom(), alpha(col, 110));
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            ui.painter().add(egui::Shape::mesh(mesh));
            if big && !apex {
                let next = stats::rank_score(&r.tier, &r.division, 0) + 100;
                let (nt, nd, _) = crate::history::from_score(next);
                ui.label(rt(format!("Noch {} LP bis {}", (100 - r.lp).max(0), tier_full(&nt, &nd))).size(11.0).color(MUTED));
            }
        }
    }

    fn champ_perf_row(&mut self, ui: &mut Ui, p: &PlayerStats, c: &stats::ChampRecord, i: usize) {
        let t = self.appear(ui, ("perf", p.puuid.clone(), c.champion), 0.15 + i as f64 * 0.05, 0.35);
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.15);
            let rect = rect.translate(vec2((1.0 - t) * 16.0, 0.0));
            ui.painter().rect_filled(rect, CornerRadius::same(8), alpha(CARD2, (hv * 255.0) as u8));
            let wr = c.winrate();
            let bar = Rect::from_min_size(pos2(rect.left() + 48.0, rect.bottom() - 5.0), vec2((rect.width() - 56.0) * wr / 100.0 * t, 2.5));
            ui.painter().rect_filled(bar, CornerRadius::same(1), alpha(wr_color(wr), 150));
            let mut ch = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
            self.champ_icon(&mut ch, c.champion, 34.0);
            ch.allocate_ui_with_layout(vec2(118.0, 36.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(egui::Label::new(rt(ddragon::champion_name(c.champion)).size(13.5).strong().color(TEXT)).truncate());
                let m = p.mastery_of(c.champion).map(|(l, pts)| format!(" · M{l} {}k", pts / 1000)).unwrap_or_default();
                ui.label(rt(format!("{} Spiele{m}", c.games)).size(11.0).color(MUTED));
            });
            ch.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.allocate_ui_with_layout(vec2(54.0, 36.0), Layout::top_down(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(rt(format!("{wr:.0}%")).size(13.5).strong().color(wr_color(wr)));
                    ui.label(rt(format!("{}S {}N", c.wins, c.games - c.wins)).size(10.5).color(MUTED));
                });
                ui.allocate_ui_with_layout(vec2(62.0, 36.0), Layout::top_down(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(rt(format!("{:.2}", c.kda())).size(13.0).strong().color(kda_color(c.kda())));
                    ui.label(rt("KDA").size(10.5).color(MUTED));
                });
            });
        });
    }

    fn overview_right(&mut self, ui: &mut Ui, s: &Shared, p: &PlayerStats, sm: &Summary) {
        let id = p.puuid.clone();
        let title = format!("Letzte {} Spiele", sm.games);
        let (games, wins, k, d, a) = (sm.games, sm.wins, sm.kills, sm.deaths, sm.assists);
        let kp = (sm.kp_n > 0).then(|| sm.kp_sum / sm.kp_n as f32 * 100.0);
        let cs = (sm.rift > 0).then(|| sm.cs_min_sum / sm.rift as f32);
        let roles = sm.roles;
        let rift = sm.rift;
        let classes = sm.classes.clone();
        self.psection(ui, format!("sum-{id}"), 0, &title, None, |me, ui| {
            let t = me.appear(ui, ("donut", id.clone()), 0.15, 1.0);
            ui.horizontal_top(|ui| {
                // Siegquote als Ring
                let (r, _) = ui.allocate_exact_size(vec2(112.0, 112.0), Sense::hover());
                let frac = wins as f32 / games.max(1) as f32;
                donut(ui.painter(), r.center(), 46.0, 11.0, frac, t);
                ui.painter().text(r.center() - vec2(0.0, 7.0), Align2::CENTER_CENTER, tr(&(format!("{:.0}%", frac * 100.0 * t))), FontId::proportional(22.0), wr_color(frac * 100.0));
                ui.painter().text(r.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, tr("Siegquote"), FontId::proportional(10.5), MUTED);
                ui.add_space(10.0);
                ui.allocate_ui_with_layout(vec2(168.0, 112.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add_space(6.0);
                    ui.label(rt(format!("{wins}S {}N", games - wins)).size(12.0).color(MUTED));
                    ui.label(rt(format!("{:.1} / {:.1} / {:.1}", avg(k, games), avg(d, games), avg(a, games))).size(17.0).strong().color(TEXT));
                    let kda = (k + a) as f32 / d.max(1) as f32;
                    ui.label(rt(format!("{kda:.2}:1 KDA")).size(14.0).strong().color(kda_color(kda)));
                    ui.label(rt(match kp {
                        Some(v) => format!("Kill-Beteiligung {v:.0}%"),
                        None => "Kill-Beteiligung …".into(),
                    })
                    .size(12.0)
                    .color(SUB));
                    if let Some(c) = cs {
                        ui.label(rt(format!("{c:.1} CS pro Minute (Kluft)")).size(12.0).color(SUB));
                    }
                });
                ui.add_space(8.0);
                // Rollen
                ui.allocate_ui_with_layout(vec2(176.0, 112.0), Layout::top_down(Align::Min), |ui| {
                    ui.label(rt("Bevorzugte Rolle").size(11.5).color(MUTED));
                    let (area, resp) = ui.allocate_exact_size(vec2(170.0, 88.0), Sense::hover());
                    if rift == 0 {
                        ui.painter().text(area.center(), Align2::CENTER_CENTER, tr("Keine Spiele auf der Kluft"), FontId::proportional(11.0), MUTED);
                    } else {
                        let maxn = roles.iter().map(|r| r.0).max().unwrap_or(1).max(1) as f32;
                        let top = roles.iter().enumerate().max_by_key(|(_, r)| r.0).map(|(i, _)| i).unwrap_or(0);
                        let bw = 22.0;
                        let gap = (area.width() - bw * 5.0) / 5.0;
                        let base = area.bottom() - 16.0;
                        let maxh = area.height() - 32.0;
                        let mut tip = None;
                        for (i, (n, w)) in roles.iter().enumerate() {
                            let x = area.left() + gap / 2.0 + i as f32 * (bw + gap);
                            let track = Rect::from_min_max(pos2(x, base - maxh), pos2(x + bw, base));
                            ui.painter().rect_filled(track, CornerRadius::same(4), CARD2);
                            let h = maxh * (*n as f32 / maxn) * t;
                            let col = if i == top { ACCENT } else { alpha(ACCENT, 120) };
                            if *n > 0 {
                                ui.painter().rect_filled(Rect::from_min_max(pos2(x, base - h), pos2(x + bw, base)), CornerRadius::same(4), col);
                                ui.painter().text(pos2(x + bw / 2.0, base - h - 2.0), Align2::CENTER_BOTTOM, tr(&(format!("{:.0}", *n as f32 * 100.0 / rift as f32))), FontId::proportional(9.5), SUB);
                            }
                            ui.painter().text(pos2(x + bw / 2.0, base + 3.0), Align2::CENTER_TOP, tr(&(POS_SHORT[i])), FontId::proportional(10.0), if i == top { TEXT } else { MUTED });
                            if resp.hover_pos().is_some_and(|hp| hp.x >= x - gap / 2.0 && hp.x < x + bw + gap / 2.0) {
                                tip = Some(format!("{}: {n} Spiele · {:.0}% Siege", POSITIONS[i], *w as f32 * 100.0 / (*n).max(1) as f32));
                            }
                        }
                        if let Some(tx) = tip {
                            resp.on_hover_text(tr(&(tx)));
                        }
                    }
                });
                ui.add_space(8.0);
                // Klassen
                let cw = ui.available_width().max(150.0);
                ui.allocate_ui_with_layout(vec2(cw, 112.0), Layout::top_down(Align::Min), |ui| {
                    ui.label(rt("Spielstil (Champion-Klassen)").size(11.5).color(MUTED));
                    ui.add_space(2.0);
                    for (i, (name, n, w)) in classes.iter().take(4).enumerate() {
                        let share = *n as f32 / games.max(1) as f32;
                        let (row, resp) = ui.allocate_exact_size(vec2(cw, 20.0), Sense::hover());
                        ui.painter().text(row.left_center(), Align2::LEFT_CENTER, tr(&(*name)), FontId::proportional(12.0), SUB);
                        let track = Rect::from_min_size(pos2(row.left() + 84.0, row.center().y - 3.0), vec2((cw - 124.0).max(30.0), 6.0));
                        ui.painter().rect_filled(track, CornerRadius::same(3), CARD2);
                        let ti = ((t * 1.4) - i as f32 * 0.12).clamp(0.0, 1.0);
                        ui.painter().rect_filled(Rect::from_min_size(track.min, vec2(track.width() * share * ti, 6.0)), CornerRadius::same(3), lerp_color(TEAL, ACCENT_LIGHT, i as f32 / 3.0));
                        ui.painter().text(row.right_center(), Align2::RIGHT_CENTER, tr(&(format!("{:.0}%", share * 100.0))), FontId::proportional(11.5), TEXT);
                        resp.on_hover_text(tr(&(format!("{name}: {n} Spiele · {:.0}% Siege", *w as f32 * 100.0 / (*n).max(1) as f32))));
                    }
                    if classes.is_empty() {
                        ui.label(rt("–").color(MUTED));
                    }
                });
            });
        });
        self.match_list(ui, s, p);
    }

    fn match_list(&mut self, ui: &mut Ui, s: &Shared, p: &PlayerStats) {
        self.drawn.profile_sections += 1;
        let off = self.tz_offset;
        let today = local_day_hour(crate::history::now_ms(), off).0;
        ui.horizontal(|ui| {
            ui.label(rt("Spielverlauf").size(15.0).strong().color(TEXT));
        });
        ui.add_space(4.0);
        if p.games.is_empty() {
            ui.label(rt("Keine Spiele gefunden.").color(MUTED));
            return;
        }
        let shown: Vec<GameRow> = p.games.iter().take(self.profile_games).cloned().collect();
        let mut idx = 0usize;
        let mut i = 0;
        while i < shown.len() {
            let day = local_day_hour(shown[i].created_ms, off).0;
            let mut j = i;
            while j < shown.len() && local_day_hour(shown[j].created_ms, off).0 == day {
                j += 1;
            }
            let group = &shown[i..j];
            let counted: Vec<&GameRow> = group.iter().filter(|g| !g.remake()).collect();
            let w = counted.iter().filter(|g| g.win).count();
            let (k, d, a) = counted.iter().fold((0, 0, 0), |acc, g| (acc.0 + g.kills, acc.1 + g.deaths, acc.2 + g.assists));
            let kda = (k + a) as f32 / d.max(1) as f32;
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(rt(day_label(day, today)).size(13.0).strong().color(SUB));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(rt(format!("{kda:.2} KDA")).size(11.5).color(kda_color(kda)));
                    ui.label(rt(format!("{w}S {}N", counted.len() - w)).size(11.5).color(MUTED));
                });
            });
            for g in group {
                self.match_card(ui, s, p, g, idx);
                idx += 1;
            }
            i = j;
        }
        if p.games.len() > self.profile_games {
            ui.add_space(6.0);
            let rest = p.games.len() - self.profile_games;
            if ui.add(egui::Button::new(rt(format!("Weitere Spiele anzeigen ({rest})")).size(13.0).color(SUB)).fill(CARD2).min_size(vec2(ui.available_width(), 34.0))).clicked() {
                let more: Vec<i64> = p.games.iter().skip(self.profile_games).take(MATCHES_STEP).map(|g| g.game_id).collect();
                self.profile_games += MATCHES_STEP;
                self.send(Cmd::LoadGames(more));
            }
        }
    }

    fn match_card(&mut self, ui: &mut Ui, s: &Shared, p: &PlayerStats, g: &GameRow, idx: usize) {
        self.drawn.match_cards += 1;
        let t_in = self.appear(ui, ("mcard", p.puuid.clone(), g.game_id), idx.min(12) as f64 * 0.04 + 0.1, 0.35);
        let open = self.open_game == Some(g.game_id);
        let det = detail(s, g.game_id).cloned();
        let mut open_pl: Option<(String, String)> = None;
        ui.scope(|ui| {
            ui.multiply_opacity(t_in);
            let h = 84.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
            let (col, label) = if g.remake() { (MUTED, "Remake") } else if g.win { (WIN, "Sieg") } else { (LOSS, "Niederlage") };
            let hv = ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered() || open, 0.15);
            let rect = rect.translate(vec2((1.0 - t_in) * 24.0, -hv * 1.5));
            if hv > 0.01 {
                ui.painter().add(egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha((hv * 90.0) as u8) }.as_shape(rect, CornerRadius::same(10)));
            }
            // Ergebnisfarbe läuft von links nach rechts aus
            ui.painter().rect_filled(rect, CornerRadius::same(10), CARD);
            let strong = alpha(col, (46.0 + hv * 22.0) as u8);
            ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(14.0, h)), CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 }, strong);
            let fade = Rect::from_min_max(pos2(rect.left() + 14.0, rect.top()), pos2(rect.left() + rect.width() * 0.62, rect.bottom()));
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(fade.left_top(), strong);
            mesh.colored_vertex(fade.right_top(), alpha(col, (6.0 + hv * 10.0) as u8));
            mesh.colored_vertex(fade.right_bottom(), alpha(col, (6.0 + hv * 10.0) as u8));
            mesh.colored_vertex(fade.left_bottom(), strong);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            ui.painter().add(egui::Shape::mesh(mesh));
            ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(4.0, h)), CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 }, col);
            if open {
                ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, alpha(col, 160)), egui::StrokeKind::Inside);
            }
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                if open {
                    self.open_game = None;
                } else {
                    self.open_game = Some(g.game_id);
                    self.send(Cmd::LoadGame(g.game_id));
                }
            }
            if open && self.screenshot.is_some() {
                resp.scroll_to_me(Some(Align::Min));
            }
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(14.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
            c.spacing_mut().item_spacing.x = 6.0;
            c.allocate_ui_with_layout(vec2(98.0, 66.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(rt(label).size(13.5).strong().color(col));
                ui.add(egui::Label::new(rt(stats::queue_name(g.queue_id, &g.mode)).size(11.0).color(SUB)).truncate());
                ui.label(rt(ago(g.created_ms)).size(10.5).color(MUTED));
                ui.label(rt(format!("{}:{:02} min", g.duration_s / 60, g.duration_s % 60)).size(10.5).color(MUTED));
            });
            let r = self.champ_icon(&mut c, g.champion, 52.0);
            // Ring in der Ergebnisfarbe um den Champion
            c.painter().rect_stroke(r.rect.expand(1.0), CornerRadius::same(10), Stroke::new(2.0, col), egui::StrokeKind::Outside);
            if g.champ_level > 0 {
                let lb = Rect::from_center_size(r.rect.right_bottom() - vec2(6.0, 6.0), vec2(20.0, 15.0));
                c.painter().rect_filled(lb, CornerRadius::same(7), BG);
                c.painter().text(lb.center(), Align2::CENTER_CENTER, tr(&(g.champ_level.to_string())), FontId::proportional(10.0), TEXT);
            }
            c.allocate_ui_with_layout(vec2(22.0, 52.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                self.spell_icon(ui, g.spells.0, 22.0);
                self.spell_icon(ui, g.spells.1, 22.0);
            });
            let kp = det.as_ref().and_then(|d| kill_share(d, &p.puuid));
            c.allocate_ui_with_layout(vec2(108.0, 66.0), Layout::top_down(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let mut job = egui::text::LayoutJob::default();
                let f = |c: Color32| egui::TextFormat { font_id: FontId::proportional(16.0), color: c, ..Default::default() };
                job.append(&g.kills.to_string(), 0.0, f(TEXT));
                job.append(" / ", 0.0, f(MUTED));
                job.append(&g.deaths.to_string(), 0.0, f(LOSS));
                job.append(" / ", 0.0, f(MUTED));
                job.append(&g.assists.to_string(), 0.0, f(TEXT));
                ui.label(job);
                ui.label(rt(format!("{:.2}:1 KDA", g.kda())).size(12.0).strong().color(kda_color(g.kda())));
                if let Some(kp) = kp {
                    ui.label(rt(format!("Kill-Bet. {:.0}%", kp * 100.0)).size(10.5).color(MUTED));
                }
            });
            c.allocate_ui_with_layout(vec2(112.0, 66.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(rt(format!("{} CS ({:.1}/Min)", g.cs, g.cs_per_min())).size(11.5).color(SUB));
                if g.gold > 0 {
                    ui.label(rt(format!("{:.0} Gold/Min", g.gold_per_min())).size(10.5).color(MUTED));
                }
                if g.damage > 0 {
                    ui.label(rt(format!("{:.0} Schaden/Min", g.dmg_per_min())).size(10.5).color(MUTED));
                }
            });
            // Items in zwei Reihen
            c.allocate_ui_with_layout(vec2(4.0 * 25.0, 52.0), Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                for slot in 0..7 {
                    match g.items.get(slot) {
                        Some(it) => {
                            self.item_icon(ui, *it, 22.0);
                        }
                        None => {
                            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                            ui.painter().rect_filled(r, CornerRadius::same(4), alpha(CARD2, 200));
                        }
                    }
                }
            });
            // Teilnehmer
            if let Some(d) = &det {
                if c.available_width() > 210.0 {
                    c.add_space(4.0);
                    for team in d.teams.iter().take(2) {
                        c.allocate_ui_with_layout(vec2(96.0, 66.0), Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.spacing_mut().interact_size.y = 12.0;
                            for pl in team.players.iter().take(5) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    self.champ_icon(ui, pl.champion, 12.0);
                                    let mine = pl.puuid == p.puuid;
                                    let shown = pl.name.split('#').next().unwrap_or(&pl.name).to_string();
                                    let r = ui.add(egui::Label::new(rt(shown).size(10.5).color(if mine { GOLD } else { MUTED })).truncate().sense(Sense::click()));
                                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr(&(format!("{} – Profil öffnen", pl.name)))).clicked() && !mine {
                                        open_pl = Some((pl.puuid.clone(), pl.name.clone()));
                                    }
                                });
                            }
                        });
                    }
                }
            }
            c.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let rot = ui.ctx().animate_bool_with_time(resp.id.with("chev"), open, 0.2);
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                let cc = r.center();
                let a = rot * FRAC_PI_2;
                let pts = [vec2(-3.0, -5.0), vec2(3.0, 0.0), vec2(-3.0, 5.0)].map(|v| cc + vec2(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos()));
                ui.painter().add(egui::Shape::line(pts.to_vec(), Stroke::new(1.8, MUTED)));
            });
            ui.add_space(4.0);
            if open {
                self.scoreboard(ui, s, g.game_id, &p.puuid);
                ui.add_space(6.0);
            }
        });
        if let Some((pu, na)) = open_pl {
            self.open_player(&pu, &na, None);
        }
    }

    // --------------------------------------------------- Champion-Pool ----

    fn champion_pool(&mut self, ui: &mut Ui, p: &PlayerStats) {
        self.drawn.profile_sections += 1;
        let mut roles = [(0usize, 0usize); 5];
        for g in p.counted() {
            if let Some(pos) = g.position {
                roles[pos].0 += 1;
                roles[pos].1 += g.win as usize;
            }
        }
        if self.pool_role > 0 && roles[self.pool_role - 1].0 == 0 {
            self.pool_role = 0;
        }
        let all = p.record();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for i in 0..6 {
                let (name, n, w) = if i == 0 { ("Alle Spiele", all.games, all.wins) } else { (POSITIONS[i - 1], roles[i - 1].0, roles[i - 1].1) };
                if i > 0 && n == 0 {
                    continue;
                }
                let t = self.appear(ui, ("role", p.puuid.clone(), i), i as f64 * 0.05, 0.35);
                let (rect, resp) = ui.allocate_exact_size(vec2(158.0, 66.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let sel = self.pool_role == i;
                let sa = ui.ctx().animate_bool_with_time(resp.id.with("sel"), sel, 0.2);
                let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.15);
                let mut pa = ui.painter().clone();
                pa.multiply_opacity(t);
                let rect = rect.translate(vec2(0.0, (1.0 - t) * 10.0 - hv * 2.0));
                pa.rect_filled(rect, CornerRadius::same(10), lerp_color(CARD, lerp_color(CARD, ACCENT, 0.18), sa.max(hv * 0.5)));
                pa.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, lerp_color(Color32::from_rgb(0x23, 0x2a, 0x3a), ACCENT, sa)), egui::StrokeKind::Inside);
                let wr = w as f32 * 100.0 / n.max(1) as f32;
                pa.text(rect.left_top() + vec2(12.0, 12.0), Align2::LEFT_TOP, tr(&(name)), FontId::proportional(13.5), TEXT);
                pa.text(rect.left_bottom() + vec2(12.0, -12.0), Align2::LEFT_BOTTOM, tr(&(format!("{n} Spiele · {w}S {}N", n - w))), FontId::proportional(11.0), MUTED);
                pa.text(rect.right_top() + vec2(-12.0, 12.0), Align2::RIGHT_TOP, tr(&(format!("{wr:.0}%"))), FontId::proportional(16.0), wr_color(wr));
                if resp.clicked() {
                    self.pool_role = i;
                }
            }
        });
        ui.add_space(4.0);
        let note = if self.pool_role == 0 { "Alle Warteschlangen. Rollen gibt es nur auf der Kluft der Beschwörer.".to_string() } else { format!("Nur Spiele als {} auf der Kluft.", POSITIONS[self.pool_role - 1]) };
        ui.label(rt(note).size(11.5).color(MUTED));
        ui.add_space(10.0);
        // Champions sammeln
        #[derive(Default)]
        struct Agg {
            n: usize,
            w: usize,
            k: i64,
            d: i64,
            a: i64,
            cs: f32,
            rift: usize,
        }
        let role = self.pool_role;
        let mut agg: HashMap<i64, Agg> = HashMap::new();
        for g in p.counted().filter(|g| role == 0 || g.position == Some(role - 1)) {
            let e = agg.entry(g.champion).or_default();
            e.n += 1;
            e.w += g.win as usize;
            e.k += g.kills;
            e.d += g.deaths;
            e.a += g.assists;
            if stats::is_rift(g.queue_id) {
                e.cs += g.cs_per_min();
                e.rift += 1;
            }
        }
        let mut list: Vec<(i64, Agg)> = agg.into_iter().collect();
        list.sort_by(|a, b| b.1.n.cmp(&a.1.n).then(b.1.w.cmp(&a.1.w)).then(a.0.cmp(&b.0)));
        if list.is_empty() {
            ui.label(rt("Keine Spiele in dieser Auswahl.").color(MUTED));
            return;
        }
        let pu = p.puuid.clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for (i, (champ, a)) in list.iter().enumerate() {
                self.drawn.pool_cards += 1;
                let t = self.appear(ui, ("pool", pu.clone(), role, *champ), 0.1 + i.min(16) as f64 * 0.035, 0.35);
                let (rect, resp) = ui.allocate_exact_size(vec2(164.0, 188.0), Sense::hover());
                let hv = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.15);
                let rect = rect.translate(vec2(0.0, (1.0 - t) * 14.0 - hv * 3.0));
                let mut pa = ui.painter().clone();
                pa.multiply_opacity(t);
                if hv > 0.01 {
                    pa.add(egui::Shadow { offset: [0, 6], blur: 16, spread: 0, color: Color32::from_black_alpha((hv * 100.0) as u8) }.as_shape(rect, CornerRadius::same(12)));
                }
                let wr = a.w as f32 * 100.0 / a.n.max(1) as f32;
                pa.rect_filled(rect, CornerRadius::same(12), CARD);
                pa.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, lerp_color(Color32::from_rgb(0x23, 0x2a, 0x3a), wr_color(wr), hv * 0.7)), egui::StrokeKind::Inside);
                let mut ch = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(10.0)).layout(Layout::top_down(Align::Center)));
                ch.multiply_opacity(t);
                ch.spacing_mut().item_spacing.y = 2.0;
                self.champ_icon(&mut ch, *champ, 56.0);
                ch.add_space(2.0);
                ch.add(egui::Label::new(rt(ddragon::champion_name(*champ)).size(14.0).strong().color(TEXT)).truncate());
                ch.label(rt(format!("{wr:.0}%")).size(19.0).strong().color(wr_color(wr)));
                ch.label(rt(format!("{}S {}N · {} Spiele", a.w, a.n - a.w, a.n)).size(11.0).color(MUTED));
                let kda = (a.k + a.a) as f32 / a.d.max(1) as f32;
                ch.label(rt(format!("{kda:.2} KDA · Ø {:.1}/{:.1}/{:.1}", avg(a.k, a.n), avg(a.d, a.n), avg(a.a, a.n))).size(11.0).color(kda_color(kda)));
                let extra = match (a.rift > 0, p.mastery_of(*champ)) {
                    (true, Some((l, pts))) => format!("{:.1} CS/Min · M{l} {}k", a.cs / a.rift as f32, pts / 1000),
                    (true, None) => format!("{:.1} CS/Min", a.cs / a.rift as f32),
                    (false, Some((l, pts))) => format!("Mastery {l} · {}k", pts / 1000),
                    (false, None) => String::new(),
                };
                if !extra.is_empty() {
                    let main = p.mastery_of(*champ).is_some_and(|m| m.1 >= stats::MAIN_THRESHOLD);
                    ch.label(rt(extra).size(10.5).color(if main { GOLD } else { MUTED }));
                }
                let full = rect.width() - 24.0;
                pa.rect_filled(Rect::from_min_size(pos2(rect.left() + 12.0, rect.bottom() - 9.0), vec2(full, 3.0)), CornerRadius::same(2), CARD2);
                pa.rect_filled(Rect::from_min_size(pos2(rect.left() + 12.0, rect.bottom() - 9.0), vec2(full * wr / 100.0 * t, 3.0)), CornerRadius::same(2), wr_color(wr));
            }
        });
    }

    // ------------------------------------------------------- LP-Verlauf ----

    fn lp_tab(&mut self, ui: &mut Ui, p: &PlayerStats, own: bool) {
        let id = p.puuid.clone();
        if !own {
            self.psection(ui, format!("lpno-{id}"), 0, "LP-Verlauf", None, |_, ui| {
                ui.label(rt("LP-Verlauf gibt es nur für dein eigenes Konto.").size(12.5).color(MUTED));
            });
            return;
        }
        let pts = p.lp_history.clone();
        let off = self.tz_offset;
        let solo = p.solo.clone();
        self.psection(ui, format!("lpchart-{id}"), 0, "Rang-Verlauf Solo/Duo", None, |me, ui| {
            if pts.len() >= 2 {
                me.drawn.lp_chart = true;
                let t = me.appear(ui, ("lpbig", id.clone()), 0.15, 1.4);
                lp_chart(ui, &pts, 300.0, true, t, off);
            } else {
                me.rank_block(ui, &format!("lpsolo-{id}"), "Solo/Duo", solo.as_ref(), true);
                ui.add_space(6.0);
                ui.label(rt("Noch kein Verlauf – er wächst mit jedem Spiel.").size(12.5).color(MUTED));
            }
        });
        if pts.len() >= 2 {
            let hi = pts.iter().max_by_key(|x| x.score()).unwrap().clone();
            let lo = pts.iter().min_by_key(|x| x.score()).unwrap().clone();
            let d = pts.last().unwrap().score() - pts[0].score();
            let (day0, _) = local_day_hour(pts[0].t_ms, off);
            let t = self.appear(ui, ("lptiles", id.clone()), 0.3, 0.4);
            ui.scope(|ui| {
                ui.multiply_opacity(t);
                ui.horizontal_wrapped(|ui| {
                    tile(ui, "Höchster Stand", &tier_full(&hi.tier, &hi.division), &format!("{} LP", hi.lp), rgb(stats::tier_color(&hi.tier)));
                    tile(ui, "Tiefster Stand", &tier_full(&lo.tier, &lo.division), &format!("{} LP", lo.lp), rgb(stats::tier_color(&lo.tier)));
                    tile(ui, "Veränderung", &format!("{}{d} LP", if d >= 0 { "+" } else { "" }), &format!("seit {}", date_short(day0)), if d >= 0 { GOOD } else { LOSS });
                    tile(ui, "Aufgezeichnet", &format!("{}", pts.len()), "Stände", SUB);
                });
            });
            ui.add_space(10.0);
            self.psection(ui, format!("lplist-{id}"), 2, "Letzte Änderungen", None, |me, ui| {
                let n = pts.len();
                for (k, i) in (1..n).rev().take(10).enumerate() {
                    let (a, b) = (&pts[i - 1], &pts[i]);
                    let delta = b.score() - a.score();
                    let t = me.appear(ui, ("lprow", id.clone(), i), 0.35 + k as f64 * 0.04, 0.3);
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                    let row = row.translate(vec2((1.0 - t) * 14.0, 0.0));
                    let mut pa = ui.painter().clone();
                    pa.multiply_opacity(t);
                    let (day, hour) = local_day_hour(b.t_ms, off);
                    pa.text(row.left_center(), Align2::LEFT_CENTER, tr(&(format!("{} {hour} Uhr", date_short(day)))), FontId::proportional(12.0), MUTED);
                    pa.text(row.left_center() + vec2(110.0, 0.0), Align2::LEFT_CENTER, tr(&(format!("{} · {} LP", tier_full(&b.tier, &b.division), b.lp))), FontId::proportional(12.5), rgb(stats::tier_color(&b.tier)));
                    let (txt, col) = if delta >= 0 { (format!("+{delta} LP"), GOOD) } else { (format!("{delta} LP"), LOSS) };
                    let pill = Rect::from_min_size(pos2(row.right() - 70.0, row.center().y - 9.0), vec2(70.0, 18.0));
                    pa.rect_filled(pill, CornerRadius::same(9), alpha(col, 34));
                    pa.text(pill.center(), Align2::CENTER_CENTER, tr(&(txt)), FontId::proportional(11.5), col);
                }
            });
        }
        ui.label(rt(format!("Der League-Client speichert keinen LP-Verlauf. LUMA schreibt deinen Solo/Duo-Rang bei jedem Laden deines Profils mit ({}).", crate::settings::app_dir().join("lp_history.json").display())).size(11.0).color(MUTED));
    }
}

// ---------------------------------------------------------------- Heute ----

/// Bilanz des heutigen Tages (Ortszeit) aus den eigenen Spielen und dem LP-Verlauf.
pub(super) struct Today<'a> {
    /// Spiele von heute, ältestes zuerst.
    pub games: Vec<&'a GameRow>,
    pub wins: usize,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub minutes: i64,
    /// Solo/Duo-LP seit dem letzten Stand vor heute (Auf- und Abstiege eingerechnet).
    pub lp: Option<i64>,
    /// Niederlagen in Folge am Ende des Tages.
    pub loss_streak: usize,
}

/// Ab so vielen Niederlagen in Folge an einem Tag schlägt LUMA eine Pause vor (geschätzt).
pub const TILT_LOSSES: usize = 3;
/// Warteschlange Solo/Duo (Riot-Warteschlangen-ID).
const SOLO_QUEUE: i64 = 420;

pub(super) fn today_summary(p: &PlayerStats, off: i32, now_ms: i64) -> Today<'_> {
    let today = local_day_hour(now_ms, off).0;
    let day = |ms: i64| local_day_hour(ms, off).0;
    let mut games: Vec<&GameRow> = p.games.iter().filter(|g| day(g.created_ms) == today).collect();
    games.sort_by_key(|g| g.created_ms);
    let wins = games.iter().filter(|g| g.win).count();
    let (kills, deaths, assists) = games.iter().fold((0, 0, 0), |a, g| (a.0 + g.kills, a.1 + g.deaths, a.2 + g.assists));
    let minutes = games.iter().map(|g| g.duration_s).sum::<i64>() / 60;
    let loss_streak = games.iter().rev().take_while(|g| !g.win).count();
    let mut pts: Vec<&LpPoint> = p.lp_history.iter().collect();
    pts.sort_by_key(|x| x.t_ms);
    // nur wenn heute Solo/Duo (Warteschlange 420) gespielt wurde: Flex oder ARAM ändern diese LP nicht
    let solo_today = games.iter().any(|g| g.queue_id == SOLO_QUEUE);
    let lp = pts.last().filter(|cur| day(cur.t_ms) == today && solo_today).and_then(|cur| {
        let base = pts.iter().rev().find(|x| day(x.t_ms) < today).or_else(|| pts.iter().find(|x| day(x.t_ms) == today))?;
        Some(cur.score() - base.score())
    });
    Today { games, wins, kills, deaths, assists, minutes, lp, loss_streak }
}

fn play_time(minutes: i64) -> String {
    match minutes {
        0..=59 => format!("{minutes} Min gespielt"),
        _ => format!("{} Std {} Min gespielt", minutes / 60, minutes % 60),
    }
}

impl App {
    /// Karte „Heute“: Siege und Niederlagen, KDA, LP und die Form des Tages.
    /// Nur für das eigene Konto und nur, wenn heute schon gespielt wurde.
    pub(super) fn today_card(&mut self, ui: &mut Ui, p: &PlayerStats) -> bool {
        let td = today_summary(p, self.tz_offset, crate::history::now_ms());
        if td.games.is_empty() {
            return false;
        }
        self.drawn.today_card = true;
        let n = td.games.len();
        let wr = td.wins as f32 * 100.0 / n as f32;
        let kda = (td.kills + td.assists) as f32 / td.deaths.max(1) as f32;
        let t = self.appear(ui, ("today", p.puuid.clone()), 0.0, 0.4);
        let shown: Vec<GameRow> = td.games.iter().rev().take(12).map(|g| (*g).clone()).collect();
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(vec2(150.0, 58.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(rt("HEUTE").size(11.0).strong().color(MUTED));
                        ui.label(rt(format!("{}S {}N", td.wins, n - td.wins)).size(21.0).strong().color(wr_color(wr)));
                        ui.label(rt(format!("{n} {} · {}", if n == 1 { "Spiel" } else { "Spiele" }, play_time(td.minutes))).size(11.0).color(SUB));
                    });
                    stat_col(ui, &format!("{wr:.0}%"), "Siegquote", wr_color(wr), 70.0);
                    stat_col(ui, &format!("{kda:.2}"), "Ø KDA", kda_color(kda), 60.0);
                    if let Some(lp) = td.lp {
                        let col = if lp > 0 { GOOD } else if lp < 0 { LOSS } else { SUB };
                        stat_col(ui, &format!("{lp:+} LP"), "Solo/Duo", col, 78.0);
                    }
                    // Form des Tages: jedes Spiel als Champion mit Sieg-/Niederlagen-Strich, neuestes rechts
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if n > shown.len() {
                            ui.label(rt(format!("+{}", n - shown.len())).size(11.0).color(MUTED));
                        }
                        for g in &shown {
                            let r = self.champ_icon(ui, g.champion, 30.0);
                            let col = if g.win { WIN } else { LOSS };
                            let bar = Rect::from_min_size(pos2(r.rect.left() + 3.0, r.rect.bottom() + 3.0), vec2(r.rect.width() - 6.0, 3.0));
                            ui.painter().rect_filled(bar, CornerRadius::same(2), col);
                            r.on_hover_text(tr(&(format!(
                                "{} · {} · {}/{}/{} · {}",
                                ddragon::champion_name(g.champion),
                                if g.win { "Sieg" } else { "Niederlage" },
                                g.kills,
                                g.deaths,
                                g.assists,
                                stats::queue_name(g.queue_id, &g.mode)
                            ))));
                        }
                    });
                });
                if td.loss_streak >= TILT_LOSSES {
                    ui.add_space(6.0);
                    ui.label(rt(format!("⚠ {} Niederlagen in Folge – eine kurze Pause hilft oft mehr als das nächste Spiel.", td.loss_streak)).size(12.0).color(GOLD));
                }
            });
        });
        ui.add_space(10.0);
        true
    }
}
