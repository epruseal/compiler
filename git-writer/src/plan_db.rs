use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

const BATCH_BYTES: usize = 8 << 20;

struct OrderedRecord {
    date: String,
    key: Vec<u8>,
    source: u32,
    #[cfg(test)]
    _live: LiveOrderedRecord,
}

#[cfg(test)]
thread_local! { static LIVE_ORDERED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
struct LiveOrderedRecord;
#[cfg(test)]
impl LiveOrderedRecord {
    fn new() -> Self {
        LIVE_ORDERED.with(|count| {
            count.set(count.get() + 1);
            assert!(count.get() <= 1, "rank query retained the full result");
        });
        Self
    }
}
#[cfg(test)]
impl Drop for LiveOrderedRecord {
    fn drop(&mut self) {
        LIVE_ORDERED.with(|count| count.set(count.get() - 1));
    }
}

fn ordered_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<OrderedRecord> {
    Ok(OrderedRecord {
        date: row.get(0)?,
        key: row.get(1)?,
        source: row.get(2)?,
        #[cfg(test)]
        _live: LiveOrderedRecord::new(),
    })
}

/// The single writer for records of one disk plan.
pub(super) struct PlanDb {
    connection: Connection,
    batch_bytes: usize,
}

impl PlanDb {
    pub(super) fn open(path: &Path) -> anyhow::Result<Self> {
        let connection = Connection::open(path)?;
        connection.execute_batch(
            "PRAGMA cache_size=-8192; PRAGMA mmap_size=0; PRAGMA temp_store=FILE;
             CREATE TABLE records (kind INTEGER NOT NULL, id INTEGER NOT NULL, identity INTEGER NOT NULL, value BLOB NOT NULL, PRIMARY KEY(kind,id));
             CREATE INDEX records_identity ON records(kind,identity,id);
             CREATE TABLE ordering (semantic INTEGER NOT NULL, source INTEGER NOT NULL, date TEXT NOT NULL, key BLOB NOT NULL, publication INTEGER NOT NULL, PRIMARY KEY(semantic,source));
             CREATE INDEX sorted_order ON ordering(semantic,date,key,source);
             CREATE TABLE date_groups (semantic INTEGER NOT NULL, date TEXT NOT NULL, publication INTEGER NOT NULL, PRIMARY KEY(semantic,date));
             CREATE TABLE ranks (semantic INTEGER NOT NULL, rank INTEGER NOT NULL, source INTEGER NOT NULL, PRIMARY KEY(semantic,rank));
             CREATE INDEX source_rank ON ranks(semantic,source);
             CREATE TABLE bodies (path TEXT COLLATE BINARY NOT NULL, hash BLOB NOT NULL, commit_id BLOB NOT NULL, blob BLOB NOT NULL, PRIMARY KEY(path,hash));
             BEGIN IMMEDIATE;",
        )?;
        Ok(Self {
            connection,
            batch_bytes: 0,
        })
    }

    fn budget(&mut self, bytes: usize) -> anyhow::Result<()> {
        if self.batch_bytes != 0 && self.batch_bytes.saturating_add(bytes) > BATCH_BYTES {
            self.commit()?;
        }
        self.batch_bytes = self.batch_bytes.saturating_add(bytes);
        Ok(())
    }

    pub(super) fn put(
        &mut self,
        kind: u8,
        id: u32,
        identity: u32,
        value: &[u8],
    ) -> anyhow::Result<()> {
        self.budget(value.len())?;
        self.connection.prepare_cached(
            "INSERT INTO records VALUES (?1,?2,?3,?4) ON CONFLICT(kind,id) DO UPDATE SET identity=excluded.identity,value=excluded.value")?.execute(
            params![kind, id, identity, value],
        )?;
        if value.len() > BATCH_BYTES {
            self.commit()?;
        }
        Ok(())
    }

    pub(super) fn get(&self, kind: u8, id: u32) -> anyhow::Result<Vec<u8>> {
        Ok(self.connection.prepare_cached(
            "SELECT value FROM records WHERE kind=?1 AND id=?2")?.query_row(
            params![kind, id],
            |row| row.get(0),
        )?)
    }

    pub(super) fn commit(&mut self) -> anyhow::Result<()> {
        self.connection.execute_batch("COMMIT; BEGIN IMMEDIATE;")?;
        #[cfg(test)]
        super::disk_plan_tests::database_committed();
        self.batch_bytes = 0;
        Ok(())
    }

    pub(super) fn record_body(
        &mut self,
        path: &str,
        hash: &[u8; 32],
        commit: &[u8; 20],
        blob: &[u8; 20],
    ) -> anyhow::Result<()> {
        self.budget(path.len() + 72)?;
        self.connection.prepare_cached(
            "INSERT OR IGNORE INTO bodies VALUES (?1,?2,?3,?4)")?.execute(
            params![path, hash.as_slice(), commit.as_slice(), blob.as_slice()],
        )?;
        Ok(())
    }

    pub(super) fn body(
        &self,
        path: &str,
        hash: &[u8; 32],
    ) -> anyhow::Result<Option<(Vec<u8>, Vec<u8>)>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT commit_id,blob FROM bodies WHERE path=?1 AND hash=?2")?.query_row(
                params![path, hash.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }
    pub(super) fn order_clear(&mut self, semantic: bool) -> anyhow::Result<()> {
        self.connection
            .prepare_cached("DELETE FROM ordering WHERE semantic=?1")?.execute( [semantic])?;
        self.connection
            .prepare_cached("DELETE FROM ranks WHERE semantic=?1")?.execute( [semantic])?;
        self.connection
            .prepare_cached("DELETE FROM date_groups WHERE semantic=?1")?.execute( [semantic])?;
        Ok(())
    }
    pub(super) fn order_date(
        &mut self,
        semantic: bool,
        source: u32,
        date: &str,
        publication: bool,
    ) -> anyhow::Result<()> {
        self.budget(date.len() + 16)?;
        self.connection.prepare_cached(
            "INSERT INTO ordering VALUES (?1,?2,?3,x'',?4)")?.execute(
            params![semantic, source, date, publication],
        )?;
        self.connection.prepare_cached("INSERT INTO date_groups VALUES (?1,?2,?3) ON CONFLICT(semantic,date) DO UPDATE SET publication=MIN(publication,excluded.publication)")?.execute(params![semantic,date,publication])?;
        Ok(())
    }
    pub(super) fn all_publication(&self, semantic: bool, date: &str) -> anyhow::Result<bool> {
        Ok(self.connection.prepare_cached(
            "SELECT publication FROM date_groups WHERE semantic=?1 AND date=?2")?.query_row(
            params![semantic, date],
            |row| row.get::<_, bool>(0),
        )?)
    }
    pub(super) fn order_key(
        &mut self,
        semantic: bool,
        source: u32,
        key: &[u8],
    ) -> anyhow::Result<()> {
        self.budget(key.len() + 8)?;
        self.connection.prepare_cached(
            "UPDATE ordering SET key=?3 WHERE semantic=?1 AND source=?2")?.execute(
            params![semantic, source, key],
        )?;
        Ok(())
    }
    pub(super) fn rank_order(&mut self, semantic: bool) -> anyhow::Result<()> {
        let mut last: Option<(String, Vec<u8>, u32)> = None;
        let mut rank = 0_u64;
        loop {
            let next:Option<OrderedRecord> = match &last {
                None => self.connection.prepare_cached("SELECT date,key,source FROM ordering WHERE semantic=?1 ORDER BY date,key,source LIMIT 1")?.query_row([semantic], ordered_record).optional()?,
                Some((date,key,source)) => self.connection.prepare_cached("SELECT date,key,source FROM ordering WHERE semantic=?1 AND (date,key,source)>(?2,?3,?4) ORDER BY date,key,source LIMIT 1")?.query_row(params![semantic,date,key,source],ordered_record).optional()?,
            };
            let Some(next) = next else {
                break;
            };
            self.budget(16)?;
            self.connection.prepare_cached(
                "INSERT INTO ranks VALUES (?1,?2,?3)")?.execute(
                params![semantic, rank, next.source],
            )?;
            last = Some((next.date.clone(), next.key.clone(), next.source));
            rank += 1;
        }
        Ok(())
    }
    /// Whether the ranks of one semantic start at 0, have no gap, cover every ordered source once
    /// and follow the strict order of `(date, key, source)`, with each rank at most 2^53 - 1.
    /// It reads one rank at a time, as `DatePlan::validate_occurrences` compares each rank with
    /// the sorted position.
    pub(super) fn ranks_follow_order(&self, semantic: bool) -> anyhow::Result<bool> {
        let (ordered, ranked): (u64, u64) = self.connection.prepare_cached(
            "SELECT (SELECT COUNT(*) FROM ordering WHERE semantic=?1),(SELECT COUNT(*) FROM ranks WHERE semantic=?1)",
        )?.query_row([semantic], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut previous: Option<(String, Vec<u8>, u32)> = None;
        let mut rank = 0_u64;
        loop {
            let next: Option<OrderedRecord> = self.connection.prepare_cached(
                "SELECT o.date,o.key,o.source FROM ranks r JOIN ordering o ON o.semantic=r.semantic AND o.source=r.source WHERE r.semantic=?1 AND r.rank=?2",
            )?.query_row(params![semantic, rank], ordered_record).optional()?;
            let Some(next) = next else {
                break;
            };
            let current = (next.date.clone(), next.key.clone(), next.source);
            if rank > 9_007_199_254_740_991
                || previous.as_ref().is_some_and(|previous| *previous >= current)
            {
                return Ok(false);
            }
            previous = Some(current);
            rank += 1;
        }
        Ok(rank == ordered && rank == ranked)
    }
    #[cfg(test)]
    pub(super) fn swap_ranks(&mut self, semantic: bool, left: u64, right: u64) {
        let source = |rank: u64| -> u32 {
            self.connection
                .query_row(
                    "SELECT source FROM ranks WHERE semantic=?1 AND rank=?2",
                    params![semantic, rank],
                    |row| row.get(0),
                )
                .unwrap()
        };
        let (a, b) = (source(left), source(right));
        for (rank, source) in [(left, b), (right, a)] {
            self.connection
                .execute(
                    "UPDATE ranks SET source=?3 WHERE semantic=?1 AND rank=?2",
                    params![semantic, rank, source],
                )
                .unwrap();
        }
    }
    pub(super) fn source_rank(&self, semantic: bool, source: u32) -> anyhow::Result<Option<u64>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT rank FROM ranks WHERE semantic=?1 AND source=?2")?.query_row(
                params![semantic, source],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub(super) fn ranked_source(&self, rank: usize) -> anyhow::Result<Option<u32>> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT source FROM ranks WHERE semantic=1 AND rank=?1")?.query_row(
                [rank as u64],
                |r| r.get(0),
            )
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_plan_matches_memory_contract() {
        let temp = tempfile::tempdir().unwrap();
        let mut db = PlanDb::open(&temp.path().join("plan.sqlite")).unwrap();
        let cache: i64 = db
            .connection
            .pragma_query_value(None, "cache_size", |row| row.get(0))
            .unwrap();
        let mmap: i64 = db
            .connection
            .pragma_query_value(None, "mmap_size", |row| row.get(0))
            .unwrap();
        assert_eq!(cache, -8192);
        assert_eq!(mmap, 0);
        db.put(0, 1, 1, b"first").unwrap();
        db.commit().unwrap();
        assert_eq!(db.get(0, 1).unwrap(), b"first");
        db.record_body("same.md", &[1; 32], &[2; 20], &[3; 20])
            .unwrap();
        db.record_body("same.md", &[1; 32], &[4; 20], &[5; 20])
            .unwrap();
        assert_eq!(
            db.body("same.md", &[1; 32]).unwrap().unwrap(),
            (vec![2; 20], vec![3; 20])
        );
        db.put(0, 2, 1, &vec![0; BATCH_BYTES + 1]).unwrap();
        assert_eq!(db.batch_bytes, 0);
        db.connection.execute_batch("PRAGMA query_only=ON").unwrap();
        assert!(db.put(0, 3, 1, b"failure").is_err());
        db.connection
            .execute_batch("PRAGMA query_only=OFF; DROP TABLE records")
            .unwrap();
        assert!(db.get(0, 1).is_err());
    }

    #[test]
    fn actual_commit_failure_propagates() {
        let temp = tempfile::tempdir().unwrap();
        let mut db = PlanDb::open(&temp.path().join("plan.sqlite")).unwrap();
        db.connection.execute_batch("COMMIT; PRAGMA foreign_keys=ON; CREATE TABLE parent(id INTEGER PRIMARY KEY); CREATE TABLE child(id INTEGER REFERENCES parent(id) DEFERRABLE INITIALLY DEFERRED); BEGIN IMMEDIATE; INSERT INTO child VALUES(9)").unwrap();
        let error = db.commit().unwrap_err();
        assert!(error.to_string().contains("FOREIGN KEY constraint failed"));
    }
}
