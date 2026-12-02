//! 대표가 지시·의견에 붙이는 첨부 파일(캡쳐 사진, 문서 등)의 저장과 조회.
//!
//! 파일은 DB 옆 `data/attachments/<id>/<파일명>` 에 그대로 저장한다 (`data/` 는 git 에서 제외됨).
//! 원장(SQLite)에는 아무것도 쓰지 않는다. 지시문(description)에 주소와 저장 위치를 글로 적어 두면
//! 화면은 주소로 그림을 보여 주고, 작업하는 AI는 저장 위치의 파일을 읽을 수 있다.

use crate::errors::{CoreError, CoreResult};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// 첨부 파일 하나의 최대 크기.
pub const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 120;

#[derive(Debug, Clone)]
pub struct StoredAttachment {
    pub id: String,
    pub name: String,
    pub size: usize,
    pub path: PathBuf,
    pub content_type: &'static str,
}

/// DB 파일 옆의 첨부 저장 폴더.
pub fn attachments_dir(db_path: &Path) -> PathBuf {
    let base = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("data").join("attachments")
}

/// 폴더 구분자·예약 문자를 없앤 안전한 파일 이름. 경로를 타고 올라가는 이름은 마지막 조각만 남긴다.
pub fn sanitize_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = last
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|' | '%' | '#') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let mut name: String = trimmed.chars().take(MAX_NAME_CHARS).collect();
    if name.is_empty() {
        name = "file".to_string();
    }
    name
}

/// 브라우저가 바로 열어도 안전한 종류만 제 종류로 내주고, 나머지는 내려받기로만 준다.
/// (HTML·SVG 를 그대로 열면 지휘소 화면의 권한으로 스크립트가 돌 수 있어서 막는다.)
pub fn content_type_for(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" | "csv" | "json" | "yaml" | "yml" | "toml" => {
            "text/plain; charset=utf-8"
        }
        _ => "application/octet-stream",
    }
}

fn is_valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn store(db_path: &Path, raw_name: &str, bytes: &[u8]) -> CoreResult<StoredAttachment> {
    if bytes.is_empty() {
        return Err(CoreError::InvalidState(
            "빈 파일은 첨부할 수 없습니다".to_string(),
        ));
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(CoreError::InvalidState(format!(
            "파일이 너무 큽니다 (최대 {}MB)",
            MAX_ATTACHMENT_BYTES / 1024 / 1024
        )));
    }
    let name = sanitize_name(raw_name);
    let id = Uuid::new_v4().simple().to_string();
    let dir = attachments_dir(db_path).join(&id);
    fs::create_dir_all(&dir)?;
    let path = dir.join(&name);
    fs::write(&path, bytes)?;
    // 작업하는 AI에게 알려 줄 전체 경로. Windows 의 `\\?\` 머리말은 떼고 보여 준다.
    let path = fs::canonicalize(&path).unwrap_or(path);
    let path = match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => path,
    };
    Ok(StoredAttachment {
        id,
        content_type: content_type_for(&name),
        name,
        size: bytes.len(),
        path,
    })
}

pub fn load(db_path: &Path, id: &str, raw_name: &str) -> CoreResult<(Vec<u8>, &'static str)> {
    let name = sanitize_name(raw_name);
    if !is_valid_id(id) || name != raw_name {
        return Err(CoreError::NotFound("attachment".to_string()));
    }
    let path = attachments_dir(db_path).join(id).join(&name);
    match fs::read(&path) {
        Ok(bytes) => Ok((bytes, content_type_for(&name))),
        Err(_) => Err(CoreError::NotFound(format!("attachment {id}/{name}"))),
    }
}

/// `%EC%BA%A1` 같은 주소 표기를 원래 글자로 되돌린다.
pub fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_then_load_round_trips_and_names_are_sanitized() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("v2.sqlite3");
        let saved = store(&db, "..\\..\\evil/화면 캡쳐:1.png", b"png-bytes").expect("store");
        assert_eq!(saved.name, "화면 캡쳐_1.png");
        assert_eq!(saved.content_type, "image/png");
        assert_eq!(saved.size, 9);
        assert!(saved.path.is_absolute());
        assert!(!saved.path.to_string_lossy().starts_with(r"\\?\"));

        let (bytes, ctype) = load(&db, &saved.id, &saved.name).expect("load");
        assert_eq!(bytes, b"png-bytes");
        assert_eq!(ctype, "image/png");
    }

    #[test]
    fn load_rejects_traversal_and_unknown_ids() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("v2.sqlite3");
        let saved = store(&db, "note.txt", b"hello").expect("store");
        assert!(load(&db, "../..", "note.txt").is_err());
        assert!(load(&db, &saved.id, "../note.txt").is_err());
        assert!(load(&db, &"0".repeat(32), "note.txt").is_err());
        assert!(store(&db, "empty.txt", b"").is_err());
    }

    #[test]
    fn risky_types_are_served_as_downloads_only() {
        assert_eq!(content_type_for("page.html"), "application/octet-stream");
        assert_eq!(content_type_for("icon.SVG"), "application/octet-stream");
        assert_eq!(content_type_for("shot.JPG"), "image/jpeg");
        assert_eq!(content_type_for("noext"), "application/octet-stream");
    }

    #[test]
    fn percent_decode_handles_korean_and_bad_input() {
        assert_eq!(percent_decode("%EC%BA%A1%EC%B3%90%201.png"), "캡쳐 1.png");
        assert_eq!(percent_decode("a+b%2"), "a b%2");
        assert_eq!(percent_decode("100%"), "100%");
    }
}
