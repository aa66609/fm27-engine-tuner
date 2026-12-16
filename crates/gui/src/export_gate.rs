use crate::deploy_text::{DeployText, text};
use crate::star_desk::{DraftError, StarDesk};
use crate::star_text::star_draft_err;
use anyhow::{Result, bail};
use fm27_tuner_core::{Lang, LeverConfig, MatchScope};
use std::path::{Component, Path, PathBuf};

pub enum ExportKind<'a> {
    Config,
    Share,
    Zip(Option<&'a Path>),
}

pub(crate) fn normalized(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy().to_lowercase();
    let raw = raw.replacen(r"\\?\unc\", r"\\", 1);
    let path = Path::new(raw.strip_prefix(r"\\?\").unwrap_or(&raw));
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => { result.pop(); }
            Component::Normal(name) => result.push(name.to_string_lossy().trim_end_matches(['.', ' '])),
            _ => result.push(component),
        }
    }
    result
}

fn reserved(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|name| name.to_str()),
        Some(
            "heroes.cfg"
                | "heroes.cfg.tmp"
                | "heroes.cfg.bak"
                | "heroes.cfg.lock"
                | "fm27enginetuner.optc_cache.bin"
                | "fm27enginetuner.optc_cache.bin.tmp"
                | "fm27enginetuner.optc_cache.bin.lock"
        )
    )
}

pub fn check_export_target(path: &Path, kind: ExportKind<'_>, lang: Lang) -> Result<()> {
    let target = normalized(path);
    if reserved(&target)
        || matches!(kind, ExportKind::Config) && reserved(&target.with_extension("cfg.tmp"))
    {
        bail!("{}", text(DeployText::ProtectedTarget, lang));
    }
    if let ExportKind::Zip(plugin) = kind
        && (plugin.is_some_and(|dir| target.starts_with(normalized(dir)))
            || target.ancestors().any(|dir| dir.ends_with("bepinex/plugins/fm27enginetuner")))
    {
        bail!("{}", text(DeployText::PluginTarget, lang));
    }
    Ok(())
}

/// Draft and core diagnostics in the order shown on export.
#[derive(Debug, PartialEq, Eq)]
pub struct GateReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl GateReport {
    /// Warnings alone never prevent an export.
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// Validates the settings about to be exported, including pending tier edits.
pub fn export_report(cfg: &LeverConfig, star: &StarDesk, lang: Lang) -> GateReport {
    report_for(cfg, star.draft_errors(&cfg.star_flair), lang)
}

pub fn star_warnings(cfg: &LeverConfig, lang: Lang) -> Vec<String> {
    let mut warnings = Vec::new();
    cfg.star_flair.validate_lang(lang, &mut Vec::new(), &mut warnings);
    warnings
}

/// Stages edits and the requested scope for validation before the caller records undo.
pub fn prepare_output(
    current: &LeverConfig,
    star: &mut StarDesk,
    scope: Option<MatchScope>,
    lang: Lang,
) -> (LeverConfig, GateReport) {
    let mut cfg = current.clone();
    cfg.scope = scope.unwrap_or(current.scope);
    let errors = star.commit_valid_drafts(&mut cfg.star_flair);
    let report = report_for(&cfg, errors, lang);
    (cfg, report)
}

fn report_for(cfg: &LeverConfig, drafts: Vec<DraftError>, lang: Lang) -> GateReport {
    let report = cfg.validate_lang(lang);
    let mut errors: Vec<_> = drafts.iter().map(|e| star_draft_err(e, lang)).collect();
    errors.extend(report.errors);
    GateReport {
        errors,
        warnings: report.warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::star_desk::{CellRef, CellTier, StarField};
    use fm27_tuner_core::{PPM_BIT_PMRO, StarFlairMode};

    #[test]
    fn star_warnings_keep_tier_order_and_exclude_attribute_warnings() {
        let mut cfg = LeverConfig::parse_strict("remap 38 2.25 -75.0 -55 127\n").unwrap();
        cfg.star_flair.t1.ppm_mask |= PPM_BIT_PMRO;
        cfg.star_flair.t3.ppm_mask |= PPM_BIT_PMRO;
        for lang in Lang::ALL {
            cfg.star_flair.mode = StarFlairMode::Off;
            assert_eq!(cfg.validate_lang(lang).warnings.len(), 1);
            assert!(star_warnings(&cfg, lang).is_empty());
            cfg.star_flair.mode = StarFlairMode::BeyondCap;
            let all = cfg.validate_lang(lang).warnings;
            assert_eq!(all.len(), 3);
            assert_eq!(star_warnings(&cfg, lang), all[1..]);
        }
    }

    #[test]
    fn output_commits_valid_cells_and_blocks_until_the_remaining_error_is_fixed() {
        let mut cfg = LeverConfig::balanced();
        cfg.scope = MatchScope::WatchedOnly;
        let mut desk = StarDesk::default();
        let ca = CellRef { tier: CellTier::Two, field: StarField::MinCa };
        let rep = CellRef { tier: CellTier::Three, field: StarField::MinRep };
        assert_eq!(cfg.star_flair.t2.min_ca, 158);
        desk.edit_draft(ca, "160");
        desk.edit_draft(rep, "10001");
        let (cfg, report) = prepare_output(&cfg, &mut desk, None, Lang::En);
        assert_eq!(cfg.scope, MatchScope::WatchedOnly);
        assert_eq!(cfg.star_flair.t2.min_ca, 160);
        assert_eq!(desk.draft_text(ca), None);
        assert_eq!(desk.draft_text(rep), Some("10001"));
        assert_eq!(report.errors.len(), 1);
        assert!(report.errors[0].contains("10001"));
        let (deploy, blocked) = prepare_output(&cfg, &mut desk, Some(MatchScope::All), Lang::En);
        assert_eq!(deploy.star_flair, cfg.star_flair);
        assert!(blocked.has_errors());
        assert_eq!(blocked.errors, report.errors);
        assert_eq!(desk.draft_text(rep), Some("10001"));
        desk.edit_draft(rep, "8300");
        desk.edit_draft(ca, "161");
        let (output, report) = prepare_output(&cfg, &mut desk, Some(MatchScope::All), Lang::En);
        assert!(!report.has_errors());
        assert_eq!(cfg.scope, MatchScope::WatchedOnly);
        assert_eq!(desk.draft_text(rep), None);
        let saved = LeverConfig::parse_strict(&output.serialize()).unwrap();
        assert_eq!(saved.scope, MatchScope::All);
        assert_eq!(saved.star_flair.t3.min_reputation, 8300);
        assert_eq!(saved.star_flair.t2.min_ca, 161);
    }

    #[test]
    fn replacing_settings_discards_drafts_and_unblocks_output() {
        let mut desk = StarDesk::default();
        let cell = CellRef { tier: CellTier::Two, field: StarField::MinCa };
        desk.edit_draft(cell, "210");
        assert!(export_report(&LeverConfig::balanced(), &desk, Lang::En).has_errors());
        let loaded = LeverConfig::parse_strict("star_flair_mode vanilla_cap").unwrap();
        desk.clear_drafts();
        assert_eq!(desk.draft_text(cell), None);
        assert!(!export_report(&loaded, &desk, Lang::En).has_errors());
    }

    #[test]
    fn invalid_draft_precedes_core_errors_and_keeps_warnings_in_five_languages() {
        let mut cfg = LeverConfig::balanced();
        cfg.star_flair.mode = StarFlairMode::VanillaCap;
        cfg.star_flair.t1.ppm_mask = PPM_BIT_PMRO;
        cfg.star_flair.t3.min_ca = 201;
        let mut desk = StarDesk::default();
        for lang in Lang::ALL {
            let validation = cfg.validate_lang(lang);
            assert!(!validation.warnings.is_empty() && !validation.errors.is_empty());
            let baseline = export_report(&cfg, &desk, lang);
            assert_eq!(baseline.errors, validation.errors);
            assert_eq!(baseline.warnings, validation.warnings);
        }
        desk.edit_draft(
            CellRef {
                tier: CellTier::Three,
                field: StarField::MinRep,
            },
            "-1",
        );
        desk.edit_draft(
            CellRef {
                tier: CellTier::Two,
                field: StarField::MinCa,
            },
            "２１０",
        );
        for (lang, first) in [
            (
                Lang::ZhTw,
                "二星 最低當前能力：輸入 210，上限 200。這個輸入還沒有寫進設定，設定仍是 158。",
            ),
            (
                Lang::ZhCn,
                "二星 最低当前能力：输入 210，上限 200。这个输入还没有写入设置，设置仍是 158。",
            ),
            (
                Lang::En,
                "2-Star Min CA: you entered 210; the maximum is 200. It is not saved yet; the setting is still 158.",
            ),
            (
                Lang::Ko,
                "2성 최소 현재 능력: 입력값 210, 최댓값 200. 아직 저장되지 않아 설정값은 158입니다.",
            ),
            (
                Lang::Ja,
                "星2 最低現在能力：入力値は210、上限は200です。まだ設定に反映されていないため、設定値は158のままです。",
            ),
        ] {
            let report = export_report(&cfg, &desk, lang);
            let validation = cfg.validate_lang(lang);
            assert_eq!(report.errors[0], first);
            assert!(report.errors[1].contains("-1") && report.errors[1].contains("8200"));
            assert_eq!(report.errors[2..], validation.errors);
            assert_eq!(report.warnings, validation.warnings);
        }
    }

    #[test]
    fn a_single_invalid_draft_blocks_a_valid_config_until_corrected() {
        let cfg = LeverConfig::balanced();
        let cell = CellRef {
            tier: CellTier::Two,
            field: StarField::MinCa,
        };
        let mut desk = StarDesk::default();
        desk.edit_draft(cell, "{max}");
        let report = export_report(&cfg, &desk, Lang::ZhTw);
        assert!(report.has_errors());
        assert!(report.errors[0].contains("輸入 {max}，上限 200"));
        desk.edit_draft(cell, "160");
        assert!(!export_report(&cfg, &desk, Lang::ZhTw).has_errors());
    }
}
