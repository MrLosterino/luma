//! Updates: ein schon installiertes LUMA auf eine neuere Version bringen – und andere
//! LUMA-Installationen mit der eigenen Version versorgen.
//!
//! * Eine Update-Datei ist eine `LUMA.exe` oder ein `LUMA-Setup.exe` (ab 3.2.0). Ihre Version
//!   steht als Marke in der Datei (`LUMA-BUILD-MARK:<version>;`, beim Installer zusätzlich
//!   `LUMA-SETUP-MARK:<version>;`), so wird sie erkannt, ohne sie zu starten.
//! * Quellen: eine Datei, die du ins Fenster ziehst; ein Ordner (z. B. ein geteilter
//!   OneDrive-/Dropbox-/Netzwerk-Ordner) oder eine Web-Adresse, die LUMA beim Start und
//!   auf Knopfdruck prüft (Einstellungen → Updates).
//! * Einspielen: die laufende Programmdatei wird zur Seite gelegt (`luma.old-<zeit>.exe`,
//!   beim nächsten Start gelöscht), die neue an ihre Stelle geschrieben, der Eintrag unter
//!   Windows → Apps bekommt die neue Version, dann startet LUMA neu. Ein Installer wird
//!   dafür nur mit `--extract` aufgerufen (er legt seine LUMA.exe ab, installiert nichts).
//! * Für andere bereitstellen: die eigene Programmdatei als `LUMA.exe` in den Update-Ordner
//!   legen; jedes LUMA, das diesen Ordner als Quelle hat, findet sie dann.
//! * GitHub (Standard, ab 3.2.3): ohne eigene Quelle schaut LUMA in die neueste
//!   Veröffentlichung (Release) von `MrLosterino/luma`. Die Version steht im Tag (`v3.2.3`),
//!   geladen wird nur, wenn sie neuer ist. Ist das Repository privat, nimmt LUMA die
//!   GitHub-Anmeldung dieses PCs (`gh auth token` oder GH_TOKEN/GITHUB_TOKEN); der Schlüssel
//!   wird nur für die Anfrage benutzt, nie gespeichert oder angezeigt.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Versionsmarke in dieser Programmdatei (wird von [`version_in`] gefunden).
#[used]
static BUILD_MARK: &str = concat!("\u{1}LUMA-BUILD-MARK:", env!("CARGO_PKG_VERSION"), ";\u{1}");

/// Standard-Update-Quelle: die Veröffentlichungen (Releases) des GitHub-Repositorys von LUMA.
pub const GITHUB_REPO: &str = "MrLosterino/luma";

/// Die Quelle, die wirklich geprüft wird: die eingetragene, sonst GitHub.
pub fn effective_source(source: &str) -> String {
    let s = source.trim().trim_matches('"').trim();
    if s.is_empty() { format!("github:{GITHUB_REPO}") } else { s.to_string() }
}

/// GitHub-Repository aus einer Quelle: `github:besitzer/name` oder
/// `https://github.com/besitzer/name[/…]` → `besitzer/name`.
pub fn github_repo(source: &str) -> Option<String> {
    let s = source.trim().trim_matches('"').trim();
    let rest = s
        .strip_prefix("github:")
        .or_else(|| s.strip_prefix("https://github.com/"))
        .or_else(|| s.strip_prefix("http://github.com/"))
        .or_else(|| s.strip_prefix("github.com/"))?;
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.trim_end_matches(".git");
    let ok = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    (ok(owner) && ok(name)).then(|| format!("{owner}/{name}"))
}

fn web_agent(redirects: u32) -> ureq::Agent {
    let mut b = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(300)).redirects(redirects).user_agent(concat!("LUMA/", env!("CARGO_PKG_VERSION")));
    if let Ok(tls) = native_tls::TlsConnector::new() {
        b = b.tls_connector(Arc::new(tls));
    }
    b.build()
}

/// GitHub-Anmeldung dieses PCs (für ein privates Repository); nie gespeichert.
fn github_token() -> Option<String> {
    for k in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(t) = std::env::var(k) {
            if !t.trim().is_empty() {
                return Some(t.trim().to_string());
            }
        }
    }
    let mut cmd = std::process::Command::new("gh");
    cmd.args(["auth", "token"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !t.is_empty()).then_some(t)
}

/// Neueste Veröffentlichung eines GitHub-Repositorys prüfen; die Datei wird nur geladen,
/// wenn sie neuer ist als dieses LUMA (`current`).
fn check_github(repo: &str, current: &str) -> Result<Candidate, String> {
    let api = format!("https://api.github.com/repos/{repo}/releases/latest");
    let get = |token: Option<&str>| {
        let mut r = web_agent(5).get(&api).set("Accept", "application/vnd.github+json").set("X-GitHub-Api-Version", "2022-11-28");
        if let Some(t) = token {
            r = r.set("Authorization", &format!("Bearer {t}"));
        }
        r.call()
    };
    let (resp, token) = match get(None) {
        Ok(r) => (r, None),
        // 404: privat (oder noch keine Veröffentlichung) – mit der Anmeldung dieses PCs nochmal
        Err(ureq::Error::Status(404 | 401 | 403, _)) => match github_token() {
            Some(t) => match get(Some(&t)) {
                Ok(r) => (r, Some(t)),
                Err(ureq::Error::Status(404, _)) => return Err(format!("GitHub: {repo} hat noch keine Veröffentlichung")),
                Err(e) => return Err(format!("GitHub nicht erreichbar: {}", short_err(&e))),
            },
            None => return Err(format!("GitHub: {repo} nicht gefunden – bei einem privaten Repository auf diesem PC mit GitHub anmelden (gh auth login)")),
        },
        Err(e) => return Err(format!("GitHub nicht erreichbar: {}", short_err(&e))),
    };
    let v: serde_json::Value = resp.into_json().map_err(|e| format!("GitHub-Antwort unlesbar: {e}"))?;
    let tag = v["tag_name"].as_str().unwrap_or_default();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if parse(&version).is_none() {
        return Err(format!("GitHub: Veröffentlichung ohne Versionsnummer ({tag})"));
    }
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let pick = |name: &str| assets.iter().find(|a| a["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))).cloned();
    let (asset, setup) = match (pick("LUMA.exe"), pick("LUMA-Setup.exe")) {
        (Some(a), _) => (a, false),
        (None, Some(a)) => (a, true),
        _ => return Err(format!("GitHub: in {tag} liegt keine LUMA.exe oder LUMA-Setup.exe")),
    };
    let origin = format!("GitHub {repo} {tag}");
    if !is_newer(&version, current) {
        return Ok(Candidate { version, file: PathBuf::new(), setup, origin });
    }
    // Datei über die API laden: GitHub leitet auf einen Download-Server um, der keine
    // Anmeldung mitbekommen darf – daher die Umleitung selbst folgen.
    let id = asset["id"].as_i64().ok_or("GitHub: Datei ohne Kennung")?;
    let url = format!("https://api.github.com/repos/{repo}/releases/assets/{id}");
    let mut r = web_agent(0).get(&url).set("Accept", "application/octet-stream");
    if let Some(t) = &token {
        r = r.set("Authorization", &format!("Bearer {t}"));
    }
    let resp = match r.call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(_, resp)) => resp,
        Err(e) => return Err(format!("Laden fehlgeschlagen: {}", short_err(&e))),
    };
    let resp = if (300..400).contains(&resp.status()) {
        let to = resp.header("location").ok_or("GitHub: Umleitung ohne Ziel")?.to_string();
        web_agent(5).get(&to).call().map_err(|e| format!("Laden fehlgeschlagen: {}", short_err(&e)))?
    } else if resp.status() == 200 {
        resp
    } else {
        return Err(format!("Laden fehlgeschlagen: HTTP {}", resp.status()));
    };
    let path = save_download(resp)?;
    let mut c = inspect(&path)?;
    c.origin = origin;
    Ok(c)
}

/// Fehlertext ohne Adresse und Kopfzeilen (darin könnte nichts Geheimes stehen, aber kurz ist besser).
fn short_err(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("HTTP {code}"),
        ureq::Error::Transport(t) => t.kind().to_string(),
    }
}

/// Größte Update-Datei, die gelesen oder geladen wird.
pub const MAX_BYTES: usize = 200 * 1024 * 1024;

/// Suchmuster, erst zur Laufzeit zusammengesetzt (sonst stünde es selbst als Marke in der Datei).
fn pattern(kind: &str) -> Vec<u8> {
    let key = std::hint::black_box(0x5au8);
    let enc: Vec<u8> = b"LUMA-".iter().map(|b| b ^ 0x5a).collect();
    let mut p: Vec<u8> = enc.iter().map(|b| b ^ key).collect();
    p.extend_from_slice(kind.as_bytes());
    p.extend_from_slice(b"-MARK:");
    p
}

/// "3.2.0" → (3, 2, 0)
pub fn parse(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.trim().split('.').map(|x| x.parse::<u32>().ok());
    let r = (it.next()??, it.next()??, it.next()??);
    if it.next().is_some() { None } else { Some(r) }
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse(candidate), parse(current)), (Some(a), Some(b)) if a > b)
}

/// Version hinter einer Marke (`kind` = "BUILD" oder "SETUP").
pub fn version_in(bytes: &[u8], kind: &str) -> Option<String> {
    let p = pattern(kind);
    let mut from = 0;
    while let Some(i) = find(&bytes[from..], &p) {
        let start = from + i + p.len();
        let tail = &bytes[start..bytes.len().min(start + 24)];
        if let Some(end) = tail.iter().position(|b| *b == b';') {
            if let Ok(v) = std::str::from_utf8(&tail[..end]) {
                if parse(v).is_some() {
                    return Some(v.to_string());
                }
            }
        }
        from = start;
    }
    None
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let first = needle[0];
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        match hay[i..hay.len() - needle.len() + 1].iter().position(|b| *b == first) {
            Some(off) => {
                i += off;
                if &hay[i..i + needle.len()] == needle {
                    return Some(i);
                }
                i += 1;
            }
            None => return None,
        }
    }
    None
}

/// Eine gefundene Update-Datei.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub version: String,
    pub file: PathBuf,
    /// Installer (LUMA-Setup.exe) statt Programmdatei
    pub setup: bool,
    /// Woher (Ordner, Adresse oder gezogene Datei), zur Anzeige
    pub origin: String,
}

/// Was in einer Datei steckt: eine LUMA-Programmdatei oder ein LUMA-Installer?
pub fn inspect(path: &Path) -> Result<Candidate, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Datei nicht lesbar: {e}"))?;
    if meta.len() as usize > MAX_BYTES {
        return Err("Datei ist zu groß für ein LUMA-Update".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Datei nicht lesbar: {e}"))?;
    inspect_bytes(&bytes, path)
}

fn inspect_bytes(bytes: &[u8], path: &Path) -> Result<Candidate, String> {
    if !bytes.starts_with(b"MZ") {
        return Err("Keine Windows-Programmdatei".into());
    }
    let origin = path.display().to_string();
    if let Some(v) = version_in(bytes, "SETUP") {
        return Ok(Candidate { version: v, file: path.to_path_buf(), setup: true, origin });
    }
    match version_in(bytes, "BUILD") {
        Some(v) => Ok(Candidate { version: v, file: path.to_path_buf(), setup: false, origin }),
        None => Err("Keine LUMA-Datei ab Version 3.2.0 (ältere Dateien tragen keine Versionsmarke)".into()),
    }
}

fn temp_dir() -> PathBuf {
    let d = std::env::temp_dir().join("luma-update");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Eine Quelle prüfen: Web-Adresse, Ordner oder Datei. Liefert die höchste gefundene
/// Version (auch wenn sie nicht neuer ist) und die Datei dazu.
pub fn check_source(source: &str) -> Result<Candidate, String> {
    check_source_as(source, VERSION)
}

/// Wie [`check_source`], verglichen mit der Version `current` (für die Prüfung mit einer Kopie).
fn check_source_as(source: &str, current: &str) -> Result<Candidate, String> {
    let source = effective_source(source);
    let source = source.as_str();
    if let Some(repo) = github_repo(source) {
        return check_github(&repo, current);
    }
    if source.starts_with("http://") || source.starts_with("https://") {
        let path = download(source)?;
        let mut c = inspect(&path)?;
        c.origin = source.to_string();
        return Ok(c);
    }
    let p = PathBuf::from(source);
    if p.is_file() {
        return inspect(&p);
    }
    if !p.is_dir() {
        return Err("Ordner oder Datei nicht gefunden".into());
    }
    let mut best: Option<Candidate> = None;
    for e in std::fs::read_dir(&p).map_err(|e| format!("Ordner nicht lesbar: {e}"))?.flatten() {
        let path = e.path();
        if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
            continue;
        }
        if let Ok(c) = inspect(&path) {
            if best.as_ref().is_none_or(|b| parse(&c.version) > parse(&b.version) || (parse(&c.version) == parse(&b.version) && !c.setup && b.setup)) {
                best = Some(c);
            }
        }
    }
    best.ok_or_else(|| "Im Ordner liegt keine LUMA.exe oder LUMA-Setup.exe ab Version 3.2.0".into())
}

fn download(url: &str) -> Result<PathBuf, String> {
    let resp = web_agent(5).get(url).call().map_err(|e| format!("Laden fehlgeschlagen: {}", short_err(&e)))?;
    save_download(resp)
}

fn save_download(resp: ureq::Response) -> Result<PathBuf, String> {
    let mut bytes = Vec::new();
    use std::io::Read;
    resp.into_reader().take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|e| format!("Laden fehlgeschlagen: {e}"))?;
    if bytes.len() > MAX_BYTES {
        return Err("Datei ist zu groß für ein LUMA-Update".into());
    }
    let path = temp_dir().join(format!("download-{}.exe", stamp()));
    std::fs::write(&path, &bytes).map_err(|e| format!("Zwischenspeichern fehlgeschlagen: {e}"))?;
    Ok(path)
}

/// Die Programmdatei aus einem Update holen (beim Installer über `--extract`).
fn program_bytes(c: &Candidate) -> Result<Vec<u8>, String> {
    if !c.setup {
        return std::fs::read(&c.file).map_err(|e| format!("Datei nicht lesbar: {e}"));
    }
    let out = temp_dir().join(format!("extract-{}.exe", stamp()));
    let mut cmd = std::process::Command::new(&c.file);
    cmd.arg("--extract").arg(&out);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
    let bytes = std::fs::read(&out).map_err(|_| if ok { "Installer hat keine Programmdatei abgelegt".to_string() } else { "Installer kennt --extract nicht (vor 3.2.0)".to_string() })?;
    let _ = std::fs::remove_file(&out);
    Ok(bytes)
}

/// Programmdatei `target` durch `bytes` ersetzen. Die alte wird zur Seite gelegt
/// (eine laufende Datei lässt sich unter Windows umbenennen, aber nicht überschreiben).
pub fn replace_exe(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = target.parent().ok_or("Kein Programmordner")?;
    let tmp = dir.join("luma.update-neu.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("Neue Programmdatei kann nicht geschrieben werden: {e}"))?;
    if std::fs::metadata(&tmp).map(|m| m.len() as usize).ok() != Some(bytes.len()) {
        let _ = std::fs::remove_file(&tmp);
        return Err("Neue Programmdatei ist unvollständig".into());
    }
    let old = dir.join(format!("luma.old-{}.exe", stamp()));
    if target.exists() {
        if let Err(e) = std::fs::rename(target, &old) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Alte Programmdatei lässt sich nicht zur Seite legen: {e}"));
        }
    }
    if let Err(e) = std::fs::rename(&tmp, target) {
        // zurück wie vorher
        let _ = std::fs::rename(&old, target);
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Neue Programmdatei lässt sich nicht ablegen: {e}"));
    }
    Ok(())
}

/// Datei, die dem Hintergrund-Helfer sagt, dass LUMA erneuert wurde (Inhalt: Pfad der neuen Datei).
fn stamp_file() -> PathBuf {
    crate::settings::app_dir().join("update.stamp")
}

/// Wurde LUMA nach `since` (Unix-Sekunden) erneuert? Dann der Pfad der neuen Datei.
pub fn updated_since(since: u64) -> Option<PathBuf> {
    let text = std::fs::read_to_string(stamp_file()).ok()?;
    let (t, path) = text.split_once('\n')?;
    (t.trim().parse::<u64>().ok()? > since).then(|| PathBuf::from(path.trim()))
}

pub fn now() -> u64 {
    stamp()
}

/// Hat der Installer nach `since` gebeten, ein offenes LUMA-Fenster zu schließen, weil er das
/// neue LUMA gleich startet? (Datei `update.restart`, Inhalt: Zeit)
pub fn restart_requested(since: u64) -> bool {
    std::fs::read_to_string(crate::settings::app_dir().join("update.restart")).ok().and_then(|t| t.trim().parse::<u64>().ok()).is_some_and(|t| t > since)
}

/// Version einer LUMA-Programmdatei (aus ihrer Marke).
pub fn file_version(path: &Path) -> Option<String> {
    std::fs::read(path).ok().and_then(|b| version_in(&b, "BUILD"))
}

/// Vom Installer hinterlegte Update-Quelle (`update-source.txt` in `dir`) lesen und die
/// Datei entfernen. Leer oder fehlend: None.
pub fn take_installer_source(dir: &Path) -> Option<String> {
    let f = dir.join("update-source.txt");
    let t = std::fs::read_to_string(&f).ok()?;
    let _ = std::fs::remove_file(&f);
    let t = t.trim().trim_matches('"').trim().to_string();
    (!t.is_empty()).then_some(t)
}

/// Beim normalen Start: Update-Quelle aus dem Installer übernehmen.
pub fn adopt_installer_source(s: &mut crate::settings::Settings) {
    if let Some(src) = take_installer_source(&crate::settings::app_dir()) {
        if src != s.update_source {
            s.update_source = src;
            s.save();
        }
    }
}

/// Update einspielen: die laufende Programmdatei ersetzen. Gibt deren Pfad zurück.
pub fn apply(c: &Candidate) -> Result<PathBuf, String> {
    apply_to(c, true)
}

/// `--update-apply-test <quelle> <bericht.json>`: nur für eine Kopie von LUMA in einem
/// Temp-Ordner. Spielt das Update in diese Kopie ein – ohne Apps-Eintrag und ohne dem
/// Hintergrund-Helfer etwas zu sagen – und schreibt das Ergebnis.
pub fn apply_test(source: &str, out: &Path) -> bool {
    let me = std::env::current_exe().unwrap_or_default();
    let in_temp = me.starts_with(std::env::temp_dir());
    // LUMA_TEST_AS_VERSION: die Kopie gibt sich als ältere Version aus (um ein echtes Update zu prüfen)
    let current = std::env::var("LUMA_TEST_AS_VERSION").ok().filter(|v| parse(v).is_some()).unwrap_or_else(|| VERSION.to_string());
    let found = if in_temp { check_source_as(source, &current) } else { Err("Nur für eine Kopie im Temp-Ordner".into()) };
    let result = found.clone().and_then(|c| if is_newer(&c.version, &current) { apply_to(&c, false) } else { Err(format!("nicht neuer: {}", c.version)) });
    let after = std::fs::read(&me).ok().and_then(|b| version_in(&b, "BUILD"));
    let old_kept = me.parent().and_then(|d| std::fs::read_dir(d).ok()).map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("luma.old-"))).unwrap_or(false);
    let ok = result.is_ok() && after.as_deref() == found.as_ref().ok().map(|c| c.version.as_str()) && old_kept;
    let report = serde_json::json!({
        "running_version": current,
        "source_kind": if github_repo(&effective_source(source)).is_some() { "github" } else { "folder/url/file" },
        "found": found.as_ref().map(|c| serde_json::json!({"version": c.version, "setup": c.setup})).unwrap_or_else(|e| serde_json::json!({"error": e})),
        "applied": result.as_ref().map(|_| true).unwrap_or(false),
        "error": result.err(),
        "file_version_after": after,
        "old_file_kept_aside": old_kept,
        "passed": ok,
    });
    let _ = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap_or_default());
    ok
}

fn apply_to(c: &Candidate, real: bool) -> Result<PathBuf, String> {
    let bytes = program_bytes(c)?;
    let got = inspect_bytes(&bytes, &c.file)?;
    if got.setup || got.version != c.version {
        return Err("Die Programmdatei im Update passt nicht zur erwarteten Version".into());
    }
    let me = std::env::current_exe().map_err(|e| format!("Eigene Programmdatei unbekannt: {e}"))?;
    replace_exe(&me, &bytes)?;
    if !real {
        return Ok(me);
    }
    // Eintrag unter Windows → Apps: neue Version (nur wenn dies die installierte Datei ist)
    #[cfg(windows)]
    if let Some(loc) = crate::uninstall::install_location(crate::uninstall::UNINSTALL_KEY) {
        if me.parent().is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(loc.as_os_str())) {
            let _ = crate::uninstall::reg_set(crate::uninstall::UNINSTALL_KEY, "DisplayVersion", &c.version);
        }
    }
    let _ = std::fs::write(stamp_file(), format!("{}\n{}", stamp(), me.display()));
    Ok(me)
}

/// Neu starten: das erneuerte LUMA wartet, bis dieses Fenster zu ist.
pub fn restart(exe: &Path) {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--after-update");
    if let Some(d) = exe.parent() {
        cmd.current_dir(d);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008); // DETACHED_PROCESS
    }
    let _ = cmd.spawn();
}

/// Alte, zur Seite gelegte Programmdateien und Zwischenspeicher wegräumen (laufende bleiben).
pub fn cleanup() {
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if (n.starts_with("luma.old-") && n.ends_with(".exe")) || n == "luma.update-neu.tmp" {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("luma-update"));
}

/// Für andere bereitstellen: die eigene Programmdatei als `LUMA.exe` in den Ordner legen,
/// wenn dort keine gleich neue oder neuere liegt.
pub fn share_to(folder: &Path) -> Result<String, String> {
    if !folder.is_dir() {
        return Err("Die Update-Quelle ist kein Ordner".into());
    }
    let target = folder.join("LUMA.exe");
    if let Ok(c) = inspect(&target) {
        if !is_newer(VERSION, &c.version) {
            return Err(format!("Im Ordner liegt schon LUMA {}", c.version));
        }
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&me).map_err(|e| format!("Eigene Programmdatei nicht lesbar: {e}"))?;
    let tmp = folder.join("LUMA.exe.neu");
    std::fs::write(&tmp, &bytes).map_err(|e| format!("Schreiben fehlgeschlagen: {e}"))?;
    let _ = std::fs::remove_file(&target);
    std::fs::rename(&tmp, &target).map_err(|e| format!("Ablegen fehlgeschlagen: {e}"))?;
    Ok(format!("LUMA {VERSION} liegt jetzt in {}", folder.display()))
}

/// Was die Update-Karte gerade zeigt.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    /// Quelle geprüft: höchste gefundene Version ist nicht neuer
    UpToDate(String),
    /// Neuere Version gefunden
    Found(Candidate),
    Applying,
    /// Eingespielt: Pfad der erneuerten Programmdatei, Version
    Ready(PathBuf, String),
    Failed(String),
    /// Bereitstellen für andere hat geklappt (Text)
    Shared(String),
}

/// Prüft und spielt im Hintergrund ein; die Oberfläche liest nur `status`.
#[derive(Clone, Default)]
pub struct Updater {
    pub status: Arc<Mutex<Status>>,
}

impl Updater {
    pub fn get(&self) -> Status {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, s: Status) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    /// Arbeit im Hintergrund starten; `busy` (Prüfen/Einspielen) wird erst hier gesetzt.
    /// Bis 3.2.4 setzten die Aufrufer „Prüfen“ schon vorher – dann hielt `run` das für eine
    /// laufende Prüfung und startete nie: LUMA zeigte für immer „Suche nach Updates …“.
    fn run(&self, busy: Status, repaint: impl Fn() + Send + 'static, job: impl FnOnce() -> Status + Send + 'static) -> bool {
        {
            let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(*st, Status::Checking | Status::Applying) {
                return false;
            }
            *st = busy;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let s = job();
            me.set(s);
            repaint();
        });
        true
    }

    /// Quelle (Ordner, Adresse oder Datei) prüfen.
    pub fn check(&self, source: String, repaint: impl Fn() + Send + 'static) {
        self.run(Status::Checking, repaint, move || found(check_source(&source)));
    }

    /// Eine ins Fenster gezogene Datei prüfen.
    pub fn check_file(&self, path: PathBuf, repaint: impl Fn() + Send + 'static) {
        self.run(Status::Checking, repaint, move || found(inspect(&path)));
    }

    pub fn apply(&self, c: Candidate, repaint: impl Fn() + Send + 'static) {
        self.run(Status::Applying, repaint, move || match apply(&c) {
            Ok(p) => Status::Ready(p, c.version.clone()),
            Err(e) => Status::Failed(e),
        });
    }

    pub fn share(&self, folder: PathBuf) {
        self.set(match share_to(&folder) {
            Ok(t) => Status::Shared(t),
            Err(e) => Status::Failed(e),
        });
    }
}

fn found(r: Result<Candidate, String>) -> Status {
    match r {
        Ok(c) if is_newer(&c.version, VERSION) => Status::Found(c),
        Ok(c) => Status::UpToDate(c.version),
        Err(e) => Status::Failed(e),
    }
}

/// Selbsttest ohne die echte Programmdatei: erkennt Marken, ersetzt eine Prüfdatei im
/// Ordner `dir` und legt die alte zur Seite. Gibt (bestanden, Beschreibung) zurück.
pub fn self_check(dir: &Path) -> (bool, String) {
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::create_dir_all(dir);
    let mark = |kind: &str, v: &str| {
        let mut b = b"MZ\x90\x00 test ".to_vec();
        b.extend_from_slice(&pattern(kind));
        b.extend_from_slice(format!("{v};").as_bytes());
        b.extend_from_slice(&[0u8; 64]);
        b
    };
    let old = mark("BUILD", "3.1.9");
    let new = mark("BUILD", "9.9.9");
    let mut setup = mark("SETUP", "9.9.8");
    setup.extend_from_slice(&mark("BUILD", "9.9.8"));
    let target = dir.join("LUMA.exe");
    let src = dir.join("quelle");
    let _ = std::fs::create_dir_all(&src);
    let _ = std::fs::write(&target, &old);
    let _ = std::fs::write(src.join("LUMA.exe"), &new);
    let _ = std::fs::write(src.join("LUMA-Setup.exe"), &setup);
    let _ = std::fs::write(src.join("anderes.exe"), b"MZ kein LUMA");
    let own = std::env::current_exe().ok().and_then(|p| std::fs::read(p).ok()).and_then(|b| version_in(&b, "BUILD"));
    let best = check_source(&src.display().to_string());
    let picked = best.as_ref().map(|c| (c.version.clone(), c.setup)).unwrap_or_default();
    let setup_seen = inspect(&src.join("LUMA-Setup.exe")).map(|c| c.setup && c.version == "9.9.8").unwrap_or(false);
    let rejected = inspect(&src.join("anderes.exe")).is_err();
    let replaced = replace_exe(&target, &new).is_ok() && std::fs::read(&target).ok() == Some(new.clone());
    let old_kept = std::fs::read_dir(dir).map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("luma.old-"))).unwrap_or(false);
    let newer = is_newer("3.10.0", "3.9.9") && !is_newer("3.2.0", "3.2.0") && !is_newer("2.9.9", "3.0.0");
    // Vom Installer hinterlegte Update-Quelle: wird gelesen und danach entfernt
    let _ = std::fs::write(dir.join("update-source.txt"), "  D:\\LUMA-Updates \r\n");
    let from_setup = take_installer_source(dir).as_deref() == Some("D:\\LUMA-Updates") && !dir.join("update-source.txt").exists() && take_installer_source(dir).is_none();
    // Wie der Knopf „Jetzt prüfen“ und eine ins Fenster gezogene Datei: im Hintergrund prüfen
    // und das Ergebnis abwarten (bis 3.2.4 blieb es für immer bei „Suche nach Updates …“).
    let wait = |u: &Updater| {
        let start = std::time::Instant::now();
        while matches!(u.get(), Status::Checking) && start.elapsed() < std::time::Duration::from_secs(10) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        u.get()
    };
    let u = Updater::default();
    u.check(src.display().to_string(), || {});
    let button = matches!(wait(&u), Status::Found(c) if c.version == "9.9.9");
    let u2 = Updater::default();
    u2.check_file(src.join("LUMA.exe"), || {});
    let dropped = matches!(wait(&u2), Status::Found(c) if c.version == "9.9.9");
    let _ = std::fs::remove_dir_all(dir);
    let gh = github_repo(&effective_source("")).as_deref() == Some(GITHUB_REPO)
        && github_repo("https://github.com/a-b/c.d/releases/latest").as_deref() == Some("a-b/c.d")
        && github_repo(r"D:\LUMA-Updates").is_none()
        && github_repo("https://example.com/LUMA.exe").is_none();
    let ok = own.as_deref() == Some(VERSION) && picked == ("9.9.9".to_string(), false) && setup_seen && rejected && replaced && old_kept && newer && from_setup && gh && button && dropped;
    (ok, format!("eigene Marke {own:?}, aus Ordner gewählt {picked:?}, Installer erkannt {setup_seen}, Fremddatei abgelehnt {rejected}, ersetzt {replaced}, alte zur Seite {old_kept}, Versionsvergleich {newer}, Quelle vom Installer {from_setup}, GitHub-Quelle {gh}, Knopf „Jetzt prüfen“ findet es {button}, gezogene Datei erkannt {dropped}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse("3.2.0"), Some((3, 2, 0)));
        assert_eq!(parse("3.2"), None);
        assert!(is_newer("3.10.0", "3.9.0"));
        assert!(!is_newer("3.2.0", "3.2.0"));
    }

    #[test]
    fn marks() {
        let mut b = b"MZ....".to_vec();
        b.extend_from_slice(&pattern("BUILD"));
        b.extend_from_slice(b"x;");
        b.extend_from_slice(&pattern("BUILD"));
        b.extend_from_slice(b"4.5.6;");
        assert_eq!(version_in(&b, "BUILD").as_deref(), Some("4.5.6"));
        assert_eq!(version_in(&b, "SETUP"), None);
    }
}
