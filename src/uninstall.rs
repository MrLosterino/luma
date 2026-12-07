//! `LUMA.exe --uninstall`: von Windows → Apps → LUMA → Deinstallieren aufgerufen.
//! Entfernt den Autostart-Helfer, die Verknüpfungen, den Apps-Eintrag und – nur
//! wenn LUMA aus dem vom Installer eingetragenen Ordner läuft – die Programmdatei
//! samt Ordner. Einstellungen und Statistik-Daten in `%APPDATA%` bleiben.

use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\LUMA";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn message(text: &str, kind: u32) -> i32 {
    let (t, c) = (wide(&crate::i18n::tr(text)), wide(&crate::i18n::tr("LUMA entfernen")));
    unsafe { MessageBoxW(0, t.as_ptr(), c.as_ptr(), kind) }
}

fn hidden(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(CREATE_NO_WINDOW)
}

/// Einen Wert unter `key` setzen (für das Update: neue Version im Apps-Eintrag).
pub(crate) fn reg_set(key: &str, value: &str, data: &str) -> bool {
    hidden(Command::new("reg").args(["add", key, "/v", value, "/t", "REG_SZ", "/d", data, "/f"])).status().map(|s| s.success()).unwrap_or(false)
}

pub(crate) fn install_location(key: &str) -> Option<PathBuf> {
    let out = hidden(Command::new("reg").args(["query", key, "/v", "InstallLocation"])).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    text.lines().find_map(|l| l.trim().strip_prefix("InstallLocation")?.trim_start().strip_prefix("REG_SZ").map(|r| PathBuf::from(r.trim())))
}

fn ps_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

pub fn run() {
    const MB_YESNO: u32 = 0x4;
    const MB_ICONQUESTION: u32 = 0x20;
    const MB_ICONINFORMATION: u32 = 0x40;
    const IDYES: i32 = 6;
    if message("LUMA wirklich entfernen?

Deine Einstellungen und gesammelten Statistiken bleiben erhalten.", MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    let Some((exe, ours)) = remove(UNINSTALL_KEY, &["[Environment]::GetFolderPath('Desktop')".into(), "[Environment]::GetFolderPath('Programs')".into()], true) else { return };
    message(
        &if ours { "LUMA wurde entfernt.".to_string() } else { format!("Verknüpfungen und Apps-Eintrag entfernt. Diese Programmdatei liegt nicht im Installationsordner und bleibt:
{}", exe.display()) },
        MB_ICONINFORMATION,
    );
}

/// Prüf-Deinstallation für den Installer-Test (`--uninstall-test <Schlüssel> <Ordner>…`):
/// ohne Rückfrage, mit eigenem Registry-Schlüssel und eigenen Verknüpfungs-Ordnern;
/// Autostart und andere LUMA-Prozesse bleiben unberührt.
pub fn run_test(key: &str, shortcut_dirs: &[String]) {
    if !key.starts_with(r"HKCU\Software\LUMA-Setup-Test\") {
        return; // nie den echten Eintrag
    }
    let dirs: Vec<String> = shortcut_dirs.iter().map(|d| ps_quote(Path::new(d))).collect();
    let _ = remove(key, &dirs, false);
}

/// Entfernt Verknüpfungen (nur die auf diese Programmdatei), den Apps-Eintrag und –
/// wenn LUMA aus dem eingetragenen Ordner läuft – Programmdatei und Ordner.
/// `real`: auch Autostart-Helfer aus und andere LUMA-Prozesse dieser Datei beenden.
fn remove(key: &str, folder_exprs: &[String], real: bool) -> Option<(PathBuf, bool)> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let ours = install_location(key).is_some_and(|l| l.to_string_lossy().eq_ignore_ascii_case(&dir.to_string_lossy()));
    let pid = std::process::id();
    let mut script = String::new();
    if real {
        // Autostart-Helfer aus und weitere LUMA-Prozesse aus diesem Ordner beenden
        let _ = crate::autolaunch::set_autostart(false);
        script += &format!("Get-Process luma -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq {exe} -and $_.Id -ne {pid} }} | Stop-Process -Force; ", exe = ps_quote(&exe));
    }
    script += &format!(
        "foreach ($f in @({list})) {{ $l = Join-Path $f 'LUMA.lnk';          if (Test-Path $l) {{ $t = (New-Object -ComObject WScript.Shell).CreateShortcut($l).TargetPath; if ($t -eq {exe}) {{ Remove-Item $l -Force }} }} }}",
        list = folder_exprs.join(", "),
        exe = ps_quote(&exe)
    );
    let _ = hidden(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script])).status();
    let _ = hidden(Command::new("reg").args(["delete", key, "/f"])).status();
    if real {
        // Eintrag für die Windows-Meldungen
        let _ = hidden(Command::new("reg").args(["delete", &format!("HKCU\\{}", crate::notify::APP_ID_KEY), "/f"])).status();
    }

    if ours {
        // Die laufende Datei kann sich nicht selbst löschen: kurz danach im Hintergrund
        let d = dir.display().to_string();
        let line = format!("ping -n 3 127.0.0.1 >nul & del /f /q \"{d}\\LUMA.exe\" \"{d}\\LUMA.old-*.exe\" \"{d}\\LUMA.exe.neu\" & rmdir \"{d}\"");
        use std::os::windows::process::CommandExt;
        let _ = Command::new("cmd").arg("/c").raw_arg(&line).creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS).spawn();
    }
    Some((exe, ours))
}
