mod files;
mod models;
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

/// 啟動時要自動綁定的工作區：命令列 `--workspace <path>`／`--workspace=<path>` 或
/// 環境變數 `PI_DESKTOP_OPEN_DIR`。前端一開場拿到就自動接續（不用再選資料夾）。
#[tauri::command]
fn initial_workspace() -> Option<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for (index, arg) in args.iter().enumerate() {
        if arg == "--workspace" {
            if let Some(next) = args.get(index + 1) {
                if !next.trim().is_empty() {
                    return Some(next.clone());
                }
            }
        }
        if let Some(rest) = arg.strip_prefix("--workspace=") {
            if !rest.trim().is_empty() {
                return Some(rest.to_string());
            }
        }
    }
    std::env::var("PI_DESKTOP_OPEN_DIR")
        .ok()
        .filter(|value| !value.trim().is_empty())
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
            initial_workspace,
            rpc::rpc_start,
            rpc::rpc_send,
            rpc::rpc_stop,
            rpc::rpc_pid,
            rpc::rpc_set_tier,
            files::read_workspace_file,
            models::probe_models,
            preview::preview_page
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
