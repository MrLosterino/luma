//! Verbindung zum League-Client (LCU) und zur Live-Client-Data-API.
//!
//! Port und Passwort kommen – wie bei Blitz und LUMA – aus dem Lockfile im
//! League-Ordner oder aus der Kommandozeile von LeagueClientUx.exe.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Zeitlimits (aus LUMA: LCU 3 s, Live-Client 2 s; lange Abrufe 20 s).
pub const LCU_TIMEOUT: Duration = Duration::from_secs(3);
pub const LCU_SLOW_TIMEOUT: Duration = Duration::from_secs(20);
pub const LIVE_TIMEOUT: Duration = Duration::from_secs(2);
/// Blitz' Prozess-Wächter prüft mit "WITHIN 1" (1 s), blitz_core.node 0x18004ca20.
pub const PROCESS_PROBE_INTERVAL: Duration = Duration::from_secs(1);
/// Name des Client-Prozesses, dessen Kommandozeile Port und Passwort enthält.
pub const LEAGUE_UX_PROCESS: &str = "LeagueClientUx.exe";

/// Alles, was die App vom Client braucht. Der echte Client und der
/// Demo-Client implementieren dieselbe Schnittstelle.
pub trait ClientApi: Send + Sync {
    fn get(&self, path: &str) -> Option<Value>;
    fn get_slow(&self, path: &str) -> Option<Value>;
    /// Liefert den HTTP-Status (und ggf. die Antwort).
    fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Option<(u16, Option<Value>)>;
    /// Live-Client-Data-API (nur während eines Spiels).
    fn live(&self, endpoint: &str) -> Option<Value>;
    /// League-Installationsordner (für den Empfohlen-Ordner der Items).
    fn league_dir(&self) -> Option<PathBuf>;
    fn is_demo(&self) -> bool;
    fn disconnect(&self);
}

#[derive(Clone, Debug)]
struct Auth {
    port: u16,
    password: String,
    dir: Option<PathBuf>,
}

pub struct Lcu {
    fast: ureq::Agent,
    slow: ureq::Agent,
    live: ureq::Agent,
    auth: Mutex<Option<Auth>>,
    manual_lockfile: Mutex<String>,
    last_process_probe: Mutex<Option<Instant>>,
    last_dir: Mutex<Option<PathBuf>>,
}

fn agent(timeout: Duration) -> ureq::Agent {
    let mut b = ureq::AgentBuilder::new().timeout(timeout);
    if let Ok(tls) = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true) // der Client nutzt ein selbstsigniertes Riot-Zertifikat
        .danger_accept_invalid_hostnames(true)
        .build()
    {
        b = b.tls_connector(Arc::new(tls));
    }
    b.build()
}

/// Ein normaler Agent für Data Dragon und den Community-Server.
pub fn web_agent() -> ureq::Agent {
    // Ohne Standard-Features hat ureq keine eigene TLS-Schicht: Windows-TLS (geprüfte Zertifikate) nutzen.
    let mut b = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).user_agent("LUMA/1.0");
    if let Ok(tls) = native_tls::TlsConnector::new() {
        b = b.tls_connector(Arc::new(tls));
    }
    b.build()
}

impl Lcu {
    pub fn new(manual_lockfile: &str) -> Self {
        Self {
            fast: agent(LCU_TIMEOUT),
            slow: agent(LCU_SLOW_TIMEOUT),
            live: agent(LIVE_TIMEOUT),
            auth: Mutex::new(None),
            manual_lockfile: Mutex::new(manual_lockfile.to_string()),
            last_process_probe: Mutex::new(None),
            last_dir: Mutex::new(None),
        }
    }

    pub fn set_manual_lockfile(&self, path: &str) {
        *self.manual_lockfile.lock().unwrap() = path.to_string();
    }

    fn ensure(&self) -> Option<Auth> {
        if let Some(a) = self.auth.lock().unwrap().clone() {
            return Some(a);
        }
        let manual = self.manual_lockfile.lock().unwrap().clone();
        let mut found = None;
        if !manual.is_empty() {
            found = auth_from_lockfile(Path::new(&manual));
        }
        if found.is_none() {
            for dir in league_dirs() {
                if let Some(a) = auth_from_lockfile(&dir.join("Lockfile")) {
                    found = Some(a);
                    break;
                }
            }
        }
        if found.is_none() {
            // Kommandozeile des Client-Prozesses – im Takt von Blitz' Prozess-Wächter
            // (WMI "… WITHIN 1 …", blitz_core.node 0x18004ca20)
            let mut last = self.last_process_probe.lock().unwrap();
            if last.map_or(true, |t| t.elapsed() >= PROCESS_PROBE_INTERVAL) {
                *last = Some(Instant::now());
                found = auth_from_process();
            }
        }
        if let Some(a) = &found {
            if let Some(d) = &a.dir {
                remember_league_dir(d);
                *self.last_dir.lock().unwrap() = a.dir.clone();
            }
        }
        *self.auth.lock().unwrap() = found.clone();
        found
    }

    fn request(&self, agent: &ureq::Agent, method: &str, path: &str, body: Option<&Value>) -> Option<(u16, Option<Value>)> {
        let auth = self.ensure()?;
        let url = format!("https://127.0.0.1:{}{}", auth.port, path);
        let token = base64(format!("riot:{}", auth.password).as_bytes());
        let req = agent
            .request(method, &url)
            .set("Authorization", &format!("Basic {token}"))
            .set("Accept", "application/json");
        let res = match body {
            Some(b) => req.send_json(b.clone()),
            None => req.call(),
        };
        match res {
            Ok(r) => {
                let status = r.status();
                let text = r.into_string().unwrap_or_default();
                Some((status, serde_json::from_str(&text).ok()))
            }
            Err(ureq::Error::Status(code, r)) => {
                let text = r.into_string().unwrap_or_default();
                Some((code, serde_json::from_str(&text).ok()))
            }
            Err(_) => {
                // Client beendet oder neu gestartet -> beim nächsten Mal neu suchen
                *self.auth.lock().unwrap() = None;
                None
            }
        }
    }
}

impl ClientApi for Lcu {
    fn get(&self, path: &str) -> Option<Value> {
        match self.request(&self.fast, "GET", path, None)? {
            (200, v) => v,
            _ => None,
        }
    }
    fn get_slow(&self, path: &str) -> Option<Value> {
        match self.request(&self.slow, "GET", path, None)? {
            (200, v) => v,
            _ => None,
        }
    }
    fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Option<(u16, Option<Value>)> {
        self.request(&self.fast, method, path, body)
    }
    fn live(&self, endpoint: &str) -> Option<Value> {
        let url = format!("https://127.0.0.1:2999/liveclientdata/{endpoint}");
        let r = self.live.get(&url).call().ok()?;
        serde_json::from_str(&r.into_string().ok()?).ok()
    }
    fn league_dir(&self) -> Option<PathBuf> {
        if let Some(d) = self.auth.lock().unwrap().as_ref().and_then(|a| a.dir.clone()) {
            return Some(d);
        }
        if let Some(d) = self.last_dir.lock().unwrap().clone() {
            return Some(d);
        }
        league_dirs().into_iter().find(|d| d.join("Config").exists())
    }
    fn is_demo(&self) -> bool {
        false
    }
    fn disconnect(&self) {
        *self.auth.lock().unwrap() = None;
    }
}

fn auth_from_lockfile(path: &Path) -> Option<Auth> {
    let text = std::fs::read_to_string(path).ok()?;
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() < 5 {
        return None;
    }
    Some(Auth {
        port: parts[2].parse().ok()?,
        password: parts[3].to_string(),
        dir: path.parent().map(|p| p.to_path_buf()),
    })
}

/// Is this a League of Legends folder?
fn is_league_dir(p: &Path) -> bool {
    p.join("LeagueClient.exe").exists() || (p.join("Config").exists() && p.join("Game").exists())
}

/// File in LUMA's settings folder that remembers the League folder once found.
fn remembered_file() -> PathBuf {
    crate::settings::app_dir().join("league_dir.txt")
}

/// Remember a League folder that was found (so the next start knows it even
/// before the client runs, e.g. for the shop's recommended pages).
pub fn remember_league_dir(dir: &Path) {
    if is_league_dir(dir) {
        let f = remembered_file();
        if std::fs::read_to_string(&f).ok().as_deref() != Some(&dir.display().to_string()) {
            let _ = std::fs::write(f, dir.display().to_string());
        }
    }
}

/// Possible League folders on this computer, without any fixed path:
/// 1. the folder remembered from an earlier run,
/// 2. the folder of the running client process,
/// 3. Riot's own list (%PROGRAMDATA%\Riot Games\RiotClientInstalls.json),
/// 4. the Windows uninstall entry of League of Legends,
/// 5. the usual "Riot Games\League of Legends" folder on every local drive.
pub fn league_dirs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let add = |p: PathBuf, out: &mut Vec<PathBuf>| {
        let p = PathBuf::from(p.to_string_lossy().trim_end_matches(['/', '\\']).to_string());
        if is_league_dir(&p) && !out.contains(&p) {
            out.push(p);
        }
    };
    if let Ok(t) = std::fs::read_to_string(remembered_file()) {
        add(PathBuf::from(t.trim()), &mut out);
    }
    #[cfg(windows)]
    {
        use crate::winproc;
        for name in [LEAGUE_UX_PROCESS, "LeagueClient.exe"] {
            if let Some(dir) = winproc::find_process_id(name).and_then(winproc::process_path).and_then(|p| p.parent().map(|x| x.to_path_buf())) {
                add(dir, &mut out);
            }
        }
    }
    if let Ok(program_data) = std::env::var("PROGRAMDATA") {
        let installs = Path::new(&program_data).join("Riot Games").join("RiotClientInstalls.json");
        if let Ok(text) = std::fs::read_to_string(installs) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                let mut strings = Vec::new();
                collect_strings(&v, &mut strings);
                for s in strings {
                    if s.contains("League of Legends") {
                        let p = PathBuf::from(s.trim_end_matches(['/', '\\']));
                        add(p.clone(), &mut out);
                        if let Some(parent) = p.parent() {
                            add(parent.to_path_buf(), &mut out);
                        }
                    }
                }
            }
        }
    }
    #[cfg(windows)]
    {
        use crate::winproc;
        let key = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Riot Game league_of_legends.live";
        let key32 = "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Riot Game league_of_legends.live";
        for (machine, k) in [(false, key), (true, key), (true, key32)] {
            if let Some(loc) = winproc::reg_string(machine, k, "InstallLocation") {
                add(PathBuf::from(loc), &mut out);
            }
        }
        for drive in winproc::fixed_drives() {
            for suffix in ["Riot Games/League of Legends", "Games/Riot Games/League of Legends", "Program Files/Riot Games/League of Legends", "Games/League of Legends"] {
                add(PathBuf::from(format!("{drive}:/{suffix}")), &mut out);
            }
        }
    }
    out
}

fn collect_strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| collect_strings(x, out)),
        Value::Object(o) => {
            for (k, x) in o {
                out.push(k.clone());
                collect_strings(x, out);
            }
        }
        _ => {}
    }
}

#[cfg(windows)]
fn auth_from_process() -> Option<Auth> {
    // Wie Blitz (blitz_core.node): Prozess per Snapshot finden (0x180040be0),
    // Kommandozeile aus dem Prozessspeicher lesen (0x180023320), Port notfalls
    // aus der TCP-Tabelle des Prozesses (0x1800222b0).
    use crate::winproc;
    let pid = winproc::find_process_id(LEAGUE_UX_PROCESS)?;
    let line = winproc::process_command_line(pid)?;
    let password = arg_value(&line, "--remoting-auth-token=")?;
    let port = arg_value(&line, "--app-port=").and_then(|p| p.parse().ok()).or_else(|| winproc::listening_port(pid))?;
    let dir = winproc::process_path(pid).and_then(|p| p.parent().map(|x| x.to_path_buf()));
    Some(Auth { port, password, dir })
}

#[cfg(not(windows))]
fn auth_from_process() -> Option<Auth> {
    None
}

fn arg_value(line: &str, key: &str) -> Option<String> {
    let start = line.find(key)? + key.len();
    let rest = &line[start..];
    let val: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    (!val.is_empty()).then_some(val)
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Prozentkodierung für Pfad-/Query-Teile (Riot-IDs mit Leer- und Sonderzeichen).
pub fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
