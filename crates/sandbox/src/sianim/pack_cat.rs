//! `pack.cat` STAB string table parser, 47-entry `ActionEnum`, and `slot[88]`/`slot[91]` decoders.

use super::types::BallKinematics;
use super::bitreader::{CatRecord, TrackEntry, parse_cat_records, read_i16_le, read_u16_le, read_u32_le};
use anyhow::{Context, Result, bail};

/// Canonical 47 FM27 `ActionEnum` identifiers (`0..=46`).
pub const ACTION_ENUM_NAMES: [&str; 47] = [
    "NONE",
    "KICK",
    "KICK_RABONA",
    "KICK_OVERHEAD",
    "KICK_SKILL_BASIC",
    "KICK_SKILL_FLAIR",
    "KICK_SKILL_RARE",
    "KICK_KEEPER_FROM_HANDS",
    "HOLD_UP_BALL",
    "HEADER",
    "HEADER_DIVE",
    "ACTION_11",
    "HANDBALL",
    "PICKING_UP_BALL",
    "PLACE_BALL",
    "DROP_BALL",
    "THROW_IN",
    "GK_THROW",
    "GK_ROLLOUT",
    "GK_SAVE_CATCH",
    "GK_SAVE_CATCH_DIVE",
    "GK_SAVE_PARRY",
    "GK_SAVE_PARRY_DIVE",
    "GK_SAVE_SPREAD",
    "GK_SAVE_KBLOCK",
    "GK_SAVE_BEATEN",
    "ELBOW",
    "GET_OBSTRUCTED",
    "TACKLE_STANDING",
    "TACKLE_SLIDING",
    "TACKLE_TWO_FOOTED_LUNGE",
    "TACKLE_SHIRT_PULL",
    "TACKLE_PUSH_OPPONENT",
    "GET_TACKLED",
    "GET_TACKLED_DIVE",
    "GET_TACKLED_SHIRT_PULL",
    "GET_TACKLED_JUMP",
    "JUMP_IN_WALL",
    "SIT",
    "GET_UP_ON_BACK",
    "GET_UP_ON_FRONT",
    "CELEBRATE_MOVING_BIG",
    "REFEREE_GIVE_CARD",
    "REFEREE_GIVE_CARD_QUICK",
    "LINESMAN_FLAG_CHANGE_HANDS",
    "GK_SAVE_STRETCH",
    "LEAD_IN_TOUCH",
];

/// Returns the canonical `ActionEnum` name for `id` or `ACT_<id>` if unknown.
pub fn action_enum_name(id: u32) -> String {
    ACTION_ENUM_NAMES
        .get(id as usize)
        .map(|s| (*s).to_string())
        .unwrap_or_else(|| format!("ACT_{id}"))
}

/// Returns true for `ActionEnum` IDs that never involve a genuine ball touch.
pub fn is_non_ball_action(aid: u32) -> bool {
    matches!(aid, 26 | 27 | 31 | 32 | 35 | 37 | 38 | 39 | 40 | 41 | 42 | 43 | 44)
}

/// Returns true for tackle-reaction action IDs that require non-zero ball kinematics.
pub fn is_zero_ball_check_action(aid: u32) -> bool {
    matches!(aid, 33 | 34 | 36)
}

/// Matches off-ball path keywords excluded when `action_id == 0` with zero ball kinematics.
pub fn is_off_ball_none_path(rel_path: &str) -> bool {
    let low = rel_path.to_ascii_lowercase();
    if [
        "slide_on_knees",
        "off_ball",
        "reaction_shirt_pull",
        "celebrat",
        "referee",
        "linesman",
        "manager",
        "cutscene",
        "gesture",
    ]
    .iter()
    .any(|kw| low.contains(kw))
    {
        return true;
    }
    if let Some(pos) = low.find("avoid_") {
        return low[pos + 6..].contains("challenge");
    }
    false
}

/// Filters `slot[88]` events down to genuine ball contacts matching `sianimPlayer.ts`.
pub fn is_genuine_ball_contact(
    aid: u32,
    node_hash: u32,
    node_name: &str,
    rel_path: &str,
    ball_zero_kinematics: bool,
) -> bool {
    if is_non_ball_action(aid) {
        return false;
    }
    if node_hash == 0 || node_name.is_empty() {
        return false;
    }
    if is_zero_ball_check_action(aid) && ball_zero_kinematics {
        return false;
    }
    if aid == 0 && ball_zero_kinematics && is_off_ball_none_path(rel_path) {
        return false;
    }
    true
}

/// Metadata parsed from `slot[91]` (33-byte header + kinematics payload).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot91Meta {
    pub total_frames: u32,
    pub gender_byte: u8,
    pub ball: BallKinematics,
    pub ball_zero_kinematics: bool,
}

impl Default for Slot91Meta {
    fn default() -> Self {
        Self {
            total_frames: 60,
            gender_byte: 0,
            ball: BallKinematics::default(),
            ball_zero_kinematics: true,
        }
    }
}

/// Parses the 33-byte `slot[91]` metadata block of a `sianim` record.
pub fn parse_slot91_meta(
    buf: &[u8],
    rec_start: usize,
    track: Option<&TrackEntry>,
) -> Slot91Meta {
    let Some(t91) = track else {
        return Slot91Meta::default();
    };
    if t91.sample_count == 0 {
        return Slot91Meta::default();
    }
    let Some(off) = rec_start.checked_add(t91.channels_offset as usize) else {
        return Slot91Meta::default();
    };
    let Some(raw91) = buf.get(off..off + 32) else {
        return Slot91Meta::default();
    };
    let raw_frames = read_u32_le(raw91, 26);
    let total_frames = if raw_frames == 0 { 60 } else { raw_frames };
    let gender_byte = raw91[31];
    let in_spd_raw = read_u16_le(raw91, 2);
    let in_dir_raw = read_i16_le(raw91, 4);
    let in_elev_raw = raw91[6] as i8;
    let in_side_raw = raw91[7] as i8;
    let out_spd_raw = read_u16_le(raw91, 10);
    let out_dir_raw = read_i16_le(raw91, 12);
    let out_elev_raw = raw91[14] as i8;
    let out_side_raw = raw91[15] as i8;

    let ball = BallKinematics {
        in_speed: f64::from(in_spd_raw) / 10.0,
        in_dir_deg: f64::from(in_dir_raw),
        in_elev_deg: f64::from(in_elev_raw),
        in_side_spin: if in_side_raw == 0 { 0.0 } else { -f64::from(in_side_raw) },
        out_speed: f64::from(out_spd_raw) / 10.0,
        out_dir_deg: f64::from(out_dir_raw),
        out_elev_deg: f64::from(out_elev_raw),
        out_side_spin: if out_side_raw == 0 { 0.0 } else { -f64::from(out_side_raw) },
    };
    let ball_zero_kinematics = in_spd_raw == 0
        && in_dir_raw == 0
        && in_elev_raw == 0
        && out_spd_raw == 0
        && out_dir_raw == 0
        && out_elev_raw == 0;

    Slot91Meta {
        total_frames,
        gender_byte,
        ball,
        ball_zero_kinematics,
    }
}

/// Parses `pack.cat` trailing `STAB` string table and returns `(records, names)`.
pub fn parse_pack_cat_stab(buf: &[u8]) -> Result<(Vec<CatRecord>, Vec<String>)> {
    if buf.len() < 12 {
        bail!("pack.cat buffer too small ({} bytes)", buf.len());
    }
    let stab_sz = read_u32_le(buf, buf.len() - 4) as usize;
    if stab_sz < 8 || stab_sz > buf.len() {
        bail!("Invalid STAB footer size {stab_sz} in pack.cat");
    }
    let stab_start = buf.len() - stab_sz;
    let magic = buf.get(stab_start..stab_start + 4).context("missing STAB header")?;
    if magic != b"STAB" {
        bail!("Invalid STAB magic in pack.cat: {magic:?}");
    }
    let raw_bytes = &buf[stab_start + 4..buf.len() - 4];
    let raw_str = String::from_utf8_lossy(raw_bytes);
    let trimmed = raw_str.trim_end_matches('\0');
    let names: Vec<String> = if trimmed.is_empty() {
        Vec::new()
    } else {
        trimmed.split('\0').map(str::to_string).collect()
    };
    let records = parse_cat_records(buf, stab_start, true);
    Ok((records, names))
}

/// Normalizes the 10 FM27 female moving control clips with inverted authored `out_dir_deg`.
pub fn normalize_authored_out_dir(rel_path: &str, ball: &mut BallKinematics) {
    if rel_path.starts_with("female/actions/control_ball/move/f_forward_control_move_in_180d_out_0d_")
        && ball.out_dir_deg.abs() >= 160.0
    {
        let mut wrapped = ((ball.out_dir_deg + 360.0).rem_euclid(360.0)) - 180.0;
        if (wrapped + 180.0).abs() < 1e-9 {
            wrapped = 180.0;
        }
        ball.out_dir_deg = wrapped;
    }
}
