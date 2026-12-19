//! LUMA – ein eigener League-of-Legends-Begleiter:
//! Spiele automatisch annehmen, Runen/Zauber/Items setzen und alle Mitspieler
//! mit Statistik direkt im Fenster anzeigen.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archive;
mod autolaunch;
mod builds;
mod champselect;
mod checks;
mod ddragon;
mod find;
mod freshen;
mod gamedata;
mod history;
mod i18n;
mod icon_art;
mod icons;
mod lcu;
mod meta;
mod mock;
mod monitor;
mod news;
mod notify;
mod party;
mod queue;
mod settings;
mod stats;
mod ui;
#[cfg(windows)]
mod uninstall;
mod update;
mod webbuilds;
mod window;
#[cfg(windows)]
mod winproc;

use eframe::egui;
use monitor::{Monitor, Shared, StatsState};
use serde_json::json;
use settings::Settings;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Programmversion (aus Cargo.toml).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Langer Name, wie in deinem LUMA.
pub const TAGLINE: &str = "League Utility & Match Assistant";

struct Args {
    screenshot: Option<PathBuf>,
    self_test: Option<PathBuf>,
    /// Hintergrund-Helfer ohne Fenster (Autostart).
    watch: bool,
    /// Vom Helfer geöffnet, weil der League-Client gestartet wurde.
    auto: bool,
}

fn parse_args() -> Args {
    let mut a = Args { screenshot: None, self_test: None, watch: false, auto: false };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--screenshot" => a.screenshot = it.next().map(PathBuf::from),
            "--self-test" => a.self_test = it.next().map(PathBuf::from),
            "--watch" => a.watch = true,
            "--auto" => a.auto = true,
            _ => {}
        }
    }
    a
}

fn main() {
    let args = parse_args();
    // Aus Windows → Apps → LUMA → Deinstallieren
    #[cfg(windows)]
    if std::env::args().any(|a| a == "--uninstall") {
        i18n::set_language(&settings::Settings::load_quiet().language);
        uninstall::run();
        return;
    }
    // Prüf-Deinstallation für den Installer-Test (eigener Schlüssel und Ordner)
    #[cfg(windows)]
    {
        let all: Vec<String> = std::env::args().collect();
        if let Some(i) = all.iter().position(|a| a == "--uninstall-test") {
            if let Some(key) = all.get(i + 1) {
                uninstall::run_test(key, &all[i + 2..]);
            }
            return;
        }
    }
    // Hintergrund-Helfer: öffnet LUMA, sobald der League-Client startet.
    #[cfg(windows)]
    if args.watch {
        checks::enable();
        autolaunch::run_watcher(std::env::args().any(|a| a == "--after-update"));
        return;
    }
    // Sprache vor dem Laden der Spieldaten festlegen (Namen kommen in dieser Sprache).
    i18n::set_language(&std::env::var("LUMA_LANG").unwrap_or_else(|_| settings::Settings::load_quiet().language));
    // Spieldaten (Namen, Bilder) im Hintergrund laden; bis dahin gibt es eingebaute Daten.
    std::thread::spawn(ddragon::load_blocking);
    let running_update = args.screenshot.is_none() && args.self_test.is_none() && settings::Settings::load_quiet().keep_fresh;
    std::thread::spawn(if running_update { gamedata::load_saved } else { gamedata::load_blocking });

    // Diagnose: --probe <exe-name> <out.json> testet die Prozess-Erkennung (wie Blitz)
    #[cfg(windows)]
    {
        let all: Vec<String> = std::env::args().collect();
        if let Some(i) = all.iter().position(|a| a == "--probe") {
            let name = all.get(i + 1).cloned().unwrap_or_default();
            let out = all.get(i + 2).cloned().unwrap_or_else(|| "probe.json".into());
            let pid = winproc::find_process_id(&name);
            let cmd = pid.and_then(winproc::process_command_line);
            let report = json!({
                "process": name,
                "pid": pid,
                "path": pid.and_then(winproc::process_path).map(|p| p.display().to_string()),
                "command_line_chars": cmd.as_ref().map(|c| c.chars().count()),
                "command_line_start": cmd.as_ref().map(|c| c.chars().take(60).collect::<String>()),
                "listening_port": pid.and_then(winproc::listening_port),
                "autostart": autolaunch::autostart_command(),
                "league_dirs": lcu::league_dirs().iter().map(|d| d.display().to_string()).collect::<Vec<_>>(),
            });
            let _ = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap_or_default());
            return;
        }
    }
    // Diagnose mit dem echten Client (nur lesen; notiert Feldnamen und Anzahlen, keine Namen):
    // --lcu-check <out.json>
    {
        let all: Vec<String> = std::env::args().collect();
        if let Some(i) = all.iter().position(|a| a == "--lcu-watch") {
            let out = all.get(i + 1).cloned().unwrap_or_else(|| "lcu-watch.json".into());
            let minutes = all.get(i + 2).and_then(|m| m.parse().ok()).unwrap_or(120);
            lcu_watch(&out, minutes);
            return;
        }
        if let Some(i) = all.iter().position(|a| a == "--notify-test") {
            let out = all.get(i + 1).cloned().unwrap_or_else(|| "notify-test.json".into());
            std::process::exit(if notify::test(std::path::Path::new(&out)) { 0 } else { 1 });
        }
        if let Some(i) = all.iter().position(|a| a == "--update-apply-test") {
            let src = all.get(i + 1).cloned().unwrap_or_default();
            let out = all.get(i + 2).cloned().unwrap_or_else(|| "update-test.json".into());
            std::process::exit(if update::apply_test(&src, std::path::Path::new(&out)) { 0 } else { 1 });
        }
        if let Some(i) = all.iter().position(|a| a == "--lcu-check") {
            let out = all.get(i + 1).cloned().unwrap_or_else(|| "lcu-check.json".into());
            let report = lcu_check(&Settings::load_quiet());
            let _ = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap_or_default());
            return;
        }
    }
    if let Some(out) = args.self_test {
        let ok = self_test(&out);
        std::process::exit(if ok { 0 } else { 1 });
    }

    let mut settings = Settings::load();
    let screenshot = args.screenshot.clone();
    let test_run = screenshot.is_some();
    // Nur ein LUMA-Fenster gleichzeitig; Autostart-Eintrag und Helfer passend zur Einstellung.
    #[cfg(windows)]
    let _window_lock = if test_run {
        None
    } else {
        // Nach einem Update: warten, bis das alte Fenster zu ist
        let lock = if std::env::args().any(|a| a == "--after-update") { autolaunch::wait_for_lock(false) } else { autolaunch::single_instance(false) };
        let Some(lock) = lock else { return };
        autolaunch::apply(settings.auto_launch);
        // zur Seite gelegte alte Programmdateien wegräumen
        update::cleanup();
        // Update-Ordner, den der Installer mitgegeben hat
        update::adopt_installer_source(&mut settings);
        Some(lock)
    };
    if !test_run {
        checks::enable();
        // Vom Hintergrund-Helfer beim Start des League-Clients geöffnet
        if args.auto {
            checks::record("auto_open", true, "beim Start des League-Clients geöffnet");
        }
    }
    webbuilds::set_enabled(settings.web_builds);
    freshen::configure(settings.keep_fresh, settings.fresh_hours);
    let (speed, start_in_game) = if screenshot.is_some() {
        settings.demo = true;
        // Prüfbild der Seitenleiste: LUMA_SHOT_NAV=collapsed | meta
        let nav = std::env::var("LUMA_SHOT_NAV").unwrap_or_default();
        settings.nav_collapsed = nav == "collapsed";
        settings.nav_meta_open = nav == "meta";
        // Prüfbild der Startseite vor dem Spiel (Lobby/Suche): LUMA_SHOT_IDLE=1
        if std::env::var("LUMA_SHOT_IDLE").as_deref() == Ok("1") {
            (0.15, false)
        } else {
            (12.0, true)
        }
    } else {
        settings.demo = false;
        (1.0, false)
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(format!("LUMA {VERSION} – {TAGLINE}"))
        .with_icon(Arc::new(egui::IconData { rgba: icon_art::rgba(64), width: 64, height: 64 }))
        .with_inner_size(window_size(&settings, screenshot.is_some()))
        .with_min_inner_size([980.0, 620.0]);
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let place = window::load(test_run);

    let _ = eframe::run_native(
        "LUMA",
        options,
        Box::new(move |cc| {
            #[cfg(windows)]
            if let Some(hwnd) = window::find(&format!("LUMA {VERSION} – {TAGLINE}")) {
                winproc::color_title_bar(hwnd);
                // Dort öffnen, wo LUMA zuletzt geschlossen wurde
                if let Some(p) = &place {
                    window::restore(hwnd, p);
                    if p.maximized {
                        cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                    }
                }
            }
            let shared = Arc::new(Mutex::new(Shared::default()));
            let (tx, rx) = channel();
            let ctx = cc.egui_ctx.clone();
            Monitor::new(shared.clone(), settings.clone(), speed, start_in_game).spawn(rx, move || ctx.request_repaint());
            let app = ui::App::new(&cc.egui_ctx, shared, tx, settings, screenshot);
            if !test_run {
                freshen::start(app.shared_state());
                // Schließt LUMA, wenn der League-Client beendet wurde.
                let flag = app.auto_launch_flag();
                let ctx = cc.egui_ctx.clone();
                autolaunch::watch_for_client_exit(app.close_flag(), move || flag.load(std::sync::atomic::Ordering::SeqCst), move || ctx.request_repaint());
            }
            Ok(Box::new(app))
        }),
    );
}

/// Startgröße ohne gemerkten Platz: die aus LUMA bis 3.9.0, sonst groß (1520 × 940), aber nie
/// größer als der Bildschirm (Arbeitsbereich ohne Taskleiste, in Punkten).
fn window_size(settings: &Settings, test: bool) -> [f32; 2] {
    let (sw, sh) = screen_points().unwrap_or((1920.0, 1040.0));
    // Prüfbilder in einer bestimmten Größe: LUMA_SHOT_SIZE=1274x720
    if test {
        if let Some((w, h)) = std::env::var("LUMA_SHOT_SIZE").ok().and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))) {
            return [w.max(980.0), h.max(620.0)];
        }
    }
    let [w, h] = if !test && settings.window_size[0] >= 980.0 && settings.window_size[1] >= 620.0 { settings.window_size } else { [1520.0, 940.0] };
    [w.min((sw - 40.0).max(980.0)), h.min((sh - 40.0).max(620.0))]
}

#[cfg(windows)]
fn screen_points() -> Option<(f32, f32)> {
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
        fn GetDpiForSystem() -> u32;
    }
    // SM_CXFULLSCREEN / SM_CYFULLSCREEN: Arbeitsbereich des Hauptbildschirms
    let (w, h, dpi) = unsafe { (GetSystemMetrics(16), GetSystemMetrics(17), GetDpiForSystem()) };
    if w <= 0 || h <= 0 {
        return None;
    }
    let scale = dpi.max(96) as f32 / 96.0;
    Some((w as f32 / scale, h as f32 / scale))
}

#[cfg(not(windows))]
fn screen_points() -> Option<(f32, f32)> {
    None
}

/// Selbsttest ohne Fenster: simulierter Client im Zeitraffer.
fn self_test(out: &PathBuf) -> bool {
    settings::TESTING.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut settings = Settings::default();
    settings.demo = true;
    settings.auto_accept = true;
    settings.accept_delay = 0.0;
    let shared = Arc::new(Mutex::new(Shared::default()));
    let (tx, rx) = channel();
    Monitor::new(shared.clone(), settings.clone(), 15.0, false).spawn(rx, || {});

    // Warten, bis das simulierte Spiel läuft und alle Statistiken geladen sind.
    let start = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let s = shared.lock().unwrap();
        let loaded = s.stats.values().filter(|v| matches!(v, StatsState::Ready(_))).count();
        let in_game = s.phase == "InProgress" && s.team.len() + s.enemies.len() >= 10;
        if (in_game && loaded >= 10 && s.counters.item_builds > 0) || start.elapsed() > Duration::from_secs(60) {
            break;
        }
    }
    let s = shared.lock().unwrap().clone();

    // move: die Phasen laufen in der richtigen Reihenfolge durch
    let want = ["Lobby", "Matchmaking", "ReadyCheck", "ChampSelect", "InProgress"];
    let mut idx = 0;
    for p in &s.counters.phases {
        if idx < want.len() && p == want[idx] {
            idx += 1;
        }
    }
    let move_ok = idx == want.len();
    let move_detail = format!("Phasen: {}", s.counters.phases.join(" → "));

    // act: angenommen, Runen, Zauber, Items gesetzt
    let c = &s.counters;
    let (pb_ok, pb_detail) = pick_ban_check();
    // Update: Marken erkennen, Prüfdatei in einem Temp-Ordner ersetzen (nie die echte Datei)
    let (up_ok, up_detail) = update::self_check(&std::env::temp_dir().join("luma-update-selftest"));
    // Windows-Meldungen: „Spiel gefunden“ und „Build gesetzt“ ausgelöst (Demo: nur gezählt)
    // ganze Mayhem-Spiele der Mitspieler nachgeladen (alle zehn Spieler mit Augmenten)
    // ab 3.4.1: ganze Spiele aller Modi (Kluft, ARAM, Arena kommen dazu)
    let per_mode: Vec<usize> = {
        let db = s.db.lock().unwrap();
        ["SR", "ARAM", "KIWI", "ARENA"].iter().map(|g| db.samples.iter().filter(|x| x.g == *g).count()).collect()
    };
    // Daten-Sammler: mindestens eine Runde mit gelesenen Verläufen
    let act_ok = c.crawl_rounds >= 1 && c.crawled_players >= 1 && per_mode.iter().all(|n| *n > 0) && c.harvested_games >= 1 && c.harvested_samples >= 1 && c.accepted >= 1 && c.rune_pages >= 1 && c.spells >= 1 && c.item_builds >= 1 && pb_ok && up_ok && c.notices >= 2;
    let act_detail = format!(
        "ganze Spiele ausgewertet {} (+{} Spieler-Builds), Builds je Modus (Kluft, ARAM, Mayhem, Arena) {:?}, Daten-Sammler: Runden {}, gelesene Verläufe {}; angenommen {}, Runenseiten {}, Zauber {}, Item-Builds {}, Statistiken {}, Windows-Meldungen {}; {}; Update: {}",
        c.harvested_games, c.harvested_samples, per_mode, c.crawl_rounds, c.crawled_players, c.accepted, c.rune_pages, c.spells, c.item_builds, c.stats_loaded, c.notices, pb_detail, up_detail
    );

    // hud: die Oberfläche einmal ohne Fenster zeichnen und zählen, was sichtbar ist
    let ctx = egui::Context::default();
    let mut app = ui::App::new(&ctx, shared.clone(), tx.clone(), settings.clone(), None);
    // die Prüfung misst die Animationen, auch wenn sie in Windows ausgeschaltet sind
    ui::REDUCED_MOTION.store(false, std::sync::atomic::Ordering::Relaxed);
    let raw = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 820.0))),
        ..Default::default()
    };
    for _ in 0..3 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let live = app.drawn.clone();
    // Build-Stile: ein Champion mit mehreren Stilen, jeder Build nur mit passenden Items;
    // dann für den eigenen Champion einen anderen Stil wählen → Items im neuen Stil gesetzt.
    let styles_detail;
    let mut test_champ: Option<(i64, builds::ItemPlan)> = None;
    let styles_ok = {
        let db = shared.lock().unwrap().db.clone();
        let db = db.lock().unwrap();
        let mut champs: Vec<i64> = db.samples.iter().filter(|x| x.g == "KIWI").map(|x| x.c).collect();
        champs.sort();
        champs.dedup();
        let multi: Vec<(i64, builds::ItemPlan)> = champs.iter().map(|c| (*c, db.recommend(*c, "KIWI"))).filter(|(_, p)| p.styles.len() >= 2).collect();
        let fits_all = |p: &builds::ItemPlan| {
            let st = p.style.unwrap();
            p.core.iter().chain(&p.situational).all(|i| ddragon::item(i.id).is_some_and(|it| st.fits(&it)))
        };
        let mut checked = 0;
        let mut ok = !multi.is_empty();
        for (c, p) in multi.iter().take(12) {
            ok &= fits_all(p) && p.style == p.standard;
            for o in p.styles.iter().skip(1) {
                let alt = db.recommend_style(*c, "KIWI", Some(o.style));
                ok &= alt.style == Some(o.style) && alt.custom_style() && !alt.core.is_empty() && fits_all(&alt) && !alt.standard_core.is_empty();
                checked += 1;
            }
        }
        let sample: Vec<String> = multi.iter().take(4).map(|(c, p)| format!("{} {}", ddragon::champion_name(*c), p.styles.iter().map(|o| o.style.label()).collect::<Vec<_>>().join("/"))).collect();
        styles_detail = format!("Champions mit mehreren Stilen {}, geprüfte andere Stile {}, z. B. {}", multi.len(), checked, sample.join(", "));
        test_champ = multi.first().map(|(c, p)| (*c, p.clone()));
        ok && checked >= 1
    };
    // eigenen Champion umstellen (nur im Demo-Client und im Speicher des Prüf-Monitors)
    // Hat der eigene Demo-Champion nur einen Stil, kurz einen gesetzten Build mit mehreren
    // Stilen vorgeben (nur im Speicher; danach wieder der echte).
    let real_build = shared.lock().unwrap().build.clone();
    if !real_build.as_ref().and_then(|b| b.items.as_ref()).is_some_and(|p| p.styles.len() >= 2) {
        if let (Some(rb), Some((c, p))) = (&real_build, &test_champ) {
            let mut fake = rb.clone();
            fake.champion = *c;
            fake.group = "KIWI".into();
            fake.items = Some(p.clone());
            fake.applied = true;
            fake.info_only = false;
            shared.lock().unwrap().build = Some(fake);
        }
    }
    let (style_cmd_ok, style_cmd_detail) = {
        let b = shared.lock().unwrap().build.clone();
        match b.as_ref().and_then(|b| b.items.as_ref().map(|p| (b.champion, p.clone()))) {
            Some((champ, p)) if p.styles.len() >= 2 => {
                let alt = p.styles[1].style;
                let before = shared.lock().unwrap().counters.item_builds;
                let _ = tx.send(monitor::Cmd::BuildStyle { champ, style: Some(alt.key().into()) });
                let start = Instant::now();
                let mut got = false;
                while start.elapsed() < Duration::from_secs(10) && !got {
                    std::thread::sleep(Duration::from_millis(50));
                    let sh = shared.lock().unwrap();
                    got = sh.build.as_ref().and_then(|b| b.items.as_ref()).is_some_and(|p| p.style == Some(alt)) && sh.counters.style_changes >= 1;
                }
                let after = shared.lock().unwrap().counters.item_builds;
                app.settings.build_styles.insert(champ.to_string(), alt.key().into());
                for _ in 0..3 {
                    ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
                }
                let shown = (app.drawn.style_chips, app.drawn.standard_row);
                // zurück zum Standard
                let _ = tx.send(monitor::Cmd::BuildStyle { champ, style: None });
                app.settings.build_styles.remove(&champ.to_string());
                let start = Instant::now();
                let mut back = false;
                while start.elapsed() < Duration::from_secs(10) && !back {
                    std::thread::sleep(Duration::from_millis(50));
                    back = shared.lock().unwrap().build.as_ref().and_then(|b| b.items.as_ref()).is_some_and(|p| !p.custom_style());
                }
                let rewritten = after > before;
                (got && back && rewritten && shown.0 >= 2 && shown.1, format!("eigener Champion {}: Stil {} gewählt {}, Items neu gesetzt {}, Chips {}, Standard-Zeile {}, zurück zum Standard {}", ddragon::champion_name(champ), alt.label(), got, rewritten, shown.0, shown.1, back))
            }
            _ => (false, "kein Build mit mehreren Stilen zum Wählen".to_string()),
        }
    };
    shared.lock().unwrap().build = real_build;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    // Spieler anklicken → Statistik erscheint eingebettet
    app.selected = s.team.iter().find(|t| !t.is_me).map(|t| (t.puuid.clone(), t.name.clone()));
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let detail = app.drawn.detail;

    // Suchseite ohne Ergebnis: Suchfeld mittig und die Spieler des laufenden Spiels als Karten.
    app.page = ui::Page::Search;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let search_home = (app.drawn.search_home, app.drawn.search_cards);
    // Spielersuche im Programm: Riot-ID suchen, ein Spiel aufklappen → alle zehn Spieler.
    let _ = tx.send(monitor::Cmd::Search("Kaffeesatz#1337".into()));
    let start = Instant::now();
    let mut found: Option<(String, i64)> = None;
    while found.is_none() && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(100));
        let sh = shared.lock().unwrap();
        if let Some((_, Some(puuid), None)) = &sh.search {
            if let Some(StatsState::Ready(p)) = sh.stats.get(puuid) {
                found = p.games.first().map(|g| (puuid.clone(), g.game_id));
            }
        }
    }
    let mut board_rows = 0;
    let mut links = 0;
    if let Some((_, game)) = &found {
        let _ = tx.send(monitor::Cmd::LoadGame(*game));
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(100));
            if matches!(shared.lock().unwrap().games.get(game), Some(monitor::GameState::Ready(_))) {
                break;
            }
        }
        app.page = ui::Page::Search;
        app.open_game = Some(*game);
        for _ in 0..2 {
            ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
        }
        board_rows = app.drawn.scoreboard_rows;
        links = app.drawn.player_links;
    }
    // „Neue Suche“: Ergebnis verwerfen → wieder die Startansicht
    let _ = tx.send(monitor::Cmd::ClearSearch);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) && shared.lock().unwrap().search.is_some() {
        std::thread::sleep(Duration::from_millis(20));
    }
    app.open_game = None;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let search_back = app.drawn.search_home;
    let search_ok = found.is_some() && board_rows >= 10 && links >= 10 && search_home.0 && search_home.1 >= 9 && search_back;

    // Profilseite: eigenes Konto mit 40 Spielen (2 Blöcke à 20), LP-Verlauf,
    // nachgeladenen ganzen Spielen und allen drei Reitern.
    app.page = ui::Page::Profile;
    app.open_game = None;
    app.profile_tab = 0;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let start = Instant::now();
    let (mut my_games, mut lp_points, mut details) = (0, 0, 0);
    while start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(100));
        let sh = shared.lock().unwrap();
        if let Some(StatsState::Ready(p)) = sh.stats.get(&sh.me_puuid) {
            my_games = p.games.len();
            lp_points = p.lp_history.len();
            details = p.games.iter().filter(|g| matches!(sh.games.get(&g.game_id), Some(monitor::GameState::Ready(_)))).count();
            if details >= monitor::PROFILE_DETAIL_GAMES {
                break;
            }
        }
    }
    let mut prof = [ui::DrawStats::default(), ui::DrawStats::default(), ui::DrawStats::default()];
    for (tab, slot) in prof.iter_mut().enumerate() {
        app.profile_tab = tab as u8;
        for _ in 0..2 {
            ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
        }
        *slot = app.drawn.clone();
    }
    // Aktualisieren: die Seite bleibt stehen (alte Statistik sichtbar), bis die neue da ist.
    app.profile_tab = 0;
    let (me, me_name) = {
        let sh = shared.lock().unwrap();
        (sh.me_puuid.clone(), sh.me_name.clone())
    };
    let _ = tx.send(monitor::Cmd::LoadStats { puuid: me.clone(), name: me_name, force: true });
    let start = Instant::now();
    let (mut kept, mut min_cards, mut refreshed) = (true, usize::MAX, false);
    while start.elapsed() < Duration::from_secs(20) {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
        min_cards = min_cards.min(app.drawn.match_cards);
        {
            let sh = shared.lock().unwrap();
            kept &= matches!(sh.stats.get(&me), Some(StatsState::Ready(_)));
            if sh.refreshed.contains_key(&me) && !sh.refreshing.contains(&me) {
                refreshed = true;
            }
        }
        if refreshed {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let refresh_ok = kept && refreshed && min_cards >= 10;

    let profile_ok = prof[0].profile
        && prof[0].profile_sections >= 7
        && prof[0].match_cards >= 10
        && prof[1].pool_cards >= 2
        && prof[2].lp_chart
        && my_games >= stats::HISTORY_CHUNK as usize
        && lp_points >= 2
        && details >= monitor::PROFILE_DETAIL_GAMES
        && refresh_ok
        && prof[0].last_game_card
        && prof[0].stat_icons >= 4
        && prof[0].form_section;
    // „Kennst du schon“: mit den geladenen eigenen Spielen zeigt die Spielerliste, wen du kennst
    app.page = ui::Page::Live;
    for _ in 0..3 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let known_rows = app.drawn.known_rows;
    // Startseite vor dem Spiel: nur Status und Profilkopf (kein „Letztes Spiel“, kein „Heute“, keine Spiele)
    app.test_phase = Some("Lobby".into());
    for _ in 0..3 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let idle = (app.drawn.idle_profile, app.drawn.last_game_card, app.drawn.today_card, app.drawn.match_cards);
    app.test_phase = None;
    let idle_ok = idle == (true, false, false, 0);

    // Meta-Seiten: jede einmal zeichnen (TFT und News brauchen Internet und zählen nur mit)
    let mut meta = Vec::new();
    for page in [ui::Page::TierList, ui::Page::Augments, ui::Page::Tft, ui::Page::News, ui::Page::PickBan] {
        app.page = page;
        for _ in 0..2 {
            ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
        }
        meta.push(app.drawn.clone());
    }
    let meta_ok = meta.iter().all(|d| d.meta_page) && meta[4].pickban_lists >= 2;
    // Bibliotheken: Suche verzeiht Tippfehler und Kürzel, Tier-Tabelle, Ziehen und Ablegen
    let first = |q: &str| find::champions(q).first().map(|c| c.1.clone()).unwrap_or_default();
    let searches = [("yasou", "Yasuo"), ("kaisa", "Kai'Sa"), ("misfortune", "Miss Fortune"), ("lux", "Lux")].iter().filter(|(q, n)| first(q) == *n).count();
    app.page = ui::Page::TierList;
    app.meta.tier_table = true;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let table_rows = app.drawn.table_rows;
    app.meta.tier_table = false;
    app.page = ui::Page::PickBan;
    let bans_before = app.settings.ban_list.clone();
    app.settings.ban_list = vec![238, 157, 555];
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let chips = app.drawn.drag_chips.clone();
    if chips.len() >= 3 {
        // ersten Champion mit der Maus hinter den dritten ziehen
        let (from, to) = (chips[0], chips[2] + egui::vec2(40.0, 0.0));
        let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let mut frame = |events: Vec<egui::Event>| {
            let mut i = raw();
            i.events = events;
            ctx.run_ui(i, |ui| app.draw(ui)).textures_delta.clear();
        };
        frame(vec![egui::Event::PointerMoved(from)]);
        frame(vec![button(from, true)]);
        for k in 1..=20 {
            frame(vec![egui::Event::PointerMoved(from + (to - from) * (k as f32 / 20.0))]);
        }
        frame(vec![button(to, false)]);
        for _ in 0..30 {
            frame(Vec::new());
        }
        frame(vec![egui::Event::PointerGone]);
    }
    let dragged = app.settings.ban_list.clone();
    app.settings.ban_list = bans_before;
    let libs = (searches, table_rows, chips.len(), dragged.clone());
    let libs_ok = searches == 4 && table_rows >= 10 && dragged == [157, 555, 238];
    // Ruhig bleiben: nach einer Pause ohne Zeichnen und beim Eintreffen neuer Daten
    // darf nichts neu einblenden (früher blendete dann die ganze Seite neu ein).
    let timed = |t: f64| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 820.0))),
        time: Some(t),
        ..Default::default()
    };
    let mut clock = ctx.input(|i| i.time) + 1.0;
    let mut calm = Vec::new();
    for page in [ui::Page::Live, ui::Page::Profile, ui::Page::TierList] {
        app.page = page;
        for _ in 0..80 {
            clock += 0.05;
            ctx.run_ui(timed(clock), |ui| app.draw(ui)).textures_delta.clear();
        }
        let settled = app.drawn.animating;
        clock += 8.0; // 8 s nichts gezeichnet
        ctx.run_ui(timed(clock), |ui| app.draw(ui)).textures_delta.clear();
        let after_idle = app.drawn.animating;
        // neue Daten: eigene Statistik neu laden, dann nach einer Pause zeichnen
        let (me, me_name) = {
            let sh = shared.lock().unwrap();
            (sh.me_puuid.clone(), sh.me_name.clone())
        };
        let before = shared.lock().unwrap().refreshed.get(&me).copied();
        let _ = tx.send(monitor::Cmd::LoadStats { puuid: me.clone(), name: me_name, force: true });
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) && shared.lock().unwrap().refreshed.get(&me).copied() == before {
            std::thread::sleep(Duration::from_millis(50));
        }
        clock += 3.0;
        ctx.run_ui(timed(clock), |ui| app.draw(ui)).textures_delta.clear();
        let after_data = app.drawn.animating;
        calm.push((settled, after_idle, after_data));
    }
    let calm_ok = calm.iter().all(|c| c.1 == 0 && c.2 == 0);
    // Partys: Demo hat dich + 1 Mitspieler in der Lobby, ein Duo im eigenen Team (gemeinsame
    // Spiele) und ein Trio bei den Gegnern → 7 markierte Zeilen in 3 Farben.
    let parties = party::detect(&shared.lock().unwrap());
    let party_colors: std::collections::HashSet<usize> = parties.values().map(|p| p.color).collect();
    let party_ok = live.party_rows >= 7 && parties.len() == 7 && party_colors.len() == 3;
    // Leistung: reine Zierde (Puls, Atmen) zeichnet im Hintergrund nicht dauernd neu,
    // bei aktivem Fenster schon. Danach eine Kurzmeldung („✓ …“) unten rechts.
    let focus = |t: f64, f: bool| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 820.0))),
        time: Some(t),
        focused: f,
        ..Default::default()
    };
    app.page = ui::Page::Live;
    let mut decor = Vec::new();
    for f in [false, true] {
        let before = ui::DECOR_REPAINTS.load(std::sync::atomic::Ordering::Relaxed);
        for _ in 0..10 {
            clock += 0.05;
            ctx.run_ui(focus(clock, f), |ui| app.draw(ui)).textures_delta.clear();
        }
        decor.push(ui::DECOR_REPAINTS.load(std::sync::atomic::Ordering::Relaxed) - before);
    }
    let decor_ok = decor[0] == 0 && decor[1] > 0;
    shared.lock().unwrap().push_log("✓ Selbsttest: Kurzmeldung");
    clock += 0.05;
    ctx.run_ui(timed(clock), |ui| app.draw(ui)).textures_delta.clear();
    let toasts = app.drawn.toasts;
    clock += 6.0;
    ctx.run_ui(timed(clock), |ui| app.draw(ui)).textures_delta.clear();
    let toasts_after = app.drawn.toasts;
    let toasts_ok = toasts >= 1 && toasts_after == 0;
    // Seitenleiste: aufgeräumt 5 Hauptpunkte (Meta zu), Meta-Seite hält ihre Gruppe offen,
    // eingeklappt nur Symbole. Nur am Prüf-App-Objekt gesetzt, nichts wird gespeichert.
    let mut nav = Vec::new();
    let mut nav_icons = Vec::new();
    for (page, collapsed) in [(ui::Page::Live, false), (ui::Page::TierList, false), (ui::Page::Live, true)] {
        app.page = page;
        app.settings.nav_meta_open = false;
        app.settings.nav_collapsed = collapsed;
        for _ in 0..20 {
            clock += 0.05;
            ctx.run_ui(timed(clock), |ui| app.draw(ui)).textures_delta.clear();
        }
        nav.push((app.drawn.nav_items, app.drawn.nav_collapsed));
        nav_icons.push(app.drawn.nav_icons);
    }
    app.settings.nav_collapsed = false;
    // gezeichnete Symbole: je Eintrag eines, dazu Einstellungen und Protokoll unten
    let nav_ok = nav[0] == (5, 0.0) && nav[1] == (9, 0.0) && nav[2].0 == 5 && nav[2].1 >= 1.0 && nav_icons.iter().zip(&nav).all(|(i, n)| *i == n.0 + 2);
    // Fenstergrößen: Übersicht (Build vor Spielern) groß, mittel und schmal; danach auf Englisch.
    let sized = |w: f32, h: f32| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
        ..Default::default()
    };
    let mut sizes = Vec::new();
    app.page = ui::Page::Live;
    for (w, h) in [(1520.0, 940.0), (1360.0, 820.0), (980.0, 620.0)] {
        for _ in 0..2 {
            ctx.run_ui(sized(w, h), |ui| app.draw(ui)).textures_delta.clear();
        }
        sizes.push((app.drawn.overview, app.drawn.overview_first, app.drawn.overview_items, app.drawn.player_rows));
    }
    let sizes_ok = sizes.iter().all(|x| x.0 && x.1 && x.2 >= 3 && x.3 >= 10);
    i18n::set_language("en");
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let en_rows = app.drawn.player_rows;
    let en_ok = en_rows >= 10
        && i18n::tr("Empfohlener Build") == "Recommended build"
        && i18n::tr("Dein Team") == "Your team"
        && i18n::tr("12 Spiele") == "12 games"
        && i18n::tr("Einstellungen") == "Settings";
    i18n::set_language("de");
    // Selbstprüfung auf der Protokoll-Seite: alle 7 Punkte gezeichnet
    app.page = ui::Page::Log;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let check_rows = app.drawn.self_check_rows;
    // Einstellungen: Update-Karte gezeichnet
    app.page = ui::Page::Settings;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let update_card = app.drawn.update_card;
    let fresh_rows = app.drawn.fresh_rows;
    // Design-System (DESIGN.md): Tabelle „So entsteht dein Build“ auf „Champions“, weiter
    // unten Schnellsuche, Meldungs-Stapel, rollende Zahlen, „Spiel gefunden“ und Ruhe bei
    // ausgeschalteten Windows-Animationen.
    app.page = ui::Page::Build;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let sources = app.drawn.source_rows;
    // Champion-Seite (statt „Runen & Items“): alle Champions als Kacheln, dann ein Champion
    // mit mehreren Build-Stilen in ARAM: Mayhem → 4 Modus-Reiter, Meta- und Off-Meta-Builds.
    let home_tiles = app.drawn.champ_tiles;
    let home_pills = app.drawn.champ_pills;
    let (home_sorts, sorted, sections) = (app.drawn.champ_sorts, app.drawn.champ_sorted, app.drawn.champ_tier_sections);
    // Modus-Filter ARAM: Mayhem: Kacheln tragen die Stufe
    app.meta.champ_list_mode = 3;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let filter_tags = app.drawn.champ_tier_tags;
    // Kluft mit Rollen-Filter: jede Rolle (Top … Support) hat ihre eigene Tier-Liste, und die
    // Stufen sind nach Platz verteilt (mehrere S+/S statt nur zwei)
    app.meta.champ_list_mode = 1;
    let mut role_tiles = Vec::new();
    let mut role_pills = 0;
    for r in 0..5u8 {
        app.meta.champ_role = Some(r);
        for _ in 0..2 {
            ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
        }
        role_tiles.push(app.drawn.champ_tier_tags);
        role_pills = app.drawn.champ_roles;
    }
    app.meta.champ_role = None;
    let tier_dist = {
        let db = shared.lock().unwrap().db.clone();
        let db = db.lock().unwrap();
        let mut d = [0usize; 6];
        for r in meta::tier_list(&db, "SR", None).rows {
            d[r.tier.min(5)] += 1;
        }
        d
    };
    let rated: usize = tier_dist.iter().sum();
    let roles_ok = role_pills == 6 && role_tiles.iter().all(|n| *n >= 3) && tier_dist[0] >= 1 && (tier_dist[0] + tier_dist[1]) * 10 >= rated && tier_dist[5] >= 1;
    let roles_view = (role_pills, role_tiles, tier_dist);
    app.meta.champ_list_mode = 0;
    let multi = {
        let db = shared.lock().unwrap().db.clone();
        let db = db.lock().unwrap();
        let mut ids: Vec<i64> = db.samples.iter().filter(|x| x.g == "KIWI").map(|x| x.c).collect();
        ids.sort();
        ids.dedup();
        ids.into_iter().find(|c| db.recommend(*c, "KIWI").styles.len() >= 2)
    };
    let mut champ_view = (0usize, false, 0usize);
    // Arena-Seite eines Champions ohne Arena-Spiele: Hinweis, aus welchem Modus der Build stammt
    let borrowed = {
        let db = shared.lock().unwrap().db.clone();
        let none = {
            let db = db.lock().unwrap();
            let have: std::collections::HashSet<i64> = db.samples.iter().filter(|x| x.g == "ARENA").map(|x| x.c).collect();
            db.samples.iter().filter(|x| x.g == "KIWI" && !have.contains(&x.c)).map(|x| x.c).next()
        };
        match none {
            Some(c) => {
                app.meta.champ_sel = Some(c);
                app.meta.champ_mode = Some(3);
                for _ in 0..2 {
                    ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
                }
                app.meta.champ_sel = None;
                app.meta.champ_mode = None;
                app.drawn.champ_borrowed
            }
            None => false,
        }
    };
    if let Some(c) = multi {
        app.open_champ(c);
        app.meta.champ_mode = Some(2);
        for _ in 0..2 {
            ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
        }
        champ_view = (app.drawn.champ_modes, app.drawn.champ_meta, app.drawn.champ_offmeta);
        app.meta.champ_sel = None;
        app.meta.champ_mode = None;
    }
    // Builds von OP.GG (eingelegt, ohne Netz): ein Champion ganz ohne eigene Spiele bekommt auf
    // der Kluft und in Mayhem einen Build, Rollen, Runen, weitere Builds und eine Stufe.
    let (web_ok, web_detail) = {
        let db = shared.lock().unwrap().db.clone();
        let champ = {
            let db = db.lock().unwrap();
            let have: std::collections::HashSet<i64> = db.samples.iter().map(|x| x.c).collect();
            ddragon::with(|d| d.champions.keys().copied().filter(|c| !have.contains(c)).min()).unwrap_or(904)
        };
        let before = { let db = db.lock().unwrap(); db.games_for(champ, "SR") + db.games_for(champ, "KIWI") };
        webbuilds::test_put(webbuilds::sample_overviews(champ), webbuilds::sample_builds(champ));
        let plan = |role| { let db = db.lock().unwrap(); db.recommend_role(champ, "SR", role, None) };
        let (top, jungle) = (plan(None), plan(Some(1)));
        let mayhem = db.lock().unwrap().recommend(champ, "KIWI");
        let lent = db.lock().unwrap().recommend(champ, "DOOM");
        let tiers: Vec<bool> = ["SR", "KIWI"].iter().map(|g| meta::tier_list(&db.lock().unwrap(), g, None).rows.iter().any(|r| r.champion == champ)).collect();
        let mut seen = Vec::new();
        for mode in [0, 2] {
            app.open_champ(champ);
            app.meta.champ_mode = Some(mode);
            for _ in 0..2 {
                ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
            }
            seen.push((app.drawn.champ_meta, app.drawn.champ_lanes, app.drawn.champ_runes, app.drawn.champ_variants));
        }
        app.meta.champ_sel = None;
        app.meta.champ_mode = None;
        webbuilds::set_enabled(false);
        let core = |p: &builds::ItemPlan| p.core.iter().map(|x| x.id).collect::<Vec<_>>();
        let ok = before == 0
            && core(&top) == [3078, 6631, 6333]
            && core(&jungle) == [6610, 3071, 6333]
            && core(&mayhem) == [6610, 6333, 3078]
            && (core(&lent), lent.data_group.as_str()) == (vec![3078, 6631, 6333], "SR")
            && tiers == [true, true]
            && seen[0].0 && seen[0].1 == 2 && seen[0].2 >= 1 && seen[0].3 >= 1
            && seen[1].0 && seen[1].1 == 0 && seen[1].3 >= 1;
        (ok, format!("{} (vorher {before} Spiele): Kern Top {:?}, Jungle {:?}, Mayhem {:?}, in Tier-Listen {tiers:?}, Seite (Build, Rollen, Runen, weitere) {seen:?}", ddragon::champion_name(champ), core(&top), core(&jungle), core(&mayhem)))
    };
    let champs_ok = web_ok && home_tiles >= 50 && home_pills == 1 + meta::MODES.len() && home_sorts == 4 && sorted && sections >= 2 && borrowed && filter_tags >= 10 && roles_ok && champ_view.0 == meta::MODES.len() && champ_view.1 && champ_view.2 >= 1;
    app.page = ui::Page::Live;
    let load = |a: &std::sync::atomic::AtomicU32| a.load(std::sync::atomic::Ordering::Relaxed);
    let r0 = load(&ui::ROLLED);
    app.test_phase = Some("ReadyCheck".into());
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let found_panel = app.drawn.found_panel;
    app.test_phase = None;
    for _ in 0..2 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let rolled = load(&ui::ROLLED) - r0;
    // Schnellsuche nur mit der Tastatur: Strg+K, „tier“ tippen, Enter → Tier-Liste offen
    let key = |k: egui::Key, m: egui::Modifiers| {
        let mut i = raw();
        i.events.push(egui::Event::ModifiersChanged(m));
        i.events.push(egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m });
        i
    };
    ctx.run_ui(key(egui::Key::K, egui::Modifiers::COMMAND), |ui| app.draw(ui)).textures_delta.clear();
    let palette_all = {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
        app.drawn.palette_rows
    };
    let mut typed = raw();
    typed.events.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    typed.events.push(egui::Event::Text("tier".into()));
    ctx.run_ui(typed, |ui| app.draw(ui)).textures_delta.clear();
    ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    let palette_hits = app.drawn.palette_rows;
    ctx.run_ui(key(egui::Key::Enter, egui::Modifiers::NONE), |ui| app.draw(ui)).textures_delta.clear();
    let palette_ok = palette_all >= 14 && palette_hits >= 1 && palette_hits < palette_all && !app.palette.open && app.page == ui::Page::TierList;
    app.page = ui::Page::Live;
    // Animationen in Windows aus: nichts blendet ein, keine Zier-Neuzeichnung
    ui::REDUCED_MOTION.store(true, std::sync::atomic::Ordering::Relaxed);
    let d0 = load(&ui::DECOR_REPAINTS);
    app.page = ui::Page::Profile;
    // die Testuhr darf nie zurückspringen (Bilder ohne Zeitangabe haben sie weitergestellt)
    clock = clock.max(ctx.input(|i| i.time));
    let mut reduced_anim = 0;
    for _ in 0..3 {
        clock += 0.05;
        ctx.run_ui(focus(clock, true), |ui| app.draw(ui)).textures_delta.clear();
        reduced_anim += app.drawn.animating;
    }
    let reduced = (reduced_anim, load(&ui::DECOR_REPAINTS) - d0);
    ui::REDUCED_MOTION.store(false, std::sync::atomic::Ordering::Relaxed);
    app.page = ui::Page::Live;
    for _ in 0..3 {
        ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
    }
    let look = (app.drawn.splashes > 0, app.drawn.mood);
    let design = (sources, palette_all, palette_hits, palette_ok, rolled, found_panel, reduced);
    let design_ok = sources == 5 && palette_ok && rolled >= 1 && found_panel && reduced == (0, 0);
    // Bildzeit je Seite (Zeichnen + Zerlegen in Dreiecke), Mittel über 30 Bilder
    let mut frame_ms = Vec::new();
    for (name, page) in [("Live", ui::Page::Live), ("Profil", ui::Page::Profile), ("Tier", ui::Page::TierList), ("Augmente", ui::Page::Augments), ("TFT", ui::Page::Tft), ("News", ui::Page::News), ("Pick&Ban", ui::Page::PickBan)] {
        app.page = page;
        for _ in 0..3 {
            ctx.run_ui(raw(), |ui| app.draw(ui)).textures_delta.clear();
        }
        let t = Instant::now();
        for _ in 0..30 {
            let mut out = ctx.run_ui(raw(), |ui| app.draw(ui));
            out.textures_delta.clear();
            let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
        }
        frame_ms.push(format!("{name} {:.2}", t.elapsed().as_secs_f64() * 1000.0 / 30.0));
    }
    let hud_ok = update_card && fresh_rows == 4 && check_rows == checks::POINTS.len() && sizes_ok && en_ok && live.overview && live.overview_first && calm_ok && nav_ok && live.status_bar && live.player_rows >= 10 && live.rows_with_stats >= 10 && detail && search_ok && profile_ok && meta_ok && decor_ok && toasts_ok && party_ok && known_rows >= 3 && idle_ok && styles_ok && style_cmd_ok && design_ok && champs_ok && libs_ok;
    let hud_detail = format!(
        "Builds von OP.GG {web_detail}; Statusleiste {}, Spielerzeilen {}, davon mit Statistik {}, Build-Karte {}, eingebettete Detailansicht {}, Suchseite (mittig, Spieler-Karten) {:?}, nach „Neue Suche“ {}, Spielersuche gefunden {}, Anzeigetafel-Zeilen {}, anklickbare Spielernamen {}; Profil: Heute-Karte {}, Abschnitte {}, Spielkarten {}, Champion-Karten {}, LP-Diagramm {}, eigene Spiele {}, LP-Punkte {}, ganze Spiele geladen {}; Aktualisieren: Seite blieb stehen {}, Spielkarten währenddessen mind. {}, fertig {}; Meta-Seiten gezeichnet {}, Tier-Liste Champions {}, Augment-Karten {}, TFT-Items {}, News-Blöcke {}, Pick-&-Ban-Listen {}; ruhig (eingeschwungen/nach Pause/nach neuen Daten) Live {:?}, Profil {:?}, Tier {:?}; Seitenleiste (Einträge, eingeklappt) normal {:?}, auf Meta-Seite {:?}, eingeklappt {:?}; Übersicht (gezeichnet, vor den Spielern, Items, Spielerzeilen) bei 1520×940 {:?}, 1360×820 {:?}, 980×620 {:?}; Englisch: Spielerzeilen {}, Übersetzung {}; Selbstprüfung Zeilen {}; Update-Karte {}; Zier-Neuzeichnen im Hintergrund/aktiv {:?}; Kurzmeldungen sichtbar {} / nach 6 s {}; Partys: markierte Zeilen {}, Spieler {}, Gruppen {}; Letztes Spiel {}, Form {}, „Kennst du schon“-Zeilen {}; Symbole Seitenleiste {:?}, Werte-Symbole {}; Startseite (Profilkopf, Letztes Spiel, Heute, Spielkarten) {:?}; Build-Stile: {}; {}; Design (Quellen-Zeilen, Schnellsuche alle/„tier“/per Tastatur geöffnet, rollende Zahlen, „Spiel gefunden“-Feld, Einblendungen+Zier bei „Animationen aus“) {:?}; Champion-Seite: Kacheln {}, Modus-Filter {}, Sortierknöpfe {}, nach Stufe sortiert {} in {} Stufen-Abschnitten, Hinweis „Build aus anderem Modus“ {}, Stufen im Filter {}, Kluft-Rollen (Knöpfe, Champions mit Stufe je Rolle, Stufen S+/S/A/B/C/D in „Alle Rollen“) {:?}, {} mit (Modus-Reiter, Meta-Build, Off-Meta-Builds) {:?}; Suche mit Tippfehlern (von 4) / Tier-Tabelle Zeilen / ziehbare Champions / Reihenfolge nach dem Ziehen {:?}; großes Champion-Bild / Farbstimmung gezeichnet (brauchen geladene Bilder) {:?}; Bildzeit ms: {}",
        live.status_bar, live.player_rows, live.rows_with_stats, live.build_card, detail, search_home, search_back, found.is_some(), board_rows, links,
        prof[0].today_card, prof[0].profile_sections, prof[0].match_cards, prof[1].pool_cards, prof[2].lp_chart, my_games, lp_points, details, kept, if min_cards == usize::MAX { 0 } else { min_cards }, refreshed,
        meta.iter().filter(|d| d.meta_page).count(), meta[0].tier_rows, meta[1].augment_cards, meta[2].tft_items, meta[3].news_blocks, meta[4].pickban_lists, calm[0], calm[1], calm[2], nav[0], nav[1], nav[2], sizes[0], sizes[1], sizes[2], en_rows, en_ok, check_rows, update_card, decor, toasts, toasts_after, live.party_rows, parties.len(), party_colors.len(), prof[0].last_game_card, prof[0].form_section, known_rows, nav_icons, prof[0].stat_icons, idle, styles_detail, style_cmd_detail, design, home_tiles, home_pills, home_sorts, sorted, sections, borrowed, filter_tags, roles_view, multi.map(ddragon::champion_name).unwrap_or_default(), champ_view, libs, look, frame_ms.join(", ")
    );

    let report = json!({
        "version": 1,
        "steps": [
            {"step": "move", "passed": move_ok, "detail": move_detail},
            {"step": "act", "passed": act_ok, "detail": act_detail},
            {"step": "hud", "passed": hud_ok, "detail": hud_detail},
        ]
    });
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap_or_default());
    drop(tx);
    move_ok && act_ok && hud_ok
}

/// Auto-Bann und Auto-Pick gegen den Demo-Client: richtige Wahl, vormerken, festlegen.
fn pick_ban_check() -> (bool, String) {
    use serde_json::json;
    let mut st = Settings { auto_ban: true, auto_pick: true, ..Default::default() };
    st.ban_list = vec![238, 157, 122];
    st.pick_lists.insert("MIDDLE".into(), vec![61, 103]);
    st.pick_lists.insert("ANY".into(), vec![1]);
    let session = |kind: &str| {
        json!({
            "localPlayerCellId": 1,
            "myTeam": [
                {"cellId": 0, "championId": 0, "championPickIntent": 157},
                {"cellId": 1, "championId": 0, "assignedPosition": "middle"},
            ],
            "theirTeam": [{"cellId": 5, "championId": 61}],
            "bans": {"myTeamBans": [238], "theirTeamBans": []},
            "actions": [[{"id": 11, "actorCellId": 1, "type": kind, "isInProgress": true, "completed": false, "championId": 0}]],
        })
    };
    let mock = mock::MockClient::new(1.0);
    let ban = champselect::decide(&session("ban"), &st, &[], &[]);
    let pick = champselect::decide(&session("pick"), &st, &[], &[]);
    let mut ok = ban.as_ref().map(|d| d.champion) == Some(122) && pick.as_ref().map(|d| d.champion) == Some(103);
    for d in ban.iter().chain(pick.iter()) {
        ok &= champselect::hover(&mock, d) && champselect::lock(&mock, d.action_id);
    }
    let (hovers, locks) = mock.champ_select_calls();
    ok &= hovers == vec![(11, 122), (11, 103)] && locks.len() == 2;
    (ok, format!("Auto-Bann {:?}, Auto-Pick {:?}, vorgemerkt {:?}, festgelegt {}", ban.map(|d| d.champion), pick.map(|d| d.champion), hovers, locks.len()))
}

/// Prüft die offenen Fragen gegen den laufenden League-Client. Nur GET-Anfragen.
fn lcu_check(settings: &Settings) -> serde_json::Value {
    use lcu::ClientApi;
    let api = lcu::Lcu::new(&settings.lockfile_path);
    let keys = |v: &serde_json::Value| -> Vec<String> { v.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default() };
    let phase = api.get("/lol-gameflow/v1/gameflow-phase");
    let me = api.get("/lol-summoner/v1/current-summoner").unwrap_or_default();
    let puuid = me["puuid"].as_str().unwrap_or("").to_string();
    if puuid.is_empty() {
        return json!({"connected": phase.is_some(), "error": "kein eigenes Konto gelesen"});
    }
    // Spielverlauf in zwei Blöcken
    let page = |b: u32, e: u32| api.get_slow(&format!("/lol-match-history/v1/products/lol/{puuid}/matches?begIndex={b}&endIndex={e}")).unwrap_or_default();
    let p1 = page(0, 19);
    let p2 = page(20, 39);
    let ids = |p: &serde_json::Value| -> Vec<i64> { p["games"]["games"].as_array().map(|a| a.iter().filter_map(|g| g["gameId"].as_i64()).collect()).unwrap_or_default() };
    let (i1, i2) = (ids(&p1), ids(&p2));
    let all: Vec<&serde_json::Value> = p1["games"]["games"].as_array().into_iter().flatten().chain(p2["games"]["games"].as_array().into_iter().flatten()).collect();
    let with_lane = all.iter().filter(|g| g["participants"][0]["timeline"]["lane"].is_string()).count();
    let rows: Vec<stats::GameRow> = all.iter().filter_map(|g| stats::parse_game(g)).collect();
    let mut queues: Vec<i64> = all.iter().filter_map(|g| g["queueId"].as_i64()).collect();
    queues.sort();
    queues.dedup();
    let kiwi: Vec<&&serde_json::Value> = all.iter().filter(|g| g["gameMode"].as_str() == Some("KIWI")).collect();
    let kiwi_aug = kiwi.iter().filter(|g| !stats::augments_of(&g["participants"][0]["stats"]).is_empty()).count();
    let stat_keys: Vec<String> = all.first().map(|g| keys(&g["participants"][0]["stats"]).into_iter().filter(|k| k.contains("ugment") || k.contains("Subteam")).collect()).unwrap_or_default();
    // Ein ganzes Spiel (Anzeigetafel)
    let detail = i1.first().and_then(|id| stats::fetch_game(&api, *id));
    let detail_raw = i1.first().and_then(|id| api.get_slow(&format!("/lol-match-history/v1/games/{id}"))).unwrap_or_default();
    let detail_aug = kiwi.first().and_then(|g| g["gameId"].as_i64()).and_then(|id| api.get_slow(&format!("/lol-match-history/v1/games/{id}"))).map(|d| {
        d["participants"].as_array().map(|a| a.iter().filter(|p| !stats::augments_of(&p["stats"]).is_empty()).count()).unwrap_or(0)
    });
    // Empfohlene Runenseiten (Ahri, Mitte, Kluft)
    let rec = api.get_slow("/lol-perks/v1/recommended-pages/champion/103/position/MIDDLE/map/11").unwrap_or_default();
    let rec0 = rec.as_array().and_then(|a| a.first()).cloned().unwrap_or_default();
    let plan = builds::recommended_runes(&api, 103, "MIDDLE", 11);
    // Championauswahl (außerhalb nur Statuscode)
    let pick_status = api.send("GET", "/lol-champ-select/v1/pickable-champion-ids", None).map(|r| r.0);
    let session_status = api.send("GET", "/lol-champ-select/v1/session", None).map(|r| r.0);
    let mut paging = Vec::new();
    for (b, e) in [(0u32, 19u32), (0, 39), (20, 39), (10, 29), (19, 38), (40, 59)] {
        let v = ids(&page(b, e));
        let resp = page(b, e);
        paging.push(json!({
            "beg": b, "end": e, "count": v.len(),
            "overlap_with_first_20": v.iter().filter(|x| i1.contains(x)).count(),
            "position_of_first_in_first_20": v.first().and_then(|f| i1.iter().position(|x| x == f)),
            "reported_beg": resp["games"]["gameIndexBegin"], "reported_end": resp["games"]["gameIndexEnd"], "reported_count": resp["games"]["gameCount"],
        }));
    }
    let mut alt = Vec::new();
    for q in [
        "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=20&endIndex=39".to_string(),
        format!("/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=20&endIndex=40"),
        format!("/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex=49"),
        format!("/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=20&endIndex=39&queue=0"),
    ] {
        let r = api.send("GET", &q, None);
        let v = r.as_ref().and_then(|r| r.1.clone()).unwrap_or_default();
        let got = ids(&v);
        alt.push(json!({"query": q.replace(&puuid, "{puuid}"), "status": r.map(|r| r.0), "count": got.len(), "new_vs_first_20": got.iter().filter(|x| !i1.contains(x)).count(), "reported_count": v["games"]["gameCount"]}));
    }
    let top_keys = keys(&p1["games"]);
    json!({
        "paging": paging,
        "alternatives": alt,
        "history_games_keys": top_keys,
        "connected": true,
        "phase": phase,
        "history": {
            "page1_games": i1.len(), "page2_games": i2.len(),
            "pages_distinct": i2.iter().all(|x| !i1.contains(x)),
            "games_parsed": rows.len(),
            "with_timeline_lane": with_lane,
            "with_position": rows.iter().filter(|r| r.position.is_some()).count(),
            "queues": queues,
            "mayhem_games": kiwi.len(), "mayhem_games_with_augments": kiwi_aug,
            "augment_like_stat_keys": stat_keys,
        },
        "game_detail": {
            "participants": detail_raw["participants"].as_array().map(|a| a.len()),
            "identities": detail_raw["participantIdentities"].as_array().map(|a| a.len()),
            "identity_player_keys": detail_raw["participantIdentities"][0]["player"].as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()),
            "parsed_players": detail.as_ref().map(|d| d.teams.iter().map(|t| t.players.len()).sum::<usize>()),
            "parsed_players_with_name": detail.as_ref().map(|d| d.teams.iter().flat_map(|t| t.players.iter()).filter(|p| !p.name.is_empty()).count()),
            "mayhem_players_with_augments": detail_aug,
        },
        "recommended_pages": {
            "count": rec.as_array().map(|a| a.len()),
            "keys": keys(&rec0),
            "perks_kind": if rec0["perks"][0].is_object() { "objects" } else if rec0["perks"][0].is_number() { "numbers" } else { "missing" },
            "summoner_spells": rec0["summonerSpellIds"].as_array().map(|a| a.len()),
            "parsed_ok": plan.is_some(),
            "parsed_perks": plan.as_ref().map(|p| p.perks.len()),
            "parsed_spells": plan.as_ref().map(|p| p.spells.is_some()),
        },
        "champ_select": {"pickable_status": pick_status, "session_status": session_status},
    })
}

/// Begleitet ein echtes Testspiel (nur lesen): Phasen, Championauswahl (Aktionen,
/// Zeiten, Champion-IDs, wie viele Mitspieler puuid/Namen/Position haben), das neue
/// Spiel im Verlauf (Warteschlange, Lane/Rolle) und ob sich das LUMA-Fenster nach dem
/// Schließen des Clients schließt. Schreibt nur Feldnamen, Anzahlen, Zeiten und
/// Champion-IDs – keine Namen und keine puuids. `--lcu-watch <out.json> [Minuten]`
fn lcu_watch(out: &str, minutes: u64) {
    use lcu::ClientApi;
    use serde_json::Value;
    use std::collections::{BTreeMap, BTreeSet};
    let start = Instant::now();
    let t = || (start.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    let mut api = lcu::Lcu::new(&Settings::load_quiet().lockfile_path);
    let mut phases: Vec<Value> = Vec::new();
    let mut last_phase = String::new();
    let mut me = String::new();
    let newest = |api: &lcu::Lcu, me: &str| -> Option<Value> {
        api.get_slow(&format!("/lol-match-history/v1/products/lol/{me}/matches?begIndex=0&endIndex=0"))
            .and_then(|v| v["games"]["games"].as_array().and_then(|a| a.first().cloned()))
    };
    let mut base_game: Option<i64> = None;
    let mut new_games: Vec<Value> = Vec::new();
    let mut selects: Vec<Value> = Vec::new();
    let mut cur: Option<Value> = None; // laufende Championauswahl
    let mut my_actions: BTreeMap<i64, Value> = BTreeMap::new();
    let mut action_keys: BTreeSet<String> = BTreeSet::new();
    let mut timer_phases: BTreeSet<String> = BTreeSet::new();
    let mut client_gone_at: Option<f64> = None;
    let mut window_at_exit: Option<bool> = None;
    let mut window_closed_after: Option<f64> = None;
    let mut window_seen_open = false;
    let mut last_history_check = 0.0;
    let write = |phases: &Vec<Value>, selects: &Vec<Value>, cur: &Option<Value>, new_games: &Vec<Value>, extra: Value| {
        let mut all = selects.clone();
        if let Some(c) = cur {
            all.push(c.clone());
        }
        let report = json!({
            "phases": phases, "champ_selects": all, "new_games": new_games, "luma_window": extra,
        });
        let _ = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap_or_default());
    };
    while start.elapsed() < Duration::from_secs(minutes * 60) {
        #[cfg(windows)]
        let window = autolaunch::window_open();
        #[cfg(not(windows))]
        let window = false;
        window_seen_open |= window;
        let phase = api.get("/lol-gameflow/v1/gameflow-phase").and_then(|v| v.as_str().map(str::to_string));
        match &phase {
            None => {
                // Client weg (oder Neustart): Lockfile neu lesen
                let gone = client_gone_at.get_or_insert_with(|| t());
                if window_at_exit.is_none() {
                    window_at_exit = Some(window);
                }
                if window_closed_after.is_none() && window_at_exit == Some(true) && !window {
                    window_closed_after = Some(((t() - *gone) * 10.0).round() / 10.0);
                }
                api = lcu::Lcu::new(&Settings::load_quiet().lockfile_path);
                if t() - *gone > 40.0 || window_closed_after.is_some() || window_at_exit == Some(false) {
                    if last_phase != "(Client geschlossen)" {
                        phases.push(json!([t(), "(Client geschlossen)"]));
                        last_phase = "(Client geschlossen)".into();
                    }
                    if !new_games.is_empty() || t() - *gone > 40.0 {
                        break;
                    }
                }
            }
            Some(p) => {
                if client_gone_at.is_some() && window_closed_after.is_none() {
                    // Client wieder da (Neustart): Schließen-Messung verwerfen
                    client_gone_at = None;
                    window_at_exit = None;
                }
                if me.is_empty() {
                    me = api.get("/lol-summoner/v1/current-summoner").and_then(|v| v["puuid"].as_str().map(str::to_string)).unwrap_or_default();
                    if !me.is_empty() {
                        base_game = newest(&api, &me).and_then(|g| g["gameId"].as_i64());
                    }
                }
                if *p != last_phase {
                    phases.push(json!([t(), p, {"luma_window_open": window}]));
                    // Championauswahl zu Ende: abschließen
                    if last_phase == "ChampSelect" {
                        if let Some(mut c) = cur.take() {
                            c["my_actions"] = json!(my_actions.values().cloned().collect::<Vec<_>>());
                            c["action_keys"] = json!(action_keys.iter().cloned().collect::<Vec<_>>());
                            c["timer_phases"] = json!(timer_phases.iter().cloned().collect::<Vec<_>>());
                            c["ended_with"] = json!(p);
                            selects.push(c);
                        }
                    }
                    if p == "ChampSelect" {
                        let s = Settings::load_quiet();
                        let sess = api.get("/lol-gameflow/v1/session").unwrap_or_default();
                        let status = |path: &str| {
                            let r = api.send("GET", path, None);
                            json!({"status": r.as_ref().map(|r| r.0), "count": r.and_then(|r| r.1).and_then(|v| v.as_array().map(|a| a.len()))})
                        };
                        cur = Some(json!({
                            "started_at": t(),
                            "queue_id": sess["gameData"]["queue"]["id"],
                            "game_mode": sess["gameData"]["queue"]["gameMode"],
                            "settings": {"auto_ban": s.auto_ban, "auto_pick": s.auto_pick, "pick_lock": s.pick_lock, "pick_lock_delay": s.pick_lock_delay, "ban_list": s.ban_list, "pick_lists": s.pick_lists},
                            "pickable_champion_ids": status("/lol-champ-select/v1/pickable-champion-ids"),
                            "bannable_champion_ids": status("/lol-champ-select/v1/bannable-champion-ids"),
                        }));
                        my_actions.clear();
                        action_keys.clear();
                        timer_phases.clear();
                    }
                    last_phase = p.clone();
                }
                if p == "ChampSelect" {
                    if let (Some(sess), Some(c)) = (api.get("/lol-champ-select/v1/session"), cur.as_mut()) {
                        let local = sess["localPlayerCellId"].as_i64().unwrap_or(-1);
                        if let Some(ph) = sess["timer"]["phase"].as_str() {
                            timer_phases.insert(ph.to_string());
                        }
                        let team = sess["myTeam"].as_array().cloned().unwrap_or_default();
                        let nonempty = |k: &str| team.iter().filter(|m| m[k].as_str().is_some_and(|x| !x.is_empty() && x != "0")).count();
                        c["my_team"] = json!({
                            "members": team.len(),
                            "with_puuid": nonempty("puuid"),
                            "with_game_name": nonempty("gameName"),
                            "with_assigned_position": nonempty("assignedPosition"),
                            "with_summoner_id": team.iter().filter(|m| m["summonerId"].as_i64().unwrap_or(0) > 0).count(),
                            "name_visibility_keys": team.first().map(|m| m.as_object().map(|o| o.keys().filter(|k| k.to_lowercase().contains("visib") || k.to_lowercase().contains("hidden") || k.to_lowercase().contains("obfusc")).cloned().collect::<Vec<_>>()).unwrap_or_default()),
                            "my_position": team.iter().find(|m| m["cellId"].as_i64() == Some(local)).map(|m| m["assignedPosition"].clone()),
                        });
                        c["their_team_members"] = json!(sess["theirTeam"].as_array().map(|a| a.len()));
                        let groups = sess["actions"].as_array().cloned().unwrap_or_default();
                        c["action_groups"] = json!(groups.len());
                        for a in groups.iter().filter_map(|g| g.as_array()).flatten() {
                            if let Some(o) = a.as_object() {
                                action_keys.extend(o.keys().cloned());
                            }
                            if a["actorCellId"].as_i64() != Some(local) {
                                continue;
                            }
                            let id = a["id"].as_i64().unwrap_or(-1);
                            let now = t();
                            let e = my_actions.entry(id).or_insert_with(|| json!({"id": id, "type": a["type"], "first_seen": now, "in_progress_at": null, "champions": [], "completed_at": null}));
                            if a["isInProgress"].as_bool() == Some(true) && e["in_progress_at"].is_null() {
                                e["in_progress_at"] = json!(now);
                            }
                            let champ = a["championId"].as_i64().unwrap_or(0);
                            if champ > 0 {
                                let list = e["champions"].as_array_mut().unwrap();
                                if list.last().and_then(|l| l[1].as_i64()) != Some(champ) {
                                    list.push(json!([now, champ]));
                                }
                            }
                            if a["completed"].as_bool() == Some(true) && e["completed_at"].is_null() {
                                e["completed_at"] = json!(now);
                                e["final_champion"] = json!(champ);
                            }
                        }
                    }
                }
                // neues Spiel im Verlauf (nach dem Spiel alle 10 s)
                let after_game = matches!(p.as_str(), "EndOfGame" | "PreEndOfGame" | "WaitingForStats" | "Lobby" | "None") && phases.iter().any(|x| x[1] == "InProgress");
                if after_game && !me.is_empty() && t() - last_history_check > 10.0 {
                    last_history_check = t();
                    if let Some(g) = newest(&api, &me) {
                        let id = g["gameId"].as_i64();
                        if id != base_game && !new_games.iter().any(|x| x["game_id"] == json!(id)) {
                            let tl = &g["participants"][0]["timeline"];
                            new_games.push(json!({
                                "game_id": id, "queue_id": g["queueId"], "game_mode": g["gameMode"], "map_id": g["mapId"],
                                "timeline_lane": tl["lane"], "timeline_role": tl["role"],
                                "parsed_position": stats::parse_game(&g).and_then(|r| r.position).map(|i| stats::POSITIONS[i]),
                                "found_at": t(),
                            }));
                        }
                    }
                }
            }
        }
        write(&phases, &selects, &cur, &new_games, json!({"seen_open": window_seen_open, "open_when_client_closed": window_at_exit, "closed_seconds_after_client": window_closed_after}));
        std::thread::sleep(Duration::from_millis(if last_phase == "ChampSelect" { 500 } else { 1000 }));
    }
    write(&phases, &selects, &cur, &new_games, json!({"seen_open": window_seen_open, "open_when_client_closed": window_at_exit, "closed_seconds_after_client": window_closed_after, "finished": true}));
}
