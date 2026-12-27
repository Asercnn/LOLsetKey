// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
mod game;
mod http;
mod keybindings;
mod keyfiles;
mod lcu;
mod permissions;
mod settings;
mod source;
mod video;
mod voice;
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            settings::backup_settings,
            lcu::player,
            permissions::restart_for_client,
            source::sync_source,
            settings::sync_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
