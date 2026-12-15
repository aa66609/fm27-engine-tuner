//! FM27 character texture, hair mesh, football prop, and pitch grass bundle extraction helpers.

use super::bcn::{decode_texture_rgba8, resize_rgba8};
use super::mesh::decode_unity_mesh;
use super::serialized::SerializedFile;
use super::unity_value::UnityValue;
use super::unityfs::{BundleNode, UnityFsBundle};
use super::types::{PartKind, SkinnedSubMesh, StaticMesh3d, TextureRgba8};
use anyhow::{Context, Result, bail, ensure};
use std::path::Path;

const SKIN_SLICE_PICKS: [usize; 4] = [1, 6, 12, 17];
const BALL_TARGET_RADIUS_M: f32 = 0.1112;

/// Extracts a hair cap mesh and rigidly skins every vertex to `head_bone_index`.
pub fn extract_hair_mesh(
    aa_dir: &Path,
    bundle_name: &str,
    mesh_name: &str,
    head_bone_index: usize,
) -> Result<Option<SkinnedSubMesh>> {
    let path = aa_dir.join(bundle_name);
    if !path.exists() {
        return Ok(None);
    }
    let mut bundle = UnityFsBundle::open(&path)?;
    let cab = bundle.find_serialized_node().context("missing CAB in hair bundle")?;
    let sf = SerializedFile::parse_from_bundle(&mut bundle, &cab)?;
    for obj in &sf.objects {
        if obj.class_id == 43
            && sf.peek_object_name(&mut bundle, &cab, obj)?.as_deref() == Some(mesh_name)
        {
            let v = sf.read_object(&mut bundle, &cab, obj)?;
            let dec = decode_unity_mesh(&v, &mut bundle, false)?;
            let vcount = dec.positions.len();
            return Ok(Some(SkinnedSubMesh {
                part: PartKind::Hair,
                positions: dec.positions,
                normals: dec.normals,
                uvs: dec.uvs,
                joints: vec![[head_bone_index as u16, 0, 0, 0]; vcount],
                weights: vec![[1.0, 0.0, 0.0, 0.0]; vcount],
                indices: dec.indices,
            }));
        }
    }
    Ok(None)
}

/// Extracts `kit_ao`, `kit_normal`, 4 diverse `skins`, and `boots_ao` for one gender bundle.
pub fn extract_character_textures(
    sf: &SerializedFile,
    bundle: &mut UnityFsBundle,
    cab: &BundleNode,
    fallback_kit_ao: Option<&TextureRgba8>,
) -> Result<(TextureRgba8, TextureRgba8, Vec<TextureRgba8>, TextureRgba8)> {
    let (mut kit_ao, mut kit_normal, mut skins, mut boots_ao) = (None, None, Vec::new(), None);
    for obj in &sf.objects {
        if obj.class_id == 28 {
            let Some(name) = sf.peek_object_name(bundle, cab, obj)? else {
                continue;
            };
            if matches!(
                name.as_str(),
                "MaleKit_Neutral_AO" | "FemaleKit_Neutral_AO" | "Kit_Neutral_AO"
            ) {
                let v = sf.read_object(bundle, cab, obj)?;
                kit_ao = Some(resize_rgba8(&decode_tex2d(&v, bundle)?, 512, 512));
            } else if name == "FootBoots_01_AO" {
                let v = sf.read_object(bundle, cab, obj)?;
                boots_ao = Some(resize_rgba8(&decode_tex2d(&v, bundle)?, 256, 256));
            }
        } else if obj.class_id == 187 {
            let Some(name) = sf.peek_object_name(bundle, cab, obj)? else {
                continue;
            };
            if name.contains("KitNormals") {
                let v = sf.read_object(bundle, cab, obj)?;
                let dec = decode_tex2d_array_slice(&v, bundle, 0, true)?;
                kit_normal = Some(resize_rgba8(&dec, 512, 512));
            } else if name.contains("SkinTones") {
                let v = sf.read_object(bundle, cab, obj)?;
                let depth = v.get("m_Depth").and_then(UnityValue::as_u64).unwrap_or(0) as usize;
                for &sl in &SKIN_SLICE_PICKS {
                    if sl < depth {
                        let raw = decode_tex2d_array_slice(&v, bundle, sl, false)?;
                        skins.push(resize_rgba8(&raw, 256, 256));
                    }
                }
            }
        }
    }
    let kit_ao = kit_ao
        .or_else(|| fallback_kit_ao.cloned())
        .context("missing Kit_Neutral_AO texture")?;
    let kit_normal = kit_normal.context("missing KitNormals Texture2DArray")?;
    ensure!(!skins.is_empty(), "missing SkinTones Texture2DArray slices");
    let boots_ao = boots_ao.unwrap_or_else(|| solid_white_rgba8(256, 256));
    Ok((kit_ao, kit_normal, skins, boots_ao))
}

/// Extracts and centers/normalizes the official FM27 football mesh (`0.1112 m`) and `fmfc_bc`.
pub fn extract_ball(aa_dir: &Path, bundle_name: &str) -> Result<(StaticMesh3d, TextureRgba8)> {
    let mut bundle = UnityFsBundle::open(&aa_dir.join(bundle_name))?;
    let cab = bundle.find_serialized_node().context("missing CAB in props bundle")?;
    let sf = SerializedFile::parse_from_bundle(&mut bundle, &cab)?;
    let (mut ball_mesh, mut ball_tex) = (None, None);
    for obj in &sf.objects {
        if obj.class_id == 43
            && sf.peek_object_name(&mut bundle, &cab, obj)?.as_deref() == Some("ball")
        {
            let v = sf.read_object(&mut bundle, &cab, obj)?;
            let mut dec = decode_unity_mesh(&v, &mut bundle, true)?;
            normalize_ball_positions(&mut dec.positions, BALL_TARGET_RADIUS_M);
            ball_mesh = Some(StaticMesh3d {
                positions: dec.positions,
                normals: dec.normals,
                uvs: dec.uvs,
                indices: dec.indices,
            });
        } else if obj.class_id == 28
            && sf.peek_object_name(&mut bundle, &cab, obj)?.as_deref() == Some("fmfc_bc")
        {
            let v = sf.read_object(&mut bundle, &cab, obj)?;
            ball_tex = Some(resize_rgba8(&decode_tex2d(&v, &mut bundle)?, 512, 512));
        }
    }
    Ok((
        ball_mesh.context("missing ball mesh in props bundle")?,
        ball_tex.context("missing fmfc_bc texture in props bundle")?,
    ))
}

/// Lazily extracts only the Ryegrass pitch diffuse texture (`512x512 RGBA8`) from the pitch bundle.
pub fn extract_pitch_grass(aa_dir: &Path, bundle_name: &str) -> Result<TextureRgba8> {
    let mut bundle = UnityFsBundle::open(&aa_dir.join(bundle_name))?;
    let cab = bundle.find_serialized_node().context("missing CAB in pitch bundle")?;
    let sf = SerializedFile::parse_from_bundle(&mut bundle, &cab)?;
    let target = "T_SDM_GEN_Pitch_Grass_Natural_Ryegrass_MID_01_A_Perfect_COL";
    for obj in &sf.objects {
        if obj.class_id == 28
            && sf.peek_object_name(&mut bundle, &cab, obj)?.as_deref() == Some(target)
        {
            let v = sf.read_object(&mut bundle, &cab, obj)?;
            return Ok(resize_rgba8(&decode_tex2d(&v, &mut bundle)?, 512, 512));
        }
    }
    bail!("missing {target} texture in {bundle_name}")
}

fn decode_tex2d(tex: &UnityValue, bundle: &mut UnityFsBundle) -> Result<TextureRgba8> {
    let w = tex.get("m_Width").and_then(UnityValue::as_u64).context("Texture2D m_Width")? as u32;
    let h = tex.get("m_Height").and_then(UnityValue::as_u64).context("Texture2D m_Height")? as u32;
    let fmt = tex
        .get("m_TextureFormat")
        .and_then(UnityValue::as_i64)
        .context("m_TextureFormat")? as i32;
    let mip0_len = mip0_byte_len(w, h, fmt)?;
    let inline = tex.get("image data").and_then(UnityValue::as_bytes).unwrap_or(&[]);
    let owned;
    let payload: &[u8] = if inline.len() >= mip0_len {
        &inline[..mip0_len]
    } else {
        let sd = tex.get("m_StreamData").context("Texture2D missing m_StreamData")?;
        let offset = sd.get("offset").and_then(UnityValue::as_u64).unwrap_or(0);
        let size = sd.get("size").and_then(UnityValue::as_u64).unwrap_or(0) as usize;
        let path = sd.get("path").and_then(UnityValue::as_str).context("m_StreamData path")?;
        let node = bundle
            .find_node_by_basename(path)
            .with_context(|| format!("missing stream {path}"))?;
        ensure!(size >= mip0_len, "Texture2D stream size {size} < mip0 {mip0_len}");
        owned = bundle.read_node_range(&node, offset, mip0_len)?;
        &owned
    };
    decode_texture_rgba8(payload, w, h, fmt, false)
}

pub(super) fn decode_tex2d_array_slice(
    tex: &UnityValue,
    bundle: &mut UnityFsBundle,
    slice_idx: usize,
    is_dxt5nm: bool,
) -> Result<TextureRgba8> {
    let w = tex.get("m_Width").and_then(UnityValue::as_u64).context("Tex2DArr m_Width")? as u32;
    let h = tex.get("m_Height").and_then(UnityValue::as_u64).context("Tex2DArr m_Height")? as u32;
    let depth = tex.get("m_Depth").and_then(UnityValue::as_u64).context("Tex2DArr m_Depth")? as usize;
    let fmt = tex.get("m_Format").and_then(UnityValue::as_i64).context("Tex2DArr m_Format")? as i32;
    ensure!(depth > 0 && slice_idx < depth, "slice {slice_idx} out of depth {depth}");
    let mip0_len = mip0_byte_len(w, h, fmt)?;
    let inline = tex.get("image data").and_then(UnityValue::as_bytes).unwrap_or(&[]);
    let owned;
    let payload: &[u8] = if !inline.is_empty() {
        let stride = inline.len() / depth;
        ensure!(stride >= mip0_len, "inline Tex2DArr slice stride {stride} < mip0 {mip0_len}");
        let start = slice_idx.checked_mul(stride).context("inline slice offset overflow")?;
        let end = start.checked_add(mip0_len).context("inline slice end overflow")?;
        ensure!(end <= inline.len(), "inline Tex2DArr slice out of bounds");
        &inline[start..end]
    } else {
        let sd = tex.get("m_StreamData").context("Tex2DArr missing m_StreamData")?;
        let offset = sd.get("offset").and_then(UnityValue::as_u64).unwrap_or(0);
        let size = sd.get("size").and_then(UnityValue::as_u64).unwrap_or(0) as usize;
        let path = sd.get("path").and_then(UnityValue::as_str).context("m_StreamData path")?;
        let node = bundle
            .find_node_by_basename(path)
            .with_context(|| format!("missing stream {path}"))?;
        let stride = size / depth;
        ensure!(stride >= mip0_len, "Tex2DArr slice stride {stride} < mip0 {mip0_len}");
        let disp = (slice_idx.checked_mul(stride).context("stream slice stride overflow")?) as u64;
        let rel_off = offset.checked_add(disp).context("stream slice offset overflow")?;
        owned = bundle.read_node_range(&node, rel_off, mip0_len)?;
        &owned
    };
    decode_texture_rgba8(payload, w, h, fmt, is_dxt5nm)
}

fn mip0_byte_len(w: u32, h: u32, fmt: i32) -> Result<usize> {
    ensure!(w > 0 && h > 0, "zero texture dimension {w}x{h}");
    let (bw, bh) = ((w as usize).div_ceil(4), (h as usize).div_ceil(4));
    let px = (w as usize).checked_mul(h as usize).context("texture pixel overflow")?;
    let blocks = bw.checked_mul(bh).context("texture block overflow")?;
    match fmt {
        10 | 96 => blocks.checked_mul(8).context("BC1 size overflow"),
        12 | 101 => blocks.checked_mul(16).context("BC3 size overflow"),
        4 => px.checked_mul(4).context("RGBA32 size overflow"),
        3 => px.checked_mul(3).context("RGB24 size overflow"),
        other => bail!("unsupported texture format {other}"),
    }
}

fn normalize_ball_positions(positions: &mut [[f32; 3]], target_radius: f32) {
    if positions.is_empty() {
        return;
    }
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    for p in positions.iter() {
        for a in 0..3 {
            min_p[a] = min_p[a].min(p[a]);
            max_p[a] = max_p[a].max(p[a]);
        }
    }
    let center = [
        0.5 * (min_p[0] + max_p[0]),
        0.5 * (min_p[1] + max_p[1]),
        0.5 * (min_p[2] + max_p[2]),
    ];
    let mut max_r = 0.0f32;
    for p in positions.iter_mut() {
        p[0] -= center[0];
        p[1] -= center[1];
        p[2] -= center[2];
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        if r > max_r {
            max_r = r;
        }
    }
    if max_r > 1e-4 {
        let scale = target_radius / max_r;
        for p in positions.iter_mut() {
            p[0] *= scale;
            p[1] *= scale;
            p[2] *= scale;
        }
    }
}

fn solid_white_rgba8(width: u32, height: u32) -> TextureRgba8 {
    TextureRgba8 {
        width,
        height,
        rgba: vec![255u8; (width as usize) * (height as usize) * 4],
    }
}
