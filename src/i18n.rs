//! Sprachen: Deutsch (Original-Texte im Code) und Englisch.
//!
//! Alle sichtbaren Texte laufen beim Zeichnen durch [`tr`]. Auf Deutsch kommt der Text
//! unverändert zurück; auf Englisch wird er in `i18n_en.tsv` nachgeschlagen. Zeilen mit
//! `{}` sind Muster: der Teil an dieser Stelle (Zahlen, Namen …) wird übernommen und
//! selbst noch einmal übersetzt ("{} Spiele" → "{} games"). Unbekannte Texte (Namen,
//! Zahlen) bleiben, wie sie sind.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

static LANG: AtomicU8 = AtomicU8::new(0);

/// Wählbare Sprachen: (Kürzel, Anzeigename).
pub const LANGUAGES: [(&str, &str); 2] = [("de", "Deutsch"), ("en", "English")];

pub fn set_language(code: &str) {
    let v = if code.eq_ignore_ascii_case("en") { 1 } else { 0 };
    if LANG.swap(v, Ordering::Relaxed) != v {
        CACHE.with(|c| c.borrow_mut().clear());
    }
}

pub fn is_en() -> bool {
    LANG.load(Ordering::Relaxed) == 1
}

/// Sprache für Daten von Riot (Champion-, Item- und Runennamen).
pub fn data_locale() -> &'static str {
    if is_en() { "en_US" } else { "de_DE" }
}

struct Table {
    exact: HashMap<String, String>,
    /// (Teile zwischen den `{}`, englische Teile)
    patterns: Vec<(Vec<String>, Vec<String>)>,
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\t", "\t")
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut patterns = Vec::new();
        for line in include_str!("i18n_en.tsv").lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((de, en)) = line.split_once('\t') else { continue };
            let (de, en) = (unescape(de), unescape(en));
            if de.contains("{}") {
                let d: Vec<String> = de.split("{}").map(str::to_string).collect();
                let e: Vec<String> = en.split("{}").map(str::to_string).collect();
                if d.len() == e.len() && d.iter().any(|p| !p.trim().is_empty()) {
                    patterns.push((d, e));
                }
            } else {
                exact.insert(de, en);
            }
        }
        // Längere (genauere) Muster zuerst
        patterns.sort_by_key(|(d, _)| std::cmp::Reverse(d.iter().map(|p| p.len()).sum::<usize>()));
        Table { exact, patterns }
    })
}

thread_local! {
    static CACHE: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// Übersetzt einen sichtbaren Text in die eingestellte Sprache.
pub fn tr<S: AsRef<str>>(s: S) -> String {
    let s = s.as_ref();
    if !is_en() || s.is_empty() {
        return s.to_string();
    }
    if let Some(hit) = CACHE.with(|c| c.borrow().get(s).cloned()) {
        return hit;
    }
    let out = translate(s, 0);
    if out == s {
        note_miss(s);
    }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 6000 {
            c.clear();
        }
        c.insert(s.to_string(), out.clone());
    });
    out
}

/// Prüfhilfe: mit `LUMA_I18N_MISSES=<datei>` wird jeder Text, der deutsch aussieht und
/// keine englische Übersetzung hat, einmal in diese Datei geschrieben.
fn note_miss(s: &str) {
    static PATH: OnceLock<Option<String>> = OnceLock::new();
    let Some(path) = PATH.get_or_init(|| std::env::var("LUMA_I18N_MISSES").ok()) else { return };
    let lower = s.to_lowercase();
    let german = lower.chars().any(|c| "äöüß".contains(c))
        || lower.split(|c: char| !c.is_alphabetic()).any(|w| GERMAN_WORDS.contains(&w));
    if german {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{}", s.replace('\n', "\\n"));
        }
    }
}

const GERMAN_WORDS: [&str; 40] = [
    "und", "der", "die", "das", "dein", "deine", "deinen", "mit", "für", "nicht", "noch", "spiele", "spiel", "sieg", "siege",
    "niederlage", "seit", "bis", "auf", "aus", "ein", "eine", "wird", "werden", "keine", "kein", "heute", "gestern", "vor",
    "zum", "zur", "beim", "nach", "oder", "wenn", "taste", "egal", "stufe", "rang", "laden",
];

fn translate(s: &str, depth: u8) -> String {
    let t = table();
    if let Some(e) = t.exact.get(s) {
        return e.clone();
    }
    if depth > 8 {
        return s.to_string();
    }
    // Leerraum am Rand behalten
    let trimmed = s.trim();
    if trimmed.len() != s.len() && !trimmed.is_empty() {
        if let Some(e) = t.exact.get(trimmed) {
            let start = &s[..s.find(trimmed).unwrap_or(0)];
            let end = &s[start.len() + trimmed.len()..];
            return format!("{start}{e}{end}");
        }
    }
    for (d, e) in &t.patterns {
        if let Some(caps) = capture(s, d) {
            let mut out = String::new();
            for (i, part) in e.iter().enumerate() {
                out += part;
                if i < caps.len() {
                    out += &translate(caps[i], depth + 1);
                }
            }
            return out;
        }
    }
    // Mehrzeilige Texte zeilenweise
    if s.contains('\n') {
        return s.split('\n').map(|l| translate(l, depth + 1)).collect::<Vec<_>>().join("\n");
    }
    s.to_string()
}

/// Passt `s` auf das Muster (Teile zwischen den Platzhaltern)? Liefert die Platzhalter-Werte.
fn capture<'a>(s: &'a str, parts: &[String]) -> Option<Vec<&'a str>> {
    let first = parts.first()?;
    let last = parts.last()?;
    if !s.starts_with(first.as_str()) || !s.ends_with(last.as_str()) || s.len() < first.len() + last.len() {
        return None;
    }
    let mut rest = &s[first.len()..s.len() - last.len()];
    let mut caps = Vec::new();
    let mids = &parts[1..parts.len() - 1];
    for m in mids {
        if m.is_empty() {
            return None;
        }
        // Platzhalter dürfen nicht leer sein
        let skip = rest.chars().next()?.len_utf8();
        let at = rest[skip..].find(m.as_str())? + skip;
        caps.push(&rest[..at]);
        rest = &rest[at + m.len()..];
    }
    if rest.is_empty() {
        return None;
    }
    caps.push(rest);
    Some(caps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        let d: Vec<String> = "{} Spiele · {}% Siege".split("{}").map(str::to_string).collect();
        assert_eq!(capture("12 Spiele · 55% Siege", &d), Some(vec!["12", "55"]));
        assert_eq!(capture("Spiele", &d), None);
        // Platzhalter, die mit einem Mehrbyte-Zeichen beginnen ("–", "ä")
        let p: Vec<String> = "Phase: {} → {}".split("{}").map(str::to_string).collect();
        assert_eq!(capture("Phase: – → Im Spiel", &p), Some(vec!["–", "Im Spiel"]));
    }

    #[test]
    fn english() {
        set_language("en");
        assert_eq!(tr("Einstellungen"), "Settings");
        assert_eq!(tr("13 Spiele"), "13 games");
        assert_eq!(tr("Ahri"), "Ahri");
        assert_eq!(tr("Phase: – → Im Spiel"), "Phase: – → In game");
        assert_eq!(tr("+28 LP seit 07.11."), "+28 LP since 07.11.");
        assert_eq!(crate::stats::tier_de("EMERALD"), "Emerald");
        set_language("de");
        assert_eq!(tr("Einstellungen"), "Einstellungen");
    }
}
