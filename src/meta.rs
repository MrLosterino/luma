//! Meta-Auswertungen aus LUMAs eigenen Spieldaten: Tier-Listen je Modus (und
//! Rolle) und die besten Augmente je Champion in ARAM: Mayhem.
//!
//! Datenquellen (alle lokal): jedes Spiel, das LUMA sieht (eigene Spiele und
//! die letzten Spiele aller Mitspieler und gesuchten Spieler), die übernommenen
//! LUMA-Daten und – falls eingerichtet – der eigene Community-Server. Es gibt
//! keine fremden Statistik-Server; die Listen werden mit jedem Spiel genauer.

use crate::builds::ItemDb;
use std::collections::HashMap;

/// Ab so vielen Spielen kommt ein Champion in die Tier-Liste.
pub const MIN_TIER_GAMES: u32 = 3;
/// Gewicht des Durchschnitts beim Glätten kleiner Stichproben (Spiele).
pub const PRIOR_GAMES: f64 = 10.0;
/// Abstand zur mittleren Siegquote (Prozentpunkte, geglättet) für S, A, B, C.
pub const TIER_EDGES: [f64; 4] = [4.0, 1.5, -1.5, -4.0];
pub const TIERS: [&str; 5] = ["S", "A", "B", "C", "D"];
/// Ab so vielen Spielen zählt ein Augment für einen Champion.
pub const MIN_AUGMENT_GAMES: u32 = 1;
/// Glättung der Augment-Siegquote zur Siegquote des Champions (Spiele).
pub const AUGMENT_PRIOR: f64 = 4.0;

/// Modi der Tier-Liste: (Modusgruppe, Name).
pub const MODES: [(&str, &str); 4] = [("SR", "Kluft (Normal & Ranked)"), ("ARAM", "ARAM"), ("KIWI", "ARAM: Mayhem"), ("ARENA", "Arena")];

#[derive(Clone, Debug)]
pub struct TierRow {
    pub champion: i64,
    pub games: u32,
    pub wins: u32,
    /// Geglättete Siegquote in Prozent.
    pub score: f64,
    /// 0 = S … 4 = D
    pub tier: usize,
}

impl TierRow {
    pub fn winrate(&self) -> f64 {
        self.wins as f64 * 100.0 / self.games.max(1) as f64
    }
}

#[derive(Clone, Debug, Default)]
pub struct TierList {
    pub rows: Vec<TierRow>,
    /// Spieler-Spiele (eine Zeile je Champion und Spiel) insgesamt.
    pub samples: u32,
    pub mean: f64,
    pub source: String,
}

/// Spiele und Siege je Champion für eine Modusgruppe (und optional eine Rolle).
pub fn champion_counts(db: &ItemDb, group: &str, role: Option<u8>) -> (HashMap<i64, (u32, u32)>, String) {
    let mut own: HashMap<i64, (u32, u32)> = HashMap::new();
    for s in db.samples.iter().filter(|s| s.g == group && role.is_none_or(|r| s.p == Some(r))) {
        let e = own.entry(s.c).or_default();
        e.0 += 1;
        e.1 += s.w as u32;
    }
    let own_total: u32 = own.values().map(|v| v.0).sum();
    let mut source = format!("{own_total} Spieler-Spiele aus deinen Daten");
    // Community-Server (nur ohne Rollenfilter): je Champion die größere Quelle
    // nehmen – eigene Spiele stecken dort meist schon drin.
    if role.is_none() {
        if let Some(c) = db.community.get(group) {
            if let Some(serde_json::Value::Object(m)) = c.get("champs") {
                let mut used = 0;
                for (k, v) in m {
                    let (Ok(id), Some(a)) = (k.parse::<i64>(), v.as_array()) else { continue };
                    let g = a.first().and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    let w = a.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    let e = own.entry(id).or_default();
                    if g > e.0 {
                        *e = (g, w);
                        used += 1;
                    }
                }
                if used > 0 {
                    source += &format!(" + Community-Server ({} Spiele)", c["games"].as_u64().unwrap_or(0));
                }
            }
        }
    }
    (own, source)
}

pub fn tier_list(db: &ItemDb, group: &str, role: Option<u8>) -> TierList {
    let (counts, source) = champion_counts(db, group, role);
    let samples: u32 = counts.values().map(|v| v.0).sum();
    let wins: u32 = counts.values().map(|v| v.1).sum();
    let mean = if samples > 0 { wins as f64 / samples as f64 } else { 0.5 };
    let mut rows: Vec<TierRow> = counts
        .into_iter()
        .filter(|(c, (g, _))| *c > 0 && *g >= MIN_TIER_GAMES)
        .map(|(champion, (games, wins))| {
            let score = (wins as f64 + PRIOR_GAMES * mean) / (games as f64 + PRIOR_GAMES) * 100.0;
            let d = score - mean * 100.0;
            let tier = TIER_EDGES.iter().position(|e| d >= *e).unwrap_or(4);
            TierRow { champion, games, wins, score, tier }
        })
        .collect();
    rows.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then(b.games.cmp(&a.games)));
    TierList { rows, samples, mean: mean * 100.0, source }
}

#[derive(Clone, Debug)]
pub struct AugmentPick {
    pub id: i64,
    /// Spiele und Siege mit diesem Augment auf dem Champion selbst.
    pub games: u32,
    pub wins: u32,
    /// Spiele und Siege auf ähnlichen Champions (gleiche Klasse, gleiche Schadensart).
    pub similar_games: u32,
    pub similar_wins: u32,
    /// Geglättete Siegquote (Prozent).
    pub score: f64,
}

impl AugmentPick {
    pub fn winrate(&self) -> f64 {
        self.wins as f64 * 100.0 / self.games.max(1) as f64
    }
    pub fn similar_winrate(&self) -> f64 {
        self.similar_wins as f64 * 100.0 / self.similar_games.max(1) as f64
    }
    /// Nur von ähnlichen Champions bekannt (auf dem Champion selbst noch nie gesehen).
    pub fn from_similar(&self) -> bool {
        self.games == 0
    }
}

/// Glättung zur Siegquote ähnlicher Champions (Spiele) und zur Siegquote über alle Champions.
pub const AUGMENT_CLASS_PRIOR: f64 = 6.0;
pub const AUGMENT_GLOBAL_PRIOR: f64 = 10.0;
/// Ab so vielen Spielen auf ähnlichen Champions wird ein Augment auch ohne eigene Daten gezeigt.
pub const MIN_SIMILAR_AUGMENT_GAMES: u32 = 3;

type Gw = (u32, u32);

/// Augment-Zahlen je Champion (ARAM: Mayhem) aus allen Quellen; je Champion und Augment die
/// Quelle mit den meisten Spielen (sie überlappen sich). Dazu Spiele/Siege je Champion.
fn augment_table(db: &ItemDb) -> (HashMap<i64, HashMap<i64, Gw>>, HashMap<i64, Gw>, [bool; 3]) {
    let mut per: HashMap<i64, HashMap<i64, Gw>> = HashMap::new();
    let mut champs: HashMap<i64, Gw> = HashMap::new();
    let mut used = [false; 3];
    for s in db.samples.iter().filter(|s| s.g == "KIWI") {
        let e = champs.entry(s.c).or_default();
        e.0 += 1;
        e.1 += s.w as u32;
        for a in &s.a {
            let e = per.entry(s.c).or_default().entry(*a).or_default();
            e.0 += 1;
            e.1 += s.w as u32;
            used[0] = true;
        }
    }
    let mut take = |c: i64, a: i64, gw: Gw| {
        let e = per.entry(c).or_default().entry(a).or_default();
        if gw.0 > e.0 {
            *e = gw;
        }
    };
    for (c, m) in &db.luma_augments {
        for (a, gw) in m {
            take(*c, *a, *gw);
            used[1] = true;
        }
    }
    if let Some(cm) = db.community.get("KIWI") {
        if let Some(serde_json::Value::Object(all)) = cm.get("augments") {
            for (ck, m) in all {
                let (Ok(c), serde_json::Value::Object(m)) = (ck.parse::<i64>(), m) else { continue };
                for (k, v) in m {
                    let (Ok(a), Some(arr)) = (k.parse::<i64>(), v.as_array()) else { continue };
                    let g = arr.first().and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    let w = arr.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    take(c, a, (g, w));
                    used[2] = true;
                }
            }
        }
        if let Some(serde_json::Value::Object(cg)) = cm.get("champs") {
            for (ck, v) in cg {
                let (Ok(c), Some(a)) = (ck.parse::<i64>(), v.as_array()) else { continue };
                let g = a.first().and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                let e = champs.entry(c).or_default();
                if g > e.0 {
                    *e = (g, a.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32);
                }
            }
        }
    }
    (per, champs, used)
}

/// Ähnliche Champions: gleiche erste Klasse (Kämpfer, Magier …) und gleiche Schadensart
/// (wie bei den Items). Ohne Champion-Daten: keiner.
pub fn similar_to(champ: i64, other: i64) -> bool {
    match (crate::ddragon::champion(champ), crate::ddragon::champion(other)) {
        (Some(a), Some(b)) => other != champ && a.tags.first().is_some() && a.tags.first() == b.tags.first() && (a.magic >= a.attack) == (b.magic >= b.attack),
        _ => false,
    }
}

/// Beste Augmente eines Champions in ARAM: Mayhem. Rückgabe: Liste (beste zuerst),
/// Spiele des Champions, Beschreibung der Quelle.
///
/// Wertung in drei Stufen, damit auch selten gespielte Champions eine volle Liste bekommen:
/// Siegquote des Augments über alle Champions → geglättet zu der auf ähnlichen Champions →
/// geglättet zu der auf dem Champion selbst. Augmente, die auf dem Champion noch nie gewählt
/// wurden, kommen mit den Zahlen ähnlicher Champions dazu (gekennzeichnet).
pub fn augments_for(db: &ItemDb, champ: i64) -> (Vec<AugmentPick>, u32, String) {
    let (per, champs, used) = augment_table(db);
    let mut global: HashMap<i64, Gw> = HashMap::new();
    let mut class: HashMap<i64, Gw> = HashMap::new();
    let mut class_champs = 0u32;
    for (c, m) in &per {
        let sim = similar_to(champ, *c);
        class_champs += sim as u32;
        for (a, (g, w)) in m {
            let e = global.entry(*a).or_default();
            e.0 += g;
            e.1 += w;
            if sim {
                let e = class.entry(*a).or_default();
                e.0 += g;
                e.1 += w;
            }
        }
    }
    let (tg, tw) = global.values().fold((0u32, 0u32), |s, v| (s.0 + v.0, s.1 + v.1));
    let mean = if tg > 0 { tw as f64 / tg as f64 } else { 0.5 };
    let own = per.get(&champ).cloned().unwrap_or_default();
    let champ_games = champs.get(&champ).copied().unwrap_or((0, 0)).0.max(own.values().map(|v| v.0).max().unwrap_or(0));
    let mut ids: Vec<i64> = own.keys().copied().collect();
    ids.extend(class.iter().filter(|(a, v)| v.0 >= MIN_SIMILAR_AUGMENT_GAMES && !own.contains_key(a)).map(|(a, _)| *a));
    let mut list: Vec<AugmentPick> = ids
        .into_iter()
        .filter(|a| *a > 0)
        .map(|id| {
            let (gg, gw) = global.get(&id).copied().unwrap_or((0, 0));
            let (cg, cw) = class.get(&id).copied().unwrap_or((0, 0));
            let (g, w) = own.get(&id).copied().unwrap_or((0, 0));
            let g_rate = (gw as f64 + AUGMENT_GLOBAL_PRIOR * mean) / (gg as f64 + AUGMENT_GLOBAL_PRIOR);
            let c_rate = (cw as f64 + AUGMENT_CLASS_PRIOR * g_rate) / (cg as f64 + AUGMENT_CLASS_PRIOR);
            let score = (w as f64 + AUGMENT_PRIOR * c_rate) / (g as f64 + AUGMENT_PRIOR) * 100.0;
            AugmentPick { id, games: g, wins: w, similar_games: cg, similar_wins: cw, score }
        })
        .filter(|p| p.games >= MIN_AUGMENT_GAMES || p.similar_games >= MIN_SIMILAR_AUGMENT_GAMES)
        .collect();
    list.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then((b.games + b.similar_games).cmp(&(a.games + a.similar_games))));
    let mut sources: Vec<String> = Vec::new();
    if used[0] {
        sources.push("eigene Spiele".to_string());
    }
    if used[1] {
        sources.push("LUMA-Daten".to_string());
    }
    if used[2] {
        sources.push("Community-Server".to_string());
    }
    if list.iter().any(|p| p.from_similar()) {
        sources.push(format!("{class_champs} ähnliche Champions"));
    }
    (list, champ_games, if sources.is_empty() { "noch keine Daten".into() } else { sources.join(" + ") })
}

/// Champions mit Augment-Daten (meiste Spiele zuerst).
pub fn augment_champions(db: &ItemDb) -> Vec<(i64, u32)> {
    let mut m: HashMap<i64, u32> = HashMap::new();
    for s in db.samples.iter().filter(|s| s.g == "KIWI" && !s.a.is_empty()) {
        *m.entry(s.c).or_default() += 1;
    }
    for (c, a) in &db.luma_augments {
        let n = a.values().map(|v| v.0).sum::<u32>() / 3;
        let e = m.entry(*c).or_default();
        *e = (*e).max(n.max(1));
    }
    if let Some(serde_json::Value::Object(cm)) = db.community.get("KIWI").and_then(|c| c.get("champs")) {
        for (k, v) in cm {
            if let (Ok(id), Some(g)) = (k.parse::<i64>(), v.as_array().and_then(|a| a.first()).and_then(|x| x.as_u64())) {
                let e = m.entry(id).or_default();
                *e = (*e).max(g as u32);
            }
        }
    }
    let mut v: Vec<(i64, u32)> = m.into_iter().filter(|(c, _)| *c > 0).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}
