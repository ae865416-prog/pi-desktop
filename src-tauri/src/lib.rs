mod files;
mod preview;
mod rpc;
mod window_state;

use tauri::Manager;

/// scaffold 驗證用：證明「前端 → invoke → Rust → 回傳」整條鏈是通的。
#[tauri::command]
fn ping(name: String) -> String {
    // 開發期日誌：讓 `tauri dev` 的終端機看得到前端真的打進來了（IPC 煙霧測試）
    #[cfg(debug_assertions)]
    eprintln!("[ping] frontend invoked with name={name}");
    format!("pong from rust: {name}")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                window_state::restore(&window);
                window_state::watch(&window);

                // 開發期：把視窗實際尺寸／縮放印出來，方便確認 tauri.conf.json 的邏輯像素有沒生效
                #[cfg(debug_assertions)]
                {
                    let size = window.inner_size()?;
                    let scale = window.scale_factor()?;
                    eprintln!(
                        "[window] inner={}x{} physical, scale={}, logical={:.0}x{:.0}",
                        size.width,
                        size.height,
                        scale,
                        size.width as f64 / scale,
                        size.height as f64 / scale
                    );
                }
            }
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(rpc::RpcState::default())
        .manage(window_state::WindowStateStore::default())
        // 右欄瀏覽器只餵子資源，文件本身走 iframe srcdoc（理由見 preview.rs 開頭）
        .register_uri_scheme_protocol("pi-file", preview::handle)
        .invoke_handler(tauri::generate_handler![
            ping,
            rpc::rpc_start,
            rpc::rpc_send,
            rpc::rpc_stop,
            rpc::rpc_pid,
            rpc::rpc_set_tier,
            files::read_workspace_file,
            preview::preview_page
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
