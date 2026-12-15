//! Live `LeverConfig` + `StarFlairConfig` + `HeroConfig` evaluator assembling a
//! real 69-byte FM27 `27.2.0` attribute block and running `apply_in_place`.

use fm27_tuner_core::hero_mode::{
    ALLOWED_HERO_PPM_MASK, ALLOWED_HERO_ZONE_MASK, HERO_PPM_PMRO, HeroConfig, HeroMode,
    HeroPresetKind, MAX_SAFE_HERO_DRIB_FLOOR, MAX_SAFE_HERO_FLAIR_ROLLED,
    MAX_SAFE_HERO_FT_FLOOR, ResolvedHeroSpec,
};
use fm27_tuner_core::star_flair::{
    MAX_SAFE_STAR_EFF_FLAIR, PPM_BIT_PMTT, STAR_ATTR_IDX_FLAIR, STAR_ATTR_IDX_GK_POS,
    STAR_ATTR_IDX_TECHNIQUE, StarFlairMode, StarTier,
};
use fm27_tuner_core::{LeverConfig, MatchScope};

pub use super::what_if::{
    EffectiveStarPlan, EvalNoOpReason, PlayerGender, SandboxHeroEvalTarget, SandboxPlayerProfile,
    SandboxWhatIfOverrides, apply_what_if_to_workbench, apply_what_if_to_workbench_for_target,
    assemble_attr_block, to_raw_100,
};

/// Effective FM27 Stage-1 pre-compression curve bucket (`0x184755770`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage1Category {
    Tech,
    Vision,
    Mental,
    Physical,
}

/// Evaluation input bundling player, live configs, hero binding, and match scope.
pub struct PlayerEvalInput<'a> {
    pub profile: &'a SandboxPlayerProfile,
    pub levers: &'a LeverConfig,
    pub hero: Option<&'a HeroConfig>,
    pub hero_target: &'a SandboxHeroEvalTarget,
    pub is_watched_match: bool,
}

/// Complete FM27 `27.2.0` effective player attributes, star/hero state, and PPM mask.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPlayerState {
    pub gender: PlayerGender,
    pub gender_byte: u8,
    pub is_goalkeeper: bool,
    pub remap_applied: bool,
    pub remap_skipped_by_scope: bool,
    pub levers_mutated_any: bool,
    pub star_gate_applied: bool,
    pub hero_mode_applied: bool,
    pub hero_preset: Option<HeroPresetKind>,
    pub hero_zone_active: bool,
    pub hero_flair_min: i32,
    pub hero_flair_max: i32,
    pub hero_drib_floor: i32,
    pub hero_ft_floor: i32,
    pub hero_salt_lock_prob: f64,
    pub matched_tier: StarTier,
    pub effective_plan: EffectiveStarPlan,
    pub star_gate_effective_delta: bool,
    pub no_op_reason: Option<EvalNoOpReason>,
    pub orig_raw_flair: u8,
    pub raw_flair: i32,
    pub vanilla_eff_flair: i32,
    pub eff_flair: i32,
    pub eff_drib: i32,
    pub eff_tech: i32,
    pub eff_ft: i32,
    pub eff_dec: i32,
    pub eff_vis: i32,
    pub eff_pass: i32,
    pub eff_comp: i32,
    pub eff_bal: i32,
    pub eff_agi: i32,
    pub eff_pace: i32,
    pub eff_str: i32,
    pub avg_tech: i32,
    pub press_cap: i32,
    pub rare_eligible: bool,
    pub rare_denom: u32,
    pub ppm: u64,
}

impl ResolvedPlayerState {
    /// Checks whether a specific PPM bit index (`0..=63`) is set.
    #[inline]
    pub const fn has_ppm_bit(&self, bit: u32) -> bool {
        (self.ppm & (1u64 << bit)) != 0
    }

    /// Short canonical tier badge (`HERO`, `T3`, `T2`, `T1`, or `none`).
    pub fn matched_tier_tag(&self) -> &'static str {
        if self.hero_mode_applied { "HERO" } else { self.matched_tier.as_str() }
    }
}

/// Exact FM27 `0x1800351b0` `eff_flair (+0x2280)` curve before in-match lift.
#[inline]
pub fn calc_vanilla_eff_flair(raw_flair: i32, cf: i32, has_pm_tt: bool) -> i32 {
    let raw_blend = ((cf * 5) / 2 + raw_flair / 2).min(100);
    let base_curve = (raw_blend + 1) / 2;
    if has_pm_tt { base_curve.clamp(10, 35) + 15 } else { base_curve.max(1) }
}

/// Exact FM27 `27.2.0` Stage-1 pre-compression + Stage-2 `curve[8]` (`0x184755770`).
#[inline]
pub fn eval_fm27_curve8(signed_raw: i8, category: Stage1Category) -> i32 {
    let c = i32::from(signed_raw).min(100);
    let comp = match category {
        Stage1Category::Tech => (c * 60) / 100 + 40,
        Stage1Category::Vision => (c * 70) / 100 + 30,
        Stage1Category::Mental => (c * 75) / 100 + 25,
        Stage1Category::Physical => (c * 90) / 100 + 10,
    };
    ((comp + 1) / 2).max(1)
}

fn resolve_active_hero(
    hero_cfg: Option<&HeroConfig>,
    target: &SandboxHeroEvalTarget,
    profile_uid: Option<u32>,
) -> Option<ResolvedHeroSpec> {
    let cfg = hero_cfg?;
    if cfg.mode != HeroMode::On {
        return None;
    }
    if let Some(uid) = target.selected_uid.or(profile_uid) {
        if let Some(mut resolved) = cfg.resolve_player_with_preset(uid, target.preset_override) {
            let mut ppm_overridden = false;
            if let Some(arch) = target.archetype_override {
                resolved.spec.ppm_mask = arch
                    .ppm_override()
                    .unwrap_or_else(|| cfg.preset_spec(resolved.preset).ppm_mask);
                ppm_overridden = true;
            }
            if let Some(custom) = target.custom_spec {
                resolved.spec = custom;
                ppm_overridden = true;
            }
            if let Some(gk) = target.allow_gk_override {
                resolved.allow_gk = gk;
            }
            let entry_carry = cfg.find_player(uid).is_some_and(|e| e.carry);
            let spec_pmro = (resolved.spec.ppm_mask & HERO_PPM_PMRO) != 0;
            let base_carry = if ppm_overridden {
                entry_carry || spec_pmro
            } else {
                resolved.request_carry_pmro || spec_pmro
            };
            resolved.request_carry_pmro = target.carry_override.unwrap_or(base_carry);
            resolved.spec.ppm_mask &= ALLOWED_HERO_PPM_MASK & !HERO_PPM_PMRO;
            return Some(resolved);
        }
    }
    if !target.apply_to_sandbox_player {
        return None;
    }
    let mut spec = target.custom_spec.unwrap_or_else(|| cfg.preset_spec(target.fallback_preset));
    if target.custom_spec.is_none() {
        if let Some(arch_ppm) = target.fallback_archetype.ppm_override() {
            spec.ppm_mask = arch_ppm;
        }
    }
    let request_carry_pmro = target.carry || (spec.ppm_mask & HERO_PPM_PMRO) != 0;
    spec.ppm_mask &= ALLOWED_HERO_PPM_MASK & !HERO_PPM_PMRO;
    Some(ResolvedHeroSpec {
        uid: profile_uid.unwrap_or(1),
        preset: target.fallback_preset,
        spec,
        allow_gk: target.allow_gk,
        request_carry_pmro,
    })
}

struct FlairStageState {
    raw_flair: i32,
    ppm: u64,
    star_gate_applied: bool,
    hero_mode_applied: bool,
    hero_preset: Option<HeroPresetKind>,
    hero_zone_active: bool,
    hero_flair_min: i32,
    hero_flair_max: i32,
    hero_drib_floor: i32,
    hero_ft_floor: i32,
    hero_salt_lock_prob: f64,
    matched_tier: StarTier,
    live_eff_target: i32,
    live_hook_ready: bool,
    no_op_reason: Option<EvalNoOpReason>,
}

fn resolve_flair_stages(input: &PlayerEvalInput<'_>, vanilla_buf: &[u8; 69], live_flair: i8) -> FlairStageState {
    let profile = input.profile;
    let ca = profile.ca;
    let pa = if profile.pa == 0 { profile.ca } else { profile.pa };
    let rep = profile.reputation;
    let gk_pos = vanilla_buf[STAR_ATTR_IDX_GK_POS];
    let sf = &input.levers.star_flair;
    let live_hook_ready = match sf.mode {
        StarFlairMode::BeyondCap | StarFlairMode::PressingOnly => true,
        StarFlairMode::CommentaryOnly => input.is_watched_match,
        StarFlairMode::Off | StarFlairMode::VanillaCap => false,
    };

    let mut st = FlairStageState {
        raw_flair: i32::from(live_flair),
        ppm: profile.ppm_mask,
        star_gate_applied: false,
        hero_mode_applied: false,
        hero_preset: None,
        hero_zone_active: false,
        hero_flair_min: 0,
        hero_flair_max: 0,
        hero_drib_floor: 0,
        hero_ft_floor: 0,
        hero_salt_lock_prob: 0.0,
        matched_tier: StarTier::None,
        live_eff_target: 0,
        live_hook_ready,
        no_op_reason: None,
    };

    if sf.is_enabled() {
        if profile.is_goalkeeper {
            st.no_op_reason.get_or_insert(EvalNoOpReason::StarGoalkeeperExcluded);
        } else {
            let vflair = vanilla_buf[STAR_ATTR_IDX_FLAIR];
            let vtech = vanilla_buf[STAR_ATTR_IDX_TECHNIQUE];
            if let Ok((tier, rule)) = sf.select_prematch(gk_pos, vflair, vtech, ca, pa, rep) {
                st.star_gate_applied = true;
                st.matched_tier = tier;
                let (flair_after, ppm_after) = rule.prematch_effect(st.raw_flair as i8, st.ppm);
                st.raw_flair = i32::from(flair_after);
                st.ppm = ppm_after;
            }
        }
    }

    if let Some(resolved) = resolve_active_hero(input.hero, input.hero_target, profile.uid) {
        if profile.is_goalkeeper && !resolved.allow_gk {
            st.no_op_reason = Some(EvalNoOpReason::HeroGoalkeeperExcluded);
        } else {
            st.hero_mode_applied = true;
            st.hero_preset = Some(resolved.preset);
            let floor = i32::from(resolved.spec.raw_flair_floor.min(100));
            if floor > 0 && floor > st.raw_flair {
                st.raw_flair = floor;
            }
            st.ppm |= resolved.spec.ppm_mask & (ALLOWED_HERO_PPM_MASK & !HERO_PPM_PMRO);
            if resolved.request_carry_pmro && !profile.is_goalkeeper {
                st.ppm |= HERO_PPM_PMRO;
            }
            st.hero_zone_active = input.hero_target.zone_preview_active
                && (resolved.spec.zone_mask & ALLOWED_HERO_ZONE_MASK) != 0;
            let (lo, hi) = resolved.spec.effective_flair_band(st.hero_zone_active);
            st.hero_flair_max = hi.clamp(0, MAX_SAFE_HERO_FLAIR_ROLLED);
            st.hero_flair_min = lo.clamp(0, st.hero_flair_max);
            st.hero_drib_floor = resolved.spec.drib_rolled_floor.clamp(0, MAX_SAFE_HERO_DRIB_FLOOR);
            st.hero_ft_floor = resolved.spec.ft_rolled_floor.clamp(0, MAX_SAFE_HERO_FT_FLOOR);
            st.hero_salt_lock_prob = resolved.spec.salt_lock_probability(st.hero_zone_active);
            return st;
        }
    }

    if sf.is_enabled() && !profile.is_goalkeeper && live_hook_ready {
        if let Ok((live_tier, target)) = sf.select_live(gk_pos, st.raw_flair as i8, st.ppm, ca, pa, rep) {
            st.star_gate_applied = true;
            if st.matched_tier == StarTier::None {
                st.matched_tier = live_tier;
            }
            st.live_eff_target = target.clamp(1, MAX_SAFE_STAR_EFF_FLAIR);
        }
    }
    st
}

/// Evaluates one player through real `LeverConfig::apply_in_place`, FM27 `27.2.0`
/// Stage-1/`curve[8]`, `StarFlairConfig`, and `HeroConfig`.
pub fn resolve_player_state(input: &PlayerEvalInput<'_>) -> ResolvedPlayerState {
    let profile = input.profile;
    let vanilla_buf = assemble_attr_block(profile);
    let orig_raw_flair = vanilla_buf[STAR_ATTR_IDX_FLAIR];
    let cf = i32::from(profile.creative_freedom.clamp(1, 20));
    let vanilla_eff_flair =
        calc_vanilla_eff_flair(i32::from(orig_raw_flair), cf, (profile.ppm_mask & PPM_BIT_PMTT) != 0);

    let remap_skipped_by_scope = input.levers.scope == MatchScope::WatchedOnly
        && input.levers.active_channel_count() > 0
        && !input.is_watched_match;
    let mut live_buf = vanilla_buf;
    let remap_applied = if remap_skipped_by_scope { false } else { input.levers.apply_in_place(&mut live_buf) };
    let levers_mutated_any = live_buf != vanilla_buf;

    let post_remap_raw_flair = live_buf[STAR_ATTR_IDX_FLAIR] as i8;
    let pre_star_eff_flair =
        calc_vanilla_eff_flair(i32::from(post_remap_raw_flair), cf, (profile.ppm_mask & PPM_BIT_PMTT) != 0);
    let mut st = resolve_flair_stages(input, &vanilla_buf, post_remap_raw_flair);
    let effective_plan = if st.hero_mode_applied {
        EffectiveStarPlan::Hero
    } else if !input.levers.star_flair.is_enabled() {
        EffectiveStarPlan::Off
    } else if st.live_hook_ready {
        EffectiveStarPlan::BeyondCap
    } else {
        EffectiveStarPlan::VanillaCap
    };

    let has_pm_tt = (st.ppm & PPM_BIT_PMTT) != 0;
    let base_eff_flair = calc_vanilla_eff_flair(st.raw_flair, cf, has_pm_tt);
    let eff_flair = if st.hero_mode_applied {
        base_eff_flair
    } else if st.star_gate_applied && st.live_hook_ready && base_eff_flair <= 50 && st.live_eff_target > base_eff_flair {
        st.live_eff_target.min(MAX_SAFE_STAR_EFF_FLAIR)
    } else {
        base_eff_flair
    };

    let star_gate_effective_delta = st.hero_mode_applied
        || (st.star_gate_applied
            && (st.raw_flair != i32::from(post_remap_raw_flair)
                || st.ppm != profile.ppm_mask
                || eff_flair != pre_star_eff_flair));
    if !st.hero_mode_applied && st.star_gate_applied && !star_gate_effective_delta && st.no_op_reason.is_none() {
        let display_flair = (i32::from(post_remap_raw_flair).max(0) / 5).clamp(1, 20) as u8;
        st.no_op_reason = Some(if effective_plan == EffectiveStarPlan::VanillaCap {
            EvalNoOpReason::StarVanillaCapMaxed { tier: st.matched_tier, display_flair }
        } else {
            EvalNoOpReason::StarAlreadyMaxed { tier: st.matched_tier, display_flair, vanilla_eff_flair: pre_star_eff_flair }
        });
    }

    let eff_drib = eval_fm27_curve8(live_buf[16] as i8, Stage1Category::Tech);
    let eff_tech = eval_fm27_curve8(live_buf[38] as i8, Stage1Category::Tech);
    let eff_ft = eval_fm27_curve8(live_buf[37] as i8, Stage1Category::Tech);
    let eff_dec = eval_fm27_curve8(live_buf[33] as i8, Stage1Category::Mental);
    let eff_vis = eval_fm27_curve8(live_buf[25] as i8, Stage1Category::Vision);
    let eff_pass = eval_fm27_curve8(live_buf[22] as i8, Stage1Category::Tech);
    let eff_comp = eval_fm27_curve8(live_buf[67] as i8, Stage1Category::Vision);
    let eff_bal = eval_fm27_curve8(live_buf[57] as i8, Stage1Category::Physical);
    let eff_agi = eval_fm27_curve8(live_buf[61] as i8, Stage1Category::Physical);
    let eff_pace = eval_fm27_curve8(live_buf[53] as i8, Stage1Category::Physical);
    let eff_str = eval_fm27_curve8(live_buf[51] as i8, Stage1Category::Physical);

    let avg_tech = (eff_pass + eff_vis + eff_comp + eff_tech) / 4;
    let press_cap = ((avg_tech.pow(3) / 400) + (avg_tech.pow(2) / 20)) / 2;
    let rare_eligible = st.raw_flair > 77 || has_pm_tt;
    let rare_denom = if !rare_eligible {
        0
    } else if st.raw_flair >= 98 {
        3
    } else if st.raw_flair >= 88 || has_pm_tt {
        6
    } else {
        10
    };

    ResolvedPlayerState {
        gender: profile.gender, gender_byte: profile.gender.byte(), is_goalkeeper: profile.is_goalkeeper,
        remap_applied, remap_skipped_by_scope, levers_mutated_any,
        star_gate_applied: st.star_gate_applied, hero_mode_applied: st.hero_mode_applied,
        hero_preset: st.hero_preset, hero_zone_active: st.hero_zone_active,
        hero_flair_min: st.hero_flair_min, hero_flair_max: st.hero_flair_max,
        hero_drib_floor: st.hero_drib_floor, hero_ft_floor: st.hero_ft_floor,
        hero_salt_lock_prob: st.hero_salt_lock_prob, matched_tier: st.matched_tier,
        effective_plan, star_gate_effective_delta, no_op_reason: st.no_op_reason,
        orig_raw_flair, raw_flair: st.raw_flair, vanilla_eff_flair, eff_flair,
        eff_drib, eff_tech, eff_ft, eff_dec, eff_vis, eff_pass, eff_comp,
        eff_bal, eff_agi, eff_pace, eff_str, avg_tech, press_cap,
        rare_eligible, rare_denom, ppm: st.ppm,
    }
}
