//! Eigener Spielverlauf auf Dauer: der League-Client gibt nur die neuesten 20
//! Spiele heraus. LUMA hebt deine eigenen Spiele deshalb in
//! `%APPDATA%\LUMA Companion\games\<Konto>.json` auf, damit dein Profil mit
//! jedem Spiel weiter wächst (höchstens `ARCHIVE_MAX`). Nur für dein Konto.

use crate::stats::GameRow;
use std::path::PathBuf;

/// So viele eigene Spiele bleiben aufgehoben.
pub const ARCHIVE_MAX: usize = 300;

fn path(puuid: &str) -> PathBuf {
    // Dateiname aus der Konto-ID (FNV-1a), damit die ID selbst nicht im Namen steht
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in puuid.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    crate::settings::app_dir().join("games").join(format!("{h:016x}.json"))
}

/// Neue Spiele mit den aufgehobenen zusammenführen: neueste zuerst, jedes Spiel einmal.
pub fn merge_rows(old: Vec<GameRow>, fresh: &mut Vec<GameRow>, max: usize) {
    for g in old {
        if !fresh.iter().any(|x| x.game_id == g.game_id) {
            fresh.push(g);
        }
    }
    fresh.sort_by(|a, b| b.created_ms.cmp(&a.created_ms));
    fresh.truncate(max);
}

/// Aufgehobene Spiele dazunehmen und den neuen Stand speichern.
pub fn merge_own(puuid: &str, games: &mut Vec<GameRow>) {
    let p = path(puuid);
    let old: Vec<GameRow> = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let new = games.iter().any(|g| !old.iter().any(|o| o.game_id == g.game_id));
    merge_rows(old, games, ARCHIVE_MAX);
    if new {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, serde_json::to_vec(games).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn g(id: i64, t: i64) -> GameRow {
        GameRow { game_id: id, created_ms: t, ..Default::default() }
    }
    #[test]
    fn merges_newest_first_without_duplicates() {
        let mut fresh = vec![g(3, 300), g(2, 200)];
        merge_rows(vec![g(2, 200), g(1, 100)], &mut fresh, 10);
        assert_eq!(fresh.iter().map(|x| x.game_id).collect::<Vec<_>>(), vec![3, 2, 1]);
        merge_rows(vec![g(0, 50)], &mut fresh, 3);
        assert_eq!(fresh.len(), 3);
    }
}
