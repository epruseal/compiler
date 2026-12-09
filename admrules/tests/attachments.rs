//! `--attachments-dir` at the administrative rule compiler boundary (pipeline#13).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

#[path = "../../git-writer/tests/fixtures/attachment_cache.rs"]
mod attachment_cache;

use attachment_cache::*;

/// A rule whose 별표 links cover every state of the attachment fixture.
fn rule_xml() -> String {
    let unit = |number: &str, kind: &str, title: &str, file: &str, pdf: &str| {
        format!(
            "<별표단위><별표번호>{number}</별표번호><별표가지번호>00</별표가지번호><별표구분>{kind}</별표구분><별표제목><![CDATA[{title}]]></별표제목><별표서식파일링크>{file}</별표서식파일링크><별표서식PDF파일링크>{pdf}</별표서식PDF파일링크></별표단위>"
        )
    };
    let units = [
        unit("0001", "별표", "수수료\n표", &link(CONVERTED), ""),
        unit("0002", "별표", "실패", &link(CONVERT_FAILED), ""),
        unit("0003", "별지", "미변환", &link(UNCONVERTED), ""),
        unit("0004", "별표", "수집 실패", &link(FETCH_FAILED), ""),
        unit("0005", "별표", "미수집", &link(NOT_FETCHED), ""),
        unit("0006", "별표", "낡은 변환", &link(STALE), ""),
        unit("0007", "별표", "링크 오류", LINK_ERROR, ""),
        unit("0008", "서식", "", "", &link(CONVERTED_SECOND)),
    ]
    .concat();
    format!(
        "<AdmRulService><행정규칙ID>ABC</행정규칙ID><행정규칙일련번호>123</행정규칙일련번호><행정규칙명>첨부 지침</행정규칙명><행정규칙종류>고시</행정규칙종류><소관부처명>행정안전부</소관부처명><기관코드>1741000</기관코드><발령번호>제2024-1호</발령번호><발령일자>20240504</발령일자><시행일자>20240505</시행일자><제개정구분명>일부개정</제개정구분명><제개정구분코드>200402</제개정구분코드><현행연혁구분>현행</현행연혁구분><조문내용>제1조 목적</조문내용><별표>{units}</별표></AdmRulService>"
    )
}

struct Fixture {
    temp: tempfile::TempDir,
    cache: PathBuf,
    attachments: PathBuf,
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    fs::write(cache.join("123.xml"), rule_xml()).unwrap();
    let attachments = temp.path().join("attachments");
    write_attachment_cache(&attachments);
    Fixture {
        temp,
        cache,
        attachments,
    }
}

fn compile(cache: &Path, output: &Path, extra: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
        .arg(cache)
        .arg("-o")
        .arg(output)
        .args(extra)
        .output()
        .unwrap()
}

/// The single rule file of a Markdown tree.
fn tree_markdown(root: &Path) -> String {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(dir).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "md")
                && path.file_name().is_some_and(|name| name != "README.md")
            {
                found.push(path);
            }
        }
    }
    assert_eq!(found.len(), 1, "{found:?}");
    fs::read_to_string(&found[0]).unwrap()
}

/// The rule file of the default tree build.
fn default_markdown(fixture: &Fixture, attachments: bool) -> String {
    let output = fixture.temp.path().join(format!("tree-{attachments}"));
    let mut extra = vec!["--tree".as_ref()];
    if attachments {
        extra.push("--attachments-dir".as_ref());
        extra.push(fixture.attachments.as_os_str());
    }
    let result = compile(&fixture.cache, &output, &extra);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    tree_markdown(&output)
}

/// The `첨부파일:` block of the frontmatter.
fn attachment_block(markdown: &str) -> &str {
    let start = markdown.find("\n첨부파일:\n").unwrap() + 1;
    let rest = &markdown[start..];
    let end = rest
        .match_indices('\n')
        .map(|(index, _)| index + 1)
        .find(|index| {
            rest[*index..]
                .chars()
                .next()
                .is_some_and(|first| first != ' ' && first != '-')
        })
        .unwrap();
    &rest[..end]
}

fn attachment_section(markdown: &str) -> &str {
    &markdown[markdown.find("\n## 첨부\n").unwrap()..]
}

const EXPECTED_SECTION: &str = "\n## 첨부\n\n### 수수료 표\n\n#### 수수료 표\n\n| 구분 | 금액 |\n| --- | --- |\n| 신청 | 1,000원 |\n\n### 서식 0008\n\n서식 본문 둘째 줄\n\n```\n# 울타리 안\n```\n";

#[test]
fn default_build_renders_attachment_state_and_section() {
    let fixture = fixture();
    let plain = default_markdown(&fixture, false);
    let markdown = default_markdown(&fixture, true);
    assert!(!plain.contains("원문상태"));
    let body = |text: &str| text.split_once("\n---\n\n").unwrap().1.to_owned();
    assert_eq!(
        body(&markdown),
        format!(
            "{}\n{EXPECTED_SECTION}",
            body(&plain).trim_end_matches('\n')
        )
    );

    let block = attachment_block(&markdown);
    let converted = format!(
        "- 별표번호: '0001'\n  별표가지번호: '00'\n  별표구분: '별표'\n  제목: \"수수료\\n표\"\n  파일링크: '{}'\n  원문키: '1001'\n  원문상태: '수집됨'\n  원문sha256: '{}'\n  원문크기: 16\n  원문형식: 'pdf'\n  변환상태: '변환됨'\n",
        link(CONVERTED),
        git_writer::date_index::sha256(b"%PDF-1.7 fixture"),
    );
    assert!(block.contains(&converted), "{block}");
    for expected in [
        "  원문형식: 'zip'\n  변환상태: '변환실패'\n  변환실패사유: 'unsupported_format'\n",
        "  원문키: '1004'\n  원문상태: '수집실패'\n  원문실패사유: 'html_error'\n",
        "  원문키: '1005'\n  원문상태: '미수집'\n",
        "  원문형식: 'gif'\n  변환상태: '미변환'\n",
        "  파일링크: 'https://www.law.go.kr/LSW/flDownload.do?flSeq=12a'\n  원문상태: '링크오류'\n",
    ] {
        assert!(block.contains(expected), "{expected}\n{block}");
    }
    assert_eq!(block.matches("원문상태:").count(), 8);
}

#[test]
fn enforcement_build_has_the_default_attachment_entries_and_section() {
    let fixture = fixture();
    let expected = default_markdown(&fixture, true);
    let output = fixture.temp.path().join("enforcement.git");
    let manifest = fixture.temp.path().join("index.json");
    let result = compile(
        &fixture.cache,
        &output,
        &[
            "--commit-date-basis".as_ref(),
            "enforcement".as_ref(),
            "--manifest".as_ref(),
            manifest.as_os_str(),
            "--attachments-dir".as_ref(),
            fixture.attachments.as_os_str(),
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let index: Value = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    let body = &index["date_index"]["revisions"][0]["body"];
    let shown = Command::new("git")
        .arg("--git-dir")
        .arg(&output)
        .arg("show")
        .arg(format!(
            "{}:{}",
            body["commit_sha"].as_str().unwrap(),
            body["path"].as_str().unwrap()
        ))
        .output()
        .unwrap();
    assert!(shown.status.success());
    let markdown = String::from_utf8(shown.stdout).unwrap();
    assert_eq!(attachment_block(&markdown), attachment_block(&expected));
    assert_eq!(attachment_section(&markdown), attachment_section(&expected));
    assert!(markdown.ends_with(EXPECTED_SECTION));
}

#[test]
fn damaged_attachment_cache_is_a_build_error() {
    let fixture = fixture();
    let key_dir = fixture.attachments.join("002").join(CONVERT_FAILED);
    fs::write(key_dir.join("convert.json"), "{\"schema\": 1,").unwrap();
    let result = compile(
        &fixture.cache,
        &fixture.temp.path().join("tree"),
        &[
            "--tree".as_ref(),
            "--attachments-dir".as_ref(),
            fixture.attachments.as_os_str(),
        ],
    );
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("invalid attachment JSON"), "{stderr}");
    assert!(stderr.contains("convert.json"), "{stderr}");
}

/// `--validate` renders the entries with the store, so a damaged cache fails it.
#[test]
fn validate_checks_the_attachment_cache() {
    let fixture = fixture();
    let validate = |name: &str| {
        compile(
            &fixture.cache,
            &fixture.temp.path().join(name),
            &[
                "--validate".as_ref(),
                "--attachments-dir".as_ref(),
                fixture.attachments.as_os_str(),
            ],
        )
    };
    let result = validate("sound");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let key_dir = fixture.attachments.join("006").join(STALE);
    fs::write(key_dir.join("convert.json"), "[]").unwrap();
    let result = validate("damaged");
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("convert.json"));
}

fn git(bare: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("--git-dir")
        .arg(bare)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// The full bare build renders both the history entry and the current snapshot with the store.
/// The snapshot then equals the history body, so no current-tree commit follows.
#[test]
fn bare_build_and_current_snapshot_render_attachments() {
    let fixture = fixture();
    fs::write(
        fixture.cache.join("current_snapshot.json"),
        serde_json::json!({"schema_version": 1, "observed_on": "2026-10-09", "rules": {"ABC": "123"}})
            .to_string(),
    )
    .unwrap();
    let expected = default_markdown(&fixture, true);
    let bare = fixture.temp.path().join("full.git");
    let result = compile(
        &fixture.cache,
        &bare,
        &[
            "--attachments-dir".as_ref(),
            fixture.attachments.as_os_str(),
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let files = git(&bare, &["ls-tree", "-r", "-z", "--name-only", "HEAD"]);
    let files: Vec<_> = files
        .split_terminator('\0')
        .filter(|path| *path != "README.md")
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let head = git(&bare, &["show", &format!("HEAD:{}", files[0])]);
    assert_eq!(head, expected);
    assert!(head.ends_with(EXPECTED_SECTION));
    let subjects = git(&bare, &["log", "--format=%s"]);
    assert!(!subjects.contains("현행 트리 생성"), "{subjects}");
}

/// The date index body of the single revision in `<output>.date-index.json`.
fn index_body(output: &Path) -> Value {
    let mut path = output.as_os_str().to_os_string();
    path.push(".date-index.json");
    let index: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let revisions = index["date_index"]["revisions"].as_array().unwrap();
    assert_eq!(revisions.len(), 1, "{index}");
    revisions[0]["body"].clone()
}

/// The date plan of a tree build renders with the store, so its inline body is the tree file.
#[test]
fn tree_date_index_keeps_the_body_with_attachments() {
    let fixture = fixture();
    let markdown = default_markdown(&fixture, true);
    let body = index_body(&fixture.temp.path().join("tree-true"));
    assert_eq!(body["kind"], "inline", "{body}");
    assert_eq!(body["text"].as_str(), Some(markdown.as_str()));
}

/// The date plan of a bare build renders with the store, so the index points at the commit.
#[test]
fn bare_date_index_points_at_the_committed_body_with_attachments() {
    let fixture = fixture();
    let bare = fixture.temp.path().join("probe.git");
    let result = compile(
        &fixture.cache,
        &bare,
        &[
            "--limit".as_ref(),
            "1".as_ref(),
            "--attachments-dir".as_ref(),
            fixture.attachments.as_os_str(),
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let body = index_body(&bare);
    assert_eq!(body["kind"], "git", "{body}");
    let shown = Command::new("git")
        .arg("--git-dir")
        .arg(&bare)
        .arg("show")
        .arg(format!("HEAD:{}", body["path"].as_str().unwrap()))
        .output()
        .unwrap();
    let head = String::from_utf8(shown.stdout).unwrap();
    assert!(head.ends_with(EXPECTED_SECTION));
    assert_eq!(
        body["sha256"].as_str(),
        Some(git_writer::date_index::sha256(head.as_bytes()).as_str())
    );
}

/// The enforcement validation renders only the date plan, which must read the store.
#[test]
fn enforcement_validate_checks_the_attachment_cache() {
    let fixture = fixture();
    let validate = |name: &str| {
        let manifest = fixture.temp.path().join(format!("{name}.json"));
        compile(
            &fixture.cache,
            &fixture.temp.path().join(name),
            &[
                "--commit-date-basis".as_ref(),
                "enforcement".as_ref(),
                "--validate".as_ref(),
                "--manifest".as_ref(),
                manifest.as_os_str(),
                "--attachments-dir".as_ref(),
                fixture.attachments.as_os_str(),
            ],
        )
    };
    let result = validate("sound");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let key_dir = fixture.attachments.join("006").join(STALE);
    fs::write(key_dir.join("convert.json"), "[]").unwrap();
    let result = validate("damaged");
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("convert.json"));
}
