//! Mipmapped RGBA8 texture upload, pitch grass mean luminance, and shirt collar/cuff trim baking.

use super::math::{Mat4, dot3, norm3, sub3};
use crate::assets::{CharacterModel3d, SkinnedSubMesh, TextureRgba8};
use std::collections::HashMap;

/// Uploads an `RGBA8` texture with CPU-generated mipmaps in sRGB or linear format.
pub fn upload_texture_rgba8(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &TextureRgba8,
    srgb: bool,
    label: &str,
) -> wgpu::TextureView {
    let w = tex.width.max(1);
    let h = tex.height.max(1);
    let expected = (w as usize) * (h as usize) * 4;
    let base_rgba = if tex.rgba.len() >= expected {
        tex.rgba[..expected].to_vec()
    } else {
        vec![255u8; expected]
    };
    let mips = build_mip_chain(w, h, base_rgba, srgb);
    let format = if srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let gpu_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: mips.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (mw, mh, data)) in mips.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &gpu_tex,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(mw * 4),
                rows_per_image: Some(*mh),
            },
            wgpu::Extent3d {
                width: *mw,
                height: *mh,
                depth_or_array_layers: 1,
            },
        );
    }
    gpu_tex.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Computes the mean linear luminance of an sRGB `RGBA8` pitch grass texture.
pub fn compute_grass_mean_linear_luma(tex: &TextureRgba8) -> f32 {
    if tex.rgba.len() < 4 {
        return 0.12;
    }
    let to_lin = |v: u8| -> f64 {
        let s = f64::from(v) / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for px in tex.rgba.chunks_exact(4) {
        sum += 0.2126 * to_lin(px[0]) + 0.7152 * to_lin(px[1]) + 0.0722 * to_lin(px[2]);
        count += 1;
    }
    ((sum / count.max(1) as f64) as f32).clamp(0.01, 1.0)
}

/// Creates a repeat-wrap linear/mipmap sampler with `anisotropy` clamping.
pub fn create_repeat_sampler(device: &wgpu::Device, label: &str, anisotropy: u16) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(label),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: anisotropy,
        ..Default::default()
    })
}

fn srgb_u8_to_linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.0;
    if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb_u8(lin: f32) -> u8 {
    let l = lin.clamp(0.0, 1.0);
    let s = if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

pub(crate) fn build_mip_chain(
    mut w: u32,
    mut h: u32,
    mut cur: Vec<u8>,
    srgb: bool,
) -> Vec<(u32, u32, Vec<u8>)> {
    let mut levels = vec![(w, h, cur.clone())];
    while w > 1 || h > 1 {
        let nw = (w / 2).max(1);
        let nh = (h / 2).max(1);
        let mut next = vec![0u8; (nw as usize) * (nh as usize) * 4];
        for y in 0..nh {
            let sy0 = (y * 2).min(h - 1) as usize;
            let sy1 = (y * 2 + 1).min(h - 1) as usize;
            for x in 0..nw {
                let sx0 = (x * 2).min(w - 1) as usize;
                let sx1 = (x * 2 + 1).min(w - 1) as usize;
                let sw = w as usize;
                let dst = ((y as usize) * (nw as usize) + (x as usize)) * 4;
                let idxs = [
                    (sy0 * sw + sx0) * 4,
                    (sy0 * sw + sx1) * 4,
                    (sy1 * sw + sx0) * 4,
                    (sy1 * sw + sx1) * 4,
                ];
                for c in 0..4 {
                    next[dst + c] = if srgb && c < 3 {
                        let lin = 0.25
                            * (srgb_u8_to_linear(cur[idxs[0] + c])
                                + srgb_u8_to_linear(cur[idxs[1] + c])
                                + srgb_u8_to_linear(cur[idxs[2] + c])
                                + srgb_u8_to_linear(cur[idxs[3] + c]));
                        linear_to_srgb_u8(lin)
                    } else {
                        let s = u16::from(cur[idxs[0] + c])
                            + u16::from(cur[idxs[1] + c])
                            + u16::from(cur[idxs[2] + c])
                            + u16::from(cur[idxs[3] + c]);
                        ((s + 2) / 4) as u8
                    };
                }
            }
        }
        levels.push((nw, nh, next.clone()));
        w = nw;
        h = nh;
        cur = next;
    }
    levels
}

/// Computes per-vertex `[collar_mask, cuff_mask]` for a `PartKind::Shirt` mesh in rest pose.
pub fn compute_shirt_trim_masks(
    model: &CharacterModel3d,
    rest_worlds: &[Mat4],
    sub: &SkinnedSubMesh,
) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0f32; 2]; sub.positions.len()];
    let idx_map: HashMap<&str, usize> = model
        .bone_names
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let bone_pos = |name: &str| -> Option<[f32; 3]> {
        let m = rest_worlds.get(*idx_map.get(name)?)?;
        Some([m[3][0], m[3][1], m[3][2]])
    };
    let w_sum = |vi: usize, bones: &[Option<usize>]| -> f32 {
        let (js, ws) = (
            sub.joints.get(vi).copied().unwrap_or([0; 4]),
            sub.weights.get(vi).copied().unwrap_or([0.0; 4]),
        );
        (0..4)
            .filter(|&k| bones.contains(&Some(usize::from(js[k]))))
            .map(|k| ws[k])
            .sum()
    };

    let neck_bones = [
        idx_map.get("Character_Neck").copied(),
        idx_map.get("Character_Neck1").copied(),
        idx_map.get("Character_Spine3").copied(),
    ];
    if let Some(np) = bone_pos("Character_Neck").or_else(|| bone_pos("Character_Spine3")) {
        let top_y = sub
            .positions
            .iter()
            .enumerate()
            .filter(|&(i, p)| w_sum(i, &neck_bones) > 0.20 && (p[0] - np[0]).hypot(p[2] - np[2]) < 0.145)
            .map(|(_, p)| p[1])
            .fold(f32::NEG_INFINITY, f32::max);
        if top_y.is_finite() {
            for (i, p) in sub.positions.iter().enumerate() {
                if w_sum(i, &neck_bones) > 0.20
                    && (p[0] - np[0]).hypot(p[2] - np[2]) < 0.145
                    && p[1] >= top_y - 0.025
                {
                    out[i][0] = 1.0;
                }
            }
        }
    }

    for (arm_n, fa_n) in [
        ("Character_LeftArm", "Character_LeftForeArm"),
        ("Character_RightArm", "Character_RightForeArm"),
    ] {
        let (Some(ap), Some(fp)) = (bone_pos(arm_n), bone_pos(fa_n)) else {
            continue;
        };
        let axis = norm3(sub3(fp, ap));
        let sb = [idx_map.get(arm_n).copied(), idx_map.get(fa_n).copied()];
        let max_t = sub
            .positions
            .iter()
            .enumerate()
            .filter(|&(i, _)| w_sum(i, &sb) > 0.35)
            .map(|(_, &p)| dot3(sub3(p, ap), axis))
            .fold(f32::NEG_INFINITY, f32::max);
        if max_t.is_finite() {
            for (i, &p) in sub.positions.iter().enumerate() {
                if w_sum(i, &sb) > 0.35 && dot3(sub3(p, ap), axis) >= max_t - 0.025 {
                    out[i][1] = 1.0;
                }
            }
        }
    }
    out
}
