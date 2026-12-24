//! Byte parity of law Markdown with the Python `laws.converter.law_to_markdown`.
//!
//! The empty-body allowlist of the Python converter has no Rust counterpart, so the fixture
//! has articles and 부칙 (pipeline#13 §8).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "../../git-writer/tests/fixtures/attachment_cache.rs"]
mod attachment_cache;

use attachment_cache::*;

const MST: &str = "253527";

/// A law with a structure heading, articles with 항, 호 and 목, a 부칙, and 별표 links.
fn law_xml(attachments: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<법령>
  <기본정보>
    <법령ID>009999</법령ID>
    <공포일자>20240102</공포일자>
    <공포번호>12345</공포번호>
    <법종구분>법률</법종구분>
    <법종구분코드>A0002</법종구분코드>
    <법령명_한글><![CDATA[첨부 시험법]]></법령명_한글>
    <시행일자>20240301</시행일자>
    <제개정구분명>일부개정</제개정구분명>
    <법령분류명>일반행정</법령분류명>
    <연락부서><부서단위><소관부처명>법무부</소관부처명></부서단위></연락부서>
  </기본정보>
  <조문>
    <조문단위>
      <조문번호>1</조문번호>
      <조문여부>전문</조문여부>
      <조문내용><![CDATA[제1장 총칙]]></조문내용>
    </조문단위>
    <조문단위>
      <조문번호>1</조문번호>
      <조문여부>조문</조문여부>
      <조문제목><![CDATA[목적]]></조문제목>
      <조문내용><![CDATA[제1조(목적) 이 법은 [별표 1](수수료)를 정한다.]]></조문내용>
      <항>
        <항번호><![CDATA[①]]></항번호>
        <항내용><![CDATA[① 첫 항이다.]]></항내용>
        <호>
          <호번호><![CDATA[1.]]></호번호>
          <호내용><![CDATA[1.  첫  호]]></호내용>
          <목>
            <목번호><![CDATA[가.]]></목번호>
            <목내용><![CDATA[가. 첫 목]]></목내용>
          </목>
        </호>
      </항>
      <항>
        <항번호><![CDATA[②]]></항번호>
        <항내용><![CDATA[② 둘째 항이다.]]></항내용>
      </항>
      <조문참고자료><![CDATA[[법률 제8372호 부칙 제3조에 의하여 2007년 6월 30일까지 시행됨]]]></조문참고자료>
    </조문단위>
    <조문단위>
      <조문번호>2</조문번호>
      <조문여부>조문</조문여부>
      <조문제목><![CDATA[감면]]></조문제목>
      <조문내용><![CDATA[제2조(감면) 2030년에 시행할 글이다.]]></조문내용>
      <조문참고자료><![CDATA[[전문개정 2023.1.2]]]>
		<![CDATA[]]>
		<![CDATA[[부칙 단서에 따라 2029.12.31까지는 아래의 내용으로 시행됨.]]>
		<![CDATA[]]>
		<![CDATA[　< 아 래 >]]>
		<![CDATA[　제2조(감면) 가·나를 [별표 1](수수료)로 감면한다.]]]></조문참고자료>
      <항>
        <항번호><![CDATA[①]]></항번호>
        <항내용><![CDATA[① 2030년에 시행할 항이다.]]></항내용>
        <호>
          <호번호><![CDATA[1.]]></호번호>
          <호내용><![CDATA[1. 2030년에 시행할 호]]></호내용>
        </호>
      </항>
    </조문단위>
    <조문단위>
      <조문번호>2</조문번호>
      <조문가지번호>2</조문가지번호>
      <조문여부>조문</조문여부>
      <조문내용><![CDATA[제2조의2 삭제 <2024.1.2>]]></조문내용>
      <조문참고자료><![CDATA[[시행일] 아래의 내용은 2030년 1월 1일부터 시행한다.]]></조문참고자료>
    </조문단위>
  </조문>
  <부칙>
    <부칙단위>
      <부칙공포일자>20240102</부칙공포일자>
      <부칙공포번호>12345</부칙공포번호>
      <부칙내용><![CDATA[
        부칙 <제12345호, 2024.1.2>
          이 법은 공포한 날부터 시행한다.]]></부칙내용>
    </부칙단위>
  </부칙>
  <별표>{attachments}
  </별표>
</법령>
"#
    )
}

/// One `<별표단위>` with a file link and a PDF link.
fn unit(number: &str, kind: &str, title: &str, file: &str, pdf: &str) -> String {
    format!(
        "\n    <별표단위>\n      <별표번호>{number}</별표번호>\n      <별표가지번호>00</별표가지번호>\n      <별표구분>{kind}</별표구분>\n      <별표제목><![CDATA[{title}]]></별표제목>\n      <별표서식파일링크>{file}</별표서식파일링크>\n      <별표서식PDF파일링크>{pdf}</별표서식PDF파일링크>\n    </별표단위>"
    )
}

/// The 별표 units of the attachment fixture, one per state of §5.
fn fixture_units() -> String {
    [
        unit("0001", "별표", "수수료", &link(CONVERTED), &link("9")),
        unit("0002", "별표", "실패", &link(CONVERT_FAILED), ""),
        unit("0003", "별지", "미변환 서식", &link(UNCONVERTED), ""),
        unit("0004", "별표", "수집 실패", &link(FETCH_FAILED), ""),
        unit("0089", "별표", "미수집", &link(NOT_FETCHED), ""),
        unit("12", "별표", "낡은 변환", &link(STALE), ""),
        unit("0007", "별표", "링크 오류", LINK_ERROR, ""),
        unit("0008", "서식", "", "", &link(CONVERTED_SECOND)),
    ]
    .concat()
}

/// Writes the law cache and returns its root.
fn write_cache(temp: &Path, attachments: &str) -> PathBuf {
    let cache = temp.join("cache");
    fs::create_dir_all(cache.join("detail")).unwrap();
    fs::write(
        cache.join("detail").join(format!("{MST}.xml")),
        law_xml(attachments),
    )
    .unwrap();
    cache
}

/// Builds the bare repository and returns the one law file of HEAD.
fn rust_markdown(temp: &Path, cache: &Path, attachments_dir: Option<&Path>) -> String {
    let bare = temp.join("out.git");
    let mut command = Command::new(env!("CARGO_BIN_EXE_legalize-kr-compiler"));
    command.arg(cache).arg("-o").arg(&bare);
    if let Some(dir) = attachments_dir {
        command.arg("--attachments-dir").arg(dir);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let files = git(&bare, &["ls-tree", "-r", "-z", "--name-only", "HEAD", "kr"]);
    let files: Vec<_> = files.split_terminator('\0').collect();
    assert_eq!(files.len(), 1, "{files:?}");
    git(&bare, &["show", &format!("HEAD:{}", files[0])])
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

/// Renders the cached law with the Python converter.
fn python_markdown(pipeline: &Path, cache: &Path, attachments_dir: Option<&Path>) -> String {
    let script = r#"
import sys
from laws import api_client, converter
if len(sys.argv) > 2:
    from core import attachments
    attachments.configure_rendering(sys.argv[2])
detail = api_client.get_law_detail(sys.argv[1])
sys.stdout.write(converter.law_to_markdown(detail))
"#;
    let mut command =
        Command::new(std::env::var("PYTHON").unwrap_or_else(|_| "python".to_string()));
    command
        .arg("-c")
        .arg(script)
        .arg(MST)
        .env("PYTHONPATH", pipeline)
        .env("LEGALIZE_CACHE_DIR", cache);
    if let Some(dir) = attachments_dir {
        command.arg(dir);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn pipeline_dir() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("LEGALIZE_PIPELINE_ROOT") {
        return Some(PathBuf::from(path));
    }
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let mut candidates = vec![repo_root.join("legalize-pipeline")];
    if let Some(parent) = repo_root.parent() {
        candidates.push(parent.join("legalize-pipeline"));
    }
    candidates
        .into_iter()
        .find(|path| path.join("laws").is_dir())
}

/// An article whose own text applies later also shows the text in force, after its last paragraph.
/// A note with only one of the two phrases stays out of the document.
#[test]
fn article_note_with_the_text_in_force_follows_the_article() {
    let temp = tempfile::tempdir().unwrap();
    let cache = write_cache(temp.path(), "");
    let actual = rust_markdown(temp.path(), &cache, None);
    assert!(!actual.contains("제8372호"));
    assert!(!actual.contains("[시행일]"));
    let expected = "\
##### 제2조 (감면)

2030년에 시행할 글이다.

**①** 2030년에 시행할 항이다.

  1\\. 2030년에 시행할 호

[전문개정 2023.1.2]

[부칙 단서에 따라 2029.12.31까지는 아래의 내용으로 시행됨.

< 아 래 >

제2조(감면) 가ㆍ나를 \\[별표 1](수수료)로 감면한다.]

##### 제2조의2

삭제 <2024.1.2>
";
    assert!(actual.contains(expected), "{actual}");
}

/// Python reads each line end of the XML as LF. The two layouts of the note, one CDATA section or one
/// for each line, give the same document for LF, CRLF and CR.
#[test]
fn line_ends_of_the_article_note_do_not_change_the_document() {
    let temp = tempfile::tempdir().unwrap();
    let cache = write_cache(temp.path(), "");
    let detail = cache.join("detail").join(format!("{MST}.xml"));
    let xml = fs::read_to_string(&detail).unwrap();
    let expected = rust_markdown(temp.path(), &cache, None);

    let start = xml.find("<조문참고자료><![CDATA[[전문개정").unwrap();
    let end = start + xml[start..].find("</조문참고자료>").unwrap();
    let sections = &xml[start..end];
    let one_section = sections.replace("]]>\n\t\t<![CDATA[", "\n\t\t");
    assert_eq!(one_section.matches("CDATA").count(), 1);
    for note in [sections, &one_section] {
        for line_end in ["\n", "\r\n", "\r"] {
            let note = note.replace('\n', line_end);
            fs::write(&detail, [&xml[..start], &note, &xml[end..]].concat()).unwrap();
            let build = tempfile::tempdir().unwrap();
            assert_eq!(
                rust_markdown(build.path(), &cache, None),
                expected,
                "{note:?}"
            );
            if let Some(pipeline) = pipeline_dir() {
                assert_eq!(python_markdown(&pipeline, &cache, None), expected);
            }
        }
    }
}

/// The baseline of §8: without attachments the Python and Rust outputs are the same.
#[test]
fn law_without_attachment_rendering_matches_python() {
    let Some(pipeline) = pipeline_dir() else {
        eprintln!("skipping Python parity test: legalize-pipeline checkout not found");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let cache = write_cache(temp.path(), &fixture_units());
    let actual = rust_markdown(temp.path(), &cache, None);
    assert!(actual.contains("## 부칙"));
    assert!(!actual.contains("원문상태"));
    assert_eq!(actual, python_markdown(&pipeline, &cache, None));
}

/// With attachments the frontmatter keys and the `## 첨부` section match Python.
#[test]
fn law_with_attachment_rendering_matches_python() {
    let Some(pipeline) = pipeline_dir() else {
        eprintln!("skipping Python parity test: legalize-pipeline checkout not found");
        return;
    };
    assert!(
        pipeline.join("core/attachments.py").is_file(),
        "legalize-pipeline checkout has no core/attachments.py: {}",
        pipeline.display()
    );
    let temp = tempfile::tempdir().unwrap();
    let cache = write_cache(temp.path(), &fixture_units());
    let attachments = temp.path().join("attachments");
    write_attachment_cache(&attachments);
    let actual = rust_markdown(temp.path(), &cache, Some(&attachments));
    assert!(actual.contains("\n## 첨부\n\n### 수수료\n\n#### 수수료 표\n"));
    assert!(actual.contains("\n### 서식 0008\n\n서식 본문 둘째 줄\n"));
    assert!(actual.contains("  원문키: '1001'\n"));
    assert!(actual.contains("  원문상태: 링크오류\n"));
    // Number strings that YAML would read as numbers keep the quote rule on both sides.
    assert!(actual.contains("- 별표번호: '0089'\n"));
    assert!(actual.contains("- 별표번호: '12'\n"));
    assert_eq!(
        actual,
        python_markdown(&pipeline, &cache, Some(&attachments))
    );
}
