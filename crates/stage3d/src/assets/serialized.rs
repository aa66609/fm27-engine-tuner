//! Pure-Rust Unity `SerializedFile` v22 header, TypeTree parser, and typed cursor reader.

use super::unity_value::{UnityValue, resolve_typetree_string};
use super::unityfs::{BundleNode, UnityFsBundle};
use anyhow::{Context, Result, bail, ensure};

/// Parsed Unity TypeTree node matching Unity's 32-byte `TypeTreeNode` binary layout.
#[derive(Debug, Clone)]
pub struct TypeTreeNode {
    pub level: u8,
    pub type_name: String,
    pub field_name: String,
    pub byte_size: i32,
    pub meta_flag: i32,
    pub children: Vec<usize>,
}

/// One class entry in a `SerializedFile` type table.
#[derive(Debug, Clone)]
pub struct SerializedType {
    pub class_id: i32,
    pub nodes: Vec<TypeTreeNode>,
}

impl SerializedType {
    /// Returns `true` if any TypeTree node in this class has the given field name.
    pub fn has_field(&self, field_name: &str) -> bool {
        self.nodes.iter().any(|n| n.field_name == field_name)
    }

    /// Returns `true` if the first root child is `string m_Name` for fast header peeking.
    pub fn first_field_is_name(&self) -> bool {
        self.nodes
            .first()
            .and_then(|root| root.children.first())
            .and_then(|&idx| self.nodes.get(idx))
            .is_some_and(|n| n.field_name == "m_Name" && n.type_name == "string")
    }
}

/// Directory entry for one serialized Unity object inside a `CAB-*` file.
#[derive(Debug, Clone, Copy)]
pub struct ObjectInfo {
    pub path_id: i64,
    pub data_offset: u64,
    pub byte_size: u32,
    pub type_index: usize,
    pub class_id: i32,
}

/// Parsed Unity `SerializedFile` metadata header, type trees, and object table.
#[derive(Debug, Clone)]
pub struct SerializedFile {
    pub big_endian: bool,
    pub types: Vec<SerializedType>,
    pub objects: Vec<ObjectInfo>,
}

impl SerializedFile {
    /// Lazily parses only the metadata header of a `CAB-*` node from a `UnityFsBundle`.
    pub fn parse_from_bundle(bundle: &mut UnityFsBundle, cab_node: &BundleNode) -> Result<Self> {
        let head = bundle.read_node_range(cab_node, 0, cab_node.size.min(64) as usize)?;
        let header = parse_header(&head)?;
        ensure!(header.data_offset >= header.meta_start as u64, "invalid SerializedFile data_offset");
        let meta_len = usize::try_from(header.data_offset.min(cab_node.size))?;
        let meta = bundle.read_node_range(cab_node, 0, meta_len)?;
        parse_metadata(&meta, header)
    }

    /// Fast-peeks `m_Name` of an object whose first TypeTree field is `string m_Name`.
    pub fn peek_object_name(
        &self,
        bundle: &mut UnityFsBundle,
        cab_node: &BundleNode,
        obj: &ObjectInfo,
    ) -> Result<Option<String>> {
        let Some(ty) = self.types.get(obj.type_index) else {
            return Ok(None);
        };
        if !ty.first_field_is_name() || obj.byte_size < 4 {
            return Ok(None);
        }
        let bytes = bundle.read_node_range(cab_node, obj.data_offset, (obj.byte_size as usize).min(256))?;
        let mut cur = Cursor::new(&bytes, self.big_endian);
        let slen = cur.read_i32()?;
        if slen < 0 || (slen as usize) > bytes.len().saturating_sub(4) {
            return Ok(None);
        }
        let raw = cur.read_bytes(slen as usize)?;
        Ok(Some(String::from_utf8_lossy(raw).into_owned()))
    }

    /// Lazily reads and decodes one serialized object from a `UnityFsBundle`.
    pub fn read_object(
        &self,
        bundle: &mut UnityFsBundle,
        cab_node: &BundleNode,
        obj: &ObjectInfo,
    ) -> Result<UnityValue> {
        let raw = bundle.read_node_range(cab_node, obj.data_offset, obj.byte_size as usize)?;
        self.decode_object_bytes(obj.type_index, &raw)
    }

    /// Decodes raw object bytes using the specified TypeTree index.
    pub fn decode_object_bytes(&self, type_index: usize, obj_bytes: &[u8]) -> Result<UnityValue> {
        let ty = self
            .types
            .get(type_index)
            .with_context(|| format!("invalid type index {type_index}"))?;
        ensure!(!ty.nodes.is_empty(), "type {} (class {}) has empty TypeTree", type_index, ty.class_id);
        let mut cur = Cursor::new(obj_bytes, self.big_endian);
        read_node(&mut cur, &ty.nodes, 0)
    }
}

struct SfHeader {
    version: u32,
    big_endian: bool,
    data_offset: u64,
    meta_start: usize,
}

fn parse_header(data: &[u8]) -> Result<SfHeader> {
    ensure!(data.len() >= 20, "SerializedFile header too short");
    let mut cur = Cursor::new(data, true);
    let _meta_v0 = cur.read_u32()?;
    let _file_v0 = cur.read_u32()?;
    let (version, data_off_v0) = (cur.read_u32()?, cur.read_u32()?);
    let big_endian = cur.read_u8()? != 0;
    cur.skip(3)?;
    let (data_offset, meta_start) = if version >= 22 {
        ensure!(data.len() >= 48, "SerializedFile v22 header too short");
        cur.skip(12)?;
        let data_off = cur.read_u64()?;
        cur.skip(8)?;
        (data_off, cur.pos)
    } else {
        (u64::from(data_off_v0), cur.pos)
    };
    Ok(SfHeader { version, big_endian, data_offset, meta_start })
}

fn parse_metadata(data: &[u8], hdr: SfHeader) -> Result<SerializedFile> {
    ensure!(hdr.meta_start <= data.len(), "SerializedFile metadata truncated");
    let mut cur = Cursor::new(data, hdr.big_endian);
    cur.pos = hdr.meta_start;
    let _unity_version = cur.read_cstr()?;
    let _target_platform = cur.read_i32()?;
    let enable_type_tree = cur.read_u8()? != 0;
    let type_count = usize::try_from(cur.read_i32()?).context("negative type_count")?;
    ensure!(type_count <= (data.len() - cur.pos) / 23, "type_count {type_count} exceeds metadata");

    let mut types = Vec::with_capacity(type_count);
    for _ in 0..type_count {
        let class_id = cur.read_i32()?;
        let _is_stripped = cur.read_u8()?;
        let script_type_index = cur.read_i16()?;
        if class_id == 114 || script_type_index >= 0 {
            cur.skip(16)?;
        }
        cur.skip(16)?;
        let mut nodes = Vec::new();
        if enable_type_tree {
            let node_count = usize::try_from(cur.read_i32()?).context("negative node_count")?;
            let str_buf_len = usize::try_from(cur.read_i32()?).context("negative str_buf_len")?;
            let raw_nodes = cur.read_bytes(node_count.checked_mul(32).context("node_count overflow")?)?;
            let str_buf = cur.read_bytes(str_buf_len)?;
            nodes = parse_type_tree_nodes(raw_nodes, str_buf, node_count, hdr.big_endian)?;
            if hdr.version >= 21 {
                let dep_count = usize::try_from(cur.read_i32()?).context("negative dep_count")?;
                cur.skip(dep_count.checked_mul(4).context("dep_count overflow")?)?;
            }
        }
        types.push(SerializedType { class_id, nodes });
    }

    let object_count = usize::try_from(cur.read_i32()?).context("negative object_count")?;
    ensure!(object_count <= (data.len() - cur.pos) / 20, "object_count {object_count} exceeds metadata");
    let mut objects = Vec::with_capacity(object_count);
    for _ in 0..object_count {
        cur.align4();
        let path_id = cur.read_i64()?;
        let byte_start = if hdr.version >= 22 { cur.read_u64()? } else { u64::from(cur.read_u32()?) };
        let byte_size = cur.read_u32()?;
        let type_index = usize::try_from(cur.read_i32()?).context("negative type_index")?;
        let class_id = types.get(type_index).map_or(-1, |t| t.class_id);
        objects.push(ObjectInfo {
            path_id,
            data_offset: hdr.data_offset.saturating_add(byte_start),
            byte_size,
            type_index,
            class_id,
        });
    }
    Ok(SerializedFile {
        big_endian: hdr.big_endian,
        types,
        objects,
    })
}

fn parse_type_tree_nodes(
    raw_nodes: &[u8],
    str_buf: &[u8],
    node_count: usize,
    big_endian: bool,
) -> Result<Vec<TypeTreeNode>> {
    let mut cur = Cursor::new(raw_nodes, big_endian);
    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        let (_v, level, _tf) = (cur.read_u16()?, cur.read_u8()?, cur.read_u8()?);
        let (type_off, name_off) = (cur.read_u32()?, cur.read_u32()?);
        let (byte_size, _idx, meta_flag) = (cur.read_i32()?, cur.read_i32()?, cur.read_i32()?);
        let _ref_hash = cur.read_u64()?;
        nodes.push(TypeTreeNode {
            level,
            type_name: resolve_typetree_string(str_buf, type_off)?,
            field_name: resolve_typetree_string(str_buf, name_off)?,
            byte_size,
            meta_flag,
            children: Vec::new(),
        });
    }
    let mut stack: Vec<usize> = Vec::new();
    for idx in 0..nodes.len() {
        let level = nodes[idx].level;
        while stack.last().is_some_and(|&top| nodes[top].level >= level) {
            stack.pop();
        }
        if let Some(&parent) = stack.last() {
            nodes[parent].children.push(idx);
        }
        stack.push(idx);
    }
    Ok(nodes)
}

fn read_node(cur: &mut Cursor<'_>, nodes: &[TypeTreeNode], idx: usize) -> Result<UnityValue> {
    let node = &nodes[idx];
    let align = (node.meta_flag & 0x4000) != 0;
    let val = match node.type_name.as_str() {
        "bool" => UnityValue::Bool(cur.read_u8()? != 0),
        "SInt8" | "char" => UnityValue::Int(i64::from(cur.read_u8()? as i8)),
        "UInt8" | "byte" => UnityValue::UInt(u64::from(cur.read_u8()?)),
        "SInt16" | "short" => UnityValue::Int(i64::from(cur.read_i16()?)),
        "UInt16" | "unsigned short" => UnityValue::UInt(u64::from(cur.read_u16()?)),
        "SInt32" | "int" => UnityValue::Int(i64::from(cur.read_i32()?)),
        "UInt32" | "unsigned int" | "Type*" => UnityValue::UInt(u64::from(cur.read_u32()?)),
        "SInt64" | "long long" => UnityValue::Int(cur.read_i64()?),
        "UInt64" | "unsigned long long" | "FileSize" => UnityValue::UInt(cur.read_u64()?),
        "float" => UnityValue::Float(f64::from(cur.read_f32()?)),
        "double" => UnityValue::Float(cur.read_f64()?),
        "string" => {
            let slen = usize::try_from(cur.read_i32()?).context("negative string length")?;
            let raw = cur.read_bytes(slen)?;
            cur.align4();
            UnityValue::String(String::from_utf8_lossy(raw).into_owned())
        }
        "TypelessData" => {
            let slen = usize::try_from(cur.read_i32()?).context("negative TypelessData length")?;
            UnityValue::Bytes(cur.read_bytes(slen)?.to_vec())
        }
        "Array" => read_array_node(cur, nodes, idx)?,
        _ if node.children.len() == 1 && nodes[node.children[0]].type_name == "Array" => {
            read_array_node(cur, nodes, node.children[0])?
        }
        _ if node.children.is_empty() && node.byte_size > 0 => {
            UnityValue::Bytes(cur.read_bytes(node.byte_size as usize)?.to_vec())
        }
        _ => {
            let mut entries = Vec::with_capacity(node.children.len());
            for &child_idx in &node.children {
                let child_val = read_node(cur, nodes, child_idx)?;
                entries.push((nodes[child_idx].field_name.clone(), child_val));
            }
            UnityValue::Map(entries)
        }
    };
    if align {
        cur.align4();
    }
    Ok(val)
}

fn read_array_node(cur: &mut Cursor<'_>, nodes: &[TypeTreeNode], arr_idx: usize) -> Result<UnityValue> {
    let arr_node = &nodes[arr_idx];
    ensure!(arr_node.children.len() >= 2, "malformed Array TypeTree node");
    let count = usize::try_from(cur.read_i32()?).context("negative Array count")?;
    let elem_idx = arr_node.children[1];
    let elem = &nodes[elem_idx];
    let is_byte = matches!(elem.type_name.as_str(), "UInt8" | "SInt8" | "char" | "byte")
        && (elem.meta_flag & 0x4000) == 0;
    let out = if is_byte {
        UnityValue::Bytes(cur.read_bytes(count)?.to_vec())
    } else {
        let mut items = Vec::with_capacity(count.min(65536));
        for _ in 0..count {
            let before = cur.pos;
            items.push(read_node(cur, nodes, elem_idx)?);
            ensure!(cur.pos > before, "zero-byte Array element");
        }
        UnityValue::Array(items)
    };
    if (arr_node.meta_flag & 0x4000) != 0 {
        cur.align4();
    }
    Ok(out)
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
    big_endian: bool,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8], big_endian: bool) -> Self { Self { data, pos: 0, big_endian } }
    fn align4(&mut self) {
        let rem = self.pos & 3;
        if rem != 0 { self.pos = self.pos.saturating_add(4 - rem).min(self.data.len()); }
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        let end = self.pos.checked_add(n).context("cursor skip overflow")?;
        ensure!(end <= self.data.len(), "EOF skipping {n} bytes");
        self.pos = end;
        Ok(())
    }
    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).context("cursor read overflow")?;
        ensure!(end <= self.data.len(), "EOF reading {n} bytes");
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn read_cstr(&mut self) -> Result<String> {
        let start = self.pos;
        ensure!(start < self.data.len(), "EOF reading C string in SerializedFile");
        let Some(rel) = self.data[start..].iter().position(|&b| b == 0) else {
            bail!("unterminated C string in SerializedFile");
        };
        self.pos = start + rel + 1;
        Ok(String::from_utf8_lossy(&self.data[start..start + rel]).into_owned())
    }
    fn read_u8(&mut self) -> Result<u8> { Ok(self.read_bytes(1)?[0]) }
    fn read_u16(&mut self) -> Result<u16> {
        let b: [u8; 2] = self.read_bytes(2)?.try_into()?;
        Ok(if self.big_endian { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    }
    fn read_u32(&mut self) -> Result<u32> {
        let b: [u8; 4] = self.read_bytes(4)?.try_into()?;
        Ok(if self.big_endian { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }
    fn read_u64(&mut self) -> Result<u64> {
        let b: [u8; 8] = self.read_bytes(8)?.try_into()?;
        Ok(if self.big_endian { u64::from_be_bytes(b) } else { u64::from_le_bytes(b) })
    }
    fn read_i16(&mut self) -> Result<i16> { Ok(self.read_u16()? as i16) }
    fn read_i32(&mut self) -> Result<i32> { Ok(self.read_u32()? as i32) }
    fn read_i64(&mut self) -> Result<i64> { Ok(self.read_u64()? as i64) }
    fn read_f32(&mut self) -> Result<f32> { Ok(f32::from_bits(self.read_u32()?)) }
    fn read_f64(&mut self) -> Result<f64> { Ok(f64::from_bits(self.read_u64()?)) }
}

#[cfg(test)]
impl SerializedFile {
    /// Parses a `SerializedFile` from a complete in-memory byte slice.
    pub fn parse_from_bytes(bytes: &[u8]) -> Result<Self> {
        let header = parse_header(bytes)?;
        parse_metadata(bytes, header)
    }

    /// Decodes one serialized object from a full in-memory `CAB-*` slice.
    pub fn read_object_slice(&self, cab_bytes: &[u8], obj: &ObjectInfo) -> Result<UnityValue> {
        let start = usize::try_from(obj.data_offset).context("object offset overflow")?;
        let end = start.checked_add(obj.byte_size as usize).context("object end overflow")?;
        ensure!(end <= cab_bytes.len(), "object range out of bounds");
        self.decode_object_bytes(obj.type_index, &cab_bytes[start..end])
    }
}
