//! Der Wächter im Hintergrund: verfolgt den Spielablauf des Clients
//! (eine Phase pro Durchlauf, wie LUMA), nimmt Spiele an, setzt Runen, Zauber
//! und Items und sammelt die Mitspieler samt Statistik.

use crate::builds::{self, ItemDb, ItemPlan, RunePlan};
use crate::champselect;
use crate::ddragon;
use crate::lcu::{ClientApi, Lcu};
use crate::mock::MockClient;
use crate::settings::Settings;
use crate::stats::{self, PlayerStats};
use crate::queue::WorkQueue;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Abfrage-Intervalle (LUMA config: poll_interval_idle 1.0 s, poll_interval_ingame 5.0 s,
/// ohne Verbindung 3 s). Während "Spiel gefunden" öfter, damit die Verzögerung genau ist.
pub const POLL_IDLE: f32 = 1.0;
pub const POLL_INGAME: f32 = 5.0;
pub const POLL_DISCONNECTED: f32 = 3.0;
pub const POLL_READY_CHECK: f32 = 0.25;
pub const POLL_CHAMP_SELECT: f32 = 0.5;
/// In ARAM wird so lange gewartet, bis der Champion feststeht (Tauschen von der Bank).
pub const APPLY_SETTLE: f32 = 1.0;
/// Community-Statistik höchstens alle 30 min neu laden (LUMA community.py).
pub const COMMUNITY_MAX_AGE: Duration = Duration::from_secs(30 * 60);
pub const STATS_WORKERS: usize = 5;

#[derive(Clone, Debug, Default)]
pub struct LiveScore {
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub cs: i64,
    pub level: i64,
    pub items: Vec<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct Slot {
    pub puuid: String,
    pub name: String,
    pub champion: i64,
    pub position: String,
    pub is_me: bool,
    pub hovering: bool,
    pub hidden: bool,
    pub spells: (i64, i64),
    pub live: Option<LiveScore>,
}

#[derive(Clone)]
pub enum StatsState {
    Loading,
    Ready(Arc<PlayerStats>),
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct BuildState {
    pub champion: i64,
    pub group: String,
    pub position: String,
    pub runes: Option<RunePlan>,
    pub items: Option<ItemPlan>,
    pub messages: Vec<(bool, String)>,
    pub applied: bool,
    pub preview: bool,
    /// Nur zur Ansicht: LUMA kam erst im laufenden Spiel dazu (nichts mehr zu setzen).
    pub info_only: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Counters {
    /// Wie oft ein Build-Stil gewählt wurde.
    pub style_changes: u32,
    pub accepted: u32,
    pub rune_pages: u32,
    pub item_builds: u32,
    pub spells: u32,
    pub stats_loaded: u32,
    pub auto_bans: u32,
    pub auto_picks: u32,
    /// Windows-Meldungen ausgelöst (im Demo-Modus nur gezählt, nicht gezeigt).
    pub notices: u32,
    /// Ganze Spiele im Hintergrund ausgewertet und die Spieler-Spiele daraus.
    pub harvested_games: u32,
    pub harvested_samples: u32,
    /// Daten-Sammler: Runden, dabei gelesene Spielverläufe, letzte Runde (ms seit 1970),
    /// wegen Alter entfernte Builds.
    pub crawl_rounds: u32,
    pub crawled_players: u32,
    pub last_crawl_ms: i64,
    pub pruned: u32,
    pub phases: Vec<String>,
}

#[derive(Clone)]
pub struct Shared {
    pub connected: bool,
    pub demo: bool,
    pub phase: String,
    pub phase_since: Instant,
    pub queue_secs: Option<f64>,
    pub game_mode: String,
    pub queue_id: i64,
    pub map_id: i64,
    pub ready_accept_in: Option<f32>,
    pub ready_note: String,
    pub me_puuid: String,
    pub me_name: String,
    pub team: Vec<Slot>,
    pub enemies: Vec<Slot>,
    pub cs_timer: Option<f32>,
    pub game_time: Option<f64>,
    pub build: Option<BuildState>,
    pub stats: HashMap<String, StatsState>,
    pub search: Option<(String, Option<String>, Option<String>)>,
    /// Ganze Spiele (Anzeigetafel) nach Spiel-ID.
    pub games: HashMap<i64, GameState>,
    /// Protokoll, geteilt: die Oberfläche kopiert je Bild nur einen Zeiger.
    pub log: Arc<VecDeque<(Instant, String)>>,
    pub counters: Counters,
    pub item_samples: usize,
    pub league_dir: Option<String>,
    /// Spieler, deren Statistik gerade im Hintergrund neu geladen wird
    /// (die alte bleibt so lange sichtbar).
    pub refreshing: HashSet<String>,
    /// Wann die Statistik eines Spielers zuletzt geladen wurde.
    pub updated: HashMap<String, Instant>,
    /// Wann ein Neuladen zuletzt fertig wurde (für das kurze Häkchen).
    pub refreshed: HashMap<String, Instant>,
    /// Gesammelte Spieldaten (Items, Augmente, Siege je Champion) für
    /// Tier-Liste und Augmente.
    pub db: Arc<Mutex<ItemDb>>,
    /// Spieler (puuid) der eigenen Lobby: wer mit dir zusammen in die Warteschlange ging.
    pub lobby_party: Vec<String>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            connected: false,
            demo: false,
            phase: String::new(),
            phase_since: Instant::now(),
            queue_secs: None,
            game_mode: String::new(),
            queue_id: 0,
            map_id: 0,
            ready_accept_in: None,
            ready_note: String::new(),
            me_puuid: String::new(),
            me_name: String::new(),
            team: Vec::new(),
            enemies: Vec::new(),
            cs_timer: None,
            game_time: None,
            build: None,
            stats: HashMap::new(),
            search: None,
            games: HashMap::new(),
            log: Arc::new(VecDeque::new()),
            counters: Counters::default(),
            item_samples: 0,
            league_dir: None,
            refreshing: HashSet::new(),
            updated: HashMap::new(),
            refreshed: HashMap::new(),
            db: Arc::new(Mutex::new(ItemDb::default())),
            lobby_party: Vec::new(),
        }
    }
}

impl Shared {
    pub fn push_log(&mut self, msg: impl Into<String>) {
        let log = Arc::make_mut(&mut self.log);
        log.push_front((Instant::now(), msg.into()));
        log.truncate(400);
    }
    /// Laden beginnt: vorhandene Statistik bleibt stehen und wird nur als
    /// „wird aktualisiert“ markiert; sonst erscheint der Ladezustand.
    pub fn mark_loading(&mut self, puuid: &str) {
        if matches!(self.stats.get(puuid), Some(StatsState::Ready(_))) {
            self.refreshing.insert(puuid.to_string());
        } else {
            self.stats.insert(puuid.to_string(), StatsState::Loading);
        }
    }
    pub fn stats_of(&self, puuid: &str) -> Option<&StatsState> {
        self.stats.get(puuid)
    }
}

#[derive(Clone, Debug)]
pub enum GameState {
    Loading,
    /// Geteilt (Arc), damit die Oberfläche es pro Bild nicht kopieren muss.
    Ready(Arc<stats::GameDetail>),
    Failed,
}

pub enum Cmd {
    Settings(Settings),
    ApplyBuild,
    /// Build-Stil für einen Champion wählen (`None` = Standard); ist der Build schon gesetzt,
    /// werden die Items im neuen Stil neu geschrieben.
    BuildStyle { champ: i64, style: Option<String> },
    LoadStats { puuid: String, name: String, force: bool },
    Search(String),
    /// Suchergebnis verwerfen (Suchseite zurück zur Startansicht).
    ClearSearch,
    /// Profil eines Spielers öffnen, den man schon kennt (z.B. aus einer Anzeigetafel).
    OpenPlayer { puuid: String, name: String },
    /// Ganzes Spiel mit allen zehn Spielern laden.
    LoadGame(i64),
    /// Mehrere ganze Spiele nacheinander laden (Profilseite).
    LoadGames(Vec<i64>),
}

type Api = Arc<dyn ClientApi>;

struct Job {
    puuid: String,
    name: String,
    /// Ganzes Profil (mehr Spiele): eigenes Konto und gesuchte Spieler.
    deep: bool,
}

/// So viele Spiele lädt die Profilseite (eigenes Konto, Suche) – in Blöcken zu 20.
pub const PROFILE_GAMES: u32 = 40;
/// So viele ganze Spiele (alle zehn Spieler) lädt die Profilseite nach, für
/// Kill-Beteiligung und "Zuletzt zusammen gespielt".
pub const PROFILE_DETAIL_GAMES: usize = 20;

/// So lange wartet das automatische Setzen höchstens auf den Build von OP.GG.
const WEB_WAIT: Duration = Duration::from_secs(5);

/// Rolle aus der Championauswahl (TOP … UTILITY) als Zahl wie in `BuildSample::p`.
fn role_of(position: &str) -> Option<u8> {
    ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"].iter().position(|p| *p == position).map(|i| i as u8)
}

pub struct Monitor {
    shared: Arc<Mutex<Shared>>,
    api: Arc<RwLock<Api>>,
    settings: Settings,
    speed: f64,
    db: Arc<Mutex<ItemDb>>,
    jobs: Arc<WorkQueue<Job>>,
    /// Ganze Spiele, die für die Augment-/Item-Statistik nachgeladen werden.
    harvest: Arc<Harvest>,
    // Zustand je Phase
    last_phase: Option<String>,
    ready_since: Option<Instant>,
    accepted_this_check: bool,
    pending_apply: Option<(i64, String, Instant)>,
    applied_for: Option<(i64, String)>,
    preview_for: Option<(i64, String)>,
    roster_sig: Vec<(String, i64)>,
    roster_at: Option<Instant>,
    last_live: Option<Instant>,
    community_at: Option<Instant>,
    own_collected: bool,
    me_loaded: bool,
    requested: HashSet<String>,
    /// Spieler, deren ganzes Profil gezeigt wird (mehr Spiele laden).
    deep: HashSet<String>,
    items_missing: bool,
    /// Stand von OP.GG, mit dem der gezeigte Build zuletzt berechnet wurde.
    web_gen: usize,
    /// Auto-Pick/Ban: je Aktion der vorgemerkte Champion (−1 = selbst gewählt) und seit wann.
    cs_hovered: HashMap<i64, (i64, Instant)>,
    cs_locked: HashSet<i64>,
    /// Selbstprüfung: schon notierte Aktionen (Vormerken bestätigt, Festlegen fehlgeschlagen)
    cs_noted: HashSet<(i64, u8)>,
    /// Selbstprüfung: Ranglisten-Auswahl dieses Spiels schon notiert
    ranked_noted: bool,
}

impl Monitor {
    pub fn new(shared: Arc<Mutex<Shared>>, settings: Settings, speed: f64, start_in_game: bool) -> Self {
        let api: Api = if settings.demo {
            if start_in_game { Arc::new(MockClient::starting_in_game(speed)) } else { Arc::new(MockClient::new(speed)) }
        } else {
            Arc::new(Lcu::new(&settings.lockfile_path))
        };
        let db = {
            let mut s = shared.lock().unwrap();
            s.demo = settings.demo;
            s.db.clone()
        };
        Self {
            shared,
            api: Arc::new(RwLock::new(api)),
            settings,
            speed,
            db,
            jobs: Arc::new(WorkQueue::default()),
            harvest: Arc::new(Harvest::default()),
            last_phase: None,
            ready_since: None,
            accepted_this_check: false,
            pending_apply: None,
            applied_for: None,
            preview_for: None,
            roster_sig: Vec::new(),
            roster_at: None,
            last_live: None,
            community_at: None,
            own_collected: false,
            me_loaded: false,
            requested: HashSet::new(),
            deep: HashSet::new(),
            items_missing: false,
            web_gen: 0,
            cs_hovered: HashMap::new(),
            cs_locked: HashSet::new(),
            cs_noted: HashSet::new(),
            ranked_noted: false,
        }
    }

    pub fn api(&self) -> Api {
        self.api.read().unwrap().clone()
    }

    fn log(&self, msg: impl Into<String>) {
        self.shared.lock().unwrap().push_log(msg);
    }

    /// Startet den Wächter und die Statistik-Helfer im Hintergrund.
    pub fn spawn(mut self, rx: Receiver<Cmd>, repaint: impl Fn() + Send + Sync + 'static) {
        let repaint = Arc::new(repaint);
        let demo = self.settings.demo;
        {
            let (h, api, db, shared) = (self.harvest.clone(), self.api.clone(), self.db.clone(), self.shared.clone());
            std::thread::spawn(move || harvest_worker(h, api, db, shared, demo));
        }
        {
            let (h, api, db, shared) = (self.harvest.clone(), self.api.clone(), self.db.clone(), self.shared.clone());
            std::thread::spawn(move || crawl_worker(h, api, db, shared, demo));
        }
        {
            let db = self.db.clone();
            let shared = self.shared.clone();
            std::thread::spawn(move || {
                let mut loaded = ItemDb::load();
                loaded.ephemeral = demo;
                let n = loaded.samples.len();
                *db.lock().unwrap() = loaded;
                shared.lock().unwrap().item_samples = n;
            });
        }
        for _ in 0..STATS_WORKERS {
            let (jobs, api, shared, db, r, games, h) =
                (self.jobs.clone(), self.api.clone(), self.shared.clone(), self.db.clone(), repaint.clone(), self.settings.stats_games, self.harvest.clone());
            std::thread::spawn(move || stats_worker(jobs, api, shared, db, games, r, h));
        }
        std::thread::spawn(move || loop {
            let interval = self.tick();
            repaint();
            let wait = Duration::from_secs_f32((interval / self.speed as f32).max(0.02));
            match rx.recv_timeout(wait) {
                Ok(cmd) => {
                    self.handle(cmd);
                    while let Ok(c) = rx.try_recv() {
                        self.handle(c);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        });
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Settings(s) => {
                let demo_changed = s.demo != self.settings.demo;
                self.settings = s;
                if demo_changed {
                    self.switch_api();
                }
            }
            Cmd::ApplyBuild => {
                let b = self.shared.lock().unwrap().build.clone();
                if let Some(b) = b {
                    self.apply_build(b.champion, &b.position, &b.group, true);
                }
            }
            Cmd::BuildStyle { champ, style } => self.set_build_style(champ, style),
            Cmd::LoadStats { puuid, name, force } => {
                if force {
                    self.requested.remove(&puuid);
                }
                self.request_stats(&puuid, &name);
            }
            Cmd::ClearSearch => {
                self.shared.lock().unwrap().search = None;
            }
            Cmd::Search(riot_id) => {
                let riot_id = riot_id.trim().to_string();
                self.shared.lock().unwrap().search = Some((riot_id.clone(), None, None));
                let api = self.api();
                let shared = self.shared.clone();
                let jobs = self.jobs.clone();
                std::thread::spawn(move || {
                    let res = stats::lookup_riot_id(api.as_ref(), &riot_id);
                    let mut s = shared.lock().unwrap();
                    match res {
                        Some(p) => {
                            s.search = Some((riot_id.clone(), Some(p.clone()), None));
                            s.mark_loading(&p);
                            jobs.push(Job { puuid: p, name: riot_id, deep: true });
                        }
                        None => s.search = Some((riot_id, None, Some("Spieler nicht gefunden (Client verbunden? Name#TAG richtig?)".into()))),
                    }
                });
            }
            Cmd::OpenPlayer { puuid, name } => {
                self.shared.lock().unwrap().search = Some((name.clone(), Some(puuid.clone()), None));
                // schon flach geladen (z.B. als Mitspieler)? dann fürs Profil tiefer laden
                if self.deep.insert(puuid.clone()) {
                    self.requested.remove(&puuid);
                }
                self.request_stats(&puuid, &name);
            }
            Cmd::LoadGame(id) => {
                {
                    let mut s = self.shared.lock().unwrap();
                    if matches!(s.games.get(&id), Some(GameState::Loading) | Some(GameState::Ready(_))) {
                        return;
                    }
                    s.games.insert(id, GameState::Loading);
                }
                let api = self.api();
                let shared = self.shared.clone();
                let db = self.db.clone();
                std::thread::spawn(move || {
                    let res = stats::fetch_game(api.as_ref(), id);
                    if let Some(d) = &res {
                        let mut db = db.lock().unwrap();
                        db.add_detail(d);
                        db.save();
                    }
                    let mut s = shared.lock().unwrap();
                    s.games.insert(id, res.map(|d| GameState::Ready(Arc::new(d))).unwrap_or(GameState::Failed));
                });
            }
            Cmd::LoadGames(ids) => {
                let todo: Vec<i64> = {
                    let mut s = self.shared.lock().unwrap();
                    let todo: Vec<i64> = ids.into_iter().filter(|id| !s.games.contains_key(id)).collect();
                    for id in &todo {
                        s.games.insert(*id, GameState::Loading);
                    }
                    todo
                };
                if todo.is_empty() {
                    return;
                }
                let api = self.api();
                let shared = self.shared.clone();
                let db = self.db.clone();
                // nacheinander, damit der Client nicht mit 20 Anfragen auf einmal belastet wird
                std::thread::spawn(move || {
                    for id in todo {
                        let res = stats::fetch_game(api.as_ref(), id);
                        if let Some(d) = &res {
                            db.lock().unwrap().add_detail(d);
                        }
                        shared.lock().unwrap().games.insert(id, res.map(|d| GameState::Ready(Arc::new(d))).unwrap_or(GameState::Failed));
                    }
                    db.lock().unwrap().save();
                });
            }
        }
    }

    fn switch_api(&mut self) {
        let api: Api = if self.settings.demo { Arc::new(MockClient::new(self.speed)) } else { Arc::new(Lcu::new(&self.settings.lockfile_path)) };
        *self.api.write().unwrap() = api;
        self.last_phase = None;
        self.me_loaded = false;
        self.own_collected = false;
        self.requested.clear();
        self.applied_for = None;
        self.preview_for = None;
        self.roster_sig.clear();
        let mut s = self.shared.lock().unwrap();
        let log = std::mem::take(&mut s.log);
        let counters = std::mem::take(&mut s.counters);
        let samples = s.item_samples;
        let db = s.db.clone();
        *s = Shared { demo: self.settings.demo, log, counters, item_samples: samples, db, ..Default::default() };
        s.push_log(if self.settings.demo { "Demo-Modus gestartet (simulierter Client)." } else { "Demo-Modus beendet – suche den League-Client." });
    }

    // ------------------------------------------------------------------
    fn tick(&mut self) -> f32 {
        let api = self.api();
        let phase = api.get("/lol-gameflow/v1/gameflow-phase").and_then(|v| v.as_str().map(String::from));
        let Some(phase) = phase else {
            let was = self.shared.lock().unwrap().connected;
            if was || self.last_phase.is_some() {
                self.log("Keine Verbindung zum League-Client.");
            }
            {
                let mut s = self.shared.lock().unwrap();
                s.connected = false;
                s.phase.clear();
            }
            self.last_phase = None;
            self.me_loaded = false;
            return POLL_DISCONNECTED;
        };
        {
            let mut s = self.shared.lock().unwrap();
            if !s.connected {
                s.connected = true;
                s.league_dir = api.league_dir().map(|d| d.display().to_string());
                s.push_log("Mit League-Client verbunden.");
            }
        }
        if !self.me_loaded {
            self.me_loaded = true;
            if let Some(me) = api.get("/lol-summoner/v1/current-summoner") {
                let puuid = me["puuid"].as_str().unwrap_or("").to_string();
                let gn = me["gameName"].as_str().or(me["displayName"].as_str()).unwrap_or("").to_string();
                let tl = me["tagLine"].as_str().unwrap_or("");
                let name = if tl.is_empty() { gn } else { format!("{gn}#{tl}") };
                {
                    let mut s = self.shared.lock().unwrap();
                    s.me_puuid = puuid.clone();
                    s.me_name = name.clone();
                }
                if !puuid.is_empty() {
                    self.request_stats(&puuid, &name);
                }
            } else {
                self.me_loaded = false;
            }
        }
        self.maybe_community();

        if self.last_phase.as_deref() != Some(phase.as_str()) {
            self.on_phase_enter(&api, &phase);
            self.last_phase = Some(phase.clone());
        }
        match phase.as_str() {
            "Matchmaking" => {
                let secs = api.get("/lol-matchmaking/v1/search").and_then(|v| v["timeInQueue"].as_f64());
                self.shared.lock().unwrap().queue_secs = secs;
                POLL_IDLE
            }
            "ReadyCheck" => {
                self.handle_ready_check(&api);
                POLL_READY_CHECK
            }
            "ChampSelect" => {
                self.update_champ_select(&api);
                POLL_CHAMP_SELECT
            }
            "GameStart" | "InProgress" | "Reconnect" => {
                self.update_game(&api);
                if phase == "InProgress" { POLL_INGAME.min(2.0) } else { POLL_IDLE }
            }
            "EndOfGame" | "PreEndOfGame" | "WaitingForStats" => {
                if !self.own_collected {
                    self.own_collected = true;
                    let me = self.shared.lock().unwrap().me_puuid.clone();
                    if !me.is_empty() {
                        let name = self.shared.lock().unwrap().me_name.clone();
                        self.requested.remove(&me);
                        self.request_stats(&me, &name);
                    }
                }
                POLL_IDLE
            }
            _ => POLL_IDLE,
        }
    }

    fn on_phase_enter(&mut self, api: &Api, phase: &str) {
        let prev = self.last_phase.clone().unwrap_or_else(|| "–".into());
        let mut mode = String::new();
        let mut queue = 0;
        let mut map = 0;
        if matches!(phase, "Lobby" | "Matchmaking" | "ReadyCheck" | "ChampSelect" | "GameStart" | "InProgress" | "Reconnect") {
            if let Some(sess) = api.get("/lol-gameflow/v1/session") {
                mode = sess["gameData"]["queue"]["gameMode"].as_str().or(sess["map"]["gameMode"].as_str()).unwrap_or("").to_uppercase();
                queue = sess["gameData"]["queue"]["id"].as_i64().unwrap_or(0);
                map = sess["gameData"]["queue"]["mapId"].as_i64().or(sess["map"]["id"].as_i64()).unwrap_or(0);
            }
        }
        // Eigene Lobby: wer mit dir zusammen spielt (Party fürs eigene Team)
        let lobby: Option<Vec<String>> = if matches!(phase, "Matchmaking" | "ReadyCheck" | "ChampSelect" | "GameStart" | "InProgress" | "Reconnect") {
            api.get("/lol-lobby/v2/lobby").and_then(|v| v["members"].as_array().map(|m| m.iter().filter_map(|x| x["puuid"].as_str().filter(|p| !p.is_empty()).map(String::from)).collect()))
        } else {
            None
        };
        let mut s = self.shared.lock().unwrap();
        match lobby {
            Some(l) if !l.is_empty() => s.lobby_party = l,
            _ if phase == "None" || phase == "Lobby" => s.lobby_party.clear(),
            _ => {}
        }
        s.push_log(format!("Phase: {} → {}", phase_label(&prev), phase_label(phase)));
        s.phase = phase.to_string();
        s.phase_since = Instant::now();
        s.counters.phases.push(phase.to_string());
        if s.counters.phases.len() > 64 {
            s.counters.phases.remove(0);
        }
        if !mode.is_empty() {
            s.game_mode = mode;
            s.queue_id = queue;
            s.map_id = map;
        }
        if phase != "Matchmaking" {
            s.queue_secs = None;
        }
        if phase != "ReadyCheck" {
            s.ready_accept_in = None;
            s.ready_note.clear();
            self.ready_since = None;
            self.accepted_this_check = false;
        }
        if phase == "ReadyCheck" {
            let body = if self.settings.auto_accept { "LUMA nimmt es gleich automatisch an." } else { "Jetzt im League-Client annehmen!" };
            drop(s);
            self.desktop_notify("Spiel gefunden!", body, true);
            s = self.shared.lock().unwrap();
        }
        if phase == "ChampSelect" {
            s.team.clear();
            s.enemies.clear();
            s.build = None;
            self.pending_apply = None;
            self.applied_for = None;
            self.preview_for = None;
            self.roster_sig.clear();
            self.cs_hovered.clear();
            self.cs_locked.clear();
            self.cs_noted.clear();
            self.ranked_noted = false;
        }
        if matches!(phase, "Lobby" | "Matchmaking" | "None") {
            s.team.clear();
            s.enemies.clear();
            s.game_time = None;
            self.own_collected = false;
        }
        if phase == "GameStart" || phase == "InProgress" {
            self.roster_sig.clear();
        }
    }

    // ------------------------------------------------------------------
    fn handle_ready_check(&mut self, api: &Api) {
        if !self.settings.auto_accept {
            self.shared.lock().unwrap().ready_note = "Auto-Accept ist aus – bitte selbst annehmen.".into();
            return;
        }
        if self.accepted_this_check {
            return;
        }
        let since = *self.ready_since.get_or_insert_with(Instant::now);
        let remaining = self.settings.accept_delay - since.elapsed().as_secs_f32() * self.speed as f32;
        if remaining > 0.0 {
            let mut s = self.shared.lock().unwrap();
            s.ready_accept_in = Some(remaining);
            s.ready_note = format!("Wird in {remaining:.1} s angenommen …");
            return;
        }
        let Some(ready) = api.get("/lol-matchmaking/v1/ready-check") else { return };
        if ready["state"].as_str() != Some("InProgress") {
            return;
        }
        let response = ready["playerResponse"].as_str().unwrap_or("None");
        if response != "None" {
            // Bereits angenommen oder selbst abgelehnt -> nie überstimmen (LUMA)
            self.accepted_this_check = true;
            let mut s = self.shared.lock().unwrap();
            if response == "Declined" {
                s.ready_note = "Du hast abgelehnt – kein Auto-Accept.".into();
                s.push_log("Spiel wurde selbst abgelehnt – kein Auto-Accept.");
            } else {
                s.ready_note = "Angenommen.".into();
            }
            return;
        }
        match api.send("POST", "/lol-matchmaking/v1/ready-check/accept", None) {
            Some((code, _)) if (200..300).contains(&code) => {
                self.accepted_this_check = true;
                let mut s = self.shared.lock().unwrap();
                s.ready_accept_in = None;
                s.ready_note = "Spiel automatisch angenommen ✓".into();
                s.counters.accepted += 1;
                s.push_log("Spiel automatisch angenommen.");
            }
            _ => self.log("Annehmen fehlgeschlagen – neuer Versuch …"),
        }
    }

    // ------------------------------------------------------------------
    fn update_champ_select(&mut self, api: &Api) {
        let Some(sess) = api.get("/lol-champ-select/v1/session") else { return };
        self.auto_pick_ban(api, &sess);
        let local = sess["localPlayerCellId"].as_i64().unwrap_or(-1);
        let actions: Vec<&Value> = sess["actions"].as_array().map(|g| g.iter().flat_map(|x| x.as_array().into_iter().flatten()).collect()).unwrap_or_default();
        let me_puuid = self.shared.lock().unwrap().me_puuid.clone();
        let mut team = Vec::new();
        let mut my_champ = 0;
        let mut my_pos = String::new();
        let mut locked = false;
        let mut hovering = false;
        for p in sess["myTeam"].as_array().cloned().unwrap_or_default() {
            let cell = p["cellId"].as_i64().unwrap_or(-2);
            let champ = p["championId"].as_i64().unwrap_or(0);
            let intent = p["championPickIntent"].as_i64().unwrap_or(0);
            let puuid = p["puuid"].as_str().unwrap_or("").to_string();
            let is_me = cell == local || (!me_puuid.is_empty() && puuid == me_puuid);
            let name = riot_name(&p);
            let hidden = name.is_empty() && !is_me;
            let slot = Slot {
                puuid: puuid.clone(),
                name: if is_me && name.is_empty() { self.shared.lock().unwrap().me_name.clone() } else if hidden { "Verborgen".into() } else { name },
                champion: if champ > 0 { champ } else { intent },
                position: p["assignedPosition"].as_str().unwrap_or("").to_uppercase(),
                is_me,
                hovering: champ == 0 && intent > 0,
                hidden,
                spells: (p["spell1Id"].as_i64().unwrap_or(0), p["spell2Id"].as_i64().unwrap_or(0)),
                live: None,
            };
            if is_me {
                my_pos = slot.position.clone();
                if champ > 0 {
                    my_champ = champ;
                    // Gelockt, wenn die eigene Pick-Aktion abgeschlossen ist – oder es
                    // (wie in ARAM) gar keine Pick-Aktion gibt.
                    let my_picks: Vec<&&Value> = actions.iter().filter(|a| a["actorCellId"].as_i64() == Some(local) && a["type"].as_str() == Some("pick")).collect();
                    locked = my_picks.is_empty() || my_picks.iter().any(|a| a["completed"].as_bool() == Some(true));
                } else if intent > 0 {
                    my_champ = intent;
                    hovering = true;
                }
            }
            team.push(slot);
        }
        let enemies: Vec<Slot> = sess["theirTeam"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|p| Slot {
                puuid: p["puuid"].as_str().unwrap_or("").to_string(),
                name: { let n = riot_name(p); if n.is_empty() { "Gegner".into() } else { n } },
                champion: p["championId"].as_i64().unwrap_or(0),
                position: p["assignedPosition"].as_str().unwrap_or("").to_uppercase(),
                hidden: riot_name(p).is_empty(),
                ..Default::default()
            })
            .collect();
        // Selbstprüfung: liefert die Ranglisten-Auswahl die puuid der Mitspieler?
        let queue = self.shared.lock().unwrap().queue_id;
        if !self.ranked_noted && matches!(queue, 420 | 440) && team.len() >= 5 {
            self.ranked_noted = true;
            let others: Vec<&Slot> = team.iter().filter(|s| !s.is_me).collect();
            let with_id = others.iter().filter(|s| !s.puuid.is_empty()).count();
            let named = others.iter().filter(|s| !s.hidden).count();
            crate::checks::record("ranked_puuids", true, &format!("Warteschlange {queue}: {with_id} von {} Mitspielern mit puuid, {named} mit Namen", others.len()));
        }
        let timer = sess["timer"]["adjustedTimeLeftInPhase"].as_f64().map(|ms| (ms / 1000.0) as f32);
        let to_load: Vec<(String, String)> = team.iter().chain(enemies.iter()).filter(|s| !s.puuid.is_empty()).map(|s| (s.puuid.clone(), s.name.clone())).collect();
        {
            let mut s = self.shared.lock().unwrap();
            s.team = team;
            s.enemies = enemies;
            s.cs_timer = timer;
        }
        if self.settings.auto_player_stats {
            for (p, n) in to_load {
                self.request_stats(&p, &n);
            }
        }
        if my_champ == 0 {
            return;
        }
        let group = { let s = self.shared.lock().unwrap(); builds::mode_group(s.queue_id, &s.game_mode).to_string() };
        let key = (my_champ, my_pos.clone());
        // Vorschau (auch beim Hovern)
        if self.preview_for.as_ref() != Some(&key) {
            self.preview_for = Some(key.clone());
            let st = self.plan_build(api, my_champ, &my_pos, &group);
            let mut s = self.shared.lock().unwrap();
            let mut st = st;
            st.preview = hovering || !locked;
            s.build = Some(st);
        }
        self.refresh_from_web();
        // Fehlten beim Setzen noch Item-Daten (z. B. weil die Mitspieler-Statistik
        // noch lud), den Item-Build nachreichen, sobald Daten da sind.
        if locked && self.applied_for.as_ref() == Some(&key) && self.items_missing && (self.settings.auto_items) {
            let plan = self.recommend_for(my_champ, &group, &my_pos);
            if !plan.is_empty() {
                self.items_missing = false;
                let res = builds::apply_items(api.as_ref(), &plan, &self.settings.item_method);
                let mut s = self.shared.lock().unwrap();
                let msg = match &res {
                    Ok(m) => {
                        s.counters.item_builds += 1;
                        (true, format!("{m} (nachgereicht)"))
                    }
                    Err(e) => (false, e.clone()),
                };
                s.push_log(if msg.0 { format!("✓ {}", msg.1) } else { format!("✗ {}", msg.1) });
                if let Some(b) = s.build.as_mut() {
                    b.messages.retain(|(ok, _)| *ok);
                    b.messages.push(msg);
                    b.items = Some(plan);
                }
            }
            return;
        }
        if !locked || self.applied_for.as_ref() == Some(&key) {
            return;
        }
        // Erst setzen, wenn der Champion kurz stabil ist (ARAM: Tauschen).
        match &self.pending_apply {
            Some((c, p, since)) if *c == my_champ && *p == my_pos => {
                // lädt OP.GG den Build gerade noch, kurz darauf warten
                let loading = since.elapsed() < WEB_WAIT && crate::webbuilds::pending(my_champ, &group, role_of(&my_pos));
                if !loading && since.elapsed().as_secs_f32() * self.speed as f32 >= APPLY_SETTLE {
                    self.pending_apply = None;
                    self.apply_build(my_champ, &my_pos, &group, false);
                }
            }
            _ => self.pending_apply = Some((my_champ, my_pos, Instant::now())),
        }
    }

    /// Auto-Ban und Auto-Pick (siehe champselect.rs).
    fn auto_pick_ban(&mut self, api: &Api, sess: &Value) {
        if !(self.settings.auto_pick || self.settings.auto_ban) {
            return;
        }
        let Some(a) = champselect::my_action(sess) else { return };
        let is_ban = a["type"].as_str() == Some("ban");
        let ids = champselect::id_list(api.get(if is_ban { "/lol-champ-select/v1/bannable-champion-ids" } else { "/lol-champ-select/v1/pickable-champion-ids" }));
        let (pickable, bannable) = if is_ban { (Vec::new(), ids) } else { (ids, Vec::new()) };
        let Some(d) = champselect::decide(sess, &self.settings, &pickable, &bannable) else { return };
        if self.cs_locked.contains(&d.action_id) {
            return;
        }
        let what = if is_ban { "Bann" } else { "Pick" };
        let name = ddragon::champion_name(d.champion);
        match self.cs_hovered.get(&d.action_id).copied() {
            // Du hast selbst schon etwas gewählt: nichts anfassen.
            Some((-1, _)) => {}
            None if d.current > 0 => {
                self.cs_hovered.insert(d.action_id, (-1, Instant::now()));
            }
            None => {
                if champselect::hover(api.as_ref(), &d) {
                    self.cs_hovered.insert(d.action_id, (d.champion, Instant::now()));
                    let mut s = self.shared.lock().unwrap();
                    s.push_log(format!("Auto-{what}: {name} vorgemerkt"));
                } else if self.cs_noted.insert((d.action_id, 0)) {
                    crate::checks::record("cs_hover", false, &format!("{what}: Vormerken (PATCH) vom Client abgelehnt"));
                }
            }
            Some((ours, since)) => {
                if ours > 0 && d.current == ours && self.cs_noted.insert((d.action_id, 1)) {
                    crate::checks::record("cs_hover", true, &format!("{what}: der Client zeigt den vorgemerkten Champion, die Aktion ist noch offen"));
                }
                if d.current != ours {
                    // Du hast umentschieden – ab jetzt deine Wahl.
                    self.cs_hovered.insert(d.action_id, (-1, Instant::now()));
                    return;
                }
                if ours != d.champion {
                    // Unser Champion ist inzwischen weg (gebannt/gewählt): nächster.
                    if champselect::hover(api.as_ref(), &d) {
                        self.cs_hovered.insert(d.action_id, (d.champion, Instant::now()));
                        self.shared.lock().unwrap().push_log(format!("Auto-{what}: {name} vorgemerkt (vorheriger nicht mehr frei)"));
                    }
                    return;
                }
                let lock = is_ban || self.settings.pick_lock;
                let due = lock && since.elapsed().as_secs_f32() * self.speed as f32 >= self.settings.pick_lock_delay.max(0.0);
                let locked_now = due && champselect::lock(api.as_ref(), d.action_id);
                if due && !locked_now && self.cs_noted.insert((d.action_id, 2)) {
                    crate::checks::record(if is_ban { "auto_ban" } else { "auto_pick" }, false, "Festlegen (POST complete) vom Client abgelehnt");
                }
                if locked_now {
                    crate::checks::record(if is_ban { "auto_ban" } else { "auto_pick" }, true, "vorgemerkt, dann vom Client festgelegt");
                    self.cs_locked.insert(d.action_id);
                    let mut s = self.shared.lock().unwrap();
                    if is_ban {
                        s.counters.auto_bans += 1;
                    } else {
                        s.counters.auto_picks += 1;
                    }
                    s.push_log(format!("✓ Auto-{what}: {name} {}", if is_ban { "gebannt" } else { "festgelegt" }));
                }
            }
        }
    }

    fn plan_build(&self, api: &Api, champ: i64, position: &str, group: &str) -> BuildState {
        let map = { let m = self.shared.lock().unwrap().map_id; if m > 0 { m } else { builds::map_for_group(group) } };
        let runes = builds::recommended_runes(api.as_ref(), champ, position, map);
        let items = Some(self.recommend_for(champ, group, position)).filter(|p| !p.is_empty());
        BuildState { champion: champ, group: group.to_string(), position: position.to_string(), runes, items, ..Default::default() }
    }

    /// Item-Empfehlung im gewählten Stil des Champions (sonst Standard).
    fn recommend_for(&self, champ: i64, group: &str, position: &str) -> ItemPlan {
        let want = self.settings.build_styles.get(&champ.to_string()).and_then(|k| builds::BuildStyle::from_key(k));
        self.db.lock().unwrap().recommend_role(champ, group, role_of(position), want)
    }

    /// Neue Antwort von OP.GG: den gezeigten Build neu berechnen. War er in der Championauswahl
    /// schon gesetzt und ist jetzt ein anderer, die Items neu schreiben.
    fn refresh_from_web(&mut self) {
        let gen = crate::webbuilds::generation();
        if gen == self.web_gen {
            return;
        }
        self.web_gen = gen;
        let Some(b) = self.shared.lock().unwrap().build.clone() else { return };
        let plan = self.recommend_for(b.champion, &b.group, &b.position);
        let items = |p: &ItemPlan| -> Vec<i64> { p.core.iter().chain(&p.boots).chain(&p.situational).map(|x| x.id).collect() };
        if plan.is_empty() || b.items.as_ref().is_some_and(|old| items(old) == items(&plan) && old.source == plan.source) {
            return;
        }
        let mut msg = None;
        let rewrite = b.applied && !b.info_only && self.settings.auto_items && self.last_phase.as_deref() == Some("ChampSelect");
        if rewrite && b.items.as_ref().is_none_or(|old| items(old) != items(&plan)) {
            let api = self.api();
            msg = Some(match builds::apply_items(api.as_ref(), &plan, &self.settings.item_method) {
                Ok(m) => (true, format!("{m} (nachgereicht)")),
                Err(e) => (false, e),
            });
            self.items_missing = false;
        }
        let mut s = self.shared.lock().unwrap();
        if let Some((ok, m)) = &msg {
            if *ok {
                s.counters.item_builds += 1;
            }
            s.push_log(if *ok { format!("✓ {m}") } else { format!("✗ {m}") });
        }
        if let Some(bb) = s.build.as_mut().filter(|bb| bb.champion == b.champion) {
            bb.items = Some(plan);
            if let Some(m) = msg {
                bb.messages.push(m);
            }
        }
    }

    /// Stil wählen: Empfehlung neu berechnen; war der Build schon gesetzt, die Items neu schreiben.
    fn set_build_style(&mut self, champ: i64, style: Option<String>) {
        match style {
            Some(k) => self.settings.build_styles.insert(champ.to_string(), k),
            None => self.settings.build_styles.remove(&champ.to_string()),
        };
        let Some(b) = self.shared.lock().unwrap().build.clone().filter(|b| b.champion == champ) else { return };
        let plan = Some(self.recommend_for(champ, &b.group, &b.position)).filter(|p| !p.is_empty());
        let mut msg = None;
        if b.applied && !b.info_only {
            if let Some(p) = &plan {
                let api = self.api();
                let label = p.style.map(|s| s.label()).unwrap_or("Standard");
                msg = Some(match builds::apply_items(api.as_ref(), p, &self.settings.item_method) {
                    Ok(m) => (true, format!("{m} (Stil {label})")),
                    Err(e) => (false, e),
                });
            }
        }
        let mut s = self.shared.lock().unwrap();
        s.counters.style_changes += 1;
        if let Some((ok, m)) = &msg {
            if *ok {
                s.counters.item_builds += 1;
            }
            s.push_log(if *ok { format!("✓ {m}") } else { format!("✗ {m}") });
        }
        if let Some(bb) = s.build.as_mut().filter(|bb| bb.champion == champ) {
            bb.items = plan;
            if let Some(m) = msg {
                bb.messages.retain(|(ok, _)| *ok);
                bb.messages.push(m);
            }
        }
    }

    fn apply_build(&mut self, champ: i64, position: &str, group: &str, manual: bool) {
        let api = self.api();
        let mut st = self.plan_build(&api, champ, position, group);
        self.items_missing = false;
        let name = ddragon::champion_name(champ);
        let mut msgs: Vec<(bool, String)> = Vec::new();
        let in_cs = self.last_phase.as_deref() == Some("ChampSelect");
        if self.settings.auto_runes || manual {
            match &st.runes {
                Some(plan) => match builds::apply_runes(api.as_ref(), plan, &name, self.settings.rune_overwrite_current) {
                    Ok(m) => {
                        msgs.push((true, m));
                        self.shared.lock().unwrap().counters.rune_pages += 1;
                    }
                    Err(e) => msgs.push((false, e)),
                },
                None => msgs.push((false, "Keine Runen-Empfehlung vom Client erhalten.".into())),
            }
        }
        if (self.settings.auto_spells || manual) && in_cs {
            if let Some(sp) = st.runes.as_ref().and_then(|r| r.spells) {
                match builds::apply_spells(api.as_ref(), sp, &self.settings.flash_key) {
                    Ok(m) => {
                        msgs.push((true, m));
                        self.shared.lock().unwrap().counters.spells += 1;
                    }
                    Err(e) => msgs.push((false, e)),
                }
            }
        }
        if self.settings.auto_items || manual {
            match &st.items {
                Some(plan) => match builds::apply_items(api.as_ref(), plan, &self.settings.item_method) {
                    Ok(m) => {
                        msgs.push((true, m));
                        self.shared.lock().unwrap().counters.item_builds += 1;
                    }
                    Err(e) => msgs.push((false, e)),
                },
                None => {
                    self.items_missing = true;
                    msgs.push((false, format!("Noch keine Item-Daten für {name} – das Spiel zeigt seine eigene Empfehlung.")))
                }
            }
        }
        st.messages = msgs.clone();
        st.applied = true;
        self.applied_for = Some((champ, position.to_string()));
        let mut s = self.shared.lock().unwrap();
        for (ok, m) in &msgs {
            s.push_log(if *ok { format!("✓ {m}") } else { format!("✗ {m}") });
        }
        s.build = Some(st);
        drop(s);
        let done = msgs.iter().filter(|m| m.0).count();
        if done > 0 {
            let failed = msgs.len() - done;
            let body = if failed == 0 { crate::i18n::tr(format!("Runen, Zauber & Items für {name} sind gesetzt.")) } else { crate::i18n::tr(format!("{done} gesetzt, {failed} nicht – Details in LUMA.")) };
            self.desktop_notify("Build gesetzt ✓", &body, false);
        }
    }

    /// Windows-Meldung mit Ton – nur wenn eingeschaltet und das LUMA-Fenster nicht vorne ist.
    /// Im Demo-Modus (und im Selbsttest) wird sie nur gezählt.
    fn desktop_notify(&self, title: &str, body: &str, urgent: bool) {
        if !self.settings.notify_desktop || crate::ui::WINDOW_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        self.shared.lock().unwrap().counters.notices += 1;
        if self.settings.demo {
            return;
        }
        crate::notify::show_async(crate::i18n::tr(title), crate::i18n::tr(body), urgent);
    }

    /// Im Spiel ohne Build (LUMA erst nach der Championauswahl geöffnet): die Empfehlung
    /// für den eigenen Champion trotzdem zeigen, damit die Übersicht oben steht.
    fn ensure_game_build(&mut self, api: &Api) {
        let (mine, has, group) = {
            let s = self.shared.lock().unwrap();
            let mine = s.team.iter().find(|t| t.is_me).map(|t| (t.champion, t.position.clone())).filter(|m| m.0 > 0);
            (mine, s.build.as_ref().map(|b| b.champion), builds::mode_group(s.queue_id, &s.game_mode).to_string())
        };
        let Some((champ, pos)) = mine else { return };
        if has == Some(champ) || self.preview_for.as_ref() == Some(&(champ, pos.clone())) {
            return;
        }
        self.preview_for = Some((champ, pos.clone()));
        let mut st = self.plan_build(api, champ, &pos, &group);
        st.info_only = true;
        self.shared.lock().unwrap().build = Some(st);
    }

    // ------------------------------------------------------------------
    fn update_game(&mut self, api: &Api) {
        self.ensure_game_build(api);
        self.refresh_from_web();
        let (me_puuid, me_name) = { let s = self.shared.lock().unwrap(); (s.me_puuid.clone(), s.me_name.clone()) };
        // Aufstellung aus der Gameflow-Sitzung (puuid + Champion aller 10). Zu Spielbeginn
        // fehlen dort manchmal noch Spieler, und Namen sind oft leer: deshalb wird sie
        // wiederholt gelesen, bis 10 Spieler da sind, und Namen kommen aus der
        // Championauswahl, der geladenen Statistik oder der Live-Client-API.
        let roster_due = self.roster_sig.len() < 10 || self.roster_at.map_or(true, |t| t.elapsed().as_secs_f32() * (self.speed as f32) > 15.0);
        if roster_due && self.roster_sig.first().map(|r| r.0.as_str()) != Some("live") {
            self.roster_at = Some(Instant::now());
            if let Some(sess) = api.get("/lol-gameflow/v1/session") {
                let parse = |arr: &Value| -> Vec<Slot> {
                    arr.as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .map(|p| {
                            let puuid = p["puuid"].as_str().unwrap_or("").to_string();
                            Slot {
                                is_me: !me_puuid.is_empty() && puuid == me_puuid,
                                name: riot_name(p),
                                puuid,
                                champion: p["championId"].as_i64().unwrap_or(0),
                                position: p["selectedPosition"].as_str().unwrap_or("").to_uppercase(),
                                ..Default::default()
                            }
                        })
                        .collect()
                };
                let one = parse(&sess["gameData"]["teamOne"]);
                let two = parse(&sess["gameData"]["teamTwo"]);
                if !one.is_empty() || !two.is_empty() {
                    let (mut mine, mut theirs) = if two.iter().any(|s| s.is_me) { (two, one) } else { (one, two) };
                    let sig: Vec<(String, i64)> = mine.iter().chain(theirs.iter()).map(|s| (s.puuid.clone(), s.champion)).collect();
                    if sig != self.roster_sig {
                        let load: Vec<(String, String)>;
                        {
                            let mut s = self.shared.lock().unwrap();
                            // Bekanntes übernehmen: Namen und Live-Werte der bisherigen Zeilen
                            // (gleiche puuid, sonst gleicher Champion), sonst Name aus der Statistik
                            let old: Vec<Slot> = s.team.iter().chain(s.enemies.iter()).cloned().collect();
                            for slot in mine.iter_mut().chain(theirs.iter_mut()) {
                                let prev = old.iter().find(|o| !slot.puuid.is_empty() && o.puuid == slot.puuid).or_else(|| old.iter().find(|o| slot.champion > 0 && o.champion == slot.champion));
                                if let Some(o) = prev {
                                    if slot.name.is_empty() && !o.name.is_empty() && o.name != "…" {
                                        slot.name = o.name.clone();
                                    }
                                    if slot.puuid.is_empty() {
                                        slot.puuid = o.puuid.clone();
                                    }
                                    slot.live = o.live.clone();
                                    if slot.spells == (0, 0) {
                                        slot.spells = o.spells;
                                    }
                                }
                                if slot.name.is_empty() {
                                    if let Some(StatsState::Ready(p)) = s.stats.get(&slot.puuid) {
                                        slot.name = p.name.clone();
                                    }
                                }
                                if slot.name.is_empty() {
                                    slot.name = "…".into();
                                }
                            }
                            load = mine.iter().chain(theirs.iter()).filter(|s| !s.puuid.is_empty()).map(|s| (s.puuid.clone(), s.name.clone())).collect();
                            s.team = mine;
                            s.enemies = theirs;
                        }
                        self.roster_sig = sig;
                        if self.settings.auto_player_stats {
                            for (p, n) in load {
                                self.request_stats(&p, &n);
                            }
                        }
                    }
                }
            }
        }
        // Live-Werte (KDA, CS, Level, Items) aus der Live-Client-API
        if self.last_live.map_or(false, |t| t.elapsed().as_secs_f32() * (self.speed as f32) < POLL_INGAME) {
            return;
        }
        self.last_live = Some(Instant::now());
        let Some(Value::Array(players)) = api.live("playerlist") else { return };
        let active = api.live("activeplayername").and_then(|v| v.as_str().map(String::from)).unwrap_or(me_name);
        let game_time = api.live("gamestats").and_then(|v| v["gameTime"].as_f64());
        let active_base = active.split('#').next().unwrap_or("").to_lowercase();
        let my_team_tag = players
            .iter()
            .find(|p| live_riot_id(p) == active || live_riot_id(p).split('#').next().unwrap_or("").to_lowercase() == active_base)
            .and_then(|p| p["team"].as_str().map(String::from))
            .unwrap_or_else(|| "ORDER".into());
        let mut guard = self.shared.lock().unwrap();
        let s = &mut *guard;
        s.game_time = game_time;
        let roster_empty = s.team.is_empty() && s.enemies.is_empty();
        let mut added: Vec<String> = Vec::new();
        for p in &players {
            let rid = live_riot_id(p);
            let score = LiveScore {
                kills: p["scores"]["kills"].as_i64().unwrap_or(0),
                deaths: p["scores"]["deaths"].as_i64().unwrap_or(0),
                assists: p["scores"]["assists"].as_i64().unwrap_or(0),
                cs: p["scores"]["creepScore"].as_i64().unwrap_or(0),
                level: p["level"].as_i64().unwrap_or(0),
                items: p["items"].as_array().map(|a| a.iter().filter_map(|i| i["itemID"].as_i64()).collect()).unwrap_or_default(),
            };
            let mine = p["team"].as_str() == Some(my_team_tag.as_str());
            let champ = p["championName"].as_str().and_then(ddragon::champion_by_name).map(|c| c.key).unwrap_or(0);
            let base = rid.split('#').next().unwrap_or("").to_lowercase();
            // erst über die Riot-ID, sonst über den Champion auf derselben Seite
            let side = if mine { &mut s.team } else { &mut s.enemies };
            let by_name = side.iter().position(|x| {
                let n = x.name.to_lowercase();
                !base.is_empty() && (n == rid.to_lowercase() || n.split('#').next() == Some(base.as_str()))
            });
            let idx = by_name.or_else(|| side.iter().position(|x| champ > 0 && x.champion == champ));
            match idx {
                Some(i) => {
                    let slot = &mut side[i];
                    slot.live = Some(score);
                    if (slot.name.is_empty() || slot.name == "…") && !rid.is_empty() {
                        slot.name = rid.clone();
                    }
                    if slot.champion == 0 {
                        slot.champion = champ;
                    }
                }
                None if side.len() < 5 => {
                    // fehlt in der Aufstellung: aus der Live-API ergänzen
                    side.push(Slot { name: if rid.is_empty() { "…".into() } else { rid.clone() }, champion: champ, is_me: rid == active, live: Some(score), ..Default::default() });
                    if !rid.is_empty() {
                        added.push(rid.clone());
                    }
                }
                None => {}
            }
        }
        drop(guard);
        // Spieler ohne puuid (nur aus der Live-API) über die Riot-ID nachschlagen
        if !added.is_empty() && self.settings.auto_player_stats {
            for name in added {
                let api2 = api.clone();
                let shared = self.shared.clone();
                let jobs = self.jobs.clone();
                std::thread::spawn(move || {
                    if let Some(puuid) = stats::lookup_riot_id(api2.as_ref(), &name) {
                        let mut guard = shared.lock().unwrap();
                        let s = &mut *guard;
                        for slot in s.team.iter_mut().chain(s.enemies.iter_mut()) {
                            if slot.name == name {
                                slot.puuid = puuid.clone();
                            }
                        }
                        if !s.stats.contains_key(&puuid) {
                            s.stats.insert(puuid.clone(), StatsState::Loading);
                            jobs.push(Job { puuid, name, deep: false });
                        }
                    }
                });
            }
        }
        if roster_empty {
            self.roster_sig = vec![("live".into(), 0)];
        }
    }

    // ------------------------------------------------------------------
    fn request_stats(&mut self, puuid: &str, name: &str) {
        if puuid.is_empty() || !self.requested.insert(puuid.to_string()) {
            return;
        }
        let deep = {
            let mut s = self.shared.lock().unwrap();
            s.mark_loading(puuid);
            self.deep.contains(puuid) || s.me_puuid == puuid
        };
        self.jobs.push(Job { puuid: puuid.to_string(), name: name.to_string(), deep });
    }

    fn maybe_community(&mut self) {
        if self.settings.community_url.is_empty() || self.community_at.is_some_and(|t| t.elapsed() < COMMUNITY_MAX_AGE) {
            return;
        }
        self.community_at = Some(Instant::now());
        let url = format!("{}/v1/stats?mode=KIWI", self.settings.community_url.trim_end_matches('/'));
        let db = self.db.clone();
        std::thread::spawn(move || {
            let agent = crate::lcu::web_agent();
            if let Some(v) = agent.get(&url).call().ok().and_then(|r| r.into_json::<Value>().ok()) {
                if v.get("items").is_some() {
                    db.lock().unwrap().set_community("KIWI", v);
                }
            }
        });
    }
}

/// So viele ganze Spiele lädt LUMA je Stunde höchstens nach (schont den Client).
pub const HARVEST_PER_HOUR: u32 = 240;
/// Daten-Sammler: so oft schaut LUMA nach neuen Spielen (Sekunden) …
pub const CRAWL_INTERVAL_S: u64 = 600;
/// … in den Verläufen von so vielen Spielern je Runde (dein eigener zählt nicht mit).
pub const CRAWL_PLAYERS: usize = 4;
/// Höchstens so viele Spieler stehen auf der Merkliste, höchstens so viele Spiele warten.
const CRAWL_QUEUE_MAX: usize = 300;
const HARVEST_BACKLOG_MAX: usize = 400;
/// Pause zwischen zwei nachgeladenen Spielen.
pub const HARVEST_PAUSE_MS: u64 = 200;
/// Je Spieler höchstens so viele seiner letzten Spiele (ARAM: Mayhem, ARAM, Arena, Kluft).
pub const HARVEST_PER_PLAYER: usize = 12;

/// Spiele, deren Builds in die Statistik passen: ARAM: Mayhem, ARAM, Arena und die normalen
/// Kluft-Warteschlangen (keine Bot-Spiele), dazu URF, Nexus Blitz und Mayhem Classic.
pub fn harvestable(queue: i64, mode: &str) -> bool {
    match builds::mode_group(queue, mode) {
        "SR" => matches!(queue, 400 | 420 | 430 | 440 | 490),
        "DOOM" => false,
        _ => true,
    }
}

/// Warteschlange der ganzen Spiele, die für die Statistik nachgeladen werden.
#[derive(Default)]
pub struct Harvest {
    queue: WorkQueue<i64>,
    queued: Mutex<HashSet<i64>>,
    /// Spieler aus ausgewerteten Spielen, deren Verläufe der Sammler noch lesen will.
    players: Mutex<VecDeque<String>>,
    known: Mutex<HashSet<String>>,
}

impl Harvest {
    fn offer(&self, id: i64) {
        if id > 0 && self.queue.len() < HARVEST_BACKLOG_MAX && self.queued.lock().unwrap().insert(id) {
            self.queue.push(id);
        }
    }

    /// Einen Spieler für den Sammler vormerken (jeden nur einmal je Start).
    fn discover(&self, puuid: &str) {
        if puuid.is_empty() || !self.known.lock().unwrap().insert(puuid.to_string()) {
            return;
        }
        let mut q = self.players.lock().unwrap();
        q.push_back(puuid.to_string());
        while q.len() > CRAWL_QUEUE_MAX {
            q.pop_front();
        }
    }
}

/// Daten-Sammler (ab 3.4.1): hält die Statistik laufend aktuell. Alle `CRAWL_INTERVAL_S` liest
/// er über den League-Client den eigenen Verlauf und die Verläufe von `CRAWL_PLAYERS` Spielern
/// aus schon ausgewerteten Spielen und bietet deren neue ganze Spiele (alle Modi) dem Nachlader
/// an; jedes ausgewertete Spiel bringt neue Spieler mit. Pausiert in Championauswahl und
/// Spielstart; entfernt danach Spiele, die zu alt sind. Nur der Client wird gefragt, keine
/// Webseite.
fn crawl_worker(h: Arc<Harvest>, api: Arc<RwLock<Api>>, db: Arc<Mutex<ItemDb>>, shared: Arc<Mutex<Shared>>, demo: bool) {
    let (first, every, pause) = if demo {
        (Duration::from_millis(300), Duration::from_millis(1500), Duration::from_millis(10))
    } else {
        (Duration::from_secs(90), Duration::from_secs(CRAWL_INTERVAL_S), Duration::from_millis(HARVEST_PAUSE_MS * 2))
    };
    std::thread::sleep(first);
    loop {
        let (phase, connected, me) = {
            let s = shared.lock().unwrap();
            (s.phase.clone(), s.connected || s.demo, s.me_puuid.clone())
        };
        if connected && !matches!(phase.as_str(), "ChampSelect" | "GameStart") {
            let mut who: Vec<String> = Vec::new();
            if !me.is_empty() {
                who.push(me.clone());
            }
            {
                let mut q = h.players.lock().unwrap();
                while who.len() < CRAWL_PLAYERS + 1 {
                    match q.pop_front() {
                        Some(p) if p != me => who.push(p),
                        Some(_) => {}
                        None => break,
                    }
                }
            }
            let mut read = 0u32;
            for p in &who {
                let a = api.read().unwrap().clone();
                let games = stats::recent_games(a.as_ref(), p);
                if !games.is_empty() {
                    read += 1;
                    let d = db.lock().unwrap();
                    for g in games.iter().filter(|g| harvestable(g.queue_id, &g.mode) && !g.remake()).take(HARVEST_PER_PLAYER) {
                        if !d.has_detail(g.game_id) {
                            h.offer(g.game_id);
                        }
                    }
                }
                std::thread::sleep(pause);
            }
            let pruned = {
                let mut d = db.lock().unwrap();
                let n = d.prune(crate::history::now_ms());
                if n > 0 {
                    d.save();
                }
                n
            };
            let mut s = shared.lock().unwrap();
            s.counters.crawl_rounds += 1;
            s.counters.crawled_players += read;
            s.counters.last_crawl_ms = crate::history::now_ms();
            s.counters.pruned += pruned as u32;
            if pruned > 0 {
                s.item_samples = s.item_samples.saturating_sub(pruned);
            }
        }
        std::thread::sleep(every);
    }
}

/// Lädt ganze Spiele (ab 3.4.1 aller Modi, vorher nur ARAM: Mayhem) aus den Verläufen aller
/// gesehenen Spieler nach: jedes bringt Items (und Augmente) von zehn Spielern statt einem. So
/// wächst die Statistik je Modus viel schneller, auch für selten gespielte Champions.
fn harvest_worker(h: Arc<Harvest>, api: Arc<RwLock<Api>>, db: Arc<Mutex<ItemDb>>, shared: Arc<Mutex<Shared>>, demo: bool) {
    let mut done = 0u32;
    let mut since_save = 0usize;
    // höchstens HARVEST_PER_HOUR Spiele je Stunde; darüber wartet der Nachlader (nichts geht verloren)
    let mut window = Instant::now();
    let mut in_window = 0u32;
    loop {
        let id = h.queue.pop();
        if db.lock().unwrap().has_detail(id) {
            continue;
        }
        if window.elapsed() >= Duration::from_secs(3600) {
            window = Instant::now();
            in_window = 0;
        }
        if in_window >= HARVEST_PER_HOUR && !demo {
            std::thread::sleep(Duration::from_secs(3600).saturating_sub(window.elapsed()));
            window = Instant::now();
            in_window = 0;
        }
        in_window += 1;
        let a = api.read().unwrap().clone();
        let Some(d) = stats::fetch_game(a.as_ref(), id) else { continue };
        done += 1;
        // neue Spieler für den Daten-Sammler
        for t in &d.teams {
            for p in &t.players {
                h.discover(&p.puuid);
            }
        }
        let n = {
            let mut db = db.lock().unwrap();
            let n = db.add_detail(&d);
            since_save += n;
            if since_save >= 30 || h.queued.lock().unwrap().len() as u32 <= done {
                db.save();
                since_save = 0;
            }
            n
        };
        {
            let mut s = shared.lock().unwrap();
            s.counters.harvested_games += 1;
            s.counters.harvested_samples += n as u32;
            s.item_samples += n;
        }
        std::thread::sleep(Duration::from_millis(if demo { 20 } else { HARVEST_PAUSE_MS }));
    }
}

fn stats_worker(jobs: Arc<WorkQueue<Job>>, api: Arc<RwLock<Api>>, shared: Arc<Mutex<Shared>>, db: Arc<Mutex<ItemDb>>, games: u32, repaint: Arc<dyn Fn() + Send + Sync>, harvest: Arc<Harvest>) {
    loop {
        let job = jobs.pop();
        let a = api.read().unwrap().clone();
        let n = if job.deep { games.max(PROFILE_GAMES) } else { games };
        let mut res = stats::fetch(a.as_ref(), &job.puuid, &job.name, n);
        // LP-Verlauf: nur fürs eigene Konto (im Demo-Modus erfunden, nicht gespeichert)
        let me = shared.lock().unwrap().me_puuid.clone();
        if let Ok(st) = res.as_mut() {
            if !me.is_empty() && st.puuid == me {
                if !a.is_demo() {
                    crate::archive::merge_own(&me, &mut st.games);
                    // Selbstprüfung: liefern Spiele auf der Kluft eine Rolle?
                    let rift = st.games.iter().filter(|g| stats::is_rift(g.queue_id)).count();
                    if rift > 0 {
                        let with_role = st.games.iter().filter(|g| stats::is_rift(g.queue_id) && g.position.is_some()).count();
                        crate::checks::record("sr_roles", with_role > 0, &format!("{with_role} von {rift} eigenen Spielen auf der Kluft mit Rolle"));
                    }
                }
                let now = crate::history::now_ms();
                st.lp_history = if a.is_demo() { crate::history::demo(st.solo.as_ref(), now) } else { crate::history::record(&st.puuid, st.solo.as_ref(), now) };
            }
        }
        if let Ok(st) = &res {
            let mut d = db.lock().unwrap();
            let mut added = false;
            for g in &st.games {
                added |= d.add_game(g);
            }
            // ganze Spiele dieses Spielers (alle passenden Modi) zum Nachladen anbieten
            for g in st.games.iter().filter(|g| harvestable(g.queue_id, &g.mode) && !g.remake()).take(HARVEST_PER_PLAYER) {
                if !d.has_detail(g.game_id) {
                    harvest.offer(g.game_id);
                }
            }
            if added {
                d.save();
            }
            let n = d.samples.len();
            drop(d);
            shared.lock().unwrap().item_samples = n;
        }
        let mut guard = shared.lock().unwrap();
        let s = &mut *guard;
        let was_refresh = s.refreshing.remove(&job.puuid);
        match res {
            Ok(st) => {
                // Anzeigenamen nachtragen (z.B. wenn die Sitzung keinen Namen enthielt)
                for slot in s.team.iter_mut().chain(s.enemies.iter_mut()) {
                    if slot.puuid == st.puuid && (slot.name == "…" || slot.name.is_empty()) && !slot.hidden {
                        slot.name = st.name.clone();
                    }
                }
                s.counters.stats_loaded += 1;
                s.updated.insert(job.puuid.clone(), Instant::now());
                if was_refresh {
                    s.refreshed.insert(job.puuid.clone(), Instant::now());
                }
                s.stats.insert(job.puuid, StatsState::Ready(Arc::new(st)));
            }
            Err(e) if was_refresh => {
                s.push_log(format!("Aktualisieren fehlgeschlagen: {e}"));
            }
            Err(e) => {
                s.stats.insert(job.puuid, StatsState::Failed(e));
            }
        }
        drop(guard);
        repaint();
    }
}

fn riot_name(p: &Value) -> String {
    let gn = p["gameName"].as_str().or(p["riotIdGameName"].as_str()).or(p["summonerName"].as_str()).unwrap_or("");
    let tl = p["tagLine"].as_str().or(p["riotIdTagLine"].as_str()).unwrap_or("");
    if gn.is_empty() {
        String::new()
    } else if tl.is_empty() {
        gn.to_string()
    } else {
        format!("{gn}#{tl}")
    }
}

fn live_riot_id(p: &Value) -> String {
    if let Some(r) = p["riotId"].as_str().filter(|r| !r.is_empty()) {
        return r.to_string();
    }
    let gn = p["riotIdGameName"].as_str().or(p["summonerName"].as_str()).unwrap_or("");
    let tl = p["riotIdTagLine"].as_str().unwrap_or("");
    if tl.is_empty() { gn.to_string() } else { format!("{gn}#{tl}") }
}

pub fn phase_label(phase: &str) -> String {
    match phase {
        "None" => "Bereit",
        "Lobby" => "In der Lobby",
        "Matchmaking" => "Suche nach Spiel …",
        "ReadyCheck" => "Spiel gefunden!",
        "ChampSelect" => "Championauswahl",
        "GameStart" => "Spiel startet …",
        "InProgress" => "Im Spiel",
        "Reconnect" => "Reconnect erforderlich",
        "WaitingForStats" => "Warte auf Statistiken …",
        "PreEndOfGame" | "EndOfGame" => "Spielende",
        "" => "Nicht verbunden",
        "–" => "–",
        other => return other.to_string(),
    }
    .to_string()
}

/// Farben der Phasen (aus LUMA monitor.py).
pub fn phase_color(phase: &str) -> [u8; 3] {
    match phase {
        "Matchmaking" => [0x7f, 0xab, 0xff],
        "ReadyCheck" => [0x2b, 0x6b, 0xf3],
        "ChampSelect" => [0x5c, 0xc2, 0xff],
        "GameStart" | "InProgress" => [0x62, 0xd0, 0x8d],
        "Reconnect" => [0xf0, 0x62, 0x6b],
        _ => [0x83, 0x92, 0xad],
    }
}
