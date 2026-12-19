//! Spieldaten (Champions, Items, Runen, Zauber) von Riots Data Dragon,
//! auf der Festplatte zwischengespeichert. Ohne Internet gibt es eine kleine
//! eingebaute Liste, damit die App (und der Demo-Modus) trotzdem läuft.

use crate::settings::app_dir;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};

/// Sprache der Namen (Champions, Items, Runen, Zauber): folgt der App-Sprache.
pub fn lang() -> &'static str {
    crate::i18n::data_locale()
}

#[derive(Clone, Debug, Default)]
pub struct Champion {
    pub key: i64,
    pub id: String,
    pub name: String,
    pub tags: Vec<String>,
    pub attack: f32,
    pub magic: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Item {
    pub id: i64,
    pub name: String,
    pub gold: i64,
    pub complete: bool,
    pub boots: bool,
    /// Werte aus item.json „stats“: Fähigkeitsstärke, Angriffsschaden, Krit-Chance,
    /// Angriffstempo (Anteil), Leben, Rüstung, Magieresistenz.
    pub ap: f32,
    pub ad: f32,
    pub crit: f32,
    pub aspd: f32,
    pub hp: f32,
    pub armor: f32,
    pub mr: f32,
    /// Item-Kennzeichen „SpellDamage“ / „Damage“ (manche Items geben den Wert ohne „stats“).
    pub magic_tag: bool,
    pub damage_tag: bool,
}

impl Item {
    pub fn is_ap(&self) -> bool {
        self.ap > 0.0 || self.magic_tag
    }
    pub fn is_ad(&self) -> bool {
        self.ad > 0.0 || self.damage_tag
    }
    pub fn is_crit(&self) -> bool {
        self.crit > 0.0
    }
    pub fn is_as(&self) -> bool {
        self.aspd > 0.0
    }
    pub fn is_def(&self) -> bool {
        self.hp > 0.0 || self.armor > 0.0 || self.mr > 0.0
    }
}

#[derive(Clone, Debug, Default)]
pub struct Rune {
    pub id: i64,
    pub name: String,
    pub icon: String,
    pub style: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Spell {
    pub key: i64,
    pub id: String,
    pub name: String,
}

#[derive(Default)]
pub struct GameData {
    pub version: String,
    pub champions: HashMap<i64, Champion>,
    pub items: HashMap<i64, Item>,
    pub runes: HashMap<i64, Rune>,
    pub spells: HashMap<i64, Spell>,
    pub from_network: bool,
}

fn store() -> &'static RwLock<GameData> {
    static S: OnceLock<RwLock<GameData>> = OnceLock::new();
    S.get_or_init(|| RwLock::new(builtin()))
}

pub fn with<R>(f: impl FnOnce(&GameData) -> R) -> R {
    f(&store().read().unwrap())
}

pub fn version() -> String {
    with(|d| d.version.clone())
}
pub fn champion(key: i64) -> Option<Champion> {
    with(|d| d.champions.get(&key).cloned())
}
pub fn champion_name(key: i64) -> String {
    champion(key).map(|c| c.name).unwrap_or_else(|| if key > 0 { format!("Champion {key}") } else { "–".into() })
}
pub fn champion_by_name(name: &str) -> Option<Champion> {
    let n = normalize(name);
    with(|d| d.champions.values().find(|c| normalize(&c.id) == n || normalize(&c.name) == n).cloned())
}
pub fn item(id: i64) -> Option<Item> {
    with(|d| d.items.get(&id).cloned())
}
pub fn item_name(id: i64) -> String {
    item(id).map(|i| i.name).unwrap_or_else(|| format!("Item {id}"))
}
pub fn rune(id: i64) -> Option<Rune> {
    with(|d| d.runes.get(&id).cloned())
}
pub fn rune_name(id: i64) -> String {
    rune(id).map(|r| r.name).unwrap_or_else(|| shard_name(id).unwrap_or_else(|| format!("Rune {id}")))
}
pub fn spell(key: i64) -> Option<Spell> {
    with(|d| d.spells.get(&key).cloned())
}
pub fn spell_name(key: i64) -> String {
    spell(key).map(|s| s.name).unwrap_or_else(|| format!("Zauber {key}"))
}

pub fn normalize(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Statuswerte-Runen (Shards) stehen nicht in Data Dragon.
pub fn shard_name(id: i64) -> Option<String> {
    Some(
        match id {
            5001 => "Leben (skalierend)",
            5002 => "Rüstung",
            5003 => "Magieresistenz",
            5005 => "Angriffstempo",
            5007 => "Fähigkeitstempo",
            5008 => "Adaptive Kraft",
            5010 => "Lauftempo",
            5011 => "Leben",
            5013 => "Zähigkeit",
            _ => return None,
        }
        .to_string(),
    )
}

pub fn style_name(id: i64) -> String {
    match id {
        8000 => "Präzision",
        8100 => "Herrschaft",
        8200 => "Zauberei",
        8300 => "Inspiration",
        8400 => "Entschlossenheit",
        _ => "Runen",
    }
    .to_string()
}

pub fn style_color(id: i64) -> [u8; 3] {
    match id {
        8000 => [200, 170, 110],
        8100 => [212, 70, 70],
        8200 => [132, 156, 218],
        8300 => [70, 190, 200],
        8400 => [90, 190, 90],
        _ => [150, 150, 150],
    }
}

// ------------------------------------------------------------------------
// Bild-Adressen

pub fn champion_icon_url(key: i64) -> Option<String> {
    let c = champion(key)?;
    Some(format!("https://ddragon.leagueoflegends.com/cdn/{}/img/champion/{}.png", version(), c.id))
}
/// Großes Champion-Bild (Splash) für das Banner der Übersicht.
pub fn champion_splash_url(id: &str) -> String {
    format!("https://ddragon.leagueoflegends.com/cdn/img/champion/splash/{id}_0.jpg")
}
pub fn item_icon_url(id: i64) -> String {
    format!("https://ddragon.leagueoflegends.com/cdn/{}/img/item/{}.png", version(), id)
}
pub fn spell_icon_url(key: i64) -> Option<String> {
    let s = spell(key)?;
    Some(format!("https://ddragon.leagueoflegends.com/cdn/{}/img/spell/{}.png", version(), s.id))
}
pub fn rune_icon_url(id: i64) -> Option<String> {
    let r = rune(id)?;
    Some(format!("https://ddragon.leagueoflegends.com/cdn/img/{}", r.icon))
}
pub fn profile_icon_url(id: i64) -> String {
    format!("https://ddragon.leagueoflegends.com/cdn/{}/img/profileicon/{}.png", version(), id)
}

// ------------------------------------------------------------------------
// Laden

fn cache_dir() -> PathBuf {
    let d = app_dir().join("cache").join("ddragon");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Steigt, wenn die Daten eines anderen Patches geladen sind (Bilder und News dann neu holen).
static EPOCH: AtomicUsize = AtomicUsize::new(0);
/// Seit wann (ms seit 1970) der geladene Patch auf diesem Rechner liegt: ältere Bilder erneuern.
static PATCH_SINCE: AtomicI64 = AtomicI64::new(0);

/// Wann Riot zuletzt nach der neuesten Version gefragt wurde (ms seit 1970, 0 = noch nie erreicht).
static CHECKED: AtomicI64 = AtomicI64::new(0);

pub fn checked_at() -> i64 {
    CHECKED.load(Ordering::Relaxed)
}
pub fn epoch() -> usize {
    EPOCH.load(Ordering::Relaxed)
}
pub fn patch_since() -> i64 {
    PATCH_SINCE.load(Ordering::Relaxed)
}

/// Neueste Version laut Riot (`None` = nicht erreichbar).
pub fn newest_version() -> Option<String> {
    let v: Value = crate::lcu::web_agent().get("https://ddragon.leagueoflegends.com/api/versions.json").call().ok()?.into_json().ok()?;
    let v = v.get(0)?.as_str()?.to_string();
    CHECKED.store(crate::history::now_ms(), Ordering::Relaxed);
    Some(v)
}

/// Lädt die Daten. Läuft im Hintergrund. Was auf der Festplatte liegt, gilt sofort; erst danach wird
/// nach der neuesten Version gefragt (eine langsame Leitung hält den Start so nicht auf).
pub fn load_blocking() {
    if let Some(v) = cached_version() {
        load(Some(v));
    }
    load(None);
}

/// Daten einer Version laden (`None` = die neueste). Gibt zurück, ob alles da ist; fehlt ein Teil,
/// bleibt der vorige Stand stehen.
pub fn load(version: Option<String>) -> bool {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let agent = crate::lcu::web_agent();
    let Some(version) = version.or_else(newest_version).or_else(cached_version) else { return false };
    let lang = lang();
    // Deutsch liegt (wie bisher) direkt im Versionsordner, andere Sprachen darunter
    let dir = if lang == "de_DE" { cache_dir().join(&version) } else { cache_dir().join(&version).join(lang) };
    let _ = std::fs::create_dir_all(&dir);
    let fetch = |file: &str, url: String| -> Option<Value> {
        let path = dir.join(file);
        if let Ok(t) = std::fs::read_to_string(&path) {
            if let Ok(v) = serde_json::from_str(&t) {
                return Some(v);
            }
        }
        let text = agent.get(&url).call().ok()?.into_string().ok()?;
        let v: Value = serde_json::from_str(&text).ok()?;
        let _ = std::fs::write(&path, text);
        Some(v)
    };
    let base = format!("https://ddragon.leagueoflegends.com/cdn/{version}/data/{lang}");
    let champs = fetch("champion.json", format!("{base}/champion.json"));
    let items = fetch("item.json", format!("{base}/item.json"));
    let runes = fetch("runesReforged.json", format!("{base}/runesReforged.json"));
    let spells = fetch("summoner.json", format!("{base}/summoner.json"));
    let complete = champs.is_some() && items.is_some() && runes.is_some() && spells.is_some();
    if champs.is_none() || (!complete && with(|d| d.from_network)) {
        return false;
    }
    let mut data = builtin();
    data.version = version.clone();
    data.from_network = true;
    if let Some(Value::Object(m)) = champs.as_ref().and_then(|v| v.get("data")).cloned() {
        data.champions.clear();
        for (_, c) in m {
            let key = c["key"].as_str().and_then(|k| k.parse().ok()).unwrap_or(0);
            data.champions.insert(
                key,
                Champion {
                    key,
                    id: c["id"].as_str().unwrap_or("").into(),
                    name: c["name"].as_str().unwrap_or("").into(),
                    tags: c["tags"].as_array().map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect()).unwrap_or_default(),
                    attack: c["info"]["attack"].as_f64().unwrap_or(5.0) as f32,
                    magic: c["info"]["magic"].as_f64().unwrap_or(5.0) as f32,
                },
            );
        }
    }
    if let Some(Value::Object(m)) = items.as_ref().and_then(|v| v.get("data")).cloned() {
        for (id, it) in m {
            let Ok(id) = id.parse::<i64>() else { continue };
            let into_empty = it.get("into").and_then(|x| x.as_array()).map_or(true, |a| a.is_empty());
            let tags: Vec<&str> = it["tags"].as_array().map(|a| a.iter().filter_map(|t| t.as_str()).collect()).unwrap_or_default();
            let gold = it["gold"]["total"].as_i64().unwrap_or(0);
            let purchasable = it["gold"]["purchasable"].as_bool().unwrap_or(true);
            let boots = tags.contains(&"Boots");
            let st = |k: &str| it["stats"][k].as_f64().unwrap_or(0.0) as f32;
            data.items.insert(
                id,
                Item {
                    id,
                    name: it["name"].as_str().unwrap_or("").into(),
                    gold,
                    complete: into_empty && purchasable && it.get("requiredAlly").is_none() && !boots,
                    boots,
                    ap: st("FlatMagicDamageMod"),
                    ad: st("FlatPhysicalDamageMod"),
                    crit: st("FlatCritChanceMod"),
                    aspd: st("PercentAttackSpeedMod"),
                    hp: st("FlatHPPoolMod"),
                    armor: st("FlatArmorMod"),
                    mr: st("FlatSpellBlockMod"),
                    magic_tag: tags.contains(&"SpellDamage"),
                    damage_tag: tags.contains(&"Damage"),
                },
            );
        }
    }
    if let Some(Value::Array(styles)) = runes {
        for s in styles {
            let sid = s["id"].as_i64().unwrap_or(0);
            data.runes.insert(sid, Rune { id: sid, name: s["name"].as_str().unwrap_or("").into(), icon: s["icon"].as_str().unwrap_or("").into(), style: sid });
            for slot in s["slots"].as_array().cloned().unwrap_or_default() {
                for r in slot["runes"].as_array().cloned().unwrap_or_default() {
                    let id = r["id"].as_i64().unwrap_or(0);
                    data.runes.insert(id, Rune { id, name: r["name"].as_str().unwrap_or("").into(), icon: r["icon"].as_str().unwrap_or("").into(), style: sid });
                }
            }
        }
    }
    if let Some(Value::Object(m)) = spells.as_ref().and_then(|v| v.get("data")).cloned() {
        for (_, s) in m {
            let key = s["key"].as_str().and_then(|k| k.parse().ok()).unwrap_or(0);
            data.spells.insert(key, Spell { key, id: s["id"].as_str().unwrap_or("").into(), name: s["name"].as_str().unwrap_or("").into() });
        }
    }
    let since = std::fs::metadata(dir.join("champion.json")).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    PATCH_SINCE.store(since.map_or(0, |d| d.as_millis() as i64), Ordering::Relaxed);
    let old = std::mem::replace(&mut *store().write().unwrap(), data);
    if old.version != version || !old.from_network {
        EPOCH.fetch_add(1, Ordering::Relaxed);
    }
    complete
}

/// Prüfung: so tun, als wäre noch ein alter Patch geladen.
#[cfg(test)]
pub fn test_version(v: &str) {
    store().write().unwrap().version = v.into();
}

fn cached_version() -> Option<String> {
    // in der eingestellten Sprache (Deutsch liegt direkt im Versionsordner)
    let file = if lang() == "de_DE" { PathBuf::from("champion.json") } else { PathBuf::from(lang()).join("champion.json") };
    let mut versions: Vec<String> = std::fs::read_dir(cache_dir())
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join(&file).exists())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    versions.sort_by(|a, b| cmp_version(a, b));
    versions.pop()
}

fn cmp_version(a: &str, b: &str) -> std::cmp::Ordering {
    let pa: Vec<i64> = a.split('.').filter_map(|x| x.parse().ok()).collect();
    let pb: Vec<i64> = b.split('.').filter_map(|x| x.parse().ok()).collect();
    pa.cmp(&pb)
}

/// Kleine eingebaute Liste für den Start ohne Internet.
fn builtin() -> GameData {
    let mut d = GameData { version: "15.24.1".into(), ..Default::default() };
    let champs: &[(i64, &str, &str, &str, f32, f32)] = &[
        (103, "Ahri", "Ahri", "Mage", 3.0, 8.0),
        (222, "Jinx", "Jinx", "Marksman", 9.0, 4.0),
        (412, "Thresh", "Thresh", "Support", 5.0, 6.0),
        (64, "LeeSin", "Lee Sin", "Fighter", 8.0, 3.0),
        (86, "Garen", "Garen", "Fighter", 7.0, 1.0),
        (157, "Yasuo", "Yasuo", "Fighter", 8.0, 4.0),
        (99, "Lux", "Lux", "Mage", 2.0, 9.0),
        (51, "Caitlyn", "Caitlyn", "Marksman", 8.0, 2.0),
        (25, "Morgana", "Morgana", "Mage", 1.0, 8.0),
        (254, "Vi", "Vi", "Fighter", 8.0, 3.0),
        (1, "Annie", "Annie", "Mage", 2.0, 10.0),
        (266, "Aatrox", "Aatrox", "Fighter", 8.0, 3.0),
        (888, "Renata", "Renata Glasc", "Support", 2.0, 9.0),
        (89, "Leona", "Leona", "Tank", 4.0, 3.0),
        (360, "Samira", "Samira", "Marksman", 8.0, 3.0),
        (17, "Teemo", "Teemo", "Marksman", 5.0, 7.0),
        (37, "Sona", "Sona", "Support", 5.0, 8.0),
        (122, "Darius", "Darius", "Fighter", 9.0, 1.0),
        (238, "Zed", "Zed", "Assassin", 9.0, 1.0),
        (84, "Akali", "Akali", "Assassin", 5.0, 8.0),
    ];
    for &(key, id, name, tag, atk, mag) in champs {
        d.champions.insert(key, Champion { key, id: id.into(), name: name.into(), tags: vec![tag.into()], attack: atk, magic: mag });
    }
    let items: &[(i64, &str, i64, bool, bool)] = &[
        (3089, "Rabadons Todeshaube", 3500, true, false),
        (3157, "Zhonyas Stundenglas", 3250, true, false),
        (4645, "Schattenflamme", 3200, true, false),
        (6655, "Ludens Echo", 2850, true, false),
        (3135, "Leerenstab", 3000, true, false),
        (3020, "Stiefel des Zauberers", 1100, false, true),
        (3031, "Klinge der Unendlichkeit", 3450, true, false),
        (3006, "Berserkerbeinschienen", 1100, false, true),
        (3094, "Schnellfeuerkanone", 2650, true, false),
        (3036, "Lord Dominiks Grüße", 3000, true, false),
        (6672, "Krakentöter", 3100, true, false),
        (3072, "Blutdürster", 3400, true, false),
        (3068, "Sonnenfeuer-Aegis", 2700, true, false),
        (3047, "Stahlkappen", 1200, false, true),
        (3075, "Dornenpanzer", 2450, true, false),
        (3065, "Geistessicht", 2900, true, false),
        (3143, "Randuins Omen", 2700, true, false),
        (3190, "Medaillon der Solari", 2200, true, false),
        (3107, "Erlösung", 2300, true, false),
        (3504, "Glühendes Rauchfass", 2200, true, false),
        (3158, "Ionische Stiefel der Klarheit", 900, false, true),
        (3071, "Schwarzes Beil", 3000, true, false),
        (6333, "Totentanz", 3300, true, false),
        (3153, "Klinge des gestürzten Königs", 3200, true, false),
        (2003, "Heiltrank", 50, false, false),
        (2055, "Kontrollwächter", 75, false, false),
    ];
    // Werte wie in item.json 16.24.1 (ap, ad, crit, aspd, hp, armor, mr)
    let stats: &[(i64, [f32; 7])] = &[
        (3089, [130.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        (3157, [105.0, 0.0, 0.0, 0.0, 0.0, 50.0, 0.0]),
        (4645, [110.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        (6655, [100.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        (3135, [95.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        (3031, [0.0, 75.0, 0.25, 0.0, 0.0, 0.0, 0.0]),
        (3094, [0.0, 0.0, 0.25, 0.35, 0.0, 0.0, 0.0]),
        (3036, [0.0, 35.0, 0.25, 0.0, 0.0, 0.0, 0.0]),
        (6672, [0.0, 45.0, 0.0, 0.4, 0.0, 0.0, 0.0]),
        (3072, [0.0, 80.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        (3068, [0.0, 0.0, 0.0, 0.0, 350.0, 50.0, 0.0]),
        (3075, [0.0, 0.0, 0.0, 0.0, 150.0, 75.0, 0.0]),
        (3065, [0.0, 0.0, 0.0, 0.0, 400.0, 0.0, 50.0]),
        (3143, [0.0, 0.0, 0.0, 0.0, 350.0, 75.0, 0.0]),
        (3190, [0.0, 0.0, 0.0, 0.0, 200.0, 30.0, 30.0]),
        (3107, [30.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        (3504, [45.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        (3071, [0.0, 45.0, 0.0, 0.0, 400.0, 0.0, 0.0]),
        (6333, [0.0, 60.0, 0.0, 0.0, 0.0, 50.0, 0.0]),
        (3153, [0.0, 40.0, 0.0, 0.25, 0.0, 0.0, 0.0]),
    ];
    for &(id, name, gold, complete, boots) in items {
        let v = stats.iter().find(|s| s.0 == id).map(|s| s.1).unwrap_or_default();
        d.items.insert(
            id,
            Item { id, name: name.into(), gold, complete, boots, ap: v[0], ad: v[1], crit: v[2], aspd: v[3], hp: v[4], armor: v[5], mr: v[6], magic_tag: v[0] > 0.0, damage_tag: v[1] > 0.0 },
        );
    }
    let runes: &[(i64, &str, i64)] = &[
        (8100, "Herrschaft", 8100), (8112, "Elektrisieren", 8100), (8139, "Geschmack von Blut", 8100),
        (8138, "Augapfelsammlung", 8100), (8135, "Unermüdlicher Jäger", 8100),
        (8200, "Zauberei", 8200), (8214, "Phase Rush", 8200), (8226, "Manafluss-Band", 8200), (8210, "Transzendenz", 8200),
        (8237, "Versengen", 8200), (8229, "Arkaner Komet", 8200), (8233, "Absolute Konzentration", 8200),
        (8000, "Präzision", 8000), (8008, "Tödliches Tempo", 8000), (8009, "Geistesgegenwart", 8000),
        (9104, "Legende: Blutlinie", 8000), (8014, "Gnadenstoß", 8000), (8017, "Niederstrecken", 8000),
        (8400, "Entschlossenheit", 8400), (8437, "Griff der Unsterblichen", 8400), (8446, "Zertrümmern", 8400),
        (8444, "Zweiter Wind", 8400), (8451, "Überwucherung", 8400), (8473, "Knochenpanzer", 8400),
        (8300, "Inspiration", 8300), (8345, "Keksauslieferung", 8300), (8347, "Kosmische Einsicht", 8300),
    ];
    for &(id, name, style) in runes {
        d.runes.insert(id, Rune { id, name: name.into(), icon: String::new(), style });
    }
    for &(key, id, name) in &[
        (4i64, "SummonerFlash", "Blitz"),
        (14, "SummonerDot", "Entzünden"),
        (7, "SummonerHeal", "Heilen"),
        (3, "SummonerExhaust", "Erschöpfung"),
        (12, "SummonerTeleport", "Teleportation"),
        (11, "SummonerSmite", "Zerschmettern"),
        (32, "SummonerSnowball", "Markieren"),
        (6, "SummonerHaste", "Geist"),
        (21, "SummonerBarrier", "Barriere"),
        (1, "SummonerBoost", "Läuterung"),
    ] {
        d.spells.insert(key, Spell { key, id: id.into(), name: name.into() });
    }
    d
}
