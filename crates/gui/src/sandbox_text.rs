#[path = "sandbox_text_more.rs"]
mod more;

use fm27_tuner_core::Lang;

macro_rules! sandbox_text_keys {
    ($($key:ident,)+) => {
        /// Localized copy keys for the Sandbox workspace.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum SandboxText { $($key,)+ }

        /// Exhaustive list of Sandbox text keys for 5-language regression tests.
        #[cfg(test)]
        pub const ALL: &[SandboxText] = &[$(SandboxText::$key,)+];
    };
}

sandbox_text_keys! {
    SyncLiveTitle,
    WhatIfActiveTitle,
    WhatIfBtn,
    WhatIfClose,
    WriteBack,
    WriteBackDone,
    ResetWhatIf,
    WhatIfCurve,
    WhatIfStar,
    WhatIfHero,
    WhatIfHeroPreset,
    WhatIfZone,
    WhatIfInherit,
    WatchedMatch,
    UnwatchedMatch,
    AccPlayer,
    AccScenario,
    AccWeights,
    AccHidden,
    PresetsLbl,
    HeroPickLbl,
    HeroPickNone,
    HeroRosterEmpty,
    AttrsLbl,
    CaLbl,
    RepLbl,
    CfLbl,
    PpmLbl,
    GkFlag,
    DefendersLbl,
    AddDefender,
    CarrySpeed,
    ExitAngle,
    BallHeight,
    DangerZoneLbl,
    ThresholdLbl,
    RpdWeightSub,
    VanillaTick,
    ResetWeights,
    FixParadox,
    PreviewInAnimLib,
    HiddenEnabledCount,
    ShuffleSeed,
    FindDivergent,
    ScanningProgress,
    DivergentReel,
    SeedLockTip,
    DivergedChip,
    MatchedChip,
    FindDivergentLink,
    PodVanilla,
    PodTuned,
    NarrowAutoCollapse,
    OrbitHint,
    FocusDual,
    FocusLeft,
    FocusRight,
    CamBroadcast,
    CamCloseup,
    CamTopDown,
    OverlaysToggle,
    Computing,
    TabStats,
    TabPatch,
    ChainTitle,
    SeedLabel,
    FirstDivBadge,
    DownstreamBadge,
    ChainFootSplit,
    ChainFootMatch,
    PodCardsTitle,
    CostVsThresh,
    DemotedTag,
    HiddenTag,
    MirrorTag,
    McTitle,
    McDivergeRate,
    BucketRare,
    BucketFlair,
    BucketBasic,
    BucketSpecial,
    BucketBeaten,
    BucketDisp,
    BucketDemote,
    HeroLadderTitle,
    ColTier,
    ColFlairMean,
    Cost16Title,
    CostModeTuned,
    CostModeVanilla,
    CostModeBoth,
    CostEmpty,
    SyntheticBanner,
    DiskStatusTitle,
    DiskVanilla,
    DiskPatched,
    DiskLocked,
    DiskMissing,
    RescanDisk,
    SchemaDiffTitle,
    NoSchemaChanges,
    PackPatchTitle,
    NoPackPatches,
    ColOffset,
    ColBytes,
    ColClip,
    DeployHintNote,
    BackupValidBadge,
    WriteBackHeroSkipped,
    RestoreSchemasNote,
    RestorePackNote,
}

const TABLE: [[&str; 5]; 62] = [
    ["即時同步 · 主調校台", "实时同步 · 主调校台", "Live Sync · Workbench", "실시간 동기화 · 작업대", "ライブ同期・調整台"],
    ["What-If 臨時覆寫 ({n} 項)", "What-If 临时覆盖 ({n} 项)", "What-If Active ({n})", "What-If 덮어쓰기 ({n}개)", "What-If 上書き中（{n}件）"],
    ["What-If", "What-If", "What-If", "What-If", "What-If"],
    ["收合", "收起", "Hide", "접기", "閉じる"],
    ["寫回調校台", "写回调校台", "Write Back", "작업대에 반영", "調整台へ反映"],
    [
        "已將沙盒 What-If 設定寫回主調校台",
        "已将沙盒 What-If 设置写回主调校台",
        "Wrote sandbox What-If settings back to the workbench",
        "샌드박스 What-If 설정을 작업대에 반영했습니다",
        "サンドボックスのWhat-If設定を調整台へ反映しました",
    ],
    ["重設", "重置", "Reset", "초기화", "リセット"],
    ["屬性曲線", "属性曲线", "Attribute Curve", "능력치 곡선", "能力曲線"],
    ["明星模式", "明星模式", "Star Boost", "스타 모드", "スターモード"],
    ["英雄模式", "英雄模式", "Hero Mode", "히어로 모드", "ヒーローモード"],
    ["英雄預設組", "英雄预设组", "Hero Preset", "히어로 프리셋", "ヒーロープリセット"],
    ["關鍵爆發預覽", "关键爆发预览", "Clutch Boost Preview", "클러치 발동 미리보기", "クラッチ発動プレビュー"],
    ["跟隨主調校台", "跟随主调校台", "Workbench", "작업대 따름", "調整台に連動"],
    ["觀看比賽", "观看比赛", "Watched", "관전 경기", "観戦試合"],
    ["未觀看", "未观看", "Simulated", "미관전", "非観戦"],
    ["測試球員", "测试球员", "Test Player", "테스트 선수", "検証選手"],
    ["對決情境與 360° 雷達", "对决场景与 360° 雷达", "Scenario & 360° Radar", "시나리오 · 360° 레이더", "対決状況・360°レーダー"],
    ["動作匹配權重 (schemas)", "动作匹配权重 (schemas)", "Matcher Weights (schemas)", "모션 매처 가중치", "照合重み (schemas)"],
    ["隱藏動作解封 (pack.cat)", "隐藏动作解封 (pack.cat)", "Hidden Moves (pack.cat)", "숨김 동작 해금 (pack.cat)", "隠し動作解放 (pack.cat)"],
    ["內建球員預設", "内置球员预设", "Player Presets", "선수 프리셋", "選手プリセット"],
    ["英雄名單快選", "英雄名单快选", "Hero Roster", "히어로 명단 빠른 선택", "ヒーロー名簿から選択"],
    ["未綁定英雄", "未绑定英雄", "None", "히어로 미연동", "ヒーロー未連携"],
    ["目前無英雄名單", "当前无英雄名单", "No heroes in roster", "등록된 히어로 없음", "登録ヒーローなし"],
    ["核心 12 項屬性", "核心 12 项属性", "Core 12 Attributes", "핵심 12개 능력치", "主要12能力値"],
    ["CA 當前能力", "CA 当前能力", "Current Ability", "CA 현재 능력", "CA 現在の能力"],
    ["當前聲望", "当前声望", "Reputation", "현재 명성", "現在の評価"],
    ["自由度", "自由度", "Creative Freedom", "창의적 자유도", "自由度"],
    ["球員習慣 (18 項)", "球员习惯 (18 项)", "Player Traits (18)", "선수 특성 (18개)", "選手の特徴（18種）"],
    ["門將", "门将", "GK", "GK", "GK"],
    ["防守者 ({n}/3)", "防守者 ({n}/3)", "Defenders ({n}/3)", "수비수 ({n}/3)", "守備選手（{n}/3）"],
    ["+ 新增", "+ 添加", "+ Add", "+ 추가", "+ 追加"],
    ["帶球速度", "带球速度", "Carry Speed", "드리블 속도", "ドリブル速度"],
    ["出球方向角", "出球方向角", "Exit Angle", "돌파 각도", "進行方向角"],
    ["來球高度", "来球高度", "Ball Height", "공 높이", "ボール高度"],
    ["場地危險區", "场地危险区", "Pitch Zone", "경기장 구역", "ピッチ区域"],
    ["降級成本門檻", "降级成本阈值", "Fallback Threshold", "강등 비용 임계값", "降格コスト閾値"],
    ["根位移方向權重", "根位移方向权重", "Root Pos Dir", "루트 방향 가중치", "ルート方向重み"],
    ["原版 {v}", "原版 {v}", "Vanilla {v}", "순정 {v}", "標準 {v}"],
    ["還原原版權重", "恢复原版权重", "Reset Weights", "기본 가중치 복원", "標準重みに戻す"],
    ["同步設門檻 9999", "同步设阈值 9999", "Set Threshold 9999", "임계값 9999로 상향", "閾値を9999へ引上げ"],
    ["在動作庫預覽", "在动作库预览", "Preview in Move Library", "동작 라이브러리에서 미리보기", "動作ライブラリで再生"],
    ["{n}/7 已啟用", "{n}/7 已启用", "{n}/7 active", "{n}/7 활성", "{n}/7 有効"],
    ["隨機種子", "随机种子", "Random Seed", "무작위 시드", "ランダムシード"],
    ["找分歧種子", "找分歧种子", "Find divergent", "분기 시드 찾기", "分岐シード検索"],
    ["掃描中 {cur}/{max}", "扫描中 {cur}/{max}", "Scanning {cur}/{max}", "탐색 중 {cur}/{max}", "探索中 {cur}/{max}"],
    ["分歧集錦", "分歧集锦", "Divergence reel", "분기 하이라이트", "分岐リール"],
    ["鎖定種子", "锁定种子", "Lock Seed", "시드 잠금", "シード固定"],
    ["分歧", "分歧", "Diverged", "분기", "分岐"],
    ["一致", "一致", "Matched", "일치", "一致"],
    ["找分歧種子 →", "找分歧种子 →", "Find divergent →", "분기 시드 찾기 →", "分岐シード検索 →"],
    ["原版 FM27", "原版 FM27", "Vanilla FM27", "순정 FM27", "標準 FM27"],
    ["調參後", "调参后", "Tuned", "튜닝 적용", "調整後"],
    ["視窗過窄，已切換單視角", "窗口过窄，已切换单视角", "Narrow viewport: focused on Tuned pod", "창이 좁아 튜닝 단일 뷰로 전환됨", "幅が狭いため調整側単一表示に切替"],
    [
        "左鍵拖曳旋轉 · 滾輪縮放 · 雙擊重設鏡頭",
        "左键拖动旋转 · 滚轮缩放 · 双击重置镜头",
        "Drag to orbit · Scroll to zoom · Double-click to reset",
        "드래그 회전 · 휠 확대 · 더블클릭 초기화",
        "ドラッグ回転・ホイール拡縮・ダブルクリック初期化",
    ],
    ["雙視角", "双视角", "Dual", "양측", "両視点"],
    ["原版", "原版", "Vanilla", "순정", "標準"],
    ["調參", "调参", "Tuned", "튜닝", "調整"],
    ["轉播", "转播", "Broadcast", "중계", "中継"],
    ["特寫", "特写", "Close-up", "클로즈업", "近接"],
    ["俯視", "俯视", "Top-Down", "탑뷰", "俯瞰"],
    ["疊圖", "叠加层", "Overlays", "오버레이", "オーバーレイ"],
    ["背景重算中…", "后台重算中…", "Simulating…", "시뮬레이션 중…", "再計算中…"],
];

/// Returns the localized string for `key` in `lang`.
pub fn text(key: SandboxText, lang: Lang) -> &'static str {
    let idx = key as usize;
    if idx < TABLE.len() {
        TABLE[idx][lang as usize]
    } else {
        more::TABLE[idx - TABLE.len()][lang as usize]
    }
}

pub(crate) fn short_side_labels(lang: Lang) -> [&'static str; 2] {
    [SandboxText::FocusLeft, SandboxText::FocusRight].map(|key| text(key, lang))
}

/// Substitutes named `{placeholder}` arguments into a localized Sandbox template.
pub fn fill(key: SandboxText, lang: Lang, args: &[(&str, &str)]) -> String {
    let mut template = text(key, lang);
    let mut result = String::new();
    while let Some((prefix, tail)) = template.split_once('{') {
        let Some((name, suffix)) = tail.split_once('}') else {
            break;
        };
        result.push_str(prefix);
        if let Some((_, val)) = args.iter().find(|(k, _)| *k == name) {
            result.push_str(val);
        }
        template = suffix;
    }
    result.push_str(template);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED;

    fn has_cjk_or_fullwidth(s: &str) -> bool {
        s.chars().any(|ch| {
            ('\u{4E00}'..='\u{9FFF}').contains(&ch)
                || ('\u{3000}'..='\u{303F}').contains(&ch)
                || ('\u{FF00}'..='\u{FFEF}').contains(&ch)
        })
    }

    fn has_color_emoji(s: &str) -> bool {
        s.chars().any(|ch| ('\u{1F300}'..='\u{1FAFF}').contains(&ch))
    }

    #[test]
    fn all_sandbox_copy_keys_cover_five_languages_cleanly() {
        assert_eq!(ALL.len(), TABLE.len() + more::TABLE.len());
        for &key in ALL {
            for lang in Lang::ALL {
                let s = text(key, lang);
                assert!(!s.trim().is_empty(), "{key:?} empty in {lang:?}");
                assert!(!has_color_emoji(s), "{key:?} has emoji in {lang:?}: {s}");
                assert!(!s.contains("plan_"), "{key:?} leaks plan key: {s}");
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk_or_fullwidth(s), "{key:?} has CJK/fullwidth in {lang:?}: {s}");
                }
                if lang == Lang::ZhTw {
                    for bad in ZH_TW_FORBIDDEN_SIMPLIFIED {
                        assert!(!s.contains(bad), "{key:?} ZhTw has simplified {bad}: {s}");
                    }
                }
            }
        }
        assert_eq!(fill(SandboxText::HiddenEnabledCount, Lang::En, &[("n", "3")]), "3/7 active");
        assert_eq!(fill(SandboxText::WhatIfActiveTitle, Lang::ZhTw, &[("n", "2")]), "What-If 臨時覆寫 (2 項)");
    }
}
