//! `--attachments-dir` at the laws compiler boundary (pipeline#13).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

#[path = "../../git-writer/tests/fixtures/attachment_cache.rs"]
mod attachment_cache;

use attachment_cache::*;

/// A law whose 별표 links cover every state of the attachment fixture.
fn law_xml() -> String {
    let unit = |number: &str, kind: &str, title: &str, file: &str, pdf: &str| {
        format!(
            "<별표단위><별표번호>{number}</별표번호><별표가지번호>00</별표가지번호><별표구분>{kind}</별표구분><별표제목>{title}</별표제목><별표서식파일링크>{file}</별표서식파일링크><별표서식PDF파일링크>{pdf}</별표서식PDF파일링크></별표단위>"
        )
    };
    let units = [
        unit("0001", "별표", "수수료", &link(CONVERTED), ""),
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
        "<법령><기본정보><법령ID>090001</법령ID><공포일자>20240102</공포일자><공포번호>503</공포번호><법종구분>법률</법종구분><법령명_한글>첨부법</법령명_한글><시행일자>20240301</시행일자><제개정구분명>일부개정</제개정구분명></기본정보><조문><조문단위><조문번호>1</조문번호><조문내용>제1조 원문</조문내용></조문단위></조문><부칙><부칙단위><부칙내용>이 법은 2024년 3월 1일부터 시행한다.</부칙내용></부칙단위></부칙><별표>{units}</별표></법령>"
    )
}

/// The cache, the attachment cache and the temporary directory of one test.
struct Fixture {
    temp: tempfile::TempDir,
    cache: PathBuf,
    attachments: PathBuf,
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir_all(cache.join("detail")).unwrap();
    fs::write(cache.join("detail/503.xml"), law_xml()).unwrap();
    let attachments = temp.path().join("attachments");
    write_attachment_cache(&attachments);
    Fixture {
        temp,
        cache,
        attachments,
    }
}

fn compile(cache: &Path, output: &Path, extra: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_legalize-kr-compiler"))
        .arg(cache)
        .arg("-o")
        .arg(output)
        .args(extra)
        .output()
        .unwrap()
}

fn git_show(bare: &Path, object: &str) -> String {
    let output = Command::new("git")
        .arg("--git-dir")
        .arg(bare)
        .args(["show", object])
        .output()
        .unwrap();
    assert!(output.status.success(), "git show {object}");
    String::from_utf8(output.stdout).unwrap()
}

/// The body that the default build commits.
fn default_body(fixture: &Fixture, attachments: bool) -> String {
    let output = fixture
        .temp
        .path()
        .join(format!("default-{attachments}.git"));
    let mut extra = Vec::new();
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
    git_show(&output, "HEAD:kr/첨부법/법률.md")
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

/// The appended section from `## 첨부` to the end.
fn attachment_section(markdown: &str) -> &str {
    &markdown[markdown.find("\n## 첨부\n").unwrap()..]
}

const EXPECTED_SECTION: &str = "\n## 첨부\n\n### 수수료\n\n#### 수수료 표\n\n| 구분 | 금액 |\n| --- | --- |\n| 신청 | 1,000원 |\n\n### 서식 0008\n\n서식 본문 둘째 줄\n\n```\n# 울타리 안\n```\n";

#[test]
fn default_build_renders_attachment_state_and_section() {
    let fixture = fixture();
    let plain = default_body(&fixture, false);
    let markdown = default_body(&fixture, true);
    assert!(!plain.contains("원문상태"));
    assert!(!plain.contains("## 첨부"));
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
        "- 별표번호: '0001'\n  별표가지번호: '00'\n  별표구분: 별표\n  제목: 수수료\n  파일링크: {}\n  원문키: '1001'\n  원문상태: 수집됨\n  원문sha256: {}\n  원문크기: 16\n  원문형식: pdf\n  변환상태: 변환됨\n",
        link(CONVERTED),
        git_writer::date_index::sha256(b"%PDF-1.7 fixture"),
    );
    assert!(block.contains(&converted), "{block}");
    for expected in [
        "  원문키: '1002'\n  원문상태: 수집됨\n",
        "  원문형식: zip\n  변환상태: 변환실패\n  변환실패사유: unsupported_format\n",
        "  원문형식: ole\n  변환상태: 미변환\n",
        "  원문키: '1004'\n  원문상태: 수집실패\n  원문실패사유: html_error\n",
        "  원문키: '1005'\n  원문상태: 미수집\n",
        "  원문형식: gif\n  변환상태: 미변환\n",
        "  파일링크: https://www.law.go.kr/LSW/flDownload.do?flSeq=12a\n  원문상태: 링크오류\n",
        "  원문키: '7'\n  원문상태: 수집됨\n",
    ] {
        assert!(block.contains(expected), "{expected}\n{block}");
    }
    assert_eq!(block.matches("원문상태:").count(), 8);
    assert!(!block.contains("원문크기: '"));
}

#[test]
fn enforcement_build_has_the_default_attachment_entries_and_section() {
    let fixture = fixture();
    let expected = default_body(&fixture, true);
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
    let markdown = git_show(
        &output,
        &format!(
            "{}:{}",
            body["commit_sha"].as_str().unwrap(),
            body["path"].as_str().unwrap()
        ),
    );
    assert_eq!(attachment_block(&markdown), attachment_block(&expected));
    assert_eq!(attachment_section(&markdown), attachment_section(&expected));
    assert!(markdown.ends_with(EXPECTED_SECTION));
}

/// Damaged cache files and a missing cache root stop the build.
#[test]
fn damaged_attachment_cache_is_a_build_error() {
    let fixture = fixture();
    let run = |name: &str| {
        let output = fixture.temp.path().join(format!("{name}.git"));
        compile(
            &fixture.cache,
            &output,
            &[
                "--attachments-dir".as_ref(),
                fixture.attachments.as_os_str(),
            ],
        )
    };
    let key_dir = fixture.attachments.join("001").join(CONVERTED);

    fs::write(key_dir.join("converted.md"), "다른 내용\n").unwrap();
    let result = run("mismatch");
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("does not match convert.json"));

    write_attachment_cache(&fixture.attachments);
    fs::write(key_dir.join("meta.json"), "{\"schema\": 1, \"schema\": 1}").unwrap();
    let result = run("duplicate");
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("duplicate key"));

    let missing = fixture.temp.path().join("missing");
    let result = compile(
        &fixture.cache,
        &fixture.temp.path().join("missing.git"),
        &["--attachments-dir".as_ref(), missing.as_os_str()],
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("not a directory"));
}

/// `--validate` resolves the attachments without rendering and fails on damage.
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
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("invalid attachment cache"), "{stderr}");
    assert!(stderr.contains("convert.json"), "{stderr}");
    assert!(result.stdout.is_empty());
}

/// The render chunk holds 500 entries, so 501 laws send the last one through the prefetch
/// thread. Every committed body, the last one included, carries the attachment section.
#[test]
fn every_render_chunk_uses_the_attachment_store() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir_all(cache.join("detail")).unwrap();
    for number in 1..=501 {
        let xml = format!(
            "<법령><기본정보><법령ID>{number:06}</법령ID><공포일자>20240102</공포일자><공포번호>{number}</공포번호><법종구분>법률</법종구분><법령명_한글>청크시험법{number:03}</법령명_한글><시행일자>20240301</시행일자></기본정보><조문><조문단위><조문번호>1</조문번호><조문내용>제1조 원문</조문내용></조문단위></조문><별표><별표단위><별표번호>0001</별표번호><별표구분>별표</별표구분><별표제목>수수료</별표제목><별표서식파일링크>{}</별표서식파일링크></별표단위></별표></법령>",
            link(CONVERTED)
        );
        fs::write(cache.join(format!("detail/{number}.xml")), xml).unwrap();
    }
    let attachments = temp.path().join("attachments");
    write_attachment_cache(&attachments);
    let bare = temp.path().join("chunks.git");
    let result = compile(
        &cache,
        &bare,
        &["--attachments-dir".as_ref(), attachments.as_os_str()],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let listed = Command::new("git")
        .arg("--git-dir")
        .arg(&bare)
        .args(["ls-tree", "-r", "-z", "--name-only", "HEAD", "kr"])
        .output()
        .unwrap();
    assert_eq!(
        listed
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .count(),
        501
    );
    let missing = Command::new("git")
        .arg("--git-dir")
        .arg(&bare)
        .args(["grep", "-L", "-F", "## 첨부", "HEAD", "--", "kr"])
        .output()
        .unwrap();
    assert!(
        missing.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&missing.stdout)
    );
}
