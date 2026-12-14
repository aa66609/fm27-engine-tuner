use fm27_sandbox::sim::{PodVariant, SandboxWhatIfOverrides, ScenarioPreviewRow, scenario_presets};
use fm27_tuner_core::{HeroMode, HeroPresetKind, Lang};
use std::time::{Duration, Instant};

/// Auto-hide idle threshold for Theater bottom transport bar when playing.
pub const THEATER_IDLE_HIDE_MS: u64 = 2400;

/// Comparison mode between Left (`Vanilla FM27`) and Right (`Tuned`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ComparisonMode {
    #[default]
    SamePlayer,
    DualPlayerPk,
}

/// In-flight Sandbox What-If write to `HeroDesk` awaiting async settlement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingHeroWrite {
    Mode { mode: HeroMode, next_preset: Option<(u32, HeroPresetKind)> },
    Preset { uid: u32, preset: HeroPresetKind },
}

const WRITE_BACK_ARM_SECS: u64 = 3;

/// Snapshot of the write-back destination and edits confirmed by the first press.
pub struct ArmedWriteBack {
    pub armed_at: Instant,
    pub mode: ComparisonMode,
    pub uid: Option<u32>,
    pub overrides: SandboxWhatIfOverrides,
}

impl ArmedWriteBack {
    pub fn remaining_secs(
        &self, now: Instant, mode: ComparisonMode, uid: Option<u32>, overrides: &SandboxWhatIfOverrides,
    ) -> Option<u64> {
        if self.mode != mode || self.uid != uid || &self.overrides != overrides {
            return None;
        }
        let elapsed = now.saturating_duration_since(self.armed_at).as_secs();
        (elapsed < WRITE_BACK_ARM_SECS).then(|| WRITE_BACK_ARM_SECS - elapsed)
    }
}

/// Non-destructive What-If overrides and two-stage write-back confirmation.
pub struct SandboxWhatIfState {
    pub overrides: SandboxWhatIfOverrides, pub expanded: bool,
    pub is_watched_match: bool, pub armed_write_back: Option<ArmedWriteBack>,
    pub pending_hero: Option<PendingHeroWrite>,
}

impl Default for SandboxWhatIfState {
    fn default() -> Self {
        Self { overrides: SandboxWhatIfOverrides::default(), expanded: false, is_watched_match: true, armed_write_back: None, pending_hero: None }
    }
}

impl SandboxWhatIfState {
    pub fn remaining_secs(&self, now: Instant, mode: ComparisonMode, uid: Option<u32>) -> Option<u64> {
        self.armed_write_back.as_ref()?.remaining_secs(now, mode, uid, &self.overrides)
    }

    pub fn press_write_back(&mut self, now: Instant, mode: ComparisonMode, uid: Option<u32>) -> bool {
        let confirmed = self.remaining_secs(now, mode, uid).is_some();
        self.armed_write_back = (!confirmed && !self.overrides.is_empty()).then(|| ArmedWriteBack {
            armed_at: now, mode, uid, overrides: self.overrides.clone(),
        });
        confirmed
    }
}

/// Visual stage arrangement for Sandbox Broadcast Deck & Theater.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SandboxStageLayout {
    #[default]
    Dual,
    Single,
}

/// Floating popover currently open on the Sandbox Broadcast Deck.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxPopover {
    LeftPlayer,
    RightPlayer,
    SyncWhatIf,
    Reel,
}

/// Slide-up bottom drawer tab open on the Sandbox Broadcast Deck.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxDrawer {
    ScenarioRadar,
    Stats10k,
    PatchHidden,
}

/// Cohesive Sandbox Theater HUD auto-hide & floating panel visibility state.
pub struct SandboxTheaterHud {
    pub mode: bool,
    pub deck_fullscreen: bool,
    pub pinned: bool,
    pub last_activity: Instant,
    pub quick_open: bool,
    pub scenario_open: bool,
}

impl Default for SandboxTheaterHud {
    fn default() -> Self {
        Self {
            mode: false,
            deck_fullscreen: false,
            pinned: false,
            last_activity: Instant::now(),
            quick_open: false,
            scenario_open: false,
        }
    }
}

impl SandboxTheaterHud {
    /// Records pointer/keyboard activity in Theater mode so auto-hiding controls wake up.
    pub fn touch(&mut self, now: Instant) {
        self.last_activity = now;
    }

    /// Returns `true` when Theater bottom controls should remain fully opaque.
    pub fn controls_active(&self, now: Instant, playing: bool) -> bool {
        self.pinned
            || !playing
            || self.quick_open
            || self.scenario_open
            || now.saturating_duration_since(self.last_activity)
                < Duration::from_millis(THEATER_IDLE_HIDE_MS)
    }

    /// Enters or exits Theater mode cleanly, resetting Theater sub-panels when exiting.
    pub fn set_mode(&mut self, on: bool, now: Instant) {
        self.mode = on;
        self.last_activity = now;
        if on {
            self.deck_fullscreen = false;
        } else {
            self.quick_open = false;
            self.scenario_open = false;
        }
    }

    /// Dismisses the topmost Theater sub-panel (`ScenarioList` then `QuickTune`).
    pub fn close_top(&mut self) -> bool {
        if self.scenario_open {
            self.scenario_open = false;
            return true;
        }
        if self.quick_open {
            self.quick_open = false;
            return true;
        }
        false
    }
}

/// Cohesive Broadcast Deck transient popover & slide-up drawer overlay state.
#[derive(Clone, Copy, Debug, Default)]
pub struct SandboxOverlayState {
    pub popover: Option<SandboxPopover>,
    pub drawer: Option<SandboxDrawer>,
    pub reel_auto_playing: bool,
}

impl SandboxOverlayState {
    /// Toggles a floating popover, closing any other popover.
    pub fn toggle_popover(&mut self, target: SandboxPopover) {
        self.popover = if self.popover == Some(target) { None } else { Some(target) };
    }

    /// Toggles a slide-up drawer tab, closing any open popover.
    pub fn toggle_drawer(&mut self, target: SandboxDrawer) {
        self.popover = None;
        self.drawer = if self.drawer == Some(target) { None } else { Some(target) };
    }

    /// Dismisses the topmost deck overlay (`Popover` then `Drawer`).
    pub fn close_top(&mut self) -> bool {
        self.popover.take().is_some() || self.drawer.take().is_some()
    }

    /// Clears transient popover (and optionally drawer) when entering/exiting Theater.
    pub fn clear_for_theater(&mut self, entering: bool) {
        self.popover = None;
        if entering {
            self.drawer = None;
        }
    }
}

/// Free-stage layout, Dual-Player PK flags, Theater HUD, and 8-scenario preview container.
pub struct SandboxDeckState {
    pub comparison_mode: ComparisonMode,
    pub pk_initialized: bool,
    pub stage_layout: SandboxStageLayout,
    pub single_side: PodVariant,
    pub loop_enabled: bool,
    pub theater: SandboxTheaterHud,
    pub overlays: SandboxOverlayState,
    pub scenario_previews: Vec<ScenarioPreviewRow>,
    pub clip_handoff_banner: Option<(String, String, PodVariant)>,
}

impl Default for SandboxDeckState {
    fn default() -> Self {
        Self {
            comparison_mode: ComparisonMode::SamePlayer,
            pk_initialized: false,
            stage_layout: SandboxStageLayout::Dual,
            single_side: PodVariant::Tuned,
            loop_enabled: true,
            theater: SandboxTheaterHud::default(),
            overlays: SandboxOverlayState::default(),
            scenario_previews: Vec::new(),
            clip_handoff_banner: None,
        }
    }
}

/// Enters or exits Sandbox Theater mode while clearing conflicting Broadcast Deck overlays.
pub fn set_deck_theater_mode(deck: &mut SandboxDeckState, on: bool, now: Instant) {
    deck.theater.set_mode(on, now);
    deck.overlays.clear_for_theater(on);
}

/// Dismisses the topmost transient overlay (`ScenarioList`/`QuickTune`/`Popover`/`Drawer`).
pub fn close_deck_top_overlay(deck: &mut SandboxDeckState) -> bool {
    deck.theater.close_top() || deck.overlays.close_top()
}

/// Steps through the 8 official FM27 scenario presets cyclically (`delta = -1` or `+1`).
pub fn next_scenario_preset_id(current_id: &str, delta: isize, lang: Lang) -> String {
    let all = scenario_presets(lang);
    let len = all.len();
    if len == 0 {
        return "1v1_front".to_owned();
    }
    let idx = all.iter().position(|s| s.id == current_id).unwrap_or(0) as isize;
    let next = (idx + delta).rem_euclid(len as isize) as usize;
    all[next].id.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_defaults_theater_and_scenario_cycling_work_cleanly() {
        let mut deck = SandboxDeckState::default();
        assert_eq!(deck.comparison_mode, ComparisonMode::SamePlayer);

        assert_eq!(next_scenario_preset_id("1v1_front", 1, Lang::ZhTw), "1v1_rear_chase");
        assert_eq!(next_scenario_preset_id("1v1_front", -1, Lang::ZhTw), "trivela_pass");

        assert_eq!(deck.stage_layout, SandboxStageLayout::Dual);
        assert_eq!(deck.single_side, PodVariant::Tuned);

        let t0 = Instant::now();
        assert!(!deck.overlays.reel_auto_playing && !deck.theater.deck_fullscreen);
        deck.theater.deck_fullscreen = true;
        set_deck_theater_mode(&mut deck, true, t0);
        assert!(!deck.theater.deck_fullscreen && deck.theater.mode);
        assert!(deck.theater.controls_active(t0 + Duration::from_secs(1), true));
        assert!(!deck.theater.controls_active(t0 + Duration::from_secs(4), true));
        deck.theater.pinned = true;
        assert!(deck.theater.controls_active(t0 + Duration::from_secs(4), true));
    }
}
