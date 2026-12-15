//! 5-language UI copy for the Animation Library (`Ctrl+5`) and opt-in `sianim` deploy/revert controls.

use fm27_tuner_core::Lang;

macro_rules! anim_strings {
    ($($name:ident => $row:expr,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum AnimText { $($name,)+ }
        pub const ALL: &[AnimText] = &[$(AnimText::$name,)+];
        const TABLE: [[&str; 5]; ALL.len()] = [$($row,)+];
    };
}

anim_strings! {
    RailTitle => ["官方動作庫", "官方动作库", "Move Library", "동작 라이브러리", "動作ライブラリ"],
    RailSub => [
        "FM27 27.2.0 唯讀動作與 86 骨預覽",
        "FM27 27.2.0 只读动作与 86 骨预览",
        "FM27 27.2.0 Read-Only Clips & 86-Bone Rig",
        "FM27 27.2.0 읽기 전용 동작 및 86본 리깅",
        "FM27 27.2.0 読取専用クリップ・86ボーン",
    ],
    SearchPlaceholder => [
        "搜尋招式、別名或編號…",
        "搜索招式、别名或编号…",
        "Search move, alias, or ID…",
        "동작, 별칭 또는 ID 검색…",
        "技名・別名・ID で検索…",
    ],
    CatAll => ["全部", "全部", "All", "전체", "すべて"],
    GenderAll => ["全部", "全部", "All", "전체", "すべて"],
    GenderMale => ["男足", "男足", "Male", "남자", "男子"],
    GenderFemale => ["女足", "女足", "Female", "여자", "女子"],
    OnlyHidden => ["僅封存", "仅封存", "Archived", "봉인만", "封印のみ"],
    UnlockableTag => ["可解封", "可解封", "Unlockable", "해금 가능", "解除可"],
    UnlockedDiskTag => ["已解封", "已解封", "Unlocked", "해금됨", "解放済"],
    PrevClip => ["上一個", "上一个", "Prev", "이전", "前へ"],
    NextClip => ["下一個", "下一个", "Next", "다음", "次へ"],
    NoMatches => [
        "沒有符合篩選條件的動作",
        "没有符合筛选条件的动作",
        "No clips match the current filter",
        "현재 필터와 일치하는 동작이 없습니다",
        "条件に一致する動作がありません",
    ],
    ClearFilters => ["清除篩選", "清除筛选", "Clear Filters", "필터 초기화", "フィルタ解除"],
    ScanningTitle => [
        "正在掃描 FM27 官方動作檔…",
        "正在扫描 FM27 官方动作文件…",
        "Scanning FM27 official animations…",
        "FM27 공식 애니메이션 스캔 중…",
        "FM27 公式アニメーションをスキャン中…",
    ],
    ScanningSub => [
        "唯讀解析 pack.cat、步態庫與 86 骨骨架",
        "只读解析 pack.cat、步态库与 86 骨骨架",
        "Reading pack.cat, locomotion banks & 86-bone skeletons read-only",
        "pack.cat, 이동 뱅크 및 86본 골격을 읽기 전용으로 분석 중",
        "pack.cat・走行バンク・86ボーン骨格を読み取り専用で解析中",
    ],
    MissingTitle => [
        "尚未載入 FM27 官方動作庫",
        "尚未加载 FM27 官方动作库",
        "FM27 Move Library Not Loaded",
        "FM27 공식 동작 라이브러리 미로드",
        "FM27 公式動作ライブラリ未読込",
    ],
    MissingBody => [
        "找不到 shared/data/sianim/animations/pack.cat。請選擇 FM27 安裝資料夾或重新掃描；沙盒內建模擬不受影響。",
        "找不到 shared/data/sianim/animations/pack.cat。请选择 FM27 安装文件夹或重新扫描；沙盒内置模拟不受影响。",
        "Could not locate shared/data/sianim/animations/pack.cat. Choose your FM27 folder or rescan; Sandbox built-in simulation still works.",
        "shared/data/sianim/animations/pack.cat 파일을 찾지 못했습니다. FM27 폴더를 선택하거나 다시 스캔하세요(샌드박스 내장 시뮬레이션은 정상 작동).",
        "shared/data/sianim/animations/pack.cat が見つかりません。FM27 フォルダを選択するか再スキャンしてください（サンドボックスの内蔵シミュレーションには影響しません）。",
    ],
    RescanBtn => ["重新掃描", "重新扫描", "Rescan", "다시 스캔", "再スキャン"],
    ChooseFolderBtn => [
        "選擇 FM27 資料夾…",
        "选择 FM27 文件夹…",
        "Choose FM27 Folder…",
        "FM27 폴더 선택…",
        "FM27 フォルダを選択…",
    ],
    MirrorLbl => ["鏡像", "镜像", "Mirror", "좌우 반전", "左右反転"],
    RootMotionLbl => ["根位移", "根位移", "Root Motion", "루트 이동", "ルート移動"],
    CamBroadcast => ["轉播", "转播", "Broadcast", "중계", "中継"],
    CamCloseup => ["特寫", "特写", "Close-up", "클로즈업", "近接"],
    CamTopDown => ["俯視", "俯视", "Top-Down", "탑뷰", "俯瞰"],
    BallNodePrefix => ["觸球節點", "触球节点", "Ball node", "터치 노드", "接触ノード"],
    EstimatedBallChip => ["推估參考球", "推估参考球", "Estimated Ref Ball", "추정 참고 공", "推定参考ボール"],
    StateOn => ["開", "开", "On", "켜짐", "ON"],
    StateOff => ["關", "关", "Off", "꺼짐", "OFF"],
    DossierMetaTitle => ["動作技術檔案", "动作技术档案", "Clip Profile", "동작 상세 정보", "動作テクニカル情報"],
    FieldFile => ["檔案路徑", "文件路径", "Archive Path", "아카이브 경로", "アーカイブパス"],
    FieldBank => ["來源庫", "来源库", "Bank", "뱅크", "バンク"],
    FieldEnum => ["動作列舉", "动作枚举", "Action Enum", "액션 코드", "アクション種別"],
    FieldDuration => ["時長 / 幀數", "时长 / 帧数", "Duration / Frames", "길이 / 프레임", "時間 / フレーム"],
    ContactTitle => ["觸球時間軸", "触球时间轴", "Contact Timeline", "볼 터치 타임라인", "ボール接触タイムライン"],
    ContactHint => [
        "點擊標籤跳至觸球幀並暫停",
        "点击标签跳至触球帧并暂停",
        "Click a chip to jump & pause on that frame",
        "칩을 클릭하면 해당 프레임으로 이동 후 일시정지합니다",
        "チップを押すと接触フレームへ移動し一時停止します",
    ],
    ContactEmpty => [
        "此動作不含球體接觸事件",
        "此动作不含球体接触事件",
        "No ball contact events in this clip",
        "이 동작에는 볼 터치 이벤트가 없습니다",
        "この動作にはボール接触イベントがありません",
    ],
    BallKinTitle => [
        "球體運動學 (slot[91])",
        "球体运动学 (slot[91])",
        "Ball Kinematics (slot[91])",
        "볼 운동학 (slot[91])",
        "ボール運動学 (slot[91])",
    ],
    BallOutSpeed => ["出球速度", "出球速度", "Out Speed", "방출 속도", "射出速度"],
    BallOutElev => ["出球仰角", "出球仰角", "Out Elev.", "발사 각도", "射出仰角"],
    BallInSpeed => ["來球速度", "来球速度", "In Speed", "진입 속도", "進入速度"],
    NoBallRelease => [
        "無出球釋放數據",
        "无出球释放数据",
        "No ball release kinematics",
        "볼 방출 데이터 없음",
        "ボール放出データなし",
    ],
    PpmHintTitle => [
        "觸發條件與球員習慣",
        "触发条件与球员习惯",
        "Trigger & Trait Hint",
        "발동 조건 및 특성 힌트",
        "発動条件・特徴ヒント",
    ],
    UnlockBridgeTitle => [
        "隱藏動作一鍵解封橋",
        "隐藏动作一键解封桥",
        "Hidden Clip Unlock Bridge",
        "숨김 동작 원클릭 해금 브리지",
        "隠し動作ワンクリック解除ブリッジ",
    ],
    UnlockAdd => ["加入解封清單", "加入解封清单", "Add to Unlock List", "해금 목록에 추가", "解除リストに追加"],
    UnlockRemove => ["移出解封清單", "移出解封清单", "Remove from List", "해금 목록에서 제거", "解除リストから外す"],
    TestInSandbox => ["到沙盒實測 →", "到沙盒实测 →", "Test in Sandbox →", "샌드박스 테스트 →", "サンドボックスで試す →"],
    ModeOptLabel => ["補丁模式", "补丁模式", "Patch Mode", "패치 모드", "パッチモード"],
    TargetOptLabel => ["目標動作池", "目标动作池", "Target Pool", "대상 액션 풀", "適用先プール"],
    DeploySianimToggle => [
        "同時套用遊戲動作檔補丁",
        "同时应用游戏动作文件补丁",
        "Also apply game animation patches",
        "게임 동작 파일 패치도 함께 적용",
        "ゲーム動作ファイルパッチも適用",
    ],
    DeployConfirmWithSianim => [
        "套用（含動作檔）",
        "应用（含动作文件）",
        "Apply (incl. sianim)",
        "적용 (동작 파일 포함)",
        "反映（動作ファイル含む）",
    ],
    StatusVanilla => ["27.2.0 原版", "27.2.0 原版", "27.2.0 Vanilla", "27.2.0 원본", "27.2.0 標準"],
    StatusPatched => ["已修補", "已修补", "Patched", "패치됨", "パッチ適用済"],
    StatusLocked => ["版本不符 · 已鎖定", "版本不符 · 已锁定", "Mismatch · Locked", "버전 불일치 · 잠금", "不一致・ロック"],
    StatusReadOnly => ["macOS 唯讀簽章", "macOS 只读签名", "macOS Read-Only", "macOS 읽기 전용", "macOS 読取専用"],
    ReadOnlyDetail => [
        "Apple 程式碼簽章保護 macOS 的 fm.app 內的 sianim。動作庫與沙盒可直接唯讀預覽，僅 Windows 可套用動作檔補丁。",
        "macOS 上，Apple 代码签名保护 fm.app 内的 sianim。动作库和沙盒可直接只读预览，仅 Windows 支持修改磁盘上的动作文件。",
        "Apple code signing protects sianim inside fm.app on macOS. Move Library and Sandbox previews are read-only. Only Windows can patch files on disk.",
        "macOS에서는 Apple 코드 서명이 fm.app 안의 sianim을 보호합니다. 동작 라이브러리와 샌드박스에서 읽기 전용으로 미리 볼 수 있으며, 파일 패치는 Windows에서만 가능합니다.",
        "macOS では Apple のコード署名が fm.app 内の sianim を保護しています。動作ライブラリとサンドボックスでは読み取り専用でプレビューできます。ファイルへのパッチ適用は Windows のみです。",
    ],
    StatusMissing => ["未偵測到 sianim", "未检测到 sianim", "sianim Missing", "sianim 미감지", "sianim 未検出"],
    StatusChecking => ["驗證 SHA-256 中…", "验证 SHA-256 中…", "Verifying SHA-256…", "SHA-256 검증 중…", "SHA-256 検証中…"],
    UncheckedHint => [
        "未勾選，不會寫入",
        "未勾选，不会写入",
        "Unchecked — not written",
        "선택 안 함 — 쓰기 없음",
        "未チェック・書き込みなし",
    ],
    UnchangedRow => ["未變更", "未变更", "Unchanged", "변경 없음", "変更なし"],
    RestoreVanillaRow => ["還原為原版", "还原为原版", "Restore to vanilla", "원본으로 복원", "標準へ復元"],
    BackupLine1 => [
        "原版備份：BepInEx/plugins/FM27EngineTuner/backups/sianim-vanilla/",
        "原版备份：BepInEx/plugins/FM27EngineTuner/backups/sianim-vanilla/",
        "Vanilla backup: BepInEx/plugins/FM27EngineTuner/backups/sianim-vanilla/",
        "원본 백업: BepInEx/plugins/FM27EngineTuner/backups/sianim-vanilla/",
        "標準バックアップ：BepInEx/plugins/FM27EngineTuner/backups/sianim-vanilla/",
    ],
    BackupLine2 => [
        "僅驗證原版 SHA-256 時建立一次，永不覆蓋原版備份",
        "仅验证原版 SHA-256 时创建一次，永不覆盖原版备份",
        "Created once after vanilla SHA-256 verification; never overwritten",
        "원본 SHA-256 검증 시 1회만 생성되며 절대 덮어쓰지 않습니다",
        "標準 SHA-256 検証後に1回のみ作成され上書きされません",
    ],
    LockedHead => [
        "pack.cat 版本指紋不符（已安全鎖定）",
        "pack.cat 版本指纹不符（已安全锁定）",
        "pack.cat SHA-256 mismatch (safely locked)",
        "pack.cat SHA-256 불일치 (안전 잠금)",
        "pack.cat SHA-256 不一致（安全ロック中）",
    ],
    LockedDetail => [
        "偵測到非 27.2.0+2531741 原版且非本工具修補的檔案，已停用動作檔寫入；不影響動作庫瀏覽與 BepInEx 部署。",
        "检测到非 27.2.0+2531741 原版且非本工具修补的文件，已禁用动作文件写入；不影响动作库浏览与 BepInEx 部署。",
        "File matches neither 27.2.0+2531741 vanilla nor a known tuner patch. Animation patching is disabled; Move Library and BepInEx deployment remain unaffected.",
        "27.2.0+2531741 원본이나 본 도구 패치와 일치하지 않아 애니메이션 쓰기를 잠갔습니다. 동작 라이브러리 열람과 BepInEx 배포에는 영향이 없습니다.",
        "27.2.0+2531741 標準および本ツール適用状態のいずれとも一致しないため書き込みを無効化しました。動作ライブラリ閲覧や BepInEx 導入には影響しません。",
    ],
    BackupMissingDetail => [
        "磁碟上的 pack.cat 已修補但找不到有效的原版備份；請先透過 Steam 驗證遊戲檔案完整性後再操作。",
        "磁盘上的 pack.cat 已修补但找不到有效的原版备份；请先通过 Steam 验证游戏文件完整性后再操作。",
        "pack.cat is patched on disk, but its verified vanilla backup is missing. Verify game files via Steam before patching or reverting.",
        "디스크의 pack.cat이 패치되어 있으나 유효한 원본 백업이 없습니다. Steam 무결성 검사 후 다시 시도하세요.",
        "pack.cat はパッチ済ですが有効な標準バックアップがありません。Steam の整合性確認後に再実行してください。",
    ],
    RevertIdle => ["還原原版 sianim", "还原原版 sianim", "Revert Vanilla sianim", "원본 sianim 복원", "標準 sianim へ復元"],
    RevertArmed => ["再次點擊確認還原", "再次点击确认还原", "Confirm Revert", "다시 클릭해 복원", "再クリックで復元"],
    RevertBusy => ["正在還原…", "正在还原…", "Reverting…", "복원 중…", "復元中…"],
    RevertSuccessToast => [
        "已還原原版 sianim · SHA-256 驗證通過",
        "已还原原版 sianim · SHA-256 验证通过",
        "Restored vanilla sianim · SHA-256 verified",
        "원본 sianim 복원 완료 · SHA-256 검증 통과",
        "標準 sianim を復元しました・SHA-256 検証済",
    ],
}

/// Returns the static localized string for `key` in `lang`.
pub fn text(key: AnimText, lang: Lang) -> &'static str {
    TABLE[key as usize][lang as usize]
}

/// Formats the `pack.cat` patch summary line shown inside the Deploy Confirm modal.
pub fn pack_patch_summary(lang: Lang, clip_count: usize, byte_count: usize) -> String {
    if clip_count == 0 {
        return text(AnimText::UnchangedRow, lang).to_owned();
    }
    match lang {
        Lang::ZhTw => format!("解封 {clip_count} 個隱藏動作（{byte_count} bytes）"),
        Lang::ZhCn => format!("解封 {clip_count} 个隐藏动作（{byte_count} 字节）"),
        Lang::En => {
            let clip_w = if clip_count == 1 { "clip" } else { "clips" };
            let byte_w = if byte_count == 1 { "byte" } else { "bytes" };
            format!("Unlock {clip_count} hidden {clip_w} ({byte_count} {byte_w})")
        }
        Lang::Ko => format!("숨김 동작 {clip_count}개 해금 ({byte_count} bytes)"),
        Lang::Ja => format!("隠し動作 {clip_count}件を解除（{byte_count} bytes）"),
    }
}

/// Formats one schema row (`threshold` and/or `RPD` change) inside the Deploy Confirm modal.
pub fn schema_change_summary(
    lang: Lang,
    tier_code: &'static str,
    vanilla_th: f64,
    tuned_th: f64,
    vanilla_rpd: f64,
    tuned_rpd: f64,
    changed: bool,
) -> String {
    if !changed {
        return text(AnimText::UnchangedRow, lang).to_owned();
    }
    let mut parts = Vec::new();
    if (vanilla_th - tuned_th).abs() > 1e-6 {
        let lbl = match lang {
            Lang::ZhTw => format!("{tier_code} 門檻 {vanilla_th:.1} -> {tuned_th:.1}"),
            Lang::ZhCn => format!("{tier_code} 阈值 {vanilla_th:.1} -> {tuned_th:.1}"),
            Lang::En => format!("{tier_code} threshold {vanilla_th:.1} -> {tuned_th:.1}"),
            Lang::Ko => format!("{tier_code} 임계값 {vanilla_th:.1} -> {tuned_th:.1}"),
            Lang::Ja => format!("{tier_code} 閾値 {vanilla_th:.1} -> {tuned_th:.1}"),
        };
        parts.push(lbl);
    }
    if (vanilla_rpd - tuned_rpd).abs() > 1e-6 {
        parts.push(format!("RPD {vanilla_rpd:.2} -> {tuned_rpd:.2}"));
    }
    if parts.is_empty() {
        match lang {
            Lang::ZhTw => "自訂特徵權重".to_owned(),
            Lang::ZhCn => "自定义特征权重".to_owned(),
            Lang::En => "Custom feature weights".to_owned(),
            Lang::Ko => "사용자 지정 가중치".to_owned(),
            Lang::Ja => "カスタム特徴重み".to_owned(),
        }
    } else {
        parts.join(" · ")
    }
}

/// Formats a post-deploy toast addendum when opt-in `sianim` patches were applied.
pub fn apply_sianim_toast_note(lang: Lang, clip_count: usize, schema_count: usize, backup_created: bool) -> String {
    let bak = match (backup_created, lang) {
        (true, Lang::ZhTw) => "，已首次建立原版備份",
        (true, Lang::ZhCn) => "，已首次创建原版备份",
        (true, Lang::En) => ", first-time vanilla backup created",
        (true, Lang::Ko) => ", 원본 백업 최초 생성됨",
        (true, Lang::Ja) => "、標準バックアップを初回作成",
        (false, _) => "",
    };
    match lang {
        Lang::ZhTw => format!("動作檔補丁已套用：{clip_count} 隱藏動作、{schema_count} 權重檔{bak}"),
        Lang::ZhCn => format!("动作文件补丁已应用：{clip_count} 个隐藏动作、{schema_count} 份权重文件{bak}"),
        Lang::En => {
            let clip_w = if clip_count == 1 { "clip" } else { "clips" };
            let schema_w = if schema_count == 1 { "schema" } else { "schemas" };
            format!("Applied sianim patches: {clip_count} hidden {clip_w}, {schema_count} {schema_w}{bak}")
        }
        Lang::Ko => format!("동작 파일 패치 적용됨: 숨김 동작 {clip_count}개, 스키마 {schema_count}개{bak}"),
        Lang::Ja => format!("動作パッチ適用済：隠し動作 {clip_count}件・スキーマ {schema_count}件{bak}"),
    }
}

/// Formats an integer with ASCII thousands commas (`9812` -> `"9,812"`).
pub fn fmt_thousands(n: usize) -> String {
    let digits = n.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::star_text_fields::tests::has_cjk_or_fullwidth;
    use fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED;

    #[test]
    fn anim_text_covers_five_languages_cleanly() {
        for (idx, &key) in ALL.iter().enumerate() {
            assert_eq!(idx, key as usize);
            for lang in Lang::ALL {
                let s = text(key, lang);
                assert!(!s.trim().is_empty(), "{key:?} empty in {lang:?}");
                for banned in ["plan_a", "plan_b", "Plan A", "Plan B"] {
                    assert!(!s.contains(banned), "{banned} in {key:?} {lang:?}: {s}");
                }
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk_or_fullwidth(s), "{lang:?} CJK leak in {key:?}: {s}");
                }
                if lang == Lang::ZhTw {
                    for bad in ZH_TW_FORBIDDEN_SIMPLIFIED {
                        assert!(!s.contains(bad), "simplified {bad} in ZhTw {key:?}: {s}");
                    }
                }
                if lang == Lang::ZhCn {
                    assert!(!s.contains('「') && !s.contains('」'), "TW quote in ZhCn {key:?}: {s}");
                }
                if lang == Lang::Ja {
                    assert!(!s.contains("フォルダー"), "Ja folder spelling {key:?}: {s}");
                }
            }
        }
        for lang in Lang::ALL {
            assert!(!pack_patch_summary(lang, 3, 5).is_empty());
            assert!(!schema_change_summary(lang, "RARE", 150.0, 500.0, 9.81, 2.0, true).is_empty());
            assert!(!apply_sianim_toast_note(lang, 2, 1, true).is_empty());
        }
        assert_eq!(pack_patch_summary(Lang::En, 1, 1), "Unlock 1 hidden clip (1 byte)");
        assert_eq!(apply_sianim_toast_note(Lang::En, 1, 1, true), "Applied sianim patches: 1 hidden clip, 1 schema, first-time vanilla backup created");
        assert_eq!(fmt_thousands(0), "0");
        assert_eq!(fmt_thousands(9812), "9,812");
        assert_eq!(fmt_thousands(1_234_567), "1,234,567");
    }
}
