mod core;
use core::{cmd, usb};

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .manage(usb::VideoSources::default())
        .register_asynchronous_uri_scheme_protocol("usb-video", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let owner = ctx.webview_label().to_owned();
            tauri::async_runtime::spawn(async move {
                responder.respond(usb::serve_video(app, owner, request).await);
            });
        })
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build());

    #[cfg(target_os = "android")]
    let builder = builder.plugin(usb::init());

    #[cfg(target_os = "macos")]
    let builder = builder.manage(usb::SelectedUsbRoot::default());

    builder
        .invoke_handler(tauri::generate_handler![
            cmd::save_grafana_config_cmd,
            cmd::load_grafana_config_cmd,
            cmd::check_grafana_config_cmd,
            cmd::query_grafana_cmd,
            usb::has_usb_drive_cmd,
            usb::select_usb_folder_cmd,
            usb::list_usb_directory_cmd,
            usb::read_usb_file_cmd,
            usb::export_usb_video_cmd,
            usb::create_usb_video_source_cmd,
            usb::release_usb_video_source_cmd
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
