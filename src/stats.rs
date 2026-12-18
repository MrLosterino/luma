//! Statistiken eines Spielers – direkt aus dem League-Client, ohne Browser
//! und ohne Riot-API-Key: Rang, Champion-Mastery und die letzten Spiele.

use crate::lcu::{urlencode, ClientApi};
use serde_json::Value;
use std::collections::HashMap;

/// Ab so vielen Mastery-Punkten gilt jemand als "Main" (aus LUMA, player_info.py).
pub const MAIN_THRESHOLD: i64 = 200_000;
/// Unter dieser Spieldauer zählt ein Spiel als Remake (aus LUMA, stats.py).
pub const REMAKE_SECONDS: i64 = 300;
/// Spiele je Anfrage an die Spielhistorie des Clients.
/// Der Client liefert immer nur die neuesten 20 Spiele (begIndex wird nicht beachtet,
/// am echten Client geprüft); ältere eigene Spiele hebt `archive` auf.
pub const HISTORY_CHUNK: u32 = 20;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct GameRow {
    pub game_id: i64,
    pub created_ms: i64,
    pub duration_s: i64,
    pub queue_id: i64,
    pub mode: String,
    pub champion: i64,
    pub win: bool,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub cs: i64,
    pub items: Vec<i64>,
    pub spells: (i64, i64),
    pub gold: i64,
    pub damage: i64,
    pub champ_level: i64,
    /// Rolle auf der Kluft (0 Top, 1 Jungle, 2 Mid, 3 ADC, 4 Support), aus `timeline`.
    pub position: Option<usize>,
    pub team_id: i64,
    /// Augmente (ARAM: Mayhem, Arena) in Wahlreihenfolge.
    pub augments: Vec<i64>,
}

impl GameRow {
    pub fn minutes(&self) -> f32 {
        (self.duration_s as f32 / 60.0).max(1.0)
    }
    pub fn cs_per_min(&self) -> f32 {
        self.cs as f32 / self.minutes()
    }
    pub fn gold_per_min(&self) -> f32 {
        self.gold as f32 / self.minutes()
    }
    pub fn dmg_per_min(&self) -> f32 {
        self.damage as f32 / self.minutes()
    }
    pub fn remake(&self) -> bool {
        self.duration_s > 0 && self.duration_s < REMAKE_SECONDS
    }
    pub fn kda(&self) -> f32 {
        (self.kills + self.assists) as f32 / (self.deaths.max(1)) as f32
    }
}

#[derive(Clone, Debug, Default)]
pub struct RankInfo {
    pub tier: String,
    pub division: String,
    pub lp: i64,
    pub wins: i64,
    pub losses: i64,
}

impl RankInfo {
    pub fn short(&self) -> String {
        let apex = matches!(self.tier.as_str(), "MASTER" | "GRANDMASTER" | "CHALLENGER");
        if apex {
            format!("{} · {} LP", tier_de(&self.tier), self.lp)
        } else {
            format!("{} {} · {} LP", tier_de(&self.tier), self.division, self.lp)
        }
    }
    pub fn winrate(&self) -> f32 {
        let g = self.wins + self.losses;
        if g == 0 { 0.0 } else { self.wins as f32 * 100.0 / g as f32 }
    }
}

/// Rangname in der eingestellten Sprache (Name aus Gewohnheit: früher nur Deutsch).
pub fn tier_de(tier: &str) -> String {
    if crate::i18n::is_en() {
        let mut c = tier.chars();
        return match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
            None => String::new(),
        };
    }
    match tier {
        "IRON" => "Eisen",
        "BRONZE" => "Bronze",
        "SILVER" => "Silber",
        "GOLD" => "Gold",
        "PLATINUM" => "Platin",
        "EMERALD" => "Smaragd",
        "DIAMOND" => "Diamant",
        "MASTER" => "Meister",
        "GRANDMASTER" => "Großmeister",
        "CHALLENGER" => "Herausforderer",
        other => return other.to_string(),
    }
    .to_string()
}

pub fn tier_color(tier: &str) -> [u8; 3] {
    match tier {
        "IRON" => [120, 110, 105],
        "BRONZE" => [170, 110, 70],
        "SILVER" => [160, 175, 190],
        "GOLD" => [220, 180, 80],
        "PLATINUM" => [104, 184, 168],
        "EMERALD" => [98, 190, 122],
        "DIAMOND" => [132, 168, 228],
        "MASTER" => [204, 130, 190],
        "GRANDMASTER" => [227, 92, 84],
        "CHALLENGER" => [250, 210, 110],
        _ => [131, 146, 173],
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlayerStats {
    pub puuid: String,
    pub name: String,
    pub level: i64,
    pub profile_icon: i64,
    pub solo: Option<RankInfo>,
    pub flex: Option<RankInfo>,
    pub games: Vec<GameRow>,
    /// championId -> (Stufe, Punkte)
    pub mastery: HashMap<i64, (i64, i64)>,
    /// Von LUMA selbst aufgezeichneter LP-Verlauf (nur das eigene Konto).
    pub lp_history: Vec<LpPoint>,
}

/// Ein Punkt im LP-Verlauf.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct LpPoint {
    pub t_ms: i64,
    pub tier: String,
    pub division: String,
    pub lp: i64,
    pub wins: i64,
    pub losses: i64,
}

impl LpPoint {
    pub fn score(&self) -> i64 {
        rank_score(&self.tier, &self.division, self.lp)
    }
}

pub const TIERS: [&str; 10] = ["IRON", "BRONZE", "SILVER", "GOLD", "PLATINUM", "EMERALD", "DIAMOND", "MASTER", "GRANDMASTER", "CHALLENGER"];

/// Rang als eine Zahl: 400 Punkte je Stufe (IV=0, III=100, II=200, I=300) plus LP;
/// ab Meister zählen nur noch die LP über 2800.
pub fn rank_score(tier: &str, division: &str, lp: i64) -> i64 {
    let t = TIERS.iter().position(|x| *x == tier).unwrap_or(0) as i64;
    if t >= 7 {
        return 2800 + lp;
    }
    let d = match division { "III" => 1, "II" => 2, "I" => 3, _ => 0 };
    t * 400 + d * 100 + lp.clamp(0, 100)
}

/// Rollen-Namen in Anzeige-Reihenfolge.
pub const POSITIONS: [&str; 5] = ["Top", "Jungle", "Mid", "ADC", "Support"];

/// Rolle aus `timeline.lane`/`timeline.role` des Clients.
pub fn position_of(lane: &str, role: &str) -> Option<usize> {
    match (lane, role) {
        ("TOP", _) => Some(0),
        ("JUNGLE", _) => Some(1),
        ("MIDDLE" | "MID", _) => Some(2),
        ("BOTTOM" | "BOT", "DUO_SUPPORT" | "SUPPORT") => Some(4),
        ("BOTTOM" | "BOT", _) => Some(3),
        _ => None,
    }
}

/// Rolle eines Spielers aus einem Spiel des Clients: zuerst `teamPosition`/`individualPosition`
/// (falls vorhanden), sonst `timeline.lane`/`timeline.role`.
pub fn position_in(p: &Value) -> Option<usize> {
    for k in ["teamPosition", "individualPosition"] {
        let v = p[k].as_str().or_else(|| p["stats"][k].as_str()).unwrap_or("");
        let r = match v {
            "TOP" => Some(0),
            "JUNGLE" => Some(1),
            "MIDDLE" | "MID" => Some(2),
            "BOTTOM" | "BOT" | "ADC" | "CARRY" => Some(3),
            "UTILITY" | "SUPPORT" => Some(4),
            _ => None,
        };
        if r.is_some() {
            return r;
        }
    }
    position_of(p["timeline"]["lane"].as_str().unwrap_or(""), p["timeline"]["role"].as_str().unwrap_or(""))
}

/// Beschwörerzauber „Zerschmettern“ (nur im Jungle sinnvoll).
pub const SMITE: i64 = 11;

/// Verteilt die fünf Rollen eines Kluft-Teams. Die Angaben des Clients sind nicht immer
/// eindeutig (zwei „Bottom“, fehlende Lane), darum: wer Zerschmettern hat, spielt Jungle;
/// doppelte Rollen behält der mit mehr Vasallen (bei zwei Bottom wird der mit weniger
/// Vasallen Support); bleibt genau eine Rolle frei, bekommt sie der letzte ohne Rolle.
/// Spieler, deren Rolle sich nicht sicher ergibt, bleiben ohne.
pub fn assign_roles(players: &mut [BoardPlayer]) {
    if players.len() != 5 {
        for p in players.iter_mut() {
            p.position = None;
        }
        return;
    }
    let smite = |p: &BoardPlayer| p.spells.0 == SMITE || p.spells.1 == SMITE;
    if players.iter().filter(|p| smite(p)).count() == 1 {
        for p in players.iter_mut() {
            if smite(p) {
                p.position = Some(1);
            } else if p.position == Some(1) {
                p.position = None;
            }
        }
    }
    // zwei Bottom ohne Support: weniger Vasallen = Support
    let bots: Vec<usize> = (0..5).filter(|i| players[*i].position == Some(3)).collect();
    if bots.len() == 2 && !players.iter().any(|p| p.position == Some(4)) {
        let low = if players[bots[0]].cs <= players[bots[1]].cs { bots[0] } else { bots[1] };
        players[low].position = Some(4);
    }
    // doppelte Rollen: der mit den meisten Vasallen behält sie
    for r in 0..5 {
        let mut who: Vec<usize> = (0..5).filter(|i| players[*i].position == Some(r)).collect();
        if who.len() > 1 {
            who.sort_by_key(|i| std::cmp::Reverse(players[*i].cs));
            for i in &who[1..] {
                players[*i].position = None;
            }
        }
    }
    let free: Vec<usize> = (0..5).filter(|r| !players.iter().any(|p| p.position == Some(*r))).collect();
    let open: Vec<usize> = (0..5).filter(|i| players[*i].position.is_none()).collect();
    if free.len() == 1 && open.len() == 1 {
        players[open[0]].position = Some(free[0]);
    }
}

/// Warteschlangen auf der Kluft der Beschwörer (nur dort gibt es Rollen).
pub fn is_rift(queue: i64) -> bool {
    matches!(queue, 400 | 420 | 430 | 440 | 490 | 700 | 830 | 840 | 850 | 870 | 880 | 890)
}

/// Champion-Klasse auf Deutsch (Data-Dragon-Tag).
pub fn class_de(tag: &str) -> &'static str {
    match tag {
        "Fighter" => "Kämpfer",
        "Mage" => "Magier",
        "Assassin" => "Assassine",
        "Tank" => "Tank",
        "Marksman" => "Schütze",
        "Support" => "Unterstützer",
        _ => "Sonstige",
    }
}

#[derive(Clone, Debug, Default)]
pub struct ChampRecord {
    pub champion: i64,
    pub games: usize,
    pub wins: usize,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
}

impl ChampRecord {
    pub fn winrate(&self) -> f32 {
        if self.games == 0 { 0.0 } else { self.wins as f32 * 100.0 / self.games as f32 }
    }
    pub fn kda(&self) -> f32 {
        (self.kills + self.assists) as f32 / self.deaths.max(1) as f32
    }
}

impl PlayerStats {
    pub fn counted(&self) -> impl Iterator<Item = &GameRow> {
        self.games.iter().filter(|g| !g.remake())
    }
    pub fn record(&self) -> ChampRecord {
        let mut r = ChampRecord::default();
        for g in self.counted() {
            r.games += 1;
            r.wins += g.win as usize;
            r.kills += g.kills;
            r.deaths += g.deaths;
            r.assists += g.assists;
        }
        r
    }
    pub fn champ_record(&self, champ: i64) -> ChampRecord {
        let mut r = ChampRecord { champion: champ, ..Default::default() };
        for g in self.counted().filter(|g| g.champion == champ) {
            r.games += 1;
            r.wins += g.win as usize;
            r.kills += g.kills;
            r.deaths += g.deaths;
            r.assists += g.assists;
        }
        r
    }
    pub fn top_champs(&self, n: usize) -> Vec<ChampRecord> {
        let mut champs: Vec<i64> = self.counted().map(|g| g.champion).collect();
        champs.sort();
        champs.dedup();
        let mut recs: Vec<ChampRecord> = champs.into_iter().map(|c| self.champ_record(c)).collect();
        recs.sort_by(|a, b| b.games.cmp(&a.games).then(b.wins.cmp(&a.wins)));
        recs.truncate(n);
        recs
    }
    /// +n = n Siege in Folge, -n = n Niederlagen in Folge.
    pub fn streak(&self) -> i32 {
        let mut it = self.counted();
        let Some(first) = it.next() else { return 0 };
        let mut n = 1;
        for g in it {
            if g.win == first.win { n += 1 } else { break }
        }
        if first.win { n } else { -n }
    }
    pub fn main_rank(&self) -> Option<&RankInfo> {
        self.solo.as_ref().or(self.flex.as_ref())
    }
    pub fn mastery_of(&self, champ: i64) -> Option<(i64, i64)> {
        self.mastery.get(&champ).copied()
    }
    /// Kurze Hinweise wie bei Blitz ("Main", "Siegesserie" …).
    pub fn tags(&self, champ: i64) -> Vec<(String, Tone)> {
        let mut t = Vec::new();
        if let Some((lvl, pts)) = self.mastery_of(champ) {
            if pts >= MAIN_THRESHOLD {
                t.push((format!("★ Main · M{lvl} {}k", pts / 1000), Tone::Good));
            }
        }
        let cr = self.champ_record(champ);
        if champ > 0 && !self.games.is_empty() && cr.games == 0 && self.mastery_of(champ).map_or(true, |m| m.1 < 10_000) {
            t.push(("Erstes Spiel auf dem Champion?".into(), Tone::Bad));
        }
        let s = self.streak();
        if s >= 3 {
            t.push((format!("{s} Siege in Folge"), Tone::Good));
        } else if s <= -3 {
            t.push((format!("{} Niederlagen in Folge", -s), Tone::Bad));
        }
        let r = self.record();
        if r.games >= 8 && r.winrate() >= 65.0 {
            t.push(("Läuft gerade sehr gut".into(), Tone::Good));
        }
        if r.games >= 8 && r.kda() >= 4.0 {
            t.push((format!("KDA {:.1}", r.kda()), Tone::Good));
        }
        t
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Good,
    Bad,
}

pub fn parse_game(g: &Value) -> Option<GameRow> {
    let p = g.get("participants")?.get(0)?;
    let s = p.get("stats")?;
    let i = |k: &str| s.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
    Some(GameRow {
        game_id: g["gameId"].as_i64().unwrap_or(0),
        created_ms: g["gameCreation"].as_i64().unwrap_or(0),
        duration_s: g["gameDuration"].as_i64().unwrap_or(0),
        queue_id: g["queueId"].as_i64().unwrap_or(0),
        mode: g["gameMode"].as_str().unwrap_or("").to_string(),
        champion: p["championId"].as_i64().unwrap_or(0),
        win: s.get("win").and_then(|x| x.as_bool()).unwrap_or(false),
        kills: i("kills"),
        deaths: i("deaths"),
        assists: i("assists"),
        cs: i("totalMinionsKilled") + i("neutralMinionsKilled"),
        items: (0..7).map(|n| i(&format!("item{n}"))).filter(|x| *x > 0).collect(),
        spells: (p["spell1Id"].as_i64().unwrap_or(0), p["spell2Id"].as_i64().unwrap_or(0)),
        gold: i("goldEarned"),
        damage: i("totalDamageDealtToChampions"),
        champ_level: i("champLevel"),
        position: if is_rift(g["queueId"].as_i64().unwrap_or(0)) {
            let sm = p["spell1Id"].as_i64() == Some(SMITE) || p["spell2Id"].as_i64() == Some(SMITE);
            if sm { Some(1) } else { position_in(p) }
        } else {
            None
        },
        team_id: p["teamId"].as_i64().unwrap_or(0),
        augments: augments_of(s),
    })
}

/// `playerAugment1` … `playerAugment6` aus den Spielwerten.
pub fn augments_of(s: &Value) -> Vec<i64> {
    (1..=6).filter_map(|n| s.get(format!("playerAugment{n}")).and_then(|x| x.as_i64())).filter(|x| *x > 0).collect()
}

fn parse_rank(q: &Value) -> Option<RankInfo> {
    let tier = q.get("tier")?.as_str()?.to_string();
    if tier.is_empty() || tier == "NONE" {
        return None;
    }
    Some(RankInfo {
        tier,
        division: q["division"].as_str().unwrap_or("").to_string(),
        lp: q["leaguePoints"].as_i64().unwrap_or(0),
        wins: q["wins"].as_i64().unwrap_or(0),
        losses: q["losses"].as_i64().unwrap_or(0),
    })
}

/// Nur die neuesten 20 Spiele eines Spielers (für den Daten-Sammler; ohne Rang und Mastery).
pub fn recent_games(api: &dyn ClientApi, puuid: &str) -> Vec<GameRow> {
    api.get_slow(&format!("/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex={}", HISTORY_CHUNK - 1))
        .map(|h| h["games"]["games"].as_array().into_iter().flatten().filter_map(parse_game).collect())
        .unwrap_or_default()
}

/// Alle Daten eines Spielers laden. `name` ist ein Anzeigename als Rückfall.
pub fn fetch(api: &dyn ClientApi, puuid: &str, name: &str, games: u32) -> Result<PlayerStats, String> {
    let mut st = PlayerStats { puuid: puuid.to_string(), name: name.to_string(), ..Default::default() };
    if let Some(s) = api.get(&format!("/lol-summoner/v2/summoners/puuid/{puuid}")) {
        let gn = s["gameName"].as_str().unwrap_or("");
        let tl = s["tagLine"].as_str().unwrap_or("");
        if !gn.is_empty() {
            st.name = if tl.is_empty() { gn.to_string() } else { format!("{gn}#{tl}") };
        }
        st.level = s["summonerLevel"].as_i64().unwrap_or(0);
        st.profile_icon = s["profileIconId"].as_i64().unwrap_or(0);
    }
    if let Some(r) = api.get_slow(&format!("/lol-ranked/v1/ranked-stats/{puuid}")) {
        st.solo = parse_rank(&r["queueMap"]["RANKED_SOLO_5x5"]);
        st.flex = parse_rank(&r["queueMap"]["RANKED_FLEX_SR"]);
    }
    if let Some(Value::Array(list)) = api.get_slow(&format!("/lol-champion-mastery/v1/{puuid}/champion-mastery")) {
        for m in list {
            let c = m["championId"].as_i64().unwrap_or(0);
            st.mastery.insert(c, (m["championLevel"].as_i64().unwrap_or(0), m["championPoints"].as_i64().unwrap_or(0)));
        }
    }
    // Eine Anfrage: mehr als die neuesten 20 gibt der Client nicht heraus.
    let end = games.clamp(1, HISTORY_CHUNK) - 1;
    let mut got_any = false;
    if let Some(h) = api.get_slow(&format!("/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex={end}")) {
        got_any = true;
        for g in h["games"]["games"].as_array().into_iter().flatten().filter_map(parse_game) {
            if !st.games.iter().any(|x| x.game_id == g.game_id) {
                st.games.push(g);
            }
        }
    }
    // neueste zuerst
    st.games.sort_by(|a, b| b.created_ms.cmp(&a.created_ms));
    if !got_any && st.solo.is_none() && st.mastery.is_empty() && st.level == 0 {
        return Err("Keine Daten vom Client erhalten".into());
    }
    Ok(st)
}

/// Riot-ID ("Name#TAG") -> puuid, über den Client.
pub fn lookup_riot_id(api: &dyn ClientApi, riot_id: &str) -> Option<String> {
    if let Some(v) = api.get_slow(&format!("/lol-summoner/v1/summoners?name={}", urlencode(riot_id))) {
        if let Some(p) = v["puuid"].as_str().filter(|p| !p.is_empty()) {
            return Some(p.to_string());
        }
    }
    let (gn, tl) = riot_id.split_once('#')?;
    let v = api.get_slow(&format!("/lol-summoner/v1/alias/lookup?gameName={}&tagLine={}", urlencode(gn), urlencode(tl)))?;
    v["puuid"].as_str().filter(|p| !p.is_empty()).map(String::from)
}

pub fn queue_name(queue: i64, mode: &str) -> String {
    match queue {
        420 => "Solo/Duo".into(),
        440 => "Flex".into(),
        400 => "Normal Draft".into(),
        430 => "Normal Blind".into(),
        490 => "Quickplay".into(),
        450 => "ARAM".into(),
        2400 => "ARAM: Mayhem".into(),
        1700 | 1710 => "Arena".into(),
        900 | 1010 => "ARURF".into(),
        1900 => "URF".into(),
        830 | 840 | 850 | 870 | 880 | 890 => "Bots".into(),
        _ => {
            if mode.is_empty() { format!("Queue {queue}") } else { mode_name(mode) }
        }
    }
}

pub fn mode_name(mode: &str) -> String {
    match mode.to_uppercase().as_str() {
        "CLASSIC" | "SR" => "Kluft der Beschwörer".into(),
        "ARAM" => "ARAM".into(),
        "KIWI" => "ARAM: Mayhem".into(),
        "KIWI_JADE" | "KIWIC" => "ARAM: Mayhem Classic".into(),
        "NEXUSBLITZ" | "NEXUS" => "Nexus Blitz".into(),
        "ONEFORALL" => "One for All".into(),
        "ULTBOOK" => "Ultimate Spellbook".into(),
        "BRAWL" => "Brawl".into(),
        "CHERRY" | "ARENA" => "Arena".into(),
        "URF" => "URF".into(),
        "" => "–".into(),
        other => other.to_string(),
    }
}

/// Ein Spieler in der Anzeigetafel eines Spiels.
#[derive(Clone, Debug, Default)]
pub struct BoardPlayer {
    pub puuid: String,
    pub name: String,
    pub champion: i64,
    pub level: i64,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub cs: i64,
    pub gold: i64,
    pub damage: i64,
    pub items: Vec<i64>,
    pub spells: (i64, i64),
    /// Augmente (ARAM: Mayhem, Arena).
    pub augments: Vec<i64>,
    /// Rolle auf der Kluft (0 Top … 4 Support), siehe [`assign_roles`].
    pub position: Option<usize>,
}

impl BoardPlayer {
    pub fn kda(&self) -> f32 {
        (self.kills + self.assists) as f32 / (self.deaths.max(1)) as f32
    }
}

#[derive(Clone, Debug, Default)]
pub struct BoardTeam {
    pub team_id: i64,
    pub win: bool,
    pub players: Vec<BoardPlayer>,
}

impl BoardTeam {
    pub fn kills(&self) -> i64 {
        self.players.iter().map(|p| p.kills).sum()
    }
    pub fn gold(&self) -> i64 {
        self.players.iter().map(|p| p.gold).sum()
    }
    pub fn damage(&self) -> i64 {
        self.players.iter().map(|p| p.damage).sum()
    }
}

/// Ein ganzes Spiel mit allen zehn Spielern (wie Blitz' Spiel-Ansicht).
#[derive(Clone, Debug, Default)]
pub struct GameDetail {
    pub game_id: i64,
    pub created_ms: i64,
    pub duration_s: i64,
    pub queue_id: i64,
    pub mode: String,
    pub teams: Vec<BoardTeam>,
}

impl GameDetail {
    pub fn max_damage(&self) -> i64 {
        self.teams.iter().flat_map(|t| t.players.iter()).map(|p| p.damage).max().unwrap_or(1).max(1)
    }
}

/// Ganzes Spiel über den Client laden: `/lol-match-history/v1/games/{id}`.
pub fn fetch_game(api: &dyn ClientApi, game_id: i64) -> Option<GameDetail> {
    let g = api.get_slow(&format!("/lol-match-history/v1/games/{game_id}"))?;
    let parts = g.get("participants")?.as_array()?;
    let mut names: HashMap<i64, (String, String)> = HashMap::new();
    for id in g["participantIdentities"].as_array().into_iter().flatten() {
        let pl = &id["player"];
        let gn = pl["gameName"].as_str().unwrap_or("");
        let tl = pl["tagLine"].as_str().unwrap_or("");
        let name = if !gn.is_empty() {
            if tl.is_empty() { gn.to_string() } else { format!("{gn}#{tl}") }
        } else {
            pl["summonerName"].as_str().unwrap_or("?").to_string()
        };
        names.insert(id["participantId"].as_i64().unwrap_or(0), (pl["puuid"].as_str().unwrap_or("").to_string(), name));
    }
    let mut teams: Vec<BoardTeam> = Vec::new();
    for t in g["teams"].as_array().into_iter().flatten() {
        teams.push(BoardTeam {
            team_id: t["teamId"].as_i64().unwrap_or(0),
            win: t["win"].as_str().map(|w| w == "Win").or_else(|| t["win"].as_bool()).unwrap_or(false),
            players: Vec::new(),
        });
    }
    for p in parts {
        let s = &p["stats"];
        let i = |k: &str| s.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
        // Arena: 8 Zweier-Teams (playerSubteamId) statt 2 großer Teams; Sieg je Spieler
        let arena = matches!(g["queueId"].as_i64(), Some(1700) | Some(1710)) || g["gameMode"].as_str() == Some("CHERRY");
        let sub = p["playerSubteamId"].as_i64().or_else(|| s["playerSubteamId"].as_i64()).filter(|x| *x > 0);
        let team_id = match (arena, sub) {
            (true, Some(x)) => 1000 + x,
            _ => p["teamId"].as_i64().unwrap_or(100),
        };
        let (puuid, name) = names.get(&p["participantId"].as_i64().unwrap_or(0)).cloned().unwrap_or_default();
        let bp = BoardPlayer {
            puuid,
            name,
            champion: p["championId"].as_i64().unwrap_or(0),
            level: i("champLevel"),
            kills: i("kills"),
            deaths: i("deaths"),
            assists: i("assists"),
            cs: i("totalMinionsKilled") + i("neutralMinionsKilled"),
            gold: i("goldEarned"),
            damage: i("totalDamageDealtToChampions"),
            items: (0..7).map(|n| i(&format!("item{n}"))).filter(|x| *x > 0).collect(),
            spells: (p["spell1Id"].as_i64().unwrap_or(0), p["spell2Id"].as_i64().unwrap_or(0)),
            augments: augments_of(s),
            position: position_in(p),
        };
        let win = s.get("win").and_then(|x| x.as_bool());
        let idx = match teams.iter().position(|t| t.team_id == team_id) {
            Some(i) => i,
            None => {
                teams.push(BoardTeam { team_id, win: win.unwrap_or(false), players: Vec::new() });
                teams.len() - 1
            }
        };
        if let Some(w) = win {
            teams[idx].win = w;
        }
        teams[idx].players.push(bp);
    }
    teams.sort_by_key(|t| t.team_id);
    // Rollen nur auf der Kluft (fünf gegen fünf)
    let rift = is_rift(g["queueId"].as_i64().unwrap_or(0)) || (g["gameMode"].as_str() == Some("CLASSIC") && g["mapId"].as_i64().is_none_or(|m| m == 11));
    for t in teams.iter_mut() {
        if rift {
            assign_roles(&mut t.players);
        } else {
            for p in t.players.iter_mut() {
                p.position = None;
            }
        }
    }
    if teams.iter().all(|t| t.players.is_empty()) {
        return None;
    }
    Some(GameDetail {
        game_id,
        created_ms: g["gameCreation"].as_i64().unwrap_or(0),
        duration_s: g["gameDuration"].as_i64().unwrap_or(0),
        queue_id: g["queueId"].as_i64().unwrap_or(0),
        mode: g["gameMode"].as_str().unwrap_or("").to_string(),
        teams,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pl(pos: Option<usize>, cs: i64, smite: bool) -> BoardPlayer {
        BoardPlayer { position: pos, cs, spells: (4, if smite { SMITE } else { 14 }), ..Default::default() }
    }

    #[test]
    fn roles_from_unclear_client_data() {
        // zwei Bottom ohne Support, Jungler ohne Lane aber mit Zerschmettern
        let mut t = vec![pl(Some(0), 180, false), pl(None, 40, true), pl(Some(2), 190, false), pl(Some(3), 210, false), pl(Some(3), 30, false)];
        assign_roles(&mut t);
        let got: Vec<Option<usize>> = t.iter().map(|p| p.position).collect();
        assert_eq!(got, vec![Some(0), Some(1), Some(2), Some(3), Some(4)]);
        // eine Rolle doppelt, eine frei: der mit weniger Vasallen verliert sie, der letzte Platz wird ergänzt
        let mut t = vec![pl(Some(0), 180, false), pl(Some(0), 120, false), pl(Some(1), 30, true), pl(Some(3), 210, false), pl(Some(4), 30, false)];
        assign_roles(&mut t);
        assert_eq!(t[0].position, Some(0));
        assert_eq!(t[1].position, Some(2));
        // Arena/ARAM-Teams (nicht fünf): keine Rollen
        let mut t = vec![pl(Some(0), 1, false), pl(Some(1), 1, false)];
        assign_roles(&mut t);
        assert!(t.iter().all(|p| p.position.is_none()));
        assert_eq!(position_in(&serde_json::json!({"teamPosition": "UTILITY"})), Some(4));
        assert_eq!(position_in(&serde_json::json!({"timeline": {"lane": "BOTTOM", "role": "DUO_SUPPORT"}})), Some(4));
    }
}
