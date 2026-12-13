# FM27 Engine Tuner

**English** · [繁體中文](docs/README.zh-TW.md) · [简体中文](docs/README.zh-CN.md) · [한국어](docs/README.ko.md) · [日本語](docs/README.ja.md)

A desktop workbench (`fm27-engine-tuner.exe`) and BepInEx 6 plugin suite (`FM27EngineTuner.dll`, optional daily-screen `FM27EngineTuner.Panel.dll`, and the native **Match Plugin** `fm27_engine_hook.dll`) for Football Manager 27 (FM 27.2.0+). I built it because vanilla FM27 compresses technical and mental attributes so heavily that raw pace and jumping end up deciding too many matches. The Rust + GPUI app shows how each rating actually maps into the match engine, lets you tune attribute curves and cross-attribute blends, configure tiered **Star Boost** and per-player **Hero Mode**, manage your hero roster in-game through the optional **Hero Panel**, and apply changes straight into FM27 without restarting the game.

![FM27 Engine Tuner inspecting #38 Technique on Balanced](assets/docs/gui-technical-en.png)
*The Windows workbench inspecting `#38 Technique` on the `Balanced` preset: 54 modifiable attributes on the left, live vanilla vs. tuned curves in the middle, and match-engine usage notes on the right.*

---

## Why vanilla FM27 feels dominated by Pace and Jumping

Three mechanics in the default match engine combine to flatten technical and mental quality while letting physical stats carry far more weight than their 1–20 numbers suggest.

### 1. Asymmetric Stage-1 compression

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

FM 27.2.0 added another wrinkle: non-foot attributes are now capped at `<= 100` before Stage 1 runs. Older mods that pushed ratings past 100 ended up flattening everyone from FM 16 to FM 20 onto the exact same ceiling. Since v2.1.0, presets use a **dual-anchor** curve instead. Expanding categories (Technical, Vision & Composure, Mental) anchor **FM 20 at raw `100`** and stretch the lower end into the negative range, which the game leaves unclamped. Pace and Acceleration stay anchored at **FM 12 (raw `60`)** and gently compress. Every point from 1 to 20 stays distinct, with no flat-top at the elite end.

---

## How attributes flow into a match

```mermaid
flowchart LR
    A["Player Attributes (FM 1-20)"] --> B["Attribute Mix + Dual-Anchor Remap (levers.cfg)"]
    B --> C["Pre-Match Star Gate (Vanilla Check, Base Flair Floor + Player Traits)"]
    C --> D["FM 27.2.0 Cap (<= 100)"]
    D --> E["Stage 1 Category Compression"]
    E --> F["Stage 2 Match Curves"]
    F --> G["In-Match Hero Mode (heroes.cfg) + Star Boost (levers.cfg)"]
    G --> H["Steady Physics vs. Dice Roll"]
    H --> I["On-Pitch Action"]

    J["Hot-Reload (levers.cfg)"] -.-> B
    J -.-> C
    J -.-> G
    K["Hot-Reload (heroes.cfg)"] -.-> G
    L["Daily-Screen Hero Panel (FM27EngineTuner.Panel.dll)"] -.-> K
    M["Layout Safety Check (Auto-Disable on Mismatch)"] -.-> B
```

---

## Mental vs. Technical vs. Physical comparison

### Category summary

| Category | Stage-1 Compression | Dice Roll % | Vanilla Span (`1–20`) | `Balanced` Span (`1–20`) | What `Balanced` changes |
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

Values below show exact FM 27.2.0 two-stage main-curve outputs (excluding temporary morale or fatigue modifiers) as `Vanilla → Balanced (Gentle 50%)`:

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

`Vanilla Pace` leaves Pace and Acceleration completely vanilla (`7–50`, span `43`) while keeping the rest of `Balanced`. `Mod Off` empties attribute rules in `levers.cfg` so curves run unmodded without uninstalling anything.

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

## What's in the tool

Both the desktop app (`fm27-engine-tuner.exe`) and the native **Match Plugin** (`fm27_engine_hook.dll`) share the same pure-Rust core (`fm27-tuner-core`), so the curves and projected targets you preview in the GUI match what runs in matches. Everything in this repo is written from scratch in Rust and minimal C# with no bundled third-party binaries.

- **Three desktop workspaces & Compare tab**: switch across **Attributes** (`Ctrl+1`), **Stars** (**Star Boost**, `Ctrl+2`), and **Heroes** (**Hero Mode**, `Ctrl+3`) in the desktop workbench, plus a **Compare** tab to inspect projected match-engine targets before applying changes.
- **Four built-in FM 27.2.0 presets**: `Balanced` aligns Technical, Vision & Composure, and Mental onto the same clean scale (`FM 10 → 25`, `12 → 30`, `16 → 40`, `18 → 45`, `20 → 50`) with 13 normalized (`1.000`) cross-attribute mixes. `Gentle 50%` cuts the adjustment in half, `Vanilla Pace` leaves speed alone, and `Mod Off` clears attribute rules in `levers.cfg`.
- **Opt-in `Watched Only` Attribute Scope (`scope watched_only`)**: toggle the topbar **Watched Only** pill (or the switch inside the **Apply to FM27** dialog) to keep background unwatched Full Detail AI vs AI matches, pre-kickoff Instant Result, and Holiday sims 100% vanilla while remapping only live matches you enter to watch (including scheduled spectated AI vs AI). Default remains **All Matches** for full backward compatibility. **Scope boundary**: **Watched Only** applies **only** to attribute curve and mix remapping in `levers.cfg` — **Star Boost** and **Hero Mode** are not limited by **Watched Only** and apply to all matches.

![FM27 Engine Tuner Apply to FM27 dialog with Attribute Scope set to Watched Only](assets/docs/gui-deploy-scope-en.png)
*The **Watched Only** toggle in the top bar and inside the **Apply to FM27** confirmation dialog keeps background Full Detail AI vs AI matches 100% vanilla for attribute remapping while tuning only the matches you watch.*

- **Hot-reload & layout safety check**: the native **Match Plugin** watches both `levers.cfg` and `heroes.cfg` timestamps (and reloads immediately after **Hero Panel** saves), so applying changes while FM27 is running (including toggling `Mod Off` or updating your hero roster) takes effect without restarting FM27 (on the next match for attribute curves; avoid changing **Star Boost** or **Hero Mode** mid-match). Half-written or invalid files are ignored without breaking the last valid rules. Before remapping, the hook also verifies the player attribute block layout and safely turns itself off if a future game patch shifts memory offsets. *(Custom rules on `#55 Leadership` apply only to live in-match checks; the pre-match cached tier stays vanilla.)*
- **54 attributes, 17 formulas, 16 glossary entries**: position slots stay locked out of editing, while all 54 player attributes can be inspected with live curves, steady vs. dice-roll breakdowns, 17 plain-language match formulas, and hoverable glossary tooltips. You can also import `levers.cfg`, `.zip` archives, `.rfpreset.json` files, or pasted config text.
- **Five languages with Windows auto-detect**: ships with **English**, **Traditional Chinese**, **Simplified Chinese**, **Korean**, and **Japanese**. First launch picks up your Windows display language automatically, with **System Default (Auto)** at the top of the switcher.
- **UI zoom and window auto-scale**: click the **`Aa 100%`** pill in the bottom bar (or press **`Ctrl +` / `Ctrl −` / `Ctrl 0`**, or **`Ctrl + Scroll Wheel`**) to step manual zoom between `90%` and `150%` or toggle auto-scaling with window size. Scaling uses logical viewport pixels so it never stacks on top of Windows DPI, keeps a `1200 × 740` minimum canvas guard so layouts don't clip, and remembers your preferred zoom when a smaller window temporarily caps it.

![FM27 Engine Tuner UI Scale popover open above status bar](assets/docs/gui-zoom-popover-en.png)
*The `Aa` zoom popover above the bottom status bar, showing manual zoom steps, shortcut hints, the window auto-scale toggle, and the live scale breakdown.*

- **Coordinated atomic deployment**: auto-finds FM27 across Steam, Epic, Xbox / PC Game Pass, and local drives (skipping Pre-Game Editor folders) and installs into `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\`. **Apply to FM27** validates `levers.cfg` before touching any DLL, coordinates atomic updates and rollback across the plugin DLLs (`FM27EngineTuner.dll`, `fm27_engine_hook.dll`, and optional `FM27EngineTuner.Panel.dll`), leaves `heroes.cfg` untouched, and on existing compatible locked installs still writes and hot-reloads `levers.cfg` while FM27 is running. If you previously installed any other match-engine-modifying mod, remove it from `BepInEx\plugins\` first to avoid conflicts.

---

## Install & how to tell it's working

You'll need **BepInEx 6 (IL2CPP x64)** installed in your `<FM27_GAME_DIR>` folder first.

### Using the desktop app (recommended)

1. Open **`fm27-engine-tuner.exe`** and pick a preset (`Balanced`, `Gentle 50%`, `Vanilla Pace`, `Mod Off`) or customize curves and **Star Boost** (`Ctrl+2`).
2. Click **Apply to FM27**. If you have any other match-engine-modifying mod installed under `BepInEx\plugins\`, remove it first to avoid conflicts. Once the plugin folder is installed, you can also configure **Hero Mode** in the **Heroes** workspace (`Ctrl+3`).
3. Launch or restart FM27 once so BepInEx loads `FM27EngineTuner.dll`, `FM27EngineTuner.Panel.dll`, and `fm27_engine_hook.dll`. After that, any time you edit settings and click **Apply to FM27** — or save hero changes from the desktop **Heroes** workspace or the in-game **Hero Panel** — the updated `levers.cfg` or `heroes.cfg` reloads automatically without restarting FM27.

### Using the standalone ZIP

Extract **`FM27EngineTuner-v2.3.0-win64.zip`** into `<FM27_GAME_DIR>` so the files sit in `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\`. You can edit `levers.cfg` (or create/edit a sibling `heroes.cfg`) in any text editor, empty or delete `levers.cfg` to turn attribute remapping off, or manage **Hero Mode** directly inside FM27 via the daily-screen **Hero Panel**.

### Checking `FM27EngineTuner.log`

After playing a match, open `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\FM27EngineTuner.log`. Healthy runs show:

- `Hook installed`: the pre-match hook loaded on startup and hot-reload is active.
- `In-match pressing hook installed` / `In-match commentary fallback hook installed`: the in-match hooks for **Star Boost** (`Beyond Cap`) and **Hero Mode** loaded cleanly.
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
| `Hook inactive` | The hook didn't activate at startup. Check the reason on that line and verify you have BepInEx 6 (IL2CPP x64) on a supported FM27 build. |
| `Attribute block layout mismatch` | The safety guard caught a layout change from a game update and disabled remapping to avoid a crash. Check for a newer release. |
| No `FM27EngineTuner.log` file at all | BepInEx didn't load `FM27EngineTuner.dll`. Check `<FM27_GAME_DIR>\BepInEx\LogOutput.log` to see if BepInEx 6 IL2CPP started properly. |

---

## FAQ

**Does this touch my save files?**
No. Attribute remapping, **Star Boost**, and **Hero Mode** run strictly in memory during match loading and live match execution. Switch to `Mod Off` / **Off** or delete `levers.cfg` and `heroes.cfg` at any time and your save is right back to vanilla FM27.

**What happens after an FM27 update?**
Before touching any match data, the native **Match Plugin** checks that the attribute block layout still looks right. If a patch moves things around, it stops remapping and writes a clear error to `FM27EngineTuner.log` instead of crashing.

**Why do the presets stop at 100 in FM 27.2.0?**
Because FM 27.2.0 clamps non-foot attributes to `<= 100` before Stage 1 compression. Pushing numbers past 100 just makes FM 16–20 players tie at the ceiling. Anchoring FM 20 at `100` and stretching downward into the unclamped negative range keeps every rating from 1 to 20 separated.

**Does `Watched Only` limit Star Boost or Hero Mode?**
No. **Attribute Scope** (`Watched Only` / `scope watched_only`) applies strictly to attribute curve and mix remapping in `levers.cfg`. Both **Star Boost** and **Hero Mode** apply to all matches.

**How does hot-reload work, and what about mid-match edits or `.pkm` replays?**
The hook monitors `levers.cfg` and `heroes.cfg` timestamps (and reloads immediately after **Hero Panel** saves). Broken or mid-write files are ignored without disturbing the last valid setup. Attribute remaps run before kickoff, so curve changes apply cleanly starting on the next match. Because in-match **Star Boost** and **Hero Mode** hooks also poll live and run during replay and highlight playback, wait until a match ends before editing them — mid-match edits can cause live visuals to diverge from the official match record, and changing settings afterward can make replays of earlier `.pkm` matches differ from their recorded results (the saved `.pkm` file on disk is never modified).

---

## Repository structure

```text
fm27-engine-tuner/
├── Cargo.toml                         # 3-member Cargo workspace
├── LICENSE                            # MIT License + trademark disclaimer
├── README.md                          # English README (default)
├── docs/
│   ├── README.zh-TW.md                # Traditional Chinese
│   ├── README.zh-CN.md                # Simplified Chinese
│   ├── README.ko.md                   # Korean
│   └── README.ja.md                   # Japanese
├── crates/
│   ├── core/                          # fm27-tuner-core: parser, simulator, 4 presets, Star Boost, Hero Mode & panel i18n (std-only)
│   ├── native-hook/                   # fm27-engine-hook (cdylib -> fm27_engine_hook.dll)
│   └── gui/                           # fm27-engine-tuner (GPUI desktop workbench & atomic deployer)
├── plugin/                            # .NET 6 C# BepInEx 6 (IL2CPP) loader (-> FM27EngineTuner.dll)
├── plugin-panel/                      # .NET 6 C# daily-screen Hero Panel (FM27EngineTuner.Panel.csproj -> FM27EngineTuner.Panel.dll)
├── assets/
│   ├── docs/                          # GUI screenshots used in documentation
│   └── icons/                         # Windows app icon resources (app.ico / app.rc)
├── scripts/
│   ├── build-panel.ps1                # Optional Hero Panel build helper (auto-detects local FM27 interop assemblies)
│   └── build-release.ps1              # Release build, ZIP packager & SHA-256 generator
└── .github/
    └── workflows/
        └── release.yml                # GitHub Actions CI & release workflow
```

## Local data paths

- Saved profiles: `%APPDATA%\FM27EngineTuner\profiles.json`
- Language and UI zoom settings: `%APPDATA%\FM27EngineTuner\settings.json`
- Plugin directory: `<FM27_GAME_DIR>\BepInEx\plugins\FM27EngineTuner\` (`FM27EngineTuner.dll`, optional `FM27EngineTuner.Panel.dll`, `fm27_engine_hook.dll`, `levers.cfg`, optional `heroes.cfg`, `FM27EngineTuner.log`)
- Hero Panel settings: `<FM27_GAME_DIR>\BepInEx\config\com.fm27enginetuner.panel.cfg`

## Building from source

Needs Windows x64 with:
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
