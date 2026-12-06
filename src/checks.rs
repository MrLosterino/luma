//! Selbstprüfung: hält fest, ob Dinge, die sich nur mit dem echten League-Client
//! prüfen lassen, bei dir geklappt haben (Auto-Bann/-Pick, Öffnen und Schließen mit
//! League, Mitspieler in der Ranglisten-Auswahl, Rollen auf der Kluft).
//!
//! Gespeichert in `checks.json` im LUMA-Ordner: je Punkt nur Ergebnis, Zeit und ein
//! kurzer Hinweis mit Anzahlen – keine Spielernamen und keine IDs. In Testläufen
//! (Prüfbild, Selbsttest) ist sie aus.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static ENABLED: AtomicBool = AtomicBool::new(false);
static FILE_LOCK: Mutex<()> = Mutex::new(());

/// Die geprüften Punkte: (Schlüssel, Anzeigename).
pub const POINTS: [(&str, &str); 7] = [
    ("auto_open", "LUMA öffnet sich mit League"),
    ("auto_close", "LUMA schließt sich mit League"),
    ("cs_hover", "Auto-Bann/-Pick merkt vor"),
    ("auto_ban", "Auto-Bann legt fest"),
    ("auto_pick", "Auto-Pick legt fest"),
    ("ranked_puuids", "Mitspieler in der Ranglisten-Auswahl"),
    ("sr_roles", "Rollen aus Spielen auf der Kluft"),
];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    /// true = hat geklappt, false = ist fehlgeschlagen
    pub ok: bool,
    /// Kurzer Hinweis (nur Anzahlen und Codes)
    pub detail: String,
    /// Unix-Zeit in Sekunden
    pub when: u64,
    /// Wie oft das Ergebnis schon so ausfiel
    pub count: u32,
}

/// Ab jetzt aufzeichnen (normaler Start und Hintergrund-Helfer, nie in Testläufen).
pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

fn path() -> std::path::PathBuf {
    crate::settings::app_dir().join("checks.json")
}

pub fn load() -> BTreeMap<String, Entry> {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Ergebnis eines Punktes festhalten. Ein Erfolg wird nicht durch einen späteren
/// einzelnen Fehlschlag überschrieben, sondern nur der Fehlschlag gezählt, solange
/// derselbe Punkt schon einmal geklappt hat; ein Fehlschlag wird durch einen Erfolg ersetzt.
pub fn record(key: &str, ok: bool, detail: &str) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let _g = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let e = all.entry(key.to_string()).or_default();
    if e.when > 0 && e.ok == ok {
        e.count = e.count.saturating_add(1);
    } else if e.when > 0 && e.ok && !ok {
        // schon einmal geklappt: den Fehlschlag nur im Hinweis vermerken
        e.detail = format!("{} · zuletzt fehlgeschlagen: {detail}", e.detail.split(" · zuletzt fehlgeschlagen").next().unwrap_or(""));
        let _ = std::fs::write(path(), serde_json::to_string_pretty(&all).unwrap_or_default());
        return;
    } else {
        e.count = 1;
    }
    e.ok = ok;
    e.detail = detail.to_string();
    e.when = now;
    let _ = std::fs::write(path(), serde_json::to_string_pretty(&all).unwrap_or_default());
}

thread_local! {
    static CACHE: std::cell::RefCell<(Option<std::time::Instant>, BTreeMap<String, Entry>)> = const { std::cell::RefCell::new((None, BTreeMap::new())) };
}

/// Für die Anzeige: höchstens alle 3 s neu gelesen.
pub fn cached() -> BTreeMap<String, Entry> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.0.is_none_or(|t| t.elapsed().as_secs() >= 3) {
            *c = (Some(std::time::Instant::now()), load());
        }
        c.1.clone()
    })
}

/// Beispielwerte für Prüfbilder (Testläufe lesen die echte Datei nicht).
pub fn demo() -> BTreeMap<String, Entry> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut m = BTreeMap::new();
    m.insert("auto_open".into(), Entry { ok: true, detail: "beim Start des League-Clients geöffnet".into(), when: now - 3 * 3600, count: 4 });
    m.insert("auto_close".into(), Entry { ok: true, detail: "5 s nach dem Ende des Clients geschlossen".into(), when: now - 2 * 3600, count: 3 });
    m.insert("cs_hover".into(), Entry { ok: true, detail: "Pick: der Client zeigt den vorgemerkten Champion, die Aktion ist noch offen".into(), when: now - 5 * 3600, count: 2 });
    m.insert("auto_pick".into(), Entry { ok: true, detail: "vorgemerkt, dann vom Client festgelegt".into(), when: now - 5 * 3600, count: 2 });
    m
}

/// "vor 3 Std" usw. für eine Unix-Zeit.
pub fn ago(when: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let d = now.saturating_sub(when);
    if d < 3600 {
        format!("vor {} Min", (d / 60).max(1))
    } else if d < 86_400 {
        format!("vor {} Std", d / 3600)
    } else {
        format!("vor {} Tg", d / 86_400)
    }
}
