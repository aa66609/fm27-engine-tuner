use fm27_tuner_core::Lang;

macro_rules! stage_text_keys {
    ($($key:ident,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum StageText { $($key,)+ }

        #[cfg(test)]
        pub const ALL: &[StageText] = &[$(StageText::$key,)+];
    };
}

stage_text_keys! {
    BackToWorkbench,
    FreeStageTitle,
    TabSandbox,
    TabMoveLib,
    ThemeLight,
    ThemeDark,
    TheaterBtn,
    ExitTheaterBtn,
    FullscreenBtn,
    ExitFullscreenBtn,
    ModeSamePlayer,
    ModeDualPk,
    UnlockDualPk,
    QuickRecipes,
    RecipeWorkbench,
    RecipeBalanced,
    RecipeBeyondCap,
    RecipeHeroShowman,
    RecipeHeroOverload,
    RecipeHidden5098,
    LayoutDual,
    LayoutSingle,
    LoopToggle,
    ScenarioListTitle,
    ScenarioAll8Bars,
    DirectorQuickTune,
    PinControls,
    AutoHideControls,
    SendToSandboxB,
    SendToSandboxA,
    ClipHuntHitToast,
    ClipHuntMissToast,
    ClipHuntIneligibleToast,
    ClipHuntLockedToast,
    LocoHandoffToast,
    HandoffBannerB,
    HandoffBannerA,
    FilmstripPageFmt,
    HiddenUnsupportedToast,
    Unlock5130ModeB,
    Unlock5130ModeA,
    Unlock4716Target6,
    Unlock4716Target1,
    VanillaLockBadge,
    FollowLeftBadge,
    GateBarTitle,
    GateBarHint,
    FirstDivFlag,
    ChainTag,
    SameTrack5,
    JudgingPreContact,
    FramesToContact,
    ResetSide,
    ApplyAndReplay,
    PlayAllReel,
    StopReel,
    FullScenarioList,
    StarGateLabel,
    PeekControls,
    WarnVanillaTitle,
    WarnVanillaDesc,
    WarnSendBRecommended,
    WarnKeepAForCompare,
    CollapseIslands,
    ExpandIslands,
    CustomPrefix,
    ClearFilters,
    MoveLibPreview,
    RarePoolWeight,
    DossierHeader,
    ContactsJumpHint,
    QuickSwitchHeader,
    ExitTheaterEsc,
    SyncNoAutoWrite,
    OnlyVault7,
    SeedLockedToast,
    LiveRecompute,
    TenKSimMeta,
    SeedLabel,
    DrawerTabRadar,
    DrawerTabStats,
    DrawerTabHidden,
    SyncRowLevers,
    SyncRowStarGate,
    SyncRowBeyondCap,
    SyncRowHero,
    SyncedNow,
    ReelSummaryFmt,
    RcpDescFollow,
    RcpDescBalanced,
    RcpDescBeyondCap,
    RcpDescShowman,
    RcpDescOverload,
    RcpDescHidden5098,
}

const TABLE: [[&str; 5]; 94] = [
    ["返回主調校台", "返回主调校台", "Workbench", "작업대로", "調整台へ"],
    ["FM27 自由舞台", "FM27 自由舞台", "FM27 Free Stage", "FM27 자유 무대", "FM27 フリーステージ"],
    ["沙盒", "沙盒", "Sandbox", "샌드박스", "サンドボックス"],
    ["動作庫", "动作库", "Move Library", "동작 라이브러리", "動作ライブラリ"],
    ["淺色", "浅色", "Light", "라이트", "ライト"],
    ["深色", "深色", "Dark", "다크", "ダーク"],
    ["劇院", "剧院", "Theater", "극장", "シアター"],
    ["退出劇院", "退出剧院", "Exit Theater", "극장 종료", "シアター終了"],
    ["全螢幕", "全屏", "Fullscreen", "전체 화면", "全画面"],
    ["退出全螢幕", "退出全屏", "Exit Fullscreen", "전체화면 종료", "全画面終了"],
    ["同球員對照", "同球员对照", "Same Player", "동일 선수 대조", "同一選手比較"],
    ["雙球員等級 PK", "双球员等级 PK", "Dual-Player PK", "이중 선수 PK", "選手別等級PK"],
    ["解鎖為雙球員 PK", "解锁为双球员 PK", "Unlock Dual-Player PK", "이중 선수 PK 해제", "選手別PKへ切替"],
    ["調參配方快選", "调参配方快选", "Quick Tuning Recipes", "빠른 튜닝 프리셋", "調整プリセット"],
    ["跟隨主調校台", "跟随主调校台", "Follow Workbench", "작업대 따름", "調整台に連動"],
    ["均衡實戰", "均衡实战", "Balanced Match", "균형 실전", "バランス実戦"],
    ["突破上限", "突破上限", "Beyond Cap", "상한 돌파", "上限突破"],
    ["英雄炫技", "英雄炫技", "Hero Showman", "히어로 쇼맨", "ヒーロー技巧"],
    ["英雄全開", "英雄全开", "Hero Overload", "히어로 최대", "ヒーロー全開"],
    ["隱藏 #5098", "隐藏 #5098", "Hidden #5098", "숨김 #5098", "隠し #5098"],
    ["並排雙畫面", "并排双画面", "Side by Side", "두 화면 나란히", "左右に並べて表示"],
    ["單畫面", "单画面", "Single", "단일", "単画面"],
    ["循環", "循环", "Loop", "반복", "ループ"],
    ["8 組 FM27 真實對決情境", "8 组 FM27 真实对决场景", "8 Official FM27 Duel Scenarios", "8종 공식 FM27 대결 시나리오", "8種の公式FM27対決状況"],
    ["8 情境即時分歧對照", "8 场景实时分歧对照", "Live 8-Scenario Comparison", "8개 시나리오 실시간 비교", "8状況リアルタイム比較"],
    ["導播快調", "导播快调", "Quick Tune", "빠른 조정", "クイック調整"],
    ["固定顯示", "固定显示", "Keep visible", "항상 표시", "常に表示"],
    ["自動隱藏", "自动隐藏", "Auto-hide", "자동 숨김", "自動で隠す"],
    ["送進沙盒實測（調參側）", "送进沙盒实测（调参侧）", "Test in Sandbox (Tuned)", "샌드박스 실측 (튜닝)", "サンドボックス検証 (調整)"],
    ["送進原版對照", "送进原版对照", "Send to Vanilla", "순정 대조로 보내기", "標準比較へ送る"],
    [
        "已找到實戰中觸發 #{id} 的種子 #{seed}，已從頭自動播放。",
        "已找到实战中触发 #{id} 的种子 #{seed}，已从头自动播放。",
        "Seed #{seed} triggered move #{id}. Playing from the start.",
        "시드 #{seed}에서 #{id} 동작이 발동했습니다. 처음부터 자동 재생합니다.",
        "シード #{seed} で動作 #{id} が発動しました。最初から自動再生します。",
    ],
    [
        "已對齊情境，但 #{id} 在 {trials} 次模擬中都未觸發。此動作可能不適用於 1vN，或球員屬性、開關設定未達觸發條件。",
        "已匹配场景，但 #{id} 在 {trials} 次模拟中均未触发。该动作可能不适用于 1vN，或球员属性、开关设置不满足触发条件。",
        "Scenario matched, but #{id} did not trigger in {trials} trials. It may not be a 1vN move. Check player attributes and settings.",
        "상황을 맞췄지만 {trials}회 시뮬레이션에서 #{id} 동작이 발동하지 않았습니다. 1vN 동작이 아니거나 선수 능력치 또는 설정이 조건에 맞지 않을 수 있습니다.",
        "状況を合わせて {trials} 回試しましたが、#{id} は発動しませんでした。1vN 対象外の動作か、選手の能力や設定が発動条件を満たしていない可能性があります。",
    ],
    [
        "已同步球員與情境；#{id} 不在 1vN／特殊射傳觸發池內，未執行目標種子搜尋",
        "已同步球员与场景；#{id} 不在 1vN／特殊射传触发池内，未执行目标种子搜索",
        "Synced player & scenario; #{id} is outside the 1vN & special-kick trigger pools, so no target-seed scan ran",
        "선수와 상황을 동기화했습니다. #{id}은(는) 1vN·특수 킥 발동 풀에 없어 대상 시드 탐색을 건너뛰었습니다",
        "選手と状況を同期しました。#{id} は 1vN・特殊キック発動プール外のため目標シード探索を行いませんでした",
    ],
    [
        "種子已鎖定，請先解鎖再搜尋能觸發此動作的種子。",
        "种子已锁定，请先解锁再搜索能触发该动作的种子。",
        "Unlock the seed before searching for this move.",
        "이 동작을 발동할 시드를 찾으려면 먼저 시드 잠금을 해제하세요.",
        "この動作が発動するシードを探すには、先にシードのロックを解除してください。",
    ],
    [
        "已依移動動作對齊球員性別、骨架與門將設定。移動動作不屬於 1vN 招式，不會搜尋觸發種子。",
        "已按移动动作匹配球员性别、骨骼和门将设置。移动动作不属于 1vN 技巧动作，不会搜索触发种子。",
        "Matched the player’s gender, rig and goalkeeper role. Locomotion clips are not 1vN skills, so no seed search was run.",
        "선수 성별, 골격, 골키퍼 설정을 맞췄습니다. 이동 동작은 1vN 개인기가 아니므로 시드를 검색하지 않습니다.",
        "選手の性別、骨格、GK 設定を合わせました。移動動作は 1vN のスキルではないため、シード検索は行いません。",
    ],
    ["已依動作庫對齊沙盒情境與調參側", "已按动作库匹配沙盒场景与调参侧", "Sandbox scenario and Tuned side matched to the Move Library selection", "동작 라이브러리 선택에 맞춰 샌드박스 상황과 튜닝 측을 설정했습니다", "動作ライブラリの選択に合わせてサンドボックスの状況と調整側を設定しました"],
    ["已依動作庫對齊沙盒情境與原版側", "已按动作库匹配沙盒场景与原版侧", "Sandbox scenario and Vanilla side matched to the Move Library selection", "동작 라이브러리 선택에 맞춰 샌드박스 상황과 순정 측을 설정했습니다", "動作ライブラリの選択に合わせてサンドボックスの状況と標準側を設定しました"],
    ["第 {cur} / {tot} 頁", "第 {cur} / {tot} 页", "Page {cur} / {tot}", "{cur} / {tot} 쪽", "{cur} / {tot} 頁"],
    [
        "此封存動作（0:NONE）沒有解鎖補丁，僅能在動作庫預覽，無法送入沙盒。",
        "此封存动作（0:NONE）没有解锁补丁，只能在动作库预览，无法送入沙盒。",
        "This archived 0:NONE clip has no unlock patch. You can only preview it in Move Library and cannot send it to Sandbox.",
        "이 보관 동작(0:NONE)은 잠금 해제 패치가 없어 동작 라이브러리에서만 미리 볼 수 있으며 샌드박스로 보낼 수 없습니다.",
        "この保管済み動作（0:NONE）には解除パッチがありません。動作ライブラリでのプレビュー専用で、サンドボックスには送れません。",
    ],
    ["模式 B (0.37s)", "模式 B (0.37s)", "Mode B (0.37s)", "모드 B (0.37s)", "モード B (0.37s)"],
    ["模式 A (5.60s)", "模式 A (5.60s)", "Mode A (5.60s)", "모드 A (5.60s)", "モード A (5.60s)"],
    ["目標 6:RARE", "目标 6:RARE", "Target 6:RARE", "대상 6:RARE", "対象 6:RARE"],
    ["目標 1:KICK", "目标 1:KICK", "Target 1:KICK", "대상 1:KICK", "対象 1:KICK"],
    ["原版鎖定", "原版锁定", "Vanilla locked", "순정 고정", "標準版に固定"],
    ["跟隨左側", "跟随左侧", "Same as left", "왼쪽과 동일", "左側に連動"],
    ["5 關判定條", "5 关判定条", "5-gate timeline", "5단계 판정표", "5段階の判定バー"],
    ["點任一關跳至該影格", "点击任一关跳到对应帧", "Click a gate to jump to its frame", "단계를 누르면 해당 프레임으로 이동합니다", "各段階をクリックすると該当フレームに移動します"],
    ["首個分歧", "首次分歧", "First divergence", "첫 분기", "最初の分岐"],
    ["連鎖", "连锁", "Chain", "연쇄", "連鎖"],
    ["5 關完全同軌", "5 关完全一致", "All 5 gates match", "5단계 모두 일치", "全5段階が一致"],
    ["判定中", "判定中", "Evaluating", "판정 중", "判定中"],
    ["距接觸 {n} 影格", "距接触还有 {n} 帧", "Frames to contact: {n}", "접촉까지 {n}프레임", "接触まであと{n}フレーム"],
    ["重設此側", "重置本侧", "Reset side", "이쪽 초기화", "この側をリセット"],
    ["套用並重播", "应用并重播", "Apply and replay", "적용 후 다시 재생", "適用して再生"],
    ["連播集錦", "连播集锦", "Play all highlights", "하이라이트 연속 재생", "ハイライト連続再生"],
    ["停止連播", "停止连播", "Stop highlights", "연속 재생 중지", "連続再生を停止"],
    ["完整情境清單", "全部场景列表", "All scenarios", "전체 시나리오 목록", "全シナリオ一覧"],
    ["明星閘門", "明星门槛", "Star Gate", "스타 조건", "スター判定"],
    ["暫時顯示控制列", "暂时显示控制栏", "Show controls briefly", "컨트롤 잠시 표시", "操作バーを一時表示"],
    ["原版 FM27 無法觸發", "原版 FM27 无法触发", "Vanilla FM27 cannot trigger", "순정 FM27에서 발동 불가", "標準FM27では発動不可"],
    [
        "原版 FM27 將此動作封存在 0:NONE。建議送至調參側模擬解封，原版僅供對照。",
        "原版 FM27 将此动作封存在 0:NONE。建议送至调参侧模拟解锁，原版仅供对照。",
        "Vanilla FM27 stores this move under 0:NONE. Try unlocking it on the Tuned side, or keep Vanilla for comparison.",
        "순정 FM27에서는 이 동작이 0:NONE에 보관됩니다. 튜닝 측에서 잠금 해제를 시험하고 순정은 비교용으로 사용하세요.",
        "標準FM27ではこの動作は 0:NONE に格納されています。調整側で解除を試し、標準側は比較用にお使いください。",
    ],
    ["改送調參側實測（建議）", "改送调参侧实测（建议）", "Send to Tuned (Recommended)", "튜닝 측으로 보내기 (권장)", "調整側へ送る（推奨）"],
    ["仍送原版當對照", "仍送原版当对照", "Keep Vanilla for Comparison", "순정 대조로 유지", "標準比較のまま送る"],
    ["收合浮島", "收起浮窗", "Collapse panels", "패널 접기", "パネルを畳む"],
    ["展開浮島", "展开浮窗", "Expand panels", "패널 펼치기", "パネルを開く"],
    ["自訂", "自定义", "Custom", "사용자 지정", "カスタム"],
    ["清除篩選", "清除筛选", "Clear filters", "필터 초기화", "絞り込みを解除"],
    ["動作庫預覽", "动作库预览", "Preview in Move Library", "동작 라이브러리에서 미리 보기", "動作ライブラリでプレビュー"],
    ["RARE 池權重", "RARE 池权重", "RARE pool weight", "RARE 풀 가중치", "RARE プールの重み"],
    ["動作檔案與實測", "动作档案与实测", "Move details and testing", "동작 정보 및 테스트", "動作の詳細とテスト"],
    ["接觸影格 · 點擊跳轉", "接触帧 · 点击跳转", "Contact frames · Click to jump", "접촉 프레임 · 클릭하여 이동", "接触フレーム · クリックで移動"],
    ["原地快選換招", "就地快速换招", "Quick move switch", "동작 빠른 전환", "動作のクイック切替"],
    ["退出劇院 (Esc)", "退出剧院 (Esc)", "Exit Theater (Esc)", "극장 종료 (Esc)", "シアター終了 (Esc)"],
    ["沙盒調整不會自動寫回主調校台或遊戲檔案。", "沙盒调整不会自动写回主调校台或游戏文件。", "Sandbox changes are not written to the workbench or game files automatically.", "샌드박스 변경 사항은 작업대나 게임 파일에 자동으로 저장되지 않습니다.", "サンドボックスの変更は調整台やゲームファイルに自動で書き込まれません。"],
    ["僅封存 7 招", "仅封存 7 招", "7 unlockable moves only", "해제 가능한 7개만", "解除可能な7種のみ"],
    ["種子已鎖定，請先解除鎖定。", "种子已锁定，请先解锁。", "Unlock the seed first.", "먼저 시드 잠금을 해제하세요.", "先にシードのロックを解除してください。"],
    ["即時重算", "实时重算", "Live recalculation", "실시간 재계산", "リアルタイム再計算"],
    ["模擬 10,000 球", "模拟 10,000 球", "10,000 simulated plays", "10,000회 시뮬레이션", "10,000回のシミュレーション"],
    ["種子", "种子", "Seed", "시드", "シード"],
    ["情境與雷達", "场景与雷达", "Scenario and radar", "시나리오 및 레이더", "状況とレーダー"],
    ["10k 分歧", "10k 分歧", "10k stats", "10k 통계", "10k 統計"],
    ["權重與解封", "权重与解锁", "Weights and unlocks", "가중치 및 해제", "重みと解除"],
    ["主調校台 levers.cfg", "主调校台 levers.cfg", "Workbench levers.cfg", "작업대 levers.cfg", "調整台 levers.cfg"],
    ["明星閘門 vt[20]", "明星门槛 vt[20]", "Star Gate vt[20]", "스타 조건 vt[20]", "スター判定 vt[20]"],
    ["突破上限", "突破上限", "Beyond Cap", "상한 돌파", "上限突破"],
    ["英雄名單 heroes.cfg", "英雄名单 heroes.cfg", "Hero roster heroes.cfg", "히어로 명단 heroes.cfg", "ヒーローリスト heroes.cfg"],
    ["剛剛同步", "刚刚同步", "Just synced", "방금 동기화됨", "同期済み"],
    ["分歧 {div}/{total} · 調參 RARE {rare}/{total}", "分歧 {div}/{total} · 调参 RARE {rare}/{total}", "Divergences {div}/{total} · Tuned RARE {rare}/{total}", "분기 {div}/{total} · 튜닝 RARE {rare}/{total}", "分岐 {div}/{total} · 調整後 RARE {rare}/{total}"],
    ["沿用主調校台目前設定", "沿用主调校台当前设置", "Use current workbench settings", "현재 작업대 설정 사용", "調整台の現在の設定を使用"],
    ["套用均衡實戰曲線", "应用均衡实战曲线", "Use balanced match curves", "균형 실전 곡선 적용", "実戦向けのバランス曲線を適用"],
    ["提高明星球員的才華上限", "提高明星球员的才华上限", "Raise the flair cap for stars", "스타 선수의 천재성 상한 증가", "スター選手の直観力上限を引き上げる"],
    ["英雄球員偏好花式動作", "英雄球员偏好花式动作", "Favor tricks for Hero players", "히어로 선수의 개인기 동작 우선", "ヒーロー選手の技巧的な動作を優先"],
    ["啟用英雄全開預設", "启用英雄全开预设", "Enable the Hero Overload preset", "히어로 최대 프리셋 적용", "ヒーロー全開プリセットを適用"],
    ["在調參側試用封存動作 #5098", "在调参侧试用封存动作 #5098", "Try archived move #5098 on the Tuned side", "튜닝 측에서 보관 동작 #5098 시험", "調整側で封印動作 #5098 を試す"],
];

/// Returns the localized UI copy for `key` in `lang`.
pub fn stext(key: StageText, lang: Lang) -> &'static str {
    TABLE[key as usize][lang as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED;

    #[test]
    fn stage_format_keys_keep_substitutions_in_every_language() {
        for lang in Lang::ALL {
            assert!(stext(StageText::FramesToContact, lang).contains("{n}"));
            let hit = stext(StageText::ClipHuntHitToast, lang);
            let miss = stext(StageText::ClipHuntMissToast, lang);
            assert!(hit.contains("#{id}") && hit.contains("#{seed}"));
            assert!(miss.contains("#{id}") && miss.contains("{trials}"));
            let skipped = stext(StageText::ClipHuntIneligibleToast, lang);
            assert!(skipped.contains("#{id}") && !skipped.contains("{trials}") && !skipped.contains("{seed}"));
            let summary = stext(StageText::ReelSummaryFmt, lang);
            assert!(summary.contains("{div}") && summary.contains("{rare}"));
            assert_eq!(summary.matches("{total}").count(), 2);
        }
    }

    #[test]
    fn handoff_and_reel_use_the_same_side_names_as_the_stage() {
        use StageText::*;
        for lang in Lang::ALL {
            let [vanilla, tuned] = crate::sandbox_text::short_side_labels(lang);
            for key in [SendToSandboxA, HandoffBannerA, WarnVanillaTitle, WarnKeepAForCompare] {
                assert!(stext(key, lang).contains(vanilla), "{key:?} in {lang:?}");
            }
            for key in [SendToSandboxB, HandoffBannerB, WarnSendBRecommended, WarnVanillaDesc, ReelSummaryFmt, RcpDescHidden5098] {
                assert!(stext(key, lang).contains(tuned), "{key:?} in {lang:?}");
            }
            assert!(stext(WarnVanillaDesc, lang).contains("0:NONE"));
        }
    }

    #[test]
    fn unlock_labels_preserve_engine_values_in_each_language() {
        for lang in Lang::ALL {
            for (key, value) in [
                (StageText::Unlock5130ModeB, "0.37s"),
                (StageText::Unlock5130ModeA, "5.60s"),
                (StageText::Unlock4716Target6, "6:RARE"),
                (StageText::Unlock4716Target1, "1:KICK"),
                (StageText::HiddenUnsupportedToast, "0:NONE"),
            ] {
                assert!(stext(key, lang).contains(value));
                if lang != Lang::En {
                    assert_ne!(stext(key, lang), stext(key, Lang::En));
                }
            }
        }
    }

    #[test]
    fn all_stage_text_keys_cover_five_languages_with_zero_emoji_or_simplified_leaks() {
        assert_eq!(ALL.len(), TABLE.len());
        for &key in ALL {
            for lang in Lang::ALL {
                let s = stext(key, lang);
                assert!(!s.trim().is_empty(), "{key:?} empty in {lang:?}");
                assert!(
                    !s.chars().any(|ch| ('\u{1F300}'..='\u{1FAFF}').contains(&ch)),
                    "emoji in {key:?} ({lang:?}): {s}",
                );
                if lang == Lang::ZhTw {
                    for bad in ZH_TW_FORBIDDEN_SIMPLIFIED {
                        assert!(!s.contains(bad), "simplified '{bad}' in {key:?}: {s}");
                    }
                }
            }
        }
    }
}
