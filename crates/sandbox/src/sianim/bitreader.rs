//! Low-level `sianim` LSB bit-stream reader, record walker, and track channel decoder.

use super::types::DecodedTrack;

/// Byte range `[start..end)` of one animation record inside a `.cat` archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatRecord {
    pub start: usize,
    pub end: usize,
}

/// One 9-byte entry from a record's trailing track table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackEntry {
    pub sample_count: u32,
    pub channels_offset: u32,
    pub channel_count: u8,
}

/// Decoded channel payload from a `sianim` track.
#[derive(Debug, Clone, PartialEq)]
pub enum ChannelData {
    Raw(Vec<u8>),
    Uint(Vec<u32>),
    Float { dim: usize, data: Vec<f64> },
}

impl ChannelData {
    /// Returns the unsigned integer channel data if this channel is `Uint`.
    pub fn as_uint(&self) -> Option<&[u32]> {
        match self {
            Self::Uint(v) => Some(v),
            _ => None,
        }
    }

    /// Returns `(dim, data)` if this channel is `Float`.
    pub fn as_float(&self) -> Option<(usize, &[f64])> {
        match self {
            Self::Float { dim, data } => Some((*dim, data)),
            _ => None,
        }
    }
}

/// Core 24 spline slots required for full 86-bone pose evaluation.
pub const DECODED_SPLINE_SLOTS: [usize; 24] = [
    8, 9, 10, 11, 12, 13, 14, 15, 41, 42, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 61, 62,
];

/// Computes the FM27 `sianim` hash (`FNV-1a-32(lowercase) | 0x8000_0000`).
pub fn fnv1a32_hi(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for unit in s.to_lowercase().encode_utf16() {
        h ^= (unit & 0xff) as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h | 0x8000_0000
}

/// Reads `nbits` (up to 32) LSB-first bits from `buf` starting at bit offset `bit_off`.
pub fn read_bits(buf: &[u8], bit_off: usize, nbits: usize) -> u32 {
    if nbits == 0 {
        return 0;
    }
    let mut val: u64 = 0;
    let mut shift: usize = 0;
    let mut remaining = nbits.min(32);
    let mut pos = bit_off;
    while remaining > 0 {
        let byte_idx = pos >> 3;
        let bit_in_byte = pos & 7;
        let take = remaining.min(8 - bit_in_byte);
        let mask = ((1u32 << take) - 1) as u8;
        let byte = buf.get(byte_idx).copied().unwrap_or(0);
        let chunk = ((byte >> bit_in_byte) & mask) as u64;
        val |= chunk << shift;
        pos += take;
        shift += take;
        remaining -= take;
    }
    val as u32
}

/// Walks a `.cat` buffer backward from `end_limit` using 4-byte trailing record sizes.
pub fn parse_cat_records(buf: &[u8], end_limit: usize, reverse: bool) -> Vec<CatRecord> {
    let mut recs = Vec::new();
    let mut cur = end_limit.min(buf.len());
    while cur >= 13 {
        let sz = read_u32_le(buf, cur - 4) as usize;
        if sz < 13 || sz > cur {
            break;
        }
        let start = cur - sz;
        recs.push(CatRecord { start, end: cur });
        cur = start;
    }
    if reverse {
        recs.reverse();
    }
    recs
}

/// Safely borrows the byte slice for a single [`CatRecord`].
pub fn pack_record_slice(buf: &[u8], rec: CatRecord) -> Option<&[u8]> {
    if rec.start <= rec.end {
        buf.get(rec.start..rec.end)
    } else {
        None
    }
}

/// Reads the trailing track table (`end - 5 - 9 * track_count`) of one `.cat` record.
pub fn read_record_track_table(buf: &[u8], start: usize, end: usize) -> Vec<TrackEntry> {
    if end > buf.len() || end < start + 5 {
        return Vec::new();
    }
    let track_count = buf[end - 5] as usize;
    let table_bytes = match track_count.checked_mul(9) {
        Some(n) => n,
        None => return Vec::new(),
    };
    if end < start + 5 + table_bytes {
        return Vec::new();
    }
    let table_off = end - 5 - table_bytes;
    let mut tracks = Vec::with_capacity(track_count);
    for ti in 0..track_count {
        let off = table_off + ti * 9;
        tracks.push(TrackEntry {
            sample_count: read_u32_le(buf, off),
            channels_offset: read_u32_le(buf, off + 4),
            channel_count: buf[off + 8],
        });
    }
    tracks
}

#[derive(Debug, Clone, Copy)]
struct ChannelHeader {
    kind: u8,
    bits: u8,
    fmin: f64,
    fmax: f64,
}

fn read_channel_headers(buf: &[u8], mut p: usize, count: usize) -> Option<(Vec<ChannelHeader>, usize)> {
    let mut chans = Vec::with_capacity(count);
    for _ in 0..count {
        if p + 2 > buf.len() {
            return None;
        }
        let kind = buf[p];
        let bits = buf[p + 1];
        if (5..=7).contains(&kind) {
            if p + 10 > buf.len() {
                return None;
            }
            let fmin = read_f32_le(buf, p + 2) as f64;
            let fmax = read_f32_le(buf, p + 6) as f64;
            p += 10;
            chans.push(ChannelHeader { kind, bits, fmin, fmax });
        } else {
            p += 2;
            chans.push(ChannelHeader { kind, bits, fmin: 0.0, fmax: 0.0 });
        }
    }
    Some((chans, p))
}

/// Decodes all channels (`kind 1..=7`) of a single `sianim` track with strict bounds validation.
pub fn decode_track(buf: &[u8], rec_start: usize, track: &TrackEntry) -> Option<Vec<ChannelData>> {
    const MAX_CHANNEL_ELEMS: usize = 1_048_576;
    if track.sample_count == 0 || track.channel_count == 0 {
        return None;
    }
    let start_p = rec_start.checked_add(track.channels_offset as usize)?;
    let (chans, p_data) = read_channel_headers(buf, start_p, track.channel_count as usize)?;
    let sc = track.sample_count as usize;
    let buf_bits = buf.len().checked_mul(8)?;
    let mut bit_off = p_data.checked_mul(8)?;
    let mut out = Vec::with_capacity(chans.len());

    for ch in chans {
        let bits = ch.bits as usize;
        match ch.kind {
            1 => {
                let nbytes = sc.checked_add(bits.div_ceil(8))?;
                let end_byte = p_data.checked_add(nbytes)?;
                if end_byte > buf.len() {
                    return None;
                }
                let raw_bits = sc.checked_mul(8)?.checked_add(bits)?;
                bit_off = bit_off.checked_add(raw_bits)?;
                if bit_off > buf_bits {
                    return None;
                }
                out.push(ChannelData::Raw(buf[p_data..end_byte].to_vec()));
            }
            2..=4 => {
                if bits > 32 || sc > MAX_CHANNEL_ELEMS {
                    return None;
                }
                let need_bits = sc.checked_mul(bits)?;
                if bit_off.checked_add(need_bits)? > buf_bits {
                    return None;
                }
                let mut arr = Vec::with_capacity(sc);
                for _ in 0..sc {
                    arr.push(read_bits(buf, bit_off, bits));
                    bit_off += bits;
                }
                out.push(ChannelData::Uint(arr));
            }
            5..=7 => {
                if bits > 32 {
                    return None;
                }
                let dim = (ch.kind - 4) as usize;
                let total = sc.checked_mul(dim)?;
                if total > MAX_CHANNEL_ELEMS {
                    return None;
                }
                let need_bits = total.checked_mul(bits)?;
                if bit_off.checked_add(need_bits)? > buf_bits {
                    return None;
                }
                let denom = if bits > 0 { ((1u64 << bits) - 1) as f64 } else { 1.0 };
                let scale = if bits > 0 { (ch.fmax - ch.fmin) / denom } else { 0.0 };
                let mut arr = Vec::with_capacity(total);
                for _ in 0..total {
                    let q = read_bits(buf, bit_off, bits) as f64;
                    bit_off += bits;
                    arr.push(if bits > 0 { ch.fmin + q * scale } else { ch.fmin });
                }
                out.push(ChannelData::Float { dim, data: arr });
            }
            _ => return None,
        }
    }
    Some(out)
}

/// Decodes a spline track `(times, values, tangents)` directly into a [`DecodedTrack`].
pub fn decode_spline_track(
    buf: &[u8],
    rec_start: usize,
    track: &TrackEntry,
    slot: usize,
) -> Option<DecodedTrack> {
    let decoded = decode_track(buf, rec_start, track)?;
    slice_spline_track(slot, &decoded, 0, 0, false)
}

/// Extracts a full or frame-sliced [`DecodedTrack`] from decoded spline channels.
pub fn slice_spline_track(
    slot: usize,
    decoded: &[ChannelData],
    start_frame: u32,
    end_frame: u32,
    is_sliced: bool,
) -> Option<DecodedTrack> {
    if decoded.len() < 3 {
        return None;
    }
    let times = decoded[0].as_uint()?;
    let (dim, vals) = decoded[1].as_float()?;
    let (_, tans) = decoded[2].as_float()?;
    let n = times.len();
    let needed = n.checked_mul(dim)?;
    if n == 0
        || dim == 0
        || vals.len() < needed
        || tans.len() < needed
        || times.iter().any(|&t| i32::try_from(t).is_err())
    {
        return None;
    }
    if !is_sliced {
        return Some(DecodedTrack {
            slot,
            dim,
            times: times.iter().map(|&t| t as i32).collect(),
            values: vals.to_vec(),
            tangents: tans.to_vec(),
        });
    }

    let mut lo = 0usize;
    let mut hi = n - 1;
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if times[mid] <= start_frame {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut end_idx = lo;
    while end_idx < n - 1 && times[end_idx] < end_frame {
        end_idx += 1;
    }

    let count = end_idx - lo + 1;
    let mut out_times = Vec::with_capacity(count);
    let mut out_vals = Vec::with_capacity(count * dim);
    let mut out_tans = Vec::with_capacity(count * dim);
    for i in lo..=end_idx {
        let dt = i64::from(times[i]) - i64::from(start_frame);
        out_times.push(i32::try_from(dt).ok()?);
        let base = i * dim;
        out_vals.extend_from_slice(&vals[base..base + dim]);
        out_tans.extend_from_slice(&tans[base..base + dim]);
    }
    Some(DecodedTrack {
        slot,
        dim,
        times: out_times,
        values: out_vals,
        tangents: out_tans,
    })
}

pub(crate) fn read_u16_le(buf: &[u8], off: usize) -> u16 {
    buf.get(off..off + 2)
        .and_then(|s| s.try_into().ok())
        .map(u16::from_le_bytes)
        .unwrap_or(0)
}

pub(crate) fn read_i16_le(buf: &[u8], off: usize) -> i16 {
    buf.get(off..off + 2)
        .and_then(|s| s.try_into().ok())
        .map(i16::from_le_bytes)
        .unwrap_or(0)
}

pub(crate) fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    buf.get(off..off + 4)
        .and_then(|s| s.try_into().ok())
        .map(u32::from_le_bytes)
        .unwrap_or(0)
}

fn read_f32_le(buf: &[u8], off: usize) -> f32 {
    buf.get(off..off + 4)
        .and_then(|s| s.try_into().ok())
        .map(f32::from_le_bytes)
        .unwrap_or(0.0)
}
