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
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![ping])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
