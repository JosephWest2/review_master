//! Review state and behaviour shared by all kinds of review.
//!
//! Open one [Store] per daemon and clone it into request handlers. A single
//! worker does all the writing and runs deadlines even if there are no requests.
//! All public operations complete after commit. A wait never occupies the worker.
//! What a window reads has a connection of its own, so that it does not wait for
//! the disk behind a write. [Store::read] decides which of the two answers.
mod browsers;
pub use browsers::*;
mod effects;
mod kind;
mod legacy;
mod listeners;
pub use listeners::*;
mod lists;
mod marks;
mod model;
mod owner;
mod reviews;
mod threads;
mod wait;

pub use kind::*;
pub use legacy::normalize_saved_option_set;
pub use model::*;
pub use wait::*;

use std::{
    cell::Cell,
    collections::BTreeMap,
    ffi::CString,
    io,
    ops::ControlFlow,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rusqlite::{
    Connection, OpenFlags, OptionalExtension, TransactionBehavior, config::DbConfig, ffi, params,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, from_value, json};
use tokio::sync::{oneshot, watch};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The daemon ran out of file descriptors. Retry or raise the open file limit.")]
    Descriptors,
    #[error("{0}")]
    SettingsConflict(String),
    #[error("{0}")]
    Invalid(String),
    /// A resource callback cannot succeed on retry.
    #[error("{0}")]
    Permanent(String),
    #[error("That key already identifies a different call in this session")]
    KeyConflict,
    #[error("The review for this call was removed")]
    Removed,
    #[error("Thread claimed by {0}")]
    Claimed(String),
    #[error(transparent)]
    Conflict(#[from] Conflict),
    #[error("{0}")]
    Precondition(Precondition),
    #[error("A store operation panicked")]
    Panic,
    #[error("The reviews are stored in schema version {found}, and this version of rvw reads up to {supported}.{}",
        if found > supported { " A newer version wrote them, so use that one" } else { "" })]
    Schema { found: i64, supported: i64 },
    #[error("No such {0}")]
    Missing(Missing),
    #[error("Database schema is missing table {0}")]
    MissingTable(&'static str),
    #[error("Another program is holding a lock on {}. Try again when it has finished, or close it",
        .0.display())]
    Locked(PathBuf),
    /// See [`Error::file`].
    #[error("{0}")]
    File(String),
    #[error("Store worker stopped")]
    Stopped,
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Missing {
    #[error("review")]
    Review,
    #[error("revision")]
    Revision,
    #[error("kind")]
    Kind,
    #[error("reading list")]
    ReadingList,
    #[error("item")]
    Item,
    #[error("option")]
    Option,
    #[error("held response")]
    HeldResponse,
    #[error("thread")]
    Thread,
    #[error("thread in this review")]
    ReviewThread,
    #[error("held comment with this text")]
    HeldComment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Precondition {
    #[error("Read all listed items before answering")]
    ReadAllItems,
    #[error("The policy saved for this revision requires a blocking review")]
    BlockingRequired,
}

#[derive(Debug, thiserror::Error)]
pub enum Conflict {
    #[error("The review changed during the operation")]
    Stale(Box<Summary>),
    /// The revision the call named, and the latest one.
    #[error("Revision {0} is not the latest. The latest is revision {1}.")]
    Superseded(u32, u32),
    #[error("The reading list changed during the operation. Try again")]
    StaleList,
    #[error("The item now points somewhere else. Refresh the reading list.")]
    StaleItem,
    #[error("Only the reader can remove their own items")]
    ReaderItems,
    #[error("Review has ended")]
    Ended,
    #[error("That revision already has an answer. Use submit_revision to send a new revision.")]
    Answered,
    #[error("This comment is already published. A reply can correct it.")]
    Published,
    #[error(
        "Several held comments have this text. Name the thread too, or change them in the window."
    )]
    SameText,
    #[error("Another reply already answered this push")]
    PushAnswered,
    #[error("Thread {0} is not open")]
    ThreadNotOpen(String),
    #[error("Thread has no claim to release")]
    Unclaimed,
    #[error("Thread already in that state")]
    Unchanged,
    #[error("Only history entries can be removed")]
    Pending,
    #[error("Delivery of the due response is pending")]
    DeliveryPending,
    #[error("The reader has an answer awaiting delivery")]
    AnswerPending,
}

#[derive(Clone)]
pub struct Settings {
    pub browser_idle_ms: Time,
    pub undo_ms: u32,
    /// Maximum wait for pin or cleanup, including earlier work on this review.
    pub effect_timeout_ms: u32,
    pub claim_ms: u32,
    pub hold_comments: bool,
    pub auto_resolve: bool,
    pub clock: Arc<dyn Fn() -> Time + Send + Sync>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            browser_idle_ms: 30 * 86_400_000,
            undo_ms: 15_000,
            effect_timeout_ms: 10_000,
            claim_ms: 1_800_000,
            hold_comments: false,
            auto_resolve: false,
            clock: Arc::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as Time
            }),
        }
    }
}

#[derive(Default)]
struct Backoff {
    next: Time,
    delay: Time,
}

impl Backoff {
    fn fail(&mut self, now: Time) {
        self.delay = (self.delay * 2).clamp(1_000, 60_000);
        self.next = now.saturating_add(self.delay);
    }
}

fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(Err(Error::Panic))
}

type Job = Box<dyn FnOnce(&mut Db) + Send>;

thread_local! {
    // When the job that the worker runs was asked for, and until when it waits for a lock.
    static ASKED: Cell<Option<Instant>> = const { Cell::new(None) };
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Its time in the queue counts as waiting for a lock. Otherwise each job behind another
/// that waits in vain would wait as long again, and the caller would have given up.
fn job(f: impl FnOnce(&mut Db) + Send + 'static) -> Job {
    let asked = Instant::now();
    Box::new(move |db| {
        ASKED.set(Some(asked));
        f(db);
        ASKED.set(None);
    })
}

/// Waits like SQLite's own timeout, but by the clock. SQLite adds up the sleeps that it asks
/// for, and on a busy machine each can take much longer.
fn wait_for_lock(count: i32) -> bool {
    let now = Instant::now();
    if count == 0 {
        // A lock that is held only for a moment stops no job, however late it comes.
        let moment = now + Duration::from_millis(100);
        let until = ASKED.get().unwrap_or(now) + BUSY_TIMEOUT;
        UNTIL.set(Some(until.max(moment)));
    }
    let left = UNTIL.get().map_or(Duration::ZERO, |until| until - now);
    std::thread::sleep(left.min(Duration::from_millis(1 << count.min(6))));
    !left.is_zero()
}

type Look = Box<dyn FnOnce(&Reader) + Send>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| Error::Panic)?
}

const SCHEMA: i64 = 8;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

impl Error {
    /// Why a file could not be used and what to do about it. Every text about a
    /// file comes from here, and none holds anything from inside the file.
    pub fn file(action: &str, path: &Path, error: &io::Error) -> Self {
        use io::ErrorKind::*;
        let link = error.raw_os_error() == Some(libc::ELOOP);
        let reason = match error.kind() {
            _ if matches!(error.raw_os_error(), Some(libc::EMFILE | libc::ENFILE)) => {
                return Self::Descriptors;
            }
            _ if link => "it is a link. Put the file itself there",
            NotFound => "it does not exist. Create it, or correct what names it",
            PermissionDenied => {
                "permission denied. Check the permissions of the file and its directory"
            }
            ReadOnlyFilesystem => "its file system is read-only. Make that writable",
            StorageFull | QuotaExceeded => "the disk is full. Free some space and try again",
            InvalidData => "it is not UTF-8 text. Save it as UTF-8",
            IsADirectory => "it is a directory. Move that away",
            AlreadyExists | NotADirectory => {
                "a file or a broken link is in the way. Move it away or repair it"
            }
            _ => {
                return Self::File(format!(
                    "Cannot {action} {}: {error}. Check the file and its directory",
                    path.display()
                ));
            }
        };
        Self::File(format!("Cannot {action} {}: {reason}", path.display()))
    }
}

/// Whether this process can read and write a file or directory that is there.
/// It asks without opening it, because closing a database file would drop the
/// locks that SQLite holds on it.
fn check_access(path: &Path) -> io::Result<()> {
    let Ok(meta) = std::fs::metadata(path) else {
        return Ok(());
    };
    let name = CString::new(path.as_os_str().as_encoded_bytes())?;
    let mode = libc::R_OK | libc::W_OK | if meta.is_dir() { libc::X_OK } else { 0 };
    // SAFETY: the name is a valid C string for the whole call.
    match unsafe { libc::access(name.as_ptr(), mode) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// The first of the database's files that is in SQLite's way, or its directory.
fn obstacle(path: &Path) -> Option<Error> {
    // SQLite keeps the others beside the file that a link leads to.
    let target = path
        .is_symlink()
        .then(|| path.canonicalize().ok())
        .flatten();
    let path = target.as_deref().unwrap_or(path);
    for suffix in ["", "-wal", "-shm"] {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        let file = Path::new(&file);
        let found = if file.is_dir() {
            Err(io::ErrorKind::IsADirectory.into())
        } else {
            check_access(file)
        };
        if let Err(error) = found {
            return Some(Error::file("open", file, &error));
        }
    }
    let directory = path.parent()?;
    let error = check_access(directory).err()?;
    Some(Error::file("write to", directory, &error))
}

/// Name the database and what is wrong with it. A snapshot that another process
/// has made old is also "busy", but then nothing holds a lock any more.
fn name_database(path: &Path) -> impl FnOnce(Error) -> Error {
    use ffi::ErrorCode::*;
    move |error| {
        let Error::Sql(rusqlite::Error::SqliteFailure(e, _)) = &error else {
            return error;
        };
        let damaged = "it is damaged or not a database. Restore a backup, or move it away to start without your reviews";
        match e.code {
            DatabaseBusy if e.extended_code != ffi::SQLITE_BUSY_SNAPSHOT => {
                Error::Locked(path.to_owned())
            }
            DiskFull => Error::file("write", path, &io::ErrorKind::StorageFull.into()),
            // SQLite does not say which file it means.
            CannotOpen | ReadOnly | PermissionDenied => {
                obstacle(path).unwrap_or_else(|| Error::file("open", path, &io::Error::other(*e)))
            }
            NotADatabase | DatabaseCorrupt => {
                Error::File(format!("Cannot use {}: {damaged}", path.display()))
            }
            _ => error,
        }
    }
}

fn open_database(path: &Path) -> Result<Connection> {
    let sql = Connection::open(path)?;
    sql.busy_timeout(BUSY_TIMEOUT)?;
    sql.pragma_update(None, "foreign_keys", true)?;
    // A rejected schema may itself be in the WAL. Leave its commits there.
    sql.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    Ok(sql)
}

fn connect(path: &Path) -> Result<Connection> {
    // SQLite would give the files beside a read-only database the same mode, and
    // they would still be in the way once the database is writable again.
    check_access(path).map_err(|e| Error::file("open", path, &e))?;
    let mut sql = open_database(path)?;
    let retry = match sql.transaction_with_behavior(TransactionBehavior::Immediate) {
        Ok(tx) => {
            migrate(tx)?;
            None
        }
        Err(e) if wal_unavailable(&e) => Some(e),
        Err(e) => return Err(e.into()),
    };
    if let Some(error) = retry {
        drop(sql);
        sql = open_database(path)?;
        if !recover_wal(&mut sql)? {
            return Err(error.into());
        }
    } else {
        // The journal mode persists in the file. Validate and migrate first.
        prefer_wal(&sql)?;
    }
    sql.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
    // Setting synchronous also loads the schema. Do it after the immediate
    // transaction so concurrent openers can't cache an uninitialized schema.
    sql.pragma_update(None, "synchronous", "FULL")?;
    sql.execute_batch(
        "CREATE TEMP TABLE waiting(session TEXT PRIMARY KEY, count INTEGER NOT NULL)",
    )?;
    Ok(sql)
}

/// A second connection, for reading beside the writer. Only WAL allows that.
/// Without one, the worker answers everything. It is opened once and beside the
/// writer's, so that both stay with the same file if another one replaces it.
fn connect_reader(path: &Path, writer: &Connection) -> Option<Connection> {
    let mode: String = writer
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .ok()?;
    if mode != "wal" {
        return None;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let sql = Connection::open_with_flags(path, flags).ok()?;
    sql.busy_timeout(BUSY_TIMEOUT).ok()?;
    // This also opens the log.
    sql.table_exists(Some("main"), "reviews")
        .ok()?
        .then_some(sql)
}

// A VFS without shared-memory methods reports CANTOPEN. Other VFSes
// discover the limitation only when they try to map the WAL index.
fn wal_unavailable(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error().map(|e| e.extended_code),
        Some(
            ffi::SQLITE_CANTOPEN
                | ffi::SQLITE_IOERR_SHMOPEN
                | ffi::SQLITE_IOERR_SHMSIZE
                | ffi::SQLITE_IOERR_SHMMAP
        )
    )
}

// A moved store may already be in WAL mode. Before the first read, ask
// SQLite to build the index in memory under an exclusive database lock.
// SQLite must obtain that lock even if another connection is only reading.
fn recover_wal(sql: &mut Connection) -> Result<bool> {
    sql.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
    let tx = sql.transaction_with_behavior(TransactionBehavior::Immediate)?;
    migrate(tx)?;
    // SQLite checkpoints committed frames before leaving WAL. This is a
    // no-op if another opener completed recovery while we waited for the lock.
    let mode: String = sql.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    if mode != "delete" {
        return Ok(false);
    }
    // NORMAL releases the exclusive lock only on the next database access.
    sql.execute_batch("PRAGMA locking_mode=NORMAL; SELECT 1 FROM sqlite_schema LIMIT 1")?;
    Ok(true)
}

fn migrate(tx: rusqlite::Transaction<'_>) -> Result<()> {
    let found: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if found == 0
        && !tx
            .prepare("SELECT 1 FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'")?
            .exists([])?
    {
        tx.execute_batch(include_str!("schema.sql"))?;
    } else if !(1..=SCHEMA).contains(&found) {
        return Err(Error::Schema {
            found,
            supported: SCHEMA,
        });
    }
    for table in [
        "review_ids",
        "reviews",
        "revisions",
        "checks",
        "responses",
        "threads",
        "anchors",
        "comments",
        "events",
        "calls",
        "removed",
    ] {
        if !tx.table_exists(Some("main"), table)? {
            return Err(Error::MissingTable(table));
        }
    }
    if found == 1 {
        tx.execute_batch(include_str!("migrate_lists.sql"))?;
    }
    if found < 2 {
        tx.execute_batch(include_str!("lists.sql"))?;
    } else if !tx.table_exists(Some("main"), "reading_lists")? {
        return Err(Error::MissingTable("reading_lists"));
    }
    if found < 3 {
        // Leave thread ids, child tables, events and saved replies in place.
        tx.execute_batch(
            "ALTER TABLE threads ADD COLUMN legacy_intent TEXT;
             UPDATE threads SET legacy_intent=intent;
             ALTER TABLE threads DROP COLUMN intent;
             PRAGMA user_version=3;",
        )?;
    }
    if found < 4 {
        // A later reader or automatic transition supersedes any earlier agent.
        tx.execute_batch(
            "ALTER TABLE threads ADD COLUMN state_session TEXT;
             UPDATE threads SET state_session=substr(e.actor,7)
             FROM events e WHERE e.seq IN (
                 SELECT max(seq) FROM events WHERE name='thread.state_changed'
                 GROUP BY data->>'thread'
             ) AND e.actor GLOB 'agent:*' AND threads.id=substr(e.data->>'thread',4);
             PRAGMA user_version=4;",
        )?;
    }
    if found < 5 {
        tx.execute_batch(
            "ALTER TABLE comments ADD COLUMN push INTEGER NOT NULL DEFAULT 0;
             PRAGMA user_version=5;",
        )?;
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS scopes(name TEXT PRIMARY KEY);
         CREATE TABLE IF NOT EXISTS review_flags(
           review INTEGER PRIMARY KEY, revision INTEGER NOT NULL,
           FOREIGN KEY(review,revision) REFERENCES responses ON DELETE CASCADE);
         CREATE TABLE IF NOT EXISTS browsers(
           id INTEGER PRIMARY KEY AUTOINCREMENT, digest BLOB NOT NULL,
           paired INTEGER NOT NULL, last_used INTEGER NOT NULL, expires INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS read_changes(
           change BLOB PRIMARY KEY, at INTEGER NOT NULL) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS receivers(
           thread INTEGER NOT NULL REFERENCES threads ON DELETE CASCADE,
           session TEXT NOT NULL, UNIQUE(thread, session));
         CREATE INDEX IF NOT EXISTS browser_expiry ON browsers(expires);
         CREATE INDEX IF NOT EXISTS thread_claimants ON threads(claimed_by);
         CREATE INDEX IF NOT EXISTS removed_sessions ON removed(session);",
    )?;
    if found < 6 {
        // A launcher flag belongs to the review even before its first response.
        tx.execute_batch(
            "ALTER TABLE review_flags RENAME TO response_flags;
             CREATE TABLE review_flags(
               review INTEGER PRIMARY KEY REFERENCES reviews ON DELETE CASCADE, revision INTEGER,
               FOREIGN KEY(review,revision) REFERENCES responses ON DELETE CASCADE);
             INSERT INTO review_flags SELECT review,revision FROM response_flags;
             DROP TABLE response_flags;
             PRAGMA user_version=6;",
        )?;
    }
    if found < 7 {
        // Full check-offs stay where they are. These hold partly read items.
        tx.execute_batch(
            "ALTER TABLE reading_lists ADD COLUMN partial TEXT NOT NULL DEFAULT '{}';
             CREATE TABLE IF NOT EXISTS partial_checks(
               review INTEGER NOT NULL, revision INTEGER NOT NULL, item TEXT NOT NULL,
               ranges TEXT NOT NULL,
               PRIMARY KEY(review,revision,item),
               FOREIGN KEY(review,revision) REFERENCES revisions ON DELETE CASCADE);
             PRAGMA user_version=7;",
        )?;
    }
    if found < 8 {
        // A repository had one list. It stays, as the first of several.
        tx.execute_batch(
            "ALTER TABLE reading_lists RENAME TO single_lists;
             CREATE TABLE reading_lists(
               id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL,
               session TEXT, at INTEGER NOT NULL, document TEXT NOT NULL,
               checks TEXT NOT NULL DEFAULT '{}', partial TEXT NOT NULL DEFAULT '{}',
               removed INTEGER);
             INSERT INTO reading_lists(scope,session,at,document,checks,partial)
             WITH gone AS (SELECT scope,max(seq) AS seq FROM events
                 WHERE name='reading_list.removed' GROUP BY scope),
               written AS MATERIALIZED (SELECT e.* FROM events e LEFT JOIN gone USING(scope)
                 WHERE e.review IS NULL AND e.name IN ('reading_list.set','items.added')
                 AND e.seq>coalesce(gone.seq,0)),
               author AS (SELECT scope,actor,max(seq) FROM written
                 WHERE name='reading_list.set' GROUP BY scope),
               last AS (SELECT scope,max(at) AS at FROM written GROUP BY scope)
             SELECT scope,substr(author.actor,7),coalesce(last.at,unixepoch()*1000),
               document,checks,partial
             FROM single_lists LEFT JOIN author USING(scope) LEFT JOIN last USING(scope);
             DROP TABLE single_lists;
             CREATE INDEX lists_of_scope ON reading_lists(scope);
             PRAGMA user_version=8;",
        )?;
    }
    // A removal can be undone until then, also after a restart.
    tx.execute(
        "DELETE FROM reading_lists WHERE removed<(unixepoch()-86400)*1000",
        [],
    )?;
    // The first pairing survives revocation and expiry. Backfill its public
    // identifier for stores paired before pairing events included a nonce.
    tx.execute(
        "UPDATE events SET data=json_set(data,'$.nonce',hex(randomblob(16)))
         WHERE seq=(SELECT min(seq) FROM events WHERE review IS NULL AND scope='' AND name='browser.paired')
         AND data->>'nonce' IS NULL",
        [],
    )?;
    tx.commit()?;
    Ok(())
}

// SQLite can persist WAL mode before it first tries to map shared memory.
// Exercise a commit and checkpoint on the same filesystem before converting
// the store. Each opener gets its own scratch database and companions.
fn probe_wal(parent: &Path) -> Result<bool> {
    let dir = tempfile::tempdir_in(parent)?;
    let probe = Connection::open(dir.path().join("probe"))?;
    // Only the disposable database can skip waiting for locks and disk flushes.
    probe.busy_timeout(Duration::ZERO)?;
    probe.pragma_update(None, "synchronous", "OFF")?;
    let mode: String = probe.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    if mode != "wal" {
        return Ok(false);
    }
    probe.execute_batch("PRAGMA user_version=1")?;
    Ok(probe.query_row("PRAGMA wal_checkpoint", [], |r| r.get::<_, i64>(0))? == 0)
}

fn prefer_wal(sql: &Connection) -> rusqlite::Result<()> {
    // SQLite opens the sidecars after switching, so avoid occupied names.
    if let Some(file) = sql.path().filter(|file| !file.is_empty())
        && ["-wal", "-shm"].iter().all(|suffix| {
            std::fs::symlink_metadata(format!("{file}{suffix}"))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
        && let Some(parent) = Path::new(file).parent()
        && probe_wal(parent).unwrap_or(false)
    {
        // SQLite can decline WAL or fail to get the exclusive lock. Keep the
        // existing journal without spending the startup timeout on a reader.
        sql.busy_timeout(Duration::ZERO)?;
        let _ = sql.pragma_update(Some("main"), "journal_mode", "WAL");
        sql.busy_timeout(BUSY_TIMEOUT)?;
    }
    Ok(())
}

#[derive(Clone)]
pub struct Store {
    path: Arc<Path>,
    jobs: Arc<mpsc::Sender<Job>>,
    looks: Option<mpsc::Sender<Look>>,
    changed: watch::Receiver<u64>,
    // Where `changed` started, which no other run of the daemon has.
    run: u64,
    listeners: Arc<Listeners>,
}

/// All that a read has at hand, on either connection. The rest of the state is
/// the worker's own, as is the temporary table `waiting`.
struct Reader {
    sql: Connection,
    kinds: Vec<Arc<dyn Kind>>,
    now: Time,
}

struct Db {
    started: u64,
    effects: effects::Queue,
    reader: Reader,
    settings: Settings,
    deliveries: BTreeMap<Id, Backoff>,
    claim_retry: Backoff,
    browser_retry: Backoff,
    notify: watch::Sender<u64>,
    changed: Cell<bool>,
    #[cfg(test)]
    panic_on_expire: Cell<bool>,
}

impl std::ops::Deref for Db {
    type Target = Reader;
    fn deref(&self) -> &Reader {
        &self.reader
    }
}

impl std::ops::DerefMut for Db {
    fn deref_mut(&mut self) -> &mut Reader {
        &mut self.reader
    }
}

impl Db {
    /// The one opened last has the highest number. Those that nobody opened have none
    /// above 0.
    fn use_scope(&self, scope: &str) -> rusqlite::Result<()> {
        self.sql.execute(
            "INSERT OR REPLACE INTO scopes(rowid,name)
             SELECT max(0,(SELECT coalesce(max(rowid),0) FROM scopes))+1,?1 WHERE ?1 IS NOT
             (SELECT name FROM scopes WHERE rowid>0 ORDER BY rowid DESC LIMIT 1)",
            [scope],
        )?;
        Ok(())
    }
}

impl Reader {
    fn kind(&self, name: &str) -> Result<Arc<dyn Kind>> {
        self.kinds
            .iter()
            .find(|k| k.name() == name)
            .cloned()
            .ok_or(Error::Missing(Missing::Kind))
    }

    /// Whether the worker has a deadline to act on before anything is read.
    fn due(&self) -> Result<bool> {
        Ok(self
            .sql
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM responses WHERE due<=?1)
                 OR EXISTS(SELECT 1 FROM threads WHERE expires<=?1)
                 OR EXISTS(SELECT 1 FROM browsers WHERE expires<=?1)",
            )?
            .query_row([self.now], |r| r.get(0))?)
    }

    /// Answer from one state of the database, or hand the question back if it is
    /// the worker's to answer.
    fn look<T, F: FnOnce(&Self) -> Result<T>>(&self, f: F) -> Result<ControlFlow<T, F>> {
        // Ends with the closure. An open one would keep the log from being reused.
        let _state = self.sql.unchecked_transaction()?;
        if self.due()? {
            return Ok(ControlFlow::Continue(f));
        }
        f(self).map(ControlFlow::Break)
    }
}

fn read_settings(sql: &Connection, after: Id, notices: bool) -> Result<Vec<Value>> {
    let mut query = sql.prepare(
        "SELECT seq,actor,at,data,name FROM events
         WHERE seq>? AND (name='settings.changed' OR (? AND name='settings.warning')) ORDER BY seq",
    )?;
    let rows = query.query_map(params![after, notices], |row| {
        let mut data: Value = row.get(3)?;
        if notices {
            data.as_object_mut().unwrap().remove("toml");
        }
        legacy::settings(&mut data);
        data["id"] = json!(row.get::<_, Id>(0)?);
        data["by"] = json!(row.get::<_, String>(1)?);
        data["at"] = json!(row.get::<_, Time>(2)?);
        data["name"] = json!(row.get::<_, String>(4)?);
        Ok(data)
    })?;
    let mut events = Vec::new();
    for row in rows {
        let data = row?;
        // Never let a notice cursor skip a batch awaiting its repository policy.
        if notices && data["pending"] == true {
            break;
        }
        events.push(data);
    }
    Ok(events)
}

impl Store {
    /// Release the daemon's last handle and wait for SQLite to checkpoint and
    /// close. The worker drops its notification sender after the connection.
    pub async fn shutdown(mut self) {
        drop(self.looks);
        drop(self.jobs);
        while self.changed.changed().await.is_ok() {}
    }

    pub async fn open(
        path: impl AsRef<Path>,
        kinds: Vec<Arc<dyn Kind>>,
        settings: Settings,
    ) -> Result<Self> {
        let (store, ()) = Self::open_with_settings(path, kinds, move |_| (settings, ())).await?;
        Ok(store)
    }

    /// Restore the settings that produced the stored deadlines before starting
    /// timers or pending effects. Only subsequent edits should move deadlines.
    pub async fn open_with_settings<T: Send + 'static>(
        path: impl AsRef<Path>,
        kinds: Vec<Arc<dyn Kind>>,
        restore: impl FnOnce(Vec<Value>) -> (Settings, T) + Send + 'static,
    ) -> Result<(Self, T)> {
        let path: Arc<Path> = path.as_ref().into();
        let file = path.clone();
        let (jobs, rx) = mpsc::channel::<Job>();
        let jobs = Arc::new(jobs);
        let callbacks = Arc::downgrade(&jobs);
        let (notify, changed) = watch::channel(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros() as u64,
        );
        let run = *changed.borrow();
        let (ready, start) = oneshot::channel();
        std::thread::Builder::new()
            .name("review-store".into())
            .spawn(move || {
                let init = || -> Result<(Db, T)> {
                    let sql = connect(&file)?;
                    let (settings, restored) = restore(read_settings(&sql, 0, false)?);
                    let started = *notify.borrow();
                    let db = Db {
                        started,
                        effects: effects::Queue::load(&sql, callbacks, settings.effect_timeout_ms)?,
                        reader: Reader {
                            sql,
                            kinds,
                            now: (settings.clock)(),
                        },
                        deliveries: BTreeMap::new(),
                        claim_retry: Backoff::default(),
                        browser_retry: Backoff::default(),
                        settings,
                        notify,
                        changed: Cell::new(false),
                        #[cfg(test)]
                        panic_on_expire: Cell::new(false),
                    };
                    Ok((db, restored))
                };
                let (mut db, restored) = match init().map_err(name_database(&file)) {
                    Ok(pair) => pair,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let reader = db.start_reader(&file);
                let (looks, reading) = reader.unzip();
                let _ = ready.send(Ok((restored, looks)));
                db.serve(rx);
                // The last connection to close clears the log away, and the
                // one that only reads cannot.
                if let Some(thread) = reading {
                    let _ = thread.join();
                }
            })?;
        let (restored, looks) = start.await.map_err(|_| Error::Stopped)??;
        let store = Self {
            path,
            jobs,
            looks,
            run,
            changed,
            listeners: Default::default(),
        };
        Ok((store, restored))
    }

    async fn dispatch<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Db) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (send, recv) = oneshot::channel();
        self.jobs
            .send(job(move |db| {
                // Unwind through the transaction guard before answering the caller.
                let result = guarded(|| f(db));
                let _ = send.send(result);
            }))
            .map_err(|_| Error::Stopped)?;
        recv.await
            .map_err(|_| Error::Stopped)?
            .map_err(name_database(&self.path))
    }

    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Db) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.dispatch(move |db| db.transaction(f)).await
    }

    /// Read without waiting for a write to reach the disk. A write is in the
    /// answer once it has been answered itself, or its event was seen. The worker
    /// answers where there is no second connection, and when a deadline has
    /// passed, because its effect belongs in the answer.
    async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Reader) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let f = if let Some(looks) = &self.looks {
            let (send, recv) = oneshot::channel();
            looks
                .send(Box::new(move |reader| {
                    let _ = send.send(guarded(|| reader.look(f)));
                }))
                .map_err(|_| Error::Stopped)?;
            let answer = recv.await.map_err(|_| Error::Stopped)?;
            match answer.map_err(name_database(&self.path))? {
                ControlFlow::Break(answer) => return Ok(answer),
                ControlFlow::Continue(f) => f,
            }
        } else {
            f
        };
        self.run(move |db| f(db)).await
    }

    /// Remember scopes even when the first operation just reads policy. A new one comes
    /// after all that the person has opened.
    pub async fn register_scope(&self, scope: String) -> Result<()> {
        let name = scope.clone();
        let known = self.read(move |db| {
            let mut found = db.sql.prepare("SELECT 1 FROM scopes WHERE name=?")?;
            Ok(found.exists([name])?)
        });
        if known.await? {
            return Ok(());
        }
        self.run(move |db| {
            db.sql.execute(
                "INSERT OR IGNORE INTO scopes(rowid,name)
                 SELECT coalesce(min(rowid),1)-1,? FROM scopes",
                [scope],
            )?;
            Ok(())
        })
        .await
    }

    /// The person opened this repository. Only the order of a list depends on it, so
    /// nobody waits for the write.
    pub fn use_scope(&self, scope: String) {
        let _ = self.jobs.send(job(move |db| {
            let _ = guarded(|| db.transaction(|db| Ok(db.use_scope(&scope)?)));
        }));
    }

    /// Wait for another program's lock, so that a caller can still refuse before
    /// it changes anything outside the store.
    pub async fn check_writable(&self) -> Result<()> {
        self.dispatch(|db| {
            db.sql
                .transaction_with_behavior(TransactionBehavior::Immediate)?
                .commit()?;
            Ok(())
        })
        .await
    }

    /// Keep the store clock. Existing holds keep their original deadlines.
    pub async fn update_settings(&self, settings: Settings) -> Result<()> {
        self.apply_settings(settings, None).await.map(|_| ())
    }

    /// Record an already redacted batch and update timers on the same worker turn.
    pub async fn apply_settings(
        &self,
        settings: Settings,
        event: Option<(String, Value)>,
    ) -> Result<Id> {
        self.dispatch(move |db| {
            let seq = db.transaction(|db| {
                let delta = i64::from(settings.claim_ms) - i64::from(db.settings.claim_ms);
                if delta != 0 {
                    db.sql.execute(
                        "UPDATE threads SET expires=expires+? WHERE expires IS NOT NULL",
                        [delta],
                    )?;
                }
                if settings.browser_idle_ms != db.settings.browser_idle_ms {
                    db.sql.execute(
                        "UPDATE browsers SET expires=last_used+?",
                        [settings.browser_idle_ms],
                    )?;
                }
                let Some((actor, data)) = event else {
                    return Ok(0);
                };
                db.sql.execute(
                    "INSERT INTO events(scope,kind,actor,at,name,data)
                     VALUES('','settings',?,?,'settings.changed',?)",
                    params![actor, db.now, data],
                )?;
                db.changed.set(true);
                Ok(db.sql.last_insert_rowid())
            })?;
            db.settings = Settings {
                clock: db.settings.clock.clone(),
                ..settings
            };
            Ok(seq)
        })
        .await
    }

    pub async fn settings_warning(&self, data: Value) -> Result<()> {
        self.run(move |db| db.settings_warning(data)).await
    }

    /// Includes applied batches whose repository comparisons are still pending.
    /// Their stored overrides and ids are final and sufficient for replay and undo.
    pub async fn settings_batches(&self) -> Result<Vec<Value>> {
        self.run(|db| read_settings(&db.sql, 0, false)).await
    }

    /// Publish the comparison and its warnings together, retaining the original
    /// change id and timestamp. A restart can safely retry an interrupted read.
    pub async fn publish_settings(
        &self,
        id: Id,
        changes: Value,
        warnings: Vec<Value>,
    ) -> Result<()> {
        self.run(move |db| {
            let updated = db.sql.execute(
                "UPDATE events SET data=json_remove(json_set(data,'$.changes',json(?)),'$.pending','$.revisions')
                 WHERE seq=? AND name='settings.changed' AND data->>'pending'=1",
                params![changes, id],
            )?;
            if updated != 0 {
                for warning in warnings {
                    db.settings_warning(warning)?;
                }
                db.changed.set(true);
            }
            Ok(())
        })
        .await
    }

    pub async fn settings_changes(&self) -> Result<Vec<Value>> {
        let mut changed = self.changed.clone();
        loop {
            changed.borrow_and_update();
            let mut events = self.settings_batches().await?;
            for event in &mut events {
                event.as_object_mut().unwrap().remove("toml");
            }
            if !events.iter().any(|event| event["pending"] == true) {
                return Ok(events);
            }
            changed.changed().await.map_err(|_| Error::Stopped)?;
        }
    }

    /// Whether another program holds a lock on the database now, as the error
    /// that opening it would end with. This does not wait.
    pub fn locked(path: &Path) -> Option<Error> {
        // As in connect, leave nothing beside a read-only database.
        check_access(path).ok()?;
        let write = || {
            let mut sql = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            sql.busy_timeout(Duration::ZERO)?;
            sql.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
            sql.transaction_with_behavior(TransactionBehavior::Immediate)
                .map(drop)
        };
        let error = name_database(path)(write().err()?.into());
        matches!(error, Error::Locked(_)).then_some(error)
    }

    /// A launcher needs the last explicit choice before opening the daemon's store.
    pub fn saved_global_setting(path: &Path, key: &str) -> Result<Value> {
        if !path.try_exists()? {
            return Ok(Value::Null);
        }
        let read = |sql: &Connection| {
            // An empty file is a new store to the daemon.
            if !sql.table_exists(Some("main"), "events")? {
                return Ok(None);
            }
            sql.query_row(
                "SELECT c.value->'new' FROM events e, json_each(e.data, '$.changes') c
                 WHERE e.name='settings.changed' AND c.value->>'scope'='' AND c.value->>'key'=?
                 ORDER BY e.seq DESC LIMIT 1",
                [key],
                |row| row.get::<_, Value>(0),
            )
            .optional()
        };
        let sql = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let saved = match read(&sql) {
            Err(e) if wal_unavailable(&e) => {
                drop(sql);
                // As in recover_wal, SQLite needs a writable descriptor for
                // the exclusive lock that lets it read the WAL without mmap.
                // Leave migration and checkpointing to the daemon.
                let sql = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
                sql.busy_timeout(BUSY_TIMEOUT)?;
                sql.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
                sql.execute_batch("PRAGMA locking_mode=EXCLUSIVE; PRAGMA query_only=ON")?;
                read(&sql)
            }
            result => result,
        }
        .map_err(|e| name_database(path)(e.into()))?;
        let mut saved = saved.unwrap_or_default();
        normalize_saved_option_set(key, &mut saved);
        Ok(saved)
    }

    pub async fn settings_events(&self, after: Id, wait: Duration) -> Result<Vec<Value>> {
        let mut changed = self.changed.clone();
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            changed.borrow_and_update();
            let events = self
                .run(move |db| read_settings(&db.sql, after, true))
                .await?;
            if !events.is_empty()
                || wait.is_zero()
                || !matches!(
                    tokio::time::timeout_at(deadline, changed.changed()).await,
                    Ok(Ok(()))
                )
            {
                return Ok(events);
            }
        }
    }

    /// Call for session activity outside the keyed operations (including reads).
    pub async fn heartbeat(&self, session: String) -> Result<()> {
        self.run(move |db| db.touch(&session)).await
    }
}

impl Db {
    fn settings_warning(&self, data: Value) -> Result<()> {
        self.sql.execute(
            "INSERT INTO events(scope,kind,actor,at,name,data)
             VALUES('','settings','system',?,'settings.warning',?)",
            params![self.now, data],
        )?;
        self.changed.set(true);
        Ok(())
    }
}

// Only owner operations construct Owner. Agent names, including "human",
// always belong to the agent namespace.
enum Caller {
    Owner,
    Agent(AgentSession),
}

pub struct AgentSession(String);
impl AgentSession {
    pub fn new(name: String) -> Result<Self> {
        if name.trim().is_empty() {
            return Err(Error::Invalid("A session is required".into()));
        }
        Ok(Self(name))
    }
    pub fn name(&self) -> &str {
        &self.0
    }
    pub fn into_name(self) -> String {
        self.0
    }
}

impl Caller {
    // Preserve the on-disk key namespace of pre-existing owner calls.
    fn key_namespace(&self) -> &str {
        match self {
            Self::Owner => "",
            Self::Agent(s) => &s.0,
        }
    }
}

/// Both preflight and commit check the key. A concurrent retry may have
/// completed while this request was preparing its subject.
struct Call {
    caller: Caller,
    tool: &'static str,
    key: Option<String>,
    input: Value,
}

impl Call {
    fn new(
        session: String,
        tool: &'static str,
        key: Option<String>,
        input: &impl Serialize,
    ) -> Result<Self> {
        Self::with_caller(Caller::Agent(AgentSession::new(session)?), tool, key, input)
    }

    fn with_caller(
        caller: Caller,
        tool: &'static str,
        key: Option<String>,
        input: &impl Serialize,
    ) -> Result<Self> {
        if key.as_ref().is_some_and(|k| k.trim().is_empty()) {
            return Err(Error::Invalid(
                "Omit the key or give it a nonempty name".into(),
            ));
        }
        let input = if key.is_some() {
            serde_json::to_value(input)?
        } else {
            Value::Null
        };
        Ok(Self {
            caller,
            tool,
            key,
            input,
        })
    }

    fn agent_name(&self) -> &str {
        match &self.caller {
            Caller::Agent(session) => &session.0,
            Caller::Owner => unreachable!("agent-only operation"),
        }
    }
    fn author(&self) -> Author {
        match &self.caller {
            Caller::Owner => Author::Human {
                assistant_drafted: false,
            },
            Caller::Agent(session) => Author::Agent {
                session: session.0.clone(),
            },
        }
    }

    fn session(&self) -> Option<&str> {
        match &self.caller {
            Caller::Owner => None,
            Caller::Agent(session) => Some(session.name()),
        }
    }

    fn actor(&self) -> String {
        match &self.caller {
            Caller::Owner => "human".into(),
            Caller::Agent(session) => format!("agent:{}", session.0),
        }
    }

    fn replay<T: DeserializeOwned>(&self, db: &Db) -> Result<Option<T>> {
        if let Caller::Agent(session) = &self.caller {
            db.touch(&session.0)?;
        }
        let Some(key) = &self.key else {
            return Ok(None);
        };
        let prior = db
            .sql
            .query_row(
                "SELECT input,result FROM calls WHERE session=? AND tool=? AND key=?",
                params![self.caller.key_namespace(), self.tool, key],
                |r| Ok((r.get::<_, Value>(0)?, r.get::<_, Value>(1)?)),
            )
            .optional()?;
        let Some((mut original, result)) = prior else {
            return Ok(None);
        };
        if original.is_null() {
            return Err(Error::Removed);
        }
        if original != self.input {
            legacy::submission(self.tool, &mut original);
            // Old calls used "priority" in the serialized request. Normalize
            // only the list, never an opaque kind payload or item target.
            let items = match self.tool {
                "submit_review" if original.is_array() => original.pointer_mut("/0/items"),
                "submit_review" | "submit_revision" | "amend_review" | "set_reading_list" => {
                    original.get_mut("items")
                }
                "add_items" => original.get_mut(1),
                _ => None,
            };
            let mut legacy = false;
            if let Some(items) = items.and_then(Value::as_array_mut) {
                // Old empty lists have no priority labels to identify them.
                // The receipt and the rest of the request must still match.
                legacy = items.is_empty();
                for item in items.iter_mut().filter_map(Value::as_object_mut) {
                    if let Some(title) = item.remove("priority") {
                        legacy = true;
                        item.insert("section".into(), title);
                    }
                }
            }
            // Before configurable modes, an omitted mode was saved as the
            // built-in value and the receipt had no settings snapshot.
            let prior_default = legacy
                && self.tool == "submit_review"
                && result["rules"].is_null()
                && self.input.get(1).is_some_and(|v| v == "default")
                && self.input.get(0) == Some(&original);
            if original != self.input && !prior_default {
                return Err(Error::KeyConflict);
            }
        }
        Ok(Some(from_value(result)?))
    }

    fn save<T: Serialize>(&self, db: &Db, owner: Option<Id>, result: T) -> Result<T> {
        if let Some(key) = &self.key {
            db.sql.execute(
                "INSERT INTO calls VALUES(?,?,?,?,?,?)",
                params![
                    self.caller.key_namespace(),
                    self.tool,
                    key,
                    owner,
                    self.input,
                    serde_json::to_string(&result)?
                ],
            )?;
        }
        Ok(result)
    }
}

impl Db {
    /// None leaves everything to the worker.
    fn start_reader(&self, file: &Path) -> Option<(mpsc::Sender<Look>, JoinHandle<()>)> {
        let mut reader = Reader {
            sql: connect_reader(file, &self.sql)?,
            kinds: self.kinds.clone(),
            now: self.now,
        };
        let clock = self.settings.clock.clone();
        let (looks, rx) = mpsc::channel::<Look>();
        let thread = std::thread::Builder::new()
            .name("review-reader".into())
            .spawn(move || {
                for look in rx {
                    reader.now = clock();
                    look(&reader);
                }
            });
        Some((looks, thread.ok()?))
    }

    fn transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        // The timers write their errors to the log.
        let path = Path::new(self.sql.path().unwrap_or_default());
        self.try_transaction(f).map_err(name_database(path))
    }

    fn try_transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        let tx = self.sql.unchecked_transaction()?;
        self.changed.set(false);
        let result = f(self)?;
        tx.commit()?;
        if self.changed.get() {
            self.notify.send_modify(|version| *version += 1);
        }
        Ok(result)
    }

    fn serve(&mut self, jobs: mpsc::Receiver<Job>) {
        let _ = self.sql.busy_handler(Some(wait_for_lock));
        let mut delay = Duration::ZERO;
        let mut timer_failure = Backoff::default();
        loop {
            let job = match jobs.recv_timeout(delay) {
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                result => result.ok(),
            };
            // Keep a received job even if the timer panics. This also guards
            // fire-and-forget jobs such as unregistering a cancelled wait.
            let mut job = job;
            let result = guarded(|| {
                self.now = (self.settings.clock)();
                if self.now >= timer_failure.next
                    && self.next_deadline()?.is_some_and(|at| at <= self.now)
                {
                    self.expire()?;
                }
                if let Some(run) = job.take() {
                    run(self);
                }
                let deadline = if self.now < timer_failure.next {
                    Some(timer_failure.next)
                } else {
                    timer_failure = Backoff::default();
                    self.next_deadline()?
                };
                let ms = deadline.map_or(60_000, |at| {
                    at.saturating_sub((self.settings.clock)()).clamp(0, 60_000)
                });
                Ok(self.run_effects().min(Duration::from_millis(ms as u64)))
            });
            delay = match result {
                Ok(delay) => delay,
                Err(error) => {
                    if timer_failure.delay == 0 {
                        eprintln!("Review timer failed, retrying: {error}");
                    }
                    timer_failure.fail(self.now);
                    if let Some(run) = job {
                        let _ = guarded(|| {
                            run(self);
                            Ok(())
                        });
                    }
                    let retry = Duration::from_millis(timer_failure.delay as u64);
                    guarded(|| Ok(self.run_effects())).map_or(retry, |delay| retry.min(delay))
                }
            };
        }
    }

    fn next_deadline(&self) -> Result<Option<Time>> {
        let failed: Vec<_> = self.deliveries.keys().collect();
        let retry = self.deliveries.values().map(|backoff| backoff.next).min();
        Ok(self
            .sql
            .prepare_cached(
                "SELECT min(t) FROM (SELECT min(due) t FROM responses WHERE due IS NOT NULL
             AND review NOT IN (SELECT value FROM json_each(?))
             UNION ALL SELECT max(?,min(expires)) FROM threads WHERE expires IS NOT NULL
             UNION ALL SELECT max(?,min(expires)) FROM browsers
             UNION ALL SELECT ?)",
            )?
            .query_row(
                params![
                    json!(failed),
                    self.claim_retry.next,
                    self.browser_retry.next,
                    retry
                ],
                |r| r.get(0),
            )?)
    }

    fn end_delivery_retry(&mut self, id: Id, outcome: &str) {
        if self.deliveries.remove(&id).is_some() {
            eprintln!("Delivery retries ended for review {id}: {outcome}");
        }
    }

    fn expire(&mut self) -> Result<()> {
        #[cfg(test)]
        if self.panic_on_expire.replace(false) {
            panic!("fault in expire");
        }
        if self.now >= self.browser_retry.next {
            match guarded(|| self.transaction(|db| db.expire_browsers())) {
                Ok(()) => self.browser_retry = Backoff::default(),
                Err(error) => {
                    if self.browser_retry.delay == 0 {
                        eprintln!("Browser expiry failed, retrying: {error}");
                    }
                    self.browser_retry.fail(self.now);
                }
            }
        }
        let ids = self
            .sql
            .prepare_cached("SELECT review FROM responses WHERE due<=? ORDER BY due,review")?
            .query_map([self.now], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<Id>>>()?;
        // Undo can remove a hold after a backwards clock step. Its retry
        // would otherwise remain the earliest deadline forever.
        for id in self.deliveries.keys().copied().collect::<Vec<_>>() {
            if !self
                .sql
                .prepare_cached("SELECT 1 FROM responses WHERE review=? AND state='held'")?
                .exists([id])?
            {
                self.end_delivery_retry(id, "hold cancelled");
            }
        }
        if self.now >= self.claim_retry.next {
            match guarded(|| self.transaction(|db| db.expire_claims())) {
                Ok(()) => self.claim_retry = Backoff::default(),
                Err(error) => {
                    if self.claim_retry.delay == 0 {
                        eprintln!("Claim expiry failed, retrying: {error}");
                    }
                    self.claim_retry.fail(self.now);
                }
            }
        }
        for id in ids {
            if self.deliveries.get(&id).is_some_and(|b| b.next > self.now) {
                continue;
            }
            // A broken response must not delay another review or claim.
            match guarded(|| self.transaction(|db| db.deliver(id))) {
                Ok(()) => self.end_delivery_retry(id, "delivered"),
                Err(error) => {
                    let retry = self.deliveries.entry(id).or_insert_with(|| {
                        eprintln!("Delivery failed for review {id}, retrying: {error}");
                        Backoff::default()
                    });
                    retry.fail(self.reader.now);
                }
            }
        }
        Ok(())
    }

    fn touch(&self, session: &str) -> Result<()> {
        if session.trim().is_empty() {
            return Err(Error::Invalid("A session is required".into()));
        }
        self.sql.execute(
            "UPDATE threads SET expires=? WHERE claimed_by=?",
            params![self.now + i64::from(self.settings.claim_ms), session],
        )?;
        Ok(())
    }

    fn event(&self, id: Id, by: &str, name: &str, data: Value) -> Result<()> {
        self.sql.execute(
            "INSERT INTO events(scope,review,kind,actor,at,name,data)
            SELECT scope,id,kind,?,?,?,? FROM reviews WHERE id=?",
            params![by, self.now, name, data, id],
        )?;
        self.changed.set(true);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};

    // The dot-file VFS can lock the database but has no shared-memory methods.
    fn moved_wal(interrupted: bool, version: i64) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("store");
        let sql = connect(&file).unwrap();
        sql.execute_batch("INSERT INTO scopes VALUES('before'); PRAGMA wal_checkpoint(TRUNCATE)")
            .unwrap();
        // Leave the last commit in the log, as after an interrupted shutdown.
        sql.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, interrupted)
            .unwrap();
        sql.execute("INSERT INTO scopes VALUES('last')", [])
            .unwrap();
        sql.pragma_update(None, "user_version", version).unwrap();
        drop(sql);
        assert_eq!(dir.path().join("store-wal").exists(), interrupted);
        let moved = format!("file:{}?vfs=unix-dotfile", file.display());
        (dir, moved.into())
    }

    fn check_moved_wal(interrupted: bool) {
        let (_dir, path) = moved_wal(interrupted, SCHEMA);
        let sql = connect(&path).unwrap();
        let reader = Connection::open(&path).unwrap();
        reader.busy_timeout(Duration::ZERO).unwrap();
        reader.execute_batch("SELECT * FROM scopes").unwrap();
        drop(reader);
        for (pragma, value) in [("journal_mode", "delete"), ("locking_mode", "normal")] {
            assert_eq!(
                sql.pragma_query_value(None, pragma, |r| r.get::<_, String>(0))
                    .unwrap(),
                value
            );
        }
        for (pragma, value) in [
            ("synchronous", 2),
            ("busy_timeout", 5000),
            ("foreign_keys", 1),
        ] {
            assert_eq!(
                sql.pragma_query_value(None, pragma, |r| r.get::<_, i64>(0))
                    .unwrap(),
                value
            );
        }
        sql.execute("INSERT INTO scopes VALUES('after')", [])
            .unwrap();
        drop(sql);
        let sql = connect(&path).unwrap();
        assert_eq!(
            sql.query_row(
                "SELECT group_concat(name ORDER BY name) FROM scopes",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "after,before,last"
        );
    }

    #[test]
    fn moved_wal_after_clean_stop() {
        check_moved_wal(false);
    }

    #[test]
    fn moved_wal_after_interruption() {
        check_moved_wal(true);
    }

    #[test]
    fn moved_wal_can_be_recovered_by_another_opener_before_retry() {
        let (_dir, path) = moved_wal(true, SCHEMA);
        let first = connect(&path).unwrap();
        let mut retry = open_database(&path).unwrap();
        assert!(recover_wal(&mut retry).unwrap());
        first
            .execute("INSERT INTO scopes VALUES('one')", [])
            .unwrap();
        retry
            .execute("INSERT INTO scopes VALUES('two')", [])
            .unwrap();
    }

    #[test]
    fn a_failure_of_a_file_names_it_and_a_remedy() {
        use io::ErrorKind::*;
        let path = Path::new("/one/config.toml");
        let text = |error: io::Error| Error::file("save", path, &error).to_string();
        for (kind, part) in [
            (NotFound, "Create it"),
            (PermissionDenied, "Check the permissions"),
            (ReadOnlyFilesystem, "read-only"),
            (StorageFull, "Free some space"),
            (QuotaExceeded, "Free some space"),
            (InvalidData, "Save it as UTF-8"),
            (IsADirectory, "is a directory"),
            (AlreadyExists, "in the way"),
            (NotADirectory, "in the way"),
            (Other, "Check the file"),
        ] {
            let text = text(kind.into());
            assert!(
                text.starts_with("Cannot save /one/config.toml: ") && text.contains(part),
                "{text}"
            );
        }
        assert!(text(io::Error::from_raw_os_error(libc::ELOOP)).contains("is a link"));
        let error = Error::file("save", path, &io::Error::from_raw_os_error(libc::EMFILE));
        assert!(matches!(error, Error::Descriptors));
    }

    #[tokio::test]
    async fn the_file_in_the_way_of_the_database_is_named_and_the_remedy_works() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reviews.sqlite");
        let beside = |suffix| dir.path().join(format!("reviews.sqlite{suffix}"));
        let open = async || Store::open(&path, vec![], Settings::default()).await;
        let refused = async |file: &Path, reason: &str| {
            let text = open().await.err().unwrap().to_string();
            let named = format!(" {}: {reason}", file.display());
            assert!(text.contains(&named), "{text}");
        };
        let works = async || open().await.unwrap().shutdown().await;
        works().await;
        fs::create_dir(beside("-wal")).unwrap();
        refused(&beside("-wal"), "it is a directory").await;
        fs::remove_dir(beside("-wal")).unwrap();
        works().await;

        let mode = |file: &Path, mode| {
            fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(&path, 0o400);
        // Root can write to it all the same.
        if check_access(&path).is_ok() {
            return;
        }
        refused(&path, "permission denied").await;
        // Nothing with that mode stays behind.
        mode(&path, 0o600);
        works().await;
        fs::write(beside("-wal"), "").unwrap();
        mode(&beside("-wal"), 0);
        refused(&beside("-wal"), "permission denied").await;
        mode(&beside("-wal"), 0o600);
        works().await;
        // What an earlier version left there, one after the other.
        let sql = Connection::open(&path).unwrap();
        sql.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
            .unwrap();
        sql.execute("INSERT INTO scopes VALUES('kept')", [])
            .unwrap();
        drop(sql);
        for suffix in ["-wal", "-shm"] {
            mode(&beside(suffix), 0o400);
        }
        for suffix in ["-wal", "-shm"] {
            refused(&beside(suffix), "permission denied").await;
            mode(&beside(suffix), 0o600);
        }
        works().await;
        mode(dir.path(), 0o500);
        refused(dir.path(), "permission denied").await;
        mode(dir.path(), 0o700);
        works().await;
        let sql = Connection::open(&path).unwrap();
        let kept = sql.query_row("SELECT name FROM scopes", [], |r| r.get::<_, String>(0));
        assert_eq!(kept.unwrap(), "kept");
    }

    #[tokio::test]
    async fn a_database_that_cannot_be_used_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reviews.sqlite");
        let open = || Store::open(&path, vec![], Settings::default());
        let named = |error: Error, part: &str| {
            let text = error.to_string();
            assert!(
                text.contains(path.to_str().unwrap()) && text.contains(part),
                "{text}"
            );
        };
        std::fs::write(&path, [b'x'; 8192]).unwrap();
        named(open().await.err().unwrap(), "not a database");
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        named(open().await.err().unwrap(), "is a directory");
        std::fs::remove_dir(&path).unwrap();
        let store = open().await.unwrap();
        // SQLite reports this limit as it does a full disk.
        let limit = |db: &mut Db| Ok(db.sql.pragma_update(None, "max_page_count", 1)?);
        store.dispatch(limit).await.unwrap();
        let error = store.register_scope("x".repeat(100_000)).await;
        named(error.unwrap_err(), "Free some space");
        store.shutdown().await;
    }

    #[test]
    fn moved_wal_recovery_respects_an_active_reader() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("store");
        let reader = connect(&file).unwrap();
        reader.execute_batch("BEGIN; SELECT * FROM scopes").unwrap();
        // Normal WAL writers can still commit alongside this reader.
        let writer = connect(&file).unwrap();
        writer
            .execute("INSERT INTO scopes VALUES('new')", [])
            .unwrap();
        drop(writer);

        let mut recovery = open_database(&file).unwrap();
        recovery.busy_timeout(Duration::ZERO).unwrap();
        assert!(matches!(
            recover_wal(&mut recovery),
            Err(Error::Sql(e)) if e.sqlite_error_code() == Some(ffi::ErrorCode::DatabaseBusy)
        ));
        let mut rows = reader.prepare("SELECT * FROM scopes").unwrap();
        assert!(!rows.exists([]).unwrap());
        reader.execute_batch("COMMIT").unwrap();
        assert!(rows.exists([]).unwrap());
    }

    #[test]
    fn moved_wal_rejects_unknown_schema_in_log_without_checkpointing() {
        let (dir, path) = moved_wal(true, 99);
        let files =
            || ["store", "store-wal"].map(|name| std::fs::read(dir.path().join(name)).unwrap());
        let before = files();
        assert!(matches!(
            connect(&path),
            Err(Error::Schema { found: 99, .. })
        ));
        assert_eq!(files(), before);
    }

    #[test]
    fn disk_store_uses_full_sync_even_when_wal_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("store");
        let check = |path: &Path, mode: &str| {
            let sql = connect(path).unwrap();
            assert_eq!(
                sql.pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0))
                    .unwrap(),
                mode
            );
            assert_eq!(
                sql.pragma_query_value(None, "synchronous", |r| r.get::<_, i64>(0))
                    .unwrap(),
                2
            );
            sql.execute("INSERT INTO scopes VALUES(?)", [mode]).unwrap();
        };
        // A successful WAL pragma would leave the next write unable to open -shm.
        let blocked = dir.path().join("store-shm");
        std::fs::create_dir(&blocked).unwrap();
        check(&file, "delete");
        std::fs::remove_dir(blocked).unwrap();
        // A reader arriving after schema commit prevents the journal switch.
        let writer = Connection::open(&file).unwrap();
        let reader = Connection::open(&file).unwrap();
        reader
            .execute_batch("BEGIN; SELECT * FROM scopes;")
            .unwrap();
        prefer_wal(&writer).unwrap();
        drop(reader);
        writer
            .execute("INSERT INTO scopes VALUES('busy')", [])
            .unwrap();
        drop(writer);
        check(&file, "wal");
        let sql = connect(&file).unwrap();
        assert_eq!(
            sql.query_row("SELECT count(*) FROM scopes", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            3
        );
        // SQLite's dot-file locking VFS has no shared-memory support.
        check(
            Path::new(&format!(
                "file:{}/other?vfs=unix-dotfile",
                dir.path().display()
            )),
            "delete",
        );
    }

    #[tokio::test]
    async fn worker_unwinds_the_transaction_before_serving_the_next_call() {
        let store = Store::open(":memory:", vec![], Settings::default())
            .await
            .unwrap();
        let result: Result<()> = store
            .run(|db| {
                db.sql
                    .execute("INSERT INTO removed(id,session) VALUES(42,'s')", [])?;
                panic!("fault inside transaction")
            })
            .await;
        assert!(matches!(result, Err(Error::Panic)));
        store
            .run(|db| {
                assert!(!db.sql.prepare("SELECT 1 FROM removed")?.exists([])?);
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn expire_panic_does_not_stop_worker_or_lose_job() {
        let store = Store::open(":memory:", vec![], Settings::default())
            .await
            .unwrap();
        store.run(|db| {
            db.sql.execute("INSERT INTO threads(scope,kind,state,original,expires) VALUES('x','x','x','x',0)",[])?;
            db.panic_on_expire.set(true);
            Ok(())
        }).await.unwrap();
        store.heartbeat("s".into()).await.unwrap();
        store.heartbeat("s".into()).await.unwrap();
    }

    #[tokio::test]
    async fn stale_retry_leaves_no_deadline_after_a_hold_disappears() {
        let store = Store::open(":memory:", vec![], Settings::default())
            .await
            .unwrap();
        store
            .dispatch(|db| {
                // Undo after a backwards clock step can leave a retry without a hold.
                db.deliveries.insert(42, Backoff::default());
                db.expire()?;
                assert_eq!(db.next_deadline()?, None);
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn failed_browser_expiry_does_not_block_claims_or_spin() {
        let store = Store::open(":memory:", vec![], Settings::default())
            .await
            .unwrap();
        store
            .dispatch(|db| {
                db.sql.execute_batch(
                    "INSERT INTO browsers(digest,paired,last_used,expires) VALUES(zeroblob(32),0,0,0);
                     INSERT INTO threads(scope,kind,state,original,claimed_by,expires)
                     VALUES('x','x','x','x','s',0);
                     CREATE TRIGGER fail_browser BEFORE DELETE ON browsers
                     BEGIN SELECT RAISE(ABORT,'fault'); END;",
                )?;
                db.expire()?;
                assert!(
                    !db.sql
                        .prepare("SELECT 1 FROM threads WHERE claimed_by IS NOT NULL")?
                        .exists([])?
                );
                assert!(db.browser_retry.next > db.now);
                assert_eq!(db.next_deadline()?, Some(db.browser_retry.next));
                db.sql.execute_batch("DROP TRIGGER fail_browser")?;
                db.now = db.browser_retry.next;
                db.expire()?;
                assert_eq!(db.next_deadline()?, None);
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn failed_claim_expiry_schedules_a_future_wakeup() {
        let store = Store::open(":memory:", vec![], Settings::default())
            .await
            .unwrap();
        store
            .dispatch(|db| {
                db.sql.execute_batch(
                    "INSERT INTO threads(scope,kind,state,original,claimed_by,expires)
                     VALUES('x','x','x','x','s',0);
                     CREATE TRIGGER fail_expiry BEFORE UPDATE OF claimed_by ON threads
                     BEGIN SELECT RAISE(ABORT,'fault'); END;",
                )?;
                db.expire()?;
                assert!(db.claim_retry.next > db.now);
                assert_eq!(db.next_deadline()?, Some(db.claim_retry.next));
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn timer_error_runs_effects_before_the_next_job() {
        let store = Store::open(":memory:", vec![], Settings::default())
            .await
            .unwrap();
        let reply = store
            .dispatch(|db| {
                // Fail the deadline query after the job. An unregistered kind
                // makes cleanup finish synchronously in the same worker turn.
                db.sql.execute_batch(
                    "INSERT INTO removed VALUES(42,'s','gone','scope');
                     DROP TABLE responses;",
                )?;
                Ok(db.enqueue_cleanup(42))
            })
            .await
            .unwrap();
        store
            .dispatch(move |_| {
                assert_eq!(
                    reply.borrow().as_ref().unwrap()["code"],
                    "cleanup_abandoned"
                );
                Ok(())
            })
            .await
            .unwrap();
    }

    /// A store in a file, and a clock that the test sets.
    async fn stored() -> (tempfile::TempDir, Store, Arc<AtomicI64>) {
        let dir = tempfile::tempdir().unwrap();
        let time = Arc::new(AtomicI64::new(0));
        let clock = time.clone();
        let settings = Settings {
            clock: Arc::new(move || clock.load(Ordering::SeqCst)),
            ..Default::default()
        };
        let store = Store::open(dir.path().join("store"), vec![], settings)
            .await
            .unwrap();
        (dir, store, time)
    }

    /// Two ends for a closure that stops on its way until the test goes on.
    fn stop() -> (impl FnOnce(), oneshot::Receiver<()>, mpsc::Sender<()>) {
        let (reached, there) = oneshot::channel();
        let (go, wait) = mpsc::channel();
        let stop = move || {
            reached.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(30)).unwrap();
        };
        (stop, there, go)
    }

    fn new_scope(db: &Db) -> Result<usize> {
        Ok(db.sql.execute("INSERT INTO scopes VALUES('new')", [])?)
    }

    fn scopes(db: &Reader) -> Result<i64> {
        Ok(db
            .sql
            .query_row("SELECT count(*) FROM scopes", [], |r| r.get(0))?)
    }

    #[tokio::test]
    async fn a_read_has_one_state_and_the_next_one_sees_the_write() {
        let (_dir, store, _) = stored().await;
        let (stop, there, go) = stop();
        let reader = store.clone();
        let read = tokio::spawn(async move {
            let twice = move |db: &Reader| {
                let before = scopes(db)?;
                stop();
                Ok((before, scopes(db)?))
            };
            reader.read(twice).await
        });
        there.await.unwrap();
        // Answered while the read goes on.
        store.run(new_scope).await.unwrap();
        go.send(()).unwrap();
        assert_eq!(read.await.unwrap().unwrap(), (0, 0));
        assert_eq!(store.read(scopes).await.unwrap(), 1);
        // A connection that only reads refuses the rest.
        let write = |db: &Reader| Ok(db.sql.execute("DELETE FROM scopes", [])?);
        assert!(store.read(write).await.is_err());
        assert_eq!(store.read(scopes).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn a_session_is_recognized_and_renewed_beside_a_blocked_write() {
        let (_dir, store, time) = stored().await;
        let id = store.pair_browser([1; 32]).await.unwrap();
        let (stop, there, go) = stop();
        let writer = store.clone();
        let write = tokio::spawn(async move {
            writer
                .run(move |_| {
                    stop();
                    Ok(())
                })
                .await
        });
        there.await.unwrap();
        let day = 86_400_000;
        time.store(day, Ordering::SeqCst);
        for _ in 0..2 {
            let found = store.authenticate_browser(id, [1; 32], true).await.unwrap();
            assert!(found.is_some());
        }
        assert!(!write.is_finished());
        go.send(()).unwrap();
        write.await.unwrap().unwrap();
        assert_eq!(store.browsers().await.unwrap()[0]["last_used"], day);
    }

    #[tokio::test]
    async fn a_read_after_a_deadline_sees_its_effect() {
        let (_dir, store, time) = stored().await;
        store.pair_browser([1; 32]).await.unwrap();
        let paired = |db: &Reader| Ok(db.sql.prepare("SELECT 1 FROM browsers")?.exists([])?);
        assert!(store.read(paired).await.unwrap());
        time.store(Time::MAX / 2, Ordering::SeqCst);
        assert!(!store.read(paired).await.unwrap());
    }

    // Else the window waits for the next change to hear of this one.
    #[tokio::test]
    async fn an_answer_to_a_poll_never_claims_a_later_version() {
        let (_dir, store, _) = stored().await;
        let (stop, there, go) = stop();
        let reader = store.clone();
        let read = tokio::spawn(async move {
            reader
                .read(move |_| {
                    stop();
                    Ok(())
                })
                .await
        });
        there.await.unwrap();
        let before = *store.changed.borrow();
        let poller = store.clone();
        let poll =
            tokio::spawn(async move { poller.owner_events(None, None, Duration::ZERO).await });
        // The poll runs until it waits for the read before it.
        tokio::task::yield_now().await;
        let change = |db: &Db| {
            db.changed.set(true);
            Ok(())
        };
        store.run(change).await.unwrap();
        assert_ne!(*store.changed.borrow(), before);
        go.send(()).unwrap();
        assert_eq!(poll.await.unwrap().unwrap()["version"], before);
        read.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn reading_does_not_keep_the_log_growing() {
        let (dir, store, _) = stored().await;
        let log = dir.path().join("store-wal");
        for _ in 0..8 {
            let write = |db: &Db| {
                Ok(db
                    .sql
                    .execute("INSERT INTO scopes VALUES(hex(randomblob(2000000)))", [])?)
            };
            store.run(write).await.unwrap();
            store.read(scopes).await.unwrap();
        }
        // Two of the eight, with what SQLite adds to a page.
        assert!(std::fs::metadata(&log).unwrap().len() < 20_000_000);
        // The connection that can clear the log away has to be the last one, also
        // after a read that nobody waits for any more.
        let (stop, there, go) = stop();
        let reader = store.clone();
        let read = tokio::spawn(async move {
            let stopped = |_: &Reader| {
                stop();
                Ok(())
            };
            reader.read(stopped).await
        });
        there.await.unwrap();
        read.abort();
        assert!(read.await.is_err());
        let mut end = std::pin::pin!(store.shutdown());
        let early = tokio::time::timeout(Duration::from_millis(100), &mut end);
        assert!(early.await.is_err());
        go.send(()).unwrap();
        end.await;
        assert!(!log.exists());
    }

    #[tokio::test]
    async fn without_a_log_the_worker_answers_everything() {
        let dir = tempfile::tempdir().unwrap();
        let file = format!("file:{}/store?vfs=unix-dotfile", dir.path().display());
        for path in [":memory:", &file] {
            let store = Store::open(path, vec![], Settings::default())
                .await
                .unwrap();
            assert!(store.looks.is_none());
            assert_eq!(store.read(scopes).await.unwrap(), 0);
        }
    }
}
