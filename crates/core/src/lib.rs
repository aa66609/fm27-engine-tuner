pub mod attrs;
pub mod hero_file;
pub mod hero_mode;
pub mod lang;
pub mod panel_i18n;
pub mod presets;
pub mod preview;
pub mod star_flair;
pub mod star_flair_msg;
pub mod vocab;

pub use attrs::{
    AttrCategory, AttrMeta, Cap127Tier, ENGINE_MAX_RAW, KNOWN_ATTRS, MAX_ATTR_ID, MAX_MIX_RULES,
    MIN_ATTR_ID, PIVOT_RAW, PIVOT_TOP_RAW, attr_category, attr_en, attr_matches_query, attr_meta,
    attr_name, cap127_tier, eval_flair_inline_cf10, has_inlined_no_stage1_gea, has_preclamp_plus20,
    is_born_leader_window, is_foot_attr, is_pcg32_negative_hazard, is_role_avoid_slot,
    is_role_weighted_slot, pivot_fm_for, pivot_fm_for_bounds, pivot_raw_for, pivot_raw_for_bounds,
    supports_headroom_127, tier1b_ai_tactical_reads, tier1b_kick_velocity_bypass,
};
pub use hero_file::{
    HERO_FILE_RESERVED_UIDS, HeroBackup, HeroFileError, HeroFileFingerprint, HeroFileInvalid,
    HeroFileIoError, HeroFileIoStep, HeroFileOp, HeroFileOutcome, HeroFileSnapshot, HeroFileState,
    MAX_HERO_FILE_WAIT, MAX_HERO_NOTE_CHARS, apply_op, apply_to_config, is_reserved_hero_uid,
    read_snapshot, replace_if_unchanged,
};
pub use hero_mode::{
    ALLOWED_HERO_PPM_MASK, ALLOWED_HERO_ZONE_MASK, HERO_PPM_PMBM, HERO_PPM_PMOK, HERO_PPM_PMOO,
    HERO_PPM_PMPO, HERO_PPM_PMRO, HERO_PPM_PMTT, HERO_ZONE_CLUTCH75, HERO_ZONE_CROWD_1VN,
    HERO_ZONE_TRAILING, HEROES_CFG_FILE_NAME, HeroArchetype, HeroConfig, HeroMode, HeroParseError,
    HeroPlayerEntry,
    HeroPresetKind, HeroPresetSpec, HeroSaltLockMode, HeroValidationReport, MAX_HERO_PLAYERS,
    MAX_SAFE_HERO_DRIB_FLOOR, MAX_SAFE_HERO_FLAIR_ROLLED, MAX_SAFE_HERO_FT_FLOOR,
    MAX_SAFE_HERO_RAW_FLAIR, RECOMMENDED_HERO_PLAYERS, ResolvedHeroSpec,
};
pub use lang::Lang;
pub use presets::{BuiltinPreset, DEFAULT_REALISM_CFG};
pub use preview::{
    HeroPreview, HeroPreviewMode, HeroSkip, HeroZonePreview, PreMatchStarPreview, LiveFlairPreview, LiveFlairSkip,
    PlayerPreview, PreviewInput, PreviewMatchKind, PreviewRejected, RemapPreview, SlotPreview,
    StarStagesPreview, preview_player, preview_star_stages,
};
pub use star_flair::{
    ALLOWED_STAR_PPM_MASK, GOALKEEPER_POS_MIN, MAX_SAFE_STAR_EFF_FLAIR, MAX_SAFE_STAR_FLAIR_ROLLED,
    PPM_BIT_PMOK, PPM_BIT_PMOO, PPM_BIT_PMRO, PPM_BIT_PMTT, STAR_ATTR_IDX_FLAIR,
    STAR_ATTR_IDX_GK_POS, STAR_ATTR_IDX_TECHNIQUE, StarFlairConfig, StarFlairMode, StarSkip,
    StarTier, StarTierRule, check_star_eligibility,
};

use star_flair_msg::StarParseError;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq)]
pub struct MixTerm {
    pub src: i32,
    pub weight: f64,
}

/// Backwards-compatible alias for GUI code referencing `MixEntry`.
pub type MixEntry = MixTerm;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RemapRule {
    pub a: f64,
    pub b: f64,
    pub lo: i32,
    pub hi: i32,
}

impl Default for RemapRule {
    fn default() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            lo: 1,
            hi: 100,
        }
    }
}

impl RemapRule {
    /// Unclamped fixed point of the linear rule, if well-defined on FM 1..=20.
    pub fn effective_pivot_raw(&self) -> Option<f64> {
        if (self.a - 1.0).abs() <= 1e-4 {
            return None;
        }
        let p = self.b / (1.0 - self.a);
        (p.is_finite() && (5.0..=100.0).contains(&p)).then_some(p)
    }

    pub fn is_approx_eq(&self, other: &Self) -> bool {
        (self.a - other.a).abs() < 1e-3
            && (self.b - other.b).abs() < 2e-2
            && self.lo == other.lo
            && self.hi == other.hi
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChannelRule {
    pub mixes: Vec<MixTerm>,
    pub remap: Option<RemapRule>,
}

/// Backwards-compatible alias for GUI code referencing `ChannelConfig`.
pub type ChannelConfig = ChannelRule;

/// Tolerance for comparing serialized mix weights (matches `fmt_float`'s 6-decimal resolution
/// while catching `<= 0.001` Hamilton normalization deltas such as `0.5005 -> 0.500` or
/// `0.813 -> 0.812`).
const MIX_WEIGHT_EQ_EPS: f64 = 1e-6;
const MAX_FM12_HEADROOM_A: f64 = 1.675; // (127.0 - 60.0) / 40.0
const DEFAULT_HEADROOM_RULE: RemapRule = RemapRule {
    a: MAX_FM12_HEADROOM_A,
    b: -40.5, // 60.0 * (1.0 - 1.675) -> FM 12 = 60, FM 20 = 127, FM 1 = -27
    lo: -27,
    hi: 127,
};

impl ChannelRule {
    pub fn is_empty(&self) -> bool {
        self.mixes.is_empty() && self.remap.is_none()
    }

    pub fn mix_weight_sum(&self) -> f64 {
        self.mixes.iter().map(|m| m.weight).sum()
    }

    /// Normalizes mix weights proportionally so their sum equals `1.000` using Largest Remainder
    /// (Hamilton) apportionment in integer thousandths (`total = 1000`).
    /// Returns `false` if the channel has no mixes, contains non-finite weights, or has no
    /// positive weight sum.
    pub fn normalize_mixes(&mut self) -> bool {
        normalize_mix_terms(&mut self.mixes)
    }

    pub fn is_approx_eq(&self, other: &Self) -> bool {
        if self.mixes.len() != other.mixes.len() {
            return false;
        }
        for (a, b) in self.mixes.iter().zip(other.mixes.iter()) {
            if a.src != b.src || (a.weight - b.weight).abs() > MIX_WEIGHT_EQ_EPS {
                return false;
            }
        }
        match (&self.remap, &other.remap) {
            (None, None) => true,
            (Some(a), Some(b)) => a.is_approx_eq(b),
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PreviewLine {
    pub text: String,
    pub attr_id: Option<i32>,
}

#[derive(Debug, Clone)]
pub enum PlainDiffKind {
    Gap { from: f64, to: f64 },
    HelpShare { to_pct: f64 },
    MixWeights,
    BoundsOrPivot,
    SumWarning { sum_pct: f64 },
}

#[derive(Debug, Clone)]
pub struct PlainDiff {
    pub id: i32,
    pub kind: PlainDiffKind,
}

/// Controls which FM27 match builds receive the `levers.cfg` attribute curve (`mix` / `remap`).
///
/// It gates the mix/remap only. Star Boost (pre-match and in-match) and Hero Mode are not affected by
/// it: they act on every match under either value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchScope {
    /// Mix/remap on every `GAME_MATCH_BUILDER::vtable[20]` call (default v2.1.0 behavior:
    /// watched matches, background Full Detail AI vs AI, and non-match tactical builds).
    #[default]
    All,
    /// Mix/remap ONLY on live/watched matches (`GAME_MATCH_BUILDER::vtable[1](this) == 1 && a10 == 0`):
    /// excludes background Full Detail AI vs AI (`FIXTURE_TO_PLAY_FULL`) and non-match `mode 1..5` builds.
    WatchedOnly,
}

impl MatchScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::WatchedOnly => "watched_only",
        }
    }

    pub fn parse_token(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Self::All),
            "watched_only" => Some(Self::WatchedOnly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LeverConfig {
    /// Ordered channel IDs (preserves file appearance order; new channels append).
    pub order: Vec<i32>,
    pub channels: BTreeMap<i32, ChannelRule>,
    pub scope: MatchScope,
    pub header_note: String,
    /// Optional Star Boost pre-match gate and stateless in-match `eff_flair` breakthrough.
    pub star_flair: StarFlairConfig,
}

#[derive(Debug, Clone, Default)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub notices: Vec<String>,
    pub total_mix_lines: usize,
    pub total_remap_lines: usize,
}

impl ValidationReport {
    pub fn total_active_rules(&self) -> usize {
        self.total_mix_lines + self.total_remap_lines
    }

    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OptionCOptimizeReport {
    /// Invalid or ineffective over-100 rules repaired to `hi = 127`.
    pub upgraded_to_127: usize,
    /// Non-127 channels adapted back to safe FM 27.2.0 bounds (`hi <= 100`, `#39/#40` in `[1, 100]`, `#59/#62` `lo >= 0`).
    pub capped_to_100: usize,
    /// Mix channels whose positive weight sums were normalized to exact `1.000`.
    pub normalized_mixes: usize,
}

impl OptionCOptimizeReport {
    pub const fn total(&self) -> usize {
        self.upgraded_to_127 + self.capped_to_100 + self.normalized_mixes
    }

    pub const fn is_empty(&self) -> bool {
        self.total() == 0
    }
}

impl LeverConfig {
    /// Returns the official calibrated `Realism` preset (`R19`).
    pub fn realism() -> Self {
        Self::parse(DEFAULT_REALISM_CFG)
    }

    pub fn from_preset(preset: BuiltinPreset) -> Self {
        match preset {
            BuiltinPreset::Realism => Self::realism(),
            BuiltinPreset::VanillaPace => {
                let mut cfg = Self::realism();
                if let Some(ch) = cfg.channels.get_mut(&49) {
                    ch.mixes.clear();
                    ch.remap = Some(RemapRule::default());
                }
                if let Some(ch) = cfg.channels.get_mut(&53) {
                    ch.mixes.clear();
                    ch.remap = Some(RemapRule::default());
                }
                cfg.header_note = "FM27 Engine Tuner — Vanilla Pace & Acceleration".to_string();
                cfg
            }
            BuiltinPreset::VanillaOff => Self {
                order: Vec::new(),
                channels: BTreeMap::new(),
                scope: MatchScope::All,
                header_note: "FM27 Engine Tuner — Vanilla Off (no active rules)".to_string(),
                star_flair: StarFlairConfig::default(),
            },
        }
    }

    /// The config after switching to `preset`. A built-in preset owns only the attribute rules
    /// (`mix` / `remap`, their order and the header note). `scope` and the Star Flair settings
    /// belong to the workbench and are kept from `self`.
    pub fn with_preset_rules(&self, preset: BuiltinPreset) -> Self {
        let mut cfg = Self::from_preset(preset);
        cfg.scope = self.scope;
        cfg.star_flair = self.star_flair.clone();
        cfg
    }

    /// Permissive `levers.cfg` parser (ignores comments, blank lines, and invalid/out-of-range lines).
    pub fn parse(text: &str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut order: Vec<i32> = Vec::new();
        let mut seen: BTreeSet<i32> = BTreeSet::new();
        let mut channels: BTreeMap<i32, ChannelRule> = BTreeMap::new();
        let mut scope = MatchScope::All;
        let mut mix_count = 0usize;
        let mut header_note = "FM27 Engine Tuner — Custom".to_string();
        let mut star_flair = StarFlairConfig::default();

        for (line_idx, raw_line) in text.lines().enumerate() {
            let trimmed = raw_line.trim();
            if line_idx == 0 && trimmed.starts_with('#') {
                let note = trimmed.trim_start_matches('#').trim();
                if !note.is_empty() {
                    header_note = note.to_string();
                }
            }
            let code = trimmed.split('#').next().unwrap_or("").trim();
            if code.is_empty() {
                continue;
            }
            let parts: Vec<&str> = code.split_whitespace().collect();
            if parts.len() == 2 && parts[0] == "scope" {
                if let Some(parsed_scope) = MatchScope::parse_token(parts[1]) {
                    scope = parsed_scope;
                }
            } else if parts.len() >= 6 && parts[0] == "remap" {
                if let (Ok(attr), Ok(a), Ok(b), Ok(lo), Ok(hi)) = (
                    parts[1].parse::<i32>(),
                    parts[2].parse::<f64>(),
                    parts[3].parse::<f64>(),
                    parts[4].parse::<i32>(),
                    parts[5].parse::<i32>(),
                ) {
                    if (MIN_ATTR_ID..=MAX_ATTR_ID).contains(&attr)
                        && a.is_finite()
                        && b.is_finite()
                    {
                        if seen.insert(attr) {
                            order.push(attr);
                        }
                        let ch = channels.entry(attr).or_default();
                        ch.remap = Some(RemapRule { a, b, lo, hi });
                    }
                }
            } else if parts.len() >= 4 && parts[0] == "mix" {
                if let (Ok(dst), Ok(src), Ok(weight)) = (
                    parts[1].parse::<i32>(),
                    parts[2].parse::<i32>(),
                    parts[3].parse::<f64>(),
                ) {
                    if (MIN_ATTR_ID..=MAX_ATTR_ID).contains(&dst)
                        && (MIN_ATTR_ID..=MAX_ATTR_ID).contains(&src)
                        && weight.is_finite()
                        && mix_count < MAX_MIX_RULES
                    {
                        if seen.insert(dst) {
                            order.push(dst);
                        }
                        let ch = channels.entry(dst).or_default();
                        ch.mixes.push(MixTerm { src, weight });
                        mix_count += 1;
                    }
                }
            } else if parts.len() >= 2 && parts[0] == "star_flair_mode" {
                if let Some(mode) = StarFlairMode::parse_token(parts[1]) {
                    star_flair.mode = mode;
                }
            } else if parts.len() == 10 && parts[0] == "star_flair_tier" {
                if let Ok((tier_num, rule)) = star_flair::parse_star_tier_directive(&parts) {
                    if let Some(slot) = star_flair.tier_mut(tier_num) {
                        *slot = rule;
                    }
                }
            }
        }

        Self {
            order,
            channels,
            scope,
            header_note,
            star_flair,
        }
    }

    pub fn ensure_channel(&mut self, id: i32) -> &mut ChannelRule {
        if !self.order.contains(&id) {
            self.order.push(id);
        }
        self.channels.entry(id).or_default()
    }

    pub fn channel(&self, id: i32) -> ChannelRule {
        self.channels.get(&id).cloned().unwrap_or_default()
    }

    pub fn reset_channel_to_realism(&mut self, id: i32) {
        let base = Self::realism();
        if let Some(ch) = base.channels.get(&id) {
            if !self.order.contains(&id) {
                self.order.push(id);
            }
            self.channels.insert(id, ch.clone());
        } else {
            self.channels.remove(&id);
            self.order.retain(|&x| x != id);
        }
    }

    /// Applies global 3-axis scaling factors relative to the `Realism` baseline:
    /// - `tech_scale`: scales `(a - 1.0)` for Technical attributes with `a > 1.0`
    /// - `mental_scale`: scales `(a - 1.0)` for Mental attributes with `a > 1.0`
    /// - `speed_nerf_scale`: scales `(1.0 - a)` for attributes with `a < 1.0` (Pace & Acceleration)
    pub fn apply_macro_scales(
        &mut self,
        tech_scale: f64,
        mental_scale: f64,
        speed_nerf_scale: f64,
    ) {
        let base_cfg = Self::realism();
        for (&id, base) in &base_cfg.channels {
            let Some(ref r) = base.remap else {
                continue;
            };
            if r.a > 1.0 {
                let scale = match attr_category(id) {
                    AttrCategory::Technical => tech_scale,
                    AttrCategory::Mental => mental_scale,
                    _ => tech_scale,
                };
                let new_a = round3((1.0 + (r.a - 1.0) * scale).clamp(0.5, 4.0));
                let ch = self.ensure_channel(id);
                let (lo, hi) = ch
                    .remap
                    .as_ref()
                    .map(|cur| (cur.lo, cur.hi))
                    .unwrap_or((r.lo, r.hi));
                let use_anchor12 = hi == 127 && r.hi != 127;
                let pivot = if use_anchor12 {
                    pivot_raw_for_bounds(id, new_a, hi)
                } else {
                    r.b / (1.0 - r.a)
                };
                let new_b = if use_anchor12 {
                    round2(pivot * (1.0 - new_a))
                } else {
                    round3(pivot * (1.0 - new_a))
                };
                ch.remap = Some(RemapRule {
                    a: new_a,
                    b: new_b,
                    lo,
                    hi,
                });
            } else if r.a < 1.0 {
                let new_a = round3((1.0 - (1.0 - r.a) * speed_nerf_scale).clamp(0.3, 1.5));
                let ch = self.ensure_channel(id);
                let (lo, hi) = ch
                    .remap
                    .as_ref()
                    .map(|cur| (cur.lo, cur.hi))
                    .unwrap_or((r.lo, r.hi));
                let pivot = r.b / (1.0 - r.a);
                let new_b = round3(pivot * (1.0 - new_a));
                ch.remap = Some(RemapRule {
                    a: new_a,
                    b: new_b,
                    lo,
                    hi,
                });
            }
        }
    }

    pub fn modified_channel_count(&self, saved: &LeverConfig) -> usize {
        self.all_listed_ids()
            .into_iter()
            .filter(|&id| self.is_channel_modified_from(id, saved))
            .count()
    }

    /// Generates preview lines annotated with their owning attribute ID.
    pub fn annotated_preview_lines(&self, _saved: &LeverConfig) -> Vec<PreviewLine> {
        let mut out = Vec::new();
        for line in self.serialize().lines() {
            let trimmed = line.trim();
            let mut attr_id = None;
            let code = trimmed.split('#').next().unwrap_or("").trim();
            let parts: Vec<&str> = code.split_whitespace().collect();
            if parts.len() >= 2 && (parts[0] == "mix" || parts[0] == "remap") {
                attr_id = parts[1].parse::<i32>().ok();
            }
            out.push(PreviewLine {
                text: line.to_string(),
                attr_id,
            });
        }
        out
    }

    pub fn validate(&self) -> ValidationReport {
        self.validate_lang(Lang::En)
    }

    pub fn validate_lang(&self, lang: Lang) -> ValidationReport {
        let mut rep = ValidationReport::default();
        let mut visited = BTreeSet::new();
        let mut avoid_wrap_slots: Vec<(i32, bool)> = Vec::new();
        let mut role_neg_slots: Vec<i32> = Vec::new();

        let all_ids: Vec<i32> = self
            .order
            .iter()
            .copied()
            .chain(self.channels.keys().copied())
            .collect();

        for id in all_ids {
            if !visited.insert(id) {
                continue;
            }
            let Some(ch) = self.channels.get(&id) else {
                continue;
            };
            if ch.is_empty() {
                continue;
            }
            if !(MIN_ATTR_ID..=MAX_ATTR_ID).contains(&id) {
                rep.errors.push(match lang {
                    Lang::ZhTw => format!("屬性 ID {id} 超出合法範圍 ({MIN_ATTR_ID}–{MAX_ATTR_ID})，將被忽略"),
                    Lang::ZhCn => format!("属性 ID {id} 超出合法范围 ({MIN_ATTR_ID}–{MAX_ATTR_ID})，将被忽略"),
                    Lang::En => format!("Attribute #{id} is outside the valid range ({MIN_ATTR_ID}–{MAX_ATTR_ID}) and will be ignored"),
                    Lang::Ko => format!("능력치 ID #{id}가 허용 범위({MIN_ATTR_ID}–{MAX_ATTR_ID})를 벗어나 무시됩니다"),
                    Lang::Ja => format!("能力ID #{id} は許可範囲（{MIN_ATTR_ID}–{MAX_ATTR_ID}）外のため無視されます"),
                });
            }
            for m in &ch.mixes {
                rep.total_mix_lines += 1;
                if !(MIN_ATTR_ID..=MAX_ATTR_ID).contains(&m.src) {
                    rep.errors.push(match lang {
                        Lang::ZhTw => format!("#{id} mix 來源 ID {} 超出合法範圍 ({MIN_ATTR_ID}–{MAX_ATTR_ID})", m.src),
                        Lang::ZhCn => format!("#{id} mix 来源 ID {} 超出合法范围 ({MIN_ATTR_ID}–{MAX_ATTR_ID})", m.src),
                        Lang::En => format!("#{id} mix source #{} is outside the valid range ({MIN_ATTR_ID}–{MAX_ATTR_ID})", m.src),
                        Lang::Ko => format!("#{id} 연계 소스 #{}가 허용 범위({MIN_ATTR_ID}–{MAX_ATTR_ID})를 벗어났습니다", m.src),
                        Lang::Ja => format!("#{id} の連動元 #{} が許可範囲（{MIN_ATTR_ID}–{MAX_ATTR_ID}）外です", m.src),
                    });
                }
                if !m.weight.is_finite() || !(0.0..=2.0).contains(&m.weight) {
                    let nm = attr_name(id, lang);
                    rep.errors.push(match lang {
                        Lang::ZhTw => format!("#{id} {nm} mix 權重 {} 超出合法範圍（須在 0.0–2.0 之間）", m.weight),
                        Lang::ZhCn => format!("#{id} {nm} mix 权重 {} 超出合法范围（须在 0.0–2.0 之间）", m.weight),
                        Lang::En => format!("#{id} {nm} mix weight {} is outside the valid range (0.0–2.0)", m.weight),
                        Lang::Ko => format!("#{id} {nm} 연계 가중치 {}가 허용 범위(0.0–2.0)를 벗어났습니다", m.weight),
                        Lang::Ja => format!("#{id} {nm} の連動比率 {} が有効範囲（0.0–2.0）外です", m.weight),
                    });
                }
            }
            if !ch.mixes.is_empty() {
                let sum = ch.mix_weight_sum();
                if (sum - 1.0).abs() > 0.015 {
                    let nm = attr_name(id, lang);
                    rep.warnings.push(match lang {
                        Lang::ZhTw => format!("#{id} {nm} 融合權重總和為 {sum:.3}（建議維持 1.000）"),
                        Lang::ZhCn => format!("#{id} {nm} 融合权重总和为 {sum:.3}（建议维持 1.000）"),
                        Lang::En => format!("#{id} {nm} mix weights sum to {sum:.3} (1.000 recommended)"),
                        Lang::Ko => format!("#{id} {nm} 연계 가중치 합계가 {sum:.3}입니다 (1.000 권장)"),
                        Lang::Ja => format!("#{id} {nm} の連動合計が {sum:.3} です（1.000推奨）"),
                    });
                }
            }
            if let Some(ref r) = ch.remap {
                rep.total_remap_lines += 1;
                let nm = attr_name(id, lang);
                if !r.a.is_finite() || !r.b.is_finite() || r.a.abs() > 1000.0 || r.b.abs() > 100_000.0 {
                    rep.errors.push(match lang {
                        Lang::ZhTw => format!("#{id} {nm} 係數 (a={}, b={}) 超出合理範圍", r.a, r.b),
                        Lang::ZhCn => format!("#{id} {nm} 系数 (a={}, b={}) 超出合理范围", r.a, r.b),
                        Lang::En => format!("#{id} {nm} remap coefficients (a={}, b={}) are outside safe bounds", r.a, r.b),
                        Lang::Ko => format!("#{id} {nm} 계수 (a={}, b={})가 허용 범위를 벗어났습니다", r.a, r.b),
                        Lang::Ja => format!("#{id} {nm} の係数（a={}, b={}）が有効範囲外です", r.a, r.b),
                    });
                }
                if r.hi > 127 {
                    rep.errors.push(match lang {
                        Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 超過 127（寫回 int8_t 會溢位成負數！）", r.hi),
                        Lang::ZhCn => format!("#{id} {nm} 上限 hi={} 超过 127（写回 int8_t 会溢出成负数！）", r.hi),
                        Lang::En => format!("#{id} {nm} upper clamp hi={} exceeds 127 (would overflow int8_t!)", r.hi),
                        Lang::Ko => format!("#{id} {nm} 상한 hi={}가 127을 초과합니다 (int8_t 오버플로 위험!)", r.hi),
                        Lang::Ja => format!("#{id} {nm} の上限 hi={} が127を超えています（int8_tオーバーフロー）", r.hi),
                    });
                } else if r.hi > ENGINE_MAX_RAW {
                    match cap127_tier(id) {
                        Cap127Tier::FreshSafeOver100 => {
                            let fm20_raw = self.eval_channel_curve(id, 100.0);
                            let (_, eff) = eval_flair_inline_cf10(fm20_raw);
                            if eff > 38 {
                                rep.notices.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 已開啟上限 hi={}：戰術創造自由度 <= 15 時，滿血狀態就能實質強化發揮，且安全壓在引擎危險上限之下", r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限已设为 {}：战术创造自由度不超过 15 时，满血状态也能带来实际提升，且引擎会将其安全限制在危险上限以下", r.hi),
                                    Lang::En => format!("#{id} {nm} cap {} active: delivers a real boost even at full fitness whenever tactical Creative Freedom is 15 or lower, staying safely below the engine limit", r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한 hi={} 활성화: 전술 창의성 자유도가 15 이하일 때 최상 컨디션에서도 실제로 체감 상승이 적용되며 위험 한계 아래에서 안전하게 유지됩니다", r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {} が有効です：戦術の創造性が 15 以下なら万全時でも効果が高まり、エンジンの安全上限内に収まります", r.hi),
                                });
                            } else if r.hi < 104 {
                                rep.notices.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 目前上限 hi={} 低於 104（20 分輸出 {fm20_raw}，均衡自由度換算為 {eff}，未超過原版 38）；請將上限設為 127 並調高差距倍率讓 20 分達 104 以上，滿血才會有實際增幅", r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 当前上限 {} 低于 104（20 分仅输出 {fm20_raw}，均衡创造自由度 10 下对应 {eff}，未超过原版 38）；需将上限设为 127 并调高差距倍率让 20 分输出达到 104 以上，才会有满血提升", r.hi),
                                    Lang::En => format!("#{id} {nm} cap {} is below 104 (rating 20 reaches {fm20_raw}, balanced Creative Freedom CF=10 -> {eff}, vs. vanilla 38); raise cap to 127 and increase Gap Multiplier so rating 20 reaches >= 104 for a fresh boost", r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한 hi={}가 104 미만입니다 (20점 출력 {fm20_raw}, 기본 자유도 10 기준 {eff}, 순정 38 이하): 최상 컨디션 상승 효과를 보려면 상한을 127로 높이고 20점 출력이 104 이상이 되도록 격차 배율을 높이세요", r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {} は 104 未満です（FM 20 出力 {fm20_raw}、創造性 10 で {eff}・通常 38 以下）：万全時に効果を高めるには上限を 127 に広げ、FM 20 の出力が 104 以上になるよう実力差倍率を上げてください", r.hi),
                                });
                            } else {
                                rep.notices.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 上限已放寬至 hi={}（戰術創造自由度 <= 15 時滿血可破 100），但目前 20 分只輸出 {fm20_raw}（均衡自由度換算為 {eff}，未超過原版 38）；請調高差距倍率讓 20 分達 104 以上，滿血才會有實際增幅", r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限已放开至 {}（战术创造自由度不超过 15 时可安全超 100），但当前曲线 20 分仅输出 {fm20_raw}（均衡创造自由度 10 下对应 {eff}，未超过原版 38）；需调高差距倍率让 20 分输出达到 104 以上，才会有满血提升", r.hi),
                                    Lang::En => format!("#{id} {nm} cap {} allowed (safe above 100 when Creative Freedom is 15 or lower), but the current curve only reaches {fm20_raw} at rating 20 (balanced Creative Freedom CF=10 -> {eff}, vs. vanilla 38); raise Gap Multiplier so rating 20 reaches >= 104 for a fresh boost", r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한 hi={} 허용됨 (전술 창의성 자유도 15 이하에서 100 초과 안전): 현재 곡선은 20점 출력이 {fm20_raw}(기본 자유도 10 기준 {eff}, 순정 38 이하)에 머무르므로 최상 컨디션 상승 효과를 보려면 20점 출력이 104 이상이 되도록 격차 배율을 높이세요", r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {} は許可されています（戦術の創造性が 15 以下なら 100 超も安全）：現在のカーブでは FM 20 の出力が {fm20_raw}（創造性 10 で {eff}・通常 38 以下）止まりのため、万全時に効果を高めるには FM 20 の出力が 104 以上になるよう実力差倍率を上げてください", r.hi),
                                });
                            }
                        }
                        Cap127Tier::HeadroomRecommended => {
                            if id == 44 {
                                rep.notices.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 上限 hi={}：滿血時由引擎截斷在 100，101–{} 這段可當成護盾，專門吸收客串（-2x）與場上士氣、緊張等臨場扣分", r.hi, r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限已设为 {}：满血时引擎仍按 100 封顶，101–{} 区间用作抵消客串（-2x）与士气、紧张等临场扣分的缓冲护盾", r.hi, r.hi),
                                    Lang::En => format!("#{id} {nm} max {}: capped at 100 when fresh; the 101–{} buffer absorbs out-of-position (-2x) and in-match morale or nerves penalties", r.hi, r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한 hi={}: 최상 컨디션에서는 100으로 제한되며, 101–{} 구간이 비주포지션(-2x) 및 사기·긴장 등 경기 중 감점을 완충합니다", r.hi, r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {}：万全時は 100 で頭打ちになりますが、101–{} の余裕分がポジション適性外（-2x）や士気・緊張などの試合中ペナルティを吸収します", r.hi, r.hi),
                                });
                            } else {
                                rep.notices.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 上限 hi={}：滿血時由引擎截斷在 100，101–{} 這段可當成護盾，專門吸收比賽後段疲勞與客串扣分", r.hi, r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限已设为 {}：满血时引擎仍按 100 封顶，101–{} 区间用作比赛中重度疲劳与客串扣分的缓冲护盾", r.hi, r.hi),
                                    Lang::En => format!("#{id} {nm} max {}: capped at 100 when fresh; the 101–{} buffer absorbs fatigue and out-of-position penalties", r.hi, r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한 hi={}: 최상 컨디션에서는 100으로 제한되며, 101–{} 구간이 경기 중 피로와 비주포지션 페널티를 완충합니다", r.hi, r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {}：万全時は 100 で頭打ちになりますが、101–{} の余裕分が試合中の疲労やポジション適性外ペナルティを吸収する緩衝枠として働きます", r.hi, r.hi),
                                });
                            }
                        }
                        Cap127Tier::AvoidOver100 => {
                            if is_foot_attr(id) {
                                rep.warnings.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 超過 100（102 以上會反轉切入角度，122 以上會讓慣用腳轉身權重變負並倒轉客串扣分；請鎖在 1–100）", r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限设为 {} 超过了 100（达到 102 会反转内切角度，达到 122 会让惯用脚转身权重变负并反转客串惩罚；请保持在 1–100 之间）", r.hi),
                                    Lang::En => format!("#{id} {nm} max {} exceeds 100 (102+ inverts cut-in angles; 122+ flips strong-foot turn bias negative and inverts out-of-position penalties — keep within 1–100)", r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한(hi={})이 100을 초과합니다 (102 이상은 컷인 각도가 반전되고, 122 이상은 주발 회전 가중치가 음수가 되며 비주포지션 페널티도 뒤집힙니다. 1–100 유지 권장)", r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {} が 100 を超えています（102 以上でカットイン角度が反転し、122 以上で利き足のターン挙動や適性外ペナルティが破綻します。1–100 を推奨）", r.hi),
                                });
                            } else if is_born_leader_window(id) {
                                if r.hi >= 102 {
                                    if id == 66 {
                                        rep.warnings.push(match lang {
                                            Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 達 102 以上（超出 97–101 的「天生領袖」區間會失去領袖判定、導致場邊喊話士氣反轉，並延後 AI 疲勞換人；建議維持 hi <= 100）", r.hi),
                                            Lang::ZhCn => format!("#{id} {nm} 上限设为 {}（达到 102 以上会掉出 97–101 天生领袖区间，导致失去领袖加成、场边喊话士气反转，并推迟 AI 疲劳换人；建议将上限保持在 100 以内）", r.hi),
                                            Lang::En => format!("#{id} {nm} max {} reaches 102+ (leaving the 97–101 window strips Born Leader status, reverses touchline shout morale, and delays AI fatigue subs — keep at 100 or below)", r.hi),
                                            Lang::Ko => format!("#{id} {nm} 상한(hi={})이 102 이상입니다 (97–101 구간을 벗어나면 타고난 리더 판정이 사라지고 터치라인 외침의 사기 반응이 뒤집히며 AI 피로 교체도 늦어집니다. 상한 100 이하 권장)", r.hi),
                                            Lang::Ja => format!("#{id} {nm} の上限 {} が 102 以上です（97–101 の範囲を外れると「生粋のリーダー」判定が消え、声掛け時の士気反応が反転するうえ AI の疲労交代も遅れます。上限 100 以下を推奨）", r.hi),
                                        });
                                    } else {
                                        rep.warnings.push(match lang {
                                            Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 達 102 以上（超出 97–101 的「天生領袖」區間會失去領袖判定，並導致場邊喊話士氣反轉；建議維持 hi <= 100）", r.hi),
                                            Lang::ZhCn => format!("#{id} {nm} 上限设为 {}（达到 102 以上会掉出 97–101 天生领袖区间，导致失去领袖加成并引发场边喊话士气剧烈反转；建议将上限保持在 100 以内）", r.hi),
                                            Lang::En => format!("#{id} {nm} max {} reaches 102+ (leaving the 97–101 window strips Born Leader status and causes harsh touchline shout morale swings — keep at 100 or below)", r.hi),
                                            Lang::Ko => format!("#{id} {nm} 상한(hi={})이 102 이상입니다 (97–101 구간을 벗어나면 타고난 리더 판정이 사라지고 터치라인 외침의 사기 반응이 크게 뒤집힙니다. 상한 100 이하 권장)", r.hi),
                                            Lang::Ja => format!("#{id} {nm} の上限 {} が 102 以上です（97–101 の範囲を外れると「生粋のリーダー」判定が消え、タッチラインからの声掛け時の士気反応が大きく反転します。上限 100 以下を推奨）", r.hi),
                                        });
                                    }
                                } else {
                                    rep.notices.push(match lang {
                                        Lang::ZhTw => format!("#{id} {nm} 上限 hi=101：仍在 97–101 的「天生領袖」區間內，但滿血時同樣截斷在 100，一般建議維持 100"),
                                        Lang::ZhCn => format!("#{id} {nm} 上限为 101：仍在 97–101 天生领袖区间内，但满血时引擎会截断在 100，一般建议设为 100"),
                                        Lang::En => format!("#{id} {nm} max 101: stays inside the 97–101 Born Leader window, though fresh match ratings cap at 100 (100 recommended)"),
                                        Lang::Ko => format!("#{id} {nm} 상한 hi=101: 97–101 타고난 리더 구간 안에는 들지만 최상 컨디션에서는 100으로 제한되므로 상한 100을 권장합니다"),
                                        Lang::Ja => format!("#{id} {nm} の上限 101：97–101 の「生粋のリーダー」判定範囲内ですが、万全時は 100 で頭打ちになるため通常は 100 を推奨します"),
                                    });
                                }
                            } else if id == 53 {
                                rep.warnings.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 超過 100（滿血時仍會截斷在 100，但多出來的數值會讓 AI 戰術計算出現高達 4 倍的平方失真；建議維持 hi <= 100）", r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限设为 {} 超过了 100（满血仍会截断在 100，但超出的原始值会在 AI 战术判定中引发最高 4 倍的平方失真；建议将上限保持在 100 以内）", r.hi),
                                    Lang::En => format!("#{id} {nm} max {} exceeds 100 (capped at 100 when fresh, while values over 100 skew AI tactical checks by up to 4x — keep at 100 or below)", r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한(hi={})이 100을 초과합니다 (최상 컨디션에서는 100으로 제한되지만, 100을 넘긴 원값이 AI 전술 판정에서 최대 4배 제곱 왜곡을 일으킵니다. 상한 100 이하 권장)", r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {} が 100 を超えています（万全時は 100 で頭打ちになりますが、100 超の内部値は AI の戦術判定で最大 4 倍に大きく歪みます。上限 100 以下を推奨）", r.hi),
                                });
                            } else if matches!(id, 63 | 65) {
                                rep.warnings.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 超過 100（場上沒有實際加成，反而會拉偏 AI 的傷病預警與疲勞換人門檻；建議維持 hi <= 100）", r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限设为 {} 超过了 100（比赛中没有任何正面增益，反而会打乱 AI 的伤病预警与疲劳换人时机；建议将上限保持在 100 以内）", r.hi),
                                    Lang::En => format!("#{id} {nm} max {} exceeds 100 (gives no match benefit and skews AI injury warnings and fatigue-sub timing — keep at 100 or below)", r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한(hi={})이 100을 초과합니다 (경기 중 실질적 이점 없이 AI 부상 경고와 피로 교체 기준만 어긋납니다. 상한 100 이하 권장)", r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {} が 100 を超えています（試合上のプラス効果がないまま、AI の負傷警戒や疲労交代の基準だけをずらします。上限 100 以下を推奨）", r.hi),
                                });
                            } else {
                                rep.warnings.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 超過 100（FM 27.2.0 滿血時仍會截斷在 100，還可能讓身體對抗或 AI 判斷失衡；建議維持 hi <= 100）", r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限设为 {} 超过了 100（FM 27.2.0 满血会截断在 100，且超出部分可能引发身体对抗或 AI 判定失衡；建议将上限保持在 100 以内）", r.hi),
                                    Lang::En => format!("#{id} {nm} max {} exceeds 100 (FM 27.2.0 caps fresh ratings at 100, and values over 100 risk physical or AI side effects — keep at 100 or below)", r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한(hi={})이 100을 초과합니다 (FM 27.2.0은 최상 컨디션에서 100으로 제한되며, 100을 넘기면 신체·AI 판정이 어긋날 수 있습니다. 상한 100 이하 권장)", r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {} が 100 を超えています（FM 27.2.0 では万全時に 100 で頭打ちになり、100 超ではフィジカル挙動や AI 判定のバランスが崩れます。上限 100 以下を推奨）", r.hi),
                                });
                            }
                        }
                        Cap127Tier::FlatTopLowBenefit => {
                            if is_pcg32_negative_hazard(id) {
                                rep.warnings.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 超過 100（FM 27.2.0 滿血會卡在 100 上限，且賽前狀態擲骰會直接吃進超標原始值；建議維持 hi <= 100）", r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限设为 {} 超过了 100（比赛曲线满血会在 100 封顶，而赛前状态掷骰会直接读取未截断的原始值；建议将上限保持在 100 以内）", r.hi),
                                    Lang::En => format!("#{id} {nm} max {} exceeds 100 (FM 27.2.0 caps fresh match ratings at 100, while the pre-match form roll reads values above 100 uncapped — keep at 100 or below)", r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한(hi={})이 100을 초과합니다 (FM 27.2.0 경기 곡선은 100에서 평탄화되는 반면, 경기 전 기복 판정은 상한 없이 원값을 그대로 읽습니다. 상한 100 이하 권장)", r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {} が 100 を超えています（FM 27.2.0 の試合カーブは 100 で頭打ちになる一方、試合前の調子判定には上限なしで内部値がそのまま使われます。上限 100 以下を推奨）", r.hi),
                                });
                            } else {
                                rep.warnings.push(match lang {
                                    Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 超過 100（FM 27.2.0 滿血時會直接截斷在 100，高分球星會擠在同個天花板，也沒有護盾效果；建議壓回 100）", r.hi),
                                    Lang::ZhCn => format!("#{id} {nm} 上限设为 {} 超过了 100（FM 27.2.0 满血时会截断在 100，16–20 分容易撞顶挤在一起，且几乎没有抗疲劳／客串缓冲收益；建议将上限设回 100）", r.hi),
                                    Lang::En => format!("#{id} {nm} max {} exceeds 100 (FM 27.2.0 caps fresh ratings at 100 with little fatigue or out-of-position buffer, bunching elite players at the ceiling — keep at 100 or below)", r.hi),
                                    Lang::Ko => format!("#{id} {nm} 상한(hi={})이 100을 초과합니다 (FM 27.2.0은 최상 컨디션에서 100으로 제한해 상위 구간이 평탄화되며 피로·비주포지션 완충 이점도 거의 없습니다. 상한 100 이하 권장)", r.hi),
                                    Lang::Ja => format!("#{id} {nm} の上限 {} が 100 を超えています（FM 27.2.0 では万全時に 100 で頭打ちになり、疲労・適性外の緩衝効果も小さいため上限 100 以下を推奨）", r.hi),
                                });
                            }
                        }
                    }
                }
                if r.lo < -128 {
                    rep.errors.push(match lang {
                        Lang::ZhTw => format!("#{id} {nm} 下限 lo={} 低於 -128（超出 int8_t 範圍！）", r.lo),
                        Lang::ZhCn => format!("#{id} {nm} 下限 lo={} 低于 -128（超出 int8_t 范围！）", r.lo),
                        Lang::En => format!("#{id} {nm} lower clamp lo={} is below -128 (outside int8_t range!)", r.lo),
                        Lang::Ko => format!("#{id} {nm} 하한 lo={}가 -128 미만입니다 (int8_t 범위 초과!)", r.lo),
                        Lang::Ja => format!("#{id} {nm} の下限 lo={} が-128未満です（int8_t範囲外）", r.lo),
                    });
                } else {
                    if is_foot_attr(id) && r.lo < 1 {
                        rep.warnings.push(match lang {
                            Lang::ZhTw => format!("#{id} {nm} 下限 lo={} 低於 1（會讓踢球球速係數變負，還把客串扣分放大到 2.44 倍；請維持 lo >= 1）", r.lo),
                            Lang::ZhCn => format!("#{id} {nm} 下限设为 {} 低于 1（低于 1 会导致踢球初速算成负数，并把客串惩罚放大到 2.44 倍；请保持下限不低于 1）", r.lo),
                            Lang::En => format!("#{id} {nm} min {} is below 1 (values under 1 cause negative kick-speed scaling and multiply out-of-position penalties up to 2.44x — keep at 1 or above)", r.lo),
                            Lang::Ko => format!("#{id} {nm} 하한(lo={})이 1 미만입니다 (1 미만이면 킥 속도 배율이 음수가 되고 비주포지션 페널티가 최대 2.44배까지 커집니다. 하한 1 이상 권장)", r.lo),
                            Lang::Ja => format!("#{id} {nm} の下限 {} が 1 未満です（1 未満ではキック速度の計算がマイナスになり、適性外ペナルティも最大 2.44 倍に膨らみます。下限 1 以上を推奨）", r.lo),
                        });
                    }
                    if is_pcg32_negative_hazard(id) && r.lo < 0 {
                        rep.warnings.push(match lang {
                            Lang::ZhTw => format!("#{id} {nm} 下限 lo={} 低於 0（負數會搞壞賽前狀態擲骰，幾乎場場嚴重失常；請維持 lo >= 0）", r.lo),
                            Lang::ZhCn => format!("#{id} {nm} 下限设为 {} 低于 0（负数会破坏赛前状态掷骰，导致几乎场场触发重度失常惩罚；请保持下限不低于 0）", r.lo),
                            Lang::En => format!("#{id} {nm} min {} is below 0 (negative values break the pre-match form roll and cause severe off-day penalties in nearly every match — keep at 0 or above)", r.lo),
                            Lang::Ko => format!("#{id} {nm} 하한(lo={})이 0 미만입니다 (음수를 넣으면 경기 전 기복 판정이 망가져 거의 매 경기 심각한 부진 페널티가 걸립니다. 하한 0 이상 권장)", r.lo),
                            Lang::Ja => format!("#{id} {nm} の下限 {} が 0 未満です（マイナス値は試合前の調子判定を壊し、ほぼ毎試合で重い不調ペナルティが発生します。下限 0 以上を推奨）", r.lo),
                        });
                    }
                    if is_role_avoid_slot(id) && r.lo <= -28 {
                        let superstar_wrap = r.hi > ENGINE_MAX_RAW && r.lo <= -35;
                        avoid_wrap_slots.push((id, superstar_wrap));
                    }
                    if is_role_weighted_slot(id) && r.lo <= 0 {
                        role_neg_slots.push(id);
                    }
                }
                if r.lo > r.hi {
                    rep.errors.push(match lang {
                        Lang::ZhTw => format!("#{id} {nm} 下限 lo={} 大於上限 hi={}", r.lo, r.hi),
                        Lang::ZhCn => format!("#{id} {nm} 下限 lo={} 大于上限 hi={}", r.lo, r.hi),
                        Lang::En => format!("#{id} {nm} lower clamp lo={} exceeds upper clamp hi={}", r.lo, r.hi),
                        Lang::Ko => format!("#{id} {nm} 하한 lo={}가 상한 hi={}보다 큽니다", r.lo, r.hi),
                        Lang::Ja => format!("#{id} {nm} の下限 lo={} が上限 hi={} を上回っています", r.lo, r.hi),
                    });
                }
            }
        }

        let list_sep = match lang {
            Lang::ZhTw | Lang::ZhCn | Lang::Ja => "、",
            Lang::En | Lang::Ko => ", ",
        };

        if !avoid_wrap_slots.is_empty() {
            let list: String = avoid_wrap_slots
                .iter()
                .map(|&(id, _)| format!("#{id} {}", attr_name(id, lang)))
                .collect::<Vec<_>>()
                .join(list_sep);
            let any_superstar_wrap = avoid_wrap_slots.iter().any(|&(_, ss)| ss);
            rep.notices.push(if any_superstar_wrap {
                match lang {
                    Lang::ZhTw => format!("AI 角色評分提醒（{list}）：下限 <= -28（若同時上限 > 100 且下限 <= -35 連頂級球星也會觸發）在原版 AI 角色評分裡會發生數值溢位反轉；v2.3 引擎外掛在比賽中已自動隔離保護，若要匯出給外部工具使用請維持 lo >= -27"),
                    Lang::ZhCn => format!("AI 角色负值保护说明（{list}）：下限 ≤ −28（若同时上限 > 100 且下限 ≤ −35，连顶级球星也会受影响）在原版 AI 角色评分中会触发数值绕回异常；v2.3 引擎插件已在比赛中自动隔离 AI 角色评分，可放心使用（若导出给其他工具单独使用，建议下限保持在 −27 以上）"),
                    Lang::En => format!("Protected by AI role isolation ({list}): floors at -28 or lower (and -35 or lower with max > 100, even on top stars) overflow vanilla AI role math, so the v2.3 Match Plugin isolates AI role scoring automatically in-game (keep floors >= -27 if exporting for external tools)"),
                    Lang::Ko => format!("AI 역할 음수 보호 안내 ({list}): 하한 -28 이하(상한 100 초과 시 -35 이하는 최상급 스타도 포함)에서는 기본 AI 역할 점수 계산이 뒤집힐 수 있습니다. v2.3 매치 플러그인이 경기 중 자동으로 격리해 보호하며, 설정 파일을 외부에서 단독 사용할 때는 하한 -27 이상을 권장합니다"),
                    Lang::Ja => format!("AI ロール評価の負値保護（{list}）：下限 -28 以下（上限 100 超かつ下限 -35 以下ではスター選手も対象）はバニラの AI ロール評価で数値の桁あふれを起こしますが、試合プラグインが試合中に自動分離するため安全です（他環境へ持ち出す場合は下限 -27 以上を推奨）"),
                }
            } else {
                match lang {
                    Lang::ZhTw => format!("AI 角色評分提醒（{list}）：下限 <= -28 在原版 AI 角色評分裡會發生數值溢位反轉；v2.3 引擎外掛在比賽中已自動隔離保護，若要匯出給外部工具單獨使用，建議將下限維持在 -27 以上"),
                    Lang::ZhCn => format!("AI 角色负值保护说明（{list}）：下限 ≤ −28 在原版 AI 角色评分中会触发数值绕回异常；v2.3 引擎插件已在比赛中自动隔离 AI 角色评分，可放心使用（若导出给其他工具单独使用，建议下限保持在 −27 以上）"),
                    Lang::En => format!("Protected by AI role isolation ({list}): floors at -28 or lower can overflow vanilla AI role math, so the v2.3 Match Plugin isolates AI role scoring automatically in-game (keep floors >= -27 if exporting for external tools)"),
                    Lang::Ko => format!("AI 역할 음수 보호 안내 ({list}): 하한 -28 이하에서는 기본 AI 역할 점수 계산이 뒤집힐 수 있습니다. v2.3 매치 플러그인이 경기 중 자동으로 격리해 보호하며, 설정 파일을 외부에서 단독 사용할 때는 하한 -27 이상을 권장합니다"),
                    Lang::Ja => format!("AI ロール評価の負値保護（{list}）：下限 -28 以下はバニラの AI ロール評価で数値の桁あふれを起こしますが、試合プラグインが試合中に自動分離するため安全です（他環境へ持ち出す場合は下限 -27 以上を推奨）"),
                }
            });
        }

        if !role_neg_slots.is_empty() {
            let count = role_neg_slots.len();
            let shown: String = role_neg_slots
                .iter()
                .take(6)
                .map(|&id| format!("#{id} {}", attr_name(id, lang)))
                .collect::<Vec<_>>()
                .join(list_sep);
            let preview = if count > 6 {
                match lang {
                    Lang::ZhTw => format!("{shown} 等 {count} 項"),
                    Lang::ZhCn => format!("{shown} 等 {count} 项"),
                    Lang::En => format!("{shown}, ... ({count} total)"),
                    Lang::Ko => format!("{shown} 외 총 {count}개"),
                    Lang::Ja => format!("{shown} ほか計{count}件"),
                }
            } else {
                shown
            };
            rep.notices.push(match lang {
                Lang::ZhTw => format!("AI 角色評分與低分判定提醒（{preview}）：下限 <= 0 會影響原版 AI 角色適性，並讓低分球員在 11 處盤帶／解圍直接判定裡較容易保守處理；v2.3 引擎外掛在比賽中已自動隔離 AI 角色評分，可安心保留負值拉開差距"),
                Lang::ZhCn => format!("AI 角色权重与直接判定说明（{preview}）：下限 ≤ 0 会影响原版 AI 角色适性评分及低分球员的 11 处盘带／解围直接判定；v2.3 引擎插件已在比赛中自动隔离 AI 角色评分，可放心保留负值曲线（若仍希望全部为正数，可在 levers.cfg 中手动将下限设为 ≥ 1）"),
                Lang::En => format!("AI role isolation & low-rating thresholds ({preview}): floors at 0 or below can trigger earlier no-dribble or panic-clear checks on low-rated players; AI role suitability is isolated automatically in-game by the v2.3 Match Plugin"),
                Lang::Ko => format!("AI 역할 가중치 및 직접 판정 안내 ({preview}): 하한 0 이하는 기본 AI 역할 적성 가중치와 저평가 선수의 드리블·클리어 직접 판정 11곳에 영향을 줍니다. v2.3 매치 플러그인이 경기 중 AI 역할 평가를 바닐라 기준으로 자동 격리해 보호하므로 음수 하한도 안심하고 쓸 수 있습니다"),
                Lang::Ja => format!("AI ロール適性・直接判定の補足（{preview}）：下限 0 以下は低能力選手のドリブル回避・慌てたクリアなど 11 箇所の直接判定に影響します。試合中の AI ロール適性評価は試合プラグインがバニラ値へ自動分離するため安全です"),
            });
        }

        if rep.total_mix_lines > MAX_MIX_RULES {
            let n = rep.total_mix_lines;
            rep.errors.push(match lang {
                Lang::ZhTw => format!("mix 規則總數 {n} 超過上限 {MAX_MIX_RULES}，超出部分會被忽略"),
                Lang::ZhCn => format!("mix 规则总数 {n} 超过上限 {MAX_MIX_RULES}，超出部分会被忽略"),
                Lang::En => format!("Total mix rules ({n}) exceeds the limit of {MAX_MIX_RULES}; extras would be ignored"),
                Lang::Ko => format!("mix 규칙 수({n})가 상한({MAX_MIX_RULES})을 초과합니다"),
                Lang::Ja => format!("mixルール総数（{n}）が上限（{MAX_MIX_RULES}）を超えています"),
            });
        }

        self.star_flair
            .validate_lang(lang, &mut rep.errors, &mut rep.warnings);

        rep
    }

    /// Serializes only active `mix`/`remap` rule lines (sorted canonically by attribute ID) plus
    /// the `star_flair_*` lines (when the Star ladder is not default-off), excluding `scope` and
    /// `#` header comments so semantic identity comparisons ignore `header_note`.
    pub fn serialize_rules_only(&self) -> String {
        let mut out = self.serialize_attribute_rules();
        out.push_str(&self.star_flair.serialize_lines(false));
        out
    }

    /// Active `mix` / `remap` lines only, sorted by attribute ID: the part a built-in preset owns.
    fn serialize_attribute_rules(&self) -> String {
        let mut out = String::new();
        for (&id, ch) in &self.channels {
            if ch.is_empty() {
                continue;
            }
            for m in &ch.mixes {
                out.push_str(&format!("mix {} {} {}\n", id, m.src, fmt_float(m.weight)));
            }
            if let Some(ref r) = ch.remap {
                out.push_str(&format!(
                    "remap {} {} {} {} {}\n",
                    id,
                    fmt_float(r.a),
                    fmt_float(r.b),
                    r.lo,
                    r.hi
                ));
            }
        }
        out
    }

    /// Returns `true` when two configs produce the exact same serialized rule directives
    /// (`mix` / `remap` and the `star_flair_*` lines) regardless of `# header_note`, `scope`, or
    /// channel insertion order.
    pub fn has_same_rules(&self, other: &Self) -> bool {
        self.serialize_rules_only() == other.serialize_rules_only()
    }

    /// Like [`Self::has_same_rules`] but compares only the `mix` / `remap` lines, ignoring the
    /// Star Flair settings: the comparison that decides which built-in preset a config is.
    pub fn has_same_attribute_rules(&self, other: &Self) -> bool {
        self.serialize_attribute_rules() == other.serialize_attribute_rules()
    }

    /// Number of differences outside the attribute rules, one per setting: `scope` and the
    /// Star Flair settings (mode or any `star_flair_tier` line). These are the settings a
    /// built-in preset does not own (see [`Self::with_preset_rules`]).
    pub fn setting_diff_count(&self, other: &Self) -> usize {
        usize::from(self.scope != other.scope) + usize::from(self.star_flair_differs(other))
    }

    /// `true` when the Star Flair settings differ (mode or any tier value).
    pub fn star_flair_differs(&self, other: &Self) -> bool {
        self.star_flair != other.star_flair
    }

    /// Returns `true` when two configs have the same effective runtime behavior (`scope` + rules),
    /// ignoring `# header_note` and channel insertion order.
    pub fn has_same_config(&self, other: &Self) -> bool {
        self.scope == other.scope && self.has_same_rules(other)
    }

    /// Serializes into standard `levers.cfg` plain text.
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("# {}\n", self.header_note));
        out.push_str("# scope <all|watched_only>: 'watched_only' applies mix/remap only to matches you watch (skips background Full Detail AI vs AI); star flair and Hero Mode are not affected by scope\n");
        out.push_str("# mix <channel> <source> <weight>: weighted sum of ORIGINAL 1-100 snapshot sources (no chaining, no intermediate rounding; mix-only defaults to [1, 100])\n");
        out.push_str("# remap <attr> <a> <b> <lo> <hi>: a*(mix or original) + b, round-to-even, clamped to [lo, hi] within signed [-128, 127] (FM 27.2.0 caps fresh match curves at 100 before modifiers; keep #39/#40 feet in [1, 100])\n");
        out.push_str("# Delete or empty this file to turn the mod off.\n");
        if self.scope == MatchScope::WatchedOnly {
            out.push_str("scope watched_only\n");
        }

        let mut emitted = BTreeSet::new();
        let all_ids: Vec<i32> = self
            .order
            .iter()
            .copied()
            .chain(self.channels.keys().copied())
            .collect();

        for id in all_ids {
            if !emitted.insert(id) {
                continue;
            }
            let Some(ch) = self.channels.get(&id) else {
                continue;
            };
            if ch.is_empty() {
                continue;
            }
            let dst_name = attr_en(id);
            for m in &ch.mixes {
                let src_name = attr_en(m.src);
                out.push_str(&format!(
                    "mix {} {} {}   # {} <- {}\n",
                    id,
                    m.src,
                    fmt_float(m.weight),
                    dst_name,
                    src_name
                ));
            }
            if let Some(ref r) = ch.remap {
                out.push_str(&format!(
                    "remap {} {} {} {} {}   # {}\n",
                    id,
                    fmt_float(r.a),
                    fmt_float(r.b),
                    r.lo,
                    r.hi,
                    dst_name
                ));
            }
        }

        out.push_str(&self.star_flair.serialize_lines(true));
        out
    }

    fn eval_channel_on_snapshot(id: i32, ch: &ChannelRule, orig: &[u8; 69]) -> i8 {
        let mut v = if !ch.mixes.is_empty() {
            ch.mixes
                .iter()
                .map(|m| {
                    let s = if (0..69).contains(&m.src) {
                        orig[m.src as usize] as f64
                    } else {
                        0.0
                    };
                    s * m.weight
                })
                .sum::<f64>()
        } else {
            orig[id as usize] as f64
        };

        let (lo, hi) = if let Some(ref r) = ch.remap {
            v = v * r.a + r.b;
            (r.lo, r.hi)
        } else {
            (1, 100)
        };

        let rounded = v.round_ties_even();
        let clamped = if rounded.is_nan() {
            0
        } else {
            let (lo_eff, hi_eff) = if lo <= hi { (lo, hi) } else { (hi, lo) };
            (rounded as i32)
                .clamp(lo_eff, hi_eff)
                .clamp(i8::MIN as i32, i8::MAX as i32)
        };
        clamped as i8
    }

    /// Applies all active attribute rules directly in place onto a 69-byte FM27 player attribute block.
    ///
    /// - Reads all `mix` sources from an immutable snapshot of `buf` (no cascading between rules).
    /// - Uses exact IEEE-754 banker's rounding (`f64::round_ties_even()`).
    /// - Strictly clamps every output to `[lo, hi]` and signed `i8` `[-128, 127]`.
    /// - Writes two's-complement bytes exclusively into `buf[15..69]` (never touches locked slots `0..15`).
    /// - Returns `true` if at least one active rule was applied, or `false` if no rules are active.
    pub fn apply_in_place(&self, buf: &mut [u8; 69]) -> bool {
        let has_active = self
            .channels
            .iter()
            .any(|(&id, ch)| (MIN_ATTR_ID..=MAX_ATTR_ID).contains(&id) && !ch.is_empty());
        if !has_active {
            return false;
        }

        let orig = *buf;
        for (&id, ch) in &self.channels {
            if !(MIN_ATTR_ID..=MAX_ATTR_ID).contains(&id) || ch.is_empty() {
                continue;
            }
            let val = Self::eval_channel_on_snapshot(id, ch, &orig);
            buf[id as usize] = val as u8;
        }
        true
    }

    /// Pure simulation over a 69-byte unmodified player attribute block (`0..=68`, raw `0..=100`).
    /// Guaranteed bit-identical to `apply_in_place`.
    pub fn simulate_player(&self, raw_attrs: &[u8; 69]) -> [i8; 69] {
        let mut buf = *raw_attrs;
        let _ = self.apply_in_place(&mut buf);
        let mut result = [0i8; 69];
        for i in 0..69 {
            result[i] = buf[i] as i8;
        }
        result
    }

    /// Evaluates a single channel's curve for plotting (assuming uniform source input = `raw_val`).
    /// Uses identical per-term weighted summation order and signed `i8` clamping as `apply_in_place`.
    pub fn eval_channel_curve(&self, id: i32, raw_val: f64) -> i32 {
        let ch = self.channel(id);
        let mut v = if !ch.mixes.is_empty() {
            ch.mixes.iter().map(|m| raw_val * m.weight).sum::<f64>()
        } else {
            raw_val
        };
        let (lo, hi) = if let Some(ref r) = ch.remap {
            v = v * r.a + r.b;
            (r.lo, r.hi)
        } else {
            (1, 100)
        };
        let rounded = v.round_ties_even();
        if rounded.is_nan() {
            return 0;
        }
        let (lo_eff, hi_eff) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        (rounded as i32)
            .clamp(lo_eff, hi_eff)
            .clamp(i8::MIN as i32, i8::MAX as i32)
    }

    /// Converts the hook's remapped raw attribute output into FM's `1..20` scale (`raw / 5.0`).
    ///
    /// Note: this reflects the exact signed `i8` value written by the hook (matching
    /// `eval_channel_curve` and `apply_in_place`); use `is_engine_capped_fm` to detect when
    /// FM 27.2.0's match engine silently caps non-foot outputs above raw `100` (`20.0`).
    pub fn eval_feel_fm(&self, id: i32, fm_rating: f64) -> f64 {
        let raw = self.eval_channel_curve(id, fm_rating * 5.0);
        raw as f64 / 5.0
    }

    /// Returns `true` when FM 27.2.0's match engine silently caps this channel at raw `100`
    /// (`!is_foot_attr(id)` and the rounded hook output strictly exceeds `ENGINE_MAX_RAW`).
    ///
    /// Evaluates via `eval_channel_curve` (which rounds with `f64::round_ties_even()` before
    /// comparing) so IEEE-754 drift such as `1.225 * 100.0 - 22.5 = 100.00000000000001` never
    /// false-positives.
    pub fn is_engine_capped_fm(&self, id: i32, fm_rating: f64) -> bool {
        !is_foot_attr(id) && self.eval_channel_curve(id, fm_rating * 5.0) > ENGINE_MAX_RAW
    }

    /// Returns whether `fm_rating` hits the channel's effective clamp ceiling (`Some(true)`)
    /// or floor (`Some(false)`), covering both explicit remaps and mix-only default `[1, 100]` clamps.
    pub fn clamp_status_fm(&self, id: i32, fm_rating: f64) -> Option<bool> {
        let ch = self.channel(id);
        if ch.is_empty() {
            return None;
        }
        let raw_in = fm_rating * 5.0;
        let mut v = if !ch.mixes.is_empty() {
            ch.mixes.iter().map(|m| raw_in * m.weight).sum::<f64>()
        } else {
            raw_in
        };
        let (lo, hi) = if let Some(ref r) = ch.remap {
            v = v * r.a + r.b;
            (r.lo, r.hi)
        } else {
            (1, 100)
        };
        let (lo_n, hi_n) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        let lo_eff = lo_n.clamp(i8::MIN as i32, i8::MAX as i32);
        let hi_eff = hi_n.clamp(i8::MIN as i32, i8::MAX as i32);
        let rounded = v.round_ties_even();
        if rounded.is_nan() {
            return None;
        }
        let raw = rounded as i32;
        if raw > hi_eff {
            Some(true)
        } else if raw < lo_eff {
            Some(false)
        } else {
            None
        }
    }

    /// Fraction (`0.0..1.0+`) of this channel's mix coming from OTHER (non-self) attributes.
    pub fn help_share(&self, id: i32) -> f64 {
        let ch = self.channel(id);
        if ch.mixes.is_empty() {
            return 0.0;
        }
        ch.mixes
            .iter()
            .filter(|m| m.src != id)
            .map(|m| m.weight)
            .sum()
    }

    /// Adjusts total non-self linked share (`0.0..=0.85`) proportionally while keeping total = 1.0.
    pub fn set_help_share(&mut self, id: i32, new_share: f64) {
        let target = new_share.clamp(0.0, 0.85);
        let baseline = Self::realism();
        let ch = self.ensure_channel(id);
        if ch.mixes.is_empty() {
            if let Some(base) = baseline.channels.get(&id) {
                if !base.mixes.is_empty() {
                    ch.mixes = base.mixes.clone();
                } else {
                    return;
                }
            } else {
                return;
            }
        }
        let non_self_sum: f64 = ch
            .mixes
            .iter()
            .filter(|m| m.src != id)
            .map(|m| m.weight)
            .sum();

        if non_self_sum < 1e-6 {
            let mut has_self = ch.mixes.iter().any(|m| m.src == id);
            if !has_self {
                ch.mixes.insert(
                    0,
                    MixTerm {
                        src: id,
                        weight: round3(1.0 - target),
                    },
                );
                has_self = true;
            }
            if let Some(base) = baseline.channels.get(&id) {
                let matched_base_other: f64 = ch
                    .mixes
                    .iter()
                    .filter(|m| m.src != id)
                    .filter_map(|m| base.mixes.iter().find(|bm| bm.src == m.src))
                    .map(|bm| bm.weight)
                    .sum();
                if matched_base_other > 1e-6 {
                    for m in &mut ch.mixes {
                        if m.src == id {
                            m.weight = round3(1.0 - target);
                        } else if let Some(bm) = base.mixes.iter().find(|x| x.src == m.src) {
                            m.weight = round3(bm.weight / matched_base_other * target);
                        } else {
                            m.weight = 0.0;
                        }
                    }
                    ch.normalize_mixes();
                    return;
                }
            }
            let others = ch.mixes.iter().filter(|m| m.src != id).count();
            if others > 0 {
                let each = round3(target / others as f64);
                for m in &mut ch.mixes {
                    if m.src == id {
                        m.weight = round3(1.0 - target);
                    } else {
                        m.weight = each;
                    }
                }
                let _ = has_self;
                ch.normalize_mixes();
            }
            return;
        }

        let scale = target / non_self_sum;
        let mut has_self = false;
        for m in &mut ch.mixes {
            if m.src == id {
                m.weight = round3(1.0 - target);
                has_self = true;
            } else {
                m.weight = round3(m.weight * scale);
            }
        }
        if !has_self {
            ch.mixes.insert(
                0,
                MixTerm {
                    src: id,
                    weight: round3(1.0 - target),
                },
            );
        }
        ch.normalize_mixes();
    }

    /// Concrete player example: own attribute = 12 (raw 60), all linked sources = 18 (raw 90).
    pub fn help_example_12_18(&self, id: i32) -> f64 {
        let ch = self.channel(id);
        let mut v = if ch.mixes.is_empty() {
            60.0
        } else {
            ch.mixes
                .iter()
                .map(|m| (if m.src == id { 60.0 } else { 90.0 }) * m.weight)
                .sum::<f64>()
        };
        let (lo, hi) = if let Some(ref r) = ch.remap {
            v = v * r.a + r.b;
            (r.lo, r.hi)
        } else {
            (1, 100)
        };
        let (lo_eff, hi_eff) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        (v.round_ties_even() as i32)
            .clamp(lo_eff, hi_eff)
            .clamp(i8::MIN as i32, i8::MAX as i32) as f64
            / 5.0
    }

    /// Reverse lookup: which other channels does `src_id` feed into (and at what weight)?
    pub fn feeds_channels(&self, src_id: i32) -> Vec<(i32, f64)> {
        let mut out = Vec::new();
        for &dst in &self.order {
            if dst == src_id {
                continue;
            }
            if let Some(ch) = self.channels.get(&dst) {
                for m in &ch.mixes {
                    if m.src == src_id && m.weight > 0.0005 {
                        out.push((dst, m.weight));
                    }
                }
            }
        }
        out
    }

    /// Plain-language structured diffs compared to a baseline config.
    pub fn plain_diffs_from(&self, baseline: &LeverConfig) -> Vec<PlainDiff> {
        let mut diffs = Vec::new();
        for id in self.all_listed_ids() {
            let cur = self.channel(id);
            let base = baseline.channel(id);

            let cur_a = cur.remap.as_ref().map(|r| r.a).unwrap_or(1.0);
            let base_a = base.remap.as_ref().map(|r| r.a).unwrap_or(1.0);
            if (cur_a - base_a).abs() > 0.005 {
                diffs.push(PlainDiff {
                    id,
                    kind: PlainDiffKind::Gap {
                        from: base_a,
                        to: cur_a,
                    },
                });
            } else if cur.remap != base.remap {
                let same_approx = match (&cur.remap, &base.remap) {
                    (Some(a), Some(b)) => a.is_approx_eq(b),
                    (None, None) => true,
                    _ => false,
                };
                if !same_approx {
                    diffs.push(PlainDiff {
                        id,
                        kind: PlainDiffKind::BoundsOrPivot,
                    });
                }
            }

            let cur_help = self.help_share(id);
            let base_help = baseline.help_share(id);
            if (cur_help - base_help).abs() > 0.005 {
                diffs.push(PlainDiff {
                    id,
                    kind: PlainDiffKind::HelpShare {
                        to_pct: cur_help * 100.0,
                    },
                });
            } else if cur.mixes.len() != base.mixes.len()
                || cur
                    .mixes
                    .iter()
                    .zip(base.mixes.iter())
                    .any(|(a, b)| a.src != b.src || (a.weight - b.weight).abs() > MIX_WEIGHT_EQ_EPS)
            {
                diffs.push(PlainDiff {
                    id,
                    kind: PlainDiffKind::MixWeights,
                });
            }

            if !cur.mixes.is_empty() && (cur.mix_weight_sum() - 1.0).abs() > 0.015 {
                diffs.push(PlainDiff {
                    id,
                    kind: PlainDiffKind::SumWarning {
                        sum_pct: cur.mix_weight_sum() * 100.0,
                    },
                });
            }
        }
        diffs
    }

    pub fn is_channel_modified_from(&self, id: i32, baseline: &LeverConfig) -> bool {
        !self.channel(id).is_approx_eq(&baseline.channel(id))
    }

    /// Returns all known attribute IDs plus any custom IDs present in this config.
    pub fn all_listed_ids(&self) -> Vec<i32> {
        let mut ids: Vec<i32> = KNOWN_ATTRS.iter().map(|a| a.id).collect();
        for &id in self.channels.keys() {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    pub fn is_empty(&self) -> bool {
        self.channels.values().all(ChannelRule::is_empty) && !self.star_flair.is_enabled()
    }

    pub fn active_channel_count(&self) -> usize {
        self.channels.values().filter(|ch| !ch.is_empty()).count()
    }

    pub fn active_rule_count(&self) -> usize {
        self.channels
            .values()
            .map(|ch| ch.mixes.len() + usize::from(ch.remap.is_some()))
            .sum::<usize>()
            + usize::from(self.star_flair.is_enabled())
    }

    /// Display and raw anchors. Unset or `1.0×` channels default to the FM 12 midpoint anchor.
    pub fn channel_pivot(&self, id: i32) -> (i32, f64) {
        let Some(r) = self.channels.get(&id).and_then(|c| c.remap) else {
            return (12, PIVOT_RAW);
        };
        if let Some(p) = r.effective_pivot_raw() {
            return ((p / 5.0).round().clamp(1.0, 20.0) as i32, p);
        }
        (pivot_fm_for_bounds(id, r.a, r.hi), pivot_raw_for_bounds(id, r.a, r.hi))
    }

    /// Scale about the calibrated interior pivot, falling back to the bounds-aware anchor.
    /// Respect explicit cap choices across baseline and vanilla snaps; full 127 uses FM 12.
    /// Restore negative baseline floors on expansion and limit new Avoid floors to -27.
    pub fn set_gap_a(&mut self, id: i32, new_a: f64, safe_lo: i32, baseline: &LeverConfig) {
        let a = round3(new_a);
        let base_r = baseline.channels.get(&id).and_then(|c| c.remap);
        let cur_r = self.channels.get(&id).and_then(|c| c.remap);
        let preserve_headroom_hi = cur_r.map(|r| r.hi)
            .filter(|&hi| supports_headroom_127(id) && hi > ENGINE_MAX_RAW);
        let interior_pivot = |rule: Option<RemapRule>| {
            rule.and_then(|r| r.effective_pivot_raw()).filter(|&p| p < PIVOT_TOP_RAW - 1e-4)
        };
        let same_base_pivot = |r: RemapRule| {
            let Some(cur) = cur_r.filter(|c| (c.a - 1.0).abs() > 1e-4) else {
                return true;
            };
            match interior_pivot(Some(r)) {
                Some(bp) => (cur.b - bp * (1.0 - cur.a)).abs() <= 2e-3,
                None => (cur.a < 1.0 && a > 1.0) || interior_pivot(Some(cur)).is_none(),
            }
        };
        let target_neg_lo = base_r.map(|r| r.lo).filter(|&lo| lo < 0).unwrap_or_else(|| {
            if is_role_avoid_slot(id) { safe_lo.max(-27) } else { safe_lo }
        });
        let (b, lo, hi) = if let Some(r) = base_r.filter(|r| {
            // Keep baseline recovery for unsupported, overextended FM 12 headroom (e.g. #22).
            let reset_unsupported_cap = !supports_headroom_127(id)
                && r.hi == ENGINE_MAX_RAW
                && cur_r.is_some_and(|c| {
                    c.hi == 127 && c.a > MAX_FM12_HEADROOM_A
                        && (c.b - PIVOT_RAW * (1.0 - c.a)).abs() <= 2e-3
                });
            (r.a - a).abs() < 1e-6
                && (!supports_headroom_127(id) || cur_r.is_none_or(|c| c.hi == r.hi))
                && (same_base_pivot(*r) || reset_unsupported_cap)
        }) {
            (r.b, r.lo, r.hi)
        } else if (a - 1.0).abs() < 1e-6 {
            (0.0, 1, preserve_headroom_hi.unwrap_or(ENGINE_MAX_RAW))
        } else {
            let (mut lo, hi) = cur_r.or(base_r).map(|r| (r.lo, r.hi))
                .unwrap_or((target_neg_lo, ENGINE_MAX_RAW));
            let pivot = match preserve_headroom_hi {
                Some(127..) => None,
                _ => interior_pivot(base_r.filter(|r| same_base_pivot(*r)))
                    .or_else(|| interior_pivot(cur_r.filter(|r| r.a > 1.0 || a < 1.0))),
            };
            let b = match pivot {
                Some(p) => round3(p * (1.0 - a)),
                None => round2(pivot_raw_for_bounds(id, a, hi) * (1.0 - a)),
            };
            if !is_foot_attr(id) && a > 1.0 && lo >= 0 && target_neg_lo < 0 {
                lo = target_neg_lo;
            }
            (b, lo, hi)
        };
        let ch = self.ensure_channel(id);
        ch.remap = Some(RemapRule { a, b, lo, hi });
    }

    /// Toggles `hi = 127` headroom on the 10 FM 27.2.0 attributes that safely support it
    /// (`#41 Flair` + 9 `HeadroomRecommended` slots). Returns `false` for unsupported attributes
    /// or when the channel is already in the requested state.
    pub fn set_headroom_127(&mut self, id: i32, enable: bool) -> bool {
        if !supports_headroom_127(id) {
            return false;
        }

        if enable {
            let cur = self.channels.get(&id).and_then(|c| c.remap);
            if let Some(r) = cur {
                if r.hi == 127 {
                    return false;
                }
                let updated = if r.a > 1.0 {
                    let a_new = round3(r.a.min(MAX_FM12_HEADROOM_A));
                    let b_new = round2(PIVOT_RAW * (1.0 - a_new));
                    RemapRule {
                        a: a_new,
                        b: b_new,
                        lo: r.lo,
                        hi: 127,
                    }
                } else if r.a * PIVOT_TOP_RAW + r.b > ENGINE_MAX_RAW as f64 {
                    RemapRule { hi: 127, ..r }
                } else {
                    RemapRule {
                        lo: r.lo.min(-27),
                        ..DEFAULT_HEADROOM_RULE
                    }
                };
                self.ensure_channel(id).remap = Some(updated);
                true
            } else {
                self.ensure_channel(id).remap = Some(DEFAULT_HEADROOM_RULE);
                true
            }
        } else {
            let Some(ch) = self.channels.get_mut(&id) else {
                return false;
            };
            let Some(r) = ch.remap else {
                return false;
            };
            if r.hi <= ENGINE_MAX_RAW {
                return false;
            }
            ch.remap = Some(RemapRule {
                lo: r.lo.min(ENGINE_MAX_RAW),
                hi: ENGINE_MAX_RAW,
                ..r
            });
            true
        }
    }

    /// Adapts an arbitrary (including externally imported) `LeverConfig` to FM 27.2.0 cap rules
    /// while preserving all `mix` rules, `scope`, `star_flair`, and safe `hi = 127` headroom on
    /// `#41 Flair` and the 9 `HeadroomRecommended` slots.
    ///
    /// - `#39/#40` (if remapped outside `[1, 100]`): locks to `[1, 100]` with a monotonic fit.
    /// - `#59/#62` (if remapped with `lo < 0`): lifts `lo` to `0` (and re-anchors to `100` if `hi > 100`).
    /// - All other `AvoidOver100` and `FlatTopLowBenefit` channels with `hi > 100`: sets `hi = 100`
    ///   and, whenever `a > 1.0` or the top-end output (`a * 100 + b`) exceeds `hi`, re-anchors
    ///   FM 20 = `hi` with `a <= (hi - lo) / 95` (when `hi > lo`) so FM 1..20 stays strictly
    ///   monotonic with neither flat-top nor flat-bottom.
    ///
    /// Returns the number of channels modified.
    pub fn apply_2720_cap_recommendations(&mut self) -> usize {
        let mut modified = 0usize;
        for (&id, ch) in &mut self.channels {
            let Some(ref mut r) = ch.remap else {
                continue;
            };
            match cap127_tier(id) {
                Cap127Tier::FreshSafeOver100 | Cap127Tier::HeadroomRecommended => continue,
                Cap127Tier::AvoidOver100 | Cap127Tier::FlatTopLowBenefit => {}
            }
            let orig = *r;
            if is_foot_attr(id) {
                if r.hi > ENGINE_MAX_RAW || r.lo < 1 {
                    r.hi = r.hi.clamp(1, ENGINE_MAX_RAW);
                    r.lo = r.lo.max(1).min(r.hi);
                    reanchor_to_upper_cap(r);
                }
            } else if is_pcg32_negative_hazard(id) {
                if r.lo < 0 {
                    r.lo = 0;
                    if r.hi < 0 {
                        r.hi = 0;
                    }
                }
                if r.hi > ENGINE_MAX_RAW {
                    r.hi = ENGINE_MAX_RAW;
                    r.lo = r.lo.min(ENGINE_MAX_RAW);
                    reanchor_to_upper_cap(r);
                }
            } else if r.hi > ENGINE_MAX_RAW {
                r.hi = ENGINE_MAX_RAW;
                r.lo = r.lo.min(ENGINE_MAX_RAW);
                reanchor_to_upper_cap(r);
            }
            if *r != orig {
                modified += 1;
            }
        }
        modified
    }

    /// Returns `(attr_id, weight_sum)` for every channel with non-empty `mixes` whose positive
    /// weight sum deviates from `1.000` by more than `1e-4`.
    pub fn non_unit_mix_channels(&self) -> Vec<(i32, f64)> {
        let mut out = Vec::new();
        let mut visited = BTreeSet::new();
        let all_ids: Vec<i32> = self
            .order
            .iter()
            .copied()
            .chain(self.channels.keys().copied())
            .collect();
        for id in all_ids {
            if !visited.insert(id) {
                continue;
            }
            if let Some(ch) = self.channels.get(&id)
                && !ch.mixes.is_empty()
                && ch.mixes.iter().all(|m| m.weight.is_finite())
            {
                let pos_sum: f64 = ch
                    .mixes
                    .iter()
                    .filter(|m| m.weight > 0.0)
                    .map(|m| m.weight)
                    .sum();
                let sum = ch.mix_weight_sum();
                if pos_sum.is_finite()
                    && pos_sum > 0.0
                    && sum.is_finite()
                    && (sum - 1.0).abs() > 1e-4
                {
                    out.push((id, sum));
                }
            }
        }
        out
    }

    /// Proportionally normalizes every non-unit mix channel (`|sum - 1.0| > 1e-4 && pos_sum > 0.0`)
    /// using Largest Remainder (Hamilton) apportionment in integer thousandths so every normalized
    /// channel sums to exact `1.000`. Returns the number of channels normalized.
    pub fn normalize_all_mixes(&mut self) -> usize {
        let mut normalized = 0usize;
        for ch in self.channels.values_mut() {
            if ch.mixes.is_empty() || ch.mixes.iter().any(|m| !m.weight.is_finite()) {
                continue;
            }
            let pos_sum: f64 = ch
                .mixes
                .iter()
                .filter(|m| m.weight > 0.0)
                .map(|m| m.weight)
                .sum();
            let sum = ch.mix_weight_sum();
            if !pos_sum.is_finite()
                || pos_sum <= 0.0
                || !sum.is_finite()
                || (sum - 1.0).abs() <= 1e-4
            {
                continue;
            }
            if ch.normalize_mixes() {
                normalized += 1;
            }
        }
        normalized
    }

    /// Raises `lo` to `1` on every remapped channel that participates in AI role weighting
    /// (39 slots), foot attributes (`#39/#40`), or pre-match consistency rolls (`#59/#62`)
    /// whenever `lo < 1`, preserving top-end `(a, b, hi)` spread while eliminating all `< 1`
    /// outputs. Returns the number of channels modified.
    pub fn apply_ai_safe_floor_1(&mut self) -> usize {
        let mut modified = 0usize;
        for (&id, ch) in &mut self.channels {
            if !(is_role_weighted_slot(id) || is_foot_attr(id) || is_pcg32_negative_hazard(id)) {
                continue;
            }
            if let Some(ref mut r) = ch.remap
                && r.lo < 1
            {
                r.lo = 1;
                if r.hi < 1 {
                    r.hi = 1;
                }
                modified += 1;
            }
        }
        modified
    }

    /// Applies all recommended FM 27.2.0 Option C optimizations in one idempotent pass:
    ///
    /// - No-op when no attribute channels are active (e.g. `VanillaOff` / Mod Off).
    /// - Normalizes any non-unit mix weight sums to exact `1.000` (Hamilton apportionment).
    /// - Adapts all 44 non-127 slots (`AvoidOver100` + `FlatTopLowBenefit`) violating FM 27.2.0
    ///   bounds back to clean monotonic `hi <= 100` / `[1, 100]` / `lo >= 0` while preserving
    ///   all mixes, `scope`, and `star_flair`.
    /// - Repairs only existing over-100 headroom that exceeds 127 or is ineffective at FM 20.
    ///   Absent rules, standard caps and effective calibrated headroom remain unchanged.
    ///
    /// Strictly idempotent: a second consecutive call always returns an empty report (`total() == 0`).
    pub fn apply_option_c_recommended(&mut self) -> OptionCOptimizeReport {
        if self.active_channel_count() == 0 {
            return OptionCOptimizeReport::default();
        }

        // 1. Normalize mixes first so FM 20 checks evaluate post-normalization sums.
        let normalized_mixes = self.normalize_all_mixes();

        // 2. Adapt non-127 slots to FM 27.2.0 safe bounds (preserves mixes, scope, star_flair).
        let capped_to_100 = self.apply_2720_cap_recommendations();

        // 3. Repair only explicitly enabled, invalid headroom.
        let mut upgraded_to_127 = 0usize;
        for id in MIN_ATTR_ID..=MAX_ATTR_ID {
            if !supports_headroom_127(id) {
                continue;
            }
            if let Some(ch) = self.channels.get(&id)
                && !ch.mixes.is_empty()
                && ch.mixes.iter().filter(|m| m.weight > 0.0).map(|m| m.weight).sum::<f64>() <= 0.0
            {
                continue;
            }
            let Some(r) = self.channels.get(&id).and_then(|c| c.remap) else {
                continue;
            };
            if r.hi <= ENGINE_MAX_RAW
                || (r.hi <= 127 && headroom_127_is_effective(id, self.eval_channel_curve(id, 100.0)))
            {
                continue;
            }
            if r.hi != 127 {
                self.set_headroom_127(id, true);
            } else if r.a > 1.0 {
                let a = round3(r.a.min(MAX_FM12_HEADROOM_A));
                self.ensure_channel(id).remap = Some(RemapRule {
                    a,
                    b: round2(PIVOT_RAW * (1.0 - a)),
                    ..r
                });
            }
            if !headroom_127_is_effective(id, self.eval_channel_curve(id, 100.0)) {
                self.ensure_channel(id).remap = Some(RemapRule {
                    lo: r.lo.min(DEFAULT_HEADROOM_RULE.lo).max(i8::MIN as i32),
                    ..DEFAULT_HEADROOM_RULE
                });
            }
            if self.channels[&id].remap != Some(r) {
                upgraded_to_127 += 1;
            }
        }

        OptionCOptimizeReport {
            upgraded_to_127,
            capped_to_100,
            normalized_mixes,
        }
    }

    /// Previews the exact [`OptionCOptimizeReport`] that [`Self::apply_option_c_recommended`]
    /// would produce without mutating `self`.
    pub fn preview_option_c_optimization(&self) -> OptionCOptimizeReport {
        self.clone().apply_option_c_recommended()
    }

    /// Strict line-by-line parser for `levers.cfg` text (English diagnostics).
    /// Rejects locked position slots (`#0..#14`), out-of-range IDs (`>68`), int8 overflow,
    /// inverted `[lo, hi]`, `>256` mix rules, and unknown directives.
    pub fn parse_strict(text: &str) -> Result<Self, Vec<String>> {
        Self::parse_strict_lang(text, Lang::En)
    }

    pub fn parse_strict_lang(text: &str, lang: Lang) -> Result<Self, Vec<String>> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut order: Vec<i32> = Vec::new();
        let mut seen: BTreeSet<i32> = BTreeSet::new();
        let mut channels: BTreeMap<i32, ChannelRule> = BTreeMap::new();
        let mut scope = MatchScope::All;
        let mut mix_count = 0usize;
        let mut errors: Vec<String> = Vec::new();
        let mut header_note = "FM27 Engine Tuner — Imported".to_string();
        let mut star_flair = StarFlairConfig::default();

        let check_id = |line_no: usize, id: i32, errs: &mut Vec<String>| -> bool {
            if (0..MIN_ATTR_ID).contains(&id) {
                errs.push(match lang {
                    Lang::ZhTw => format!("第 {line_no} 行：屬性 #{id} 是鎖定的位置欄位（#0–#14），不能調整；可調範圍是 #{MIN_ATTR_ID}–#{MAX_ATTR_ID}。"),
                    Lang::ZhCn => format!("第 {line_no} 行：属性 #{id} 是锁定的位置字段（#0–#14），不能调整；可调范围是 #{MIN_ATTR_ID}–#{MAX_ATTR_ID}。"),
                    Lang::En => format!("Line {line_no}: attribute #{id} is a locked position slot (#0–#14); modifiable range is #{MIN_ATTR_ID}–#{MAX_ATTR_ID}."),
                    Lang::Ko => format!("{line_no}번째 줄: 능력치 #{id}는 잠긴 포지션 슬롯(#0–#14)입니다. 허용 범위는 #{MIN_ATTR_ID}–#{MAX_ATTR_ID}입니다."),
                    Lang::Ja => format!("{line_no}行目：能力 #{id} は固定ポジション枠（#0–#14）のため変更不可です（対象は #{MIN_ATTR_ID}–#{MAX_ATTR_ID}）。"),
                });
                false
            } else if !(MIN_ATTR_ID..=MAX_ATTR_ID).contains(&id) {
                errs.push(match lang {
                    Lang::ZhTw => format!("第 {line_no} 行：屬性 #{id} 超出可調範圍（#{MIN_ATTR_ID}–#{MAX_ATTR_ID}）。"),
                    Lang::ZhCn => format!("第 {line_no} 行：属性 #{id} 超出可调范围（#{MIN_ATTR_ID}–#{MAX_ATTR_ID}）。"),
                    Lang::En => format!("Line {line_no}: attribute #{id} is outside the modifiable range (#{MIN_ATTR_ID}–#{MAX_ATTR_ID})."),
                    Lang::Ko => format!("{line_no}번째 줄: 능력치 #{id}가 조정 가능 범위(#{MIN_ATTR_ID}–#{MAX_ATTR_ID})를 벗어났습니다."),
                    Lang::Ja => format!("{line_no}行目：能力 #{id} は調整範囲（#{MIN_ATTR_ID}–#{MAX_ATTR_ID}）外です。"),
                });
                false
            } else {
                true
            }
        };

        for (idx, raw_line) in text.lines().enumerate() {
            let line_no = idx + 1;
            let trimmed = raw_line.trim();
            if idx == 0 && trimmed.starts_with('#') {
                let note = trimmed.trim_start_matches('#').trim();
                if !note.is_empty() {
                    header_note = note.to_string();
                }
            }
            let code = trimmed.split('#').next().unwrap_or("").trim();
            if code.is_empty() {
                continue;
            }
            let parts: Vec<&str> = code.split_whitespace().collect();
            match parts[0] {
                "mix" => {
                    if parts.len() != 4 {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：mix 格式應為 `mix <目標編號> <來源編號> <比重>`。"),
                            Lang::ZhCn => format!("第 {line_no} 行：mix 格式应为 `mix <目标编号> <来源编号> <比重>`。"),
                            Lang::En => format!("Line {line_no}: expected `mix <target_id> <source_id> <weight>`."),
                            Lang::Ko => format!("{line_no}번째 줄: `mix <대상 ID> <소스 ID> <가중치>` 형식이어야 합니다."),
                            Lang::Ja => format!("{line_no}行目：mix は `mix <対象ID> <連動元ID> <比率>` 形式で指定してください。"),
                        });
                        continue;
                    }
                    let Ok(dst) = parts[1].parse::<i32>() else {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：目標屬性編號「{}」不是整數。", parts[1]),
                            Lang::ZhCn => format!("第 {line_no} 行：目标属性编号“{}”不是整数。", parts[1]),
                            Lang::En => format!("Line {line_no}: target attribute ID \"{}\" is not an integer.", parts[1]),
                            Lang::Ko => format!("{line_no}번째 줄: 대상 능력치 ID \"{}\"가 정수가 아닙니다.", parts[1]),
                            Lang::Ja => format!("{line_no}行目：対象能力ID「{}」が整数ではありません。", parts[1]),
                        });
                        continue;
                    };
                    let Ok(src) = parts[2].parse::<i32>() else {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：來源屬性編號「{}」不是整數。", parts[2]),
                            Lang::ZhCn => format!("第 {line_no} 行：来源属性编号“{}”不是整数。", parts[2]),
                            Lang::En => format!("Line {line_no}: source attribute ID \"{}\" is not an integer.", parts[2]),
                            Lang::Ko => format!("{line_no}번째 줄: 소스 능력치 ID \"{}\"가 정수가 아닙니다.", parts[2]),
                            Lang::Ja => format!("{line_no}行目：連動元能力ID「{}」が整数ではありません。", parts[2]),
                        });
                        continue;
                    };
                    let Ok(weight) = parts[3].parse::<f64>() else {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：比重「{}」不是有效數字。", parts[3]),
                            Lang::ZhCn => format!("第 {line_no} 行：比重“{}”不是有效数字。", parts[3]),
                            Lang::En => format!("Line {line_no}: weight \"{}\" is not a valid number.", parts[3]),
                            Lang::Ko => format!("{line_no}번째 줄: 가중치 \"{}\"가 유효한 숫자가 아닙니다.", parts[3]),
                            Lang::Ja => format!("{line_no}行目：比率「{}」が有効な数値ではありません。", parts[3]),
                        });
                        continue;
                    };
                    if !weight.is_finite() || !(0.0..=2.0).contains(&weight) {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：比重 {weight} 超出合理範圍（0–2）。"),
                            Lang::ZhCn => format!("第 {line_no} 行：比重 {weight} 超出合理范围（0–2）。"),
                            Lang::En => format!("Line {line_no}: weight {weight} is outside the valid range (0–2)."),
                            Lang::Ko => format!("{line_no}번째 줄: 가중치 {weight}가 허용 범위(0–2)를 벗어났습니다."),
                            Lang::Ja => format!("{line_no}行目：比率 {weight} が有効範囲（0–2）外です。"),
                        });
                        continue;
                    }
                    let ok_dst = check_id(line_no, dst, &mut errors);
                    let ok_src = if src == dst {
                        ok_dst
                    } else {
                        check_id(line_no, src, &mut errors)
                    };
                    if !ok_dst || !ok_src {
                        continue;
                    }
                    mix_count += 1;
                    if mix_count > MAX_MIX_RULES {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：mix 規則總數超過上限 {MAX_MIX_RULES} 條。"),
                            Lang::ZhCn => format!("第 {line_no} 行：mix 规则总数超过上限 {MAX_MIX_RULES} 条。"),
                            Lang::En => format!("Line {line_no}: total mix rules exceed the limit of {MAX_MIX_RULES}."),
                            Lang::Ko => format!("{line_no}번째 줄: mix 규칙 총수가 상한({MAX_MIX_RULES})을 초과했습니다."),
                            Lang::Ja => format!("{line_no}行目：mixルール数が上限（{MAX_MIX_RULES}）を超えています。"),
                        });
                        continue;
                    }
                    if seen.insert(dst) {
                        order.push(dst);
                    }
                    channels
                        .entry(dst)
                        .or_default()
                        .mixes
                        .push(MixTerm { src, weight });
                }
                "remap" => {
                    if parts.len() != 6 {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：remap 格式應為 `remap <編號> <a> <b> <下限> <上限>`。"),
                            Lang::ZhCn => format!("第 {line_no} 行：remap 格式应为 `remap <编号> <a> <b> <下限> <上限>`。"),
                            Lang::En => format!("Line {line_no}: expected `remap <id> <a> <b> <lo> <hi>`."),
                            Lang::Ko => format!("{line_no}번째 줄: `remap <ID> <a> <b> <하한> <상한>` 형식이어야 합니다."),
                            Lang::Ja => format!("{line_no}行目：remap は `remap <ID> <a> <b> <下限> <上限>` 形式で指定してください。"),
                        });
                        continue;
                    }
                    let Ok(attr) = parts[1].parse::<i32>() else {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：屬性編號「{}」不是整數。", parts[1]),
                            Lang::ZhCn => format!("第 {line_no} 行：属性编号“{}”不是整数。", parts[1]),
                            Lang::En => format!("Line {line_no}: attribute ID \"{}\" is not an integer.", parts[1]),
                            Lang::Ko => format!("{line_no}번째 줄: 능력치 ID \"{}\"가 정수가 아닙니다.", parts[1]),
                            Lang::Ja => format!("{line_no}行目：能力ID「{}」が整数ではありません。", parts[1]),
                        });
                        continue;
                    };
                    let Ok(a) = parts[2].parse::<f64>() else {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：倍率 a「{}」不是有效數字。", parts[2]),
                            Lang::ZhCn => format!("第 {line_no} 行：倍率 a“{}”不是有效数字。", parts[2]),
                            Lang::En => format!("Line {line_no}: multiplier `a` (\"{}\") is not a valid number.", parts[2]),
                            Lang::Ko => format!("{line_no}번째 줄: 배율 a(\"{}\")가 유효한 숫자가 아닙니다.", parts[2]),
                            Lang::Ja => format!("{line_no}行目：倍率 a「{}」が有効な数値ではありません。", parts[2]),
                        });
                        continue;
                    };
                    let Ok(b) = parts[3].parse::<f64>() else {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：偏移 b「{}」不是有效數字。", parts[3]),
                            Lang::ZhCn => format!("第 {line_no} 行：偏移 b“{}”不是有效数字。", parts[3]),
                            Lang::En => format!("Line {line_no}: offset `b` (\"{}\") is not a valid number.", parts[3]),
                            Lang::Ko => format!("{line_no}번째 줄: 오프셋 b(\"{}\")가 유효한 숫자가 아닙니다.", parts[3]),
                            Lang::Ja => format!("{line_no}行目：オフセット b「{}」が有効な数値ではありません。", parts[3]),
                        });
                        continue;
                    };
                    let Ok(lo) = parts[4].parse::<i32>() else {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：下限 lo「{}」不是整數。", parts[4]),
                            Lang::ZhCn => format!("第 {line_no} 行：下限 lo“{}”不是整数。", parts[4]),
                            Lang::En => format!("Line {line_no}: lower bound `lo` (\"{}\") is not an integer.", parts[4]),
                            Lang::Ko => format!("{line_no}번째 줄: 하한 lo(\"{}\")가 정수가 아닙니다.", parts[4]),
                            Lang::Ja => format!("{line_no}行目：下限 lo「{}」が整数ではありません。", parts[4]),
                        });
                        continue;
                    };
                    let Ok(hi) = parts[5].parse::<i32>() else {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：上限 hi「{}」不是整數。", parts[5]),
                            Lang::ZhCn => format!("第 {line_no} 行：上限 hi“{}”不是整数。", parts[5]),
                            Lang::En => format!("Line {line_no}: upper bound `hi` (\"{}\") is not an integer.", parts[5]),
                            Lang::Ko => format!("{line_no}번째 줄: 상한 hi(\"{}\")가 정수가 아닙니다.", parts[5]),
                            Lang::Ja => format!("{line_no}行目：上限 hi「{}」が整数ではありません。", parts[5]),
                        });
                        continue;
                    };
                    if !check_id(line_no, attr, &mut errors) {
                        continue;
                    }
                    if !a.is_finite()
                        || !b.is_finite()
                        || a.abs() > 1000.0
                        || b.abs() > 100_000.0
                    {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：remap 數值超出合理範圍（須為有限數字且 |a| ≤ 1000、|b| ≤ 100000）。"),
                            Lang::ZhCn => format!("第 {line_no} 行：remap 数值超出合理范围（须为有限数字且 |a| ≤ 1000、|b| ≤ 100000）。"),
                            Lang::En => format!("Line {line_no}: remap coefficients are out of safe bounds (must be finite with |a| ≤ 1000 and |b| ≤ 100000)."),
                            Lang::Ko => format!("{line_no}번째 줄: remap 계수가 허용 범위를 벗어났습니다 (유한 숫자, |a| ≤ 1000, |b| ≤ 100000)."),
                            Lang::Ja => format!("{line_no}行目：remap 係数が有効範囲外です（有限数かつ |a| ≤ 1000、|b| ≤ 100000）。"),
                        });
                        continue;
                    }
                    if lo < -128 || hi > 127 || lo > hi {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：上下限 [{lo}, {hi}] 不合法（須滿足 -128 ≤ lo ≤ hi ≤ 127）。"),
                            Lang::ZhCn => format!("第 {line_no} 行：上下限 [{lo}, {hi}] 不合法（须满足 -128 ≤ lo ≤ hi ≤ 127）。"),
                            Lang::En => format!("Line {line_no}: clamp bounds [{lo}, {hi}] are invalid (must satisfy -128 ≤ lo ≤ hi ≤ 127)."),
                            Lang::Ko => format!("{line_no}번째 줄: 범위 [{lo}, {hi}]가 잘못되었습니다 (-128 ≤ lo ≤ hi ≤ 127 필요)."),
                            Lang::Ja => format!("{line_no}行目：上下限 [{lo}, {hi}] が不正です（-128 ≤ lo ≤ hi ≤ 127）。"),
                        });
                        continue;
                    }
                    if seen.insert(attr) {
                        order.push(attr);
                    }
                    channels.entry(attr).or_default().remap = Some(RemapRule { a, b, lo, hi });
                }
                "scope" => {
                    if parts.len() != 2 {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：scope 格式應為 `scope <all|watched_only>`。"),
                            Lang::ZhCn => format!("第 {line_no} 行：scope 格式应为 `scope <all|watched_only>`。"),
                            Lang::En => format!("Line {line_no}: expected `scope <all|watched_only>`."),
                            Lang::Ko => format!("{line_no}번째 줄: `scope <all|watched_only>` 형식이어야 합니다."),
                            Lang::Ja => format!("{line_no}行目：scope は `scope <all|watched_only>` 形式で指定してください。"),
                        });
                        continue;
                    }
                    let Some(parsed_scope) = MatchScope::parse_token(parts[1]) else {
                        errors.push(match lang {
                            Lang::ZhTw => format!("第 {line_no} 行：無效的 scope「{}」（只接受 `all` 或 `watched_only`）。", parts[1]),
                            Lang::ZhCn => format!("第 {line_no} 行：无效的 scope“{}”（只接受 `all` 或 `watched_only`）。", parts[1]),
                            Lang::En => format!("Line {line_no}: invalid scope \"{}\" (expected `all` or `watched_only`).", parts[1]),
                            Lang::Ko => format!("{line_no}번째 줄: 잘못된 scope \"{}\" (`all` 또는 `watched_only`만 허용).", parts[1]),
                            Lang::Ja => format!("{line_no}行目：不正な scope「{}」（`all` または `watched_only` のみ有効）。", parts[1]),
                        });
                        continue;
                    };
                    scope = parsed_scope;
                }
                "star_flair_mode" => {
                    if parts.len() != 2 {
                        errors.push(StarParseError::BadModeArity.message(line_no, lang));
                        continue;
                    }
                    match StarFlairMode::parse_token(parts[1]) {
                        Some(mode) => star_flair.mode = mode,
                        None => errors.push(StarParseError::UnknownMode(parts[1].into()).message(line_no, lang)),
                    }
                }
                "star_flair_tier" => {
                    match star_flair::parse_star_tier_directive(&parts) {
                        Ok((tier_num, rule)) => {
                            if let Some(slot) = star_flair.tier_mut(tier_num) {
                                *slot = rule;
                            }
                        }
                        Err(e) => errors.push(e.message(line_no, lang)),
                    }
                }
                other => {
                    errors.push(match lang {
                        Lang::ZhTw => format!("第 {line_no} 行：無法辨識的指令「{other}」，只接受 mix、remap、scope、star_flair_mode 或 star_flair_tier。"),
                        Lang::ZhCn => format!("第 {line_no} 行：无法识别的指令“{other}”，只接受 mix、remap、scope、star_flair_mode 或 star_flair_tier。"),
                        Lang::En => format!("Line {line_no}: unrecognized directive \"{other}\" (only `mix`, `remap`, `scope`, `star_flair_mode`, and `star_flair_tier` are allowed)."),
                        Lang::Ko => format!("{line_no}번째 줄: 알 수 없는 명령어 \"{other}\" (mix, remap, scope, star_flair_mode, star_flair_tier만 허용)."),
                        Lang::Ja => format!("{line_no}行目：不明な命令「{other}」（mix / remap / scope / star_flair_mode / star_flair_tier のみ有効）。"),
                    });
                }
            }
        }

        if errors.is_empty() {
            Ok(Self {
                order,
                channels,
                scope,
                header_note,
                star_flair,
            })
        } else {
            Err(errors)
        }
    }
}

fn headroom_127_is_effective(id: i32, fm20_raw: i32) -> bool {
    match cap127_tier(id) {
        Cap127Tier::FreshSafeOver100 => eval_flair_inline_cf10(fm20_raw).1 > 38,
        Cap127Tier::HeadroomRecommended => fm20_raw > ENGINE_MAX_RAW,
        Cap127Tier::AvoidOver100 | Cap127Tier::FlatTopLowBenefit => false,
    }
}

fn reanchor_to_upper_cap(r: &mut RemapRule) {
    if r.hi > r.lo && (r.a > 1.0 || r.a * PIVOT_TOP_RAW + r.b > r.hi as f64) {
        let a_cap = round3((r.hi as f64 - r.lo as f64) / 95.0);
        r.a = round3(r.a.min(a_cap));
        r.b = round3(r.hi as f64 - r.a * PIVOT_TOP_RAW);
    }
}

/// Largest Remainder (Hamilton) apportionment in integer thousandths (`total = 1000`) across
/// positive weights. Guarantees exact `1.000` sum and idempotency for any channel density.
fn normalize_mix_terms(mixes: &mut [MixTerm]) -> bool {
    if mixes.is_empty() || mixes.iter().any(|m| !m.weight.is_finite()) {
        return false;
    }
    let pos_sum: f64 = mixes
        .iter()
        .filter(|m| m.weight > 0.0)
        .map(|m| m.weight)
        .sum();
    if !pos_sum.is_finite() || pos_sum <= 0.0 {
        return false;
    }

    const TOTAL_UNITS: u32 = 1000;
    let mut units = vec![0u32; mixes.len()];
    let mut remainders: Vec<(usize, f64, f64)> = Vec::with_capacity(mixes.len());
    let mut sum_floors: u32 = 0;

    for (idx, m) in mixes.iter().enumerate() {
        if m.weight <= 0.0 {
            continue;
        }
        let exact = (m.weight / pos_sum) * (TOTAL_UNITS as f64);
        let floored = exact.floor().clamp(0.0, TOTAL_UNITS as f64) as u32;
        let rem = (exact - floored as f64).max(0.0);
        units[idx] = floored;
        sum_floors = sum_floors.saturating_add(floored);
        remainders.push((idx, rem, m.weight));
    }

    if sum_floors > TOTAL_UNITS {
        let mut excess = sum_floors - TOTAL_UNITS;
        remainders.sort_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| b.0.cmp(&a.0))
        });
        for &(idx, _, _) in &remainders {
            if excess == 0 {
                break;
            }
            if units[idx] > 0 {
                units[idx] -= 1;
                excess -= 1;
            }
        }
    } else {
        let leftover = (TOTAL_UNITS - sum_floors) as usize;
        remainders.sort_by(|a, b| {
            b.1.total_cmp(&a.1)
                .then_with(|| b.2.total_cmp(&a.2))
                .then_with(|| a.0.cmp(&b.0))
        });
        for &(idx, _, _) in remainders.iter().take(leftover) {
            units[idx] += 1;
        }
    }

    for (m, u) in mixes.iter_mut().zip(units) {
        m.weight = u as f64 / (TOTAL_UNITS as f64);
    }
    true
}

pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn fmt_float(v: f64) -> String {
    if !v.is_finite() {
        return "0.0".to_string();
    }
    let clean = if v.abs() < 1e-12 { 0.0 } else { v };
    let s = format!("{clean:.6}");
    let trimmed = s.trim_end_matches('0');
    let out = if trimmed.ends_with('.') {
        format!("{trimmed}0")
    } else {
        trimmed.to_string()
    };
    if out == "-0.0" {
        "0.0".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn realism_preset_exact_structure_and_zero_errors() {
        let cfg = LeverConfig::realism();
        let rep = cfg.validate();
        assert!(!rep.has_errors(), "unexpected errors: {:?}", rep.errors);
        assert!(rep.warnings.is_empty(), "unexpected warnings: {:?}", rep.warnings);
        assert_eq!(cfg.active_channel_count(), 20);
        assert_eq!(rep.total_mix_lines, 37);
        assert_eq!(rep.total_remap_lines, 20);
        assert_eq!(rep.total_active_rules(), 57);
        assert_eq!(cfg.active_rule_count(), 57);
        assert!(LeverConfig::parse_strict(DEFAULT_REALISM_CFG).is_ok());
    }

    #[test]
    fn all_three_presets_preserve_safety_bounds_monotonicity_and_unit_mix_sums() {
        for preset in [
            BuiltinPreset::Realism,
            BuiltinPreset::VanillaPace,
            BuiltinPreset::VanillaOff,
        ] {
            let cfg = LeverConfig::from_preset(preset);
            for lang in Lang::ALL {
                let rep = cfg.validate_lang(lang);
                assert!(
                    !rep.has_errors(),
                    "preset {preset:?} ({lang:?}) had validation errors: {:?}",
                    rep.errors
                );
                assert!(
                    rep.warnings.is_empty(),
                    "preset {preset:?} ({lang:?}) had validation warnings: {:?}",
                    rep.warnings
                );
            }

            for (&id, ch) in &cfg.channels {
                if !ch.mixes.is_empty() {
                    let sum = ch.mix_weight_sum();
                    assert!(
                        (sum - 1.0).abs() < 1e-9,
                        "preset {preset:?} channel #{id} mix sum = {sum} != 1.0"
                    );
                }
                if let Some(r) = ch.remap {
                    if supports_headroom_127(id) {
                        assert!(
                            r.hi <= 127,
                            "preset {preset:?} headroom channel #{id} hi={} > 127",
                            r.hi
                        );
                    } else {
                        assert!(
                            r.hi <= ENGINE_MAX_RAW,
                            "preset {preset:?} channel #{id} hi={} > 100",
                            r.hi
                        );
                    }
                    if is_role_avoid_slot(id) {
                        assert!(
                            r.lo >= -27,
                            "preset {preset:?} Avoid slot #{id} lo={} < -27",
                            r.lo
                        );
                    }
                }
            }

            for id in MIN_ATTR_ID..=MAX_ATTR_ID {
                let mut prev = i32::MIN;
                for fm in 1..=20 {
                    if !supports_headroom_127(id) {
                        assert!(
                            !cfg.is_engine_capped_fm(id, fm as f64),
                            "preset {preset:?} non-headroom attr #{id} unexpectedly engine-capped at FM {fm}"
                        );
                    }
                    let cur = cfg.eval_channel_curve(id, (fm * 5) as f64);
                    assert!(
                        cur >= prev,
                        "preset {preset:?} attr #{id} decreased at FM {fm}: prev={prev}, cur={cur}"
                    );
                    prev = cur;
                }
            }
        }
    }

    #[test]
    fn vanilla_pace_modifies_only_pace_and_acceleration() {
        let base = LeverConfig::from_preset(BuiltinPreset::Realism);
        let vp = LeverConfig::from_preset(BuiltinPreset::VanillaPace);
        assert_eq!(vp.modified_channel_count(&base), 2);
        assert!(vp.is_channel_modified_from(49, &base));
        assert!(vp.is_channel_modified_from(53, &base));
        assert!(!vp.is_channel_modified_from(16, &base));
        assert_eq!(vp.channel(49).remap, Some(RemapRule::default()));
        assert_eq!(vp.channel(53).remap, Some(RemapRule::default()));
        assert!(vp.channel(49).mixes.is_empty());
        assert!(vp.channel(53).mixes.is_empty());
    }

    #[test]
    fn vanilla_off_has_zero_rules_and_apply_in_place_returns_false() {
        let off = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        assert!(off.is_empty());
        assert_eq!(off.active_channel_count(), 0);
        assert_eq!(off.active_rule_count(), 0);

        let mut buf = [0u8; 69];
        for (i, b) in buf.iter_mut().enumerate() {
            *b = (i as u8 % 20) * 5;
        }
        let orig = buf;
        assert!(!off.apply_in_place(&mut buf));
        assert_eq!(buf, orig);
    }

    #[test]
    fn apply_in_place_matches_simulate_player_byte_for_byte() {
        let presets = [
            BuiltinPreset::Realism,
            BuiltinPreset::VanillaPace,
            BuiltinPreset::VanillaOff,
        ];

        let mut profiles: Vec<[u8; 69]> = vec![[1u8; 69], [5u8; 69], [60u8; 69], [100u8; 69]];
        let mut mixed = [60u8; 69];
        for i in 0..15 {
            mixed[i] = (i as u8) + 1;
        }
        mixed[15] = 20;
        mixed[16] = 10;
        mixed[17] = 95;
        mixed[22] = 90;
        mixed[25] = 85;
        mixed[32] = 15;
        mixed[38] = 95;
        mixed[49] = 100;
        mixed[53] = 5;
        mixed[67] = 10;
        profiles.push(mixed);

        for preset in presets {
            let cfg = LeverConfig::from_preset(preset);
            let expect_active = !cfg.is_empty();
            for p in &profiles {
                let sim = cfg.simulate_player(p);
                let mut buf = *p;
                let applied = cfg.apply_in_place(&mut buf);
                assert_eq!(applied, expect_active);
                assert_eq!(&buf[..15], &p[..15]);
                for i in 0..69 {
                    assert_eq!(
                        buf[i], sim[i] as u8,
                        "preset {preset:?} slot #{i} mismatch: in_place={} vs sim={}",
                        buf[i], sim[i] as u8
                    );
                }
            }
        }
    }

    #[test]
    fn snapshot_non_chaining_bankers_rounding_and_signed_i8_clamp() {
        let cfg = LeverConfig::realism();
        let mut p = [60u8; 69];
        p[22] = 80;
        let out = cfg.simulate_player(&p);
        assert_eq!(out[25], 64);
        assert_eq!(out[22], 85);

        let tie_cfg = LeverConfig::parse(
            "remap 22 0.5 32.5 1 100\nremap 24 0.5 33.5 1 100\n",
        );
        let tie_p = [60u8; 69];
        let tie_out = tie_cfg.simulate_player(&tie_p);
        assert_eq!(tie_out[22], 62);
        assert_eq!(tie_out[24], 64);

        let extreme = LeverConfig::parse(
            "remap 15 10.0 0.0 -200 200\nremap 16 10.0 -1000.0 -200 200\n",
        );
        let mut buf = [60u8; 69];
        assert!(extreme.apply_in_place(&mut buf));
        assert_eq!(buf[15] as i8, 127);
        assert_eq!(buf[16] as i8, -128);
    }

    #[test]
    fn roundtrip_serialize_parse_preserves_simulation() {
        for preset in [
            BuiltinPreset::Realism,
            BuiltinPreset::VanillaPace,
            BuiltinPreset::VanillaOff,
        ] {
            let orig = LeverConfig::from_preset(preset);
            let text = orig.serialize();
            let reparsed = LeverConfig::parse_strict(&text).expect("serialized preset must parse strictly");
            assert_eq!(orig.active_channel_count(), reparsed.active_channel_count());
            assert_eq!(orig.active_rule_count(), reparsed.active_rule_count());

            let mut player = [60u8; 69];
            player[16] = 25;
            player[22] = 90;
            player[32] = 80;
            player[49] = 95;
            player[53] = 95;
            assert_eq!(orig.simulate_player(&player), reparsed.simulate_player(&player));
        }
    }

    #[test]
    fn strict_parser_rejects_locked_positions_and_out_of_range() {
        for slot in 0..MIN_ATTR_ID {
            let cfg_txt = format!("remap {slot} 2.0 -60.0 1 100\n");
            let errs = LeverConfig::parse_strict(&cfg_txt).unwrap_err();
            assert_eq!(errs.len(), 1);
            assert!(errs[0].contains(&format!("#{slot}")));
            assert!(errs[0].contains("#0–#14"));

            let mix_txt = format!("mix 15 {slot} 0.5\n");
            let errs_m = LeverConfig::parse_strict(&mix_txt).unwrap_err();
            assert_eq!(errs_m.len(), 1);
            assert!(errs_m[0].contains(&format!("#{slot}")));
        }

        assert!(LeverConfig::parse_strict("remap -1 1 0 1 100\n").is_err());
        assert!(LeverConfig::parse_strict("remap 69 1 0 1 100\n").is_err());
        assert!(LeverConfig::parse_strict("mix 69 15 1.0\n").is_err());

        assert!(LeverConfig::parse_strict("remap 22 1 0 -129 100\n").is_err());
        assert!(LeverConfig::parse_strict("remap 22 1 0 1 128\n").is_err());
        assert!(LeverConfig::parse_strict("remap 22 1 0 80 20\n").is_err());

        assert!(LeverConfig::parse_strict("mix 22 22 -0.1\n").is_err());
        assert!(LeverConfig::parse_strict("mix 22 22 2.5\n").is_err());
        assert!(LeverConfig::parse_strict("scale 22 2.0\n").is_err());

        let with_bom = "\u{feff}remap 22 2.0 -60.0 -30 127\n";
        let parsed = LeverConfig::parse_strict(with_bom).unwrap();
        assert_eq!(parsed.active_rule_count(), 1);
    }

    #[test]
    fn warns_on_int8_overflow_and_mix_sum_drift() {
        let mut cfg = LeverConfig::realism();
        cfg.ensure_channel(53).remap = Some(RemapRule {
            a: 1.0,
            b: 0.0,
            lo: 1,
            hi: 130,
        });
        let rep = cfg.validate();
        assert!(rep.has_errors());

        let mut drift = LeverConfig::realism();
        drift.ensure_channel(52).mixes = vec![MixTerm { src: 52, weight: 0.5 }];
        let rep2 = drift.validate();
        assert!(!rep2.has_errors());
        assert!(!rep2.warnings.is_empty());
    }

    #[test]
    fn eval_channel_curve_matches_apply_in_place_on_ties_and_i8_clamps() {
        let tie_cfg = LeverConfig::parse_strict(
            "mix 22 22 0.012\nmix 22 38 0.988\nremap 22 1.5 0 1 100\n",
        )
        .unwrap();
        for raw in 1..=100u8 {
            let p = [raw; 69];
            let sim = tie_cfg.simulate_player(&p)[22];
            let curve = tie_cfg.eval_channel_curve(22, raw as f64);
            assert_eq!(curve, sim as i32, "tie parity drift at raw={raw}");
        }

        for preset in [BuiltinPreset::Realism, BuiltinPreset::VanillaPace] {
            let cfg = LeverConfig::from_preset(preset);
            for raw in 1..=100u8 {
                let p = [raw; 69];
                let sim = cfg.simulate_player(&p);
                for id in MIN_ATTR_ID..=MAX_ATTR_ID {
                    assert_eq!(
                        cfg.eval_channel_curve(id, raw as f64),
                        sim[id as usize] as i32,
                        "preset {preset:?} attr #{id} raw={raw} curve vs sim drift"
                    );
                }
            }
        }

        let mut extreme = LeverConfig::parse("remap 22 10.0 0.0 -200 200\n");
        assert_eq!(extreme.eval_channel_curve(22, 60.0), 127);
        extreme.ensure_channel(22).remap = Some(RemapRule {
            a: 10.0,
            b: -1000.0,
            lo: -200,
            hi: 200,
        });
        assert_eq!(extreme.eval_channel_curve(22, 60.0), -128);
        assert_eq!(extreme.help_example_12_18(22), (-128.0_f64) / 5.0);

        let mix_only = LeverConfig::parse_strict("mix 22 22 1.5\nmix 22 38 0.5\n").unwrap();
        assert_eq!(mix_only.clamp_status_fm(22, 18.0), Some(true));
        assert_eq!(mix_only.clamp_status_fm(22, 2.0), None);
    }

    #[test]
    fn fmt_float_precision_bounds_normalize_and_plain_diffs_mix_weights() {
        assert!(LeverConfig::parse_strict("remap 22 1e308 0 1 100\n").is_err());
        assert!(LeverConfig::parse_strict("remap 22 1 1e308 1 100\n").is_err());
        let mut bad = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        bad.ensure_channel(22).remap = Some(RemapRule {
            a: 1e308,
            b: 0.0,
            lo: 1,
            hi: 100,
        });
        assert!(bad.validate().has_errors());

        let precise = LeverConfig::parse_strict("remap 22 1 0.5004 1 100\n").unwrap();
        let ser = precise.serialize();
        assert!(ser.contains("0.5004"), "serialized text lost 4th decimal: {ser}");
        let reparsed = LeverConfig::parse_strict(&ser).unwrap();
        assert_eq!(
            precise.eval_channel_curve(22, 60.0),
            reparsed.eval_channel_curve(22, 60.0)
        );
        assert_eq!(fmt_float(f64::INFINITY), "0.0");
        assert_eq!(fmt_float(-0.0), "0.0");

        let mut ch_zero = ChannelRule {
            mixes: vec![MixTerm { src: 22, weight: 0.0 }],
            remap: None,
        };
        assert!(!ch_zero.normalize_mixes());

        let mut custom = LeverConfig::parse_strict("mix 22 15 0.0\n").unwrap();
        custom.set_help_share(22, 0.30);
        let ch = custom.channel(22);
        assert!((ch.mix_weight_sum() - 1.0).abs() < 1e-6);
        assert!(ch.mixes.iter().any(|m| m.src == 22 && (m.weight - 0.70).abs() < 1e-3));
        assert!(ch.mixes.iter().any(|m| m.src == 15 && (m.weight - 0.30).abs() < 1e-3));

        let base = LeverConfig::realism();
        let mut rebalanced = base.clone();
        for m in &mut rebalanced.ensure_channel(22).mixes {
            if m.src == 38 {
                m.weight = 0.05;
            } else if m.src == 25 {
                m.weight = 0.15;
            }
        }
        assert_eq!(rebalanced.modified_channel_count(&base), 1);
        let diffs = rebalanced.plain_diffs_from(&base);
        assert!(
            diffs
                .iter()
                .any(|d| d.id == 22 && matches!(d.kind, PlainDiffKind::MixWeights)),
            "expected MixWeights diff for #22, got {diffs:?}"
        );

        let empty_imported = LeverConfig::parse_strict("").unwrap();
        let vanilla_off = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        assert!(empty_imported.has_same_rules(&vanilla_off));

        let has_cjk = |s: &str| s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
        for bad_w in [-0.2, 2.5, f64::NAN] {
            let mut bad_mix = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
            bad_mix.ensure_channel(22).mixes = vec![MixTerm { src: 22, weight: bad_w }];
            for lang in Lang::ALL {
                let rep = bad_mix.validate_lang(lang);
                assert!(rep.has_errors(), "expected error for weight {bad_w} in {lang:?}");
                if matches!(lang, Lang::En | Lang::Ko) {
                    for e in &rep.errors {
                        assert!(!has_cjk(e), "CJK leaked into {lang:?} mix weight error: {e}");
                    }
                }
            }
        }
    }

    #[test]
    fn fm27_2_0_upper_cap_warnings_foot_bypass_set_gap_a_and_ieee754_guardrail() {
        let has_cjk = |s: &str| s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));

        let legacy = LeverConfig::parse_strict("remap 38 2.25 -75.0 -55 127\n").unwrap();
        assert_eq!(legacy.eval_channel_curve(38, 100.0), 127);
        assert!(legacy.is_engine_capped_fm(38, 20.0));
        assert!(legacy.is_engine_capped_fm(38, 16.0));
        assert!(!legacy.is_engine_capped_fm(38, 15.0));
        for lang in Lang::ALL {
            let rep = legacy.validate_lang(lang);
            assert!(!rep.has_errors(), "legacy hi=127 must not error in {lang:?}");
            assert_eq!(
                rep.warnings.len(),
                1,
                "expected 1 engine-cap warning for #38 hi=127 in {lang:?}: {:?}",
                rep.warnings
            );
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!has_cjk(&rep.warnings[0]), "CJK leaked into {lang:?} warning: {}", rep.warnings[0]);
            }
        }

        for foot_id in [39, 40] {
            assert!(is_foot_attr(foot_id));
            assert_eq!(cap127_tier(foot_id), Cap127Tier::AvoidOver100);
            assert!(!supports_headroom_127(foot_id));
            assert_eq!(pivot_raw_for(foot_id, 2.0), PIVOT_RAW);
            assert_eq!(pivot_fm_for(foot_id, 2.0), 12);
            let foot_hi = LeverConfig::parse_strict(&format!("remap {foot_id} 1.5 -30.0 1 127\n")).unwrap();
            assert_eq!(foot_hi.eval_channel_curve(foot_id, 100.0), 120);
            assert!(!foot_hi.is_engine_capped_fm(foot_id, 20.0));
            let foot_lo = LeverConfig::parse_strict(&format!("remap {foot_id} 1.0 0.0 0 100\n")).unwrap();
            for lang in Lang::ALL {
                let rep_hi = foot_hi.validate_lang(lang);
                assert!(!rep_hi.has_errors());
                assert_eq!(
                    rep_hi.warnings.len(),
                    1,
                    "foot #{foot_id} hi=127 must warn in {lang:?}: {:?}",
                    rep_hi.warnings
                );
                let rep_lo = foot_lo.validate_lang(lang);
                assert!(!rep_lo.has_errors());
                assert_eq!(
                    rep_lo.warnings.len(),
                    1,
                    "foot #{foot_id} lo=0 must warn in {lang:?}: {:?}",
                    rep_lo.warnings
                );
            }
        }

        let base = LeverConfig::realism();
        for id in [21, 25, 33, 67] {
            let r = base.channel(id).remap.unwrap();
            assert!((r.a - 1.4).abs() < 1e-9 && (r.b - (-24.2)).abs() < 1e-9);
            assert_eq!(r.hi, 116);
            assert_eq!(base.eval_channel_curve(id, 100.0), 116);
        }

        let mut custom = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        custom.set_gap_a(26, 1.5, -60, &base);
        let r26 = custom.channel(26).remap.unwrap();
        assert_eq!(r26, RemapRule { a: 1.5, b: -50.0, lo: -60, hi: 100 });
        assert_eq!(pivot_fm_for(26, 1.5), 20);

        custom.set_gap_a(26, 0.8, -60, &base);
        let r26_comp = custom.channel(26).remap.unwrap();
        assert_eq!(r26_comp, RemapRule { a: 0.8, b: 12.0, lo: -60, hi: 100 });
        assert_eq!(pivot_fm_for(26, 0.8), 12);

        custom.set_gap_a(39, 1.5, 1, &base);
        let r39 = custom.channel(39).remap.unwrap();
        assert_eq!(r39, RemapRule { a: 1.5, b: -30.0, lo: 1, hi: 100 });

        let mut snapped = base.clone();
        snapped.ensure_channel(22).remap = Some(RemapRule { a: 2.25, b: -75.0, lo: -55, hi: 127 });
        assert_eq!(snapped.validate().warnings.len(), 1);
        assert!(snapped.is_channel_modified_from(22, &base));
        snapped.set_gap_a(22, 1.0, -27, &base);
        assert_eq!(
            snapped.channel(22).remap,
            Some(RemapRule { a: 1.0, b: 0.0, lo: 1, hi: 100 })
        );
        assert!(snapped.validate().warnings.is_empty());
        snapped.set_gap_a(22, 1.8, -27, &base);
        assert_eq!(
            snapped.channel(22).remap,
            Some(RemapRule { a: 1.8, b: -48.4, lo: -27, hi: 100 })
        );
        snapped.ensure_channel(22).remap = Some(RemapRule { a: 2.25, b: -75.0, lo: -55, hi: 127 });
        snapped.set_gap_a(22, 1.55, -27, &base);
        assert_eq!(
            snapped.channel(22).remap,
            Some(RemapRule { a: 1.55, b: -33.275, lo: -27, hi: 100 })
        );
        assert!(snapped.validate().warnings.is_empty());
        assert!(!snapped.is_channel_modified_from(22, &base));

        // Snapping headroom-enabled Realism channels (#25 hi=116, #41 hi=105) back to baseline restores exact b
        snapped.set_gap_a(25, 1.5, -27, &base);
        snapped.set_gap_a(25, 1.4, -27, &base);
        assert_eq!(snapped.channel(25).remap, base.channel(25).remap);
        snapped.set_gap_a(41, 1.3, -27, &base);
        snapped.set_gap_a(41, 1.2, -27, &base);
        assert_eq!(snapped.channel(41).remap, base.channel(41).remap);

        let mut pace_exp = base.clone();
        pace_exp.set_gap_a(53, 1.35, -10, &base);
        assert_eq!(
            pace_exp.channel(53).remap,
            Some(RemapRule { a: 1.35, b: -22.75, lo: -10, hi: 100 })
        );
        pace_exp.set_gap_a(53, 0.74, -10, &base);
        assert_eq!(
            pace_exp.channel(53).remap,
            Some(RemapRule { a: 0.74, b: 16.9, lo: 1, hi: 100 })
        );
        assert!(!pace_exp.is_channel_modified_from(53, &base));
    }

    #[test]
    fn channel_pivot_uses_linear_fixed_point_or_bounds() {
        let mut cfg = LeverConfig::realism();
        for (id, fm, raw) in [
            (38, 12, 60.5), (20, 12, 61.0), (25, 12, 60.5),
            (41, 12, 58.0), (49, 13, 65.0), (53, 13, 65.0),
        ] {
            let (actual_fm, actual_raw) = cfg.channel_pivot(id);
            assert_eq!(actual_fm, fm, "#{id}");
            assert!((actual_raw - raw).abs() < 1e-9, "#{id}: {actual_raw}");
        }
        assert_eq!(cfg.channel_pivot(26), (12, 60.0));
        let vanilla_pace = LeverConfig::from_preset(BuiltinPreset::VanillaPace);
        assert_eq!(vanilla_pace.channel_pivot(53), (12, 60.0));
        cfg.set_gap_a(26, 1.5, -60, &LeverConfig::realism());
        assert_eq!(cfg.channel_pivot(26), (20, 100.0));
        for (a, b) in [(1.0, 0.0), (1.00001, -0.0006), (2.0, -4.9), (2.0, -101.0), (2.0, f64::NAN)] {
            assert_eq!(RemapRule { a, b, ..Default::default() }.effective_pivot_raw(), None);
        }
    }

    #[test]
    fn realism_set_gap_a_is_continuous_preserves_cap100_and_avoid_floors() {
        let base = LeverConfig::realism();
        assert_eq!(base.channels.len(), 20);
        for (&id, ch) in &base.channels {
            let r = ch.remap.unwrap();
            for a in [r.a - 0.01, r.a + 0.01] {
                let mut cfg = base.clone();
                cfg.set_gap_a(id, a, r.lo, &base);
                for fm in 1..=20 {
                    let x = (fm * 5) as f64;
                    let delta = cfg.eval_channel_curve(id, x) - base.eval_channel_curve(id, x);
                    assert!(delta.abs() <= 1, "#{id} at {a} FM {fm}: {delta}");
                }
                assert!(cfg.preview_option_c_optimization().is_empty(), "#{id} at {a}");
            }
            let mut cfg = base.clone();
            let pivot = r.effective_pivot_raw().unwrap();
            for a in [0.99, 1.0, 1.01, r.a] {
                cfg.set_gap_a(id, a, r.lo, &base);
                let edited = cfg.channel(id).remap.unwrap();
                assert_eq!(edited.hi, r.hi, "#{id} at {a}");
                assert_eq!(edited.b, round3(pivot * (1.0 - a)), "#{id} at {a}");
            }
            assert_eq!(cfg, base, "#{id} must snap back exactly");
        }
        for id in [21, 25, 33, 67, 41] {
            let mut cfg = base.clone();
            let r = base.channel(id).remap.unwrap();
            assert!(cfg.set_headroom_127(id, false));
            assert_eq!(cfg.eval_channel_curve(id, 60.0), base.eval_channel_curve(id, 60.0));
            for a in [r.a - 0.01, r.a] {
                cfg.set_gap_a(id, a, r.lo, &base);
                assert_eq!(cfg.channel(id).remap.unwrap().hi, 100);
            }
            assert_eq!(cfg.channel(id).remap, Some(RemapRule { hi: 100, ..r }));
            assert!(cfg.preview_option_c_optimization().is_empty());
        }
        let mut count = 0;
        for id in (MIN_ATTR_ID..=MAX_ATTR_ID).filter(|&id| is_role_avoid_slot(id)) {
            // Mirror GUI PrecompTier::safe_lo; the GUI also exercises the actual tiers.
            let safe_lo = match id {
                16 | 22 | 38 => -60,
                25 | 67 => -40,
                35 => -30,
                52 | 53 => -10,
                _ => 1,
            };
            let mut direct = base.clone();
            direct.set_gap_a(id, 4.0, safe_lo, &base);
            let mut via_vanilla = base.clone();
            via_vanilla.set_gap_a(id, 1.0, safe_lo, &base);
            via_vanilla.set_gap_a(id, 4.0, safe_lo, &base);
            let lo = via_vanilla.channel(id).remap.unwrap().lo;
            assert!(lo >= -27, "#{id}");
            if base.channel(id).remap.is_some_and(|r| r.lo == -27) {
                assert_eq!(lo, -27, "#{id} must restore the calibrated floor");
            }
            assert_eq!(via_vanilla, direct, "#{id}");
            count += 1;
        }
        assert_eq!(count, 12);
    }

    fn assert_gap_step_continuous(id: i32, before: &LeverConfig, after: &LeverConfig) {
        for fm in 1..=20 {
            let x = (fm * 5) as f64;
            let delta = after.eval_channel_curve(id, x) - before.eval_channel_curve(id, x);
            assert!(delta.abs() <= 1, "#{id} FM {fm}: {delta}");
        }
    }

    #[test]
    fn legacy_balanced_and_custom_anchor_20_gap_steps_roundtrip() {
        let base = LeverConfig::realism();
        for (id, rule) in [
            (38, "remap 38 1.65 -65 -60 100"),
            (25, "remap 25 1.45 -45 -40 100"),
            (20, "remap 20 1.35 -35 -30 100"),
            (53, "remap 53 0.85 9 1 100"),
            (38, "remap 38 1.5 -50 -27 100"),
        ] {
            let original = LeverConfig::parse_strict(rule).unwrap();
            let r = original.channel(id).remap.unwrap();
            let mut cfg = original.clone();
            for a in [r.a - 0.01, r.a + 0.01] {
                cfg.set_gap_a(id, a, r.lo, &base);
                assert_eq!(cfg.channel(id).remap.unwrap().a, round3(a));
                assert_gap_step_continuous(id, &original, &cfg);
                cfg.set_gap_a(id, r.a, r.lo, &base);
                assert_eq!(cfg, original, "{rule} via {a}");
            }
        }
    }

    #[test]
    fn set_gap_a_legacy_balanced_crosses_realism_slope_and_back_without_jumps() {
        let base = LeverConfig::realism();
        let original = LeverConfig::parse_strict("remap 38 1.65 -65 -60 100").unwrap();
        let mut cfg = original.clone();
        for step in (150..165).rev().chain(151..=165) {
            let before = cfg.clone();
            cfg.set_gap_a(38, f64::from(step) / 100.0, -60, &base);
            assert_gap_step_continuous(38, &before, &cfg);
            if step == 155 {
                assert_eq!(
                    cfg.channel(38).remap,
                    Some(RemapRule { a: 1.55, b: -55.0, lo: -60, hi: 100 })
                );
            }
        }
        assert_eq!(cfg, original);
    }

    #[test]
    fn set_gap_a_custom_pivot_crosses_realism_slope_without_jumps() {
        let base = LeverConfig::realism();
        let mut cfg = LeverConfig::parse_strict("remap 38 1.50 -25 -40 100").unwrap();
        for step in 151..=160 {
            let before = cfg.clone();
            let a = f64::from(step) / 100.0;
            cfg.set_gap_a(38, a, -60, &base);
            assert_gap_step_continuous(38, &before, &cfg);
            assert_eq!(
                cfg.channel(38).remap,
                Some(RemapRule { a, b: round3(50.0 * (1.0 - a)), lo: -40, hi: 100 })
            );
        }
    }

    #[test]
    fn set_gap_a_custom_fm12_step_is_not_an_overextended_cap_reset() {
        let base = LeverConfig::realism();
        let mut cfg = LeverConfig::parse_strict("remap 38 1.56 -33.6 -40 127").unwrap();
        let before = cfg.clone();
        cfg.set_gap_a(38, 1.55, -60, &base);
        assert_gap_step_continuous(38, &before, &cfg);
        assert_eq!(
            cfg.channel(38).remap,
            Some(RemapRule { a: 1.55, b: -33.0, lo: -40, hi: 127 })
        );
    }

    #[test]
    fn set_gap_a_realism_pivot_snaps_back_exactly() {
        let base = LeverConfig::realism();
        let mut cfg = base.clone();
        cfg.set_gap_a(38, 1.60, -60, &base);
        assert_eq!(cfg.channel(38).remap.unwrap().a, 1.60);
        cfg.set_gap_a(38, 1.55, -60, &base);
        assert_eq!(cfg, base);
        assert_eq!(
            cfg.channel(38).remap,
            Some(RemapRule { a: 1.55, b: -33.275, lo: -27, hi: 100 })
        );
    }

    #[test]
    fn set_gap_a_top_anchor_baseline_does_not_replace_custom_interior_pivot() {
        let base = LeverConfig::parse_strict("remap 38 1.40 -40 -27 100").unwrap();
        let mut cfg = LeverConfig::parse_strict("remap 38 1.50 -30 -27 100").unwrap();
        cfg.set_gap_a(38, 1.40, -60, &base);
        assert_eq!(
            cfg.channel(38).remap,
            Some(RemapRule { a: 1.40, b: -24.0, lo: -27, hi: 100 })
        );
    }

    #[test]
    fn gap_step_after_removing_full_headroom_keeps_fm12_anchor() {
        let base = LeverConfig::realism();
        let mut count = 0;
        for id in (MIN_ATTR_ID..=MAX_ATTR_ID).filter(|&id| supports_headroom_127(id)) {
            let mut cfg = base.clone();
            assert!(cfg.set_headroom_127(id, true));
            cfg.set_gap_a(id, 4.0, -27, &base);
            assert_eq!(cfg.channel(id).remap.unwrap().hi, 127);
            assert!(cfg.set_headroom_127(id, false));
            assert_eq!(cfg.eval_channel_curve(id, 60.0), 60, "#{id}");
            let capped = cfg.clone();
            cfg.set_gap_a(id, 3.99, -27, &base);
            let r = cfg.channel(id).remap.unwrap();
            assert_eq!((r.a, r.hi), (3.99, 100), "#{id}");
            assert_eq!(cfg.eval_channel_curve(id, 60.0), 60, "#{id}");
            assert_gap_step_continuous(id, &capped, &cfg);
            count += 1;
        }
        assert_eq!(count, 10);
    }

    #[test]
    fn non_realism_expansion_after_compression_matches_direct_top_anchor() {
        let base = LeverConfig::realism();
        let mut cfg = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        let mut direct = cfg.clone();
        cfg.set_gap_a(26, 0.8, -60, &base);
        assert_eq!(cfg.channel(26).remap.unwrap().b, 12.0);
        cfg.set_gap_a(26, 4.0, -60, &base);
        direct.set_gap_a(26, 4.0, -60, &base);
        assert_eq!(cfg, direct);
        assert_eq!(cfg.channel(26).remap, Some(RemapRule { a: 4.0, b: -300.0, lo: -60, hi: 100 }));
    }

    #[test]
    fn star_flair_directives_roundtrip_validate_and_reject_unsafe_eff_above_100() {
        let bal = LeverConfig::realism();
        assert!(!bal.star_flair.is_enabled());
        assert!(!bal.serialize().contains("star_flair_"));

        let txt = "\
star_flair_mode beyond_cap
star_flair_tier 1 145 6500 or 75 75 80 45 none
star_flair_tier 2 158 7200 and 82 80 88 65 PMtt,PMoo
star_flair_tier 3 170 8200 and 88 85 98 90 PMtt,PMok,PMoo
";
        let cfg = LeverConfig::parse_strict(txt).expect("valid star_flair config");
        assert!(!cfg.is_empty());
        assert_eq!(cfg.active_rule_count(), 1);
        assert_eq!(cfg.star_flair.mode, StarFlairMode::BeyondCap);
        assert!(cfg.star_flair.mode.uses_pressing_hook());
        assert!(cfg.star_flair.mode.uses_commentary_hook());
        assert_eq!(cfg.star_flair.t3.live_eff_flair, 90);
        assert_eq!(
            cfg.star_flair.t3.ppm_mask,
            PPM_BIT_PMTT | PPM_BIT_PMOK | PPM_BIT_PMOO
        );

        let serialized = cfg.serialize();
        let reparsed = LeverConfig::parse_strict(&serialized).expect("round-trip must parse");
        assert_eq!(reparsed.star_flair, cfg.star_flair);
        assert!(reparsed.has_same_rules(&cfg));
        assert!(!reparsed.validate().has_errors());

        let unsafe_eff = "\
star_flair_mode beyond_cap
star_flair_tier 3 170 8200 and 88 85 98 115 PMtt
";
        let errs = LeverConfig::parse_strict(unsafe_eff)
            .expect_err("live_eff > 100 must be rejected");
        assert!(errs[0].contains("100"), "unexpected error: {:?}", errs);

        let pmro_cfg = LeverConfig::parse_strict(
            "star_flair_mode vanilla_cap\nstar_flair_tier 3 170 8200 and 88 85 98 90 PMtt,PMro\n",
        )
        .expect("PMro opt-in must parse");
        assert_eq!(pmro_cfg.star_flair.mode, StarFlairMode::VanillaCap);
        assert!(!pmro_cfg.star_flair.mode.uses_live_boost());
        let rep = pmro_cfg.validate();
        assert!(!rep.has_errors());
        assert!(!rep.warnings.is_empty(), "PMro should emit an AI warning");
    }

    #[test]
    fn match_scope_directive_roundtrips_and_validates_strictly() {
        let bal = LeverConfig::realism();
        assert_eq!(bal.scope, MatchScope::All);
        assert!(
            !bal.serialize().lines().any(|l| l.trim() == "scope watched_only" || l.trim() == "scope all"),
            "default All scope should keep levers.cfg backward-compatible"
        );

        let mut watched = bal.clone();
        watched.scope = MatchScope::WatchedOnly;
        let text = watched.serialize();
        assert!(text.lines().any(|l| l.trim() == "scope watched_only"));

        let parsed_strict = LeverConfig::parse_strict(&text).expect("strict parse of watched_only");
        let parsed_perm = LeverConfig::parse(&text);
        assert_eq!(parsed_strict.scope, MatchScope::WatchedOnly);
        assert_eq!(parsed_perm.scope, MatchScope::WatchedOnly);

        assert!(watched.has_same_rules(&bal));
        assert!(!watched.has_same_config(&bal));
        assert!(watched.has_same_config(&parsed_strict));

        let override_cfg =
            LeverConfig::parse_strict("scope watched_only\nscope ALL # back to all\nremap 22 1.65 -65 -60 100\n")
                .expect("override scope");
        assert_eq!(override_cfg.scope, MatchScope::All);

        for bad in ["scope", "scope all extra", "scope full_detail_only"] {
            for lang in Lang::ALL {
                assert!(
                    LeverConfig::parse_strict_lang(bad, lang).is_err(),
                    "expected error for {bad:?} in {lang:?}"
                );
            }
        }
    }

    #[test]
    fn scope_and_star_flair_directives_coexist_and_roundtrip_in_one_levers_cfg() {
        let txt = "\
scope watched_only
mix 22 38 0.25
remap 22 2.25 -75 -55 127
remap 49 0.85 9 1 100
star_flair_mode beyond_cap
star_flair_tier 1 145 6500 or 75 75 80 45 none
star_flair_tier 2 158 7200 and 82 80 88 65 PMtt,PMoo
star_flair_tier 3 170 8200 and 88 85 98 90 PMtt,PMok,PMoo
";
        for lang in Lang::ALL {
            let cfg = LeverConfig::parse_strict_lang(txt, lang)
                .unwrap_or_else(|e| panic!("five-directive config must parse in {lang:?}: {e:?}"));
            assert_eq!(cfg.scope, MatchScope::WatchedOnly);
            assert_eq!(cfg.star_flair.mode, StarFlairMode::BeyondCap);
            assert_eq!(cfg.star_flair.t3.live_eff_flair, 90);
            assert_eq!(cfg.channel(22).mixes.len(), 1);
            assert_eq!(cfg.channel(49).remap, Some(RemapRule { a: 0.85, b: 9.0, lo: 1, hi: 100 }));
        }

        let cfg = LeverConfig::parse_strict(txt).expect("five-directive config must parse");
        assert!(!cfg.is_empty());
        assert!(!cfg.validate().has_errors());

        let serialized = cfg.serialize();
        assert!(serialized.lines().any(|l| l.trim() == "scope watched_only"));
        assert!(serialized.contains("star_flair_mode beyond_cap"));
        let strict = LeverConfig::parse_strict(&serialized).expect("serialized text must re-parse");
        let permissive = LeverConfig::parse(&serialized);
        for reparsed in [&strict, &permissive] {
            assert_eq!(reparsed.scope, cfg.scope);
            assert_eq!(reparsed.star_flair, cfg.star_flair);
            assert_eq!(reparsed.channels, cfg.channels);
            assert!(reparsed.has_same_config(&cfg));
        }
        assert_eq!(strict.serialize(), serialized, "serialize must be a fixed point");

        let mut all_scope = cfg.clone();
        all_scope.scope = MatchScope::All;
        assert!(all_scope.has_same_rules(&cfg));
        assert!(!all_scope.has_same_config(&cfg));
        let all_text = all_scope.serialize();
        assert!(!all_text.lines().any(|l| l.trim().starts_with("scope ")));
        let all_reparsed = LeverConfig::parse_strict(&all_text).expect("scope all text must parse");
        assert_eq!(all_reparsed.scope, MatchScope::All);
        assert_eq!(all_reparsed.star_flair, cfg.star_flair);

        let star_only = LeverConfig::parse_strict("scope watched_only\nstar_flair_mode vanilla_cap\n")
            .expect("scope + star_flair_mode must parse");
        assert_eq!(star_only.scope, MatchScope::WatchedOnly);
        assert!(!star_only.is_empty());

        for lang in Lang::ALL {
            let errs = LeverConfig::parse_strict_lang("bogus 1 2 3\n", lang)
                .expect_err("unknown directive must be rejected");
            for name in ["mix", "remap", "scope", "star_flair_mode", "star_flair_tier"] {
                assert!(errs[0].contains(name), "{lang:?} diagnostic must list {name}: {errs:?}");
            }
        }
    }

    #[test]
    fn star_flair_is_a_setting_diff_and_survives_a_preset_switch() {
        let bal = LeverConfig::realism();
        let mut star = LeverConfig::realism();
        star.star_flair.mode = StarFlairMode::CommentaryOnly;
        assert_eq!(star.setting_diff_count(&bal), 1);
        assert_eq!(bal.setting_diff_count(&star), 1);
        let mut tier_only = LeverConfig::realism();
        tier_only.star_flair.t2.min_ca = 151;
        assert_eq!(tier_only.setting_diff_count(&bal), 1);
        let mut both = star.clone();
        both.scope = MatchScope::WatchedOnly;
        assert_eq!(both.setting_diff_count(&bal), 2);
        assert_eq!(bal.setting_diff_count(&bal.clone()), 0);

        let switched = both.with_preset_rules(BuiltinPreset::VanillaOff);
        assert_eq!(switched.scope, MatchScope::WatchedOnly);
        assert_eq!(switched.star_flair, both.star_flair);
        assert_eq!(switched.active_channel_count(), 0);
        assert!(!switched.is_empty(), "Star still on after switching to Vanilla Off");
        assert!(switched.has_same_attribute_rules(&LeverConfig::from_preset(BuiltinPreset::VanillaOff)));
        assert!(!switched.has_same_rules(&LeverConfig::from_preset(BuiltinPreset::VanillaOff)));
    }

    #[test]
    fn zh_cn_parse_errors_use_double_quotes_not_corner_quotes() {
        let cases = [
            "mix x 15 0.5\n",
            "mix 15 x 0.5\n",
            "mix 15 16 x\n",
            "remap x 1.0 0 0 100\n",
            "remap 15 x 0 0 100\n",
            "remap 15 1.0 x 0 100\n",
            "remap 15 1.0 0 x 100\n",
            "remap 15 1.0 0 0 x\n",
            "scope invalid\n",
            "bogus 1 2 3\n",
        ];
        for src in cases {
            let errs = LeverConfig::parse_strict_lang(src, Lang::ZhCn).expect_err(src);
            for err in &errs {
                assert!(!err.contains('「') && !err.contains('」'), "{src:?} -> {err}");
            }
        }
    }

    #[test]
    fn fm27_2_0_54_slot_partition_and_bypass_predicates() {
        let mut fresh = Vec::new();
        let mut headroom = Vec::new();
        let mut avoid = Vec::new();
        let mut flat_top = Vec::new();
        for id in MIN_ATTR_ID..=MAX_ATTR_ID {
            match cap127_tier(id) {
                Cap127Tier::FreshSafeOver100 => fresh.push(id),
                Cap127Tier::HeadroomRecommended => headroom.push(id),
                Cap127Tier::AvoidOver100 => avoid.push(id),
                Cap127Tier::FlatTopLowBenefit => flat_top.push(id),
            }
        }
        assert_eq!(fresh, vec![41]);
        assert_eq!(headroom, vec![20, 21, 25, 32, 33, 35, 44, 67, 68]);
        assert_eq!(avoid, vec![39, 40, 49, 51, 53, 54, 55, 56, 57, 61, 63, 65, 66]);
        assert_eq!(flat_top.len(), 31);
        assert_eq!(fresh.len() + headroom.len() + avoid.len() + flat_top.len(), 54);

        let supported: Vec<i32> = (MIN_ATTR_ID..=MAX_ATTR_ID)
            .filter(|&id| supports_headroom_127(id))
            .collect();
        assert_eq!(supported, vec![20, 21, 25, 32, 33, 35, 41, 44, 67, 68]);
        assert!(!supports_headroom_127(14));
        assert!(!supports_headroom_127(69));

        let avoid_slots: Vec<i32> = (MIN_ATTR_ID..=MAX_ATTR_ID)
            .filter(|&id| is_role_avoid_slot(id))
            .collect();
        assert_eq!(avoid_slots, vec![16, 22, 25, 35, 38, 41, 44, 46, 47, 52, 53, 67]);

        let role_weighted: Vec<i32> = (MIN_ATTR_ID..=MAX_ATTR_ID)
            .filter(|&id| is_role_weighted_slot(id))
            .collect();
        assert_eq!(role_weighted.len(), 39);
        for &id in &avoid_slots {
            assert!(is_role_weighted_slot(id), "avoid slot #{id} must be role-weighted");
        }
        for excluded in [14, 23, 39, 40, 42, 45, 48, 50, 55, 56, 59, 62, 63, 64, 65, 66, 69] {
            assert!(!is_role_weighted_slot(excluded), "#{excluded} must not be role-weighted");
        }

        let ai_attrs: Vec<(i32, u8)> = (MIN_ATTR_ID..=MAX_ATTR_ID)
            .map(|id| (id, tier1b_ai_tactical_reads(id)))
            .filter(|&(_, n)| n > 0)
            .collect();
        assert_eq!(ai_attrs.len(), 12);
        assert_eq!(ai_attrs.iter().map(|&(_, n)| n as usize).sum::<usize>(), 22);

        let kick_attrs: Vec<i32> = (MIN_ATTR_ID..=MAX_ATTR_ID)
            .filter(|&id| tier1b_kick_velocity_bypass(id))
            .collect();
        assert_eq!(kick_attrs, vec![19, 30, 39, 40, 51]);

        let inlined: Vec<i32> = (MIN_ATTR_ID..=MAX_ATTR_ID)
            .filter(|&id| has_inlined_no_stage1_gea(id))
            .collect();
        assert_eq!(inlined, vec![16, 18, 22, 25, 31, 38, 49, 53, 61, 67]);

        assert_eq!(
            (MIN_ATTR_ID..=MAX_ATTR_ID).filter(|&id| is_pcg32_negative_hazard(id)).collect::<Vec<_>>(),
            vec![59, 62]
        );
        assert_eq!(
            (MIN_ATTR_ID..=MAX_ATTR_ID).filter(|&id| is_born_leader_window(id)).collect::<Vec<_>>(),
            vec![55, 66]
        );
        assert_eq!(
            (MIN_ATTR_ID..=MAX_ATTR_ID).filter(|&id| has_preclamp_plus20(id)).collect::<Vec<_>>(),
            vec![30, 44, 60]
        );

        for id in MIN_ATTR_ID..=MAX_ATTR_ID {
            for a in [0.8, 1.0, 1.5] {
                assert_eq!(pivot_raw_for(id, a), pivot_raw_for_bounds(id, a, ENGINE_MAX_RAW));
                assert_eq!(pivot_fm_for(id, a), pivot_fm_for_bounds(id, a, ENGINE_MAX_RAW));
            }
        }
        assert_eq!(pivot_raw_for_bounds(25, 1.5, 100), PIVOT_TOP_RAW);
        assert_eq!(pivot_fm_for_bounds(25, 1.5, 100), 20);
        assert_eq!(pivot_raw_for_bounds(25, 1.5, 127), PIVOT_RAW);
        assert_eq!(pivot_fm_for_bounds(25, 1.5, 127), 12);
        assert_eq!(pivot_raw_for_bounds(39, 1.5, 100), PIVOT_RAW);
        assert_eq!(pivot_fm_for_bounds(39, 1.5, 100), 12);
    }

    #[test]
    fn realism_has_zero_avoid_wraparound_and_all_presets_pass_five_lang_hygiene() {
        let cfg = LeverConfig::from_preset(BuiltinPreset::Realism);
        for (&id, ch) in &cfg.channels {
            if let Some(r) = ch.remap {
                if is_role_avoid_slot(id) {
                    assert!(r.lo >= -27, "Realism Avoid slot #{id} lo={} < -27", r.lo);
                }
            }
        }
        // Raw 1..4 on Avoid slots clip cleanly at -27 instead of dropping into <= -28 wraparound
        assert_eq!(cfg.eval_channel_curve(16, 1.0), -27);
        assert_eq!(cfg.eval_channel_curve(22, 1.0), -27);
        assert_eq!(cfg.eval_channel_curve(25, 1.0), -23);
        assert_eq!(cfg.eval_channel_curve(38, 1.0), -27);
        assert_eq!(cfg.eval_channel_curve(41, 100.0), 105);
        assert!(eval_flair_inline_cf10(cfg.eval_channel_curve(41, 100.0)).1 > 38);

        for lang in Lang::ALL {
            let rep = cfg.validate_lang(lang);
            assert!(rep.errors.is_empty());
            assert!(rep.warnings.is_empty());
            // 5 positive headroom/flair notices (#21, #25, #33, #41, #67) + 1 grouped role-weighted notice; zero Avoid wraparound notice
            assert_eq!(rep.notices.len(), 6, "Realism notices in {lang:?}: {:?}", rep.notices);
        }

        let off = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        for lang in Lang::ALL {
            let rep = off.validate_lang(lang);
            assert!(rep.errors.is_empty() && rep.warnings.is_empty() && rep.notices.is_empty());
        }
    }

    fn assert_diagnostic_hygiene(label: &str, lang: Lang, msg: &str) {
        assert!(!msg.trim().is_empty(), "[{label}] empty {lang:?} message");
        for forbidden in ["0x", "Plan A", "Plan B", "plan_", "T1", "T2", "T3", "PPM", "bit ", "UID"] {
            assert!(!msg.contains(forbidden), "[{label}] forbidden {forbidden:?} in {lang:?}: {msg}");
        }
        match lang {
            Lang::ZhTw => crate::lang::test_support::assert_traditional_zh_tw(label, msg),
            Lang::ZhCn => {
                assert!(
                    !msg.contains('「') && !msg.contains('」') && !msg.contains("模组"),
                    "[{label}] zh-CN hygiene violation: {msg}"
                );
            }
            Lang::Ja => {
                assert!(
                    !msg.contains('\u{301C}') && !msg.contains('\u{FF5E}'),
                    "[{label}] ja wave dash / fullwidth tilde violation: {msg}"
                );
            }
            Lang::En | Lang::Ko => {
                let bad = msg.chars().any(|c| {
                    ('\u{4E00}'..='\u{9FFF}').contains(&c)
                        || ('\u{3000}'..='\u{303F}').contains(&c)
                        || ('\u{FF00}'..='\u{FFEF}').contains(&c)
                });
                assert!(!bad, "[{label}] CJK/fullwidth leaked into {lang:?}: {msg}");
            }
        }
    }

    #[test]
    fn validate_lang_five_lang_guardrails_warnings_notices_and_hygiene() {
        let cases: &[(&str, &str, usize, usize)] = &[
            ("foot_hi_39", "remap 39 1.3 -18.0 1 120\n", 1, 0),
            ("foot_lo_40", "remap 40 1.0 0.0 0 100\n", 1, 0),
            ("foot_both_39", "remap 39 1.5 -30.0 -10 125\n", 2, 0),
            ("pcg32_neg_59", "remap 59 1.2 -20.0 -15 100\n", 1, 0),
            ("pcg32_both_62", "remap 62 1.5 -30.0 -10 120\n", 2, 0),
            ("born_leader_55_102", "remap 55 1.2 -12.0 1 102\n", 1, 0),
            ("born_leader_66_105", "remap 66 1.2 -12.0 1 105\n", 1, 0),
            ("born_leader_55_101", "remap 55 1.1 -6.0 1 101\n", 0, 1),
            ("pace_53_hi", "remap 53 1.3 -18.0 1 120\n", 1, 0),
            ("injury_63_hi", "remap 63 1.2 -12.0 1 115\n", 1, 0),
            ("natfit_65_hi", "remap 65 1.2 -12.0 1 115\n", 1, 0),
            ("avoid_other_49", "remap 49 1.2 -12.0 1 115\n", 1, 0),
            ("flattop_15", "remap 15 1.5 -30.0 1 120\n", 1, 0),
            ("flair_41_hi", "remap 41 1.675 -40.5 1 127\n", 0, 1),
            ("flair_41_hi_flat", "remap 41 1.0 0.0 1 127\n", 0, 1),
            ("flair_41_hi_sub104", "remap 41 1.03 -1.8 -27 103\n", 0, 2),
            ("flair_41_hi_nerf_pos", "remap 41 0.5 30.0 1 127\n", 0, 1),
            ("flair_41_hi_nerf_neg", "remap 41 0.5 30.0 -27 127\n", 0, 2),
            ("headroom_25_hi", "remap 25 1.675 -40.5 1 127\n", 0, 1),
            ("headroom_44_hi", "remap 44 1.675 -40.5 1 127\n", 0, 1),
            ("avoid_wrap_std", "remap 22 1.65 -65.0 -40 100\n", 0, 2),
            ("avoid_wrap_superstar_35", "remap 25 2.5 -90.0 -35 127\n", 0, 3),
            ("avoid_wrap_superstar_below", "remap 25 2.5 -90.0 -34 127\n", 0, 3),
            ("avoid_wrap_superstar", "remap 25 2.5 -90.0 -40 127\n", 0, 3),
        ];

        for &(label, src, expect_w, expect_n) in cases {
            let cfg = LeverConfig::parse_strict(src).expect(label);
            let en = cfg.validate_lang(Lang::En);
            assert!(en.errors.is_empty(), "[{label}] unexpected errors: {:?}", en.errors);
            assert_eq!(en.warnings.len(), expect_w, "[{label}] En warnings: {:?}", en.warnings);
            assert_eq!(en.notices.len(), expect_n, "[{label}] En notices: {:?}", en.notices);

            for lang in Lang::ALL {
                let rep = cfg.validate_lang(lang);
                assert!(rep.errors.is_empty(), "[{label}] {lang:?} errors: {:?}", rep.errors);
                assert_eq!(rep.warnings.len(), expect_w, "[{label}] {lang:?} warnings: {:?}", rep.warnings);
                assert_eq!(rep.notices.len(), expect_n, "[{label}] {lang:?} notices: {:?}", rep.notices);
                for (i, w) in rep.warnings.iter().enumerate() {
                    assert_diagnostic_hygiene(label, lang, w);
                    if lang != Lang::En {
                        assert_ne!(w, &en.warnings[i], "[{label}] {lang:?} warning fell back to En");
                    }
                }
                for (i, n) in rep.notices.iter().enumerate() {
                    assert_diagnostic_hygiene(label, lang, n);
                    if lang != Lang::En {
                        assert_ne!(n, &en.notices[i], "[{label}] {lang:?} notice fell back to En");
                    }
                }
            }
        }

        // Exact IP Avoid wraparound boundary for Key=Pref=127: lo=-34 -> 255.83 (no wrap), lo=-35 -> 256.09 -> 0 (wraps)
        let ss_at_35 = LeverConfig::parse_strict("remap 25 2.5 -90.0 -35 127\n")
            .unwrap()
            .validate_lang(Lang::En);
        assert!(
            ss_at_35.notices.iter().any(|n| n.contains("-35 or lower")),
            "expected superstar wrap clause at lo=-35: {:?}",
            ss_at_35.notices
        );
        let ss_at_34 = LeverConfig::parse_strict("remap 25 2.5 -90.0 -34 127\n")
            .unwrap()
            .validate_lang(Lang::En);
        assert!(
            !ss_at_34.notices.iter().any(|n| n.contains("-35 or lower")),
            "unexpected superstar wrap clause at lo=-34: {:?}",
            ss_at_34.notices
        );

        // Verify #41 Flair inline CF=10 helper and boost-vs-neutral validate_lang gating across all 5 langs
        assert_eq!(eval_flair_inline_cf10(100), (75, 38));
        assert_eq!(eval_flair_inline_cf10(101), (75, 38));
        assert_eq!(eval_flair_inline_cf10(103), (76, 38));
        assert_eq!(eval_flair_inline_cf10(104), (77, 39));
        assert_eq!(eval_flair_inline_cf10(127), (88, 44));
        assert_eq!(eval_flair_inline_cf10(80), (65, 33));
        assert_eq!(eval_flair_inline_cf10(-60), (-5, 1));

        let flair_boost = LeverConfig::parse_strict("remap 41 1.675 -40.5 1 127\n").unwrap();
        let flair_flat = LeverConfig::parse_strict("remap 41 1.0 0.0 1 127\n").unwrap();
        let flair_deadband = LeverConfig::parse_strict("remap 41 1.03 -1.8 1 127\n").unwrap();
        let flair_sub104 = LeverConfig::parse_strict("remap 41 1.03 -1.8 -27 103\n").unwrap();
        let flair_nerf = LeverConfig::parse_strict("remap 41 0.5 30.0 -27 127\n").unwrap();

        let en_boost = flair_boost.validate_lang(Lang::En);
        assert!(en_boost.notices[0].contains("delivers a real boost"), "{:?}", en_boost.notices);

        let en_flat = flair_flat.validate_lang(Lang::En);
        assert!(en_flat.notices[0].contains("only reaches 100"), "{:?}", en_flat.notices);
        assert!(en_flat.notices[0].contains("CF=10 -> 38"), "{:?}", en_flat.notices);
        assert!(en_flat.notices[0].contains(">= 104"), "{:?}", en_flat.notices);
        assert!(!en_flat.notices[0].contains("delivers a real boost"), "{:?}", en_flat.notices);

        let en_deadband = flair_deadband.validate_lang(Lang::En);
        assert!(en_deadband.notices[0].contains("only reaches 101"), "{:?}", en_deadband.notices);
        assert!(en_deadband.notices[0].contains("CF=10 -> 38"), "{:?}", en_deadband.notices);
        assert!(en_deadband.notices[0].contains(">= 104"), "{:?}", en_deadband.notices);
        assert!(!en_deadband.notices[0].contains("delivers a real boost"), "{:?}", en_deadband.notices);

        let en_sub104 = flair_sub104.validate_lang(Lang::En);
        assert!(en_sub104.notices[0].contains("cap 103 is below 104"), "{:?}", en_sub104.notices);
        assert!(en_sub104.notices[0].contains("reaches 101"), "{:?}", en_sub104.notices);
        assert!(en_sub104.notices[0].contains("CF=10 -> 38"), "{:?}", en_sub104.notices);
        assert!(en_sub104.notices[0].contains("raise cap to 127"), "{:?}", en_sub104.notices);
        assert!(en_sub104.notices[0].contains(">= 104"), "{:?}", en_sub104.notices);
        assert!(!en_sub104.notices[0].contains("delivers a real boost"), "{:?}", en_sub104.notices);

        let en_nerf = flair_nerf.validate_lang(Lang::En);
        assert!(en_nerf.notices[0].contains("only reaches 80"), "{:?}", en_nerf.notices);
        assert!(en_nerf.notices[0].contains("CF=10 -> 33"), "{:?}", en_nerf.notices);
        assert!(en_nerf.notices[0].contains(">= 104"), "{:?}", en_nerf.notices);
        assert!(!en_nerf.notices[0].contains("delivers a real boost"), "{:?}", en_nerf.notices);

        // In every language, flat/deadband/sub-104/nerf notices must differ from the active-boost
        // notice, report actual fm20/eff, and cite the exact >= 104 threshold (plus cap 127 when hi < 104)
        for lang in Lang::ALL {
            let b = &flair_boost.validate_lang(lang).notices[0];
            let f = &flair_flat.validate_lang(lang).notices[0];
            let d = &flair_deadband.validate_lang(lang).notices[0];
            let s = &flair_sub104.validate_lang(lang).notices[0];
            let n = &flair_nerf.validate_lang(lang).notices[0];
            assert_ne!(f, b, "{lang:?} flat notice matched boost notice");
            assert_ne!(d, b, "{lang:?} deadband notice matched boost notice");
            assert_ne!(s, b, "{lang:?} sub-104 notice matched boost notice");
            assert_ne!(s, d, "{lang:?} sub-104 notice matched hi=127 deadband notice");
            assert_ne!(n, b, "{lang:?} nerf notice matched boost notice");
            assert!(f.contains("100") && f.contains("38") && f.contains("104"), "{lang:?} flat notice: {f}");
            assert!(d.contains("101") && d.contains("38") && d.contains("104"), "{lang:?} deadband notice: {d}");
            assert!(
                s.contains("103") && s.contains("101") && s.contains("38") && s.contains("127") && s.contains("104"),
                "{lang:?} sub-104 notice: {s}"
            );
            assert!(n.contains("80") && n.contains("33") && n.contains("104"), "{lang:?} nerf notice: {n}");
            for msg in [f, d, s, n] {
                assert_diagnostic_hygiene("flair_nonboost_104", lang, msg);
                assert!(
                    !msg.contains("1.0×") && !msg.contains("1.0 倍") && !msg.contains("1.0倍"),
                    "{lang:?} still uses vague >1.0x hint: {msg}"
                );
            }
        }

        // Verify #44 Work Rate headroom notice differs from #25 Vision and never promises fatigue buffering
        let hr25 = LeverConfig::parse_strict("remap 25 1.675 -40.5 1 127\n").unwrap();
        let hr44 = LeverConfig::parse_strict("remap 44 1.675 -40.5 1 127\n").unwrap();
        for lang in Lang::ALL {
            let n25 = &hr25.validate_lang(lang).notices[0];
            let n44 = &hr44.validate_lang(lang).notices[0];
            assert_diagnostic_hygiene("headroom_44_work_rate", lang, n44);
            assert_ne!(n44, n25, "{lang:?} #44 notice matched #25 notice");
            assert!(n44.contains("-2x"), "{lang:?} #44 notice missing -2x: {n44}");
            let lower25 = n25.to_ascii_lowercase();
            let lower44 = n44.to_ascii_lowercase();
            let fatigue_terms = ["fatigue", "疲勞", "疲劳", "피로", "疲労"];
            assert!(
                fatigue_terms.iter().any(|t| lower25.contains(t)),
                "{lang:?} #25 notice expected fatigue keyword: {n25}"
            );
            for forbidden in fatigue_terms {
                assert!(
                    !lower44.contains(forbidden),
                    "{lang:?} #44 notice must not mention fatigue ({forbidden:?}): {n44}"
                );
            }
        }

        // Also check Realism (which triggers >6 grouped role_neg_slots preview + 5 headroom/flair notices) across all 5 langs
        let base = LeverConfig::realism();
        for lang in Lang::ALL {
            let rep = base.validate_lang(lang);
            assert!(rep.errors.is_empty() && rep.warnings.is_empty());
            assert_eq!(rep.notices.len(), 6, "Realism notices in {lang:?}: {:?}", rep.notices);
            for n in &rep.notices {
                assert_diagnostic_hygiene("realism_notices", lang, n);
            }
        }
    }

    #[test]
    fn set_headroom_127_and_set_gap_a_guardrails() {
        let base = LeverConfig::realism();
        let mut cfg = base.clone();

        for blocked in [15, 22, 38, 39, 40, 49, 53, 55, 59, 62, 63, 65, 66] {
            assert!(!cfg.set_headroom_127(blocked, true), "#{blocked} must reject 127 headroom");
            assert!(!cfg.set_headroom_127(blocked, false), "#{blocked} disable must be no-op");
        }
        assert!(cfg.has_same_config(&base));

        // Unremapped #44 Work Rate creates clean FM 12=60, FM 20=127, FM 1=-27 curve
        assert!(cfg.set_headroom_127(44, true));
        assert!(!cfg.set_headroom_127(44, true), "second enable must be idempotent");
        let r44 = cfg.channel(44).remap.unwrap();
        assert_eq!(r44, RemapRule { a: 1.675, b: -40.5, lo: -27, hi: 127 });
        assert_eq!(cfg.eval_channel_curve(44, 60.0), 60);
        assert_eq!(cfg.eval_channel_curve(44, 100.0), 127);
        assert_eq!(cfg.eval_channel_curve(44, 5.0), -27);
        // Existing #41 Flair (1.2x, hi=105) upgrades cleanly to hi=127 anchored at 60.0
        assert!(cfg.set_headroom_127(41, true));
        assert!(!cfg.set_headroom_127(41, true), "second enable must be idempotent");
        let r41 = cfg.channel(41).remap.unwrap();
        assert_eq!(r41, RemapRule { a: 1.2, b: -12.0, lo: -27, hi: 127 });
        assert_eq!(cfg.eval_channel_curve(41, 60.0), 60);
        assert_eq!(cfg.eval_channel_curve(41, 100.0), 108);
        assert!(eval_flair_inline_cf10(cfg.eval_channel_curve(41, 100.0)).1 > 38);
        for id in [41, 44] {
            assert!(cfg.validate().warnings.is_empty());
            let mut prev = i32::MIN;
            for fm in 1..=20 {
                let v = cfg.eval_channel_curve(id, (fm * 5) as f64);
                assert!(v > prev, "#{id} headroom curve not monotonic at FM {fm}: {prev} -> {v}");
                prev = v;
            }
            assert!(cfg.set_headroom_127(id, false));
            assert!(!cfg.set_headroom_127(id, false), "second disable must be idempotent");
            let r_off = cfg.channel(id).remap.unwrap();
            assert_eq!(r_off.hi, 100);
            assert_eq!(cfg.eval_channel_curve(id, 100.0), 100);
        }

        // Existing HeadroomRecommended #25 keeps distinct FM 18/19/20 and preserves hi=127 across set_gap_a snap
        assert!(cfg.set_headroom_127(25, true));
        let r25 = cfg.channel(25).remap.unwrap();
        assert_eq!(r25, RemapRule { a: 1.4, b: -24.0, lo: -27, hi: 127 });
        assert_eq!(cfg.eval_channel_curve(25, 60.0), 60);
        assert_eq!(cfg.eval_channel_curve(25, 90.0), 102);
        assert_eq!(cfg.eval_channel_curve(25, 95.0), 109);
        assert_eq!(cfg.eval_channel_curve(25, 100.0), 116);

        // Dragging across baseline slope (1.4) and 1.0 keeps hi=127 intact on #25
        cfg.set_gap_a(25, 1.55, -27, &base);
        assert_eq!(cfg.channel(25).remap, Some(RemapRule { a: 1.55, b: -33.0, lo: -27, hi: 127 }));
        cfg.set_gap_a(25, 1.4, -27, &base);
        assert_eq!(cfg.channel(25).remap, Some(RemapRule { a: 1.4, b: -24.0, lo: -27, hi: 127 }));
        cfg.set_gap_a(25, 1.0, -27, &base);
        assert_eq!(cfg.channel(25).remap, Some(RemapRule { a: 1.0, b: 0.0, lo: 1, hi: 127 }));

        // High slope capped at 1.675 on enable so FM 20 = 127 without flat-top
        cfg.ensure_channel(67).remap = Some(RemapRule { a: 2.2, b: -120.0, lo: -40, hi: 100 });
        assert!(cfg.set_headroom_127(67, true));
        assert_eq!(cfg.channel(67).remap, Some(RemapRule { a: 1.675, b: -40.5, lo: -40, hi: 127 }));
    }

    #[test]
    fn apply_2720_caps_normalize_mixes_and_ai_safe_floor_on_portable_fixture() {
        // Portable inline fixture mirroring an external 22-channel hi=127 config with
        // non-unit 1.001 mixes (#32, #17), scope, and star_flair directives.
        let fixture = "\
# External Synthetic Fixture
scope watched_only
mix 32 32 0.576
mix 32 35 0.098
mix 32 20 0.136
mix 32 24 0.093
mix 32 33 0.062
mix 32 25 0.036
remap 32 2.245 -74.69 -30 127
mix 68 68 0.452
mix 68 33 0.15
mix 68 35 0.209
mix 68 20 0.154
mix 68 67 0.035
remap 68 2.245 -74.69 -30 127
mix 54 54 0.638
mix 54 18 0.298
mix 54 58 0.064
remap 54 1.0 0.0 1 100
mix 49 49 0.772
mix 49 21 0.228
remap 49 0.819 10.89 1 100
mix 25 25 0.465
mix 25 22 0.4
mix 25 33 0.042
mix 25 38 0.093
remap 25 2.5 -90.0 -40 127
mix 16 16 0.531
mix 16 38 0.175
mix 16 37 0.233
mix 16 41 0.012
mix 16 57 0.049
remap 16 2.521 -91.29 -60 127
mix 17 17 0.71
mix 17 67 0.257
mix 17 38 0.034
remap 17 2.521 -91.29 -60 127
mix 43 43 0.945
mix 43 33 0.031
mix 43 35 0.024
mix 67 67 0.964
mix 67 38 0.036
remap 67 2.5 -90.0 -40 127
mix 19 19 0.817
mix 19 38 0.183
remap 19 2.521 -91.29 -60 127
mix 15 15 0.888
mix 15 38 0.112
remap 15 2.521 -91.29 -60 127
mix 37 37 0.908
mix 37 38 0.092
remap 37 2.521 -91.29 -60 127
mix 52 52 0.818
mix 52 44 0.182
remap 18 2.521 -91.29 -60 127
remap 22 2.521 -91.29 -60 127
remap 24 2.521 -91.29 -60 127
remap 38 2.521 -91.29 -60 127
remap 20 2.245 -74.69 -30 127
remap 21 2.245 -74.69 -30 127
remap 33 2.245 -74.69 -30 127
remap 35 2.245 -74.69 -30 127
remap 53 0.819 10.89 1 100
star_flair_mode beyond_cap
";
        let orig = LeverConfig::parse_strict(fixture).expect("fixture must parse");
        assert_eq!(orig.active_channel_count(), 22);
        assert_eq!(orig.validate().warnings.len(), 9);

        // 1. Cap adaptation: adapts 9 FlatTop Tech channels, preserves 8 Headroom & all mixes/scope/star
        let mut adapted = orig.clone();
        assert_eq!(adapted.apply_2720_cap_recommendations(), 9);
        assert_eq!(adapted.apply_2720_cap_recommendations(), 0, "idempotent");
        assert_eq!(adapted.scope, orig.scope);
        assert_eq!(adapted.star_flair, orig.star_flair);
        for (&id, orig_ch) in &orig.channels {
            assert_eq!(adapted.channel(id).mixes, orig_ch.mixes, "#{id} mixes must remain verbatim");
        }
        for tech_id in [15, 16, 17, 18, 19, 22, 24, 37, 38] {
            let r = adapted.channel(tech_id).remap.unwrap();
            assert_eq!(r, RemapRule { a: 1.684, b: -68.4, lo: -60, hi: 100 });
            let mut prev = i32::MIN;
            for fm in 1..=20 {
                let v = adapted.eval_channel_curve(tech_id, (fm * 5) as f64);
                assert!(v > prev, "tech #{tech_id} not monotonic at FM {fm}");
                prev = v;
            }
            assert_eq!(prev, 100);
        }
        for hr_id in [20, 21, 25, 32, 33, 35, 67, 68] {
            assert_eq!(adapted.channel(hr_id).remap, orig.channel(hr_id).remap);
            assert_eq!(adapted.channel(hr_id).remap.unwrap().hi, 127);
        }
        let rep = adapted.validate();
        assert!(rep.errors.is_empty() && rep.warnings.is_empty(), "warnings: {:?}", rep.warnings);

        // 2. Non-unit mix detection & largest-weight normalization
        let non_unit = adapted.non_unit_mix_channels();
        assert_eq!(non_unit.len(), 2);
        assert_eq!(non_unit[0].0, 32);
        assert!((non_unit[0].1 - 1.001).abs() < 1e-9);
        assert_eq!(non_unit[1].0, 17);
        assert!((non_unit[1].1 - 1.001).abs() < 1e-9);

        assert_eq!(adapted.normalize_all_mixes(), 2);
        assert_eq!(adapted.normalize_all_mixes(), 0, "idempotent");
        assert!(adapted.non_unit_mix_channels().is_empty());
        assert!((adapted.channel(32).mix_weight_sum() - 1.0).abs() < 1e-9);
        assert!((adapted.channel(17).mix_weight_sum() - 1.0).abs() < 1e-9);
        assert!((adapted.channel(32).mixes[0].weight - 0.575).abs() < 1e-9);
        assert!((adapted.channel(17).mixes[0].weight - 0.709).abs() < 1e-9);

        // 3. AI-safe floor >= 1: lifts 17 channels, preserves (a, b, hi) and mixes, clears role notices
        let before_floor = adapted.clone();
        assert_eq!(adapted.apply_ai_safe_floor_1(), 17);
        assert_eq!(adapted.apply_ai_safe_floor_1(), 0, "idempotent");
        for (&id, ch) in &adapted.channels {
            assert_eq!(ch.mixes, before_floor.channel(id).mixes);
            if let Some(r) = ch.remap {
                let prev_r = before_floor.channel(id).remap.unwrap();
                assert_eq!((r.a, r.b, r.hi), (prev_r.a, prev_r.b, prev_r.hi));
                assert!(r.lo >= 1, "#{id} lo={} < 1", r.lo);
                for raw in 1..=100 {
                    assert!(adapted.eval_channel_curve(id, raw as f64) >= 1);
                }
            }
        }
        let rep_safe = adapted.validate();
        assert!(rep_safe.errors.is_empty() && rep_safe.warnings.is_empty());
        // Only the 8 Headroom notices remain; zero Avoid/Role negative notices
        assert_eq!(rep_safe.notices.len(), 8);

        // 4. Edge-case hazards: feet, PCG32, Born Leader, Pace, degenerate lo >= 100
        let mut hazards = LeverConfig::parse_strict(
            "\
remap 39 1.5 -30.0 -10 127
remap 40 0.8 12.0 0 100
remap 59 1.5 -30.0 -20 120
remap 62 1.2 -20.0 -15 100
remap 55 1.4 -24.0 1 115
remap 66 1.4 -24.0 1 115
remap 53 1.5 -30.0 1 127
remap 41 1.675 -40.5 -27 127
remap 23 1.5 -30.0 100 127
",
        )
        .unwrap();
        assert_eq!(hazards.apply_2720_cap_recommendations(), 8); // all except #41
        assert_eq!(hazards.apply_2720_cap_recommendations(), 0);
        assert_eq!(hazards.channel(41).remap.unwrap().hi, 127);
        assert_eq!(hazards.channel(39).remap, Some(RemapRule { a: 1.042, b: -4.2, lo: 1, hi: 100 }));
        assert_eq!(hazards.channel(40).remap, Some(RemapRule { a: 0.8, b: 12.0, lo: 1, hi: 100 }));
        assert_eq!(hazards.channel(59).remap, Some(RemapRule { a: 1.053, b: -5.3, lo: 0, hi: 100 }));
        assert_eq!(hazards.channel(62).remap, Some(RemapRule { a: 1.2, b: -20.0, lo: 0, hi: 100 }));
        assert_eq!(hazards.channel(55).remap.unwrap().hi, 100);
        assert_eq!(hazards.channel(66).remap.unwrap().hi, 100);
        assert_eq!(hazards.channel(53).remap.unwrap().hi, 100);
        assert_eq!(hazards.channel(23).remap, Some(RemapRule { a: 1.5, b: -30.0, lo: 100, hi: 100 }));
        assert_eq!(hazards.eval_channel_curve(23, 5.0), 100);
        assert_eq!(hazards.eval_channel_curve(23, 100.0), 100);
        let hrep = hazards.validate();
        assert!(hrep.errors.is_empty() && hrep.warnings.is_empty(), "residual warnings: {:?}", hrep.warnings);

        // apply_ai_safe_floor_1 lifts #59/#62 (lo=0) and #41 (lo=-27) to lo=1, skips #23 (unweighted)
        assert_eq!(hazards.apply_ai_safe_floor_1(), 3);
        assert_eq!(hazards.channel(59).remap.unwrap().lo, 1);
        assert_eq!(hazards.channel(62).remap.unwrap().lo, 1);
        assert_eq!(hazards.channel(41).remap.unwrap().lo, 1);
    }

    #[test]
    fn apply_2720_cap_recommendations_handles_additive_offset_and_high_floor_without_flattening() {
        // Case 1 (M5): a <= 1.0 positive-offset rule `remap 38 1 25 1 127` must not flat-top FM 15..20
        let mut additive = LeverConfig::parse_strict("remap 38 1 25 1 127\n").unwrap();
        assert_eq!(additive.apply_2720_cap_recommendations(), 1);
        assert_eq!(additive.apply_2720_cap_recommendations(), 0, "idempotent");
        assert_eq!(
            additive.channel(38).remap,
            Some(RemapRule { a: 1.0, b: 0.0, lo: 1, hi: 100 })
        );
        let mut prev = i32::MIN;
        for fm in 1..=20 {
            let v = additive.eval_channel_curve(38, (fm * 5) as f64);
            assert!(v > prev, "additive #38 flat at FM {fm}: {prev} -> {v}");
            prev = v;
        }
        assert_eq!(prev, 100);

        // Case 2 (M5): lo > 5 rule `remap 38 1.01 25 30 127` must not flat-bottom FM 1..6
        let mut high_floor = LeverConfig::parse_strict("remap 38 1.01 25 30 127\n").unwrap();
        assert_eq!(high_floor.apply_2720_cap_recommendations(), 1);
        assert_eq!(high_floor.apply_2720_cap_recommendations(), 0, "idempotent");
        assert_eq!(
            high_floor.channel(38).remap,
            Some(RemapRule { a: 0.737, b: 26.3, lo: 30, hi: 100 })
        );
        let mut prev_hf = i32::MIN;
        for fm in 1..=20 {
            let v = high_floor.eval_channel_curve(38, (fm * 5) as f64);
            assert!(v > prev_hf, "high-floor #38 flat at FM {fm}: {prev_hf} -> {v}");
            prev_hf = v;
        }
        assert_eq!(high_floor.eval_channel_curve(38, 5.0), 30);
        assert_eq!(prev_hf, 100);

        // Also cover feet and PCG32 branches with additive positive offsets above 100
        let mut foot_and_pcg = LeverConfig::parse_strict(
            "remap 39 1 25 1 127\nremap 59 1 25 -5 127\n",
        )
        .unwrap();
        assert_eq!(foot_and_pcg.apply_2720_cap_recommendations(), 2);
        assert_eq!(foot_and_pcg.apply_2720_cap_recommendations(), 0);
        assert_eq!(
            foot_and_pcg.channel(39).remap,
            Some(RemapRule { a: 1.0, b: 0.0, lo: 1, hi: 100 })
        );
        assert_eq!(
            foot_and_pcg.channel(59).remap,
            Some(RemapRule { a: 1.0, b: 0.0, lo: 0, hi: 100 })
        );
    }

    #[test]
    fn normalize_mixes_hamilton_apportionment_handles_54_dense_sources_idempotently() {
        // 54 sources of 0.02 (sum = 1.080) — residual rounding would overshoot 1.007 and zero a weight
        let mut src = String::new();
        for id in MIN_ATTR_ID..=MAX_ATTR_ID {
            src.push_str(&format!("mix 22 {id} 0.02\n"));
        }
        let mut cfg = LeverConfig::parse_strict(&src).expect("54-source mix must parse strictly");
        assert_eq!(cfg.channel(22).mixes.len(), 54);
        assert!((cfg.channel(22).mix_weight_sum() - 1.080).abs() < 1e-9);

        assert_eq!(cfg.normalize_all_mixes(), 1);
        assert!(cfg.non_unit_mix_channels().is_empty());

        let first_pass = cfg.channel(22).mixes.clone();
        let sum: f64 = first_pass.iter().map(|m| m.weight).sum();
        assert!((sum - 1.0).abs() < 1e-12, "sum drifted from exact 1.000: {sum}");
        let thousandths: u32 = first_pass.iter().map(|m| (m.weight * 1000.0).round() as u32).sum();
        assert_eq!(thousandths, 1000);
        assert!(
            first_pass.iter().all(|m| m.weight > 0.0),
            "no source weight may be zeroed: {first_pass:?}"
        );
        assert_eq!(first_pass.iter().filter(|m| (m.weight - 0.019).abs() < 1e-9).count(), 28);
        assert_eq!(first_pass.iter().filter(|m| (m.weight - 0.018).abs() < 1e-9).count(), 26);

        // Idempotent under both LeverConfig::normalize_all_mixes and direct ChannelRule::normalize_mixes
        assert_eq!(cfg.normalize_all_mixes(), 0);
        assert!(cfg.ensure_channel(22).normalize_mixes());
        assert_eq!(cfg.channel(22).mixes, first_pass);
    }

    #[test]
    fn normalize_near_unit_mixes_registers_in_modified_count_and_plain_diffs() {
        // Case 1: 4-decimal 1.001 mix (`0.5005 + 0.5005`) whose normalization shifts FM 16 (raw 80) 81 -> 80
        let base4 = LeverConfig::parse_strict(
            "mix 22 22 0.5005\nmix 22 38 0.5005\nremap 22 1 0.5 1 100\n",
        )
        .unwrap();
        assert_eq!(base4.eval_channel_curve(22, 80.0), 81);
        let mut norm4 = base4.clone();
        assert_eq!(norm4.normalize_all_mixes(), 1);
        assert_eq!(norm4.eval_channel_curve(22, 80.0), 80);
        assert_eq!(norm4.modified_channel_count(&base4), 1);
        assert!(norm4.is_channel_modified_from(22, &base4));
        let diffs4 = norm4.plain_diffs_from(&base4);
        assert!(
            diffs4.iter().any(|d| d.id == 22 && matches!(d.kind, PlainDiffKind::MixWeights | PlainDiffKind::HelpShare { .. })),
            "expected MixWeights/HelpShare diff for #22 on 4-decimal normalize, got {diffs4:?}"
        );

        // Case 2: 3-decimal 1.001 IEEE-754 boundary (`0.813 - 0.812 == 0.0009999999999998899 < 1e-3`)
        let base3 = LeverConfig::parse_strict("mix 22 22 0.813\nmix 22 38 0.188\n").unwrap();
        let mut norm3 = base3.clone();
        assert_eq!(norm3.normalize_all_mixes(), 1);
        assert!((norm3.channel(22).mixes[0].weight - 0.812).abs() < 1e-12);
        assert!((norm3.channel(22).mixes[1].weight - 0.188).abs() < 1e-12);
        assert_eq!(norm3.modified_channel_count(&base3), 1);
        assert!(norm3.is_channel_modified_from(22, &base3));
        let diffs3 = norm3.plain_diffs_from(&base3);
        assert!(
            diffs3.iter().any(|d| d.id == 22 && matches!(d.kind, PlainDiffKind::MixWeights | PlainDiffKind::HelpShare { .. })),
            "expected MixWeights/HelpShare diff for #22 on 3-decimal normalize, got {diffs3:?}"
        );
    }

    #[test]
    fn tiny_positive_mix_weights_normalize_consistently_with_non_unit_detection() {
        let mut cfg = LeverConfig::parse_strict("mix 22 38 0.000000001\n").unwrap();
        let offered = cfg.non_unit_mix_channels();
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].0, 22);
        assert!((offered[0].1 - 1e-9).abs() < 1e-18);

        assert_eq!(cfg.normalize_all_mixes(), 1);
        assert!((cfg.channel(22).mixes[0].weight - 1.0).abs() < 1e-12);
        assert!(cfg.non_unit_mix_channels().is_empty());
        assert_eq!(cfg.normalize_all_mixes(), 0);

        // Zero-only mix must neither be offered nor normalized
        let mut zero_cfg = LeverConfig::parse_strict("mix 22 38 0.0\n").unwrap();
        assert!(zero_cfg.non_unit_mix_channels().is_empty());
        assert_eq!(zero_cfg.normalize_all_mixes(), 0);
        assert!(!zero_cfg.ensure_channel(22).normalize_mixes());
    }

    #[test]
    fn apply_macro_scales_preserves_realism_pivots_and_anchor_12_headroom() {
        let orig = LeverConfig::realism();
        let mut ident = orig.clone();
        ident.apply_macro_scales(1.0, 1.0, 1.0);
        assert!(ident.has_same_config(&orig), "apply_macro_scales(1,1,1) must be exact identity on Realism");

        let mut cfg = LeverConfig::realism();
        assert!(cfg.set_headroom_127(25, true));
        assert_eq!(
            cfg.channel(25).remap,
            Some(RemapRule { a: 1.4, b: -24.0, lo: -27, hi: 127 })
        );
        cfg.apply_macro_scales(1.0, 1.0, 1.0);
        assert_eq!(
            cfg.channel(25).remap,
            Some(RemapRule { a: 1.4, b: -24.0, lo: -27, hi: 127 })
        );
        assert_eq!(cfg.eval_channel_curve(25, 100.0), 116);

        // Scaling mental axis to 0.5x also keeps Anchor 12 when hi=127
        cfg.apply_macro_scales(1.0, 0.5, 1.0);
        assert_eq!(
            cfg.channel(25).remap,
            Some(RemapRule { a: 1.2, b: -12.0, lo: -27, hi: 127 })
        );
        assert_eq!(cfg.eval_channel_curve(25, 60.0), 60);
        assert_eq!(cfg.eval_channel_curve(25, 100.0), 108);
    }

    #[test]
    fn option_c_recommended_skips_vanilla_off_and_optimizes_all_active_presets_idempotently() {
        // 1. VanillaOff (empty / Mod Off) must stay completely untouched
        let mut off = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        let off_preview = off.preview_option_c_optimization();
        assert_eq!(off_preview, OptionCOptimizeReport::default());
        assert_eq!(off_preview.total(), 0);
        assert!(off_preview.is_empty());
        let off_applied = off.apply_option_c_recommended();
        assert_eq!(off_applied, off_preview);
        assert!(off.is_empty());
        assert_eq!(off.active_channel_count(), 0);

        // VanillaOff attribute rules + Star Flair enabled (0 attribute channels) also stays untouched
        let mut star_only = LeverConfig::parse_strict("star_flair_mode beyond_cap\n").unwrap();
        assert!(!star_only.is_empty());
        assert_eq!(star_only.active_channel_count(), 0);
        assert!(star_only.preview_option_c_optimization().is_empty());
        assert!(star_only.apply_option_c_recommended().is_empty());
        assert_eq!(star_only.active_channel_count(), 0);
        assert_eq!(star_only.star_flair.mode, StarFlairMode::BeyondCap);

        // 2. Realism is already calibrated, including its defensive caps and absent #44.
        let orig_base = LeverConfig::realism();
        let mut cfg = orig_base.clone();
        assert_eq!(cfg.preview_option_c_optimization(), OptionCOptimizeReport::default());
        assert_eq!(cfg.apply_option_c_recommended(), OptionCOptimizeReport::default());
        assert_eq!(cfg, orig_base);
        for id in [21, 25, 33, 41, 67] {
            assert_eq!(cfg.channel(id).remap.unwrap().hi, if id == 41 { 105 } else { 116 });
            assert!(headroom_127_is_effective(id, cfg.eval_channel_curve(id, 100.0)));
        }
        for id in [20, 32, 35, 68] {
            assert_eq!(cfg.channel(id).remap.unwrap().hi, 100);
        }
        assert_eq!(cfg.channel(44).remap, None);

        // Negative floors on normal remapped channels preserved (no forced lo >= 1)
        assert_eq!(cfg.channel(16).remap.unwrap().lo, -27);
        assert_eq!(cfg.channel(22).remap.unwrap().lo, -27);
        assert_eq!(cfg.channel(25).remap.unwrap().lo, -27);
        assert_eq!(cfg.channel(32).remap.unwrap().lo, -40);
        assert_eq!(cfg.channel(41).remap.unwrap().lo, -27);

        // Mixes preserved verbatim and all 54 channels non-decreasing
        for (&id, orig_ch) in &orig_base.channels {
            assert_eq!(cfg.channel(id).mixes, orig_ch.mixes);
        }
        for id in MIN_ATTR_ID..=MAX_ATTR_ID {
            let mut prev = i32::MIN;
            for fm in 1..=20 {
                let v = cfg.eval_channel_curve(id, (fm * 5) as f64);
                assert!(v >= prev, "Realism Option C #{id} decreased at FM {fm}: {prev} -> {v}");
                prev = v;
            }
        }

        // Strict idempotency & zero warnings/errors in all 5 languages
        assert!(cfg.preview_option_c_optimization().is_empty());
        assert_eq!(cfg.apply_option_c_recommended(), OptionCOptimizeReport::default());
        assert!(cfg.preview_option_c_optimization().is_empty());
        for lang in Lang::ALL {
            let rep = cfg.validate_lang(lang);
            assert!(rep.errors.is_empty(), "Realism Option C {lang:?} errors: {:?}", rep.errors);
            assert!(rep.warnings.is_empty(), "Realism Option C {lang:?} warnings: {:?}", rep.warnings);
            for n in &rep.notices {
                assert_diagnostic_hygiene("realism_option_c", lang, n);
            }
        }

        // 3. VanillaPace also stays unchanged.
        let pace = LeverConfig::from_preset(BuiltinPreset::VanillaPace);
        let mut cfg = pace.clone();
        assert_eq!(cfg.preview_option_c_optimization(), OptionCOptimizeReport::default());
        assert_eq!(cfg.apply_option_c_recommended(), OptionCOptimizeReport::default());
        assert_eq!(cfg, pace);
        for lang in Lang::ALL {
            let rep = cfg.validate_lang(lang);
            assert!(rep.errors.is_empty() && rep.warnings.is_empty());
        }
    }

    #[test]
    fn option_c_recommended_preserves_realfootball_fixture_mixes_and_valid_127_headroom() {
        let fixture = "\
# External RealFootball-Style Fixture
scope watched_only
mix 32 32 0.576
mix 32 35 0.098
mix 32 20 0.136
mix 32 24 0.093
mix 32 33 0.062
mix 32 25 0.036
remap 32 2.245 -74.69 -30 127
mix 68 68 0.452
mix 68 33 0.15
mix 68 35 0.209
mix 68 20 0.154
mix 68 67 0.035
remap 68 2.245 -74.69 -30 127
mix 54 54 0.638
mix 54 18 0.298
mix 54 58 0.064
remap 54 1.0 0.0 1 100
mix 49 49 0.772
mix 49 21 0.228
remap 49 0.819 10.89 1 100
mix 25 25 0.465
mix 25 22 0.4
mix 25 33 0.042
mix 25 38 0.093
remap 25 2.5 -90.0 -40 127
mix 16 16 0.531
mix 16 38 0.175
mix 16 37 0.233
mix 16 41 0.012
mix 16 57 0.049
remap 16 2.521 -91.29 -60 127
mix 17 17 0.71
mix 17 67 0.257
mix 17 38 0.034
remap 17 2.521 -91.29 -60 127
mix 43 43 0.945
mix 43 33 0.031
mix 43 35 0.024
mix 67 67 0.964
mix 67 38 0.036
remap 67 2.5 -90.0 -40 127
mix 19 19 0.817
mix 19 38 0.183
remap 19 2.521 -91.29 -60 127
mix 15 15 0.888
mix 15 38 0.112
remap 15 2.521 -91.29 -60 127
mix 37 37 0.908
mix 37 38 0.092
remap 37 2.521 -91.29 -60 127
mix 52 52 0.818
mix 52 44 0.182
remap 18 2.521 -91.29 -60 127
remap 22 2.521 -91.29 -60 127
remap 24 2.521 -91.29 -60 127
remap 38 2.521 -91.29 -60 127
remap 20 2.245 -74.69 -30 127
remap 21 2.245 -74.69 -30 127
remap 33 2.245 -74.69 -30 127
remap 35 2.245 -74.69 -30 127
remap 53 0.819 10.89 1 100
star_flair_mode beyond_cap
";
        let orig = LeverConfig::parse_strict(fixture).expect("fixture must parse");
        assert_eq!(orig.active_channel_count(), 22);
        let orig_rep = orig.validate();
        assert_eq!(orig_rep.total_mix_lines, 41);
        assert_eq!(orig_rep.total_remap_lines, 20);

        let mut cfg = orig.clone();
        let preview = cfg.preview_option_c_optimization();
        let applied = cfg.apply_option_c_recommended();
        assert_eq!(preview, applied);
        assert_eq!(
            applied,
            OptionCOptimizeReport {
                upgraded_to_127: 0,  // #41 and #44 remain absent
                capped_to_100: 9,    // 9 FlatTop Tech channels adapted to monotonic hi=100
                normalized_mixes: 2, // #32 and #17 normalized 1.001 -> 1.000
            }
        );
        assert_eq!(applied.total(), 11);

        // Preserves scope, star_flair, and all 41 mixes (normalized to exact 1.000)
        assert_eq!(cfg.scope, orig.scope);
        assert_eq!(cfg.star_flair, orig.star_flair);
        assert!(cfg.non_unit_mix_channels().is_empty());
        let total_mixes: usize = cfg.channels.values().map(|c| c.mixes.len()).sum();
        assert_eq!(total_mixes, 41);
        for (&id, orig_ch) in &orig.channels {
            let cur_ch = cfg.channel(id);
            assert_eq!(cur_ch.mixes.len(), orig_ch.mixes.len());
            if !cur_ch.mixes.is_empty() {
                assert!((cur_ch.mix_weight_sum() - 1.0).abs() < 1e-9, "#{id} mix sum != 1.0");
            }
            if id != 32 && id != 17 {
                assert_eq!(cur_ch.mixes, orig_ch.mixes, "#{id} unit mixes must stay verbatim");
            }
        }

        // Keeps all 8 already-valid hi=127 Headroom curves verbatim without mangling
        for hr_id in [20, 21, 25, 32, 33, 35, 67, 68] {
            assert_eq!(
                cfg.channel(hr_id).remap,
                orig.channel(hr_id).remap,
                "valid hi=127 Headroom #{hr_id} must not be overwritten"
            );
        }

        assert_eq!(cfg.channel(41).remap, None);
        assert_eq!(cfg.channel(44).remap, None);

        // Caps 9 FlatTop Tech channels to monotonic hi=100 while preserving negative floors
        for tech_id in [15, 16, 17, 18, 19, 22, 24, 37, 38] {
            assert_eq!(
                cfg.channel(tech_id).remap,
                Some(RemapRule { a: 1.684, b: -68.4, lo: -60, hi: 100 })
            );
            let mut prev = i32::MIN;
            for fm in 1..=20 {
                let v = cfg.eval_channel_curve(tech_id, (fm * 5) as f64);
                assert!(v > prev, "tech #{tech_id} not monotonic at FM {fm}");
                prev = v;
            }
            assert_eq!(prev, 100);
        }

        // Strict idempotency & zero warnings/errors across all 5 languages
        assert!(cfg.preview_option_c_optimization().is_empty());
        assert_eq!(cfg.apply_option_c_recommended(), OptionCOptimizeReport::default());
        assert!(cfg.preview_option_c_optimization().is_empty());
        for lang in Lang::ALL {
            let rep = cfg.validate_lang(lang);
            assert!(rep.errors.is_empty(), "RealFootball Option C {lang:?} errors: {:?}", rep.errors);
            assert!(rep.warnings.is_empty(), "RealFootball Option C {lang:?} warnings: {:?}", rep.warnings);
            assert_eq!(rep.total_mix_lines, 41);
            assert_eq!(rep.total_remap_lines, 20);
        }
    }

    #[test]
    fn option_c_recommended_edge_cases_deadband_mix_order_hazards_and_idempotency() {
        // 1. #41 deadband (a=1.03 -> fm20=101, eff=38), intentional standard caps,
        //    flat/nerf hi=127, and hand-edited hi=127 with un-reanchored FM 20 pivot
        let mut edge = LeverConfig::parse_strict(
            "\
remap 41 1.03 -1.8 -27 127
remap 25 1.45 -45.0 -40 127
remap 20 1.0 0.0 1 127
remap 21 0.85 9.0 1 127
remap 32 1.01 -1.0 -30 100
remap 33 1.0 0.0 1 100
remap 39 1.5 -30.0 -10 127
remap 59 1.5 -30.0 -20 120
remap 53 1.5 -30.0 1 127
remap 55 1.4 -24.0 1 115
",
        )
        .unwrap();
        let original = edge.clone();
        let prev = edge.preview_option_c_optimization();
        let app = edge.apply_option_c_recommended();
        assert_eq!(prev, app);
        assert_eq!(
            app,
            OptionCOptimizeReport {
                upgraded_to_127: 4,
                capped_to_100: 4,
                normalized_mixes: 0,
            }
        );
        // #41 deadband bumped to active boost (> 38)
        assert_eq!(edge.channel(41).remap, Some(DEFAULT_HEADROOM_RULE));
        assert!(eval_flair_inline_cf10(edge.eval_channel_curve(41, 100.0)).1 > 38);
        // #25 hand-edited hi=127 re-anchored cleanly while preserving slope 1.45 and lo -40
        assert_eq!(
            edge.channel(25).remap,
            Some(RemapRule { a: 1.45, b: -27.0, lo: -40, hi: 127 })
        );
        assert_eq!(edge.eval_channel_curve(25, 100.0), 118);
        // Repair only the two ineffective over-100 rules, not the standard caps.
        assert_eq!(edge.channel(20).remap, Some(DEFAULT_HEADROOM_RULE));
        assert_eq!(edge.channel(21).remap, Some(DEFAULT_HEADROOM_RULE));
        for id in [32, 33] {
            assert_eq!(edge.channel(id), original.channel(id));
        }
        // Second call strictly 0 and zero warnings/errors
        assert!(edge.preview_option_c_optimization().is_empty());
        assert!(edge.apply_option_c_recommended().is_empty());
        for lang in Lang::ALL {
            let rep = edge.validate_lang(lang);
            assert!(rep.errors.is_empty() && rep.warnings.is_empty(), "{lang:?}: {:?} {:?}", rep.errors, rep.warnings);
        }

        // 2. Intermediate cap with ineffective #41 headroom upgrades in one pass.
        let mut deadband = LeverConfig::parse_strict("remap 41 1.03 -3.0 -27 110\n").unwrap();
        let p = deadband.preview_option_c_optimization();
        let a = deadband.apply_option_c_recommended();
        assert_eq!(p, a);
        assert_eq!(a.upgraded_to_127, 1);
        assert_eq!(deadband.channel(41).remap, Some(DEFAULT_HEADROOM_RULE));
        assert!(deadband.preview_option_c_optimization().is_empty());
        assert!(deadband.apply_option_c_recommended().is_empty());

        // Strict parsing rejects >127, but a programmatically edited cap still needs repair.
        let mut over = LeverConfig::realism();
        over.ensure_channel(25).remap.as_mut().unwrap().hi = 128;
        assert!(over.eval_channel_curve(25, 100.0) > 100);
        assert_eq!(over.apply_option_c_recommended().upgraded_to_127, 1);
        assert_eq!(over.channel(25).remap.unwrap().hi, 127);
        assert!(over.apply_option_c_recommended().is_empty());

        // 3. Mix-before-headroom ordering invariant:
        //    #25 has mix 1.5 + flat remap (pre-norm fm20=127, post-norm fm20=100) -> must normalize AND upgrade in pass 1
        //    #41 has mix 0.5 + default 127 remap (pre-norm fm20=43, post-norm fm20=127) -> normalize makes #41 effective without rewriting remap
        let mut mix_order = LeverConfig::parse_strict(
            "\
mix 25 25 1.5
remap 25 1.0 0.0 1 127
mix 41 41 0.5
remap 41 1.675 -40.5 -27 127
",
        )
        .unwrap();
        let mo_prev = mix_order.preview_option_c_optimization();
        let mo_app = mix_order.apply_option_c_recommended();
        assert_eq!(mo_prev, mo_app);
        assert_eq!(
            mo_app,
            OptionCOptimizeReport {
                upgraded_to_127: 1, // only #25; #41 is effective after normalization
                capped_to_100: 0,
                normalized_mixes: 2,
            }
        );
        assert_eq!(mix_order.channel(25).remap, Some(DEFAULT_HEADROOM_RULE));
        assert_eq!(mix_order.channel(41).remap, Some(DEFAULT_HEADROOM_RULE));
        assert!(mix_order.preview_option_c_optimization().is_empty());
        assert!(mix_order.apply_option_c_recommended().is_empty());

        // 4. Unnormalizable all-zero mix skips 127-upgrade, preserves output, and keeps strict idempotency
        let mut zero_mix = LeverConfig::parse_strict("mix 41 41 0.0\nremap 41 1.0 0.0 1 120\n").unwrap();
        let zm_prev = zero_mix.preview_option_c_optimization();
        let zm_app = zero_mix.apply_option_c_recommended();
        assert_eq!(zm_prev, zm_app);
        assert_eq!(zm_app, OptionCOptimizeReport::default());
        assert_eq!(zero_mix.channel(41).remap, Some(RemapRule { hi: 120, ..Default::default() }));
        assert_eq!(zero_mix.eval_channel_curve(41, 100.0), 1);
        assert!(zero_mix.preview_option_c_optimization().is_empty());
        assert!(zero_mix.apply_option_c_recommended().is_empty());

        let mut zero_mix_25 = LeverConfig::parse_strict("mix 25 25 0.0\nremap 25 1.0 50 1 100\n").unwrap();
        let zm25_prev = zero_mix_25.preview_option_c_optimization();
        let zm25_app = zero_mix_25.apply_option_c_recommended();
        assert_eq!(zm25_prev, zm25_app);
        assert_eq!(zm25_app.upgraded_to_127, 0);
        assert_eq!(zm25_app.capped_to_100, 0);
        assert_eq!(zm25_app.normalized_mixes, 0);
        assert_eq!(
            zero_mix_25.channel(25).remap,
            Some(RemapRule { a: 1.0, b: 50.0, lo: 1, hi: 100 })
        );
        for fm in 1..=20 {
            assert_eq!(zero_mix_25.eval_channel_curve(25, (fm * 5) as f64), 50);
        }
        assert!(zero_mix_25.preview_option_c_optimization().is_empty());
        assert!(zero_mix_25.apply_option_c_recommended().is_empty());
    }
}
