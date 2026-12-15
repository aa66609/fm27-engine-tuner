//! Core public data types for the FM27 `sianim` archive catalog and clip decoder.

use fm27_tuner_core::Lang;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Source archive bank for an indexed `sianim` clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimBankId {
    Pack,
    LocoMale,
    LocoFemale,
    LocoOfficial,
}

impl AnimBankId {
    /// Canonical lowercase identifier matching FM27 bank keys.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pack => "pack",
            Self::LocoMale => "loco_male",
            Self::LocoFemale => "loco_female",
            Self::LocoOfficial => "loco_official",
        }
    }

    /// Parses a canonical bank identifier.
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pack" => Some(Self::Pack),
            "loco_male" => Some(Self::LocoMale),
            "loco_female" => Some(Self::LocoFemale),
            "loco_official" => Some(Self::LocoOfficial),
            _ => None,
        }
    }
}

impl fmt::Display for AnimBankId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Logical category of an indexed `sianim` animation clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimCategoryId {
    Featured,
    Skills,
    SpecialKicks,
    Dribbling,
    Defending,
    Goalkeeper,
    Celebrations,
    Locomotion,
    PassesControl,
    Other,
}

impl AnimCategoryId {
    /// All 10 display categories in UI presentation order.
    pub const ALL: [Self; 10] = [
        Self::Featured,
        Self::Skills,
        Self::SpecialKicks,
        Self::Dribbling,
        Self::Defending,
        Self::Goalkeeper,
        Self::Celebrations,
        Self::Locomotion,
        Self::PassesControl,
        Self::Other,
    ];

    /// Canonical machine key.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Featured => "featured",
            Self::Skills => "skills",
            Self::SpecialKicks => "special_kicks",
            Self::Dribbling => "dribbling",
            Self::Defending => "defending",
            Self::Goalkeeper => "goalkeeper",
            Self::Celebrations => "celebrations",
            Self::Locomotion => "locomotion",
            Self::PassesControl => "passes_control",
            Self::Other => "other",
        }
    }

    /// Localized 5-language display label for category pills.
    pub fn label(self, lang: Lang) -> &'static str {
        let row = match self {
            Self::Featured => ["精選推薦", "精选推荐", "Featured", "추천", "おすすめ"],
            Self::Skills => ["花式過人", "花式过人", "Skills", "개인기", "スキル"],
            Self::SpecialKicks => ["特技射傳", "特技射传", "Special Kicks", "특수 킥", "特殊キック"],
            Self::Dribbling => ["盤帶變向", "盘带变向", "Dribbling", "드리블", "ドリブル"],
            Self::Defending => ["防守鏟球", "防守铲球", "Defending", "수비 태클", "守備・タックル"],
            Self::Goalkeeper => ["門將撲救", "门将扑救", "Goalkeeper", "골키퍼", "GKセーブ"],
            Self::Celebrations => ["進球慶祝", "进球庆祝", "Celebrations", "세리머니", "セレブレーション"],
            Self::Locomotion => ["跑動步態", "跑动步态", "Locomotion", "이동 모션", "走行モーション"],
            Self::PassesControl => ["傳控頭球", "传控头球", "Pass & Header", "패스·헤더", "パス・ヘディング"],
            Self::Other => ["裁判/過場", "裁判/过场", "Official & Misc", "심판·기타", "審判・その他"],
        };
        pick_lang(lang, row)
    }
}

/// Visual and mechanical tier badge for a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AnimTier {
    Rare,
    Flair,
    Basic,
    Hidden,
    Rabona,
    Overhead,
    Gk,
    Defend,
    Celebrate,
    Loco,
    Standard,
}

impl AnimTier {
    /// Canonical uppercase tier code.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rare => "RARE",
            Self::Flair => "FLAIR",
            Self::Basic => "BASIC",
            Self::Hidden => "HIDDEN",
            Self::Rabona => "RABONA",
            Self::Overhead => "OVERHEAD",
            Self::Gk => "GK",
            Self::Defend => "DEFEND",
            Self::Celebrate => "CELEBRATE",
            Self::Loco => "LOCO",
            Self::Standard => "STANDARD",
        }
    }

    /// Short localized tier label for library badges.
    pub fn label(self, lang: Lang) -> &'static str {
        let row = match self {
            Self::Rare => ["RARE 罕見花式", "RARE 罕见花式", "RARE Skill", "RARE 희귀", "RARE レア技"],
            Self::Flair => ["FLAIR 華麗花式", "FLAIR 华丽花式", "FLAIR Skill", "FLAIR 화려", "FLAIR 華麗技"],
            Self::Basic => ["BASIC 基礎花式", "BASIC 基础花式", "BASIC Skill", "BASIC 기본", "BASIC 基本技"],
            Self::Hidden => ["隱藏封存", "隐藏封存", "Hidden", "봉인됨", "隠し封印"],
            Self::Rabona => ["RABONA 插花腳", "RABONA 插花脚", "RABONA", "라보나", "ラボーナ"],
            Self::Overhead => ["OVERHEAD 倒鉤", "OVERHEAD 倒钩", "OVERHEAD", "오버헤드", "オーバーヘッド"],
            Self::Gk => ["門將撲救", "门将扑救", "Goalkeeper", "골키퍼", "GK"],
            Self::Defend => ["防守對抗", "防守对抗", "Defending", "수비", "守備"],
            Self::Celebrate => ["進球慶祝", "进球庆祝", "Celebration", "세리머니", "セレブレーション"],
            Self::Loco => ["跑動步態", "跑动步态", "Locomotion", "이동", "走行"],
            Self::Standard => ["標準", "标准", "Standard", "표준", "標準"],
        };
        pick_lang(lang, row)
    }
}

fn pick_lang(lang: Lang, row: [&'static str; 5]) -> &'static str {
    match lang {
        Lang::ZhTw => row[0],
        Lang::ZhCn => row[1],
        Lang::En => row[2],
        Lang::Ko => row[3],
        Lang::Ja => row[4],
    }
}

/// Rig / gender tag for an indexed animation clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimGender {
    Male,
    Female,
    Official,
}

impl AnimGender {
    /// Canonical lowercase name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Male => "male",
            Self::Female => "female",
            Self::Official => "official",
        }
    }

    /// True when the clip belongs to the female rig or catalog filter.
    pub fn is_female(self) -> bool {
        matches!(self, Self::Female)
    }
}

/// Incoming and outgoing ball kinematics decoded from `slot[91]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct BallKinematics {
    pub in_speed: f64,
    pub in_dir_deg: f64,
    pub in_elev_deg: f64,
    pub in_side_spin: f64,
    pub out_speed: f64,
    pub out_dir_deg: f64,
    pub out_elev_deg: f64,
    pub out_side_spin: f64,
}

impl BallKinematics {
    /// Returns true when incoming and outgoing velocities are all identically zero.
    pub fn is_zero(&self) -> bool {
        self.in_speed == 0.0
            && self.in_dir_deg == 0.0
            && self.in_elev_deg == 0.0
            && self.out_speed == 0.0
            && self.out_dir_deg == 0.0
            && self.out_elev_deg == 0.0
    }
}

/// Single `slot[88]` contact or action event decoded for a clip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimContactEvent {
    pub frame: u32,
    pub action_id: u32,
    pub action_name: String,
    pub node_hash: u32,
    pub node_name: String,
}

/// Decoded Cubic Hermite spline track for a single `sianim` slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodedTrack {
    pub slot: usize,
    pub dim: usize,
    pub times: Vec<i32>,
    pub values: Vec<f64>,
    pub tangents: Vec<f64>,
}

/// Indexed metadata record for one clip or locomotion window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimClipMeta {
    pub key: String,
    pub id: usize,
    pub bank: AnimBankId,
    pub path: String,
    pub name: String,
    pub label_zh_tw: String,
    pub label_zh_cn: String,
    pub label_en: String,
    pub label_ko: String,
    pub label_ja: String,
    pub category: AnimCategoryId,
    pub sub_category: String,
    pub gender: AnimGender,
    pub rig_gender: AnimGender,
    pub frames: u32,
    pub start_frame: u32,
    pub end_frame: u32,
    pub duration_sec: f64,
    pub action_ids: Vec<u32>,
    pub action_names: Vec<String>,
    pub tier: AnimTier,
    pub tier_label: String,
    pub is_hidden: bool,
    #[serde(default)]
    pub is_unlockable_hidden: bool,
    pub is_featured: bool,
    pub contact_frames: Vec<u32>,
    pub contact_nodes: Vec<String>,
    pub ball_speed_out: f64,
    pub ball_elev_out: f64,
    pub ppm_hint: String,
    pub ppm_hint_zh_cn: String,
    pub ppm_hint_en: String,
    pub ppm_hint_ko: String,
    pub ppm_hint_ja: String,
    pub search_fold: String,
}

impl AnimClipMeta {
    /// Returns the localized display name of this clip in the requested language.
    pub fn label(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhTw => &self.label_zh_tw,
            Lang::ZhCn => &self.label_zh_cn,
            Lang::En => &self.label_en,
            Lang::Ko => &self.label_ko,
            Lang::Ja => &self.label_ja,
        }
    }

    /// Returns the localized trigger / trait hint of this clip in the requested language.
    pub fn ppm_hint_for(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhTw => &self.ppm_hint,
            Lang::ZhCn => &self.ppm_hint_zh_cn,
            Lang::En => &self.ppm_hint_en,
            Lang::Ko => &self.ppm_hint_ko,
            Lang::Ja => &self.ppm_hint_ja,
        }
    }
}

/// Full decoded spline tracks, contacts, and ball kinematics for playback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimClipData {
    pub key: String,
    pub id: usize,
    pub bank: AnimBankId,
    pub name: String,
    pub path: String,
    pub gender: AnimGender,
    pub rig_gender: AnimGender,
    pub total_frames: u32,
    pub start_frame: u32,
    pub end_frame: u32,
    pub fps: u32,
    pub tracks: BTreeMap<usize, DecodedTrack>,
    pub contacts: Vec<AnimContactEvent>,
    pub ball: BallKinematics,
}

impl AnimClipData {
    /// Iterates only genuine ball-contact events matching `catalog_index` and the pose solver.
    pub fn genuine_contacts(&self) -> impl Iterator<Item = &AnimContactEvent> {
        let zero = self.ball.is_zero();
        self.contacts.iter().filter(move |c| {
            super::is_genuine_ball_contact(c.action_id, c.node_hash, &c.node_name, &self.path, zero)
        })
    }
}

/// Count summary for one category in an [`AnimCatalog`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimCategorySummary {
    pub id: AnimCategoryId,
    pub count: usize,
    pub hidden_count: usize,
}

/// Filter parameters for [`super::AnimCatalog::search_and_filter`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnimSearchFilter {
    pub query: String,
    pub category: Option<AnimCategoryId>,
    pub gender: Option<AnimGender>,
    pub hidden_only: bool,
    pub bank: Option<AnimBankId>,
}

/// Outcome diagnostic for [`super::AnimCatalog::load_from_sianim_dir`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CatalogLoadStatus {
    Loaded,
    MissingDir,
    MissingPackCat,
}
