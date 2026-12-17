/// Official FM27 Engine Tuner "Realism" preset (`R19`), calibrated for FM 27.2.0 / 27.2.1+.
///
/// Calibrated across 52,980 headless FM 27.2.1 real-club matches (`train_420` + strictly disjoint
/// unseen `holdout_420` across 7 European top leagues, 7 Tier-2 leagues, and an equal-cardinality
/// `4:4:4` real-club archetype duel), verified by Z3 SMT + live `27.2.1` DLL / Unicorn proofs
/// (`89/89` IP+OOP roles UNSAT for Avoid `u8 mod 256` wrap), and confirmed in live 1-season
/// Full-Detail closed-loop play:
/// - Attack Tech (`#15..#19, #22, #37, #38`): `1.55x - 33.275` (real specialist pivot `60.5`, `hi=100`, Avoid floors `>= -27`)
/// - Attack Mental (`#21, #25, #33, #67`): `1.4x - 24.2` (pivot `60.5`, `hi=116` HeadroomRecommended shield, Avoid floors `>= -27`)
/// - Defense (`#20, #24, #32, #35, #68`): `1.45x - 27.45` (pivot `61.0`, `hi=100`, Avoid floors `>= -27`), symmetric with Attack
/// - Position-neutral `#32 Anticipation` & `#68 Concentration` mixes (`85%` self + `10%` Decisions + `5%` Composure)
/// - Flair (`#41`): `1.2x - 11.6` (pivot `58.0`, `hi=105` FreshSafeOver100; `Flair_rolled` stays far below `120`)
/// - Pace & Acceleration (`#49, #53`): `0.74x + 16.9` (real outfield mean pivot `65.0`) + `16%` mental mix (`8%` OTB + `8%` Anticipation)
/// - GK core (`#26..#31, #34, #36, #46..#48`): untouched to preserve realistic top-tier and lower-tier goalkeeping.
/// - All 12 mix channels sum to exact `1.000` (20 active channels, 57 total rules: 37 mix + 20 remap).
pub const DEFAULT_REALISM_CFG: &str = r#"# FM27 Engine Tuner — Realism (FM 27.2.0+)
# mix <channel> <source> <weight>: weighted sum of ORIGINAL 1-100 snapshot sources (no chaining, no intermediate rounding; mix-only defaults to [1, 100])
# remap <attr> <a> <b> <lo> <hi>: a*(mix or original) + b, round-to-even, clamped to [lo, hi] within signed [-128, 127] (FM 27.2.0 caps fresh match curves at 100 before modifiers; keep #39/#40 feet in [1, 100])
# Delete or empty this file to turn the mod off.
mix 15 15 0.85   # Crossing <- Crossing
mix 15 38 0.1   # Crossing <- Technique
mix 15 25 0.05   # Crossing <- Vision
remap 15 1.55 -33.275 -40 100   # Crossing
mix 16 16 0.8   # Dribbling <- Dribbling
mix 16 38 0.15   # Dribbling <- Technique
mix 16 41 0.05   # Dribbling <- Flair
remap 16 1.55 -33.275 -27 100   # Dribbling
mix 17 17 0.8   # Finishing <- Finishing
mix 17 67 0.1   # Finishing <- Composure
mix 17 38 0.1   # Finishing <- Technique
remap 17 1.55 -33.275 -40 100   # Finishing
remap 18 1.55 -33.275 -40 100   # Heading
mix 19 19 0.8   # Long Shots <- Long Shots
mix 19 38 0.12   # Long Shots <- Technique
mix 19 17 0.08   # Long Shots <- Finishing
remap 19 1.55 -33.275 -40 100   # Long Shots
remap 20 1.45 -27.45 -40 100   # Marking
remap 21 1.4 -24.2 -40 116   # Off The Ball
mix 22 22 0.8   # Passing <- Passing
mix 22 38 0.1   # Passing <- Technique
mix 22 25 0.1   # Passing <- Vision
remap 22 1.55 -33.275 -27 100   # Passing
remap 24 1.45 -27.45 -40 100   # Tackling
mix 25 25 0.7   # Vision <- Vision
mix 25 22 0.15   # Vision <- Passing
mix 25 38 0.1   # Vision <- Technique
mix 25 33 0.05   # Vision <- Decisions
remap 25 1.4 -24.2 -27 116   # Vision
mix 32 32 0.85   # Anticipation <- Anticipation
mix 32 33 0.1   # Anticipation <- Decisions
mix 32 67 0.05   # Anticipation <- Composure
remap 32 1.45 -27.45 -40 100   # Anticipation
remap 33 1.4 -24.2 -40 116   # Decisions
remap 35 1.45 -27.45 -27 100   # Positioning
mix 37 37 0.8   # First Touch <- First Touch
mix 37 38 0.1   # First Touch <- Technique
mix 37 67 0.1   # First Touch <- Composure
remap 37 1.55 -33.275 -40 100   # First Touch
remap 38 1.55 -33.275 -27 100   # Technique
remap 41 1.2 -11.6 -27 105   # Flair
mix 49 49 0.84   # Acceleration <- Acceleration
mix 49 21 0.08   # Acceleration <- Off The Ball
mix 49 32 0.08   # Acceleration <- Anticipation
remap 49 0.74 16.9 1 100   # Acceleration
mix 53 53 0.84   # Pace <- Pace
mix 53 21 0.08   # Pace <- Off The Ball
mix 53 32 0.08   # Pace <- Anticipation
remap 53 0.74 16.9 1 100   # Pace
mix 67 67 0.88   # Composure <- Composure
mix 67 33 0.07   # Composure <- Decisions
mix 67 38 0.05   # Composure <- Technique
remap 67 1.4 -24.2 -27 116   # Composure
mix 68 68 0.85   # Concentration <- Concentration
mix 68 33 0.1   # Concentration <- Decisions
mix 68 67 0.05   # Concentration <- Composure
remap 68 1.45 -27.45 -40 100   # Concentration
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinPreset {
    Realism,
    VanillaPace,
    VanillaOff,
}
