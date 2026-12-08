//! The attachment cache fixture of pipeline#13, shared by the compiler integration tests.
//!
//! Each compiler test includes this file with `#[path]`. The records follow the §2 table of
//! the specification, so the Python converters read the same cache in the parity tests.

#![allow(dead_code)]

use std::fs;
use std::path::Path;

use git_writer::attachments::shard;
use git_writer::date_index::sha256;

/// Converted: `원문상태: 수집됨`, `변환상태: 변환됨`.
pub const CONVERTED: &str = "1001";
/// Conversion failed with `unsupported_format`.
pub const CONVERT_FAILED: &str = "1002";
/// Fetched without `convert.json`: `변환상태: 미변환`.
pub const UNCONVERTED: &str = "1003";
/// Fetch failed with `html_error`.
pub const FETCH_FAILED: &str = "1004";
/// No key directory: `원문상태: 미수집`.
pub const NOT_FETCHED: &str = "1005";
/// `convert.json` of an older source: `변환상태: 미변환`.
pub const STALE: &str = "1006";
/// A second converted attachment.
pub const CONVERTED_SECOND: &str = "7";
/// A link that §1 rejects: `원문상태: 링크오류`.
pub const LINK_ERROR: &str = "https://www.law.go.kr/LSW/flDownload.do?flSeq=12a";

/// The `converted.md` text of `CONVERTED`.
pub const CONVERTED_TEXT: &str =
    "#### 수수료 표\n\n| 구분 | 금액 |\n| --- | --- |\n| 신청 | 1,000원 |\n";
/// The `converted.md` text of `CONVERTED_SECOND`.
pub const CONVERTED_SECOND_TEXT: &str = "서식 본문 둘째 줄\n\n```\n# 울타리 안\n```\n";

/// The download link of a key.
pub fn link(key: &str) -> String {
    format!("https://www.law.go.kr/LSW/flDownload.do?flSeq={key}")
}

/// Writes JSON like the pipeline: sorted keys, two-space indent, final line break.
fn write_json(path: &Path, value: serde_json::Value) {
    let mut text = serde_json::to_string_pretty(&value).unwrap();
    text.push('\n');
    fs::write(path, text).unwrap();
}

/// Writes a fetched source and returns its directory and SHA-256.
fn fetched(root: &Path, key: &str, body: &[u8], format: &str) -> (std::path::PathBuf, String) {
    let dir = root.join(shard(key)).join(key);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("file.bin"), body).unwrap();
    let digest = sha256(body);
    write_json(
        &dir.join("meta.json"),
        serde_json::json!({
            "attempts": 1, "fetched_at": "2026-12-08T09:00:00+09:00", "format": format,
            "key": key, "schema": 1, "sha256": digest, "size": body.len(), "status": "ok",
            "url": link(key),
        }),
    );
    (dir, digest)
}

/// Writes a successful conversion.
fn converted(dir: &Path, source: &str, text: &str) {
    fs::write(dir.join("converted.md"), text).unwrap();
    write_json(
        &dir.join("convert.json"),
        serde_json::json!({
            "converter": "kordoc 2.0.0", "schema": 1, "sha256": sha256(text.as_bytes()),
            "size": text.len(), "source_sha256": source, "status": "ok",
        }),
    );
}

/// Writes every fixture key under `root`.
pub fn write_attachment_cache(root: &Path) {
    let (dir, digest) = fetched(root, CONVERTED, b"%PDF-1.7 fixture", "pdf");
    converted(&dir, &digest, CONVERTED_TEXT);

    let (dir, digest) = fetched(root, CONVERT_FAILED, b"PK\x03\x04 fixture", "zip");
    write_json(
        &dir.join("convert.json"),
        serde_json::json!({
            "converter": "kordoc 2.0.0", "reason": "unsupported_format", "schema": 1,
            "source_sha256": digest, "status": "failed",
        }),
    );

    fetched(
        root,
        UNCONVERTED,
        b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1 fixture",
        "ole",
    );

    let dir = root.join(shard(FETCH_FAILED)).join(FETCH_FAILED);
    fs::create_dir_all(&dir).unwrap();
    write_json(
        &dir.join("meta.json"),
        serde_json::json!({
            "attempts": 1, "fetched_at": "2026-12-08T09:00:00+09:00", "http_status": 200,
            "key": FETCH_FAILED, "reason": "html_error", "schema": 1, "status": "failed",
            "url": link(FETCH_FAILED),
        }),
    );

    let (dir, _) = fetched(root, STALE, b"GIF89a fixture", "gif");
    converted(&dir, &"0".repeat(64), "옛 변환\n");

    let (dir, digest) = fetched(root, CONVERTED_SECOND, b"HWP Document File V3.00 x", "hwp3");
    converted(&dir, &digest, CONVERTED_SECOND_TEXT);
}
