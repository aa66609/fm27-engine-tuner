//! Star-only tiered flair gate (Plan A) & stateless `eff_flair` breakthrough (Plan B)
//! configuration types, parser, validator, and serializer for `levers.cfg`.
//!
//! Verified against FM27 (`27.2.0+2531741`) `game_plugin.dll`:
//! - Plan A (`GAME_MATCH_BUILDER::vtable[20]`, `0x184596750`): writes signed `i8` Flair floor
//!   (`<= 100`) and match-scoped PPM bits (`PMtt/PMok/PMoo`, opt-in `PMro`) onto `playing_data`.
//! - Plan B (`MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` `0x184838fc0` + `COMMENTARY_SYSTEM::vtable[4]`
//!   `0x1845cbaf0`): statelessly lifts `eff_flair (+0x2280)` above the vanilla 50 cap up to
//!   `MAX_SAFE_STAR_EFF_FLAIR = 100`, with `Flair_rolled (+0x1E68)` hard-capped at
//!   `MAX_SAFE_STAR_FLAIR_ROLLED = 105` (strictly `< 120` to avoid negative `40 - Flair_rolled / 3`
//!   at `0x184778350:L3106-3110`).

use crate::Lang;

pub const MAX_STAR_ABILITY: u16 = 200;
pub const MAX_STAR_REPUTATION: u16 = 10_000;

/// Hard safety ceiling for Plan B `eff_flair` (`MATCH_PLAYER + 0x2280`).
pub const MAX_SAFE_STAR_EFF_FLAIR: i32 = 100;
/// Hard safety ceiling for Plan B `Flair_rolled` (`MATCH_PLAYER + 0x1E68`), strictly `< 120`.
pub const MAX_SAFE_STAR_FLAIR_ROLLED: i32 = 105;

/// Verified 64-bit PPM bitmask constants (`playing_data + 0xE88` / `MATCH_PLAYER + 0x1168`).
pub const PPM_BIT_PMOO: u64 = 1u64 << 14; // Uses Outside Of Foot
pub const PPM_BIT_PMOK: u64 = 1u64 << 23; // Attempts Overhead Kicks
pub const PPM_BIT_PMTT: u64 = 1u64 << 35; // Tries Tricks (eff_flair +15, RARE denom 10->6)
pub const PPM_BIT_PMRO: u64 = 1u64 << 51; // Runs With Ball Often (OPT-IN ONLY; 4+ AI consumers)

pub const ALLOWED_STAR_PPM_MASK: u64 = PPM_BIT_PMOO | PPM_BIT_PMOK | PPM_BIT_PMTT | PPM_BIT_PMRO;

/// Slots of the 69-byte attribute block (`playing_data + 0x1A0`) read by the Star gate.
pub const STAR_ATTR_IDX_GK_POS: usize = 0; // GK position rating (1..=20, never remapped)
pub const STAR_ATTR_IDX_TECHNIQUE: usize = 38;
pub const STAR_ATTR_IDX_FLAIR: usize = 41;

/// A GK position rating (`attrs[0]`) at or above this value marks a goalkeeper.
pub const GOALKEEPER_POS_MIN: u8 = 15;

/// Star tier matched by Plan A / Plan B (`None` = no tier). The ladder is always evaluated
/// T3 -> T2 -> T1 and the first match wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StarTier {
    None = 0,
    T1 = 1,
    T2 = 2,
    T3 = 3,
}

impl StarTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::T1 => "T1",
            Self::T2 => "T2",
            Self::T3 => "T3",
        }
    }
}

/// Why a Star stage (Plan A or Plan B) leaves a player untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StarSkip {
    /// `star_flair_mode` does not enable this stage (`off` for Plan A; a mode without any
    /// Plan B hook for Plan B).
    ModeDisabled,
    /// Goalkeeper (`gk_pos >= GOALKEEPER_POS_MIN`): never a star, whatever the other values are.
    Goalkeeper,
    /// CA / PA / Current Reputation failed the struct sanity check
    /// (`ca == 0 || pa == 0 || ca > pa || pa > 200 || current_rep > 10_000`).
    AbilityOutOfRange,
    /// Eligible outfield player, but no tier (T3 -> T2 -> T1) matched.
    NoTierMatched,
}

/// Eligibility shared by Plan A and Plan B: goalkeepers and players whose CA / PA / Current
/// Reputation fail the sanity check are never evaluated against any tier.
#[inline]
pub fn check_star_eligibility(gk_pos: u8, ca: u16, pa: u16, current_rep: u16) -> Result<(), StarSkip> {
    // Hard goalkeeper exclusion: the position byte is never remapped by levers.cfg.
    if gk_pos >= GOALKEEPER_POS_MIN {
        return Err(StarSkip::Goalkeeper);
    }
    // Sanity-check REAL CA (+0xF68), PA (+0xF4C), and Current Reputation (+0xF66).
    if ca == 0 || pa == 0 || ca > pa || pa > MAX_STAR_ABILITY || current_rep > MAX_STAR_REPUTATION {
        return Err(StarSkip::AbilityOutOfRange);
    }
    Ok(())
}

/// Active star-flair runtime mode controlled by `star_flair_mode` in `levers.cfg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StarFlairMode {
    /// Disabled (100% vanilla star-flair behavior).
    #[default]
    Off,
    /// Plan A only (`GAME_MATCH_BUILDER::vtable[20]`; vanilla `eff_flair <= 50` ceiling).
    PlanA,
    /// Plan A + Plan B dual-track (`B-2 pressing` primary + `B-1 commentary` watched safety net).
    PlanBAuto,
    /// Plan A + Plan B-2 only (`MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]`).
    PlanB2Pressing,
    /// Plan A + Plan B-1 only (`COMMENTARY_SYSTEM::vtable[4]`, watched matches only).
    PlanB1Commentary,
}

impl StarFlairMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::PlanA => "plan_a",
            Self::PlanBAuto => "plan_b_auto",
            Self::PlanB2Pressing => "plan_b2",
            Self::PlanB1Commentary => "plan_b1",
        }
    }

    pub fn parse_token(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "disabled" | "none" => Some(Self::Off),
            "plan_a" | "plana" | "a" => Some(Self::PlanA),
            "plan_b_auto" | "plan_b" | "planb" | "b" | "auto" => Some(Self::PlanBAuto),
            "plan_b2" | "b2" | "pressing" => Some(Self::PlanB2Pressing),
            "plan_b1" | "b1" | "commentary" => Some(Self::PlanB1Commentary),
            _ => None,
        }
    }

    #[inline]
    pub fn is_enabled(self) -> bool {
        !matches!(self, Self::Off)
    }

    #[inline]
    pub fn uses_plan_b2(self) -> bool {
        matches!(self, Self::PlanBAuto | Self::PlanB2Pressing)
    }

    #[inline]
    pub fn uses_plan_b1(self) -> bool {
        matches!(self, Self::PlanBAuto | Self::PlanB1Commentary)
    }

    #[inline]
    pub fn uses_plan_b(self) -> bool {
        self.uses_plan_b2() || self.uses_plan_b1()
    }
}

/// Star-tier eligibility thresholds and Plan A / Plan B targets for one tier (`T1`, `T2`, or `T3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarTierRule {
    /// Minimum Current Ability (`playing_data + 0xF68`, `0..=200`).
    pub min_ca: u16,
    /// Minimum Current Reputation (`playing_data + 0xF66`, `0..=10000`).
    pub min_reputation: u16,
    /// `true` = `CA >= min_ca && Rep >= min_reputation`; `false` = `CA >= min_ca || Rep >= min_reputation`.
    pub require_both_ca_rep: bool,
    /// Minimum pre-remap raw Flair (`playing_data + 0x1C9`, `0..=100`).
    pub min_flair_raw: u8,
    /// Minimum pre-remap raw Technique (`playing_data + 0x1C6`, `0..=100`).
    pub min_technique_raw: u8,
    /// Signed `i8` live Flair floor applied in Plan A (`0..=100`; `0` = disabled).
    pub flair_floor: u8,
    /// Target `eff_flair (+0x2280)` applied in Plan B (`0..=100`; `0` = disabled).
    pub plan_b_eff_flair: i32,
    /// Subset of `PMtt | PMok | PMoo | PMro` dynamically granted for this match only.
    pub ppm_mask: u64,
}

impl StarTierRule {
    pub const DEFAULT_T1: Self = Self {
        min_ca: 145,
        min_reputation: 6500,
        require_both_ca_rep: false,
        min_flair_raw: 75,
        min_technique_raw: 75,
        flair_floor: 80,
        plan_b_eff_flair: 45,
        ppm_mask: 0,
    };

    pub const DEFAULT_T2: Self = Self {
        min_ca: 158,
        min_reputation: 7200,
        require_both_ca_rep: true,
        min_flair_raw: 82,
        min_technique_raw: 80,
        flair_floor: 88,
        plan_b_eff_flair: 65,
        ppm_mask: PPM_BIT_PMTT | PPM_BIT_PMOO,
    };

    pub const DEFAULT_T3: Self = Self {
        min_ca: 170,
        min_reputation: 8200,
        require_both_ca_rep: true,
        min_flair_raw: 88,
        min_technique_raw: 85,
        flair_floor: 98,
        plan_b_eff_flair: 90,
        ppm_mask: PPM_BIT_PMTT | PPM_BIT_PMOK | PPM_BIT_PMOO,
    };

    /// CA / Current Reputation gate shared by Plan A and Plan B (`and` / `or` comparator).
    #[inline]
    fn ca_rep_matches(&self, ca: u16, current_rep: u16) -> bool {
        if self.require_both_ca_rep {
            ca >= self.min_ca && current_rep >= self.min_reputation
        } else {
            ca >= self.min_ca || current_rep >= self.min_reputation
        }
    }

    /// Plan A match for this tier, strictly on PRE-remap raw Flair / Technique (unsigned).
    #[inline]
    pub fn matches_plan_a(&self, vflair: u8, vtech: u8, ca: u16, current_rep: u16) -> bool {
        if vflair < self.min_flair_raw || vtech < self.min_technique_raw {
            return false;
        }
        self.ca_rep_matches(ca, current_rep)
    }

    /// Stateless Plan B match for this tier on the SIGNED live Flair and PPM mask as they stand
    /// after Plan A (Technique is never read).
    #[inline]
    pub fn matches_plan_b(&self, ca: u16, current_rep: u16, flair_signed: i8, ppm: u64) -> bool {
        if self.plan_b_eff_flair <= 0 {
            return false;
        }
        // Compare against the smaller of `min_flair_raw` and `flair_floor` (when floor > 0)
        // so Plan A's `.pkm`-preserved Flair byte always satisfies Plan B statelessly without
        // ever reading `+0x4A6` (Technique).
        let req_flair = if self.flair_floor > 0 {
            self.min_flair_raw.min(self.flair_floor)
        } else {
            self.min_flair_raw
        }
        .min(100) as i8;
        if flair_signed < req_flair {
            return false;
        }
        if (self.ppm_mask & PPM_BIT_PMTT) != 0 && (ppm & PPM_BIT_PMTT) == 0 {
            return false;
        }
        self.ca_rep_matches(ca, current_rep)
    }

    /// Plan A effect of this tier on a matched player: returns `(live_flair, ppm)` after the
    /// signed `i8` Flair floor (`<= 100`; `0` = disabled) and the match-scoped PPM grant
    /// (only bits inside [`ALLOWED_STAR_PPM_MASK`]).
    #[inline]
    pub fn plan_a_effect(&self, live_flair: i8, ppm: u64) -> (i8, u64) {
        let new_ppm = ppm | (self.ppm_mask & ALLOWED_STAR_PPM_MASK);
        // Signed i8 comparison: handles negative live Flair produced by levers.cfg remaps.
        let flair_floor = self.flair_floor.min(100) as i8;
        let new_flair = if flair_floor > 0 && live_flair < flair_floor {
            flair_floor
        } else {
            live_flair
        };
        (new_flair, new_ppm)
    }

    /// Plan B `eff_flair` target of this tier, clamped to `1..=MAX_SAFE_STAR_EFF_FLAIR`.
    #[inline]
    pub fn plan_b_target_eff(&self) -> i32 {
        self.plan_b_eff_flair.clamp(1, MAX_SAFE_STAR_EFF_FLAIR)
    }

    pub fn format_ppm_tokens(&self) -> String {
        let mut names = Vec::with_capacity(4);
        if (self.ppm_mask & PPM_BIT_PMTT) != 0 {
            names.push("PMtt");
        }
        if (self.ppm_mask & PPM_BIT_PMOK) != 0 {
            names.push("PMok");
        }
        if (self.ppm_mask & PPM_BIT_PMOO) != 0 {
            names.push("PMoo");
        }
        if (self.ppm_mask & PPM_BIT_PMRO) != 0 {
            names.push("PMro");
        }
        if names.is_empty() {
            "none".to_string()
        } else {
            names.join(",")
        }
    }

    pub fn format_directive(&self, tier_num: u8) -> String {
        let cmp = if self.require_both_ca_rep { "and" } else { "or" };
        format!(
            "star_flair_tier {tier_num} {} {} {cmp} {} {} {} {} {}",
            self.min_ca,
            self.min_reputation,
            self.min_flair_raw,
            self.min_technique_raw,
            self.flair_floor,
            self.plan_b_eff_flair,
            self.format_ppm_tokens()
        )
    }
}

/// Complete Star-Flair configuration embedded inside [`crate::LeverConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StarFlairConfig {
    pub mode: StarFlairMode,
    pub t1: StarTierRule,
    pub t2: StarTierRule,
    pub t3: StarTierRule,
}

impl Default for StarFlairConfig {
    fn default() -> Self {
        Self {
            mode: StarFlairMode::Off,
            t1: StarTierRule::DEFAULT_T1,
            t2: StarTierRule::DEFAULT_T2,
            t3: StarTierRule::DEFAULT_T3,
        }
    }
}

impl StarFlairConfig {
    pub fn with_mode(mode: StarFlairMode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }

    #[inline]
    pub fn is_enabled(&self) -> bool {
        self.mode.is_enabled()
    }

    pub fn is_default_off(&self) -> bool {
        *self == Self::default()
    }

    pub fn tier_mut(&mut self, tier_num: u8) -> Option<&mut StarTierRule> {
        match tier_num {
            1 => Some(&mut self.t1),
            2 => Some(&mut self.t2),
            3 => Some(&mut self.t3),
            _ => None,
        }
    }

    /// The tier ladder in evaluation order: T3 -> T2 -> T1, first match wins.
    #[inline]
    fn ladder(&self) -> [(StarTier, &StarTierRule); 3] {
        [
            (StarTier::T3, &self.t3),
            (StarTier::T2, &self.t2),
            (StarTier::T1, &self.t1),
        ]
    }

    /// Plan A tier selection (T3 -> T2 -> T1) on PRE-remap raw Flair / Technique, after the mode,
    /// goalkeeper and CA / PA / Current Reputation checks. Returns the matched tier (never
    /// [`StarTier::None`]) with its rule, or the reason nothing applies.
    pub fn select_plan_a(
        &self,
        gk_pos: u8,
        vflair: u8,
        vtech: u8,
        ca: u16,
        pa: u16,
        current_rep: u16,
    ) -> Result<(StarTier, &StarTierRule), StarSkip> {
        if !self.mode.is_enabled() {
            return Err(StarSkip::ModeDisabled);
        }
        check_star_eligibility(gk_pos, ca, pa, current_rep)?;
        self.ladder()
            .into_iter()
            .find(|(_, rule)| rule.matches_plan_a(vflair, vtech, ca, current_rep))
            .ok_or(StarSkip::NoTierMatched)
    }

    /// Plan B tier selection (T3 -> T2 -> T1) on the SIGNED live Flair and PPM mask left by
    /// Plan A, after the mode, goalkeeper and CA / PA / Current Reputation checks. Returns the
    /// matched tier (never [`StarTier::None`]) with its `eff_flair` target (`1..=100`), or the
    /// reason nothing applies.
    pub fn select_plan_b(
        &self,
        gk_pos: u8,
        flair_signed: i8,
        ppm: u64,
        ca: u16,
        pa: u16,
        current_rep: u16,
    ) -> Result<(StarTier, i32), StarSkip> {
        if !self.mode.uses_plan_b() {
            return Err(StarSkip::ModeDisabled);
        }
        check_star_eligibility(gk_pos, ca, pa, current_rep)?;
        self.ladder()
            .into_iter()
            .find(|(_, rule)| rule.matches_plan_b(ca, current_rep, flair_signed, ppm))
            .map(|(tier, rule)| (tier, rule.plan_b_target_eff()))
            .ok_or(StarSkip::NoTierMatched)
    }

    pub fn serialize_lines(&self, with_comments: bool) -> String {
        if self.is_default_off() {
            return String::new();
        }
        let mut out = String::new();
        if with_comments {
            out.push_str("\n# Star-only flair ladder (Plan A: vtable[20] <=50 | Plan B: dual vtable eff_flair <=100, rolled <=105)\n");
            out.push_str("# star_flair_mode <off|plan_a|plan_b_auto|plan_b2|plan_b1>\n");
            out.push_str("# star_flair_tier <1|2|3> <min_ca> <min_rep> <and|or> <min_vflair> <min_vtech> <flair_floor> <plan_b_eff> <none|PMtt,PMok,PMoo[,PMro]>\n");
        }
        out.push_str(&format!("star_flair_mode {}\n", self.mode.as_str()));
        out.push_str(&self.t1.format_directive(1));
        out.push('\n');
        out.push_str(&self.t2.format_directive(2));
        out.push('\n');
        out.push_str(&self.t3.format_directive(3));
        out.push('\n');
        out
    }

    pub fn validate_lang(&self, lang: Lang, errors: &mut Vec<String>, warnings: &mut Vec<String>) {
        let feature = crate::vocab::star_flair_feature_name(lang);
        for (tier, t) in [(StarTier::T1, self.t1), (StarTier::T2, self.t2), (StarTier::T3, self.t3)] {
            let tier_name = crate::vocab::star_tier_name(tier, lang).unwrap_or_default();
            // "<feature> <tier>: " in front of every diagnostic of this tier.
            let head = match lang {
                Lang::ZhTw | Lang::ZhCn | Lang::Ja => format!("{feature} {tier_name}："),
                Lang::En | Lang::Ko => format!("{feature} {tier_name}: "),
            };
            let ca = crate::vocab::game_term(crate::vocab::GameTerm::CurrentAbility, lang);
            let rep = crate::vocab::game_term(crate::vocab::GameTerm::CurrentReputation, lang);
            let flair = crate::vocab::game_term(crate::vocab::GameTerm::Flair, lang);
            let tech = crate::vocab::game_term(crate::vocab::GameTerm::Technique, lang);
            let floor = crate::vocab::mechanic_name(crate::vocab::Mechanic::BaseFlairFloor, lang);
            let target = crate::vocab::mechanic_name(crate::vocab::Mechanic::LiveFlairTarget, lang);
            if t.min_ca > MAX_STAR_ABILITY {
                errors.push(match lang {
                    Lang::ZhTw => format!("{head}最低{ca}為 {}，超出有效範圍（0–{MAX_STAR_ABILITY}）", t.min_ca),
                    Lang::ZhCn => format!("{head}最低{ca}为 {}，超出有效范围（0–{MAX_STAR_ABILITY}）", t.min_ca),
                    Lang::En => format!("{head}{ca} ({}) is out of range (0–{MAX_STAR_ABILITY}).", t.min_ca),
                    Lang::Ko => format!("{head}{ca}({}) 값이 허용 범위(0–{MAX_STAR_ABILITY})를 벗어났습니다", t.min_ca),
                    Lang::Ja => format!("{head}最低現在能力（{}）が有効範囲（0～{MAX_STAR_ABILITY}）外です", t.min_ca),
                });
            }
            if t.min_reputation > MAX_STAR_REPUTATION {
                errors.push(match lang {
                    Lang::ZhTw => format!("{head}最低{rep}為 {}，超出有效範圍（0–{MAX_STAR_REPUTATION}）", t.min_reputation),
                    Lang::ZhCn => format!("{head}最低{rep}为 {}，超出有效范围（0–{MAX_STAR_REPUTATION}）", t.min_reputation),
                    Lang::En => format!("{head}{rep} ({}) is out of range (0–{MAX_STAR_REPUTATION}).", t.min_reputation),
                    Lang::Ko => format!("{head}{rep}({}) 값이 허용 범위(0–{MAX_STAR_REPUTATION})를 벗어났습니다", t.min_reputation),
                    Lang::Ja => format!("{head}最低現在評価（{}）が有効範囲（0～{MAX_STAR_REPUTATION}）外です", t.min_reputation),
                });
            }
            if t.min_flair_raw > 100 || t.min_technique_raw > 100 || t.flair_floor > 100 {
                errors.push(match lang {
                    Lang::ZhTw => format!("{head}最低{flair}、最低{tech}與{floor}須介於 0–100"),
                    Lang::ZhCn => format!("{head}最低{flair}、最低{tech}与{floor}均须在 0–100 之间"),
                    Lang::En => format!("{head}{flair}, {tech}, and {floor} must be between 0 and 100."),
                    Lang::Ko => format!("{head}최소 {flair}, 최소 {tech}, {floor} 값은 모두 0–100 범위여야 합니다"),
                    Lang::Ja => format!("{head}{flair}・{tech}の最低値および{floor}は 0～100 の範囲で指定してください"),
                });
            }
            if !(0..=MAX_SAFE_STAR_EFF_FLAIR).contains(&t.plan_b_eff_flair) {
                errors.push(match lang {
                    Lang::ZhTw => format!("{head}{target}為 {}，超出安全範圍（0–{MAX_SAFE_STAR_EFF_FLAIR}）", t.plan_b_eff_flair),
                    Lang::ZhCn => format!("{head}{target}为 {}，超出安全范围（0–{MAX_SAFE_STAR_EFF_FLAIR}）", t.plan_b_eff_flair),
                    Lang::En => format!("{head}{target} ({}) is outside the safe range (0–{MAX_SAFE_STAR_EFF_FLAIR}).", t.plan_b_eff_flair),
                    Lang::Ko => format!("{head}{target}({}) 값이 안전 범위(0–{MAX_SAFE_STAR_EFF_FLAIR})를 벗어났습니다", t.plan_b_eff_flair),
                    Lang::Ja => format!("{head}{target}（{}）が安全範囲（0～{MAX_SAFE_STAR_EFF_FLAIR}）を超えています", t.plan_b_eff_flair),
                });
            }
            if (t.ppm_mask & !ALLOWED_STAR_PPM_MASK) != 0 {
                let traits = crate::vocab::game_term(crate::vocab::GameTerm::PlayerTraits, lang);
                errors.push(match lang {
                    Lang::ZhTw => format!("{head}含有不支援的{traits}設定"),
                    Lang::ZhCn => format!("{head}包含不支持的{traits}设置"),
                    Lang::En => format!("{head}{traits} contain unsupported entries."),
                    Lang::Ko => format!("{head}지원되지 않는 {traits} 설정이 포함되어 있습니다"),
                    Lang::Ja => format!("{head}未対応の{traits}が含まれています"),
                });
            }
            if self.is_enabled() && (t.ppm_mask & PPM_BIT_PMRO) != 0 {
                let carry = crate::vocab::player_trait_name(crate::vocab::PlayerTrait::RunsWithBallOften, lang);
                let traits = crate::vocab::game_term(crate::vocab::GameTerm::PlayerTraits, lang);
                let drib = crate::vocab::game_term(crate::vocab::GameTerm::Dribbling, lang);
                warnings.push(match lang {
                    Lang::ZhTw => format!("{head}附加了「{carry}」，這個{traits}會大幅影響 AI 的{drib}與傳球決策"),
                    Lang::ZhCn => format!("{head}附加了“{carry}”，这个{traits}会大幅影响 AI 的{drib}与传球决策"),
                    Lang::En => format!("{head}Granting \"{carry}\" strongly affects AI dribbling and passing decisions."),
                    Lang::Ko => format!("{head}'{carry}' 특성이 추가됩니다. 이 {traits}은 AI의 드리블·패스 판단에 크게 영향을 줍니다"),
                    Lang::Ja => format!("{head}「{carry}」を付与します。この{traits}は AI のドリブル・パス判断に大きく影響します"),
                });
            }
        }
    }
}

/// A rejected Star Boost directive, independent of the import language and line number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StarParseError {
    BadModeArity,
    BadArity,
    UnknownMode(String),
    InvalidTier(String),
    TierOutOfRange(u8),
    InvalidNumber { field: &'static str, value: String },
    MinCaOutOfRange(u16),
    MinRepOutOfRange(u16),
    BadComparator(String),
    RawOutOfRange { field: &'static str, value: i64, max: i32 },
    UnknownPpmToken(String),
}

fn parse_number<T: std::str::FromStr>(field: &'static str, value: &str) -> Result<T, StarParseError> {
    value.parse().map_err(|_| StarParseError::InvalidNumber { field, value: value.into() })
}

/// Parses a comma-separated PPM token list (`none` or `PMtt,PMok,PMoo,PMro`).
pub fn parse_star_ppm_tokens(raw: &str) -> Result<u64, StarParseError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") || trimmed == "0" {
        return Ok(0);
    }
    let mut mask = 0u64;
    for tok in trimmed.split(',') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        match t.to_ascii_lowercase().as_str() {
            "pmtt" => mask |= PPM_BIT_PMTT,
            "pmok" => mask |= PPM_BIT_PMOK,
            "pmoo" => mask |= PPM_BIT_PMOO,
            "pmro" => mask |= PPM_BIT_PMRO,
            _ => return Err(StarParseError::UnknownPpmToken(t.into())),
        }
    }
    Ok(mask)
}

const MAX_MIN_FLAIR_RAW: i32 = crate::ENGINE_MAX_RAW;
const MAX_MIN_TECHNIQUE_RAW: i32 = crate::ENGINE_MAX_RAW;
const MAX_FLAIR_FLOOR: i32 = crate::ENGINE_MAX_RAW;

fn parse_raw<T: std::str::FromStr + Copy + Into<i64>>(
    field: &'static str, input: &str, max: i32,
) -> Result<T, StarParseError> {
    let raw: T = parse_number(field, input)?;
    let value = raw.into();
    if !(0..=i64::from(max)).contains(&value) {
        return Err(StarParseError::RawOutOfRange { field, value, max });
    }
    Ok(raw)
}

/// Parses a `star_flair_tier` token slice (where `parts[0] == "star_flair_tier"`).
pub fn parse_star_tier_directive(parts: &[&str]) -> Result<(u8, StarTierRule), StarParseError> {
    if parts.len() != 10 {
        return Err(StarParseError::BadArity);
    }
    let tier_num = parts[1].parse::<u8>()
        .map_err(|_| StarParseError::InvalidTier(parts[1].into()))?;
    if !(1..=3).contains(&tier_num) {
        return Err(StarParseError::TierOutOfRange(tier_num));
    }
    let min_ca = parse_number::<u16>("min_ca", parts[2])?;
    if min_ca > MAX_STAR_ABILITY {
        return Err(StarParseError::MinCaOutOfRange(min_ca));
    }
    let min_reputation = parse_number::<u16>("min_rep", parts[3])?;
    if min_reputation > MAX_STAR_REPUTATION {
        return Err(StarParseError::MinRepOutOfRange(min_reputation));
    }
    let require_both_ca_rep = match parts[4].to_ascii_lowercase().as_str() {
        "and" | "both" => true,
        "or" | "either" => false,
        other => return Err(StarParseError::BadComparator(other.into())),
    };
    Ok((
        tier_num,
        StarTierRule {
            min_ca,
            min_reputation,
            require_both_ca_rep,
            min_flair_raw: parse_raw("min_vflair", parts[5], MAX_MIN_FLAIR_RAW)?,
            min_technique_raw: parse_raw("min_vtech", parts[6], MAX_MIN_TECHNIQUE_RAW)?,
            flair_floor: parse_raw("flair_floor", parts[7], MAX_FLAIR_FLOOR)?,
            plan_b_eff_flair: parse_raw("plan_b_eff", parts[8], MAX_SAFE_STAR_EFF_FLAIR)?,
            ppm_mask: parse_star_ppm_tokens(parts[9])?,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::test_support::assert_localized;

    /// One config per diagnostic kind: `(label, config, is_warning, pinned English text)`.
    fn single_diagnostic_cases() -> Vec<(&'static str, StarFlairConfig, bool, &'static str)> {
        let t1 = |edit: fn(&mut StarTierRule)| {
            let mut cfg = StarFlairConfig::default();
            edit(&mut cfg.t1);
            cfg
        };
        let mut pmro = StarFlairConfig::with_mode(StarFlairMode::PlanA);
        pmro.t2.ppm_mask |= PPM_BIT_PMRO;
        vec![
            (
                "min_ca",
                t1(|t| t.min_ca = 201),
                false,
                "Star Boost 1-Star: Current Ability (201) is out of range (0–200).",
            ),
            (
                "min_reputation",
                t1(|t| t.min_reputation = 10_001),
                false,
                "Star Boost 1-Star: Current Reputation (10001) is out of range (0–10000).",
            ),
            (
                "raw_range",
                t1(|t| t.flair_floor = 101),
                false,
                "Star Boost 1-Star: Flair, Technique, and Base Flair Floor must be between 0 and 100.",
            ),
            (
                "plan_b_eff_flair",
                t1(|t| t.plan_b_eff_flair = 101),
                false,
                "Star Boost 1-Star: Live Flair Target (101) is outside the safe range (0–100).",
            ),
            (
                "ppm_mask",
                t1(|t| t.ppm_mask = 1 << 1),
                false,
                "Star Boost 1-Star: Player Traits contain unsupported entries.",
            ),
            (
                "pmro_warning",
                pmro,
                true,
                "Star Boost 2-Star: Granting \"Runs With Ball Often\" strongly affects AI dribbling and passing decisions.",
            ),
        ]
    }

    /// Returns `(is_warning, text)` for a config built to raise exactly one diagnostic.
    fn single_diagnostic(label: &str, cfg: &StarFlairConfig, lang: Lang) -> (bool, String) {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        cfg.validate_lang(lang, &mut errors, &mut warnings);
        assert_eq!(
            errors.len() + warnings.len(),
            1,
            "[{label}] expected exactly one {lang:?} diagnostic, got errors={errors:?} warnings={warnings:?}"
        );
        match errors.pop() {
            Some(e) => (false, e),
            None => (true, warnings.remove(0)),
        }
    }

    #[test]
    fn validate_lang_english_messages_are_pinned() {
        for (label, cfg, is_warning, expected_en) in single_diagnostic_cases() {
            assert_eq!(
                single_diagnostic(label, &cfg, Lang::En),
                (is_warning, expected_en.to_string()),
                "[{label}] English text changed"
            );
        }
    }

    #[test]
    fn zh_tw_diagnostics_write_game_terms_in_traditional_characters() {
        use crate::lang::test_support::assert_traditional_zh_tw;
        for (label, cfg, _, _) in single_diagnostic_cases() {
            let (_, msg) = single_diagnostic(label, &cfg, Lang::ZhTw);
            assert_traditional_zh_tw(label, &msg);
        }
        let pinned = |label: &str| {
            let (_, cfg, _, _) = single_diagnostic_cases().into_iter().find(|c| c.0 == label).unwrap();
            single_diagnostic(label, &cfg, Lang::ZhTw).1
        };
        assert_eq!(pinned("ppm_mask"), "明星加成 一星：含有不支援的球員習慣設定");
        assert_eq!(
            pinned("pmro_warning"),
            "明星加成 二星：附加了「經常帶球」，這個球員習慣會大幅影響 AI 的盤帶與傳球決策"
        );
    }

    #[test]
    fn diagnostics_name_the_star_tier_and_the_trait_never_the_codes() {
        use crate::vocab::{PlayerTrait, player_trait_name, star_flair_feature_name, star_tier_name};
        for (label, cfg, _, _) in single_diagnostic_cases() {
            let tier = if label == "pmro_warning" { StarTier::T2 } else { StarTier::T1 };
            for lang in Lang::ALL {
                let (_, msg) = single_diagnostic(label, &cfg, lang);
                assert!(msg.starts_with(star_flair_feature_name(lang)), "[{label}] {lang:?}: {msg}");
                assert!(msg.contains(star_tier_name(tier, lang).unwrap()), "[{label}] {lang:?}: {msg}");
                for code in [
                    "star_flair T",
                    "T1",
                    "T2",
                    "T3",
                    "PMro",
                    "bit ",
                    "bit(",
                    "位元",
                    "비트",
                    "ビット",
                    "min_ca",
                    "min_reputation",
                    "raw Flair",
                    "plan_b",
                    "Flair_rolled",
                    "0x",
                    "ppm_mask",
                ] {
                    assert!(!msg.contains(code), "[{label}] {lang:?} shows {code}: {msg}");
                }
                if lang == Lang::ZhCn {
                    assert!(!msg.contains('「') && !msg.contains('」'), "[{label}] zh-CN corner quotes: {msg}");
                }
                if label == "pmro_warning" {
                    let carry = player_trait_name(PlayerTrait::RunsWithBallOften, lang);
                    assert!(msg.contains(carry), "[{label}] {lang:?}: {msg}");
                }
            }
        }
    }

    #[test]
    fn validate_lang_localizes_every_diagnostic_in_all_five_languages() {
        for (label, cfg, is_warning, _) in single_diagnostic_cases() {
            assert_localized(label, |lang| {
                let (got_warning, msg) = single_diagnostic(label, &cfg, lang);
                assert_eq!(got_warning, is_warning, "[{label}] severity differs in {lang:?}");
                msg
            });
        }
    }

    // ---- Tier predicates shared by the native hook and the preview ----

    #[test]
    fn plan_a_rule_thresholds_are_inclusive_and_off_by_one_misses() {
        // T1 default: CA 145 OR Rep 6500, raw Flair 75, raw Technique 75.
        let t1 = StarTierRule::DEFAULT_T1;
        assert!(t1.matches_plan_a(75, 75, 145, 6500));
        assert!(!t1.matches_plan_a(74, 75, 145, 6500), "Flair one below");
        assert!(!t1.matches_plan_a(75, 74, 145, 6500), "Technique one below");
        // "or": either side alone is enough, both one below is not.
        assert!(t1.matches_plan_a(75, 75, 145, 0));
        assert!(t1.matches_plan_a(75, 75, 144, 6500));
        assert!(!t1.matches_plan_a(75, 75, 144, 6499));

        // T2 default: CA 158 AND Rep 7200, raw Flair 82, raw Technique 80.
        let t2 = StarTierRule::DEFAULT_T2;
        assert!(t2.matches_plan_a(82, 80, 158, 7200));
        assert!(!t2.matches_plan_a(82, 80, 157, 7200), "CA one below");
        assert!(!t2.matches_plan_a(82, 80, 158, 7199), "Rep one below");
        assert!(!t2.matches_plan_a(81, 80, 158, 7200), "Flair one below");
        assert!(!t2.matches_plan_a(82, 79, 158, 7200), "Technique one below");

        // The same thresholds with the comparator flipped.
        let t2_or = StarTierRule {
            require_both_ca_rep: false,
            ..t2
        };
        assert!(t2_or.matches_plan_a(82, 80, 157, 7200));
        assert!(t2_or.matches_plan_a(82, 80, 158, 7199));
        assert!(!t2_or.matches_plan_a(82, 80, 157, 7199));
        let t1_and = StarTierRule {
            require_both_ca_rep: true,
            ..t1
        };
        assert!(t1_and.matches_plan_a(75, 75, 145, 6500));
        assert!(!t1_and.matches_plan_a(75, 75, 145, 6499));
        assert!(!t1_and.matches_plan_a(75, 75, 144, 6500));
    }

    #[test]
    fn plan_a_selection_walks_t3_then_t2_then_t1() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::PlanA);
        let tier = |vflair, vtech, ca, pa, rep| {
            cfg.select_plan_a(1, vflair, vtech, ca, pa, rep).map(|(t, _)| t)
        };
        // Exactly on every T3 threshold: T3 wins although T2 and T1 match too.
        assert_eq!(tier(88, 85, 170, 170, 8200), Ok(StarTier::T3));
        // One below a T3 threshold falls through to T2, never straight to T1.
        assert_eq!(tier(87, 85, 170, 170, 8200), Ok(StarTier::T2));
        assert_eq!(tier(88, 84, 170, 170, 8200), Ok(StarTier::T2));
        assert_eq!(tier(88, 85, 169, 170, 8200), Ok(StarTier::T2));
        assert_eq!(tier(88, 85, 170, 170, 8199), Ok(StarTier::T2));
        // One below a T2 threshold falls through to T1.
        assert_eq!(tier(82, 80, 158, 160, 7200), Ok(StarTier::T2));
        assert_eq!(tier(81, 80, 158, 160, 7200), Ok(StarTier::T1));
        assert_eq!(tier(82, 80, 157, 160, 7200), Ok(StarTier::T1));
        // Below T1 on both CA and Rep: eligible, but no tier.
        assert_eq!(tier(75, 75, 145, 150, 0), Ok(StarTier::T1));
        assert_eq!(tier(75, 75, 144, 150, 6499), Err(StarSkip::NoTierMatched));
        assert_eq!(tier(74, 75, 145, 150, 6500), Err(StarSkip::NoTierMatched));

        // The returned rule is the matched tier's own rule.
        let (_, rule) = cfg.select_plan_a(1, 88, 85, 170, 170, 8200).expect("T3");
        assert_eq!(*rule, cfg.t3);
        let (_, rule) = cfg.select_plan_a(1, 75, 75, 145, 150, 0).expect("T1");
        assert_eq!(*rule, cfg.t1);
    }

    #[test]
    fn selection_excludes_goalkeepers_insane_abilities_and_disabled_modes() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::PlanBAuto);
        let a = |gk, ca, pa, rep| cfg.select_plan_a(gk, 95, 95, ca, pa, rep).map(|(t, _)| t);
        let b = |gk, ca, pa, rep| {
            cfg.select_plan_b(gk, 98, PPM_BIT_PMTT, ca, pa, rep).map(|(t, _)| t)
        };

        // Positive twin for everything below.
        assert_eq!(a(1, 190, 195, 9200), Ok(StarTier::T3));
        assert_eq!(b(1, 190, 195, 9200), Ok(StarTier::T3));

        // Goalkeeper: rating 14 still plays outfield, 15 and above never qualifies.
        assert_eq!(a(14, 190, 195, 9200), Ok(StarTier::T3));
        assert_eq!(b(14, 190, 195, 9200), Ok(StarTier::T3));
        for gk in [15, 16, 20] {
            assert_eq!(a(gk, 190, 195, 9200), Err(StarSkip::Goalkeeper), "gk_pos={gk}");
            assert_eq!(b(gk, 190, 195, 9200), Err(StarSkip::Goalkeeper), "gk_pos={gk}");
        }

        // CA == PA is fine; CA > PA is a corrupt struct.
        assert_eq!(a(1, 195, 195, 9200), Ok(StarTier::T3));
        assert_eq!(a(1, 196, 195, 9200), Err(StarSkip::AbilityOutOfRange));
        assert_eq!(b(1, 196, 195, 9200), Err(StarSkip::AbilityOutOfRange));
        // PA 200 is the ceiling.
        assert_eq!(a(1, 200, 200, 9200), Ok(StarTier::T3));
        assert_eq!(a(1, 200, 201, 9200), Err(StarSkip::AbilityOutOfRange));
        assert_eq!(b(1, 200, 201, 9200), Err(StarSkip::AbilityOutOfRange));
        // Zero CA or PA.
        assert_eq!(a(1, 0, 195, 9200), Err(StarSkip::AbilityOutOfRange));
        assert_eq!(a(1, 190, 0, 9200), Err(StarSkip::AbilityOutOfRange));
        assert_eq!(b(1, 0, 195, 9200), Err(StarSkip::AbilityOutOfRange));
        // Reputation 10000 is the ceiling.
        assert_eq!(a(1, 190, 195, 10_000), Ok(StarTier::T3));
        assert_eq!(a(1, 190, 195, 10_001), Err(StarSkip::AbilityOutOfRange));
        assert_eq!(b(1, 190, 195, 10_000), Ok(StarTier::T3));
        assert_eq!(b(1, 190, 195, 10_001), Err(StarSkip::AbilityOutOfRange));

        assert_eq!(check_star_eligibility(14, 195, 195, 10_000), Ok(()));
        assert_eq!(check_star_eligibility(15, 195, 195, 10_000), Err(StarSkip::Goalkeeper));
        // A goalkeeper with a corrupt struct is reported as a goalkeeper first.
        assert_eq!(check_star_eligibility(20, 0, 0, 20_000), Err(StarSkip::Goalkeeper));

        // Modes: `off` disables both stages; `plan_a` has no Plan B stage; every Plan B mode has both.
        let off = StarFlairConfig::default();
        assert_eq!(
            off.select_plan_a(1, 95, 95, 190, 195, 9200).map(|(t, _)| t),
            Err(StarSkip::ModeDisabled)
        );
        assert_eq!(
            off.select_plan_b(1, 98, PPM_BIT_PMTT, 190, 195, 9200),
            Err(StarSkip::ModeDisabled)
        );
        let only_a = StarFlairConfig::with_mode(StarFlairMode::PlanA);
        assert_eq!(
            only_a.select_plan_a(1, 95, 95, 190, 195, 9200).map(|(t, _)| t),
            Ok(StarTier::T3)
        );
        assert_eq!(
            only_a.select_plan_b(1, 98, PPM_BIT_PMTT, 190, 195, 9200),
            Err(StarSkip::ModeDisabled)
        );
        for mode in [
            StarFlairMode::PlanBAuto,
            StarFlairMode::PlanB2Pressing,
            StarFlairMode::PlanB1Commentary,
        ] {
            let cfg = StarFlairConfig::with_mode(mode);
            assert_eq!(
                cfg.select_plan_b(1, 98, PPM_BIT_PMTT, 190, 195, 9200),
                Ok((StarTier::T3, 90)),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn plan_b_rule_reads_signed_flair_ppm_and_ignores_technique() {
        // T3 default: min_flair_raw 88, flair_floor 98 -> required signed Flair = min(88, 98) = 88.
        let t3 = StarTierRule::DEFAULT_T3;
        assert!(t3.matches_plan_b(170, 8200, 88, PPM_BIT_PMTT));
        assert!(!t3.matches_plan_b(170, 8200, 87, PPM_BIT_PMTT), "Flair one below");
        assert!(!t3.matches_plan_b(169, 8200, 88, PPM_BIT_PMTT), "CA one below (and)");
        assert!(!t3.matches_plan_b(170, 8199, 88, PPM_BIT_PMTT), "Rep one below (and)");
        // A tier that grants PMtt only matches players who hold PMtt by the time Plan B runs.
        assert!(!t3.matches_plan_b(170, 8200, 88, 0));
        assert!(!t3.matches_plan_b(170, 8200, 88, PPM_BIT_PMOK | PPM_BIT_PMOO));
        // A tier without PMtt in its mask does not ask for it.
        let t1 = StarTierRule::DEFAULT_T1;
        assert!(t1.matches_plan_b(145, 0, 75, 0));
        assert!(t1.matches_plan_b(0, 6500, 75, 0));
        assert!(!t1.matches_plan_b(144, 6499, 75, 0));

        // Negative signed live Flair (levers.cfg remap without a Plan A floor) never matches.
        assert!(!t1.matches_plan_b(200, 10_000, -1, 0));
        assert!(!t1.matches_plan_b(200, 10_000, -128, 0));

        // A floor below min_flair_raw lowers the requirement to the floor...
        let low_floor = StarTierRule {
            flair_floor: 60,
            ..t1
        };
        assert!(low_floor.matches_plan_b(145, 0, 60, 0));
        assert!(!low_floor.matches_plan_b(145, 0, 59, 0));
        // ...while flair_floor = 0 (floor disabled) falls back to min_flair_raw, not to 0.
        let no_floor = StarTierRule {
            flair_floor: 0,
            ..t1
        };
        assert!(no_floor.matches_plan_b(145, 0, 75, 0));
        assert!(!no_floor.matches_plan_b(145, 0, 74, 0));

        // plan_b_eff_flair = 0 switches the tier off for Plan B.
        let b_off = StarTierRule {
            plan_b_eff_flair: 0,
            ..t1
        };
        assert!(!b_off.matches_plan_b(200, 10_000, 100, PPM_BIT_PMTT));
    }

    #[test]
    fn plan_b_selection_walks_the_ladder_and_clamps_the_target() {
        let mut cfg = StarFlairConfig::with_mode(StarFlairMode::PlanB2Pressing);
        let pick = |cfg: &StarFlairConfig, flair, ppm, ca, rep| cfg.select_plan_b(1, flair, ppm, ca, 200, rep);
        assert_eq!(pick(&cfg, 98, PPM_BIT_PMTT, 170, 8200), Ok((StarTier::T3, 90)));
        assert_eq!(pick(&cfg, 98, PPM_BIT_PMTT, 169, 8200), Ok((StarTier::T2, 65)));
        // Without PMtt neither T3 nor T2 can match; T1 (no PMtt in its mask) still does.
        assert_eq!(pick(&cfg, 98, 0, 190, 9500), Ok((StarTier::T1, 45)));
        assert_eq!(pick(&cfg, 74, PPM_BIT_PMTT, 190, 9500), Err(StarSkip::NoTierMatched));

        // A hostile target above the safe ceiling is clamped to MAX_SAFE_STAR_EFF_FLAIR.
        cfg.t3.plan_b_eff_flair = 150;
        assert_eq!(cfg.t3.plan_b_target_eff(), MAX_SAFE_STAR_EFF_FLAIR);
        assert_eq!(
            pick(&cfg, 98, PPM_BIT_PMTT, 170, 8200),
            Ok((StarTier::T3, MAX_SAFE_STAR_EFF_FLAIR))
        );
        assert_eq!(StarTierRule::DEFAULT_T1.plan_b_target_eff(), 45);
        // A Plan-B-disabled tier is skipped on the way down the ladder.
        cfg.t3.plan_b_eff_flair = 0;
        assert_eq!(pick(&cfg, 98, PPM_BIT_PMTT, 170, 8200), Ok((StarTier::T2, 65)));
    }

    #[test]
    fn plan_a_effect_applies_signed_floor_and_allowed_ppm_only() {
        let t3 = StarTierRule::DEFAULT_T3; // floor 98, PMtt | PMok | PMoo
        let grant = PPM_BIT_PMTT | PPM_BIT_PMOK | PPM_BIT_PMOO;
        // Below the floor (one below, zero, negative signed) is lifted to exactly the floor.
        assert_eq!(t3.plan_a_effect(97, 0), (98, grant));
        assert_eq!(t3.plan_a_effect(0, 0), (98, grant));
        assert_eq!(t3.plan_a_effect(-30, 0), (98, grant));
        assert_eq!(t3.plan_a_effect(-128, 0), (98, grant));
        // At or above the floor is never lowered.
        assert_eq!(t3.plan_a_effect(98, 0), (98, grant));
        assert_eq!(t3.plan_a_effect(100, 0), (100, grant));
        // Already-owned and unrelated bits are preserved.
        assert_eq!(
            t3.plan_a_effect(100, PPM_BIT_PMTT | 1),
            (100, grant | 1)
        );

        // flair_floor = 0 disables the floor, even for a negative signed live Flair.
        let no_floor = StarTierRule {
            flair_floor: 0,
            ..t3
        };
        assert_eq!(no_floor.plan_a_effect(-30, 0), (-30, grant));
        assert_eq!(no_floor.plan_a_effect(0, 0), (0, grant));

        // A hostile floor above 100 is capped at 100; bits outside the allowed mask are dropped.
        let hostile = StarTierRule {
            flair_floor: 200,
            ppm_mask: PPM_BIT_PMRO | (1 << 3) | (1 << 63),
            ..t3
        };
        assert_eq!(hostile.plan_a_effect(50, 0), (100, PPM_BIT_PMRO));
        assert_eq!(hostile.plan_a_effect(127, 0), (127, PPM_BIT_PMRO));
    }
}
