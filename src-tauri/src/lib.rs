mod core;
use core::cmd;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .invoke_handler(tauri::generate_handler![
            cmd::save_grafana_config_cmd,
            cmd::load_grafana_config_cmd,
            cmd::check_grafana_config_cmd,
            cmd::query_grafana_cmd,
            cmd::test_grafana_cmd
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
