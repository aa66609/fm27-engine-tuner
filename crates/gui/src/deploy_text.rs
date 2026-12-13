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
        "Football Manager 27에 적용", "Football Manager 27 に反映",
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
    Levers => [
        "寫入目前的屬性調校與{star}設定", "写入当前的属性调校和{star}设置",
        "Write the current attribute tuning and {star} settings",
        "현재 능력치 조정 및 {star} 설정 저장", "現在の能力調整と{star}の設定を書き込み",
    ],
    HeroesKept => [
        "不覆蓋 · 檔案中的名單有 {n} 人，{hero}為{mode}",
        "不覆盖 · 文件中的名单有 {n} 人，{hero}为{mode}",
        "Keep the saved list ({n} selected, {hero} {mode})",
        "저장된 명단 유지 ({n}명, {hero} {mode})",
        "保存済みの名簿を維持（{n}人、{hero}は{mode}）",
    ],
    HeroesChanged => [
        "遊戲資料夾的 heroes.cfg 在 {time} 讀取之後被改過。套用時不會覆蓋這個檔案。",
        "游戏文件夹中的 heroes.cfg 在 {time} 读取后被修改过。应用时不会覆盖此文件。",
        "heroes.cfg in the game folder changed after it was read at {time}. Applying settings will leave it unchanged.",
        "게임 폴더의 heroes.cfg가 {time}에 읽은 후 변경되었습니다. 설정을 적용해도 이 파일은 유지됩니다.",
        "ゲームフォルダーの heroes.cfg は {time} の読み込み後に変更されました。設定を適用しても上書きされません。",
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
        "套用時不建立 heroes.cfg", "应用时不创建 heroes.cfg", "Applying settings won't create heroes.cfg.",
        "설정을 적용해도 heroes.cfg는 생성되지 않습니다.", "設定を適用しても heroes.cfg は作成されません。",
    ],
    HeroesWriting => [
        "英雄名單正在儲存，摘要顯示讀取時的檔案內容。",
        "英雄名单正在保存，摘要显示读取时的文件内容。",
        "The hero list is being saved. The summary shows the file as it was read.",
        "히어로 명단을 저장 중입니다. 요약에는 파일을 읽은 시점의 내용이 표시됩니다.",
        "ヒーロー名簿を保存中です。概要には読み込み時のファイルの内容が表示されます。",
    ],
    HeroesReading => [
        "正在重新讀取英雄名單，摘要可能會更新。",
        "正在重新读取英雄名单，摘要可能会更新。",
        "The hero list is reloading. The summary may change.",
        "히어로 명단을 다시 읽는 중입니다. 요약이 변경될 수 있습니다.",
        "ヒーロー名簿を再読み込み中です。概要が更新される場合があります。",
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
        "ゲームフォルダーにある{plugin}のバージョンは{hero}に対応していません。",
    ],
    ProtectedTarget => [
        "這個檔名保留給英雄名單及其相關檔案。請換個檔名再匯出。",
        "此文件名保留给英雄名单及其相关文件。请更换文件名后再导出。",
        "This filename is reserved for the hero list and its related files. Choose a different name.",
        "히어로 명단 및 관련 파일에 예약된 파일 이름입니다. 다른 이름을 선택하세요.",
        "このファイル名はヒーロー名簿とその関連ファイル用です。別の名前で出力してください。",
    ],
    PluginTarget => [
        "請將 ZIP 存在遊戲的 FM27EngineTuner 外掛資料夾以外的位置。",
        "请将 ZIP 保存在游戏的 FM27EngineTuner 插件文件夹之外。",
        "Save the ZIP outside the game's FM27EngineTuner plugin folder.",
        "게임의 FM27EngineTuner 플러그인 폴더 외부에 ZIP을 저장하세요.",
        "ゲームの FM27EngineTuner プラグインフォルダーの外に ZIP を保存してください。",
    ],
    ZipBuilt => [
        "已建立 Mod 壓縮包（{n} 個檔案、{kb} KB），可直接分享或解壓縮至 FM27",
        "已创建 Mod 压缩包（{n} 个文件、{kb} KB），可直接分享或解压至 FM27",
        "Built Mod ZIP ({n} files, {kb} KB) — ready to share or extract into FM27",
        "Mod ZIP 생성 완료 ({n}개 파일, {kb} KB) — 공유하거나 FM27에 압축 해제하세요",
        "Mod ZIP を作成しました（{n}ファイル・{kb} KB）。共有または FM27 へ展開可能",
    ],
    ZipReading => [
        "匯出時正在重新讀取{hero}名單。", "导出时正在重新读取{hero}名单。",
        "The {hero} roster was reloading during export.",
        "내보낼 때 {hero} 명단을 다시 읽는 중이었습니다.", "出力時に{hero}の名簿を再読み込み中でした。",
    ],
    ZipWriting => [
        "匯出時正在儲存{hero}名單。", "导出时正在保存{hero}名单。",
        "The {hero} roster was being saved during export.",
        "내보낼 때 {hero} 명단을 저장 중이었습니다.", "出力時に{hero}の名簿を保存中でした。",
    ],
    ZipDraft => [
        "{hero}名單有未儲存的修改。", "{hero}名单有未保存的修改。",
        "The {hero} roster has unsaved changes.",
        "{hero} 명단에 저장하지 않은 변경 사항이 있습니다.", "{hero}の名簿に未保存の変更があります。",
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
        "The ZIP includes {player} numbers, notes and custom values from the hero list. Review them before sharing.",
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
            (Lang::Ja, "Mod ZIP を作成しました（6ファイル・77 KB）。共有または FM27 へ展開可能"),
        ] {
            assert_eq!(fill(DeployText::ZipBuilt, lang, &[("n", "6"), ("kb", "77")]), expected);
        }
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
}
