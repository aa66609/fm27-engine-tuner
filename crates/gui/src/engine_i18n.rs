use crate::engine::{GlossaryTab, TextSpan};
use crate::i18n::{Lang, pick};

#[derive(Debug, Clone, Copy)]
pub struct LocalizedText {
    pub tw: &'static str,
    pub cn: &'static str,
    pub en: &'static str,
    pub ko: &'static str,
    pub ja: &'static str,
}

impl LocalizedText {
    pub const fn new(
        tw: &'static str,
        cn: &'static str,
        en: &'static str,
        ko: &'static str,
        ja: &'static str,
    ) -> Self {
        Self { tw, cn, en, ko, ja }
    }

    pub fn get(self, lang: Lang) -> &'static str {
        pick(lang, self.tw, self.cn, self.en, self.ko, self.ja)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GlossaryEntry5 {
    pub key: &'static str,
    pub tab: GlossaryTab,
    pub title: LocalizedText,
    pub short_label: LocalizedText,
    pub tip: LocalizedText,
    pub dict: LocalizedText,
}

impl GlossaryEntry5 {
    pub fn title_for(&self, lang: Lang) -> &'static str {
        self.title.get(lang)
    }

    pub fn short_for(&self, lang: Lang) -> &'static str {
        self.short_label.get(lang)
    }

    pub fn tip_for(&self, lang: Lang) -> &'static str {
        self.tip.get(lang)
    }

    pub fn dict_for(&self, lang: Lang) -> &'static str {
        self.dict.get(lang)
    }
}

/// Complete 16 glossary entries across 3 tabs in all 5 languages (zero `0x` hex addresses).
pub const GLOSSARY: &[GlossaryEntry5] = &[
    GlossaryEntry5 {
        key: "第一關預壓縮",
        tab: GlossaryTab::Conv,
        title: LocalizedText::new(
            "第一關預壓縮",
            "第一关预压缩",
            "Stage-1 Pre-compression",
            "1단계 사전 압축",
            "第1段階事前圧縮",
        ),
        short_label: LocalizedText::new(
            "第一關預壓縮",
            "第一关预压缩",
            "Stage-1 Pre-compression",
            "1단계 사전 압축",
            "第1段階事前圧縮",
        ),
        tip: LocalizedText::new(
            "FM 27.2.0 會先計算體力與客串扣分，再把多數屬性截斷在 100（唯獨才華滿血可安全破 100、9 項精神與工作投入可用 101–127 護盾、雙腳須鎖 1–100），接著才把技術與精神打折保底。",
            "FM 27.2.0 会先结算体力与客串扣分，再把多数属性截断在 100（才华满血可安全超 100，9 项精神／工作投入支持 101–127 护盾，双脚须锁 1–100），最后对技术和精神类做打折保底。",
            "FM 27.2.0 caps most attributes at 100 after match modifiers (Flair safely boosts fresh up to 127; 9 Mental/Work Rate shields buffer fatigue and out-of-position drops up to 127; keep feet in 1–100), then compresses Technical (0.60× +40) and Mental (0.75× +25).",
            "FM 27.2.0은 경기 보정 후 대부분 능력치를 100으로 제한합니다(천재성은 최상 컨디션에서도 100 초과 유효, 정신·활동량 9개는 101–127 완충, 양발은 1–100 유지). 이어 기술(60%+40)·정신(75%+25)을 크게 압축합니다.",
            "FM 27.2.0 は試合補正後に大半の能力を 100 で頭打ちにします（直観力は万全時でも 100 超が有効、メンタル・運動量 9 項目は 101–127 が緩衝枠、両足は 1–100 厳守）。続いてテクニカル (0.60×+40)・メンタル (0.75×+25) を圧縮します。",
        ),
        dict: LocalizedText::new(
            "FM 27.2.0 比賽引擎會先套用疲勞與客串等場上修正，再把多數屬性截斷在 100（唯獨才華因先折半再加戰術創造自由度，滿血時可安全突破 100；9 項精神與工作投入可用 101–127 當護盾吸收疲勞和客串扣分；左／右腳雖不受 100 上限截斷，但超出 1–100 會反轉切入角度與權重，務必鎖在 1–100），接著再將技術與精神類打折保底。",
            "FM 27.2.0 比赛引擎会先结算疲劳、客串等场上修正，再把多数属性截断在上限 100（才华因先折半再加战术创造自由度，满血也能安全突破 100；9 项精神／工作投入可用 101–127 抵消重度疲劳与客串扣分；左／右脚虽然不受 100 截断，但超过 100 或低于 1 会反转内切角度与转身权重，必须锁在 1–100），最后再对技术和精神类做打折保底。",
            "FM 27.2.0 applies fatigue and out-of-position modifiers first, then caps most attributes at 100 before category compression (Flair safely boosts when fresh up to Creative Freedom 15; 9 Mental and Work Rate attributes use 101–127 to absorb fatigue and out-of-position drops; Left/Right Foot bypass the cap but break angles and turn bias outside 1–100).",
            "FM 27.2.0 경기 엔진은 피로·비주포지션 보정을 먼저 적용한 뒤 대부분 능력치를 원값 100으로 제한합니다(천재성은 최상 컨디션에서도 100 초과가 안전하게 적용되고, 정신·활동량 9개는 101–127 구간으로 완충하며, 양발은 1–100을 벗어나면 각도·가중치가 왜곡됩니다). 그다음 1단계 하한 압축이 실행됩니다.",
            "FM 27.2.0 の試合エンジンは疲労やポジション適性外の補正を先に計算してから、大半の能力を内部値 100 で頭打ちにします（直観力は万全時でも安全に 100 超が有効、メンタル・運動量の 9 項目は 101–127 で減点を緩衝、両足は 1–100 を外れると角度やターン挙動が破綻するため厳禁）。その後に第1段階事前圧縮がかかります。",
        ),
    },
    GlossaryEntry5 {
        key: "第二關曲線",
        tab: GlossaryTab::Conv,
        title: LocalizedText::new(
            "第二關曲線",
            "第二关曲线",
            "Stage-2 Curve",
            "2단계 곡선",
            "第2段階カーブ",
        ),
        short_label: LocalizedText::new(
            "第二關曲線",
            "第二关曲线",
            "Stage-2 Curve",
            "2단계 곡선",
            "第2段階カーブ",
        ),
        tip: LocalizedText::new(
            "預壓縮後再依引擎曲線換算成實得值；多數核心屬性採對半 50 分制，少數採 40／34 分制或 11–30 壓縮區間。",
            "预压缩后再依引擎曲线换算成实得值；多数核心属性采对半 50 分制，少数采 40／34 分制或 11–30 压缩区间。",
            "Maps Stage-1 values into match scales: most core stats use a halved 50-pt scale, others 40/34-pt or 11–30.",
            "1단계 값을 경기 실효치로 변환합니다. 대부분 절반 50점제이며 일부는 40/34점제 또는 11–30 구간입니다.",
            "第1段階の値を実効値へ変換します。多くは半減50点制で、一部は40/34点制や11–30の狭帯域に入ります。",
        ),
        dict: LocalizedText::new(
            "預壓縮後再經引擎曲線換算成最終實得值。多數核心屬性採對半 50 分制，少數採 40 分制、34 分制、高分加權制，或被壓進 11–20／11–30 窄區間。",
            "预压缩后再经引擎曲线换算成最终实得值。多数核心属性采对半 50 分制，少数采 40 分制、34 分制、高分加权制，或被压进 11–20／11–30 窄区间。",
            "Converts Stage-1 values into final match-engine integers. Most core attributes map onto a 50-pt scale, some use 40-pt or 34-pt, and Strength/Stamina squeeze into 11–30.",
            "사전 압축 결과를 최종 경기 엔진 정수로 변환합니다. 핵심 항목은 대부분 50점제이며, 일부는 40/34점제, 몸싸움·지구력은 11–30 구간으로 압축됩니다.",
            "事前圧縮後の数値を最終的な試合エンジン値へ変換します。多くは50点制、一部は40/34点制で、強靭さ・スタミナは11–30へ圧縮されます。",
        ),
    },
    GlossaryEntry5 {
        key: "豁免不壓縮",
        tab: GlossaryTab::Conv,
        title: LocalizedText::new(
            "豁免不壓縮",
            "豁免不压缩",
            "Exempt (No Compression)",
            "압축 면제",
            "圧縮免除",
        ),
        short_label: LocalizedText::new(
            "豁免不壓縮",
            "豁免不压缩",
            "Exempt",
            "압축 면제",
            "圧縮免除",
        ),
        tip: LocalizedText::new(
            "才華、團隊合作、工作投入、反應、一對一與雙腳會跳過第一關打折保底，原值直接進第二關。",
            "才华、团队合作、工作投入、反应、一对一与双脚会跳过第一关打折保底，原值直接进第二关。",
            "Flair, Teamwork, Work Rate, Reflexes, One-on-Ones, and feet skip Stage-1 compression completely.",
            "천재성, 팀워크, 활동량, 반사 신경, 일대일 방어, 양발은 1단계 압축을 건너뛰고 원값 그대로 2단계로 갑니다.",
            "直観力・チームワーク・運動量・反射神経・1対1・両足は第1段階圧縮を通らず原値のまま第2段階へ進みます。",
        ),
        dict: LocalizedText::new(
            "引擎豁免名單與雙腳、門將反應／一對一會跳過第一關打折保底，原值不灌水也不縮水，直接進入第二關曲線換算。",
            "引擎豁免名单与双脚、门将反应／一对一会跳过第一关打折保底，原值不灌水也不缩水，直接进入第二关曲线换算。",
            "Exempt attributes bypass Stage-1 floor padding and pass their raw values directly into Stage-2 without inflating weak scores.",
            "엔진 면제 목록과 양발, 골키퍼 반사 신경·일대일 방어는 1단계 하한 보정을 거치지 않고 원값 그대로 2단계 곡선에 들어갑니다.",
            "免除対象と両足、GKの反射神経・1対1は第1段階の底上げを受けず、そのまま第2段階カーブで換算されます。",
        ),
    },
    GlossaryEntry5 {
        key: "12 分錨點",
        tab: GlossaryTab::Conv,
        title: LocalizedText::new(
            "曲線錨點（寫實：12–13 分）",
            "曲线锚点（写实：12–13 分）",
            "Curve Anchor (Realism: 12–13)",
            "곡선 기준점 (리얼리즘: 12–13점)",
            "カーブのアンカー（リアル：12–13点）",
        ),
        short_label: LocalizedText::new(
            "曲線錨點",
            "曲线锚点",
            "Curve Anchor",
            "곡선 기준점",
            "カーブのアンカー",
        ),
        tip: LocalizedText::new(
            "調整倍率時，曲線繞著錨點展開或收斂。寫實依屬性採用約 12–13 分的錨點；自訂曲線也可固定在頂端 20 分。",
            "调整倍率时，曲线围绕锚点展开或收敛。写实按属性选用约 12–13 分的锚点；自定义曲线也可固定在顶端 20 分。",
            "Changing the multiplier stretches or compresses the curve around its anchor. Realism uses ratings near 12–13 by attribute. Custom curves can also anchor at 20.",
            "배율을 바꾸면 기준점을 중심으로 격차가 커지거나 줄어듭니다. 리얼리즘은 능력치별로 12–13점 부근을, 사용자 지정 곡선은 최고점인 20점도 기준으로 삼을 수 있습니다.",
            "倍率を変えるとアンカーを中心に差が広がったり縮まったりします。「リアル」は能力ごとに12–13点付近を使い、カスタムでは最高の20点も基準にできます。",
        ),
        dict: LocalizedText::new(
            "錨點是套用上下限前，輸入與輸出相等的位置。寫實依屬性採用原始值 58、60.5、61 或 65，畫面顯示約 12–13 分。自訂曲線可固定中段，也可固定頂端 20 分（原始值 100），只向下拉開差距。",
            "锚点是应用上下限前，输入与输出相等的位置。写实按属性采用原始值 58、60.5、61 或 65，显示为约 12–13 分。自定义曲线可以固定中段，也可以固定顶端 20 分（原始值 100），只向下拉开差距。",
            "At the anchor, input equals output before clamping. Realism uses raw 58, 60.5, 61 or 65 depending on the attribute, displayed as 12–13. Custom curves can hold the middle steady or pin rating 20 (raw 100) and stretch downward.",
            "기준점에서는 상하한을 적용하기 전의 입력값과 출력값이 같습니다. 리얼리즘은 능력치별로 원값 58, 60.5, 61 또는 65를 사용하며 화면에는 12–13점으로 표시합니다. 사용자 지정 곡선은 중간 지점이나 최고점인 20점(원값 100)을 고정할 수 있습니다.",
            "アンカーは上下限を適用する前の入力と出力が等しい点です。「リアル」では能力に応じて内部値58、60.5、61、65を使い、12–13点と表示します。カスタムでは中間点を固定するほか、最高の20点（内部値100）を固定して下方向に差を広げることもできます。",
        ),
    },
    GlossaryEntry5 {
        key: "全距",
        tab: GlossaryTab::Conv,
        title: LocalizedText::new(
            "全距（1–20 分落差）",
            "全距（1–20 分落差）",
            "Effective Span (1–20)",
            "유효 폭 (1–20 격차)",
            "実効レンジ（1–20差）",
        ),
        short_label: LocalizedText::new("全距", "全距", "Span", "유효 폭", "レンジ"),
        tip: LocalizedText::new(
            "同一屬性 20 分與 1 分在引擎裡的實得落差；全距越寬，球星與普通球員的差距越有感。",
            "同一属性 20 分与 1 分在引擎里的实得落差；全距越宽，球星与普通球员的差距越有感。",
            "Engine difference between rating 20 and rating 1 — a wider span produces clearer on-pitch separation.",
            "같은 능력치에서 20점과 1점의 엔진 실효치 차이입니다. 폭이 넓을수록 스타와 일반 선수의 차이가 뚜렷합니다.",
            "同じ能力で20点と1点が持つエンジン実効値の差です。広いほどスターと並の選手の差が体感しやすくなります。",
        ),
        dict: LocalizedText::new(
            "同一屬性從顯示 1 分到 20 分在引擎裡的實得差距。全距越寬，頂級球星與普通球員的場上表現分野越鮮明。",
            "同一属性从显示 1 分到 20 分在引擎里的实得差距。全距越宽，顶级球星与普通球员的场上表现分野越鲜明。",
            "Total engine-value distance from rating 1 to rating 20. Expanding compressed spans restores clear separation between world-class specialists and average players.",
            "표시 1점부터 20점까지 엔진 내부 실효치의 총 격차입니다. 압축된 폭을 넓힐수록 최정상급 선수와 일반 선수의 경기력 차이가 선명해집니다.",
            "表示1点から20点までのエンジン実効値の総差です。圧縮されたレンジを広げるほどトップ選手と標準選手の差が鮮明になります。",
        ),
    },
    GlossaryEntry5 {
        key: "模組負值區",
        tab: GlossaryTab::Conv,
        title: LocalizedText::new(
            "模組負值區",
            "Mod 负值区",
            "Mod Negative Zone",
            "모드 음수 구간",
            "Mod負値領域",
        ),
        short_label: LocalizedText::new(
            "模組負值區",
            "Mod 负值区",
            "Mod Negative Zone",
            "모드 음수 구간",
            "Mod負値領域",
        ),
        tip: LocalizedText::new(
            "FM 27.2.0 雖將 > 100 截斷，但負值區（最低 −60）仍完全不截斷，可抵銷原版保底加分並撐開全距。",
            "FM 27.2.0 虽将 > 100 截断，但负值区（最低 −60）仍完全不截断，可抵消原版保底加分并撑开全距。",
            "While FM 27.2.0 caps values > 100, negative raw values (down to −60) remain unclamped to cancel Stage-1 floor padding.",
            "FM 27.2.0은 100 초과 값을 제한하지만 음수 구간(최저 −60)은 제한하지 않아 원판 하한 보정을 그대로 상쇄할 수 있습니다.",
            "FM 27.2.0は100超を頭打ちにしますが、負値領域（最低−60）は制限されないため原版の底上げをそのまま相殺できます。",
        ),
        dict: LocalizedText::new(
            "雖然 FM 27.2.0 新增了非雙腳屬性上限 100 的截斷，但第一關仍以有號整數接收負值（技術最低 −60、視野／鎮定 −40、精神 −30）且不設負值截斷；模組正是利用這點由 20 分往下抵銷原版保底，把被壓扁的區間完整撐開。",
            "虽然 FM 27.2.0 新增了非双脚属性上限 100 的截断，但第一关仍以有符号整数接收负值（技术最低 −60、视野／镇定 −40、精神 −30）且不设负值截断；Mod 正是利用这点由 20 分往下抵消原版保底，把被压扁的区间完整撑开。",
            "Even though FM 27.2.0 caps non-foot values above 100, Stage-1 still accepts signed negative integers unclamped (down to −60 Technical, −40 Vision/Composure, −30 Mental). Stretching downward from rating 20 into this negative zone cancels vanilla floor padding across the full 1–20 range.",
            "FM 27.2.0에서 양발 외 100 초과 상한이 추가되었더라도 1단계는 부호 있는 음수(기술 −60, 시야·침착성 −40, 정신 −30)를 제한 없이 받아들입니다. 모드는 20점을 고정한 채 음수 구간으로 늘려 원판 하한 보정을 상쇄하고 전 구간 변별력을 복원합니다.",
            "FM 27.2.0で両足以外の100上限が追加されても、第1段階は符号付き負値（技術−60、視野・冷静さ−40、メンタル−30）を無制限に受け入れます。20点から負値側へ伸ばすことで原版の底上げを打ち消し、1–20全体の差を復元します。",
        ),
    },
    GlossaryEntry5 {
        key: "穩定發揮",
        tab: GlossaryTab::Read,
        title: LocalizedText::new(
            "穩定發揮",
            "稳定发挥",
            "Deterministic Reads",
            "안정 발휘",
            "安定反映",
        ),
        short_label: LocalizedText::new(
            "穩定發揮",
            "稳定发挥",
            "Steady",
            "안정 발휘",
            "安定反映",
        ),
        tip: LocalizedText::new(
            "每次判定都照能力實得值穩穩吃滿、不擲骰浮動；速度與爆發力幾乎全屬此類。",
            "每次判定都照能力实得值稳稳吃满、不掷骰浮动；速度与爆发力几乎全属此类。",
            "Full engine value applies every time with zero RNG roll — Pace & Acceleration are nearly 100% deterministic.",
            "주사위 난수 없이 매 판정마다 능력치 실효치가 그대로 적용됩니다. 주력과 가속도가 대표적입니다.",
            "乱数なしで毎回そのまま実効値が効く判定です。スピードと加速力はほぼ全て安定反映です。",
        ),
        dict: LocalizedText::new(
            "每次比賽判定都照球員實得數值穩穩吃滿、不看運氣浮動。速度與爆發力幾乎全數穩定發揮，這也是原版速度型球員特別強勢的主因。",
            "每次比赛判定都照球员实得数值稳稳吃满、不看运气浮动。速度与爆发力几乎全数稳定发挥，这也是原版速度型球员特别强势的主因。",
            "Reads that apply the player's scaled value directly with zero random dice rolls. Pace and Acceleration get their full value nearly every check, explaining why speed dominates vanilla FM27.",
            "난수 변동 없이 선수의 실효 능력치가 매번 100% 반영되는 판정입니다. 주력과 가속도가 거의 전부 이 방식이라 원판에서 피지컬 메타가 강합니다.",
            "乱数によるブレがなく実効値が毎回そのまま反映される判定です。スピード・加速力はほぼ安定反映のため原版では走力が圧倒的に強くなります。",
        ),
    },
    GlossaryEntry5 {
        key: "臨場擲骰",
        tab: GlossaryTab::Read,
        title: LocalizedText::new(
            "臨場擲骰",
            "临场掷骰",
            "RNG Dice Rolls",
            "임장 주사위",
            "乱数ダイス",
        ),
        short_label: LocalizedText::new(
            "臨場擲骰",
            "临场掷骰",
            "RNG",
            "주사위",
            "乱数ダイス",
        ),
        tip: LocalizedText::new(
            "判定前先擲隨機數浮動再套用能力值；比例越高，原版壓縮後的實力差越容易被運氣稀釋。",
            "判定前先掷随机数浮动再套用能力值；比例越高，原版压缩后的实力差越容易被运气稀释。",
            "Rolls a random number up to the attribute value; over 90% of Mental checks are rolled, diluting small vanilla gaps.",
            "판정 전에 0~능력치 사이의 난수를 굴립니다. 정신 능력은 90% 이상이 주사위라 작은 격차가 운에 묻힙니다.",
            "判定前に0～実効値の乱数を振ります。メンタルの9割以上は乱数判定のため、原版の狭い差は運に埋もれがちです。",
        ),
        dict: LocalizedText::new(
            "引擎判定前先隨機擲骰浮動再套用能力值。盯人、決斷、預判等高達九成以上靠擲骰，原版預壓縮後強弱差常被骰子雜訊淹沒。",
            "引擎判定前先随机掷骰浮动再套用能力值。盯人、决断、预判等高达九成以上靠掷骰，原版预压缩后强弱差常被骰子噪声淹没。",
            "Checks that draw a random roll from 0 to the effective stat. Over 90% of Marking, Decisions, and Anticipation checks are rolled, so vanilla's compressed gaps get drowned out by RNG noise.",
            "실효치 범위에서 난수를 뽑아 판정합니다. 일대일 마크·판단력·예측력은 90% 이상이 주사위 판정이라 원판의 좁은 실력 차가 난수에 쉽게 희석됩니다.",
            "実効値の範囲で乱数を引いて判定します。マーキング・判断力・予測力は9割超が乱数判定のため、原版の圧縮された差はノイズに埋もれます。",
        ),
    },
    GlossaryEntry5 {
        key: "直接查表",
        tab: GlossaryTab::Read,
        title: LocalizedText::new(
            "直接查表",
            "直接查表",
            "Direct Table Lookup",
            "직접 참조",
            "直接参照",
        ),
        short_label: LocalizedText::new(
            "直接查表",
            "直接查表",
            "Direct",
            "직접 참조",
            "直接参照",
        ),
        tip: LocalizedText::new(
            "少數判定不經擲骰，直接讀取球員屬性原值比對（如穩定、大賽發揮與部分門檻）。",
            "少数判定不经掷骰，直接读取球员属性原值比对（如稳定、大赛发挥与部分门槛）。",
            "Reads raw attribute values directly without RNG rolling (e.g. thresholds, Consistency, Leadership).",
            "주사위 없이 선수 능력치 원값을 직접 비교하는 소수 판정(꾸준함, 중요 경기, 조건 임계치 등)입니다.",
            "乱数を振らず能力値を直接比較する少数の判定（継続性・重要な試合・一部しきい値など）です。",
        ),
        dict: LocalizedText::new(
            "少數引擎情境不經臨場擲骰，直接查詢球員屬性表進行比對，常見於穩定、大賽發揮、領導力與部分條件門檻。",
            "少数引擎情境不经临场掷骰，直接查询球员属性表进行比对，常见于稳定、大赛发挥、领导力与部分条件门槛。",
            "Direct raw attribute lookups without RNG rolling — used for Consistency, Important Matches, Leadership, and certain threshold checks. Together with Deterministic and RNG Rolls they equal 100% of reads.",
            "난수를 거치지 않고 능력치 테이블을 직접 조회해 비교하는 판정입니다. 꾸준함, 중요 경기, 리더십 및 일부 조건 판정에 쓰입니다.",
            "乱数を介さず能力値テーブルを直接参照する判定です。継続性・重要な試合・リーダーシップや一部の条件チェックで使われます。",
        ),
    },
    GlossaryEntry5 {
        key: "Denuvo 加密保護區段",
        tab: GlossaryTab::Read,
        title: LocalizedText::new(
            "Denuvo 加密保護區段",
            "Denuvo 加密保护区段",
            "Denuvo Protected Section",
            "Denuvo 암호화 보호 구역",
            "Denuvo暗号化保護領域",
        ),
        short_label: LocalizedText::new(
            "Denuvo 加密保護區段",
            "Denuvo 加密保护区段",
            "Denuvo Protected Section",
            "Denuvo 암호화 보호 구역",
            "Denuvo暗号化保護領域",
        ),
        tip: LocalizedText::new(
            "遊戲主程式受防竄改加密保護的區域，無法靜態分析；本站資料皆來自未加密主引擎區段實測。",
            "游戏主程序受防篡改加密保护的区域，无法静态分析；本工具资料皆来自未加密主引擎区段实测。",
            "Encrypted anti-tamper code region excluded from static inspection; all data here comes from unencrypted match code.",
            "위변조 방지 암호화로 보호되어 정적 분석이 불가능한 영역입니다. 본 자료는 비암호화 엔진 실측 기반입니다.",
            "改ざん防止の暗号化領域で静的解析の対象外です。本ツールの数値は全て非暗号化エンジン部の実測です。",
        ),
        dict: LocalizedText::new(
            "FM27 主程式中受防竄改加密保護的程式區段，無法直接靜態分析；本工具所有數值、曲線與 17 條公式皆來自 FM27 未加密主引擎區段實測。",
            "FM27 主程序中受防篡改加密保护的程序区段，无法直接静态分析；本工具所有数值、曲线与 17 条公式皆来自 FM27 未加密主引擎区段实测。",
            "Encrypted anti-tamper sections of FM27 cannot be statically inspected. Every curve, read count, and 17 formulas in this tool come strictly from FM27's unencrypted match engine.",
            "FM27 실행 파일 내 암호화 보호 구역은 정적 분석할 수 없으며, 본 도구의 모든 곡선·판정 수·17개 공식은 비암호화 매치 엔진 실측 데이터입니다.",
            "FM27本体の暗号化保護領域は静的解析できないため、本ツールの曲線・判定回数・17公式はすべて非暗号化の試合エンジン実測値です。",
        ),
    },
    GlossaryEntry5 {
        key: "高壓傳球與接應決策",
        tab: GlossaryTab::Scene,
        title: LocalizedText::new(
            "高壓傳球與接應決策",
            "高压传球与接应决策",
            "Pressured Passing & Support Runs",
            "압박 패스 및 침투 판단",
            "プレス下のパス＆受け手判断",
        ),
        short_label: LocalizedText::new(
            "高壓傳球與接應決策",
            "高压传球与接应决策",
            "Pressured Passing & Support Runs",
            "압박 패스 및 침투 판단",
            "プレス下のパス＆受け手判断",
        ),
        tip: LocalizedText::new(
            "傳球找空檔時估算隊友衝刺接應速度",
            "传球找空档时估算队友冲刺接应速度",
            "Estimates a teammate's sprint speed into space when choosing a pass under pressure.",
            "압박 속에서 빈 공간으로 패스할 때 동료의 침투 주력을 추정합니다.",
            "プレス下でスペースへパスを出す際、味方の走り込み速度を見積もる判定です。",
        ),
        dict: LocalizedText::new(
            "傳球找空檔時估算隊友衝刺接應速度；在對手逼搶下，傳球、視野、鎮定、技術四項各占 25% 決定出球品質。",
            "传球找空档时估算队友冲刺接应速度；在对手逼抢下，传球、视野、镇定、技术四项各占 25% 决定出球质量。",
            "Uses the shared sprint speed formula to project teammate arrival speed into space while Passing, Vision, Composure, and Technique (25% each) govern pass quality under pressure.",
            "공유 스프린트 공식을 통해 빈 공간으로 쇄도하는 동료 속도를 계산하고, 압박 중 패스 품질은 패스·시야·침착성·개인기 각 25%로 결정합니다.",
            "共通のスプリント式で味方の到達速度を見積もり、プレス下のパス質はパス・視野・冷静さ・テクニック各25%で決まります。",
        ),
    },
    GlossaryEntry5 {
        key: "盤帶過人與加速突破",
        tab: GlossaryTab::Scene,
        title: LocalizedText::new(
            "盤帶過人與加速突破",
            "盘带过人与加速突破",
            "Dribble Burst & Acceleration",
            "드리블 돌파 및 가속",
            "ドリブル突破と加速",
        ),
        short_label: LocalizedText::new(
            "盤帶過人與加速突破",
            "盘带过人与加速突破",
            "Dribble Burst & Acceleration",
            "드리블 돌파 및 가속",
            "ドリブル突破と加速",
        ),
        tip: LocalizedText::new(
            "帶球瞬間起速突破能衝多遠",
            "带球瞬间起速突破能冲多远",
            "Computes how far a dribbler bursts past a defender when accelerating with the ball.",
            "볼을 몰고 순간 가속으로 돌파할 때 치고 나가는 거리를 계산합니다.",
            "ボール保持から一気に加速してどれだけ抜け出せるかを計算する判定です。",
        ),
        dict: LocalizedText::new(
            "帶球瞬間起速突破能衝多遠；由速度、爆發力與目前跑速決定衝刺距離，盤帶分數越高則觸球越密集黏腳。",
            "带球瞬间起速突破能冲多远；由速度、爆发力与当前跑速决定冲刺距离，盘带分数越高则触球越密集粘脚。",
            "Combines Pace, Acceleration, and current sprint speed for burst distance, while higher Dribbling tightens touch intervals to keep the ball close.",
            "주력·가속도·현재 속도로 돌파 거리를 정하고, 드리블이 높을수록 볼 터치 간격이 촘촘해져 공이 발에 붙습니다.",
            "スピード・加速力・現在速度で突破距離を決め、ドリブルが高いほどタッチ間隔が短く足元に収まります。",
        ),
    },
    GlossaryEntry5 {
        key: "體力消耗與疲勞計算",
        tab: GlossaryTab::Scene,
        title: LocalizedText::new(
            "體力消耗與疲勞計算",
            "体力消耗与疲劳计算",
            "Stamina Drain & Fatigue",
            "체력 소모 및 피로 계산",
            "スタミナ消費と疲労計算",
        ),
        short_label: LocalizedText::new(
            "體力消耗與疲勞計算",
            "体力消耗与疲劳计算",
            "Stamina Drain & Fatigue",
            "체력 소모 및 피로 계산",
            "スタミナ消費と疲労計算",
        ),
        tip: LocalizedText::new(
            "不同跑動強度對應的體力扣除",
            "不同跑动强度对应的体力扣除",
            "Calculates energy spent across running intensities and the resulting sprint slowdown.",
            "다양한 주행 강도에 따른 체력 차감과 피로 감속을 계산합니다.",
            "走行強度に応じたスタミナ消費と疲労による減速を計算します。",
        ),
        dict: LocalizedText::new(
            "不同跑動強度對應的體力消耗，以 (122 − 耐力) ÷ 100 控管全場 13 處體力扣除；耐力同樣會吃身體類的士氣與戰術熟悉度修正，但原版被壓在 11–30 區間，消耗倍率只從 1.11× 降到 0.92×。",
            "不同跑动强度对应的体力扣除，按 (122 − 耐力) ÷ 100 决定全场 13 处体能消耗倍率；耐力仍受身体类士气与战术熟悉度修正，但原版把耐力压进 11–30 区间，消耗倍率只从 1.11× 降到 0.92×。",
            "Drives stamina drain across 13 match checks via (122 − Stamina) ÷ 100. Stamina still receives Physical morale and tactical familiarity modifiers, yet vanilla squeezes it into 11–30 so drain rates barely move (1.11× down to 0.92×).",
            "경기 중 13곳의 체력 소모를 (122 − 지구력) ÷ 100 배율로 계산합니다. 지구력에도 신체 분류의 사기·전술 숙련도 보정이 적용되지만 바닐라는 11–30 구간에 압축해 소모 배율이 1.11배에서 0.92배로밖에 변하지 않습니다.",
            "試合内 13 箇所のスタミナ消費を (122 − スタミナ) ÷ 100 の式で計算します。スタミナもフィジカル系の士気・戦術習熟補正を受けますが、バニラでは 11–30 へ圧縮されるため消費倍率は 1.11 倍→0.92 倍しか変わりません。",
        ),
    },
    GlossaryEntry5 {
        key: "1v1 搶斷追防對決",
        tab: GlossaryTab::Scene,
        title: LocalizedText::new(
            "1v1 搶斷追防對決",
            "1v1 抢断追防对决",
            "1v1 Tackling & Chase Duels",
            "1v1 태클 및 추격 경합",
            "1対1タックル＆チェイス",
        ),
        short_label: LocalizedText::new(
            "1v1 搶斷追防對決",
            "1v1 抢断追防对决",
            "1v1 Tackling & Chase Duels",
            "1v1 태클 및 추격 경합",
            "1対1タックル＆チェイス",
        ),
        tip: LocalizedText::new(
            "防守者追防與持球者擺脫的速度比拚",
            "防守者追防与持球者摆脱的速度比拼",
            "Head-to-head pursuit rating between a defender chasing and the ball carrier breaking away.",
            "수비수의 추격과 드리블러의 돌파 능력을 맞대결하는 판정입니다.",
            "守備側のチェイスと保持者の振り切りを競う1対1の速度・対人判定です。",
        ),
        dict: LocalizedText::new(
            "防守者追防與持球者擺脫的速度比拚；原版防守方有 83.3% 都在比速度、靈活與爆發力，「搶斷」本身僅占 16.7%。",
            "防守者追防与持球者摆脱的速度比拼；原版防守方有 83.3% 都在比速度、灵活与爆发力，“抢断”本身仅占 16.7%。",
            "In vanilla FM27, 83.3% of the defender's 1v1 chase score comes from Pace, Agility, and Acceleration, leaving Tackling itself at only 16.7%.",
            "원판 FM27의 1v1 수비 점수는 83.3%가 주력·민첩성·가속도 비중이며, 정작 태클 자체는 16.7%에 불과합니다.",
            "原版FM27の1対1守備スコアは83.3%がスピード・俊敏性・加速力で占められ、タックル自体は16.7%しかありません。",
        ),
    },
    GlossaryEntry5 {
        key: "射門與傳中判定",
        tab: GlossaryTab::Scene,
        title: LocalizedText::new(
            "射門與傳中判定",
            "射门与传中判定",
            "Shooting & Crossing Checks",
            "슈팅 및 크로스 판정",
            "シュート＆クロス判定",
        ),
        short_label: LocalizedText::new(
            "射門與傳中判定",
            "射门与传中判定",
            "Shooting & Crossing",
            "슈팅·크로스 판정",
            "シュート＆クロス",
        ),
        tip: LocalizedText::new(
            "依距離切換射門／遠射，並依禁區搶點優勢決定高球或低平傳中。",
            "依距离切换射门／远射，并依禁区抢点优势决定高球或低平传中。",
            "Blends Finishing into Long Shots by distance and picks aerial vs low crosses by box targets.",
            "거리에 따라 골 결정력·중거리 슛을 전환하고, 박스 안 동료 강점에 따라 공중·땅볼 크로스를 선택합니다.",
            "距離で決定力とロングシュートを切り替え、味方の強みに応じて高いクロスか低いクロスを選びます。",
        ),
        dict: LocalizedText::new(
            "運動戰 16.5 公尺內看射門、20.1 公尺外看遠射；傳中依禁區隊友制空與腳下優勢決定吊高球或低平球，逆足會受較弱腳明顯扣分。",
            "运动战 16.5 米内看射门、20.1 米外看远射；传中依禁区队友制空与脚下优势决定吊高球或低平球，逆足会受较弱脚明显扣分。",
            "Open-play shots use Finishing inside 16.5m and Long Shots beyond 20.1m; crossing compares aerial (3×Jumping Reach + Heading) vs ground (Finishing + First Touch), with steep weak-foot penalties.",
            "오픈 플레이 16.5m 이내에서는 골 결정력, 20.1m 밖에서는 중거리 슛을 봅니다. 크로스는 공중(점프 거리×3+헤더) 대 지상(골 결정력+퍼스트 터치)을 비교합니다.",
            "流れの中は16.5m以内が決定力・20.1m超がロングシュートを参照。クロスは空中(3×ジャンプ力+ヘディング)と地上(決定力+ファーストタッチ)を比較します。",
        ),
    },
    GlossaryEntry5 {
        key: "門將撲救與定位球",
        tab: GlossaryTab::Scene,
        title: LocalizedText::new(
            "門將撲救與定位球",
            "门将扑救与定位球",
            "Goalkeeping & Set Pieces",
            "골키퍼 선방 및 세트피스",
            "GKセーブ＆セットプレー",
        ),
        short_label: LocalizedText::new(
            "門將撲救與定位球",
            "门将扑救与定位球",
            "GK & Set Pieces",
            "GK·세트피스",
            "GK＆セットプレー",
        ),
        tip: LocalizedText::new(
            "涵蓋門將撲救距離、攔截高度、反應延遲，以及角球、任意球與界外球主罰排序。",
            "涵盖门将扑救距离、拦截高度、反应延迟，以及角球、任意球与界外球主罚排序。",
            "Covers GK dive reach, claim height, reaction delay, and corner/free-kick/throw-in taker rankings.",
            "골키퍼 다이빙 거리, 공중볼 차단 높이, 반응 지연 및 코너킥·프리킥·스로인 전담 순위를 다룹니다.",
            "GKのセービング距離・ハイボール到達点・反応遅延や、CK・FK・スローインのキッカー順位を扱います。",
        ),
        dict: LocalizedText::new(
            "門將判定涵蓋撲救距離、高球攔截高度、反應延遲與手控穩定度；定位球則依角球、任意球、遠射與技術加權決定主罰順位。",
            "门将判定涵盖扑救距离、高球拦截高度、反应延迟与手控稳定度；定位球则依角球、任意球、远射与技术加权决定主罚顺位。",
            "Computes goalkeeper dive distance, aerial claim height, reflex delay, and handling stability; set-piece taker rankings weight Corners, Free Kick Taking, Long Shots, and Technique.",
            "골키퍼의 다이빙 거리·차단 높이·반응 지연·핸들링 안정성을 계산하며, 세트피스는 코너킥·프리킥·중거리 슛·개인기 가중치로 전담 키커를 정합니다.",
            "GKの飛びつき距離・ハイボール到達点・反応遅延・キャッチ安定性を算出し、セットプレーはCK・FK・ロングシュート・テクニックの加重でキッカーを決めます。",
        ),
    },
];

pub fn glossary_by_key(key: &str) -> Option<&'static GlossaryEntry5> {
    GLOSSARY.iter().find(|g| g.key == key)
}

pub fn glossary_short_label(key: &'static str, lang: Lang) -> &'static str {
    glossary_by_key(key)
        .map(|g| g.short_for(lang))
        .unwrap_or(key)
}

/// Ordered longest-first glossary triggers for inline hover spans in any of the 5 languages.
const AUTO_TIP_KEYS: &[&str] = &[
    "Denuvo 加密保護區段",
    "高壓傳球與接應決策",
    "盤帶過人與加速突破",
    "體力消耗與疲勞計算",
    "1v1 搶斷追防對決",
    "第一關預壓縮",
    "第二關曲線",
    "豁免不壓縮",
    "模組負值區",
    "12 分錨點",
    "臨場擲骰",
    "穩定發揮",
    "直接查表",
];

/// Splits localized text into plain runs and interactive glossary hover spans.
/// Matches each glossary term's full localized title and maps it back to its canonical glossary key.
pub fn split_glossary_spans(text: &str, lang: Lang) -> Vec<TextSpan> {
    let mut triggers: Vec<(&'static str, &'static str)> = Vec::with_capacity(AUTO_TIP_KEYS.len());
    for &key in AUTO_TIP_KEYS {
        if let Some(g) = glossary_by_key(key) {
            triggers.push((g.title_for(lang), key));
        }
    }
    // Keep inline anchor mentions linked to the same glossary entry.
    let anchor_aliases: &[&str] = match lang {
        Lang::ZhTw => &["20 分錨點", "12 分錨點", "13 分錨點", "雙錨點"],
        Lang::ZhCn => &["20 分锚点", "12 分锚点", "13 分锚点", "双锚点"],
        Lang::En => &["20-Point Anchor", "12-Point Anchor", "13-Point Anchor", "Anchor 20", "Anchor 12", "Anchor 13", "Dual Anchor"],
        Lang::Ko => &["20점 기준점", "12점 기준점", "13점 기준점", "20점 앵커", "12점 앵커", "이중 기준점"],
        Lang::Ja => &["20点アンカー", "12点アンカー", "13点アンカー", "20点基準", "12点基準", "13点基準", "二重アンカー"],
    };
    for &alias in anchor_aliases {
        triggers.push((alias, "12 分錨點"));
    }
    // Sort longest first so longer phrases win ties
    triggers.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut best: Option<(usize, &'static str, &'static str)> = None;
        for &(needle, key) in &triggers {
            if needle.is_empty() {
                continue;
            }
            if let Some(pos) = rest.find(needle) {
                match best {
                    None => best = Some((pos, needle, key)),
                    Some((bp, bn, _)) if pos < bp || (pos == bp && needle.len() > bn.len()) => {
                        best = Some((pos, needle, key));
                    }
                    _ => {}
                }
            }
        }
        match best {
            Some((pos, needle, key)) => {
                if pos > 0 {
                    out.push(TextSpan::Plain(rest[..pos].to_string()));
                }
                out.push(TextSpan::Tip {
                    key,
                    text: needle.to_string(),
                });
                rest = &rest[pos + needle.len()..];
            }
            None => {
                out.push(TextSpan::Plain(rest.to_string()));
                break;
            }
        }
    }
    out
}

/* ---------- 17 Verified Match Pairings in all 5 Languages ---------- */

#[derive(Debug, Clone, Copy)]
pub struct WeightPart5 {
    pub label: LocalizedText,
    pub pct: f32,
    pub ids: &'static [i32],
}

#[derive(Debug, Clone, Copy)]
pub struct WeightBreakdown5 {
    pub label: LocalizedText,
    pub parts: &'static [WeightPart5],
}

#[derive(Debug, Clone, Copy)]
pub struct Formulas5 {
    pub tw: &'static [&'static str],
    pub cn: &'static [&'static str],
    pub en: &'static [&'static str],
    pub ko: &'static [&'static str],
    pub ja: &'static [&'static str],
}

impl Formulas5 {
    pub fn get(&self, lang: Lang) -> &'static [&'static str] {
        match lang {
            Lang::ZhTw => self.tw,
            Lang::ZhCn => self.cn,
            Lang::En => self.en,
            Lang::Ko => self.ko,
            Lang::Ja => self.ja,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EnginePairing5 {
    pub id: u8,
    pub title: LocalizedText,
    pub tag: LocalizedText,
    pub desc: LocalizedText,
    pub formulas: Formulas5,
    pub weight: Option<WeightBreakdown5>,
    pub attrs: &'static [i32],
}

pub const ENGINE_PAIRINGS: &[EnginePairing5] = &[
    EnginePairing5 {
        id: 1,
        title: LocalizedText::new(
            "衝刺與慢跑速度",
            "冲刺与慢跑速度",
            "Sprint & Jog Speed",
            "스프린트 및 조깅 속도",
            "スプリント＆ジョグ速度",
        ),
        tag: LocalizedText::new("移動物理", "移动物理", "Movement", "이동 물리", "移動物理"),
        desc: LocalizedText::new(
            "衝刺極速主要由「速度」線性拉升，並隨疲勞遞減；帶球時若工作投入擲骰失手，還會額外降速。",
            "冲刺极速主要由“速度”线性拉升，并随疲劳递减；带球时若工作投入掷骰失手，还会额外降速。",
            "Top sprint speed scales linearly with Pace and drops with fatigue; carrying the ball adds an extra slowdown if a Work Rate roll fails.",
            "최고 스프린트 속도는 주력에 비례해 올라가고 피로에 따라 감소합니다. 드리블 중 활동량 주사위에 실패하면 추가 감속됩니다.",
            "トップスピードはスピードに比例し疲労で低下します。ボール保持中に運動量の乱数判定を外すとさらに減速します。",
        ),
        formulas: Formulas5 {
            tw: &[
                "衝刺 = 基準 + 速度 ÷ 20 − 疲勞扣減",
                "帶球時工作投入擲骰失手：再隨機降速 0–0.5",
                "慢跑 = ⅓ 衝刺 + ⅔ (基準 − 疲勞)；同處同步載入爆發力、靈活、平衡",
                "共用場景：高壓傳球與接應決策、盤帶過人與加速突破、體力消耗與疲勞計算、1v1 搶斷追防對決",
            ],
            cn: &[
                "冲刺 = 基准 + 速度 ÷ 20 − 疲劳扣减",
                "带球时工作投入掷骰失手：再随机降速 0–0.5",
                "慢跑 = ⅓ 冲刺 + ⅔ (基准 − 疲劳)；同处同步载入爆发力、灵活、平衡",
                "共用场景：高压传球与接应决策、盘带过人与加速突破、体力消耗与疲劳计算、1v1 抢断追防对决",
            ],
            en: &[
                "Sprint = Base + Pace ÷ 20 − Fatigue penalty",
                "Failed Work Rate roll on the ball: extra −0 to −0.5 random speed drop",
                "Jog = ⅓ Sprint + ⅔ (Base − Fatigue); also loads Acceleration, Agility & Balance",
                "Shared scenes: Pressured Passing & Support Runs, Dribble Burst & Acceleration, Stamina Drain & Fatigue, 1v1 Tackling & Chase Duels",
            ],
            ko: &[
                "스프린트 = 기준 + 주력 ÷ 20 − 피로 감속",
                "드리블 중 활동량 주사위 실패 시: 추가 0–0.5 무작위 감속",
                "조깅 = ⅓ 스프린트 + ⅔ (기준 − 피로) (가속도·민첩성·균형 감각 동시 참조)",
                "공유 상황: 압박 패스 및 침투 판단, 드리블 돌파 및 가속, 체력 소모 및 피로 계산, 1v1 태클 및 추격 경합",
            ],
            ja: &[
                "スプリント = 基準 + スピード ÷ 20 − 疲労減速",
                "保持時に運動量ダイス失敗：さらに0～0.5のランダム減速",
                "ジョグ = ⅓ スプリント + ⅔ (基準 − 疲労)（加速力・俊敏性・バランスも同時参照）",
                "共通シーン：プレス下のパス＆受け手判断・ドリブル突破と加速・スタミナ消費と疲労計算・1対1タックル＆チェイス",
            ],
        },
        weight: None,
        attrs: &[53, 49, 57, 61, 44],
    },
    EnginePairing5 {
        id: 2,
        title: LocalizedText::new(
            "場地與天氣修正",
            "场地与天气修正",
            "Pitch & Weather Penalties",
            "구장 및 날씨 보정",
            "ピッチ＆天候補正",
        ),
        tag: LocalizedText::new("環境修正", "环境修正", "Environment", "환경 보정", "環境補正"),
        desc: LocalizedText::new(
            "泥濘、積雪、雨天與高溫都會讓身體屬性打折，越強壯的球員打折越少。",
            "泥泞、积雪、雨天与高温都会让身体属性打折，越强壮的球员打折越少。",
            "Mud, snow, wet turf, and extreme heat reduce physical ratings — stronger players lose less.",
            "진흙·눈·빗길·폭염에서는 피지컬 능력치가 감소하며, 몸싸움이 강할수록 손실이 적습니다.",
            "ぬかるみ・雪・雨天・猛暑ではフィジカル能力が割り引かれますが、強靭さが高いほど軽減されます。",
        ),
        formulas: Formulas5 {
            tw: &[
                "泥濘／積雪場地：速度、爆發力 × (70 + 強壯)%（強壯上限計 30）",
                "濕滑場地：速度、爆發力 × (85 + 強壯 ÷ 2)%（上限計 15）；平衡 ×0.80–0.95",
                "高溫 ≥ 31°C：工作投入 ×0.9",
            ],
            cn: &[
                "泥泞／积雪场地：速度、爆发力 × (70 + 强壮)%（强壮上限计 30）",
                "湿滑场地：速度、爆发力 × (85 + 强壮 ÷ 2)%（上限计 15）；平衡 ×0.80–0.95",
                "高温 ≥ 31°C：工作投入 ×0.9",
            ],
            en: &[
                "Mud / Snow pitch: Pace & Acceleration × (70 + Strength)% (Strength capped at 30)",
                "Wet pitch: Pace & Acceleration × (85 + Strength ÷ 2)% (capped at +15); Balance ×0.80–0.95",
                "Heat ≥ 31°C: Work Rate ×0.9",
            ],
            ko: &[
                "진흙/눈 구장: 주력·가속도 × (70 + 몸싸움)% (몸싸움 최대 30 적용)",
                "젖은 구장: 주력·가속도 × (85 + 몸싸움 ÷ 2)% (최대 +15), 균형 감각 ×0.80–0.95",
                "고온 ≥ 31°C: 활동량 ×0.9",
            ],
            ja: &[
                "ぬかるみ／雪：スピード・加速力 × (70 + 強靭さ)%（強靭さは上限30）",
                "濡れたピッチ：スピード・加速力 × (85 + 強靭さ ÷ 2)%（上限+15）、バランス ×0.80–0.95",
                "猛暑 ≥ 31°C：運動量 ×0.9",
            ],
        },
        weight: None,
        attrs: &[53, 49, 57, 51, 44],
    },
    EnginePairing5 {
        id: 3,
        title: LocalizedText::new(
            "射門能力依距離切換",
            "射门能力依距离切换",
            "Distance-Based Shot Rating",
            "거리에 따른 슈팅 능력치 전환",
            "距離に応じたシュート能力切替",
        ),
        tag: LocalizedText::new("射門判定", "射门判定", "Shooting", "슈팅 판정", "シュート判定"),
        desc: LocalizedText::new(
            "同樣是起腳，距離決定引擎看哪一項：禁區內拚射門，禁區外拚遠射。",
            "同样是起脚，距离决定引擎看哪一项：禁区内拼射门，禁区外拼远射。",
            "Shot distance decides which stat governs accuracy: Finishing inside the box, Long Shots outside.",
            "같은 슈팅이라도 거리에 따라 참조 능력치가 다릅니다. 박스 안은 골 결정력, 밖은 중거리 슛을 봅니다.",
            "同じシュートでも距離で参照能力が切り替わります。エリア内は決定力、エリア外はロングシュートです。",
        ),
        formulas: Formulas5 {
            tw: &[
                "運動戰：16.5 公尺內完全看射門，20.1 公尺外完全看遠射",
                "中間距離：由射門線性過渡到遠射；精準巧射／挑射取技術與射門較低者",
                "頭球攻門看頭球；點球看罰點球（集中高時有機會加 1）",
                "遠距任意球 = (3×任意球 + 1×遠射) ÷ 4",
            ],
            cn: &[
                "运动战：16.5 米内完全看射门，20.1 米外完全看远射",
                "中间距离：由射门线性过渡到远射；精准巧射／挑射取技术与射门较低者",
                "头球攻门看头球；点球看罚点球（集中高时有机会加 1）",
                "远距任意球 = (3×任意球 + 1×远射) ÷ 4",
            ],
            en: &[
                "Open play: 100% Finishing within 16.5m, 100% Long Shots beyond 20.1m",
                "Between 16.5m–20.1m: linear blend; placed shots / lobs use min(Technique, Finishing)",
                "Headers use Heading; Penalties use Penalty Taking (high Concentration can add +1)",
                "Long Free Kick = (3×Free Kick Taking + 1×Long Shots) ÷ 4",
            ],
            ko: &[
                "오픈 플레이: 16.5m 이내는 100% 골 결정력, 20.1m 밖은 100% 중거리 슛",
                "중간 거리: 골 결정력→중거리 슛 선형 전환, 감아차기·칩샷은 min(개인기, 골 결정력)",
                "헤더 슛은 헤더, 페널티킥은 페널티킥 적용 (집중력이 높으면 +1 보너스 가능)",
                "장거리 프리킥 = (3×프리킥 + 1×중거리 슛) ÷ 4",
            ],
            ja: &[
                "流れの中：16.5m以内は100%決定力、20.1m超は100%ロングシュート",
                "中間距離：決定力からロングシュートへ線形遷移。コントロール／ループはmin(テクニック, 決定力)",
                "ヘディングはヘディング、PKはペナルティーキックを参照（集中力が高いと+1の抽選あり）",
                "長距離FK = (3×フリーキック + 1×ロングシュート) ÷ 4",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("遠距任意球", "远距任意球", "Long Free Kick", "장거리 프리킥", "長距離FK"),
            parts: &[
                WeightPart5 {
                    label: LocalizedText::new("任意球", "任意球", "Free Kick Taking", "프리킥", "フリーキック"),
                    pct: 75.0,
                    ids: &[50],
                },
                WeightPart5 {
                    label: LocalizedText::new("遠射", "远射", "Long Shots", "중거리 슛", "ロングシュート"),
                    pct: 25.0,
                    ids: &[19],
                },
            ],
        }),
        attrs: &[17, 19, 18, 38, 23, 50, 68],
    },
    EnginePairing5 {
        id: 4,
        title: LocalizedText::new(
            "點球大戰出場順序",
            "点球大战出场顺序",
            "Penalty Shootout Order",
            "승부차기 키커 순번",
            "PK戦キッカー順",
        ),
        tag: LocalizedText::new("定位球", "定位球", "Set Pieces", "세트피스", "セットプレー"),
        desc: LocalizedText::new(
            "主教練排定點球大戰主罰順序：先看罰點球，再參考射門與臨場鎮定。",
            "主教练排定点球大战主罚顺序：先看罚点球，再参考射门与临场镇定。",
            "Ranks penalty shootout takers by Penalty Taking first, adjusted for fatigue, prior misses, Finishing, and Composure.",
            "승부차기 키커 순위는 페널티킥을 최우선으로 보고 골 결정력과 침착성을 보태 결정합니다.",
            "PK戦の順番はペナルティーキックを軸に、疲労・失敗回数・決定力・冷静さを加味して決まります。",
        ),
        formulas: Formulas5 {
            tw: &[
                "排序分 = 罰點球（疲勞時 ×0.5）− 3×罰失次數",
                "附加分 = ((2×射門 + 3×鎮定) ÷ 5 − 10) ÷ 3",
            ],
            cn: &[
                "排序分 = 罚点球（疲劳时 ×0.5）− 3×罚失次数",
                "附加分 = ((2×射门 + 3×镇定) ÷ 5 − 10) ÷ 3",
            ],
            en: &[
                "Base rank = Penalty Taking (×0.5 when fatigued) − 3×Prior misses",
                "Bonus = ((2×Finishing + 3×Composure) ÷ 5 − 10) ÷ 3",
            ],
            ko: &[
                "기본 점수 = 페널티킥 (피로 시 ×0.5) − 3×실축 횟수",
                "보너스 = ((2×골 결정력 + 3×침착성) ÷ 5 − 10) ÷ 3",
            ],
            ja: &[
                "基本点 = ペナルティーキック（疲労時 ×0.5）− 3×失敗回数",
                "加点 = ((2×決定力 + 3×冷静さ) ÷ 5 − 10) ÷ 3",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("附加分", "附加分", "Bonus Mix", "보너스 비중", "加点比率"),
            parts: &[
                WeightPart5 {
                    label: LocalizedText::new("鎮定", "镇定", "Composure", "침착성", "冷静さ"),
                    pct: 60.0,
                    ids: &[67],
                },
                WeightPart5 {
                    label: LocalizedText::new("射門", "射门", "Finishing", "골 결정력", "決定力"),
                    pct: 40.0,
                    ids: &[17],
                },
            ],
        }),
        attrs: &[23, 17, 67],
    },
    EnginePairing5 {
        id: 5,
        title: LocalizedText::new(
            "壓迫下的傳球品質",
            "压迫下的传球质量",
            "Pass Quality Under Pressure",
            "압박 상황 패스 품질",
            "プレス下のパス品質",
        ),
        tag: LocalizedText::new("傳球組織", "传球组织", "Passing", "패스 전개", "パス展開"),
        desc: LocalizedText::new(
            "高壓傳球與接應決策中，被逼搶時能否送出好球：傳球、視野、鎮定、技術四項各占四分之一。",
            "高压传球与接应决策中，被逼抢时能否送出好球：传球、视野、镇定、技术四项各占四分之一。",
            "During Pressured Passing & Support Runs, pass quality is an equal 25% split across Passing, Vision, Composure, and Technique.",
            "압박 패스 및 침투 판단에서 강한 압박 속 패스 품질은 패스·시야·침착성·개인기가 각각 25%씩 차지합니다.",
            "プレス下のパス＆受け手判断では、パス・視野・冷静さ・テクニックの4能力が各25%でパスの質を決めます。",
        ),
        formulas: Formulas5 {
            tw: &[
                "品質 = (傳球 + 視野 + 鎮定 + 技術) ÷ 4",
                "門檻：視野 + 鎮定 + 決斷 ≥ 100 − 壓迫",
                "門檻：視野 + 鎮定 > 50",
            ],
            cn: &[
                "质量 = (传球 + 视野 + 镇定 + 技术) ÷ 4",
                "门槛：视野 + 镇定 + 决断 ≥ 100 − 压迫",
                "门槛：视野 + 镇定 > 50",
            ],
            en: &[
                "Quality = (Passing + Vision + Composure + Technique) ÷ 4",
                "Gate 1: Vision + Composure + Decisions ≥ 100 − Pressure",
                "Gate 2: Vision + Composure > 50",
            ],
            ko: &[
                "품질 = (패스 + 시야 + 침착성 + 개인기) ÷ 4",
                "조건 1: 시야 + 침착성 + 판단력 ≥ 100 − 압박",
                "조건 2: 시야 + 침착성 > 50",
            ],
            ja: &[
                "品質 = (パス + 視野 + 冷静さ + テクニック) ÷ 4",
                "条件1：視野 + 冷静さ + 判断力 ≥ 100 − プレス",
                "条件2：視野 + 冷静さ > 50",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("傳球品質", "传球质量", "Pass Quality", "패스 품질", "パス品質"),
            parts: &[
                WeightPart5 { label: LocalizedText::new("傳球", "传球", "Passing", "패스", "パス"), pct: 25.0, ids: &[22] },
                WeightPart5 { label: LocalizedText::new("視野", "视野", "Vision", "시야", "視野"), pct: 25.0, ids: &[25] },
                WeightPart5 { label: LocalizedText::new("鎮定", "镇定", "Composure", "침착성", "冷静さ"), pct: 25.0, ids: &[67] },
                WeightPart5 { label: LocalizedText::new("技術", "技术", "Technique", "개인기", "テクニック"), pct: 25.0, ids: &[38] },
            ],
        }),
        attrs: &[22, 25, 67, 38, 33],
    },
    EnginePairing5 {
        id: 6,
        title: LocalizedText::new(
            "出球距離與準度",
            "出球距离与准度",
            "Distribution Range & Accuracy",
            "배급 거리 및 정확도",
            "配球距離と精度",
        ),
        tag: LocalizedText::new("傳球組織", "传球组织", "Passing", "패스 전개", "パス展開"),
        desc: LocalizedText::new(
            "傳球、傳中、頭球擺渡與門將分球：先過門檻，再擲骰決定準度，距離各有上限。",
            "传球、传中、头球摆渡与门将分球：先过门槛，再掷骰决定准度，距离各有上限。",
            "Passes, crosses, flick-ons, and GK distribution pass a mental gate first, then roll for accuracy with per-action range caps.",
            "패스·크로스·헤더 연계·GK 배급은 먼저 조건을 통과한 뒤 주사위로 정확도를 정하며 동작별 거리 상한이 있습니다.",
            "パス・クロス・ヘッド繋ぎ・GK配球はまず条件をクリアし、乱数で精度を決定します。各動作に距離上限があります。",
        ),
        formulas: Formulas5 {
            tw: &[
                "門檻：視野、集中都要 > 30 + 壓迫 ÷ 10",
                "準度擲骰：在 0 到傳球（或傳中、大腳開球）之間隨機",
                "頭球擺渡 = 15 + 頭球 ÷ 5 公尺",
                "手拋 = 20 + 手拋球 ÷ 3 公尺；界外球 = 10 + 界外球 公尺",
            ],
            cn: &[
                "门槛：视野、集中都要 > 30 + 压迫 ÷ 10",
                "准度掷骰：在 0 到传球（或传中、大脚开球）之间随机",
                "头球摆渡 = 15 + 头球 ÷ 5 米",
                "手抛 = 20 + 手抛球 ÷ 3 米；界外球 = 10 + 界外球 米",
            ],
            en: &[
                "Gate: both Vision and Concentration > 30 + Pressure ÷ 10",
                "Accuracy roll: random 0..Passing (or Crossing / Kicking)",
                "Header lay-off = 15 + Heading ÷ 5 meters",
                "GK Throw = 20 + Throwing ÷ 3 m; Throw-in = 10 + Long Throws m",
            ],
            ko: &[
                "조건: 시야와 집중력 모두 > 30 + 압박 ÷ 10",
                "정확도 주사위: 0 ~ 패스 (또는 크로스·골킥) 사이 무작위",
                "헤더 패스 = 15 + 헤더 ÷ 5 m",
                "GK 스로잉 = 20 + 스로잉 ÷ 3 m / 스로인 = 10 + 장거리 스로인 m",
            ],
            ja: &[
                "条件：視野・集中力ともに > 30 + プレス ÷ 10",
                "精度ダイス：0～パス（またはクロス・キック）の乱数",
                "ヘディングパス = 15 + ヘディング ÷ 5 m",
                "スロー = 20 + スローイング ÷ 3 m ／ スローイン = 10 + ロングスロー m",
            ],
        },
        weight: None,
        attrs: &[25, 68, 22, 15, 30, 18, 31, 45],
    },
    EnginePairing5 {
        id: 7,
        title: LocalizedText::new(
            "傳中選高球或地面球",
            "传中选高球或地面球",
            "Aerial vs Low Cross Selection",
            "공중·낮은 크로스 선택",
            "高弾道／グラウンダークロス選択",
        ),
        tag: LocalizedText::new("傳中判定", "传中判定", "Crossing", "크로스 판정", "クロス判定"),
        desc: LocalizedText::new(
            "看禁區內搶點隊友擅長什麼：制空強就吊高球，腳下好就傳低平球。",
            "看禁区内抢点队友擅长什么：制空强就吊高球，脚下好就传低平球。",
            "Reads the target teammate in the box: lofts aerial crosses for strong jumpers, drills low balls for clinical feet.",
            "박스 안 동료의 강점을 보고 공중볼이 강하면 높은 크로스, 발밑이 좋으면 낮은 크로스를 올립니다.",
            "エリア内の味方の強みに合わせ、空中戦が強ければ高いクロス、足元が得意なら低いクロスを選びます。",
        ),
        formulas: Formulas5 {
            tw: &[
                "高空搶點 = 3×彈跳 + 1×頭球",
                "地面搶點 = 1×射門 + 1×停球",
                "傳中者門檻：傳中 > 15 + 隨機 0–29",
            ],
            cn: &[
                "高空抢点 = 3×弹跳 + 1×头球",
                "地面抢点 = 1×射门 + 1×停球",
                "传中者门槛：传中 > 15 + 随机 0–29",
            ],
            en: &[
                "Aerial target = 3×Jumping Reach + 1×Heading",
                "Ground target = 1×Finishing + 1×First Touch",
                "Crosser gate: Crossing > 15 + random(0–29)",
            ],
            ko: &[
                "공중 경합 = 3×점프 거리 + 1×헤더",
                "지상 경합 = 1×골 결정력 + 1×퍼스트 터치",
                "크로서 조건: 크로스 > 15 + 난수 0–29",
            ],
            ja: &[
                "空中ターゲット = 3×ジャンプ力 + 1×ヘディング",
                "地上ターゲット = 1×決定力 + 1×ファーストタッチ",
                "クロッサー条件：クロス > 15 + 乱数 0–29",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("高空搶點", "高空抢点", "Aerial Score", "공중 경합", "空中評価"),
            parts: &[
                WeightPart5 { label: LocalizedText::new("彈跳", "弹跳", "Jumping Reach", "점프 거리", "ジャンプ力"), pct: 75.0, ids: &[54] },
                WeightPart5 { label: LocalizedText::new("頭球", "头球", "Heading", "헤더", "ヘディング"), pct: 25.0, ids: &[18] },
            ],
        }),
        attrs: &[54, 18, 17, 37, 15],
    },
    EnginePairing5 {
        id: 8,
        title: LocalizedText::new(
            "傳中球速、弧線與逆足",
            "传中球速、弧线与逆足",
            "Cross Pace, Whip & Weak Foot",
            "크로스 속도·궤적 및 약발",
            "クロス球速・カーブ・逆足",
        ),
        tag: LocalizedText::new("傳中判定", "传中判定", "Crossing", "크로스 판정", "クロス判定"),
        desc: LocalizedText::new(
            "傳中越好、球速越快；被迫用逆足時，改看左右腳較弱的一腳，落差相當明顯。",
            "传中越好、球速越快；被迫用逆足时，改看左右脚较弱的一脚，落差相当明显。",
            "Higher Crossing adds delivery speed, while forced weak-foot crosses suffer a steep penalty based on the weaker foot.",
            "크로스가 높을수록 볼 속도가 빨라지며, 약발로 올릴 때는 양발 중 약한 쪽이 크게 감점됩니다.",
            "クロスが高いほど球速が増し、逆足で蹴る場合は弱い方の足による明確なペナルティがかかります。",
        ),
        formulas: Formulas5 {
            tw: &[
                "慣用腳：5.0 + 傳中 ÷ 5，不低於基準",
                "逆足：5.0 + (傳中 + 左腳與右腳較弱者 − 20) ÷ 5（加項最低 2.5）",
                "弧線：隨機 0 到 (0.75×技術 + 2)；任意球誤差最多減 9",
            ],
            cn: &[
                "惯用脚：5.0 + 传中 ÷ 5，不低于基准",
                "逆足：5.0 + (传中 + 左脚与右脚较弱者 − 20) ÷ 5（加项最低 2.5）",
                "弧线：随机 0 到 (0.75×技术 + 2)；任意球误差最多减 9",
            ],
            en: &[
                "Strong foot: 5.0 + Crossing ÷ 5 (never below base)",
                "Weak foot: 5.0 + (Crossing + min(Left, Right Foot) − 20) ÷ 5 (min add 2.5)",
                "Curl: random 0..(0.75×Technique + 2); Free Kicks cut error up to −9",
            ],
            ko: &[
                "주발: 5.0 + 크로스 ÷ 5 (기준 하한 보장)",
                "약발: 5.0 + (크로스 + min(왼발, 오른발) − 20) ÷ 5 (추가 최소 2.5)",
                "궤적: 0 ~ (0.75×개인기 + 2) 난수, 프리킥 오차 최대 −9 감소",
            ],
            ja: &[
                "利き足：5.0 + クロス ÷ 5（基準を下回らない）",
                "逆足：5.0 + (クロス + min(左足, 右足) − 20) ÷ 5（加算下限2.5）",
                "カーブ：0～(0.75×テクニック + 2)の乱数。FK時は誤差を最大−9軽減",
            ],
        },
        weight: None,
        attrs: &[15, 39, 40, 38, 50],
    },
    EnginePairing5 {
        id: 9,
        title: LocalizedText::new(
            "高壓組織與才華冒險",
            "高压组织与才华冒险",
            "Press Resistance & Creative Risk",
            "압박 탈출 및 창의적 시도",
            "プレス耐性と創造的チャレンジ",
        ),
        tag: LocalizedText::new("傳球組織", "传球组织", "Playmaking", "플레이메이킹", "ゲームメイク"),
        desc: LocalizedText::new(
            "被逼搶時穩不穩得住，以及敢不敢送出一腳大膽的妙傳或創意動作。",
            "被逼抢时稳不稳得住，以及敢不敢送出一脚大胆的妙传或创意动作。",
            "Determines how well a player resists pressing and whether they attempt daring, creative moves.",
            "압박을 견뎌내는 안정감과 과감한 창의적 패스·플레이 시도 여부를 결정합니다.",
            "プレス下で落ち着いて捌けるか、大胆なアイデアや創造的パスに挑めるかを決めます。",
        ),
        formulas: Formulas5 {
            tw: &[
                "抗壓：鎮定 + 視野 + 決斷 > 100 − 壓迫",
                "安全空間 = 0.1 ×「60 − 技術」與「2×(壓迫 − 鎮定)」較大者",
                "大膽動作 = 才華、技術、鎮定三項平均",
            ],
            cn: &[
                "抗压：镇定 + 视野 + 决断 > 100 − 压迫",
                "安全空间 = 0.1 ×“60 − 技术”与“2×(压迫 − 镇定)”较大者",
                "大胆动作 = 才华、技术、镇定三项平均",
            ],
            en: &[
                "Press resist: Composure + Vision + Decisions > 100 − Pressure",
                "Safe buffer = 0.1 × max(60 − Technique, 2×(Pressure − Composure))",
                "Daring play = average of Flair, Technique, and Composure",
            ],
            ko: &[
                "압박 저항: 침착성 + 시야 + 판단력 > 100 − 압박",
                "안전 공간 = 0.1 × max(60 − 개인기, 2×(압박 − 침착성))",
                "과감한 플레이 = 천재성·개인기·침착성 3항목 평균",
            ],
            ja: &[
                "プレス耐性：冷静さ + 視野 + 判断力 > 100 − プレス",
                "安全距離 = 0.1 × max(60 − テクニック, 2×(プレス − 冷静さ))",
                "大胆なプレー = 直観力・テクニック・冷静さの3項目平均",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("大膽動作", "大胆动作", "Daring Play", "과감한 플레이", "大胆プレー"),
            parts: &[
                WeightPart5 { label: LocalizedText::new("才華", "才华", "Flair", "천재성", "直観力"), pct: 33.3, ids: &[41] },
                WeightPart5 { label: LocalizedText::new("技術", "技术", "Technique", "개인기", "テクニック"), pct: 33.3, ids: &[38] },
                WeightPart5 { label: LocalizedText::new("鎮定", "镇定", "Composure", "침착성", "冷静さ"), pct: 33.4, ids: &[67] },
            ],
        }),
        attrs: &[67, 25, 33, 38, 41],
    },
    EnginePairing5 {
        id: 10,
        title: LocalizedText::new(
            "盤帶衝刺與觸球間距",
            "盘带冲刺与触球间距",
            "Dribble Burst & Touch Spacing",
            "드리블 돌파 거리 및 터치 간격",
            "ドリブル突破距離とタッチ間隔",
        ),
        tag: LocalizedText::new("盤帶突破", "盘带突破", "Dribbling", "드리블 돌파", "ドリブル"),
        desc: LocalizedText::new(
            "盤帶過人與加速突破時，一次能帶多遠、多久觸一次球：盤帶越高，球越黏腳。",
            "盘带过人与加速突破时，一次能带多远、多久触一次球：盘带越高，球越粘脚。",
            "During Dribble Burst & Acceleration, Pace and Acceleration drive burst distance while higher Dribbling keeps touches tight.",
            "드리블 돌파 및 가속 시 얼마나 멀리 치고 나가고 얼마나 촘촘히 터치하는지 결정합니다. 드리블이 높을수록 공이 발에 붙습니다.",
            "ドリブル突破と加速でどれだけ運べるか・何歩ごとに触るかを算出します。ドリブルが高いほど足元に吸い付きます。",
        ),
        formulas: Formulas5 {
            tw: &[
                "衝刺距離 = 0.1 × (速度 + 爆發力 + 10×目前跑速)",
                "觸球間距 = 16 − 盤帶 ÷ 5，限制在 3–12 之間",
            ],
            cn: &[
                "冲刺距离 = 0.1 × (速度 + 爆发力 + 10×当前跑速)",
                "触球间距 = 16 − 盘带 ÷ 5，限制在 3–12 之间",
            ],
            en: &[
                "Burst distance = 0.1 × (Pace + Acceleration + 10×Current speed)",
                "Touch spacing = 16 − Dribbling ÷ 5, clamped to 3–12",
            ],
            ko: &[
                "돌파 거리 = 0.1 × (주력 + 가속도 + 10×현재 속도)",
                "터치 간격 = 16 − 드리블 ÷ 5 (3–12 범위 제한)",
            ],
            ja: &[
                "突破距離 = 0.1 × (スピード + 加速力 + 10×現在速度)",
                "タッチ間隔 = 16 − ドリブル ÷ 5（3～12に制限）",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("衝刺距離", "冲刺距离", "Burst Mix", "돌파 비중", "突破比率"),
            parts: &[
                WeightPart5 { label: LocalizedText::new("速度", "速度", "Pace", "주력", "スピード"), pct: 50.0, ids: &[53] },
                WeightPart5 { label: LocalizedText::new("爆發力", "爆发力", "Acceleration", "가속도", "加速力"), pct: 50.0, ids: &[49] },
            ],
        }),
        attrs: &[53, 49, 16],
    },
    EnginePairing5 {
        id: 11,
        title: LocalizedText::new(
            "1 對 1 搶斷與追逐",
            "1 对 1 抢断与追逐",
            "1v1 Tackling & Pursuit",
            "1 대 1 태클 및 추격",
            "1対1タックル＆チェイス",
        ),
        tag: LocalizedText::new("1v1 對抗", "1v1 对抗", "1v1 Duel", "1v1 경합", "1対1対決"),
        desc: LocalizedText::new(
            "1v1 搶斷追防對決時，原版防守方有 83.3% 都在比身體與速度，「搶斷」本身只占 16.7%！",
            "1v1 抢断追防对决时，原版防守方有 83.3% 都在比身体与速度，“抢断”本身只占 16.7%！",
            "In 1v1 Tackling & Chase Duels, 83.3% of the defender's vanilla score is pure speed & agility — Tackling itself is only 16.7%!",
            "1v1 태클 및 추격 경합에서 원판 수비 점수의 83.3%는 피지컬·속도이며, 태클 자체는 16.7%뿐입니다!",
            "1対1タックル＆チェイスでは原版守備スコアの83.3%がフィジカルと速度で、タックル自体は16.7%のみです！",
        ),
        formulas: Formulas5 {
            tw: &[
                "防守方 = (速度 + 靈活 + 爆發力 ÷ 2 + 搶斷 ÷ 2) ÷ 5",
                "盤帶方 = (速度 + 盤帶 + 爆發力 ÷ 2 + 靈活 ÷ 2) ÷ 5",
                "轉身減速 = 1.5 + 0.01×靈活，最多 2.0",
            ],
            cn: &[
                "防守方 = (速度 + 灵活 + 爆发力 ÷ 2 + 抢断 ÷ 2) ÷ 5",
                "盘带方 = (速度 + 盘带 + 爆发力 ÷ 2 + 灵活 ÷ 2) ÷ 5",
                "转身减速 = 1.5 + 0.01×灵活，最多 2.0",
            ],
            en: &[
                "Defender = (Pace + Agility + Acceleration ÷ 2 + Tackling ÷ 2) ÷ 5",
                "Dribbler = (Pace + Dribbling + Acceleration ÷ 2 + Agility ÷ 2) ÷ 5",
                "Turn slowdown = 1.5 + 0.01×Agility (max 2.0)",
            ],
            ko: &[
                "수비측 = (주력 + 민첩성 + 가속도 ÷ 2 + 태클 ÷ 2) ÷ 5",
                "드리블측 = (주력 + 드리블 + 가속도 ÷ 2 + 민첩성 ÷ 2) ÷ 5",
                "턴 감속 = 1.5 + 0.01×민첩성 (최대 2.0)",
            ],
            ja: &[
                "守備側 = (スピード + 俊敏性 + 加速力 ÷ 2 + タックル ÷ 2) ÷ 5",
                "保持側 = (スピード + ドリブル + 加速力 ÷ 2 + 俊敏性 ÷ 2) ÷ 5",
                "ターン減速 = 1.5 + 0.01×俊敏性（上限2.0）",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("防守方", "防守方", "Defender", "수비측", "守備側"),
            parts: &[
                WeightPart5 { label: LocalizedText::new("身體", "身体", "Physical", "피지컬", "フィジカル"), pct: 83.3, ids: &[53, 61, 49] },
                WeightPart5 { label: LocalizedText::new("搶斷", "抢断", "Tackling", "태클", "タックル"), pct: 16.7, ids: &[24] },
            ],
        }),
        attrs: &[53, 61, 49, 24, 16],
    },
    EnginePairing5 {
        id: 12,
        title: LocalizedText::new(
            "接球方式與跑位判讀",
            "接球方式与跑位判读",
            "Ball Control & Run Reading",
            "볼 트래핑 및 침투 판독",
            "トラップ選択と動き出し予測",
        ),
        tag: LocalizedText::new("傳球組織", "传球组织", "Ball Control", "볼 컨트롤", "ボール制御"),
        desc: LocalizedText::new(
            "來球是用腳停還是用胸、用頭控，以及能不能讀懂隊友的跑位。",
            "来球是用脚停还是用胸、用头控，以及能不能读懂队友的跑位。",
            "Determines ground vs aerial ball control and how accurately a player reads teammate runs.",
            "날아오는 공을 발·가슴·머리로 어떻게 컨트롤할지와 동료의 움직임 판독력을 계산합니다.",
            "パスを足元・空中どちらで収めるか、味方の裏抜けをどれだけ読めるかを決めます。",
        ),
        formulas: Formulas5 {
            tw: &[
                "地面停球 = 0.66×停球 + 0.34×預判",
                "高空控球 = 0.66×彈跳 + 0.34×頭球",
                "跑位判讀 = 預判與無球跑動加權",
            ],
            cn: &[
                "地面停球 = 0.66×停球 + 0.34×预判",
                "高空控球 = 0.66×弹跳 + 0.34×头球",
                "跑位判读 = 预判与无球跑动加权",
            ],
            en: &[
                "Ground control = 0.66×First Touch + 0.34×Anticipation",
                "Aerial control = 0.66×Jumping Reach + 0.34×Heading",
                "Run reading = weighted blend of Anticipation & Off The Ball",
            ],
            ko: &[
                "지상 트래핑 = 0.66×퍼스트 터치 + 0.34×예측력",
                "공중 컨트롤 = 0.66×점프 거리 + 0.34×헤더",
                "침투 판독 = 예측력과 오프 더 볼 가중 조합",
            ],
            ja: &[
                "地上トラップ = 0.66×ファーストタッチ + 0.34×予測力",
                "空中制御 = 0.66×ジャンプ力 + 0.34×ヘディング",
                "動き出し予測 = 予測力とオフザボールの加重",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("地面停球", "地面停球", "Ground Touch", "지상 트래핑", "地上トラップ"),
            parts: &[
                WeightPart5 { label: LocalizedText::new("停球", "停球", "First Touch", "퍼스트 터치", "ファーストタッチ"), pct: 66.0, ids: &[37] },
                WeightPart5 { label: LocalizedText::new("預判", "预判", "Anticipation", "예측력", "予測力"), pct: 34.0, ids: &[32] },
            ],
        }),
        attrs: &[37, 32, 54, 18, 21],
    },
    EnginePairing5 {
        id: 13,
        title: LocalizedText::new(
            "高空、凌空與地面對抗",
            "高空、凌空与地面对抗",
            "Aerial, Volley & Ground Duels",
            "공중·발리 및 지상 경합",
            "空中戦・ボレー・地上デュエル",
        ),
        tag: LocalizedText::new("身體對抗", "身体对抗", "Physical Duel", "피지컬 경합", "デュエル"),
        desc: LocalizedText::new(
            "爭頂、凌空處理、頭球與地面肉搏四種身體對抗，勝負這樣算。",
            "争顶、凌空处理、头球与地面肉搏四种身体对抗，胜负这样算。",
            "How the engine resolves contested headers, volleys, aerial strikes, and shoulder-to-shoulder ground battles.",
            "공중볼 경합, 발리 처리, 헤더 및 지상 몸싸움 4가지 경합의 승부 공식입니다.",
            "競り合い・ボレー・ヘディング・地上デュエルの4種類の勝敗計算です。",
        ),
        formulas: Formulas5 {
            tw: &[
                "爭頂：4×(彈跳 − 10×距離) 與「強壯 ÷ 2 + 勇敢擲骰 ÷ 4」混合，低速另加平衡 + 強壯",
                "凌空：(靈活×技術 − 120×距離) ÷ 20",
                "頭球：(靈活×頭球 − 120×距離) ÷ 20",
                "地面：盤帶² ÷ 10 − 壓迫扣減（看平衡 + 強壯）",
            ],
            cn: &[
                "争顶：4×(弹跳 − 10×距离) 与“强壮 ÷ 2 + 勇敢掷骰 ÷ 4”混合，低速另加平衡 + 强壮",
                "凌空：(灵活×技术 − 120×距离) ÷ 20",
                "头球：(灵活×头球 − 120×距离) ÷ 20",
                "地面：盘带² ÷ 10 − 压迫扣减（看平衡 + 强壮）",
            ],
            en: &[
                "Aerial duel: 4×(Jumping Reach − 10×dist) blended with (Strength ÷ 2 + Bravery roll ÷ 4); low speed adds Balance + Strength",
                "Volley: (Agility×Technique − 120×dist) ÷ 20",
                "Header strike: (Agility×Heading − 120×dist) ÷ 20",
                "Ground battle: Dribbling² ÷ 10 − pressure penalty (uses Balance + Strength)",
            ],
            ko: &[
                "공중 경합: 4×(점프 거리 − 10×거리)와 (몸싸움 ÷ 2 + 대담성 주사위 ÷ 4) 혼합, 저속 시 균형 감각+몸싸움 추가",
                "발리: (민첩성×개인기 − 120×거리) ÷ 20",
                "헤더: (민첩성×헤더 − 120×거리) ÷ 20",
                "지상: 드리블² ÷ 10 − 압박 차감 (균형 감각 + 몸싸움 참조)",
            ],
            ja: &[
                "空中戦：4×(ジャンプ力 − 10×距離) と (強靭さ ÷ 2 + 度胸ダイス ÷ 4) を混合（低速時はバランス+強靭さ加算）",
                "ボレー：(俊敏性×テクニック − 120×距離) ÷ 20",
                "ヘッド：(俊敏性×ヘディング − 120×距離) ÷ 20",
                "地上戦：ドリブル² ÷ 10 − プレス減点（バランス + 強靭さ参照）",
            ],
        },
        weight: None,
        attrs: &[54, 51, 58, 57, 61, 38, 18, 16],
    },
    EnginePairing5 {
        id: 14,
        title: LocalizedText::new(
            "AI 盯人威脅評估",
            "AI 盯人威胁评估",
            "AI Marking Threat Evaluation",
            "AI 마킹 위협도 평가",
            "AIマーク脅威評価",
        ),
        tag: LocalizedText::new("防守判讀", "防守判读", "Defending", "수비 판단", "守備判断"),
        desc: LocalizedText::new(
            "AI 先找出對手的進攻核心，再挑最適合的球員貼身盯防。",
            "AI 先找出对手的进攻核心，再挑最合适的球员贴身盯防。",
            "AI identifies the opponent's primary creative threat, then assigns the defender with the highest Marking + Work Rate.",
            "AI가 상대 핵심 공격수를 먼저 식별한 뒤, 밀착 마크에 가장 적합한 수비수를 배정합니다.",
            "AIが相手の攻撃の核を見極め、密着マークに最適な守備者を選びます。",
        ),
        formulas: Formulas5 {
            tw: &[
                "威脅值 = 視野 + 盤帶 + 傳球",
                "盯人人選 = 盯人 + 工作投入",
            ],
            cn: &[
                "威胁值 = 视野 + 盘带 + 传球",
                "盯人人选 = 盯人 + 工作投入",
            ],
            en: &[
                "Threat score = Vision + Dribbling + Passing",
                "Marker choice = Marking + Work Rate",
            ],
            ko: &[
                "위협도 = 시야 + 드리블 + 패스",
                "마커 선정 = 일대일 마크 + 활동량",
            ],
            ja: &[
                "脅威スコア = 視野 + ドリブル + パス",
                "マーク担当 = マーキング + 運動量",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("盯人人選", "盯人人选", "Marker Score", "마커 선정", "マーク担当"),
            parts: &[
                WeightPart5 { label: LocalizedText::new("盯人", "盯人", "Marking", "일대일 마크", "マーキング"), pct: 50.0, ids: &[20] },
                WeightPart5 { label: LocalizedText::new("工作投入", "工作投入", "Work Rate", "활동량", "運動量"), pct: 50.0, ids: &[44] },
            ],
        }),
        attrs: &[25, 16, 22, 20, 44],
    },
    EnginePairing5 {
        id: 15,
        title: LocalizedText::new(
            "門將撲救、攔截與反應",
            "门将扑救、拦截与反应",
            "GK Diving, Claiming & Reflexes",
            "GK 선방·공중볼 및 반응",
            "GKセーブ・ハイボール・反応",
        ),
        tag: LocalizedText::new("門將判定", "门将判定", "Goalkeeping", "골키퍼 판정", "GK判定"),
        desc: LocalizedText::new(
            "門將能撲多遠、高球攔多高、反應多快，以及選擇接穩還是擊出。",
            "门将能扑多远、高球拦多高、反应多快，以及选择接稳还是击出。",
            "Governs goalkeeper dive reach, high-ball claim height, reaction delay, shot holding, and punching decisions.",
            "골키퍼의 다이빙 거리, 공중볼 차단 높이, 반응 지연 및 캐칭·펀칭 선택을 계산합니다.",
            "GKの飛びつき距離・ハイボール到達点・反応遅延や、キャッチかパンチかの判断を決めます。",
        ),
        formulas: Formulas5 {
            tw: &[
                "撲救距離 = 0.1×基礎係數 + (靈活 + 靈活擲骰) ÷ 100 + 身高 ÷ 25",
                "攔截高度 = 2.55 + 制空範圍 ÷ 40 公尺（不低於身高 + 0.75）",
                "反應延遲 = 0.40 − 0.003×反應擲骰 秒，最低 0",
                "來球判讀 = ((預判 + 預判擲骰 + 決斷 + 決斷擲骰) ÷ 4 − 22) ÷ 20",
                "手控 = 19 + 1.25×(0.05×手控球 − 0.7)（負值計 0）；擊球對決 0–10",
            ],
            cn: &[
                "扑救距离 = 0.1×基础系数 + (灵活 + 灵活掷骰) ÷ 100 + 身高 ÷ 25",
                "拦截高度 = 2.55 + 制空范围 ÷ 40 米（不低于身高 + 0.75）",
                "反应延迟 = 0.40 − 0.003×反应掷骰 秒，最低 0",
                "来球判读 = ((预判 + 预判掷骰 + 决断 + 决断掷骰) ÷ 4 − 22) ÷ 20",
                "手控 = 19 + 1.25×(0.05×手控球 − 0.7)（负值计 0）；击球对决 0–10",
            ],
            en: &[
                "Dive reach = 0.1×Base + (Agility + Agility roll) ÷ 100 + Height ÷ 25",
                "Claim height = 2.55 + Aerial Reach ÷ 40 m (at least Height + 0.75)",
                "Reaction delay = max(0, 0.40 − 0.003×Reflexes roll) sec",
                "Flight read = ((Anticipation + roll + Decisions + roll) ÷ 4 − 22) ÷ 20",
                "Hold = 19 + 1.25×max(0, 0.05×Handling − 0.7); Punching vs 0–10",
            ],
            ko: &[
                "다이빙 거리 = 0.1×기본 + (민첩성 + 민첩성 주사위) ÷ 100 + 신장 ÷ 25",
                "차단 높이 = 2.55 + 공중 장악력 ÷ 40 m (최소 신장 + 0.75)",
                "반응 지연 = max(0, 0.40 − 0.003×반사 신경 주사위) 초",
                "궤적 판독 = ((예측력 + 주사위 + 판단력 + 주사위) ÷ 4 − 22) ÷ 20",
                "캐칭 = 19 + 1.25×max(0, 0.05×핸들링 − 0.7), 펀칭 빈도 대 0–10",
            ],
            ja: &[
                "セーブ距離 = 0.1×基本 + (俊敏性 + 俊敏性ダイス) ÷ 100 + 身長 ÷ 25",
                "到達高度 = 2.55 + 空中戦での高さ ÷ 40 m（身長 + 0.75 以上）",
                "反応遅延 = max(0, 0.40 − 0.003×反射神経ダイス) 秒",
                "弾道予測 = ((予測力 + ダイス + 判断力 + ダイス) ÷ 4 − 22) ÷ 20",
                "キャッチ = 19 + 1.25×max(0, 0.05×ハンドリング − 0.7)、パンチング vs 0–10",
            ],
        },
        weight: None,
        attrs: &[61, 27, 36, 32, 33, 26, 48],
    },
    EnginePairing5 {
        id: 16,
        title: LocalizedText::new(
            "比賽中的耐力消耗",
            "比赛中的耐力消耗",
            "In-Match Stamina Drain",
            "경기 중 지구력 소모",
            "試合中のスタミナ消費",
        ),
        tag: LocalizedText::new("體能消耗", "体能消耗", "Fatigue", "체력 소모", "体力消費"),
        desc: LocalizedText::new(
            "體力消耗與疲勞計算遍布全場 13 處，會拖慢衝刺，但原版耐力高低的差距竟小得驚人。",
            "体力消耗与疲劳计算遍布全场 13 处，会拖慢冲刺，但原版耐力高低的差距竟小得惊人。",
            "Stamina Drain & Fatigue runs across 13 match sites and slows sprinting, yet vanilla Stamina barely separates high from low ratings.",
            "체력 소모 및 피로 계산은 경기 전반 13곳에서 작동해 주력을 떨어뜨리지만, 원판 지구력 격차는 놀라울 정도로 작습니다.",
            "スタミナ消費と疲労計算は試合内13箇所で働きスプリントを鈍らせますが、原版スタミナの高低差は驚くほど僅かです。",
        ),
        formulas: Formulas5 {
            tw: &[
                "消耗倍率 = (122 − 耐力) ÷ 100（全場 13 處體力扣除，再 × 強度 ÷ 8 無條件捨去）",
                "耐力 1→20 分，經第二關曲線壓縮後只剩 11→30（倍率只差 1.11×→0.92×）",
                "會吃身體類士氣與戰術熟悉度修正，但不受疲勞與外場客串扣分影響",
            ],
            cn: &[
                "消耗倍率 = (122 − 耐力) ÷ 100（全场 13 处体力扣除，× 强度 ÷ 8 去尾取整）",
                "耐力 1→20 分，经第二关曲线压缩后只剩 11→30（倍率仅 1.11×→0.92×）",
                "受身体类士气与战术熟悉度修正（并非无修正），但不受疲劳与外场客串扣分影响",
            ],
            en: &[
                "Drain factor = (122 − Stamina) ÷ 100 across 13 match checks (scaled by intensity ÷ 8)",
                "Rating 1→20 Stamina squeezes through Stage-2 Curve into 11→30 (1.11× down to 0.92×)",
                "Receives Physical morale and tactical familiarity modifiers, with no fatigue or out-of-position penalty",
            ],
            ko: &[
                "소모 배율 = (122 − 지구력) ÷ 100 (경기 내 13곳 체력 차감, 강도 ÷ 8 반영)",
                "지구력 1→20점은 2단계 곡선 압축 후 11→30에 불과 (배율 1.11×→0.92×)",
                "신체 분류의 사기·전술 숙련도 보정은 적용되며(무보정 아님), 피로·비주포지션 차감은 없음",
            ],
            ja: &[
                "消費倍率 = (122 − スタミナ) ÷ 100（試合内 13 箇所のスタミナ消費、走行強度 ÷ 8 に連動）",
                "スタミナ 1→20 は第2段階カーブ圧縮後 11→30（消費倍率は 1.11×→0.92× のみ）",
                "フィジカル系の士気・戦術習熟補正は適用されます（疲労・適性外による減点はなし）",
            ],
        },
        weight: None,
        attrs: &[52],
    },
    EnginePairing5 {
        id: 17,
        title: LocalizedText::new(
            "定位球主罰人選",
            "定位球主罚人选",
            "Set-Piece Taker Rankings",
            "세트피스 전담 키커 선정",
            "セットプレーキッカー順位",
        ),
        tag: LocalizedText::new("定位球", "定位球", "Set Pieces", "세트피스", "セットプレー"),
        desc: LocalizedText::new(
            "角球、各類任意球與界外球由誰主罰，引擎依此公式排名。",
            "角球、各类任意球与界外球由谁主罚，引擎依此公式排名。",
            "How the engine ranks candidates for corners, direct/deep free kicks, and long throw-ins.",
            "코너킥·각종 프리킥·스로인 전담 키커를 엔진이 어떤 공식으로 순위 매기는지 보여줍니다.",
            "CK・各種FK・スローインのキッカー候補をエンジンが順位付けする計算式です。",
        ),
        formulas: Formulas5 {
            tw: &[
                "角球 = 6×角球 + 2×傳中 + 技術 − 彈跳 − 頭球",
                "直接任意球 = 4×任意球 + 遠射 + 技術；邊路任意球 = 4×任意球 + 2×傳中 + 技術 − 彈跳 − 頭球；後場任意球 = 4×任意球 + 2×傳球 + 技術 − 2×彈跳 − 頭球",
                "界外球 = 界外球² − 距離懲罰",
            ],
            cn: &[
                "角球 = 6×角球 + 2×传中 + 技术 − 弹跳 − 头球",
                "直接任意球 = 4×任意球 + 远射 + 技术；边路任意球 = 4×任意球 + 2×传中 + 技术 − 弹跳 − 头球；后场任意球 = 4×任意球 + 2×传球 + 技术 − 2×弹跳 − 头球",
                "界外球 = 界外球² − 距离惩罚",
            ],
            en: &[
                "Corner = 6×Corners + 2×Crossing + Technique − Jumping Reach − Heading",
                "Direct FK = 4×Free Kick Taking + Long Shots + Technique; Wide FK = 4×Free Kick Taking + 2×Crossing + Technique − Jumping Reach − Heading; Deep FK = 4×Free Kick Taking + 2×Passing + Technique − 2×Jumping Reach − Heading",
                "Throw-in = Long Throws² − distance penalty",
            ],
            ko: &[
                "코너킥 = 6×코너킥 + 2×크로스 + 개인기 − 점프 거리 − 헤더",
                "직접 FK = 4×프리킥 + 중거리 슛 + 개인기 / 측면 FK = 4×프리킥 + 2×크로스 + 개인기 − 점프 거리 − 헤더 / 후방 FK = 4×프리킥 + 2×패스 + 개인기 − 2×점프 거리 − 헤더",
                "스로인 = 장거리 스로인² − 거리 페널티",
            ],
            ja: &[
                "CK = 6×コーナーキック + 2×クロス + テクニック − ジャンプ力 − ヘディング",
                "直接FK = 4×フリーキック + ロングシュート + テクニック／サイドFK = 4×フリーキック + 2×クロス + テクニック − ジャンプ力 − ヘディング／後方FK = 4×フリーキック + 2×パス + テクニック − 2×ジャンプ力 − ヘディング",
                "スローイン = ロングスロー² − 距離ペナルティ",
            ],
        },
        weight: Some(WeightBreakdown5 {
            label: LocalizedText::new("直接任意球", "直接任意球", "Direct FK", "직접 프리킥", "直接FK"),
            parts: &[
                WeightPart5 { label: LocalizedText::new("任意球", "任意球", "Free Kick Taking", "프리킥", "フリーキック"), pct: 66.7, ids: &[50] },
                WeightPart5 { label: LocalizedText::new("遠射", "远射", "Long Shots", "중거리 슛", "ロングシュート"), pct: 16.7, ids: &[19] },
                WeightPart5 { label: LocalizedText::new("技術", "技术", "Technique", "개인기", "テクニック"), pct: 16.6, ids: &[38] },
            ],
        }),
        attrs: &[42, 15, 38, 54, 18, 50, 22, 19, 45],
    },
];

pub fn pairings_for(id: i32) -> Vec<&'static EnginePairing5> {
    ENGINE_PAIRINGS
        .iter()
        .filter(|p| p.attrs.contains(&id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_tuner_core::attr_name;

    #[test]
    fn single_attr_weight_parts_match_official_attr_names() {
        for p in ENGINE_PAIRINGS {
            let Some(w) = p.weight.as_ref() else { continue };
            for part in w.parts {
                if part.ids.len() == 1 {
                    let aid = part.ids[0];
                    for lang in Lang::ALL {
                        assert_eq!(
                            part.label.get(lang),
                            attr_name(aid, lang),
                            "pairing {} part attr #{aid} ({lang:?})",
                            p.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn realism_anchor_mentions_share_the_curve_glossary_entry() {
        for (lang, label) in [
            (Lang::ZhTw, "13 分錨點"),
            (Lang::ZhCn, "13 分锚点"),
            (Lang::En, "13-Point Anchor"),
            (Lang::Ko, "13점 기준점"),
            (Lang::Ja, "13点アンカー"),
        ] {
            let spans = split_glossary_spans(label, lang);
            assert!(matches!(spans.as_slice(), [TextSpan::Tip { key: "12 分錨點", .. }]));
        }
    }

    #[test]
    fn zh_cn_and_ja_glossary_and_pairing_hygiene() {
        for g in GLOSSARY {
            for s in [g.title.cn, g.short_label.cn, g.tip.cn, g.dict.cn] {
                assert!(!s.contains('「') && !s.contains('」'), "glossary {} cn quotes: {s}", g.key);
                assert!(!s.contains("模组"), "glossary {} cn 模组: {s}", g.key);
            }
            for s in [g.title.ja, g.short_label.ja, g.tip.ja, g.dict.ja] {
                assert!(!s.contains('〜'), "glossary {} ja wave dash: {s}", g.key);
            }
        }
        for p in ENGINE_PAIRINGS {
            for s in [p.title.cn, p.tag.cn, p.desc.cn].into_iter().chain(p.formulas.cn.iter().copied()) {
                assert!(!s.contains('「') && !s.contains('」'), "pairing {} cn quotes: {s}", p.id);
                assert!(!s.contains("模组"), "pairing {} cn 模组: {s}", p.id);
            }
            for s in [p.title.ja, p.tag.ja, p.desc.ja].into_iter().chain(p.formulas.ja.iter().copied()) {
                assert!(!s.contains('〜'), "pairing {} ja wave dash: {s}", p.id);
            }
        }
        let spans = split_glossary_spans("改后值 -12 进入 Mod 负值区", Lang::ZhCn);
        assert!(
            spans.iter().any(|sp| matches!(sp, TextSpan::Tip { key: "模組負值區", .. })),
            "expected Mod 负值区 glossary hover span, got {spans:?}"
        );
    }
}
