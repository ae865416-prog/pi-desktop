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

/// 路徑的「小寫、`/` 分隔、去掉 `\\?\` 前綴」版本，只拿來比對用。
fn lowered_root(root: &Path) -> String {
    let text = root.to_string_lossy().replace('\\', "/");
    text.strip_prefix("//?/").unwrap_or(&text).to_lowercase()
}

/// 把使用者給的路徑化成「相對工作區、`/` 分隔」的**字面**路徑（不碰磁碟）。
///
/// `resolve_in_workspace` 靠 `canonicalize` 擋逃逸，但檔案被刪掉時 canonicalize 一定失敗，
/// 而「刪掉的那份 patch」正是我們最想拿的。這裡純字串處理：吃 `.`、拒 `..` 爬出工作區、
/// 磁碟機代號忽略大小寫。權限把關留給呼叫端（`ls-files --error-unmatch`）。
fn lexical_relative(root: &Path, path: &str) -> Result<String, String> {
    let raw = path.trim().replace('\\', "/");
    if raw.is_empty() {
        return Err("路徑是空的".into());
    }
    let is_absolute = raw.starts_with('/') || raw.get(1..2) == Some(":");
    let rest = if is_absolute {
        // Windows 的 canonicalize 會多一層 `\\?\`（轉成 `/` 後是 `//?/`），要先鈍掉
        let lower_raw = raw.to_lowercase();
        let strip = |root: &Path| -> Option<String> {
            let text = root.to_string_lossy().replace('\\', "/");
            let text = text.strip_prefix("//?/").unwrap_or(&text).to_string();
            let prefix = format!("{}/", text.to_lowercase());
            // 大小寫只可能差在磁碟機代號（ASCII），byte 長度不會跑掉
            lower_raw
                .strip_prefix(&prefix)
                .map(|_| raw[prefix.len()..].to_string())
        };
        match strip(root)
            .or_else(|| strip(&root.canonicalize().unwrap_or_else(|_| root.to_path_buf())))
        {
            Some(rest) => rest,
            None if lower_raw == lowered_root(root) => {
                return Err("這是工作區本身，不是檔案".into())
            }
            None => return Err(format!("超出工作區範圍，拒絕讀取：{path}")),
        }
    } else {
        raw
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(format!("超出工作區範圍，拒絕讀取：{path}"));
                }
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Err("路徑是空的".into());
    }
    Ok(parts.join("/"))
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
    // 檔案已經被刪掉時 canonicalize 一定失敗 —— 但 git 還能給「刪掉的那份 patch」，
    // 所以退回字面比對，再由下面的 `ls-files` 確認它本來就是 git 追蹤的檔。
    let (relative, on_disk) = match resolve_in_workspace(root, &path) {
        Ok(target) => {
            // Windows 上 canonicalize 會回 `\\?\C:\...`，跟原始 root 不同型，兩邊都正規化再比
            let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
            let relative = target
                .strip_prefix(&canonical_root)
                .map_err(|_| format!("路徑不在工作區內：{path}"))?
                .to_string_lossy()
                .replace('\\', "/");
            (relative, true)
        }
        Err(error) => match lexical_relative(root, &path) {
            Ok(relative) => (relative, false),
            // 連字面上都不在工作區：原本那個錯誤才有意義
            Err(_) => return Err(error),
        },
    };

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
    if !on_disk {
        // 沒被追蹤、磁碟上也沒有 → 本輪新建又刪掉，對交付來說是零淨變更
        return Ok(String::new());
    }
    let target = resolve_in_workspace(root, &path)?;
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

// ── Git 分頁（ADR-0010）：提交圖、提交詳情、repo 狀態 ─────────────────────

/// 一次 `git log` 的收穫（前端畫提交圖＋詳情面板用）
#[derive(Debug, Clone, Serialize)]
pub struct CommitEntry {
    pub hash: String,
    pub short: String,
    /// 父提交（第一筆是主要父）；畫分支線靠它
    pub parents: Vec<String>,
    pub subject: String,
    pub author: String,
    /// ISO 8601（`2026-12-06T12:34:56+08:00`），前端自己轉「5 小時前」
    pub time: String,
    /// Unix 秒
    pub timestamp: i64,
    /// `main`／`origin/main`／`tag: v1.0.0`（`HEAD -> ` 前綴已經拆掉）
    pub refs: Vec<String>,
}

/// 工作區的 git 狀態（髒不髒、有沒有 upstream、ahead／behind 各幾筆）
#[derive(Debug, Clone, Serialize)]
pub struct RepoState {
    pub branch: Option<String>,
    pub upstream: Option<String>,
    /// 沒有 upstream 就是 `None`（不要顯示「0 筆還沒 push」騙人）
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    /// 未提交的檔案數
    pub dirty: u32,
    /// 還沒綁 remote／detached HEAD
    pub detached: bool,
}

/// 某一筆 commit 動到的檔案
#[derive(Debug, Clone, Serialize)]
pub struct CommitFile {
    /// `M`／`A`／`D`／`R`／`C`／`T`
    pub status: String,
    pub path: String,
}

/// hash 只收十六進位（不要讓奇怪的東西變成 git 的參數）
fn check_hash(hash: &str) -> Result<String, String> {
    let trimmed = hash.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("不是有效的 commit hash：{hash}"));
    }
    Ok(trimmed.to_string())
}

/// commit 裡的檔案可能已經被刪了（`resolve_in_workspace` 會 canonicalize 失敗），
/// 所以這裡只做字面上的相對路徑檢查，不碰檔案系統。
fn check_rel_path(path: &str) -> Result<String, String> {
    let normalized = path.trim().replace('\\', "/");
    if normalized.is_empty() {
        return Err("路徑是空的".into());
    }
    if normalized.starts_with('/') || normalized.contains(':') {
        return Err(format!("只接受工作區內的相對路徑：{path}"));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in normalized.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(format!("路徑不能跳出工作區：{path}")),
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Err(format!("路徑是空的：{path}"));
    }
    Ok(parts.join("/"))
}

/// 準備好一個 git 工作區（資料夾存在、是 repo），回傳根目錄
fn require_repo(workspace: &str) -> Result<&Path, String> {
    let root = Path::new(workspace);
    if !root.is_dir() {
        return Err(format!("工作區不是資料夾：{workspace}"));
    }
    if !is_repo(root)? {
        return Err(NOT_A_REPO.to_string());
    }
    Ok(root)
}

/// 提交圖用：最近 N 筆 commit（`git log`，不含 graph 字元，線由前端自己畫）。
///
/// 空 repo（還沒有任何 commit）回空清單，不當錯誤。
#[tauri::command]
pub fn git_log(workspace: String, limit: Option<u32>) -> Result<Vec<CommitEntry>, String> {
    let root = require_repo(&workspace)?;
    let count = limit.unwrap_or(50).clamp(1, 500).to_string();
    let out = match run_git(
        root,
        &[
            "-c",
            "core.quotepath=false",
            "log",
            "-n",
            &count,
            "--date=iso-strict",
            // 欄位分隔 0x1f、記錄分隔 0x1e：commit message 裡不會出現這兩個字元
            "--pretty=format:%H%x1f%h%x1f%P%x1f%an%x1f%at%x1f%ad%x1f%D%x1f%s%x1e",
        ],
    ) {
        Ok(out) => out,
        Err(err) => {
            if err.to_lowercase().contains("does not have any commits") {
                return Ok(Vec::new());
            }
            return Err(err);
        }
    };

    let mut commits = Vec::new();
    for record in out.split('\u{1e}') {
        let record = record.trim_matches('\n');
        if record.is_empty() {
            continue;
        }
        let mut fields = record.split('\u{1f}');
        let hash = fields.next().unwrap_or("").to_string();
        if hash.is_empty() {
            continue;
        }
        let short = fields.next().unwrap_or("").to_string();
        let parents = fields
            .next()
            .unwrap_or("")
            .split_whitespace()
            .map(|value| value.to_string())
            .collect::<Vec<_>>();
        let author = fields.next().unwrap_or("").to_string();
        let timestamp = fields.next().unwrap_or("0").parse::<i64>().unwrap_or(0);
        let time = fields.next().unwrap_or("").to_string();
        let refs = fields
            .next()
            .unwrap_or("")
            .split(", ")
            .filter(|value| !value.is_empty())
            // `HEAD -> main` 只留分支名（HEAD 由第一筆自己知道）
            .map(|value| value.trim_start_matches("HEAD -> ").to_string())
            .collect::<Vec<_>>();
        let subject = fields.next().unwrap_or("").to_string();

        commits.push(CommitEntry {
            hash,
            short,
            parents,
            subject,
            author,
            time,
            timestamp,
            refs,
        });
    }
    Ok(commits)
}

/// 工作區狀態：分支、upstream、ahead／behind、髒不髒。
///
/// `git status -sb` 第一行就寫了 `## main...origin/main [ahead 2, behind 1]`，
/// 比另外跑兩次 `rev-list --count` 省事也不會兩次之間狀態不一致。
#[tauri::command]
pub fn git_repo_state(workspace: String) -> Result<RepoState, String> {
    let root = require_repo(&workspace)?;
    let out = run_git(root, &["status", "--porcelain=v1", "-uall", "-b"])?;
    let mut state = RepoState {
        branch: None,
        upstream: None,
        ahead: None,
        behind: None,
        dirty: 0,
        detached: false,
    };
    for (index, line) in out.lines().enumerate() {
        if index == 0 && line.starts_with("## ") {
            let header = line.trim_start_matches("## ");
            // 空 repo 的新分支長這樣：`No commits yet on main`
            let header = header.strip_prefix("No commits yet on ").unwrap_or(header);
            let (head, tracking) = match header.split_once(" [") {
                Some((head, rest)) => (head, Some(rest.trim_end_matches(']'))),
                None => (header, None),
            };
            if head.starts_with("HEAD (no branch)") {
                state.detached = true;
            } else if let Some((branch, upstream)) = head.split_once("...") {
                state.branch = Some(branch.trim().to_string());
                state.upstream = Some(upstream.trim().to_string());
            } else if !head.trim().is_empty() {
                state.branch = Some(head.trim().to_string());
            }
            if let Some(tracking) = tracking {
                let mut ahead = 0u32;
                let mut behind = 0u32;
                for part in tracking.split(',') {
                    let part = part.trim();
                    if let Some(value) = part.strip_prefix("ahead ") {
                        ahead = value.trim().parse().unwrap_or(0);
                    } else if let Some(value) = part.strip_prefix("behind ") {
                        behind = value.trim().parse().unwrap_or(0);
                    }
                }
                state.ahead = Some(ahead);
                state.behind = Some(behind);
            } else if state.upstream.is_some() {
                state.ahead = Some(0);
                state.behind = Some(0);
            }
            continue;
        }
        if !line.trim().is_empty() {
            state.dirty += 1;
        }
    }
    Ok(state)
}

/// 某一筆 commit 動到的檔案（`git show --name-status`，含 rename 的 `R100 old -> new`）。
#[tauri::command]
pub fn git_commit_files(workspace: String, hash: String) -> Result<Vec<CommitFile>, String> {
    let root = require_repo(&workspace)?;
    let hash = check_hash(&hash)?;
    let out = run_git(
        root,
        &[
            "-c",
            "core.quotepath=false",
            "show",
            "--name-status",
            "--format=",
            "--no-color",
            "-M",
            &hash,
        ],
    )?;
    let mut files = Vec::new();
    for line in out.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 2 {
            continue;
        }
        let status = parts[0].trim().chars().next().unwrap_or('M').to_string();
        // rename／copy：`R100\told\tnew`，我們要新的那份
        let path = parts.last().copied().unwrap_or("").trim();
        if path.is_empty() {
            continue;
        }
        files.push(CommitFile {
            status,
            path: path.to_string(),
        });
    }
    Ok(files)
}

/// 某一筆 commit 裡某個檔案的 patch（右欄 diff 直接吃這份，跟工作區無關）。
#[tauri::command]
pub fn git_commit_file_patch(
    workspace: String,
    hash: String,
    path: String,
) -> Result<String, String> {
    let root = require_repo(&workspace)?;
    let hash = check_hash(&hash)?;
    let relative = check_rel_path(&path)?;
    let out = run_git(
        root,
        &[
            "-c",
            "core.quotepath=false",
            "show",
            "--format=",
            "--no-color",
            &hash,
            "--",
            &relative,
        ],
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 刪掉的追蹤檔也要拿得到 patch；本輪新建又刪掉（沒追蹤）→ 空字串。
    #[test]
    fn deleted_files_get_a_patch_or_nothing() {
        let dir = std::env::temp_dir().join(format!("pi-desktop-git-del-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().into_owned();
        let setup = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .arg("-C")
                    .arg(&dir)
                    .args(args)
                    .status()
                    .expect("git 應該要有裝")
                    .success(),
                "git {args:?} failed"
            );
        };
        setup(&["init", "-q"]);
        setup(&["config", "user.email", "t@example.com"]);
        setup(&["config", "user.name", "t"]);
        std::fs::write(dir.join("gone.txt"), "one\ntwo\n").unwrap();
        setup(&["add", "gone.txt"]);
        setup(&["commit", "-qm", "init"]);
        std::fs::remove_file(dir.join("gone.txt")).unwrap();

        // canonicalize 對刪掉的檔一定失敗，這裡要還能拿到「刪掉的那份 patch」
        let patch = git_diff(root.clone(), "gone.txt".into()).expect("刪掉的檔也要拿得到 patch");
        assert!(patch.contains("-one"), "patch 應該要是刪除：{patch}");

        // 沒被追蹤、磁碟上也沒有 → 本輪新建又刪掉，沒有淨變更
        assert_eq!(
            git_diff(root, "never-tracked.txt".into()).unwrap(),
            "",
            "沒追蹤又不在磁碟上 → 沒有 patch"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lexical_relative_normalizes_and_rejects_escapes() {
        let root = std::env::temp_dir().join("pi-desktop-lex");
        let _ = std::fs::create_dir_all(&root);
        assert_eq!(
            lexical_relative(&root, "./src/main.ts").unwrap(),
            "src/main.ts"
        );
        assert_eq!(
            lexical_relative(&root, "src\\main.ts").unwrap(),
            "src/main.ts"
        );
        assert!(lexical_relative(&root, "../escape.txt").is_err());
        assert!(lexical_relative(&root, "").is_err());
        let inside = format!("{}\\src\\a.ts", root.to_string_lossy());
        assert_eq!(lexical_relative(&root, &inside).unwrap(), "src/a.ts");
        let _ = std::fs::remove_dir_all(&root);
    }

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

    /// Git 分頁要的三件事：提交清單、某筆 commit 動了哪些檔、那筆 commit 裡某檔的 patch
    #[test]
    fn log_commit_files_and_patch_on_temp_repo() {
        let dir = std::env::temp_dir().join(format!("pi-desktop-git-log-{}", std::process::id()));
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
        setup(&["init", "-q", "-b", "main"]);
        setup(&["config", "user.email", "t@example.com"]);
        setup(&["config", "user.name", "tester"]);

        // 空 repo：沒有 commit 不是錯誤
        assert!(git_log(root.clone(), None).unwrap().is_empty());

        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        setup(&["add", "a.txt"]);
        setup(&["commit", "-qm", "first commit"]);
        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        setup(&["commit", "-qam", "second commit"]);

        let commits = git_log(root.clone(), Some(10)).unwrap();
        assert_eq!(commits.len(), 2, "got {commits:?}");
        assert_eq!(commits[0].subject, "second commit");
        assert_eq!(commits[1].subject, "first commit");
        assert!(!commits[0].short.is_empty());
        assert!(commits[0].timestamp > 0);
        assert!(
            commits[0].refs.iter().any(|r| r == "main"),
            "refs={:?}",
            commits[0].refs
        );
        assert_eq!(commits[1].parents.len(), 0, "第一筆沒有父提交");
        assert_eq!(commits[0].parents, vec![commits[1].hash.clone()]);

        let files = git_commit_files(root.clone(), commits[0].hash.clone()).unwrap();
        assert_eq!(files.len(), 1, "got {files:?}");
        assert_eq!(files[0].path, "a.txt");
        assert_eq!(files[0].status, "M");

        let patch =
            git_commit_file_patch(root.clone(), commits[0].hash.clone(), "a.txt".into()).unwrap();
        assert!(patch.contains("+two"), "patch 該有新增行：{patch}");

        // 分支／髒不髒
        let state = git_repo_state(root.clone()).unwrap();
        assert_eq!(state.branch.as_deref(), Some("main"));
        assert_eq!(state.dirty, 0);
        assert!(state.upstream.is_none(), "沒綁 remote 就不該有 upstream");
        assert!(state.ahead.is_none());
        std::fs::write(dir.join("b.txt"), "x\n").unwrap();
        assert_eq!(git_repo_state(root.clone()).unwrap().dirty, 1);

        // 參數注入／路徑逃逸都要擋
        assert!(git_commit_files(root.clone(), "--upload-pack=calc".into()).is_err());
        assert!(
            git_commit_file_patch(root.clone(), commits[0].hash.clone(), "../a.txt".into())
                .is_err()
        );
        assert!(
            git_commit_file_patch(root, commits[0].hash.clone(), "C:/Windows/win.ini".into())
                .is_err()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
