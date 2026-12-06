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
    pub games: u32,
    pub wins: u32,
    /// Geglättete Siegquote (Prozent).
    pub score: f64,
}

impl AugmentPick {
    pub fn winrate(&self) -> f64 {
        self.wins as f64 * 100.0 / self.games.max(1) as f64
    }
}

/// Beste Augmente eines Champions in ARAM: Mayhem. Rückgabe: Liste (beste zuerst),
/// Spiele des Champions, Beschreibung der Quelle.
pub fn augments_for(db: &ItemDb, champ: i64) -> (Vec<AugmentPick>, u32, String) {
    // Drei Quellen; je Augment die mit den meisten Spielen (sie überlappen sich).
    let mut own: HashMap<i64, (u32, u32)> = HashMap::new();
    let mut champ_games = (0u32, 0u32);
    for s in db.samples.iter().filter(|s| s.c == champ && s.g == "KIWI") {
        champ_games.0 += 1;
        champ_games.1 += s.w as u32;
        for a in &s.a {
            let e = own.entry(*a).or_default();
            e.0 += 1;
            e.1 += s.w as u32;
        }
    }
    let mut merged = own.clone();
    let mut sources = Vec::new();
    if !own.is_empty() {
        sources.push(format!("{} eigene Spiele", own.values().map(|v| v.0).max().unwrap_or(0).max(champ_games.0)));
    }
    if let Some(m) = db.luma_augments.get(&champ) {
        for (a, gw) in m {
            let e = merged.entry(*a).or_default();
            if gw.0 > e.0 {
                *e = *gw;
            }
        }
        sources.push("LUMA-Daten".to_string());
    }
    if let Some(c) = db.community.get("KIWI") {
        if let Some(serde_json::Value::Object(m)) = c["augments"].get(champ.to_string()) {
            for (k, v) in m {
                let (Ok(a), Some(arr)) = (k.parse::<i64>(), v.as_array()) else { continue };
                let g = arr.first().and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                let w = arr.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                let e = merged.entry(a).or_default();
                if g > e.0 {
                    *e = (g, w);
                }
            }
            sources.push("Community-Server".to_string());
        }
        if let Some(a) = c["champs"][champ.to_string()].as_array() {
            let g = a.first().and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            if g > champ_games.0 {
                champ_games = (g, a.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32);
            }
        }
    }
    // Spiele des Champions mindestens so viele wie Augment-Picks einer Seltenheit
    let base = if champ_games.0 > 0 { champ_games.1 as f64 / champ_games.0 as f64 } else { 0.5 };
    let mut list: Vec<AugmentPick> = merged
        .into_iter()
        .filter(|(_, (g, _))| *g >= MIN_AUGMENT_GAMES)
        .map(|(id, (games, wins))| AugmentPick { id, games, wins, score: (wins as f64 + AUGMENT_PRIOR * base) / (games as f64 + AUGMENT_PRIOR) * 100.0 })
        .collect();
    list.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then(b.games.cmp(&a.games)));
    (list, champ_games.0, if sources.is_empty() { "noch keine Daten".into() } else { sources.join(" + ") })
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
