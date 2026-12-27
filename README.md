# 英雄联盟配置同步工具

Windows x64，Rust + Tauri 2 + Vue 3。双击 `src-tauri\target\release\lol_set_key.exe`。

## 备份与一键同步

1. 在原账号配置完成、退出对局并回到大厅后，点击「备份当前账号配置」。工具优先读取本机按键，从 LCU 补充缺失项，并读取游戏、声音和画面设置，在 EXE 旁保存 `settings.json`。备份覆盖同名方案前会提示。如果本次会丢失已有按键，工具停止覆盖。
2. 切换目标账号，关闭客户端设置页，点击「刷新」核对头像和方案。点击「一键同步配置」，工具先提交游戏设置，再直接写入按键文件。
3. 未连接客户端时可点「仅同步本机按键」。离线模式无法核对账号，不修改画面、声音等其他设置。对局中禁止写入。

### 本机文件改键

- 工具从 Windows 注册表读取英雄联盟安装路径。按键同步会更新 `Game/Config/PersistedSettings.json` 的 Input.ini 节点和 `Game/Config/input.ini`，保留其他设置。两份文件必须存在。方案里的按键、训练模式和快捷施法项会在两份文件中分别核对。
- 「这里有敌方眼位」是 `GameEvents.evtPlayerPingAreaIsWarded`。普通信号光标是 `GameEvents.evntPlayerPingCursor`。若两者都绑定 G，需先修正方案的重复绑定。
- 当方案明确解绑队伍语音，且独立语音键与角色菜单冲突时，工具只更新 `LeagueClient/Config/LCUAccountPreferences.yaml` 里的 `lol-premade-voice.data.pushToTalkTeamKey`。语音文件失败会单独提示，不影响前两份按键文件。不调用语音解绑 API。
- 每份有改动的文件旁会创建 `.before-sync-编号.bak` 备份。两份游戏按键文件在替换前均检查原文件，任一替换失败时尝试回退已替换文件。若配置被其他程序同时改写，工具不会强行回退该文件。要手动还原时，请先退出游戏和客户端，把对应备份还原成原文件名。
- 文件核对只表示本机内容与方案一致。客户端可能在切换账号、退出、进入游戏时重新写入配置。若发现回写，请在关闭客户端后使用「仅同步本机按键」，再进训练模式验证。请勿将其他账号的本机配置误当作当前账号备份。

### LCU 接口核对

[社区 Swagger 清单](https://lcu.kebs.dev/) 标注客户端版本 26.20。核对的 [Swagger 数据](https://github.com/KebsCS/lcu-and-riotclient-api/blob/HEAD/lcu/swagger.json) 有 1,298 条路径，1,449 个操作。以下为 `/lol-game-settings/v1/` 下全部 10 个操作，客户端版本间可能存在差异。

| 路径后缀 | 方法 | 用途 |
| --- | --- | --- |
| `input-settings` | GET、PATCH | 仅在备份时 GET 补缺，不使用 PATCH 改键 |
| `input-settings-schema` | GET | 仅用于只读联调 |
| `game-settings` | GET、PATCH | 读取、提交游戏设置 |
| `game-settings-schema` | GET | 查询游戏设置结构 |
| `save` | POST | 仅用于保存游戏设置变更 |
| `ready`、`didreset` | GET 各一项 | 查询就绪、重置状态 |
| `reload-post-game` | POST | 赛后重新加载，工具不主动调用 |

清单未列独立眼位信号接口。参阅 [Riot 快捷键说明](https://support.riotgames.com/zh-cn/league-of-legends/performance/hotkeys-keybindings-faq)。

### 画面设置

游戏设置优先使用客户端接口。国服安装目录可识别时，备份会从 Game/Config/game.cfg 补充 API 未提供的画面项。同步时先核对 API，再只对本机文件中已存在、API 未提供的指定画面项做数值替换，保留其余配置。对局中请勿同步。

有本机改动时先在 game.cfg 旁保存 game.cfg.before-sync-时间戳.bak 并核对原件，再更新和读回文件。需要回退时退出游戏和客户端，保留当前配置后将对应备份复制为 game.cfg。结果可展开查看未匹配项。启动、刷新和备份都不会修改游戏设置。旧 settings.json 如果没有画面字段，需要根据原配置补齐，不能从当前账号推断旧值。

### 使用原有配置

优先使用 EXE 同目录的 `settings.json`。如需使用旧文件，请先移走该文件并保留副本，将同一套旧备份放在 EXE 旁，点击「刷新」。

- 游戏设置取自 `PersistedSettings.json` 的 Game.cfg 分组，同目录的 `game.cfg` 补充或覆盖同名字段。
- 按键依次选用 `keybindings.json`、`PersistedSettings.json` 的 Input.ini 分组、`input.ini`。只存了按键的旧文件无法恢复画面或声音。
- 旧配置可只包含游戏设置或只包含按键。界面分别显示两类数量，缺失的类别不提交。移动程序时一并复制配置，清理 target 前请另存方案。

### Windows 权限

优先让 WeGame、游戏客户端和本工具都以普通用户权限启动。如果客户端已用管理员权限启动且无法读取连接信息，正式版会提供「以管理员身份重启工具」。点击后核对 Windows 提示中的程序路径，确认后新窗口自动重连。取消授权会保留当前窗口。授权仅对本次启动生效。开发模式不提供此入口，请使用本地构建的正式版 EXE。

- [Riot 对 League Client API 的说明](https://developer.riotgames.com/docs/lol#league-client-api)
- [社区接口清单](https://lcu.kebs.dev/) 搜索 `lol-game-settings`。
- 只读联调可在项目根目录运行 `cmd.exe /c "call env.cmd && cargo test --manifest-path src-tauri/Cargo.toml --lib live_read_only -- --ignored --nocapture"`。该项需要登录，默认单元测试不执行。

## 本机开发

- 双击 `dev.cmd` 启动开发模式，使用端口 1420。
- 双击 `build.cmd` 编译独立 EXE。运行需要 WebView2 Runtime。此命令不生成安装包。
- 在项目目录用 PowerShell 运行测试 `cmd.exe /c "call env.cmd && cargo test --manifest-path src-tauri/Cargo.toml --lib"`。
- 本机 x64 MSVC 14.44.35207 和 Windows SDK 10.0.26100.0 位于 `%LOCALAPPDATA%\LOLDev`。`env.cmd` 仅在当前命令行设置编译环境。直接运行 Cargo 前请在 cmd 中执行 `call env.cmd`。

## 换电脑

安装 Node.js 24、pnpm 11、Rust stable x86_64-pc-windows-msvc、Visual Studio Build Tools 的 C++ 桌面开发组件和 Windows SDK，确保 WebView2 可用。使用干净源码，避免复制 node_modules、dist 和 src-tauri/target。在项目根目录运行 `pnpm install --frozen-lockfile`，再运行上述脚本。
