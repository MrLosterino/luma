//! Neuigkeiten: die Patchnotizen von der offiziellen League-Seite
//! (leagueoflegends.com, deutsch). Die Seiten liefern ihre Daten als JSON im
//! Abschnitt `__NEXT_DATA__`; der Text der Patchnotizen steckt dort als HTML und
//! wird hier in einfache Blöcke (Überschriften, Absätze, Aufzählungen) zerlegt.

use serde_json::Value;

pub const SITE: &str = "https://www.leagueoflegends.com";
/// Liste der Patchnotizen in der App-Sprache.
pub fn list_url() -> String {
    format!("{SITE}/{}/news/tags/patch-notes/", if crate::i18n::is_en() { "en-us" } else { "de-de" })
}
/// So viele Patchnotizen zeigt die Liste.
pub const LIST_MAX: usize = 12;

#[derive(Clone, Debug, Default)]
pub struct NewsItem {
    pub title: String,
    pub url: String,
    /// Veröffentlichung, UTC, `JJJJ-MM-TT`.
    pub date: String,
    pub summary: String,
    pub image: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// Abschnitt (z. B. „Champions“).
    Section(String),
    /// Geänderter Champion, Item, System …
    Title(String),
    /// Fähigkeit oder Unterpunkt.
    Detail(String),
    Text(String),
    Bullet(String),
    /// Begründung der Entwickler.
    Quote(String),
}

#[derive(Clone, Debug, Default)]
pub struct Article {
    pub url: String,
    pub blocks: Vec<Block>,
}

fn next_data(html: &str) -> Option<Value> {
    let start = html.find("id=\"__NEXT_DATA__\"")?;
    let open = html[start..].find('>')? + start + 1;
    let end = html[open..].find("</script>")? + open;
    serde_json::from_str(&html[open..end]).ok()
}

fn get(url: &str) -> Result<String, String> {
    crate::lcu::web_agent()
        .get(url)
        .call()
        .map_err(|e| format!("Seite nicht erreichbar ({e})"))?
        .into_string()
        .map_err(|e| format!("Antwort unlesbar ({e})"))
}

pub fn parse_list(html: &str) -> Vec<NewsItem> {
    let Some(d) = next_data(html) else { return Vec::new() };
    let mut out = Vec::new();
    for blade in d["props"]["pageProps"]["page"]["blades"].as_array().into_iter().flatten() {
        for it in blade["items"].as_array().into_iter().flatten() {
            let Some(path) = it["action"]["payload"]["url"].as_str() else { continue };
            if !path.contains("patch") {
                continue;
            }
            let url = if path.starts_with("http") { path.to_string() } else { format!("{SITE}{path}") };
            if out.iter().any(|n: &NewsItem| n.url == url) {
                continue;
            }
            out.push(NewsItem {
                title: it["title"].as_str().unwrap_or("").trim().to_string(),
                url,
                date: it["publishedAt"].as_str().unwrap_or("").chars().take(10).collect(),
                summary: strip_tags(it["description"]["body"].as_str().unwrap_or("")),
                image: it["media"]["url"].as_str().map(String::from),
            });
        }
    }
    out.truncate(LIST_MAX);
    out
}

pub fn fetch_list() -> Result<Vec<NewsItem>, String> {
    let list = parse_list(&get(&list_url())?);
    if list.is_empty() {
        Err("Keine Patchnotizen gefunden (Seitenaufbau geändert?)".into())
    } else {
        Ok(list)
    }
}

pub fn fetch_article(url: &str) -> Result<Article, String> {
    let html = get(url)?;
    let d = next_data(&html).ok_or("Seite ohne Daten")?;
    let body = d["props"]["pageProps"]["page"]["blades"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|b| b["richText"]["body"].as_str())
        .ok_or("Kein Text gefunden")?;
    let blocks = parse_html(body);
    if blocks.is_empty() {
        return Err("Kein Text gefunden".into());
    }
    Ok(Article { url: url.to_string(), blocks })
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..end];
        let rep = match ent {
            "nbsp" => Some(' '),
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match rep {
            Some(c) => out.push(c),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn tidy(s: &str) -> String {
    let s = decode_entities(s).replace('⇒', "→");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    tidy(&out)
}

/// HTML der Patchnotizen → Blöcke. Text sammelt sich bis zum schließenden
/// Tag des Blocks; verschachtelte Blöcke (Absatz in Aufzählung) werden einmal
/// ausgegeben.
pub fn parse_html(html: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut rest = html;
    let flush = |kind: &str, text: &mut String, blocks: &mut Vec<Block>, quote: bool| {
        let t = tidy(text);
        text.clear();
        if t.is_empty() {
            return;
        }
        let b = match kind {
            "h2" => Block::Section(t),
            "h3" => Block::Title(t),
            "h4" | "h5" => Block::Detail(t),
            "li" => Block::Bullet(t),
            _ if quote => Block::Quote(t),
            _ => Block::Text(t),
        };
        if blocks.last() != Some(&b) {
            blocks.push(b);
        }
    };
    const BLOCK: [&str; 7] = ["h2", "h3", "h4", "h5", "p", "li", "blockquote"];
    while let Some(lt) = rest.find('<') {
        text.push_str(&rest[..lt]);
        let Some(gt) = rest[lt..].find('>') else { break };
        let tag = &rest[lt + 1..lt + gt];
        rest = &rest[lt + gt + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
        if name == "br" {
            text.push(' ');
            continue;
        }
        if name == "script" || name == "style" {
            if !closing {
                if let Some(e) = rest.find("</") {
                    rest = &rest[e..];
                }
            }
            continue;
        }
        if !BLOCK.contains(&name.as_str()) {
            text.push(' ');
            continue;
        }
        let quote = stack.iter().any(|t| t == "blockquote");
        let current = stack.last().cloned().unwrap_or_default();
        if closing {
            flush(&name, &mut text, &mut blocks, quote);
            if let Some(pos) = stack.iter().rposition(|t| *t == name) {
                stack.truncate(pos);
            }
        } else {
            // Text vor einem neuen Block gehört zum äußeren Block
            flush(&current, &mut text, &mut blocks, quote);
            stack.push(name);
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_blocks() {
        let b = parse_html("<h2>Champions</h2><h3 class=\"change-title\">Ahri</h3><blockquote><p>Mehr&nbsp;Schaden.</p></blockquote><h4>Q</h4><ul><li><strong>Schaden:</strong> 40 ⇒ 50</li></ul>");
        assert_eq!(
            b,
            vec![
                Block::Section("Champions".into()),
                Block::Title("Ahri".into()),
                Block::Quote("Mehr Schaden.".into()),
                Block::Detail("Q".into()),
                Block::Bullet("Schaden: 40 → 50".into()),
            ]
        );
    }
}
