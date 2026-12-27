use crate::game;
use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

// Only these local graphics settings may be filled in. API-owned fields win.
const VIDEO: &[(&str, &[&str])] = &[
    (
        "General",
        &[
            "Width",
            "Height",
            "EnableScreenShake",
            "MinimizeCameraMotion",
            "WaitForVerticalSync",
            "ShowGodray",
        ],
    ),
    (
        "Performance",
        &[
            "ShadowQuality",
            "FrameCapType",
            "EnvironmentQuality",
            "EffectsQuality",
            "CharacterQuality",
            "EnableGrassSwaying",
            "EnableFXAA",
            "CharacterInking",
            "AutoPerformanceSettings",
        ],
    ),
    (
        "Accessibility",
        &[
            "ColorBrightness",
            "ColorGamma",
            "ColorLevel",
            "ColorContrast",
        ],
    ),
];

pub fn location() -> Option<PathBuf> {
    crate::lcu::registered_root()
        .map(|root| root.join("Game").join("Config").join("game.cfg"))
        .filter(|p| p.is_file())
}

fn numeric(key: &str, value: &str) -> bool {
    if key.starts_with("Color") {
        return value.parse::<f64>().is_ok_and(|v| (0.0..=1.0).contains(&v));
    }
    let Ok(n) = value.parse::<u32>() else {
        return false;
    };
    match key {
        "Width" | "Height" => (240..=16384).contains(&n),
        "FrameCapType" => n <= 32,
        _ if key.ends_with("Quality") => n <= 5,
        _ => n <= 1,
    }
}

fn video_keys() -> impl Iterator<Item = (&'static str, &'static str)> {
    VIDEO
        .iter()
        .flat_map(|&(group, keys)| keys.iter().map(move |&key| (group, key)))
}

fn setting_value(text: &str) -> &str {
    text.split([';', '#']).next().unwrap_or("").trim()
}

pub fn supplement(game_data: &mut Value, path: &Path) -> Result<(), String> {
    let text = fs::read_to_string(path).map_err(|e| format!("无法备份本机画面设置：{e}"))?;
    let cfg = crate::source::ini(text.trim_start_matches('\u{feff}'));
    for (group, key) in video_keys() {
        let field = [group.to_owned(), key.to_owned()];
        if game::lookup(game_data, &field).is_some() {
            continue;
        }
        if let Some((_, v)) = game::lookup(&cfg, &field) {
            if let Some(value) = v.as_str().map(setting_value).filter(|s| numeric(key, s)) {
                game::put(game_data, &field, Value::String(value.to_owned()));
            }
        }
    }
    Ok(())
}

pub struct Video {
    path: PathBuf,
    values: Vec<(String, String, String)>,
}

impl Video {
    pub fn missing(path: &Path, source: &Value, current: &Value) -> Self {
        let mut values = Vec::new();
        for (group, key) in video_keys() {
            let field = [group.to_owned(), key.to_owned()];
            if game::lookup(current, &field).is_some() {
                continue;
            }
            let Some((_, raw)) = game::lookup(source, &field) else {
                continue;
            };
            let value = match raw {
                Value::Bool(v) => u8::from(*v).to_string(),
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => continue,
            };
            if !numeric(key, &value) {
                continue;
            }
            values.push((group.to_string(), key.to_string(), value));
        }
        Self {
            path: path.to_owned(),
            values,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    // Edit only existing numeric values. Preserve comments, BOM and line endings.
    fn render(&self, text: &str) -> (String, Vec<String>, usize) {
        let mut output = String::with_capacity(text.len());
        let mut group = "";
        let mut handled = vec![];
        let mut changes = 0;
        for line in text.split_inclusive('\n') {
            let trimmed = line.trim_start_matches('\u{feff}').trim();
            if let Some(name) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                group = name.trim();
            } else if let Some((key, tail)) = line.split_once('=') {
                if let Some((section, name, new)) = self.values.iter().find(|(s, k, _)| {
                    s.eq_ignore_ascii_case(group) && k.eq_ignore_ascii_case(key.trim())
                }) {
                    let value = setting_value(tail);
                    if numeric(name, value) {
                        let label = format!("{section}.{name}");
                        if !handled.contains(&label) {
                            handled.push(label);
                        }
                        if value.parse::<f64>().ok() != new.parse::<f64>().ok() {
                            output.push_str(key);
                            output.push('=');
                            output.push_str(&tail.replacen(value, new, 1));
                            changes += 1;
                            continue;
                        }
                    }
                }
            }
            output.push_str(line);
        }
        (output, handled, changes)
    }

    pub fn apply(&self) -> Result<(Vec<String>, usize), String> {
        let original =
            fs::read_to_string(&self.path).map_err(|e| format!("无法读取 game.cfg：{e}"))?;
        let (next, handled, changes) = self.render(&original);
        if changes == 0 {
            return Ok((handled, 0));
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let backup = self
            .path
            .with_file_name(format!("game.cfg.before-sync-{stamp}.bak"));
        let temp = self.path.with_file_name(format!("game.cfg.{stamp}.tmp"));
        let write_new = |file: &Path, bytes: &[u8]| -> std::io::Result<()> {
            let mut out = fs::File::create_new(file)?;
            out.write_all(bytes)?;
            out.sync_all()
        };
        write_new(&backup, original.as_bytes())
            .map_err(|e| format!("game.cfg 备份失败，已停止：{e}"))?;
        if fs::read(&backup).map_err(|e| e.to_string())? != original.as_bytes() {
            return Err("game.cfg 备份校验失败".into());
        }
        write_new(&temp, next.as_bytes()).map_err(|e| format!("临时文件写入失败：{e}"))?;
        if fs::read(&self.path).map_err(|e| e.to_string())? != original.as_bytes() {
            let _ = fs::remove_file(&temp);
            return Err("游戏配置已变化，请回到大厅重试".into());
        }
        if let Err(e) = fs::rename(&temp, &self.path) {
            let _ = fs::remove_file(&temp);
            return Err(format!("无法更新 game.cfg：{e}"));
        }
        if fs::read(&self.path).map_err(|e| e.to_string())? != next.as_bytes() {
            return Err(format!("画面配置校验失败，原件位于 {}", backup.display()));
        }
        Ok((handled, changes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn local_video_round_trip_preserves_api_fields() {
        let dir = std::env::temp_dir().join(format!("lol-video-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("game.cfg");
        let old="\u{feff}[General]\r\nWindowMode=0\r\nHideEyeCandy=0\r\n[Performance]\r\nFrameCapType=2 ; cap\r\nOther=4\r\n";
        fs::write(&path, old).unwrap();
        let current = json!({"General":{"WindowMode":2,"HideEyeCandy":true}});
        let mut backup = current.clone();
        supplement(&mut backup, &path).unwrap();
        assert_eq!(backup["General"]["WindowMode"], 2);
        assert_eq!(backup["Performance"]["FrameCapType"], "2");
        let source = json!({"General":{"WindowMode":2,"HideEyeCandy":true},"Performance":{"FrameCapType":"9","Other":"1"}});
        let v = Video::missing(&path, &source, &current);
        assert_eq!(v.apply().unwrap().1, 1);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            old.replace("Type=2", "Type=9")
        );
        assert_eq!(v.apply().unwrap().1, 0);
        let copies: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path() != path)
            .collect();
        assert_eq!(copies.len(), 1);
        assert_eq!(fs::read_to_string(copies[0].path()).unwrap(), old);
        fs::remove_dir_all(&dir).unwrap();
    }
}
