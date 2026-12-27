use crate::keybindings::{bindings, Binding};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

pub fn exe_dir() -> Result<PathBuf, String> {
    std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .map(Path::to_owned)
        .ok_or("无法定位程序目录".into())
}

pub(crate) fn persisted(text: &str, file: &str) -> Result<Value, String> {
    let data: Value =
        serde_json::from_str(text).map_err(|e| format!("PersistedSettings.json 无效：{e}"))?;
    let files = data["files"].as_array().ok_or("备份缺少 files")?;
    let Some(entry) = files.iter().find(|f| {
        f["name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(file))
    }) else {
        return Ok(json!({}));
    };
    let sections = entry["sections"].as_array().ok_or("备份缺少 sections")?;
    let mut result = json!({});
    for group in sections {
        let section = group["name"].as_str().ok_or("备份缺少分组名称")?;
        for item in group["settings"].as_array().ok_or("备份中缺少 settings")? {
            let name = item["name"].as_str().ok_or("备份中缺少设置名")?;
            result[section][name] = item["value"].clone();
        }
    }
    Ok(result)
}
pub(crate) fn ini(text: &str) -> Value {
    let mut section = "";
    let mut result = json!({});
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name.trim();
        } else if !section.is_empty() && !line.starts_with([';', '#']) {
            if let Some((name, value)) = line.split_once('=') {
                let start = value.rfind(']').map_or(0, |i| i + 1);
                let end = value[start..]
                    .find([';', '#'])
                    .map_or(value.len(), |i| start + i);
                result[section][name.trim()] = Value::String(value[..end].trim().to_owned());
            }
        }
    }
    result
}

#[derive(Serialize)]
pub struct Source {
    pub file: String,
    pub count: usize,
    pub game_count: usize,
    pub supplemented: usize,
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub game: Value,
    #[serde(skip)]
    pub rows: Vec<Binding>,
}

pub const PROFILE: &str = "settings.json";

// Replace the old file only after both settings groups are written and flushed.
pub fn save(dir: &Path, rows: &[Binding], game: &Value) -> Result<Source, String> {
    use std::io::Write;
    let mut data = json!({});
    for row in rows {
        data[&row.path[0]][&row.path[1]] = Value::String(row.value.clone());
    }
    let normalized = bindings(&data);
    if normalized.is_empty() || normalized.len() != rows.len() {
        return Err("按键数据不完整，原方案已保留".into());
    }
    let game = crate::game::snapshot(game);
    let game_count = crate::game::fields(&game).len();
    if game_count == 0 {
        return Err("客户端未返回游戏设置，原备份已保留".into());
    }
    let bytes = serde_json::to_vec_pretty(&json!({"version":1,"input":data,"game":game}))
        .map_err(|e| e.to_string())?;
    let temp = dir.join(format!(".settings-{}.tmp", std::process::id()));
    let mut output =
        fs::File::create_new(&temp).map_err(|e| format!("无法在程序目录创建方案：{e}"))?;
    let written = output.write_all(&bytes).and_then(|_| output.sync_all());
    drop(output);
    if let Err(e) = written.and_then(|_| fs::rename(&temp, dir.join(PROFILE))) {
        let _ = fs::remove_file(&temp);
        return Err(format!("保存失败，原方案已保留：{e}"));
    }
    Ok(Source {
        file: PROFILE.into(),
        supplemented: 0,
        warnings: vec![],
        count: normalized.len(),
        rows: normalized,
        game,
        game_count,
    })
}

fn optional(dir: &Path, name: &str) -> Result<Option<String>, String> {
    match fs::read_to_string(dir.join(name)) {
        Ok(text) => Ok(Some(text.trim_start_matches('\u{feff}').to_owned())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("读取 {name} 失败：{e}")),
    }
}

// Take persisted hotkeys first, then supplement missing entries from input.ini.
pub fn local_keys(config: Option<&Path>) -> Result<Vec<Binding>, String> {
    let Some(dir) = config.and_then(Path::parent) else {
        return Ok(vec![]);
    };
    let mut rows = vec![];
    if let Some(text) = optional(dir, "PersistedSettings.json")? {
        rows = bindings(&persisted(&text, "Input.ini")?);
    }
    if let Some(text) = optional(dir, "input.ini")? {
        for row in bindings(&ini(&text)) {
            if !rows.iter().any(|r| r.matches(&row)) {
                rows.push(row);
            }
        }
    }
    Ok(rows)
}

pub fn read(dir: &Path) -> Result<Source, String> {
    let mut names = vec![];
    let (rows, game) = if let Some(text) = optional(dir, PROFILE)? {
        let data: Value =
            serde_json::from_str(&text).map_err(|e| format!("{PROFILE} 无效：{e}"))?;
        let rows = bindings(&data["input"]);
        for (group, events) in data["input"].as_object().ok_or("方案缺少按键分组")? {
            for event in events.as_object().ok_or("无效的按键分组")?.keys() {
                if !rows
                    .iter()
                    .any(|r| &r.path[0] == group && &r.path[1] == event)
                {
                    return Err(format!("方案中按键格式无效：{group}.{event}"));
                }
            }
        }
        let game = crate::game::snapshot(&data["game"]);
        if data["version"] != json!(1) || rows.is_empty() || crate::game::fields(&game).is_empty() {
            return Err("settings.json 版本不符或备份不完整".into());
        }
        names.push(PROFILE);
        (rows, game)
    } else {
        let mut input = json!({});
        let mut game = json!({});
        if let Some(text) = optional(dir, "PersistedSettings.json")? {
            names.push("PersistedSettings.json");
            input = persisted(&text, "Input.ini")?;
            game = persisted(&text, "Game.cfg")?;
        }
        if let Some(text) = optional(dir, "game.cfg")? {
            let cfg = ini(&text);
            if crate::game::fields(&cfg).is_empty() {
                return Err("game.cfg 没有可用设置".into());
            }
            names.push("game.cfg");
            for (path, value) in crate::game::fields(&cfg) {
                crate::game::put(&mut game, &path, value);
            }
        }
        if let Some(text) = optional(dir, "keybindings.json")? {
            names.push("keybindings.json");
            input =
                serde_json::from_str(&text).map_err(|e| format!("keybindings.json 无效：{e}"))?;
            if bindings(&input).is_empty() {
                return Err("keybindings.json 未包含有效按键".into());
            }
        } else if bindings(&input).is_empty() {
            if let Some(text) = optional(dir, "input.ini")? {
                names.push("input.ini");
                input = ini(&text);
            }
        }
        (bindings(&input), game)
    };
    let game_count = crate::game::fields(&game).len();
    if rows.is_empty() && game_count == 0 {
        return Err(format!(
            "请先备份当前账号，或把原有配置放入 {}",
            dir.display()
        ));
    }
    Ok(Source {
        file: names.join(" + "),
        supplemented: 0,
        warnings: vec![],
        count: rows.len(),
        rows,
        game_count,
        game,
    })
}

#[tauri::command]
pub fn sync_source() -> Result<Source, String> {
    read(&exe_dir()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_legacy_game_and_input() {
        let dir = std::env::temp_dir().join(format!(
            "lol-source-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        assert!(read(&dir).is_err());
        let ini = dir.join("input.ini");
        fs::write(&ini,"\u{feff}[GameEvents]\r\nevtCastSpell1=[a]\r\nevtCastSpell2=null\r\n[HUDEvents]\nevntHudMoveableSelect=[Button 1]").unwrap();
        assert_eq!(read(&dir).unwrap().rows.len(), 3);
        let json = dir.join("PersistedSettings.json");
        fs::write(&json,r#"{"files":[{"name":"Game.cfg","sections":[{"name":"GameEvents","settings":[{"name":"evtCastSpell2","value":"[w]"}]}]},{"name":"Input.ini","sections":[{"name":"GameEvents","settings":[{"name":"evtCastSpell1","value":"[q]"}]}]}]}"#).unwrap();
        let src = read(&dir).unwrap();
        assert_eq!(src.count, 1);
        assert_eq!(src.rows[0].value, "[q]");
        assert_eq!(src.game_count, 1);
        fs::write(
            dir.join("game.cfg"),
            "[General]\nWidth=1920\n[Performance]\nShadowQuality=3",
        )
        .unwrap();
        let merged = read(&dir).unwrap();
        assert_eq!(merged.game["General"]["Width"], "1920");
        assert_eq!(merged.count, 1);
        fs::write(&json, "{").unwrap();
        assert!(read(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
#[ignore = "Read-only check of a local configuration directory"]
fn local_source_read_only() {
    let dir = std::env::var_os("LOL_TEST_SOURCE").unwrap();
    let src = read(Path::new(&dir)).unwrap();
    println!(
        "{}: {} keys, {} game settings",
        src.file, src.count, src.game_count
    );
    if src.rows.is_empty() {
        assert!(src.game_count > 0);
        return;
    }
    assert!(src.rows.iter().all(crate::keybindings::valid_row));
}
