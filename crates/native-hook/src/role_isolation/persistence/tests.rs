use super::*;
use codec::*;
use std::io::Cursor;
use std::sync::atomic::AtomicUsize;
use writer::{Fault, Point};

const CAP: usize = 32;
const VANILLA: Block = [12; ATTR_BLOCK_LEN];
const LIVE: Block = [222; ATTR_BLOCK_LEN];

pub(in crate::role_isolation) struct Fixture(PathBuf);

impl Fixture {
    pub(in crate::role_isolation) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "fm27-optc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir.join("FM27EngineTuner.optc_cache.bin"))
    }

    pub(in crate::role_isolation) fn open(&self, cap: usize) -> (SnapshotRegistry, PreparedPersistence) {
        let (reg, mut session) = prepare(&self.0, cap).unwrap();
        session.disabled = || false;
        (reg, session)
    }

    fn seed(&self) -> (SnapshotRegistry, PreparedPersistence) {
        let (reg, mut writer) = self.open(CAP);
        assert!(reg.record(1, &LIVE, &VANILLA));
        writer.flush_once(&reg).unwrap();
        (reg, writer)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(self.0.parent().unwrap()).unwrap();
    }
}

fn op(seq: u64, uid: u32) -> JournalOp {
    let key = extract_non_flair_key(&LIVE);
    JournalOp { kind: Kind::Upsert, shard_idx: shard_index(&key), uid, seq, key, vanilla: VANILLA }
}

fn entry(uid: u32) -> Entry {
    let op = op(1, uid);
    Entry { generation: 1, uid, key: op.key, vanilla: VANILLA }
}

fn image(cap: usize, entries: &[Entry]) -> Vec<u8> {
    let mut data = Vec::new();
    for e in entries {
        data.extend(e.encode(shard_index(&e.key)));
    }
    let header = header(cap, entries.len() as u32, crc32(&data));
    [header.as_slice(), &data].concat()
}

fn decode(data: &[u8]) -> Loaded {
    load(&mut Cursor::new(data), data.len() as u64, CAP).unwrap()
}

fn seal(bytes: &mut [u8]) {
    let at = bytes.len() - 4;
    let crc = crc32(&bytes[..at]);
    bytes[at..].copy_from_slice(&crc.to_le_bytes());
}

#[test]
fn golden_v1_wire_layout() {
    assert_eq!(crc32(b""), 0);
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    let h = header(0x1234, 0x5678, 0x9abc_def0);
    assert_eq!(h.len(), 32);
    assert_eq!(&h[..16], b"FM27OPTC\x01\0\0\0\x45\0\x10\0");
    assert_eq!(&h[16..28], &[0x34, 0x12, 0, 0, 0x78, 0x56, 0, 0, 0xf0, 0xde, 0xbc, 0x9a]);
    assert_eq!(h[28..], crc32(&h[..28]).to_le_bytes());
    let e = entry(0x1234_5678).encode(3);
    assert_eq!(e.len(), 148);
    assert_eq!(e[..8], [3, 1, 0, 0, 0x78, 0x56, 0x34, 0x12]);
    assert_eq!(e[8..76], [222; 68]);
    assert_eq!(e[76..145], VANILLA);
    assert_eq!(e[145..], [0; 3]);
    let r = op(0x0807_0605_0403_0201, 0x1234_5678).encode();
    assert_eq!(r.len(), 160);
    assert_eq!(r[..8], [1, op(1, 1).shard_idx as u8, 0, 0, 0x78, 0x56, 0x34, 0x12]);
    assert_eq!(r[8..16], [1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(r[16..156], e[8..]);
    assert_eq!(r[156..], crc32(&r[..156]).to_le_bytes());
    assert!(!decode(&image(CAP, &[])).repair);
}

#[test]
fn foreign_files_and_oversize_are_never_repaired() {
    let f = Fixture::new();
    let good = image(CAP, &[]);
    let mut bad = vec![good[..15].to_vec(), image(CAP + 1, &[])];
    for i in [0, 8, 12, 14] {
        let mut h = good.clone();
        h[i] ^= 1;
        bad.push(h);
    }
    for bytes in bad {
        fs::write(&f.0, &bytes).unwrap();
        assert!(prepare(&f.0, CAP).is_err());
        assert_eq!(fs::read(&f.0).unwrap(), bytes);
    }
    File::create(&f.0).unwrap().set_len(CACHE_MAX_FILE_BYTES + 1).unwrap();
    assert!(prepare(&f.0, CAP).is_err());
    assert_eq!(fs::metadata(&f.0).unwrap().len(), CACHE_MAX_FILE_BYTES + 1);
    assert!(load(&mut Cursor::new([]), 32, CAP).is_err(), "OS short read is not corruption");
}

#[test]
fn corrupt_recognized_checkpoint_discards_every_generation_and_journal() {
    let good = image(CAP, &[entry(1), entry(2)]);
    for n in 16..good.len() {
        assert!(decode(&good[..n]).repair);
    }
    let mut bad = vec![image(0, &[]), image(CAP, &[entry(1), entry(1)]),
        image(1, &[entry(1), entry(2)]), image(CAP, &(0..17).map(entry).collect::<Vec<_>>()),
        image(CAP, &[entry(u32::MAX)]), header(CAP, u32::MAX, 0).to_vec()];
    for i in [28, 40, 32 + 76] {
        let mut b = good.clone();
        b[i] ^= 1;
        bad.push(b);
    }
    for (i, value) in [(0, 16), (0, good[32] ^ 1), (1, 2), (2, 1), (3, 1), (76, 21),
        (91, 101), (145, 1), (146, 1), (147, 1)] {
        let mut b = good.clone();
        b[32 + 148 + i] = value;
        let crc = crc32(&b[32..]);
        b[24..28].copy_from_slice(&crc.to_le_bytes());
        seal(&mut b[..32]);
        bad.push(b);
    }
    for mut b in bad {
        b.extend(op(1, 3).encode());
        let result = decode(&b);
        assert!(result.repair);
        assert_eq!(result.registry.total_entries(), 0);
    }
}

#[test]
fn journal_stops_at_first_bad_byte_or_semantic_error() {
    let mut prefix = image(CAP, &[]);
    prefix.extend(op(42, 1).encode());
    let good = op(43, 2).encode();
    for n in 1..160 {
        let result = decode(&[&prefix[..], &good[..n]].concat());
        assert_eq!(result.rejected_tail_bytes, n as u64);
        assert_eq!(result.registry.total_entries(), 1);
    }
    let mut wrong_crc = good;
    wrong_crc[159] ^= 1;
    let mut invalid = vec![
        op(0, 2).encode(), op(42, 2).encode(), op(44, 2).encode(),
        op(43, u32::MAX).encode(), wrong_crc,
    ];
    for (i, value) in [(0, 0), (0, 4), (0, 2), (0, 3), (1, 16), (1, good[1] ^ 1),
        (2, 1), (3, 1), (84, 21), (99, 101), (153, 1), (154, 1), (155, 1)] {
        let mut b = good;
        b[i] = value;
        seal(&mut b);
        invalid.push(b);
    }
    for bad in invalid {
        let result = decode(&[&prefix[..], &bad, &good].concat());
        assert_eq!(result.rejected_tail_bytes, 320);
        assert_eq!(result.registry.total_entries(), 1);
        assert_eq!(result.registry.shards[good[1] as usize].read().unwrap().seq, 42);
    }
}

#[test]
fn lazy_creation_lock_race_and_clean_shutdown() {
    let f = Fixture::new();
    let (r1, mut w1) = f.open(CAP);
    let (r2, mut w2) = f.open(CAP);
    r1.clear();
    assert!(!r1.record(4, &VANILLA, &VANILLA));
    w1.flush_once(&r1).unwrap();
    assert_eq!(fs::read_dir(f.0.parent().unwrap()).unwrap().count(), 0);
    r1.record(1, &LIVE, &VANILLA);
    r2.record(2, &LIVE, &VANILLA);
    w1.flush_once(&r1).unwrap();
    assert!(prepare(&f.0, CAP).is_err());
    drop(w1);
    assert!(w2.flush_once(&r2).is_err());
    assert!(w2.queue().closed);
    let (reg, writer) = f.open(CAP);
    assert_eq!(reg.lookup(1, &LIVE), Some(VANILLA));
    assert_eq!(reg.lookup(2, &LIVE), None);
    drop(writer); // install failure before spawn
    reg.record(3, &LIVE, &VANILLA);
    assert!(reg.queue.as_ref().unwrap().upgrade().is_none());
    let (_, mut stopped) = f.open(CAP);
    stopped.disabled = || true;
    stopped.run(&reg);
    drop(f.open(CAP));
}

#[test]
fn first_publication_from_another_process_wins() {
    const CHILD: &str = "FM27_OPTC_LAZY_RACE_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let dir = std::env::current_dir().unwrap();
        assert_eq!(dir.parent().unwrap().canonicalize().unwrap(), std::env::temp_dir().canonicalize().unwrap());
        assert!(dir.file_name().unwrap().to_string_lossy().starts_with("fm27-optc-"));
        let path = dir.join("FM27EngineTuner.optc_cache.bin");
        assert!(!path.exists());
        let (reg, mut writer) = prepare(&path, CAP).unwrap();
        reg.record(2, &LIVE, &VANILLA);
        writer.flush_once(&reg).unwrap();
        return;
    }
    let f = Fixture::new();
    let (reg, mut writer) = f.open(CAP);
    reg.record(1, &LIVE, &VANILLA);
    let current = std::thread::current();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .current_dir(f.0.parent().unwrap())
        .env(CHILD, "1")
        .args(["--exact", current.name().unwrap()])
        .output().unwrap();
    assert!(child.status.success(), "{}", String::from_utf8_lossy(&child.stdout));
    assert!(writer.flush_once(&reg).is_err());
    assert!(writer.queue().closed);
    let (disk, _) = f.open(CAP);
    assert_eq!(disk.lookup(2, &LIVE), Some(VANILLA));
    assert_eq!(disk.lookup(1, &LIVE), None);
}

#[test]
fn uid_fifo_update_replacement_and_normalization_survive_restart() {
    let f = Fixture::new();
    let (reg, mut writer) = f.open(CAP);
    for uid in (1..=16).rev() {
        reg.record(uid, &LIVE, &VANILLA);
    }
    reg.record(16, &LIVE, &[1; 69]);
    writer.flush_once(&reg).unwrap();
    drop(writer);
    let (other, mut writer) = f.open(CAP);
    for r in [&reg, &other] {
        assert_eq!(r.lookup(16, &LIVE), Some([1; 69]));
        r.record(17, &LIVE, &[2; 69]);
        assert_eq!(r.lookup(16, &LIVE), None);
        assert_eq!(r.lookup(0, &LIVE), Some([2; 69]));
        r.record(u32::MAX, &LIVE, &[3; 69]);
        assert_eq!(r.lookup(15, &LIVE), Some([3; 69]));
    }
    writer.flush_once(&other).unwrap();
    drop(writer);
    let (restored, _) = f.open(CAP);
    assert_eq!(restored.total_entries(), 16);
    for uid in 0..=18 {
        assert_eq!(reg.lookup(uid, &LIVE), restored.lookup(uid, &LIVE));
    }
}

#[test]
fn generations_restore_exactly_then_rotate_or_evict_both() {
    let f = Fixture::new();
    let (reg, mut writer) = f.open(3);
    for uid in [1, 2, 0, 1, 0, 3] {
        reg.record(uid, &LIVE, &VANILLA);
    }
    reg.record(0, &LIVE, &[5; 69]);
    reg.record(1, &LIVE, &[6; 69]);
    writer.flush_once(&reg).unwrap();
    drop(writer);
    let (r, w) = f.open(3);
    let idx = op(1, 1).shard_idx;
    {
        let shard = r.shards[idx].read().unwrap();
        assert_eq!((shard.prev.entry_count, shard.active.entry_count, shard.seq), (3, 3, 0));
    }
    assert_eq!(r.lookup(1, &LIVE), Some([6; 69]));
    assert_eq!(r.lookup(2, &LIVE), Some(VANILLA));
    assert_eq!(r.lookup(4, &LIVE), Some([5; 69]));
    drop(w);
    let (rotated, _) = f.open(3);
    for registry in [&reg, &rotated] {
        registry.record(4, &LIVE, &[8; 69]);
        assert_eq!(registry.total_entries(), 4);
        assert_eq!(registry.lookup(2, &LIVE), Some([5; 69]));
    }
    let (r2, mut w) = f.open(3);
    assert_eq!(r2.evict(1, &LIVE), 4);
    assert_eq!(r2.evict(1, &LIVE), 0);
    assert_eq!(w.queue().ops.len(), 1);
    w.flush_once(&r2).unwrap();
    drop(w);
    let (restored, _) = f.open(3);
    assert_eq!(restored.total_entries(), 2);
    assert_eq!(restored.lookup(1, &LIVE), None);
    assert_eq!(restored.lookup(3, &LIVE), Some(VANILLA));
}

#[test]
fn replay_old_capacity_before_upgrade_and_continue_each_shard_at_its_own_seq() {
    let f = Fixture::new();
    let mut bytes = image(1, &[entry(1)]);
    bytes.extend(op(41, 2).encode());
    bytes.extend(op(42, 3).encode());
    fs::write(&f.0, &bytes).unwrap();
    let (r, mut w) = f.open(1);
    assert_eq!(r.lookup(1, &LIVE), None);
    r.record(4, &LIVE, &VANILLA);
    assert_eq!(w.queue().ops[0].seq, 43);
    w.flush_once(&r).unwrap();
    drop(w);
    let (r, mut w) = f.open(CAP);
    assert_eq!(r.total_entries(), 2);
    assert_eq!(r.lookup(2, &LIVE), None);
    assert_eq!(r.gen_cap, CAP);
    assert!(w.queue().needs_full_checkpoint);
    w.flush_once(&r).unwrap();
    assert_eq!(w.journal_ops, 0);
    assert_eq!(w.committed_seq[op(1, 1).shard_idx], 43);
    drop(w);
    let (_, w) = f.open(CAP);
    assert_eq!(w.committed_seq, [0; 16]);
    assert!(!w.queue().needs_full_checkpoint);
}

#[test]
fn each_compaction_limit_is_inclusive_and_independent() {
    let f = Fixture::new();
    let (_, mut w) = f.open(CAP);
    w.file_bytes = COMPACT_FILE_BYTES_THRESHOLD - 1;
    w.journal_bytes = COMPACT_JOURNAL_BYTES_THRESHOLD - 1;
    w.journal_ops = COMPACT_JOURNAL_OPS_THRESHOLD - 1;
    assert!(!w.threshold_reached());
    w.file_bytes += 1;
    assert!(w.threshold_reached());
    w.file_bytes -= 1;
    w.journal_bytes += 1;
    assert!(w.threshold_reached());
    w.journal_bytes -= 1;
    w.journal_ops += 1;
    assert!(w.threshold_reached());
}

#[test]
fn clean_threshold_compacts_without_new_mutations() {
    let f = Fixture::new();
    let mut bytes = image(CAP, &[]);
    for seq in 1..=COMPACT_JOURNAL_OPS_THRESHOLD {
        bytes.extend(op(seq, 1).encode());
    }
    fs::write(&f.0, bytes).unwrap();
    let (r, mut w) = f.open(CAP);
    assert!(w.queue().needs_full_checkpoint);
    w.flush_once(&r).unwrap();
    assert_eq!(fs::metadata(&f.0).unwrap().len(), 32 + 148);
    assert_eq!(w.journal_ops, 0);
}

#[test]
fn watermark_pending_precedes_new_queue_and_other_shards_are_independent() {
    let f = Fixture::new();
    let (r, mut w) = f.open(CAP);
    for _ in 1..=50 {
        r.record(1, &LIVE, &VANILLA);
    }
    let i = op(1, 1).shard_idx;
    w.faults.callback = Some(Box::new(move |r, point| {
        if point == Point::Shard(i) {
            for n in 51..=55 {
                r.record(n, &LIVE, &VANILLA);
            }
        }
    }));
    w.flush_once(&r).unwrap();
    assert_eq!(w.committed_seq[i], 50);
    assert_eq!(w.pending.iter().map(|op| op.seq).collect::<Vec<_>>(), [51, 52, 53, 54, 55]);
    let other = (0..=20).map(|n| [n; 69]).find(|a| shard_index(&extract_non_flair_key(a)) != i).unwrap();
    let j = shard_index(&extract_non_flair_key(&other));
    for n in 56..=57 {
        r.record(n, &LIVE, &VANILLA);
        r.record_for_player(n, &other, &VANILLA, true);
    }
    w.flush_once(&r).unwrap();
    assert_eq!((w.committed_seq[i], w.committed_seq[j]), (55, 0));
    w.flush_once(&r).unwrap();
    assert_eq!((w.committed_seq[i], w.committed_seq[j]), (57, 2));
    drop(w);
    let (r, w) = f.open(CAP);
    assert_eq!((w.committed_seq[i], w.committed_seq[j]), (57, 2));
    assert_eq!(r.total_entries(), 10);
}

#[test]
fn competing_producers_preserve_shard_fifo() {
    let f = Fixture::new();
    let (r, mut w) = f.seed();
    std::thread::scope(|scope| {
        for n in 1..=8 {
            let r = &r;
            scope.spawn(move || {
                for _ in 0..500 {
                    r.record(1, &LIVE, &[n; 69]);
                }
            });
        }
    });
    w.flush_once(&r).unwrap();
    drop(w);
    let (disk, w) = f.open(CAP);
    assert_eq!(w.journal_ops, 4000);
    assert_eq!(disk.lookup(1, &LIVE), r.lookup(1, &LIVE));
}

fn overflow(r: &SnapshotRegistry) {
    for _ in 0..=PERSIST_QUEUE_CAPACITY {
        r.record(1, &LIVE, &VANILLA);
    }
    r.record(2, &LIVE, &[9; 69]);
}

#[test]
fn dirty_queue_keeps_collecting_and_overflow_or_clear_invalidates_snapshot() {
    for point in [Point::Shard(op(1, 1).shard_idx), Point::Published] {
        for clear in [true, false] {
            let f = Fixture::new();
            let (r, mut w) = f.seed();
            overflow(&r);
            assert_eq!(w.queue().ops.len(), 1);
            assert!(w.queue().needs_full_checkpoint);
            w.faults.callback = Some(Box::new(move |reg, at| {
                if at == point {
                    std::thread::scope(|scope| {
                        scope.spawn(|| {
                            if clear { reg.clear(); } else { overflow(reg); }
                        });
                    });
                }
            }));
            w.flush_once(&r).unwrap();
            assert!(w.queue().needs_full_checkpoint);
            assert_eq!(r.has_entries(), !clear);
            let seq = r.shards[op(1, 1).shard_idx].read().unwrap().seq;
            w.faults.callback = None;
            r.record(3, &LIVE, &VANILLA);
            assert_eq!(w.queue().ops.last().unwrap().seq, seq + 1);
            w.flush_once(&r).unwrap();
            assert_eq!(w.journal_ops, 0);
            drop(w);
            let (disk, _) = f.open(CAP);
            assert_eq!(disk.lookup(1, &LIVE).is_none(), clear);
            assert_eq!(disk.lookup(3, &LIVE), Some(VANILLA));
        }
    }
}

#[test]
fn append_uncertainty_never_retries_the_batch() {
    for fault in [Fault::Partial, Fault::Flush, Fault::Sync] {
        let f = Fixture::new();
        let (r, mut w) = f.seed();
        r.record(2, &LIVE, &VANILLA);
        w.faults.fail = Some(fault);
        assert!(w.flush_once(&r).is_err());
        assert!(w.queue().needs_full_checkpoint);
        assert_eq!(w.journal_ops, 0);
        r.record(3, &LIVE, &VANILLA);
        w.flush_once(&r).unwrap();
        assert_eq!(w.journal_ops, 0);
        assert_eq!(w.file_bytes, 32 + 148 * 3);
        drop(w);
        assert_eq!(f.open(CAP).0.total_entries(), 3);
    }
}

#[test]
fn failed_checkpoint_keeps_previous_file_and_cleans_stale_tmp() {
    let f = Fixture::new();
    let (r, mut w) = f.seed();
    let before = fs::read(&f.0).unwrap();
    let tmp = sidecar(&f.0, ".tmp");
    fs::write(&tmp, b"crash").unwrap();
    r.record(2, &LIVE, &VANILLA);
    let committed = w.committed_seq;
    for fault in [Fault::Write, Fault::Sync, Fault::Rename] {
        w.faults.fail = Some(fault);
        assert!(w.compact_once(&r).is_err());
        assert!(w.queue().needs_full_checkpoint);
        assert_eq!(w.committed_seq, committed);
        assert_eq!(fs::read(&f.0).unwrap(), before);
        assert!(!tmp.exists());
    }
    w.faults.fail = Some(Fault::TransientRename);
    w.flush_once(&r).unwrap();
    assert_eq!(w.journal_ops, 0);
    assert!(!w.queue().needs_full_checkpoint);
    drop(w);
    assert_eq!(f.open(CAP).0.total_entries(), 2);
}

#[test]
fn invalid_pending_sequence_or_oversized_append_checkpoints_without_append() {
    for gap in [true, false] {
        let f = Fixture::new();
        let (r, mut w) = f.seed();
        r.record(2, &LIVE, &VANILLA);
        if gap {
            w.queue().ops[0].seq += 1;
        } else {
            w.file_bytes = CACHE_MAX_FILE_BYTES - 159;
            w.pending.push(op(2, 2));
            assert!(w.prepare_batch().is_none());
        }
        w.flush_once(&r).unwrap();
        assert_eq!(w.journal_ops, 0);
        assert_eq!(w.file_bytes, 32 + 148 * 2);
    }
}

#[test]
fn external_replacement_and_counter_exhaustion_stop_without_disabling_hooks() {
    for kind in [io::ErrorKind::StorageFull, io::ErrorKind::ReadOnlyFilesystem] {
        let f = Fixture::new();
        let (r, mut w) = f.seed();
        r.record(2, &LIVE, &VANILLA);
        w.faults.fail = Some(Fault::Io(kind));
        assert!(w.flush_once(&r).is_err());
        assert!(w.queue().closed);
        assert_eq!(r.lookup(2, &LIVE), Some(VANILLA));
    }
    let f = Fixture::new();
    let (r, mut w) = f.seed();
    let replacement = vec![0; 180];
    fs::write(&f.0, &replacement).unwrap();
    r.record(3, &LIVE, &VANILLA);
    assert!(w.flush_once(&r).is_err());
    assert!(w.queue().closed);
    assert_eq!(fs::read(&f.0).unwrap(), replacement);
    drop(w);
    fs::write(&f.0, [image(CAP, &[]), op(u64::MAX, 1).encode().to_vec()].concat()).unwrap();
    let (r, w) = f.open(CAP);
    assert!(r.record(2, &LIVE, &VANILLA));
    assert!(w.queue().closed);
    assert_eq!(r.lookup(2, &LIVE), Some(VANILLA));
}

#[test]
fn unchanged_target_star_only_and_ensure_journal_preserve_builder_baselines() {
    let f = Fixture::new();
    let (r, mut w) = f.seed();
    let mut remapped = VANILLA;
    remapped[22] = (-35i8) as u8;
    remapped[67] = 122;
    let mut star = VANILLA;
    star[ATTR_IDX_FLAIR] = 99;
    assert!(r.record(11, &star, &VANILLA));
    assert!(!r.ensure_for_player(11, &star));
    assert!(r.record_for_player(12, &VANILLA, &VANILLA, true));
    assert!(r.ensure_for_player(13, &VANILLA));
    assert!(!r.ensure_for_player(13, &VANILLA));
    assert!(!r.ensure_for_player(14, &LIVE));
    assert_eq!(w.queue().ops.len(), 3);
    assert_eq!(w.queue().ops[2].kind, Kind::Ensure);
    assert!(r.record(14, &remapped, &VANILLA));
    w.flush_once(&r).unwrap();
    drop((r, w));
    let (r, w) = f.open(CAP);
    assert_eq!(w.journal_ops, 4);
    assert_eq!(r.lookup(14, &remapped), Some(VANILLA));
    for uid in 11..=13 {
        assert_eq!(r.lookup(uid, &star), Some(VANILLA));
    }
}

#[test]
fn hero_slow_then_cached_bench_activation_persists_only_first_raw_writes() {
    use crate::flair_boost::MatchTickSource;
    use crate::match_cache::layout::*;
    use fm27_tuner_core::{HeroConfig, HeroMode, HeroPlayerEntry, HeroPresetKind};

    crate::hero_runtime::isolated_store(|| {
        let _layout = ScopedExtendedLayout::new(ExtendedLayoutVersion::Fm27_2_0);
        let f = Fixture::new();
        let mut w = super::super::init_global_persistence(&f.0).unwrap();
        let mut cfg = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
        let mut game = vec![0u8; 0x15600];
        game[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&78193u32.to_le_bytes());
        game[MATCH_TICK_OFFSET] = 1;
        let mut teams = [vec![0u8; 0x800], vec![0u8; 0x800]];
        let mut players = [vec![0u8; 0x2400], vec![0u8; 0x2400]];
        let mut originals = [[0; ATTR_BLOCK_LEN]; 2];
        for (i, offset) in [MATCH_HOME_TEAM_OFFSET, MATCH_AWAY_TEAM_OFFSET].into_iter().enumerate() {
            let uid = 8001 + i as u32;
            cfg.players.push(HeroPlayerEntry::new(uid, HeroPresetKind::Overload));
            let p = &mut players[i];
            p[MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&uid.to_le_bytes());
            p[MP_GK_POS_OFFSET] = 1;
            p[MP_GK_POS_OFFSET + 9] = 20;
            p[MP_FLAIR_SIGNED_OFFSET] = 40 + i as u8;
            p[MP_CA_OFFSET] = 80;
            p[MP_PA_OFFSET] = 200;
            p[MP_STATUS_OFFSET] = if i == 0 { 1 } else { 2 };
            originals[i].copy_from_slice(&p[MP_GK_POS_OFFSET..MP_GK_POS_OFFSET + ATTR_BLOCK_LEN]);
            let team = &mut teams[i];
            team[TEAM_COUNT_OFFSET] = 1;
            team[TEAM_PLAYERS_OFFSET..TEAM_PLAYERS_OFFSET + 8]
                .copy_from_slice(&(p.as_mut_ptr() as usize).to_ne_bytes());
            game[offset..offset + 8].copy_from_slice(&(team.as_mut_ptr() as usize).to_ne_bytes());
        }
        let cfg = Arc::new(cfg);
        let visit = |game: &mut [u8]| unsafe {
            crate::hook::apply_in_match_post_call(
                game.as_mut_ptr(), MatchTickSource::Pressing, None, Some(&cfg), None,
            );
        };
        visit(&mut game);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET], 98);
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET], 41);
        assert_eq!(w.queue().ops.len(), 1);
        let reg = GLOBAL_REGISTRY.get().unwrap();
        w.flush_once(reg).unwrap();
        players[1][MP_STATUS_OFFSET] = 1;
        game[MATCH_TICK_OFFSET] = 2;
        let hit = unsafe { crate::match_cache::lookup_hero_with(game.as_mut_ptr(), &cfg, |_, c| c.len()) };
        assert!(matches!(hit, HeroLookupResult::Candidates(2)));
        visit(&mut game);
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET], 98);
        assert_eq!(w.queue().ops.len(), 1);
        assert_eq!(w.queue().ops[0].kind, Kind::Ensure);
        w.flush_once(reg).unwrap();
        drop(w);
        let (restored, _) = f.open(SHARD_GEN_CAPACITY);
        for (i, original) in originals.iter().enumerate() {
            let mut replay = *original;
            replay[ATTR_IDX_FLAIR] = 98;
            assert_eq!(restored.lookup(8001 + i as u32, &replay), Some(*original));
        }
    });
}

#[test]
fn corrupt_v1_repairs_and_journal_tail_is_never_appended_to() {
    let f = Fixture::new();
    let mut bytes = image(CAP, &[]);
    fs::write(&f.0, &bytes[..16]).unwrap();
    let (r, mut w) = f.open(CAP);
    assert!(w.queue().needs_full_checkpoint);
    w.flush_once(&r).unwrap();
    drop(w);
    assert_eq!(fs::read(&f.0).unwrap(), bytes);
    bytes.extend(op(99, 1).encode());
    bytes.extend([0; 12]);
    fs::write(&f.0, bytes).unwrap();
    let (r, mut w) = f.open(CAP);
    assert!(w.queue().needs_full_checkpoint);
    r.record(2, &LIVE, &VANILLA);
    assert_eq!(w.queue().ops[0].seq, 100);
    w.flush_once(&r).unwrap();
    assert_eq!(w.journal_ops, 0);
    drop(w);
    assert_eq!(f.open(CAP).0.total_entries(), 2);
}

#[test]
fn disabled_mid_snapshot_aborts_publication_and_releases_lock() {
    static STOP: AtomicBool = AtomicBool::new(false);
    let f = Fixture::new();
    let (reg, mut writer) = f.seed();
    let original = fs::read(&f.0).unwrap();
    reg.clear();
    writer.disabled = || STOP.load(Ordering::Acquire);
    writer.faults.callback = Some(Box::new(|_, point| {
        if point == Point::Shard(3) {
            STOP.store(true, Ordering::Release);
        }
    }));
    writer.run(&reg);
    assert!(STOP.load(Ordering::Acquire));
    assert_eq!(fs::read(&f.0).unwrap(), original);
    assert!(!sidecar(&f.0, ".tmp").exists());
    assert!(reg.queue.as_ref().unwrap().upgrade().is_none());
    drop(f.open(CAP));
}

#[test]
fn lazy_lock_contention_and_epoch_exhaustion_are_terminal() {
    let f = Fixture::new();
    let (r, mut w) = f.open(CAP);
    let lock = CacheFileLock::acquire(&f.0).unwrap();
    r.record(1, &LIVE, &VANILLA);
    assert!(w.flush_once(&r).is_err());
    assert!(w.queue().closed);
    drop(lock);
    assert!(!f.0.exists());
    let (r, w) = f.open(CAP);
    r.record(1, &LIVE, &VANILLA);
    w.queue().overflow_epoch = u64::MAX;
    r.clear();
    assert!(w.queue().closed);
    assert!(!r.has_entries());
}

#[cfg(unix)]
#[test]
fn refuses_symlink_for_cache_lock_or_stale_temp() {
    use std::os::unix::fs::symlink;
    for suffix in ["", ".lock", ".tmp"] {
        let f = Fixture::new();
        let target = sidecar(&f.0, ".other");
        fs::write(&target, b"unrelated").unwrap();
        symlink(&target, sidecar(&f.0, suffix)).unwrap();
        if suffix.is_empty() {
            assert!(prepare(&f.0, CAP).is_err());
        } else {
            let (r, mut w) = f.open(CAP);
            r.record(1, &LIVE, &VANILLA);
            assert!(w.flush_once(&r).is_err());
            assert!(!f.0.exists());
        }
        assert_eq!(fs::read(target).unwrap(), b"unrelated");
    }
}

#[cfg(windows)]
#[test]
fn windows_delete_sharing_blocker_times_out_with_original_intact() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let (r, mut w) = f.seed();
    let original = fs::read(&f.0).unwrap();
    let blocker = OpenOptions::new().read(true).share_mode(0x1 | 0x2).open(&f.0).unwrap();
    r.clear();
    let start = Instant::now();
    assert!(w.flush_once(&r).is_err());
    assert!(start.elapsed() >= Duration::from_millis(500));
    assert_eq!(fs::read(&f.0).unwrap(), original);
    drop(blocker);
    w.flush_once(&r).unwrap();
    assert_eq!(w.file_bytes, 32);
}

#[test]
#[ignore = "separate production-capacity stress gate: 1M entries, 148 MiB checkpoint"]
fn production_capacity_checkpoint() {
    let f = Fixture::new();
    let (r, mut w) = f.open(SHARD_GEN_CAPACITY);
    let mut counts = [0usize; REGISTRY_SHARDS];
    let mut total = 0;
    let mut slowest = Duration::ZERO;
    for id in 1u32.. {
        let mut live = LIVE;
        live[..4].copy_from_slice(&id.to_le_bytes());
        let i = shard_index(&extract_non_flair_key(&live));
        if counts[i] == SHARD_GEN_CAPACITY * 2 {
            continue;
        }
        let start = Instant::now();
        assert!(r.record(id, &live, &VANILLA));
        slowest = slowest.max(start.elapsed());
        counts[i] += 1;
        total += 1;
        if total == 1_048_576 {
            break;
        }
    }
    assert_eq!(r.total_entries(), 1_048_576);
    assert!(w.queue().ops.len() <= PERSIST_QUEUE_CAPACITY);
    let start = Instant::now();
    w.flush_once(&r).unwrap();
    eprintln!("checkpoint={:?} max_record={slowest:?}", start.elapsed());
    assert_eq!(fs::metadata(&f.0).unwrap().len(), 155_189_280);
    drop((w, r));
    let start = Instant::now();
    let (r, w) = f.open(SHARD_GEN_CAPACITY);
    eprintln!("hydration={:?}", start.elapsed());
    assert!(!w.queue().needs_full_checkpoint);
    for shard in &r.shards {
        let s = shard.read().unwrap();
        assert_eq!((s.prev.entry_count, s.active.entry_count), (32_768, 32_768));
    }
}

#[test]
fn retry_schedule_stops_on_ninth_failure() {
    let f = Fixture::new();
    let (r, mut w) = f.seed();
    r.clear();
    for ms in [250, 500, 1000, 2000, 4000, 8000, 16000, 30000, 0] {
        w.faults.fail = Some(Fault::Write);
        assert!(w.flush_once(&r).is_err());
        assert_eq!(w.backoff().as_millis(), ms);
        assert_eq!(w.queue().closed, ms == 0);
    }
}

#[test]
fn global_hydration_clear_and_spawn_failure_are_isolated() {
    crate::hero_runtime::isolated_store(|| {
        let f = Fixture::new();
        drop(f.seed());
        let mut session = super::super::init_global_persistence(&f.0).unwrap();
        assert!(has_vanilla_snapshots());
        let reg = GLOBAL_REGISTRY.get().unwrap();
        assert!(reg.has_entries());
        assert_eq!(lookup_vanilla_snapshot(1, &LIVE), Some(VANILLA));
        SnapshotRegistry::new().clear();
        assert!(has_vanilla_snapshots());
        session.faults.callback = Some(Box::new(|_, point| {
            if point == Point::Shard(0) {
                std::thread::scope(|scope| {
                    scope.spawn(|| {
                        clear_vanilla_snapshots();
                        assert!(!has_vanilla_snapshots());
                        assert!(ensure_vanilla_snapshot_for_player(5, &VANILLA));
                    });
                });
            }
        }));
        assert!(!session.compact_once(reg).unwrap());
        assert!(reg.has_entries() && has_vanilla_snapshots());
        assert_eq!(lookup_vanilla_snapshot(5, &VANILLA), Some(VANILLA));
        session.faults.callback = None;
        clear_vanilla_snapshots();
        assert!(!reg.has_entries() && !has_vanilla_snapshots());
        session.flush_once(reg).unwrap();
        session.faults.fail = Some(Fault::Spawn);
        session.spawn();
        assert!(reg.queue.as_ref().unwrap().upgrade().is_none());
        assert_eq!(f.open(SHARD_GEN_CAPACITY).0.total_entries(), 0);
        assert!(record_vanilla_snapshot(2, &LIVE, &VANILLA));
        assert!(has_vanilla_snapshots());
        assert!(super::super::init_global_persistence(&f.0).is_none());
        assert_eq!(lookup_vanilla_snapshot(2, &LIVE), Some(VANILLA));
        drop(f.open(SHARD_GEN_CAPACITY));
    });
}
