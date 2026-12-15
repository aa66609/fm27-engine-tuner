use fm27_tuner_core::{
    PreviewInput, PreviewMatchKind, STAR_ATTR_IDX_FLAIR, STAR_ATTR_IDX_TECHNIQUE,
};

/// Starting profiles for the four editable preview players.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SampleId {
    Regular,
    OneStar,
    TwoStar,
    ThreeStar,
}

/// Sample selector order, from regular to the highest tier.
pub const SAMPLES: [SampleId; 4] = [
    SampleId::Regular,
    SampleId::OneStar,
    SampleId::TwoStar,
    SampleId::ThreeStar,
];

/// The six fields editable independently of the sample's remaining vanilla attributes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SampleOverrides {
    pub ca: u16,
    pub pa: u16,
    pub rep: u16,
    pub flair: u8,
    pub tech: u8,
    pub uid: Option<u32>,
}

/// Restores sample inputs that qualify for successive tiers on the default enabled ladder.
pub fn sample_defaults(id: SampleId) -> SampleOverrides {
    let (ca, pa, rep, flair, tech) = match id {
        SampleId::Regular => (110, 120, 4500, 60, 60),
        SampleId::OneStar => (150, 160, 6700, 77, 78),
        SampleId::TwoStar => (162, 175, 7600, 84, 83),
        SampleId::ThreeStar => (182, 190, 8800, 92, 91),
    };
    SampleOverrides {
        ca,
        pa,
        rep,
        flair,
        tech,
        uid: None,
    }
}

/// Builds a vanilla outfield block with one natural attacking position and the edited fields.
pub fn sample_input(id: SampleId, ov: &SampleOverrides, kind: PreviewMatchKind) -> PreviewInput {
    let mut raw_attrs = [match id {
        SampleId::Regular => 60,
        SampleId::OneStar => 65,
        SampleId::TwoStar => 68,
        SampleId::ThreeStar => 70,
    }; 69];
    raw_attrs[..15].fill(1);
    raw_attrs[12] = 20;
    raw_attrs[STAR_ATTR_IDX_FLAIR] = ov.flair;
    raw_attrs[STAR_ATTR_IDX_TECHNIQUE] = ov.tech;
    PreviewInput {
        raw_attrs,
        ca: ov.ca,
        pa: ov.pa,
        current_rep: ov.rep,
        ppm_mask: 0,
        uid: ov.uid,
        match_kind: kind,
    }
}
