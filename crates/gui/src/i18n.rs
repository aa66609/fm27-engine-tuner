use crate::engine::eval_flair_inline_cf10;
use crate::model::{
    AttrCategory, BuiltinPreset, Cap127Tier, ENGINE_MAX_RAW, MatchScope, OptionCOptimizeReport,
    PlainDiff, PlainDiffKind, RemapRule, cap127_tier, has_inlined_no_stage1_gea,
    has_preclamp_plus20, is_born_leader_window, is_foot_attr, is_pcg32_negative_hazard,
    is_role_avoid_slot, is_role_weighted_slot, tier1b_ai_tactical_reads,
    tier1b_kick_velocity_bypass,
};
use crate::packager::HookFeature;
use crate::tokens::fmt_minus_int;
use fm27_tuner_core::vocab;
pub use fm27_tuner_core::{Lang, attr_name};

/// Compiler-checked 5-language inline selector.
#[inline]
pub fn pick(
    lang: Lang,
    zh_tw: &'static str,
    zh_cn: &'static str,
    en: &'static str,
    ko: &'static str,
    ja: &'static str,
) -> &'static str {
    match lang {
        Lang::ZhTw => zh_tw,
        Lang::ZhCn => zh_cn,
        Lang::En => en,
        Lang::Ko => ko,
        Lang::Ja => ja,
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct ScenarioInfo {
    pub title_zh_tw: &'static str,
    pub title_zh_cn: &'static str,
    pub title_en: &'static str,
    pub title_ko: &'static str,
    pub title_ja: &'static str,
    pub attrs: &'static [i32],
}

#[allow(dead_code)]
impl ScenarioInfo {
    pub fn title(&self, lang: Lang) -> &'static str {
        pick(
            lang,
            self.title_zh_tw,
            self.title_zh_cn,
            self.title_en,
            self.title_ko,
            self.title_ja,
        )
    }
}

#[allow(dead_code)]
pub const SCENARIOS: &[ScenarioInfo] = &[
    ScenarioInfo {
        title_zh_tw: "速度型球員太無解",
        title_zh_cn: "速度型球员太无解",
        title_en: "Fast players feel unstoppable",
        title_ko: "스피드형 선수가 너무 압도적일 때",
        title_ja: "スピード特化が強すぎるとき",
        attrs: &[53, 49],
    },
    ScenarioInfo {
        title_zh_tw: "傳球與組織沒存在感",
        title_zh_cn: "传球与组织缺乏存在感",
        title_en: "Passing & playmaking feel flat",
        title_ko: "패스와 플레이메이킹 존재감이 약할 때",
        title_ja: "パス・チャンスメイクの存在感が薄いとき",
        attrs: &[25, 22, 38],
    },
    ScenarioInfo {
        title_zh_tw: "後衛只靠跑、不看站位盯人",
        title_zh_cn: "后卫只靠跑、不看站位盯人",
        title_en: "Defenders ignore position & marking",
        title_ko: "수비수가 수비 위치 선정·일대일 마크보다 발만 믿을 때",
        title_ja: "DFがポジショニングやマーキングを軽視するとき",
        attrs: &[32, 68, 20, 35],
    },
    ScenarioInfo {
        title_zh_tw: "射門與盤帶拉不開球星差距",
        title_zh_cn: "射门与盘带拉不开球星差距",
        title_en: "Stars don't stand out on the ball",
        title_ko: "슈팅·드리블에서 스타 격차가 안 날 때",
        title_ja: "決定力やドリブルでスターとの差が出ないとき",
        attrs: &[17, 16, 67],
    },
];

pub fn category_name(cat: AttrCategory, lang: Lang) -> &'static str {
    match cat {
        AttrCategory::Technical => pick(lang, "技術", "技术", "Technical", "기술", "テクニカル"),
        AttrCategory::Mental => pick(lang, "精神", "精神", "Mental", "정신", "メンタル"),
        AttrCategory::Physical => pick(lang, "身體", "身体", "Physical", "신체", "フィジカル"),
        AttrCategory::Goalkeeping => pick(lang, "門將", "门将", "Goalkeeping", "골키퍼", "GK"),
        AttrCategory::HiddenFoot => pick(lang, "隱藏/腳", "隐藏/脚", "Hidden / Foot", "히든/발", "隠し/足"),
        AttrCategory::Custom => pick(lang, "自訂", "自定义", "Custom", "사용자 지정", "カスタム"),
    }
}

pub fn preset_label(p: BuiltinPreset, lang: Lang) -> &'static str {
    match p {
        BuiltinPreset::Balanced => {
            pick(lang, "均衡實戰", "均衡实战", "Balanced", "밸런스", "バランス")
        }
        BuiltinPreset::Gentle50 => {
            pick(lang, "溫和 50%", "温和 50%", "Gentle 50%", "완화 50%", "控えめ 50%")
        }
        BuiltinPreset::VanillaPace => {
            pick(lang, "還原雙速", "还原双速", "Vanilla pace", "스피드 원복", "走力バニラ")
        }
        BuiltinPreset::VanillaOff => {
            pick(lang, "原版關閉", "原版关闭", "Mod off", "모드 끄기", "Mod オフ")
        }
    }
}

pub fn preset_desc(p: BuiltinPreset, lang: Lang) -> &'static str {
    match p {
        BuiltinPreset::Balanced => pick(
            lang,
            "針對 FM 27.2.0 引擎上限 100 校準的原創均衡方案，抵銷預壓縮且高段不平頂，讓技術與精神重新成為主角。",
            "针对 FM 27.2.0 引擎上限 100 校准的原创均衡方案，抵消预压缩且高段不平顶，让技术与精神重新成为主角。",
            "Balanced tuning calibrated for FM 27.2.0's 100 engine cap, undoing Stage-1 compression cleanly without flat-topping elite ratings.",
            "FM 27.2.0의 원값 100 상한에 맞춰 조정된 기본 밸런스 프리셋입니다. 고평가 평탄화 없이 기술·정신 능력치를 되살립니다.",
            "FM 27.2.0 の内部値 100 上限に合わせて調整された標準バランス設定です。高評価の頭打ちを防ぎつつ技術・メンタルを活かします。",
        ),
        BuiltinPreset::Gentle50 => pick(
            lang,
            "所有差距只放大一半，比賽手感更接近原版。",
            "所有差距只放大一半，比赛手感更接近原版。",
            "Half as strong as Balanced, keeping match feel closer to vanilla.",
            "밸런스 대비 격차 배율을 절반으로 낮춰 바닐라에 더 가까운 손맛을 유지합니다.",
            "バランスの半分の効き目に抑え、バニラに近い落ち着いた試合感にします。",
        ),
        BuiltinPreset::VanillaPace => pick(
            lang,
            "只強化技術與精神，速度與爆發力完全維持原版。",
            "只强化技术与精神，速度与爆发力完全维持原版。",
            "Boosts technical and mental only. Pace and Acceleration stay vanilla.",
            "기술과 정신만 강화하고, 주력과 가속도는 순정 바닐라로 유지합니다.",
            "テクニカルとメンタルのみ強化し、スピードと加速力はバニラのまま維持します。",
        ),
        BuiltinPreset::VanillaOff => pick(
            lang,
            "清空 levers.cfg，比賽引擎完全恢復原版 FM27。",
            "清空 levers.cfg，比赛引擎完全恢复原版 FM27。",
            "Clears levers.cfg so the match engine runs pure vanilla FM27.",
            "levers.cfg를 비워 경기 엔진이 완전한 순정 FM27로 동작합니다.",
            "levers.cfg を空にし、試合エンジンを完全にバニラ FM27 に戻します。",
        ),
    }
}

#[allow(dead_code)]
pub fn tier_labels(lang: Lang) -> [(f64, &'static str); 4] {
    [
        (8.0, pick(lang, "弱項球員 8 分", "弱项球员 8 分", "Weak 8", "약점 선수 8", "苦手選手 8")),
        (12.0, pick(lang, "一般球員 12 分", "普通球员 12 分", "Average 12", "평균 선수 12", "標準選手 12")),
        (18.0, pick(lang, "頂級球星 18 分", "顶级球星 18 分", "Elite 18", "최정상급 18", "トップ選手 18")),
        (20.0, pick(lang, "世界級 20 分", "世界级 20 分", "World Class 20", "월드클래스 20", "世界クラス 20")),
    ]
}

#[allow(dead_code)]
pub fn curve_legend(lang: Lang) -> (&'static str, &'static str, &'static str) {
    match lang {
        Lang::ZhTw => ("━ 目前設定", "━ 均衡預設", "┄ 原版 FM27"),
        Lang::ZhCn => ("━ 当前设置", "━ 均衡预设", "┄ 原版 FM27"),
        Lang::En => ("━ Current", "━ Balanced", "┄ Vanilla FM27"),
        Lang::Ko => ("━ 현재 설정", "━ 밸런스 기본", "┄ 바닐라 FM27"),
        Lang::Ja => ("━ 現在の設定", "━ バランス標準", "┄ バニラ FM27"),
    }
}

#[allow(dead_code)]
pub fn curve_hover_readout(lang: Lang, fm_in: f64, fm_out: f64, delta_str: &str) -> String {
    match lang {
        Lang::ZhTw => format!("原版 {fm_in:.1} → 場上 {fm_out:.1} ({delta_str})"),
        Lang::ZhCn => format!("原版 {fm_in:.1} → 场上 {fm_out:.1} ({delta_str})"),
        Lang::En => format!("FM {fm_in:.1} → Feel {fm_out:.1} ({delta_str})"),
        Lang::Ko => format!("순정 {fm_in:.1} → 체감 {fm_out:.1} ({delta_str})"),
        Lang::Ja => format!("バニラ {fm_in:.1} → 体感 {fm_out:.1} ({delta_str})"),
    }
}

/// Returns `(headline, plain_description)` for each FM27 attribute across all 5 languages.
/// Proofread for natural football vocabulary and authentic FM terminology.
#[allow(dead_code)]
pub fn attr_copy(id: i32, lang: Lang) -> (&'static str, &'static str) {
    match id {
        // Anticipation
        32 => (
            pick(
                lang,
                "防守好手靠讀懂比賽，不只靠速度追人",
                "防守好手靠读懂比赛，不只靠速度追人",
                "Great defenders read the game instead of chasing it",
                "좋은 수비수는 발보다 경기 흐름을 먼저 읽습니다",
                "優れたDFは足ではなく試合の流れを先に読みます",
            ),
            pick(
                lang,
                "決定球員多快讀懂比賽走勢。模組讓盯人、防守站位與搶斷一起幫助預判，防守好手不再只靠速度追人。",
                "决定球员多快读懂比赛走势。本 Mod 让盯人、防守站位与抢断共同辅助预判，防守好手不再只靠速度追人。",
                "Controls how quickly a player reads play. Marking, Positioning and Tackling now feed it, so defenders win on brains.",
                "경기 흐름을 얼마나 빨리 읽는지 결정합니다. 일대일 마크·수비 위치 선정·태클이 예측력을 보조해 지능형 수비수가 빛을 발합니다.",
                "展開を読む速さを左右します。マーキング・ポジショニング・タックルが予測力を補い、スピード頼みでない知的な守備が活きます。",
            ),
        ),
        // Vision
        25 => (
            pick(
                lang,
                "讓組織核心真正送出撕裂防線的傳球",
                "让组织核心真正送出撕裂防线的传球",
                "Playmakers finally thread passes that split a defense",
                "플레이메이커가 수비 라인을 가르는 킬패스를 찔러 넣습니다",
                "司令塔が守備網を切り裂くスルーパスを通せるようになります",
            ),
            pick(
                lang,
                "原版引擎對傳球重視不足；模組將傳球與技術匯入視野通道並拉開差距，讓組織核心能真正送出撕裂防線的直塞球。",
                "原版引擎对传球重视不足；本 Mod 将传球与技术汇入视野通道并拉开差距，让组织核心真正送出撕裂防线的直塞球。",
                "Vanilla undervalues passing. Passing and Technique now feed Vision with a wider gap, so true playmakers find the killer ball.",
                "순정 엔진은 패스 비중이 낮습니다. 패스와 개인기를 시야 채널에 통합하고 격차를 넓혀 진짜 플레이메이커가 결정적 스루패스를 만듭니다.",
                "バニラではパスの影響が控えめです。パスとテクニックを視野に統合して差を広げ、本物の司令塔が決定的なスルーパスを出せます。",
            ),
        ),
        // Dribbling
        16 => (
            pick(
                lang,
                "細膩型球員過人更有威脅",
                "细腻型球员过人更有威胁",
                "Skillful dribblers become a genuine threat",
                "발기술이 뛰어난 드리블러가 진짜 위협이 됩니다",
                "足元の巧いドリブラーが確かな脅威になります",
            ),
            pick(
                lang,
                "融入技術、平衡與才華，讓腳下細膩的球員過人更有威脅，不再被體能型邊鋒完全取代。",
                "融入技术、平衡与才华，让脚下细腻的球员过人更有威胁，不再被体能型边锋完全取代。",
                "Technique, Balance and Flair now power Dribbling, so skillful players beat their man instead of losing out to athletic wingers.",
                "개인기·균형 감각·천재성이 드리블을 뒷받침해, 피지컬형 윙어에게 밀리지 않고 기술로 수비를 제칩니다.",
                "テクニック・バランス・直観力がドリブルを支え、身体能力重視のウィンガーに埋もれず技術で相手を剥がせます。",
            ),
        ),
        // Finishing
        17 => (
            pick(
                lang,
                "頂級射手門前更穩定",
                "顶级射手门前更稳定",
                "Elite strikers finish more reliably",
                "특급 골잡이의 문전 마무리가 훨씬 안정됩니다",
                "一流ストライカーの決定力が際立ちます",
            ),
            pick(
                lang,
                "結合鎮定放大門前終結差距，頂級射手把握機會更穩定，低射門球員更容易浪費單刀。",
                "结合镇定放大门前终结差距，顶级射手把握机会更稳定，低射门球员更容易浪费单刀。",
                "Composure widens the finishing gap. Top strikers convert more chances, while poor finishers waste more one-on-ones.",
                "침착성과 결합해 결정력 격차를 넓힙니다. 일류 공격수는 찬스를 깔끔히 마무리하고, 결정력이 낮은 선수는 1대1 기회를 더 자주 놓칩니다.",
                "冷静さと合わせてゴール前の差を広げます。一流FWは確実に決め切り、決定力の低い選手は1対1を逃しやすくなります。",
            ),
        ),
        // Pace
        53 => (
            pick(
                lang,
                "速度仍是武器，但不再碾壓一切",
                "速度仍是武器，但不再碾压一切",
                "Pace is still a weapon, but no longer decides everything",
                "주력은 여전히 무기지만 모든 걸 압도하지는 않습니다",
                "スピードは武器のまま、すべてを支配しなくなります",
            ),
            pick(
                lang,
                "稍微收斂速度帶來的壓倒性優勢。高速前鋒依然吃香，但不再能單靠速度碾壓高球商後衛。",
                "稍微收敛速度带来的压倒性优势。高速前锋依然吃香，但不再能单靠速度碾压高球商后卫。",
                "Tones down the raw dominance of speed. Quick forwards still have the edge, but cannot simply outrun clever defenders.",
                "주력의 과도한 지배력을 살짝 완화합니다. 빠른 공격수는 여전히 강점이 있지만, 영리한 수비수를 발만으로 찍어 누르진 못합니다.",
                "スピード偏重をほどよく抑えます。快足FWは依然強力ですが、読みの良いDFを走力だけでねじ伏せにくくなります。",
            ),
        ),
        // Acceleration
        49 => (
            pick(
                lang,
                "起步爆發仍是優勢，但不再碾壓一切",
                "起步爆发仍是优势，但不再碾压一切",
                "Quick acceleration still helps without dominating alone",
                "가속도는 여전히 강점이지만 모든 걸 압도하지는 않습니다",
                "加速力は武器のまま、単体での支配力を抑えます",
            ),
            pick(
                lang,
                "適度收斂純爆發力的統治力，讓高球商與細膩型球員有足夠空間反制。",
                "适度收敛纯爆发力的统治力，让高球商与细腻型球员有足够空间反制。",
                "Moderates raw Acceleration dominance so technically and tactically gifted players can compete.",
                "순수 가속도의 편중을 적절히 완화해 기술·지능형 선수들이 대등하게 경쟁할 수 있습니다.",
                "純粋な加速力偏重をほどよく抑え、技術や戦術眼に優れた選手が対抗できるようにします。",
            ),
        ),
        // Concentration
        68 => (
            pick(
                lang,
                "穩健後衛全場更少失位漏人",
                "稳健后卫全场更少失位漏人",
                "Steady defenders switch off less often",
                "안정적인 수비수가 경기 내내 덜 흔들립니다",
                "堅実なDFが試合を通して集中を切らしにくくなります",
            ),
            pick(
                lang,
                "結合防守站位、盯人與決斷，讓防守穩健的後衛全場更少失位漏人。",
                "结合防守站位、盯人与决断，让防守稳健的后卫全场更少失位漏人。",
                "Blends in Positioning, Marking and Decisions, so dependable defenders lose their runner less often across the full match.",
                "수비 위치 선정·일대일 마크·판단력을 함께 반영해, 믿음직한 수비수가 90분 내내 마크를 놓치는 실수를 줄입니다.",
                "ポジショニング・マーキング・判断力を反映し、堅実なDFが試合終盤まで相手を見失いにくくなります。",
            ),
        ),
        // Jumping Reach
        54 => (
            pick(
                lang,
                "爭頂不只看彈跳，頭球技術也算數",
                "争顶不只看弹跳，头球技术也算数",
                "Aerial duels reward heading, not just leaping",
                "공중볼 경합에 점프뿐 아니라 헤더 기술도 반영됩니다",
                "空中戦は高さだけでなくヘディング技術も活きます",
            ),
            pick(
                lang,
                "融入頭球與勇敢，讓爭頂不只看身高彈跳，頭球技術好的球員也能贏下高空球。",
                "融入头球与勇敢，让争顶不只看身高弹跳，头球技术好的球员也能赢下高空球。",
                "Blends in Heading and Bravery, so winning in the air is about more than spring, and good headers win more duels.",
                "헤더와 대담성을 함께 반영해, 단순히 키와 점프만이 아니라 헤더 기술과 투지가 좋은 선수도 공중볼을 따냅니다.",
                "ヘディングと度胸を反映し、ジャンプ力だけでなくヘディングの上手い選手も空中戦を制します。",
            ),
        ),
        // Composure
        67 => (
            pick(
                lang,
                "壓力下的冷靜真正值錢",
                "压力下的冷静真正值钱",
                "Staying calm under pressure finally pays",
                "압박 속 침착성이 확실한 가치로 돌아옵니다",
                "プレッシャー下の冷静さが確かな差を生みます",
            ),
            pick(
                lang,
                "壓力下保持冷靜的差距更明顯，同時輔助射門（15%）與停球（10%）通道。",
                "压力下保持冷静的差距更明显，同时辅助射门（15%）与停球（10%）通道。",
                "Widens the gap in calmness under pressure while feeding Finishing (15%) and First Touch (10%).",
                "압박 상황에서 침착함을 유지하는 능력의 차이를 키우며, 골 결정력(15%)과 퍼스트 터치(10%)를 보조합니다.",
                "重圧下で落ち着いてプレーできる差を大きく広げ、決定力（15%）とファーストタッチ（10%）も補助します。",
            ),
        ),
        // Teamwork
        43 => (
            pick(
                lang,
                "懂配合的球員戰術執行更穩",
                "懂配合的球员战术执行更稳",
                "Team players carry out tactics more consistently",
                "이타적인 선수들이 전술을 더 안정적으로 수행합니다",
                "連携意識の高い選手ほど戦術を安定して遂行します",
            ),
            pick(
                lang,
                "融入工作投入與防守站位，讓懂得配合的球員執行戰術更穩定。此屬性預設不放大差距。",
                "融入工作投入与防守站位，让懂得配合的球员执行战术更稳定。此属性默认不放大差距。",
                "Blends in Work Rate and Positioning so cooperative players follow the plan more consistently. Gap stays vanilla by default.",
                "활동량과 수비 위치 선정을 반영해 팀플레이가 좋은 선수가 전술을 꾸준히 따릅니다. 기본 설정에서는 격차를 키우지 않습니다.",
                "運動量とポジショニングを取り入れ、戦術遂行の安定感を高めます。初期設定では格差倍率はバニラ同等です。",
            ),
        ),
        // Stamina
        52 => (
            pick(
                lang,
                "肯跑的球員撐得更久",
                "肯跑的球员撑得更久",
                "Hard runners last longer",
                "성실히 뛰는 선수가 경기 끝까지 더 잘 버팁니다",
                "運動量の豊富な選手が終盤まで粘り強く走れます",
            ),
            pick(
                lang,
                "融入工作投入，肯跑的球員體能表現更接近高耐力球員。此屬性預設不放大差距。",
                "融入工作投入，肯跑的球员体能表现更接近高耐力球员。此属性默认不放大差距。",
                "Blends in Work Rate, so relentless runners hold up closer to high-stamina players. Gap stays vanilla by default.",
                "활동량을 반영해 꾸준히 헌신하는 선수가 후반까지 체력을 더 잘 유지합니다. 기본 설정에서는 격차를 키우지 않습니다.",
                "運動量を反映し、献身的に走る選手が終盤までスタミナを保ちやすくなります。初期設定では格差倍率はバニラ同等です。",
            ),
        ),
        // Crossing
        15 => (
            pick(
                lang,
                "邊路傳中品質差距更明顯",
                "边路传中质量差距更明显",
                "Quality delivery from wide stands out",
                "측면 크로스의 질적 차이가 뚜렷해집니다",
                "サイドからのクロスの質に明確な差が出ます",
            ),
            pick(
                lang,
                "傳中準度的強弱差距被拉開，邊路好手送出的球更有品質，技術也會小幅幫忙。",
                "传中准度的强弱差距被拉开，边路好手送出的球更有质量，技术也会小幅辅助。",
                "Widens the gap in crossing accuracy so the best wide players deliver better balls, with a small boost from Technique.",
                "크로스 정확도의 상하 격차를 넓혀 측면 전문가가 훨씬 날카로운 볼을 공급하며, 개인기도 소폭 보탬이 됩니다.",
                "クロス精度の上下差を広げ、優秀なサイドアタッカーの供給が際立ちます。テクニックも少し補助します。",
            ),
        ),
        // First Touch
        37 => (
            pick(
                lang,
                "接球乾淨的球員更快銜接下一步",
                "接球干净的球员更快衔接下一步",
                "Clean receivers move the ball on faster",
                "볼 터치가 부드러운 선수가 다음 동작으로 빠르게 이어 갑니다",
                "トラップの上手い選手が素早く次のプレーへ移れます",
            ),
            pick(
                lang,
                "結合技術與鎮定，停球好的球員接球後更快銜接下一步，被逼搶時也較少丟球。",
                "结合技术与镇定，停球好的球员接球后更快衔接下一步，被逼抢时也较少丢球。",
                "Blends Technique and Composure so a good first touch enables a quicker next action and fewer losses under pressure.",
                "개인기와 침착성이 더해져 퍼스트 터치가 좋으면 압박 속에서도 볼을 덜 뺏기고 다음 플레이로 매끄럽게 연결됩니다.",
                "テクニックと冷静さを取り入れ、プレス下でもボールを失いにくく素早く次の展開へ繋げられます。",
            ),
        ),
        // Heading
        18 => (
            pick(
                lang,
                "頭球技術差距更明顯",
                "头球技术差距更明显",
                "Heading quality stands out more",
                "헤더 능력의 상하 격차가 더 뚜렷해집니다",
                "ヘディング技術の差がより明確になります",
            ),
            pick(
                lang,
                "拉開頭球技術差距，並占彈跳爭頂通道 15% 的比重。",
                "拉开头球技术差距，并占弹跳争顶通道 15% 的比重。",
                "Widens the heading gap and contributes 15% to the Jumping Reach channel for aerial duels.",
                "헤더 정확도와 위력의 격차를 넓히며, 공중볼 경합을 담당하는 점프 거리 채널의 15%를 차지합니다.",
                "ヘディングの質の上下差を広げ、空中戦を左右するジャンプ力チャンネルの 15% を担います。",
            ),
        ),
        // Long Shots
        19 => (
            pick(
                lang,
                "遠射好手在禁區外更有威脅",
                "远射好手在禁区外更有威胁",
                "Long-range shooters become more dangerous",
                "중거리 슛 전문가가 박스 밖에서 더 위협적입니다",
                "ミドルシューターがエリア外から脅威を放ちます",
            ),
            pick(
                lang,
                "拉開遠射差距，禁區外的射門好手更有威脅，技術也會小幅幫忙。",
                "拉开远射差距，禁区外的射门好手更有威胁，技术也会小幅辅助。",
                "Widens the long-shot gap so strong strikers of the ball threaten more from distance, with a small boost from Technique.",
                "중거리 슛의 격차를 넓혀 페널티 박스 밖 슈팅 능력이 돋보이며, 개인기도 소폭 도움을 줍니다.",
                "ロングシュートの差を広げ、エリア外からの一撃がより脅威になります。テクニックも少し補助します。",
            ),
        ),
        // Marking
        20 => (
            pick(
                lang,
                "貼身防守好手更難被甩開",
                "贴身防守好手更难被甩开",
                "Tight markers are harder to shake off",
                "대인 마크가 좋은 수비수를 떨쳐내기 어려워집니다",
                "タイトなマークができるDFを振り切りにくくなります",
            ),
            pick(
                lang,
                "拉開盯人能力差距，並幫助預判與集中，懂得貼身防守的後衛更難被甩開。",
                "拉开盯人能力差距，并辅助预判与集中，懂得贴身防守的后卫更难被甩开。",
                "Widens the marking gap and feeds Anticipation and Concentration, so defenders who stay tight are harder to lose.",
                "일대일 마크 격차를 키우고 예측력·집중력도 보조해, 밀착 수비에 능한 수비수가 훨씬 단단해집니다.",
                "マーキングの差を広げつつ予測力と集中力にも寄与し、密着守備に長けたDFが簡単には外されなくなります。",
            ),
        ),
        // Passing
        22 => (
            pick(
                lang,
                "傳球大師真正甩開普通球員",
                "传球大师真正甩开普通球员",
                "Master passers truly outclass average ones",
                "패스 마스터가 평범한 선수와 확실한 급 차이를 냅니다",
                "パスマスターと標準的な選手の差がくっきり出ます",
            ),
            pick(
                lang,
                "拉開傳球強弱差距，讓 18 分傳球大師在場上真正甩開 12 分普通球員，並同時匯入視野通道。",
                "拉开传球强弱差距，让 18 分传球大师在场上真正甩开 12 分普通球员，并同时汇入视野通道。",
                "Widens the passing gap so an 18-rated passer genuinely outclasses a 12-rated one. It also feeds the Vision channel.",
                "패스 능력의 격차를 넓혀 18 능력치 패스 마스터가 12 평균 선수를 압도하게 하며, 시야 채널에도 크게 기여합니다.",
                "パス能力の上下差を広げ、能力18のパサーが12の選手を明確に上回ります。視野チャンネルにも大きく寄与します。",
            ),
        ),
        // Tackling
        24 => (
            pick(
                lang,
                "搶斷好手更常乾淨斷球",
                "抢断好手更常干净断球",
                "Good tacklers win the ball cleanly more often",
                "태클이 뛰어난 선수가 더 깔끔하게 공을 빼앗습니다",
                "タックルの上手い選手がクリーンにボールを奪えます",
            ),
            pick(
                lang,
                "搶斷好手更常乾淨斷球，弱項球員出腳更容易落空，同時幫助預判。",
                "抢断好手更常干净断球，弱项球员出脚更容易落空，同时辅助预判。",
                "Strong tacklers win the ball cleanly more often and weak ones miss more challenges. It also feeds Anticipation.",
                "태클이 좋은 선수는 깔끔한 볼 탈취가 늘고, 약한 선수는 헛다리가 늘어납니다. 예측력에도 일부 반영됩니다.",
                "タックルの名手は確実にボールを奪い、苦手な選手は外しやすくなります。予測力も一部補助します。",
            ),
        ),
        // Technique
        38 => (
            pick(
                lang,
                "腳下細膩的球員全面受益",
                "脚下细腻的球员全面受益",
                "Technically gifted players benefit everywhere",
                "개인기가 뛰어난 선수가 경기 전반에서 이득을 봅니다",
                "テクニックに優れた選手がプレー全般で恩恵を受けます",
            ),
            pick(
                lang,
                "技術差距被放大，並匯入盤帶、射門、視野等多個通道，腳下細膩的球員全面受益。",
                "技术差距被放大，并汇入盘带、射门、视野等多个通道，脚下细腻的球员全面受益。",
                "Widens the technique gap and feeds Dribbling, Finishing, Vision and more, so gifted players benefit across the board.",
                "개인기 격차를 키우고 드리블·골 결정력·시야 등 여러 채널에 골고루 반영되어 기술형 선수가 전방위로 빛납니다.",
                "テクニックの差を広げ、ドリブル・決定力・視野など複数チャンネルに波及するため、技巧派が幅広く活躍します。",
            ),
        ),
        // Bravery
        58 => (
            pick(
                lang,
                "原版不變，只當彈跳爭頂的來源",
                "原版不变，仅作为弹跳争顶的来源",
                "Unchanged on its own, feeds aerial duels",
                "자체 수치는 바닐라 유지, 점프 거리 채널을 보조",
                "単体はバニラ維持、ジャンプ力の補助元",
            ),
            pick(
                lang,
                "本身數值與原版相同，預設以 10% 的比重幫助彈跳爭頂。",
                "本身数值与原版相同，默认以 10% 的比重辅助弹跳争顶。",
                "Its own value matches vanilla. By default it contributes 10% to the Jumping Reach channel.",
                "대담성 자체는 순정과 동일하며, 기본 설정에서 점프 거리 채널에 10% 비중으로 기여합니다.",
                "度胸自体はバニラと同一で、初期設定ではジャンプ力チャンネルへ 10% 寄与します。",
            ),
        ),
        // Decisions
        33 => (
            pick(
                lang,
                "做對選擇的球員更有價值",
                "做对选择的球员更有价值",
                "Players who choose well are worth more",
                "옳은 선택을 내리는 선수의 가치가 높아집니다",
                "正しい判断ができる選手の価値が高まります",
            ),
            pick(
                lang,
                "決策品質的差距被放大，並少量匯入預判、鎮定與視野。",
                "决策质量的差距被放大，并少量汇入预判、镇定与视野。",
                "Widens the gap in decision quality and feeds into Anticipation, Composure and Vision.",
                "판단력의 격차를 넓히며 예측력·침착성·시야에도 고르게 반영되어 축구 지능이 높은 선수가 돋보입니다.",
                "判断力の差を広げつつ、予測力・冷静さ・視野にも少しずつ波及し、サッカーIQの高さが効きます。",
            ),
        ),
        // Flair
        41 => (
            pick(
                lang,
                "原版不變，只當盤帶的來源",
                "原版不变，仅作为盘带的来源",
                "Unchanged on its own, feeds Dribbling",
                "자체 수치는 바닐라 유지, 드리블 채널을 보조",
                "単体はバニラ維持、ドリブルの補助元",
            ),
            pick(
                lang,
                "本身數值與原版相同，預設以 5% 的比重幫助盤帶。",
                "本身数值与原版相同，默认以 5% 的比重辅助盘带。",
                "Its own value matches vanilla. By default it contributes 5% to Dribbling.",
                "천재성 자체는 순정과 동일하며, 기본 설정에서 드리블 채널에 5% 비중으로 기여합니다.",
                "直観力自体はバニラと同一で、初期設定ではドリブルへ 5% 寄与します。",
            ),
        ),
        // Off The Ball
        21 => (
            pick(
                lang,
                "懂跑位的球員總在對的位置",
                "懂跑位的球员总在对的位置",
                "Smart movers are always in the right place",
                "움직임이 영리한 선수가 늘 좋은 자리를 선점합니다",
                "動き出しの上手い選手が常に好位置を取れます",
            ),
            pick(
                lang,
                "拉開無球跑動強弱差距，讓善於尋找空檔的球員更常出現在威脅位置。",
                "拉开无球跑动强弱差距，让善于发现空当的球员更常出现在威胁位置。",
                "Widens Off The Ball separation so players who read space turn up in dangerous areas more often.",
                "오프 더 볼 격차를 넓혀 공간을 읽는 선수가 결정적 위치에 더 자주 나타납니다.",
                "オフザボールの差を広げ、スペースを読む選手が危険な位置へ入りやすくなります。",
            ),
        ),
        // Positioning
        35 => (
            pick(
                lang,
                "站位好的後衛先一步封住路線",
                "站位好的后卫先一步封住路线",
                "Well-positioned defenders close lanes first",
                "수비 위치 선정이 좋은 수비수가 패스 길을 먼저 차단합니다",
                "ポジショニングの良いDFが一歩先にコースを塞ぎます",
            ),
            pick(
                lang,
                "站位好的後衛更早封住傳球路線，也是預判、集中與團隊合作的重要來源。",
                "站位好的后卫更早封住传球路线，也是预判、集中与团队合作的重要来源。",
                "Well-positioned defenders shut passing lanes earlier and feed Anticipation, Concentration and Teamwork.",
                "좋은 자리 선점으로 상대 패스 경로를 미리 차단하며, 예측력·집중력·팀워크 채널을 보조합니다.",
                "的確な位置取りでパスコースを早めに消し、予測力・集中力・チームワークを支える重要な要素でもあります。",
            ),
        ),
        // Work Rate
        44 => (
            pick(
                lang,
                "原版不變，支援耐力與團隊合作",
                "原版不变，支持耐力与团队合作",
                "Unchanged on its own, feeds Stamina & Teamwork",
                "자체 수치는 바닐라 유지, 지구력·팀워크 보조",
                "単体はバニラ維持、スタミナ・チームワークの補助元",
            ),
            pick(
                lang,
                "本身數值與原版相同，預設以 25% 幫助耐力、20% 幫助團隊合作。",
                "本身数值与原版相同，默认以 25% 辅助耐力、20% 辅助团队合作。",
                "Its own value matches vanilla. By default it contributes 25% to Stamina and 20% to Teamwork.",
                "활동량 자체는 순정과 동일하며, 기본 설정에서 지구력 25%·팀워크 20% 비중으로 기여합니다.",
                "運動量自体はバニラと同一で、初期設定ではスタミナへ 25%、チームワークへ 20% 寄与します。",
            ),
        ),
        // Balance
        57 => (
            pick(
                lang,
                "原版不變，只當盤帶的來源",
                "原版不变，仅作为盘带的来源",
                "Unchanged on its own, feeds Dribbling",
                "자체 수치는 바닐라 유지, 드리블 채널을 보조",
                "単体はバニラ維持、ドリブルの補助元",
            ),
            pick(
                lang,
                "本身數值與原版相同，預設以 10% 的比重幫助盤帶。",
                "本身数值与原版相同，默认以 10% 的比重辅助盘带。",
                "Its own value matches vanilla. By default it contributes 10% to Dribbling.",
                "균형 감각 자체는 순정과 동일하며, 기본 설정에서 드리블 채널에 10% 비중으로 기여합니다.",
                "バランス自体はバニラと同一で、初期設定ではドリブルへ 10% 寄与します。",
            ),
        ),
        // Custom attribute slot (15..=68)
        _ => (
            pick(
                lang,
                "自訂 FM27 內部屬性通道",
                "自定义 FM27 内部属性通道",
                "Custom FM27 engine attribute channel",
                "사용자 지정 FM27 내부 능력치 채널",
                "カスタム FM27 内部能力チャンネル",
            ),
            pick(
                lang,
                "此為引擎 15 至 68 範圍內的自訂屬性編號，可自由設定放大倍率或融合來源。",
                "此为引擎 15 至 68 范围内的自定义属性编号，可自由设置放大倍率或融合来源。",
                "Custom attribute slot within the native DLL's valid 15 to 68 range. Configure gap scaling or source blends freely.",
                "네이티브 DLL이 허용하는 15~68 범위의 사용자 지정 슬롯입니다. 격차 배율과 연관 능력치 혼합을 자유롭게 설정하세요.",
                "ネイティブ DLL が受け付ける 15～68 の範囲のカスタムスロットです。格差倍率や関連能力の配合を自由に設定できます。",
            ),
        ),
    }
}

/// Formats dynamic plain-language match impact sentence(s) in all 5 languages.
/// Korean sentences are structured with invariant nouns (`체감은`, `능력치는`) to avoid 받침 particle mismatches.
#[allow(dead_code)]
pub fn dynamic_impact_sentences(
    id: i32,
    feel_8: f64,
    feel_12: f64,
    feel_18: f64,
    help_share: f64,
    help_ex_12_18: f64,
    lang: Lang,
) -> (String, Option<String>) {
    let n = attr_name(id, lang);
    let same = (feel_18 - 18.0).abs() < 0.05
        && (feel_8 - 8.0).abs() < 0.05
        && (feel_12 - 12.0).abs() < 0.05;

    let is_foot = crate::model::is_foot_attr(id);

    let main = match lang {
        Lang::ZhTw => {
            if same {
                format!("目前設定下，{n}與原版 FM27 完全相同，8 分、12 分、18 分球員都維持原樣。")
            } else {
                let top = if feel_18 > 20.05 {
                    if is_foot {
                        format!("相當於原版 20 分以上（{feel_18:.1} 分，雙腳不受 100 上限截斷）")
                    } else {
                        format!("輸出 {feel_18:.1} 分（FM 27.2.0 引擎截斷為 20.0 分上限）")
                    }
                } else {
                    format!("相當於原版 {feel_18:.1} 分")
                };
                let mid = if (feel_12 - 12.0).abs() < 0.05 {
                    "維持原樣".to_string()
                } else {
                    format!("相當於 {feel_12:.1} 分")
                };
                format!(
                    "目前設定下，18 分頂級球員的場上{n}{top}，8 分弱項球員相當於 {feel_8:.1} 分，而 12 分普通球員{mid}。"
                )
            }
        }
        Lang::ZhCn => {
            if same {
                format!("当前设置下，{n}与原版 FM27 完全一致，8 分、12 分、18 分球员都保持原样。")
            } else {
                let top = if feel_18 > 20.05 {
                    if is_foot {
                        format!("相当于原版 20 分以上（{feel_18:.1} 分，双脚不受 100 上限截断）")
                    } else {
                        format!("输出 {feel_18:.1} 分（FM 27.2.0 引擎截断为 20.0 分上限）")
                    }
                } else {
                    format!("相当于原版 {feel_18:.1} 分")
                };
                let mid = if (feel_12 - 12.0).abs() < 0.05 {
                    "保持原样".to_string()
                } else {
                    format!("相当于 {feel_12:.1} 分")
                };
                format!(
                    "当前设置下，18 分顶级球员的场上{n}{top}，8 分弱项球员相当于 {feel_8:.1} 分，而 12 分普通球员{mid}。"
                )
            }
        }
        Lang::En => {
            if same {
                format!("With this setup, {n} matches vanilla FM27: 8, 12 and 18-rated players all play as before.")
            } else {
                let top = if feel_18 > 20.05 {
                    if is_foot {
                        format!("like a {feel_18:.1} (feet bypass the 100 cap)")
                    } else {
                        format!("at {feel_18:.1} (capped at 20.0 by FM 27.2.0)")
                    }
                } else {
                    format!("like a {feel_18:.1}")
                };
                let mid = if (feel_12 - 12.0).abs() < 0.05 {
                    "stays unchanged".to_string()
                } else {
                    format!("plays like a {feel_12:.1}")
                };
                format!(
                    "With this setup, an 18-rated star's {n} plays {top}, an 8-rated weak link plays like a {feel_8:.1}, and a 12-rated average player {mid}."
                )
            }
        }
        Lang::Ko => {
            if same {
                format!("현재 설정에서 {n} 능력치는 순정 FM27과 동일하며, 8·12·18 선수 모두 변화가 없습니다.")
            } else {
                let top = if feel_18 > 20.05 {
                    if is_foot {
                        format!("순정 20 이상({feel_18:.1}, 양발은 100 상한 예외) 수준으로")
                    } else {
                        format!("{feel_18:.1} 출력(FM 27.2.0 엔진 상한 20.0 적용) 수준으로")
                    }
                } else {
                    format!("순정 {feel_18:.1} 수준으로")
                };
                let mid = if (feel_12 - 12.0).abs() < 0.05 {
                    "그대로 유지됩니다".to_string()
                } else {
                    format!("{feel_12:.1} 수준으로 동작합니다")
                };
                format!(
                    "현재 설정에서 18 최정상급 선수의 {n} 체감은 {top}, 8 약점 선수는 {feel_8:.1} 수준으로 작동하며, 12 평균 선수는 {mid}."
                )
            }
        }
        Lang::Ja => {
            if same {
                format!("現在の設定では{n}はバニラ FM27 と同じで、能力 8・12・18 の選手はいずれも変化しません。")
            } else {
                let top = if feel_18 > 20.05 {
                    if is_foot {
                        format!("上限 20 超の {feel_18:.1} 相当（両足は 100 上限対象外）")
                    } else {
                        format!("出力 {feel_18:.1}（FM 27.2.0 エンジンにより上限 20.0 扱い）")
                    }
                } else {
                    format!("バニラ {feel_18:.1} 相当")
                };
                let mid = if (feel_12 - 12.0).abs() < 0.05 {
                    "そのまま維持されます".to_string()
                } else {
                    format!("{feel_12:.1} 相当になります")
                };
                format!(
                    "現在の設定では、能力 18 のトップ選手の{n}は{top}、能力 8 の選手は {feel_8:.1} 相当となり、能力 12 の標準選手は{mid}。"
                )
            }
        }
    };

    let second = if help_share > 0.005 {
        let delta = help_ex_12_18 - feel_12;
        Some(if delta > 0.05 {
            match lang {
                Lang::ZhTw => format!(
                    "若球員本身{n} 12 分、但關聯屬性都是 18 分，場上表現會提升至 {help_ex_12_18:.1} 分（不融合時為 {feel_12:.1} 分）。"
                ),
                Lang::ZhCn => format!(
                    "若球员本身{n}为 12 分、但关联属性均为 18 分，场上表现会提升至 {help_ex_12_18:.1} 分（不融合时为 {feel_12:.1} 分）。"
                ),
                Lang::En => format!(
                    "With own {n} at 12 and linked attributes at 18, on-pitch feel rises to {help_ex_12_18:.1} ({feel_12:.1} unblended)."
                ),
                Lang::Ko => format!(
                    "본인의 {n} 수치가 12이고 연관 능력치가 모두 18이라면, 경기 체감은 {help_ex_12_18:.1}까지 상승합니다(미혼합 시 {feel_12:.1})."
                ),
                Lang::Ja => format!(
                    "本人の{n}が 12 でも関連能力がすべて 18 なら、試合での体感は {help_ex_12_18:.1} まで上がります（非配合時は {feel_12:.1}）。"
                ),
            }
        } else if delta < -0.05 {
            match lang {
                Lang::ZhTw => format!(
                    "若球員本身{n} 12 分、但關聯屬性都是 18 分，場上表現會變為 {help_ex_12_18:.1} 分（不融合時為 {feel_12:.1} 分）。"
                ),
                Lang::ZhCn => format!(
                    "若球员本身{n}为 12 分、但关联属性均为 18 分，场上表现会变为 {help_ex_12_18:.1} 分（不融合时为 {feel_12:.1} 分）。"
                ),
                Lang::En => format!(
                    "With own {n} at 12 and linked attributes at 18, on-pitch feel shifts to {help_ex_12_18:.1} ({feel_12:.1} unblended)."
                ),
                Lang::Ko => format!(
                    "본인의 {n} 수치가 12이고 연관 능력치가 모두 18이라면, 경기 체감은 {help_ex_12_18:.1} 수준으로 조정됩니다(미혼합 시 {feel_12:.1})."
                ),
                Lang::Ja => format!(
                    "本人の{n}が 12 でも関連能力がすべて 18 なら、試合での体感は {help_ex_12_18:.1} に変わります（非配合時は {feel_12:.1}）。"
                ),
            }
        } else {
            match lang {
                Lang::ZhTw => format!(
                    "若球員本身{n} 12 分、但關聯屬性都是 18 分，場上表現維持在 {help_ex_12_18:.1} 分（不融合時為 {feel_12:.1} 分）。"
                ),
                Lang::ZhCn => format!(
                    "若球员本身{n}为 12 分、但关联属性均为 18 分，场上表现维持在 {help_ex_12_18:.1} 分（不融合时为 {feel_12:.1} 分）。"
                ),
                Lang::En => format!(
                    "With own {n} at 12 and linked attributes at 18, on-pitch feel stays at {help_ex_12_18:.1} ({feel_12:.1} unblended)."
                ),
                Lang::Ko => format!(
                    "본인의 {n} 수치가 12이고 연관 능력치가 모두 18이라면, 경기 체감은 {help_ex_12_18:.1} 수준으로 유지됩니다(미혼합 시 {feel_12:.1})."
                ),
                Lang::Ja => format!(
                    "本人の{n}が 12 でも関連能力がすべて 18 なら、試合での体感は {help_ex_12_18:.1} のまま維持されます（非配合時は {feel_12:.1}）。"
                ),
            }
        })
    } else {
        None
    };

    (main, second)
}

/// Formats plain-language change summary lines across all 5 languages.
pub fn format_plain_diff(d: &PlainDiff, lang: Lang) -> (String, bool) {
    let n = attr_name(d.id, lang);
    match d.kind {
        PlainDiffKind::Gap { from, to } => {
            let text = match lang {
                Lang::ZhTw => {
                    if (to - 1.0).abs() < 0.005 {
                        if from < 1.0 {
                            format!("{n}：拉回原版（不再削弱）")
                        } else {
                            format!("{n}：差距回到原版（不再放大）")
                        }
                    } else {
                        format!("{n}：強弱差距調整為 {to:.2}×")
                    }
                }
                Lang::ZhCn => {
                    if (to - 1.0).abs() < 0.005 {
                        if from < 1.0 {
                            format!("{n}：恢复原版（不再削弱）")
                        } else {
                            format!("{n}：差距恢复原版（不再放大）")
                        }
                    } else {
                        format!("{n}：强弱差距调整为 {to:.2}×")
                    }
                }
                Lang::En => {
                    if (to - 1.0).abs() < 0.005 {
                        if from < 1.0 {
                            format!("{n}: restored to vanilla (no longer reduced)")
                        } else {
                            format!("{n}: gap restored to vanilla (no longer widened)")
                        }
                    } else {
                        format!("{n}: skill gap set to {to:.2}×")
                    }
                }
                Lang::Ko => {
                    if (to - 1.0).abs() < 0.005 {
                        if from < 1.0 {
                            format!("{n}: 순정 바닐라로 복원(완화 해제)")
                        } else {
                            format!("{n}: 격차 배율 바닐라로 복원")
                        }
                    } else {
                        format!("{n}: 상하 격차 배율 {to:.2}×로 조정")
                    }
                }
                Lang::Ja => {
                    if (to - 1.0).abs() < 0.005 {
                        if from < 1.0 {
                            format!("{n}：バニラに戻す（抑制解除）")
                        } else {
                            format!("{n}：格差倍率をバニラに戻す")
                        }
                    } else {
                        format!("{n}：格差倍率を {to:.2}× に調整")
                    }
                }
            };
            (text, false)
        }
        PlainDiffKind::HelpShare { to_pct } => {
            let text = match lang {
                Lang::ZhTw => {
                    if to_pct < 0.05 {
                        format!("{n}：關閉關聯屬性融合（只看本身）")
                    } else {
                        format!("{n}：關聯屬性比重調整為 {to_pct:.1}%")
                    }
                }
                Lang::ZhCn => {
                    if to_pct < 0.05 {
                        format!("{n}：关闭关联属性融合（只看本身）")
                    } else {
                        format!("{n}：关联属性占比调整为 {to_pct:.1}%")
                    }
                }
                Lang::En => {
                    if to_pct < 0.05 {
                        format!("{n}: linked blend turned off (own value only)")
                    } else {
                        format!("{n}: linked attribute share set to {to_pct:.1}%")
                    }
                }
                Lang::Ko => {
                    if to_pct < 0.05 {
                        format!("{n}: 연관 능력치 혼합 끄기(자체 수치만 반영)")
                    } else {
                        format!("{n}: 연관 능력치 비중 {to_pct:.1}%로 조정")
                    }
                }
                Lang::Ja => {
                    if to_pct < 0.05 {
                        format!("{n}：関連能力の配合をオフ（本人値のみ）")
                    } else {
                        format!("{n}：関連能力の比率を {to_pct:.1}% に調整")
                    }
                }
            };
            (text, false)
        }
        PlainDiffKind::MixWeights => {
            let text = match lang {
                Lang::ZhTw => format!("{n}：關聯來源或內部比重已調整"),
                Lang::ZhCn => format!("{n}：关联来源或内部占比已调整"),
                Lang::En => format!("{n}: linked sources or mix weights adjusted"),
                Lang::Ko => format!("{n}: 연관 능력치 구성 또는 세부 비중 조정"),
                Lang::Ja => format!("{n}：関連元または内部配合比率を調整"),
            };
            (text, false)
        }
        PlainDiffKind::BoundsOrPivot => {
            let text = match lang {
                Lang::ZhTw => format!("{n}：進階上下限或位移已微調"),
                Lang::ZhCn => format!("{n}：高级上下限或位移已微调"),
                Lang::En => format!("{n}: advanced bounds or offset fine-tuned"),
                Lang::Ko => format!("{n}: 고급 상·하한 또는 오프셋 미세 조정"),
                Lang::Ja => format!("{n}：詳細上下限またはオフセットを調整"),
            };
            (text, false)
        }
        PlainDiffKind::SumWarning { sum_pct } => {
            let text = match lang {
                Lang::ZhTw => format!("{n}：融合比重總和為 {sum_pct:.1}%，建議自動平衡至 100%"),
                Lang::ZhCn => format!("{n}：融合占比总和为 {sum_pct:.1}%，建议自动平衡至 100%"),
                Lang::En => format!("{n}: blend weights total {sum_pct:.1}%, balance to 100% recommended"),
                Lang::Ko => format!("{n}: 혼합 비중 합계가 {sum_pct:.1}%입니다(100% 자동 균형 권장)"),
                Lang::Ja => format!("{n}：配合比率の合計が {sum_pct:.1}% です（100% への自動調整を推奨）"),
            };
            (text, true)
        }
    }
}

/// Tooltip for the status-bar UI zoom pill (mentions `Ctrl + / - / 0`).
pub fn zoom_pill_tooltip(lang: Lang) -> &'static str {
    pick(
        lang,
        "介面縮放（快捷鍵 Ctrl + / - / 0）",
        "界面缩放（快捷键 Ctrl + / - / 0）",
        "UI Scale (Ctrl + / - / 0)",
        "UI 배율 (단축키 Ctrl + / - / 0)",
        "UI倍率（ショートカット Ctrl + / - / 0）",
    )
}

/// Header title for the UI zoom popover.
pub fn zoom_popover_title(lang: Lang) -> &'static str {
    pick(lang, "介面縮放", "界面缩放", "UI Scale", "UI 배율", "UI倍率")
}

/// Label for the reset-zoom button inside the UI zoom popover.
pub fn zoom_reset_label(lang: Lang) -> &'static str {
    pick(lang, "重設", "重置", "Reset", "초기화", "リセット")
}

/// Toggle label for window-adaptive auto-scaling.
pub fn zoom_auto_label(lang: Lang) -> &'static str {
    pick(
        lang,
        "隨視窗自動放大",
        "随窗口自动放大",
        "Auto-scale with window",
        "창 크기에 맞춰 자동 확대",
        "ウィンドウ拡大に連動",
    )
}

/// Explains how manual zoom, window auto-scale, and optional capacity cap combine.
pub fn zoom_breakdown(
    lang: Lang,
    manual_pct: i32,
    auto_factor: f32,
    eff_pct: i32,
    window_capped: bool,
) -> String {
    if window_capped {
        match lang {
            Lang::ZhTw => format!(
                "手動 {manual_pct}% × 視窗 ×{auto_factor:.2} → 實際 {eff_pct}%（受視窗大小限制）"
            ),
            Lang::ZhCn => format!(
                "手动 {manual_pct}% × 窗口 ×{auto_factor:.2} → 实际 {eff_pct}%（受窗口大小限制）"
            ),
            Lang::En => format!(
                "Manual {manual_pct}% × Window ×{auto_factor:.2} → Effective {eff_pct}% (limited by window size)"
            ),
            Lang::Ko => format!(
                "수동 {manual_pct}% × 창 ×{auto_factor:.2} → 실제 {eff_pct}% (창 크기 제한)"
            ),
            Lang::Ja => format!(
                "手動 {manual_pct}% × ウィンドウ ×{auto_factor:.2} → 実効 {eff_pct}%（ウィンドウサイズ上限）"
            ),
        }
    } else {
        match lang {
            Lang::ZhTw => format!("手動 {manual_pct}% × 視窗 ×{auto_factor:.2} → 實際 {eff_pct}%"),
            Lang::ZhCn => format!("手动 {manual_pct}% × 窗口 ×{auto_factor:.2} → 实际 {eff_pct}%"),
            Lang::En => {
                format!("Manual {manual_pct}% × Window ×{auto_factor:.2} → Effective {eff_pct}%")
            }
            Lang::Ko => format!("수동 {manual_pct}% × 창 ×{auto_factor:.2} → 실제 {eff_pct}%"),
            Lang::Ja => {
                format!("手動 {manual_pct}% × ウィンドウ ×{auto_factor:.2} → 実効 {eff_pct}%")
            }
        }
    }
}

/// Toast feedback message when the user changes UI zoom.
pub fn zoom_toast(lang: Lang, target_pct: i32, eff_pct: i32, window_capped: bool) -> String {
    if window_capped {
        match lang {
            Lang::ZhTw => format!("目標 {target_pct}% · 實際 {eff_pct}%（受視窗限制）"),
            Lang::ZhCn => format!("目标 {target_pct}% · 实际 {eff_pct}%（受窗口限制）"),
            Lang::En => format!("Target {target_pct}% · Actual {eff_pct}% (window cap)"),
            Lang::Ko => format!("목표 {target_pct}% · 실제 {eff_pct}% (창 크기 제한)"),
            Lang::Ja => format!("目標 {target_pct}% · 実効 {eff_pct}%（ウィンドウ上限）"),
        }
    } else {
        match lang {
            Lang::ZhTw => format!("縮放 {eff_pct}%"),
            Lang::ZhCn => format!("缩放 {eff_pct}%"),
            Lang::En => format!("Scale {eff_pct}%"),
            Lang::Ko => format!("배율 {eff_pct}%"),
            Lang::Ja => format!("倍率 {eff_pct}%"),
        }
    }
}

/// Toast feedback message when toggling window-adaptive auto-scaling.
pub fn zoom_auto_toast(lang: Lang, enabled: bool) -> &'static str {
    if enabled {
        pick(
            lang,
            "隨視窗自動放大：已開啟",
            "随窗口自动放大：已开启",
            "Auto-scale with window: On",
            "창 크기 자동 확대: 켜짐",
            "ウィンドウ拡大連動：オン",
        )
    } else {
        pick(
            lang,
            "隨視窗自動放大：已關閉",
            "随窗口自动放大：已关闭",
            "Auto-scale with window: Off",
            "창 크기 자동 확대: 꺼짐",
            "ウィンドウ拡大連動：オフ",
        )
    }
}

/// Compact topbar pill label for the active `MatchScope`.
pub fn match_scope_pill_label(scope: MatchScope, lang: Lang) -> &'static str {
    vocab::match_scope_name(scope, lang)
}

/// Short status/meta badge label when `MatchScope::WatchedOnly` is active.
pub fn match_scope_short_badge(scope: MatchScope, lang: Lang) -> &'static str {
    match scope {
        MatchScope::All => pick(
            lang,
            "含背景 Full Detail",
            "含后台 Full Detail",
            "incl. background Full Detail",
            "백그라운드 Full Detail 포함",
            "バックグラウンド Full Detail 含む",
        ),
        MatchScope::WatchedOnly => pick(
            lang,
            "僅觀看比賽",
            "仅观看比赛",
            "Watched Only",
            "관전만",
            "観戦のみ",
        ),
    }
}

/// Explanatory subtitle for the Match Scope setting (Deploy dialog & summary).
pub fn match_scope_desc(scope: MatchScope, lang: Lang) -> &'static str {
    match scope {
        MatchScope::All => pick(
            lang,
            "所有 Full Detail 比賽皆套用調整（包含背景模擬的 AI vs AI；QME 原本即不受影響）",
            "所有 Full Detail 比赛均应用调整（包含后台模拟的 AI vs AI；QME 本身不受影响）",
            "Applies remaps to all Full Detail matches, including background AI vs AI (QME is always unaffected)",
            "백그라운드 AI vs AI를 포함한 모든 Full Detail 경기에 적용됩니다 (QME는 원래 영향 없음)",
            "バックグラウンドの AI vs AI を含むすべての Full Detail 試合に適用されます（QME は元より対象外）",
        ),
        MatchScope::WatchedOnly => pick(
            lang,
            "僅套用於你進入觀看的比賽（含預定觀戰 AI vs AI）；背景 Full Detail AI vs AI、賽前即時結果與度假維持 100% 原版",
            "仅应用于你进入观看的比赛（含预定观战 AI vs AI）；后台 Full Detail AI vs AI、赛前即时结果与度假保持 100% 原版",
            "Remaps only matches you watch (incl. scheduled spectated AI vs AI); background Full Detail AI vs AI, pre-kickoff Instant Result, and Holiday stay 100% vanilla",
            "직접 관전하는 경기(예약 관전 AI vs AI 포함)만 적용됩니다. 백그라운드 Full Detail AI vs AI, 경기 전 즉시 결과, 휴가는 100% 순정 유지",
            "観戦する試合（観戦予定の AI vs AI を含む）のみ適用。バックグラウンドの Full Detail AI vs AI・試合前インスタントリザルト・休暇は 100% バニラ維持",
        ),
    }
}

/// Toast feedback message when the user toggles `MatchScope`.
pub fn match_scope_toast(scope: MatchScope, lang: Lang) -> &'static str {
    match scope {
        MatchScope::All => pick(
            lang,
            "已切換為「所有比賽」：所有 Full Detail 比賽（含背景 AI vs AI）皆會套用設定（記得「套用至 FM27」）",
            "已切换为“所有比赛”：所有 Full Detail 比赛（含后台 AI vs AI）都会应用设置（记得“应用至 FM27”）",
            "Scope: All Matches — all Full Detail matches (including background AI vs AI) receive remaps (click Apply to FM27 to apply)",
            "적용 범위: 모든 경기 — 백그라운드 AI vs AI 포함 모든 Full Detail 경기에 적용됩니다 ('FM27에 적용' 필요)",
            "適用範囲：すべての試合 — バックグラウンドの AI vs AI を含むすべての Full Detail 試合に適用されます（「FM27へ反映」で適用）",
        ),
        MatchScope::WatchedOnly => pick(
            lang,
            "已切換為「僅觀看比賽」：背景 Full Detail AI vs AI 維持原版，僅套用於你進入觀看的比賽（記得「套用至 FM27」）",
            "已切换为“仅观看比赛”：后台 Full Detail AI vs AI 保持原版，仅应用于你进入观看的比赛（记得“应用至 FM27”）",
            "Scope: Watched Only — background Full Detail AI vs AI stays vanilla; only watched matches are remapped (click Apply to FM27 to apply)",
            "적용 범위: 관전 경기만 — 백그라운드 Full Detail AI vs AI는 순정 유지, 직접 관전하는 경기만 적용됩니다 ('FM27에 적용' 필요)",
            "適用範囲：観戦試合のみ — バックグラウンドの Full Detail AI vs AI はバニラ維持、観戦する試合のみ適用されます（「FM27へ反映」で適用）",
        ),
    }
}

/// Confirm button of the Apply to FM27 dialog (quoted by the refusal messages).
pub fn apply_now_label(lang: Lang) -> &'static str {
    pick(lang, "確認套用", "确认应用", "Apply Now", "적용 실행", "反映を実行")
}

/// Name of a `levers.cfg` feature an older hook DLL does not understand.
pub fn hook_feature_label(f: HookFeature, lang: Lang) -> &'static str {
    match f {
        HookFeature::MatchScope => match_scope_pill_label(MatchScope::WatchedOnly, lang),
        HookFeature::StarFlair => vocab::star_flair_feature_name(lang),
    }
}

/// Where an older hook DLL stopped a config write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookRefusal {
    /// Exporting a saved profile as `.cfg` into a folder that holds an older hook.
    ExportProfileCfg,
    /// Exporting `levers.cfg` into a folder that holds an older hook.
    ExportLevers,
    /// Deploying while the older hook in the game folder is locked or read-only.
    DeployLocked,
    /// Deploying from a build without bundled DLLs next to an older hook.
    DeployUnbundled,
    /// Deploying from a mod source whose own hook DLL is the older one.
    DeployOldSource,
}

/// Error toast when `levers.cfg` was not written because the hook DLL next to it lacks
/// `missing` (it would reject the whole file).
pub fn incompatible_hook_message(lang: Lang, at: HookRefusal, missing: &[HookFeature]) -> String {
    let sep = pick(lang, "、", "、", " and ", "', '", "・");
    let feat = missing
        .iter()
        .map(|&f| hook_feature_label(f, lang))
        .collect::<Vec<_>>()
        .join(sep);
    let apply = vocab::deploy_action(lang);
    let plugin = vocab::engine_plugin_name(lang);
    let now = apply_now_label(lang);
    match (at, lang) {
        (HookRefusal::ExportProfileCfg, Lang::ZhTw) => format!("尚未寫入設定檔：目標資料夾內的{plugin}（fm27_engine_hook.dll）為不支援「{feat}」的舊版，請先關閉 FM27 並使用「{apply}」更新{plugin}"),
        (HookRefusal::ExportProfileCfg, Lang::ZhCn) => format!("尚未写入配置文件：目标文件夹内的{plugin}（fm27_engine_hook.dll）为不支持“{feat}”的旧版，请先关闭 FM27 并使用“{apply}”更新{plugin}"),
        (HookRefusal::ExportProfileCfg, Lang::En) => format!("Config file was not written: the {plugin} (fm27_engine_hook.dll) in the selected folder is an older version without {feat} support. Close FM27 and run {apply} first to update the {plugin}."),
        (HookRefusal::ExportProfileCfg, Lang::Ko) => format!("설정 파일을 저장하지 않았습니다: 선택한 폴더의 {plugin}(fm27_engine_hook.dll)이 '{feat}' 기능을 지원하지 않는 구버전입니다. 먼저 FM27을 종료하고 '{apply}'으로 {plugin}을 업데이트하세요."),
        (HookRefusal::ExportProfileCfg, Lang::Ja) => format!("設定ファイルは書き込まれませんでした：選択フォルダ内の{plugin}（fm27_engine_hook.dll）が「{feat}」未対応の旧版です。先に FM27 を終了し「{apply}」で{plugin}を更新してください。"),
        (HookRefusal::ExportLevers, Lang::ZhTw) => format!("尚未寫入 levers.cfg：目標資料夾內的{plugin}（fm27_engine_hook.dll）為不支援「{feat}」的舊版，請先關閉 FM27 並使用「{apply}」更新{plugin}"),
        (HookRefusal::ExportLevers, Lang::ZhCn) => format!("尚未写入 levers.cfg：目标文件夹内的{plugin}（fm27_engine_hook.dll）为不支持“{feat}”的旧版，请先关闭 FM27 并使用“{apply}”更新{plugin}"),
        (HookRefusal::ExportLevers, Lang::En) => format!("levers.cfg was not written: the {plugin} (fm27_engine_hook.dll) in the selected folder is an older version without {feat} support. Close FM27 and run {apply} first to update the {plugin}."),
        (HookRefusal::ExportLevers, Lang::Ko) => format!("levers.cfg를 저장하지 않았습니다: 선택한 폴더의 {plugin}(fm27_engine_hook.dll)이 '{feat}' 기능을 지원하지 않는 구버전입니다. 먼저 FM27을 종료하고 '{apply}'으로 {plugin}을 업데이트하세요."),
        (HookRefusal::ExportLevers, Lang::Ja) => format!("levers.cfg は書き込まれませんでした：選択フォルダ内の{plugin}（fm27_engine_hook.dll）が「{feat}」未対応の旧版です。先に FM27 を終了し「{apply}」で{plugin}を更新してください。"),
        (HookRefusal::DeployLocked, Lang::ZhTw) => format!("尚未寫入 levers.cfg：舊版{plugin}（fm27_engine_hook.dll，不支援「{feat}」）正被執行中的 FM27 鎖定或為唯讀而未覆寫，請先關閉 FM27（或解除唯讀）後再次點擊「{now}」以更新 DLL"),
        (HookRefusal::DeployLocked, Lang::ZhCn) => format!("尚未写入 levers.cfg：旧版{plugin}（fm27_engine_hook.dll，不支持“{feat}”）正被运行中的 FM27 锁定或为只读，未能覆盖；请先关闭 FM27（或取消只读）后再次点击“{now}”更新 DLL"),
        (HookRefusal::DeployLocked, Lang::En) => format!("levers.cfg was not written: the older {plugin} (fm27_engine_hook.dll, without {feat} support) is locked by a running FM27 process or is read-only. Close FM27 (or clear read-only) and click {now} again to update it."),
        (HookRefusal::DeployLocked, Lang::Ko) => format!("levers.cfg를 저장하지 않았습니다: '{feat}' 기능을 지원하지 않는 구버전 {plugin}(fm27_engine_hook.dll)이 실행 중인 FM27에 잠겨 있거나 읽기 전용입니다. FM27을 종료하거나 읽기 전용을 해제한 뒤 '{now}'을 다시 클릭하세요."),
        (HookRefusal::DeployLocked, Lang::Ja) => format!("levers.cfg は書き込まれませんでした：「{feat}」未対応の旧版{plugin}（fm27_engine_hook.dll）が起動中の FM27 によりロック中または読み取り専用です。FM27 を終了（または読み取り専用解除）後、再度「{now}」を押してください。"),
        (HookRefusal::DeployUnbundled, Lang::ZhTw) => format!("尚未寫入 levers.cfg：遊戲資料夾內的{plugin}（fm27_engine_hook.dll）為不支援「{feat}」的舊版，且目前開發建置未內嵌新版 DLL（請以 scripts/build-release.ps1 建置完整版後再「{apply}」）"),
        (HookRefusal::DeployUnbundled, Lang::ZhCn) => format!("尚未写入 levers.cfg：游戏文件夹内的{plugin}（fm27_engine_hook.dll）为不支持“{feat}”的旧版，且当前开发构建未内嵌新版 DLL（请使用 scripts/build-release.ps1 构建完整版后再点击“{apply}”）"),
        (HookRefusal::DeployUnbundled, Lang::En) => format!("levers.cfg was not written: the existing {plugin} (fm27_engine_hook.dll) in the game folder is an older build without {feat} support, and this dev build does not bundle DLLs (build with scripts/build-release.ps1)."),
        (HookRefusal::DeployUnbundled, Lang::Ko) => format!("levers.cfg를 저장하지 않았습니다: 게임 폴더의 {plugin}(fm27_engine_hook.dll)이 '{feat}' 기능을 지원하지 않는 구버전이며 이 개발 빌드에는 DLL이 포함되어 있지 않습니다 (scripts/build-release.ps1 스크립트로 빌드하세요)."),
        (HookRefusal::DeployUnbundled, Lang::Ja) => format!("levers.cfg は書き込まれませんでした：ゲームフォルダ内の{plugin}（fm27_engine_hook.dll）が「{feat}」未対応の旧版であり、この開発ビルドには DLL が同梱されていません（scripts/build-release.ps1 でビルドしてください）。"),
        (HookRefusal::DeployOldSource, Lang::ZhTw) => format!("尚未寫入 levers.cfg：所選 Mod 來源內的{plugin}（fm27_engine_hook.dll）為不支援「{feat}」的舊版，請改用新版 Mod 來源或內建版本後再「{apply}」"),
        (HookRefusal::DeployOldSource, Lang::ZhCn) => format!("尚未写入 levers.cfg：所选 Mod 来源内的{plugin}（fm27_engine_hook.dll）为不支持“{feat}”的旧版，请改用新版 Mod 来源或内置版本后再点击“{apply}”"),
        (HookRefusal::DeployOldSource, Lang::En) => format!("levers.cfg was not written: the {plugin} (fm27_engine_hook.dll) in the selected mod source is an older version without {feat} support. Switch to a newer mod source or the bundled build, then run {apply} again."),
        (HookRefusal::DeployOldSource, Lang::Ko) => format!("levers.cfg를 저장하지 않았습니다: 선택한 Mod 소스의 {plugin}(fm27_engine_hook.dll)이 '{feat}' 기능을 지원하지 않는 구버전입니다. 새 Mod 소스나 내장 버전으로 바꾼 뒤 다시 '{apply}'을 실행하세요."),
        (HookRefusal::DeployOldSource, Lang::Ja) => format!("levers.cfg は書き込まれませんでした：選択した Mod ソース内の{plugin}（fm27_engine_hook.dll）が「{feat}」未対応の旧版です。新しい Mod ソースまたは同梱版に切り替えてから再度「{apply}」を実行してください。"),
    }
    .replace("fm27_engine_hook.dll", crate::packager::FILE_NATIVE_DLL)
    .replace("scripts/build-release.ps1", crate::packager::RELEASE_SCRIPT)
}

/// Semantic tone for v2.3 attribute cap-tier, headroom, and red-line guardrail badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttrBadgeTone {
    Danger,
    FreshGreen,
    HeadroomBlue,
    HeadroomBlueActive,
    FlatTopAmber,
    AvoidIsoAmber,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttrHeaderBadge {
    pub tone: AttrBadgeTone,
    pub label: String,
    pub compact_rail: Option<String>,
}

/// Computes the FM 27.2.0 cap-tier, red-line breach, and AI role-isolation badges for attribute `id`.
pub fn attr_cap_badges(id: i32, remap: Option<RemapRule>, lang: Lang) -> Vec<AttrHeaderBadge> {
    let mut out = Vec::new();
    let tier = cap127_tier(id);
    let hi = remap.map(|r| r.hi).unwrap_or(ENGINE_MAX_RAW);
    let lo = remap.map(|r| r.lo).unwrap_or(1);

    // 1. High-priority red-line breaches
    if is_foot_attr(id) && (hi > ENGINE_MAX_RAW || lo < 1) {
        out.push(AttrHeaderBadge {
            tone: AttrBadgeTone::Danger,
            label: pick(
                lang,
                "雙腳須鎖 1–100",
                "双脚须锁 1–100",
                "Lock Feet 1–100",
                "양발 1–100 고정",
                "両足1–100必須",
            )
            .to_string(),
            compact_rail: Some("!".to_string()),
        });
    } else if is_pcg32_negative_hazard(id) && lo < 0 {
        out.push(AttrHeaderBadge {
            tone: AttrBadgeTone::Danger,
            label: pick(
                lang,
                "嚴禁負數 (<0)",
                "严禁负数 (<0)",
                "No Negatives (<0)",
                "음수 금지 (<0)",
                "0未満厳禁",
            )
            .to_string(),
            compact_rail: Some("!".to_string()),
        });
    } else if is_born_leader_window(id) && hi >= 102 {
        out.push(AttrHeaderBadge {
            tone: AttrBadgeTone::Danger,
            label: pick(
                lang,
                "上限須 ≤101",
                "上限须 ≤101",
                "Keep Max ≤101",
                "상한 ≤101 필수",
                "上限101以下",
            )
            .to_string(),
            compact_rail: Some("!".to_string()),
        });
    } else if tier == Cap127Tier::AvoidOver100 && hi > ENGINE_MAX_RAW && !is_born_leader_window(id) {
        out.push(AttrHeaderBadge {
            tone: AttrBadgeTone::Danger,
            label: pick(
                lang,
                "避免 >100",
                "避免 >100",
                "Avoid >100",
                ">100 주의",
                "100超に注意",
            )
            .to_string(),
            compact_rail: Some("!".to_string()),
        });
    } else {
        // 2. Tier guidance badge
        match tier {
            Cap127Tier::FreshSafeOver100 => {
                let (label, compact_rail) = if hi == 127 {
                    (
                        pick(
                            lang,
                            "滿血 127 已開",
                            "满血 127 已开",
                            "Fresh 127 ON",
                            "127 돌파 ON",
                            "万全127有効",
                        )
                        .to_string(),
                        Some("127".to_string()),
                    )
                } else if hi > ENGINE_MAX_RAW {
                    (
                        match lang {
                            Lang::ZhTw => format!("滿血上限 {hi}"),
                            Lang::ZhCn => format!("满血上限 {hi}"),
                            Lang::En => format!("Fresh Cap {hi}"),
                            Lang::Ko => format!("돌파 상한 {hi}"),
                            Lang::Ja => format!("万全上限 {hi}"),
                        },
                        Some(hi.to_string()),
                    )
                } else {
                    (
                        pick(
                            lang,
                            "滿血可 127",
                            "满血可 127",
                            "Fresh 127",
                            "127 돌파 가능",
                            "万全127対応",
                        )
                        .to_string(),
                        Some("127".to_string()),
                    )
                };
                out.push(AttrHeaderBadge {
                    tone: AttrBadgeTone::FreshGreen,
                    label,
                    compact_rail,
                });
            }
            Cap127Tier::HeadroomRecommended => {
                let (tone, label, compact_rail) = if hi == 127 {
                    (
                        AttrBadgeTone::HeadroomBlueActive,
                        pick(
                            lang,
                            "127 護盾已開",
                            "127 护盾已开",
                            "127 Shield ON",
                            "127 완충 ON",
                            "127緩衝枠有効",
                        )
                        .to_string(),
                        Some("127".to_string()),
                    )
                } else if hi > ENGINE_MAX_RAW {
                    (
                        AttrBadgeTone::HeadroomBlueActive,
                        match lang {
                            Lang::ZhTw => format!("護盾上限 {hi}"),
                            Lang::ZhCn => format!("护盾上限 {hi}"),
                            Lang::En => format!("Shield Cap {hi}"),
                            Lang::Ko => format!("완충 상한 {hi}"),
                            Lang::Ja => format!("緩衝枠上限 {hi}"),
                        },
                        Some(hi.to_string()),
                    )
                } else {
                    (
                        AttrBadgeTone::HeadroomBlue,
                        pick(
                            lang,
                            "127 護盾",
                            "127 护盾",
                            "127 Shield",
                            "127 완충",
                            "127緩衝枠対応",
                        )
                        .to_string(),
                        None,
                    )
                };
                out.push(AttrHeaderBadge {
                    tone,
                    label,
                    compact_rail,
                });
            }
            Cap127Tier::FlatTopLowBenefit if hi > ENGINE_MAX_RAW => {
                out.push(AttrHeaderBadge {
                    tone: AttrBadgeTone::FlatTopAmber,
                    label: pick(
                        lang,
                        "超 100 觸頂",
                        "超 100 封顶",
                        "Capped >100",
                        "100 평탄화",
                        "100頭打ち",
                    )
                    .to_string(),
                    compact_rail: Some(">100".to_string()),
                });
            }
            _ => {}
        }
    }

    // 3. Subtle amber info badge on the 12 AI role Avoid slots when lo <= -28 (v2.3 hook isolates AI)
    if is_role_avoid_slot(id) && lo <= -28 {
        out.push(AttrHeaderBadge {
            tone: AttrBadgeTone::AvoidIsoAmber,
            label: pick(
                lang,
                "AI 角色已隔離",
                "AI 角色已隔离",
                "AI Isolated",
                "AI 격리 (lo≤-28)",
                "AIロール保護",
            )
            .to_string(),
            compact_rail: Some("AI".to_string()),
        });
    }

    out
}

/// Verified 5-language pipeline caption when a channel outputs `mod_val > 100`.
pub fn pipe_cap_caption(id: i32, mod_val: i32, lang: Lang) -> String {
    let mv = fmt_minus_int(mod_val);
    match cap127_tier(id) {
        Cap127Tier::FreshSafeOver100 => {
            let (_, eff) = eval_flair_inline_cf10(mod_val);
            if eff > 38 {
                match lang {
                    Lang::ZhTw => format!(" 才華輸出 {mv}：引擎先折半再加上戰術創造自由度（自由度 ≤ 15 時滿血就能實質增強，且安全低於危險上限）。"),
                    Lang::ZhCn => format!(" 才华输出 {mv}：引擎会先折半再加战术创造自由度（自由度不超过 15 时满血即有实际提升，且安全低于危险上限）。"),
                    Lang::En => format!(" Flair {mv}: halved before adding Creative Freedom, giving a real fresh boost whenever Creative Freedom is 15 or lower (safely below the engine ceiling)."),
                    Lang::Ko => format!(" 천재성 원값 {mv}: 절반으로 나눈 뒤 전술 창의성 자유도를 더합니다(자유도 15 이하이면 최상 컨디션에서도 안전하게 상승)."),
                    Lang::Ja => format!(" 直観力の内部値 {mv}：半分にしてから戦術の創造性を加算するため、創造性 15 以下なら万全時でも安全に効果が伸びます。"),
                }
            } else {
                match lang {
                    Lang::ZhTw => format!(" 才華輸出 {mv}：引擎先折半再加上戰術創造自由度（均衡自由度換算為 {eff}，未超過原版 38；要達 104 以上才會有滿血實質增幅）。"),
                    Lang::ZhCn => format!(" 才华输出 {mv}：引擎会先折半再加战术创造自由度（均衡自由度 10 下仍仅换算为 {eff}，未超过原版 38；原值需达 104 以上才有满血提升）。"),
                    Lang::En => format!(" Flair {mv}: halved before adding Creative Freedom — still {eff} at balanced Creative Freedom (vanilla 38); needs 104+ for a fresh lift."),
                    Lang::Ko => format!(" 천재성 원값 {mv}: 절반으로 나눈 뒤 전술 창의성 자유도를 더합니다(기본 자유도 10 기준 {eff}로 순정 38 이하이며, 원값 104 이상부터 최상 컨디션 상승)."),
                    Lang::Ja => format!(" 直観力の内部値 {mv}：半分にしてから戦術の創造性を加算します（創造性 10 で {eff}・通常 38 以下。内部値 104 以上から万全時にも効果が伸びます）。"),
                }
            }
        }
        Cap127Tier::HeadroomRecommended => {
            if id == 44 {
                match lang {
                    Lang::ZhTw => format!(" 調整後數值 {mv} 超過 100：滿血時會截斷在 100，多出的 101–127 可當成護盾，吸收客串（−2×）與士氣、緊張等臨場扣分。"),
                    Lang::ZhCn => format!(" Mod 输出 {mv} 超过 100：满血时会截断至 100，101–127 区间用来抵消客串（−2×）与士气、紧张等临场扣分。"),
                    Lang::En => format!(" Modded value {mv} exceeds 100: capped at 100 when fresh, while 101–127 buffers out-of-position (−2×) and in-match morale or nerves penalties."),
                    Lang::Ko => format!(" 모드 원값 {mv}(100 초과): 최상 컨디션에서는 100으로 제한되며, 101–127 구간이 비주포지션(−2×) 및 사기·긴장 감점을 완충합니다."),
                    Lang::Ja => format!(" 変更後の値 {mv} は 100 超：万全時は 100 で頭打ちになりますが、101–127 の余裕分が適性外（−2×）や士気・緊張などのペナルティを吸収します。"),
                }
            } else {
                match lang {
                    Lang::ZhTw => format!(" 調整後數值 {mv} 超過 100：滿血時會截斷在 100，多出的 101–127 可當成護盾，吸收比賽後段疲勞與客串（−2×／−3×）扣分。"),
                    Lang::ZhCn => format!(" Mod 输出 {mv} 超过 100：满血时会截断至 100，101–127 区间用来抵消重度疲劳与客串（−2×／−3×）的扣分。"),
                    Lang::En => format!(" Modded value {mv} exceeds 100: capped at 100 when fresh, while 101–127 buffers fatigue and out-of-position (−2×/−3×) penalties."),
                    Lang::Ko => format!(" 모드 원값 {mv}(100 초과): 최상 컨디션에서는 100으로 제한되며, 101–127 구간이 피로와 비주포지션(−2×/−3×) 페널티를 완충합니다."),
                    Lang::Ja => format!(" 変更後の値 {mv} は 100 超：万全時は 100 で頭打ちになりますが、101–127 の余裕分が疲労や適性外（−2×／−3×）のペナルティを吸収します。"),
                }
            }
        }
        Cap127Tier::AvoidOver100 => match lang {
            Lang::ZhTw => format!(" 調整後數值 {mv} 超過 100：滿血時仍會截斷在 100，多出的數值還可能干擾 AI 戰術、領袖判定或換人門檻，建議壓回 100 以下。"),
            Lang::ZhCn => format!(" Mod 输出 {mv} 超过 100：满血仍会截断在 100，且超限会引发 AI 战术判定、天生领袖加成或换人时机异常，建议将上限保持在 100 以内。"),
            Lang::En => format!(" Modded value {mv} exceeds 100: capped at 100 when fresh and risks AI tactical, Born Leader, or fatigue-sub side effects — keep at 100 or below."),
            Lang::Ko => format!(" 모드 원값 {mv}(100 초과): 최상 컨디션에서는 100으로 제한되며 AI 전술·리더 판정·교체 기준이 어긋날 위험이 있어 상한 100 이하를 권장합니다."),
            Lang::Ja => format!(" 変更後の値 {mv} は 100 超：万全時は 100 で頭打ちになるうえ、AI 戦術・リーダー判定・交代基準に副作用が出るため上限 100 以下を推奨します。"),
        },
        Cap127Tier::FlatTopLowBenefit => match lang {
            Lang::ZhTw => format!(" 調整後數值 {mv} 超過 100：FM 27.2.0 滿血時會截斷在 100（外場技術不吃客串扣分，疲勞緩衝效果也有限），建議把上限壓回 100，避免高分球星卡在同個天花板。"),
            Lang::ZhCn => format!(" Mod 输出 {mv} 超过 100：FM 27.2.0 满血会直接截断到 100（外场技术本身不吃客串扣分，抗疲劳收益极低），建议将上限保持在 100，避免 16–20 分撞顶挤在一起。"),
            Lang::En => format!(" Modded value {mv} exceeds 100: capped at 100 when fresh with little fatigue buffer (outfield Technical takes no out-of-position penalty) — keep at 100 or below."),
            Lang::Ko => format!(" 모드 원값 {mv}(100 초과): 최상 컨디션에서 100으로 제한되며 피로·비주포지션 완충 이점도 적어(필드 기술은 비주포지션 페널티 면제) 상한 100을 권장합니다."),
            Lang::Ja => format!(" 変更後の値 {mv} は 100 超：万全時は 100 で頭打ちになり緩衝効果も小さいため（フィールドのテクニカルは適性外ペナルティ対象外）、上限 100 を推奨します。"),
        },
    }
}

/// Verified 5-language toast when toggling `hi = 127` vs `hi = 100` on a headroom-capable slot.
/// For `#41 Flair` (`FreshSafeOver100`), claims an active fresh boost only when `fm20_raw` lifts
/// `CF = 10` effective output above vanilla `38` (`raw >= 104`).
pub fn headroom_127_toggle_toast(id: i32, enable: bool, fm20_raw: i32, lang: Lang) -> String {
    let nm = attr_name(id, lang);
    if !enable {
        return match lang {
            Lang::ZhTw => format!("{nm} 已切回標準上限 100（20 分錨點）"),
            Lang::ZhCn => format!("{nm} 已切回标准上限 100（20 分锚点）"),
            Lang::En => format!("{nm}: switched to standard Cap 100 (Anchor 20)"),
            Lang::Ko => format!("{nm}: 표준 상한 100으로 전환 (20점 기준)"),
            Lang::Ja => format!("{nm}：標準の上限 100 に戻しました（20点基準）"),
        };
    }
    if cap127_tier(id) == Cap127Tier::FreshSafeOver100 {
        let (_, eff) = eval_flair_inline_cf10(fm20_raw);
        if eff > 38 {
            match lang {
                Lang::ZhTw => format!("{nm} 已開啟 127 滿血突破（12 分錨點，戰術自由度 ≤ 15 滿血即有感強化）"),
                Lang::ZhCn => format!("{nm} 已开启满血 127 突破（12 分锚点，战术创造自由度 ≤ 15 时满血有效）"),
                Lang::En => format!("{nm}: Fresh 127 boost enabled (Anchor 12, active up to Creative Freedom 15)"),
                Lang::Ko => format!("{nm}: 상한 127 돌파 켜짐 (12점 기준 · 전술 자유도 15 이하 시 상시 상승)"),
                Lang::Ja => format!("{nm}：上限 127 の万全突破を有効にしました（12点基準・戦術の創造性 15 以下で効果上昇）"),
            }
        } else {
            match lang {
                Lang::ZhTw => format!("{nm} 上限已放寬至 127（目前 20 分輸出 {fm20_raw}，均衡自由度為 38→{eff}；調高差距倍率讓原值達 104 以上才有滿血突破）"),
                Lang::ZhCn => format!("{nm} 已放开上限至 127（当前 20 分输出 {fm20_raw}，均衡自由度 10 下为 38→{eff}；需调高差距倍率让原值达到 104 以上才有满血提升）"),
                Lang::En => format!("{nm}: Cap 127 enabled (FM 20 reaches {fm20_raw}, balanced Creative Freedom 38→{eff}; raise Gap Multiplier so FM 20 reaches 104+ for a fresh lift)"),
                Lang::Ko => format!("{nm}: 상한 127 허용됨 (현재 FM 20 출력 {fm20_raw}, 기본 자유도 10 기준 38→{eff} · 상시 상승은 원값 104 이상 필요)"),
                Lang::Ja => format!("{nm}：上限 127 を有効化しました（現在 FM 20 出力 {fm20_raw}、創造性 10 で 38→{eff}。万全時に効果を高めるには内部値 104 以上が必要です）"),
            }
        }
    } else if id == 44 {
        match lang {
            Lang::ZhTw => format!("{nm} 已開啟 127 客串／臨場狀態護盾（12 分錨點）"),
            Lang::ZhCn => format!("{nm} 已开启 127 客串／临场状态护盾（12 分锚点）"),
            Lang::En => format!("{nm}: 127 out-of-position & morale shield enabled (Anchor 12)"),
            Lang::Ko => format!("{nm}: 127 비주포지션·상황 보정 완충 켜짐 (12점 기준)"),
            Lang::Ja => format!("{nm}：上限 127 の適性外・状況補正緩衝枠を有効にしました（12点基準）"),
        }
    } else {
        match lang {
            Lang::ZhTw => format!("{nm} 已開啟 127 抗疲勞／客串護盾（12 分錨點）"),
            Lang::ZhCn => format!("{nm} 已开启 127 抗疲劳／客串护盾（12 分锚点）"),
            Lang::En => format!("{nm}: 127 fatigue & out-of-position shield enabled (Anchor 12)"),
            Lang::Ko => format!("{nm}: 127 피로·비주포지션 완충 켜짐 (12점 기준)"),
            Lang::Ja => format!("{nm}：上限 127 の疲労・適性外緩衝枠を有効にしました（12点基準）"),
        }
    }
}

/// Compact `#41 Flair` match-state pill driven by the active FM 20 curve output.
/// Returns `(is_boosted, label)` — highlighted only when FM 20 exceeds vanilla `38` at `CF = 10`.
pub fn flair_match_state_pill(fm20_raw: i32, lang: Lang) -> (bool, String) {
    let eff = eval_flair_inline_cf10(fm20_raw).1;
    if eff > 38 {
        let pct = (eff - 38) as f64 / 38.0 * 100.0;
        let label = match lang {
            Lang::ZhTw => format!("均衡自由度 38→{eff} (+{pct:.1}%)"),
            Lang::ZhCn => format!("自由度 10 · 满血 38→{eff} (+{pct:.1}%)"),
            Lang::En => format!("Fresh Flair 38→{eff} (+{pct:.1}%)"),
            Lang::Ko => format!("기본 자유도 38→{eff} (+{pct:.1}%)"),
            Lang::Ja => format!("創造性10・万全 38→{eff} (+{pct:.1}%)"),
        };
        (true, label)
    } else {
        let label = pick(
            lang,
            "自由度 ≤15 滿血可破 100",
            "自由度 ≤15 满血可破 100",
            "Supports Fresh >100",
            "자유도≤15 상시 돌파 가능",
            "創造性15以下で万全100超可",
        )
        .to_string();
        (false, label)
    }
}

/// Primary single-button label for FM 27.2.0 Option C one-click recommended setup.
pub fn option_c_apply_button_label(lang: Lang) -> &'static str {
    pick(
        lang,
        "一鍵套用推薦設定",
        "一键应用推荐设置",
        "Apply Recommended Setup",
        "추천 설정 바로 적용",
        "おすすめ設定を一括適用",
    )
}

/// Quiet status chip shown in the Diffs popover when the active config is already aligned.
pub fn option_c_aligned_chip_label(lang: Lang) -> &'static str {
    pick(
        lang,
        "已符合 FM 27.2.0 推薦設定",
        "已符合 FM 27.2.0 推荐设置",
        "Meets FM 27.2.0 recommendations",
        "FM 27.2.0 추천 기준 충족",
        "FM 27.2.0 おすすめ設定に最適化済み",
    )
}

fn option_c_clauses(report: OptionCOptimizeReport, lang: Lang, past_tense: bool) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    let u = report.upgraded_to_127;
    let c = report.capped_to_100;
    let m = report.normalized_mixes;

    if u > 0 {
        parts.push(match lang {
            Lang::ZhTw => format!("開啟 {u} 項安全 127"),
            Lang::ZhCn => format!("开启 {u} 项安全 127 上限"),
            Lang::En => {
                let verb = if past_tense { "enabled" } else { "enable" };
                let unit = if u == 1 { "attribute" } else { "attributes" };
                format!("{verb} safe 127 on {u} {unit}")
            }
            Lang::Ko => format!("{u}개 안전 127 상한 활성화"),
            Lang::Ja => format!("安全な 127 枠を {u} 項目で有効化"),
        });
    }
    if c > 0 {
        parts.push(match lang {
            Lang::ZhTw => format!("將 {c} 項調回安全 100"),
            Lang::ZhCn => format!("将 {c} 项调回上限 100"),
            Lang::En => {
                let verb = if past_tense { "capped" } else { "cap" };
                let unit = if c == 1 { "attribute" } else { "attributes" };
                format!("{verb} {c} {unit} to 100")
            }
            Lang::Ko => format!("{c}개 항목 상한 100 보정"),
            Lang::Ja => format!("{c} 項目を上限 100 へ調整"),
        });
    }
    if m > 0 {
        parts.push(match lang {
            Lang::ZhTw => format!("修正 {m} 項融合比例總和"),
            Lang::ZhCn => format!("修正 {m} 项融合比例误差"),
            Lang::En => {
                let verb = if past_tense { "fixed" } else { "fix" };
                let noun = if m == 1 { "mix total" } else { "mix totals" };
                format!("{verb} {m} {noun}")
            }
            Lang::Ko => format!("{m}개 연계 비율 합계 보정"),
            Lang::Ja => format!("{m} 項目の連動比率のずれを補正"),
        });
    }

    let sep = pick(lang, "、", "、", ", ", ", ", "、");
    parts.join(sep)
}

/// Concise plain-language 5-language summary for the single-button Option C optimization banner.
/// Dynamically names only non-zero actions in `report`.
pub fn option_c_preview_summary(report: OptionCOptimizeReport, lang: Lang) -> String {
    if report.is_empty() {
        return option_c_aligned_chip_label(lang).to_string();
    }
    let joined = option_c_clauses(report, lang, false);
    match lang {
        Lang::ZhTw => format!("可依 FM 27.2.0 自動最佳化：{joined}（保留全部融合設定）"),
        Lang::ZhCn => format!("可按 FM 27.2.0 自动优化：{joined}（保留全部融合规则）"),
        Lang::En => format!("FM 27.2.0 setup ready: {joined} (keeps all mixes)"),
        Lang::Ko => format!("FM 27.2.0 자동 최적화 가능: {joined} (모든 연계 설정 유지)"),
        Lang::Ja => format!("FM 27.2.0 向けに一括最適化できます：{joined}（連動設定はすべて維持）"),
    }
}

/// Crisp 5-language toast shown after clicking `Apply Recommended Setup`.
pub fn option_c_applied_toast(report: OptionCOptimizeReport, lang: Lang) -> String {
    let joined = option_c_clauses(report, lang, true);
    match lang {
        Lang::ZhTw => format!("已套用 FM 27.2.0 推薦設定：{joined}（保留全部融合設定，按 Ctrl+Z 可復原）"),
        Lang::ZhCn => format!("已应用 FM 27.2.0 推荐设置：{joined}（已保留全部融合规则，按 Ctrl+Z 可撤销）"),
        Lang::En => format!("Applied FM 27.2.0 recommended setup: {joined} (mixes kept; Ctrl+Z to undo)"),
        Lang::Ko => format!("FM 27.2.0 추천 설정 적용 완료: {joined} (모든 연계 설정 유지, Ctrl+Z로 되돌리기)"),
        Lang::Ja => format!("FM 27.2.0 おすすめ設定を適用しました：{joined}（連動設定は維持・Ctrl+Z で元に戻せます）"),
    }
}

/// Plain-language note shown inside the Import Preview card when applying will auto-optimize.
pub fn option_c_import_preview_note(report: OptionCOptimizeReport, lang: Lang) -> String {
    let joined = option_c_clauses(report, lang, false);
    match lang {
        Lang::ZhTw => format!("套用時將自動依 FM 27.2.0 最佳化：{joined}（保留全部融合設定，匯入後按 Ctrl+Z 可還原原始檔）"),
        Lang::ZhCn => format!("应用时将自动按 FM 27.2.0 优化：{joined}（保留全部融合规则，导入后按 Ctrl+Z 可恢复原始文件）"),
        Lang::En => format!("Auto-adjusts for FM 27.2.0 on import: {joined} (keeps all mixes; Ctrl+Z reverts to raw file)"),
        Lang::Ko => format!("적용 시 FM 27.2.0 기준으로 자동 최적화됩니다: {joined} (모든 연계 설정 유지, Ctrl+Z로 원본 복원)"),
        Lang::Ja => format!("読み込み時に FM 27.2.0 向けへ自動最適化します：{joined}（連動設定は維持・Ctrl+Z で元のファイルに戻せます）"),
    }
}

/// Crisp 5-language toast shown when an external import is committed and auto-optimized per FM 27.2.0.
pub fn option_c_import_toast(
    lang: Lang,
    name: &str,
    ch: usize,
    ru: usize,
    report: OptionCOptimizeReport,
    saved_total: Option<usize>,
) -> String {
    let joined = option_c_clauses(report, lang, true);
    match (lang, saved_total) {
        (Lang::ZhTw, Some(total)) => format!(
            "已匯入並存入「{name}」（共 {total} 個方案），同時依 FM 27.2.0 自動最佳化：{joined}（保留全部融合設定，按 Ctrl+Z 可還原原始匯入檔）"
        ),
        (Lang::ZhTw, None) => format!(
            "已匯入「{name}」（{ch} 個通道、{ru} 條規則），並依 FM 27.2.0 自動最佳化：{joined}（保留全部融合設定，按 Ctrl+Z 可還原原始匯入檔）"
        ),
        (Lang::ZhCn, Some(total)) => format!(
            "已导入并存入“{name}”（共 {total} 个方案），同时按 FM 27.2.0 自动优化：{joined}（已保留全部融合规则，按 Ctrl+Z 可恢复原始导入文件）"
        ),
        (Lang::ZhCn, None) => format!(
            "已导入“{name}”全部规则（{ch} 个通道、{ru} 条规则），同时按 FM 27.2.0 自动优化：{joined}（已保留全部融合规则，按 Ctrl+Z 可恢复原始导入文件）"
        ),
        (Lang::En, Some(total)) => format!(
            "Imported & saved \"{name}\" ({total} total) with FM 27.2.0 setup: {joined} (mixes kept; Ctrl+Z reverts to raw file)"
        ),
        (Lang::En, None) => format!(
            "Imported \"{name}\" ({}) with FM 27.2.0 setup: {joined} (mixes kept; Ctrl+Z reverts to raw file)",
            crate::copy_app::en_channels_rules(ch, ru)
        ),
        (Lang::Ko, Some(total)) => format!(
            "\"{name}\" 가져오기 및 저장 완료 (총 {total}개 프리셋) · FM 27.2.0 자동 최적화 적용: {joined} (모든 연계 설정 유지, Ctrl+Z로 원본 복원)"
        ),
        (Lang::Ko, None) => format!(
            "\"{name}\" 전체 규칙({ch}개 채널, {ru}개 규칙)을 가져와 FM 27.2.0 기준으로 자동 최적화했습니다: {joined} (모든 연계 설정 유지, Ctrl+Z로 원본 복원)"
        ),
        (Lang::Ja, Some(total)) => format!(
            "「{name}」を読み込んで保存し（計 {total} 件）、FM 27.2.0 向けに自動最適化しました：{joined}（連動設定は維持・Ctrl+Z で元のファイルに戻せます）"
        ),
        (Lang::Ja, None) => format!(
            "「{name}」の全ルール（{ch}ch・{ru}ルール）を読み込み、FM 27.2.0 向けに自動最適化しました：{joined}（連動設定は維持・Ctrl+Z で元のファイルに戻せます）"
        ),
    }
}

/// Crisp 5-language toast shown when applying a legacy/unoptimized saved profile automatically
/// applies FM 27.2.0 Option C recommendations.
pub fn option_c_profile_applied_toast(
    lang: Lang,
    name: &str,
    report: OptionCOptimizeReport,
) -> String {
    let joined = option_c_clauses(report, lang, true);
    match lang {
        Lang::ZhTw => format!(
            "已套用方案「{name}」並自動依 FM 27.2.0 推薦設定最佳化：{joined}（保留全部融合比例，按 Ctrl+Z 可還原原始存檔，或點「更新此方案」覆寫保存）"
        ),
        Lang::ZhCn => format!(
            "已应用方案“{name}”并自动按 FM 27.2.0 推荐设置优化：{joined}（已保留全部融合比例，按 Ctrl+Z 可恢复原始存档，或点“更新此方案”覆盖保存）"
        ),
        Lang::En => format!(
            "Applied profile \"{name}\" with FM 27.2.0 recommended setup: {joined} (mixes kept; Ctrl+Z reverts to saved copy, or click Update to save)"
        ),
        Lang::Ko => format!(
            "프리셋 \"{name}\" 적용 및 FM 27.2.0 추천 설정 자동 최적화: {joined} (모든 연계 비율 유지, Ctrl+Z로 저장 원본 복원 또는 '덮어쓰기'로 저장)"
        ),
        Lang::Ja => format!(
            "プリセット「{name}」を適用し FM 27.2.0 おすすめ設定へ自動最適化しました：{joined}（連動比率は維持・Ctrl+Z で保存元の設定に戻すか「更新」で上書き保存）"
        ),
    }
}

/// Verified 5-language alert / info box below the gap slider in the workbench left control column.
pub fn attr_controls_guard_note(
    id: i32,
    remap: Option<RemapRule>,
    fm20_raw: i32,
    ch_capped_top: bool,
    lang: Lang,
) -> Option<(AttrBadgeTone, String)> {
    let hi = remap.map(|r| r.hi).unwrap_or(ENGINE_MAX_RAW);
    let lo = remap.map(|r| r.lo).unwrap_or(1);

    if is_foot_attr(id) && (hi > ENGINE_MAX_RAW || lo < 1) {
        return Some((
            AttrBadgeTone::Danger,
            pick(
                lang,
                "紅線警告：左／右腳必須鎖在 1–100。超過 100 會反轉切入角度，還會讓慣用腳轉身權重變負；低於 1 則會使踢球球速係數變負，並把客串扣分放大到 2.44 倍。",
                "高风险警告：左／右脚必须保持在 1–100 之间。超过 100 会反转内切角度并让惯用脚转身权重变负；低于 1 会导致踢球初速变负，并把客串惩罚放大到 2.44 倍。",
                "Danger: keep Left/Right Foot strictly within 1–100. Values above 100 invert cut-in angles and flip strong-foot turn bias negative; values below 1 cause negative kick speed and 2.44× out-of-position penalties.",
                "위험: 양발은 반드시 1–100 범위로 유지하세요. 100을 넘기면 컷인 각도 반전과 주발 회전 가중치 음수화를, 1 미만은 음수 킥 속도와 2.44배 비주포지션 페널티를 일으킵니다.",
                "危険：左足・右足は必ず 1–100 に収めてください。100 を超えるとカットイン角度の反転や利き足ターンの異常を招き、1 未満ではキック速度のマイナス化や 2.44 倍の適性外ペナルティが発生します。",
            )
            .to_string(),
        ));
    }
    if is_pcg32_negative_hazard(id) && lo < 0 {
        return Some((
            AttrBadgeTone::Danger,
            pick(
                lang,
                "紅線警告：穩定／大賽發揮不可設負數。負數會搞壞賽前狀態擲骰，幾乎場場嚴重失常並拖累全場發揮。",
                "高风险警告：稳定与大赛发挥不能设为负数（下限 < 0）。负数会破坏赛前状态掷骰，导致几乎场场触发重度失常惩罚。",
                "Danger: never set Consistency or Important Matches below 0. Negative values break the pre-match form roll, causing severe off-day penalties in nearly every match.",
                "위험: 꾸준함·중요 경기는 0 미만으로 설정하지 마세요. 음수를 넣으면 경기 전 기복 판정이 망가져 거의 매 경기 심각한 부진 페널티가 걸립니다.",
                "危険：継続性・重要な試合の下限を 0 未満にしないでください。試合前の調子判定が壊れ、ほぼ毎試合で重い不調ペナルティが発生します。",
            )
            .to_string(),
        ));
    }
    if is_born_leader_window(id) && hi >= 102 {
        return Some((
            AttrBadgeTone::Danger,
            pick(
                lang,
                "紅線警告：上限達 102 以上會掉出 97–101 的「天生領袖」區間，失去領袖判定並讓場邊喊話士氣反轉（意志力還會延後 AI 疲勞換人）。建議壓回 100 以下。",
                "高风险警告：上限 ≥ 102 会掉出 97–101 天生领袖区间，导致失去领袖加成并引发场边喊话士气反转（意志力超限还会推迟 AI 疲劳换人）。建议将上限保持在 100 以内。",
                "Danger: setting the cap to 102+ leaves the 97–101 Born Leader window, stripping Born Leader status and reversing touchline shout morale (Determination also delays AI fatigue subs). Keep at 100 or below.",
                "위험: 상한이 102 이상이면 97–101 타고난 리더 구간을 벗어나 리더 판정이 사라지고 터치라인 외침의 사기 반응이 뒤집힙니다(승부욕은 AI 피로 교체도 늦어집니다). 상한 100 이하를 권장합니다.",
                "危険：上限を 102 以上にすると 97–101 の「生粋のリーダー」範囲から外れ、リーダー判定が消えて声掛け時の士気反応が反転します（意志の強さは AI の疲労交代も遅れます）。上限 100 以下を推奨します。",
            )
            .to_string(),
        ));
    }
    if cap127_tier(id) == Cap127Tier::AvoidOver100 && hi > ENGINE_MAX_RAW && !is_born_leader_window(id) {
        if id == 53 {
            return Some((
                AttrBadgeTone::Danger,
                pick(
                    lang,
                    "紅線警告：速度超過 100 在滿血時仍會截斷在 100，但 AI 戰術計算直接讀取後會出現高達 4 倍的平方失真（36→144）。建議壓回 100 以下。",
                    "高风险警告：速度超过 100 在满血仍会截断在 100，但 AI 战术判定会直接读取原始值并引发最高 4 倍的平方失真（36→144）。建议将上限保持在 100 以内。",
                    "Danger: Pace over 100 still caps at 100 when fresh, while AI tactical checks suffer up to 4× squared distortion (36→144). Keep at 100 or below.",
                    "위험: 주력이 100을 넘어도 최상 컨디션에서는 100으로 제한되며, AI 전술 직접 판정이 최대 4배 제곱 왜곡(36→144)됩니다. 상한 100 이하를 권장합니다.",
                    "危険：スピードは 100 を超えても万全時は 100 で頭打ちになり、AI 戦術の直接判定だけが最大 4 倍（36→144）に大きく歪みます。上限 100 以下を推奨します。",
                )
                .to_string(),
            ));
        }
        return Some((
            AttrBadgeTone::Danger,
            pick(
                lang,
                "警告：FM 27.2.0 滿血時會截斷在 100，超過 100 反而會拉偏身體對抗、傷病預警或 AI 疲勞換人門檻。建議點「一鍵套用推薦設定」調回 100。",
                "警告：FM 27.2.0 满血时会截断在 100，且此项超限会打乱身体对抗、伤病预警或 AI 疲劳换人时机。建议点击“一键应用推荐设置”将上限调回 100。",
                "Warning: FM 27.2.0 caps fresh ratings at 100, and values over 100 skew physical limits, injury warnings, or AI sub timing. Keep at 100 or below.",
                "경고: FM 27.2.0은 최상 컨디션에서 100으로 제한되며, 100을 넘기면 신체 물리·부상 경고·AI 교체 기준이 어긋납니다. 상한 100 이하를 권장합니다.",
                "警告：FM 27.2.0 では万全時に 100 で頭打ちになり、100 超はフィジカル挙動・負傷警戒・AI の交代基準をずらします。「おすすめ設定を一括適用」で上限 100 に戻すことを推奨します。",
            )
            .to_string(),
        ));
    }
    if cap127_tier(id) == Cap127Tier::FreshSafeOver100 && hi > ENGINE_MAX_RAW {
        let eff = eval_flair_inline_cf10(fm20_raw).1;
        if eff > 38 {
            let pct = (eff - 38) as f64 / 38.0 * 100.0;
            let msg = if hi == 127 {
                match lang {
                    Lang::ZhTw => format!("已開啟 127 滿血突破：目前 20 分輸出 {fm20_raw}，均衡自由度下滿血由 38→{eff}（+{pct:.1}%；戰術自由度 ≤ 15 皆有效，且安全壓在危險上限之下）。"),
                    Lang::ZhCn => format!("已开启满血 127 突破（上限 127）：当前曲线 20 分输出 {fm20_raw}，均衡自由度（10）下满血提升 38→{eff}（+{pct:.1}%；战术创造自由度 ≤ 15 均有效，且安全低于危险上限）。"),
                    Lang::En => format!("Fresh 127 active: FM 20 reaches {fm20_raw}, lifting balanced Creative Freedom from 38→{eff} (+{pct:.1}%; works up to Creative Freedom 15, safely below the engine limit)."),
                    Lang::Ko => format!("상한 127 돌파 적용 중: 현재 곡선 FM 20 출력 {fm20_raw}, 기본 전술 자유도(10) 기준 38→{eff}(+{pct:.1}%, 자유도 15 이하에서 위험 한계 아래로 안전 동작)."),
                    Lang::Ja => format!("万全 127 突破が有効（上限 127）：現在のカーブは FM 20 で {fm20_raw} を出力し、戦術の創造性 10 の万全時でも 38→{eff}（+{pct:.1}%）へ伸びます（創造性 15 以下で安全に有効）。"),
                }
            } else {
                match lang {
                    Lang::ZhTw => format!("目前沿用匯入上限 {hi}：20 分輸出 {fm20_raw}，均衡自由度下滿血為 38→{eff}（+{pct:.1}%）；可點上方「上限 127」拉滿，或切回「上限 100」。"),
                    Lang::ZhCn => format!("当前为导入上限 {hi}：20 分输出 {fm20_raw}，均衡自由度（10）下满血提升 38→{eff}（+{pct:.1}%）；可点击上方“上限 127”扩至 127，或切回“上限 100”。"),
                    Lang::En => format!("Imported cap {hi} active: FM 20 reaches {fm20_raw} (balanced Creative Freedom 38→{eff}, +{pct:.1}%). Click Cap 127 above for full lift, or Cap 100 for standard."),
                    Lang::Ko => format!("가져온 상한 {hi} 적용 중: FM 20 출력 {fm20_raw}(기본 자유도 10 기준 38→{eff}, +{pct:.1}%). 위 '상한 127'로 확장하거나 '상한 100'으로 전환할 수 있습니다."),
                    Lang::Ja => format!("読み込み時の上限 {hi} を適用中：FM 20 出力 {fm20_raw}（戦術の創造性 10 の万全時 38→{eff}・+{pct:.1}%）。上の「上限 127」で 127 まで広げるか、「上限 100」に戻せます。"),
                }
            };
            return Some((AttrBadgeTone::FreshGreen, msg));
        }
        let msg = if hi < 104 {
            match lang {
                Lang::ZhTw => format!("目前匯入上限 {hi} 低於 104（FM 20 僅輸出 {fm20_raw}，均衡自由度為 38→{eff}）；請點上方「上限 127」並調高「差距倍率」讓 FM 20 達 104 以上，滿血才會有實際突破。"),
                Lang::ZhCn => format!("当前导入上限 {hi} 低于 104（FM 20 仅输出 {fm20_raw}，均衡自由度 10 下为 38→{eff}）；请先点击上方“上限 127”并调高“差距倍率”让 FM 20 达到 104 以上，才会有满血提升。"),
                Lang::En => format!("Imported cap {hi} is below 104 (FM 20 reaches {fm20_raw}, balanced Creative Freedom 38→{eff}). Click Cap 127 above and raise Gap Multiplier so FM 20 reaches 104+ for a fresh lift."),
                Lang::Ko => format!("가져온 상한 {hi}가 104 미만입니다(FM 20 출력 {fm20_raw}, 기본 자유도 10 기준 38→{eff}). 상시 상승 효과를 보려면 위 '상한 127'을 켜고 FM 20 출력이 104 이상이 되도록 격차 배율을 높이세요."),
                Lang::Ja => format!("読み込み時の上限 {hi} は 104 未満です（FM 20 出力 {fm20_raw}、創造性 10 で 38→{eff}）。万全時に効果を高めるには上の「上限 127」を選び、FM 20 が 104 以上になるよう実力差倍率を上げてください。"),
            }
        } else {
            match lang {
                Lang::ZhTw => format!("上限已放寬至 {hi}（戰術自由度 ≤ 15 可安全破 100），但目前曲線在 FM 20 僅輸出 {fm20_raw}（均衡自由度為 38→{eff}）；請調高「差距倍率」讓 FM 20 達 104 以上，滿血才會有實際突破。"),
                Lang::ZhCn => format!("已放开上限至 {hi}（战术创造自由度 ≤ 15 时可安全超 100），但当前曲线在 FM 20 仅输出 {fm20_raw}（均衡自由度 10 下为 38→{eff}）；需调高“差距倍率”让 FM 20 达到 104 以上，才会有满血提升。"),
                Lang::En => format!("Cap {hi} is allowed (safe above 100 up to Creative Freedom 15), but the current curve reaches {fm20_raw} at FM 20 (balanced Creative Freedom 38→{eff}). Raise Gap Multiplier so FM 20 reaches 104+ for a fresh lift."),
                Lang::Ko => format!("상한 {hi} 허용됨(전술 자유도 15 이하에서 100 초과 안전). 다만 현재 곡선은 FM 20 출력이 {fm20_raw}(기본 자유도 10 기준 38→{eff})에 머무르므로, 상시 상승 효과를 보려면 FM 20 출력이 104 이상이 되도록 격차 배율을 높이세요."),
                Lang::Ja => format!("上限 {hi} は許可されています（戦術の創造性 15 以下なら 100 超も安全）が、現在のカーブでは FM 20 が {fm20_raw}（創造性 10 で 38→{eff}）止まりです。万全時に効果を高めるには FM 20 が 104 以上になるよう実力差倍率を上げてください。"),
            }
        };
        return Some((AttrBadgeTone::HeadroomBlue, msg));
    }
    if cap127_tier(id) == Cap127Tier::HeadroomRecommended && hi > ENGINE_MAX_RAW {
        let msg = if id == 44 {
            if hi == 127 {
                pick(
                    lang,
                    "已開啟 127 護盾（12 分錨點）：滿血時截斷在 100，101–127 這段專門吸收客串（−2×）與士氣、壓力、緊張等臨場扣分，讓 18／19／20 分球星在客串或逆境時依然拉開差距。",
                    "已开启 127 护盾（12 分锚点）：满血时仍按 100 封顶，101–127 区间专门抵消客串（−2×）与士气、压力、紧张等临场扣分，让 18／19／20 分球星在客串或逆境下依然能拉开差距。",
                    "127 Shield active (Anchor 12): fresh ratings cap at 100 while 101–127 absorbs out-of-position (−2×) and morale, stress, or nerves penalties, keeping ratings 18–20 distinct under pressure.",
                    "127 완충 활성화(12점 기준): 최상 컨디션에서는 100으로 제한되며, 101–127 구간이 −2× 비주포지션 페널티와 사기·압박·긴장 감점을 완충해 18·19·20점 격차를 지켜줍니다.",
                    "127 緩衝枠が有効（12点基準）：万全時は 100 で頭打ちになりますが、101–127 の余裕分が −2× の適性外ペナルティや士気・重圧・緊張による減点を吸収し、18・19・20 点の差を保ちます。",
                )
                .to_string()
            } else {
                match lang {
                    Lang::ZhTw => format!("目前沿用匯入護盾上限 {hi}（12 分錨點，101–{hi} 可吸收客串與臨場狀態扣分）；可點上方「上限 127」開滿護盾，或切回「上限 100」。"),
                    Lang::ZhCn => format!("当前为导入护盾上限 {hi}（12 分锚点，101–{hi} 用来抵消客串与临场状态扣分）；可点击上方“上限 127”扩至完整 101–127 护盾，或切回“上限 100”。"),
                    Lang::En => format!("Imported shield cap {hi} active (Anchor 12; 101–{hi} buffers out-of-position and morale/nerves drops). Click Cap 127 above for full protection, or Cap 100 for standard."),
                    Lang::Ko => format!("가져온 완충 상한 {hi} 적용 중(12점 기준 · 101–{hi} 구간 비주포지션·상황 감점 완충): 위 '상한 127'로 101–127 전체 완충을 켜거나 '상한 100'으로 전환할 수 있습니다."),
                    Lang::Ja => format!("読み込み時の緩衝上限 {hi} を適用中（12点基準・101–{hi} で適性外と状況補正を緩衝）：上の「上限 127」で 101–127 全体を使うか、「上限 100」に戻せます。"),
                }
            }
        } else if hi == 127 {
            pick(
                lang,
                "已開啟 127 護盾（12 分錨點）：滿血時截斷在 100，101–127 這段專門吸收比賽後段疲勞與客串（−2×／−3×）扣分，讓 18／19／20 分球星在體力下滑時依然拉開差距。",
                "已开启 127 护盾（12 分锚点）：满血时仍按 100 封顶，101–127 区间专门抵消比赛中重度疲劳与客串（−2×／−3×）扣分，让 18／19／20 分球星在体能下降或客串时依然能拉开差距。",
                "127 Shield active (Anchor 12): fresh ratings cap at 100 while 101–127 absorbs heavy fatigue and out-of-position (−2×/−3×) penalties, keeping ratings 18–20 distinct late in matches.",
                "127 완충 활성화(12점 기준): 최상 컨디션에서는 100으로 제한되며, 101–127 구간이 피로와 −2×/−3× 비주포지션 페널티를 완충해 18·19·20점 격차를 지켜줍니다.",
                "127 緩衝枠が有効（12点基準）：万全時は 100 で頭打ちになりますが、101–127 の余裕分が重い疲労や −2×／−3× の適性外ペナルティを吸収し、18・19・20 点の差を保ちます。",
            )
            .to_string()
        } else {
            match lang {
                Lang::ZhTw => format!("目前沿用匯入護盾上限 {hi}（12 分錨點，101–{hi} 可吸收疲勞與客串扣分）；可點上方「上限 127」開滿護盾，或切回「上限 100」。"),
                Lang::ZhCn => format!("当前为导入护盾上限 {hi}（12 分锚点，101–{hi} 用来抵消重度疲劳与客串扣分）；可点击上方“上限 127”扩至完整 101–127 护盾，或切回“上限 100”。"),
                Lang::En => format!("Imported shield cap {hi} active (Anchor 12; 101–{hi} buffers fatigue and out-of-position drops). Click Cap 127 above for full protection, or Cap 100 for standard."),
                Lang::Ko => format!("가져온 완충 상한 {hi} 적용 중(12점 기준 · 101–{hi} 구간 완충): 위 '상한 127'로 101–127 전체 완충을 켜거나 '상한 100'으로 전환할 수 있습니다."),
                Lang::Ja => format!("読み込み時の緩衝上限 {hi} を適用中（12点基準・101–{hi} で疲労と適性外を緩衝）：上の「上限 127」で 101–127 全体を使うか、「上限 100」に戻せます。"),
            }
        };
        return Some((AttrBadgeTone::HeadroomBlueActive, msg));
    }
    if ch_capped_top && cap127_tier(id) == Cap127Tier::FlatTopLowBenefit {
        return Some((
            AttrBadgeTone::FlatTopAmber,
            pick(
                lang,
                "FM 27.2.0 滿血時會直接截斷在 100，高分球星會全卡在同個天花板（外場技術不吃客串扣分，疲勞掉幅也極淺）；建議把上限壓回 100，保住 16–20 分的層次差距。",
                "FM 27.2.0 满血时会直接截断在 100，导致高分撞顶（外场技术本身不吃客串扣分、疲劳衰减也很小）；建议将上限设回 100，保住 16–20 分的梯度差距。",
                "FM 27.2.0 caps fresh ratings at 100 with little fatigue buffer (outfield Technical takes no out-of-position penalty), bunching top ratings together. Keep at 100 or below so 16–20 stay distinct.",
                "FM 27.2.0은 최상 컨디션에서 100으로 제한해 상위 구간이 평탄화됩니다(필드 기술은 비주포지션 페널티 면제 · 피로 영향도 미미). 16–20점 구분을 살리려면 상한 100 이하를 권장합니다.",
                "FM 27.2.0 では万全時に 100 で頭打ちとなり、FM 16–20 の差が潰れます（フィールドのテクニカルは適性外ペナルティ対象外で疲労減衰も軽微）。差を保つため上限 100 以下を推奨します。",
            )
            .to_string(),
        ));
    }
    None
}

/// Concise 5-language verified FM 27.2.0 engine notes for Dossier Card 2, driven by `fm27_tuner_core`.
pub fn dossier_engine_notes(id: i32, lang: Lang) -> Vec<(AttrBadgeTone, String)> {
    let mut notes: Vec<(AttrBadgeTone, String)> = Vec::new();

    if id == 41 {
        notes.push((
            AttrBadgeTone::FreshGreen,
            pick(
                lang,
                "全遊戲唯一滿血超過 100 仍有效的屬性：引擎先折半再加戰術創造自由度（自由度 ≤ 15 滿血就有效；均衡自由度下 38→44、+15.8%，花式過人觸發率 16.25%→21.57%），並安全封頂在 50。",
                "全游戏唯一满血超 100 仍有效的属性：引擎会先将原值折半再加战术创造自由度（自由度 ≤ 15 均有提升；均衡自由度 10 下满血 38→44、+15.8%，花式过人触发资格从 16.25% 升至 21.57%），实战输出安全封顶在 50，远离危险上限。",
                "Only attribute that boosts above 100 when fresh: halved before adding Creative Freedom (up to Creative Freedom 15; balanced tactics lift 38→44, +15.8%, and trick-duel rate 16.25%→21.57%), safely capped at 50.",
                "최상 컨디션에서도 100 초과가 실질 적용되는 유일한 능력치: 원값을 절반으로 나눈 뒤 전술 창의성 자유도를 더합니다(자유도 15 이하에서 실효 상승 · 기본 자유도 10 기준 38→44, +15.8%, 개인기 돌파 자격 16.25%→21.57%). 엔진 상한 50으로 안전하게 유지됩니다.",
                "万全時でも 100 超が効く唯一の能力：内部値を半分にして戦術の創造性を加算するため、創造性 15 以下なら万全時でも 38→44（+15.8%、トリック突破の判定率 16.25%→21.57%）へ伸び、上限 50 内に安全に収まります。",
            )
            .to_string(),
        ));
    }

    if is_foot_attr(id) {
        notes.push((
            AttrBadgeTone::Danger,
            pick(
                lang,
                "雙腳必須鎖在 1–100：雖然不受 100 截斷限制，但 102 以上會反轉切入角度、122 以上會讓慣用腳轉身權重變負（−0.30×）並倒轉客串扣分；低於 1 則會讓踢球球速係數變負（−0.14×），還把客串扣分放大 2.44 倍。",
                "双脚必须锁在 1–100：虽然不受引擎 100 上限截断，但达到 102 会反转内切角度，达到 122 会让惯用脚转身权重变负（−0.30×）并反转客串惩罚；低于 1 则会导致踢球初速变负（−0.14×），并把客串惩罚放大到 2.44 倍。",
                "Must stay 1–100: feet bypass the 100 cap, but 102+ inverts cut-in angles, 122+ flips strong-foot turn bias negative (−0.30×) and inverts out-of-position penalties, while values below 1 cause negative kick speed (−0.14×) and 2.44× out-of-position penalties.",
                "양발 1–100 필수 유지: 기본 상한에서 제외되지만 102 이상은 컷인 각도 반전, 122 이상은 주발 회전 가중치 음수화(−0.30×)와 비주포지션 페널티 반전을, 1 미만은 음수 킥 속도(−0.14×)와 2.44배 비주포지션 페널티 증폭을 일으킵니다.",
                "両足は 1–100 厳守：上限 100 の対象外ですが、102 以上でカットイン角度が反転し、122 以上で利き足ターンの重みが負（−0.30×）になり適性外ペナルティも反転します。1 未満ではキック速度のマイナス化（−0.14×）と 2.44 倍の適性外ペナルティが発生します。",
            )
            .to_string(),
        ));
    }

    if is_born_leader_window(id) {
        notes.push((
            AttrBadgeTone::Danger,
            pick(
                lang,
                "97–101「天生領袖」區間：上限達 102 以上會失去領袖判定，並讓場邊喊話士氣反轉（意志力超過 100 還會讓 AI 疲勞換人延後 7.2%）。",
                "97–101 天生领袖区间：达到 102 以上会失去天生领袖判定，并引发场边喊话士气剧烈反转（意志力超过 100 还会把 AI 疲劳换人推迟 7.2%）。",
                "97–101 Born Leader window: values at 102+ strip Born Leader status and reverse touchline shout morale swings (Determination over 100 also delays AI fatigue subs by 7.2%).",
                "97–101 타고난 리더 구간: 102 이상이 되면 리더 판정이 사라지고 터치라인 외침의 사기 반응이 뒤집힙니다(승부욕 100 초과는 AI 피로 교체 기준도 7.2% 늦춤).",
                "「生粋のリーダー」判定範囲（97–101）：102 以上にするとリーダー判定が消え、タッチラインからの声掛け時の士気反応が反転します（意志の強さ 100 超は AI の疲労交代も 7.2% 遅れます）。",
            )
            .to_string(),
        ));
    }

    if is_pcg32_negative_hazard(id) {
        notes.push((
            AttrBadgeTone::Danger,
            pick(
                lang,
                "賽前狀態擲骰不設上下限：絕對不可設負數（低於 0 會搞壞擲骰，幾乎場場嚴重失常）；超過 100 也會繞過上限直接改寫失常機率。",
                "赛前状态掷骰不设上下限：严禁设为负数（低于 0 会破坏掷骰，导致几乎场场重度失常），超过 100 也会直接跳过上限截断影响状态波动。",
                "Uncapped pre-match form roll: negative values break the roll and cause severe off-day penalties in nearly every match, while values above 100 also bypass the 100 cap.",
                "경기 전 기복 판정(상하한 제한 없음): 음수(< 0)를 넣으면 기복 판정이 망가져 거의 매 경기 심각한 부진 페널티가 걸리며, 100 초과 값도 그대로 반영됩니다.",
                "試合前の調子判定（上下限なし）：0 未満にすると調子判定が壊れ、ほぼ毎試合で重い不調ペナルティが発生します。100 超もそのまま参照されます。",
            )
            .to_string(),
        ));
    }

    if has_preclamp_plus20(id) {
        if id == 44 {
            notes.push((
                AttrBadgeTone::HeadroomBlue,
                pick(
                    lang,
                    "雖不受第一關預壓縮與疲勞影響，但仍吃 −2× 客串扣分，以及士氣、壓力、狀態、緊張與傷病 5 項臨場修正（高士氣情境另會在上限前額外 +20，支援 127 護盾）。",
                    "虽然不受第一关预压缩和疲劳影响，但仍会吃 −2× 客串扣分以及士气／压力／状态／紧张／伤病等 5 项临场修正（另有一条截断前 +20 辅助分支，支持开启 127 护盾）。",
                    "Skips category compression and fatigue, but still takes −2× out-of-position penalties plus 5 soft modifiers (morale, stress, form, nerves, injury) and a conditional +20 high-motivation bonus (supports 127 Shield).",
                    "1단계 사전 압축과 피로 차감은 면제되지만 −2× 비주포지션 페널티와 사기·압박·폼·긴장·부상 보정을 받으며, 조건부 +20 가산 경로도 있습니다(127 완충 지원).",
                    "事前圧縮と疲労の影響は受けませんが、−2× の適性外ペナルティと 5 種の補正（士気・ストレス・調子・緊張・負傷）を受けます（条件付きで上限前 +20 補正あり、127 緩衝枠に対応）。",
                )
                .to_string(),
            ));
        } else if id == 60 {
            notes.push((
                AttrBadgeTone::HeadroomBlue,
                pick(
                    lang,
                    "平時不會預設 +20，而是依場上士氣高低動態微調；只有與工作投入共用的高士氣情境，才會在套用上限前額外 +20。",
                    "常规判定不会默认 +20，而是根据场上士气与斗志做温和修正；只有在高昂斗志触发与工作投入共用的特殊分支时，才会在截断前额外 +20。",
                    "Normally applies only soft motivation scaling; the +20 pre-cap bonus triggers only on high-motivation checks shared with Work Rate.",
                    "기본 계산에서는 무조건 +20이 붙지 않고 경기 의욕에 따른 완만한 보정만 적용되며, 활동량과 함께 쓰이는 높은 의욕 조건에서만 상한 제한 전 +20이 추가됩니다.",
                    "通常時は無条件の +20 補正はなく、試合中のモチベーションに応じた穏やかな補正のみかかります。上限前の +20 補正は、運動量と共通する高モチベーション時の条件でのみ発動します。",
                )
                .to_string(),
            ));
        } else {
            notes.push((
                AttrBadgeTone::HeadroomBlue,
                pick(
                    lang,
                    "套用上限前自帶 +20：引擎會先加 20 再截斷在 100，所以滿血狀態下 16 分（原始值 80）就已經觸頂。",
                    "截断前自带 +20 加成：引擎会在 100 上限截断前先加 20，因此满血状态下原始值达到 80（界面 16 分）就已到顶。",
                    "Pre-cap +20 bonus: adds +20 before the 100 ceiling, so rating 16 (raw 80) already hits max when fresh.",
                    "상한 전 +20 보정: 100 상한을 적용하기 전에 +20을 먼저 더하므로 최상 컨디션 기준 원값 80(16점)에서 이미 상한에 도달합니다.",
                    "上限前 +20 補正：上限 100 の前に +20 が加算されるため、万全時は内部値 80（FM 16）の時点で頭打ちになります。",
                )
                .to_string(),
            ));
        }
    }

    if id == 52 {
        notes.push((
            AttrBadgeTone::HeadroomBlue,
            pick(
                lang,
                "耐力同樣會吃身體類的士氣與戰術熟悉度修正，並以 (122 − 耐力) ÷ 100 控制全場 13 處體力消耗。",
                "耐力仍受身体类士气与战术熟悉度修正（并非无修正），并按 (122 − 耐力) ÷ 100 决定全场 13 处体能消耗倍率。",
                "Still receives Physical morale and tactical familiarity modifiers, and drives all 13 match stamina-drain checks via (122 − Stamina) ÷ 100.",
                "신체 분류의 사기·전술 숙련도 보정이 정상 적용되며(무보정 아님), (122 − 지구력) ÷ 100 배율로 경기 중 13곳의 체력 소모를 계산합니다.",
                "フィジカル系の士気・戦術習熟補正を受けつつ、(122 − スタミナ) ÷ 100 の式で試合内 13 箇所のスタミナ消費を計算します。",
            )
            .to_string(),
        ));
    }

    if matches!(id, 34 | 36) {
        notes.push((
            AttrBadgeTone::HeadroomBlue,
            pick(
                lang,
                "門將反應與一對一不受疲勞和比賽狀態影響，但仍吃 −2× 客串扣分，以及士氣與戰術熟悉度修正。",
                "门将反应与一对一不受疲劳和比赛状态（敏锐度）扣分影响，但仍吃 −2× 客串扣分以及士气／战术熟悉度修正。",
                "Skips fatigue and match sharpness, but still takes −2× out-of-position penalties plus morale and tactical familiarity modifiers.",
                "피로·경기 감각 차감은 없지만 −2× 비주포지션 페널티와 사기·숙련도 보정은 적용됩니다.",
                "疲労や試合勘による減点はありませんが、−2× の適性外ペナルティと士気・戦術習熟の補正は適用されます。",
            )
            .to_string(),
        ));
    }

    if matches!(id, 63 | 65) {
        notes.push((
            AttrBadgeTone::Danger,
            pick(
                lang,
                "由 AI 獨立讀取：超過 100 沒有任何場上加成，反而會拉偏 AI 的傷病預警（+4.8%）或疲勞換人門檻（−7.2%）。",
                "独立直判通道：超过 100 在比赛中没有任何正面增益，反而会让 AI 伤病预警（+4.8%）或疲劳换人时机（−7.2%）发生偏移。",
                "Direct threshold check: values over 100 give no match benefit and skew AI injury warnings (+4.8%) or fatigue-sub timing (−7.2%).",
                "기준값 직접 판정: 100을 넘겨도 경기 중 실질 이점은 없고 AI 부상 경고(+4.8%)나 피로 교체(−7.2%) 기준만 어긋납니다.",
                "試合中の直接しきい値判定：100 を超えてもプラス効果はなく、AI の負傷警戒（+4.8%）や疲労交代（−7.2%）の基準だけをずらします。",
            )
            .to_string(),
        ));
    }

    let ai_reads = tier1b_ai_tactical_reads(id);
    if ai_reads > 0 {
        let txt = if id == 53 {
            match lang {
                Lang::ZhTw => format!("AI 戰術直接讀取（{ai_reads} 處不經 100 上限）：速度超過 100 會出現高達 4 倍的平方失真（36→144），切勿突破 100。"),
                Lang::ZhCn => format!("AI 战术直接读取（{ai_reads} 处不设上限）：速度超过 100 会引发最高 4 倍的平方失真（36→144），请勿突破 100。"),
                Lang::En => format!("Direct AI tactical reads ({ai_reads} uncapped checks): Pace over 100 skews calculations by up to 4× squared (36→144) — keep at 100 or below."),
                Lang::Ko => format!("AI 전술 직접 판정({ai_reads}곳 상한 미적용): 주력이 100을 넘으면 최대 4배 제곱 왜곡(36→144)이 생기므로 100 이하를 유지해야 합니다."),
                Lang::Ja => format!("AI 戦術の直接参照（上限 100 対象外 {ai_reads} 箇所）：スピードが 100 を超えると最大 4 倍（36→144）に歪むため、上限 100 以下を推奨します。"),
            }
        } else {
            match lang {
                Lang::ZhTw => format!("AI 戰術評估會直接讀取（{ai_reads} 處不經 100 上限），用來決定針對性盯人與戰術應對。"),
                Lang::ZhCn => format!("AI 战术评估直接读取（{ai_reads} 处不受 100 上限截断），会直接影响针对性盯人与战术部署。"),
                Lang::En => format!("Direct AI tactics ({ai_reads} uncapped {}): feeds opposition instructions and tactical choices.", if ai_reads == 1 { "check" } else { "checks" }),
                Lang::Ko => format!("AI 전술 평가 직접 판정({ai_reads}곳 상한 미적용): 상대 대응 지시와 전술 선택에 직접 반영됩니다."),
                Lang::Ja => format!("AI 戦術の直接参照（上限 100 対象外 {ai_reads} 箇所）：相手選手への対応指示や戦術判断に直接使われます。"),
            }
        };
        notes.push((
            if id == 53 {
                AttrBadgeTone::Danger
            } else {
                AttrBadgeTone::HeadroomBlue
            },
            txt,
        ));
    }

    if tier1b_kick_velocity_bypass(id) && !is_foot_attr(id) {
        notes.push((
            AttrBadgeTone::FlatTopAmber,
            pick(
                lang,
                "踢球球速直接讀取：射門與長傳的球速上限會直接吃原始值（不經 100 截斷），建議維持在 100 以下，以免球速失真。",
                "踢球球速物理直读：球速上限会直接读取未截断的原始值，建议保持在 100 以内，以免射门与出球速度失真。",
                "Direct kick-speed physics: maximum ball velocity reads this value uncapped — keep at 100 or below for realistic shot speed.",
                "킥 속도 물리 직접 판정: 공의 최대 킥 속도 계산이 상한 없이 원값을 그대로 읽으므로 현실적인 슛 속도를 위해 100 이하를 권장합니다.",
                "キック初速の直接参照：ボールの最高初速に上限 100 を通さず内部値が使われるため、自然な弾道を保つには上限 100 以下を推奨します。",
            )
            .to_string(),
        ));
    }

    if has_inlined_no_stage1_gea(id) {
        notes.push((
            AttrBadgeTone::AvoidIsoAmber,
            pick(
                lang,
                "直接門檻判定（跳過第一關）：參與 11 處傳球、盤帶與解圍的直接門檻；若把下限壓成負數，低分球員會較早放棄盤帶或直接大腳解圍。",
                "直接判定节点（跳过第一关预压缩）：参与 11 处传球／盘带／解围门槛判定；若下限设为负数，低分球员会更容易触发减少盘带或仓促解围。",
                "Direct decision threshold: used in 11 passing, dribbling, and clearing checks that skip category compression; negative floors can trigger earlier no-dribble or panic-clear reactions on low-rated players.",
                "1단계 압축 생략 직접 판정: 패스·드리블·클리어 판단 11곳에 바로 쓰여, 음수 하한을 두면 능력치가 낮은 선수가 일찍 드리블을 포기하거나 성급하게 걷어낼 수 있습니다.",
                "事前圧縮を通らない直接判定：パス・ドリブル・クリアに関する 11 箇所のしきい値に直接使われ、下限をマイナスにすると低能力選手のドリブル回避や慌てたクリアが早まります。",
            )
            .to_string(),
        ));
    }

    if is_role_avoid_slot(id) {
        notes.push((
            AttrBadgeTone::AvoidIsoAmber,
            pick(
                lang,
                "AI 角色評分敏感項（12 項之一）：原版評分在下限達 −28 以下時會溢位反轉；v2.3 引擎外掛在比賽中已自動隔離 AI 角色評分，可安心使用負值區。",
                "AI 角色评分敏感项（12 项之一）：原版评分在下限 ≤ −28 时会出现数值绕回异常；v2.3 引擎插件已在比赛中自动隔离 AI 角色评分，可放心使用负值曲线。",
                "AI role-sensitive attribute (1 of 12): vanilla role scoring overflows at floors of −28 or lower, but the v2.3 Match Plugin isolates AI role math automatically in-game so negative floors stay safe.",
                "AI 역할 음수 민감 항목(12개 중 하나): 기본 AI 역할 계산은 하한 −28 이하에서 점수가 뒤집히지만, v2.3 매치 플러그인이 경기 중 AI 역할 평가를 자동 격리하므로 음수 구간도 안전하게 쓸 수 있습니다.",
                "AI ロール評価の敏感項目（全 12 項目）：通常は下限 −28 以下で数値の桁あふれが起きますが、試合プラグインが試合中の AI ロール評価をバニラ値へ自動分離するため安全です。",
            )
            .to_string(),
        ));
    } else if is_role_weighted_slot(id) {
        notes.push((
            AttrBadgeTone::HeadroomBlue,
            pick(
                lang,
                "AI 角色評分權重項（39 項之一）：v2.3 引擎外掛在比賽中已自動隔離全部 89 項 AI 角色評分，負值區可安心使用。",
                "AI 角色权重项（39 项之一）：v2.3 引擎插件已在比赛中自动隔离全部 89 项 AI 角色评分，可放心使用负值曲线。",
                "AI role-weighted attribute (1 of 39): the v2.3 Match Plugin isolates all 89 AI roles automatically in-game, so negative floors stay safe.",
                "AI 역할 평가 반영 항목(39개 중 하나): v2.3 매치 플러그인이 경기 중 89개 AI 역할 평가를 자동 격리하므로 음수 구간도 안전하게 쓸 수 있습니다.",
                "AI ロール評価の対象項目（全 39 項目）：試合プラグインが試合中の全 89 ロール評価をバニラ値へ自動分離するため、マイナス下限も安全に使えます。",
            )
            .to_string(),
        ));
    }

    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incompatible_hook_message_names_every_missing_feature_in_all_languages() {
        let at_all = [
            HookRefusal::ExportProfileCfg,
            HookRefusal::ExportLevers,
            HookRefusal::DeployLocked,
            HookRefusal::DeployUnbundled,
            HookRefusal::DeployOldSource,
        ];
        let both = [HookFeature::MatchScope, HookFeature::StarFlair];
        for lang in Lang::ALL {
            for at in at_all {
                let star = incompatible_hook_message(lang, at, &[HookFeature::StarFlair]);
                assert!(star.contains(crate::packager::FILE_NATIVE_DLL), "{lang:?} {at:?}: {star}");
                assert!(star.contains(hook_feature_label(HookFeature::StarFlair, lang)));
                assert!(!star.contains(hook_feature_label(HookFeature::MatchScope, lang)));
                let msg = incompatible_hook_message(lang, at, &both);
                for f in both {
                    assert!(msg.contains(hook_feature_label(f, lang)), "{lang:?} {at:?}: {msg}");
                }
            }
        }
    }
    use crate::model::KNOWN_ATTRS;

    #[test]
    fn all_five_languages_cover_every_attribute_preset_and_scenario() {
        let has_cjk = |s: &str| s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
        for lang in Lang::ALL {
            assert!(!lang.short_code().is_empty());
            assert!(!lang.native_name().is_empty());
            assert!(!lang.font().is_empty());
            for a in KNOWN_ATTRS {
                let name = attr_name(a.id, lang);
                assert!(!name.is_empty());
                let (h, d) = attr_copy(a.id, lang);
                assert!(!h.is_empty() && !d.is_empty());
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk(&name), "CJK leaked into {:?} attr {} name: {name}", lang, a.id);
                    assert!(!has_cjk(h), "CJK leaked into {:?} attr {} headline: {h}", lang, a.id);
                    assert!(!has_cjk(d), "CJK leaked into {:?} attr {} desc: {d}", lang, a.id);
                }
            }
            for sc in SCENARIOS {
                let t = sc.title(lang);
                assert!(!t.is_empty());
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk(t), "CJK leaked into {:?} scenario: {t}", lang);
                }
            }
            for p in [
                BuiltinPreset::Balanced,
                BuiltinPreset::Gentle50,
                BuiltinPreset::VanillaPace,
                BuiltinPreset::VanillaOff,
            ] {
                let lbl = preset_label(p, lang);
                let desc = preset_desc(p, lang);
                assert!(!lbl.is_empty());
                assert!(!desc.is_empty());
                assert!(!lbl.contains("O1") && !desc.contains("O1"), "legacy O1 label found in {:?}", lang);
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk(lbl), "CJK leaked into {:?} preset label: {lbl}", lang);
                    assert!(!has_cjk(desc), "CJK leaked into {:?} preset desc: {desc}", lang);
                }
            }
            for kind in [
                PlainDiffKind::Gap { from: 1.0, to: 1.8 },
                PlainDiffKind::HelpShare { to_pct: 25.0 },
                PlainDiffKind::MixWeights,
                PlainDiffKind::BoundsOrPivot,
                PlainDiffKind::SumWarning { sum_pct: 95.0 },
            ] {
                let (line, _) = format_plain_diff(&PlainDiff { id: 22, kind }, lang);
                assert!(!line.is_empty());
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk(&line), "CJK leaked into {:?} plain diff: {line}", lang);
                }
            }
            // dynamic_impact_sentences uses actual feel_12 baseline (never hardcoded 12.0) and guards direction
            for (f12, ex) in [(6.8, 9.2), (9.2, 6.8), (6.8, 6.8)] {
                let (m, sec) = dynamic_impact_sentences(22, 0.2, f12, 16.8, 0.25, ex, lang);
                let s = sec.expect("expected blend sentence");
                assert!(s.contains(&format!("{f12:.1}")), "missing feel_12 in {:?}: {s}", lang);
                assert!(s.contains(&format!("{ex:.1}")), "missing ex in {:?}: {s}", lang);
                assert!(!s.contains("12.0"), "hardcoded 12.0 leaked in {:?}: {s}", lang);
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk(&m), "CJK leaked into {:?} dynamic main: {m}", lang);
                    assert!(!has_cjk(&s), "CJK leaked into {:?} dynamic blend: {s}", lang);
                }
                if ex <= f12 + 0.05 && lang == Lang::En {
                    assert!(!s.contains("rises"), "should not say rises when ex <= feel_12: {s}");
                }
            }
        }
    }

    #[test]
    fn zoom_i18n_covers_all_five_languages_without_cjk_leaks() {
        let has_cjk = |s: &str| {
            s.chars().any(|c| {
                ('\u{4E00}'..='\u{9FFF}').contains(&c)
                    || ('\u{3400}'..='\u{4DBF}').contains(&c)
                    || ('\u{3040}'..='\u{30FF}').contains(&c)
            })
        };
        for lang in Lang::ALL {
            let tip = zoom_pill_tooltip(lang);
            let title = zoom_popover_title(lang);
            let reset = zoom_reset_label(lang);
            let auto_lbl = zoom_auto_label(lang);
            let brk_ok = zoom_breakdown(lang, 110, 1.19, 131, false);
            let brk_cap = zoom_breakdown(lang, 135, 1.00, 112, true);
            let toast_ok = zoom_toast(lang, 120, 120, false);
            let toast_cap = zoom_toast(lang, 135, 112, true);
            let auto_on = zoom_auto_toast(lang, true);
            let auto_off = zoom_auto_toast(lang, false);

            assert!(tip.contains("Ctrl"), "tooltip must mention Ctrl in {:?}: {tip}", lang);
            assert!(!title.is_empty() && !reset.is_empty() && !auto_lbl.is_empty());
            assert!(brk_ok.contains("110%") && brk_ok.contains("1.19") && brk_ok.contains("131%"));
            assert!(brk_cap.contains("135%") && brk_cap.contains("112%"));
            assert_ne!(brk_cap.len(), zoom_breakdown(lang, 135, 1.00, 112, false).len());
            assert!(toast_ok.contains("120%"));
            assert!(toast_cap.contains("135%") && toast_cap.contains("112%"));
            assert!(!auto_on.is_empty() && !auto_off.is_empty() && auto_on != auto_off);

            if matches!(lang, Lang::En | Lang::Ko) {
                for (label, text) in [
                    ("zoom_pill_tooltip", tip),
                    ("zoom_popover_title", title),
                    ("zoom_reset_label", reset),
                    ("zoom_auto_label", auto_lbl),
                    ("zoom_breakdown(uncapped)", brk_ok.as_str()),
                    ("zoom_breakdown(capped)", brk_cap.as_str()),
                    ("zoom_toast(uncapped)", toast_ok.as_str()),
                    ("zoom_toast(capped)", toast_cap.as_str()),
                    ("zoom_auto_toast(true)", auto_on),
                    ("zoom_auto_toast(false)", auto_off),
                ] {
                    assert!(
                        !has_cjk(text),
                        "CJK/Kana leaked into {:?} {label}: {text}",
                        lang
                    );
                }
            }
        }
    }

    fn has_cjk_or_fullwidth(s: &str) -> bool {
        s.chars().any(|c| {
            ('\u{4E00}'..='\u{9FFF}').contains(&c)
                || ('\u{3400}'..='\u{4DBF}').contains(&c)
                || ('\u{3040}'..='\u{30FF}').contains(&c)
                || ('\u{3000}'..='\u{303F}').contains(&c)
                || ('\u{FF00}'..='\u{FFEF}').contains(&c)
        })
    }

    #[test]
    fn existing_copy_uses_the_decided_vocabulary() {
        use fm27_tuner_core::vocab;
        for lang in Lang::ALL {
            assert_eq!(hook_feature_label(HookFeature::StarFlair, lang), vocab::star_flair_feature_name(lang));
            for scope in [MatchScope::All, MatchScope::WatchedOnly] {
                let pill = match_scope_pill_label(scope, lang);
                assert_eq!(pill, vocab::match_scope_name(scope, lang), "{lang:?} {scope:?}");
                let toast = match_scope_toast(scope, lang);
                assert!(toast.contains(pill), "{lang:?} toast must quote the scope name: {toast}");
                assert!(toast.contains(vocab::deploy_action(lang)), "{lang:?} toast: {toast}");
            }
            let at_all = [
                HookRefusal::ExportProfileCfg,
                HookRefusal::ExportLevers,
                HookRefusal::DeployLocked,
                HookRefusal::DeployUnbundled,
                HookRefusal::DeployOldSource,
            ];
            for at in at_all {
                let msg = incompatible_hook_message(lang, at, &[HookFeature::StarFlair]);
                assert!(msg.contains(vocab::engine_plugin_name(lang)), "{lang:?} {at:?}: {msg}");
                if matches!(at, HookRefusal::ExportProfileCfg | HookRefusal::ExportLevers) {
                    assert!(msg.contains(vocab::deploy_action(lang)), "{lang:?} {at:?}: {msg}");
                }
                if at == HookRefusal::DeployLocked {
                    assert!(msg.contains(apply_now_label(lang)), "{lang:?} must quote the confirm button: {msg}");
                }
                for old in [
                    "部署至 FM27", "Deploy to FM27", "FM27 배포", "FM27へ導入", "插件 DLL", "plugin DLL",
                    "確認部署", "确认部署", "Deploy Now", "배포 실행", "導入を実行",
                ] {
                    assert!(!msg.contains(old), "{lang:?} {at:?} still says {old}: {msg}");
                }
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk_or_fullwidth(&msg), "{lang:?} {at:?}: {msg}");
                }
            }
        }
    }

    /// Every zh-TW text the GUI can enumerate writes the game terms in Traditional characters.
    #[test]
    fn zh_tw_copy_writes_game_terms_in_traditional_characters() {
        use crate::engine::ENGINE_ATTRS;
        use crate::engine_i18n::{ENGINE_PAIRINGS, GLOSSARY};
        let lang = Lang::ZhTw;
        let mut texts: Vec<(String, String)> = Vec::new();
        let mut add = |label: String, text: &str| texts.push((label, text.to_string()));
        for a in KNOWN_ATTRS {
            add(format!("attr {}", a.id), &attr_name(a.id, lang));
            let (h, d) = attr_copy(a.id, lang);
            add(format!("attr_copy {} headline", a.id), h);
            add(format!("attr_copy {} desc", a.id), d);
        }
        for sc in SCENARIOS {
            add("scenario".into(), sc.title(lang));
        }
        for p in [BuiltinPreset::Balanced, BuiltinPreset::Gentle50, BuiltinPreset::VanillaPace, BuiltinPreset::VanillaOff] {
            add(format!("{p:?} label"), preset_label(p, lang));
            add(format!("{p:?} desc"), preset_desc(p, lang));
        }
        let (a, b, c) = curve_legend(lang);
        for t in [a, b, c] {
            add("curve_legend".into(), t);
        }
        for scope in [MatchScope::All, MatchScope::WatchedOnly] {
            add(format!("{scope:?} pill"), match_scope_pill_label(scope, lang));
            add(format!("{scope:?} badge"), match_scope_short_badge(scope, lang));
            add(format!("{scope:?} desc"), match_scope_desc(scope, lang));
            add(format!("{scope:?} toast"), match_scope_toast(scope, lang));
        }
        for at in [
            HookRefusal::ExportProfileCfg,
            HookRefusal::ExportLevers,
            HookRefusal::DeployLocked,
            HookRefusal::DeployUnbundled,
            HookRefusal::DeployOldSource,
        ] {
            let both = [HookFeature::MatchScope, HookFeature::StarFlair];
            add(format!("{at:?}"), &incompatible_hook_message(lang, at, &both));
        }
        for e in ENGINE_ATTRS {
            add(format!("engine attr {} role", e.id), e.role(lang));
        }
        for g in GLOSSARY {
            for t in [g.title_for(lang), g.short_for(lang), g.tip_for(lang), g.dict_for(lang)] {
                add(format!("glossary {}", g.key), t);
            }
        }
        for p in ENGINE_PAIRINGS {
            let label = format!("pairing {}", p.id);
            for t in [p.title.get(lang), p.tag.get(lang), p.desc.get(lang)] {
                add(label.clone(), t);
            }
            for f in p.formulas.get(lang) {
                add(label.clone(), f);
            }
            if let Some(w) = p.weight {
                add(label.clone(), w.label.get(lang));
                for part in w.parts {
                    add(label.clone(), part.label.get(lang));
                }
            }
        }
        assert!(texts.len() > 300, "the walk covers the enumerable copy ({} texts)", texts.len());
        for (label, text) in &texts {
            for form in vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                assert!(!text.contains(form), "[{label}] zh-TW text contains Simplified {form}: {text}");
            }
        }
    }

    #[test]
    fn match_scope_i18n_covers_all_five_languages_without_cjk_leaks() {
        let has_cjk = |s: &str| {
            s.chars().any(|c| {
                ('\u{4E00}'..='\u{9FFF}').contains(&c)
                    || ('\u{3400}'..='\u{4DBF}').contains(&c)
                    || ('\u{3040}'..='\u{30FF}').contains(&c)
            })
        };
        for lang in Lang::ALL {
            for scope in [MatchScope::All, MatchScope::WatchedOnly] {
                let pill = match_scope_pill_label(scope, lang);
                let badge = match_scope_short_badge(scope, lang);
                let desc = match_scope_desc(scope, lang);
                let toast = match_scope_toast(scope, lang);
                assert!(!pill.is_empty() && !badge.is_empty() && !desc.is_empty() && !toast.is_empty());
                if matches!(lang, Lang::En | Lang::Ko) {
                    for (name, text) in [
                        ("pill", pill),
                        ("badge", badge),
                        ("desc", desc),
                        ("toast", toast),
                    ] {
                        assert!(
                            !has_cjk(text),
                            "CJK/Kana leaked into {:?} match_scope {name} ({scope:?}): {text}",
                            lang
                        );
                    }
                }
            }
            assert_ne!(
                match_scope_pill_label(MatchScope::All, lang),
                match_scope_pill_label(MatchScope::WatchedOnly, lang)
            );
        }
    }

    #[test]
    fn v23_badges_guard_notes_and_dossier_notes_pass_five_lang_hygiene() {
        let sample_remaps = [
            None,
            Some(RemapRule { a: 1.65, b: -65.0, lo: -60, hi: 100 }),
            Some(RemapRule { a: 1.675, b: -40.5, lo: -27, hi: 110 }),
            Some(RemapRule { a: 1.675, b: -40.5, lo: -27, hi: 127 }),
            Some(RemapRule { a: 1.5, b: -30.0, lo: -5, hi: 102 }),
            Some(RemapRule { a: 1.2, b: -10.0, lo: 0, hi: 127 }),
        ];
        for lang in Lang::ALL {
            // M6: intermediate imported cap (101..=126) shows actual cap `110`, never `127 ON`
            let mid_110 = Some(RemapRule { a: 1.675, b: -40.5, lo: -27, hi: 110 });
            for id in [41, 33] {
                let badges = attr_cap_badges(id, mid_110, lang);
                assert!(badges[0].label.contains("110"), "{lang:?} #{id}: {:?}", badges[0]);
                assert!(!badges[0].label.contains("127"), "{lang:?} #{id} must not claim 127: {:?}", badges[0]);
                assert_eq!(badges[0].compact_rail.as_deref(), Some("110"));
                let (_, note) = attr_controls_guard_note(id, mid_110, 110, false, lang).unwrap();
                assert!(note.contains("110"), "{lang:?} #{id} guard note missing 110: {note}");
                if id == 41 {
                    assert!(note.contains("38→40"), "{lang:?} #41 guard note should show 38→40 for fm20=110: {note}");
                    assert!(!note.contains("38→44"), "{lang:?} #41 guard note must not promise 38→44: {note}");
                }
            }
            // M7: #60 Aggression dossier note distinguishes conditional +20 from #30's raw-80 ceiling
            let n60 = dossier_engine_notes(60, lang);
            assert!(!n60.is_empty());
            assert!(
                !n60[0].1.contains("80"),
                "{lang:?} #60 must not claim fresh raw 80 hits ceiling: {}",
                n60[0].1
            );

            // C7a: zh-TW dossier notes use inclusive boundaries (`102 以上` and `−28 以下`)
            if lang == Lang::ZhTw {
                let foot39 = &dossier_engine_notes(39, lang)[0].1;
                assert!(
                    foot39.contains("102 以上") && !foot39.contains("超過 102"),
                    "zh-TW #39 foot note must use inclusive `102 以上`: {foot39}"
                );
                let notes25 = dossier_engine_notes(25, lang);
                assert!(
                    notes25.iter().any(|(_, n)| n.contains("−28 以下")),
                    "zh-TW #25 role-avoid note must use inclusive `−28 以下`: {notes25:?}"
                );
                assert!(
                    notes25.iter().all(|(_, n)| !n.contains("低於 −28")),
                    "zh-TW #25 role-avoid note must not use exclusive `低於 −28`: {notes25:?}"
                );
            }

            // C11: #44 Work Rate headroom strings describe out-of-position & morale/nerves shield,
            // never promise fatigue buffering, and differ from #25 Vision's fatigue-shield strings
            let fatigue_terms = ["fatigue", "疲勞", "疲劳", "피로", "疲労"];
            let r127 = Some(RemapRule { a: 1.675, b: -40.5, lo: -27, hi: 127 });
            let r110 = Some(RemapRule { a: 1.675, b: -40.5, lo: -27, hi: 110 });
            let cap44 = pipe_cap_caption(44, 120, lang);
            let cap25 = pipe_cap_caption(25, 120, lang);
            let toast44 = headroom_127_toggle_toast(44, true, 127, lang);
            let toast25 = headroom_127_toggle_toast(25, true, 127, lang);
            let (_, guard44_127) =
                attr_controls_guard_note(44, r127, 127, false, lang).expect("#44 hi=127 guard");
            let (_, guard25_127) =
                attr_controls_guard_note(25, r127, 127, false, lang).expect("#25 hi=127 guard");
            let (_, guard44_110) =
                attr_controls_guard_note(44, r110, 110, false, lang).expect("#44 hi=110 guard");
            let (_, guard25_110) =
                attr_controls_guard_note(25, r110, 110, false, lang).expect("#25 hi=110 guard");

            assert_ne!(cap44, cap25, "{lang:?} #44 pipe_cap_caption must differ from #25");
            assert_ne!(toast44, toast25, "{lang:?} #44 headroom toast must differ from #25");
            assert_ne!(guard44_127, guard25_127, "{lang:?} #44 hi=127 guard must differ from #25");
            assert_ne!(guard44_110, guard25_110, "{lang:?} #44 hi=110 guard must differ from #25");
            assert!(
                guard44_110.contains("110"),
                "{lang:?} #44 hi=110 guard must interpolate actual cap 110: {guard44_110}"
            );
            for (tag, s) in [
                ("pipe_cap_caption#44", cap44.as_str()),
                ("headroom_toast#44", toast44.as_str()),
                ("guard_note#44_127", guard44_127.as_str()),
                ("guard_note#44_110", guard44_110.as_str()),
            ] {
                let lower = s.to_lowercase();
                for bad in fatigue_terms {
                    assert!(
                        !lower.contains(bad),
                        "{lang:?} {tag} must not mention `{bad}`: {s}"
                    );
                }
            }

            for fm20_sample in [100, 113, 127] {
                let (_, pill) = flair_match_state_pill(fm20_sample, lang);
                assert!(!pill.trim().is_empty(), "{lang:?} empty flair pill");
                assert!(!pill.contains("0x"), "{lang:?} hex leaked: {pill}");
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk_or_fullwidth(&pill), "{lang:?} CJK/fullwidth in flair pill: {pill}");
                }
                if lang == Lang::ZhTw {
                    for form in vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                        assert!(!pill.contains(form), "zh-TW flair pill simplified {form}: {pill}");
                    }
                }
                if lang == Lang::ZhCn {
                    assert!(!pill.contains('「') && !pill.contains('」') && !pill.contains("模组"), "zh-CN flair pill hygiene: {pill}");
                }
                if lang == Lang::Ja {
                    assert!(!pill.contains('〜'), "ja flair pill U+301C: {pill}");
                }
            }

            for id in fm27_tuner_core::MIN_ATTR_ID..=fm27_tuner_core::MAX_ATTR_ID {
                let mut strings: Vec<String> = Vec::new();
                for remap in sample_remaps {
                    for b in attr_cap_badges(id, remap, lang) {
                        strings.push(b.label);
                    }
                    let fm20_eval = remap
                        .map(|r| (100.0 * r.a + r.b).round_ties_even() as i32)
                        .map(|v| v.clamp(remap.unwrap().lo, remap.unwrap().hi))
                        .unwrap_or(100);
                    for fm20_raw in [fm20_eval, 100] {
                        if let Some((_, note)) = attr_controls_guard_note(id, remap, fm20_raw, true, lang) {
                            strings.push(note);
                        }
                    }
                }
                for mv in [101, 103, 104, 127] {
                    strings.push(pipe_cap_caption(id, mv, lang));
                }
                for enable in [true, false] {
                    for fm20_raw in [80, 100, 101, 103, 104, 127] {
                        strings.push(headroom_127_toggle_toast(id, enable, fm20_raw, lang));
                    }
                }
                for (_, note) in dossier_engine_notes(id, lang) {
                    strings.push(note);
                }
                for s in &strings {
                    assert!(!s.trim().is_empty(), "{lang:?} attr #{id} empty string");
                    assert!(!s.contains("0x"), "{lang:?} attr #{id} hex leaked: {s}");
                    if matches!(lang, Lang::En | Lang::Ko) {
                        assert!(!has_cjk_or_fullwidth(s), "{lang:?} attr #{id} CJK/fullwidth leaked: {s}");
                    }
                    if lang == Lang::ZhTw {
                        for form in vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                            assert!(!s.contains(form), "zh-TW attr #{id} simplified {form}: {s}");
                        }
                    }
                    if lang == Lang::ZhCn {
                        assert!(!s.contains('「') && !s.contains('」') && !s.contains("模组"), "zh-CN attr #{id} hygiene: {s}");
                    }
                    if lang == Lang::Ja {
                        assert!(!s.contains('〜'), "ja attr #{id} U+301C wave dash: {s}");
                    }
                }
            }
        }
    }

    #[test]
    fn flair_guard_note_reflects_actual_fm20_curve_output_across_cap_roundtrip_and_flat_imports() {
        use fm27_tuner_core::LeverConfig;

        // 1. Built-in 3-click roundtrip: Balanced -> Cap 127 -> Cap 100 -> Cap 127
        let mut cfg = LeverConfig::balanced();
        let fm20_bal = cfg.eval_channel_curve(41, 100.0);
        assert_eq!(fm20_bal, 100);

        assert!(cfg.set_headroom_127(41, true));
        let fm20_first = cfg.eval_channel_curve(41, 100.0);
        assert_eq!(fm20_first, 127);

        assert!(cfg.set_headroom_127(41, false));
        let fm20_cap100 = cfg.eval_channel_curve(41, 100.0);
        assert_eq!(fm20_cap100, 100);

        assert!(cfg.set_headroom_127(41, true));
        let fm20_roundtrip = cfg.eval_channel_curve(41, 100.0);
        assert_eq!(fm20_roundtrip, 113);

        // 2. Imported flat curve with hi = 110 (FM 20 remains 100 -> CF=10 eff 38)
        let flat_cfg = LeverConfig::parse_strict("remap 41 1 0 1 110\n").unwrap();
        let fm20_flat = flat_cfg.eval_channel_curve(41, 100.0);
        assert_eq!(fm20_flat, 100);

        for lang in Lang::ALL {
            // Default Balanced pill is neutral capability badge, never static 38->44
            let (bal_boosted, bal_pill) = flair_match_state_pill(fm20_bal, lang);
            assert!(!bal_boosted, "{lang:?} Balanced #41 must not highlight fresh boost");
            assert!(!bal_pill.contains("38→44"), "{lang:?} Balanced pill leaked 38→44: {bal_pill}");

            // First Cap 127 reaches 127 -> 38->44 (+15.8%)
            let (first_boosted, first_pill) = flair_match_state_pill(fm20_first, lang);
            assert!(first_boosted);
            assert!(first_pill.contains("38→44") && first_pill.contains("15.8%"), "{lang:?}: {first_pill}");

            // Roundtrip Cap 127 -> Cap 100 -> Cap 127 reaches 113 -> 38->41 (+7.9%), NEVER 38->44
            let (rt_boosted, rt_pill) = flair_match_state_pill(fm20_roundtrip, lang);
            assert!(rt_boosted);
            assert!(
                rt_pill.contains("38→41") && rt_pill.contains("7.9%") && !rt_pill.contains("38→44"),
                "{lang:?} roundtrip pill: {rt_pill}"
            );
            let (rt_tone, rt_note) =
                attr_controls_guard_note(41, cfg.channel(41).remap, fm20_roundtrip, false, lang)
                    .expect("roundtrip #41 guard note");
            assert_eq!(rt_tone, AttrBadgeTone::FreshGreen);
            assert!(
                rt_note.contains("38→41") && rt_note.contains("7.9%") && !rt_note.contains("38→44"),
                "{lang:?} roundtrip note: {rt_note}"
            );

            // Flat import `remap 41 1 0 1 110` -> FM 20 = 100 (38->38), NEVER 38->40 or 38->44
            let (flat_boosted, flat_pill) = flair_match_state_pill(fm20_flat, lang);
            assert!(!flat_boosted);
            assert!(!flat_pill.contains("38→40") && !flat_pill.contains("38→44"), "{lang:?}: {flat_pill}");
            let (flat_tone, flat_note) =
                attr_controls_guard_note(41, flat_cfg.channel(41).remap, fm20_flat, false, lang)
                    .expect("flat import #41 guard note");
            assert_eq!(flat_tone, AttrBadgeTone::HeadroomBlue);
            assert!(
                flat_note.contains("110")
                    && flat_note.contains("100")
                    && flat_note.contains("38→38")
                    && !flat_note.contains("38→40")
                    && !flat_note.contains("38→44"),
                "{lang:?} flat note: {flat_note}"
            );

            // Hygiene check on all generated strings
            for s in [&bal_pill, &first_pill, &rt_pill, &rt_note, &flat_pill, &flat_note] {
                assert!(!s.contains("0x"), "{lang:?} hex leaked: {s}");
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk_or_fullwidth(s), "{lang:?} CJK/fullwidth leaked: {s}");
                }
                if lang == Lang::ZhTw {
                    for form in vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                        assert!(!s.contains(form), "zh-TW simplified {form}: {s}");
                    }
                }
                if lang == Lang::ZhCn {
                    assert!(!s.contains('「') && !s.contains('」') && !s.contains("模组"), "zh-CN hygiene: {s}");
                }
                if lang == Lang::Ja {
                    assert!(!s.contains('〜'), "ja U+301C: {s}");
                }
            }
        }
    }

    #[test]
    fn flair_pipe_caption_and_headroom_toast_gate_fresh_boost_on_cf10_eff_above_38() {
        use fm27_tuner_core::LeverConfig;

        // Exact R4-M1 repro: Balanced -> #41 Gap 1.03x -> enable Cap 127 -> `remap 41 1.03 -1.8 1 127` (FM 20 = 101, eff = 38)
        let mut cfg = LeverConfig::balanced();
        cfg.set_gap_a(41, 1.03, 1, &LeverConfig::balanced());
        assert!(cfg.set_headroom_127(41, true));
        let fm20_103x = cfg.eval_channel_curve(41, 100.0);
        assert_eq!(fm20_103x, 101);
        assert_eq!(eval_flair_inline_cf10(fm20_103x), (75, 38));

        // Active fresh boost: Balanced -> enable Cap 127 (`a = 1.675`, FM 20 = 127, eff = 44)
        let mut boosted_cfg = LeverConfig::balanced();
        assert!(boosted_cfg.set_headroom_127(41, true));
        let fm20_1675x = boosted_cfg.eval_channel_curve(41, 100.0);
        assert_eq!(fm20_1675x, 127);
        assert_eq!(eval_flair_inline_cf10(fm20_1675x), (88, 44));

        for lang in Lang::ALL {
            let cap_boost_104 = pipe_cap_caption(41, 104, lang);
            let cap_boost_127 = pipe_cap_caption(41, 127, lang);
            let toast_boost_104 = headroom_127_toggle_toast(41, true, 104, lang);
            let toast_boost_127 = headroom_127_toggle_toast(41, true, fm20_1675x, lang);
            let toast_shield = headroom_127_toggle_toast(25, true, 101, lang);
            let toast_off = headroom_127_toggle_toast(41, false, 100, lang);

            assert_ne!(toast_boost_127, toast_shield, "{lang:?} Flair boost toast matched shield toast");
            assert_ne!(toast_boost_127, toast_off, "{lang:?} Flair boost toast matched disable toast");

            // Every over-100 raw in 101..=103 yields CF=10 eff 38 (no boost): pipe_cap_caption must be neutral
            for mv in [101, 102, 103] {
                let cap_no_boost = pipe_cap_caption(41, mv, lang);
                assert_ne!(cap_no_boost, cap_boost_104, "{lang:?} mv={mv}");
                assert_ne!(cap_no_boost, cap_boost_127, "{lang:?} mv={mv}");
                assert!(
                    cap_no_boost.contains(&mv.to_string())
                        && cap_no_boost.contains("38")
                        && cap_no_boost.contains("104"),
                    "{lang:?} mv={mv} neutral caption missing numbers: {cap_no_boost}"
                );
            }

            // Every FM 20 output <= 103 (<= 100 or 101..=103) yields CF=10 eff <= 38: toggle toast must be neutral
            for (fm20, expect_eff) in [(80, 33), (100, 38), (fm20_103x, 38), (102, 38), (103, 38)] {
                let toast_no_boost = headroom_127_toggle_toast(41, true, fm20, lang);
                assert_ne!(toast_no_boost, toast_boost_104, "{lang:?} fm20={fm20}");
                assert_ne!(toast_no_boost, toast_boost_127, "{lang:?} fm20={fm20}");
                assert!(
                    toast_no_boost.contains(&fm20.to_string())
                        && toast_no_boost.contains(&format!("38→{expect_eff}"))
                        && toast_no_boost.contains("104"),
                    "{lang:?} fm20={fm20} neutral toast missing numbers: {toast_no_boost}"
                );
            }

            if lang == Lang::En {
                assert!(cap_boost_104.contains("real fresh boost"));
                assert!(!pipe_cap_caption(41, 101, lang).contains("real fresh boost"));
                assert!(toast_boost_104.contains("Fresh 127 boost enabled"));
                assert!(!headroom_127_toggle_toast(41, true, fm20_103x, lang).contains("Fresh 127 boost enabled"));
            }
        }
    }

    #[test]
    fn option_c_single_button_copy_and_r5_l1_guard_note_pass_five_lang_hygiene() {
        let check_hygiene = |lang: Lang, tag: &str, s: &str| {
            assert!(!s.trim().is_empty(), "{lang:?} {tag} empty");
            assert!(!s.contains("0x"), "{lang:?} {tag} hex leaked: {s}");
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!has_cjk_or_fullwidth(s), "{lang:?} {tag} CJK/fullwidth leaked: {s}");
            }
            if lang == Lang::ZhTw {
                for form in vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                    assert!(!s.contains(form), "zh-TW {tag} simplified {form}: {s}");
                }
            }
            if lang == Lang::ZhCn {
                assert!(
                    !s.contains('「') && !s.contains('」') && !s.contains("模组"),
                    "zh-CN {tag} hygiene violation: {s}"
                );
            }
            if lang == Lang::Ja {
                assert!(
                    !s.contains('〜') && !s.contains("フォルダー") && !s.contains("リスト"),
                    "ja {tag} hygiene violation: {s}"
                );
            }
        };

        let reports = [
            OptionCOptimizeReport { upgraded_to_127: 1, capped_to_100: 0, normalized_mixes: 0 },
            OptionCOptimizeReport { upgraded_to_127: 10, capped_to_100: 0, normalized_mixes: 0 },
            OptionCOptimizeReport { upgraded_to_127: 0, capped_to_100: 1, normalized_mixes: 0 },
            OptionCOptimizeReport { upgraded_to_127: 0, capped_to_100: 0, normalized_mixes: 1 },
            OptionCOptimizeReport { upgraded_to_127: 10, capped_to_100: 4, normalized_mixes: 0 },
            OptionCOptimizeReport { upgraded_to_127: 10, capped_to_100: 0, normalized_mixes: 3 },
            OptionCOptimizeReport { upgraded_to_127: 0, capped_to_100: 5, normalized_mixes: 2 },
            OptionCOptimizeReport { upgraded_to_127: 9, capped_to_100: 12, normalized_mixes: 7 },
        ];

        for lang in Lang::ALL {
            check_hygiene(lang, "opt_c_btn", option_c_apply_button_label(lang));
            check_hygiene(lang, "opt_c_aligned", option_c_aligned_chip_label(lang));

            for rep in reports {
                let preview = option_c_preview_summary(rep, lang);
                let toast = option_c_applied_toast(rep, lang);
                let imp_note = option_c_import_preview_note(rep, lang);
                let imp_apply = option_c_import_toast(lang, "RealFootball", 22, 63, rep, None);
                let imp_save = option_c_import_toast(lang, "RealFootball", 22, 63, rep, Some(4));
                let prof_apply = option_c_profile_applied_toast(lang, "AirMetro", rep);

                for (tag, s) in [
                    ("preview", preview.as_str()),
                    ("toast", toast.as_str()),
                    ("imp_note", imp_note.as_str()),
                    ("imp_apply", imp_apply.as_str()),
                    ("imp_save", imp_save.as_str()),
                    ("prof_apply", prof_apply.as_str()),
                ] {
                    check_hygiene(lang, tag, s);
                }

                // Dynamic non-zero clause check: omitted actions must not appear in preview
                assert_eq!(preview.contains("127"), rep.upgraded_to_127 > 0, "{lang:?} {rep:?}: {preview}");
                assert_eq!(preview.contains("100"), rep.capped_to_100 > 0, "{lang:?} {rep:?}: {preview}");
                assert!(toast.contains("Ctrl+Z"), "{lang:?} applied toast missing Ctrl+Z: {toast}");
                assert!(imp_apply.contains("Ctrl+Z"), "{lang:?} import toast missing Ctrl+Z: {imp_apply}");
                assert!(imp_save.contains("Ctrl+Z"), "{lang:?} import+save toast missing Ctrl+Z: {imp_save}");
                assert!(
                    prof_apply.contains("Ctrl+Z") && prof_apply.contains("AirMetro"),
                    "{lang:?} profile applied toast missing Ctrl+Z or name: {prof_apply}"
                );
            }

            // R5-L1: #41 Flair eff <= 38 guard note cites exact FM 20 >= 104 threshold, never vague > 1.0x
            let deadband_remap = Some(RemapRule { a: 1.03, b: -1.8, lo: 1, hi: 127 });
            for fm20_raw in [80, 100, 101, 102, 103] {
                let (tone, note) =
                    attr_controls_guard_note(41, deadband_remap, fm20_raw, false, lang)
                        .expect("#41 eff<=38 guard note");
                assert_eq!(tone, AttrBadgeTone::HeadroomBlue);
                assert!(
                    note.contains("FM 20") && note.contains("104"),
                    "{lang:?} fm20={fm20_raw} R5-L1 guard note must cite FM 20 >= 104: {note}"
                );
                assert!(
                    !note.contains("> 1.0×") && !note.contains("> 1.0x"),
                    "{lang:?} fm20={fm20_raw} R5-L1 guard note still has vague > 1.0x: {note}"
                );
                check_hygiene(lang, "r5_l1_guard_note", &note);
            }

            // C9: #41 Flair with hi in 101..=103 instructs clicking Cap 127 + raising Gap Multiplier to 104+
            let sub104_remap = Some(RemapRule { a: 1.03, b: -1.8, lo: -27, hi: 103 });
            let (sub_tone, sub_note) =
                attr_controls_guard_note(41, sub104_remap, 101, false, lang)
                    .expect("#41 hi=103 guard note");
            let (_, hi127_note) =
                attr_controls_guard_note(41, deadband_remap, 101, false, lang)
                    .expect("#41 hi=127 deadband guard note");
            assert_eq!(sub_tone, AttrBadgeTone::HeadroomBlue);
            assert!(
                sub_note.contains("103")
                    && sub_note.contains("127")
                    && sub_note.contains("104")
                    && sub_note.contains("FM 20")
                    && sub_note.contains("38→38"),
                "{lang:?} C9 hi=103 guard note missing required guidance: {sub_note}"
            );
            assert_ne!(
                sub_note, hi127_note,
                "{lang:?} C9 hi=103 guard note must differ from hi=127 deadband note"
            );
            check_hygiene(lang, "c9_hi103_guard_note", &sub_note);
        }
    }
}
