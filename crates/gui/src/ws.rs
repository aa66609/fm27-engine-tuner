use crate::anim_desk::AnimDesk;
use crate::compare_desk::CompareDesk;
use crate::hero_desk::HeroDesk;
use crate::sandbox_desk::SandboxDesk;
use crate::stage3d_host::Stage3dHost;
use crate::star_desk::StarDesk;
use crate::star_text::star_change_count;
use fm27_sandbox::patch::{BackupStatus, SianimDiskStatus, SianimPatchConfig};
use fm27_tuner_core::{Lang, LeverConfig};
use std::cell::RefCell;
use std::rc::Rc;

/// Counts scope, mode and changed tiers for workbench, import and profile summaries.
pub fn setting_change_count(a: &LeverConfig, b: &LeverConfig) -> usize {
    usize::from(a.scope != b.scope) + star_change_count(&a.star_flair, &b.star_flair)
}

/// Workspaces in top navigation and Ctrl+1..5 shortcut order.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Workspace {
    #[default]
    Attr,
    Star,
    Hero,
    Sandbox,
    AnimLib,
}

impl Workspace {
    /// The five destinations in keyboard shortcut order.
    pub const ALL: [Self; 5] = [
        Self::Attr,
        Self::Star,
        Self::Hero,
        Self::Sandbox,
        Self::AnimLib,
    ];

    /// Resolves the exact Ctrl+1 through Ctrl+5 shortcuts.
    pub fn from_ctrl_digit(key: &str) -> Option<Self> {
        match key {
            "1" => Some(Self::Attr),
            "2" => Some(Self::Star),
            "3" => Some(Self::Hero),
            "4" => Some(Self::Sandbox),
            "5" => Some(Self::AnimLib),
            _ => None,
        }
    }

    /// 1-based Ctrl shortcut digit (`1..=5`).
    pub fn ctrl_digit(self) -> u8 {
        match self {
            Self::Attr => 1,
            Self::Star => 2,
            Self::Hero => 3,
            Self::Sandbox => 4,
            Self::AnimLib => 5,
        }
    }
}

/// Switching workspaces leaves each desk's selection and drafts intact.
#[derive(Default)]
pub struct Workspaces {
    pub active: Workspace,
    pub star: StarDesk,
    pub hero: HeroDesk,
    pub compare: CompareDesk,
    pub sandbox: SandboxDesk,
    pub anim: AnimDesk,
    pub stage3d: Rc<RefCell<Stage3dHost>>,
    pub sianim_patch: SianimPatchConfig,
    pub hold_gen: u64,
}

/// Returns `true` when disk `sianim` and vanilla backup state allow opt-in patching without aborting.
pub(crate) fn is_sianim_preflight_ready(disk: &SianimDiskStatus, backup: &BackupStatus) -> bool {
    !matches!(backup, BackupStatus::Corrupted { .. })
        && matches!(
            disk,
            SianimDiskStatus::Vanilla2720 | SianimDiskStatus::PatchedByTuner { backup_valid: true, .. }
        )
}

/// Formats a neutral 5-language warning when main config succeeded but optional `sianim` patching failed.
pub(crate) fn partial_sianim_deploy_warning(lang: Lang, err: &str) -> String {
    match lang {
        Lang::ZhTw => format!("主設定檔已寫入，但選用動作檔補丁未能完成套用：{err}"),
        Lang::ZhCn => format!("主配置文件已写入，但可选动作文件补丁未能完成应用：{err}"),
        Lang::En => format!("Main configuration was written, but the optional sianim patch failed: {err}"),
        Lang::Ko => format!("기본 설정은 저장되었으나 선택적 동작 파일 패치에 실패했습니다: {err}"),
        Lang::Ja => format!("メイン設定は書き込まれましたが、任意の動作ファイルパッチに失敗しました：{err}"),
    }
}

/// Parses and commits `EditTarget::SandboxSeed` on blur/Esc/tab-switch, returning `true` if the seed changed.
pub(crate) fn finalize_sandbox_seed_edit(desk: &mut SandboxDesk, raw: &str) -> bool {
    let prev = desk.run.seed;
    desk.run.parse_and_set_seed(raw);
    desk.run.seed != prev
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::star_desk::{CellRef, CellTier, StarField};

    #[test]
    fn setting_counts_include_scope_mode_and_each_changed_tier_once() {
        use fm27_tuner_core::{LeverConfig, MatchScope, StarFlairMode};
        let base = LeverConfig::balanced();
        let mut edited = base.clone();
        edited.star_flair.t2.min_ca = 160;
        edited.star_flair.t2.min_reputation = 7700;
        edited.star_flair.t3.min_ca = 175;
        assert_eq!(setting_change_count(&edited, &base), 2);
        edited.scope = MatchScope::WatchedOnly;
        edited.star_flair.mode = StarFlairMode::VanillaCap;
        assert_eq!(setting_change_count(&edited, &base), 4);
    }

    #[test]
    fn ctrl_digits_cover_five_workspaces_and_keep_star_selection_and_drafts() {
        let mut ws = Workspaces::default();
        assert_eq!(ws.active, Workspace::Attr);
        assert_eq!(
            Workspace::ALL,
            [
                Workspace::Attr,
                Workspace::Star,
                Workspace::Hero,
                Workspace::Sandbox,
                Workspace::AnimLib,
            ]
        );
        let cell = CellRef {
            tier: CellTier::Two,
            field: StarField::MinCa,
        };
        ws.star.select(cell);
        ws.star.edit_draft(cell, "210");
        for (digit, workspace) in [
            ("1", Workspace::Attr),
            ("2", Workspace::Star),
            ("3", Workspace::Hero),
            ("4", Workspace::Sandbox),
            ("5", Workspace::AnimLib),
        ] {
            ws.active = Workspace::from_ctrl_digit(digit).unwrap();
            assert_eq!(ws.active, workspace);
            assert_eq!(workspace.ctrl_digit().to_string(), digit);
        }
        assert_eq!(Workspace::from_ctrl_digit("0"), None);
        assert_eq!(Workspace::from_ctrl_digit("6"), None);
        assert_eq!(Workspace::from_ctrl_digit("12"), None);
        assert_eq!(ws.star.selected(), Some(cell));
        assert_eq!(ws.star.draft_text(cell), Some("210"));
    }

    #[test]
    fn sianim_preflight_partial_warning_and_seed_finalize_behave_safely() {
        let valid_bak = BackupStatus::Valid { created_utc: None, pack_sha256: "abc".into() };
        let corrupt_bak = BackupStatus::Corrupted { reason: "bad sha".into() };
        assert!(is_sianim_preflight_ready(&SianimDiskStatus::Vanilla2720, &BackupStatus::Absent));
        assert!(is_sianim_preflight_ready(&SianimDiskStatus::Vanilla2720, &valid_bak));
        assert!(is_sianim_preflight_ready(
            &SianimDiskStatus::PatchedByTuner { backup_valid: true, patched_clips: vec![5098] },
            &valid_bak,
        ));
        assert!(!is_sianim_preflight_ready(&SianimDiskStatus::Vanilla2720, &corrupt_bak));
        assert!(!is_sianim_preflight_ready(&SianimDiskStatus::CodeSignedReadOnly, &BackupStatus::Absent));
        assert!(!is_sianim_preflight_ready(&SianimDiskStatus::MissingSianim, &BackupStatus::Absent));
        assert!(!is_sianim_preflight_ready(
            &SianimDiskStatus::UnsupportedVersionLocked { observed_sha256: "deadbeef".into() },
            &BackupStatus::Absent,
        ));
        assert!(!is_sianim_preflight_ready(
            &SianimDiskStatus::PatchedByTuner { backup_valid: false, patched_clips: vec![5098] },
            &BackupStatus::Absent,
        ));
        let forbidden_claims = ["was rolled back", "已回復", "已回滚", "롤백되었습니다", "ロールバックされました"];
        for lang in Lang::ALL {
            let msg = partial_sianim_deploy_warning(lang, "Rollback incomplete: unrecovered pack.cat");
            assert!(msg.contains("Rollback incomplete: unrecovered pack.cat") && !msg.contains("plan_"), "{lang:?}: {msg}");
            for claim in forbidden_claims {
                assert!(!msg.contains(claim), "false rollback claim {claim:?} in {lang:?}: {msg}");
            }
            if lang == Lang::ZhTw {
                for bad in fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                    assert!(!msg.contains(bad), "simplified {bad} in {msg}");
                }
            }
        }
        let mut desk = SandboxDesk::default();
        let initial = desk.run.seed;
        assert!(!finalize_sandbox_seed_edit(&mut desk, &format!("{initial:08X}")));
        assert!(finalize_sandbox_seed_edit(&mut desk, "1A2B3C4D"));
        assert_eq!(desk.run.seed, 0x1A2B_3C4D);
        assert_eq!(desk.run.seed_input, "1A2B3C4D");
        assert!(!finalize_sandbox_seed_edit(&mut desk, "not_hex!!"));
        assert_eq!(desk.run.seed, 0x1A2B_3C4D);
        assert_eq!(desk.run.seed_input, "1A2B3C4D");
    }
}
