mod capabilities;
mod agentrule;
mod files;
mod git;
mod models;
mod preview;
mod rpc;
mod sessions;
mod tools;
mod trust;
mod window_state;
mod windows;

use tauri::Manager;

/// 開發期除錯訊息：GUI 模式沒有主控台，統一丟到 `%TEMP%\pi-desktop.log`，
/// 正式建置什麼都不寫（也才不會留 console window）。
#[macro_export]
macro_rules! logln {
    ($($arg:tt)*) => {{
        #[cfg(debug_assertions)]
        {
            use std::io::Write as _;
            let path = std::env::temp_dir().join("pi-desktop.log");
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                let _ = writeln!(file, $($arg)*);
            }
        }
    }};
}

/// scaffold 驗證用：證明「前端 → invoke → Rust → 回傳」整條鏈是通的。
#[tauri::command]
fn ping(name: String) -> String {
    // 開發期日誌：讓 `tauri dev` 的終端機看得到前端真的打進來了（IPC 煙霧測試）
    crate::logln!("[ping] frontend invoked with name={name}");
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
            // 執行期快照目錄（每顆會話一份）：先注入給 tools，讀的時候取最新的那份
            if let Ok(dir) = app.path().app_config_dir() {
                tools::set_runtime_tools_dir(dir.join("runtime-tools"));
            }
            if let Some(window) = app.get_webview_window("main") {
                window_state::restore(&window);
                window_state::watch(&window);
                // 拖曳合併的停手判定（每 100ms 掃一次，見 `windows::spawn_dock_watcher`）
                windows::spawn_dock_watcher(app.handle().clone());

                // 開發期：把視窗實際尺寸／縮放印出來，方便確認 tauri.conf.json 的邏輯像素有沒生效。
                // `logln!` 在 release 是空巨集，所以整段一起 cfg 掉，不然 release 會噴未使用變數。
                #[cfg(debug_assertions)]
                {
                    let size = window.inner_size()?;
                    let scale = window.scale_factor()?;
                    crate::logln!(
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
        .manage(rpc::RpcPool::default())
        .manage(window_state::WindowStateStore::default())
        // 誰住在自己的獨立視窗裡（detach／dock 的唯一真相，見 windows.rs 開頭）
        .manage(windows::WindowRegistry::default())
        .manage(windows::DockTarget::default())
        .manage(windows::DockTracker::default())
        // 「最近的檔案」裡那些工作區外的依賴原始碼：只能讀登記過的（見 files.rs 開頭）
        .manage(files::ExternalAllowlist::default())
        // 右欄瀏覽器只餵子資源，文件本身走 iframe srcdoc（理由見 preview.rs 開頭）
        .register_uri_scheme_protocol("pi-file", preview::handle)
        .invoke_handler(tauri::generate_handler![
            ping,
            initial_workspace,
            rpc::rpc_open_session,
            agentrule::read_agent_rule,
            agentrule::set_agent_rule_enabled,
            agentrule::add_agent_rule,
            agentrule::remove_agent_rule,
            rpc::rpc_close_session,
            rpc::rpc_pool_status,
            rpc::rpc_send,
            rpc::rpc_pid,
            rpc::rpc_set_tier,
            windows::detach_session,
            windows::dock_session,
            windows::close_detached_session,
            windows::list_detached,
            windows::focus_detached,
            windows::set_tab_strip_rect,
            files::read_workspace_file,
            files::write_workspace_file,
            files::read_external_file,
            files::register_external_paths,
            files::reveal_in_file_manager,
            files::open_with_default_app,
            files::workspace_paths_exist,
            files::save_pasted_image,
            files::list_workspace_tree,
            files::list_workspace_tree_stream,
            git::git_changes,
            git::git_diff,
            git::git_log,
            git::git_repo_state,
            git::git_commit_files,
            git::git_commit_file_patch,
            sessions::list_sessions,
            sessions::delete_session,
            sessions::rename_session,
            trust::workspace_trust,
            trust::set_workspace_trust,
            models::probe_models,
            capabilities::read_capabilities,
            capabilities::save_provider,
            capabilities::save_model_config,
            capabilities::delete_provider,
            capabilities::test_provider,
            capabilities::set_skill_exposed,
            capabilities::set_extension_enabled,
            capabilities::save_mcp_server,
            capabilities::delete_mcp_server,
            capabilities::set_mcp_enabled,
            tools::set_tool_enabled,
            tools::read_runtime_tools,
            preview::preview_page,
            preview::probe_local_url,
            preview::probe_local_url_async
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app_handle, event| {
            // 視窗關掉要把 pi 子進程一起收掉，不然它會變孤兒繼續跑（還繼續燒模型）
            if matches!(
                event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                rpc::kill_child(app_handle);
            }
        });
}
