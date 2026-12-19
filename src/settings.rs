//! Einstellungen: laden, speichern und beim ersten Start aus LUMA übernehmen.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Spiele automatisch annehmen.
    pub auto_accept: bool,
    /// Sekunden warten, bevor angenommen wird (Zeit zum selbst Ablehnen).
    pub accept_delay: f32,
    /// Runenseite automatisch setzen, sobald der Champion feststeht.
    pub auto_runes: bool,
    /// Beschwörerzauber mitsetzen (wenn die Empfehlung welche liefert).
    pub auto_spells: bool,
    /// Flash immer auf diese Taste legen: "D", "F" oder "" (egal).
    pub flash_key: String,
    /// Item-Build automatisch in den Shop schreiben.
    pub auto_items: bool,
    /// "recommended" = wie Blitz in den Empfohlen-Ordner des Spiels,
    /// "itemset" = als Item-Set über den Client (wie LUMA).
    pub item_method: String,
    /// Aktuelle Runenseite ersetzen, wenn kein Platz frei ist.
    pub rune_overwrite_current: bool,
    /// Statistiken der Mitspieler automatisch laden.
    pub auto_player_stats: bool,
    /// Anzahl Spiele für die Spieler-Statistik.
    pub stats_games: u32,
    /// Plattform/Region, z.B. euw1 (nur für die Anzeige).
    pub region: String,
    /// Optionaler eigener Community-Server (aus LUMA), nur lesend.
    pub community_url: String,
    /// Manuell gesetzter Lockfile-Pfad.
    pub lockfile_path: String,
    /// Simulierter Client – nur für Selbsttest und Prüfbild, nie gespeichert.
    #[serde(skip)]
    pub demo: bool,
    /// Einstellungen wurden schon einmal aus LUMA übernommen.
    pub imported_luma: bool,
    /// Mit dem League-Client automatisch öffnen und schließen.
    pub auto_launch: bool,
    /// Zuletzt gesuchte Spieler (Name#TAG), neueste zuerst.
    pub recent_searches: Vec<String>,
    /// In der Championauswahl automatisch bannen (erster freier aus `ban_list`).
    pub auto_ban: bool,
    /// In der Championauswahl automatisch wählen (Rollen-Liste, dann `ANY`).
    pub auto_pick: bool,
    /// Gewählten Champion auch festlegen (sonst nur vorauswählen).
    pub pick_lock: bool,
    /// Sekunden warten, bevor festgelegt wird (Zeit, selbst umzuentscheiden).
    pub pick_lock_delay: f32,
    /// Bann-Wünsche, wichtigster zuerst (Champion-IDs).
    pub ban_list: Vec<i64>,
    /// Pick-Wünsche je Rolle (TOP, JUNGLE, MIDDLE, BOTTOM, UTILITY, ANY), wichtigster zuerst.
    pub pick_lists: std::collections::BTreeMap<String, Vec<i64>>,
    /// Seitenleiste eingeklappt (nur Symbole).
    pub nav_collapsed: bool,
    /// Gruppe "Meta" in der Seitenleiste aufgeklappt.
    pub nav_meta_open: bool,
    /// Sprache der Oberfläche: "de" oder "en".
    pub language: String,
    /// Fenstergröße aus LUMA bis 3.9.0; ab 3.9.1 steht sie mit dem Platz in `window.json`.
    pub window_size: [f32; 2],
    /// Update-Quelle: Ordner (z. B. geteilt), Web-Adresse oder Datei; leer = keine.
    pub update_source: String,
    /// Update-Quelle beim Start prüfen.
    pub update_auto: bool,
    /// Windows-Meldung mit Ton, wenn LUMA im Hintergrund ist (Spiel gefunden, Build gesetzt).
    pub notify_desktop: bool,
    /// Gewählter Build-Stil je Champion (Schlüssel: Champion-Nummer, Wert: „ap“, „crit“ …);
    /// fehlt einer, gilt der Standard.
    pub build_styles: std::collections::HashMap<String, String>,
    /// Farbstimmung aus dem Champion-Bild hinter der Seite.
    pub mood: bool,
    /// Builds und Champion-Zahlen von OP.GG laden.
    pub web_builds: bool,
    /// Spieldaten laufend aktualisieren, solange LUMA offen ist, und in welchem Abstand (Stunden).
    pub keep_fresh: bool,
    pub fresh_hours: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_accept: true,
            accept_delay: 0.0,
            auto_runes: true,
            auto_spells: true,
            flash_key: String::new(),
            auto_items: true,
            item_method: "recommended".into(),
            rune_overwrite_current: false,
            auto_player_stats: true,
            stats_games: 20,
            region: "euw1".into(),
            community_url: String::new(),
            lockfile_path: String::new(),
            demo: false,
            imported_luma: false,
            auto_launch: true,
            recent_searches: Vec::new(),
            auto_ban: false,
            auto_pick: false,
            pick_lock: true,
            pick_lock_delay: 3.0,
            ban_list: Vec::new(),
            pick_lists: Default::default(),
            nav_collapsed: false,
            nav_meta_open: false,
            language: system_language().into(),
            window_size: [0.0, 0.0],
            update_source: String::new(),
            update_auto: true,
            notify_desktop: true,
            build_styles: Default::default(),
            mood: true,
            web_builds: true,
            keep_fresh: true,
            fresh_hours: crate::freshen::DEFAULT_HOURS,
        }
    }
}

pub fn app_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    let dir = base.join("LUMA Companion");
    // Daten aus dem früheren Namen übernehmen
    let old = base.join("RiftCompanion");
    if !dir.exists() && old.exists() {
        let _ = std::fs::rename(&old, &dir);
    }
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn luma_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from)?;
    let dir = base.join("LUMA");
    dir.exists().then_some(dir)
}

fn settings_path() -> PathBuf {
    app_dir().join("settings.json")
}

/// Im Selbsttest an: dann wird nichts gespeichert, die echten Einstellungen bleiben unberührt.
pub static TESTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl Settings {
    pub fn load() -> Self {
        let mut s: Settings = std::fs::read_to_string(settings_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        if !s.imported_luma {
            s.import_luma();
            s.imported_luma = true;
            s.save();
        }
        s
    }

    /// Nur lesen (ohne Übernahme aus LUMA und ohne zu speichern).
    pub fn load_quiet() -> Self {
        std::fs::read_to_string(settings_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if TESTING.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let path = settings_path();
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    /// Übernimmt die passenden Einstellungen aus der eigenen LUMA-Installation
    /// (%APPDATA%\LUMA\config.json). Der Riot-API-Key wird bewusst nicht gelesen.
    pub fn import_luma(&mut self) {
        let Some(dir) = luma_dir() else { return };
        let Ok(text) = std::fs::read_to_string(dir.join("config.json")) else { return };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
        if let Some(b) = v.get("auto_accept").and_then(|x| x.as_bool()) {
            self.auto_accept = b;
        }
        if let Some(f) = v.get("accept_delay").and_then(|x| x.as_f64()) {
            self.accept_delay = f.clamp(0.0, 8.0) as f32;
        }
        if let Some(b) = v.get("auto_apply_runes").and_then(|x| x.as_bool()) {
            self.auto_runes = b;
        }
        if let Some(b) = v.get("rune_overwrite_current").and_then(|x| x.as_bool()) {
            self.rune_overwrite_current = b;
        }
        if let Some(s) = v.get("riot_platform").and_then(|x| x.as_str()) {
            if !s.is_empty() {
                self.region = s.to_string();
            }
        }
        if let Some(s) = v.get("community_url").and_then(|x| x.as_str()) {
            self.community_url = s.to_string();
        }
        if let Some(s) = v.get("lockfile_path").and_then(|x| x.as_str()) {
            self.lockfile_path = s.to_string();
        }
    }
}

/// Sprache der Windows-Oberfläche: "de" bei Deutsch, sonst "en".
#[cfg(windows)]
pub fn system_language() -> &'static str {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // Primäre Sprach-ID 0x07 = Deutsch
    if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x07 { "de" } else { "en" }
}

#[cfg(not(windows))]
pub fn system_language() -> &'static str {
    "de"
}
