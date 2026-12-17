# FM27 Engine Tuner

**English** · [繁體中文](docs/README.zh-TW.md) · [简体中文](docs/README.zh-CN.md) · [한국어](docs/README.ko.md) · [日本語](docs/README.ja.md)

FM27 Engine Tuner is a desktop workbench and BepInEx 6 plugin suite for Football Manager 27. It fully supports **FM 27.2.0 / 27.2.1** on **Windows x64** and **macOS on Apple Silicon (v2.3+)** with automatic runtime layout detection. If a future game update introduces an unrecognized extended layout, base attribute curves and AI role isolation stay active while Star Boost and Hero Mode pause automatically to prevent memory corruption. It fixes vanilla FM27's heavy compression of technical/mental ratings, adds tiered **Star Boost** and per-player **Hero Mode**, isolates all 89 in-match AI role evaluators from negative curves (with a persistent replay cache in v2.3.2+ so AI vs. AI highlights and replays stay consistent across game restarts), and introduces a full **3D 1vN Divergence Sandbox** and **Official Move Library** with opt-in, SHA-256-locked `sianim` animation patching. Changes hot-reload into FM27 without restarting the game and never touch save files.

![FM27 Engine Tuner v2.3 Overview](assets/docs/v23-system-overview.gif)
*End-to-end tour of the v2.3 desktop workbench in Light theme (with live **Light ↔ Dark** switching inside the Sandbox): **Attributes** (`Ctrl+1`), **Stars** (`Ctrl+2`), **Heroes** (`Ctrl+3`), **1vN 3D Sandbox** (`Ctrl+4`), and **Official Move Library** (`Ctrl+5`).*

---

## What's New in v2.3.3 — Official `Realism` Preset (`R19`) & macOS Apple Silicon Stability Fix

- **New Official `Realism` Preset (`R19`)**: Calibrated across **52,980 headless real-club FM 27.2.1 matches** (`train_420` plus a strictly disjoint, unseen `holdout_420` spanning 7 European top leagues, 7 Tier-2 leagues, and an equal-cardinality `4:4:4` archetype duel). Formally verified with Z3 SMT and live `27.2.1` DLL proofs (`0` Avoid wraps across all `89/89` IP+OOP roles; `0.0%` `>100` technical/defensive clipping) and validated in live Full-Detail closed-loop career play. Retires the legacy `Balanced` and `Gentle 50%` presets (which over-suppressed scoring), streamlining the built-in lineup to **`Realism`**, **`Vanilla Pace`**, and **`Mod Off`**.
  - **Symmetric attack/defense curves around real specialist averages (`60.5 / 61.0`)**, untouched GK core, position-neutral `#32 Anticipation` & `#68 Concentration` mixes, `#21/#25/#33/#67` `116` fatigue/OOP shields, `#41 Flair` safe `105` cap, and `16%` mental-assisted Pace/Accel (`0.74x` around `65.0`).
  - **Key verified gains (Pure Vanilla FM 27.2.1)**: Restores healthy scoring (`2.694 G/M`, `+0.046` paired Δ vs. vanilla `2.646`, `p = 0.415`, within 90% TOST `±0.139`), cuts Rank-9 realism error by **30.0%** (`626.8 → 438.7`, lowest of all tested setups), and widens top-vs-bottom separation (`3+`-goal margin `12.28% → 14.21%`). In equal-cardinality `4:4:4` duels, Physical's GD/Pts share drops from `68.7%/63.3%` to **`44.4%/40.6%`** (`Tech + Mental = 55.6% GD / 59.4% Pts`) — the only tested preset with statistically significant `Tech−Phys` DiD on both GD (`+0.668, p = 0.0036`) and Pts (`+0.825, p = 0.0077`).

### v2.3.3 Pure Vanilla FM 27.2.1 Benchmark (`holdout_420`, `N=1,680`/arm)

**420 strictly unseen real-club fixtures × 4 fresh CRN seeds** (`1,680` matches/arm; IPW equal-league mean across EPL, La Liga, Serie A, Bundesliga, Ligue 1, Eredivisie, and Liga Portugal — **100% Pure Vanilla, without `FM27FootCaFree`**), benchmarked against **35 real European seasons (`2021/22–2025/26`)**:

| Metric (Pure Vanilla `27.2.1`) | Real 7-Lg (5y) | Vanilla FM27 | Old `Balanced` (Retired) | `RealFootball 1.2.0` *(AirMetro, O2)* | **`Realism` (v2.3.3)** |
|---|---:|---:|---:|---:|---:|
| **Goals / Match (G/M)\*** | **2.834** | 2.646 | 2.220 (`-0.426`) | 2.879 (`+0.233`) | **2.694 (`+0.046`)** |
| **Rank-9 Realism Error (MSM↓)** | — | 626.8 | 1,971.8 | 653.6 | **438.7 (`-30.0%`, Best)** |
| **3+ Goal Margin %** | 16.95% | 12.28% | 9.47% | 15.04% | **14.21% (`+1.93 pp`)** |
| **Draw % / 0–0 %** | 25.10% / 6.13% | 25.35% / 7.00% | 28.27% / 10.82% | 24.01% / 5.82% | **24.87% / 7.57%** |
| **Home GA / Away GA** | 1.269 / 1.565 | 1.184 / 1.462 | 0.972 / 1.247 | 1.306 / 1.573 | **1.195 / 1.499** |
| **Clean Sheet / Concede 3+ (GA3+, side)** | 25.96% / 17.52% | 27.28% / 15.68% | 34.15% / 10.51% | 24.38% / 18.13% | **27.71% / 16.34%** |
| **Over 2.5 Goals % / BTTS %** | 53.91% / 54.21% | 48.92% / 52.44% | 36.92% / 42.51% | 54.15% / 57.06% | **51.24% / 52.16%** |
| **Tier-2 7-League G/M (`N=560`/arm)** | — | 2.657 | 1.927 (`-0.730`) | 2.623 (`-0.034`) | **2.466 (`-0.191`)** |
| **`27.2.1` `>100` Attacker Tech Clipping** | — | 0.0% | 0.0% | 12.2% | **0.0%** |
| **AI Role Safety (Z3 Avoid / Option C)** | — | N/A | 0/89 + Option C | 6 slots `< -27` (no Option C) | **0/89 + Option C** |

*\*Δ values in parentheses are fixture-paired CRN estimates, so they can differ by `±0.002` from the difference of the rounded column means. Context on **`RealFootball 1.2.0`** (by **AirMetro**, O2): originally tuned on Mac `27.0` before `27.2.x` enforced `raw <= 100`, its `2.521x` slope clips `12.2%` of Top-7 attacker technicals on `27.2.1` and pushes EPL (`3.340`), La Liga (`3.121`), and Serie A (`3.090`) above real-world ranges. In Tier-2 leagues (`2.623` vs. vanilla `2.657`), however, `RealFootball 1.2.0` stays closer to vanilla scoring than `Realism` (`2.466`).*

![FM27 Engine Tuner v2.3.3 Realism 7-League Scoring and Rank-9 Realism Error](assets/docs/v233-realism-7league-en.png)

![FM27 Engine Tuner v2.3.3 4:4:4 Real-Club Archetype Duel](assets/docs/v233-realism-444-duel-en.png)

![FM27 Engine Tuner v2.3.3 Per-League 5-Year Real Bands and Defensive Profile](assets/docs/v233-realism-leagues-defense-en.png)

<details>
<summary>Deep-Dive Diagnostics: Causal Match-Engine Jacobian &amp; FM 27.2.1 Hard-Cap Proof (Pure Vanilla)</summary>

![FM27 Engine Tuner v2.3.3 Causal Match-Engine Jacobian and FM 27.2.1 Hard-Cap Proof](assets/docs/v233-realism-mechanics-cap-en.png)

</details>

<details>
<summary>Optional: For <code>FM27FootCaFree</code> Users &amp; 4:4:4 DiD Confidence Intervals (Holdout &amp; Live 1-Season Data)</summary>

- **Simulated FootCaFree `holdout_420` (`N=1,680`/arm)**: **`Realism`** = **`2.780 G/M`** (`+0.057` paired Δ vs FCF vanilla `2.724`), Rank-9 MSM **`443.8`** (vs FCF vanilla `468.0`), CS `25.15%`, GA3+ `16.57%`, **`0.0%` `>100` clip** — vs `RealFootball 1.2.0` (AirMetro) at `3.056 G/M` (`+0.334` paired Δ, CS `22.49%`, BTTS `60.02%`, `27.9%` `>100` clip).
- **Live 1-Season Closed-Loop Full-Detail Career (`+FootCaFree`, `12,295` matches, `808,344` remaps, `0` errors)**: Top-7 (`2,414` matches) = **`2.954 G/M`** (`+0.090` vs FCF vanilla `2.864`), `3+` margin **`17.03%`** (real `16.95%`), CS `24.28%`, GA3+ `19.06%`, CA–Pts Spearman **`ρ = 0.705`** (EPL Top 4 matched CA ranks `#1–#4` exactly). Tier-2 (`2,681` matches) = **`2.746 G/M`** vs FCF vanilla `2.760` (zero inflation), CA–Pts **`ρ = 0.525`** (`+0.104` over FCF vanilla `0.421`, highest of all tested modes).

![FM27 Engine Tuner v2.3.3 4:4:4 DiD Confidence Intervals and Optional FootCaFree Robustness](assets/docs/v233-realism-did-fcf-en.png)

</details>

- **Fixed macOS Match-Load & Pause Freezes (Apple Silicon)**: Resolved an issue on Apple Silicon Macs where FM27 (27.2.0 / 27.2.1) could freeze while loading into a match or pausing during play when the game's built-in responsiveness watchdog triggered. Verified across Hero Mode Off, Log Only, and Hero Mode On.
- **Upgrade**: Close FM27 first.
  - **Desktop workbench (recommended)**: Open `v2.3.3` and click **Apply to FM27**. The app loads your existing `levers.cfg` at startup and preserves it, `heroes.cfg`, the replay cache and your saves. To use the new preset, select **Realism** before applying.
  - **Standalone ZIP**: Extracting with overwrite **replaces `levers.cfg` with the new Realism defaults**. To keep custom curves, Star Boost and `scope`, skip `levers.cfg` or back it up first. The ZIP contains neither `heroes.cfg` nor the replay cache. Both stay intact, as do your saves.

### Earlier in v2.3.2 — Replay & AI vs. AI Highlight Consistency

- **AI vs. AI Goal Highlights & Cross-Restart Replay Parity**: Unified background simulation and replay rules for **Star Boost** and **Hero Mode**, and added persistent storage for Option C vanilla snapshots (`FM27EngineTuner.optc_cache.bin`, up to `1,048,576` entries) so newly played matches stay consistent on replay — even after closing and reopening FM27.
- **Cleaner Simulation & Multi-Replay Stability**: Star Boost and Hero Mode skip the engine's internal preview copies (shadow simulations), and back-to-back highlight/replay viewing across large multi-league saves is hardened against pooled match reuse.
- **Important Notes (Pre-v2.3.2 Matches & Hero Mode)**: Matches already played and saved **before v2.3.2** cannot be reconstructed retroactively and may still differ on replay; consistency starts with **new matches played on v2.3.2+**. For **Hero Mode**, choose your Hero roster upfront and avoid frequent swaps — adding/removing a Hero (or toggling Hero Mode) later affects replays of matches played *before* that change. *(By contrast, players naturally developing into or out of **Star Boost** tiers over a save never affect older replays.)*

---

## Core v2.3 Features

### 1. 1vN Divergence Sandbox & 3D Free Stage (`Ctrl+4`)

Verify how attribute curves, **Star Boost**, **Hero Mode**, and optional `sianim` patches change real FM 27.2.0 / 27.2.1 outcomes side-by-side on the exact same paired PCG32 random seed before entering a match.

![1v3 Divergence #1: Vanilla Dispossessed vs. Hero All-Out Ronaldo Fenomeno Pendulum](assets/docs/sandbox-1v3-divergence-1.gif)
*`1v3 Box-Edge Triple Surround` (seed `#3F2A91C5`, Right = Hero Mode **All-Out** + Clutch + unlocked hidden moves): **Vanilla FM27** is slide-tackled and **Dispossessed**, while **Tuned** executes the unlocked hidden **Ronaldo Fenomeno Pendulum (`#5099`, RARE)** and fools the marker (`Beaten by Dummy`).*

![1v3 Divergence #2: Vanilla Dispossessed vs. Hero All-Out Rainbow Flick](assets/docs/sandbox-1v3-divergence-2.gif)
*`1v3 Box-Edge Triple Surround` (seed `#3F2A92D8`, Right = Hero Mode **All-Out** + Clutch): **Vanilla FM27** is **Dispossessed**, while **Tuned** pops a **Rainbow Flick (`#5092`, RARE)** over the closing defender.*

![FM27 Engine Tuner v2.3 Sandbox Dual-Pod 3D Stage](assets/docs/v23-sandbox-en.png)
*Light-theme **Free Stage** paused at the divergence frame (`F166`), showing the side-by-side 3D duel, tactical overlays, **5-Gate Causal Chain**, and live What-If controls.*

- **True 3D stage + Light/Dark themes**: shares the `stage3d` renderer animating local FM27 player models on 86-bone rigs (with 2.5D + synthetic pool fallback when FM27 is not installed), WCAG AA **Light / Dark** modes (`D`), **Broadcast Theater** (`T`), and **Same Player** vs. **Dual-Player PK** comparison.
- **5-Gate Causal Chain & 10,000-trial Monte Carlo**: pinpoints the exact **First Divergence** and downstream cascade across `1. Attributes & Flair Entry` → `2. 1vN Pressure & Attempt` → `3. Action Tier Trigger` → `4. 16-D Matcher & Demotion` → `5. Defender Outcome` (click any gate to jump frames), backed by parallel 10k Monte Carlo stats, 4-tier Hero ladder, and 16-D cost breakdown.
- **Live Sync, What-If & Write Back**: tracks live workbench configs automatically, lets you test non-destructive What-If overrides (curves, Star mode, Hero preset, Clutch, Watched/Simulated) across 7 player presets, 8 scenarios, and a 360° interactive radar, and commits approved changes via two-stage **Write to Workbench** (`Ctrl+Z` undo for curves/stars; direct save to `heroes.cfg` for hero edits).

### 2. Official Move Library (`Ctrl+5`) & Opt-In `sianim` Patching

![FM27 Engine Tuner v2.3 Official Move Library](assets/docs/v23-movelib-en.png)
*Read-only **Move Library** inspecting unlocked hidden clip `#5098 Ronaldo Fenomeno Pendulum (03A)` at ball-contact frame `F71`, with **Contact Timeline**, **Ball Kinematics (`slot[91]`)**, **Root Motion** trail, and the 7 unlockable moves filtered in the filmstrip.*

- **5,949 official FM27 animations (read-only)**: decodes local `shared/data/sianim/` (`pack.cat` + male/female/official locomotion banks + 86-bone rigs) with 5-language fuzzy search, 10 categories, Floating Studio (`H` to collapse panels) & Theater (`T`), mirror toggle, clickable ball-contact frames, and one-click **Test in Sandbox →**.
- **Opt-in `sianim` patching (`27.2.0+2531741 / 27.2.1+2536568`, Windows only)**: Both builds have identical SHA-256 hashes for `sianim` files, including `pack.cat`.
  - **Matcher thresholds (`kick_skill_{basic,flair,rare}.json`)**: lift `fallback_cost_threshold` (`150` → `9999`) to prevent harsh 16-D RARE demotions, with an automatic **weight-renormalization paradox** guard.
  - **7 unlockable hidden moves (`pack.cat`)**: targeted `slot[88]` patches unlocking official `0:NONE` archived moves (`#5098`/`#5099` Ronaldo Pendulum, `#5170`/`#5171` Reverse Stepover, `#5130` Extended Skill Sequence `Mode B`/`Mode A`, `#4716` Flair Skill Pass, `#5253` Two-Footed Scissor Lunge Tackle).
  - **Strict safety**: browsing never touches game files; **Also apply game animation patches** resets to unchecked on every deploy; a one-time recommendation dialog lets you choose **Not now**, **Tuner / Sandbox only**, or **Apply to FM27 now** (close FM27 first). Every write enforces a **SHA-256 version lock**, saves an unoverwritable vanilla backup in `backups\sianim-vanilla\`, and supports 4-second two-stage **Revert Vanilla sianim** (plus PowerShell apply/revert scripts in exported Mod ZIPs). On macOS, `fm.app` is code-signed so `sianim` remains strictly read-only.

### 3. Star Boost (`Ctrl+2`) & Hero Mode (`Ctrl+3`)

![FM27 Engine Tuner v2.3 Star Boost Workspace](assets/docs/v23-stars-en.png)
*Three-tier **Star Boost** (`Ctrl+2`) on **Beyond Cap**, with live sample projections on the right showing Base Flair floors, granted traits, and Live Flair targets.*

![FM27 Engine Tuner v2.3 Hero Mode Workspace](assets/docs/v23-heroes-en.png)
*Per-player **Hero Mode** (`Ctrl+3`) with preset cards (`Subtle`, `Showman`, `All-Out`), roster list, and the right-hand per-player **Tune** drawer.*

- **Star Boost (`levers.cfg`)** — evaluates top-down (**★★★ → ★★ → ★**, GKs excluded) against vanilla pre-remap stats; **Vanilla Cap** applies pre-match floors & traits, while **Beyond Cap** lifts Live Flair above vanilla's `50` cap (hard safe ceiling `105`, strictly `< 120`):

| Tier | Qualification (vanilla pre-remap) | Base Flair Floor | Live Flair Target | Match-Scoped Traits |
|---|---|---:|---:|---|
| **★ 1-Star** | CA `145` **or** Rep `6500`; Flair `75`, Tech `75` | `80` | `45` | None |
| **★★ 2-Star** | CA `158` **and** Rep `7200`; Flair `82`, Tech `80` | `88` | `65` | `Tries Tricks`, `Uses Outside Of Foot` |
| **★★★ 3-Star** | CA `170` **and** Rep `8200`; Flair `88`, Tech `85` | `98` | `90` | `Tries Tricks`, `Attempts Overhead Kicks`, `Uses Outside Of Foot` |

- **Hero Mode (`heroes.cfg`)** — hand-pick up to `64` players by **Player ID** (`<= 5` recommended) in an isolated sibling config (`Apply to FM27` never overwrites `heroes.cfg`). Listed heroes bypass ability/reputation gates, take precedence over in-match Star tiers, support **`Off`** / **`Log Only`** (`0` bytes written) / **`On`**, per-player overrides, Trait Packs (`Samba`, `Street`, `Acrobat`), and opt-in `Runs With Ball Often` (attacking roles `15+` only):

| Hero Preset | Base Flair Floor | Live Flair Band | Live Drib / FT Floor | Rare Boost (Rate) | Clutch Boost | Extra Traits |
|---|---:|:---:|:---:|---|---|---|
| **Subtle** (`steady`) | `98` | `64–80` | `6` / `6` | Off (`33%`) | Off | None |
| **Showman** (`showman`) | `98` | `85–100` | `25` / `6` | Off (`33%`) | Off | `Tries Tricks` |
| **All-Out** (`overload`) | `98` | `95–105` | `30` / `6` | On Ball (`75%`) | Trailing / 75'+ / 1v2+ (`+5` Flair <= `105`, `+15%` Rare <= `95%`) | `Tries Tricks`, `Uses Outside Of Foot`, `Attempts Overhead Kicks`, `Likes To Beat Opponent Repeatedly`, `Knocks Ball Past Opponent` |

> **Scope & Replay Note**: **Star Boost** and **Hero Mode** apply to regular matches and replays regardless of `Watched Only`, while skipping the engine's internal preview copies (shadow simulations). Wait until a match ends before editing settings, and **choose your Hero Mode roster upfront rather than changing it frequently** — mid-match edits can make visuals diverge from the official match record, and adding/removing a Hero (or toggling Hero Mode) later means replays of matches played *before* that change may differ from the original score (saved `.pkm` files are never modified).

### 4. Daily-Screen In-Game Hero Panel (`FM27EngineTuner.Panel.dll`, Windows)

<img src="assets/docs/v23-panel-en.jpg" alt="FM27 Engine Tuner v2.3 In-Game F1 Hero Panel" width="420">

*In-game **`F1` Hero Panel** opened from the FM27 top bar (`Heroes 2`), showing live plugin sync, per-player preset switches (`Subtle` / `Showman` / `All-Out`), and the three preset summaries.*

Optional BepInEx 6 UI Toolkit addon to manage `heroes.cfg` inside FM27 without alt-tabbing:
- **Daily screens only**: auto-hides on pre-match team selection, live matches, halftime, and replays.
- **Safe access**: open from the top-bar button (left of Search) or customizable hotkey (`F1` default; never intercepts `Escape`, pauses while typing, warns on known mod hotkey conflicts).
- **Four tabs**: **Heroes** (mode, presets, per-player overrides with conflict-safe atomic saves), **Pick player** (squad search + **Viewing Player** from any club), **Compare** (projected targets), and **Settings** (initial mode defaulting to **Log Only**, read-only Star summary, hotkey, 5 languages / **Follow game**, live plugin status).

### 5. FM 27.2.0 / 27.2.1 Cap Guide (`100` vs. `127`), Option C AI Role Isolation & macOS Apple Silicon

**Realism (R19)** is already calibrated: `#21/#25/#33/#67` use `hi=116` for protection, `#41` uses `hi=105` for a small fresh boost, and the rest stay at `<= 100`. **Apply Recommended Setup** and imports of older `levers.cfg` files correct unsafe caps, mix totals and ineffective over-100 rules without enabling every eligible slot. Use `Ctrl+Z` to undo or switch `Cap 100 ↔ Cap 127` on individual supported attributes. The table covers all 54 attributes (`15–68`):

| Cap Rule | Count | Attributes | FM 27.2.0 / 27.2.1 Behavior & Guidance |
|---|---:|---|---|
| **Safe `127` — Fresh Boost** | `1` | `#41 Flair` | **Only** attribute with a genuine fresh-match lift above `100` (when tactical Creative Freedom `<= 15`; stays safely `< 120`). |
| **Safe `127` — Fatigue / OOP Shield** | `9` | `#20 Marking`, `#21 Off The Ball`, `#25 Vision`, `#32 Anticipation`, `#33 Decisions`, `#35 Positioning`, `#44 Work Rate`, `#67 Composure`, `#68 Concentration` | Fresh-capped at `100`, while `101–127` absorbs heavy match fatigue & `-2×/-3×` out-of-position drops (outfield Technical stats are OOP-exempt). |
| **Must Stay `<= 100` (Avoid >100)** | `13` | `#39/#40` Feet, `#49 Accel`, `#51 Strength`, `#53 Pace`, `#54 Jumping`, `#55 Leadership`, `#56 Dirtiness`, `#57 Balance`, `#61 Agility`, `#63 Injury`, `#65 Nat. Fitness`, `#66 Determination` | Critical guardrails: `#39/#40` Feet strictly `[1, 100]`, `#55/#66` `<= 101` (keeps Born Leader shouts), `#53 Pace` `<= 100` (prevents 4× tactical distortion), plus `#59 Consistency` & `#62 Important Matches` `>= 0`. |
| **Keep at `100` (Fresh-Capped)** | `31` | Remaining `15–68` attributes (outfield Technical & Goalkeeping) | Keep `hi <= 100`: fresh values cap at `100` with little shield benefit. Realism spreads low and mid ratings around specialist averages `60.5 / 61.0`, with FM 18–20 naturally reaching `100`. Custom curves can instead anchor FM 20 at `100`. |

- **Option C — Engine-Level AI Role Isolation**: hooks all **89** In-Possession & Out-of-Possession AI role evaluators to read pure vanilla `1–100` snapshots so negative curves never wrap AI role math, drop key weights, or inflate suitability to `100%`.
- **Option C replay cache (v2.3.2+)**: persists vanilla snapshots to `FM27EngineTuner.optc_cache.bin` next to `levers.cfg` so AI vs. AI goal highlights and match replays stay consistent even after closing and reopening FM27. It grows on demand up to `1,048,576` entries (~`148 MiB` compacted; `224 MiB` hard file limit, plus extra temporary space during compaction).
- **Auto-Optimize & Safety Guards**: Importing `levers.cfg` / `.zip` / `.rfpreset.json` keeps custom mix sources, brings disallowed over-100 caps back to `<= 100`, normalizes non-unit positive mix totals to `100%` and repairs ineffective over-100 rules. If repaired, press `Ctrl+Z` once for the original import and twice to revert. Clean imports, including R19, stay unchanged and take one undo. Also available: **Match-State Preview** (`Fresh 100%` / `50% Cond` / `50% + OOP`) plus a 3-point `realfootball_native` coexistence guard.
- **macOS Apple Silicon (v2.3+)**: native GPUI + Metal 3D Sandbox using `StandaloneOSX` assets, plus `libfm27_engine_hook.dylib` with full Star Gate, Star Boost, Hero Mode, and Option C AI Role Isolation.

---

## Core Engine Tuning: Attribute Curves & Cross-Attribute Mixing

Vanilla FM27 flattens technical and mental separation through three stacked mechanics:
1. **Uneven pre-curve compression**: before entering the 1–50 match curve, **Technical (`0.60x + 40`)** is squeezed into `22–50` (span **28**), **Vision & Composure (`0.70x + 30`)** into `17–50` (**33**), and **Mental (`0.75x + 25`)** into `14–50` (**36**), while **Physical (`0.90x + 10`)** keeps `7–50` (**43**) and **Jumping Reach** skips compression completely.
2. **Steady physics vs. dice rolls**: **Pace (99.4%)**, **Jumping Reach / Stamina (100%)**, and **Acceleration (85.7%)** read almost deterministically every tick, whereas **93.0%** of Mental checks (**Decisions 96%**, **Marking 99%**) and **62.0%** of Technical checks (**Technique 77%**) roll dice before acting.
3. **FM 27.2.0 / 27.2.1 `<= 100` cap & real-specialist pivot curves**: **`Realism`** centers Attack/Defense/Mental curves around real Top-7 specialist averages (`raw 60.5–61.0`) with safe `116` fatigue/OOP shields on `#21/#25/#33/#67`, `105` fresh-safe Flair, `lo >= -27` on all 8 tuned AI-role Avoid slots (7 at `-27`, `#53` Pace at `1`; the other 4 of 12 stay vanilla), and `0.74x` mental-assisted Pace/Accel around `65.0` — plus optional **`Watched Only`** (`scope watched_only`) to keep background AI vs AI matches vanilla, UI zoom (`Aa 100%` / `Ctrl +`/`−`/`0`), and 5-language auto-detection.

![FM27 Engine Tuner — Attribute Curve Tuning (#38 Technique)](assets/docs/gui-technical-en.png)
*1. **Attribute curve tuning (`#38 Technique`)**: inspect how the calibrated curve restores effective span alongside Match-State Preview, AI-isolation badges, and steady vs. RNG read breakdowns.*

> [!TIP]
> **Cross-Attribute Mixing (`mix`) — Turn One-Dimensional Stat-Sticks Into Complete Footballers**
> Before the match curve runs, any attribute can blend weighted percentages of original pre-remap ratings (`Sum = 100%`, zero chaining). Real examples built into **`Realism`**:
> - **`#17 Finishing` = `80%` Finishing + `10%` Composure + `10%` Technique** — cool-headed technical strikers convert 1v1s more reliably than a single raw Finishing number.
> - **`#25 Vision` = `70%` Vision + `15%` Passing + `10%` Technique + `5%` Decisions** — links playmaking Vision with real Passing execution and football IQ.
> - **`#32 Anticipation` & `#68 Concentration` = `85%` self + `10%` Decisions + `5%` Composure** — position-neutral mental mixes that help smart defenders and strikers alike without penalizing attackers.
> - **`#49 Acceleration` & `#53 Pace` = `84%` self + `8%` Off The Ball + `8%` Anticipation** — ties off-the-ball intelligence and reading of the game into effective sprint separation.

![FM27 Engine Tuner — Cross-Attribute Mixing & 127 Shield (#25 Vision)](assets/docs/gui-mix-en.png)
*2. **Cross-Attribute Mixing & `127` Shield (`#25 Vision`)**: drag live **Linked Attributes** weights (`Sum = 100%`), add any source attribute with `+`, and toggle **`Cap 100 · Standard` ↔ `Cap 127 · Shield`** directly.*

| Category | Pre-Compression | Dice Roll % | Vanilla Span (`1–20`) | `Realism` Span (`1–20`) | `Realism` Adjustment |
|---|---|---:|:---:|:---:|---|
| **Attack Tech** *(Technique, Passing, Dribbling, Finishing…)* | `0.60x + 40` | **62.0%** | `22–50` **(28)** | `13–50` **(37)** | `1.55x - 33.275` (pivot `60.5`, `hi=100`, Avoid `>= -27`) + Tech/Composure/Vision mixes |
| **Vision & Composure** *(+ `#21/#33` Attack Mental)* | `0.70x + 30` / `0.75x + 25` | **82%–96%** | `17–50` **(33)** | `10–50` **(40)** | `1.40x - 24.2` (pivot `60.5`, **`hi=116`** fatigue/OOP shield) + Passing/Decisions mixes |
| **Defense** *(Marking, Tackling, Anticipation, Positioning, Conc.)* | `0.75x + 25` *(Tackling `0.60x`)* | **93.0%** | `14–50` **(36)** | `5–50` **(45)** | `1.45x - 27.45` (pivot `61.0`, `hi=100`, Avoid `>= -27`), symmetric with Attack |
| **Speed** *(Pace, Acceleration)* | `0.90x + 10` | **1%–14%** | `7–50` **(43)** | `14–46` **(32)** | `0.74x + 16.9` (pivot `65.0`) + `8%` OTB / `8%` Anticipation mix |

*Spans use representative formulas. `#21/#33` use `0.75x+25` (`14–50 → 7–50`); `#24` Tackling uses `0.60x+40` (`22–50 → 14–50`). The `62.0%` Technical and `93.0%` Mental dice-roll rates are category totals.*

<details>
<summary><strong>Full FM 1–20 curve output table &amp; match-engine pipeline diagram</strong></summary>

| Rating (FM 1–20) | Attack Tech (`0.60x+40`) | Vision & Composure (`0.70x+30`) | Defense Mental (`0.75x+25`) | Pace & Accel (`0.90x+10`) |
|---:|:---:|:---:|:---:|:---:|
| **FM 1** | `22` → **`13`** | `17` → **`10`** | `14` → **`5`** | `7` → **`14`** |
| **FM 5** | `28` → **`22`** | `24` → **`19`** | `22` → **`16`** | `16` → **`21`** |
| **FM 10** | `35` → **`33`** | `33` → **`31`** | `31` → **`29`** | `28` → **`29`** |
| **FM 12** | `38` → **`38`** *(pivot 60.5)* | `36` → **`36`** *(pivot 60.5)* | `35` → **`35`** *(pivot 61.0)* | `32` → **`32`** |
| **FM 13** | `40` → **`40`** | `38` → **`38`** | `37` → **`38`** | `34` → **`34`** *(pivot 65.0)* |
| **FM 16** | `44` → **`47`** | `43` → **`46`** | `43` → **`46`** | `41` → **`39`** |
| **FM 18** | `47` → **`50`** | `47` → **`50`** *(raw 102 shield)* | `46` → **`50`** | `46` → **`43`** |
| **FM 20** | `50` → **`50`** | `50` → **`50`** *(raw 116 shield)* | `50` → **`50`** | `50` → **`46`** |
| **Span (`20 − 1`)** | `28` → **`37`** | `33` → **`40`** | `36` → **`45`** | `43` → **`32`** |

*Format: `Vanilla → Realism (R19)`. All tuned AI-role Avoid slots keep `lo >= -27` (7 at `-27`, `#53` Pace at `1`; 0/89 Z3 Avoid wraps standalone); `#41 Flair` scales at `1.20x - 11.6` up to `hi=105` (fresh `38 → 39`), and Goalkeeper slots remain untouched.*

```mermaid
flowchart LR
    A["Player Attributes (FM 1-20)"] --> B["Attribute Mix + Curve Remap (levers.cfg)"]
    B --> C["Pre-Match Star Gate (Vanilla Check, Base Flair Floor + Traits)"]
    C --> D["FM 27.2.x Cap (<= 100)"] --> E["Category Compression"] --> F["Match Curves"]
    F --> G["In-Match Hero Mode (heroes.cfg) + Star Boost (levers.cfg)"]
    G --> H["Steady Physics vs. Dice Roll"] --> I["On-Pitch Action"]
    J["Hot-Reload (levers.cfg / heroes.cfg)"] -.-> B
    J -.-> G
    L["Daily-Screen Hero Panel (Windows)"] -.-> J
    M["Layout & Coexistence Guard"] -.-> B
    A --> N["Option C AI Role Isolation (89 Roles, Vanilla 1-100 Snapshots)"]
```

</details>

---

## Install & Verify

### Windows x64

Requires **BepInEx 6 (IL2CPP x64)** in `<FM27_GAME_DIR>`.

1. **Desktop app (recommended)**: launch **`fm27-engine-tuner.exe`**, pick a preset or tune Attributes / Stars / Sandbox / Move Library, and click **Apply to FM27** (the dialog scans `BepInEx\plugins\` for conflicting hooks like `realfootball_native.dll`). Leave **Also apply game animation patches** unchecked for plugin-only deploy, or close FM27 and check it for opt-in `sianim` patches. Restart FM27 once on first install; later edits to `levers.cfg` or `heroes.cfg` hot-reload automatically.
2. **Standalone ZIP**: extract **`FM27EngineTuner-v2.3.3-win64.zip`** into `<FM27_GAME_DIR>` (files land in `BepInEx\plugins\FM27EngineTuner\`). Exported ZIPs with animation patches also include `sianim_patches\apply_sianim_patches.ps1` (`-DryRun`) and `revert_sianim_patches.ps1`.

### macOS on Apple Silicon (v2.3+)

Requires **BepInEx 6 for macOS (IL2CPP, arm64)**. Select the folder **containing** `fm.app` (not `fm.app` itself).

1. **Desktop app**: download `fm27-engine-tuner-macos-arm64`, run `chmod +x fm27-engine-tuner-macos-arm64 && ./fm27-engine-tuner-macos-arm64`, pick a preset, and click **Apply to FM27**. If Gatekeeper blocks launch, verify `SHA256SUMS-macos.txt` before running `xattr -dr com.apple.quarantine fm27-engine-tuner-macos-arm64`.
2. **Manual ZIP**: extract `FM27EngineTuner-v2.3.3-macos-arm64.zip` into `<FM27_GAME_DIR>/FM27-BepInEx/` (or `<FM27_GAME_DIR>/` for direct BepInEx installs). Move Library and Sandbox read `fm.app` animations read-only; on-disk `sianim` patching and the optional in-game Hero Panel are Windows-only.

### Verifying `FM27EngineTuner.log`

After a match, open `FM27EngineTuner.log` in the plugin folder. Healthy runs log `Verified extended struct layout` (e.g. `FM27 27.2.0` or `FM27 27.2.1`), `Hook installed`, `In-match pressing hook installed` / `Commentary on standby`, `AI role isolation`, `Option C replay cache: restored_entries=...`, `Players remapped` (or `Players skipped by scope=watched_only`), `Pre-match Star Gate applied` / `In-match Star Boost`, `Hero Observe` / `Hero Mode`, and `Hot-reloaded levers.cfg` / `heroes.cfg` / `Panel reloaded heroes.cfg`.

| Log / Status | Meaning & Action |
|---|---|
| `Mod Off` *(0 active rules)* | `levers.cfg` is empty/missing (does not disable `heroes.cfg`). Apply a preset for the next match. |
| Option C replay cache: `RAM-only` | If the disk cache is unavailable, Option C automatically uses memory only. The core hooks keep running. |
| `Ignored invalid heroes.cfg` | Syntax/range error in `heroes.cfg`; Hero Mode safely disables at startup (or keeps last valid roster on reload) without affecting `levers.cfg`. |
| `[ERROR]` naming `realfootball_native.dll` | Conflicting match-engine hook loaded; FM27 Engine Tuner auto-disabled cleanly to prevent double-remapping. Remove the conflict from `BepInEx\plugins\` and restart FM27. |
| `Unrecognized extended struct layout` | If a newer FM27 patch shifts extended struct offsets, `+0x1A0` attribute curves and Option C AI role isolation stay active. Star Boost and Hero Mode pause for safety until the plugin is updated; the in-game F1 Hero Panel displays a warning, and you can still edit the roster. |
| `Attribute block layout mismatch` / `Hook inactive` | Game update shifted offsets or BepInEx mismatch; remapping safely stopped to avoid crashes. Check for a newer release. |
| Hero Panel says **Match Plugin outdated** | Close FM27, re-run **Apply to FM27** to update locked DLLs, and restart FM27. |

---

## FAQ

- **Does this touch my save files or game files?** Save files are never touched — all remapping, Star Boost, and Hero Mode run strictly in memory. Game animations (`shared/data/sianim/`) stay untouched unless you explicitly opt in, and are protected by a SHA-256 lock, permanent vanilla backup, and one-click revert.
- **Can I use the Sandbox without FM27 installed?** Yes — it automatically switches to a calibrated built-in synthetic pool for all 1vN math, 5-Gate attribution, 10k Monte Carlo stats, and 2.5D playback. Real 3D playback, Move Library, and `sianim` patching require local FM27 assets.
- **Do negative curve floors break AI lineups or substitutions?** No. Option C **AI Role Isolation** feeds all 89 in-match AI role evaluators read-only vanilla `1–100` snapshots while keeping full negative curves on the pitch.
- **Does `Watched Only` limit Star Boost or Hero Mode?** No — `scope watched_only` applies only to `levers.cfg` attribute curves/mixes. Star Boost and Hero Mode still apply to regular matches and replays.
- **Will replays always match the original score?** Matches newly played on **v2.3.2+** stay consistent across replays and game restarts (including AI vs. AI goal highlights) as long as your curves, Star Boost, and Hero Mode settings remain unchanged — including when players naturally develop into or drop out of **Star Boost** tiers during a save. However, matches already played and saved **before v2.3.2** cannot be reconstructed retroactively and may still differ on replay; changing your **Hero Mode roster** (or other settings) later also affects replays of matches played *before* that change. In addition, the replay cache eventually rotates out the oldest entries once full (`1,048,576` entries), identical player UID + attribute fingerprints across separate saves can overlap, and an abrupt crash, power loss, or exit during the ~`250 ms` background flush window can miss the final batch.

---

## Local Data Paths & Building from Source

- **Windows**: configs/profiles/sandbox draft in `%APPDATA%\FM27EngineTuner\` (`profiles.json`, `settings.json`, `sandbox.json`); plugin in `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\` (opt-in vanilla backup in `backups\sianim-vanilla\`); Hero Panel config in `BepInEx\config\com.fm27enginetuner.panel.cfg`.
- **macOS**: data in `~/Library/Application Support/FM27EngineTuner/`, 3D cache in `~/Library/Caches/FM27EngineTuner/`, plugin in `<FM27_GAME_DIR>/FM27-BepInEx/BepInEx/plugins/FM27EngineTuner/` (omit `FM27-BepInEx/` for direct installs).
- **Clearing the replay cache**: normal deployments preserve it, and ZIP exports omit it. **Close all FM27 processes** before manually deleting `FM27EngineTuner.optc_cache.bin` and its `.bin.tmp` and `.bin.lock` companions from the plugin folder.
- **Build from source**:
  - Tests (pure source, `ConfigOnly` GUI): `cargo test --workspace`
  - **Windows x64** (Rust 1.89+ MSVC, Windows SDK `rc.exe`, .NET 8 SDK or VS Roslyn fallback): `.\scripts\build-release.ps1` → `dist/fm27-engine-tuner.exe`, `dist/FM27EngineTuner-v2.3.3-win64.zip`, `dist/SHA256SUMS.txt`
  - **macOS arm64** (Xcode + Metal toolchain, Rust 1.89+ with `rustup component add rust-src`, .NET 8 SDK, Python 3): `./scripts/build-release-macos.sh` → `dist/fm27-engine-tuner-macos-arm64`, `dist/FM27EngineTuner-v2.3.3-macos-arm64.zip`, `dist/SHA256SUMS-macos.txt`

## License & Disclaimer

MIT License ([LICENSE](LICENSE)), `Copyright (c) 2026 FM27 Engine Tuner Contributors`.

> This is an independent, unofficial fan project and is not affiliated with, endorsed by, or sponsored by Sports Interactive Limited or SEGA. *Football Manager* is a trademark of Sports Interactive Limited / SEGA. This repository contains original source code only and includes no game files, game code, or game data.
