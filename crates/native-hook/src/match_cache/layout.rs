use std::sync::atomic::{AtomicU8, Ordering};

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
/// Both internal preview simulators mark their throwaway MATCH clones with this seed.
pub const SHADOW_SIM_MATCH_SEED: u32 = 0x020F_933B;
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

/// Uniform `-0x20` byte shift introduced by FM27 `27.2.1+2536568` inside `playing_data`
/// (between the 69-byte attribute block and PPM) and propagated to all downstream `MATCH_PLAYER` fields.
pub const FM27_2_1_EXTENDED_SHIFT: usize = 0x20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ExtendedLayoutVersion {
    /// Unverified or unsupported game build — fail closed (Star Gate, Star Boost & Hero Mode disabled).
    Unsupported = 0,
    /// FM27 `27.2.0+2531741` (`delta = 0`).
    Fm27_2_0 = 1,
    /// FM27 `27.2.1+2536568` (`delta = -0x20`).
    Fm27_2_1 = 2,
}

impl ExtendedLayoutVersion {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::Fm27_2_0 => "27.2.0",
            Self::Fm27_2_1 => "27.2.1",
        }
    }

    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Fm27_2_0,
            2 => Self::Fm27_2_1,
            _ => Self::Unsupported,
        }
    }

    pub const fn offsets(self) -> Option<ExtendedOffsets> {
        match self {
            Self::Unsupported => None,
            Self::Fm27_2_0 => Some(ExtendedOffsets::FM27_2_0),
            Self::Fm27_2_1 => Some(ExtendedOffsets::FM27_2_1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtendedLayoutProbe {
    pub version: ExtendedLayoutVersion,
    pub detail: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtendedOffsets {
    pub version: ExtendedLayoutVersion,
    pub pd_ppm: usize,
    pub pd_pa: usize,
    pub pd_current_rep: usize,
    pub pd_ca: usize,
    pub mp_ppm: usize,
    pub mp_pa: usize,
    pub mp_current_rep: usize,
    pub mp_ca: usize,
    pub mp_flair_rolled: usize,
    pub mp_drib_rolled: usize,
    pub mp_ft_rolled: usize,
    pub mp_salt: usize,
    pub mp_ball_carrier: usize,
    pub mp_crowd_pressure: usize,
    pub mp_eff_flair: usize,
    pub mp_last_t3_roll_tick: usize,
    pub mp_last_refresh_tick: usize,
    pub mp_status: usize,
    pub mp_opps_radius: usize,
}

impl ExtendedOffsets {
    pub const FM27_2_0: Self = Self::from_baseline(ExtendedLayoutVersion::Fm27_2_0, 0);
    pub const FM27_2_1: Self =
        Self::from_baseline(ExtendedLayoutVersion::Fm27_2_1, FM27_2_1_EXTENDED_SHIFT);

    const fn from_baseline(version: ExtendedLayoutVersion, shift: usize) -> Self {
        use crate::star_gate as star;
        Self {
            version,
            pd_ppm: star::PPM_BITMASK_OFFSET - shift,
            pd_pa: star::PA_OFFSET - shift,
            pd_current_rep: star::CURRENT_REPUTATION_OFFSET - shift,
            pd_ca: star::CA_OFFSET - shift,
            mp_ppm: MP_PPM_OFFSET - shift,
            mp_pa: MP_PA_OFFSET - shift,
            mp_current_rep: MP_CURRENT_REP_OFFSET - shift,
            mp_ca: MP_CA_OFFSET - shift,
            mp_flair_rolled: MP_FLAIR_ROLLED_OFFSET - shift,
            mp_drib_rolled: MP_DRIB_ROLLED_OFFSET - shift,
            mp_ft_rolled: MP_FT_ROLLED_OFFSET - shift,
            mp_salt: MP_SALT_OFFSET - shift,
            mp_ball_carrier: MP_BALL_CARRIER_OFFSET - shift,
            mp_crowd_pressure: MP_CROWD_PRESSURE_OFFSET - shift,
            mp_eff_flair: MP_EFF_FLAIR_OFFSET - shift,
            mp_last_t3_roll_tick: MP_LAST_T3_ROLL_TICK_OFFSET - shift,
            mp_last_refresh_tick: MP_LAST_REFRESH_TICK_OFFSET - shift,
            mp_status: MP_STATUS_OFFSET - shift,
            mp_opps_radius: MP_OPPS_RADIUS_OFFSET - shift,
        }
    }
}

const _: () = {
    use crate::{hook, role_isolation as role};
    let playing_data = MP_GK_POS_OFFSET - hook::ATTR_BLOCK_OFFSET;
    let a3 = playing_data - role::VT20_PLAYING_DATA_MINUS_A3;
    let role_data = MP_GK_POS_OFFSET - role::PLAYING_DATA_ATTRS_OFFSET;
    assert!(MP_UID_OFFSET == a3 + role::VT20_A3_UID_OFFSET);
    assert!(MP_UID_OFFSET == role_data - role::MATCH_PLAYING_DATA_UID_BACK_OFFSET);
    assert!(MP_FLAIR_SIGNED_OFFSET == MP_GK_POS_OFFSET + role::ATTR_IDX_FLAIR);

    const fn check(playing_data: usize, o: ExtendedOffsets) {
        assert!(o.mp_ppm == playing_data + o.pd_ppm);
        assert!(o.mp_pa == playing_data + o.pd_pa);
        assert!(o.mp_current_rep == playing_data + o.pd_current_rep);
        assert!(o.mp_ca == playing_data + o.pd_ca);
        assert!(o.pd_ca == o.pd_current_rep + 2);
        assert!(o.mp_ca == o.mp_current_rep + 2);
        assert!(o.pd_ca - o.pd_pa == 0x1C);
        assert!(o.pd_ca - o.pd_ppm == 0xE0);
        assert!(o.mp_last_refresh_tick == o.mp_last_t3_roll_tick + 4);
        assert!(o.mp_ft_rolled == o.mp_drib_rolled + 4);
        assert!(o.mp_opps_radius == o.mp_status + 3);
    }
    check(playing_data, ExtendedOffsets::FM27_2_0);
    check(playing_data, ExtendedOffsets::FM27_2_1);
};

pub const DEFAULT_PRODUCTION_EXTENDED_LAYOUT: ExtendedLayoutVersion =
    ExtendedLayoutVersion::Unsupported;

#[cfg(not(test))]
static EXTENDED_LAYOUT: AtomicU8 = AtomicU8::new(ExtendedLayoutVersion::Unsupported as u8);
#[cfg(test)]
static EXTENDED_LAYOUT: AtomicU8 = AtomicU8::new(ExtendedLayoutVersion::Fm27_2_0 as u8);

#[cfg(test)]
thread_local! {
    static TEST_EXTENDED_LAYOUT_OVERRIDE: std::cell::Cell<Option<ExtendedLayoutVersion>> =
        const { std::cell::Cell::new(None) };
}

pub fn set_extended_layout(version: ExtendedLayoutVersion) {
    EXTENDED_LAYOUT.store(version as u8, Ordering::Release);
}

pub fn active_extended_layout() -> ExtendedLayoutVersion {
    #[cfg(test)]
    if let Some(version) = TEST_EXTENDED_LAYOUT_OVERRIDE.get() {
        return version;
    }
    ExtendedLayoutVersion::from_u8(EXTENDED_LAYOUT.load(Ordering::Acquire))
}

pub fn active_extended_offsets() -> Option<ExtendedOffsets> {
    active_extended_layout().offsets()
}

pub fn extended_layout_supported() -> bool {
    active_extended_offsets().is_some()
}

#[cfg(test)]
#[must_use]
pub struct ScopedExtendedLayout {
    prev: Option<ExtendedLayoutVersion>,
}

#[cfg(test)]
impl ScopedExtendedLayout {
    pub fn new(version: ExtendedLayoutVersion) -> Self {
        Self {
            prev: TEST_EXTENDED_LAYOUT_OVERRIDE.replace(Some(version)),
        }
    }
}

#[cfg(test)]
impl Drop for ScopedExtendedLayout {
    fn drop(&mut self) {
        TEST_EXTENDED_LAYOUT_OVERRIDE.set(self.prev);
    }
}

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
    pub home_ptr: usize,
    pub away_ptr: usize,
    pub snapshot_gen: u64,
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

#[cfg(test)]
mod tests {
    use super::*;
    use ExtendedLayoutVersion::{Fm27_2_0, Fm27_2_1, Unsupported};

    #[test]
    fn extended_offsets_match_both_profiles() {
        let old = Fm27_2_0.offsets().unwrap();
        let new = Fm27_2_1.offsets().unwrap();
        assert_eq!(old.version, Fm27_2_0);
        assert_eq!(new.version, Fm27_2_1);
        let pd = |o: ExtendedOffsets| [o.pd_ppm, o.pd_pa, o.pd_current_rep, o.pd_ca];
        assert_eq!(pd(old), [0xE88, 0xF4C, 0xF66, 0xF68]);
        assert_eq!(pd(new), [0xE68, 0xF2C, 0xF46, 0xF48]);

        let mp = |o: ExtendedOffsets| [o.mp_ppm, o.mp_pa, o.mp_current_rep, o.mp_ca];
        if cfg!(target_os = "macos") {
            assert_eq!(mp(old), [0x1160, 0x1224, 0x123E, 0x1240]);
            assert_eq!(mp(new), [0x1140, 0x1204, 0x121E, 0x1220]);
        } else {
            assert_eq!(mp(old), [0x1168, 0x122C, 0x1246, 0x1248]);
            assert_eq!(mp(new), [0x1148, 0x120C, 0x1226, 0x1228]);
        }
        let downstream = |o: ExtendedOffsets| {
            [
                o.mp_flair_rolled,
                o.mp_drib_rolled,
                o.mp_ft_rolled,
                o.mp_salt,
                o.mp_ball_carrier,
                o.mp_crowd_pressure,
                o.mp_eff_flair,
                o.mp_last_t3_roll_tick,
                o.mp_last_refresh_tick,
                o.mp_status,
                o.mp_opps_radius,
            ]
        };
        assert_eq!(
            downstream(old),
            [
                0x1E68, 0x1E74, 0x1E78, 0x1EC8, 0x2148, 0x2174, 0x2280, 0x2378, 0x237C, 0x23D2,
                0x23D5,
            ]
        );
        assert_eq!(
            downstream(new),
            [
                0x1E48, 0x1E54, 0x1E58, 0x1EA8, 0x2128, 0x2154, 0x2260, 0x2358, 0x235C, 0x23B2,
                0x23B5,
            ]
        );
    }

    #[test]
    fn extended_layout_defaults_and_unknown_values_fail_closed() {
        assert_eq!(DEFAULT_PRODUCTION_EXTENDED_LAYOUT, Unsupported);
        assert_eq!(Unsupported.offsets(), None);
        for (id, version, label) in [
            (0, Unsupported, "unsupported"),
            (1, Fm27_2_0, "27.2.0"),
            (2, Fm27_2_1, "27.2.1"),
            (255, Unsupported, "unsupported"),
        ] {
            assert_eq!(ExtendedLayoutVersion::from_u8(id), version);
            assert_eq!(version.as_str(), label);
        }
    }

    #[test]
    fn scoped_layout_nests_and_restores_on_the_current_thread_only() {
        let initial = active_extended_layout();
        {
            let _outer = ScopedExtendedLayout::new(Fm27_2_1);
            assert_eq!(active_extended_offsets(), Some(ExtendedOffsets::FM27_2_1));
            {
                let _inner = ScopedExtendedLayout::new(Unsupported);
                assert_eq!(active_extended_offsets(), None);
                assert!(!extended_layout_supported());
                let other = std::thread::spawn(active_extended_layout).join().unwrap();
                assert_eq!(other, initial);
            }
            assert_eq!(active_extended_layout(), Fm27_2_1);
            assert!(extended_layout_supported());
        }
        assert_eq!(active_extended_layout(), initial);
    }
}
