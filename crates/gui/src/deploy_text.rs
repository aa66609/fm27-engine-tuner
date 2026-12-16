use crate::hero_text::{self, HeroText};
use fm27_tuner_core::{Lang, vocab};

macro_rules! deploy_strings {
    ($($name:ident => $row:expr,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum DeployText { $($name,)+ }
        pub const ALL: &[DeployText] = &[$(DeployText::$name,)+];
        const TABLE: [[&str; 5]; ALL.len()] = [$($row,)+];
    };
}

deploy_strings! {
    Title => [
        "套用至 Football Manager 27", "应用至 Football Manager 27", "Apply to Football Manager 27",
        "Football Manager 27에 적용", "Football Manager 27 へ反映",
    ],
    HasHeroes => [
        "已有 heroes.cfg", "已有 heroes.cfg", "heroes.cfg exists", "heroes.cfg 있음", "heroes.cfg あり",
    ],
    NoHeroes => [
        "沒有 heroes.cfg", "没有 heroes.cfg", "No heroes.cfg", "heroes.cfg 없음", "heroes.cfg なし",
    ],
    ScopeTitle => ["{scope}", "{scope}", "{scope}", "{scope}", "{scope}"],
    ScopeDescLeversOnly => [
        "只影響 levers.cfg 的屬性調校（不影響{star}與{hero}）",
        "只影响 levers.cfg 的属性调校（不影响{star}和{hero}）",
        "This setting applies only to attribute tuning in levers.cfg. It leaves {star} and {hero} unchanged.",
        "levers.cfg의 능력치 조정에만 적용됩니다. {star} 및 {hero}에는 영향을 주지 않습니다.",
        "levers.cfg の能力調整にのみ適用されます。{star}と{hero}には影響しません。",
    ],
    AlwaysNote => [
        "上方開關只影響屬性調校", "上方开关只影响属性调校",
        "The switch above only affects attribute tuning.",
        "위 설정은 능력치 조정에만 적용됩니다.", "上の設定は能力調整にのみ適用されます。",
    ],
    WriteList => ["寫入清單", "写入清单", "Files to apply", "적용할 파일", "適用するファイル"],
    LoaderDll => [
        "安裝或更新載入器", "安装或更新加载器", "Install or update the loader",
        "로더 설치 또는 업데이트", "ローダーをインストールまたは更新",
    ],
    HookDll => [
        "安裝或更新{plugin}", "安装或更新{plugin}", "Install or update the {plugin}",
        "{plugin} 설치 또는 업데이트", "{plugin}をインストールまたは更新",
    ],
    PanelDll => [
        "安裝或更新遊戲內英雄面板", "安装或更新游戏内英雄面板",
        "Install or update the in-game Hero Panel",
        "인게임 히어로 패널 설치 또는 업데이트", "ゲーム内ヒーローパネルをインストールまたは更新",
    ],
    Levers => [
        "寫入目前的屬性調校與{star}設定", "写入当前的属性调校和{star}设置",
        "Write the current attribute tuning and {star} settings",
        "현재 능력치 조정 및 {star} 설정 저장", "現在の能力調整と{star}の設定を書き込み",
    ],
    HeroesKept => [
        "不覆蓋 · 檔案中的名單有 {n} 人，{hero}為{mode}",
        "不覆盖 · 文件中的名单有 {n} 人，{hero}为{mode}",
        "Keep the saved list ({n} listed, {hero}: {mode})",
        "저장된 명단 유지 ({n}명, {hero} {mode})",
        "保存済みの名簿を維持（{n}人、{hero}：{mode}）",
    ],
    HeroesChanged => [
        "遊戲資料夾的 heroes.cfg 在 {time} 讀取之後被改過。套用時不會覆蓋這個檔案。",
        "游戏文件夹中的 heroes.cfg 在 {time} 读取后被修改过。应用时不会覆盖此文件。",
        "heroes.cfg in the game folder changed after it was read at {time}. Applying settings will leave it unchanged.",
        "{time}에 읽은 뒤 게임 폴더의 heroes.cfg가 변경되었습니다. 설정을 적용해도 이 파일은 유지됩니다.",
        "ゲームフォルダの heroes.cfg は {time} の読み込み後に変更されました。設定を適用しても上書きされません。",
    ],
    HeroesChangedRow => [
        "不覆蓋 · 檔案在讀取後被改過，名單需要重新讀取",
        "不覆盖 · 文件在读取后被修改过，名单需要重新读取",
        "Keep the file. It changed after it was read, so reload the list.",
        "파일 유지 · 읽은 후 변경되었으므로 명단을 다시 불러와야 합니다.",
        "上書きなし · 読み込み後に変更されたため、名簿の再読み込みが必要です。",
    ],
    HeroesChangedStale => [
        "這個對話框顯示的是剛讀到的檔案；英雄工作區顯示的仍是先前讀取的內容，請重新讀取。",
        "此对话框显示的是刚读取的文件；英雄工作区显示的仍是之前读取的内容，请重新读取。",
        "This dialog shows the file as just read. The Heroes workspace still shows what was read earlier, so reload it.",
        "이 창에는 방금 읽은 파일이 표시됩니다. 히어로 작업 공간에는 아직 이전에 읽은 내용이 표시되므로 다시 불러오세요.",
        "このダイアログには読み込んだばかりのファイルが表示されています。ヒーロー画面には以前に読み込んだ内容が表示されたままのため、再読み込みしてください。",
    ],
    ApplyNotes => [
        "會更新既有的有效 levers.cfg（若現有檔案有誤則保留不動）。之後改設定會自動重新載入，屬性調校從下一場比賽生效。首次安裝後要重開 FM27 一次。",
        "会更新现有的有效 levers.cfg（若现有文件有误则保留不动）。之后更改设置会自动重新加载，属性调校从下一场比赛生效。首次安装后需要重启 FM27 一次。",
        "Updates an existing valid levers.cfg (an invalid file is kept untouched). Later changes reload automatically; attribute tuning applies from the next match. Restart FM27 once after the first install.",
        "기존의 유효한 levers.cfg를 업데이트합니다(오류가 있는 파일은 그대로 유지). 이후 변경은 자동으로 다시 불러오며, 능력치 조정은 다음 경기부터 적용됩니다. 최초 설치 후에는 FM27을 한 번 다시 시작하세요.",
        "既存の有効な levers.cfg を更新します（無効なファイルは変更せず保持します）。以降の変更は自動で再読み込みされ、能力調整は次の試合から適用されます。初回導入後は FM27 を一度再起動してください。",
    ],
    ReloadHeroes => [
        "重新讀取 heroes.cfg", "重新读取 heroes.cfg", "Reload heroes.cfg",
        "heroes.cfg 다시 불러오기", "heroes.cfg を再読み込み",
    ],
    HeroesNoFolder => [
        "尚未選擇遊戲資料夾 · 套用時不覆蓋也不建立這個檔案",
        "尚未选择游戏文件夹 · 应用时不会覆盖或创建此文件",
        "No game folder selected yet. Applying settings never overwrites or creates this file.",
        "게임 폴더를 아직 선택하지 않았습니다 · 설정을 적용해도 이 파일을 덮어쓰거나 만들지 않습니다.",
        "ゲームフォルダ未選択 · 設定を適用してもこのファイルの上書きや作成は行いません。",
    ],
    AlwaysHero => [
        "{mode} · {n} 人", "{mode} · {n} 人", "{mode} · {n} listed", "{mode} · {n}명", "{mode} · {n}人",
    ],
    HeroesInvalid => [
        "不覆蓋 · 檔案有錯誤，英雄名單目前無法讀取",
        "不覆盖 · 文件有错误，当前无法读取英雄名单",
        "Keep the file. Errors prevent the hero list from loading.",
        "파일 유지 · 오류로 인해 히어로 명단을 불러올 수 없습니다.",
        "上書きなし · ファイルにエラーがあり、ヒーロー名簿を読み込めません。",
    ],
    HeroesReadFailed => [
        "無法讀取 heroes.cfg，套用時不會寫入這個檔案。",
        "无法读取 heroes.cfg，应用时不会写入此文件。",
        "Could not read heroes.cfg. Applying settings will leave it unchanged.",
        "heroes.cfg를 읽을 수 없습니다. 설정을 적용해도 이 파일은 유지됩니다.",
        "heroes.cfg を読み込めません。設定を適用してもこのファイルには書き込みません。",
    ],
    HeroesAbsent => [
        "套用時不建立 heroes.cfg", "应用时不创建 heroes.cfg", "Applying settings will not create heroes.cfg.",
        "설정을 적용해도 heroes.cfg는 생성되지 않습니다.", "設定を適用しても heroes.cfg は作成されません。",
    ],
    HeroesWriting => [
        "英雄名單正在儲存，摘要顯示讀取時的檔案內容。",
        "英雄名单正在保存，摘要显示读取时的文件内容。",
        "The hero list is being saved. The summary shows the file as it was read.",
        "히어로 명단을 저장 중입니다. 요약에는 파일을 읽은 시점의 내용이 표시됩니다.",
        "ヒーロー名簿を保存中です。概要には読み込み時点の内容が表示されます。",
    ],
    HeroesReading => [
        "正在讀取英雄名單，摘要可能會更新。",
        "正在读取英雄名单，摘要可能会更新。",
        "The hero list is being read. The summary may change.",
        "히어로 명단을 읽는 중입니다. 요약이 변경될 수 있습니다.",
        "ヒーロー名簿を読み込み中です。概要が更新される場合があります。",
    ],
    HeroesDraft => [
        "英雄名單有未儲存的修改，摘要只列出已儲存的內容。",
        "英雄名单有未保存的修改，摘要只列出已保存的内容。",
        "The hero list has unsaved changes. The summary shows only saved settings.",
        "히어로 명단에 저장하지 않은 변경 사항이 있습니다. 요약에는 저장한 내용만 표시됩니다.",
        "ヒーロー名簿に未保存の変更があります。概要には保存済みの内容のみ表示されます。",
    ],
    HookMissing => [
        "遊戲資料夾中的{plugin}版本不支援{hero}。",
        "游戏文件夹中的{plugin}版本不支持{hero}。",
        "The {plugin} version in the game folder does not support {hero}.",
        "게임 폴더에 있는 {plugin} 버전은 {hero}를 지원하지 않습니다.",
        "ゲームフォルダにある{plugin}のバージョンは{hero}に対応していません。",
    ],
    ProtectedTarget => [
        "這個檔名保留給英雄名單、重播快取及其相關檔案。請換個檔名再匯出。",
        "此文件名保留给英雄名单、回放缓存及其相关文件。请更换文件名后再导出。",
        "This filename is reserved for the hero list, replay cache, and their related files. Choose a different name.",
        "히어로 명단, 리플레이 캐시 및 관련 파일에 예약된 파일 이름입니다. 다른 이름을 선택하세요.",
        "このファイル名はヒーロー名簿、リプレイキャッシュおよび関連ファイル用です。別の名前で出力してください。",
    ],
    PluginTarget => [
        "ZIP 不能存放在任何 BepInEx/plugins/FM27EngineTuner 資料夾內。請換個位置。",
        "ZIP 不能保存在任何 BepInEx/plugins/FM27EngineTuner 文件夹内。请换个位置。",
        "Save the ZIP outside any BepInEx/plugins/FM27EngineTuner folder.",
        "ZIP은 BepInEx/plugins/FM27EngineTuner 폴더 안에 저장할 수 없습니다. 다른 위치를 선택하세요.",
        "ZIP は BepInEx/plugins/FM27EngineTuner フォルダ内には保存できません。別の場所を選んでください。",
    ],
    ZipBuilt => [
        "已建立 Mod 壓縮包（{n} 個檔案、{kb} KB），可直接分享或解壓縮至 FM27",
        "已创建 Mod 压缩包（{n} 个文件、{kb} KB），可直接分享或解压至 FM27",
        "Built Mod ZIP ({n} files, {kb} KB) — ready to share or extract into FM27",
        "Mod ZIP 생성 완료 ({n}개 파일, {kb} KB) — 공유하거나 FM27에 압축 해제하세요",
        "Mod ZIP を作成しました（{n}ファイル・{kb} KB）。共有や FM27 への展開が可能です。",
    ],
    ZipReading => [
        "匯出時正在讀取英雄名單。", "导出时正在读取英雄名单。",
        "The hero list was being read during export.",
        "내보낼 때 히어로 명단을 읽는 중이었습니다.", "出力時にヒーロー名簿を読み込み中でした。",
    ],
    ZipWriting => [
        "匯出時正在儲存英雄名單。", "导出时正在保存英雄名单。",
        "The hero list was being saved during export.",
        "내보낼 때 히어로 명단을 저장 중이었습니다.", "出力時にヒーロー名簿を保存中でした。",
    ],
    ZipDraft => [
        "英雄名單有未儲存的修改。", "英雄名单有未保存的修改。",
        "The hero list has unsaved changes.",
        "히어로 명단에 저장하지 않은 변경 사항이 있습니다.", "ヒーロー名簿に未保存の変更があります。",
    ],
    ZipSavedOnly => [
        "ZIP 只採用讀取當下已儲存的內容。", "ZIP 只使用读取时已保存的内容。",
        "The ZIP uses only saved data from the time the file was read.",
        "ZIP에는 파일을 읽을 때 이미 저장된 내용만 반영됩니다.", "ZIP には読み込み時点で保存済みの内容のみが反映されます。",
    ],
    ZipHeroesImportNote => [
        "heroes.import.cfg 是英雄名單的副本。要使用它，請先關閉遊戲，再將它改名為 heroes.cfg。這會取代原本的名單。",
        "heroes.import.cfg 是英雄名单的副本。要使用它，请先关闭游戏，再将它改名为 heroes.cfg。这会替换原有名单。",
        "heroes.import.cfg is a copy of the hero list. To use it, close the game and rename it to heroes.cfg. This replaces the current list.",
        "heroes.import.cfg는 히어로 명단의 사본입니다. 사용하려면 게임을 종료한 뒤 파일 이름을 heroes.cfg로 변경하세요. 기존 명단이 교체됩니다.",
        "heroes.import.cfg はヒーロー名簿のコピーです。使用するにはゲームを終了し、ファイル名を heroes.cfg に変更してください。現在の名簿が置き換わります。",
    ],
    ZipHeroesIncluded => [
        "ZIP 內含英雄名單的{player}、備註與自訂值。分享前請先檢查。",
        "ZIP 包含英雄名单的{player}、备注和自定义值。分享前请先检查。",
        "The ZIP includes {player}s, notes, and custom values from the hero list. Review them before sharing.",
        "ZIP에 히어로 명단의 {player}, 메모 및 사용자 지정 값이 포함됩니다. 공유하기 전에 확인하세요.",
        "ZIP にはヒーロー名簿の{player}、メモ、カスタム値が含まれます。共有前に確認してください。",
    ],
    ZipHeroesSkippedInvalid => [
        "英雄名單有錯誤，沒有放進 ZIP。", "英雄名单有错误，未放入 ZIP。",
        "The hero list has errors and was left out of the ZIP.",
        "히어로 명단에 오류가 있어 ZIP에 포함하지 않았습니다.", "ヒーロー名簿にエラーがあるため ZIP に含めませんでした。",
    ],
    ZipHeroesReadFailed => [
        "無法讀取英雄名單，沒有放進 ZIP。", "无法读取英雄名单，未放入 ZIP。",
        "The hero list could not be read and was left out of the ZIP.",
        "히어로 명단을 읽을 수 없어 ZIP에 포함하지 않았습니다.", "ヒーロー名簿を読み込めなかったため ZIP に含めませんでした。",
    ],
}

pub fn text(key: DeployText, lang: Lang) -> &'static str {
    TABLE[key as usize][lang as usize]
}

pub fn fill(key: DeployText, lang: Lang, args: &[(&str, &str)]) -> String {
    let mut parts = text(key, lang).split('{');
    let mut result = parts.next().unwrap().to_owned();
    for part in parts {
        let (name, suffix) = part.split_once('}').expect("closed placeholder");
        let value = match name {
            "scope" => vocab::scope_label(lang),
            "plugin" => vocab::engine_plugin_name(lang),
            "star" => vocab::star_flair_feature_name(lang),
            "hero" => hero_text::text(HeroText::Title, lang),
            "player" => vocab::player_id_label(lang),
            _ => {
                args.iter()
                    .find(|(k, _)| *k == name)
                    .expect("missing template argument")
                    .1
            }
        };
        result.push_str(value);
        result.push_str(suffix);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::star_text_fields::tests::{assert_localized, has_cjk_or_fullwidth};
    use fm27_tuner_core::HeroMode;

    #[test]
    fn zip_success_keeps_original_sharing_guidance_in_five_languages() {
        for (lang, expected) in [
            (Lang::ZhTw, "已建立 Mod 壓縮包（6 個檔案、77 KB），可直接分享或解壓縮至 FM27"),
            (Lang::ZhCn, "已创建 Mod 压缩包（6 个文件、77 KB），可直接分享或解压至 FM27"),
            (Lang::En, "Built Mod ZIP (6 files, 77 KB) — ready to share or extract into FM27"),
            (Lang::Ko, "Mod ZIP 생성 완료 (6개 파일, 77 KB) — 공유하거나 FM27에 압축 해제하세요"),
            (Lang::Ja, "Mod ZIP を作成しました（6ファイル・77 KB）。共有や FM27 への展開が可能です。"),
        ] {
            assert_eq!(fill(DeployText::ZipBuilt, lang, &[("n", "6"), ("kb", "77")]), expected);
        }
    }

    #[test]
    fn zip_and_deploy_notes_use_one_list_name_and_hold_for_any_read() {
        let list = ["英雄名單", "英雄名单", "hero list", "히어로 명단", "ヒーロー名簿"];
        let reread = ["重新", "重新", "reload", "다시", "再読み込み"];
        for lang in Lang::ALL {
            let label = |key| fill(key, lang, &[]).to_lowercase();
            for key in [DeployText::ZipReading, DeployText::ZipWriting, DeployText::ZipDraft] {
                assert!(label(key).contains(list[lang as usize]), "{lang:?} {key:?}");
                assert!(!label(key).contains(&hero_text::text(HeroText::Title, lang).to_lowercase()));
            }
            for key in [DeployText::ZipReading, DeployText::HeroesReading] {
                assert!(!label(key).contains(reread[lang as usize]), "{lang:?} {key:?}");
            }
            let plugin = label(DeployText::PluginTarget);
            assert!(plugin.contains("bepinex/plugins/fm27enginetuner"), "{plugin}");
        }
        assert!(!text(DeployText::PluginTarget, Lang::ZhTw).contains("遊戲的"));
        assert!(!text(DeployText::PluginTarget, Lang::En).contains("game's"));
    }

    #[test]
    fn apply_notes_say_overwrite_reload_and_restart_once() {
        let overwrite = ["更新既有的有效 levers.cfg", "更新现有的有效 levers.cfg", "Updates an existing valid levers.cfg", "기존의 유효한 levers.cfg를 업데이트", "既存の有効な levers.cfg を更新"];
        let reload = ["屬性調校從下一場比賽生效", "属性调校从下一场比赛生效", "attribute tuning applies from the next match", "능력치 조정은 다음 경기부터 적용", "能力調整は次の試合から適用"];
        let restart = ["重開 FM27 一次", "重启 FM27 一次", "Restart FM27 once", "FM27을 한 번 다시 시작", "FM27 を一度再起動"];
        for lang in Lang::ALL {
            let notes = text(DeployText::ApplyNotes, lang);
            for anchor in [overwrite, reload, restart] {
                assert!(notes.contains(anchor[lang as usize]), "{lang:?} {notes}");
            }
        }
    }

    #[test]
    fn stale_note_points_at_the_heroes_workspace_not_this_dialog() {
        let fresh = ["剛讀到的檔案", "刚读取的文件", "file as just read", "방금 읽은 파일", "読み込んだばかりのファイル"];
        let workspace = ["英雄工作區", "英雄工作区", "Heroes workspace", "히어로 작업 공간", "ヒーロー画面"];
        let reload = ["請重新讀取", "请重新读取", "reload", "다시 불러오세요", "再読み込みしてください"];
        for lang in Lang::ALL {
            let stale = text(DeployText::HeroesChangedStale, lang);
            for anchor in [fresh, workspace, reload] {
                assert!(stale.contains(anchor[lang as usize]), "{lang:?} {stale}");
            }
        }
        assert!(!text(DeployText::HeroesChangedStale, Lang::ZhTw).contains("可能是舊的"));
    }

    #[test]
    fn title_matches_the_apply_action_and_zip_rule_reads_as_storage() {
        for lang in Lang::ALL {
            let action = vocab::deploy_action(lang).replace("FM27", "Football Manager 27").replace(' ', "");
            assert_eq!(text(DeployText::Title, lang).replace(' ', ""), action, "{lang:?}");
        }
        let plugin = text(DeployText::PluginTarget, Lang::ZhTw);
        assert!(plugin.contains("不能存放在") && !plugin.contains("不能存在"), "{plugin}");
    }

    #[test]
    fn every_deploy_template_covers_five_languages_and_shared_terms() {
        for (i, &key) in ALL.iter().enumerate() {
            assert_eq!(i, key as usize);
            assert_localized(|lang| text(key, lang));
            for lang in Lang::ALL {
                let mode = vocab::hero_mode_name(HeroMode::Observe, lang);
                let args = [("n", "12"), ("mode", mode), ("time", "16:59"), ("kb", "77")];
                let rendered = fill(key, lang, &args);
                assert!(!rendered.contains(['{', '}']), "{key:?} {rendered}");
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk_or_fullwidth(&rendered));
                }
                if lang == Lang::ZhTw {
                    for term in vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                        assert!(!rendered.contains(term), "{rendered}");
                    }
                }
            }
        }
        for lang in Lang::ALL {
            let label = |key| fill(key, lang, &[]);
            assert_eq!(label(DeployText::ScopeTitle), vocab::scope_label(lang));
            let scope = label(DeployText::ScopeDescLeversOnly);
            assert!(scope.contains(vocab::star_flair_feature_name(lang)));
            assert!(scope.contains(hero_text::text(HeroText::Title, lang)));
            assert!(label(DeployText::HookMissing).contains(vocab::engine_plugin_name(lang)));
            assert!(label(DeployText::ZipHeroesIncluded).contains(vocab::player_id_label(lang)));
            assert!(label(DeployText::ZipHeroesImportNote).contains("heroes.import.cfg"));
            assert!(label(DeployText::ZipHeroesImportNote).contains("heroes.cfg"));
        }
    }

    #[test]
    fn v23_deploy_strings_keep_five_lang_terminology_and_folder_naming_consistent() {
        for &key in ALL {
            assert!(!text(key, Lang::ZhCn).contains('「') && !text(key, Lang::ZhCn).contains('」'), "{key:?}");
            assert!(!text(key, Lang::Ja).contains("フォルダー"), "{key:?}");
        }
        assert!(!fill(DeployText::ZipHeroesIncluded, Lang::En, &[]).contains("Player ID numbers"));
        assert!(text(DeployText::PluginTarget, Lang::En).contains("outside any"));
        assert!(text(DeployText::HeroesKept, Lang::En).contains("listed"));
        assert!(!text(DeployText::HeroesKept, Lang::En).contains("selected"));
    }
}
