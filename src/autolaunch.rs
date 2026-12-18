//! Open LUMA automatically when the League client starts and close it when
//! the client is closed.
//!
//! * A small background helper (`luma.exe --watch`, no window) is started with
//!   Windows (HKCU\…\Run, value "LUMA Companion") and checks once per second
//!   whether `LeagueClientUx.exe` is running – the same 1-second rhythm as Blitz'
//!   process watcher (blitz_core.node 0x18004ca20, WMI "… WITHIN 1 …").
//! * When the client appears (and no LUMA window is open) it starts the window.
//!   It only reacts to a *new* client start, so a window you closed yourself
//!   stays closed until the next client start.
//! * The window closes itself once the client it saw has been gone for
//!   `CLOSE_AFTER` (a client restart while patching doesn't close it).

use crate::lcu::LEAGUE_UX_PROCESS;
use crate::settings::Settings;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often the client process is looked for (Blitz: WITHIN 1).
pub const WATCH_INTERVAL: Duration = Duration::from_secs(1);
/// How long the client must be gone before the window closes (estimated).
pub const CLOSE_AFTER: Duration = Duration::from_secs(5);
/// Name of the autostart entry.
pub const RUN_VALUE: &str = "LUMA Companion";
const WATCHER_MUTEX: &str = "Local\\LUMA-Companion-Watcher";
const WINDOW_MUTEX: &str = "Local\\LUMA-Companion-Window";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    pub type HANDLE = *mut c_void;
    pub type HKEY = isize;
    pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001u32 as i32 as isize;
    pub const REG_SZ: u32 = 1;
    pub const ERROR_ALREADY_EXISTS: u32 = 183;
    pub const SYNCHRONIZE: u32 = 0x0010_0000;

    #[link(name = "kernel32")]
    extern "system" {
        pub fn CreateMutexW(attrs: *const c_void, initial: i32, name: *const u16) -> HANDLE;
        pub fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> HANDLE;
        pub fn CloseHandle(h: HANDLE) -> i32;
        pub fn GetLastError() -> u32;
    }
    #[link(name = "advapi32")]
    extern "system" {
        pub fn RegSetKeyValueW(key: HKEY, sub: *const u16, value: *const u16, ty: u32, data: *const c_void, len: u32) -> i32;
        pub fn RegDeleteKeyValueW(key: HKEY, sub: *const u16, value: *const u16) -> i32;
        pub fn RegGetValueW(key: HKEY, sub: *const u16, value: *const u16, flags: u32, ty: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Holds a named lock for as long as the process lives; `None` if another
/// process already holds it.
#[cfg(windows)]
pub fn single_instance(watcher: bool) -> Option<usize> {
    let name = wide(if watcher { WATCHER_MUTEX } else { WINDOW_MUTEX });
    unsafe {
        let h = sys::CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if h.is_null() {
            return Some(0);
        }
        if sys::GetLastError() == sys::ERROR_ALREADY_EXISTS {
            sys::CloseHandle(h);
            return None;
        }
        Some(h as usize) // never closed: released when the process exits
    }
}

/// Die Sperre holen, sobald der bisherige Inhaber beendet ist (nach einem Update; höchstens 20 s).
#[cfg(windows)]
pub fn wait_for_lock(watcher: bool) -> Option<usize> {
    let t0 = Instant::now();
    loop {
        if let Some(l) = single_instance(watcher) {
            return Some(l);
        }
        if t0.elapsed() >= Duration::from_secs(20) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Ist gerade ein LUMA-Fenster offen? (für `--lcu-watch`)
#[cfg(windows)]
pub fn window_open() -> bool {
    lock_exists(false)
}

#[cfg(windows)]
fn lock_exists(watcher: bool) -> bool {
    let name = wide(if watcher { WATCHER_MUTEX } else { WINDOW_MUTEX });
    unsafe {
        let h = sys::OpenMutexW(sys::SYNCHRONIZE, 0, name.as_ptr());
        if h.is_null() {
            false
        } else {
            sys::CloseHandle(h);
            true
        }
    }
}

fn client_running() -> bool {
    #[cfg(windows)]
    {
        crate::winproc::find_process_id(LEAGUE_UX_PROCESS).is_some()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn spawn_self(args: &[&str]) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(DETACHED_PROCESS);
    }
    cmd.spawn().is_ok()
}

/// Copy straight from building (…\target\debug or …\target\release), not an installed LUMA.
fn is_build_copy(exe: &Path) -> bool {
    let p = exe.to_string_lossy().to_lowercase().replace('/', "\\");
    p.contains("\\target\\debug\\") || p.contains("\\target\\release\\")
}

/// Program that belongs in the autostart. A build copy opened for a look must not push aside
/// the LUMA in use: the one already registered, else the installed one, stays.
fn pick_autostart_exe(own: PathBuf, registered: Option<PathBuf>, installed: Option<PathBuf>) -> PathBuf {
    if !is_build_copy(&own) {
        return own;
    }
    registered.into_iter().chain(installed).find(|p| !is_build_copy(p) && p.is_file()).unwrap_or(own)
}

#[cfg(windows)]
fn autostart_exe() -> Option<PathBuf> {
    let own = std::env::current_exe().ok()?;
    let registered = autostart_command().and_then(|c| c.split('"').nth(1).map(PathBuf::from));
    let installed = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs").join("LUMA").join("LUMA.exe"));
    Some(pick_autostart_exe(own, registered, installed))
}

/// Autostart entry on/off (current user only, no admin needed).
#[cfg(windows)]
pub fn set_autostart(on: bool) -> bool {
    let key = wide(RUN_KEY);
    let value = wide(RUN_VALUE);
    unsafe {
        if on {
            let Some(exe) = autostart_exe() else { return false };
            let data = wide(&format!("\"{}\" --watch", exe.display()));
            sys::RegSetKeyValueW(sys::HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), sys::REG_SZ, data.as_ptr() as *const _, (data.len() * 2) as u32) == 0
        } else {
            let r = sys::RegDeleteKeyValueW(sys::HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr());
            r == 0 || r == 2 // 2 = not there
        }
    }
}

/// Current autostart command, if any.
#[cfg(windows)]
pub fn autostart_command() -> Option<String> {
    let key = wide(RUN_KEY);
    let value = wide(RUN_VALUE);
    let mut buf = vec![0u16; 2048];
    let mut len = (buf.len() * 2) as u32;
    const RRF_RT_REG_SZ: u32 = 0x2;
    unsafe {
        let r = sys::RegGetValueW(sys::HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut len);
        if r != 0 {
            return None;
        }
    }
    let n = (len as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// Make the system match the setting: autostart entry + running helper.
/// Called on a normal start and whenever the setting changes.
#[cfg(windows)]
pub fn apply(enabled: bool) {
    // Im Selbsttest den Autostart von Windows nie anfassen
    if crate::settings::TESTING.load(Ordering::Relaxed) {
        return;
    }
    let _ = set_autostart(enabled);
    if enabled && !lock_exists(true) {
        spawn_self(&["--watch"]);
    }
}

/// The background helper: runs without a window.
#[cfg(windows)]
pub fn run_watcher(after_update: bool) {
    // Nach einem Update wartet der neue Helfer, bis der alte beendet ist (höchstens 20 s).
    let _lock = if after_update { wait_for_lock(true) } else { single_instance(true) };
    let Some(_lock) = _lock else { return };
    let started = crate::update::now();
    let mut was_running = false;
    let mut settings_checked = Instant::now() - Duration::from_secs(60);
    loop {
        if settings_checked.elapsed() >= Duration::from_secs(5) {
            settings_checked = Instant::now();
            if !Settings::load_quiet().auto_launch {
                return; // turned off: helper ends (the entry was removed by the app)
            }
            // LUMA wurde erneuert: den neuen Helfer starten und selbst enden
            if let Some(exe) = crate::update::updated_since(started) {
                let mut cmd = std::process::Command::new(exe);
                cmd.args(["--watch", "--after-update"]);
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x0000_0008);
                }
                if cmd.spawn().is_ok() {
                    return;
                }
            }
        }
        let running = client_running();
        if running && !was_running && !lock_exists(false) {
            spawn_self(&["--auto"]);
        }
        was_running = running;
        std::thread::sleep(WATCH_INTERVAL);
    }
}

/// In the window: set `close` once the client was seen and has been gone for
/// `CLOSE_AFTER`. Only active while `enabled()` returns true.
pub fn watch_for_client_exit(close: Arc<AtomicBool>, enabled: impl Fn() -> bool + Send + 'static, repaint: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let mut seen = false;
        let mut gone_since: Option<Instant> = None;
        loop {
            std::thread::sleep(WATCH_INTERVAL);
            if !enabled() {
                gone_since = None;
                continue;
            }
            if client_running() {
                seen = true;
                gone_since = None;
            } else if seen {
                let since = *gone_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= CLOSE_AFTER {
                    crate::checks::record("auto_close", true, &format!("{} s nach dem Ende des Clients geschlossen", CLOSE_AFTER.as_secs()));
                    close.store(true, Ordering::SeqCst);
                    repaint();
                    return;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eine Baukopie verdrängt das installierte LUMA nicht aus dem Autostart.
    #[test]
    fn build_copy_keeps_installed_autostart() {
        let used = std::env::temp_dir().join(format!("luma-autostart-{}.exe", std::process::id()));
        std::fs::write(&used, b"x").unwrap();
        let build = PathBuf::from(r"C:\x\app\target\debug\luma.exe");
        let gone = PathBuf::from(r"C:\gibt\es\nicht\LUMA.exe");
        assert_eq!(pick_autostart_exe(build.clone(), Some(used.clone()), None), used);
        assert_eq!(pick_autostart_exe(build.clone(), Some(build.clone()), Some(used.clone())), used);
        assert_eq!(pick_autostart_exe(build.clone(), Some(gone), None), build);
        assert_eq!(pick_autostart_exe(used.clone(), Some(build), None), used);
        let _ = std::fs::remove_file(&used);
    }
}
