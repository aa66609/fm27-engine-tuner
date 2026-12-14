#[cfg(target_os = "macos")]
mod platform {
    pub const MATCH_SEED_OFFSET: usize = 0x18;
    pub const MATCH_HOME_TEAM_OFFSET: usize = 0x15380;
    pub const MATCH_AWAY_TEAM_OFFSET: usize = 0x15388;
    pub const MATCH_CLOCK_OFFSET: usize = 0x15464;
    pub const MATCH_TICK_OFFSET: usize = 0x154EC;
    pub const MATCH_FINISHED_OFFSET: usize = 0x15500;
    pub const TEAM_PLAYERS_OFFSET: usize = 0x140;
    pub const TEAM_GOALS_OFFSET: usize = 0x742;
    pub const TEAM_COUNT_OFFSET: usize = 0x746;
    pub const MP_UID_OFFSET: usize = 0x48;
    pub const MP_GK_POS_OFFSET: usize = 0x478;
    pub const MP_FLAIR_SIGNED_OFFSET: usize = 0x4A1;
    pub const MP_PPM_OFFSET: usize = 0x1160;
    pub const MP_PA_OFFSET: usize = 0x1224;
    pub const MP_CURRENT_REP_OFFSET: usize = 0x123E;
    pub const MP_CA_OFFSET: usize = 0x1240;
}

#[cfg(not(target_os = "macos"))]
mod platform {
    pub const MATCH_SEED_OFFSET: usize = 0x20;
    pub const MATCH_HOME_TEAM_OFFSET: usize = 0x15390;
    pub const MATCH_AWAY_TEAM_OFFSET: usize = 0x15398;
    pub const MATCH_CLOCK_OFFSET: usize = 0x15474;
    pub const MATCH_TICK_OFFSET: usize = 0x154FC;
    pub const MATCH_FINISHED_OFFSET: usize = 0x15510;
    pub const TEAM_PLAYERS_OFFSET: usize = 0x138;
    pub const TEAM_GOALS_OFFSET: usize = 0x732;
    pub const TEAM_COUNT_OFFSET: usize = 0x736;
    pub const MP_UID_OFFSET: usize = 0x50;
    pub const MP_GK_POS_OFFSET: usize = 0x480;
    pub const MP_FLAIR_SIGNED_OFFSET: usize = 0x4A9;
    pub const MP_PPM_OFFSET: usize = 0x1168;
    pub const MP_PA_OFFSET: usize = 0x122C;
    pub const MP_CURRENT_REP_OFFSET: usize = 0x1246;
    pub const MP_CA_OFFSET: usize = 0x1248;
}

pub use platform::*;
pub const MATCH_FINISHED_MASK: u8 = 0x04;
pub const TEAM_MAX_SLOTS: usize = 26;
pub const MP_POS_BLOCK_LEN: usize = 15;
pub const MP_FLAIR_ROLLED_OFFSET: usize = 0x1E68;
pub const MP_DRIB_ROLLED_OFFSET: usize = 0x1E74;
pub const MP_FT_ROLLED_OFFSET: usize = 0x1E78;
pub const MP_SALT_OFFSET: usize = 0x1EC8;
pub const MP_BALL_CARRIER_OFFSET: usize = 0x2148;
pub const MP_CROWD_PRESSURE_OFFSET: usize = 0x2174;
pub const MP_EFF_FLAIR_OFFSET: usize = 0x2280;
pub const MP_LAST_T3_ROLL_TICK_OFFSET: usize = 0x2378;
pub const MP_LAST_REFRESH_TICK_OFFSET: usize = 0x237C;
pub const MP_STATUS_OFFSET: usize = 0x23D2;
pub const MP_OPPS_RADIUS_OFFSET: usize = 0x23D5;

pub const PRESSING_MANAGER_MATCH_PTR_OFFSET: usize = 0x08;
pub const MAX_HERO_FAST: usize = 16;

const _: () = {
    use crate::{hook, role_isolation as role, star_gate as star};
    let playing_data = MP_GK_POS_OFFSET - hook::ATTR_BLOCK_OFFSET;
    let a3 = playing_data - role::VT20_PLAYING_DATA_MINUS_A3;
    let role_data = MP_GK_POS_OFFSET - role::PLAYING_DATA_ATTRS_OFFSET;
    assert!(MP_UID_OFFSET == a3 + role::VT20_A3_UID_OFFSET);
    assert!(MP_UID_OFFSET == role_data - role::MATCH_PLAYING_DATA_UID_BACK_OFFSET);
    assert!(MP_FLAIR_SIGNED_OFFSET == MP_GK_POS_OFFSET + role::ATTR_IDX_FLAIR);
    assert!(MP_PPM_OFFSET == playing_data + star::PPM_BITMASK_OFFSET);
    assert!(MP_PA_OFFSET == playing_data + star::PA_OFFSET);
    assert!(MP_CURRENT_REP_OFFSET == playing_data + star::CURRENT_REPUTATION_OFFSET);
    assert!(MP_CA_OFFSET == playing_data + star::CA_OFFSET);
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchTickSource {
    Pressing,
    Commentary,
}

impl MatchTickSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pressing => "pressing",
            Self::Commentary => "commentary",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MatchHeader {
    pub match_ptr: usize,
    pub match_seed: u32,
    pub home_ptr: usize,
    pub away_ptr: usize,
    pub home_count: i8,
    pub away_count: i8,
    pub match_tick: i32,
}

#[derive(Clone, Copy, Default)]
pub struct StarCandidate {
    pub team_idx: u8,
    pub slot_idx: u8,
    pub player_ptr: usize,
    pub uid: u32,
}

#[derive(Clone, Copy, Default)]
pub struct HeroCandidate {
    pub team_idx: u8,
    pub slot_idx: u8,
    pub player_ptr: usize,
    pub uid: u32,
    pub is_gk: bool,
    pub natural_attacker: bool,
}

#[derive(Clone, Copy)]
pub struct HeroFastContext {
    pub match_seed: u32,
    pub match_clock: i32,
    pub match_tick: i32,
    pub team_goals: [i8; 2],
}

pub enum HeroLookupResult<R> {
    Miss,
    NoHeroes,
    Candidates(R),
}
