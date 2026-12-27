use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub struct Binding {
    pub path: Vec<String>,
    pub value: String,
}

pub const WARD: &str = "evtPlayerPingAreaIsWarded";
pub const MENU: &str = "evtShowCharacterMenu";
pub const TEAM: &str = "evtPushToTalkTeam";

pub fn game_event(row: &Binding, name: &str) -> bool {
    row.path.len() >= 2
        && row.path[0].eq_ignore_ascii_case("GameEvents")
        && row.path[1].eq_ignore_ascii_case(name)
}

pub fn unbound(value: &str) -> bool {
    let v = value.trim();
    v.is_empty() || v.eq_ignore_ascii_case("[<Unbound>]") || v.eq_ignore_ascii_case("null")
}

impl Binding {
    pub fn matches(&self, other: &Self) -> bool {
        self.path.len() >= 2
            && other.path.len() >= 2
            && self.path[0].eq_ignore_ascii_case(&other.path[0])
            && self.path[1].eq_ignore_ascii_case(&other.path[1])
    }

    pub fn label(&self) -> String {
        if game_event(self, WARD) {
            format!("这里有敌方眼位（{}）", WARD)
        } else {
            self.path.join(".")
        }
    }
}

pub fn candidate(group: &str, event: &str) -> bool {
    let name = event.to_ascii_lowercase();
    name.starts_with("evt")
        || name.starts_with("evnt")
        || group.eq_ignore_ascii_case("WASD")
        || (group.eq_ignore_ascii_case("Quickbinds") && name.ends_with("smart"))
}

fn parse(group: &str, event: &str, data: &Value) -> Option<String> {
    let name = event.to_ascii_lowercase();
    if group.eq_ignore_ascii_case("Quickbinds") {
        if !name.ends_with("smart") {
            return None;
        }
        return match data {
            Value::Bool(b) => Some(u8::from(*b).to_string()),
            Value::Number(n) if matches!(n.as_u64(), Some(0 | 1)) => Some(n.to_string()),
            Value::String(s) if matches!(s.as_str(), "0" | "1") => Some(s.clone()),
            _ => None,
        };
    }
    if !candidate(group, event) {
        return None;
    }
    if data.is_null()
        || data
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("null"))
    {
        return Some("[<Unbound>]".into());
    }
    let value = data.as_str()?.trim();
    valid(value).then(|| value.to_owned())
}

// Keep the client's original group names, casing and optional value wrapper.
pub fn bindings(input: &Value) -> Vec<Binding> {
    let mut rows = vec![];
    for (group, section) in input.as_object().into_iter().flatten() {
        for event in section
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, _)| key)
        {
            let Some((path, data)) = crate::game::lookup(input, &[group.clone(), event.clone()])
            else {
                continue;
            };
            if let Some(value) = parse(group, event, data) {
                rows.push(Binding { path, value });
            }
        }
    }
    rows
}

pub fn valid_row(row: &Binding) -> bool {
    if row.path[0].eq_ignore_ascii_case("Quickbinds") {
        row.path[1].to_ascii_lowercase().ends_with("smart")
            && matches!(row.value.as_str(), "0" | "1")
    } else {
        valid(&row.value)
    }
}

fn valid(value: &str) -> bool {
    if value.len() > 128 || value.chars().any(char::is_control) {
        return false;
    }
    // The client also emits empty slots and trailing commas for an unused secondary key.
    if value.is_empty() {
        return true;
    }
    let mut brackets = false;
    let mut parts = value.strip_suffix(',').unwrap_or(value).split(|c| {
        match c {
            '[' => brackets = true,
            ']' => brackets = false,
            _ => (),
        };
        c == ',' && !brackets
    });
    let valid_combo = |combo: &str| {
        let mut rest = combo.trim();
        if rest.is_empty() {
            return false;
        }
        while !rest.is_empty() {
            let Some((key, tail)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) else {
                return false;
            };
            // LCU can serialize the space key as a single literal space.
            if (key != " " && key.trim().is_empty()) || key.contains('[') {
                return false;
            }
            rest = tail.trim_start();
        }
        true
    };
    valid_combo(parts.next().unwrap_or(""))
        && parts.next().is_none_or(valid_combo)
        && parts.next().is_none()
}

#[test]
fn key_syntax() {
    for key in [
        "[,]",
        "[Ctrl][q]",
        "[Shift] [Button 2], [Ctrl][l]",
        "[<Unbound>]",
        "[F1]",
        "[ ]",
        "[Alt][v],",
        "",
    ] {
        assert!(valid(key));
    }
    for key in ["[]", "[q", "q", "[a]bad", "[a],[b],[c]"] {
        assert!(!valid(key));
    }
}
