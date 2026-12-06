//! Automatische Runen, Beschwörerzauber und Items.
//!
//! - Runen & Zauber: Riots eigene Empfehlung aus dem Client
//!   (/lol-perks/v1/recommended-pages/…), passend zu Champion, Rolle und Karte.
//! - Items: aus echten Spielen berechnet (wie LUMA): jedes Spiel, das die App
//!   sieht (eigene Spiele und die letzten Spiele aller Mitspieler), wird
//!   gespeichert; dazu die vorhandenen LUMA-Daten und – falls eingerichtet –
//!   der eigene Community-Server.
//! - Schreiben wie Blitz: Datei "!!!luma-0.json" im Ordner
//!   Config/Global/Recommended des Spiels (priority, sortrank 1000000000),
//!   ersatzweise als Item-Set über den Client (wie LUMA).

use crate::ddragon;
use crate::lcu::ClientApi;
use crate::settings::{app_dir, luma_dir};
use crate::stats::GameRow;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// Namens-Präfix der eigenen Runenseite (LUMA: "LUMA: ", Blitz: "Blitz: ").
pub const RUNE_PAGE_PREFIX: &str = "LUMA: ";
/// Frühere eigene Präfixe (werden beim Setzen mit aufgeräumt).
pub const OLD_RUNE_PAGE_PREFIXES: [&str; 2] = ["Rift: ", "BlitzClone: "];
/// Runenseiten-Namen kürzt der Client auf 25 Zeichen (LUMA lcu_client.py).
pub const RUNE_PAGE_NAME_MAX: usize = 25;
/// Blitz: sortrank 1000000000 für den ersten Build (items.js ITEM_COUNT_START_FROM).
pub const ITEM_SORTRANK: i64 = 1_000_000_000;
pub const ITEM_FILE_PREFIX: &str = "!!!luma-";
const OLD_ITEM_FILE_PREFIX: &str = "!!!rift-";
/// Item-Empfehlung (LUMA item_builds.py).
pub const MIN_CHAMP_GAMES: usize = 3;
pub const CORE_SIZE: usize = 3;
pub const SITUATIONAL_SIZE: usize = 3;
pub const MIN_ITEM_GOLD: i64 = 900;

/// Modusgruppe für die Item-Statistik.
pub fn mode_group(queue: i64, mode: &str) -> &'static str {
    let m = mode.to_uppercase();
    if queue == 2400 || m.starts_with("KIWI") {
        "KIWI"
    } else if queue == 450 || m == "ARAM" {
        "ARAM"
    } else if queue == 1700 || queue == 1710 || m == "CHERRY" {
        "ARENA"
    } else {
        "SR"
    }
}

pub fn map_for_group(group: &str) -> i64 {
    match group {
        "KIWI" | "ARAM" => 12,
        "ARENA" => 30,
        _ => 11,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BuildSample {
    pub c: i64,
    pub w: bool,
    pub i: Vec<i64>,
    #[serde(default)]
    pub g: String,
    /// Augmente (ARAM: Mayhem, Arena).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub a: Vec<i64>,
    /// Rolle auf der Kluft (0 Top … 4 Support).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p: Option<u8>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct ItemDb {
    pub seen: HashSet<String>,
    pub samples: Vec<BuildSample>,
    /// Augment-Statistik aus der eigenen LUMA-Installation
    /// (`augment_stats.json`): Champion → Augment → (Spiele, Siege).
    #[serde(default)]
    pub luma_augments: HashMap<i64, HashMap<i64, (u32, u32)>>,
    #[serde(skip)]
    pub community: HashMap<String, Value>,
    #[serde(skip)]
    dirty: bool,
}

fn db_path() -> PathBuf {
    app_dir().join("item_builds.json")
}

impl ItemDb {
    pub fn load() -> Self {
        let mut db: ItemDb = std::fs::read_to_string(db_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        if db.samples.is_empty() {
            db.import_luma();
        }
        if db.luma_augments.is_empty() && db.import_luma_augments() > 0 {
            db.dirty = true;
            db.save();
        }
        db.load_community_cache();
        db
    }

    /// Übernimmt %APPDATA%\LUMA\item_builds.json (Builds aller 10 Spieler aus
    /// deinen ARAM: Mayhem-Spielen).
    pub fn import_luma(&mut self) -> usize {
        let Some(dir) = luma_dir() else { return 0 };
        let Ok(text) = std::fs::read_to_string(dir.join("item_builds.json")) else { return 0 };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { return 0 };
        let mut n = 0;
        if let Some(Value::Object(builds)) = v.get("builds") {
            for (champ, list) in builds {
                let Ok(c) = champ.parse::<i64>() else { continue };
                for b in list.as_array().cloned().unwrap_or_default() {
                    let items: Vec<i64> = b["items"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
                    if items.is_empty() {
                        continue;
                    }
                    self.samples.push(BuildSample { c, w: b["win"].as_bool().unwrap_or(false), i: items, g: "KIWI".into(), a: Vec::new(), p: None });
                    n += 1;
                }
            }
        }
        if let Some(Value::Array(p)) = v.get("processed") {
            for id in p {
                if let Some(id) = id.as_i64() {
                    self.seen.insert(format!("luma:{id}"));
                }
            }
        }
        self.dirty = n > 0;
        self.save();
        n
    }

    /// Übernimmt %APPDATA%\LUMA\augment_stats.json (Augmente aller 10 Spieler
    /// aus deinen ARAM: Mayhem-Spielen).
    pub fn import_luma_augments(&mut self) -> usize {
        let Some(dir) = luma_dir() else { return 0 };
        let Ok(text) = std::fs::read_to_string(dir.join("augment_stats.json")) else { return 0 };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { return 0 };
        let mut n = 0;
        if let Some(Value::Object(champs)) = v.get("champions") {
            for (c, m) in champs {
                let Ok(c) = c.parse::<i64>() else { continue };
                let Value::Object(m) = m else { continue };
                let e = self.luma_augments.entry(c).or_default();
                for (a, gw) in m {
                    let (Ok(a), Some(arr)) = (a.parse::<i64>(), gw.as_array()) else { continue };
                    let g = arr.first().and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    let w = arr.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    if g > 0 {
                        e.insert(a, (g, w));
                        n += 1;
                    }
                }
            }
        }
        n
    }

    fn load_community_cache(&mut self) {
        for dir in [Some(app_dir().join("cache")), luma_dir().map(|d| d.join("cache"))].into_iter().flatten() {
            if let Ok(t) = std::fs::read_to_string(dir.join("community_KIWI.json")) {
                if let Ok(v) = serde_json::from_str::<Value>(&t) {
                    self.community.insert("KIWI".into(), v);
                    break;
                }
            }
        }
    }

    pub fn set_community(&mut self, group: &str, v: Value) {
        let dir = app_dir().join("cache");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(format!("community_{group}.json")), v.to_string());
        self.community.insert(group.to_string(), v);
    }

    /// Ein Spiel eines Spielers aufnehmen (doppelte werden ignoriert).
    pub fn add_game(&mut self, row: &GameRow) -> bool {
        if row.items.is_empty() || row.champion == 0 || row.remake() {
            return false;
        }
        let key = format!("{}:{}", row.game_id, row.champion);
        if row.game_id == 0 || !self.seen.insert(key) {
            return false;
        }
        self.samples.push(BuildSample {
            c: row.champion,
            w: row.win,
            i: row.items.clone(),
            g: mode_group(row.queue_id, &row.mode).to_string(),
            a: row.augments.clone(),
            p: row.position.map(|p| p as u8),
        });
        self.dirty = true;
        true
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        if let Ok(t) = serde_json::to_string(self) {
            let p = db_path();
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, t).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
                self.dirty = false;
            }
        }
    }

    pub fn games_for(&self, champ: i64, group: &str) -> usize {
        self.samples.iter().filter(|s| s.c == champ && s.g == group).count()
    }

    /// Empfohlener Build für Champion + Modusgruppe.
    pub fn recommend(&self, champ: i64, group: &str) -> ItemPlan {
        let mut plan = ItemPlan { champion: champ, group: group.to_string(), ..Default::default() };
        // Reihenfolge der Datenquellen: gleiche Modusgruppe, dann verwandte.
        let groups: Vec<&str> = match group {
            "KIWI" => vec!["KIWI", "ARAM", "SR"],
            "ARAM" => vec!["ARAM", "KIWI", "SR"],
            "ARENA" => vec!["ARENA", "SR"],
            _ => vec!["SR", "ARAM", "KIWI"],
        };
        let mut pool: Vec<&BuildSample> = Vec::new();
        let mut used_group = group.to_string();
        for g in &groups {
            pool = self.samples.iter().filter(|s| s.c == champ && s.g == *g).collect();
            if !pool.is_empty() {
                used_group = g.to_string();
                break;
            }
        }
        let own_games = pool.len();
        // Community (nur KIWI vorhanden): item -> [Spiele, Siege, Positionssumme, geordnet]
        let mut community_items: HashMap<i64, (f64, f64, f64)> = HashMap::new();
        let mut community_games = 0usize;
        if let Some(c) = self.community.get(&used_group) {
            community_games = c["champs"][champ.to_string()][0].as_u64().unwrap_or(0) as usize;
            if let Some(Value::Object(m)) = c["items"].get(champ.to_string()) {
                for (id, v) in m {
                    if let (Ok(id), Some(a)) = (id.parse::<i64>(), v.as_array()) {
                        let f = |i: usize| a.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0);
                        community_items.insert(id, (f(0), f(1), f(2)));
                    }
                }
            }
        }
        // Eigene Spiele stecken (wenn hochgeladen) schon in der Community-Statistik:
        // dann die größere Quelle nehmen, nicht addieren (wie LUMA).
        let use_community = community_games >= own_games && !community_items.is_empty();
        let mut similar = false;
        let mut weighted: Vec<(&BuildSample, f64)> = if use_community { Vec::new() } else { pool.iter().map(|s| (*s, 1.0)).collect() };
        if !use_community && own_games < MIN_CHAMP_GAMES {
            if let Some(me) = ddragon::champion(champ) {
                let ap = me.magic >= me.attack;
                let tag = me.tags.first().cloned().unwrap_or_default();
                let sim: Vec<&BuildSample> = self
                    .samples
                    .iter()
                    .filter(|s| s.c != champ && s.g == used_group)
                    .filter(|s| {
                        ddragon::champion(s.c).is_some_and(|c| c.tags.first() == Some(&tag) && (c.magic >= c.attack) == ap)
                    })
                    .collect();
                if !sim.is_empty() {
                    similar = true;
                    for w in weighted.iter_mut() {
                        w.1 = 3.0; // eigene Spiele auf dem Champion zählen dreifach
                    }
                    weighted.extend(sim.into_iter().map(|s| (s, 1.0)));
                }
            }
        }
        let mut stats: HashMap<i64, (f64, f64, f64)> = HashMap::new();
        if use_community {
            for (id, (g, w, pos)) in &community_items {
                if usable(*id) {
                    stats.insert(*id, (*g, *w, *pos));
                }
            }
        }
        for (s, weight) in &weighted {
            let mut pos = 0.0;
            for id in &s.i {
                if !usable(*id) {
                    continue;
                }
                let e = stats.entry(*id).or_default();
                e.0 += weight;
                e.1 += if s.w { *weight } else { 0.0 };
                e.2 += pos * weight;
                pos += 1.0;
            }
        }
        let score = |g: f64, w: f64| g * (0.75 + 0.5 * ((w + 2.5) / (g + 5.0)));
        let mut picks: Vec<ItemPick> = stats
            .into_iter()
            .filter(|(_, v)| v.0 > 0.0)
            .map(|(id, (g, w, pos))| ItemPick { id, games: g, wins: w, avg_pos: pos / g, score: score(g, w) })
            .collect();
        picks.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        let (boots, main): (Vec<ItemPick>, Vec<ItemPick>) = picks.into_iter().partition(|p| ddragon::item(p.id).is_some_and(|i| i.boots));
        let mut core: Vec<ItemPick> = main.iter().take(CORE_SIZE).cloned().collect();
        core.sort_by(|a, b| a.avg_pos.partial_cmp(&b.avg_pos).unwrap_or(std::cmp::Ordering::Equal));
        plan.core = core;
        plan.situational = main.iter().skip(CORE_SIZE).take(SITUATIONAL_SIZE).cloned().collect();
        plan.boots = boots.into_iter().next();
        plan.games = if use_community { community_games } else { own_games };
        plan.similar = similar;
        let name = ddragon::champion_name(champ);
        let mut src = if use_community {
            format!("{} Community-Spiele auf {name}", community_games)
        } else if own_games == 0 {
            format!("keine Spiele auf {name}")
        } else {
            format!("{own_games} Spiele auf {name}")
        };
        if used_group != group && !pool.is_empty() {
            src += &format!(" (Daten aus {})", crate::stats::mode_name(&used_group));
        }
        if similar {
            src += " + ähnliche Champions";
        }
        plan.source = src;
        plan
    }
}

fn usable(id: i64) -> bool {
    ddragon::item(id).is_some_and(|i| (i.complete || i.boots) && i.gold >= MIN_ITEM_GOLD)
}

#[derive(Clone, Debug, Default)]
pub struct ItemPick {
    pub id: i64,
    pub games: f64,
    pub wins: f64,
    pub avg_pos: f64,
    pub score: f64,
}

impl ItemPick {
    pub fn winrate(&self) -> f64 {
        if self.games > 0.0 { self.wins * 100.0 / self.games } else { 0.0 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ItemPlan {
    pub champion: i64,
    pub group: String,
    pub core: Vec<ItemPick>,
    pub situational: Vec<ItemPick>,
    pub boots: Option<ItemPick>,
    pub games: usize,
    pub similar: bool,
    pub source: String,
}

impl ItemPlan {
    pub fn is_empty(&self) -> bool {
        self.core.is_empty() && self.boots.is_none()
    }
    /// Startitems/Verbrauchsgüter je Modus (geschätzt, Standard-Shop).
    pub fn starters(&self) -> Vec<i64> {
        match self.group.as_str() {
            "SR" => vec![2003, 2055, 3340],
            "ARENA" => vec![],
            _ => vec![2003],
        }
    }
    /// Blöcke im Format des Spiels, Titel im Stil von Blitz.
    pub fn blocks(&self) -> Vec<Value> {
        let block = |title: String, ids: Vec<i64>| {
            json!({
                "recMath": false, "minSummonerLevel": -1, "maxSummonerLevel": -1,
                "showIfSummonerSpell": "", "hideIfSummonerSpell": "",
                "type": title,
                "items": ids.iter().map(|i| json!({"id": i.to_string(), "count": 1})).collect::<Vec<_>>()
            })
        };
        let mut out = Vec::new();
        let starters = self.starters();
        if !starters.is_empty() {
            out.push(block("Start & Verbrauchsgüter".into(), starters));
        }
        if !self.core.is_empty() {
            let g: f64 = self.core.iter().map(|p| p.games).sum::<f64>() / self.core.len() as f64;
            let w: f64 = self.core.iter().map(|p| p.wins).sum::<f64>() / self.core.len() as f64;
            let wr = if g > 0.0 { w * 100.0 / g } else { 0.0 };
            let mut ids: Vec<i64> = self.core.iter().map(|p| p.id).collect();
            if let Some(b) = &self.boots {
                ids.insert(1.min(ids.len()), b.id);
            }
            out.push(block(format!("Kern-Build ({wr:.0}% Siegquote · {} Spiele) – Reihenfolge links → rechts", self.games), ids));
        } else if let Some(b) = &self.boots {
            out.push(block("Stiefel".into(), vec![b.id]));
        }
        if !self.situational.is_empty() {
            out.push(block("Situativ".into(), self.situational.iter().map(|p| p.id).collect()));
        }
        out
    }
}

// ------------------------------------------------------------------------
// Runen

#[derive(Clone, Debug, Default)]
pub struct RunePlan {
    pub primary: i64,
    pub secondary: i64,
    pub perks: Vec<i64>,
    pub spells: Option<(i64, i64)>,
    pub source: String,
}

/// Riots empfohlene Runenseite (wie der Client sie unter "Empfohlen" zeigt).
pub fn recommended_runes(api: &dyn ClientApi, champ: i64, position: &str, map: i64) -> Option<RunePlan> {
    let pos = if position.is_empty() { "NONE" } else { position };
    let mut paths = vec![format!("/lol-perks/v1/recommended-pages/champion/{champ}/position/{pos}/map/{map}")];
    if pos != "NONE" {
        paths.push(format!("/lol-perks/v1/recommended-pages/champion/{champ}/position/NONE/map/{map}"));
    }
    for path in paths {
        let Some(Value::Array(pages)) = api.get_slow(&path) else { continue };
        for page in pages {
            if let Some(plan) = parse_recommended(&page) {
                return Some(plan);
            }
        }
    }
    None
}

fn parse_recommended(page: &Value) -> Option<RunePlan> {
    let perks: Vec<i64> = page
        .get("perks")
        .and_then(|p| p.as_array())
        .map(|a| a.iter().filter_map(|x| x.get("id").and_then(|i| i.as_i64()).or_else(|| x.as_i64())).collect())
        .or_else(|| page.get("selectedPerkIds").and_then(|p| p.as_array()).map(|a| a.iter().filter_map(|x| x.as_i64()).collect()))?;
    if perks.len() < 6 {
        return None;
    }
    let primary = page.get("primaryPerkStyleId").or_else(|| page.get("primaryStyleId")).and_then(|x| x.as_i64())?;
    let secondary = page.get("secondaryPerkStyleId").or_else(|| page.get("subStyleId")).and_then(|x| x.as_i64())?;
    let spells = page
        .get("summonerSpellIds")
        .and_then(|s| s.as_array())
        .filter(|a| a.len() == 2)
        .map(|a| (a[0].as_i64().unwrap_or(0), a[1].as_i64().unwrap_or(0)))
        .filter(|(a, b)| *a > 0 && *b > 0);
    Some(RunePlan { primary, secondary, perks, spells, source: "Riot-Empfehlung".into() })
}

/// Legt die Runenseite an und aktiviert sie; ersetzt nur eigene Seiten.
pub fn apply_runes(api: &dyn ClientApi, plan: &RunePlan, champ_name: &str, overwrite_current: bool) -> Result<String, String> {
    let pages = match api.get("/lol-perks/v1/pages") {
        Some(Value::Array(p)) => p,
        _ => return Err("Runenseiten konnten nicht gelesen werden.".into()),
    };
    let name: String = format!("{RUNE_PAGE_PREFIX}{champ_name}").chars().take(RUNE_PAGE_NAME_MAX).collect();
    for p in &pages {
        let n = p["name"].as_str().unwrap_or("");
        if (n.starts_with(RUNE_PAGE_PREFIX) || OLD_RUNE_PAGE_PREFIXES.iter().any(|o| n.starts_with(o))) && p["isDeletable"].as_bool().unwrap_or(true) {
            if let Some(id) = p["id"].as_i64() {
                api.send("DELETE", &format!("/lol-perks/v1/pages/{id}"), None);
            }
        }
    }
    let mut replaced = String::new();
    let inventory = api.get("/lol-perks/v1/inventory").unwrap_or(Value::Null);
    if inventory["canAddCustomPage"].as_bool() == Some(false) {
        let current = pages.iter().find(|p| p["current"].as_bool() == Some(true) && p["isDeletable"].as_bool() == Some(true));
        match (overwrite_current, current) {
            (true, Some(c)) => {
                if let Some(id) = c["id"].as_i64() {
                    api.send("DELETE", &format!("/lol-perks/v1/pages/{id}"), None);
                }
                replaced = format!(" (ersetzt: „{}“)", c["name"].as_str().unwrap_or(""));
            }
            _ => return Err("Kein freier Runenseiten-Platz – in den Einstellungen „Aktuelle Seite ersetzen“ erlauben.".into()),
        }
    }
    let body = json!({
        "name": name,
        "primaryStyleId": plan.primary,
        "subStyleId": plan.secondary,
        "selectedPerkIds": plan.perks,
        "current": true,
    });
    match api.send("POST", "/lol-perks/v1/pages", Some(&body)) {
        Some((s, _)) if (200..300).contains(&s) => Ok(format!("Runenseite „{name}“ gesetzt{replaced}.")),
        Some((s, v)) => Err(format!(
            "Client hat die Runenseite abgelehnt (HTTP {s}){}",
            v.and_then(|v| v["message"].as_str().map(|m| format!(": {m}"))).unwrap_or_default()
        )),
        None => Err("Keine Antwort vom Client.".into()),
    }
}

/// Zauber setzen; Flash auf die Wunschtaste legen.
pub fn apply_spells(api: &dyn ClientApi, spells: (i64, i64), flash_key: &str) -> Result<String, String> {
    let (mut a, mut b) = spells;
    const FLASH: i64 = 4;
    if flash_key == "D" && b == FLASH {
        std::mem::swap(&mut a, &mut b);
    } else if flash_key == "F" && a == FLASH {
        std::mem::swap(&mut a, &mut b);
    }
    match api.send("PATCH", "/lol-champ-select/v1/session/my-selection", Some(&json!({"spell1Id": a, "spell2Id": b}))) {
        Some((s, _)) if (200..300).contains(&s) => Ok(format!("Zauber gesetzt: {} + {}", ddragon::spell_name(a), ddragon::spell_name(b))),
        _ => Err("Zauber konnten nicht gesetzt werden.".into()),
    }
}

/// Item-Build schreiben: wie Blitz in den Empfohlen-Ordner, sonst als Item-Set.
pub fn apply_items(api: &dyn ClientApi, plan: &ItemPlan, method: &str) -> Result<String, String> {
    let champ = ddragon::champion(plan.champion);
    let champ_id = champ.as_ref().map(|c| c.id.clone()).unwrap_or_default();
    let champ_name = champ.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| ddragon::champion_name(plan.champion));
    let title = format!("{RUNE_PAGE_PREFIX}{champ_name} ({})", crate::stats::mode_name(&plan.group));
    let blocks = plan.blocks();
    if method != "itemset" {
        if let Some(dir) = recommended_dir(api) {
            let _ = std::fs::create_dir_all(&dir);
            clear_item_files(&dir);
            let file = dir.join(format!("{ITEM_FILE_PREFIX}0.json"));
            let body = json!({
                "title": title, "type": "custom", "map": "any", "mode": "any",
                "priority": true, "sortrank": ITEM_SORTRANK,
                "championKey": champ_id, "associatedChampions": [plan.champion], "associatedMaps": [],
                "blocks": blocks,
            });
            return match std::fs::write(&file, body.to_string()) {
                Ok(_) => Ok(format!("Item-Build „{title}“ in den Shop geschrieben.")),
                Err(e) => Err(format!("Item-Build konnte nicht geschrieben werden: {e}")),
            };
        }
    }
    // Item-Set über den Client
    let me = api.get("/lol-summoner/v1/current-summoner").ok_or("Keine Verbindung zum Client.")?;
    let sid = me["summonerId"].as_i64().unwrap_or(0);
    let path = format!("/lol-item-sets/v1/item-sets/{sid}/sets");
    let mut data = api.get(&path).ok_or("Item-Sets konnten nicht gelesen werden.")?;
    let uid = format!("luma-{}", plan.champion);
    let old_uid = format!("rift-{}", plan.champion);
    let mut sets: Vec<Value> = data["itemSets"].as_array().cloned().unwrap_or_default();
    sets.retain(|s| s["uid"].as_str() != Some(uid.as_str()) && s["uid"].as_str() != Some(old_uid.as_str()));
    sets.push(json!({
        "uid": uid, "title": title, "associatedChampions": [plan.champion], "associatedMaps": [],
        "blocks": blocks, "map": "any", "mode": "any", "type": "custom", "sortrank": 0,
        "startedFrom": "blank", "preferredItemSlots": [],
    }));
    data["itemSets"] = Value::Array(sets);
    match api.send("PUT", &path, Some(&data)) {
        Some((s, _)) if (200..300).contains(&s) => Ok(format!("Item-Set „{title}“ gesetzt.")),
        Some((s, _)) => Err(format!("Item-Set abgelehnt (HTTP {s}).")),
        None => Err("Keine Antwort vom Client.".into()),
    }
}

pub fn recommended_dir(api: &dyn ClientApi) -> Option<PathBuf> {
    if api.is_demo() {
        return Some(app_dir().join("demo-league").join("Config").join("Global").join("Recommended"));
    }
    let dir = api.league_dir()?;
    let cfg = dir.join("Config");
    cfg.exists().then(|| cfg.join("Global").join("Recommended"))
}

pub fn clear_item_files(dir: &std::path::Path) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if (n.starts_with(ITEM_FILE_PREFIX) || n.starts_with(OLD_ITEM_FILE_PREFIX)) && n.ends_with(".json") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}
