/// 100% original FM27 Engine Tuner "Balanced" preset, calibrated for FM 27.2.0+.
///
/// FM 27.2.0 (`ME >= 0x1B010021`, active via `[MATCH+0xA3A] = 0x1B020001`) clamps all non-foot
/// attributes at `raw <= 100` before Stage-1 pre-compression while preserving signed negative
/// raw values (`-128..0`) unclamped. Each expanding tier therefore anchors FM 20 (`raw 100`)
/// cleanly at `100` (`a*100 + b = 100`) and stretches downward to analytically undo Stage-1:
/// - Technical core (15,16,17,18,19,22,24,37,38; Stage-1 `0.60x+40`): `1.65x - 65.0` clamped `[-60, 100]`
/// - Vision & Composure (25,67; Stage-1 `0.70x+30`): `1.45x - 45.0` clamped `[-40, 100]`
/// - Mental core (20,21,32,33,35,68; Stage-1 `0.75x+25`): `1.35x - 35.0` clamped `[-30, 100]`
/// - Pace & Acceleration (49,53; compressing `a < 1.0`, FM 12 pivot `a*60 + b = 60`): `0.85x + 9.0` clamped `[1, 100]`
/// - Jumping Reach (54): `1.0x + 0.0` clamped `[1, 100]`
/// - All 13 mix channels use clean 5%/10% increments summing to exact `1.000`.
pub const DEFAULT_BALANCED_CFG: &str = r#"# FM27 Engine Tuner — Balanced (FM 27.2.0+)
# mix <channel> <source> <weight>: weighted sum of ORIGINAL 1-100 snapshot sources (no chaining, no intermediate rounding; mix-only defaults to [1, 100])
# remap <attr> <a> <b> <lo> <hi>: a*(mix or original) + b, round-to-even, clamped to [lo, hi] within signed [-128, 127] (FM 27.2.0 caps fresh match curves at 100 before modifiers; keep #39/#40 feet in [1, 100])
# Delete or empty this file to turn the mod off.
mix 15 15 0.8   # Crossing <- Crossing
mix 15 38 0.15   # Crossing <- Technique
mix 15 25 0.05   # Crossing <- Vision
remap 15 1.65 -65.0 -60 100   # Crossing
mix 16 16 0.65   # Dribbling <- Dribbling
mix 16 38 0.2   # Dribbling <- Technique
mix 16 57 0.1   # Dribbling <- Balance
mix 16 41 0.05   # Dribbling <- Flair
remap 16 1.65 -65.0 -60 100   # Dribbling
mix 17 17 0.7   # Finishing <- Finishing
mix 17 67 0.15   # Finishing <- Composure
mix 17 38 0.1   # Finishing <- Technique
mix 17 32 0.05   # Finishing <- Anticipation
remap 17 1.65 -65.0 -60 100   # Finishing
remap 18 1.65 -65.0 -60 100   # Heading
mix 19 19 0.75   # Long Shots <- Long Shots
mix 19 38 0.15   # Long Shots <- Technique
mix 19 17 0.1   # Long Shots <- Finishing
remap 19 1.65 -65.0 -60 100   # Long Shots
mix 22 22 0.75   # Passing <- Passing
mix 22 38 0.15   # Passing <- Technique
mix 22 25 0.1   # Passing <- Vision
remap 22 1.65 -65.0 -60 100   # Passing
remap 24 1.65 -65.0 -60 100   # Tackling
mix 37 37 0.75   # First Touch <- First Touch
mix 37 38 0.15   # First Touch <- Technique
mix 37 67 0.1   # First Touch <- Composure
remap 37 1.65 -65.0 -60 100   # First Touch
remap 38 1.65 -65.0 -60 100   # Technique
mix 25 25 0.55   # Vision <- Vision
mix 25 22 0.3   # Vision <- Passing
mix 25 38 0.1   # Vision <- Technique
mix 25 33 0.05   # Vision <- Decisions
remap 25 1.45 -45.0 -40 100   # Vision
mix 67 67 0.85   # Composure <- Composure
mix 67 33 0.1   # Composure <- Decisions
mix 67 38 0.05   # Composure <- Technique
remap 67 1.45 -45.0 -40 100   # Composure
remap 20 1.35 -35.0 -30 100   # Marking
remap 21 1.35 -35.0 -30 100   # Off The Ball
mix 32 32 0.55   # Anticipation <- Anticipation
mix 32 35 0.15   # Anticipation <- Positioning
mix 32 20 0.15   # Anticipation <- Marking
mix 32 24 0.1   # Anticipation <- Tackling
mix 32 33 0.05   # Anticipation <- Decisions
remap 32 1.35 -35.0 -30 100   # Anticipation
remap 33 1.35 -35.0 -30 100   # Decisions
remap 35 1.35 -35.0 -30 100   # Positioning
mix 68 68 0.75   # Concentration <- Concentration
mix 68 35 0.15   # Concentration <- Positioning
mix 68 20 0.1   # Concentration <- Marking
remap 68 1.35 -35.0 -30 100   # Concentration
mix 43 43 0.65   # Teamwork <- Teamwork
mix 43 44 0.2   # Teamwork <- Work Rate
mix 43 35 0.15   # Teamwork <- Positioning
mix 52 52 0.75   # Stamina <- Stamina
mix 52 44 0.25   # Stamina <- Work Rate
remap 49 0.85 9.0 1 100   # Acceleration
remap 53 0.85 9.0 1 100   # Pace
mix 54 54 0.75   # Jumping Reach <- Jumping Reach
mix 54 18 0.15   # Jumping Reach <- Heading
mix 54 58 0.1   # Jumping Reach <- Bravery
remap 54 1.0 0.0 1 100   # Jumping Reach
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinPreset {
    Balanced,
    Gentle50,
    VanillaPace,
    VanillaOff,
}
