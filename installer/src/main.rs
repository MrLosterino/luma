//! LUMA-Setup: installiert LUMA für das eigene Windows-Konto (ohne
//! Administratorrechte) nach `%LOCALAPPDATA%\Programs\LUMA`, legt Verknüpfungen
//! im Startmenü und auf dem Desktop an und trägt LUMA unter „Apps“ ein, damit es
//! sich dort wieder entfernen lässt (`LUMA.exe --uninstall`). Ein vorhandenes LUMA
//! wird aktualisiert, auch wenn es gerade läuft; die Einstellungen bleiben.
//!
//! Updates: Der Installer kann LUMA einen Update-Ordner mitgeben (z. B. ein mit Freunden
//! geteilter OneDrive-Ordner; LUMA übernimmt ihn beim nächsten Start aus
//! `update-source.txt`), sich selbst dort als `LUMA-Setup.exe` für andere ablegen und einem
//! laufenden LUMA Bescheid geben (`update.stamp`; mit „LUMA danach starten“ zusätzlich
//! `update.restart`, dann schließt sich das alte Fenster und das neue öffnet).
//!
//! Zum Prüfen: `--test-dir <Ordner>` legt nur die Programmdatei ab (keine
//! Verknüpfungen, keine Registry), `--screenshot <png>` speichert ein Bild des
//! Fensters, `--silent` installiert ohne Fenster. `--test-full <Ordner>` spielt
//! Installation und Deinstallation komplett durch – mit eigenem Registry-Schlüssel
//! (`HKCU\Software\LUMA-Setup-Test`) und Verknüpfungs-Ordnern im Prüfordner, ohne
//! Autostart; echte Apps-Liste, Desktop und Startmenü bleiben unberührt.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src/icon_art.rs"]
mod icon_art;

use eframe::egui::{self, vec2, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

/// Die fertige LUMA.exe, beim Bauen eingebettet.
const PAYLOAD: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/release/luma.exe"));
const VERSION: &str = env!("LUMA_VERSION");

/// Versionsmarke: LUMA erkennt daran einen Update-Installer, ohne ihn zu starten.
#[used]
static SETUP_MARK: &str = concat!("\u{1}LUMA-SETUP-MARK:", env!("LUMA_VERSION"), ";\u{1}");
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\LUMA";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "LUMA Companion";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Eigener Schlüssel für `--test-full` (wird danach ganz gelöscht).
const TEST_ROOT: &str = r"HKCU\Software\LUMA-Setup-Test";
const TEST_UNINSTALL_KEY: &str = r"HKCU\Software\LUMA-Setup-Test\Uninstall\LUMA";

/// Wohin die Installation schreibt: echt (Windows-Ordner, Apps-Liste, Autostart)
/// oder für die Prüfung (eigene Ordner und eigener Schlüssel).
struct Places {
    uninstall_key: String,
    /// PowerShell-Ausdrücke der Verknüpfungs-Ordner
    desktop: String,
    programs: String,
    /// Autostart-Eintrag („Mit League öffnen“) nachziehen
    touch_run: bool,
    /// Einstellungsordner von LUMA (Update-Quelle, Bescheid an ein laufendes LUMA)
    data_dir: PathBuf,
}

impl Places {
    fn real() -> Self {
        Self {
            uninstall_key: UNINSTALL_KEY.into(),
            desktop: "[Environment]::GetFolderPath('Desktop')".into(),
            programs: "[Environment]::GetFolderPath('Programs')".into(),
            touch_run: true,
            data_dir: luma_data_dir(),
        }
    }
}

/// Einstellungsordner von LUMA: `%APPDATA%\LUMA Companion`.
fn luma_data_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("LUMA Companion")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Suchmuster der Versionsmarken, erst zur Laufzeit zusammengesetzt (wie in LUMA).
fn mark_pattern(kind: &str) -> Vec<u8> {
    let key = std::hint::black_box(0x5au8);
    let enc: Vec<u8> = b"LUMA-".iter().map(|b| b ^ 0x5a).collect();
    let mut p: Vec<u8> = enc.iter().map(|b| b ^ key).collect();
    p.extend_from_slice(kind.as_bytes());
    p.extend_from_slice(b"-MARK:");
    p
}

fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.trim().split('.').map(|x| x.parse::<u32>().ok());
    let r = (it.next()??, it.next()??, it.next()??);
    if it.next().is_some() { None } else { Some(r) }
}

fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

/// Version hinter einer Marke ("BUILD" oder "SETUP") in den Bytes einer Datei.
fn version_in(bytes: &[u8], kind: &str) -> Option<String> {
    let p = mark_pattern(kind);
    bytes.windows(p.len()).enumerate().filter(|(_, w)| *w == p.as_slice()).find_map(|(i, _)| {
        let start = i + p.len();
        let tail = &bytes[start..bytes.len().min(start + 24)];
        let end = tail.iter().position(|b| *b == b';')?;
        let v = std::str::from_utf8(&tail[..end]).ok()?;
        parse_version(v).map(|_| v.to_string())
    })
}

/// Update-Quelle, die LUMA schon kennt (settings.json), sonst die zuletzt hinterlegte.
fn known_source(data: &Path) -> String {
    let from_settings = std::fs::read_to_string(data.join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["update_source"].as_str().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty());
    from_settings.or_else(|| std::fs::read_to_string(data.join("update-source.txt")).ok().map(|s| s.trim().to_string())).unwrap_or_default()
}

/// Ordner dieser Setup-Datei.
fn setup_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf))
}

/// Liegt diese Setup-Datei in einem geteilten Ordner (OneDrive, Dropbox, Google Drive,
/// iCloud, Netzwerk)? Dann ist das der naheliegende Update-Ordner.
fn shared_setup_dir() -> Option<PathBuf> {
    let d = setup_dir()?;
    let s = d.display().to_string();
    let l = s.to_lowercase();
    let shared = s.starts_with(r"\\") || ["onedrive", "dropbox", "google drive", "googledrive", "icloud"].iter().any(|k| l.contains(k));
    shared.then_some(d)
}

/// Diese Setup-Datei als `LUMA-Setup.exe` in den Update-Ordner legen, damit andere sie finden
/// (zum Installieren oder als Update aus LUMA heraus). Eine gleich neue oder neuere bleibt.
fn share_setup(folder: &Path) -> Result<String, String> {
    if !folder.is_dir() {
        return Err(t("Update-Ordner nicht gefunden", "Update folder not found"));
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let target = folder.join("LUMA-Setup.exe");
    let same = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y);
    if same(&me, &target) {
        return Ok(t("Diese Setup-Datei liegt schon im Update-Ordner", "This setup file is already in the update folder"));
    }
    if let Some(v) = std::fs::read(&target).ok().and_then(|b| version_in(&b, "SETUP")) {
        if !is_newer(VERSION, &v) {
            return Ok(t(&format!("Im Update-Ordner liegt schon LUMA {v}"), &format!("The update folder already has LUMA {v}")));
        }
    }
    let bytes = std::fs::read(&me).map_err(|e| e.to_string())?;
    let tmp = folder.join("LUMA-Setup.exe.neu");
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&target);
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(t(&format!("LUMA {VERSION} für andere in den Update-Ordner gelegt"), &format!("LUMA {VERSION} placed in the update folder for others")))
}

// Gleiche Farben, Schrift und Ecken wie LUMA selbst (siehe ../DESIGN.md)
const BG: Color32 = Color32::from_rgb(0x14, 0x12, 0x10);
const FIELD: Color32 = Color32::from_rgb(0x0e, 0x0d, 0x0b);
const CARD: Color32 = Color32::from_rgb(0x1d, 0x1b, 0x18);
const CARD2: Color32 = Color32::from_rgb(0x2a, 0x27, 0x23);
const HOVER: Color32 = Color32::from_rgb(0x36, 0x32, 0x2d);
const BORDER: Color32 = Color32::from_rgb(0x46, 0x40, 0x39);
const HAIRLINE: Color32 = Color32::from_rgb(0x32, 0x2e, 0x29);
const TEXT: Color32 = Color32::from_rgb(0xf4, 0xef, 0xe6);
const SUB: Color32 = Color32::from_rgb(0xcd, 0xc6, 0xba);
const MUTED: Color32 = Color32::from_rgb(0x98, 0x90, 0x84);
const ACCENT: Color32 = Color32::from_rgb(0xff, 0x6b, 0x1a);
const INK: Color32 = Color32::from_rgb(0x17, 0x13, 0x0f);
const LOSS: Color32 = Color32::from_rgb(0xe3, 0x54, 0x4f);

/// Barlow (SIL OFL 1.1) wie in LUMA; fehlende Zeichen kommen aus der eingebauten Schrift.
fn fonts() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    let fallback = f.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, data) in [
        ("barlow", include_bytes!("../../assets/fonts/Barlow-Regular.ttf").as_slice()),
        ("barlow-semi", include_bytes!("../../assets/fonts/Barlow-SemiBold.ttf").as_slice()),
        ("barlow-cond", include_bytes!("../../assets/fonts/BarlowCondensed-SemiBold.ttf").as_slice()),
    ] {
        f.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(data)));
        let family = if name == "barlow" { egui::FontFamily::Proportional } else { egui::FontFamily::Name(name.into()) };
        f.families.insert(family, std::iter::once(name.to_string()).chain(fallback.iter().cloned()).collect());
    }
    f
}

fn semi() -> egui::FontFamily {
    egui::FontFamily::Name("barlow-semi".into())
}

fn cond() -> egui::FontFamily {
    egui::FontFamily::Name("barlow-cond".into())
}

#[derive(Clone)]
struct Options {
    dir: PathBuf,
    desktop: bool,
    start_menu: bool,
    register: bool,
    /// Update-Ordner oder Web-Adresse für LUMA (leer = nichts ändern)
    update_source: String,
    /// Diese Setup-Datei in den Update-Ordner legen (für andere)
    share: bool,
    /// LUMA danach starten: ein offenes altes Fenster wird gebeten, sich zu schließen
    restart: bool,
}

fn default_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\LUMA"));
    base.join("Programs").join("LUMA")
}

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Wert aus der Registry lesen (über reg.exe).
fn reg_query(key: &str, value: &str) -> Option<String> {
    let out = hidden(Command::new("reg").args(["query", key, "/v", value])).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    text.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_prefix(value)?.trim_start();
        let rest = rest.strip_prefix("REG_SZ").or_else(|| rest.strip_prefix("REG_DWORD"))?;
        Some(rest.trim().to_string())
    })
}

fn reg_set(key: &str, value: &str, kind: &str, data: &str) -> bool {
    hidden(Command::new("reg").args(["add", key, "/v", value, "/t", kind, "/d", data, "/f"])).status().map(|s| s.success()).unwrap_or(false)
}

/// Schon installiertes LUMA: (Version, Ordner).
fn installed() -> Option<(String, PathBuf)> {
    let v = reg_query(UNINSTALL_KEY, "DisplayVersion")?;
    let d = reg_query(UNINSTALL_KEY, "InstallLocation").map(PathBuf::from).unwrap_or_else(default_dir);
    Some((v, d))
}

fn ps_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

/// Verknüpfung LUMA.lnk in einem Ordner (PowerShell-Ausdruck, z. B. GetFolderPath('Desktop')).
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

/// Sprache des Installers: Englisch? (Start: Windows-Sprache, umschaltbar oben rechts)
static EN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Deutscher oder englischer Text, je nach eingestellter Sprache.
fn t(de: &str, en: &str) -> String {
    if EN.load(std::sync::atomic::Ordering::Relaxed) { en.to_string() } else { de.to_string() }
}

fn shortcut(folder: &str, exe: &Path) -> bool {
    let dir = exe.parent().unwrap_or(Path::new("."));
    let script = format!(
        "$w = New-Object -ComObject WScript.Shell; $s = $w.CreateShortcut((Join-Path ({folder}) 'LUMA.lnk')); \
         $s.TargetPath = {exe}; $s.WorkingDirectory = {dir}; $s.IconLocation = {exe} + ',0'; $s.Description = 'LUMA - League Utility & Match Assistant'; $s.Save()",
        exe = ps_quote(exe),
        dir = ps_quote(dir)
    );
    hidden(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script])).status().map(|s| s.success()).unwrap_or(false)
}

/// Programmdatei ablegen. Läuft das alte LUMA noch (z. B. der Hintergrund-Helfer),
/// wird es zur Seite gelegt statt überschrieben; beim nächsten Mal aufgeräumt.
fn place_exe(dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", t("Ordner kann nicht angelegt werden", "Cannot create the folder")))?;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("LUMA.old-") && n.ends_with(".exe") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let exe = dir.join("LUMA.exe");
    if exe.exists() {
        if std::fs::read(&exe).map(|b| b == PAYLOAD).unwrap_or(false) {
            return Ok(exe);
        }
        if std::fs::remove_file(&exe).is_err() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            std::fs::rename(&exe, dir.join(format!("LUMA.old-{stamp}.exe"))).map_err(|e| format!("{}: {e}", t("Altes LUMA lässt sich nicht ersetzen", "Cannot replace the old LUMA")))?;
        }
    }
    let tmp = dir.join("LUMA.exe.neu");
    std::fs::write(&tmp, PAYLOAD).map_err(|e| format!("{}: {e}", t("Programmdatei kann nicht geschrieben werden", "Cannot write the program file")))?;
    std::fs::rename(&tmp, &exe).map_err(|e| format!("{}: {e}", t("Programmdatei kann nicht abgelegt werden", "Cannot place the program file")))?;
    match std::fs::metadata(&exe) {
        Ok(m) if m.len() == PAYLOAD.len() as u64 => Ok(exe),
        _ => Err(t("Programmdatei ist unvollständig", "The program file is incomplete")),
    }
}

/// Die ganze Installation. Gibt Programmpfad und erledigte Schritte zurück.
fn install(o: &Options, at: &Places) -> Result<(PathBuf, Vec<String>), String> {
    let mut done = Vec::new();
    let exe = place_exe(&o.dir)?;
    done.push(format!("{} {}", t("Programm nach", "Program in"), o.dir.display()));
    if o.start_menu {
        if shortcut(&at.programs, &exe) {
            done.push(t("Eintrag im Startmenü", "Start menu entry"));
        } else {
            done.push(t("Startmenü-Eintrag fehlgeschlagen", "Start menu entry failed"));
        }
    }
    if o.desktop {
        if shortcut(&at.desktop, &exe) {
            done.push(t("Verknüpfung auf dem Desktop", "Desktop shortcut"));
        } else {
            done.push(t("Desktop-Verknüpfung fehlgeschlagen", "Desktop shortcut failed"));
        }
    }
    if o.register {
        let exe_s = exe.display().to_string();
        let ok = [
            ("DisplayName", "REG_SZ", "LUMA".to_string()),
            ("DisplayVersion", "REG_SZ", VERSION.to_string()),
            ("Publisher", "REG_SZ", "LUMA".to_string()),
            ("DisplayIcon", "REG_SZ", format!("{exe_s},0")),
            ("InstallLocation", "REG_SZ", o.dir.display().to_string()),
            ("UninstallString", "REG_SZ", format!("\"{exe_s}\" --uninstall")),
            ("EstimatedSize", "REG_DWORD", (PAYLOAD.len() / 1024).to_string()),
            ("NoModify", "REG_DWORD", "1".to_string()),
            ("NoRepair", "REG_DWORD", "1".to_string()),
        ]
        .iter()
        .all(|(v, k, d)| reg_set(&at.uninstall_key, v, k, d));
        done.push(if ok { t("Eintrag unter Windows → Apps (zum Entfernen)", "Entry under Windows → Apps (to remove it)") } else { t("Apps-Eintrag fehlgeschlagen", "Apps entry failed") });
        // Läuft der Helfer „Mit League öffnen“ schon von einem anderen Ort, auf das neue LUMA zeigen
        if at.touch_run && reg_query(RUN_KEY, RUN_VALUE).is_some() {
            reg_set(RUN_KEY, RUN_VALUE, "REG_SZ", &format!("\"{exe_s}\" --watch"));
            done.push(t("„Mit League öffnen“ zeigt auf das neue LUMA", "\"Open with League\" points to the new LUMA"));
        }
    }
    // Update-Ordner an LUMA weitergeben (LUMA übernimmt ihn beim nächsten Start)
    let src = o.update_source.trim().trim_matches('"').trim().to_string();
    if !src.is_empty() {
        let _ = std::fs::create_dir_all(&at.data_dir);
        if known_source(&at.data_dir) == src && at.data_dir.join("settings.json").exists() {
            done.push(t(&format!("Update-Ordner: {src}"), &format!("Update folder: {src}")));
        } else if std::fs::write(at.data_dir.join("update-source.txt"), &src).is_ok() {
            done.push(t(&format!("Update-Ordner für LUMA: {src}"), &format!("Update folder for LUMA: {src}")));
        } else {
            done.push(t("Update-Ordner speichern fehlgeschlagen", "Saving the update folder failed"));
        }
        if o.share {
            match share_setup(Path::new(&src)) {
                Ok(text) => done.push(text),
                Err(e) => done.push(t(&format!("Für andere bereitstellen fehlgeschlagen: {e}"), &format!("Providing for others failed: {e}"))),
            }
        }
    }
    // Einem laufenden LUMA (Hintergrund-Helfer, offenes Fenster) Bescheid geben
    if at.data_dir.is_dir() {
        let stamp = now();
        let told = std::fs::write(at.data_dir.join("update.stamp"), format!("{stamp}\n{}", exe.display())).is_ok();
        if o.restart {
            let _ = std::fs::write(at.data_dir.join("update.restart"), stamp.to_string());
        }
        if told {
            done.push(t("Ein laufendes LUMA stellt sich auf die neue Version um", "A running LUMA switches to the new version"));
        }
    }
    Ok((exe, done))
}

/// Ziel einer Verknüpfung (leer, wenn es sie nicht gibt).
fn shortcut_target(lnk: &Path) -> String {
    if !lnk.exists() {
        return String::new();
    }
    let script = format!("(New-Object -ComObject WScript.Shell).CreateShortcut({}).TargetPath", ps_quote(lnk));
    hidden(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]))
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// `--test-full <Ordner>`: installieren und wieder entfernen, alles im Prüfordner und
/// unter `HKCU\Software\LUMA-Setup-Test`. Schreibt `report.txt` in den Ordner.
fn test_full(root: &Path) -> bool {
    let mut lines: Vec<String> = Vec::new();
    let mut ok = true;
    let mut check = |name: &str, pass: bool, lines: &mut Vec<String>| {
        lines.push(format!("{} {name}", if pass { "OK  " } else { "FAIL" }));
        ok &= pass;
    };
    let dir = root.join("LUMA");
    let (desk, start) = (root.join("Desktop"), root.join("Startmenue"));
    let _ = std::fs::create_dir_all(&desk);
    let _ = std::fs::create_dir_all(&start);
    let (data, updates) = (root.join("Daten"), root.join("Updates"));
    let _ = std::fs::create_dir_all(&data);
    let _ = std::fs::create_dir_all(&updates);
    let at = Places { uninstall_key: TEST_UNINSTALL_KEY.into(), desktop: ps_quote(&desk), programs: ps_quote(&start), touch_run: false, data_dir: data.clone() };
    let o = Options { dir: dir.clone(), desktop: true, start_menu: true, register: true, update_source: updates.display().to_string(), share: true, restart: false };
    let run_before = reg_query(RUN_KEY, RUN_VALUE);
    match install(&o, &at) {
        Ok((exe, done)) => {
            for d in &done {
                lines.push(format!("     {d}"));
            }
            let exe_s = exe.display().to_string();
            check("Programmdatei = eingebettetes LUMA", std::fs::read(&exe).map(|b| b == PAYLOAD).unwrap_or(false), &mut lines);
            check("Desktop-Verknüpfung zeigt auf LUMA.exe", shortcut_target(&desk.join("LUMA.lnk")).eq_ignore_ascii_case(&exe_s), &mut lines);
            check("Startmenü-Verknüpfung zeigt auf LUMA.exe", shortcut_target(&start.join("LUMA.lnk")).eq_ignore_ascii_case(&exe_s), &mut lines);
            check("Apps-Eintrag: Version", reg_query(TEST_UNINSTALL_KEY, "DisplayVersion").as_deref() == Some(VERSION), &mut lines);
            check("Apps-Eintrag: Ordner", reg_query(TEST_UNINSTALL_KEY, "InstallLocation").is_some_and(|l| l.eq_ignore_ascii_case(&dir.display().to_string())), &mut lines);
            check("Apps-Eintrag: Deinstallieren-Befehl", reg_query(TEST_UNINSTALL_KEY, "UninstallString").is_some_and(|u| u.contains(&exe_s) && u.ends_with("--uninstall")), &mut lines);
            check("Update-Ordner für LUMA hinterlegt", std::fs::read_to_string(data.join("update-source.txt")).ok().as_deref() == Some(updates.display().to_string().as_str()), &mut lines);
            let own = std::env::current_exe().ok().and_then(|p| std::fs::read(p).ok());
            let shared = std::fs::read(updates.join("LUMA-Setup.exe")).ok();
            check("Für andere bereitgestellt: LUMA-Setup.exe im Update-Ordner", shared.is_some() && shared == own && shared.as_deref().and_then(|b| version_in(b, "SETUP")).as_deref() == Some(VERSION), &mut lines);
            check("Bereitstellen ein zweites Mal lässt die Datei stehen", share_setup(&updates).is_ok() && std::fs::read(updates.join("LUMA-Setup.exe")).ok() == own, &mut lines);
            check("Laufendes LUMA bekommt Bescheid (update.stamp)", std::fs::read_to_string(data.join("update.stamp")).is_ok_and(|s| s.lines().nth(1) == Some(exe_s.as_str())), &mut lines);
            check("Kein Schließen-Wunsch ohne „LUMA danach starten“", !data.join("update.restart").exists(), &mut lines);
            // Deinstallation mit der installierten Datei, im Prüfmodus (eigener Schlüssel, eigene Ordner)
            let status = hidden(Command::new(&exe).arg("--uninstall-test").arg(TEST_UNINSTALL_KEY).arg(&desk).arg(&start)).status();
            check("Deinstallation lief", status.map(|s| s.success()).unwrap_or(false), &mut lines);
            // Die Programmdatei löscht ein Hintergrundbefehl kurz danach
            let t0 = std::time::Instant::now();
            while dir.exists() && t0.elapsed().as_secs() < 15 {
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            check("Verknüpfungen entfernt", !desk.join("LUMA.lnk").exists() && !start.join("LUMA.lnk").exists(), &mut lines);
            check("Apps-Eintrag entfernt", reg_query(TEST_UNINSTALL_KEY, "DisplayVersion").is_none(), &mut lines);
            check("Programmordner entfernt", !dir.exists(), &mut lines);
        }
        Err(e) => check(&format!("Installation: {e}"), false, &mut lines),
    }
    check("Autostart-Eintrag unverändert", reg_query(RUN_KEY, RUN_VALUE) == run_before, &mut lines);
    let _ = hidden(Command::new("reg").args(["delete", TEST_ROOT, "/f"])).status();
    let _ = std::fs::write(root.join("report.txt"), lines.join("\r\n") + "\r\n");
    ok
}

fn launch(exe: &Path, args: &[&str]) {
    let mut cmd = Command::new(exe);
    cmd.args(args);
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

#[derive(Clone)]
enum Stage {
    Ready,
    Working,
    Done(PathBuf, Vec<String>),
    Failed(String),
}

struct Setup {
    dir_text: String,
    desktop: bool,
    start_menu: bool,
    run_after: bool,
    update_source: String,
    share: bool,
    previous: Option<(String, PathBuf)>,
    stage: Arc<Mutex<Stage>>,
    logo: egui::TextureHandle,
    shot: Option<(PathBuf, u32, bool)>,
}

impl Setup {
    fn new(ctx: &egui::Context, shot: Option<PathBuf>) -> Self {
        ctx.set_fonts(fonts());
        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = BG;
        v.extreme_bg_color = FIELD;
        v.selection.bg_fill = Color32::from_rgb(0x6b, 0x35, 0x15);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.widgets.inactive.bg_fill = CARD2;
        v.widgets.inactive.weak_bg_fill = CARD2;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.hovered.bg_fill = HOVER;
        v.widgets.hovered.weak_bg_fill = HOVER;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, MUTED);
        v.widgets.inactive.fg_stroke = Stroke::new(1.5, TEXT);
        v.widgets.hovered.fg_stroke = Stroke::new(1.5, TEXT);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.noninteractive] {
            w.corner_radius = CornerRadius::same(4);
            w.expansion = 0.0;
        }
        ctx.set_visuals(v);
        ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = vec2(8.0, 6.0);
            s.spacing.button_padding = vec2(10.0, 5.0);
            s.spacing.icon_width = 18.0;
            for (style, size) in [(egui::TextStyle::Body, 14.5), (egui::TextStyle::Button, 14.5)] {
                s.text_styles.insert(style, egui::FontId::proportional(size));
            }
        });
        let previous = installed();
        let dir = previous.as_ref().map(|p| p.1.clone()).unwrap_or_else(default_dir);
        let stage = match std::env::var("LUMA_SETUP_SHOT").as_deref() {
            Ok("done") => Stage::Done(
                dir.join("LUMA.exe"),
                vec![
                    format!("{} {}", t("Programm nach", "Program in"), dir.display()),
                    t("Eintrag im Startmenü", "Start menu entry"),
                    t("Verknüpfung auf dem Desktop", "Desktop shortcut"),
                    t("Eintrag unter Windows → Apps (zum Entfernen)", "Entry under Windows → Apps (to remove it)"),
                    t(r"Update-Ordner für LUMA: D:\OneDrive\LUMA-Updates", r"Update folder for LUMA: D:\OneDrive\LUMA-Updates"),
                    t(&format!("LUMA {VERSION} für andere in den Update-Ordner gelegt"), &format!("LUMA {VERSION} placed in the update folder for others")),
                ],
            ),
            _ => Stage::Ready,
        };
        // Update-Ordner vorschlagen: den, den LUMA schon kennt, sonst den geteilten Ordner dieser
        // Setup-Datei (Prüfbilder: LUMA_SETUP_SOURCE)
        let update_source = std::env::var("LUMA_SETUP_SOURCE").ok().unwrap_or_else(|| {
            let known = known_source(&luma_data_dir());
            if known.is_empty() { shared_setup_dir().map(|d| d.display().to_string()).unwrap_or_default() } else { known }
        });
        // Prüfbild „Update“: LUMA_SETUP_PREV=<Version>
        let previous = match std::env::var("LUMA_SETUP_PREV") {
            Ok(v) => Some((v, default_dir())),
            Err(_) => previous,
        };
        let dir = previous.as_ref().map(|p| p.1.clone()).unwrap_or(dir);
        Self {
            dir_text: dir.display().to_string(),
            desktop: true,
            start_menu: true,
            run_after: true,
            update_source,
            share: false,
            previous,
            stage: Arc::new(Mutex::new(stage)),
            logo: ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([96, 96], &icon_art::rgba(96)), egui::TextureOptions::LINEAR),
            shot: shot.map(|p| (p, 0, false)),
        }
    }

    fn start(&self, ctx: &egui::Context) {
        let o = Options {
            dir: PathBuf::from(self.dir_text.trim()),
            desktop: self.desktop,
            start_menu: self.start_menu,
            register: true,
            update_source: self.update_source.clone(),
            share: self.share && Path::new(self.update_source.trim().trim_matches('"')).is_dir(),
            restart: self.run_after,
        };
        let stage = self.stage.clone();
        *stage.lock().unwrap() = Stage::Working;
        let ctx = ctx.clone();
        let run_after = self.run_after;
        std::thread::spawn(move || {
            let r = install(&o, &Places::real());
            let next = match r {
                Ok((exe, done)) => {
                    if run_after {
                        // wartet, bis ein offenes altes LUMA-Fenster zu ist
                        launch(&exe, &["--after-update"]);
                    }
                    Stage::Done(exe, done)
                }
                Err(e) => Stage::Failed(e),
            };
            *stage.lock().unwrap() = next;
            ctx.request_repaint();
        });
    }
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    Frame::NONE.fill(CARD).corner_radius(6).inner_margin(Margin::same(16)).stroke(Stroke::new(1.0, HAIRLINE)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn big_button(ui: &mut egui::Ui, text: &str, primary: bool) -> bool {
    let b = egui::Button::new(RichText::new(text).size(16.0).family(semi()).color(if primary { INK } else { TEXT }))
        .fill(if primary { ACCENT } else { CARD2 })
        .corner_radius(4)
        .min_size(vec2(150.0, 38.0));
    ui.add(b).clicked()
}

impl eframe::App for Setup {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let stage = self.stage.lock().unwrap().clone();
        egui::CentralPanel::default().frame(Frame::NONE.fill(BG).inner_margin(Margin::same(24))).show(root, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Image::new((self.logo.id(), vec2(56.0, 56.0))));
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("LUMA {VERSION}")).size(29.0).family(cond()).color(TEXT));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("League Utility & Match Assistant").size(14.0).color(MUTED));
                        if let Some((v, _)) = &self.previous {
                            if v != VERSION {
                                Frame::NONE.stroke(Stroke::new(1.0, BORDER)).corner_radius(3).inner_margin(Margin::symmetric(7, 2)).show(ui, |ui| {
                                    ui.label(RichText::new(format!("Update {v} → {VERSION}")).size(13.5).family(semi()).color(TEXT));
                                });
                            }
                        }
                    });
                });
                // Sprache umschalten
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let en = EN.load(std::sync::atomic::Ordering::Relaxed);
                    for (code, is_en) in [("EN", true), ("DE", false)] {
                        let on = en == is_en;
                        let b = egui::Button::new(RichText::new(code).size(14.0).family(semi()).color(if on { INK } else { SUB }))
                            .fill(if on { TEXT } else { CARD2 })
                            .corner_radius(4)
                            .min_size(vec2(34.0, 24.0));
                        if ui.add(b).clicked() {
                            EN.store(is_en, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                });
            });
            ui.add_space(18.0);
            match &stage {
                Stage::Ready | Stage::Failed(_) => {
                    card(ui, |ui| {
                        ui.label(RichText::new(t("Installieren nach", "Install to")).size(14.0).color(MUTED));
                        ui.add_space(4.0);
                        ui.add(egui::TextEdit::singleline(&mut self.dir_text).desired_width(f32::INFINITY));
                        ui.add_space(4.0);
                        ui.label(RichText::new(t("Nur für dein Windows-Konto – keine Administratorrechte nötig.", "Only for your Windows account – no administrator rights needed.")).size(13.0).color(MUTED));
                        ui.add_space(10.0);
                        ui.checkbox(&mut self.start_menu, RichText::new(t("Eintrag im Startmenü", "Start menu entry")).color(TEXT));
                        ui.checkbox(&mut self.desktop, RichText::new(t("Verknüpfung auf dem Desktop", "Desktop shortcut")).color(TEXT));
                        ui.checkbox(&mut self.run_after, RichText::new(t("LUMA danach starten", "Start LUMA afterwards")).color(TEXT));
                    });
                    ui.add_space(10.0);
                    card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(t("Update-Ordner", "Update folder")).size(14.0).color(MUTED));
                            ui.label(RichText::new(t("(freiwillig)", "(optional)")).size(12.5).color(MUTED));
                            if let Some(d) = setup_dir() {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let b = egui::Button::new(RichText::new(t("Ordner dieser Setup-Datei", "This setup file's folder")).size(12.5).color(SUB)).fill(CARD2).corner_radius(4);
                                    if ui.add(b).clicked() {
                                        self.update_source = d.display().to_string();
                                    }
                                });
                            }
                        });
                        ui.add_space(4.0);
                        ui.add(egui::TextEdit::singleline(&mut self.update_source).hint_text(t("leer = Updates von GitHub (Standard)", "empty = updates from GitHub (default)")).desired_width(f32::INFINITY));
                        ui.add_space(4.0);
                        ui.label(RichText::new(t("Leer lassen: LUMA holt neue Versionen bei jedem Start von GitHub. Oder einen Ordner eintragen, den du mit Freunden teilst – dann schaut LUMA dort nach.", "Leave empty: LUMA gets new versions from GitHub every time it starts. Or enter a folder you share with friends – then LUMA looks there.")).size(13.0).color(MUTED));
                        let is_dir = Path::new(self.update_source.trim().trim_matches('"')).is_dir();
                        ui.add_space(6.0);
                        ui.add_enabled_ui(is_dir, |ui| {
                            ui.checkbox(&mut self.share, RichText::new(t("Diese Version dort für andere bereitstellen", "Provide this version there for others")).color(TEXT));
                        });
                        let src = self.update_source.trim();
                        if !is_dir && !src.is_empty() && !src.starts_with("http") {
                            ui.label(RichText::new(t("Ordner nicht gefunden – bereitstellen geht nur in einen vorhandenen Ordner.", "Folder not found – providing only works into an existing folder.")).size(12.5).color(LOSS));
                        }
                    });
                    ui.add_space(10.0);
                    if let Some((v, _)) = &self.previous {
                        let text = if v == VERSION {
                            t(&format!("LUMA {v} ist schon installiert – wird neu eingerichtet."), &format!("LUMA {v} is already installed – it will be set up again."))
                        } else {
                            t(&format!("LUMA {v} ist installiert – wird auf {VERSION} aktualisiert."), &format!("LUMA {v} is installed – it will be updated to {VERSION}."))
                        };
                        ui.label(RichText::new(format!("{text} {}", t("Deine Einstellungen bleiben.", "Your settings stay."))).size(13.5).color(SUB));
                    } else {
                        ui.label(RichText::new(t("Entfernen später unter Windows-Einstellungen → Apps → LUMA.", "Remove it later under Windows Settings → Apps → LUMA.")).size(13.5).color(MUTED));
                    }
                    if let Stage::Failed(e) = &stage {
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("✗ {e}")).size(14.0).color(LOSS));
                    }
                    ui.with_layout(Layout::bottom_up(Align::Max), |ui| {
                        ui.spacing_mut().interact_size.y = 38.0;
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let updating = self.previous.as_ref().is_some_and(|(v, _)| v != VERSION);
                                let label = if matches!(stage, Stage::Failed(_)) {
                                    t("Erneut versuchen", "Try again")
                                } else if updating {
                                    t("Aktualisieren", "Update")
                                } else {
                                    t("Installieren", "Install")
                                };
                                if big_button(ui, &label, true) && !self.dir_text.trim().is_empty() {
                                    self.start(&ctx);
                                }
                                if big_button(ui, &t("Abbrechen", "Cancel"), false) {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            });
                        });
                    });
                }
                Stage::Working => {
                    card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(22.0).color(ACCENT));
                            ui.label(RichText::new(t("LUMA wird installiert …", "Installing LUMA …")).size(16.0).color(TEXT));
                        });
                    });
                }
                Stage::Done(exe, done) => {
                    card(ui, |ui| {
                        ui.label(RichText::new(t("LUMA ist installiert", "LUMA is installed")).size(23.0).family(cond()).color(TEXT));
                        ui.add_space(8.0);
                        for d in done {
                            let failed = d.contains("fehlgeschlagen") || d.contains("failed");
                            ui.label(RichText::new(format!("{} {d}", if failed { "✗" } else { "•" })).size(14.0).color(if failed { LOSS } else { SUB }));
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new(t("Starte League – LUMA verbindet sich von selbst.", "Start League – LUMA connects by itself.")).size(13.5).color(MUTED));
                    });
                    ui.add_space(10.0);
                    card(ui, |ui| {
                        ui.label(RichText::new(t("So kommen neue Versionen", "How new versions arrive")).size(15.0).family(semi()).color(TEXT));
                        ui.add_space(4.0);
                        let src = self.update_source.trim();
                        let steps = if src.is_empty() {
                            t("• LUMA schaut bei jedem Start auf GitHub nach einer neuen Version und zeigt oben „Update verfügbar“.\n• „Jetzt aktualisieren“, dann „Neu starten“ – fertig.\n• Eine neue LUMA-Setup.exe kannst du auch einfach starten oder ins LUMA-Fenster ziehen.", "• LUMA checks GitHub for a new version every time it starts and shows \"Update available\" at the top.\n• \"Update now\", then \"Restart\" – done.\n• You can also simply start a new LUMA-Setup.exe or drag it into the LUMA window.")
                        } else {
                            t("• Liegt eine neuere LUMA-Setup.exe oder LUMA.exe im Update-Ordner, zeigt LUMA oben „Update verfügbar“.\n• „Jetzt aktualisieren“, dann „Neu starten“ – fertig.\n• Für Freunde: in LUMA unter Einstellungen → Updates „Diese Version für andere bereitstellen“.", "• When a newer LUMA-Setup.exe or LUMA.exe is in the update folder, LUMA shows \"Update available\" at the top.\n• \"Update now\", then \"Restart\" – done.\n• For friends: in LUMA under Settings → Updates, \"Provide this version for others\".")
                        };
                        ui.label(RichText::new(steps).size(13.5).color(SUB));
                    });
                    let exe = exe.clone();
                    ui.with_layout(Layout::bottom_up(Align::Max), |ui| {
                        ui.spacing_mut().interact_size.y = 38.0;
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if big_button(ui, &t("Fertig", "Done"), true) {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                                if !self.run_after && big_button(ui, &t("LUMA starten", "Start LUMA"), false) {
                                    launch(&exe, &[]);
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            });
                        });
                    });
                }
            }
        });
        // Prüfbild
        if let Some((path, frames, requested)) = self.shot.as_mut() {
            *frames += 1;
            ctx.request_repaint();
            if *frames > 20 && !*requested {
                *requested = true;
                let path = path.clone();
                let ctx2 = ctx.clone();
                ctx.request_screenshot(move |img: Arc<egui::ColorImage>| {
                    let [w, h] = img.resolution();
                    let mut raw = Vec::with_capacity(w * h * 4);
                    for p in img.pixels() {
                        raw.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                    }
                    let _ = image::RgbaImage::from_raw(w as u32, h as u32, raw).map(|b| b.save(&path));
                    ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // Nur die Programmdatei ablegen (Prüfung, ohne Registry und Verknüpfungen)
    if let Some(dir) = arg("--test-full") {
        std::process::exit(if test_full(&dir) { 0 } else { 1 });
    }
    // Für das Update aus LUMA heraus: nur die eingebettete LUMA.exe ablegen, nichts installieren
    if let Some(out) = arg("--extract") {
        let ok = std::fs::write(&out, PAYLOAD).is_ok();
        std::process::exit(if ok { 0 } else { 1 });
    }
    if let Some(dir) = arg("--test-dir") {
        let ok = place_exe(&dir).is_ok() && std::fs::read(dir.join("LUMA.exe")).map(|b| b == PAYLOAD).unwrap_or(false);
        std::process::exit(if ok { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--silent") {
        let o = Options { dir: installed().map(|p| p.1).unwrap_or_else(default_dir), desktop: true, start_menu: true, register: true, update_source: String::new(), share: false, restart: false };
        std::process::exit(if install(&o, &Places::real()).is_ok() { 0 } else { 1 });
    }
    // Sprache: LUMA_SETUP_LANG (Prüfbilder), sonst die Sprache von Windows
    let lang = std::env::var("LUMA_SETUP_LANG").unwrap_or_else(|_| system_language().to_string());
    EN.store(lang.eq_ignore_ascii_case("en"), std::sync::atomic::Ordering::Relaxed);
    let shot = arg("--screenshot");
    let icon = egui::IconData { rgba: icon_art::rgba(64), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(format!("LUMA {VERSION} – Setup")).with_inner_size([580.0, 640.0]).with_resizable(false).with_icon(icon),
        ..Default::default()
    };
    let _ = eframe::run_native("LUMA Setup", options, Box::new(move |cc| Ok(Box::new(Setup::new(&cc.egui_ctx, shot)))));
}
