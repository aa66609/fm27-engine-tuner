pub mod attrs;
pub mod hero_file;
pub mod hero_mode;
pub mod lang;
pub mod presets;
pub mod preview;
pub mod star_flair;
pub mod star_flair_msg;
pub mod vocab;

pub use attrs::{
    AttrCategory, AttrMeta, ENGINE_MAX_RAW, KNOWN_ATTRS, MAX_ATTR_ID, MAX_MIX_RULES, MIN_ATTR_ID,
    PIVOT_RAW, PIVOT_TOP_RAW, attr_category, attr_en, attr_matches_query, attr_meta, attr_name,
    is_foot_attr, pivot_fm_for, pivot_raw_for,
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
pub use presets::{BuiltinPreset, DEFAULT_BALANCED_CFG};
pub use preview::{
    HeroPreview, HeroPreviewMode, HeroSkip, HeroZonePreview, PlanAPreview, PlanBPreview, PlanBSkip,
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

impl ChannelRule {
    pub fn is_empty(&self) -> bool {
        self.mixes.is_empty() && self.remap.is_none()
    }

    pub fn mix_weight_sum(&self) -> f64 {
        self.mixes.iter().map(|m| m.weight).sum()
    }

    /// Normalizes mix weights proportionally so their sum equals `1.000`.
    /// Returns `false` if the channel has no mixes or all weights sum to `0`.
    pub fn normalize_mixes(&mut self) -> bool {
        let sum = self.mix_weight_sum();
        if sum.abs() < 1e-9 || self.mixes.is_empty() {
            return false;
        }
        let mut running = 0.0;
        let last = self.mixes.len() - 1;
        for (idx, m) in self.mixes.iter_mut().enumerate() {
            if idx == last {
                m.weight = round3((1.0_f64 - running).max(0.0));
            } else {
                let w = round3(m.weight / sum);
                m.weight = w;
                running += w;
            }
        }
        true
    }

    pub fn is_approx_eq(&self, other: &Self) -> bool {
        if self.mixes.len() != other.mixes.len() {
            return false;
        }
        for (a, b) in self.mixes.iter().zip(other.mixes.iter()) {
            if a.src != b.src || (a.weight - b.weight).abs() > 1e-3 {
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
/// It gates the mix/remap only. Star Flair (Plan A and Plan B) and Hero Mode are not affected by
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

#[derive(Debug, Clone)]
pub struct LeverConfig {
    /// Ordered channel IDs (preserves file appearance order; new channels append).
    pub order: Vec<i32>,
    pub channels: BTreeMap<i32, ChannelRule>,
    pub scope: MatchScope,
    pub header_note: String,
    /// Optional Star-only Flair Gate (Plan A) & stateless `eff_flair` breakthrough (Plan B).
    pub star_flair: StarFlairConfig,
}

#[derive(Debug, Clone, Default)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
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

impl LeverConfig {
    /// Returns the 100% original `Balanced` preset.
    pub fn balanced() -> Self {
        Self::parse(DEFAULT_BALANCED_CFG)
    }

    pub fn from_preset(preset: BuiltinPreset) -> Self {
        match preset {
            BuiltinPreset::Balanced => Self::balanced(),
            BuiltinPreset::Gentle50 => {
                let mut cfg = Self::balanced();
                cfg.apply_macro_scales(0.5, 0.5, 0.5);
                // Halve every mix channel's non-self help share (exact 50% interpolation toward vanilla)
                for (&id, ch) in &mut cfg.channels {
                    if !ch.mixes.is_empty() {
                        let mut other_sum = 0.0;
                        for m in &mut ch.mixes {
                            if m.src != id {
                                m.weight = round3(m.weight * 0.5);
                                other_sum += m.weight;
                            }
                        }
                        for m in &mut ch.mixes {
                            if m.src == id {
                                m.weight = round3((1.0 - other_sum).max(0.0));
                            }
                        }
                    }
                }
                cfg.header_note = "FM27 Engine Tuner — Gentle 50%".to_string();
                cfg
            }
            BuiltinPreset::VanillaPace => {
                let mut cfg = Self::balanced();
                // Keep Acceleration (#49) and Pace (#53) strictly at vanilla 1.0x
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

    pub fn reset_channel_to_balanced(&mut self, id: i32) {
        let base = Self::balanced();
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

    /// Applies global 3-axis scaling factors relative to the `Balanced` baseline:
    /// - `tech_scale`: scales `(a - 1.0)` for Technical attributes with `a > 1.0`
    /// - `mental_scale`: scales `(a - 1.0)` for Mental attributes with `a > 1.0`
    /// - `speed_nerf_scale`: scales `(1.0 - a)` for attributes with `a < 1.0` (Pace & Acceleration)
    pub fn apply_macro_scales(
        &mut self,
        tech_scale: f64,
        mental_scale: f64,
        speed_nerf_scale: f64,
    ) {
        let base_cfg = Self::balanced();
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
                let new_b = round2(pivot_raw_for(id, new_a) * (1.0 - new_a));
                let ch = self.ensure_channel(id);
                let (lo, hi) = ch
                    .remap
                    .as_ref()
                    .map(|cur| (cur.lo, cur.hi))
                    .unwrap_or((r.lo, r.hi));
                ch.remap = Some(RemapRule {
                    a: new_a,
                    b: new_b,
                    lo,
                    hi,
                });
            } else if r.a < 1.0 {
                let new_a = round3((1.0 - (1.0 - r.a) * speed_nerf_scale).clamp(0.3, 1.5));
                let new_b = round2(pivot_raw_for(id, new_a) * (1.0 - new_a));
                let ch = self.ensure_channel(id);
                let (lo, hi) = ch
                    .remap
                    .as_ref()
                    .map(|cur| (cur.lo, cur.hi))
                    .unwrap_or((r.lo, r.hi));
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
                        Lang::Ja => format!("#{id} {nm} の連動比率 {} が有効範囲（0.0～2.0）外です", m.weight),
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
                } else if !is_foot_attr(id) && r.hi > ENGINE_MAX_RAW {
                    rep.warnings.push(match lang {
                        Lang::ZhTw => format!("#{id} {nm} 上限 hi={} 超過 100（FM 27.2.0 比賽引擎會將非雙腳屬性截斷在 100，高段評分會平頂）", r.hi),
                        Lang::ZhCn => format!("#{id} {nm} 上限 hi={} 超过 100（FM 27.2.0 比赛引擎会将非双脚属性截断在 100，高段评分会平顶）", r.hi),
                        Lang::En => format!("#{id} {nm} upper clamp hi={} exceeds 100 (FM 27.2.0 caps non-foot attributes at 100 before match curves, flat-topping elite ratings)", r.hi),
                        Lang::Ko => format!("#{id} {nm} 상한 hi={}가 100을 초과합니다 (FM 27.2.0 매치 엔진은 양발 외 능력치를 100으로 제한해 고평가 구간이 평탄화됩니다)", r.hi),
                        Lang::Ja => format!("#{id} {nm} の上限 hi={} が100を超えています（FM 27.2.0の試合エンジンは両足以外の能力を100で頭打ちにします）", r.hi),
                    });
                }
                if r.lo < -128 {
                    rep.errors.push(match lang {
                        Lang::ZhTw => format!("#{id} {nm} 下限 lo={} 低於 -128（超出 int8_t 範圍！）", r.lo),
                        Lang::ZhCn => format!("#{id} {nm} 下限 lo={} 低于 -128（超出 int8_t 范围！）", r.lo),
                        Lang::En => format!("#{id} {nm} lower clamp lo={} is below -128 (outside int8_t range!)", r.lo),
                        Lang::Ko => format!("#{id} {nm} 하한 lo={}가 -128 미만입니다 (int8_t 범위 초과!)", r.lo),
                        Lang::Ja => format!("#{id} {nm} の下限 lo={} が-128未満です（int8_t範囲外）", r.lo),
                    });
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
        out.push_str("# scope <all|watched_only>: 'watched_only' applies mix/remap only to matches you watch (skips background Full Detail AI vs AI); star_flair lines and Hero Mode are not affected by scope\n");
        out.push_str("# mix <channel> <source> <weight>: the channel's value becomes the weighted sum of the source attributes\n");
        out.push_str("# remap <attr> <a> <b> <lo> <hi>: value -> a*value + b, rounded, clamped to [lo, hi] (raw 1-100 scale)\n");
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
        // Step 1: mix always reads from unmodified snapshot `orig` (no rule chaining)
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

        // Step 2: affine remap if enabled, otherwise default [1, 100] clamp
        let (lo, hi) = if let Some(ref r) = ch.remap {
            v = v * r.a + r.b;
            (r.lo, r.hi)
        } else {
            (1, 100)
        };

        // Step 3: banker's rounding (round ties to even), clamp to [lo, hi] and signed i8 [-128, 127]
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
        let baseline = Self::balanced();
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

        // Fallback to Balanced non-self ratios (if present in current mixes) or equal split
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
                    .any(|(a, b)| a.src != b.src || (a.weight - b.weight).abs() > 1e-3)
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

    /// Updates a channel's gap multiplier `a` around its FM 27.2.0 dual-anchor pivot
    /// (`FM 20 / raw 100` for expanding non-foot rules `a > 1.0`; `FM 12 / raw 60` for
    /// compressing rules `a <= 1.0` or foot slots `#39/#40`), using safe negative bounds from
    /// its pre-compression tier and defaulting `hi` to `100` (non-foot) or `127` (foot).
    ///
    /// When `a` snaps back to `baseline`'s slope, `(b, lo, hi)` are also restored from
    /// `baseline` so legacy imported bounds (`hi = 127` / stale `lo`) clear cleanly.
    /// When `a` snaps to `1.0` (and `baseline` does not match), `(b, lo, hi)` reset to
    /// `(0.0, 1, default_hi)` so clicking `Vanilla (1.0×)` clears legacy `hi = 127` / negative `lo`.
    /// When a non-foot compressing channel (`lo >= 0`) is expanded above `1.0` and
    /// `safe_lo < 0`, `lo` widens to `safe_lo` to avoid flat-bottoming FM 1..5.
    pub fn set_gap_a(&mut self, id: i32, new_a: f64, safe_lo: i32, baseline: &LeverConfig) {
        let a = round3(new_a);
        let base_r = baseline.channels.get(&id).and_then(|c| c.remap);
        let default_hi = if is_foot_attr(id) { 127 } else { ENGINE_MAX_RAW };
        let (b, lo, hi) = if let Some(r) = base_r.filter(|r| (r.a - a).abs() < 1e-6) {
            (r.b, r.lo, r.hi)
        } else if (a - 1.0).abs() < 1e-6 {
            (0.0, 1, default_hi)
        } else {
            let pivot = pivot_raw_for(id, a);
            let b = round2(pivot * (1.0 - a));
            let (mut lo, hi) = self
                .channels
                .get(&id)
                .and_then(|c| c.remap)
                .or(base_r)
                .map(|r| (r.lo, r.hi))
                .unwrap_or((safe_lo, default_hi));
            if !is_foot_attr(id) && a > 1.0 && lo >= 0 && safe_lo < 0 {
                lo = safe_lo;
            }
            (b, lo, hi)
        };
        let ch = self.ensure_channel(id);
        ch.remap = Some(RemapRule { a, b, lo, hi });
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
    fn balanced_preset_exact_structure_and_zero_errors() {
        let cfg = LeverConfig::balanced();
        let rep = cfg.validate();
        assert!(!rep.has_errors(), "unexpected errors: {:?}", rep.errors);
        assert!(rep.warnings.is_empty(), "unexpected warnings: {:?}", rep.warnings);
        // 22 active channels: 13 mix channels (43 mix terms) + 20 remap rules = 63 rules
        assert_eq!(cfg.active_channel_count(), 22);
        assert_eq!(rep.total_mix_lines, 43);
        assert_eq!(rep.total_remap_lines, 20);
        assert_eq!(rep.total_active_rules(), 63);
        assert_eq!(cfg.active_rule_count(), 63);
        // Strict parser accepts DEFAULT_BALANCED_CFG cleanly
        assert!(LeverConfig::parse_strict(DEFAULT_BALANCED_CFG).is_ok());
    }

    #[test]
    fn all_four_presets_preserve_dual_anchor_pivots_monotonicity_and_unit_mix_sums() {
        let mid = [60u8; 69];
        let top = [100u8; 69];
        for preset in [
            BuiltinPreset::Balanced,
            BuiltinPreset::Gentle50,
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

            // Every mix channel sums to exact 1.0 within 1e-9; every remap stays <= 100
            for (&id, ch) in &cfg.channels {
                if !ch.mixes.is_empty() {
                    let sum = ch.mix_weight_sum();
                    assert!(
                        (sum - 1.0).abs() < 1e-9,
                        "preset {preset:?} channel #{id} mix sum = {sum} != 1.0"
                    );
                }
                if let Some(r) = ch.remap {
                    assert!(
                        r.hi <= ENGINE_MAX_RAW,
                        "preset {preset:?} channel #{id} hi={} > 100",
                        r.hi
                    );
                }
            }

            // Dual-anchor invariance:
            // - Expanding channels (a > 1.0) keep FM 20 (raw 100) strictly invariant at 100.
            // - Compressing channels (a < 1.0, Pace/Accel) and identity/unremapped channels
            //   keep FM 12 (raw 60) strictly invariant at 60.
            let out_mid = cfg.simulate_player(&mid);
            let out_top = cfg.simulate_player(&top);
            for slot in 0..69 {
                let id = slot as i32;
                let a = cfg.channel(id).remap.map(|r| r.a).unwrap_or(1.0);
                if a > 1.0 {
                    assert_eq!(
                        out_top[slot], 100,
                        "preset {preset:?} expanding slot #{slot} drifted from 100 to {}",
                        out_top[slot]
                    );
                } else {
                    assert_eq!(
                        out_mid[slot], 60,
                        "preset {preset:?} non-expanding slot #{slot} drifted from 60 to {}",
                        out_mid[slot]
                    );
                }
            }

            // Strict monotonicity across FM 1..=20 on all 54 modifiable slots, and zero engine cap
            for id in MIN_ATTR_ID..=MAX_ATTR_ID {
                let mut prev = i32::MIN;
                for fm in 1..=20 {
                    assert!(
                        !cfg.is_engine_capped_fm(id, fm as f64),
                        "preset {preset:?} attr #{id} unexpectedly engine-capped at FM {fm}"
                    );
                    let cur = cfg.eval_channel_curve(id, (fm * 5) as f64);
                    assert!(
                        cur > prev,
                        "preset {preset:?} attr #{id} not strictly monotonic at FM {fm}: prev={prev}, cur={cur}"
                    );
                    prev = cur;
                }
            }
        }
    }

    #[test]
    fn gentle50_is_exact_half_interpolation_of_balanced() {
        let bal = LeverConfig::from_preset(BuiltinPreset::Balanced);
        let g50 = LeverConfig::from_preset(BuiltinPreset::Gentle50);

        for (&id, bch) in &bal.channels {
            let gch = g50.channel(id);
            if let Some(br) = bch.remap {
                let gr = gch.remap.expect("Gentle50 missing remap");
                let expected_a = 1.0 + 0.5 * (br.a - 1.0);
                let expected_b = pivot_raw_for(id, expected_a) * (1.0 - expected_a);
                assert!(
                    (gr.a - expected_a).abs() < 1e-9,
                    "#{id} a mismatch: got {}, expected {}",
                    gr.a,
                    expected_a
                );
                assert!(
                    (gr.b - expected_b).abs() < 1e-9,
                    "#{id} b mismatch: got {}, expected {}",
                    gr.b,
                    expected_b
                );
            }
            if !bch.mixes.is_empty() {
                let bal_help = bal.help_share(id);
                let g50_help = g50.help_share(id);
                assert!(
                    (g50_help - bal_help * 0.5).abs() < 1e-9,
                    "#{id} help share mismatch: got {g50_help}, expected {}",
                    bal_help * 0.5
                );
            }
        }
    }

    #[test]
    fn vanilla_pace_modifies_only_pace_and_acceleration() {
        let bal = LeverConfig::from_preset(BuiltinPreset::Balanced);
        let vp = LeverConfig::from_preset(BuiltinPreset::VanillaPace);
        assert_eq!(vp.modified_channel_count(&bal), 2);
        assert!(vp.is_channel_modified_from(49, &bal));
        assert!(vp.is_channel_modified_from(53, &bal));
        assert!(!vp.is_channel_modified_from(16, &bal));
        assert_eq!(vp.channel(49).remap, Some(RemapRule::default()));
        assert_eq!(vp.channel(53).remap, Some(RemapRule::default()));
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
            BuiltinPreset::Balanced,
            BuiltinPreset::Gentle50,
            BuiltinPreset::VanillaPace,
            BuiltinPreset::VanillaOff,
        ];

        // Diverse player profiles: weak, average, elite, extreme low/high, asymmetric
        let mut profiles: Vec<[u8; 69]> = vec![[1u8; 69], [5u8; 69], [60u8; 69], [100u8; 69]];
        let mut mixed = [60u8; 69];
        for i in 0..15 {
            mixed[i] = (i as u8) + 1; // locked position ratings 1..=15
        }
        mixed[15] = 20;
        mixed[16] = 10; // drives negative output after remap!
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
                // Locked position slots 0..15 must NEVER be touched
                assert_eq!(&buf[..15], &p[..15]);
                // Exact two's-complement byte-for-byte match across all 69 slots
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
        // Vision (#25): 0.55*25 + 0.30*22 + 0.10*38 + 0.05*33, remap 1.45*v - 45.0 [-40, 100]
        // Passing (#22) also has a remap, but Vision MUST read unmodified RAW Passing!
        let cfg = LeverConfig::balanced();
        let mut p = [60u8; 69];
        p[22] = 80;
        let out = cfg.simulate_player(&p);
        // Vision mix = 60*0.55 + 80*0.30 + 60*0.10 + 60*0.05 = 33 + 24 + 6 + 3 = 66.0
        // Vision remap = 1.45 * 66.0 - 45.0 = 95.7 - 45.0 = 50.7 -> 51
        assert_eq!(out[25], 51);
        // Passing mix = 80*0.75 + 60*0.15 + 60*0.10 = 60 + 9 + 6 = 75.0
        // Passing remap = 1.65 * 75.0 - 65.0 = 123.75 - 65.0 = 58.75 -> 59
        assert_eq!(out[22], 59);

        // Banker's rounding (round ties to even): 62.5 -> 62, 63.5 -> 64
        let tie_cfg = LeverConfig::parse(
            "remap 22 0.5 32.5 1 100\nremap 24 0.5 33.5 1 100\n",
        );
        let tie_p = [60u8; 69];
        let tie_out = tie_cfg.simulate_player(&tie_p);
        // 60*0.5 + 32.5 = 62.5 -> 62 (even)
        assert_eq!(tie_out[22], 62);
        // 60*0.5 + 33.5 = 63.5 -> 64 (even)
        assert_eq!(tie_out[24], 64);

        // Extreme negative/positive clamping stays safely within i8 [-128, 127] (no wraparound)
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
            BuiltinPreset::Balanced,
            BuiltinPreset::Gentle50,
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
        // Every locked position slot 0..=14 must be rejected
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

        // Out-of-range IDs (<0 or >68)
        assert!(LeverConfig::parse_strict("remap -1 1 0 1 100\n").is_err());
        assert!(LeverConfig::parse_strict("remap 69 1 0 1 100\n").is_err());
        assert!(LeverConfig::parse_strict("mix 69 15 1.0\n").is_err());

        // Out-of-range clamp bounds & inverted bounds
        assert!(LeverConfig::parse_strict("remap 22 1 0 -129 100\n").is_err());
        assert!(LeverConfig::parse_strict("remap 22 1 0 1 128\n").is_err());
        assert!(LeverConfig::parse_strict("remap 22 1 0 80 20\n").is_err());

        // Out-of-range weight & unknown directives
        assert!(LeverConfig::parse_strict("mix 22 22 -0.1\n").is_err());
        assert!(LeverConfig::parse_strict("mix 22 22 2.5\n").is_err());
        assert!(LeverConfig::parse_strict("scale 22 2.0\n").is_err());

        // UTF-8 BOM prefix on line 1 is accepted cleanly
        let with_bom = "\u{feff}remap 22 2.0 -60.0 -30 127\n";
        let parsed = LeverConfig::parse_strict(with_bom).unwrap();
        assert_eq!(parsed.active_rule_count(), 1);
    }

    #[test]
    fn warns_on_int8_overflow_and_mix_sum_drift() {
        let mut cfg = LeverConfig::balanced();
        cfg.ensure_channel(53).remap = Some(RemapRule {
            a: 1.0,
            b: 0.0,
            lo: 1,
            hi: 130,
        });
        let rep = cfg.validate();
        assert!(rep.has_errors());

        let mut drift = LeverConfig::balanced();
        drift.ensure_channel(52).mixes = vec![MixTerm { src: 52, weight: 0.5 }];
        let rep2 = drift.validate();
        assert!(!rep2.has_errors());
        assert!(!rep2.warnings.is_empty());
    }

    #[test]
    fn eval_channel_curve_matches_apply_in_place_on_ties_and_i8_clamps() {
        // Reproduce exact float-summation tie case: mix 22 22 0.012 + mix 22 38 0.988 + remap 22 1.5 0 1 100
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

        // Verify exact curve parity for Balanced and Gentle50 across all 54 channels and raw 1..=100
        for preset in [BuiltinPreset::Balanced, BuiltinPreset::Gentle50] {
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

        // Unclamped remap bounds > i8 still clamp to [-128, 127] in curve & help_example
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

        // Mix-only channel (remap == None) still reports clamp status against default [1, 100]
        let mix_only = LeverConfig::parse_strict("mix 22 22 1.5\nmix 22 38 0.5\n").unwrap();
        assert_eq!(mix_only.clamp_status_fm(22, 18.0), Some(true));
        assert_eq!(mix_only.clamp_status_fm(22, 2.0), None);
    }

    #[test]
    fn fmt_float_precision_bounds_normalize_and_plain_diffs_mix_weights() {
        // Non-physical remap coefficients rejected by strict parser & validator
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

        // fmt_float preserves up to 6 decimals without overflow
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

        // normalize_mixes returns false on all-zero weights
        let mut ch_zero = ChannelRule {
            mixes: vec![MixTerm { src: 22, weight: 0.0 }],
            remap: None,
        };
        assert!(!ch_zero.normalize_mixes());

        // set_help_share handles custom zero-weight non-Balanced source and missing self term
        let mut custom = LeverConfig::parse_strict("mix 22 15 0.0\n").unwrap();
        custom.set_help_share(22, 0.30);
        let ch = custom.channel(22);
        assert!((ch.mix_weight_sum() - 1.0).abs() < 1e-6);
        assert!(ch.mixes.iter().any(|m| m.src == 22 && (m.weight - 0.70).abs() < 1e-3));
        assert!(ch.mixes.iter().any(|m| m.src == 15 && (m.weight - 0.30).abs() < 1e-3));

        // plain_diffs_from detects mix-weight rebalancing even when help_share is constant
        let base = LeverConfig::balanced();
        let mut rebalanced = base.clone();
        for m in &mut rebalanced.ensure_channel(22).mixes {
            if m.src == 38 {
                m.weight = 0.10;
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

        // has_same_rules ignores header_note (empty imported file == VanillaOff)
        let empty_imported = LeverConfig::parse_strict("").unwrap();
        let vanilla_off = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        assert!(empty_imported.has_same_rules(&vanilla_off));

        // validate_lang flags out-of-range / NaN mix weights across all 5 languages (0 CJK in En/Ko)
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

        // 1. Legacy hi=127 remains strictly parseable & bit-exact, but warns on non-foot attrs in all 5 langs
        let legacy = LeverConfig::parse_strict("remap 38 2.25 -75.0 -55 127\n").unwrap();
        assert_eq!(legacy.eval_channel_curve(38, 100.0), 127);
        assert!(legacy.is_engine_capped_fm(38, 20.0));
        assert!(legacy.is_engine_capped_fm(38, 16.0)); // 2.25*80 - 75 = 105 > 100
        assert!(!legacy.is_engine_capped_fm(38, 15.0)); // 2.25*75 - 75 = 93.75 -> 94 <= 100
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

        // 2. Foot slots (#39 Left Foot, #40 Right Foot) bypass FM 27.2.0's <=100 cap -> 0 warnings & not capped
        for foot_id in [39, 40] {
            assert!(is_foot_attr(foot_id));
            assert_eq!(pivot_raw_for(foot_id, 2.0), PIVOT_RAW);
            assert_eq!(pivot_fm_for(foot_id, 2.0), 12);
            let foot_cfg = LeverConfig::parse_strict(&format!("remap {foot_id} 1.5 -30.0 1 127\n")).unwrap();
            assert_eq!(foot_cfg.eval_channel_curve(foot_id, 100.0), 120);
            assert!(!foot_cfg.is_engine_capped_fm(foot_id, 20.0));
            for lang in Lang::ALL {
                let rep = foot_cfg.validate_lang(lang);
                assert!(!rep.has_errors());
                assert!(
                    rep.warnings.is_empty(),
                    "foot #{foot_id} hi=127 should not warn in {lang:?}: {:?}",
                    rep.warnings
                );
            }
        }

        // 3. IEEE-754 guardrail: Gentle50 Vision/Composure (1.225 * 100.0 - 22.5 = 100.00000000000001)
        // MUST round to 100 before comparing and NOT false-positive as engine-capped!
        let g50 = LeverConfig::from_preset(BuiltinPreset::Gentle50);
        for id in [25, 67] {
            let r = g50.channel(id).remap.unwrap();
            assert!((r.a - 1.225).abs() < 1e-9 && (r.b - (-22.5)).abs() < 1e-9);
            assert_eq!(g50.eval_channel_curve(id, 100.0), 100);
            assert!(!g50.is_engine_capped_fm(id, 20.0));
            assert_eq!(g50.clamp_status_fm(id, 20.0), None);
        }

        // 4. set_gap_a defaults hi=100 (non-foot) vs hi=127 (foot) and uses dual-anchor pivot
        let bal = LeverConfig::balanced();
        let mut custom = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        custom.set_gap_a(26, 1.5, -60, &bal); // Handling (#26, non-foot, expanding)
        let r26 = custom.channel(26).remap.unwrap();
        assert_eq!(r26, RemapRule { a: 1.5, b: -50.0, lo: -60, hi: 100 });
        assert_eq!(pivot_fm_for(26, 1.5), 20);

        custom.set_gap_a(26, 0.8, -60, &bal); // compressing switches smoothly to FM 12 pivot
        let r26_comp = custom.channel(26).remap.unwrap();
        assert_eq!(r26_comp, RemapRule { a: 0.8, b: 12.0, lo: -60, hi: 100 });
        assert_eq!(pivot_fm_for(26, 0.8), 12);

        custom.set_gap_a(39, 1.5, 1, &bal); // Left Foot (#39) keeps FM 12 pivot and default hi=127
        let r39 = custom.channel(39).remap.unwrap();
        assert_eq!(r39, RemapRule { a: 1.5, b: -30.0, lo: 1, hi: 127 });

        // 5. Snapping a legacy hi=127/lo=-55 channel to Balanced or Vanilla (1.0x) clears
        // legacy bounds and warnings cleanly (and dragging back >1.0 widens lo to safe_lo).
        let mut snapped = bal.clone();
        snapped.ensure_channel(22).remap = Some(RemapRule { a: 2.25, b: -75.0, lo: -55, hi: 127 });
        assert_eq!(snapped.validate().warnings.len(), 1);
        assert!(snapped.is_channel_modified_from(22, &bal));
        snapped.set_gap_a(22, 1.0, -60, &bal);
        assert_eq!(
            snapped.channel(22).remap,
            Some(RemapRule { a: 1.0, b: 0.0, lo: 1, hi: 100 })
        );
        assert!(snapped.validate().warnings.is_empty());
        snapped.set_gap_a(22, 1.8, -60, &bal);
        assert_eq!(
            snapped.channel(22).remap,
            Some(RemapRule { a: 1.8, b: -80.0, lo: -60, hi: 100 })
        );
        snapped.ensure_channel(22).remap = Some(RemapRule { a: 2.25, b: -75.0, lo: -55, hi: 127 });
        snapped.set_gap_a(22, 1.65, -60, &bal);
        assert_eq!(
            snapped.channel(22).remap,
            Some(RemapRule { a: 1.65, b: -65.0, lo: -60, hi: 100 })
        );
        assert!(snapped.validate().warnings.is_empty());
        assert!(!snapped.is_channel_modified_from(22, &bal));

        // 6. Expanding a compressing channel (Pace #53, lo=1) above a=1.0 widens lo to safe_lo (-10)
        // so FM 1..5 do not flat-bottom at 1; snapping back to Balanced (0.85) restores lo=1.
        let mut pace_exp = bal.clone();
        pace_exp.set_gap_a(53, 1.35, -10, &bal);
        assert_eq!(
            pace_exp.channel(53).remap,
            Some(RemapRule { a: 1.35, b: -35.0, lo: -10, hi: 100 })
        );
        pace_exp.set_gap_a(53, 0.85, -10, &bal);
        assert_eq!(
            pace_exp.channel(53).remap,
            Some(RemapRule { a: 0.85, b: 9.0, lo: 1, hi: 100 })
        );
        assert!(!pace_exp.is_channel_modified_from(53, &bal));
    }

    #[test]
    fn star_flair_directives_roundtrip_validate_and_reject_unsafe_eff_above_100() {
        // Default Balanced emits zero star_flair lines (100% backward compatible).
        let bal = LeverConfig::balanced();
        assert!(!bal.star_flair.is_enabled());
        assert!(!bal.serialize().contains("star_flair_"));

        // Valid Plan A and Plan B directives parse strictly and round-trip identically.
        let txt = "\
star_flair_mode plan_b_auto
star_flair_tier 1 145 6500 or 75 75 80 45 none
star_flair_tier 2 158 7200 and 82 80 88 65 PMtt,PMoo
star_flair_tier 3 170 8200 and 88 85 98 90 PMtt,PMok,PMoo
";
        let cfg = LeverConfig::parse_strict(txt).expect("valid star_flair config");
        assert!(!cfg.is_empty());
        assert_eq!(cfg.active_rule_count(), 1);
        assert_eq!(cfg.star_flair.mode, StarFlairMode::PlanBAuto);
        assert!(cfg.star_flair.mode.uses_plan_b2());
        assert!(cfg.star_flair.mode.uses_plan_b1());
        assert_eq!(cfg.star_flair.t3.plan_b_eff_flair, 90);
        assert_eq!(
            cfg.star_flair.t3.ppm_mask,
            PPM_BIT_PMTT | PPM_BIT_PMOK | PPM_BIT_PMOO
        );

        let serialized = cfg.serialize();
        let reparsed = LeverConfig::parse_strict(&serialized).expect("round-trip must parse");
        assert_eq!(reparsed.star_flair, cfg.star_flair);
        assert!(reparsed.has_same_rules(&cfg));
        assert!(!reparsed.validate().has_errors());

        // Plan B eff_flair > 100 MUST be rejected strictly (prevents Flair_rolled >= 120 overflow!).
        let unsafe_eff = "\
star_flair_mode plan_b_auto
star_flair_tier 3 170 8200 and 88 85 98 115 PMtt
";
        let errs = LeverConfig::parse_strict(unsafe_eff)
            .expect_err("plan_b_eff > 100 must be rejected");
        assert!(errs[0].contains("100"), "unexpected error: {:?}", errs);

        // PMro opt-in parses cleanly and emits a validation warning when enabled.
        let pmro_cfg = LeverConfig::parse_strict(
            "star_flair_mode plan_a\nstar_flair_tier 3 170 8200 and 88 85 98 90 PMtt,PMro\n",
        )
        .expect("PMro opt-in must parse");
        assert_eq!(pmro_cfg.star_flair.mode, StarFlairMode::PlanA);
        assert!(!pmro_cfg.star_flair.mode.uses_plan_b());
        let rep = pmro_cfg.validate();
        assert!(!rep.has_errors());
        assert!(!rep.warnings.is_empty(), "PMro should emit an AI warning");
    }

    #[test]
    fn match_scope_directive_roundtrips_and_validates_strictly() {
        // Default config without `scope` line parses as MatchScope::All and omits `scope` on serialize.
        let bal = LeverConfig::balanced();
        assert_eq!(bal.scope, MatchScope::All);
        assert!(
            !bal.serialize().lines().any(|l| l.trim() == "scope watched_only" || l.trim() == "scope all"),
            "default All scope should keep levers.cfg backward-compatible"
        );

        // Enabling WatchedOnly serializes `scope watched_only` and round-trips through strict & permissive parsers.
        let mut watched = bal.clone();
        watched.scope = MatchScope::WatchedOnly;
        let text = watched.serialize();
        assert!(text.lines().any(|l| l.trim() == "scope watched_only"));

        let parsed_strict = LeverConfig::parse_strict(&text).expect("strict parse of watched_only");
        let parsed_perm = LeverConfig::parse(&text);
        assert_eq!(parsed_strict.scope, MatchScope::WatchedOnly);
        assert_eq!(parsed_perm.scope, MatchScope::WatchedOnly);

        // `has_same_rules` ignores scope (preserving curve preset identity), whereas `has_same_config` checks both.
        assert!(watched.has_same_rules(&bal));
        assert!(!watched.has_same_config(&bal));
        assert!(watched.has_same_config(&parsed_strict));

        // Explicit `scope all` (case-insensitive) overrides an earlier `scope watched_only`.
        let override_cfg =
            LeverConfig::parse_strict("scope watched_only\nscope ALL # back to all\nremap 22 1.65 -65 -60 100\n")
                .expect("override scope");
        assert_eq!(override_cfg.scope, MatchScope::All);

        // Invalid syntax / unknown scope tokens rejected in all 5 languages.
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
        // One levers.cfg carrying all five directives: scope, mix, remap, star_flair_mode, star_flair_tier.
        let txt = "\
scope watched_only
mix 22 38 0.25
remap 22 2.25 -75 -55 127
remap 49 0.85 9 1 100
star_flair_mode plan_b_auto
star_flair_tier 1 145 6500 or 75 75 80 45 none
star_flair_tier 2 158 7200 and 82 80 88 65 PMtt,PMoo
star_flair_tier 3 170 8200 and 88 85 98 90 PMtt,PMok,PMoo
";
        for lang in Lang::ALL {
            let cfg = LeverConfig::parse_strict_lang(txt, lang)
                .unwrap_or_else(|e| panic!("five-directive config must parse in {lang:?}: {e:?}"));
            assert_eq!(cfg.scope, MatchScope::WatchedOnly);
            assert_eq!(cfg.star_flair.mode, StarFlairMode::PlanBAuto);
            assert_eq!(cfg.star_flair.t3.plan_b_eff_flair, 90);
            assert_eq!(cfg.channel(22).mixes.len(), 1);
            assert_eq!(cfg.channel(49).remap, Some(RemapRule { a: 0.85, b: 9.0, lo: 1, hi: 100 }));
        }

        let cfg = LeverConfig::parse_strict(txt).expect("five-directive config must parse");
        assert!(!cfg.is_empty());
        assert!(!cfg.validate().has_errors());

        // serialize -> parse_strict / parse (permissive) reproduce the same scope, rules and star tiers.
        let serialized = cfg.serialize();
        assert!(serialized.lines().any(|l| l.trim() == "scope watched_only"));
        assert!(serialized.contains("star_flair_mode plan_b_auto"));
        let strict = LeverConfig::parse_strict(&serialized).expect("serialized text must re-parse");
        let permissive = LeverConfig::parse(&serialized);
        for reparsed in [&strict, &permissive] {
            assert_eq!(reparsed.scope, cfg.scope);
            assert_eq!(reparsed.star_flair, cfg.star_flair);
            assert_eq!(reparsed.channels, cfg.channels);
            assert!(reparsed.has_same_config(&cfg));
        }
        assert_eq!(strict.serialize(), serialized, "serialize must be a fixed point");

        // Scope stays independent of the star_flair lines: flipping only scope keeps the rules equal.
        let mut all_scope = cfg.clone();
        all_scope.scope = MatchScope::All;
        assert!(all_scope.has_same_rules(&cfg));
        assert!(!all_scope.has_same_config(&cfg));
        let all_text = all_scope.serialize();
        assert!(!all_text.lines().any(|l| l.trim().starts_with("scope ")));
        let all_reparsed = LeverConfig::parse_strict(&all_text).expect("scope all text must parse");
        assert_eq!(all_reparsed.scope, MatchScope::All);
        assert_eq!(all_reparsed.star_flair, cfg.star_flair);

        // A star_flair-only file under watched_only is NOT Mod Off (Plan A still has work to do).
        let star_only = LeverConfig::parse_strict("scope watched_only\nstar_flair_mode plan_a\n")
            .expect("scope + star_flair_mode must parse");
        assert_eq!(star_only.scope, MatchScope::WatchedOnly);
        assert!(!star_only.is_empty());

        // The unknown-directive diagnostic lists all five directives in every language.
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
        let bal = LeverConfig::balanced();
        let mut star = LeverConfig::balanced();
        star.star_flair.mode = StarFlairMode::PlanB1Commentary;
        // A Star-only difference is one setting difference (like scope), not zero.
        assert_eq!(star.setting_diff_count(&bal), 1);
        assert_eq!(bal.setting_diff_count(&star), 1);
        // Mode off but a custom tier line still differs (the line is written to levers.cfg).
        let mut tier_only = LeverConfig::balanced();
        tier_only.star_flair.t2.min_ca = 151;
        assert_eq!(tier_only.setting_diff_count(&bal), 1);
        // scope + Star differ: two settings.
        let mut both = star.clone();
        both.scope = MatchScope::WatchedOnly;
        assert_eq!(both.setting_diff_count(&bal), 2);
        assert_eq!(bal.setting_diff_count(&bal.clone()), 0);

        // A preset owns only the attribute rules: scope and Star come from the workbench.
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
}
