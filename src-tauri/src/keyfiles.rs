use crate::keybindings::{bindings, game_event, unbound, Binding, MENU, TEAM, WARD};
use crate::source::{ini, persisted};
use crate::voice::{overlapping, voice_text};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const JSON: &str = "PersistedSettings.json";
const INI: &str = "input.ini";

pub fn lobby_only() -> Result<(), String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    if sys
        .processes()
        .values()
        .any(|p| p.name().eq_ignore_ascii_case("League of Legends.exe"))
    {
        return Err("检测到正在对局，请结束游戏后同步".into());
    }
    Ok(())
}

fn named(item: &Value, name: &str) -> bool {
    item["name"]
        .as_str()
        .is_some_and(|n| n.eq_ignore_ascii_case(name))
}

fn update_json(original: &str, rows: &[Binding]) -> Result<String, String> {
    let text = original.trim_start_matches('\u{feff}');
    let mut root: Value = serde_json::from_str(text).map_err(|e| format!("{JSON} 无效：{e}"))?;
    let files = root["files"].as_array_mut().ok_or("游戏配置缺少 files")?;
    if files.iter().filter(|f| named(f, INI)).count() != 1 {
        return Err("游戏配置缺少唯一的 Input.ini 节点".into());
    }
    let entry = files.iter_mut().find(|f| named(f, INI)).unwrap();
    let sections = entry["sections"]
        .as_array_mut()
        .ok_or("Input.ini 缺少 sections")?;
    let mut changed = false;
    for row in rows {
        let (group, key) = (&row.path[0], &row.path[1]);
        if !sections.iter().any(|s| named(s, group)) {
            sections.push(json!({"name":group,"settings":[]}));
        }
        for section in sections.iter_mut().filter(|s| named(s, group)) {
            let settings = section["settings"]
                .as_array_mut()
                .ok_or("按键分组缺少 settings")?;
            if !settings.iter().any(|s| named(s, key)) {
                settings.push(json!({"name":key,"value":row.value}));
                changed = true;
            }
            for item in settings.iter_mut().filter(|s| named(s, key)) {
                if item["value"] != row.value {
                    item["value"] = json!(row.value);
                    changed = true;
                }
            }
        }
    }
    if !changed {
        return Ok(original.into());
    }
    let mut bytes = vec![];
    let mut serializer = serde_json::Serializer::with_formatter(
        &mut bytes,
        serde_json::ser::PrettyFormatter::with_indent(b"    "),
    );
    root.serialize(&mut serializer).map_err(|e| e.to_string())?;
    let mut rendered = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    if original.ends_with('\n') {
        rendered.push('\n');
    }
    if original.contains("\r\n") {
        rendered = rendered.replace('\n', "\r\n");
    }
    if original.starts_with('\u{feff}') {
        rendered.insert(0, '\u{feff}');
    }
    Ok(rendered)
}

fn update_ini(original: &str, rows: &[Binding]) -> String {
    let nl = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let text = original.trim_start_matches('\u{feff}');
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for row in rows {
        let (group, key) = (&row.path[0], &row.path[1]);
        let mut inside = false;
        let mut insert = None;
        let mut found = false;
        for (i, line) in lines.iter_mut().enumerate() {
            let trimmed = line.trim();
            if let Some(section) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                inside = section.trim().eq_ignore_ascii_case(group);
            } else if inside {
                if let Some((name, rest)) = line.split_once('=') {
                    if name.trim().eq_ignore_ascii_case(key) {
                        found = true;
                        let tail = rest.rfind(']').map_or(0, |i| i + 1);
                        let comment = rest[tail..].find([';', '#']).map(|n| &rest[tail + n..]);
                        let mut next = format!("{name}={}", row.value);
                        if let Some(c) = comment {
                            next.push(' ');
                            next.push_str(c);
                        }
                        *line = next;
                    }
                }
            }
            if inside {
                insert = Some(i + 1);
            }
        }
        if !found {
            let at = insert.unwrap_or_else(|| {
                lines.push(format!("[{group}]"));
                lines.len()
            });
            lines.insert(at, format!("{key}={}", row.value));
        }
    }
    let mut out = lines.join(nl);
    if original.ends_with('\n') {
        out.push_str(nl);
    }
    if original.starts_with('\u{feff}') {
        out.insert(0, '\u{feff}');
    }
    out
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))
}

fn stage(path: &Path, text: &str) -> Result<(), String> {
    let mut f =
        fs::File::create_new(path).map_err(|e| format!("无法创建 {}：{e}", path.display()))?;
    f.write_all(text.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|e| e.to_string())?;
    drop(f);
    if read(path)? != text {
        return Err(format!("写入校验失败：{}", path.display()));
    }
    Ok(())
}

struct Edit {
    path: PathBuf,
    original: String,
    next: String,
}

impl Edit {
    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut path = self.path.as_os_str().to_owned();
        path.push(suffix);
        PathBuf::from(path)
    }
    fn check(&self, expected: &str) -> Result<(), String> {
        if read(&self.path)? != expected {
            return Err(format!("{} 已被其他程序改写", self.path.display()));
        }
        Ok(())
    }
}

fn commit(
    edits: &[Edit],
    stamp: &str,
    guard: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    let temp = format!(".{stamp}.tmp");
    let backup = format!(".before-sync-{stamp}.bak");
    let mut done = 0;
    let mut created = Vec::new();
    let result: Result<(), String> = (|| {
        for e in edits {
            e.check(&e.original)?;
            stage(&e.sibling(&backup), &e.original)?;
            stage(&e.sibling(&temp), &e.next)?;
            created.push(e.sibling(&temp));
        }
        guard()?;
        for e in edits {
            e.check(&e.original)?;
            fs::rename(e.sibling(&temp), &e.path)
                .map_err(|err| format!("无法替换 {}：{err}", e.path.display()))?;
            done += 1;
        }
        for e in edits {
            e.check(&e.next)?;
        }
        Ok(())
    })();
    if let Err(err) = result {
        let mut failures = vec![];
        for e in edits[..done].iter().rev() {
            let rollback = || -> Result<(), String> {
                stage(&e.sibling(&temp), &e.original)?;
                e.check(&e.next)?;
                fs::rename(e.sibling(&temp), &e.path).map_err(|e| e.to_string())?;
                e.check(&e.original)
            };
            if rollback().is_err() {
                failures.push(e.sibling(&backup).display().to_string());
            }
        }
        for path in created {
            let _ = fs::remove_file(path);
        }
        if failures.is_empty() {
            return Err(format!("{err}。未提交按键改动或已回退"));
        }
        return Err(format!(
            "{err}。部分文件未回退，请检查备份 {}",
            failures.join("、")
        ));
    }
    Ok(())
}

#[derive(Default, Debug)]
pub struct Outcome {
    pub keys: usize,
    pub ward: Option<String>,
    pub voice: bool,
    pub warnings: Vec<String>,
}

fn check_rows(rows: &[Binding], json: &str, ini_text: &str) -> Result<usize, String> {
    let a = bindings(&persisted(json.trim_start_matches('\u{feff}'), INI)?);
    let b = bindings(&ini(ini_text.trim_start_matches('\u{feff}')));
    Ok(rows
        .iter()
        .filter(|r| {
            [&a, &b]
                .iter()
                .any(|set| !set.iter().any(|x| x.matches(r) && x.value == r.value))
        })
        .count())
}

pub fn apply(
    root: &Path,
    rows: &[Binding],
    guard: impl Fn() -> Result<(), String>,
) -> Result<Outcome, String> {
    let mut report = Outcome::default();
    if rows.is_empty() {
        return Ok(report);
    }
    for (i, r) in rows.iter().enumerate() {
        if r.path.len() != 2
            || r.path
                .iter()
                .any(|s| s.is_empty() || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
            || !crate::keybindings::candidate(&r.path[0], &r.path[1])
            || rows[..i].iter().any(|v| v.matches(r))
            || !crate::keybindings::valid_row(r)
        {
            return Err(format!("方案按键无效或重复：{}", r.label()));
        }
    }
    let value = |name: &str| {
        rows.iter()
            .find(|r| game_event(r, name))
            .map(|r| r.value.as_str())
    };
    let menu = value(MENU).unwrap_or("");
    let ward = value(WARD);
    if overlapping(menu, value(TEAM).unwrap_or(""))
        || overlapping(
            ward.unwrap_or(""),
            value("evntPlayerPingCursor").unwrap_or(""),
        )
    {
        return Err("方案存在冲突，请检查角色菜单与语音、眼位与普通信号".into());
    }
    let dir = root.join("Game/Config");
    let jp = dir.join(JSON);
    let ip = dir.join(INI);
    let j = read(&jp)?;
    let i = read(&ip)?;
    report.keys = check_rows(rows, &j, &i)?;
    let next_j = update_json(&j, rows)?;
    let next_i = update_ini(&i, rows);
    if check_rows(rows, &next_j, &next_i)? != 0 {
        return Err("按键预检失败，未写入".into());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos()
        .to_string();
    let mut edits = vec![
        Edit {
            path: jp.clone(),
            original: j,
            next: next_j,
        },
        Edit {
            path: ip.clone(),
            original: i,
            next: next_i,
        },
    ];
    edits.retain(|e| e.original != e.next);
    if !edits.is_empty() {
        commit(&edits, &stamp, &guard)?;
    }
    if !unbound(menu) && value(TEAM).is_some_and(unbound) {
        let voice = || -> Result<bool, String> {
            let path = root.join("LeagueClient/Config/LCUAccountPreferences.yaml");
            let original = read(&path)?;
            let next = voice_text(&original, menu)?;
            if next == original {
                return Ok(false);
            }
            commit(
                &[Edit {
                    path,
                    original,
                    next,
                }],
                &stamp,
                &guard,
            )?;
            Ok(true)
        };
        match voice() {
            Ok(changed) => report.voice = changed,
            Err(e) => report.warnings.push(format!("独立队伍语音 · {e}")),
        }
    }
    if !edits.is_empty() || report.voice {
        std::thread::sleep(std::time::Duration::from_millis(450));
    }
    if report.voice {
        let path = root.join("LeagueClient/Config/LCUAccountPreferences.yaml");
        if !read(&path).is_ok_and(|s| voice_text(&s, menu).is_ok_and(|new| new == s)) {
            report.voice = false;
            report
                .warnings
                .push("客户端再次改写了独立语音键，请在客户端关闭后重试".into());
        }
    }
    let missing = check_rows(rows, &read(&jp)?, &read(&ip)?)?;
    if missing > 0 {
        return Err(format!(
            "客户端重新写入了 {missing} 项按键，请关闭客户端设置页后重试。备份编号 {stamp}"
        ));
    }
    report.ward = ward.map(String::from);
    if ward.is_none() && value("evntPlayerPingCursor").is_some() {
        report.warnings.push("这里有敌方眼位 · 方案缺少此项".into());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DOC: &str = r#"{"files":[{"name":"Game.cfg","sections":[]},{"name":"Input.ini","sections":[{"name":"GameEvents","settings":[{"name":"evtPlayerPingAreaIsWarded","value":"[h]"},{"name":"evntPlayerPingCursor","value":"[g]"},{"name":"evtPushToTalkTeam","value":"[c]"},{"name":"evtShowCharacterMenu","value":"[z]"}]}]}],"keep":true}"#;
    const TEXT:&str="\u{feff}[GameEvents]\r\nevtPlayerPingAreaIsWarded=[h] ; keep\r\nevntPlayerPingCursor=[g]\r\nUnknown=9";
    const YAML:&str="lol-premade-voice:\r\n    data:\r\n        pushToTalkKey: \"[ ]\"\r\n        pushToTalkTeamKey: \"[c]\"\r\nother:\r\n    data:\r\n        pushToTalkTeamKey: \"[c]\"\r\n";
    fn sample() -> Vec<Binding> {
        bindings(
            &json!({"GameEvents":{"evtShowCharacterMenu":"[c]","evtPushToTalkTeam":"[<Unbound>]","evtPlayerPingAreaIsWarded":"[g]","evntPlayerPingCursor":"[<Unbound>]"},"Quickbinds":{"evtCastSpell1smart":true},"WASD":{"CancelCurrentActions":"[c]"}}),
        )
    }
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "lol-keyfile-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let dir = path.join("Game/Config");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(JSON), DOC).unwrap();
            fs::write(dir.join(INI), TEXT).unwrap();
            fs::write(dir.join("game.cfg"), "keep").unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn two_files_voice_backup_and_repeat() {
        let f = Fixture::new();
        let dir = f.0.join("Game/Config");
        let voice = f.0.join("LeagueClient/Config/LCUAccountPreferences.yaml");
        fs::create_dir_all(voice.parent().unwrap()).unwrap();
        fs::write(&voice, YAML).unwrap();
        let rows = sample();
        let report = apply(&f.0, &rows, || Ok(())).unwrap();
        assert!(report.voice && report.warnings.is_empty());
        assert_eq!(report.ward.as_deref(), Some("[g]"));
        assert_eq!(report.keys, 6);
        let text = read(&dir.join(INI)).unwrap();
        assert!(
            text.starts_with("\u{feff}[GameEvents]\r\nevtPlayerPingAreaIsWarded=[g] ; keep\r\n")
        );
        assert!(text.contains("Unknown=9") && text.contains("CancelCurrentActions=[c]"));
        let doc = read(&dir.join(JSON)).unwrap();
        assert_eq!(check_rows(&rows, &doc, &text).unwrap(), 0);
        let root: Value = serde_json::from_str(&doc).unwrap();
        assert_eq!(root["keep"], true);
        assert_eq!(root["files"][0], json!({"name":"Game.cfg","sections":[]}));
        assert_eq!(
            read(&voice).unwrap(),
            YAML.replacen("[c]", "[<Unbound>]", 1)
        );
        assert_eq!(read(&dir.join("game.cfg")).unwrap(), "keep");
        let again = apply(&f.0, &rows, || Ok(())).unwrap();
        assert!(!again.voice && again.keys == 0);
        let copies: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|s| s == "bak"))
            .map(|e| read(&e.path()).unwrap())
            .collect();
        assert_eq!(copies.len(), 2);
        assert!(copies.contains(&DOC.to_owned()) && copies.contains(&TEXT.to_owned()));
    }
    #[test]
    fn voice_failure_does_not_abort() {
        let f = Fixture::new();
        let report = apply(&f.0, &sample(), || Ok(())).unwrap();
        assert_eq!(report.keys, 6);
        assert!(report.warnings[0].contains("语音"));
    }
    #[test]
    fn no_unrelated_voice_edits() {
        assert_eq!(voice_text(YAML, "[Ctrl][c]").unwrap(), YAML);
        assert!(voice_text("other: 1", "[c]").is_err());
        assert!(voice_text(&YAML.repeat(2), "[c]").is_err());
    }
    #[test]
    fn malformed_or_conflicting_profile_keeps_original() {
        let f = Fixture::new();
        let mut rows = sample();
        rows.iter_mut().find(|r| game_event(r, TEAM)).unwrap().value = "[c]".into();
        assert!(apply(&f.0, &rows, || Ok(())).is_err());
        rows[0].path[0] = "bad\nname".into();
        assert!(apply(&f.0, &rows, || Ok(())).is_err());
        assert_eq!(read(&f.0.join("Game/Config/input.ini")).unwrap(), TEXT);
        assert_eq!(
            read(&f.0.join("Game/Config/PersistedSettings.json")).unwrap(),
            DOC
        );
    }
    #[test]
    fn concurrent_second_write_rolls_first_back() {
        let f = Fixture::new();
        let dir = f.0.join("Game/Config");
        let err = apply(&f.0, &sample(), || {
            fs::write(dir.join(INI), "external").unwrap();
            Ok(())
        })
        .unwrap_err();
        assert!(err.contains("回退"));
        assert_eq!(read(&dir.join(JSON)).unwrap(), DOC);
        assert_eq!(read(&dir.join(INI)).unwrap(), "external");
    }
    #[test]
    fn guard_blocks_changes() {
        let f = Fixture::new();
        let err = apply(&f.0, &sample(), || Err("account".into())).unwrap_err();
        assert!(err.contains("account"));
        assert_eq!(read(&f.0.join("Game/Config/input.ini")).unwrap(), TEXT);
    }
}
