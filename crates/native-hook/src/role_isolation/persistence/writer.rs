//! Single-consumer protocol. A detached batch belongs to this writer until
//! synced or superseded by a checkpoint. No disk I/O under a registry/queue lock.

use super::*;
use codec::{CACHE_HEADER_LEN, Crc32, Entry, JOURNAL_RECORD_LEN};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::time::SystemTime;

const PERSIST_FLUSH_INTERVAL: Duration = Duration::from_millis(250);
const MAX_RETRY_BACKOFF: Duration = Duration::from_secs(30);
const RENAME_RETRY_DEADLINE: Duration = Duration::from_millis(500);
const RENAME_RETRY_INTERVAL: Duration = Duration::from_millis(10);

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    Spawn,
    Write,
    Partial,
    Flush,
    Sync,
    Rename,
    TransientRename,
    Io(io::ErrorKind),
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Point {
    Shard(usize),
    Published,
}

#[cfg(test)]
#[derive(Default)]
pub(super) struct Faults {
    pub(super) fail: Option<Fault>,
    pub(super) callback: Option<Box<dyn Fn(&SnapshotRegistry, Point) + Send>>,
}

#[cfg(test)]
impl Faults {
    fn take(&mut self, fault: Fault) -> bool {
        if self.fail == Some(fault) {
            self.fail = None;
            return true;
        }
        false
    }

    fn check(&mut self, fault: Fault) -> io::Result<()> {
        if self.take(fault) {
            Err(io::Error::other("injected transaction failure"))
        } else {
            Ok(())
        }
    }
}

// Detect unexpected changes by non-cooperating writers, including same-size
// schema replacement. A failed append updates this binding, not committed counters.
#[derive(PartialEq, Eq)]
pub(super) struct Binding {
    pub(super) len: u64,
    prefix: [u8; CACHE_HEADER_LEN],
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(unix)]
    inode: u64,
}

impl Binding {
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        regular_file(path)?.ok_or_else(|| unsupported("cache disappeared"))?;
        Self::from_file(&mut File::open(path)?)
    }

    fn from_file(file: &mut File) -> io::Result<Self> {
        let meta = file.metadata()?;
        let len = meta.len();
        if len > CACHE_MAX_FILE_BYTES {
            return Err(unsupported("oversized cache"));
        }
        let mut prefix = [0; CACHE_HEADER_LEN];
        let n = len.min(CACHE_HEADER_LEN as u64) as usize;
        file.read_exact(&mut prefix[..n])?;
        Ok(Self {
            len,
            prefix,
            modified: meta.modified()?,
            created: meta.created().ok(),
            #[cfg(unix)]
            inode: std::os::unix::fs::MetadataExt::ino(&meta),
        })
    }

    fn same_identity(&self, other: &Self) -> bool {
        #[cfg(unix)]
        if self.inode != other.inode {
            return false;
        }
        self.created == other.created && self.prefix == other.prefix
    }
}

struct Checkpoint {
    marks: Watermarks,
    len: u64,
    header: [u8; CACHE_HEADER_LEN],
}

impl PreparedPersistence {
    pub(crate) fn spawn(self) {
        if (self.disabled)() {
            return;
        }
        let Some(registry) = GLOBAL_REGISTRY.get() else { return };
        if let Err(err) = self.try_spawn(registry) {
            crate::logger::warn(&format!("Option C replay cache: writer spawn failed; RAM-only ({err})"));
        }
    }

    fn try_spawn(self, registry: &'static SnapshotRegistry) -> io::Result<()> {
        #[cfg(test)]
        if self.faults.fail == Some(Fault::Spawn) {
            return Err(io::Error::other("injected spawn failure"));
        }
        let _writer = std::thread::Builder::new()
            .name("fm27-optc-persist".into())
            .spawn(move || self.run(registry))?;
        Ok(())
    }

    fn stopped(&self) -> bool {
        (self.disabled)() || self.queue().closed
    }

    fn check_running(&self) -> io::Result<()> {
        if self.stopped() {
            return Err(unsupported("session stopped"));
        }
        Ok(())
    }

    pub(super) fn backoff(&self) -> Duration {
        match self.failures {
            1..=8 => (PERSIST_FLUSH_INTERVAL * (1u32 << (self.failures - 1))).min(MAX_RETRY_BACKOFF),
            _ => Duration::ZERO,
        }
    }

    pub(super) fn run(mut self, registry: &SnapshotRegistry) {
        while !self.stopped() {
            let _ = self.flush_once(registry);
            let wait = PERSIST_FLUSH_INTERVAL.max(self.backoff());
            let start = Instant::now();
            while !self.stopped() && start.elapsed() < wait {
                std::thread::sleep(wait.saturating_sub(start.elapsed()).min(PERSIST_FLUSH_INTERVAL));
            }
        }
    }

    pub(in crate::role_isolation) fn flush_once(&mut self, registry: &SnapshotRegistry) -> io::Result<()> {
        self.check_running()?;
        match self.transaction(registry) {
            Ok(committed) => {
                if committed {
                    self.failures = 0;
                }
                Ok(())
            }
            Err(err) => {
                self.queue().needs_full_checkpoint = true;
                self.failures = self.failures.saturating_add(1);
                let fatal = matches!(err.kind(), io::ErrorKind::InvalidData | io::ErrorKind::StorageFull
                    | io::ErrorKind::ReadOnlyFilesystem | io::ErrorKind::OutOfMemory);
                if fatal || self.failures >= 9 {
                    self.queue().closed = true;
                    crate::logger::warn(&format!("Option C replay cache: stopping writer; RAM-only ({err})"));
                } else if self.failures == 1 {
                    crate::logger::warn(&format!("Option C replay cache: transaction failed; checkpoint scheduled ({err})"));
                }
                Err(err)
            }
        }
    }

    // True means a transaction committed; idle and invalidated snapshots do not
    // reset a failure episode. Pending batches always precede new queue entries.
    fn transaction(&mut self, registry: &SnapshotRegistry) -> io::Result<bool> {
        let (dirty, empty) = {
            let q = self.queue();
            (q.needs_full_checkpoint, q.ops.is_empty())
        };
        if self.lock.is_none() {
            if !dirty && empty {
                return Ok(false);
            }
            let lock = CacheFileLock::acquire(&self.path)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            if regular_file(&self.path)?.is_some() {
                return Err(unsupported("another session created the cache"));
            }
            self.lock = Some(lock);
        }
        if self.binding.is_none() || dirty || self.threshold_reached() {
            return self.compact_once(registry);
        }
        if self.pending.is_empty() {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            if q.needs_full_checkpoint {
                drop(q);
                return self.compact_once(registry);
            }
            std::mem::swap(&mut q.ops, &mut self.pending);
        }
        if self.pending.is_empty() {
            return Ok(false);
        }
        let Some(batch) = self.prepare_batch() else {
            return self.compact_once(registry);
        };
        self.append(batch)?;
        Ok(true)
    }

    fn verify_binding(&self) -> io::Result<()> {
        if self.lock.is_none() {
            return Err(unsupported("no cache lock"));
        }
        let unchanged = match &self.binding {
            Some(expected) => &Binding::read(&self.path)? == expected,
            None => regular_file(&self.path)?.is_none(),
        };
        if !unchanged {
            return Err(unsupported("unexpected cache replacement"));
        }
        Ok(())
    }

    pub(super) fn prepare_batch(&self) -> Option<Batch> {
        let size = self.pending.len().checked_mul(JOURNAL_RECORD_LEN)?;
        let len = self.file_bytes.checked_add(size as u64)?;
        if len > CACHE_MAX_FILE_BYTES {
            return None;
        }
        let mut marks = self.committed_seq;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).ok()?;
        for op in &self.pending {
            let mark = marks.get_mut(op.shard_idx)?;
            if mark.checked_add(1)? != op.seq {
                return None;
            }
            *mark = op.seq;
            bytes.extend(op.encode());
        }
        Some(Batch {
            bytes,
            len,
            marks,
            journal_bytes: self.journal_bytes.checked_add(size as u64)?,
            journal_ops: self.journal_ops.checked_add(self.pending.len() as u64)?,
        })
    }

    fn append(&mut self, batch: Batch) -> io::Result<()> {
        self.check_running()?;
        if self.lock.is_none() || regular_file(&self.path)?.is_none() {
            return Err(unsupported("lost cache file or lock"));
        }
        let mut file = OpenOptions::new().read(true).write(true).open(&self.path)?;
        // Bind the actual writable handle, not a previous open of the same path.
        if self.binding.as_ref() != Some(&Binding::from_file(&mut file)?) {
            return Err(unsupported("unexpected cache replacement"));
        }
        if file.seek(SeekFrom::End(0))? != self.file_bytes {
            return Err(unsupported("cache length changed"));
        }
        self.check_running()?;
        let result = self.write_batch(&mut file, &batch.bytes);
        drop(file);
        self.check_running()?;
        // A write may have reached disk even on error. Only accept a length in
        // this batch's range, and never issue another append until a checkpoint.
        let after = Binding::read(&self.path).map_err(|_| unsupported("lost append binding"))?;
        if !self.binding.as_ref().is_some_and(|old| old.same_identity(&after))
            || !(self.file_bytes..=batch.len).contains(&after.len)
            || (result.is_ok() && after.len != batch.len)
        {
            return Err(unsupported("unexpected cache change during append"));
        }
        self.binding = Some(after);
        result?;
        self.committed_seq = batch.marks;
        self.file_bytes = batch.len;
        self.journal_bytes = batch.journal_bytes;
        self.journal_ops = batch.journal_ops;
        self.pending.clear();
        Ok(())
    }

    fn write_batch(&mut self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        #[cfg(test)]
        {
            if self.faults.take(Fault::Partial) {
                file.write_all(&bytes[..bytes.len() / 2])?;
                return Err(io::Error::other("partial write"));
            }
            if let Some(Fault::Io(kind)) = self.faults.fail {
                return Err(kind.into());
            }
        }
        file.write_all(bytes)?;
        #[cfg(test)]
        self.faults.check(Fault::Flush)?;
        file.flush()?;
        self.sync(file)
    }

    fn sync(&mut self, file: &File) -> io::Result<()> {
        #[cfg(test)]
        self.faults.check(Fault::Sync)?;
        file.sync_all()
    }
}

pub(super) struct Batch {
    bytes: Vec<u8>,
    len: u64,
    marks: Watermarks,
    journal_bytes: u64,
    journal_ops: u64,
}

// Own only the temporary path created with create_new, never the destination.
struct Temporary {
    path: PathBuf,
    published: bool,
}

impl Temporary {
    fn create(path: &Path) -> io::Result<(Self, File)> {
        let tmp = sidecar(path, ".tmp");
        if regular_file(&tmp)?.is_some() {
            fs::remove_file(&tmp)?;
        }
        let file = File::create_new(&tmp)?;
        Ok((Self { path: tmp, published: false }, file))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if !self.published && matches!(regular_file(&self.path), Ok(Some(_))) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl PreparedPersistence {
    pub(super) fn compact_once(&mut self, registry: &SnapshotRegistry) -> io::Result<bool> {
        self.check_running()?;
        let epoch = {
            let mut q = self.queue();
            q.needs_full_checkpoint = true;
            q.overflow_epoch
        };
        self.verify_binding()?;
        let (mut tmp, file) = Temporary::create(&self.path)?;
        let checkpoint = self.write_checkpoint(file, registry)?;
        if !self.rename_with_retry(&tmp.path, epoch)? {
            return Ok(false);
        }
        tmp.published = true;
        #[cfg(test)]
        if let Some(callback) = &self.faults.callback {
            callback(registry, Point::Published);
        }
        self.check_running()?;
        let binding = Binding::read(&self.path).map_err(|_| unsupported("lost checkpoint binding"))?;
        if binding.len != checkpoint.len || binding.prefix != checkpoint.header {
            return Err(unsupported("unexpected checkpoint replacement"));
        }
        self.binding = Some(binding);
        self.acknowledge(checkpoint, epoch);
        Ok(true)
    }

    fn write_checkpoint(&mut self, file: File, registry: &SnapshotRegistry) -> io::Result<Checkpoint> {
        let mut out = BufWriter::new(file);
        #[cfg(test)]
        self.faults.check(Fault::Write)?;
        out.write_all(&[0; CACHE_HEADER_LEN])?;
        let mut crc = Crc32::new();
        let mut marks = [0; REGISTRY_SHARDS];
        let mut entries = Vec::new();
        let mut count = 0u32;
        for (i, mark) in marks.iter_mut().enumerate() {
            self.check_running()?;
            *mark = snapshot_shard(&registry.shards[i], &mut entries)?;
            #[cfg(test)]
            if let Some(callback) = &self.faults.callback {
                callback(registry, Point::Shard(i));
            }
            self.check_running()?;
            count = count.checked_add(u32::try_from(entries.len()).map_err(|_| unsupported("shard count"))?)
                .ok_or_else(|| unsupported("checkpoint count"))?;
            for entry in &entries {
                let b = entry.encode(i);
                crc.update(&b);
                out.write_all(&b)?;
            }
        }
        self.check_running()?;
        let len = codec::checkpoint_end(count, registry.gen_cap).ok_or_else(|| unsupported("checkpoint capacity"))?;
        if out.stream_position()? != len {
            return Err(unsupported("checkpoint length mismatch"));
        }
        let header = codec::header(registry.gen_cap, count, crc.finish());
        out.rewind()?;
        out.write_all(&header)?;
        out.flush()?;
        self.sync(out.get_ref())?;
        drop(out);
        Ok(Checkpoint { marks, len, header })
    }

    fn rename_with_retry(&mut self, tmp: &Path, epoch: u64) -> io::Result<bool> {
        let start = Instant::now();
        loop {
            self.check_running()?;
            self.verify_binding()?;
            if regular_file(tmp)?.is_none() {
                return Err(unsupported("checkpoint temporary file disappeared"));
            }
            if self.queue().overflow_epoch != epoch {
                return Ok(false);
            }
            self.check_running()?;
            match self.rename(tmp) {
                Ok(()) => return Ok(true),
                Err(err) if retryable_rename(&err) => {
                    let left = RENAME_RETRY_DEADLINE.saturating_sub(start.elapsed());
                    if left.is_zero() {
                        return Err(err);
                    }
                    std::thread::sleep(left.min(RENAME_RETRY_INTERVAL));
                    if start.elapsed() >= RENAME_RETRY_DEADLINE {
                        return Err(err);
                    }
                }
                Err(err) => return Err(err),
            }
        }
    }

    fn rename(&mut self, tmp: &Path) -> io::Result<()> {
        #[cfg(test)]
        {
            self.faults.check(Fault::Rename)?;
            if self.faults.take(Fault::TransientRename) {
                return Err(io::ErrorKind::ResourceBusy.into());
            }
        }
        fs::rename(tmp, &self.path)
    }

    fn acknowledge(&mut self, checkpoint: Checkpoint, epoch: u64) {
        self.committed_seq = checkpoint.marks;
        self.file_bytes = checkpoint.len;
        self.journal_bytes = 0;
        self.journal_ops = 0;
        self.pending.clear();
        {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::swap(&mut self.pending, &mut q.ops);
            // Recheck even after a successful rename: overflow/clear may have
            // raced the filesystem call. No append until a fresh snapshot.
            q.needs_full_checkpoint = q.overflow_epoch != epoch;
        }
        self.pending.retain(|op| op.seq > checkpoint.marks[op.shard_idx]);
    }
}

fn retryable_rename(err: &io::Error) -> bool {
    matches!(err.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy)
        || matches!(err.raw_os_error(), Some(32 | 33))
}

fn snapshot_shard(lock: &RwLock<RegistryShard>, entries: &mut Vec<Entry>) -> io::Result<u64> {
    entries.clear();
    let shard = lock.read().unwrap_or_else(|e| e.into_inner());
    let count = shard.prev.entry_count.checked_add(shard.active.entry_count)
        .ok_or_else(|| unsupported("shard count"))?;
    entries.try_reserve(count).map_err(|_| io::ErrorKind::OutOfMemory)?;
    for (generation, table) in [(0, &shard.prev), (1, &shard.active)] {
        for (&key, bucket) in &table.map {
            let mut push = |uid, vanilla| entries.push(Entry { generation, uid, key, vanilla });
            match bucket {
                KeyBucket::Single { uid, vanilla } => push(*uid, *vanilla),
                KeyBucket::Multi(items) => {
                    for &(uid, vanilla) in items {
                        push(uid, vanilla);
                    }
                }
            }
        }
    }
    Ok(shard.seq)
}
