use crate::packager::Fm27InstallInfo;
use fm27_tuner_core::Lang;

pub fn en_channels_rules(ch: usize, ru: usize) -> String {
    let ch_u = if ch == 1 { "channel" } else { "channels" };
    let ru_u = if ru == 1 { "rule" } else { "rules" };
    format!("{ch} {ch_u}, {ru} {ru_u}")
}

pub fn preset_applied_toast(lang: Lang, lbl: &str, note: &str) -> String {
    match lang {
        Lang::ZhTw => format!("已套用「{lbl}」：{note}"),
        Lang::ZhCn => format!("已应用“{lbl}”：{note}"),
        Lang::En => format!("Applied \"{lbl}\": {note}"),
        Lang::Ko => format!("\"{lbl}\" 적용됨: {note}"),
        Lang::Ja => format!("「{lbl}」を適用：{note}"),
    }
}

pub fn profile_saved_toast(lang: Lang, name: &str, updated: bool, ch: usize, ru: usize) -> String {
    match (lang, updated) {
        (Lang::ZhTw, true) => format!("已覆寫方案「{name}」：{ch} 個通道、{ru} 條規則"),
        (Lang::ZhTw, false) => format!("已儲存方案「{name}」：{ch} 個通道、{ru} 條規則"),
        (Lang::ZhCn, true) => format!("已覆盖方案“{name}”：{ch} 个通道、{ru} 条规则"),
        (Lang::ZhCn, false) => format!("已保存方案“{name}”：{ch} 个通道、{ru} 条规则"),
        (Lang::En, true) => format!("Updated profile \"{name}\": {}", en_channels_rules(ch, ru)),
        (Lang::En, false) => format!("Saved profile \"{name}\": {}", en_channels_rules(ch, ru)),
        (Lang::Ko, true) => format!("프리셋 \"{name}\" 덮어씀: {ch}개 채널, {ru}개 규칙"),
        (Lang::Ko, false) => format!("프리셋 \"{name}\" 저장됨: {ch}개 채널, {ru}개 규칙"),
        (Lang::Ja, true) => format!("プリセット「{name}」を上書き保存：{ch}ch・{ru}ルール"),
        (Lang::Ja, false) => format!("プリセット「{name}」を保存：{ch}ch・{ru}ルール"),
    }
}

pub fn profile_applied_toast(
    lang: Lang,
    name: &str,
    ch: usize,
    ru: usize,
    scope_lbl: &str,
) -> String {
    match lang {
        Lang::ZhTw => format!("已套用方案「{name}」：{ch} 個通道、{ru} 條規則 · {scope_lbl}"),
        Lang::ZhCn => format!("已应用方案“{name}”：{ch} 个通道、{ru} 条规则 · {scope_lbl}"),
        Lang::En => format!("Applied profile \"{name}\": {} · {scope_lbl}", en_channels_rules(ch, ru)),
        Lang::Ko => format!("프리셋 \"{name}\" 적용됨: {ch}개 채널, {ru}개 규칙 · {scope_lbl}"),
        Lang::Ja => format!("プリセット「{name}」を適用：{ch}ch・{ru}ルール · {scope_lbl}"),
    }
}

pub fn profile_metadata(lang: Lang, ch_n: usize, r_n: usize, base_diffs: usize) -> String {
    match lang {
        Lang::ZhTw => format!("{ch_n} 通道 · {r_n} 規則 · 與均衡預設差 {base_diffs} 項"),
        Lang::ZhCn => format!("{ch_n} 通道 · {r_n} 规则 · 与均衡预设差 {base_diffs} 项"),
        Lang::En => format!(
            "{ch_n} ch · {r_n} {} · {base_diffs} {} vs Balanced",
            if r_n == 1 { "rule" } else { "rules" },
            if base_diffs == 1 { "diff" } else { "diffs" }
        ),
        Lang::Ko => format!("{ch_n} 채널 · {r_n} 규칙 · 밸런스 대비 {base_diffs}개 차이"),
        Lang::Ja => format!("{ch_n}ch · {r_n}ルール · バランスと{base_diffs}件差"),
    }
}

pub fn deployment_environment(lang: Lang, i: &Fm27InstallInfo) -> String {
    let bep = if i.has_bepinex {
        match lang {
            Lang::ZhTw => "已偵測 BepInEx",
            Lang::ZhCn => "已检测到 BepInEx",
            Lang::En => "BepInEx detected",
            Lang::Ko => "BepInEx 감지됨",
            Lang::Ja => "BepInEx 検出済",
        }
    } else {
        match lang {
            Lang::ZhTw => "尚未偵測 BepInEx（套用至 FM27 時會自動建立 plugins 資料夾）",
            Lang::ZhCn => "未检测到 BepInEx（应用至 FM27 时会自动创建 plugins 文件夹）",
            Lang::En => {
                "BepInEx not detected (the plugins folder will be created when you click Apply to FM27)"
            }
            Lang::Ko => "BepInEx 미감지 (FM27에 적용 시 plugins 폴더 자동 생성)",
            Lang::Ja => "BepInEx 未検出（「FM27へ反映」時に plugins フォルダを自動作成）",
        }
    };
    let existing = if i.existing_levers.is_some() {
        match lang {
            Lang::ZhTw => " · 已有 levers.cfg",
            Lang::ZhCn => " · 已有 levers.cfg",
            Lang::En => " · existing levers.cfg",
            Lang::Ko => " · 기존 levers.cfg 있음",
            Lang::Ja => " · 既存 levers.cfg あり",
        }
    } else if i.has_mod_installed {
        match lang {
            Lang::ZhTw => " · 已安裝 FM27EngineTuner",
            Lang::ZhCn => " · 已安装 FM27EngineTuner",
            Lang::En => " · FM27EngineTuner installed",
            Lang::Ko => " · FM27EngineTuner 설치됨",
            Lang::Ja => " · FM27EngineTuner 導入済",
        }
    } else {
        ""
    };
    format!("{bep}{existing}")
}

pub fn compressed_range(lang: Lang, lo: i32, hi: i32) -> String {
    match lang {
        Lang::ZhTw => format!("，讓 1–20 分被擠在 {lo}–{hi}。"),
        Lang::ZhCn => format!("，让 1–20 分被挤在 {lo}–{hi}。"),
        Lang::En => format!(", squeezing 1–20 into {lo}–{hi}."),
        Lang::Ko => format!(", 1–20점이 {lo}–{hi} 구간에 압축됩니다."),
        Lang::Ja => format!("。能力値1～20は{lo}～{hi}に圧縮されます。"),
    }
}

pub fn direct_range(lang: Lang, lo: i32, hi: i32) -> String {
    match lang {
        Lang::ZhTw => format!("，1–20 分對應 {lo}–{hi}。"),
        Lang::ZhCn => format!("，1–20 分对应 {lo}–{hi}。"),
        Lang::En => format!(", mapping 1–20 directly to {lo}–{hi}."),
        Lang::Ko => format!(", 1–20점이 {lo}–{hi} 구간으로 매핑됩니다."),
        Lang::Ja => format!("。能力値1～20は{lo}～{hi}に対応します。"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_and_profile_toasts_in_five_languages() {
        assert_eq!(
            Lang::ALL.map(|lang| preset_applied_toast(lang, "A", "B")),
            [
                "已套用「A」：B",
                "已应用“A”：B",
                "Applied \"A\": B",
                "\"A\" 적용됨: B",
                "「A」を適用：B",
            ]
        );
        assert_eq!(
            Lang::ALL.map(|lang| profile_saved_toast(lang, "A", false, 2, 7)),
            [
                "已儲存方案「A」：2 個通道、7 條規則",
                "已保存方案“A”：2 个通道、7 条规则",
                "Saved profile \"A\": 2 channels, 7 rules",
                "프리셋 \"A\" 저장됨: 2개 채널, 7개 규칙",
                "プリセット「A」を保存：2ch・7ルール",
            ]
        );
        assert_eq!(
            Lang::ALL.map(|lang| profile_saved_toast(lang, "A", true, 2, 7)),
            [
                "已覆寫方案「A」：2 個通道、7 條規則",
                "已覆盖方案“A”：2 个通道、7 条规则",
                "Updated profile \"A\": 2 channels, 7 rules",
                "프리셋 \"A\" 덮어씀: 2개 채널, 7개 규칙",
                "プリセット「A」を上書き保存：2ch・7ルール",
            ]
        );
        assert_eq!(
            Lang::ALL.map(|lang| profile_applied_toast(lang, "A", 2, 7, "S")),
            [
                "已套用方案「A」：2 個通道、7 條規則 · S",
                "已应用方案“A”：2 个通道、7 条规则 · S",
                "Applied profile \"A\": 2 channels, 7 rules · S",
                "프리셋 \"A\" 적용됨: 2개 채널, 7개 규칙 · S",
                "プリセット「A」を適用：2ch・7ルール · S",
            ]
        );
    }

    #[test]
    fn profile_counts_and_differences_in_five_languages() {
        assert_eq!(
            Lang::ALL.map(|lang| profile_metadata(lang, 2, 7, 4)),
            [
                "2 通道 · 7 規則 · 與均衡預設差 4 項",
                "2 通道 · 7 规则 · 与均衡预设差 4 项",
                "2 ch · 7 rules · 4 diffs vs Balanced",
                "2 채널 · 7 규칙 · 밸런스 대비 4개 차이",
                "2ch · 7ルール · バランスと4件差",
            ]
        );
        assert_eq!(en_channels_rules(0, 0), "0 channels, 0 rules");
        assert_eq!(en_channels_rules(1, 1), "1 channel, 1 rule");
        assert_eq!(en_channels_rules(1, 2), "1 channel, 2 rules");
        assert_eq!(en_channels_rules(2, 1), "2 channels, 1 rule");
        assert_eq!(profile_metadata(Lang::En, 1, 1, 1), "1 ch · 1 rule · 1 diff vs Balanced");
    }

    #[test]
    fn deployment_environment_in_five_languages() {
        let mut info = Fm27InstallInfo {
            path: "FM27".into(),
            source: crate::packager::Fm27DetectSource::Steam,
            has_bepinex: false,
            has_mod_installed: false,
            existing_levers: None,
            conflicting_plugins: Vec::new(),
        };
        assert_eq!(
            Lang::ALL.map(|lang| deployment_environment(lang, &info)),
            [
                "尚未偵測 BepInEx（套用至 FM27 時會自動建立 plugins 資料夾）",
                "未检测到 BepInEx（应用至 FM27 时会自动创建 plugins 文件夹）",
                "BepInEx not detected (the plugins folder will be created when you click Apply to FM27)",
                "BepInEx 미감지 (FM27에 적용 시 plugins 폴더 자동 생성)",
                "BepInEx 未検出（「FM27へ反映」時に plugins フォルダを自動作成）",
            ]
        );
        info.has_bepinex = true;
        info.has_mod_installed = true;
        assert_eq!(
            Lang::ALL.map(|lang| deployment_environment(lang, &info)),
            [
                "已偵測 BepInEx · 已安裝 FM27EngineTuner",
                "已检测到 BepInEx · 已安装 FM27EngineTuner",
                "BepInEx detected · FM27EngineTuner installed",
                "BepInEx 감지됨 · FM27EngineTuner 설치됨",
                "BepInEx 検出済 · FM27EngineTuner 導入済",
            ]
        );
        info.existing_levers = Some("levers.cfg".into());
        assert_eq!(
            Lang::ALL.map(|lang| deployment_environment(lang, &info)),
            [
                "已偵測 BepInEx · 已有 levers.cfg",
                "已检测到 BepInEx · 已有 levers.cfg",
                "BepInEx detected · existing levers.cfg",
                "BepInEx 감지됨 · 기존 levers.cfg 있음",
                "BepInEx 検出済 · 既存 levers.cfg あり",
            ]
        );
    }

    #[test]
    fn vanilla_rating_ranges_in_five_languages() {
        assert_eq!(
            Lang::ALL.map(|lang| compressed_range(lang, 3, 17)),
            [
                "，讓 1–20 分被擠在 3–17。",
                "，让 1–20 分被挤在 3–17。",
                ", squeezing 1–20 into 3–17.",
                ", 1–20점이 3–17 구간에 압축됩니다.",
                "。能力値1～20は3～17に圧縮されます。",
            ]
        );
        assert_eq!(
            Lang::ALL.map(|lang| direct_range(lang, 3, 17)),
            [
                "，1–20 分對應 3–17。",
                "，1–20 分对应 3–17。",
                ", mapping 1–20 directly to 3–17.",
                ", 1–20점이 3–17 구간으로 매핑됩니다.",
                "。能力値1～20は3～17に対応します。",
            ]
        );
    }
}
