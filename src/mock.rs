//! Demo-Client: simuliert den League-Client (Lobby → Suche → Spiel gefunden →
//! Championauswahl → Im Spiel) mit erfundenen Spielern. Für den Demo-Modus,
//! den Selbsttest und das Prüfbild – ohne echten Client.

use crate::ddragon;
use crate::lcu::ClientApi;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub struct DemoPlayer {
    pub game_name: &'static str,
    pub tag: &'static str,
    pub champion: i64,
    pub tier: &'static str,
    pub division: &'static str,
    pub skill: u64,
}

pub const ME_PUUID: &str = "demo-0";

pub const PLAYERS: [DemoPlayer; 10] = [
    DemoPlayer { game_name: "Du", tag: "EUW", champion: 103, tier: "EMERALD", division: "III", skill: 58 },
    DemoPlayer { game_name: "Nachtfalke", tag: "EUW", champion: 222, tier: "PLATINUM", division: "I", skill: 52 },
    DemoPlayer { game_name: "Kaffeesatz", tag: "1337", champion: 412, tier: "DIAMOND", division: "IV", skill: 61 },
    DemoPlayer { game_name: "Bergziege", tag: "EUW", champion: 86, tier: "SILVER", division: "II", skill: 41 },
    DemoPlayer { game_name: "Sternschnuppe", tag: "DE1", champion: 25, tier: "GOLD", division: "III", skill: 49 },
    DemoPlayer { game_name: "Funkenflug", tag: "EUW", champion: 157, tier: "PLATINUM", division: "III", skill: 44 },
    DemoPlayer { game_name: "Wolkenkratzer999", tag: "5420", champion: 51, tier: "EMERALD", division: "II", skill: 55 },
    DemoPlayer { game_name: "Eisvogel", tag: "EUW", champion: 89, tier: "", division: "", skill: 50 },
    DemoPlayer { game_name: "Donnerhall", tag: "EUW", champion: 238, tier: "MASTER", division: "I", skill: 63 },
    DemoPlayer { game_name: "Blattlaus", tag: "EUW", champion: 17, tier: "GOLD", division: "I", skill: 36 },
];

/// In der Championauswahl wird nach 3 s einmal getauscht (ARAM-Bank), damit
/// man sieht, dass der Build neu gesetzt wird.
const SWAP_CHAMPION: i64 = 99;

#[derive(Default)]
struct State {
    accepted_at: Option<f64>,
    cycle_start: f64,
    pages: Vec<Value>,
    next_page: i64,
    item_sets: Value,
    selection: (i64, i64),
    pub accepts: u32,
    pub rune_posts: u32,
    pub spell_patches: u32,
    /// Auto-Pick/Ban: vorgemerkte und abgeschlossene Aktionen (Aktion → Champion).
    pub cs_hovers: Vec<(i64, i64)>,
    pub cs_locks: Vec<i64>,
}

pub struct MockClient {
    start: Instant,
    speed: f64,
    /// Virtuelle Startzeit (z.B. direkt in die Championauswahl springen).
    offset: f64,
    auto_accept_at: Option<f64>,
    state: Mutex<State>,
}

impl MockClient {
    pub fn new(speed: f64) -> Self {
        Self {
            start: Instant::now(),
            speed,
            offset: 0.0,
            auto_accept_at: None,
            state: Mutex::new(State {
                pages: vec![json!({"id": 1, "name": "Meine Seite", "current": true, "isDeletable": true, "primaryStyleId": 8000, "subStyleId": 8400, "selectedPerkIds": []})],
                next_page: 2,
                item_sets: json!({"itemSets": [], "timestamp": 0}),
                selection: (4, 32),
                ..Default::default()
            }),
        }
    }

    /// Springt direkt ins laufende Spiel (für das Prüfbild).
    pub fn starting_in_game(speed: f64) -> Self {
        let mut m = Self::new(speed);
        m.auto_accept_at = Some(4.0);
        m.offset = 30.0;
        m
    }

    fn t(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * self.speed + self.offset
    }

    /// Auto-Pick/Ban-Aufrufe: (vorgemerkt, abgeschlossen).
    pub fn champ_select_calls(&self) -> (Vec<(i64, i64)>, Vec<i64>) {
        let s = self.state.lock().unwrap();
        (s.cs_hovers.clone(), s.cs_locks.clone())
    }

    pub fn counters(&self) -> (u32, u32, u32) {
        let s = self.state.lock().unwrap();
        (s.accepts, s.rune_posts, s.spell_patches)
    }

    fn accepted_at(&self) -> Option<f64> {
        let s = self.state.lock().unwrap();
        s.accepted_at.or(self.auto_accept_at)
    }

    /// Phase zur virtuellen Zeit.
    fn phase(&self) -> &'static str {
        let t = self.t();
        if let Some(ta) = self.accepted_at() {
            if t >= ta + 1.0 + 11.0 {
                return "InProgress";
            } else if t >= ta + 1.0 + 9.0 {
                return "GameStart";
            } else if t >= ta + 1.0 {
                return "ChampSelect";
            } else {
                return "ReadyCheck";
            }
        }
        let base = self.state.lock().unwrap().cycle_start;
        let local = t - base;
        if t < 1.5 {
            "Lobby"
        } else if local < 4.0 {
            "Matchmaking"
        } else if local < 16.0 {
            "ReadyCheck"
        } else {
            // nicht angenommen -> zurück in die Suche
            self.state.lock().unwrap().cycle_start = t - 1.5;
            "Matchmaking"
        }
    }

    fn cs_elapsed(&self) -> f64 {
        self.accepted_at().map(|ta| self.t() - ta - 1.0).unwrap_or(0.0)
    }

    fn my_champion(&self) -> i64 {
        if self.cs_elapsed() >= 3.0 { SWAP_CHAMPION } else { PLAYERS[0].champion }
    }

    fn champ_of(&self, i: usize) -> i64 {
        if i == 0 { self.my_champion() } else { PLAYERS[i].champion }
    }

    fn game_seconds(&self) -> f64 {
        (self.cs_elapsed() - 11.0).max(0.0) * 20.0 + 60.0
    }

    fn puuid(i: usize) -> String {
        format!("demo-{i}")
    }

    fn index_of(puuid: &str) -> Option<usize> {
        puuid.strip_prefix("demo-")?.parse().ok().filter(|i: &usize| *i < PLAYERS.len())
    }

    fn summoner(i: usize) -> Value {
        let p = &PLAYERS[i];
        json!({
            "puuid": Self::puuid(i), "summonerId": 1000 + i, "gameName": p.game_name, "tagLine": p.tag,
            "displayName": p.game_name, "summonerLevel": 80 + (seed(&Self::puuid(i)) % 400), "profileIconId": 588 + i as i64 * 3,
        })
    }

    fn team_entry(&self, i: usize) -> Value {
        let p = &PLAYERS[i];
        json!({
            "puuid": Self::puuid(i), "championId": self.champ_of(i), "gameName": p.game_name, "tagLine": p.tag,
            "summonerName": p.game_name, "selectedPosition": "", "teamParticipantId": i + 1,
        })
    }

    /// Spiele `beg..=end` (neueste zuerst) eines Demo-Spielers.
    fn match_history(&self, i: usize, beg: usize, end: usize) -> Value {
        let all = self.history_games(i, (end + 1).min(DEMO_GAMES));
        let games: Vec<Value> = all.into_iter().skip(beg).collect();
        json!({"games": {"games": games}})
    }

    fn history_games(&self, i: usize, count: usize) -> Vec<Value> {
        fn demo_party_game(i: usize, g: usize) -> usize {
            let leader = match i {
                2 => 1,
                7 | 8 => 6,
                _ => i,
            };
            if matches!(g, 1 | 3 | 4) { leader } else { i }
        }
        let p = &PLAYERS[i];
        let mut rng = Rng(seed(&Self::puuid(i)));
        let pool = [p.champion, PLAYERS[(i + 3) % 10].champion, PLAYERS[(i + 7) % 10].champion];
        let now = now_ms();
        let mut games = Vec::new();
        for g in 0..count {
            let champ = match rng.next() % 10 { 0..=5 => pool[0], 6..=8 => pool[1], _ => pool[2] };
            let win = rng.next() % 100 < p.skill;
            let deaths = rng.next() % 9;
            let kills = rng.next() % 14 + if win { 3 } else { 0 };
            let assists = rng.next() % 18 + 2;
            let mayhem = rng.next() % 10 < 5;
            let items = item_pool(champ, &mut rng);
            // eigenes Konto: gemischte Warteschlangen, damit das Profil Rollen und Ränge zeigt
            let queue = if i == 0 {
                match rng.next() % 10 { 0..=3 => 420, 4 => 440, 5..=7 => 2400, _ => 450 }
            } else if mayhem {
                2400
            } else {
                [420, 440, 450, 420, 1700][g % 5]
            };
            let mode = match queue { 2400 => "KIWI", 450 => "ARAM", 1700 => "CHERRY", _ => "CLASSIC" };
            let (lane, role) = demo_lane(champ);
            let minutes = 15 + rng.next() % 20;
            let duration = if g == 7 && i == 3 { 200 } else { minutes as i64 * 60 + (rng.next() % 60) as i64 };
            let support = role == "DUO_SUPPORT";
            let cs = if queue == 420 || queue == 440 { if support { 20 + rng.next() % 30 } else { minutes * (5 + rng.next() % 4) } } else { 20 + rng.next() % 60 };
            let mut stats = json!({
                "win": win, "kills": kills, "deaths": deaths, "assists": assists,
                "totalMinionsKilled": cs, "neutralMinionsKilled": if lane == "JUNGLE" { minutes * 5 } else { rng.next() % 10 },
                "champLevel": 11 + (minutes / 4).min(7) as i64,
                "goldEarned": minutes as i64 * (330 + (rng.next() % 120) as i64) + kills as i64 * 300,
                "totalDamageDealtToChampions": minutes as i64 * (500 + (rng.next() % 700) as i64) + kills as i64 * 900,
            });
            for (n, it) in items.iter().enumerate() {
                stats[format!("item{n}")] = json!(it);
            }
            if queue == 2400 {
                demo_augments(&mut stats, &format!("aug-{i}-{g}"));
            }
            games.push(json!({
                // Partys im Demo-Spiel: demo-1 + demo-2 (Duo) und demo-6/7/8 (Trio) waren in einigen
                // Spielen gemeinsam im selben Team – dieselbe Spiel-ID wie die des Ersten der Party
                "gameId": 7_000_000_000i64 + (seed(&Self::puuid(demo_party_game(i, g))) % 100_000) as i64 * 100 + g as i64,
                "gameCreation": now - (g as i64 * 7 + 1) * 3_600_000 - (rng.next() % 3_000_000) as i64,
                "gameDuration": duration,
                "queueId": queue,
                "gameMode": mode,
                "participants": [{"participantId": 1, "teamId": 100, "championId": champ, "spell1Id": 4, "spell2Id": if lane == "JUNGLE" { 11 } else { 32 }, "stats": stats,
                    "timeline": {"lane": lane, "role": role}}],
            }));
        }
        games
    }

    /// Ein ganzes Spiel (alle zehn Spieler) zu einer Spiel-ID aus `match_history`.
    fn game_detail(&self, game_id: i64) -> Option<Value> {
        let rest = game_id - 7_000_000_000i64;
        if rest < 0 {
            return None;
        }
        let (key, g) = (rest / 100, (rest % 100) as usize);
        let owner = (0..10).find(|i| (seed(&Self::puuid(*i)) % 100_000) as i64 == key)?;
        let hist = self.history_games(owner, DEMO_GAMES);
        let mine = hist.get(g)?.clone();
        let own = mine["participants"][0].clone();
        let win = own["stats"]["win"].as_bool().unwrap_or(false);
        let mut rng = Rng(seed(&format!("game-{game_id}")));
        // Mitspieler wechseln von Spiel zu Spiel (manche spielen öfter mit)
        let mut others: Vec<usize> = (0..10).filter(|j| *j != owner).collect();
        others.rotate_left((g * 2) % 9);
        // In den eigenen Spielen sind die Mitspieler meist Fremde; nur wenige Spieler des
        // Demo-Spiels kamen schon einmal vor („Kennst du schon“): (Spieler, Spiele, Platz)
        const KNOWN: [(usize, &[usize], usize); 4] = [(3, &[1, 4, 9], 2), (3, &[12], 7), (8, &[0, 6], 6), (5, &[2], 3)];
        const STRANGERS: [&str; 9] = ["Mondschein", "Kieselstein", "Sturmvogel", "Nebelkrähe", "Glutfunke", "Taubnessel", "Feldlerche", "Rabenfeder", "Schattenfuchs"];
        let known_at = |slot: usize| KNOWN.iter().find(|(_, gs, sl)| *sl == slot && gs.contains(&g)).map(|k| k.0);
        let mut parts = Vec::new();
        let mut idents = Vec::new();
        let mut used = vec![own["championId"].as_i64().unwrap_or(0)];
        // Kluft: jeder Spieler hat eine Rolle; die eigene steht im eigenen Spiel
        let rift = matches!(mine["queueId"].as_i64(), Some(400 | 420 | 430 | 440 | 490));
        let own_role = DEMO_LANES.iter().position(|l| l.0 == own["timeline"]["lane"].as_str().unwrap_or("") && l.1 == own["timeline"]["role"].as_str().unwrap_or("")).unwrap_or(1);
        let mut team_roles: Vec<usize> = (0..5).filter(|r| *r != own_role).collect();
        team_roles.insert(0, own_role);
        for slot in 0..10usize {
            let team = if slot < 5 { 100 } else { 200 };
            let pid = slot as i64 + 1;
            let (who, mut p) = if slot == 0 {
                (owner, own.clone())
            } else {
                let j = others[slot - 1];
                let team_win = (team == 100) == win;
                let role = if slot < 5 { team_roles[slot] } else { slot - 5 };
                let mut champ = PLAYERS[(j + g) % 10].champion;
                if rift {
                    // je Rolle aus einem Pool; Sieger-Teams ziehen etwas öfter starke Champions
                    let pool = &DEMO_ROLE_POOL[role];
                    let mut pick = || loop {
                        let c = pool[(rng.next() % pool.len() as u64) as usize];
                        if !used.contains(&c) {
                            break c;
                        }
                    };
                    let (a, b) = (pick(), pick());
                    let better = if demo_strength(a) >= demo_strength(b) { a } else { b };
                    let worse = if better == a { b } else { a };
                    champ = if (seed(&format!("bias-{game_id}-{slot}")) % 100) < 45 { if team_win { better } else { worse } } else { a };
                }
                while used.contains(&champ) {
                    champ = [1, 22, 51, 64, 86, 99, 157, 236, 266, 350, 497, 555][(rng.next() % 12) as usize];
                }
                used.push(champ);
                let mut st = json!({
                    "win": team_win, "kills": rng.next() % 12 + if team_win { 2 } else { 0 }, "deaths": rng.next() % 10,
                    "assists": rng.next() % 16 + 1, "totalMinionsKilled": 20 + rng.next() % 200, "neutralMinionsKilled": rng.next() % 20,
                });
                for (n, it) in item_pool(champ, &mut rng).iter().enumerate() {
                    st[format!("item{n}")] = json!(it);
                }
                if mine["queueId"].as_i64() == Some(2400) {
                    demo_augments(&mut st, &format!("aug-{game_id}-{slot}"));
                }
                let spell2 = if rift && role == 1 { 11 } else { [14, 12, 7, 3][(rng.next() % 4) as usize] };
                let mut pj = json!({"championId": champ, "spell1Id": 4, "spell2Id": spell2, "stats": st});
                if rift {
                    pj["timeline"] = json!({"lane": DEMO_LANES[role].0, "role": DEMO_LANES[role].1});
                    if role == 4 {
                        pj["stats"]["totalMinionsKilled"] = json!(15 + rng.next() % 40);
                    }
                }
                (j, pj)
            };
            let k = p["stats"]["kills"].as_i64().unwrap_or(0);
            p["participantId"] = json!(pid);
            p["teamId"] = json!(team);
            if slot != 0 {
                p["stats"]["champLevel"] = json!(13 + rng.next() % 6);
                p["stats"]["goldEarned"] = json!(7_000 + k * 400 + (rng.next() % 6_000) as i64);
                p["stats"]["totalDamageDealtToChampions"] = json!(8_000 + k * 1_300 + (rng.next() % 18_000) as i64);
            }
            parts.push(p);
            if owner == 0 && slot != 0 {
                if let Some(k) = known_at(slot) {
                    let pl = &PLAYERS[k];
                    idents.push(json!({"participantId": pid, "player": {"puuid": Self::puuid(k), "gameName": pl.game_name, "tagLine": pl.tag}}));
                } else {
                    let name = STRANGERS[(slot + g) % STRANGERS.len()];
                    idents.push(json!({"participantId": pid, "player": {"puuid": format!("demo-x{g}-{slot}"), "gameName": name, "tagLine": "EUW"}}));
                }
                continue;
            }
            let pl = &PLAYERS[who];
            idents.push(json!({"participantId": pid, "player": {"puuid": Self::puuid(who), "gameName": pl.game_name, "tagLine": pl.tag}}));
        }
        Some(json!({
            "gameId": game_id, "gameCreation": mine["gameCreation"], "gameDuration": mine["gameDuration"],
            "queueId": mine["queueId"], "gameMode": mine["gameMode"],
            "teams": [{"teamId": 100, "win": if win { "Win" } else { "Fail" }}, {"teamId": 200, "win": if win { "Fail" } else { "Win" }}],
            "participants": parts, "participantIdentities": idents,
        }))
    }

    fn live_players(&self) -> Value {
        let secs = self.game_seconds();
        let mut list = Vec::new();
        for (i, p) in PLAYERS.iter().enumerate() {
            let mut rng = Rng(seed(&Self::puuid(i)) ^ (secs as u64 / 60));
            let mins = secs / 60.0;
            let k = (mins * (p.skill as f64 / 80.0) * 0.35) as i64 + (rng.next() % 2) as i64;
            let d = (mins * 0.18) as i64 + (rng.next() % 2) as i64;
            let a = (mins * 0.5) as i64 + (rng.next() % 3) as i64;
            let champ = self.champ_of(i);
            list.push(json!({
                "riotId": format!("{}#{}", p.game_name, p.tag),
                "riotIdGameName": p.game_name, "riotIdTagLine": p.tag,
                "championName": ddragon::champion_name(champ),
                "team": if i < 5 { "ORDER" } else { "CHAOS" },
                "position": "", "level": (3.0 + mins * 0.9).min(18.0) as i64,
                "scores": {"kills": k, "deaths": d, "assists": a, "creepScore": (mins * 4.0) as i64},
                "items": item_pool(champ, &mut Rng(seed(&Self::puuid(i)))).into_iter().take(((mins / 4.0) as usize).min(6)).map(|id| json!({"itemID": id})).collect::<Vec<_>>(),
            }));
        }
        Value::Array(list)
    }
}

/// So viele Spiele hat jeder Demo-Spieler.
const DEMO_GAMES: usize = 40;

/// Champions je Rolle in den erfundenen Kluft-Spielen (Top, Jungle, Mid, ADC, Support).
const DEMO_ROLE_POOL: [[i64; 12]; 5] = [
    [86, 17, 266, 122, 24, 114, 58, 875, 92, 54, 23, 36],
    [64, 11, 121, 104, 59, 120, 876, 254, 233, 76, 19, 28],
    [103, 157, 238, 99, 1, 134, 112, 7, 517, 245, 84, 61],
    [222, 51, 22, 236, 21, 81, 145, 202, 498, 67, 96, 29],
    [412, 25, 89, 555, 497, 350, 117, 40, 53, 147, 16, 37],
];
/// `timeline.lane`/`timeline.role` je Rolle (wie im Client).
const DEMO_LANES: [(&str, &str); 5] = [("TOP", "SOLO"), ("JUNGLE", "NONE"), ("MIDDLE", "SOLO"), ("BOTTOM", "DUO_CARRY"), ("BOTTOM", "DUO_SUPPORT")];

/// Rolle eines Demo-Champions (wie `timeline.lane`/`timeline.role` im Client).
fn demo_lane(champ: i64) -> (&'static str, &'static str) {
    let r = DEMO_ROLE_POOL.iter().position(|p| p.contains(&champ)).unwrap_or(1);
    DEMO_LANES[r]
}

/// Erfundene Stärke eines Demo-Champions (0–99), damit die Demo-Tier-Listen Unterschiede zeigen.
fn demo_strength(champ: i64) -> u64 {
    seed(&format!("strength-{champ}")) % 100
}

/// Vier Augmente (Demo), aus echten Mayhem-Augment-Kennungen.
fn demo_augments(stats: &mut Value, key: &str) {
    const POOL: [i64; 24] = [3176, 1068, 3081, 1048, 2132, 3086, 1238, 1030, 3170, 3078, 1041, 1077, 3131, 3150, 1007, 1390, 1071, 1373, 1415, 1084, 1353, 1138, 1336, 1133];
    let mut rng = Rng(seed(key));
    let mut picked: Vec<i64> = Vec::new();
    while picked.len() < 4 {
        let a = POOL[(rng.next() % POOL.len() as u64) as usize];
        if !picked.contains(&a) {
            picked.push(a);
        }
    }
    for (n, a) in picked.iter().enumerate() {
        stats[format!("playerAugment{}", n + 1)] = json!(a);
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

pub fn seed(s: &str) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % 1_000_003
    }
}

/// Typische Items nach Champion-Klasse (für erfundene Spiele).
fn item_pool(champ: i64, rng: &mut Rng) -> Vec<i64> {
    let c = ddragon::champion(champ);
    let tag = c.as_ref().and_then(|c| c.tags.first().cloned()).unwrap_or_default();
    let ap = c.as_ref().map_or(true, |c| c.magic >= c.attack);
    // etwa jedes dritte Spiel in einem anderen Build-Stil (On-Hit, AP, Tank, Krit)
    let alt = rng.next() % 10 < 3;
    let (boots, mut core): (i64, Vec<i64>) = match (tag.as_str(), ap, alt) {
        ("Marksman", _, false) => (3006, vec![3031, 3094, 6672, 3036, 3072, 6333]),
        ("Marksman", _, true) => (3006, vec![3153, 6672, 3124, 3091, 3302, 6333]),
        ("Support", _, false) | ("Tank", _, false) => (3047, vec![3190, 3068, 3075, 3065, 3143, 3107]),
        ("Support", _, true) | ("Tank", _, true) => (3158, vec![3504, 3107, 3089, 6655, 3157, 3135]),
        (_, true, false) => (3020, vec![6655, 3089, 4645, 3157, 3135, 3504]),
        (_, true, true) => (3047, vec![3068, 3075, 3065, 3143, 3742, 6653]),
        (_, false, false) => (3047, vec![3071, 3153, 6333, 3072, 3075, 3065]),
        (_, false, true) => (3006, vec![3031, 3036, 3072, 6672, 3094, 6333]),
    };
    // kleine Abweichungen in der Reihenfolge
    for k in 0..core.len() {
        if rng.next() % 4 == 0 && k + 1 < core.len() {
            core.swap(k, k + 1);
        }
    }
    let mut out = vec![core[0], boots];
    out.extend(core.into_iter().skip(1).take(4));
    out
}

fn recommended_page(champ: i64) -> Value {
    let c = ddragon::champion(champ);
    let tag = c.as_ref().and_then(|c| c.tags.first().cloned()).unwrap_or_default();
    let ap = c.as_ref().map_or(true, |c| c.magic >= c.attack);
    let (primary, secondary, perks): (i64, i64, Vec<i64>) = match (tag.as_str(), ap) {
        ("Marksman", _) => (8000, 8100, vec![8008, 8009, 9104, 8014, 8139, 8135, 5005, 5008, 5011]),
        ("Support", _) | ("Tank", _) => (8400, 8300, vec![8437, 8446, 8444, 8451, 8345, 8347, 5007, 5002, 5011]),
        (_, true) => (8100, 8200, vec![8112, 8139, 8140, 8135, 8226, 8210, 5008, 5008, 5011]),
        _ => (8000, 8400, vec![8010, 8009, 9104, 8017, 8444, 8473, 5005, 5008, 5011]),
    };
    json!([{
        "primaryPerkStyleId": primary, "secondaryPerkStyleId": secondary,
        "perks": perks.iter().map(|p| json!({"id": p})).collect::<Vec<_>>(),
        "summonerSpellIds": [32, 4], "position": "NONE", "isDefaultPosition": true,
    }])
}

/// Spielmodus des simulierten Spiels: LUMA_SHOT_MODE=sr (Kluft, Ranked Solo) oder aram;
/// sonst ARAM: Mayhem.
fn shot_mode() -> (i64, &'static str) {
    match std::env::var("LUMA_SHOT_MODE").as_deref() {
        Ok("sr") => (420, "CLASSIC"),
        Ok("aram") => (450, "ARAM"),
        _ => (2400, "KIWI"),
    }
}

impl ClientApi for MockClient {
    fn get(&self, path: &str) -> Option<Value> {
        let (p, _query) = path.split_once('?').unwrap_or((path, ""));
        match p {
            "/lol-gameflow/v1/gameflow-phase" => Some(json!(self.phase())),
            // Du spielst mit demo-3 zusammen (Lobby)
            "/lol-lobby/v2/lobby" => Some(json!({"members": [{"puuid": Self::puuid(0)}, {"puuid": Self::puuid(3)}]})),
            "/lol-gameflow/v1/session" => {
                let team1: Vec<Value> = (0..5).map(|i| self.team_entry(i)).collect();
                let team2: Vec<Value> = (5..10).map(|i| self.team_entry(i)).collect();
                let (q, m) = shot_mode();
                let map = if q == 420 { 11 } else { 12 };
                Some(json!({
                    "phase": self.phase(),
                    "map": {"id": map, "gameMode": m},
                    "gameData": {"queue": {"id": q, "gameMode": m, "mapId": map}, "teamOne": team1, "teamTwo": team2},
                }))
            }
            "/lol-matchmaking/v1/search" => {
                let base = self.state.lock().unwrap().cycle_start;
                Some(json!({"timeInQueue": (self.t() - base - 1.5).max(0.0), "estimatedQueueTime": 45.0}))
            }
            "/lol-matchmaking/v1/ready-check" => {
                let accepted = self.state.lock().unwrap().accepted_at.is_some() || self.auto_accept_at.is_some();
                Some(json!({"state": "InProgress", "playerResponse": if accepted { "Accepted" } else { "None" }, "timer": 3.0}))
            }
            "/lol-champ-select/v1/session" => {
                if self.phase() != "ChampSelect" {
                    return None;
                }
                let my_team: Vec<Value> = (0..5)
                    .map(|i| {
                        let p = &PLAYERS[i];
                        json!({
                            "cellId": i, "championId": self.champ_of(i), "championPickIntent": 0,
                            "assignedPosition": "", "puuid": Self::puuid(i), "gameName": p.game_name, "tagLine": p.tag,
                            "spell1Id": 4, "spell2Id": 32, "nameVisibilityType": "VISIBLE",
                        })
                    })
                    .collect();
                Some(json!({
                    "localPlayerCellId": 0, "myTeam": my_team, "theirTeam": [], "actions": [],
                    "benchChampions": [{"championId": 99}, {"championId": 1}],
                    "timer": {"adjustedTimeLeftInPhase": ((9.0 - self.cs_elapsed()).max(0.0) * 1000.0 / self.speed) as i64, "phase": "BAN_PICK"},
                }))
            }
            "/lol-summoner/v1/current-summoner" => Some(Self::summoner(0)),
            "/lol-summoner/v1/summoners" => {
                let q = _query.strip_prefix("name=").unwrap_or("").replace("%23", "#");
                let i = PLAYERS.iter().position(|p| q.starts_with(p.game_name))?;
                Some(Self::summoner(i))
            }
            "/lol-perks/v1/pages" => Some(Value::Array(self.state.lock().unwrap().pages.clone())),
            "/lol-perks/v1/inventory" => Some(json!({"canAddCustomPage": true, "ownedPageCount": 5})),
            _ => {
                if let Some(rest) = p.strip_prefix("/lol-summoner/v2/summoners/puuid/") {
                    return Self::index_of(rest).map(Self::summoner);
                }
                if let Some(rest) = p.strip_prefix("/lol-ranked/v1/ranked-stats/") {
                    let i = Self::index_of(rest)?;
                    let pl = &PLAYERS[i];
                    let mut rng = Rng(seed(rest));
                    let wins = 30 + (rng.next() % 90) as i64;
                    let losses = (wins as f64 * (100.0 - pl.skill as f64) / pl.skill as f64) as i64;
                    let solo = if pl.tier.is_empty() {
                        json!({"tier": "NONE"})
                    } else {
                        json!({"tier": pl.tier, "division": pl.division, "leaguePoints": rng.next() % 100, "wins": wins, "losses": losses})
                    };
                    return Some(json!({"queueMap": {"RANKED_SOLO_5x5": solo, "RANKED_FLEX_SR": {"tier": "NONE"}}}));
                }
                if let Some(rest) = p.strip_prefix("/lol-champion-mastery/v1/") {
                    let id = rest.split('/').next().unwrap_or("");
                    let i = Self::index_of(id)?;
                    let mut rng = Rng(seed(id));
                    let main_pts = if i == 2 || i == 8 { 240_000 + rng.next() as i64 % 300_000 } else { 20_000 + rng.next() as i64 % 150_000 };
                    let mut list = vec![json!({"championId": PLAYERS[i].champion, "championLevel": 7 + main_pts / 60_000, "championPoints": main_pts})];
                    list.push(json!({"championId": PLAYERS[(i + 3) % 10].champion, "championLevel": 5, "championPoints": 42_000}));
                    if i == 0 {
                        list.push(json!({"championId": SWAP_CHAMPION, "championLevel": 9, "championPoints": 96_000}));
                    }
                    return Some(Value::Array(list));
                }
                if let Some(rest) = p.strip_prefix("/lol-match-history/v1/games/") {
                    return self.game_detail(rest.parse().ok()?);
                }
                if let Some(rest) = p.strip_prefix("/lol-match-history/v1/products/lol/") {
                    let id = rest.split('/').next().unwrap_or("");
                    let i = Self::index_of(id).or_else(|| (id == "current-summoner").then_some(0))?;
                    // Wie der echte Client: immer die neuesten 20, begIndex wird nicht beachtet
                    let num = |k: &str| _query.split('&').find_map(|kv| kv.strip_prefix(k)?.strip_prefix('=')?.parse::<usize>().ok());
                    let end = num("endIndex").unwrap_or(19).min(19);
                    return Some(self.match_history(i, 0, end));
                }
                if let Some(rest) = p.strip_prefix("/lol-perks/v1/recommended-pages/champion/") {
                    let champ: i64 = rest.split('/').next()?.parse().ok()?;
                    return Some(recommended_page(champ));
                }
                if p.starts_with("/lol-item-sets/v1/item-sets/") {
                    return Some(self.state.lock().unwrap().item_sets.clone());
                }
                None
            }
        }
    }

    fn get_slow(&self, path: &str) -> Option<Value> {
        self.get(path)
    }

    fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Option<(u16, Option<Value>)> {
        let mut s = self.state.lock().unwrap();
        match (method, path) {
            ("POST", "/lol-matchmaking/v1/ready-check/accept") => {
                drop(s);
                if self.phase() != "ReadyCheck" {
                    return Some((500, None));
                }
                let t = self.t();
                let mut s = self.state.lock().unwrap();
                s.accepted_at = Some(t);
                s.accepts += 1;
                Some((204, None))
            }
            ("POST", "/lol-perks/v1/pages") => {
                let mut page = body.cloned().unwrap_or(Value::Null);
                if page["selectedPerkIds"].as_array().map_or(0, |a| a.len()) != 9 {
                    return Some((400, Some(json!({"message": "Ungültige Runenseite"}))));
                }
                let id = s.next_page;
                s.next_page += 1;
                page["id"] = json!(id);
                page["isDeletable"] = json!(true);
                for p in s.pages.iter_mut() {
                    p["current"] = json!(false);
                }
                s.pages.push(page.clone());
                s.rune_posts += 1;
                Some((200, Some(page)))
            }
            ("PATCH", "/lol-champ-select/v1/session/my-selection") => {
                let b = body.cloned().unwrap_or(Value::Null);
                s.selection = (b["spell1Id"].as_i64().unwrap_or(0), b["spell2Id"].as_i64().unwrap_or(0));
                s.spell_patches += 1;
                Some((204, None))
            }
            ("POST", p) if p.starts_with("/lol-champ-select/v1/session/actions/") && p.ends_with("/complete") => {
                let id: i64 = p.trim_end_matches("/complete").rsplit('/').next()?.parse().ok()?;
                s.cs_locks.push(id);
                Some((204, None))
            }
            ("PATCH", p) if p.starts_with("/lol-champ-select/v1/session/actions/") => {
                let id: i64 = p.rsplit('/').next()?.parse().ok()?;
                let c = body.and_then(|b| b["championId"].as_i64()).unwrap_or(0);
                s.cs_hovers.push((id, c));
                Some((204, None))
            }
            ("DELETE", p) if p.starts_with("/lol-perks/v1/pages/") => {
                let id: i64 = p.rsplit('/').next()?.parse().ok()?;
                s.pages.retain(|x| x["id"].as_i64() != Some(id));
                Some((204, None))
            }
            ("PUT", p) if p.starts_with("/lol-item-sets/v1/item-sets/") => {
                s.item_sets = body.cloned().unwrap_or(Value::Null);
                Some((201, None))
            }
            _ => Some((404, None)),
        }
    }

    fn live(&self, endpoint: &str) -> Option<Value> {
        if self.phase() != "InProgress" {
            return None;
        }
        match endpoint {
            "playerlist" => Some(self.live_players()),
            "activeplayername" => Some(json!("Du#EUW")),
            "gamestats" => Some(json!({"gameTime": self.game_seconds(), "gameMode": shot_mode().1})),
            _ => None,
        }
    }

    fn league_dir(&self) -> Option<PathBuf> {
        Some(crate::settings::app_dir().join("demo-league"))
    }

    fn is_demo(&self) -> bool {
        true
    }

    fn disconnect(&self) {}
}
