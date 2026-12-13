use crate::compare_desk::CompareDesk;
use crate::hero_desk::HeroDesk;
use crate::star_desk::StarDesk;
use crate::star_text::star_change_count;
use fm27_tuner_core::LeverConfig;

/// Counts scope, mode and changed tiers for workbench, import and profile summaries.
pub fn setting_change_count(a: &LeverConfig, b: &LeverConfig) -> usize {
    usize::from(a.scope != b.scope) + star_change_count(&a.star_flair, &b.star_flair)
}

/// Workspaces in sidebar and Ctrl shortcut order.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Workspace {
    #[default]
    Attr,
    Star,
    Hero,
}

impl Workspace {
    /// The three destinations in keyboard shortcut order.
    pub const ALL: [Self; 3] = [Self::Attr, Self::Star, Self::Hero];

    /// Resolves the exact Ctrl+1, Ctrl+2 and Ctrl+3 shortcuts.
    pub fn from_ctrl_digit(key: &str) -> Option<Self> {
        match key {
            "1" => Some(Self::Attr),
            "2" => Some(Self::Star),
            "3" => Some(Self::Hero),
            _ => None,
        }
    }
}

/// Switching workspaces leaves the desk's selection and drafts intact.
#[derive(Default)]
pub struct Workspaces {
    pub active: Workspace,
    pub star: StarDesk,
    pub hero: HeroDesk,
    pub compare: CompareDesk,
    pub hold_gen: u64,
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
    fn ctrl_digits_keep_star_selection_and_drafts() {
        let mut ws = Workspaces::default();
        assert_eq!(ws.active, Workspace::Attr);
        assert_eq!(
            Workspace::ALL,
            [Workspace::Attr, Workspace::Star, Workspace::Hero]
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
        ] {
            ws.active = Workspace::from_ctrl_digit(digit).unwrap();
            assert_eq!(ws.active, workspace);
        }
        assert_eq!(Workspace::from_ctrl_digit("0"), None);
        assert_eq!(Workspace::from_ctrl_digit("12"), None);
        assert_eq!(ws.star.selected(), Some(cell));
        assert_eq!(ws.star.draft_text(cell), Some("210"));
    }
}
