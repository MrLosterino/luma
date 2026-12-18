//! Zusätzliche Spieldaten von CommunityDragon (öffentliche Spieldateien von
//! League und TFT): Namen, Seltenheit und Bilder der Augmente
//! (ARAM: Mayhem, Arena) und die Items des aktuellen TFT-Sets mit Rezepten.
//! Liegt auf der Festplatte; `freshen` fragt im eingestellten Abstand nach, ob es Neues gibt,
//! sonst wird einmal am Tag neu geladen.

use crate::settings::app_dir;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

pub const CDRAGON: &str = "https://raw.communitydragon.org/latest";
/// Nach so vielen Stunden werden die Daten neu geladen.
pub const REFRESH_HOURS: u64 = 24;

/// Die zehn Grundbestandteile in TFT (Reihenfolge des Rezept-Rasters).
pub const TFT_COMPONENTS: [&str; 10] = [
    "TFT_Item_BFSword",
    "TFT_Item_RecurveBow",
    "TFT_Item_NeedlesslyLargeRod",
    "TFT_Item_TearOfTheGoddess",
    "TFT_Item_ChainVest",
    "TFT_Item_NegatronCloak",
    "TFT_Item_GiantsBelt",
    "TFT_Item_SparringGloves",
    "TFT_Item_Spatula",
    "TFT_Item_FryingPan",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Augment {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub icon: String,
    /// 0 Silber, 1 Gold, 2 Prismatisch, 3 sonstige
    pub rarity: u8,
}

impl Augment {
    pub fn mayhem(&self) -> bool {
        self.key.starts_with("ARAM")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, Copy)]
pub enum TftKind {
    Component,
    Combined,
    Emblem,
    Artifact,
    Radiant,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TftItem {
    pub api: String,
    pub name: String,
    pub desc: String,
    pub icon: String,
    pub from: Vec<String>,
    pub kind: TftKind,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TftData {
    pub set_number: i64,
    pub items: Vec<TftItem>,
}

impl TftData {
    pub fn by_api(&self, api: &str) -> Option<&TftItem> {
        self.items.iter().find(|i| i.api == api)
    }
    /// Kombiniertes Item aus zwei Bestandteilen (Reihenfolge egal).
    pub fn combine(&self, a: &str, b: &str) -> Option<&TftItem> {
        self.items.iter().find(|i| i.from.len() == 2 && ((i.from[0] == a && i.from[1] == b) || (i.from[0] == b && i.from[1] == a)))
    }
}

#[derive(Default)]
pub struct Extra {
    pub augments: HashMap<i64, Augment>,
    pub tft: Option<std::sync::Arc<TftData>>,
    pub augments_state: LoadState,
    pub tft_state: LoadState,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoadState {
    #[default]
    Loading,
    Ready,
    Failed,
}

fn store() -> &'static RwLock<Extra> {
    static S: OnceLock<RwLock<Extra>> = OnceLock::new();
    S.get_or_init(|| RwLock::new(Extra::default()))
}

pub fn with<R>(f: impl FnOnce(&Extra) -> R) -> R {
    f(&store().read().unwrap())
}

pub fn augment(id: i64) -> Option<Augment> {
    store().read().unwrap().augments.get(&id).cloned()
}

pub fn augment_name(id: i64) -> String {
    augment(id).map(|a| a.name).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("Augment {id}"))
}

fn cache_dir() -> PathBuf {
    let d = app_dir().join("cache").join("cdragon");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn fresh(path: &std::path::Path) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(REFRESH_HOURS * 3600))
}

fn long_agent() -> ureq::Agent {
    let mut b = ureq::AgentBuilder::new().timeout(Duration::from_secs(180)).user_agent("LUMA/1.0");
    if let Ok(tls) = native_tls::TlsConnector::new() {
        b = b.tls_connector(std::sync::Arc::new(tls));
    }
    b.build()
}

/// Ganze Antwort als Text (auch größer als die 10-MB-Grenze von `into_string`).
pub fn download(url: &str) -> Option<String> {
    let resp = long_agent().get(url).call().ok()?;
    let mut s = String::new();
    resp.into_reader().take(64 * 1024 * 1024).read_to_string(&mut s).ok()?;
    Some(s)
}

/// Pfad aus dem Client (`/lol-game-data/assets/ASSETS/…`) → Bild-Adresse.
pub fn game_data_icon(path: &str) -> String {
    let rest = path.strip_prefix("/lol-game-data/assets/").unwrap_or(path).to_lowercase();
    format!("{CDRAGON}/plugins/rcp-be-lol-game-data/global/default/{rest}")
}

/// Spieldatei (`ASSETS/Maps/…/x.tex`) → Bild-Adresse.
pub fn game_icon(path: &str) -> String {
    let p = path.to_lowercase();
    let p = p.strip_suffix(".tex").or_else(|| p.strip_suffix(".dds")).map(|s| format!("{s}.png")).unwrap_or(p.clone());
    format!("{CDRAGON}/game/{p}")
}

pub fn parse_augments(v: &Value) -> HashMap<i64, Augment> {
    let mut m = HashMap::new();
    for a in v.as_array().into_iter().flatten() {
        let id = a["id"].as_i64().unwrap_or(0);
        if id <= 0 {
            continue;
        }
        let rarity = match a["rarity"].as_str().unwrap_or("") {
            "kSilver" => 0,
            "kGold" => 1,
            "kPrismatic" => 2,
            _ => 3,
        };
        let icon = a["augmentLargeIconPath"].as_str().or(a["augmentSmallIconPath"].as_str()).unwrap_or("");
        m.insert(
            id,
            Augment {
                id,
                key: a["augmentNameId"].as_str().unwrap_or("").to_string(),
                name: a["nameTRA"].as_str().unwrap_or("").to_string(),
                icon: if icon.is_empty() { String::new() } else { game_data_icon(icon) },
                rarity,
            },
        );
    }
    m
}

/// Beschreibung lesbar machen: Platzhalter `@Wert*100@` mit den Zahlen füllen,
/// Zeilenumbrüche übernehmen, sonstige Auszeichnungen entfernen.
pub fn clean_desc(desc: &str, effects: &Value) -> String {
    let mut out = String::new();
    let mut rest = desc;
    while let Some(start) = rest.find('@') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('@') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let token = &after[..end];
        let (name, mul) = match token.split_once('*') {
            Some((n, m)) => (n, m.parse::<f64>().unwrap_or(1.0)),
            None => (token, 1.0),
        };
        match effects.get(name).and_then(|x| x.as_f64()) {
            Some(v) => {
                let x = v * mul;
                if (x - x.round()).abs() < 0.05 {
                    out.push_str(&format!("{}", x.round() as i64));
                } else {
                    out.push_str(&format!("{x:.1}"));
                }
            }
            None => out.push('?'),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    let out = out.replace("<br>", "\n").replace("<br/>", "\n").replace("&nbsp;", " ");
    let mut clean = String::new();
    let mut in_tag = false;
    for ch in out.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => clean.push(ch),
            _ => {}
        }
    }
    let lines: Vec<&str> = clean.lines().map(|l| l.trim()).collect();
    lines.join("\n").replace("\n\n\n", "\n\n").trim().to_string()
}

/// Items des neuesten Standard-Sets aus der großen TFT-Datei.
pub fn parse_tft(v: &Value) -> Option<TftData> {
    let sets = v["setData"].as_array()?;
    let cur = sets
        .iter()
        .filter(|s| {
            let m = s["mutator"].as_str().unwrap_or("");
            m.strip_prefix("TFTSet").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
        .max_by_key(|s| s["number"].as_i64().unwrap_or(0))?;
    let names: Vec<&str> = cur["items"].as_array()?.iter().filter_map(|x| x.as_str()).collect();
    let by: HashMap<&str, &Value> = v["items"].as_array()?.iter().filter_map(|x| Some((x["apiName"].as_str()?, x))).collect();
    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for api in TFT_COMPONENTS.iter().copied().chain(names.iter().copied()) {
        if !seen.insert(api) {
            continue;
        }
        let Some(it) = by.get(api) else { continue };
        let name = it["name"].as_str().unwrap_or("").to_string();
        if name.is_empty() || name.starts_with("tft_item_name") || name.starts_with("game_item") {
            continue;
        }
        // Neuere Sets benennen die Grundteile eigens (DA_Component_Spatula = TFT_Item_Spatula)
        let from: Vec<String> = it["composition"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str()).map(|c| c.strip_prefix("DA_Component_").map(|r| format!("TFT_Item_{r}")).unwrap_or_else(|| c.to_string())).collect())
            .unwrap_or_default();
        let base = from.len() == 2 && from.iter().all(|c| TFT_COMPONENTS.contains(&c.as_str()));
        let kind = if TFT_COMPONENTS.contains(&api) {
            TftKind::Component
        } else if api.contains("Emblem") && !api.contains("Phantom") && !api.contains("Augment") {
            TftKind::Emblem
        } else if api.contains("Radiant") {
            TftKind::Radiant
        } else if api.contains("Artifact") {
            TftKind::Artifact
        } else if base {
            TftKind::Combined
        } else {
            continue;
        };
        items.push(TftItem {
            api: api.to_string(),
            name,
            desc: clean_desc(it["desc"].as_str().unwrap_or(""), &it["effects"]),
            icon: it["icon"].as_str().map(game_icon).unwrap_or_default(),
            from: if base { from } else { Vec::new() },
            kind,
        });
    }
    // Manche Items gibt es doppelt (alte Fassungen, Set-Kopien): je Art und Name einmal.
    let mut names_seen = std::collections::HashSet::new();
    items.retain(|i| names_seen.insert((i.kind, i.name.clone())));
    Some(TftData { set_number: cur["number"].as_i64().unwrap_or(0), items })
}

/// Adresse und Datei: erst die Augmente, dann TFT (je Sprache).
fn sources() -> [(String, PathBuf); 2] {
    let dir = cache_dir();
    let (loc, tft, suffix) = if crate::i18n::is_en() { ("default", "en_us", "-en") } else { ("de_de", "de_de", "") };
    [
        (format!("{CDRAGON}/plugins/rcp-be-lol-game-data/global/{loc}/v1/cherry-augments.json"), dir.join(format!("cherry-augments{suffix}.json"))),
        (format!("{CDRAGON}/cdragon/tft/{tft}.json"), dir.join(format!("tft_items_v2{suffix}.json"))),
    ]
}

/// Kennzeichen des Stands auf dem Server (nur die Kopfzeilen, ohne die Datei zu laden).
fn server_tag(url: &str) -> Option<String> {
    let r = long_agent().head(url).call().ok()?;
    let tag = r.header("etag").or_else(|| r.header("last-modified"))?;
    Some(tag.trim_start_matches("W/").trim_matches('"').to_string())
}

fn tag_file(path: &std::path::Path) -> PathBuf {
    path.with_extension("tag")
}

/// Wann Augmente und TFT-Items zuletzt geladen oder geprüft wurden (ms seit 1970, 0 = nie).
pub fn checked_at() -> [i64; 2] {
    sources().map(|(_, p)| {
        let t = std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        t.map_or(0, |d| d.as_millis() as i64)
    })
}

/// Nachfragen, ob es Neues gibt, und nur dann laden. Ergebnis: (alles erreicht, etwas neu).
pub fn refresh() -> (bool, bool) {
    let (mut ok, mut new) = (true, [None, None]);
    for (i, (url, path)) in sources().iter().enumerate() {
        match server_tag(url) {
            None => ok = false,
            Some(tag) if path.exists() && std::fs::read_to_string(tag_file(path)).is_ok_and(|t| t == tag) => {
                // unverändert: nur merken, dass geprüft wurde
                let _ = std::fs::File::options().write(true).open(path).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            }
            Some(tag) => new[i] = Some(tag),
        }
    }
    let loaded = with(|e| !e.augments.is_empty() && e.tft.is_some());
    if loaded && new.iter().all(|t| t.is_none()) {
        return (ok, false);
    }
    let got = load([new[0].is_some(), new[1].is_some()], true);
    for (i, (_, path)) in sources().iter().enumerate() {
        match &new[i] {
            Some(tag) if got[i] => {
                let _ = std::fs::write(tag_file(path), tag);
            }
            Some(_) => ok = false,
            None => {}
        }
    }
    (ok, got.iter().any(|g| *g))
}

/// Lädt beides (Netz, sonst Festplatte). Läuft im Hintergrund.
pub fn load_blocking() {
    load([false; 2], false);
}

/// Beim Start mit laufender Aktualisierung: nimmt, was auf der Festplatte liegt, egal wie alt –
/// die erste Runde fragt gleich danach, ob es Neues gibt (sonst würde doppelt geladen).
pub fn load_saved() {
    load([false; 2], true);
}

/// `force`: auch neu laden, wenn die Datei noch frisch ist. Ergebnis: was neu vom Netz kam.
fn load(force: [bool; 2], any_age: bool) -> [bool; 2] {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut got = [false; 2];
    let [(aug_url, aug_path), (tft_url, tft_path)] = sources();
    // Augmente
    let mut aug_text = if !force[0] && (any_age || fresh(&aug_path)) { std::fs::read_to_string(&aug_path).ok() } else { None };
    if aug_text.is_none() {
        if let Some(t) = download(&aug_url) {
            if serde_json::from_str::<Value>(&t).is_ok() {
                let _ = std::fs::write(&aug_path, &t);
                got[0] = true;
                aug_text = Some(t);
            }
        }
    }
    let aug_text = aug_text.or_else(|| std::fs::read_to_string(&aug_path).ok());
    {
        let parsed = aug_text.as_deref().and_then(|t| serde_json::from_str::<Value>(t).ok()).map(|v| parse_augments(&v));
        let mut s = store().write().unwrap();
        match parsed {
            Some(m) if !m.is_empty() => {
                s.augments = m;
                s.augments_state = LoadState::Ready;
            }
            _ => s.augments_state = LoadState::Failed,
        }
    }
    // TFT (große Datei: nur die Items des aktuellen Sets werden behalten)
    let mut tft: Option<TftData> = if !force[1] && (any_age || fresh(&tft_path)) { std::fs::read_to_string(&tft_path).ok().and_then(|t| serde_json::from_str(&t).ok()) } else { None };
    if tft.is_none() {
        if let Some(full) = download(&tft_url).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            if let Some(d) = parse_tft(&full) {
                if let Ok(t) = serde_json::to_string(&d) {
                    let _ = std::fs::write(&tft_path, t);
                }
                tft = Some(d);
                got[1] = true;
            }
        }
    }
    let tft = tft.or_else(|| std::fs::read_to_string(&tft_path).ok().and_then(|t| serde_json::from_str(&t).ok()));
    let mut s = store().write().unwrap();
    s.tft_state = if tft.is_some() { LoadState::Ready } else { LoadState::Failed };
    s.tft = tft.map(std::sync::Arc::new);
    got
}
