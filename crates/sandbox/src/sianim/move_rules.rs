//! Curated 90+ 5-language FM27 move dictionary rules and 33 showcase featured clip matchers.

/// Pattern predicate matching lowercased `rel_path + " " + base_name`.
#[derive(Debug, Clone, Copy)]
pub enum RulePat {
    Any(&'static [&'static str]),
    AnyExcluding(&'static [&'static str], &'static [&'static str]),
    SeqAny(&'static [(&'static str, &'static str)]),
    AnyOrSeq(&'static [&'static str], &'static [(&'static str, &'static str)]),
    WordOrAny(&'static str, &'static [&'static str]),
    NotPrefixed(&'static str, &'static str, &'static [&'static str]),
    SlashPrefixedSeq(&'static str, &'static str),
    TokenSiuOr(&'static [&'static str]),
}

/// One curated move rule with 5-language names and cross-language search aliases.
#[derive(Debug, Clone, Copy)]
pub struct MoveRule {
    pub pat: RulePat,
    pub zh_tw: &'static str,
    pub zh_cn: &'static str,
    pub en: &'static str,
    pub ko: &'static str,
    pub ja: &'static str,
    pub aliases: &'static str,
}

fn contains_seq_no_space(hay: &str, a: &str, b: &str) -> bool {
    let mut start = 0usize;
    while let Some(pos) = hay[start..].find(a) {
        let after = &hay[start + pos + a.len()..];
        let token = after.split_whitespace().next().unwrap_or("");
        if token.contains(b) {
            return true;
        }
        start += pos + a.len();
    }
    false
}

fn contains_word(hay: &str, word: &str) -> bool {
    let bytes = hay.as_bytes();
    let wlen = word.len();
    let mut start = 0usize;
    while let Some(pos) = hay[start..].find(word) {
        let abs = start + pos;
        let left_ok = abs == 0 || !(bytes[abs - 1].is_ascii_alphanumeric() || bytes[abs - 1] == b'_');
        let right_idx = abs + wlen;
        let right_ok = right_idx >= bytes.len()
            || !(bytes[right_idx].is_ascii_alphanumeric() || bytes[right_idx] == b'_');
        if left_ok && right_ok {
            return true;
        }
        start = abs + wlen;
    }
    false
}

fn contains_delim_token(hay: &str, token: &str) -> bool {
    let bytes = hay.as_bytes();
    let tlen = token.len();
    let mut start = 0usize;
    while let Some(pos) = hay[start..].find(token) {
        let abs = start + pos;
        let left_ok = abs == 0 || bytes[abs - 1] == b'_' || bytes[abs - 1] == b'/';
        let right_idx = abs + tlen;
        let right_ok = right_idx >= bytes.len() || bytes[right_idx] == b'_' || bytes[right_idx] == b'/';
        if left_ok && right_ok {
            return true;
        }
        start = abs + tlen;
    }
    false
}

fn contains_unprefixed(hay: &str, needle: &str, bad_prefix: &str) -> bool {
    let mut start = 0usize;
    while let Some(pos) = hay[start..].find(needle) {
        let abs = start + pos;
        let pref_ok = abs < bad_prefix.len() || !hay[..abs].ends_with(bad_prefix);
        if pref_ok {
            return true;
        }
        start = abs + needle.len();
    }
    false
}

fn contains_slash_prefixed_seq(hay: &str, prefix: &str, after: &str) -> bool {
    if hay.starts_with(prefix) {
        let token = hay[prefix.len()..].split_whitespace().next().unwrap_or("");
        if token.contains(after) {
            return true;
        }
    }
    let slash_pref = format!("/{prefix}");
    contains_seq_no_space(hay, &slash_pref, after)
}

impl RulePat {
    /// Evaluates this rule pattern against a lowercased `rel_path + " " + base_name` string.
    pub fn matches(self, low: &str) -> bool {
        match self {
            Self::Any(list) => list.iter().any(|s| low.contains(s)),
            Self::AnyExcluding(inc, exc) => {
                inc.iter().any(|s| low.contains(s)) && !exc.iter().any(|s| low.contains(s))
            }
            Self::SeqAny(pairs) => pairs.iter().any(|&(a, b)| contains_seq_no_space(low, a, b)),
            Self::AnyOrSeq(list, pairs) => {
                list.iter().any(|s| low.contains(s))
                    || pairs.iter().any(|&(a, b)| contains_seq_no_space(low, a, b))
            }
            Self::WordOrAny(word, list) => list.iter().any(|s| low.contains(s)) || contains_word(low, word),
            Self::NotPrefixed(needle, bad, extras) => {
                extras.iter().any(|s| low.contains(s)) || contains_unprefixed(low, needle, bad)
            }
            Self::SlashPrefixedSeq(pref, after) => contains_slash_prefixed_seq(low, pref, after),
            Self::TokenSiuOr(extras) => {
                contains_delim_token(low, "siu") || extras.iter().any(|s| low.contains(s))
            }
        }
    }
}

const fn rule(
    pat: RulePat,
    zh_tw: &'static str,
    zh_cn: &'static str,
    en: &'static str,
    ko: &'static str,
    ja: &'static str,
    aliases: &'static str,
) -> MoveRule {
    MoveRule { pat, zh_tw, zh_cn, en, ko, ja, aliases }
}

/// 94 curated move rules ordered by priority (first match wins).
pub const SKILL_NAME_RULES: &[MoveRule] = &[
    rule(RulePat::Any(&["rainbow"]), "彩虹過人", "彩虹过人", "Rainbow Flick", "레인보우 플릭", "レインボーフリック", "彩虹挑球 rainbow flick 內馬爾 桑巴"),
    rule(RulePat::Any(&["ronaldo_fenomeno"]), "羅納爾多鐘擺過人 (外星人)", "罗纳尔多钟摆过人 (外星人)", "Ronaldo Fenomeno Pendulum", "호나우두 페노메노 헛다리", "ロナウド・フェノメノ", "鐘擺 大羅 羅納度 外星人 ronaldo fenomeno 隱藏"),
    rule(RulePat::Any(&["ronaldo_chop"]), "C羅扣球變向", "C罗扣球变向", "Ronaldo Chop", "호날두 찹", "ロナウドチョップ", "C羅 扣球 變向 羅納度 ronaldo chop"),
    rule(RulePat::Any(&["bolasie_flick"]), "博拉西耶轉身挑球", "博拉西耶转身挑球", "Bolasie Flick", "볼라시에 플릭", "ボラシエフリック", "博拉西耶 bolasie flick 腳後跟 挑球"),
    rule(RulePat::Any(&["elastico", "flip_flap"]), "牛尾巴過人", "牛尾巴过人", "Elastico (Flip Flap)", "엘라스티코", "エラシコ", "牛尾巴 甩牛尾 elastico 小羅 羅納爾迪尼奧 內馬爾"),
    rule(RulePat::Any(&["roulette"]), "馬賽迴旋", "马赛回旋", "Marseille Roulette", "마르세유 턴", "マルセイユルーレット", "馬賽迴旋 馬賽轉身 齊達內 席丹 roulette marseille"),
    rule(RulePat::Any(&["cruyff"]), "克魯伊夫轉身", "克鲁伊夫转身", "Cruyff Turn", "크루이프 턴", "クライフターン", "克魯伊夫轉身 告魯夫 cruyff turn"),
    rule(RulePat::Any(&["berba"]), "貝爾巴托夫轉身", "贝尔巴托夫转身", "Berba Spin", "베르바 스핀", "ベルバスピン", "瀟灑哥 貝巴轉身 貝爾巴托夫 berba spin"),
    rule(RulePat::Any(&["mcgeady"]), "麥吉迪轉身", "麦吉迪转身", "McGeady Spin", "맥기디 스핀", "マクギーディスピン", "麥吉迪轉身 mcgeady spin"),
    rule(RulePat::Any(&["ball_juggle"]), "花式顛球雜耍", "花式颠球杂耍", "Freestyle Ball Juggle", "프리스타일 저글링", "リフティング・ジャグル", "顛球 雜耍 juggle 炫技 隱藏"),
    rule(RulePat::Any(&["reverse_stepover"]), "反踩單車過人", "反踩单车过人", "Reverse Stepover", "리버스 스텝오버", "リバースシザース", "反踩單車 逆向單車 reverse stepover 隱藏"),
    rule(RulePat::Any(&["stepover", "step_over"]), "踩單車過人", "踩单车过人", "Stepover", "스텝오버", "シザース・ステップオーバー", "踩單車 單車過人 stepover C羅 羅納度"),
    rule(RulePat::Any(&["heel_flick", "heel_chop", "heel_to_heel", "heel_pass"]), "腳後跟花式磕球", "脚后跟花式磕球", "Heel Flick / Chop", "힐 플릭", "ヒールフリック", "腳後跟 磕球 heel flick chop"),
    rule(RulePat::Any(&["rabona"]), "插花腳 (拉博納)", "插花脚 (拉博纳)", "Rabona", "라보나 킥", "ラボーナ", "插花腳 拉博納 剪刀腳 rabona 傳中 射門"),
    rule(RulePat::Any(&["bicycle", "overhead"]), "倒掛金鉤", "倒挂金钩", "Overhead Bicycle Kick", "오버헤드 킥", "オーバーヘッドキック", "倒掛金鉤 倒鉤 倒勾 側鉤 bicycle overhead kick"),
    rule(RulePat::SeqAny(&[("tackle", "scissor"), ("scissor", "lunge")]), "剪刀腳雙腳飛鏟 (封存危險動作)", "剪刀脚双脚飞铲 (封存危险动作)", "Scissor Lunge Tackle (Hidden)", "시저스 양발 태클 (숨김)", "シザース両足タックル (封印)", "剪刀腳 飛鏟 雙腳飛鏟 隱藏 scissor lunge"),
    rule(RulePat::Any(&["scissor"]), "剪刀腳特技", "剪刀脚特技", "Scissor Kick", "시저스 킥", "シザースキック", "剪刀腳 凌空 側鉤 scissor"),
    rule(RulePat::Any(&["trivela", "outside_foot", "outside"]), "外腳背弧線", "外脚背弧线", "Trivela (Outside Foot)", "아웃프론트 트리벨라", "アウトサイドカーブ", "外腳背 莫德里奇 魔笛 誇雷斯馬 trivela outside"),
    rule(RulePat::AnyOrSeq(&["backheel", "back_heel"], &[("/kick/", "_heel_")]), "腳後跟妙傳", "脚后跟妙传", "Backheel Flick", "백힐 패스", "バックヒール", "腳後跟 後跟傳球 backheel heel"),
    rule(RulePat::Any(&["panenka", "chip", "lob"]), "挑射 / 勺子吊射", "挑射 / 勺子吊射", "Chip / Panenka Lob", "칩샷 / 파넨카 롭", "チップ・ループシュート", "挑射 吊射 勺子 點球 panenka chip lob"),
    rule(RulePat::Any(&["volley"]), "凌空抽射", "凌空抽射", "Volley Shot", "발리 슛", "ボレーシュート", "凌空 抽射 窩利 volley"),
    rule(RulePat::Any(&["half_volley", "halfvolley"]), "半凌空抽射", "半凌空抽射", "Half Volley", "하프 발리", "ハーフボレー", "半凌空 抽射 half volley"),
    rule(RulePat::Any(&["get_tackled_dive", "avoid_sliding_challenge", "avoid_block_challenge"]), "被放倒翻滾 / 躲鏟跳躍", "被放倒翻滚 / 躲铲跳跃", "Tackle Evade / Tumble", "태클 회피 / 구르기", "タックル回避・転倒", "被鏟倒 翻滾 躲鏟 摔倒 dive"),
    rule(RulePat::Any(&["get_tackled_jump"]), "跳起躲避鏟球", "跳起躲避铲球", "Jump Over Tackle", "태클 점프 회피", "タックル跳び越し回避", "跳起 躲鏟 jump tackle"),
    rule(RulePat::Any(&["get_tackled"]), "遭遇鏟斷倒地", "遭遇铲断倒地", "Tackled Down", "태클 당해 넘어짐", "タックルで転倒", "被鏟 倒地 get tackled"),
    rule(RulePat::Any(&["header/dive", "header_dive", "header_stand_dive", "diving_header", "dive_header"]), "魚躍衝頂頭球", "鱼跃冲顶头球", "Diving Header", "다이빙 헤더", "ダイビングヘッド", "魚躍 衝頂 頭球 diving header"),
    rule(RulePat::WordOrAny("header", &["/header/", "header_"]), "頭球爭頂", "头球争顶", "Header", "헤더 경합", "ヘディング", "頭球 頂球 header"),
    rule(RulePat::Any(&["la_croqueta", "double_touch"]), "油炸丸子 (雙觸球過人)", "油炸丸子 (双触球过人)", "La Croqueta (Double Touch)", "라 크로케타 (더블 터치)", "ダブルタッチ (ラ・クロケッタ)", "油炸丸子 伊涅斯塔 小白 雙觸球 la croqueta double touch"),
    rule(RulePat::Any(&["ball_roll_chop"]), "拉球腳後跟變向", "拉球脚后跟变向", "Ball Roll Chop", "볼 롤 찹", "ボールロールチョップ", "拉球 變向 ball roll chop C羅"),
    rule(RulePat::Any(&["ball_roll_cut"]), "拉球急切變向", "拉球急切变向", "Ball Roll Cut", "볼 롤 컷", "ボールロールカット", "拉球 急切 ball roll cut"),
    rule(RulePat::Any(&["ball_roll"]), "腳底拉球", "脚底拉球", "Ball Roll", "볼 롤", "ボールロール", "腳底拉球 拉球 ball roll"),
    rule(RulePat::Any(&["drag_n_run", "drag_back", "dragback"]), "拉球回撤轉身", "拉球回撤转身", "Drag Back Turn", "드래그 백 턴", "ドラッグバックターン", "拉球 回撤 drag back"),
    rule(RulePat::Any(&["fake_fake_shot"]), "雙假射晃動", "双假射晃动", "Double Fake Shot", "더블 페이크 슛", "ダブルシュートフェイント", "雙假射 假動作 fake shot"),
    rule(RulePat::Any(&["fake_shot", "fake_pass", "feint"]), "假射 / 假動作晃動", "假射 / 假动作晃动", "Shot / Pass Feint", "슛·패스 페인트", "シュート・パスフェイント", "假射 假傳 晃動 fake feint"),
    rule(RulePat::Any(&["fake_right", "fake_left", "body_feint", "shimmy"]), "沉肩假動作變向", "沉肩假动作变向", "Body Feint / Shimmy", "바디 페인트", "ボディフェイント", "沉肩 晃動 梅西 假動作 body feint"),
    rule(RulePat::SlashPrefixedSeq("gk_catch", "scoop"), "門將穩健抱球撲救", "门将稳健抱球扑救", "GK Scoop Catch", "골키퍼 안정 캐치", "GK安定キャッチ", "門將 抱球 沒收 撲救 gk catch"),
    rule(RulePat::NotPrefixed("scoop", "gk_", &["scoop_turn"]), "挑球轉身 (Scoop Turn)", "挑球转身 (Scoop Turn)", "Scoop Turn", "스쿱 턴", "スクープターン", "挑球轉身 勺子轉身 scoop turn"),
    rule(RulePat::Any(&["hocus_pocus"]), "魔術腳過人 (Hocus Pocus)", "魔术脚过人 (Hocus Pocus)", "Hocus Pocus", "호커스 포커스", "ホーカスポーカス", "魔術腳 插花變向 hocus pocus"),
    rule(RulePat::Any(&["sombrero"]), "彩虹挑球過頂 (Sombrero)", "彩虹挑球过顶 (Sombrero)", "Sombrero Flick", "솜브레로 플릭", "ソンブレロ", "過頂挑球 內馬爾 sombrero"),
    rule(RulePat::Any(&["nutmeg"]), "穿襠過人", "穿裆过人", "Nutmeg", "알까기 (넛메그)", "股抜き (ナツメグ)", "穿襠 穿褲襠 nutmeg"),
    rule(RulePat::Any(&["knock_on", "knockon", "flick_on"]), "趟球加速突破", "趟球加速突破", "Knock-On Sprint", "치고 달리기", "ノックオン突破", "趟球 加速 突破 knock on"),
    rule(RulePat::Any(&["stop_turn", "chop_turn"]), "急停扣球轉身", "急停扣球转身", "Stop & Cut Turn", "급정지 컷 턴", "急停止切り返し", "急停 扣球 轉身 stop turn chop"),
    rule(RulePat::AnyExcluding(&["turn_on_ball", "turn_"], &["cutscene", "warm_up", "warmup", "lap_of_honor", "turn_over"]), "控球轉身", "控球转身", "Turn on Ball", "볼 컨트롤 턴", "ターン・切り返し", "轉身 變向 控球 turn"),
    rule(RulePat::AnyExcluding(&["hold_up", "shield"], &["cutscene", "warm_up", "warmup"]), "背身護球倚靠", "背身护球倚靠", "Hold Up / Shield Ball", "등지고 볼 키핑", "ポストプレー・キープ", "護球 背身 倚靠 hold up shield"),
    rule(RulePat::Any(&["skills_long"]), "連續多觸長花式盤帶", "连续多触长花式盘带", "Extended Skill Sequence", "연속 드리블 개인기", "連続ドリブルスキル", "長花式 連招 隱藏 skills long"),
    rule(RulePat::Any(&["pass_skill"]), "花式控球直塞傳球", "花式控球直塞传球", "Flair Skill Pass", "화려한 스킬 패스", "華麗スキルパス", "花式傳球 隱藏 pass skill"),
    rule(RulePat::Any(&["dribbl"]), "盤帶推進", "盘带推进", "Forward Dribble", "드리블 전진", "ドリブル前進", "盤帶 帶球 運球 dribble"),
    rule(RulePat::AnyOrSeq(&["tackle_sliding", "slide_tackle", "/sliding_block"], &[("/tackle/", "sliding")]), "飛身滑鏟", "飞身滑铲", "Sliding Tackle", "슬라이딩 태클", "スライディングタックル", "滑鏟 飛鏟 放鏟 sliding tackle"),
    rule(RulePat::AnyOrSeq(&["two_footed"], &[("/tackle/", "lunge")]), "雙腳飛鏟 (紅牌危險動作)", "双脚飞铲 (红牌危险动作)", "Two-Footed Lunge Tackle", "양발 위험 태클", "両足飛び込みタックル", "雙腳飛鏟 剪刀腳 飛鏟 危險 犯規 lunge"),
    rule(RulePat::Any(&["shirt_pull"]), "拉扯球衣犯規", "拉扯球衣犯规", "Shirt Pull Foul", "유니폼 잡아당기기", "ユニフォーム引っ張り", "拉球衣 戰術犯規 shirt pull"),
    rule(RulePat::Any(&["push_opponent", "elbow", "obstruct"]), "身體衝撞 / 肘擊犯規", "身体冲撞 / 肘击犯规", "Push / Elbow Foul", "밀치기 / 팔꿈치 반칙", "プッシング・エルボー反則", "推人 肘擊 犯規 衝撞 push elbow"),
    rule(RulePat::Any(&["tackle_standing", "stand_tackle", "/tackle/"]), "正面站立搶斷", "正面站立抢断", "Standing Tackle", "스탠딩 태클", "スタンディングタックル", "搶斷 鏟斷 防守 攔截 standing tackle"),
    rule(RulePat::Any(&["jump_in_wall"]), "人牆起跳封堵", "人墙起跳封堵", "Free-Kick Wall Jump", "수비벽 점프 차단", "壁ジャンプブロック", "人牆 起跳 任意球 wall"),
    rule(RulePat::Any(&["handball"]), "手球犯規動作", "手球犯规动作", "Handball", "핸드볼 반칙", "ハンド反則", "手球 犯規 handball"),
    rule(RulePat::Any(&["gk_save_kblock", "kblock", "k_block"]), "門將 K-Block 封堵單刀", "门将 K-Block 封堵单刀", "GK K-Block Save", "골키퍼 K-블록 선방", "GK Kブロックセーブ", "門將 單刀 封堵 K字撲救 kblock"),
    rule(RulePat::Any(&["gk_save_spread", "spread_save", "/spread"]), "門將張開雙臂出擊封堵", "门将张开双臂出击封堵", "GK Spread Block", "골키퍼 스프레드 차단", "GKスプレッドブロック", "門將 出擊 封堵 單刀 spread"),
    rule(RulePat::AnyOrSeq(&["gk_save_stretch"], &[("gk", "stretch"), ("keeper", "stretch"), ("save", "stretch"), ("parry", "stretch")]), "門將極限伸展撲救", "门将极限伸展扑救", "GK Full-Stretch Save", "골키퍼 풀 스트레치 선방", "GK極限ストレッチセーブ", "門將 極限 伸展 撲救 stretch"),
    rule(RulePat::Any(&["gk_save_catch_dive", "catch_dive"]), "門將魚躍飛撲抱球", "门将鱼跃飞扑抱球", "GK Diving Catch", "골키퍼 다이빙 캐치", "GKダイビングキャッチ", "門將 魚躍 飛撲 抱球 撲救 gk catch dive"),
    rule(RulePat::Any(&["gk_save_parry_dive", "parry_dive"]), "門將魚躍單掌托出", "门将鱼跃单掌托出", "GK Diving Parry", "골키퍼 다이빙 쳐내기", "GKダイビング弾き出し", "門將 魚躍 飛撲 托出 撲救 gk parry dive"),
    rule(RulePat::Any(&["gk_save_catch", "save_catch"]), "門將穩健抱球撲救", "门将稳健抱球扑救", "GK Catch Save", "골키퍼 안정 캐치", "GKキャッチセーブ", "門將 抱球 沒收 撲救 gk catch"),
    rule(RulePat::AnyOrSeq(&["gk_save_parry", "save_parry"], &[("gk", "punch"), ("keeper", "punch"), ("save", "punch")]), "門將拳擊 / 擋出險球", "门将拳击 / 挡出险球", "GK Parry / Punch", "골키퍼 펀칭 / 쳐내기", "GKパンチング・弾き", "門將 擋出 拳擊 撲救 gk parry punch"),
    rule(RulePat::Any(&["gk_save_beaten", "beaten"]), "門將撲救不及目送入網", "门将扑救不及目送入网", "GK Beaten", "골키퍼 실점 반응", "GKセーブ届かず", "門將 失球 目送 beaten"),
    rule(RulePat::Any(&["gk_throw"]), "門將大力手拋球發動快攻", "门将大力手抛球发动快攻", "GK Long Throw", "골키퍼 장거리 스로잉", "GKロングスロー", "門將 手拋球 快攻 gk throw"),
    rule(RulePat::Any(&["gk_rollout", "roll_out"]), "門將地滾手拋球", "门将地滚手抛球", "GK Roll-Out", "골키퍼 롤아웃 패스", "GKグラウンダースロー", "門將 地滾球 手拋 rollout"),
    rule(RulePat::Any(&["keeper_from_hands", "drop_kick", "punt"]), "門將大腳開球", "门将大脚开球", "GK Drop-Kick Punt", "골키퍼 펀트 킥", "GKパントキック", "門將 大腳 開球 punt drop kick"),
    rule(RulePat::Any(&["cartwheel"]), "空翻 / 側手翻慶祝", "空翻 / 侧手翻庆祝", "Cartwheel Celebration", "옆돌기 세리머니", "側転セレブレーション", "側手翻 空翻 慶祝 cartwheel"),
    rule(RulePat::Any(&["robot"]), "機器人舞慶祝", "机器人舞庆祝", "Robot Dance Celebration", "로봇 춤 세리머니", "ロボットダンス・セレブレーション", "機器人 克勞奇 舞步 慶祝 robot dance"),
    rule(RulePat::Any(&["knee_slide", "kneeslide", "slide_on_knees"]), "雙膝滑跪慶祝", "双膝滑跪庆祝", "Knee Slide Celebration", "무릎 슬라이딩 세리머니", "膝スライディング・セレブレーション", "滑跪 雙膝 慶祝 knee slide"),
    rule(RulePat::Any(&["backflip", "somersault", "flip"]), "後空翻慶祝", "后空翻庆祝", "Backflip Celebration", "백플립 세리머니", "バク宙セレブレーション", "空翻 後空翻 慶祝 flip"),
    rule(RulePat::Any(&["shush", "quiet"]), "閉嘴手勢慶祝", "闭嘴手势庆祝", "Shush Celebration", "쉿 세리머니", "シーッ・セレブレーション", "閉嘴 噓聲 慶祝 shush"),
    rule(RulePat::Any(&["heart"]), "比心慶祝", "比心庆祝", "Heart Gesture Celebration", "하트 세리머니", "ハートマーク・セレブレーション", "比心 愛心 慶祝 heart"),
    rule(RulePat::Any(&["salute"]), "敬禮慶祝", "敬礼庆祝", "Salute Celebration", "경례 세리머니", "敬礼セレブレーション", "敬禮 慶祝 salute"),
    rule(RulePat::TokenSiuOr(&["jump_spin"]), "起跳轉身霸氣慶祝", "起跳转身霸气庆祝", "Jump-Spin Celebration", "점프 회전 세리머니", "ジャンプ回転セレブレーション", "起跳 霸氣 慶祝 jump siu"),
    rule(RulePat::Any(&["fist_pump", "fistpump"]), "揮拳怒吼慶祝", "挥拳怒吼庆祝", "Fist Pump Celebration", "주먹 불끈 세리머니", "ガッツポーズ・セレブレーション", "揮拳 怒吼 慶祝 fist pump"),
    rule(RulePat::Any(&["celebrat"]), "進球慶祝", "进球庆祝", "Goal Celebration", "골 세리머니", "ゴールセレブレーション", "進球 慶祝 celebration"),
    rule(RulePat::Any(&["referee_give_card", "referee_show_card", "award_card", "show_card"]), "裁判出示紅黃牌", "裁判出示红黄牌", "Referee Card Shown", "심판 카드 제시", "審判カード提示", "裁判 紅牌 黃牌 掏牌 referee card"),
    rule(RulePat::AnyOrSeq(&["_var_", "/var/"], &[("referee", "var")]), "裁判 VAR 電視手勢", "裁判 VAR 电视手势", "Referee VAR Signal", "심판 VAR 시그널", "審判VARジェスチャー", "裁判 VAR 視訊 輔助 var"),
    rule(RulePat::Any(&["linesman", "flag"]), "邊裁舉旗手勢", "边裁举旗手势", "Assistant Referee Signal", "부심 기 시그널", "副審フラッグシグナル", "邊裁 線審 越位 舉旗 linesman flag"),
    rule(RulePat::Any(&["/ref/", "referee_signal", "/gestures/referee_"]), "裁判判罰手勢", "裁判判罚手势", "Referee Signal", "심판 판정 시그널", "審判ジェスチャー", "裁判 手勢 吹罰 referee signal"),
    rule(RulePat::Any(&["throw_in", "throwin"]), "邊線界外球", "边线界外球", "Throw-In", "스로인", "スローイン", "界外球 邊線球 手榴彈 throw in"),
    rule(RulePat::SeqAny(&[("/kick/", "penalty")]), "十二碼點球", "十二码点球", "Penalty Kick", "페널티킥", "ペナルティーキック", "點球 罰球 penalty"),
    rule(RulePat::Any(&["free_kick", "freekick"]), "直接任意球", "直接任意球", "Free Kick", "프리킥", "フリーキック", "任意球 自由球 free kick"),
    rule(RulePat::AnyOrSeq(&["/corner/"], &[("/kick/", "corner")]), "角球開球", "角球开球", "Corner Kick", "코너킥", "コーナーキック", "角球 corner"),
    rule(RulePat::Any(&["kick_off", "kickoff"]), "中圈開球", "中圈开球", "Kick-Off", "킥오프", "キックオフ", "開球 中圈 kick off"),
    rule(RulePat::Any(&["manager", "coach", "dugout"]), "主教練場邊指揮", "主教练场边指挥", "Touchline Manager", "감독 터치라인 지시", "監督ベンチ指示", "教練 主帥 指揮 場邊 manager"),
    rule(RulePat::Any(&["appeal_for_card"]), "向裁判申訴要牌", "向裁判申诉要牌", "Appeal for Card", "카드 항의", "カード要求アピール", "申訴 抗議 裁判 黃牌 紅牌 appeal card"),
    rule(RulePat::Any(&["picking_up_ball", "pick_up_ball"]), "拾起足球", "拾起足球", "Pick Up Ball", "볼 줍기", "ボール拾い上げ", "撿球 拾球 pick up"),
    rule(RulePat::Any(&["place_ball", "drop_ball"]), "擺放 / 拋下足球", "摆放 / 抛下足球", "Place / Drop Ball", "볼 내려놓기", "ボール設置・ドロップ", "擺球 放球 place drop ball"),
    rule(RulePat::Any(&["get_up_on_back", "get_up_on_front", "get_up"]), "倒地快速起身", "倒地快速起身", "Get Up from Pitch", "빠르게 일어나기", "転倒から起き上がり", "起身 爬起 get up"),
    rule(RulePat::Any(&["sit_", "/sit"]), "坐地緩衝調整", "坐地缓冲调整", "Seated Recovery", "앉아 숨 고르기", "座り込み回復", "坐地 sit"),
    rule(RulePat::AnyOrSeq(&["/cross/"], &[("/kick/", "cross")]), "邊路傳中", "边路传中", "Wing Cross", "측면 크로스", "サイドクロス", "傳中 邊路 起球 cross"),
    rule(RulePat::AnyOrSeq(&["/pass/"], &[("/kick/", "pass")]), "精準傳球", "精准传球", "Precision Pass", "정밀 패스", "精密パス", "傳球 短傳 長傳 直塞 pass"),
    rule(RulePat::AnyOrSeq(&["/shoot/"], &[("/kick/", "shoot"), ("/kick/", "shot")]), "勁射攻門", "劲射攻门", "Power Shot", "강력 슈팅", "強烈シュート", "射門 遠射 抽射 攻門 shoot shot"),
    rule(RulePat::AnyOrSeq(&["ball_touch"], &[("/actions/", "control"), ("/actions/", "trap"), ("/actions/", "receive")]), "停球卸球", "停球卸球", "First Touch Control", "퍼스트 터치 트래핑", "トラップ・コントロール", "停球 卸球 控球 control trap"),
    rule(RulePat::SeqAny(&[("/actions/", "clear")]), "解圍大腳", "大脚解围", "Defensive Clearance", "수비 클리어링", "クリアランス", "解圍 清球 大腳 clear"),
];

/// Matches the 33 curated showcase featured patterns from `anim_catalog.mjs` (first unclaimed slot wins).
pub fn match_featured_index(low_path: &str, claimed: &mut [bool; 33]) -> bool {
    for (idx, flag) in claimed.iter_mut().enumerate() {
        if !*flag && featured_matches(idx, low_path) {
            *flag = true;
            return true;
        }
    }
    false
}

fn featured_matches(idx: usize, p: &str) -> bool {
    match idx {
        0 => p.ends_with("male/actions/skills/move_forward_skill_rainbow_03a"),
        1 => p.contains("male/actions/kick/cross_rabona/") && p.ends_with("rabona_03a"),
        2 => p.starts_with("male/actions/kick/overhead/"),
        3 => p == "female/actions/kick/overhead/f_shoot_stand_forward_in_bicyclekick_24a",
        4 => p.ends_with("male/actions/skills/move_forward_skill_ronaldo_fenomeno_03a"),
        5 => p.ends_with("male/actions/skills/move_forward_skill_bolasie_flick_03a"),
        6 => p.ends_with("male/actions/skills/move_forward_skill_elastico_turn_exit_left_osa"),
        7 => p.ends_with("male/actions/skills/move_forward_run_skill_roulette_25a"),
        8 => p.ends_with("male/actions/skills/move_forward_skill_cruyff_turn_move_osa"),
        9 => p.ends_with("male/actions/skills/stand_forward_skill_ball_juggle_03a"),
        10 => p.ends_with("male/actions/skills/stand_forward_skill_reverse_stepover_03a"),
        11 => p.ends_with("male/actions/skills/move_forward_skill_ball_roll_chop_03a"),
        12 => p.ends_with("male/actions/skills/move_forward_skill_double_touch_exit_03a"),
        13 => p.ends_with("male/actions/skills/move_forward_skill_fake_fake_shot_osa"),
        14 => p.contains("male/actions/kick/") && (p.contains("backheel") || p.contains("_heel_")),
        15 => p.contains("male/actions/kick/") && p.contains("outside"),
        16 => (p.contains("male/actions/header/") && p.contains("dive"))
            || (p.contains("male/actions/") && p.contains("header_dive")),
        17 => p.contains("male/actions/kick/") && p.contains("volley"),
        18 => p.contains("male/actions/kick/") && (p.contains("chip") || p.contains("lob")),
        19 => p.contains("male/actions/tackle/") && p.contains("sliding"),
        20 => p.contains("male/actions/tackle/") && (p.contains("two_footed") || p.contains("lunge")),
        21 => p.split_once("male/actions/tackle/stand/").is_some_and(|(_, rest)| rest.contains("tackle")),
        22 => p.contains("male/actions/tackle/") && p.contains("shirt_pull"),
        23 => (p.contains("male/actions/gk") || p.contains("male/actions/goalkeeper")) && p.contains("catch_dive"),
        24 => (p.contains("male/actions/gk") || p.contains("male/actions/goalkeeper")) && p.contains("parry_dive"),
        25 => (p.contains("male/actions/gk") || p.contains("male/actions/goalkeeper")) && p.contains("kblock"),
        26 => (p.contains("male/actions/gk") || p.contains("male/actions/goalkeeper")) && p.contains("spread"),
        27 => (p.contains("male/actions/gk") || p.contains("male/actions/goalkeeper")) && p.contains("throw"),
        28 => p.ends_with("celebration_cartwheel_01a"),
        29 => p.contains("celebrat") && p.contains("robot"),
        30 => p.contains("celebrat") && (p.contains("knee_slide") || p.contains("kneeslide") || p.contains("slide_on_knees")),
        31 => (p.contains("male/actions/") && p.contains("referee_give_card")) || (p.contains("referee") && p.contains("card")),
        32 => p.contains("var_box_sign"),
        _ => false,
    }
}
