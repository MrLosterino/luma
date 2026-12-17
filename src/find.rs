//! Suche für alle Suchfelder (Schnellsuche, Champions, Tier-Liste, Augmente, Pick & Ban).
//! Drei Stufen: genauer Textteil → Buchstabenfolge („mf“ findet Miss Fortune, Bibliothek
//! nucleo) → Tippfehler („yasou“ findet Yasuo, Bibliothek strsim). Eine spätere Stufe greift
//! nur, wenn die vorige nirgends etwas findet – so bleibt die Liste kurz.

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use std::cell::RefCell;

/// Mindestpunkte je Buchstabe, damit eine lose Buchstabenfolge zählt (geschätzt).
const MIN_SCORE_PER_CHAR: u32 = 16;
/// Ähnlichkeit 0–1, ab der ein vertippter Name gilt (geschätzt).
const MIN_SIMILAR: f64 = 0.7;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    All,
    Part,
    Letters,
    Typo,
}

pub struct Finder {
    q: Vec<char>,
    pattern: Pattern,
    mode: Mode,
}

thread_local! {
    static MATCHER: RefCell<Matcher> = RefCell::new(Matcher::new(Config::DEFAULT));
}

/// Nur Buchstaben und Ziffern, klein, jeweils mit der Stelle im Text.
fn plain(s: &str) -> Vec<(char, usize)> {
    s.chars().enumerate().filter(|(_, c)| c.is_alphanumeric()).flat_map(|(i, c)| c.to_lowercase().map(move |l| (l, i))).collect()
}

impl Finder {
    /// `all` = alle Texte, in denen gesucht wird (daran entscheidet sich die Stufe).
    pub fn new<'a>(query: &str, all: impl Iterator<Item = &'a str> + Clone) -> Self {
        let q: Vec<char> = plain(query).into_iter().map(|c| c.0).collect();
        let needle: String = q.iter().collect();
        let mut f = Self { pattern: Pattern::new(&needle, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy), q, mode: Mode::All };
        if !f.q.is_empty() {
            for m in [Mode::Part, Mode::Letters, Mode::Typo] {
                f.mode = m;
                if all.clone().any(|t| f.hit(t).is_some()) {
                    break;
                }
            }
        }
        f
    }

    /// Passt der Text? Punkte (höher = besser) und die Stellen der getroffenen Buchstaben.
    pub fn hit(&self, text: &str) -> Option<(u32, Vec<usize>)> {
        match self.mode {
            Mode::All => Some((0, Vec::new())),
            Mode::Part => {
                let t = plain(text);
                let at = (0..(t.len() + 1).saturating_sub(self.q.len())).find(|&i| t[i..i + self.q.len()].iter().map(|c| c.0).eq(self.q.iter().copied()))?;
                let mut idx: Vec<usize> = t[at..at + self.q.len()].iter().map(|c| c.1).collect();
                idx.dedup();
                Some((if at == 0 { 2 } else { 1 }, idx))
            }
            Mode::Letters => MATCHER.with(|m| {
                let mut buf = Vec::new();
                let mut idx = Vec::new();
                let score = self.pattern.indices(Utf32Str::new(text, &mut buf), &mut m.borrow_mut(), &mut idx)?;
                (score >= self.q.len() as u32 * MIN_SCORE_PER_CHAR).then(|| {
                    idx.sort_unstable();
                    idx.dedup();
                    (score, idx.into_iter().map(|i| i as usize).collect())
                })
            }),
            Mode::Typo => {
                if self.q.len() < 3 {
                    return None;
                }
                let q: String = self.q.iter().collect();
                let t: Vec<char> = plain(text).into_iter().map(|c| c.0).collect();
                let whole: String = t.iter().collect();
                let start: String = t.iter().take(self.q.len()).collect();
                let s = strsim::normalized_damerau_levenshtein(&q, &whole).max(strsim::normalized_damerau_levenshtein(&q, &start));
                (s >= MIN_SIMILAR).then(|| ((s * 100.0) as u32, Vec::new()))
            }
        }
    }

    /// Treffer, beste zuerst (bei Gleichstand nach Namen).
    pub fn rank<T>(&self, items: impl IntoIterator<Item = (T, String)>) -> Vec<(T, String, Vec<usize>)> {
        let mut v: Vec<(u32, T, String, Vec<usize>)> = items.into_iter().filter_map(|(k, n)| self.hit(&n).map(|(s, at)| (s, k, n, at))).collect();
        v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
        v.into_iter().map(|(_, k, n, at)| (k, n, at)).collect()
    }
}

/// Champions zum Suchtext, beste zuerst.
pub fn champions(query: &str) -> Vec<(i64, String, Vec<usize>)> {
    let all: Vec<(i64, String)> = crate::ddragon::with(|d| d.champions.values().map(|c| (c.key, c.name.clone())).collect());
    Finder::new(query, all.iter().map(|c| c.1.as_str())).rank(all.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages() {
        let names = ["Miss Fortune", "Yasuo", "Yone", "Kai'Sa", "Katarina", "Lux", "Malphite"];
        let best = |q: &str| Finder::new(q, names.iter().copied()).rank(names.iter().map(|n| (0, n.to_string()))).first().map(|r| r.1.clone());
        assert_eq!(best("kaisa").as_deref(), Some("Kai'Sa"));
        assert_eq!(best("mf").as_deref(), Some("Miss Fortune"));
        assert_eq!(best("yasou").as_deref(), Some("Yasuo"));
        assert_eq!(best("lux").as_deref(), Some("Lux"));
        assert_eq!(best("xyzxyz"), None);
    }
}
