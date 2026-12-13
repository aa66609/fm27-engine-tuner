pub const MATCH_SEED_OFFSET: usize = 0x20;
pub const MATCH_HOME_TEAM_OFFSET: usize = 0x15390;
pub const MATCH_AWAY_TEAM_OFFSET: usize = 0x15398;
pub const MATCH_FINISHED_OFFSET: usize = 0x15510;
pub const MATCH_FINISHED_MASK: u8 = 0x04;

pub const TEAM_PLAYERS_OFFSET: usize = 0x138;
pub const TEAM_COUNT_OFFSET: usize = 0x736;
pub const TEAM_MAX_SLOTS: usize = 26;

pub const MP_GK_POS_OFFSET: usize = 0x480;
pub const MP_FLAIR_SIGNED_OFFSET: usize = 0x4A9;
pub const MP_PPM_OFFSET: usize = 0x1168;
pub const MP_PA_OFFSET: usize = 0x122C;
pub const MP_CURRENT_REP_OFFSET: usize = 0x1246;
pub const MP_CA_OFFSET: usize = 0x1248;
pub const MP_FLAIR_ROLLED_OFFSET: usize = 0x1E68;
pub const MP_EFF_FLAIR_OFFSET: usize = 0x2280;
pub const MP_LAST_T3_ROLL_TICK_OFFSET: usize = 0x2378;
pub const MP_LAST_REFRESH_TICK_OFFSET: usize = 0x237C;
pub const MP_STATUS_OFFSET: usize = 0x23D2;

pub const PRESSING_MANAGER_MATCH_PTR_OFFSET: usize = 0x08;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanBSource {
    B2Pressing,
    B1Commentary,
}

impl PlanBSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::B2Pressing => "B-2(pressing)",
            Self::B1Commentary => "B-1(commentary)",
        }
    }
}
