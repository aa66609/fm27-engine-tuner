//! Localized recommendations, install status and outcomes for the animation prompt.

use fm27_tuner_core::Lang;

macro_rules! prompt_strings {
    ($($name:ident => $row:expr,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum PromptText { $($name,)+ }
        #[cfg(test)]
        const ALL: &[PromptText] = &[$(PromptText::$name,)+];
        const TABLE: &[[&str; 5]] = &[$($row,)+];
    };
}

prompt_strings! {
    Title => [
        "搭配開啟隱藏動作與 9999 動作補丁？",
        "同时开启隐藏动作和 9999 动作补丁？",
        "Enable hidden moves and the 9999 patch?",
        "숨겨진 동작과 9999 패치를 함께 켤까요?",
        "隠し動作と 9999 パッチを有効にしますか？",
    ],
    Star => [
        "你剛開啟明星模式。建議一併開啟這兩項，讓球星在實戰和沙盒裡都能秀出招牌動作。",
        "你刚开启明星模式。建议同时开启这两项，让球星在实战和沙盒里都能秀出招牌动作。",
        "You just turned on Star Mode. Enable both options so stars can show off their signature moves in matches and the Sandbox.",
        "스타 모드를 켰습니다. 경기와 샌드박스에서 스타가 특유의 기술을 선보일 수 있도록 두 옵션을 함께 켜는 것이 좋습니다.",
        "スターモードを有効にしました。試合でもサンドボックスでもスターが得意技を披露できるよう、両方の設定をおすすめします。",
    ],
    Hero => [
        "你剛開啟英雄模式。建議一併開啟這兩項，讓英雄在實戰和沙盒裡都有機會使出稀有動作。",
        "你刚开启英雄模式。建议同时开启这两项，让英雄在实战和沙盒里都有机会使出稀有动作。",
        "You just turned on Hero Mode. Enable both options to give heroes a chance to use rare moves in matches and the Sandbox.",
        "히어로 모드를 켰습니다. 경기와 샌드박스에서 히어로가 희귀 동작을 구사할 수 있도록 두 옵션을 함께 켜는 것이 좋습니다.",
        "ヒーローモードを有効にしました。試合でもサンドボックスでもヒーローがレアな技を使えるよう、両方の設定をおすすめします。",
    ],
    Sandbox => [
        "你剛進入沙盒。建議一併開啟這兩項，先在沙盒裡看稀有動作的效果，再決定是否套用至實戰。",
        "你刚进入沙盒。建议同时开启这两项，先在沙盒里查看稀有动作的效果，再决定是否应用到实战。",
        "You just opened the Sandbox. Try both options here to see rare moves in action before applying them to FM27.",
        "샌드박스에 들어왔습니다. 두 옵션을 함께 켜고 희귀 동작을 미리 확인한 뒤 FM27에 적용할지 결정하세요.",
        "サンドボックスを開きました。両方を有効にしてレアな技を試してから、FM27 に適用するか決められます。",
    ],
    HiddenTitle => [
        "解鎖全部 7 個隱藏動作（pack.cat）", "解锁全部 7 个隐藏动作（pack.cat）",
        "Unlock all 7 hidden moves (pack.cat)", "숨겨진 동작 7개 모두 해금 (pack.cat)", "隠し動作 7 種をすべて解放（pack.cat）",
    ],
    HiddenBody => [
        "原版 FM27 把外星人鐘擺 03a/03b、站姿反踩單車 03b/03c、多觸長花式 HEh、花式直塞傳球和雙腳剪刀飛鏟這 7 個動作設為 0:NONE，實戰中不會觸發。解鎖後，球星和英雄在過人或對抗時就有機會使出這些招牌動作。",
        "原版 FM27 把外星人钟摆 03a/03b、站姿反踩单车 03b/03c、多触长花式 HEh、花式直塞传球和双脚剪刀飞铲这 7 个动作设为 0:NONE，实战中不会触发。解锁后，球星和英雄在过人或对抗时就有机会使出这些招牌动作。",
        "FM27 ships with seven moves set to 0:NONE, so they never play: Ronaldo pendulums 03a/03b, standing reverse stepovers 03b/03c, the HEh multi-touch trick, a flair through ball and a two-footed scissor tackle. Unlocking them lets stars and heroes use them in match duels.",
        "FM27 원본에서는 호나우두의 진자 드리블 03a/03b, 제자리 역스텝오버 03b/03c, HEh 멀티 터치 개인기, 기교를 살린 스루패스, 양발 가위 태클이 0:NONE으로 설정돼 나오지 않습니다. 해금하면 스타와 히어로가 경기 중 돌파나 경합에서 이 기술을 쓸 수 있습니다.",
        "標準の FM27 ではロナウドの振り子フェイント 03a/03b、静止時の逆シザース 03b/03c、連続タッチ技 HEh、トリッキーなスルーパス、両足のカニばさみタックルは 0:NONE で無効です。解放するとスターやヒーローが試合の駆け引きで使えるようになります。",
    ],
    SchemaTitle => [
        "放寬動作配對門檻至 9999 · Basic / Flair / Rare", "放宽动作匹配阈值至 9999 · Basic / Flair / Rare",
        "Relax move matching: 9999 for Basic / Flair / Rare", "동작 매칭 기준 완화: Basic / Flair / Rare 모두 9999",
        "動作マッチングの緩和：Basic / Flair / Rare を 9999 に",
    ],
    SchemaBody => [
        "原版門檻只有 150。即使明星或英雄已判定要秀花式，只要跑位角度稍有偏差，引擎就可能改成普通帶球。把 Basic、Flair、Rare 三檔門檻都調到 9999，花式動作就比較不容易被換掉。",
        "原版阈值只有 150。即使明星或英雄已判定要秀花式，只要跑位角度稍有偏差，引擎就可能改成普通带球。把 Basic、Flair、Rare 三档阈值都调到 9999，花式动作就不容易被换掉。",
        "At the default limit of 150, a slight change in a player's angle can turn a trick chosen by Star or Hero Mode into an ordinary dribble. Raising the limit to 9999 for Basic, Flair and Rare helps keep the chosen move.",
        "기본 기준값은 150입니다. 스타나 히어로가 개인기를 쓰기로 해도 움직이는 각도가 조금만 어긋나면 평범한 드리블로 바뀔 수 있습니다. Basic, Flair, Rare 세 단계 모두 9999로 높이면 선택한 동작이 더 잘 유지됩니다.",
        "標準の閾値は 150 です。スターやヒーローが技を出す判定に成功しても、走る角度が少しずれると普通のドリブルに変わることがあります。Basic、Flair、Rare の全段階を 9999 にすると、選ばれた技が残りやすくなります。",
    ],
    Unlocked => ["已全部解鎖 (7/7)", "已全部解锁 (7/7)", "Unlocked (7/7)", "모두 해금됨 (7/7)", "解放済み (7/7)"],
    Enabled => ["已啟用 (9999)", "已启用 (9999)", "Enabled (9999)", "사용 중 (9999)", "有効 (9999)"],
    RecommendHidden => ["推薦開啟 · {cur}/7", "推荐开启 · {cur}/7", "Recommended · {cur}/7", "추천 · {cur}/7", "おすすめ · {cur}/7"],
    Recommend => ["推薦開啟", "推荐开启", "Recommended", "추천", "おすすめ"],
    Safety => [
        "直接安裝會自動備份原版檔案，隨時可在「套用至 FM27」還原原版。",
        "直接安装会自动备份原版文件，随时可在“应用至 FM27”还原原版。",
        "Installing backs up the original files automatically. Restore them anytime in Apply to FM27.",
        "설치 시 원본 파일을 자동 백업합니다. 'FM27에 적용'에서 언제든지 복원할 수 있습니다.",
        "インストール時に元のファイルを自動でバックアップします。「FM27へ反映」からいつでも復元できます。",
    ],
    CheckingFiles => ["正在檢查 FM27 遊戲檔案…", "正在检查 FM27 游戏文件…", "Checking FM27 files…", "FM27 파일 확인 중…", "FM27 のファイルを確認中…"],
    Missing => ["找不到 FM27 27.2.0 安裝目錄或動作檔。", "找不到 FM27 27.2.0 安装目录或动作文件。", "FM27 27.2.0 or its animation files were not found.", "FM27 27.2.0 설치 폴더나 동작 파일이 없습니다.", "FM27 27.2.0 のフォルダーまたは動作ファイルが見つかりません。"],
    Mismatch => ["動作檔與 FM27 27.2.0 版本不符。", "动作文件与 FM27 27.2.0 版本不符。", "The animation files do not match FM27 27.2.0.", "동작 파일이 FM27 27.2.0과 일치하지 않습니다.", "動作ファイルが FM27 27.2.0 と一致しません。"],
    BadBackup => ["原版備份遺失或損壞，已停用直接安裝。", "原版备份缺失或损坏，已禁用直接安装。", "Installation blocked: the backup is missing or corrupt.", "백업이 없거나 손상되어 설치할 수 없습니다.", "バックアップがないか破損しているため、インストールできません。"],
    Restoring => ["正在還原原版檔案…", "正在还原原版文件…", "Restoring original files…", "원본 파일 복원 중…", "元のファイルを復元中…"],
    LocalReady => ["仍可僅在調校台／沙盒啟用。", "仍可仅在调校台／沙盒启用。", "You can still use the Tuner and Sandbox.", "튜너와 샌드박스에서는 사용할 수 있습니다.", "チューナーとサンドボックスでは利用できます。"],
    DontAsk => ["不再自動提醒", "不再自动提醒", "Don't ask again", "다시 묻지 않기", "次回から非表示"],
    Later => ["暫不開啟", "暂不开启", "Not now", "나중에", "今はしない"],
    Local => ["僅在調校台／沙盒啟用", "仅在调校台／沙盒启用", "Tuner / Sandbox only", "튜너 / 샌드박스만", "チューナー／サンドボックスのみ"],
    Install => ["立即套用至 FM27 遊戲", "立即应用至 FM27 游戏", "Apply to FM27 now", "지금 FM27에 적용", "今すぐ FM27 に適用"],
    Checking => ["檢查中…", "检查中…", "Checking…", "확인 중…", "確認中…"],
    Installing => ["安裝中…", "安装中…", "Installing…", "설치 중…", "インストール中…"],
    PreviewOnly => ["僅儲存供沙盒預覽", "仅保存供沙盒预览", "Save for Sandbox preview only", "샌드박스 미리보기용으로만 저장", "サンドボックスのプレビュー用にのみ保存"],
    PreviewSaved => [
        "已儲存沙盒預覽設定，未修改遊戲檔案。", "已保存沙盒预览设置，未修改游戏文件。",
        "Sandbox preview settings saved. Game files unchanged.", "샌드박스 미리보기 설정을 저장했습니다. 게임 파일은 변경되지 않았습니다.",
        "サンドボックスのプレビュー設定を保存しました。ゲームファイルは変更していません。",
    ],
    LocalSaved => [
        "已更新調校台與沙盒，未修改遊戲檔案。可在「套用至 FM27」勾選動作補丁，或用「輸出 Mod (.zip)」打包。",
        "已更新调校台和沙盒，未修改游戏文件。可在“应用至 FM27”勾选动作补丁，或用“导出 Mod (.zip)”打包。",
        "Tuner and Sandbox updated. Game files unchanged. Select the animation patch in Apply to FM27 or include it with Export Mod (.zip).",
        "튜너와 샌드박스만 업데이트했습니다. 'FM27에 적용'에서 동작 패치를 선택하거나 'Mod (.zip) 내보내기'로 패키지에 포함하세요.",
        "チューナーとサンドボックスのみ更新しました。「FM27へ反映」で動作パッチを選ぶか、「Mod (.zip) 出力」で同梱できます。",
    ],
    Both => ["隱藏動作與 9999 動作補丁", "隐藏动作和 9999 动作补丁", "Hidden moves and the 9999 patch", "숨겨진 동작과 9999 패치", "隠し動作と 9999 パッチ"],
    HiddenOnly => ["隱藏動作", "隐藏动作", "Hidden moves", "숨겨진 동작", "隠し動作"],
    SchemaOnly => ["9999 動作補丁", "9999 动作补丁", "9999 patch", "9999 패치", "9999 パッチ"],
    Installed => [
        "已將{items}套用至 FM27，原版檔案已自動備份。", "已将{items}应用到 FM27，原版文件已自动备份。",
        "{items} installed in FM27. Original files backed up automatically.",
        "FM27에 {items} 적용 완료. 원본 파일을 자동으로 백업했습니다.", "FM27 に{items}を適用し、元のファイルを自動でバックアップしました。",
    ],
}

pub(crate) fn text(key: PromptText, lang: Lang) -> &'static str {
    TABLE[key as usize][lang as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED;

    #[test]
    fn prompt_copy_covers_five_languages_and_exact_placeholders() {
        assert_eq!(Lang::ALL.len(), 5);
        for &key in ALL {
            let placeholder = match key {
                PromptText::RecommendHidden => Some("{cur}"),
                PromptText::Installed => Some("{items}"),
                _ => None,
            };
            for lang in Lang::ALL {
                let s = text(key, lang);
                assert!(!s.trim().is_empty(), "{key:?} {lang:?}");
                if lang != Lang::En { assert_ne!(s, text(key, Lang::En), "{key:?} {lang:?}"); }
                assert!(!s.chars().any(|ch| matches!(ch, '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{fe0f}')), "{s}");
                if lang == Lang::ZhTw {
                    for bad in ZH_TW_FORBIDDEN_SIMPLIFIED { assert!(!s.contains(bad), "{key:?}: {bad} in {s}"); }
                }
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!s.chars().any(|ch| matches!(ch, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}')), "{s}");
                }
                let mut rest = s.to_owned();
                if let Some(token) = placeholder {
                    assert_eq!(s.matches(token).count(), 1, "{key:?} {lang:?}");
                    rest = s.replace(token, "");
                }
                assert!(!rest.contains(['{', '}']), "{key:?} {lang:?}: {s}");
            }
        }
    }
}
