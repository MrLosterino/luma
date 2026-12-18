//! Automatische Runen, Beschwörerzauber und Items.
//!
//! - Runen & Zauber: Riots eigene Empfehlung aus dem Client
//!   (/lol-perks/v1/recommended-pages/…), passend zu Champion, Rolle und Karte.
//! - Items: aus echten Spielen berechnet (wie LUMA): jedes Spiel, das die App
//!   sieht (eigene Spiele und die letzten Spiele aller Mitspieler), wird
//!   gespeichert; dazu die vorhandenen LUMA-Daten und – falls eingerichtet –
//!   der eigene Community-Server.
//! - Fertige Builds von OP.GG (`webbuilds`) gehen vor, wo sie auf mehr Spielen beruhen;
//!   in ARAM: Mayhem (dort ohne Zahlen) nur, solange die eigenen Daten dünn sind.
//! - Schreiben wie Blitz: Datei "!!!luma-0.json" im Ordner
//!   Config/Global/Recommended des Spiels (priority, sortrank 1000000000),
//!   ersatzweise als Item-Set über den Client (wie LUMA).

use crate::ddragon;
use crate::lcu::ClientApi;
use crate::settings::{app_dir, luma_dir};
use crate::stats::GameRow;
use crate::webbuilds::{self, WebBuild};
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
/// Ab so vielen (gewichteten) Spielen wird ein Build-Stil zur Wahl angeboten (geschätzt).
pub const MIN_STYLE_GAMES: f64 = 3.0;
/// … und nur, wenn mindestens dieser Anteil der Spiele des Champions ihn nutzt (geschätzt).
pub const MIN_STYLE_SHARE: f64 = 0.08;

/// ARAM: Mayhem: ab so vielen eigenen (oder Community-)Spielen auf einem Champion gilt der Build
/// daraus, darunter der von OP.GG (geschätzt).
pub const OWN_MAYHEM_ENOUGH: usize = 30;
/// Andere Build-Stile aus OP.GG: ab so vielen Spielen und diesem Anteil (geschätzt).
pub const WEB_STYLE_GAMES: f64 = 20.0;
pub const WEB_STYLE_SHARE: f64 = 0.02;
/// „Weitere beliebte Builds“: höchstens so viele, jeder mit mindestens so vielen Spielen (geschätzt).
pub const VARIANTS: usize = 8;
pub const VARIANT_GAMES: u32 = 10;

/// Build-Stil eines Item-Builds. Der häufigste Stil eines Champions ist sein Standard;
/// andere, die oft genug gespielt werden, lassen sich wählen („nur AP“, „voll Krit“ …).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum BuildStyle {
    Ap,
    Ad,
    Crit,
    OnHit,
    Tank,
}

pub const BUILD_STYLES: [BuildStyle; 5] = [BuildStyle::Ap, BuildStyle::Ad, BuildStyle::Crit, BuildStyle::OnHit, BuildStyle::Tank];

impl BuildStyle {
    /// Schlüssel zum Speichern in den Einstellungen.
    pub fn key(self) -> &'static str {
        match self {
            Self::Ap => "ap",
            Self::Ad => "ad",
            Self::Crit => "crit",
            Self::OnHit => "onhit",
            Self::Tank => "tank",
        }
    }
    pub fn from_key(k: &str) -> Option<Self> {
        BUILD_STYLES.into_iter().find(|s| s.key() == k)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Ap => "AP",
            Self::Ad => "AD",
            Self::Crit => "Krit",
            Self::OnHit => "On-Hit",
            Self::Tank => "Tank",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Ap => "Fähigkeitsstärke – keine Angriffsschaden- oder Krit-Items",
            Self::Ad => "Angriffsschaden ohne Krit – keine Fähigkeitsstärke-Items",
            Self::Crit => "Kritische Treffer – keine Fähigkeitsstärke-Items",
            Self::OnHit => "Angriffstempo und Treffer-Effekte – keine Krit-Items",
            Self::Tank => "Leben und Resistenzen – keine Angriffsschaden- oder Krit-Items",
        }
    }
    /// Kennzeichnendes Item dieses Stils (zum Erkennen eines Builds).
    pub fn signature(self, it: &ddragon::Item) -> bool {
        match self {
            Self::Ap => it.is_ap(),
            Self::Ad => it.is_ad() && !it.is_crit(),
            Self::Crit => it.is_crit(),
            Self::OnHit => it.is_as() && !it.is_crit(),
            Self::Tank => it.is_def() && !it.is_ap() && !it.is_ad() && !it.is_crit() && !it.is_as(),
        }
    }
    /// Passt ein Item in diesen Stil? (Stiefel passen immer.)
    pub fn fits(self, it: &ddragon::Item) -> bool {
        if it.boots {
            return true;
        }
        match self {
            Self::Ap => !it.is_ad() && !it.is_crit(),
            Self::Ad => !it.is_ap() && !it.is_crit(),
            Self::Crit => !it.is_ap(),
            Self::OnHit => !it.is_crit() && (!it.is_ap() || it.is_as()),
            Self::Tank => !it.is_ad() && !it.is_crit() && (!it.is_ap() || it.is_def()),
        }
    }
}

/// Stil eines gespielten Builds aus seinen fertigen Items (ohne Stiefel); `None` bei zu
/// wenigen Items oder ohne klare Richtung.
pub fn classify(items: &[i64]) -> Option<BuildStyle> {
    use BuildStyle::*;
    let its: Vec<ddragon::Item> = items.iter().filter(|i| usable(**i)).filter_map(|i| ddragon::item(*i)).filter(|i| !i.boots).collect();
    if its.len() < 2 {
        return None;
    }
    let n = |st: BuildStyle| its.iter().filter(|i| st.signature(i)).count();
    let (ap, ad, crit, oh, tank) = (n(Ap), n(Ad), n(Crit), n(OnHit), n(Tank));
    Some(if crit >= 2 {
        Crit
    } else if tank >= 3 || (tank >= 2 && tank > ap && tank > ad) {
        Tank
    } else if oh >= 2 && oh * 2 >= its.len() {
        OnHit
    } else if ap >= 2 && ap >= ad {
        Ap
    } else if ad >= 2 {
        Ad
    } else if ap > ad {
        Ap
    } else if ad > ap {
        Ad
    } else {
        return None;
    })
}

/// Ein wählbarer Build-Stil mit seinen (gewichteten) Spielen und Siegen.
#[derive(Clone, Debug)]
pub struct StyleOption {
    pub style: BuildStyle,
    pub games: f64,
    pub wins: f64,
}

impl StyleOption {
    pub fn winrate(&self) -> f64 {
        if self.games > 0.0 { self.wins * 100.0 / self.games } else { 0.0 }
    }
}

/// Modusgruppe für die Item-Statistik.
pub fn mode_group(queue: i64, mode: &str) -> &'static str {
    let m = mode.to_uppercase();
    if m == "KIWI_JADE" || matches!(queue, 2450 | 3280) {
        "KIWIC"
    } else if m.starts_with("KIWI") || matches!(queue, 2400..=2410 | 3240 | 3270) {
        "KIWI"
    } else if queue == 450 || m == "ARAM" {
        "ARAM"
    } else if matches!(queue, 1700..=1750) || m == "CHERRY" {
        "ARENA"
    } else if m.contains("URF") || matches!(queue, 900..=911 | 1010..=1012 | 1900) {
        "URF"
    } else if m == "NEXUSBLITZ" || matches!(queue, 1200 | 1300) {
        "NEXUS"
    } else if m.starts_with("DOOM") || matches!(queue, 4200..=4262) {
        "DOOM"
    } else {
        "SR"
    }
}

/// Der Modus selbst und danach die ähnlichsten, aus denen ein Build ausgeliehen wird.
fn near_groups(group: &str) -> Vec<&'static str> {
    match group {
        "KIWI" => vec!["KIWI", "ARAM", "SR"],
        "KIWIC" => vec!["KIWIC", "KIWI", "ARAM", "SR"],
        "URF" => vec!["URF", "SR", "ARAM", "KIWI"],
        "NEXUS" => vec!["NEXUS", "SR", "ARAM", "KIWI"],
        "DOOM" => vec!["DOOM", "SR", "ARAM", "KIWI"],
        "ARAM" => vec!["ARAM", "KIWI", "SR"],
        "ARENA" => vec!["ARENA", "SR", "ARAM", "KIWI"],
        _ => vec!["SR", "ARAM", "KIWI"],
    }
}

pub fn map_for_group(group: &str) -> i64 {
    match group {
        "KIWI" | "KIWIC" | "ARAM" => 12,
        "ARENA" => 30,
        "NEXUS" => 21,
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
    /// Beginn des Spiels (ms seit 1970); 0 = unbekannt (vor 3.4.1 gesammelt).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub t: i64,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

/// Spiele älter als so viele Tage fallen aus der Statistik (hält sie aktuell).
pub const MAX_AGE_DAYS: i64 = 45;
/// Builds ohne Datum (vor 3.4.1 gesammelt) bleiben, bis ihr Modus so viele datierte hat.
pub const UNDATED_KEEP_UNTIL: usize = 500;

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
    /// Demo/Selbsttest: nur im Speicher, nie auf die Festplatte (sonst landen erfundene
    /// Spiele in deiner echten Statistik).
    #[serde(skip)]
    pub ephemeral: bool,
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
        if db.prune(crate::history::now_ms()) > 0 {
            db.save();
        }
        db
    }

    /// Hält die Statistik aktuell: entfernt Spiele, die älter als `MAX_AGE_DAYS` sind, und alte
    /// Builds ohne Datum, sobald ihr Modus genug datierte hat. Gibt zurück, wie viele es waren.
    /// (Die Spiel-IDs bleiben gemerkt, damit sie nicht wieder hereinkommen.)
    pub fn prune(&mut self, now_ms: i64) -> usize {
        let cut = now_ms - MAX_AGE_DAYS * 86_400_000;
        let mut dated: HashMap<String, usize> = HashMap::new();
        for s in self.samples.iter().filter(|s| s.t >= cut && s.t > 0) {
            *dated.entry(s.g.clone()).or_default() += 1;
        }
        let before = self.samples.len();
        self.samples.retain(|s| if s.t > 0 { s.t >= cut } else { dated.get(&s.g).copied().unwrap_or(0) < UNDATED_KEEP_UNTIL });
        let n = before - self.samples.len();
        if n > 0 {
            self.dirty = true;
        }
        n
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
                    self.samples.push(BuildSample { c, w: b["win"].as_bool().unwrap_or(false), i: items, g: "KIWI".into(), a: Vec::new(), p: None, t: 0 });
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
            t: row.created_ms,
        });
        self.dirty = true;
        true
    }

    /// Ein ganzes Spiel aufnehmen: alle zehn Spieler mit Items und Augmenten (statt nur des
    /// einen Spielers, aus dessen Verlauf es stammt). Gibt zurück, wie viele neu dazukamen.
    pub fn add_detail(&mut self, d: &crate::stats::GameDetail) -> usize {
        self.seen.insert(format!("d:{}", d.game_id));
        self.dirty = true;
        if d.game_id == 0 || (d.duration_s > 0 && d.duration_s < crate::stats::REMAKE_SECONDS) {
            return 0;
        }
        let group = mode_group(d.queue_id, &d.mode).to_string();
        let mut n = 0;
        for t in &d.teams {
            for p in &t.players {
                if p.champion == 0 || p.items.is_empty() || !self.seen.insert(format!("{}:{}", d.game_id, p.champion)) {
                    continue;
                }
                // Rolle nur auf der Kluft (für die Tier-Listen je Lane)
                let role = if group == "SR" { p.position.map(|x| x as u8) } else { None };
                self.samples.push(BuildSample { c: p.champion, w: t.win, i: p.items.clone(), g: group.clone(), a: p.augments.clone(), p: role, t: d.created_ms });
                n += 1;
            }
        }
        n
    }

    /// Ganzes Spiel schon ausgewertet?
    pub fn has_detail(&self, game_id: i64) -> bool {
        self.seen.contains(&format!("d:{game_id}"))
    }

    pub fn save(&mut self) {
        if !self.dirty || self.ephemeral {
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

    /// Empfohlener Build für Champion + Modusgruppe (Standard-Stil).
    pub fn recommend(&self, champ: i64, group: &str) -> ItemPlan {
        self.recommend_style(champ, group, None)
    }

    /// Empfohlener Build in einem gewählten Stil (`None` = Standard, der häufigste Stil).
    /// Ein Stil ohne Spiele auf dem Champion fällt auf den Standard zurück.
    pub fn recommend_style(&self, champ: i64, group: &str, want: Option<BuildStyle>) -> ItemPlan {
        self.recommend_role(champ, group, None, want)
    }

    /// Wie `recommend_style`, auf der Kluft für eine bestimmte Rolle (`None` = Hauptrolle).
    /// Nimmt OP.GG oder die eigenen Daten – je nachdem, was auf mehr Spielen beruht.
    pub fn recommend_role(&self, champ: i64, group: &str, role: Option<u8>, want: Option<BuildStyle>) -> ItemPlan {
        let web = webbuilds::build(champ, group, role);
        if let Some(w) = &web {
            let own = self.known_games(champ, group);
            if if w.games > 0 { w.games as usize >= own } else { own < OWN_MAYHEM_ENOUGH } {
                if let Some(p) = self.web_plan(w, want) {
                    return p;
                }
            }
        }
        let mut plan = self.own_plan(champ, group, want);
        // Weder OP.GG noch eigene Spiele in diesem Modus (Champion dort nicht dabei): der Build
        // von OP.GG aus dem ähnlichsten Modus ist besser als wenige eigene Spiele von dort.
        if web.is_none() && self.known_games(champ, group) == 0 && !webbuilds::pending(champ, group, role) {
            for g in near_groups(group).into_iter().skip(1) {
                let Some(mut p) = webbuilds::build(champ, g, None).and_then(|w| self.web_plan(&w, want)) else { continue };
                p.group = group.to_string();
                p.source = format!("{} (Daten aus {})", p.source, crate::stats::mode_name(g));
                return p;
            }
        }
        if let Some(w) = &web {
            let core: Vec<i64> = plan.core.iter().map(|p| p.id).collect();
            plan.variants = web_variants(w, &core);
        }
        plan
    }

    /// Spiele auf dem Champion in diesem Modus: eigene oder Community, was mehr ist.
    fn known_games(&self, champ: i64, group: &str) -> usize {
        let com = self.community.get(group).and_then(|c| c["champs"][champ.to_string()][0].as_u64()).unwrap_or(0) as usize;
        self.games_for(champ, group).max(com)
    }

    /// Build aus den Daten von OP.GG; `None`, wenn kein Kern-Build mit bekannten Items dabei ist.
    fn web_plan(&self, w: &WebBuild, want: Option<BuildStyle>) -> Option<ItemPlan> {
        let numbers = w.core.iter().any(|e| e.play > 0);
        let known: Vec<&webbuilds::Entry> = w.core.iter().filter(|e| e.ids.iter().all(|i| ddragon::item(*i).is_some())).collect();
        // Gewicht: Spiele, sonst der Platz in der Liste
        let n = known.len();
        let rated: Vec<(&webbuilds::Entry, Option<BuildStyle>, f64)> =
            known.into_iter().enumerate().map(|(i, e)| (e, classify(&e.ids), if numbers { e.play as f64 } else { (n - i) as f64 })).collect();
        if rated.is_empty() {
            return None;
        }
        let total: f64 = rated.iter().map(|r| r.2).sum();
        let mut styles: Vec<(StyleOption, f64)> = Vec::new();
        for (e, st, wt) in &rated {
            let Some(st) = st else { continue };
            let i = styles.iter().position(|s| s.0.style == *st).unwrap_or_else(|| {
                styles.push((StyleOption { style: *st, games: 0.0, wins: 0.0 }, 0.0));
                styles.len() - 1
            });
            styles[i].0.games += e.play as f64;
            styles[i].0.wins += e.win as f64;
            styles[i].1 += wt;
        }
        styles.sort_by(|a, b| b.1.total_cmp(&a.1));
        let standard = styles.first().map(|s| s.0.style);
        let styles: Vec<StyleOption> = styles
            .into_iter()
            .enumerate()
            .filter(|(i, (o, wt))| *i == 0 || !numbers || (o.games >= WEB_STYLE_GAMES && *wt >= total * WEB_STYLE_SHARE))
            .map(|(_, (o, _))| o)
            .collect();
        let chosen = want.filter(|x| styles.iter().any(|o| o.style == *x)).or(standard);
        // bester Kern-Build eines Stils: oft gespielt, gute Siegquote zählt etwas mit
        let best = |st: Option<BuildStyle>| {
            rated.iter().filter(|r| st.is_none() || r.1 == st).max_by(|a, b| {
                let s = |r: &(&webbuilds::Entry, Option<BuildStyle>, f64)| if numbers { item_score(r.2, r.0.win as f64) } else { r.2 };
                s(a).total_cmp(&s(b))
            })
        };
        let core = best(chosen)?.0;
        // Zahlen je Item: von OP.GG, in ARAM: Mayhem aus den eigenen Spielen
        let own: HashMap<i64, (f64, f64)> = if numbers { HashMap::new() } else { self.item_counts(w.champion, &w.group) };
        let stat = |id: i64| -> (f64, f64) {
            if !numbers {
                return own.get(&id).copied().unwrap_or_default();
            }
            w.items.iter().find(|e| e.ids == [id]).map_or((core.play as f64, core.win as f64), |e| (e.play as f64, e.win as f64))
        };
        let pick = |id: i64, pos: usize| {
            let (games, wins) = stat(id);
            ItemPick { id, games, wins, avg_pos: pos as f64, score: item_score(games, wins) }
        };
        let entry = |e: &webbuilds::Entry| {
            let (games, wins) = if e.play > 0 { (e.play as f64, e.win as f64) } else { own.get(&e.ids[0]).copied().unwrap_or_default() };
            ItemPick { id: e.ids[0], games, wins, avg_pos: 0.0, score: 0.0 }
        };
        let fits = |id: i64| chosen.is_none_or(|st| ddragon::item(id).is_some_and(|i| st.fits(&i)));
        let is_boots = |id: i64| ddragon::item(id).is_some_and(|i| i.boots);
        let mut plan = ItemPlan {
            champion: w.champion,
            group: w.group.clone(),
            data_group: w.group.clone(),
            games: w.games as usize,
            web: true,
            role: w.role,
            core: core.ids.iter().enumerate().map(|(i, id)| pick(*id, i)).collect(),
            situational: w.items.iter().map(|e| e.ids[0]).filter(|id| !core.ids.contains(id) && !w.prism.iter().any(|p| p.ids[0] == *id) && usable(*id) && !is_boots(*id) && fits(*id)).take(SITUATIONAL_SIZE).map(|id| pick(id, CORE_SIZE)).collect(),
            boots: w.boots.iter().find(|e| ddragon::item(e.ids[0]).is_some()).map(entry),
            prism: w.prism.iter().filter(|e| ddragon::item(e.ids[0]).is_some()).take(4).map(entry).collect(),
            start: w.start.first().map(|e| e.ids.clone()).unwrap_or_default(),
            variants: web_variants(w, &core.ids),
            style: chosen,
            standard,
            style_games: styles.iter().find(|o| Some(o.style) == chosen).map_or(0.0, |o| o.games),
            styles,
            ..Default::default()
        };
        let name = ddragon::champion_name(w.champion);
        plan.source = if w.games > 0 {
            format!("OP.GG: {} Spiele auf {name} (Patch {})", crate::ui::thousands(w.games as i64), w.version)
        } else {
            format!("OP.GG: beliebteste Builds auf {name} (Patch {})", w.version)
        };
        if plan.custom_style() {
            plan.standard_core = best(standard).map(|r| r.0.ids.clone()).unwrap_or_default();
        }
        Some(plan)
    }

    /// Spiele und Siege je Item aus den eigenen Spielen eines Champions.
    fn item_counts(&self, champ: i64, group: &str) -> HashMap<i64, (f64, f64)> {
        let mut m: HashMap<i64, (f64, f64)> = HashMap::new();
        for s in self.samples.iter().filter(|s| s.c == champ && s.g == group) {
            for id in &s.i {
                let e = m.entry(*id).or_default();
                e.0 += 1.0;
                e.1 += s.w as u8 as f64;
            }
        }
        m
    }

    /// Build aus den eigenen Spielen und dem Community-Server.
    fn own_plan(&self, champ: i64, group: &str, want: Option<BuildStyle>) -> ItemPlan {
        let mut plan = ItemPlan { champion: champ, group: group.to_string(), ..Default::default() };
        // Reihenfolge der Datenquellen: gleiche Modusgruppe, dann verwandte.
        let groups = near_groups(group);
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
        // Build-Stile: aus jedem Spiel (eigene Daten) bzw. aus den Item-Zahlen (Community:
        // ein Build hat mindestens zwei kennzeichnende Items, also zählt das zweithäufigste).
        let classes: Vec<Option<BuildStyle>> = weighted.iter().map(|(s, _)| classify(&s.i)).collect();
        let mut style_w: HashMap<BuildStyle, (f64, f64)> = HashMap::new();
        for ((s, wt), c) in weighted.iter().zip(&classes) {
            if let Some(c) = c {
                let e = style_w.entry(*c).or_default();
                e.0 += wt;
                e.1 += if s.w { *wt } else { 0.0 };
            }
        }
        if use_community {
            for st in BUILD_STYLES {
                let mut v: Vec<(f64, f64)> = community_items
                    .iter()
                    .filter(|(id, _)| usable(**id) && ddragon::item(**id).is_some_and(|i| !i.boots && st.signature(&i)))
                    .map(|(_, (g, w, _))| (*g, *w))
                    .collect();
                v.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                if let Some(x) = v.get(1).filter(|x| x.0 > 0.0) {
                    style_w.insert(st, *x);
                }
            }
        }
        let total: f64 = style_w.values().map(|v| v.0).sum();
        let mut ranked: Vec<StyleOption> = style_w.iter().map(|(st, v)| StyleOption { style: *st, games: v.0, wins: v.1 }).collect();
        ranked.sort_by(|a, b| b.games.partial_cmp(&a.games).unwrap_or(std::cmp::Ordering::Equal).then(a.style.cmp(&b.style)));
        let standard = ranked.first().map(|o| o.style);
        plan.styles = ranked.iter().enumerate().filter(|(i, o)| *i == 0 || (o.games >= MIN_STYLE_GAMES && o.games >= total * MIN_STYLE_SHARE)).map(|(_, o)| o.clone()).collect();
        let chosen = want.filter(|w| plan.styles.iter().any(|o| o.style == *w)).or(standard);
        plan.standard = standard;
        plan.style = chosen;
        if let Some(st) = chosen {
            // nur Spiele dieses Stils (wenn es welche gibt), damit AP- und AD-Items nicht gemischt werden
            if weighted.iter().zip(&classes).any(|(_, c)| *c == Some(st)) {
                weighted = weighted.into_iter().zip(classes).filter(|(_, c)| *c == Some(st)).map(|(w, _)| w).collect();
            }
            plan.style_games = style_w.get(&st).map_or(0.0, |v| v.0);
        }
        let fits = |id: i64| chosen.map_or(true, |st| ddragon::item(id).is_some_and(|i| st.fits(&i)));
        let mut stats: HashMap<i64, (f64, f64, f64)> = HashMap::new();
        if use_community {
            for (id, (g, w, pos)) in &community_items {
                if usable(*id) && fits(*id) {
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
                if !fits(*id) {
                    pos += 1.0;
                    continue;
                }
                let e = stats.entry(*id).or_default();
                e.0 += weight;
                e.1 += if s.w { *weight } else { 0.0 };
                e.2 += pos * weight;
                pos += 1.0;
            }
        }
        let mut picks: Vec<ItemPick> = stats
            .into_iter()
            .filter(|(_, v)| v.0 > 0.0)
            .map(|(id, (g, w, pos))| ItemPick { id, games: g, wins: w, avg_pos: pos / g, score: item_score(g, w) })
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
        plan.data_group = if pool.is_empty() && !use_community { group.to_string() } else { used_group.clone() };
        if similar {
            src += " + ähnliche Champions";
        }
        plan.source = src;
        if plan.custom_style() {
            plan.standard_core = self.own_plan(champ, group, None).core.iter().map(|p| p.id).collect();
        }
        plan
    }
}

/// Wertung eines Items oder Kern-Builds: Spiele, mit guter Siegquote etwas aufgewertet.
fn item_score(g: f64, w: f64) -> f64 {
    g * (0.75 + 0.5 * ((w + 2.5) / (g + 5.0)))
}

/// Andere Kern-Builds von OP.GG als der gezeigte, beliebteste zuerst.
fn web_variants(w: &WebBuild, core: &[i64]) -> Vec<webbuilds::Entry> {
    let numbers = w.core.iter().any(|e| e.play > 0);
    w.core
        .iter()
        .filter(|e| e.ids != core && (!numbers || e.play >= VARIANT_GAMES) && e.ids.iter().all(|i| ddragon::item(*i).is_some()))
        .take(VARIANTS)
        .cloned()
        .collect()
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
    /// Modusgruppe, aus der die Items stammen (sonst die gewünschte, wenn es keine Daten gab).
    pub data_group: String,
    /// Stil dieses Builds, der Standard-Stil (häufigster) und alle wählbaren Stile
    /// (der Standard zuerst). Spiele im gewählten Stil (gewichtet).
    pub style: Option<BuildStyle>,
    pub standard: Option<BuildStyle>,
    pub styles: Vec<StyleOption>,
    pub style_games: f64,
    /// Kern-Items des Standard-Builds (nur gefüllt, wenn ein anderer Stil gewählt ist).
    pub standard_core: Vec<i64>,
    /// Von OP.GG (sonst aus eigenen Daten) und für welche Rolle.
    pub web: bool,
    pub role: Option<u8>,
    /// Startitems laut OP.GG, prismatische Items (Arena), andere beliebte Kern-Builds.
    pub start: Vec<i64>,
    pub prism: Vec<ItemPick>,
    pub variants: Vec<webbuilds::Entry>,
}

impl ItemPlan {
    pub fn is_empty(&self) -> bool {
        self.core.is_empty() && self.boots.is_none()
    }
    /// Ist ein anderer als der Standard-Stil gewählt?
    pub fn custom_style(&self) -> bool {
        self.style.is_some() && self.style != self.standard
    }
    /// Startitems/Verbrauchsgüter je Modus: laut OP.GG, sonst geschätzt (Standard-Shop).
    pub fn starters(&self) -> Vec<i64> {
        if !self.start.is_empty() {
            let mut v = self.start.clone();
            if self.group == "SR" {
                v.push(3340);
            }
            return v;
        }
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
            let title = if g > 0.0 && self.games > 0 {
                format!("Kern-Build ({wr:.0}% Siegquote · {} Spiele) – Reihenfolge links → rechts", self.games)
            } else {
                "Kern-Build – Reihenfolge links → rechts".into()
            };
            out.push(block(title, ids));
        } else if let Some(b) = &self.boots {
            out.push(block("Stiefel".into(), vec![b.id]));
        }
        if !self.situational.is_empty() {
            out.push(block("Situativ".into(), self.situational.iter().map(|p| p.id).collect()));
        }
        if !self.prism.is_empty() {
            out.push(block("Prismatisch".into(), self.prism.iter().map(|p| p.id).collect()));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(g: &str, t: i64) -> BuildSample {
        BuildSample { c: 1, w: true, i: vec![1001], g: g.into(), a: Vec::new(), p: None, t }
    }

    #[test]
    fn prune_keeps_data_current() {
        let now = 1_800_000_000_000i64;
        let day = 86_400_000i64;
        let mut db = ItemDb::default();
        db.samples.push(sample("SR", now - 2 * day));
        db.samples.push(sample("SR", now - (MAX_AGE_DAYS + 1) * day));
        db.samples.push(sample("SR", 0));
        assert_eq!(db.prune(now), 1, "only the game older than the limit goes");
        assert_eq!(db.samples.len(), 2);
        // genug datierte Spiele im Modus: alte ohne Datum fallen heraus
        for _ in 0..UNDATED_KEEP_UNTIL {
            db.samples.push(sample("SR", now - day));
        }
        db.samples.push(sample("ARAM", 0));
        assert_eq!(db.prune(now), 1);
        assert!(db.samples.iter().all(|s| s.t > 0 || s.g == "ARAM"));
    }
}
