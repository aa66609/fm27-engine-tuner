use crate::model::{AttrCategory, BuiltinPreset, MatchScope, PlainDiff, PlainDiffKind};
use crate::packager::HookFeature;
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
        title_ko: "수비수가 위치 선정·마크보다 발만 믿을 때",
        title_ja: "DFがポジショニングやマークを軽視するとき",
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
            "FM 27.2.0 の原値 100 上限に合わせて調整された標準バランス設定です。高評価の頭打ちを防ぎつつ技術・メンタルを活かします。",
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
            "기술과 정신만 강화하고, 주력과 순간 속도는 순정 바닐라로 유지합니다.",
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
        Lang::ZhCn => ("━ 当前设置", "━ 均衡默认", "┄ 原版 FM27"),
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
        Lang::Ja => format!("原版 {fm_in:.1} → 体感 {fm_out:.1} ({delta_str})"),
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
                "決定球員多快讀懂比賽走勢。模組讓盯人、站位與搶斷一起幫助預判，防守好手不再只靠速度追人。",
                "决定球员多快读懂比赛走势。模组让盯人、站位与抢断共同辅助预判，防守好手不再只靠速度追人。",
                "Controls how quickly a player reads play. Marking, Positioning and Tackling now feed it, so defenders win on brains.",
                "경기 흐름을 얼마나 빨리 읽는지 결정합니다. 일대일 마크·위치 선정·태클이 예측력을 보조해 지능형 수비수가 빛을 발합니다.",
                "展開を読む速さを左右します。マーク・ポジショニング・タックルが予測力を補い、スピード頼みでない知的な守備が活きます。",
            ),
        ),
        // Vision
        25 => (
            pick(
                lang,
                "讓組織核心真正送出撕裂防線的傳球",
                "让组织核心真正送出撕裂防线的传球",
                "Playmakers finally thread passes that split a defence",
                "플레이메이커가 수비 라인을 가르는 킬패스를 찔러 넣습니다",
                "司令塔が守備網を切り裂くスルーパスを通せるようになります",
            ),
            pick(
                lang,
                "原版引擎對傳球重視不足；模組將傳球與技術匯入視野通道並拉開差距，讓組織核心能真正送出撕裂防線的直塞球。",
                "原版引擎对传球重视不足；模组将传球与技术汇入视野通道并拉开差距，让组织核心真正送出撕裂防线的直塞球。",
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
                "Skilful dribblers become a genuine threat",
                "발기술이 뛰어난 드리블러가 진짜 위협이 됩니다",
                "足元の巧いドリブラーが確かな脅威になります",
            ),
            pick(
                lang,
                "融入技術、平衡與才華，讓腳下細膩的球員過人更有威脅，不再被體能型邊鋒完全取代。",
                "融入技术、平衡与才华，让脚下细腻的球员过人更有威胁，不再被体能型边锋完全取代。",
                "Technique, Balance and Flair now power Dribbling, so skilful players beat their man instead of losing out to athletic wingers.",
                "개인기·균형 감각·천재성이 드리블을 뒷받침해, 피지컬형 윙어에게 밀리지 않고 기술로 수비를 제칩니다.",
                "テクニック・バランス・直観力がドリブルを支え、身体能力重視のウインガーに埋もれず技術で相手を剥がせます。",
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
                "結合鎮定度放大門前終結差距，頂級射手把握機會更穩定，低射門球員更容易浪費單刀。",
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
                "순간 속도는 여전히 강점이지만 모든 걸 압도하지는 않습니다",
                "加速力は武器のまま、単体での支配力を抑えます",
            ),
            pick(
                lang,
                "適度收斂純爆發力的統治力，讓高球商與細膩型球員有足夠空間反制。",
                "适度收敛纯爆发力的统治力，让高球商与细腻型球员有足够空间反制。",
                "Moderates raw Acceleration dominance so technically and tactically gifted players can compete.",
                "순수 순간 속도의 편중을 적절히 완화해 기술·지능형 선수들이 대등하게 경쟁할 수 있습니다.",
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
                "위치 선정·일대일 마크·판단력을 함께 반영해, 믿음직한 수비수가 90분 내내 마크를 놓치는 실수를 줄입니다.",
                "ポジショニング・マーク・判断力を反映し、堅実なDFが試合終盤まで相手を見失いにくくなります。",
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
                "ヘディングと勇敢さを反映し、ジャンプ到達点だけでなくヘディングの上手い選手も空中戦を制します。",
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
                "활동량과 위치 선정을 반영해 팀플레이가 좋은 선수가 전술을 꾸준히 따릅니다. 기본 설정에서는 격차를 키우지 않습니다.",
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
                "ヘディングの質の上下差を広げ、空中戦を左右するジャンプ到達点チャンネルの 15% を担います。",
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
                "マーク能力の差を広げつつ予測力と集中力にも寄与し、密着守備に長けたDFが簡単には外されなくなります。",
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
                "拉開傳球強弱差距，讓 18 分傳球大師在場上真正甩開 12 分普通球員，並同時餵給視野通道。",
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
                "単体はバニラ維持、ジャンプ到達点の補助元",
            ),
            pick(
                lang,
                "本身數值與原版相同，預設以 10% 的比重幫助彈跳爭頂。",
                "本身数值与原版相同，默认以 10% 的比重辅助弹跳争顶。",
                "Its own value matches vanilla. By default it contributes 10% to the Jumping Reach channel.",
                "대담성 자체는 순정과 동일하며, 기본 설정에서 점프 거리 채널에 10% 비중으로 기여합니다.",
                "勇敢さ自体はバニラと同一で、初期設定ではジャンプ到達点チャンネルへ 10% 寄与します。",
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
                "拉開無球跑動強弱差距，讓懂得讀懂空檔的球員更常出現在威脅位置。",
                "拉开无球跑动强弱差距，让懂得读懂空档的球员更常出现在威胁位置。",
                "Widens Off the Ball separation so players who read space turn up in dangerous areas more often.",
                "오프 더 볼 격차를 넓혀 공간을 읽는 선수가 결정적 위치에 더 자주 나타납니다.",
                "オフ ザ ボールの差を広げ、スペースを読む選手が危険な位置へ入りやすくなります。",
            ),
        ),
        // Positioning
        35 => (
            pick(
                lang,
                "站位好的後衛先一步封住路線",
                "站位好的后卫先一步封住路线",
                "Well-positioned defenders close lanes first",
                "위치 선정이 좋은 수비수가 패스 길을 먼저 차단합니다",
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
                "単体はバニラ維持、スタミナ・連携の補助元",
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
                "ネイティブ DLL が受け付ける 15〜68 範囲のカスタムスロットです。格差倍率や関連能力の配合を自由に設定できます。",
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
                    "본인의 {n} 수치가 12이고 연관 능력치가 모두 18이라면, 경기 체감은 {help_ex_12_18:.1}로 조정됩니다(미혼합 시 {feel_12:.1})."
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
                    "본인의 {n} 수치가 12이고 연관 능력치가 모두 18이라면, 경기 체감은 {help_ex_12_18:.1}로 유지됩니다(미혼합 시 {feel_12:.1})."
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
                Lang::Ko => format!("{n}: 연관 속성 구성 또는 세부 비중 조정"),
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
            Lang::Ja => format!("目標 {target_pct}% ・ 実効 {eff_pct}%（ウィンドウ上限）"),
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
            "背景 Full Detail 含む",
        ),
        MatchScope::WatchedOnly => pick(
            lang,
            "僅觀看比賽",
            "仅观看比赛",
            "Watched only",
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
            "背景の AI vs AI を含むすべての Full Detail 試合に適用されます（QME は元より影響外）",
        ),
        MatchScope::WatchedOnly => pick(
            lang,
            "僅套用於你進入觀看的比賽（含預定觀戰 AI vs AI）；背景 Full Detail AI vs AI、賽前即時結果與度假維持 100% 原版",
            "仅应用于你进入观看的比赛（含预定观战 AI vs AI）；后台 Full Detail AI vs AI、赛前即时结果与度假保持 100% 原版",
            "Remaps only matches you watch (incl. scheduled spectated AI vs AI); background Full Detail AI vs AI, pre-kickoff Instant Result, and Holiday stay 100% vanilla",
            "직접 관전하는 경기(예약 관전 AI vs AI 포함)만 적용됩니다. 백그라운드 Full Detail AI vs AI, 경기 전 즉시 결과, 휴가는 100% 순정 유지",
            "観戦する試合（予定観戦 AI vs AI 含む）のみ適用。背景の Full Detail AI vs AI・試合前インスタントリザルト・休暇は 100% バニラ維持",
        ),
    }
}

/// Toast feedback message when the user toggles `MatchScope`.
pub fn match_scope_toast(scope: MatchScope, lang: Lang) -> &'static str {
    match scope {
        MatchScope::All => pick(
            lang,
            "已切換為「所有比賽」：所有 Full Detail 比賽（含背景 AI vs AI）皆會套用設定（記得「套用至 FM27」）",
            "已切换为「所有比赛」：所有 Full Detail 比赛（含后台 AI vs AI）都会应用设置（记得「应用至 FM27」）",
            "Scope: All Matches — all Full Detail matches (incl. background AI vs AI) receive remaps (use Apply to FM27 to take effect)",
            "적용 범위: 모든 경기 — 백그라운드 AI vs AI 포함 모든 Full Detail 경기에 적용됩니다 ('FM27에 적용' 필요)",
            "適用範囲：すべての試合 — 背景の AI vs AI を含むすべての Full Detail 試合に適用されます（「FM27へ反映」で反映）",
        ),
        MatchScope::WatchedOnly => pick(
            lang,
            "已切換為「僅觀看比賽」：背景 Full Detail AI vs AI 維持原版，僅套用於你進入觀看的比賽（記得「套用至 FM27」）",
            "已切换为「仅观看比赛」：后台 Full Detail AI vs AI 保持原版，仅应用于你进入观看的比赛（记得「应用至 FM27」）",
            "Scope: Watched Only — background Full Detail AI vs AI stays vanilla; only live/watched matches are remapped (use Apply to FM27 to take effect)",
            "적용 범위: 관전 경기만 — 백그라운드 Full Detail AI vs AI는 원판 유지, 직접 관전하는 경기만 적용됩니다 ('FM27에 적용' 필요)",
            "適用範囲：観戦試合のみ — 背景の Full Detail AI vs AI はバニラ維持、観戦する試合のみ適用されます（「FM27へ反映」で反映）",
        ),
    }
}

/// "<Star Flair> <mode>" for change summaries; config-only modes show the feature name alone.
pub fn star_flair_with_mode(mode: crate::model::StarFlairMode, lang: Lang) -> String {
    let feature = vocab::star_flair_feature_name(lang);
    match vocab::star_flair_mode_name(mode, lang) {
        Some(name) => format!("{feature} {name}"),
        None => feature.to_string(),
    }
}

/// Toast suffix when a preset leaves Star Flair on.
pub fn star_flair_stays_on_note(mode: crate::model::StarFlairMode, lang: Lang) -> String {
    let feature = vocab::star_flair_feature_name(lang);
    match (vocab::star_flair_mode_name(mode, lang), lang) {
        (Some(name), Lang::ZhTw) => format!("（{feature}仍開啟：{name}）"),
        (Some(name), Lang::ZhCn) => format!("（{feature}仍开启：{name}）"),
        (Some(name), Lang::En) => format!(" ({feature} stays on: {name})"),
        (Some(name), Lang::Ko) => format!(" ({feature} 유지: {name})"),
        (Some(name), Lang::Ja) => format!("（{feature}は有効のまま：{name}）"),
        (None, Lang::ZhTw) => format!("（{feature}仍開啟）"),
        (None, Lang::ZhCn) => format!("（{feature}仍开启）"),
        (None, Lang::En) => format!(" ({feature} stays on)"),
        (None, Lang::Ko) => format!(" ({feature} 유지)"),
        (None, Lang::Ja) => format!("（{feature}は有効のまま）"),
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
        (HookRefusal::ExportProfileCfg, Lang::ZhCn) => format!("尚未写入配置文件：目标文件夹内的{plugin}（fm27_engine_hook.dll）为不支持「{feat}」的旧版，请先关闭 FM27 并使用「{apply}」更新{plugin}"),
        (HookRefusal::ExportProfileCfg, Lang::En) => format!("Config file was not written: the {plugin} (fm27_engine_hook.dll) in the selected folder is an older version without {feat} support. Close FM27 and run {apply} first to update the {plugin}."),
        (HookRefusal::ExportProfileCfg, Lang::Ko) => format!("설정 파일을 쓰지 않았습니다: 선택한 폴더의 {plugin}(fm27_engine_hook.dll)이 '{feat}' 기능을 지원하지 않는 구버전입니다. 먼저 FM27을 종료하고 '{apply}'으로 {plugin}을 업데이트하세요."),
        (HookRefusal::ExportProfileCfg, Lang::Ja) => format!("設定ファイルは書き込まれませんでした：選択フォルダ内の{plugin}（fm27_engine_hook.dll）が「{feat}」未対応の旧版です。先に FM27 を終了し「{apply}」で{plugin}を更新してください。"),
        (HookRefusal::ExportLevers, Lang::ZhTw) => format!("尚未寫入 levers.cfg：目標資料夾內的{plugin}（fm27_engine_hook.dll）為不支援「{feat}」的舊版，請先關閉 FM27 並使用「{apply}」更新{plugin}"),
        (HookRefusal::ExportLevers, Lang::ZhCn) => format!("尚未写入 levers.cfg：目标文件夹内的{plugin}（fm27_engine_hook.dll）为不支持「{feat}」的旧版，请先关闭 FM27 并使用「{apply}」更新{plugin}"),
        (HookRefusal::ExportLevers, Lang::En) => format!("levers.cfg was not written: the {plugin} (fm27_engine_hook.dll) in the selected folder is an older version without {feat} support. Close FM27 and run {apply} first to update the {plugin}."),
        (HookRefusal::ExportLevers, Lang::Ko) => format!("levers.cfg를 쓰지 않았습니다: 선택한 폴더의 {plugin}(fm27_engine_hook.dll)이 '{feat}' 기능을 지원하지 않는 구버전입니다. 먼저 FM27을 종료하고 '{apply}'으로 {plugin}을 업데이트하세요."),
        (HookRefusal::ExportLevers, Lang::Ja) => format!("levers.cfg は書き込まれませんでした：選択フォルダ内の{plugin}（fm27_engine_hook.dll）が「{feat}」未対応の旧版です。先に FM27 を終了し「{apply}」で{plugin}を更新してください。"),
        (HookRefusal::DeployLocked, Lang::ZhTw) => format!("尚未寫入 levers.cfg：舊版{plugin}（fm27_engine_hook.dll，不支援「{feat}」）正被執行中的 FM27 鎖定或為唯讀而未覆寫，請先關閉 FM27（或解除唯讀）後再次點擊「{now}」以更新 DLL"),
        (HookRefusal::DeployLocked, Lang::ZhCn) => format!("尚未写入 levers.cfg：旧版{plugin}（fm27_engine_hook.dll，不支持「{feat}」）正被运行中的 FM27 锁定或为只读而未覆写，请先关闭 FM27（或解除只读）后再次点击「{now}」以更新 DLL"),
        (HookRefusal::DeployLocked, Lang::En) => format!("levers.cfg was not written: the existing older {plugin} (fm27_engine_hook.dll, without {feat} support) is locked by a running FM27 process or read-only. Close FM27 (or clear read-only) and click {now} again to update the DLL."),
        (HookRefusal::DeployLocked, Lang::Ko) => format!("levers.cfg를 쓰지 않았습니다: '{feat}' 기능을 지원하지 않는 구버전 {plugin}(fm27_engine_hook.dll)이 실행 중인 FM27에 잠겨 있거나 읽기 전용입니다. FM27을 종료(또는 읽기 전용 해제)한 뒤 '{now}'을 다시 클릭하세요."),
        (HookRefusal::DeployLocked, Lang::Ja) => format!("levers.cfg は書き込まれませんでした：「{feat}」未対応の旧版{plugin}（fm27_engine_hook.dll）が起動中の FM27 によりロック中または読み取り専用です。FM27 を終了（または読み取り専用解除）後、再度「{now}」を押してください。"),
        (HookRefusal::DeployUnbundled, Lang::ZhTw) => format!("尚未寫入 levers.cfg：遊戲資料夾內的{plugin}（fm27_engine_hook.dll）為不支援「{feat}」的舊版，且目前開發建置未內嵌新版 DLL（請以 scripts/build-release.ps1 建置完整版後再「{apply}」）"),
        (HookRefusal::DeployUnbundled, Lang::ZhCn) => format!("尚未写入 levers.cfg：游戏文件夹内的{plugin}（fm27_engine_hook.dll）为不支持「{feat}」的旧版，且当前开发构建未内嵌新版 DLL（请以 scripts/build-release.ps1 构建完整版后再「{apply}」）"),
        (HookRefusal::DeployUnbundled, Lang::En) => format!("levers.cfg was not written: the existing {plugin} (fm27_engine_hook.dll) in the game folder is an older build without {feat} support, and this dev build does not bundle DLLs (build with scripts/build-release.ps1)."),
        (HookRefusal::DeployUnbundled, Lang::Ko) => format!("levers.cfg를 쓰지 않았습니다: 게임 폴더의 {plugin}(fm27_engine_hook.dll)이 '{feat}' 기능을 지원하지 않는 구버전이며 이 개발 빌드에는 DLL이 포함되어 있지 않습니다 (scripts/build-release.ps1로 빌드하세요)."),
        (HookRefusal::DeployUnbundled, Lang::Ja) => format!("levers.cfg は書き込まれませんでした：ゲームフォルダ内の{plugin}（fm27_engine_hook.dll）が「{feat}」未対応の旧版であり、この開発ビルドには DLL が同梱されていません（scripts/build-release.ps1 でビルドしてください）。"),
        (HookRefusal::DeployOldSource, Lang::ZhTw) => format!("尚未寫入 levers.cfg：所選 Mod 來源內的{plugin}（fm27_engine_hook.dll）為不支援「{feat}」的舊版，請改用新版 Mod 來源或內建版本後再「{apply}」"),
        (HookRefusal::DeployOldSource, Lang::ZhCn) => format!("尚未写入 levers.cfg：所选 Mod 来源内的{plugin}（fm27_engine_hook.dll）为不支持「{feat}」的旧版，请改用新版 Mod 来源或内置版本后再「{apply}」"),
        (HookRefusal::DeployOldSource, Lang::En) => format!("levers.cfg was not written: the {plugin} (fm27_engine_hook.dll) in the selected mod source is an older version without {feat} support. Switch to a newer mod source or the bundled build, then run {apply} again."),
        (HookRefusal::DeployOldSource, Lang::Ko) => format!("levers.cfg를 쓰지 않았습니다: 선택한 모드 소스의 {plugin}(fm27_engine_hook.dll)이 '{feat}' 기능을 지원하지 않는 구버전입니다. 새 모드 소스나 내장 버전으로 바꾼 뒤 다시 '{apply}'을 실행하세요."),
        (HookRefusal::DeployOldSource, Lang::Ja) => format!("levers.cfg は書き込まれませんでした：選択した Mod ソース内の{plugin}（fm27_engine_hook.dll）が「{feat}」未対応の旧版です。新しい Mod ソースまたは内蔵版に切り替えてから再度「{apply}」を実行してください。"),
    }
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
                assert!(star.contains("fm27_engine_hook.dll"), "{lang:?} {at:?}: {star}");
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

    #[test]
    fn star_flair_mode_text_shows_display_names_never_config_keywords() {
        use crate::model::StarFlairMode;
        use fm27_tuner_core::vocab;
        let all = [
            StarFlairMode::Off,
            StarFlairMode::PlanA,
            StarFlairMode::PlanBAuto,
            StarFlairMode::PlanB2Pressing,
            StarFlairMode::PlanB1Commentary,
        ];
        for lang in Lang::ALL {
            for mode in all {
                let with_mode = star_flair_with_mode(mode, lang);
                let note = star_flair_stays_on_note(mode, lang);
                for text in [&with_mode, &note] {
                    assert!(text.contains(vocab::star_flair_feature_name(lang)), "{lang:?} {mode:?}: {text}");
                    assert!(!text.contains(mode.as_str()), "{lang:?} {mode:?} shows the keyword: {text}");
                    assert!(!text.contains("plan_"), "{lang:?} {mode:?}: {text}");
                    for old in [
                        "球星 Flair", "스타 Flair", "スター Flair",
                        "明星才华", "明星才華", "Star Flair", "스타 천재성", "スター直観力",
                    ] {
                        assert!(!text.contains(old), "{lang:?} {mode:?} still says {old}: {text}");
                    }
                    if let Some(name) = vocab::star_flair_mode_name(mode, lang) {
                        assert!(text.contains(name), "{lang:?} {mode:?}: {text}");
                    }
                    if matches!(lang, Lang::En | Lang::Ko) {
                        assert!(!has_cjk_or_fullwidth(text), "{lang:?} {mode:?}: {text}");
                    }
                }
            }
        }
    }

    /// Every zh-TW text the GUI can enumerate writes the game terms in Traditional characters.
    #[test]
    fn zh_tw_copy_writes_game_terms_in_traditional_characters() {
        use crate::engine::ENGINE_ATTRS;
        use crate::engine_i18n::{ENGINE_PAIRINGS, GLOSSARY};
        use crate::model::StarFlairMode;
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
        for mode in [
            StarFlairMode::Off,
            StarFlairMode::PlanA,
            StarFlairMode::PlanBAuto,
            StarFlairMode::PlanB2Pressing,
            StarFlairMode::PlanB1Commentary,
        ] {
            add(format!("{mode:?} with_mode"), &star_flair_with_mode(mode, lang));
            add(format!("{mode:?} note"), &star_flair_stays_on_note(mode, lang));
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
}
