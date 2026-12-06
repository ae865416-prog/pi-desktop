//! 左欄「變更」清單 + 右欄 diff（ADR-0006 的延伸）：把 agent 改過的檔案直接列出來，
//! 點一下就看 unified patch，不用等 agent 自己貼。
//!
//! 只讀、只動工作區：path 一律先過 `files::resolve_in_workspace` 的閘門，
//! 而且指令全部帶 `--no-optional-locks`（不要因為 background gc 卡住 UI）。

use std::path::Path;
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::files::resolve_in_workspace;

/// 工作區不是 git repo 時的固定錯誤字串，前端靠它決定顯示「不是 git 工作區」
pub const NOT_A_REPO: &str = "NOT_A_GIT_REPO";

/// 新增檔案要自己組 patch，內容太大就截斷（避免 webview 吃整包）
const MAX_UNTRACKED_LINES: usize = 3000;

#[derive(Debug, Clone, Serialize)]
pub struct ChangeEntry {
    /// 相對工作區、`/` 分隔
    pub path: String,
    /// porcelain 的兩碼（`M `、` M`、`??`、`A `…）
    pub code: String,
    /// 有沒有進 index
    pub staged: bool,
}

fn run_git(workspace: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("--no-optional-locks")
        // 只讀操作：不要因為「資料夾 owner 不是目前使用者」被 safe.directory 擋住而
        // 讓整個變更清單變空（這種情況 git 會回 dubious ownership）
        .arg("-c")
        .arg("safe.directory=*")
        .arg("-C")
        .arg(workspace);
    cmd.args(args);
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    // GUI 程式不要彈出黑色主控台視窗
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("跑不動 git（找不到 git？）：{e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "git 指令失敗".to_string()
        } else {
            stderr
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// 是不是 git 工作區。
///
/// 「不是 repo」回 `Ok(false)`；git 自己跑不起來（沒裝、路徑怪）回 `Err`，
/// 讓前端看到真正的原因 —— 不要默默回空清單假裝乾淨。
fn is_repo(workspace: &Path) -> Result<bool, String> {
    match run_git(workspace, &["rev-parse", "--is-inside-work-tree"]) {
        Ok(out) => Ok(out.trim() == "true"),
        Err(err) => {
            let lower = err.to_lowercase();
            if lower.contains("not a git repository") || lower.contains("not a git repo") {
                Ok(false)
            } else {
                Err(err)
            }
        }
    }
}

/// 工作區目前的變更清單（`git status --porcelain -uall`）。
#[tauri::command]
pub fn git_changes(workspace: String) -> Result<Vec<ChangeEntry>, String> {
    let root = Path::new(&workspace);
    if !root.is_dir() {
        return Err(format!("工作區不是資料夾：{workspace}"));
    }
    if !is_repo(root)? {
        return Err(NOT_A_REPO.to_string());
    }
    let out = run_git(root, &["status", "--porcelain=v1", "-uall", "--no-renames"])?;
    let mut entries = Vec::new();
    for line in out.lines() {
        if line.len() < 4 {
            continue;
        }
        let code = line.get(0..2).unwrap_or("??").to_string();
        let path = line.get(3..).unwrap_or("").trim().to_string();
        if path.is_empty() {
            continue;
        }
        let staged = !code.starts_with(' ') && !code.starts_with('?');
        entries.push(ChangeEntry {
            path,
            code: code.trim().to_string(),
            staged,
        });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

/// 某個檔案的 unified patch（右欄 diff 直接吃這份）。
#[tauri::command]
pub fn git_diff(workspace: String, path: String) -> Result<String, String> {
    let root = Path::new(&workspace);
    if !root.is_dir() {
        return Err(format!("工作區不是資料夾：{workspace}"));
    }
    if !is_repo(root)? {
        return Err(NOT_A_REPO.to_string());
    }
    // 先過工作區閘門（擋 `..` / 絕對路徑逃逸），再轉回相對路徑給 git
    let target = resolve_in_workspace(root, &path)?;
    // Windows 上 canonicalize 會回 `\\?\C:\...`，跟原始 root 不同型，兩邊都正規化再比
    let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let relative = target
        .strip_prefix(&canonical_root)
        .map_err(|_| format!("路徑不在工作區內：{path}"))?
        .to_string_lossy()
        .replace('\\', "/");

    let tracked = run_git(root, &["ls-files", "--error-unmatch", "--", &relative]).is_ok();
    if tracked {
        let patch = run_git(
            root,
            &[
                "-c",
                "core.quotepath=false",
                "diff",
                "HEAD",
                "--no-color",
                "--",
                &relative,
            ],
        )?;
        if !patch.trim().is_empty() {
            return Ok(patch);
        }
        return Ok(String::new());
    }

    // 沒被追蹤的新檔：git 不會給 patch，這裡自己組一份（整份都是新增行）
    let text = std::fs::read_to_string(&target).map_err(|e| format!("讀不到檔案：{e}"))?;
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let total = lines.len();
    let shown = total.min(MAX_UNTRACKED_LINES);
    let mut patch = format!("--- /dev/null\n+++ b/{relative}\n@@ -0,0 +1,{shown} @@\n");
    for line in lines.iter().take(shown) {
        patch.push('+');
        patch.push_str(&line.replace('\r', ""));
        patch.push('\n');
    }
    if shown < total {
        patch.push_str(&format!(
            "\\ 還有 {} 行沒顯示（新檔太大，只渲染前 {MAX_UNTRACKED_LINES} 行）\n",
            total - shown
        ));
    }
    Ok(patch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_on_non_repo_is_flagged() {
        let dir = std::env::temp_dir().join("pi-desktop-git-test");
        let _ = std::fs::create_dir_all(&dir);
        let result = git_changes(dir.to_string_lossy().into_owned());
        // 這裡只驗證「不是 repo 會被標成固定字串」，不驗證 git 有沒有裝
        if let Err(err) = result {
            assert!(
                err == NOT_A_REPO || err.starts_with("跑不動 git"),
                "unexpected error: {err}"
            );
        }
    }

    /// 建一個真的 repo：改一個已追蹤檔 + 新增一個未追蹤檔，
    /// 驗證清單、已追蹤 diff、新檔自組 patch 三件事。
    #[test]
    fn changes_and_diff_on_temp_repo() {
        let dir = std::env::temp_dir().join(format!("pi-desktop-git-repo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().into_owned();

        let setup = |args: &[&str]| {
            let status = Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(args)
                .status()
                .expect("git 應該要有裝");
            assert!(status.success(), "git {args:?} failed");
        };
        setup(&["init", "-q"]);
        setup(&["config", "user.email", "t@example.com"]);
        setup(&["config", "user.name", "t"]);
        std::fs::write(dir.join("tracked.txt"), "one\n").unwrap();
        setup(&["add", "tracked.txt"]);
        setup(&["commit", "-qm", "init"]);

        std::fs::write(dir.join("tracked.txt"), "one\ntwo\n").unwrap();
        std::fs::write(dir.join("fresh.txt"), "hello\nworld\n").unwrap();

        let changes = git_changes(root.clone()).expect("清單應該抓得到");
        assert_eq!(changes.len(), 2, "got {changes:?}");
        let tracked = changes.iter().find(|c| c.path == "tracked.txt").unwrap();
        assert_eq!(tracked.code, "M");
        assert!(!tracked.staged, "工作區改動不該算 staged");
        let fresh = changes.iter().find(|c| c.path == "fresh.txt").unwrap();
        assert_eq!(fresh.code, "??");

        let patch = git_diff(root.clone(), "tracked.txt".into()).unwrap();
        assert!(patch.contains("+two"), "patch 該有新增行：{patch}");
        assert!(patch.contains("--- a/tracked.txt"), "{patch}");

        let fresh_patch = git_diff(root.clone(), "fresh.txt".into()).unwrap();
        assert!(fresh_patch.contains("@@ -0,0 +1,2 @@"), "{fresh_patch}");
        assert!(fresh_patch.contains("+hello"), "{fresh_patch}");

        // 路徑逃出工作區要被擋掉
        assert!(git_diff(root, "../escape.txt".into()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
