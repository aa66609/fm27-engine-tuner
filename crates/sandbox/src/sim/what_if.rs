//! Player profile input block, non-destructive What-If override layer, hero
//! binding target, and localized evaluation diagnostics.

use fm27_tuner_core::hero_mode::{HeroArchetype, HeroConfig, HeroMode, HeroPresetKind, HeroPresetSpec};
use fm27_tuner_core::star_flair::{
    STAR_ATTR_IDX_GK_POS, StarFlairConfig, StarFlairMode, StarTier,
};
use fm27_tuner_core::vocab::star_tier_name;
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig};
use serde::{Deserialize, Serialize};

use super::pcg32::pick_lang;

/// Player gender controlling skeleton scale and animation rig selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlayerGender {
    #[default]
    Male,
    Female,
}

impl PlayerGender {
    /// Native `sianim` `slot[91]` gender byte (`0` = male, `1` = female).
    #[inline]
    pub const fn byte(self) -> u8 {
        match self {
            Self::Male => 0,
            Self::Female => 1,
        }
    }
}

/// Active flair-amplification tier resolved for one player evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EffectiveStarPlan {
    #[default]
    Off,
    VanillaCap,
    BeyondCap,
    Hero,
}

impl EffectiveStarPlan {
    /// Localized display label in all five supported languages.
    pub const fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Off => pick_lang(lang, "關閉", "关闭", "Off", "끄기", "オフ"),
            Self::VanillaCap => pick_lang(lang, "原版上限", "原版上限", "Vanilla Cap", "기본 상한", "通常上限"),
            Self::BeyondCap => pick_lang(lang, "突破上限", "突破上限", "Beyond Cap", "상한 돌파", "上限突破"),
            Self::Hero => pick_lang(lang, "英雄模式", "英雄模式", "Hero Mode", "히어로 모드", "ヒーローモード"),
        }
    }
}

/// Test player profile assembled into a real 69-byte FM27 attribute block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxPlayerProfile {
    pub name: String,
    pub gender: PlayerGender,
    pub is_goalkeeper: bool,
    pub uid: Option<u32>,
    pub flair: u8,
    pub dribbling: u8,
    pub technique: u8,
    pub first_touch: u8,
    pub decisions: u8,
    pub vision: u8,
    pub passing: u8,
    pub composure: u8,
    pub balance: u8,
    pub agility: u8,
    pub pace: u8,
    pub strength: u8,
    pub baseline_attr: u8,
    pub ca: u16,
    pub pa: u16,
    pub reputation: u16,
    pub creative_freedom: u8,
    pub ppm_mask: u64,
}

/// Converts FM display (`1..=20`) or raw (`21..=100`) attribute value to raw `1..=100`.
#[inline]
pub fn to_raw_100(val: u8, fallback_display: u8) -> u8 {
    if val == 0 {
        return (fallback_display.clamp(1, 20) * 5).clamp(1, 100);
    }
    if val <= 20 { (val * 5).clamp(1, 100) } else { val.clamp(1, 100) }
}

/// Assembles a valid 69-byte FM27 player attribute block from `profile`.
pub fn assemble_attr_block(profile: &SandboxPlayerProfile) -> [u8; 69] {
    let base = to_raw_100(profile.baseline_attr, 12);
    let mut buf = [base; 69];
    for b in &mut buf[..15] {
        *b = 1;
    }
    if profile.is_goalkeeper {
        buf[STAR_ATTR_IDX_GK_POS] = 20;
    } else {
        buf[12] = 20;
    }
    let bal = to_raw_100(profile.balance, 12);
    let pace = to_raw_100(profile.pace, 12);
    let strg = if profile.strength == 0 {
        ((u16::from(bal) + u16::from(pace) + 1) / 2).clamp(1, 100) as u8
    } else {
        to_raw_100(profile.strength, 12)
    };
    buf[16] = to_raw_100(profile.dribbling, 12);
    buf[22] = to_raw_100(profile.passing, 12);
    buf[25] = to_raw_100(profile.vision, 12);
    buf[33] = to_raw_100(profile.decisions, 12);
    buf[37] = to_raw_100(profile.first_touch, 12);
    buf[38] = to_raw_100(profile.technique, 12);
    buf[41] = to_raw_100(profile.flair, 12);
    buf[51] = strg;
    buf[53] = pace;
    buf[57] = bal;
    buf[61] = to_raw_100(profile.agility, 12);
    buf[67] = to_raw_100(profile.composure, 12);
    buf
}

/// Controls how `HeroConfig` binds to the current sandbox test player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxHeroEvalTarget {
    pub apply_to_sandbox_player: bool,
    pub selected_uid: Option<u32>,
    pub fallback_preset: HeroPresetKind,
    pub fallback_archetype: HeroArchetype,
    pub allow_gk: bool,
    pub carry: bool,
    pub zone_preview_active: bool,
    pub custom_spec: Option<HeroPresetSpec>,
    pub preset_override: Option<HeroPresetKind>,
    pub archetype_override: Option<HeroArchetype>,
    pub allow_gk_override: Option<bool>,
    pub carry_override: Option<bool>,
}

impl Default for SandboxHeroEvalTarget {
    fn default() -> Self {
        Self {
            apply_to_sandbox_player: false,
            selected_uid: None,
            fallback_preset: HeroPresetKind::Showman,
            fallback_archetype: HeroArchetype::Default,
            allow_gk: false,
            carry: false,
            zone_preview_active: false,
            custom_spec: None,
            preset_override: None,
            archetype_override: None,
            allow_gk_override: None,
            carry_override: None,
        }
    }
}

/// Non-destructive temporary overrides layered over live workbench configs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SandboxWhatIfOverrides {
    pub curve_preset: Option<BuiltinPreset>,
    pub levers_override: Option<LeverConfig>,
    pub star_mode: Option<StarFlairMode>,
    pub star_flair_override: Option<StarFlairConfig>,
    pub hero_mode: Option<HeroMode>,
    pub hero_preset: Option<HeroPresetKind>,
    pub hero_archetype: Option<HeroArchetype>,
    pub hero_spec_override: Option<HeroPresetSpec>,
    pub hero_zone_preview: Option<bool>,
    pub hero_allow_gk: Option<bool>,
    pub hero_carry: Option<bool>,
}

impl SandboxWhatIfOverrides {
    /// Returns the number of active What-If override knobs.
    pub fn override_count(&self) -> usize {
        usize::from(self.curve_preset.is_some())
            + usize::from(self.levers_override.is_some())
            + usize::from(self.star_mode.is_some())
            + usize::from(self.star_flair_override.is_some())
            + usize::from(self.hero_mode.is_some())
            + usize::from(self.hero_preset.is_some())
            + usize::from(self.hero_archetype.is_some())
            + usize::from(self.hero_spec_override.is_some())
            + usize::from(self.hero_zone_preview.is_some())
            + usize::from(self.hero_allow_gk.is_some())
            + usize::from(self.hero_carry.is_some())
    }

    /// Returns `true` when no What-If override is active.
    pub fn is_empty(&self) -> bool {
        self.override_count() == 0
    }

    /// Produces cloned effective `(LeverConfig, HeroConfig, SandboxHeroEvalTarget)`
    /// without mutating the main workbench configuration.
    pub fn resolve_effective(
        &self,
        base_levers: &LeverConfig,
        base_hero: &HeroConfig,
        base_target: &SandboxHeroEvalTarget,
    ) -> (LeverConfig, HeroConfig, SandboxHeroEvalTarget) {
        let mut levers = if let Some(ref ov) = self.levers_override {
            ov.clone()
        } else if let Some(preset) = self.curve_preset {
            base_levers.with_preset_rules(preset)
        } else {
            base_levers.clone()
        };
        if let Some(ref sf) = self.star_flair_override {
            levers.star_flair = sf.clone();
        }
        if let Some(mode) = self.star_mode {
            levers.star_flair.mode = mode;
        }
        let mut hero = base_hero.clone();
        let mut target = base_target.clone();
        if let Some(mode) = self.hero_mode {
            hero.mode = mode;
            if mode == HeroMode::On {
                target.apply_to_sandbox_player = true;
            }
        }
        if let Some(preset) = self.hero_preset {
            target.fallback_preset = preset;
            target.preset_override = Some(preset);
        }
        if let Some(arch) = self.hero_archetype {
            target.fallback_archetype = arch;
            target.archetype_override = Some(arch);
        }
        let resolved_preset = self.hero_preset.or(target.preset_override).unwrap_or_else(|| {
            target
                .selected_uid
                .and_then(|uid| hero.resolve_player(uid).map(|r| r.preset))
                .unwrap_or(target.fallback_preset)
        });
        if let Some(spec) = self.hero_spec_override {
            *hero.preset_spec_mut(resolved_preset) = spec;
            target.custom_spec = Some(spec);
        }
        if let Some(zone) = self.hero_zone_preview {
            target.zone_preview_active = zone;
        }
        if let Some(gk) = self.hero_allow_gk {
            target.allow_gk = gk;
            target.allow_gk_override = Some(gk);
        }
        if let Some(carry) = self.hero_carry {
            target.carry = carry;
            target.carry_override = Some(carry);
        }
        (levers, hero, target)
    }
}

/// Commits active What-If overrides back into the main workbench configs,
/// targeting the exact resolved Hero preset for `target`.
pub fn apply_what_if_to_workbench_for_target(
    what_if: &SandboxWhatIfOverrides,
    target: &SandboxHeroEvalTarget,
    workbench_levers: &mut LeverConfig,
    workbench_hero: &mut HeroConfig,
) {
    if let Some(ref ov) = what_if.levers_override {
        *workbench_levers = ov.clone();
    } else if let Some(preset) = what_if.curve_preset {
        *workbench_levers = workbench_levers.with_preset_rules(preset);
    }
    if let Some(ref sf) = what_if.star_flair_override {
        workbench_levers.star_flair = sf.clone();
    }
    if let Some(mode) = what_if.star_mode {
        workbench_levers.star_flair.mode = mode;
    }
    if let Some(mode) = what_if.hero_mode {
        workbench_hero.mode = mode;
    }
    if let Some(spec) = what_if.hero_spec_override {
        let preset = what_if
            .hero_preset
            .or(target.preset_override)
            .or_else(|| target.selected_uid.and_then(|uid| workbench_hero.resolve_player(uid).map(|r| r.preset)))
            .unwrap_or(target.fallback_preset);
        *workbench_hero.preset_spec_mut(preset) = spec;
    }
}

/// Commits active What-If overrides back into the main workbench configs.
pub fn apply_what_if_to_workbench(
    what_if: &SandboxWhatIfOverrides,
    workbench_levers: &mut LeverConfig,
    workbench_hero: &mut HeroConfig,
) {
    apply_what_if_to_workbench_for_target(
        what_if,
        &SandboxHeroEvalTarget::default(),
        workbench_levers,
        workbench_hero,
    );
}

/// Structured reason why Star Boost or Hero Mode made no change on a player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalNoOpReason {
    HeroGoalkeeperExcluded,
    StarGoalkeeperExcluded,
    StarVanillaCapMaxed { tier: StarTier, display_flair: u8 },
    StarAlreadyMaxed { tier: StarTier, display_flair: u8, vanilla_eff_flair: i32 },
}

impl EvalNoOpReason {
    /// Formats a localized explanation in all five supported languages.
    pub fn describe(self, lang: Lang) -> String {
        match self {
            Self::HeroGoalkeeperExcluded => pick_lang(
                lang,
                "英雄模式預設排除門將（位置欄位 buf[0] ≥ 15）；開啟「套用於門將」後可套用",
                "英雄模式默认排除门将（位置字段 buf[0] ≥ 15）；开启“应用于门将”后可生效",
                "Hero Mode excludes goalkeepers by default (buf[0] >= 15); enable Apply to GK to override",
                "히어로 모드는 기본적으로 골키퍼를 제외합니다 (buf[0] >= 15). GK 허용 시 적용됩니다",
                "ヒーローモードは標準でGKを除外します（buf[0] >= 15）。GK許可で適用可能",
            ).to_string(),
            Self::StarGoalkeeperExcluded => pick_lang(
                lang,
                "門將排除規則生效（buf[0] ≥ 15），門將不觸發明星加成",
                "门将排除规则生效（buf[0] ≥ 15），门将不触发明星加成",
                "Goalkeeper exclusion active (buf[0] >= 15); goalkeepers never receive Star Boost",
                "골키퍼 제외 규칙 적용(buf[0] >= 15): 골키퍼는 스타 부스트 대상에서 제외됩니다",
                "GK除外ルール適用（buf[0] >= 15）：GKにはスターブーストが適用されません",
            ).to_string(),
            Self::StarVanillaCapMaxed { tier, display_flair } => {
                let ts = star_tier_name(tier, lang).unwrap_or(tier.as_str());
                match lang {
                    Lang::ZhTw => format!("原版上限模式受 eff_flair ≤ 50 限制，此球員已滿配（{ts} · 才華 {display_flair}）；切至突破上限可進一步提升"),
                    Lang::ZhCn => format!("原版上限模式受 eff_flair ≤ 50 限制，此球员已满配（{ts} · 才华 {display_flair}）；切至突破上限可进一步提升"),
                    Lang::En => format!("Vanilla Cap is bounded at eff_flair <= 50; this player is already maxed ({ts}, Flair {display_flair}). Switch to Beyond Cap to lift further"),
                    Lang::Ko => format!("기본 상한 모드는 eff_flair <= 50으로 제한되어 이미 최대치입니다 ({ts}, 천재성 {display_flair}). 상한 돌파 모드로 전환하세요"),
                    Lang::Ja => format!("通常上限モードは eff_flair <= 50 が上限のため既に最大です（{ts}・直観力 {display_flair}）。上限突破へ切替で上昇"),
                }
            }
            Self::StarAlreadyMaxed { tier, display_flair, vanilla_eff_flair } => {
                let ts = star_tier_name(tier, lang).unwrap_or(tier.as_str());
                match lang {
                    Lang::ZhTw => format!("此球員原版已達 {ts} 全部門檻（才華 {display_flair} · eff_flair {vanilla_eff_flair}），無額外增幅"),
                    Lang::ZhCn => format!("此球员原版已达 {ts} 全部门槛（才华 {display_flair} · eff_flair {vanilla_eff_flair}），无额外增幅"),
                    Lang::En => format!("Player already meets all {ts} targets in vanilla (Flair {display_flair}, eff_flair {vanilla_eff_flair}); no additional boost"),
                    Lang::Ko => format!("선수가 이미 {ts} 목표치를 모두 충족합니다 (천재성 {display_flair}, eff_flair {vanilla_eff_flair})"),
                    Lang::Ja => format!("この選手は標準状態で {ts} の全目標を満たしています（直観力 {display_flair}・eff_flair {vanilla_eff_flair}）"),
                }
            }
        }
    }
}
