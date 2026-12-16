# FM27 Engine Tuner

**English** · [繁體中文](docs/README.zh-TW.md) · [简体中文](docs/README.zh-CN.md) · [한국어](docs/README.ko.md) · [日本語](docs/README.ja.md)

FM27 Engine Tuner is a desktop workbench and BepInEx 6 plugin suite for Football Manager 27. It fully supports **FM 27.2.0 / 27.2.1** on **Windows x64** and **macOS on Apple Silicon (v2.3+)** with automatic runtime layout detection. If a future game update introduces an unrecognized extended layout, base attribute curves and AI role isolation stay active while Star Boost and Hero Mode pause automatically to prevent memory corruption. It fixes vanilla FM27's heavy compression of technical/mental ratings, adds tiered **Star Boost** and per-player **Hero Mode**, isolates all 89 in-match AI role evaluators from negative curves (with a persistent replay cache in v2.3.2+ so AI vs. AI highlights and replays stay consistent across game restarts), and introduces a full **3D 1vN Divergence Sandbox** and **Official Move Library** with opt-in, SHA-256-locked `sianim` animation patching. Changes hot-reload into FM27 without restarting the game and never touch save files.

![FM27 Engine Tuner v2.3 Overview](assets/docs/v23-system-overview.gif)
*End-to-end tour of the v2.3 desktop workbench in Light theme (with live **Light ↔ Dark** switching inside the Sandbox): **Attributes** (`Ctrl+1`), **Stars** (`Ctrl+2`), **Heroes** (`Ctrl+3`), **1vN 3D Sandbox** (`Ctrl+4`), and **Official Move Library** (`Ctrl+5`).*

---

## What's New in v2.3.2 — Replay & AI vs. AI Highlight Consistency

- **AI vs. AI Goal Highlights & Cross-Restart Replay Parity**: Unified background simulation and replay rules for **Star Boost** and **Hero Mode**, and added persistent storage for Option C vanilla snapshots (`FM27EngineTuner.optc_cache.bin`, up to `1,048,576` entries) so newly played matches stay consistent on replay — even after closing and reopening FM27.
- **Cleaner Simulation & Multi-Replay Stability**: Star Boost and Hero Mode now skip the engine's internal preview copies (shadow simulations), and back-to-back highlight/replay viewing across large multi-league saves is hardened against pooled match reuse.
- **Important Notes (Pre-v2.3.2 Matches & Hero Mode)**: Matches already played and saved **before v2.3.2** cannot be reconstructed retroactively and may still differ on replay; consistency starts with **new matches played on v2.3.2+**. For **Hero Mode**, choose your Hero roster upfront and avoid frequent swaps — adding/removing a Hero (or toggling Hero Mode) later affects replays of matches played *before* that change. *(By contrast, players naturally developing into or out of **Star Boost** tiers over a save never affect older replays.)*
- **Upgrade**: Close FM27, then re-run **Apply to FM27** with the `v2.3.2` app or extract the `v2.3.2` standalone ZIP. Your existing `levers.cfg`, `heroes.cfg`, and saves are preserved automatically.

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

All 54 modifiable attributes (`15–68`) behave differently above `100` in FM 27.2.0 / 27.2.1. Click **`Apply Recommended Setup`** (or import any external `levers.cfg`) to enable all **10 safe `127` slots** and lock every `<= 100` boundary automatically (`Ctrl+Z` undoable), or toggle `Cap 100 ↔ Cap 127` individually:

| Cap Rule | Count | Attributes | FM 27.2.0 / 27.2.1 Behavior & Guidance |
|---|---:|---|---|
| **Safe `127` — Fresh Boost** | `1` | `#41 Flair` | **Only** attribute with a genuine fresh-match lift above `100` (when tactical Creative Freedom `<= 15`; stays safely `< 120`). |
| **Safe `127` — Fatigue / OOP Shield** | `9` | `#20 Marking`, `#21 Off The Ball`, `#25 Vision`, `#32 Anticipation`, `#33 Decisions`, `#35 Positioning`, `#44 Work Rate`, `#67 Composure`, `#68 Concentration` | Fresh-capped at `100`, while `101–127` absorbs heavy match fatigue & `-2×/-3×` out-of-position drops (outfield Technical stats are OOP-exempt). |
| **Must Stay `<= 100` (Avoid >100)** | `13` | `#39/#40` Feet, `#49 Accel`, `#51 Strength`, `#53 Pace`, `#54 Jumping`, `#55 Leadership`, `#56 Dirtiness`, `#57 Balance`, `#61 Agility`, `#63 Injury`, `#65 Nat. Fitness`, `#66 Determination` | Critical guardrails: `#39/#40` Feet strictly `[1, 100]`, `#55/#66` `<= 101` (keeps Born Leader shouts), `#53 Pace` `<= 100` (prevents 4× tactical distortion), plus `#59 Consistency` & `#62 Important Matches` `>= 0`. |
| **Keep at `100` (Fresh-Capped)** | `31` | Remaining `15–68` attributes (outfield Technical & Goalkeeping) | Capped at `100` when fresh with little/no shield benefit; anchor FM 20 at `100` so ratings `16–20` stay separated cleanly. |

- **Option C — Engine-Level AI Role Isolation**: hooks all **89** In-Possession & Out-of-Possession AI role evaluators to read pure vanilla `1–100` snapshots so negative curves never wrap AI role math, drop key weights, or inflate suitability to `100%`.
- **Option C replay cache (v2.3.2+)**: persists vanilla snapshots to `FM27EngineTuner.optc_cache.bin` next to `levers.cfg` so AI vs. AI goal highlights and match replays stay consistent even after closing and reopening FM27. It grows on demand up to `1,048,576` entries (~`148 MiB` compacted; `224 MiB` hard file limit, plus extra temporary space during compaction).
- **Auto-Optimize & Safety Guards**: importing any `levers.cfg` / `.zip` / `.rfpreset.json` preserves custom mixes, applies safe `127`/`100` rules, fixes mix totals (`Ctrl+Z` once for raw import, twice to revert), and pairs with **Match-State Preview** (`Fresh 100%` / `50% Cond` / `50% + OOP`) plus a 3-point `realfootball_native` coexistence guard.
- **macOS Apple Silicon (v2.3+)**: native GPUI + Metal 3D Sandbox using `StandaloneOSX` assets, plus `libfm27_engine_hook.dylib` with full Star Gate, Star Boost, Hero Mode, and Option C AI Role Isolation.

---

## Core Engine Tuning: Attribute Curves & Cross-Attribute Mixing

Vanilla FM27 flattens technical and mental separation through three stacked mechanics:
1. **Uneven pre-curve compression**: before entering the 1–50 match curve, **Technical (`0.60x + 40`)** is squeezed into `22–50` (span **28**), **Vision & Composure (`0.70x + 30`)** into `17–50` (**33**), and **Mental (`0.75x + 25`)** into `14–50` (**36**), while **Physical (`0.90x + 10`)** keeps `7–50` (**43**) and **Jumping Reach** skips compression completely.
2. **Steady physics vs. dice rolls**: **Pace (99.4%)**, **Jumping Reach / Stamina (100%)**, and **Acceleration (85.7%)** read almost deterministically every tick, whereas **93.0%** of Mental checks (**Decisions 96%**, **Marking 99%**) and **62.0%** of Technical checks (**Technique 77%**) roll dice before acting.
3. **FM 27.2.0 / 27.2.1's `<= 100` cap & dual-anchor curves**: built-in presets (`Balanced`, `Gentle 50%`, `Vanilla Pace`, `Mod Off`) anchor expanding categories at **FM 20 = raw `100`** and stretch downward into the uncapped negative range (safeguarded by AI role isolation), while gently compressing Pace/Accel around **FM 12** — plus optional **`Watched Only`** (`scope watched_only`) to keep background AI vs AI matches vanilla, UI zoom (`Aa 100%` / `Ctrl +`/`−`/`0`), and 5-language auto-detection.

![FM27 Engine Tuner — Attribute Curve Tuning (#38 Technique on Balanced)](assets/docs/gui-technical-en.png)
*1. **Attribute curve tuning (`#38 Technique` on `Balanced`)**: inspect how `Gap ×1.65` restores effective span from `22–50` to `3–50` alongside Match-State Preview, AI-isolation badges, and steady vs. RNG read breakdowns.*

> [!TIP]
> **Cross-Attribute Mixing (`mix`) — Turn One-Dimensional Stat-Sticks Into Complete Footballers**
> Before the match curve runs, any attribute can blend weighted percentages of original pre-remap ratings (`Sum = 100%`, zero chaining). Real examples built into **`Balanced`**:
> - **`#54 Jumping Reach` = `75%` Jumping + `15%` Heading + `10%` Bravery** — pure tall jumpers with poor Heading/Bravery no longer dominate every aerial duel on height alone.
> - **`#17 Finishing` = `70%` Finishing + `15%` Composure + `10%` Technique + `5%` Anticipation** — cool-headed technical strikers convert 1v1s more reliably than a single raw Finishing number.
> - **`#25 Vision` = `55%` Vision + `30%` Passing + `10%` Technique + `5%` Decisions** — links playmaking Vision with real Passing execution and football IQ.

![FM27 Engine Tuner — Cross-Attribute Mixing & 127 Shield (#25 Vision)](assets/docs/gui-mix-en.png)
*2. **Cross-Attribute Mixing & `127` Shield (`#25 Vision`)**: drag live **Linked Attributes** weights (`55% Vision + 30% Passing + 10% Technique + 5% Decisions = 100%`), add any source attribute with `+`, and toggle **`Cap 100 · Standard` ↔ `Cap 127 · Shield`** directly.*

| Category | Pre-Compression | Dice Roll % | Vanilla Span (`1–20`) | `Balanced` Span (`1–20`) | `Balanced` Adjustment |
|---|---|---:|:---:|:---:|---|
| **Technical** *(Technique, Passing, Dribbling, Finishing…)* | `0.60x + 40` | **62.0%** | `22–50` **(28)** | `3–50` **(47)** | `1.65x - 65` (FM 20 anchor) + Technique/Composure/Vision mixes |
| **Vision & Composure** | `0.70x + 30` | **82%–85%** | `17–50` **(33)** | `2–50` **(48)** | `1.45x - 45` (FM 20 anchor) + Passing/Decisions feeds |
| **Mental** *(Decisions, Anticipation, Positioning, Marking…)* | `0.75x + 25` | **93.0%** | `14–50` **(36)** | `2–50` **(48)** | `1.35x - 35` (FM 20 anchor) to counter dice noise |
| **Physical** *(Pace, Acceleration, Jumping)* | `0.90x + 10` *(Jumping exempt)* | **1%–10%** | `7–50` **(43)** | `11–47` **(36)** | Mild `0.85x + 9` (FM 12 anchor); Heading/Bravery into Jumping |

<details>
<summary><strong>Full FM 1–20 curve output table &amp; match-engine pipeline diagram</strong></summary>

| Rating (FM 1–20) | Technical (`0.60x+40`) | Vision & Composure (`0.70x+30`) | Mental (`0.75x+25`) | Pace & Accel (`0.90x+10`) |
|---:|:---:|:---:|:---:|:---:|
| **FM 1** | `22` → **`3`** *(13)* | `17` → **`2`** *(10)* | `14` → **`2`** *(8)* | `7` → **`11`** *(9)* |
| **FM 5** | `28` → **`13`** *(20)* | `24` → **`12`** *(18)* | `22` → **`13`** *(17)* | `16` → **`19`** *(18)* |
| **FM 10** | `35` → **`25`** *(30)* | `33` → **`25`** *(29)* | `31` → **`25`** *(28)* | `28` → **`28`** *(28)* |
| **FM 12** | `38` → **`30`** *(34)* | `36` → **`30`** *(33)* | `35` → **`30`** *(32)* | `32` → **`32`** *(32, anchor)* |
| **FM 16** | `44` → **`40`** *(42)* | `43` → **`40`** *(42)* | `43` → **`40`** *(41)* | `41` → **`40`** *(40)* |
| **FM 18** | `47` → **`45`** *(46)* | `47` → **`45`** *(46)* | `46` → **`45`** *(46)* | `46` → **`44`** *(45)* |
| **FM 20** | `50` → **`50`** *(50, anchor)* | `50` → **`50`** *(50, anchor)* | `50` → **`50`** *(50, anchor)* | `50` → **`47`** *(49)* |
| **Span (`20 − 1`)** | `28` → **`47`** *(37)* | `33` → **`48`** *(40)* | `36` → **`48`** *(42)* | `43` → **`36`** *(40)* |

*Format: `Vanilla → Balanced (Gentle 50%)`. `Gentle 50%` keeps all floors `>= -27` for external compatibility without role isolation.*

```mermaid
flowchart LR
    A["Player Attributes (FM 1-20)"] --> B["Attribute Mix + Dual-Anchor Remap (levers.cfg)"]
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
2. **Standalone ZIP**: extract **`FM27EngineTuner-v2.3.2-win64.zip`** into `<FM27_GAME_DIR>` (files land in `BepInEx\plugins\FM27EngineTuner\`). Exported ZIPs with animation patches also include `sianim_patches\apply_sianim_patches.ps1` (`-DryRun`) and `revert_sianim_patches.ps1`.

### macOS on Apple Silicon (v2.3+)

Requires **BepInEx 6 for macOS (IL2CPP, arm64)**. Select the folder **containing** `fm.app` (not `fm.app` itself).

1. **Desktop app**: download `fm27-engine-tuner-macos-arm64`, run `chmod +x fm27-engine-tuner-macos-arm64 && ./fm27-engine-tuner-macos-arm64`, pick a preset, and click **Apply to FM27**. If Gatekeeper blocks launch, verify `SHA256SUMS-macos.txt` before running `xattr -dr com.apple.quarantine fm27-engine-tuner-macos-arm64`.
2. **Manual ZIP**: extract `FM27EngineTuner-v2.3.2-macos-arm64.zip` into `<FM27_GAME_DIR>/FM27-BepInEx/` (or `<FM27_GAME_DIR>/` for direct BepInEx installs). Move Library and Sandbox read `fm.app` animations read-only; on-disk `sianim` patching and the optional in-game Hero Panel are Windows-only.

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
  - **Windows x64** (Rust 1.89+ MSVC, Windows SDK `rc.exe`, .NET 8 SDK or VS Roslyn fallback): `.\scripts\build-release.ps1` → `dist/fm27-engine-tuner.exe`, `dist/FM27EngineTuner-v2.3.2-win64.zip`, `dist/SHA256SUMS.txt`
  - **macOS arm64** (Xcode + Metal toolchain, Rust 1.89+, .NET 8 SDK, Python 3): `./scripts/build-release-macos.sh` → `dist/fm27-engine-tuner-macos-arm64`, `dist/FM27EngineTuner-v2.3.2-macos-arm64.zip`, `dist/SHA256SUMS-macos.txt`

## License & Disclaimer

MIT License ([LICENSE](LICENSE)), `Copyright (c) 2026 FM27 Engine Tuner Contributors`.

> This is an independent, unofficial fan project and is not affiliated with, endorsed by, or sponsored by Sports Interactive Limited or SEGA. *Football Manager* is a trademark of Sports Interactive Limited / SEGA. This repository contains original source code only and includes no game files, game code, or game data.
