use super::{MAX_EXPORT_NAMES, MAX_NAME_LEN, add, read_u32};
use std::collections::HashSet;

pub(super) const THIN: [u8; 4] = 0xfeed_facfu32.to_le_bytes();
pub(super) const FAT: [u8; 4] = 0xcafe_babeu32.to_be_bytes();
const ARM64: u32 = 0x0100_000c;
const LC_SYMTAB: u32 = 2;
const LC_DYLD_INFO_ONLY: u32 = 0x8000_0022;
const LC_DYLD_EXPORTS_TRIE: u32 = 0x8000_0033;
const MAX_TRIE_NODES: usize = 16_384;
const MAX_TRIE_DEPTH: usize = 64;

fn region(bytes: &[u8], start: usize, size: usize) -> Result<&[u8], String> {
    bytes
        .get(start..add(start, size)?)
        .ok_or_else(|| "truncated Mach-O data".into())
}

fn be32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    read_u32(bytes, offset).map(u32::swap_bytes)
}

/// Fat headers use big endian offsets relative to the file; load commands use slice offsets.
pub(super) fn exports(bytes: &[u8]) -> Result<Vec<String>, String> {
    if !bytes.starts_with(&FAT) {
        return thin_exports(bytes);
    }
    let count = be32(bytes, 4)? as usize;
    if count > 128 {
        return Err("implausible architecture count".into());
    }
    let arches = region(bytes, 8, count * 20)?;
    for prefer_arm in [true, false] {
        for arch in arches.chunks_exact(20) {
            if (be32(arch, 0)? == ARM64) != prefer_arm {
                continue;
            }
            let start = be32(arch, 8)? as usize;
            let size = be32(arch, 12)? as usize;
            if start >= 8 + arches.len()
                && let Ok(slice) = region(bytes, start, size)
                && let Ok(names) = thin_exports(slice)
            {
                return Ok(names);
            }
        }
    }
    Err("no readable 64-bit Mach-O slice".into())
}

fn thin_exports(bytes: &[u8]) -> Result<Vec<String>, String> {
    if !bytes.starts_with(&THIN) {
        return Err("missing 64-bit Mach-O header".into());
    }
    let count = read_u32(bytes, 16)?;
    let mut commands = region(bytes, 32, read_u32(bytes, 20)? as usize)?;
    let mut symtab = None;
    let mut trie = None;
    for _ in 0..count {
        let kind = read_u32(commands, 0)?;
        let size = read_u32(commands, 4)? as usize;
        if size < 8 || size % 8 != 0 {
            return Err("invalid Mach-O load command size".into());
        }
        let cmd = region(commands, 0, size)?;
        commands = &commands[size..];
        match kind {
            LC_SYMTAB => {
                if symtab.replace(cmd).is_some() {
                    return Err("duplicate Mach-O symbol table".into());
                }
            }
            LC_DYLD_EXPORTS_TRIE | LC_DYLD_INFO_ONLY => {
                let field = if kind == LC_DYLD_EXPORTS_TRIE { 8 } else { 40 };
                let start = read_u32(cmd, field)? as usize;
                let len = read_u32(cmd, field + 4)? as usize;
                if len != 0 && (trie.is_none() || kind == LC_DYLD_EXPORTS_TRIE) {
                    trie = Some((start, len));
                }
            }
            _ => {}
        }
    }
    if !commands.is_empty() {
        return Err("inconsistent Mach-O load command count".into());
    }
    let mut names = Vec::new();
    if let Some(cmd) = symtab {
        read_symbols(bytes, cmd, &mut names)?;
    }
    if names.is_empty()
        && let Some((start, len)) = trie
    {
        let mut reader = Trie {
            bytes: region(bytes, start, len)?,
            seen: HashSet::new(),
            names,
        };
        reader.visit(0, 1, &mut Vec::new())?;
        names = reader.names;
    }
    Ok(names)
}

fn c_string(bytes: &[u8]) -> Result<&[u8], String> {
    let len = bytes
        .iter()
        .take(MAX_NAME_LEN + 1)
        .position(|&b| b == 0)
        .ok_or("unterminated or oversized Mach-O name")?;
    Ok(&bytes[..len])
}

fn push_name(names: &mut Vec<String>, bytes: &[u8]) -> Result<(), String> {
    if names.len() >= MAX_EXPORT_NAMES {
        return Err("too many Mach-O export names".into());
    }
    let name = std::str::from_utf8(bytes).map_err(|_| "Mach-O name is not UTF-8")?;
    if name.is_empty() {
        return Err("empty Mach-O export name".into());
    }
    names.push(name.strip_prefix('_').unwrap_or(name).to_owned());
    Ok(())
}

fn read_symbols(bytes: &[u8], cmd: &[u8], names: &mut Vec<String>) -> Result<(), String> {
    let count = read_u32(cmd, 12)? as usize;
    let len = count
        .checked_mul(16)
        .ok_or("Mach-O symbol table overflow")?;
    let entries = region(bytes, read_u32(cmd, 8)? as usize, len)?;
    let strings = region(
        bytes,
        read_u32(cmd, 16)? as usize,
        read_u32(cmd, 20)? as usize,
    )?;
    for entry in entries.chunks_exact(16) {
        let n_type = entry[4];
        if n_type == 0x0f {
            let index = read_u32(entry, 0)? as usize;
            let tail = strings
                .get(index..)
                .ok_or("invalid Mach-O string table index")?;
            push_name(names, c_string(tail)?)?;
        }
    }
    Ok(())
}

fn byte(input: &mut &[u8]) -> Result<u8, String> {
    let (&b, rest) = input.split_first().ok_or("truncated export trie")?;
    *input = rest;
    Ok(b)
}

fn uleb(input: &mut &[u8]) -> Result<usize, String> {
    let mut value = 0usize;
    for shift in (0..usize::BITS).step_by(7) {
        let b = byte(input)?;
        let part = (b & 0x7f) as usize;
        if part > usize::MAX >> shift {
            break;
        }
        value |= part << shift;
        if b & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("overflowing export trie ULEB128".into())
}

struct Trie<'a> {
    bytes: &'a [u8],
    seen: HashSet<usize>,
    names: Vec<String>,
}

impl Trie<'_> {
    /// Node offsets are relative to the trie, not the slice. UTF-8 can span edge boundaries.
    fn visit(&mut self, offset: usize, depth: usize, prefix: &mut Vec<u8>) -> Result<(), String> {
        if depth > MAX_TRIE_DEPTH || self.seen.len() >= MAX_TRIE_NODES || !self.seen.insert(offset)
        {
            return Err("cyclic or oversized export trie".into());
        }
        let mut node = self.bytes.get(offset..).ok_or("invalid export trie node")?;
        let terminal_size = uleb(&mut node)?;
        if terminal_size != 0 {
            node = node
                .get(terminal_size..)
                .ok_or("truncated export trie terminal")?;
            push_name(&mut self.names, prefix)?;
        }
        for _ in 0..byte(&mut node)? {
            let edge = c_string(node)?;
            if prefix.len() + edge.len() > MAX_NAME_LEN {
                return Err("invalid export trie edge".into());
            }
            node = &node[edge.len() + 1..];
            let child = uleb(&mut node)?;
            let old_len = prefix.len();
            prefix.extend_from_slice(edge);
            self.visit(child, depth + 1, prefix)?;
            prefix.truncate(old_len);
        }
        Ok(())
    }
}
