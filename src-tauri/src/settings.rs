use crate::{
    http::Api,
    keybindings::{bindings, game_event, WARD},
    keyfiles,
    lcu::{background, check_player, connect},
};
use reqwest::Method;
use serde_json::Value;
use std::{path::Path, sync::Mutex};

const INPUT: &str = "/lol-game-settings/v1/input-settings";
const GAME: &str = "/lol-game-settings/v1/game-settings";
const SAVE: &str = "/lol-game-settings/v1/save";
static WRITER: Mutex<()> = Mutex::new(());

#[derive(serde::Serialize, Debug, Default)]
pub struct SyncResult {
    voice: bool,
    ward: Option<String>,
    local: usize,
    keys: usize,
    game: usize,
    matched: usize,
    skipped: Vec<String>,
}

// Finish any LCU save before editing the two game files. A later save can overwrite hotkeys.
fn game_settings(
    api: &impl Api,
    id: &str,
    game: &Value,
    config: Option<&Path>,
) -> Result<SyncResult, String> {
    if crate::game::fields(game).is_empty() {
        return Ok(SyncResult::default());
    }
    check_player(api, id)?;
    let current = api.get(GAME)?;
    let plan = crate::game::plan(game, &current);
    let video = config
        .map(|p| crate::video::Video::missing(p, game, &current))
        .filter(|v| !v.is_empty());
    if plan.changed > 0 {
        if api.get(GAME)? != current {
            return Err("客户端设置已变化，请刷新后重试".into());
        }
        check_player(api, id)?;
        api.request(Method::PATCH, GAME, Some(&plan.patch))?;
        check_player(api, id)?;
        api.request(Method::POST, SAVE, None)?;
        let verified = crate::game::plan(&plan.patch, &api.get(GAME)?);
        if verified.changed != 0 || !verified.skipped.is_empty() {
            return Err("游戏设置读回不一致".into());
        }
    }
    let mut report = SyncResult {
        game: plan.changed,
        matched: plan.matched,
        skipped: plan.skipped,
        ..Default::default()
    };
    if let Some(video) = video {
        check_player(api, id)?;
        keyfiles::lobby_only()?;
        let (handled, changed) = video.apply()?;
        report.local = changed;
        report.matched += handled.len();
        report
            .skipped
            .retain(|s| !handled.iter().any(|key| key.eq_ignore_ascii_case(s)));
    }
    Ok(report)
}

fn sync(
    api: Option<(&impl Api, &str)>,
    root: &Path,
    src: &crate::source::Source,
) -> Result<SyncResult, String> {
    let guard = || {
        keyfiles::lobby_only()?;
        if let Some((api, id)) = api {
            check_player(api, id)?;
        }
        Ok(())
    };
    guard()?;
    let mut result = if let Some((api, id)) = api {
        let cfg = root.join("Game/Config/game.cfg");
        match game_settings(api, id, &src.game, cfg.is_file().then_some(cfg.as_path())) {
            Ok(r) => r,
            Err(e) if !src.rows.is_empty() => SyncResult {
                skipped: vec![format!("游戏设置未全部确认 · {e}")],
                ..Default::default()
            },
            Err(e) => return Err(e),
        }
    } else {
        if src.rows.is_empty() {
            return Err("此方案没有本机按键，请登录后同步游戏设置".into());
        }
        let mut report = SyncResult::default();
        if src.game_count > 0 {
            report
                .skipped
                .push("离线模式仅同步按键，游戏设置需登录后同步".into());
        }
        report
    };
    if !src.rows.is_empty() {
        guard()?;
        let keys = keyfiles::apply(root, &src.rows, guard)?;
        result.keys = keys.keys;
        result.matched += src.rows.len();
        result.ward = keys.ward;
        result.voice = keys.voice;
        result.skipped.extend(keys.warnings);
    }
    Ok(result)
}

fn backup_at(
    api: &impl Api,
    id: &str,
    dir: &std::path::Path,
    config: Option<&std::path::Path>,
) -> Result<crate::source::Source, String> {
    check_player(api, id)?;
    let mut rows = crate::source::local_keys(config)?;
    let initial = rows.len();
    let mut warnings = vec![];
    if let Ok(data) = api.get(INPUT) {
        for b in bindings(&data) {
            if !rows.iter().any(|r| r.matches(&b)) {
                rows.push(b);
            }
        }
    }
    if rows.is_empty() {
        return Err("未读取到按键，原方案已保留".into());
    }
    if !rows.iter().any(|r| game_event(r, WARD)) {
        warnings.push("这里有敌方眼位 · 未获取到按键".into());
    }
    if dir.join(crate::source::PROFILE).exists() {
        let existing = crate::source::read(dir)?;
        let missing: Vec<_> = existing
            .rows
            .iter()
            .filter(|r| !rows.iter().any(|b| b.matches(r)))
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "本次缺少 {} 项按键（含 {}），已保留原方案",
                missing.len(),
                missing[0].label()
            ));
        }
    }
    check_player(api, id)?;
    let mut game = api.get(GAME)?;
    if crate::game::fields(&game).is_empty() {
        return Err("客户端游戏设置为空，保留原备份".into());
    }
    if let Some(path) = config {
        crate::video::supplement(&mut game, path)?;
    }
    check_player(api, id)?;
    let mut saved = crate::source::save(dir, &rows, &game)?;
    saved.supplemented = initial;
    saved.warnings = warnings;
    Ok(saved)
}

#[tauri::command]
pub async fn backup_settings(id: String) -> Result<crate::source::Source, String> {
    background(move || {
        let _guard = WRITER.try_lock().map_err(|_| "正在同步，请稍后再试")?;
        backup_at(
            &connect()?,
            &id,
            &crate::source::exe_dir()?,
            crate::video::location().as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn sync_settings(id: Option<String>, file: String) -> Result<SyncResult, String> {
    background(move || {
        let _guard = WRITER.try_lock().map_err(|_| "正在同步，请稍后再试")?;
        let src = crate::source::read(&crate::source::exe_dir()?)?;
        if src.file != file {
            return Err("同步文件已切换，请刷新后重试".into());
        }
        let root = crate::lcu::registered_root().ok_or("未找到本机英雄联盟安装目录")?;
        let connection = id.as_ref().map(|_| connect()).transpose()?;
        sync(connection.as_ref().zip(id.as_deref()), &root, &src)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::cell::Cell;

    #[derive(Default)]
    struct Mock {
        graphics: Cell<bool>,
        saved: Cell<bool>,
        ignore_patch: bool,
    }

    impl Api for Mock {
        fn request(
            &self,
            method: Method,
            path: &str,
            body: Option<&Value>,
        ) -> Result<Vec<u8>, String> {
            let data = match (method, path) {
                (Method::GET, "/lol-summoner/v1/current-summoner") => json!({"puuid":"player"}),
                (Method::GET, GAME) => {
                    let width = if self.saved.get() && !self.ignore_patch {
                        1920
                    } else {
                        1280
                    };
                    json!({"General":{"Width":width},"Volume":{"Music":0.5}})
                }
                (Method::PATCH, GAME) => {
                    assert_eq!(body, Some(&json!({"General":{"Width":1920}})));
                    self.graphics.set(true);
                    return Ok(vec![]);
                }
                (Method::GET, INPUT) => {
                    let key = if self.saved.get() && !self.ignore_patch {
                        "[a]"
                    } else {
                        "[q]"
                    };
                    json!({"GameEvents":{"evtCastSpell1":key,"evtCastSpell2":"[w]","other":true}})
                }
                (Method::POST, SAVE) => {
                    assert!(self.graphics.get());
                    self.saved.set(true);
                    return Ok(vec![]);
                }
                _ => panic!("unexpected endpoint"),
            };
            Ok(data.to_string().into_bytes())
        }
    }

    #[test]
    fn game_and_unsupported_settings() {
        let api = Mock::default();
        let game = json!({"General":{"Width":"1920","Unknown":1}});
        let r = game_settings(&api, "player", &game, None).unwrap();
        assert_eq!((r.keys, r.game, r.skipped.len()), (0, 1, 1));
        assert!(api.graphics.get() && api.saved.get());
    }

    #[test]
    fn reject_unconfirmed_or_wrong_account() {
        let api = Mock {
            ignore_patch: true,
            ..Default::default()
        };
        let game = json!({"General":{"Width":"1920"}});
        assert!(game_settings(&api, "other", &game, None).is_err());
        assert!(!api.graphics.get());
        assert!(game_settings(&api, "player", &game, None)
            .unwrap_err()
            .contains("读回"));
    }

    #[test]
    fn direct_hotkeys_offline_and_online_without_voice_or_input_writes() {
        let dir = std::env::temp_dir().join(format!(
            "lol-settings-files-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let config = dir.join("Game/Config");
        std::fs::create_dir_all(&config).unwrap();
        let ini = config.join("input.ini");
        std::fs::write(
            &ini,
            "[GameEvents]\nevtCastSpell1=[x]\nevtPlayerPingAreaIsWarded=[g]",
        )
        .unwrap();
        let doc = config.join("PersistedSettings.json");
        std::fs::write(&doc, r#"{"files":[{"name":"Input.ini","sections":[]}]}"#).unwrap();
        let api = Mock::default();
        let cfg = config.join("game.cfg");
        std::fs::write(&cfg, "[General]\nWidth=1280").unwrap();
        let src = backup_at(&api, "player", &dir, Some(&cfg)).unwrap();
        assert_eq!(src.count, 3);
        assert!(src
            .rows
            .iter()
            .any(|r| game_event(r, "evtCastSpell1") && r.value == "[x]"));
        let offline = sync(None::<(&Mock, &str)>, &dir, &src).unwrap();
        assert_eq!(offline.keys, 3);
        assert_eq!(offline.ward.as_deref(), Some("[g]"));
        assert_eq!(offline.skipped.len(), 1);
        std::fs::write(
            &ini,
            "[GameEvents]\nevtCastSpell1=[x]\nevtPlayerPingAreaIsWarded=[h]",
        )
        .unwrap();
        assert!(sync(Some((&api, "other")), &dir, &src).is_err());
        let online = sync(Some((&api, "player")), &dir, &src).unwrap();
        assert_eq!(online.keys, 2);
        assert!(std::fs::read_to_string(&ini)
            .unwrap()
            .contains("evtPlayerPingAreaIsWarded=[g]"));
        assert!(!api.saved.get());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
