//! Automatisch bannen und wählen in der Championauswahl.
//!
//! Ist der eigene Bann oder Pick an der Reihe, nimmt LUMA den ersten freien
//! Champion aus deiner Liste (beim Pick zuerst die Liste deiner Rolle, dann
//! „Alle Rollen“) und wählt ihn vor. Nach `pick_lock_delay` Sekunden wird er
//! festgelegt – aber nur, wenn du in der Zwischenzeit nichts anderes gewählt
//! hast. Champions, die gebannt, schon gewählt oder (beim Bann) von einem
//! Mitspieler vorgemerkt sind, werden übersprungen.

use crate::lcu::ClientApi;
use crate::settings::Settings;
use serde_json::{json, Value};
use std::collections::HashSet;

/// Rollen in der Reihenfolge des Clients; `ANY` = alle Rollen.
pub const ROLES: [(&str, &str); 6] = [("ANY", "Alle Rollen"), ("TOP", "Top"), ("JUNGLE", "Jungle"), ("MIDDLE", "Mid"), ("BOTTOM", "Bot"), ("UTILITY", "Support")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ban,
    Pick,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub action_id: i64,
    pub kind: Kind,
    pub champion: i64,
    /// Was der Client für diese Aktion gerade eingetragen hat (0 = nichts).
    pub current: i64,
}

fn actions(sess: &Value) -> Vec<&Value> {
    sess["actions"].as_array().map(|g| g.iter().flat_map(|x| x.as_array().into_iter().flatten()).collect()).unwrap_or_default()
}

/// Die eigene Aktion, die gerade läuft (Bann oder Pick).
pub fn my_action(sess: &Value) -> Option<&Value> {
    let local = sess["localPlayerCellId"].as_i64()?;
    actions(sess).into_iter().find(|a| {
        a["actorCellId"].as_i64() == Some(local)
            && a["isInProgress"].as_bool() == Some(true)
            && a["completed"].as_bool() != Some(true)
            && matches!(a["type"].as_str(), Some("ban") | Some("pick"))
    })
}

/// Champions, die nicht mehr gehen: gebannt oder schon gewählt (beide Teams).
pub fn unavailable(sess: &Value, mine: i64) -> HashSet<i64> {
    let mut out = HashSet::new();
    for a in actions(sess) {
        let c = a["championId"].as_i64().unwrap_or(0);
        if c > 0 && a["completed"].as_bool() == Some(true) {
            out.insert(c);
        }
    }
    for key in ["myTeamBans", "theirTeamBans"] {
        for c in sess["bans"][key].as_array().into_iter().flatten().filter_map(|x| x.as_i64()) {
            out.insert(c);
        }
    }
    let local = sess["localPlayerCellId"].as_i64().unwrap_or(-1);
    for p in sess["myTeam"].as_array().into_iter().flatten().chain(sess["theirTeam"].as_array().into_iter().flatten()) {
        if p["cellId"].as_i64() == Some(local) {
            continue;
        }
        let c = p["championId"].as_i64().unwrap_or(0);
        if c > 0 {
            out.insert(c);
        }
    }
    out.remove(&mine);
    out.remove(&0);
    out
}

/// Was Mitspieler vorgemerkt haben (nicht bannen).
fn teammate_intents(sess: &Value) -> HashSet<i64> {
    let local = sess["localPlayerCellId"].as_i64().unwrap_or(-1);
    sess["myTeam"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["cellId"].as_i64() != Some(local))
        .flat_map(|p| [p["championPickIntent"].as_i64().unwrap_or(0), p["championId"].as_i64().unwrap_or(0)])
        .filter(|c| *c > 0)
        .collect()
}

pub fn my_role(sess: &Value) -> String {
    let local = sess["localPlayerCellId"].as_i64().unwrap_or(-1);
    sess["myTeam"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["cellId"].as_i64() == Some(local))
        .and_then(|p| p["assignedPosition"].as_str())
        .unwrap_or("")
        .to_uppercase()
}

/// Wunschliste für eine Rolle: erst die Rolle, dann „Alle Rollen“.
pub fn pick_order(s: &Settings, role: &str) -> Vec<i64> {
    let mut v: Vec<i64> = Vec::new();
    for key in [role, "ANY"] {
        for c in s.pick_lists.get(key).into_iter().flatten() {
            if !v.contains(c) {
                v.push(*c);
            }
        }
    }
    v
}

/// Was jetzt zu tun ist. `pickable`/`bannable` leer = keine Einschränkung bekannt.
pub fn decide(sess: &Value, s: &Settings, pickable: &[i64], bannable: &[i64]) -> Option<Decision> {
    let a = my_action(sess)?;
    let action_id = a["id"].as_i64()?;
    let current = a["championId"].as_i64().unwrap_or(0);
    let kind = if a["type"].as_str() == Some("ban") { Kind::Ban } else { Kind::Pick };
    let taken = unavailable(sess, 0);
    let champion = match kind {
        Kind::Ban if s.auto_ban => {
            let intents = teammate_intents(sess);
            let own: HashSet<i64> = pick_order(s, &my_role(sess)).into_iter().take(1).collect();
            s.ban_list.iter().copied().find(|c| !taken.contains(c) && !intents.contains(c) && !own.contains(c) && (bannable.is_empty() || bannable.contains(c)))?
        }
        Kind::Pick if s.auto_pick => pick_order(s, &my_role(sess)).into_iter().find(|c| !taken.contains(c) && (pickable.is_empty() || pickable.contains(c)))?,
        _ => return None,
    };
    Some(Decision { action_id, kind, champion, current })
}

/// Champion für die Aktion vormerken (Hover).
pub fn hover(api: &dyn ClientApi, d: &Decision) -> bool {
    let path = format!("/lol-champ-select/v1/session/actions/{}", d.action_id);
    matches!(api.send("PATCH", &path, Some(&json!({"championId": d.champion}))), Some((c, _)) if c < 300)
}

/// Aktion abschließen (Bann ausführen / Champion festlegen).
pub fn lock(api: &dyn ClientApi, action_id: i64) -> bool {
    let path = format!("/lol-champ-select/v1/session/actions/{action_id}/complete");
    matches!(api.send("POST", &path, None), Some((c, _)) if c < 300)
}

pub fn id_list(v: Option<Value>) -> Vec<i64> {
    v.and_then(|v| v.as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect())).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(kind: &str) -> Value {
        json!({
            "localPlayerCellId": 2,
            "myTeam": [
                {"cellId": 0, "championId": 0, "championPickIntent": 157, "assignedPosition": "middle"},
                {"cellId": 2, "championId": 0, "championPickIntent": 0, "assignedPosition": "top"},
            ],
            "theirTeam": [{"cellId": 5, "championId": 86}],
            "bans": {"myTeamBans": [238], "theirTeamBans": []},
            "actions": [[{"id": 7, "actorCellId": 2, "type": kind, "isInProgress": true, "completed": false, "championId": 0}]],
        })
    }

    #[test]
    fn ban_skips_banned_and_teammate_hover() {
        let mut s = Settings { auto_ban: true, ..Default::default() };
        s.ban_list = vec![238, 157, 122];
        let d = decide(&session("ban"), &s, &[], &[]).unwrap();
        assert_eq!((d.kind, d.champion, d.action_id), (Kind::Ban, 122, 7));
    }

    #[test]
    fn pick_uses_role_then_any() {
        let mut s = Settings { auto_pick: true, ..Default::default() };
        s.pick_lists.insert("TOP".into(), vec![86, 266]);
        s.pick_lists.insert("ANY".into(), vec![1]);
        assert_eq!(decide(&session("pick"), &s, &[], &[]).unwrap().champion, 266);
        assert_eq!(decide(&session("pick"), &s, &[1, 86], &[]).unwrap().champion, 1);
    }
}
