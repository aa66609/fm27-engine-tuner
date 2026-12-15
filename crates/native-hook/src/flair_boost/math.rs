use fm27_tuner_core::{MAX_SAFE_STAR_FLAIR_ROLLED, StarFlairConfig, StarTier};

#[inline]
pub fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[derive(Clone, Copy)]
pub(crate) struct StarLiveInput {
    pub status: u8,
    pub gk_pos: u8,
    pub flair_signed: i8,
    pub ppm: u64,
    pub ca: u16,
    pub pa: u16,
    pub current_rep: u16,
    pub eff_cur: i32,
    pub rolled_cur: i32,
    pub match_seed: u32,
    pub last_refresh_tick: i32,
    pub team_idx: usize,
    pub slot_idx: usize,
}

pub(crate) fn eval_live_flair_boost(
    cfg: &StarFlairConfig,
    inp: StarLiveInput,
) -> Option<(StarTier, i32, i32)> {
    if !matches!(inp.status, 1 | 4 | 7) {
        return None;
    }
    let (tier, target_eff) = cfg
        .select_live(
            inp.gk_pos,
            inp.flair_signed,
            inp.ppm,
            inp.ca,
            inp.pa,
            inp.current_rep,
        )
        .ok()?;
    if inp.eff_cur <= 0 || inp.eff_cur > 50 || inp.eff_cur >= target_eff {
        return None;
    }

    let old_max = (inp.eff_cur.max(1) + 2) as i64;
    let new_max = (target_eff + 1).min(MAX_SAFE_STAR_FLAIR_ROLLED) as i64;
    let clamped_rolled = inp.rolled_cur.clamp(0, old_max as i32) as i64;
    let base_scaled = (clamped_rolled * new_max) / old_max;

    let h = splitmix64(
        ((inp.match_seed as u64) << 32)
            ^ (((inp.last_refresh_tick as u32) as u64) << 8)
            ^ (((inp.team_idx as u64) & 1) << 5)
            ^ ((inp.slot_idx as u64) & 0x1F),
    );
    let jitter = ((h % 3) as i64) - 1;
    let new_rolled = (base_scaled + jitter).clamp(0, new_max) as i32;

    Some((tier, target_eff, new_rolled))
}
