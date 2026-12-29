use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "../../git-writer/tests/fixtures/attachment_cache.rs"]
mod attachment_cache;

const SAMPLE_XML: &str = r#"<AdmRulService>
  <행정규칙ID>ABC</행정규칙ID>
  <행정규칙일련번호>123</행정규칙일련번호>
  <행정규칙명>공공데이터 관리지침</행정규칙명>
  <행정규칙종류>고시</행정규칙종류>
  <소관부처명>행정안전부</소관부처명>
  <기관코드>1741000</기관코드>
  <발령번호>제2024-1호</발령번호>
  <발령일자>20240504</발령일자>
  <시행일자>20240505</시행일자>
  <제개정구분명>일부개정</제개정구분명>
  <제개정구분코드>200402</제개정구분코드>
  <현행연혁구분>현행</현행연혁구분>
  <조문내용>제1조 목적</조문내용>
  <별표>
    <별표단위>
      <별표번호>0001</별표번호>
      <별표가지번호>00</별표가지번호>
      <별표구분>별표</별표구분>
      <별표제목><![CDATA[수수료]]></별표제목>
      <별표서식파일링크>/LSW/flDownload.do?flSeq=1</별표서식파일링크>
      <별표서식PDF파일링크>/LSW/flDownload.do?flSeq=2</별표서식PDF파일링크>
    </별표단위>
    <별표단위>
      <별표번호>0001</별표번호>
      <별표가지번호>01</별표가지번호>
      <별표구분>별지</별표구분>
      <별표제목><![CDATA[신청서]]></별표제목>
      <별표서식파일링크>/LSW/flDownload.do?flSeq=3</별표서식파일링크>
    </별표단위>
  </별표>
</AdmRulService>"#;

#[test]
fn fixture_matches_python_pipeline_converter() {
    let Some(pipeline) = pipeline_dir() else {
        eprintln!("skipping Python parity test: legalize-pipeline checkout not found");
        return;
    };
    assert!(
        pipeline.join("admrules").is_dir(),
        "legalize-pipeline checkout does not contain admrules/: {}",
        pipeline.display()
    );

    let temp = tempfile::tempdir().unwrap();
    let cache_dir = temp.path().join("cache");
    let output_dir = temp.path().join("out");
    fs::create_dir(&cache_dir).unwrap();
    fs::write(cache_dir.join("123.xml"), SAMPLE_XML).unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
        .arg(&cache_dir)
        .arg("-o")
        .arg(&output_dir)
        .arg("--tree")
        .status()
        .unwrap();
    assert!(status.success());

    let (expected_path, expected_markdown) = python_reference(SAMPLE_XML);
    let actual_path = output_dir.join(Path::new(&expected_path));
    let actual_markdown = fs::read_to_string(&actual_path)
        .unwrap_or_else(|err| panic!("read {}: {err}", actual_path.display()));

    assert!(actual_markdown.contains("본문출처: 'api-text'"));
    assert_eq!(actual_markdown.matches("\n- 별표번호:").count(), 2);
    for legacy_key in [
        "source_url:",
        "body_source:",
        "hwp_sha256:",
        "attachments_hwp:",
        "epoch_clamped:",
        "발령일자_raw:",
    ] {
        assert!(!actual_markdown.contains(legacy_key));
    }

    assert_eq!(actual_markdown, expected_markdown);
}

/// Adds an addenda element to a rule, as the source writes it.
fn with_addenda(xml: &str, texts: &[&str]) -> String {
    let items: String = texts
        .iter()
        .map(|text| {
            format!(
                "<부칙공포일자>20240101</부칙공포일자><부칙공포번호>1</부칙공포번호><부칙내용><![CDATA[{text}]]></부칙내용>"
            )
        })
        .collect();
    xml.replace(
        "</AdmRulService>",
        &format!("<부칙>\n{items}</부칙></AdmRulService>"),
    )
}

/// The addenda follow the body without a change to their text (pipeline#247). The expected text
/// does not come from Python, so an equal error on both sides fails too.
#[test]
fn addenda_follow_the_body_and_match_python() {
    let pipeline = pipeline_dir().expect("Python pipeline required");
    assert!(pipeline.join("admrules").is_dir());
    let body = "<조문내용>제1조 목적</조문내용>";
    let links = "<첨부파일><첨부파일명>원문.pdf</첨부파일명><첨부파일링크>/LSW/flDownload.do?flSeq=1</첨부파일링크></첨부파일></AdmRulService>";
    let no_body = SAMPLE_XML.replace(body, "");
    let attachment_only = no_body.replace("</AdmRulService>", links);
    let notice = "본문은 국가법령정보센터 원문 또는 첨부파일을 참조하세요.";
    let regular = "\n\n제1조 목적\n";
    let cases: [(&str, &str, &[&str], String); 11] = [
        (
            "one",
            SAMPLE_XML,
            &["부칙 <제1호, 2024. 1. 1.>\n이 고시는 발령한 날부터 시행한다.\n"],
            format!("{regular}\n## 부칙\n\n부칙 <제1호, 2024. 1. 1.>\n이 고시는 발령한 날부터 시행한다.\n"),
        ),
        (
            "source order",
            SAMPLE_XML,
            &["부칙 (2024. 1. 1.)", "부칙 (2020. 1. 1.)", "부칙 (2020. 1. 1.)"],
            format!("{regular}\n## 부칙\n\n부칙 (2024. 1. 1.)\n\n부칙 (2020. 1. 1.)\n\n부칙 (2020. 1. 1.)\n"),
        ),
        (
            "empty text",
            SAMPLE_XML,
            &["", " \n\u{3000}", "\n  부칙\n"],
            format!("{regular}\n## 부칙\n\n부칙\n"),
        ),
        ("only empty text", SAMPLE_XML, &["", " \n"], regular.into()),
        (
            "no structure",
            SAMPLE_XML,
            &["부칙\n제1조(시행일) ① 시행한다.\n\n  1. 첫째\n    가. 둘째\n제1장 총칙"],
            format!("{regular}\n## 부칙\n\n부칙\n제1조(시행일) ① 시행한다.\n\n  1. 첫째\n    가. 둘째\n제1장 총칙\n"),
        ),
        (
            "table with CR LF",
            SAMPLE_XML,
            &["부칙\n┌─┐\r\n│ 가 │\r\n└─┘"],
            format!("{regular}\n## 부칙\n\n부칙\n┌─┐\n│ 가 │\n└─┘\n"),
        ),
        (
            // A link does not go from one addendum to the next.
            "links",
            SAMPLE_XML,
            &["[별표 3](일반직등)과 [법령](https://example.test)", "부칙 [별표", "](둘째) [가](", "나)"],
            format!("{regular}\n## 부칙\n\n\\[별표 3](일반직등)과 [법령](https://example.test)\n\n부칙 [별표\n\n](둘째) [가](\n\n나)\n"),
        ),
        (
            "decomposed Hangul",
            SAMPLE_XML,
            &["\u{1107}\u{116e}\u{110e}\u{1175}\u{11a8}"],
            format!("{regular}\n## 부칙\n\n부칙\n"),
        ),
        (
            "same text as the body",
            SAMPLE_XML,
            &["제1조 목적"],
            format!("{regular}\n## 부칙\n\n제1조 목적\n"),
        ),
        (
            "no body",
            &no_body,
            &["부칙 <제1호>"],
            format!("본문출처: 'parsing-failed'|\n\n{notice}\n\n## 부칙\n\n부칙 <제1호>\n"),
        ),
        (
            "attachment only",
            &attachment_only,
            &["부칙 <제1호>"],
            "본문출처: 'attachment-only'|\n\n<https://www.law.go.kr/LSW/flDownload.do?flSeq=1>\n\n## 부칙\n\n부칙 <제1호>\n".into(),
        ),
    ];
    for (name, source, texts, expected) in cases {
        let xml = with_addenda(source, texts);
        let temp = tempfile::tempdir().unwrap();
        let (cache, output) = (temp.path().join("cache"), temp.path().join("out"));
        fs::create_dir(&cache).unwrap();
        fs::write(cache.join("123.xml"), &xml).unwrap();
        let status = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
            .arg(&cache)
            .arg("-o")
            .arg(&output)
            .arg("--tree")
            .status()
            .unwrap();
        assert!(status.success(), "{name}");
        let files = tree_files(&output);
        assert_eq!(files.len(), 1, "{name}");
        let actual = &files[0].1;
        let (field, end) = expected
            .split_once('|')
            .unwrap_or(("본문출처: 'api-text'", &expected));
        assert!(actual.contains(field), "{name}: {actual}");
        assert!(actual.ends_with(end), "{name}: {actual}");
        assert_eq!(actual, &python_reference(&xml).1, "{name}");
    }
}

fn python_reference(xml: &str) -> (String, String) {
    let pipeline = pipeline_dir().expect("legalize-pipeline checkout is required");
    let script = r#"
import sys
from xml.etree import ElementTree
from admrules import converter
xml = sys.stdin.read()
root = ElementTree.fromstring(xml)
metadata = converter._metadata_from_xml(root)
converter.reset_path_registry()
print(converter.get_admrule_path(metadata))
print("===MARKDOWN===")
print(converter.xml_to_markdown(xml), end="")
"#;
    let output = Command::new(std::env::var("PYTHON").unwrap_or_else(|_| "python".to_string()))
        .arg("-c")
        .arg(script)
        .env("PYTHONPATH", &pipeline)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.as_mut().unwrap().write_all(xml.as_bytes())?;
            child.wait_with_output()
        })
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let (path, markdown) = stdout.split_once("\n===MARKDOWN===\n").unwrap();
    (path.to_string(), markdown.to_string())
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
        .find(|path| path.join("admrules").is_dir())
}

#[test]
fn current_snapshot_preserves_future_history_and_matches_python_import() {
    let pipeline = pipeline_dir().expect("Python pipeline required for snapshot parity");
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    let old = SAMPLE_XML
        .replace("행정안전부", "문화재청")
        .replace("20240505", "199919")
        .replace("제1조 목적", "제1조 목적\n３. 전각 숫자 항목")
        .replace(
            "수수료",
            &format!(
                "{}\n (줄바꿈 및 \"인용\")\t별표",
                "領事機關 긴 첨부파일 제목 ".repeat(20)
            ),
        )
        .replace("고시", "세칙")
        .replace("일부개정", "폐지제정")
        .replace("200402", "200407");
    let future = old
        .replace("123", "124")
        .replace("공공데이터 관리지침", "미래 관리지침")
        .replace("20240504", "20260101")
        .replace("</AdmRulService>", "<현행여부>N</현행여부></AdmRulService>");
    fs::create_dir(cache.join("retired")).unwrap();
    fs::write(cache.join("retired/123.xml"), &old).unwrap();
    fs::write(cache.join("124.xml"), &future).unwrap();
    let withdrawn = old
        .replace("123", "125")
        .replace("ABC", "WITHDRAWN")
        .replace("공공데이터 관리지침", "목록에서 제외된 규정")
        .replace("</AdmRulService>", "<현행여부>Y</현행여부></AdmRulService>");
    fs::write(cache.join("retired/125.xml"), &withdrawn).unwrap();
    for (stage, serial) in [("before", "123"), ("after", "124")] {
        fs::write(
            cache.join("current_snapshot.json"),
            serde_json::json!({
                "schema_version": 1, "observed_on": "2026-10-09", "rules": {"ABC": serial},
                "excluded": [{"id": "WITHDRAWN", "serial": "125", "reason": "live_detail_no_result"}]
            })
            .to_string(),
        )
        .unwrap();
        let bare = temp.path().join(format!("{stage}.git"));
        let clone = temp.path().join(format!("{stage}-clone"));
        let build = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
            .arg(&cache)
            .arg("-o")
            .arg(&bare)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(String::from_utf8_lossy(&build.stderr).contains("committed 3 admrule revisions"));
        assert!(
            Command::new("git")
                .arg("clone")
                .arg(&bare)
                .arg(&clone)
                .status()
                .unwrap()
                .success()
        );
        let python_out = temp.path().join(format!("{stage}-python"));
        assert!(
            Command::new(std::env::var("PYTHON").unwrap_or_else(|_| "python".into()))
                .args(["-m", "admrules.import_admrules", "--repo"])
                .arg(&python_out)
                .env("PYTHONPATH", &pipeline)
                .env("LEGALIZE_ADMRULE_CACHE_DIR", &cache)
                .status()
                .unwrap()
                .success()
        );
        let files = Command::new("git")
            .arg("-C")
            .arg(&clone)
            .args(["-c", "core.quotePath=false", "ls-files"])
            .output()
            .unwrap();
        let files = String::from_utf8(files.stdout).unwrap();
        let bodies: Vec<_> = files.lines().filter(|p| p.ends_with("/본문.md")).collect();
        assert_eq!(bodies.len(), 1);
        for path in bodies {
            assert_eq!(
                fs::read(clone.join(path)).unwrap(),
                fs::read(python_out.join(path)).unwrap()
            );
            assert_eq!(path.contains("미래 관리지침"), stage == "after");
        }
        let (withdrawn_path, _) = python_reference(&withdrawn);
        assert!(!clone.join(&withdrawn_path).exists());
        assert!(!python_out.join(&withdrawn_path).exists());
        let history = Command::new("git")
            .arg("-C")
            .arg(&clone)
            .args(["log", "--format=%B"])
            .output()
            .unwrap();
        let history = String::from_utf8(history.stdout).unwrap();
        assert!(history.contains("행정규칙일련번호: 123"));
        assert_eq!(history.matches("행정규칙일련번호: 124\n").count(), 1);
        assert!(history.contains("행정규칙일련번호: 125"));
        assert_eq!(
            history.matches("build(admrules): 현행 트리 생성").count(),
            1
        );
        assert!(!history.contains("현행 스냅샷:") && !history.contains("현행 스냅샷 제외:"));
    }
}

#[test]
fn invalid_snapshot_fails_before_either_compiler_writes_output() {
    let pipeline = pipeline_dir().expect("Python pipeline required for snapshot parity");
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    fs::write(cache.join("123.xml"), SAMPLE_XML).unwrap();
    let valid =
        serde_json::json!({"schema_version":1,"observed_on":"2026-10-09","rules":{"ABC":"123"}});
    let mut cases = vec![serde_json::json!([])];
    for (key, value) in [
        ("required_body_ids", serde_json::json!("ABC")),
        ("required_body_ids", serde_json::json!([123])),
        ("required_body_ids", serde_json::json!(["WRONG"])),
        ("schema_version", serde_json::json!(2)),
        ("schema_version", serde_json::json!(true)),
        ("rules", serde_json::json!({})),
        ("rules", serde_json::json!([])),
        ("rules", serde_json::json!({"ABC":123})),
        ("rules", serde_json::json!({"ABC":""})),
        ("rules", serde_json::json!({"ABC":"../123"})),
        ("rules", serde_json::json!({"ABC":"１２３"})),
        ("rules", serde_json::json!({"ABC":"999"})),
        ("rules", serde_json::json!({"WRONG":"123"})),
        ("observed_on", serde_json::json!("20261009")),
        ("observed_on", serde_json::json!("2026-1-9")),
        ("observed_on", serde_json::json!("2026-02-30")),
        ("observed_on", serde_json::json!("0000-01-01")),
    ] {
        let mut value_case = valid.clone();
        value_case[key] = value;
        cases.push(value_case);
    }
    for (index, case) in cases.iter().enumerate() {
        fs::write(cache.join("current_snapshot.json"), case.to_string()).unwrap();
        let bare = temp.path().join(format!("invalid-{index}.git"));
        let rust = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
            .arg(&cache)
            .arg("-o")
            .arg(&bare)
            .output()
            .unwrap();
        assert!(!rust.status.success(), "Rust accepted {case}");
        assert!(!bare.exists(), "Rust wrote output for {case}");
        let python_out = temp.path().join(format!("invalid-{index}-python"));
        let python = Command::new(std::env::var("PYTHON").unwrap_or_else(|_| "python".into()))
            .args(["-m", "admrules.import_admrules", "--repo"])
            .arg(&python_out)
            .env("PYTHONPATH", &pipeline)
            .env("LEGALIZE_ADMRULE_CACHE_DIR", &cache)
            .output()
            .unwrap();
        assert!(!python.status.success(), "Python accepted {case}");
        assert!(!python_out.exists(), "Python wrote output for {case}");
    }
}

#[test]
fn partial_probe_ignores_global_snapshot_and_active_xml_wins() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir_all(cache.join("retired")).unwrap();
    fs::write(
        cache.join("retired/123.xml"),
        SAMPLE_XML.replace("공공데이터 관리지침", "오래된 캐시"),
    )
    .unwrap();
    fs::write(cache.join("123.xml"), SAMPLE_XML).unwrap();
    fs::write(cache.join("current_snapshot.json"), "{}").unwrap();
    let output = temp.path().join("output");
    let result = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
        .arg(&cache)
        .arg("--tree")
        .args(["--limit", "1", "-o"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success());
    let (path, expected) = python_reference(SAMPLE_XML);
    assert_eq!(fs::read_to_string(output.join(path)).unwrap(), expected);
}

#[test]
fn xml_references_and_unicode_article_numbers_match_python() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    let xml = SAMPLE_XML
        .replace(
            "제1조 목적",
            "제１조(목적) A &amp; B&#10;① &lt;용어&gt;&#10;제٢장 조문&#10;가의３. 항목",
        )
        .replace("<![CDATA[수수료]]>", "첨부 &amp; 양식\r\n다음 줄");
    fs::write(cache.join("123.xml"), &xml).unwrap();
    let output = temp.path().join("output");
    let result = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
        .arg(&cache)
        .arg("--tree")
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success());
    let (path, expected) = python_reference(&xml);
    assert_eq!(fs::read_to_string(output.join(path)).unwrap(), expected);
}

/// Only a deleted article with a space before `삭제` becomes a heading (pipeline#247). The expected
/// text does not come from Python, so an equal error on both sides fails too.
#[test]
fn deleted_article_needs_a_space_and_matches_python() {
    assert!(pipeline_dir().is_some(), "Python pipeline required");
    let temp = tempfile::tempdir().unwrap();
    for (index, (line, expected)) in [
        ("제88조삭제", "제88조삭제"),
        ("제88조의2삭제", "제88조의2삭제"),
        ("제88조의 삭제", "제88조의 삭제"),
        ("제88조 삭제한다", "제88조 삭제한다"),
        ("제88조 삭제", "##### 제88조\n\n삭제"),
        ("제88조의2 삭제", "##### 제88조의2\n\n삭제"),
        ("제88조\u{3000}삭제\u{3000}", "##### 제88조\n\n삭제"),
        ("제88조의2\u{a0}\t삭제", "##### 제88조의2\n\n삭제"),
    ]
    .into_iter()
    .enumerate()
    {
        let xml = SAMPLE_XML.replace("제1조 목적", line);
        let cache = temp.path().join(format!("cache{index}"));
        let output = temp.path().join(format!("out{index}"));
        fs::create_dir(&cache).unwrap();
        fs::write(cache.join("123.xml"), &xml).unwrap();
        let status = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
            .arg(&cache)
            .arg("-o")
            .arg(&output)
            .arg("--tree")
            .status()
            .unwrap();
        assert!(status.success());
        let (path, reference) = python_reference(&xml);
        let actual = fs::read_to_string(output.join(path)).unwrap();
        assert!(
            actual.contains(&format!("\n\n# 공공데이터 관리지침\n\n{expected}\n")),
            "{line:?}: {actual}"
        );
        assert_eq!(actual, reference, "{line:?}");
    }
}

/// The compiler assigns the paths of the current tree again from the selected revisions only. A full
/// Python import keeps the path of each publication (legalize-pipeline#260). The paths can thus differ
/// if the first rule that published a name is not the first selected rule with that name.
/// The name of a repeal revision has the prefix `폐지:`.
/// Each case therefore names the path of both programs. `current` has the identity, the selected serial,
/// the directory of the compiler and the directory of the pipeline.
fn assert_current_paths(
    case: &str,
    revisions: &[(&str, &str, &str, &str)],
    current: &[(&str, &str, &str, &str)],
) {
    let pipeline = pipeline_dir().expect("Python pipeline required for snapshot parity");
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    for (serial, identity, name, date) in revisions {
        let xml = SAMPLE_XML
            .replace(">123<", &format!(">{serial}<"))
            .replace("ABC", identity)
            .replace("20240504", date);
        let xml = match name.strip_prefix("폐지:") {
            Some(name) => xml
                .replace("공공데이터 관리지침", name)
                .replace("일부개정", "폐지")
                .replace("200402", "200404"),
            None => xml.replace("공공데이터 관리지침", name),
        };
        fs::write(cache.join(format!("{serial}.xml")), xml).unwrap();
    }
    let rules: std::collections::BTreeMap<_, _> = current
        .iter()
        .map(|(identity, serial, ..)| (identity, serial))
        .collect();
    fs::write(
        cache.join("current_snapshot.json"),
        serde_json::json!({
            "schema_version": 1, "observed_on": "2026-10-09", "rules": rules
        })
        .to_string(),
    )
    .unwrap();
    let bare = temp.path().join("output.git");
    let rust_out = temp.path().join("clone");
    let python_out = temp.path().join("python");
    for command in [
        Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
            .arg(&cache)
            .arg("-o")
            .arg(&bare),
        Command::new("git").arg("clone").arg(&bare).arg(&rust_out),
        Command::new(std::env::var("PYTHON").unwrap_or_else(|_| "python".into()))
            .args(["-m", "admrules.import_admrules", "--repo"])
            .arg(&python_out)
            .env("PYTHONPATH", &pipeline)
            .env("LEGALIZE_ADMRULE_CACHE_DIR", &cache),
    ] {
        let run = command.output().unwrap();
        let error = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{case}: {error}");
    }
    let rust = tree_files(&rust_out);
    let python = tree_files(&python_out);
    assert_eq!(rust.len(), current.len(), "{case}");
    assert_eq!(python.len(), current.len(), "{case}");
    for (identity, serial, rust_name, python_name) in current {
        // Two rules cannot pass with one document, because each text has its own identity.
        let text = |root: &Path, files: &[(PathBuf, String)], name: &str| {
            let path = root.join(format!("행정안전부/_본부/고시/{name}/본문.md"));
            let found = files.iter().find(|(file, _)| *file == path);
            found
                .unwrap_or_else(|| panic!("{case}: {identity} has no document at {path:?}"))
                .1
                .clone()
        };
        let actual = text(&rust_out, &rust, rust_name);
        assert_eq!(actual, text(&python_out, &python, python_name), "{case}");
        for (key, value) in [("행정규칙ID", identity), ("행정규칙일련번호", serial)] {
            assert!(
                actual.lines().any(|line| {
                    line.strip_prefix(key)
                        .and_then(|line| line.strip_prefix(": "))
                        .is_some_and(|found| found.trim_matches('\'') == *value)
                }),
                "{case}: {key} is not {value}"
            );
        }
    }
}

#[test]
fn snapshot_path_swaps_preserve_both_identities_in_bare_repository() {
    assert_current_paths(
        "two rules exchange their names",
        &[
            ("123", "ABC", "규칙 A", "20240101"),
            ("124", "DEF", "규칙 B", "20240101"),
            ("125", "ABC", "규칙 B", "20250101"),
            ("126", "DEF", "규칙 A", "20250101"),
        ],
        &[
            ("ABC", "125", "규칙 B", "규칙 B_제2024-1호"),
            ("DEF", "126", "규칙 A", "규칙 A_제2024-1호"),
        ],
    );
}

#[test]
fn a_name_with_an_earlier_owner_has_a_known_path_in_both_programs() {
    let reused = [("DEF", "126", "규칙 A", "규칙 A_제2024-1호")];
    assert_current_paths(
        "the earlier owner has another name now",
        &[
            ("123", "ABC", "규칙 A", "20240101"),
            ("124", "ABC", "규칙 B", "20250101"),
            ("126", "DEF", "규칙 A", "20260101"),
        ],
        &[reused[0], ("ABC", "124", "규칙 B", "규칙 B")],
    );
    assert_current_paths(
        "the earlier owner has a repeal",
        &[
            ("123", "ABC", "규칙 A", "20240101"),
            ("124", "ABC", "폐지:규칙 A", "20250101"),
            ("126", "DEF", "규칙 A", "20260101"),
        ],
        &reused,
    );
    assert_current_paths(
        "the earlier owner left the current list",
        &[
            ("123", "ABC", "규칙 A", "20240101"),
            ("126", "DEF", "규칙 A", "20260101"),
        ],
        &reused,
    );
    // Both rules keep the name. The new revision of the first rule has the larger serial.
    assert_current_paths(
        "the first of two rules with one name has a new revision",
        &[
            ("123", "ABC", "규칙 A", "20240101"),
            ("124", "DEF", "규칙 A", "20240102"),
            ("125", "ABC", "규칙 A", "20250101"),
        ],
        &[
            ("ABC", "125", "규칙 A_제2024-1호", "규칙 A"),
            ("DEF", "124", "규칙 A", "규칙 A_제2024-1호"),
        ],
    );
}

#[test]
fn other_current_paths_match_python() {
    assert_current_paths(
        "no rule uses the earlier name again",
        &[
            ("123", "ABC", "규칙 A", "20240101"),
            ("124", "DEF", "규칙 C", "20240101"),
            ("125", "ABC", "규칙 B", "20250101"),
        ],
        &[
            ("ABC", "125", "규칙 B", "규칙 B"),
            ("DEF", "124", "규칙 C", "규칙 C"),
        ],
    );
    let first = ("123", "ABC", "규칙 A", "20240101");
    let second = ("124", "DEF", "규칙 A", "20240102");
    let shared = |serial| {
        [
            ("ABC", "123", "규칙 A", "규칙 A"),
            ("DEF", serial, "규칙 A_제2024-1호", "규칙 A_제2024-1호"),
        ]
    };
    assert_current_paths("two rules with one name", &[first, second], &shared("124"));
    assert_current_paths(
        "the second of two rules with one name has a new revision",
        &[first, second, ("125", "DEF", "규칙 A", "20250101")],
        &shared("125"),
    );
    assert_current_paths(
        "only a repeal had the name before",
        &[
            ("123", "ABC", "폐지:규칙 A", "20240101"),
            ("124", "DEF", "규칙 A", "20250101"),
        ],
        &[("DEF", "124", "규칙 A", "규칙 A")],
    );
    // Both programs compare the serials as text.
    assert_current_paths(
        "the serials have different lengths",
        &[
            ("99", "ABC", "규칙 A", "20240101"),
            ("100", "DEF", "규칙 A", "20240102"),
        ],
        &[
            ("ABC", "99", "규칙 A_제2024-1호", "규칙 A_제2024-1호"),
            ("DEF", "100", "규칙 A", "규칙 A"),
        ],
    );
}

#[test]
fn selected_body_loss_is_rejected_by_both_compilers() {
    let pipeline = pipeline_dir().expect("Python pipeline required");
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    // Addenda are not body text, so they do not hide the loss.
    fs::write(
        cache.join("123.xml"),
        with_addenda(
            &SAMPLE_XML.replace("<조문내용>제1조 목적</조문내용>", ""),
            &["부칙 <제1호>"],
        ),
    )
    .unwrap();
    fs::write(
        cache.join("current_snapshot.json"),
        serde_json::json!({
            "schema_version": 1, "observed_on": "2026-10-11", "rules": {"ABC":"123"},
            "required_body_ids": ["ABC"]
        })
        .to_string(),
    )
    .unwrap();
    let bare = temp.path().join("out.git");
    let rust = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
        .arg(&cache)
        .arg("-o")
        .arg(&bare)
        .output()
        .unwrap();
    assert!(!rust.status.success());
    assert!(String::from_utf8_lossy(&rust.stderr).contains("body regression"));
    assert!(!bare.exists());
    let output = temp.path().join("python");
    let python = Command::new(std::env::var("PYTHON").unwrap_or_else(|_| "python".into()))
        .args(["-m", "admrules.import_admrules", "--repo"])
        .arg(&output)
        .env("PYTHONPATH", &pipeline)
        .env("LEGALIZE_ADMRULE_CACHE_DIR", &cache)
        .output()
        .unwrap();
    assert!(!python.status.success());
    assert!(String::from_utf8_lossy(&python.stderr).contains("body regression"));
    assert!(!output.exists());
}

#[test]
fn attachment_only_source_preserves_links_and_satisfies_body_requirement() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    let xml = SAMPLE_XML
        .replace("<조문내용>제1조 목적</조문내용>", "")
        .replace(
            "</AdmRulService>",
            r#"<첨부파일>
<첨부파일명>원문.pdf</첨부파일명><첨부파일링크>http://law.go.kr/flDownload.do?flSeq=1</첨부파일링크>
<첨부파일명>원문.hwpx</첨부파일명><첨부파일링크>/LSW/flDownload.do?flSeq=2</첨부파일링크>
</첨부파일></AdmRulService>"#,
        );
    let xml = with_addenda(&xml, &["부칙 <제1호>"]);
    fs::write(cache.join("123.xml"), &xml).unwrap();
    fs::write(
        cache.join("current_snapshot.json"),
        serde_json::json!({
            "schema_version": 1, "observed_on": "2026-10-11", "rules": {"ABC":"123"},
            "required_body_ids": ["ABC"]
        })
        .to_string(),
    )
    .unwrap();
    let bare = temp.path().join("out.git");
    assert!(
        Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
            .arg(&cache)
            .arg("-o")
            .arg(&bare)
            .status()
            .unwrap()
            .success()
    );
    let clone = temp.path().join("clone");
    assert!(
        Command::new("git")
            .arg("clone")
            .arg(&bare)
            .arg(&clone)
            .status()
            .unwrap()
            .success()
    );
    let (path, expected) = python_reference(&xml);
    let actual = fs::read_to_string(clone.join(path)).unwrap();
    assert_eq!(actual, expected);
    assert!(actual.contains("본문출처: 'attachment-only'"));
    assert!(actual.contains("<http://law.go.kr/flDownload.do?flSeq=1>"));
    assert!(actual.contains("<https://www.law.go.kr/LSW/flDownload.do?flSeq=2>"));
}

#[test]
fn duplicate_current_source_preserves_history_and_matches_python() {
    assert_current_source_parity("duplicate");
}

#[test]
fn stale_current_source_preserves_history_and_matches_python() {
    assert_current_source_parity("older");
}

fn assert_current_source_parity(scenario: &str) {
    let pipeline = pipeline_dir().expect("Python pipeline required for snapshot parity");
    let source = pipeline.join("tests/fixtures/admrule_duplicate_current_2088530");
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    for entry in fs::read_dir(&source).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy();
        if name.bytes().all(|ch| ch.is_ascii_digit()) {
            fs::copy(&path, cache.join(path.file_name().unwrap())).unwrap();
        }
    }
    let python_out = temp.path().join("python");
    let script = r#"
import sys
from pathlib import Path
from types import SimpleNamespace
from admrules import api_client, snapshot
from admrules.import_admrules import import_from_cache
source, output = map(Path, sys.argv[1:3])
scenario = sys.argv[3]
def request(url, params):
    name = 'search.xml' if url.endswith('/lawSearch.do') else params['ID'] + '.xml'
    return SimpleNamespace(content=(source / name).read_bytes())
api_client._request = request
rows = api_client.search_admrules()['admrules']
current = rows if scenario == 'duplicate' else [
    row for row in rows if row['행정규칙일련번호'] == '2100000241092'
]
selection = snapshot.write_current_snapshot(current, history_entries=rows)
assert selection['rules'] == {'2088530': '2100000286966'}
reason = 'duplicate_current_list_identity' if scenario == 'duplicate' else 'older_current_list_revision'
assert [conflict['reason'] for conflict in selection['conflicts']] == [reason]
assert import_from_cache(output)['errors'] == 0
snapshot.reconcile_current_snapshot(output)
"#;
    let python = Command::new(std::env::var("PYTHON").unwrap_or_else(|_| "python".into()))
        .args(["-c", script])
        .arg(&source)
        .arg(&python_out)
        .arg(scenario)
        .env("PYTHONPATH", &pipeline)
        .env("LEGALIZE_ADMRULE_CACHE_DIR", &cache)
        .output()
        .unwrap();
    assert!(
        python.status.success(),
        "{}",
        String::from_utf8_lossy(&python.stderr)
    );
    let bare = temp.path().join("output.git");
    let clone = temp.path().join("clone");
    let rust = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
        .arg(&cache)
        .arg("-o")
        .arg(&bare)
        .output()
        .unwrap();
    assert!(
        rust.status.success(),
        "{}",
        String::from_utf8_lossy(&rust.stderr)
    );
    assert!(
        Command::new("git")
            .arg("clone")
            .arg(&bare)
            .arg(&clone)
            .output()
            .unwrap()
            .status
            .success()
    );
    let files = Command::new("git")
        .arg("-C")
        .arg(&clone)
        .args(["-c", "core.quotePath=false", "ls-files"])
        .output()
        .unwrap();
    let files = String::from_utf8(files.stdout).unwrap();
    let bodies: Vec<_> = files.lines().filter(|p| p.ends_with("/본문.md")).collect();
    assert_eq!(bodies.len(), 1);
    for path in bodies {
        let actual = fs::read_to_string(clone.join(path)).unwrap();
        assert_eq!(actual, fs::read_to_string(python_out.join(path)).unwrap());
        assert!(actual.contains("2100000286966"));
    }
    let history = Command::new("git")
        .arg("-C")
        .arg(&clone)
        .args(["log", "--format=%B"])
        .output()
        .unwrap();
    let history = String::from_utf8(history.stdout).unwrap();
    for entry in fs::read_dir(&cache).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "xml") {
            let serial = path.file_stem().unwrap().to_string_lossy();
            assert!(history.contains(&format!("행정규칙일련번호: {serial}")));
        }
    }
}

/// Renders one rule with the Python converter and attachment rendering on (pipeline#13).
fn python_reference_with_attachments(xml: &str, attachments: &Path) -> String {
    let pipeline = pipeline_dir().expect("legalize-pipeline checkout is required");
    let script = r#"
import sys
from core import attachments
from admrules import converter
attachments.configure_rendering(sys.argv[1])
sys.stdout.write(converter.xml_to_markdown(sys.stdin.read()))
"#;
    let output = Command::new(std::env::var("PYTHON").unwrap_or_else(|_| "python".to_string()))
        .arg("-c")
        .arg(script)
        .arg(attachments)
        .env("PYTHONPATH", &pipeline)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.as_mut().unwrap().write_all(xml.as_bytes())?;
            child.wait_with_output()
        })
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// The rule files of a Markdown tree by path.
fn tree_files(root: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(dir).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|name| name == "본문.md") {
                let text = fs::read_to_string(&path).unwrap();
                found.push((path, text));
            }
        }
    }
    found.sort();
    found
}

/// With attachments the frontmatter keys and the `## 첨부` section match Python, also on the
/// attachment-only path.
#[test]
fn attachment_rendering_matches_python_pipeline_converter() {
    use attachment_cache::*;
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
    let attachments = temp.path().join("attachments");
    write_attachment_cache(&attachments);
    let regular = SAMPLE_XML
        .replace("flSeq=1<", &format!("flSeq={CONVERTED}<"))
        .replace("flSeq=2<", &format!("flSeq={FETCH_FAILED}<"))
        .replace("flSeq=3<", &format!("flSeq={CONVERT_FAILED}<"))
        .replace(
            "</AdmRulService>",
            "<부칙><부칙내용>부칙 &lt;제1호&gt;</부칙내용></부칙></AdmRulService>",
        )
        .replace(
            "  </별표>",
            &format!(
                "    <별표단위><별표번호>0002</별표번호><별표구분>별표</별표구분><별표제목> </별표제목><별표서식파일링크>{}</별표서식파일링크></별표단위>\n    <별표단위><별표번호>0003</별표번호><별표구분>별표</별표구분><별표제목><![CDATA[줄\r\n바꿈\t]]></별표제목><별표서식PDF파일링크>{}</별표서식PDF파일링크></별표단위>\n    <별표단위><별표번호>0004</별표번호><별표서식파일링크>{}</별표서식파일링크></별표단위>\n    <별표단위><별표번호>0005</별표번호><별표서식파일링크>{LINK_ERROR}</별표서식파일링크></별표단위>\n  </별표>",
                link(CONVERTED_SECOND),
                link(CONVERTED),
                link(UNCONVERTED),
            ),
        );
    let attachment_only = SAMPLE_XML
        .replace("123", "124")
        .replace("ABC", "ONLY")
        .replace("공공데이터 관리지침", "원문 첨부 지침")
        .replace("<조문내용>제1조 목적</조문내용>", &format!(
            "<첨부파일><첨부파일명>원문 첫째</첨부파일명><첨부파일링크>{}</첨부파일링크><첨부파일명>원문 둘째</첨부파일명><첨부파일링크>{}</첨부파일링크></첨부파일>",
            link(CONVERTED_SECOND),
            link(NOT_FETCHED),
        ));

    for (name, xml) in [("regular", regular), ("attachment-only", attachment_only)] {
        let cache = temp.path().join(format!("{name}-cache"));
        let output = temp.path().join(format!("{name}-out"));
        fs::create_dir(&cache).unwrap();
        fs::write(cache.join("1.xml"), &xml).unwrap();
        let build = Command::new(env!("CARGO_BIN_EXE_admrule-kr-compiler"))
            .arg(&cache)
            .arg("-o")
            .arg(&output)
            .arg("--tree")
            .arg("--attachments-dir")
            .arg(&attachments)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let files = tree_files(&output);
        assert_eq!(files.len(), 1, "{name}: {files:?}");
        let actual = &files[0].1;
        assert!(actual.contains("\n## 첨부\n"), "{name}: {actual}");
        // The addenda come before the attachments (pipeline#247).
        assert_eq!(
            actual.contains("\n\n## 부칙\n\n부칙 <제1호>\n\n## 첨부\n"),
            name == "regular",
            "{name}: {actual}"
        );
        assert_eq!(
            actual,
            &python_reference_with_attachments(&xml, &attachments),
            "{name}"
        );
    }
}
