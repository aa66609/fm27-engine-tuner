//! Pure-GPUI 2.5D tactical pitch stage, 15 vector icons, and depth-sorted 25-joint mannequin renderer.

#![allow(dead_code)]

pub mod actor;
pub mod camera;
pub mod canvas;
pub mod icons;
pub mod pitch;

pub use actor::{
    KIT_DEFENDER, KIT_TUNED, KIT_VANILLA, KitPalette, StageActorView, StageBallView, StageChip,
};
pub use camera::{CameraPreset, StageCamera, synthetic_skeleton, transform_render_frame};
pub use canvas::{
    PodStageView, SoloStageView, StageDragState, StageInteraction, render_ghost_mannequin_canvas,
    render_pod_canvas, render_solo_stage_canvas,
};
pub use icons::{IconKind, icon_canvas, icon_equalizer_animated};
pub use pitch::TacticalOverlayView;
