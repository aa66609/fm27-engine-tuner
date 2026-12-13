use crate::packager::Fm27DetectSource;
use fm27_tuner_core::{Lang, MatchScope, StarFlairConfig};

pub struct StatusInputs<'a> {
    pub star: &'a StarFlairConfig,
    pub lang: Lang,
    pub profile_name: Option<&'a str>,
    pub profile_edited: bool,
    pub mod_off: bool,
    pub dirty: bool,
    pub has_deployed_or_exported: bool,
    pub channels: usize,
    pub rules: usize,
    pub scope: MatchScope,
}

pub fn status_line(i: &StatusInputs) -> String {
    let (lang, ch_n, r_n) = (i.lang, i.channels, i.rules);
    let status_prefix = if let Some(nm) = i.profile_name {
        match (lang, i.profile_edited) {
            (Lang::ZhTw, true) => format!("方案「{nm}」（已修改）"),
            (Lang::ZhTw, false) => format!("方案「{nm}」"),
            (Lang::ZhCn, true) => format!("方案“{nm}”（已修改）"),
            (Lang::ZhCn, false) => format!("方案“{nm}”"),
            (Lang::En, true) => format!("Profile \"{nm}\" (edited)"),
            (Lang::En, false) => format!("Profile \"{nm}\""),
            (Lang::Ko, true) => format!("프리셋 \"{nm}\" (수정됨)"),
            (Lang::Ko, false) => format!("프리셋 \"{nm}\""),
            (Lang::Ja, true) => format!("プリセット「{nm}」（編集済）"),
            (Lang::Ja, false) => format!("プリセット「{nm}」"),
        }
    } else if i.mod_off && i.dirty {
        match lang {
            Lang::ZhTw => "已選原版關閉（尚未套用至 FM27）",
            Lang::ZhCn => "已选原版关闭（尚未应用至 FM27）",
            Lang::En => "Mod off selected (not applied to FM27 yet)",
            Lang::Ko => "모드 끄기 선택됨 (FM27 미적용)",
            Lang::Ja => "Mod オフ選択中（FM27 未反映）",
        }
        .to_string()
    } else if i.dirty {
        match lang {
            Lang::ZhTw => "有變更尚未匯出",
            Lang::ZhCn => "有变更尚未导出",
            Lang::En => "Unsaved changes",
            Lang::Ko => "내보내지 않은 변경 있음",
            Lang::Ja => "未出力の変更あり",
        }
        .to_string()
    } else if !i.has_deployed_or_exported {
        match lang {
            Lang::ZhTw => "尚未套用至 FM27",
            Lang::ZhCn => "尚未应用至 FM27",
            Lang::En => "Not applied to FM27 yet",
            Lang::Ko => "FM27에 적용 전",
            Lang::Ja => "FM27 未反映",
        }
        .to_string()
    } else if i.mod_off {
        match lang {
            Lang::ZhTw => "模組停用（levers.cfg 為空）",
            Lang::ZhCn => "Mod 已停用（levers.cfg 为空）",
            Lang::En => "Mod off (empty levers.cfg)",
            Lang::Ko => "Mod 비활성화 (levers.cfg 비어 있음)",
            Lang::Ja => "Mod オフ（空の levers.cfg）",
        }
        .to_string()
    } else {
        match lang {
            Lang::ZhTw => "levers.cfg 已是最新",
            Lang::ZhCn => "levers.cfg 已是最新",
            Lang::En => "levers.cfg up to date",
            Lang::Ko => "levers.cfg 최신 상태",
            Lang::Ja => "levers.cfg 最新",
        }
        .to_string()
    };
    let counts = match lang {
        Lang::ZhTw => format!("{ch_n} 個通道、{r_n} 條規則"),
        Lang::ZhCn => format!("{ch_n} 个通道、{r_n} 条规则"),
        Lang::En => crate::copy_app::en_channels_rules(ch_n, r_n),
        Lang::Ko => format!("{ch_n}개 채널, {r_n}개 규칙"),
        Lang::Ja => format!("{ch_n}ch・{r_n}ルール"),
    };
    let mut parts = vec![status_prefix, counts];
    if ch_n > 0 && i.scope == MatchScope::WatchedOnly {
        let scope = match lang {
            Lang::ZhTw => "僅觀看比賽",
            Lang::ZhCn => "仅观看比赛",
            Lang::En => "Watched Only",
            Lang::Ko => "관전만",
            Lang::Ja => "観戦のみ",
        };
        parts.push(scope.to_string());
    }
    if i.profile_name.is_some() && (i.dirty || !i.has_deployed_or_exported) {
        let unexp = match lang {
            Lang::ZhTw => "尚未匯出",
            Lang::ZhCn => "尚未导出",
            Lang::En => "not exported",
            Lang::Ko => "내보내기 전",
            Lang::Ja => "未出力",
        };
        parts.push(unexp.to_string());
    }
    parts.extend(crate::star_text::star_status_fragment(i.star, lang));
    parts.join(" · ")
}

pub fn fm27_badge_text(source: Option<Fm27DetectSource>, lang: Lang) -> String {
    match source {
        Some(source) => {
            let src = match source {
                Fm27DetectSource::Steam => "Steam",
                Fm27DetectSource::Epic => "Epic",
                Fm27DetectSource::Xbox => "Xbox",
                Fm27DetectSource::DriveScan => match lang {
                    Lang::ZhTw => "本機",
                    Lang::ZhCn => "本机",
                    Lang::En => "Local",
                    Lang::Ko => "로컬",
                    Lang::Ja => "ローカル",
                },
                Fm27DetectSource::Manual => match lang {
                    Lang::ZhTw => "已指定",
                    Lang::ZhCn => "已指定",
                    Lang::En => "Custom",
                    Lang::Ko => "수동",
                    Lang::Ja => "手動",
                },
            };
            match lang {
                Lang::ZhTw => format!("已偵測 FM27 ({src})"),
                Lang::ZhCn => format!("已检测到 FM27 ({src})"),
                Lang::En => format!("FM27 Detected ({src})"),
                Lang::Ko => format!("FM27 감지됨 ({src})"),
                Lang::Ja => format!("FM27 検出済 ({src})"),
            }
        }
        None => match lang {
            Lang::ZhTw => "點此指定 FM27 路徑",
            Lang::ZhCn => "点此指定 FM27 路径",
            Lang::En => "Click to locate FM27",
            Lang::Ko => "FM27 경로 지정",
            Lang::Ja => "FM27 フォルダを指定",
        }
        .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_tuner_core::{StarFlairMode, StarTierRule};

    #[test]
    fn status_appends_custom_star_settings_after_the_scope() {
        let mut sf = StarFlairConfig::default();
        sf.t2.min_ca = 160;
        let line = status_line(&StatusInputs {
            star: &sf,
            scope: MatchScope::WatchedOnly,
            ..status(Lang::ZhTw)
        });
        assert!(line.ends_with("僅觀看比賽 · 明星加成：關閉（分檔已自訂，開啟後才生效）"), "{line}");
        sf.mode = StarFlairMode::PlanBAuto;
        let line = status_line(&StatusInputs { star: &sf, ..status(Lang::En) });
        assert!(line.ends_with(" · Star Boost: Beyond Cap"), "{line}");
    }

    fn status(lang: Lang) -> StatusInputs<'static> {
        StatusInputs {
            star: &StarFlairConfig {
                mode: StarFlairMode::Off,
                t1: StarTierRule::DEFAULT_T1,
                t2: StarTierRule::DEFAULT_T2,
                t3: StarTierRule::DEFAULT_T3,
            },
            lang,
            profile_name: None,
            profile_edited: false,
            mod_off: false,
            dirty: false,
            has_deployed_or_exported: true,
            channels: 2,
            rules: 7,
            scope: MatchScope::All,
        }
    }

    #[test]
    fn status_prefixes_and_counts_in_five_languages() {
        for (lang, counts, prefixes) in [
            (
                Lang::ZhTw,
                "2 個通道、7 條規則",
                [
                    "方案「A」（已修改）",
                    "方案「A」",
                    "已選原版關閉（尚未套用至 FM27）",
                    "有變更尚未匯出",
                    "尚未套用至 FM27",
                    "模組停用（levers.cfg 為空）",
                    "levers.cfg 已是最新",
                ],
            ),
            (
                Lang::ZhCn,
                "2 个通道、7 条规则",
                [
                    "方案“A”（已修改）",
                    "方案“A”",
                    "已选原版关闭（尚未应用至 FM27）",
                    "有变更尚未导出",
                    "尚未应用至 FM27",
                    "Mod 已停用（levers.cfg 为空）",
                    "levers.cfg 已是最新",
                ],
            ),
            (
                Lang::En,
                "2 channels, 7 rules",
                [
                    "Profile \"A\" (edited)",
                    "Profile \"A\"",
                    "Mod off selected (not applied to FM27 yet)",
                    "Unsaved changes",
                    "Not applied to FM27 yet",
                    "Mod off (empty levers.cfg)",
                    "levers.cfg up to date",
                ],
            ),
            (
                Lang::Ko,
                "2개 채널, 7개 규칙",
                [
                    "프리셋 \"A\" (수정됨)",
                    "프리셋 \"A\"",
                    "모드 끄기 선택됨 (FM27 미적용)",
                    "내보내지 않은 변경 있음",
                    "FM27에 적용 전",
                    "Mod 비활성화 (levers.cfg 비어 있음)",
                    "levers.cfg 최신 상태",
                ],
            ),
            (
                Lang::Ja,
                "2ch・7ルール",
                [
                    "プリセット「A」（編集済）",
                    "プリセット「A」",
                    "Mod オフ選択中（FM27 未反映）",
                    "未出力の変更あり",
                    "FM27 未反映",
                    "Mod オフ（空の levers.cfg）",
                    "levers.cfg 最新",
                ],
            ),
        ] {
            let cases = [
                StatusInputs {
                    profile_name: Some("A"),
                    profile_edited: true,
                    ..status(lang)
                },
                StatusInputs {
                    profile_name: Some("A"),
                    ..status(lang)
                },
                StatusInputs {
                    mod_off: true,
                    dirty: true,
                    ..status(lang)
                },
                StatusInputs {
                    dirty: true,
                    has_deployed_or_exported: false,
                    ..status(lang)
                },
                StatusInputs {
                    mod_off: true,
                    has_deployed_or_exported: false,
                    ..status(lang)
                },
                StatusInputs {
                    mod_off: true,
                    ..status(lang)
                },
                status(lang),
            ];
            assert_eq!(
                cases.each_ref().map(status_line),
                prefixes.map(|p| format!("{p} · {counts}"))
            );
        }
    }

    #[test]
    fn watched_badge_precedes_export_note_and_needs_channels() {
        let expected = [
            "方案「A」 · 2 個通道、7 條規則 · 僅觀看比賽 · 尚未匯出",
            "方案“A” · 2 个通道、7 条规则 · 仅观看比赛 · 尚未导出",
            "Profile \"A\" · 2 channels, 7 rules · Watched Only · not exported",
            "프리셋 \"A\" · 2개 채널, 7개 규칙 · 관전만 · 내보내기 전",
            "プリセット「A」 · 2ch・7ルール · 観戦のみ · 未出力",
        ];
        for (lang, line) in Lang::ALL.into_iter().zip(expected) {
            let input = StatusInputs {
                profile_name: Some("A"),
                dirty: true,
                mod_off: true,
                scope: MatchScope::WatchedOnly,
                ..status(lang)
            };
            assert_eq!(status_line(&input), line);
        }
        let empty = StatusInputs {
            channels: 0,
            rules: 0,
            scope: MatchScope::WatchedOnly,
            ..status(Lang::En)
        };
        assert_eq!(
            status_line(&empty),
            "levers.cfg up to date · 0 channels, 0 rules"
        );
    }

    #[test]
    fn fm27_detection_badges_in_five_languages() {
        use Fm27DetectSource::*;
        let sources = [
            Some(Steam),
            Some(Epic),
            Some(Xbox),
            Some(DriveScan),
            Some(Manual),
            None,
        ];
        let expected = [
            [
                "已偵測 FM27 (Steam)",
                "已偵測 FM27 (Epic)",
                "已偵測 FM27 (Xbox)",
                "已偵測 FM27 (本機)",
                "已偵測 FM27 (已指定)",
                "點此指定 FM27 路徑",
            ],
            [
                "已检测到 FM27 (Steam)",
                "已检测到 FM27 (Epic)",
                "已检测到 FM27 (Xbox)",
                "已检测到 FM27 (本机)",
                "已检测到 FM27 (已指定)",
                "点此指定 FM27 路径",
            ],
            [
                "FM27 Detected (Steam)",
                "FM27 Detected (Epic)",
                "FM27 Detected (Xbox)",
                "FM27 Detected (Local)",
                "FM27 Detected (Custom)",
                "Click to locate FM27",
            ],
            [
                "FM27 감지됨 (Steam)",
                "FM27 감지됨 (Epic)",
                "FM27 감지됨 (Xbox)",
                "FM27 감지됨 (로컬)",
                "FM27 감지됨 (수동)",
                "FM27 경로 지정",
            ],
            [
                "FM27 検出済 (Steam)",
                "FM27 検出済 (Epic)",
                "FM27 検出済 (Xbox)",
                "FM27 検出済 (ローカル)",
                "FM27 検出済 (手動)",
                "FM27 フォルダを指定",
            ],
        ];
        for (lang, badges) in Lang::ALL.into_iter().zip(expected) {
            assert_eq!(sources.map(|source| fm27_badge_text(source, lang)), badges);
        }
    }

    #[test]
    fn english_status_line_uses_singular_and_plural_counts() {
        let star = StarFlairConfig::default();
        let base = StatusInputs {
            star: &star,
            lang: Lang::En,
            profile_name: None,
            profile_edited: false,
            mod_off: false,
            dirty: false,
            has_deployed_or_exported: true,
            channels: 1,
            rules: 1,
            scope: MatchScope::All,
        };
        assert_eq!(status_line(&base), "levers.cfg up to date · 1 channel, 1 rule");
        let zero = StatusInputs { channels: 0, rules: 1, ..base };
        assert_eq!(status_line(&zero), "levers.cfg up to date · 0 channels, 1 rule");
        let unsynced_prof = StatusInputs {
            profile_name: Some("P"),
            dirty: false,
            has_deployed_or_exported: false,
            ..status(Lang::En)
        };
        assert!(status_line(&unsynced_prof).contains("not exported"));
        let synced_prof = StatusInputs {
            profile_name: Some("P"),
            dirty: false,
            has_deployed_or_exported: true,
            ..status(Lang::En)
        };
        assert!(!status_line(&synced_prof).contains("not exported"));
    }
}
