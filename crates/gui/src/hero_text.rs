#[path = "hero_text_more.rs"]
mod more;

use fm27_tuner_core::{
    HeroArchetype, HeroMode, HeroPresetKind, HeroSaltLockMode, Lang,
    vocab::{self, ClutchTrigger, GameTerm, Mechanic, PlayerTrait},
};

macro_rules! hero_text_keys {
    ($($key:ident,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum HeroText { $($key,)+ }
        pub const ALL: &[HeroText] = &[$(HeroText::$key,)+];
    };
}

hero_text_keys! {
    Title,
    Sub,
    ObserveNote,
    FileReadAt,
    Reload,
    NotePlaceholder,
    Add,
    UidInvalid,
    UidDuplicate,
    NoteLimit,
    Presets,
    SteadyDescription,
    ShowmanDescription,
    OverloadDescription,
    Customize,
    Tune,
    Remove,
    RemoveConfirm,
    Empty,
    NeedFolder,
    NeedPlugin,
    Pending,
    Created,
    Added,
    KeptExisting,
    Untouched,
    BusyTitle,
    InvalidWriteTitle,
    ChangedTitle,
    ConflictTitle,
    TryAgain,
    Discard,
    Close,
    Cancel,
    ChangedContext,
    ConflictReloaded,
    InvalidTitle,
    InvalidLead,
    InvalidFirst,
    InvalidMore,
    InvalidRunning,
    InvalidStart,
    InvalidUnknown,
    Removed,
    Readd,
    LosesOverrides,
    LosesUnsavedTuning,
    ReservedRemoval,
    NoteTruncated,
    NotInUndo,
    DiscardFolder,
    RemovedUnnamed,
    InvalidLine,
    LockExplain,
    ZoneExplain,
    SavedReadError,
    SavedInvalid,
    NotUtf8,
    LoneCr,
    PresetBusy,
    PresetFolder,
    ReaddAtEnd,
    ReservedNoOverrides,
    TraitPack,
    ApplyKeeper,
    FlairBand,
    DribFloor,
    TouchFloor,
    Inherit,
    Custom,
    Samba,
    Street,
    Acrobat,
    FromPack,
    PackReplaced,
    OnBall,
    TuneInvalid,
    TuneRange,
    TuneInvalidBand,
    FieldSeparator,
    TuneSkipped,
    TuneRefreshed,
    FolderBusy,
    SaveOverrides,
    BackToPreset,
    SaveNote,
    StyleHint,
    CarryHint,
    ApplyKeeperHint,
    BaseFlairFloorHint,
    FlairBandHint,
    DribFloorHint,
    TouchFloorHint,
    RareBoostHint,
    RareRateHint,
    ClutchBoostHint,
    PlayerTraitsHint,
    DiscardTuneTitle,
    DrawerSub,
    UnsavedCount,
    BusyContext,
    ConflictContext,
    MatchChangeNote,
    NoteHeader,
    RailOnNote,
    RailInvalid,
    Reveal,
    InvalidHookHead,
    InvalidZipHead,
    InvalidZip,
    ChipInvalid,
}

const TABLE: [[&str; 5]; HeroText::SaveOverrides as usize] = [
    ["英雄模式", "英雄模式", "Hero Mode", "히어로 모드", "ヒーローモード"],
    [
        "開啟後，名單球員在比賽中套用指定預設組。",
        "开启后，名单中的球员在比赛中应用指定预设组。",
        "When on, listed players get their chosen preset in matches.",
        "켜면 명단에 있는 선수에게 경기 중 선택한 프리셋이 적용됩니다.",
        "オンにすると、試合中に名簿の選手に指定したプリセットが適用されます。",
    ],
    [
        "{mode}：只記錄名單球員是否被偵測到，不改動任何數值。",
        "{mode}：只记录是否检测到名单中的球员，不改动任何数值。",
        "{mode}: logs whether listed players are detected without changing any match values.",
        "{mode}: 명단에 있는 선수가 감지되는지만 기록하고 경기 수치는 변경하지 않습니다.",
        "{mode}：名簿の選手を検出したかどうかだけを記録し、試合中の数値は変更しません。",
    ],
    ["heroes.cfg · {time} 讀取", "heroes.cfg · {time} 读取", "heroes.cfg · read {time}", "heroes.cfg · {time}에 읽음", "heroes.cfg · {time} 読み込み"],
    ["重新讀取", "重新读取", "Reload", "다시 불러오기", "再読み込み"],
    ["備註，例如姓名或位置", "备注，例如姓名或位置", "Note, e.g. name or position", "메모 (예: 이름 또는 포지션)", "メモ（名前やポジションなど）"],
    ["加入", "添加", "Add", "추가", "追加"],
    [
        "{player} 只能是 1–4294967294 的整數",
        "{player} 只能是 1–4294967294 的整数",
        "{player} must be a whole number from 1 to 4294967294",
        "{player}는 1~4294967294 사이의 정수여야 합니다",
        "{player}には1～4294967294の整数を入力してください",
    ],
    ["已在名單中", "已在名单中", "Already on the list", "이미 명단에 있음", "すでに名簿に登録されています"],
    ["備註最多 {max} 字。", "备注最多 {max} 个字符。", "Notes are limited to {max} characters.", "메모는 최대 {max}자입니다.", "メモは{max}文字までです。"],
    ["預設組", "预设组", "Presets", "프리셋", "プリセット"],
    [
        "{flair} 64–80，不加{traits}與{boost}",
        "{flair} 64–80，不添加{traits}和{boost}",
        "{flair} 64–80, no {traits} or {boost}",
        "{flair} 64–80, {traits} 및 {boost} 없음",
        "{flair} 64～80、{traits}と{boost}なし",
    ],
    [
        "{flair} 85–100，給予「{trait}」（預設）",
        "{flair} 85–100，赋予“{trait}”（默认）",
        "{flair} 85–100, grants {trait} (default)",
        "{flair} 85–100, '{trait}' 부여 (기본값)",
        "{flair} 85～100、「{trait}」を付与（既定）",
    ],
    [
        "{flair} 95–105，{rate} 75%，{clutch}",
        "{flair} 95–105，{rate} 75%，{clutch}",
        "{flair} 95–105, {rate} 75%, {clutch}",
        "{flair} 95–105, {rate} 75%, {clutch}",
        "{flair} 95～105、{rate} 75%、{clutch}",
    ],
    ["微調", "微调", "Customize", "세부 조정", "カスタマイズ"],
    ["微調", "微调", "Tune", "조정", "調整"],
    ["移除", "移除", "Remove", "삭제", "削除"],
    ["再按一次確認移除", "再按一次确认移除", "Confirm remove", "다시 눌러 삭제 확인", "もう一度押して削除"],
    [
        "遊戲資料夾還沒有 heroes.cfg。加入第一位球員時會建立，模式為{mode}。",
        "游戏文件夹里还没有 heroes.cfg。添加第一位球员时会创建，模式为{mode}。",
        "The game folder has no heroes.cfg yet. Adding the first player creates it in {mode} mode.",
        "게임 폴더에 heroes.cfg가 없습니다. 첫 선수를 추가하면 '{mode}' 모드로 생성됩니다.",
        "ゲームフォルダに heroes.cfg がありません。最初の選手を追加すると、モード「{mode}」で作成されます。",
    ],
    [
        "先在「{apply}」對話框選好遊戲資料夾",
        "先在“{apply}”对话框选择游戏文件夹",
        "Choose the game folder in the {apply} dialog first",
        "먼저 '{apply}' 대화 상자에서 게임 폴더를 선택하세요",
        "先に「{apply}」ダイアログでゲームフォルダを選択してください",
    ],
    [
        "找不到外掛資料夾。請先「{apply}」，再重新讀取。",
        "找不到插件文件夹。请先“{apply}”，再重新读取。",
        "Plugin folder missing. Run {apply} first, then reload.",
        "플러그인 폴더가 없습니다. 먼저 '{apply}'을 실행한 다음 다시 불러오세요.",
        "プラグインフォルダがありません。先に「{apply}」を実行してから再読み込みしてください。",
    ],
    ["待重新讀取", "待重新读取", "Reload required", "다시 불러오기 필요", "再読み込みが必要です"],
    [
        "已建立 heroes.cfg（模式：{mode}）",
        "已创建 heroes.cfg（模式：{mode}）",
        "Created heroes.cfg (mode: {mode})",
        "heroes.cfg 생성 완료 (모드: {mode})",
        "heroes.cfg を作成しました（モード：{mode}）",
    ],
    [
        "已加入{player} {uid}（{preset}）。",
        "已添加{player} {uid}（{preset}）。",
        "Added {player} {uid} ({preset}).",
        "{player} {uid} 추가 완료 ({preset}).",
        "{player} {uid}（{preset}）を追加しました。",
    ],
    [
        "已儲存（未覆蓋舊備份）。heroes.cfg.bak 已存在且內容不同，原檔的手寫註解沒有另存。",
        "已保存（未覆盖旧备份）。heroes.cfg.bak 已存在且内容不同，原文件中的手写注释没有另存。",
        "Saved (old backup kept). heroes.cfg.bak already exists with different content, so the handwritten comments in the old file were not saved separately.",
        "저장했습니다(기존 백업 유지). 내용이 다른 heroes.cfg.bak 파일이 이미 있어 기존 파일에 직접 작성한 주석은 따로 저장하지 않았습니다.",
        "保存しました（既存のバックアップを維持）。内容の異なる heroes.cfg.bak があるため、元のファイルにあった手書きコメントは別途保存されませんでした。",
    ],
    ["heroes.cfg 完全維持原樣，未做任何改動。", "heroes.cfg 完全保持原样，未做任何改动。", "heroes.cfg was not changed at all.", "heroes.cfg는 변경되지 않았습니다.", "heroes.cfg は変更していません。"],
    ["heroes.cfg 正在被使用", "heroes.cfg 正在使用中", "heroes.cfg is in use", "heroes.cfg 사용 중", "heroes.cfg は使用中です"],
    [
        "heroes.cfg 格式有誤，沒有寫入",
        "heroes.cfg 格式有误，没有写入",
        "Invalid heroes.cfg format; nothing was written",
        "heroes.cfg 형식 오류로 저장하지 않았습니다",
        "heroes.cfg の形式に誤りがあるため書き込みませんでした",
    ],
    ["寫入期間檔案被改動", "写入期间文件被改动", "The file changed during the write", "저장 중 파일이 변경되었습니다", "書き込み中にファイルが変更されました"],
    ["heroes.cfg 在讀取後被改過", "heroes.cfg 在读取后已被修改", "heroes.cfg changed after it was read", "읽은 후 heroes.cfg가 변경되었습니다", "読み込み後に heroes.cfg が変更されました"],
    ["再試一次", "再试一次", "Try again", "다시 시도", "再試行"],
    ["放棄我的變更", "放弃我的更改", "Discard my changes", "내 변경 사항 버리기", "自分の変更を破棄"],
    ["關閉", "关闭", "Close", "닫기", "閉じる"],
    ["取消", "取消", "Cancel", "취소", "キャンセル"],
    [
        "這次的變更：{change}，沒有寫入。先重新讀取，看過檔案現在的內容；名單更新後，需要的話再操作一次。桌面版不會自動重試。",
        "这次的更改：{change}，没有写入。请先重新读取并查看当前内容，名单更新后按需再次操作。桌面版不会自动重试。",
        "Your change ({change}) was not written. Reload to see the current file, then repeat the action if you still want it. The desktop app never retries automatically.",
        "변경 사항({change})을 저장하지 않았습니다. 파일을 다시 불러와 현재 내용을 확인한 후 필요하면 다시 작업하세요. 데스크톱 앱은 자동으로 재시도하지 않습니다.",
        "変更（{change}）は書き込まれませんでした。再読み込みして現在の内容を確認し、必要ならもう一度操作してください。デスクトップ版は自動で再試行しません。",
    ],
    [
        "檔案已被其他程式修改，已重新讀取，請再操作一次",
        "文件已被其他程序修改，已重新读取，请再操作一次",
        "Another program changed the file. It has been reloaded. Repeat the action.",
        "다른 프로그램에서 파일을 변경하여 다시 불러왔습니다. 작업을 다시 하세요.",
        "別のプログラムがファイルを変更したため再読み込みしました。もう一度操作してください。",
    ],
    [
        "heroes.cfg 格式有誤，無法顯示名單",
        "heroes.cfg 格式有误，无法显示名单",
        "Invalid heroes.cfg format; the list cannot be shown",
        "heroes.cfg 형식 오류로 명단을 표시할 수 없습니다",
        "heroes.cfg の形式に誤りがあるため名簿を表示できません",
    ],
    [
        "檔案可以開啟，但格式有誤，無法顯示或修改名單。桌面版不會自動修正或覆蓋它。",
        "文件可以打开，但格式有误，无法显示或修改名单。桌面版不会自动修正或覆盖它。",
        "The file can be opened but its format is wrong, so there is no list to show or change. The desktop app never fixes or overwrites it.",
        "파일은 열 수 있지만 형식 오류로 명단을 보거나 편집할 수 없습니다. 데스크톱 앱은 파일을 자동으로 수정하거나 덮어쓰지 않습니다.",
        "ファイルは開けますが形式に誤りがあるため、名簿を表示・編集できません。デスクトップ版は自動修正や上書きを行いません。",
    ],
    ["第一個錯誤", "第一个错误", "First error", "첫 번째 오류", "最初のエラー"],
    [
        "另有 {n} 個錯誤，修正後重新讀取即可看到。",
        "另有 {n} 个错误，修正后重新读取即可看到。",
        "More errors ({n}). Reload after fixing the file to see them.",
        "오류가 {n}개 더 있습니다. 파일을 수정하고 다시 불러와 확인하세요.",
        "ほかに{n}件のエラーがあります。修正後に再読み込みして確認してください。",
    ],
    [
        "遊戲已在執行、而且之前讀到有效名單：{plugin}繼續沿用上一版名單，這份錯誤檔被略過。",
        "游戏正在运行且之前读到有效名单：{plugin}继续沿用上一版名单，跳过这份错误文件。",
        "If the game is running and previously loaded a valid list, the {plugin} keeps using that list and skips this file.",
        "게임이 실행 중이고 이전에 유효한 명단을 읽었다면 {plugin}은 해당 명단을 계속 사용하고 이 파일을 건너뜁니다.",
        "ゲームが起動中で以前に有効な名簿を読み込んでいた場合、{plugin}はその名簿を使い続け、このファイルを読み飛ばします。",
    ],
    [
        "遊戲啟動時讀到的就是這份錯誤檔：{title}停用，levers.cfg 不受影響。",
        "若游戏启动时读到的就是这份错误文件：{title}停用，levers.cfg 不受影响。",
        "If the game read this invalid file at startup, {title} stays off. levers.cfg is not affected.",
        "게임 시작 시 이 파일을 읽었다면 {title}는 꺼지고 levers.cfg는 영향을 받지 않습니다.",
        "ゲーム起動時にこのファイルを読み込んだ場合、{title}はオフになり、levers.cfg には影響しません。",
    ],
    [
        "桌面版無法確認{plugin}目前處於哪一種狀態，只能從遊戲日誌確認。",
        "桌面版无法确认{plugin}当前处于哪种状态，只能从游戏日志确认。",
        "The desktop app cannot tell which state the {plugin} is in; the game log shows it.",
        "데스크톱 앱에서는 {plugin} 상태를 확인할 수 없습니다. 게임 로그에서 확인하세요.",
        "デスクトップ版では{plugin}の状態を確認できません。ゲームログで確認してください。",
    ],
    [
        "已移除 {name}（{player} {uid}）。",
        "已移除 {name}（{player} {uid}）。",
        "Removed {name} ({player} {uid}).",
        "{name} 삭제 완료 ({player} {uid}).",
        "{name}（{player} {uid}）を削除しました。",
    ],
    ["重新加入", "重新添加", "Re-add", "다시 추가", "再追加"],
    [
        "重新加入會以相同預設組與備註排到名單最後；{n} 項自訂設定不會還原。",
        "重新添加时会保留原预设组和备注，排在名单末尾；{n} 项自定义设置不会恢复。",
        "Re-add puts the player back at the end of the list with the same preset and note; custom settings ({n}) will not be restored.",
        "다시 추가하면 같은 프리셋과 메모로 명단 맨 끝에 배치됩니다. 사용자 지정 항목 {n}개는 복원되지 않습니다.",
        "再追加すると同じプリセットとメモで名簿の末尾に入ります。カスタム設定{n}件は復元されません。",
    ],
    [
        "移除後還會捨棄 {n} 項未儲存的微調。",
        "移除后还会丢弃 {n} 项未保存的微调。",
        "Removing this player will also discard unsaved tuning changes ({n}).",
        "삭제하면 저장하지 않은 조정 사항 {n}개도 사라집니다.",
        "削除すると、未保存の調整{n}件も破棄されます。",
    ],
    [
        "這是保留 ID，移除後無法重新加入。{n} 項自訂設定會遺失。",
        "这是保留 ID，移除后无法重新添加。{n} 项自定义设置会丢失。",
        "This reserved ID cannot be re-added. Removing it discards custom settings ({n}).",
        "예약된 ID는 삭제 후 다시 추가할 수 없습니다. 사용자 지정 항목 {n}개가 사라집니다.",
        "予約済みのIDは削除後に再追加できません。カスタム設定{n}件が失われます。",
    ],
    [
        "重新加入時，備註會截短至 {max} 字。",
        "重新添加时，备注将截短至 {max} 个字符。",
        "Re-adding shortens the note to {max} characters.",
        "다시 추가하면 메모가 {max}자로 잘립니다.",
        "再追加するとメモは{max}文字に切り詰められます。",
    ],
    [
        "英雄名單的修改直接寫進遊戲資料夾，不在復原（Ctrl+Z）裡。",
        "英雄名单的修改直接写入游戏文件夹，不能撤销（Ctrl+Z）。",
        "Hero list edits go straight to the game folder and are not part of Undo (Ctrl+Z).",
        "히어로 명단 변경은 게임 폴더에 바로 저장되어 실행 취소(Ctrl+Z)로 되돌릴 수 없습니다.",
        "ヒーロー名簿の変更はゲームフォルダに直接保存され、元に戻す操作（Ctrl+Z）の対象外です。",
    ],
    [
        "放棄未完成的名單操作並切換遊戲資料夾？",
        "放弃未完成的名单操作并切换游戏文件夹？",
        "Discard pending list edits and switch game folders?",
        "진행 중인 명단 편집을 취소하고 게임 폴더를 변경할까요?",
        "編集中の名簿の変更を破棄してゲームフォルダを切り替えますか？",
    ],
    ["已移除{player} {uid}。", "已移除{player} {uid}。", "Removed {player} {uid}.", "{player} {uid} 삭제 완료.", "{player} {uid} を削除しました。"],
    ["第 {line} 行：{message}", "第 {line} 行：{message}", "Line {line}: {message}", "{line}번째 줄: {message}", "{line}行目：{message}"],
    [
        "{boost}：持球時將「華麗花式升級為稀有花式」的目標機率拉高至 {r}%（原版上限 33%）。",
        "{boost}：持球时将“华丽花式升级为稀有花式”的目标概率提高至 {r}%（原版上限 33%）。",
        "{boost}: on the ball, the target chance for a flair move to upgrade to a rare skill rises to {r}% (vanilla cap 33%).",
        "{boost}: 공을 소유하면 현란한 개인기가 희귀 기술로 승격될 목표 확률이 {r}%로 올라갑니다 (기본 상한 33%).",
        "{boost}：ボール保持時にトリックプレイがレア技に昇格する目標確率が{r}%になります（通常上限33%）。",
    ],
    [
        "{clutch}：符合「{trailing}」、「{late}」或「{crowd}」時，{flair}區間 +5（上限 105）。開啟{boost}時，{rate}升至 {rz}%。",
        "{clutch}：符合“{trailing}”、“{late}”或“{crowd}”时，{flair}区间 +5（上限 105）。开启{boost}时，{rate}升至 {rz}%。",
        "{clutch} raises the {flair} band by 5 (max 105) when {trailing}, {late}, or {crowd} triggers. With {boost} on, {rate} rises to {rz}%.",
        "{clutch}: {trailing}, {late} 또는 {crowd} 상황에서 {flair} 구간이 5 증가합니다 (최대 105). {boost} 사용 시 {rate}은 {rz}%가 됩니다.",
        "{clutch}：「{trailing}」「{late}」「{crowd}」のいずれかで{flair}の範囲が5上がります（上限105）。{boost}がオンの場合、{rate}は{rz}%になります。",
    ],
    [
        "已寫入 heroes.cfg，但重新讀取失敗",
        "已写入 heroes.cfg，但重新读取失败",
        "Saved heroes.cfg, but reloading failed",
        "heroes.cfg를 저장했지만 다시 불러오지 못했습니다",
        "heroes.cfg に書き込みましたが、再読み込みに失敗しました",
    ],
    [
        "已寫入 heroes.cfg，但重新讀取時內容無效。",
        "已写入 heroes.cfg，但重新读取时内容无效。",
        "Saved heroes.cfg, but its contents were invalid on reload.",
        "heroes.cfg를 저장했지만 다시 불러온 내용이 올바르지 않습니다.",
        "heroes.cfg に書き込みましたが、再読み込み時に内容が無効でした。",
    ],
    ["請以 UTF-8 儲存。", "请以 UTF-8 保存。", "Save the file as UTF-8.", "UTF-8로 저장하세요.", "UTF-8 で保存してください。"],
    ["請將單獨的 CR 改為 CRLF 或 LF。", "请将单独的 CR 改为 CRLF 或 LF。", "Replace lone CR characters with CRLF or LF.", "단독 CR을 CRLF 또는 LF로 바꾸세요.", "単独の CR を CRLF または LF に変更してください。"],
    [
        "名單正在讀寫中，請稍後再確認預設組。",
        "名单正在读写中，请稍后再确认预设组。",
        "The list is busy. Confirm the preset when it finishes.",
        "명단을 읽거나 쓰는 중입니다. 완료 후 프리셋을 확정하세요.",
        "名簿の読み書きが終わってからプリセットを確定してください。",
    ],
    [
        "請先確認或取消切換遊戲資料夾，再確認預設組。",
        "请先确认或取消切换游戏文件夹，再确认预设组。",
        "Confirm or cancel the game folder change before choosing a preset.",
        "먼저 게임 폴더 변경을 확인하거나 취소한 후 프리셋을 확정하세요.",
        "ゲームフォルダの変更を確定またはキャンセルしてから、プリセットを確定してください。",
    ],
    [
        "重新加入會以相同預設組與備註排到名單最後。",
        "重新添加时会保留原预设组和备注，排在名单末尾。",
        "Re-add puts the player back at the end of the list with the same preset and note.",
        "다시 추가하면 같은 프리셋과 메모로 명단 맨 끝에 배치됩니다.",
        "再追加すると同じプリセットとメモで名簿の末尾に入ります。",
    ],
    [
        "這是保留 ID，移除後無法重新加入。",
        "这是保留 ID，移除后无法重新添加。",
        "This reserved ID cannot be re-added.",
        "예약된 ID는 삭제 후 다시 추가할 수 없습니다.",
        "予約済みのIDは削除後に再追加できません。",
    ],
    ["習慣組合", "习惯组合", "Trait Pack", "특성 묶음", "特性パック"],
    ["套用於門將", "应用于门将", "Apply to GK", "골키퍼 적용", "GKにも適用"],
    ["才華臨場區間", "才华临场区间", "Live Flair Band", "경기 중 천재성 구간", "試合中直観力の範囲"],
    ["盤帶臨場下限", "盘带临场下限", "Live Dribbling Floor", "경기 중 드리블 하한", "試合中ドリブル下限"],
    ["停球臨場下限", "停球临场下限", "Live First Touch Floor", "경기 중 퍼스트 터치 하한", "試合中ファーストタッチ下限"],
    ["跟隨預設", "跟随预设", "Preset", "프리셋", "プリセット"],
    ["已自訂", "已自定义", "Custom", "사용자 지정", "カスタム"],
    ["桑巴", "桑巴", "Samba", "삼바", "サンバ"],
    ["街頭", "街头", "Street", "스트리트", "ストリート"],
    ["特技", "特技", "Acrobat", "아크로뱃", "アクロバット"],
    ["跟隨組合（{style}）", "跟随组合（{style}）", "From pack ({style})", "특성 묶음 사용 ({style})", "特性パック（{style}）"],
    ["已被自訂球員習慣取代", "已被自定义球员习惯取代", "Replaced by custom player traits", "사용자 지정 선수 특성으로 대체됨", "カスタム設定の「選手の特徴」で置き換え済み"],
    ["持球啟用", "持球启用", "On Ball", "볼 소유 시", "保持時オン"],
    [
        "「{field}」的設定無效，請修改後再儲存。",
        "“{field}”的设置无效，请修改后再保存。",
        "The setting for {field} is invalid. Correct it before saving.",
        "{field} 설정이 올바르지 않습니다. 수정한 후 저장하세요.",
        "「{field}」の設定が無効です。修正してから保存してください。",
    ],
    [
        "「{field}」須介於 0 與 {max} 之間。",
        "“{field}”须在 0 到 {max} 之间。",
        "Set {field} to a value from 0 to {max}.",
        "{field} 값을 0에서 {max} 사이로 설정하세요.",
        "「{field}」は0～{max}の範囲で設定してください。",
    ],
    [
        "「{field}」的兩端都須在 0–{max} 之間，且下限不可高於上限。",
        "“{field}”的两端都须在 0–{max} 之间，且下限不能高于上限。",
        "Both values for {field} must be within 0–{max}, and the minimum cannot exceed the maximum.",
        "{field}의 두 값 모두 0~{max} 사이여야 하며 하한은 상한을 넘을 수 없습니다.",
        "「{field}」は上下限ともに0～{max}の範囲内で、下限が上限を超えないようにしてください。",
    ],
    ["、", "、", ", ", ", ", "、"],
    [
        "{player} {uid} 已不在名單中，已略過「{fields}」的變更。",
        "{player} {uid} 已不在名单中，已跳过“{fields}”的更改。",
        "{player} {uid} is no longer on the list. Changes skipped for {fields}.",
        "해당 선수({player} {uid})가 명단에 없어 다음 변경 사항을 건너뛰었습니다: {fields}",
        "{player} {uid} は名簿にないため、次の変更を適用しませんでした：{fields}",
    ],
    [
        "名單操作已寫入。抽屜已重新讀取檔案，並將 {n} 項未儲存的變更套用至新內容。",
        "名单操作已写入。抽屉已重新读取文件，并将 {n} 项未保存的更改应用到新内容。",
        "List saved. The drawer reloaded the file. Unsaved changes reapplied ({n}).",
        "명단을 저장했습니다. 파일을 다시 불러와 저장하지 않은 변경 사항 {n}개를 다시 적용했습니다.",
        "名簿を保存しました。ファイルを再読み込みし、未保存の変更{n}件を再適用しました。",
    ],
    [
        "名單正在讀寫中，請稍後再切換遊戲資料夾。",
        "名单正在读写中，请稍后再切换游戏文件夹。",
        "The list is busy. Switch game folders after it finishes.",
        "명단을 읽거나 쓰는 중입니다. 완료 후 게임 폴더를 변경하세요.",
        "名簿の読み書きが終わってからゲームフォルダを切り替えてください。",
    ],
];

pub fn text(key: HeroText, lang: Lang) -> &'static str {
    let index = key as usize;
    let row = if index < TABLE.len() {
        &TABLE[index]
    } else {
        &more::TABLE[index - TABLE.len()]
    };
    row[lang as usize]
}

pub fn pack_name(style: HeroArchetype, lang: Lang) -> &'static str {
    let key = match style {
        HeroArchetype::Default => HeroText::Inherit,
        HeroArchetype::Samba => HeroText::Samba,
        HeroArchetype::Street => HeroText::Street,
        HeroArchetype::Acrobat => HeroText::Acrobat,
    };
    text(key, lang)
}

pub fn rare_boost_name(mode: HeroSaltLockMode, lang: Lang) -> &'static str {
    match mode {
        HeroSaltLockMode::Off => vocab::hero_mode_name(HeroMode::Off, lang),
        HeroSaltLockMode::OnBallMod3 => text(HeroText::OnBall, lang),
    }
}

pub fn fill(key: HeroText, lang: Lang, args: &[(&str, &str)]) -> String {
    let mut parts = text(key, lang).split('{');
    let mut result = parts.next().unwrap().to_owned();
    for part in parts {
        let (name, suffix) = part.split_once('}').expect("closed placeholder");
        let value = match name {
            "player" => vocab::player_id_label(lang),
            "plugin" => vocab::engine_plugin_name(lang),
            "title" => text(HeroText::Title, lang),
            "star" => vocab::star_flair_feature_name(lang),
            "on" => vocab::hero_mode_name(HeroMode::On, lang),
            "inherit" => text(HeroText::Inherit, lang),
            "pack" => text(HeroText::TraitPack, lang),
            "on_ball" => text(HeroText::OnBall, lang),
            "carry" => vocab::player_trait_name(PlayerTrait::RunsWithBallOften, lang),
            "flair_attr" => vocab::game_term(GameTerm::Flair, lang),
            "touch" => vocab::game_term(GameTerm::FirstTouch, lang),
            "traits_lower" => &vocab::game_term(GameTerm::PlayerTraits, lang).to_ascii_lowercase(),
            "traits" => vocab::game_term(GameTerm::PlayerTraits, lang),
            "trait" => vocab::player_trait_name(PlayerTrait::TriesTricks, lang),
            "flair" => vocab::mechanic_name(Mechanic::LiveFlair, lang),
            "boost" => vocab::mechanic_name(Mechanic::RareBoost, lang),
            "rate" => vocab::mechanic_name(Mechanic::RareRate, lang),
            "clutch" => vocab::mechanic_name(Mechanic::ClutchBoost, lang),
            "trailing" => vocab::clutch_trigger_name(ClutchTrigger::Trailing, lang),
            "late" => vocab::clutch_trigger_name(ClutchTrigger::Clutch75, lang),
            "crowd" => vocab::clutch_trigger_name(ClutchTrigger::Crowd, lang),
            _ => args
                .iter()
                .find(|(k, _)| *k == name)
                .expect("missing template argument")
                .1,
        };
        result.push_str(value);
        result.push_str(suffix);
    }
    result
}

pub fn preset_description(preset: HeroPresetKind, lang: Lang) -> String {
    let key = match preset {
        HeroPresetKind::Steady => HeroText::SteadyDescription,
        HeroPresetKind::Showman => HeroText::ShowmanDescription,
        HeroPresetKind::Overload => HeroText::OverloadDescription,
    };
    fill(key, lang, &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::star_text_fields::tests::assert_localized;
    use fm27_tuner_core::{HeroFileError, Lang};

    #[test]
    fn every_hero_template_in_five_languages() {
        for (index, key) in ALL.iter().copied().enumerate() {
            assert_eq!(key as usize, index);
            assert_localized(|lang| text(key, lang));
        }
        assert_eq!(ALL.last(), Some(&HeroText::ChipInvalid));
        assert_eq!(
            fill(HeroText::Removed, Lang::En, &[("uid", "42"), ("name", "{uid}")]),
            "Removed {uid} (Player ID 42)."
        );
    }

    #[test]
    fn changed_during_write_asks_to_reload_first_in_five_languages() {
        for (lang, instruction) in Lang::ALL.into_iter().zip([
            "請重新讀取後再操作一次。",
            "请重新读取后再操作一次。",
            "Reload the file before repeating the action.",
            "파일을 다시 불러온 후 작업을 다시 하세요.",
            "ファイルを再読み込みしてから、もう一度操作してください。",
        ]) {
            let message = HeroFileError::ChangedDuringWrite.message(lang);
            assert!(message.ends_with(instruction), "{message}");
        }
        let reloaded = text(HeroText::ConflictReloaded, Lang::Ko);
        assert!(reloaded.ends_with("다시 불러왔습니다. 작업을 다시 하세요."), "{reloaded}");
    }

    #[test]
    fn five_language_messages_use_shared_product_vocabulary() {
        for lang in Lang::ALL {
            for key in [HeroText::UidInvalid, HeroText::Added, HeroText::Removed, HeroText::RemovedUnnamed] {
                let args = [("uid", "7"), ("name", "Ada"), ("preset", "A")];
                assert!(fill(key, lang, &args).contains(vocab::player_id_label(lang)), "{key:?} {lang:?}");
            }
            assert!(fill(HeroText::InvalidStart, lang, &[]).contains(text(HeroText::Title, lang)));
            for key in [HeroText::InvalidRunning, HeroText::InvalidUnknown] {
                assert!(fill(key, lang, &[]).contains(vocab::engine_plugin_name(lang)));
            }
            assert!(
                preset_description(HeroPresetKind::Steady, lang)
                    .contains(vocab::game_term(GameTerm::PlayerTraits, lang))
            );
            let zone = fill(HeroText::ZoneExplain, lang, &[("rz", "75")]);
            for mechanic in [Mechanic::LiveFlair, Mechanic::RareRate, Mechanic::RareBoost, Mechanic::ClutchBoost] {
                assert!(zone.contains(vocab::mechanic_name(mechanic, lang)));
            }
            for trigger in ClutchTrigger::ALL {
                assert!(zone.contains(vocab::clutch_trigger_name(trigger, lang)));
            }
        }
    }
}

#[cfg(test)]
#[path = "hero_text_tests.rs"]
mod hero_text_tests;
