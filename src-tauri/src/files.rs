//! 右欄唯讀檔案檢視（ADR-0006）：只能讀「已綁定工作區」裡面的檔案。
//!
//! 路徑一律先 `canonicalize()` 再比對工作區前綴，擋 `..\..\` 與指向外面的 symlink；
//! 大檔截斷、二進位檔直接拒絕，不讓 webview 吃掉整包資料。

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;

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
}

/// 把使用者／agent 給的路徑解析成「工作區內的實際路徑」。
///
/// 相對路徑以工作區為基準；絕對路徑也必須落在工作區內。
pub fn resolve_in_workspace(workspace: &Path, path: &str) -> Result<PathBuf, String> {
    let raw = path.trim();
    if raw.is_empty() {
        return Err("路徑是空的".into());
    }
    let root = fs::canonicalize(workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    let candidate = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        root.join(raw)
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
    let metadata = fs::metadata(&target).map_err(|e| format!("讀不到檔案資訊：{e}"))?;
    if !metadata.is_file() {
        return Err("這不是檔案（資料夾不支援檢視）".into());
    }

    let mut buffer = Vec::new();
    File::open(&target)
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
        "[files] 讀 {} ({} bytes, truncated={truncated})",
        target.display(),
        metadata.len()
    );

    Ok(FileSlice {
        path: relative_display(&root, &target),
        workspace: root.to_string_lossy().into_owned(),
        text,
        size: metadata.len(),
        truncated,
        lines,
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
}
