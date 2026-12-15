//! Unity `Mesh` binary vertex/index buffer decoder supporting inline and `.resS` streamed buffers.

use super::unity_value::UnityValue;
use super::unityfs::UnityFsBundle;
use anyhow::{Context, Result, bail, ensure};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Decoded right-handed Unity mesh payload ready for `SkinnedSubMesh` or `StaticMesh3d`.
#[derive(Debug, Clone)]
pub struct DecodedUnityMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub joints: Option<Vec<[u16; 4]>>,
    pub weights: Option<Vec<[f32; 4]>>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone, Copy)]
struct ChannelInfo {
    stream: u8,
    offset: u8,
    format: u8,
    dim: usize,
}

struct VertexLayout {
    channels: Vec<ChannelInfo>,
    strides: BTreeMap<u8, usize>,
    offsets: BTreeMap<u8, usize>,
}

/// Decodes a Unity `Mesh` object (inline or `.resS` streamed) into glTF right-handed coordinates.
pub fn decode_unity_mesh(
    mesh_val: &UnityValue,
    bundle: &mut UnityFsBundle,
    all_submeshes: bool,
) -> Result<DecodedUnityMesh> {
    let vd = mesh_val
        .get("m_VertexData")
        .context("Mesh missing m_VertexData")?;
    let vcount = vd
        .get("m_VertexCount")
        .and_then(UnityValue::as_u64)
        .context("Mesh missing m_VertexCount")? as usize;

    let raw = load_vertex_bytes(mesh_val, vd, bundle)?;
    let layout = parse_vertex_layout(vd, vcount, raw.len())?;

    let pos_raw = read_channel(&raw, vcount, &layout, 0, 0.0f32, decode_component_f32)?
        .context("Mesh missing position channel 0")?;
    let nrm_raw = read_channel(&raw, vcount, &layout, 1, 0.0f32, decode_component_f32)?;
    let uv_raw = read_channel(&raw, vcount, &layout, 4, 0.0f32, decode_component_f32)?;
    let w_raw = read_channel(&raw, vcount, &layout, 12, 0.0f32, decode_component_f32)?;
    let j_raw = read_channel(&raw, vcount, &layout, 13, 0u16, decode_component_u16)?;

    let positions = pos_raw.iter().map(|v| [-v[0], v[1], v[2]]).collect();
    let normals = convert_normals(nrm_raw, vcount);
    let uvs = match uv_raw {
        Some(raw_uvs) => raw_uvs.iter().map(|v| [v[0], 1.0 - v[1]]).collect(),
        None => vec![[0.0, 0.0]; vcount],
    };
    let (joints, weights) = normalize_skin_weights(j_raw, w_raw);
    let indices = decode_indices(mesh_val, all_submeshes)?;

    Ok(DecodedUnityMesh {
        positions,
        normals,
        uvs,
        joints,
        weights,
        indices,
    })
}

fn load_vertex_bytes<'a>(
    mesh_val: &'a UnityValue,
    vd: &'a UnityValue,
    bundle: &mut UnityFsBundle,
) -> Result<Cow<'a, [u8]>> {
    let inline_raw = vd
        .get("m_DataSize")
        .and_then(UnityValue::as_bytes)
        .unwrap_or(&[]);
    if !inline_raw.is_empty() {
        return Ok(Cow::Borrowed(inline_raw));
    }
    let Some(sd) = mesh_val.get("m_StreamData") else {
        bail!("Mesh vertex buffer is empty");
    };
    let size = sd.get("size").and_then(UnityValue::as_u64).unwrap_or(0) as usize;
    ensure!(size > 0, "Mesh has neither inline m_DataSize nor m_StreamData");
    let offset = sd.get("offset").and_then(UnityValue::as_u64).unwrap_or(0);
    let path = sd
        .get("path")
        .and_then(UnityValue::as_str)
        .context("Mesh m_StreamData missing path")?;
    let node = bundle
        .find_node_by_basename(path)
        .with_context(|| format!("missing Mesh stream node {path}"))?;
    Ok(Cow::Owned(bundle.read_node_range(&node, offset, size)?))
}

fn parse_vertex_layout(vd: &UnityValue, vcount: usize, raw_len: usize) -> Result<VertexLayout> {
    let ch_list = vd
        .get("m_Channels")
        .and_then(UnityValue::as_slice)
        .context("Mesh missing m_Channels")?;
    let mut channels = Vec::with_capacity(ch_list.len());
    for item in ch_list {
        let stream = item.get("stream").and_then(UnityValue::as_u64).unwrap_or(0) as u8;
        let offset = item.get("offset").and_then(UnityValue::as_u64).unwrap_or(0) as u8;
        let format = item.get("format").and_then(UnityValue::as_u64).unwrap_or(0) as u8;
        let raw_dim = item.get("dimension").and_then(UnityValue::as_u64).unwrap_or(0) as u8;
        channels.push(ChannelInfo {
            stream,
            offset,
            format,
            dim: usize::from(raw_dim & 0x0F),
        });
    }

    let mut strides: BTreeMap<u8, usize> = BTreeMap::new();
    for ch in &channels {
        if ch.dim > 0 {
            let end = usize::from(ch.offset) + ch.dim * format_byte_size(ch.format)?;
            let entry = strides.entry(ch.stream).or_insert(0);
            if end > *entry {
                *entry = end;
            }
        }
    }

    ensure!(!strides.is_empty() || vcount == 0, "Mesh has vertices without active channels");
    let mut offsets: BTreeMap<u8, usize> = BTreeMap::new();
    let mut cur = 0usize;
    for (&s, &stride) in &strides {
        offsets.insert(s, cur);
        let bytes = stride.checked_mul(vcount).context("vertex stream size overflow")?;
        let end = cur.checked_add(bytes).context("vertex stream offset overflow")?;
        ensure!(end <= raw_len, "vertex stream exceeds buffer: {end} > {raw_len}");
        cur = end;
        let rem = cur % 16;
        if rem != 0 {
            cur = cur.checked_add(16 - rem).context("vertex stream align overflow")?;
        }
    }
    Ok(VertexLayout {
        channels,
        strides,
        offsets,
    })
}

fn convert_normals(nrm_raw: Option<Vec<[f32; 4]>>, vcount: usize) -> Vec<[f32; 3]> {
    match nrm_raw {
        Some(nrms) => nrms
            .iter()
            .map(|v| {
                let n = [-v[0], v[1], v[2]];
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                if len >= 1e-6 {
                    [n[0] / len, n[1] / len, n[2] / len]
                } else {
                    [0.0, 1.0, 0.0]
                }
            })
            .collect(),
        None => vec![[0.0, 1.0, 0.0]; vcount],
    }
}

fn normalize_skin_weights(
    j_raw: Option<Vec<[u16; 4]>>,
    w_raw: Option<Vec<[f32; 4]>>,
) -> (Option<Vec<[u16; 4]>>, Option<Vec<[f32; 4]>>) {
    let (Some(j_vec), Some(w_vec)) = (j_raw, w_raw) else {
        return (None, None);
    };
    let norm_w = w_vec
        .iter()
        .map(|w| {
            let c = [
                w[0].clamp(0.0, 1.0),
                w[1].clamp(0.0, 1.0),
                w[2].clamp(0.0, 1.0),
                w[3].clamp(0.0, 1.0),
            ];
            let sum = c[0] + c[1] + c[2] + c[3];
            if sum < 1e-6 {
                [1.0, 0.0, 0.0, 0.0]
            } else {
                [c[0] / sum, c[1] / sum, c[2] / sum, c[3] / sum]
            }
        })
        .collect();
    (Some(j_vec), Some(norm_w))
}

fn decode_indices(mesh_val: &UnityValue, all_submeshes: bool) -> Result<Vec<u32>> {
    let ib = mesh_val
        .get("m_IndexBuffer")
        .and_then(UnityValue::as_bytes)
        .context("Mesh missing m_IndexBuffer")?;
    let idx_fmt = mesh_val
        .get("m_IndexFormat")
        .and_then(UnityValue::as_i64)
        .unwrap_or(0);
    let elem_sz = if idx_fmt == 0 { 2usize } else { 4usize };
    let all_idx: Vec<u32> = if idx_fmt == 0 {
        ib.chunks_exact(2)
            .map(|c| u32::from(u16::from_le_bytes([c[0], c[1]])))
            .collect()
    } else {
        ib.chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect()
    };

    let mut out = match mesh_val.get("m_SubMeshes").and_then(UnityValue::as_slice) {
        Some(submeshes) if !submeshes.is_empty() => {
            let selected = if all_submeshes { submeshes } else { &submeshes[..1] };
            let mut acc = Vec::new();
            for sm in selected {
                let first =
                    sm.get("firstByte").and_then(UnityValue::as_u64).unwrap_or(0) as usize / elem_sz;
                let count = sm.get("indexCount").and_then(UnityValue::as_u64).unwrap_or(0) as usize;
                let end = first.saturating_add(count).min(all_idx.len());
                if first < end {
                    acc.extend_from_slice(&all_idx[first..end]);
                }
            }
            acc
        }
        _ => all_idx,
    };

    for tri in out.chunks_exact_mut(3) {
        tri.swap(1, 2);
    }
    Ok(out)
}

fn format_byte_size(fmt: u8) -> Result<usize> {
    match fmt {
        0 | 10 | 11 => Ok(4),
        1 | 4 | 5 | 8 | 9 => Ok(2),
        2 | 3 | 6 | 7 => Ok(1),
        other => bail!("unsupported Unity vertex format {other}"),
    }
}

fn read_channel<T: Copy, F>(
    raw: &[u8],
    vcount: usize,
    layout: &VertexLayout,
    ch_idx: usize,
    zero: T,
    decode: F,
) -> Result<Option<Vec<[T; 4]>>>
where
    F: Fn(&[u8], u8) -> Result<T>,
{
    let Some(&ch) = layout.channels.get(ch_idx) else {
        return Ok(None);
    };
    if ch.dim == 0 {
        return Ok(None);
    }
    let bsz = format_byte_size(ch.format)?;
    let stride = layout.strides[&ch.stream];
    let base = layout.offsets[&ch.stream] + usize::from(ch.offset);
    let comps = ch.dim.min(4);
    let mut out = Vec::with_capacity(vcount);
    for v in 0..vcount {
        let mut elem = [zero; 4];
        let vbase = base + v * stride;
        for (d, slot) in elem.iter_mut().enumerate().take(comps) {
            let off = vbase + d * bsz;
            ensure!(off + bsz <= raw.len(), "vertex channel {ch_idx} read out of bounds");
            *slot = decode(&raw[off..off + bsz], ch.format)?;
        }
        out.push(elem);
    }
    Ok(Some(out))
}

fn decode_component_f32(b: &[u8], fmt: u8) -> Result<f32> {
    match fmt {
        0 => Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        1 => Ok(half::f16::from_le_bytes([b[0], b[1]]).to_f32()),
        2 => Ok(f32::from(b[0]) / 255.0),
        3 => Ok((f32::from(b[0] as i8) / 127.0).max(-1.0)),
        4 => Ok(f32::from(u16::from_le_bytes([b[0], b[1]])) / 65535.0),
        5 => Ok((f32::from(i16::from_le_bytes([b[0], b[1]])) / 32767.0).max(-1.0)),
        6 => Ok(f32::from(b[0])),
        7 => Ok(f32::from(b[0] as i8)),
        8 => Ok(f32::from(u16::from_le_bytes([b[0], b[1]]))),
        9 => Ok(f32::from(i16::from_le_bytes([b[0], b[1]]))),
        10 => Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32),
        11 => Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32),
        other => bail!("unsupported float vertex format {other}"),
    }
}

fn decode_component_u16(b: &[u8], fmt: u8) -> Result<u16> {
    match fmt {
        2 | 6 => Ok(u16::from(b[0])),
        4 | 8 => Ok(u16::from_le_bytes([b[0], b[1]])),
        10 => Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u16),
        11 => Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]).max(0) as u16),
        other => bail!("unsupported joint index vertex format {other}"),
    }
}
