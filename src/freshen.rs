//! Hält die Spieldaten aktuell, solange LUMA offen ist: Champions, Items, Runen und Zauber
//! (Riot), Builds und Ranglisten (OP.GG), Augmente und TFT-Items (CommunityDragon).
//!
//! - Eine Runde beim Start und danach im eingestellten Abstand, dazu auf Knopfdruck.
//! - Erst fragen, dann laden: geladen wird nur, was sich geändert hat oder zu alt ist.
//! - Kommt ein neuer Patch, gelten alle Builds und Ranglisten sofort als alt.
//! - In Championauswahl und Spiel wartet die Runde (kein Laden, während du spielst).

use crate::monitor::Shared;
use crate::{ddragon, gamedata, webbuilds};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Wählbare Abstände (Stunden); der Standard steht in den Einstellungen.
pub const CHOICES: [u32; 5] = [1, 3, 6, 12, 24];
pub const DEFAULT_HOURS: u32 = 6;
/// War etwas nicht erreichbar, nach so vielen Minuten noch einmal.
pub const RETRY_MIN: i64 = 5;
/// So lange darf OP.GG in einer Runde höchstens brauchen.
const WEB_LIMIT: Duration = Duration::from_secs(180);

static ON: AtomicBool = AtomicBool::new(false);
static HOURS: AtomicU32 = AtomicU32::new(DEFAULT_HOURS);
static NOW: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub running: bool,
    /// Ende der letzten Runde (ms seit 1970), 0 = noch keine.
    pub checked: i64,
    /// Alles erreicht?
    pub ok: bool,
    /// Eine Runde wäre fällig, wartet aber auf das Ende des Spiels.
    pub waiting: bool,
}

fn state() -> &'static Mutex<Status> {
    static S: OnceLock<Mutex<Status>> = OnceLock::new();
    S.get_or_init(Default::default)
}

pub fn status() -> Status {
    *state().lock().unwrap()
}

/// Schalter und Abstand übernehmen (beim Start und nach einer Änderung in den Einstellungen).
pub fn configure(on: bool, hours: u32) {
    let hours = hours.clamp(CHOICES[0], CHOICES[4]);
    ON.store(on, Ordering::Relaxed);
    HOURS.store(hours, Ordering::Relaxed);
    webbuilds::set_max_age_h(if on { hours as i64 } else { webbuilds::MAX_AGE_H });
}

/// „Jetzt aktualisieren“.
pub fn request_now() {
    NOW.store(true, Ordering::Relaxed);
}

/// Wann die nächste Runde dran ist (ms seit 1970).
pub fn next_at(s: &Status, hours: u32) -> i64 {
    match (s.checked, s.ok) {
        (0, _) => 0,
        (t, true) => t + hours as i64 * 3_600_000,
        (t, false) => t + (RETRY_MIN * 60_000).min(hours as i64 * 3_600_000),
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Run,
    /// fällig, aber gerade wird gespielt
    Hold,
    Idle,
}

/// Was jetzt zu tun ist. Der Knopf geht immer, auch im Spiel und bei ausgeschaltetem Schalter.
fn step(now: i64, s: &Status, on: bool, hours: u32, asked: bool, playing: bool) -> Step {
    // geht die Uhr zurück, läge „zuletzt“ in der Zukunft: dann gleich prüfen
    let due = on && (now >= next_at(s, hours) || s.checked > now);
    match (asked, due, playing) {
        (true, ..) => Step::Run,
        (_, true, true) => Step::Hold,
        (_, true, false) => Step::Run,
        _ => Step::Idle,
    }
}

fn playing(phase: &str) -> bool {
    matches!(phase, "ReadyCheck" | "ChampSelect" | "GameStart" | "InProgress" | "Reconnect")
}

pub fn start(shared: Arc<Mutex<Shared>>) {
    std::thread::spawn(move || loop {
        let asked = NOW.swap(false, Ordering::Relaxed);
        let busy = playing(&shared.lock().unwrap().phase);
        let todo = step(crate::history::now_ms(), &status(), ON.load(Ordering::Relaxed), HOURS.load(Ordering::Relaxed), asked, busy);
        state().lock().unwrap().waiting = todo == Step::Hold;
        if todo == Step::Run {
            state().lock().unwrap().running = true;
            webbuilds::notify();
            let r = round(asked);
            *state().lock().unwrap() = Status { running: false, checked: crate::history::now_ms(), ok: r.ok, waiting: false };
            let v = ddragon::version();
            let line = match (&r.patch, r.ok) {
                (Some(p), _) => format!("✓ Neuer Patch {p}: Spieldaten aktualisiert"),
                (None, true) if asked => format!("✓ Spieldaten sind aktuell (Patch {v})"),
                (None, true) => format!("Spieldaten geprüft (Patch {v})"),
                (None, false) if asked => "✗ Nicht alle Spieldaten waren erreichbar".to_string(),
                (None, false) => "Nicht alle Spieldaten waren erreichbar".to_string(),
            };
            shared.lock().unwrap().push_log(line);
            webbuilds::notify();
        }
        std::thread::sleep(Duration::from_secs(1));
    });
}

struct Round {
    ok: bool,
    /// Neuer Patch, der in dieser Runde dazukam.
    patch: Option<String>,
}

/// Eine Runde; `all` = auch das neu laden, was noch nicht zu alt ist.
fn round(all: bool) -> Round {
    let before = ddragon::with(|d| d.from_network.then(|| d.version.clone()));
    let newest = ddragon::newest_version();
    let mut ok = newest.is_some();
    let mut patch = None;
    if let Some(v) = newest.filter(|v| Some(v) != before.as_ref()) {
        ok &= ddragon::load(Some(v.clone()));
        if ok && before.is_some() {
            patch = Some(v);
        }
        webbuilds::bump();
    }
    let (extra_ok, changed) = gamedata::refresh();
    ok &= extra_ok;
    if changed {
        webbuilds::bump();
    }
    // kam der Patch, während LUMA zu war, stammen gespeicherte Listen noch vom alten
    webbuilds::expire_before(ddragon::patch_since());
    if webbuilds::enabled() {
        webbuilds::refresh(all || patch.is_some());
        let t = Instant::now();
        while webbuilds::busy() && t.elapsed() < WEB_LIMIT {
            std::thread::sleep(Duration::from_millis(200));
        }
        ok &= webbuilds::lists_current();
    }
    Round { ok, patch }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3_600_000;

    #[test]
    fn when_a_round_is_due() {
        let now = 1_000 * H;
        let ran = |ago: i64, ok| Status { checked: now - ago, ok, ..Default::default() };
        // gleich nach dem Start, dann erst nach dem Abstand
        assert_eq!(step(now, &Status::default(), true, 6, false, false), Step::Run);
        assert_eq!(step(now, &ran(5 * H, true), true, 6, false, false), Step::Idle);
        assert_eq!(step(now, &ran(6 * H, true), true, 6, false, false), Step::Run);
        assert_eq!(step(now, &ran(2 * H, true), true, 1, false, false), Step::Run);
        // nach einem Fehler schon nach fünf Minuten
        assert_eq!(step(now, &ran(4 * 60_000, false), true, 6, false, false), Step::Idle);
        assert_eq!(step(now, &ran(5 * 60_000, false), true, 6, false, false), Step::Run);
        // im Spiel warten, ausgeschaltet nichts tun – der Knopf geht immer
        assert_eq!(step(now, &ran(9 * H, true), true, 6, false, true), Step::Hold);
        assert_eq!(step(now, &ran(99 * H, true), false, 6, false, false), Step::Idle);
        assert_eq!(step(now, &ran(0, true), false, 6, true, true), Step::Run);
        // Uhr zurückgestellt
        assert_eq!(step(now, &ran(-50 * H, true), true, 6, false, false), Step::Run);
        assert!(playing("InProgress") && playing("ChampSelect") && !playing("Lobby") && !playing(""));
    }

    /// Mit echten Daten aus dem Netz, nur von Hand: `cargo test live_round -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_round() {
        webbuilds::set_enabled(true);
        configure(true, 6);
        let t0 = crate::history::now_ms();
        let t = Instant::now();
        let r = round(true);
        println!("alles neu: ok {} in {:.1} s, Patch {}", r.ok, t.elapsed().as_secs_f32(), ddragon::version());
        assert!(r.ok && r.patch.is_none(), "the first load is not a new patch");
        assert!(webbuilds::lists_at().is_some_and(|(at, n)| at >= t0 && n == crate::meta::MODES.len()), "every list was loaded again");
        assert!(gamedata::with(|e| e.augments.len() > 100 && e.tft.is_some()));
        let t = Instant::now();
        let r = round(false);
        println!("nichts Neues: ok {} in {:.1} s", r.ok, t.elapsed().as_secs_f32());
        assert!(r.ok && t.elapsed() < Duration::from_secs(10), "a round without news only asks");
        // neuer Patch: ein alter Stand im Speicher wird erkannt und ersetzt
        ddragon::test_version("16.1.1");
        let r = round(false);
        println!("neuer Patch erkannt: {:?}", r.patch);
        assert!(r.ok && r.patch == Some(ddragon::version()) && ddragon::version() != "16.1.1");
    }
}
