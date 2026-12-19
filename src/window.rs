//! Merkt sich, wo und wie groß das Fenster zuletzt war, und öffnet LUMA genau dort wieder.
//!
//! Steht in einer eigenen kleinen Datei (`window.json` neben den Einstellungen). Gerechnet wird in
//! echten Bildschirmpunkten, so wie Windows sie angibt – auch mit mehreren Bildschirmen.
//! Ist der Bildschirm von damals nicht mehr da, rückt das Fenster auf einen vorhandenen.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Titelleiste: so viel davon muss zu sehen sein, damit man das Fenster anfassen kann.
const TITLE_H: i32 = 32;
const GRAB_W: i32 = 160;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Größe über den ganzen Bildschirm; x/y/w/h sind dann die Maße nach dem Verkleinern.
    #[serde(default)]
    pub maximized: bool,
    /// Anzeigegröße des Bildschirms damals (96 = 100 %).
    #[serde(default)]
    pub dpi: u32,
}

/// Bildschirm ohne Taskleiste: links, oben, rechts, unten.
type Area = [i32; 4];

/// Prüfläufe (Bilder) fassen die echte Datei nie an; mit LUMA_SHOT_WINDOW=<Datei> nutzen sie eine eigene.
fn path(test: bool) -> Option<PathBuf> {
    if test {
        std::env::var_os("LUMA_SHOT_WINDOW").map(PathBuf::from)
    } else {
        Some(crate::settings::app_dir().join("window.json"))
    }
}

pub fn load(test: bool) -> Option<Place> {
    let p: Place = serde_json::from_str(&std::fs::read_to_string(path(test)?).ok()?).ok()?;
    (p.w >= 200 && p.h >= 200).then_some(p)
}

pub fn save(p: &Place, test: bool) {
    if crate::settings::TESTING.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let (Some(path), Ok(text)) = (path(test), serde_json::to_string(p)) else { return };
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

fn overlap(a: (i32, i32), b: (i32, i32)) -> i32 {
    a.1.min(b.1) - a.0.max(b.0)
}

/// Lässt das Fenster, wo es war, solange man es dort anfassen kann; sonst auf den nächsten
/// Bildschirm rücken (und höchstens so groß wie dieser machen).
fn fit(p: Place, areas: &[Area]) -> Place {
    let grab = |a: &Area| overlap((p.x, p.x + p.w), (a[0], a[2])) >= GRAB_W && overlap((p.y, p.y + TITLE_H), (a[1], a[3])) >= TITLE_H / 2;
    if areas.is_empty() || areas.iter().any(grab) {
        return p;
    }
    let (cx, cy) = (p.x + p.w / 2, p.y + p.h / 2);
    let far = |a: &&Area| {
        let (dx, dy) = ((cx - cx.clamp(a[0], a[2])) as i64, (cy - cy.clamp(a[1], a[3])) as i64);
        dx * dx + dy * dy
    };
    inside(p, areas.iter().min_by_key(far).unwrap())
}

/// Ganz in diesen Bildschirm schieben.
fn inside(mut p: Place, a: &Area) -> Place {
    p.w = p.w.min(a[2] - a[0]);
    p.h = p.h.min(a[3] - a[1]);
    p.x = p.x.clamp(a[0], a[2] - p.w);
    p.y = p.y.clamp(a[1], a[3] - p.h);
    p
}

#[cfg(windows)]
pub use win::{current, find, restore};

#[cfg(windows)]
mod win {
    use super::{fit, inside, Area, Place};
    use std::sync::atomic::{AtomicIsize, Ordering};

    static HWND: AtomicIsize = AtomicIsize::new(0);

    #[repr(C)]
    #[derive(Default)]
    struct MonitorInfo {
        size: u32,
        monitor: Area,
        work: Area,
        flags: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Placement {
        length: u32,
        flags: u32,
        show: u32,
        min: [i32; 2],
        max: [i32; 2],
        normal: Area,
    }

    type MonitorProc = unsafe extern "system" fn(isize, isize, *const Area, isize) -> i32;

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowExW(parent: isize, after: isize, class: *const u16, title: *const u16) -> isize;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn GetWindowRect(hwnd: isize, r: *mut Area) -> i32;
        fn GetWindowPlacement(hwnd: isize, p: *mut Placement) -> i32;
        fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn IsZoomed(hwnd: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetDpiForWindow(hwnd: isize) -> u32;
        fn MonitorFromWindow(hwnd: isize, flags: u32) -> isize;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
        fn EnumDisplayMonitors(dc: isize, clip: *const Area, f: MonitorProc, data: isize) -> i32;
    }

    /// Das eigene Fenster mit diesem Titel (nicht das eines anderen laufenden LUMA).
    pub fn find(title: &str) -> Option<isize> {
        let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hwnd = 0;
        loop {
            let mut pid = 0;
            unsafe {
                hwnd = FindWindowExW(0, hwnd, std::ptr::null(), t.as_ptr());
                if hwnd == 0 {
                    return None;
                }
                GetWindowThreadProcessId(hwnd, &mut pid);
            }
            if pid == std::process::id() {
                HWND.store(hwnd, Ordering::Relaxed);
                return Some(hwnd);
            }
        }
    }

    fn info(monitor: isize) -> Option<MonitorInfo> {
        let mut i = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..Default::default() };
        (unsafe { GetMonitorInfoW(monitor, &mut i) } != 0).then_some(i)
    }

    fn areas() -> Vec<Area> {
        unsafe extern "system" fn each(m: isize, _dc: isize, _r: *const Area, data: isize) -> i32 {
            if let Some(i) = info(m) {
                (*(data as *mut Vec<Area>)).push(i.work);
            }
            1
        }
        let mut v: Vec<Area> = Vec::new();
        unsafe { EnumDisplayMonitors(0, std::ptr::null(), each, &mut v as *mut _ as isize) };
        v
    }

    /// Wo das Fenster gerade ist; `None`, solange es minimiert oder noch nicht zu sehen ist.
    pub fn current() -> Option<Place> {
        let hwnd = HWND.load(Ordering::Relaxed);
        unsafe {
            if hwnd == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                return None;
            }
            let place = |r: Area, maximized| Place { x: r[0], y: r[1], w: r[2] - r[0], h: r[3] - r[1], maximized, dpi: GetDpiForWindow(hwnd) };
            if IsZoomed(hwnd) == 0 {
                let mut r = Area::default();
                return (GetWindowRect(hwnd, &mut r) != 0).then(|| place(r, false));
            }
            let mut p = Placement { length: std::mem::size_of::<Placement>() as u32, ..Default::default() };
            let m = info(MonitorFromWindow(hwnd, 2))?;
            if GetWindowPlacement(hwnd, &mut p) == 0 {
                return None;
            }
            // Windows zählt diese Maße ab der Ecke neben der Taskleiste
            let (dx, dy) = (m.work[0] - m.monitor[0], m.work[1] - m.monitor[1]);
            let n = p.normal;
            let p = place([n[0] + dx, n[1] + dy, n[2] + dx, n[3] + dy], true);
            // auf einen anderen Bildschirm gezogen und dort groß gemacht: diesen merken
            let (cx, cy) = (p.x + p.w / 2, p.y + p.h / 2);
            let here = (m.monitor[0]..m.monitor[2]).contains(&cx) && (m.monitor[1]..m.monitor[3]).contains(&cy);
            Some(if here { p } else { inside(p, &m.work) })
        }
    }

    /// Fenster dorthin setzen, bevor es zu sehen ist (groß machen folgt mit dem ersten Bild).
    pub fn restore(hwnd: isize, p: &Place) {
        const NO_ZORDER_NO_ACTIVATE: u32 = 0x4 | 0x10;
        let mut p = fit(*p, &areas());
        unsafe {
            SetWindowPos(hwnd, 0, p.x, p.y, p.w, p.h, NO_ZORDER_NO_ACTIVATE);
            // Auf einem Bildschirm mit anderer Anzeigegröße passt Windows die Maße an: noch einmal
            // setzen. Hat sich die Anzeigegröße seitdem geändert, wächst das Fenster mit.
            let dpi = GetDpiForWindow(hwnd);
            if p.dpi > 0 && dpi > 0 && dpi != p.dpi {
                p.w = (p.w as i64 * dpi as i64 / p.dpi as i64) as i32;
                p.h = (p.h as i64 * dpi as i64 / p.dpi as i64) as i32;
            }
            SetWindowPos(hwnd, 0, p.x, p.y, p.w, p.h, NO_ZORDER_NO_ACTIVATE);
        }
    }
}

#[cfg(not(windows))]
pub fn current() -> Option<Place> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_fits_the_screens() {
        let main = [0, 0, 1920, 1040];
        let left = [-2560, -200, 0, 1200];
        let at = |x, y, w, h| Place { x, y, w, h, maximized: false, dpi: 96 };
        // genau dort, wo es war – auch am Rand angedockt, halb draußen oder auf dem linken Bildschirm
        for p in [at(300, 100, 1272, 720), at(-7, 0, 974, 1047), at(1700, 900, 1272, 720), at(-2400, -150, 1520, 940)] {
            assert_eq!(fit(p, &[main, left]), p);
        }
        // linker Bildschirm ist weg: ganz auf den vorhandenen
        assert_eq!(fit(at(-2400, -150, 1520, 940), &[main]), at(0, 0, 1520, 940));
        assert_eq!(fit(at(4000, 300, 1272, 720), &[main]), at(1920 - 1272, 300, 1272, 720));
        // größer als der einzige Bildschirm und Titelleiste unerreichbar
        assert_eq!(fit(at(-9000, -50, 3000, 2000), &[main]), at(0, 0, 1920, 1040));
        // Titelleiste über dem oberen Rand: wieder anfassbar machen
        assert_eq!(fit(at(300, -100, 1272, 720), &[main]), at(300, 0, 1272, 720));
        assert_eq!(fit(at(300, 100, 1272, 720), &[]), at(300, 100, 1272, 720));
    }

    #[test]
    fn file_is_read_back() {
        let p = Place { x: -7, y: 12, w: 1272, h: 720, maximized: true, dpi: 144 };
        assert_eq!(serde_json::from_str::<Place>(&serde_json::to_string(&p).unwrap()).unwrap(), p);
        assert!(serde_json::from_str::<Place>("kaputt").is_err());
    }
}
