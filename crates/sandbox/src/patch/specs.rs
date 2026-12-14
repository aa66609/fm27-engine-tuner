//! Verified FM27 `27.2.0+2531741` `sianim` schema constants, hidden clip byte patches,
//! exact 4-space `.0` JSON formatter, and 5-language metadata.

use fm27_tuner_core::Lang;
use serde::{Deserialize, Serialize};

pub const FM27_TARGET_VERSION: &str = "27.2.0+2531741";
pub const EXPECTED_PACK_SHA256: &str =
    "6b8f0f704fb73576c43ed6dbd3154d5ab2de043fcd105c0b3309b90645be52e8";
pub const EXPECTED_PACK_SIZE: u64 = 29_806_868;
pub const ROOT_POS_DIR_FEATURE_NAME: &str = "Root Position Direction";
pub const ROOT_POS_DIR_FEATURE_INDEX: usize = 8;
pub const SCHEMA_FEATURE_COUNT: usize = 16;
pub const VANILLA_FALLBACK_COST_THRESHOLD: f64 = 150.0;
pub const BACKUP_SUBDIR_REL: &str = "BepInEx/plugins/FM27EngineTuner/backups/sianim-vanilla";
pub const SIANIM_REL_DIR: &str = "shared/data/sianim";
pub const SIANIM_REL_DIR_MACOS_APP: &str =
    "fm.app/Contents/PlugIns/game_plugin.bundle/Contents/Resources/shared/data/sianim";
pub const SIANIM_REL_DIR_MACOS_INNER: &str =
    "Contents/PlugIns/game_plugin.bundle/Contents/Resources/shared/data/sianim";

pub const SCHEMA_FEATURE_NAMES: [&str; SCHEMA_FEATURE_COUNT] = [
    "Ball Height", "Ball Incoming Speed", "Ball Incoming Direction", "Ball Outgoing Speed",
    "Ball Outgoing Direction", "Ball Outgoing Elevation", "Ball Outgoing Side Spin", "Root Position Distance",
    "Root Position Direction", "Root Orientation", "Root Incoming Speed", "Root Incoming Direction",
    "Root Incoming Angular Speed", "Root Outgoing Speed", "Root Outgoing Direction", "Root Outgoing Angular Speed",
];

pub const VANILLA_BASIC_WEIGHTS: [f64; SCHEMA_FEATURE_COUNT] = [
    0.03167971968650818, 0.2505749464035034, 0.0525207631289959, 3.891878604888916,
    2.345592260360718, 0.003710787510499358, 0.17078296840190888, 0.3393210470676422,
    2.685210466384888, 0.6831318736076355, 0.2505885660648346, 1.2155892848968506,
    0.2768166661262512, 0.3672220706939697, 1.7570664882659913, 1.6783133745193482,
];

pub const VANILLA_FLAIR_WEIGHTS: [f64; SCHEMA_FEATURE_COUNT] = [
    0.09076937288045883, 0.1564653515815735, 0.1523655205965042, 0.4354863464832306,
    1.545046329498291, 0.006110936868935824, 0.11964081227779389, 0.15993349254131318,
    6.514301776885986, 0.47856324911117556, 0.3131537437438965, 1.6450623273849488,
    1.192123532295227, 0.04111265018582344, 1.6446337699890137, 1.5052299499511719,
];

pub const VANILLA_RARE_WEIGHTS: [f64; SCHEMA_FEATURE_COUNT] = [
    0.09719925373792649, 0.144098162651062, 0.09328889101743698, 0.3901378810405731,
    0.9147803783416748, 0.10314817726612091, 0.07650022208690644, 0.1687437891960144,
    9.806526184082032, 0.30600088834762576, 0.15863217413425446, 1.2259635925292969,
    0.4388277530670166, 0.05952644720673561, 1.4047539234161378, 0.6118723750114441,
];

/// Fixed 5-language text bundle matching [`fm27_tuner_core::Lang`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalizedText {
    pub zh_tw: &'static str,
    pub zh_cn: &'static str,
    pub en: &'static str,
    pub ko: &'static str,
    pub ja: &'static str,
}

impl LocalizedText {
    pub const fn new(
        zh_tw: &'static str, zh_cn: &'static str, en: &'static str, ko: &'static str, ja: &'static str,
    ) -> Self {
        Self { zh_tw, zh_cn, en, ko, ja }
    }

    pub fn get(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::ZhTw => self.zh_tw, Lang::ZhCn => self.zh_cn, Lang::En => self.en,
            Lang::Ko => self.ko, Lang::Ja => self.ja,
        }
    }
}

const fn lt(
    zh_tw: &'static str, zh_cn: &'static str, en: &'static str, ko: &'static str, ja: &'static str,
) -> LocalizedText {
    LocalizedText::new(zh_tw, zh_cn, en, ko, ja)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SchemaTier { Basic, Flair, Rare }

impl SchemaTier {
    pub const ALL: [SchemaTier; 3] = [Self::Basic, Self::Flair, Self::Rare];

    pub const fn key(self) -> &'static str {
        match self { Self::Basic => "basic", Self::Flair => "flair", Self::Rare => "rare" }
    }

    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Basic => "kick_skill_basic.json",
            Self::Flair => "kick_skill_flair.json",
            Self::Rare => "kick_skill_rare.json",
        }
    }

    pub const fn action_id(self) -> u32 {
        match self { Self::Basic => 4, Self::Flair => 5, Self::Rare => 6 }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Basic => lt("基礎花式 (4:KICK_SKILL_BASIC)", "基础花式 (4:KICK_SKILL_BASIC)", "Basic Skill (4:KICK_SKILL_BASIC)", "기본 개인기 (4:KICK_SKILL_BASIC)", "基本スキル (4:KICK_SKILL_BASIC)"),
            Self::Flair => lt("華麗花式 (5:KICK_SKILL_FLAIR)", "华丽花式 (5:KICK_SKILL_FLAIR)", "Flair Skill (5:KICK_SKILL_FLAIR)", "화려한 개인기 (5:KICK_SKILL_FLAIR)", "華麗スキル (5:KICK_SKILL_FLAIR)"),
            Self::Rare => lt("稀有花式 (6:KICK_SKILL_RARE)", "稀有花式 (6:KICK_SKILL_RARE)", "Rare Skill (6:KICK_SKILL_RARE)", "희귀 개인기 (6:KICK_SKILL_RARE)", "レアスキル (6:KICK_SKILL_RARE)"),
        }
        .get(lang)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HiddenClipCategory { SkillRare, PassSkill, TackleLunge }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SkillsLongMode { #[default] ModeB, ModeA }

impl SkillsLongMode {
    pub const fn as_str(self) -> &'static str {
        match self { Self::ModeB => "B", Self::ModeA => "A" }
    }

    pub const fn lead_in_sec(self) -> f64 {
        match self { Self::ModeB => 0.37, Self::ModeA => 5.60 }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::ModeB => lt("Mode B（末觸 6:RARE，leadIn=0.37s，推薦）", "Mode B（末触 6:RARE，leadIn=0.37s，推荐）", "Mode B (final touch 6:RARE, leadIn=0.37s, recommended)", "Mode B (마지막 터치 6:RARE, leadIn=0.37s, 권장)", "Mode B（最終タッチ 6:RARE、leadIn=0.37s、推奨）"),
            Self::ModeA => lt("Mode A（前置 46x7 + 6:RARE，leadIn=5.60s，實戰易被濾除）", "Mode A（前置 46x7 + 6:RARE，leadIn=5.60s，实战易被滤除）", "Mode A (7x 46:LEAD_IN + 6:RARE, leadIn=5.60s, often filtered)", "Mode A (46x7 + 6:RARE, leadIn=5.60s, 실전에서 자주 제외)", "Mode A（46x7 + 6:RARE、leadIn=5.60s、実戦では除外されやすい）"),
        }
        .get(lang)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PassSkillTarget { #[default] KickSkillRare, Kick }

impl PassSkillTarget {
    pub const fn action_id(self) -> u8 {
        match self { Self::KickSkillRare => 6, Self::Kick => 1 }
    }

    pub const fn action_label(self) -> &'static str {
        match self { Self::KickSkillRare => "6:KICK_SKILL_RARE", Self::Kick => "1:KICK" }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::KickSkillRare => lt("6:KICK_SKILL_RARE（限高才華球星）", "6:KICK_SKILL_RARE（限高才华球星）", "6:KICK_SKILL_RARE (high-Flair stars)", "6:KICK_SKILL_RARE (천재성 높은 스타 전용)", "6:KICK_SKILL_RARE（高直観力スター向け）"),
            Self::Kick => lt("1:KICK（一般傳球池）", "1:KICK（一般传球池）", "1:KICK (general pass pool)", "1:KICK (일반 패스 풀)", "1:KICK（通常パス枠）"),
        }
        .get(lang)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BytePatch {
    pub offset: usize,
    pub before: u8,
    pub after: u8,
    pub note: &'static str,
}

const fn bp(offset: usize, before: u8, after: u8, note: &'static str) -> BytePatch {
    BytePatch { offset, before, after, note }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HiddenPatchSpec {
    pub id: u32,
    pub clip_key: &'static str,
    pub name: &'static str,
    pub pack_path: &'static str,
    pub category: HiddenClipCategory,
    pub recommended: bool,
    pub default_target_action_id: u8,
    pub default_target_action_name: &'static str,
    pub record_start: usize,
    pub record_size: usize,
    pub slot88_file_off: usize,
    pub sample_count: u8,
    pub frames: &'static [u16],
    pub default_patches: &'static [BytePatch],
    pub alt_patches: &'static [BytePatch],
    pub labels: LocalizedText,
    pub notes: LocalizedText,
}

impl HiddenPatchSpec {
    pub fn label(&self, lang: Lang) -> &'static str { self.labels.get(lang) }
    pub fn note(&self, lang: Lang) -> &'static str { self.notes.get(lang) }

    pub fn patches_for(&self, long_mode: SkillsLongMode, pass_target: PassSkillTarget) -> &'static [BytePatch] {
        if self.id == 5130 && long_mode == SkillsLongMode::ModeA && !self.alt_patches.is_empty() {
            return self.alt_patches;
        }
        if self.id == 4716 && pass_target == PassSkillTarget::Kick && !self.alt_patches.is_empty() {
            return self.alt_patches;
        }
        self.default_patches
    }

    pub fn target_action_id(&self, pass_target: PassSkillTarget) -> u8 {
        if self.id == 4716 { pass_target.action_id() } else { self.default_target_action_id }
    }

    pub fn target_action_label(&self, pass_target: PassSkillTarget) -> String {
        if self.id == 4716 { pass_target.action_label().to_string() }
        else { format!("{}:{}", self.default_target_action_id, self.default_target_action_name) }
    }
}

const PATCHES_5098: &[BytePatch] = &[bp(0x1932ed4, 0x80, 0x83, "slot[88] ch1[0] bit7@0x1932ed3..0x1932ed4: 0->6 (KICK_SKILL_RARE)")];
const PATCHES_5099: &[BytePatch] = &[bp(0x1934174, 0x00, 0x03, "slot[88] ch1[0] bit7@0x1934173..0x1934174: 0->6 (KICK_SKILL_RARE)")];
const PATCHES_5170: &[BytePatch] = &[bp(0x1986b54, 0x00, 0x06, "slot[88] ch1[0] bit0@0x1986b54: 0->6 (KICK_SKILL_RARE)")];
const PATCHES_5171: &[BytePatch] = &[bp(0x1987ea5, 0x00, 0x06, "slot[88] ch1[0] bit0@0x1987ea5: 0->6 (KICK_SKILL_RARE)")];
const PATCHES_5130_B: &[BytePatch] = &[bp(0x195b507, 0x00, 0x06, "Mode B slot[88] ch1[7] (f351): 0->6 (KICK_SKILL_RARE), leadIn=0.37s")];
const PATCHES_5130_A: &[BytePatch] = &[
    bp(0x195b500, 0x00, 0x2e, "Mode A ch1[0] (f29): 0->46 (LEAD_IN)"),
    bp(0x195b501, 0x00, 0x2e, "Mode A ch1[1] (f96): 0->46 (LEAD_IN)"),
    bp(0x195b502, 0x00, 0x2e, "Mode A ch1[2] (f135): 0->46 (LEAD_IN)"),
    bp(0x195b503, 0x00, 0x2e, "Mode A ch1[3] (f196): 0->46 (LEAD_IN)"),
    bp(0x195b504, 0x00, 0x2e, "Mode A ch1[4] (f223): 0->46 (LEAD_IN)"),
    bp(0x195b505, 0x00, 0x2e, "Mode A ch1[5] (f279): 0->46 (LEAD_IN)"),
    bp(0x195b506, 0x00, 0x2e, "Mode A ch1[6] (f314): 0->46 (LEAD_IN)"),
    bp(0x195b507, 0x00, 0x06, "Mode A ch1[7] (f351): 0->6 (KICK_SKILL_RARE)"),
];
const PATCHES_4716_RARE: &[BytePatch] = &[
    bp(0x17c535d, 0x00, 0x2e, "slot[88] ch1[0] (f35): 0->46 (LEAD_IN)"),
    bp(0x17c535e, 0x00, 0x2e, "slot[88] ch1[1] (f62): 0->46 (LEAD_IN)"),
    bp(0x17c535f, 0x00, 0x2e, "slot[88] ch1[2] (f108): 0->46 (LEAD_IN)"),
    bp(0x17c5360, 0x00, 0x06, "slot[88] ch1[3] (f160): 0->6 (KICK_SKILL_RARE)"),
];
const PATCHES_4716_KICK: &[BytePatch] = &[
    bp(0x17c535d, 0x00, 0x2e, "slot[88] ch1[0] (f35): 0->46 (LEAD_IN)"),
    bp(0x17c535e, 0x00, 0x2e, "slot[88] ch1[1] (f62): 0->46 (LEAD_IN)"),
    bp(0x17c535f, 0x00, 0x2e, "slot[88] ch1[2] (f108): 0->46 (LEAD_IN)"),
    bp(0x17c5360, 0x00, 0x01, "slot[88] ch1[3] (f160): 0->1 (KICK)"),
];
const PATCHES_5253: &[BytePatch] = &[
    bp(0x19d8208, 0x3d, 0xbd, "slot[88] ch1[0] bit6@0x19d8208 low 2 bits: 0->30 (TACKLE_TWO_FOOTED_LUNGE)"),
    bp(0x19d8209, 0x80, 0x87, "slot[88] ch1[0] bit0..5@0x19d8209 high 6 bits: 0->30 (TACKLE_TWO_FOOTED_LUNGE)"),
];

pub const HIDDEN_PATCH_SPECS: &[HiddenPatchSpec] = &[
    HiddenPatchSpec {
        id: 5098, clip_key: "pack:5098", name: "ronaldo_fenomeno_03a", pack_path: "male/actions/skills/move_forward_skill_ronaldo_fenomeno_03a",
        category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6, default_target_action_name: "KICK_SKILL_RARE",
        record_start: 0x1931e34, record_size: 5127, slot88_file_off: 0x1932ecd, sample_count: 1, frames: &[71],
        default_patches: PATCHES_5098, alt_patches: &[],
        labels: lt("外星人羅納爾多鐘擺過人 03a", "外星人罗纳尔多钟摆过人 03a", "Ronaldo Fenomeno Pendulum 03a", "호나우두 페노메노 헛다리 03a", "ロナウド・フェノメノ・シザース 03a"),
        notes: lt("行進間鐘擺假動作，原版封存於 0:NONE；1-byte 修補即入列 RARE 池。", "行进间钟摆假动作，原版封存于 0:NONE；1 字节修补即入列 RARE 池。", "Moving pendulum feint archived at 0:NONE; 1-byte patch enables it in the RARE pool.", "드리블 중 헛다리 페인트로 기본 0:NONE에 봉인됨. 1바이트 패치로 RARE 풀에 편입.", "走行中のシザース系フェイント。標準では0:NONEで封印、1バイト適用でRARE枠へ追加。"),
    },
    HiddenPatchSpec {
        id: 5099, clip_key: "pack:5099", name: "ronaldo_fenomeno_03b", pack_path: "male/actions/skills/move_forward_skill_ronaldo_fenomeno_03b",
        category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6, default_target_action_name: "KICK_SKILL_RARE",
        record_start: 0x193323b, record_size: 4768, slot88_file_off: 0x193416d, sample_count: 1, frames: &[115],
        default_patches: PATCHES_5099, alt_patches: &[],
        labels: lt("外星人羅納爾多鐘擺過人 03b", "外星人罗纳尔多钟摆过人 03b", "Ronaldo Fenomeno Pendulum 03b", "호나우두 페노메노 헛다리 03b", "ロナウド・フェノメノ・シザース 03b"),
        notes: lt("行進間鐘擺變奏過人，原版封存於 0:NONE；1-byte 修補即入列 RARE 池。", "行进间钟摆变奏过人，原版封存于 0:NONE；1 字节修补即入列 RARE 池。", "Pendulum feint variant archived at 0:NONE; 1-byte patch enables it in the RARE pool.", "드리블 중 헛다리 변형 돌파로 기본 0:NONE에 봉인됨. 1바이트 패치로 RARE 풀에 편입.", "走行中のシザース派生フェイント。標準0:NONEから1バイト適用でRARE枠へ追加。"),
    },
    HiddenPatchSpec {
        id: 5170, clip_key: "pack:5170", name: "reverse_stepover_03b", pack_path: "male/actions/skills/stand_forward_skill_reverse_stepover_03b",
        category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6, default_target_action_name: "KICK_SKILL_RARE",
        record_start: 0x1985c39, record_size: 4738, slot88_file_off: 0x1986b4d, sample_count: 1, frames: &[128],
        default_patches: PATCHES_5170, alt_patches: &[],
        labels: lt("站姿反踩單車 03b", "站姿反踩单车 03b", "Standing Reverse Stepover 03b", "스탠딩 리버스 스텝오버 03b", "スタンディング逆シザース 03b"),
        notes: lt("正面對峙反踩單車急變向，位元組對齊 1-byte 修補。", "正面对峙反踩单车急变向，字节对齐 1 字节修补。", "Face-up reverse stepover cut; byte-aligned 1-byte patch into RARE.", "정면 대치 리버스 스텝오버 방향 전환; 바이트 정렬 1바이트 패치.", "正面対峙の逆シザース切り返し。バイト境界揃いの1バイト適用でRARE化。"),
    },
    HiddenPatchSpec {
        id: 5171, clip_key: "pack:5171", name: "reverse_stepover_03c", pack_path: "male/actions/skills/stand_forward_skill_reverse_stepover_03c",
        category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6, default_target_action_name: "KICK_SKILL_RARE",
        record_start: 0x1986ebb, record_size: 4945, slot88_file_off: 0x1987e9e, sample_count: 1, frames: &[142],
        default_patches: PATCHES_5171, alt_patches: &[],
        labels: lt("站姿反踩單車 03c", "站姿反踩单车 03c", "Standing Reverse Stepover 03c", "스탠딩 리버스 스텝오버 03c", "スタンディング逆シザース 03c"),
        notes: lt("實測選中率極高的正面反踩單車變奏，位元組對齊 1-byte 修補。", "实测选中率极高的正面反踩单车变奏，字节对齐 1 字节修补。", "High-selection standing reverse stepover variant; byte-aligned 1-byte patch.", "실측 선택률이 매우 높은 정면 리버스 스텝오버 변형; 바이트 정렬 1바이트 패치.", "選択率が非常に高い正面逆シザース派生。バイト境界揃いの1バイト適用。"),
    },
    HiddenPatchSpec {
        id: 5130, clip_key: "pack:5130", name: "skills_long_HEh", pack_path: "male/actions/skills/skills_long_HEh",
        category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6, default_target_action_name: "KICK_SKILL_RARE",
        record_start: 0x1958fc4, record_size: 10438, slot88_file_off: 0x195b4f1, sample_count: 8, frames: &[29, 96, 135, 196, 223, 279, 314, 351],
        default_patches: PATCHES_5130_B, alt_patches: PATCHES_5130_A,
        labels: lt("連續多觸長花式盤帶 HEh", "连续多触长花式盘带 HEh", "Multi-Touch Long Skill Sequence HEh", "연속 멀티터치 드리블 개인기 HEh", "連続マルチタッチ長尺ドリブル技 HEh"),
        notes: lt("8 觸球長連招：Mode B 僅修補末觸 (leadIn=0.37s) 可穩定命中；Mode A 拉長至 5.60s 實戰易被濾除。", "8 触球长连招：Mode B 仅修补末触 (leadIn=0.37s) 可稳定命中；Mode A 拉长至 5.60s 实战易被滤除。", "8-touch sequence: Mode B patches only the final touch (0.37s lead-in); Mode A stretches lead-in to 5.60s.", "8터치 연속 동작: Mode B는 마지막 터치만 패치(0.37s)해 안정적으로 발동되며, Mode A는 5.60s로 길어져 실전에서 자주 제외됩니다.", "8タッチ連続技。Mode Bは最終タッチのみ変更(0.37秒)で安定、Mode Aは5.60秒となり除外されやすい。"),
    },
    HiddenPatchSpec {
        id: 4716, clip_key: "pack:4716", name: "pass_skill_HEe", pack_path: "male/actions/kick/pass/stand/pass_skill_HEe",
        category: HiddenClipCategory::PassSkill, recommended: false, default_target_action_id: 6, default_target_action_name: "KICK_SKILL_RARE",
        record_start: 0x17c3bd1, record_size: 6914, slot88_file_off: 0x17c5353, sample_count: 4, frames: &[35, 62, 108, 160],
        default_patches: PATCHES_4716_RARE, alt_patches: PATCHES_4716_KICK,
        labels: lt("花式控球直塞傳球 HEe", "花式控球直塞传球 HEe", "Flair Through-Pass HEe", "화려한 컨트롤 스루패스 HEe", "華麗トラップからのスルーパス HEe"),
        notes: lt("4 觸球花式傳球，可指定寫入 6:KICK_SKILL_RARE 或 1:KICK 池。", "4 触球花式传球，可指定写入 6:KICK_SKILL_RARE 或 1:KICK 池。", "4-touch flair pass clip; assignable to 6:KICK_SKILL_RARE or 1:KICK.", "4터치 화려한 패스 동작으로 6:KICK_SKILL_RARE 또는 1:KICK 풀에 배치 가능.", "4タッチの華麗パス動作。6:KICK_SKILL_RAREまたは1:KICK枠へ割り当て可能。"),
    },
    HiddenPatchSpec {
        id: 5253, clip_key: "pack:5253", name: "lunge_scissor_right_stand", pack_path: "male/actions/tackle/stand/lunge_scissor_right_stand",
        category: HiddenClipCategory::TackleLunge, recommended: false, default_target_action_id: 30, default_target_action_name: "TACKLE_TWO_FOOTED_LUNGE",
        record_start: 0x19d700f, record_size: 5473, slot88_file_off: 0x19d8202, sample_count: 1, frames: &[61],
        default_patches: PATCHES_5253, alt_patches: &[],
        labels: lt("雙腳剪刀飛鏟（右側站姿起跳）", "双脚剪刀飞铲（右侧站姿起跳）", "Two-Footed Scissor Lunge Tackle (Right)", "양발 시저스 태클 (우측)", "両足シザース・スライディング（右・スタンディング）"),
        notes: lt("封存的雙腳剪刀飛鏟（防守側），跨位元組修補寫入 30:TACKLE_TWO_FOOTED_LUNGE。", "封存的双脚剪刀飞铲（防守侧），跨字节修补写入 30:TACKLE_TWO_FOOTED_LUNGE。", "Archived defensive two-footed scissor lunge; cross-byte patch to 30:TACKLE_TWO_FOOTED_LUNGE.", "봉인된 수비 양발 시저스 태클. 2바이트 패치로 30:TACKLE_TWO_FOOTED_LUNGE 활성화.", "封印された守備用両足シザースタックル。2バイト跨ぎ適用で30:TACKLE_TWO_FOOTED_LUNGEを有効化。"),
    },
];

pub fn hidden_patch_spec(id: u32) -> Option<&'static HiddenPatchSpec> {
    HIDDEN_PATCH_SPECS.iter().find(|s| s.id == id)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillFeature { pub name: String, pub weight: f64 }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillSchema { pub fallback_cost_threshold: f64, pub features: Vec<SkillFeature> }

pub fn builtin_vanilla_schema(tier: SchemaTier) -> SkillSchema {
    let weights = match tier {
        SchemaTier::Basic => &VANILLA_BASIC_WEIGHTS,
        SchemaTier::Flair => &VANILLA_FLAIR_WEIGHTS,
        SchemaTier::Rare => &VANILLA_RARE_WEIGHTS,
    };
    SkillSchema {
        fallback_cost_threshold: VANILLA_FALLBACK_COST_THRESHOLD,
        features: SCHEMA_FEATURE_NAMES.iter().zip(weights.iter())
            .map(|(&name, &weight)| SkillFeature { name: name.to_string(), weight }).collect(),
    }
}

/// Formats floats matching FM27's native schema JSON style (whole numbers keep `.0`).
pub fn format_json_float(val: f64) -> String {
    if !val.is_finite() { return "0.0".to_string(); }
    let text = format!("{}", if val == 0.0 { 0.0 } else { val });
    if text.contains('.') || text.contains('e') || text.contains('E') { text } else { format!("{text}.0") }
}

/// Serializes a `kick_skill_*.json` schema with FM27's exact 4-space indentation and key order.
pub fn format_fm27_schema_json(schema: &SkillSchema) -> String {
    let mut lines = Vec::with_capacity(6 + schema.features.len() * 4);
    lines.push("{".to_string());
    lines.push(format!("    \"fallback_cost_threshold\": {},", format_json_float(schema.fallback_cost_threshold)));
    lines.push("    \"features\": [".to_string());
    for (idx, feat) in schema.features.iter().enumerate() {
        let comma = if idx + 1 < schema.features.len() { "," } else { "" };
        let name_json = serde_json::to_string(&feat.name).unwrap_or_else(|_| "\"\"".to_string());
        lines.push("        {".to_string());
        lines.push(format!("            \"name\": {name_json},"));
        lines.push(format!("            \"weight\": {}", format_json_float(feat.weight)));
        lines.push(format!("        }}{comma}"));
    }
    lines.push("    ]".to_string());
    lines.push("}".to_string());
    format!("{}\n", lines.join("\n"))
}
