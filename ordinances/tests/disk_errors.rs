use std::{fs, process::Command};

#[test]
fn first_error_and_exit_code_match_full_plan_cli() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir(&cache).unwrap();
    fs::write(cache.join("1.xml"), b"<broken>").unwrap();
    fs::write(cache.join("2.xml"), b"<also-broken>").unwrap();
    let invoke = |validate| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ordinance-kr-compiler"));
        command
            .arg(&cache)
            .arg("--output")
            .arg(temp.path().join("out.git"))
            .arg("--manifest")
            .arg(temp.path().join("index.json"))
            .args(["--commit-date-basis", "enforcement"]);
        if validate {
            command.arg("--validate");
        }
        command.output().unwrap()
    };
    let reference = invoke(true);
    let disk = invoke(false);
    assert_eq!(disk.status.code(), reference.status.code());
    assert_eq!(disk.status.code(), Some(1));
    let error = |bytes: &[u8]| {
        String::from_utf8_lossy(bytes)
            .lines()
            .filter(|line| !line.starts_with("run record:"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(error(&disk.stderr), error(&reference.stderr));
    assert!(!temp.path().join("out.git").exists());
    assert!(!temp.path().join("index.json").exists());
}
