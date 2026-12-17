use crate::i18n::{Lang, pick};
use crate::model::{AttrCategory, ENGINE_MAX_RAW, LeverConfig, attr_category, is_foot_attr};
use crate::tokens::fmt_minus_int;

/// FM 27.2.0 out-of-position familiarity penalty tiers (`Natural = 0`, `Accomplished = 4`,
/// `Competent = 9`, `Makeshift = 19`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OopLevel {
    #[default]
    Natural,
    Accomplished,
    Competent,
    Makeshift,
}

impl OopLevel {
    pub const fn penalty(self) -> i32 {
        match self {
            OopLevel::Natural => 0,
            OopLevel::Accomplished => 4,
            OopLevel::Competent => 9,
            OopLevel::Makeshift => 19,
        }
    }

    /// Cycles active out-of-position severity (`Makeshift -> Competent -> Accomplished -> Makeshift`).
    pub const fn cycle_non_natural(self) -> Self {
        match self {
            OopLevel::Natural | OopLevel::Accomplished => OopLevel::Makeshift,
            OopLevel::Makeshift => OopLevel::Competent,
            OopLevel::Competent => OopLevel::Accomplished,
        }
    }
}

/// Interactive match-state preview parameters mirroring FM 27.2.0's pre-clamp modifier pipeline
/// (condition fatigue, match sharpness, and out-of-position penalty).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchStatePreview {
    pub condition_pct: u8,
    pub sharpness_pct: u8,
    pub oop: OopLevel,
}

impl Default for MatchStatePreview {
    fn default() -> Self {
        Self::fresh()
    }
}

impl MatchStatePreview {
    pub const fn fresh() -> Self {
        Self {
            condition_pct: 100,
            sharpness_pct: 100,
            oop: OopLevel::Natural,
        }
    }

    pub const fn tired_50() -> Self {
        Self {
            condition_pct: 50,
            sharpness_pct: 100,
            oop: OopLevel::Natural,
        }
    }

    pub const fn tired_50_oop() -> Self {
        Self {
            condition_pct: 50,
            sharpness_pct: 100,
            oop: OopLevel::Makeshift,
        }
    }

    /// Activates `50% Cond + Makeshift OOP`, or cycles `Makeshift -> Competent -> Accomplished`
    /// when already previewing an out-of-position state.
    pub const fn toggle_or_cycle_oop(self) -> Self {
        match self.oop {
            OopLevel::Natural | OopLevel::Accomplished => Self::tired_50_oop(),
            OopLevel::Makeshift | OopLevel::Competent => Self {
                condition_pct: 50,
                sharpness_pct: 100,
                oop: self.oop.cycle_non_natural(),
            },
        }
    }

    pub const fn is_fresh(self) -> bool {
        self.condition_pct >= 100
            && self.sharpness_pct >= 100
            && matches!(self.oop, OopLevel::Natural)
    }

    /// Compact localized label shown inside the curve plot when previewing a non-fresh state.
    pub fn badge_label(self, lang: Lang) -> Option<String> {
        if self.is_fresh() {
            return None;
        }
        let cond = self.condition_pct;
        let oop_tag = match self.oop {
            OopLevel::Natural => None,
            OopLevel::Accomplished => Some(pick(lang, "熟練客串", "熟练客串", "Accomp OOP", "비주포(능숙)", "適性熟練")),
            OopLevel::Competent => Some(pick(lang, "勝任客串", "胜任客串", "Comp OOP", "비주포(가능)", "適性並")),
            OopLevel::Makeshift => Some(pick(lang, "生疏客串", "生疏客串", "Makeshift OOP", "비주포", "適性外")),
        };
        Some(match (lang, oop_tag) {
            (Lang::ZhTw, Some(o)) => format!("{cond}% 體力＋{o}"),
            (Lang::ZhTw, None) => format!("{cond}% 體力"),
            (Lang::ZhCn, Some(o)) => format!("{cond}% 体力 + {o}"),
            (Lang::ZhCn, None) => format!("{cond}% 体力"),
            (Lang::En, Some(o)) => format!("{cond}% Cond + {o}"),
            (Lang::En, None) => format!("{cond}% Cond"),
            (Lang::Ko, Some(o)) => format!("체력 {cond}% + {o}"),
            (Lang::Ko, None) => format!("체력 {cond}%"),
            (Lang::Ja, Some(o)) => format!("体力{cond}%＋{o}"),
            (Lang::Ja, None) => format!("体力{cond}%"),
        })
    }
}

/// Verified FM 27.2.0 out-of-position penalty multiplier for attribute `id`:
/// - `#33 Decisions`, `#35 Positioning`: `3` (`-3× OOP`)
/// - Other 6 Mental/VisCom `ALL_MODS` (`#20, #21, #25, #32, #67, #68`), `#44 Work Rate`,
///   and GK `#34 One On Ones`, `#36 Reflexes`: `2` (`-2× OOP`)
/// - Outfield Technical, Physical, and all other slots: `0` (goalkeepers played outfield
///   receive an extra `-1×` on Technical, noted in copy).
pub const fn oop_multiplier(id: i32) -> i32 {
    match id {
        33 | 35 => 3,
        20 | 21 | 25 | 32 | 34 | 36 | 44 | 67 | 68 => 2,
        _ => 0,
    }
}

/// Returns `true` for outfield Technical and Physical attributes exempt from normal outfield OOP
/// penalties (`#20 Marking` is Mental-gated with `-2× OOP` and returns `false`).
pub fn is_outfield_oop_exempt(id: i32) -> bool {
    matches!(
        attr_category(id),
        AttrCategory::Technical | AttrCategory::Physical
    ) && oop_multiplier(id) == 0
}

/// Pre-clamp `+20` bonus on the primary evaluation path (ONLY `#30 Kicking` applies `+20`
/// unconditionally on its primary path; `#44 Work Rate` and `#60 Aggression` only receive `+20`
/// on secondary conditional high-motivation branches and stay `0` here).
pub const fn primary_preclamp_plus20(id: i32) -> i32 {
    match id {
        30 => 20,
        _ => 0,
    }
}

/// Formats Col 2 ("Modded Raw" / "Base Raw") of the Pipeline card so its displayed
/// post-modifier and clamped value ALWAYS matches Col 3 Stage-1's exact input (including
/// `#30 Kicking`'s unconditional pre-clamp `+20`).
pub fn format_pipeline_raw_cell(id: i32, raw_val: i32, state: MatchStatePreview) -> String {
    let tmod = temp_mod_for_attr(id, raw_val, state);
    let plus20 = primary_preclamp_plus20(id);
    let adjusted = raw_val + tmod + plus20;
    let capped = if id == 41 || is_foot_attr(id) {
        adjusted
    } else {
        adjusted.min(ENGINE_MAX_RAW)
    };
    match (tmod != 0, plus20 != 0) {
        (true, true) => format!(
            "{} ({} +{plus20}) → {}",
            fmt_minus_int(raw_val),
            fmt_minus_int(tmod),
            fmt_minus_int(capped)
        ),
        (true, false) => format!(
            "{} ({}) → {}",
            fmt_minus_int(raw_val),
            fmt_minus_int(tmod),
            fmt_minus_int(capped)
        ),
        (false, true) => format!(
            "{} (+{plus20}) → {}",
            fmt_minus_int(raw_val),
            fmt_minus_int(capped)
        ),
        (false, false) => {
            if capped != raw_val {
                format!("{} → {}", fmt_minus_int(raw_val), fmt_minus_int(capped))
            } else {
                fmt_minus_int(raw_val)
            }
        }
    }
}

/// Effective raw value for 1–20 "Feel" readouts (`f18 - f8`, linked-attribute example):
/// exempts `#41 Flair` (`FreshSafeOver100`, real fresh boost for `CF <= 15`) alongside feet
/// (`#39/#40`), matching Comparator Feel mode while leaving [`engine_effective_raw`] unchanged.
pub fn feel_effective_raw(id: i32, raw: i32) -> i32 {
    if id == 41 || is_foot_attr(id) {
        raw
    } else {
        raw.min(ENGINE_MAX_RAW)
    }
}

pub use fm27_tuner_core::eval_flair_inline_cf10;

/// Exact FM 27.2.0 pre-clamp temporary modifier (sharpness, fatigue, OOP) with soft-floor damping
/// applied before `min(val, 100)`.
pub fn temp_mod_for_attr(id: i32, raw: i32, state: MatchStatePreview) -> i32 {
    if state.is_fresh() {
        return 0;
    }
    let cond_loss = (100 - state.condition_pct.min(100)) as i32;
    let sharp_loss = (100 - state.sharpness_pct.min(100)) as i32;
    let oop_pen = state.oop.penalty();

    let (sharp_mod, fat_mod, oop_mod) = match id {
        // 8 Mental / VisCom ALL_MODS slots: sharp_D=500, fat_D=175, OOP=-3x (#33/#35) or -2x (other 6)
        20 | 21 | 25 | 32 | 33 | 35 | 67 | 68 => (
            -(90 * sharp_loss) / 500,
            -(60 * cond_loss) / 175,
            -oop_multiplier(id) * oop_pen,
        ),
        // #44 Work Rate & GK #34/#36: sharp=0, fat=0, -2x OOP
        34 | 36 | 44 => (0, 0, -2 * oop_pen),
        // Sprint Physical pair (#49 Acceleration, #53 Pace): sharp_D=250, fat_D=150, OOP=0
        49 | 53 => (-(90 * sharp_loss) / 250, -(60 * cond_loss) / 150, 0),
        // Other non-exempt Physical (#51, #54, #57, #61): sharp_D=250, fat_D=250, OOP=0
        // (#52 Stamina takes Physical Morale/Fam only, not fatigue/sharpness; #65 is JT1-exempt)
        51 | 54 | 57 | 61 => (-(90 * sharp_loss) / 250, -(60 * cond_loss) / 250, 0),
        // Outfield Technical + GK Technical (#26, #30, #31): sharp_D=750, fat_D=400, OOP=0
        15 | 16 | 17 | 18 | 19 | 22 | 23 | 24 | 26 | 30 | 31 | 37 | 38 | 42 | 45 | 50 => {
            (-(90 * sharp_loss) / 750, -(60 * cond_loss) / 400, 0)
        }
        // #41 Flair (inline CF formula), feet (#39/#40), #52 Stamina, and exempt/static slots
        _ => (0, 0, 0),
    };

    let total = sharp_mod + fat_mod + oop_mod;
    if total >= 0 {
        return total;
    }
    let knee = if raw > 40 {
        -((20 + raw / 2) / 2)
    } else {
        -20
    };
    if total < knee {
        -((-(knee + total)) >> 1)
    } else {
        total
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrecompTier {
    Tech60,   // 0.60x + 40
    VisCom70, // 0.70x + 30
    Mental75, // 0.75x + 25
    Phys90,   // 0.90x + 10
    Exempt,   // 1.00x
}

impl PrecompTier {
    pub fn mul_add(self) -> (i32, i32) {
        match self {
            PrecompTier::Tech60 => (60, 40),
            PrecompTier::VisCom70 => (70, 30),
            PrecompTier::Mental75 => (75, 25),
            PrecompTier::Phys90 => (90, 10),
            PrecompTier::Exempt => (100, 0),
        }
    }

    pub fn safe_lo(self) -> i32 {
        match self {
            PrecompTier::Tech60 => -60,
            PrecompTier::VisCom70 => -40,
            PrecompTier::Mental75 => -30,
            PrecompTier::Phys90 => -10,
            PrecompTier::Exempt => 1,
        }
    }

    pub fn compact_label(self, lang: Lang) -> &'static str {
        match self {
            PrecompTier::Tech60 => pick(lang, "打 6 折 +40", "打 6 折 +40", "0.60× +40", "60% +40", "0.60× +40"),
            PrecompTier::VisCom70 => pick(lang, "打 7 折 +30", "打 7 折 +30", "0.70× +30", "70% +30", "0.70× +30"),
            PrecompTier::Mental75 => pick(lang, "打 75 折 +25", "打 75 折 +25", "0.75× +25", "75% +25", "0.75× +25"),
            PrecompTier::Phys90 => pick(lang, "9 折 +10", "9 折 +10", "0.90× +10", "90% +10", "0.90× +10"),
            PrecompTier::Exempt => pick(lang, "原值直通", "原值直通", "Pass-through", "원값 직통", "そのまま"),
        }
    }

    pub fn short_label(self, lang: Lang) -> &'static str {
        match self {
            PrecompTier::Tech60 => pick(lang, "先打 6 折再保底 +40", "先打 6 折再保底 +40", "0.60× with +40 floor", "60% 압축 +40 하한", "0.60倍＋下限40"),
            PrecompTier::VisCom70 => pick(lang, "先打 7 折再保底 +30", "先打 7 折再保底 +30", "0.70× with +30 floor", "70% 압축 +30 하한", "0.70倍＋下限30"),
            PrecompTier::Mental75 => pick(lang, "先打 75 折再保底 +25", "先打 75 折再保底 +25", "0.75× with +25 floor", "75% 압축 +25 하한", "0.75倍＋下限25"),
            PrecompTier::Phys90 => pick(lang, "幾乎不壓縮（9 折 +10）", "几乎不压缩（9 折 +10）", "Barely compressed (0.90× +10)", "거의 비압축 (90% +10)", "ほぼ非圧縮（0.90倍＋10）"),
            PrecompTier::Exempt => pick(lang, "豁免不壓縮（原值直通）", "豁免不压缩（原值直通）", "Exempt (no pre-compression)", "압축 면제 (원값 통과)", "圧縮免除（原値直通）"),
        }
    }

    pub fn explain(self, lang: Lang) -> &'static str {
        match self {
            PrecompTier::Tech60 => pick(lang, "把低分大幅抬高，強弱差直接縮水四成", "把低分大幅抬高，强弱差直接缩水四成", "lifts low scores sharply and shrinks skill gaps by 40%", "낮은 점수를 크게 올려 실력 차를 40% 축소", "低能力を大きく底上げし実力差を4割圧縮"),
            PrecompTier::VisCom70 => pick(lang, "弱將被保底抬高，差距縮水三成", "弱将被保底抬高，差距缩水三成", "lifts low ratings and trims gaps by 30%", "약점을 끌어올려 격차를 30% 축소", "低評価を底上げし差を3割圧縮"),
            PrecompTier::Mental75 => pick(lang, "弱將略有保底，差距縮水兩成半", "弱将略有保底，差距缩水两成半", "pads low ratings and trims gaps by 25%", "낮은 수치를 보정해 격차를 25% 축소", "低評価を補い差を25%圧縮"),
            PrecompTier::Phys90 => pick(lang, "體能幾乎原汁原味保留差距", "体能几乎原汁原味保留差距", "preserves almost the full physical spread", "신체 능력 격차를 거의 그대로 유지", "フィジカル差をほぼそのまま保持"),
            PrecompTier::Exempt => pick(lang, "原汁原味不打折，直接進入下一步", "原汁原味不打折，直接进入下一步", "enters Stage 2 untouched", "할인 없이 2단계로 직행", "割引なしで第2段階へ直行"),
        }
    }
}

/// Verified FM27 main-engine metadata for each modifiable attribute slot (`15..=68`).
#[derive(Debug, Clone, Copy)]
pub struct EngineAttrInfo {
    pub id: i32,
    pub curve: Option<u8>, // None = default ÷5
    pub tier: PrecompTier,
    pub live: u32,
    pub det: u32,
    pub roll: u32,
    pub core: bool,
    pub jt1_exempt: bool,
    pub role_tw: &'static str,
    pub role_cn: &'static str,
    pub role_en: &'static str,
    pub role_ko: &'static str,
    pub role_ja: &'static str,
}

impl EngineAttrInfo {
    /// Whether Stage-1 pre-compression actually executes in vanilla FM27.
    pub fn gated(&self) -> bool {
        matches!(self.curve, Some(c) if c >= 4)
            && self.tier != PrecompTier::Exempt
            && self.id != 39
            && self.id != 40
    }

    pub fn other(&self) -> u32 {
        self.live.saturating_sub(self.det + self.roll)
    }

    pub fn roll_pct(&self) -> f64 {
        if self.live == 0 {
            0.0
        } else {
            self.roll as f64 / self.live as f64 * 100.0
        }
    }

    pub fn role(&self, lang: Lang) -> &'static str {
        pick(lang, self.role_tw, self.role_cn, self.role_en, self.role_ko, self.role_ja)
    }

    pub fn precomp_compact(&self, lang: Lang) -> &'static str {
        if self.gated() {
            self.tier.compact_label(lang)
        } else {
            PrecompTier::Exempt.compact_label(lang)
        }
    }
}

pub fn curve_compact(curve: Option<u8>, lang: Lang) -> &'static str {
    match curve {
        Some(0) => pick(lang, "壓進 11–20", "压进 11–20", "11–20 band", "11–20 구간", "11–20帯"),
        Some(1) => pick(lang, "壓進 11–30", "压进 11–30", "11–30 band", "11–30 구간", "11–30帯"),
        Some(2) => pick(lang, "壓進 6–15", "压进 6–15", "6–15 band", "6–15 구간", "6–15帯"),
        Some(3) => pick(lang, "壓進 6–25", "压进 6–25", "6–25 band", "6–25 구간", "6–25帯"),
        Some(4) => pick(lang, "換算 34 分制", "换算 34 分制", "34-pt scale", "34점제", "34点制"),
        Some(5) => pick(lang, "高分加權 30 分制", "高分加权 30 分制", "Top-weighted 30", "고점 가중 30", "高評価加重30"),
        Some(6) => pick(lang, "換算 40 分制", "换算 40 分制", "40-pt scale", "40점제", "40点制"),
        Some(7) => pick(lang, "高分加權 35 分制", "高分加权 35 分制", "Top-weighted 35", "고점 가중 35", "高評価加重35"),
        Some(8) => pick(lang, "對半 50 分制", "对半 50 分制", "Half 50-pt", "절반 50점제", "半減50点制"),
        Some(9) => pick(lang, "低分折減制", "低分折减制", "Low-cut 50", "저점 감쇠 50", "低評価減衰50"),
        _ => pick(lang, "直接 ÷5", "直接 ÷5", "Direct ÷5", "직접 ÷5", "直接 ÷5"),
    }
}

pub fn curve_plain_phrase(curve: Option<u8>, gated: bool, lang: Lang) -> &'static str {
    if gated {
        match curve {
            Some(4) => pick(lang, "再換算成 34 分制", "再换算成 34 分制", "then scaled to 34-pt", "이후 34점제 환산", "続いて34点制へ換算"),
            Some(6) => pick(lang, "再換算成 40 分制", "再换算成 40 分制", "then scaled to 40-pt", "이후 40점제 환산", "続いて40点制へ換算"),
            Some(8) => pick(lang, "再對半換算成 50 分制", "再对半换算成 50 分制", "then halved to a 50-pt scale", "이후 절반 50점제 환산", "続いて半減50点制へ換算"),
            _ => pick(lang, "再依曲線換算", "再依曲线换算", "then mapped by curve", "이후 곡선 환산", "続いて曲線換算"),
        }
    } else {
        match curve {
            Some(0) => pick(lang, "壓進 11–20 分區間", "压进 11–20 分布区间", "compressed into 11–20", "11–20 구간으로 압축", "11–20帯へ圧縮"),
            Some(1) => pick(lang, "壓進 11–30 分區間", "压进 11–30 分布区间", "compressed into 11–30", "11–30 구간으로 압축", "11–30帯へ圧縮"),
            Some(4) => pick(lang, "換算成 34 分制", "换算成 34 分制", "scaled to 34-pt", "34점제 환산", "34点制へ換算"),
            Some(6) => pick(lang, "換算成 40 分制", "换算成 40 分制", "scaled to 40-pt", "40점제 환산", "40点制へ換算"),
            Some(8) => pick(lang, "對半換算成 50 分制", "对半换算成 50 分制", "halved to 50-pt", "절반 50점제 환산", "半減50点制へ換算"),
            _ => pick(lang, "直接除 5 回 1–20 分", "直接除 5 回 1–20 分", "divided by 5 back to 1–20", "5로 나눠 1–20 환산", "そのまま÷5で1–20へ"),
        }
    }
}

/// Exact Stage-1 signed 32-bit idiv (truncation toward zero), verified against `game_plugin.dll`.
pub fn stage1_precomp(x: i32, tier: PrecompTier) -> i32 {
    if tier == PrecompTier::Exempt {
        return x;
    }
    let (mul, add) = tier.mul_add();
    (x * mul) / 100 + add
}

/// Exact Stage-2 curve evaluation (`0..=9` or default `÷5`), verified 247,296/247,296 against FM27.
pub fn stage2_curve(x: i32, curve: Option<u8>) -> i32 {
    let Some(c) = curve else {
        return ((x + 3) / 5).max(1);
    };
    let (c0, c1, c2, c3, c4, c5): (i32, i32, i32, i32, i32, Option<i32>) = match c {
        0 => (1, 1, 5, 10, 10, None),
        1 => (1, 1, 3, 5, 10, None),
        2 => (1, 1, 5, 10, 5, None),
        3 => (1, 1, 3, 5, 5, None),
        4 => (1, 1, 2, 3, 0, None),
        5 => (1, 1, 3, 5, 0, Some(10)),
        6 => (1, 2, 0, 5, 0, None),
        7 => (1, 1, 2, 4, 0, Some(15)),
        8 => (1, 1, 1, 2, 0, None),
        9 => (90, 1, 1, 2, 0, None),
        _ => return ((x + 3) / 5).max(1),
    };
    let t = x.min((x * x) / c0);
    let mut y = (t * c1 + c2) / c3 + c4;
    if let Some(fold) = c5 {
        if y > fold {
            y = 2 * y - fold;
        }
    }
    y.max(1)
}

pub fn engine_attr(id: i32) -> &'static EngineAttrInfo {
    ENGINE_ATTRS
        .iter()
        .find(|a| a.id == id)
        .unwrap_or(&ENGINE_ATTRS[0])
}

/// FM 27.2.0 (`ME >= 0x1B010021`, active via `[MATCH+0xA3A] = 0x1B020001`) clamps all
/// non-foot attributes at `raw <= 100` before Stage-1 pre-compression and Stage-2 curves.
/// Only Left Foot (`#39`) and Right Foot (`#40`) bypass this cap in both
/// `get_effective_attribute` and `cache_updater`.
pub fn engine_effective_raw(id: i32, raw: i32) -> i32 {
    if is_foot_attr(id) {
        raw
    } else {
        raw.min(ENGINE_MAX_RAW)
    }
}

#[allow(dead_code)]
pub fn eval_precomp(id: i32, raw: i32) -> i32 {
    let capped = engine_effective_raw(id, raw);
    let info = engine_attr(id);
    if info.gated() {
        stage1_precomp(capped, info.tier)
    } else {
        capped
    }
}

pub fn eval_engine(id: i32, raw: i32) -> i32 {
    let capped = engine_effective_raw(id, raw);
    let info = engine_attr(id);
    let pre = if info.gated() {
        stage1_precomp(capped, info.tier)
    } else {
        capped
    };
    stage2_curve(pre, info.curve)
}

pub fn axis_max(id: i32) -> i32 {
    eval_engine(id, 127).max(eval_engine(id, 100))
}

#[derive(Debug, Clone, Copy)]
pub struct EngineTrace {
    pub fm: i32,
    pub raw: i32,
    pub mod_val: i32,
    pub clamped: Option<bool>, // Some(true)=hi, Some(false)=lo (config [lo, hi])
    pub engine_capped: bool,   // true when FM 27.2.0 caps non-foot mod_val > 100 down to 100
    pub v_pre: i32,
    pub m_pre: i32,
    pub v_out: i32,
    pub m_out: i32,
}

#[allow(dead_code)]
pub fn trace_attr(cfg: &LeverConfig, id: i32, fm: i32) -> EngineTrace {
    let raw = fm * 5;
    let mod_val = cfg.eval_channel_curve(id, raw as f64);
    let clamped = cfg.clamp_status_fm(id, fm as f64);
    let engine_capped = !is_foot_attr(id) && mod_val > ENGINE_MAX_RAW;
    EngineTrace {
        fm,
        raw,
        mod_val,
        clamped,
        engine_capped,
        v_pre: eval_precomp(id, raw),
        m_pre: eval_precomp(id, mod_val),
        v_out: eval_engine(id, raw),
        m_out: eval_engine(id, mod_val),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SpanSummary {
    pub v_lo: i32,
    pub v_hi: i32,
    pub m_lo: i32,
    pub m_hi: i32,
    pub v_span: i32,
    pub m_span: i32,
    pub ratio: f64,
    pub v_mid: i32,
    pub m_mid: i32,
}

#[allow(dead_code)]
pub fn span_compare(cfg: &LeverConfig, id: i32) -> SpanSummary {
    let t1 = trace_attr(cfg, id, 1);
    let t20 = trace_attr(cfg, id, 20);
    let t8 = trace_attr(cfg, id, 8);
    let t18 = trace_attr(cfg, id, 18);
    let v_span = t20.v_out - t1.v_out;
    let m_span = t20.m_out - t1.m_out;
    let ratio = if v_span != 0 {
        m_span as f64 / v_span as f64
    } else {
        1.0
    };
    SpanSummary {
        v_lo: t1.v_out,
        v_hi: t20.v_out,
        m_lo: t1.m_out,
        m_hi: t20.m_out,
        v_span,
        m_span,
        ratio,
        v_mid: t18.v_out - t8.v_out,
        m_mid: t18.m_out - t8.m_out,
    }
}

pub fn eval_precomp_in_state(id: i32, raw: i32, state: MatchStatePreview) -> i32 {
    if id == 41 {
        return eval_flair_inline_cf10(raw).0;
    }
    let adjusted = raw + temp_mod_for_attr(id, raw, state) + primary_preclamp_plus20(id);
    let capped = engine_effective_raw(id, adjusted);
    let info = engine_attr(id);
    if info.gated() {
        stage1_precomp(capped, info.tier)
    } else {
        capped
    }
}

pub fn eval_engine_in_state(id: i32, raw: i32, state: MatchStatePreview) -> i32 {
    if id == 41 {
        return eval_flair_inline_cf10(raw).1;
    }
    let adjusted = raw + temp_mod_for_attr(id, raw, state) + primary_preclamp_plus20(id);
    let capped = engine_effective_raw(id, adjusted);
    let info = engine_attr(id);
    let pre = if info.gated() {
        stage1_precomp(capped, info.tier)
    } else {
        capped
    };
    stage2_curve(pre, info.curve)
}

pub fn trace_attr_in_state(
    cfg: &LeverConfig,
    id: i32,
    fm: i32,
    state: MatchStatePreview,
) -> EngineTrace {
    let raw = fm * 5;
    let mod_val = cfg.eval_channel_curve(id, raw as f64);
    let clamped = cfg.clamp_status_fm(id, fm as f64);
    let engine_capped = if id == 41 || is_foot_attr(id) {
        false
    } else {
        let adjusted = mod_val + temp_mod_for_attr(id, mod_val, state) + primary_preclamp_plus20(id);
        mod_val > ENGINE_MAX_RAW && adjusted > ENGINE_MAX_RAW
    };
    EngineTrace {
        fm,
        raw,
        mod_val,
        clamped,
        engine_capped,
        v_pre: eval_precomp_in_state(id, raw, state),
        m_pre: eval_precomp_in_state(id, mod_val, state),
        v_out: eval_engine_in_state(id, raw, state),
        m_out: eval_engine_in_state(id, mod_val, state),
    }
}

pub fn span_compare_in_state(
    cfg: &LeverConfig,
    id: i32,
    state: MatchStatePreview,
) -> SpanSummary {
    let t1 = trace_attr_in_state(cfg, id, 1, state);
    let t20 = trace_attr_in_state(cfg, id, 20, state);
    let t8 = trace_attr_in_state(cfg, id, 8, state);
    let t18 = trace_attr_in_state(cfg, id, 18, state);
    let v_span = t20.v_out - t1.v_out;
    let m_span = t20.m_out - t1.m_out;
    let ratio = if v_span != 0 {
        m_span as f64 / v_span as f64
    } else {
        1.0
    };
    SpanSummary {
        v_lo: t1.v_out,
        v_hi: t20.v_out,
        m_lo: t1.m_out,
        m_hi: t20.m_out,
        v_span,
        m_span,
        ratio,
        v_mid: t18.v_out - t8.v_out,
        m_mid: t18.m_out - t8.m_out,
    }
}

pub fn is_speed_attr(id: i32) -> bool {
    id == 49 || id == 53
}

pub fn gap_slider_range(id: i32) -> (f64, f64) {
    if is_speed_attr(id) {
        (0.30, 1.50)
    } else {
        (0.50, 4.00)
    }
}

pub fn heat_log_max() -> f64 {
    let max_live = ENGINE_ATTRS
        .iter()
        .map(|a| a.live)
        .max()
        .unwrap_or(482) as f64;
    (1.0_f64 + max_live).ln()
}

/// Complete 54 modifiable attributes (`15..=68`), verified against FM 27.2.0 `game_plugin.dll`.
pub const ENGINE_ATTRS: &[EngineAttrInfo] = &[
    EngineAttrInfo { id: 15, curve: Some(8), tier: PrecompTier::Tech60, live: 18, det: 17, roll: 0, core: true, jt1_exempt: false,
        role_tw: "邊路送進禁區的傳中準度與弧線", role_cn: "边路送进禁区的传中准度与弧线", role_en: "Accuracy and whip of deliveries from wide areas", role_ko: "측면에서 페널티박스로 올리는 크로스 정확도", role_ja: "サイドからエリア内へ送るクロスの精度" },
    EngineAttrInfo { id: 16, curve: Some(8), tier: PrecompTier::Tech60, live: 46, det: 19, roll: 23, core: true, jt1_exempt: false,
        role_tw: "帶球推進、一對一過人的控球能力", role_cn: "带球推进、一对一过人的控球能力", role_en: "Close control when running at defenders 1v1", role_ko: "드리블 돌파와 일대일 볼 컨트롤 능력", role_ja: "ボールを運ぶ力と1対1の仕掛け" },
    EngineAttrInfo { id: 17, curve: Some(8), tier: PrecompTier::Tech60, live: 10, det: 5, roll: 0, core: true, jt1_exempt: false,
        role_tw: "禁區內把機會變成進球的終結能力", role_cn: "禁区内把机会变成进球的终结能力", role_en: "Clinical shot placement inside the penalty box", role_ko: "페널티박스 안에서의 득점 마무리 능력", role_ja: "ペナルティエリア内での決定力" },
    EngineAttrInfo { id: 18, curve: Some(8), tier: PrecompTier::Tech60, live: 35, det: 17, roll: 18, core: true, jt1_exempt: false,
        role_tw: "頭球攻門、解圍與爭頂後的落點控制", role_cn: "头球攻门、解围与争顶后的落点控制", role_en: "Direction and power on aerial headers and clearances", role_ko: "헤더 슛과 공중볼 클리어링 정확도", role_ja: "ヘディングシュートやクリアの精度" },
    EngineAttrInfo { id: 19, curve: Some(8), tier: PrecompTier::Tech60, live: 9, det: 9, roll: 0, core: true, jt1_exempt: false,
        role_tw: "禁區外起腳的威脅與準度", role_cn: "禁区外起脚的威胁与准度", role_en: "Threat and accuracy of strikes from outside the box", role_ko: "페널티박스 밖 중거리 슈팅의 위협과 정확도", role_ja: "エリア外からのミドルシュートの威力と精度" },
    EngineAttrInfo { id: 20, curve: Some(8), tier: PrecompTier::Mental75, live: 158, det: 1, roll: 156, core: true, jt1_exempt: false,
        role_tw: "貼身跟住對手，不讓他舒服拿球", role_cn: "贴身跟住对手，不让他舒服拿球", role_en: "Staying tight to opponents to deny space on the ball", role_ko: "상대 공격수를 밀착 마크해 공간을 차단", role_ja: "相手に密着して自由なボール保持を防ぐ" },
    EngineAttrInfo { id: 21, curve: Some(8), tier: PrecompTier::Mental75, live: 93, det: 5, roll: 88, core: true, jt1_exempt: false,
        role_tw: "沒拿球時找空檔、拉扯防線的跑位", role_cn: "没拿球时找空档、拉扯防线的跑位", role_en: "Finding pockets of space and timing runs off the ball", role_ko: "공이 없을 때 빈 공간을 찾아 침투하는 움직임", role_ja: "ボールを持たない時のスペース探しと裏抜け" },
    EngineAttrInfo { id: 22, curve: Some(8), tier: PrecompTier::Tech60, live: 17, det: 12, roll: 0, core: true, jt1_exempt: false,
        role_tw: "短傳與長傳的準度和力道", role_cn: "短传与长传的准度和力道", role_en: "Weight and precision of short and long passes", role_ko: "짧은 패스와 롱패스의 정확도와 세기", role_ja: "ショート・ロングパスの精度と強弱" },
    EngineAttrInfo { id: 23, curve: Some(8), tier: PrecompTier::Tech60, live: 5, det: 3, roll: 0, core: false, jt1_exempt: false,
        role_tw: "主罰點球時的準度與把握度", role_cn: "主罚点球时的准度与把握度", role_en: "Reliability and placement from the penalty spot", role_ko: "페널티킥 키커로서의 정확도와 성공률", role_ja: "PKキッカーとしての精度と安定感" },
    EngineAttrInfo { id: 24, curve: Some(8), tier: PrecompTier::Tech60, live: 8, det: 1, roll: 7, core: true, jt1_exempt: false,
        role_tw: "出腳斷球的時機與乾淨程度", role_cn: "出脚断球的时机与干净程度", role_en: "Timing and cleanliness when winning the ball cleanly", role_ko: "파울 없이 공을 빼앗는 태클 타이밍", role_ja: "クリーンにボールを奪うタックルの精度" },
    EngineAttrInfo { id: 25, curve: Some(8), tier: PrecompTier::VisCom70, live: 149, det: 15, roll: 122, core: true, jt1_exempt: false,
        role_tw: "看見別人看不見的傳球路線", role_cn: "看见别人看不见的传球路线", role_en: "Spotting line-breaking passes others miss", role_ko: "수비 라인을 가르는 창의적인 패스 길 포착", role_ja: "決定的なパスコースを見つけ出す視野" },
    EngineAttrInfo { id: 26, curve: Some(8), tier: PrecompTier::Tech60, live: 9, det: 9, roll: 0, core: false, jt1_exempt: false,
        role_tw: "門將接球穩不穩、會不會脫手", role_cn: "门将接球稳不稳、会不会脱手", role_en: "Goalkeeper's ability to hold shots without spilling", role_ko: "골키퍼가 공을 흘리지 않고 안정적으로 잡는 능력", role_ja: "GKがシュートを弾かず確実にキャッチする力" },
    EngineAttrInfo { id: 27, curve: None, tier: PrecompTier::Phys90, live: 23, det: 23, roll: 0, core: false, jt1_exempt: false,
        role_tw: "門將出擊攔截高球時能觸及的高度", role_cn: "门将出击拦截高球时能触及的高度", role_en: "Goalkeeper's maximum reach claiming high balls", role_ko: "골키퍼가 공중볼을 처리할 때 닿는 최고 높이", role_ja: "GKがハイボールを処理する際の最高到達点" },
    EngineAttrInfo { id: 28, curve: None, tier: PrecompTier::Mental75, live: 27, det: 9, roll: 18, core: false, jt1_exempt: false,
        role_tw: "門將掌控禁區、主動出擊處理傳中", role_cn: "门将掌控禁区、主动出击处理传中", role_en: "Goalkeeper's authority claiming crosses in the box", role_ko: "골키퍼가 페널티박스를 장악하고 크로스를 처리", role_ja: "GKがエリア内を支配しクロスへ対応する力" },
    EngineAttrInfo { id: 29, curve: None, tier: PrecompTier::Mental75, live: 3, det: 3, roll: 0, core: false, jt1_exempt: false,
        role_tw: "門將用口令指揮後防線站位", role_cn: "门将用口令指挥后防线站位", role_en: "Goalkeeper organizing the backline's positioning", role_ko: "골키퍼가 수비진의 위치 선정을 지휘하는 능력", role_ja: "GKがDFラインのポジショニングを統率する力" },
    EngineAttrInfo { id: 30, curve: Some(6), tier: PrecompTier::Tech60, live: 6, det: 5, roll: 0, core: false, jt1_exempt: false,
        role_tw: "門將大腳開球的距離與準度", role_cn: "门将大脚开球的距离与准度", role_en: "Distance and accuracy of goalkeeper long kicks", role_ko: "골키퍼 롱킥의 비거리와 정확도", role_ja: "GKのロングキックの飛距離と精度" },
    EngineAttrInfo { id: 31, curve: Some(8), tier: PrecompTier::Tech60, live: 6, det: 6, roll: 0, core: false, jt1_exempt: false,
        role_tw: "門將手拋發動快攻的距離與準度", role_cn: "门将手抛发动快攻的距离与准度", role_en: "Distance and accuracy of goalkeeper throws", role_ko: "골키퍼 스로잉의 비거리와 정확도", role_ja: "GKのスローイングによる配球精度" },
    EngineAttrInfo { id: 32, curve: Some(8), tier: PrecompTier::Mental75, live: 285, det: 7, roll: 272, core: true, jt1_exempt: false,
        role_tw: "提早讀懂比賽下一步會怎麼走", role_cn: "提早读懂比赛下一步会怎么走", role_en: "Reading the next pass or bounce a step early", role_ko: "경기 전개를 한 발 앞서 읽어내는 예측력", role_ja: "試合の次の展開を一歩早く読む力" },
    EngineAttrInfo { id: 33, curve: Some(8), tier: PrecompTier::Mental75, live: 482, det: 17, roll: 465, core: true, jt1_exempt: false,
        role_tw: "在對的時間做出對的選擇", role_cn: "在对的时间做出对的选择", role_en: "Choosing the right action at the right moment", role_ko: "매 순간 가장 합리적인 선택을 내리는 판단력", role_ja: "最適なタイミングで正しい選択を下す力" },
    EngineAttrInfo { id: 34, curve: Some(6), tier: PrecompTier::Exempt, live: 5, det: 1, roll: 4, core: false, jt1_exempt: false,
        role_tw: "門將面對單刀球時的封堵能力", role_cn: "门将面对单刀球时的封堵能力", role_en: "Goalkeeper's composure and angle-closing in 1v1s", role_ko: "골키퍼의 일대일 단독 찬스 방어 능력", role_ja: "GKが1対1の局面でコースを塞ぐ力" },
    EngineAttrInfo { id: 35, curve: Some(8), tier: PrecompTier::Mental75, live: 120, det: 3, roll: 117, core: true, jt1_exempt: false,
        role_tw: "無球防守時站在對的位置", role_cn: "无球防守时站在对的位置", role_en: "Holding the right defensive lanes out of possession", role_ko: "수비 시 올바른 위치를 잡는 위치 선정", role_ja: "守備時に最適なポジションを取る力" },
    EngineAttrInfo { id: 36, curve: Some(8), tier: PrecompTier::Exempt, live: 28, det: 0, roll: 28, core: false, jt1_exempt: false,
        role_tw: "門將近距離撲救的反應速度", role_cn: "门将近距离扑救的反应速度", role_en: "Goalkeeper's instinctive reaction speed to close shots", role_ko: "근거리 슈팅에 대한 골키퍼의 반사 신경", role_ja: "至近距離のシュートに対するGKの反応速度" },
    EngineAttrInfo { id: 37, curve: Some(8), tier: PrecompTier::Tech60, live: 20, det: 3, roll: 12, core: true, jt1_exempt: false,
        role_tw: "第一腳把球停穩、立刻銜接下一步", role_cn: "第一脚把球停稳、立刻衔接下一步", role_en: "Cushioning the ball cleanly into the next action", role_ko: "첫 터치로 공을 안정적으로 제어하는 능력", role_ja: "ファーストタッチで次の動作へつなぐ技術" },
    EngineAttrInfo { id: 38, curve: Some(8), tier: PrecompTier::Tech60, live: 164, det: 34, roll: 127, core: true, jt1_exempt: false,
        role_tw: "腳下動作的細膩與完成度", role_cn: "脚下动作的细腻与完成度", role_en: "Overall polish and execution of technical ball skills", role_ko: "볼을 다루는 섬세함과 기술적 완성도", role_ja: "足元の繊細さとプレー全体の完成度" },
    EngineAttrInfo { id: 39, curve: None, tier: PrecompTier::Exempt, live: 142, det: 138, roll: 0, core: false, jt1_exempt: false,
        role_tw: "左腳出球能力，也是逆足懲罰的來源", role_cn: "左脚出球能力，也是逆足惩罚的来源", role_en: "Left-foot proficiency and weak-foot penalty factor", role_ko: "왼발 숙련도 및 약발 페널티 기준", role_ja: "左足の精度（逆足ペナルティの基準）" },
    EngineAttrInfo { id: 40, curve: None, tier: PrecompTier::Exempt, live: 143, det: 139, roll: 0, core: false, jt1_exempt: false,
        role_tw: "右腳出球能力，也是逆足懲罰的來源", role_cn: "右脚出球能力，也是逆足惩罚的来源", role_en: "Right-foot proficiency and weak-foot penalty factor", role_ko: "오른발 숙련도 및 약발 페널티 기준", role_ja: "右足の精度（逆足ペナルティの基準）" },
    EngineAttrInfo { id: 41, curve: Some(8), tier: PrecompTier::Exempt, live: 73, det: 5, roll: 66, core: true, jt1_exempt: true,
        role_tw: "敢做出意想不到的創造性動作", role_cn: "敢做出意想不到的创造性动作", role_en: "Willingness to attempt unexpected creative plays", role_ko: "예측 불가능한 창의적 플레이 시도 빈도", role_ja: "意表を突く創造的なプレーを仕掛ける発想力" },
    EngineAttrInfo { id: 42, curve: Some(8), tier: PrecompTier::Tech60, live: 6, det: 6, roll: 0, core: false, jt1_exempt: false,
        role_tw: "角球開出的落點品質", role_cn: "角球开出的落点品质", role_en: "Quality and accuracy of corner deliveries", role_ko: "코너킥 낙하지점의 정확도와 질", role_ja: "コーナーキックの質と精度" },
    EngineAttrInfo { id: 43, curve: Some(6), tier: PrecompTier::Exempt, live: 97, det: 8, roll: 87, core: false, jt1_exempt: true,
        role_tw: "配合戰術紀律並與隊友默契串聯", role_cn: "配合战术纪律并与队友默契串联", role_en: "Following tactical instructions and combining with teammates", role_ko: "전술 지시 이행과 동료와의 연계 협력", role_ja: "戦術規律を守り味方と連動する力" },
    EngineAttrInfo { id: 44, curve: None, tier: PrecompTier::Exempt, live: 278, det: 5, roll: 271, core: false, jt1_exempt: true,
        role_tw: "願意跑、願意回追的程度", role_cn: "愿意跑、愿意回追的程度", role_en: "Willingness to press, track back, and cover ground", role_ko: "적극적인 압박과 수비 가담 의지", role_ja: "走り続け、献身的にプレス・帰陣する意識" },
    EngineAttrInfo { id: 45, curve: Some(0), tier: PrecompTier::Tech60, live: 26, det: 21, roll: 0, core: false, jt1_exempt: false,
        role_tw: "手拋界外球能擲多遠", role_cn: "手抛界外球能掷多远", role_en: "Maximum distance on long throw-ins", role_ko: "장거리 스로인 비거리 능력", role_ja: "ロングスローの飛距離" },
    EngineAttrInfo { id: 46, curve: None, tier: PrecompTier::Exempt, live: 18, det: 4, roll: 14, core: false, jt1_exempt: true,
        role_tw: "門將做出冒險、出人意表動作的傾向", role_cn: "门将做出冒险、出人意表动作的倾向", role_en: "Goalkeeper's tendency for risky or unorthodox moves", role_ko: "골키퍼의 모험적이고 변칙적인 플레이 성향", role_ja: "GKの型破り・リスクを取る行動傾向" },
    EngineAttrInfo { id: 47, curve: None, tier: PrecompTier::Exempt, live: 6, det: 6, roll: 0, core: false, jt1_exempt: true,
        role_tw: "門將離開門線主動出擊的傾向", role_cn: "门将离开门线主动出击的倾向", role_en: "Goalkeeper's tendency to sweep off the line", role_ko: "골키퍼가 골라인을 나와 적극 차단하는 성향", role_ja: "GKがラインを飛び出して対応する傾向" },
    EngineAttrInfo { id: 48, curve: None, tier: PrecompTier::Exempt, live: 5, det: 5, roll: 0, core: false, jt1_exempt: true,
        role_tw: "門將選擇擊出而非接住的傾向", role_cn: "门将选择击出而非接住的倾向", role_en: "Goalkeeper's preference to punch rather than catch", role_ko: "캐칭 대신 펀칭을 선택하는 성향", role_ja: "キャッチよりパンチングを選ぶ傾向" },
    EngineAttrInfo { id: 49, curve: Some(8), tier: PrecompTier::Phys90, live: 21, det: 18, roll: 2, core: true, jt1_exempt: false,
        role_tw: "從靜止衝刺到全速的起步爆發", role_cn: "从静止冲刺到全速的起步爆发", role_en: "How quickly a player reaches top sprint speed", role_ko: "정지 상태에서 최고 속도에 도달하는 가속력", role_ja: "トップスピードに達するまでの初速の鋭さ" },
    EngineAttrInfo { id: 50, curve: Some(8), tier: PrecompTier::Tech60, live: 31, det: 28, roll: 0, core: false, jt1_exempt: false,
        role_tw: "任意球直接射門或傳中的品質", role_cn: "任意球直接射门或传中的品质", role_en: "Quality of direct shots and deliveries from free kicks", role_ko: "직접 프리킥 슈팅 및 크로스 정확도", role_ja: "直接FK・間接FKのキック精度" },
    EngineAttrInfo { id: 51, curve: Some(1), tier: PrecompTier::Phys90, live: 35, det: 20, roll: 13, core: false, jt1_exempt: false,
        role_tw: "身體對抗時扛住對手的力量", role_cn: "身体对抗时扛住对手的力量", role_en: "Physical power to hold off challenges in duels", role_ko: "몸싸움 경합에서 상대를 버텨내는 힘", role_ja: "フィジカルコンタクトで当たり負けない強さ" },
    EngineAttrInfo { id: 52, curve: Some(1), tier: PrecompTier::Phys90, live: 21, det: 19, roll: 0, core: false, jt1_exempt: false,
        role_tw: "撐滿 90 分鐘的體能續航", role_cn: "撑满 90 分钟的体能续航", role_en: "Endurance to maintain output across 90 minutes", role_ko: "90분 내내 활동량을 유지하는 지구력", role_ja: "90分間パフォーマンスを維持する持久力" },
    EngineAttrInfo { id: 53, curve: Some(8), tier: PrecompTier::Phys90, live: 156, det: 145, roll: 1, core: true, jt1_exempt: false,
        role_tw: "全速衝刺時的極速", role_cn: "全速冲刺时的极速", role_en: "Maximum sprinting top speed across open turf", role_ko: "전력 질주 시의 최고 주력", role_ja: "全力疾走時のトップスピード" },
    EngineAttrInfo { id: 54, curve: None, tier: PrecompTier::Phys90, live: 55, det: 53, roll: 0, core: false, jt1_exempt: false,
        role_tw: "起跳爭頂時能觸及的最高點", role_cn: "起跳争顶时能触及的最高点", role_en: "Peak height reached in aerial duels", role_ko: "공중볼 경합 시 점프로 닿는 최고 높이", role_ja: "ジャンプ時の最高到達点" },
    EngineAttrInfo { id: 55, curve: None, tier: PrecompTier::Mental75, live: 2, det: 0, roll: 0, core: false, jt1_exempt: false,
        role_tw: "在場上凝聚隊友、帶動全隊士氣（僅套用於場內即時讀取）", role_cn: "在场上凝聚队友、带动全队士气（仅作用于场内即时读取）", role_en: "On-pitch influence inspiring teammates (applies to in-match reads)", role_ko: "경기장에서 동료를 이끄는 리더십 (경기 중 실시간 판정에 적용)", role_ja: "ピッチ上でチームを牽引する統率力（試合中のリアルタイム判定に適用）" },
    EngineAttrInfo { id: 56, curve: None, tier: PrecompTier::Exempt, live: 15, det: 15, roll: 0, core: false, jt1_exempt: true,
        role_tw: "犯規與小動作的傾向", role_cn: "犯规与小动作的倾向", role_en: "Tendency to commit cynical fouls or bend rules", role_ko: "거친 반칙과 비신사적 플레이 성향", role_ja: "ファウルやラフプレーを起こす傾向" },
    EngineAttrInfo { id: 57, curve: Some(8), tier: PrecompTier::Phys90, live: 54, det: 25, roll: 29, core: false, jt1_exempt: false,
        role_tw: "受衝撞時維持重心不倒的能力", role_cn: "受冲撞时维持重心不倒的能力", role_en: "Staying upright under physical pressure", role_ko: "충돌이나 압박 속에서도 중심을 유지하는 능력", role_ja: "当たりを受けても体勢を崩さないバランス" },
    EngineAttrInfo { id: 58, curve: None, tier: PrecompTier::Exempt, live: 21, det: 5, roll: 16, core: false, jt1_exempt: false,
        role_tw: "敢衝撞、敢在危險區域出腳", role_cn: "敢冲撞、敢在危险区域出脚", role_en: "Commitment to contested headers and 50/50 challenges", role_ko: "위험한 경합에 몸을 던지는 대담성", role_ja: "危険な競り合いにも怯まず飛び込む勇敢さ" },
    EngineAttrInfo { id: 59, curve: None, tier: PrecompTier::Exempt, live: 1, det: 0, roll: 0, core: false, jt1_exempt: false,
        role_tw: "每場比賽維持水準的穩定程度", role_cn: "每场比赛维持水准的稳定程度", role_en: "How reliably a player hits their normal level", role_ko: "매 경기 기복 없이 기량을 유지하는 꾸준함", role_ja: "試合ごとの出来の安定性" },
    EngineAttrInfo { id: 60, curve: None, tier: PrecompTier::Exempt, live: 100, det: 9, roll: 91, core: false, jt1_exempt: true,
        role_tw: "主動壓迫與爭搶的積極態度", role_cn: "主动压迫与争抢的积极态度", role_en: "Intensity and eagerness to engage in duels", role_ko: "적극적으로 압박하고 경합하려는 적극성", role_ja: "積極的にプレス・競り合いへ挑む姿勢" },
    EngineAttrInfo { id: 61, curve: Some(8), tier: PrecompTier::Phys90, live: 60, det: 24, roll: 34, core: false, jt1_exempt: false,
        role_tw: "轉身、變向與撲救時的敏捷度", role_cn: "转身、变向与扑救时的敏捷度", role_en: "Quickness turning, changing direction, and diving", role_ko: "방향 전환과 민첩한 움직임 능력", role_ja: "ターン・切り返し・反応時の身のこなし" },
    EngineAttrInfo { id: 62, curve: None, tier: PrecompTier::Exempt, live: 2, det: 0, roll: 0, core: false, jt1_exempt: false,
        role_tw: "關鍵大賽與硬仗中的臨場發揮", role_cn: "关键大赛与硬仗中的临场发挥", role_en: "Performing under pressure in marquee fixtures", role_ko: "중요한 빅매치에서의 경기력 발휘", role_ja: "大一番での勝負強さ" },
    EngineAttrInfo { id: 63, curve: None, tier: PrecompTier::Exempt, live: 4, det: 3, roll: 0, core: false, jt1_exempt: true,
        role_tw: "比賽與訓練中受傷的機率", role_cn: "比赛与训练中受伤的概率", role_en: "Likelihood of picking up injuries", role_ko: "경기 및 훈련 중 부상 발생 빈도", role_ja: "試合・練習での負傷しやすさ" },
    EngineAttrInfo { id: 64, curve: None, tier: PrecompTier::Exempt, live: 8, det: 0, roll: 0, core: false, jt1_exempt: false,
        role_tw: "適應不熟悉位置的勝任程度", role_cn: "适应不熟悉位置的胜任程度", role_en: "Adapting smoothly to unfamiliar roles", role_ko: "익숙지 않은 포지션 적응 능력", role_ja: "不慣れなポジションへの適応力" },
    EngineAttrInfo { id: 65, curve: None, tier: PrecompTier::Exempt, live: 5, det: 0, roll: 0, core: false, jt1_exempt: true,
        role_tw: "賽後體能恢復速度與狀態維持", role_cn: "赛后体能恢复速度与状态维持", role_en: "Recovery speed and physical longevity between matches", role_ko: "경기 후 체력 회복 속도와 컨디션 유지", role_ja: "試合間の体力回復力とコンディション維持" },
    EngineAttrInfo { id: 66, curve: Some(4), tier: PrecompTier::Mental75, live: 8, det: 0, roll: 0, core: false, jt1_exempt: false,
        role_tw: "落後與逆境中絕不放棄的意志", role_cn: "落后与逆境中绝不放弃的意志", role_en: "Resolve to keep pushing when trailing", role_ko: "불리한 상황에서도 포기하지 않는 승부욕", role_ja: "劣勢でも諦めず戦い抜く意志の強さ" },
    EngineAttrInfo { id: 67, curve: Some(8), tier: PrecompTier::VisCom70, live: 168, det: 21, roll: 142, core: true, jt1_exempt: false,
        role_tw: "高壓逼搶下依然保持冷靜", role_cn: "高压逼抢下依然保持冷静", role_en: "Staying calm and accurate under heavy pressure", role_ko: "강한 압박 속에서도 침착하게 처리하는 능력", role_ja: "激しいプレッシャー下でも落ち着いて捌く力" },
    EngineAttrInfo { id: 68, curve: Some(8), tier: PrecompTier::Mental75, live: 236, det: 8, roll: 228, core: true, jt1_exempt: false,
        role_tw: "整場比賽不分心、不失位", role_cn: "整场比赛不分心、不失位", role_en: "Staying switched on without late-match lapses", role_ko: "경기 내내 집중력을 잃지 않는 능력", role_ja: "試合を通して集中を切らさず対応する力" },
];

#[allow(unused_imports)]
pub use crate::engine_i18n::{
    ENGINE_PAIRINGS, EnginePairing5 as EnginePairing, GLOSSARY, glossary_by_key,
    glossary_short_label, pairings_for, split_glossary_spans,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlossaryTab {
    Conv,
    Read,
    Scene,
}

impl GlossaryTab {
    pub const ALL: [GlossaryTab; 3] = [GlossaryTab::Conv, GlossaryTab::Read, GlossaryTab::Scene];

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            GlossaryTab::Conv => pick(lang, "引擎換算", "引擎换算", "Engine Scaling", "엔진 환산", "エンジン換算"),
            GlossaryTab::Read => pick(lang, "讀取與擲骰", "读取与掷骰", "Reads & Rolls", "판정 및 주사위", "判定と乱数"),
            GlossaryTab::Scene => pick(lang, "比賽場景", "比赛场景", "Match Scenes", "경기 상황", "試合シーン"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum TextSpan {
    Plain(String),
    Tip { key: &'static str, text: String },
}

pub fn attr_category_filter_matches(cat: AttrCategory, id: i32, filter: AttrFilter) -> bool {
    match filter {
        AttrFilter::Core => engine_attr(id).core,
        AttrFilter::All => true,
        AttrFilter::Tech => cat == AttrCategory::Technical,
        AttrFilter::Mental => cat == AttrCategory::Mental,
        AttrFilter::Phys => cat == AttrCategory::Physical,
        AttrFilter::Gk => cat == AttrCategory::Goalkeeping,
        AttrFilter::HiddenFoot => cat == AttrCategory::HiddenFoot,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttrFilter {
    Core,
    All,
    Tech,
    Mental,
    Phys,
    Gk,
    HiddenFoot,
}

impl AttrFilter {
    pub const ALL: [AttrFilter; 7] = [
        AttrFilter::Core,
        AttrFilter::All,
        AttrFilter::Tech,
        AttrFilter::Mental,
        AttrFilter::Phys,
        AttrFilter::Gk,
        AttrFilter::HiddenFoot,
    ];

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            AttrFilter::Core => pick(lang, "核心 20", "核心 20", "Core 20", "핵심 20", "コア 20"),
            AttrFilter::All => pick(lang, "全部 54", "全部 54", "All 54", "전체 54", "全54"),
            AttrFilter::Tech => pick(lang, "技術", "技术", "Tech", "기술", "技術"),
            AttrFilter::Mental => pick(lang, "精神", "精神", "Mental", "정신", "メンタル"),
            AttrFilter::Phys => pick(lang, "身體", "身体", "Phys", "피지컬", "フィジカル"),
            AttrFilter::Gk => pick(lang, "門將", "门将", "GK", "GK", "GK"),
            AttrFilter::HiddenFoot => pick(lang, "隱藏", "隐藏", "Hidden", "히든", "隠し"),
        }
    }

    pub fn list_title(self, lang: Lang) -> &'static str {
        match self {
            AttrFilter::Core => pick(lang, "核心調整屬性", "核心调整属性", "Core Attributes", "핵심 능력치", "コア能力"),
            AttrFilter::All => pick(lang, "全部可調屬性", "全部可调属性", "All Modifiable", "전체 조정 가능", "全調整可能能力"),
            AttrFilter::Tech => pick(lang, "技術類", "技术类", "Technical", "기술", "技術"),
            AttrFilter::Mental => pick(lang, "精神類", "精神类", "Mental", "정신", "メンタル"),
            AttrFilter::Phys => pick(lang, "身體類", "身体类", "Physical", "피지컬", "フィジカル"),
            AttrFilter::Gk => pick(lang, "門將類", "门将类", "Goalkeeping", "골키퍼", "GK"),
            AttrFilter::HiddenFoot => pick(lang, "隱藏與雙腳", "隐藏与双脚", "Hidden & Feet", "히든 및 양발", "隠し・両足"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avoid_floors_match_direct_expansion_with_gui_tiers() {
        let base = LeverConfig::realism();
        let mut count = 0;
        for attr in ENGINE_ATTRS.iter().filter(|a| crate::model::is_role_avoid_slot(a.id)) {
            let id = attr.id;
            let lo = attr.tier.safe_lo();
            let mut direct = base.clone();
            let mut via_vanilla = base.clone();
            direct.set_gap_a(id, 4.0, lo, &base);
            via_vanilla.set_gap_a(id, 1.0, lo, &base);
            via_vanilla.set_gap_a(id, 4.0, lo, &base);
            assert_eq!(via_vanilla, direct, "#{id}");
            assert!(via_vanilla.channel(id).remap.unwrap().lo >= -27, "#{id}");
            count += 1;
        }
        assert_eq!(count, 12);
    }

    #[test]
    fn all_54_engine_attrs_present_and_sums_match() {
        use std::collections::BTreeSet;
        assert_eq!(ENGINE_ATTRS.len(), 54);
        let mut core_ids = BTreeSet::new();
        for (idx, a) in ENGINE_ATTRS.iter().enumerate() {
            assert_eq!(a.id, 15 + idx as i32);
            assert!(a.det + a.roll <= a.live, "id {} sum overflow", a.id);
            assert_eq!(a.det + a.roll + a.other(), a.live);
            if a.core {
                core_ids.insert(a.id);
            }
        }
        assert_eq!(core_ids.len(), 20);
        for lang in Lang::ALL {
            assert!(AttrFilter::Core.label(lang).contains(&core_ids.len().to_string()));
            assert!(AttrFilter::All.label(lang).contains(&ENGINE_ATTRS.len().to_string()));
        }

        // Verify `core` matches the exact union of Realism target channels (20) + mix feeders (all within those 20).
        let realism = LeverConfig::realism();
        let mut realism_ids = BTreeSet::new();
        for (&ch_id, ch) in &realism.channels {
            realism_ids.insert(ch_id);
            for m in &ch.mixes {
                realism_ids.insert(m.src);
            }
        }
        assert_eq!(core_ids, realism_ids);

        // Verified FM 27.2.0 census totals across the 54 modifiable attributes (61 locked positions -> 3,584 total)
        let sum_54: u32 = ENGINE_ATTRS.iter().map(|a| a.live).sum();
        let max_54: u32 = ENGINE_ATTRS.iter().map(|a| a.live).max().unwrap();
        assert_eq!(sum_54, 3_523);
        assert_eq!(max_54, 482);
        assert!((heat_log_max() - (1.0_f64 + 482.0).ln()).abs() < 1e-12);
    }

    #[test]
    fn vanilla_two_stage_curves_match_dll_ground_truth() {
        // Technique #38: Stage-1 0.60x+40, Stage-2 curve[8] -> FM 1 (raw 5)->22, FM 12 (raw 60)->38, FM 20 (raw 100)->50
        // FM 27.2.0 clamps non-foot raw > 100 to 100 before Stage-1/Stage-2, while negative raw remains unclamped.
        assert_eq!(eval_engine(38, 5), 22);
        assert_eq!(eval_engine(38, 60), 38);
        assert_eq!(eval_engine(38, 100), 50);
        assert_eq!(eval_engine(38, -60), 2);
        assert_eq!(eval_engine(38, 127), 50);
        assert_eq!(eval_precomp(38, 127), 100);
        assert_eq!(axis_max(38), 50);

        // Left/Right Foot (#39, #40) bypass FM 27.2.0's <= 100 cap in both getter & cache_updater
        assert_eq!(eval_engine(39, 100), 20);
        assert_eq!(eval_engine(39, 127), 26);
        assert_eq!(axis_max(39), 26);
        assert_eq!(eval_engine(40, 100), 20);
        assert_eq!(eval_engine(40, 127), 26);
        assert_eq!(axis_max(40), 26);

        // Vision #25: Stage-1 0.70x+30, Stage-2 curve[8] -> FM 1->17, FM 12->36, FM 20->50, raw 127->50
        assert_eq!(eval_engine(25, 5), 17);
        assert_eq!(eval_engine(25, 60), 36);
        assert_eq!(eval_engine(25, 100), 50);
        assert_eq!(eval_engine(25, 127), 50);

        // Pace #53: Stage-1 0.90x+10, Stage-2 curve[8] -> FM 1->7, FM 12->32, FM 20->50
        assert_eq!(eval_engine(53, 5), 7);
        assert_eq!(eval_engine(53, 60), 32);
        assert_eq!(eval_engine(53, 100), 50);

        // Stamina #52: curve[1] (no Stage-1) -> FM 1->11, FM 20->30
        assert_eq!(eval_engine(52, 5), 11);
        assert_eq!(eval_engine(52, 100), 30);

        // Jumping Reach #54: default ÷5 -> FM 1->1, FM 20->20, raw 127->20 (capped)
        assert_eq!(eval_engine(54, 5), 1);
        assert_eq!(eval_engine(54, 100), 20);
        assert_eq!(eval_engine(54, 127), 20);

        // EngineTrace::engine_capped flags legacy >100 non-foot rules, never flags feet or 27.2.0 Realism tech slots
        let legacy = LeverConfig::parse("remap 38 2.25 -75.0 -55 127\nremap 39 1.5 -30.0 1 127\n");
        let t38_hi = trace_attr(&legacy, 38, 20);
        assert_eq!(t38_hi.mod_val, 127);
        assert!(t38_hi.engine_capped);
        assert_eq!(t38_hi.m_out, 50);
        let t39_hi = trace_attr(&legacy, 39, 20);
        assert_eq!(t39_hi.mod_val, 120);
        assert!(!t39_hi.engine_capped);
        assert_eq!(t39_hi.m_out, 24);

        let realism = LeverConfig::realism();
        assert!(!trace_attr(&realism, 38, 20).engine_capped);
        assert_eq!(trace_attr(&realism, 38, 20).m_out, 50);
    }

    fn has_cjk(s: &str) -> bool {
        s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
    }

    #[test]
    fn pairings_and_glossary_are_localized_and_hex_free_in_all_5_languages() {
        assert_eq!(ENGINE_PAIRINGS.len(), 17);
        assert_eq!(GLOSSARY.len(), 16);
        for lang in Lang::ALL {
            for p in ENGINE_PAIRINGS {
                let title = p.title.get(lang);
                let tag = p.tag.get(lang);
                let desc = p.desc.get(lang);
                assert!(!title.is_empty() && !title.contains("0x"));
                assert!(!tag.is_empty() && !tag.contains("0x"));
                assert!(!desc.is_empty() && !desc.contains("0x"));
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk(title), "CJK leaked into {:?} pairing {} title: {}", lang, p.id, title);
                    assert!(!has_cjk(tag), "CJK leaked into {:?} pairing {} tag: {}", lang, p.id, tag);
                    assert!(!has_cjk(desc), "CJK leaked into {:?} pairing {} desc: {}", lang, p.id, desc);
                }
                for f in p.formulas.get(lang) {
                    assert!(!f.contains("0x"), "hex leaked in {:?} pairing {}: {}", lang, p.id, f);
                    if matches!(lang, Lang::En | Lang::Ko) {
                        assert!(!has_cjk(f), "CJK leaked into {:?} pairing {} formula: {}", lang, p.id, f);
                    }
                }
                if let Some(wb) = p.weight {
                    let lbl = wb.label.get(lang);
                    assert!(!lbl.is_empty());
                    if matches!(lang, Lang::En | Lang::Ko) {
                        assert!(!has_cjk(lbl), "CJK leaked into {:?} weight label: {}", lang, lbl);
                    }
                    for part in wb.parts {
                        let pl = part.label.get(lang);
                        assert!(!pl.is_empty());
                        if matches!(lang, Lang::En | Lang::Ko) {
                            assert!(!has_cjk(pl), "CJK leaked into {:?} part label: {}", lang, pl);
                        }
                    }
                }
            }
            for g in GLOSSARY {
                for s in [g.title_for(lang), g.short_for(lang), g.tip_for(lang), g.dict_for(lang)] {
                    assert!(!s.is_empty() && !s.contains("0x"));
                    if matches!(lang, Lang::En | Lang::Ko) {
                        assert!(!has_cjk(s), "CJK leaked into {:?} glossary {}: {}", lang, g.key, s);
                    }
                }
            }
            // Verify all 4 shared match scenes in Pairing #1 trigger hover spans in every language
            let p1_scenes = ENGINE_PAIRINGS[0].formulas.get(lang)[3];
            let spans = split_glossary_spans(p1_scenes, lang);
            let tip_count = spans.iter().filter(|sp| matches!(sp, TextSpan::Tip { .. })).count();
            assert_eq!(tip_count, 4, "Expected 4 interactive scene tips in {:?}, got {} in: {}", lang, tip_count, p1_scenes);
        }
    }

    #[test]
    fn match_state_preview_exact_0x184755770_and_flair_cf10_math() {
        // #41 Flair inline CF=10 formula: raw=100 -> v=75 -> eff=38, raw=127 -> v=88 -> eff=44 (+15.8%)
        assert_eq!(eval_engine_in_state(41, 100, MatchStatePreview::fresh()), 38);
        assert_eq!(eval_engine_in_state(41, 127, MatchStatePreview::fresh()), 44);
        let flair_127 = LeverConfig::parse("remap 41 1.675 -40.5 -27 127\n");
        let tf = trace_attr_in_state(&flair_127, 41, 20, MatchStatePreview::fresh());
        assert_eq!(tf.mod_val, 127);
        assert_eq!(tf.v_out, 38);
        assert_eq!(tf.m_out, 44);
        assert!(!tf.engine_capped, "#41 Flair CF=10 is NOT capped at fresh 100");

        // Outfield Technical (#38 Technique): sharp_D=750, fat_D=400, OOP=0
        assert!(is_outfield_oop_exempt(38));
        assert_eq!(temp_mod_for_attr(38, 100, MatchStatePreview::fresh()), 0);
        assert_eq!(temp_mod_for_attr(38, 100, MatchStatePreview::tired_50()), -7);
        assert_eq!(
            temp_mod_for_attr(38, 100, MatchStatePreview::tired_50_oop()),
            -7,
            "Outfield Technical must stay OOP=0"
        );
        let sharp80 = MatchStatePreview {
            condition_pct: 100,
            sharpness_pct: 80,
            oop: OopLevel::Natural,
        };
        assert_eq!(temp_mod_for_attr(38, 100, sharp80), -2);

        // #20 Marking is Mental-gated (-2x OOP), NOT outfield OOP-exempt
        assert!(!is_outfield_oop_exempt(20));
        assert_eq!(oop_multiplier(20), 2);
        assert_eq!(temp_mod_for_attr(20, 100, MatchStatePreview::tired_50()), -17);

        // #33 Decisions & #35 Positioning: fat_D=175 (-17 at 50%), -3x OOP (-57 at Makeshift=19)
        // Soft-floor damping: raw=100 knee=-35, total=-74 -> damped=-54 (46 -> engine 30)
        // raw=127 knee=-41, total=-74 -> damped=-57 (70 -> engine 39)
        for id in [33, 35] {
            assert_eq!(oop_multiplier(id), 3);
            assert_eq!(temp_mod_for_attr(id, 100, MatchStatePreview::tired_50()), -17);
            assert_eq!(temp_mod_for_attr(id, 100, MatchStatePreview::tired_50_oop()), -54);
            assert_eq!(temp_mod_for_attr(id, 127, MatchStatePreview::tired_50_oop()), -57);
            assert_eq!(eval_engine_in_state(id, 100, MatchStatePreview::tired_50_oop()), 30);
            assert_eq!(eval_engine_in_state(id, 127, MatchStatePreview::tired_50_oop()), 39);
        }

        // #44 Work Rate & GK #34/#36: sharp=0, fat=0, -2x OOP (-38 at Makeshift=19)
        // raw=100 knee=-35 -> damped=-36 (64); raw=127 knee=-41 -> damped=-38 (89)
        for id in [34, 36, 44] {
            assert_eq!(oop_multiplier(id), 2);
            assert_eq!(temp_mod_for_attr(id, 100, MatchStatePreview::tired_50()), 0);
            assert_eq!(temp_mod_for_attr(id, 100, MatchStatePreview::tired_50_oop()), -36);
            assert_eq!(temp_mod_for_attr(id, 127, MatchStatePreview::tired_50_oop()), -38);
        }
        assert_eq!(eval_engine_in_state(44, 100, MatchStatePreview::fresh()), 20);
        assert_eq!(eval_engine_in_state(44, 100, MatchStatePreview::tired_50_oop()), 13);
        assert_eq!(eval_engine_in_state(44, 127, MatchStatePreview::tired_50_oop()), 18);

        // Physical: #49/#53 fat_D=150 (-20 at 50%), #51/#54/#57/#61 fat_D=250 (-12 at 50%), OOP=0; #52 Stamina=0
        assert!(is_outfield_oop_exempt(53));
        assert_eq!(temp_mod_for_attr(49, 100, MatchStatePreview::tired_50_oop()), -20);
        assert_eq!(temp_mod_for_attr(53, 100, MatchStatePreview::tired_50_oop()), -20);
        assert_eq!(temp_mod_for_attr(51, 100, MatchStatePreview::tired_50_oop()), -12);
        assert_eq!(temp_mod_for_attr(52, 100, MatchStatePreview::tired_50_oop()), 0);

        // Pre-clamp +20 applies unconditionally ONLY on #30 Kicking (raw=80 reaches fresh cap 100);
        // #60 Aggression has NO primary +20 (raw=80 -> (80+3)/5 = 16, raw=100 -> 20).
        assert_eq!(primary_preclamp_plus20(30), 20);
        assert_eq!(primary_preclamp_plus20(60), 0);
        assert_eq!(primary_preclamp_plus20(44), 0);
        assert_eq!(eval_engine_in_state(30, 80, MatchStatePreview::fresh()), eval_engine(30, 100));
        assert_eq!(eval_engine_in_state(60, 80, MatchStatePreview::fresh()), 16);
        assert_eq!(eval_engine_in_state(60, 100, MatchStatePreview::fresh()), 20);

        // M8: Pipeline Col 2 cell matches exact post-modifier + preclamp +20 + cap input to Stage-1
        assert_eq!(format_pipeline_raw_cell(30, 80, MatchStatePreview::fresh()), "80 (+20) → 100");
        assert_eq!(format_pipeline_raw_cell(30, 60, MatchStatePreview::fresh()), "60 (+20) → 80");
        assert_eq!(format_pipeline_raw_cell(30, 105, MatchStatePreview::tired_50()), "105 (−7 +20) → 100");
        assert_eq!(format_pipeline_raw_cell(30, 100, MatchStatePreview::tired_50()), "100 (−7 +20) → 100");
        assert_eq!(format_pipeline_raw_cell(30, 60, MatchStatePreview::tired_50()), "60 (−7 +20) → 73");
        assert_eq!(format_pipeline_raw_cell(33, 127, MatchStatePreview::tired_50()), "127 (−17) → 100");
        assert_eq!(format_pipeline_raw_cell(33, 100, MatchStatePreview::tired_50()), "100 (−17) → 83");
        assert_eq!(format_pipeline_raw_cell(38, 127, MatchStatePreview::fresh()), "127 → 100");
        assert_eq!(format_pipeline_raw_cell(41, 127, MatchStatePreview::fresh()), "127");

        // M9: feel_effective_raw exempts #41 Flair and feet (#39/#40), keeping engine_effective_raw unchanged
        assert_eq!(feel_effective_raw(41, 110), 110);
        assert_eq!(feel_effective_raw(39, 120), 120);
        assert_eq!(feel_effective_raw(38, 110), 100);
        assert_eq!(engine_effective_raw(41, 110), 100);

        // OopLevel penalty ladder & cycle
        assert_eq!(OopLevel::Natural.penalty(), 0);
        assert_eq!(OopLevel::Accomplished.penalty(), 4);
        assert_eq!(OopLevel::Competent.penalty(), 9);
        assert_eq!(OopLevel::Makeshift.penalty(), 19);
        let s1 = MatchStatePreview::fresh().toggle_or_cycle_oop();
        assert_eq!(s1.oop, OopLevel::Makeshift);
        let s2 = s1.toggle_or_cycle_oop();
        assert_eq!(s2.oop, OopLevel::Competent);
        let s3 = s2.toggle_or_cycle_oop();
        assert_eq!(s3.oop, OopLevel::Accomplished);
        assert_eq!(s3.toggle_or_cycle_oop().oop, OopLevel::Makeshift);

        // Badge labels across all 5 languages
        for lang in Lang::ALL {
            assert!(MatchStatePreview::fresh().badge_label(lang).is_none());
            for st in [
                MatchStatePreview::tired_50(),
                MatchStatePreview::tired_50_oop(),
                s2,
                s3,
            ] {
                let lbl = st.badge_label(lang).expect("non-fresh badge expected");
                assert!(!lbl.is_empty() && !lbl.contains("0x"));
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk(&lbl), "CJK leaked into {:?} badge: {}", lang, lbl);
                }
            }
        }
    }
}
