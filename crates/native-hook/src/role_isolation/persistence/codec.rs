//! Fixed-width little-endian v1. A format error is repairable only after
//! recognizing the entire schema. I/O errors always propagate unchanged.

use super::*;
use std::io::Read;

const CACHE_VERSION: u32 = 1;
pub(super) const CACHE_HEADER_LEN: usize = 32;
const CHECKPOINT_ENTRY_LEN: usize = 148;
pub(super) const JOURNAL_RECORD_LEN: usize = 160;
const _: () = assert!(ATTR_BLOCK_LEN == 69 && REGISTRY_SHARDS == 16);

const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut value = i as u32;
        let mut bit = 0;
        while bit < 8 {
            value = (value >> 1) ^ if value & 1 == 1 { 0xedb8_8320 } else { 0 };
            bit += 1;
        }
        table[i] = value;
        i += 1;
    }
    table
};

pub(super) struct Crc32(u32);

impl Crc32 {
    pub(super) fn new() -> Self {
        Self(u32::MAX)
    }

    pub(super) fn update(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 >> 8) ^ CRC_TABLE[(self.0 as u8 ^ byte) as usize];
        }
    }

    pub(super) fn finish(self) -> u32 {
        !self.0
    }
}

pub(super) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.update(bytes);
    crc.finish()
}

pub(super) fn header(cap: usize, count: u32, crc: u32) -> [u8; CACHE_HEADER_LEN] {
    let mut h = [0; CACHE_HEADER_LEN];
    h[..8].copy_from_slice(b"FM27OPTC");
    h[8..12].copy_from_slice(&CACHE_VERSION.to_le_bytes());
    h[12..14].copy_from_slice(&(ATTR_BLOCK_LEN as u16).to_le_bytes());
    h[14..16].copy_from_slice(&(REGISTRY_SHARDS as u16).to_le_bytes());
    h[16..20].copy_from_slice(&(cap as u32).to_le_bytes());
    h[20..24].copy_from_slice(&count.to_le_bytes());
    h[24..28].copy_from_slice(&crc.to_le_bytes());
    let checksum = crc32(&h[..28]);
    h[28..].copy_from_slice(&checksum.to_le_bytes());
    h
}

pub(super) fn checkpoint_end(count: u32, cap: usize) -> Option<u64> {
    let max_entries = cap.checked_mul(REGISTRY_SHARDS)?.checked_mul(2)?;
    if count as usize > max_entries || cap == 0 {
        return None;
    }
    let payload = u64::from(count).checked_mul(CHECKPOINT_ENTRY_LEN as u64)?;
    (CACHE_HEADER_LEN as u64).checked_add(payload).filter(|&n| n <= CACHE_MAX_FILE_BYTES)
}

pub(super) struct Entry {
    pub(super) generation: u8,
    pub(super) uid: u32,
    pub(super) key: Key,
    pub(super) vanilla: Block,
}

impl Entry {
    pub(super) fn encode(&self, shard_idx: usize) -> [u8; CHECKPOINT_ENTRY_LEN] {
        let mut b = [0; CHECKPOINT_ENTRY_LEN];
        b[0] = shard_idx as u8;
        b[1] = self.generation;
        b[4..8].copy_from_slice(&self.uid.to_le_bytes());
        b[8..76].copy_from_slice(&self.key);
        b[76..145].copy_from_slice(&self.vanilla);
        b
    }

    fn decode(b: &[u8; CHECKPOINT_ENTRY_LEN]) -> Option<Self> {
        let uid = u32::from_le_bytes(b[4..8].try_into().ok()?);
        let key = b[8..76].try_into().ok()?;
        let vanilla = b[76..145].try_into().ok()?;
        // The fingerprint is remapped and may include signed negatives or >100.
        if b[0] as usize != shard_index(&key) || b[1] > 1 || b[2..4] != [0; 2]
            || uid == u32::MAX || b[145..] != [0; 3] || !is_valid_vanilla_attr_block(&vanilla)
        {
            return None;
        }
        Some(Self { generation: b[1], uid, key, vanilla })
    }
}

// Never use shard.record here: it would rotate full generations. Likewise,
// reject duplicates and a 17th variant *before* GenTable::insert can replace one.
fn load_checkpoint_entry(shard: &mut RegistryShard, e: Entry, cap: usize) -> Option<()> {
    let table = match e.generation {
        0 => &mut shard.prev,
        1 => &mut shard.active,
        _ => return None,
    };
    let next = table.entry_count.checked_add(1)?;
    if next > cap || table.contains(&e.key, e.uid) {
        return None;
    }
    if let Some(KeyBucket::Multi(items)) = table.map.get(&e.key)
        && items.len() >= MAX_UID_VARIANTS_PER_KEY
    {
        return None;
    }
    table.insert(e.key, e.uid, e.vanilla);
    (table.entry_count == next).then_some(())
}

impl JournalOp {
    pub(super) fn encode(&self) -> [u8; JOURNAL_RECORD_LEN] {
        let mut b = [0; JOURNAL_RECORD_LEN];
        b[0] = self.kind as u8;
        b[1] = self.shard_idx as u8;
        b[4..8].copy_from_slice(&self.uid.to_le_bytes());
        b[8..16].copy_from_slice(&self.seq.to_le_bytes());
        b[16..84].copy_from_slice(&self.key);
        b[84..153].copy_from_slice(&self.vanilla);
        let checksum = crc32(&b[..156]);
        b[156..].copy_from_slice(&checksum.to_le_bytes());
        b
    }

    fn decode(b: &[u8; JOURNAL_RECORD_LEN]) -> Option<Self> {
        let uid = u32::from_le_bytes(b[4..8].try_into().ok()?);
        let seq = u64::from_le_bytes(b[8..16].try_into().ok()?);
        let key = b[16..84].try_into().ok()?;
        let vanilla = b[84..153].try_into().ok()?;
        let shard_idx = b[1] as usize;
        if b[156..] != crc32(&b[..156]).to_le_bytes() || b[2..4] != [0; 2]
            || b[153..156] != [0; 3] || uid == u32::MAX || seq == 0 || shard_idx != shard_index(&key)
        {
            return None;
        }
        let kind = match b[0] {
            1 if is_valid_vanilla_attr_block(&vanilla) => Kind::Upsert,
            2 if is_valid_vanilla_attr_block(&vanilla) && key == extract_non_flair_key(&vanilla) => Kind::Ensure,
            3 if vanilla == [0; ATTR_BLOCK_LEN] => Kind::Evict,
            _ => return None,
        };
        Some(Self { kind, shard_idx, uid, seq, key, vanilla })
    }

    fn replay(self, reg: &mut SnapshotRegistry, cap: usize) -> Option<()> {
        let shard = reg.shards.get_mut(self.shard_idx)?.get_mut().ok()?;
        if shard.seq != 0 && shard.seq.checked_add(1)? != self.seq {
            return None;
        }
        match self.kind {
            Kind::Upsert => shard.record(self.key, self.uid, self.vanilla, cap),
            Kind::Ensure => {
                if shard.lookup(&self.key, self.uid).is_none() {
                    shard.record(self.key, self.uid, self.vanilla, cap);
                }
            }
            Kind::Evict => {
                shard.evict(&self.key, self.uid);
            }
        }
        shard.seq = self.seq;
        Some(())
    }
}

pub(super) struct Loaded {
    pub(super) registry: SnapshotRegistry,
    pub(super) repair: bool,
    pub(super) upgrade: bool,
    pub(super) rejected_tail_bytes: u64,
    pub(super) journal_bytes: u64,
    pub(super) journal_ops: u64,
}

impl Loaded {
    pub(super) fn empty(cap: usize, repair: bool) -> Self {
        Self {
            registry: SnapshotRegistry::with_shard_gen_capacity(cap),
            repair,
            upgrade: false,
            rejected_tail_bytes: 0,
            journal_bytes: 0,
            journal_ops: 0,
        }
    }

    fn checkpoint(&mut self, input: &mut impl Read, count: u32, expected: u32) -> io::Result<bool> {
        let mut crc = Crc32::new();
        for _ in 0..count {
            let mut b = [0; CHECKPOINT_ENTRY_LEN];
            input.read_exact(&mut b)?;
            crc.update(&b);
            let Some(entry) = Entry::decode(&b) else { return Ok(false) };
            let Some(lock) = self.registry.shards.get_mut(b[0] as usize) else {
                return Ok(false);
            };
            let shard = lock.get_mut().unwrap_or_else(|e| e.into_inner());
            if load_checkpoint_entry(shard, entry, self.registry.gen_cap).is_none() {
                return Ok(false);
            }
        }
        Ok(crc.finish() == expected)
    }

    fn journal(&mut self, input: &mut impl Read, mut remaining: u64) -> io::Result<()> {
        let cap = self.registry.gen_cap;
        while remaining >= JOURNAL_RECORD_LEN as u64 {
            let mut b = [0; JOURNAL_RECORD_LEN];
            input.read_exact(&mut b)?;
            if JournalOp::decode(&b).and_then(|op| op.replay(&mut self.registry, cap)).is_none() {
                break;
            }
            remaining = remaining.checked_sub(JOURNAL_RECORD_LEN as u64)
                .ok_or_else(|| unsupported("journal length"))?;
            self.journal_ops = self.journal_ops.checked_add(1)
                .ok_or_else(|| unsupported("journal count"))?;
        }
        self.journal_bytes = self.journal_ops.checked_mul(JOURNAL_RECORD_LEN as u64)
            .ok_or_else(|| unsupported("journal bytes"))?;
        self.rejected_tail_bytes = remaining;
        self.repair = remaining != 0;
        Ok(())
    }
}

pub(super) fn load(input: &mut impl Read, len: u64, cap: usize) -> io::Result<Loaded> {
    if !(16..=CACHE_MAX_FILE_BYTES).contains(&len) {
        return Err(unsupported("unknown or oversized cache"));
    }
    let mut h = [0; CACHE_HEADER_LEN];
    input.read_exact(&mut h[..16])?;
    if h[..16] != header(0, 0, 0)[..16] {
        return Err(unsupported("unrecognized cache schema"));
    }
    if len < CACHE_HEADER_LEN as u64 {
        return Ok(Loaded::empty(cap, true));
    }
    input.read_exact(&mut h[16..])?;
    if h[28..] != crc32(&h[..28]).to_le_bytes() {
        return Ok(Loaded::empty(cap, true));
    }
    let file_cap = u32::from_le_bytes(h[16..20].try_into().unwrap()) as usize;
    if file_cap > cap {
        return Err(unsupported("cannot downgrade cache capacity"));
    }
    let count = u32::from_le_bytes(h[20..24].try_into().unwrap());
    let Some(tail) = checkpoint_end(count, file_cap).and_then(|end| len.checked_sub(end)) else {
        return Ok(Loaded::empty(cap, true));
    };
    let mut result = Loaded::empty(file_cap, false);
    let checksum = u32::from_le_bytes(h[24..28].try_into().unwrap());
    if !result.checkpoint(input, count, checksum)? {
        return Ok(Loaded::empty(cap, true));
    }
    result.journal(input, tail)?;
    result.upgrade = file_cap < cap;
    result.registry.gen_cap = cap;
    Ok(result)
}
