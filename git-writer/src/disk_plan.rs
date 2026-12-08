// The disk plan of an enforcement build (compiler#44, docs/disk-date-plan.md). It gives the same
// repository, index and diagnostic file as `DatePlan::assemble`, `DatePlan::replay` and
// `DatePlan::publish_enforcement`, which stay the reference. Memory holds light rows only: the
// plan is assembled one identity at a time, and bodies and evidence go to a plan store on disk.
// This file is included into `date_index.rs`.

#[path = "plan_db.rs"]
mod plan_db;

#[cfg(test)]
#[path = "disk_plan_tests.rs"]
mod disk_plan_tests;

/// One source of the source list of an enforcement build (P0). The list order is the order in
/// which the full plan receives its sources.
pub struct ListedSource {
    /// Legal identity of the source.
    pub identity: String,
    /// Source revision identifier.
    pub revision: String,
    /// SHA-256 (hex) of the source bytes at their first read.
    pub sha256: String,
}

/// Reads one listed source again: the source with its exact bytes and rendered body, and the
/// resolved occurrence when the compiler resolves it itself.
pub type ReadSource<'a> = &'a (dyn Fn(usize) -> Result<(SourceRevision, Option<Prepared>)> + Sync);

/// The input of `build_enforcement`.
pub struct EnforcementBuild<'a> {
    /// Dataset name of the plan.
    pub dataset: &'a str,
    /// Final path of the output repository.
    pub output: &'a Path,
    /// Final path of the date index (the manifest).
    pub index: &'a Path,
    /// README of the first commit.
    pub readme: &'a [u8],
    /// The LLM ledger of the build (compiler#2).
    pub llm: Option<&'a crate::llm_ledger::LlmLedger>,
    /// Runs the fixed point of `DatePlan::from_sources_checked` (ordinances).
    pub fixed_point: bool,
    /// The source list (P0).
    pub sources: Vec<ListedSource>,
    /// An error of the source list after the listed sources: the source after them failed.
    pub list_error: Option<anyhow::Error>,
    /// Source copies left out of the index (`DatePlan::record_unparsable`): file and error.
    pub unparsable: Vec<(String, String)>,
    /// The manifest fields of the compiler, as given to `DatePlan::publish_enforcement`. The
    /// build sets `head_commit_sha` to the head of the repository.
    pub manifest: Value,
}

/// The run record of an enforcement build (T9, T11): the paths that the run created and the
/// resources that it used. `emit` writes it to the standard error as one JSON line.
#[derive(Default)]
pub struct RunRecord {
    plan_store: Option<PathBuf>,
    staging: Option<PathBuf>,
    plan_store_max_bytes: u64,
}

impl RunRecord {
    /// The record with the resource use of the process up to now.
    pub fn value(&self) -> Value {
        json!({
            "compiler_max_rss_kib": max_rss(libc::RUSAGE_SELF),
            "children_max_rss_kib": max_rss(libc::RUSAGE_CHILDREN),
            "plan_store": self.plan_store.as_ref().map(|path| path.display().to_string()),
            "plan_store_max_bytes": self.plan_store_max_bytes,
            "staging": self.staging.as_ref().map(|path| path.display().to_string()),
        })
    }

    /// Writes the record to the standard error.
    pub fn emit(&self) {
        eprintln!("run record: {}", self.value());
    }
}

/// The largest resident set size in KiB of the process (`RUSAGE_SELF`) or of the largest child
/// that it waited for (`RUSAGE_CHILDREN`), or -1 when the system cannot tell.
/// On Linux, a child that starts with vfork or posix_spawn gets the high-water RSS of this
/// process at exec. Thus the child value is only an upper bound of the Git child use.
fn max_rss(who: libc::c_int) -> i64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `getrusage` writes only the structure that the pointer gives.
    if unsafe { libc::getrusage(who, usage.as_mut_ptr()) } != 0 {
        return -1;
    }
    // SAFETY: the call succeeded, so it filled the structure; it started zeroed.
    unsafe { usage.assume_init() }.ru_maxrss
}

/// Builds an enforcement repository, its date index and its diagnostic file from a source list
/// (P0). `read` reads a listed source again. The result equals the build of
/// `DatePlan::from_sources_with` (or `from_sources_checked` with `fixed_point`, or `from_prepared`
/// when `read` resolves), `replay` and `publish_enforcement` with the same sources.
pub fn build_enforcement(
    build: EnforcementBuild<'_>,
    read: impl Fn(usize) -> Result<(SourceRevision, Option<Prepared>)> + Sync,
    record: &mut RunRecord,
) -> Result<()> {
    build_enforcement_with(build, read, record, &|_| Ok(()))
}

/// `build_enforcement` with a hook that tests use to make a step fail.
fn build_enforcement_with(
    build: EnforcementBuild<'_>,
    read: impl Fn(usize) -> Result<(SourceRevision, Option<Prepared>)> + Sync,
    record: &mut RunRecord,
    hook: &(dyn Fn(&str) -> Result<()> + Sync),
) -> Result<()> {
    let path = plan_store_path(build.output)?;
    let store = PlanStore::create(path.clone(), hook)?;
    record.plan_store = Some(path.clone());
    let mut plan = match DiskPlan::new(&build, store) {
        Ok(plan) => plan,
        Err((error, store)) => return finish(Err(error), store, None, record),
    };
    let result = plan.run(build, read, record);
    let DiskPlan { store, db, .. } = plan;
    finish(result, store, Some(db), record)
}

/// Ends a build: observes the final size of the plan store, closes the database and removes
/// the store. A cleanup error keeps the path that is left in the error context.
fn finish(
    result: Result<()>,
    mut store: PlanStore<'_>,
    db: Option<plan_db::PlanDb>,
    record: &mut RunRecord,
) -> Result<()> {
    let path = store.path.clone();
    let observed = fs::read_dir(&path).and_then(|entries| {
        entries
            .map(|entry| {
                entry
                    .and_then(|entry| entry.metadata())
                    .map(|metadata| metadata.len())
            })
            .try_fold(0_u64, |sum, length| length.map(|length| sum + length))
    });
    record.plan_store_max_bytes = store.max_bytes.max(observed.unwrap_or(0));
    drop(db);
    match (result, store.remove()) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => Err(error).context(format!(
            "recovery left paths: [{:?}]: {cleanup}",
            path.display().to_string()
        )),
        (Ok(()), Err(cleanup)) => {
            Err(cleanup).context(format!("cannot remove plan store {}", path.display()))
        }
    }
}

/// A new plan store path next to the output: the output name, the process and the time.
fn plan_store_path(output: &Path) -> Result<PathBuf> {
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = output
        .file_name()
        .and_then(|name| name.to_str())
        .with_context(|| format!("invalid output path: {}", output.display()))?;
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    Ok(parent.join(format!(".{name}.plan-{}-{time}", std::process::id())))
}

/// A place in the plan store: offset and length.
type Loc = (u64, u32);

/// The plan store (design 2): a directory that only this run creates, with an append-only data
/// file and the staged index. It goes away with the run, also when the run panics.
struct PlanStore<'a> {
    path: PathBuf,
    data: std::io::BufWriter<fs::File>,
    len: u64,
    max_bytes: u64,
    armed: bool,
    hook: &'a (dyn Fn(&str) -> Result<()> + Sync),
}

impl<'a> PlanStore<'a> {
    /// Creates the store directory exclusively. An existing path is an error.
    fn create(path: PathBuf, hook: &'a (dyn Fn(&str) -> Result<()> + Sync)) -> Result<Self> {
        fs::create_dir(&path)
            .with_context(|| format!("cannot create plan store {}", path.display()))?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path.join("data"));
        match file {
            Ok(file) => Ok(Self {
                path,
                data: std::io::BufWriter::with_capacity(1 << 20, file),
                len: 0,
                max_bytes: 0,
                armed: true,
                hook,
            }),
            Err(error) => {
                let cleanup = fs::remove_dir_all(&path);
                Err(error).with_context(|| {
                    format!(
                        "cannot create plan store {}; cleanup: {:?}",
                        path.display(),
                        cleanup.err()
                    )
                })
            }
        }
    }

    /// Appends one record.
    fn append(&mut self, bytes: &[u8]) -> Result<Loc> {
        (self.hook)("store-write")?;
        let length = u32::try_from(bytes.len()).context("plan store record is too large")?;
        self.data
            .write_all(bytes)
            .with_context(|| format!("cannot write plan store {}", self.path.display()))?;
        let at = self.len;
        self.len += bytes.len() as u64;
        self.max_bytes = self.max_bytes.max(self.len);
        Ok((at, length))
    }

    /// Writes the buffered records, so the data file can be read.
    fn flush(&mut self) -> Result<()> {
        self.data
            .flush()
            .with_context(|| format!("cannot write plan store {}", self.path.display()))
    }

    /// Reads records that `flush` wrote.
    fn reader(&self) -> StoreReader<'_> {
        StoreReader(self.data.get_ref())
    }

    /// Reads one record.
    fn read(&mut self, at: Loc) -> Result<Vec<u8>> {
        self.flush()?;
        self.reader().read(at)
    }

    /// The path of the staged index in the store.
    fn index_path(&self) -> PathBuf {
        self.path.join("index.json")
    }

    /// Removes the store.
    fn remove(&mut self) -> std::io::Result<()> {
        self.armed = false;
        fs::remove_dir_all(&self.path)
    }
}

impl Drop for PlanStore<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// Reads records of a flushed plan store.
#[derive(Clone, Copy)]
struct StoreReader<'a>(&'a fs::File);

impl StoreReader<'_> {
    fn read(self, (at, length): Loc) -> Result<Vec<u8>> {
        use std::os::unix::fs::FileExt;
        let mut bytes = vec![0_u8; length as usize];
        self.0
            .read_exact_at(&mut bytes, at)
            .context("cannot read plan store")?;
        Ok(bytes)
    }
}

/// The final status of an occurrence.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Status {
    Confirmed,
    Estimated,
    Llm,
    Unresolved,
    Undated,
    #[default]
    Other,
}

impl Status {
    fn of(text: &str) -> Self {
        match text {
            "confirmed" => Self::Confirmed,
            "estimated" => Self::Estimated,
            "llm" => Self::Llm,
            "unresolved" => Self::Unresolved,
            "undated" => Self::Undated,
            _ => Self::Other,
        }
    }
}

/// Row flags: the checks of `DatePlan::validate_occurrences` that need the occurrence, and the
/// marks that the fixed point reads.
const VALID_DATES: u8 = 1;
const COHERENT: u8 = 2;
const RAW_KEPT: u8 = 4;
const OWN_ADDENDUM: u8 = 8;
const RULE2_WITHDRAWN: u8 = 16;
const KNOWN_HASH: u8 = 32;

/// A progress line goes to stderr after this many planned identities (P1) or replayed dated
/// sources (P3). The test fixtures stay below both counts, so their stderr does not change.
const PROGRESS_IDENTITIES: usize = 1000;
const PROGRESS_SOURCES: usize = 10_000;

/// The light row of one source (design P1): the order keys, the checks and the store places.
#[derive(Default, Serialize, Deserialize)]
struct SourceRow {
    identity: u32,
    revision: u32,
    occurrence: u32,
    serial: u64,
    secondary_number: u64,
    canonical_path: Box<str>,
    secondary_name: Box<str>,
    source_path: Box<str>,
    copy_priority: u8,
    repeal: bool,
    status: Status,
    promulgation: Option<Box<str>>,
    /// The enforcement date, or the exposure date without one (`DatePlan::event_date`).
    event: Option<Box<str>>,
    flags: u8,
    promulgation_rank: Option<u64>,
    enforcement_rank: Option<u64>,
    /// Name, category, reason and front matter of the replay (`ReplayInput`).
    input: Loc,
    markdown: Loc,
}

/// The light row of one revision copy.
#[derive(Serialize, Deserialize)]
struct RevisionRow {
    identity: u32,
    revision: Box<str>,
    copy_id: Box<str>,
    first_source: u32,
    /// The revision as assembled, without ranks.
    record: Loc,
    /// SHA-256 of the replay body of the first source, once the replay needs it.
    body_hash: Option<[u8; 32]>,
    /// The published revision (P4).
    published: Loc,
}

/// One identity with its sources and revision copies in source order.
struct IdentityRow {
    name: Box<str>,
    sources: Vec<u32>,
    revisions: Vec<u32>,
    /// Its `cross_check_repeal_refs` (design P1).
    refs: Option<Loc>,
}

/// What the replay reads of a source besides its body.
#[derive(Serialize, Deserialize)]
struct ReplayInput {
    name: String,
    category: String,
    reason: String,
    header: String,
}

/// The rows of one identity that a P1 worker assembled.
struct IdentityPlan {
    identity: u32,
    rows: Vec<(u32, SourceRow)>,
    revisions: Vec<(u32, Loc)>,
    refs: Option<Loc>,
}

/// The result of a P1 worker for one identity.
enum Planned {
    Done(IdentityPlan),
    /// A source error at a source number.
    Failed(usize, anyhow::Error),
    /// An identity plan failed after its sources resolved.
    PlanFailed(usize, anyhow::Error),
    /// An earlier source failed, so this identity no longer matters.
    Skipped,
}

/// The largest total size of the identity file fragments that the replay keeps (design P3).
const FRAGMENT_CACHE_BYTES: usize = 256 << 20;

/// Fragments of identity files kept while their occurrences stay the same (`SnapshotCache`).
#[derive(Default)]
struct FragmentCache {
    fragments: std::collections::HashMap<u32, (usize, Vec<u8>)>,
    bytes: usize,
}

impl FragmentCache {
    fn get(&self, revision: u32, count: usize) -> Option<Vec<u8>> {
        self.fragments
            .get(&revision)
            .filter(|(cached, _)| *cached == count)
            .map(|(_, fragment)| fragment.clone())
    }

    /// Keeps a fragment. The cache drops all fragments when it would grow past its limit; a
    /// dropped fragment is built again with the same bytes.
    fn put(&mut self, revision: u32, count: usize, fragment: Vec<u8>) {
        if fragment.len() > FRAGMENT_CACHE_BYTES {
            return;
        }
        if self.bytes + fragment.len() > FRAGMENT_CACHE_BYTES {
            self.fragments.clear();
            self.bytes = 0;
        }
        self.bytes += fragment.len();
        if let Some((_, old)) = self.fragments.insert(revision, (count, fragment)) {
            self.bytes -= old.len();
        }
    }
}

/// The plan of an enforcement build in light rows and a plan store.
struct DiskPlan<'a> {
    dataset: String,
    llm: Option<&'a crate::llm_ledger::LlmLedger>,
    listed: Vec<ListedSource>,
    source_count: usize,
    revision_count: usize,
    db: plan_db::PlanDb,
    identities: Vec<IdentityRow>,
    /// The identities in name order.
    sorted: Vec<u32>,
    store: PlanStore<'a>,
    snapshots: Vec<Value>,
    unparsable: Vec<Loc>,
}

impl<'a> DiskPlan<'a> {
    /// Groups the source list by identity and revision copy (P0 and P1). On an error it gives
    /// the store back, so the caller removes it as on the other failure paths.
    #[allow(clippy::result_large_err)]
    fn new(
        build: &EnforcementBuild<'a>,
        store: PlanStore<'a>,
    ) -> std::result::Result<Self, (anyhow::Error, PlanStore<'a>)> {
        let rows = (|| -> Result<_> {
            let mut identities: Vec<IdentityRow> = Vec::new();
            let mut db = plan_db::PlanDb::open(&store.path.join("plan.sqlite"))?;
            (store.hook)("plan-db")?;
            let mut revision_count = 0;
            let mut by_name: std::collections::HashMap<&str, u32> =
                std::collections::HashMap::new();
            let mut copies: std::collections::HashMap<(u32, &str, &str), u32> =
                std::collections::HashMap::new();
            let mut initial_revisions = Vec::new();
            for (number, source) in build.sources.iter().enumerate() {
                let identity = *by_name.entry(&source.identity).or_insert_with(|| {
                    identities.push(IdentityRow {
                        name: source.identity.as_str().into(),
                        sources: Vec::new(),
                        revisions: Vec::new(),
                        refs: None,
                    });
                    identities.len() as u32 - 1
                });
                let revision = *copies
                    .entry((identity, &source.revision, &source.sha256))
                    .or_insert_with(|| {
                        let revision_row = RevisionRow {
                            identity,
                            revision: source.revision.as_str().into(),
                            copy_id: source.sha256.as_str().into(),
                            first_source: number as u32,
                            record: (0, 0),
                            body_hash: None,
                            published: (0, 0),
                        };
                        let number = revision_count;
                        revision_count += 1;
                        initial_revisions.push((number, revision_row));
                        identities[identity as usize].revisions.push(number as u32);
                        number as u32
                    });
                identities[identity as usize].sources.push(number as u32);
                db.put(
                    0,
                    number as u32,
                    identity,
                    &serde_json::to_vec(&SourceRow {
                        identity,
                        revision,
                        ..SourceRow::default()
                    })?,
                )?;
                for (number, row) in initial_revisions.drain(..) {
                    db.put(1, number as u32, identity, &serde_json::to_vec(&row)?)?;
                }
            }
            Ok((db, identities, revision_count))
        })();
        let (db, identities, revision_count) = match rows {
            Ok(rows) => rows,
            Err(error) => return Err((error, store)),
        };
        let mut sorted: Vec<u32> = (0..identities.len() as u32).collect();
        sorted.sort_by(|left, right| {
            identities[*left as usize]
                .name
                .cmp(&identities[*right as usize].name)
        });
        Ok(Self {
            dataset: build.dataset.to_owned(),
            llm: build.llm,
            listed: Vec::new(),
            source_count: build.sources.len(),
            revision_count,
            db,
            identities,
            sorted,
            store,
            snapshots: Vec::new(),
            unparsable: Vec::new(),
        })
    }

    fn row(&self, number: usize) -> Result<SourceRow> {
        Ok(serde_json::from_slice(&self.db.get(0, number as u32)?)?)
    }

    fn revision(&self, number: u32) -> Result<RevisionRow> {
        Ok(serde_json::from_slice(&self.db.get(1, number)?)?)
    }

    fn put_revision(&mut self, number: u32, row: &RevisionRow) -> Result<()> {
        self.db
            .put(1, number, row.identity, &serde_json::to_vec(row)?)
    }

    /// Runs P1 to P4 and the publication.
    fn run(
        &mut self,
        build: EnforcementBuild<'_>,
        read: impl Fn(usize) -> Result<(SourceRevision, Option<Prepared>)> + Sync,
        record: &mut RunRecord,
    ) -> Result<()> {
        let EnforcementBuild {
            output,
            index,
            readme,
            fixed_point,
            sources,
            list_error,
            unparsable,
            manifest,
            ..
        } = build;
        self.listed = sources;
        for (file, error) in &unparsable {
            let at = self
                .store
                .append(&serde_json::to_vec(&json!({"file": file, "error": error}))?)?;
            self.unparsable.push(at);
        }
        drop(unparsable);
        // P1. A source error is reported in source order, after an error of the source list.
        let mut excluded = BTreeSet::new();
        let mut rule2_off = BTreeSet::new();
        let mut failure = list_error.map(|error| (self.listed.len(), error));
        let all: Vec<u32> = (0..self.identities.len() as u32).collect();
        self.plan_identities(&all, &read, &excluded, &rule2_off, &mut failure)?;
        if let Some((_, error)) = failure {
            return Err(error);
        }
        // P2. The ranks and the checks of the whole plan; with `fixed_point` the loop of
        // `DatePlan::from_sources_checked`.
        loop {
            #[cfg(test)]
            disk_plan_tests::before_rank(self);
            self.rank_and_validate()?;
            #[cfg(test)]
            disk_plan_tests::after_rank_db(self)?;
            if !fixed_point {
                break;
            }
            let violations = self.replay_violations()?;
            let withdrawn = self.rule2_withdrawn()?;
            if violations.is_empty() && withdrawn.is_empty() {
                break;
            }
            let mut changed = BTreeSet::new();
            for key in &violations {
                if !excluded.contains(key) {
                    changed.insert(key.0.clone());
                }
            }
            for key in &withdrawn {
                if !rule2_off.contains(key) {
                    changed.insert(key.0.clone());
                }
            }
            excluded.extend(violations);
            rule2_off.extend(withdrawn);
            let again: Vec<u32> = self
                .sorted
                .iter()
                .copied()
                .filter(|identity| changed.contains(&*self.identities[*identity as usize].name))
                .collect();
            self.plan_identities(&again, &read, &excluded, &rule2_off, &mut failure)?;
            if let Some((_, error)) = failure {
                return Err(error);
            }
        }
        drop(read);
        drop(std::mem::take(&mut self.listed));
        #[cfg(test)]
        disk_plan_tests::inputs_released(self);
        // P3.
        let (head, staged) = self.replay(output, readme, record)?;
        // P4 and the publication.
        self.publish(staged, &head, index, manifest)
    }

    /// P1: assembles the given identities with up to one worker per core. A source error keeps
    /// the error of the lowest source number in `failure`; a store error ends the step.
    fn plan_identities(
        &mut self,
        which: &[u32],
        read: ReadSource<'_>,
        excluded: &BTreeSet<(String, String)>,
        rule2_off: &BTreeSet<(String, String)>,
        failure: &mut Option<(usize, anyhow::Error)>,
    ) -> Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let limit = AtomicUsize::new(failure.as_ref().map_or(usize::MAX, |(at, _)| *at));
        let next = AtomicUsize::new(0);
        let workers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZeroUsize::get)
            .min(2)
            .min(which.len())
            .max(1);
        #[cfg(test)]
        let hook = self.store.hook;
        let worker = Worker {
            dataset: &self.dataset,
            llm: self.llm,
            listed: &self.listed,
            identities: &self.identities,
            store: std::sync::Mutex::new(&mut self.store),
            read,
            excluded,
            rule2_off,
            limit: &limit,
        };
        let mut refs: Vec<_> = self
            .identities
            .iter()
            .map(|identity| identity.refs)
            .collect();
        #[cfg(test)]
        let pending = AtomicUsize::new(0);
        let mut fatal = None;
        let mut plan_failure: Option<(usize, anyhow::Error)> = None;
        std::thread::scope(|scope| {
            let (sender, receiver) = std::sync::mpsc::sync_channel(workers);
            #[cfg(test)]
            disk_plan_tests::bounded_results(&sender, &receiver, workers);
            for _ in 0..workers {
                let sender = sender.clone();
                let (worker, next) = (&worker, &next);
                #[cfg(test)]
                let pending = &pending;
                scope.spawn(move || {
                    loop {
                        let at = next.fetch_add(1, Ordering::SeqCst);
                        let Some(identity) = which.get(at) else {
                            break;
                        };
                        let result = worker.plan(*identity);
                        let stop = result.is_err();
                        #[cfg(test)]
                        disk_plan_tests::result_pending(pending, workers);
                        if sender.send(result).is_err() || stop {
                            break;
                        }
                    }
                });
            }
            drop(sender);
            let mut received = 0_usize;
            for result in receiver {
                received += 1;
                if received.is_multiple_of(PROGRESS_IDENTITIES) {
                    eprintln!("P1: {received}/{} identities planned", which.len());
                }
                #[cfg(test)]
                let expected = match &result {
                    Ok(Planned::Done(plan)) => {
                        plan.rows.first().map(|(number, row)| (*number, row.input))
                    }
                    _ => None,
                };
                match result {
                    Ok(Planned::Done(plan)) => {
                        let updated = (|| -> Result<()> {
                            for (number, row) in plan.rows {
                                self.db
                                    .put(0, number, row.identity, &serde_json::to_vec(&row)?)?;
                            }
                            for (revision, record) in plan.revisions {
                                let mut row = serde_json::from_slice::<RevisionRow>(
                                    &self.db.get(1, revision)?,
                                )?;
                                row.record = record;
                                self.db.put(
                                    1,
                                    revision,
                                    row.identity,
                                    &serde_json::to_vec(&row)?,
                                )?;
                            }
                            refs[plan.identity as usize] = plan.refs;
                            #[cfg(test)]
                            if disk_plan_tests::partial_commit_requested() {
                                self.db.commit()?;
                                hook("db-after-commit")?;
                            }
                            #[cfg(test)]
                            disk_plan_tests::result_applied();
                            Ok(())
                        })();
                        if let Err(error) = updated {
                            limit.store(0, Ordering::SeqCst);
                            fatal.get_or_insert(error);
                        }
                    }
                    Ok(Planned::Skipped) => {}
                    Ok(Planned::PlanFailed(at, error)) => {
                        if plan_failure.as_ref().is_none_or(|(known, _)| at < *known) {
                            plan_failure = Some((at, error));
                        }
                    }
                    Ok(Planned::Failed(at, error)) => {
                        if failure.as_ref().is_none_or(|(known, _)| at < *known) {
                            limit.fetch_min(at, Ordering::SeqCst);
                            *failure = Some((at, error));
                        }
                    }
                    Err(error) => {
                        limit.store(0, Ordering::SeqCst);
                        fatal.get_or_insert(error);
                    }
                }
                #[cfg(test)]
                if let Some((number, input)) = expected {
                    assert_eq!(
                        serde_json::from_slice::<SourceRow>(&self.db.get(0, number).unwrap())
                            .unwrap()
                            .input,
                        input,
                        "result was not applied immediately"
                    );
                }
                #[cfg(test)]
                pending.fetch_sub(1, Ordering::SeqCst);
            }
        });
        if let Some(error) = fatal {
            return Err(error);
        }
        if failure.is_none()
            && let Some((_, error)) = plan_failure
        {
            return Err(error);
        }
        self.db.commit()?;
        for (identity, refs) in self.identities.iter_mut().zip(refs) {
            identity.refs = refs;
        }
        Ok(())
    }

    /// P2: gives the ranks of the whole plan and runs the checks of
    /// `DatePlan::validate_occurrences`. Returns the enforcement order.
    fn ordered(&mut self, enforcement: bool) -> Result<()> {
        #[cfg(test)]
        disk_plan_tests::phase_entered();
        self.db.order_clear(enforcement)?;
        for source in 0..self.source_count {
            let row = self.row(source)?;
            let date = if enforcement {
                row.event.as_deref()
            } else {
                row.promulgation.as_deref()
            };
            if let Some(date) = date {
                self.db
                    .order_date(enforcement, source as u32, date, row.promulgation.is_some())?;
            }
        }
        for source in 0..self.source_count {
            let row = self.row(source)?;
            let date = if enforcement {
                row.event.as_deref()
            } else {
                row.promulgation.as_deref()
            };
            let Some(date) = date else {
                continue;
            };
            let all = self.db.all_publication(enforcement, date)?;
            let mut key = Vec::new();
            let text = |key: &mut Vec<u8>, value: &str| {
                for byte in value.bytes() {
                    key.extend([1, byte]);
                }
                key.push(0);
            };
            if all {
                text(&mut key, row.promulgation.as_deref().unwrap());
            }
            if self.dataset == "laws" && all {
                text(&mut key, &row.secondary_name);
                key.extend(row.secondary_number.to_be_bytes());
                key.extend(row.serial.to_be_bytes());
            } else {
                key.extend(row.serial.to_be_bytes());
                text(&mut key, &row.canonical_path);
            }
            let revision = self.revision(row.revision)?;
            text(&mut key, &self.identities[row.identity as usize].name);
            text(&mut key, &revision.revision);
            key.push(row.copy_priority);
            text(&mut key, &revision.copy_id);
            text(&mut key, &row.source_path);
            self.db.order_key(enforcement, source as u32, &key)?;
        }
        self.db.rank_order(enforcement)?;
        Ok(())
    }

    fn rank_and_validate(&mut self) -> Result<()> {
        #[cfg(test)]
        disk_plan_tests::phase_entered();
        for enforcement in [false, true] {
            self.ordered(enforcement)?;
        }
        #[cfg(test)]
        disk_plan_tests::before_rank_check(self);
        for source in 0..self.source_count {
            let mut row = self.row(source)?;
            row.promulgation_rank = self.db.source_rank(false, source as u32)?;
            row.enforcement_rank = self.db.source_rank(true, source as u32)?;
            ensure!(
                row.flags & VALID_DATES != 0,
                "DATE_INDEX_INVALID: invalid authoritative date"
            );
            ensure!(
                row.flags & COHERENT != 0,
                "DATE_INDEX_INVALID: inconsistent occurrence status"
            );
            ensure!(
                row.flags & RAW_KEPT != 0,
                "DATE_INDEX_INVALID: source date evidence changed"
            );
            ensure!(
                row.promulgation_rank.is_some() == row.promulgation.is_some()
                    && row.enforcement_rank.is_some() == row.event.is_some(),
                "DATE_INDEX_INVALID: date and rank mismatch"
            );
            self.db
                .put(0, source as u32, row.identity, &serde_json::to_vec(&row)?)?;
        }
        for enforcement in [false, true] {
            ensure!(
                self.db.ranks_follow_order(enforcement)?,
                "DATE_INDEX_INVALID: duplicate, unsafe, or unordered rank"
            );
        }
        Ok(())
    }

    /// The keys of `DatePlan::replay_violations` over the rows.
    fn replay_violations(&self) -> Result<BTreeSet<(String, String)>> {
        let mut violations = BTreeSet::new();
        for identity_row in &self.identities {
            let mut keys: BTreeMap<(String, String), (String, u64)> = BTreeMap::new();
            let mut ranks: BTreeMap<(String, String), (u64, u64)> = BTreeMap::new();
            let mut applied = BTreeSet::new();
            for number in &identity_row.sources {
                let row = self.row(*number as usize)?;
                let revision = (
                    self.identities[row.identity as usize].name.to_string(),
                    self.revision(row.revision)?.revision.to_string(),
                );
                if let Some(date) = row.promulgation.as_deref() {
                    let key = (date.to_owned(), row.serial);
                    keys.entry(revision.clone())
                        .and_modify(|known| {
                            if key < *known {
                                *known = key.clone();
                            }
                        })
                        .or_insert(key);
                }
                if let Some(rank) = row.enforcement_rank {
                    ranks
                        .entry(revision.clone())
                        .and_modify(|(low, high)| {
                            *low = (*low).min(rank);
                            *high = (*high).max(rank);
                        })
                        .or_insert((rank, rank));
                }
                if row.flags & OWN_ADDENDUM != 0 {
                    applied.insert(revision);
                }
            }
            type RevisionOrder<'a> = Vec<((&'a str, u64), &'a str)>;
            let mut order: BTreeMap<&str, RevisionOrder<'_>> = BTreeMap::new();
            for ((identity, revision), key) in &keys {
                order
                    .entry(identity)
                    .or_default()
                    .push(((key.0.as_str(), key.1), revision));
            }
            let breaks = |earlier: (&str, &str), later: (&str, &str)| {
                matches!((ranks.get(&(earlier.0.to_owned(),earlier.1.to_owned())), ranks.get(&(later.0.to_owned(),later.1.to_owned()))),
                (Some((_, high)), Some((low, _))) if low < high)
            };
            for (identity, revisions) in &mut order {
                revisions.sort();
                for (index, (_, revision)) in revisions.iter().enumerate() {
                    if !applied.contains(&(identity.to_string(), revision.to_string())) {
                        continue;
                    }
                    let after_next = revisions
                        .get(index + 1)
                        .is_some_and(|(_, next)| breaks((identity, revision), (identity, next)));
                    let before_previous = index
                        .checked_sub(1)
                        .map(|at| revisions[at].1)
                        .is_some_and(|previous| breaks((identity, previous), (identity, revision)));
                    if after_next || before_previous {
                        violations.insert((identity.to_string(), revision.to_string()));
                    }
                }
            }
        }
        Ok(violations)
    }

    /// `DatePlan::rule2_withdrawn` over the rows.
    fn rule2_withdrawn(&self) -> Result<BTreeSet<(String, String)>> {
        let mut found = BTreeSet::new();
        for source in 0..self.source_count {
            let row = self.row(source)?;
            if row.flags & RULE2_WITHDRAWN != 0 {
                found.insert((
                    self.identities[row.identity as usize].name.to_string(),
                    self.revision(row.revision)?.revision.to_string(),
                ));
            }
        }
        Ok(found)
    }

    /// The replay body of a source (`DatePlan::replay_body`).
    fn replay_body(&mut self, row: &SourceRow) -> Result<Vec<u8>> {
        let input: ReplayInput = serde_json::from_slice(&self.store.read(row.input)?)?;
        let markdown = self.store.read(row.markdown)?;
        replay_body_with(markdown, &input.header)
    }

    /// The candidate path of a revision copy (`DatePlan::candidate_path`).
    fn candidate_path(&self, revision: u32) -> Result<String> {
        let row = self.revision((revision as usize) as u32)?;
        Ok(candidate_path_of(
            &self.dataset,
            &self.identities[row.identity as usize].name,
            &row.revision,
            &row.copy_id,
        ))
    }

    /// The rows of the sources of one identity, in source order. The caller filters them by
    /// revision copy, so a copy does not read the rows of its identity again.
    fn identity_rows(&self, identity: u32) -> Result<Vec<(u32, SourceRow)>> {
        self.identities[identity as usize]
            .sources
            .iter()
            .map(|source| Ok((*source, self.row(*source as usize)?)))
            .collect()
    }

    /// Reads a revision copy from the store and gives its occurrences their ranks. `rows` are
    /// the rows of the identity of the copy (`identity_rows`).
    fn load_revision(&mut self, revision: u32, rows: &[(u32, SourceRow)]) -> Result<Revision> {
        let bytes = self
            .store
            .read(self.revision((revision as usize) as u32)?.record)?;
        // Every number in a revision is an integer, so the JSON round trip keeps the values.
        let mut loaded: Revision = serde_json::from_slice(&bytes)?;
        for (_, row) in rows.iter().filter(|(_, row)| row.revision == revision) {
            let occurrence = &mut loaded.occurrences[row.occurrence as usize];
            occurrence.promulgation_rank = row.promulgation_rank;
            occurrence.enforcement_rank = row.enforcement_rank;
        }
        Ok(loaded)
    }

    /// Registers a committed body (`DatePlan::record_body`).
    fn record_body(
        &mut self,
        path: &str,
        content: &[u8],
        blob: [u8; 20],
        commit: [u8; 20],
    ) -> Result<()> {
        self.db
            .record_body(path, &Sha256::digest(content).into(), &commit, &blob)
    }

    fn git_body(&self, path: &str, hash: &[u8; 32]) -> Result<Option<Value>> {
        Ok(self.db.body(path, hash)?.map(|(commit, blob)| json!({"kind":"git", "commit_sha":hex(commit.as_slice().try_into().expect("stored commit has 20 bytes")),
            "path":path,"blob_sha":hex(blob.as_slice().try_into().expect("stored blob has 20 bytes")),"sha256":hex_digest(hash)})))
    }

    /// P3: `DatePlan::replay` over the rows and the store.
    fn replay(
        &mut self,
        output: &Path,
        readme: &[u8],
        record: &mut RunRecord,
    ) -> Result<(String, StagedRepository)> {
        #[cfg(test)]
        disk_plan_tests::phase_entered();
        let initial_epoch = self
            .db
            .ranked_source(0)?
            .map(|source| self.row(source as usize))
            .transpose()?
            .and_then(|row| row.event)
            .map(|date| epoch(&date))
            .transpose()?
            .unwrap_or(INITIAL_COMMIT_EPOCH);
        let staging = BareRepoWriter::staging_path(output)?;
        record.staging = Some(staging.clone());
        let mut repo = BareRepoWriter::create_exclusive(output)?;
        let mut staged = StagedRepository {
            owned: staging,
            final_path: output.to_path_buf(),
            armed: true,
        };
        let replay_result = (|| -> Result<(String, PathBuf)> {
            (self.store.hook)("replay")?;
            let initial_message = if self.dataset == "laws" {
                "initial commit\n\nCo-authored-by: Jihyeon Kim <simnalamburt@gmail.com>"
            } else {
                "initial commit"
            };
            repo.commit_static(
                &RepoPathBuf::root_file("README.md"),
                readme,
                initial_message,
                INITIAL_COMMIT_EPOCH,
            )?;
            if self.dataset == "laws" {
                repo.commit_initial_contributor(INITIAL_COMMIT_EPOCH)?;
            }
            for source in 0..self.source_count {
                let row = self.row(source)?;
                if row.status != Status::Undated {
                    continue;
                }
                let path = self.candidate_path(row.revision)?;
                let content = self.replay_body(&row)?;
                let (blob, compressed) = precompute_blob(&content);
                repo.commit_bot_file(
                    &RepoPathBuf::file(&path),
                    &content,
                    blob,
                    &compressed,
                    "Preserve undated source copy",
                    GitTimestampKst::from_epoch(initial_epoch),
                )?;
                self.record_body(&path, &content, blob, repo.head_commit().unwrap())?;
            }
            let mut cache = FragmentCache::default();
            let mut undated = Vec::new();
            for identity in &self.sorted {
                for source in &self.identities[*identity as usize].sources {
                    if self.row(*source as usize)?.status == Status::Undated {
                        undated.push(*identity);
                        break;
                    }
                }
            }
            if !undated.is_empty() {
                self.commit_identity_files(
                    &mut repo,
                    &undated,
                    None,
                    "Preserve undated source references",
                    GitTimestampKst::from_epoch(initial_epoch),
                    &mut cache,
                )?;
            }
            let mut rank_of = vec![0_u32; self.identities.len()];
            for (rank, identity) in self.sorted.iter().enumerate() {
                rank_of[*identity as usize] = rank as u32;
            }
            let mut paths: std::collections::HashMap<u32, String> =
                std::collections::HashMap::new();
            let mut cursor = 0;
            while let Some(next_source) = self.db.ranked_source(cursor)? {
                let date = self.row(next_source as usize)?.event.unwrap();
                let timestamp = GitTimestampKst::from_epoch(epoch(&date)?);
                let mut changed: BTreeSet<u32> = BTreeSet::new();
                while let Some(next_source) = self.db.ranked_source(cursor)? {
                    let row = self.row(next_source as usize)?;
                    if row.event.as_deref() != Some(date.as_ref()) {
                        break;
                    }
                    let identity = row.identity;
                    changed.insert(rank_of[identity as usize]);
                    let unresolved = row.status == Status::Unresolved;
                    let repeal = row.repeal;
                    let revision = row.revision;
                    let canonical = row.canonical_path.to_string();
                    let input: ReplayInput = serde_json::from_slice(&self.store.read(row.input)?)?;
                    let message = revision_commit_message(
                        &self.dataset,
                        &input.category,
                        &input.name,
                        &self.identities[identity as usize].name,
                        &self.revision((revision as usize) as u32)?.revision,
                        status_text(row.status),
                        &input.reason,
                        &date,
                    );
                    if repeal && !unresolved {
                        let deletions = paths
                            .remove(&identity)
                            .into_iter()
                            .map(RepoPathBuf::file)
                            .collect::<Vec<_>>();
                        repo.commit_bot_deletions(&deletions, &message, timestamp)?;
                    } else {
                        let path = if unresolved {
                            self.candidate_path(revision)?
                        } else {
                            canonical
                        };
                        let content = self.replay_body(&row)?;
                        let deletions = if unresolved {
                            Vec::new()
                        } else {
                            paths
                                .insert(identity, path.clone())
                                .filter(|previous| previous != &path)
                                .into_iter()
                                .map(RepoPathBuf::file)
                                .collect()
                        };
                        let (blob, compressed) = precompute_blob(&content);
                        repo.commit_bot_file_with_deletions(
                            &RepoPathBuf::file(&path),
                            PreparedBlob::from_parts(&content, blob, &compressed),
                            &deletions,
                            &message,
                            timestamp,
                        )?;
                        self.record_body(&path, &content, blob, repo.head_commit().unwrap())?;
                    }
                    cursor += 1;
                    if cursor.is_multiple_of(PROGRESS_SOURCES) {
                        eprintln!("P3: {cursor} dated sources replayed");
                    }
                }
                let files: Vec<u32> = changed
                    .iter()
                    .map(|rank| self.sorted[*rank as usize])
                    .collect();
                self.commit_identity_files(
                    &mut repo,
                    &files,
                    Some(&date),
                    &format!("Record date snapshot {date}\n\nEffective-Date: {date}"),
                    timestamp,
                    &mut cache,
                )?;
                self.snapshots.push(
                    json!({"snapshot_date": date, "commit_sha": hex(&repo.head_commit().unwrap())}),
                );
            }
            let (head, path) = repo.seal()?;
            Ok((hex(&head), path))
        })();
        match replay_result {
            Ok((head, path)) => {
                staged.owned = path;
                Ok((head, staged))
            }
            Err(error) => {
                match fs::remove_dir_all(&staged.owned) {
                    Ok(()) => staged.armed = false,
                    Err(cleanup) if cleanup.kind() == std::io::ErrorKind::NotFound => {
                        staged.armed = false
                    }
                    Err(cleanup) => {
                        staged.armed = false;
                        return Err(error).context(format!(
                            "failed to recover {}: {cleanup}",
                            staged.owned.display()
                        ));
                    }
                }
                Err(error)
            }
        }
    }

    /// Commits the index files of the given identities in one commit. Each file goes into the
    /// pack as soon as it is built (design P3).
    fn commit_identity_files(
        &mut self,
        repo: &mut BareRepoWriter,
        identities: &[u32],
        date: Option<&str>,
        message: &str,
        time: GitTimestampKst,
        cache: &mut FragmentCache,
    ) -> Result<()> {
        let mut files = Vec::with_capacity(identities.len());
        for identity in identities {
            let revisions = self.identities[*identity as usize].revisions.clone();
            let rows = self.identity_rows(*identity)?;
            let mut fragments = Vec::with_capacity(revisions.len());
            for revision in revisions {
                fragments.push(self.revision_fragment(revision, &rows, date, cache)?);
            }
            let name = self.identities[*identity as usize].name.clone();
            let bytes = identity_file_with(
                "enforcement",
                &self.dataset,
                &name,
                self.llm.is_some(),
                date,
                fragments.into_iter().map(Ok),
            )?;
            let (blob, compressed) = precompute_blob(&bytes);
            repo.write_blob(&PreparedBlob::from_parts(&bytes, blob, &compressed))?;
            files.push((
                RepoPathBuf::file(identity_index_path(&self.dataset, &name)),
                blob,
            ));
        }
        repo.commit_bot_blobs(&files, message, time)
    }

    /// `DatePlan::revision_fragment` over the rows and the store. `rows` are the rows of the
    /// identity of the copy (`identity_rows`).
    fn revision_fragment(
        &mut self,
        revision: u32,
        rows: &[(u32, SourceRow)],
        date: Option<&str>,
        cache: &mut FragmentCache,
    ) -> Result<Option<Vec<u8>>> {
        let retained = |row: &SourceRow| {
            row.status == Status::Undated
                || date.is_some_and(|date| row.event.as_deref().is_some_and(|event| event <= date))
        };
        let kept: Vec<bool> = rows
            .iter()
            .filter(|(_, row)| row.revision == revision)
            .map(|(_, row)| retained(row))
            .collect();
        let count = kept.iter().filter(|keep| **keep).count();
        if count == 0 {
            return Ok(None);
        }
        if let Some(fragment) = cache.get(revision, count) {
            return Ok(Some(fragment));
        }
        let mut loaded = self.load_revision(revision, rows)?;
        let mut kept = kept.into_iter();
        loaded.occurrences.retain(|_| kept.next().unwrap_or(false));
        DatePlan::summarize(&mut loaded);
        let mut copy = self.revision(revision)?;
        let first = copy.first_source;
        let first = &rows
            .iter()
            .find(|(source, _)| *source == first)
            .ok_or_else(|| anyhow::anyhow!("source {first} is not a source of its identity"))?
            .1;
        let hash = match copy.body_hash {
            Some(hash) => hash,
            None => {
                let content = self.replay_body(first)?;
                let hash: [u8; 32] = Sha256::digest(&content).into();
                copy.body_hash = Some(hash);
                self.put_revision(revision, &copy)?;
                hash
            }
        };
        let path = if matches!(loaded.status.as_deref(), Some("unresolved" | "undated")) {
            self.candidate_path(revision)?
        } else {
            loaded.canonical_path.clone()
        };
        loaded.body = match self.git_body(&path, &hash)? {
            Some(body) => body,
            None => {
                let content = self.replay_body(first)?;
                json!({"kind":"inline", "text":String::from_utf8(content.clone())?, "sha256":sha256(&content)})
            }
        };
        let fragment = revision_fragment_bytes(&loaded)?;
        // An inline body may turn into a Git body later, so only Git bodies are kept.
        if loaded.body["kind"] == "git" {
            cache.put(revision, count, fragment.clone());
        }
        Ok(Some(fragment))
    }

    /// P4 and the publication: `DatePlan::publish_enforcement` over the rows and the store.
    fn publish(
        &mut self,
        mut staged: StagedRepository,
        head: &str,
        path: &Path,
        manifest: Value,
    ) -> Result<()> {
        let diagnostic = match self.prepare_publication(&staged.owned, head, manifest) {
            Ok(value) => value,
            Err(error) => {
                if let Err(cleanup) = fs::remove_dir_all(&staged.owned) {
                    return Err(error).context(format!(
                        "cannot recover {}: {cleanup}",
                        staged.owned.display()
                    ));
                }
                staged.armed = false;
                return Err(error);
            }
        };
        let staged_index = self.store.index_path();
        let hook = self.store.hook;
        place_enforcement(
            staged,
            path,
            &diagnostic,
            |file| {
                let mut index = fs::File::open(&staged_index)
                    .with_context(|| format!("cannot read {}", staged_index.display()))?;
                std::io::copy(&mut index, file)?;
                Ok(())
            },
            |stage| hook(stage),
        )
    }

    /// P4: the bodies, the summaries, the Git body check and the diagnostic file of
    /// `DatePlan::prepare_publication`. The index goes to the plan store; the diagnostic file
    /// comes back.
    fn prepare_publication(
        &mut self,
        output: &Path,
        head: &str,
        mut manifest: Value,
    ) -> Result<Vec<u8>> {
        // The callers give the manifest of `publish_enforcement` before the head is known.
        manifest["head_commit_sha"] = json!(head);
        manifest["entries_total"] = json!(self.source_count);
        manifest["entries_total_basis"] = json!("source_occurrences");
        manifest["commit_date_basis"] = json!("enforcement");
        manifest["source_date_field"] = json!("시행일자");
        if manifest.get("current_snapshot_applied").is_none() {
            manifest["current_snapshot_applied"] = json!(false);
        }
        if manifest.get("final_state_deletions_marked").is_none() {
            manifest["final_state_deletions_marked"] = json!(false);
        }
        if manifest.get("current_snapshot_policy").is_none() {
            manifest["current_snapshot_policy"] = json!("not_applicable");
        }
        manifest["output_kind"] = json!("bare");
        manifest["date_policy"] = json!({
            "git_timestamp_floor": "1970-01-01T12:00:00+09:00",
            "sort_key": "source_date",
            "clamped_dates_keep_original_order": true,
            "original_dates_in_index": true
        });
        // The bodies of the revisions. A source error is the one of the lowest source number,
        // as in the source loop of the full plan; a revision whose first source comes after it
        // cannot change that.
        let mut failure: Option<(usize, anyhow::Error)> = None;
        let mut report = LabelReport::default();
        let mut report_failure = None;
        let mut references: Vec<Loc> = Vec::new();
        for revision in 0..self.revision_count as u32 {
            let copy = self.revision(revision)?;
            let first = copy.first_source as usize;
            if failure.as_ref().is_some_and(|(at, _)| first >= *at) {
                break;
            }
            let rows = self.identity_rows(copy.identity)?;
            let mut loaded = self.load_revision(revision, &rows)?;
            for (source, row) in &rows {
                if row.revision != revision {
                    continue;
                }
                let source = *source as usize;
                if failure.as_ref().is_some_and(|(at, _)| source >= *at) {
                    break;
                }
                if let Err(error) = self.source_body(row, &mut loaded) {
                    failure = Some((source, error));
                    break;
                }
            }
            if failure.is_some() {
                continue;
            }
            DatePlan::summarize(&mut loaded);
            if report_failure.is_none()
                && let Err(error) = report.add(&self.dataset, &loaded)
            {
                report_failure = Some(error);
            }
            if loaded.body["kind"] == "git" {
                references.push(self.store.append(&serde_json::to_vec(&loaded.body)?)?);
            }
            let mut row = self.revision(revision)?;
            row.published = self.store.append(&serde_json::to_vec(&loaded)?)?;
            self.put_revision(revision, &row)?;
        }
        if let Some((_, error)) = failure {
            return Err(error);
        }
        self.store.flush()?;
        let reader = self.store.reader();
        if !references.is_empty() {
            verify_git_body_list(output, head, references.len(), |index| {
                Ok(serde_json::from_slice(&reader.read(references[index])?)?)
            })?;
        }
        if let Some(error) = report_failure {
            return Err(error);
        }
        let diagnostic = serde_json::to_vec_pretty(&report.finish(
            "enforcement",
            &self.dataset,
            self.llm.is_some(),
        ))?;
        (self.store.hook)("index")?;
        let mut llm = self.llm.map(ledger_value);
        let mut refs = Vec::new();
        for identity in &self.sorted {
            if let Some(at) = self.identities[*identity as usize].refs {
                let found: Vec<Value> = serde_json::from_slice(&reader.read(at)?)?;
                refs.extend(found);
            }
        }
        if !refs.is_empty()
            && let Some(object) = llm.as_mut().and_then(Value::as_object_mut)
        {
            object.insert("cross_check_repeal_refs".to_owned(), json!(refs));
        }
        manifest["date_index"] = Value::Null;
        let publication = Publication {
            manifest: &manifest,
            index: PublicationIndex {
                basis: "enforcement",
                dataset: &self.dataset,
                head_commit_sha: head,
                llm_ledger: llm.as_ref(),
                revisions: PublishedList {
                    reader,
                    db: &self.db,
                    count: self.revision_count,
                },
                schema_version: if llm.is_some() { 2 } else { 1 },
                snapshots: &self.snapshots,
                unparsable: StoredList {
                    reader,
                    places: self.unparsable.clone(),
                },
            },
        };
        let index_path = self.store.index_path();
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&index_path)
            .with_context(|| format!("cannot write {}", index_path.display()))?;
        let mut writer = std::io::BufWriter::with_capacity(1 << 20, file);
        serde_json::to_writer_pretty(&mut writer, &publication)?;
        drop(publication);
        writer.flush()?;
        let written = writer
            .get_ref()
            .metadata()
            .with_context(|| format!("cannot read {}", index_path.display()))?
            .len();
        self.store.max_bytes = self.store.max_bytes.max(self.store.len + written);
        Ok(diagnostic)
    }

    /// Gives a revision copy the body of one of its sources, or rejects a body that differs from
    /// the body of an earlier copy source (the source loop of `DatePlan::prepare_publication`).
    fn source_body(&mut self, row: &SourceRow, loaded: &mut Revision) -> Result<()> {
        let revision = row.revision;
        let content = self.replay_body(row)?;
        let hash: [u8; 32] = Sha256::digest(&content).into();
        let path_key = if matches!(row.status, Status::Unresolved | Status::Undated) {
            self.candidate_path(revision)?
        } else {
            row.canonical_path.to_string()
        };
        let body = match self.git_body(&path_key, &hash)? {
            Some(body) => body,
            None => {
                ensure!(
                    !(row.flags & KNOWN_HASH != 0 && content.is_empty()),
                    "the body of revision {} was not committed and its text was not kept",
                    self.revision((revision as usize) as u32)?.revision
                );
                json!({"kind":"inline", "text":String::from_utf8(content)?, "sha256":hex_digest(&hash)})
            }
        };
        if !loaded.body.is_null() {
            ensure!(
                loaded.body["sha256"] == body["sha256"],
                "same XML copy has different Markdown bodies"
            );
        } else {
            loaded.body = body;
        }
        Ok(())
    }
}

/// The status text of a row.
fn status_text(status: Status) -> &'static str {
    match status {
        Status::Confirmed => "confirmed",
        Status::Estimated => "estimated",
        Status::Llm => "llm",
        Status::Unresolved => "unresolved",
        Status::Undated => "undated",
        Status::Other => "",
    }
}

/// The lowercase hex of a SHA-256 digest, as `sha256` writes it.
fn hex_digest(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What a P1 worker needs. The workers share one store.
struct Worker<'w, 'a> {
    dataset: &'w str,
    llm: Option<&'a crate::llm_ledger::LlmLedger>,
    listed: &'w [ListedSource],
    identities: &'w [IdentityRow],
    store: std::sync::Mutex<&'w mut PlanStore<'a>>,
    read: ReadSource<'w>,
    excluded: &'w BTreeSet<(String, String)>,
    rule2_off: &'w BTreeSet<(String, String)>,
    limit: &'w std::sync::atomic::AtomicUsize,
}

impl Worker<'_, '_> {
    /// Assembles one identity from its own sources (design P1). The worker holds one source XML
    /// and one body at a time: each body goes to the store as soon as it is read.
    fn plan(&self, identity: u32) -> Result<Planned> {
        use std::sync::atomic::Ordering;
        let numbers = &self.identities[identity as usize].sources;
        let mut items = Vec::with_capacity(numbers.len());
        let mut markdown = Vec::with_capacity(numbers.len());
        let mut known = Vec::with_capacity(numbers.len());
        for number in numbers {
            let number = *number as usize;
            if number >= self.limit.load(Ordering::SeqCst) {
                return Ok(Planned::Skipped);
            }
            let (mut source, prepared) = match self.read_source(number) {
                Ok(found) => found,
                Err(error) => return Ok(Planned::Failed(number, error)),
            };
            markdown.push(self.append(&source.markdown)?);
            known.push(prepared.markdown_hash.is_some());
            source.xml = Vec::new();
            source.markdown = Vec::new();
            items.push(Ok((source, prepared)));
        }
        let first = numbers[0] as usize;
        let plan = match DatePlan::assemble_unranked(
            self.dataset,
            true,
            items,
            false,
            false,
            self.llm,
            self.excluded,
        ) {
            Ok(plan) => plan,
            Err(error) => return Ok(Planned::PlanFailed(first, error)),
        };
        let revisions = &self.identities[identity as usize].revisions;
        ensure!(
            plan.revisions.len() == revisions.len(),
            "the revisions of identity {:?} changed during the build",
            self.identities[identity as usize].name
        );
        let mut rows = Vec::with_capacity(numbers.len());
        for (local, number) in numbers.iter().enumerate() {
            let source = &plan.sources[local];
            let occurrence = plan.occurrence(local);
            let input = ReplayInput {
                name: source.name.clone(),
                category: source.category.clone(),
                reason: occurrence.reason.clone(),
                header: replay_header(occurrence)?,
            };
            let valid = |date: &Option<String>| {
                date.as_deref().is_none_or(|date| {
                    compact_date(&date.replace('-', "")).is_some_and(|value| iso(value) == date)
                })
            };
            let publication = occurrence.promulgation_date.is_some();
            let effective = occurrence.enforcement_date.is_some();
            let exposed = occurrence.exposure_date.is_some();
            let coherent = match occurrence.status.as_str() {
                "confirmed" | "estimated" => effective && !exposed,
                "llm" if self.llm.is_some() => effective && !exposed,
                "unresolved" => {
                    !effective
                        && publication
                        && occurrence.exposure_date == occurrence.promulgation_date
                }
                "undated" => !publication && !effective && !exposed,
                _ => false,
            };
            let withdrawn = occurrence.date_evidence["user_decisions"]
                .as_array()
                .is_some_and(|ids| ids.iter().any(|id| id == R2_DECISION))
                && !matches!(
                    occurrence.status.as_str(),
                    "confirmed" | "estimated" | "llm"
                );
            let mut flags = 0;
            for (set, flag) in [
                (
                    valid(&occurrence.promulgation_date)
                        && valid(&occurrence.enforcement_date)
                        && valid(&occurrence.exposure_date),
                    VALID_DATES,
                ),
                (coherent, COHERENT),
                (
                    occurrence.raw_promulgation_date == source.promulgation
                        && occurrence.raw_enforcement_date == source.enforcement,
                    RAW_KEPT,
                ),
                (own_addendum_applied(occurrence), OWN_ADDENDUM),
                (withdrawn, RULE2_WITHDRAWN),
                (known[local], KNOWN_HASH),
            ] {
                if set {
                    flags |= flag;
                }
            }
            rows.push((
                *number,
                SourceRow {
                    identity,
                    revision: revisions[plan.source_revision[local]],
                    occurrence: plan.source_occurrence[local] as u32,
                    serial: source.serial,
                    secondary_number: source.secondary_number,
                    canonical_path: source.canonical_path.as_str().into(),
                    secondary_name: source.secondary_name.as_str().into(),
                    source_path: source.source_path.as_str().into(),
                    copy_priority: source.copy_priority,
                    repeal: source.repeal,
                    status: Status::of(&occurrence.status),
                    promulgation: occurrence.promulgation_date.as_deref().map(Into::into),
                    event: occurrence
                        .enforcement_date
                        .as_deref()
                        .or(occurrence.exposure_date.as_deref())
                        .map(Into::into),
                    flags,
                    promulgation_rank: None,
                    enforcement_rank: None,
                    input: self.append(&serde_json::to_vec(&input)?)?,
                    markdown: markdown[local],
                },
            ));
        }
        let mut stored = Vec::with_capacity(revisions.len());
        for (local, revision) in plan.revisions.iter().enumerate() {
            stored.push((
                revisions[local],
                self.append(&serde_json::to_vec(revision)?)?,
            ));
        }
        let refs = match plan
            .llm
            .as_ref()
            .and_then(|ledger| ledger.get("cross_check_repeal_refs"))
        {
            Some(refs) => Some(self.append(&serde_json::to_vec(refs)?)?),
            None => None,
        };
        Ok(Planned::Done(IdentityPlan {
            identity,
            rows,
            revisions: stored,
            refs,
        }))
    }

    /// Reads one listed source again and resolves it. Bytes that differ from the first read are
    /// an error of the source (design P0).
    fn read_source(&self, number: usize) -> Result<(SourceRevision, Prepared)> {
        let (source, prepared) = (self.read)(number)?;
        let listed = &self.listed[number];
        ensure!(
            sha256(&source.xml) == listed.sha256
                && source.identity == listed.identity
                && source.revision == listed.revision,
            "source changed during the build: {}",
            source.source_path
        );
        ensure!(
            !source.identity.is_empty() && !source.revision.is_empty(),
            "source identity or revision is empty: {}",
            source.source_path
        );
        let prepared = prepared.unwrap_or_else(|| {
            let key = (source.identity.clone(), source.revision.clone());
            Prepared::resolve_rule2(
                self.dataset,
                &source,
                self.llm,
                !self.rule2_off.contains(&key),
            )
        });
        let Prepared {
            occurrence,
            gated: _,
            copy_id,
            markdown_hash,
        } = prepared;
        let occurrence = occurrence?;
        Ok((
            source,
            Prepared {
                occurrence: Ok(occurrence),
                gated: None,
                copy_id,
                markdown_hash,
            },
        ))
    }

    fn append(&self, bytes: &[u8]) -> Result<Loc> {
        self.store
            .lock()
            .map_err(|_| anyhow::anyhow!("plan store lock is poisoned"))?
            .append(bytes)
    }
}

/// The manifest with its date index (design P4): the fields of the manifest object in their
/// order, with the date index written from the plan store.
struct Publication<'p> {
    manifest: &'p Value,
    index: PublicationIndex<'p>,
}

impl Serialize for Publication<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let fields = self
            .manifest
            .as_object()
            .ok_or_else(|| serde::ser::Error::custom("manifest is no object"))?;
        let mut map = serializer.serialize_map(Some(fields.len()))?;
        for (key, value) in fields {
            if key == "date_index" {
                map.serialize_entry(key, &self.index)?;
            } else {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}

/// The date index fields in the order of the former JSON object.
#[derive(Serialize)]
struct PublicationIndex<'p> {
    basis: &'p str,
    dataset: &'p str,
    head_commit_sha: &'p str,
    #[serde(skip_serializing_if = "Option::is_none")]
    llm_ledger: Option<&'p Value>,
    revisions: PublishedList<'p>,
    schema_version: u8,
    snapshots: &'p [Value],
    unparsable: StoredList<'p>,
}

/// A list of JSON values in the plan store, read one at a time.
struct StoredList<'p> {
    reader: StoreReader<'p>,
    places: Vec<Loc>,
}

impl Serialize for StoredList<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::{Error, SerializeSeq};
        let mut sequence = serializer.serialize_seq(Some(self.places.len()))?;
        for at in &self.places {
            let bytes = self.reader.read(*at).map_err(S::Error::custom)?;
            let value: Value = serde_json::from_slice(&bytes).map_err(S::Error::custom)?;
            sequence.serialize_element(&value)?;
        }
        sequence.end()
    }
}

struct PublishedList<'p> {
    reader: StoreReader<'p>,
    db: &'p plan_db::PlanDb,
    count: usize,
}

impl Serialize for PublishedList<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::{Error, SerializeSeq};
        let mut sequence = serializer.serialize_seq(Some(self.count))?;
        for number in 0..self.count {
            let row: RevisionRow =
                serde_json::from_slice(&self.db.get(1, number as u32).map_err(S::Error::custom)?)
                    .map_err(S::Error::custom)?;
            let value: Value =
                serde_json::from_slice(&self.reader.read(row.published).map_err(S::Error::custom)?)
                    .map_err(S::Error::custom)?;
            sequence.serialize_element(&value)?;
        }
        sequence.end()
    }
}
