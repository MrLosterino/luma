//! Fertige Builds und Champion-Zahlen von OP.GG, damit auch Champions und Modi einen Build
//! haben, zu denen LUMA selbst noch keine Spiele gesehen hat.
//!
//! - Kluft (je Rolle), ARAM und Arena: die offene Daten-Adresse von OP.GG (JSON) mit Spielen
//!   und Siegen je Kern-Build, Item, Stiefel, Runenseite.
//! - URF und Nexus Blitz: dieselbe Adresse (vom Patch, in dem der Modus zuletzt lief).
//! - ARAM: Mayhem, Mayhem Classic, Doom-Bots: die öffentliche Build-Seite. Dort nennt OP.GG nur die Reihenfolge der
//!   beliebtesten Builds, keine Spiele und Siege.
//!
//! Geladen wird nur, was gebraucht wird (geöffneter Champion, Championauswahl), nacheinander
//! und mit Pause; jede Antwort bleibt einen Tag auf der Festplatte. Übertragen wird nur,
//! welcher Champion und Modus gefragt ist, nie etwas über dich.

use crate::ddragon;
use crate::settings::app_dir;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

const API: &str = "https://lol-api-champion.op.gg/api/global/champions";
const PAGES: &str = "https://op.gg/lol/modes";
/// So lange gilt eine geladene Antwort, wenn die laufende Aktualisierung aus ist (sonst deren Abstand).
pub const MAX_AGE_H: i64 = 24;
/// Nach einem Fehler frühestens nach so vielen Sekunden wieder versuchen.
pub const RETRY_S: u64 = 120;
/// Pause zwischen zwei Anfragen (schont die Webseite).
pub const PAUSE_MS: u64 = 250;
/// Größte Antwort, die gelesen wird.
const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// Unter so vielen Spielen in den Kern-Builds einer Rolle gilt der Build der Hauptrolle.
pub const THIN_ROLE_GAMES: u32 = 30;
/// Rollen in den Adressen (Index wie `BuildSample::p`) und in den Antworten.
const ROLE_PATH: [&str; 5] = ["top", "jungle", "mid", "adc", "support"];

/// Items (oder Zauber) mit Spielen und Siegen; 0 Spiele = OP.GG nennt keine Zahlen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub ids: Vec<i64>,
    pub play: u32,
    pub win: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuneSet {
    pub primary: i64,
    pub secondary: i64,
    pub perks: Vec<i64>,
    pub play: u32,
    pub win: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WebBuild {
    pub champion: i64,
    pub group: String,
    pub role: Option<u8>,
    pub version: String,
    /// Geladen am (ms seit 1970).
    pub at: i64,
    pub games: u32,
    pub wins: u32,
    /// Drei Kern-Items in Kaufreihenfolge, beliebteste zuerst.
    pub core: Vec<Entry>,
    pub boots: Vec<Entry>,
    pub start: Vec<Entry>,
    /// Einzelne Items über alle Plätze.
    pub items: Vec<Entry>,
    /// Arena: prismatische Items.
    pub prism: Vec<Entry>,
    pub runes: Vec<RuneSet>,
    /// Fähigkeiten in der Reihenfolge, in der sie ausgebaut werden (Q, E, W).
    pub skills: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoleRow {
    pub role: u8,
    pub games: u32,
    pub wins: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub champion: i64,
    pub games: u32,
    pub wins: u32,
    /// Platz in der Tier-Liste von OP.GG (1 = oben).
    pub rank: u32,
    pub roles: Vec<RoleRow>,
}

/// Alle Champions eines Modus.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub group: String,
    pub version: String,
    pub at: i64,
    pub rows: Vec<Row>,
}

impl Overview {
    /// Mit Spielen und Siegen (ARAM: Mayhem hat nur den Platz)?
    pub fn has_numbers(&self) -> bool {
        self.rows.iter().any(|r| r.games > 0)
    }
    pub fn row(&self, champ: i64) -> Option<&Row> {
        self.rows.iter().find(|r| r.champion == champ)
    }
}

// ------------------------------------------------------------------------
// Speicher und Hintergrund-Lader

type BuildKey = (i64, &'static str, Option<u8>);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Job {
    Overview(&'static str),
    Build(BuildKey),
}

/// Ein Eintrag: was da ist und ob gerade geladen wird.
struct Slot<T> {
    data: Option<Arc<T>>,
    busy: bool,
    failed: Option<Instant>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self { data: None, busy: false, failed: None }
    }
}

impl<T> Slot<T> {
    /// Fehlt der Eintrag oder ist er alt, als „wird geladen“ markieren (der Aufrufer stellt ihn an).
    fn renew(&mut self, at: impl Fn(&T) -> i64) -> bool {
        let want = !self.busy && self.data.as_ref().is_none_or(|d| stale(at(d)));
        if want {
            self.busy = true;
            self.failed = None;
        }
        want
    }
}

#[derive(Default)]
struct Store {
    overviews: HashMap<&'static str, Slot<Overview>>,
    builds: HashMap<BuildKey, Slot<WebBuild>>,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
/// Selbsttest: nur eingelegte Daten, nie eine Anfrage und nichts auf die Festplatte.
static OFFLINE: AtomicBool = AtomicBool::new(false);
/// Steigt mit jeder neuen Antwort (für zwischengespeicherte Listen der Oberfläche).
static GENERATION: AtomicUsize = AtomicUsize::new(0);

fn store() -> &'static Mutex<Store> {
    static S: OnceLock<Mutex<Store>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn queue() -> &'static (Mutex<VecDeque<Job>>, Condvar) {
    static Q: OnceLock<(Mutex<VecDeque<Job>>, Condvar)> = OnceLock::new();
    Q.get_or_init(Default::default)
}

fn repaint_hook() -> &'static Mutex<Option<Box<dyn Fn() + Send>>> {
    static R: OnceLock<Mutex<Option<Box<dyn Fn() + Send>>>> = OnceLock::new();
    R.get_or_init(Default::default)
}

/// Wird nach jeder neuen Antwort gerufen (Fenster neu zeichnen).
pub fn on_change(f: impl Fn() + Send + 'static) {
    *repaint_hook().lock().unwrap() = Some(Box::new(f));
}

pub fn set_enabled(on: bool) {
    if ENABLED.swap(on, Ordering::Relaxed) != on {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn generation() -> usize {
    GENERATION.load(Ordering::Relaxed)
}

fn group_key(g: &str) -> Option<&'static str> {
    crate::meta::MODES.iter().map(|m| m.0).find(|x| *x == g)
}

fn cache_path(job: &Job) -> PathBuf {
    let dir = app_dir().join("cache").join("opgg");
    let name = match job {
        Job::Overview(g) => format!("{g}.json"),
        Job::Build((c, g, r)) => format!("{g}_{c}{}.json", r.map(|r| format!("_{}", ROLE_PATH[r as usize % 5])).unwrap_or_default()),
    };
    dir.join(name)
}

fn read_cache<T: for<'a> Deserialize<'a>>(job: &Job) -> Option<T> {
    if OFFLINE.load(Ordering::Relaxed) {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(cache_path(job)).ok()?).ok()
}

fn write_cache<T: Serialize>(job: &Job, v: &T) {
    let p = cache_path(job);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(t) = serde_json::to_string(v) {
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, t).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

static AGE_H: AtomicI64 = AtomicI64::new(MAX_AGE_H);
/// Alles, was vorher geladen wurde, gilt als alt (neuer Patch, „Jetzt aktualisieren“).
static FRESH_SINCE: AtomicI64 = AtomicI64::new(0);

pub fn set_max_age_h(h: i64) {
    AGE_H.store(h.max(1), Ordering::Relaxed);
}

fn stale(at: i64) -> bool {
    is_stale(at, crate::history::now_ms(), AGE_H.load(Ordering::Relaxed), FRESH_SINCE.load(Ordering::Relaxed))
}

/// Alles, was vor diesem Zeitpunkt geladen wurde, gilt als alt.
pub fn expire_before(ms: i64) {
    FRESH_SINCE.fetch_max(ms.min(crate::history::now_ms()), Ordering::Relaxed);
}

fn is_stale(at: i64, now: i64, age_h: i64, since: i64) -> bool {
    at < since || !(0..age_h * 3_600_000).contains(&(now - at))
}

/// Höchstens so viele schon benutzte Builds erneuert eine Runde der laufenden Aktualisierung.
pub const REFRESH_BUILDS: usize = 80;

/// Alte Listen aller Modi und die in dieser Sitzung benutzten Builds im Hintergrund erneuern;
/// `all` = auch, was noch nicht zu alt ist. Was du gerade öffnest, kommt trotzdem zuerst dran.
pub fn refresh(all: bool) {
    if !enabled() || OFFLINE.load(Ordering::Relaxed) {
        return;
    }
    if all {
        FRESH_SINCE.store(crate::history::now_ms(), Ordering::Relaxed);
    }
    let mut jobs = Vec::new();
    let mut s = store().lock().unwrap();
    for (g, _) in crate::meta::MODES {
        let first = !s.overviews.contains_key(g);
        let slot = s.overviews.entry(g).or_default();
        if first {
            slot.data = read_cache::<Overview>(&Job::Overview(g)).map(Arc::new);
        }
        if slot.renew(|o| o.at) {
            jobs.push(Job::Overview(g));
        }
    }
    let mut n = 0;
    for (k, slot) in s.builds.iter_mut() {
        if n < REFRESH_BUILDS && slot.renew(|b| b.at) {
            jobs.push(Job::Build(*k));
            n += 1;
        }
    }
    drop(s);
    for j in jobs {
        enqueue(j, false);
    }
}

/// Wird noch etwas geladen?
pub fn busy() -> bool {
    let s = store().lock().unwrap();
    s.overviews.values().any(|x| x.busy) || s.builds.values().any(|x| x.busy)
}

/// Sind die Listen der ständigen Modi da und nicht zu alt?
pub fn lists_current() -> bool {
    let s = store().lock().unwrap();
    crate::meta::MODES[..crate::meta::MAIN_MODES].iter().all(|(g, _)| s.overviews.get(g).and_then(|x| x.data.as_ref()).is_some_and(|o| !stale(o.at)))
}

/// Alter der ältesten geladenen Liste (ms seit 1970) und wie viele Modi geladen sind.
pub fn lists_at() -> Option<(i64, usize)> {
    let s = store().lock().unwrap();
    let at: Vec<i64> = s.overviews.values().filter_map(|x| x.data.as_ref().map(|o| o.at)).collect();
    at.iter().min().map(|m| (*m, at.len()))
}

/// Zwischengespeicherte Listen und Builds der Oberfläche neu berechnen lassen.
pub fn bump() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    notify();
}

/// Fenster neu zeichnen.
pub fn notify() {
    if let Some(f) = repaint_hook().lock().unwrap().as_ref() {
        f();
    }
}

/// Eintrag holen; beim ersten Mal von der Festplatte, fehlt er oder ist er alt, auch aus dem Netz.
fn look<T: for<'a> Deserialize<'a>>(slot: &mut Slot<T>, fresh_slot: bool, job: Job, at: impl Fn(&T) -> i64) -> Option<Arc<T>> {
    if fresh_slot {
        slot.data = read_cache::<T>(&job).map(Arc::new);
    }
    let want = slot.data.as_ref().is_none_or(|d| stale(at(d)));
    let wait = slot.failed.is_some_and(|t| t.elapsed() < Duration::from_secs(RETRY_S));
    if want && !slot.busy && !wait && !OFFLINE.load(Ordering::Relaxed) {
        slot.busy = true;
        enqueue(job, true);
    } else if slot.busy && slot.data.is_none() {
        // steht schon an (laufende Aktualisierung), wird jetzt aber gebraucht: nach vorn
        let mut q = queue().0.lock().unwrap();
        if let Some(i) = q.iter().position(|j| *j == job).filter(|i| *i > 0) {
            q.remove(i);
            q.push_front(job);
        }
    }
    slot.data.clone()
}

fn enqueue(job: Job, first: bool) {
    static START: Once = Once::new();
    START.call_once(|| {
        std::thread::spawn(worker);
    });
    let (q, cv) = queue();
    // das zuletzt Gefragte zuerst: das ist der Champion, den du gerade ansiehst
    let mut q = q.lock().unwrap();
    if first {
        q.push_front(job);
    } else {
        q.push_back(job);
    }
    cv.notify_one();
}

fn worker() {
    let (q, cv) = queue();
    loop {
        let job = {
            let mut g = q.lock().unwrap();
            loop {
                if let Some(j) = g.pop_front() {
                    break j;
                }
                g = cv.wait(g).unwrap();
            }
        };
        match &job {
            Job::Overview(g) => {
                let r = fetch_overview(g);
                if let Some(v) = &r {
                    write_cache(&job, v);
                }
                let mut s = store().lock().unwrap();
                finish(s.overviews.entry(g).or_default(), r);
            }
            Job::Build(k) => {
                let r = fetch_build(k.0, k.1, k.2);
                if let Some(v) = &r {
                    write_cache(&job, v);
                }
                let mut s = store().lock().unwrap();
                finish(s.builds.entry(*k).or_default(), r);
            }
        }
        GENERATION.fetch_add(1, Ordering::Relaxed);
        if let Some(f) = repaint_hook().lock().unwrap().as_ref() {
            f();
        }
        std::thread::sleep(Duration::from_millis(PAUSE_MS));
    }
}

fn finish<T>(slot: &mut Slot<T>, r: Option<T>) {
    slot.busy = false;
    match r {
        Some(v) => {
            slot.data = Some(Arc::new(v));
            slot.failed = None;
        }
        // Altes bleibt stehen, bis es wieder klappt
        None => slot.failed = Some(Instant::now()),
    }
}

/// Alle Champions eines Modus (fehlt die Liste noch, wird sie geladen).
pub fn overview(group: &str) -> Option<Arc<Overview>> {
    if !enabled() {
        return None;
    }
    let g = group_key(group)?;
    let mut s = store().lock().unwrap();
    let first = !s.overviews.contains_key(g);
    look(s.overviews.entry(g).or_default(), first, Job::Overview(g), |o| o.at)
}

/// Hauptrolle auf der Kluft (die meistgespielte).
pub fn main_role(champ: i64) -> Option<u8> {
    overview("SR")?.row(champ)?.roles.iter().max_by_key(|r| r.games).map(|r| r.role)
}

fn key_for(champ: i64, group: &str, role: Option<u8>) -> Option<BuildKey> {
    let g = group_key(group)?;
    if champ <= 0 {
        return None;
    }
    if g == "SR" {
        return Some((champ, g, Some(role.filter(|r| *r < 5).or_else(|| main_role(champ))?)));
    }
    Some((champ, g, None))
}

fn lookup(k: BuildKey) -> Option<Arc<WebBuild>> {
    let mut s = store().lock().unwrap();
    let first = !s.builds.contains_key(&k);
    look(s.builds.entry(k).or_default(), first, Job::Build(k), |b| b.at)
}

/// Build für Champion, Modus und (nur Kluft) Rolle; ohne Rolle gilt die Hauptrolle. Fehlt er
/// noch, wird er geladen und hier `None` gegeben.
pub fn build(champ: i64, group: &str, role: Option<u8>) -> Option<Arc<WebBuild>> {
    if !enabled() {
        return None;
    }
    let k = key_for(champ, group, role)?;
    let b = lookup(k)?;
    if k.1 == "SR" && b.core.iter().map(|e| e.play).sum::<u32>() < THIN_ROLE_GAMES {
        // in dieser Rolle kaum gespielt: lieber der Build der Hauptrolle
        if let Some(m) = main_role(champ).filter(|m| Some(*m) != k.2) {
            if let Some(x) = lookup((champ, k.1, Some(m))) {
                return Some(x);
            }
        }
    }
    (!b.core.is_empty() || !b.boots.is_empty()).then_some(b)
}

/// Wird der Build gerade zum ersten Mal geladen?
pub fn pending(champ: i64, group: &str, role: Option<u8>) -> bool {
    if !enabled() || group_key(group).is_none() {
        return false;
    }
    let key = key_for(champ, group, role);
    let s = store().lock().unwrap();
    match key {
        Some(k) => s.builds.get(&k).is_some_and(|x| x.busy && x.data.is_none()),
        None => s.overviews.get("SR").is_some_and(|x| x.busy && x.data.is_none()),
    }
}

/// Ist das letzte Laden gescheitert, und es gibt auch nichts Älteres?
pub fn unreachable(champ: i64, group: &str, role: Option<u8>) -> bool {
    if !enabled() {
        return false;
    }
    let key = key_for(champ, group, role);
    let s = store().lock().unwrap();
    match key {
        Some(k) => s.builds.get(&k).is_some_and(|x| x.failed.is_some() && x.data.is_none()),
        None => s.overviews.get("SR").is_some_and(|x| x.failed.is_some() && x.data.is_none()),
    }
}

/// Gescheitertes sofort noch einmal versuchen.
pub fn retry() {
    let mut s = store().lock().unwrap();
    s.overviews.values_mut().for_each(|x| x.failed = None);
    s.builds.values_mut().for_each(|x| x.failed = None);
    drop(s);
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Selbsttest: Daten einlegen, ohne das Netz zu benutzen.
pub fn test_put(overviews: Vec<Overview>, builds: Vec<WebBuild>) {
    OFFLINE.store(true, Ordering::Relaxed);
    let mut s = store().lock().unwrap();
    for o in overviews {
        if let Some(g) = group_key(&o.group) {
            s.overviews.insert(g, Slot { data: Some(Arc::new(o)), busy: false, failed: None });
        }
    }
    for b in builds {
        if let Some(g) = group_key(&b.group) {
            s.builds.insert((b.champion, g, b.role), Slot { data: Some(Arc::new(b)), busy: false, failed: None });
        }
    }
    drop(s);
    GENERATION.fetch_add(1, Ordering::Relaxed);
    set_enabled(true);
}

/// Selbsttest: zwei Modus-Listen, in denen nur `champ` steht.
pub fn sample_overviews(champ: i64) -> Vec<Overview> {
    let roles = vec![RoleRow { role: 0, games: 700, wins: 360 }, RoleRow { role: 1, games: 300, wins: 150 }];
    let o = |group: &str, games, wins, roles| Overview { group: group.into(), version: "1.1".into(), at: 1, rows: vec![Row { champion: champ, games, wins, rank: 1, roles }] };
    vec![o("SR", 1000, 510, roles), o("KIWI", 0, 0, Vec::new())]
}

/// Selbsttest: Builds für zwei Rollen der Kluft und ARAM: Mayhem.
pub fn sample_builds(champ: i64) -> Vec<WebBuild> {
    let e = |ids: &[i64], play, win| Entry { ids: ids.to_vec(), play, win };
    let b = |group: &str, role, games, core: Vec<Entry>| WebBuild {
        champion: champ,
        group: group.into(),
        role,
        version: "1.1".into(),
        games,
        wins: games / 2,
        core,
        boots: vec![e(&[3047], games / 2, games / 4)],
        runes: if games > 0 { vec![RuneSet { primary: 8000, secondary: 8400, perks: vec![8010, 9111, 9105, 8014, 8453, 8473], play: 90, win: 50 }] } else { Vec::new() },
        ..Default::default()
    };
    vec![
        b("SR", Some(0), 700, vec![e(&[3078, 6631, 6333], 300, 180), e(&[6610, 3078, 6333], 60, 30)]),
        b("SR", Some(1), 300, vec![e(&[6610, 3071, 6333], 120, 70)]),
        b("KIWI", None, 0, vec![e(&[6610, 6333, 3078], 0, 0), e(&[3078, 6610, 3071], 0, 0)]),
    ]
}

// ------------------------------------------------------------------------
// Laden

fn get_text(url: &str) -> Option<String> {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = AGENT.get_or_init(|| {
        let mut b = ureq::AgentBuilder::new().timeout(Duration::from_secs(25)).user_agent("lol-companion/1.0");
        if let Ok(tls) = native_tls::TlsConnector::new() {
            b = b.tls_connector(Arc::new(tls));
        }
        b.build()
    });
    let resp = agent.get(url).call().ok()?;
    let mut s = String::new();
    resp.into_reader().take(MAX_BYTES).read_to_string(&mut s).ok()?;
    Some(s)
}

fn mode_path(group: &str) -> &'static str {
    match group {
        "ARAM" => "aram",
        "ARENA" => "arena",
        "URF" => "urf",
        "NEXUS" => "nexus_blitz",
        _ => "ranked",
    }
}

/// Modi, die OP.GG nur als Webseite hat (Reihenfolge der beliebtesten Builds, ohne Zahlen).
fn page_path(group: &str) -> Option<&'static str> {
    match group {
        "KIWI" => Some("aram-mayhem"),
        "KIWIC" => Some("aram-mayhem-classic"),
        "DOOM" => Some("doom-bots"),
        _ => None,
    }
}

pub fn fetch_overview(group: &str) -> Option<Overview> {
    let mut o = if let Some(p) = page_path(group) {
        parse_page_overview(group, &get_text(&format!("{PAGES}/{p}"))?)
    } else {
        parse_overview(group, &serde_json::from_str(&get_text(&format!("{API}/{}", mode_path(group)))?).ok()?)
    };
    o.at = crate::history::now_ms();
    (o.rows.len() >= 50).then_some(o)
}

pub fn fetch_build(champ: i64, group: &str, role: Option<u8>) -> Option<WebBuild> {
    let mut b = match group {
        g if page_path(g).is_some() => {
            let key = ddragon::champion(champ)?.id.to_lowercase();
            parse_page_build(champ, group, &get_text(&format!("{PAGES}/{}/{key}/build", page_path(g)?))?)
        }
        "ARENA" => parse_build(champ, group, None, &serde_json::from_str(&get_text(&format!("{API}/arena/{champ}"))?).ok()?)?,
        "ARAM" | "URF" | "NEXUS" => parse_build(champ, group, None, &serde_json::from_str(&get_text(&format!("{API}/{}/{champ}/none", mode_path(group)))?).ok()?)?,
        _ => {
            let r = role?;
            parse_build(champ, group, Some(r), &serde_json::from_str(&get_text(&format!("{API}/ranked/{champ}/{}", ROLE_PATH[r as usize % 5]))?).ok()?)?
        }
    };
    b.at = crate::history::now_ms();
    Some(b)
}

// ------------------------------------------------------------------------
// Auswerten

fn count(v: &Value) -> u32 {
    v.as_f64().unwrap_or(0.0).clamp(0.0, u32::MAX as f64) as u32
}

/// Spiele und Siege aus einem Zahlenblock (Siege direkt oder aus der Siegquote).
fn games_wins(s: &Value) -> (u32, u32) {
    let g = count(&s["play"]);
    let w = if s["win"].is_number() { count(&s["win"]) } else { (g as f64 * s["win_rate"].as_f64().unwrap_or(0.0)).round() as u32 };
    (g, w.min(g))
}

fn ids(v: &Value) -> Vec<i64> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default()
}

fn entries(v: &Value) -> Vec<Entry> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            let (play, win) = games_wins(e);
            Entry { ids: ids(&e["ids"]), play, win }
        })
        .filter(|e| !e.ids.is_empty())
        .collect()
}

fn role_index(name: &str) -> Option<u8> {
    let n = name.to_lowercase();
    ROLE_PATH.iter().position(|r| *r == n).map(|i| i as u8)
}

pub fn parse_overview(group: &str, v: &Value) -> Overview {
    let rows = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let st = &c["average_stats"];
            let (games, wins) = games_wins(st);
            let champion = c["id"].as_i64().unwrap_or(0);
            if champion <= 0 || games == 0 {
                return None;
            }
            let roles = c["positions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    let (games, wins) = games_wins(&p["stats"]);
                    Some(RoleRow { role: role_index(p["name"].as_str()?)?, games, wins })
                })
                .filter(|r| r.games > 0)
                .collect();
            Some(Row { champion, games, wins, rank: count(&st["rank"]), roles })
        })
        .collect();
    Overview { group: group.into(), version: v["meta"]["version"].as_str().unwrap_or("").into(), at: 0, rows }
}

pub fn parse_build(champ: i64, group: &str, role: Option<u8>, v: &Value) -> Option<WebBuild> {
    let d = v.get("data").filter(|d| d.is_object())?;
    let sum = &d["summary"];
    let of_role = role.and_then(|r| sum["positions"].as_array()?.iter().find(|p| p["name"].as_str().and_then(role_index) == Some(r)));
    let (games, wins) = games_wins(of_role.map_or(&sum["average_stats"], |p| &p["stats"]));
    let runes = d["runes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let mut perks = ids(&r["primary_rune_ids"]);
            perks.extend(ids(&r["secondary_rune_ids"]));
            perks.extend(ids(&r["stat_mod_ids"]));
            let (play, win) = games_wins(r);
            RuneSet { primary: r["primary_page_id"].as_i64().unwrap_or(0), secondary: r["secondary_page_id"].as_i64().unwrap_or(0), perks, play, win }
        })
        .filter(|r| r.perks.len() >= 6)
        .collect();
    let skills = d["skill_masteries"][0]["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    Some(WebBuild {
        champion: champ,
        group: group.into(),
        role,
        version: v["meta"]["version"].as_str().unwrap_or("").into(),
        at: 0,
        games,
        wins,
        core: entries(&d["core_items"]),
        boots: entries(&d["boots"]),
        start: entries(&d["starter_items"]),
        items: entries(&d["last_items"]),
        prism: entries(&d["prism_items"]),
        runes,
        skills,
    })
}

/// Der Datenstrom, den die Webseite ihrem eigenen Programm mitgibt (Next.js), als ein Text.
fn page_stream(html: &str) -> String {
    const START: &str = "self.__next_f.push([1,\"";
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find(START) {
        let body = &rest[i + START.len() - 1..];
        let Some(end) = body.find("])</script>") else { break };
        if let Ok(t) = serde_json::from_str::<String>(&body[..end]) {
            out.push_str(&t);
        }
        rest = &body[end..];
    }
    out
}

/// Patch aus einer Bild-Adresse der Seite (`…/lol/16.24.1/…` → `16.24`).
fn page_version(t: &str) -> String {
    // manche Adressen nennen „latest“ statt des Patches
    let v = t.split("/images/lol/").skip(1).filter_map(|x| x.split('/').next()).find(|v| v.starts_with(|c: char| c.is_ascii_digit()));
    v.unwrap_or("").split('.').take(2).collect::<Vec<_>>().join(".")
}

fn number_after(t: &str, key: &str) -> Option<i64> {
    let i = t.find(key)? + key.len();
    let n: String = t[i..].chars().take_while(|c| c.is_ascii_digit()).collect();
    n.parse().ok()
}

/// Plätze der Tier-Liste. Je nach Seite heißt die Nummer `champion_id` (Mayhem) oder `id` in
/// einer Liste `{"key": …, "id": …, "rank": …}`.
pub fn parse_page_overview(group: &str, html: &str) -> Overview {
    let t = page_stream(html);
    let mut rows: Vec<Row> = Vec::new();
    for (split, id) in [("\"champion_id\":", None), ("{\"key\":\"", Some("\"id\":"))] {
        for part in t.split(split).skip(1) {
            // Platz steht im selben Objekt
            let obj = part.split('}').next().unwrap_or("");
            let champion = match id {
                None => obj.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0),
                Some(k) => number_after(obj, k).unwrap_or(0),
            };
            let Some(rank) = number_after(obj, "\"rank\":").filter(|r| *r > 0) else { continue };
            if champion > 0 && !rows.iter().any(|r| r.champion == champion) {
                rows.push(Row { champion, rank: rank as u32, ..Default::default() });
            }
        }
        if !rows.is_empty() {
            break;
        }
    }
    rows.sort_by_key(|r| r.rank);
    Overview { group: group.into(), version: page_version(&t), at: 0, rows }
}

/// Alle Item-Nummern in einem Stück der Seite, Verweise auf andere Stücke aufgelöst.
fn item_refs(v: &Value, chunks: &HashMap<String, Value>, depth: usize, out: &mut Vec<i64>) {
    if depth > 60 {
        return;
    }
    match v {
        Value::Object(m) => {
            if m.get("metaType").and_then(|x| x.as_str()) == Some("item") {
                if let Some(id) = m.get("metaId").and_then(|x| x.as_i64()) {
                    out.push(id);
                }
                return;
            }
            m.values().for_each(|x| item_refs(x, chunks, depth + 1, out));
        }
        Value::Array(a) => a.iter().for_each(|x| item_refs(x, chunks, depth + 1, out)),
        Value::String(s) => {
            if let Some(c) = s.strip_prefix("$L").and_then(|id| chunks.get(id)) {
                item_refs(c, chunks, depth + 1, out);
            }
        }
        _ => {}
    }
}

/// Tabellenzeilen `core_items_0`, `boots_1` … mit ihren Items einsammeln.
fn table_rows(v: &Value, chunks: &HashMap<String, Value>, out: &mut Vec<(String, usize, Vec<i64>)>) {
    if let Value::Array(a) = v {
        if a.first().and_then(|x| x.as_str()) == Some("$") && a.get(1).and_then(|x| x.as_str()) == Some("tr") {
            if let Some((name, n)) = a.get(2).and_then(|k| k.as_str()).and_then(|k| k.rsplit_once('_')) {
                if let Ok(n) = n.parse::<usize>() {
                    let mut items = Vec::new();
                    a.iter().skip(3).for_each(|x| item_refs(x, chunks, 0, &mut items));
                    if !items.is_empty() {
                        out.push((name.to_string(), n, items));
                    }
                    return;
                }
            }
        }
        a.iter().for_each(|x| table_rows(x, chunks, out));
    } else if let Value::Object(m) = v {
        m.values().for_each(|x| table_rows(x, chunks, out));
    }
}

pub fn parse_page_build(champ: i64, group: &str, html: &str) -> WebBuild {
    let t = page_stream(html);
    let mut chunks: HashMap<String, Value> = HashMap::new();
    for line in t.lines() {
        let Some((id, body)) = line.split_once(':') else { continue };
        if !id.is_empty() && id.len() <= 5 && id.chars().all(|c| c.is_ascii_hexdigit()) && body.starts_with('[') {
            if let Ok(v) = serde_json::from_str(body) {
                chunks.insert(id.to_string(), v);
            }
        }
    }
    let mut rows = Vec::new();
    chunks.values().for_each(|v| table_rows(v, &chunks, &mut rows));
    rows.sort();
    rows.dedup();
    let of = |name: &str| -> Vec<Entry> { rows.iter().filter(|r| r.0 == name).map(|r| Entry { ids: r.2.clone(), play: 0, win: 0 }).collect() };
    let core = of("core_items");
    // einzelne Items: aus allen Kern-Builds, die häufiger genannten zuerst
    let mut items: Vec<(i64, usize)> = Vec::new();
    for id in core.iter().flat_map(|e| &e.ids) {
        match items.iter_mut().find(|x| x.0 == *id) {
            Some(x) => x.1 += 1,
            None => items.push((*id, 1)),
        }
    }
    items.sort_by(|a, b| b.1.cmp(&a.1));
    WebBuild {
        champion: champ,
        group: group.into(),
        version: page_version(&t),
        core,
        boots: of("boots"),
        start: of("starter_items"),
        items: items.into_iter().map(|(id, _)| Entry { ids: vec![id], play: 0, win: 0 }).collect(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_api_answers() {
        let v = json!({"data": [
            {"id": 904, "average_stats": {"play": 1000, "win_rate": 0.514, "rank": 23}, "positions": [
                {"name": "TOP", "stats": {"play": 700, "win_rate": 0.5}},
                {"name": "JUNGLE", "stats": {"play": 270, "win_rate": 0.52}}]},
            {"id": 5, "average_stats": null, "positions": null}
        ], "meta": {"version": "16.24"}});
        let o = parse_overview("SR", &v);
        assert_eq!(o.rows.len(), 1, "champions without numbers are left out");
        assert_eq!((o.rows[0].games, o.rows[0].wins, o.rows[0].roles.len()), (1000, 514, 2));
        assert_eq!((o.rows[0].roles[1].role, o.rows[0].roles[1].games), (1, 270));
        let b = parse_build(904, "SR", Some(1), &json!({"data": {
            "summary": {"average_stats": {"play": 1000, "win_rate": 0.5}, "positions": [{"name": "JUNGLE", "stats": {"play": 270, "win_rate": 0.5}}]},
            "core_items": [{"ids": [3078, 6631, 6333], "play": 40, "win": 25}], "boots": [{"ids": [3047], "play": 90, "win": 50}],
            "starter_items": null, "last_items": [],
            "runes": [{"primary_page_id": 8000, "primary_rune_ids": [8010, 9111, 9105, 8014], "secondary_page_id": 8400, "secondary_rune_ids": [8453, 8473], "stat_mod_ids": [5005, 5008, 5011], "play": 9, "win": 5}],
            "skill_masteries": [{"ids": ["Q", "E", "W"]}]
        }, "meta": {"version": "16.24"}})).unwrap();
        assert_eq!((b.games, b.wins), (270, 135), "numbers of the role, not of the champion");
        assert_eq!(b.core[0], Entry { ids: vec![3078, 6631, 6333], play: 40, win: 25 });
        assert_eq!((b.runes[0].perks.len(), b.skills.join("")), (9, "QEW".into()));
        assert!(parse_build(904, "SR", Some(1), &json!({"message": "not found"})).is_none());
    }

    #[test]
    fn old_answers_are_renewed() {
        let h = 3_600_000;
        let now = 100 * h;
        assert!(!is_stale(now - 5 * h, now, 6, 0) && is_stale(now - 6 * h, now, 6, 0));
        assert!(is_stale(now + h, now, 6, 0), "clock was set back");
        // neuer Patch: auch das eben Geladene gilt als alt, was danach kommt nicht
        assert!(is_stale(now - h, now, 6, now) && !is_stale(now, now, 6, now));
    }

    /// Webseite von ARAM: Mayhem: Zeilen stehen verstreut, Items teils hinter Verweisen.
    #[test]
    fn reads_mayhem_page() {
        let item = |id: i64| json!(["$", "$L7", null, {"metaType": "item", "metaId": id, "children": ["$", "img", null, {"src": format!("https://x/meta/images/lol/16.24.1/item/{id}.png")}]}]);
        let lines = [
            format!("a:{}", json!(["$", "tbody", null, {"children": [["$", "tr", "core_items_1", {"children": [item(3078), item(6610)]}], "$Lb"]}])),
            format!("b:{}", json!(["$", "tr", "core_items_0", {"children": [item(6610), "$Lc"]}])),
            format!("c:{}", json!(["$", "td", null, {"children": item(6333)}])),
            format!("d:{}", json!(["$", "tr", "boots_0", {"children": item(3111)}])),
            "e:T5,x:y".to_string(),
            format!("f:{}", json!(["$", "p", null, {"data": [{"key": "zaahen", "champion_id": 904, "id": 904, "tier": 3, "rank": 36}, {"champion_id": 54, "id": 54, "tier": 0, "rank": 1}]}])),
        ];
        let text = lines.join("\n");
        // auf zwei Stücke verteilt, wie im Original
        let (x, y) = text.split_at(60);
        let html = format!("<script>self.__next_f.push([1,{}])</script><p></p><script>self.__next_f.push([1,{}])</script>", json!(x), json!(y));
        let b = parse_page_build(904, "KIWI", &html);
        assert_eq!(b.core.iter().map(|e| e.ids.clone()).collect::<Vec<_>>(), vec![vec![6610, 6333], vec![3078, 6610]]);
        assert_eq!((b.boots[0].ids[0], b.items[0].ids[0], b.version.as_str()), (3111, 6610, "16.24"));
        let o = parse_page_overview("KIWI", &html);
        assert_eq!(o.rows.iter().map(|r| (r.champion, r.rank)).collect::<Vec<_>>(), vec![(54, 1), (904, 36)]);
        assert!(!o.has_numbers());
        // Doom-Bots und Mayhem Classic: andere Liste, ohne Platz bei Champions, die fehlen
        let list = r#"1:["$","x",null,{"champions":[{"key":"aatrox","image_url":"https://x/images/lol/latest/a.png","id":266,"tier":3,"rank":18},{"key":"ahri","image_url":"https://x/images/lol/15.17.1/b.png","id":103,"tier":"$undefined","rank":"$undefined"},{"key":"lux","id":99,"tier":1,"rank":2}]}]"#;
        let o = parse_page_overview("DOOM", &format!("<script>self.__next_f.push([1,{}])</script>", json!(list)));
        assert_eq!(o.rows.iter().map(|r| (r.champion, r.rank)).collect::<Vec<_>>(), vec![(99, 2), (266, 18)]);
        assert_eq!((o.group.as_str(), o.version.as_str()), ("DOOM", "15.17"));
    }

    /// Mit echten Daten aus dem Netz, nur von Hand: `cargo test coverage -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn coverage() {
        ddragon::load_blocking();
        let known = |e: &Entry| e.ids.iter().all(|i| ddragon::item(*i).is_some());
        let step: usize = std::env::var("LUMA_COVER_STEP").ok().and_then(|x| x.parse().ok()).unwrap_or(7);
        let missing = Mutex::new(Vec::new());
        // jeder Modus für sich und mit Pausen, alle nebeneinander
        std::thread::scope(|t| {
            for g in crate::meta::MODES.map(|m| m.0) {
                let missing = &missing;
                t.spawn(move || {
                    let o = fetch_overview(g).unwrap_or_else(|| panic!("no list for {g}"));
                    println!("{g}: {} champions, patch {}, games {}", o.rows.len(), o.version, o.rows.iter().map(|r| r.games as u64).sum::<u64>());
                    for r in o.rows.iter().step_by(step) {
                        std::thread::sleep(Duration::from_millis(PAUSE_MS));
                        let role = r.roles.iter().max_by_key(|x| x.games).map(|x| x.role);
                        let name = ddragon::champion_name(r.champion);
                        let Some(b) = fetch_build(r.champion, g, role) else {
                            missing.lock().unwrap().push(format!("{g} {name}: nothing"));
                            continue;
                        };
                        let core = b.core.iter().filter(|e| known(e)).count();
                        let unknown: Vec<i64> = b.core.iter().chain(&b.boots).chain(&b.items).chain(&b.prism).flat_map(|e| e.ids.clone()).filter(|i| ddragon::item(*i).is_none()).collect();
                        println!("  {name}: core {core}/{} boots {} start {} items {} prism {} runes {} skills {} unknown {unknown:?}", b.core.len(), b.boots.len(), b.start.len(), b.items.len(), b.prism.len(), b.runes.len(), b.skills.len());
                        if core == 0 {
                            missing.lock().unwrap().push(format!("{g} {name}: no usable core"));
                        }
                    }
                });
            }
        });
        let missing = missing.into_inner().unwrap();
        assert!(missing.is_empty(), "{missing:#?}");
    }
}
