use crate::star_flair::{MAX_STAR_ABILITY, MAX_STAR_REPUTATION};
use crate::vocab::{self, GameTerm, Mechanic};
use crate::Lang;

pub use crate::star_flair::StarParseError;

fn field_name(field: &'static str, lang: Lang) -> &'static str {
    match field {
        "min_ca" => vocab::game_term(GameTerm::CurrentAbility, lang),
        "min_rep" => vocab::game_term(GameTerm::CurrentReputation, lang),
        "min_vflair" => vocab::game_term(GameTerm::Flair, lang),
        "min_vtech" => vocab::game_term(GameTerm::Technique, lang),
        "flair_floor" => vocab::mechanic_name(Mechanic::BaseFlairFloor, lang),
        "plan_b_eff" => vocab::mechanic_name(Mechanic::LiveFlairTarget, lang),
        _ => field,
    }
}

fn range_message(lang: Lang, field: &'static str, value: i64, max: i32) -> String {
    let name = field_name(field, lang);
    match lang {
        Lang::ZhTw => format!("{name}為 {value}，必須介於 0 至 {max}。"),
        Lang::ZhCn => format!("{name}为 {value}，必须在 0 到 {max} 之间。"),
        Lang::En => format!("{name} is {value}. Enter a value from 0 to {max}."),
        Lang::Ko => format!("{name} 값이 {value}입니다. 0에서 {max} 사이의 값을 입력하세요."),
        Lang::Ja => format!("{name}の値は{value}です。0から{max}までの値を入力してください。"),
    }
}

impl StarParseError {
    /// Formats a strict import diagnostic with the original one-based line number.
    pub fn message(&self, line_no: usize, lang: Lang) -> String {
        let msg = match self {
            Self::BadModeArity => [
                "明星模式需要一個值。",
                "明星模式需要一个值。",
                "Star mode requires exactly one value.",
                "스타 모드에는 값이 하나 필요합니다.",
                "スターモードには値を1つ指定してください。",
            ][lang as usize].to_owned(),
            Self::BadArity => [
                "每個星等需要 9 個值，請檢查星等、條件、加成與球員習慣。",
                "每个星级需要 9 个值，请检查星级、条件、加成和球员习惯。",
                "A star tier requires 9 values. Check the tier, requirements, boosts and player traits.",
                "스타 등급에는 값이 9개 필요합니다. 등급, 조건, 부스트와 선수 특성을 확인하세요.",
                "スターの各ランクには9つの値が必要です。ランク、条件、ブースト、選手の特徴を確認してください。",
            ][lang as usize].to_owned(),
            Self::UnknownMode(value) => match lang {
                Lang::ZhTw => format!("無法辨識的明星模式「{value}」。"),
                Lang::ZhCn => format!("无法识别的明星模式“{value}”。"),
                Lang::En => format!("Unknown star mode \"{value}\"."),
                Lang::Ko => format!("알 수 없는 스타 모드입니다: \"{value}\"."),
                Lang::Ja => format!("不明なスターモード「{value}」です。"),
            },
            Self::InvalidTier(value) => tier_message(lang, value),
            Self::TierOutOfRange(n) => tier_message(lang, &n.to_string()),
            Self::InvalidNumber { field, value } => {
                let name = field_name(field, lang);
                match lang {
                    Lang::ZhTw => format!("{name}的值「{value}」無效，請輸入範圍內的整數。"),
                    Lang::ZhCn => format!("{name}的值“{value}”无效，请输入范围内的整数。"),
                    Lang::En => format!("Invalid {name} value \"{value}\". Enter an integer within range."),
                    Lang::Ko => format!("{name} 값(\"{value}\")이 잘못되었습니다. 범위 안의 정수를 입력하세요."),
                    Lang::Ja => format!("{name}の値「{value}」は無効です。範囲内の整数を入力してください。"),
                }
            }
            Self::MinCaOutOfRange(n) => range_message(lang, "min_ca", (*n).into(), MAX_STAR_ABILITY.into()),
            Self::MinRepOutOfRange(n) => range_message(lang, "min_rep", (*n).into(), MAX_STAR_REPUTATION.into()),
            Self::BadComparator(value) => match lang {
                Lang::ZhTw => format!("能力／聲望條件「{value}」無效，請填 and 或 or。"),
                Lang::ZhCn => format!("能力／声望条件“{value}”无效，请填 and 或 or。"),
                Lang::En => format!("Invalid CA / Rep rule \"{value}\". Use \"and\" or \"or\"."),
                Lang::Ko => format!("능력 / 명성 조건(\"{value}\")이 잘못되었습니다. and 또는 or 중 하나를 입력하세요."),
                Lang::Ja => format!("能力／評価の条件「{value}」は無効です。and または or を指定してください。"),
            },
            Self::RawOutOfRange { field, value, max } => range_message(lang, field, *value, *max),
            Self::UnknownPpmToken(value) => match lang {
                Lang::ZhTw => format!("這個星等的設定含有無法辨識的球員習慣「{value}」。"),
                Lang::ZhCn => format!("这个星级的设置含有无法识别的球员习惯“{value}”。"),
                Lang::En => format!("The star tier contains an unknown player trait \"{value}\"."),
                Lang::Ko => format!("스타 등급에 알 수 없는 선수 특성(\"{value}\")이 포함되어 있습니다."),
                Lang::Ja => format!("このランクの設定に不明な選手の特徴「{value}」が含まれています。"),
            },
        };
        match lang {
            Lang::ZhTw | Lang::ZhCn => format!("第 {line_no} 行：{msg}"),
            Lang::En => format!("Line {line_no}: {msg}"),
            Lang::Ko => format!("{line_no}번째 줄: {msg}"),
            Lang::Ja => format!("{line_no}行目：{msg}"),
        }
    }
}

fn tier_message(lang: Lang, value: &str) -> String {
    match lang {
        Lang::ZhTw => format!("星等「{value}」無效，請填 1、2 或 3。"),
        Lang::ZhCn => format!("星级“{value}”无效，请填 1、2 或 3。"),
        Lang::En => format!("Invalid star tier \"{value}\". Use 1, 2 or 3."),
        Lang::Ko => {
            format!("스타 등급(\"{value}\")이 잘못되었습니다. 1, 2, 3 중 하나를 입력하세요.")
        }
        Lang::Ja => format!("ランク「{value}」は無効です。1、2、3のいずれかを指定してください。"),
    }
}

#[cfg(test)]
mod tests {
    use crate::lang::test_support::{assert_localized, assert_traditional_zh_tw};
    use crate::{Lang, LeverConfig};

    #[test]
    fn strict_star_errors_preserve_line_and_value_in_every_language() {
        let text = "# comment\nstar_flair_mode weird\nstar_flair_tier 4 170 8200 and 88 85 98 90 none\nstar_flair_tier 1 201 6700 or 75 75 80 45 none";
        for (lang, prefix, line, unknown, tier, ca) in [
            (Lang::ZhTw, "第 ", " 行：", "無法辨識", "星等", "當前能力"),
            (Lang::ZhCn, "第 ", " 行：", "无法识别", "星级", "当前能力"),
            (
                Lang::En,
                "Line ",
                ": ",
                "Unknown",
                "tier",
                "Current Ability",
            ),
            (Lang::Ko, "", "번째 줄: ", "알 수 없는", "등급", "현재 능력"),
            (Lang::Ja, "", "行目：", "不明", "ランク", "現在の能力"),
        ] {
            let errors = LeverConfig::parse_strict_lang(text, lang).unwrap_err();
            assert_eq!(errors.len(), 3);
            for (i, (term, value)) in [(unknown, "weird"), (tier, "4"), (ca, "201")]
                .iter()
                .enumerate()
            {
                let msg = &errors[i];
                assert!(
                    msg.starts_with(&format!("{prefix}{}{line}", i + 2)),
                    "{msg}"
                );
                assert!(msg.contains(term) && msg.contains(value), "{lang:?} {msg}");
            }
            assert!(errors[2].contains("200"));
        }
    }

    #[test]
    fn star_numeric_errors_name_the_rejected_field_and_its_limit() {
        use crate::vocab::{self, GameTerm, Mechanic};
        for lang in Lang::ALL {
            for (col, bad, expected, maximum) in [
                (
                    2,
                    "201",
                    vocab::game_term(GameTerm::CurrentAbility, lang),
                    "200",
                ),
                (
                    3,
                    "10001",
                    vocab::game_term(GameTerm::CurrentReputation, lang),
                    "10000",
                ),
                (5, "101", vocab::game_term(GameTerm::Flair, lang), "100"),
                (6, "101", vocab::game_term(GameTerm::Technique, lang), "100"),
                (
                    7,
                    "101",
                    vocab::mechanic_name(Mechanic::BaseFlairFloor, lang),
                    "100",
                ),
                (
                    8,
                    "-1",
                    vocab::mechanic_name(Mechanic::LiveFlairTarget, lang),
                    "100",
                ),
            ] {
                let mut parts = [
                    "star_flair_tier",
                    "2",
                    "158",
                    "7200",
                    "and",
                    "82",
                    "80",
                    "88",
                    "65",
                    "none",
                ];
                parts[col] = bad;
                let errors = LeverConfig::parse_strict_lang(&parts.join(" "), lang).unwrap_err();
                let msg = &errors[0];
                assert!(
                    msg.contains(expected) && msg.contains(bad) && msg.contains(maximum),
                    "{msg}"
                );
                parts[col] = "oops";
                let errors = LeverConfig::parse_strict_lang(&parts.join(" "), lang).unwrap_err();
                assert!(
                    errors[0].contains(expected) && errors[0].contains("oops"),
                    "{}",
                    errors[0]
                );
            }
        }
    }

    #[test]
    fn raw_range_error_reports_the_limit_used_by_the_parser() {
        let error = super::StarParseError::RawOutOfRange {
            field: "min_vtech",
            value: 101,
            max: 97,
        };
        for lang in Lang::ALL {
            assert!(error.message(1, lang).contains("97"));
        }
    }

    #[test]
    fn unknown_trait_preserves_only_the_offending_spelling_in_every_language() {
        let input = "star_flair_tier 2 158 7200 and 82 80 88 65 PMtt,BadTrait,PMoo";
        assert_localized(input, |lang| {
            let errors = LeverConfig::parse_strict_lang(input, lang).unwrap_err();
            let msg = &errors[0];
            assert!(msg.contains("BadTrait"), "{msg}");
            assert!(!msg.contains("PMtt") && !msg.contains("PMoo"));
            msg.clone()
        });
    }

    #[test]
    fn strict_star_diagnostics_cover_every_failure_without_internal_names() {
        let mut inputs = vec![
            "star_flair_mode".to_owned(),
            "star_flair_mode weird".into(),
            "star_flair_tier 1".into(),
        ];
        for (col, bad) in [
            (1, "x"),
            (1, "4"),
            (2, "x"),
            (2, "201"),
            (3, "x"),
            (3, "10001"),
            (4, "xor"),
            (5, "x"),
            (5, "101"),
            (6, "x"),
            (6, "101"),
            (7, "x"),
            (7, "101"),
            (8, "x"),
            (8, "-1"),
            (8, "101"),
            (9, "PMtt,PMxx"),
        ] {
            let mut parts = [
                "star_flair_tier",
                "1",
                "145",
                "6500",
                "or",
                "75",
                "75",
                "80",
                "45",
                "none",
            ];
            parts[col] = bad;
            inputs.push(parts.join(" "));
        }
        for input in inputs {
            assert_localized(&input, |lang| {
                let errors = LeverConfig::parse_strict_lang(&input, lang).unwrap_err();
                assert_eq!(errors.len(), 1);
                let msg = &errors[0];
                assert_eq!(msg.matches("PMxx").count(), usize::from(input.ends_with("PMxx")));
                let diagnostic = msg.replacen("PMxx", "", 1);
                for keyword in [
                    "plan_",
                    "PM",
                    "pmxx",
                    "PPM",
                    "bit ",
                    "Flair_rolled",
                    "0x",
                    "明星分檔",
                    "明星分档",
                ] {
                    assert!(!diagnostic.contains(keyword), "{msg}");
                }
                if lang == Lang::ZhTw {
                    assert_traditional_zh_tw(&input, msg);
                    assert!(
                        !msg.contains("Line ") && !msg.contains("out of range"),
                        "{msg}"
                    );
                }
                msg.clone()
            });
        }
    }

    #[test]
    fn strict_star_diagnostics_follow_zh_cn_ko_ja_grammar_and_batchim_rules() {
        let range_err = LeverConfig::parse_strict_lang(
            "star_flair_tier 1 201 6500 or 75 75 80 45 none",
            Lang::ZhCn,
        )
        .unwrap_err();
        assert!(range_err[0].contains("之间"), "{}", range_err[0]);

        for bad_line in [
            "star_flair_mode weird",
            "star_flair_tier 4 145 6500 or 75 75 80 45 none",
            "star_flair_tier 1 oops 6500 or 75 75 80 45 none",
            "star_flair_tier 1 145 6500 xor 75 75 80 45 none",
            "star_flair_tier 1 145 6500 or 75 75 80 45 BadTrait",
        ] {
            let ko = LeverConfig::parse_strict_lang(bad_line, Lang::Ko).unwrap_err();
            assert!(!ko[0].contains("\"이"), "{bad_line} -> {}", ko[0]);
        }
        let ko_mode = LeverConfig::parse_strict_lang("star_flair_mode weird", Lang::Ko).unwrap_err();
        assert!(ko_mode[0].contains("입니다"), "{}", ko_mode[0]);

        let ja_arity = LeverConfig::parse_strict_lang("star_flair_tier 1", Lang::Ja).unwrap_err();
        assert!(ja_arity[0].contains("各ランク"), "{}", ja_arity[0]);
    }
}
