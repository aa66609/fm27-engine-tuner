//! Pure-Rust BC1 (DXT1) and BC3 (DXT5 / Unity DXT5nm) decoders, vertical flip, and bilinear resize.

use super::types::TextureRgba8;
use anyhow::{Result, bail, ensure};

/// Decodes a Unity `Texture2D` or `Texture2DArray` mip0 payload into top-down `RGBA8`.
pub fn decode_texture_rgba8(
    data: &[u8],
    width: u32,
    height: u32,
    format: i32,
    is_dxt5nm: bool,
) -> Result<TextureRgba8> {
    ensure!(width > 0 && height > 0, "zero texture dimension {width}x{height}");
    ensure!(width <= 16384 && height <= 16384, "texture dimension exceeds cap: {width}x{height}");
    let mut tex = match format {
        10 | 96 => decode_bc1(data, width, height)?,
        12 | 101 => decode_bc3(data, width, height)?,
        4 => {
            let expected = (width as usize) * (height as usize) * 4;
            ensure!(data.len() >= expected, "RGBA32 payload too short");
            TextureRgba8 {
                width,
                height,
                rgba: data[..expected].to_vec(),
            }
        }
        3 => {
            let pixels = (width as usize) * (height as usize);
            ensure!(data.len() >= pixels * 3, "RGB24 payload too short");
            let mut rgba = Vec::with_capacity(pixels * 4);
            for rgb in data[..pixels * 3].chunks_exact(3) {
                rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            TextureRgba8 {
                width,
                height,
                rgba,
            }
        }
        other => bail!("unsupported Unity texture format {other}"),
    };
    flip_vertical_rgba8(&mut tex);
    if is_dxt5nm {
        unpack_dxt5nm_inplace(&mut tex);
    }
    Ok(tex)
}

/// Decodes BC1 (`DXT1`, 8 bytes per 4x4 block) into bottom-up `RGBA8`.
pub fn decode_bc1(data: &[u8], width: u32, height: u32) -> Result<TextureRgba8> {
    let w = width as usize;
    let h = height as usize;
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let needed = bw * bh * 8;
    ensure!(
        data.len() >= needed,
        "BC1 payload too short: {} < {needed} for {width}x{height}",
        data.len()
    );
    let mut rgba = vec![0u8; w * h * 4];
    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * 8;
            let blk = &data[off..off + 8];
            let c0 = u16::from_le_bytes([blk[0], blk[1]]);
            let c1 = u16::from_le_bytes([blk[2], blk[3]]);
            let bits = u32::from_le_bytes([blk[4], blk[5], blk[6], blk[7]]);
            let pal = bc1_palette(c0, c1, true);
            write_color_block(&mut rgba, w, h, bx * 4, by * 4, &pal, bits);
        }
    }
    Ok(TextureRgba8 {
        width,
        height,
        rgba,
    })
}

/// Decodes BC3 (`DXT5`, 16 bytes per 4x4 block) into bottom-up `RGBA8`.
pub fn decode_bc3(data: &[u8], width: u32, height: u32) -> Result<TextureRgba8> {
    let w = width as usize;
    let h = height as usize;
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let needed = bw * bh * 16;
    ensure!(
        data.len() >= needed,
        "BC3 payload too short: {} < {needed} for {width}x{height}",
        data.len()
    );
    let mut rgba = vec![0u8; w * h * 4];
    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * 16;
            let blk = &data[off..off + 16];
            let alphas = bc3_alpha_table(blk[0], blk[1]);
            let abits = u64::from_le_bytes([
                blk[2], blk[3], blk[4], blk[5], blk[6], blk[7], 0, 0,
            ]);
            let c0 = u16::from_le_bytes([blk[8], blk[9]]);
            let c1 = u16::from_le_bytes([blk[10], blk[11]]);
            let cbits = u32::from_le_bytes([blk[12], blk[13], blk[14], blk[15]]);
            let pal = bc1_palette(c0, c1, false);
            for py in 0..4 {
                let y = by * 4 + py;
                if y >= h {
                    break;
                }
                for px in 0..4 {
                    let x = bx * 4 + px;
                    if x >= w {
                        break;
                    }
                    let idx = py * 4 + px;
                    let c = pal[((cbits >> (2 * idx)) & 3) as usize];
                    let a = alphas[((abits >> (3 * idx)) & 7) as usize];
                    let dst = (y * w + x) * 4;
                    rgba[dst] = c[0];
                    rgba[dst + 1] = c[1];
                    rgba[dst + 2] = c[2];
                    rgba[dst + 3] = a;
                }
            }
        }
    }
    Ok(TextureRgba8 {
        width,
        height,
        rgba,
    })
}

/// Flips an `RGBA8` texture vertically in-place (Unity bottom-up -> `wgpu` top-down).
pub fn flip_vertical_rgba8(tex: &mut TextureRgba8) {
    let row_bytes = (tex.width as usize) * 4;
    let h = tex.height as usize;
    for y in 0..(h / 2) {
        let top = y * row_bytes;
        let bot = (h - 1 - y) * row_bytes;
        let (upper, lower) = tex.rgba.split_at_mut(bot);
        upper[top..top + row_bytes].swap_with_slice(&mut lower[..row_bytes]);
    }
}

/// Unpacks Unity `DXT5nm` normal map (`nx = A * 2 - 1`, `ny = G * 2 - 1`, `nz = sqrt(1 - nx^2 - ny^2)`).
pub fn unpack_dxt5nm_inplace(tex: &mut TextureRgba8) {
    for px in tex.rgba.chunks_exact_mut(4) {
        let nx = (f32::from(px[3]) / 255.0) * 2.0 - 1.0;
        let ny = (f32::from(px[1]) / 255.0) * 2.0 - 1.0;
        let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
        px[0] = ((nx * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8;
        px[1] = ((ny * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8;
        px[2] = ((nz * 0.5 + 0.5) * 255.0).clamp(0.0, 255.0) as u8;
        px[3] = 255;
    }
}

/// Clean anti-aliased bilinear downsample/resize for `RGBA8` textures.
pub fn resize_rgba8(src: &TextureRgba8, dst_w: u32, dst_h: u32) -> TextureRgba8 {
    let src_min = (src.width as usize).saturating_mul(src.height as usize).saturating_mul(4);
    if src.width == 0 || src.height == 0 || dst_w == 0 || dst_h == 0 || src.rgba.len() < src_min {
        return TextureRgba8 {
            width: dst_w,
            height: dst_h,
            rgba: vec![0u8; (dst_w as usize) * (dst_h as usize) * 4],
        };
    }
    if src.width == dst_w && src.height == dst_h {
        return src.clone();
    }
    let mut cur = src.clone();
    while cur.width >= dst_w * 2
        && cur.height >= dst_h * 2
        && cur.width.is_multiple_of(2)
        && cur.height.is_multiple_of(2)
    {
        cur = halve_rgba8(&cur);
    }
    if cur.width == dst_w && cur.height == dst_h {
        return cur;
    }
    bilinear_resize_rgba8(&cur, dst_w, dst_h)
}

fn halve_rgba8(src: &TextureRgba8) -> TextureRgba8 {
    let sw = src.width as usize;
    let dw = sw / 2;
    let dh = (src.height as usize) / 2;
    let mut rgba = vec![0u8; dw * dh * 4];
    for dy in 0..dh {
        let sy0 = dy * 2;
        let sy1 = sy0 + 1;
        for dx in 0..dw {
            let sx0 = dx * 2;
            let sx1 = sx0 + 1;
            let i00 = (sy0 * sw + sx0) * 4;
            let i10 = (sy0 * sw + sx1) * 4;
            let i01 = (sy1 * sw + sx0) * 4;
            let i11 = (sy1 * sw + sx1) * 4;
            let o = (dy * dw + dx) * 4;
            for c in 0..4 {
                let sum = u16::from(src.rgba[i00 + c])
                    + u16::from(src.rgba[i10 + c])
                    + u16::from(src.rgba[i01 + c])
                    + u16::from(src.rgba[i11 + c]);
                rgba[o + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    TextureRgba8 {
        width: dw as u32,
        height: dh as u32,
        rgba,
    }
}

fn bilinear_resize_rgba8(src: &TextureRgba8, dst_w: u32, dst_h: u32) -> TextureRgba8 {
    let sw = src.width as usize;
    let sh = src.height as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let mut rgba = vec![0u8; dw * dh * 4];
    let sx_scale = sw as f32 / dw as f32;
    let sy_scale = sh as f32 / dh as f32;

    for dy in 0..dh {
        let fy = ((dy as f32 + 0.5) * sy_scale - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let wy = fy - y0 as f32;
        for dx in 0..dw {
            let fx = ((dx as f32 + 0.5) * sx_scale - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let wx = fx - x0 as f32;

            let i00 = (y0 * sw + x0) * 4;
            let i10 = (y0 * sw + x1) * 4;
            let i01 = (y1 * sw + x0) * 4;
            let i11 = (y1 * sw + x1) * 4;
            let o = (dy * dw + dx) * 4;

            let w00 = (1.0 - wx) * (1.0 - wy);
            let w10 = wx * (1.0 - wy);
            let w01 = (1.0 - wx) * wy;
            let w11 = wx * wy;
            for c in 0..4 {
                let v = f32::from(src.rgba[i00 + c]) * w00
                    + f32::from(src.rgba[i10 + c]) * w10
                    + f32::from(src.rgba[i01 + c]) * w01
                    + f32::from(src.rgba[i11 + c]) * w11;
                rgba[o + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    TextureRgba8 {
        width: dst_w,
        height: dst_h,
        rgba,
    }
}

fn expand_rgb565(c: u16) -> [u8; 3] {
    let r5 = ((c >> 11) & 0x1F) as u8;
    let g6 = ((c >> 5) & 0x3F) as u8;
    let b5 = (c & 0x1F) as u8;
    [
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    ]
}

fn bc1_palette(c0: u16, c1: u16, allow_punchthrough: bool) -> [[u8; 4]; 4] {
    let [r0, g0, b0] = expand_rgb565(c0);
    let [r1, g1, b1] = expand_rgb565(c1);
    let p0 = [r0, g0, b0, 255];
    let p1 = [r1, g1, b1, 255];
    if !allow_punchthrough || c0 > c1 {
        let p2 = [
            ((2 * u16::from(r0) + u16::from(r1) + 1) / 3) as u8,
            ((2 * u16::from(g0) + u16::from(g1) + 1) / 3) as u8,
            ((2 * u16::from(b0) + u16::from(b1) + 1) / 3) as u8,
            255,
        ];
        let p3 = [
            ((u16::from(r0) + 2 * u16::from(r1) + 1) / 3) as u8,
            ((u16::from(g0) + 2 * u16::from(g1) + 1) / 3) as u8,
            ((u16::from(b0) + 2 * u16::from(b1) + 1) / 3) as u8,
            255,
        ];
        [p0, p1, p2, p3]
    } else {
        let p2 = [
            ((u16::from(r0) + u16::from(r1)) / 2) as u8,
            ((u16::from(g0) + u16::from(g1)) / 2) as u8,
            ((u16::from(b0) + u16::from(b1)) / 2) as u8,
            255,
        ];
        [p0, p1, p2, [0, 0, 0, 0]]
    }
}

fn bc3_alpha_table(a0: u8, a1: u8) -> [u8; 8] {
    let mut t = [0u8; 8];
    t[0] = a0;
    t[1] = a1;
    let f0 = u16::from(a0);
    let f1 = u16::from(a1);
    if a0 > a1 {
        t[2] = ((6 * f0 + f1 + 3) / 7) as u8;
        t[3] = ((5 * f0 + 2 * f1 + 3) / 7) as u8;
        t[4] = ((4 * f0 + 3 * f1 + 3) / 7) as u8;
        t[5] = ((3 * f0 + 4 * f1 + 3) / 7) as u8;
        t[6] = ((2 * f0 + 5 * f1 + 3) / 7) as u8;
        t[7] = ((f0 + 6 * f1 + 3) / 7) as u8;
    } else {
        t[2] = ((4 * f0 + f1 + 2) / 5) as u8;
        t[3] = ((3 * f0 + 2 * f1 + 2) / 5) as u8;
        t[4] = ((2 * f0 + 3 * f1 + 2) / 5) as u8;
        t[5] = ((f0 + 4 * f1 + 2) / 5) as u8;
        t[6] = 0;
        t[7] = 255;
    }
    t
}

fn write_color_block(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    pal: &[[u8; 4]; 4],
    bits: u32,
) {
    for py in 0..4 {
        let y = y0 + py;
        if y >= h {
            break;
        }
        for px in 0..4 {
            let x = x0 + px;
            if x >= w {
                break;
            }
            let code = ((bits >> (2 * (py * 4 + px))) & 3) as usize;
            let dst = (y * w + x) * 4;
            rgba[dst..dst + 4].copy_from_slice(&pal[code]);
        }
    }
}
