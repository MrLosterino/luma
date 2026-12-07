//! Windows-Meldungen mit Ton (Benachrichtigung unten rechts / im Info-Center), wenn LUMA im
//! Hintergrund ist: Spiel gefunden, Build gesetzt.
//!
//! LUMA ist keine Store-App; damit Windows die Meldungen unter „LUMA“ (mit Symbol) zeigt, trägt
//! LUMA sich einmal unter `HKCU\Software\Classes\AppUserModelId\LUMA.Companion` ein (nur dieses
//! Benutzerkonto, beim Deinstallieren entfernt).

/// Kennung, unter der Windows die Meldungen führt.
pub const APP_ID: &str = "LUMA.Companion";
/// Registry-Pfad dieser Kennung (unter HKEY_CURRENT_USER).
pub const APP_ID_KEY: &str = "Software\\Classes\\AppUserModelId\\LUMA.Companion";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Meldungstext als Toast-XML; `urgent` (Spiel gefunden) mit auffälligerem Ton.
pub fn toast_xml(title: &str, body: &str, urgent: bool) -> String {
    let sound = if urgent { "ms-winsoundevent:Notification.Reminder" } else { "ms-winsoundevent:Notification.Default" };
    format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual><audio src="{sound}"/></toast>"#,
        esc(title),
        esc(body)
    )
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    pub type HKEY = isize;
    pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001u32 as i32 as isize;
    pub const REG_SZ: u32 = 1;
    pub const RRF_RT_REG_DWORD: u32 = 0x10;
    #[link(name = "advapi32")]
    extern "system" {
        pub fn RegSetKeyValueW(key: HKEY, sub: *const u16, value: *const u16, ty: u32, data: *const c_void, len: u32) -> i32;
        pub fn RegGetValueW(key: HKEY, sub: *const u16, value: *const u16, flags: u32, ty: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        pub fn MessageBeep(kind: u32) -> i32;
    }
}

/// Hat jemand die Benachrichtigungen von Windows für alle Apps ausgeschaltet
/// (Einstellungen → System → Benachrichtigungen)? Dann zeigt Windows keine Meldung –
/// LUMA spielt dann nur den Ton.
#[cfg(windows)]
pub fn windows_off() -> bool {
    let (sub, name) = (wide("Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications"), wide("ToastEnabled"));
    let mut v: u32 = 1;
    let mut len: u32 = 4;
    let r = unsafe { sys::RegGetValueW(sys::HKEY_CURRENT_USER, sub.as_ptr(), name.as_ptr(), sys::RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut v as *mut u32).cast(), &mut len) };
    r == 0 && v == 0
}

#[cfg(not(windows))]
pub fn windows_off() -> bool {
    false
}

/// Ersatz, wenn Windows die Meldung nicht zeigt: der Windows-Hinweiston.
#[cfg(windows)]
fn beep(urgent: bool) {
    // MB_ICONEXCLAMATION / MB_ICONASTERISK
    unsafe {
        sys::MessageBeep(if urgent { 0x30 } else { 0x40 });
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Name und Symbol für Windows eintragen (einmal je Start reicht; überschreibt nur LUMAs Eintrag).
#[cfg(windows)]
pub fn register() -> bool {
    let icon = crate::settings::app_dir().join("notify-icon.png");
    if !icon.exists() {
        let px = crate::icon_art::rgba(96);
        if let Some(img) = image::RgbaImage::from_raw(96, 96, px) {
            let _ = std::fs::create_dir_all(crate::settings::app_dir());
            let _ = img.save(&icon);
        }
    }
    let key = wide(APP_ID_KEY);
    let mut ok = true;
    for (name, value) in [("DisplayName", "LUMA".to_string()), ("IconUri", icon.display().to_string())] {
        let (n, v) = (wide(name), wide(&value));
        let r = unsafe { sys::RegSetKeyValueW(sys::HKEY_CURRENT_USER, key.as_ptr(), n.as_ptr(), sys::REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32) };
        ok &= r == 0;
    }
    ok
}

/// Meldung zeigen. Gibt zurück, ob Windows Meldungen von LUMA zulässt (z. B. „Enabled“) –
/// oder den Fehler.
#[cfg(windows)]
pub fn show(title: &str, body: &str, urgent: bool) -> Result<String, String> {
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    unsafe {
        let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
    }
    register();
    let shown = (|| -> Result<String, String> {
        let doc = XmlDocument::new().map_err(|e| e.message().to_string())?;
        doc.LoadXml(&HSTRING::from(toast_xml(title, body, urgent))).map_err(|e| e.message().to_string())?;
        let toast = ToastNotification::CreateToastNotification(&doc).map_err(|e| e.message().to_string())?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID)).map_err(|e| e.message().to_string())?;
        // 0 = erlaubt, 1 = für LUMA aus, 2 = für alle Apps aus, 3 = Gruppenrichtlinie, 4 = Manifest
        let setting = notifier.Setting().map(|s| s.0).unwrap_or(-1);
        notifier.Show(&toast).map_err(|e| e.message().to_string())?;
        Ok(match setting {
            0 => "erlaubt",
            1 => "für LUMA ausgeschaltet",
            2 => "für alle Apps ausgeschaltet",
            3 => "per Gruppenrichtlinie aus",
            4 => "vom Manifest blockiert",
            _ => "unbekannt",
        }
        .to_string())
    })();
    // Zeigt Windows nichts (Benachrichtigungen aus, Fehler), wenigstens den Ton spielen
    if !matches!(shown.as_deref(), Ok("erlaubt")) {
        beep(urgent);
    }
    shown
}

#[cfg(not(windows))]
pub fn show(_title: &str, _body: &str, _urgent: bool) -> Result<String, String> {
    Err("nur unter Windows".into())
}

/// Im Hintergrund zeigen (blockiert den Aufrufer nicht).
pub fn show_async(title: String, body: String, urgent: bool) {
    std::thread::spawn(move || {
        let _ = show(&title, &body, urgent);
    });
}

/// `--notify-test <out.json>`: eine Probemeldung zeigen und festhalten, ob Windows sie annimmt.
pub fn test(out: &std::path::Path) -> bool {
    let r = show("LUMA – Test", "So sehen Meldungen von LUMA aus (Spiel gefunden, Build gesetzt).", false);
    let ok = r.is_ok();
    let report = serde_json::json!({
        "shown": ok,
        "windows_setting": r.as_ref().ok(),
        "error": r.as_ref().err(),
        "xml_ok": toast_xml("a<b", "c&d", true).contains("a&lt;b") && toast_xml("", "c&d", true).contains("c&amp;d"),
    });
    let _ = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap_or_default());
    ok
}
