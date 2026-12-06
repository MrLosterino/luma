//! LP-Verlauf: der League-Client kennt nur den aktuellen Rang. LUMA schreibt
//! deshalb bei jedem Laden des eigenen Profils einen Punkt in
//! `%APPDATA%\LUMA Companion\lp_history.json` (je Konto, höchstens
//! `MAX_POINTS`). Ein neuer Punkt kommt nur dazu, wenn sich Rang, LP oder die
//! Zahl der Spiele geändert hat.

use crate::stats::{LpPoint, RankInfo, TIERS};
use std::collections::HashMap;

pub const MAX_POINTS: usize = 500;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn file() -> std::path::PathBuf {
    crate::settings::app_dir().join("lp_history.json")
}

fn load_all() -> HashMap<String, Vec<LpPoint>> {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Aktuellen Solo/Duo-Rang eintragen und den ganzen Verlauf zurückgeben.
pub fn record(puuid: &str, rank: Option<&RankInfo>, now_ms: i64) -> Vec<LpPoint> {
    let mut all = load_all();
    let list = all.entry(puuid.to_string()).or_default();
    if let Some(r) = rank {
        let p = LpPoint { t_ms: now_ms, tier: r.tier.clone(), division: r.division.clone(), lp: r.lp, wins: r.wins, losses: r.losses };
        let same = list.last().is_some_and(|l| l.tier == p.tier && l.division == p.division && l.lp == p.lp && l.wins + l.losses == p.wins + p.losses);
        if !same {
            list.push(p);
            if list.len() > MAX_POINTS {
                let cut = list.len() - MAX_POINTS;
                list.drain(..cut);
            }
            let out = list.clone();
            if let Ok(t) = serde_json::to_string(&all) {
                let _ = std::fs::create_dir_all(crate::settings::app_dir());
                let _ = std::fs::write(file(), t);
            }
            return out;
        }
    }
    list.clone()
}

/// Erfundener Verlauf für den Demo-Modus (30 Tage, endet beim aktuellen Rang).
pub fn demo(rank: Option<&RankInfo>, now_ms: i64) -> Vec<LpPoint> {
    let Some(r) = rank else { return Vec::new() };
    let end = crate::stats::rank_score(&r.tier, &r.division, r.lp);
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    // rückwärts laufen: jeder Schritt ein Spiel (+/- LP)
    let mut score = end;
    let (mut wins, mut losses) = (r.wins, r.losses);
    let mut pts = Vec::new();
    for i in 0..40 {
        let t = now_ms - i as i64 * 18 * 3_600_000 - (next() % 3_600_000) as i64;
        pts.push((t, score, wins, losses));
        let win = next() % 100 < 56;
        let delta = 16 + (next() % 9) as i64;
        if win {
            score -= delta;
            wins -= 1;
        } else {
            score += delta;
            losses -= 1;
        }
        score = score.max(0);
    }
    pts.reverse();
    pts.into_iter()
        .map(|(t, sc, w, l)| {
            let (tier, division, lp) = from_score(sc);
            LpPoint { t_ms: t, tier, division, lp, wins: w.max(0), losses: l.max(0) }
        })
        .collect()
}

/// Umkehrung von `rank_score`.
pub fn from_score(score: i64) -> (String, String, i64) {
    if score >= 2800 {
        return ("MASTER".into(), "I".into(), score - 2800);
    }
    let t = (score / 400).clamp(0, 6) as usize;
    let d = ((score % 400) / 100) as usize;
    let div = ["IV", "III", "II", "I"][d.min(3)];
    (TIERS[t].to_string(), div.to_string(), score % 100)
}
