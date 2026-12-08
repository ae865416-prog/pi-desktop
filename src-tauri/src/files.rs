//! 右欄唯讀檔案檢視（ADR-0006）：預設只能讀「已綁定工作區」裡面的檔案。
//!
//! 路徑一律先 `canonicalize()` 再比對工作區前綴，擋 `..\..\` 與指向外面的 symlink；
//! 大檔截斷、二進位檔直接拒絕，不讓 webview 吃掉整包資料。
//!
//! 例外是「外部檔案」：agent 這輪在 bash 裡讀過的依賴原始碼（`/c/Users/…` 那種）
//! 會出現在「最近的檔案」清單裡，那些也想點開看。這條路必須先 `register_external_paths`
//! 登記，`read_external_file` 只認得登記過的，而且一律唯讀、一樣過大小與二進位過濾。

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

/// 最多回這麼多內容（ADR-0006：> 2MB 先截斷並提示）
const MAX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSlice {
    /// 相對於工作區的路徑（畫面顯示用）
    pub path: String,
    /// 工作區的絕對路徑
    pub workspace: String,
    pub text: String,
    /// 檔案總大小（bytes）
    pub size: u64,
    /// 內容有沒有被截斷
    pub truncated: bool,
    pub lines: u64,
    /// 這個檔在工作區外面（前端標「外部」、不畫左邊目錄樹）
    pub external: bool,
}

/// 把 agent／工具給的路徑整理成 Windows 吃得懂的寫法。
///
/// Git Bash 的路徑是 `/c/Users/…`（MSYS 的磁碟機掛載點），`std::fs` 會把它當成
/// 「目前磁碟機根目錄下的 c 資料夾」，於是回一個 `os error 3`（找不到路徑）。
/// 這裡先換回 `C:\Users\…`，`/mnt/c/…`、`/cygdrive/c/…`（WSL／Cygwin）一起處理。
///
/// 只做人話層級的整理（去引號、換磁碟機寫法），**不碰 `..`** —— 有沒有逃出工作區
/// 仍然由 `canonicalize()` 判。
pub fn normalize_input(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == '`');
    let lower = trimmed.to_ascii_lowercase();
    // `/mnt/`、`/cygdrive/` 兩種別名先試，再退回單斜線
    let tail = lower
        .strip_prefix("/mnt/")
        .or_else(|| lower.strip_prefix("/cygdrive/"))
        .or_else(|| lower.strip_prefix('/'));
    let Some(tail) = tail else {
        return trimmed.to_string();
    };
    let offset = trimmed.len() - tail.len();
    let tail = &trimmed[offset..];
    let mut chars = tail.chars();
    let Some(drive) = chars.next() else {
        return trimmed.to_string();
    };
    if !drive.is_ascii_alphabetic() {
        return trimmed.to_string();
    }
    let after_drive = &tail[drive.len_utf8()..];
    let rest = if after_drive.is_empty() {
        ""
    } else if let Some(rest) = after_drive.strip_prefix('/') {
        rest
    } else {
        return trimmed.to_string();
    };
    format!(
        "{}:\\{}",
        drive.to_ascii_uppercase(),
        rest.replace('/', "\\")
    )
}

/// `fs::canonicalize` 在 Windows 會回 `\\?\C:\…`（verbatim 前綴）；
/// 這個字串貼給人看、或丟給 macOS／Linux 的 `open` 都很醜，顯示前先剝掉。
fn plain_path(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    match text.strip_prefix(r"\\?\") {
        Some(stripped) => stripped.to_string(),
        None => text,
    }
}

/// 這輪會話碰過的外部檔案（「最近的檔案」裡那些依賴原始碼）。
///
/// 只有登記過的路徑讀得到：前端拿 pi 的工具呼叫紀錄來登記，`read_external_file`
/// 只認得這張表 —— 所以能看的就是**這次會話真的碰過的檔**，不是整顆硬碟。
///
/// 這層是「防手滑」不是沙箱：同一個 webview 裡的程式碼當然可以直接呼叫登記命令。
#[derive(Default)]
pub struct ExternalAllowlist(Mutex<HashSet<String>>);

/// 比對用的鍵：Windows 不分大小寫，統一 `/` 分隔
fn path_key(path: &Path) -> String {
    let text = plain_path(path).replace('\\', "/");
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

impl ExternalAllowlist {
    fn allow(&self, target: &Path) {
        if let Ok(mut set) = self.0.lock() {
            set.insert(path_key(target));
        }
    }

    fn permits(&self, target: &Path) -> bool {
        self.0
            .lock()
            .map(|set| set.contains(&path_key(target)))
            .unwrap_or(false)
    }
}

/// 把使用者／agent 給的路徑解析成「工作區內的實際路徑」。
///
/// 相對路徑以工作區為基準；絕對路徑也必須落在工作區內。
pub fn resolve_in_workspace(workspace: &Path, path: &str) -> Result<PathBuf, String> {
    let raw = normalize_input(path);
    if raw.is_empty() {
        return Err("路徑是空的".into());
    }
    let root = fs::canonicalize(workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    let candidate = if Path::new(&raw).is_absolute() {
        PathBuf::from(&raw)
    } else {
        root.join(&raw)
    };
    let target = fs::canonicalize(&candidate).map_err(|e| format!("檔案不存在或讀不到：{e}"))?;
    if !target.starts_with(&root) {
        return Err(format!("超出工作區範圍，拒絕讀取：{raw}"));
    }
    Ok(target)
}

/// 相對工作區的顯示路徑（Windows 的 `\` 統一成 `/`）
fn relative_display(root: &Path, target: &Path) -> String {
    let rel = target.strip_prefix(root).unwrap_or(target);
    rel.components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// 從 bytes 頭切出合法的 UTF-8（不要切在中文字中間）
fn utf8_prefix(bytes: &[u8], max: usize) -> &str {
    let limit = bytes.len().min(max);
    let mut end = limit;
    while end > 0 && std::str::from_utf8(&bytes[..end]).is_err() {
        end -= 1;
    }
    std::str::from_utf8(&bytes[..end]).unwrap_or("")
}

#[tauri::command]
pub fn read_workspace_file(workspace: String, path: String) -> Result<FileSlice, String> {
    let root = fs::canonicalize(&workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    let target = resolve_in_workspace(&root, &path)?;
    let display = relative_display(&root, &target);
    read_slice(&target, &root, display, false)
}

/// 儲存結果：前端拿 `bytes` 更新「N 行 · 大小」 那行
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileWrite {
    pub path: String,
    pub bytes: u64,
}

/// 寫回工作區裡的檔案（右欄的編輯模式用）。
///
/// 跟讀檔走同一道門（`resolve_in_workspace`），所以 `..\..\` 和指向外面的 symlink
/// 一樣進不來；只寫已存在的檔（建新檔走 agent，不在這裡長），
/// 而且擋在 8 MB 以下 —— 超過就不是「順手改兩行」，用編輯器／agent 去做。
#[tauri::command]
pub fn write_workspace_file(
    workspace: String,
    path: String,
    text: String,
) -> Result<FileWrite, String> {
    const MAX_WRITE_BYTES: u64 = 8 * 1024 * 1024;
    let root = fs::canonicalize(&workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    let target = resolve_in_workspace(&root, &path)?;
    let meta = fs::metadata(&target).map_err(|e| format!("檔案不存在或讀不到：{e}"))?;
    if !meta.is_file() {
        return Err(format!("這不是一般檔案，不給儲存：{path}"));
    }
    if text.len() as u64 > MAX_WRITE_BYTES {
        return Err("內容超過 8 MB，不用在這裡存：交給 agent 或外面的編輯器".into());
    }
    fs::write(&target, text.as_bytes()).map_err(|e| format!("寫不進去：{e}"))?;
    Ok(FileWrite {
        path: relative_display(&root, &target),
        bytes: text.len() as u64,
    })
}

/// 讀一個「已登記」的外部檔案（唯讀、一樣過大小與二進位過濾）。
#[tauri::command]
pub fn read_external_file(
    allowlist: State<'_, ExternalAllowlist>,
    workspace: String,
    path: String,
) -> Result<FileSlice, String> {
    read_external(&allowlist, &workspace, &path)
}

fn read_external(
    allowlist: &ExternalAllowlist,
    workspace: &str,
    path: &str,
) -> Result<FileSlice, String> {
    let raw = normalize_input(path);
    if raw.is_empty() {
        return Err("路徑是空的".into());
    }
    let root = fs::canonicalize(workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    let candidate = if Path::new(&raw).is_absolute() {
        PathBuf::from(&raw)
    } else {
        root.join(&raw)
    };
    let target = fs::canonicalize(&candidate).map_err(|e| format!("檔案不存在或讀不到：{e}"))?;
    if target.starts_with(&root) {
        return Err("這個檔在工作區裡，走工作區那條路".into());
    }
    if !allowlist.permits(&target) {
        return Err("這個外部路徑不在本輪的操作紀錄裡，拒絕讀取".into());
    }
    let display = plain_path(&target);
    read_slice(&target, &root, display, true)
}

/// 系統動作（在檔案總管顯示、用預設程式開啟）的白名單驗證。
///
/// 以前這兩顆動作是前端直接叫 `tauri_plugin_opener`，再靠 capability 的
/// `opener:allow-open-path` scope `**` 放行 —— 等於沒擋：webview 裡任何程式碼
/// 都能命令系統去開硬碟上任何路徑。現在 scope 收掉，由這支命令自己驗：
/// 工作區內的走 `resolve_in_workspace`，外面的必須是這輪登記過的外部檔。
fn authorize_system_target(
    allowlist: &ExternalAllowlist,
    workspace: &str,
    path: &str,
) -> Result<PathBuf, String> {
    let root = fs::canonicalize(workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    if let Ok(target) = resolve_in_workspace(&root, path) {
        return Ok(target);
    }
    // 不在工作區內（或壓根不存在）：只認登記過的外部檔。
    let raw = normalize_input(path);
    let candidate = if Path::new(&raw).is_absolute() {
        PathBuf::from(&raw)
    } else {
        root.join(&raw)
    };
    match fs::canonicalize(&candidate) {
        Ok(target) if allowlist.permits(&target) => Ok(target),
        _ => Err(format!(
            "這個檔不在工作區裡、也不是本輪看過的外部檔：{path}"
        )),
    }
}

/// 在系統檔案總管／Finder 顯示這個檔（選取它，不是開它）
#[tauri::command]
pub fn reveal_in_file_manager(
    allowlist: State<'_, ExternalAllowlist>,
    workspace: String,
    path: String,
) -> Result<(), String> {
    let target = authorize_system_target(&allowlist, &workspace, &path)?;
    tauri_plugin_opener::reveal_item_in_dir(target).map_err(|e| format!("開不了檔案總管：{e}"))
}

/// 用系統預設應用程式開啟這個檔（外部檔一樣只認登記過的）
#[tauri::command]
pub fn open_with_default_app(
    allowlist: State<'_, ExternalAllowlist>,
    workspace: String,
    path: String,
) -> Result<(), String> {
    let target = authorize_system_target(&allowlist, &workspace, &path)?;
    let text = plain_path(&target);
    tauri_plugin_opener::open_path(text, None::<&str>).map_err(|e| format!("打不開這個檔：{e}"))
}

/// 登記一批外部路徑（「最近的檔案」清單用）。
///
/// 回傳跟輸入對齊的實際路徑：`None` ＝ 不存在／不是檔案（前端的 red badge 用），
/// `Some(路徑)` ＝ 可以讀、可以交給系統開啟的絕對路徑（已剝掉 `\\?\` 前綴）。
#[tauri::command]
pub fn register_external_paths(
    allowlist: State<'_, ExternalAllowlist>,
    workspace: String,
    paths: Vec<String>,
) -> Result<Vec<Option<String>>, String> {
    Ok(register_external(&allowlist, &workspace, &paths))
}

fn register_external(
    allowlist: &ExternalAllowlist,
    workspace: &str,
    paths: &[String],
) -> Vec<Option<String>> {
    // 工作區沒綁好也別整批失敗：那就只是「外部檔案都不給開」
    let root = fs::canonicalize(workspace).ok();
    paths
        .iter()
        .map(|raw| {
            let normalized = normalize_input(raw);
            // 相對路徑以工作區為基準（清單裡兩種都混得到）；沒綁工作區就只認絕對路徑
            let candidate = if Path::new(&normalized).is_absolute() {
                PathBuf::from(&normalized)
            } else {
                root.as_ref()?.join(&normalized)
            };
            let target = fs::canonicalize(&candidate).ok()?;
            if !target.is_file() {
                return None;
            }
            // 工作區裡的不需要登記（走 read_workspace_file），但路徑照樣還給前端
            let inside = root.as_ref().is_some_and(|root| target.starts_with(root));
            if !inside {
                allowlist.allow(&target);
            }
            Some(plain_path(&target))
        })
        .collect()
}

/// 兩種來源共用的讀檔本體：大小上限、二進位過濾都在這裡，不要各寫一份。
fn read_slice(
    target: &Path,
    root: &Path,
    display: String,
    external: bool,
) -> Result<FileSlice, String> {
    let metadata = fs::metadata(target).map_err(|e| format!("讀不到檔案資訊：{e}"))?;
    if !metadata.is_file() {
        return Err("這不是檔案（資料夾不支援檢視）".into());
    }

    let mut buffer = Vec::new();
    File::open(target)
        .map_err(|e| format!("開檔失敗：{e}"))?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| format!("讀檔失敗：{e}"))?;

    let truncated = buffer.len() as u64 > MAX_BYTES || metadata.len() > MAX_BYTES;
    if buffer.iter().take(8 * 1024).any(|byte| *byte == 0) {
        return Err("二進位檔不顯示".into());
    }
    let text = utf8_prefix(&buffer, MAX_BYTES as usize).to_string();
    let lines = text.lines().count() as u64;

    #[cfg(debug_assertions)]
    crate::logln!(
        "[files] 讀 {} ({} bytes, truncated={truncated}, external={external})",
        target.display(),
        metadata.len()
    );

    Ok(FileSlice {
        path: display,
        workspace: plain_path(root),
        text,
        size: metadata.len(),
        truncated,
        lines,
        external,
    })
}

/// 一批路徑「還在不在」：只回布林，不吐內容。
///
/// 為什麼不讓前端直接試讀：`read_workspace_file` 對不存在的檔是 Err，前端得比對
/// 錯誤字串才知道是「本輪刪掉了」還是「讀不到」；而 Windows 的 `os error 2` 又跟
/// 權限錯誤混在一起。這裡一次問完整批，語意不會歪，也不用為了「還在不在」讀 2MB。
#[tauri::command]
pub fn workspace_paths_exist(workspace: String, paths: Vec<String>) -> Result<Vec<bool>, String> {
    let root = fs::canonicalize(&workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    Ok(paths
        .iter()
        .map(|path| match resolve_in_workspace(&root, path) {
            Ok(target) => target.is_file(),
            Err(_) => false,
        })
        .collect())
}

/// base64 解碼（貼圖用）。
///
/// 為什麼自己寫：Tauri 的 IPC 走 JSON，`Vec<u8>` 會變成一串十進位數字（4 倍膨脹），
/// 貼一張 4K 截圖就卡住；而 `base64` crate 只是為了這 20 行，不值得多一顆相依。
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    fn sextet(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 3);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for byte in text.trim().bytes() {
        if byte == b'=' || byte.is_ascii_whitespace() {
            continue;
        }
        let Some(value) = sextet(byte) else {
            return Err("貼圖資料格式不對（base64 解析失敗）".into());
        };
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// 剪貼簿貼圖落地：`<workspace>/tmp/<name>`（沒有工作區就退系統暫存資料夾）。
///
/// 回傳實際寫入的絕對路徑（`\` 分隔），前端直接插進草稿當 `@路徑`。
/// 走這條而不是 `write_workspace_file`：那支只收文字，二進位過不去。
#[tauri::command]
pub fn save_pasted_image(workspace: String, name: String, base64: String) -> Result<String, String> {
    /// 貼圖上限（超過的請存檔再拖進來，別讓整個 IPC 卡死）
    const PASTE_MAX_BYTES: usize = 16 * 1024 * 1024;

    let bytes = base64_decode(&base64)?;
    if bytes.is_empty() {
        return Err("貼上的圖片是空的".into());
    }
    if bytes.len() > PASTE_MAX_BYTES {
        return Err(format!(
            "貼上的圖片 {} MB，太大了（上限 16 MB）",
            bytes.len() / 1024 / 1024
        ));
    }

    // 檔名只留最後一段：前端給什麼都別讓它跑出 tmp/
    let safe = Path::new(&name)
        .file_name()
        .map(|part| part.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    let file_name = if safe.trim().is_empty() {
        format!("paste-{stamp}.png")
    } else {
        safe
    };

    let trimmed = workspace.trim();
    let dir = if trimmed.is_empty() {
        std::env::temp_dir().join("pi-desktop-paste")
    } else {
        PathBuf::from(normalize_input(trimmed)).join("tmp")
    };
    fs::create_dir_all(&dir).map_err(|e| format!("開不了暫存資料夾 {}：{e}", dir.display()))?;
    let target = dir.join(&file_name);
    fs::write(&target, &bytes).map_err(|e| format!("寫不進 {}：{e}", target.display()))?;
    Ok(plain_path(&fs::canonicalize(&target).unwrap_or(target)))
}

/// 目錄樹最多回這麼多筆（超過就標 `truncated`，前端只顯示前 N 筆）
const TREE_MAX_ENTRIES: usize = 4000;
/// 最多往下幾層（忽略清單已經擋掉大坑，這只是保險）
const TREE_MAX_DEPTH: usize = 16;
/// 這些資料夾不進樹（看了也沒用，爬進去只會慢到爆）
const IGNORED_DIRS: [&str; 14] = [
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".svelte-kit",
    ".vite",
    ".tauri",
    ".next",
    ".nuxt",
    "__pycache__",
    ".venv",
    "venv",
    ".turbo",
];

/// 目錄樹的一筆（資料夾與檔案共用同一個形狀，前端看 `isDir`）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeEntry {
    /// 相對工作區、`/` 分隔（可以直接拿去 `read_workspace_file`）
    pub path: String,
    pub name: String,
    pub is_dir: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTree {
    pub workspace: String,
    /// 深度優先：資料夾在前、同層不分大小寫照名字排
    pub entries: Vec<TreeEntry>,
    /// 有沒有因為筆數上限被切掉
    pub truncated: bool,
}

/// 工作區的目錄樹（唯讀檔案總管用）。
///
/// 一次回整棵過濾過的樹 —— 前端要在本地端即時過濾檔名，分次懒載就搜不到還沒展開的目錄。
/// 快取在元件自己的 state 裡，開一個新的檔案分頁才會重新掃一次。
#[tauri::command]
pub fn list_workspace_tree(workspace: String) -> Result<WorkspaceTree, String> {
    let root = fs::canonicalize(&workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    let mut entries = Vec::new();
    let truncated = walk_tree(&root, &root, &mut entries, 0);
    Ok(WorkspaceTree {
        workspace: root.to_string_lossy().into_owned(),
        entries,
        truncated,
    })
}

/// 掃描進度（`briefing-tree-progress` 事件）：大 repo 第一次掃要一兩秒，
/// 前端靠這個顯示「掃到第幾筆」而不是乾等一個轉圈圈。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TreeProgress {
    /// 目前已累積的筆數
    scanned: usize,
    /// 剛掃到的那一筆（相對工作區）
    path: String,
    /// 掃完了沒有；收尾一定送一筆 `done: true`
    done: bool,
    /// 有沒有被筆數上限切掉（只在 `done` 那筆才有意義）
    truncated: bool,
}

/// 帶進度事件的目錄樹：每 50 筆丟一次 `briefing-tree-progress`。
///
/// 不管前端有沒有在聽、有沒有中途把分頁關掉，最後都會補一筆 `done`，
/// 所以不會出現卡在「掃描中」的殘影。
#[tauri::command]
pub fn list_workspace_tree_stream(
    app: AppHandle,
    workspace: String,
) -> Result<WorkspaceTree, String> {
    let root = fs::canonicalize(&workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    let mut entries = Vec::new();
    let truncated;
    {
        let mut last = 0usize;
        let mut report = |scanned: usize, path: &str| {
            if scanned.saturating_sub(last) < 50 {
                return;
            }
            last = scanned;
            let _ = app.emit(
                "briefing-tree-progress",
                TreeProgress {
                    scanned,
                    path: path.to_string(),
                    done: false,
                    truncated: false,
                },
            );
        };
        truncated = walk_tree_reporting(&root, &root, &mut entries, 0, &mut report);
    }
    let _ = app.emit(
        "briefing-tree-progress",
        TreeProgress {
            scanned: entries.len(),
            path: String::new(),
            done: true,
            truncated,
        },
    );
    Ok(WorkspaceTree {
        workspace: root.to_string_lossy().into_owned(),
        entries,
        truncated,
    })
}

/// 遞迴走一層：回傳「有沒有被上限切掉」
fn walk_tree(root: &Path, dir: &Path, out: &mut Vec<TreeEntry>, depth: usize) -> bool {
    walk_tree_reporting(root, dir, out, depth, &mut |_, _| {})
}

/// 帶進度回報的版本：每長出一筆就 `report(已掃筆數, 這筆的路徑)`。
/// 大 repo 第一次掃要一兩秒，前端靠這個顯示「掃到哪」而不是乾等。
fn walk_tree_reporting(
    root: &Path,
    dir: &Path,
    out: &mut Vec<TreeEntry>,
    depth: usize,
    report: &mut dyn FnMut(usize, &str),
) -> bool {
    if depth > TREE_MAX_DEPTH {
        return false;
    }
    let Ok(read) = fs::read_dir(dir) else {
        // 沒權限的資料夾直接跳過，不要讓整棵樹失敗
        return false;
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        // symlink 不看：繞圈、指向工作區外都是麻煩
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if IGNORED_DIRS
                .iter()
                .any(|ignored| name.eq_ignore_ascii_case(ignored))
            {
                continue;
            }
            dirs.push(path);
        } else if meta.is_file() {
            files.push(path);
        }
    }
    let by_name = |a: &PathBuf, b: &PathBuf| {
        let left = a
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let right = b
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        left.cmp(&right)
    };
    dirs.sort_by(by_name);
    files.sort_by(by_name);

    let mut truncated = false;
    for path in dirs {
        if out.len() >= TREE_MAX_ENTRIES {
            return true;
        }
        let entry = TreeEntry {
            path: relative_display(root, &path),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            is_dir: true,
        };
        report(out.len() + 1, &entry.path);
        out.push(entry);
        truncated |= walk_tree_reporting(root, &path, out, depth + 1, report);
    }
    for path in files {
        if out.len() >= TREE_MAX_ENTRIES {
            return true;
        }
        let entry = TreeEntry {
            path: relative_display(root, &path),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            is_dir: false,
        };
        report(out.len() + 1, &entry.path);
        out.push(entry);
    }
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempWorkspace {
        dir: PathBuf,
    }

    impl TempWorkspace {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("pi-desktop-files-{}-{tag}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("src")).expect("建立測試工作區");
            fs::write(dir.join("src/main.ts"), "export const a = 1;\n").expect("寫測試檔");
            Self { dir }
        }

        fn path(&self) -> &Path {
            &self.dir
        }
    }

    impl Drop for TempWorkspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn reads_a_file_inside_the_workspace() {
        let temp = TempWorkspace::new("inside");
        let slice = read_workspace_file(
            temp.path().to_string_lossy().into_owned(),
            "src/main.ts".into(),
        )
        .expect("應該讀得到");
        assert_eq!(slice.path, "src/main.ts");
        assert_eq!(slice.text, "export const a = 1;\n");
        assert_eq!(slice.lines, 1);
        assert!(!slice.truncated);
    }

    #[test]
    fn tree_skips_ignored_dirs_and_sorts_folders_first() {
        let temp = TempWorkspace::new("tree");
        fs::create_dir_all(temp.path().join("node_modules/pkg")).expect("建 node_modules");
        fs::write(temp.path().join("node_modules/pkg/index.js"), "x").expect("寫 node_modules");
        fs::create_dir_all(temp.path().join(".git")).expect("建 .git");
        fs::write(temp.path().join("README.md"), "hi").expect("寫 README");

        let tree =
            list_workspace_tree(temp.path().to_string_lossy().into_owned()).expect("應該掃得到");
        let paths: Vec<&str> = tree.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, vec!["src", "src/main.ts", "README.md"], "{paths:?}");
        assert!(tree.entries[0].is_dir);
        assert_eq!(tree.entries[0].name, "src");
        assert!(!tree.truncated);
    }

    #[test]
    fn paths_exist_reports_missing_files_as_false() {
        let temp = TempWorkspace::new("exists");
        let root = temp.path().to_string_lossy().into_owned();
        let flags = workspace_paths_exist(
            root,
            vec![
                "src/main.ts".into(),
                "src/gone.ts".into(),
                "../outside.txt".into(),
            ],
        )
        .expect("應該要問得到");
        assert_eq!(flags, vec![true, false, false]);
    }

    #[test]
    fn absolute_path_inside_the_workspace_is_allowed() {
        let temp = TempWorkspace::new("absolute");
        let absolute = temp.path().join("src/main.ts");
        let slice = read_workspace_file(
            temp.path().to_string_lossy().into_owned(),
            absolute.to_string_lossy().into_owned(),
        )
        .expect("工作區內的絕對路徑應該放行");
        assert_eq!(slice.path, "src/main.ts");
    }

    #[test]
    fn system_target_needs_workspace_or_registration() {
        let temp = TempWorkspace::new("system-target");
        let root = temp.path().to_string_lossy().into_owned();
        let allowlist = ExternalAllowlist::default();

        // 工作區內：直接放行
        let inside =
            authorize_system_target(&allowlist, &root, "src/main.ts").expect("工作區內要放行");
        assert!(inside.ends_with("main.ts"), "{inside:?}");

        // 工作區外、沒登記：擋
        let outside = temp.path().parent().unwrap().join("pi-desktop-system.ts");
        fs::write(&outside, "x").expect("寫外面檔");
        let outside_text = outside.to_string_lossy().into_owned();
        let error = authorize_system_target(&allowlist, &root, &outside_text)
            .expect_err("沒登記的外部檔要擋");
        assert!(error.contains("也不是本輪看過的外部檔"), "{error}");

        // 登記後就放得過
        register_external(&allowlist, &root, std::slice::from_ref(&outside_text));
        let allowed =
            authorize_system_target(&allowlist, &root, &outside_text).expect("登記後放行");
        assert_eq!(path_key(&allowed), path_key(&outside));
        let _ = fs::remove_file(&outside);
    }

    #[test]
    fn rejects_paths_that_escape_the_workspace() {
        let temp = TempWorkspace::new("escape");
        let root = temp.path().to_string_lossy().into_owned();
        let error = read_workspace_file(root.clone(), "src/../../outside.txt".into())
            .expect_err("往上跳要擋");
        assert!(
            error.contains("不存在") || error.contains("超出工作區"),
            "{error}"
        );

        // 真的存在的檔也不行：工作區外面就是外面
        let outside = temp.path().parent().unwrap().join("pi-desktop-outside.txt");
        fs::write(&outside, "secret").expect("寫外面檔");
        let error = read_workspace_file(root, outside.to_string_lossy().into_owned())
            .expect_err("工作區外的絕對路徑要擋");
        assert!(error.contains("超出工作區"), "{error}");
        let _ = fs::remove_file(&outside);
    }

    #[test]
    fn directory_is_not_viewable() {
        let temp = TempWorkspace::new("dir");
        let error = read_workspace_file(temp.path().to_string_lossy().into_owned(), "src".into())
            .expect_err("資料夾不給看");
        assert!(error.contains("不是檔案"), "{error}");
    }

    #[test]
    fn msys_paths_become_windows_paths() {
        // Git Bash：`/c/Users/…`；WSL：`/mnt/c/…`；Cygwin：`/cygdrive/c/…`
        assert_eq!(normalize_input("/c/Users/icy/x.ts"), r"C:\Users\icy\x.ts");
        assert_eq!(
            normalize_input("/mnt/c/Users/icy/x.ts"),
            r"C:\Users\icy\x.ts"
        );
        assert_eq!(
            normalize_input("/cygdrive/d/Deepseek Projects/a.md"),
            r"D:\Deepseek Projects\a.md"
        );
        assert_eq!(normalize_input("  \"/c/Users/a b\"  "), r"C:\Users\a b");
        // 不是磁碟機掛載點的一律原樣還回去（`/code/x` 的 `/c` 只是開頭剛好一樣）
        assert_eq!(normalize_input("/code/x"), "/code/x");
        assert_eq!(normalize_input("src/main.ts"), "src/main.ts");
        assert_eq!(normalize_input(r"C:\Users\icy\x.ts"), r"C:\Users\icy\x.ts");
    }

    #[test]
    fn external_file_is_readable_only_after_registering() {
        let temp = TempWorkspace::new("external");
        let root = temp.path().to_string_lossy().into_owned();
        let outside = temp.path().parent().unwrap().join("pi-desktop-external.ts");
        fs::write(&outside, "export const outside = 1;\n").expect("寫外部檔");
        let outside_text = outside.to_string_lossy().into_owned();
        let allowlist = ExternalAllowlist::default();

        let denied =
            read_external(&allowlist, &root, &outside_text).expect_err("沒登記過的外部檔要擋");
        assert!(denied.contains("操作紀錄"), "{denied}");

        let resolved = register_external(&allowlist, &root, std::slice::from_ref(&outside_text));
        assert_eq!(resolved.len(), 1);
        let resolved = resolved[0].clone().expect("登記後要回實際路徑");
        assert!(!resolved.contains(r"\\?\"), "{resolved}");

        let slice = read_external(&allowlist, &root, &resolved).expect("登記後讀得到");
        assert!(slice.external);
        assert_eq!(slice.text, "export const outside = 1;\n");
        assert_eq!(slice.path, resolved);
        let _ = fs::remove_file(&outside);
    }

    #[test]
    fn registering_also_reports_missing_and_inside_paths() {
        let temp = TempWorkspace::new("register");
        let root = temp.path().to_string_lossy().into_owned();
        let allowlist = ExternalAllowlist::default();
        let flags = register_external(
            &allowlist,
            &root,
            &[
                "src/main.ts".to_string(),
                "/c/definitely/not/here.ts".to_string(),
            ],
        );
        // 工作區內的照樣回路徑（右鍵動作要用），不存在的回 None
        assert!(flags[0].as_deref().is_some_and(|p| p.ends_with("main.ts")));
        assert_eq!(flags[1], None);
    }

    #[test]
    fn external_inside_the_workspace_is_refused() {
        let temp = TempWorkspace::new("external-inside");
        let root = temp.path().to_string_lossy().into_owned();
        let allowlist = ExternalAllowlist::default();
        register_external(&allowlist, &root, &["src/main.ts".to_string()]);
        let error =
            read_external(&allowlist, &root, "src/main.ts").expect_err("工作區內的不走這條");
        assert!(error.contains("工作區裡"), "{error}");
    }

    #[test]
    fn utf8_prefix_never_cuts_a_character_in_half() {
        let text = "貓貓貓"; // 每字 3 bytes
        let bytes = text.as_bytes();
        assert_eq!(utf8_prefix(bytes, 4), "貓"); // 4 bytes 落在第二個字中間
        assert_eq!(utf8_prefix(bytes, 9), "貓貓貓");
        assert_eq!(utf8_prefix(bytes, 0), "");
    }

    #[test]
    fn binary_file_is_refused() {
        let temp = TempWorkspace::new("binary");
        fs::write(temp.path().join("logo.bin"), [0u8, 1, 2, 3]).expect("寫二進位檔");
        let error = read_workspace_file(
            temp.path().to_string_lossy().into_owned(),
            "logo.bin".into(),
        )
        .expect_err("二進位檔要擋");
        assert!(error.contains("二進位"), "{error}");
    }

    #[test]
    fn pasted_image_lands_in_workspace_tmp() {
        let temp = TempWorkspace::new("paste");
        // "PNG" 的 base64；結尾的 `=` padding 要能吃
        let path = save_pasted_image(
            temp.path().to_string_lossy().into_owned(),
            "paste-1.png".into(),
            "UE5H".into(),
        )
        .expect("應該寫得進去");
        assert!(path.ends_with(r"tmp\paste-1.png"), "{path}");
        assert_eq!(fs::read(&path).expect("讀回貼圖"), b"PNG");
    }

    #[test]
    fn pasted_image_name_cannot_escape_tmp() {
        let temp = TempWorkspace::new("paste-escape");
        let path = save_pasted_image(
            temp.path().to_string_lossy().into_owned(),
            r"..\..\evil.png".into(),
            "UE5H".into(),
        )
        .expect("應該還是寫得進去");
        assert!(path.ends_with(r"tmp\evil.png"), "{path}");
    }

    #[test]
    fn base64_decode_rejects_garbage_and_handles_padding() {
        assert_eq!(base64_decode("UE5H").expect("PNG"), b"PNG");
        assert_eq!(base64_decode("UEk=").expect("PI"), b"PI");
        assert!(base64_decode("***").is_err());
    }
}
