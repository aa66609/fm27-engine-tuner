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
        for (tier_num, t) in [(1u8, self.t1), (2u8, self.t2), (3u8, self.t3)] {
            if t.min_ca > 200 {
                errors.push(match lang {
                    Lang::ZhTw => format!("star_flair T{tier_num} min_ca={} 超出合法範圍 (0–200)", t.min_ca),
                    Lang::ZhCn => format!("star_flair T{tier_num} min_ca={} 超出合法范围 (0–200)", t.min_ca),
                    Lang::En => format!("star_flair T{tier_num} min_ca={} is outside valid range (0–200)", t.min_ca),
                    Lang::Ko => format!("star_flair T{tier_num} min_ca={} 값이 허용 범위(0–200)를 벗어났습니다", t.min_ca),
                    Lang::Ja => format!("star_flair T{tier_num} min_ca={} が有効範囲（0–200）外です", t.min_ca),
                });
            }
            if t.min_reputation > 10_000 {
                errors.push(match lang {
                    Lang::ZhTw => format!("star_flair T{tier_num} min_reputation={} 超出合法範圍 (0–10000)", t.min_reputation),
                    Lang::ZhCn => format!("star_flair T{tier_num} min_reputation={} 超出合法范围 (0–10000)", t.min_reputation),
                    Lang::En => format!("star_flair T{tier_num} min_reputation={} is outside valid range (0–10000)", t.min_reputation),
                    Lang::Ko => format!("star_flair T{tier_num} min_reputation={} 값이 허용 범위(0–10000)를 벗어났습니다", t.min_reputation),
                    Lang::Ja => format!("star_flair T{tier_num} min_reputation={} が有効範囲（0–10000）外です", t.min_reputation),
                });
            }
            if t.min_flair_raw > 100 || t.min_technique_raw > 100 || t.flair_floor > 100 {
                errors.push(match lang {
                    Lang::ZhTw => format!("star_flair T{tier_num} raw Flair/Technique/floor 須介於 0–100"),
                    Lang::ZhCn => format!("star_flair T{tier_num} raw Flair/Technique/floor 须介于 0–100"),
                    Lang::En => format!("star_flair T{tier_num} raw Flair/Technique/floor must be in 0–100"),
                    Lang::Ko => format!("star_flair T{tier_num} raw Flair/Technique/floor 값은 0–100 범위여야 합니다"),
                    Lang::Ja => format!("star_flair T{tier_num} raw Flair/Technique/floor は 0–100 の範囲で指定してください"),
                });
            }
            if !(0..=MAX_SAFE_STAR_EFF_FLAIR).contains(&t.plan_b_eff_flair) {
                errors.push(match lang {
                    Lang::ZhTw => format!(
                        "star_flair T{tier_num} plan_b_eff_flair={} 超出安全上限 (0–{MAX_SAFE_STAR_EFF_FLAIR}；避免 Flair_rolled >= 120 觸發負號溢位)",
                        t.plan_b_eff_flair
                    ),
                    Lang::ZhCn => format!(
                        "star_flair T{tier_num} plan_b_eff_flair={} 超出安全上限 (0–{MAX_SAFE_STAR_EFF_FLAIR}；避免 Flair_rolled >= 120 触发负号溢出)",
                        t.plan_b_eff_flair
                    ),
                    Lang::En => format!(
                        "star_flair T{tier_num} plan_b_eff_flair={} exceeds safe range (0–{MAX_SAFE_STAR_EFF_FLAIR}; Flair_rolled >= 120 overflows 0x184778350)",
                        t.plan_b_eff_flair
                    ),
                    Lang::Ko => format!(
                        "star_flair T{tier_num} plan_b_eff_flair={} 값이 안전 범위(0–{MAX_SAFE_STAR_EFF_FLAIR}; Flair_rolled >= 120이면 0x184778350에서 오버플로 발생)를 벗어났습니다",
                        t.plan_b_eff_flair
                    ),
                    Lang::Ja => format!(
                        "star_flair T{tier_num} plan_b_eff_flair={} が安全範囲（0–{MAX_SAFE_STAR_EFF_FLAIR}；Flair_rolled >= 120 は 0x184778350 でオーバーフロー）を超えています",
                        t.plan_b_eff_flair
                    ),
                });
            }
            if (t.ppm_mask & !ALLOWED_STAR_PPM_MASK) != 0 {
                errors.push(match lang {
                    Lang::ZhTw => format!("star_flair T{tier_num} ppm_mask {:#x} 含有不支援的 PPM 位元", t.ppm_mask),
                    Lang::ZhCn => format!("star_flair T{tier_num} ppm_mask {:#x} 含有不支持的 PPM 位", t.ppm_mask),
                    Lang::En => format!("star_flair T{tier_num} ppm_mask {:#x} contains unsupported PPM bit(s)", t.ppm_mask),
                    Lang::Ko => format!("star_flair T{tier_num} ppm_mask {:#x}에 지원되지 않는 PPM 비트가 포함되어 있습니다", t.ppm_mask),
                    Lang::Ja => format!("star_flair T{tier_num} ppm_mask {:#x} に未対応の PPM ビットが含まれています", t.ppm_mask),
                });
            }
            if self.is_enabled() && (t.ppm_mask & PPM_BIT_PMRO) != 0 {
                warnings.push(match lang {
                    Lang::ZhTw => format!("star_flair T{tier_num} 啟用了 PMro (bit 51)，此習慣會影響 4+ 處 AI 盤帶與傳球決策"),
                    Lang::ZhCn => format!("star_flair T{tier_num} 启用了 PMro (bit 51)，此习惯会影响 4+ 处 AI 盘带与传球决策"),
                    Lang::En => format!("star_flair T{tier_num} enables PMro (bit 51), which modifies 4+ AI dribble/pass consumers"),
                    Lang::Ko => format!("star_flair T{tier_num}에서 PMro(bit 51)가 활성화되었습니다. 이 습관은 4곳 이상의 AI 드리블/패스 판단에 영향을 줍니다"),
                    Lang::Ja => format!("star_flair T{tier_num} で PMro（bit 51）が有効です。この特性は 4 か所以上の AI ドリブル／パス判断に影響します"),
                });
            }
        }
    }
}

/// Parses a comma-separated PPM token list (`none` or `PMtt,PMok,PMoo,PMro`).
pub fn parse_star_ppm_tokens(raw: &str) -> Result<u64, String> {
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
            other => return Err(format!("unknown star_flair PPM token \"{other}\" (allowed: none, PMtt, PMok, PMoo, PMro)")),
        }
    }
    Ok(mask)
}

/// Parses a `star_flair_tier` token slice (where `parts[0] == "star_flair_tier"`).
pub fn parse_star_tier_directive(parts: &[&str]) -> Result<(u8, StarTierRule), String> {
    if parts.len() != 10 {
        return Err(
            "expected `star_flair_tier <1|2|3> <min_ca> <min_rep> <and|or> <min_vflair> <min_vtech> <flair_floor> <plan_b_eff> <none|PMtt,PMok,PMoo[,PMro]>`".to_string()
        );
    }
    let tier_num = parts[1]
        .parse::<u8>()
        .map_err(|_| format!("tier \"{}\" must be 1, 2, or 3", parts[1]))?;
    if !(1..=3).contains(&tier_num) {
        return Err(format!("tier {tier_num} out of range (expected 1, 2, or 3)"));
    }
    let min_ca = parts[2]
        .parse::<u16>()
        .map_err(|_| format!("min_ca \"{}\" is not an integer", parts[2]))?;
    if min_ca > 200 {
        return Err(format!("min_ca {min_ca} out of range (0..=200)"));
    }
    let min_reputation = parts[3]
        .parse::<u16>()
        .map_err(|_| format!("min_rep \"{}\" is not an integer", parts[3]))?;
    if min_reputation > 10_000 {
        return Err(format!("min_rep {min_reputation} out of range (0..=10000)"));
    }
    let require_both_ca_rep = match parts[4].to_ascii_lowercase().as_str() {
        "and" | "both" => true,
        "or" | "either" => false,
        other => return Err(format!("CA/Rep comparator \"{other}\" must be `and` or `or`")),
    };
    let min_flair_raw = parts[5]
        .parse::<u8>()
        .map_err(|_| format!("min_vflair \"{}\" is not a valid u8", parts[5]))?;
    if min_flair_raw > 100 {
        return Err(format!("min_vflair {min_flair_raw} out of range (0..=100)"));
    }
    let min_technique_raw = parts[6]
        .parse::<u8>()
        .map_err(|_| format!("min_vtech \"{}\" is not a valid u8", parts[6]))?;
    if min_technique_raw > 100 {
        return Err(format!("min_vtech {min_technique_raw} out of range (0..=100)"));
    }
    let flair_floor = parts[7]
        .parse::<u8>()
        .map_err(|_| format!("flair_floor \"{}\" is not a valid u8", parts[7]))?;
    if flair_floor > 100 {
        return Err(format!("flair_floor {flair_floor} out of range (0..=100)"));
    }
    let plan_b_eff_flair = parts[8]
        .parse::<i32>()
        .map_err(|_| format!("plan_b_eff \"{}\" is not an integer", parts[8]))?;
    if !(0..=MAX_SAFE_STAR_EFF_FLAIR).contains(&plan_b_eff_flair) {
        return Err(format!(
            "plan_b_eff {plan_b_eff_flair} out of safe range (0..={MAX_SAFE_STAR_EFF_FLAIR}; Flair_rolled >= 120 overflows 0x184778350)"
        ));
    }
    let ppm_mask = parse_star_ppm_tokens(parts[9])?;

    Ok((
        tier_num,
        StarTierRule {
            min_ca,
            min_reputation,
            require_both_ca_rep,
            min_flair_raw,
            min_technique_raw,
            flair_floor,
            plan_b_eff_flair,
            ppm_mask,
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
                "star_flair T1 min_ca=201 is outside valid range (0–200)",
            ),
            (
                "min_reputation",
                t1(|t| t.min_reputation = 10_001),
                false,
                "star_flair T1 min_reputation=10001 is outside valid range (0–10000)",
            ),
            (
                "raw_range",
                t1(|t| t.flair_floor = 101),
                false,
                "star_flair T1 raw Flair/Technique/floor must be in 0–100",
            ),
            (
                "plan_b_eff_flair",
                t1(|t| t.plan_b_eff_flair = 101),
                false,
                "star_flair T1 plan_b_eff_flair=101 exceeds safe range (0–100; Flair_rolled >= 120 overflows 0x184778350)",
            ),
            (
                "ppm_mask",
                t1(|t| t.ppm_mask = 1 << 1),
                false,
                "star_flair T1 ppm_mask 0x2 contains unsupported PPM bit(s)",
            ),
            (
                "pmro_warning",
                pmro,
                true,
                "star_flair T2 enables PMro (bit 51), which modifies 4+ AI dribble/pass consumers",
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
    fn validate_lang_localizes_every_diagnostic_in_all_five_languages() {
        for (label, cfg, is_warning, _) in single_diagnostic_cases() {
            assert_localized(label, |lang| {
                let (got_warning, msg) = single_diagnostic(label, &cfg, lang);
                assert_eq!(got_warning, is_warning, "[{label}] severity differs in {lang:?}");
                msg
            });
        }
    }
}
