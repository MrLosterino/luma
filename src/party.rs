//! Wer spielt zusammen? Partys (Duo, Trio …) im eigenen und im gegnerischen Team.
//!
//! Der League-Client sagt nur über die eigene Lobby, wer zusammen in der Warteschlange ist.
//! Für alle anderen wird geschaut, ob zwei Spieler desselben Teams in ihren letzten Spielen
//! mehrmals im selben Spiel **und** im selben Team waren (gleiche Spiel-ID, gleiche Team-ID):
//! Zufällig passiert das kaum zweimal, gemeinsam in die Warteschlange gegangen sehr oft.

use crate::monitor::{Shared, Slot, StatsState};
use std::collections::{HashMap, HashSet};

/// So oft müssen zwei Spieler zuletzt zusammen im selben Team gewesen sein (geschätzt:
/// einmal kann Zufall sein, zweimal kaum).
pub const MIN_SHARED_GAMES: usize = 2;

/// Was eine Zeile über die Party ihres Spielers weiß.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartyInfo {
    /// Farbe der Party (0, 1, …; im Gegnerteam weitergezählt, damit die Farben verschieden sind).
    pub color: usize,
    /// Spieler in der Party (2 = Duo).
    pub size: usize,
    /// Mitspieler und woher LUMA das weiß.
    pub mates: Vec<(String, Mate)>,
}

/// Woher bekannt ist, dass zwei zusammen spielen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mate {
    /// Beide in der eigenen Lobby.
    Lobby,
    /// So viele gemeinsame Spiele im selben Team zuletzt.
    Games(usize),
    /// Nur über einen dritten Spieler der Party verbunden.
    ViaParty,
}

fn find(parent: &mut [usize], i: usize) -> usize {
    let mut r = i;
    while parent[r] != r {
        r = parent[r];
    }
    let mut j = i;
    while parent[j] != r {
        let n = parent[j];
        parent[j] = r;
        j = n;
    }
    r
}

/// Partys eines Teams; `lobby` sind die Spieler der eigenen Lobby (nur fürs eigene Team).
fn team_parties(team: &[Slot], s: &Shared, lobby: &[String], first_color: usize, out: &mut HashMap<String, PartyInfo>) -> usize {
    let n = team.len();
    let name_of = |slot: &Slot| -> String {
        if !slot.name.is_empty() && slot.name != "…" {
            return slot.name.clone();
        }
        match s.stats.get(&slot.puuid) {
            Some(StatsState::Ready(p)) if !p.name.is_empty() => p.name.clone(),
            _ => "?".into(),
        }
    };
    // (Spiel-ID, Team-ID) je Spieler
    let games: Vec<HashSet<(i64, i64)>> = team
        .iter()
        .map(|slot| match s.stats.get(&slot.puuid) {
            Some(StatsState::Ready(p)) if !slot.puuid.is_empty() => p.games.iter().filter(|g| g.game_id > 0).map(|g| (g.game_id, g.team_id)).collect(),
            _ => HashSet::new(),
        })
        .collect();
    let in_lobby = |slot: &Slot| !slot.puuid.is_empty() && lobby.iter().any(|p| *p == slot.puuid);
    let mut parent: Vec<usize> = (0..n).collect();
    let mut links: HashMap<(usize, usize), Mate> = HashMap::new();
    for a in 0..n {
        for b in a + 1..n {
            let together = if in_lobby(&team[a]) && in_lobby(&team[b]) {
                Some(Mate::Lobby)
            } else {
                let shared = games[a].intersection(&games[b]).count();
                (shared >= MIN_SHARED_GAMES).then_some(Mate::Games(shared))
            };
            if let Some(k) = together {
                links.insert((a, b), k);
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                if ra != rb {
                    parent[rb] = ra;
                }
            }
        }
    }
    // Gruppen in Reihenfolge der Zeilen, damit die Farben stabil bleiben
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for i in 0..n {
        let r = find(&mut parent, i);
        match groups.iter_mut().find(|g| g.0 == r) {
            Some(g) => g.1.push(i),
            None => groups.push((r, vec![i])),
        }
    }
    let mut color = first_color;
    for (_, members) in groups.into_iter().filter(|g| g.1.len() >= 2) {
        for &i in &members {
            let mates = members
                .iter()
                .filter(|&&j| j != i)
                .map(|&j| (name_of(&team[j]), links.get(&(i.min(j), i.max(j))).copied().unwrap_or(Mate::ViaParty)))
                .collect();
            out.insert(team[i].puuid.clone(), PartyInfo { color, size: members.len(), mates });
        }
        color += 1;
    }
    color
}

/// Partys beider Teams, nach puuid.
pub fn detect(s: &Shared) -> HashMap<String, PartyInfo> {
    let mut out = HashMap::new();
    let next = team_parties(&s.team, s, &s.lobby_party, 0, &mut out);
    team_parties(&s.enemies, s, &[], next, &mut out);
    out
}
