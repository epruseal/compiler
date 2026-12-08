use super::*;

pub(super) fn check_git_limits(command: &Command) {
    let args: Vec<_> = command
        .get_args()
        .map(|arg| arg.to_string_lossy())
        .collect();
    assert!(
        args.windows(2)
            .any(|pair| pair == ["-c", "core.packedGitWindowSize=16m"])
    );
    assert!(
        args.windows(2)
            .any(|pair| pair == ["-c", "core.packedGitLimit=128m"])
    );
}

#[test]
fn git_queries_use_bounded_pack_mappings() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("out.git");
    let index = temp.path().join("index.json");
    let sources = vec![source("1", 1)];
    let read = |number: usize| Ok((sources[number].clone(), None));
    build_enforcement(
        build(&sources, &output, &index, "ordinances"),
        &read,
        &mut RunRecord::default(),
    )
    .unwrap();
    let manifest: Value = serde_json::from_slice(&fs::read(index).unwrap()).unwrap();
    let head = manifest["head_commit_sha"].as_str().unwrap();
    let plain = Command::new("git")
        .arg("--git-dir")
        .arg(&output)
        .args(["rev-list", head])
        .output()
        .unwrap();
    assert!(plain.status.success());
    assert_eq!(git(&output, &["rev-list", head]).unwrap(), plain.stdout);
    let references: Vec<_> = manifest["date_index"]["revisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|revision| revision["body"]["kind"] == "git")
        .map(|revision| revision["body"].clone())
        .collect();
    assert!(!references.is_empty());
    verify_git_body_list(&output, head, references.len(), |number| {
        Ok(references[number].clone())
    })
    .unwrap();
    for body in references {
        let spec = format!(
            "{}:{}",
            body["commit_sha"].as_str().unwrap(),
            body["path"].as_str().unwrap()
        );
        let plain = Command::new("git")
            .arg("--git-dir")
            .arg(&output)
            .args(["cat-file", "blob", &spec])
            .output()
            .unwrap();
        assert!(plain.status.success());
        assert_eq!(sha256(&plain.stdout), body["sha256"].as_str().unwrap());
    }
}

thread_local! {
    static INJECTION: std::cell::RefCell<Option<(bool, usize)>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn before_rank(plan: &mut DiskPlan<'_>) {
    INJECTION.with(|state| {
        let mut state = state.borrow_mut();
        let Some((invalid, round)) = state.as_mut() else {
            return;
        };
        *round += 1;
        if *round != 2 {
            return;
        }
        if *invalid {
            let mut row = plan.row(0).unwrap();
            row.flags &= !VALID_DATES;
            plan.db
                .put(0, 0, row.identity, &serde_json::to_vec(&row).unwrap())
                .unwrap();
        } else {
            let number = plan.source_count - 1;
            let mut row = plan.row(number).unwrap();
            row.promulgation = None;
            row.event = Some("2007-07-01".into());
            plan.db
                .put(
                    0,
                    number as u32,
                    row.identity,
                    &serde_json::to_vec(&row).unwrap(),
                )
                .unwrap();
        }
    });
}

pub(super) fn after_rank_db(plan: &DiskPlan<'_>) -> Result<()> {
    let order: Vec<_> = (0..plan.source_count)
        .filter_map(|rank| plan.db.ranked_source(rank).unwrap())
        .collect();
    INJECTION.with(|state| {
        let state = state.borrow();
        let Some((invalid, round)) = *state else {
            return Ok(());
        };
        if round == 1 && !invalid {
            let a = plan.source_count as u32 - 3;
            let b = a + 1;
            anyhow::ensure!(
                order.iter().position(|source| *source == b)
                    < order.iter().position(|source| *source == a),
                "initial publication order differs"
            );
        }
        if round != 2 {
            return Ok(());
        }
        if invalid {
            anyhow::bail!("validation call was skipped");
        }
        let a = plan.source_count as u32 - 3;
        let b = a + 1;
        anyhow::ensure!(
            order.iter().position(|source| *source == a)
                < order.iter().position(|source| *source == b),
            "other identity order was not recomputed"
        );
        let moved = plan.source_count as u32 - 1;
        let group: Vec<_> = order
            .iter()
            .copied()
            .filter(|source| {
                plan.row(*source as usize).unwrap().event.as_deref() == Some("2007-07-01")
            })
            .collect();
        anyhow::ensure!(group.contains(&moved), "global order was not recomputed");
        for (rank, source) in order.iter().enumerate() {
            anyhow::ensure!(
                plan.row(*source as usize).unwrap().enforcement_rank == Some(rank as u64),
                "global rank was not recomputed"
            );
        }
        anyhow::bail!("observed recomputed global group")
    })
}

pub(super) fn check_fixed_point_injection(mut sources: Vec<SourceRevision>) {
    let mut a = source("2", 800);
    a.promulgation = "20070620".into();
    a.enforcement = "20070701".into();
    let mut b = source("3", 801);
    b.promulgation = "20070610".into();
    b.enforcement = "20070701".into();
    sources.extend([a, b]);
    let mut other = source("4", 900);
    other.promulgation = "20080101".into();
    other.enforcement = "20080101".into();
    sources.push(other);
    for invalid in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let output = temp.path().join("out.git");
        let index = temp.path().join("index.json");
        let read = |number: usize| Ok((sources[number].clone(), None));
        INJECTION.with(|state| *state.borrow_mut() = Some((invalid, 0)));
        let mut record = RunRecord::default();
        let result = build_enforcement(
            build(&sources, &output, &index, "ordinances"),
            &read,
            &mut record,
        );
        let rounds = INJECTION.with(|state| state.borrow_mut().take().unwrap().1);
        assert_eq!(rounds, 2);
        let error = result.unwrap_err().to_string();
        if invalid {
            assert_eq!(error, "DATE_INDEX_INVALID: invalid authoritative date");
        } else {
            assert_eq!(error, "observed recomputed global group");
        }
        assert!(record.staging.is_none());
        assert!(!output.exists());
        assert!(!index.exists());
        assert!(!record.plan_store.unwrap().exists());
    }
}

fn source(identity: &str, revision: u64) -> SourceRevision {
    SourceRevision {
        identity: identity.into(), revision: revision.to_string(), name: "test".into(),
        category: "조례".into(), canonical_path: format!("{identity}.md"),
        source_path: format!("{identity}-{revision}.xml"),
        xml: "<LawService><조문><조><조내용>본문</조내용></조></조문><부칙><부칙내용>이 조례는 공포한 날부터 시행한다.</부칙내용></부칙></LawService>".as_bytes().to_vec(),
        promulgation: "20240101".into(), enforcement: "20240101".into(),
        amendment: "제정".into(), repeal: false, markdown: b"---\nname: test\n---\nbody\n".to_vec(),
        secondary_name: String::new(), secondary_number: 0, serial: revision,
        copy_priority: 0, copy_conflict: None,
    }
}

fn build<'a>(
    sources: &[SourceRevision],
    output: &'a Path,
    index: &'a Path,
    dataset: &'a str,
) -> EnforcementBuild<'a> {
    EnforcementBuild {
        dataset,
        output,
        index,
        readme: b"test\n",
        llm: None,
        fixed_point: dataset == "ordinances",
        sources: sources
            .iter()
            .map(|source| ListedSource {
                identity: source.identity.clone(),
                revision: source.revision.clone(),
                sha256: sha256(&source.xml),
            })
            .collect(),
        list_error: None,
        unparsable: Vec::new(),
        manifest: json!({"schema_version":1,"head_commit_sha":""}),
    }
}

fn compare(dataset: &str, sources: Vec<SourceRevision>) {
    compare_with(dataset, sources, None);
}

pub(super) fn compare_with(
    dataset: &str,
    sources: Vec<SourceRevision>,
    ledger: Option<&crate::llm_ledger::LlmLedger>,
) {
    let temp = tempfile::tempdir().unwrap();
    let old = temp.path().join("old.git");
    let new = temp.path().join("new.git");
    let old_index = temp.path().join("old.json");
    let new_index = temp.path().join("new.json");
    let mut reference = DatePlan::from_sources_checked(
        dataset,
        true,
        || Ok(sources.clone().into_iter().map(Ok)),
        false,
        ledger,
    )
    .unwrap();
    let (head, staged) = reference.replay(&old, b"test\n").unwrap();
    reference
        .publish_enforcement(
            staged,
            &head,
            &old_index,
            json!({"schema_version":1,"head_commit_sha":head}),
        )
        .unwrap();
    let read = |number: usize| Ok((sources[number].clone(), None));
    let mut record = RunRecord::default();
    let mut input = build(&sources, &new, &new_index, dataset);
    input.llm = ledger;
    build_enforcement(input, &read, &mut record).unwrap();
    assert_eq!(
        fs::read(&old_index).unwrap(),
        fs::read(&new_index).unwrap(),
        "{dataset} manifest"
    );
    assert_eq!(
        fs::read(old.join("HEAD")).unwrap(),
        fs::read(new.join("HEAD")).unwrap()
    );
    assert_eq!(
        fs::read(temp.path().join("old.git.label-date-applied.json")).unwrap(),
        fs::read(temp.path().join("new.git.label-date-applied.json")).unwrap()
    );
    let files = |root: &Path| {
        fs::read_dir(root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>()
    };
    assert!(
        !files(temp.path())
            .iter()
            .any(|name| name.to_string_lossy().contains(".plan-"))
    );
    let measured = record.value();
    assert!(measured["compiler_max_rss_kib"].as_i64().unwrap() > 0);
    assert!(measured["plan_store_max_bytes"].as_u64().unwrap() > 0);
    assert!(!record.plan_store.as_ref().unwrap().exists());
    assert!(!record.staging.as_ref().unwrap().exists());
}

#[test]
fn partitioned_plan_matches_full_plan() {
    for dataset in ["laws", "admrules", "ordinances"] {
        compare(dataset, vec![source("1", 1), source("2", 2)]);
    }
}

#[test]
fn identity_order_does_not_change_plan() {
    compare(
        "ordinances",
        vec![source("2", 1), source("1", 2), source("2", 3)],
    );
}

#[test]
fn equal_sort_keys_keep_source_order() {
    let mut sources = vec![source("1", 1), source("1", 1)];
    sources[0].secondary_name = "same".into();
    sources[1].secondary_name = "same".into();
    compare("ordinances", sources);
}

#[test]
fn shared_path_body_keeps_first_commit() {
    let mut sources = vec![source("1", 1), source("2", 2)];
    sources[1].canonical_path = sources[0].canonical_path.clone();
    compare("ordinances", sources);
}

#[test]
fn plan_store_is_exclusive_sibling() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("out.git");
    let path = plan_store_path(&output).unwrap();
    assert_eq!(path.parent(), output.parent());
    let hook = |_: &str| Ok(());
    let mut store = PlanStore::create(path.clone(), &hook).unwrap();
    assert!(PlanStore::create(path.clone(), &hook).is_err());
    assert!(path.exists());
    store.remove().unwrap();
}

#[test]
fn failure_removes_own_paths() {
    for stage in [
        "plan-db",
        "store-write",
        "index",
        "source-change",
        "resolve",
        "replay",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let prior = temp.path().join(".out.git.plan-prior");
        fs::create_dir(&prior).unwrap();
        let output = temp.path().join("out.git");
        let index = temp.path().join("index.json");
        let sources = vec![source("1", 1)];
        let read = |number: usize| {
            anyhow::ensure!(stage != "resolve", "injected source error");
            let mut source = sources[number].clone();
            if stage == "source-change" {
                source.xml.push(b' ');
            }
            Ok((source, None))
        };
        let hook = |at: &str| {
            anyhow::ensure!(at != stage, "injected {stage}");
            Ok(())
        };
        let mut record = RunRecord::default();
        assert!(
            build_enforcement_with(
                build(&sources, &output, &index, "ordinances"),
                &read,
                &mut record,
                &hook
            )
            .is_err()
        );
        assert!(!output.exists());
        assert!(!index.exists());
        assert!(!record.plan_store.as_ref().unwrap().exists());
        if let Some(staging) = record.staging.as_ref() {
            assert!(!staging.exists());
        }
        assert!(record.value()["compiler_max_rss_kib"].as_i64().unwrap() > 0);
        assert!(record.value()["plan_store_max_bytes"].is_u64());
        if stage == "plan-db" {
            // The database file was written before the failure, so the final size is observed.
            assert!(record.plan_store_max_bytes > 0);
        }
        assert!(prior.exists());
    }
}

#[test]
fn staging_collision_keeps_previous_paths() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("out.git");
    let index = temp.path().join("index.json");
    let staging = BareRepoWriter::staging_path(&output).unwrap();
    fs::create_dir(&staging).unwrap();
    fs::write(staging.join("previous"), b"keep").unwrap();
    let sources = vec![source("1", 1)];
    let read = |number: usize| Ok((sources[number].clone(), None));
    let mut record = RunRecord::default();
    assert!(
        build_enforcement(
            build(&sources, &output, &index, "ordinances"),
            &read,
            &mut record
        )
        .is_err()
    );
    assert_eq!(fs::read(staging.join("previous")).unwrap(), b"keep");
    assert!(!record.plan_store.unwrap().exists());
    assert!(!output.exists());
    assert!(!index.exists());
}

#[test]
fn first_error_matches_full_plan() {
    for dataset in ["laws", "admrules", "ordinances"] {
        let temp = tempfile::tempdir().unwrap();
        let output = temp.path().join("out.git");
        let index = temp.path().join("index.json");
        let sources = vec![source("2", 1), source("1", 2), source("3", 3)];
        let read = |number: usize| -> Result<(SourceRevision, Option<Prepared>)> {
            anyhow::ensure!(number != 1, "first read error");
            anyhow::ensure!(number != 2, "later read error");
            Ok((sources[number].clone(), None))
        };
        let expected = DatePlan::from_sources_with(
            dataset,
            true,
            (0..sources.len()).map(|number| read(number).map(|(source, _)| source)),
            false,
            None,
        )
        .err()
        .unwrap();
        let mut record = RunRecord::default();
        let found = build_enforcement(
            build(&sources, &output, &index, dataset),
            &read,
            &mut record,
        )
        .unwrap_err();
        assert_eq!(format!("{found:#}"), format!("{expected:#}"));
        assert!(!output.exists());
        for read_error in [false, true] {
            let read = |number: usize| -> Result<(SourceRevision, Option<Prepared>)> {
                let source = sources[number].clone();
                let mut prepared = Prepared::resolve(dataset, &source);
                if number == 0 {
                    prepared.occurrence.as_mut().unwrap().status = "invalid".into();
                }
                if number == 1 {
                    if read_error {
                        anyhow::bail!("read before validation");
                    }
                    prepared.occurrence = Err(anyhow::anyhow!("resolve before validation"));
                }
                Ok((source, Some(prepared)))
            };
            let expected = DatePlan::from_prepared(
                dataset,
                true,
                (0..sources.len()).map(|number| {
                    read(number).map(|(source, prepared)| (source, prepared.unwrap()))
                }),
            )
            .err()
            .unwrap();
            let mut record = RunRecord::default();
            let found = build_enforcement(
                build(&sources, &output, &index, dataset),
                &read,
                &mut record,
            )
            .unwrap_err();
            assert_eq!(format!("{found:#}"), format!("{expected:#}"));
        }
        let read = |number: usize| {
            let source = sources[number].clone();
            let mut prepared = Prepared::resolve(dataset, &source);
            prepared.occurrence.as_mut().unwrap().status = "invalid".into();
            Ok((source, Some(prepared)))
        };
        let expected = DatePlan::from_prepared(
            dataset,
            true,
            (0..sources.len())
                .map(|number| read(number).map(|(source, prepared)| (source, prepared.unwrap()))),
        )
        .err()
        .unwrap();
        let found = build_enforcement(
            build(&sources, &output, &index, dataset),
            &read,
            &mut RunRecord::default(),
        )
        .unwrap_err();
        assert_eq!(format!("{found:#}"), format!("{expected:#}"));
    }
}

#[test]
fn resource_record_is_written() {
    let record = RunRecord::default().value();
    assert!(record["compiler_max_rss_kib"].as_i64().unwrap() > 0);
    assert!(record["children_max_rss_kib"].is_i64());
    assert_eq!(record["plan_store_max_bytes"], 0);
    compare("ordinances", vec![source("1", 1)]);
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("out.git");
    let index = temp.path().join("index.json");
    let sources = vec![source("1", 1)];
    let read =
        |_: usize| -> Result<(SourceRevision, Option<Prepared>)> { anyhow::bail!("read failure") };
    let mut failed = RunRecord::default();
    assert!(
        build_enforcement(
            build(&sources, &output, &index, "ordinances"),
            &read,
            &mut failed
        )
        .is_err()
    );
    let value = failed.value();
    assert!(value["compiler_max_rss_kib"].as_i64().unwrap() > 0);
    assert!(value["children_max_rss_kib"].is_i64());
    assert!(value["plan_store_max_bytes"].is_u64());
}
thread_local! {
    static INPUT_DROP: std::cell::RefCell<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>> = const { std::cell::RefCell::new(None) };
    static APPLIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) fn inputs_released(plan: &DiskPlan<'_>) {
    assert!(plan.listed.is_empty());
    assert_eq!(plan.listed.capacity(), 0);
    INPUT_DROP.with(|state| {
        if let Some(dropped) = state.borrow().as_ref() {
            assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
        }
    });
}

pub(super) trait ProbeSender {
    fn probe_send(&self) -> bool;
}

impl ProbeSender for std::sync::mpsc::SyncSender<Result<Planned>> {
    fn probe_send(&self) -> bool {
        match self.try_send(Ok(Planned::Skipped)) {
            Ok(()) => true,
            Err(std::sync::mpsc::TrySendError::Full(_)) => false,
            Err(error) => panic!("probe channel disconnected: {error}"),
        }
    }
}

impl ProbeSender for std::sync::mpsc::Sender<Result<Planned>> {
    fn probe_send(&self) -> bool {
        self.send(Ok(Planned::Skipped)).unwrap();
        true
    }
}

pub(super) fn bounded_results(
    sender: &impl ProbeSender,
    receiver: &std::sync::mpsc::Receiver<Result<Planned>>,
    capacity: usize,
) {
    assert!(capacity <= 2);
    for _ in 0..capacity {
        assert!(sender.probe_send());
    }
    assert!(
        !sender.probe_send(),
        "expected Full at the result channel bound"
    );
    for _ in 0..capacity {
        assert!(matches!(receiver.try_recv(), Ok(Ok(Planned::Skipped))));
    }
    assert!(matches!(
        receiver.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
}

pub(super) fn result_applied() {
    APPLIED.with(|count| count.set(count.get() + 1));
}

pub(super) fn check_owned_fixed_point(sources: Vec<SourceRevision>) {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    struct Input {
        sources: Vec<SourceRevision>,
        dropped: Arc<AtomicBool>,
        reads: Arc<AtomicUsize>,
    }
    impl Drop for Input {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }
    impl Input {
        fn read(&self, number: usize) -> Result<(SourceRevision, Option<Prepared>)> {
            assert!(!self.dropped.load(Ordering::SeqCst));
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok((self.sources[number].clone(), None))
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("out.git");
    let index = temp.path().join("index.json");
    let dropped = Arc::new(AtomicBool::new(false));
    let reads = Arc::new(AtomicUsize::new(0));
    let build = build(&sources, &output, &index, "ordinances");
    let count = sources.len();
    let input = Input {
        sources,
        dropped: dropped.clone(),
        reads: reads.clone(),
    };
    INPUT_DROP.with(|state| *state.borrow_mut() = Some(dropped.clone()));
    APPLIED.with(|value| value.set(0));
    let result = build_enforcement(
        build,
        move |number| input.read(number),
        &mut RunRecord::default(),
    );
    INPUT_DROP.with(|state| state.borrow_mut().take());
    result.unwrap();
    assert!(dropped.load(Ordering::SeqCst));
    assert!(reads.load(Ordering::SeqCst) > count);
    assert!(APPLIED.with(|value| value.get()) >= 2);
}

pub(super) fn result_pending(pending: &std::sync::atomic::AtomicUsize, workers: usize) {
    let count = pending.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    assert!(
        count <= workers * 2 + 1,
        "completed plans accumulated without application"
    );
}

#[test]
fn planning_inputs_end_before_replay() {
    let sources: Vec<_> = (1..=20)
        .map(|number| source(&number.to_string(), number))
        .collect();
    compare("ordinances", sources.clone());
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("out.git");
    let index = temp.path().join("index.json");
    // The same count as `plan_identities` (20 identities): with one CPU there is one worker,
    // and a barrier for two would wait forever.
    let workers = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(2);
    let entered = std::sync::Barrier::new(workers);
    let read = |number: usize| {
        if number < 2 {
            entered.wait();
        }
        anyhow::ensure!(number != 0, "low source error");
        Ok((sources[number].clone(), None))
    };
    let hook = |stage: &str| {
        anyhow::ensure!(stage != "store-write", "fatal store error");
        Ok(())
    };
    let mut record = RunRecord::default();
    let error = build_enforcement_with(
        build(&sources, &output, &index, "ordinances"),
        read,
        &mut record,
        &hook,
    )
    .unwrap_err();
    if workers == 2 {
        assert_eq!(error.to_string(), "fatal store error");
    } else {
        // One worker may plan the next identity before the low source error stops it, so the
        // fatal error happens or not; both runs end with the error of the higher class.
        assert!(["fatal store error", "low source error"].contains(&error.to_string().as_str()));
    }
    assert!(!output.exists());
    assert!(!record.plan_store.unwrap().exists());
}

thread_local! {
    static SQL_PHASE: std::cell::RefCell<Option<std::sync::Arc<SqlPhase>>> = const { std::cell::RefCell::new(None) };
}
struct SqlPhase {
    committed: std::sync::atomic::AtomicBool,
    released: std::sync::atomic::AtomicBool,
    phases: std::sync::atomic::AtomicUsize,
}
pub(super) fn database_committed() {
    SQL_PHASE.with(|state| {
        if let Some(state) = state.borrow().as_ref() {
            state
                .committed
                .store(true, std::sync::atomic::Ordering::SeqCst);
            assert_eq!(state.phases.load(std::sync::atomic::Ordering::SeqCst), 0);
            state
                .released
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
    });
}
pub(super) fn phase_entered() {
    SQL_PHASE.with(|state| {
        if let Some(state) = state.borrow().as_ref() {
            state
                .phases
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            panic!("incomplete database round entered a later phase");
        }
    });
}
#[test]
fn sqlite_partial_commit_waits_for_workers_and_preserves_outputs() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("out.git");
    let index = temp.path().join("index.json");
    let old = temp.path().join("previous.git");
    fs::create_dir(&old).unwrap();
    fs::write(old.join("keep"), b"unchanged").unwrap();
    let sources = vec![source("1", 1), source("2", 2)];
    let state = Arc::new(SqlPhase {
        committed: AtomicBool::new(false),
        released: AtomicBool::new(false),
        phases: AtomicUsize::new(0),
    });
    SQL_PHASE.with(|slot| *slot.borrow_mut() = Some(state.clone()));
    let read_state = state.clone();
    let read = |number: usize| {
        if number == 1 {
            while !read_state.released.load(Ordering::SeqCst) {
                std::thread::yield_now();
            }
            anyhow::bail!("late source failure");
        }
        let mut value = sources[number].clone();
        value.markdown = vec![b'x'; (8 << 20) + 1];
        Ok((value, None))
    };
    let hook = |stage: &str| {
        anyhow::ensure!(stage != "db-after-commit", "injected DB failure");
        Ok(())
    };
    let mut record = RunRecord::default();
    let result = build_enforcement_with(
        build(&sources, &output, &index, "ordinances"),
        read,
        &mut record,
        &hook,
    );
    SQL_PHASE.with(|slot| slot.borrow_mut().take());
    assert!(result.is_err());
    assert!(state.committed.load(Ordering::SeqCst));
    assert_eq!(state.phases.load(Ordering::SeqCst), 0);
    assert!(!output.exists());
    assert!(!index.exists());
    assert!(!record.plan_store.unwrap().exists());
    assert_eq!(fs::read(old.join("keep")).unwrap(), b"unchanged");
}
pub(super) fn partial_commit_requested() -> bool {
    SQL_PHASE.with(|state| state.borrow().is_some())
}

thread_local! {
    static SWAP_RANKS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(super) fn before_rank_check(plan: &mut DiskPlan<'_>) {
    if SWAP_RANKS.with(|state| state.get()) == Some(false) {
        plan.db.swap_ranks(true, 0, 1);
        SWAP_RANKS.with(|state| state.set(Some(true)));
    }
}

#[test]
fn swapped_ranks_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("out.git");
    let index = temp.path().join("index.json");
    let sources = vec![source("1", 1), source("2", 2)];
    let read = |number: usize| Ok((sources[number].clone(), None));
    SWAP_RANKS.with(|state| state.set(Some(false)));
    let result = build_enforcement_with(
        build(&sources, &output, &index, "admrules"),
        read,
        &mut RunRecord::default(),
        &|_| Ok(()),
    );
    assert_eq!(SWAP_RANKS.with(|state| state.take()), Some(true));
    assert_eq!(
        result.unwrap_err().to_string(),
        "DATE_INDEX_INVALID: duplicate, unsafe, or unordered rank"
    );
    assert!(!output.exists());
}


#[test]
fn laws_secondary_key_order() {
    // One date group, all with a promulgation date: the laws key is name, number, serial.
    let mut a = source("1", 1);
    a.secondary_name = "b".into();
    a.secondary_number = 1;
    let mut b = source("2", 2);
    b.secondary_name = "a".into();
    b.secondary_number = 3;
    let mut c = source("3", 3);
    c.secondary_name = "a".into();
    c.secondary_number = 2;
    compare("laws", vec![a, b, c]);
}

#[test]
fn list_error_after_listed_source_error() {
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("out.git");
    let index = temp.path().join("index.json");
    let sources = vec![source("1", 1), source("2", 2)];
    let read = |number: usize| -> Result<(SourceRevision, Option<Prepared>)> {
        anyhow::ensure!(number != 1, "listed source error");
        Ok((sources[number].clone(), None))
    };
    let expected = DatePlan::from_sources_with(
        "admrules",
        true,
        (0..sources.len())
            .map(|number| read(number).map(|(source, _)| source))
            .chain(std::iter::once(Err(anyhow::anyhow!("list error")))),
        false,
        None,
    )
    .err()
    .unwrap();
    let mut input = build(&sources, &output, &index, "admrules");
    input.list_error = Some(anyhow::anyhow!("list error"));
    let found = build_enforcement(input, &read, &mut RunRecord::default()).unwrap_err();
    assert_eq!(format!("{found:#}"), format!("{expected:#}"));
}
