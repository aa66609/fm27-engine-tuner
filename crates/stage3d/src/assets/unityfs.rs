//! Pure-Rust UnityFS v7/v8 bundle reader with safe LZ4 block decompression and lazy block range reads.

use anyhow::{Context, Result, bail, ensure};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAX_META_BYTES: usize = 64 << 20;
const MAX_BLOCK_BYTES: usize = 256 << 20;

/// One compressed or raw storage block inside a UnityFS archive.
#[derive(Debug, Clone, Copy)]
pub struct StorageBlock {
    pub uncompressed_offset: u64,
    pub uncompressed_size: u32,
    pub file_offset: u64,
    pub compressed_size: u32,
    pub compression: u8,
}

/// Directory entry inside a UnityFS archive (`CAB-*` serialized file or `.resS` resource stream).
#[derive(Debug, Clone)]
pub struct BundleNode {
    pub path: String,
    pub offset: u64,
    pub size: u64,
    pub flags: u32,
}

trait BundleIo: Send {
    fn byte_len(&mut self) -> Result<u64>;
    fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<()>;
}

impl BundleIo for File {
    fn byte_len(&mut self) -> Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.seek(SeekFrom::Start(offset))?;
        self.read_exact(buf)?;
        Ok(())
    }
}

/// Random-access UnityFS v7/v8 bundle reader with lazy single-block decompression caching.
pub struct UnityFsBundle {
    source: Box<dyn BundleIo>,
    blocks: Vec<StorageBlock>,
    nodes: Vec<BundleNode>,
    cached_block: Option<(usize, Vec<u8>)>,
}

impl UnityFsBundle {
    /// Opens a UnityFS bundle file read-only and parses its header, block table, and directory.
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)
            .with_context(|| format!("failed to open UnityFS bundle {}", path.display()))?;
        Self::from_source(Box::new(file))
    }

    fn from_source(mut source: Box<dyn BundleIo>) -> Result<Self> {
        let file_len = source.byte_len()?;
        let mut head = vec![0u8; usize::try_from(file_len.min(4096)).unwrap_or(4096)];
        source.read_exact_at(0, &mut head)?;

        let mut pos = 0usize;
        let signature = read_cstr(&head, &mut pos)?;
        ensure!(signature == "UnityFS", "unsupported bundle signature: {signature}");
        let version = read_be_u32(&head, &mut pos)?;
        let _unity_player = read_cstr(&head, &mut pos)?;
        let _unity_revision = read_cstr(&head, &mut pos)?;
        let declared_size = read_be_u64(&head, &mut pos)?;
        let cbs = read_be_u32(&head, &mut pos)? as usize;
        let ubs = read_be_u32(&head, &mut pos)? as usize;
        let flags = read_be_u32(&head, &mut pos)?;
        if version >= 7 {
            pos = align16(pos);
        }

        let need_padding = (flags & 0x200) != 0;
        let (bi_off, data_start) = if (flags & 0x80) != 0 {
            let bi_off = declared_size
                .min(file_len)
                .checked_sub(cbs as u64)
                .context("blocks_info_size exceeds UnityFS file size")?;
            (bi_off, if need_padding { align16(pos) } else { pos } as u64)
        } else {
            let after_bi = pos.checked_add(cbs).context("blocks_info range overflow")?;
            (pos as u64, if need_padding { align16(after_bi) } else { after_bi } as u64)
        };

        ensure!(
            cbs <= MAX_META_BYTES && ubs <= MAX_META_BYTES,
            "blocks_info exceeds cap: cbs={cbs} ubs={ubs}"
        );
        ensure!(
            bi_off.checked_add(cbs as u64).is_some_and(|e| e <= file_len),
            "blocks_info range out of file bounds"
        );
        let mut compressed_bi = vec![0u8; cbs];
        source.read_exact_at(bi_off, &mut compressed_bi)?;
        let bi = decompress_storage_bytes(&compressed_bi, ubs, (flags & 0x3F) as u8)?;
        let (blocks, nodes) = parse_blocks_and_nodes(&bi, data_start)?;
        Ok(Self { source, blocks, nodes, cached_block: None })
    }

    /// Returns the primary serialized `CAB-*` node (`flags & 4 != 0`).
    pub fn find_serialized_node(&self) -> Option<BundleNode> {
        self.nodes
            .iter()
            .find(|n| (n.flags & 4) != 0)
            .or_else(|| self.nodes.iter().find(|n| !n.path.ends_with(".resS")))
            .cloned()
    }

    /// Finds a directory node matching either full path or trailing basename.
    pub fn find_node_by_basename(&self, name: &str) -> Option<BundleNode> {
        let target = basename(name);
        self.nodes
            .iter()
            .find(|n| n.path == name || basename(&n.path) == target)
            .cloned()
    }

    /// Reads a byte sub-range inside a directory node, decompressing only covering blocks.
    pub fn read_node_range(&mut self, node: &BundleNode, rel_offset: u64, len: usize) -> Result<Vec<u8>> {
        let rel_end = rel_offset.checked_add(len as u64).context("node range overflow")?;
        ensure!(rel_end <= node.size, "node range {rel_offset}..{rel_end} exceeds {}", node.size);
        let abs = node.offset.checked_add(rel_offset).context("node offset overflow")?;
        self.read_range(abs, len)
    }

    /// Reads an arbitrary uncompressed byte range lazily across storage blocks.
    pub fn read_range(&mut self, offset: u64, len: usize) -> Result<Vec<u8>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        ensure!(len <= MAX_BLOCK_BYTES, "bundle read length {len} exceeds cap");
        let end = offset.checked_add(len as u64).context("bundle range end overflow")?;
        let mut out = Vec::with_capacity(len);
        let start_idx = self
            .blocks
            .partition_point(|b| b.uncompressed_offset + u64::from(b.uncompressed_size) <= offset);

        let mut cursor = offset;
        for idx in start_idx..self.blocks.len() {
            if cursor >= end {
                break;
            }
            let blk = self.blocks[idx];
            ensure!(blk.uncompressed_offset <= cursor, "gap in UnityFS blocks at {cursor}");
            let block_data = self.load_block(idx)?;
            let ls = (cursor - blk.uncompressed_offset) as usize;
            let le = (end.min(blk.uncompressed_offset + u64::from(blk.uncompressed_size))
                - blk.uncompressed_offset) as usize;
            out.extend_from_slice(&block_data[ls..le]);
            cursor += (le - ls) as u64;
        }
        ensure!(out.len() == len, "short UnityFS read: {} != {len}", out.len());
        Ok(out)
    }

    fn load_block(&mut self, idx: usize) -> Result<&[u8]> {
        if self.cached_block.as_ref().is_none_or(|(ci, _)| *ci != idx) {
            let blk = self.blocks[idx];
            ensure!(
                (blk.compressed_size as usize) <= MAX_BLOCK_BYTES
                    && (blk.uncompressed_size as usize) <= MAX_BLOCK_BYTES,
                "storage block size exceeds cap"
            );
            let mut raw = vec![0u8; blk.compressed_size as usize];
            self.source.read_exact_at(blk.file_offset, &mut raw)?;
            let dec = decompress_storage_bytes(&raw, blk.uncompressed_size as usize, blk.compression)?;
            self.cached_block = Some((idx, dec));
        }
        Ok(&self.cached_block.as_ref().expect("cached block populated").1)
    }
}

/// Pure-Rust safe LZ4 block decompressor matching UnityFS LZ4/LZ4HC storage blocks.
pub fn lz4_decompress_block(src: &[u8], expected_len: usize) -> Result<Vec<u8>> {
    ensure!(expected_len <= MAX_BLOCK_BYTES, "LZ4 expected length {expected_len} exceeds cap");
    let mut out = Vec::with_capacity(expected_len);
    let mut pos = 0usize;
    let len = src.len();

    while pos < len {
        let token = src[pos];
        pos += 1;
        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            loop {
                ensure!(pos < len, "truncated LZ4 literal length");
                let extra = src[pos] as usize;
                pos += 1;
                lit_len = lit_len.checked_add(extra).context("LZ4 literal length overflow")?;
                if extra != 255 {
                    break;
                }
            }
        }
        let lit_end = pos.checked_add(lit_len).context("LZ4 literal end overflow")?;
        ensure!(lit_end <= len, "truncated LZ4 literals");
        ensure!(out.len() + lit_len <= expected_len, "LZ4 literals exceed {expected_len}");
        out.extend_from_slice(&src[pos..lit_end]);
        pos = lit_end;
        if pos >= len {
            break;
        }

        ensure!(pos + 2 <= len, "truncated LZ4 match offset");
        let offset = u16::from_le_bytes([src[pos], src[pos + 1]]) as usize;
        pos += 2;
        ensure!(offset > 0 && offset <= out.len(), "invalid LZ4 offset {offset}");

        let mut match_len = ((token & 0x0F) as usize) + 4;
        if (token & 0x0F) == 15 {
            loop {
                ensure!(pos < len, "truncated LZ4 match length");
                let extra = src[pos] as usize;
                pos += 1;
                match_len = match_len.checked_add(extra).context("LZ4 match length overflow")?;
                if extra != 255 {
                    break;
                }
            }
        }
        ensure!(out.len() + match_len <= expected_len, "LZ4 match exceeds {expected_len}");
        let start = out.len() - offset;
        if offset >= match_len {
            out.extend_from_within(start..start + match_len);
        } else {
            for k in 0..match_len {
                let b = out[start + k];
                out.push(b);
            }
        }
    }
    ensure!(out.len() == expected_len, "LZ4 decoded {} != {expected_len}", out.len());
    Ok(out)
}

fn decompress_storage_bytes(raw: &[u8], expected: usize, comp: u8) -> Result<Vec<u8>> {
    match comp {
        0 => {
            ensure!(raw.len() == expected, "raw block length mismatch: {} != {expected}", raw.len());
            Ok(raw.to_vec())
        }
        2 | 3 => lz4_decompress_block(raw, expected),
        other => bail!("unsupported UnityFS block compression type: {other}"),
    }
}

fn parse_blocks_and_nodes(bi: &[u8], data_start: u64) -> Result<(Vec<StorageBlock>, Vec<BundleNode>)> {
    ensure!(bi.len() >= 24, "blocks_info buffer too short");
    let mut pos = 16usize;
    let block_count = read_be_u32(bi, &mut pos)? as usize;
    ensure!(block_count <= (bi.len() - pos) / 10, "block_count {block_count} exceeds blocks_info");
    let mut blocks = Vec::with_capacity(block_count);
    let (mut uoff, mut foff) = (0u64, data_start);
    for _ in 0..block_count {
        let us = read_be_u32(bi, &mut pos)?;
        let cs = read_be_u32(bi, &mut pos)?;
        let bf = read_be_u16(bi, &mut pos)?;
        blocks.push(StorageBlock {
            uncompressed_offset: uoff,
            uncompressed_size: us,
            file_offset: foff,
            compressed_size: cs,
            compression: (bf & 0x3F) as u8,
        });
        uoff = uoff.checked_add(u64::from(us)).context("block offset overflow")?;
        foff = foff.checked_add(u64::from(cs)).context("file offset overflow")?;
    }

    let node_count = read_be_u32(bi, &mut pos)? as usize;
    ensure!(node_count <= (bi.len() - pos) / 21, "node_count {node_count} exceeds blocks_info");
    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        let offset = read_be_u64(bi, &mut pos)?;
        let size = read_be_u64(bi, &mut pos)?;
        let flags = read_be_u32(bi, &mut pos)?;
        let path = read_cstr(bi, &mut pos)?;
        nodes.push(BundleNode { path, offset, size, flags });
    }
    Ok((blocks, nodes))
}

fn align16(v: usize) -> usize { (v + 15) & !15 }
fn basename(path: &str) -> &str { path.rsplit(['/', '\\']).next().unwrap_or(path) }

fn read_cstr(buf: &[u8], pos: &mut usize) -> Result<String> {
    let start = *pos;
    ensure!(start < buf.len(), "EOF reading C string");
    let rel = buf[start..].iter().position(|&b| b == 0).context("unterminated C string")?;
    *pos = start + rel + 1;
    Ok(String::from_utf8_lossy(&buf[start..start + rel]).into_owned())
}

fn read_be_u16(buf: &[u8], pos: &mut usize) -> Result<u16> {
    ensure!(*pos + 2 <= buf.len(), "EOF reading u16");
    let v = u16::from_be_bytes([buf[*pos], buf[*pos + 1]]);
    *pos += 2;
    Ok(v)
}

fn read_be_u32(buf: &[u8], pos: &mut usize) -> Result<u32> {
    ensure!(*pos + 4 <= buf.len(), "EOF reading u32");
    let v = u32::from_be_bytes([buf[*pos], buf[*pos + 1], buf[*pos + 2], buf[*pos + 3]]);
    *pos += 4;
    Ok(v)
}

fn read_be_u64(buf: &[u8], pos: &mut usize) -> Result<u64> {
    ensure!(*pos + 8 <= buf.len(), "EOF reading u64");
    let b: [u8; 8] = buf[*pos..*pos + 8].try_into()?;
    *pos += 8;
    Ok(u64::from_be_bytes(b))
}

#[cfg(test)]
mod test_support {
    use super::{BundleIo, UnityFsBundle};
    use anyhow::{Context, Result, ensure};

    impl BundleIo for Vec<u8> {
        fn byte_len(&mut self) -> Result<u64> {
            Ok(self.len() as u64)
        }

        fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<()> {
            let start = usize::try_from(offset).context("bundle offset overflow")?;
            let end = start.checked_add(buf.len()).context("bundle range overflow")?;
            ensure!(end <= self.len(), "bundle read out of bounds: {end} > {}", self.len());
            buf.copy_from_slice(&self[start..end]);
            Ok(())
        }
    }

    impl UnityFsBundle {
        /// Parses an in-memory UnityFS bundle buffer for unit tests.
        pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
            Self::from_source(Box::new(bytes))
        }
    }
}
