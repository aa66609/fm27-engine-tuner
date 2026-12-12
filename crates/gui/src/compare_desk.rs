use crate::preview_samples::{SAMPLES, SampleId, SampleOverrides, sample_defaults, sample_input};
use crate::star_desk::StepKind;
use fm27_tuner_core::star_flair::{MAX_STAR_ABILITY, MAX_STAR_REPUTATION};
use fm27_tuner_core::{PreviewInput, PreviewMatchKind};

/// The two pages of the Star workspace side panel.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum DossierTab {
    #[default]
    Guide,
    Compare,
}

/// Editable numbers of a preview sample, in input grid order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SampleField {
    Ca,
    Pa,
    Rep,
    Flair,
    Tech,
}

/// The five numeric inputs shown for the selected sample.
pub const SAMPLE_FIELDS: [SampleField; 5] = [
    SampleField::Ca,
    SampleField::Pa,
    SampleField::Rep,
    SampleField::Flair,
    SampleField::Tech,
];

/// Sample, match kind and side panel page kept while the user switches workspaces.
pub struct CompareDesk {
    pub tab: DossierTab,
    pub sample: SampleId,
    pub watched: bool,
    pub live: bool,
    overrides: [SampleOverrides; 4],
}

impl Default for CompareDesk {
    fn default() -> Self {
        Self {
            tab: DossierTab::Guide,
            sample: SampleId::TwoStar,
            watched: true,
            live: false,
            overrides: SAMPLES.map(sample_defaults),
        }
    }
}

fn slot(id: SampleId) -> usize {
    SAMPLES.iter().position(|&s| s == id).unwrap_or(0)
}

fn limits(field: SampleField) -> (i64, i64, i64) {
    match field {
        SampleField::Ca | SampleField::Pa => (1, i64::from(MAX_STAR_ABILITY), 1),
        SampleField::Rep => (0, i64::from(MAX_STAR_REPUTATION), 100),
        SampleField::Flair | SampleField::Tech => (1, 100, 1),
    }
}

impl CompareDesk {
    /// Builds the preview block for a sample with its edited numbers and the chosen match kind.
    pub fn input(&self, id: SampleId) -> PreviewInput {
        let kind = if self.watched {
            PreviewMatchKind::Watched
        } else {
            PreviewMatchKind::NotWatched
        };
        sample_input(id, &self.overrides[slot(id)], kind)
    }

    /// Reads one edited number of the selected sample.
    pub fn value(&self, field: SampleField) -> i64 {
        let ov = &self.overrides[slot(self.sample)];
        match field {
            SampleField::Ca => ov.ca.into(),
            SampleField::Pa => ov.pa.into(),
            SampleField::Rep => ov.rep.into(),
            SampleField::Flair => ov.flair.into(),
            SampleField::Tech => ov.tech.into(),
        }
    }

    /// Whether the step would move the value, so the matching button can be disabled at a limit.
    pub fn can_step(&self, field: SampleField, kind: StepKind) -> bool {
        self.stepped(field, kind) != self.value(field)
    }

    fn stepped(&self, field: SampleField, kind: StepKind) -> i64 {
        let (min, max, step) = match (field, limits(field)) {
            (SampleField::Ca, (min, _, step)) => (min, self.value(SampleField::Pa), step),
            (SampleField::Pa, (_, max, step)) => (self.value(SampleField::Ca), max, step),
            (_, range) => range,
        };
        let delta = match kind {
            StepKind::Up => step,
            StepKind::Down => -step,
            StepKind::PageUp => step * 10,
            StepKind::PageDown => -step * 10,
        };
        (self.value(field) + delta).clamp(min, max)
    }

    /// Moves a number of the selected sample within its range and reports whether it changed.
    pub fn step(&mut self, field: SampleField, kind: StepKind) -> bool {
        let next = self.stepped(field, kind);
        if next == self.value(field) {
            return false;
        }
        let ov = &mut self.overrides[slot(self.sample)];
        match field {
            SampleField::Ca => ov.ca = next as u16,
            SampleField::Pa => ov.pa = next as u16,
            SampleField::Rep => ov.rep = next as u16,
            SampleField::Flair => ov.flair = next as u8,
            SampleField::Tech => ov.tech = next as u8,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_start_from_their_defaults_and_follow_the_match_kind() {
        let mut desk = CompareDesk::default();
        let two = sample_defaults(SampleId::TwoStar);
        assert_eq!(desk.value(SampleField::Ca), i64::from(two.ca));
        assert_eq!(desk.input(SampleId::TwoStar).match_kind, PreviewMatchKind::Watched);
        desk.watched = false;
        assert_eq!(desk.input(SampleId::OneStar).match_kind, PreviewMatchKind::NotWatched);
        assert_eq!(desk.input(SampleId::OneStar).ca, sample_defaults(SampleId::OneStar).ca);
    }

    #[test]
    fn steps_stay_in_range_and_only_touch_the_selected_sample() {
        let mut desk = CompareDesk {
            sample: SampleId::ThreeStar,
            ..CompareDesk::default()
        };
        assert!(desk.step(SampleField::Rep, StepKind::PageUp));
        assert_eq!(desk.value(SampleField::Rep), 9800);
        assert!(desk.step(SampleField::Rep, StepKind::PageUp));
        assert_eq!(desk.value(SampleField::Rep), 10000);
        assert!(!desk.can_step(SampleField::Rep, StepKind::Up));
        assert!(!desk.step(SampleField::Rep, StepKind::Up));
        for _ in 0..30 {
            desk.step(SampleField::Flair, StepKind::PageDown);
        }
        assert_eq!(desk.value(SampleField::Flair), 1);
        assert!(desk.can_step(SampleField::Flair, StepKind::Up));
        assert_eq!(desk.input(SampleId::ThreeStar).current_rep, 10000);
        desk.sample = SampleId::Regular;
        assert_eq!(desk.value(SampleField::Rep), i64::from(sample_defaults(SampleId::Regular).rep));
    }

    #[test]
    fn current_ability_never_passes_potential_so_the_sample_stays_valid() {
        let mut desk = CompareDesk::default();
        let pa = desk.value(SampleField::Pa);
        for _ in 0..30 {
            desk.step(SampleField::Ca, StepKind::PageUp);
        }
        assert_eq!(desk.value(SampleField::Ca), pa);
        assert!(!desk.can_step(SampleField::Ca, StepKind::Up));
        for _ in 0..30 {
            desk.step(SampleField::Pa, StepKind::PageDown);
        }
        assert_eq!(desk.value(SampleField::Pa), pa);
        assert!(desk.step(SampleField::Pa, StepKind::Up));
        assert!(desk.can_step(SampleField::Ca, StepKind::Up));
    }
}
