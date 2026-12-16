//! Option C v1. Producers only publish values under shard -> queue; the prepared
//! session owns all disk state and becomes the single writer after installation.

use super::*;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

mod codec;
#[cfg(test)]
pub(super) mod tests;
mod writer;

const CACHE_MAX_FILE_BYTES: u64 = 234_881_024;
const COMPACT_FILE_BYTES_THRESHOLD: u64 = 201_326_592;
const COMPACT_JOURNAL_BYTES_THRESHOLD: u64 = 33_554_432;
const COMPACT_JOURNAL_OPS_THRESHOLD: u64 = 65_536;
const PERSIST_QUEUE_CAPACITY: usize = 16_384;

type Block = [u8; ATTR_BLOCK_LEN];
type Key = [u8; NON_FLAIR_KEY_LEN];
type Watermarks = [u64; REGISTRY_SHARDS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Upsert = 1,
    Ensure = 2,
    Evict = 3,
}

#[derive(Clone, Copy)]
struct JournalOp {
    kind: Kind,
    shard_idx: usize,
    uid: u32,
    seq: u64,
    key: Key,
    vanilla: Block,
}

#[derive(Default)]
pub(super) struct PersistQueueState {
    ops: Vec<JournalOp>,
    overflow_epoch: u64,
    needs_full_checkpoint: bool,
    closed: bool,
}

impl PersistQueueState {
    fn invalidate(&mut self) {
        self.ops.clear();
        self.needs_full_checkpoint = true;
        match self.overflow_epoch.checked_add(1) {
            Some(epoch) => self.overflow_epoch = epoch,
            None => self.closed = true,
        }
    }

    fn push(&mut self, op: JournalOp) {
        if self.closed {
            return;
        }
        // Even while dirty, later ops may fall *after* a shard's watermark.
        if self.ops.len() >= PERSIST_QUEUE_CAPACITY || self.ops.try_reserve(1).is_err() {
            self.invalidate();
        } else {
            self.ops.push(op);
        }
    }
}

impl SnapshotRegistry {
    pub(super) fn enqueue(
        &self,
        shard: &mut RegistryShard,
        shard_idx: usize,
        kind: Kind,
        uid: u32,
        key: Key,
        vanilla: Block,
    ) {
        let next = shard.seq.checked_add(1);
        if let Some(seq) = next {
            shard.seq = seq;
        }
        if let Some(queue) = self.queue.as_ref().and_then(Weak::upgrade) {
            let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
            match next {
                Some(seq) => q.push(JournalOp { kind, shard_idx, uid, seq, key, vanilla }),
                None => q.closed = true,
            }
        }
    }

    pub(super) fn invalidate_queue(&self) {
        if let Some(queue) = self.queue.as_ref().and_then(Weak::upgrade) {
            queue.lock().unwrap_or_else(|e| e.into_inner()).invalidate();
        }
    }
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn unsupported(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn regular_file(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(Some(m)),
        Ok(_) => Err(unsupported("not a regular cache file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

struct CacheFileLock {
    file: File,
}

impl Drop for CacheFileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

impl CacheFileLock {
    fn acquire(path: &Path) -> io::Result<Self> {
        let lock = sidecar(path, ".lock");
        regular_file(&lock)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0x1 | 0x2);
        }
        let file = options.open(lock)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { file }),
            Err(fs::TryLockError::WouldBlock) => Err(unsupported("cache lock already held")),
            Err(fs::TryLockError::Error(e)) => Err(e),
        }
    }
}

pub(crate) struct PreparedPersistence {
    path: PathBuf,
    lock: Option<CacheFileLock>,
    binding: Option<writer::Binding>,
    queue: Arc<Mutex<PersistQueueState>>,
    pending: Vec<JournalOp>,
    committed_seq: Watermarks,
    file_bytes: u64,
    journal_bytes: u64,
    journal_ops: u64,
    failures: u8,
    disabled: fn() -> bool,
    #[cfg(test)]
    faults: writer::Faults,
}

impl PreparedPersistence {
    fn queue(&self) -> MutexGuard<'_, PersistQueueState> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn threshold_reached(&self) -> bool {
        self.file_bytes >= COMPACT_FILE_BYTES_THRESHOLD
            || self.journal_bytes >= COMPACT_JOURNAL_BYTES_THRESHOLD
            || self.journal_ops >= COMPACT_JOURNAL_OPS_THRESHOLD
    }
}

impl Drop for PreparedPersistence {
    fn drop(&mut self) {
        self.queue().closed = true;
    }
}

fn prepare(path: &Path, cap: usize) -> io::Result<(SnapshotRegistry, PreparedPersistence)> {
    let start = Instant::now();
    let (lock, binding, loaded) = if regular_file(path)?.is_some() {
        let lock = CacheFileLock::acquire(path)?;
        let binding = writer::Binding::read(path)?;
        let mut input = BufReader::new(File::open(path)?);
        let loaded = codec::load(&mut input, binding.len, cap)?;
        if writer::Binding::read(path)? != binding {
            return Err(unsupported("cache changed during hydration"));
        }
        (Some(lock), Some(binding), loaded)
    } else {
        (None, None, codec::Loaded::empty(cap, false))
    };
    let mut registry = loaded.registry;
    let entries = registry.total_entries();
    registry.publish_presence(entries != 0);
    let committed_seq = std::array::from_fn(|i| {
        registry.shards[i].get_mut().unwrap_or_else(|e| e.into_inner()).seq
    });
    let session = PreparedPersistence {
        path: path.to_owned(),
        lock,
        file_bytes: binding.as_ref().map_or(0, |b| b.len),
        binding,
        queue: Arc::default(),
        pending: Vec::new(),
        committed_seq,
        journal_bytes: loaded.journal_bytes,
        journal_ops: loaded.journal_ops,
        failures: 0,
        disabled: crate::hook::is_disabled,
        #[cfg(test)]
        faults: writer::Faults::default(),
    };
    let dirty = loaded.repair || loaded.upgrade || session.threshold_reached();
    session.queue().needs_full_checkpoint = dirty;
    registry.queue = Some(Arc::downgrade(&session.queue));
    if loaded.repair {
        crate::logger::warn(if loaded.rejected_tail_bytes == 0 {
            "Option C replay cache: corrupt v1 checkpoint discarded"
        } else {
            "Option C replay cache: rejected invalid journal tail"
        });
    }
    crate::logger::info(&format!(
        "Option C replay cache: restored_entries={entries} journal_ops={} load_ms={} rejected_tail_bytes={} checkpoint_pending={dirty}",
        session.journal_ops, start.elapsed().as_millis(), loaded.rejected_tail_bytes
    ));
    Ok((registry, session))
}

pub(crate) fn init_global_persistence(path: &Path) -> Option<PreparedPersistence> {
    const ALREADY_INITIALIZED: &str = "Option C replay cache: registry already initialized; keeping existing state";
    if GLOBAL_REGISTRY.get().is_some() {
        crate::logger::warn(ALREADY_INITIALIZED);
        return None;
    }
    let (mut registry, session) = match prepare(path, SHARD_GEN_CAPACITY) {
        Ok((registry, session)) => (registry, Some(session)),
        Err(err) => {
            crate::logger::warn(&format!("Option C replay cache: RAM-only ({err})"));
            (SnapshotRegistry::new(), None)
        }
    };
    registry.publishes_global_flag = true;
    if GLOBAL_REGISTRY.set(registry).is_err() {
        crate::logger::warn(ALREADY_INITIALIZED);
        return None;
    }
    // Any one shard excludes clear. Never publish a late false over a concurrent insert.
    let global = GLOBAL_REGISTRY.get()?;
    let _guard = global.shards[0].read().unwrap_or_else(|e| e.into_inner());
    if global.has_entries() {
        HAS_VANILLA_SNAPSHOTS.store(true, Ordering::Release);
    }
    session
}
