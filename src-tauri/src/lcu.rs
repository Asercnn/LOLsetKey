use crate::http::{Api, Lcu};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::Method;
use serde::Serialize;
use serde_json::Value;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub(crate) fn registered_root() -> Option<std::path::PathBuf> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Tencent\LOL")
        .ok()?;
    Some(std::path::PathBuf::from(
        key.get_value::<String, _>("InstallPath").ok()?,
    ))
}

pub fn connect() -> Result<Lcu, String> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let pid = sys
        .processes()
        .iter()
        .find(|(_, p)| p.name().eq_ignore_ascii_case("LeagueClientUx.exe"))
        .map(|(id, _)| *id)
        .ok_or("未检测到客户端，请先启动英雄联盟并登录")?;
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    let args = sys.process(pid).ok_or("客户端已退出")?.cmd();
    let flag = |prefix: &str| {
        args.iter()
            .filter_map(|v| v.to_str())
            .find_map(|s| s.strip_prefix(prefix))
            .filter(|s| !s.is_empty())
    };

    if let (Some(port), Some(token)) = (
        flag("--app-port=").and_then(|s| s.parse().ok()),
        flag("--remoting-auth-token="),
    ) {
        return Lcu::new(port, token.to_owned());
    }
    if let Some(root) = registered_root() {
        if let Ok(contents) = std::fs::read_to_string(root.join("LeagueClient").join("lockfile")) {
            let fields: Vec<_> = contents.trim().split(':').collect();
            if let ["LeagueClient", _, port, token, "https"] = fields.as_slice() {
                if let Ok(port) = port.parse() {
                    if !token.is_empty() {
                        return Lcu::new(port, token.to_string());
                    }
                }
            }
        }
    }
    if crate::permissions::mismatch(pid.as_u32()) {
        return Err(crate::permissions::MISMATCH.into());
    }
    Err("检测到客户端，但连接信息不可用。请等待登录完成后重试。".into())
}

const CURRENT: &str = "/lol-summoner/v1/current-summoner";

#[derive(Serialize)]
pub struct Player {
    pub id: String,
    name: String,
    icon: Option<String>,
}

fn identity(data: &Value) -> Result<String, String> {
    data["puuid"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            data["summonerId"]
                .as_u64()
                .filter(|id| *id > 0)
                .map(|id| id.to_string())
        })
        .ok_or_else(|| "请等待客户端登录完成".into())
}

pub fn check_player(api: &impl Api, expected: &str) -> Result<(), String> {
    if identity(&api.get(CURRENT)?)? != expected {
        return Err("当前账号已切换，请重新连接".into());
    }
    Ok(())
}

fn profile(api: &impl Api) -> Result<Player, String> {
    let data = api.get(CURRENT)?;
    let id = identity(&data)?;
    let mut name = ["gameName", "displayName"]
        .iter()
        .find_map(|key| data[*key].as_str().filter(|s| !s.is_empty()))
        .unwrap_or("已登录")
        .to_string();
    if let Some(tag) = data["tagLine"].as_str().filter(|s| !s.is_empty()) {
        name.push_str(&format!("#{tag}"));
    }
    let icon = data["profileIconId"].as_u64().and_then(|number| {
        let bytes = api
            .request(
                Method::GET,
                &format!("/lol-game-data/assets/v1/profile-icons/{number}.jpg"),
                None,
            )
            .ok()?;
        let mime = if bytes.starts_with(&[0xff, 0xd8]) {
            "jpeg"
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else {
            return None;
        };
        Some(format!(
            "data:image/{mime};base64,{}",
            STANDARD.encode(bytes)
        ))
    });
    Ok(Player { id, name, icon })
}

pub async fn background<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| "客户端任务执行失败")?
}

#[tauri::command]
pub async fn player() -> Result<Player, String> {
    background(|| profile(&connect()?)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    struct PlayerApi(bool);
    impl Api for PlayerApi {
        fn request(
            &self,
            method: Method,
            path: &str,
            _: Option<&Value>,
        ) -> Result<Vec<u8>, String> {
            assert_eq!(method, Method::GET);
            match path {
                CURRENT => Ok(
                    br#"{"puuid":"demo","gameName":"Alice","tagLine":"123","profileIconId":46}"#
                        .to_vec(),
                ),
                "/lol-game-data/assets/v1/profile-icons/46.jpg" if self.0 => {
                    Ok(vec![255, 216, 255, 217])
                }
                "/lol-game-data/assets/v1/profile-icons/46.jpg" => Err("404".into()),
                _ => panic!("unexpected path"),
            }
        }
    }
    #[test]
    fn player_icon_and_fallback() {
        let player = profile(&PlayerApi(true)).unwrap();
        assert_eq!(player.name, "Alice#123");
        assert!(player.icon.unwrap().starts_with("data:image/jpeg;base64,"));
        assert!(profile(&PlayerApi(false)).unwrap().icon.is_none());
    }
}

#[cfg(test)]
#[test]
#[ignore = "Requires a logged-in League Client; GET only"]
fn live_read_only() {
    let api = connect().unwrap();
    let user = profile(&api).unwrap();
    assert!(user.icon.is_some(), "头像不可用");
    let data = api.get("/lol-game-settings/v1/input-settings").unwrap();
    let keys = crate::keybindings::bindings(&data);
    assert!(!keys.is_empty());
    let schema = api
        .get("/lol-game-settings/v1/input-settings-schema")
        .unwrap_or_default();
    let local = crate::source::local_keys(crate::video::location().as_deref()).unwrap();
    println!(
        "{} input settings, {} local only, ward in GET: {}, ward name in schema: {}",
        keys.len(),
        local
            .iter()
            .filter(|b| !keys.iter().any(|r| r.matches(b)))
            .count(),
        keys.iter()
            .any(|b| crate::keybindings::game_event(b, crate::keybindings::WARD)),
        schema
            .to_string()
            .to_ascii_lowercase()
            .contains("evtplayerpingareaiswarded")
    );
    check_player(&api, &user.id).unwrap();
    let game = api.get("/lol-game-settings/v1/game-settings").unwrap();
    let fields = crate::game::fields(&game);
    assert!(!fields.is_empty());
    println!(
        "{} game settings, {} display fields",
        fields.len(),
        fields
            .iter()
            .filter(|(path, _)| path.iter().any(|key| matches!(
                key.as_str(),
                "Width" | "Height" | "WindowMode" | "Performance"
            )))
            .count()
    );
}
