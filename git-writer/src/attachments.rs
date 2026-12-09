//! Reads the 별표 attachment cache of pipeline#13 and renders its state.
//!
//! The pipeline fetches each attachment original into a key directory and converts it with
//! kordoc. The compiler reads only `meta.json`, `convert.json` and `converted.md` there. It
//! never reads `file.bin` and never runs kordoc. The rules here follow the pipeline
//! specification literally, because the Python converters must give the same bytes.

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde::de::{Deserializer, Error as _, MapAccess, Visitor};
use serde_json::{Map, Value};

use crate::date_index::sha256;

/// Source formats that the fetch step records (§3 of the specification).
const SOURCE_FORMATS: [&str; 8] = ["ole", "hwp3", "zip", "pdf", "png", "jpeg", "gif", "unknown"];

/// Fetch failure codes of §3, besides `http_` with three digits.
const FETCH_REASONS: [&str; 9] = [
    "too_many_redirects",
    "redirect_off_host",
    "network_error",
    "too_large",
    "unexpected_encoding",
    "empty_body",
    "truncated",
    "html_error",
    "text_error",
];

/// Conversion failure codes of §4.
const CONVERT_REASONS: [&str; 5] = [
    "unsupported_format",
    "converter_error",
    "timeout",
    "empty_output",
    "output_too_large",
];

/// Returns the cache key of an attachment link, or `None` for a link error (§1).
///
/// The algorithm works on the string as it is: no percent decoding and no URL library.
pub fn link_key(link: &str) -> Option<&str> {
    let link = link.split('#').next().unwrap_or_default();
    let rest = strip_prefix_ignore_case(link, "http://")
        .or_else(|| strip_prefix_ignore_case(link, "https://"))?;
    let slash = rest.find('/')?;
    let (authority, tail) = rest.split_at(slash);
    if authority.contains(['@', ':']) {
        return None;
    }
    let host = authority.to_ascii_lowercase();
    if host != "law.go.kr" && !host.ends_with(".law.go.kr") {
        return None;
    }
    let (path, query) = tail.split_once('?')?;
    if !path.ends_with("/flDownload.do") {
        return None;
    }
    let mut values = query
        .split('&')
        .map(|piece| piece.split_once('=').unwrap_or((piece, "")))
        .filter(|(name, _)| *name == "flSeq")
        .map(|(_, value)| value);
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let digits = (1..=20).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit());
    digits.then_some(value)
}

/// Strips an ASCII prefix without regard to ASCII case.
fn strip_prefix_ignore_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let head = value.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &value[prefix.len()..])
}

/// The shard directory of a key: its last three characters, left-padded with `0` (§2).
pub fn shard(key: &str) -> String {
    let padded = format!("{key:0>3}");
    padded[padded.len() - 3..].to_owned()
}

/// The attachment cache root given by `--attachments-dir`.
#[derive(Debug, Clone)]
pub struct AttachmentStore {
    root: PathBuf,
}

/// The state of one attachment, in the order of the frontmatter keys (§5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resolution {
    /// `원문키`.
    pub key: Option<String>,
    /// `원문상태`.
    pub source_status: Option<&'static str>,
    /// `원문sha256`.
    pub source_sha256: Option<String>,
    /// `원문크기`.
    pub source_size: Option<u64>,
    /// `원문형식`.
    pub source_format: Option<String>,
    /// `원문실패사유`.
    pub source_reason: Option<String>,
    /// `변환상태`.
    pub convert_status: Option<&'static str>,
    /// `변환실패사유`.
    pub convert_reason: Option<String>,
    /// The text of `converted.md` when the conversion succeeded.
    pub converted: Option<String>,
}

/// One frontmatter value of a resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldValue<'a> {
    /// A string value.
    Text(&'a str),
    /// An unquoted integer value (`원문크기`).
    Integer(u64),
}

impl Resolution {
    /// The frontmatter keys and values that apply, in the order of §5.
    pub fn fields(&self) -> Vec<(&'static str, FieldValue<'_>)> {
        fn text<'a>(
            name: &'static str,
            value: Option<&'a str>,
        ) -> Option<(&'static str, FieldValue<'a>)> {
            value.map(|value| (name, FieldValue::Text(value)))
        }
        [
            text("원문키", self.key.as_deref()),
            text("원문상태", self.source_status),
            text("원문sha256", self.source_sha256.as_deref()),
            self.source_size
                .map(|size| ("원문크기", FieldValue::Integer(size))),
            text("원문형식", self.source_format.as_deref()),
            text("원문실패사유", self.source_reason.as_deref()),
            text("변환상태", self.convert_status),
            text("변환실패사유", self.convert_reason.as_deref()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

impl AttachmentStore {
    /// Opens the cache root. The root must be a directory.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        ensure!(
            root.is_dir(),
            "attachments dir is not a directory: {}",
            root.display()
        );
        Ok(Self { root })
    }

    /// The key directory `{root}/{shard}/{key}`.
    pub fn key_dir(&self, key: &str) -> PathBuf {
        self.root.join(shard(key)).join(key)
    }

    /// Resolves one attachment from its `파일링크` and `PDF링크` values (§1, §5).
    pub fn resolve(&self, file_link: &str, pdf_link: &str) -> Result<Resolution> {
        let candidate = if file_link.is_empty() {
            pdf_link
        } else {
            file_link
        };
        let Some(key) = link_key(candidate) else {
            return Ok(Resolution {
                source_status: Some("링크오류"),
                ..Resolution::default()
            });
        };
        let dir = self.key_dir(key);
        let mut resolution = Resolution {
            key: Some(key.to_owned()),
            ..Resolution::default()
        };
        let meta_path = dir.join("meta.json");
        let Some(meta) = read_record(&meta_path)? else {
            resolution.source_status = Some("미수집");
            return Ok(resolution);
        };
        let meta = MetaRecord::check(&meta, key)
            .with_context(|| format!("invalid attachment meta.json: {}", meta_path.display()))?;
        let (source_sha256, size, format) = match meta {
            MetaRecord::Failed { reason } => {
                resolution.source_status = Some("수집실패");
                resolution.source_reason = Some(reason);
                return Ok(resolution);
            }
            MetaRecord::Ok {
                sha256,
                size,
                format,
            } => (sha256, size, format),
        };
        resolution.source_status = Some("수집됨");
        resolution.source_sha256 = Some(source_sha256.clone());
        resolution.source_size = Some(size);
        resolution.source_format = Some(format);

        let convert_path = dir.join("convert.json");
        let Some(convert) = read_record(&convert_path)? else {
            resolution.convert_status = Some("미변환");
            return Ok(resolution);
        };
        let convert = ConvertRecord::check(&convert).with_context(|| {
            format!(
                "invalid attachment convert.json: {}",
                convert_path.display()
            )
        })?;
        if convert.source_sha256() != source_sha256 {
            resolution.convert_status = Some("미변환");
            return Ok(resolution);
        }
        match convert {
            ConvertRecord::Failed { reason, .. } => {
                resolution.convert_status = Some("변환실패");
                resolution.convert_reason = Some(reason);
            }
            ConvertRecord::Ok {
                sha256: expected,
                size,
                ..
            } => {
                let path = dir.join("converted.md");
                let bytes = fs::read(&path).with_context(|| {
                    format!("failed to read converted attachment {}", path.display())
                })?;
                ensure!(
                    bytes.len() as u64 == size && sha256(&bytes) == expected,
                    "converted attachment does not match convert.json: {}",
                    path.display()
                );
                let text = String::from_utf8(bytes).with_context(|| {
                    format!("converted attachment is not UTF-8: {}", path.display())
                })?;
                resolution.convert_status = Some("변환됨");
                resolution.converted = Some(text);
            }
        }
        Ok(resolution)
    }
}

/// Resolves every attachment of one document when a store is given.
///
/// Each item is the `(파일링크, PDF링크)` pair of one attachment in frontmatter order.
pub fn resolve_all<'a>(
    store: Option<&AttachmentStore>,
    links: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Option<Vec<Resolution>>> {
    store
        .map(|store| {
            links
                .into_iter()
                .map(|(file_link, pdf_link)| store.resolve(file_link, pdf_link))
                .collect()
        })
        .transpose()
}

/// The heading line of one converted attachment (§5).
///
/// Line breaks in the title become one space each, and only ASCII spaces and tabs are trimmed.
/// An empty result falls back to `{별표구분} {별표번호}`.
pub fn heading_line(title: &str, kind: &str, number: &str) -> String {
    let line = title.replace("\r\n", " ").replace(['\r', '\n'], " ");
    let line = line.trim_matches([' ', '\t']);
    if line.is_empty() {
        format!("{kind} {number}")
    } else {
        line.to_owned()
    }
}

/// Appends the `## 첨부` section for converted attachments (§5).
///
/// Each item is the heading line and the `converted.md` text of one converted attachment, in
/// frontmatter order. Without items the bytes stay the same.
pub fn append_section<'a>(
    markdown: String,
    converted: impl IntoIterator<Item = (String, &'a str)>,
) -> String {
    let mut converted = converted.into_iter().peekable();
    if converted.peek().is_none() {
        return markdown;
    }
    let mut out = markdown.trim_end_matches('\n').to_owned();
    out.push_str("\n\n## 첨부\n");
    for (heading, content) in converted {
        out.push_str("\n### ");
        out.push_str(&heading);
        out.push_str("\n\n");
        out.push_str(content);
    }
    out
}

/// Reads one JSON record. A missing file gives `None`; other read errors stop the build.
fn read_record(path: &Path) -> Result<Option<Map<String, Value>>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("failed to read {}", path.display()));
        }
    };
    let StrictObject(map) = serde_json::from_slice(&bytes)
        .with_context(|| format!("invalid attachment JSON: {}", path.display()))?;
    Ok(Some(map))
}

/// A top-level JSON object whose keys are all different (§2: a repeated key is damage).
struct StrictObject(Map<String, Value>);

impl<'de> Deserialize<'de> for StrictObject {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor;

        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = StrictObject;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<StrictObject, A::Error> {
                let mut map = Map::new();
                while let Some(key) = access.next_key::<String>()? {
                    let value: Value = access.next_value()?;
                    if map.contains_key(&key) {
                        return Err(A::Error::custom(format!("duplicate key: {key}")));
                    }
                    map.insert(key, value);
                }
                Ok(StrictObject(map))
            }
        }

        deserializer.deserialize_map(ObjectVisitor)
    }
}

/// A checked `meta.json` record.
enum MetaRecord {
    Ok {
        sha256: String,
        size: u64,
        format: String,
    },
    Failed {
        reason: String,
    },
}

impl MetaRecord {
    /// Checks `meta.json` against the table of §2.
    fn check(map: &Map<String, Value>, key: &str) -> Result<Self> {
        check_schema(map)?;
        let found = text(map, "key")?;
        ensure!(
            found == key,
            "key {found:?} differs from directory key {key:?}"
        );
        text(map, "url")?;
        text(map, "fetched_at")?;
        match text(map, "status")? {
            "ok" => {
                let sha256 = hex64(map, "sha256")?;
                let size = integer(map, "size")?;
                ensure!(size >= 1, "size must be at least 1");
                let format = text(map, "format")?;
                ensure!(
                    SOURCE_FORMATS.contains(&format),
                    "unknown format: {format:?}"
                );
                ensure!(
                    integer(map, "attempts")? >= 1,
                    "attempts must be at least 1"
                );
                Ok(Self::Ok {
                    sha256,
                    size: size as u64,
                    format: format.to_owned(),
                })
            }
            "failed" => {
                let reason = nonempty_text(map, "reason")?;
                let http = reason.strip_prefix("http_").is_some_and(|code| {
                    code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit())
                });
                ensure!(
                    http || FETCH_REASONS.contains(&reason.as_str()),
                    "unknown fetch failure reason: {reason:?}"
                );
                match map.get("http_status") {
                    Some(Value::Null) => {}
                    Some(value) if as_integer(value).is_some() => {}
                    Some(_) => bail!("http_status must be an integer or null"),
                    None => bail!("missing field: http_status"),
                }
                ensure!(
                    integer(map, "attempts")? >= 0,
                    "attempts must not be negative"
                );
                Ok(Self::Failed { reason })
            }
            other => bail!("unknown status: {other:?}"),
        }
    }
}

/// A checked `convert.json` record.
enum ConvertRecord {
    Ok {
        source_sha256: String,
        sha256: String,
        size: u64,
    },
    Failed {
        source_sha256: String,
        reason: String,
    },
}

impl ConvertRecord {
    /// Checks `convert.json` against the table of §2.
    fn check(map: &Map<String, Value>) -> Result<Self> {
        check_schema(map)?;
        let source_sha256 = hex64(map, "source_sha256")?;
        text(map, "converter")?;
        match text(map, "status")? {
            "ok" => {
                let sha256 = hex64(map, "sha256")?;
                let size = integer(map, "size")?;
                ensure!(size >= 1, "size must be at least 1");
                Ok(Self::Ok {
                    source_sha256,
                    sha256,
                    size: size as u64,
                })
            }
            "failed" => {
                let reason = nonempty_text(map, "reason")?;
                ensure!(
                    CONVERT_REASONS.contains(&reason.as_str()),
                    "unknown conversion failure reason: {reason:?}"
                );
                Ok(Self::Failed {
                    source_sha256,
                    reason,
                })
            }
            other => bail!("unknown status: {other:?}"),
        }
    }

    /// The `source_sha256` of either state.
    fn source_sha256(&self) -> &str {
        match self {
            Self::Ok { source_sha256, .. } | Self::Failed { source_sha256, .. } => source_sha256,
        }
    }
}

/// Requires `schema` to be the integer 1.
fn check_schema(map: &Map<String, Value>) -> Result<()> {
    ensure!(integer(map, "schema")? == 1, "schema must be 1");
    Ok(())
}

/// A required string field.
fn text<'a>(map: &'a Map<String, Value>, name: &str) -> Result<&'a str> {
    match map.get(name) {
        Some(Value::String(value)) => Ok(value),
        Some(_) => bail!("{name} must be a string"),
        None => bail!("missing field: {name}"),
    }
}

/// A required string field that is not empty.
fn nonempty_text(map: &Map<String, Value>, name: &str) -> Result<String> {
    let value = text(map, name)?;
    ensure!(!value.is_empty(), "{name} must not be empty");
    Ok(value.to_owned())
}

/// A required field of 64 lowercase hex digits.
fn hex64(map: &Map<String, Value>, name: &str) -> Result<String> {
    let value = text(map, name)?;
    ensure!(
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "{name} must be 64 lowercase hex digits"
    );
    Ok(value.to_owned())
}

/// A required integer field. A JSON boolean or a fraction is not an integer.
fn integer(map: &Map<String, Value>, name: &str) -> Result<i128> {
    match map.get(name) {
        Some(value) => as_integer(value).with_context(|| format!("{name} must be an integer")),
        None => bail!("missing field: {name}"),
    }
}

/// The value of an integer JSON number.
fn as_integer(value: &Value) -> Option<i128> {
    let Value::Number(number) = value else {
        return None;
    };
    number
        .as_i64()
        .map(i128::from)
        .or_else(|| number.as_u64().map(i128::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The vectors of §1, shared with the Python tests.
    const LINK_VECTORS: [(&str, Option<&str>); 18] = [
        (
            "https://www.law.go.kr/LSW/flDownload.do?flSeq=157579739",
            Some("157579739"),
        ),
        (
            "http://www.law.go.kr/flDownload.do?gubun=ELIS&flSeq=166940347&flNm=%5B%EB%B3%84%ED%91%9C%5D",
            Some("166940347"),
        ),
        (
            "https://law.go.kr/LSW/flDownload.do?flNm=x&flSeq=0012",
            Some("0012"),
        ),
        ("HTTPS://WWW.LAW.GO.KR/LSW/flDownload.do?flSeq=7", Some("7")),
        ("https://evil.example/LSW/flDownload.do?flSeq=1", None),
        (
            "https://www.law.go.kr.evil.example/flDownload.do?flSeq=1",
            None,
        ),
        ("https://user@www.law.go.kr/flDownload.do?flSeq=1", None),
        ("https://www.law.go.kr:8443/flDownload.do?flSeq=1", None),
        ("https://a:1.law.go.kr/flDownload.do?flSeq=1", None),
        ("https://www.law.go.kr/LSW/flDownload.do?flSeq=12a", None),
        (
            "https://www.law.go.kr/LSW/flDownload.do?flSeq=1&flSeq=2",
            None,
        ),
        (
            "https://www.law.go.kr/LSW/flDownload.do?flSeq=&flSeq=5",
            None,
        ),
        ("https://www.law.go.kr/LSW/flDownload.do?flSeq=%31", None),
        ("https://www.law.go.kr/LSW/flDownload.do#flSeq=1", None),
        ("https://www.law.go.kr/LSW/fldownload.do?flSeq=1", None),
        ("https://www.law.go.kr/LSW/other.do?flSeq=1", None),
        ("/LSW/flDownload.do?flSeq=1", None),
        ("", None),
    ];

    #[test]
    fn link_key_matches_every_specification_vector() {
        for (link, expected) in LINK_VECTORS {
            assert_eq!(link_key(link), expected, "{link}");
        }
    }

    #[test]
    fn link_key_limits_and_fragment() {
        let twenty = "1".repeat(20);
        let link = format!("https://www.law.go.kr/flDownload.do?flSeq={twenty}");
        assert_eq!(link_key(&link), Some(twenty.as_str()));
        let long = format!("https://www.law.go.kr/flDownload.do?flSeq={twenty}1");
        assert_eq!(link_key(&long), None);
        assert_eq!(
            link_key("https://www.law.go.kr/flDownload.do?flSeq=9#x&flSeq=2"),
            Some("9")
        );
        assert_eq!(link_key("https://www.law.go.kr?flSeq=1"), None);
        assert_eq!(link_key("https://www.law.go.kr/flDownload.do?flSeq"), None);
        assert_eq!(link_key("ftp://www.law.go.kr/flDownload.do?flSeq=1"), None);
        // Step 4 checks only the suffix, so any subdomain of law.go.kr passes.
        assert_eq!(
            link_key("https://법.law.go.kr/flDownload.do?flSeq=1"),
            Some("1")
        );
        assert_eq!(link_key("https://xlaw.go.kr/flDownload.do?flSeq=1"), None);
    }

    #[test]
    fn shard_pads_short_keys() {
        assert_eq!(shard("7"), "007");
        assert_eq!(shard("12"), "012");
        assert_eq!(shard("157579739"), "739");
        assert_eq!(shard("0012"), "012");
    }

    #[test]
    fn heading_line_replaces_breaks_and_falls_back() {
        assert_eq!(heading_line(" a\r\nb\rc\nd\t", "별표", "1"), "a b c d");
        assert_eq!(heading_line(" \t\n", "별지", "0002"), "별지 0002");
        assert_eq!(heading_line("\u{3000}제목", "별표", "1"), "\u{3000}제목");
    }

    #[test]
    fn append_section_keeps_bytes_without_converted_items() {
        let markdown = String::from("본문\n\n");
        assert_eq!(append_section(markdown.clone(), []), markdown);
        let appended = append_section(
            markdown,
            [
                (String::from("가"), "#### 표\n"),
                (String::from("나"), "내용\n"),
            ],
        );
        assert_eq!(
            appended,
            "본문\n\n## 첨부\n\n### 가\n\n#### 표\n\n### 나\n\n내용\n"
        );
    }

    /// Writes one key directory with optional records.
    fn key_dir(root: &Path, key: &str, meta: Option<&str>, convert: Option<&str>) -> PathBuf {
        let dir = root.join(shard(key)).join(key);
        fs::create_dir_all(&dir).unwrap();
        if let Some(meta) = meta {
            fs::write(dir.join("meta.json"), meta).unwrap();
        }
        if let Some(convert) = convert {
            fs::write(dir.join("convert.json"), convert).unwrap();
        }
        dir
    }

    fn link(key: &str) -> String {
        format!("https://www.law.go.kr/LSW/flDownload.do?flSeq={key}")
    }

    fn ok_meta(key: &str, sha: &str) -> String {
        serde_json::json!({
            "schema": 1, "key": key, "url": link(key), "status": "ok", "sha256": sha,
            "size": 10, "format": "pdf", "fetched_at": "2026-12-08T00:00:00+09:00", "attempts": 1
        })
        .to_string()
    }

    fn ok_convert(source: &str, text: &str) -> String {
        serde_json::json!({
            "schema": 1, "status": "ok", "source_sha256": source, "sha256": sha256(text.as_bytes()),
            "size": text.len(), "converter": "kordoc 1.0.0"
        })
        .to_string()
    }

    const SOURCE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn resolve_follows_every_state_of_section_5() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let store = AttachmentStore::open(root).unwrap();

        let error = store.resolve("", "").unwrap();
        assert_eq!(error.fields(), [("원문상태", FieldValue::Text("링크오류"))]);
        let error = store
            .resolve("", "https://evil.example/flDownload.do?flSeq=1")
            .unwrap();
        assert_eq!(error.source_status, Some("링크오류"));

        let missing = store.resolve(&link("1"), "").unwrap();
        assert_eq!(
            missing.fields(),
            [
                ("원문키", FieldValue::Text("1")),
                ("원문상태", FieldValue::Text("미수집"))
            ]
        );

        key_dir(
            root,
            "2",
            Some(
                &serde_json::json!({"schema": 1, "key": "2", "url": link("2"), "status": "failed",
                    "reason": "html_error", "http_status": 200, "fetched_at": "t", "attempts": 0})
                .to_string(),
            ),
            None,
        );
        assert_eq!(
            store.resolve("", &link("2")).unwrap().fields(),
            [
                ("원문키", FieldValue::Text("2")),
                ("원문상태", FieldValue::Text("수집실패")),
                ("원문실패사유", FieldValue::Text("html_error")),
            ]
        );

        key_dir(root, "3", Some(&ok_meta("3", SOURCE)), None);
        let unconverted = store.resolve(&link("3"), &link("99")).unwrap();
        assert_eq!(
            unconverted.fields(),
            [
                ("원문키", FieldValue::Text("3")),
                ("원문상태", FieldValue::Text("수집됨")),
                ("원문sha256", FieldValue::Text(SOURCE)),
                ("원문크기", FieldValue::Integer(10)),
                ("원문형식", FieldValue::Text("pdf")),
                ("변환상태", FieldValue::Text("미변환")),
            ]
        );

        let stale = "b".repeat(64);
        key_dir(
            root,
            "4",
            Some(&ok_meta("4", SOURCE)),
            Some(&ok_convert(&stale, "x\n")),
        );
        assert_eq!(
            store.resolve(&link("4"), "").unwrap().convert_status,
            Some("미변환")
        );

        let failed = serde_json::json!({"schema": 1, "status": "failed", "source_sha256": SOURCE,
            "converter": "kordoc 1.0.0", "reason": "unsupported_format"})
        .to_string();
        key_dir(root, "5", Some(&ok_meta("5", SOURCE)), Some(&failed));
        let resolved = store.resolve(&link("5"), "").unwrap();
        assert_eq!(resolved.convert_status, Some("변환실패"));
        assert_eq!(
            resolved.convert_reason.as_deref(),
            Some("unsupported_format")
        );
        assert_eq!(resolved.converted, None);

        let dir = key_dir(
            root,
            "6",
            Some(&ok_meta("6", SOURCE)),
            Some(&ok_convert(SOURCE, "#### 표\n")),
        );
        fs::write(dir.join("converted.md"), "#### 표\n").unwrap();
        let resolved = store.resolve(&link("6"), "").unwrap();
        assert_eq!(resolved.convert_status, Some("변환됨"));
        assert_eq!(resolved.converted.as_deref(), Some("#### 표\n"));
        assert_eq!(
            resolved.fields().last(),
            Some(&("변환상태", FieldValue::Text("변환됨")))
        );
    }

    #[test]
    fn resolve_rejects_damaged_converted_markdown() {
        let temp = tempfile::tempdir().unwrap();
        let store = AttachmentStore::open(temp.path()).unwrap();
        let dir = key_dir(
            temp.path(),
            "6",
            Some(&ok_meta("6", SOURCE)),
            Some(&ok_convert(SOURCE, "#### 표\n")),
        );
        let missing = store.resolve(&link("6"), "").unwrap_err();
        assert!(
            format!("{missing:#}").contains("converted.md"),
            "{missing:#}"
        );
        fs::write(dir.join("converted.md"), "#### 퓨\n").unwrap();
        let changed = store.resolve(&link("6"), "").unwrap_err();
        assert!(
            changed.to_string().contains("does not match"),
            "{changed:#}"
        );
        fs::write(dir.join("converted.md"), "#### 표\n\n").unwrap();
        assert!(store.resolve(&link("6"), "").is_err());
    }

    /// Python and serde_json with float_roundtrip agree at both sides of DBL_MAX.
    #[test]
    fn numeric_records_match_the_roundtrip_contract() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("record.json");
        let maximum = "179769313486231570814527423731704356798070567525844996598917476803157260780028538760589558632766878171540458953514382464234321326889464182768467546703537516986049910576551282076245490090389328944075868508455133942304583236903222948165808559332123348274797826204144723168738177180919299881250404026184124858368";
        for (token, accepted) in [
            ("1.7976931348623157e308", true),
            ("1.7976931348623158e308", true),
            ("1.79769313486231581e308", false),
            ("1.7976931348623159e308", false),
            (maximum, true),
        ] {
            for sign in ["", "-"] {
                fs::write(&path, format!("{{\"extra\":{sign}{token}}}")).unwrap();
                assert_eq!(read_record(&path).is_ok(), accepted, "{sign}{token}");
            }
        }
        for (token, expected) in [
            ("18446744073709551615", Some(i128::from(u64::MAX))),
            ("-9223372036854775808", Some(i128::from(i64::MIN))),
            ("18446744073709551616", None),
            ("-9223372036854775809", None),
            ("-0", None),
        ] {
            fs::write(&path, format!("{{\"n\":{token}}}")).unwrap();
            let record = read_record(&path).unwrap().unwrap();
            assert_eq!(as_integer(&record["n"]), expected, "{token}");
        }
        // Known integer fields keep the full u64 range without an f64 intermediate.
        let mut meta = serde_json::from_str::<Value>(&ok_meta("7", SOURCE)).unwrap();
        meta["size"] = u64::MAX.into();
        meta["attempts"] = u64::MAX.into();
        let dir = key_dir(temp.path(), "7", Some(&meta.to_string()), None);
        let record = read_record(&dir.join("meta.json")).unwrap().unwrap();
        assert!(MetaRecord::check(&record, "7").is_ok());
        let mut converted = serde_json::from_str::<Value>(&ok_convert(SOURCE, "x\n")).unwrap();
        converted["size"] = u64::MAX.into();
        assert!(ConvertRecord::check(converted.as_object().unwrap()).is_ok());
        let failed = serde_json::json!({"schema":1,"key":"7","url":"u","status":"failed",
            "reason":"http_404","http_status":u64::MAX,"attempts":u64::MAX,"fetched_at":"t"});
        assert!(MetaRecord::check(failed.as_object().unwrap(), "7").is_ok());
    }

    /// The accepted codes are exactly the lists of §3 and §4, written out here on purpose.
    #[test]
    fn failure_reason_sets_match_the_specification() {
        use std::collections::BTreeSet;
        let fetch: BTreeSet<_> = [
            "too_many_redirects",
            "redirect_off_host",
            "network_error",
            "too_large",
            "unexpected_encoding",
            "empty_body",
            "truncated",
            "html_error",
            "text_error",
        ]
        .into_iter()
        .collect();
        let convert: BTreeSet<_> = [
            "unsupported_format",
            "converter_error",
            "timeout",
            "empty_output",
            "output_too_large",
        ]
        .into_iter()
        .collect();
        assert_eq!(FETCH_REASONS.into_iter().collect::<BTreeSet<_>>(), fetch);
        assert_eq!(
            CONVERT_REASONS.into_iter().collect::<BTreeSet<_>>(),
            convert
        );
    }

    /// Every failure code of §3 and §4 is accepted.
    #[test]
    fn known_failure_reasons_are_accepted() {
        let temp = tempfile::tempdir().unwrap();
        let store = AttachmentStore::open(temp.path()).unwrap();
        for reason in FETCH_REASONS
            .iter()
            .copied()
            .chain(["http_404", "http_000"])
        {
            let meta = serde_json::json!({"schema": 1, "key": "9", "url": "u", "status": "failed",
                "reason": reason, "http_status": null, "fetched_at": "t", "attempts": 3});
            key_dir(temp.path(), "9", Some(&meta.to_string()), None);
            let resolved = store.resolve(&link("9"), "").unwrap();
            assert_eq!(resolved.source_reason.as_deref(), Some(reason));
        }
        for reason in CONVERT_REASONS {
            let convert = serde_json::json!({"schema": 1, "status": "failed",
                "source_sha256": SOURCE, "converter": "kordoc 1", "reason": reason});
            key_dir(
                temp.path(),
                "8",
                Some(&ok_meta("8", SOURCE)),
                Some(&convert.to_string()),
            );
            let resolved = store.resolve(&link("8"), "").unwrap();
            assert_eq!(resolved.convert_reason.as_deref(), Some(reason));
        }
    }

    /// A size that differs while the SHA-256 matches is still damage.
    #[test]
    fn converted_markdown_size_alone_is_checked() {
        let temp = tempfile::tempdir().unwrap();
        let store = AttachmentStore::open(temp.path()).unwrap();
        let text = "#### 표\n";
        let mut convert = serde_json::from_str::<Value>(&ok_convert(SOURCE, text)).unwrap();
        convert["size"] = (text.len() + 1).into();
        let dir = key_dir(
            temp.path(),
            "6",
            Some(&ok_meta("6", SOURCE)),
            Some(&convert.to_string()),
        );
        fs::write(dir.join("converted.md"), text).unwrap();
        let error = store.resolve(&link("6"), "").unwrap_err();
        assert!(error.to_string().contains("does not match"), "{error:#}");
    }

    /// A record that exists but cannot be read stops the build; only a missing file is a state.
    #[test]
    fn unreadable_records_are_errors() {
        let temp = tempfile::tempdir().unwrap();
        let store = AttachmentStore::open(temp.path()).unwrap();
        let dir = key_dir(temp.path(), "5", None, None);
        fs::create_dir(dir.join("meta.json")).unwrap();
        let error = store.resolve(&link("5"), "").unwrap_err();
        assert!(error.to_string().contains("failed to read"), "{error:#}");
        assert!(error.to_string().contains("meta.json"), "{error:#}");

        let dir = key_dir(temp.path(), "4", Some(&ok_meta("4", SOURCE)), None);
        fs::create_dir(dir.join("convert.json")).unwrap();
        let error = store.resolve(&link("4"), "").unwrap_err();
        assert!(error.to_string().contains("convert.json"), "{error:#}");

        // A file in place of the shard directory is not a missing record either.
        fs::write(temp.path().join("003"), "").unwrap();
        assert!(store.resolve(&link("3"), "").is_err());
    }

    #[test]
    fn open_requires_a_directory() {
        let temp = tempfile::tempdir().unwrap();
        assert!(AttachmentStore::open(temp.path().join("missing")).is_err());
    }

    /// Each damaged record of the §2 table stops the build.
    #[test]
    fn invalid_records_are_errors() {
        let ok = serde_json::from_str::<Value>(&ok_meta("7", SOURCE)).unwrap();
        let failed = serde_json::json!({"schema": 1, "key": "7", "url": "u", "status": "failed",
            "reason": "http_404", "http_status": null, "fetched_at": "t", "attempts": 3});
        let mut cases: Vec<(String, String)> = Vec::new();
        let mut meta_case = |name: &str, base: &Value, field: &str, value: Option<Value>| {
            let mut record = base.clone();
            match value {
                Some(value) => record[field] = value,
                None => {
                    record.as_object_mut().unwrap().remove(field);
                }
            }
            cases.push((name.to_owned(), record.to_string()));
        };
        meta_case("schema 2", &ok, "schema", Some(2.into()));
        meta_case("schema bool", &ok, "schema", Some(true.into()));
        meta_case("schema float", &ok, "schema", Some(1.0.into()));
        meta_case("schema string", &ok, "schema", Some("1".into()));
        meta_case("key differs", &ok, "key", Some("8".into()));
        meta_case("url number", &ok, "url", Some(1.into()));
        meta_case("status unknown", &ok, "status", Some("done".into()));
        meta_case(
            "sha upper",
            &ok,
            "sha256",
            Some(SOURCE.to_uppercase().into()),
        );
        meta_case("sha short", &ok, "sha256", Some("ab".into()));
        meta_case("size zero", &ok, "size", Some(0.into()));
        meta_case("size bool", &ok, "size", Some(true.into()));
        meta_case("format unknown", &ok, "format", Some("hwp".into()));
        meta_case("fetched_at missing", &ok, "fetched_at", None);
        meta_case("attempts zero", &ok, "attempts", Some(0.into()));
        meta_case("reason empty", &failed, "reason", Some("".into()));
        meta_case("reason missing", &failed, "reason", None);
        meta_case("reason unknown", &failed, "reason", Some("blocked".into()));
        meta_case(
            "reason http 2 digits",
            &failed,
            "reason",
            Some("http_40".into()),
        );
        meta_case(
            "reason http 4 digits",
            &failed,
            "reason",
            Some("http_4040".into()),
        );
        meta_case(
            "reason http letters",
            &failed,
            "reason",
            Some("http_4x4".into()),
        );
        meta_case("reason case", &failed, "reason", Some("HTML_ERROR".into()));
        meta_case(
            "http_status string",
            &failed,
            "http_status",
            Some("404".into()),
        );
        meta_case("http_status missing", &failed, "http_status", None);
        meta_case("attempts negative", &failed, "attempts", Some((-1).into()));
        cases.push(("not object".into(), "[]".into()));
        cases.push(("not json".into(), "{".into()));
        cases.push((
            "duplicate key".into(),
            ok_meta("7", SOURCE).replacen('{', r#"{"extra": 1, "extra": 2, "#, 1),
        ));
        for (name, meta) in cases {
            let temp = tempfile::tempdir().unwrap();
            let store = AttachmentStore::open(temp.path()).unwrap();
            key_dir(temp.path(), "7", Some(&meta), None);
            assert!(store.resolve(&link("7"), "").is_err(), "{name}: {meta}");
        }

        let convert = serde_json::from_str::<Value>(&ok_convert(SOURCE, "x\n")).unwrap();
        let convert_failed = serde_json::json!({"schema": 1, "status": "failed",
            "source_sha256": SOURCE, "converter": "kordoc 1", "reason": "timeout"});
        let mut cases: Vec<(String, String)> = Vec::new();
        let mut convert_case = |name: &str, base: &Value, field: &str, value: Option<Value>| {
            let mut record = base.clone();
            match value {
                Some(value) => record[field] = value,
                None => {
                    record.as_object_mut().unwrap().remove(field);
                }
            }
            cases.push((name.to_owned(), record.to_string()));
        };
        convert_case("schema 0", &convert, "schema", Some(0.into()));
        convert_case("status unknown", &convert, "status", Some("skipped".into()));
        convert_case(
            "source sha bad",
            &convert,
            "source_sha256",
            Some("x".into()),
        );
        convert_case("sha bad", &convert, "sha256", Some(1.into()));
        convert_case("size zero", &convert, "size", Some(0.into()));
        convert_case("converter missing", &convert, "converter", None);
        convert_case("reason empty", &convert_failed, "reason", Some("".into()));
        convert_case(
            "reason unknown",
            &convert_failed,
            "reason",
            Some("crashed".into()),
        );
        convert_case(
            "reason of fetch",
            &convert_failed,
            "reason",
            Some("html_error".into()),
        );
        convert_case(
            "converter number",
            &convert_failed,
            "converter",
            Some(1.into()),
        );
        cases.push((
            "duplicate status".into(),
            ok_convert(SOURCE, "x\n").replacen('{', r#"{"status": "ok", "#, 1),
        ));
        for (name, record) in cases {
            let temp = tempfile::tempdir().unwrap();
            let store = AttachmentStore::open(temp.path()).unwrap();
            let dir = key_dir(temp.path(), "7", Some(&ok_meta("7", SOURCE)), Some(&record));
            fs::write(dir.join("converted.md"), "x\n").unwrap();
            assert!(store.resolve(&link("7"), "").is_err(), "{name}: {record}");
        }
    }

    #[test]
    fn extra_fields_are_ignored() {
        let temp = tempfile::tempdir().unwrap();
        let store = AttachmentStore::open(temp.path()).unwrap();
        let mut meta = serde_json::from_str::<Value>(&ok_meta("8", SOURCE)).unwrap();
        meta["extra"] = serde_json::json!({"nested": [1, 2]});
        key_dir(temp.path(), "8", Some(&meta.to_string()), None);
        assert_eq!(
            store.resolve(&link("8"), "").unwrap().convert_status,
            Some("미변환")
        );
    }

    #[test]
    fn resolve_all_is_none_without_a_store() {
        assert_eq!(resolve_all(None, [("a", "b")]).unwrap(), None);
    }
}
