//! Atomic local binary disk cache for extracted FM27 3D assets with checksum validation.

use super::extract::REQUIRED_BUNDLES;
use super::types::{
    CharacterModel3d, Fm27Assets3d, PartKind, SkinnedSubMesh, StaticMesh3d, TextureRgba8,
};
use anyhow::{Context, Result, bail, ensure};
use bytemuck::{Pod, cast_slice};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::UNIX_EPOCH;

const CACHE_MAGIC: &[u8; 8] = b"FM273D01";
const HEADER_LEN: usize = 24;
const MAX_CACHE_BYTES: u64 = 256 << 20;
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
static SAVE_LOCK: Mutex<()> = Mutex::new(());

/// Metadata fingerprint for one source Unity bundle used to invalidate stale caches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleStamp {
    pub name: String,
    pub size: u64,
    pub mtime_secs: u64,
    pub mtime_nanos: u32,
}

/// Resolves the platform's per-user 3D cache, falling back to the temporary directory.
pub fn default_cache_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join("Library/Caches"))
        .unwrap_or_else(std::env::temp_dir)
        .join("FM27EngineTuner");
    #[cfg(not(target_os = "macos"))]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("FM27EngineTuner")
        .join("cache");
    base.join("fm27-3d-v1").join("assets.bin")
}

/// Collects deterministic filename/size/mtime stamps for all required FM27 bundles.
pub fn collect_bundle_stamps(aa_dir: &Path) -> Result<Vec<BundleStamp>> {
    let mut stamps = Vec::with_capacity(REQUIRED_BUNDLES.len());
    for &name in &REQUIRED_BUNDLES {
        let path = aa_dir.join(name);
        let meta = fs::metadata(&path)
            .with_context(|| format!("missing FM27 bundle {}", path.display()))?;
        let dur = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .unwrap_or_default();
        stamps.push(BundleStamp {
            name: name.to_owned(),
            size: meta.len(),
            mtime_secs: dur.as_secs(),
            mtime_nanos: dur.subsec_nanos(),
        });
    }
    Ok(stamps)
}

/// Atomically writes `assets` and source bundle stamps into a checksummed binary cache file.
pub fn save_assets_cache(
    cache_path: &Path,
    stamps: &[BundleStamp],
    assets: &Fm27Assets3d,
) -> Result<()> {
    if let Some(parent) = cache_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut payload = Vec::with_capacity(8 * 1024 * 1024);
    write_stamps(&mut payload, stamps);
    write_character(&mut payload, &assets.male);
    write_character(&mut payload, &assets.female);
    write_static_mesh(&mut payload, &assets.ball_mesh);
    write_texture(&mut payload, &assets.ball_texture);
    write_texture(&mut payload, &assets.pitch_grass);

    let checksum = fnv1a_64(&payload);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        "{}.tmp.{}.{seq}",
        cache_path.file_name().and_then(|n| n.to_str()).unwrap_or("assets.bin"),
        std::process::id()
    );
    let tmp_path = cache_path.with_file_name(tmp_name);
    let write_res: Result<()> = (|| {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp_path)?;
        file.write_all(CACHE_MAGIC)?;
        file.write_all(&(payload.len() as u64).to_le_bytes())?;
        file.write_all(&checksum.to_le_bytes())?;
        file.write_all(&payload)?;
        file.flush()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(err) = fs::rename(&tmp_path, cache_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

/// Loads and validates a binary cache file, returning `Ok(None)` on miss, mismatch, or corruption.
pub fn load_assets_cache(
    cache_path: &Path,
    expected_stamps: &[BundleStamp],
) -> Result<Option<Fm27Assets3d>> {
    let Ok(file) = File::open(cache_path) else { return Ok(None); };
    let mut raw = Vec::new();
    if file.take(MAX_CACHE_BYTES + 1).read_to_end(&mut raw).is_err() || (raw.len() as u64) > MAX_CACHE_BYTES {
        return Ok(None);
    }
    Ok(decode_cache_bytes(&raw, expected_stamps).ok().flatten())
}

fn decode_cache_bytes(
    raw: &[u8],
    expected_stamps: &[BundleStamp],
) -> Result<Option<Fm27Assets3d>> {
    ensure!(raw.len() >= HEADER_LEN, "cache header truncated");
    ensure!(&raw[0..8] == CACHE_MAGIC, "cache magic mismatch");
    let payload_len = usize::try_from(u64::from_le_bytes(raw[8..16].try_into()?))
        .ok()
        .filter(|&n| HEADER_LEN.checked_add(n) == Some(raw.len()))
        .context("cache length mismatch")?;
    let stored_hash = u64::from_le_bytes(raw[16..24].try_into()?);
    let payload = &raw[HEADER_LEN..HEADER_LEN + payload_len];
    ensure!(fnv1a_64(payload) == stored_hash, "cache checksum mismatch");

    let mut cur = Reader::new(payload);
    let stamps = read_stamps(&mut cur)?;
    if stamps != expected_stamps {
        return Ok(None);
    }
    let male = read_character(&mut cur)?;
    let female = read_character(&mut cur)?;
    let ball_mesh = read_static_mesh(&mut cur)?;
    let ball_texture = read_texture(&mut cur)?;
    let pitch_grass = read_texture(&mut cur)?;
    ensure!(cur.pos == payload.len(), "trailing bytes in cache payload");
    Ok(Some(Fm27Assets3d {
        male,
        female,
        ball_mesh,
        ball_texture,
        pitch_grass,
    }))
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn write_u32(out: &mut Vec<u8>, v: u32) { out.extend_from_slice(&v.to_le_bytes()); }
fn write_u64(out: &mut Vec<u8>, v: u64) { out.extend_from_slice(&v.to_le_bytes()); }
fn write_str(out: &mut Vec<u8>, s: &str) {
    write_u32(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}
fn write_pod_slice<T: Pod>(out: &mut Vec<u8>, slice: &[T]) {
    write_u32(out, slice.len() as u32);
    out.extend_from_slice(cast_slice(slice));
}

fn write_stamps(out: &mut Vec<u8>, stamps: &[BundleStamp]) {
    write_u32(out, stamps.len() as u32);
    for s in stamps {
        write_str(out, &s.name);
        write_u64(out, s.size);
        write_u64(out, s.mtime_secs);
        write_u32(out, s.mtime_nanos);
    }
}

fn write_texture(out: &mut Vec<u8>, t: &TextureRgba8) {
    write_u32(out, t.width);
    write_u32(out, t.height);
    write_u32(out, t.rgba.len() as u32);
    out.extend_from_slice(&t.rgba);
}

fn write_static_mesh(out: &mut Vec<u8>, m: &StaticMesh3d) {
    write_pod_slice(out, &m.positions);
    write_pod_slice(out, &m.normals);
    write_pod_slice(out, &m.uvs);
    write_pod_slice(out, &m.indices);
}

fn write_skinned_mesh(out: &mut Vec<u8>, m: &SkinnedSubMesh) {
    out.push(part_to_u8(m.part));
    write_pod_slice(out, &m.positions);
    write_pod_slice(out, &m.normals);
    write_pod_slice(out, &m.uvs);
    write_pod_slice(out, &m.joints);
    write_pod_slice(out, &m.weights);
    write_pod_slice(out, &m.indices);
}

fn write_character(out: &mut Vec<u8>, c: &CharacterModel3d) {
    write_u32(out, c.bone_names.len() as u32);
    for name in &c.bone_names {
        write_str(out, name);
    }
    write_pod_slice(out, &c.bone_parents);
    write_pod_slice(out, &c.rest_local_pos);
    write_pod_slice(out, &c.rest_local_rot);
    write_pod_slice(out, &c.rest_local_scale);
    write_pod_slice(out, &c.inverse_bind_matrices);
    write_u32(out, c.head_bone_index as u32);
    write_u32(out, c.parts.len() as u32);
    for p in &c.parts {
        write_skinned_mesh(out, p);
    }
    write_texture(out, &c.kit_ao);
    write_texture(out, &c.kit_normal);
    write_u32(out, c.skins.len() as u32);
    for s in &c.skins {
        write_texture(out, s);
    }
    write_texture(out, &c.boots_ao);
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self { Self { buf, pos: 0 } }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).context("cache read overflow")?;
        ensure!(end <= self.buf.len(), "cache EOF");
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> { Ok(self.take(1)?[0]) }
    fn u32(&mut self) -> Result<u32> { Ok(u32::from_le_bytes(self.take(4)?.try_into()?)) }
    fn u64(&mut self) -> Result<u64> { Ok(u64::from_le_bytes(self.take(8)?.try_into()?)) }
    fn count(&mut self, min_elem: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        ensure!(n <= (self.buf.len() - self.pos) / min_elem, "cache count {n} exceeds payload");
        Ok(n)
    }
    fn string(&mut self) -> Result<String> {
        let n = self.u32()? as usize;
        Ok(String::from_utf8(self.take(n)?.to_vec())?)
    }
    fn pod_vec<T: Pod>(&mut self) -> Result<Vec<T>> {
        let count = self.u32()? as usize;
        let byte_len = count.checked_mul(std::mem::size_of::<T>()).context("pod overflow")?;
        let raw = self.take(byte_len)?;
        let mut out = vec![T::zeroed(); count];
        bytemuck::cast_slice_mut(&mut out).copy_from_slice(raw);
        Ok(out)
    }
}

fn read_stamps(r: &mut Reader<'_>) -> Result<Vec<BundleStamp>> {
    let n = r.count(24)?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(BundleStamp {
            name: r.string()?,
            size: r.u64()?,
            mtime_secs: r.u64()?,
            mtime_nanos: r.u32()?,
        });
    }
    Ok(out)
}

fn read_texture(r: &mut Reader<'_>) -> Result<TextureRgba8> {
    let (width, height, len) = (r.u32()?, r.u32()?, r.u32()? as usize);
    ensure!((width as usize).checked_mul(height as usize).and_then(|p| p.checked_mul(4)) == Some(len), "texture byte length mismatch");
    Ok(TextureRgba8 { width, height, rgba: r.take(len)?.to_vec() })
}

fn read_static_mesh(r: &mut Reader<'_>) -> Result<StaticMesh3d> {
    Ok(StaticMesh3d {
        positions: r.pod_vec()?,
        normals: r.pod_vec()?,
        uvs: r.pod_vec()?,
        indices: r.pod_vec()?,
    })
}

fn read_skinned_mesh(r: &mut Reader<'_>) -> Result<SkinnedSubMesh> {
    Ok(SkinnedSubMesh {
        part: u8_to_part(r.u8()?)?,
        positions: r.pod_vec()?,
        normals: r.pod_vec()?,
        uvs: r.pod_vec()?,
        joints: r.pod_vec()?,
        weights: r.pod_vec()?,
        indices: r.pod_vec()?,
    })
}

fn read_character(r: &mut Reader<'_>) -> Result<CharacterModel3d> {
    let bone_count = r.count(4)?;
    let mut bone_names = Vec::with_capacity(bone_count);
    for _ in 0..bone_count {
        bone_names.push(r.string()?);
    }
    let bone_parents = r.pod_vec()?;
    let rest_local_pos = r.pod_vec()?;
    let rest_local_rot = r.pod_vec()?;
    let rest_local_scale = r.pod_vec()?;
    let inverse_bind_matrices = r.pod_vec()?;
    let head_bone_index = r.u32()? as usize;
    let part_count = r.count(25)?;
    let mut parts = Vec::with_capacity(part_count);
    for _ in 0..part_count {
        parts.push(read_skinned_mesh(r)?);
    }
    let kit_ao = read_texture(r)?;
    let kit_normal = read_texture(r)?;
    let skin_count = r.count(12)?;
    let mut skins = Vec::with_capacity(skin_count);
    for _ in 0..skin_count {
        skins.push(read_texture(r)?);
    }
    let boots_ao = read_texture(r)?;
    Ok(CharacterModel3d {
        bone_names,
        bone_parents,
        rest_local_pos,
        rest_local_rot,
        rest_local_scale,
        inverse_bind_matrices,
        head_bone_index,
        parts,
        kit_ao,
        kit_normal,
        skins,
        boots_ao,
    })
}

fn part_to_u8(p: PartKind) -> u8 {
    match p {
        PartKind::Shirt => 0,
        PartKind::Shorts => 1,
        PartKind::Socks => 2,
        PartKind::Skin => 3,
        PartKind::Eyes => 4,
        PartKind::Boots => 5,
        PartKind::Hair => 6,
    }
}

fn u8_to_part(v: u8) -> Result<PartKind> {
    match v {
        0 => Ok(PartKind::Shirt),
        1 => Ok(PartKind::Shorts),
        2 => Ok(PartKind::Socks),
        3 => Ok(PartKind::Skin),
        4 => Ok(PartKind::Eyes),
        5 => Ok(PartKind::Boots),
        6 => Ok(PartKind::Hair),
        other => bail!("invalid cached PartKind tag {other}"),
    }
}
