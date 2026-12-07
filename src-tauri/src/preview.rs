//! 右欄瀏覽器（ADR-0006 後續）：顯示 agent 產出的網頁檔。
//!
//! 為什麼不是「把檔案丟給 iframe 的 src」：iframe 直接指到 `pi-file://` 的話，
//! Tauri 會把那個 origin 當成本地（`is_local_url` 有認自訂協定），裡面的 JS
//! 就能呼叫全部 IPC 命令——等於讓 agent 寫的 HTML 直接接管應用程式。
//!
//! 所以走法改成：
//! 1. 檔案內容用 `read_workspace_file` 讀（同一道工作區閘門），回傳純文字。
//! 2. 前端把文字塞進 iframe 的 `srcdoc`（文件 URL 是 `about:srcdoc`，算遠端 origin，
//!    IPC 一律被 ACL 擋掉），外加 `sandbox` 與 CSP，順便斷掉對外網路。
//! 3. `srcdoc` 裡的相對路徑靠 `<base href>` 指回下面這個自訂協定，
//!    這個協定**只餵子資源**（css／js 圖檔），不當文件來源。
//!
//! 協定網址（Windows／Android 會映射成 `http://pi-file.localhost/...`）：
//! `pi-file://localhost/<base64url(工作區絕對路徑)>/<相對路徑>`
//! 工作區放第一段，HTML 裡的相對資源解析時前綴才不會掉。

use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{Runtime, UriSchemeContext};

use crate::files::{read_workspace_file, resolve_in_workspace, FileSlice};

/// 子資源上限：超過就 413（預覽不需要餵幾百 MB 的影片）
const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// 前端要塞進 iframe 的資料
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewInfo {
    /// 這個協定的 origin（CSP 要用）
    pub origin: String,
    /// `<base href>` 的值：檔案所在資料夾
    pub base_url: String,
    /// 檔案內容（已截斷）
    pub text: String,
    /// 檔案大小（bytes）
    pub size: u64,
    pub truncated: bool,
    /// 相對於工作區的顯示路徑
    pub path: String,
}

/// 自訂協定的 origin：Windows／Android 走 `http://<scheme>.localhost`
fn origin() -> &'static str {
    if cfg!(any(windows, target_os = "android")) {
        "http://pi-file.localhost"
    } else {
        "pi-file://localhost"
    }
}

/// 網址安全的 base64url（不用 padding，也不用外部 crate）
fn encode_base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(triple >> 18) as usize & 0x3f] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 0x3f] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(triple >> 6) as usize & 0x3f] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[triple as usize & 0x3f] as char);
        }
    }
    out
}

fn base64_value(byte: u8) -> Option<u32> {
    Some(match byte {
        b'A'..=b'Z' => (byte - b'A') as u32,
        b'a'..=b'z' => (byte - b'a') as u32 + 26,
        b'0'..=b'9' => (byte - b'0') as u32 + 52,
        b'-' | b'+' => 62,
        b'_' | b'/' => 63,
        _ => return None,
    })
}

fn decode_base64url(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4 + 3);
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for &byte in bytes {
        acc = (acc << 6) | base64_value(byte)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// 逐段 percent-encode（空格、中文、`#` 都要處理，不然 WebView 解析會歪）
fn encode_path_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn decode_percent(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(value) = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn mime_for(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "txt" | "md" | "ts" | "tsx" | "rs" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// 檔案所在資料夾換成 `<base href>` 用的網址（結尾一定有 `/`）
fn base_url(root: &Path, relative_path: &str) -> String {
    let mut url = format!(
        "{}/{}",
        origin(),
        encode_base64url(root.to_string_lossy().as_bytes())
    );
    let parent = Path::new(relative_path).parent();
    if let Some(parent) = parent {
        if !parent.as_os_str().is_empty() {
            let segments: Vec<String> = parent
                .components()
                .map(|part| encode_path_segment(&part.as_os_str().to_string_lossy()))
                .collect();
            url.push('/');
            url.push_str(&segments.join("/"));
        }
    }
    url.push('/');
    url
}

/// 前端要「在右欄預覽這個檔案」時呼叫：拿內容 + base URL。
#[tauri::command]
pub fn preview_page(workspace: String, path: String) -> Result<PreviewInfo, String> {
    let root = fs::canonicalize(&workspace).map_err(|e| format!("工作區打不開：{e}"))?;
    let FileSlice {
        path: relative_path,
        text,
        size,
        truncated,
        ..
    } = read_workspace_file(workspace, path)?;

    #[cfg(debug_assertions)]
    crate::logln!("[preview] {relative_path} ({size} bytes, truncated={truncated})");

    Ok(PreviewInfo {
        origin: origin().to_string(),
        base_url: base_url(&root, &relative_path),
        text,
        size,
        truncated,
        path: relative_path,
    })
}

/// 本機 dev server 探測結果（ADR-0006 後續：在右欄直接開 `localhost:port`）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeReport {
    /// 有沒有人在聽
    pub reachable: bool,
    /// 給前端顯示的一句話（連上或連不上的理由）
    pub message: String,
}

/// 解析 `http://host:port/path`，回傳（scheme, host, port）
///
/// 只拿來決定「能不能在右欄開」：host 必須是本機（localhost／127.0.0.1／[::1]）。
/// 外面的網站還是丟系統瀏覽器，WebView 不當瀏覽器用。
fn parse_local_url(url: &str) -> Result<(String, String, u16), String> {
    let trimmed = url.trim();
    let (scheme, rest) = match trimmed.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => return Err("網址少了 http:// 或 https://".to_string()),
    };
    if scheme != "http" && scheme != "https" {
        return Err("只支援 http／https".to_string());
    }
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        // IPv6：[::1]:1420
        let (addr, tail) = inner.split_once(']').ok_or("IPv6 網址壞了")?;
        let port = match tail.strip_prefix(':') {
            Some(port) if !port.is_empty() => port.parse::<u16>().map_err(|_| "連接埠壞了")?,
            _ => default_port,
        };
        (format!("[{addr}]"), port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if !port.is_empty() => (
                host.to_string(),
                port.parse::<u16>().map_err(|_| "連接埠壞了")?,
            ),
            _ => (authority.to_string(), default_port),
        }
    };
    let local = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]";
    if !local {
        return Err("只有本機網址（localhost／127.0.0.1）能在這裡預覽".to_string());
    }
    Ok((scheme, host, port))
}

/// 探一下本機 dev server 起來了沒（TCP 連得上就算活著）。
///
/// 為什麼不用 HTTP 請求：只要知道「有沒有在聽」，一條 TCP 就夠，
/// 也就不用為了探測再拉一套 HTTP client 進來。
#[tauri::command]
pub fn probe_local_url(url: String) -> Result<ProbeReport, String> {
    use std::net::ToSocketAddrs as _;

    let (scheme, host, port) = parse_local_url(&url)?;
    let target = format!("{host}:{port}");
    // `localhost` 常常同時解出 `::1` 和 `127.0.0.1`，dev server 只聽其中一邊。
    // 只看第一個位址的話（vite 聽 v4、解析先給 v6）就會誤報「連不上」，所以全部都試。
    let addresses: Vec<_> = target
        .to_socket_addrs()
        .map_err(|e| format!("網址解析失敗：{target}（{e}）"))?
        .collect();
    let mut last_error = None;
    for address in &addresses {
        match std::net::TcpStream::connect_timeout(address, std::time::Duration::from_millis(700)) {
            Ok(_) => {
                #[cfg(debug_assertions)]
                crate::logln!("[preview] probe {url} → {address} 有服務在聽");
                return Ok(ProbeReport {
                    reachable: true,
                    message: format!("{scheme}://{host}:{port} 有服務在聽"),
                });
            }
            Err(error) => last_error = Some(error),
        }
    }
    let report = match last_error {
        Some(error) => ProbeReport {
            reachable: false,
            message: format!("{scheme}://{host}:{port} 連不上：{error}（dev server 還沒起來？）"),
        },
        None => ProbeReport {
            reachable: false,
            message: format!("找不到 {target} 對應的位址"),
        },
    };
    #[cfg(debug_assertions)]
    crate::logln!("[preview] probe {url} → {}", report.message);
    Ok(report)
}

/// 跟 `probe_local_url` 一模一樣，只是丟到 blocking pool。
///
/// 右欄的 dev server 監看是「每兩秒探一次」，連不上的時候那條 TCP 要等 1.2 秒才回來；
/// 同步 command 跑在 IPC 的執行緒上，輪詢時會一直卡著，所以輪詢走這條 async 版。
#[tauri::command]
pub async fn probe_local_url_async(url: String) -> Result<ProbeReport, String> {
    tauri::async_runtime::spawn_blocking(move || probe_local_url(url))
        .await
        .map_err(|e| format!("探測執行緒掛了：{e}"))?
}

/// 把請求路徑拆成「工作區」與「工作區內相對路徑」
fn parse_uri(uri_path: &str) -> Result<(PathBuf, String), String> {
    let trimmed = uri_path.trim_start_matches('/');
    let (root_part, rest) = match trimmed.split_once('/') {
        Some((head, tail)) => (head, tail),
        None => (trimmed, ""),
    };
    let root_bytes = decode_base64url(root_part).ok_or_else(|| "工作區參數壞了".to_string())?;
    let root =
        PathBuf::from(String::from_utf8(root_bytes).map_err(|_| "工作區參數壞了".to_string())?);
    let relative = decode_percent(rest);
    Ok((root, relative))
}

fn error_response(status: StatusCode, message: &str) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Cow::Owned(message.as_bytes().to_vec()))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&b"[response error]"[..])))
}

/// 自訂協定的處理器：只餵 iframe 裡面的子資源（css／js 圖／字型）。
pub fn handle<R: Runtime>(
    _context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
) -> Response<Cow<'static, [u8]>> {
    let (root, relative) = match parse_uri(request.uri().path()) {
        Ok(parsed) => parsed,
        Err(error) => return error_response(StatusCode::BAD_REQUEST, &error),
    };
    let relative = if relative.is_empty() {
        "index.html".to_string()
    } else {
        relative
    };

    let target = match resolve_in_workspace(&root, &relative) {
        Ok(target) => target,
        Err(error) => return error_response(StatusCode::FORBIDDEN, &error),
    };
    let target = if target.is_dir() {
        match resolve_in_workspace(&root, &format!("{relative}/index.html")) {
            Ok(index) => index,
            Err(error) => return error_response(StatusCode::NOT_FOUND, &error),
        }
    } else {
        target
    };

    let metadata = match fs::metadata(&target) {
        Ok(metadata) => metadata,
        Err(error) => {
            return error_response(StatusCode::NOT_FOUND, &format!("讀不到檔案資訊：{error}"))
        }
    };
    if metadata.len() > MAX_BYTES {
        return error_response(StatusCode::PAYLOAD_TOO_LARGE, "檔案太大，不預覽");
    }
    let bytes = match fs::read(&target) {
        Ok(bytes) => bytes,
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("讀檔失敗：{error}"),
            )
        }
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime_for(&target))
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Cow::Owned(bytes))
        .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "組回應失敗"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_round_trips() {
        for text in ["D:\\work\\專案 a", "C:/tmp/x", "", "a"] {
            let encoded = encode_base64url(text.as_bytes());
            assert!(
                encoded
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
                "{encoded} 不該有 url 不安全的字元"
            );
            let decoded = decode_base64url(&encoded).expect("應該解得回來");
            assert_eq!(String::from_utf8(decoded).unwrap(), text);
        }
        assert!(decode_base64url("%%%").is_none());
    }

    #[test]
    fn percent_encode_keeps_segments_url_safe() {
        assert_eq!(encode_path_segment("a b"), "a%20b");
        assert_eq!(decode_percent("a%20b"), "a b");
        assert_eq!(decode_percent("%E8%B2%93"), "貓");
        assert_eq!(decode_percent("bad%zz"), "bad%zz");
    }

    #[test]
    fn mime_follows_extension() {
        assert_eq!(
            mime_for(Path::new("a/index.html")),
            "text/html; charset=utf-8"
        );
        assert_eq!(mime_for(Path::new("a/x.SVG")), "image/svg+xml");
        assert_eq!(mime_for(Path::new("a/noext")), "application/octet-stream");
    }

    #[test]
    fn base_url_points_at_the_file_directory() {
        let url = base_url(Path::new("C:\\work\\專案"), "docs/子目錄/index.html");
        assert!(url.ends_with("/docs/%E5%AD%90%E7%9B%AE%E9%8C%84/"), "{url}");
        assert!(
            url.starts_with("http://pi-file.localhost/") || url.starts_with("pi-file://localhost/"),
            "{url}"
        );

        let root_url = base_url(Path::new("C:\\work"), "index.html");
        let encoded = encode_base64url("C:\\work".as_bytes());
        assert!(root_url.ends_with(&format!("/{encoded}/")), "{root_url}");
    }

    #[test]
    fn parse_uri_splits_workspace_and_relative_path() {
        let root = "C:\\work\\專案";
        let encoded = encode_base64url(root.as_bytes());
        let (parsed_root, relative) =
            parse_uri(&format!("/{encoded}/docs/a%20b.css")).expect("要解析得出來");
        assert_eq!(parsed_root, PathBuf::from(root));
        assert_eq!(relative, "docs/a b.css");

        let (_, empty) = parse_uri(&format!("/{encoded}")).expect("只有工作區也要能解析");
        assert_eq!(empty, "");

        assert!(parse_uri("/%%%/x").is_err());
    }

    #[test]
    fn parse_local_url_only_allows_this_machine() {
        assert_eq!(
            parse_local_url("http://localhost:1420/").unwrap(),
            ("http".into(), "localhost".into(), 1420)
        );
        assert_eq!(
            parse_local_url("https://127.0.0.1").unwrap(),
            ("https".into(), "127.0.0.1".into(), 443)
        );
        assert_eq!(
            parse_local_url("http://[::1]:5173/app?x=1").unwrap(),
            ("http".into(), "[::1]".into(), 5173)
        );
        // 外面的網站不進右欄
        assert!(parse_local_url("https://example.com").is_err());
        // 不是 http(s) 也不收
        assert!(parse_local_url("file:///C:/x.html").is_err());
        assert!(parse_local_url("localhost:1420").is_err());
    }
}
