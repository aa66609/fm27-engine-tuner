# FM27 Engine Tuner

**English** · [繁體中文](docs/README.zh-TW.md) · [简体中文](docs/README.zh-CN.md) · [한국어](docs/README.ko.md) · [日本語](docs/README.ja.md)

FM27 Engine Tuner is a desktop workbench and BepInEx 6 plugin suite for Football Manager 27 (FM 27.2.0+) on **Windows x64** and **macOS on Apple Silicon (v2.3+)**. I built it because vanilla FM27 compresses technical and mental attributes so heavily that raw pace and jumping end up deciding too many matches. The Rust + GPUI app spans five workspaces — **Attributes**, **Stars**, **Heroes**, **Sandbox**, and **Move Library** — showing how each rating maps into the match engine, letting you tune attribute curves, tiered **Star Boost**, and per-player **Hero Mode**, test 1vN duels side-by-side on a 3D tactical stage, browse FM27's official animations read-only, optionally apply SHA-256-verified `sianim` animation patches with one-click revert, manage your hero roster in-game through the optional **Hero Panel**, and apply changes straight into FM27 without restarting the game.

![FM27 Engine Tuner inspecting #38 Technique on Balanced](assets/docs/gui-technical-en.png)
*The Windows workbench inspecting `#38 Technique` on the `Balanced` preset: 54 modifiable attributes on the left, live vanilla vs. tuned curves in the middle, and match-engine usage notes on the right.*

---

## Why vanilla FM27 feels dominated by Pace and Jumping

Three mechanics in the default match engine combine to flatten technical and mental quality while letting physical stats carry far more weight than their 1–20 numbers suggest.

### 1. Uneven pre-curve compression

Before an attribute reaches the main 1–50 match curve, the engine applies a category floor that squeezes technical and mental stats much harder than physical ones:

- **Technical (`0.60x + 40`)**: a rating of 1 already starts at output **22**, while 20 reaches **50**. The whole 1–20 range spans only **28** points.
- **Vision & Composure (`0.70x + 30`)**: output runs **17–50** (span **33**).
- **Mental (`0.75x + 25`)**: output runs **14–50** (span **36**).
- **Physical (`0.90x + 10`)**: barely compressed at all, running **7–50** (span **43**), and **Jumping Reach** skips pre-compression altogether.

### 2. Steady physics vs. random dice rolls

Physical attributes are read almost deterministically on every tick. **Pace** is deterministic **99.4%** of the time (only 1 random check out of 156), **Jumping Reach** and **Stamina** are **100%**, and **Acceleration** is **85.7%**. They show up reliably on every sprint and aerial duel.

Mental and technical attributes work very differently: **93.0%** of mental checks and **62.0%** of technical checks go through a random dice roll before the player acts. That includes **Decisions (96%)**, **Anticipation (95%)**, **Marking (99%)**, **Positioning (98%)**, **Vision (82%)**, and **Technique (77%)**. Put heavy randomness on top of a 28-point technical gap, and raw pace easily drowns out a better passer or reader of the game.

### 3. Physical-heavy formulas and FM 27.2.0's `<= 100` cap

Several key contest formulas already lean physical. A 1v1 chase-down tackle weighs **83.3% physical stats vs. 16.7% Tackling**, cross target selection weighs **3x Jumping Reach vs. 1x Heading**, and going from Stamina 1 to 20 changes drain rate only from `1.11x` to `0.92x`.

FM 27.2.0 added another wrinkle: non-foot attributes are capped at `<= 100` before category compression runs (with specific verified exceptions for `#41 Flair` and 9 fatigue/out-of-position shields, detailed below). Older mods that pushed ratings past 100 ended up bunching everyone from FM 16 to FM 20 onto the exact same ceiling. Since v2.1.0, built-in presets use a **dual-anchor** curve instead. Expanding categories (Technical, Vision & Composure, Mental) anchor **FM 20 at raw `100`** and stretch the lower end into the negative range, which the match curve leaves uncapped. Pace and Acceleration stay anchored at **FM 12 (raw `60`)** and gently compress. Every point from 1 to 20 stays distinct, with no ceiling bunching at the elite end.

---

## How attributes flow into a match

```mermaid
flowchart LR
    A["Player Attributes (FM 1-20)"] --> B["Attribute Mix + Dual-Anchor Remap (levers.cfg)"]
    B --> C["Pre-Match Star Gate (Vanilla Check, Base Flair Floor + Player Traits)"]
    C --> D["FM 27.2.0 Cap (<= 100)"]
    D --> E["Category Compression"]
    E --> F["Match Curves"]
    F --> G["In-Match Hero Mode (heroes.cfg) + Star Boost (levers.cfg)"]
    G --> H["Steady Physics vs. Dice Roll"]
    H --> I["On-Pitch Action"]

    J["Hot-Reload (levers.cfg)"] -.-> B
    J -.-> C
    J -.-> G
    K["Hot-Reload (heroes.cfg)"] -.-> G
    L["Daily-Screen Hero Panel (FM27EngineTuner.Panel.dll)"] -.-> K
    M["Layout & Coexistence Guard (Auto-Disable on Mismatch / Conflict)"] -.-> B
    A --> N["Engine-Level AI Role Isolation (Vanilla 1-100 Snapshots, 89 Roles)"]
```

---

## Mental vs. Technical vs. Physical comparison

### Category summary

| Category | Category Compression | Dice Roll % | Vanilla Span (`1–20`) | `Balanced` Span (`1–20`) | What `Balanced` changes |
|---|---|---:|:---:|:---:|---|
| **Technical** *(Technique, Passing, Dribbling, Finishing, etc.)* | `0.60x + 40` | **62.0%** *(Technique 77%)* | `22–50` **(28)** | `3–50` **(47)** | Undoes compression (`1.65x - 65`, FM 20 anchor) and blends Technique, Composure, and Vision |
| **Vision & Composure** | `0.70x + 30` | **82%–85%** | `17–50` **(33)** | `2–50` **(48)** | Widens playmaker gap (`1.45x - 45`, FM 20 anchor) with Passing and Decisions feeds |
| **Mental** *(Decisions, Anticipation, Positioning, Marking, etc.)* | `0.75x + 25` | **93.0%** *(Decisions 96%, Marking 99%)* | `14–50` **(36)** | `2–50` **(48)** | Stretches mental separation (`1.35x - 35`, FM 20 anchor) so high-IQ players stand out despite roll noise |
| **Physical** *(Pace, Acceleration, Jumping)* | `0.90x + 10` *(Jumping exempt)* | **1%–10%** *(Pace 0.6%, Jumping 0%)* | `7–50` **(43)** | `11–47` **(36)** | Mildly tones down Pace/Accel (`0.85x + 9`, FM 12 anchor); blends Heading and Bravery into Jumping |

![FM27 Engine Tuner inspecting #33 Decisions (96% dice roll)](assets/docs/gui-mental-dice-en.png)
*`#33 Decisions` is the most frequently read attribute in the match engine (482 checks, **96% random dice roll**). `Balanced` opens its effective span from `14–50` (36) to `2–50` (48) while keeping FM 20 anchored at 50.*

![FM27 Engine Tuner inspecting #53 Pace (99.4% deterministic)](assets/docs/gui-physical-pace-en.png)
*`#53 Pace` runs **99.4% deterministically**, so every point shows up consistently. `Balanced` applies a mild `0.85x + 9` curve around FM 12 so quick players stay dangerous without running over everyone. If you want speed untouched, switch to `Vanilla Pace`.*

### End-to-end engine output across FM 1–20

Values below show exact FM 27.2.0 match-engine curve outputs (excluding temporary morale or fatigue modifiers) as `Vanilla → Balanced (Gentle 50%)`:

| Rating (FM 1–20) | Technical (`0.60x+40`) | Vision & Composure (`0.70x+30`) | Mental (`0.75x+25`) | Pace & Acceleration (`0.90x+10`) |
|---:|:---:|:---:|:---:|:---:|
| **FM 1** | `22` → **`3`** *(13)* | `17` → **`2`** *(10)* | `14` → **`2`** *(8)* | `7` → **`11`** *(9)* |
| **FM 5** | `28` → **`13`** *(20)* | `24` → **`12`** *(18)* | `22` → **`13`** *(17)* | `16` → **`19`** *(18)* |
| **FM 10** | `35` → **`25`** *(30)* | `33` → **`25`** *(29)* | `31` → **`25`** *(28)* | `28` → **`28`** *(28)* |
| **FM 12** | `38` → **`30`** *(34)* | `36` → **`30`** *(33)* | `35` → **`30`** *(32)* | `32` → **`32`** *(32, anchor)* |
| **FM 16** | `44` → **`40`** *(42)* | `43` → **`40`** *(42)* | `43` → **`40`** *(41)* | `41` → **`40`** *(40)* |
| **FM 18** | `47` → **`45`** *(46)* | `47` → **`45`** *(46)* | `46` → **`45`** *(46)* | `46` → **`44`** *(45)* |
| **FM 20** | `50` → **`50`** *(50, anchor)* | `50` → **`50`** *(50, anchor)* | `50` → **`50`** *(50, anchor)* | `50` → **`47`** *(49)* |
| **Span (`20 − 1`)** | `28` → **`47`** *(37)* | `33` → **`48`** *(40)* | `36` → **`48`** *(42)* | `43` → **`36`** *(40)* |

`Gentle 50%` also keeps every curve floor at `>= -27` (preventing negative-number overflow in AI role calculations even without role isolation). `Vanilla Pace` leaves Pace and Acceleration completely vanilla (`7–50`, span `43`) while keeping the rest of `Balanced`. `Mod Off` empties attribute rules in `levers.cfg` so curves run unmodded without uninstalling anything.

---

## FM 27.2.0 cap tiers, safety limits & AI role isolation

Full testing across all 54 modifiable attributes (`15–68`) in FM 27.2.0 shows that values above `100` and negative floors behave very differently from one attribute to the next. Both the desktop workbench and native **Match Plugin** enforce safety guardrails tailored to each tier.

### Four verified cap tiers for 54 attributes

| Tier | Count | Attributes | FM 27.2.0 behavior & guidance |
|---|---:|---|---|
| **Fresh-Safe Over-100** | `1` | `#41 Flair` | The **only** attribute that gets a real lift above `100` at full fitness: FM halves raw Flair before adding tactical Creative Freedom (0–20 scale), so whenever Creative Freedom is `15` or lower, values up to `127` deliver a genuine fresh-match boost while staying safely below the internal Flair danger limit (`< 120`). |
| **Fatigue & Out-of-Position Shields** | `9` | `#20 Marking`, `#21 Off The Ball`, `#25 Vision`, `#32 Anticipation`, `#33 Decisions`, `#35 Positioning`, `#44 Work Rate`, `#67 Composure`, `#68 Concentration` | Capped at `100` when fresh, while `101–127` acts as a buffer that absorbs heavy match fatigue and out-of-position penalties (`#44 Work Rate` buffers out-of-position and situational drops). Outfield Technical attributes do not take out-of-position penalties, so pushing them past `100` adds no out-of-position buffer. |
| **Avoid Over-100** | `13` | `#39 Left Foot`, `#40 Right Foot`, `#49 Acceleration`, `#51 Strength`, `#53 Pace`, `#54 Jumping Reach`, `#55 Leadership`, `#56 Dirtiness`, `#57 Balance`, `#61 Agility`, `#63 Injury Proneness`, `#65 Natural Fitness`, `#66 Determination` | Keep at `100` or below (see critical limits below) to avoid inverted cut-in angles and turn bias, lost touchline shout reactions, 4× squared tactical distortion, or skewed AI injury and substitution timing. |
| **Capped at 100 / Low Benefit** | `31` | All remaining `15–68` attributes (including outfield Technical & Goalkeeping slots) | Capped at `100` when fresh with little or no fatigue buffer; anchor FM 20 at `100` so ratings `16–20` stay cleanly separated. |

### Critical safety limits

The workbench flags unsafe limits immediately in all 5 languages:

- **`#39 Left Foot` & `#40 Right Foot` — strictly `[1, 100]`**: even though FM 27.2.0's main cap skips foot ratings, values above `100` invert cut-in angles, flip strong-foot turn bias negative, and distort out-of-position penalties, while values below `1` produce negative kick-speed scaling and sharply amplify out-of-position penalties.
- **`#55 Leadership` & `#66 Determination` — `<= 101`**: values of `102` or higher drop players out of the **Born Leader** window, stripping Born Leader status and reversing touchline shout morale swings (`#66 Determination` also delays AI fatigue substitutions).
- **`#59 Consistency` & `#62 Important Matches` — `>= 0`**: negative values break the pre-match form roll, triggering severe off-day penalties in nearly every match.
- **`#53 Pace` — `<= 100`**: values above `100` cause up to 4× squared distortion in AI tactical checks.

### Option C: engine-level AI role isolation (`role_isolation.rs`)

Without isolation, a floor of `lo <= -28` can cause overflow in vanilla AI scoring. With `hi > 100`, even a top player's in-possession **IP Avoid** score can wrap at `lo <= -35`. Keep `lo >= -27` when exporting to tools without isolation, as **Gentle 50%** does.

Stretching Technical and Mental curves below `0` restores full FM 1–20 separation on the pitch, but raw negative values inside FM27's AI role suitability math can wrap negative numbers back up to huge values on 12 role-sensitive attributes, drop key-attribute weights, or falsely inflate role suitability to `100%`.

To solve this inside the engine, the native **Match Plugin** hooks FM27's in-match AI role suitability evaluators across all **89** In-Possession and Out-of-Possession roles and evaluates them against read-only **vanilla `1–100` snapshots** captured before remapping (without altering live match player memory). As a result:

- **Live on-pitch gameplay** keeps the full negative-offset curves and cross-attribute mixes from `levers.cfg`.
- **In-match AI lineup, role suitability, and substitution decisions** read pure vanilla `1–100` ratings with no negative wraparound, no dropped key-attribute weights, and no inflated `100%` role scores (and older `.pkm` replays safely clamp any out-of-range inputs back into `1–100`).

---

## Star Boost (`levers.cfg`)

**Star Boost** gives elite, high-reputation flair players a tiered match-day presence so true world-class entertainers stand apart on the pitch. Tiers are evaluated top-down — **★★★ 3-Star** → **★★ 2-Star** → **★ 1-Star** — and the first matching tier wins. Goalkeepers are excluded automatically. Pre-match **Star Gate** checks every threshold against **vanilla pre-remap ratings** so custom curves in `levers.cfg` do not skew pre-match qualification, while in-match **Star Boost** (`Beyond Cap`) re-checks Current Ability/Reputation, post-gate **Base Flair**, and `Tries Tricks` without re-checking Technique.

**Star Boost** is **not limited by `Watched Only`** (**Attribute Scope** applies only to attribute curve and mix remapping in `levers.cfg`).

### Modes (`star_flair_mode`)

- **Off** (`off`): disabled; keeps 100% vanilla Flair behavior.
- **Vanilla Cap** (`vanilla_cap`): pre-match Star Gate only. Applies each tier's **Base Flair Floor** and match-scoped **Player Traits** while staying within vanilla's `50` live Flair ceiling.
- **Beyond Cap** (`beyond_cap`): pre-match Star Gate plus dual in-match hooks (primary pressing hook with a watched-match commentary fallback) that lift **Live Flair** above vanilla's `50` cap up to a **Live Flair Target** of `100`, with **Live Flair** protected by a hard safe ceiling of `105` (strictly `< 120` to keep internal match-engine formulas safe).
- Config-only diagnostic modes `pressing` and `commentary` also exist in `levers.cfg` for testing individual hook paths and are not shown in the UI.

### Default Star Boost tiers

Flair, Technique, and **Base Flair Floor** values use FM's internal `0–100` raw attribute scale (`75` = FM 15, `80` = FM 16, `82` = FM 16.4, `85` = FM 17, `88` = FM 17.6, `98` = FM 19.6):

| Tier | Qualification (vanilla pre-remap) | Base Flair Floor | Live Flair Target | Match-Scoped Player Traits |
|---|---|---:|---:|---|
| **★ 1-Star** | Current Ability `145` **or** Current Reputation `6500`; Flair `75`, Technique `75` | `80` | `45` | None |
| **★★ 2-Star** | Current Ability `158` **and** Current Reputation `7200`; Flair `82`, Technique `80` | `88` | `65` | `Tries Tricks`, `Uses Outside Of Foot` |
| **★★★ 3-Star** | Current Ability `170` **and** Current Reputation `8200`; Flair `88`, Technique `85` | `98` | `90` | `Tries Tricks`, `Attempts Overhead Kicks`, `Uses Outside Of Foot` |

> **Trait note**: `Runs With Ball Often` is intentionally opt-in and off by default across all tiers because it strongly affects AI dribbling and passing decisions.

---

## Hero Mode (`heroes.cfg`)

**Hero Mode** lets you hand-pick specific players by **Player ID** and give them tailored on-pitch flair regardless of their Current Ability or Current Reputation.

- **Isolated sibling config**: **Hero Mode** lives in its own `heroes.cfg` file next to `levers.cfg`. Clicking **Apply to FM27** writes `levers.cfg` and plugin DLLs without touching `heroes.cfg`; edits from the desktop **Heroes** workspace or the in-game **Hero Panel** write directly to `heroes.cfg`. A missing `heroes.cfg` cleanly resolves to **Off**, and an invalid `heroes.cfg` never degrades `levers.cfg` (at startup it disables **Hero Mode** safely; during hot-reload it keeps the last valid hero roster).
- **Roster & precedence**: list up to `64` players (`5` or fewer advised to preserve match pacing and star distinctiveness). Listed heroes bypass ability and reputation gates, take precedence over in-match **Star Boost** tiers (pre-match Star Gate floors and traits still apply if the player also qualifies pre-match), and apply to **all matches** (not limited by **Watched Only**).

### Modes (`hero_mode`)

- **Off** (`off`): disabled; cleanly restores any previously boosted players.
- **Log Only** (`observe`): dry-run logging that records matched heroes in `FM27EngineTuner.log` with `0` bytes written to match memory.
- **On** (`on`): active **Hero Mode**, applying each player's preset and custom overrides.

### Built-in Hero presets

| Preset (`heroes.cfg`) | Base Flair Floor | Live Flair | Live Dribbling Floor | Live First Touch Floor | Rare Boost (Rare Rate) | Clutch Boost | Extra Player Traits |
|---|---:|:---:|---:|---:|---|---|---|
| **Subtle** (`steady`) | `98` | `64–80` | `6` | `6` | `Off` (`33%`) | `Off` | None |
| **Showman** (`showman`, default for new heroes) | `98` | `85–100` | `25` | `6` | `Off` (`33%`) | `Off` | `Tries Tricks` |
| **All-Out** (`overload`) | `98` | `95–105` | `30` | `6` | `On Ball` (`75%`) | `Trailing`, `75'+`, `On-Ball 1v2+` (`+5` Live Flair capped at `105`; `+15%` Rare Rate up to `95%`) | `Tries Tricks`, `Uses Outside Of Foot`, `Attempts Overhead Kicks`, `Likes To Beat Opponent Repeatedly`, `Knocks Ball Past Opponent` |

### Per-player customization & safety guardrails

Every player on your hero roster inherits their chosen preset and can also override individual values (or you can customize the preset definitions directly in `heroes.cfg`):

- **Live Flair** band (`0–105`, hard safe ceiling `105`, strictly `< 120`), **Base Flair Floor** (`0–100`), **Live Dribbling Floor** (`0–30`), and **Live First Touch Floor** (`0–12`).
- **Rare Boost** (`Off` / `On Ball`) and **Rare Rate** (`33–100%`), plus **Clutch Boost** triggers (**Trailing**, **75'+**, **On-Ball 1v2+**).
- Optional **Trait Packs** (`Samba`, `Street`, `Acrobat`) or custom **Player Traits** (in the desktop app and `heroes.cfg`), opt-in `Runs With Ball Often` (applied only when the player has a natural attacking position rating of `15+` at LM/RM/LW/RW/AM/ST), and opt-in goalkeeper support (goalkeepers are skipped by default).
- **Penalty shootouts, mid-match edits & replays**: penalty-shootout live attribute refreshes are safely preserved and cleanly restored when turning **Hero Mode** **Off**. Because the in-match hooks hot-reload `levers.cfg` and `heroes.cfg` during live execution and also run on replay and highlight playback, wait until a match finishes before changing **Star Boost** or **Hero Mode** settings — mid-match edits can make live visuals diverge from the official match record, and changing settings afterward can cause replays of earlier `.pkm` matches to play out differently from their recorded results (the saved `.pkm` file itself is never modified).

---

## Daily-Screen In-Game Hero Panel (`FM27EngineTuner.Panel.dll`)

`FM27EngineTuner.Panel.dll` is an optional BepInEx 6 UI Toolkit addon that lets you manage **Hero Mode** directly inside FM27 without alt-tabbing to the desktop app.

- **Daily screens only**: automatically hides and disables itself on pre-match team selection, live matches, halftime, and replays.
- **Fast access with safe hotkeys**: open it from the top-bar button (placed to the left of Search) or via a customizable hotkey (`F1` by default). The panel never intercepts `Escape`, pauses its hotkey while typing in the panel's search box, and warns if you assign a key already used by known mods (`F8`, `F9`, `F10`, `Alt+S`, `Alt+T`, `Alt+1`–`Alt+9`, `Ctrl+Shift+B`).

### Four tabs

- **Heroes**: toggle **Hero Mode** (`Off` / `Log Only` / `On`), switch player presets (`Subtle` / `Showman` / `All-Out`), remove players, and adjust per-player overrides with atomic, conflict-safe writes to `heroes.cfg` that detect external modifications before saving.
- **Pick player**: search your loaded squad by name or shirt number, or open any player's profile page in FM27 (including players at other clubs) so they appear under **Viewing Player** for direct addition.
- **Compare**: review projected targets calculated from your current hero roster and custom overrides (**Live Flair** bands, floors, **Rare Rate**, and **Clutch Boost** uplifts — clearly marked as projected targets, not live match readings).
- **Settings**: pick the initial mode used when creating a new `heroes.cfg` (defaults to **Log Only**), inspect a read-only **Star Boost** summary synced from `levers.cfg`, customize the panel hotkey, select **Follow game** or any of the 5 supported languages, and view live status for the **Match Plugin**, **Panel Link**, **Top Bar Entry**, `heroes.cfg`, and **Attribute Scope**.

---

## 1vN Divergence Sandbox (`Ctrl+4`)

The **Sandbox** workspace lets you verify how your attribute curves, **Star Boost**, **Hero Mode**, and optional `sianim` animation patches change real on-pitch outcomes before entering a match. Both sides run the exact same FM 27.2.0 formulas and paired PCG32 random seed so you can see where **Vanilla FM27** and **Tuned** actually split.

### Free-Stage Sandbox & Broadcast Theater

The Sandbox and Move Library share a true 3D renderer (`stage3d`) that animates local FM27 player models on 86-bone rigs, with a 2.5D fallback. Switch between **Light** and **Dark** themes with WCAG AA contrast. In **Broadcast Theater**, pin the controls or let them hide during playback.

- **Same Player vs. Dual-Player PK**: keep both sides linked to isolate the effect of tuning, or unlock the right-hand player to compare two different profiles under the same conditions.

- **Dual-pod tactical stage (`Vanilla FM27` vs. `Tuned`)**: compares both actors side-by-side on an interactive turf pitch (`Drag to orbit · Scroll to zoom · Double-click to reset`) with **Broadcast**, **Close-up**, and **Top-Down** camera presets, **Dual / Vanilla / Tuned** focus switching (narrow viewports automatically focus the Tuned pod so mannequins stay readable), `0.25×` / `0.5×` / `1×` playback, single-frame stepping (`Space`, `Left`, `Right`), and toggleable tactical overlays (15°/20° narrow-cone veto, 45° forward cone, 110° rear-pursuit sector, 12m crowd-pressure lines, and exit-angle arrow).
- **Real PCG32 seeds, Find divergent & Divergence reel**: inspect or lock any hex seed (`#XXXXXXXX`), click **Find divergent** to scan up to 512 real PCG32 seeds in cancellable background chunks until a genuine Vanilla vs. Tuned split is found, or generate a 10-step **Divergence reel** to step through multiple real split duels in sequence.
- **5-Gate Causal Chain**: breaks every single duel down into five engine checkpoints — **1. Attributes & Flair Entry**, **2. 1vN Pressure & Attempt**, **3. Action Tier Trigger**, **4. 16-D Matcher & Demotion**, and **5. Defender Outcome** — highlighting the exact **First Split** and downstream **Cascade** gates. Clicking any gate row jumps the stage playhead straight to that moment of the duel.

### Live Sync, What-If overrides & Write Back

- **Live Sync · Workbench**: by default the Sandbox tracks your live **Attributes**, **Stars**, and **Heroes** workspaces with a 120ms debounced background recalculation.
- **Non-destructive What-If & two-stage Write Back**: expand **What-If** in the left rail to test temporary overrides — **Attribute Curve** preset, **Star Boost** mode, **Hero Mode** (`Off` / `On`), **Hero Preset** (`Subtle` / `Showman` / `All-Out`), **Clutch Boost Preview**, and `Watched` vs. `Simulated` match context — without mutating your main workbench. When you like a combination, click the 3-second two-stage armed **Write Back** button to commit those overrides to the main workbench (Attribute Curve and Star Boost write-backs support `Ctrl+Z` Undo, while Hero Mode/Preset changes save directly to `heroes.cfg`), or click **Reset** to discard them.

### Test Player, 360° Radar, statistics & synthetic fallback

- **Test Player & 1vN Scenario controls**: choose from **7 built-in player presets** (from `Low-CA Hero Test` and `Average Player` through `3-Star Maxed Superstar` and `GK Exclusion Control`) or quick-pick any player directly from your live **Hero Roster**, tweak 12 core attributes, **Current Ability**, **Reputation**, **Creative Freedom**, GK flag, and **18 verified Player Traits**. Pick from **8 built-in scenarios** (1v1 Frontal Take-On, 1v1 Rear-Chase Break, 1v1 Wing Cut-In, 1v2 Front Block + Rear Chase, 1v3 Box-Edge Triple Surround, Weak-Foot Rabona Cross, Aerial Overhead Kick, 25m Trivela Diagonal Pass) across all **4 Pitch Zones**, and drag up to 3 defenders and the exit direction directly on the **360° interactive radar**.
- **Statistical dossier**: runs a **10,000-trial parallel Monte Carlo comparison** (`Rare Skill`, `Flair Skill`, `Basic Skill`, `Special Kick`, `Defender Beaten`, `Dispossessed`, `RARE Demotion`), a **Hero 4-Tier Ladder** comparing current player, vanilla superstar, 3-Star Beyond Cap, and Hero Mode, and a **16-D Cost Breakdown** (`Tuned` / `Vanilla` / `Both`).
- **Works with or without FM27 installed**: when FM27's `shared/data/sianim/` folder is detected, the Sandbox drives its 16-D Motion-Matcher and player poses from FM27's real archives; when absent, it automatically switches to a calibrated built-in synthetic pool so all numerical simulations stay active.

---

## Official Move Library (`Ctrl+5`)

The **Move Library** is a read-only browser for `<FM27_GAME_DIR>\shared\data\sianim\`, decoding `pack.cat`, locomotion banks (`locomotion_male`, `locomotion_female`, `locomotion_official`), and FM27's 86-bone skeletons. In the **Floating Studio**, browse the filmstrip and inspect a clip in the floating panels. Press `H` to collapse the panels or enter **Theater** for uninterrupted playback.

- **Fast search & filtering**: search across 5 languages by move name, alias, or clip ID; filter by 10 categories (`Featured`, `Skills`, `Special Kicks`, `Dribbling`, `Defending`, `Goalkeeper`, `Celebrations`, `Locomotion`, `Pass & Header`, `Official & Misc`), rig gender (`All` / `Male` / `Female`), and **Archived** (`0:NONE`) clips. Step between clips with `[` / `]` and scrub frames with `Space` / `Left` / `Right`.
- **Solo inspection & technical dossier**: toggle **Mirror** and **Root Motion** path trails, inspect archive path, bank, action enum, and duration, jump straight to any ball touch via clickable **Contact Timeline** chips, and check **Ball Kinematics (`slot[91]`)** (`Out Speed`, `Out Elev.`, `In Speed`) alongside **Trigger & Trait Hints**.
- **Hidden Clip Unlock Bridge**: for any of the 7 archived unlockable clips, add or remove the clip from your patch list right from the dossier, choose clip-specific options (`Mode B` 0.37s vs. `Mode A` 5.60s on `skills_long_HEh`; `6:KICK_SKILL_RARE` vs. `1:KICK` on `pass_skill_HEe`), and click **Test in Sandbox →** to switch to the Sandbox with a matching scenario and scan for a divergent seed.

---

## Opt-In `sianim` Animation Patching, Backup & Revert

Animation patching is **strictly opt-in** and targets FM27 `27.2.0+2531741` only. Browsing and simulation never write to `shared/data/sianim/`. During normal deployment, **Also apply game animation patches** resets to unchecked every time you open **Apply to FM27**.

**Hidden Moves + 9999 recommendation dialog**: enabling Star Boost or Hero Mode, or entering the Sandbox, may prompt you to unlock all seven moves, raise the Basic / Flair / Rare thresholds to `9999`, or both. **Not now** skips the offer. **Tuner / Sandbox only** saves a local preview without changing game files. **Apply to FM27 now** explicitly installs the selected patches with the same verification and backup safeguards. Close FM27 before installing or reverting.

### What you can patch

- **Matcher Weights (`kick_skill_{basic,flair,rare}.json`)**: adjust `fallback_cost_threshold` (`150` vanilla up to `9999`) and `Root Position Direction` weight per tier, preview exact line-by-line JSON diffs in the Sandbox **Anim Patch** tab, and rely on the automatic **weight-renormalization paradox** guard — if lowering feature weights while keeping a low threshold would inflate remaining features through FM27's `1/sum(w)` normalization and raise demotions, the Sandbox flags it with a one-click **Set Threshold 9999** fix.
- **Hidden Move Unlocks (`pack.cat`)**: targeted 1-to-8 byte `slot[88]` action-tag patches for 7 official FM27 clips shipped archived at `0:NONE` (`#5098`/`#5099` Ronaldo Fenomeno Pendulum, `#5170`/`#5171` Standing Reverse Stepover, `#5130` Multi-Touch Long Skill Sequence `HEh`, `#4716` Flair Through-Pass `HEe`, and `#5253` Two-Footed Scissor Lunge Tackle).

### Safety lock, unoverwritable backup & one-click revert

- **SHA-256 version lock**: before any write, `pack.cat` is verified by size and SHA-256 against FM27 `27.2.0+2531741` vanilla (or a known tuner patch state). If a game update or another mod changes `pack.cat`, writing automatically locks (**Mismatch · Locked**, zero bytes written) without affecting **Move Library** browsing or BepInEx deployment.
- **One-time verified vanilla backup**: on the first opt-in patch, the tool copies verified vanilla `pack.cat`, all three `kick_skill_*.json` schemas, and a `manifest.json` to `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\backups\sianim-vanilla\`. This backup is never overwritten, subsequent patches always re-apply cleanly from the vanilla backup with atomic staging and rollback (safe if FM27 holds a file lock), and a 4-second two-stage armed **Revert Vanilla sianim** button in both **Apply to FM27** and the Sandbox **Anim Patch** tab restores the vanilla files and re-verifies SHA-256.
- **Standalone ZIP scripts**: when animation patch changes are active, **Export Mod ZIP** appends a `sianim_patches/` folder containing modified schemas, `pack_patch_manifest.json`, and zero-dependency PowerShell scripts (`apply_sianim_patches.ps1` with `-DryRun` support, plus `revert_sianim_patches.ps1`).

---

## What's in the tool

On both platforms, the desktop app and the native **Match Plugin** share the same pure-Rust core (`fm27-tuner-core`), and the **Sandbox** (`fm27-sandbox`) runs that same core against FM 27.2.0 match formulas so curves, targets, and 1vN simulations stay aligned with what runs in matches. Everything in this repo is written from scratch in Rust and minimal C# with no bundled third-party binaries.

- **Five workspace tabs & Compare view**: switch seamlessly across **Attributes** (`Ctrl+1`), **Stars** (**Star Boost**, `Ctrl+2`), **Heroes** (**Hero Mode**, `Ctrl+3`), **Sandbox** (`Ctrl+4`), and **Move Library** (`Ctrl+5`) from a unified top navigation bar with live status indicators, modified/roster/clip counters, and quick language switching, plus a **Compare** tab to inspect projected match-engine targets before applying changes.
- **Four original FM 27.2.0 presets (no built-in third-party presets)**: `Balanced` aligns Technical, Vision & Composure, and Mental onto the same clean scale (`FM 10 → 25`, `12 → 30`, `16 → 40`, `18 → 45`, `20 → 50`) with 13 balanced (`100%`) cross-attribute mixes. `Gentle 50%` cuts the adjustment in half while keeping every floor at `>= -27`, `Vanilla Pace` leaves speed alone, and `Mod Off` clears attribute rules in `levers.cfg`.
- **Automatic `levers.cfg` optimization & one-click Option C setup for FM 27.2.0**: import any external `levers.cfg`, `.zip`, `.rfpreset.json`, or pasted config and the app automatically optimizes it for FM 27.2.0 — keeping every custom cross-attribute mix intact, enabling all 10 safe `127` attributes (`#41 Flair` + 9 Fatigue & Out-of-Position Shields), bringing non-127 caps cleanly back to `100` without bunching up ratings `16–20`, locking `#39/#40` feet to `[1, 100]` and `#59 Consistency` / `#62 Important Matches` to `>= 0`, evening out mix totals that don't sum to `100%` (`100.1% → 100%`), and keeping negative curve floors protected by native AI role isolation. Want the untouched file instead? Press **`Ctrl+Z` once** to revert to the exact raw imported config, or **`Ctrl+Z` twice** to return to your setup before import. Loading an older saved profile that still has FM 27.2.0 cap warnings or off-unit mix sums auto-optimizes the same way (press **`Ctrl+Z` once** for the saved copy, or click **`Update`** to persist), while clean saved profiles preserve your manual `100` vs `127` choices untouched. Whenever any FM 27.2.0 adjustment is available on your current config, both the workbench banner and the **`Diffs`** popover offer one clear button — **`Apply Recommended Setup`** — and you can still toggle `100 ↔ 127` individually on any of the 10 supported attributes.
- **Compact Match-State Preview & Compare cap cues**: switch between **`Fresh 100%`**, **`50% Cond`**, and **`50% + OOP`** (cycling Makeshift, Competent, and Accomplished out-of-position familiarity) right inside the workbench to see how fatigue and out-of-position drops interact with `101–127` shields, `#41 Flair`'s fresh boost, and outfield Technical attributes being exempt from out-of-position penalties. In the **Compare** tab, `#38 Technique` shows a fresh-cap cue when pushed past `100`, while `#41 Flair` reflects its genuine fresh lift.
- **Opt-in `Watched Only` Attribute Scope (`scope watched_only`)**: toggle the top-bar **Watched Only** pill (or the switch inside the **Apply to FM27** dialog) to keep background unwatched Full Detail AI vs AI matches, pre-kickoff Instant Result, and Holiday sims 100% vanilla while remapping only live matches you enter to watch (including scheduled spectated AI vs AI). Default remains **All Matches** for full backward compatibility. **Scope boundary**: **Watched Only** applies **only** to attribute curve and mix remapping in `levers.cfg` — **Star Boost** and **Hero Mode** are not limited by **Watched Only** and apply to all matches.

![FM27 Engine Tuner Apply to FM27 dialog with Attribute Scope set to Watched Only](assets/docs/gui-deploy-scope-en.png)
*The **Watched Only** toggle in the top bar and inside the **Apply to FM27** confirmation dialog keeps background Full Detail AI vs AI matches 100% vanilla for attribute remapping while tuning only the matches you watch.*

- **Hot-reload, AI role isolation & runtime safety guards**: the native **Match Plugin** watches both `levers.cfg` and `heroes.cfg` timestamps (and reloads immediately after **Hero Panel** saves), so applying changes while FM27 is running (including toggling `Mod Off` or updating your hero roster) takes effect without restarting FM27 (on the next match for attribute curves; avoid changing **Star Boost** or **Hero Mode** mid-match). Half-written or invalid files are ignored without breaking the last valid rules. Before remapping, the hook verifies the player attribute block layout, isolates all 89 in-match AI role evaluators (in and out of possession) onto vanilla `1–100` snapshots, and checks for conflicting hooks on the same vtable slot. The three-point coexistence guard checks for `realfootball_native.dll` at startup, immediately before installing hooks, and during play to catch late loads. A conflict or layout mismatch disables remapping and logs an `[ERROR]`. *(Custom rules on `#55 Leadership` apply only to live in-match checks; the pre-match cached tier stays vanilla.)*
- **54 attributes, 17 formulas, 16 glossary entries**: position slots stay locked out of editing, while all 54 player attributes display verified FM 27.2.0 cap-tier badges, safety warnings, live curves, steady vs. dice-roll breakdowns, 17 plain-language match formulas, and hoverable glossary tooltips.
- **Five languages with automatic detection**: ships with **English**, **Traditional Chinese**, **Simplified Chinese**, **Korean**, and **Japanese**. First launch uses your Windows display language or macOS locale, with **System Default (Auto)** at the top of the switcher.
- **UI zoom and window auto-scale**: click the **`Aa 100%`** pill in the bottom bar (or press **`Ctrl +` / `Ctrl −` / `Ctrl 0`**, or **`Ctrl + Scroll Wheel`**) to step manual zoom between `90%` and `150%` or toggle auto-scaling with window size. Scaling uses logical viewport pixels so it never stacks on top of Windows DPI, keeps a `1200 × 740` minimum canvas guard so layouts don't clip, and remembers your preferred zoom when a smaller window temporarily caps it.

![FM27 Engine Tuner UI Scale popover open above status bar](assets/docs/gui-zoom-popover-en.png)
*The `Aa` zoom popover above the bottom status bar, showing manual zoom steps, shortcut hints, the window auto-scale toggle, and the live scale breakdown.*

- **Coordinated atomic deployment & active conflict scanning**: auto-finds FM27 across Steam, Epic, Xbox / PC Game Pass, and local drives (skipping Pre-Game Editor folders) and installs into `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\`. Opening **Apply to FM27** actively scans `BepInEx\plugins\` for `realfootball_native.dll` or other conflicting levers plugins and displays a non-blocking warning card with a one-click button to open the plugins folder. **Apply to FM27** validates `levers.cfg` before touching any DLL, coordinates atomic updates and rollback across the plugin DLLs (`FM27EngineTuner.dll`, `fm27_engine_hook.dll`, and optional `FM27EngineTuner.Panel.dll`), leaves `heroes.cfg` untouched, and on existing compatible locked installs still writes and hot-reloads `levers.cfg` while FM27 is running.
- **Opt-in `sianim` safety**: animation patches are off by default and protected by SHA-256 verification, a permanent vanilla backup, and one-click revert.

---

## Install & how to tell it's working

### macOS on Apple Silicon (v2.3+)

The native GPUI app renders the 3D Sandbox with Metal using FM27's `StandaloneOSX` assets. The native hook, `libfm27_engine_hook.dylib`, covers all v2.3 features: **Pre-match Star Gate**, **In-match Star Boost** and **Hero Mode**, and **Option C AI Role Isolation**.

On macOS, **Move Library** and **1vN Sandbox** read animations directly from `fm.app` in read-only mode. Apple code signing protects the app bundle, so on-disk `sianim` patches and the `.ps1` scripts in exported ZIPs are **Windows-only**.

1. Install BepInEx 6 for macOS (IL2CPP, arm64). The game folder is the folder **containing** `fm.app`, not the app bundle itself. The workbench checks Steam libraries automatically.
2. Download `fm27-engine-tuner-macos-arm64`. In Terminal, run `chmod +x fm27-engine-tuner-macos-arm64` and `./fm27-engine-tuner-macos-arm64` from the download folder. Choose a preset and click **Apply to FM27**.
   If macOS blocks launch, verify the download against `SHA256SUMS-macos.txt` before running `xattr -dr com.apple.quarantine fm27-engine-tuner-macos-arm64` and trying again.
3. For a manual install instead, extract `FM27EngineTuner-v2.3.0-macos-arm64.zip` into `<FM27_GAME_DIR>/FM27-BepInEx/` (or `<FM27_GAME_DIR>/` for a direct BepInEx install). The ZIP already includes `BepInEx/plugins/FM27EngineTuner/`. Start FM27 through the BepInEx launcher and check `FM27EngineTuner.log` in the plugin folder. The optional in-game panel is not bundled on Mac.

### Windows x64

You'll need **BepInEx 6 (IL2CPP x64)** installed in your `<FM27_GAME_DIR>` folder first.

#### Using the desktop app (recommended)

1. Open **`fm27-engine-tuner.exe`** and pick a preset (`Balanced`, `Gentle 50%`, `Vanilla Pace`, `Mod Off`) or customize curves (`Ctrl+1`), **Star Boost** (`Ctrl+2`), **Sandbox** experiments (`Ctrl+4`), and **Move Library** previews (`Ctrl+5`).
2. Open **Apply to FM27**. If the scan finds `realfootball_native.dll` or another conflicting `levers` plugin, use the folder button to open `BepInEx\plugins\` and remove the conflict first. Leave **Also apply game animation patches** unchecked to update only the plugin folder, or close FM27 and check it to install your `sianim` changes. Once the plugin folder is installed, you can also configure **Hero Mode** in the **Heroes** workspace (`Ctrl+3`).
3. Launch or restart FM27 once so BepInEx loads `FM27EngineTuner.dll`, `FM27EngineTuner.Panel.dll`, and `fm27_engine_hook.dll`. After that, any time you edit settings and click **Apply to FM27** — or save hero changes from the desktop **Heroes** workspace or the in-game **Hero Panel** — the updated `levers.cfg` or `heroes.cfg` reloads automatically without restarting FM27. *(If you applied opt-in `sianim` animation patches, close FM27 before applying or reverting so Windows does not lock `pack.cat`.)*

#### Using the standalone ZIP

Extract **`FM27EngineTuner-v2.3.0-win64.zip`** into `<FM27_GAME_DIR>` so the files sit in `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\`. You can edit `levers.cfg` (or create/edit a sibling `heroes.cfg`) in any text editor, empty or delete `levers.cfg` to turn attribute remapping off, or manage **Hero Mode** directly inside FM27 via the daily-screen **Hero Panel**. If you exported a custom Mod ZIP with active animation overrides, run `sianim_patches\apply_sianim_patches.ps1 -Fm27Dir "<FM27_GAME_DIR>"` (add `-DryRun` to verify first) and `revert_sianim_patches.ps1` to restore vanilla files.

### Checking `FM27EngineTuner.log`

After playing a match, open `FM27EngineTuner.log` in the plugin directory for your platform. Healthy runs show:

- `Hook installed`: the pre-match hook loaded on startup and hot-reload is active.
- `In-match pressing hook installed` / `In-match commentary fallback hook installed`: the in-match hooks for **Star Boost** (`Beyond Cap`) and **Hero Mode** loaded cleanly.
- `AI role isolation` *(in-possession & out-of-possession hooks installed)*: engine-level AI role isolation is active, routing all 89 in-match AI role suitability evaluators to read-only vanilla `1–100` snapshots.
- `Players remapped`: players were processed on match entry, along with the active channel, rule counts, and **Attribute Scope**.
- `Players skipped by scope=watched_only`: when **Watched Only** is enabled, background Full Detail AI vs AI matches were skipped for attribute remapping and kept 100% vanilla.
- `Pre-match Star Gate applied` / `In-match Star Boost`: **Star Boost** matched qualifying players pre-match and/or lifted their **Live Flair** in-match.
- `Hero Observe` / `Hero Mode`: **Hero Mode** matched configured players in **Log Only** dry-run mode (`0` bytes written) or active **On** mode.
- `Hot-reloaded levers.cfg` / `Hot-reloaded heroes.cfg` / `Panel reloaded heroes.cfg`: config updates applied while FM27 was open (from the desktop app, text editor, or in-game **Hero Panel**) were picked up automatically.

| What you see | What it means and what to do |
|---|---|
| `Mod Off` *(0 active rules)* | `levers.cfg` is empty or missing. Apply `Balanced` (or another preset) and start your next match. *(Does not disable `heroes.cfg`.)* |
| `Ignored invalid heroes.cfg` *(or `Hot-reload` / `Panel reload ignored invalid heroes.cfg`)* | `heroes.cfg` has a syntax or range error. At startup **Hero Mode** is disabled safely while `levers.cfg` stays active; on reload the previous valid hero roster is kept. Fix `heroes.cfg` in a text editor (or delete/rename it before recreating it in the app or panel). |
| **Hero Panel** shows **Match Plugin outdated** / **Update needed** | The installed `fm27_engine_hook.dll` is from an older release without Hero Panel support (or was locked while FM27 was running during an update). Close FM27, click **Apply to FM27** (or extract the latest standalone ZIP), and restart the game. |
| `[ERROR]` naming `realfootball_native.dll` *(or another DLL already hooking a target vtable slot)* | A conflicting match-engine hook mod is loaded alongside `fm27_engine_hook.dll`. To prevent silent double-remapping, FM27 Engine Tuner cleanly auto-disabled itself. Remove the conflicting plugin from `<FM27_GAME_DIR>\BepInEx\plugins\` (or use the folder link in the **Apply to FM27** warning card) and restart FM27. |
| `Hook inactive` | The hook didn't activate at startup. Check the reason on that line and verify you have BepInEx 6 (IL2CPP x64) on a supported FM27 build. |
| `Attribute block layout mismatch` | The safety guard caught a layout change from a game update and disabled remapping to avoid a crash. Check for a newer release. |
| No `FM27EngineTuner.log` file at all | BepInEx didn't load `FM27EngineTuner.dll`. Check `<FM27_GAME_DIR>\BepInEx\LogOutput.log` to see if BepInEx 6 IL2CPP started properly. |

---

## FAQ

**Does this touch my save files or game files?**
Save files are never modified — attribute remapping, **Star Boost**, and **Hero Mode** run strictly in memory during match loading and live match execution. Switch to `Mod Off` / **Off** or delete `levers.cfg` and `heroes.cfg` at any time to return to vanilla. Game animation files (`shared/data/sianim/`) are also untouched by default; they are only patched when you choose **Apply to FM27 now** in the recommendation dialog or tick **Also apply game animation patches** during deployment, and a permanent SHA-256-verified vanilla backup lets you restore them in one click via **Revert Vanilla sianim**.

**What happens after an FM27 update?**
Before touching any match data, the native **Match Plugin** checks that the attribute block layout still looks right; if a patch moves memory offsets, it stops remapping and writes a clear error to `FM27EngineTuner.log` instead of crashing. Likewise, the opt-in `sianim` patcher checks `pack.cat`'s SHA-256 against FM27 `27.2.0+2531741` and automatically locks animation writes on any mismatch (**Move Library** browsing and BepInEx deployment remain unaffected).

**Can I use the Sandbox without FM27 installed on this PC?**
Yes. When `shared/data/sianim/` is not present, the **Sandbox** automatically uses its calibrated built-in synthetic pool so all 1vN math, 5-Gate causal attribution, 10,000-trial Monte Carlo statistics, and 2.5D stage playback continue working. Real 3D playback, the **Move Library** (`Ctrl+5`), and opt-in `sianim` patching require FM27's local `sianim` folder.

**Why do the presets stop at 100 in FM 27.2.0?**
Because FM 27.2.0 caps non-foot attributes at `<= 100` before category compression. Pushing most ratings past 100 just makes FM 16–20 players bunch up on the exact same ceiling, and certain attributes carry side effects (`#39/#40` feet must stay strictly in `[1, 100]`, `#55 Leadership` & `#66 Determination` `<= 101`, `#53 Pace` `<= 100`). Only `#41 Flair` gains a real fresh-match boost above `100` (when tactical Creative Freedom is `15` or lower), while 9 Mental, Vision, Composure, and Work Rate attributes can safely use `101–127` as a fatigue and out-of-position shield. Anchoring FM 20 at `100` and stretching downward keeps every rating from 1 to 20 separated cleanly.

**Do negative curve floors break AI lineup, role, or substitution decisions?**
No. The native **Match Plugin** includes engine-level **AI role isolation** across all 89 In-Possession and Out-of-Possession roles, feeding AI role suitability evaluators read-only vanilla `1–100` snapshots. That eliminates negative wraparound, dropped key-attribute weights, and false `100%` role inflation while live on-pitch gameplay keeps full negative-offset curves. (`Gentle 50%` also keeps every floor at `>= -27` if you ever export `levers.cfg` for external use.)

**Can I import an external `levers.cfg`, or run another levers mod alongside FM27 Engine Tuner?**
Yes — you can import any external `levers.cfg`, `.zip`, `.rfpreset.json`, or pasted config. On import, the app automatically preserves your custom mixes, enables all 10 safe `127` attributes, brings unsafe or ceiling-capped attributes back to `100`, locks feet (`[1, 100]`) and Consistency / Important Matches (`>= 0`), and evens out mix totals to `100%`. Press **`Ctrl+Z` once** if you want the untouched raw imported file, or **`Ctrl+Z` twice** to revert before import (and click **`Apply Recommended Setup`** in the workbench or **`Diffs`** popover anytime to re-apply recommendations). Do **not** run two levers hook mods simultaneously: **Apply to FM27** scans `BepInEx\plugins\` and warns if `realfootball_native.dll` or another levers plugin is present, and `fm27_engine_hook.dll` cleanly auto-disables itself with an `[ERROR]` log naming the conflicting DLL if both are loaded at runtime.

**Does `Watched Only` limit Star Boost or Hero Mode?**
No. **Attribute Scope** (`Watched Only` / `scope watched_only`) applies strictly to attribute curve and mix remapping in `levers.cfg`. Both **Star Boost** and **Hero Mode** apply to all matches.

**How does hot-reload work, and what about mid-match edits or `.pkm` replays?**
The hook monitors `levers.cfg` and `heroes.cfg` timestamps (and reloads immediately after **Hero Panel** saves). Broken or mid-write files are ignored without disturbing the last valid setup. Attribute remaps run before kickoff, so curve changes apply cleanly starting on the next match. Because in-match **Star Boost** and **Hero Mode** hooks also poll live and run during replay and highlight playback, wait until a match ends before editing them — mid-match edits can cause live visuals to diverge from the official match record, and changing settings afterward can make replays of earlier `.pkm` matches differ from their recorded results (the saved `.pkm` file on disk is never modified).

---

## Repository structure

```text
fm27-engine-tuner/
├── Cargo.toml                         # 5-member Cargo workspace
├── LICENSE                            # MIT License + trademark disclaimer
├── README.md                          # English README (default)
├── docs/
│   ├── README.zh-TW.md                # Traditional Chinese
│   ├── README.zh-CN.md                # Simplified Chinese
│   ├── README.ko.md                   # Korean
│   └── README.ja.md                   # Japanese
├── crates/
│   ├── core/                          # fm27-tuner-core: parser, simulator, 4 presets, Star Boost, Hero Mode & panel i18n (std-only)
│   ├── native-hook/                   # fm27-engine-hook (fm27_engine_hook.dll / libfm27_engine_hook.dylib)
│   ├── sandbox/                       # fm27-sandbox: 1vN simulator, 16-D Motion-Matcher, sianim decoder/pose solver & safe patcher
│   ├── stage3d/                       # fm27-stage3d: local FM27 model extraction & 86-bone 3D rendering (wgpu)
│   └── gui/                           # fm27-engine-tuner (GPUI 5-tab workbench, Free Stage & atomic deployer)
├── plugin/                            # .NET 6 C# BepInEx 6 (IL2CPP) loader (-> FM27EngineTuner.dll)
├── plugin-panel/                      # .NET 6 C# daily-screen Hero Panel (FM27EngineTuner.Panel.csproj -> FM27EngineTuner.Panel.dll)
├── assets/
│   ├── docs/                          # GUI screenshots used in documentation
│   └── icons/                         # Windows app icon resources (app.ico / app.rc)
├── scripts/
│   ├── build-panel.ps1                # Optional Hero Panel build helper (auto-detects local FM27 interop assemblies)
│   ├── build-release.ps1              # Windows release, ZIP and SHA-256 checksums
│   └── build-release-macos.sh         # Apple Silicon release, ZIP and SHA-256 checksums
└── .github/
    └── workflows/
        └── release.yml                # GitHub Actions CI & release workflow
```

## Local data paths

**macOS**

- `~/Library/Application Support/FM27EngineTuner/` — `profiles.json`, `settings.json` and `sandbox.json`
- `~/Library/Caches/FM27EngineTuner/` — 3D asset cache
- `<FM27_GAME_DIR>/FM27-BepInEx/BepInEx/plugins/FM27EngineTuner/` — loader, native hook, configuration and log. If `FM27-BepInEx/` is absent, omit that path component.

**Windows**

- Saved profiles: `%APPDATA%\FM27EngineTuner\profiles.json`
- Language and UI zoom settings: `%APPDATA%\FM27EngineTuner\settings.json`
- Sandbox animation patch draft: `%APPDATA%\FM27EngineTuner\sandbox.json`
- Plugin directory: `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\` (`FM27EngineTuner.dll`, optional `FM27EngineTuner.Panel.dll`, `fm27_engine_hook.dll`, `levers.cfg`, optional `heroes.cfg`, `FM27EngineTuner.log`)
- Verified vanilla `sianim` backup (opt-in): `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\backups\sianim-vanilla\` (`pack.cat`, `kick_skill_{basic,flair,rare}.json`, `manifest.json`)
- Hero Panel settings: `<FM27_GAME_DIR>\BepInEx\config\com.fm27enginetuner.panel.cfg`

## Building from source

### macOS on Apple Silicon

Install Xcode with the Metal toolchain, stable Rust, the .NET 8 SDK and Python 3. Run `./scripts/build-release-macos.sh [VERSION]` from the repository root. Omit `VERSION` to use the GUI crate version. The script runs the bundled-plugin tests and writes the executable, plugin ZIP and `SHA256SUMS-macos.txt` to `dist/`.

### Windows x64

Requirements:
- **Rust** 1.88+ (Edition 2024, `x86_64-pc-windows-msvc`)
- **Windows 10/11 SDK** (`rc.exe` for `assets/icons/app.ico`)
- **.NET 6+ SDK** (`.NET 8 SDK` recommended) for `plugin/FM27EngineTuner.Plugin.csproj` and `plugin-panel/FM27EngineTuner.Panel.csproj`

Run the full test suite from pure source without any prebuilt DLLs:

```powershell
cargo test --workspace
```

Without `--features bundle-plugin`, the GUI compiles in `ConfigOnly` mode so cloning and testing works out of the box.

To build the full bundled release (`v2.3.0`):

```powershell
.\scripts\build-release.ps1
```

This PowerShell 5.1-compatible script compiles `FM27EngineTuner.dll` and `fm27_engine_hook.dll`, calls `scripts/build-panel.ps1` to build `FM27EngineTuner.Panel.dll` automatically whenever local FM27 BepInEx and interop assemblies are detected (or skips it cleanly when game files are absent, such as on CI), stages them in `target/plugin-stage/`, builds `fm27-engine-tuner.exe` with `--features bundle-plugin`, and writes the final outputs to `dist/`:
- `dist/fm27-engine-tuner.exe`
- `dist/FM27EngineTuner-v2.3.0-win64.zip` (`6` entries when `FM27EngineTuner.Panel.dll` is included, or `5` without it)
- `dist/SHA256SUMS.txt`

## License & disclaimer

MIT License ([LICENSE](LICENSE)), `Copyright (c) 2026 FM27 Engine Tuner Contributors`.

> This is an independent, unofficial fan project and is not affiliated with, endorsed by, or sponsored by Sports Interactive Limited or SEGA. *Football Manager* is a trademark of Sports Interactive Limited / SEGA. This repository contains original source code only and includes no game files, game code, or game data.
